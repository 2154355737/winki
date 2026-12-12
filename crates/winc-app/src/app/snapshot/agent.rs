//! Agent 面板的离屏交互测试。

use super::*;
use crate::app::agent::{ActivityState, Control, Progress, Role};
use crate::keymap::Action;

fn new_local_chat(app: &mut App) {
    app.press_agent(Control::New);
    app.run_menu_command(crate::app::MenuCommand::AgentNewLocalChat);
}

mod conversation;
mod links;
mod long_history;
mod numbers;
mod outline;
mod parallel;
mod plan;
mod queue;
mod resource_style;
mod sizing;
mod subagents;
mod terminal;
mod viewed_images;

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
        .chat
        .transcript_controls
        .iter()
        .find(|(c, _)| *c == control)
        .expect("transcript row exists");
    row.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
    let visible = row.intersect(history);
    assert!(visible.h > 0.0, "{control:?} must be visible");
    let (x, y) = center(visible);
    assert_eq!(app.agent_control_at(x, y), Some(control));
    click(app, (x, y));
    paint(app);
}

fn transcript_text(app: &mut App) -> String {
    app.agent.chat.transcript_text.select_all();
    let text = app.agent.chat.transcript_text.text().unwrap();
    app.agent.chat.transcript_text.clear();
    text
}

#[test]
fn codex_welcome_is_only_visible_in_an_idle_empty_chat() {
    let mut app = app_with(&sample_folder("codex-welcome"), true);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    assert!(app.run_action(Action::ToggleAgent));
    let _rpc = app.agent.capture_rpc();
    let first = app.agent.sessions.active_tab();
    shoot_if_asked(&mut app, "codex-welcome");
    let history = app.agent_parts().unwrap().history;
    let middle = history.y + history.h * 0.45;
    let brand = Rect::new(center(history).0 - 42.0, middle - 55.0, 84.0, 76.0);
    let heading = Rect::new(history.x + 16.0, middle + 21.0, history.w - 32.0, 38.0);
    let painted = |app: &App, area| {
        pixels(app, area)
            .iter()
            .any(|&pixel| !near(pixel, app.palette.sidebar_bg))
    };
    let has_welcome = |app: &App| painted(app, brand) || painted(app, heading);
    assert!(
        pixels(&app, brand)
            .iter()
            .any(|&pixel| near(pixel, app.palette.text)),
        "the welcome paints a brand mark above the title"
    );
    assert!(painted(&app, heading), "the welcome title has its own row");
    assert!(has_welcome(&app), "an empty chat paints a welcome heading");
    app.agent.chat.transcript_text.select_all();
    assert!(app.agent.chat.transcript_text.text().is_none());
    assert_eq!(app.agent.chat.max_scroll, 0.0);

    app.press_agent(Control::Sessions);
    paint(&mut app);
    assert!(app.agent_session_parts().is_some());
    assert!(!has_welcome(&app));
    app.press_agent(Control::Sessions);

    app.agent.chat.draft.set_text("First question");
    paint(&mut app);
    assert!(has_welcome(&app), "drafting does not hide the welcome");
    app.press_agent(Control::Send);
    assert!(app.agent.chat.session.waiting());
    paint(&mut app);
    assert!(
        !has_welcome(&app),
        "sending hides it before the first message"
    );

    app.agent.chat.session.begin_test_turn("First question");
    let done = winc_config::Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap();
    app.agent_message(0, &done);
    paint(&mut app);
    assert!(!has_welcome(&app), "a completed chat does not show it");
    assert!(transcript_text(&mut app).contains("First question"));
    new_local_chat(&mut app);
    paint(&mut app);
    assert!(has_welcome(&app));
    app.press_agent(Control::ChatTab(first));
    paint(&mut app);
    assert!(!has_welcome(&app));
}

#[test]
fn codex_welcome_animates_the_mark_once_and_respects_reduced_motion() {
    use std::time::Duration;

    let mut app = app_with(&sample_folder("codex-welcome-motion"), false);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    let tab = app.agent.sessions.active_tab();
    app.agent.welcome_motion = Some((tab, crate::app::Clock::new(Duration::from_secs(60))));
    paint(&mut app);
    let area = app.agent_parts().unwrap().history;
    let (cx, _) = center(area);
    let cy = area.y + area.h * 0.45;
    let mark = Rect::new(cx - 48.0, cy - 58.0, 96.0, 85.0);
    let heading = Rect::new(area.x, cy + 27.0, area.w, 32.0);
    let entered = pixels(&app, mark);
    let title = pixels(&app, heading);
    assert!(app.agent.indicator_due.is_some());

    app.agent.welcome_motion = Some((tab, crate::app::Clock::new(Duration::from_nanos(1))));
    paint(&mut app);
    let settled = pixels(&app, mark);
    assert_ne!(settled, entered, "the mark visibly changes during entry");
    assert_eq!(pixels(&app, heading), title, "the title stays still");
    assert!(app.agent.indicator_due.is_none(), "the animation stops");
    paint(&mut app);
    assert_eq!(pixels(&app, mark), settled, "redraw does not replay it");

    new_local_chat(&mut app);
    paint(&mut app);
    assert_eq!(
        app.agent.welcome_motion.unwrap().0,
        app.agent.sessions.active_tab()
    );
    assert!(app.agent.indicator_due.is_some());
    app.config.ui_animations = Some(false);
    paint(&mut app);
    assert_eq!(
        pixels(&app, mark),
        settled,
        "reduced motion shows the final mark"
    );
    assert!(app.agent.welcome_motion.is_none());
    assert!(app.agent.indicator_due.is_none());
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
    app.agent.chat.draft.set_text("Explain this function.");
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
        .chat
        .session
        .add(Role::User, "What does this project do?");
    app.agent.chat.session.add(
        Role::Command,
        "Get-ChildItem -LiteralPath . -Name\nGet-Content -LiteralPath src/main.rs",
    );
    let answer = "**入口文件**是 `src/main.rs`。\n\n- 查看项目说明\n- 运行测试\n\n```rust\nfn main() {}\n```\n\n![不加载](https://example.invalid/icon.png)";
    app.agent.chat.session.add(Role::Codex, answer);
    shoot_if_asked(&mut app, "codex-agent-light");
    let items = app.agent.chat.markdown.items(answer);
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
    assert_eq!(app.agent.chat.draft.text(), "Explain this function.");
    assert_eq!(app.editor.active().unwrap().id, document);

    app.run_action(Action::ToggleAgent);
    app.config.agent_enabled = Some(false);
    paint(&mut app);
    assert!(!app.agent.open);
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.agent.chat.session.history.is_empty());
}

#[test]
fn selection_is_explicit_and_does_not_follow_a_different_project() {
    let dir = sample_folder("codex-context");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, 2);
    assert!(app.run_action(Action::ToggleAgent));
    assert!(app.agent.chat.context.is_none());
    assert!(app.run_action(Action::AttachToAgent));
    assert_eq!(app.agent.chat.context.as_ref().unwrap().1, "fn");
    app.agent
        .chat
        .session
        .add(Role::User, "可以读工作区里的文件吗？");
    app.agent.chat.session.add(
        Role::Codex,
        "可以。**选区**已添加到当前消息。入口文件也可以用 `src/main.rs` 引用。",
    );
    shoot_if_asked(&mut app, "codex-agent-selection-dark");
    app.open_path(&sample_folder("codex-other-project"));
    paint(&mut app);
    assert!(app.agent.chat.context.is_none());
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(app.agent.chat.session.history.is_empty());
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
    app.agent.chat.session.add(Role::Codex, "Earlier reply");
    let new_at = center(rect(&app, Control::New));
    app.on_mouse_move(new_at.0, new_at.1);
    assert_eq!(app.pointer.hover, Hover::Agent(Control::New));
    assert!(app.pointer.hover.has_tooltip());
    click(&mut app, new_at);
    app.run_menu_command(crate::app::MenuCommand::AgentNewLocalChat);
    assert!(app.agent.chat.session.history.is_empty());
    assert_eq!(app.focus, Focus::Agent);
    let sessions = center(rect(&app, Control::Sessions));
    app.agent.chat.draft.set_text("Keep this draft");
    click(&mut app, sessions);
    assert!(app.agent_session_parts().is_some());
    assert!(app.agent.open);
    assert_eq!(app.agent.focus, Control::Sessions);
    app.agent_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Escape,
    ));
    assert!(app.agent_session_parts().is_none());
    assert_eq!(app.agent.chat.draft.text(), "Keep this draft");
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
    app.agent.prime_rpc();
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
    app.agent.chat.draft.set_text("Unsaved new chat draft");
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
        r#"{{"data":[{{"id":"one","name":"First chat","preview":{preview},"cwd":{cwd}}},{{"id":"other","preview":"Foreign chat","cwd":"other"}}],"nextCursor":"older"}}"#
    );
    respond(&mut app, &list, &entries);
    assert_eq!(app.agent.sessions.entries.len(), 1);
    assert_eq!(app.agent.sessions.entries[0].title(), "First chat");
    emit(
        &mut app,
        r#"{"method":"thread/name/updated","params":{"threadId":"one","threadName":" Codex  title "}}"#,
    );
    assert_eq!(app.agent.sessions.entries[0].title(), "Codex title");
    emit(
        &mut app,
        r#"{"method":"thread/name/updated","params":{"threadId":"one","threadName":null}}"#,
    );
    assert_eq!(
        app.agent.sessions.entries[0].title(),
        winc_i18n::t!("agent-session-untitled")
    );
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
    assert_eq!(app.agent.chat.draft.text(), "Unsaved new chat draft");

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
    assert_eq!(app.agent.chat.draft.text(), "Unsaved new chat draft");
    let slots = app.agent_session_parts().unwrap();
    click(&mut app, center(slots.row(0).0));
    let resume = receive("thread/resume");
    let resumed = format!(
        r#"{{"sandbox":{{"type":"workspaceWrite"}},"approvalPolicy":"on-request",
        "thread":{{"id":"one","cwd":{cwd},"name":"Resumed title"}},
        "initialTurnsPage":{{"data":[
            {{"id":"two","items":[{{"type":"agentMessage","text":"Second reply"}}]}},
            {{"id":"first","items":[{{"type":"userMessage","content":[{{"type":"text","text":"First question"}}]}},{{"type":"agentMessage","text":"First reply"}}]}}
        ]}}}}"#
    );
    respond(&mut app, &resume, &resumed);
    assert_eq!(
        app.agent_chat_title(app.agent.sessions.active_tab()),
        "Resumed title"
    );
    assert!(app.agent_session_parts().is_none());
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(app.agent.chat.images.is_empty());
    assert_eq!(
        app.agent
            .chat
            .session
            .history
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        ["First question", "First reply", "Second reply"]
    );
    app.agent.chat.draft.set_text("Draft for the first chat");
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
    assert!(app.agent.chat.session.history.is_empty());
    assert_eq!(app.agent.chat.draft.text(), "Unsaved new chat draft");
    assert_eq!(app.agent.chat.images.len(), 1);
    assert_eq!(app.agent.chat.images[0].path, image_path);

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
    assert_eq!(app.agent.chat.draft.text(), "Draft for the first chat");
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
    // An unrelated pending turn does not lock the session manager.
    assert!(app.agent_control_enabled(Control::SessionArchive(11)));
}

