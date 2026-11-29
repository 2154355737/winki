//! 光标和鼠标处的语言服务说明，共用悬停提示的停留时间。

use std::ops::Range;
use std::time::Instant;

use winc_core::Lines;
use winc_lsp::{Hover, Markup, MarkupKind, PositionEncoding, Request};

use super::features::{Feature, Lane};
use super::*;

/// 说明卡片的查询位置和版本。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Anchor {
    /// 说明所属的文档。
    doc: DocumentId,
    /// 说明对应的文本版本。
    revision: u64,
    /// 卡片所附的字符位置。
    at: usize,
    /// 鼠标触发时记录的窗口位置。
    mouse: Option<(f32, f32)>,
}

/// 悬停说明的计时及可见结果。
#[derive(Default)]
pub(super) struct HoverState {
    /// 最近一次在正文中的鼠标位置。
    point: Option<(f32, f32)>,
    /// 鼠标停稳后发起查询的时间。
    due: Option<Instant>,
    /// 查询或卡片当前附着的位置。
    anchor: Option<Anchor>,
    /// 服务器返回的行及其字体类型。
    lines: Vec<HoverLine>,
    /// 已缓存说明所属文档、版本、查询位置和显示位置。
    cached: Option<(DocumentId, u64, usize, usize)>,
}

/// 一行语言服务说明。
pub(crate) struct HoverLine {
    /// 去掉行内标记后的文字。
    pub(crate) text: String,
    /// 是否使用等宽字体。
    pub(crate) code: bool,
}

/// 一张语言服务卡片最多保留的源文本行数（行，12）。
///
/// 悬停卡需要保留签名和简短说明，也要给编辑区留出足够的空间。
const HOVER_LINES: usize = 12;

/// 每行最多保留的字符数（个，480）。
///
/// 长行由提示卡折行，限制源文本长度可以约束窗口线程上的测量和分配。
const LINE_CHARS: usize = 480;

impl App {
    /// 供键位表调用，立即查找光标处的说明。
    pub(in crate::app) fn show_lsp_hover(&mut self) {
        if let Some((at, _)) = self
            .name_span()
            .filter(|_| self.lsp_caps().is_some_and(|caps| caps.hover))
        {
            self.request_hover(at, None);
        }
    }

    /// 收起说明，并取消还未处理的悬停请求。
    pub(in crate::app) fn dismiss_lsp_hover(&mut self) {
        if self.lsp.hover.anchor.take().is_some() {
            self.cancel_lsp(Lane::Hover);
            self.request_redraw();
        }
    }

    /// 在鼠标停稳时为正文中的名字发起查询。
    pub(super) fn lsp_hover_tick(&mut self, now: Instant) -> Option<Instant> {
        let mouse = self.mouse();
        let point = (self.cursor_inside()
            && self.focus == crate::app::Focus::Editor
            && !self.dragging()
            && !self.modal_open()
            && !self.overlays.picker.open
            && self.layout.text.contains(mouse.0, mouse.1)
            && !matches!(self.pointer.hover, crate::app::Hover::LspDiagnostic(_)))
        .then_some(mouse);
        if self.lsp.hover.anchor.is_some_and(|anchor| {
            anchor.mouse.is_some_and(|at| Some(at) != point)
                || !self
                    .editor
                    .active()
                    .is_some_and(|doc| doc.id == anchor.doc && doc.revision == anchor.revision)
        }) {
            self.dismiss_lsp_hover();
        }

        if self.lsp.hover.point != point {
            self.lsp.hover.point = point;
            self.lsp.hover.due = point.map(|_| now + crate::theme::TOOLTIP_DELAY);
        }
        let due = self.lsp.hover.due?;
        if now < due {
            return Some(due);
        }
        self.lsp.hover.due = None;
        let (x, y) = point?;
        let at = self.pos_at(x, y)?;
        let range = name_range(self.editor.active()?, at)?;
        self.request_hover(range.start, point);
        None
    }

