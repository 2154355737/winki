//! MCP 列表和表单仅修改用户配置，不连接服务器或执行启动命令。

use toml_edit::{Array, Table};

use super::*;
use crate::layout::{McpField as F, McpForm};

const STDIO: &[F] = &[F::Program, F::Args, F::Cwd, F::EnvNames];
const HTTP: &[F] = &[F::Url, F::TokenEnv];

#[derive(Debug)]
pub(super) struct McpDraft {
    form: McpForm,
    original: BTreeMap<F, String>,
    fields: BTreeMap<F, String>,
}

fn key(field: F) -> Option<&'static str> {
    Some(match field {
        F::Program => "command",
        F::Args => "args",
        F::Cwd => "cwd",
        F::EnvNames => "env_vars",
        F::Url => "url",
        F::TokenEnv => "bearer_token_env_var",
        F::Name => return None,
    })
}

fn args_text(item: &Item) -> Option<String> {
    let args = item
        .as_array()?
        .iter()
        .map(|value| {
            let arg = value.as_str()?;
            Some(
                if arg.is_empty()
                    || arg
                        .chars()
                        .any(|c| c.is_whitespace() || matches!(c, '\'' | '"'))
                {
                    format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\""))
                } else {
                    arg.to_owned()
                },
            )
        })
        .collect::<Option<Vec<_>>>()?;
    Some(args.join(" "))
}

fn field_text(server: &dyn TableLike, field: F) -> Option<String> {
    let item = server.get(key(field)?)?;
    if field == F::Args {
        args_text(item)
    } else if field == F::EnvNames {
        let names = item
            .as_array()?
            .iter()
            .filter_map(toml_edit::Value::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        (!names.is_empty()).then_some(names)
    } else {
        item.as_str().map(str::to_owned)
    }
}

fn http_server(server: &dyn TableLike) -> bool {
    server.get("url").is_some_and(Item::is_str) && !server.contains_key("command")
}

impl McpDraft {
    fn new(target: Option<&'static str>, server: Option<&dyn TableLike>) -> Self {
        let http = server.is_some_and(http_server);
        let original = [STDIO, HTTP]
            .into_iter()
            .flatten()
            .filter_map(|&field| Some((field, field_text(server?, field)?)))
            .collect::<BTreeMap<_, _>>();
        Self {
            form: McpForm { target, http },
            fields: original.clone(),
            original,
        }
    }

    fn text(&self, field: F) -> &str {
        self.fields.get(&field).map_or("", String::as_str)
    }

    fn edited_fields(&self) -> Result<Vec<(F, Option<Item>)>, String> {
        let fields = if self.form.http { HTTP } else { STDIO };
        let mut updates = Vec::new();
        for &field in fields {
            let value = self.text(field);
            if self.form.target.is_some()
                && value == self.original.get(&field).map_or("", String::as_str)
            {
                continue;
            }
            let item = match field {
                F::Program if value.is_empty() || value.chars().any(char::is_control) => {
                    return Err(t!("settings-agent-mcp-command-required").to_owned());
                }
                F::Url if !valid_url(value) => {
                    return Err(t!("settings-agent-mcp-url-invalid").to_owned());
                }
                F::TokenEnv
                    if !value.is_empty() && !winc_config::RemoteHost::env_name_valid(value) =>
                {
                    return Err(t!("settings-agent-mcp-token-invalid").to_owned());
                }
                F::Args if !value.is_empty() => {
                    let args = winc_editor::format::split_arguments(value)?;
                    let array: Array = args.into_iter().collect();
                    Some(toml_edit::value(array))
                }
                F::EnvNames if !value.is_empty() => {
                    if !value
                        .split_whitespace()
                        .all(winc_config::RemoteHost::env_name_valid)
                    {
                        return Err(t!("settings-agent-mcp-env-invalid").to_owned());
                    }
                    let names: Array = value.split_whitespace().collect();
                    Some(toml_edit::value(names))
                }
                _ if value.is_empty() => None,
                _ => Some(toml_edit::value(value)),
            };
            updates.push((field, item));
        }
        Ok(updates)
    }
}

fn valid_url(text: &str) -> bool {
    text.strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .is_some_and(|host| !host.is_empty() && !host.contains('@'))
        && !text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
}

fn server_at<'a>(doc: &'a DocumentMut, id: &str) -> Option<&'a dyn TableLike> {
    table(table(doc.get("mcp_servers"))?.get(id))
}

