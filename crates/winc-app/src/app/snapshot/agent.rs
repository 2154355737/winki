//! Agent 面板的离屏交互测试。

use super::*;
use crate::app::agent::{ActivityState, Control, Progress, Role};
use crate::keymap::Action;

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn pixels(app: &App, rect: Rect) -> Vec<u32> {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let (x0, x1) = ((rect.x * SCALE) as usize, (rect.right() * SCALE) as usize);
    let (y0, y1) = ((rect.y * SCALE) as usize, (rect.bottom() * SCALE) as usize);
    let stride = image.width as usize;
    (y0..y1)
        .flat_map(|y| {
            image.pixels[y * stride + x0..y * stride + x1]
                .iter()
                .copied()
        })
        .collect()
}

fn click_transcript(app: &mut App, control: Control) {
    let history = app.agent_parts().unwrap().history;
    let (_, mut row) = *app
        .agent
        .transcript_controls
        .iter()
        .find(|(c, _)| *c == control)
        .expect("transcript row exists");
    row.y += history.y - app.agent.max_scroll + app.agent.from_end;
    let visible = row.intersect(history);
    assert!(visible.h > 0.0, "{control:?} must be visible");
    let (x, y) = center(visible);
    assert_eq!(app.agent_control_at(x, y), Some(control));
    click(app, (x, y));
    paint(app);
}

fn transcript_text(app: &mut App) -> String {
    app.agent.transcript_text.select_all();
    let text = app.agent.transcript_text.text().unwrap();
    app.agent.transcript_text.clear();
    text
}

#[test]
fn codex_status_opens_a_right_dock_without_replacing_the_active_document() {
    let dir = sample_folder("codex");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    let before = app.layout.editor;
    let document = app.editor.active().unwrap().id;
    assert!(!app.run_action(Action::ToggleAgent));
    assert_eq!(app.layout.agent.w, 0.0);
    let (config, problems) = Config::parse(r#"{"agent":{"enabled":true}}"#);
    assert!(problems.is_empty());
    assert_eq!(Config::parse(&config.to_json()).0.agent_enabled, Some(true));

    app.config.agent_enabled = config.agent_enabled;
    app.window.controls = true;
    paint(&mut app);
    let toggle = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Agent)
        .unwrap()
        .0;
    let idle = pixels(&app, toggle);
    click(&mut app, center(toggle));
    app.on_mouse_move(20.0, 220.0);
    paint(&mut app);
    assert_eq!(app.focus, Focus::Agent);
    assert!(app.layout.agent.w >= 244.0);
    assert!(app.layout.editor.right() <= app.layout.agent.x);
    assert_eq!(app.layout.agent.right(), before.right());
    let parts = app.agent_parts().unwrap();
    let controls = app.layout.controls;
    assert!(controls.y >= app.layout.agent.y && controls.bottom() <= parts.chat_row.y);
    assert_eq!(app.window_control_rects().count(), 3);
    assert_eq!(pixels(&app, toggle), idle);
    assert_eq!(app.editor.active().unwrap().id, document);

    let header = Rect::new(
        app.layout.agent.x + 8.0,
        app.layout.agent.y + 4.0,
        controls.x - app.layout.agent.x - 16.0,
        parts.chat_row.y - app.layout.agent.y - 8.0,
    );
    let logo = Rect::new(header.x, header.y + 4.0, 24.0, 24.0);
    let ink = pixels(&app, logo);
    let stride = (logo.w * SCALE) as usize;
    let marked = || (0..ink.len()).filter(|&i| ink[i] != ink[0]);
    let left = marked().map(|i| i % stride).min().expect("logo pixels");
    let top = marked().next().unwrap() / stride;
    assert!(
        left.abs_diff(top) <= SCALE as usize,
        "the Codex logo has matching left and top insets (left={left}, top={top})"
    );
    let title = Rect::new(logo.right() + 2.0, logo.y, 40.0, logo.h);
    assert!(
        pixels(&app, title)
            .windows(2)
            .any(|pair| pair[0] != pair[1]),
        "the Codex label sits to the right of the logo"
    );
    let tab = parts
        .controls
        .iter()
        .find(|(control, _)| matches!(control, Control::ChatTab(_)))
        .unwrap()
        .1;
    let tab_edge = Rect::new(tab.x + 3.0, center(tab).1 - 2.0, 3.0, 4.0);
    let background = Rect::new(app.layout.agent.x + 8.0, tab_edge.y, tab_edge.w, tab_edge.h);
    let window_bar = pixels(&app, header);
    click(&mut app, center(tab));
    app.on_mouse_move(20.0, 220.0);
    app.agent.draft.set_text("Explain this function.");
    paint(&mut app);
    assert_eq!(
        pixels(&app, header),
        window_bar,
        "the panel logo and title are independent of the active chat"
    );
    assert_eq!(
        pixels(&app, tab_edge),
        pixels(&app, background),
        "no persistent selection fill after clicking a tab"
    );

    app.agent
        .session
        .add(Role::User, "What does this project do?");
    app.agent.session.add(
        Role::Command,
        "Get-ChildItem -LiteralPath . -Name\nGet-Content -LiteralPath src/main.rs",
    );
    let answer = "**入口文件**是 `src/main.rs`。\n\n- 查看项目说明\n- 运行测试\n\n```rust\nfn main() {}\n```\n\n![不加载](https://example.invalid/icon.png)";
    app.agent.session.add(Role::Codex, answer);
    shoot_if_asked(&mut app, "codex-agent-light");
    let items = app.agent.markdown.items(answer);
    use winc_typeset::Item;
    assert!(items.iter().any(|item| matches!(item, Item::Text { text, font, .. } if &**text == "入口文件" && *font == cpui_render::Font::ui(app.fonts.ui).bold())));
    assert!(items.iter().any(|item| matches!(item, Item::Text { text, font, .. } if &**text == "src/main.rs" && font.kind == cpui_render::FontKind::Mono)));
    assert!(items.iter().any(|item| matches!(item, Item::Code { .. })));
    assert!(items.iter().all(|item| !matches!(item, Item::Image { .. })));
    let input = app.agent_parts().unwrap().input;
    click(&mut app, center(input));
    assert_eq!(app.focus, Focus::Agent);
    app.agent_tab(false);
    assert_eq!(app.focus, Focus::AgentPanel);
    assert_eq!(app.agent.focus, Control::Quick);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Model);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Permission);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Usage);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Send);
    click(&mut app, center(toggle));
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.layout.editor, before);
    assert_eq!(app.agent.draft.text(), "Explain this function.");
    assert_eq!(app.editor.active().unwrap().id, document);

    app.run_action(Action::ToggleAgent);
    app.config.agent_enabled = Some(false);
    paint(&mut app);
    assert!(!app.agent.open);
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.agent.session.history.is_empty());
}

#[test]
fn selection_is_explicit_and_does_not_follow_a_different_project() {
    let dir = sample_folder("codex-context");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, 2);
    assert!(app.run_action(Action::ToggleAgent));
    assert!(app.agent.context.is_none());
    assert!(app.run_action(Action::AttachToAgent));
    assert_eq!(app.agent.context.as_ref().unwrap().1, "fn");
    app.agent
        .session
        .add(Role::User, "可以读工作区里的文件吗？");
    app.agent.session.add(
        Role::Codex,
        "可以。**选区**已添加到当前消息。入口文件也可以用 `src/main.rs` 引用。",
    );
    shoot_if_asked(&mut app, "codex-agent-selection-dark");
    app.open_path(&sample_folder("codex-other-project"));
    paint(&mut app);
    assert!(app.agent.context.is_none());
    assert!(app.agent.draft.text().is_empty());
    assert!(app.agent.session.history.is_empty());
}

#[test]
fn chat_icons_keep_their_click_and_focus_targets() {
    let dir = sample_folder("codex-icons");
    let mut app = app_with(&dir, true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    paint(&mut app);
    let rect = |app: &App, wanted| {
        app.agent_parts()
            .unwrap()
            .controls
            .iter()
            .copied()
            .find(|(control, _)| *control == wanted)
            .unwrap()
            .1
    };
    app.agent.session.add(Role::Codex, "Earlier reply");
    let new_at = center(rect(&app, Control::New));
    app.on_mouse_move(new_at.0, new_at.1);
    assert_eq!(app.pointer.hover, Hover::Agent(Control::New));
    assert!(app.pointer.hover.has_tooltip());
    click(&mut app, new_at);
    assert!(app.agent.session.history.is_empty());
    assert_eq!(app.focus, Focus::Agent);
    let sessions = center(rect(&app, Control::Sessions));
    app.agent.draft.set_text("Keep this draft");
    click(&mut app, sessions);
    assert!(app.agent_session_parts().is_some());
    assert!(app.agent.open);
    assert_eq!(app.agent.focus, Control::Sessions);
    app.agent_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Escape,
    ));
    assert!(app.agent_session_parts().is_none());
    assert_eq!(app.agent.draft.text(), "Keep this draft");
    app.run_action(Action::ToggleAgent);
    assert!(!app.agent.open);
    assert_eq!(app.focus, Focus::Editor);
}

