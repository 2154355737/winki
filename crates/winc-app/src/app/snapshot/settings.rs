//! 设置浮层的测试：模态行为、键盘遍历、快捷键打开、分类列表的滚动、窗口位置的记录，以及开始页的
//! 首次设置。

// 格式化设置页的测试用 sh 脚本冒充格式化工具。
mod appearance;
mod shortcuts;
mod terminal;
mod transfer;

use super::*;

#[test]
fn agent_settings_manage_mcp_in_place() {
    use crate::layout::{AgentSetting as A, McpField as F};
    use winit::keyboard::{Key, NamedKey};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[features]\nexample = true # keep\n").unwrap();
    let mut app = blank_app(false);
    app.open_settings();
    app.settings.motion = None;
    app.refresh_agent_settings(Some(dir.path().to_owned()), None);
    app.settings_show_page(SettingsPage::Agent);

    let select = |app: &mut App, item| {
        app.settings.selected = Setting::Agent(item);
        app.settings_scroll_into_view();
    };
    let action = |app: &mut App, item| {
        select(app, item);
        click_part(app, SettingsPart::Action(Setting::Agent(item)));
    };
    let field = |app: &mut App, field, text| {
        select(app, A::McpField(field));
        click_part(app, SettingsPart::Field(Setting::Agent(A::McpField(field))));
        app.settings.editing.as_mut().unwrap().1.set_text(text);
        app.settings_commit_field();
    };

    // The Add action opens an in-place draft. A field edit does not write until Save.
    action(&mut app, A::AddMcp);
    field(&mut app, F::Name, "fixture-stdio");
    field(&mut app, F::Program, "not-run");
    field(&mut app, F::Args, r#"-y "argument with spaces" """#);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[features]\nexample = true # keep\n"
    );
    action(&mut app, A::SaveMcp);
    let row = A::McpEnabled("fixture-stdio");
    assert!(app.switch_on(Setting::Agent(row)));
    let first = std::fs::read_to_string(&path).unwrap();
    assert!(first.contains("args = [\"-y\", \"argument with spaces\", \"\"]"));
    assert!(first.contains("example = true # keep"));

    // Edit and Switch are distinct hit areas on the same row.
    select(&mut app, row);
    let edit = app
        .settings_layout()
        .row(Setting::Agent(row))
        .unwrap()
        .mcp_edit()
        .unwrap();
    click(&mut app, (edit.x + edit.w / 2.0, edit.y + edit.h / 2.0));
    assert_eq!(
        app.agent_setting_text(A::McpField(F::Program)),
        Some("not-run")
    );
    field(&mut app, F::Cwd, "some directory");
    field(&mut app, F::EnvNames, "MCP_TOKEN LOCAL_NAME");
    std::fs::write(
        &path,
        format!("{first}enabled = false\nstartup_timeout_sec = 20 # keep\nenv_vars = [{{ name = \"REMOTE_NAME\", source = \"remote\" }}]\n"),
    )
    .unwrap();
    action(&mut app, A::SaveMcp);
    let second = std::fs::read_to_string(&path).unwrap();
    assert!(second.contains("cwd = \"some directory\""));
    assert!(second.contains("startup_timeout_sec = 20 # keep"));
    let config = second.parse::<toml_edit::DocumentMut>().unwrap();
    let env = config["mcp_servers"]["fixture-stdio"]["env_vars"]
        .as_array()
        .unwrap();
    assert_eq!(
        env.get(0)
            .unwrap()
            .as_inline_table()
            .unwrap()
            .get("name")
            .unwrap()
            .as_str(),
        Some("REMOTE_NAME")
    );
    assert_eq!(env.get(1).unwrap().as_str(), Some("MCP_TOKEN"));
    assert_eq!(env.get(2).unwrap().as_str(), Some("LOCAL_NAME"));
    assert!(!app.switch_on(Setting::Agent(row)));

    action(&mut app, A::AddMcp);
    field(&mut app, F::Name, "fixture-http");
    select(&mut app, A::McpHttp);
    click_part(&mut app, SettingsPart::Switch(Setting::Agent(A::McpHttp)));
    field(&mut app, F::Url, "not-a-url");
    action(&mut app, A::SaveMcp);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), second);
    field(&mut app, F::Url, "https://example.invalid/mcp");
    field(&mut app, F::TokenEnv, "MCP_TOKEN");
    action(&mut app, A::SaveMcp);
    let http = A::McpEnabled("fixture-http");
    let third = std::fs::read_to_string(&path).unwrap();
    assert!(third.contains("[mcp_servers.fixture-http]\nurl = \"https://example.invalid/mcp\""));
    assert!(third.contains("bearer_token_env_var = \"MCP_TOKEN\""));

    select(&mut app, http);
    app.settings_activate();
    action(&mut app, A::RemoveMcp);
    assert!(app.overlays.alert.is_some());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), third);
    action(&mut app, A::RemoveMcp);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), second);
    assert!(app.settings.open);
    assert!(!app.agent_server_running());
}

