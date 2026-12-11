//! 与聊天正文里的链接交互：打开源文件、定位目录、键盘操作和拖选。

use super::*;
use winc_i18n::t;
use winit::keyboard::{Key, NamedKey};

fn chat(dir: &Path, answer: &str) -> App {
    let mut app = app_with(&dir.join("a.txt"), true);
    app.config.agent_enabled = Some(true);
    assert!(app.run_action(Action::ToggleAgent));
    app.agent.chat.session.add(Role::Codex, answer);
    paint(&mut app);
    app
}

fn link_spots(app: &App, body: &str, destination: &str) -> Vec<(f32, f32)> {
    let bubble = app.agent.chat.bubbles[0].1;
    let history = app.agent_parts().unwrap().history;
    let offset = history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
    app.agent
        .chat
        .markdown
        .items(body)
        .iter()
        .filter_map(|item| match item {
            winc_typeset::Item::Link { rect, url, .. } if &**url == destination => {
                Some(center(Rect::new(
                    bubble.x + rect.x,
                    bubble.y + rect.y + offset,
                    rect.w,
                    rect.h,
                )))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn codex_click_opens_source_at_the_requested_line_and_column() {
    let dir = sample_folder("codex-source-link");
    let destination = "src/main.rs#L2C5";
    let answer = "[打开源文件](src/main.rs#L2C5)";
    let mut app = chat(&dir, answer);
    let point = link_spots(&app, answer, destination)[0];

    app.on_mouse_move(point.0, point.1);
    assert!(matches!(app.pointer.hover, Hover::Agent(Control::Link(..))));
    click(&mut app, point);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(dir.join("src/main.rs").as_path()));
    assert_eq!(doc.selection.head, "fn main() {\n    ".len());
    assert_eq!(app.focus, Focus::Editor);
}

#[test]
fn codex_file_uri_reveals_and_expands_directory_without_replacing_the_project() {
    let dir = sample_folder("codex-directory-link");
    let path = dir.join("src/nested folder");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("main.rs"), "fn main() {}\n").unwrap();
    let url_path = path
        .to_string_lossy()
        .replace('\\', "/")
        .replace(' ', "%20");
    let url_path = if cfg!(windows) {
        format!("/{url_path}")
    } else {
        url_path
    };
    let destination = format!("file://{url_path}");
    let answer = format!("[打开源文件目录]({destination})");
    let mut app = chat(&dir, &answer);
    let document = app.editor.active().unwrap().id;
    let point = link_spots(&app, &answer, &destination)[0];

    click(&mut app, point);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(app.focus, Focus::Tree);
    assert_eq!(app.editor.root(), Some(dir.as_path()));
    assert_eq!(app.editor.active().unwrap().id, document);
    assert_eq!(ws.rows()[ws.selected.unwrap()].path, path);
    assert!(ws.row_of(&path.join("main.rs")).is_some());
}

#[test]
fn codex_wrapped_links_can_be_drag_selected_and_have_one_tab_stop_each() {
    let dir = sample_folder("codex-wrapped-link");
    let destination = "src/main.rs:2:5";
    let label = "一个跨越好几行的很长的源文件链接".repeat(4);
    let answer = format!("[{label}]({destination})\n\n[**再打开一次**]({destination})");
    let mut app = chat(&dir, &answer);
    let spots = link_spots(&app, &answer, destination);
    assert!(spots.len() >= 3);
    let first = spots[0];
    let next_line = spots[1];
    assert_ne!(first.1, next_line.1, "first link wraps across lines");

    app.on_mouse_move(first.0, first.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(next_line.0, next_line.1);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.focus, Focus::AgentPanel);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(dir.join("a.txt").as_path())
    );
    assert!(app.run_action(Action::Copy));
    let copied = app.clipboard.text().unwrap();
    assert!(!copied.is_empty() && !copied.contains(destination));

    app.agent.focus = Control::Close;
    let tab = &Key::Named(NamedKey::Tab);
    let (x, y) = first;
    let first_link = app.agent_control_at(x, y).unwrap();
    for _ in 0..16 {
        assert!(app.agent_key(tab));
        if app.agent.focus == first_link {
            break;
        }
    }
    assert_eq!(app.agent.focus, first_link);
    assert!(app.agent_focus_visible(first_link));
    assert!(app.agent_key(tab));
    let (x, y) = *spots.last().unwrap();
    let last_link = app.agent_control_at(x, y).unwrap();
    assert_ne!(last_link, first_link);
    assert_eq!(app.agent.focus, last_link);
    assert!(app.agent_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(dir.join("src/main.rs").as_path())
    );
    assert_eq!(
        app.editor.active().unwrap().selection.head,
        "fn main() {\n    ".len()
    );
}

#[test]
fn codex_unavailable_links_report_a_problem_without_opening_a_tab() {
    let dir = sample_folder("codex-invalid-links");
    let answer = "[缺少文件](src/missing.rs) [未知协议](custom-scheme:example)";
    let mut app = chat(&dir, answer);
    let document = app.editor.active().unwrap().id;
    let missing = link_spots(&app, answer, "src/missing.rs")[0];
    let invalid = link_spots(&app, answer, "custom-scheme:example")[0];

    click(&mut app, missing);
    assert_eq!(app.editor.active().unwrap().id, document);
    assert_eq!(
        app.status_text().as_deref(),
        Some(t!("preview-markdown-link-file-not-found"))
    );
    click(&mut app, invalid);
    assert_eq!(app.editor.active().unwrap().id, document);
    assert!(
        app.notices
            .history()
            .iter()
            .any(|notice| notice.kind == crate::app::NoticeKind::Error)
    );
}
