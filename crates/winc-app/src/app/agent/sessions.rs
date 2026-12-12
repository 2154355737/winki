//! State, geometry and input for the session list inside the Agent dock.

use std::collections::HashMap;

use super::protocol::{
    SessionEntry, SessionPage, SessionTitle, archive_request, list_request, unsubscribe,
};
use super::*;

const TAB_HEIGHT: f32 = 28.0;
const TAB_WIDTH: f32 = 76.0;
const CHAT_TAB_MIN: f32 = 70.0;
const CHAT_CLOSE_WIDTH: f32 = 20.0;
const CHAT_CLOSE_INSET: f32 = 3.0;
pub(crate) const CHAT_TAB_LABEL_START: f32 = 7.0;
pub(crate) const CHAT_TAB_LABEL_END: f32 = CHAT_CLOSE_WIDTH + 2.0 * CHAT_CLOSE_INSET;
const ROW: f32 = 28.0;
const ACTION_WIDTH: f32 = 32.0;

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
    discovering_worktrees: bool,
    worktrees: Vec<PathBuf>,
    parked: HashMap<u64, Box<Chat>>,
    threads: HashMap<String, u64>,
    closed_drafts: HashMap<String, Draft>,
    tabs: Vec<ChatTab>,
    active: u64,
    next_tab: u64,
    tab_offset: Option<usize>,
    resume_after_init: Option<Resume>,
}

type Draft = (
    TextField,
    Option<(String, String)>,
    Vec<images::Attachment>,
    Vec<(String, String)>,
);

struct ChatTab {
    key: u64,
    thread: Option<String>,
    permission: Permission,
}

impl Default for Sessions {
    fn default() -> Self {
        Self {
            open: false,
            archived: false,
            entries: Vec::new(),
            failed: false,
            next: None,
            scroll: 0.0,
            pending: None,
            seq: 0,
            reload: false,
            discovering_worktrees: false,
            worktrees: Vec::new(),
            parked: HashMap::new(),
            threads: HashMap::new(),
            closed_drafts: HashMap::new(),
            tabs: vec![ChatTab {
                key: 0,
                thread: None,
                permission: Permission::default(),
            }],
            active: 0,
            next_tab: 1,
            tab_offset: None,
            resume_after_init: None,
        }
    }
}

struct Pending {
    id: u32,
    operation: Operation,
}

enum Operation {
    List(Option<String>, Vec<PathBuf>),
    Resume(Resume),
    Archive(String),
    Inspect {
        id: String,
        parent: String,
        root: PathBuf,
    },
}

struct Resume {
    id: String,
    title: SessionTitle,
    permission: Permission,
    root: PathBuf,
}

impl Sessions {
    pub(super) fn track_worktree(&mut self, path: PathBuf) {
        if !self.worktrees.contains(&path) {
            self.worktrees.push(path);
        }
    }

    pub(crate) fn active_tab(&self) -> u64 {
        self.active
    }

    fn tab(&self, key: u64) -> Option<&ChatTab> {
        self.tabs.iter().find(|tab| tab.key == key)
    }

    fn add_tab(&mut self, thread: Option<String>, permission: Permission) -> u64 {
        let key = self.next_tab;
        self.next_tab += 1;
        if let Some(id) = &thread {
            self.threads.insert(id.clone(), key);
        }
        self.tabs.push(ChatTab {
            key,
            thread,
            permission,
        });
        key
    }

    pub(super) fn thread_tab(&self, id: &str) -> Option<u64> {
        self.threads.get(id).copied()
    }

    pub(super) fn parked_chat(&mut self, tab: u64) -> Option<&mut Chat> {
        self.parked.get_mut(&tab).map(Box::as_mut)
    }

    pub(super) fn parked_chats(&mut self) -> impl Iterator<Item = (u64, &mut Chat)> {
        self.parked
            .iter_mut()
            .map(|(tab, chat)| (*tab, chat.as_mut()))
    }

