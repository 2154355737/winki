//! 未打开目录时的搜索对话框交互和截图。

use super::*;
use crate::app::workspace::search_dialog::DialogPart;
use crate::keymap::{self, Action};
use winc_config::SearchStyle;
use winit::event::Ime;
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

#[test]
fn find_in_files_no_folder_dialog_accepts_escape_and_enter() {
    use_vscode_keys();
    let dir = sample_folder("find-in-files-no-folder-dialog");
    let mut app = blank_app(false);
    app.open_path(&dir.join("a.txt"));
    app.config.find_in_files = Some(SearchStyle::Dialog);
    app.search_dialog.query.set_text("previous query");
    assert!(app.files_search_seed().is_some());
    let shortcut = keymap::current()
        .iter()
        .find(|binding| binding.action == Action::FindInFiles)
        .unwrap()
        .first;

    assert!(app.on_shortcut(shortcut));
    assert!(app.search_folder_prompt_shown());
    assert_eq!(app.focus, Focus::SearchDialog);
    assert!(app.status.message.is_none());
    assert!(!app.takes_text());
    assert!(app.focused_field().is_none());

    assert!(app.search_folder_prompt_key(&Key::Character("x".into())));
    assert!(app.search_folder_prompt_key(&Key::Named(NamedKey::Tab)));
    app.on_ime(Ime::Commit("输入".to_owned()));
    assert_eq!(app.search_dialog.query.text(), "previous query");
    assert!(app.search_dialog.mask.text().is_empty());
    assert_eq!(app.focus, Focus::SearchDialog);

    assert!(app.search_folder_prompt_key(&Key::Named(NamedKey::Escape)));
    assert!(!app.search_dialog.open);
    assert_eq!(app.focus, Focus::Editor);

    assert!(app.on_shortcut(shortcut));
    assert!(app.search_folder_prompt_key(&Key::Named(NamedKey::Enter)));
    assert!(!app.search_dialog.open);
    assert_eq!(app.focus, Focus::Editor);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_folder_dialog_only_hits_close_and_open_folder() {
    let mut app = blank_app(false);
    app.open_search_dialog_with(Some("unused query".to_owned()));
    paint(&mut app);

    let parts = app.search_dialog_parts();
    let close = parts.close;
    let close = (close.x + close.w / 2.0, close.y + close.h / 2.0);
    assert_eq!(
        app.search_dialog_part_at(close.0, close.1),
        Some(DialogPart::Close)
    );
    let query = (parts.query_row.x + 8.0, parts.query_row.y + 8.0);
    assert_eq!(
        app.search_dialog_part_at(query.0, query.1),
        Some(DialogPart::Body)
    );
    app.on_mouse_move(query.0, query.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    click(&mut app, query);
    assert!(app.search_dialog.open);
    assert!(app.search_dialog.query.text().is_empty());

    let button = app.hits.search_dialog_open_folder.unwrap();
    let (x, y) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    app.on_mouse_move(x, y);
    assert_eq!(
        app.pointer.hover,
        Hover::SearchDialog(DialogPart::OpenFolder)
    );
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    click(&mut app, (x, y));
    assert!(!app.search_dialog.open);

    app.open_search_dialog_with(None);
    click(&mut app, close);
    assert!(!app.search_dialog.open);
}

#[test]
#[ignore = "手动生成截图"]
fn search_dialog_no_folder_screenshots() {
    let dir = sample_folder("search-dialog-no-folder-screenshots");
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        let mut app = blank_app(dark);
        app.open_path(&dir.join("a.txt"));
        app.open_search_dialog();
        shoot(&mut app, &format!("search-dialog-no-folder-{theme}"));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