#[test]
fn codex_sessions_resume_archive_restore_and_keep_drafts_separate() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-sessions"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    paint(&mut app);
    let cwd = Json::String(app.agent_root().unwrap().to_string_lossy().into_owned()).compact();
    let rpc = app.agent.capture_rpc();
    let _ = app.agent.session.initialize();
    let emit = |app: &mut App, json: &str| app.agent_message(0, &Json::parse(json).unwrap());
    let receive = |method| {
        let msg = rpc.try_recv().unwrap();
        assert_eq!(msg.get("method").and_then(Json::as_str), Some(method));
        msg
    };
    let respond = |app: &mut App, request: &Json, result: &str| {
        let id = request.get("id").unwrap().compact();
        emit(app, &format!(r#"{{"id":{id},"result":{result}}}"#));
    };
    let get_id = |msg: &Json| {
        msg.get("params")
            .unwrap()
            .get("threadId")
            .unwrap()
            .compact()
    };
    let header = app
        .agent_parts()
        .unwrap()
        .controls
        .into_iter()
        .find(|(c, _)| *c == Control::Sessions)
        .unwrap()
        .1;
    app.agent.draft.set_text("Unsaved new chat draft");
    let image_path = app.agent_root().unwrap().join("draft-image.png");
    std::fs::write(
        &image_path,
        winc_editor::paste::encode_png(1, 1, &[42, 84, 126, 255]).unwrap(),
    )
    .unwrap();
    assert!(app.attach_agent_image(&image_path));
    click(&mut app, center(header));
    assert!(rpc.try_recv().is_err());
    emit(&mut app, r#"{"id":1,"result":{}}"#);
    receive("initialized");
    receive("model/list");
    let list = receive("thread/list");
    assert_eq!(
        list.get("params").unwrap().get("cwd").unwrap().compact(),
        cwd
    );
    let preview = Json::String(format!(
        "First chat\n![image](<{}>)",
        image_path.to_string_lossy().replace('\\', "/")
    ))
    .compact();
    let entries = format!(
        r#"{{"data":[{{"id":"one","preview":{preview},"cwd":{cwd}}},{{"id":"other","preview":"Foreign chat","cwd":"other"}}],"nextCursor":"older"}}"#
    );
    respond(&mut app, &list, &entries);
    assert_eq!(app.agent.sessions.entries.len(), 1);
    assert_eq!(app.agent.sessions.entries[0].title, "First chat");
    shoot_if_asked(&mut app, "codex-session-manager");

    let slots = app.agent_session_parts().unwrap();
    assert_eq!(slots.tabs[0].h, 28.0);
    assert!(slots.tabs[1].right() < slots.list.right());
    assert_eq!(slots.row(0).0.h, 28.0);
    assert_eq!(slots.row(0).1.w, 32.0);
    click(&mut app, center(slots.footer(1)));
    let next = receive("thread/list");
    assert_eq!(
        next.get("params")
            .unwrap()
            .get("cursor")
            .and_then(Json::as_str),
        Some("older")
    );
    respond(&mut app, &next, r#"{"data":[],"nextCursor":null}"#);
    let slots = app.agent_session_parts().unwrap();
    click(&mut app, center(slots.row(0).0));
    let resume = receive("thread/resume");
    assert_eq!(get_id(&resume), r#""one""#);
    let id = resume.get("id").unwrap().compact();
    emit(
        &mut app,
        &format!(r#"{{"id":{id},"error":{{"message":"Could not load session"}}}}"#),
    );
    assert!(app.agent.sessions.failed());
    assert!(app.notices.history().iter().any(|entry| {
        entry.kind == crate::app::NoticeKind::Error && entry.text == "Could not load session"
    }));
    assert_eq!(app.agent.draft.text(), "Unsaved new chat draft");

    let slots = app.agent_session_parts().unwrap();
    click(&mut app, center(slots.row(0).0));
    let resume = receive("thread/resume");
    let id = resume.get("id").unwrap().compact();
    let conflict = "thread one already has an active writer";
    emit(
        &mut app,
        &format!(r#"{{"id":{id},"error":{{"code":-32600,"message":"{conflict}"}}}}"#),
    );
    let notice = app.notices.history().front().unwrap();
    assert_eq!(notice.kind, crate::app::NoticeKind::Error);
    assert_eq!(
        notice.text,
        format!(
            "{}\n{conflict}",
            winc_i18n::t!("agent-session-writer-conflict")
        )
    );
    assert!(app.agent.sessions.failed());
    assert_eq!(app.agent.draft.text(), "Unsaved new chat draft");
    let slots = app.agent_session_parts().unwrap();
    click(&mut app, center(slots.row(0).0));
    let resume = receive("thread/resume");
    let resumed = format!(
        r#"{{"sandbox":{{"type":"workspaceWrite"}},"approvalPolicy":"on-request",
        "thread":{{"id":"one","cwd":{cwd}}},
        "initialTurnsPage":{{"data":[
            {{"id":"two","items":[{{"type":"agentMessage","text":"Second reply"}}]}},
            {{"id":"first","items":[{{"type":"userMessage","content":[{{"type":"text","text":"First question"}}]}},{{"type":"agentMessage","text":"First reply"}}]}}
        ]}}}}"#
    );
    respond(&mut app, &resume, &resumed);
    assert_eq!(
        app.agent_chat_title(app.agent.sessions.active_tab()),
        "First chat"
    );
    assert!(app.agent_session_parts().is_none());
    assert!(app.agent.draft.text().is_empty());
    assert!(app.agent.images.is_empty());
    assert_eq!(
        app.agent
            .session
            .history
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        ["First question", "First reply", "Second reply"]
    );
    app.agent.draft.set_text("Draft for the first chat");
    click(&mut app, center(header));
    respond(&mut app, &receive("thread/list"), &entries);
    let slots = app.agent_session_parts().unwrap();
    let archive_at = center(slots.row(0).1);
    app.on_mouse_move(archive_at.0, archive_at.1);
    assert_eq!(app.pointer.hover, Hover::Agent(Control::SessionArchive(0)));
    assert!(app.pointer.hover.has_tooltip());
    click(&mut app, archive_at);
    let archive = receive("thread/archive");
    assert_eq!(get_id(&archive), r#""one""#);
    assert_eq!(app.agent.sessions.entries.len(), 1);
    respond(&mut app, &archive, "{}");
    assert_eq!(get_id(&receive("thread/unsubscribe")), r#""one""#);
    assert!(app.agent.sessions.entries.is_empty());
    assert!(app.agent.session.history.is_empty());
    assert_eq!(app.agent.draft.text(), "Unsaved new chat draft");
    assert_eq!(app.agent.images.len(), 1);
    assert_eq!(app.agent.images[0].path, image_path);

    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::SessionTab(true));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    let archived = receive("thread/list");
    assert_eq!(
        archived
            .get("params")
            .unwrap()
            .get("archived")
            .and_then(Json::as_bool),
        Some(true)
    );
    respond(&mut app, &archived, &entries);
    shoot_if_asked(&mut app, "codex-session-manager-archived");
    let slots = app.agent_session_parts().unwrap();
    assert!(
        app.agent_control_at(center(slots.row(0).0).0, center(slots.row(0).0).1)
            .is_none()
    );
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::SessionArchive(0));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    let restore = receive("thread/unarchive");
    assert_eq!(get_id(&restore), r#""one""#);
    respond(&mut app, &restore, "{}");
    assert!(app.agent.sessions.entries.is_empty());
    let slots = app.agent_session_parts().unwrap();
    click(&mut app, center(slots.tabs[0]));
    respond(&mut app, &receive("thread/list"), &entries);
    let slots = app.agent_session_parts().unwrap();
    click(&mut app, center(slots.row(0).0));
    respond(&mut app, &receive("thread/resume"), &resumed);
    assert_eq!(app.agent.draft.text(), "Draft for the first chat");
    app.press_agent(Control::Input);
    assert_eq!(get_id(&receive("turn/start")), r#""one""#);

    // The list remains usable at the minimum dock size, without covering the header.
    app.layout.agent = Rect::new(10.0, 20.0, 244.0, 210.0);
    app.press_agent(Control::Sessions);
    let response = (0..12)
        .map(|index| format!(r#"{{"id":"{index}","preview":"Session {index}","cwd":{cwd}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    respond(
        &mut app,
        &receive("thread/list"),
        &format!(r#"{{"data":[{response}]}}"#),
    );
    let slots = app.agent_session_parts().unwrap();
    let (x, y) = center(slots.list);
    assert!(app.scroll_agent(x, y, 1000.0));
    let slots = app.agent_session_parts().unwrap();
    assert!(slots.row(0).0.bottom() < slots.list.y);
    assert_eq!(slots.row(11).0.bottom(), slots.list.bottom());
    // A pending turn blocks mutations, but does not prevent looking through the list.
    assert!(!app.agent_control_enabled(Control::SessionArchive(11)));
}

#[test]
fn codex_new_chat_reopens_on_the_same_app_server() {
    use winc_config::Json;

    let mut app = app_with(&sample_folder("codex-new-chat-reuse"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    let rpc = app.agent.capture_rpc();
    let _ = app.agent.session.initialize();
    let emit = |app: &mut App, json: &str| app.agent_message(0, &Json::parse(json).unwrap());
    let receive = |method| {
        let request = rpc.try_recv().expect("same App Server connection");
        assert_eq!(request.get("method").and_then(Json::as_str), Some(method));
        request
    };
    let respond = |app: &mut App, request: &Json, result: &str| {
        let id = request.get("id").unwrap().compact();
        emit(app, &format!(r#"{{"id":{id},"result":{result}}}"#));
    };
    let cwd = Json::String(app.agent_root().unwrap().to_string_lossy().into_owned()).compact();
    emit(&mut app, r#"{"id":1,"result":{}}"#);
    receive("initialized");
    receive("model/list");
    let open = |app: &mut App| {
        app.press_agent(Control::Sessions);
        respond(
            app,
            &receive("thread/list"),
            &format!(r#"{{"data":[{{"id":"one","name":"First chat","cwd":{cwd}}}]}}"#),
        );
        app.press_agent(Control::SessionOpen(0));
        respond(
            app,
            &receive("thread/resume"),
            &format!(
                r#"{{"sandbox":{{"type":"workspaceWrite"}},"approvalPolicy":"on-request","thread":{{"id":"one","cwd":{cwd}}}}}"#
            ),
        );
    };
    open(&mut app);
    app.agent.draft.set_text("First chat draft");
    app.press_agent(Control::New);
    let unsubscribe = receive("thread/unsubscribe");
    assert_eq!(
        unsubscribe
            .get("params")
            .and_then(|p| p.get("threadId"))
            .and_then(Json::as_str),
        Some("one")
    );
    assert!(app.agent.draft.text().is_empty());
    assert!(app.agent.session.history.is_empty());
    open(&mut app);
    assert_eq!(app.agent.draft.text(), "First chat draft");
    app.press_agent(Control::Input);
    receive("turn/start");
}

#[test]
fn codex_errors_enter_ide_notification_history() {
    use crate::app::NoticeKind;
    use winc_config::Json;

    let mut app = app_with(&sample_folder("codex-errors"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    let emit = |app: &mut App, json: &str| app.agent_message(0, &Json::parse(json).unwrap());
    let count = |app: &App, message: &str| {
        app.notices
            .history()
            .iter()
            .filter(|entry| entry.kind == NoticeKind::Error && entry.text == message)
            .count()
    };

    let rpc = app.agent.capture_rpc();
    let _ = app.agent.session.initialize();
    app.press_agent(Control::Sessions);
    emit(
        &mut app,
        r#"{"id":1,"error":{"message":"Could not initialize Codex"}}"#,
    );
    assert_eq!(count(&app, "Could not initialize Codex"), 1);
    assert!(app.agent.sessions.failed());
    assert!(!app.agent.sessions.loading());
    app.agent_closed(0, None);
    assert_eq!(app.notices.history().len(), 1);
    app.press_agent(Control::Sessions);
    drop(rpc);

    let rpc = app.agent.capture_rpc();
    let _ = app.agent.session.initialize();
    emit(&mut app, r#"{"id":1,"result":{}}"#);
    emit(
        &mut app,
        r#"{"id":5,"error":{"message":"Could not list models"}}"#,
    );
    assert_eq!(count(&app, "Could not list models"), 1);

    app.agent.session.begin_test_turn("Fail the current turn");
    emit(
        &mut app,
        r#"{"method":"error","params":{"threadId":"other","turnId":"fixture","willRetry":false,"error":{"message":"Other thread failure"}}}"#,
    );
    assert_eq!(count(&app, "Other thread failure"), 0);
    emit(
        &mut app,
        r#"{"method":"error","params":{"threadId":"fixture","turnId":"fixture","willRetry":true,"error":{"message":"Retrying provider connection"}}}"#,
    );
    assert_eq!(count(&app, "Retrying provider connection"), 1);
    assert!(
        !app.agent
            .session
            .history
            .iter()
            .any(|m| matches!(m.role, Role::Error))
    );
    emit(
        &mut app,
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"tool","type":"mcpToolCall","status":"failed","error":{"message":"MCP tool failed"}}}}"#,
    );
    assert_eq!(count(&app, "MCP tool failed"), 1);
    let before = app.notices.history().len();
    emit(
        &mut app,
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"command","type":"commandExecution","command":"Get-Content missing.txt","status":"failed","exitCode":1,"aggregatedOutput":"Cannot find path missing.txt"}}}"#,
    );
    let activity = app
        .agent
        .session
        .history
        .back()
        .unwrap()
        .activity
        .as_ref()
        .unwrap();
    assert_eq!(activity.state, ActivityState::Failed);
    assert_eq!(activity.exit, Some(1));
    assert_eq!(activity.output, "Cannot find path missing.txt");
    assert_eq!(
        app.notices.history().len(),
        before,
        "a command exit is not an IDE error"
    );
    emit(
        &mut app,
        r#"{"method":"error","params":{"threadId":"fixture","turnId":"fixture","willRetry":false,"error":{"message":"Provider rejected the request"}}}"#,
    );
    assert_eq!(count(&app, "Provider rejected the request"), 1);
    emit(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"failed","error":{"message":"Provider rejected the request"}}}}"#,
    );
    assert_eq!(count(&app, "Provider rejected the request"), 1);
    assert_eq!(
        app.agent
            .session
            .history
            .iter()
            .filter(|m| matches!(m.role, Role::Error) && m.text == "Provider rejected the request")
            .count(),
        1
    );

    let n = app.notices.history().len();
    app.agent_closed(0, Some(std::io::ErrorKind::BrokenPipe));
    app.agent_closed(0, None);
    assert_eq!(app.notices.history().len(), n + 1);
    drop(rpc);

    app.agent.draft.set_text(&"x".repeat(16 * 1024 + 1));
    app.press_agent(Control::Input);
    assert_eq!(count(&app, winc_i18n::t!("agent-prompt-too-large")), 1);
}

#[test]
fn composer_keeps_controls_and_transcript_separate_at_the_minimum_size() {
    let dir = sample_folder("codex-compact");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.context = Some(("a.txt".into(), "fn".into()));
    app.layout.agent = Rect::new(10.0, 20.0, 244.0, 210.0 + crate::theme::TOP_BAR);
    let parts = app.agent_parts().unwrap();
    assert!(parts.history.h >= 24.0);
    assert!(parts.history.bottom() < parts.composer.y);
    assert!(parts.composer.bottom() < app.layout.agent.bottom());
    let footer = [
        Control::Quick,
        Control::Model,
        Control::Permission,
        Control::Usage,
        Control::Voice,
        Control::Send,
    ]
    .map(|wanted| {
        parts
            .controls
            .iter()
            .find(|(control, _)| *control == wanted)
            .unwrap()
            .1
    });
    assert_eq!(footer[0].w, footer[0].h, "quick action must be square");
    for button in [footer[2], footer[3], footer[4], footer[5]] {
        assert_eq!(button.w, button.h, "compact icon controls must be square");
    }
    for (i, pair) in footer.windows(2).enumerate() {
        let gap = pair[1].x - pair[0].right();
        if i == 1 {
            assert!(gap >= 4.0, "spacer between the two button groups");
        } else {
            assert_eq!(gap, 4.0);
        }
        assert_eq!((pair[0].y, pair[0].h), (pair[1].y, pair[1].h));
    }
    for (i, (control, rect)) in parts.controls.iter().enumerate() {
        if rect.w == 0.0 || matches!(control, Control::ChatClose(_)) {
            continue;
        }
        for (_, other) in &parts.controls[..i] {
            let overlap = rect.intersect(*other);
            assert!(overlap.w == 0.0 || overlap.h == 0.0);
        }
        if !matches!(
            control,
            Control::New | Control::Sessions | Control::ChatTab(_)
        ) {
            assert_eq!(parts.composer.intersect(*rect), *rect);
        }
    }
}

#[test]
fn codex_chat_titles_omit_local_image_attachments() {
    let dir = sample_folder("codex-chat-title-attachments");
    let mut app = app_with(&dir, true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let key = app.agent.sessions.active_tab();
    let attachment = format!(
        "![image](<{}>)",
        dir.join("screen shot (1).png")
            .to_string_lossy()
            .replace('\\', "/")
    );
    let draft = format!("你好帮我优化一下问题\n{attachment}");
    app.agent.draft.set_text(&draft);
    assert_eq!(app.agent_chat_title(key), "你好帮我优化一下问题");

    app.agent.draft.set_text("");
    app.agent.session.add(Role::User, &draft);
    assert_eq!(app.agent_chat_title(key), "你好帮我优化一下问题");
    assert_eq!(app.agent.session.history[0].text, draft);

    app.agent.session.history.clear();
    app.agent.session.add(Role::User, &attachment);
    assert_eq!(app.agent_chat_title(key), winc_i18n::t!("agent-new"));
}

#[test]
fn codex_chat_cards_fit_their_titles_and_leave_room_for_close() {
    let mut app = app_with(&sample_folder("codex-chat-card-width"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let short = app.agent.sessions.active_tab();
    let rect = |parts: &crate::app::agent::Parts, wanted| {
        parts.controls.iter().find(|(c, _)| *c == wanted).unwrap().1
    };
    app.agent.draft.set_text("Hi");
    let parts = app.agent_parts().unwrap();
    let small = rect(&parts, Control::ChatTab(short));
    assert!(
        small.w < 100.0,
        "short titles should not fill a fixed-width card"
    );
    let close = rect(&parts, Control::ChatClose(short));
    assert_eq!(close.intersect(small), close);
    let (x, y) = center(close);
    assert_eq!(app.agent_control_at(x, y), Some(Control::ChatClose(short)));

    app.press_agent(Control::New);
    let long = app.agent.sessions.active_tab();
    app.agent
        .draft
        .set_text(&"Long conversation title ".repeat(8));
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    assert_eq!(rect(&parts, Control::ChatTab(short)).w, small.w);
    let wide = rect(&parts, Control::ChatTab(long));
    assert!(wide.w > parts.chat_row.w / 2.0);
    assert!(wide.right() <= parts.chat_row.right() + 0.01);
    let long_close = rect(&parts, Control::ChatClose(long));
    assert_eq!(long_close.intersect(wide).w, close.w);
    assert!(
        pixels(&app, long_close.inset(5.0, 5.0))
            .windows(2)
            .any(|pair| pair[0] != pair[1]),
        "the rendered close icon must match the hit box while editing a draft"
    );
}

#[test]
fn closing_the_only_codex_chat_opens_a_fresh_chat_and_focuses_input() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-chat-close-last"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let old = app.agent.sessions.active_tab();
    app.agent.session.begin_test_turn("Earlier conversation");
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
    app.agent.draft.set_text("Old draft");

    app.focus_agent_divider();
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::ChatTab(old));
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::ChatClose(old));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));

    let fresh = app.agent.sessions.active_tab();
    assert_ne!(fresh, old);
    let parts = app.agent_parts().unwrap();
    let tabs: Vec<_> = parts
        .controls
        .iter()
        .filter_map(|(c, _)| match c {
            Control::ChatTab(key) => Some(*key),
            _ => None,
        })
        .collect();
    assert_eq!(tabs, [fresh]);
    assert!(app.agent.open);
    assert_eq!(app.focus, Focus::Agent);
    assert_eq!(app.agent.focus, Control::Input);
    assert!(app.agent.session.history.is_empty());
    assert!(app.agent.draft.text().is_empty());
    assert_eq!(app.agent_chat_title(fresh), winc_i18n::t!("agent-new"));
}

#[test]
fn codex_chat_tabs_keep_unsent_drafts_and_support_narrow_overflow() {
    let mut app = app_with(&sample_folder("codex-chat-tabs"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let tab = |app: &App| app.agent.sessions.active_tab();
    let first = tab(&app);
    app.agent.draft.set_text("First unsent question");
    app.press_agent(Control::New);
    let second = tab(&app);
    assert_ne!(first, second);
    app.agent.draft.set_text("Second unsent question");
    app.press_agent(Control::New);
    let third = tab(&app);
    assert_eq!(app.agent_chat_title(second), "Second unsent question");
    shoot_if_asked(&mut app, "codex-chat-tabs");
    app.layout.agent.w = 244.0;
    let parts = app.agent_parts().unwrap();
    assert!(parts.controls.iter().any(|(c, _)| *c == Control::ChatMore));
    assert!(
        parts
            .controls
            .iter()
            .any(|(c, _)| *c == Control::ChatTab(third))
    );
    app.press_agent(Control::ChatMore);
    let parts = app.agent_parts().unwrap();
    let first_tab = parts
        .controls
        .iter()
        .find(|(c, _)| *c == Control::ChatTab(first))
        .unwrap()
        .1;
    let first_close = parts
        .controls
        .iter()
        .find(|(c, _)| *c == Control::ChatClose(first))
        .unwrap()
        .1;
    assert_eq!(
        app.agent_control_at(center(first_close).0, center(first_close).1),
        Some(Control::ChatClose(first))
    );
    app.click_agent(first_tab.x + 8.0, center(first_tab).1);
    assert_eq!(tab(&app), first);
    assert_eq!(app.agent.draft.text(), "First unsent question");
    app.press_agent(Control::ChatTab(second));
    assert_eq!(tab(&app), second);
    assert_eq!(app.agent.draft.text(), "Second unsent question");
    app.press_agent(Control::ChatClose(second));
    assert_eq!(tab(&app), third);
    assert!(app.agent.draft.text().is_empty());
}

#[test]
fn codex_full_access_requires_confirmation_and_does_not_follow_new_chats() {
    use winit::keyboard::{Key, NamedKey};
    let mut app = app_with(&sample_folder("codex-full-access"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    let original = app.agent.sessions.active_tab();
    let select = |app: &mut App, command| {
        app.press_agent(Control::Permission);
        app.run_menu_command(command);
    };
    select(&mut app, MenuCommand::AgentUnattendedWorkspace);
    assert_eq!(
        app.menu_check(MenuCommand::AgentUnattendedWorkspace),
        Some(true)
    );
    select(&mut app, MenuCommand::AgentFullAccess);
    assert!(app.overlays.alert.is_some());
    assert_eq!(app.menu_check(MenuCommand::AgentFullAccess), Some(false));
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert_eq!(
        app.menu_check(MenuCommand::AgentUnattendedWorkspace),
        Some(true)
    );
    select(&mut app, MenuCommand::AgentFullAccess);
    assert!(app.alert_key(&Key::Character("a".into()), true));
    assert_eq!(app.menu_check(MenuCommand::AgentFullAccess), Some(true));
    app.press_agent(Control::New);
    assert_eq!(app.menu_check(MenuCommand::AgentWorkspace), Some(true));
    app.press_agent(Control::ChatTab(original));
    assert_eq!(app.menu_check(MenuCommand::AgentFullAccess), Some(true));
    assert!(rpc.try_recv().is_err());
}

#[test]
fn codex_composer_grows_to_six_visual_lines_and_shrinks_again() {
    let mut app = app_with(&sample_folder("codex-compose-grow"), false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    paint(&mut app);
    let empty = app.agent_parts().unwrap();
    assert_eq!(empty.input.h, crate::view::AREA_LINE);
    app.agent.draft.set_text("A short draft.");
    paint(&mut app);
    assert_eq!(app.agent_parts().unwrap().input, empty.input);

    app.agent.draft.set_text(&"视觉折行 ".repeat(18));
    paint(&mut app);
    let wrapped = app.agent_parts().unwrap();
    assert!(wrapped.input.h > empty.input.h);
    assert!(wrapped.history.h < empty.history.h);
    let send = |parts: &crate::app::agent::Parts| {
        parts
            .controls
            .iter()
            .copied()
            .find(|(c, _)| *c == Control::Send)
    };
    assert_eq!(send(&wrapped), send(&empty));

    app.agent.draft.set_text(&"One line\n".repeat(15));
    shoot_if_asked(&mut app, "codex-composer-expanded");
    let capped = app.agent_parts().unwrap();
    assert_eq!(capped.input.h, 6.0 * crate::view::AREA_LINE);
    let (x, y) = center(capped.input);
    assert!(app.agent.draft.view.scroll > 0.0);
    assert!(app.scroll_agent(x, y, -1000.0));
    paint(&mut app);
    assert_eq!(app.agent.draft.view.scroll, 0.0);
    assert_eq!(app.agent.from_end, 0.0);

    app.agent.draft.set_text("");
    paint(&mut app);
    assert_eq!(app.agent_parts().unwrap().input, empty.input);
}

#[test]
fn codex_drag_copies_across_a_user_bubble_and_rendered_markdown() {
    let mut app = app_with(&sample_folder("codex-select-text"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.add(Role::User, "拖选这句话");
    app.agent.session.add(Role::Codex, "**入口**是 `main.rs`。");
    paint(&mut app);
    let offset = app.agent_parts().unwrap().history.y - app.agent.max_scroll + app.agent.from_end;
    let a = app.agent.bubbles[0].1;
    let b = app.agent.bubbles[1].1;
    // Press inside the left edge of the user text. Drag past the Markdown line.
    let text_x = (a.right().floor() as i32 - 100..a.right().floor() as i32)
        .map(|x| x as f32)
        .find(|&x| app.agent_text_at(x, a.y + offset + 18.0))
        .unwrap();
    app.on_mouse_move(text_x, a.y + offset + 18.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(b.right() - 2.0, b.bottom() + offset - 26.0);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.focus, Focus::AgentPanel);
    assert_eq!(app.agent.focus, Control::Transcript);
    assert!(app.run_action(Action::Copy));
    assert_eq!(
        app.clipboard.text().as_deref(),
        Some("拖选这句话\n\n入口是 main.rs。")
    );
    shoot_if_asked(&mut app, "codex-transcript-selection");
}

#[test]
fn codex_bubble_actions_are_discoverable_and_restore_without_an_rpc() {
    let mut app = app_with(&sample_folder("codex-bubble-actions"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    app.agent.session.add(Role::User, "Keep my prompt");
    app.agent.session.add(Role::Codex, "**Original Markdown**");
    paint(&mut app);
    let offset = app.agent_parts().unwrap().history.y - app.agent.max_scroll + app.agent.from_end;
    let reply = app.agent.bubbles[1];
    let (copy, mut button) = app.agent.bubble_actions[2];
    assert_eq!(copy, Control::CopyBubble(reply.0));
    button.y += offset;
    assert_eq!(
        app.agent_control_at(center(button).0, center(button).1),
        Some(Control::Bubble(reply.0))
    );
    app.on_mouse_move(reply.1.x + 8.0, reply.1.y + offset + 8.0);
    shoot_if_asked(&mut app, "codex-bubble-actions");
    app.on_mouse_move(center(button).0, center(button).1);
    assert!(app.pointer.hover.has_tooltip());
    paint(&mut app);
    // Leave the icon ink untouched; there should be no button fill around it.
    let margin = Rect::new(button.x + 2.0, button.y + 7.0, 2.0, 8.0);
    assert!(
        pixels(&app, margin)
            .into_iter()
            .all(|px| near(px, app.palette.sidebar_bg))
    );
    click(&mut app, center(button));
    assert_eq!(
        app.clipboard.text().as_deref(),
        Some("**Original Markdown**")
    );
    app.agent_tab(true);
    let restore = Control::RestoreDraft(app.agent.bubbles[0].0);
    assert_eq!(app.agent.focus, restore);
    app.agent.draft.set_text("Existing draft");
    app.press_agent(restore);
    assert_eq!(app.agent.draft.text(), "Existing draft");
    app.agent.draft.set_text("");
    app.press_agent(restore);
    assert_eq!(app.focus, Focus::Agent);
    assert_eq!(app.agent.draft.text(), "Keep my prompt");
    assert_eq!(app.agent.session.history.len(), 2);
    assert!(rpc.try_recv().is_err());
}

#[test]
fn codex_progress_changes_the_transcript_not_the_composer() {
    let dir = sample_folder("codex-progress");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.set_focus(Focus::Editor);
    app.agent
        .session
        .begin_test_turn("可以帮我看看项目入口吗？");
    paint(&mut app);

    let parts = app.agent_parts().unwrap();
    let history_before = pixels(&app, parts.history);
    let composer_before = pixels(&app, parts.composer);
    app.agent_message(0, &winc_config::Json::parse(r#"{"method":"item/started","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"reasoning","type":"reasoning"}}}"#).unwrap());
    assert_eq!(app.agent.session.progress(), Some(Progress::Thinking));
    shoot_if_asked(&mut app, "codex-thinking-dark");
    assert!(pixels(&app, parts.history) != history_before);
    assert!(pixels(&app, parts.composer) == composer_before);

    let active = pixels(&app, parts.history);
    let stride = ((parts.history.right() * SCALE) as usize) - (parts.history.x * SCALE) as usize;
    let changed_rows = active
        .chunks_exact(stride)
        .zip(history_before.chunks_exact(stride))
        .filter(|(after, before)| after != before)
        .count();
    // 切换状态只改一行文字墨迹，不绘制 28px 高的旧状态卡片。
    assert!((0.0..20.0 * SCALE).contains(&(changed_rows as f32)));
    app.agent_message(0, &winc_config::Json::parse(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"fixture","turnId":"fixture","tokenUsage":{"total":{"totalTokens":42},"last":{"totalTokens":42}}}}"#).unwrap());
    app.agent_message(0, &winc_config::Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed","completedAt":1700000000}}}"#).unwrap());
    paint(&mut app);
    assert_eq!(app.agent.session.progress(), None);
    assert!(pixels(&app, parts.history) != active);
    let (_, _, _, h, m, s) = crate::system::local_time_at(1_700_000_000);
    app.agent.transcript_text.select_all();
    let transcript = app.agent.transcript_text.text().unwrap();
    assert!(transcript.contains(&format!("{h:02}:{m:02}:{s:02} · ")));
    assert!(transcript.contains(" · 42 tokens"));
}

#[test]
fn codex_failure_uses_text_only_and_history_scrolls_without_a_scrollbar() {
    use winc_config::Json;
    use winit::event::{MouseScrollDelta, TouchPhase};

    let dir = sample_folder("codex-flat-activity");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.frame.renderer = Some(offscreen(&app, (880.0, 680.0), SCALE));
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent
        .session
        .begin_test_turn("检查项目目录，再搜索 Rust 指南。");
    app.agent_message(0, &Json::parse(r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"cmd","type":"commandExecution","command":"exit 3","exitCode":3,"status":"failed"}}}"#).unwrap());
    paint(&mut app);
    let history = app.agent_parts().unwrap().history;
    let (_, row) = app.agent.transcript_controls[0];
    let (x, y) = center(row);
    let edge = Rect::new(
        row.right() - 5.0,
        history.y + row.y + 5.0,
        3.0,
        row.h - 10.0,
    );
    let flat = |app: &App, rect| {
        pixels(app, rect)
            .into_iter()
            .all(|px| near(px, app.palette.sidebar_bg))
    };
    assert!(flat(&app, edge));
    app.on_mouse_move(x, history.y + y);
    assert_eq!(app.pointer.hover, Hover::Agent(Control::Activity(0)));
    shoot_if_asked(&mut app, "codex-failure-flat-dark");
    assert!(flat(&app, edge));

    for i in 0..32 {
        app.agent
            .session
            .add(Role::Codex, format!("History entry {i}"));
    }
    paint(&mut app);
    assert!(app.agent.max_scroll > 0.0);
    assert_eq!(app.agent.from_end, 0.0);
    let former_track = Rect::new(history.right() - 3.0, history.y + 4.0, 3.0, history.h - 8.0);
    assert!(flat(&app, former_track));
    let before_scroll = pixels(&app, history);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 4.0), TouchPhase::Moved);
    paint(&mut app);
    assert!(app.agent.from_end > 0.0);
    assert!(pixels(&app, history) != before_scroll);
    assert!(flat(&app, former_track));
}

#[test]
fn codex_web_activity_and_long_commands_fit_and_expand_in_a_narrow_dock() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("codex-activity");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.frame.renderer = Some(offscreen(&app, (880.0, 760.0), SCALE));
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent
        .session
        .begin_test_turn("查一下 Rust Edition 指南，再读取项目里的文件。");
    let event = |app: &mut App, stage: &str, item: &str| {
        let event = format!(
            r#"{{"method":"item/{stage}","params":{{"threadId":"fixture","turnId":"fixture","item":{item}}}}}"#
        );
        app.agent_message(0, &Json::parse(&event).unwrap());
    };
    let command = concat!(
        "\"C:\\Program Files\\PowerShell\\7\\pwsh.exe\" -Command '",
        "Get-ChildItem -LiteralPath . -Force | Sort-Object Name | Format-Table -AutoSize'\n",
        "Get-Content -LiteralPath ./README.zh-CN.md -Encoding UTF8"
    );
    let command_json = Json::String(command.into()).compact();
    event(
        &mut app,
        "started",
        &format!(
            r#"{{"type":"commandExecution","id":"cmd","command":{command_json},"status":"inProgress"}}"#
        ),
    );
    event(
        &mut app,
        "started",
        r#"{"type":"webSearch","id":"web","query":"Rust Edition guide","action":null}"#,
    );
    shoot_if_asked(&mut app, "codex-activity-running");
    assert!(
        (244.0..=320.0).contains(&app.layout.agent.w),
        "{:?}",
        app.layout.agent
    );
    let rows = &app.agent.transcript_controls;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, r)| r.h == 30.0));
    let running_command = app.agent.session.history[1].activity.as_ref().unwrap();
    assert!(running_command.summary().contains(" · Get-ChildItem"));
    assert_eq!(
        app.agent.session.history[2]
            .activity
            .as_ref()
            .unwrap()
            .state,
        ActivityState::Running
    );

    event(
        &mut app,
        "completed",
        r#"{"type":"webSearch","id":"web","query":"Rust Edition guide","action":{"type":"search","queries":["Rust Edition guide"]}}"#,
    );
    event(
        &mut app,
        "completed",
        r#"{"type":"commandExecution","id":"cmd","status":"failed","exitCode":1,"aggregatedOutput":"README.zh-CN.md was not found."}"#,
    );
    app.agent.session.add(
        Role::Codex,
        "已找到 **Rust Edition 指南**。项目文档读取失败，可以展开命令查看原因。",
    );
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
    shoot_if_asked(&mut app, "codex-activity-completed");
    let controls = app
        .agent
        .transcript_controls
        .iter()
        .map(|(c, _)| *c)
        .collect::<Vec<_>>();
    assert_eq!(controls, [Control::Summary(1)]);

    // 结束后只留下摘要；从键盘展开仍可访问命令与网页操作。
    app.agent_tab(true);
    assert!(matches!(app.agent.focus, Control::CopyBubble(_)));
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Summary(1));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    paint(&mut app);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Activity(0));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    shoot_if_asked(&mut app, "codex-activity-expanded");
    let (control, row) = app.agent.transcript_controls[2];
    assert_eq!(control, Control::CopyCommand(0));
    let parts = app.agent_parts().unwrap();
    let offset = parts.history.y - app.agent.max_scroll + app.agent.from_end;
    let (x, y) = center(row);
    click(&mut app, (x, y + offset));
    assert_eq!(app.clipboard.text().as_deref(), Some(command));
}

#[test]
fn codex_approval_is_inline_and_archived_without_live_actions() {
    use winc_config::Json;

    let dir = sample_folder("codex-inline-approval");
    let mut app = app_with(&dir, true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.session.begin_test_turn("请检查测试是否通过");
    let receive = |app: &mut App, event: &str| app.agent_message(0, &Json::parse(event).unwrap());
    receive(
        &mut app,
        r#"{"id":"allow-test","method":"item/commandExecution/requestApproval","params":{"threadId":"fixture","turnId":"fixture","command":"cargo test --locked -p winc-app","cwd":"E:\\Rust\\winc-src","reason":"需要运行本地测试。"}}"#,
    );
    shoot_if_asked(&mut app, "codex-approval-pending");
    let parts = app.agent_parts().unwrap();
    for (control, rect) in &app.agent.transcript_controls {
        assert!(matches!(control, Control::Deny(0) | Control::Allow(0)));
        let screen = (
            rect.x + rect.w / 2.0,
            parts.history.y + rect.y + rect.h / 2.0 - app.agent.max_scroll + app.agent.from_end,
        );
        assert!(parts.history.contains(screen.0, screen.1));
        assert_eq!(app.agent_control_at(screen.0, screen.1), Some(*control));
        assert!(!parts.composer.contains(screen.0, screen.1));
    }
    assert_eq!(app.agent.transcript_controls.len(), 2);
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Allow(0));
    receive(
        &mut app,
        r#"{"method":"serverRequest/resolved","params":{"threadId":"fixture","requestId":"allow-test"}}"#,
    );
    assert_eq!(app.focus, Focus::Agent);
    app.agent.session.add(Role::Codex, "本次任务结束。");
    receive(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    );
    paint(&mut app);
    assert_eq!(app.agent.transcript_controls.len(), 1);
    app.press_agent(Control::Summary(1));
    shoot_if_asked(&mut app, "codex-approval-archived");
    assert_eq!(app.agent.transcript_controls[1].0, Control::Approval(0));
    app.press_agent(Control::Approval(0));
    paint(&mut app);
    assert_eq!(app.agent.transcript_controls.len(), 2);
    assert!(app.agent.session.approval().is_none());
}

#[test]
fn codex_long_approval_reveals_the_command_before_its_actions() {
    use winc_config::Json;

    let dir = sample_folder("codex-long-approval");
    let mut app = app_with(&dir, true);
    app.frame.renderer = Some(offscreen(&app, (880.0, 460.0), SCALE));
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.begin_test_turn("Run a local check");
    let command = Json::String("echo check\n".repeat(40)).compact();
    let request = format!(
        r#"{{"id":12,"method":"item/commandExecution/requestApproval","params":{{"threadId":"fixture","turnId":"fixture","command":{command}}}}}"#
    );
    app.agent_message(0, &Json::parse(&request).unwrap());
    paint(&mut app);
    let history = app.agent_parts().unwrap().history;
    let (control, allow) = app.agent.transcript_controls[1];
    assert_eq!(control, Control::Allow(0));
    let screen_y =
        |app: &App| history.y + center(allow).1 - app.agent.max_scroll + app.agent.from_end;
    assert!(screen_y(&app) > history.bottom());
    app.agent_tab(true);
    paint(&mut app);
    assert!(history.contains(center(allow).0, screen_y(&app)));
    assert_eq!(
        app.agent_control_at(center(allow).0, screen_y(&app)),
        Some(control)
    );
}

#[test]
fn codex_questions_page_inline_and_archive_together() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("codex-questions");
    let mut app = app_with(&dir, true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.begin_test_turn("先问我三个问题。");
    let rpc = app.agent.capture_rpc();
    let event = Json::parse(r#"{"id":37,"method":"item/tool/requestUserInput","params":{"threadId":"fixture","turnId":"fixture","itemId":"call","isBlocking":false,"questions":[{"id":"mode","header":"模式","question":"想要哪种回答？","isOther":true,"options":[{"label":"快速","description":"只给关键结论。"},{"label":"详细","description":"说明原因和步骤。"}]},{"id":"note","header":"附加信息","question":"附上哪条备注？","options":null,"isSecret":true},{"id":"format","header":"格式","question":"用什么格式？","options":[{"label":"表格","description":""}]}]}}"#).unwrap();
    app.agent_message(0, &event);
    shoot_if_asked(&mut app, "codex-user-input-pending");
    let submit = Control::SubmitAnswers(0);
    let next = Control::ContinueAnswers(0, 1);
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(app.agent.session.progress(), Some(Progress::UserInput));
    assert!(!app.agent_control_enabled(submit));
    assert!(!app.agent_control_enabled(next));
    assert!(!app.agent_control_enabled(Control::AnswerText(0, 1)));
    app.agent.transcript_text.select_all();
    let selected = app.agent.transcript_text.text().unwrap();
    assert!(selected.contains("1/3"));
    assert!(!selected.contains("附上哪条备注？"));
    let history = app.agent_parts().unwrap().history;
    let detail = Control::AnswerChoice(0, 0, 1);
    let (_, row) = app
        .agent
        .transcript_controls
        .iter()
        .find(|(c, _)| *c == detail)
        .unwrap();
    let footer = app.agent.transcript_controls.last().unwrap().1;
    let parts = app.agent_parts().unwrap();
    assert_eq!(app.agent.max_scroll, 0.0);
    assert_eq!(parts.composer.y - (parts.history.y + footer.bottom()), 18.0);
    let (x, y) = center(*row);
    let screen = (x, y + history.y - app.agent.max_scroll + app.agent.from_end);
    assert!(history.contains(screen.0, screen.1));
    click(&mut app, screen);
    assert_eq!(app.agent.focus, detail);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::AnswerText(0, 0));
    app.agent_tab(false);
    assert_eq!(app.agent.focus, next);
    assert!(app.agent_key(&Key::Named(NamedKey::Space)));
    paint(&mut app);
    assert_eq!(app.agent.focus, Control::AnswerText(0, 1));
    assert!(app.focused_field().unwrap().is_masked());
    app.edit_field(|field| field.insert("demo"));
    paint(&mut app);
    app.agent.transcript_text.select_all();
    let selected = app.agent.transcript_text.text().unwrap();
    assert!(selected.contains("2/3"));
    assert!(!selected.contains("demo"));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert!(rpc.try_recv().is_err());
    assert!(app.agent.draft.text().is_empty());
    app.press_agent(Control::AnswerPage(0, 0));
    paint(&mut app);
    assert_eq!(app.agent.focus, detail);
    assert!(app.agent_control_enabled(next));
    app.press_agent(next);
    paint(&mut app);
    assert_eq!(app.focused_field().unwrap().text(), "demo");
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::ContinueAnswers(0, 2));
    assert!(app.agent_key(&Key::Named(NamedKey::Space)));
    paint(&mut app);
    assert!(!app.agent_control_enabled(submit));
    assert_eq!(app.agent.focus, Control::AnswerChoice(0, 2, 0));
    assert!(app.agent_key(&Key::Named(NamedKey::Space)));
    assert!(rpc.try_recv().is_err());
    app.agent_tab(false);
    assert_eq!(app.agent.focus, submit);
    shoot_if_asked(&mut app, "codex-user-input-ready");
    assert!(app.agent_key(&Key::Named(NamedKey::Space)));
    assert_eq!(
        rpc.try_recv().ok(),
        Json::parse(
            r#"{"id":37,"result":{"answers":{"mode":{"answers":["详细"]},"note":{"answers":["demo"]},"format":{"answers":["表格"]}}}}"#
        )
    );
    assert!(app.agent.session.busy());
    assert_eq!(app.focus, Focus::Agent);
    assert!(!app.agent_control_enabled(submit));
    app.press_agent(submit);
    assert!(rpc.try_recv().is_err());
    shoot_if_asked(&mut app, "codex-user-input-answered");
    assert!(app.agent.transcript_controls.is_empty());
    app.agent.transcript_text.select_all();
    let transcript = app.agent.transcript_text.text().unwrap();
    assert!(
        transcript.contains("想要哪种回答？") && transcript.contains("详细 – 说明原因和步骤。")
    );
    assert!(transcript.contains("附上哪条备注？") && transcript.contains("•••"));
    assert!(transcript.contains("用什么格式？") && transcript.contains("表格"));
    assert!(transcript.contains("3 个问题") || transcript.contains("3 questions"));
    assert!(!transcript.contains("demo"));
}

#[test]
fn codex_question_fields_are_invalidated_when_stopping_or_switching_projects() {
    use winc_config::Json;

    let mut app = app_with(&sample_folder("codex-stop-question"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.begin_test_turn("Ask for a choice.");
    let rpc = app.agent.capture_rpc();
    let event = Json::parse(r#"{"id":0,"method":"item/tool/requestUserInput","params":{"threadId":"fixture","turnId":"fixture","itemId":"call","isBlocking":true,"questions":[{"id":"answer","header":"Answer","question":"What do you choose?"}]}}"#).unwrap();
    app.agent_message(0, &event);
    paint(&mut app);
    app.agent_tab(true);
    let text = Control::AnswerText(0, 0);
    assert_eq!(app.agent.focus, text);
    app.edit_field(|field| field.insert("not sent"));
    let submit = Control::SubmitAnswers(0);
    assert!(app.agent_control_enabled(submit));
    app.press_agent(Control::Send);
    assert_eq!(
        rpc.try_recv().unwrap().get("method").and_then(Json::as_str),
        Some("turn/interrupt")
    );
    assert!(!app.agent_control_enabled(text));
    assert!(!app.agent_control_enabled(submit));
    assert_eq!(app.agent.focus, Control::Input);
    assert!(app.agent.draft.text().is_empty());
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"interrupted"}}}"#).unwrap());
    assert!(!app.agent.session.busy());
    assert!(
        !app.agent
            .session
            .history
            .iter()
            .any(|m| matches!(m.role, Role::Answered))
    );
    app.agent.session.begin_test_turn("Ask again.");
    app.agent_message(0, &event);
    assert!(app.agent.session.user_input().is_some());
    app.open_path(&sample_folder("codex-question-other-project"));
    paint(&mut app);
    assert!(app.agent.session.user_input().is_none());
    assert!(app.agent.transcript_controls.is_empty());
}

#[test]
fn a_question_taller_than_the_history_can_be_answered_and_submitted_by_tab() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-tall-question"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.begin_test_turn("Ask a long question.");
    let rpc = app.agent.capture_rpc();
    let lead = "Which kind of response do you prefer?\\n".repeat(60);
    let event = format!(
        r#"{{"id":"wide","method":"item/tool/requestUserInput","params":{{"threadId":"fixture","turnId":"fixture","itemId":"call","isBlocking":true,"questions":[{{"id":"answer","header":"Answer","question":"{lead}","options":[{{"label":"Detailed","description":"More steps."}}]}}]}}}}"#
    );
    app.agent_message(0, &Json::parse(&event).unwrap());
    paint(&mut app);
    let history = app.agent_parts().unwrap().history;
    assert!(
        app.agent.from_end > 0.0,
        "a tall form should reveal its top"
    );
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::AnswerChoice(0, 0, 0));
    app.agent_key(&Key::Named(NamedKey::Space));
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::SubmitAnswers(0));
    paint(&mut app);
    let (_, submit) = app.agent.transcript_controls.last().unwrap();
    assert!(submit.bottom() - app.agent.max_scroll + app.agent.from_end <= history.h);
    app.agent_key(&Key::Named(NamedKey::Enter));
    assert_eq!(
        rpc.try_recv().ok(),
        Json::parse(r#"{"id":"wide","result":{"answers":{"answer":{"answers":["Detailed"]}}}}"#)
    );
}

#[test]
fn codex_composer_uses_cascading_model_menu_checked_permissions_and_disabled_mic() {
    use crate::app::input::context_menu::{MenuTarget, PopupRow};
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("codex-composer-menus");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.initialize();
    app.agent_message(0, &Json::parse(r#"{"id":5,"result":{"data":[{"model":"fixture-model","displayName":"Fixture Model","defaultReasoningEffort":"low","supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"high"}]}]}}"#).unwrap());
    paint(&mut app);
    let model = MenuCommand::AgentModel(Some(0));
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Quick);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Model);
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::AgentModel
    );
    assert_eq!(app.menu_check(MenuCommand::AgentModel(None)), Some(true));
    shoot_if_asked(&mut app, "codex-model-menu");
    assert!(app.popup_logical_key(&Key::Character("fixture".into())));
    assert_eq!(app.popup().unwrap().levels[0].rows.len(), 2);
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowRight)));
    assert_eq!(app.popup().unwrap().levels.len(), 2);
    shoot_if_asked(&mut app, "codex-model-effort-menu");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowDown)));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(app.menu_check(model), Some(true));
    assert_eq!(app.menu_check(MenuCommand::AgentEffort(0, 1)), Some(true));
    assert_eq!(app.agent.session.preferences.model_label(), "Fixture Model");
    assert_eq!(app.agent.session.preferences.active_effort(), Some("high"));
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Permission);
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::AgentPermission
    );
    assert_eq!(app.menu_check(MenuCommand::AgentWorkspace), Some(true));
    assert_eq!(app.popup().unwrap().levels[0].rows.len(), 4);
    assert!(app.popup().unwrap().levels[0].rows.iter().all(|row| {
        matches!(row, PopupRow::Item { label, icon: Some(_), .. } if label.subtitle.is_some())
    }));
    shoot_if_asked(&mut app, "codex-permission-menu");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowDown)));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowDown)));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(app.menu_check(MenuCommand::AgentReadOnly), Some(true));
    let rpc = app.agent.capture_rpc();
    paint(&mut app);
    let voice = app
        .agent_parts()
        .unwrap()
        .controls
        .into_iter()
        .find(|(control, _)| *control == Control::Voice)
        .unwrap();
    assert_eq!(voice.0, Control::Voice);
    assert!(!app.agent_control_enabled(voice.0));
    click(&mut app, center(voice.1));
    assert_eq!(app.agent.focus, Control::Permission);
    assert!(rpc.try_recv().is_err());
    app.agent.session.begin_test_turn("Continue");
    assert!(!app.agent_control_enabled(Control::Model));
    assert!(!app.agent_control_enabled(Control::Permission));
}

