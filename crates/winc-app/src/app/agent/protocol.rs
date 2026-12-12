//! Codex App Server 的会话协议。窗口线程只处理已经读到的消息，不访问管道。

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

use winc_config::Json;
use winc_i18n::t;

mod activity;
mod development;
mod history;
#[cfg(test)]
mod plan_tests;
mod preferences;
mod queue;
mod sessions;
pub(crate) mod subagents;
mod tool_usage;
mod user_input;
pub(crate) use activity::{Activity, ActivityState};
pub(crate) use development::{ChangeSet, EditKind, FilePatch, LineCounts, Step, StepState};
pub(super) use history::HISTORY_PAGE;
pub(crate) use preferences::effort_label;
pub(crate) use preferences::{Model, ModelCatalog, Permission, Preferences};
pub(crate) use queue::QueuedPrompt;
pub(super) use sessions::{
    SessionEntry, SessionPage, SessionTitle, archive_request, list_request, unsubscribe,
};
pub(crate) use tool_usage::{ToolKind, ToolUsage};
pub(crate) use user_input::{AnsweredQuestion, UserInput};

pub(super) const INITIALIZE: u32 = 1;
const THREAD_START: u32 = 2;
const TURN_START: u32 = 3;
const TURN_INTERRUPT: u32 = 4;
pub(super) const MODEL_LIST: u32 = 5;
const THREAD_COMPACT: u32 = 6;
const THREAD_UNSUBSCRIBE: u32 = 7;
const MAX_TEXT: usize = 24 * 1024;
const MAX_RECENT_TURN_IDS: usize = 80;

#[derive(Clone, Copy)]
pub(crate) enum Role {
    User,
    Codex,
    Command,
    Activity,
    Error,
    Answered,
    Timing {
        elapsed: Duration,
        clock: (i32, i32, i32),
        tokens: Option<u64>,
    },
}

/// 只从 App Server 的事件推导进度，不分析命令字符串或展示推理内容。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Starting,
    Sending,
    Working,
    Thinking,
    ViewingImage,
    GeneratingImage,
    Replying,
    Reading,
    Listing,
    Searching,
    Writing,
    Command,
    Tool,
    WebSearch,
    OpenWebPage,
    FindInPage,
    Planning,
    Compacting,
    Approval,
    UserInput,
    Stopping,
}

impl Progress {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Starting => t!("agent-starting"),
            Self::Sending => t!("agent-sending"),
            Self::Working => t!("agent-working"),
            Self::Thinking => t!("agent-thinking"),
            Self::ViewingImage => t!("agent-viewing-image"),
            Self::GeneratingImage => t!("agent-generating-image"),
            Self::Replying => t!("agent-replying"),
            Self::Reading => t!("agent-reading"),
            Self::Listing => t!("agent-listing"),
            Self::Searching => t!("agent-searching"),
            Self::Writing => t!("agent-writing"),
            Self::Command => t!("agent-running-command"),
            Self::Tool => t!("agent-running-tool"),
            Self::WebSearch => t!("agent-web-search"),
            Self::OpenWebPage => t!("agent-web-open"),
            Self::FindInPage => t!("agent-web-find"),
            Self::Planning => t!("agent-planning"),
            Self::Compacting => t!("agent-compacting"),
            Self::Approval => t!("agent-awaiting-approval"),
            Self::UserInput => t!("agent-awaiting-input"),
            Self::Stopping => t!("agent-stopping"),
        }
    }

    fn item(item: &Json) -> Option<Self> {
        Some(match at(item, "type")? {
            "agentMessage" => Self::Replying,
            "reasoning" => Self::Thinking,
            "imageView" => Self::ViewingImage,
            "imageGeneration" => Self::GeneratingImage,
            "plan" => Self::Planning,
            "contextCompaction" => Self::Compacting,
            "fileChange" => Self::Writing,
            "webSearch" => match item.get("action").and_then(|a| at(a, "type")) {
                Some("openPage") => Self::OpenWebPage,
                Some("findInPage") => Self::FindInPage,
                _ => Self::WebSearch,
            },
            "mcpToolCall" | "dynamicToolCall" | "collabAgentToolCall" | "subAgentActivity" => {
                Self::Tool
            }
            "commandExecution" => {
                let actions = item
                    .get("commandActions")
                    .and_then(Json::as_array)
                    .unwrap_or(&[]);
                let kind = actions.first().and_then(|action| at(action, "type"));
                match kind.filter(|kind| actions.iter().all(|a| at(a, "type") == Some(*kind))) {
                    Some("read") => Self::Reading,
                    Some("listFiles") => Self::Listing,
                    Some("search") => Self::Searching,
                    _ => Self::Command,
                }
            }
            _ => return None,
        })
    }
}

pub(crate) struct Message {
    pub(crate) key: u64,
    pub(crate) role: Role,
    pub(crate) text: String,
    pub(crate) activity: Option<Activity>,
    pub(crate) approval: Option<Approval>,
    pub(crate) answers: Vec<AnsweredQuestion>,
    pub(crate) development: Option<Development>,
    pub(crate) turn_key: Option<u64>,
    item_id: Option<String>,
}

pub(crate) enum Development {
    Plan(Vec<Step>),
    Changes(ChangeSet),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ApprovalState {
    Pending,
    Allowed,
    Denied,
    Expired,
}

#[derive(Clone, Copy)]
enum ApprovalKind {
    Command,
    Files,
    Network,
}

pub(crate) struct Approval {
    pub(crate) key: u64,
    pub(crate) state: ApprovalState,
    kind: ApprovalKind,
    pub(crate) target: String,
    pub(crate) location: Option<String>,
    pub(crate) reason: Option<String>,
}

impl Approval {
    pub(crate) fn title(&self) -> &'static str {
        match (self.kind, self.state == ApprovalState::Pending) {
            (ApprovalKind::Command, true) => t!("agent-approve-command"),
            (ApprovalKind::Files, true) => t!("agent-approve-files"),
            (ApprovalKind::Network, true) => t!("agent-approve-network"),
            (ApprovalKind::Command, false) => t!("agent-approval-command"),
            (ApprovalKind::Files, false) => t!("agent-approval-files"),
            (ApprovalKind::Network, false) => t!("agent-approval-network"),
        }
    }

    pub(crate) fn status(&self) -> &'static str {
        match self.state {
            ApprovalState::Pending => t!("agent-awaiting-approval"),
            ApprovalState::Allowed => t!("agent-approval-allowed"),
            ApprovalState::Denied => t!("agent-activity-declined"),
            ApprovalState::Expired => t!("agent-approval-expired"),
        }
    }

    fn bytes(&self) -> usize {
        self.target.len()
            + self.location.as_ref().map_or(0, String::len)
            + self.reason.as_ref().map_or(0, String::len)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ContextUsage {
    pub(crate) used: Option<u64>,
    pub(crate) total: u64,
    pub(crate) window: Option<u64>,
    pub(crate) last_cache: Option<(u64, u64)>,
    pub(crate) thread_cache: Option<(u64, u64)>,
}

impl ContextUsage {
    fn from_notification(usage: &Json, total: &Json) -> Option<Self> {
        let last = usage.get("last");
        // Like Codex's status view, use the latest call, not the thread's cumulative total.
        Some(Self {
            used: last.and_then(|last| uint(last, "totalTokens")),
            total: uint(total, "totalTokens")?,
            window: uint(usage, "modelContextWindow").filter(|&window| window > 0),
            last_cache: last.and_then(cache_hits),
            thread_cache: cache_hits(total),
        })
    }

    pub(crate) fn fraction(self) -> Option<f32> {
        self.window
            .zip(self.used)
            .map(|(window, used)| (used.min(window) as f64 / window as f64) as f32)
    }
}

fn cache_hits(breakdown: &Json) -> Option<(u64, u64)> {
    let input = uint(breakdown, "inputTokens")?;
    let cached = uint(breakdown, "cachedInputTokens")?;
    (input > 0 && cached <= input).then_some((cached, input))
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) history: VecDeque<Message>,
    history_pages: history::HistoryPages,
    approvals: VecDeque<(Json, Approval)>,
    user_inputs: VecDeque<(Json, UserInput)>,
    seen_user_inputs: Vec<Json>,
    pub(crate) preferences: Preferences,
    pub(crate) plan_mode: bool,
    /// Mode selection belongs to the unsent new chat, never to a resumed thread.
    mode_locked: bool,
    initialized: bool,
    thread: Option<String>,
    pub(super) title: SessionTitle,
    turn: Option<String>,
    started_turns: VecDeque<String>,
    /// 提交成功之前原文仍留在输入框；收到 turn id 才移入聊天记录。
    pending: Option<(String, String)>,
    pub(crate) queue: VecDeque<QueuedPrompt>,
    queue_seq: u64,
    queue_flight: Option<(u64, bool)>,
    queue_paused: bool,
    queue_steer_turn: Option<String>,
    stopping: bool,
    compacting: bool,
    /// At most one automatic request for a given cumulative usage snapshot.
    auto_compact_attempt: Option<u64>,
    /// A failed or ineffective compaction must not loop before the next user turn.
    auto_compact_blocked: bool,
    context_compacted: bool,
    error_notice: Option<String>,
    reported_turn_error: Option<String>,
    files: BTreeMap<String, String>,
    reported_edits: ChangeSet,
    turn_diff: Option<ChangeSet>,
    active: Vec<(String, Progress)>,
    terminal_calls: Vec<String>,
    next_activity: u64,
    turn_seq: u64,
    message_seq: u64,
    turn_started: Option<Instant>,
    turn_total_tokens: Option<u64>,
    previous_usage: Option<FinishedUsage>,
    pub(crate) context_usage: Option<ContextUsage>,
    pub(crate) tool_usage: ToolUsage,
}

struct FinishedUsage {
    id: String,
    key: u64,
    baseline: Option<u64>,
    total: Option<u64>,
}

impl Session {
    pub(crate) fn can_choose_plan(&self) -> bool {
        !self.mode_locked && self.thread.is_none() && self.history.is_empty() && !self.busy()
    }

    pub(super) fn toggle_plan(&mut self) {
        if self.can_choose_plan() {
            self.plan_mode = !self.plan_mode;
        }
    }

    pub(super) fn prompt(
        &mut self,
        root: &Path,
        text: String,
        prompt: String,
        initialize: bool,
    ) -> Vec<Json> {
        if self.queue.is_empty() {
            self.queue_paused = false;
        }
        self.mode_locked = true;
        self.pending = Some((text, prompt));
        self.turn_started = Some(Instant::now());
        if initialize {
            vec![self.initialize()]
        } else if let Some(message) = self.start_turn() {
            vec![message]
        } else if self.initialized {
            vec![self.start_thread(root)]
        } else {
            // 模型选择器已经启动了初始化；等待其响应再提交草稿。
            Vec::new()
        }
    }

    pub(in crate::app) fn initialize(&mut self) -> Json {
        self.preferences.catalog = ModelCatalog::Loading;
        request(
            INITIALIZE,
            "initialize",
            obj([
                (
                    "clientInfo",
                    obj([
                        ("name", s("winc")),
                        ("title", s("Winc")),
                        ("version", s(env!("CARGO_PKG_VERSION"))),
                    ]),
                ),
                ("capabilities", obj([("experimentalApi", Json::Bool(true))])),
            ]),
        )
    }

    pub(super) fn retry_models(&mut self) -> Option<Json> {
        if !self.initialized || !matches!(self.preferences.catalog, ModelCatalog::Unavailable) {
            return None;
        }
        self.preferences.catalog = ModelCatalog::Loading;
        Some(preferences::model_request(None))
    }

    pub(crate) fn busy(&self) -> bool {
        self.waiting() || self.started() || self.compacting
    }

    pub(in crate::app) fn can_compact(&self) -> bool {
        self.connected() && !self.busy()
    }

    fn auto_compact(&mut self) -> Option<Json> {
        let usage = self.context_usage?;
        let (used, window) = (usage.used?, usage.window?);
        // Leave room for the next prompt. Never inject a second turn while
        // Codex is working; its own in-turn compaction remains authoritative.
        if window == 0
            || u128::from(used) * 10 < u128::from(window) * 9
            || self.auto_compact_attempt == Some(usage.total)
            || self.auto_compact_blocked
            || !self.can_compact()
        {
            return None;
        }
        let message = self.compact()?;
        self.auto_compact_attempt = Some(usage.total);
        Some(message)
    }

    pub(in crate::app) fn has_conversation(&self) -> bool {
        self.turn_seq > 0
    }

    pub(super) fn compact(&mut self) -> Option<Json> {
        if !self.can_compact() {
            return None;
        }
        let thread = self.thread.as_deref()?;
        self.compacting = true;
        self.auto_compact_blocked = true;
        self.turn_started = Some(Instant::now());
        Some(request(
            THREAD_COMPACT,
            "thread/compact/start",
            obj([("threadId", s(thread))]),
        ))
    }

