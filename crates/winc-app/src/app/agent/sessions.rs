//! State, geometry and input for the session list inside the Agent dock.

use std::collections::HashMap;

use super::protocol::{SessionEntry, SessionPage, archive_request, list_request, unsubscribe};
use super::*;

const TAB_HEIGHT: f32 = 28.0;
const TAB_WIDTH: f32 = 76.0;
const ROW: f32 = 28.0;
const ACTION_WIDTH: f32 = 32.0;

#[derive(Default)]
pub(crate) struct Sessions {
    pub(crate) open: bool,
    pub(crate) archived: bool,
    pub(crate) entries: Vec<SessionEntry>,
    failed: bool,
    next: Option<String>,
    scroll: f32,
    pending: Option<Pending>,
    seq: u32,
    reload: bool,
    drafts: HashMap<Option<String>, Draft>,
}

type Draft = (TextField, Option<(String, String)>, Vec<images::Attachment>);

struct Pending {
    id: u32,
    operation: Operation,
}

enum Operation {
    List(Option<String>),
    Resume(String),
    Archive(String),
}

impl Sessions {
    pub(crate) fn loading(&self) -> bool {
        self.pending.is_some() || self.reload
    }

    pub(crate) fn has_more(&self) -> bool {
        self.next.is_some() || self.failed()
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn current(&self, session: &Session, index: usize) -> bool {
        self.entries
            .get(index)
            .is_some_and(|entry| session.thread_id() == Some(&entry.id))
    }

    pub(super) fn blocks_chat(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| !matches!(p.operation, Operation::List(_)))
    }

    pub(super) fn cancel_pending(&mut self) {
        let pending = self.pending.take().is_some();
        let reload = std::mem::take(&mut self.reload);
        self.failed |= pending || reload;
    }
}

pub(crate) struct SessionParts {
    pub(crate) list: Rect,
    pub(crate) tabs: [Rect; 2],
    pub(crate) scroll: f32,
}

impl SessionParts {
    pub(crate) fn first_row(&self) -> usize {
        (self.scroll / ROW) as usize
    }

    pub(crate) fn row(&self, index: usize) -> (Rect, Rect) {
        let y = self.list.y + index as f32 * ROW - self.scroll;
        (
            Rect::new(self.list.x, y, self.list.w - ACTION_WIDTH, ROW),
            Rect::new(self.list.right() - ACTION_WIDTH, y, ACTION_WIDTH, ROW),
        )
    }

    pub(crate) fn footer(&self, count: usize) -> Rect {
        let (row, _) = self.row(count);
        Rect::new(row.x, row.y, self.list.w, row.h)
    }
}

impl App {
    pub(crate) fn agent_session_parts(&self) -> Option<SessionParts> {
        let card = self.layout.agent;
        if !self.agent.sessions.open || card.w <= 0.0 || self.agent_root().is_none() {
            return None;
        }
        let inner = card.inset(14.0, 0.0);
        let y = card.y + TOP_BAR + 6.0;
        let list_y = y + TAB_HEIGHT + 4.0;
        let bottom = card.bottom() - 10.0;
        let list = Rect::new(inner.x, list_y, inner.w, (bottom - list_y).max(0.0));
        Some(SessionParts {
            tabs: [
                Rect::new(inner.x, y, TAB_WIDTH, TAB_HEIGHT),
                Rect::new(inner.x + TAB_WIDTH + 4.0, y, TAB_WIDTH, TAB_HEIGHT),
            ],
            list,
            scroll: self
                .agent
                .sessions
                .scroll
                .min(self.agent_sessions_max_scroll(list)),
        })
    }

    fn agent_sessions_max_scroll(&self, list: Rect) -> f32 {
        let sessions = &self.agent.sessions;
        let count = sessions.entries.len() + usize::from(sessions.has_more());
        (count as f32 * ROW - list.h).max(0.0)
    }

