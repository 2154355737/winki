//! Terminal authorization and lifecycle regression tests.

use super::*;
use crate::app::agent::Permission;
use winc_config::{AgentPermission, AgentTerminalAccess, Json};
use winit::keyboard::{Key, NamedKey};

fn setup(name: &str) -> (App, std::sync::mpsc::Receiver<Json>) {
    let mut app = app_with(&sample_folder(name), false);
    app.config.agent_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    app.agent.chat.session.preferences.permission = Permission::FullAccess;
    app.agent
        .chat
        .session
        .begin_test_turn("Run a finite command");
    (app, rpc)
}

fn success(reply: &Json) -> bool {
    reply
        .get("result")
        .unwrap()
        .get("success")
        .and_then(Json::as_bool)
        .unwrap()
}

fn call(id: &str, argv: Vec<String>) -> Json {
    Json::object([
        ("id", Json::String(id.into())),
        ("method", Json::String("item/tool/call".into())),
        (
            "params",
            Json::object([
                ("threadId", Json::String("fixture".into())),
                ("turnId", Json::String("fixture".into())),
                ("callId", Json::String(id.into())),
                ("tool", Json::String("run_in_ide_terminal".into())),
                (
                    "arguments",
                    Json::object([(
                        "argv",
                        Json::Array(argv.into_iter().map(Json::String).collect()),
                    )]),
                ),
            ]),
        ),
    ])
}

fn echo(text: &str, code: i32) -> Vec<String> {
    if cfg!(windows) {
        vec![
            "cmd.exe".into(),
            "/D".into(),
            "/C".into(),
            format!("echo {text}& exit /b {code}"),
        ]
    } else {
        vec![
            "/bin/sh".into(),
            "-c".into(),
            format!("echo {text}; exit {code}"),
        ]
    }
}

#[test]
fn terminal_behavior_disabled_and_confirmation_never_start_before_consent() {
    let (mut app, rpc) = setup("terminal-consent");
    app.config.agent_terminal_access = Some(AgentTerminalAccess::Disabled);
    app.agent_message(0, &call("disabled", echo("not-run", 0)));
    assert!(!success(&rpc.try_recv().unwrap()));
    assert_eq!(app.terminal.tab_count(), 0);

    app.config.agent_terminal_access = Some(AgentTerminalAccess::Confirm);
    let request = call("ask", echo("not-run", 0));
    app.agent_message(0, &request);
    assert!(app.overlays.alert.is_some());
    assert!(rpc.try_recv().is_err());
    assert_eq!(app.terminal.tab_count(), 0);
    // A retransmitted request must not replace the prompt or run twice.
    app.agent_message(0, &request);
    assert!(rpc.try_recv().is_err());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(!success(&rpc.try_recv().unwrap()));
    assert_eq!(app.terminal.tab_count(), 0);
    app.agent_terminal_decision(0, 1, true);
    assert!(rpc.try_recv().is_err());
    assert_eq!(app.terminal.tab_count(), 0);
}

#[test]
fn terminal_behavior_rechecks_policy_turn_and_server_when_approval_arrives() {
    for case in 0..4 {
        let (mut app, rpc) = setup(&format!("terminal-stale-{case}"));
        app.config.agent_terminal_access = Some(AgentTerminalAccess::Confirm);
        app.agent_message(0, &call("ask", echo("must-not-run", 0)));
        assert!(app.overlays.alert.is_some());
        match case {
            0 => app.config.agent_terminal_access = Some(AgentTerminalAccess::Disabled),
            1 => app.agent.chat.session.preferences.permission = Permission::ReadOnly,
            2 => {
                app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
            }
            _ => app.agent_terminal_decision(100, 1, true),
        }
        if case < 3 {
            // Enter is deliberately Cancel; only choosing Run once authorizes.
            app.agent_terminal_decision(0, 1, true);
            if case < 2 {
                assert!(!success(&rpc.try_recv().unwrap()));
            }
        }
        assert_eq!(app.terminal.tab_count(), 0);
    }
}

#[test]
fn terminal_behavior_unavailable_confirmation_fails_instead_of_hanging() {
    let (mut app, rpc) = setup("terminal-dialog-busy");
    app.config.agent_terminal_access = Some(AgentTerminalAccess::Confirm);
    app.show_alert(
        "Existing dialog",
        "",
        vec![crate::app::AlertButton::cancel("Cancel")],
        None,
        |_, _| None,
    );
    app.agent_message(0, &call("ask", echo("must-not-run", 0)));
    assert!(!success(&rpc.try_recv().unwrap()));
    assert_eq!(app.terminal.tab_count(), 0);
}

