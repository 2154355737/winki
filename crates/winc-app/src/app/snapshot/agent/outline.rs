//! Conversation navigation uses the real transcript layout and native input dispatch.

use super::*;
use crate::layout::{AgentSetting as A, Setting, SettingsPage, SettingsPart};
use winit::keyboard::{Key, NamedKey};

fn chat(name: &str, dark: bool) -> App {
    let mut app = app_with(&sample_folder(name), dark);
    app.frame.renderer = Some(offscreen(&app, (1400.0, 900.0), SCALE));
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    app.run_action(Action::ToggleAgent);
    app.drag_agent_width(Some(620.0));
    app
}

fn fill(app: &mut App, count: usize) {
    for i in 0..count {
        app.agent
            .chat
            .session
            .add(Role::User, &format!("问题 {}：检查聊天目录", i + 1));
        app.agent.chat.session.add(
            Role::Codex,
            &format!(
                "## 实现 {}\n\n{}\n\n### 验证 {}\n\n测试通过。\n\n```md\n# 代码块不是目录\n```",
                i + 1,
                "这段回复用于验证换行和准确的跳转位置。 ".repeat(12),
                i + 1,
            ),
        );
    }
    paint(app);
}

fn hit(app: &App, control: Control) -> Rect {
    app.agent
        .chat
        .outline
        .hits
        .iter()
        .find(|(c, _)| *c == control)
        .unwrap()
        .1
}

fn open(app: &mut App) {
    let rail = hit(app, Control::Outline);
    app.on_mouse_move(center(rail).0, center(rail).1);
    paint(app);
    app.agent.chat.outline.rest = Some(std::time::Instant::now() - crate::theme::TOC_HOVER_DELAY);
    paint(app);
    assert!(app.agent.chat.outline.card.w > 0.0);
}

#[test]
fn chat_outline_tracks_real_headings_and_jumps_without_changing_drafts() {
    let mut app = chat("outline-jump", true);
    fill(&mut app, 4);
    assert_eq!(app.agent.chat.outline.entries.len(), 12);
    assert_eq!(app.agent.chat.outline.entries[1].title, "实现 1");
    assert_eq!(app.agent.chat.outline.entries[2].title, "验证 1");
    assert!(
        app.agent
            .chat
            .outline
            .entries
            .windows(2)
            .all(|pair| pair[0].top < pair[1].top)
    );
    let parts = app.agent_parts().unwrap();
    assert_eq!(parts.outline.w, crate::app::agent::outline::RAIL_WIDTH);
    assert!(parts.history.right() < parts.outline.x);
    app.agent.chat.draft.set_text("Keep this draft");
    shoot_if_asked(&mut app, "chat-outline-collapsed-dark");
    open(&mut app);
    let row = hit(&app, Control::OutlineEntry(4));
    let (x, y) = center(row);
    assert_eq!(app.agent_control_at(x, y), Some(Control::OutlineEntry(4)));
    assert!(
        !app.agent_text_at(x, y),
        "the popover is not selectable transcript text"
    );
    click(&mut app, (x, y));
    paint(&mut app);
    let top = app.agent.chat.max_scroll - app.agent.chat.from_end;
    assert!((top - app.agent.chat.outline.entries[4].top).abs() < 0.5);
    assert_eq!(app.agent.chat.outline.current, Some(4));
    assert_eq!(app.agent.chat.draft.text(), "Keep this draft");
    shoot_if_asked(&mut app, "chat-outline-expanded-dark");
    let pin = hit(&app, Control::OutlinePin);
    click(&mut app, center(pin));
    paint(&mut app);
    assert_eq!(app.config.agent_outline_pinned, Some(true));
    assert_eq!(
        app.agent_parts().unwrap().outline.w,
        crate::app::agent::outline::PINNED_WIDTH
    );
    assert_eq!(app.agent.chat.outline.current, Some(4));
    assert!(app.agent.chat.outline.card.x > app.agent_parts().unwrap().history.right());
    shoot_if_asked(&mut app, "chat-outline-pinned-dark");
}