    pub(super) fn awaiting_compaction(&self) -> bool {
        self.compacting && !self.started()
    }

    pub(crate) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn started(&self) -> bool {
        self.turn.is_some()
    }

    pub(super) fn connected(&self) -> bool {
        self.thread.is_some()
    }

    pub(super) fn reusable(&self) -> bool {
        self.initialized || matches!(self.preferences.catalog, ModelCatalog::Loading)
    }

    pub(super) fn initialized(&self) -> bool {
        self.initialized
    }

    pub(super) fn sync_connection(&mut self, connection: &Self) {
        self.initialized = connection.initialized;
        self.preferences.catalog = connection.preferences.catalog;
        self.preferences.models = connection.preferences.models.clone();
    }

    pub(super) fn queued_prompt(&self, root: &Path) -> Option<Json> {
        (self.initialized && self.waiting())
            .then(|| self.start_turn().unwrap_or_else(|| self.start_thread(root)))
    }

    pub(super) fn cancel_queued_prompt(&mut self) {
        self.pause_queue();
        self.pending = None;
        self.finish_turn(None);
    }

    pub(super) fn thread_id(&self) -> Option<&str> {
        self.thread.as_deref()
    }

    pub(crate) fn active_turn(&self) -> Option<u64> {
        self.started().then_some(self.turn_seq)
    }

    pub(super) fn sent_text(&self) -> Option<&str> {
        self.history
            .back()
            .and_then(|m| matches!(m.role, Role::User).then_some(m.text.as_str()))
    }

    pub(super) fn title_seed(&self) -> Option<(&str, &str)> {
        if self.active_turn() != Some(1) || self.title.name().is_some() {
            return None;
        }
        Some((self.thread_id()?, self.sent_text()?))
    }

    pub(crate) fn progress(&self) -> Option<Progress> {
        if self.stopping {
            Some(Progress::Stopping)
        } else if self.approval().is_some() {
            Some(Progress::Approval)
        } else if self.user_input().is_some() {
            Some(Progress::UserInput)
        } else if self.compacting
            || self
                .active
                .iter()
                .any(|(_, progress)| *progress == Progress::Compacting)
        {
            Some(Progress::Compacting)
        } else if self.waiting() {
            Some(if self.connected() {
                Progress::Sending
            } else {
                Progress::Starting
            })
        } else if self.started() {
            Some(
                self.active
                    .last()
                    .map_or(Progress::Working, |(_, progress)| *progress),
            )
        } else {
            None
        }
    }

    pub(super) fn waiting_for_terminal(&self) -> bool {
        self.started()
            && !self.stopping
            && self.approval().is_none()
            && self.user_input().is_none()
            && self.active.iter().any(|(_, progress)| {
                matches!(
                    progress,
                    Progress::Command | Progress::Reading | Progress::Listing | Progress::Searching
                )
            })
    }

    pub(crate) fn transcript_progress(&self) -> Option<Progress> {
        match self.progress()? {
            Progress::Replying
                if self.active.last().is_some_and(|(id, _)| {
                    self.history.iter().rev().any(|message| {
                        matches!(message.role, Role::Codex)
                            && message.item_id.as_deref() == Some(id.as_str())
                            && !message.text.trim().is_empty()
                    })
                }) =>
            {
                None
            }
            Progress::Approval
            | Progress::UserInput
            | Progress::ViewingImage
            | Progress::Reading
            | Progress::Listing
            | Progress::Searching
            | Progress::Writing
            | Progress::Command
            | Progress::Tool
            | Progress::WebSearch
            | Progress::OpenWebPage
            | Progress::FindInPage => None,
            Progress::Working
                if self
                    .history
                    .back()
                    .is_some_and(|m| matches!(m.role, Role::Codex)) =>
            {
                None
            }
            progress => Some(progress),
        }
    }

    fn start_item(&mut self, id: &str, progress: Progress) -> bool {
        if self.active.iter().any(|(active, _)| active == id) {
            return false;
        }
        if self.active.len() == 32 {
            self.active.remove(0);
        }
        self.active.push((id.to_owned(), progress));
        true
    }

    pub(crate) fn approval(&self) -> Option<&Approval> {
        self.approvals.front().map(|(_, approval)| approval)
    }

    pub(crate) fn user_input(&self) -> Option<&UserInput> {
        self.user_inputs.front().map(|(_, form)| form)
    }

    pub(crate) fn user_input_mut(&mut self) -> Option<&mut UserInput> {
        self.user_inputs.front_mut().map(|(_, form)| form)
    }

    pub(super) fn answer_user_input(&mut self, key: u64) -> Option<(Json, Vec<AnsweredQuestion>)> {
        let (id, form) = self.user_inputs.front()?;
        if self.stopping || form.key != key {
            return None;
        }
        let submission = form.submission(id.clone())?;
        self.user_inputs.pop_front();
        Some(submission)
    }

    pub(super) fn record_answers(&mut self, answers: Vec<AnsweredQuestion>) {
        let key = self.next_message();
        self.history.push_back(Message {
            key,
            role: Role::Answered,
            text: String::new(),
            activity: None,
            approval: None,
            answers,
            development: None,
            turn_key: self.active_turn(),
            item_id: None,
        });
    }

    pub(super) fn resolve(&mut self, key: u64, allow: bool) -> Option<Json> {
        if self.stopping || self.approval()?.key != key {
            return None;
        }
        let (id, mut approval) = self.approvals.pop_front()?;
        approval.state = if allow {
            ApprovalState::Allowed
        } else {
            ApprovalState::Denied
        };
        self.record_approval(approval);
        Some(decision(id, if allow { "accept" } else { "decline" }))
    }

    fn record_approval(&mut self, approval: Approval) {
        let key = self.next_message();
        self.history.push_back(Message {
            key,
            role: Role::Activity,
            text: String::new(),
            activity: None,
            approval: Some(approval),
            answers: Vec::new(),
            development: None,
            turn_key: self.active_turn(),
            item_id: None,
        });
    }

    pub(super) fn interrupt(&mut self) -> Option<Json> {
        if self.stopping {
            return None;
        }
        let (thread, turn) = (self.thread.as_ref()?, self.turn.as_ref()?);
        self.stopping = true;
        self.user_inputs.clear();
        Some(request(
            TURN_INTERRUPT,
            "turn/interrupt",
            obj([("threadId", s(thread)), ("turnId", s(turn))]),
        ))
    }

    pub(super) fn disconnected(&mut self) {
        self.disconnect_history();
        self.pause_queue();
        self.thread = None;
        self.initialized = false;
        self.preferences.disconnect();
        self.pending = None;
        self.finish_turn(None);
        self.previous_usage = None;
        self.context_usage = None;
        self.auto_compact_attempt = None;
        self.auto_compact_blocked = false;
    }

    fn finish_turn(&mut self, completed_at: Option<i64>) {
        self.tool_usage.finish_turn();
        self.reported_turn_error = None;
        self.user_inputs.clear();
        self.seen_user_inputs.clear();
        self.finish_activities(ActivityState::Unknown);
        while let Some((_, mut approval)) = self.approvals.pop_front() {
            approval.state = ApprovalState::Expired;
            self.record_approval(approval);
        }
        let started = self.turn_started.take();
        let total = self.turn_total_tokens.take();
        if let Some(id) = self.turn.clone() {
            let baseline = self.usage_baseline();
            if let Some(started) = started {
                let (_, _, _, h, m, s) = completed_at
                    .map_or_else(crate::system::local_time, crate::system::local_time_at);
                self.add(
                    Role::Timing {
                        elapsed: started.elapsed(),
                        clock: (h, m, s),
                        tokens: turn_tokens(total, baseline),
                    },
                    "",
                );
            }
            self.previous_usage = Some(FinishedUsage {
                id,
                key: self.turn_seq,
                baseline,
                total,
            });
            let edits = std::mem::take(&mut self.reported_edits);
            let changes = self.turn_diff.take().unwrap_or(edits);
            if !changes.is_empty() {
                self.push_development(Development::Changes(changes));
            }
        }
        for message in self
            .history
            .iter_mut()
            .rev()
            .take_while(|message| message.turn_key == Some(self.turn_seq))
        {
            message.item_id = None;
        }
        self.turn = None;
        self.stopping = false;
        self.compacting = false;
        self.context_compacted = false;
        self.files.clear();
        self.active.clear();
    }

    fn usage_baseline(&self) -> Option<u64> {
        // Winc starts a new thread, never resumes one. A turn with no snapshot
        // leaves the next turn's baseline unknown, not zero.
        self.previous_usage
            .as_ref()
            .map_or(Some(0), |usage| usage.total)
    }

    fn update_token_usage(&mut self, params: &Json) -> bool {
        let Some(id) = at(params, "turnId") else {
            return false;
        };
        let Some(snapshot) = params.get("tokenUsage") else {
            return false;
        };
        let Some(breakdown) = snapshot.get("total") else {
            return false;
        };
        let Some(total) = uint(breakdown, "totalTokens") else {
            return false;
        };
        let context = ContextUsage::from_notification(snapshot, breakdown);
        // total is cumulative across the thread; last is just the latest model
        // call and can repeat in multiple notifications.
        if self.turn.as_deref() == Some(id) {
            if total
                >= self
                    .turn_total_tokens
                    .or(self.usage_baseline())
                    .unwrap_or(0)
            {
                self.turn_total_tokens = Some(total);
                return self.update_context_usage(context);
            }
            return false;
        }
        let Some(usage) = &mut self.previous_usage else {
            return false;
        };
        if usage.id != id
            || total < usage.total.or(usage.baseline).unwrap_or(0)
            || self.turn_total_tokens.is_some_and(|next| total > next)
        {
            return false;
        }
        usage.total = Some(total);
        let tokens = turn_tokens(usage.total, usage.baseline);
        let timing_changed = self
            .history
            .iter_mut()
            .rev()
            .find(|m| m.turn_key == Some(usage.key) && matches!(m.role, Role::Timing { .. }))
            .is_some_and(|message| {
                if let Role::Timing { tokens: shown, .. } = &mut message.role
                    && *shown != tokens
                {
                    *shown = tokens;
                    true
                } else {
                    false
                }
            });
        // A late notification may update the earlier turn's timing, but cannot
        // replace an already reported context snapshot from the newer turn.
        let context_changed =
            self.turn_total_tokens.is_none() && self.update_context_usage(context);
        timing_changed || context_changed
    }

    fn update_context_usage(&mut self, context: Option<ContextUsage>) -> bool {
        let Some(mut next) = context else {
            return false;
        };
        if let Some(previous) = self.context_usage {
            if next.total < previous.total {
                return false;
            }
            if next.total == previous.total
                && (previous.used.is_some() || self.auto_compact_attempt == Some(next.total))
            {
                // A repeated cumulative snapshot is not a new model call.
                next.used = previous.used;
                next.last_cache = previous.last_cache;
            }
            // Notifications may omit fields. Keep the last known value instead
            // of making the panel blink/reset when a new turn begins.
            next.used = next.used.or(previous.used);
            next.window = next.window.or(previous.window);
            next.last_cache = next.last_cache.or(previous.last_cache);
            next.thread_cache = next.thread_cache.or(previous.thread_cache);
        }
        if self.context_usage == Some(next) {
            return false;
        }
        self.context_usage = Some(next);
        true
    }

    fn record_compaction(&mut self) -> bool {
        if self.context_compacted {
            return false;
        }
        self.context_compacted = true;
        self.auto_compact_blocked = true;
        self.add(Role::Activity, t!("agent-compacted"));
        if let Some(usage) = &mut self.context_usage {
            // A completed compaction invalidates occupancy, not lifetime usage.
            // Wait for a newer token snapshot rather than showing a made-up 0%.
            usage.used = None;
            usage.last_cache = None;
            self.auto_compact_attempt = Some(usage.total);
        }
        true
    }

    fn finish_activities(&mut self, state: ActivityState) {
        for activity in self
            .history
            .iter_mut()
            .filter_map(|message| message.activity.as_mut())
        {
            if activity.state == ActivityState::Running {
                activity.state = state;
            }
        }
    }

