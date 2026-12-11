//! 每个窗口的 Agent 面板与本地 Codex 会话。权限状态和文件写入仍由 Codex 管理。

pub(crate) mod images;
mod protocol;
mod sessions;
mod transcript;
mod transport;

pub(crate) use sessions::{CHAT_TAB_LABEL_END, CHAT_TAB_LABEL_START, SessionParts};

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use cpui_render::{Font, Rect};
use winc_config::Json;
use winc_i18n::t;

use super::{App, Focus, NoticeKind};
use crate::field::TextField;
use crate::theme::{ISLAND_GAP, TOP_BAR};

use protocol::Session;

pub(in crate::app) use protocol::ModelCatalog;
pub(crate) use protocol::{
    Activity, ActivityState, AnsweredQuestion, Approval, ApprovalState, ContextUsage, Development,
    EditKind, FilePatch, LineCounts, Message, Permission, Progress, Role, StepState, UserInput,
    effort_label,
};
pub(crate) use transcript::{TextBlock, TextHit, TextKey};

use super::MenuCommand;
use super::input::context_menu::MenuTarget;

const MIN_AGENT_WIDTH: f32 = 244.0;
const MIN_EDITOR_WIDTH: f32 = 230.0;
pub(crate) const AGENT_BUTTON: f32 = 32.0;
const AGENT_GAP: f32 = 4.0;
const CHAT_ROW: f32 = 30.0;

/// 从消息正文生成会话标题；图片附件留在消息里，不把引用路径带进标题。
fn prompt_title(text: &str) -> String {
    let body;
    let text = if text.contains("![") {
        body = images::message_images(text).0;
        body.as_str()
    } else {
        text
    };
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

/// 面板中可操作的控件，按 Tab 顺序排列。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Control {
    Divider,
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
    RemoveImage(usize),
    #[default]
    Input,
    Quick,
    Model,
    Permission,
    Usage,
    Voice,
    Send,
    Deny(u64),
    Allow(u64),
    Approval(u64),
    Summary(u64),
    Changes(u64),
    FilePreview(u64, usize),
    FileDiff(u64, usize),
    Group(u64),
    Activity(u64),
    CopyCommand(u64),
    AnswerChoice(u64, usize, usize),
    AnswerText(u64, usize),
    AnswerPage(u64, usize),
    ContinueAnswers(u64, usize),
    SubmitAnswers(u64),
    Transcript,
    Bubble(u64),
    CopyBubble(u64),
    RestoreDraft(u64),
}

impl MenuCommand {
    pub(in crate::app) fn agent_permission(self) -> Option<Permission> {
        Some(match self {
            Self::AgentWorkspace => Permission::Workspace,
            Self::AgentReadOnly => Permission::ReadOnly,
            Self::AgentUnattendedWorkspace => Permission::UnattendedWorkspace,
            Self::AgentFullAccess => Permission::FullAccess,
            _ => return None,
        })
    }
}

impl Control {
    fn in_chat_bar(self) -> bool {
        matches!(
            self,
            Self::New
                | Self::Sessions
                | Self::Close
                | Self::ChatTab(_)
                | Self::ChatClose(_)
                | Self::ChatMore
        )
    }
    pub(crate) fn bubble_key(self) -> Option<u64> {
        match self {
            Self::Bubble(key) | Self::CopyBubble(key) | Self::RestoreDraft(key) => Some(key),
            _ => None,
        }
    }
    fn is_text(self) -> bool {
        matches!(self, Self::Input | Self::AnswerText(..))
    }

    fn answer_key(self) -> Option<u64> {
        match self {
            Self::AnswerChoice(key, ..)
            | Self::AnswerText(key, ..)
            | Self::AnswerPage(key, ..)
            | Self::ContinueAnswers(key, ..)
            | Self::SubmitAnswers(key) => Some(key),
            _ => None,
        }
    }

    // Text in these controls can be dragged. A stationary click still activates the row.
    fn has_selectable_label(self) -> bool {
        matches!(
            self,
            Self::Group(_)
                | Self::Activity(_)
                | Self::Approval(_)
                | Self::Summary(_)
                | Self::Changes(_)
                | Self::FilePreview(..)
                | Self::FileDiff(..)
                | Self::CopyCommand(_)
                | Self::AnswerChoice(..)
        )
    }
}

pub(crate) struct Agent {
    pub(crate) open: bool,
    pub(crate) draft: TextField,
    pub(crate) images: Vec<images::Attachment>,
    pub(crate) history_images: Vec<images::Attachment>,
    image_loading: HashSet<PathBuf>,
    image_scroll: f32,
    image_epoch: u64,
    pending_images: usize,
    pub(crate) focus: Control,
    keyboard_focus: bool,
    pub(crate) context: Option<(String, String)>,
    usage_open: bool,
    pub(crate) sessions: sessions::Sessions,
    /// 离会话末尾的距离。新回复到达时只在用户原本位于末尾时跟随。
    pub(crate) from_end: f32,
    pub(crate) max_scroll: f32,
    pub(crate) expanded: HashSet<Control>,
    /// 对话内容坐标；滚动偏移在绘制和命中时统一换算。
    pub(crate) transcript_controls: Vec<(Control, Rect)>,
    pub(crate) transcript_anchor: Option<(Control, f32)>,
    pub(crate) reveal_approval: bool,
    pub(crate) reveal_user_input: bool,
    pub(crate) input_lines: usize,
    pub(crate) footer_widths: [f32; 2],
    pub(crate) transcript_text: transcript::Selection,
    pub(crate) bubbles: Vec<(u64, Rect)>,
    pub(crate) bubble_actions: Vec<(Control, Rect)>,
    pub(crate) session: Session,
    pub(crate) markdown: crate::view::AgentMarkdown,
    width: Option<f32>,
    available_width: f32,
    root: Option<PathBuf>,
    generation: u64,
    process: Option<Sender<Json>>,
}

impl Default for Agent {
    fn default() -> Self {
        Self {
            open: false,
            draft: TextField::multiline(),
            images: Vec::new(),
            history_images: Vec::new(),
            image_loading: HashSet::new(),
            image_scroll: 0.0,
            image_epoch: 0,
            pending_images: 0,
            focus: Control::Input,
            keyboard_focus: false,
            context: None,
            usage_open: false,
            sessions: sessions::Sessions::default(),
            from_end: 0.0,
            max_scroll: 0.0,
            expanded: HashSet::new(),
            transcript_controls: Vec::new(),
            transcript_anchor: None,
            reveal_approval: false,
            reveal_user_input: false,
            input_lines: 1,
            footer_widths: [124.0, AGENT_BUTTON],
            transcript_text: transcript::Selection::default(),
            bubbles: Vec::new(),
            bubble_actions: Vec::new(),
            session: Session::default(),
            markdown: crate::view::AgentMarkdown::default(),
            width: None,
            available_width: 0.0,
            root: None,
            generation: 0,
            process: None,
        }
    }
}

