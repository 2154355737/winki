//! 面板宽度边界、最大化与还原的离屏交互回归。

use super::*;
use winit::keyboard::{Key, NamedKey};

fn maximize_button(app: &App) -> Rect {
    app.agent_parts()
        .unwrap()
        .controls
        .into_iter()
        .find(|(c, _)| *c == Control::Maximize)
        .unwrap()
        .1
}

#[test]
fn codex_width_is_bounded_and_preserves_room_for_the_editor() {
    let mut app = app_with(&sample_folder("codex-width-bounds"), true);
    app.frame.renderer = Some(offscreen(&app, (1600.0, 820.0), SCALE));
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);

    app.drag_agent_width(Some(1.0));
    assert_eq!(app.layout.agent.w, 320.0);
    app.drag_agent_width(Some(10000.0));
    assert_eq!(app.layout.agent.w, 720.0);
    assert!(app.layout.editor.w >= 230.0);
    shoot_if_asked(&mut app, "codex-width-maximum");

    app.frame.renderer = Some(offscreen(&app, (1000.0, 820.0), SCALE));
    app.relayout();
    assert!((320.0..720.0).contains(&app.layout.agent.w));
    assert_eq!(app.layout.editor.w, 230.0);
    app.drag_agent_width(Some(1.0));
    assert_eq!(app.layout.agent.w, 320.0);
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    let maximize = maximize_button(&app);
    assert!(parts.chat_row.right() < maximize.x);
    assert_eq!(maximize.intersect(app.layout.agent), maximize);
    assert!(parts.input.w > 0.0);
    shoot_if_asked(&mut app, "codex-width-minimum");
}

#[test]
fn codex_maximize_restores_width_document_draft_and_keyboard_focus() {
    let dir = sample_folder("codex-maximize-restore");
    let mut app = app_with(&dir.join("src/main.rs"), true);
    app.frame.renderer = Some(offscreen(&app, (1400.0, 820.0), SCALE));
    app.config.agent_enabled = Some(true);
    app.window.controls = true;
    app.run_action(Action::ToggleAgent);
    app.drag_agent_width(Some(380.0));
    app.agent.chat.draft.set_text("Keep this draft");
    paint(&mut app);
    let document = app.editor.active().unwrap().id;
    let tab = app.agent.sessions.active_tab();
    let normal = app.layout;
    let button = maximize_button(&app);
    let normal_icon = pixels(&app, button);
    click(&mut app, center(button));
    paint(&mut app);
    assert!(app.agent.maximized);
    assert_eq!(app.layout.agent.x, normal.editor.x);
    assert_eq!(app.layout.agent.right(), normal.agent.right());
    assert!(app.layout.agent.w > 720.0);
    assert_eq!(app.layout.editor.w, 0.0);
    assert_eq!(app.layout.tabs.w, 0.0);
    assert_eq!(app.layout.sidebar, normal.sidebar);
    assert_eq!(app.agent_divider().w, 0.0);
    assert_eq!(app.editor.active().unwrap().id, document);
    assert_eq!(app.agent.sessions.active_tab(), tab);
    assert_eq!(app.agent.chat.draft.text(), "Keep this draft");
    let button = maximize_button(&app);
    assert_ne!(pixels(&app, button), normal_icon);
    assert_eq!(
        app.agent_control_at(center(button).0, center(button).1),
        Some(Control::Maximize)
    );
    assert!(app.window_control_rects().all(|(r, _)| r.y < button.y));
    shoot_if_asked(&mut app, "codex-maximized");

    // Resizing is unavailable while maximized and cannot replace the restore width.
    app.drag_agent_width(Some(700.0));
    assert!(app.agent.maximized);
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert!(!app.agent.maximized);
    assert_eq!(app.layout.agent, normal.agent);
    assert_eq!(app.layout.editor, normal.editor);
    assert_eq!(app.agent.focus, Control::Maximize);
    assert!(app.agent_focus_visible(Control::Maximize));

    app.agent_key(&Key::Named(NamedKey::Space));
    assert!(app.agent.maximized);
    app.agent_key(&Key::Named(NamedKey::Escape));
    assert!(!app.agent.maximized);
    assert!(app.agent.open);
    assert_eq!(app.layout.agent.w, 380.0);

    app.press_agent(Control::Maximize);
    app.run_action(Action::ToggleAgent);
    assert!(!app.agent.open && !app.agent.maximized);
    app.run_action(Action::ToggleAgent);
    assert_eq!(app.layout.agent.w, 380.0);
    assert_eq!(app.agent.chat.draft.text(), "Keep this draft");
}

#[test]
fn codex_maximize_remains_accessible_in_history_and_small_windows() {
    let mut app = app_with(&sample_folder("codex-maximize-history"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.drag_agent_width(Some(420.0));
    app.press_agent(Control::Sessions);
    paint(&mut app);
    let button = maximize_button(&app);
    click(&mut app, center(button));
    assert!(app.agent.maximized && app.agent.sessions.open);
    assert!(app.agent_session_parts().is_some());
    app.agent_key(&Key::Named(NamedKey::Tab));
    assert_eq!(app.agent.focus, Control::New);

    // History closes before Escape restores the panel, rather than losing the chat.
    app.agent_key(&Key::Named(NamedKey::Escape));
    assert!(!app.agent.sessions.open && app.agent.maximized);
    app.frame.renderer = Some(offscreen(&app, (760.0, 640.0), SCALE));
    app.relayout();
    paint(&mut app);
    assert!(app.layout.agent.w >= 320.0);
    assert_eq!(app.layout.editor.w, 0.0);
    assert!(maximize_button(&app).w > 0.0);
    app.frame.renderer = Some(offscreen(&app, SIZE, SCALE));
    app.relayout();
    app.agent_key(&Key::Named(NamedKey::Escape));
    assert!(app.agent.open && !app.agent.maximized);
    assert_eq!(app.layout.agent.w, 420.0);
}

#[test]
fn codex_maximize_keeps_split_documents_and_restores_their_layout() {
    let dir = sample_folder("codex-maximize-splits");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("src/main.rs"));
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    paint(&mut app);
    let focused = app.editor.panes.focused;
    let document = app.editor.active().unwrap().id;
    let panes: Vec<_> = app.panes.rects.iter().map(|p| (p.id, p.whole)).collect();
    app.press_agent(Control::Maximize);
    paint(&mut app);
    assert_eq!(app.layout.editor.w, 0.0);
    assert!(app.panes.rects.iter().all(|p| p.whole.w == 0.0));
    assert_eq!(app.editor.panes.focused, focused);
    assert_eq!(app.editor.active().unwrap().id, document);
    app.press_agent(Control::Maximize);
    paint(&mut app);
    assert_eq!(
        app.panes
            .rects
            .iter()
            .map(|p| (p.id, p.whole))
            .collect::<Vec<_>>(),
        panes,
    );
}