#[test]
fn composer_quick_actions_and_slash_commands_share_the_popup() {
    use crate::app::input::context_menu::{MenuTarget, PopupRow};
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-quick-actions"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    app.agent.draft.set_text("Keep this draft");
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    let rect = |control| {
        parts
            .controls
            .iter()
            .find(|row| row.0 == control)
            .unwrap()
            .1
    };
    let quick = rect(Control::Quick);
    let model = rect(Control::Model);
    let footer = [
        Control::Quick,
        Control::Model,
        Control::Permission,
        Control::Usage,
        Control::Voice,
        Control::Send,
    ]
    .map(rect);
    assert_eq!(
        quick.x,
        parts.composer.x + 8.0,
        "quick actions start at the left edge"
    );
    assert_eq!(footer[2].w, footer[2].h, "permissions must be icon only");
    assert!(model.x - quick.right() <= 4.0);
    assert!(
        footer
            .iter()
            .all(|&button| button.w > 0.0 && button.intersect(parts.composer) == button)
    );
    assert!(footer.windows(2).all(|row| row[0].right() <= row[1].x));
    // At the default dock width the model and usage labels fit without shrinking.
    assert_eq!(
        [Control::Model, Control::Usage].map(|control| rect(control).w),
        app.agent.footer_widths,
    );
    click(&mut app, center(quick));
    shoot_if_asked(&mut app, "codex-quick-actions");
    let popup = &app.popup().unwrap().levels[0];
    assert!(popup.rect.bottom() <= parts.composer.y);
    assert_eq!(popup.rows.len(), 5);
    assert!(
        matches!(&popup.rows[1], PopupRow::Item { key, enabled: false, .. } if key == "/compact")
    );
    let status = center(popup.row_rects[4]);
    click(&mut app, status);
    assert_eq!(app.agent.draft.text(), "Keep this draft");
    assert!(app.agent_usage_popup().is_some());

    click(&mut app, center(parts.input));
    assert_eq!(app.focus, Focus::Agent);
    assert!(app.agent_usage_popup().is_none());
    let type_in = |app: &mut App, text| {
        app.edit_field(|field| {
            field.select_all();
            field.insert(text)
        })
    };
    type_in(&mut app, "/");
    assert_eq!(app.focus, Focus::Agent);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        MenuTarget::AgentSlash
    );
    shoot_if_asked(&mut app, "codex-slash-commands-wide");
    let list = &app.popup().unwrap().levels[0];
    assert_eq!(list.rect.x, parts.composer.x);
    assert_eq!(list.rect.w, parts.composer.w);
    assert!((0.0..=6.0).contains(&(parts.composer.y - list.rect.bottom())));
    assert_eq!(list.rows.len(), 5);
    assert!(list.rows.iter().all(|row| matches!(
        row,
        PopupRow::Item { label, icon: Some(_), .. } if label.subtitle.is_some()
    )));
    assert!(list.row_rects.iter().all(|row| row.h == 24.0));
    assert!(!app.popup_logical_key(&Key::Character("st".into())));
    app.edit_field(|field| field.insert("st"));
    shoot_if_asked(&mut app, "codex-slash-filter");
    assert!(
        matches!(&app.popup().unwrap().levels[0].rows[..], [PopupRow::Item { key, enabled: true, .. }] if key == "/status")
    );
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert!(app.agent_usage_popup().is_some());
    assert!(app.agent.draft.text().is_empty());
    assert!(rpc.try_recv().is_err());

    click(&mut app, center(parts.input));
    type_in(&mut app, "/compact");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(app.agent.draft.text(), "/compact");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Escape)));
    assert!(app.agent.open && app.popup().is_none());
    assert_eq!(app.agent.draft.text(), "/compact");
    type_in(&mut app, "/src/main.rs");
    assert!(app.popup().is_none());
    assert_eq!(app.agent.draft.text(), "/src/main.rs");
    assert!(rpc.try_recv().is_err());

    app.agent.session.begin_test_turn("First question");
    let completed = winc_config::Json::parse(
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    ).unwrap();
    app.agent_message(0, &completed);
    type_in(&mut app, "/compact");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(app.agent.session.progress(), Some(Progress::Compacting));
    assert!(app.agent.draft.text().is_empty());
    let compact = rpc.try_recv().unwrap();
    assert_eq!(
        compact.get("method").and_then(winc_config::Json::as_str),
        Some("thread/compact/start")
    );
    assert!(rpc.try_recv().is_err());
}

