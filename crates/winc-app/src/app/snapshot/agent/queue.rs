#![allow(
    clippy::disallowed_methods,
    reason = "These tests read and write only isolated local fixtures."
)]

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use winc_config::Json;
use winit::keyboard::{Key, NamedKey};

fn client(name: &str) -> App {
    let mut app = app_with(&sample_folder(name), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app
}

#[test]
fn queue_controls_preserve_drafts_context_and_stop_while_allowing_keyboard_steering() {
    let mut app = client("queue-controls");
    let rpc = app.agent.capture_rpc();
    app.agent.chat.session.begin_test_turn("first");
    app.agent.chat.context = Some(("main.rs".into(), "fn main() {}".into()));
    app.agent.chat.draft.set_text("Use a blue background");
    app.press_agent(Control::Input);
    assert!(rpc.try_recv().is_err());
    assert_eq!(app.agent.chat.session.queue.len(), 1);
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(app.agent.chat.context.is_none());
    let key = app.agent.chat.session.queue[0].key;
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    assert_eq!(parts.queue.h, 44.0);
    let row = parts
        .controls
        .iter()
        .find(|(c, _)| *c == Control::Queued(key))
        .unwrap()
        .1;
    assert_eq!(
        app.agent_control_at(center(row).0, center(row).1),
        Some(Control::Queued(key))
    );
    assert!(parts.queue.bottom() <= parts.composer.y);
    assert!(parts.history.bottom() <= parts.queue.y);
    assert!(!app.agent_control_enabled(Control::ChatClose(app.agent.sessions.active_tab())));
    shoot_if_asked(&mut app, "codex-message-queue");
    app.agent.focus = Control::Queued(key);
    app.focus = Focus::AgentPanel;
    app.agent_key(&Key::Named(NamedKey::Enter));
    let steer = rpc.try_recv().unwrap();
    assert_eq!(
        steer.get("method").and_then(Json::as_str),
        Some("turn/steer")
    );
    assert!(steer.compact().contains("fn main() {}"));
    let id = steer.get("id").unwrap().compact();
    app.agent_message(
        0,
        &Json::parse(&format!(r#"{{"id":{id},"result":{{"turnId":"fixture"}}}}"#)).unwrap(),
    );
    assert!(app.agent.chat.session.queue.is_empty());
    app.agent.chat.draft.set_text("Keep this unsent draft");
    app.press_agent(Control::Send);
    assert_eq!(
        rpc.try_recv().unwrap().get("method").and_then(Json::as_str),
        Some("turn/interrupt")
    );
    assert_eq!(app.agent.chat.draft.text(), "Keep this unsent draft");
}

#[test]
fn queue_viewport_scroll_and_keyboard_reveal_all_messages_and_removal_preserves_draft() {
    let mut app = client("queue-viewport");
    let _rpc = app.agent.capture_rpc();
    app.agent.chat.session.begin_test_turn("first");
    for i in 0..8 {
        app.agent
            .chat
            .draft
            .set_text(&format!("queued message {i}"));
        app.press_agent(Control::Input);
    }
    paint(&mut app);
    let last = app.agent.chat.session.queue.back().unwrap().key;
    assert!(
        app.agent_parts()
            .unwrap()
            .controls
            .iter()
            .any(|(c, _)| *c == Control::Queued(last))
    );
    app.agent.focus = Control::Queued(last);
    app.focus = Focus::AgentPanel;
    for _ in 0..7 {
        app.agent_key(&Key::Named(NamedKey::ArrowUp));
    }
    let first = app.agent.chat.session.queue.front().unwrap().key;
    assert_eq!(app.agent.focus, Control::Queued(first));
    assert!(
        app.agent_parts()
            .unwrap()
            .controls
            .iter()
            .any(|(c, _)| *c == Control::Queued(first))
    );
    app.agent.chat.draft.set_text("Do not replace");
    app.press_agent(Control::RemoveQueued(first));
    assert_eq!(app.agent.chat.session.queue.len(), 7);
    assert_eq!(app.agent.chat.draft.text(), "Do not replace");
    app.press_agent(Control::Maximize);
    app.frame.renderer = Some(offscreen(&app, (640.0, 480.0), SCALE));
    app.relayout();
    app.clamp_scroll();
    paint(&mut app);
    shoot_if_asked(&mut app, "codex-message-queue-narrow");
    let parts = app.agent_parts().unwrap();
    assert!(parts.history.bottom() <= parts.queue.y);
    assert!(parts.queue.bottom() <= parts.composer.y);
}

#[test]
fn resource_lists_filter_disabled_skills_and_insert_structured_references_while_busy() {
    let mut app = client("resource-picker");
    let home = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    for name in ["painting", "disabled"] {
        let path = user.path().join(".agents/skills").join(name);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Test skill\n---\nTest only"),
        )
        .unwrap();
    }
    std::fs::write(home.path().join("config.toml"), "[mcp_servers.brush]\ncommand = 'brush'\n[mcp_servers.off]\ncommand = 'off'\nenabled = false\n[[skills.config]]\nname = 'disabled'\nenabled = false\n").unwrap();
    app.refresh_agent_settings(Some(home.path().to_owned()), Some(user.path().to_owned()));
    let entries = app.agent_resource_entries("");
    assert_eq!(entries.len(), 3);
    assert!(
        entries
            .iter()
            .all(|entry| matches!(entry, MenuEntry::Item(..)))
    );
    let MenuEntry::Item(MenuCommand::AgentUseSkill(_), true) = entries[2] else {
        panic!("enabled skill follows MCP servers in the same list");
    };
    assert!(entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Item(MenuCommand::AgentUseMcp("off"), false)
    )));
    assert_eq!(app.agent_resource_entries("mcp").len(), 2);
    assert_eq!(app.agent_resource_entries("skills").len(), 1);
    assert_eq!(app.agent_resource_entries("paint").len(), 1);
    assert!(app.agent_resource_entries("missing").is_empty());
    let rpc = app.agent.capture_rpc();
    app.agent.chat.session.begin_test_turn("first");
    app.agent.focus = Control::Input;
    app.focus = Focus::Agent;
    app.agent.chat.draft.set_text("/paint");
    app.sync_agent_slash();
    paint(&mut app);
    assert!(
        matches!(&app.popup().unwrap().levels[0].rows[..], [crate::app::PopupRow::Item { key, .. }] if key == "Skill")
    );
    assert!(!app.popup_logical_key(&Key::Named(NamedKey::ArrowRight)));
    assert_eq!(app.popup().unwrap().levels.len(), 1);
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert!(app.agent.chat.draft.text().starts_with("$painting"));
    app.press_agent(Control::Quick);
    shoot_if_asked(&mut app, "codex-resource-picker");
    let popup = app.popup().unwrap();
    assert_eq!(popup.levels.len(), 1);
    let list = &popup.levels[0];
    let composer = app.agent_parts().unwrap().composer;
    assert_eq!(
        (list.rect.x, list.rect.right()),
        (composer.x, composer.right())
    );
    let index = list.rows.iter().position(|row| matches!(row, crate::app::PopupRow::Item { label, key, .. } if label.title == "brush" && key == "MCP")).unwrap();
    let at = center(list.row_rects[index]);
    click(&mut app, at);
    assert!(app.agent.chat.draft.text().contains("$brush"));
    assert!(!app.agent.chat.draft.text().contains("SKILL.md"));
    assert!(!app.agent.chat.draft.text().contains("mcp://"));
    let before = app.agent.chat.draft.text().to_owned();
    app.press_agent(Control::Input);
    assert_eq!(app.agent.chat.session.queue[0].text, before.trim());
    app.press_agent(Control::Queued(app.agent.chat.session.queue[0].key));
    let request = rpc.try_recv().unwrap();
    let input = request
        .get("params")
        .unwrap()
        .get("input")
        .unwrap()
        .as_array()
        .unwrap();
    assert!(
        input
            .iter()
            .any(|item| item.get("type").and_then(Json::as_str) == Some("skill"))
    );
    assert!(
        input
            .iter()
            .any(|item| item.get("type").and_then(Json::as_str) == Some("mention"))
    );
}

