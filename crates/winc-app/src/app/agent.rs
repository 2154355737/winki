//! 每个窗口的 Agent 面板与本地 Codex 会话。权限状态和文件写入仍由 Codex 管理。

pub(crate) mod images;
mod interaction;
mod layout;
mod links;
mod menus;
pub(crate) mod outline;
mod protocol;
mod runtime;
mod sessions;
mod terminal;
mod titles;
mod transcript;
mod transport;
mod worktree;

pub(crate) use layout::AGENT_BUTTON;
pub(crate) use layout::{USAGE_BAR, USAGE_PAD, USAGE_ROW, USAGE_RULE};
pub(crate) use runtime::ChatActivity;
pub(crate) use sessions::{CHAT_TAB_LABEL_END, CHAT_TAB_LABEL_START, SessionParts};
pub(in crate::app) use transport::valid_program_path;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use cpui_render::Rect;
use winc_config::Json;
use winc_i18n::t;

use super::{App, Clock, Focus};
use crate::field::TextField;
use crate::theme::TOP_BAR;

use protocol::Session;

pub(crate) use protocol::subagents::Action as SubagentAction;
pub(crate) use protocol::{
    Activity, ActivityState, AnsweredQuestion, Approval, ApprovalState, ContextUsage, Development,
    EditKind, FilePatch, LineCounts, Message, Permission, Progress, Role, StepState, ToolKind,
    UserInput, effort_label,
};
pub(in crate::app) use protocol::{Model, ModelCatalog};
pub(crate) use transcript::{TextBlock, TextHit, TextKey};

const AGENT_GAP: f32 = 4.0;
const CHAT_ROW: f32 = 30.0;

/// 面板中可操作的控件，按 Tab 顺序排列。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Control {
    Divider,
    Maximize,
    New,
    Sessions,
    Close,
    ChatTab(u64),
    ChatClose(u64),
    ChatMore,
    SessionTab(bool),
    SessionOpen(usize),
    SessionArchive(usize),
    SessionMore,
    Context,
    Image(usize),
    HistoryImage(usize),
    ActivityImage(u64),
    RemoveImage(usize),
    #[default]
    Input,
    Quick,
    Model,
    Plan,
    Permission,
    Usage,
    Voice,
    Send,
    Enqueue,
    Queued(u64),
    RemoveQueued(u64),
    Deny(u64),
    Allow(u64),
    Approval(u64),
    Summary(u64),
    Changes(u64),
    FilePreview(u64, usize),
    FileDiff(u64, usize),
    Link(u64, usize),
    Group(u64),
    Activity(u64),
    CopyCommand(u64),
    SubagentOpen(u64, usize),
    SubagentAction(u64, usize, SubagentAction),
    SubagentParent,
    SubagentRefresh,
    AnswerChoice(u64, usize, usize),
    AnswerText(u64, usize),
    AnswerPage(u64, usize),
    ContinueAnswers(u64, usize),
    SubmitAnswers(u64),
    Transcript,
    Bubble(u64),
    CopyBubble(u64),
    RestoreDraft(u64),
    Outline,
    OutlineEntry(usize),
    OutlinePin,
}

/// 绘制、鼠标和键盘共用的面板布局。
pub(crate) struct Parts {
    pub(crate) chat_row: Rect,
    pub(crate) history: Rect,
    pub(crate) outline: Rect,
    pub(crate) terminal_status: Rect,
    pub(crate) composer: Rect,
    pub(crate) input: Rect,
    pub(crate) images: Rect,
    pub(crate) queue: Rect,
    pub(crate) controls: Vec<(Control, Rect)>,
}

pub(crate) struct Agent {
    pub(crate) chat: Box<Chat>,
    pub(crate) open: bool,
    pub(crate) maximized: bool,
    pub(crate) indicator_due: Option<Instant>,
    pub(crate) welcome_motion: Option<(u64, Clock)>,
    project_epoch: u64,
    pub(crate) focus: Control,
    keyboard_focus: bool,
    usage_open: bool,
    usage_scroll: f32,
    pub(crate) sessions: sessions::Sessions,
    width: Option<f32>,
    available_width: f32,
    root: Option<PathBuf>,
    generation: u64,
    process: Option<Sender<Json>>,
    connection: Session,
    rpc: runtime::Requests,
    title_jobs: titles::Jobs,
    terminal_jobs: std::collections::HashMap<u16, terminal::Job>,
    terminal_requests: HashMap<u64, terminal::Pending>,
    next_terminal_request: u64,
}