#[test]
fn codex_switches_open_chats_without_resuming_or_leaving_the_app_server() {
    use winc_config::Json;

    let mut app = app_with(&sample_folder("codex-new-chat-reuse"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    let rpc = app.agent.capture_rpc();
    app.agent.prime_rpc();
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
    let open = |app: &mut App, resume: bool| {
        app.press_agent(Control::Sessions);
        respond(
            app,
            &receive("thread/list"),
            &format!(r#"{{"data":[{{"id":"one","name":"First chat","cwd":{cwd}}}]}}"#),
        );
        app.press_agent(Control::SessionOpen(0));
        if !resume {
            assert!(rpc.try_recv().is_err());
            return;
        }
        respond(
            app,
            &receive("thread/resume"),
            &format!(
                r#"{{"sandbox":{{"type":"workspaceWrite"}},"approvalPolicy":"on-request","thread":{{"id":"one","cwd":{cwd}}}}}"#
            ),
        );
        respond(
            app,
            &receive("thread/turns/list"),
            r#"{"data":[],"nextCursor":null}"#,
        );
    };
    open(&mut app, true);
    app.agent.chat.draft.set_text("First chat draft");
    new_local_chat(&mut app);
    assert!(
        rpc.try_recv().is_err(),
        "switching must keep the other subscription"
    );
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(app.agent.chat.session.history.is_empty());
    open(&mut app, false);
    assert_eq!(app.agent.chat.draft.text(), "First chat draft");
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
    app.agent.prime_rpc();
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
    app.agent.prime_rpc();
    emit(&mut app, r#"{"id":1,"result":{}}"#);
    emit(
        &mut app,
        r#"{"id":5,"error":{"message":"Could not list models"}}"#,
    );
    assert_eq!(count(&app, "Could not list models"), 1);

    app.agent
        .chat
        .session
        .begin_test_turn("Fail the current turn");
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
            .chat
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
        .chat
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
            .chat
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

    app.agent.chat.draft.set_text(&"x".repeat(16 * 1024 + 1));
    app.press_agent(Control::Input);
    assert_eq!(count(&app, winc_i18n::t!("agent-prompt-too-large")), 1);
}

#[test]
fn composer_keeps_controls_and_transcript_separate_at_the_minimum_size() {
    let dir = sample_folder("codex-compact");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.chat.context = Some(("a.txt".into(), "fn".into()));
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
            Control::Maximize | Control::New | Control::Sessions | Control::ChatTab(_)
        ) {
            assert_eq!(parts.composer.intersect(*rect), *rect);
        }
    }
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
    app.agent.chat.session.set_test_title("Hi");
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

    new_local_chat(&mut app);
    let long = app.agent.sessions.active_tab();
    app.agent
        .chat
        .session
        .set_test_title(&"Long conversation title ".repeat(8));
    app.agent.chat.draft.set_text("Unsent follow-up");
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    assert_eq!(rect(&parts, Control::ChatTab(short)).w, small.w);
    let wide = rect(&parts, Control::ChatTab(long));
    assert!(small.w < wide.w && wide.w < parts.chat_row.w);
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
    app.agent
        .chat
        .session
        .begin_test_turn("Earlier conversation");
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
    app.agent.chat.draft.set_text("Old draft");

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
    assert!(app.agent.chat.session.history.is_empty());
    assert!(app.agent.chat.draft.text().is_empty());
    assert_eq!(app.agent_chat_title(fresh), winc_i18n::t!("agent-new"));
}

#[test]
fn codex_chat_tabs_keep_unsent_drafts_and_support_narrow_overflow() {
    let mut app = app_with(&sample_folder("codex-chat-tabs"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let tab = |app: &App| app.agent.sessions.active_tab();
    let first = tab(&app);
    app.agent.chat.draft.set_text("First unsent question");
    new_local_chat(&mut app);
    let second = tab(&app);
    assert_ne!(first, second);
    app.agent.chat.draft.set_text("Second unsent question");
    new_local_chat(&mut app);
    let third = tab(&app);
    let new_chat = winc_i18n::t!("agent-new");
    assert_eq!(app.agent_chat_title(first), new_chat);
    assert_eq!(app.agent_chat_title(second), new_chat);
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
    assert_eq!(app.agent.chat.draft.text(), "First unsent question");
    app.press_agent(Control::ChatTab(second));
    assert_eq!(tab(&app), second);
    assert_eq!(app.agent.chat.draft.text(), "Second unsent question");
    app.press_agent(Control::ChatClose(second));
    assert_eq!(tab(&app), third);
    assert!(app.agent.chat.draft.text().is_empty());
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
    new_local_chat(&mut app);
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
    app.agent.chat.draft.set_text("A short draft.");
    paint(&mut app);
    assert_eq!(app.agent_parts().unwrap().input, empty.input);

    app.agent.chat.draft.set_text(&"视觉折行 ".repeat(18));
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

    app.agent.chat.draft.set_text(&"One line\n".repeat(15));
    shoot_if_asked(&mut app, "codex-composer-expanded");
    let capped = app.agent_parts().unwrap();
    assert_eq!(capped.input.h, 6.0 * crate::view::AREA_LINE);
    let (x, y) = center(capped.input);
    assert!(app.agent.chat.draft.view.scroll > 0.0);
    assert!(app.scroll_agent(x, y, -1000.0));
    paint(&mut app);
    assert_eq!(app.agent.chat.draft.view.scroll, 0.0);
    assert_eq!(app.agent.chat.from_end, 0.0);

    app.agent.chat.draft.set_text("");
    paint(&mut app);
    assert_eq!(app.agent_parts().unwrap().input, empty.input);
}

#[test]
fn codex_drag_copies_across_a_user_bubble_and_rendered_markdown() {
    let mut app = app_with(&sample_folder("codex-select-text"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.chat.session.add(Role::User, "拖选这句话");
    app.agent
        .chat
        .session
        .add(Role::Codex, "**入口**是 `main.rs`。");
    paint(&mut app);
    let offset =
        app.agent_parts().unwrap().history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
    let a = app.agent.chat.bubbles[0].1;
    let b = app.agent.chat.bubbles[1].1;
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
    app.agent.chat.session.add(Role::User, "Keep my prompt");
    app.agent
        .chat
        .session
        .add(Role::Codex, "**Original Markdown**");
    paint(&mut app);
    let offset =
        app.agent_parts().unwrap().history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
    let reply = app.agent.chat.bubbles[1];
    let (copy, mut button) = app.agent.chat.bubble_actions[2];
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
    let restore = Control::RestoreDraft(app.agent.chat.bubbles[0].0);
    assert_eq!(app.agent.focus, restore);
    app.agent.chat.draft.set_text("Existing draft");
    app.press_agent(restore);
    assert_eq!(app.agent.chat.draft.text(), "Existing draft");
    app.agent.chat.draft.set_text("");
    app.press_agent(restore);
    assert_eq!(app.focus, Focus::Agent);
    assert_eq!(app.agent.chat.draft.text(), "Keep my prompt");
    assert_eq!(app.agent.chat.session.history.len(), 2);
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
        .chat
        .session
        .begin_test_turn("可以帮我看看项目入口吗？");
    paint(&mut app);

    let parts = app.agent_parts().unwrap();
    let history_before = pixels(&app, parts.history);
    let composer_before = pixels(&app, parts.composer);
    app.agent_message(0, &winc_config::Json::parse(r#"{"method":"item/started","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"reasoning","type":"reasoning"}}}"#).unwrap());
    assert_eq!(app.agent.chat.session.progress(), Some(Progress::Thinking));
    app.config.ui_animations = Some(true);
    shoot_if_asked(&mut app, "codex-thinking-dark");
    assert!(app.agent.indicator_due.is_some());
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
    assert_eq!(app.agent.chat.session.progress(), None);
    assert!(app.agent.indicator_due.is_none());
    assert!(pixels(&app, parts.history) != active);
    let (_, _, _, h, m, s) = crate::system::local_time_at(1_700_000_000);
    app.agent.chat.transcript_text.select_all();
    let transcript = app.agent.chat.transcript_text.text().unwrap();
    assert!(transcript.contains(&format!("{h:02}:{m:02}:{s:02} · ")));
    assert!(transcript.contains(" · 42 tokens"));
}

#[test]
fn codex_waits_for_terminal_above_the_composer_until_all_commands_end() {
    use winc_config::Json;

    let dir = sample_folder("codex-terminal-wait");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.chat.session.begin_test_turn("Build the project");
    paint(&mut app);
    let before = app.agent_parts().unwrap();
    let send = |app: &mut App, method: &str, turn: &str, item: &str| {
        let event = format!(
            r#"{{"method":"item/{method}","params":{{"threadId":"fixture","turnId":"{turn}","item":{item}}}}}"#
        );
        app.agent_message(0, &Json::parse(&event).unwrap());
        paint(app);
    };
    let build = r#"{"id":"build","type":"commandExecution","command":"cargo build"}"#;
    let check = r#"{"id":"check","type":"commandExecution","command":"cargo check"}"#;
    let reasoning = r#"{"id":"reasoning","type":"reasoning"}"#;

    send(&mut app, "started", "stale", build);
    assert_eq!(app.agent_parts().unwrap().history, before.history);
    send(&mut app, "started", "fixture", build);
    let active = app.agent_parts().unwrap();
    let row = active.terminal_status;
    assert!(row.h > 0.0 && row.h <= 24.0);
    assert!(active.history.bottom() < row.y);
    assert!(row.bottom() < active.composer.y);
    assert_eq!(active.composer, before.composer);
    let ink = pixels(&app, row);
    assert!(ink.iter().any(|pixel| *pixel != ink[0]));
    shoot_if_asked(&mut app, "codex-terminal-wait");

    send(&mut app, "started", "fixture", check);
    send(&mut app, "started", "fixture", reasoning);
    assert_eq!(app.agent.chat.session.progress(), Some(Progress::Thinking));
    assert_eq!(pixels(&app, row), ink);
    send(&mut app, "completed", "fixture", check);
    assert_eq!(pixels(&app, row), ink);
    send(&mut app, "completed", "stale", build);
    assert_eq!(app.agent_parts().unwrap().terminal_status, row);
    send(&mut app, "completed", "fixture", build);
    let done = app.agent_parts().unwrap();
    assert_eq!(done.history, before.history);
    assert_eq!(done.terminal_status, Rect::default());
    assert!(pixels(&app, row).iter().all(|pixel| *pixel == ink[0]));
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
        .chat
        .session
        .begin_test_turn("检查项目目录，再搜索 Rust 指南。");
    app.agent_message(0, &Json::parse(r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"cmd","type":"commandExecution","command":"exit 3","exitCode":3,"status":"failed"}}}"#).unwrap());
    paint(&mut app);
    let history = app.agent_parts().unwrap().history;
    let (_, row) = app.agent.chat.transcript_controls[0];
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
            .chat
            .session
            .add(Role::Codex, format!("History entry {i}"));
    }
    paint(&mut app);
    assert!(app.agent.chat.max_scroll > 0.0);
    assert_eq!(app.agent.chat.from_end, 0.0);
    let former_track = Rect::new(history.right() - 3.0, history.y + 4.0, 3.0, history.h - 8.0);
    assert!(flat(&app, former_track));
    let before_scroll = pixels(&app, history);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 4.0), TouchPhase::Moved);
    paint(&mut app);
    assert!(app.agent.chat.from_end > 0.0);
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
        .chat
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
    let rows = &app.agent.chat.transcript_controls;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, r)| r.h == 30.0));
    let running_command = app.agent.chat.session.history[1].activity.as_ref().unwrap();
    assert!(running_command.summary().contains(" · Get-ChildItem"));
    assert_eq!(
        app.agent.chat.session.history[2]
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
    app.agent.chat.session.add(
        Role::Codex,
        "已找到 **Rust Edition 指南**。项目文档读取失败，可以展开命令查看原因。",
    );
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
    shoot_if_asked(&mut app, "codex-activity-completed");
    let controls = app
        .agent
        .chat
        .transcript_controls
        .iter()
        .map(|(c, _)| *c)
        .collect::<Vec<_>>();
    assert_eq!(controls, [Control::Activity(0), Control::Summary(1)]);

    // 命令留在原位置，网页操作从本轮摘要展开。
    app.agent_tab(true);
    assert!(matches!(app.agent.focus, Control::CopyBubble(_)));
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Summary(1));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    paint(&mut app);
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Activity(0));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    shoot_if_asked(&mut app, "codex-activity-expanded");
    let (_, row) = *app
        .agent
        .chat
        .transcript_controls
        .iter()
        .find(|(control, _)| *control == Control::CopyCommand(0))
        .unwrap();
    let parts = app.agent_parts().unwrap();
    let offset = parts.history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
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
    app.agent.chat.session.begin_test_turn("请检查测试是否通过");
    let receive = |app: &mut App, event: &str| app.agent_message(0, &Json::parse(event).unwrap());
    receive(
        &mut app,
        r#"{"id":"allow-test","method":"item/commandExecution/requestApproval","params":{"threadId":"fixture","turnId":"fixture","command":"cargo test --locked -p winc-app","cwd":"E:\\Rust\\winc-src","reason":"需要运行本地测试。"}}"#,
    );
    shoot_if_asked(&mut app, "codex-approval-pending");
    let parts = app.agent_parts().unwrap();
    for (control, rect) in &app.agent.chat.transcript_controls {
        assert!(matches!(control, Control::Deny(0) | Control::Allow(0)));
        let screen = (
            rect.x + rect.w / 2.0,
            parts.history.y + rect.y + rect.h / 2.0 - app.agent.chat.max_scroll
                + app.agent.chat.from_end,
        );
        assert!(parts.history.contains(screen.0, screen.1));
        assert_eq!(app.agent_control_at(screen.0, screen.1), Some(*control));
        assert!(!parts.composer.contains(screen.0, screen.1));
    }
    assert_eq!(app.agent.chat.transcript_controls.len(), 2);
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Allow(0));
    receive(
        &mut app,
        r#"{"method":"serverRequest/resolved","params":{"threadId":"fixture","requestId":"allow-test"}}"#,
    );
    assert_eq!(app.focus, Focus::Agent);
    app.agent.chat.session.add(Role::Codex, "本次任务结束。");
    receive(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    );
    paint(&mut app);
    assert_eq!(app.agent.chat.transcript_controls.len(), 1);
    app.press_agent(Control::Summary(1));
    shoot_if_asked(&mut app, "codex-approval-archived");
    assert_eq!(
        app.agent.chat.transcript_controls[1].0,
        Control::Approval(0)
    );
    app.press_agent(Control::Approval(0));
    paint(&mut app);
    assert_eq!(app.agent.chat.transcript_controls.len(), 2);
    assert!(app.agent.chat.session.approval().is_none());
}

