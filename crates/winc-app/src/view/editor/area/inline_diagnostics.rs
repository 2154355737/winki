//! 行内诊断（`editor.inlineDiagnostics`）：有诊断的行铺一层最严重级别的浅色，行尾写出最严重一条
//! 诊断的说明。
//!
//! 诊断经 `Document::diagnostics` 读取，与下划线相同，不区分来源。浅色在当前行底色和选区之前绘制，
//! 位于两者和文字之下。说明写在行的最后一段之后，不计入行宽，不改变断行和横向滚动的范围。

use unicode_segmentation::UnicodeSegmentation;
use winc_lsp::Diagnostic;

use super::*;
use crate::app::hits::DiagnosticHit;

/// 整行浅色的不透明度（取自调参）：浅色和深色主题中都只是一层底色，不妨碍辨认文字、选区和当前行。
const TINT_ALPHA: f32 = 0.1;
/// 说明文字的不透明度（取自调参）：比代码淡，仍能看出级别的颜色。
const MESSAGE_ALPHA: f32 = 0.75;
/// 说明与行尾之间的距离（单元格）。
const MESSAGE_GAP: usize = 2;
/// 说明至少要有的宽度（单元格）：再窄时只能写下一两个字，不写。
const MESSAGE_MIN: f32 = 4.0;
/// 行尾的说明与右侧滚动条（显示缩略图时为缩略图）之间的距离（逻辑像素），同查找条、提示卡片。
const TAIL_GAP: f32 = 8.0;

/// 一行中最严重的一条诊断，级别相同时取起点在前的一条。
pub(super) struct Worst<'d> {
    /// 在 `Document::diagnostics` 给出的该行诊断中的序号（从 0 起）。
    pub(super) nth: usize,
    /// 诊断内容。
    pub(super) diagnostic: &'d Diagnostic,
    /// 该行诊断的总数。
    pub(super) count: usize,
}

