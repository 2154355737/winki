//! 编辑器终端：移动时保留会话，复用文件标签的拖放和窗格，并可移回面板。

use super::*;
use crate::app::terminal::{HeaderHit, TermTab};
use crate::app::workspace::panes::TabDrop;
use crate::keymap::{self, Action, KeyCode, Lookup, Mods, Os, Preset, Stroke};
use winc_editor::panes::Axis;
use winc_pty::protocol::{Event, FromHelper, Line};

fn terminal_app(name: &str) -> (App, PathBuf, DocumentId) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("short.rs"), false);
    let file = app.editor.active().unwrap().id;
    app.config.terminal_enabled = Some(true);
    app.terminal.primary.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.relayout();
    let mut tab = TermTab::new(1, app.terminal_size());
    tab.name = "session".into();
    tab.rows[0] = Line {
        text: "retained output".into(),
        ..Line::default()
    };
    app.terminal.tabs.push(tab);
    app.focus = Focus::Terminal;
    paint(&mut app);
    (app, dir, file)
}

fn terminal_number(number: char) -> Stroke {
    let mods = if Os::CURRENT == Os::Mac {
        Mods::CTRL
    } else {
        Mods::CTRL | Mods::SHIFT
    };
    Stroke {
        mods,
        key: KeyCode::Char(number),
    }
}

#[test]
fn unclaimed_terminal_shortcuts_work_outside_the_terminal() {
    keymap::install(Preset::Idea, &Default::default());
    let (mut app, dir, _) = terminal_app("terminal-shortcut-focus");
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(2, size));
    app.set_terminal_open(false);

    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.on_shortcut(terminal_number('9')));
    assert!(!app.terminal.group_shown(app.terminal.group_at));
    assert!(app.on_shortcut(terminal_number('2')));
    assert!(app.terminal.group_shown(app.terminal.group_at));
    assert_eq!(app.terminal.active, 1);
    assert_eq!(app.focus, Focus::Terminal);

    app.focus = Focus::Tree;
    assert!(app.on_shortcut(terminal_number('1')));
    assert_eq!(app.terminal.active, 0);
    assert_eq!(app.focus, Focus::Terminal);

    app.focus = Focus::Editor;
    app.config.terminal_enabled = Some(false);
    assert!(!app.on_shortcut(terminal_number('2')));
    assert_eq!(app.terminal.active, 0);
    let _ = std::fs::remove_dir_all(dir);
}

fn shortcut_app() -> App {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(1, size));
    app.focus = Focus::Editor;
    app
}

#[test]
fn editor_shortcuts_keep_priority_and_terminal_find_stays_local() {
    let find = Stroke {
        mods: Mods::CTRL | Mods::SHIFT,
        key: KeyCode::F(11),
    };
    let mut custom = keymap::Custom::default();
    custom.set(Action::FindInTerminal, vec![(find, None)]);
    keymap::install(Preset::VsCode, &custom);
    let mut app = shortcut_app();
    let (conflict, expected) = if Os::CURRENT == Os::Mac {
        (terminal_number('1'), Action::FocusTab1)
    } else {
        let mods = Mods::CTRL | Mods::SHIFT;
        (
            Stroke {
                mods,
                key: KeyCode::Char('t'),
            },
            Action::ReopenClosed,
        )
    };
    assert!(matches!(
        app.lookup_shortcut(conflict, None),
        Lookup::Run(actions) if actions == [expected]
    ));
    assert_eq!(app.lookup_shortcut(find, None), Lookup::None);
    app.focus = Focus::Terminal;
    assert_eq!(
        app.lookup_shortcut(find, None),
        Lookup::Run(vec![Action::FindInTerminal])
    );
}

#[test]
fn numbered_terminal_shortcut_replaces_docked_search_results() {
    keymap::install(Preset::Idea, &Default::default());
    let mut app = shortcut_app();
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(2, size));
    app.dock_search_results();
    app.focus = Focus::Editor;
    assert!(app.docked_search_shown());
    assert!(app.on_shortcut(terminal_number('2')));
    assert_eq!(app.focus, Focus::Terminal);
    assert_eq!(app.terminal.active, 1);
    assert!(app.search_dialog.docked);
    assert!(!app.docked_search_shown());
    assert!(app.terminal.group_shown(app.terminal.group_at));
}

