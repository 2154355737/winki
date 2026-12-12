//! Cursor-based history, independent of live turns and their approvals/queue.

use std::collections::HashSet;

use super::*;

pub(in crate::app::agent) const HISTORY_PAGE: u32 = 14;

#[derive(Default)]
pub(super) struct HistoryPages {
    pub(super) next: Option<String>,
    pub(super) available: bool,
    pending: bool,
    failed: bool,
    pub(super) incomplete: bool,
    replay_seq: u64,
    pub(super) loaded: HashSet<String>,
}

impl Session {
    pub(crate) fn loading_history(&self) -> bool {
        self.history_pages.pending
    }

    pub(super) fn disconnect_history(&mut self) {
        self.history_pages.pending = false;
        self.history_pages.failed = false;
    }

    pub(in crate::app) fn history_request(&mut self, retry: bool) -> Option<Json> {
        let pages = &mut self.history_pages;
        if !pages.available || pages.pending || (pages.failed && !retry) {
            return None;
        }
        let thread = self.thread.as_deref()?;
        pages.pending = true;
        pages.failed = false;
        Some(request(
            HISTORY_PAGE,
            "thread/turns/list",
            obj([
                ("threadId", s(thread)),
                ("cursor", pages.next.as_deref().map_or(Json::Null, s)),
                ("limit", Json::Number(32.0)),
                ("sortDirection", s("desc")),
                ("itemsView", s("full")),
            ]),
        ))
    }