#[test]
fn slash_list_follows_the_composer_and_reveals_rows_in_a_short_window() {
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-slash-list-resize"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.edit_field(|field| field.insert("/"));
    paint(&mut app);
    let wide = app.popup().unwrap().levels[0].rect;

    // Keep the agent dock visible while leaving less room than the list needs.
    let height = 220.0 + crate::theme::TOP_BAR_END + crate::theme::STATUS_HEIGHT;
    app.frame.renderer = Some(offscreen(&app, (1000.0, height), SCALE));
    app.relayout();
    app.drag_agent_width(Some(244.0));
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    let list = &app.popup().unwrap().levels[0];
    assert!(list.rect.w < wide.w);
    assert_eq!(
        (list.rect.x, list.rect.w),
        (parts.composer.x, parts.composer.w)
    );
    assert!((0.0..=6.0).contains(&(parts.composer.y - list.rect.bottom())));
    assert!(list.rect.y >= parts.history.y);
    assert!(list.rect.h < list.content);

    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowUp)));
    shoot_if_asked(&mut app, "codex-slash-commands-narrow");
    let popup = app.popup().unwrap();
    let list = &popup.levels[0];
    assert!(list.scroll > 0.0);
    let last = list.rows.len() - 1;
    assert_eq!(list.hover, Some(last));
    let (x, y) = center(list.row_rects[last]);
    assert_eq!(popup.hit(x, y), Some((0, Some(last))));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Escape)));
    assert_eq!(app.agent.draft.text(), "/");
    assert!(app.popup().is_none());
}