    fn update_tab(&mut self, key: u64, permission: Permission, thread: Option<String>) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.key == key) else {
            return;
        };
        tab.permission = permission;
        if let Some(thread) = thread {
            self.threads.insert(thread.clone(), key);
            if let Some(previous) = tab.thread.replace(thread) {
                self.threads.remove(&previous);
            }
        }
    }

    pub(super) fn has_tab(&self, key: u64) -> bool {
        self.tab(key).is_some()
    }

    pub(super) fn has_tab_overflow(&self, row: Rect) -> bool {
        self.tabs.len() > tab_capacity(row.w)
    }

    fn tab_page(&self, row: Rect) -> (usize, usize) {
        let count = if self.has_tab_overflow(row) {
            tab_capacity(row.w - TAB_HEIGHT - AGENT_GAP)
        } else {
            self.tabs.len()
        };
        let active = self
            .tabs
            .iter()
            .position(|tab| tab.key == self.active)
            .unwrap_or(0);
        let start = self.tab_offset.unwrap_or(active / count * count);
        (start.min((self.tabs.len() - 1) / count * count), count)
    }

    pub(super) fn tab_controls(
        &self,
        row: Rect,
        mut measure: impl FnMut(u64) -> f32,
    ) -> Vec<(Control, Rect)> {
        let (start, count) = self.tab_page(row);
        let page = &self.tabs[start..(start + count).min(self.tabs.len())];
        let overflow = self.has_tab_overflow(row);
        let more = if overflow {
            TAB_HEIGHT + AGENT_GAP
        } else {
            0.0
        };
        let room = (row.w - more - (page.len() - 1) as f32 * AGENT_GAP).max(0.0);
        let minimum = CHAT_TAB_MIN.min(room / page.len() as f32);
        let extra: Vec<_> = page
            .iter()
            .map(|tab| {
                (measure(tab.key) + CHAT_TAB_LABEL_START + CHAT_TAB_LABEL_END)
                    .ceil()
                    .max(minimum)
                    - minimum
            })
            .collect();
        // Keep the minimum of every card; only compress the part needed for longer titles.
        let wanted: f32 = extra.iter().sum();
        let share = if wanted > 0.0 {
            ((room - minimum * page.len() as f32) / wanted).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let y = row.y + (row.h - TAB_HEIGHT) / 2.0;
        let mut x = row.x;
        let mut controls = Vec::with_capacity(page.len() * 2 + usize::from(overflow));
        for (tab, extra) in page.iter().zip(extra) {
            let rect = Rect::new(x, y, minimum + extra * share, TAB_HEIGHT);
            controls.push((Control::ChatTab(tab.key), rect));
            let close = Rect::new(
                rect.right() - CHAT_CLOSE_INSET - CHAT_CLOSE_WIDTH,
                y + (TAB_HEIGHT - CHAT_CLOSE_WIDTH) / 2.0,
                CHAT_CLOSE_WIDTH,
                CHAT_CLOSE_WIDTH,
            );
            controls.push((Control::ChatClose(tab.key), close.intersect(rect)));
            x = rect.right() + AGENT_GAP;
        }
        if overflow {
            controls.push((
                Control::ChatMore,
                Rect::new(row.right() - TAB_HEIGHT, y, TAB_HEIGHT, TAB_HEIGHT),
            ));
        }
        controls
    }

    pub(crate) fn loading(&self) -> bool {
        self.pending.is_some()
            || self.reload
            || self.resume_after_init.is_some()
            || self.discovering_worktrees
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
        self.resume_after_init.is_some()
            || self
                .pending
                .as_ref()
                .is_some_and(|p| !matches!(p.operation, Operation::List(..)))
    }

    pub(super) fn cancel_pending(&mut self) {
        let pending = self.pending.take().is_some();
        let reload = std::mem::take(&mut self.reload);
        self.failed |= pending || reload || self.resume_after_init.take().is_some();
    }
}

