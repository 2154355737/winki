//! Context compaction, pinned status, and model-switch consent.

use super::*;
use winc_config::Json;
use winit::keyboard::{Key, NamedKey};

fn setup(name: &str) -> App {
    let mut app = app_with(&sample_folder(name), true);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.prime_rpc();
    app.agent_message(0, &Json::parse(r#"{"id":5,"result":{"data":[{"model":"first","displayName":"First","supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"high"}]},{"model":"second","displayName":"Second","supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"high"}]}]}}"#).unwrap());
    app.agent.chat.session.preferences.default_model = Some("first".into());
    app
}

fn complete(app: &mut App) {
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
}

fn select(app: &mut App, command: MenuCommand) {
    app.press_agent(Control::Model);
    app.run_menu_command(command);
}

#[test]
fn model_switch_requires_consent_but_not_in_a_new_chat_or_for_effort_only() {
    let mut app = setup("model-switch-consent");
    select(&mut app, MenuCommand::AgentModel(Some(1)));
    assert!(app.overlays.alert.is_none());
    select(&mut app, MenuCommand::AgentModel(None));
    app.agent
        .chat
        .session
        .begin_test_turn("Develop this feature");
    complete(&mut app);
    select(&mut app, MenuCommand::AgentEffort(0, 1));
    assert!(app.overlays.alert.is_none(), "same model, different effort");
    select(&mut app, MenuCommand::AgentEffort(1, 1));
    assert_eq!(app.agent.chat.session.preferences.model_label(), "First");
    let alert = app
        .overlays
        .alert
        .as_ref()
        .expect("warn before changing models");
    assert_eq!(alert.buttons.len(), 2);
    assert!(!alert.detail.is_empty());
    shoot_if_asked(&mut app, "codex-model-switch-warning");
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert_eq!(app.agent.chat.session.preferences.model_label(), "First");
    select(&mut app, MenuCommand::AgentEffort(1, 1));
    assert!(app.alert_key(&Key::Character("s".into()), true));
    assert_eq!(app.agent.chat.session.preferences.model_label(), "Second");
    assert_eq!(
        app.agent.chat.session.preferences.active_effort(),
        Some("high")
    );
    select(&mut app, MenuCommand::AgentModel(None));
    assert!(
        app.overlays.alert.is_some(),
        "switching back to default also warns"
    );
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
}

#[test]
fn model_consent_is_bound_to_the_original_chat_connection_and_thread() {
    let mut app = setup("model-switch-stale-consent");
    app.agent
        .chat
        .session
        .begin_test_turn("Develop this feature");
    complete(&mut app);
    let first = app.agent.sessions.active_tab();
    app.agent_model_confirmed(1, first, "fixture", Some("second"), None);
    app.agent_model_confirmed(0, first, "another-thread", Some("second"), None);
    assert_eq!(app.agent.chat.session.preferences.model_label(), "First");
    app.agent.chat.session.begin_test_turn("Busy again");
    app.agent_model_confirmed(0, first, "fixture", Some("second"), None);
    assert_eq!(app.agent.chat.session.preferences.model_label(), "First");
    complete(&mut app);
    new_local_chat(&mut app);
    app.agent_model_confirmed(0, first, "fixture", Some("second"), None);
    assert_ne!(app.agent.chat.session.preferences.model_label(), "Second");
    app.press_agent(Control::ChatTab(first));
    assert_eq!(app.agent.chat.session.preferences.model_label(), "First");
    app.agent_model_confirmed(0, first, "fixture", Some("second"), None);
    assert_eq!(app.agent.chat.session.preferences.model_label(), "Second");
}

#[test]
fn automatic_compaction_is_routed_to_its_chat_and_preserves_the_draft() {
    let mut app = setup("automatic-compaction-routing");
    let rpc = app.agent.capture_rpc();
    let first = app.agent.sessions.active_tab();
    app.agent
        .chat
        .session
        .begin_test_turn("Develop this feature");
    app.agent
        .chat
        .draft
        .set_text("Next request is still a draft");
    app.agent_message(0, &Json::parse(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"fixture","turnId":"fixture","tokenUsage":{"total":{"totalTokens":900},"last":{"totalTokens":90},"modelContextWindow":100}}}"#).unwrap());
    assert!(rpc.try_recv().is_err(), "do not interrupt the active turn");
    new_local_chat(&mut app);
    complete(&mut app);
    let compact = rpc
        .try_recv()
        .expect("send real compact RPC, not a text prompt");
    assert_eq!(
        compact.get("method").and_then(Json::as_str),
        Some("thread/compact/start")
    );
    assert_eq!(
        compact
            .get("params")
            .unwrap()
            .get("threadId")
            .and_then(Json::as_str),
        Some("fixture")
    );
    assert!(!app.agent.chat.session.busy());
    app.press_agent(Control::ChatTab(first));
    assert_eq!(
        app.agent.chat.session.progress(),
        Some(Progress::Compacting)
    );
    assert_eq!(app.agent.chat.draft.text(), "Next request is still a draft");
    let ack = Json::parse(&format!(
        r#"{{"id":{},"result":{{}}}}"#,
        compact.get("id").unwrap().compact()
    ))
    .unwrap();
    app.agent_message(0, &ack);
    app.agent_message(
        0,
        &Json::parse(
            r#"{"method":"turn/started","params":{"threadId":"fixture","turn":{"id":"compact"}}}"#,
        )
        .unwrap(),
    );
    app.agent_message(0, &Json::parse(r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"compact","item":{"id":"compact-item","type":"contextCompaction"}}}"#).unwrap());
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"compact","status":"completed"}}}"#).unwrap());
    assert!(!app.agent.chat.session.busy());
    assert_eq!(app.agent.chat.draft.text(), "Next request is still a draft");
    assert!(rpc.try_recv().is_err());
}

#[test]
fn pinned_ai_status_survives_scrolling_and_respects_reduced_motion() {
    let mut app = setup("pinned-ai-status");
    paint(&mut app);
    let panel = app.layout.agent;
    let header = Rect::new(panel.x, panel.y, panel.w, crate::theme::TOP_BAR);
    let idle = pixels(&app, header);
    app.agent
        .chat
        .session
        .begin_test_turn("Develop this feature");
    app.agent_message(0, &Json::parse(r#"{"method":"item/started","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"compact","type":"contextCompaction"}}}"#).unwrap());
    paint(&mut app);
    let compacting = pixels(&app, header);
    assert_ne!(compacting, idle);
    assert!(app.agent.indicator_due.is_none());
    app.agent.chat.from_end = 10000.0;
    paint(&mut app);
    assert_eq!(pixels(&app, header), compacting);
    shoot_if_asked(&mut app, "codex-compaction-status");
    app.config.ui_animations = Some(true);
    paint(&mut app);
    assert!(app.agent.indicator_due.is_some());
    app.agent_message(0, &Json::parse(r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"compact","type":"contextCompaction"}}}"#).unwrap());
    complete(&mut app);
    paint(&mut app);
    assert!(app.agent.indicator_due.is_none());
    assert_eq!(pixels(&app, header), idle);
}