#[test]
fn terminal_fallback_leaves_overlays_and_editing_keys_alone() {
    let f6 = Stroke {
        mods: Mods::NONE,
        key: KeyCode::F(6),
    };
    let backspace = Stroke {
        mods: Mods::CTRL,
        key: KeyCode::Backspace,
    };
    let close = Stroke {
        mods: Mods::CTRL | Mods::SHIFT,
        key: KeyCode::Char('w'),
    };
    let alt_left = Stroke {
        mods: Mods::ALT,
        key: KeyCode::Left,
    };
    let mut custom = keymap::Custom::default();
    custom.set(
        Action::FocusTerminal1,
        vec![(f6, None), (backspace, None), (alt_left, None)],
    );
    custom.set(Action::CloseTerminal, vec![(close, None)]);
    custom.set(Action::PreviousTab, Vec::new());
    keymap::install(Preset::Idea, &custom);
    let mut app = shortcut_app();
    app.terminal.primary.open = true;
    for focus in [
        Focus::SearchDialog,
        Focus::SearchMask,
        Focus::Prompt,
        Focus::Picker,
    ] {
        app.focus = focus;
        assert_eq!(app.lookup_shortcut(f6, None), Lookup::None, "{focus:?}");
    }
    app.focus = Focus::Tree;
    assert!(!app.on_shortcut(close));
    assert_eq!(app.terminal.tabs.len(), 1);
    app.focus = Focus::Editor;
    assert!(!app.on_shortcut(backspace));
    assert!(!app.on_shortcut(alt_left));
    assert!(app.on_shortcut(f6));
    assert_eq!(app.focus, Focus::Terminal);
    assert_eq!(
        app.lookup_shortcut(close, None),
        Lookup::Run(vec![Action::CloseTerminal])
    );
}

#[test]
fn double_shift_remains_available_with_terminal_application_priority() {
    keymap::install(Preset::Idea, &Default::default());
    let mut app = shortcut_app();
    app.focus = Focus::Terminal;
    app.config.terminal_application_priority = Some(true);
    app.terminal
        .tab_mut()
        .unwrap()
        .modes
        .set(winc_pty::protocol::Modes::ALT_SCREEN, true);
    let shift = Stroke {
        mods: Mods::SHIFT,
        key: KeyCode::Tap,
    };
    assert_eq!(
        app.lookup_shortcut(shift, Some(shift)),
        Lookup::Run(vec![Action::QuickOpen])
    );
}

#[test]
fn terminal_chords_leave_editor_prefixes_and_text_input_alone() {
    let mods = if Os::CURRENT == Os::Mac {
        Mods::META
    } else {
        Mods::CTRL
    };
    let editor_prefix = Stroke {
        mods,
        key: KeyCode::Char('k'),
    };
    let free_prefix = Stroke {
        mods: mods | Mods::SHIFT,
        key: KeyCode::F(11),
    };
    let letter = Stroke {
        mods: Mods::NONE,
        key: KeyCode::Char('x'),
    };
    let mut custom = keymap::Custom::default();
    custom.set(
        Action::FocusTerminal1,
        vec![
            (editor_prefix, Some(letter)),
            (free_prefix, Some(letter)),
            (letter, None),
        ],
    );
    keymap::install(Preset::VsCode, &custom);

    let mut app = shortcut_app();
    assert!(!app.on_shortcut(letter));
    assert!(app.on_shortcut(editor_prefix));
    assert!(app.pending_chord.is_some());
    assert!(app.on_shortcut(letter));
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.on_shortcut(free_prefix));
    assert!(app.pending_chord.is_some());
    assert!(app.on_shortcut(letter));
    assert_eq!(app.focus, Focus::Terminal);
}

fn editor_tab(app: &App, document: DocumentId) -> Rect {
    app.hits
        .tabs
        .iter()
        .find(|hit| {
            app.editor
                .documents
                .get(hit.index)
                .is_some_and(|doc| doc.id == document)
        })
        .unwrap()
        .tab
}