#[test]
fn agent_settings_discover_and_configure_skills_without_editing_the_file() {
    use crate::layout::{AgentSetting as A, AgentSkill, kept};

    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap();
    let user = root.join("user");
    let project = root.join("project");
    let config = root.join("config.toml");
    let user_skill = user.join(".agents/skills/nested/user-notes/SKILL.md");
    let project_skill = project.join(".agents/skills/local-review/SKILL.md");
    for (file, name) in [(&user_skill, "notes"), (&project_skill, "review")] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            file,
            format!("---\nname: {name}\ndescription: fixture\n---\n"),
        )
        .unwrap();
    }
    std::fs::write(
        &config,
        "[[skills.config]]\nname = \"review\"\nenabled = false\n",
    )
    .unwrap();
    let path_row = |path: &Path| {
        let path = winc_config::files::canonicalize(path).unwrap();
        Setting::Agent(A::SkillEnabled(AgentSkill::Path(kept(
            path.to_str().unwrap(),
        ))))
    };
    let review = path_row(&project_skill);
    let notes = path_row(&user_skill);
    let mut app = app_with(&project, false);
    app.open_settings();
    app.settings.motion = None;
    app.refresh_agent_settings(Some(root.clone()), Some(user));
    app.settings_show_page(SettingsPage::Agent);

    let layout = app.settings_layout();
    assert!(layout.row(notes).is_some());
    assert!(layout.row(review).is_some());
    assert!(app.switch_on(notes));
    assert!(!app.switch_on(review));
    assert!(!app.settings.changed.contains(&review));
    app.settings_toggle(review);
    assert!(app.switch_on(review));
    assert!(app.settings.changed.contains(&review));
    let saved = std::fs::read_to_string(&config).unwrap();
    assert!(saved.contains("name = \"review\"\nenabled = false"));
    assert!(saved.contains("path = "));
    app.settings_reset(review);
    assert!(!app.switch_on(review));
    assert!(!app.settings.changed.contains(&review));
    assert!(
        !std::fs::read_to_string(&config)
            .unwrap()
            .contains("path = ")
    );
    assert!(app.settings_layout().row(review).is_some());

    let add = Setting::Agent(A::AddSkill);
    app.settings.selected = add;
    app.settings_scroll_into_view();
    click_part(&mut app, SettingsPart::Action(add));
    app.settings
        .editing
        .as_mut()
        .unwrap()
        .1
        .set_text("remote-skill");
    app.settings_commit_field();
    let new_rule = Setting::Agent(A::SkillEnabled(AgentSkill::Name("remote-skill")));
    assert!(app.switch_on(new_rule));
    assert!(app.settings.changed.contains(&new_rule));
    app.settings_reset(new_rule);
    assert!(app.settings_layout().row(new_rule).is_none());
    assert!(!app.agent_server_running());
}