#[test]
fn terminal_behavior_default_permission_only_applies_to_new_chats() {
    for (configured, expected) in [
        (AgentPermission::ReadOnly, Permission::ReadOnly),
        (AgentPermission::Workspace, Permission::Workspace),
        (
            AgentPermission::UnattendedWorkspace,
            Permission::UnattendedWorkspace,
        ),
        (AgentPermission::FullAccess, Permission::FullAccess),
    ] {
        let mut app = app_with(&sample_folder("terminal-new-default"), false);
        app.config.agent_enabled = Some(true);
        app.config.agent_default_permission = Some(configured);
        app.run_action(Action::ToggleAgent);
        assert_eq!(app.agent.chat.session.preferences.permission, expected);
        let original = app.agent.sessions.active_tab();
        app.config.agent_default_permission = Some(AgentPermission::ReadOnly);
        assert_eq!(app.agent.chat.session.preferences.permission, expected);
        new_local_chat(&mut app);
        assert_eq!(
            app.agent.chat.session.preferences.permission,
            Permission::ReadOnly
        );
        app.press_agent(Control::ChatTab(original));
        assert_eq!(app.agent.chat.session.preferences.permission, expected);
    }
}

fn attach_helper(app: &mut App) {
    let exe = std::env::current_exe().unwrap();
    let helper = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("winc-pty{}", std::env::consts::EXE_SUFFIX));
    assert!(
        helper.is_file(),
        "build winc-pty before running this integration test"
    );
    app.attach_test_terminal_helper(&helper);
}

fn wait_result(app: &mut App, rpc: &std::sync::mpsc::Receiver<Json>) -> Json {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        app.poll_terminal();
        app.sync_terminal();
        if let Ok(reply) = rpc.try_recv() {
            return reply;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "terminal completion timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires a built winc-pty; starts real local commands"]
fn terminal_behavior_real_helper_lifecycle_matrix_preserves_results_and_user_tabs() {
    for reuse in [false, true] {
        for close in [false, true] {
            let (mut app, rpc) = setup(&format!("terminal-lifecycle-{reuse}-{close}"));
            app.config.agent_terminal_reuse = Some(reuse);
            app.config.agent_terminal_auto_close = Some(close);
            attach_helper(&mut app);
            // Use a real user shell so helper and UI agree on its lifetime.
            app.config.terminal_shell =
                Some(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.into());
            app.new_terminal_tab();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while app.terminal.tab_count() == 0 {
                app.poll_terminal();
                app.sync_terminal();
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let user = app.terminal.tabs[0].id;
            app.agent_message(0, &call("first", echo("first-command-output", 0)));
            let first = wait_result(&mut app, &rpc);
            assert!(success(&first), "{}", first.compact());
            assert!(first.compact().contains("first-command-output"));
            assert!(app.terminal.tabs.iter().any(|t| t.id == user));
            app.agent_message(0, &call("second", echo("second-command-output", 7)));
            let second = wait_result(&mut app, &rpc);
            assert!(!success(&second));
            assert!(
                second.compact().contains("second-command-output"),
                "reuse={reuse}, close={close}: {}",
                second.compact()
            );
            let payload = second
                .get("result")
                .unwrap()
                .get("contentItems")
                .unwrap()
                .as_array()
                .unwrap()[0]
                .get("text")
                .unwrap()
                .as_str()
                .unwrap();
            assert_eq!(
                Json::parse(payload)
                    .unwrap()
                    .get("exitCode")
                    .and_then(Json::as_number),
                Some(7.0)
            );
            let tasks = app.terminal.tabs.iter().filter(|t| t.id != user).count();
            assert_eq!(
                tasks,
                if close {
                    0
                } else if reuse {
                    1
                } else {
                    2
                }
            );
            assert!(app.terminal.tabs.iter().any(|t| t.id == user));
            let activities: Vec<_> = app
                .agent
                .chat
                .session
                .history
                .iter()
                .filter_map(|m| m.activity.as_ref())
                .collect();
            assert_eq!(activities.len(), 2);
            assert_eq!(activities[0].exit, Some(0));
            assert_eq!(activities[1].exit, Some(7));
            assert!(activities[0].output.contains("first-command-output"));
            assert!(activities[1].output.contains("second-command-output"));
        }
    }
}

#[test]
#[ignore = "requires a built winc-pty; starts real local commands"]
fn terminal_behavior_real_helper_confirmation_and_cancellation() {
    let (mut app, rpc) = setup("terminal-confirm-real");
    app.config.agent_terminal_access = Some(AgentTerminalAccess::Confirm);
    app.config.agent_terminal_auto_close = Some(true);
    attach_helper(&mut app);
    app.agent_message(0, &call("ask", echo("approved-once", 0)));
    assert_eq!(app.terminal.tab_count(), 0);
    assert!(app.alert_key(&Key::Character("r".into()), true));
    assert!(app.overlays.alert.is_none());
    let result = wait_result(&mut app, &rpc);
    assert!(success(&result));
    assert!(result.compact().contains("approved-once"));
    assert_eq!(app.terminal.tab_count(), 0);
    assert!(rpc.try_recv().is_err());

    attach_helper(&mut app);
    let argv = if cfg!(windows) {
        vec![
            "cmd.exe".into(),
            "/D".into(),
            "/C".into(),
            "ping -n 30 127.0.0.1 >nul".into(),
        ]
    } else {
        vec!["/bin/sh".into(), "-c".into(), "sleep 30".into()]
    };
    app.config.agent_terminal_access = Some(AgentTerminalAccess::FullAccess);
    app.agent_message(0, &call("cancel", argv));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.terminal.tab_count() == 0 {
        app.poll_terminal();
        app.sync_terminal();
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"interrupted"}}}"#).unwrap());
    assert_eq!(app.terminal.tab_count(), 0);
    assert!(!app.agent.chat.session.busy());
}

