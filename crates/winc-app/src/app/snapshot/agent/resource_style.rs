use super::*;
use crate::app::MenuCommand;
use winc_config::Json;

const FIRST: &str = "diagnosing-bugs";
const SECOND: &str = "setup-matt-pocock-skills";
const PROMPT: &str = "$diagnosing-bugs $setup-matt-pocock-skills\n\n请使用可用的子代理工具分配上述任务，明确每个子代理的职责，并汇总结果。";

fn client(name: &str, dark: bool) -> App {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("a.txt"), dark);
    app.config.agent_enabled = Some(true);
    app.config.ui_animations = Some(false);
    app.run_action(Action::ToggleAgent);
    for name in [FIRST, SECOND] {
        let path = dir
            .join("profile/.agents/skills")
            .join(name)
            .join("SKILL.md");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            format!("---\nname: {name}\ndescription: Test fixture\n---\n"),
        )
        .unwrap();
    }
    let home = dir.join("codex");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("config.toml"),
        "[mcp_servers.brush]\ncommand = 'not-run'\n",
    )
    .unwrap();
    app.refresh_agent_settings(Some(home), Some(dir.join("profile")));
    app.agent.chat.draft.set_text(PROMPT);
    app.agent.chat.draft.set_caret(PROMPT.len(), false);
    app.focus = Focus::Agent;
    app.agent.focus = Control::Input;
    paint(&mut app);
    app
}

#[test]
fn resource_style_changes_only_token_ink_not_editing_geometry_in_both_themes() {
    for dark in [true, false] {
        let name = if dark {
            "resource-style-dark"
        } else {
            "resource-style-light"
        };
        let mut app = client(name, dark);
        let expected = vec![
            0..FIRST.len() + 1,
            FIRST.len() + 2..FIRST.len() + SECOND.len() + 3,
        ];
        assert_eq!(app.agent_draft_tokens(), expected);
        let area = app.agent_parts().unwrap().input;
        let styled = pixels(&app, area);
        let geometry = app.agent.chat.draft.view.clone();
        let end = expected[1].end;
        let (row, x0) = geometry.row_and_x(end - 3).unwrap();
        let (_, x1) = geometry.row_and_x(end).unwrap();
        let tail = Rect::new(
            geometry.origin + x0,
            geometry.top + row as f32 * geometry.line_height,
            x1 - x0,
            geometry.line_height,
        );
        assert!(
            pixels(&app, tail)
                .iter()
                .any(|&pixel| near(pixel, app.palette.accent)),
            "the second token must render at its own caret positions"
        );
        let ime = app.ime.cursor;
        shoot_if_asked(&mut app, name);
        let names = std::mem::take(&mut app.settings.listed.agent_skill_names);
        app.settings.listed.agent_mcp.clear();
        paint(&mut app);
        assert!(
            styled != pixels(&app, area),
            "known tokens must have distinct ink"
        );
        let plain = &app.agent.chat.draft.view;
        assert_eq!(plain.stops, geometry.stops);
        assert_eq!(plain.rows, geometry.rows);
        assert_eq!(plain.ends, geometry.ends);
        assert_eq!(app.ime.cursor, ime);
        assert_eq!(app.agent.chat.draft.text(), PROMPT);
        shoot_if_asked(&mut app, &format!("{name}-before"));
        app.settings.listed.agent_skill_names = names;
        app.agent.chat.draft.select_all();
        paint(&mut app);
        assert!(app.run_action(Action::Copy));
        assert_eq!(app.clipboard.text().as_deref(), Some(PROMPT));
        shoot_if_asked(&mut app, &format!("{name}-selected"));
        app.edit_field(|field| field.insert("replacement"));
        assert!(app.run_action(Action::Undo));
        assert_eq!(app.agent.chat.draft.text(), PROMPT);
    }
}

#[test]
fn resource_style_follows_wrapping_ime_and_whole_name_boundaries() {
    let mut app = client("resource-style-wrapping", true);
    app.drag_agent_width(Some(244.0));
    let text = format!("${FIRST}-extra prefix${FIRST} $unknown ${FIRST}, $brush\n{PROMPT}");
    app.agent.chat.draft.set_text(&text);
    paint(&mut app);
    let tokens = app.agent_draft_tokens();
    assert_eq!(tokens.len(), 4);
    assert_eq!(&text[tokens[0].clone()], format!("${FIRST}"));
    assert_eq!(&text[tokens[1].clone()], "$brush");
    assert!(app.agent.chat.input_lines > 4);
    for caret in [0, tokens[0].start + 3, tokens[0].end, tokens[2].start] {
        app.agent.chat.draft.set_caret(caret, false);
        app.ime.field_preedit = "测试".into();
        paint(&mut app);
        let geometry = app.agent.chat.draft.view.clone();
        let names = std::mem::take(&mut app.settings.listed.agent_skill_names);
        let mcp = std::mem::take(&mut app.settings.listed.agent_mcp);
        paint(&mut app);
        assert_eq!(app.agent.chat.draft.view.stops, geometry.stops);
        assert_eq!(app.agent.chat.draft.view.rows, geometry.rows);
        app.settings.listed.agent_skill_names = names;
        app.settings.listed.agent_mcp = mcp;
        assert_eq!(app.agent.chat.draft.text(), text);
    }
    app.ime.field_preedit.clear();
    app.agent.chat.draft.set_caret(text.len(), false);
    paint(&mut app);
    shoot_if_asked(&mut app, "resource-style-narrow");
    let view = &app.agent.chat.draft.view;
    let pos = tokens[3].start + 3;
    let (row, x) = view.row_and_x(pos).unwrap();
    let at = (
        view.origin + x,
        view.top + (row as f32 + 0.5) * view.line_height,
    );
    assert_eq!(view.position_at_point(at.0, at.1), pos);
}

#[test]
fn resource_style_keeps_queue_text_and_structured_skill_and_mcp_inputs() {
    let mut app = client("resource-style-send", true);
    let rpc = app.agent.capture_rpc();
    app.agent.chat.draft.set_text("");
    let skills: Vec<_> = app
        .settings
        .listed
        .agent_skill_names
        .keys()
        .copied()
        .collect();
    for skill in skills {
        app.press_agent(Control::Quick);
        app.run_menu_command(MenuCommand::AgentUseSkill(skill));
    }
    app.press_agent(Control::Quick);
    app.run_menu_command(MenuCommand::AgentUseMcp("brush"));
    app.edit_field(|field| field.insert("\n请汇总结果。"));
    paint(&mut app);
    assert_eq!(app.agent_draft_tokens().len(), 3);
    let text = app.agent.chat.draft.text().trim().to_owned();
    app.agent.chat.session.begin_test_turn("first");
    app.press_agent(Control::Input);
    assert_eq!(app.agent.chat.session.queue[0].text, text);
    app.press_agent(Control::Queued(app.agent.chat.session.queue[0].key));
    let request = rpc.try_recv().unwrap();
    let input = request
        .get("params")
        .unwrap()
        .get("input")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(
        input
            .iter()
            .filter(|item| item.get("type").and_then(Json::as_str) == Some("skill"))
            .count(),
        2
    );
    assert_eq!(
        input
            .iter()
            .filter(|item| item.get("type").and_then(Json::as_str) == Some("mention"))
            .count(),
        1
    );
    assert!(
        input[0]
            .get("text")
            .and_then(Json::as_str)
            .unwrap()
            .starts_with(&text)
    );
}
