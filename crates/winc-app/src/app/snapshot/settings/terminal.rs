//! Agent terminal settings reuse standard setting rows, menus and persistence.

use super::*;
use crate::layout::AgentSetting as A;
use winc_config::{AgentPermission, AgentTerminalAccess};
use winit::keyboard::{Key, NamedKey};

#[test]
fn terminal_behavior_settings_save_reset_and_work_without_codex_config() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("config.json");
    let mut app = blank_app(false);
    app.store.config_path = Some(config.clone());
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Agent);
    let choose = |app: &mut App, setting, command| {
        let row = Setting::Agent(setting);
        app.settings.selected = row;
        app.settings_scroll_into_view();
        app.settings_open_menu(row);
        assert!(app.overlays.context_menu.is_some());
        app.run_menu_command(command);
    };
    choose(
        &mut app,
        A::TerminalAccess,
        MenuCommand::AgentTerminalAccess(AgentTerminalAccess::Confirm),
    );
    choose(
        &mut app,
        A::DefaultPermission,
        MenuCommand::AgentDefaultPermission(Some(AgentPermission::ReadOnly)),
    );
    for setting in [A::TerminalAutoClose, A::TerminalReuse] {
        let row = Setting::Agent(setting);
        app.settings.selected = row;
        app.settings_scroll_into_view();
        click_part(&mut app, SettingsPart::Switch(row));
        assert!(app.switch_on(row));
    }
    let (saved, problems) = Config::load_from(&config);
    assert!(problems.is_empty());
    assert_eq!(
        saved.agent_terminal_access,
        Some(AgentTerminalAccess::Confirm)
    );
    assert_eq!(saved.agent_terminal_auto_close, Some(true));
    assert_eq!(saved.agent_terminal_reuse, Some(true));
    assert_eq!(
        saved.agent_default_permission,
        Some(AgentPermission::ReadOnly)
    );
    for setting in [
        A::TerminalAccess,
        A::TerminalAutoClose,
        A::TerminalReuse,
        A::DefaultPermission,
    ] {
        let row = Setting::Agent(setting);
        assert!(app.settings.changed.contains(&row), "{row:?}");
        app.settings_reset(row);
        assert!(!app.config.is_set(row.key().unwrap()));
    }
    let saved = Config::load_from(&config).0;
    assert_eq!(saved.agent_terminal_access, None);
    assert_eq!(saved.agent_terminal_auto_close, None);
    assert_eq!(saved.agent_terminal_reuse, None);
    assert_eq!(saved.agent_default_permission, None);
}

#[test]
fn terminal_behavior_default_full_access_requires_explicit_confirmation() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    app.store.config_path = Some(directory.path().join("config.json"));
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Agent);
    let choose = |app: &mut App| {
        let row = Setting::Agent(A::DefaultPermission);
        app.settings.selected = row;
        app.settings_scroll_into_view();
        app.settings_open_menu(row);
        app.run_menu_command(MenuCommand::AgentDefaultPermission(Some(
            AgentPermission::FullAccess,
        )));
    };
    choose(&mut app);
    assert!(app.overlays.alert.is_some());
    assert_eq!(app.config.agent_default_permission, None);
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert_eq!(app.config.agent_default_permission, None);
    choose(&mut app);
    assert!(app.alert_key(&Key::Character("a".into()), true));
    assert_eq!(
        app.config.agent_default_permission,
        Some(AgentPermission::FullAccess)
    );
    // Setting a future default must not elevate the current session.
    assert_eq!(
        app.agent.chat.session.preferences.permission,
        crate::app::agent::Permission::Workspace
    );
}

#[test]
fn terminal_behavior_rows_are_searchable_and_keyboard_accessible() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Agent);
    for setting in [
        A::TerminalAccess,
        A::TerminalAutoClose,
        A::TerminalReuse,
        A::DefaultPermission,
    ] {
        let row = Setting::Agent(setting);
        assert_eq!(row.page(), SettingsPage::Agent);
        let found = crate::layout::search_sections(
            row.label(),
            &app.settings.listed,
            app.settings_modules(),
        );
        assert!(found.iter().any(|s| s.items.contains(&row)));
        app.settings.selected = row;
        app.settings_scroll_into_view();
        let layout = app.settings_layout();
        let control = layout.row(row).unwrap().control;
        assert!(control.w > 0.0 && control.h > 0.0);
    }
    app.settings.selected = Setting::Agent(A::TerminalAccess);
    app.settings_scroll_into_view();
    shoot_if_asked(&mut app, "agent-terminal-settings");
    app.settings_open_menu(Setting::Agent(A::TerminalAccess));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowDown)));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(
        app.config.agent_terminal_access,
        Some(AgentTerminalAccess::Disabled)
    );
    let renderer = offscreen(&app, (720.0, 540.0), SCALE);
    app.frame.renderer = Some(renderer);
    app.relayout();
    app.settings.selected = Setting::Agent(A::TerminalAccess);
    app.settings_scroll_into_view();
    shoot_if_asked(&mut app, "agent-terminal-settings-narrow");
}
