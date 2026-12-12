//! Codex 用户配置与设置页之间的连接。读取配置不启动 Codex，也不读取凭据文件。

mod mcp;
mod models;
mod skills;
mod subagents;
mod terminal;

use std::collections::BTreeMap;
use std::io;

use toml_edit::{DocumentMut, ImDocument, Item, TableLike};

use super::*;
use crate::layout::{AgentFile, AgentSetting, AgentSkill, kept};

#[derive(Debug, Default)]
pub(super) struct AgentSettings {
    pub(super) loaded: bool,
    unreadable: bool,
    home: Option<PathBuf>,
    user: Option<PathBuf>,
    workspace: Option<PathBuf>,
    model: Option<String>,
    effort: Option<String>,
    subagents: BTreeMap<&'static str, String>,
    roles: BTreeMap<&'static str, (String, String)>,
    mcp: BTreeMap<&'static str, bool>,
    mcp_draft: Option<mcp::McpDraft>,
    skills: BTreeMap<AgentSkill, bool>,
    installed: BTreeMap<AgentSkill, String>,
    skill_overrides: Vec<AgentSkill>,
}

fn read_text(path: &Path) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && std::fs::symlink_metadata(path)
                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            Ok(String::new())
        }
        result => result,
    }
}

fn table(item: Option<&Item>) -> Option<&dyn TableLike> {
    item?.as_table_like()
}

fn replace_value(table: &mut dyn TableLike, key: &str, mut value: Item) {
    if let (Some(old), Some(new)) = (
        table.get(key).and_then(Item::as_value),
        value.as_value_mut(),
    ) {
        *new.decor_mut() = old.decor().clone();
    }
    table.insert(key, value);
}

impl AgentSettings {
    fn update(&mut self, doc: Option<&DocumentMut>) {
        let text = |key| {
            doc.and_then(|doc| doc.get(key))
                .and_then(Item::as_str)
                .map(str::to_owned)
        };
        self.model = text("model");
        self.effort = text("model_reasoning_effort");
        self.mcp = doc
            .and_then(|doc| table(doc.get("mcp_servers")))
            .into_iter()
            .flat_map(TableLike::iter)
            .filter_map(|(id, item)| {
                let server = item.as_table_like()?;
                let enabled = match server.get("enabled") {
                    Some(value) => value.as_bool()?,
                    None => true,
                };
                Some((kept(id), enabled))
            })
            .collect();
        self.update_skills(doc);
        self.update_subagents(doc);
    }

    fn path(&self) -> Option<PathBuf> {
        self.home.as_ref().map(|home| home.join("config.toml"))
    }
}

impl App {
    pub(in crate::app) fn ensure_agent_resources(&mut self) {
        if !self.settings.agent.loaded {
            self.load_agent_settings();
        } else if self.settings.agent.workspace.as_deref() != self.agent_root() {
            self.refresh_agent_settings(
                self.settings.agent.home.clone(),
                self.settings.agent.user.clone(),
            );
        }
    }

    pub(in crate::app) fn agent_resource_entries(
        &self,
        query: &str,
    ) -> Vec<crate::app::input::context_menu::MenuEntry> {
        use crate::app::MenuCommand;
        use crate::app::input::context_menu::MenuEntry;
        let resources = &self.settings.agent;
        let skills: Vec<_> = resources
            .installed
            .iter()
            .filter(|(skill, name)| {
                resources.skills.get(skill) == Some(&true)
                    && ("skills".starts_with(query) || name.to_lowercase().contains(query))
            })
            .map(|(&skill, _)| MenuEntry::Item(MenuCommand::AgentUseSkill(skill), true))
            .collect();
        let servers: Vec<_> = resources
            .mcp
            .iter()
            .filter(|(name, _)| "mcp".starts_with(query) || name.to_lowercase().contains(query))
            .map(|(&name, &enabled)| MenuEntry::Item(MenuCommand::AgentUseMcp(name), enabled))
            .collect();
        // Keep resources alongside commands: choosing one never opens a second menu.
        servers.into_iter().chain(skills).collect()
    }

