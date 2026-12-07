//! 关闭流程的测试：提示框按钮的序号与保存选择的对应。

use super::*;

#[test]
fn buttons_map_to_choices_in_macos_order() {
    assert_eq!(SaveChoice::from_index(0), SaveChoice::Save);
    assert_eq!(SaveChoice::from_index(1), SaveChoice::Cancel);
    assert_eq!(SaveChoice::from_index(2), SaveChoice::Discard);
    assert_eq!(SaveChoice::from_index(9), SaveChoice::Cancel);
}

#[cfg(windows)]
#[test]
fn alt_mnemonics_save_and_discard_when_closing_edited_tabs() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let folder = tempfile::tempdir().unwrap();
    let paths = [folder.path().join("one.txt"), folder.path().join("two.txt")];
    for path in &paths {
        std::fs::write(path, "original").unwrap();
    }
    let mut app = App::for_test(Editor::default(), Config::default());
    app.open_path(folder.path());
    let press = |app: &mut App, key, modifiers: ModifiersState| {
        app.pointer.modifiers = modifiers;
        assert!(app.alert_key(&key, modifiers.control_key()));
    };

    app.open_path(&paths[0]);
    app.run(Command::Insert("discard ".into()));
    app.close_tab(0);
    app.present_save_prompt();
    press(
        &mut app,
        Key::Character("n".into()),
        ModifiersState::empty(),
    );
    press(
        &mut app,
        Key::Character("n".into()),
        ModifiersState::ALT | ModifiersState::CONTROL,
    );
    assert!(app.closing.prompt.is_some());
    press(
        &mut app,
        Key::Named(NamedKey::Escape),
        ModifiersState::empty(),
    );
    assert!(app.editor.active().unwrap().is_dirty());

    app.close_tab(0);
    app.present_save_prompt();
    press(&mut app, Key::Character("n".into()), ModifiersState::ALT);
    assert!(app.editor.documents.is_empty());
    assert_eq!(std::fs::read_to_string(&paths[0]).unwrap(), "original");

    for path in &paths {
        app.open_path(path);
        app.run(Command::Insert("saved ".into()));
    }
    app.close_tabs(app.editor.documents.iter().map(|doc| doc.id).collect());
    app.present_save_prompt();
    press(&mut app, Key::Character("s".into()), ModifiersState::ALT);
    assert!(app.editor.documents.is_empty());
    for path in &paths {
        assert!(std::fs::read_to_string(path).unwrap().contains("saved "));
    }

    app.open_path(&paths[0]);
    app.run(Command::Insert("enter ".into()));
    app.close_tab(0);
    app.present_save_prompt();
    press(
        &mut app,
        Key::Named(NamedKey::Enter),
        ModifiersState::empty(),
    );
    assert!(app.editor.documents.is_empty());
    assert!(
        std::fs::read_to_string(&paths[0])
            .unwrap()
            .contains("enter ")
    );
}