    /// 将已经定位的名字交给服务器查询。
    fn request_hover(&mut self, at: usize, mouse: Option<(f32, f32)>) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let anchor = Anchor {
            doc: doc.id,
            revision: doc.revision,
            at,
            mouse,
        };
        if self.lsp.hover.anchor == Some(anchor) {
            return;
        }
        self.dismiss_lsp_hover();
        if self.lsp.hover.cached.is_some_and(|(doc, revision, at, _)| {
            (doc, revision, at) == (anchor.doc, anchor.revision, anchor.at)
        }) {
            self.lsp.hover.anchor = Some(anchor);
            self.request_redraw();
            return;
        }
        if self.request_lsp(Feature::Hover, |doc, caps| {
            if !caps.hover {
                return None;
            }
            let position = caps.encoding.position(doc.text().rope()?, at)?;
            Some(Request::Hover(position))
        }) {
            self.lsp.hover.anchor = Some(anchor);
        }
    }

    /// 只展示当前查询对应的说明。
    pub(super) fn lsp_hover_result(&mut self, encoding: PositionEncoding, hover: Option<Hover>) {
        if !self.lsp.hover.anchor.is_some_and(|anchor| {
            anchor.mouse.is_none_or(|point| {
                self.cursor_inside()
                    && self.mouse() == point
                    && self.layout.text.contains(point.0, point.1)
            })
        }) {
            return;
        }
        let Some(hover) = hover else { return };
        let Some(anchor) = self.lsp.hover.anchor else {
            return;
        };
        let display = hover
            .range
            .and_then(|range| {
                let rope = self.editor.active()?.text().rope()?;
                encoding.offset(rope, range.start)
            })
            .unwrap_or(anchor.at);
        self.lsp.hover.cached = Some((anchor.doc, anchor.revision, anchor.at, display));
        self.lsp.hover.lines = markup_lines(&hover.contents);
        if !self.lsp.hover.lines.is_empty() {
            self.request_redraw();
        }
    }

    /// 返回当前版本上可绘制的说明及其位置。
    pub(crate) fn lsp_hover_card(&self) -> Option<(usize, &[HoverLine])> {
        let anchor = self.lsp.hover.anchor?;
        let (cached_doc, cached_revision, query, display) = self.lsp.hover.cached?;
        if (cached_doc, cached_revision, query) != (anchor.doc, anchor.revision, anchor.at) {
            return None;
        }
        let doc = self.editor.active()?;
        if doc.id != anchor.doc
            || doc.revision != anchor.revision
            || !doc.lsp_attached()
            || self.lsp.hover.lines.is_empty()
            || anchor
                .mouse
                .is_some_and(|point| self.mouse() != point || !self.cursor_inside())
        {
            return None;
        }
        Some((display, &self.lsp.hover.lines))
    }
}

/// 返回指定字符所在的语言名字范围。
pub(super) fn name_range(doc: &Document, at: usize) -> Option<Range<usize>> {
    let (line, col) = doc.text().pos_to_line_col(at);
    let text = doc.text().line_content(line);
    let chars: Vec<_> = text.slice().chars().collect();
    let range = doc.highlighter.language().name_range(&chars, col)?;
    let start = doc.text().line_start(line);
    Some(start + range.start..start + range.end)
}

/// 将简短标记文本分为普通行和代码行。
pub(super) fn markup_lines(items: &[Markup]) -> Vec<HoverLine> {
    let mut rows = Vec::new();
    for item in items {
        let markdown = item.kind == MarkupKind::Markdown;
        let mut code = matches!(item.kind, MarkupKind::Code(_));
        for line in item.value.lines() {
            let trimmed = line.trim_start();
            if markdown && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
                code = !code;
                continue;
            }
            let text: String = if markdown && !code {
                let heading = trimmed.trim_start_matches('#');
                let line = heading.strip_prefix(' ').unwrap_or(trimmed);
                let line = line.chars().take(LINE_CHARS).collect::<String>();
                inline_text(&line)
            } else {
                line.chars().take(LINE_CHARS).collect()
            };
            if text.is_empty()
                && (rows.is_empty()
                    || rows
                        .last()
                        .is_some_and(|row: &HoverLine| row.text.is_empty()))
            {
                continue;
            }
            rows.push(HoverLine { text, code });
            if rows.len() == HOVER_LINES {
                return rows;
            }
        }
    }
    while rows.last().is_some_and(|row| row.text.is_empty()) {
        rows.pop();
    }
    rows
}

/// 保留链接的文字，并去掉常见的行内强调和代码定界符。
fn inline_text(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(ch) = rest.chars().next() {
        rest = &rest[ch.len_utf8()..];
        if ch == '['
            && let Some((label, after)) = rest.split_once("](")
            && let Some((_, next)) = after.split_once(')')
        {
            out.push_str(label);
            rest = next;
        } else if ch == '\\'
            && let Some(escaped) = rest.chars().next()
        {
            out.push(escaped);
            rest = &rest[escaped.len_utf8()..];
        } else if ch != '`'
            && ch != '*'
            && !(ch == '_' && (rest.starts_with('_') || out.ends_with(' ')))
        {
            out.push(ch);
        }
    }
    out
}
