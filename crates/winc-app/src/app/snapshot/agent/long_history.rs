use super::*;
use winc_config::Json;
use winit::event::TouchPhase;

#[test]
fn command_output_budget_should_not_remove_scrollable_conversation() {
    let mut app = app_with(&sample_folder("chat-scroll-budget-diagnostic"), true);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    app.run_action(Action::ToggleAgent);
    app.agent
        .chat
        .session
        .begin_test_turn("Earlier question must remain accessible");
    for i in 0..25 {
        app.agent.chat.session.add(
            Role::Codex,
            format!("Earlier answer {i}: {}", "conversation ".repeat(12)),
        );
    }
    paint(&mut app);
    let history = app.agent_parts().unwrap().history;
    app.on_mouse_move(center(history).0, center(history).1);
    assert!(app.agent.chat.max_scroll > 0.0);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 4.0), TouchPhase::Moved);
    paint(&mut app);
    assert!(
        app.agent.chat.from_end > 0.0,
        "upward wheel works during an active turn"
    );
    eprintln!(
        "BEFORE: messages={}, max_scroll={}, from_end={}",
        app.agent.chat.session.history.len(),
        app.agent.chat.max_scroll,
        app.agent.chat.from_end
    );

    for i in 0..32 {
        let event = Json::object([
            ("method", Json::String("item/completed".into())),
            (
                "params",
                Json::object([
                    ("threadId", Json::String("fixture".into())),
                    ("turnId", Json::String("fixture".into())),
                    (
                        "item",
                        Json::object([
                            ("id", Json::String(format!("command-{i}"))),
                            ("type", Json::String("commandExecution".into())),
                            ("command", Json::String(format!("echo command-{i}"))),
                            ("status", Json::String("completed".into())),
                            ("exitCode", Json::Number(0.0)),
                            ("aggregatedOutput", Json::String("x".repeat(4096))),
                        ]),
                    ),
                ]),
            ),
        ]);
        app.agent_message(0, &event);
    }
    paint(&mut app);
    let retained = app
        .agent
        .chat
        .session
        .history
        .iter()
        .any(|m| m.text.contains("Earlier question"));
    eprintln!(
        "AFTER: messages={}, original_question_retained={}, max_scroll={}, from_end={}",
        app.agent.chat.session.history.len(),
        retained,
        app.agent.chat.max_scroll,
        app.agent.chat.from_end
    );

    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 4.0), TouchPhase::Moved);
    paint(&mut app);
    eprintln!(
        "AFTER_WHEEL: max_scroll={}, from_end={}",
        app.agent.chat.max_scroll, app.agent.chat.from_end
    );
    assert!(
        retained,
        "command output evicted the earlier conversation; wheel cannot recover deleted messages"
    );
    assert!(app.agent.chat.max_scroll > 0.0);
}

#[test]
fn long_transcript_reuses_rows_and_keeps_full_selection_across_scroll_and_append() {
    let mut app = app_with(&sample_folder("chat-long-cached-rows"), true);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    app.run_action(Action::ToggleAgent);
    for i in 0..1200 {
        app.agent.chat.session.add(
            Role::User,
            format!("Question {i}: {}", "long conversation ".repeat(6)),
        );
    }
    let start = std::time::Instant::now();
    paint(&mut app);
    let first = start.elapsed();
    assert_eq!(app.agent.chat.session.history.len(), 1200);
    assert_eq!(app.agent.chat.rows.measured, 1200);
    let (x, y) = center(app.agent_parts().unwrap().history);
    app.on_mouse_move(x, y);
    let start = std::time::Instant::now();
    for _ in 0..5 {
        app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 4.0), TouchPhase::Moved);
        paint(&mut app);
        assert_eq!(
            app.agent.chat.rows.measured, 0,
            "scroll must not rewrap unchanged rows"
        );
    }
    eprintln!(
        "LONG_CHAT: 1200 rows, initial={first:?}, cached_scroll_average={:?}",
        start.elapsed() / 5
    );
    let top = app.agent.chat.max_scroll - app.agent.chat.from_end;
    app.agent
        .chat
        .session
        .add(Role::User, "Question 1200: new tail");
    paint(&mut app);
    assert_eq!(
        app.agent.chat.rows.measured, 1,
        "append measures only the new row"
    );
    assert_eq!(app.agent.chat.max_scroll - app.agent.chat.from_end, top);
    let all = transcript_text(&mut app);
    assert!(all.starts_with("Question 0:"));
    assert!(all.ends_with("Question 1200: new tail"));
    let previous_width = app.agent_parts().unwrap().history.w;
    let previous_measurements = app.agent.chat.rows.total_measured;
    app.drag_agent_width(Some(app.layout.agent.w + 80.0));
    assert_ne!(app.agent_parts().unwrap().history.w, previous_width);
    paint(&mut app);
    assert!(
        app.agent.chat.rows.total_measured > previous_measurements,
        "resize invalidates wrapping"
    );
    assert!(transcript_text(&mut app).contains("Question 1199:"));
}

