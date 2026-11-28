//! 终端光标的离屏绘制测试。

use super::*;

#[test]
fn an_open_terminal_uses_cursor_settings_until_the_program_overrides_them() {
    let mut app = blank_app(false);
    let mut term = show_terminal(&mut app, "");
    app.blink.visible = true;
    let center = cell_center(&app, 0, 0);
    let left = (app.terminal_grid().x + 1.0, center.1);
    let cursor_at = |app: &App, point| near(pixel(app, point), app.palette.caret);
    paint(&mut app);
    assert!(cursor_at(&app, center));

    let mut config = app.config.clone();
    config.terminal_cursor_style = Some(winc_config::CursorStyle::Line);
    config.terminal_cursor_blinking = Some(false);
    app.clear_frame_dirty();
    app.adopt_config(config);
    assert!(app.frame_dirty());
    app.blink.visible = false;
    paint(&mut app);
    assert!(cursor_at(&app, left));
    assert!(!cursor_at(&app, center));

    let mut feed = |app: &mut App, bytes: &[u8]| {
        term.feed(bytes);
        let tab = app.terminal.tab().unwrap().id;
        app.terminal_message(FromHelper::Frame {
            tab,
            frame: term.take_frame().unwrap(),
        });
        paint(app);
    };
    feed(&mut app, b"\x1b[1 q");
    assert!(!cursor_at(&app, left));
    assert!(!cursor_at(&app, center));
    app.blink.visible = true;
    paint(&mut app);
    assert!(cursor_at(&app, center));
    feed(&mut app, b"\x1b[0 q");
    assert!(cursor_at(&app, left));
    assert!(!cursor_at(&app, center));
}
