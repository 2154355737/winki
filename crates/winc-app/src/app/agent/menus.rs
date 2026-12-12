//! Agent 的快捷菜单、斜杠命令和权限确认。

use std::path::Path;

use winc_i18n::t;

use crate::app::input::context_menu::MenuTarget;
use crate::app::{AlertButton, AlertKey, App, Focus, MenuCommand, UserEvent};
use crate::field::TextField;

use super::{Control, ModelCatalog, Permission};

impl MenuCommand {
    pub(in crate::app) fn agent_permission(self) -> Option<Permission> {
        Some(match self {
            Self::AgentWorkspace => Permission::Workspace,
            Self::AgentReadOnly => Permission::ReadOnly,
            Self::AgentUnattendedWorkspace => Permission::UnattendedWorkspace,
            Self::AgentFullAccess => Permission::FullAccess,
            _ => return None,
        })
    }
}

impl App {
    pub(super) fn open_agent_menu(&mut self, control: Control) {
        let target = match control {
            Control::New => MenuTarget::AgentNew,
            Control::Quick => MenuTarget::AgentQuick,
            Control::Model => MenuTarget::AgentModel,
            Control::Permission => MenuTarget::AgentPermission,
            _ => return,
        };
        let Some(parts) = self.agent_parts() else {
            return;
        };
        let Some((_, rect)) = parts
            .controls
            .into_iter()
            .find(|(c, r)| *c == control && r.w > 0.0)
        else {
            return;
        };
        if control == Control::Model
            && matches!(
                self.agent.chat.session.preferences.catalog,
                ModelCatalog::Idle
            )
        {
            self.load_agent_models();
        }
        if control == Control::Quick {
            self.ensure_agent_resources();
        }
        self.open_context_menu(target, (rect.x, rect.y));
        if control == Control::New {
            self.align_popup(rect.x + 8.0, Some((rect.y, rect.bottom())));
        }
    }

    pub(super) fn refresh_agent_model_menu(&mut self) {
        match self.overlays.context_menu.as_ref().map(|m| &m.target) {
            Some(MenuTarget::AgentModel) => self.open_agent_menu(Control::Model),
            Some(MenuTarget::AgentSettingChoice(setting)) => {
                self.open_agent_setting_choice(*setting);
            }
            _ => {}
        }
    }

    pub(in crate::app) fn agent_slash_query(&self) -> Option<&str> {
        if self.focus != Focus::Agent
            || self.agent.focus != Control::Input
            || self.agent.sessions.blocks_chat()
        {
            return None;
        }
        let query = self.agent.chat.draft.text().strip_prefix('/')?;
        query
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            .then_some(query)
    }

    pub(in crate::app) fn sync_agent_slash(&mut self) {
        let Some(query) = self.agent_slash_query() else {
            self.settle_agent_slash();
            return;
        };
        let select_first = !query.is_empty();
        let Some(parts) = self.agent_parts() else {
            return;
        };
        self.ensure_agent_resources();
        self.open_context_menu(MenuTarget::AgentSlash, (parts.composer.x, parts.composer.y));
        if select_first {
            self.highlight_first_popup_item();
        }
    }

    pub(super) fn has_agent_menu(&self, test: impl FnOnce(&MenuTarget) -> bool) -> bool {
        self.overlays
            .context_menu
            .as_ref()
            .is_some_and(|menu| test(&menu.target))
    }

    pub(in crate::app) fn settle_agent_slash(&mut self) {
        if self.has_agent_menu(|target| *target == MenuTarget::AgentSlash)
            && self.agent_slash_query().is_none()
        {
            self.dismiss_popup();
        }
    }

    pub(super) fn dismiss_agent_menu(&mut self) {
        if self.has_agent_menu(|target| {
            matches!(
                target,
                MenuTarget::AgentNew
                    | MenuTarget::AgentQuick
                    | MenuTarget::AgentSlash
                    | MenuTarget::AgentModel
                    | MenuTarget::AgentSettingChoice(_)
                    | MenuTarget::AgentPermission
            )
        }) {
            self.dismiss_popup();
        }
    }