impl Screen<'_> {
    /// 是否显示行内诊断（`editor.inlineDiagnostics`，默认为是）。
    fn inline_diagnostics(&self) -> bool {
        self.app.config.inline_diagnostics != Some(false)
    }

    /// 行尾的说明（行内诊断、当前行追溯）可以写到的右端。
    pub(super) fn tail_right(&self) -> f32 {
        let bar = if self.app.layout.minimap.w > 0.0 {
            0.0
        } else {
            SCROLLBAR_HIT
        };
        self.text_rect.right() - bar - TAIL_GAP
    }

    /// 为可见的、有诊断的行铺一层最严重级别的浅色，覆盖整个文字区宽度和该行的每一段。
    pub(super) fn draw_diagnostic_tints(&self, frame: &mut Frame<'_>) {
        if !self.inline_diagnostics() || !self.doc.has_diagnostics() {
            return;
        }
        let (p, text_rect, lh) = (&*self.app.palette, self.text_rect, f64::from(self.lh));
        for range in self.segments {
            self.doc.diagnostic_lines(range.clone(), |line, severity| {
                let top = self.line_y(line);
                let bottom = top + self.doc.rows_of(line) as f64 * lh;
                // 断成很多段的行可从屏幕之外很远处开始，先截到文字区附近再转为 `f32`。
                let top = top.max(f64::from(text_rect.y) - lh);
                let bottom = bottom.min(f64::from(text_rect.bottom()) + lh);
                if bottom <= top {
                    return;
                }
                let h = (bottom - top) as f32;
                let band = Rect::new(text_rect.x, top as f32, text_rect.w, h);
                let color = severity_color(p, Some(severity));
                frame.rect_clipped(band, 0.0, color.alpha(color.a * TINT_ALPHA), text_rect);
            });
        }
    }

    /// 在行 `row` 的最后一段之后写出 `worst` 的说明（第一个非空行），该行另有诊断时其后注明其余
    /// 的条数，并把写出的范围作为该条诊断的命中区域记入 `hits`，返回写到的右端。
    ///
    /// 说明在内联提示和换行符之后，隔开 [`MESSAGE_GAP`] 个单元格。放不下时截短并以「…」结尾，余下
    /// 不足 [`MESSAGE_MIN`] 个单元格时不写。截断、折叠或只取了一部分的行，行尾另有内容或不在屏幕
    /// 上，不写。`cells` 是最后一段绘制到的单元格数。
    pub(super) fn draw_inline_diagnostic(
        &self,
        frame: &mut Frame<'_>,
        (row, cells): (&Row<'_>, usize),
        worst: Worst<'_>,
        hits: &mut Vec<DiagnosticHit>,
    ) -> Option<f32> {
        if !self.inline_diagnostics() || !row.ends || row.truncated || row.collapsed {
            return None;
        }
        let (app, text_rect, cell) = (self.app, self.text_rect, self.cell);
        let message = (worst.diagnostic.message.lines())
            .map(str::trim)
            .find(|line| !line.is_empty())?;
        let ending = app.config.render_line_endings == Some(true)
            && row.aligned.is_none()
            && self.doc.text().line_span(row.line).end > row.line_end;
        let x = row.x0 + (cells + usize::from(ending) + MESSAGE_GAP) as f32 * cell;
        let right = self.tail_right();
        let tail = (row.breaks.rows() - 1) as f32 * self.lh;
        let (y, baseline) = (row.y + tail, row.baseline + tail);
        if x < text_rect.x
            || right - x < MESSAGE_MIN * cell
            || y >= text_rect.bottom()
            || y + self.lh <= text_rect.y
        {
            return None;
        }
        let font = Font::ui(app.fonts.ui_small);
        let mut digits = [0; 24];
        let more = count_label(worst.count.saturating_sub(1), &mut digits);
        let more_w = if more.is_empty() {
            0.0
        } else {
            frame.measure(font, more)
        };
        let (shown, cut) = fit_start(frame, font, message, right - x - more_w);
        if shown.is_empty() {
            return None;
        }
        let color = severity_color(&app.palette, worst.diagnostic.severity);
        let color = color.alpha(color.a * MESSAGE_ALPHA);
        let clip = Rect::new(text_rect.x, text_rect.y, right - text_rect.x, text_rect.h);
        let mut end = frame.text(font, (x, baseline), shown, color, clip);
        if cut {
            end = frame.text(font, (end, baseline), "…", color, clip);
        }
        if !more.is_empty() {
            end = frame.text(font, (end, baseline), more, color, clip);
        }
        let hit = Rect::new(x, y, (end - x).max(0.0), self.lh).intersect(clip);
        if hit.w > 0.0 && hit.h > 0.0 {
            hits.push(DiagnosticHit {
                rect: hit,
                doc: self.doc.id,
                line: row.line,
                nth: worst.nth,
                gutter: false,
            });
        }
        Some(end)
    }
}

/// 把 ` +n` 写入 `buf` 并返回这段文字，`n` 为 0 时返回空串。
fn count_label(n: usize, buf: &mut [u8; 24]) -> &str {
    if n == 0 {
        return "";
    }
    let (mut at, mut rest) = (buf.len(), n);
    loop {
        at -= 1;
        buf[at] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    at -= 2;
    buf[at..at + 2].copy_from_slice(b" +");
    std::str::from_utf8(&buf[at..]).unwrap_or_default()
}

/// 返回 `text` 中能放进 `max`（逻辑像素）宽的开头，以及是否截短。放不下时按字素截短并留出「…」
/// 的宽度，截断处不留空白。返回 `text` 的一段，不复制文字。
fn fit_start<'t>(frame: &mut Frame<'_>, font: Font, text: &'t str, max: f32) -> (&'t str, bool) {
    if frame.measure(font, text) <= max {
        return (text, false);
    }
    let room = max - frame.measure(font, "…");
    let (mut width, mut end) = (0.0, 0);
    for (at, grapheme) in text.grapheme_indices(true) {
        width += frame.measure(font, grapheme);
        if width > room {
            break;
        }
        end = at + grapheme.len();
    }
    (text[..end].trim_end(), true)
}