#[test]
fn context_usage_popover_tracks_rpc_and_dismisses_without_sending_messages() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-context-usage"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.begin_test_turn("Inspect context");
    let rpc = app.agent.capture_rpc();
    let permission = app.agent.session.preferences.permission;
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    let button = parts
        .controls
        .into_iter()
        .find(|(control, _)| *control == Control::Usage)
        .unwrap()
        .1;
    assert_eq!(button.w, button.h, "empty usage shows only the ring");
    click(&mut app, center(button));
    assert_eq!(app.agent.focus, Control::Usage);
    let card = app.agent_usage_popup().unwrap();
    assert!(card.bottom() < parts.composer.y);
    assert_eq!(card.intersect(app.layout.agent), card);
    assert!(app.agent.session.context_usage.is_none());
    shoot_if_asked(&mut app, "codex-context-usage-empty");
    let empty = pixels(&app, card);

    app.agent_message(0, &Json::parse(
        r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"fixture","turnId":"fixture","tokenUsage":{"last":{"totalTokens":17000,"inputTokens":16600,"outputTokens":400,"reasoningOutputTokens":0,"cachedInputTokens":15700},"total":{"totalTokens":38000,"inputTokens":33000,"outputTokens":5000,"reasoningOutputTokens":0,"cachedInputTokens":15800},"modelContextWindow":872000}}}"#
    ).unwrap());
    shoot_if_asked(&mut app, "codex-context-usage");
    assert_ne!(pixels(&app, card), empty);
    click(&mut app, center(card));
    assert_eq!(app.agent_usage_popup(), Some(card));
    assert!(app.agent_key(&Key::Named(NamedKey::Escape)));
    assert!(app.agent.open);
    assert!(app.agent_usage_popup().is_none());
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert!(app.agent_usage_popup().is_some());
    // Test the compact layout without launching a window.
    let dock = app.layout.agent;
    app.layout.agent = Rect::new(dock.x, dock.y, 244.0, 210.0);
    let compact = app.agent_usage_popup().unwrap();
    assert_eq!(compact.intersect(app.layout.agent), compact);
    app.layout.agent = dock;

    let outside = (parts.input.right() - 3.0, center(parts.input).1);
    assert!(!card.contains(outside.0, outside.1));
    click(&mut app, outside);
    assert_eq!(app.focus, Focus::Agent);
    assert!(app.agent_usage_popup().is_none());
    assert_eq!(app.agent.session.preferences.permission, permission);
    assert!(rpc.try_recv().is_err());

    click(&mut app, center(button));
    app.agent_closed(0, None);
    assert!(app.agent_usage_popup().is_none());
    assert!(app.agent.session.context_usage.is_none());
}

