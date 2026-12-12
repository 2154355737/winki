use super::*;
use crate::app::agent::SubagentAction;
use winc_config::Json;

#[test]
fn subagents_cards_prepare_scoped_requests_and_open_read_only_children() {
    let mut app = app_with(&sample_folder("subagents"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    app.agent.chat.session.begin_test_turn("parent task");
    let event = Json::parse(r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"spawn","type":"collabAgentToolCall","tool":"spawnAgent","status":"completed","receiverThreadIds":["child"],"agentsStates":{"child":{"status":"running","message":"Checking the implementation"}},"prompt":"Review","model":"fixture-model","reasoningEffort":"high"}}}"#).unwrap();
    app.agent_message(0, &event);
    paint(&mut app);
    let key = app
        .agent
        .chat
        .session
        .history
        .iter()
        .find_map(|m| m.activity.as_ref().map(|a| a.key))
        .unwrap();
    assert!(
        app.agent
            .chat
            .transcript_controls
            .iter()
            .any(|(c, _)| *c == Control::SubagentOpen(key, 0))
    );
    app.agent.chat.draft.set_text("Keep my draft");
    app.press_agent(Control::Activity(key));
    paint(&mut app);
    app.press_agent(Control::SubagentAction(key, 0, SubagentAction::Interrupt));
    assert!(app.agent.chat.draft.text().starts_with("Keep my draft"));
    assert!(app.agent.chat.draft.text().contains("interrupt_agent"));
    assert!(app.agent.chat.draft.text().contains("child"));
    assert!(
        rpc.try_recv().is_err(),
        "preparing a request must not execute it"
    );
    app.press_agent(Control::SubagentOpen(key, 0));
    let request = rpc.try_recv().unwrap();
    assert_eq!(
        request.get("method").and_then(Json::as_str),
        Some("thread/read")
    );
    assert!(!request.compact().contains("approvalPolicy"));
    let root = app.agent_root().unwrap().to_string_lossy();
    let cwd = Json::String(root.into_owned()).compact();
    let id = request.get("id").unwrap().compact();
    app.agent_message(0, &Json::parse(&format!(r#"{{"id":{id},"result":{{"thread":{{"id":"child","parentThreadId":"fixture","cwd":{cwd},"agentNickname":"Reviewer","turns":[{{"id":"child-turn","items":[{{"type":"agentMessage","id":"reply","text":"Review result"}}]}}]}}}}}}"#)).unwrap());
    assert_eq!(app.agent.chat.subagent_parent.as_deref(), Some("fixture"));
    assert!(!app.agent_control_enabled(Control::Send));
    assert!(!app.agent_control_enabled(Control::Input));
    paint(&mut app);
    assert!(transcript_text(&mut app).contains("Review result"));
    assert!(app.agent_control_enabled(Control::SubagentRefresh));
    let child_tab = app.agent.sessions.active_tab();
    app.press_agent(Control::SubagentParent);
    assert!(app.agent.chat.draft.text().starts_with("Keep my draft"));
    assert!(app.agent.chat.session.busy());
    assert!(rpc.try_recv().is_err());
    app.press_agent(Control::ChatClose(child_tab));
    assert!(
        rpc.try_recv().is_err(),
        "closing a snapshot must not unload its model-owned agent"
    );
    shoot_if_asked(&mut app, "codex-subagents");
}
