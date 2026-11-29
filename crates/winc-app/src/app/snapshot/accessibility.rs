//! 供辅助功能接口读取的选中内容：编辑区与可编辑预览中的主选区、只读预览与终端中选中的文字，
//! 以及输入框中的文字不公开。

use winc_core::Selection;
use winc_editor::PreviewMode;

use super::*;
use crate::app::Focus;
use crate::app::accessibility::Picked;

/// 打开内容为 `text` 的文件 `name`，焦点在编辑区。
fn open(dir_name: &str, name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(dir_name);
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    paint(&mut app);
    (app, dir)
}

/// 返回当前选中的文字与范围（UTF-16 码元）；没有选区时返回 `None`。
fn selected(app: &App) -> Option<(String, (usize, usize))> {
    let selected = app.selected_for(app.picked_selection())?;
    Some((selected.text(), selected.range))
}

#[test]
fn the_editor_selection_is_read_by_utf16_offsets() {
    let (mut app, dir) = open("ax-editor", "a.txt", "😀 你好 world\n");
    // 没有选区时不公开。
    assert_eq!(app.picked_selection(), Picked::Nothing);
    assert_eq!(selected(&app), None);

    // 表情占两个 UTF-16 码元：「你好」从第 3 个码元起。
    app.editor.active_mut().unwrap().selection = Selection::new(2, 4);
    assert_eq!(selected(&app), Some(("你好".to_owned(), (3, 2))));
    let picked = app.picked_selection();

    // 文字改变后标识随之改变；输入框持有焦点时不公开。
    app.run(winc_editor::Command::DocEnd { extend: false });
    app.run(winc_editor::Command::Insert("!".into()));
    app.editor.active_mut().unwrap().selection = Selection::new(2, 4);
    assert_ne!(app.picked_selection(), picked);
    app.focus = Focus::Search;
    assert_eq!(app.picked_selection(), Picked::Nothing);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn previews_report_their_selected_text() {
    let (mut app, dir) = open("ax-preview", "a.md", "# Title\n\nsome **bold** text\n");
    app.set_preview_mode(PreviewMode::Preview);
    for _ in 0..4 {
        app.wait_for_markdown();
        paint(&mut app);
    }
    // 可编辑的预览：选区即文档的选区，按原文公开。
    assert!(app.markdown_live());
    let at = "# Title\n\nsome ".chars().count();
    app.editor.active_mut().unwrap().selection = Selection::new(at, at + "**bold**".len());
    assert_eq!(
        selected(&app).map(|(text, _)| text).as_deref(),
        Some("**bold**")
    );

    // 只读的预览：公开预览中选中的文字。
    app.toggle_read_only();
    paint(&mut app);
    assert!(app.markdown_focused());
    assert_eq!(app.picked_selection(), Picked::Nothing);
    app.markdown_select_all();
    let (text, range) = selected(&app).unwrap();
    assert!(text.contains("Title") && text.contains("bold") && !text.contains("**"));
    assert_eq!(range, (0, text.encode_utf16().count()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn the_terminal_selection_is_read_as_text() {
    use crate::app::terminal::{Point, Selection, Unit};
    let mut app = blank_app(false);
    super::terminal::show_terminal(&mut app, "hello world\r\n");
    assert_eq!(app.picked_selection(), Picked::Nothing);
    let line = app.terminal.tab().unwrap().top();
    app.terminal.tab_mut().unwrap().selection = Some(Selection {
        anchor: Point { line, col: 6 },
        head: Point { line, col: 11 },
        unit: Unit::Char,
    });
    assert!(matches!(app.picked_selection(), Picked::Terminal { .. }));
    assert_eq!(selected(&app), Some(("world".to_owned(), (0, 5))));
}

/// 窗口有焦点时每帧按选区公开；失去焦点时撤下，没有焦点期间不再公开。
#[cfg(target_os = "macos")]
#[test]
fn selections_are_published_while_focused_and_withdrawn_on_blur() {
    let (mut app, dir) = open("ax-publish", "a.txt", "one two\n");
    app.editor.active_mut().unwrap().selection = Selection::new(0, 3);
    app.publish_selection();
    assert_eq!(app.window.published, Some(app.picked_selection()));
    app.focus_changed(false);
    assert_eq!(app.window.published, None);
    app.publish_selection();
    assert_eq!(app.window.published, None);
    app.focus_changed(true);
    app.publish_selection();
    assert!(matches!(app.window.published, Some(Picked::Doc { .. })));
    let _ = std::fs::remove_dir_all(&dir);
}
