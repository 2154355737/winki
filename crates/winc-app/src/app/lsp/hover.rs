//! 光标和鼠标处的语言服务说明，共用悬停提示的停留时间。

use std::ops::Range;
use std::time::Instant;

use winc_core::Lines;
use winc_lsp::{Hover, Markup, MarkupKind, PositionEncoding, Request};
use winc_preview::markdown::{Block, IMAGE_MARK, Inline};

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

/// 语言服务说明行的显示类别。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HoverKind {
    /// 普通正文行。
    Text,
    /// 代码块中的一行，记录可选的语言标识以及是否为该代码块的首行。
    Code {
        /// 代码块围栏声明的语言名称。
        lang: Option<String>,
        /// 是否为当前代码块的第一行。
        first: bool,
    },
    /// 主题分隔线。
    Rule,
}

/// 一行语言服务说明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HoverLine {
    /// 去掉行内标记后的文字，分隔线时为空。
    pub(crate) text: String,
    /// 该行的显示类别。
    pub(crate) kind: HoverKind,
}

impl HoverLine {
    /// 构造一行普通正文说明。
    pub(crate) fn text(text: String) -> Self {
        Self {
            text,
            kind: HoverKind::Text,
        }
    }

    /// 构造一行代码说明。
    pub(crate) fn code(text: String, lang: Option<String>, first: bool) -> Self {
        Self {
            text,
            kind: HoverKind::Code { lang, first },
        }
    }

    /// 构造一条分隔线。
    pub(crate) fn rule() -> Self {
        Self {
            text: String::new(),
            kind: HoverKind::Rule,
        }
    }

    /// 判断该行是否属于代码块。
    #[cfg(all(test, unix))]
    pub(crate) fn is_code(&self) -> bool {
        matches!(self.kind, HoverKind::Code { .. })
    }

