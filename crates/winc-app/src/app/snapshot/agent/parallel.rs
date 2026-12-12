use super::{new_local_chat, *};
use crate::app::MenuCommand;
use crate::app::agent::ChatActivity;
use winc_config::Json;

fn event(app: &mut App, raw: &str) {
    app.agent_message(0, &Json::parse(raw).unwrap());
}

fn reply(app: &mut App, request: &Json, result: &str) {
    let id = request.get("id").unwrap().compact();
    event(app, &format!(r#"{{"id":{id},"result":{result}}}"#));
}

fn thread_reply(app: &mut App, request: &Json, thread: &str) {
    reply(
        app,
        request,
        &format!(
            r#"{{"thread":{{"id":"{thread}","name":"Test chat"}},"sandbox":{{"type":"workspaceWrite"}},"approvalPolicy":"on-request"}}"#
        ),
    );
}

fn turn_reply(app: &mut App, request: &Json, turn: &str) {
    reply(app, request, &format!(r#"{{"turn":{{"id":"{turn}"}}}}"#));
}

fn param<'a>(request: &'a Json, name: &str) -> &'a str {
    request
        .get("params")
        .unwrap()
        .get(name)
        .unwrap()
        .as_str()
        .unwrap()
}

fn client(name: &str) -> App {
    let mut app = app_with(&sample_folder(name), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app
}

#[test]
fn codex_chat_title_is_generated_and_persisted_without_touching_the_chat() {
    let mut app = client("agent-chat-title-after-send");
    let rpc = app.agent.capture_rpc();
    let key = app.agent.sessions.active_tab();
    let new_chat = winc_i18n::t!("agent-new");
    assert_eq!(app.agent_chat_title(key), new_chat);

    let attachment = app.agent_root().unwrap().join("title-fixture.png");
    let prompt = format!(
        "[workspace.dependencies]\nwinc-app = {{ path = \"crates/winc-app\" }}\n这啥意思\n![image](<{}>)",
        attachment.to_string_lossy().replace('\\', "/")
    );
    app.agent.chat.draft.set_text(&prompt);
    assert_eq!(app.agent_chat_title(key), new_chat);
    assert!(rpc.try_recv().is_err());

    app.press_agent(Control::Send);
    let initialize = rpc.try_recv().unwrap();
    reply(&mut app, &initialize, "{}");
    rpc.try_recv().unwrap(); // initialized
    rpc.try_recv().unwrap(); // model/list
    let start = rpc.try_recv().unwrap();
    reply(
        &mut app,
        &start,
        r#"{"thread":{"id":"thread-a","preview":"[workspace.dependencies]"},"sandbox":{"type":"workspaceWrite"},"approvalPolicy":"on-request"}"#,
    );
    let turn = rpc.try_recv().unwrap();
    assert_eq!(app.agent_chat_title(key), new_chat);
    turn_reply(&mut app, &turn, "turn-a");
    assert_eq!(
        app.agent_chat_title(key),
        new_chat,
        "pasted code is not a title"
    );
    let config = rpc.try_recv().unwrap();
    assert_eq!(config.get("method").unwrap().as_str(), Some("config/read"));
    reply(
        &mut app,
        &config,
        r#"{"config":{"mcp_servers":{"fixture":{"enabled":true}}}}"#,
    );
    let title_thread = rpc.try_recv().unwrap();
    assert_eq!(
        title_thread.get("method").unwrap().as_str(),
        Some("thread/start")
    );
    assert_eq!(param(&title_thread, "permissions"), ":read-only");
    assert_eq!(param(&title_thread, "approvalPolicy"), "never");
    assert_eq!(
        title_thread
            .get("params")
            .unwrap()
            .get("ephemeral")
            .unwrap()
            .as_bool(),
        Some(true)
    );
    assert_eq!(
        title_thread
            .get("params")
            .unwrap()
            .get("environments")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        title_thread
            .get("params")
            .unwrap()
            .get("config")
            .unwrap()
            .get("mcp_servers")
            .unwrap()
            .get("fixture")
            .unwrap()
            .get("enabled")
            .unwrap()
            .as_bool(),
        Some(false)
    );
    reply(
        &mut app,
        &title_thread,
        r#"{"thread":{"id":"title-a","ephemeral":true},"sandbox":{"type":"readOnly"},"approvalPolicy":"never"}"#,
    );
    let title_turn = rpc.try_recv().unwrap();
    assert_eq!(param(&title_turn, "threadId"), "title-a");
    assert!(title_turn.compact().contains("workspace.dependencies"));
    assert!(!title_turn.compact().contains("title-fixture.png"));
    assert!(
        title_turn
            .get("params")
            .unwrap()
            .get("outputSchema")
            .is_some()
    );
    turn_reply(&mut app, &title_turn, "title-turn-a");
    new_local_chat(&mut app);
    let other = app.agent.sessions.active_tab();
    app.agent.chat.draft.set_text("Another unsent message");
    event(
        &mut app,
        r#"{"method":"item/completed","params":{"threadId":"title-a","turnId":"title-turn-a","item":{"type":"agentMessage","id":"title-output","text":"{\"title\":\"解释 Cargo 工作区依赖\"}"}}}"#,
    );
    event(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"title-a","turn":{"id":"title-turn-a","status":"completed"}}}"#,
    );
    let set = rpc.try_recv().unwrap();
    assert_eq!(set.get("method").unwrap().as_str(), Some("thread/name/set"));
    assert_eq!(param(&set, "threadId"), "thread-a");
    assert_eq!(param(&set, "name"), "解释 Cargo 工作区依赖");
    let unsubscribe = rpc.try_recv().unwrap();
    assert_eq!(
        unsubscribe.get("method").unwrap().as_str(),
        Some("thread/unsubscribe")
    );
    assert_eq!(param(&unsubscribe, "threadId"), "title-a");
    reply(&mut app, &set, "{}");
    assert_eq!(app.agent_chat_title(key), "解释 Cargo 工作区依赖");
    assert_eq!(app.agent_chat_title(other), new_chat);
    assert_eq!(app.agent.sessions.active_tab(), other);
    assert_eq!(app.agent.chat.draft.text(), "Another unsent message");
    app.press_agent(Control::ChatTab(key));
    assert!(
        app.agent.chat.session.busy(),
        "title generation does not finish the real turn"
    );
    assert_eq!(app.agent.chat.session.history.len(), 1);
    assert_eq!(app.agent.chat.session.history[0].text, prompt);
    app.agent.chat.draft.set_text("Unsent follow-up");
    assert_eq!(app.agent_chat_title(key), "解释 Cargo 工作区依赖");
}

#[test]
fn codex_native_title_updates_a_background_tab_without_generating_another() {
    let mut app = client("agent-native-chat-title");
    let rpc = app.agent.capture_rpc();
    app.agent.prime_rpc();
    event(&mut app, r#"{"id":1,"result":{}}"#);
    rpc.try_recv().unwrap();
    rpc.try_recv().unwrap();

    let a = app.agent.sessions.active_tab();
    let prompt = "功能不够详细没有区分各种工具的使用情况和执行结果\n这里是额外上下文";
    app.agent.chat.draft.set_text(prompt);
    assert_eq!(app.agent_chat_title(a), winc_i18n::t!("agent-new"));
    app.press_agent(Control::Send);
    let start = rpc.try_recv().unwrap();
    reply(
        &mut app,
        &start,
        r#"{"thread":{"id":"thread-a","name":"工具使用明细"},"sandbox":{"type":"workspaceWrite"},"approvalPolicy":"on-request"}"#,
    );
    assert_eq!(app.agent_chat_title(a), "工具使用明细");
    let turn = rpc.try_recv().unwrap();
    turn_reply(&mut app, &turn, "turn-a");
    assert_eq!(app.agent.chat.session.history[0].text, prompt);
    event(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"thread-a","turn":{"id":"turn-a","status":"completed"}}}"#,
    );

    new_local_chat(&mut app);
    let b = app.agent.sessions.active_tab();
    app.agent.chat.draft.set_text("Another chat");
    event(
        &mut app,
        r#"{"method":"thread/name/updated","params":{"threadId":"other","threadName":"Unrelated"}}"#,
    );
    assert_eq!(app.agent_chat_title(a), "工具使用明细");

    app.frame.dirty = false;
    event(
        &mut app,
        r#"{"method":"thread/name/updated","params":{"threadId":"thread-a","threadName":"区分 MCP 工具用量"}}"#,
    );
    assert_eq!(app.agent_chat_title(a), "区分 MCP 工具用量");
    assert_eq!(app.agent_chat_title(b), winc_i18n::t!("agent-new"));
    assert_eq!(app.agent.sessions.active_tab(), b);
    assert!(
        app.frame.dirty,
        "an idle background tab still redraws its new title"
    );

    event(
        &mut app,
        r#"{"method":"thread/name/updated","params":{"threadId":"thread-a"}}"#,
    );
    assert_eq!(app.agent_chat_title(a), winc_i18n::t!("agent-new"));
    assert!(
        rpc.try_recv().is_err(),
        "reading names does not start extra turns"
    );
}