impl App {
    pub(super) fn agent_mcp_text(&self, field: F) -> Option<&str> {
        self.settings
            .agent
            .mcp_draft
            .as_ref()?
            .fields
            .get(&field)
            .map(String::as_str)
    }

    pub(super) fn commit_mcp_field(&mut self, field: F, value: Option<String>) {
        if let Some(draft) = &mut self.settings.agent.mcp_draft {
            draft.fields.insert(field, value.unwrap_or_default());
        }
        self.settings_cancel_field();
    }

    pub(super) fn set_agent_mcp_http(&mut self, http: bool) {
        if let Some(draft) = &mut self.settings.agent.mcp_draft
            && draft.form.target.is_none()
        {
            draft.form.http = http;
            self.settings.listed.agent_mcp_form = Some(draft.form);
            self.request_redraw();
        }
    }

    pub(in crate::app::settings) fn agent_mcp_action(&mut self, action: AgentSetting) -> bool {
        use AgentSetting as A;
        match action {
            A::AddMcp => self.open_agent_mcp_form(None),
            A::McpEnabled(id) => self.open_agent_mcp_form(Some(id)),
            A::SaveMcp => self.save_agent_mcp_form(),
            A::CancelMcp => {
                let target = self
                    .settings
                    .agent
                    .mcp_draft
                    .as_ref()
                    .and_then(|draft| draft.form.target);
                self.close_agent_mcp_form(target);
            }
            A::RemoveMcp => self.confirm_remove_agent_mcp(),
            _ => return false,
        }
        true
    }

    fn open_agent_mcp_form(&mut self, target: Option<&'static str>) {
        self.settings_show_page(SettingsPage::Agent);
        if !self.settings.agent.loaded {
            self.load_agent_settings();
        }
        if self
            .settings
            .agent
            .mcp_draft
            .as_ref()
            .is_some_and(|draft| draft.form.target == target)
        {
            return self.focus_agent_mcp_form();
        }
        if self
            .settings
            .agent
            .mcp_draft
            .as_ref()
            .is_some_and(|draft| draft.fields != draft.original)
        {
            self.notify(NoticeKind::Info, t!("settings-agent-mcp-draft-open"));
            return;
        }
        let result = (|| {
            let path = self
                .settings
                .agent
                .path()
                .ok_or_else(|| t!("settings-agent-home-unavailable").to_owned())?;
            let text = read_text(&path).map_err(operation_error)?;
            let doc = text
                .parse::<DocumentMut>()
                .map_err(|_| t!("settings-agent-config-invalid").to_owned())?;
            let server = target
                .map(|id| {
                    server_at(&doc, id).ok_or_else(|| t!("settings-agent-config-stale").to_owned())
                })
                .transpose()?;
            Ok::<_, String>(McpDraft::new(target, server))
        })();
        match result {
            Ok(draft) => {
                self.settings.listed.agent_mcp_form = Some(draft.form);
                self.settings.agent.mcp_draft = Some(draft);
                self.focus_agent_mcp_form();
            }
            Err(message) => self.notify(NoticeKind::Error, message),
        }
    }

    fn focus_agent_mcp_form(&mut self) {
        let Some(form) = self.settings.listed.agent_mcp_form else {
            return;
        };
        let field = match (form.target, form.http) {
            (None, _) => F::Name,
            (Some(_), true) => F::Url,
            (Some(_), false) => F::Program,
        };
        self.settings_start_editing(Setting::Agent(AgentSetting::McpField(field)));
        self.settings_scroll_into_view();
    }