#[test]
fn codex_long_approval_reveals_the_command_before_its_actions() {
    use winc_config::Json;

    let dir = sample_folder("codex-long-approval");
    let mut app = app_with(&dir, true);
    app.frame.renderer = Some(offscreen(&app, (880.0, 460.0), SCALE));
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.chat.session.begin_test_turn("Run a local check");
    let command = Json::String("echo check\n".repeat(40)).compact();
    let request = format!(
        r#"{{"id":12,"method":"item/commandExecution/requestApproval","params":{{"threadId":"fixture","turnId":"fixture","command":{command}}}}}"#
    );
    app.agent_message(0, &Json::parse(&request).unwrap());
    paint(&mut app);
    let history = app.agent_parts().unwrap().history;
    let (control, allow) = app.agent.chat.transcript_controls[1];
    assert_eq!(control, Control::Allow(0));
    let screen_y = |app: &App| {
        history.y + center(allow).1 - app.agent.chat.max_scroll + app.agent.chat.from_end
    };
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
    app.agent.chat.session.begin_test_turn("先问我三个问题。");
    let rpc = app.agent.capture_rpc();
    let event = Json::parse(r#"{"id":37,"method":"item/tool/requestUserInput","params":{"threadId":"fixture","turnId":"fixture","itemId":"call","isBlocking":false,"questions":[{"id":"mode","header":"模式","question":"想要哪种回答？","isOther":true,"options":[{"label":"快速","description":"只给关键结论。"},{"label":"详细","description":"说明原因和步骤。"}]},{"id":"note","header":"附加信息","question":"附上哪条备注？","options":null,"isSecret":true},{"id":"format","header":"格式","question":"用什么格式？","options":[{"label":"表格","description":""}]}]}}"#).unwrap();
    app.agent_message(0, &event);
    shoot_if_asked(&mut app, "codex-user-input-pending");
    let submit = Control::SubmitAnswers(0);
    let next = Control::ContinueAnswers(0, 1);
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(app.agent.chat.session.progress(), Some(Progress::UserInput));
    assert!(!app.agent_control_enabled(submit));
    assert!(!app.agent_control_enabled(next));
    assert!(!app.agent_control_enabled(Control::AnswerText(0, 1)));
    app.agent.chat.transcript_text.select_all();
    let selected = app.agent.chat.transcript_text.text().unwrap();
    assert!(selected.contains("1/3"));
    assert!(!selected.contains("附上哪条备注？"));
    let history = app.agent_parts().unwrap().history;
    let detail = Control::AnswerChoice(0, 0, 1);
    let (_, row) = app
        .agent
        .chat
        .transcript_controls
        .iter()
        .find(|(c, _)| *c == detail)
        .unwrap();
    let footer = app.agent.chat.transcript_controls.last().unwrap().1;
    let parts = app.agent_parts().unwrap();
    assert_eq!(app.agent.chat.max_scroll, 0.0);
    assert_eq!(parts.composer.y - (parts.history.y + footer.bottom()), 18.0);
    let (x, y) = center(*row);
    let screen = (
        x,
        y + history.y - app.agent.chat.max_scroll + app.agent.chat.from_end,
    );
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
    app.agent.chat.transcript_text.select_all();
    let selected = app.agent.chat.transcript_text.text().unwrap();
    assert!(selected.contains("2/3"));
    assert!(!selected.contains("demo"));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert!(rpc.try_recv().is_err());
    assert!(app.agent.chat.draft.text().is_empty());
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
    assert!(app.agent.chat.session.busy());
    assert_eq!(app.focus, Focus::Agent);
    assert!(!app.agent_control_enabled(submit));
    app.press_agent(submit);
    assert!(rpc.try_recv().is_err());
    shoot_if_asked(&mut app, "codex-user-input-answered");
    assert!(app.agent.chat.transcript_controls.is_empty());
    app.agent.chat.transcript_text.select_all();
    let transcript = app.agent.chat.transcript_text.text().unwrap();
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
    app.agent.chat.session.begin_test_turn("Ask for a choice.");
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
    assert!(app.agent.chat.draft.text().is_empty());
    app.agent_message(0, &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"interrupted"}}}"#).unwrap());
    assert!(!app.agent.chat.session.busy());
    assert!(
        !app.agent
            .chat
            .session
            .history
            .iter()
            .any(|m| matches!(m.role, Role::Answered))
    );
    app.agent.chat.session.begin_test_turn("Ask again.");
    app.agent_message(0, &event);
    assert!(app.agent.chat.session.user_input().is_some());
    app.open_path(&sample_folder("codex-question-other-project"));
    paint(&mut app);
    assert!(app.agent.chat.session.user_input().is_none());
    assert!(app.agent.chat.transcript_controls.is_empty());
}

