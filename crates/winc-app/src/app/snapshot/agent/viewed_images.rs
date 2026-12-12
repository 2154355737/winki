//! Viewed-image activities keep literal paths and use the native image preview.

use super::*;
use winc_config::Json;
use winit::keyboard::{Key, NamedKey};

fn chat(dir: &Path) -> App {
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    app.run_action(Action::ToggleAgent);
    app.agent.chat.session.begin_test_turn("Review the image");
    app
}

fn event(app: &mut App, method: &str, id: &str, path: Option<&str>) -> Control {
    let path = path.map_or(String::new(), |path| {
        format!(",\"path\":{}", Json::String(path.to_owned()).compact())
    });
    let message = format!(
        r#"{{"method":"item/{method}","params":{{"threadId":"fixture","turnId":"fixture","item":{{"id":"{id}","type":"imageView"{path}}}}}}}"#
    );
    app.agent_message(0, &Json::parse(&message).unwrap());
    paint(app);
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
    Control::ActivityImage(activity.key)
}

fn write_image(path: &Path) {
    std::fs::write(
        path,
        winc_editor::paste::encode_png(48, 32, &[68, 115, 210, 255].repeat(48 * 32)).unwrap(),
    )
    .unwrap();
}

#[test]
fn viewed_image_keeps_full_path_when_completion_omits_it_and_opens_on_click() {
    let dir = sample_folder("viewed-image-click");
    let image = dir.join("preview #1 100% 图片.png");
    write_image(&image);
    let mut app = chat(&dir);
    let control = event(&mut app, "started", "view", image.to_str());
    assert!(app.agent_control_enabled(control));
    assert_eq!(control, event(&mut app, "completed", "view", None));
    assert_eq!(
        app.agent_activity_image(match control {
            Control::ActivityImage(key) => key,
            _ => unreachable!(),
        }),
        Some(image.clone())
    );
    assert!(transcript_text(&mut app).contains("preview #1 100% 图片.png"));
    shoot_if_asked(&mut app, "viewed-image-clickable");
    click_transcript(&mut app, control);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(image.as_path())
    );
    assert!(app.editor.active().unwrap().picture.is_some());
    assert_eq!(app.focus, Focus::Editor);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        app.advance_images();
        app.poll_images();
        paint(&mut app);
        if pixels(&app, app.editor_card())
            .iter()
            .any(|&pixel| near(pixel, Color::hex(0x4473d2)))
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "image preview must render"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.editor.active().unwrap().picture().is_some());
    shoot_if_asked(&mut app, "viewed-image-opened");
}

#[test]
fn viewed_image_uses_chat_worktree_and_supports_selection_tab_and_keyboard() {
    let dir = sample_folder("viewed-image-worktree");
    let worktree = dir.join("worktree");
    std::fs::create_dir(&worktree).unwrap();
    let relative = "preview #2 100%.png";
    write_image(&dir.join(relative));
    let image = worktree.join(relative);
    write_image(&image);
    let mut app = chat(&dir);
    let _rpc = app.agent.capture_rpc();
    app.agent.set_pending_worktree_for_test("Review the image");
    let tab = app.agent.sessions.active_tab();
    app.agent_worktree_ready(0, tab, Ok(worktree.clone()));
    assert_eq!(app.agent_chat_root(), Some(worktree.as_path()));
    let control = event(&mut app, "completed", "view", Some(relative));
    let (_, mut rect) = *app
        .agent
        .chat
        .transcript_controls
        .iter()
        .find(|(c, _)| *c == control)
        .unwrap();
    rect.y += app.agent_parts().unwrap().history.y - app.agent.chat.max_scroll;
    let start = (rect.x + 28.0, rect.y + rect.h / 2.0);
    app.on_mouse_move(start.0, start.1);
    assert_eq!(app.pointer.hover, Hover::Agent(control));
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(start.0 + 120.0, start.1);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(dir.join("a.txt").as_path())
    );
    assert!(!app.agent.chat.transcript_text.text().unwrap().is_empty());
    app.agent.chat.transcript_text.clear();
    app.focus = Focus::AgentPanel;
    app.agent.focus = Control::Close;
    for _ in 0..16 {
        app.agent_tab(false);
        if app.agent.focus == control {
            break;
        }
    }
    assert_eq!(app.agent.focus, control);
    assert!(app.agent_focus_visible(control));
    paint(&mut app);
    shoot_if_asked(&mut app, "viewed-image-keyboard-focus");
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(image.as_path())
    );
    app.focus = Focus::AgentPanel;
    app.agent.focus = control;
    assert!(app.agent_key(&Key::Named(NamedKey::Space)));
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(image.as_path())
    );
}

#[test]
fn viewed_image_invalid_paths_are_not_links_and_missing_files_do_not_open_tabs() {
    let dir = sample_folder("viewed-image-unavailable");
    let mut app = chat(&dir);
    for (index, path) in [
        None,
        Some(""),
        Some(" \t"),
        Some("bad\0.png"),
        Some("https://example.invalid/image.png"),
    ]
    .into_iter()
    .enumerate()
    {
        let control = event(&mut app, "completed", &format!("invalid-{index}"), path);
        assert!(!app.agent_control_enabled(control));
        assert!(
            !app.agent
                .chat
                .transcript_controls
                .iter()
                .any(|(c, _)| *c == control)
        );
    }
    let control = event(&mut app, "completed", "missing", Some("missing.png"));
    let document = app.editor.active().unwrap().id;
    click_transcript(&mut app, control);
    assert_eq!(app.editor.active().unwrap().id, document);
    assert_eq!(
        app.status_text().as_deref(),
        Some(winc_i18n::t!("preview-markdown-link-file-not-found"))
    );
}
