//! 技能清单来自本地 SKILL.md；开关只改 Codex 的用户覆盖规则。

use std::collections::BTreeSet;
use std::io::Read as _;
use toml_edit::{Array, ArrayOfTables, InlineTable, Table, Value};

use super::*;

fn selector(entry: &dyn TableLike) -> Option<AgentSkill> {
    match (entry.get("name"), entry.get("path")) {
        (Some(name), None) => Some(AgentSkill::Name(kept(
            name.as_str().filter(|name| !name.is_empty())?,
        ))),
        (None, Some(path)) if Path::new(path.as_str()?).is_absolute() => {
            Some(AgentSkill::Path(kept(path.as_str()?)))
        }
        _ => None,
    }
}

fn rules(doc: &DocumentMut) -> impl Iterator<Item = (usize, &dyn TableLike)> {
    let entries = table(doc.get("skills")).and_then(|s| s.get("config"));
    entries.into_iter().flat_map(|entries| {
        entries
            .as_array_of_tables()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, t)| (i, t as &dyn TableLike))
            .chain(
                entries
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .filter_map(|(i, v)| v.as_inline_table().map(|t| (i, t as &dyn TableLike))),
            )
    })
}

fn matches_skill(rule: AgentSkill, key: AgentSkill, name: Option<&str>) -> bool {
    match rule {
        AgentSkill::Name(value) => rule == key || name == Some(value),
        AgentSkill::Path(value) => {
            let AgentSkill::Path(path) = key else {
                return false;
            };
            Path::new(path) == Path::new(value)
        }
    }
}

fn entries_mut(doc: &mut DocumentMut, create: bool) -> Option<&mut Item> {
    if create && doc.get("skills").is_none() {
        let mut parent = Table::new();
        parent.set_implicit(true);
        doc.insert("skills", Item::Table(parent));
    }
    let parent = doc.get_mut("skills")?;
    let inline = parent.is_inline_table();
    let parent = parent.as_table_like_mut()?;
    if create && !parent.contains_key("config") {
        parent.insert(
            "config",
            if inline {
                toml_edit::value(Array::new())
            } else {
                Item::ArrayOfTables(ArrayOfTables::new())
            },
        );
    }
    parent.get_mut("config")
}

fn set_rule(
    doc: &mut DocumentMut,
    skill: AgentSkill,
    name: Option<&str>,
    enabled: bool,
    create_only: bool,
) -> Option<()> {
    let last = rules(doc)
        .filter_map(|(i, row)| {
            let key = selector(row)?;
            matches_skill(key, skill, name).then_some((i, key))
        })
        .last();
    if create_only && last.is_some() {
        return None;
    }
    let entries = entries_mut(doc, true)?;
    if let Some((i, key)) = last.filter(|(_, key)| matches_skill(*key, skill, None)) {
        let row: &mut dyn TableLike = if let Some(tables) = entries.as_array_of_tables_mut() {
            tables.get_mut(i)?
        } else {
            entries.as_array_mut()?.get_mut(i)?.as_inline_table_mut()?
        };
        debug_assert!(matches_skill(key, skill, None));
        replace_value(row, "enabled", toml_edit::value(enabled));
    } else {
        let (key, value) = match skill {
            AgentSkill::Name(name) => ("name", name),
            AgentSkill::Path(path) => ("path", path),
        };
        if let Some(tables) = entries.as_array_of_tables_mut() {
            let mut row = Table::new();
            row.insert(key, toml_edit::value(value));
            row.insert("enabled", toml_edit::value(enabled));
            tables.push(row);
        } else {
            let mut row = InlineTable::new();
            row.insert(key, Value::from(value));
            row.insert("enabled", Value::from(enabled));
            entries.as_array_mut()?.push(Value::InlineTable(row));
        }
    }
    Some(())
}

impl AgentSettings {
    pub(super) fn update_skills(&mut self, doc: Option<&DocumentMut>) {
        let entries: Vec<_> = doc
            .into_iter()
            .flat_map(rules)
            .filter_map(|(_, row)| Some((selector(row)?, row.get("enabled")?.as_bool()?)))
            .collect();
        let mut skills: BTreeMap<_, _> = entries.iter().copied().collect();
        self.skill_overrides.clear();
        for (&key, name) in &self.installed {
            let has_override = entries
                .iter()
                .any(|&(rule, _)| matches_skill(rule, key, None));
            skills.retain(|&rule, _| rule == key || !matches_skill(rule, key, None));
            let enabled = entries
                .iter()
                .rev()
                .find_map(|&(rule, enabled)| {
                    matches_skill(rule, key, Some(name)).then_some(enabled)
                })
                .unwrap_or(true);
            skills.insert(key, enabled);
            if has_override {
                self.skill_overrides.push(key);
            }
        }
        self.skill_overrides.extend(
            skills
                .keys()
                .filter(|key| !self.installed.contains_key(key)),
        );
        self.skills = skills;
    }
}