#[test]
fn a_question_taller_than_the_history_can_be_answered_and_submitted_by_tab() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-tall-question"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent
        .chat
        .session
        .begin_test_turn("Ask a long question.");
    let rpc = app.agent.capture_rpc();
    let lead = "Which kind of response do you prefer?\\n".repeat(60);
    let event = format!(
        r#"{{"id":"wide","method":"item/tool/requestUserInput","params":{{"threadId":"fixture","turnId":"fixture","itemId":"call","isBlocking":true,"questions":[{{"id":"answer","header":"Answer","question":"{lead}","options":[{{"label":"Detailed","description":"More steps."}}]}}]}}}}"#
    );
    app.agent_message(0, &Json::parse(&event).unwrap());
    paint(&mut app);
    let history = app.agent_parts().unwrap().history;
    assert!(
        app.agent.chat.from_end > 0.0,
        "a tall form should reveal its top"
    );
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::AnswerChoice(0, 0, 0));
    app.agent_key(&Key::Named(NamedKey::Space));
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::SubmitAnswers(0));
    paint(&mut app);
    let (_, submit) = app.agent.chat.transcript_controls.last().unwrap();
    assert!(submit.bottom() - app.agent.chat.max_scroll + app.agent.chat.from_end <= history.h);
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
    app.agent.prime_rpc();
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
    assert_eq!(
        app.agent.chat.session.preferences.model_label(),
        "Fixture Model"
    );
    assert_eq!(
        app.agent.chat.session.preferences.active_effort(),
        Some("high")
    );
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Plan);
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
    app.agent.chat.session.begin_test_turn("Continue");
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
    let resource_home = tempfile::tempdir().unwrap();
    app.refresh_agent_settings(Some(resource_home.path().to_owned()), None);
    let rpc = app.agent.capture_rpc();
    app.agent.chat.draft.set_text("Keep this draft");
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
        app.agent.chat.footer_widths,
    );
    click(&mut app, center(quick));
    shoot_if_asked(&mut app, "codex-quick-actions");
    let popup = &app.popup().unwrap().levels[0];
    assert!(popup.rect.bottom() <= parts.composer.y);
    assert_eq!(popup.rows.len(), 6);
    assert!(
        matches!(&popup.rows[1], PopupRow::Item { key, enabled: false, .. } if key == "/compact")
    );
    let status = center(popup.row_rects[4]);
    click(&mut app, status);
    assert_eq!(app.agent.chat.draft.text(), "Keep this draft");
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
    assert_eq!(list.rows.len(), 6);
    assert!(
        list.rows
            .iter()
            .all(|row| !matches!(row, PopupRow::Submenu { .. }))
    );
    assert!(list.rows[..5].iter().all(|row| matches!(
        row,
        PopupRow::Item { label, icon: Some(_), .. } if label.subtitle.is_some()
    )));
    assert!(list.row_rects[..5].iter().all(|row| row.h == 24.0));
    assert!(!app.popup_logical_key(&Key::Character("st".into())));
    app.edit_field(|field| field.insert("st"));
    shoot_if_asked(&mut app, "codex-slash-filter");
    assert!(
        matches!(&app.popup().unwrap().levels[0].rows[..], [PopupRow::Item { key, enabled: true, .. }] if key == "/status")
    );
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert!(app.agent_usage_popup().is_some());
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(rpc.try_recv().is_err());

    click(&mut app, center(parts.input));
    type_in(&mut app, "/compact");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(app.agent.chat.draft.text(), "/compact");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Escape)));
    assert!(app.agent.open && app.popup().is_none());
    assert_eq!(app.agent.chat.draft.text(), "/compact");
    type_in(&mut app, "/src/main.rs");
    assert!(app.popup().is_none());
    assert_eq!(app.agent.chat.draft.text(), "/src/main.rs");
    assert!(rpc.try_recv().is_err());

    app.agent.chat.session.begin_test_turn("First question");
    let completed = winc_config::Json::parse(
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    ).unwrap();
    app.agent_message(0, &completed);
    type_in(&mut app, "/compact");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(
        app.agent.chat.session.progress(),
        Some(Progress::Compacting)
    );
    assert!(app.agent.chat.draft.text().is_empty());
    let compact = rpc.try_recv().unwrap();
    assert_eq!(
        compact.get("method").and_then(winc_config::Json::as_str),
        Some("thread/compact/start")
    );
    assert!(rpc.try_recv().is_err());
}

