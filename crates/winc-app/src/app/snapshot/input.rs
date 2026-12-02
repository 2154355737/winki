//! 输入的测试：浮层的焦点和快捷键、右键菜单、输入法接管的按键。

use super::*;

pub(super) mod dialogs;
pub(super) mod menus;
mod touch;

#[test]
fn copy_path_in_a_combined_diff_follows_the_selected_file() {
    use crate::app::git::combined::CombinedHit;
    use crate::keymap::Action;
    use winc_editor::git::{Change, Entry, Status};

    let folder = sample_folder("combined-copy-path");
    let mut app = app_with(&folder, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let ordinary = root.join("short.rs");
    let first = root.join("first.txt");
    let second = root.join("second.txt");
    let third = root.join("third.txt");
    app.open_path(&ordinary);
    assert!(app.run_action(Action::CopyPath));
    assert_eq!(
        app.clipboard.copied.as_deref().map(Path::new),
        Some(ordinary.as_path())
    );

    // 状态中保留已经删除的文件，无需打开它们，也不依赖差异正文加载成功。
    app.config.git_enabled = Some(true);
    app.git.root = Some(root);
    app.git.status = Some(Status {
        entries: [&first, &second, &third]
            .map(|path| Entry {
                path: path.clone(),
                from: None,
                staged: None,
                unstaged: Some(Change::Deleted),
                is_dir: false,
            })
            .to_vec(),
        ..Status::default()
    });
    assert!(app.run_action(Action::GitShowAllChanges));
    assert!(app.combined_active());
    for action in [Action::CopyPath, Action::CopyFileName] {
        assert!(app.run_action(action));
        assert_eq!(
            app.clipboard.copied.as_deref().map(Path::new),
            Some(ordinary.as_path())
        );
        assert_eq!(
            app.status.message.as_deref().or(app.notices.text()),
            Some(winc_i18n::t!("git-combined-select-file"))
        );
    }

    // 三个短段都在同一屏内，前进和后退都要切换所选文件。
    app.press_combined(CombinedHit::Header(0));
    assert!(app.run_action(Action::CopyPath));
    assert_eq!(
        app.clipboard.copied.as_deref().map(Path::new),
        Some(first.as_path())
    );
    assert!(app.run_action(Action::CopyFileName));
    assert_eq!(app.clipboard.copied.as_deref(), Some("first.txt"));
    for (action, name) in [
        (Action::NextDiffFile, "second.txt"),
        (Action::NextDiffFile, "third.txt"),
        (Action::NextDiffFile, "third.txt"),
        (Action::PreviousDiffFile, "second.txt"),
        (Action::PreviousDiffFile, "first.txt"),
        (Action::PreviousDiffFile, "first.txt"),
        (Action::NextDiffFile, "second.txt"),
    ] {
        assert!(app.run_action(action));
        assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);
        assert!(app.run_action(Action::CopyRelativePath));
        assert_eq!(app.clipboard.copied.as_deref(), Some(name));
    }

    // 前台是没有路径的标签时，仍然打开的合并差异不能成为复制目标。
    assert!(app.run_action(Action::NewFile));
    assert!(app.combined_tab().is_some() && !app.combined_active());
    assert!(app.run_action(Action::CopyPath));
    assert_eq!(app.clipboard.copied.as_deref(), Some("second.txt"));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_key_taken_by_the_input_method_is_no_shortcut_while_composing() {
    use crate::keymap::{KeyCode, Mods, Stroke};
    use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, PhysicalKey};

    let dir = sample_folder("ime-shortcut");
    let mut app = app_with(&dir, false);
    app.pointer.modifiers = ModifiersState::CONTROL;
    let stroke = |app: &App| {
        app.stroke_of(
            &Key::Named(NamedKey::Process),
            "",
            PhysicalKey::Code(winit::keyboard::KeyCode::Comma),
            KeyLocation::Standard,
        )
    };
    let comma = Stroke {
        key: KeyCode::Char(','),
        mods: Mods::CTRL,
    };

    assert_eq!(stroke(&app), Some(comma));
    app.ime.preedit = "ni".to_owned();
    assert_eq!(stroke(&app), None);
    app.ime.preedit.clear();
    app.ime.field_preedit = "ni".to_owned();
    assert_eq!(stroke(&app), None);
    app.ime.field_preedit.clear();
    assert_eq!(stroke(&app), Some(comma));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 组字文字只属于焦点所在的一处；焦点不在可以输入文字的位置时停用输入法并清空组字文字。
#[test]
fn composition_follows_the_focus() {
    use winit::event::Ime;

    let dir = sample_folder("ime-focus");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    assert!(app.takes_text());
    app.on_ime(Ime::Preedit("ni".into(), None));
    assert_eq!(app.preedit_at(Focus::Editor), "ni");
    assert_eq!(app.preedit_at(Focus::Terminal), "");

    // 焦点移到查找条后继续组字：文字只留在输入框里。
    app.open_search(false);
    assert!(app.focus.is_field() && app.takes_text());
    app.on_ime(Ime::Preedit("nih".into(), None));
    assert_eq!(
        (app.ime.preedit.as_str(), app.ime.field_preedit.as_str()),
        ("", "nih")
    );
    app.focus = Focus::Editor;
    app.on_ime(Ime::Preedit("niha".into(), None));
    assert_eq!(
        (app.ime.preedit.as_str(), app.ime.field_preedit.as_str()),
        ("niha", "")
    );

    // 文件树不能输入文字。
    app.focus = Focus::Tree;
    assert!(!app.takes_text());
    app.update_ime_area();
    assert!(app.ime.preedit.is_empty() && app.ime.field_preedit.is_empty());
    // 没有运行中的终端时，终端面板同样不能输入文字。
    app.focus = Focus::Terminal;
    assert!(!app.takes_text());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：组字时不显示光标，在输入法中移动光标后无法确认位置。
#[test]
fn the_composition_caret_follows_the_input_method() {
    use winit::event::Ime;

    let dir = sample_folder("ime-caret");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let at = |app: &mut App, cursor: Option<(usize, usize)>| {
        app.on_ime(Ime::Preedit("nihao".into(), cursor));
        paint(app);
        app.ime.cursor.unwrap().x
    };
    let (start, middle, end) = (
        at(&mut app, Some((0, 0))),
        at(&mut app, Some((2, 2))),
        at(&mut app, Some((5, 5))),
    );
    let cell = app.metrics.cell;
    assert!(
        (middle - start - 2.0 * cell).abs() < 0.5,
        "{start} {middle}"
    );
    assert!((end - start - 5.0 * cell).abs() < 0.5, "{start} {end}");
    // 输入法报告一段范围时取其终点；要求隐藏光标时候选框留在末尾。
    assert!((at(&mut app, Some((0, 2))) - middle).abs() < 0.5);
    assert!((at(&mut app, None) - end).abs() < 0.5);

    // 查找条的输入框：同样随输入法的光标移动。
    app.on_ime(Ime::Preedit(String::new(), None));
    app.open_search(false);
    let at = |app: &mut App, cursor: Option<(usize, usize)>| {
        app.on_ime(Ime::Preedit("nihao".into(), cursor));
        paint(app);
        app.ime.cursor.unwrap().x
    };
    let (start, middle, end) = (
        at(&mut app, Some((0, 0))),
        at(&mut app, Some((2, 2))),
        at(&mut app, Some((5, 5))),
    );
    assert!(start < middle && middle < end, "{start} {middle} {end}");
    assert!((at(&mut app, None) - end).abs() < 0.5);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：Wayland 上窗口重新获得键盘焦点后，输入法的候选窗不再出现在光标处。
#[test]
fn the_candidate_area_is_sent_again_once_the_input_method_is_enabled() {
    use winit::event::Ime;

    let dir = sample_folder("ime-enabled");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    assert!(app.ime.cursor.is_some());
    app.ime.last_area = app.ime.cursor;

    app.on_ime(Ime::Enabled);
    assert_eq!(app.ime.last_area, None);

    let _ = std::fs::remove_dir_all(&dir);
}