impl Agent {
    pub(crate) fn bubble_revealed(&self, key: u64, focus: Focus, hover: super::Hover) -> bool {
        matches!(hover, super::Hover::Agent(c) if c.bubble_key() == Some(key))
            || (focus == Focus::AgentPanel && self.focus.bubble_key() == Some(key))
    }
}

#[cfg(test)]
impl Agent {
    pub(in crate::app) fn capture_rpc(&mut self) -> std::sync::mpsc::Receiver<Json> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.process = Some(tx);
        rx
    }
}

/// 绘制、鼠标和键盘共用的面板布局。
pub(crate) struct Parts {
    pub(crate) chat_row: Rect,
    pub(crate) history: Rect,
    pub(crate) composer: Rect,
    pub(crate) input: Rect,
    pub(crate) images: Rect,
    pub(crate) controls: Vec<(Control, Rect)>,
}

impl Parts {
    fn new(
        card: Rect,
        local: bool,
        context: bool,
        lines: usize,
        widths: [f32; 2],
        images: usize,
        image_scroll: f32,
    ) -> Self {
        use Control::*;
        let inner = card.inset(14.0, 0.0);
        let button_h = if card.w < 272.0 { 28.0 } else { AGENT_BUTTON };
        let row_y = card.y + TOP_BAR;
        let header_button = 28.0;
        let header_y = row_y + (CHAT_ROW - header_button) / 2.0;
        let close = Rect::new(
            inner.right() - header_button,
            header_y,
            header_button,
            header_button,
        );
        let new = Rect::new(
            close.x - header_button - AGENT_GAP,
            header_y,
            header_button,
            header_button,
        );
        let footer = card.bottom() - 14.0;
        let footer_y = footer - 8.0 - button_h;
        let body = inner.inset(8.0, 0.0);
        let send = Rect::new(body.right() - button_h, footer_y, button_h, button_h);
        let voice = Rect::new(send.x - button_h - AGENT_GAP, footer_y, button_h, button_h);
        // Keep a single rhythm when labels collapse; don't stretch the gaps.
        let room = body.w - button_h * 4.0 - AGENT_GAP * 5.0;
        let [model_w, usage_w] = widths;
        let usage_w = if usage_w > AGENT_BUTTON && room >= model_w.min(60.0) + usage_w {
            usage_w
        } else {
            button_h
        };
        let model_w = (room - usage_w).clamp(0.0, model_w);
        let quick = Rect::new(body.x, footer_y, button_h, button_h);
        let model = Rect::new(quick.right() + AGENT_GAP, footer_y, model_w, button_h);
        let usage = Rect::new(voice.x - AGENT_GAP - usage_w, footer_y, usage_w, button_h);
        let permission = Rect::new(usage.x - AGENT_GAP - button_h, footer_y, button_h, button_h);
        let line_h = crate::view::AREA_LINE;
        let image_height = images::height(body.w, images)
            .min(184.0)
            .min((card.h - TOP_BAR - CHAT_ROW - 150.0).max(0.0));
        // Grow only while space remains for the transcript (including an attached question).
        let available =
            (card.h - TOP_BAR - CHAT_ROW - 108.0 - image_height - if context { 29.0 } else { 0.0 })
                .max(line_h);
        let cap = (available / line_h).floor().min(6.0);
        let input_h = line_h * (lines as f32).clamp(1.0, cap);
        let input = Rect::new(
            body.x + 2.0,
            footer_y - 4.0 - input_h,
            body.w - 4.0,
            input_h,
        );
        let attachment = if local && context {
            Rect::new(body.x, input.y - 29.0, body.w, 26.0)
        } else {
            Rect::default()
        };
        let content_top = if attachment.w > 0.0 {
            attachment.y
        } else {
            input.y
        };
        let images_area = if local && images > 0 {
            Rect::new(
                body.x,
                content_top - image_height - 8.0,
                body.w,
                image_height,
            )
        } else {
            Rect::default()
        };
        let composer_top = if images_area.h > 0.0 {
            images_area.y
        } else {
            content_top
        } - 7.0;
        let composer = if local {
            Rect::new(inner.x, composer_top, inner.w, footer - composer_top)
        } else {
            Rect::default()
        };
        let history_y = row_y + CHAT_ROW + 3.0;
        let history_bottom = if local { composer.y - 8.0 } else { footer };
        let mut parts = Self {
            chat_row: Rect::new(
                inner.x,
                row_y,
                (new.x - inner.x - AGENT_GAP).max(0.0),
                CHAT_ROW,
            ),
            history: Rect::new(
                inner.x,
                history_y,
                inner.w,
                (history_bottom - history_y).max(0.0),
            ),
            composer,
            input: if local { input } else { Rect::default() },
            images: images_area,
            controls: vec![
                (New, if local { new } else { Rect::default() }),
                (if local { Sessions } else { Close }, close),
                (Context, attachment),
                (Input, if local { input } else { Rect::default() }),
                (Quick, if local { quick } else { Rect::default() }),
                (Model, if local { model } else { Rect::default() }),
                (Permission, if local { permission } else { Rect::default() }),
                (Usage, if local { usage } else { Rect::default() }),
                (Voice, if local { voice } else { Rect::default() }),
                (Send, if local { send } else { Rect::default() }),
            ],
        };
        for (index, tile, remove) in images::tiles(images_area, images, image_scroll) {
            parts
                .controls
                .push((RemoveImage(index), remove.intersect(images_area)));
            parts
                .controls
                .push((Image(index), tile.intersect(images_area)));
        }
        parts
    }
}

impl App {
    pub(crate) fn agent_enabled(&self) -> bool {
        self.config.agent_enabled == Some(true)
    }

