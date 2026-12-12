//! 用户默认模型和推理强度。复用 App Server 目录，但不修改当前对话的选择。

use crate::app::agent::{Model, ModelCatalog, effort_label};
use crate::app::input::context_menu::MenuEntry;

use super::*;

const MODEL: &str = "model";
const EFFORT: &str = "model_reasoning_effort";
// 目录不可用（或未列出自定义模型）时，只列出常用档位，不猜测模型名称。
const BASIC_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh"];

impl App {
    fn configured_agent_choice(&self, setting: AgentSetting) -> Option<&str> {
        match setting {
            AgentSetting::Model => self.settings.agent.model.as_deref(),
            AgentSetting::Effort => self.settings.agent.effort.as_deref(),
            _ => None,
        }
    }

    fn catalog_model(&self, id: Option<&str>) -> Option<&Model> {
        let (catalog, models) = self.agent_model_catalog();
        if !matches!(catalog, ModelCatalog::Ready) {
            return None;
        }
        models.iter().find(|m| match id {
            Some(id) => m.id == id,
            None => m.is_default,
        })
    }

    fn agent_efforts(&self) -> impl Iterator<Item = &str> {
        let model = self.catalog_model(self.settings.agent.model.as_deref());
        model
            .into_iter()
            .flat_map(|m| m.efforts.iter().map(String::as_str))
            .chain(BASIC_EFFORTS.iter().copied().filter(move |_| {
                model.is_none() && !matches!(self.agent_model_catalog().0, ModelCatalog::Loading)
            }))
    }

    pub(in crate::app) fn agent_choice_text(&self, setting: AgentSetting) -> (String, bool) {
        if let Some(text) = self.terminal_choice_text(setting) {
            return (text, false);
        }
        let state = &self.settings.agent;
        let value = self.configured_agent_choice(setting);
        let text = match (setting, value) {
            (AgentSetting::Model, Some(id)) => self
                .catalog_model(Some(id))
                .map_or(id, |model| &model.label),
            (AgentSetting::Effort, Some(effort)) => effort_label(effort),
            _ if !state.loaded => "—",
            _ if state.unreadable => t!("settings-agent-config-unavailable"),
            _ => t!("settings-agent-inherit"),
        };
        (text.to_owned(), value.is_none())
    }

    pub(in crate::app) fn show_agent_setting_choice(&mut self, setting: AgentSetting) {
        if self.terminal_choice_text(setting).is_some() {
            self.open_agent_setting_choice(setting);
            return;
        }
        if self.settings.agent.loaded
            && !self.settings.agent.unreadable
            && matches!(self.agent_model_catalog().0, ModelCatalog::Idle)
        {
            self.load_agent_models();
        }
        self.open_agent_setting_choice(setting);
    }

    pub(in crate::app) fn open_agent_setting_choice(&mut self, setting: AgentSetting) {
        let setting_row = Setting::Agent(setting);
        if let Some(row) = self.settings_layout().row(setting_row).copied() {
            self.settings.selected = setting_row;
            let (_, y) = menu_below(row.control);
            self.open_context_menu(
                MenuTarget::AgentSettingChoice(setting),
                (row.control.right(), y),
            );
        }
    }

    pub(in crate::app) fn agent_setting_choice_entries(
        &self,
        setting: AgentSetting,
    ) -> Vec<MenuEntry> {
        use MenuCommand::*;

        if let Some(entries) = self.terminal_choice_entries(setting) {
            return entries;
        }

        let (catalog, models) = self.agent_model_catalog();
        let enabled = self.settings.agent.loaded && !self.settings.agent.unreadable;
        let entry = |command| MenuEntry::Item(command, enabled);
        let (mut entries, listed) = match setting {
            AgentSetting::Model => {
                let mut entries = vec![entry(AgentSettingModel(None))];
                let listed = if matches!(catalog, ModelCatalog::Ready) {
                    entries.extend((0..models.len()).map(|i| entry(AgentSettingModel(Some(i)))));
                    self.settings
                        .agent
                        .model
                        .as_deref()
                        .is_some_and(|id| self.catalog_model(Some(id)).is_some())
                } else {
                    false
                };
                (entries, listed)
            }
            AgentSetting::Effort => {
                let mut entries = vec![entry(AgentSettingEffort(None))];
                let mut listed = false;
                for (i, effort) in self.agent_efforts().enumerate() {
                    listed |= self.settings.agent.effort.as_deref() == Some(effort);
                    entries.push(entry(AgentSettingEffort(Some(i))));
                }
                (entries, listed)
            }
            _ => return Vec::new(),
        };
        if !listed && self.configured_agent_choice(setting).is_some() {
            entries.insert(1, MenuEntry::Item(AgentSettingCurrent(setting), false));
        }
        if enabled {
            match catalog {
                ModelCatalog::Loading => {
                    entries.push(MenuEntry::Item(AgentSettingModelsStatus, false))
                }
                ModelCatalog::Unavailable | ModelCatalog::Idle => {
                    entries.push(MenuEntry::Item(AgentModelsRetry, true));
                }
                ModelCatalog::Ready if setting == AgentSetting::Model && models.is_empty() => {
                    entries.push(MenuEntry::Item(AgentSettingModelsStatus, false));
                }
                ModelCatalog::Ready => {}
            }
        }
        entries
    }

