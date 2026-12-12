//! Codex 设置页的分组与行类型。文件入口沿用设置页的操作按钮。

use super::*;

/// `skills.config` 里的一种选择方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AgentSkill {
    /// 匹配指定名称。
    Name(&'static str),
    /// 匹配一份 `SKILL.md`。
    Path(&'static str),
}

impl AgentSkill {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Name(name) => name,
            Self::Path(path) => std::path::Path::new(path)
                .parent()
                .and_then(std::path::Path::file_name)
                .and_then(std::ffi::OsStr::to_str)
                .unwrap_or(path),
        }
    }
}

/// Codex 的文件入口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFile {
    /// 用户配置。
    UserConfig,
    /// 工作区配置。
    WorkspaceConfig,
    /// 用户 Skills 目录。
    UserSkills,
    /// 工作区 Skills 目录。
    WorkspaceSkills,
    /// 用户指令。
    UserPrompt,
    /// 工作区指令。
    WorkspacePrompt,
    /// 用户命令规则。
    UserRules,
    /// 工作区命令规则。
    WorkspaceRules,
    /// 用户配置的子代理节。
    Subagents,
    /// 用户配置的插件节。
    Plugins,
}

/// Codex 设置页上的一行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSetting {
    /// Native Codex collaboration configuration.
    SubagentsEnabled,
    SubagentsV2,
    SubagentsInterruptMessage,
    SubagentsThreads,
    SubagentsDepth,
    SubagentsModel,
    SubagentsEffort,
    AddAgentRole,
    AgentRoleDescription(&'static str),
    AgentRoleConfig(&'static str),
    OpenAgentRole(&'static str),
    RemoveAgentRole(&'static str),
    /// Show the conversation outline.
    Outline,
    /// Keep the conversation outline expanded.
    OutlinePinned,
    /// Authorization policy for unsandboxed IDE terminal calls.
    TerminalAccess,
    /// Close completed task terminals.
    TerminalAutoClose,
    /// Reuse the last idle task terminal within one chat.
    TerminalReuse,
    /// Permission used for new conversations.
    DefaultPermission,
    /// 用户默认模型。
    Model,
    /// 用户默认推理强度。
    Effort,
    /// 一个用户 MCP 服务器的开关。
    McpEnabled(&'static str),
    /// 创建一个标准输入输出或 HTTP 服务器。
    AddMcp,
    /// 新服务器是否使用 HTTP。
    McpHttp,
    /// MCP 表单内的一项。
    McpField(McpField),
    /// 提交或放弃 MCP 表单。
    SaveMcp,
    CancelMcp,
    /// 移除正在配置的 MCP 服务器。
    RemoveMcp,
    /// 一个已配置的技能选择器的开关。
    SkillEnabled(AgentSkill),
    /// 按名称或绝对路径新建技能规则。
    AddSkill,
    /// 在原生编辑器或文件管理器中打开设置来源。
    Open(AgentFile),
}

/// MCP 表单字段；参数仍以独立的数组元素写入 TOML。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum McpField {
    /// 服务器名称。
    Name,
    /// 本地可执行程序。
    Program,
    /// 启动参数。
    Args,
    /// 工作目录。
    Cwd,
    /// 允许转发的环境变量名。
    EnvNames,
    /// HTTP 端点。
    Url,
    /// Bearer token 环境变量的名称，不是令牌。
    TokenEnv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct McpForm {
    pub target: Option<&'static str>,
    pub http: bool,
}

impl AgentSetting {
    pub(crate) fn control(self) -> SettingControl {
        match self {
            Self::Model | Self::Effort | Self::TerminalAccess | Self::DefaultPermission => {
                SettingControl::Choice
            }
            Self::McpField(_)
            | Self::SubagentsThreads
            | Self::SubagentsDepth
            | Self::SubagentsModel
            | Self::SubagentsEffort
            | Self::AddAgentRole
            | Self::AgentRoleDescription(_)
            | Self::AgentRoleConfig(_) => SettingControl::Command,
            Self::OpenAgentRole(_) => SettingControl::Button,
            Self::RemoveAgentRole(_) => SettingControl::Action,
            Self::SubagentsEnabled
            | Self::SubagentsV2
            | Self::SubagentsInterruptMessage
            | Self::McpEnabled(_)
            | Self::Outline
            | Self::OutlinePinned
            | Self::SkillEnabled(_)
            | Self::McpHttp
            | Self::TerminalAutoClose
            | Self::TerminalReuse => SettingControl::Switch,
            Self::AddMcp | Self::AddSkill | Self::SaveMcp | Self::CancelMcp | Self::RemoveMcp => {
                SettingControl::Action
            }
            Self::Open(_) => SettingControl::Button,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        use AgentFile as F;
        match self {
            Self::SubagentsEnabled => t!("settings-agent-subagents-enabled"),
            Self::SubagentsV2 => t!("settings-agent-subagents-v2"),
            Self::SubagentsInterruptMessage => t!("settings-agent-subagents-interrupt-message"),
            Self::SubagentsThreads => t!("settings-agent-subagents-threads"),
            Self::SubagentsDepth => t!("settings-agent-subagents-depth"),
            Self::SubagentsModel => t!("settings-agent-subagents-model"),
            Self::SubagentsEffort => t!("settings-agent-subagents-effort"),
            Self::AddAgentRole => t!("settings-agent-role-add"),
            Self::AgentRoleDescription(_) => t!("settings-agent-role-description"),
            Self::AgentRoleConfig(_) => t!("settings-agent-role-config"),
            Self::OpenAgentRole(_) => t!("settings-agent-role-open"),
            Self::RemoveAgentRole(_) => t!("settings-agent-role-remove"),
            Self::Outline => t!("settings-agent-outline"),
            Self::OutlinePinned => t!("settings-agent-outline-pinned"),
            Self::TerminalAccess => t!("settings-agent-terminal-access"),
            Self::TerminalAutoClose => t!("settings-agent-terminal-auto-close"),
            Self::TerminalReuse => t!("settings-agent-terminal-reuse"),
            Self::DefaultPermission => t!("settings-agent-default-permission"),
            Self::Model => t!("settings-agent-model"),
            Self::Effort => t!("settings-agent-effort"),
            Self::McpEnabled(name) => name,
            Self::AddMcp => t!("settings-agent-add-mcp"),
            Self::McpHttp => t!("settings-agent-mcp-use-http"),
            Self::McpField(field) => match field {
                McpField::Name => t!("settings-agent-mcp-name"),
                McpField::Program => t!("settings-agent-mcp-command"),
                McpField::Args => t!("settings-agent-mcp-args"),
                McpField::Cwd => t!("settings-agent-mcp-cwd"),
                McpField::EnvNames => t!("settings-agent-mcp-env-names"),
                McpField::Url => t!("settings-agent-mcp-url"),
                McpField::TokenEnv => t!("settings-agent-mcp-token-env"),
            },
            Self::SaveMcp => t!("settings-agent-mcp-save"),
            Self::CancelMcp => t!("settings-agent-mcp-cancel"),
            Self::RemoveMcp => t!("settings-agent-mcp-remove"),
            Self::SkillEnabled(skill) => skill.label(),
            Self::AddSkill => t!("settings-agent-add-skill"),
            Self::Open(F::UserSkills) => t!("settings-agent-user-skills"),
            Self::Open(F::WorkspaceSkills) => t!("settings-agent-workspace-skills"),
            Self::Open(F::UserPrompt) => t!("settings-agent-user-prompt"),
            Self::Open(F::WorkspacePrompt) => t!("settings-agent-workspace-prompt"),
            Self::Open(F::UserRules) => t!("settings-agent-user-rules"),
            Self::Open(F::WorkspaceRules) => t!("settings-agent-workspace-rules"),
            Self::Open(F::UserConfig) => t!("settings-agent-user-config"),
            Self::Open(F::WorkspaceConfig) => t!("settings-agent-workspace-config"),
            Self::Open(F::Subagents) => t!("settings-agent-subagents"),
            Self::Open(F::Plugins) => t!("settings-agent-plugins"),
        }
    }
}

pub(super) fn agent_sections(listed: &Listed) -> Vec<Section> {
    use AgentFile as F;
    use AgentSetting as A;
    let open = |file| Setting::Agent(A::Open(file));
    let group = |title, items| Section {
        title: Some(title),
        items,
    };
    let mut skills: Vec<_> = listed
        .agent_skills
        .iter()
        .map(|&skill| Setting::Agent(A::SkillEnabled(skill)))
        .collect();
    skills.push(open(F::UserSkills));
    let mut rules = vec![open(F::UserPrompt), open(F::UserRules)];
    let mut advanced = vec![open(F::UserConfig)];
    if listed.agent_workspace {
        skills.push(open(F::WorkspaceSkills));
        rules.insert(1, open(F::WorkspacePrompt));
        rules.push(open(F::WorkspaceRules));
        advanced.push(open(F::WorkspaceConfig));
    }
    skills.push(Setting::Agent(A::AddSkill));
    advanced.push(open(F::Plugins));
    let mut mcp: Vec<_> = listed
        .agent_mcp
        .iter()
        .map(|&id| Setting::Agent(A::McpEnabled(id)))
        .collect();
    if listed.agent_mcp_form.is_none() {
        mcp.push(Setting::Agent(A::AddMcp));
    }
    let mut sections = vec![
        group(
            t!("settings-agent-group-runtime"),
            vec![Setting::AgentEnabled, Setting::AgentPath],
        ),
        group(
            t!("settings-agent-group-model"),
            vec![Setting::Agent(A::Model), Setting::Agent(A::Effort)],
        ),
        group(
            t!("settings-agent-group-chat"),
            vec![Setting::Agent(A::Outline), Setting::Agent(A::OutlinePinned)],
        ),
        group(
            t!("settings-agent-group-terminal"),
            vec![
                Setting::Agent(A::TerminalAccess),
                Setting::Agent(A::TerminalAutoClose),
                Setting::Agent(A::TerminalReuse),
                Setting::Agent(A::DefaultPermission),
            ],
        ),
        group(
            t!("agent-subagents"),
            vec![
                A::SubagentsEnabled,
                A::SubagentsV2,
                A::SubagentsThreads,
                A::SubagentsDepth,
                A::SubagentsModel,
                A::SubagentsEffort,
                A::SubagentsInterruptMessage,
                A::AddAgentRole,
                A::Open(F::Subagents),
            ]
            .into_iter()
            .map(Setting::Agent)
            .collect(),
        ),
        group(t!("settings-agent-group-mcp"), mcp),
    ];
    if let Some(McpForm { target, http }) = listed.agent_mcp_form {
        let mut items = Vec::new();
        if target.is_none() {
            items.extend([A::McpField(McpField::Name), A::McpHttp]);
        }
        let fields: &[_] = if http {
            &[McpField::Url, McpField::TokenEnv]
        } else {
            &[
                McpField::Program,
                McpField::Args,
                McpField::Cwd,
                McpField::EnvNames,
            ]
        };
        items.extend(fields.iter().copied().map(A::McpField));
        items.extend([A::SaveMcp, A::CancelMcp]);
        if target.is_some() {
            items.push(A::RemoveMcp);
        }
        sections.push(group(
            target.unwrap_or_else(|| t!("settings-agent-add-mcp")),
            items.into_iter().map(Setting::Agent).collect(),
        ));
    }
    for &name in &listed.agent_roles {
        sections.push(group(
            name,
            vec![
                A::AgentRoleDescription(name),
                A::AgentRoleConfig(name),
                A::OpenAgentRole(name),
                A::RemoveAgentRole(name),
            ]
            .into_iter()
            .map(Setting::Agent)
            .collect(),
        ));
    }
    sections.extend([
        group(t!("settings-agent-group-skills"), skills),
        group(t!("settings-agent-group-rules"), rules),
        group(t!("settings-agent-group-advanced"), advanced),
    ]);
    sections
}