impl Default for Agent {
    fn default() -> Self {
        Self {
            chat: Box::default(),
            open: false,
            maximized: false,
            indicator_due: None,
            welcome_motion: None,
            project_epoch: 0,
            focus: Control::Input,
            keyboard_focus: false,
            usage_open: false,
            usage_scroll: 0.0,
            sessions: sessions::Sessions::default(),
            width: None,
            available_width: 0.0,
            root: None,
            generation: 0,
            process: None,
            connection: Session::default(),
            rpc: runtime::Requests::default(),
            title_jobs: titles::Jobs::default(),
            terminal_jobs: Default::default(),
            terminal_requests: HashMap::new(),
            next_terminal_request: 0,
        }
    }
}

/// Live state for a single conversation. Only the selected chat is rendered.
pub(crate) struct Chat {
    pub(crate) draft: TextField,
    pub(crate) images: Vec<images::Attachment>,
    pub(crate) history_images: Vec<images::Attachment>,
    pub(crate) message_images: HashMap<u64, images::MessageImages>,
    image_loading: HashSet<PathBuf>,
    image_scroll: f32,
    pub(crate) queue_scroll: f32,
    pending_images: usize,
    pub(crate) context: Option<(String, String)>,
    pub(super) references: Vec<(String, String)>,
    /// 离会话末尾的距离。新回复到达时只在用户原本位于末尾时跟随。
    pub(crate) from_end: f32,
    pub(crate) max_scroll: f32,
    pub(crate) expanded: HashSet<Control>,
    /// 对话内容坐标；滚动偏移在绘制和命中时统一换算。
    pub(crate) transcript_controls: Vec<(Control, Rect)>,
    pub(crate) transcript_links: HashMap<Control, Arc<str>>,
    pub(crate) transcript_anchor: Option<(Control, f32)>,
    pub(crate) history_anchor: Option<(TextKey, f32)>,
    pub(crate) reveal_approval: bool,
    pub(crate) reveal_user_input: bool,
    pub(crate) input_lines: usize,
    pub(crate) footer_widths: [f32; 2],
    pub(crate) transcript_text: transcript::Selection,
    pub(crate) bubbles: Vec<(u64, Rect)>,
    pub(crate) bubble_actions: Vec<(Control, Rect)>,
    pub(crate) outline: outline::Outline,
    pub(crate) session: Session,
    pub(crate) markdown: crate::view::AgentMarkdown,
    pub(crate) rows: crate::view::AgentRows,
    pub(crate) subagent_parent: Option<String>,
    worktree: Option<PathBuf>,
    worktree_requested: bool,
    worktree_prompt: Option<(String, String)>,
    stop_pending: bool,
    /// Last dedicated task terminal; never points at a user shell.
    terminal: Option<u16>,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            draft: TextField::multiline(),
            images: Vec::new(),
            history_images: Vec::new(),
            message_images: HashMap::new(),
            image_loading: HashSet::new(),
            image_scroll: 0.0,
            queue_scroll: 0.0,
            pending_images: 0,
            context: None,
            references: Vec::new(),
            from_end: 0.0,
            max_scroll: 0.0,
            expanded: HashSet::new(),
            transcript_controls: Vec::new(),
            transcript_links: HashMap::new(),
            transcript_anchor: None,
            history_anchor: None,
            reveal_approval: false,
            reveal_user_input: false,
            input_lines: 1,
            footer_widths: [124.0, AGENT_BUTTON],
            transcript_text: transcript::Selection::default(),
            bubbles: Vec::new(),
            bubble_actions: Vec::new(),
            outline: outline::Outline::default(),
            session: Session::default(),
            markdown: crate::view::AgentMarkdown::default(),
            rows: crate::view::AgentRows::default(),
            subagent_parent: None,
            worktree: None,
            worktree_requested: false,
            worktree_prompt: None,
            stop_pending: false,
            terminal: None,
        }
    }
}

#[cfg(test)]
impl Agent {
    pub(in crate::app) fn set_pending_worktree_for_test(&mut self, prompt: &str) {
        self.chat.worktree_prompt = Some((prompt.into(), prompt.into()));
    }

    pub(in crate::app) fn prime_rpc(&mut self) {
        self.connection.initialize();
        self.chat.session.sync_connection(&self.connection);
    }

    pub(in crate::app) fn capture_rpc(&mut self) -> std::sync::mpsc::Receiver<Json> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.process = Some(tx);
        rx
    }
}

impl App {
    pub(crate) fn agent_welcome_progress(&mut self) -> f32 {
        if !self.animations_on() {
            self.agent.welcome_motion = None;
            return 1.0;
        }
        let tab = self.agent.sessions.active_tab();
        let (_, clock) = match self.agent.welcome_motion {
            Some(motion) if motion.0 == tab => motion,
            _ => *self
                .agent
                .welcome_motion
                .insert((tab, Clock::new(Duration::from_millis(520)))),
        };
        if !clock.done() {
            self.agent.indicator_due = Some(Instant::now() + Duration::from_millis(16));
        }
        clock.progress()
    }