#[test]
fn composer_resource_list_fills_width_while_other_popovers_stay_compact() {
    use crate::app::agent::{USAGE_PAD, USAGE_ROW, USAGE_RULE};

    let mut app = app_with(&sample_folder("codex-popover-alignment"), true);
    app.frame.renderer = Some(offscreen(&app, (1600.0, 820.0), SCALE));
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let resource_home = tempfile::tempdir().unwrap();
    app.refresh_agent_settings(Some(resource_home.path().to_owned()), None);
    let _rpc = app.agent.capture_rpc();
    assert_eq!(USAGE_PAD, crate::app::POPUP_PAD);
    assert_eq!(USAGE_ROW, crate::view::POPUP_ROW);
    assert_eq!(USAGE_RULE, crate::view::POPUP_SEPARATOR);

    for width in [320.0, 480.0, 720.0] {
        app.drag_agent_width(Some(width));
        for draft in ["/", "/\nsecond line\nthird line"] {
            app.agent.chat.draft.set_text(draft);
            paint(&mut app);
            let composer = app.agent_parts().unwrap().composer;
            let panel = app.layout.agent;
            let assert_aligned = |control, card: Rect| {
                if control == Control::Permission {
                    assert_eq!(card.right(), composer.right());
                } else {
                    assert_eq!(card.x, composer.x);
                }
                if control == Control::Quick {
                    assert_eq!(card.w, composer.w);
                } else {
                    assert!(card.w <= composer.w.min(420.0));
                }
                if control != Control::Quick && width >= 480.0 {
                    assert!(
                        card.w < composer.w,
                        "a wider dock must not stretch the popover"
                    );
                }
                assert_eq!(card.bottom(), composer.y - 6.0);
                assert_eq!(card.intersect(panel), card);
            };

            for control in [Control::Quick, Control::Permission, Control::Model] {
                let button = app
                    .agent_parts()
                    .unwrap()
                    .controls
                    .into_iter()
                    .find(|(candidate, _)| *candidate == control)
                    .unwrap()
                    .1;
                click(&mut app, center(button));
                paint(&mut app);
                let list = &app.popup().unwrap().levels[0];
                assert_aligned(control, list.rect);
                assert_eq!(list.row_rects[0].y - list.rect.y, USAGE_PAD);
                assert_eq!(
                    list.rect.bottom() - list.row_rects.last().unwrap().bottom(),
                    USAGE_PAD
                );
                if width == 720.0 && draft == "/" {
                    let name = match control {
                        Control::Quick => "codex-compact-quick-wide",
                        Control::Permission => "codex-compact-permission-wide",
                        _ => "codex-compact-model-wide",
                    };
                    shoot_if_asked(&mut app, name);
                }
                app.dismiss_popup();
            }

            let input = app.agent_parts().unwrap().input;
            click(&mut app, center(input));
            app.agent.chat.draft.set_text("/");
            app.sync_agent_slash();
            paint(&mut app);
            let composer = app.agent_parts().unwrap().composer;
            let slash = app.popup().unwrap().levels[0].rect;
            assert_eq!(slash.x, composer.x);
            assert_eq!(slash.w, composer.w);
            assert_eq!(slash.bottom(), composer.y - 6.0);
            app.dismiss_popup();

            let button = app
                .agent_parts()
                .unwrap()
                .controls
                .into_iter()
                .find(|(control, _)| *control == Control::Usage)
                .unwrap()
                .1;
            click(&mut app, center(button));
            let usage = app.agent_usage_popup().unwrap();
            assert_eq!(usage.right(), composer.right());
            assert_eq!(usage.w, composer.w.min(300.0));
            assert_eq!(usage.bottom(), slash.bottom());
            if width == 720.0 && draft == "/" {
                shoot_if_asked(&mut app, "codex-compact-usage-wide");
            }
            app.dismiss_agent_usage();
        }
    }

    // An already-open menu follows both width and input-height changes.
    app.press_agent(Control::Permission);
    paint(&mut app);
    let natural_width = app.popup().unwrap().levels[0].rect.w;
    app.drag_agent_width(Some(320.0));
    app.agent.chat.draft.set_text("first\nsecond\nthird");
    paint(&mut app);
    let expected = app
        .agent_composer_popup(Control::Permission, natural_width, 170.0)
        .unwrap();
    assert_eq!(app.popup().unwrap().levels[0].rect, expected);

    // In a short window it scrolls above the composer, never over the input.
    let height = 220.0 + crate::theme::TOP_BAR_END + crate::theme::STATUS_HEIGHT;
    app.frame.renderer = Some(offscreen(&app, (1000.0, height), SCALE));
    app.relayout();
    paint(&mut app);
    let list = &app.popup().unwrap().levels[0];
    assert!(list.rect.h < list.content);
    assert!(list.rect.y >= app.agent_parts().unwrap().history.y);
    assert!(app.popup_logical_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::ArrowUp
    )));
    paint(&mut app);
    assert!(app.popup().unwrap().levels[0].scroll > 0.0);
    shoot_if_asked(&mut app, "codex-permission-menu-short");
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
    assert_eq!(app.agent.chat.draft.text(), "/");
    assert!(app.popup().is_none());
}

#[test]
fn context_usage_popover_tracks_rpc_and_dismisses_without_sending_messages() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-context-usage"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.chat.session.begin_test_turn("Inspect context");
    let rpc = app.agent.capture_rpc();
    let permission = app.agent.chat.session.preferences.permission;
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
    assert!(app.agent.chat.session.context_usage.is_none());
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
    assert_eq!(app.agent.chat.session.preferences.permission, permission);
    assert!(rpc.try_recv().is_err());

    click(&mut app, center(button));
    app.agent_closed(0, None);
    assert!(app.agent_usage_popup().is_none());
    assert!(app.agent.chat.session.context_usage.is_none());
}

#[test]
fn context_usage_popover_breaks_down_tools_and_scrolls_independently() {
    use crate::app::agent::ToolKind;
    use winc_config::Json;
    use winit::dpi::PhysicalPosition;
    use winit::event::{MouseScrollDelta, TouchPhase};
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-tool-usage"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.chat.session.begin_test_turn("Inspect usage");
    let rpc = app.agent.capture_rpc();
    for (method, item) in [
        (
            "started",
            r#"{"id":"m1","type":"mcpToolCall","server":"docs","tool":"lookup"}"#,
        ),
        (
            "completed",
            r#"{"id":"m1","type":"mcpToolCall","server":"docs","tool":"lookup","status":"completed"}"#,
        ),
        (
            "completed",
            r#"{"id":"m2","type":"mcpToolCall","server":"docs","tool":"lookup","status":"failed"}"#,
        ),
        (
            "completed",
            r#"{"id":"m3","type":"mcpToolCall","server":"docs","tool":"read","status":"completed"}"#,
        ),
        (
            "completed",
            r#"{"id":"c1","type":"commandExecution","command":"git status","exitCode":0,"status":"completed"}"#,
        ),
        (
            "completed",
            r#"{"id":"f1","type":"fileChange","changes":[],"status":"completed"}"#,
        ),
        (
            "completed",
            r#"{"id":"w1","type":"webSearch","query":"documentation"}"#,
        ),
        (
            "completed",
            r#"{"id":"d1","type":"dynamicToolCall","tool":"prompt","success":true,"status":"completed"}"#,
        ),
        (
            "completed",
            r#"{"id":"s1","type":"collabAgentToolCall","tool":"spawnAgent","status":"completed"}"#,
        ),
        (
            "completed",
            r#"{"id":"i1","type":"imageView","path":"fixture.png"}"#,
        ),
        (
            "completed",
            r#"{"id":"a1","type":"agentMessage","text":"Done."}"#,
        ),
    ] {
        let event = format!(
            r#"{{"method":"item/{method}","params":{{"threadId":"fixture","turnId":"fixture","item":{item}}}}}"#
        );
        app.agent_message(0, &Json::parse(&event).unwrap());
    }
    let usage = &app.agent.chat.session.tool_usage;
    assert_eq!(usage.counts.values().sum::<usize>(), 9);
    assert_eq!(usage.counts[&ToolKind::Mcp], 3);
    assert_eq!(usage.mcp[&("docs".into(), "lookup".into())], 2);
    for kind in [
        ToolKind::Terminal,
        ToolKind::FileChange,
        ToolKind::Web,
        ToolKind::Dynamic,
        ToolKind::Subagent,
        ToolKind::Image,
    ] {
        assert_eq!(usage.counts[&kind], 1);
    }
    app.agent_message(0, &Json::parse(
        r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"fixture","turnId":"fixture","tokenUsage":{"last":{"totalTokens":135600,"inputTokens":117000,"cachedInputTokens":114100},"total":{"totalTokens":3100000,"inputTokens":2982000,"cachedInputTokens":2550000},"modelContextWindow":983000}}}"#
    ).unwrap());
    paint(&mut app);
    let parts = app.agent_parts().unwrap();
    let button = parts
        .controls
        .iter()
        .find(|(c, _)| *c == Control::Usage)
        .unwrap()
        .1;
    click(&mut app, center(button));
    shoot_if_asked(&mut app, "codex-tool-usage");
    let dock = app.layout.agent;
    app.layout.agent = Rect::new(dock.x, dock.y, 244.0, 260.0);
    let card = app.agent_usage_popup().unwrap();
    assert!(app.agent_usage_content_height() > card.h);
    assert_eq!(card.intersect(app.layout.agent), card);
    app.pointer.mouse = center(card);
    let transcript = app.agent.chat.from_end;
    let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -40.0));
    app.on_wheel_event(delta, TouchPhase::Moved);
    let scrolled = app.agent_usage_scroll(card);
    assert!(scrolled > 0.0);
    // Touch scrolling uses the shared target instead of the mouse-event entry point.
    app.on_wheel(delta);
    assert!(app.agent_usage_scroll(card) > scrolled);
    assert_eq!(app.agent.chat.from_end, transcript);
    assert!(app.agent_key(&Key::Named(NamedKey::End)));
    assert_eq!(
        app.agent_usage_scroll(card),
        app.agent_usage_content_height() - card.h
    );
    assert!(app.agent_key(&Key::Named(NamedKey::Home)));
    assert_eq!(app.agent_usage_scroll(card), 0.0);
    assert!(app.agent_key(&Key::Named(NamedKey::PageDown)));
    assert!(app.agent_usage_scroll(card) > 0.0);
    assert!(app.agent_key(&Key::Named(NamedKey::Escape)));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(app.agent_usage_scroll(card), 0.0);
    assert!(rpc.try_recv().is_err());
}

