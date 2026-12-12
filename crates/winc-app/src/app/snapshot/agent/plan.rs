use super::*;
use winit::keyboard::{Key, NamedKey};

fn plan_rect(app: &App) -> Rect {
    app.agent_parts()
        .unwrap()
        .controls
        .into_iter()
        .find(|(c, _)| *c == Control::Plan)
        .unwrap()
        .1
}

fn client(name: &str) -> App {
    let mut app = app_with(&sample_folder(name), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app
}

#[test]
fn plan_shortcut_toggles_by_mouse_and_keyboard_without_changing_the_draft() {
    let mut app = client("plan-shortcut-toggle");
    app.agent.chat.draft.set_text("Review the design");
    paint(&mut app);
    let rect = plan_rect(&app);
    let before = pixels(&app, rect);
    assert!(app.agent_control_enabled(Control::Plan));
    assert_eq!(
        app.agent_control_at(center(rect).0, center(rect).1),
        Some(Control::Plan)
    );
    click(&mut app, center(rect));
    shoot_if_asked(&mut app, "plan-shortcut-selected");
    assert!(app.agent.chat.session.plan_mode);
    assert_ne!(before, pixels(&app, rect));
    assert_eq!(app.agent.chat.draft.text(), "Review the design");
    assert_eq!(app.agent.focus, Control::Plan);
    assert!(app.agent_key(&Key::Named(NamedKey::Space)));
    assert!(!app.agent.chat.session.plan_mode);
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert!(app.agent.chat.session.plan_mode);
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Model);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Plan);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Permission);
}

#[test]
fn plan_shortcut_hides_on_send_and_new_tabs_have_independent_defaults() {
    let mut app = client("plan-shortcut-lifecycle");
    let rpc = app.agent.capture_rpc();
    let first = app.agent.sessions.active_tab();
    app.press_agent(Control::Plan);
    app.agent.chat.draft.set_text("Plan the change");
    app.press_agent(Control::Send);
    assert!(rpc.try_recv().is_ok());
    assert_eq!(plan_rect(&app), Rect::default());
    assert!(!app.agent_control_enabled(Control::Plan));
    app.press_agent(Control::Plan);
    assert!(app.agent.chat.session.plan_mode);
    new_local_chat(&mut app);
    assert!(!app.agent.chat.session.plan_mode);
    assert!(app.agent_control_enabled(Control::Plan));
    assert!(plan_rect(&app).w > 0.0);
    app.press_agent(Control::ChatTab(first));
    assert!(app.agent.chat.session.plan_mode);
    assert_eq!(plan_rect(&app), Rect::default());
    assert!(!app.agent_control_enabled(Control::Plan));
}

#[test]
fn plan_shortcut_fits_compact_and_wide_composers_without_overlapping_controls() {
    let mut app = client("plan-shortcut-layout");
    for width in [244.0, 272.0, 320.0, 480.0, 720.0] {
        app.layout.agent = Rect::new(10.0, 20.0, width, 440.0);
        let parts = app.agent_parts().unwrap();
        let plan = plan_rect(&app);
        assert!(plan.w > 0.0);
        assert_eq!(plan.w, plan.h);
        for (index, (control, rect)) in parts.controls.iter().enumerate() {
            if rect.w <= 0.0 || matches!(control, Control::ChatClose(_)) {
                continue;
            }
            for (_, other) in &parts.controls[..index] {
                let overlap = rect.intersect(*other);
                assert!(overlap.w == 0.0 || overlap.h == 0.0, "{width}: {control:?}");
            }
        }
        assert_eq!(plan.intersect(parts.composer), plan);
    }
}

#[test]
fn plan_shortcut_is_not_available_in_history_or_existing_chats() {
    let mut app = client("plan-shortcut-hidden");
    app.agent.sessions.open = true;
    assert_eq!(plan_rect(&app), Rect::default());
    assert!(!app.agent_control_enabled(Control::Plan));
    app.agent.sessions.open = false;
    app.agent
        .chat
        .session
        .begin_test_turn("Existing conversation");
    assert_eq!(plan_rect(&app), Rect::default());
    assert!(!app.agent_control_enabled(Control::Plan));
}