    fn record_activity(&mut self, id: &str, item: &Json, completed: bool) -> bool {
        // 实时事件和历史回放共用入口。只展示已落盘的图片，不将内联数据写入消息。
        if completed
            && at(item, "type") == Some("imageGeneration")
            && at(item, "status") == Some("completed")
            && let Some(path) = at(item, "savedPath")
            && Path::new(path).is_absolute()
            && !path.chars().any(char::is_control)
            && !self
                .history
                .iter()
                .any(|m| m.item_id.as_deref() == Some(id))
        {
            let path = path
                .replace('\\', "/")
                .replace('%', "%25")
                .replace('#', "%23")
                .replace('?', "%3F")
                .replace('<', "%3C")
                .replace('>', "%3E");
            self.push(
                Role::Codex,
                format!("![image](<{path}>)"),
                Some(id.to_owned()),
            );
            return true;
        }
        let Some(activity) = Activity::from_item(self.next_activity, item, completed) else {
            return false;
        };
        let activity = if let Some(previous) = self.history.iter_mut().rev().find_map(|message| {
            (message.item_id.as_deref() == Some(id))
                .then_some(message.activity.as_mut())
                .flatten()
        }) {
            if !completed || previous.state != ActivityState::Running {
                return false;
            }
            previous.update(activity);
            previous
        } else {
            self.next_activity += 1;
            let key = self.next_message();
            self.history.push_back(Message {
                key,
                role: Role::Activity,
                text: String::new(),
                item_id: Some(id.to_owned()),
                activity: Some(activity),
                approval: None,
                answers: Vec::new(),
                development: None,
                turn_key: self.active_turn(),
            });
            self.history.back_mut().unwrap().activity.as_mut().unwrap()
        };
        if activity.state == ActivityState::Completed {
            self.reported_edits
                .record(&activity.edits, activity.edits_omitted);
        }
        true
    }

    fn activity_progress(&mut self, method: &str, params: &Json) -> bool {
        let tool = method == "item/mcpToolCall/progress";
        let field = if tool { "message" } else { "delta" };
        let (Some(id), Some(text)) = (at(params, "itemId"), at(params, field)) else {
            return false;
        };
        let Some(activity) = self.history.iter_mut().rev().find_map(|message| {
            (message.item_id.as_deref() == Some(id))
                .then_some(message.activity.as_mut())
                .flatten()
        }) else {
            return false;
        };
        if activity.state != ActivityState::Running {
            return false;
        }
        let changed = match activity.kind {
            Progress::Tool if tool => activity.show_tool_progress(text),
            Progress::Command | Progress::Reading | Progress::Listing | Progress::Searching
                if !tool =>
            {
                activity.append_command_output(text)
            }
            _ => false,
        };
        changed
    }

    pub(in crate::app) fn add(&mut self, role: Role, text: impl Into<String>) {
        self.push(role, text.into(), None);
    }

    fn push(&mut self, role: Role, text: String, item_id: Option<String>) {
        let key = self.next_message();
        self.history.push_back(Message {
            key,
            role,
            text,
            item_id,
            activity: None,
            approval: None,
            answers: Vec::new(),
            development: None,
            turn_key: self.active_turn(),
        });
    }

    fn push_development(&mut self, development: Development) {
        let key = self.next_message();
        self.history.push_back(Message {
            key,
            role: Role::Activity,
            text: String::new(),
            activity: None,
            approval: None,
            answers: Vec::new(),
            development: Some(development),
            turn_key: self.active_turn(),
            item_id: None,
        });
    }

    fn update_plan(&mut self, params: &Json) -> bool {
        let Some(steps) = development::plan(params) else {
            return false;
        };
        let turn = self.active_turn();
        if let Some(index) = self.history.iter().rposition(|m| {
            m.turn_key == turn && matches!(m.development, Some(Development::Plan(_)))
        }) {
            let message = &mut self.history[index];
            if matches!(&message.development, Some(Development::Plan(previous)) if *previous == steps)
            {
                return false;
            }
            if steps.is_empty() {
                self.history.remove(index);
            } else {
                message.development = Some(Development::Plan(steps));
            }
        } else if !steps.is_empty() {
            self.push_development(Development::Plan(steps));
        } else {
            return false;
        }
        true
    }

    fn next_message(&mut self) -> u64 {
        self.message_seq += 1;
        self.message_seq
    }

    fn report_error(&mut self, text: impl Into<String>, in_transcript: bool) {
        let text = text.into();
        if in_transcript {
            self.add(Role::Error, text.clone());
        }
        self.error_notice = Some(text);
    }

    /// 返回协议应答、是否有界面状态变化，以及需要交给 IDE 通知系统的错误。
    pub(super) fn receive(
        &mut self,
        root: &Path,
        value: &Json,
    ) -> (Vec<Json>, bool, Option<String>) {
        self.receive_message(Some(root), value)
    }

    pub(super) fn receive_connection(&mut self, value: &Json) -> (Vec<Json>, bool, Option<String>) {
        self.receive_message(None, value)
    }

    fn receive_message(
        &mut self,
        root: Option<&Path>,
        value: &Json,
    ) -> (Vec<Json>, bool, Option<String>) {
        if value.get("id").and_then(Json::as_number) == Some(f64::from(HISTORY_PAGE)) {
            let (messages, changed) = self.receive_history(value);
            return (messages, changed, self.error_notice.take());
        }
        let (mut messages, changed) = self.handle_message(root, value);
        if self.error_notice.is_some() && !self.busy() {
            self.pause_queue();
        }
        let eligible = match at(value, "method") {
            Some("thread/tokenUsage/updated") => true,
            Some("turn/completed") => {
                value
                    .get("params")
                    .and_then(|params| params.get("turn"))
                    .and_then(|turn| at(turn, "status"))
                    == Some("completed")
            }
            _ => value.get("id").and_then(Json::as_number) == Some(f64::from(queue::TURN_STEER)),
        };
        if root.is_some()
            && changed
            && eligible
            && value.get("params").and_then(|p| at(p, "threadId")) == self.thread.as_deref()
            && let Some(message) = self.auto_compact()
        {
            messages.push(message);
        }
        if changed
            && self.error_notice.is_none()
            && eligible
            && let Some(root) = root
            && let Some(message) = self.advance_queue(root)
        {
            messages.push(message);
        }
        (messages, changed, self.error_notice.take())
    }