    pub(in crate::app) fn run_agent_menu(&mut self, command: MenuCommand, slash: bool) {
        let new_chat = matches!(
            command,
            MenuCommand::AgentNewChat
                | MenuCommand::AgentNewLocalChat
                | MenuCommand::AgentNewWorktreeChat
        );
        let resource = command == MenuCommand::AgentSpawn
            || matches!(
                command,
                MenuCommand::AgentUseSkill(_) | MenuCommand::AgentUseMcp(_)
            );
        if (self.agent.chat.subagent_parent.is_some() && !new_chat)
            || (command == MenuCommand::AgentSpawn && !self.subagents_enabled())
            || (!new_chat && !resource && self.agent.chat.busy())
            || self.agent.sessions.blocks_chat()
            || self.agent_root().is_none()
            || self.agent_parts().is_none()
        {
            return;
        }
        if slash {
            if self.agent_slash_query().is_none() || !self.ime.field_preedit.is_empty() {
                return;
            }
            if command == MenuCommand::AgentCompact && !self.agent.chat.session.can_compact() {
                return;
            }
            self.agent.chat.draft = TextField::multiline();
        }
        if command == MenuCommand::AgentSpawn {
            if self.agent.chat.subagent_parent.is_some() {
                return;
            }
            let draft = self.agent.chat.draft.text();
            let instruction = t!("agent-subagent-spawn-instruction");
            self.agent.chat.draft.set_text(&if draft.is_empty() {
                instruction.to_owned()
            } else {
                format!("{draft}\n\n{instruction}")
            });
            self.focus_agent(Control::Input);
            self.request_redraw();
            return;
        }
        if resource {
            let (name, path) = match command {
                MenuCommand::AgentUseSkill(skill) => {
                    let name = self
                        .settings
                        .listed
                        .agent_skill_names
                        .get(&skill)
                        .map_or(skill.label(), String::as_str)
                        .to_owned();
                    let crate::layout::AgentSkill::Path(path) = skill else {
                        return;
                    };
                    (name, path.replace('\\', "/"))
                }
                MenuCommand::AgentUseMcp(name) => (name.to_owned(), format!("mcp://{name}")),
                _ => unreachable!(),
            };
            self.agent.chat.draft.insert(&format!(
                "{}${name} ",
                if self.agent.chat.draft.text().is_empty() {
                    ""
                } else {
                    " "
                }
            ));
            if !self
                .agent
                .chat
                .references
                .iter()
                .any(|entry| entry.0 == name && entry.1 == path)
            {
                self.agent.chat.references.push((name, path));
            }
            self.focus_agent(Control::Input);
            self.request_redraw();
            return;
        }
        if let Some(permission) = command.agent_permission() {
            if permission == Permission::FullAccess {
                if self.agent.chat.session.preferences.permission != permission {
                    self.confirm_agent_full_access();
                }
            } else {
                self.agent.chat.session.preferences.permission = permission;
            }
            self.request_redraw();
            return;
        }
        match command {
            MenuCommand::AgentNewChat | MenuCommand::AgentNewLocalChat => {
                self.new_agent_chat();
                self.focus_agent(Control::Input);
            }
            MenuCommand::AgentNewWorktreeChat => self.new_agent_worktree_chat(),
            MenuCommand::AgentOpenWorktree => {
                if let Some(path) = self.agent.chat.worktree.clone() {
                    self.open_in_new_window(&path);
                }
            }
            MenuCommand::AgentCompact => {
                if let Some(message) = self.agent.chat.session.compact() {
                    self.focus_agent(Control::Input);
                    self.agent.chat.from_end = 0.0;
                    self.send_to_codex(message);
                }
            }
            MenuCommand::AgentPickModel => {
                self.focus_agent(Control::Model);
                self.open_agent_menu(Control::Model);
            }
            MenuCommand::AgentPickPermission => {
                self.focus_agent(Control::Permission);
                self.open_agent_menu(Control::Permission);
            }
            MenuCommand::AgentContextStatus => {
                self.focus_agent(Control::Usage);
                self.agent.usage_open = true;
            }
            MenuCommand::AgentModel(_) | MenuCommand::AgentEffort(..) => {
                self.select_agent_model(command)
            }
            MenuCommand::AgentModelsRetry => {
                self.load_agent_models();
                self.open_agent_menu(Control::Model);
            }
            _ => return,
        }
        self.request_redraw();
    }