    fn close_agent_mcp_form(&mut self, target: Option<&'static str>) {
        self.settings_cancel_field();
        self.settings.agent.mcp_draft = None;
        self.settings.listed.agent_mcp_form = None;
        self.settings.selected =
            Setting::Agent(target.map_or(AgentSetting::AddMcp, AgentSetting::McpEnabled));
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    fn save_agent_mcp_form(&mut self) {
        self.settings_leave_field();
        let Some(draft) = self.settings.agent.mcp_draft.as_ref() else {
            return;
        };
        let target = draft.form.target;
        let http = draft.form.http;
        let name = draft.text(F::Name);
        let id = match target {
            Some(id) => id,
            None if !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) =>
            {
                kept(name)
            }
            None => return self.notify(NoticeKind::Error, t!("settings-agent-mcp-name-invalid")),
        };
        let updates = match draft.edited_fields() {
            Ok(updates) => updates,
            Err(error) => return self.notify(NoticeKind::Error, error),
        };
        let original = draft.original.clone();
        let result = self.write_agent_setting(move |doc| {
            if target.is_none() && doc.get("mcp_servers").is_none() {
                let mut parent = Table::new();
                parent.set_implicit(true);
                doc.insert("mcp_servers", Item::Table(parent));
            }
            let servers = doc.get_mut("mcp_servers")?.as_table_like_mut()?;
            if target.is_none() {
                if servers.contains_key(id) {
                    return None;
                }
                servers.insert(id, Item::Table(Table::new()));
            }
            let server = servers.get_mut(id)?.as_table_like_mut()?;
            // 其他进程改过字段时不覆盖；未暴露的字段和未修改的项目一律保留。
            if target.is_some()
                && (http_server(server) != http
                    || updates.iter().any(|(field, _)| {
                        field_text(server, *field).as_ref() != original.get(field)
                    }))
            {
                return None;
            }
            for (field, item) in updates {
                let key = key(field)?;
                if field == F::EnvNames {
                    let mut values = server
                        .get(key)
                        .and_then(Item::as_array)
                        .cloned()
                        .unwrap_or_default();
                    for i in (0..values.len()).rev() {
                        if values.get(i).is_some_and(toml_edit::Value::is_str) {
                            values.remove(i);
                        }
                    }
                    if let Some(ref names) = item {
                        for value in names.as_array()?.iter() {
                            values.push(value.clone());
                        }
                    }
                    if values.is_empty() {
                        server.remove(key);
                    } else {
                        replace_value(server, key, toml_edit::value(values));
                    }
                } else if let Some(item) = item {
                    replace_value(server, key, item);
                } else {
                    server.remove(key);
                }
            }
            Some(())
        });
        match result {
            Ok(()) => self.close_agent_mcp_form(Some(id)),
            Err(error) => self.notify(NoticeKind::Error, error),
        }
    }

    fn confirm_remove_agent_mcp(&mut self) {
        let Some(id) = self
            .settings
            .agent
            .mcp_draft
            .as_ref()
            .and_then(|d| d.form.target)
        else {
            return;
        };
        self.show_confirm(
            &t!("settings-agent-mcp-remove-title", name = id),
            "",
            t!("settings-agent-mcp-remove"),
            move |yes| yes.then_some(UserEvent::RemoveAgentMcp(id)),
        );
    }

    pub(in crate::app) fn remove_agent_mcp(&mut self, id: &'static str) {
        let result = self.write_agent_setting(|doc| {
            doc.get_mut("mcp_servers")?
                .as_table_like_mut()?
                .remove(id)?;
            Some(())
        });
        match result {
            Ok(()) => self.close_agent_mcp_form(None),
            Err(error) => self.notify(NoticeKind::Error, error),
        }
    }
}