    pub(super) fn receive_history(&mut self, value: &Json) -> (Vec<Json>, bool) {
        if !self.history_pages.pending {
            return (Vec::new(), false);
        }
        self.history_pages.pending = false;
        let result = value.get("result");
        let turns = result
            .and_then(|result| result.get("data"))
            .and_then(Json::as_array);
        let next = result.and_then(|result| at(result, "nextCursor"));
        let valid = turns.is_some_and(|turns| {
            turns.iter().all(|turn| {
                at(turn, "id").is_some()
                    && turn.get("items").and_then(Json::as_array).is_some()
                    && at(turn, "itemsView").is_none_or(|view| view == "full")
            }) && (next.is_none() || next != self.history_pages.next.as_deref())
        });
        if !valid {
            self.history_pages.failed = true;
            self.report_error(
                value
                    .get("error")
                    .and_then(error_message)
                    .unwrap_or(t!("agent-protocol-error")),
                false,
            );
            return (Vec::new(), true);
        }
        let turns = turns.expect("validated page");
        // Replay into isolated state: old turns must not complete the live turn,
        // clear its approvals, change its token baseline, or advance its queue.
        let mut past = Session {
            message_seq: self.message_seq,
            next_activity: self.next_activity,
            turn_seq: (1 << 63) + self.history_pages.replay_seq,
            ..Session::default()
        };
        for turn in turns.iter().rev() {
            let id = at(turn, "id").expect("validated turn");
            if self.history_pages.loaded.insert(id.to_owned()) {
                past.replay_turn(turn);
            }
        }
        self.message_seq = past.message_seq;
        self.next_activity = past.next_activity;
        self.history_pages.replay_seq = past.turn_seq - (1 << 63);
        self.history_pages.incomplete |= past.tool_usage.partial;
        self.history_pages.next = next.map(str::to_owned);
        self.history_pages.available = next.is_some();
        self.tool_usage.partial = self.history_pages.available || self.history_pages.incomplete;
        for (kind, count) in past.tool_usage.counts {
            *self.tool_usage.counts.entry(kind).or_default() += count;
        }
        for (tool, count) in past.tool_usage.mcp {
            *self.tool_usage.mcp.entry(tool).or_default() += count;
        }
        past.history.append(&mut self.history);
        self.history = past.history;
        (Vec::new(), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut session = Session::default();
        session.resume(
            &Json::parse(r#"{"sandbox":{"type":"workspaceWrite"},"approvalPolicy":"on-request","thread":{"id":"known","cwd":"here"},"initialTurnsPage":{"nextCursor":"older","data":[{"id":"latest","items":[{"type":"userMessage","content":[{"type":"text","text":"latest question"}]}]}]}}"#).unwrap(),
            Path::new("here"), "known", Permission::Workspace, SessionTitle::default(),
        ).unwrap();
        session
    }

    fn respond(session: &mut Session, result: &str) {
        let message = Json::parse(&format!(r#"{{"id":14,"result":{result}}}"#)).unwrap();
        assert!(session.receive(Path::new("here"), &message).1);
    }

    #[test]
    fn older_pages_prepend_in_order_without_disturbing_live_turns_or_duplicates() {
        let mut session = session();
        session.begin_test_turn_in("live question", "known");
        let turn = session.active_turn();
        let seq = session.turn_seq;
        let request = session.history_request(false).unwrap();
        assert_eq!(at(&request, "method"), Some("thread/turns/list"));
        let params = request.get("params").unwrap();
        assert_eq!(at(params, "cursor"), Some("older"));
        assert_eq!(at(params, "itemsView"), Some("full"));
        assert!(
            session.history_request(true).is_none(),
            "one request in flight"
        );
        respond(
            &mut session,
            r#"{"data":[{"id":"latest","items":[]},{"id":"middle","items":[{"type":"userMessage","content":[{"type":"text","text":"middle question"}]},{"id":"call","type":"mcpToolCall","server":"docs","tool":"read","status":"completed"}]},{"id":"earliest","items":[{"type":"userMessage","content":[{"type":"text","text":"earliest question"}]}]}],"nextCursor":"oldest"}"#,
        );
        assert_eq!(session.active_turn(), turn);
        assert_eq!(session.turn_seq, seq);
        let texts: Vec<_> = session
            .history
            .iter()
            .filter(|m| matches!(m.role, Role::User))
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(
            texts,
            [
                "earliest question",
                "middle question",
                "latest question",
                "live question"
            ]
        );
        let keys: HashSet<_> = session.history.iter().map(|m| m.key).collect();
        assert_eq!(keys.len(), session.history.len());
        assert_eq!(session.tool_usage.counts[&ToolKind::Mcp], 1);
        assert!(session.tool_usage.partial);
        session.history_request(false).unwrap();
        respond(
            &mut session,
            r#"{"data":[{"id":"middle","items":[]}],"nextCursor":null}"#,
        );
        assert_eq!(session.tool_usage.counts[&ToolKind::Mcp], 1);
        assert!(!session.tool_usage.partial);
        assert!(session.history_request(true).is_none());
        assert_eq!(session.active_turn(), turn);
    }

    #[test]
    fn history_errors_retry_same_cursor_and_disconnect_releases_pending_request() {
        let mut session = session();
        session.history_request(false).unwrap();
        let error = Json::parse(r#"{"id":14,"error":{"message":"offline"}}"#).unwrap();
        assert_eq!(
            session.receive(Path::new("here"), &error).2.as_deref(),
            Some("offline")
        );
        assert!(
            session.history_request(false).is_none(),
            "no automatic error loop"
        );
        assert!(
            !session.queue_paused,
            "history errors must not pause the send queue"
        );
        let retry = session.history_request(true).unwrap();
        assert_eq!(at(retry.get("params").unwrap(), "cursor"), Some("older"));
        session.disconnect_history();
        assert!(session.history_request(false).is_some());
        respond(&mut session, r#"{"data":[],"nextCursor":"older"}"#);
        assert!(
            session.history_request(false).is_none(),
            "reject a non-advancing cursor"
        );
        assert_eq!(session.history[0].text, "latest question");
    }

    #[test]
    fn metadata_only_resume_requests_first_page_and_legacy_history_is_not_sliced() {
        let mut session = Session::default();
        let metadata = Json::parse(r#"{"sandbox":{"type":"workspaceWrite"},"approvalPolicy":"on-request","thread":{"id":"known","cwd":"here"}}"#).unwrap();
        session
            .resume(
                &metadata,
                Path::new("here"),
                "known",
                Permission::Workspace,
                SessionTitle::default(),
            )
            .unwrap();
        let first = session.history_request(false).unwrap();
        assert!(matches!(
            first.get("params").unwrap().get("cursor"),
            Some(Json::Null)
        ));
        let turns = (0..100)
            .map(|i| {
                format!(r#"{{"id":"{i}","items":[{{"type":"agentMessage","text":"reply {i}"}}]}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        let legacy = Json::parse(&format!(r#"{{"sandbox":{{"type":"workspaceWrite"}},"approvalPolicy":"on-request","thread":{{"id":"known","cwd":"here","turns":[{turns}]}}}}"#)).unwrap();
        session
            .resume(
                &legacy,
                Path::new("here"),
                "known",
                Permission::Workspace,
                SessionTitle::default(),
            )
            .unwrap();
        assert_eq!(session.history.len(), 100);
        assert_eq!(session.history[0].text, "reply 0");
        assert!(session.history_request(false).is_none());
    }
}