#[test]
fn clicking_a_command_does_not_draw_keyboard_focus() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-pointer-focus"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.session.begin_test_turn("Read a file");
    app.agent_message(0, &Json::parse(
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"command","type":"commandExecution","command":"Get-Content missing.txt","status":"failed","exitCode":1}}}"#
    ).unwrap());
    let row = |app: &App| {
        let history = app.agent_parts().unwrap().history;
        let mut rect = app
            .agent
            .transcript_controls
            .iter()
            .find(|(c, _)| *c == Control::Activity(0))
            .unwrap()
            .1;
        rect.y += history.y - app.agent.max_scroll + app.agent.from_end;
        rect
    };
    let shows_accent = |app: &App| {
        let r = row(app).inset(0.0, -1.0);
        let color = app.palette.accent;
        let byte = |channel: f32| (channel * 255.0).round() as u8;
        let rgb = u32::from_be_bytes([0, byte(color.r), byte(color.g), byte(color.b)]);
        pixels(app, r)
            .iter()
            .any(|pixel| pixel & 0x00ff_ffff == rgb)
    };
    paint(&mut app);
    assert!(!shows_accent(&app));
    let hit = row(&app);
    click(&mut app, (hit.x + 9.0, center(hit).1));
    assert!(app.agent.expanded.contains(&Control::Activity(0)));
    assert_eq!(app.agent.focus, Control::Activity(0));
    shoot_if_asked(&mut app, "codex-command-pointer-focus");
    assert!(
        !shows_accent(&app),
        "pointer activation should not draw a focus stripe"
    );
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert!(!app.agent.expanded.contains(&Control::Activity(0)));
    shoot_if_asked(&mut app, "codex-command-keyboard-focus");
    assert!(shows_accent(&app), "keyboard activation should show focus");
}

#[test]
fn codex_summarizes_each_turn_once_even_with_interleaved_replies() {
    use winc_config::Json;

    let dir = sample_folder("codex-multiple-summaries");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let done = Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap();
    let op = |app: &mut App, id: &str| {
        let event = format!(
            r#"{{"method":"item/completed","params":{{"threadId":"fixture","turnId":"fixture","item":{{"id":"{id}","type":"commandExecution","command":"echo ok","status":"completed"}}}}}}"#
        );
        app.agent_message(0, &Json::parse(&event).unwrap());
    };
    let controls = |app: &App| {
        app.agent
            .transcript_controls
            .iter()
            .map(|(control, _)| *control)
            .collect::<Vec<_>>()
    };
    app.agent.session.begin_test_turn("First");
    op(&mut app, "one");
    app.agent.session.add(Role::Codex, "First update");
    op(&mut app, "two");
    app.agent.session.add(Role::Codex, "First answer");
    paint(&mut app);
    app.agent_tab(true);
    assert!(matches!(app.agent.focus, Control::CopyBubble(_)));
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Activity(1));
    app.agent_message(0, &done);
    paint(&mut app);
    assert_eq!(app.agent.focus, Control::Summary(1));
    assert_eq!(controls(&app), [Control::Summary(1)]);
    assert_eq!(
        app.agent
            .session
            .history
            .iter()
            .filter(|m| matches!(m.role, Role::Codex))
            .count(),
        2
    );

    app.agent.session.begin_test_turn("Second");
    app.agent.session.add(Role::Codex, "No operations needed");
    app.agent_message(0, &done);
    app.agent.session.begin_test_turn("Third");
    op(&mut app, "one");
    paint(&mut app);
    assert_eq!(controls(&app), [Control::Summary(1), Control::Activity(2)]);
    app.agent_message(0, &done);
    paint(&mut app);
    assert_eq!(controls(&app), [Control::Summary(1), Control::Summary(3)]);
}

#[test]
fn codex_divider_resizes_without_moving_the_editor_document() {
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("codex-divider");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.frame.renderer = Some(offscreen(&app, (1040.0, 720.0), SCALE));
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    paint(&mut app);
    let before = app.layout.agent;
    let document = app.editor.active().unwrap().id;
    let (x, y) = center(app.agent_divider());
    app.on_mouse_move(x, y);
    assert_eq!(app.pointer.hover, Hover::Agent(Control::Divider));
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x - 80.0, y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.layout.agent.w, before.w + 80.0);
    assert_eq!(app.layout.agent.right(), before.right());
    assert_eq!(app.editor.active().unwrap().id, document);
    assert!(app.agent_key(&Key::Named(NamedKey::ArrowRight)));
    assert_eq!(app.layout.agent.w, before.w + 56.0);
    app.press_agent(Control::Divider);
    assert_eq!(app.layout.agent, before);
    let (x, y) = center(app.agent_divider());
    app.pointer.last_click = None;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(0.0, y);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.layout.editor.w >= 230.0);
}

#[test]
fn codex_key_activities_stay_visible_while_the_reply_streams() {
    use winc_config::Json;

    let dir = sample_folder("codex-visible-activity");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent
        .session
        .begin_test_turn("Read the project and find a guide.");
    let send = |app: &mut App, event: &str| {
        app.agent_message(0, &Json::parse(event).unwrap());
    };
    send(
        &mut app,
        r#"{"method":"item/started","params":{"threadId":"fixture","turnId":"fixture","item":{"type":"mcpToolCall","id":"tool","server":"docs","tool":"lookup","status":"inProgress"}}}"#,
    );
    send(
        &mut app,
        r#"{"method":"item/mcpToolCall/progress","params":{"threadId":"fixture","turnId":"fixture","itemId":"tool","message":"Fetching the reference"}}"#,
    );
    for item in [
        r#"{"type":"mcpToolCall","id":"tool","server":"docs","tool":"lookup","status":"completed"}"#,
        r#"{"type":"commandExecution","id":"command","command":"git status --short","status":"completed","exitCode":0}"#,
        r#"{"type":"commandExecution","id":"read","command":"Get-Content README.md","commandActions":[{"type":"read","name":"README.md","path":"README.md"}],"status":"completed","exitCode":0}"#,
        r#"{"type":"webSearch","id":"web","query":"","action":{"type":"openPage","url":"https://example.org/guide"}}"#,
    ] {
        send(
            &mut app,
            &format!(
                r#"{{"method":"item/completed","params":{{"threadId":"fixture","turnId":"fixture","item":{item}}}}}"#
            ),
        );
    }
    send(
        &mut app,
        r#"{"method":"item/agentMessage/delta","params":{"threadId":"fixture","turnId":"fixture","itemId":"answer","delta":"Here is what I found."}}"#,
    );
    shoot_if_asked(&mut app, "codex-visible-activity");
    let controls: Vec<_> = app
        .agent
        .transcript_controls
        .iter()
        .map(|(c, _)| *c)
        .collect();
    assert_eq!(
        controls,
        [
            Control::Activity(0),
            Control::Activity(1),
            Control::Activity(2),
            Control::Activity(3)
        ]
    );
}

