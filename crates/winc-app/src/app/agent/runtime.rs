//! 将 Agent 面板的 Codex 请求和进程事件接到会话状态。

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use winc_config::Json;
use winc_i18n::t;

use crate::app::input::context_menu::MenuTarget;
use crate::app::{App, Focus, NoticeKind};
use crate::field::TextField;

use super::{Chat, Control, ModelCatalog, Progress, Role, protocol, transport};

const FIRST_CHAT_RPC: u64 = 1 << 32;

// Rendering and request binding must agree on whole resource names, not prefixes.
fn reference_ranges<'a>(text: &'a str, token: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    text.match_indices(token).filter_map(move |(start, _)| {
        let end = start + token.len();
        let boundary = |c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-');
        ((start == 0 || text[..start].chars().next_back().is_some_and(boundary))
            && (end == text.len() || text[end..].chars().next().is_some_and(boundary)))
        .then_some(start..end)
    })
}

#[derive(Default)]
pub(super) struct Requests {
    last: u64,
    pending: HashMap<u64, (u64, u32)>,
}

impl Requests {
    fn assign(&mut self, tab: u64, message: &mut Json) {
        let Json::Object(object) = message else {
            return;
        };
        if !matches!(
            object.get("method").and_then(Json::as_str),
            Some(
                "thread/start"
                    | "thread/turns/list"
                    | "turn/start"
                    | "turn/steer"
                    | "turn/interrupt"
                    | "thread/compact/start"
                    | "config/read"
                    | "thread/name/set"
                    | "thread/unsubscribe"
            )
        ) {
            return;
        }
        let Some(id) = object.get_mut("id") else {
            return;
        };
        let Some(local) = id.as_number() else { return };
        self.last = (self.last + 1).max(FIRST_CHAT_RPC);
        self.pending.insert(self.last, (tab, local as u32));
        *id = Json::Number(self.last as f64);
    }

