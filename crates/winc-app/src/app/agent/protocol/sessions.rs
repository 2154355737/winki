//! Listing and reopening persisted App Server threads; no separate history store.

use super::*;
use std::path::PathBuf;

const PAGE_SIZE: f64 = 40.0;

/// 服务端保存的会话名；草稿和消息预览都不是标题。
#[derive(Clone, Default)]
pub(in crate::app::agent) struct SessionTitle {
    name: Option<String>,
}

impl SessionTitle {
    pub(super) fn update_from_thread(&mut self, thread: &Json) {
        if let Some(name) = thread.get("name") {
            self.set_name(name.as_str());
        }
    }

    pub(in crate::app::agent) fn set_name(&mut self, name: Option<&str>) -> bool {
        let name = name
            .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|name| !name.is_empty());
        if self.name == name {
            return false;
        }
        self.name = name;
        true
    }

    pub(in crate::app::agent) fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

pub(crate) struct SessionEntry {
    pub(crate) id: String,
    pub(in crate::app::agent) title: SessionTitle,
    pub(crate) active: bool,
    pub(crate) root: PathBuf,
}

impl SessionEntry {
    pub(crate) fn title(&self) -> &str {
        self.title
            .name()
            .unwrap_or_else(|| t!("agent-session-untitled"))
    }
}

pub(in crate::app::agent) struct SessionPage {
    pub(in crate::app::agent) entries: Vec<SessionEntry>,
    pub(in crate::app::agent) next: Option<String>,
}

impl SessionPage {
    pub(in crate::app::agent) fn read(result: &Json, roots: &[PathBuf]) -> Option<Self> {
        let entries = result
            .get("data")?
            .as_array()?
            .iter()
            .filter_map(|thread| {
                let root = roots.iter().find(|root| matches_root(thread, root))?;
                let id = at(thread, "id")?.to_owned();
                let mut title = SessionTitle::default();
                title.update_from_thread(thread);
                Some(SessionEntry {
                    id,
                    title,
                    active: thread.get("status").and_then(|o| at(o, "type")) == Some("active"),
                    root: root.to_path_buf(),
                })
            })
            .collect();
        Some(Self {
            entries,
            next: at(result, "nextCursor").map(str::to_owned),
        })
    }
}

fn matches_root(thread: &Json, root: &Path) -> bool {
    at(thread, "cwd").is_some_and(|cwd| Path::new(cwd) == root)
}

pub(in crate::app::agent) fn list_request(
    id: u32,
    roots: &[PathBuf],
    archived: bool,
    cursor: Option<&str>,
) -> Json {
    request(
        id,
        "thread/list",
        obj([
            (
                "cwd",
                if let [root] = roots {
                    s(&root.to_string_lossy())
                } else {
                    Json::Array(
                        roots
                            .iter()
                            .map(|root| s(&root.to_string_lossy()))
                            .collect(),
                    )
                },
            ),
            ("archived", Json::Bool(archived)),
            ("cursor", cursor.map_or(Json::Null, s)),
            ("limit", Json::Number(PAGE_SIZE)),
            ("sortKey", s("updated_at")),
            ("modelProviders", Json::Array(Vec::new())),
        ]),
    )
}

pub(in crate::app::agent) fn archive_request(id: u32, thread: &str, restore: bool) -> Json {
    request(
        id,
        if restore {
            "thread/unarchive"
        } else {
            "thread/archive"
        },
        obj([("threadId", s(thread))]),
    )
}

pub(in crate::app::agent) fn unsubscribe(thread: &str) -> Json {
    request(
        THREAD_UNSUBSCRIBE,
        "thread/unsubscribe",
        obj([("threadId", s(thread))]),
    )
}

impl Session {
    pub(in crate::app::agent) fn resume_request(
        id: u32,
        root: &Path,
        thread: &str,
        permission: Permission,
    ) -> Json {
        request(
            id,
            "thread/resume",
            obj([
                ("threadId", s(thread)),
                ("cwd", s(&root.to_string_lossy())),
                ("sandbox", s(permission.thread_sandbox())),
                ("approvalPolicy", s(permission.approval_policy())),
                ("approvalsReviewer", s("user")),
                ("excludeTurns", Json::Bool(true)),
                (
                    "initialTurnsPage",
                    obj([
                        ("limit", Json::Number(32.0)),
                        ("itemsView", s("full")),
                        ("sortDirection", s("desc")),
                    ]),
                ),
            ]),
        )
    }