fn tab_capacity(width: f32) -> usize {
    (((width + AGENT_GAP) / (CHAT_TAB_MIN + AGENT_GAP)) as usize).max(1)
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
        let y = card.y + TOP_BAR + CHAT_ROW + 6.0;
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
            .flat_map(|p| p.controls.into_iter().filter(|(c, _)| c.in_chat_bar()))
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
            Control::Maximize | Control::New | Control::Sessions | Control::SessionTab(_)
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
        if self.agent.sessions.pending.is_none() && !self.agent.sessions.discovering_worktrees {
            if let (Some(root), Some(proxy)) = (self.agent.root.clone(), self.link.proxy.clone()) {
                self.agent.sessions.discovering_worktrees = true;
                let epoch = self.agent.project_epoch;
                winc_editor::background::spawn_blocking(move || {
                    let paths = super::worktree::known(&root);
                    let _ =
                        proxy.send_event(crate::app::UserEvent::AgentWorktreesFound(epoch, paths));
                });
            } else {
                self.load_agent_sessions(true);
            }
        }
    }

    pub(in crate::app) fn agent_worktrees_found(&mut self, epoch: u64, paths: Vec<PathBuf>) {
        if epoch != self.agent.project_epoch || self.agent.root.as_deref() != self.agent_root() {
            return;
        }
        self.agent.sessions.discovering_worktrees = false;
        for path in paths {
            self.agent.sessions.track_worktree(path);
        }
        if self.agent.sessions.open && self.agent.sessions.pending.is_none() {
            self.load_agent_sessions(true);
        }
        self.request_redraw();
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
                self.initialize_agent_server();
            }
            Some(false) => self.flush_agent_session_list(),
            None => {
                self.agent.sessions.cancel_pending();
                self.notify_agent_error(t!("agent-disconnected"));
            }
        }
    }

    pub(super) fn flush_agent_session_list(&mut self) {
        if !self.agent.connection.initialized() {
            return;
        }
        if let Some(resume) = self.agent.sessions.resume_after_init.take() {
            self.request_agent_session(Operation::Resume(resume));
            return;
        }
        if !self.agent.sessions.reload {
            return;
        }
        let next = self.agent.sessions.next.clone();
        self.agent.sessions.reload = false;
        let roots = self
            .agent
            .root
            .iter()
            .chain(self.agent.sessions.worktrees.iter())
            .cloned()
            .collect();
        self.request_agent_session(Operation::List(next, roots));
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
                let id = entry.id.clone();
                let title = entry.title.clone();
                let root = entry.root.clone();
                if let Some(key) = self.agent.sessions.thread_tab(&id) {
                    if self
                        .agent
                        .chat_at(key)
                        .is_some_and(|chat| chat.session.connected())
                    {
                        self.agent.sessions.open = false;
                    }
                    self.press_chat_tab(key, false);
                } else {
                    let permission = self
                        .agent
                        .chat
                        .session
                        .preferences
                        .permission
                        .safe_default();
                    self.request_agent_resume(Resume {
                        id,
                        title,
                        permission,
                        root,
                    });
                }
            }
            Control::SessionArchive(index) => {
                let id = self.agent.sessions.entries[index].id.clone();
                self.request_agent_session(Operation::Archive(id));
            }
            _ => {}
        }
    }

    pub(super) fn agent_subagent(
        &self,
        key: u64,
        index: usize,
    ) -> Option<&protocol::subagents::Member> {
        self.agent
            .chat
            .session
            .history
            .iter()
            .filter_map(|m| m.activity.as_ref())
            .find(|a| a.key == key)?
            .collaboration
            .as_ref()?
            .members
            .get(index)
    }

    pub(super) fn open_agent_subagent(&mut self, key: u64, index: usize) {
        let Some(member) = self.agent_subagent(key, index) else {
            return;
        };
        let id = member.id.clone();
        if let Some(tab) = self.agent.sessions.thread_tab(&id) {
            self.press_chat_tab(tab, false);
            return;
        }
        let Some(parent) = self.agent.chat.session.thread_id().map(str::to_owned) else {
            return;
        };
        let Some(root) = self.agent_chat_root().map(Path::to_path_buf) else {
            return;
        };
        self.request_agent_session(Operation::Inspect { id, parent, root });
    }

    pub(super) fn refresh_subagent_view(&mut self) {
        let (Some(parent), Some(id), Some(root)) = (
            self.agent.chat.subagent_parent.clone(),
            self.agent
                .sessions
                .tab(self.agent.sessions.active_tab())
                .and_then(|tab| tab.thread.clone()),
            self.agent_chat_root().map(Path::to_path_buf),
        ) else {
            return;
        };
        self.request_agent_session(Operation::Inspect { id, parent, root });
    }

    pub(super) fn open_subagent_parent(&mut self) {
        if let Some(tab) = self
            .agent
            .chat
            .subagent_parent
            .as_deref()
            .and_then(|id| self.agent.sessions.thread_tab(id))
        {
            self.press_chat_tab(tab, false);
        }
    }

    pub(super) fn prepare_subagent_action(
        &mut self,
        key: u64,
        index: usize,
        action: SubagentAction,
    ) {
        let Some(member) = self.agent_subagent(key, index) else {
            return;
        };
        let prompt = action.instruction(&member.id);
        // Prepare an explicit user request, never overwrite a draft or pretend a
        // model-owned lifecycle operation is a direct App Server RPC.
        let draft = self.agent.chat.draft.text();
        let text = if draft.is_empty() {
            prompt
        } else {
            format!("{draft}\n\n{prompt}")
        };
        self.agent.chat.draft.set_text(&text);
        self.focus_agent(Control::Input);
    }

    fn request_agent_session(&mut self, operation: Operation) {
        let Some(_) = self.agent.root else {
            return;
        };
        let sessions = &mut self.agent.sessions;
        let id = sessions.seq.checked_add(1).unwrap_or(16).max(16);
        let request = match &operation {
            Operation::List(cursor, roots) => {
                list_request(id, roots, sessions.archived, cursor.as_deref())
            }
            Operation::Resume(resume) => {
                Session::resume_request(id, &resume.root, &resume.id, resume.permission)
            }
            Operation::Archive(thread) => archive_request(id, thread, sessions.archived),
            Operation::Inspect { id: thread, .. } => protocol::request(
                id,
                "thread/read",
                protocol::obj([
                    ("threadId", protocol::s(thread)),
                    ("includeTurns", Json::Bool(true)),
                ]),
            ),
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
            match operation {
                Operation::List(cursor, roots) => {
                    if let Some(page) = SessionPage::read(result, &roots) {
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
                Operation::Inspect { id, parent, root } => {
                    let mut session = Session::default();
                    match session.view_subagent(result, &root, &id, &parent) {
                        Ok(()) => {
                            let key = if let Some(key) = self.agent.sessions.thread_tab(&id) {
                                self.select_agent_tab(key);
                                key
                            } else {
                                self.add_agent_chat(Some(id.clone()), Permission::ReadOnly)
                            };
                            self.agent.chat.session = session;
                            self.agent.chat.subagent_parent = Some(parent);
                            self.agent.chat.worktree =
                                (self.agent.root.as_ref() != Some(&root)).then_some(root);
                            self.sync_agent_tab(key);
                            self.agent.sessions.open = false;
                            self.focus_agent(Control::SubagentParent);
                        }
                        Err(error) => self.agent_session_error(error),
                    }
                }
                Operation::Resume(resume) => {
                    let id = resume.id;
                    let open_tab = self.agent.sessions.thread_tab(&id);
                    let title = open_tab
                        .and_then(|key| self.agent.chat_at(key).map(|chat| &chat.session.title))
                        .or_else(|| {
                            self.agent
                                .sessions
                                .entries
                                .iter()
                                .find(|entry| entry.id == id)
                                .map(|entry| &entry.title)
                        })
                        .cloned()
                        .unwrap_or(resume.title);
                    let mut session = Session::default();
                    session.sync_connection(&self.agent.connection);
                    match session.resume(result, &resume.root, &id, resume.permission, title) {
                        Ok(()) => {
                            let key = if let Some(key) = open_tab {
                                self.select_agent_tab(key);
                                key
                            } else {
                                self.add_agent_chat(Some(id.clone()), resume.permission)
                            };
                            session.inherit_queue(&mut self.agent.chat.session);
                            self.agent.chat.session = session;
                            if self.agent.chat.session.history.is_empty() {
                                self.load_agent_history(false);
                            }
                            self.agent.chat.worktree = (self.agent.root.as_ref()
                                != Some(&resume.root))
                            .then_some(resume.root);
                            if let Some((draft, context, images, references)) =
                                self.agent.sessions.closed_drafts.remove(&id)
                            {
                                self.agent.chat.draft = draft;
                                self.agent.chat.context = context;
                                self.agent.chat.images = images;
                                self.agent.chat.references = references;
                            }
                            self.sync_agent_tab(key);
                            self.agent.sessions.open = false;
                            if matches!(self.focus, Focus::Agent | Focus::AgentPanel) {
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
                    if !self.agent.sessions.archived {
                        if let Some(key) = self
                            .agent
                            .sessions
                            .tabs
                            .iter()
                            .find(|tab| tab.thread.as_deref() == Some(&id))
                            .map(|tab| tab.key)
                        {
                            if self.agent.sessions.active == key {
                                self.fallback_agent_tab(key);
                            }
                            self.remove_agent_tab(key);
                        }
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
            if let Operation::Resume(resume) = operation
                && error.and_then(|e| e.get("code")).and_then(Json::as_number) == Some(-32600.0)
                && detail
                    .strip_prefix("thread ")
                    .and_then(|s| s.strip_suffix(" already has an active writer"))
                    == Some(&resume.id)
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

    pub(super) fn new_agent_chat(&mut self) -> u64 {
        let permission = self
            .agent
            .chat
            .session
            .preferences
            .permission
            .for_new_chat(&self.config);
        let key = self.add_agent_chat(None, permission);
        self.agent.sessions.open = false;
        key
    }

    fn add_agent_chat(&mut self, thread: Option<String>, permission: Permission) -> u64 {
        let key = self.agent.sessions.add_tab(thread, permission);
        let mut chat = Box::<Chat>::default();
        chat.session.preferences.permission = permission;
        self.agent.sessions.parked.insert(key, chat);
        self.select_agent_tab(key);
        key
    }

    pub(crate) fn agent_chat_title(&self, key: u64) -> std::borrow::Cow<'_, str> {
        let Some(chat) = self.agent.chat_at(key) else {
            return t!("agent-new").into();
        };
        if let Some(title) = chat.session.title.name() {
            return title.into();
        }
        if chat.worktree.is_some() || chat.worktree_requested {
            t!("agent-new-worktree").into()
        } else {
            t!("agent-new").into()
        }
    }

    pub(super) fn update_agent_thread_title(
        &mut self,
        thread: &str,
        tab: Option<u64>,
        name: Option<&str>,
    ) {
        let tab_changed = tab
            .and_then(|key| self.agent.chat_at_mut(key))
            .is_some_and(|chat| chat.session.title.set_name(name));
        let entry_changed = self
            .agent
            .sessions
            .entries
            .iter_mut()
            .find(|entry| entry.id == thread)
            .is_some_and(|entry| entry.title.set_name(name));
        if self.agent.open && (tab_changed || entry_changed) {
            self.request_redraw();
        }
    }

    pub(super) fn sync_agent_tab(&mut self, key: u64) {
        let (permission, thread) = {
            let Some(chat) = self.agent.chat_at(key) else {
                return;
            };
            let tab = self.agent.sessions.tab(key).expect("open tab");
            (
                chat.session.preferences.permission,
                chat.session
                    .thread_id()
                    .filter(|id| Some(*id) != tab.thread.as_deref())
                    .map(str::to_owned),
            )
        };
        self.agent.sessions.update_tab(key, permission, thread);
    }

    pub(super) fn press_chat_tab(&mut self, key: u64, close: bool) {
        let tabs = &self.agent.sessions;
        let Some(tab) = tabs.tab(key) else { return };
        if close {
            if self.agent.chat_at(key).is_some_and(Chat::busy) {
                return;
            }
            if key == tabs.active {
                self.fallback_agent_tab(key);
            }
            self.remove_agent_tab(key);
            self.focus_agent(Control::Input);
            return;
        }
        if let Some(id) = &tab.thread
            && let Some(chat) = self.agent.chat_at(key)
            && !chat.session.connected()
            && chat.subagent_parent.is_none()
        {
            let id = id.clone();
            let title = chat.session.title.clone();
            let permission = tab.permission;
            self.select_agent_tab(key);
            if let Some(root) = self.agent_chat_root().map(Path::to_path_buf) {
                self.request_agent_resume(Resume {
                    id,
                    title,
                    permission,
                    root,
                });
            }
        } else {
            self.select_agent_tab(key);
        }
        self.focus_agent(Control::Input);
    }
    pub(super) fn next_agent_tab_page(&mut self, row: Rect) {
        let tabs = &mut self.agent.sessions;
        let (start, count) = tabs.tab_page(row);
        tabs.tab_offset = Some(if start + count < tabs.tabs.len() {
            start + count
        } else {
            0
        });
    }

    pub(super) fn reopen_agent_tab_if_disconnected(&mut self) -> bool {
        if self.agent.chat.session.thread_id().is_none()
            && self
                .agent
                .sessions
                .tab(self.agent.sessions.active)
                .is_some_and(|tab| tab.thread.is_some())
        {
            if !self.agent.sessions.loading() {
                self.press_chat_tab(self.agent.sessions.active, false);
            }
            return true;
        }
        false
    }

    fn request_agent_resume(&mut self, resume: Resume) {
        match self.start_agent_process() {
            Some(_) if self.agent.connection.initialized() => {
                self.request_agent_session(Operation::Resume(resume))
            }
            Some(start) => {
                self.agent.sessions.resume_after_init = Some(resume);
                if start {
                    self.initialize_agent_server();
                }
            }
            None => self.agent_session_error(t!("agent-disconnected")),
        }
    }

    fn fallback_agent_tab(&mut self, old: u64) {
        let tabs = &self.agent.sessions.tabs;
        let index = tabs
            .iter()
            .position(|tab| tab.key == old)
            .expect("existing chat tab");
        let next = tabs
            .get(index + 1)
            .or_else(|| index.checked_sub(1).and_then(|i| tabs.get(i)));
        if let Some(tab) = next {
            self.select_agent_tab(tab.key);
        } else {
            self.new_agent_chat();
        }
    }

    fn remove_agent_tab(&mut self, key: u64) {
        self.cancel_agent_terminals(Some(key));
        let tabs = &mut self.agent.sessions;
        let Some(mut chat) = tabs.parked.remove(&key) else {
            return;
        };
        if let Some(thread) = tabs.tab(key).and_then(|tab| tab.thread.clone()) {
            tabs.threads.remove(&thread);
            if !chat.draft.text().is_empty() || chat.context.is_some() || !chat.images.is_empty() {
                let draft = (
                    std::mem::take(&mut chat.draft),
                    chat.context.take(),
                    std::mem::take(&mut chat.images),
                    std::mem::take(&mut chat.references),
                );
                tabs.closed_drafts.insert(thread.clone(), draft);
            }
        }
        tabs.tabs.retain(|tab| tab.key != key);
        tabs.tab_offset = None;
        if chat.subagent_parent.is_none()
            && let Some(id) = chat.session.thread_id()
        {
            self.send_to_codex(unsubscribe(id));
        }
    }

    fn select_agent_tab(&mut self, key: u64) {
        let old = self.agent.sessions.active;
        if key != old {
            let Some(mut next) = self.agent.sessions.parked.remove(&key) else {
                return;
            };
            self.dismiss_agent_menu();
            self.dismiss_agent_usage();
            self.sync_agent_tab(old);
            next.session.sync_connection(&self.agent.connection);
            let previous = std::mem::replace(&mut self.agent.chat, next);
            let tabs = &mut self.agent.sessions;
            tabs.parked.insert(old, previous);
            tabs.active = key;
            tabs.tab_offset = None;
            self.ime.field_preedit.clear();
            if matches!(self.pointer.drag, super::super::Drag::AgentText { .. }) {
                self.pointer.drag = super::super::Drag::None;
            }
        }
    }
}

impl Agent {
    pub(super) fn chat_at(&self, key: u64) -> Option<&Chat> {
        if self.sessions.active == key {
            Some(&self.chat)
        } else {
            self.sessions.parked.get(&key).map(Box::as_ref)
        }
    }

    pub(super) fn chat_at_mut(&mut self, key: u64) -> Option<&mut Chat> {
        if self.sessions.active == key {
            Some(&mut self.chat)
        } else {
            self.sessions.parked.get_mut(&key).map(Box::as_mut)
        }
    }

    pub(super) fn chats_mut(&mut self) -> impl Iterator<Item = (u64, &mut Chat)> {
        std::iter::once((self.sessions.active, self.chat.as_mut())).chain(
            self.sessions
                .parked
                .iter_mut()
                .map(|(key, chat)| (*key, chat.as_mut())),
        )
    }
}
