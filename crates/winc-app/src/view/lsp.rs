//! 符号名称输入框，采用通用单行输入样式和卡片布局。

use super::*;

/// 在服务器验证的名称旁绘制输入框，并记录鼠标和输入法所需的位置。
///
/// 输入框在名称所在行的下方，下方放不下时在上方。输入框向左让出内边距，文字与名称左对齐，并使用
/// 编辑区的字体和字号。
pub(super) fn draw_rename(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut input) = app.take_lsp_rename() else {
        return;
    };
    if app.focus == crate::app::Focus::Prompt
        && let Some((x, y)) = app.anchor_point(input.anchor)
        && app.layout.text.contains(x, y + app.fonts.line_height / 2.0)
    {
        let (text, editor) = (app.layout.text, app.layout.editor);
        let width = (KEYS_FIELD_W + 2.0 * DIALOG_FIELD_INSET).min(editor.w);
        let height = DIALOG_FIELD_H;
        let left = (x - DIALOG_FIELD_INSET)
            .min(editor.right() - width)
            .max(editor.x);
        let below = y + app.fonts.line_height;
        let top = if below + height <= text.bottom() {
            below
        } else {
            y - height
        };
        let rect = Rect::new(left, top, width, height);
        draw_card(frame, &app.palette, rect, RADIUS_ROW, app.palette.popup_bg);
        let caret = super::fields::draw_code_field(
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
