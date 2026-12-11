//! Listing and reopening persisted App Server threads; no separate history store.

use super::*;
use std::path::PathBuf;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const PAGE_SIZE: f64 = 40.0;

/// 服务端会话名优先；首条消息的短摘要只用于尚未命名的会话。
#[derive(Clone, Default)]
pub(in crate::app::agent) struct SessionTitle {
    name: Option<String>,
    preview: String,
}

impl SessionTitle {
    pub(super) fn update_from_thread(&mut self, thread: &Json) {
        if let Some(name) = thread.get("name") {
            self.set_name(name.as_str());
        }
        if let Some(preview) = at(thread, "preview") {
            self.set_preview(preview);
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

    pub(super) fn set_preview(&mut self, prompt: &str) {
        if self.preview.is_empty() {
            self.preview = prompt_title(prompt);
        }
    }

    pub(in crate::app::agent) fn label(&self) -> Option<&str> {
        self.name
            .as_deref()
            .or_else(|| (!self.preview.is_empty()).then_some(self.preview.as_str()))
    }
}

pub(in crate::app::agent) fn prompt_title(prompt: &str) -> String {
    const MAX_COLUMNS: usize = 30;
    let body;
    let text = if prompt.contains("![") {
        body = super::super::images::message_images(prompt).0;
        body.as_str()
    } else {
        prompt
    };
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let mut title = String::new();
    let mut width = 0;
    for word in line.split_whitespace() {
        let separator = usize::from(!title.is_empty());
        let word_width = word.width();
        if width + separator + word_width <= MAX_COLUMNS {
            if separator != 0 {
                title.push(' ');
            }
            title.push_str(word);
            width += separator + word_width;
        } else {
            // CJK and other unspaced text still needs a useful prefix.
            if word_width > MAX_COLUMNS && width + separator < MAX_COLUMNS {
                if separator != 0 {
                    title.push(' ');
                    width += separator;
                }
                for grapheme in word.graphemes(true) {
                    width += grapheme.width();
                    if width > MAX_COLUMNS {
                        break;
                    }
                    title.push_str(grapheme);
                }
                title.truncate(title.trim_end().len());
            }
            title.push('…');
            break;
        }
    }
    title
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
            .label()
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
            self.tool_usage.partial = page.and_then(|page| at(page, "nextCursor")).is_some();
            for turn in turns.iter().rev() {
                self.replay_turn(turn);
            }
        } else if let Some(turns) = thread.get("turns").and_then(Json::as_array) {
            let start = turns.len().saturating_sub(32);
            self.tool_usage.partial = start > 0 || turns.is_empty();
            for turn in &turns[start..] {
                self.replay_turn(turn);
            }
        } else {
            self.tool_usage.partial = true;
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

    fn replay_turn(&mut self, turn: &Json) {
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
                            self.title.set_preview(&text);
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
    fn unnamed_thread_preview_uses_the_first_line_and_keeps_graphemes_intact() {
        assert_eq!(
            prompt_title("\n Review  MCP usage and separate external tools.\nSecond line"),
            "Review MCP usage and separate…"
        );
        let family = "👩‍👩‍👧‍👦";
        assert_eq!(
            prompt_title(&family.repeat(20)),
            format!("{}…", family.repeat(15))
        );
    }

    #[test]
    fn thread_list_prefers_names_but_falls_back_to_short_previews() {
        let result = Json::parse(r#"{"data":[
            {"id":"named","cwd":"here","name":"  MCP tool usage  ","preview":"An old prompt"},
            {"id":"unnamed","cwd":"here","name":" ","preview":"Review  MCP tools\nExtra context"}
        ]}"#)
        .unwrap();
        let page = SessionPage::read(&result, &[PathBuf::from("here")]).unwrap();
        assert_eq!(page.entries[0].title(), "MCP tool usage");
        assert_eq!(page.entries[1].title(), "Review MCP tools");
    }

    #[test]
    fn tool_usage_replays_the_loaded_page_and_survives_transcript_trimming() {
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
        for _ in 0..MAX_MESSAGES {
            session.add(Role::Codex, "Other activity");
        }
        assert!(!session.history.iter().any(|m| m.activity.is_some()));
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