    pub(crate) fn agent_focus_visible(&self, control: Control) -> bool {
        self.agent.keyboard_focus && self.focus == Focus::AgentPanel && self.agent.focus == control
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

    pub(crate) fn agent_parts(&self) -> Option<Parts> {
        self.agent_parts_with(|font, text| {
            self.frame
                .renderer
                .as_ref()
                .map_or(0.0, |r| r.font_system().measure(font, text))
        })
    }

    /// 绘制期间字形缓存已被帧借用；用帧提供的测量函数算出相同的标签几何。
    pub(crate) fn agent_parts_with(
        &self,
        mut measure: impl FnMut(Font, &str) -> f32,
    ) -> Option<Parts> {
        (self.layout.agent.w > 0.0).then(|| {
            let mut parts = Parts::new(
                self.layout.agent,
                self.agent_root().is_some(),
                self.agent.context.is_some(),
                self.agent.input_lines,
                self.agent.footer_widths,
                self.agent.images.len(),
                self.agent.image_scroll,
            );
            if self.agent.sessions.open {
                parts.history = Rect::default();
                parts.composer = Rect::default();
                parts.input = Rect::default();
                parts.images = Rect::default();
                for (_, rect) in &mut parts.controls[2..] {
                    *rect = Rect::default();
                }
            }
            if self.agent_root().is_some() && !self.agent.sessions.open {
                let font = Font::ui(self.fonts.ui_small);
                let controls = self.agent.sessions.tab_controls(parts.chat_row, |key| {
                    measure(font, &self.agent_chat_title(key))
                });
                parts.controls.splice(..0, controls);
            }
            parts
        })
    }

    pub(crate) fn agent_usage_popup(&self) -> Option<Rect> {
        if !self.agent.usage_open {
            return None;
        }
        let parts = self.agent_parts()?;
        let (_, anchor) = parts
            .controls
            .into_iter()
            .find(|(control, rect)| *control == Control::Usage && rect.w > 0.0)?;
        let panel = self.layout.agent.inset(8.0, 4.0);
        let width = panel.w.min(292.0);
        let bottom = parts.composer.y - 6.0;
        let height = (bottom - panel.y).min(196.0);
        let x = (anchor.right() - width).clamp(panel.x, panel.right() - width);
        Some(Rect::new(x, bottom - height, width, height))
    }

    pub(in crate::app) fn dismiss_agent_usage(&mut self) {
        if std::mem::take(&mut self.agent.usage_open) {
            self.request_redraw();
        }
    }

    pub(in crate::app) fn settle_agent_usage(&mut self) {
        if self.focus != Focus::AgentPanel || self.agent.focus != Control::Usage {
            self.dismiss_agent_usage();
        }
    }

    pub(in crate::app) fn place_agent(&mut self) {
        // 换项目时不将上一项目的草稿、审批或对话带到新的工作目录。
        if !self.agent_enabled() {
            if self.agent.open || self.agent.root.is_some() {
                self.reset_agent(false);
            }
        } else if self.agent.root.as_deref() != self.agent_root()
            && (self.agent.open || self.agent.root.is_some())
        {
            self.reset_agent(self.agent.open);
            if self.agent.open && matches!(self.focus, Focus::Agent | Focus::AgentPanel) {
                self.focus_agent(Control::Input);
            }
        }
        let width = self.layout.editor.w;
        self.agent.available_width = width;
        let top = self.layout.editor.y;
        let height = self.layout.editor.bottom() - top;
        if self.agent.open
            && width >= MIN_AGENT_WIDTH + MIN_EDITOR_WIDTH + ISLAND_GAP
            && height >= 210.0
            && !self.git.panel.full
        {
            let w = agent_width(width, self.agent.width);
            let l = &mut self.layout;
            let cut = w + ISLAND_GAP;
            let right = l.editor.right();
            let header = l.top_bar.y;
            l.agent = Rect::new(right - w, header, w, height + top - header);
            for rect in [&mut l.top_bar, &mut l.tabs, &mut l.editor, &mut l.text] {
                rect.w = (rect.w - cut).max(0.0);
            }
            if l.search.h > 0.0 {
                let right = l.search.right() - cut;
                l.search.w = l.search.w.min((l.editor.w - 48.0).max(0.0));
                l.search.x = right - l.search.w;
            }
        } else if matches!(self.focus, Focus::Agent | Focus::AgentPanel) {
            self.ime.field_preedit.clear();
            self.set_focus(Focus::Editor);
        }
    }

    pub(crate) fn agent_divider(&self) -> Rect {
        let dock = self.layout.agent;
        if dock.w <= 0.0 {
            return Rect::default();
        }
        let body = dock.y + TOP_BAR;
        Rect::new(
            dock.x - ISLAND_GAP,
            body,
            ISLAND_GAP + 4.0,
            dock.bottom() - body,
        )
    }

    pub(crate) fn agent_divider_hot(&self) -> bool {
        self.pointer.hover == super::Hover::Agent(Control::Divider)
            || matches!(self.pointer.drag, super::Drag::AgentDivider { .. })
            || self.agent_focus_visible(Control::Divider)
    }

    pub(in crate::app) fn drag_agent_width(&mut self, width: Option<f32>) {
        if self.layout.agent.w <= 0.0 {
            return;
        }
        self.agent.width = width.map(|w| agent_width(self.agent.available_width, Some(w)));
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn focus_agent_divider(&mut self) {
        self.agent.keyboard_focus = false;
        self.focus_agent(Control::Divider);
    }

    fn reset_agent(&mut self, open: bool) {
        self.dismiss_agent_menu();
        let generation = self.agent.generation.wrapping_add(1);
        if self.focus == Focus::Agent {
            self.ime.field_preedit.clear();
        }
        let mut preferences = std::mem::take(&mut self.agent.session.preferences);
        preferences.disconnect();
        preferences.permission = preferences.permission.safe_default();
        preferences.catalog = ModelCatalog::Idle;
        self.agent = Agent {
            open,
            image_epoch: self.agent.image_epoch.wrapping_add(1),
            width: self.agent.width,
            root: open
                .then(|| self.agent_root().map(Path::to_path_buf))
                .flatten(),
            generation,
            ..Agent::default()
        };
        self.agent.session.preferences = preferences;
    }

    pub(in crate::app) fn toggle_agent(&mut self) {
        if !self.agent_enabled() {
            return;
        }
        self.agent.open = !self.agent.open;
        if self.agent.open {
            self.agent.root = self.agent_root().map(Path::to_path_buf);
            self.focus_agent(Control::Input);
        } else {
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
        if self.agent.session.waiting() || self.agent.sessions.blocks_chat() {
            return false;
        }
        let Some(root) = self.agent_root() else {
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
            .and_then(|p| p.strip_prefix(self.agent_root()?).ok())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !self.agent.open {
            self.toggle_agent();
        }
        self.agent.sessions.open = false;
        self.agent.context = Some((name, text));
        self.focus_agent(Control::Input);
        self.request_redraw();
    }

    fn focus_agent(&mut self, mut control: Control) {
        if let Control::Image(index) | Control::RemoveImage(index) = control
            && let Some(parts) = self.agent_parts()
        {
            self.agent.image_scroll = images::reveal(parts.images, index, self.agent.image_scroll);
        }
        if control == Control::Input && self.agent.sessions.open {
            control = Control::Sessions;
        }
        if control == Control::Input && self.agent_root().is_none() {
            control = Control::Close;
        }
        if self.focus != Focus::Agent || self.agent.focus != control {
            self.ime.field_preedit.clear();
        }
        if control != Control::Transcript {
            self.agent.transcript_text.clear();
        }
        self.agent.focus = control;
        self.set_focus(if control.is_text() {
            Focus::Agent
        } else {
            Focus::AgentPanel
        });
    }

    pub(in crate::app) fn agent_key(&mut self, key: &winit::keyboard::Key) -> bool {
        use winit::keyboard::{Key, NamedKey};
        if !matches!(self.focus, Focus::Agent | Focus::AgentPanel) {
            return false;
        }
        match key {
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)
                if self.agent.focus == Control::Divider =>
            {
                self.agent.keyboard_focus = true;
                let direction = if *key == Key::Named(NamedKey::ArrowLeft) {
                    1.0
                } else {
                    -1.0
                };
                self.drag_agent_width(Some(self.layout.agent.w + direction * 24.0));
            }
            Key::Named(NamedKey::Escape) if self.ime.field_preedit.is_empty() => {
                if self.agent.sessions.open {
                    self.close_agent_sessions();
                } else if self.agent.usage_open {
                    self.dismiss_agent_usage();
                } else if self.agent.focus == Control::Transcript
                    && self.agent.transcript_text.text().is_some()
                {
                    self.agent.transcript_text.clear();
                } else {
                    self.toggle_agent();
                }
            }
            Key::Named(NamedKey::Tab) => self.agent_tab(self.pointer.modifiers.shift_key()),
            Key::Named(NamedKey::Enter) if self.ime.field_preedit.is_empty() => {
                self.agent.keyboard_focus = true;
                if matches!(self.agent.focus, Control::AnswerText(..)) {
                    // Editing text is not an implicit submit.
                } else if self.agent.focus == Control::Input && self.pointer.modifiers.shift_key() {
                    self.edit_field(|field| field.insert("\n"));
                } else {
                    self.press_agent(self.agent.focus);
                }
            }
            Key::Named(NamedKey::Space) if self.focus == Focus::AgentPanel => {
                self.agent.keyboard_focus = true;
                self.press_agent(self.agent.focus);
            }
            _ => return false,
        }
        true
    }

    pub(in crate::app) fn agent_tab(&mut self, backward: bool) {
        self.agent.keyboard_focus = true;
        if let Some(parts) = self.agent_session_parts() {
            self.agent_session_tab(&parts, backward);
            return;
        }
        let Some(parts) = self.agent_parts() else {
            return;
        };
        let mut transcript: Vec<_> = self
            .agent
            .transcript_controls
            .iter()
            .chain(&self.agent.bubble_actions)
            .copied()
            .collect();
        transcript.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        let controls: Vec<_> = std::iter::once((Control::Divider, self.agent_divider()))
            .chain(
                parts
                    .controls
                    .iter()
                    .copied()
                    .filter(|(c, _)| c.in_chat_bar()),
            )
            .chain(transcript.iter().copied())
            .chain(parts.controls.iter().copied().filter(|(control, _)| {
                !control.in_chat_bar()
                    && !matches!(control, Control::Image(_) | Control::RemoveImage(_))
            }))
            .chain((0..self.agent.images.len()).flat_map(|index| {
                [
                    (Control::Image(index), parts.images),
                    (Control::RemoveImage(index), parts.images),
                ]
            }))
            .filter_map(|(control, rect)| {
                (rect.w > 0.0 && rect.h > 0.0 && self.agent_control_enabled(control))
                    .then_some(control)
            })
            .collect();
        let control = match controls.iter().position(|c| *c == self.agent.focus) {
            Some(at) => {
                let step = if backward { controls.len() - 1 } else { 1 };
                controls[(at + step) % controls.len()]
            }
            None if self.agent.focus == Control::Transcript && !backward => {
                if self.agent_control_enabled(Control::Input) && parts.input.w > 0.0 {
                    Control::Input
                } else {
                    controls[0]
                }
            }
            None if backward => *controls.last().expect("panel has a header button"),
            None => controls[0],
        };
        self.focus_agent(control);
        if let Some((_, row)) = transcript.iter().find(|(c, _)| *c == control) {
            let scroll = self.agent.max_scroll - self.agent.from_end;
            let scroll = scroll.max(row.bottom() - parts.history.h).min(row.y);
            self.agent.from_end =
                (self.agent.max_scroll - scroll).clamp(0.0, self.agent.max_scroll);
        }
        self.request_redraw();
    }

    pub(crate) fn agent_control_enabled(&self, control: Control) -> bool {
        let sessions = &self.agent.sessions;
        let can_switch = !self.agent.session.busy() && !sessions.blocks_chat();
        match control {
            Control::Voice => false,
            Control::HistoryImage(index) => self.agent.history_images.get(index).is_some(),
            Control::Image(index) | Control::RemoveImage(index) => {
                self.agent.images.get(index).is_some()
            }
            Control::Sessions => self.agent_root().is_some(),
            Control::ChatTab(key) | Control::ChatClose(key) => {
                !sessions.open && !sessions.loading() && can_switch && sessions.has_tab(key)
            }
            Control::ChatMore => !sessions.open,
            Control::SessionTab(_) | Control::SessionMore => sessions.open && !sessions.loading(),
            Control::SessionOpen(index) => {
                sessions.open
                    && !sessions.archived
                    && !sessions.loading()
                    && sessions.entries.get(index).is_some_and(|entry| {
                        sessions.current(&self.agent.session, index)
                            || (can_switch && !entry.active)
                    })
            }
            Control::SessionArchive(index) => {
                sessions.open
                    && !sessions.loading()
                    && sessions.entries.get(index).is_some_and(|entry| {
                        can_switch
                            && (!entry.active || sessions.current(&self.agent.session, index))
                    })
            }
            Control::Send | Control::Input if sessions.blocks_chat() => false,
            Control::Send if self.agent.session.awaiting_compaction() => false,
            Control::Send if self.agent.pending_images > 0 && !self.agent.session.busy() => false,
            Control::Model | Control::Permission | Control::Quick | Control::New => can_switch,
            Control::Context => !self.agent.session.waiting(),
            Control::FilePreview(key, index) => self.agent_file_change(key, index).is_some(),
            Control::FileDiff(key, index) => self
                .agent_file_change(key, index)
                .is_some_and(|(_, patch)| patch.is_some()),
            Control::RestoreDraft(_) => {
                !self.agent.session.busy()
                    && self.agent.draft.text().is_empty()
                    && self.agent.images.is_empty()
                    && self.agent.context.is_none()
            }
            Control::Allow(key) | Control::Deny(key) => {
                self.agent
                    .session
                    .approval()
                    .is_some_and(|approval| approval.key == key)
                    && self.agent.session.progress() != Some(Progress::Stopping)
            }
            Control::AnswerChoice(key, q, index) => self
                .agent
                .session
                .user_input()
                .filter(|form| form.key == key && form.page == q)
                .and_then(|form| form.questions.get(q))
                .is_some_and(|question| index < question.options.len()),
            Control::AnswerText(key, q) => self
                .agent
                .session
                .user_input()
                .filter(|form| form.key == key && form.page == q)
                .and_then(|form| form.questions.get(q))
                .is_some_and(|question| question.field.is_some()),
            Control::AnswerPage(key, page) | Control::ContinueAnswers(key, page) => self
                .agent
                .session
                .user_input()
                .is_some_and(|form| form.key == key && form.can_visit(page)),
            Control::SubmitAnswers(key) => self.agent.session.user_input().is_some_and(|form| {
                form.key == key && form.page + 1 == form.questions.len() && form.complete()
            }),
            _ => true,
        }
    }

    pub(in crate::app) fn agent_control_at(&self, x: f32, y: f32) -> Option<Control> {
        let parts = self.agent_parts()?;
        if let Some(sessions) = self.agent_session_parts()
            && let Some(control) = self.agent_session_at(&sessions, x, y)
        {
            return Some(control);
        }
        if parts.history.contains(x, y) {
            let top = self.agent.max_scroll - self.agent.from_end;
            let doc_y = y - parts.history.y + top;
            self.agent
                .transcript_controls
                .iter()
                .find_map(|(control, row)| {
                    let button = matches!(
                        control,
                        Control::Allow(_)
                            | Control::Deny(_)
                            | Control::AnswerText(..)
                            | Control::AnswerPage(..)
                            | Control::ContinueAnswers(..)
                            | Control::SubmitAnswers(_)
                    );
                    (row.contains(x, doc_y)
                        && self.agent_control_enabled(*control)
                        && (!button || (row.y >= top && row.bottom() <= top + parts.history.h)))
                        .then_some(*control)
                })
                .or_else(|| {
                    self.agent
                        .bubble_actions
                        .iter()
                        .find_map(|&(control, row)| {
                            let key = control.bubble_key()?;
                            (row.contains(x, doc_y)
                                && row.y >= top
                                && row.bottom() <= top + parts.history.h
                                && self.agent_control_enabled(control)
                                && self
                                    .agent
                                    .bubble_revealed(key, self.focus, self.pointer.hover))
                            .then_some(control)
                        })
                })
                .or_else(|| {
                    self.agent.bubbles.iter().rev().find_map(|&(key, row)| {
                        row.contains(x, doc_y).then_some(Control::Bubble(key))
                    })
                })
        } else {
            if let Some((control, _)) = parts.controls.iter().find(|(control, rect)| {
                matches!(control, Control::ChatClose(_))
                    && rect.contains(x, y)
                    && self.agent_control_enabled(*control)
            }) {
                return Some(*control);
            }
            parts.controls.into_iter().find_map(|(control, rect)| {
                (rect.contains(x, y)
                    && (control == Control::Voice || self.agent_control_enabled(control)))
                .then_some(control)
            })
        }
    }

    pub(in crate::app) fn click_agent(&mut self, x: f32, y: f32) {
        if std::mem::take(&mut self.agent.keyboard_focus) {
            self.request_redraw();
        }
        let control = self.agent_control_at(x, y);
        if let Some(parts) = self.agent_parts()
            && parts.history.contains(x, y)
            && control.is_none_or(|c| matches!(c, Control::Bubble(_)) || c.has_selectable_label())
        {
            let doc_y = y - parts.history.y + self.agent.max_scroll - self.agent.from_end;
            let count = self.click_count(x, y);
            let extend = self.pointer.modifiers.shift_key();
            if self.agent.transcript_text.press(x, doc_y, count, extend) {
                self.focus_agent(Control::Transcript);
                let click = control
                    .filter(|c| count == 1 && !extend && c.has_selectable_label())
                    .map(|c| ((x, y), c));
                self.pointer.drag = super::Drag::AgentText { click };
                self.request_redraw();
                return;
            }
            if control.is_none_or(|c| matches!(c, Control::Bubble(_))) {
                self.focus_agent(Control::Transcript);
                self.request_redraw();
                return;
            }
        }
        if let Some(control) = control.filter(|&c| c != Control::Voice) {
            self.focus_agent(control);
            if control.is_text() {
                self.click_field(x, y);
                self.request_redraw();
            } else {
                self.press_agent(control);
            }
        }
    }

    pub(in crate::app) fn agent_text_at(&self, x: f32, y: f32) -> bool {
        self.agent_parts().is_some_and(|p| {
            p.history.contains(x, y)
                && self.agent.transcript_text.contains(
                    x,
                    y - p.history.y + self.agent.max_scroll - self.agent.from_end,
                )
        })
    }

    pub(in crate::app) fn drag_agent_text(&mut self, x: f32, y: f32) {
        let Some(parts) = self.agent_parts() else {
            return;
        };
        if let super::Drag::AgentText {
            click: Some(((left, top), _)),
        } = self.pointer.drag
        {
            if (x - left).abs().max((y - top).abs()) < 3.0 {
                return;
            }
            self.pointer.drag = super::Drag::AgentText { click: None };
        }
        let edge = y.clamp(parts.history.y, parts.history.bottom());
        let outside = y - edge;
        let limit = self.agent.max_scroll;
        if outside != 0.0 {
            let line = crate::view::AREA_LINE;
            let scroll = self.drag_scroll_lines(outside.abs() / line) * line;
            self.agent.from_end =
                (self.agent.from_end - scroll.copysign(outside)).clamp(0.0, limit);
        } else {
            self.pointer.drag_scrolled_at = None;
        }
        self.agent
            .transcript_text
            .drag(x, edge - parts.history.y + limit - self.agent.from_end);
        self.request_redraw();
    }

    pub(in crate::app) fn release_agent_text(&mut self) {
        if let super::Drag::AgentText {
            click: Some(((left, top), control)),
        } = self.pointer.drag
        {
            let (x, y) = self.pointer.mouse;
            if (x - left).abs().max((y - top).abs()) < 3.0
                && self.agent_control_at(x, y) == Some(control)
            {
                self.focus_agent(control);
                self.press_agent(control);
            }
        }
    }

    pub(in crate::app) fn press_agent(&mut self, control: Control) {
        if !self.agent_control_enabled(control) {
            return;
        }
        match control {
            Control::Divider => self.drag_agent_width(None),
            Control::Close => self.toggle_agent(),
            Control::ChatTab(key) | Control::ChatClose(key) => {
                self.press_chat_tab(key, matches!(control, Control::ChatClose(_)))
            }
            Control::ChatMore => {
                if let Some(parts) = self.agent_parts() {
                    self.next_agent_tab_page(parts.chat_row);
                }
            }
            Control::Sessions => {
                if self.agent.sessions.open {
                    self.close_agent_sessions();
                } else {
                    self.open_agent_sessions();
                }
            }
            Control::SessionTab(_)
            | Control::SessionOpen(_)
            | Control::SessionArchive(_)
            | Control::SessionMore => self.press_agent_session(control),
            Control::New if !self.agent.session.busy() => {
                self.new_agent_chat();
                self.focus_agent(Control::Input);
            }
            Control::Context if !self.agent.session.waiting() => {
                self.agent.context = None;
                self.focus_agent(Control::Input);
            }
            Control::HistoryImage(index) => {
                if let Some(image) = self.agent.history_images.get(index) {
                    let path = image.path.clone();
                    self.open_path(&path);
                }
            }
            Control::Image(index) => {
                if let Some(image) = self.agent.images.get(index) {
                    let path = image.path.clone();
                    self.open_path(&path);
                }
            }
            Control::RemoveImage(index) => {
                self.agent.images.remove(index);
                self.focus_agent(Control::Input);
            }
            Control::Send if self.agent.session.busy() => {
                if let Some(message) = self.agent.session.interrupt() {
                    self.send_to_codex(message);
                    self.sync_user_input(None);
                } else if self.agent.session.waiting() {
                    self.disconnect_agent(None);
                }
            }
            Control::Send | Control::Input => self.send_agent_prompt(),
            Control::AnswerChoice(_, q, index) => {
                if let Some(form) = self.agent.session.user_input_mut() {
                    form.questions[q].select(index);
                }
            }
            Control::AnswerPage(key, page) | Control::ContinueAnswers(key, page) => {
                if let Some(form) = self.agent.session.user_input_mut() {
                    form.page = page;
                    let question = &form.questions[page];
                    let focus = if question.options.is_empty()
                        || question
                            .field
                            .as_ref()
                            .is_some_and(|f| !f.text().trim().is_empty())
                    {
                        Control::AnswerText(key, page)
                    } else {
                        Control::AnswerChoice(key, page, question.selected.unwrap_or(0))
                    };
                    self.agent.reveal_user_input = true;
                    self.focus_agent(focus);
                }
            }
            Control::SubmitAnswers(key) => {
                if let Some((message, transcript)) = self.agent.session.answer_user_input(key) {
                    if self.send_to_codex(message) {
                        self.agent.session.record_answers(transcript);
                        self.agent.from_end = 0.0;
                    }
                    self.sync_user_input(Some(key));
                }
            }
            Control::AnswerText(..) => {}
            Control::Quick | Control::Model | Control::Permission => self.open_agent_menu(control),
            Control::Usage => self.agent.usage_open = !self.agent.usage_open,
            Control::Deny(key) | Control::Allow(key) => {
                if let Some(message) = self
                    .agent
                    .session
                    .resolve(key, control == Control::Allow(key))
                {
                    self.send_to_codex(message);
                    if self.agent.session.approval().is_some() {
                        self.agent.reveal_approval = true;
                    }
                }
                self.focus_agent(Control::Input);
            }
            Control::Group(_)
            | Control::Activity(_)
            | Control::Approval(_)
            | Control::Summary(_)
            | Control::Changes(_)
            | Control::FilePreview(..) => {
                if let Some((_, rect)) = self
                    .agent
                    .transcript_controls
                    .iter()
                    .find(|(c, _)| *c == control)
                {
                    let scroll = self.agent.max_scroll - self.agent.from_end;
                    self.agent.transcript_anchor = Some((control, rect.y - scroll));
                    if !self.agent.expanded.remove(&control) {
                        self.agent.expanded.insert(control);
                    } else if let Control::Changes(key) = control {
                        self.agent.expanded.retain(
                            |c| !matches!(c, Control::FilePreview(owner, _) if *owner == key),
                        );
                    }
                }
            }
            Control::CopyCommand(key) => {
                if let Some(activity) = self.agent.session.history.iter().find_map(|m| {
                    m.activity
                        .as_ref()
                        .filter(|a| a.key == key && a.has_full_command)
                }) {
                    self.set_clipboard(activity.details.clone(), false);
                }
            }
            Control::FileDiff(key, index) => self.open_agent_file_diff(key, index),
            Control::CopyBubble(key) | Control::RestoreDraft(key) => {
                if let Some(message) = self.agent.session.history.iter().find(|m| m.key == key) {
                    if matches!(control, Control::CopyBubble(_)) {
                        let text = if message.answers.is_empty() {
                            message.text.clone()
                        } else {
                            message
                                .answers
                                .iter()
                                .map(|q| format!("{}\n{}", q.prompt, q.answer))
                                .collect::<Vec<_>>()
                                .join("\n\n")
                        };
                        self.set_clipboard(text, false);
                    } else if matches!(message.role, Role::User) {
                        let text = message.text.clone();
                        self.restore_agent_draft(&text);
                        self.focus_agent(Control::Input);
                    }
                }
            }
            Control::New
            | Control::Context
            | Control::Transcript
            | Control::Bubble(_)
            | Control::Voice => {}
        }
        self.request_redraw();
    }

    fn agent_file_change(&self, key: u64, index: usize) -> Option<(&str, Option<&FilePatch>)> {
        let message = self.agent.session.history.iter().find(|m| m.key == key)?;
        if let Some(Development::Changes(changes)) = &message.development {
            let (path, _) = changes.files().nth(index)?;
            return Some((path, changes.patch(path)));
        }
        let edit = message.activity.as_ref()?.edits.get(index)?;
        Some((&edit.path, edit.patch.as_ref()))
    }

    fn open_agent_file_diff(&mut self, key: u64, index: usize) {
        let Some((path, patch)) = self.agent_file_change(key, index) else {
            return;
        };
        let path = Path::new(path);
        let name = winc_editor::display_name(path);
        let Some(mut view) = patch.and_then(|patch| patch.diff_view(&name)) else {
            self.notify_agent_error(t!("agent-file-diff-unavailable", name = name.as_ref()));
            return;
        };
        view.snapshot_path = Some(path.to_path_buf());
        let relative = self
            .agent_root()
            .and_then(|root| path.strip_prefix(root).ok());
        let path = relative.unwrap_or(path).to_string_lossy();
        let title = t!("agent-file-diff-title", path = path.as_ref());
        let index = self.editor.show_diff(&title, view);
        self.focus = Focus::Editor;
        self.relayout();
        if let Some(top) = self.diff_hunk_scroll(index, 0) {
            super::scroll::set_scroll_line(&mut self.editor.documents[index], top);
        }
        self.clamp_scroll();
    }

    fn open_agent_menu(&mut self, control: Control) {
        let target = match control {
            Control::Quick => MenuTarget::AgentQuick,
            Control::Model => MenuTarget::AgentModel,
            Control::Permission => MenuTarget::AgentPermission,
            _ => return,
        };
        let Some(parts) = self.agent_parts() else {
            return;
        };
        let Some((_, rect)) = parts
            .controls
            .into_iter()
            .find(|(c, r)| *c == control && r.w > 0.0)
        else {
            return;
        };
        if control == Control::Model
            && matches!(self.agent.session.preferences.catalog, ModelCatalog::Idle)
        {
            self.load_agent_models();
        }
        if control == Control::Quick {
            let composer = parts.composer;
            self.open_context_menu(target, (composer.x, composer.y));
            self.align_popup(composer.x + 26.0, Some((composer.y, composer.bottom())));
        } else {
            self.open_context_menu(target, (rect.x, rect.y));
            self.align_popup(rect.x + 8.0, Some((rect.y, rect.bottom())));
        }
    }

    fn refresh_agent_model_menu(&mut self) {
        if self
            .overlays
            .context_menu
            .as_ref()
            .is_some_and(|m| m.target == MenuTarget::AgentModel)
        {
            self.open_agent_menu(Control::Model);
        }
    }

    pub(in crate::app) fn agent_slash_query(&self) -> Option<&str> {
        if self.focus != Focus::Agent
            || self.agent.focus != Control::Input
            || self.agent.session.busy()
            || self.agent.sessions.blocks_chat()
        {
            return None;
        }
        let query = self.agent.draft.text().strip_prefix('/')?;
        query
            .bytes()
            .all(|c| c.is_ascii_alphabetic())
            .then_some(query)
    }

    pub(in crate::app) fn sync_agent_slash(&mut self) {
        let Some(query) = self.agent_slash_query() else {
            self.settle_agent_slash();
            return;
        };
        let select_first = !query.is_empty();
        let Some(parts) = self.agent_parts() else {
            return;
        };
        self.open_context_menu(MenuTarget::AgentSlash, (parts.composer.x, parts.composer.y));
        if select_first {
            self.highlight_first_popup_item();
        }
    }

    fn has_agent_menu(&self, test: impl FnOnce(&MenuTarget) -> bool) -> bool {
        self.overlays
            .context_menu
            .as_ref()
            .is_some_and(|menu| test(&menu.target))
    }

    pub(in crate::app) fn settle_agent_slash(&mut self) {
        if self.has_agent_menu(|target| *target == MenuTarget::AgentSlash)
            && self.agent_slash_query().is_none()
        {
            self.dismiss_popup();
        }
    }

    fn dismiss_agent_menu(&mut self) {
        if self.has_agent_menu(|target| {
            matches!(
                target,
                MenuTarget::AgentQuick
                    | MenuTarget::AgentSlash
                    | MenuTarget::AgentModel
                    | MenuTarget::AgentPermission
            )
        }) {
            self.dismiss_popup();
        }
    }

    pub(in crate::app) fn run_agent_menu(&mut self, command: MenuCommand, slash: bool) {
        if self.agent.session.busy()
            || self.agent.sessions.blocks_chat()
            || self.agent_root().is_none()
            || self.agent_parts().is_none()
        {
            return;
        }
        if slash {
            if self.agent_slash_query().is_none() || !self.ime.field_preedit.is_empty() {
                return;
            }
            if command == MenuCommand::AgentCompact && !self.agent.session.can_compact() {
                return;
            }
            self.agent.draft = TextField::multiline();
        }
        if let Some(permission) = command.agent_permission() {
            if permission == Permission::FullAccess {
                if self.agent.session.preferences.permission != permission {
                    self.confirm_agent_full_access();
                }
            } else {
                self.agent.session.preferences.permission = permission;
            }
            self.request_redraw();
            return;
        }
        let preferences = &mut self.agent.session.preferences;
        match command {
            MenuCommand::AgentNewChat => self.press_agent(Control::New),
            MenuCommand::AgentCompact => {
                if let Some(message) = self.agent.session.compact() {
                    self.focus_agent(Control::Input);
                    self.agent.from_end = 0.0;
                    self.send_to_codex(message);
                }
            }
            MenuCommand::AgentPickModel => {
                self.focus_agent(Control::Model);
                self.open_agent_menu(Control::Model);
            }
            MenuCommand::AgentPickPermission => {
                self.focus_agent(Control::Permission);
                self.open_agent_menu(Control::Permission);
            }
            MenuCommand::AgentContextStatus => {
                self.focus_agent(Control::Usage);
                self.agent.usage_open = true;
            }
            MenuCommand::AgentModel(index) => preferences.select_model(index),
            MenuCommand::AgentEffort(model, effort) => preferences.select_effort(model, effort),
            MenuCommand::AgentModelsRetry => {
                self.load_agent_models();
                self.open_agent_menu(Control::Model);
            }
            _ => return,
        }
        self.request_redraw();
    }

    fn confirm_agent_full_access(&mut self) {
        let Some(root) = self.agent_root().map(Path::to_path_buf) else {
            return;
        };
        let tab = self.agent.sessions.active_tab();
        let generation = self.agent.generation;
        self.show_alert(
            t!("agent-permission-full-access-confirm"),
            t!("agent-permission-full-access-warning"),
            vec![
                super::AlertButton::cancel(t!("common-cancel")),
                super::AlertButton {
                    key: Some(super::AlertKey::Command('a')),
                    ..super::AlertButton::destructive(t!("agent-permission-full-access-enable"))
                        .mnemonic('a')
                },
            ],
            None,
            move |choice, _| {
                (choice == 1).then(|| {
                    super::UserEvent::AgentFullAccessConfirmed(generation, tab, root.clone())
                })
            },
        );
    }

    pub(in crate::app) fn agent_full_access_confirmed(
        &mut self,
        generation: u64,
        tab: u64,
        root: &Path,
    ) {
        if generation == self.agent.generation
            && self.agent.sessions.active_tab() == tab
            && self.agent_enabled()
            && self.agent.open
            && self.agent_root() == Some(root)
            && self.agent_control_enabled(Control::Permission)
        {
            self.agent.session.preferences.permission = Permission::FullAccess;
            self.request_redraw();
        }
    }

    fn start_agent_process(&mut self) -> Option<bool> {
        // Keep the current generation until AgentClosed delivers a pipe/startup
        // error, even if a send has already marked its session disconnected.
        if self.agent.process.is_some() {
            return Some(false);
        }
        let proxy = self.link.proxy.clone()?;
        self.agent_root()?;
        self.agent.generation = self.agent.generation.wrapping_add(1);
        self.agent.process = Some(transport::start(
            self.format.formatter.shell().clone(),
            proxy,
            self.agent.generation,
        ));
        Some(true)
    }

    fn load_agent_models(&mut self) {
        match self.start_agent_process() {
            Some(true) => {
                let initialize = self.agent.session.initialize();
                self.send_to_codex(initialize);
            }
            Some(false) => {
                if let Some(message) = self.agent.session.retry_models() {
                    self.send_to_codex(message);
                }
            }
            None => {
                self.agent.session.preferences.catalog = ModelCatalog::Unavailable;
                self.notify_agent_error(t!("agent-disconnected"));
            }
        }
    }

    fn send_agent_prompt(&mut self) {
        if self.agent.pending_images > 0
            || !self.agent_enabled()
            || !self.agent.open
            || self.agent.session.busy()
            || self.agent.sessions.open
            || self.agent.sessions.blocks_chat()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let text = self.agent.draft.text().trim();
        let Some(root) = self.agent_root().map(Path::to_path_buf) else {
            return;
        };
        if text.is_empty() && self.agent.images.is_empty() {
            return;
        }
        if text.len() > 16 * 1024 {
            self.notify_agent_error(t!("agent-prompt-too-large"));
            return;
        }
        if self.agent.root.as_deref() != Some(&root) {
            self.reset_agent(true);
            return;
        }
        if self.reopen_agent_tab_if_disconnected() {
            return;
        }
        let Some(start) = self.start_agent_process() else {
            self.notify_agent_error(t!("agent-disconnected"));
            return;
        };
        let text = self.agent_draft_message();
        let prompt = self.agent.context.as_ref().map_or_else(
            || text.clone(),
            |(file, selection)| format!("{text}\n\nFile: {file}\nSelected text:\n{selection}"),
        );
        let messages = self.agent.session.prompt(&root, text, prompt, start);
        self.agent.from_end = 0.0;
        for message in messages {
            self.send_to_codex(message);
        }
    }

    fn send_to_codex(&mut self, message: Json) -> bool {
        match self.agent.process.as_ref() {
            Some(tx) if tx.send(message).is_ok() => return true,
            // A closed sender already has a more specific AgentClosed event on the way.
            Some(_) => {}
            None => self.notify_agent_error(t!("agent-disconnected")),
        }
        self.agent.sessions.cancel_pending();
        self.agent.session.disconnected();
        self.sync_user_input(None);
        false
    }

    fn sync_user_input(&mut self, previous: Option<u64>) {
        let current = self.agent.session.user_input().map(|form| form.key);
        if current.is_some() && current != previous {
            self.agent.reveal_user_input = true;
        }
        if matches!(self.focus, Focus::Agent | Focus::AgentPanel)
            && let Some(key) = self.agent.focus.answer_key()
            && current != Some(key)
        {
            self.focus_agent(Control::Input);
        }
    }

    pub(in crate::app) fn agent_message(&mut self, generation: u64, message: &Json) {
        if self.agent.generation != generation
            || !self.agent_enabled()
            || self.agent.root.as_deref() != self.agent_root()
        {
            return;
        }
        if self.agent.root.is_none() {
            return;
        }
        if self.receive_agent_session(message) {
            return;
        }
        let root = self.agent.root.as_deref().expect("checked project");
        let was_waiting = self.agent.session.waiting();
        let approval_before = self.agent.session.approval().map(|a| a.key);
        let user_input_before = self.agent.session.user_input().map(|form| form.key);
        let turn_before = self.agent.session.active_turn();
        let loading_models = matches!(
            self.agent.session.preferences.catalog,
            ModelCatalog::Loading
        );
        let (messages, changed, error) = self.agent.session.receive(root, message);
        self.sync_agent_tab();
        if let Some(error) = error {
            self.notify_agent_error(error);
        }
        if loading_models && !self.agent.session.reusable() {
            // Initialization failed and was reported above. Retire this generation's
            // connection so its later EOF doesn't report the same failure again.
            self.agent.process = None;
            self.agent.sessions.cancel_pending();
        }
        if self.agent.session.started()
            && was_waiting
            && self.agent.session.sent_text() == Some(self.agent_draft_message().as_str())
        {
            self.agent.draft = TextField::multiline();
            self.agent.images.clear();
            self.agent.context = None;
        }
        for message in messages {
            self.send_to_codex(message);
        }
        self.flush_agent_session_list();
        if changed {
            self.settle_agent_slash();
            self.sync_user_input(user_input_before);
            let approval_after = self.agent.session.approval().map(|a| a.key);
            if approval_after.is_some() && approval_before != approval_after {
                self.agent.reveal_approval = true;
            }
            if self.focus == Focus::AgentPanel {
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
                    && self.agent.session.active_turn().is_none()
                    && self.agent.session.history.iter().any(|m| {
                        m.turn_key == Some(turn)
                            && (m
                                .activity
                                .as_ref()
                                .is_some_and(|a| a.key == key && !a.is_featured_file())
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
            if loading_models
                && !matches!(
                    self.agent.session.preferences.catalog,
                    ModelCatalog::Loading
                )
            {
                self.refresh_agent_model_menu();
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

    fn notify_agent_error(&mut self, error: impl Into<String>) {
        self.notify(NoticeKind::Error, error);
    }

    fn disconnect_agent(&mut self, error: Option<String>) {
        self.agent.process = None;
        self.agent.sessions.cancel_pending();
        if self.has_agent_menu(|target| {
            matches!(target, MenuTarget::AgentQuick | MenuTarget::AgentSlash)
        }) {
            self.dismiss_popup();
        }
        if let Some(error) = error {
            if self.agent.session.busy() || self.agent.session.connected() {
                self.agent.session.add(Role::Error, error.clone());
            }
            self.notify_agent_error(error);
        }
        self.agent.session.disconnected();
        self.sync_user_input(None);
        self.refresh_agent_model_menu();
        if self.agent.open && self.focus == Focus::AgentPanel {
            self.focus_agent(Control::Input);
        }
        self.request_redraw();
    }

    pub(in crate::app) fn scroll_agent(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if let Some(parts) = self.agent_session_parts() {
            if parts.list.contains(x, y) {
                self.scroll_agent_sessions(&parts, dy);
                return true;
            }
            return false;
        }
        let Some(parts) = self.agent_parts() else {
            return false;
        };
        if parts.images.contains(x, y) {
            let max =
                (images::height(parts.images.w, self.agent.images.len()) - parts.images.h).max(0.0);
            self.agent.image_scroll = (self.agent.image_scroll - dy).clamp(0.0, max);
        } else if parts.input.contains(x, y) {
            self.agent.draft.wheel_scroll(dy);
        } else if parts.history.contains(x, y) {
            self.agent.from_end = (self.agent.from_end - dy).clamp(0.0, self.agent.max_scroll);
        } else {
            return false;
        }
        self.request_redraw();
        true
    }
}

fn agent_width(available: f32, preferred: Option<f32>) -> f32 {
    preferred
        .unwrap_or_else(|| (available * 0.40).min(430.0))
        .round()
        .clamp(
            MIN_AGENT_WIDTH,
            (available - MIN_EDITOR_WIDTH - ISLAND_GAP).max(MIN_AGENT_WIDTH),
        )
}