fn drag(app: &mut App, from: Rect, to: (f32, f32)) {
    let start = (from.x + 12.0, from.y + from.h / 2.0);
    app.pointer.last_click = None;
    app.on_mouse_move(start.0, start.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(to.0, to.1);
    paint(app);
    app.on_mouse_up(MouseButton::Left);
    paint(app);
}

/// 终端的查找框沿用终端的键位：终端的复制、粘贴键作用于查找框，而不是终端。
#[test]
fn terminal_copy_and_paste_follow_the_find_focus() {
    use super::editor::navigation::press;
    use crate::keymap::KeyCode::Char;

    use_vscode_keys();
    let (mut app, dir, _) = terminal_app("terminal-find-paste");
    // 查找的文字不在终端的输出中：没有匹配，终端没有选区，复制键作用于终端时剪贴板不变。
    app.set_clipboard("absent".into(), false);

    assert!(press(&mut app, &["term"], Char('f')));
    assert_eq!(app.focus, Focus::TerminalFind);
    assert!(press(&mut app, &["term"], Char('v')));
    assert_eq!(app.terminal.find.as_ref().unwrap().field.text(), "absent");

    assert!(press(&mut app, &["term"], Char('a')));
    app.set_clipboard("other".into(), false);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("absent"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_move_keeps_output_scrollback_and_split_layout() {
    let (mut app, dir, file) = terminal_app("terminal-editor-move");
    let size = app.terminal_size();
    crate::app::terminal::insert_pane(&mut app.terminal.tabs, 0, TermTab::new(2, size));
    app.terminal.tabs[0].share = 3.0;
    let first = &mut app.terminal.tabs[0].split.as_mut().unwrap().others[0];
    first.history = (0, 100);
    first.scroll = 3;
    first.scroll_frac = 0.25;
    first.cwd = b"/retained/cwd".to_vec();
    let shares = app.terminal.tab().unwrap().pane_shares();

    app.move_terminal_to_editor();
    paint(&mut app);
    let document = app.editor.active().unwrap();
    assert!(document.terminal && !document.shows_text() && !document.edits_text());
    let document = document.id;
    assert!(!app.terminal.primary.open);
    assert_eq!(app.terminal.editor_document(), Some(document));
    assert_eq!(app.terminal.groups.len(), 1);
    assert_eq!(app.terminal.tab().unwrap().pane_shares(), shares);
    let retained = app
        .terminal
        .tab()
        .unwrap()
        .panes()
        .find(|tab| tab.id == 1)
        .unwrap();
    assert_eq!(retained.rows[0].text, "retained output");
    assert_eq!(
        (retained.history, retained.scroll, retained.scroll_frac),
        ((0, 100), 3, 0.25)
    );
    assert_eq!(retained.cwd, b"/retained/cwd");
    assert_eq!(app.terminal_view().y, app.layout.editor.y);

    app.move_editor_terminal_to_panel(document);
    paint(&mut app);
    assert!(app.editor.document(document).is_none());
    assert_eq!(app.editor.active().unwrap().id, file);
    assert!(app.terminal.primary.open);
    assert_eq!(app.terminal.editor_document(), None);
    assert_eq!(app.terminal.tab().unwrap().pane_shares(), shares);
    let retained = app
        .terminal
        .tab()
        .unwrap()
        .panes()
        .find(|tab| tab.id == 1)
        .unwrap();
    assert_eq!(retained.rows[0].text, "retained output");
    assert_eq!(
        (retained.history, retained.scroll, retained.scroll_frac),
        ((0, 100), 3, 0.25)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_drag_reorders_splits_and_returns_to_the_dock() {
    let (mut app, dir, file) = terminal_app("terminal-editor-drag");
    let panel_tab = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tab(0))
        .unwrap()
        .0;
    let body = app.layout.editor;
    drag(
        &mut app,
        panel_tab,
        (body.x + body.w / 2.0, body.y + body.h / 2.0),
    );
    let terminal = app.editor.active().unwrap().id;
    assert!(app.editor.active().unwrap().terminal);
    assert_eq!(app.terminal.tab().unwrap().id, 1);

    let source = editor_tab(&app, terminal);
    let target = editor_tab(&app, file);
    drag(
        &mut app,
        source,
        (target.x + 4.0, target.y + target.h / 2.0),
    );
    assert_eq!(
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.id)
            .collect::<Vec<_>>(),
        [terminal, file]
    );

    let source = editor_tab(&app, terminal);
    let body = app.layout.editor;
    drag(
        &mut app,
        source,
        (body.right() - 12.0, body.y + body.h / 2.0),
    );
    assert!(app.editor.panes.is_split());
    assert_eq!(
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.id)
            .collect::<Vec<_>>(),
        [terminal]
    );
    assert!(
        app.editor
            .panes
            .others
            .iter()
            .any(|pane| pane.tabs == [file])
    );
    assert_eq!(app.terminal.tab().unwrap().id, 1);

    let source = editor_tab(&app, terminal);
    let start = (source.x + 12.0, source.y + source.h / 2.0);
    app.pointer.last_click = None;
    app.on_mouse_move(start.0, start.1);
    app.on_mouse_down(MouseButton::Left);
    let body = app.layout.editor;
    app.on_mouse_move(body.x + body.w / 2.0, body.bottom() - 2.0);
    paint(&mut app);
    assert!(app.terminal.primary.open);
    assert!(app.terminal.want.is_empty());
    let panel = app.layout.terminal;
    app.on_mouse_move(panel.x + panel.w / 2.0, panel.y + panel.h / 2.0);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(!app.editor.panes.is_split());
    assert!(app.editor.document(terminal).is_none());
    assert_eq!(app.editor.active().unwrap().id, file);
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    assert_eq!(app.terminal.tab().unwrap().rows[0].text, "retained output");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_hidden_tabs_keep_messages_without_claiming_visible_frames() {
    let (mut app, dir, file) = terminal_app("terminal-editor-hidden");
    app.move_terminal_to_editor();
    let terminal = app.editor.active().unwrap().id;
    app.activate_tab(app.editor.index_of(file).unwrap());
    let blocks = FromHelper::Blocks {
        tab: 1,
        blocks: Vec::new(),
        early: false,
    };
    assert!(!app.terminal.message_is_shown(&blocks));
    app.terminal_message(FromHelper::Event {
        tab: 1,
        event: Event::Title("background title".into()),
    });
    app.terminal.tabs[0].name.clear();
    paint(&mut app);
    assert_eq!(
        app.editor.document(terminal).unwrap().name(),
        "background title"
    );
    app.activate_tab(app.editor.index_of(terminal).unwrap());
    assert!(app.terminal.message_is_shown(&blocks));
    assert_eq!(app.focus, Focus::Terminal);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_close_removes_only_its_session_and_native_tab() {
    let (mut app, dir, file) = terminal_app("terminal-editor-close");
    app.terminal.tabs.push(TermTab::new(2, app.terminal_size()));
    app.move_terminal_to_editor();
    let terminal = app.editor.active().unwrap().id;
    app.close_tab(app.editor.index_of(terminal).unwrap());
    paint(&mut app);
    assert!(app.editor.document(terminal).is_none());
    assert_eq!(app.editor.active().unwrap().id, file);
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [2]
    );
    assert!(
        app.terminal
            .groups
            .iter()
            .all(|group| group.editor.is_none())
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_invalid_drop_and_cancellation_leave_the_session_in_place() {
    let (mut app, dir, _) = terminal_app("terminal-editor-cancel");
    app.move_terminal_to_editor();
    paint(&mut app);
    let terminal = app.editor.active().unwrap().id;
    let source = editor_tab(&app, terminal);
    let outside = (app.layout.window.right() + 100.0, -40.0);
    drag(&mut app, source, outside);
    assert_eq!(app.terminal.editor_document(), Some(terminal));
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    assert!(!app.terminal.primary.open);

    let source = editor_tab(&app, terminal);
    app.pointer.last_click = None;
    app.on_mouse_move(source.x + 12.0, source.y + source.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    let body = app.layout.editor;
    app.on_mouse_move(body.x + body.w / 2.0, body.bottom() - 2.0);
    assert!(app.terminal.primary.open);
    app.cancel_tab_drag();
    paint(&mut app);
    assert!(!app.terminal.primary.open);
    assert_eq!(app.terminal.editor_document(), Some(terminal));
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_alt_drag_moves_a_single_live_session_instead_of_duplicating_it() {
    let (mut app, dir, file) = terminal_app("terminal-editor-alt");
    app.move_terminal_to_editor();
    paint(&mut app);
    let terminal = app.editor.active().unwrap().id;
    let source = app.editor.panes.focused;
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    app.drop_tabs(
        &[terminal],
        terminal,
        TabDrop::Split {
            pane: source,
            axis: Axis::Row,
            before: false,
        },
        true,
    );
    paint(&mut app);
    assert_eq!(
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.id)
            .collect::<Vec<_>>(),
        [terminal]
    );
    let other = app
        .editor
        .panes
        .others
        .iter()
        .find(|pane| pane.id == source)
        .unwrap();
    assert_eq!(other.tabs, [file]);
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [1]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

fn input_region_pixels(app: &App, rect: Rect) -> Vec<u32> {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let left = (rect.x * SCALE).round() as usize;
    let top = (rect.y * SCALE).round() as usize;
    let width = (rect.w * SCALE).round() as usize;
    let height = (rect.h * SCALE).round() as usize;
    let stride = image.width as usize;
    let mut pixels = Vec::with_capacity(width * height);
    for row in top..top + height {
        pixels.extend_from_slice(&image.pixels[row * stride + left..row * stride + left + width]);
    }
    pixels
}

#[test]
fn terminal_editor_composition_is_visible_only_in_the_focused_session() {
    let (mut app, dir, _) = terminal_app("terminal-editor-ime-owner");
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(2, size));
    app.move_terminal_to_editor();
    paint(&mut app);
    let panel = app.terminal.panel_groups().next().unwrap();
    let region = |app: &App| {
        let grid = app.terminal_grid();
        Rect::new(grid.x, grid.y, 240.0, app.fonts.terminal_line_height + 2.0)
    };
    let editor_region = region(&app);
    let panel_region = app.with_terminal_group(panel, |app| region(app));
    let editor_before = input_region_pixels(&app, editor_region);
    let panel_before = input_region_pixels(&app, panel_region);
    app.on_ime(winit::event::Ime::Preedit("EDITOR_ONLY".into(), None));
    paint(&mut app);
    assert_eq!(input_region_pixels(&app, panel_region), panel_before);
    assert_ne!(input_region_pixels(&app, editor_region), editor_before);

    app.on_ime(winit::event::Ime::Preedit(String::new(), None));
    app.focus_terminal_group(panel);
    paint(&mut app);
    let editor_before = input_region_pixels(&app, editor_region);
    let panel_before = input_region_pixels(&app, panel_region);
    app.on_ime(winit::event::Ime::Preedit("PANEL_ONLY".into(), None));
    paint(&mut app);
    assert_eq!(input_region_pixels(&app, editor_region), editor_before);
    assert_ne!(input_region_pixels(&app, panel_region), panel_before);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 「终端：在编辑区新建」：面板收起、还没有任何终端时同样在当前窗格建一个编辑器终端，面板保持
/// 收起；终端按窗格的大小启动，建好后不必再改大小。
#[cfg(unix)]
#[test]
fn the_new_editor_terminal_command_works_without_a_panel() {
    let dir = sample_folder("terminal-editor-command");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);
    let log = app.attach_recording_helper(&dir);
    assert!(!app.terminal.primary.open && app.terminal.tab_count() == 0);
    app.run_action(crate::keymap::Action::NewEditorTerminal);
    paint(&mut app);
    assert!(app.editor.active().is_some_and(|doc| doc.terminal));
    assert!(!app.terminal.primary.open);
    paint(&mut app);
    let sent = app.sent_to_helper(&log);
    let spawned = sent
        .iter()
        .filter(|m| matches!(m, winc_pty::protocol::ToHelper::Spawn { .. }));
    assert_eq!(spawned.count(), 1);
    let resized = sent
        .iter()
        .any(|m| matches!(m, winc_pty::protocol::ToHelper::Resize { .. }));
    assert!(!resized, "{sent:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
