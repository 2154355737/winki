//! Listing and reopening persisted App Server threads; no separate history store.

use super::*;
use crate::app::agent::prompt_title;

const PAGE_SIZE: f64 = 40.0;

pub(crate) struct SessionEntry {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) active: bool,
}

pub(in crate::app::agent) struct SessionPage {
    pub(in crate::app::agent) entries: Vec<SessionEntry>,
    pub(in crate::app::agent) next: Option<String>,
}

impl SessionPage {
    pub(in crate::app::agent) fn read(result: &Json, root: &Path) -> Option<Self> {
        let entries = result
            .get("data")?
            .as_array()?
            .iter()
            .filter_map(|thread| {
                if !matches_root(thread, root) {
                    return None;
                }
                let id = at(thread, "id")?.to_owned();
                let title = at(thread, "name")
                    .filter(|name| !name.trim().is_empty())
                    .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
                    .or_else(|| {
                        let title = prompt_title(at(thread, "preview")?);
                        (!title.is_empty()).then_some(title)
                    })
                    .unwrap_or_else(|| t!("agent-session-untitled").to_owned());
                Some(SessionEntry {
                    id,
                    title,
                    active: thread.get("status").and_then(|o| at(o, "type")) == Some("active"),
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
    root: &Path,
    archived: bool,
    cursor: Option<&str>,
) -> Json {
    request(
        id,
        "thread/list",
        obj([
            ("cwd", s(&root.to_string_lossy())),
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
        self.preferences.permission = permission;
        self.thread = Some(id.to_owned());
        self.preferences.default_model = at(result, "model").map(str::to_owned);
        self.preferences.configured_effort = at(result, "reasoningEffort")
            .filter(|effort| preferences::valid_effort(effort))
            .map(str::to_owned);
        if let Some(turns) = result
            .get("initialTurnsPage")
            .and_then(|page| page.get("data"))
            .and_then(Json::as_array)
        {
            for turn in turns.iter().rev() {
                self.replay_turn(turn);
            }
        } else if let Some(turns) = thread.get("turns").and_then(Json::as_array) {
            for turn in &turns[turns.len().saturating_sub(32)..] {
                self.replay_turn(turn);
            }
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
        let Some(id) = at(turn, "id") else { return };
        let Some(items) = turn.get("items").and_then(Json::as_array) else {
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
                        self.record_activity(id, item, true);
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
                    .resume(&result, Path::new("here"), "known", Permission::Workspace)
                    .is_err()
            );
            assert!(session.thread_id().is_none());
            assert_eq!(session.history.back().unwrap().text, "Existing reply");
        }
    }
}