#[test]
#[ignore = "requires a built winc-pty and WINC_PTY; starts real local commands"]
fn terminal_behavior_real_helper_reopens_after_auto_close() {
    let (mut app, rpc) = setup("terminal-auto-reopen");
    app.config.agent_terminal_auto_close = Some(true);
    app.config.agent_terminal_reuse = Some(true);
    attach_helper(&mut app);
    for id in ["one", "two"] {
        let focus = app.focus;
        app.agent_message(0, &call(id, echo(id, 0)));
        let reply = wait_result(&mut app, &rpc);
        assert!(success(&reply), "{}", reply.compact());
        assert_eq!(app.terminal.tab_count(), 0);
        assert_eq!(app.focus, focus);
    }
}

#[test]
#[ignore = "requires a built winc-pty; starts real local commands"]
fn terminal_behavior_real_helper_reuses_only_the_owning_chat_and_group() {
    use crate::app::terminal::Dock;
    let (mut app, rpc) = setup("terminal-chat-isolation");
    app.config.agent_terminal_reuse = Some(true);
    attach_helper(&mut app);
    let first_chat = app.agent.sessions.active_tab();
    app.agent_message(0, &call("first", echo("first-chat", 0)));
    assert!(success(&wait_result(&mut app, &rpc)));
    let first_terminal = app.terminal.tabs[0].id;

    new_local_chat(&mut app);
    app.agent.chat.session.preferences.permission = Permission::FullAccess;
    app.agent
        .chat
        .session
        .begin_test_turn_in("Independent command", "other-fixture");
    let other_call = Json::parse(
        &call("other", echo("other-chat", 0))
            .compact()
            .replace("\"fixture\"", "\"other-fixture\""),
    )
    .unwrap();
    app.agent_message(0, &other_call);
    assert!(success(&wait_result(&mut app, &rpc)));
    assert_eq!(app.terminal.tab_count(), 2);
    let other_terminal = app
        .terminal
        .tabs
        .iter()
        .find(|t| t.id != first_terminal)
        .unwrap()
        .id;

    // The user's dock placement survives reuse, even outside the active group.
    app.terminal.insert_group(1, Dock::Other);
    let index = app
        .terminal
        .tabs
        .iter()
        .position(|t| t.id == first_terminal)
        .unwrap();
    let moved = app.terminal.tabs.remove(index);
    app.terminal.place_tab(1, moved, None);
    app.press_agent(Control::ChatTab(first_chat));
    app.agent_message(0, &call("again", echo("first-chat-again", 0)));
    assert!(success(&wait_result(&mut app, &rpc)));
    assert_eq!(app.terminal.tab_count(), 2);
    assert_eq!(app.terminal.group_of(other_terminal), Some(0));
    assert_eq!(app.terminal.group_tabs(1).len(), 1);
    assert_ne!(app.terminal.group_tabs(1)[0].id, first_terminal);
    assert!(
        app.terminal.group_tabs(1)[0]
            .name
            .contains("first-chat-again")
    );

    app.config.agent_terminal_auto_close = Some(true);
    app.agent_message(0, &call("background-cancel", echo("canceled", 0)));
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"interrupted"}}}"#).unwrap());
    assert_eq!(app.terminal.tab_count(), 1);
    assert!(app.terminal.all_tabs().any(|tab| tab.id == other_terminal));
}
