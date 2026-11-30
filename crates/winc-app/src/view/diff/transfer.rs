//! 绘制差异中按段替换的箭头，并记录点击区域。

use super::*;

pub(super) fn draw_arrows(
    app: &App,
    frame: &mut Frame<'_>,
    view: &DiffView,
    parts: &DiffParts,
    hits: &mut Vec<(Rect, DiffTarget)>,
    row_y: impl Fn(usize, usize) -> f32,
    hunk_y: impl Fn(&DiffView, usize) -> Option<f32>,
) {
    let pair = view.file_pair.is_some();
    let git_revert = view.new.path.is_some() && view.old.text.len_chars() != 0;
    if !pair && !git_revert {
        return;
    }
    let body = parts.body;
    let lh = app.fonts.line_height;
    let p = &app.palette;
    for from in LEFT..=if pair { RIGHT } else { LEFT } {
        for (h, rows) in view.hunk_rows[from].iter().enumerate() {
            let mid = if let Some(y) = hunk_y(view, h) {
                y + lh / 2.0
            } else if rows.is_empty() {
                row_y(from, rows.start)
            } else {
                row_y(from, rows.start) + lh / 2.0
            };
            if mid < body.y || mid > body.bottom() {
                continue;
            }
            let mid = mid.max(body.y + 10.0);
            let x = if from == LEFT {
                parts.revert_x
            } else {
                parts.include_x
            };
            let target = if pair {
                DiffTarget::CopyHunk(h, 1 - from)
            } else {
                DiffTarget::Revert(h)
            };
            let hover = (app.pointer.hover == Hover::Diff(target)).then_some(p.hover);
            let draw = if from == LEFT {
                icons::line_replace
            } else {
                icons::line_replace_back
            };
            draw(frame, (x, mid), hover, p.accent, body);
            let rect = Rect::new(x - 10.0, mid - 10.0, 20.0, 20.0);
            hits.push((rect.intersect(body), target));
        }
    }
}