    pub(in crate::app::agent) fn resume(
        &mut self,
        result: &Json,
        root: &Path,
        id: &str,
        permission: Permission,
        mut title: SessionTitle,
    ) -> Result<(), &'static str> {
        if !permission.accepts(result) {
            return Err(t!("agent-policy-error"));
        }
        let thread = result.get("thread").ok_or(t!("agent-protocol-error"))?;
        if at(thread, "id") != Some(id) || !matches_root(thread, root) {
            return Err(t!("agent-protocol-error"));
        }
        if thread.get("status").and_then(|status| at(status, "type")) == Some("active") {
            return Err(t!("agent-session-running"));
        }
        self.clear_conversation();
        self.mode_locked = true;
        self.plan_mode = result
            .get("collaborationMode")
            .and_then(|mode| at(mode, "mode"))
            == Some("plan");
        title.update_from_thread(thread);
        self.title = title;
        self.preferences.permission = permission;
        self.thread = Some(id.to_owned());
        self.preferences.default_model = at(result, "model").map(str::to_owned);
        self.preferences.configured_effort = at(result, "reasoningEffort")
            .filter(|effort| preferences::valid_effort(effort))
            .map(str::to_owned);
        let page = result.get("initialTurnsPage");
        if let Some(turns) = page
            .and_then(|page| page.get("data"))
            .and_then(Json::as_array)
        {
            // This page is sorted newest first, so nextCursor points to older history.
            self.tool_usage.partial = false;
            self.history_pages.next = page
                .and_then(|page| at(page, "nextCursor"))
                .map(str::to_owned);
            self.history_pages.available = self.history_pages.next.is_some();
            for turn in turns.iter().rev() {
                if let Some(id) = at(turn, "id") {
                    self.history_pages.loaded.insert(id.to_owned());
                }
                self.replay_turn(turn);
            }
            self.history_pages.incomplete = self.tool_usage.partial;
            self.tool_usage.partial |= self.history_pages.available;
        } else if let Some(turns) = thread.get("turns").and_then(Json::as_array) {
            self.tool_usage.partial = turns.is_empty();
            self.history_pages.available = turns.is_empty();
            for turn in turns {
                if let Some(id) = at(turn, "id") {
                    self.history_pages.loaded.insert(id.to_owned());
                }
                self.replay_turn(turn);
            }
        } else {
            self.tool_usage.partial = true;
            self.history_pages.available = true;
        }
        Ok(())
    }

    pub(in crate::app::agent) fn view_subagent(
        &mut self,
        result: &Json,
        root: &Path,
        id: &str,
        parent: &str,
    ) -> Result<(), &'static str> {
        let thread = result.get("thread").ok_or(t!("agent-protocol-error"))?;
        if at(thread, "id") != Some(id)
            || at(thread, "parentThreadId") != Some(parent)
            || !matches_root(thread, root)
        {
            return Err(t!("agent-protocol-error"));
        }
        let turns = thread
            .get("turns")
            .and_then(Json::as_array)
            .ok_or(t!("agent-protocol-error"))?;
        self.clear_conversation();
        self.thread = Some(id.to_owned());
        self.title.update_from_thread(thread);
        if self.title.name().is_none() {
            self.title.set_name(
                at(thread, "agentNickname")
                    .or_else(|| at(thread, "agentRole"))
                    .or(Some(id)),
            );
        }
        for turn in turns {
            self.replay_turn(turn);
        }
        Ok(())
    }

    pub(in crate::app::agent) fn clear_conversation(&mut self) {
        let mut preferences = std::mem::take(&mut self.preferences);
        preferences.default_model = None;
        preferences.configured_effort = None;
        *self = Self {
            preferences,
            initialized: self.initialized,
            ..Self::default()
        };
    }

    pub(super) fn replay_turn(&mut self, turn: &Json) {
        let Some(id) = at(turn, "id") else {
            self.tool_usage.partial = true;
            return;
        };
        self.tool_usage.partial |= at(turn, "itemsView").is_some_and(|view| view != "full");
        let Some(items) = turn.get("items").and_then(Json::as_array) else {
            self.tool_usage.partial = true;
            return;
        };
        self.turn_seq += 1;
        self.turn = Some(id.to_owned());
        for item in items {
            match at(item, "type") {
                Some("userMessage") => {
                    if let Some(content) = item.get("content").and_then(Json::as_array) {
                        let mut text = content
                            .iter()
                            .filter(|part| at(part, "type") == Some("text"))
                            .filter_map(|part| at(part, "text"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        let mut paths = super::super::images::message_images(&text).1;
                        for part in content
                            .iter()
                            .filter(|part| at(part, "type") == Some("localImage"))
                        {
                            if let Some(path) = at(part, "path") {
                                let path = Path::new(path);
                                if path.is_absolute() && !paths.iter().any(|seen| seen == path) {
                                    if !text.is_empty() {
                                        text.push('\n');
                                    }
                                    text.push_str(&format!(
                                        "![image](<{}>)",
                                        path.to_string_lossy().replace('\\', "/")
                                    ));
                                    paths.push(path.to_path_buf());
                                }
                            }
                        }
                        if !text.is_empty() {
                            self.add(Role::User, text);
                        }
                    }
                }
                Some("agentMessage") => {
                    if let Some(text) = at(item, "text") {
                        self.add(Role::Codex, text);
                    }
                }
                _ => {
                    if let Some(id) = at(item, "id") {
                        self.tool_usage.record(id, item);
                        let command = super::super::terminal::is_tool_item(item)
                            .then(|| super::super::terminal::replay_command(item))
                            .flatten();
                        self.record_activity(id, command.as_ref().unwrap_or(item), true);
                    }
                }
            }
        }
        self.finish_turn(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_list_uses_saved_names_not_message_previews() {
        let result = Json::parse(
            r#"{"data":[
            {"id":"named","cwd":"here","name":"  MCP tool usage  ","preview":"An old prompt"},
            {"id":"unnamed","cwd":"here","name":" ","preview":"Review  MCP tools\nExtra context"}
        ]}"#,
        )
        .unwrap();
        let page = SessionPage::read(&result, &[PathBuf::from("here")]).unwrap();
        assert_eq!(page.entries[0].title(), "MCP tool usage");
        assert_eq!(page.entries[1].title(), t!("agent-session-untitled"));
    }

    #[test]
    fn tool_usage_replays_the_loaded_page_and_preserves_long_transcripts() {
        let mut session = Session::default();
        let result = Json::parse(r#"{
            "sandbox":{"type":"workspaceWrite"},"approvalPolicy":"on-request",
            "thread":{"id":"known","cwd":"here","status":{"type":"idle"}},
            "initialTurnsPage":{"nextCursor":"older","data":[
                {"id":"new","items":[{"id":"one","type":"mcpToolCall","server":"docs","tool":"read","status":"completed"}]},
                {"id":"old","items":[{"id":"one","type":"mcpToolCall","server":"docs","tool":"read","status":"completed"}]}
            ]}
        }"#).unwrap();
        session
            .resume(
                &result,
                Path::new("here"),
                "known",
                Permission::Workspace,
                SessionTitle::default(),
            )
            .unwrap();
        assert!(session.tool_usage.partial);
        assert_eq!(session.tool_usage.counts[&ToolKind::Mcp], 2);
        assert_eq!(session.tool_usage.mcp[&("docs".into(), "read".into())], 2);
        for _ in 0..100 {
            session.add(Role::Codex, "Other activity");
        }
        assert!(session.history.iter().any(|m| m.activity.is_some()));
        assert_eq!(session.tool_usage.counts[&ToolKind::Mcp], 2);
        session.clear_conversation();
        assert!(!session.tool_usage.partial);
        assert!(session.tool_usage.counts.is_empty());
    }

    #[test]
    fn replay_preserves_local_images_without_duplicate_references() {
        let mut session = Session::default();
        session.replay_turn(&Json::parse(r#"{"id":"images","items":[
            {"type":"userMessage","content":[{"type":"localImage","path":"C:/pictures/one.png"}]},
            {"type":"userMessage","content":[{"type":"text","text":"Look\n![image](<C:/pictures/one.png>)"},{"type":"localImage","path":"C:/pictures/one.png"}]}
        ]}"#).unwrap());
        assert_eq!(session.history.len(), 2);
        for message in &session.history {
            assert_eq!(
                super::super::super::images::message_images(&message.text)
                    .1
                    .len(),
                1
            );
        }
        assert_eq!(
            super::super::super::images::message_images(&session.history[1].text).0,
            "Look"
        );
    }

    #[test]
    fn replay_displays_saved_outputs_not_image_inputs_or_failed_generations() {
        let mut session = Session::default();
        let file = std::env::temp_dir().join("output.png");
        let path = Json::String(file.to_string_lossy().into_owned()).compact();
        let turn = format!(
            r#"{{"id":"images","items":[
            {{"type":"imageView","id":"seen","path":{path}}},
            {{"type":"imageGeneration","id":"failed","status":"failed","savedPath":{path}}},
            {{"type":"imageGeneration","id":"done","status":"completed","savedPath":{path}}}
        ]}}"#
        );
        session.replay_turn(&Json::parse(&turn).unwrap());
        let viewed = session
            .history
            .iter()
            .find_map(|m| m.activity.as_ref())
            .unwrap();
        assert_eq!(viewed.image_path.as_deref(), file.to_str());
        let mut outputs = session
            .history
            .iter()
            .filter(|m| matches!(m.role, Role::Codex));
        assert!(outputs.next().unwrap().text.contains("output.png"));
        assert!(outputs.next().is_none());
    }

    #[test]
    fn resume_rejects_unexpected_policy_workspace_and_active_threads() {
        let mut session = Session::default();
        session.add(Role::Codex, "Existing reply");
        for (sandbox, cwd, status) in [
            ("dangerFullAccess", "here", "idle"),
            ("workspaceWrite", "elsewhere", "idle"),
            ("workspaceWrite", "here", "active"),
        ] {
            let result = Json::parse(&format!(
                r#"{{"sandbox":{{"type":"{sandbox}"}},"approvalPolicy":"on-request",
                    "thread":{{"id":"known","cwd":"{cwd}","status":{{"type":"{status}"}}}}}}"#
            ))
            .unwrap();
            assert!(
                session
                    .resume(
                        &result,
                        Path::new("here"),
                        "known",
                        Permission::Workspace,
                        SessionTitle::default(),
                    )
                    .is_err()
            );
            assert!(session.thread_id().is_none());
            assert_eq!(session.history.back().unwrap().text, "Existing reply");
        }
    }
}