    fn take(&mut self, wire: f64) -> Option<(u64, u32)> {
        (wire.fract() == 0.0)
            .then(|| self.pending.remove(&(wire as u64)))
            .flatten()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatActivity {
    Idle,
    Running,
    Waiting,
}

impl Chat {
    pub(super) fn busy(&self) -> bool {
        self.worktree_prompt.is_some() || self.session.busy()
    }

    fn activity(&self) -> ChatActivity {
        match self.session.progress() {
            Some(Progress::Approval | Progress::UserInput) => ChatActivity::Waiting,
            _ if self.busy() => ChatActivity::Running,
            _ => ChatActivity::Idle,
        }
    }

    pub(super) fn prompt_text(&self) -> (String, String) {
        let text = self.draft_message();
        let mut prompt = self.context.as_ref().map_or_else(
            || text.clone(),
            |(file, selection)| format!("{text}\n\nFile: {file}\nSelected text:\n{selection}"),
        );
        for (name, path) in &self.references {
            let token = format!("${name}");
            if reference_ranges(&text, &token).next().is_some() {
                prompt.push_str(&format!("\n[${name}](<{path}>)"));
            }
        }
        (text, prompt)
    }
}

impl App {
    pub(crate) fn agent_draft_tokens(&self) -> Vec<Range<usize>> {
        let text = self.agent.chat.draft.text();
        if !text.contains('$') {
            return Vec::new();
        }
        let names = self
            .agent
            .chat
            .references
            .iter()
            .map(|(name, _)| name.as_str())
            .chain(
                self.settings
                    .listed
                    .agent_skill_names
                    .values()
                    .map(String::as_str),
            )
            .chain(self.settings.listed.agent_mcp.iter().copied());
        let mut seen = std::collections::HashSet::new();
        let mut ranges = Vec::new();
        for name in names.filter(|name| !name.is_empty()) {
            if seen.insert(name) {
                let token = format!("${name}");
                ranges.extend(reference_ranges(text, &token));
            }
        }
        ranges.sort_unstable_by_key(|range| (range.start, range.end));
        ranges.dedup();
        ranges
    }

    pub(super) fn load_agent_history(&mut self, retry: bool) {
        if let Some(message) = self.agent.chat.session.history_request(retry) {
            self.send_for_chat(self.agent.sessions.active_tab(), message);
        }
    }

    pub(super) fn start_agent_process(&mut self) -> Option<bool> {
        self.agent_root()?;
        self.ensure_agent_process()
    }

    fn ensure_agent_process(&mut self) -> Option<bool> {
        // Keep the current generation until AgentClosed delivers a pipe/startup
        // error, even if a send has already marked its session disconnected.
        if self.agent.process.is_some() {
            return Some(false);
        }
        let proxy = self.link.proxy.clone()?;
        self.agent.generation = self.agent.generation.wrapping_add(1);
        self.agent.process = Some(transport::start(
            self.format.formatter.shell().clone(),
            self.config.agent_path.clone(),
            proxy,
            self.agent.generation,
        ));
        Some(true)
    }

    pub(crate) fn agent_chat_activity(&self, key: u64) -> ChatActivity {
        self.agent
            .chat_at(key)
            .map_or(ChatActivity::Idle, Chat::activity)
    }

    pub(in crate::app) fn load_agent_models(&mut self) {
        // The catalog is user-scoped; it does not need an open project or chat.
        match self.ensure_agent_process() {
            Some(true) => self.initialize_agent_server(),
            Some(false) => {
                if let Some(message) = self.agent.connection.retry_models() {
                    self.send_to_codex(message);
                }
            }
            None => {
                self.agent.connection.preferences.catalog = ModelCatalog::Unavailable;
                self.agent.chat.session.preferences.catalog = ModelCatalog::Unavailable;
                self.notify_agent_error(t!("agent-disconnected"));
            }
        }
    }

    pub(super) fn initialize_agent_server(&mut self) {
        let message = self.agent.connection.initialize();
        self.agent
            .chat
            .session
            .sync_connection(&self.agent.connection);
        self.send_to_codex(message);
    }

    pub(super) fn send_agent_prompt(&mut self) {
        if self.agent.chat.subagent_parent.is_some()
            || self.agent.chat.pending_images > 0
            || !self.agent_enabled()
            || !self.agent.open
            || self.agent.chat.worktree_prompt.is_some()
            || self.agent.sessions.open
            || self.agent.sessions.blocks_chat()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let text = self.agent.chat.draft.text().trim();
        let Some(project) = self.agent_root() else {
            return;
        };
        if text.is_empty() && self.agent.chat.images.is_empty() {
            return;
        }
        if text.len() > 16 * 1024 {
            self.notify_agent_error(t!("agent-prompt-too-large"));
            return;
        }
        if self.agent.root.as_deref() != Some(project) {
            self.reset_agent(true);
            return;
        }
        if self.agent.chat.session.busy() || !self.agent.chat.session.queue.is_empty() {
            let (text, prompt) = self.agent.chat.prompt_text();
            if self.agent.chat.session.enqueue(text, prompt) {
                self.agent.chat.draft = TextField::multiline();
                self.agent.chat.images.clear();
                self.agent.chat.references.clear();
                self.agent.chat.context = None;
                self.agent.chat.queue_scroll = f32::MAX;
                self.request_redraw();
            } else {
                self.notify_agent_error(t!("agent-queue-full"));
            }
            return;
        }
        let tab = self.agent.sessions.active_tab();
        if self.agent.chat.worktree_requested && self.agent.chat.worktree.is_none() {
            self.create_agent_worktree(tab);
            return;
        }
        if self.reopen_agent_tab_if_disconnected() {
            return;
        }
        self.submit_agent_chat(tab, self.agent.chat.prompt_text());
    }

    pub(super) fn submit_agent_chat(&mut self, tab: u64, (text, prompt): (String, String)) {
        let Some(start) = self.start_agent_process() else {
            self.notify_agent_error(t!("agent-disconnected"));
            return;
        };
        let agent = &mut self.agent;
        let Some(project) = agent.root.as_deref() else {
            return;
        };
        let active = agent.sessions.active_tab() == tab;
        let Some(chat) = (if active {
            Some(agent.chat.as_mut())
        } else {
            agent.sessions.parked_chat(tab)
        }) else {
            return;
        };
        if chat.subagent_parent.is_some() {
            return;
        }
        let root = chat.worktree.as_deref().unwrap_or(project);
        let messages = chat.session.prompt(root, text, prompt, false);
        chat.from_end = 0.0;
        if start || (!self.agent.connection.reusable() && messages.is_empty()) {
            self.initialize_agent_server();
        }
        for message in messages {
            self.send_for_chat(tab, message);
        }
    }

    pub(super) fn stop_agent_chat(&mut self) {
        self.agent.chat.session.pause_queue();
        if let Some(message) = self.agent.chat.session.interrupt() {
            self.cancel_agent_terminals(Some(self.agent.sessions.active_tab()));
            self.send_to_codex(message);
            self.sync_user_input(None);
        } else if self.agent.chat.session.waiting()
            && !self.agent.chat.session.connected()
            && !self.agent.connection.initialized()
        {
            self.agent.chat.session.cancel_queued_prompt();
        } else if self.agent.chat.session.waiting() || self.agent.chat.session.awaiting_compaction()
        {
            self.agent.chat.stop_pending = true;
        }
    }

    pub(super) fn steer_agent_queue(&mut self, key: u64) {
        let Some(root) = self.agent_chat_root().map(Path::to_path_buf) else {
            return;
        };
        if self.reopen_agent_tab_if_disconnected() {
            return;
        }
        let Some(start) = self.start_agent_process() else {
            return;
        };
        let message = self.agent.chat.session.steer_queued(&root, key);
        if start {
            self.initialize_agent_server();
        }
        if let Some(message) = message {
            self.send_to_codex(message);
        }
        self.request_redraw();
    }

    pub(super) fn send_to_codex(&mut self, message: Json) -> bool {
        self.send_for_chat(self.agent.sessions.active_tab(), message)
    }

    pub(super) fn send_for_chat(&mut self, tab: u64, mut message: Json) -> bool {
        self.agent.rpc.assign(tab, &mut message);
        match self.agent.process.as_ref() {
            Some(tx) if tx.send(message).is_ok() => return true,
            Some(_) => return false,
            None => self.disconnect_agent(Some(t!("agent-disconnected").to_owned())),
        }
        false
    }
    pub(super) fn sync_user_input(&mut self, previous: Option<u64>) {
        let current = self.agent.chat.session.user_input().map(|form| form.key);
        if current.is_some() && current != previous {
            self.agent.chat.reveal_user_input = true;
        }
        if matches!(self.focus, Focus::Agent | Focus::AgentPanel)
            && let Some(key) = self.agent.focus.answer_key()
            && current != Some(key)
        {
            self.focus_agent(Control::Input);
        }
    }

    pub(in crate::app) fn agent_message(&mut self, generation: u64, message: &Json) {
        if self.agent.generation != generation {
            return;
        }
        let project = self.agent_enabled()
            && self.agent.root.is_some()
            && self.agent.root.as_deref() == self.agent_root();
        let id = message.get("id").and_then(Json::as_number);
        if message.get("method").is_none()
            && (project || self.agent_server_running())
            && id.is_some_and(|id| {
                id == f64::from(protocol::INITIALIZE) || id == f64::from(protocol::MODEL_LIST)
            })
        {
            self.receive_agent_connection(message, project);
            return;
        }
        if !project {
            return;
        }
        if let Some(method) = message.get("method").and_then(Json::as_str) {
            let params = message.get("params");
            let thread = params
                .and_then(|v| v.get("threadId"))
                .and_then(Json::as_str);
            if message.get("id").is_none()
                && let (Some(thread), Some(params)) = (thread, params)
                && self.receive_agent_title_event(method, thread, params)
            {
                return;
            }
            let tab = thread.and_then(|thread| {
                self.agent.sessions.thread_tab(thread).or_else(|| {
                    (self.agent.chat.session.thread_id() == Some(thread))
                        .then(|| self.agent.sessions.active_tab())
                })
            });
            if method == "thread/name/updated" && message.get("id").is_none() {
                if let Some(thread) = thread {
                    match params.and_then(|v| v.get("threadName")) {
                        Some(Json::String(name)) => {
                            self.update_agent_thread_title(thread, tab, Some(name));
                        }
                        None | Some(Json::Null) => {
                            self.update_agent_thread_title(thread, tab, None)
                        }
                        _ => {}
                    }
                }
                return;
            }
            if let Some(tab) = tab.filter(|tab| {
                self.agent
                    .chat_at(*tab)
                    .is_none_or(|chat| chat.subagent_parent.is_none())
            }) {
                self.deliver_agent_message(tab, message);
            } else if message.get("id").is_some() {
                // Fail closed: an unknown thread cannot put an approval or form in
                // the visible chat. Reply to avoid leaving the server request pending.
                let root = self.agent.root.as_deref().expect("checked project");
                for response in self.agent.connection.receive(root, message).0 {
                    self.send_to_codex(response);
                }
            }
            return;
        }
        let Some(id) = id else {
            return;
        };
        if let Some((tab, local)) = self.agent.rpc.take(id) {
            if self.receive_agent_title_reply(tab, local, message) {
                return;
            }
            let mut message = message.clone();
            if let Json::Object(object) = &mut message {
                object.insert("id".into(), Json::Number(f64::from(local)));
            }
            self.deliver_agent_message(tab, &message);
        } else if id < FIRST_CHAT_RPC as f64 {
            self.receive_agent_session(message);
        }
    }

    fn receive_agent_connection(&mut self, message: &Json, project: bool) {
        let initialized_before = self.agent.connection.initialized();
        let (messages, changed, error) = self.agent.connection.receive_connection(message);
        if let Some(error) = error {
            if !self.agent.connection.initialized() {
                self.disconnect_agent(Some(error));
                return;
            }
            self.notify_agent_error(error);
        }
        let initialized = self.agent.connection.initialized();
        self.agent
            .chat
            .session
            .sync_connection(&self.agent.connection);
        for message in messages {
            if !self.send_to_codex(message) {
                return;
            }
        }
        if project && initialized && !initialized_before {
            let root = self.agent.root.clone().expect("checked project");
            let initialized = &self.agent.connection;
            let mut pending = Vec::new();
            // Take only queued prompts. Already-started chats must never be resent after a disconnect.
            let active = self.agent.sessions.active_tab();
            self.agent.chat.session.sync_connection(initialized);
            if let Some(message) = self
                .agent
                .chat
                .session
                .queued_prompt(self.agent.chat.worktree.as_deref().unwrap_or(&root))
            {
                pending.push((active, message));
            }
            for (tab, chat) in self.agent.sessions.parked_chats() {
                chat.session.sync_connection(initialized);
                if let Some(message) = chat
                    .session
                    .queued_prompt(chat.worktree.as_deref().unwrap_or(&root))
                {
                    pending.push((tab, message));
                }
            }
            self.flush_agent_session_list();
            for (tab, message) in pending {
                if !self.send_for_chat(tab, message) {
                    return;
                }
            }
        }
        if changed {
            self.refresh_agent_model_menu();
        }
        self.request_redraw();
    }

    fn deliver_agent_message(&mut self, tab: u64, message: &Json) {
        if self.handle_agent_terminal_call(tab, message) {
            return;
        }
        let active = tab == self.agent.sessions.active_tab();
        let agent = &mut self.agent;
        let Some(project) = agent.root.as_deref() else {
            return;
        };
        let Some(chat) = (if active {
            Some(agent.chat.as_mut())
        } else {
            agent.sessions.parked_chat(tab)
        }) else {
            return;
        };
        if chat.subagent_parent.is_some() {
            return;
        }
        let root = chat.worktree.as_deref().unwrap_or(project);
        let was_waiting = chat.session.waiting();
        let queued_start = chat
            .session
            .queue
            .iter()
            .any(|entry| chat.session.queued_in_flight(entry.key));
        let approval_before = chat.session.approval().map(|a| a.key);
        let user_input_before = chat.session.user_input().map(|form| form.key);
        let turn_before = chat.session.active_turn();
        let activity_before = chat.activity();
        let loading_history =
            message.get("id").and_then(Json::as_number) == Some(f64::from(protocol::HISTORY_PAGE));
        let history_len = chat.session.history.len();
        let history_anchor = loading_history
            .then(|| chat.transcript_text.anchor(chat.max_scroll - chat.from_end))
            .flatten();
        let (mut messages, changed, error) = chat.session.receive(root, message);
        if loading_history && chat.session.history.len() > history_len {
            chat.history_anchor = history_anchor;
        }
        if chat.stop_pending {
            if let Some(interrupt) = chat.session.interrupt() {
                messages.push(interrupt);
                chat.stop_pending = false;
            } else if messages
                .iter()
                .any(|message| message.get("method").and_then(Json::as_str) == Some("turn/start"))
            {
                messages.clear();
                chat.session.cancel_queued_prompt();
                chat.stop_pending = false;
            } else if !chat.session.busy() {
                chat.stop_pending = false;
            }
        }
        let title_seed = was_waiting
            .then(|| chat.session.title_seed())
            .flatten()
            .map(|(thread, sent)| (thread.to_owned(), sent.to_owned()));
        if chat.session.started()
            && was_waiting
            && !queued_start
            && chat.session.sent_text() == Some(chat.draft_message().as_str())
        {
            chat.draft = TextField::multiline();
            chat.images.clear();
            chat.references.clear();
            chat.context = None;
        }
        let approval_after = chat.session.approval().map(|a| a.key);
        let user_input_after = chat.session.user_input().map(|form| form.key);
        chat.reveal_approval |= approval_after.is_some() && approval_before != approval_after;
        chat.reveal_user_input |=
            user_input_after.is_some() && user_input_before != user_input_after;
        let activity_changed = activity_before != chat.activity();
        let terminal_done = turn_before.is_some() && chat.session.active_turn().is_none();
        if terminal_done {
            self.cancel_agent_terminals(Some(tab));
        }
        if was_waiting || activity_changed {
            self.sync_agent_tab(tab);
        }
        if let Some(error) = error {
            self.notify_agent_error(error);
        }
        for message in messages {
            if !self.send_for_chat(tab, message) {
                return;
            }
        }
        if let Some((thread, sent)) = title_seed {
            self.start_agent_title(tab, thread, &sent);
        }
        if !active {
            if activity_changed && self.agent.open {
                self.request_redraw();
            }
            return;
        }
        if self.agent.open && (changed || activity_changed) {
            self.settle_agent_slash();
            self.sync_user_input(user_input_before);
            let approval_after = self.agent.chat.session.approval().map(|a| a.key);
            if approval_after.is_some() && approval_before != approval_after {
                self.agent.chat.reveal_approval = true;
            }
            if self.focus == Focus::AgentPanel {
                if let Control::Queued(key) | Control::RemoveQueued(key) = self.agent.focus
                    && !self
                        .agent
                        .chat
                        .session
                        .queue
                        .iter()
                        .any(|entry| entry.key == key)
                {
                    self.focus_agent(Control::Input);
                }
                let operation_key = match self.agent.focus {
                    Control::Allow(key)
                    | Control::Deny(key)
                    | Control::Approval(key)
                    | Control::CopyCommand(key)
                    | Control::Activity(key)
                    | Control::Group(key) => Some(key),
                    _ => None,
                };
                if let (Some(turn), Some(key)) = (turn_before, operation_key)
                    && self.agent.chat.session.active_turn().is_none()
                    && self.agent.chat.session.history.iter().any(|m| {
                        m.turn_key == Some(turn)
                            && (m
                                .activity
                                .as_ref()
                                .is_some_and(|a| a.key == key && a.summarized())
                                || m.approval.as_ref().is_some_and(|a| a.key == key))
                    })
                {
                    self.focus_agent(Control::Summary(turn));
                } else if approval_before != approval_after
                    && matches!(self.agent.focus, Control::Allow(_) | Control::Deny(_))
                {
                    self.focus_agent(Control::Input);
                }
            }
            self.request_redraw();
        }
    }
    pub(in crate::app) fn agent_closed(
        &mut self,
        generation: u64,
        kind: Option<std::io::ErrorKind>,
    ) {
        if self.agent.generation != generation || self.agent.process.is_none() {
            return;
        }
        let error = match kind {
            Some(std::io::ErrorKind::NotFound) => t!("agent-not-installed").to_owned(),
            Some(std::io::ErrorKind::InvalidData) => t!("agent-protocol-error").to_owned(),
            Some(kind) => t!("agent-process-error", detail = kind.to_string()),
            None => t!("agent-disconnected").to_owned(),
        };
        self.disconnect_agent(Some(error));
    }

    pub(super) fn notify_agent_error(&mut self, error: impl Into<String>) {
        self.notify(NoticeKind::Error, error);
    }

    pub(super) fn disconnect_agent(&mut self, error: Option<String>) {
        self.cancel_agent_terminals(None);
        self.agent.process = None;
        self.agent.sessions.cancel_pending();
        if self.has_agent_menu(|target| {
            matches!(target, MenuTarget::AgentQuick | MenuTarget::AgentSlash)
        }) {
            self.dismiss_popup();
        }
        self.agent.rpc.pending.clear();
        self.agent.title_jobs = Default::default();
        self.agent.connection.disconnected();
        for (_, chat) in self.agent.chats_mut() {
            if let Some(error) = &error
                && (chat.session.busy() || chat.session.connected())
            {
                chat.session.add(Role::Error, error.clone());
            }
            chat.session.disconnected();
            chat.stop_pending = false;
        }
        if let Some(error) = error {
            self.notify_agent_error(error);
        }
        self.sync_user_input(None);
        self.refresh_agent_model_menu();
        if self.agent.open && self.focus == Focus::AgentPanel {
            self.focus_agent(Control::Input);
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;

    #[test]
    fn resource_tokens_are_compact_and_deleted_or_partial_tokens_do_not_bind() {
        let mut chat = Chat::default();
        chat.references.push(("brush".into(), "mcp://brush".into()));
        for text in ["no reference", "$brushwork", "$brush-extra", "prefix$brush"] {
            chat.draft.set_text(text);
            let (display, prompt) = chat.prompt_text();
            assert_eq!(display, text);
            assert_eq!(prompt, text);
        }
        chat.draft.set_text("Use $brush, please");
        let (display, prompt) = chat.prompt_text();
        assert_eq!(display, "Use $brush, please");
        assert!(prompt.contains("[$brush](<mcp://brush>)"));
        let input = super::super::images::input(&prompt, &display);
        assert_eq!(input.as_array().unwrap().len(), 2);
    }
}