    pub(crate) fn agent_enabled(&self) -> bool {
        self.config.agent_enabled == Some(true)
    }

    pub(in crate::app) fn agent_server_running(&self) -> bool {
        self.agent.process.is_some()
    }

    pub(in crate::app) fn agent_model_catalog(&self) -> (ModelCatalog, &[Model]) {
        let preferences = &self.agent.connection.preferences;
        (preferences.catalog, &preferences.models)
    }

    pub(crate) fn agent_root(&self) -> Option<&Path> {
        self.editor.root().filter(|root| {
            #[cfg(windows)]
            if matches!(
                root.components().next(),
                Some(std::path::Component::Prefix(prefix))
                    if matches!(prefix.kind(),
                        std::path::Prefix::UNC(..) | std::path::Prefix::VerbatimUNC(..)
                    )
            ) {
                // Windows 也能直接打开以 UNC 表示的 WSL 目录，不把它交给本机的 Agent。
                return false;
            }
            root.to_str().is_some() && !winc_backend::is_remote(root)
        })
    }

    pub(crate) fn agent_chat_root(&self) -> Option<&Path> {
        self.agent
            .chat
            .worktree
            .as_deref()
            .or_else(|| self.agent_root())
    }

    fn reset_agent(&mut self, open: bool) {
        self.cancel_agent_terminals(None);
        self.dismiss_agent_menu();
        let generation = self.agent.generation.wrapping_add(1);
        if self.focus == Focus::Agent {
            self.ime.field_preedit.clear();
        }
        let mut preferences = std::mem::take(&mut self.agent.chat.session.preferences);
        preferences.disconnect();
        preferences.permission = preferences.permission.for_new_chat(&self.config);
        preferences.catalog = ModelCatalog::Idle;
        self.agent = Agent {
            open,
            project_epoch: self.agent.project_epoch.wrapping_add(1),
            width: self.agent.width,
            root: open
                .then(|| self.agent_root().map(Path::to_path_buf))
                .flatten(),
            generation,
            ..Agent::default()
        };
        self.agent.chat.session.preferences = preferences;
    }

    pub(in crate::app) fn toggle_agent(&mut self) {
        if !self.agent_enabled() {
            return;
        }
        self.agent.open = !self.agent.open;
        if self.agent.open {
            if self.agent.root.is_none() {
                self.agent.chat.session.preferences.permission = self
                    .agent
                    .chat
                    .session
                    .preferences
                    .permission
                    .for_new_chat(&self.config);
            }
            self.agent.root = self.agent_root().map(Path::to_path_buf);
            self.focus_agent(Control::Input);
        } else {
            self.agent.maximized = false;
            self.agent.sessions.open = false;
            self.dismiss_agent_menu();
            if matches!(self.focus, Focus::Agent | Focus::AgentPanel) {
                self.ime.field_preedit.clear();
                self.set_focus(Focus::Editor);
            }
        }
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn can_attach_to_agent(&self) -> bool {
        if self.agent.chat.session.waiting()
            || self.agent.chat.worktree_prompt.is_some()
            || (self.agent.chat.worktree_requested && self.agent.chat.worktree.is_none())
            || self.agent.sessions.blocks_chat()
        {
            return false;
        }
        let Some(root) = self.agent_chat_root() else {
            return false;
        };
        self.editor.active().is_some_and(|doc| {
            doc.edits_text()
                && !doc.selection.is_empty()
                && doc
                    .path
                    .as_deref()
                    .is_some_and(|path| path.starts_with(root))
        })
    }

    pub(in crate::app) fn attach_to_agent(&mut self) {
        if !self.agent_enabled() || !self.can_attach_to_agent() {
            return;
        }
        let doc = self.editor.active().expect("active document");
        let (from, to) = (doc.selection.from(), doc.selection.to());
        if doc.text().byte_len(from, to) > 16 * 1024 {
            self.notify_agent_error(t!("agent-selection-too-large"));
            return;
        }
        let Some(text) = doc.text_range(from, to) else {
            return;
        };
        let name = doc
            .path
            .as_deref()
            .and_then(|p| p.strip_prefix(self.agent_chat_root()?).ok())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !self.agent.open {
            self.toggle_agent();
        }
        self.agent.sessions.open = false;
        self.agent.chat.context = Some((name, text));
        self.focus_agent(Control::Input);
        self.request_redraw();
    }
}