#[test]
fn agent_settings_edit_codex_user_config_without_touching_other_values() {
    use crate::layout::{AgentFile, AgentSetting as A, AgentSkill};

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("codex-home");
    std::fs::create_dir(&home).unwrap();
    let path = home.join("config.toml");
    let content = concat!(
        "model = \"before\" # keep this\n",
        "model_reasoning_effort = \"medium\"\n",
        "[mcp_servers.local]\ncommand = \"fixture-not-run\"\n",
        "[[skills.config]]\nname = \"review\"\nenabled = true\n",
        "[[skills.config]]\nname = \"review\"\nenabled = false # last wins\n",
    );
    std::fs::write(&path, content).unwrap();
    let mut app = blank_app(false);
    app.open_settings();
    app.settings.motion = None;
    app.refresh_agent_settings(Some(home.clone()), Some(dir.path().to_path_buf()));
    app.settings_show_page(SettingsPage::Agent);
    let effort = Setting::Agent(A::Effort);
    let mcp = Setting::Agent(A::McpEnabled("local"));
    let skill = Setting::Agent(A::SkillEnabled(AgentSkill::Name("review")));
    let layout = app.settings_layout();
    assert!(layout.row(effort).is_some());
    assert!(layout.row(mcp).is_some());
    assert!(layout.row(skill).is_some());
    assert!(
        layout
            .row(Setting::Agent(A::Open(AgentFile::WorkspacePrompt)))
            .is_none()
    );
    assert!(app.switch_on(mcp));
    assert!(!app.switch_on(skill));

    click_part(&mut app, SettingsPart::Action(effort));
    assert!(app.settings.editing.is_none());
    app.run_menu_command(MenuCommand::AgentSettingEffort(Some(2)));
    app.settings_toggle(mcp);

    // 外部改动发生在读取和提交不同设置之间，提交时仍保留新字段。
    let edited = std::fs::read_to_string(&path).unwrap();
    let external = format!("new_key = true\n{edited}").replace('\n', "\r\n");
    std::fs::write(&path, &external).unwrap();
    app.settings_toggle(skill);

    let edited = std::fs::read_to_string(&path).unwrap();
    assert!(edited.contains("model = \"before\" # keep this"));
    assert!(edited.contains("model_reasoning_effort = \"high\""));
    assert!(edited.contains("command = \"fixture-not-run\"\r\nenabled = false"));
    assert_eq!(
        edited,
        external.replace("enabled = false # last wins", "enabled = true # last wins")
    );
    assert!(!app.switch_on(mcp));
    assert!(app.switch_on(skill));
    assert!(!app.agent_server_running());

    app.settings.selected = effort;
    app.settings_scroll_into_view();
    click_part(&mut app, SettingsPart::Action(effort));
    std::fs::write(&path, "[invalid-toml").unwrap();
    app.run_menu_command(MenuCommand::AgentSettingEffort(None));
    assert_eq!(
        app.settings.error.as_ref().map(|error| error.0),
        Some(effort)
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[invalid-toml");
}

#[test]
fn agent_settings_choose_catalog_defaults_without_opening_a_chat() {
    use crate::layout::AgentSetting as A;
    use winc_config::Json;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "model = 'custom' # keep\nmodel_reasoning_effort = 'medium'\n[features]\nexample = true\n",
    )
    .unwrap();
    let mut app = blank_app(false);
    app.open_settings();
    app.settings.motion = None;
    app.refresh_agent_settings(Some(dir.path().to_owned()), None);
    app.settings_show_page(SettingsPage::Agent);
    assert!(!app.agent_server_running());
    assert!(app.agent_root().is_none());
    let model = Setting::Agent(A::Model);
    let effort = Setting::Agent(A::Effort);
    assert!(!model.is_text_field() && !effort.is_text_field());
    let rpc = app.agent.capture_rpc();
    app.agent.prime_rpc();
    click_part(&mut app, SettingsPart::Action(model));
    assert_eq!(
        app.menu_check(MenuCommand::AgentSettingCurrent(A::Model)),
        Some(true)
    );
    assert!(
        app.overlays
            .context_menu
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| matches!(
                entry,
                crate::app::input::context_menu::MenuEntry::Item(
                    MenuCommand::AgentSettingModelsStatus,
                    false
                )
            ))
    );
    let emit = |app: &mut App, json: &str| app.agent_message(0, &Json::parse(json).unwrap());
    emit(&mut app, r#"{"id":1,"result":{}}"#);
    assert_eq!(
        rpc.try_recv().unwrap().get("method").and_then(Json::as_str),
        Some("initialized")
    );
    assert_eq!(
        rpc.try_recv().unwrap().get("method").and_then(Json::as_str),
        Some("model/list")
    );
    emit(
        &mut app,
        r#"{"id":5,"result":{"data":[
            {"model":"fast","displayName":"Fast model","isDefault":true,
             "supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"medium"}]},
            {"model":"deep","displayName":"Deep model",
             "supportedReasoningEfforts":[{"reasoningEffort":"medium"},{"reasoningEffort":"high"}]},
            {"model":"hidden","displayName":"Hidden model","hidden":true}
        ]}}"#,
    );
    let next_model = MenuCommand::AgentSettingModel(Some(1));
    assert_eq!(app.menu_label(next_model).title, "Deep model");
    assert_eq!(
        app.menu_label(MenuCommand::AgentSettingModel(Some(2)))
            .title,
        ""
    );
    app.agent.chat.session.preferences.select_model(Some(0));
    app.run_menu_command(next_model);
    assert_eq!(app.choice_text(model).0, "Deep model");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("model = \"deep\" # keep"));
    assert!(saved.contains("model_reasoning_effort = 'medium'"));
    assert_eq!(
        app.agent.chat.session.preferences.model_label(),
        "Fast model"
    );

    click_part(&mut app, SettingsPart::Action(effort));
    assert_eq!(
        app.menu_check(MenuCommand::AgentSettingEffort(Some(0))),
        Some(true)
    );
    assert_eq!(
        app.menu_label(MenuCommand::AgentSettingEffort(Some(2)))
            .title,
        ""
    );
    app.run_menu_command(MenuCommand::AgentSettingEffort(Some(1)));
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("model_reasoning_effort = \"high\"")
    );

    // Explicitly clearing the model switches to the advertised Codex default.
    // Its unsupported previous effort is cleared in the same write.
    click_part(&mut app, SettingsPart::Action(model));
    app.run_menu_command(MenuCommand::AgentSettingModel(None));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[features]\nexample = true\n"
    );
    assert!(app.choice_text(model).1 && app.choice_text(effort).1);

    click_part(&mut app, SettingsPart::Action(effort));
    app.run_menu_command(MenuCommand::AgentSettingEffort(Some(0)));
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("model_reasoning_effort = \"low\"")
    );
    click_part(&mut app, SettingsPart::Action(effort));
    app.run_menu_command(MenuCommand::AgentSettingEffort(None));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[features]\nexample = true\n"
    );
    assert_eq!(
        app.agent.chat.session.preferences.model_label(),
        "Fast model"
    );
    assert!(rpc.try_recv().is_err());
}