#[test]
fn codex_parallel_replies_and_approvals_stay_with_their_originating_tab() {
    let mut app = client("agent-parallel-streams");
    let rpc = app.agent.capture_rpc();
    let take = |method| {
        let message = rpc
            .try_recv()
            .unwrap_or_else(|_| panic!("missing {method}"));
        assert_eq!(message.get("method").and_then(Json::as_str), Some(method));
        message
    };
    let a = app.agent.sessions.active_tab();
    app.agent.chat.draft.set_text("Prompt A");
    app.press_agent(Control::Send);
    let initialize = take("initialize");
    assert!(app.agent_control_enabled(Control::New));
    assert!(!app.agent_control_enabled(Control::ChatClose(a)));

    new_local_chat(&mut app);
    let b = app.agent.sessions.active_tab();
    assert_ne!(a, b);
    app.agent.chat.draft.set_text("Prompt B");
    app.press_agent(Control::Send);
    assert!(
        rpc.try_recv().is_err(),
        "shared initialization must only run once"
    );

    reply(&mut app, &initialize, "{}");
    take("initialized");
    take("model/list");
    let start_b = take("thread/start");
    let start_a = take("thread/start");
    assert_ne!(start_a.get("id"), start_b.get("id"));
    thread_reply(&mut app, &start_a, "thread-a");
    thread_reply(&mut app, &start_b, "thread-b");
    let turn_a = take("turn/start");
    let turn_b = take("turn/start");
    assert_eq!(param(&turn_a, "threadId"), "thread-a");
    assert_eq!(param(&turn_b, "threadId"), "thread-b");
    assert_ne!(turn_a.get("id"), turn_b.get("id"));
    assert!(turn_a.compact().contains("Prompt A"));
    assert!(turn_b.compact().contains("Prompt B"));
    turn_reply(&mut app, &turn_b, "turn-b");
    turn_reply(&mut app, &turn_a, "turn-a");
    assert_eq!(app.agent.sessions.active_tab(), b);
    assert!(app.agent.chat.draft.text().is_empty());

    event(
        &mut app,
        r#"{"method":"item/agentMessage/delta","params":{"threadId":"thread-b","turnId":"turn-b","itemId":"same-item","delta":"Only B"}}"#,
    );
    app.frame.dirty = false;
    for _ in 0..256 {
        event(
            &mut app,
            r#"{"method":"item/agentMessage/delta","params":{"threadId":"thread-a","turnId":"turn-a","itemId":"same-item","delta":"Only A "}}"#,
        );
    }
    assert!(
        !app.frame.dirty,
        "offscreen stream chunks must not redraw the visible chat"
    );
    assert_eq!(
        app.agent.chat.session.history.back().unwrap().text,
        "Only B"
    );
    event(
        &mut app,
        r#"{"id":"approve-a","method":"item/commandExecution/requestApproval","params":{"threadId":"thread-a","turnId":"turn-a","command":"git status"}}"#,
    );
    assert_eq!(app.agent.sessions.active_tab(), b);
    assert!(app.agent.chat.session.approval().is_none());
    assert!(app.agent_chat_activity(a) == ChatActivity::Waiting);
    assert!(app.frame.dirty, "a newly waiting tab must be indicated");

    app.press_agent(Control::Send);
    let stop = take("turn/interrupt");
    assert_eq!(param(&stop, "threadId"), "thread-b");
    assert_eq!(param(&stop, "turnId"), "turn-b");
    event(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"thread-b","turn":{"id":"turn-b","status":"interrupted"}}}"#,
    );
    assert!(app.agent_chat_activity(b) == ChatActivity::Idle);
    assert!(app.agent_chat_activity(a) == ChatActivity::Waiting);
    app.press_agent(Control::ChatTab(a));
    assert_eq!(app.agent.sessions.active_tab(), a);
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(
        app.agent
            .chat
            .session
            .history
            .iter()
            .any(|m| m.text == "Only A ".repeat(256))
    );
    let approval = app.agent.chat.session.approval().unwrap().key;
    app.press_agent(Control::Deny(approval));
    let reply = rpc.try_recv().unwrap();
    assert_eq!(reply.get("id").and_then(Json::as_str), Some("approve-a"));
    assert!(app.agent.chat.session.busy());
}