#[test]
fn long_utf8_replies_are_not_truncated_on_stream_or_completion() {
    let mut app = app_with(&sample_folder("chat-long-utf8-reply"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let prompt = "问题".repeat(20_000);
    app.agent.chat.session.begin_test_turn(&prompt);
    assert_eq!(app.agent.chat.session.history[0].text, prompt);
    let chunk = "完整回复🦀\n".repeat(400);
    for _ in 0..20 {
        let params = Json::object([
            ("threadId", Json::String("fixture".into())),
            ("turnId", Json::String("fixture".into())),
            ("itemId", Json::String("reply".into())),
            ("delta", Json::String(chunk.clone())),
        ]);
        app.agent_message(
            0,
            &Json::object([
                ("method", Json::String("item/agentMessage/delta".into())),
                ("params", params),
            ]),
        );
    }
    let expected = chunk.repeat(20);
    assert_eq!(
        app.agent.chat.session.history.back().unwrap().text,
        expected
    );
    let completed = Json::object([
        ("method", Json::String("item/completed".into())),
        (
            "params",
            Json::object([
                ("threadId", Json::String("fixture".into())),
                ("turnId", Json::String("fixture".into())),
                (
                    "item",
                    Json::object([
                        ("id", Json::String("reply".into())),
                        ("type", Json::String("agentMessage".into())),
                        ("text", Json::String(expected.clone())),
                    ]),
                ),
            ]),
        ),
    ]);
    app.agent_message(0, &completed);
    assert_eq!(
        app.agent.chat.session.history.back().unwrap().text,
        expected
    );
    assert_eq!(app.agent.chat.session.history.len(), 2);
}

#[test]
fn older_history_keeps_the_visible_message_and_routes_late_pages_to_their_chat() {
    let mut app = app_with(&sample_folder("chat-history-page-anchor"), true);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    app.agent.prime_rpc();
    app.agent_message(0, &Json::parse(r#"{"id":1,"result":{}}"#).unwrap());
    while rpc.try_recv().is_ok() {}
    let response = |app: &mut App, request: &Json, result: Json| {
        app.agent_message(
            0,
            &Json::object([
                ("id", request.get("id").unwrap().clone()),
                ("result", result),
            ]),
        );
    };
    let items = |prefix: &str| {
        Json::Array(
            (0..20)
                .map(|i| {
                    Json::object([
                        ("type", Json::String("userMessage".into())),
                        (
                            "content",
                            Json::Array(vec![Json::object([
                                ("type", Json::String("text".into())),
                                (
                                    "text",
                                    Json::String(format!(
                                        "{prefix} {i}: {}",
                                        "conversation ".repeat(10)
                                    )),
                                ),
                            ])]),
                        ),
                    ])
                })
                .collect(),
        )
    };
    let turn = |id: &str, prefix: &str| {
        Json::object([("id", Json::String(id.into())), ("items", items(prefix))])
    };
    let cwd = Json::String(app.agent_root().unwrap().to_string_lossy().into_owned());
    app.press_agent(Control::Sessions);
    let list = rpc.try_recv().unwrap();
    assert_eq!(
        list.get("method").and_then(Json::as_str),
        Some("thread/list")
    );
    response(
        &mut app,
        &list,
        Json::object([(
            "data",
            Json::Array(vec![Json::object([
                ("id", Json::String("saved".into())),
                ("cwd", cwd.clone()),
            ])]),
        )]),
    );
    app.press_agent(Control::SessionOpen(0));
    let resume = rpc.try_recv().unwrap();
    response(
        &mut app,
        &resume,
        Json::object([
            (
                "sandbox",
                Json::object([("type", Json::String("workspaceWrite".into()))]),
            ),
            ("approvalPolicy", Json::String("on-request".into())),
            (
                "thread",
                Json::object([("id", Json::String("saved".into())), ("cwd", cwd)]),
            ),
            (
                "initialTurnsPage",
                Json::object([
                    ("data", Json::Array(vec![turn("latest", "Latest")])),
                    ("nextCursor", Json::String("older".into())),
                ]),
            ),
        ]),
    );
    paint(&mut app);
    let key = app.agent.chat.session.history[0].key;
    let tab = app.agent.sessions.active_tab();
    let (x, y) = center(app.agent_parts().unwrap().history);
    assert!(app.scroll_agent(x, y, -1_000_000.0));
    paint(&mut app);
    let old_y = app
        .agent
        .chat
        .bubbles
        .iter()
        .find(|(k, _)| *k == key)
        .unwrap()
        .1
        .y
        - app.agent.chat.max_scroll
        + app.agent.chat.from_end;
    let older = rpc.try_recv().unwrap();
    assert_eq!(
        older.get("method").and_then(Json::as_str),
        Some("thread/turns/list")
    );
    assert!(older.get("id").unwrap().as_number().unwrap() >= (1u64 << 32) as f64);
    response(
        &mut app,
        &older,
        Json::object([
            ("data", Json::Array(vec![turn("older", "Older")])),
            ("nextCursor", Json::String("oldest".into())),
        ]),
    );
    paint(&mut app);
    let new_y = app
        .agent
        .chat
        .bubbles
        .iter()
        .find(|(k, _)| *k == key)
        .unwrap()
        .1
        .y
        - app.agent.chat.max_scroll
        + app.agent.chat.from_end;
    assert!(
        (old_y - new_y).abs() < 0.01,
        "prepending must not move the visible message"
    );
    assert_eq!(app.agent.chat.session.history.len(), 40);
    app.scroll_agent(x, y, -1_000_000.0);
    let oldest = rpc.try_recv().unwrap();
    new_local_chat(&mut app);
    response(
        &mut app,
        &oldest,
        Json::object([
            ("data", Json::Array(vec![turn("oldest", "Oldest")])),
            ("nextCursor", Json::Null),
        ]),
    );
    assert!(app.agent.chat.session.history.is_empty());
    app.press_agent(Control::ChatTab(tab));
    paint(&mut app);
    assert_eq!(app.agent.chat.session.history.len(), 60);
    assert!(transcript_text(&mut app).starts_with("Oldest 0:"));
}