    fn agent_session_controls(&self, parts: &SessionParts) -> Vec<(Control, Rect)> {
        let sessions = &self.agent.sessions;
        let mut controls = vec![
            (Control::SessionTab(false), parts.tabs[0]),
            (Control::SessionTab(true), parts.tabs[1]),
        ];
        for index in 0..sessions.entries.len() {
            let (open, archive) = parts.row(index);
            if !sessions.archived {
                controls.push((Control::SessionOpen(index), open));
            }
            controls.push((Control::SessionArchive(index), archive));
        }
        if sessions.has_more() {
            controls.push((Control::SessionMore, parts.footer(sessions.entries.len())));
        }
        controls
    }

    pub(super) fn agent_session_at(&self, parts: &SessionParts, x: f32, y: f32) -> Option<Control> {
        for (archived, rect) in [false, true].into_iter().zip(parts.tabs) {
            let control = Control::SessionTab(archived);
            if rect.contains(x, y) && self.agent_control_enabled(control) {
                return Some(control);
            }
        }
        if !parts.list.contains(x, y) {
            return None;
        }
        let index = ((y - parts.list.y + parts.scroll) / ROW) as usize;
        let sessions = &self.agent.sessions;
        let count = sessions.entries.len();
        let control = if index < count {
            if parts.row(index).1.contains(x, y) {
                Control::SessionArchive(index)
            } else {
                Control::SessionOpen(index)
            }
        } else if index == count && sessions.has_more() {
            Control::SessionMore
        } else {
            return None;
        };
        self.agent_control_enabled(control).then_some(control)
    }

    pub(super) fn agent_session_tab(&mut self, parts: &SessionParts, backward: bool) {
        let controls: Vec<_> = self
            .agent_parts()
            .into_iter()
            .flat_map(|p| p.controls.into_iter().take(2))
            .chain(self.agent_session_controls(parts))
            .filter(|&(control, rect)| rect.w > 0.0 && self.agent_control_enabled(control))
            .collect();
        let count = controls.len();
        let index = controls
            .iter()
            .position(|&(control, _)| control == self.agent.focus)
            .map_or(if backward { count - 1 } else { 0 }, |i| {
                (i + if backward { count - 1 } else { 1 }) % count
            });
        let (control, rect) = controls[index];
        if !matches!(
            control,
            Control::New | Control::Sessions | Control::SessionTab(_)
        ) {
            let dy = if rect.y < parts.list.y {
                rect.y - parts.list.y
            } else {
                (rect.bottom() - parts.list.bottom()).max(0.0)
            };
            self.scroll_agent_sessions(parts, dy);
        }
        self.focus_agent(control);
        self.request_redraw();
    }

    pub(super) fn scroll_agent_sessions(&mut self, parts: &SessionParts, dy: f32) {
        self.agent.sessions.scroll =
            (parts.scroll + dy).clamp(0.0, self.agent_sessions_max_scroll(parts.list));
        self.request_redraw();
    }

    pub(super) fn open_agent_sessions(&mut self) {
        self.dismiss_agent_menu();
        self.dismiss_agent_usage();
        self.agent.sessions.open = true;
        self.focus_agent(Control::Sessions);
        if self.agent.sessions.pending.is_none() {
            self.load_agent_sessions(true);
        }
    }

    pub(super) fn close_agent_sessions(&mut self) {
        self.agent.sessions.open = false;
        self.focus_agent(Control::Sessions);
        self.request_redraw();
    }

    fn load_agent_sessions(&mut self, reset: bool) {
        let sessions = &mut self.agent.sessions;
        if reset {
            sessions.entries.clear();
            sessions.scroll = 0.0;
            sessions.next = None;
        }
        sessions.failed = false;
        sessions.reload = true;
        match self.start_agent_process() {
            Some(true) => {
                let initialize = self.agent.session.initialize();
                self.send_to_codex(initialize);
            }
            Some(false) => self.flush_agent_session_list(),
            None => {
                self.agent.sessions.cancel_pending();
                self.notify_agent_error(t!("agent-disconnected"));
            }
        }
    }