    pub(in crate::app) fn load_agent_settings(&mut self) {
        let shell = self.format.formatter.shell();
        if !shell.is_ready() {
            return;
        }
        let user = shell
            .env_now(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let home = match shell
            .env_now("CODEX_HOME")
            .filter(|value| !value.is_empty())
        {
            Some(path) => Some(PathBuf::from(path)).filter(|path| path.is_absolute()),
            None => user.as_ref().map(|path| path.join(".codex")),
        };
        self.refresh_agent_settings(home, user);
    }

    pub(in crate::app) fn refresh_agent_settings(
        &mut self,
        home: Option<PathBuf>,
        user: Option<PathBuf>,
    ) {
        self.settings.agent.home = home;
        self.settings.agent.user = user;
        self.settings.agent.loaded = true;
        self.settings.agent.workspace = self.agent_root().map(Path::to_path_buf);
        self.settings.agent.installed = skills::discover(
            self.settings.agent.user.as_deref(),
            self.agent_root(),
            self.settings.agent.home.as_deref(),
        );
        let doc = self
            .settings
            .agent
            .path()
            .and_then(|path| read_text(&path).ok())
            .and_then(|text| text.parse::<DocumentMut>().ok());
        self.update_agent_rows(doc.as_ref());
    }

    fn update_agent_rows(&mut self, doc: Option<&DocumentMut>) {
        self.settings.agent.unreadable = doc.is_none();
        self.settings.agent.update(doc);
        self.settings.listed.agent_roles = self.settings.agent.roles.keys().copied().collect();
        self.settings.listed.agent_mcp = self.settings.agent.mcp.keys().copied().collect();
        let installed = &self.settings.agent.installed;
        let mut keys: Vec<_> = self.settings.agent.skills.keys().copied().collect();
        keys.sort_by_key(|k| {
            (
                !installed.contains_key(k),
                installed.get(k).map_or_else(|| k.label(), String::as_str),
                *k,
            )
        });
        self.settings.listed.agent_skills = keys;
        self.settings.listed.agent_skill_names = installed.clone();
        self.settings.listed.agent_workspace = self.agent_root().is_some();
        self.settings
            .changed
            .retain(|s| !matches!(s, Setting::Agent(AgentSetting::SkillEnabled(_))));
        self.settings.changed.extend(self.agent_skill_resets());
        self.request_redraw();
    }

    pub(crate) fn agent_setting_text(&self, setting: AgentSetting) -> Option<&str> {
        match setting {
            AgentSetting::McpField(field) => self.agent_mcp_text(field),
            _ => self.subagent_setting_text(setting),
        }
    }

    pub(crate) fn agent_setting_placeholder(&self, setting: AgentSetting) -> &'static str {
        if matches!(
            setting,
            AgentSetting::SubagentsThreads
                | AgentSetting::SubagentsDepth
                | AgentSetting::SubagentsModel
                | AgentSetting::SubagentsEffort
        ) {
            return t!("settings-agent-inherit");
        }
        if setting == AgentSetting::AddAgentRole {
            return "reviewer";
        }
        if setting == AgentSetting::AddSkill {
            return t!("settings-agent-skill-selector");
        }
        ""
    }

    pub(super) fn agent_setting_on(&self, setting: AgentSetting) -> bool {
        let loaded = &self.settings.agent;
        match setting {
            AgentSetting::SubagentsEnabled => Some(
                loaded.subagents.get("enabled").is_none_or(|v| v == "true")
                    || loaded.subagents.get("v2").is_some_and(|v| v == "true"),
            ),
            AgentSetting::SubagentsV2 => {
                Some(loaded.subagents.get("v2").is_some_and(|v| v == "true"))
            }
            AgentSetting::SubagentsInterruptMessage => Some(
                loaded
                    .subagents
                    .get("interrupt_message")
                    .is_none_or(|v| v == "true"),
            ),
            AgentSetting::Outline => Some(self.config.agent_outline != Some(false)),
            AgentSetting::OutlinePinned => self.config.agent_outline_pinned,
            AgentSetting::TerminalAutoClose => self.config.agent_terminal_auto_close,
            AgentSetting::TerminalReuse => self.config.agent_terminal_reuse,
            AgentSetting::McpEnabled(id) => loaded.mcp.get(id).copied(),
            AgentSetting::SkillEnabled(skill) => loaded.skills.get(&skill).copied(),
            AgentSetting::McpHttp => self.settings.listed.agent_mcp_form.map(|form| form.http),
            _ => None,
        }
        .unwrap_or(false)
    }

