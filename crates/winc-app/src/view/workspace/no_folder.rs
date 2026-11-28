//! 未打开目录时的搜索提示和打开目录按钮。

use super::*;
use crate::view::git::commit::{NEXT_GAP, NEXT_PAD};

/// 绘制提示和主操作按钮，按钮放得下时返回其可点击范围。
pub(super) fn draw_open_folder(
    app: &App,
    frame: &mut Frame<'_>,
    (area, span): (Rect, Rect),
    hovered: bool,
) -> Option<Rect> {
    let title = t!("workspace-search-no-folder");
    let top = draw_empty_state(app, frame, (area, span), title, None);
    let label = t!("editor-welcome-open-folder");
    let w = (frame.measure(Font::ui(app.fonts.ui), label) + 2.0 * NEXT_PAD).min(area.w);
    let x = (area.x + (area.w - w) / 2.0).round();
    let rect = Rect::new(x, top + NEXT_GAP, w, SETTINGS_CONTROL_H);
    if w <= 0.0 || rect.bottom() > area.bottom() {
        return None;
    }
    draw_action_button(app, frame, rect, label, ButtonRole::Primary, true, hovered);
    Some(rect)
}