#[test]
fn clicking_a_command_does_not_draw_keyboard_focus() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let mut app = app_with(&sample_folder("codex-pointer-focus"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.chat.session.begin_test_turn("Read a file");
    app.agent_message(0, &Json::parse(
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"command","type":"commandExecution","command":"Get-Content missing.txt","status":"failed","exitCode":1}}}"#
    ).unwrap());
    let row = |app: &App| {
        let history = app.agent_parts().unwrap().history;
        let mut rect = app
            .agent
            .chat
            .transcript_controls
            .iter()
            .find(|(c, _)| *c == Control::Activity(0))
            .unwrap()
            .1;
        rect.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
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
    assert!(app.agent.chat.expanded.contains(&Control::Activity(0)));
    assert_eq!(app.agent.focus, Control::Activity(0));
    shoot_if_asked(&mut app, "codex-command-pointer-focus");
    assert!(
        !shows_accent(&app),
        "pointer activation should not draw a focus stripe"
    );
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert!(!app.agent.chat.expanded.contains(&Control::Activity(0)));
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
            r#"{{"method":"item/completed","params":{{"threadId":"fixture","turnId":"fixture","item":{{"id":"{id}","type":"webSearch","query":"Rust Book"}}}}}}"#
        );
        app.agent_message(0, &Json::parse(&event).unwrap());
    };
    let controls = |app: &App| {
        app.agent
            .chat
            .transcript_controls
            .iter()
            .map(|(control, _)| *control)
            .collect::<Vec<_>>()
    };
    app.agent.chat.session.begin_test_turn("First");
    op(&mut app, "one");
    app.agent.chat.session.add(Role::Codex, "First update");
    op(&mut app, "two");
    app.agent.chat.session.add(Role::Codex, "First answer");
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
            .chat
            .session
            .history
            .iter()
            .filter(|m| matches!(m.role, Role::Codex))
            .count(),
        2
    );

    app.agent.chat.session.begin_test_turn("Second");
    app.agent
        .chat
        .session
        .add(Role::Codex, "No operations needed");
    app.agent_message(0, &done);
    app.agent.chat.session.begin_test_turn("Third");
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
        .chat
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
        .chat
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
        .chat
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
            .chat
            .transcript_controls
            .iter()
            .map(|(c, _)| *c)
            .collect::<Vec<_>>()
    };
    assert_eq!(controls(&app), [Control::Group(0), Control::Activity(2)]);
    let (x, y) = center(app.agent.chat.transcript_controls[0].1);
    let top = app.agent_parts().unwrap().history.y;
    click(&mut app, (x, y + top));
    paint(&mut app);
    let edit_key = app
        .agent
        .chat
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
fn codex_terminal_command_groups_preserve_boundaries_and_individual_output() {
    use winc_config::Json;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("codex-terminal-command-groups");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.frame.renderer = Some(offscreen(&app, (880.0, 760.0), SCALE));
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent
        .chat
        .session
        .begin_test_turn("Run the project checks.");
    let send = |app: &mut App, suffix: &str, params: &str| {
        let event = format!(
            r#"{{"method":"{suffix}","params":{{"threadId":"fixture","turnId":"fixture",{params}}}}}"#
        );
        app.agent_message(0, &Json::parse(&event).unwrap());
    };
    for item in [
        r#""item":{"type":"commandExecution","id":"status","command":"git status --short","status":"completed","exitCode":0,"aggregatedOutput":" M README.md\n?? pending.txt\n"}"#,
        r#""item":{"type":"commandExecution","id":"fmt","command":"cargo fmt --check; git diff --check","status":"failed","exitCode":1,"aggregatedOutput":"Formatting differs"}"#,
        r#""item":{"type":"webSearch","id":"web","query":"Rust style guide"}"#,
        r#""item":{"type":"commandExecution","id":"cargo","command":"cargo --version","status":"completed","exitCode":0}"#,
        r#""item":{"type":"commandExecution","id":"rust","command":"rustc --version","status":"completed","exitCode":0}"#,
    ] {
        send(&mut app, "item/completed", item);
    }
    send(
        &mut app,
        "item/started",
        r#""item":{"type":"commandExecution","id":"test","command":"cargo test","status":"inProgress"}"#,
    );
    send(
        &mut app,
        "item/commandExecution/outputDelta",
        r#""itemId":"test","delta":"Earlier output\nCompiling demo\n""#,
    );
    app.agent
        .chat
        .session
        .add(Role::Codex, "The checks are running.");
    send(
        &mut app,
        "item/completed",
        r#""item":{"type":"commandExecution","id":"log","command":"git log -1","status":"completed","exitCode":0}"#,
    );
    let controls = |app: &App| {
        app.agent
            .chat
            .transcript_controls
            .iter()
            .map(|(c, _)| *c)
            .collect::<Vec<_>>()
    };
    let transcript = |app: &mut App| {
        app.agent.chat.transcript_text.select_all();
        let text = app.agent.chat.transcript_text.text().unwrap();
        app.agent.chat.transcript_text.clear();
        text
    };
    shoot_if_asked(&mut app, "codex-terminal-commands-collapsed");
    assert_eq!(
        controls(&app),
        [
            Control::Group(0),
            Control::Activity(2),
            Control::Group(3),
            Control::Activity(5),
            Control::Activity(6)
        ]
    );
    let text = transcript(&mut app);
    assert!(text.contains(&winc_i18n::t!(
        "agent-command-group-incomplete",
        count = 2,
        incomplete = 1
    )));
    assert!(text.contains("Compiling demo"));
    for hidden in ["Earlier output", "git status --short", "Formatting differs"] {
        assert!(!text.contains(hidden), "{text}");
    }
    let (_, group) = app.agent.chat.transcript_controls[0];
    let history = app.agent_parts().unwrap().history;
    let offset = history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
    let icon = Rect::new(group.x + 21.0, group.y + offset + 6.0, 14.0, 18.0);
    assert!(
        pixels(&app, icon)
            .into_iter()
            .any(|px| near(px, app.palette.warning))
    );
    click(&mut app, (group.x + 28.0, center(group).1 + offset));
    paint(&mut app);
    assert_eq!(
        &controls(&app)[..4],
        &[
            Control::Group(0),
            Control::Activity(0),
            Control::Activity(1),
            Control::Activity(2)
        ]
    );
    assert!(app.agent.chat.transcript_controls[1].1.x > group.x);
    assert!(!transcript(&mut app).contains("Formatting differs"));
    app.agent_tab(false);
    app.agent_tab(false);
    assert_eq!(app.agent.focus, Control::Activity(1));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    shoot_if_asked(&mut app, "codex-terminal-commands-expanded");
    let text = transcript(&mut app);
    assert!(text.contains("cargo fmt --check; git diff --check"));
    assert!(text.contains("Formatting differs"));
    assert!(text.contains(&winc_i18n::t!("agent-exit-code", code = 1)));
    assert!(!text.contains("pending.txt"));
    app.press_agent(Control::CopyCommand(1));
    assert_eq!(
        app.clipboard.text().as_deref(),
        Some("cargo fmt --check; git diff --check")
    );

    app.agent_tab(true);
    app.agent_tab(true);
    assert_eq!(app.agent.focus, Control::Group(0));
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    send(
        &mut app,
        "item/completed",
        r#""item":{"type":"commandExecution","id":"test","status":"completed","exitCode":0}"#,
    );
    send(
        &mut app,
        "turn/completed",
        r#""turn":{"id":"fixture","status":"completed"}"#,
    );
    paint(&mut app);
    assert_eq!(
        controls(&app),
        [
            Control::Group(0),
            Control::Summary(1),
            Control::Group(3),
            Control::Activity(6)
        ]
    );
    assert!(!transcript(&mut app).contains("Compiling demo"));
}