#[test]
fn agent_settings_open_the_workspace_instructions_in_the_editor() {
    use crate::layout::{AgentFile, AgentSetting};

    let directory = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(directory.path()).unwrap();
    let path = root.join("AGENTS.override.md");
    std::fs::write(&path, "# Workspace instructions\n").unwrap();
    let mut app = app_with(&root, false);
    app.open_settings();
    app.settings.motion = None;
    let setting = Setting::Agent(AgentSetting::Open(AgentFile::WorkspacePrompt));
    app.settings_show_page(SettingsPage::Agent);
    let found =
        crate::layout::search_sections("agent", &app.settings.listed, app.settings_modules());
    assert!(found.iter().any(|section| section.items.contains(&setting)));
    app.settings.selected = setting;
    app.settings_scroll_into_view();
    click_part(&mut app, SettingsPart::Action(setting));
    assert!(!app.settings.open);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(path.as_path())
    );
}

#[test]
fn agent_settings_share_the_module_switch_and_save_the_cli_path() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("config.json");
    let mut app = blank_app(false);
    app.store.config_path = Some(config.clone());
    app.open_settings();
    app.settings.motion = None;
    app.settings.nav_scroll = f32::MAX;
    click_part(&mut app, SettingsPart::Page(SettingsPage::Agent));
    assert_eq!(app.settings_layout().page, SettingsPage::Agent);
    assert!(!app.switch_on(Setting::AgentEnabled));

    click_part(&mut app, SettingsPart::Switch(Setting::AgentEnabled));
    assert!(app.switch_on(Setting::AgentModule));
    assert_eq!(Config::load_from(&config).0.agent_enabled, Some(true));
    click_part(&mut app, SettingsPart::Page(SettingsPage::Modules));
    assert_eq!(app.settings_layout().page, SettingsPage::Modules);
    click_part(&mut app, SettingsPart::Switch(Setting::AgentModule));
    assert!(!app.switch_on(Setting::AgentEnabled));

    click_part(&mut app, SettingsPart::Page(SettingsPage::Agent));
    click_part(&mut app, SettingsPart::Field(Setting::AgentPath));
    let program = directory.path().join("Codex CLI");
    let path = program.to_str().unwrap();
    let set_field = |app: &mut App, text: &str| {
        app.settings.editing.as_mut().unwrap().1.set_text(text);
        app.settings_commit_field();
    };
    set_field(&mut app, "codex --some-flag");
    assert_eq!(app.settings.error.as_ref().unwrap().0, Setting::AgentPath);
    assert!(!app.config.is_set("agent.path"));
    set_field(&mut app, &format!("\"{path}\""));
    assert!(app.settings.editing.is_none());
    assert_eq!(app.config.agent_path.as_deref(), Some(path));
    let (saved, problems) = Config::load_from(&config);
    assert!(problems.is_empty());
    assert_eq!(saved.agent_path.as_deref(), Some(path));

    app.settings_reset(Setting::AgentPath);
    assert!(!app.config.is_set("agent.path"));
    assert!(!Config::load_from(&config).0.is_set("agent.path"));
}