    /// 判断该行是否为分隔线。
    pub(crate) fn is_rule(&self) -> bool {
        matches!(self.kind, HoverKind::Rule)
    }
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

/// 将语言服务返回的标记内容转换为可供提示卡片绘制的行列表。
pub(super) fn markup_lines(items: &[Markup]) -> Vec<HoverLine> {
    let mut rows = Vec::new();
    for item in items {
        if rows.len() >= HOVER_LINES {
            break;
        }
        match &item.kind {
            MarkupKind::Markdown => {
                let parsed = winc_preview::markdown::parse(&item.value);
                push_blocks(&parsed.blocks, &mut rows);
            }
            MarkupKind::Code(lang) => {
                let lang = (!lang.is_empty()).then(|| lang.clone());
                push_code_lines(&item.value, lang, &mut rows);
            }
            MarkupKind::PlainText => {
                for line in item.value.lines() {
                    let text = clip_line(line);
                    if text.is_empty()
                        && (rows.is_empty()
                            || rows
                                .last()
                                .is_some_and(|row| row.text.is_empty() || row.is_rule()))
                    {
                        continue;
                    }
                    rows.push(HoverLine::text(text));
                    if rows.len() >= HOVER_LINES {
                        break;
                    }
                }
            }
        }
    }
    while rows
        .last()
        .is_some_and(|row| row.is_rule() || (row.kind == HoverKind::Text && row.text.is_empty()))
    {
        rows.pop();
    }
    rows
}

/// 递归展开解析后的 Markdown 块列表，按行写入 `rows`。
fn push_blocks(blocks: &[Block], rows: &mut Vec<HoverLine>) {
    for block in blocks {
        if rows.len() >= HOVER_LINES {
            return;
        }
        match block {
            Block::Paragraph(inline) | Block::Heading(_, inline) => {
                push_inline(inline, rows);
            }
            Block::Code { lang, text, .. } => {
                let lang = (!lang.is_empty()).then(|| lang.clone());
                push_code_lines(text, lang, rows);
            }
            Block::Rule(_) => {
                if !rows.is_empty() && !rows.last().is_some_and(HoverLine::is_rule) {
                    rows.push(HoverLine::rule());
                }
            }
            Block::Quote(_, inner) | Block::Footnote(_, inner) => {
                push_blocks(inner, rows);
            }
            Block::List(start, items) => {
                for (index, item) in items.iter().enumerate() {
                    if rows.len() >= HOVER_LINES {
                        return;
                    }
                    let before = rows.len();
                    push_blocks(&item.blocks, rows);
                    if let Some(first) = rows.get_mut(before)
                        && first.kind == HoverKind::Text
                    {
                        let prefix = match start {
                            Some(base) => format!("{}. ", base + index as u64),
                            None => "• ".to_owned(),
                        };
                        first.text = clip_line(&format!("{prefix}{}", first.text));
                    }
                }
            }
            Block::Table(_, table_rows, _) => {
                for cells in table_rows {
                    if rows.len() >= HOVER_LINES {
                        return;
                    }
                    let line: Vec<String> = cells
                        .iter()
                        .map(flatten_inline)
                        .filter(|cell| !cell.is_empty())
                        .collect();
                    if !line.is_empty() {
                        rows.push(HoverLine::text(clip_line(&line.join(" | "))));
                    }
                }
            }
            Block::Math(tex, _) => {
                push_code_lines(tex, None, rows);
            }
            Block::Details {
                summary, blocks, ..
            } => {
                push_inline(summary, rows);
                push_blocks(blocks, rows);
            }
        }
    }
}

/// 将代码块文本按行加入 `rows`，保留首行标记供词法高亮重置状态。
fn push_code_lines(text: &str, lang: Option<String>, rows: &mut Vec<HoverLine>) {
    for (index, line) in text.lines().enumerate() {
        if rows.len() >= HOVER_LINES {
            return;
        }
        rows.push(HoverLine::code(clip_line(line), lang.clone(), index == 0));
    }
}

/// 将单段行内文字折叠为普通正文行并加入 `rows`。
fn push_inline(inline: &Inline, rows: &mut Vec<HoverLine>) {
    if rows.len() >= HOVER_LINES {
        return;
    }
    let text = flatten_inline(inline);
    if !text.is_empty() {
        rows.push(HoverLine::text(clip_line(&text)));
    }
}

/// 将行内文本中的软换行折叠为空格，并去掉图片占位字符。
fn flatten_inline(inline: &Inline) -> String {
    let mut out = String::new();
    for segment in inline.text.split('\n') {
        let cleaned = segment.replace(IMAGE_MARK, "");
        let part = cleaned.trim();
        if part.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(part);
    }
    out
}

/// 将单行文字截断到 [`LINE_CHARS`] 个字符以内。
fn clip_line(line: &str) -> String {
    line.chars().take(LINE_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_hover_parses_code_blocks_rules_and_inline_code() {
        let content = concat!(
            "```rust\n",
            "inventory::Inventory\n",
            "```\n\n",
            "```rust\n",
            "fn total_value(&self) -> u32\n",
            "```\n\n",
            "---\n\n",
            "Computes the total value of `items` in cents.\n",
        );
        let lines = markup_lines(&[Markup {
            kind: MarkupKind::Markdown,
            value: content.to_owned(),
        }]);
        assert_eq!(
            lines,
            vec![
                HoverLine::code("inventory::Inventory".to_owned(), Some("rust".into()), true),
                HoverLine::code(
                    "fn total_value(&self) -> u32".to_owned(),
                    Some("rust".into()),
                    true
                ),
                HoverLine::rule(),
                HoverLine::text("Computes the total value of items in cents.".to_owned()),
            ]
        );
    }

    #[test]
    fn thematic_breaks_collapse_and_never_dangle_at_edges() {
        let content = "***\n\nFirst\n\n___\n\n---\n\nSecond\n\n---";
        let lines = markup_lines(&[Markup {
            kind: MarkupKind::Markdown,
            value: content.to_owned(),
        }]);
        assert_eq!(
            lines,
            vec![
                HoverLine::text("First".to_owned()),
                HoverLine::rule(),
                HoverLine::text("Second".to_owned()),
            ]
        );
    }
}