#[test]
fn codex_file_change_shows_only_a_short_preview() {
    let dir = sample_folder("codex-file-preview");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.chat.session.begin_test_turn("Edit src/main.rs.");
    let event = winc_config::Json::parse(
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"edit","type":"fileChange","status":"completed","changes":[{"path":"src/main.rs","kind":{"type":"update"},"diff":"@@ -8 +8,5 @@\n-old()\n+first()\n+second()\n+third()\n+fourth()\n+last()\n"}]}}}"#,
    )
    .unwrap();
    app.agent_message(0, &event);
    paint(&mut app);
    assert!(!transcript_text(&mut app).contains("+first()"));
    let heading = app.agent.chat.transcript_controls[0].0;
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
        .chat
        .transcript_controls
        .iter()
        .find(|(c, _)| matches!(c, Control::FileDiff(..)))
        .unwrap();
    let history = app.agent_parts().unwrap().history;
    let at = (
        row.x + 15.0,
        history.y + row.y + 12.0 - app.agent.chat.max_scroll + app.agent.chat.from_end,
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
            .chat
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
    app.agent
        .chat
        .session
        .begin_test_turn("Edit tracked.rs twice.");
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
    let key = app.agent.chat.session.history.back().unwrap().key;
    let summary = Control::Changes(key);
    let file = Control::FilePreview(key, 0);
    let diff = Control::FileDiff(key, 0);
    let has = |app: &App, control| {
        app.agent
            .chat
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
    app.agent.chat.session.begin_test_turn("Edit two files.");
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
        .chat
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
    app.agent.chat.session.begin_test_turn("Update image.png.");
    for json in [
        r#"{"method":"turn/diff/updated","params":{"threadId":"fixture","turnId":"fixture","diff":"diff --git a/image.png b/image.png\nBinary files a/image.png and b/image.png differ\n"}}"#,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    ] {
        app.agent_message(0, &winc_config::Json::parse(json).unwrap());
    }
    paint(&mut app);
    let key = app.agent.chat.session.history.back().unwrap().key;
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
    app.agent
        .chat
        .session
        .begin_test_turn("Add template prefill.");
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
            .chat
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
        .chat
        .transcript_controls
        .iter()
        .find(|(c, _)| matches!(c, Control::Changes(_)))
        .unwrap();
    let history = app.agent_parts().unwrap().history;
    let Control::Changes(key) = control else {
        unreachable!()
    };
    let y = row.y + history.y - app.agent.chat.max_scroll + app.agent.chat.from_end + row.h / 2.0;
    assert_eq!(app.agent_control_at(history.right() - 20.0, y), None);
    assert_eq!(app.agent_control_at(row.x + 10.0, y), Some(control));
    click(&mut app, (row.x + 10.0, y));
    shoot_if_asked(&mut app, "codex-development-turn");
    app.agent.chat.transcript_text.select_all();
    for index in [0, 1] {
        let (text, _) = app
            .agent
            .chat
            .transcript_text
            .selected(crate::app::agent::TextKey::Message(key, index))
            .unwrap();
        assert!(text.origin.0 + text.hits[0].area.x >= history.x + 32.0);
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
        .chat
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
    app.agent.chat.session.begin_test_turn("Edit files.");
    for event in [
        r#"{"method":"turn/diff/updated","params":{"threadId":"fixture","turnId":"fixture","diff":"diff --git a/edit.rs b/edit.rs\n--- a/edit.rs\n+++ b/edit.rs\n@@ -2 +2,2 @@\n-old\n+new\n+extra\ndiff --git a/output.rs b/output.rs\n--- /dev/null\n+++ b/output.rs\n@@ -0,0 +1 @@\n+fn main() {}\ndiff --git a/remove.rs b/remove.rs\n--- a/remove.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-remove me\n"}}"#,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    ] {
        app.agent_message(0, &Json::parse(event).unwrap());
    }
    paint(&mut app);
    let message = app.agent.chat.session.history.back().unwrap();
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
    app.agent.chat.session.begin_test_turn("Read project files");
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
            .chat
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
        app.agent.chat.draft.text().is_empty(),
        "clipboard images must be previews, not path text in the composer"
    );
    assert_eq!(app.agent.chat.images.len(), 1);
    assert!(app.agent.chat.session.history.is_empty());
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

    app.agent.chat.session.begin_test_turn("Previous turn");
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
        &Json::parse(&format!(
            r#"{{"id":{},"result":{{"turn":{{"id":"image-turn"}}}}}}"#,
            message.get("id").unwrap().compact()
        ))
        .unwrap(),
    );
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(app.agent.chat.images.is_empty());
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
    assert!(app.agent.chat.draft.text().is_empty());
    assert_eq!(app.agent.chat.images.len(), 1);
    app.press_agent(Control::RemoveImage(0));
    assert!(app.agent.chat.images.is_empty());
    let (x, y) = center(app.agent_parts().unwrap().input);
    app.drop_file_at(&image, x, y);
    assert!(app.agent.chat.draft.text().is_empty());
    assert_eq!(app.agent.chat.images.len(), 1);
    assert_eq!(app.editor.active().unwrap().id, document);

    // 切换新对话后，旧对话尚未完成的图片保存不能写入新草稿。
    let old = app.agent.sessions.active_tab();
    new_local_chat(&mut app);
    app.agent_image_saved(0, old, Ok(image));
    assert!(app.agent.chat.draft.text().is_empty());
    assert!(app.agent.chat.images.is_empty());
}