#[test]
fn agent_settings_search_shows_one_switch_under_the_agent_page() {
    let app = blank_app(false);
    let found =
        crate::layout::search_sections("agent", &app.settings.listed, app.settings_modules());
    let rows: Vec<_> = found.iter().flat_map(|section| &section.items).collect();
    assert!(rows.contains(&&Setting::AgentPath));
    assert!(rows.contains(&&Setting::AgentEnabled));
    assert!(!rows.contains(&&Setting::AgentModule));
}

#[test]
fn turning_off_window_restore_forgets_the_saved_frame() {
    let dir = sample_folder("settings-window");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.state.window = Some(winc_config::WindowFrame {
        position: Some((10.0, 20.0)),
        width: 900.0,
        height: 600.0,
        scale: 1.0,
        maximized: false,
    });
    assert!(app.switch_on(Setting::RestoreWindow));
    app.settings_toggle(Setting::RestoreWindow);
    assert_eq!(app.config.restore_window, Some(false));
    assert_eq!(app.state.window, None);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn subagents_settings_roundtrip_roles_limits_and_preserve_other_config() {
    use crate::layout::AgentSetting as A;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let original = "# keep me\nmodel = 'original'\n[features]\nmulti_agent_v2 = true\nother = true\n[agents]\nenabled = false\n[agents.reviewer]\ndescription = 'Review code'\nconfig_file = 'roles/reviewer.toml'\nnickname_candidates = ['Ada']\n";
    std::fs::write(&path, original).unwrap();
    let mut app = blank_app(false);
    app.open_settings();
    app.settings.motion = None;
    app.refresh_agent_settings(Some(dir.path().to_owned()), None);
    app.settings_show_page(SettingsPage::Agent);
    let edit = |app: &mut App, setting, value: &str| {
        app.settings_start_editing(Setting::Agent(setting));
        app.settings.editing.as_mut().unwrap().1.set_text(value);
        app.settings_commit_field();
    };
    assert!(app.switch_on(Setting::Agent(A::SubagentsEnabled)));
    app.settings.selected = Setting::Agent(A::SubagentsEnabled);
    app.settings_scroll_into_view();
    click_part(
        &mut app,
        SettingsPart::Switch(Setting::Agent(A::SubagentsEnabled)),
    );
    assert!(!app.switch_on(Setting::Agent(A::SubagentsEnabled)));
    assert!(!app.switch_on(Setting::Agent(A::SubagentsV2)));
    edit(&mut app, A::SubagentsThreads, "8");
    edit(&mut app, A::SubagentsDepth, "2");
    edit(&mut app, A::SubagentsModel, "fixture-model");
    edit(&mut app, A::SubagentsEffort, "high");
    edit(
        &mut app,
        A::AgentRoleDescription("reviewer"),
        "Review securely",
    );
    edit(&mut app, A::AddAgentRole, "worker");
    edit(&mut app, A::AgentRoleConfig("worker"), "roles/worker.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("# keep me"));
    assert!(text.contains("nickname_candidates = ['Ada']"));
    let doc = text.parse::<toml_edit::DocumentMut>().unwrap();
    assert_eq!(doc["model"].as_str(), Some("original"));
    assert_eq!(doc["features"]["other"].as_bool(), Some(true));
    assert_eq!(
        doc["agents"]["max_concurrent_threads_per_session"].as_integer(),
        Some(8)
    );
    assert_eq!(
        doc["agents"]["reviewer"]["description"].as_str(),
        Some("Review securely")
    );
    assert_eq!(
        doc["agents"]["worker"]["config_file"].as_str(),
        Some("roles/worker.toml")
    );
    for (field, value) in [
        (A::SubagentsThreads, "0"),
        (A::SubagentsDepth, "-1"),
        (A::SubagentsEffort, "unknown"),
        (A::AddAgentRole, "enabled"),
    ] {
        edit(&mut app, field, value);
        assert!(app.settings.error.is_some());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
    app.settings_cancel_field();
    edit(&mut app, A::SubagentsThreads, "");
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap()["agents"]
            .get("max_concurrent_threads_per_session")
            .is_none()
    );
    app.refresh_agent_settings(Some(dir.path().to_owned()), None);
    assert!(app.settings.listed.agent_roles.contains(&"worker"));
    paint(&mut app);
    app.settings.selected = Setting::Agent(A::SubagentsThreads);
    app.settings_scroll_into_view();
    assert!(
        app.settings_layout()
            .row(Setting::Agent(A::SubagentsModel))
            .is_some()
    );
    shoot_if_asked(&mut app, "codex-subagent-settings");
}