#[test]
fn codex_completed_local_activity_groups_do_not_hide_web_activity() {
    let dir = sample_folder("codex-activity-group");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent
        .session
        .begin_test_turn("列文件并搜索 Rust 手册。");
    for item in [
        r#"{"type":"commandExecution","id":"list","command":"ls","commandActions":[{"type":"listFiles","command":"ls","path":null}],"status":"completed","exitCode":0}"#,
        r#"{"type":"fileChange","id":"edit","status":"completed","changes":[{"path":"a.txt"}]}"#,
        r#"{"type":"webSearch","id":"web","query":"Rust Book"}"#,
    ] {
        let event = format!(
            r#"{{"method":"item/completed","params":{{"threadId":"fixture","turnId":"fixture","item":{item}}}}}"#
        );
        app.agent_message(0, &winc_config::Json::parse(&event).unwrap());
    }
    paint(&mut app);
    let controls = |app: &App| {
        app.agent
            .transcript_controls
            .iter()
            .map(|(c, _)| *c)
            .collect::<Vec<_>>()
    };
    assert_eq!(controls(&app), [Control::Group(0), Control::Activity(2)]);
    let (x, y) = center(app.agent.transcript_controls[0].1);
    let top = app.agent_parts().unwrap().history.y;
    click(&mut app, (x, y + top));
    paint(&mut app);
    let edit_key = app
        .agent
        .session
        .history
        .iter()
        .find(|m| m.activity.as_ref().is_some_and(|a| !a.edits.is_empty()))
        .unwrap()
        .key;
    assert_eq!(
        controls(&app),
        [
            Control::Group(0),
            Control::Activity(0),
            Control::FilePreview(edit_key, 0),
            Control::Activity(2)
        ]
    );
}

#[test]
fn codex_file_change_shows_only_a_short_preview() {
    let dir = sample_folder("codex-file-preview");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.session.begin_test_turn("Edit src/main.rs.");
    let event = winc_config::Json::parse(
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"edit","type":"fileChange","status":"completed","changes":[{"path":"src/main.rs","kind":{"type":"update"},"diff":"@@ -8 +8,5 @@\n-old()\n+first()\n+second()\n+third()\n+fourth()\n+last()\n"}]}}}"#,
    )
    .unwrap();
    app.agent_message(0, &event);
    paint(&mut app);
    assert!(!transcript_text(&mut app).contains("+first()"));
    let heading = app.agent.transcript_controls[0].0;
    assert!(matches!(heading, Control::FilePreview(_, 0)));
    click_transcript(&mut app, heading);
    shoot_if_asked(&mut app, "codex-file-preview");
    let text = transcript_text(&mut app);
    assert!(
        text.contains("-old()") && text.contains("+first()"),
        "{text}"
    );
    assert!(!text.contains("+last()"), "{text}");
    let (control, row) = *app
        .agent
        .transcript_controls
        .iter()
        .find(|(c, _)| matches!(c, Control::FileDiff(..)))
        .unwrap();
    let history = app.agent_parts().unwrap().history;
    let at = (
        row.x + 15.0,
        history.y + row.y + 12.0 - app.agent.max_scroll + app.agent.from_end,
    );
    assert_eq!(app.agent_control_at(at.0, at.1), Some(control));
    click(&mut app, at);
    let document = app.editor.active().unwrap();
    assert!(document.readonly && document.path.is_none());
    let view = document.diff.as_deref().expect("must use the IDE diff tab");
    assert_eq!(view.stats(), (5, 1));
    assert_eq!(view.old.line_number(0), 8);
    assert_eq!(view.new.line_number(4), 12);
    assert!(view.new.text.to_string().contains("last()"));
    assert!(view.disk_path().is_none() && view.repo_path.is_none());
    assert!(document.title.as_deref().unwrap().contains("AI"));
    shoot_if_asked(&mut app, "codex-native-ai-diff");
    click_transcript(&mut app, heading);
    assert!(!transcript_text(&mut app).contains("+first()"));
    assert!(
        !app.agent
            .transcript_controls
            .iter()
            .any(|(c, _)| *c == control)
    );
}

#[test]
fn codex_repeated_edits_open_the_complete_turn_diff() {
    use winc_config::Json;

    let dir = sample_folder("codex-repeated-edits");
    let path = dir.join("tracked.rs");
    std::fs::write(&path, "before\n").unwrap();
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.session.begin_test_turn("Edit tracked.rs twice.");
    let send = |app: &mut App, event: &str| {
        let event = Json::parse(event).unwrap();
        app.agent_message(0, &event);
    };
    send(
        &mut app,
        r#"{"method":"turn/started","params":{"threadId":"fixture","turn":{"id":"fixture"}}}"#,
    );
    for (id, old, new) in [("first", "before", "middle"), ("second", "middle", "after")] {
        std::fs::write(&path, format!("{new}\n")).unwrap();
        send(
            &mut app,
            &format!(
                r#"{{"method":"item/completed","params":{{"threadId":"fixture","turnId":"fixture","item":{{"id":"{id}","type":"fileChange","status":"completed","changes":[{{"path":"tracked.rs","kind":{{"type":"update"}},"diff":"@@ -1 +1 @@\n-{old}\n+{new}\n"}}]}}}}}}"#
            ),
        );
    }
    send(
        &mut app,
        r#"{"method":"turn/diff/updated","params":{"threadId":"fixture","turnId":"fixture","diff":"diff --git a/tracked.rs b/tracked.rs\n--- a/tracked.rs\n+++ b/tracked.rs\n@@ -1 +1 @@\n-before\n+after\n"}}"#,
    );
    send(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    );
    paint(&mut app);
    let key = app.agent.session.history.back().unwrap().key;
    let summary = Control::Changes(key);
    let file = Control::FilePreview(key, 0);
    let diff = Control::FileDiff(key, 0);
    let has = |app: &App, control| {
        app.agent
            .transcript_controls
            .iter()
            .any(|(c, _)| *c == control)
    };
    assert!(!has(&app, file), "workspace summary starts collapsed");
    click_transcript(&mut app, summary);
    assert!(has(&app, file));
    assert!(!has(&app, diff), "opening the summary shows only filenames");
    click_transcript(&mut app, file);
    assert!(transcript_text(&mut app).contains("+after"));
    click_transcript(&mut app, summary);
    click_transcript(&mut app, summary);
    assert!(
        !has(&app, diff),
        "reopening the summary starts with filenames"
    );
    click_transcript(&mut app, file);
    click_transcript(&mut app, diff);
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert_eq!(view.old.text.to_string(), "before\n");
    assert_eq!(view.new.text.to_string(), "after\n");
}

#[test]
fn codex_each_activity_file_has_its_own_click_target() {
    let mut app = app_with(&sample_folder("codex-file-row-targets"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.session.begin_test_turn("Edit two files.");
    let event = winc_config::Json::parse(
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"edit","type":"fileChange","status":"completed","changes":[
            {"path":"a.rs","kind":{"type":"update"},"diff":"@@ -1 +1 @@\n-a()\n+first()\n"},
            {"path":"b.rs","kind":{"type":"update"},"diff":"@@ -1 +1 @@\n-b()\n+second()\n"},
            {"path":"c.rs","kind":{"type":"update"},"diff":"@@ -1 +1 @@\n-c()\n+third()\n"},
            {"path":"empty.rs","kind":{"type":"add"},"diff":""}
        ]}}}"#,
    ).unwrap();
    app.agent_message(0, &event);
    paint(&mut app);
    let targets = app
        .agent
        .transcript_controls
        .iter()
        .map(|row| row.0)
        .collect::<Vec<_>>();
    assert!(matches!(
        targets.as_slice(),
        [
            Control::FilePreview(_, 0),
            Control::FilePreview(_, 1),
            Control::FilePreview(_, 2),
            Control::FilePreview(_, 3)
        ]
    ));
    assert!(!transcript_text(&mut app).contains("+second()"));
    click_transcript(&mut app, targets[1]);
    let text = transcript_text(&mut app);
    assert!(text.contains("+second()"));
    assert!(!text.contains("+first()"), "sibling previews stay closed");
    click_transcript(&mut app, targets[0]);
    assert!(transcript_text(&mut app).contains("+first()"));
    click_transcript(&mut app, targets[1]);
    let text = transcript_text(&mut app);
    assert!(text.contains("+first()"));
    assert!(!text.contains("+second()"));
    let Control::FilePreview(key, index) = targets[3] else {
        unreachable!()
    };
    click_transcript(&mut app, targets[3]);
    click_transcript(&mut app, Control::FileDiff(key, index));
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert_eq!(
        view.stats(),
        (0, 0),
        "empty file creation still opens a native diff"
    );
}

#[test]
fn codex_summary_without_a_text_diff_explains_instead_of_ignoring_clicks() {
    let dir = sample_folder("codex-unavailable-diff");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.session.begin_test_turn("Update image.png.");
    for json in [
        r#"{"method":"turn/diff/updated","params":{"threadId":"fixture","turnId":"fixture","diff":"diff --git a/image.png b/image.png\nBinary files a/image.png and b/image.png differ\n"}}"#,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    ] {
        app.agent_message(0, &winc_config::Json::parse(json).unwrap());
    }
    paint(&mut app);
    let key = app.agent.session.history.back().unwrap().key;
    click_transcript(&mut app, Control::Changes(key));
    let count = app.editor.documents.len();
    let notices = app.notices.history().len();
    click_transcript(&mut app, Control::FilePreview(key, 0));
    assert_eq!(app.editor.documents.len(), count);
    assert_eq!(app.notices.history().len(), notices);
    let expected = winc_i18n::t!("agent-file-diff-unavailable", name = "image.png");
    assert!(transcript_text(&mut app).contains(&expected));
}

#[test]
fn codex_development_turn_shows_the_plan_file_activity_and_disabled_review() {
    use winc_config::Json;

    let dir = sample_folder("codex-development");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.session.begin_test_turn("Add template prefill.");
    let send = |app: &mut App, event: &str| {
        app.agent_message(0, &Json::parse(event).unwrap());
    };
    let plan = |status| {
        format!(
            r#"{{"method":"turn/plan/updated","params":{{"threadId":"fixture","turnId":"fixture","plan":[{{"step":"Inspect the existing query helpers","status":"completed"}},{{"step":"Implement template prefill","status":"{status}"}},{{"step":"Add tests and run verification","status":"{status}"}}]}}}}"#
        )
    };
    send(&mut app, &plan("inProgress"));
    send(
        &mut app,
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"read","type":"commandExecution","command":"Get-Content lib/query.dart","commandActions":[{"type":"read","path":"lib/query.dart","name":"query.dart"}],"status":"completed","exitCode":0}}}"#,
    );
    send(
        &mut app,
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"edit","type":"fileChange","status":"completed","changes":[{"path":"lib/pages/template_prefill_page.dart","kind":{"type":"add"},"diff":"line one\nline two\n"},{"path":"lib/pages/tools.dart","kind":{"type":"update"},"diff":"@@ -1 +1,2 @@\n-old\n+new\n+more\n"}]}}}"#,
    );
    send(&mut app, &plan("completed"));
    paint(&mut app);
    assert!(
        !app.agent
            .transcript_controls
            .iter()
            .any(|(c, _)| matches!(c, Control::Changes(_)))
    );
    send(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    );
    paint(&mut app);
    let text = transcript_text(&mut app);
    assert_eq!(text.matches("Implement template prefill").count(), 1);
    assert!(text.contains("query.dart"));
    assert_eq!(text.matches("tools.dart").count(), 1);
    assert!(!text.contains("+line one"));

    let (control, row) = *app
        .agent
        .transcript_controls
        .iter()
        .find(|(c, _)| matches!(c, Control::Changes(_)))
        .unwrap();
    let history = app.agent_parts().unwrap().history;
    let Control::Changes(key) = control else {
        unreachable!()
    };
    let y = row.y + history.y - app.agent.max_scroll + app.agent.from_end + row.h / 2.0;
    assert_eq!(app.agent_control_at(history.right() - 20.0, y), None);
    assert_eq!(app.agent_control_at(row.x + 10.0, y), Some(control));
    click(&mut app, (row.x + 10.0, y));
    shoot_if_asked(&mut app, "codex-development-turn");
    app.agent.transcript_text.select_all();
    for index in [0, 1] {
        let (text, _) = app
            .agent
            .transcript_text
            .selected(crate::app::agent::TextKey::Message(key, index))
            .unwrap();
        assert!(text.hits[0].area.x >= history.x + 32.0);
    }
    assert_eq!(transcript_text(&mut app).matches("tools.dart").count(), 2);
    assert_eq!(app.agent.focus, control);
    assert!(app.agent_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Enter
    )));
    paint(&mut app);
    assert_eq!(transcript_text(&mut app).matches("tools.dart").count(), 1);
    assert!(app.agent_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Enter
    )));
    paint(&mut app);
    let (file, file_row) = *app
        .agent
        .transcript_controls
        .iter()
        .filter(|(c, _)| matches!(c, Control::FilePreview(owner, _) if *owner == key))
        .last()
        .unwrap();
    assert!(file_row.y > row.y);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::FilePreview(key, 0));
    app.agent_tab(false);
    assert_eq!(app.agent.focus, file);
    assert!(app.agent_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Enter
    )));
    paint(&mut app);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::FileDiff(key, 1));
    assert!(app.agent_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Enter
    )));
    let document = app.editor.active().unwrap();
    assert!(document.readonly);
    let view = document.diff.as_deref().unwrap();
    assert_eq!(view.new.text.to_string(), "new\nmore\n");
}

