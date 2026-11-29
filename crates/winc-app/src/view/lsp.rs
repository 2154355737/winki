//! 符号名称输入框，采用通用单行输入样式和卡片布局。

use super::*;

/// 在服务器验证的名称旁绘制输入框，并记录鼠标和输入法所需的位置。
pub(super) fn draw_rename(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut input) = app.take_lsp_rename() else {
        return;
    };
    if app.focus == crate::app::Focus::Prompt
        && let Some((x, y)) = app.anchor_point(input.anchor)
        && app.layout.text.contains(x, y + app.fonts.line_height / 2.0)
    {
        let editor = app.layout.text;
        let width = (KEYS_FIELD_W + 2.0 * DIALOG_FIELD_INSET).min(editor.w);
        let height = DIALOG_FIELD_H;
        let left = x.min(editor.right() - width).max(editor.x);
        let below = y + app.fonts.line_height;
        let top = if below + height <= editor.bottom() {
            below
        } else {
            y - height
        };
        let rect = Rect::new(left, top, width, height);
        draw_card(frame, &app.palette, rect, RADIUS_ROW, app.palette.popup_bg);
        let caret = super::fields::draw_bar_field(
            app,
            frame,
            rect.inset(DIALOG_FIELD_INSET, 0.0),
            &mut input.field,
            winc_i18n::t!("lsp-rename-placeholder"),
            true,
        );
        app.ime.cursor = caret;
        app.hits.lsp_rename = Some(rect);
    }
    app.restore_lsp_rename(input);
}