    fn select_agent_model(&mut self, command: MenuCommand) {
        let session = &self.agent.chat.session;
        let preferences = &session.preferences;
        let (index, effort) = match command {
            MenuCommand::AgentModel(index) => (index, None),
            MenuCommand::AgentEffort(index, effort) => (Some(index), Some(effort)),
            _ => return,
        };
        let model = match index {
            Some(index) => {
                let Some(model) = preferences.models.get(index) else {
                    return;
                };
                Some(model)
            }
            None => None,
        };
        let selected_effort = match effort {
            Some(index) => {
                let Some(effort) = model.and_then(|model| model.efforts.get(index)) else {
                    return;
                };
                Some(effort.clone())
            }
            None => None,
        };
        let target = model.map(|model| model.id.clone());
        let effective = target.as_deref().or(preferences.default_model.as_deref());
        if session.has_conversation()
            && effective != preferences.model_id()
            && let Some(thread) = session.thread_id().map(str::to_owned)
        {
            let label = model.map_or(t!("agent-model-default"), |model| model.label.as_str());
            let title = t!("agent-model-switch-confirm", model = label);
            let generation = self.agent.generation;
            let tab = self.agent.sessions.active_tab();
            self.show_alert(
                &title,
                t!("agent-model-switch-warning"),
                vec![
                    AlertButton::cancel(t!("common-cancel")),
                    AlertButton {
                        key: Some(AlertKey::Command('s')),
                        ..AlertButton::new(t!("agent-model-switch")).mnemonic('s')
                    },
                ],
                None,
                move |choice, _| {
                    (choice == 1).then(|| {
                        UserEvent::AgentModelConfirmed(
                            generation,
                            tab,
                            thread.clone(),
                            target.clone(),
                            selected_effort.clone(),
                        )
                    })
                },
            );
        } else {
            self.apply_agent_model_choice(target.as_deref(), selected_effort.as_deref());
        }
    }

    fn apply_agent_model_choice(&mut self, model: Option<&str>, effort: Option<&str>) {
        let preferences = &mut self.agent.chat.session.preferences;
        let index = match model {
            Some(id) => {
                let Some(index) = preferences.models.iter().position(|model| model.id == id) else {
                    return;
                };
                Some(index)
            }
            None => None,
        };
        if let (Some(index), Some(effort)) = (index, effort) {
            let Some(effort) = preferences.models[index]
                .efforts
                .iter()
                .position(|value| value == effort)
            else {
                return;
            };
            preferences.select_effort(index, effort);
        } else {
            preferences.select_model(index);
        }
    }

    pub(in crate::app) fn agent_model_confirmed(
        &mut self,
        generation: u64,
        tab: u64,
        thread: &str,
        model: Option<&str>,
        effort: Option<&str>,
    ) {
        if generation == self.agent.generation
            && tab == self.agent.sessions.active_tab()
            && self.agent.chat.session.thread_id() == Some(thread)
            && self.agent_enabled()
            && self.agent.open
            && self.agent_control_enabled(Control::Model)
        {
            self.apply_agent_model_choice(model, effort);
            self.request_redraw();
        }
    }

    fn confirm_agent_full_access(&mut self) {
        let Some(root) = self.agent_chat_root().map(Path::to_path_buf) else {
            return;
        };
        let tab = self.agent.sessions.active_tab();
        let generation = self.agent.generation;
        self.show_alert(
            t!("agent-permission-full-access-confirm"),
            t!("agent-permission-full-access-warning"),
            vec![
                AlertButton::cancel(t!("common-cancel")),
                AlertButton {
                    key: Some(AlertKey::Command('a')),
                    ..AlertButton::destructive(t!("agent-permission-full-access-enable"))
                        .mnemonic('a')
                },
            ],
            None,
            move |choice, _| {
                (choice == 1)
                    .then(|| UserEvent::AgentFullAccessConfirmed(generation, tab, root.clone()))
            },
        );
    }

    pub(in crate::app) fn agent_full_access_confirmed(
        &mut self,
        generation: u64,
        tab: u64,
        root: &Path,
    ) {
        if generation == self.agent.generation
            && self.agent.sessions.active_tab() == tab
            && self.agent_enabled()
            && self.agent.open
            && self.agent_chat_root() == Some(root)
            && self.agent_control_enabled(Control::Permission)
        {
            self.agent.chat.session.preferences.permission = Permission::FullAccess;
            self.request_redraw();
        }
    }
}