    fn handle_message(&mut self, root: Option<&Path>, value: &Json) -> (Vec<Json>, bool) {
        if let Some(method) = at(value, "method") {
            let Some(params) = value.get("params") else {
                return (Vec::new(), false);
            };
            return match value.get("id") {
                Some(id) => self.server_request(method, id, params),
                None => (Vec::new(), self.notification(method, params)),
            };
        }
        let Some(id) = value.get("id").and_then(Json::as_number) else {
            return (Vec::new(), false);
        };
        if id == f64::from(THREAD_UNSUBSCRIBE) {
            if let Some(error) = value.get("error") {
                self.report_error(
                    error_message(error).unwrap_or(t!("agent-protocol-error")),
                    false,
                );
            }
            return (Vec::new(), false);
        }
        if id == f64::from(MODEL_LIST) && matches!(self.preferences.catalog, ModelCatalog::Loading)
        {
            let next = self.preferences.receive_models(value);
            if matches!(self.preferences.catalog, ModelCatalog::Unavailable) {
                let detail = value
                    .get("error")
                    .and_then(error_message)
                    .unwrap_or(t!("agent-protocol-error"));
                self.report_error(detail, false);
            }
            return (next.into_iter().collect(), true);
        }
        if id != f64::from(INITIALIZE)
            && id != f64::from(THREAD_START)
            && id != f64::from(TURN_START)
            && id != f64::from(TURN_INTERRUPT)
            && id != f64::from(THREAD_COMPACT)
            && id != f64::from(queue::TURN_STEER)
        {
            return (Vec::new(), false);
        }
        let id = id as u32;
        if id == queue::TURN_STEER {
            return self.receive_steer(value);
        }
        if id == THREAD_COMPACT && !self.compacting {
            return (Vec::new(), false);
        }
        if value.get("error").is_some() || !matches!(value.get("result"), Some(Json::Object(_))) {
            let detail = value
                .get("error")
                .and_then(error_message)
                .unwrap_or(t!("agent-protocol-error"));
            if id == INITIALIZE {
                let waiting = self.waiting();
                self.disconnected();
                self.report_error(detail, waiting);
                return (Vec::new(), true);
            }
            self.report_error(detail, true);
            if id == TURN_INTERRUPT {
                self.stopping = false;
            } else {
                self.pause_queue();
                self.pending = None;
                self.finish_turn(None);
            }
            return (Vec::new(), true);
        }
        let Some(result) = value.get("result") else {
            return (Vec::new(), false);
        };
        match id {
            INITIALIZE
                if !self.initialized
                    && matches!(self.preferences.catalog, ModelCatalog::Loading) =>
            {
                self.initialized = true;
                let mut messages = vec![obj([("method", s("initialized"))])];
                if self.waiting()
                    && let Some(root) = root
                {
                    messages.push(self.start_thread(root));
                }
                messages.push(preferences::model_request(None));
                (messages, false)
            }
            THREAD_START if self.waiting() => {
                if !self.preferences.permission.accepts(result) {
                    self.pending = None;
                    self.report_error(t!("agent-policy-error"), true);
                    return (Vec::new(), true);
                }
                if result
                    .get("thread")
                    .and_then(|thread| at(thread, "cwd"))
                    .is_some_and(|cwd| Some(Path::new(cwd)) != root)
                {
                    self.cancel_queued_prompt();
                    self.report_error(t!("agent-protocol-error"), true);
                    return (Vec::new(), true);
                }
                if let Some(thread) = result.get("thread") {
                    self.thread = at(thread, "id").map(str::to_owned);
                    if self.thread.is_some() {
                        self.title.update_from_thread(thread);
                    }
                }
                self.preferences.default_model = at(result, "model")
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned);
                self.preferences.configured_effort = at(result, "reasoningEffort")
                    .filter(|effort| preferences::valid_effort(effort))
                    .map(str::to_owned);
                if let Some(message) = self.start_turn() {
                    return (vec![message], false);
                }
                self.pending = None;
                self.report_error(t!("agent-protocol-error"), true);
                (Vec::new(), true)
            }
            TURN_START if self.waiting() => {
                let started = result.get("turn").and_then(|turn| at(turn, "id"));
                if let Some(id) = started {
                    if self.started_turns.iter().any(|started| started == id) {
                        return (Vec::new(), false);
                    }
                    self.begin_turn(id);
                } else {
                    self.pending = None;
                    self.report_error(t!("agent-protocol-error"), true);
                }
                (Vec::new(), true)
            }
            _ => (Vec::new(), false),
        }
    }

    fn start_thread(&self, root: &Path) -> Json {
        let permission = self.preferences.permission;
        request(
            THREAD_START,
            "thread/start",
            obj([
                ("cwd", s(&root.to_string_lossy())),
                ("sandbox", s(permission.thread_sandbox())),
                ("approvalPolicy", s(permission.approval_policy())),
                ("approvalsReviewer", s("user")),
                (
                    "dynamicTools",
                    Json::Array(vec![super::terminal::tool_spec()]),
                ),
            ]),
        )
    }

    fn start_turn(&self) -> Option<Json> {
        let (text, prompt) = self.pending.as_ref()?;
        let permission = self.preferences.permission;
        let mut params = obj([
            ("threadId", s(self.thread.as_ref()?)),
            ("model", self.preferences.turn_model()),
            ("effort", self.preferences.turn_effort()),
            ("sandboxPolicy", permission.sandbox_policy()),
            ("approvalPolicy", s(permission.approval_policy())),
            ("approvalsReviewer", s("user")),
            ("input", super::images::input(prompt, text)),
        ]);
        if self.plan_mode {
            // Use the server's built-in Plan instructions, with the actual selected model.
            // A missing model must fail closed rather than silently send a normal turn.
            let mode = obj([
                ("mode", s("plan")),
                (
                    "settings",
                    obj([
                        ("model", s(self.preferences.model_id()?)),
                        ("reasoning_effort", self.preferences.turn_effort()),
                        ("developer_instructions", Json::Null),
                    ]),
                ),
            ]);
            if let Json::Object(ref mut fields) = params {
                fields.insert("collaborationMode".into(), mode);
            }
        }
        Some(request(TURN_START, "turn/start", params))
    }

    fn begin_turn(&mut self, id: &str) {
        if self.pending.is_some() || self.awaiting_compaction() {
            self.started_turns.push_back(id.to_owned());
            self.history_pages.loaded.insert(id.to_owned());
            if self.started_turns.len() > MAX_RECENT_TURN_IDS {
                self.started_turns.pop_front();
            }
        }
        if let Some((text, _)) = self.pending.take() {
            self.accept_queued_start();
            self.auto_compact_blocked = false;
            self.terminal_calls.clear();
            self.turn_seq += 1;
            self.turn = Some(id.to_owned());
            self.add(Role::User, text);
        } else if self.awaiting_compaction() {
            // The compact RPC acknowledges queuing with {}, not a turn ID.
            self.turn_seq += 1;
            self.turn = Some(id.to_owned());
        }
    }

    #[cfg(test)]
    pub(in crate::app) fn begin_test_turn(&mut self, text: &str) {
        self.begin_test_turn_in(text, "fixture");
    }

    #[cfg(test)]
    pub(in crate::app) fn begin_test_turn_in(&mut self, text: &str, thread: &str) {
        self.thread = Some(thread.into());
        self.prompt(Path::new("."), text.into(), text.into(), false);
        self.begin_turn(thread);
    }

    #[cfg(test)]
    pub(in crate::app) fn set_test_title(&mut self, title: &str) {
        self.title.set_name(Some(title));
    }

    fn notification(&mut self, method: &str, params: &Json) -> bool {
        if self
            .thread
            .as_deref()
            .is_none_or(|id| at(params, "threadId") != Some(id))
        {
            return false;
        }
        if method == "turn/started"
            && let Some(id) = params.get("turn").and_then(|v| at(v, "id"))
        {
            if self.started_turns.iter().any(|started| started == id) {
                return false;
            }
            self.begin_turn(id);
            return true;
        }
        if method == "turn/completed" {
            let Some(turn) = params.get("turn") else {
                return false;
            };
            if self.turn.is_none() || self.turn.as_deref() != at(turn, "id") {
                return false;
            }
            match at(turn, "status") {
                Some("failed") => {
                    self.pause_queue();
                    let detail = turn.get("error").and_then(turn_error);
                    // A terminal error can arrive first as an `error` notification,
                    // and again in the failed turn's completion payload.
                    if self.reported_turn_error.is_none()
                        || detail
                            .as_ref()
                            .is_some_and(|detail| self.reported_turn_error.as_ref() != Some(detail))
                    {
                        self.report_error(
                            detail.unwrap_or_else(|| t!("agent-turn-failed").to_owned()),
                            true,
                        );
                    }
                }
                Some("interrupted") => {
                    self.pause_queue();
                    self.finish_activities(ActivityState::Interrupted);
                    self.add(Role::Activity, t!("agent-stopped"));
                }
                Some("completed") if self.compacting && !self.context_compacted => {
                    // Older servers may not emit a contextCompaction item.
                    let usage = self.context_usage;
                    self.record_compaction();
                    if self.turn_total_tokens.is_some() {
                        self.context_usage = usage;
                    }
                }
                _ => {}
            }
            self.finish_turn(uint(turn, "completedAt").map(|seconds| seconds as i64));
            return true;
        }
        if method == "thread/tokenUsage/updated" {
            return self.update_token_usage(params);
        }
        if method == "serverRequest/resolved" {
            if let Some(id) = params.get("requestId") {
                let before = self.user_inputs.len();
                self.user_inputs.retain(|(queued, _)| queued != id);
                if self.user_inputs.len() != before {
                    return true;
                }
            }
            if let Some(i) = params
                .get("requestId")
                .and_then(|id| self.approvals.iter().position(|(queued, _)| queued == id))
                && let Some((_, mut approval)) = self.approvals.remove(i)
            {
                approval.state = ApprovalState::Expired;
                self.record_approval(approval);
                return true;
            }
            return false;
        }
        if self
            .turn
            .as_deref()
            .is_none_or(|id| at(params, "turnId") != Some(id))
        {
            return false;
        }
        match method {
            "error" => {
                let detail = params
                    .get("error")
                    .and_then(turn_error)
                    .unwrap_or_else(|| t!("agent-turn-failed").to_owned());
                let terminal = params.get("willRetry").and_then(Json::as_bool) == Some(false);
                if terminal {
                    if self.reported_turn_error.as_ref() == Some(&detail) {
                        return false;
                    }
                    self.reported_turn_error = Some(detail.clone());
                }
                self.report_error(detail, terminal);
                terminal
            }
            "turn/plan/updated" => self.update_plan(params),
            "turn/diff/updated" => {
                // Attribute edits from protocol events, not unrelated workspace writes.
                if let Some(diff) = at(params, "diff").and_then(ChangeSet::from_diff) {
                    self.turn_diff = Some(diff);
                }
                // Only exposed in the transcript after the turn finishes.
                false
            }
            "item/commandExecution/outputDelta" | "item/mcpToolCall/progress" => {
                self.activity_progress(method, params)
            }
            "item/reasoning/summaryTextDelta"
            | "item/reasoning/summaryPartAdded"
            | "item/reasoning/textDelta" => {
                at(params, "itemId").is_some_and(|id| self.start_item(id, Progress::Thinking))
            }
            "item/agentMessage/delta" => {
                let (Some(id), Some(delta)) = (at(params, "itemId"), at(params, "delta")) else {
                    return false;
                };
                self.start_item(id, Progress::Replying);
                if let Some(message) = self
                    .history
                    .iter_mut()
                    .rev()
                    .find(|m| matches!(m.role, Role::Codex) && m.item_id.as_deref() == Some(id))
                {
                    message.text.push_str(delta);
                } else {
                    self.push(Role::Codex, delta.to_owned(), Some(id.to_owned()));
                }
                true
            }
            "item/started" | "item/completed" => {
                let Some(item) = params.get("item") else {
                    return false;
                };
                let completed = method == "item/completed";
                let mut changed = false;
                if let Some(id) = at(item, "id") {
                    if super::terminal::is_tool_item(item) {
                        // The client owns this execution; the PTY delivers its live output.
                        return self.tool_usage.record(id, item);
                    }
                    if completed {
                        let before = self.active.len();
                        self.active.retain(|(active, _)| active != id);
                        changed = self.active.len() != before;
                    } else if let Some(progress) = Progress::item(item) {
                        changed = self.start_item(id, progress);
                    }
                    changed |= self.tool_usage.record(id, item);
                    if completed && at(item, "type") == Some("contextCompaction") {
                        changed |= self.record_compaction();
                    }
                    let recorded = self.record_activity(id, item, completed);
                    // Command failures already have an activity row with output and an exit code.
                    if completed && recorded && at(item, "type") != Some("commandExecution") {
                        let detail = item.get("error").and_then(turn_error).or_else(|| {
                            let activity = self.history.iter().rev().find_map(|message| {
                                (message.item_id.as_deref() == Some(id))
                                    .then_some(message.activity.as_ref())
                                    .flatten()
                            })?;
                            (activity.state == ActivityState::Failed).then(|| {
                                let mut detail = activity.summary();
                                if let Some(code) = activity.exit {
                                    detail.push('\n');
                                    detail.push_str(&t!("agent-exit-code", code = code));
                                }
                                detail
                            })
                        });
                        if let Some(detail) = detail {
                            self.report_error(detail, false);
                        }
                    }
                    changed |= recorded;
                }
                match (method, at(item, "type"), at(item, "id")) {
                    ("item/completed", Some("agentMessage"), Some(id)) => {
                        if let Some(text) = at(item, "text")
                            && !self.history.iter().any(|message| {
                                matches!(message.role, Role::Codex)
                                    && message.item_id.as_deref() == Some(id)
                            })
                        {
                            self.push(Role::Codex, text.to_owned(), Some(id.to_owned()));
                            return true;
                        }
                    }
                    ("item/started" | "item/completed", Some("fileChange"), Some(id)) => {
                        let changes = item.get("changes").and_then(Json::as_array).unwrap_or(&[]);
                        let paths = changes
                            .iter()
                            .take(30)
                            .filter_map(|v| at(v, "path"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        if completed {
                            self.files.remove(id);
                        } else if !paths.is_empty() && self.files.len() < 32 && changes.len() <= 30
                        {
                            self.files.insert(id.to_owned(), paths);
                        }
                    }
                    _ => {}
                }
                changed
            }
            _ => false,
        }
    }

    fn server_request(&mut self, method: &str, id: &Json, params: &Json) -> (Vec<Json>, bool) {
        if method == "item/tool/requestUserInput" {
            return self.request_user_input(id, params);
        }
        let known = matches!(
            method,
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval"
        );
        if !known {
            return (
                vec![obj([
                    ("id", id.clone()),
                    (
                        "error",
                        obj([
                            ("code", Json::Number(-32601.0)),
                            ("message", s("Unsupported request")),
                        ]),
                    ),
                ])],
                false,
            );
        }
        if self.approvals.iter().any(|(queued, _)| queued == id) {
            return (Vec::new(), false);
        }
        if self
            .thread
            .as_deref()
            .is_none_or(|thread| at(params, "threadId") != Some(thread))
            || self
                .turn
                .as_deref()
                .is_none_or(|turn| at(params, "turnId") != Some(turn))
            || self.stopping
            || self.preferences.permission != Permission::Workspace
            || self.approvals.len() >= 8
        {
            return (vec![decision(id.clone(), "decline")], false);
        }
        let (kind, info, cwd) = if method == "item/commandExecution/requestApproval" {
            let host = params
                .get("networkApprovalContext")
                .and_then(|network| at(network, "host"));
            (
                if host.is_some() {
                    ApprovalKind::Network
                } else {
                    ApprovalKind::Command
                },
                host.or_else(|| at(params, "command")),
                at(params, "cwd"),
            )
        } else {
            (
                ApprovalKind::Files,
                at(params, "itemId")
                    .and_then(|item| self.files.get(item))
                    .map(String::as_str),
                at(params, "grantRoot"),
            )
        };
        // 不显示不完整的审批请求，也不在用户只看到理由或部分命令时允许执行。
        let Some(info) = info.filter(|s| {
            !s.is_empty()
                && s.len() <= MAX_TEXT
                && s.chars()
                    .all(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        }) else {
            self.report_error(t!("agent-approval-unavailable"), true);
            return (vec![decision(id.clone(), "decline")], true);
        };
        let extra = |extra: Option<&str>| extra.filter(|s| !s.is_empty()).map(str::to_owned);
        let approval = Approval {
            key: self.next_activity,
            state: ApprovalState::Pending,
            kind,
            target: info.to_owned(),
            location: extra(cwd),
            reason: extra(at(params, "reason")),
        };
        if approval.bytes() > MAX_TEXT {
            self.report_error(t!("agent-approval-unavailable"), true);
            return (vec![decision(id.clone(), "decline")], true);
        }
        self.next_activity += 1;
        self.approvals.push_back((id.clone(), approval));
        (Vec::new(), true)
    }

    pub(super) fn can_run_terminal(&self, params: &Json) -> bool {
        self.preferences.permission == Permission::FullAccess
            && !self.stopping
            && !self.compacting
            && self
                .thread
                .as_deref()
                .is_some_and(|id| at(params, "threadId") == Some(id))
            && self
                .turn
                .as_deref()
                .is_some_and(|id| at(params, "turnId") == Some(id))
    }

    pub(super) fn remember_terminal_call(&mut self, call: &str) -> bool {
        if self.terminal_calls.len() >= 64 || self.terminal_calls.iter().any(|id| id == call) {
            return false;
        }
        self.terminal_calls.push(call.to_owned());
        true
    }

    pub(super) fn terminal_activity(&mut self, id: &str, item: &Json, completed: bool) {
        if completed {
            self.active.retain(|(active, _)| active != id);
        } else {
            self.start_item(id, Progress::Command);
        }
        self.record_activity(id, item, completed);
    }

    pub(super) fn terminal_preview(&mut self, id: &str, output: &str) -> bool {
        let Some(activity) = self.history.iter_mut().rev().find_map(|message| {
            (message.item_id.as_deref() == Some(id))
                .then_some(message.activity.as_mut())
                .flatten()
        }) else {
            return false;
        };
        if activity.state != ActivityState::Running || !activity.show_tool_progress(output) {
            return false;
        }
        true
    }

    fn request_user_input(&mut self, id: &Json, params: &Json) -> (Vec<Json>, bool) {
        if !self.stopping
            && self
                .thread
                .as_deref()
                .is_some_and(|thread| at(params, "threadId") == Some(thread))
            && self
                .turn
                .as_deref()
                .is_some_and(|turn| at(params, "turnId") == Some(turn))
        {
            if self.seen_user_inputs.contains(id) {
                return (Vec::new(), false);
            }
            if self.user_inputs.len() < 8
                && self.seen_user_inputs.len() < 64
                && matches!(id, Json::Number(_) | Json::String(_))
                && let Some(form) = UserInput::parse(self.next_activity, params)
            {
                self.next_activity += 1;
                self.seen_user_inputs.push(id.clone());
                self.user_inputs.push_back((id.clone(), form));
                return (Vec::new(), true);
            }
            self.report_error(t!("agent-user-input-unavailable"), false);
        }
        (
            vec![obj([
                ("id", id.clone()),
                (
                    "error",
                    obj([
                        ("code", Json::Number(-32602.0)),
                        ("message", s("Invalid or inactive user input request")),
                    ]),
                ),
            ])],
            false,
        )
    }
}

pub(super) fn s(text: &str) -> Json {
    Json::String(text.to_owned())
}

fn utf8_end(text: &str, limit: usize) -> usize {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

pub(super) fn at<'a>(json: &'a Json, name: &str) -> Option<&'a str> {
    json.get(name).and_then(Json::as_str)
}

pub(super) fn error_message(error: &Json) -> Option<&str> {
    at(error, "message").filter(|text| !text.trim().is_empty())
}

fn turn_error(error: &Json) -> Option<String> {
    let message = error_message(error)?;
    Some(
        match at(error, "additionalDetails").filter(|detail| !detail.trim().is_empty()) {
            Some(detail) => format!("{message}\n{detail}"),
            None => message.to_owned(),
        },
    )
}

fn uint(json: &Json, name: &str) -> Option<u64> {
    let value = json.get(name)?.as_number()?;
    // JSON numbers in Winc are f64; only accept exactly representable integers.
    ((0.0..9_007_199_254_740_992.0).contains(&value) && value.fract() == 0.0)
        .then_some(value as u64)
}

fn turn_tokens(total: Option<u64>, baseline: Option<u64>) -> Option<u64> {
    total?.checked_sub(baseline?)
}

pub(super) fn obj<const N: usize>(properties: [(&str, Json); N]) -> Json {
    Json::object(properties)
}

pub(super) fn request(id: u32, method: &str, params: Json) -> Json {
    obj([
        ("id", Json::Number(f64::from(id))),
        ("method", s(method)),
        ("params", params),
    ])
}

fn decision(id: Json, result: &str) -> Json {
    obj([("id", id), ("result", obj([("decision", s(result))]))])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAFE_THREAD: &str = r#"{"id":2,"result":{"thread":{"id":"t"},"model":"default-model","sandbox":{"type":"workspaceWrite"},"approvalPolicy":"on-request","approvalsReviewer":"user"}}"#;

    fn receive(session: &mut Session, json: &str) -> Vec<Json> {
        session
            .receive(Path::new("workspace"), &Json::parse(json).unwrap())
            .0
    }

    #[test]
    fn turn_plans_replace_in_place_and_do_not_take_updates_from_other_turns() {
        let mut session = Session::default();
        session.begin_test_turn("Implement");
        let update = |session: &mut Session, turn: &str, status: &str| {
            receive(
                session,
                &format!(
                    r#"{{"method":"turn/plan/updated","params":{{"threadId":"fixture","turnId":"{turn}","plan":[{{"step":"Check the files","status":"{status}"}}]}}}}"#
                ),
            );
        };
        update(&mut session, "fixture", "inProgress");
        let key = session.history.back().unwrap().key;
        session.add(Role::Codex, "Working");
        update(&mut session, "fixture", "completed");
        update(&mut session, "stale", "pending");
        assert_eq!(session.history.len(), 3);
        let message = &session.history[1];
        assert_eq!(message.key, key);
        let Some(Development::Plan(steps)) = &message.development else {
            panic!("missing plan")
        };
        assert_eq!(steps[0].state, StepState::Completed);
        receive(
            &mut session,
            r#"{"method":"turn/plan/updated","params":{"threadId":"fixture","turnId":"fixture","plan":[]}}"#,
        );
        assert_eq!(session.history.len(), 2);
    }

    #[test]
    fn finished_changes_use_the_last_turn_diff_and_do_not_leak_to_the_next_turn() {
        let mut session = Session::default();
        session.begin_test_turn("Implement");
        let update = |session: &mut Session, diff: &str| {
            session.notification(
                "turn/diff/updated",
                &obj([
                    ("threadId", s("fixture")),
                    ("turnId", s("fixture")),
                    ("diff", s(diff)),
                ]),
            );
        };
        let done = r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#;
        update(&mut session, "diff --git a/old b/old\nindex 01..02\n");
        update(&mut session, "diff --git a/new b/new\nindex 01..02\n");
        assert!(session.history.iter().all(|m| m.development.is_none()));
        receive(&mut session, done);
        let Some(Development::Changes(changes)) = &session.history.back().unwrap().development
        else {
            panic!("missing changes")
        };
        assert_eq!(
            changes.files().map(|(path, _)| path).collect::<Vec<_>>(),
            ["new"]
        );
        session.begin_test_turn("No changes");
        receive(&mut session, done);
        assert!(session.history.back().unwrap().development.is_none());
    }

    #[test]
    fn reports_only_successful_edits_when_no_cumulative_diff_is_available() {
        let mut session = Session::default();
        session.begin_test_turn("Implement");
        for (id, path, state) in [
            ("ok", "new.txt", "completed"),
            ("ok", "new.txt", "completed"),
            ("bad", "denied.txt", "declined"),
        ] {
            receive(
                &mut session,
                &format!(
                    r#"{{"method":"item/completed","params":{{"threadId":"fixture","turnId":"fixture","item":{{"type":"fileChange","id":"{id}","status":"{state}","changes":[{{"path":"{path}","kind":{{"type":"add"}},"diff":"one\ntwo\n"}}]}}}}}}"#
                ),
            );
        }
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"interrupted"}}}"#,
        );
        let Some(Development::Changes(changes)) = &session.history.back().unwrap().development
        else {
            panic!("missing changes")
        };
        assert_eq!(changes.files().len(), 1);
        assert_eq!(changes.files().next().unwrap().0, "new.txt");
        assert_eq!(
            changes.totals(),
            Some(LineCounts {
                added: 2,
                removed: 0
            })
        );
    }

    #[test]
    fn automatic_compaction_does_not_loop_when_the_context_remains_large() {
        let mut session = running();
        receive(
            &mut session,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"a","tokenUsage":{"total":{"totalTokens":900},"last":{"totalTokens":90},"modelContextWindow":100}}}"#,
        );
        let done = Json::parse(r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#).unwrap();
        assert_eq!(session.receive(Path::new("workspace"), &done).0.len(), 1);
        receive(
            &mut session,
            r#"{"method":"turn/started","params":{"threadId":"t","turn":{"id":"compact"}}}"#,
        );
        receive(
            &mut session,
            r#"{"method":"item/completed","params":{"threadId":"t","turnId":"compact","item":{"id":"compact-item","type":"contextCompaction"}}}"#,
        );
        receive(
            &mut session,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"compact","tokenUsage":{"total":{"totalTokens":1000},"last":{"totalTokens":95},"modelContextWindow":100}}}"#,
        );
        let compact_done = Json::parse(r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"compact","status":"completed"}}}"#).unwrap();
        assert!(
            session
                .receive(Path::new("workspace"), &compact_done)
                .0
                .is_empty()
        );
        let late = Json::parse(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"compact","tokenUsage":{"total":{"totalTokens":1010},"last":{"totalTokens":96},"modelContextWindow":100}}}"#).unwrap();
        assert!(session.receive(Path::new("workspace"), &late).0.is_empty());
        assert!(!session.busy());
        session.prompt(Path::new("workspace"), "Next".into(), "Next".into(), false);
        session.begin_turn("b");
        let next_done = Json::parse(r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"b","status":"completed"}}}"#).unwrap();
        assert_eq!(
            session.receive(Path::new("workspace"), &next_done).0.len(),
            1
        );
    }

    #[test]
    fn automatic_compaction_requires_known_capacity_and_reaches_the_exact_threshold() {
        for (window, used, expected) in [
            ("null", 232560, false),
            ("0", 232560, false),
            ("258400", 232274, false),
            ("258400", 232560, true),
            ("258400", 258400, true),
        ] {
            let mut session = running();
            receive(
                &mut session,
                r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#,
            );
            let usage = Json::parse(&format!(r#"{{"method":"thread/tokenUsage/updated","params":{{"threadId":"t","turnId":"a","tokenUsage":{{"total":{{"totalTokens":300000}},"last":{{"totalTokens":{used}}},"modelContextWindow":{window}}}}}}}"#)).unwrap();
            let messages = session.receive(Path::new("workspace"), &usage).0;
            assert_eq!(
                messages.len(),
                usize::from(expected),
                "window={window} used={used}"
            );
        }
    }

    #[test]
    fn native_compaction_does_not_reuse_a_pre_compaction_snapshot() {
        let mut session = running();
        let usage = r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"a","tokenUsage":{"total":{"totalTokens":900},"last":{"totalTokens":90},"modelContextWindow":100}}}"#;
        receive(&mut session, usage);
        receive(
            &mut session,
            r#"{"method":"item/completed","params":{"threadId":"t","turnId":"a","item":{"id":"compact","type":"contextCompaction"}}}"#,
        );
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#,
        );
        let messages = session
            .receive(Path::new("workspace"), &Json::parse(usage).unwrap())
            .0;
        assert!(messages.is_empty());
        assert_eq!(session.context_usage.unwrap().used, None);
        assert!(!session.busy());
    }

    #[test]
    fn automatic_compaction_waits_for_idle_and_does_not_retry_a_failed_snapshot() {
        let mut session = running();
        let usage = Json::parse(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"a","tokenUsage":{"total":{"totalTokens":900},"last":{"totalTokens":90},"modelContextWindow":100}}}"#).unwrap();
        assert!(session.receive(Path::new("workspace"), &usage).0.is_empty());
        assert_eq!(session.progress(), Some(Progress::Working));
        let done = Json::parse(r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#).unwrap();
        let messages = session.receive(Path::new("workspace"), &done).0;
        assert_eq!(messages.len(), 1);
        assert_eq!(at(&messages[0], "method"), Some("thread/compact/start"));
        assert_eq!(session.progress(), Some(Progress::Compacting));
        assert!(session.receive(Path::new("workspace"), &usage).0.is_empty());
        receive(
            &mut session,
            r#"{"id":6,"error":{"message":"Compaction unavailable"}}"#,
        );
        assert!(!session.busy());
        assert!(session.receive(Path::new("workspace"), &usage).0.is_empty());
        assert!(
            session.compact().is_some(),
            "manual retry remains available"
        );
    }

    #[test]
    fn native_compaction_updates_progress_without_ending_the_development_turn() {
        let mut session = running();
        receive(
            &mut session,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"a","tokenUsage":{"total":{"totalTokens":900},"last":{"totalTokens":90},"modelContextWindow":100}}}"#,
        );
        let start = r#"{"method":"item/started","params":{"threadId":"t","turnId":"a","item":{"id":"compact","type":"contextCompaction"}}}"#;
        receive(&mut session, start);
        assert_eq!(session.progress(), Some(Progress::Compacting));
        assert!(!session.awaiting_compaction());
        let done = r#"{"method":"item/completed","params":{"threadId":"t","turnId":"a","item":{"id":"compact","type":"contextCompaction"}}}"#;
        receive(&mut session, done);
        receive(&mut session, done);
        assert!(session.started());
        assert_eq!(session.progress(), Some(Progress::Working));
        assert_eq!(session.context_usage.unwrap().used, None);
        assert_eq!(
            session
                .history
                .iter()
                .filter(|m| m.text == t!("agent-compacted"))
                .count(),
            1
        );
        receive(
            &mut session,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"a","tokenUsage":{"total":{"totalTokens":950},"last":{"totalTokens":20},"modelContextWindow":100}}}"#,
        );
        let turn_done = Json::parse(r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#).unwrap();
        assert!(
            session
                .receive(Path::new("workspace"), &turn_done)
                .0
                .is_empty()
        );
        assert_eq!(session.context_usage.unwrap().used, Some(20));
        assert!(!session.busy());
    }

    #[test]
    fn compaction_is_a_separate_rpc_and_turn_without_a_user_message() {
        let mut session = Session {
            thread: Some("t".to_owned()),
            ..Session::default()
        };
        assert_eq!(session.history.len(), 0);
        let request = session.compact().unwrap();
        assert_eq!(at(&request, "method"), Some("thread/compact/start"));
        assert_eq!(at(request.get("params").unwrap(), "threadId"), Some("t"));
        assert_eq!(session.progress(), Some(Progress::Compacting));
        assert!(session.busy() && session.awaiting_compaction());
        assert!(session.compact().is_none());
        assert!(session.interrupt().is_none());
        receive(&mut session, r#"{"id":6,"result":{}}"#);
        assert!(session.awaiting_compaction());
        receive(
            &mut session,
            r#"{"method":"turn/started","params":{"threadId":"other","turn":{"id":"wrong"}}}"#,
        );
        assert!(session.awaiting_compaction());
        receive(
            &mut session,
            r#"{"method":"turn/started","params":{"threadId":"t","turn":{"id":"compact"}}}"#,
        );
        assert!(session.started() && !session.awaiting_compaction());
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"compact","status":"completed"}}}"#,
        );
        assert!(!session.busy());
        assert!(!session.history.iter().any(|m| matches!(m.role, Role::User)));
        assert!(
            session
                .history
                .iter()
                .any(|m| m.text == t!("agent-compacted"))
        );
        session.compact().unwrap();
        receive(
            &mut session,
            r#"{"id":6,"error":{"message":"Rejected compaction"}}"#,
        );
        assert!(!session.busy());
        assert!(
            session
                .history
                .iter()
                .any(|m| matches!(m.role, Role::Error) && m.text == "Rejected compaction")
        );
        session.compact().unwrap();
        session.disconnected();
        assert!(!session.busy() && !session.can_compact());
    }

    #[test]
    fn each_finished_turn_records_its_duration_once() {
        let mut session = Session::default();
        session.begin_test_turn("First question");
        session.turn_started = Some(Instant::now() - Duration::from_secs(15));
        session.add(Role::Codex, "First answer");
        let done = r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#;
        receive(&mut session, done);
        receive(&mut session, done);
        let first = session.history.back().unwrap();
        assert!(
            matches!(first.role, Role::Timing { elapsed, .. } if elapsed >= Duration::from_secs(15))
        );
        assert_eq!(first.turn_key, Some(1));

        session.begin_test_turn("Second question");
        session.turn_started = Some(Instant::now() - Duration::from_secs(8));
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"interrupted"}}}"#,
        );
        let second = session.history.back().unwrap();
        assert!(
            matches!(second.role, Role::Timing { elapsed, .. } if elapsed >= Duration::from_secs(8))
        );
        assert_eq!(second.turn_key, Some(2));
        assert_eq!(
            session
                .history
                .iter()
                .filter(|m| matches!(m.role, Role::Timing { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn context_window_uses_the_latest_call_and_ignores_stale_snapshots() {
        let mut session = running();
        let update = |session: &mut Session, thread, turn, total, last, window| {
            let event = Json::parse(&format!(
                r#"{{"method":"thread/tokenUsage/updated","params":{{"threadId":"{thread}","turnId":"{turn}","tokenUsage":{{"last":{{"totalTokens":{last},"inputTokens":30,"cachedInputTokens":20}},"total":{{"totalTokens":{total},"inputTokens":55,"cachedInputTokens":25}},"modelContextWindow":{window}}}}}}}"#
            )).unwrap();
            session.receive(Path::new("workspace"), &event).1
        };
        assert!(session.context_usage.is_none());
        assert!(!update(&mut session, "other", "a", 90, 40, "80"));
        assert!(update(&mut session, "t", "a", 90, 40, "80"));
        let usage = session.context_usage.unwrap();
        assert_eq!(usage.used, Some(40));
        assert_eq!(usage.fraction(), Some(0.5));
        assert_eq!(usage.last_cache, Some((20, 30)));
        assert_eq!(usage.thread_cache, Some((25, 55)));
        assert!(!update(&mut session, "t", "a", 90, 40, "80"));
        assert!(!update(&mut session, "t", "a", 80, 79, "80"));
        assert_eq!(session.context_usage, Some(usage));

        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#,
        );
        assert!(update(&mut session, "t", "a", 95, 45, "80"));
        assert_eq!(session.context_usage.unwrap().used, Some(45));
        session.prompt(Path::new("workspace"), "Next".into(), "Next".into(), false);
        session.begin_turn("b");
        assert!(update(&mut session, "t", "b", 150, 48, "null"));
        assert!(update(&mut session, "t", "a", 100, 49, "80"));
        let usage = session.context_usage.unwrap();
        assert_eq!(usage.used, Some(48));
        assert_eq!(usage.fraction(), Some(0.6));
        assert!(update(&mut session, "t", "b", 155, 95, "80"));
        assert_eq!(session.context_usage.unwrap().fraction(), Some(1.0));
        assert!(update(&mut session, "t", "b", 160, 30, "0"));
        assert_eq!(session.context_usage.unwrap().fraction(), Some(0.375));
        session.disconnected();
        assert!(session.context_usage.is_none());
        assert!(!update(&mut session, "t", "b", 180, 55, "80"));
    }

    #[test]
    fn cumulative_usage_can_arrive_before_context_occupancy() {
        let mut session = running();
        receive(
            &mut session,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"a","tokenUsage":{"total":{"totalTokens":100000,"inputTokens":90000,"cachedInputTokens":80000}}}}"#,
        );
        let usage = session.context_usage.unwrap();
        assert_eq!(usage.total, 100000);
        assert_eq!(usage.used, None);
        assert_eq!(usage.fraction(), None);
        assert_eq!(usage.thread_cache, Some((80000, 90000)));
    }

    #[test]
    fn context_usage_keeps_known_values_across_partial_updates_and_new_turns() {
        let mut session = running();
        let update = |session: &mut Session, turn: &str, payload: &str| {
            receive(
                session,
                &format!(
                    r#"{{"method":"thread/tokenUsage/updated","params":{{"threadId":"t","turnId":"{turn}","tokenUsage":{payload}}}}}"#
                ),
            );
        };
        update(
            &mut session,
            "a",
            r#"{"last":{"totalTokens":64060,"inputTokens":63860,"cachedInputTokens":62720},"total":{"totalTokens":100000,"inputTokens":90000,"cachedInputTokens":80000},"modelContextWindow":258400}"#,
        );
        let before = session.context_usage.unwrap();
        update(
            &mut session,
            "a",
            r#"{"last":{"totalTokens":0},"total":{"totalTokens":100000},"modelContextWindow":null}"#,
        );
        assert_eq!(session.context_usage, Some(before));
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#,
        );
        session.prompt(Path::new("workspace"), "Next".into(), "Next".into(), false);
        session.begin_turn("b");
        assert_eq!(session.context_usage, Some(before));
        update(
            &mut session,
            "b",
            r#"{"last":{"totalTokens":65000},"total":{"totalTokens":110000},"modelContextWindow":null}"#,
        );
        let after = session.context_usage.unwrap();
        assert_eq!(
            after.window,
            Some(258400),
            "partial update must not erase the known context limit"
        );
        assert_eq!(after.last_cache, before.last_cache);
        assert_eq!(after.thread_cache, before.thread_cache);
        assert_eq!(after.used, Some(65000));
        assert_eq!(after.total, 110000);
        update(&mut session, "b", r#"{"total":{"totalTokens":120000}}"#);
        let total_only = session.context_usage.unwrap();
        assert_eq!(total_only.total, 120000);
        assert_eq!(total_only.used, Some(65000));
        update(
            &mut session,
            "b",
            r#"{"last":{"totalTokens":1},"total":{"totalTokens":115000}}"#,
        );
        assert_eq!(session.context_usage, Some(total_only));
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"b","status":"completed"}}}"#,
        );
        session.compact().unwrap();
        receive(
            &mut session,
            r#"{"method":"turn/started","params":{"threadId":"t","turn":{"id":"compact"}}}"#,
        );
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"compact","status":"completed"}}}"#,
        );
        let compacted = session.context_usage.unwrap();
        assert_eq!(compacted.total, 120000);
        assert_eq!(compacted.thread_cache, total_only.thread_cache);
        assert_eq!(compacted.used, None);
        assert_eq!(compacted.fraction(), None);
    }

    #[test]
    fn finished_turn_uses_its_own_token_delta_and_completion_clock() {
        let mut session = running();
        let usage = |thread, turn, total| {
            format!(
                r#"{{"method":"thread/tokenUsage/updated","params":{{"threadId":"{thread}","turnId":"{turn}","tokenUsage":{{"total":{{"totalTokens":{total}}},"last":{{"totalTokens":10}}}}}}}}"#
            )
        };
        let done = |turn| {
            format!(
                r#"{{"method":"turn/completed","params":{{"threadId":"t","turn":{{"id":"{turn}","status":"completed","completedAt":1700000000}}}}}}"#
            )
        };
        let tokens = |session: &Session, turn| {
            session
                .history
                .iter()
                .find_map(|message| match message.role {
                    Role::Timing { tokens, .. } if message.turn_key == Some(turn) => Some(tokens),
                    _ => None,
                })
                .unwrap()
        };
        let start = |session: &mut Session, turn| {
            session.prompt(Path::new("workspace"), "Next".into(), "Next".into(), false);
            session.begin_turn(turn);
        };
        receive(&mut session, &usage("t", "a", 30));
        receive(&mut session, &usage("t", "a", 70));
        receive(&mut session, &usage("other", "a", 1000));
        receive(&mut session, &done("a"));
        assert_eq!(tokens(&session, 1), Some(70));
        let (_, _, _, h, m, s) = crate::system::local_time_at(1_700_000_000);
        assert!(matches!(
            session.history.back().unwrap().role,
            Role::Timing { clock, .. } if clock == (h, m, s)
        ));

        start(&mut session, "b");
        receive(&mut session, &usage("t", "b", 100));
        receive(&mut session, &usage("t", "a", 80));
        receive(&mut session, &usage("t", "b", 120));
        receive(&mut session, &done("b"));
        assert_eq!(tokens(&session, 1), Some(80));
        assert_eq!(tokens(&session, 2), Some(40));

        start(&mut session, "c");
        receive(&mut session, &done("c"));
        start(&mut session, "d");
        receive(&mut session, &usage("t", "d", 200));
        receive(&mut session, &done("d"));
        assert_eq!(tokens(&session, 3), None);
        assert_eq!(tokens(&session, 4), None);
    }

    #[test]
    fn image_references_are_sent_as_visual_inputs_and_removed_with_the_draft() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("screen shot.png");
        std::fs::write(
            &path,
            winc_editor::paste::encode_png(1, 1, &[255, 0, 0, 255]).unwrap(),
        )
        .unwrap();
        let path = path.to_string_lossy().replace('\\', "/");
        let reference = format!("![image](<{path}>)");
        let draft = format!("Explain this\n{reference}\n{reference}");
        let mut session = running();
        let messages = session.prompt(Path::new("."), draft.clone(), draft.clone(), false);
        let Json::Array(input) = messages[0].get("params").unwrap().get("input").unwrap() else {
            panic!("missing input")
        };
        assert_eq!(
            input.len(),
            2,
            "repeated references must not duplicate the attachment"
        );
        assert_eq!(at(&input[0], "text"), Some(draft.as_str()));
        assert_eq!(at(&input[1], "type"), Some("localImage"));
        assert_eq!(at(&input[1], "path"), Some(path.as_str()));
        for draft in [
            "Only text".to_owned(),
            format!("```markdown\n{reference}\n```"),
            format!("[link](<{path}>)"),
        ] {
            let messages = session.prompt(Path::new("."), draft.clone(), draft, false);
            let Json::Array(input) = messages[0].get("params").unwrap().get("input").unwrap()
            else {
                panic!("missing input")
            };
            assert_eq!(input.len(), 1);
        }
    }

    #[test]
    fn selected_context_does_not_silently_attach_images() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("context.png");
        std::fs::write(&path, b"image").unwrap();
        let prompt = format!(
            "Selected text:\n![image](<{}>)",
            path.to_string_lossy().replace('\\', "/")
        );
        let mut session = running();
        let messages = session.prompt(Path::new("."), "Explain selection".into(), prompt, false);
        let Json::Array(input) = messages[0].get("params").unwrap().get("input").unwrap() else {
            panic!("missing input")
        };
        assert_eq!(input.len(), 1);
    }

    fn running() -> Session {
        let mut session = Session::default();
        let init = session.prompt(
            Path::new("workspace"),
            "修改这里".into(),
            "修改这里\n\nSelected text:\nfn f() {}".into(),
            true,
        );
        assert_eq!(at(&init[0], "method"), Some("initialize"));
        assert_eq!(
            init[0]
                .get("params")
                .and_then(|p| p.get("capabilities"))
                .and_then(|c| c.get("experimentalApi"))
                .and_then(Json::as_bool),
            Some(true),
        );
        let start = receive(&mut session, r#"{"id":1,"result":{"userAgent":"codex"}}"#);
        assert_eq!(at(&start[0], "method"), Some("initialized"));
        assert_eq!(at(&start[1], "method"), Some("thread/start"));
        let params = start[1].get("params").unwrap();
        assert_eq!(at(params, "cwd"), Some("workspace"));
        assert_eq!(at(params, "sandbox"), Some("workspace-write"));
        assert_eq!(at(params, "approvalPolicy"), Some("on-request"));
        assert_eq!(at(params, "approvalsReviewer"), Some("user"));
        let turn = receive(&mut session, SAFE_THREAD);
        assert_eq!(at(&turn[0], "method"), Some("turn/start"));
        assert!(turn[0].compact().contains("Selected text:"));
        assert!(session.history.is_empty());
        receive(&mut session, r#"{"id":3,"result":{"turn":{"id":"a"}}}"#);
        assert!(session.started());
        assert_eq!(session.sent_text(), Some("修改这里"));
        session
    }

    #[test]
    fn structured_questions_reply_once_on_the_original_rpc_in_read_only() {
        let mut session = running();
        session.preferences.permission = Permission::ReadOnly;
        let incoming = r#"{"id":"q:7","method":"item/tool/requestUserInput","params":{"threadId":"t","turnId":"a","itemId":"call","isBlocking":true,"questions":[{"id":"mode","header":"Mode","question":"Choose","options":[{"label":"Quick","description":"Short"},{"label":"Detailed","description":"Full"}]},{"id":"note","header":"Note","question":"Add a note","options":null,"isSecret":true},{"id":"choice","header":"Choice","question":"Private choice","isSecret":true,"options":[{"label":"Private value","description":"Hidden"}]}]}}"#;
        assert!(receive(&mut session, incoming).is_empty());
        let turn = session.active_turn();
        let key = session.user_input().unwrap().key;
        assert!(session.answer_user_input(key).is_none());
        let form = session.user_input_mut().unwrap();
        form.questions[0].select(1);
        form.questions[1].field.as_mut().unwrap().set_text("custom");
        form.questions[2].select(0);
        let (response, transcript) = session.answer_user_input(key).unwrap();
        assert_eq!(
            Some(response),
            Json::parse(
                r#"{"id":"q:7","result":{"answers":{"mode":{"answers":["Detailed"]},"note":{"answers":["custom"]},"choice":{"answers":["Private value"]}}}}"#
            ),
        );
        assert_eq!(transcript.len(), 3);
        assert_eq!(transcript[0].prompt, "Choose");
        assert_eq!(transcript[0].answer, "Detailed – Full");
        assert_eq!(transcript[1].prompt, "Add a note");
        assert_eq!(transcript[2].prompt, "Private choice");
        assert_eq!(transcript[1].answer, "•••");
        assert_eq!(transcript[2].answer, "•••");
        assert!(session.answer_user_input(key).is_none());
        assert!(receive(&mut session, incoming).is_empty());
        assert!(session.user_input().is_none());
        assert_eq!(session.active_turn(), turn);
        assert_eq!(session.preferences.permission, Permission::ReadOnly);
        assert_eq!(session.history.len(), 1);
    }

    #[test]
    fn structured_questions_clear_on_resolution_stop_completion_and_disconnect() {
        let request = |id, thread, turn| {
            format!(
                r#"{{"id":{id},"method":"item/tool/requestUserInput","params":{{"threadId":"{thread}","turnId":"{turn}","itemId":"call","isBlocking":false,"questions":[{{"id":"choice","header":"Mode","question":"Choose","isOther":true,"options":[{{"label":"Quick","description":"Short"}}]}}]}}}}"#
            )
        };
        let mut session = running();
        receive(
            &mut session,
            r#"{"method":"item/agentMessage/delta","params":{"threadId":"t","turnId":"a","itemId":"chat","delta":"Choose one: Quick or Detailed"}}"#,
        );
        assert!(session.user_input().is_none());
        for incoming in [request(7, "other", "a"), request(7, "t", "old")] {
            assert!(receive(&mut session, &incoming)[0].get("error").is_some());
            assert!(session.user_input().is_none());
        }
        assert!(receive(&mut session, &request(7, "t", "a")).is_empty());
        let old = session.user_input().unwrap().key;
        assert!(receive(&mut session, &request(8, "t", "a")).is_empty());
        receive(
            &mut session,
            r#"{"method":"serverRequest/resolved","params":{"threadId":"other","requestId":7}}"#,
        );
        assert_eq!(session.user_input().unwrap().key, old);
        receive(
            &mut session,
            r#"{"method":"serverRequest/resolved","params":{"threadId":"t","requestId":7}}"#,
        );
        assert_ne!(session.user_input().unwrap().key, old);
        assert!(session.answer_user_input(old).is_none());
        assert_eq!(
            at(&session.interrupt().unwrap(), "method"),
            Some("turn/interrupt")
        );
        assert!(session.user_input().is_none());
        assert!(
            receive(&mut session, &request(9, "t", "a"))[0]
                .get("error")
                .is_some()
        );
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"interrupted"}}}"#,
        );
        assert!(!session.busy());

        let mut session = running();
        receive(&mut session, &request(7, "t", "a"));
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#,
        );
        assert!(session.user_input().is_none());

        let mut session = running();
        receive(&mut session, &request(7, "t", "a"));
        session.disconnected();
        assert!(session.user_input().is_none());
    }

    #[test]
    fn streams_the_active_turn_and_reuses_the_thread() {
        let mut session = running();
        let delta = |turn: &str, delta| {
            obj([
                ("method", s("item/agentMessage/delta")),
                (
                    "params",
                    obj([
                        ("threadId", s("t")),
                        ("turnId", s(turn)),
                        ("itemId", s("answer")),
                        ("delta", s(delta)),
                    ]),
                ),
            ])
            .compact()
        };
        receive(&mut session, &delta("old-turn", "ignored"));
        receive(&mut session, &delta("a", "已"));
        receive(&mut session, &delta("a", "修改"));
        receive(
            &mut session,
            r#"{"method":"item/completed","params":{"threadId":"t","turnId":"a","item":{"type":"agentMessage","id":"answer","text":"已修改"}}}"#,
        );
        assert_eq!(session.history.len(), 2);
        assert_eq!(session.history.back().unwrap().text, "已修改");
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#,
        );
        assert!(!session.busy());
        let next = session.prompt(
            Path::new("workspace"),
            "接着做".into(),
            "接着做".into(),
            false,
        );
        assert_eq!(at(&next[0], "method"), Some("turn/start"));
        assert_eq!(at(next[0].get("params").unwrap(), "threadId"), Some("t"));
    }

    #[test]
    fn command_activity_retains_the_full_command() {
        let mut session = running();
        let event = r#"{"method":"item/started","params":{"threadId":"t","turnId":"a","item":{"type":"commandExecution","id":"command","command":"git status --short\ngit diff --stat"}}}"#;
        assert!(receive(&mut session, event).is_empty());
        let message = session.history.back().unwrap();
        let activity = message.activity.as_ref().unwrap();
        assert_eq!(activity.details, "git status --short\ngit diff --stat");
        assert!(activity.has_full_command);
        assert_eq!(session.progress(), Some(Progress::Command));
    }

    #[test]
    fn progress_uses_item_events_and_clears_on_completion() {
        let mut session = running();
        assert_eq!(session.progress(), Some(Progress::Working));
        let event = |session: &mut Session, method: &str, item: &str, turn: &str| {
            let message = format!(
                r#"{{"method":"{method}","params":{{"threadId":"t","turnId":"{turn}","item":{item}}}}}"#
            );
            receive(session, &message);
        };
        let reasoning = r#"{"type":"reasoning","id":"r","content":["unused"]}"#;
        event(&mut session, "item/started", reasoning, "old");
        assert_eq!(session.progress(), Some(Progress::Working));
        event(&mut session, "item/started", reasoning, "a");
        assert_eq!(session.progress(), Some(Progress::Thinking));
        let read = r#"{"type":"commandExecution","id":"read","command":"tool","commandActions":[{"type":"read","path":"a.txt"}]}"#;
        event(&mut session, "item/started", read, "a");
        assert_eq!(session.progress(), Some(Progress::Reading));
        event(&mut session, "item/completed", read, "a");
        assert_eq!(session.progress(), Some(Progress::Thinking));
        event(&mut session, "item/completed", reasoning, "a");
        assert_eq!(session.progress(), Some(Progress::Working));

        let write = r#"{"type":"fileChange","id":"write","status":"completed","changes":[{"path":"src/lib.rs"}]}"#;
        event(&mut session, "item/started", write, "a");
        assert_eq!(session.progress(), Some(Progress::Writing));
        event(&mut session, "item/completed", write, "a");
        let activity = session.history.back().unwrap().activity.as_ref().unwrap();
        assert_eq!(activity.details, "src/lib.rs");
        assert_eq!(activity.state, ActivityState::Completed);
        assert_eq!(session.progress(), Some(Progress::Working));
        let reply = r#"{"type":"agentMessage","id":"reply","text":"ok"}"#;
        event(&mut session, "item/started", reply, "a");
        assert_eq!(session.progress(), Some(Progress::Replying));
        assert_eq!(session.transcript_progress(), Some(Progress::Replying));
        session.interrupt();
        assert_eq!(session.progress(), Some(Progress::Stopping));
        session.disconnected();
        assert_eq!(session.progress(), None);
        assert!(session.history.iter().all(|m| !m.text.contains("unused")));
    }

    #[test]
    fn web_activity_updates_in_place_alongside_running_tools() {
        let mut session = running();
        let send = |session: &mut Session, method: &str, turn: &str, item: &str| {
            receive(
                session,
                &format!(
                    r#"{{"method":"item/{method}","params":{{"threadId":"t","turnId":"{turn}","item":{item}}}}}"#
                ),
            );
        };
        let search = r#"{"type":"webSearch","id":"web","query":"","action":null}"#;
        send(&mut session, "started", "old", search);
        assert_eq!(session.history.len(), 1);
        send(&mut session, "started", "a", search);
        let key = session.history[1].activity.as_ref().unwrap().key;
        assert_eq!(
            session.history[1].activity.as_ref().unwrap().state,
            ActivityState::Running
        );
        assert_eq!(session.progress(), Some(Progress::WebSearch));
        assert_eq!(session.transcript_progress(), None);

        let mcp = r#"{"type":"mcpToolCall","id":"mcp","server":"docs","tool":"read","status":"inProgress"}"#;
        send(&mut session, "started", "a", mcp);
        send(
            &mut session,
            "completed",
            "a",
            r#"{"type":"webSearch","id":"web","query":"","action":{"type":"search","query":"Rust edition","queries":["Rust edition","Rust release notes"]}}"#,
        );
        send(&mut session, "completed", "a", search);
        assert_eq!(session.history.len(), 3);
        let web = session.history[1].activity.as_ref().unwrap();
        assert_eq!(web.key, key);
        assert_eq!(web.state, ActivityState::Completed);
        assert_eq!(web.details, "Rust edition\nRust release notes");
        let tool = session.history[2].activity.as_ref().unwrap();
        assert_eq!(tool.state, ActivityState::Running);
        assert!(tool.summary().contains("docs/read"));

        send(
            &mut session,
            "completed",
            "a",
            r#"{"type":"webSearch","id":"page","query":"","action":{"type":"openPage","url":"https://example.org/"}}"#,
        );
        let page = session.history[3].activity.as_ref().unwrap();
        assert_eq!(page.kind, Progress::OpenWebPage);
        assert_eq!(page.details, "https://example.org/");
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"interrupted"}}}"#,
        );
        assert_eq!(
            session.history[2].activity.as_ref().unwrap().state,
            ActivityState::Interrupted
        );
        assert_eq!(
            session.history[1].activity.as_ref().unwrap().state,
            ActivityState::Completed
        );
    }

    #[test]
    fn command_failure_keeps_command_and_preserves_its_position() {
        let mut session = running();
        receive(
            &mut session,
            r#"{"method":"item/started","params":{"threadId":"t","turnId":"a","item":{"type":"commandExecution","id":"cmd","command":"Get-ChildItem\nGet-Content README.md"}}}"#,
        );
        receive(
            &mut session,
            r#"{"method":"item/agentMessage/delta","params":{"threadId":"t","turnId":"a","itemId":"reply","delta":"Checking the project."}}"#,
        );
        assert_eq!(session.transcript_progress(), None);
        receive(
            &mut session,
            r#"{"method":"item/completed","params":{"threadId":"t","turnId":"a","item":{"type":"commandExecution","id":"cmd","status":"completed","exitCode":1,"aggregatedOutput":"File not found"}}}"#,
        );
        assert_eq!(session.history.len(), 3);
        let activity = session.history[1].activity.as_ref().unwrap();
        assert_eq!(activity.state, ActivityState::Failed);
        assert_eq!(activity.exit, Some(1));
        assert_eq!(activity.output, "File not found");
        assert_eq!(activity.details, "Get-ChildItem\nGet-Content README.md");
        assert!(activity.has_full_command);
    }

    #[test]
    fn command_and_tool_updates_are_available_before_completion() {
        let mut session = running();
        let activity = |session: &Session, index: usize| {
            let a = session.history[index].activity.as_ref().unwrap();
            (a.summary(), a.output.clone(), a.state)
        };

        for event in [
            r#"{"method":"item/started","params":{"threadId":"t","turnId":"a","item":{"type":"commandExecution","id":"cmd","command":"pwsh.exe -NoProfile -NonInteractive -Command 'git status --short'"}}}"#,
            r#"{"method":"item/commandExecution/outputDelta","params":{"threadId":"t","turnId":"old","itemId":"cmd","delta":"stale"}}"#,
            r#"{"method":"item/commandExecution/outputDelta","params":{"threadId":"t","turnId":"a","itemId":"cmd","delta":" M "}}"#,
            r#"{"method":"item/commandExecution/outputDelta","params":{"threadId":"t","turnId":"a","itemId":"cmd","delta":"README.md\n"}}"#,
            r#"{"method":"item/started","params":{"threadId":"t","turnId":"a","item":{"type":"mcpToolCall","id":"tool","server":"docs","tool":"lookup","status":"inProgress"}}}"#,
            r#"{"method":"item/mcpToolCall/progress","params":{"threadId":"t","turnId":"a","itemId":"tool","message":"Searching the index"}}"#,
            r#"{"method":"item/mcpToolCall/progress","params":{"threadId":"t","turnId":"a","itemId":"tool","message":"Fetching the document"}}"#,
        ] {
            receive(&mut session, event);
        }
        let (command, output, state) = activity(&session, 1);
        assert_eq!(output, " M README.md\n");
        assert!(command.contains(" · git status --short"));
        assert_eq!(state, ActivityState::Running);
        let (tool, progress, state) = activity(&session, 2);
        assert!(tool.contains("docs/lookup"));
        assert_eq!(progress, "Fetching the document");
        assert_eq!(state, ActivityState::Running);

        for event in [
            r#"{"method":"item/completed","params":{"threadId":"t","turnId":"a","item":{"type":"commandExecution","id":"cmd","status":"completed","exitCode":0,"aggregatedOutput":" M README.md\n?? new.txt\n"}}}"#,
            r#"{"method":"item/completed","params":{"threadId":"t","turnId":"a","item":{"type":"mcpToolCall","id":"tool","server":"docs","tool":"lookup","status":"completed"}}}"#,
            r#"{"method":"item/mcpToolCall/progress","params":{"threadId":"t","turnId":"a","itemId":"tool","message":"Late update"}}"#,
        ] {
            receive(&mut session, event);
        }
        assert_eq!(activity(&session, 1).1, " M README.md\n?? new.txt\n");
        assert_eq!(activity(&session, 2).1, "Fetching the document");
        assert_eq!(activity(&session, 2).2, ActivityState::Completed);
        assert_eq!(session.history.len(), 3);
    }

    #[test]
    fn terminal_status_yields_to_approval_or_stop() {
        let mut session = running();
        receive(
            &mut session,
            r#"{"method":"item/started","params":{"threadId":"t","turnId":"a","item":{"type":"commandExecution","id":"build","command":"cargo build"}}}"#,
        );
        assert!(session.waiting_for_terminal());
        receive(
            &mut session,
            r#"{"id":"approval","method":"item/commandExecution/requestApproval","params":{"threadId":"t","turnId":"a","command":"cargo build"}}"#,
        );
        assert_eq!(session.progress(), Some(Progress::Approval));
        assert!(!session.waiting_for_terminal());
        let key = session.approval().unwrap().key;
        assert!(session.resolve(key, true).is_some());
        assert!(session.waiting_for_terminal());
        assert!(session.interrupt().is_some());
        assert!(!session.waiting_for_terminal());
        session.disconnected();
        assert!(!session.waiting_for_terminal());
    }

    #[test]
    fn approvals_require_a_visible_matched_request_and_do_not_persist() {
        let mut session = running();
        let ask = |id: &str, turn: &str| {
            format!(
                r#"{{"id":"{id}","method":"item/commandExecution/requestApproval","params":{{"threadId":"t","turnId":"{turn}","command":"cargo test","cwd":"workspace"}}}}"#
            )
        };
        let other = receive(&mut session, &ask("old", "other"));
        assert_eq!(other, [decision(s("old"), "decline")]);
        assert!(session.approval().is_none());
        assert!(receive(&mut session, &ask("first", "a")).is_empty());
        assert!(receive(&mut session, &ask("second", "a")).is_empty());
        assert_eq!(session.progress(), Some(Progress::Approval));
        let first = session.approval().unwrap();
        assert_eq!(first.target, "cargo test");
        assert_eq!(first.location.as_deref(), Some("workspace"));
        let first = first.key;
        assert_eq!(
            session.resolve(first, true),
            Some(decision(s("first"), "accept"))
        );
        assert_eq!(session.resolve(first, true), None);
        let second = session.approval().unwrap().key;
        assert_eq!(
            session.resolve(second, false),
            Some(decision(s("second"), "decline"))
        );
        assert_eq!(
            session.history[1].approval.as_ref().unwrap().state,
            ApprovalState::Allowed
        );
        assert_eq!(
            session.history[2].approval.as_ref().unwrap().state,
            ApprovalState::Denied
        );
        let interrupt = session.interrupt().unwrap();
        assert_eq!(at(&interrupt, "method"), Some("turn/interrupt"));
        assert!(session.interrupt().is_none());
        assert_eq!(
            receive(&mut session, &ask("late", "a")),
            [decision(s("late"), "decline")]
        );
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"interrupted"}}}"#,
        );
        assert!(!session.busy());
    }

    #[test]
    fn does_not_submit_if_the_server_broadens_the_policy() {
        let mut session = Session::default();
        session.prompt(Path::new("workspace"), "hello".into(), "hello".into(), true);
        let broad = SAFE_THREAD.replace("workspaceWrite", "dangerFullAccess");
        assert!(receive(&mut session, &broad).is_empty());
        assert!(!session.busy());
        assert!(!session.connected());
        assert!(matches!(session.history.back().unwrap().role, Role::Error));
    }

    #[test]
    fn model_discovery_and_effort_selection_restore_the_configured_defaults() {
        let mut session = Session::default();
        assert_eq!(at(&session.initialize(), "method"), Some("initialize"));
        let discovery = receive(&mut session, r#"{"id":1,"result":{}}"#);
        assert_eq!(discovery.len(), 2);
        assert_eq!(at(&discovery[1], "method"), Some("model/list"));
        let next = receive(
            &mut session,
            r#"{"id":5,"result":{"data":[{"id":"opaque","model":"chosen-model","displayName":"Chosen","defaultReasoningEffort":"medium","supportedReasoningEfforts":[{"reasoningEffort":"medium"},{"reasoningEffort":"high"},{"reasoningEffort":"high"},{"reasoningEffort":""}]},{"model":"hidden","hidden":true}],"nextCursor":"page-2"}}"#,
        );
        assert_eq!(at(next[0].get("params").unwrap(), "cursor"), Some("page-2"));
        receive(
            &mut session,
            r#"{"id":5,"result":{"data":[{"model":"chosen-model"},{"model":"default-model","displayName":"Configured","defaultReasoningEffort":"medium"}]}}"#,
        );
        assert!(matches!(session.preferences.catalog, ModelCatalog::Ready));
        assert_eq!(session.preferences.models.len(), 2);
        assert!(!session.connected());
        assert_eq!(session.preferences.models[0].efforts, ["medium", "high"]);
        session.preferences.select_effort(0, 1);
        session.preferences.select_effort(0, 99);
        assert!(session.preferences.effort_checked(0, 1));
        assert_eq!(session.preferences.model_label(), "Chosen");
        let root = Path::new("workspace");
        let first = session.prompt(root, "first".into(), "first".into(), false);
        assert_eq!(at(&first[0], "method"), Some("thread/start"));
        let configured = SAFE_THREAD.replace(
            r#""model":"default-model""#,
            r#""model":"default-model","reasoningEffort":"low""#,
        );
        let turn = receive(&mut session, &configured);
        let params = turn[0].get("params").unwrap();
        assert_eq!(at(params, "model"), Some("chosen-model"));
        assert_eq!(at(params, "effort"), Some("high"));
        receive(&mut session, r#"{"id":3,"result":{"turn":{"id":"first"}}}"#);
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"first","status":"completed"}}}"#,
        );
        session.preferences.select_model(None);
        assert_eq!(session.preferences.model_label(), "Configured");
        let turn = session.prompt(root, "second".into(), "second".into(), false);
        let params = turn[0].get("params").unwrap();
        assert_eq!(at(params, "threadId"), Some("t"));
        assert_eq!(at(params, "model"), Some("default-model"));
        assert_eq!(at(params, "effort"), Some("low"));
    }

    #[test]
    fn model_list_failure_can_retry_without_affecting_a_pending_prompt() {
        let mut session = Session::default();
        session.initialize();
        assert!(
            session
                .prompt(
                    Path::new("workspace"),
                    "prompt".into(),
                    "prompt".into(),
                    false
                )
                .is_empty()
        );
        let start = receive(&mut session, r#"{"id":1,"result":{}}"#);
        assert_eq!(at(&start[1], "method"), Some("thread/start"));
        receive(
            &mut session,
            r#"{"id":5,"error":{"message":"unavailable"}}"#,
        );
        assert!(session.waiting());
        assert!(matches!(
            session.preferences.catalog,
            ModelCatalog::Unavailable
        ));
        let retry = session.retry_models().unwrap();
        assert_eq!(at(&retry, "method"), Some("model/list"));
        assert_eq!(
            at(&receive(&mut session, SAFE_THREAD)[0], "method"),
            Some("turn/start")
        );
    }

    #[test]
    fn permission_switch_is_applied_to_the_next_turn_and_read_only_declines_escalation() {
        let mut session = running();
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"a","status":"completed"}}}"#,
        );
        session.preferences.permission = Permission::ReadOnly;
        let root = Path::new("workspace");
        let next = session.prompt(root, "read".into(), "read".into(), false);
        let params = next[0].get("params").unwrap();
        assert_eq!(at(params, "approvalPolicy"), Some("never"));
        assert_eq!(at(params, "approvalsReviewer"), Some("user"));
        let sandbox = params.get("sandboxPolicy").unwrap();
        assert_eq!(at(sandbox, "type"), Some("readOnly"));
        assert_eq!(
            sandbox.get("networkAccess").and_then(Json::as_bool),
            Some(false)
        );
        receive(&mut session, r#"{"id":3,"result":{"turn":{"id":"b"}}}"#);
        let request = r#"{"id":30,"method":"item/commandExecution/requestApproval","params":{"threadId":"t","turnId":"b","command":"echo text"}}"#;
        assert_eq!(
            receive(&mut session, request),
            [decision(Json::Number(30.), "decline")]
        );
        assert!(session.approval().is_none());
        receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"b","status":"completed"}}}"#,
        );
        session.preferences.permission = Permission::Workspace;
        let next = session.prompt(root, "write".into(), "write".into(), false);
        let params = next[0].get("params").unwrap();
        assert_eq!(at(params, "approvalPolicy"), Some("on-request"));
        assert_eq!(
            at(params.get("sandboxPolicy").unwrap(), "type"),
            Some("workspaceWrite")
        );
    }

    #[test]
    fn unattended_and_full_access_use_distinct_cli_sandboxes() {
        let root = Path::new("workspace");
        for (permission, thread_mode, turn_mode, network) in [
            (
                Permission::UnattendedWorkspace,
                "workspace-write",
                "workspaceWrite",
                Some(false),
            ),
            (
                Permission::FullAccess,
                "danger-full-access",
                "dangerFullAccess",
                None,
            ),
        ] {
            let mut session = Session::default();
            session.preferences.permission = permission;
            session.prompt(root, "fixture".into(), "fixture".into(), true);
            let messages = receive(&mut session, r#"{"id":1,"result":{}}"#);
            let thread = messages
                .iter()
                .find(|m| at(m, "method") == Some("thread/start"))
                .unwrap();
            let resume = Session::resume_request(100, root, "t", permission);
            for request in [thread, &resume] {
                let params = request.get("params").unwrap();
                assert_eq!(at(params, "sandbox"), Some(thread_mode));
                assert_eq!(at(params, "approvalPolicy"), Some("never"));
            }
            let turn = receive(
                &mut session,
                &format!(
                    r#"{{"id":2,"result":{{"thread":{{"id":"t"}},"sandbox":{{"type":"{turn_mode}"}},"approvalPolicy":"never"}}}}"#
                ),
            );
            let params = turn[0].get("params").unwrap();
            let sandbox = params.get("sandboxPolicy").unwrap();
            assert_eq!(at(params, "approvalPolicy"), Some("never"));
            assert_eq!(at(sandbox, "type"), Some(turn_mode));
            assert_eq!(
                sandbox.get("networkAccess").and_then(Json::as_bool),
                network
            );
            receive(&mut session, r#"{"id":3,"result":{"turn":{"id":"b"}}}"#);
            let unexpected = r#"{"id":30,"method":"item/commandExecution/requestApproval","params":{"threadId":"t","turnId":"b","command":"echo fixture"}}"#;
            assert_eq!(
                receive(&mut session, unexpected),
                [decision(Json::Number(30.), "decline")]
            );
        }
        assert_eq!(Permission::default(), Permission::Workspace);
    }

    #[test]
    fn file_approvals_require_the_paths_reported_by_the_current_turn() {
        let mut session = running();
        let request = r#"{"id":31,"method":"item/fileChange/requestApproval","params":{"threadId":"t","turnId":"a","itemId":"change"}}"#;
        assert_eq!(
            receive(&mut session, request),
            [decision(Json::Number(31.), "decline")]
        );
        receive(
            &mut session,
            r#"{"method":"item/started","params":{"threadId":"t","turnId":"a","item":{"type":"fileChange","id":"change","changes":[{"path":"src/lib.rs"}]}}}"#,
        );
        assert!(receive(&mut session, request).is_empty());
        assert_eq!(session.approval().unwrap().target, "src/lib.rs");
        session.disconnected();
        assert!(session.approval().is_none());
        assert!(!session.busy());
        assert_eq!(
            session
                .history
                .iter()
                .rev()
                .find_map(|m| m.approval.as_ref())
                .unwrap()
                .state,
            ApprovalState::Expired
        );
    }
}
