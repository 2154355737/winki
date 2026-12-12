//! Winc-owned terminal settings, stored in user config rather than Codex TOML.

use winc_config::{AgentPermission, AgentTerminalAccess};

use super::*;
use crate::app::input::context_menu::MenuEntry;
use crate::app::{AlertButton, AlertKey, UserEvent};

impl App {
    pub(super) fn terminal_choice_text(&self, setting: AgentSetting) -> Option<String> {
        Some(
            match setting {
                AgentSetting::TerminalAccess => self
                    .config
                    .agent_terminal_access
                    .unwrap_or_default()
                    .label(),
                AgentSetting::DefaultPermission => self
                    .config
                    .agent_default_permission
                    .map_or(t!("settings-agent-safe-default"), |p| p.label()),
                _ => return None,
            }
            .into(),
        )
    }

    pub(super) fn terminal_choice_entries(&self, setting: AgentSetting) -> Option<Vec<MenuEntry>> {
        Some(match setting {
            AgentSetting::TerminalAccess => AgentTerminalAccess::ALL
                .into_iter()
                .map(|p| MenuEntry::Item(MenuCommand::AgentTerminalAccess(p), true))
                .collect(),
            AgentSetting::DefaultPermission => std::iter::once(None)
                .chain(AgentPermission::ALL.into_iter().map(Some))
                .map(|p| MenuEntry::Item(MenuCommand::AgentDefaultPermission(p), true))
                .collect(),
            _ => return None,
        })
    }

    pub(super) fn run_terminal_setting_choice(
        &mut self,
        setting: AgentSetting,
        command: MenuCommand,
    ) -> bool {
        match (setting, command) {
            (AgentSetting::TerminalAccess, MenuCommand::AgentTerminalAccess(access)) => {
                self.config.agent_terminal_access = Some(access);
                self.save_config();
            }
            (AgentSetting::DefaultPermission, MenuCommand::AgentDefaultPermission(permission)) => {
                if permission == Some(AgentPermission::FullAccess)
                    && self.config.agent_default_permission != permission
                {
                    self.show_alert(
                        t!("settings-agent-default-full-access-confirm"),
                        t!("settings-agent-default-full-access-warning"),
                        vec![
                            AlertButton::cancel(t!("common-cancel")),
                            AlertButton {
                                key: Some(AlertKey::Command('a')),
                                ..AlertButton::destructive(t!(
                                    "agent-permission-full-access-enable"
                                ))
                                .mnemonic('a')
                            },
                        ],
                        None,
                        |choice, _| {
                            (choice == 1).then_some(UserEvent::AgentDefaultFullAccessConfirmed)
                        },
                    );
                } else {
                    self.config.agent_default_permission = permission;
                    self.save_config();
                }
            }
            _ => return false,
        }
        self.request_redraw();
        true
    }

    pub(in crate::app) fn agent_default_full_access_confirmed(&mut self) {
        self.config.agent_default_permission = Some(AgentPermission::FullAccess);
        self.save_config();
        self.request_redraw();
    }
}