    pub(super) fn flush_agent_session_list(&mut self) {
        if !self.agent.sessions.reload || !self.agent.session.initialized() {
            return;
        }
        let next = self.agent.sessions.next.clone();
        self.agent.sessions.reload = false;
        self.request_agent_session(Operation::List(next));
    }

    pub(super) fn press_agent_session(&mut self, control: Control) {
        match control {
            Control::SessionTab(archived) if archived != self.agent.sessions.archived => {
                self.agent.sessions.archived = archived;
                self.load_agent_sessions(true);
            }
            Control::SessionMore => {
                // Keep the focus on a stable control when the footer changes or disappears.
                self.focus_agent(Control::SessionTab(self.agent.sessions.archived));
                self.load_agent_sessions(self.agent.sessions.failed());
            }
            Control::SessionOpen(index) => {
                let entry = &self.agent.sessions.entries[index];
                if self.agent.session.thread_id() == Some(&entry.id) {
                    self.close_agent_sessions();
                    self.focus_agent(Control::Input);
                } else {
                    self.request_agent_session(Operation::Resume(entry.id.clone()));
                }
            }
            Control::SessionArchive(index) => {
                let id = self.agent.sessions.entries[index].id.clone();
                self.request_agent_session(Operation::Archive(id));
            }
            _ => {}
        }
    }

    fn request_agent_session(&mut self, operation: Operation) {
        let Some(root) = self.agent.root.as_deref() else {
            return;
        };
        let sessions = &mut self.agent.sessions;
        let id = sessions.seq.checked_add(1).unwrap_or(16).max(16);
        let request = match &operation {
            Operation::List(cursor) => list_request(id, root, sessions.archived, cursor.as_deref()),
            Operation::Resume(thread) => self.agent.session.resume_request(id, root, thread),
            Operation::Archive(thread) => archive_request(id, thread, sessions.archived),
        };
        sessions.seq = id;
        sessions.pending = Some(Pending { id, operation });
        sessions.failed = false;
        self.send_to_codex(request);
    }

    pub(super) fn receive_agent_session(&mut self, value: &Json) -> bool {
        if value.get("method").is_some() {
            return false;
        }
        let Some(id) = value.get("id").and_then(Json::as_number) else {
            return false;
        };
        if !self
            .agent
            .sessions
            .pending
            .as_ref()
            .is_some_and(|p| f64::from(p.id) == id)
        {
            return false;
        }
        let Pending { operation, .. } = self.agent.sessions.pending.take().unwrap();
        if let Some(result) = value.get("result") {
            let root = self
                .agent
                .root
                .as_deref()
                .expect("session request has a project");
            match operation {
                Operation::List(cursor) => {
                    if let Some(page) = SessionPage::read(result, root) {
                        let sessions = &mut self.agent.sessions;
                        let mut seen: HashSet<_> =
                            sessions.entries.iter().map(|e| e.id.clone()).collect();
                        sessions.entries.extend(
                            page.entries
                                .into_iter()
                                .filter(|e| seen.insert(e.id.clone())),
                        );
                        sessions.next = page.next.filter(|next| Some(next) != cursor.as_ref());
                    } else {
                        self.agent_session_error(t!("agent-protocol-error"));
                    }
                }
                Operation::Resume(id) => {
                    let previous = self.agent.session.thread_id().map(str::to_owned);
                    match self.agent.session.resume(result, root, &id) {
                        Ok(()) => {
                            let focus = self.agent.sessions.open && self.focus == Focus::AgentPanel;
                            self.replace_agent_chat(previous);
                            self.agent.sessions.open = false;
                            if focus {
                                self.focus_agent(Control::Input);
                            }
                        }
                        Err(error) => {
                            if result
                                .get("thread")
                                .and_then(|thread| thread.get("id"))
                                .and_then(Json::as_str)
                                == Some(&id)
                            {
                                self.send_to_codex(unsubscribe(&id));
                            }
                            self.agent_session_error(error);
                        }
                    }
                }
                Operation::Archive(id) if matches!(result, Json::Object(_)) => {
                    if self.agent.session.thread_id() == Some(&id) && !self.agent.sessions.archived
                    {
                        self.agent.session.clear_conversation();
                        self.replace_agent_chat(Some(id.clone()));
                    }
                    self.agent.sessions.entries.retain(|entry| entry.id != id);
                    if self.focus == Focus::AgentPanel
                        && self.agent.sessions.open
                        && matches!(self.agent.focus, Control::SessionArchive(_))
                    {
                        self.focus_agent(Control::SessionTab(self.agent.sessions.archived));
                    }
                }
                Operation::Archive(_) => {
                    self.agent_session_error(t!("agent-protocol-error"));
                }
            }
        } else {
            let error = value.get("error");
            let detail = error
                .and_then(protocol::error_message)
                .unwrap_or(t!("agent-protocol-error"));
            if let Operation::Resume(thread) = operation
                && error.and_then(|e| e.get("code")).and_then(Json::as_number) == Some(-32600.0)
                && detail
                    .strip_prefix("thread ")
                    .and_then(|s| s.strip_suffix(" already has an active writer"))
                    == Some(&thread)
            {
                self.agent_session_error(format!(
                    "{}\n{detail}",
                    t!("agent-session-writer-conflict")
                ));
            } else {
                self.agent_session_error(detail);
            }
        }
        self.request_redraw();
        true
    }

