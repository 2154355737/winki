//! User-scoped collaboration settings. Preserve comments and unknown role fields.
use super::*;
use AgentSetting as A;
use toml_edit::Table;

fn key(setting: A) -> Option<&'static str> {
    Some(match setting {
        A::SubagentsEnabled => "enabled",
        A::SubagentsV2 => "v2",
        A::SubagentsInterruptMessage => "interrupt_message",
        A::SubagentsThreads => "max_concurrent_threads_per_session",
        A::SubagentsDepth => "max_depth",
        A::SubagentsModel => "default_subagent_model",
        A::SubagentsEffort => "default_subagent_reasoning_effort",
        _ => return None,
    })
}
fn item_text(item: &Item) -> Option<String> {
    item.as_str()
        .map(str::to_owned)
        .or_else(|| item.as_integer().map(|v| v.to_string()))
        .or_else(|| item.as_bool().map(|v| v.to_string()))
}
fn parent<'a>(doc: &'a mut DocumentMut, name: &str) -> Option<&'a mut dyn TableLike> {
    if doc.get(name).is_none() {
        doc.insert(name, Item::Table(Table::new()));
    }
    doc.get_mut(name)?.as_table_like_mut()
}
impl AgentSettings {
    pub(super) fn update_subagents(&mut self, doc: Option<&DocumentMut>) {
        self.subagents.clear();
        self.roles.clear();
        if let Some(agents) = doc.and_then(|doc| table(doc.get("agents"))) {
            for (name, item) in agents.iter() {
                if let Some(role) = item.as_table_like() {
                    self.roles.insert(
                        kept(name),
                        (
                            role.get("description")
                                .and_then(Item::as_str)
                                .unwrap_or_default()
                                .to_owned(),
                            role.get("config_file")
                                .and_then(Item::as_str)
                                .unwrap_or_default()
                                .to_owned(),
                        ),
                    );
                } else if let Some(value) = item_text(item) {
                    self.subagents.insert(kept(name), value);
                }
            }
        }
        if let Some(value) = doc
            .and_then(|doc| table(doc.get("features")))
            .and_then(|f| f.get("multi_agent_v2"))
            .and_then(item_text)
        {
            self.subagents.insert("v2", value);
        }
    }
}
impl App {
    pub(in crate::app) fn subagents_enabled(&self) -> bool {
        self.agent_setting_on(A::SubagentsEnabled)
    }
    pub(super) fn subagent_setting_text(&self, setting: A) -> Option<&str> {
        match setting {
            A::AgentRoleDescription(name) => {
                self.settings.agent.roles.get(name).map(|r| r.0.as_str())
            }
            A::AgentRoleConfig(name) => self.settings.agent.roles.get(name).map(|r| r.1.as_str()),
            _ => self
                .settings
                .agent
                .subagents
                .get(key(setting)?)
                .map(String::as_str),
        }
    }
    pub(super) fn move_subagent_switch(&mut self, setting: A, enabled: bool) -> bool {
        if !matches!(
            setting,
            A::SubagentsEnabled | A::SubagentsV2 | A::SubagentsInterruptMessage
        ) {
            return false;
        }
        let field = key(setting).unwrap();
        let old = self.settings.agent.subagents.get(field).cloned();
        let result = self.write_agent_setting(|doc| {
            let (section, field) = if setting == A::SubagentsV2 {
                ("features", "multi_agent_v2")
            } else {
                ("agents", field)
            };
            let target = parent(doc, section)?;
            if target.get(field).and_then(item_text) != old {
                return None;
            }
            replace_value(target, field, toml_edit::value(enabled));
            // V2 takes precedence over agents.enabled. Turning all subagents off
            // must therefore turn off V2 too; enabling V2 enables the main switch.
            if setting == A::SubagentsEnabled && !enabled {
                replace_value(
                    parent(doc, "features")?,
                    "multi_agent_v2",
                    toml_edit::value(false),
                );
            } else if setting == A::SubagentsV2 && enabled {
                replace_value(parent(doc, "agents")?, "enabled", toml_edit::value(true));
            }
            Some(())
        });
        self.settings.error = result
            .err()
            .map(|message| (Setting::Agent(setting), message));
        self.request_redraw();
        true
    }
    pub(super) fn commit_subagent_text(&mut self, setting: A, value: Option<String>) {
        let text = value.unwrap_or_default();
        let text = text.trim();
        let valid = match setting {
            A::SubagentsThreads => text.is_empty() || text.parse::<u32>().is_ok_and(|v| v > 0),
            A::SubagentsDepth => text.is_empty() || text.parse::<i32>().is_ok_and(|v| v >= 0),
            A::SubagentsEffort => {
                text.is_empty()
                    || matches!(
                        text,
                        "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                    )
            }
            A::AddAgentRole => {
                !text.is_empty()
                    && text.len() <= 64
                    && text
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    && ![
                        "enabled",
                        "max_depth",
                        "max_threads",
                        "max_concurrent_threads_per_session",
                        "interrupt_message",
                        "default_subagent_model",
                        "default_subagent_reasoning_effort",
                    ]
                    .contains(&text)
            }
            A::AgentRoleConfig(_) => !text.chars().any(char::is_control),
            A::AgentRoleDescription(_) | A::SubagentsModel => !text.chars().any(char::is_control),
            _ => return,
        };
        if !valid {
            self.settings.error = Some((
                Setting::Agent(setting),
                t!("settings-agent-subagents-invalid").into(),
            ));
            return;
        }
        let previous = self.subagent_setting_text(setting).map(str::to_owned);
        let result = self.write_agent_setting(|doc| {
            let agents = parent(doc, "agents")?;
            if setting == A::AddAgentRole {
                if agents.contains_key(text) {
                    return None;
                }
                let mut role = Table::new();
                role.insert("description", toml_edit::value(text));
                agents.insert(text, Item::Table(role));
                return Some(());
            }
            let (target, field): (&mut dyn TableLike, &str) = match setting {
                A::AgentRoleDescription(name) | A::AgentRoleConfig(name) => (
                    agents.get_mut(name)?.as_table_like_mut()?,
                    if matches!(setting, A::AgentRoleDescription(_)) {
                        "description"
                    } else {
                        "config_file"
                    },
                ),
                _ => (agents, key(setting)?),
            };
            let old = target.get(field).and_then(item_text);
            // Empty role values are represented as empty strings in the form.
            if old.as_deref().unwrap_or_default() != previous.as_deref().unwrap_or_default() {
                return None;
            }
            if text.is_empty() {
                target.remove(field);
            } else {
                replace_value(
                    target,
                    field,
                    if matches!(setting, A::SubagentsThreads | A::SubagentsDepth) {
                        toml_edit::value(text.parse::<i64>().ok()?)
                    } else {
                        toml_edit::value(text)
                    },
                );
            }
            Some(())
        });
        self.settings.error = result
            .err()
            .map(|message| (Setting::Agent(setting), message));
        self.request_redraw();
    }
    pub(in crate::app) fn subagent_setting_action(&mut self, setting: A) -> bool {
        match setting {
            A::OpenAgentRole(name) => {
                let Some(file) = self
                    .settings
                    .agent
                    .roles
                    .get(name)
                    .map(|r| r.1.as_str())
                    .filter(|s| !s.is_empty())
                else {
                    self.notify(NoticeKind::Error, t!("settings-agent-role-file-missing"));
                    return true;
                };
                let Some(home) = &self.settings.agent.home else {
                    return true;
                };
                let path = home.join(file);
                if path.is_dir() {
                    self.notify(NoticeKind::Error, t!("settings-agent-role-file-missing"));
                    return true;
                }
                self.close_settings();
                self.open_path_or_new(&path);
            }
            A::RemoveAgentRole(name) => {
                let old = self.settings.agent.roles.get(name).cloned();
                let result = self.write_agent_setting(|doc| {
                    let agents = parent(doc, "agents")?;
                    let role = agents.get(name)?.as_table_like()?;
                    let current = (
                        role.get("description")
                            .and_then(Item::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        role.get("config_file")
                            .and_then(Item::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    );
                    if old.as_ref() != Some(&current) {
                        return None;
                    }
                    agents.remove(name);
                    Some(())
                });
                self.settings.error = result
                    .err()
                    .map(|message| (Setting::Agent(A::AddAgentRole), message));
                self.settings.selected = Setting::Agent(A::AddAgentRole);
                self.request_redraw();
            }
            _ => return false,
        }
        true
    }
}