#[test]
fn flat_resource_list_scrolls_and_selects_from_the_same_level_after_resize() {
    let mut app = client("flat-resource-list");
    let home = tempfile::tempdir().unwrap();
    let mut config = String::new();
    for i in 0..16 {
        config.push_str(&format!(
            "[mcp_servers.server-{i:02}]\ncommand = 'not-run'\n"
        ));
    }
    std::fs::write(home.path().join("config.toml"), config).unwrap();
    app.refresh_agent_settings(Some(home.path().to_owned()), None);
    app.agent.chat.draft.set_text("/");
    app.agent.focus = Control::Input;
    app.focus = Focus::Agent;
    app.sync_agent_slash();
    paint(&mut app);
    let popup = app.popup().unwrap();
    assert_eq!(popup.levels.len(), 1);
    assert!(
        popup.levels[0]
            .rows
            .iter()
            .all(|row| !matches!(row, crate::app::PopupRow::Submenu { .. }))
    );
    shoot_if_asked(&mut app, "codex-flat-resources");

    app.press_agent(Control::Maximize);
    app.frame.renderer = Some(offscreen(&app, (640.0, 480.0), SCALE));
    app.relayout();
    app.agent.chat.draft.set_text("/");
    app.agent.focus = Control::Input;
    app.focus = Focus::Agent;
    app.sync_agent_slash();
    paint(&mut app);
    let composer = app.agent_parts().unwrap().composer;
    let list = &app.popup().unwrap().levels[0];
    assert_eq!(
        (list.rect.x, list.rect.right()),
        (composer.x, composer.right())
    );
    assert!(list.rect.h < list.content);
    assert_eq!(list.rect.bottom(), composer.y - 6.0);
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowUp)));
    paint(&mut app);
    let popup = app.popup().unwrap();
    assert_eq!(popup.levels.len(), 1);
    assert!(popup.levels[0].scroll > 0.0);
    let last = popup.levels[0].rows.len() - 1;
    assert_eq!(popup.levels[0].hover, Some(last));
    let at = center(popup.levels[0].row_rects[last]);
    assert_eq!(popup.hit(at.0, at.1), Some((0, Some(last))));
    shoot_if_asked(&mut app, "codex-flat-resources-narrow");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(app.agent.chat.draft.text(), "$server-15 ");
    assert!(app.popup().is_none());
}