#[test]
fn codex_stop_during_thread_start_keeps_other_tab_and_never_submits_the_cancelled_prompt() {
    let mut app = client("agent-parallel-stop");
    let rpc = app.agent.capture_rpc();
    app.agent.prime_rpc();
    event(&mut app, r#"{"id":1,"result":{}}"#);
    rpc.try_recv().unwrap();
    rpc.try_recv().unwrap();
    app.agent.chat.draft.set_text("Cancel before turn start");
    app.press_agent(Control::Send);
    let request = rpc.try_recv().unwrap();
    app.press_agent(Control::Send);
    let a = app.agent.sessions.active_tab();
    new_local_chat(&mut app);
    app.agent.chat.draft.set_text("Send this");
    app.press_agent(Control::Send);
    let other = rpc.try_recv().unwrap();
    thread_reply(&mut app, &request, "cancelled");
    assert!(rpc.try_recv().is_err());
    thread_reply(&mut app, &other, "other");
    assert_eq!(param(&rpc.try_recv().unwrap(), "threadId"), "other");
    app.press_agent(Control::ChatTab(a));
    assert_eq!(app.agent.chat.draft.text(), "Cancel before turn start");
    assert!(!app.agent.chat.session.busy());
}

#[test]
fn codex_worktree_choice_is_lazy_and_background_results_target_the_requesting_chat() {
    let mut app = client("agent-parallel-worktree-owner");
    let rpc = app.agent.capture_rpc();
    app.agent.prime_rpc();
    event(&mut app, r#"{"id":1,"result":{}}"#);
    rpc.try_recv().unwrap();
    rpc.try_recv().unwrap();
    app.press_agent(Control::New);
    app.run_menu_command(MenuCommand::AgentNewWorktreeChat);
    let key = app.agent.sessions.active_tab();
    assert!(app.agent_worktree_path(key).is_none());
    app.agent.chat.draft.set_text("Isolated prompt");
    assert_eq!(
        app.agent_chat_title(key),
        winc_i18n::t!("agent-new-worktree")
    );
    assert!(
        rpc.try_recv().is_err(),
        "choosing a workspace must not start Codex"
    );
    let isolated = sample_folder("agent-parallel-worktree");
    app.agent.set_pending_worktree_for_test("Isolated prompt");
    new_local_chat(&mut app);
    let local = app.agent.sessions.active_tab();
    app.agent.chat.draft.set_text("Local draft is unchanged");
    app.agent_worktree_ready(0, key, Ok(isolated.clone()));
    let request = rpc.try_recv().unwrap();
    assert_eq!(
        request.get("method").and_then(Json::as_str),
        Some("thread/start")
    );
    assert_eq!(std::path::Path::new(param(&request, "cwd")), isolated);
    assert_eq!(app.agent.sessions.active_tab(), local);
    assert_eq!(app.agent.chat.draft.text(), "Local draft is unchanged");
    assert_eq!(app.agent_worktree_path(key), Some(isolated.as_path()));
}

#[test]
fn codex_disconnect_keeps_both_drafts_without_replaying_either() {
    let mut app = client("agent-parallel-disconnect");
    let rpc = app.agent.capture_rpc();
    let a = app.agent.sessions.active_tab();
    app.agent.chat.draft.set_text("Draft on A");
    app.press_agent(Control::Send);
    assert_eq!(
        rpc.try_recv().unwrap().get("method").and_then(Json::as_str),
        Some("initialize")
    );
    new_local_chat(&mut app);
    let b = app.agent.sessions.active_tab();
    app.agent.chat.draft.set_text("Draft on B");
    app.press_agent(Control::Send);
    app.agent_closed(0, Some(std::io::ErrorKind::BrokenPipe));
    assert_eq!(app.agent.chat.draft.text(), "Draft on B");
    assert!(app.agent_chat_activity(b) == ChatActivity::Idle);
    app.press_agent(Control::ChatTab(a));
    assert_eq!(app.agent.chat.draft.text(), "Draft on A");
    assert!(app.agent_chat_activity(a) == ChatActivity::Idle);
    let next = app.agent.capture_rpc();
    app.agent.prime_rpc();
    event(&mut app, r#"{"id":1,"result":{}}"#);
    assert_eq!(
        next.try_recv()
            .unwrap()
            .get("method")
            .and_then(Json::as_str),
        Some("initialized")
    );
    assert_eq!(
        next.try_recv()
            .unwrap()
            .get("method")
            .and_then(Json::as_str),
        Some("model/list")
    );
    assert!(next.try_recv().is_err(), "do not resend either draft");
}

#[test]
fn queued_messages_auto_send_in_their_background_chat_without_touching_the_active_draft() {
    let mut app = client("agent-background-queue");
    let rpc = app.agent.capture_rpc();
    app.agent.chat.draft.set_text("first");
    app.press_agent(Control::Send);
    let initialize = rpc.try_recv().unwrap();
    reply(&mut app, &initialize, "{}");
    rpc.try_recv().unwrap(); // initialized
    rpc.try_recv().unwrap(); // model/list
    let start = rpc.try_recv().unwrap();
    thread_reply(&mut app, &start, "queue-thread");
    let first = rpc.try_recv().unwrap();
    turn_reply(&mut app, &first, "first-turn");
    // Discard the unrelated title-generation config request.
    let _ = rpc.try_recv();
    app.agent.chat.draft.set_text("queued follow-up");
    app.press_agent(Control::Input);
    let a = app.agent.sessions.active_tab();
    new_local_chat(&mut app);
    let b = app.agent.sessions.active_tab();
    app.agent
        .chat
        .draft
        .set_text("untouched draft in another chat");
    event(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"queue-thread","turn":{"id":"first-turn","status":"completed"}}}"#,
    );
    let queued = rpc.try_recv().unwrap();
    assert_eq!(
        queued.get("method").and_then(Json::as_str),
        Some("turn/start")
    );
    assert_eq!(param(&queued, "threadId"), "queue-thread");
    assert!(queued.compact().contains("queued follow-up"));
    assert_eq!(app.agent.sessions.active_tab(), b);
    assert_eq!(
        app.agent.chat.draft.text(),
        "untouched draft in another chat"
    );
    turn_reply(&mut app, &queued, "follow-up-turn");
    app.press_agent(Control::ChatTab(a));
    assert!(app.agent.chat.session.queue.is_empty());
    assert!(
        app.agent
            .chat
            .session
            .history
            .iter()
            .any(|m| m.text == "queued follow-up")
    );
    app.press_agent(Control::ChatTab(b));
    assert_eq!(
        app.agent.chat.draft.text(),
        "untouched draft in another chat"
    );
}