#[test]
fn codex_confirmed_file_changes_keep_counts_and_native_diff() {
    use crate::app::agent::{EditKind, LineCounts};
    use winc_config::Json;

    let dir = sample_folder("codex-confirmed-file-changes");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.session.begin_test_turn("Edit files.");
    for event in [
        r#"{"method":"turn/diff/updated","params":{"threadId":"fixture","turnId":"fixture","diff":"diff --git a/edit.rs b/edit.rs\n--- a/edit.rs\n+++ b/edit.rs\n@@ -2 +2,2 @@\n-old\n+new\n+extra\ndiff --git a/output.rs b/output.rs\n--- /dev/null\n+++ b/output.rs\n@@ -0,0 +1 @@\n+fn main() {}\ndiff --git a/remove.rs b/remove.rs\n--- a/remove.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-remove me\n"}}"#,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    ] {
        app.agent_message(0, &Json::parse(event).unwrap());
    }
    paint(&mut app);
    let message = app.agent.session.history.back().unwrap();
    let key = message.key;
    let Some(crate::app::agent::Development::Changes(changes)) = &message.development else {
        panic!("missing workspace changes");
    };
    let counts = |added, removed| Some(LineCounts { added, removed });
    assert_eq!(
        changes.files().collect::<Vec<_>>(),
        [
            ("edit.rs", counts(2, 1)),
            ("output.rs", counts(1, 0)),
            ("remove.rs", counts(0, 1)),
        ]
    );
    assert!(changes.kind("output.rs") == Some(EditKind::Add));
    assert!(changes.kind("edit.rs") == Some(EditKind::Update));
    assert!(changes.kind("remove.rs") == Some(EditKind::Delete));
    std::fs::write(dir.join("edit.rs"), "not part of this turn").unwrap();
    click_transcript(&mut app, Control::Changes(key));
    let text = transcript_text(&mut app);
    assert!(
        text.contains("output.rs") && !text.contains("+fn main() {}"),
        "{text}"
    );
    click_transcript(&mut app, Control::FilePreview(key, 1));
    let text = transcript_text(&mut app);
    assert!(
        text.contains("+fn main() {}") && !text.contains("-old"),
        "{text}"
    );
    shoot_if_asked(&mut app, "codex-confirmed-file-changes");
    click_transcript(&mut app, Control::FilePreview(key, 0));
    assert!(transcript_text(&mut app).contains("-old"));
    click_transcript(&mut app, Control::FileDiff(key, 0));
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert_eq!(view.old.text.to_string(), "old\n");
    assert_eq!(view.new.text.to_string(), "new\nextra\n");
    assert_eq!(view.old.line_number(0), 2);
    assert_eq!(view.new.line_number(1), 3);
}

#[test]
fn codex_does_not_claim_external_deletions_during_a_read_command() {
    use winc_config::Json;

    let dir = sample_folder("codex-external-deletion");
    let mut app = app_with(&dir, true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    std::fs::write(dir.join("manual.txt"), "user data\n").unwrap();
    app.agent.session.begin_test_turn("Read project files");
    let send = |app: &mut App, event: &str| {
        let event = Json::parse(event).unwrap();
        app.agent_message(0, &event);
    };
    send(
        &mut app,
        r#"{"method":"turn/started","params":{"threadId":"fixture","turn":{"id":"fixture"}}}"#,
    );
    send(
        &mut app,
        r#"{"method":"item/started","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"read","type":"commandExecution","command":"Get-Content src/main.rs","status":"inProgress"}}}"#,
    );
    std::fs::remove_file(dir.join("manual.txt")).unwrap();
    send(
        &mut app,
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"read","type":"commandExecution","command":"Get-Content src/main.rs","status":"completed","exitCode":0}}}"#,
    );
    send(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    );
    paint(&mut app);
    assert!(
        !app.agent
            .transcript_controls
            .iter()
            .any(|(c, _)| matches!(c, Control::Changes(_)))
    );
}

#[test]
fn agent_composer_accepts_clipboard_images_without_editing_the_document() {
    use winc_config::Json;

    let dir = sample_folder("agent-image-paste");
    let mut app = app_with(&dir.join("src/main.rs"), true);
    let before = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.clipboard.copied_image =
        Some(winc_editor::paste::encode_png(1, 1, &[255, 0, 0, 255]).unwrap());
    app.paste();
    assert!(
        app.agent.draft.text().is_empty(),
        "clipboard images must be previews, not path text in the composer"
    );
    assert_eq!(app.agent.images.len(), 1);
    assert!(app.agent.session.history.is_empty());
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        before
    );

    app.agent.session.begin_test_turn("Previous turn");
    let rpc = app.agent.capture_rpc();
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
    app.press_agent(Control::Send);
    let message = rpc.try_recv().unwrap();
    assert_eq!(
        message.get("method").and_then(Json::as_str),
        Some("turn/start")
    );
    let Json::Array(input) = message.get("params").unwrap().get("input").unwrap() else {
        panic!("missing input")
    };
    assert_eq!(input.len(), 2);
    assert_eq!(
        input[1].get("type").and_then(Json::as_str),
        Some("localImage")
    );
    let path = input[1].get("path").and_then(Json::as_str).unwrap();
    assert_eq!(
        std::fs::read(path).unwrap(),
        app.clipboard.copied_image.clone().unwrap()
    );
    app.agent_message(
        0,
        &Json::parse(r#"{"id":3,"result":{"turn":{"id":"image-turn"}}}"#).unwrap(),
    );
    assert!(app.agent.draft.text().is_empty());
    assert!(app.agent.images.is_empty());
}

#[test]
fn agent_images_can_be_pasted_as_files_dropped_and_deleted() {
    let dir = sample_folder("agent-image-files");
    let image = dir.join("screen shot (1).png");
    std::fs::write(
        &image,
        winc_editor::paste::encode_png(1, 1, &[0, 255, 0, 255]).unwrap(),
    )
    .unwrap();
    let mut app = app_with(&dir.join("src/main.rs"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let document = app.editor.active().unwrap().id;
    app.clipboard.copied_files = vec![image.clone()];
    app.paste();
    assert!(app.agent.draft.text().is_empty());
    assert_eq!(app.agent.images.len(), 1);
    app.press_agent(Control::RemoveImage(0));
    assert!(app.agent.images.is_empty());
    let (x, y) = center(app.agent_parts().unwrap().input);
    app.drop_file_at(&image, x, y);
    assert!(app.agent.draft.text().is_empty());
    assert_eq!(app.agent.images.len(), 1);
    assert_eq!(app.editor.active().unwrap().id, document);

    // 切换新对话后，旧对话尚未完成的图片保存不能写入新草稿。
    app.press_agent(Control::New);
    app.agent_image_saved(0, Ok(image));
    assert!(app.agent.draft.text().is_empty());
    assert!(app.agent.images.is_empty());
}

#[test]
fn agent_rich_text_keeps_text_paste_when_the_clipboard_also_has_an_image() {
    let mut app = app_with(&sample_folder("agent-image-rich-text"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.clipboard.copied = Some("Keep the text".into());
    app.clipboard.copied_image = Some(vec![1, 2, 3]);
    app.paste();
    assert_eq!(app.agent.draft.text(), "Keep the text");
}

#[test]
fn agent_image_previews_render_remove_and_restore_without_path_text() {
    let dir = sample_folder("agent-image-preview");
    let path = dir.join("preview.png");
    let rgba: Vec<u8> = (0..200)
        .flat_map(|y| {
            (0..320).flat_map(move |x| {
                if (40..280).contains(&x) && (40..160).contains(&y) {
                    [68, 115, 210, 255]
                } else {
                    [238, 243, 250, 255]
                }
            })
        })
        .collect();
    std::fs::write(
        &path,
        winc_editor::paste::encode_png(320, 200, &rgba).unwrap(),
    )
    .unwrap();
    let mut app = app_with(&dir.join("src/main.rs"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.draft.set_text("这张图里有什么？");
    assert!(app.attach_agent_image(&path));
    shoot_if_asked(&mut app, "agent-image-preview");
    assert_eq!(app.agent.draft.text(), "这张图里有什么？");
    assert!(matches!(app.agent.images[0].preview, Some(Ok(_))));
    let parts = app.agent_parts().unwrap();
    assert!(parts.images.h > 0.0);
    assert!(parts.images.bottom() <= parts.input.y);
    let tile = app.agent_image_tiles(parts.images)[0].1;
    let painted = pixels(&app, tile.inset(10.0, 24.0));
    assert!(
        painted
            .iter()
            .any(|&pixel| near(pixel, Color::hex(0x4473d2)))
    );
    let remove = parts
        .controls
        .iter()
        .find(|(c, _)| *c == Control::RemoveImage(0))
        .unwrap()
        .1;
    assert_eq!((remove.w, remove.h), (44.0, 44.0));
    assert_eq!(
        app.agent_control_at(center(remove).0, center(remove).1),
        Some(Control::RemoveImage(0))
    );
    let message = app.agent_draft_message();
    app.agent.session.begin_test_turn(&message);
    shoot_if_asked(&mut app, "agent-bubble-image-preview");
    let mut bubble = app.agent.bubbles.last().unwrap().1;
    let history = app.agent_parts().unwrap().history;
    bubble.y += history.y - app.agent.max_scroll + app.agent.from_end;
    assert!(
        pixels(&app, bubble)
            .iter()
            .any(|&pixel| near(pixel, Color::hex(0x4473d2))),
        "sent user bubble must render the attached image"
    );
    let mut image_hit = app
        .agent
        .transcript_controls
        .iter()
        .find(|(control, _)| matches!(control, Control::HistoryImage(_)))
        .unwrap()
        .1;
    image_hit.y += history.y - app.agent.max_scroll + app.agent.from_end;
    assert_eq!(
        app.agent_control_at(center(image_hit).0, center(image_hit).1),
        Some(Control::HistoryImage(0))
    );
    click(&mut app, center(image_hit));
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(path.as_path())
    );
    click(&mut app, center(remove));
    assert!(app.agent.images.is_empty());
    assert_eq!(app.agent.draft.text(), "这张图里有什么？");
    app.restore_agent_draft(&message);
    assert_eq!(app.agent.draft.text(), "这张图里有什么？");
    assert_eq!(app.agent.images.len(), 1);
    paint(&mut app);
    let tile = app.agent_image_tiles(app.agent_parts().unwrap().images)[0].1;
    click(&mut app, (tile.x + 6.0, tile.bottom() - 6.0));
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(path.as_path())
    );
}

#[test]
fn agent_image_tray_scrolls_by_keyboard_and_does_not_leak_into_new_chats() {
    let dir = sample_folder("agent-image-many");
    let mut app = app_with(&dir.join("src/main.rs"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    for i in 0..10 {
        let path = dir.join(format!("{i}.png"));
        std::fs::write(
            &path,
            winc_editor::paste::encode_png(1, 1, &[1, 2, 3, 255]).unwrap(),
        )
        .unwrap();
        assert!(app.attach_agent_image(&path));
    }
    paint(&mut app);
    let input = app.agent_parts().unwrap().input;
    for _ in 0..40 {
        if app.agent.focus == Control::Image(9) {
            break;
        }
        app.agent_tab(false);
    }
    assert_eq!(app.agent.focus, Control::Image(9));
    let parts = app.agent_parts().unwrap();
    let tile = parts
        .controls
        .iter()
        .find(|(c, _)| *c == Control::Image(9))
        .unwrap()
        .1;
    assert_eq!(tile.h, 56.0);
    assert_eq!(parts.input, input);
    assert!(parts.history.h > 0.0);
    app.agent.session.begin_test_turn("Earlier conversation");
    app.agent_message(0, &winc_config::Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
    app.press_agent(Control::New);
    assert!(app.agent.images.is_empty());
}