#[test]
fn agent_rich_text_keeps_text_paste_when_the_clipboard_also_has_an_image() {
    let mut app = app_with(&sample_folder("agent-image-rich-text"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.clipboard.copied = Some("Keep the text".into());
    app.clipboard.copied_image = Some(vec![1, 2, 3]);
    app.paste();
    assert_eq!(app.agent.chat.draft.text(), "Keep the text");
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
    app.agent.chat.draft.set_text("这张图里有什么？");
    assert!(app.attach_agent_image(&path));
    shoot_if_asked(&mut app, "agent-image-preview");
    assert_eq!(app.agent.chat.draft.text(), "这张图里有什么？");
    assert!(matches!(app.agent.chat.images[0].preview, Some(Ok(_))));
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
    assert_eq!(
        app.agent_control_at(center(tile).0, center(tile).1),
        Some(Control::Image(0))
    );
    assert_eq!(
        app.agent_control_at(remove.x + 1.0, remove.y + 1.0),
        Some(Control::Image(0))
    );
    assert_eq!(
        app.agent_control_at(tile.x + 20.0, tile.y + 16.0),
        Some(Control::Image(0))
    );
    assert_eq!(
        app.agent_control_at(center(remove).0, center(remove).1),
        Some(Control::RemoveImage(0))
    );
    let message = app.agent_draft_message();
    app.agent.chat.session.begin_test_turn(&message);
    shoot_if_asked(&mut app, "agent-bubble-image-preview");
    let mut bubble = app.agent.chat.bubbles.last().unwrap().1;
    let history = app.agent_parts().unwrap().history;
    bubble.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
    assert!(
        pixels(&app, bubble)
            .iter()
            .any(|&pixel| near(pixel, Color::hex(0x4473d2))),
        "sent user bubble must render the attached image"
    );
    let mut image_hit = app
        .agent
        .chat
        .transcript_controls
        .iter()
        .find(|(control, _)| matches!(control, Control::HistoryImage(_)))
        .unwrap()
        .1;
    image_hit.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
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
    assert!(app.agent.chat.images.is_empty());
    assert_eq!(app.agent.chat.draft.text(), "这张图里有什么？");
    app.restore_agent_draft(&message);
    assert_eq!(app.agent.chat.draft.text(), "这张图里有什么？");
    assert_eq!(app.agent.chat.images.len(), 1);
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
    app.agent
        .chat
        .session
        .begin_test_turn("Earlier conversation");
    app.agent_message(0, &winc_config::Json::parse(r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#).unwrap());
    new_local_chat(&mut app);
    assert!(app.agent.chat.images.is_empty());
}

#[test]
fn codex_build_stays_visible_after_the_turn_finishes() {
    let dir = sample_folder("codex-visible-build");
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.chat.session.begin_test_turn("Build the project");
    let send =
        |app: &mut App, event| app.agent_message(0, &winc_config::Json::parse(event).unwrap());
    send(
        &mut app,
        r#"{"method":"item/started","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"build","type":"commandExecution","command":"cargo build","status":"inProgress"}}}"#,
    );
    send(
        &mut app,
        r#"{"method":"item/commandExecution/outputDelta","params":{"threadId":"fixture","turnId":"fixture","itemId":"build","delta":"Compiling demo\n"}}"#,
    );
    paint(&mut app);
    assert!(transcript_text(&mut app).contains("Compiling demo"));
    send(
        &mut app,
        r#"{"method":"item/completed","params":{"threadId":"fixture","turnId":"fixture","item":{"id":"build","type":"commandExecution","status":"completed","exitCode":0}}}"#,
    );
    send(
        &mut app,
        r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#,
    );
    paint(&mut app);
    assert!(
        app.agent
            .chat
            .transcript_controls
            .iter()
            .any(|(control, _)| *control == Control::Activity(0))
    );
}

const IDE_TERMINAL_BUILD: &str = r#"{
    "id": "ide-build",
    "method": "item/tool/call",
    "params": {
        "threadId": "fixture", "turnId": "fixture", "callId": "build",
        "tool": "run_in_ide_terminal",
        "arguments": { "argv": ["cargo", "build", "--offline"] }
    }
}"#;

#[test]
fn codex_ide_terminal_refuses_restricted_and_stale_turns() {
    use crate::app::agent::Permission;
    use winc_config::Json;

    let mut app = app_with(&sample_folder("agent-terminal-policy"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    app.agent
        .chat
        .session
        .begin_test_turn("Build this workspace");
    for permission in [
        Permission::Workspace,
        Permission::ReadOnly,
        Permission::UnattendedWorkspace,
    ] {
        app.agent.chat.session.preferences.permission = permission;
        app.agent_message(0, &Json::parse(IDE_TERMINAL_BUILD).unwrap());
        let response = rpc.try_recv().unwrap();
        assert_eq!(
            response
                .get("result")
                .unwrap()
                .get("success")
                .and_then(Json::as_bool),
            Some(false)
        );
    }
    app.agent.chat.session.preferences.permission = Permission::FullAccess;
    let stale = IDE_TERMINAL_BUILD.replace(r#""turnId": "fixture""#, r#""turnId": "old""#);
    app.agent_message(0, &Json::parse(&stale).unwrap());
    let response = rpc.try_recv().unwrap();
    assert_eq!(
        response
            .get("result")
            .unwrap()
            .get("success")
            .and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(app.terminal.tab_count(), 0);
    assert!(
        app.agent
            .chat
            .session
            .history
            .iter()
            .all(|message| message.activity.is_none())
    );
}

#[test]
#[ignore = "requires cargo on PATH and a built winc-pty beside the development executable"]
fn codex_ide_terminal_builds_through_the_real_helper_and_returns_output() {
    use crate::app::agent::Permission;
    use winc_config::Json;

    let dir = sample_folder("agent-terminal-build");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"agent-terminal-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let mut app = app_with(&dir, false);
    app.config.agent_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let rpc = app.agent.capture_rpc();
    app.agent.chat.session.preferences.permission = Permission::FullAccess;
    app.agent
        .chat
        .session
        .begin_test_turn("Build this workspace");
    let exe = std::env::current_exe().unwrap();
    let helper = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("winc-pty{}", std::env::consts::EXE_SUFFIX));
    app.attach_test_terminal_helper(&helper);
    app.agent_message(0, &Json::parse(IDE_TERMINAL_BUILD).unwrap());
    assert!(app.agent_parts().unwrap().terminal_status.h > 0.0);
    assert!(app.agent.chat.session.history.iter().any(|message| {
        message.activity.as_ref().is_some_and(|activity| {
            activity.details == "cargo build --offline" && activity.state == ActivityState::Running
        })
    }));
    let wait = |app: &mut App| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            app.poll_terminal();
            app.sync_terminal();
            paint(app);
            if let Ok(response) = rpc.try_recv() {
                break response;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "IDE terminal did not report completion"
            );
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    let result = wait(&mut app);
    assert_eq!(app.agent_parts().unwrap().terminal_status, Rect::default());
    assert_eq!(
        result
            .get("result")
            .unwrap()
            .get("success")
            .and_then(Json::as_bool),
        Some(true),
        "{}",
        result.compact()
    );
    let binary = dir.join("target/debug").join(format!(
        "agent-terminal-fixture{}",
        std::env::consts::EXE_SUFFIX
    ));
    assert!(binary.is_file());
    let activity = app
        .agent
        .chat
        .session
        .history
        .iter()
        .find_map(|m| m.activity.as_ref())
        .unwrap();
    assert_eq!(activity.exit, Some(0));
    assert_eq!(activity.state, ActivityState::Completed);
    assert!(
        activity.output.contains("agent-terminal-fixture"),
        "{:?}",
        activity.output
    );
    assert!(
        app.terminal
            .tabs
            .iter()
            .any(|tab| tab.name == "cargo build --offline")
    );

    std::fs::write(
        dir.join("src/main.rs"),
        "compile_error!(\"IDE failure fixture\");\nfn main() {}\n",
    )
    .unwrap();
    let failed_call = IDE_TERMINAL_BUILD
        .replace("\"ide-build\"", "\"ide-build-failed\"")
        .replace(r#""callId": "build""#, r#""callId": "failed-build""#);
    app.agent_message(0, &Json::parse(&failed_call).unwrap());
    assert!(app.agent_parts().unwrap().terminal_status.h > 0.0);
    let result = wait(&mut app);
    assert_eq!(app.agent_parts().unwrap().terminal_status, Rect::default());
    assert_eq!(
        result
            .get("result")
            .unwrap()
            .get("success")
            .and_then(Json::as_bool),
        Some(false)
    );
    let failed = app
        .agent
        .chat
        .session
        .history
        .iter()
        .rev()
        .find_map(|m| m.activity.as_ref())
        .unwrap();
    assert_eq!(failed.exit, Some(101));
    assert_eq!(failed.state, ActivityState::Failed);
    assert!(
        failed.output.contains("IDE failure fixture"),
        "{:?}",
        failed.output
    );
}

#[test]
fn codex_stream_keeps_reading_position_and_follows_at_bottom() {
    let dir = sample_folder("codex-stream-anchor");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.chat.session.begin_test_turn("Explain");
    let stream = |app: &mut App| {
        let delta = "paragraph about code and layout.\\n\\n".repeat(50);
        let msg = format!(
            r#"{{"method":"item/agentMessage/delta","params":{{"threadId":"fixture","turnId":"fixture","itemId":"answer","delta":"{delta}"}}}}"#
        );
        app.agent_message(0, &winc_config::Json::parse(&msg).unwrap());
        paint(app);
    };
    stream(&mut app);
    assert!(app.agent.chat.max_scroll > 300.0);
    let (x, y) = center(app.agent_parts().unwrap().history);
    assert!(app.scroll_agent(x, y, -240.0));
    paint(&mut app);
    let top = app.agent.chat.max_scroll - app.agent.chat.from_end;
    assert!(app.agent.chat.from_end > 0.0);
    stream(&mut app);
    assert_eq!(app.agent.chat.max_scroll - app.agent.chat.from_end, top);
    app.scroll_agent(x, y, 100000.0);
    stream(&mut app);
    assert_eq!(app.agent.chat.from_end, 0.0);
}

#[test]
fn codex_reply_previews_local_images_below_markdown_and_opens_full_size() {
    let dir = sample_folder("codex-reply-image");
    let image = dir.join("result blue.png");
    std::fs::write(
        &image,
        winc_editor::paste::encode_png(48, 32, &[68, 115, 210, 255].repeat(48 * 32)).unwrap(),
    )
    .unwrap();
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    let answer = "## Result\n\n**Preview**\n\n![blue](result%20blue.png)\n\n`![sample](code.png)`\n\n![url](https://example.invalid/remote.png)";
    app.agent.chat.session.add(Role::Codex, answer);
    shoot_if_asked(&mut app, "codex-reply-image");
    assert_eq!(app.agent.chat.history_images.len(), 1);
    assert_eq!(app.agent.chat.history_images[0].path, image);
    assert_eq!(app.agent.chat.session.history.back().unwrap().text, answer);
    let text = transcript_text(&mut app);
    assert!(text.contains("Preview") && text.contains("code.png") && !text.contains("result%20"));
    let mut tile = app
        .agent
        .chat
        .transcript_controls
        .iter()
        .find(|(c, _)| *c == Control::HistoryImage(0))
        .unwrap()
        .1;
    assert!(tile.y > app.agent.chat.bubbles[0].1.y + 45.0);
    tile.y += app.agent_parts().unwrap().history.y - app.agent.chat.max_scroll;
    assert!(
        pixels(&app, tile)
            .iter()
            .any(|&pixel| near(pixel, Color::hex(0x4473d2)))
    );
    click_transcript(&mut app, Control::HistoryImage(0));
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(image.as_path())
    );
}

#[test]
fn codex_image_events_drive_status_and_saved_previews() {
    let dir = sample_folder("codex-view-image");
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent.chat.session.begin_test_turn("Review this");
    let event = |app: &mut App, method: &str, item: &str| {
        let msg = format!(
            r#"{{"method":"item/{method}","params":{{"threadId":"fixture","turnId":"fixture","item":{item}}}}}"#
        );
        app.agent_message(0, &winc_config::Json::parse(&msg).unwrap());
        paint(app);
    };
    let view = r#"{"id":"see","type":"imageView","path":"sample/input.png"}"#;
    event(&mut app, "started", view);
    assert_eq!(
        app.agent.chat.session.progress(),
        Some(Progress::ViewingImage)
    );
    assert!(app.agent.indicator_due.is_some());
    assert!(transcript_text(&mut app).contains("input.png"));
    shoot_if_asked(&mut app, "codex-viewing-image");
    app.config.ui_animations = Some(false);
    paint(&mut app);
    assert!(app.agent.indicator_due.is_none());
    event(&mut app, "completed", view);
    assert_eq!(app.agent.chat.session.progress(), Some(Progress::Working));
    let image = dir.join("generated #1.png");
    std::fs::write(
        &image,
        winc_editor::paste::encode_png(1, 1, &[0, 222, 100, 255]).unwrap(),
    )
    .unwrap();
    let path = winc_config::Json::String(image.to_string_lossy().into_owned()).compact();
    event(
        &mut app,
        "started",
        r#"{"id":"gen","type":"imageGeneration","status":"inProgress"}"#,
    );
    assert_eq!(
        app.agent.chat.session.progress(),
        Some(Progress::GeneratingImage)
    );
    let done = format!(
        r#"{{"id":"gen","type":"imageGeneration","status":"completed","savedPath":{path}}}"#
    );
    event(&mut app, "completed", &done);
    event(&mut app, "completed", &done);
    assert_eq!(app.agent.chat.history_images.len(), 1);
    assert_eq!(app.agent.chat.history_images[0].path, image);
    assert_eq!(
        app.agent
            .chat
            .transcript_controls
            .iter()
            .filter(|(c, _)| *c == Control::HistoryImage(0))
            .count(),
        1
    );
    click_transcript(&mut app, Control::HistoryImage(0));
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(image.as_path())
    );
}