    fn agent_setting_choice(&self, command: MenuCommand) -> Option<(AgentSetting, Option<&str>)> {
        let result = match command {
            MenuCommand::AgentSettingModel(None) => (AgentSetting::Model, None),
            MenuCommand::AgentSettingModel(Some(i)) => {
                let (catalog, models) = self.agent_model_catalog();
                if !matches!(catalog, ModelCatalog::Ready) {
                    return None;
                }
                (AgentSetting::Model, Some(models.get(i)?.id.as_str()))
            }
            MenuCommand::AgentSettingEffort(None) => (AgentSetting::Effort, None),
            MenuCommand::AgentSettingEffort(Some(i)) => {
                (AgentSetting::Effort, Some(self.agent_efforts().nth(i)?))
            }
            _ => return None,
        };
        Some(result)
    }

    pub(in crate::app) fn agent_setting_choice_label(&self, command: MenuCommand) -> &str {
        use MenuCommand::*;
        match command {
            AgentTerminalAccess(access) => access.label(),
            AgentDefaultPermission(permission) => {
                permission.map_or(t!("settings-agent-safe-default"), |p| p.label())
            }
            AgentSettingModel(None) | AgentSettingEffort(None) => t!("settings-agent-inherit"),
            AgentSettingModel(Some(i)) => {
                self.agent_model_catalog().1.get(i).map_or("", |m| &m.label)
            }
            AgentSettingEffort(Some(i)) => self.agent_efforts().nth(i).map_or("", effort_label),
            AgentSettingCurrent(setting) => {
                self.configured_agent_choice(setting).map_or("", |value| {
                    if setting == AgentSetting::Effort {
                        effort_label(value)
                    } else {
                        value
                    }
                })
            }
            AgentSettingModelsStatus
                if matches!(self.agent_model_catalog().0, ModelCatalog::Ready) =>
            {
                t!("agent-model-empty")
            }
            AgentSettingModelsStatus => t!("agent-model-loading"),
            _ => "",
        }
    }

    pub(in crate::app) fn agent_setting_choice_checked(
        &self,
        command: MenuCommand,
    ) -> Option<bool> {
        match command {
            MenuCommand::AgentTerminalAccess(access) => {
                return Some(self.config.agent_terminal_access.unwrap_or_default() == access);
            }
            MenuCommand::AgentDefaultPermission(permission) => {
                return Some(self.config.agent_default_permission == permission);
            }
            _ => {}
        }
        let (setting, value) = self.agent_setting_choice(command)?;
        Some(self.configured_agent_choice(setting) == value)
    }

    pub(in crate::app) fn run_agent_setting_choice(
        &mut self,
        setting: AgentSetting,
        command: MenuCommand,
    ) {
        if self.run_terminal_setting_choice(setting, command) {
            return;
        }
        if command == MenuCommand::AgentModelsRetry {
            self.load_agent_models();
            self.open_agent_setting_choice(setting);
            return;
        }
        let Some((choice, value)) = self.agent_setting_choice(command) else {
            return;
        };
        if setting != choice {
            return;
        }
        let model = self.settings.agent.model.clone();
        let effort = self.settings.agent.effort.clone();
        let key = if setting == AgentSetting::Model {
            MODEL
        } else {
            EFFORT
        };
        let clear_effort = setting == AgentSetting::Model
            && model.as_deref() != value
            && self.catalog_model(value).is_some_and(|m| {
                effort
                    .as_deref()
                    .is_some_and(|effort| !m.efforts.iter().any(|v| v == effort))
            });
        let value = value.map(str::to_owned);
        let result = self.write_agent_setting(move |doc| {
            if doc.get(MODEL).and_then(Item::as_str) != model.as_deref()
                || doc.get(EFFORT).and_then(Item::as_str) != effort.as_deref()
            {
                return None;
            }
            if let Some(value) = value {
                if doc.get(key).and_then(Item::as_str) != Some(value.as_str()) {
                    replace_value(doc.as_table_mut(), key, toml_edit::value(value));
                }
            } else {
                doc.remove(key);
            }
            if clear_effort {
                doc.remove(EFFORT);
            }
            Some(())
        });
        self.settings.error = result
            .err()
            .map(|message| (Setting::Agent(setting), message));
        self.request_redraw();
    }
}