#[test]
fn chat_outline_hover_keyboard_and_long_list_scrolling_are_independent() {
    let mut app = chat("outline-keyboard", false);
    fill(&mut app, 30);
    let rail = hit(&app, Control::Outline);
    app.on_mouse_move(center(rail).0, center(rail).1);
    paint(&mut app);
    assert_eq!(
        app.agent.chat.outline.card.w, 0.0,
        "passing the rail does not open it"
    );
    assert!(app.agent.indicator_due.is_some());
    open(&mut app);
    let scroll = app.agent.chat.from_end;
    let card = app.agent.chat.outline.card;
    let first = app.agent.chat.outline.first;
    assert!(first > 0, "the current section is revealed in a long list");
    app.scroll_agent(center(card).0, center(card).1, 240.0);
    paint(&mut app);
    assert!(app.agent.chat.outline.first < first);
    assert_eq!(
        app.agent.chat.from_end, scroll,
        "list wheel does not scroll the transcript"
    );
    app.focus = Focus::AgentPanel;
    app.agent.focus = Control::Outline;
    assert!(app.agent_key(&Key::Named(NamedKey::Home)));
    paint(&mut app);
    assert_eq!(app.agent.focus, Control::OutlineEntry(0));
    assert_eq!(app.agent.chat.outline.first, 0);
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    paint(&mut app);
    assert_eq!(app.agent.chat.outline.current, Some(0));
    assert!(app.agent_key(&Key::Named(NamedKey::End)));
    paint(&mut app);
    assert_eq!(app.agent.focus, Control::OutlineEntry(89));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    paint(&mut app);
    assert_eq!(app.agent.chat.outline.current, Some(89));
    let first = app.agent.chat.outline.first;
    let card = app.agent.chat.outline.card;
    app.scroll_agent(center(card).0, center(card).1, 240.0);
    paint(&mut app);
    assert!(
        app.agent.chat.outline.first < first,
        "wheel scrolling releases keyboard reveal"
    );
    assert!(app.agent_key(&Key::Named(NamedKey::Escape)));
    paint(&mut app);
    assert!(
        app.agent.open,
        "Escape closes the outline rather than the chat"
    );
    assert_eq!(app.agent.chat.outline.card.w, 0.0);
    shoot_if_asked(&mut app, "chat-outline-light");
}

#[test]
fn chat_outline_preserves_streaming_scroll_and_isolated_chat_state() {
    let mut app = chat("outline-state", true);
    fill(&mut app, 3);
    let first_chat = app.agent.sessions.active_tab();
    app.focus = Focus::AgentPanel;
    app.agent.focus = Control::OutlineEntry(3);
    app.press_agent(Control::OutlineEntry(3));
    paint(&mut app);
    let top = app.agent.chat.max_scroll - app.agent.chat.from_end;
    app.agent
        .chat
        .session
        .add(Role::Codex, "New streaming output.\n\n".repeat(50).as_str());
    paint(&mut app);
    assert!((app.agent.chat.max_scroll - app.agent.chat.from_end - top).abs() < 0.5);
    app.agent.chat.from_end = 0.0;
    app.agent
        .chat
        .session
        .add(Role::Codex, "At the bottom, new output still follows.");
    paint(&mut app);
    assert_eq!(app.agent.chat.from_end, 0.0);
    new_local_chat(&mut app);
    paint(&mut app);
    assert!(app.agent.chat.outline.entries.is_empty());
    assert_eq!(app.agent_parts().unwrap().outline.w, 0.0);
    app.press_agent(Control::ChatTab(first_chat));
    paint(&mut app);
    assert_eq!(app.agent.chat.outline.entries.len(), 9);
    app.press_agent(Control::Sessions);
    paint(&mut app);
    assert_eq!(app.agent_parts().unwrap().outline.w, 0.0);
    assert!(app.agent_outline_at(1300.0, 300.0).is_none());
}

#[test]
fn chat_outline_settings_persist_reset_and_collapse_in_narrow_panels() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut app = chat("outline-settings", false);
    app.store.config_path = Some(path.clone());
    fill(&mut app, 2);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Agent);
    assert!(app.switch_on(Setting::Agent(A::Outline)));
    for setting in [A::Outline, A::OutlinePinned] {
        let row = Setting::Agent(setting);
        assert_eq!(row.page(), SettingsPage::Agent);
        let found = crate::layout::search_sections(
            row.label(),
            &app.settings.listed,
            app.settings_modules(),
        );
        assert!(found.iter().any(|s| s.items.contains(&row)));
        app.settings.selected = row;
        app.settings_scroll_into_view();
        click_part(&mut app, SettingsPart::Switch(row));
    }
    let (saved, problems) = Config::load_from(&path);
    assert!(problems.is_empty());
    assert_eq!(saved.agent_outline, Some(false));
    assert_eq!(saved.agent_outline_pinned, Some(true));
    shoot_if_asked(&mut app, "chat-outline-settings");
    app.settings_reset(Setting::Agent(A::Outline));
    assert!(app.switch_on(Setting::Agent(A::Outline)));
    app.settings_reset(Setting::Agent(A::OutlinePinned));
    let saved = Config::load_from(&path).0;
    assert_eq!(saved.agent_outline, None);
    assert_eq!(saved.agent_outline_pinned, None);
    app.settings.open = false;
    app.config.agent_outline_pinned = Some(true);
    app.drag_agent_width(Some(320.0));
    paint(&mut app);
    assert_eq!(
        app.agent_parts().unwrap().outline.w,
        crate::app::agent::outline::RAIL_WIDTH
    );
    assert_eq!(app.agent.chat.outline.card.w, 0.0);
    open(&mut app);
    assert!(app.agent.chat.outline.card.x >= app.agent_parts().unwrap().history.x);
    shoot_if_asked(&mut app, "chat-outline-narrow");
    app.config.agent_outline = Some(false);
    paint(&mut app);
    assert_eq!(app.agent_parts().unwrap().outline.w, 0.0);
    assert!(app.agent.chat.outline.hits.is_empty());
}