pub(super) fn discover(
    user: Option<&Path>,
    workspace: Option<&Path>,
    home: Option<&Path>,
) -> BTreeMap<AgentSkill, String> {
    let mut roots = Vec::new();
    if let Some(home) = home {
        roots.push(home.join("skills"));
    }
    if let Some(user) = user {
        roots.push(user.join(".agents/skills"));
    }
    if let Some(workspace) = workspace {
        let repo = workspace
            .ancestors()
            .find(|dir| dir.join(".git").exists())
            .unwrap_or(workspace);
        for dir in workspace.ancestors() {
            roots.push(dir.join(".agents/skills"));
            if dir == repo {
                break;
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut skills = BTreeMap::new();
    // 不跟随递归链接环路；也给异常大的非技能目录设一个扫描上限。
    for _ in 0..2048 {
        let Some(dir) = roots.pop() else { break };
        let Ok(dir) = winc_config::files::canonicalize(&dir) else {
            continue;
        };
        if !seen.insert(dir.clone()) {
            continue;
        }
        let file = dir.join("SKILL.md");
        if file.is_file() {
            if let Some(path) = file.to_str() {
                let key = AgentSkill::Path(kept(path));
                skills.insert(
                    key,
                    skill_name(&file).unwrap_or_else(|| key.label().to_owned()),
                );
            }
            continue;
        }
        if let Ok(children) = std::fs::read_dir(dir) {
            roots.extend(children.flatten().filter_map(|child| {
                let kind = child.file_type().ok()?;
                (kind.is_dir() || kind.is_symlink() && child.path().is_dir()).then(|| child.path())
            }));
        }
    }
    skills
}

fn skill_name(path: &Path) -> Option<String> {
    let mut header = String::new();
    // 只需要 front matter 的第一个字段；不读取技能指令的其余内容。
    std::fs::File::open(path)
        .ok()?
        .take(8192)
        .read_to_string(&mut header)
        .ok()?;
    let mut lines = header.trim_start_matches('\u{feff}').lines();
    if lines.next()? != "---" {
        return None;
    }
    lines
        .take_while(|line| line.trim_end() != "---")
        .find_map(|line| line.strip_prefix("name:"))
        .map(|name| name.trim().trim_matches(['"', '\'']).to_owned())
        .filter(|name| !name.is_empty())
}

impl App {
    pub(in crate::app) fn agent_skill_resets(&self) -> impl Iterator<Item = Setting> + use<> {
        self.settings
            .agent
            .skill_overrides
            .clone()
            .into_iter()
            .map(|skill| Setting::Agent(AgentSetting::SkillEnabled(skill)))
    }

    pub(super) fn set_agent_skill(&mut self, skill: AgentSkill, enabled: bool) {
        let name = self.settings.agent.installed.get(&skill).cloned();
        if let Err(message) = self
            .write_agent_setting(move |doc| set_rule(doc, skill, name.as_deref(), enabled, false))
        {
            self.notify(NoticeKind::Error, message);
        }
    }

    pub(in crate::app::settings) fn reset_agent_skill(&mut self, skill: AgentSkill) {
        self.settings_leave_field();
        let result = self.write_agent_setting(|doc| {
            let indices: Vec<_> = rules(doc)
                .filter_map(|(i, row)| matches_skill(selector(row)?, skill, None).then_some(i))
                .collect();
            if indices.is_empty() {
                return Some(());
            }
            let entries = entries_mut(doc, false)?;
            for i in indices.into_iter().rev() {
                if let Some(tables) = entries.as_array_of_tables_mut() {
                    tables.remove(i);
                } else {
                    entries.as_array_mut()?.remove(i);
                }
            }
            Some(())
        });
        match result {
            Ok(()) => {
                if !self.settings.agent.skills.contains_key(&skill) {
                    self.settings.selected = Setting::Agent(AgentSetting::AddSkill);
                }
                self.settings_scroll_into_view();
            }
            Err(message) => self.notify(NoticeKind::Error, message),
        }
    }

    pub(super) fn add_agent_skill(&mut self, value: Option<String>) {
        let Some(value) = value else {
            return self.settings_cancel_field();
        };
        let setting = Setting::Agent(AgentSetting::AddSkill);
        let skill = if Path::new(&value).is_absolute()
            && Path::new(&value)
                .file_name()
                .is_some_and(|name| name == "SKILL.md")
        {
            Some(AgentSkill::Path(kept(&value)))
        } else if !value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | ':'))
        {
            Some(AgentSkill::Name(kept(&value)))
        } else {
            None
        };
        let result = if let Some(skill) = skill {
            self.write_agent_setting(|doc| set_rule(doc, skill, None, true, true))
        } else {
            Err(t!("settings-agent-skill-invalid").to_owned())
        };
        match (result, skill) {
            (Ok(()), Some(skill)) => {
                self.settings_cancel_field();
                self.settings.selected = Setting::Agent(AgentSetting::SkillEnabled(skill));
                self.settings_scroll_into_view();
            }
            (Err(message), _) => {
                self.settings.error = Some((setting, message));
                self.request_redraw();
            }
            _ => {}
        }
    }
}