    fn agent_session_error(&mut self, error: impl Into<String>) {
        self.agent.sessions.failed = true;
        self.notify_agent_error(error);
    }

    pub(super) fn new_agent_chat(&mut self) {
        self.dismiss_agent_menu();
        let previous = self.agent.session.thread_id().map(str::to_owned);
        if previous.is_none() {
            self.agent.draft = TextField::multiline();
            self.agent.context = None;
            self.agent.images.clear();
        }
        self.agent.sessions.drafts.remove(&None);
        self.agent.sessions.open = false;
        // Reuse the process that owns the persisted threads. Restarting it here can
        // race its teardown when the user immediately reopens an earlier chat.
        self.agent.session.clear_conversation();
        self.replace_agent_chat(previous);
    }

    fn save_agent_draft(&mut self, key: Option<String>) {
        let agent = &mut self.agent;
        if !agent.draft.text().is_empty() || agent.context.is_some() || !agent.images.is_empty() {
            let draft = (
                std::mem::take(&mut agent.draft),
                agent.context.take(),
                std::mem::take(&mut agent.images),
            );
            agent.sessions.drafts.insert(key, draft);
        }
    }

    fn replace_agent_chat(&mut self, previous: Option<String>) {
        if let Some(id) = &previous
            && self.agent.session.initialized()
        {
            self.send_to_codex(unsubscribe(id));
        }
        self.save_agent_draft(previous);
        let agent = &mut self.agent;
        let mut replacement = Agent {
            open: agent.open,
            image_epoch: agent.image_epoch.wrapping_add(1),
            focus: agent.focus,
            width: agent.width,
            available_width: agent.available_width,
            root: agent.root.take(),
            generation: agent.generation,
            process: agent.process.take(),
            sessions: std::mem::take(&mut agent.sessions),
            session: std::mem::take(&mut agent.session),
            ..Agent::default()
        };
        if let Some((draft, context, images)) = replacement
            .sessions
            .drafts
            .remove(&replacement.session.thread_id().map(str::to_owned))
        {
            replacement.draft = draft;
            replacement.context = context;
            replacement.images = images;
        }
        self.agent = replacement;
        self.ime.field_preedit.clear();
    }
}