    fn write_agent_setting(
        &mut self,
        edit: impl FnOnce(&mut DocumentMut) -> Option<()>,
    ) -> Result<(), String> {
        if !self.settings.agent.loaded {
            self.load_agent_settings();
        }
        let path = self
            .settings
            .agent
            .path()
            .ok_or_else(|| t!("settings-agent-home-unavailable").to_owned())?;
        let normalized = self.editor.document_path(&path);
        if self
            .editor
            .documents
            .iter()
            .any(|doc| doc.path.as_deref() == Some(normalized.as_path()) && doc.is_dirty())
        {
            return Err(t!("settings-agent-config-unsaved").to_owned());
        }
        let old = read_text(&path).map_err(operation_error)?;
        let mut doc = old
            .parse::<DocumentMut>()
            .map_err(|_| t!("settings-agent-config-invalid").to_owned())?;
        if edit(&mut doc).is_none() {
            self.update_agent_rows(Some(&doc));
            return Err(t!("settings-agent-config-stale").to_owned());
        }
        let mut text = doc.to_string();
        // TOML 序列化会生成 LF；保留 Windows 配置文件原本一致的 CRLF 行尾。
        if old.contains("\r\n")
            && old
                .split_inclusive('\n')
                .all(|line| !line.ends_with('\n') || line.ends_with("\r\n"))
        {
            text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        if text != old {
            if read_text(&path).map_err(operation_error)? != old {
                return Err(t!("settings-agent-config-stale").to_owned());
            }
            winc_config::files::write_private(&path, &text).map_err(operation_error)?;
            if self.agent_server_running() {
                self.notify(NoticeKind::Info, t!("settings-agent-config-saved-live"));
            }
        }
        self.update_agent_rows(Some(&doc));
        Ok(())
    }

    pub(super) fn commit_agent_text(&mut self, setting: AgentSetting, value: Option<String>) {
        match setting {
            AgentSetting::McpField(field) => self.commit_mcp_field(field, value),
            AgentSetting::AddSkill => self.add_agent_skill(value),
            _ => {
                self.commit_subagent_text(setting, value);
            }
        }
    }

    pub(super) fn move_agent_switch(&mut self, setting: AgentSetting, enabled: bool) {
        match setting {
            AgentSetting::Outline => self.config.agent_outline = Some(enabled),
            AgentSetting::OutlinePinned => self.config.agent_outline_pinned = Some(enabled),
            AgentSetting::TerminalAutoClose => {
                self.config.agent_terminal_auto_close = Some(enabled)
            }
            AgentSetting::TerminalReuse => self.config.agent_terminal_reuse = Some(enabled),
            _ => return self.move_codex_switch(setting, enabled),
        }
        self.save_config();
        self.request_redraw();
    }

    fn move_codex_switch(&mut self, setting: AgentSetting, enabled: bool) {
        if self.move_subagent_switch(setting, enabled) {
            return;
        }
        if setting == AgentSetting::McpHttp {
            self.set_agent_mcp_http(enabled);
            return;
        }
        if let AgentSetting::SkillEnabled(skill) = setting {
            self.set_agent_skill(skill, enabled);
            return;
        }
        let result = self.write_agent_setting(move |doc| {
            match setting {
                AgentSetting::McpEnabled(id) => {
                    let server = doc
                        .get_mut("mcp_servers")?
                        .as_table_like_mut()?
                        .get_mut(id)?
                        .as_table_like_mut()?;
                    replace_value(server, "enabled", toml_edit::value(enabled));
                }
                _ => return None,
            }
            Some(())
        });
        if let Err(message) = result {
            self.notify(NoticeKind::Error, message);
        }
    }

    pub(super) fn open_agent_setting_file(&mut self, file: AgentFile) {
        if !self.settings.agent.loaded {
            self.load_agent_settings();
        }
        let Some(target) = agent_target(&self.settings.agent, self.agent_root(), file) else {
            self.notify(NoticeKind::Error, t!("settings-agent-home-unavailable"));
            return;
        };
        match target {
            Target::File(path, section) => {
                if path.is_dir() {
                    self.notify(
                        NoticeKind::Error,
                        operation_error(io::Error::from(io::ErrorKind::IsADirectory)),
                    );
                    return;
                }
                let line = section.and_then(|key| section_line(&path, key));
                self.close_settings();
                self.open_path_or_new(&path);
                if let Some(line) = line {
                    self.jump_to_target(winc_editor::goto::TargetPos::line(line));
                }
            }
            Target::Folder(path) => {
                if let Err(error) = std::fs::create_dir_all(&path)
                    .and_then(|()| crate::system::open_with_default_app(&path))
                {
                    self.notify(NoticeKind::Error, operation_error(error));
                }
            }
        }
    }
}

enum Target {
    File(PathBuf, Option<&'static str>),
    Folder(PathBuf),
}

fn operation_error(error: io::Error) -> String {
    t!("settings-agent-config-error", detail = error.to_string())
}

fn instructions(root: &Path) -> PathBuf {
    let entry = root.join("AGENTS.override.md");
    if std::fs::metadata(&entry).is_ok_and(|meta| meta.is_file() && meta.len() > 0) {
        entry
    } else {
        root.join("AGENTS.md")
    }
}

fn agent_target(state: &AgentSettings, root: Option<&Path>, file: AgentFile) -> Option<Target> {
    use AgentFile as F;
    let (path, section) = match file {
        F::UserSkills => return Some(Target::Folder(state.user.as_ref()?.join(".agents/skills"))),
        F::WorkspaceSkills => return Some(Target::Folder(root?.join(".agents/skills"))),
        F::UserConfig => (state.path()?, None),
        F::WorkspaceConfig => (root?.join(".codex/config.toml"), None),
        F::Subagents => (state.path()?, Some("agents")),
        F::Plugins => (state.path()?, Some("plugins")),
        F::UserPrompt => (instructions(state.home.as_deref()?), None),
        F::WorkspacePrompt => (instructions(root?), None),
        F::UserRules => (state.home.as_ref()?.join("rules/default.rules"), None),
        F::WorkspaceRules => (root?.join(".codex/rules/default.rules"), None),
    };
    Some(Target::File(path, section))
}

fn section_line(path: &Path, key: &str) -> Option<i64> {
    fn first_span(item: &Item) -> Option<usize> {
        item.span().map(|range| range.start).or_else(|| {
            item.as_table_like()?
                .iter()
                .filter_map(|(_, item)| first_span(item))
                .min()
        })
    }
    let text = read_text(path).ok()?;
    let parsed = ImDocument::parse(text.as_str()).ok()?;
    let start = first_span(parsed.get(key)?)?;
    Some(i64::try_from(text[..start].bytes().filter(|&b| b == b'\n').count()).ok()? + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_settings_section_links_handle_implicit_tables_and_comments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            concat!(
                "# [mcp_servers]\nmodel = 'fixture'\n\n",
                "[mcp_servers.first]\ncommand = 'not-run'\n\n",
                "[[skills.config]]\nname = 'review'\nenabled = true\n",
            ),
        )
        .unwrap();
        assert_eq!(section_line(&path, "mcp_servers"), Some(4));
        assert_eq!(section_line(&path, "skills"), Some(7));
        assert_eq!(section_line(&path, "plugins"), None);
    }
}
