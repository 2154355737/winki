//! User-scoped Agent permissions and IDE terminal policy.

use winc_i18n::t;

/// Permission assigned to a newly created conversation, never to an existing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentPermission {
    /// Read files without changing the workspace.
    ReadOnly,
    /// Workspace sandbox with approval requests.
    Workspace,
    /// Workspace sandbox without approval requests.
    UnattendedWorkspace,
    /// Unsandboxed execution, explicitly chosen by the user.
    FullAccess,
}

impl AgentPermission {
    /// Choices shown by the settings menu.
    pub const ALL: [Self; 4] = [
        Self::ReadOnly,
        Self::Workspace,
        Self::UnattendedWorkspace,
        Self::FullAccess,
    ];

    /// Persistent configuration value.
    pub fn key(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Workspace => "workspace",
            Self::UnattendedWorkspace => "unattended-workspace",
            Self::FullAccess => "full-access",
        }
    }

    /// Parse a persistent configuration value.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }

    /// Localized permission name.
    pub fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => t!("agent-permission-read-only"),
            Self::Workspace => t!("agent-permission-workspace"),
            Self::UnattendedWorkspace => t!("agent-permission-unattended"),
            Self::FullAccess => t!("agent-permission-full-access"),
        }
    }
}

/// Additional authorization for Winc's unsandboxed IDE terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentTerminalAccess {
    /// Do not accept IDE terminal calls.
    Disabled,
    /// Require full access and confirmation of each command.
    Confirm,
    /// Full access authorizes automatic IDE terminal calls (legacy behavior).
    #[default]
    FullAccess,
}

impl AgentTerminalAccess {
    /// Choices shown by the settings menu.
    pub const ALL: [Self; 3] = [Self::Disabled, Self::Confirm, Self::FullAccess];

    /// Persistent configuration value.
    pub fn key(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Confirm => "confirm",
            Self::FullAccess => "full-access",
        }
    }

    /// Parse a persistent configuration value.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }

    /// Localized authorization policy.
    pub fn label(self) -> &'static str {
        match self {
            Self::Disabled => t!("settings-agent-terminal-disabled"),
            Self::Confirm => t!("settings-agent-terminal-confirm"),
            Self::FullAccess => t!("settings-agent-terminal-full-access"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    #[test]
    fn terminal_policy_roundtrips_without_accepting_unknown_permissions() {
        for access in AgentTerminalAccess::ALL {
            for permission in AgentPermission::ALL {
                let config = Config {
                    agent_terminal_access: Some(access),
                    agent_terminal_auto_close: Some(true),
                    agent_terminal_reuse: Some(true),
                    agent_default_permission: Some(permission),
                    ..Config::default()
                };
                let (parsed, problems) = Config::parse(&config.to_json());
                assert!(problems.is_empty(), "{problems:?}");
                assert_eq!(parsed, config);
            }
        }
        let (config, problems) = Config::parse(
            r#"{"agent":{"terminalAccess":"unknown","defaultPermission":"unknown"}}"#,
        );
        assert_eq!(problems.len(), 2);
        assert_eq!(config.agent_terminal_access, None);
        assert_eq!(config.agent_default_permission, None);
    }

    #[test]
    fn a_project_cannot_grant_agent_permissions() {
        let (config, problems) = Config::parse_project(
            r#"{"agent":{"terminalAccess":"full-access","defaultPermission":"full-access"}}"#,
        );
        assert_eq!(config, Config::default());
        assert_eq!(problems.len(), 1);
    }
}
