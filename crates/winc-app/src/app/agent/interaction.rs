//! Agent 面板的键鼠交互：焦点、命中、文本选择和控件操作。

use std::collections::HashSet;
use std::path::Path;

use winc_i18n::t;

use crate::app::{App, Drag, Focus, Hover, scroll};

use super::{Agent, Control, Development, FilePatch, Progress, Role, images};

impl Control {
    pub(super) fn in_chat_bar(self) -> bool {
        matches!(
            self,
            Self::Maximize
                | Self::New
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

    pub(super) fn answer_key(self) -> Option<u64> {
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
                | Self::ActivityImage(_)
                | Self::Approval(_)
                | Self::Summary(_)
                | Self::Changes(_)
                | Self::FilePreview(..)
                | Self::FileDiff(..)
                | Self::Link(..)
                | Self::CopyCommand(_)
                | Self::SubagentOpen(..)
                | Self::SubagentAction(..)
                | Self::SubagentParent
                | Self::SubagentRefresh
                | Self::AnswerChoice(..)
        )
    }
}

impl Agent {
    pub(crate) fn bubble_revealed(&self, key: u64, focus: Focus, hover: Hover) -> bool {
        matches!(hover, Hover::Agent(c) if c.bubble_key() == Some(key))
            || (focus == Focus::AgentPanel && self.focus.bubble_key() == Some(key))
    }
}

impl App {
    pub(crate) fn agent_focus_visible(&self, control: Control) -> bool {
        self.agent.keyboard_focus && self.focus == Focus::AgentPanel && self.agent.focus == control
    }

    pub(in crate::app) fn focus_agent_divider(&mut self) {
        self.agent.keyboard_focus = false;
        self.focus_agent(Control::Divider);
    }

    pub(super) fn focus_agent(&mut self, mut control: Control) {
        if let Control::Image(index) | Control::RemoveImage(index) = control
            && let Some(parts) = self.agent_parts()
        {
            self.agent.chat.image_scroll =
                images::reveal(parts.images, index, self.agent.chat.image_scroll);
        }
        if let Control::Queued(key) | Control::RemoveQueued(key) = control
            && let Some(parts) = self.agent_parts()
            && let Some(index) = self
                .agent
                .chat
                .session
                .queue
                .iter()
                .position(|q| q.key == key)
        {
            let y = index as f32 * 44.0;
            let max = (self.agent.chat.session.queue.len() as f32 * 44.0 - parts.queue.h).max(0.0);
            self.agent.chat.queue_scroll = self
                .agent
                .chat
                .queue_scroll
                .min(max)
                .min(y)
                .max(y + 44.0 - parts.queue.h)
                .max(0.0);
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
            self.agent.chat.transcript_text.clear();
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
        if self.agent_outline_key(key) {
            return true;
        }
        if let Control::Queued(id) | Control::RemoveQueued(id) = self.agent.focus
            && matches!(key, Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown))
            && let Some(index) = self
                .agent
                .chat
                .session
                .queue
                .iter()
                .position(|q| q.key == id)
        {
            let next = if *key == Key::Named(NamedKey::ArrowUp) {
                index.saturating_sub(1)
            } else {
                (index + 1).min(self.agent.chat.session.queue.len() - 1)
            };
            let id = self.agent.chat.session.queue[next].key;
            self.focus_agent(Control::Queued(id));
            self.request_redraw();
            return true;
        }
        match key {
            Key::Named(
                name @ (NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::PageUp
                | NamedKey::PageDown
                | NamedKey::Home
                | NamedKey::End),
            ) if self.agent.focus == Control::Transcript => {
                if let Some(parts) = self.agent_parts() {
                    let delta = match name {
                        NamedKey::ArrowUp => -24.0,
                        NamedKey::ArrowDown => 24.0,
                        NamedKey::PageUp => -parts.history.h * 0.9,
                        NamedKey::PageDown => parts.history.h * 0.9,
                        NamedKey::Home => -f32::MAX,
                        _ => f32::MAX,
                    };
                    self.scroll_agent(
                        parts.history.x + parts.history.w / 2.0,
                        parts.history.y + parts.history.h / 2.0,
                        delta,
                    );
                }
            }
            Key::Named(
                name @ (NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::PageUp
                | NamedKey::PageDown
                | NamedKey::Home
                | NamedKey::End),
            ) if self.agent.focus == Control::Usage && self.agent_usage_popup().is_some() => {
                let card = self.agent_usage_popup().unwrap();
                let page =
                    (card.h - 2.0 * super::USAGE_PAD - super::USAGE_ROW).max(super::USAGE_ROW);
                let delta = match name {
                    NamedKey::ArrowUp => -super::USAGE_ROW,
                    NamedKey::ArrowDown => super::USAGE_ROW,
                    NamedKey::PageUp => -page,
                    NamedKey::PageDown => page,
                    NamedKey::Home => f32::NEG_INFINITY,
                    _ => f32::INFINITY,
                };
                self.scroll_agent_usage(card, delta);
            }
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
                    && self.agent.chat.transcript_text.text().is_some()
                {
                    self.agent.chat.transcript_text.clear();
                } else if self.agent.maximized {
                    self.toggle_agent_maximized();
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
            .chat
            .transcript_controls
            .iter()
            .chain(&self.agent.chat.bubble_actions)
            .copied()
            .collect();
        transcript.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        let mut links = HashSet::new();
        transcript
            .retain(|(control, _)| !matches!(control, Control::Link(..)) || links.insert(*control));
        let controls: Vec<_> = std::iter::once((Control::Divider, self.agent_divider()))
            .chain(
                parts
                    .controls
                    .iter()
                    .copied()
                    .filter(|(c, _)| c.in_chat_bar()),
            )
            .chain(std::iter::once((Control::Outline, parts.outline)))
            .chain(
                self.agent
                    .chat
                    .outline
                    .hits
                    .iter()
                    .copied()
                    .filter(|(c, _)| matches!(c, Control::OutlineEntry(_) | Control::OutlinePin)),
            )
            .chain(transcript.iter().copied())
            .chain(parts.controls.iter().copied().filter(|(control, _)| {
                !control.in_chat_bar()
                    && !matches!(control, Control::Image(_) | Control::RemoveImage(_))
            }))
            .chain((0..self.agent.chat.images.len()).flat_map(|index| {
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
            let scroll = self.agent.chat.max_scroll - self.agent.chat.from_end;
            let scroll = scroll.max(row.bottom() - parts.history.h).min(row.y);
            self.agent.chat.from_end =
                (self.agent.chat.max_scroll - scroll).clamp(0.0, self.agent.chat.max_scroll);
        }
        self.request_redraw();
    }

    pub(crate) fn agent_control_enabled(&self, control: Control) -> bool {
        let sessions = &self.agent.sessions;
        let can_edit = !self.agent.chat.busy() && !sessions.blocks_chat();
        if self.agent.chat.subagent_parent.is_some()
            && matches!(
                control,
                Control::Input
                    | Control::Send
                    | Control::Enqueue
                    | Control::Quick
                    | Control::Model
                    | Control::Permission
                    | Control::Context
                    | Control::RestoreDraft(_)
                    | Control::Allow(_)
                    | Control::Deny(_)
                    | Control::Queued(_)
            )
        {
            return false;
        }

        match control {
            Control::Outline | Control::OutlinePin => {
                self.agent_outline_enabled() && !self.agent.chat.outline.hits.is_empty()
            }
            Control::OutlineEntry(index) => {
                self.agent_outline_enabled() && index < self.agent.chat.outline.entries.len()
            }
            Control::SubagentParent => self
                .agent
                .chat
                .subagent_parent
                .as_deref()
                .is_some_and(|id| self.agent.sessions.thread_tab(id).is_some()),
            Control::SubagentRefresh => {
                self.agent.chat.subagent_parent.is_some() && !sessions.loading()
            }
            Control::SubagentOpen(key, index) => {
                !sessions.loading() && self.agent_subagent(key, index).is_some()
            }
            Control::SubagentAction(key, index, action) => {
                self.agent.chat.subagent_parent.is_none()
                    && !sessions.blocks_chat()
                    && self.agent.chat.session.connected()
                    && self
                        .agent_subagent(key, index)
                        .is_some_and(|m| m.allows(action))
            }
            Control::Voice => false,
            Control::Plan => {
                can_edit
                    && !sessions.open
                    && self.agent_root().is_some()
                    && self.agent.chat.session.can_choose_plan()
            }
            Control::Enqueue => {
                !sessions.blocks_chat()
                    && !self.agent.chat.stop_pending
                    && self.agent.chat.pending_images == 0
                    && (!self.agent.chat.draft.text().trim().is_empty()
                        || !self.agent.chat.images.is_empty())
            }
            Control::Queued(key) => self.agent.chat.session.can_steer(key),
            Control::RemoveQueued(key) => {
                self.agent.chat.session.queue.iter().any(|q| q.key == key)
                    && !self.agent.chat.session.queued_in_flight(key)
            }
            Control::HistoryImage(index) => self.agent.chat.history_images.get(index).is_some(),
            Control::ActivityImage(key) => self.agent_activity_image(key).is_some(),
            Control::Image(index) | Control::RemoveImage(index) => {
                self.agent.chat.images.get(index).is_some()
            }
            Control::Sessions => self.agent_root().is_some(),
            Control::ChatTab(key) => {
                !sessions.open && !sessions.blocks_chat() && sessions.has_tab(key)
            }
            Control::ChatClose(key) => {
                !sessions.open
                    && !sessions.blocks_chat()
                    && self
                        .agent
                        .chat_at(key)
                        .is_some_and(|chat| !chat.busy() && chat.session.queue.is_empty())
            }
            Control::ChatMore => !sessions.open,
            Control::SessionTab(_) | Control::SessionMore => sessions.open && !sessions.loading(),
            Control::SessionOpen(index) => {
                sessions.open
                    && !sessions.archived
                    && !sessions.loading()
                    && sessions.entries.get(index).is_some_and(|entry| {
                        sessions.thread_tab(&entry.id).is_some() || !entry.active
                    })
            }
            Control::SessionArchive(index) => {
                sessions.open
                    && !sessions.loading()
                    && sessions.entries.get(index).is_some_and(|entry| {
                        if let Some(key) = sessions.thread_tab(&entry.id) {
                            self.agent
                                .chat_at(key)
                                .is_some_and(|chat| !chat.busy() && chat.session.queue.is_empty())
                        } else {
                            !entry.active
                        }
                    })
            }
            Control::Send | Control::Input if sessions.blocks_chat() => false,
            Control::Send
                if self.agent.chat.worktree_prompt.is_some() || self.agent.chat.stop_pending =>
            {
                false
            }
            Control::Send if self.agent.chat.pending_images > 0 => false,
            Control::New => !sessions.blocks_chat(),
            Control::Model | Control::Permission => can_edit,
            Control::Quick => !sessions.blocks_chat(),
            Control::Context => !self.agent.chat.session.waiting(),
            Control::FilePreview(key, index) => self.agent_file_change(key, index).is_some(),
            Control::FileDiff(key, index) => self
                .agent_file_change(key, index)
                .is_some_and(|(_, patch)| patch.is_some()),
            Control::Link(..) => {
                !sessions.open && self.agent.chat.transcript_links.contains_key(&control)
            }
            Control::RestoreDraft(_) => {
                !self.agent.chat.session.busy()
                    && self.agent.chat.draft.text().is_empty()
                    && self.agent.chat.images.is_empty()
                    && self.agent.chat.context.is_none()
            }
            Control::Allow(key) | Control::Deny(key) => {
                self.agent
                    .chat
                    .session
                    .approval()
                    .is_some_and(|approval| approval.key == key)
                    && self.agent.chat.session.progress() != Some(Progress::Stopping)
            }
            Control::AnswerChoice(key, q, index) => self
                .agent
                .chat
                .session
                .user_input()
                .filter(|form| form.key == key && form.page == q)
                .and_then(|form| form.questions.get(q))
                .is_some_and(|question| index < question.options.len()),
            Control::AnswerText(key, q) => self
                .agent
                .chat
                .session
                .user_input()
                .filter(|form| form.key == key && form.page == q)
                .and_then(|form| form.questions.get(q))
                .is_some_and(|question| question.field.is_some()),
            Control::AnswerPage(key, page) | Control::ContinueAnswers(key, page) => self
                .agent
                .chat
                .session
                .user_input()
                .is_some_and(|form| form.key == key && form.can_visit(page)),
            Control::SubmitAnswers(key) => {
                self.agent.chat.session.user_input().is_some_and(|form| {
                    form.key == key && form.page + 1 == form.questions.len() && form.complete()
                })
            }
            _ => true,
        }
    }

    pub(in crate::app) fn agent_control_at(&self, x: f32, y: f32) -> Option<Control> {
        let parts = self.agent_parts()?;
        if let Some(control) = self.agent_outline_at(x, y) {
            return Some(control);
        }
        if let Some(sessions) = self.agent_session_parts()
            && let Some(control) = self.agent_session_at(&sessions, x, y)
        {
            return Some(control);
        }
        if parts.history.contains(x, y) {
            let top = self.agent.chat.max_scroll - self.agent.chat.from_end;
            let doc_y = y - parts.history.y + top;
            self.agent
                .chat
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
                        .chat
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
                    self.agent
                        .chat
                        .bubbles
                        .iter()
                        .rev()
                        .find_map(|&(key, row)| {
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
                    && (!matches!(control, Control::RemoveImage(_))
                        || (parts.images.contains(x, y)
                            && (x - rect.x - rect.w / 2.0).hypot(y - rect.y - rect.h / 2.0)
                                <= rect.w / 2.0))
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
            let doc_y = y - parts.history.y + self.agent.chat.max_scroll - self.agent.chat.from_end;
            let count = self.click_count(x, y);
            let extend = self.pointer.modifiers.shift_key();
            let selected = self
                .agent
                .chat
                .transcript_text
                .press(x, doc_y, count, extend);
            if selected || matches!(control, Some(Control::Link(..))) {
                self.focus_agent(Control::Transcript);
                let click = control
                    .filter(|c| count == 1 && !extend && c.has_selectable_label())
                    .map(|c| ((x, y), c));
                self.pointer.drag = Drag::AgentText { click };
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
            self.agent_outline_at(x, y).is_none()
                && p.history.contains(x, y)
                && self.agent.chat.transcript_text.contains(
                    x,
                    y - p.history.y + self.agent.chat.max_scroll - self.agent.chat.from_end,
                )
        })
    }

    pub(in crate::app) fn drag_agent_text(&mut self, x: f32, y: f32) {
        let Some(parts) = self.agent_parts() else {
            return;
        };
        if let Drag::AgentText {
            click: Some(((left, top), _)),
        } = self.pointer.drag
        {
            if (x - left).abs().max((y - top).abs()) < 3.0 {
                return;
            }
            self.pointer.drag = Drag::AgentText { click: None };
        }
        let edge = y.clamp(parts.history.y, parts.history.bottom());
        let outside = y - edge;
        let limit = self.agent.chat.max_scroll;
        if outside != 0.0 {
            let line = crate::view::AREA_LINE;
            let scroll = self.drag_scroll_lines(outside.abs() / line) * line;
            self.agent.chat.from_end =
                (self.agent.chat.from_end - scroll.copysign(outside)).clamp(0.0, limit);
        } else {
            self.pointer.drag_scrolled_at = None;
        }
        self.agent
            .chat
            .transcript_text
            .drag(x, edge - parts.history.y + limit - self.agent.chat.from_end);
        self.request_redraw();
    }

    pub(in crate::app) fn release_agent_text(&mut self) {
        if let Drag::AgentText {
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
            Control::Outline | Control::OutlineEntry(_) | Control::OutlinePin => {
                self.press_agent_outline(control);
            }
            Control::Divider => self.drag_agent_width(None),
            Control::Maximize => self.toggle_agent_maximized(),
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
            Control::New => self.open_agent_menu(Control::New),
            Control::Plan => self.agent.chat.session.toggle_plan(),
            Control::Context if !self.agent.chat.session.waiting() => {
                self.agent.chat.context = None;
                self.focus_agent(Control::Input);
            }
            Control::HistoryImage(index) => {
                if let Some(image) = self.agent.chat.history_images.get(index) {
                    let path = image.path.clone();
                    self.open_path(&path);
                }
            }
            Control::ActivityImage(key) => {
                if let Some(path) = self.agent_activity_image(key) {
                    if path.is_file() {
                        self.open_path(&path);
                    } else {
                        self.flash(t!("preview-markdown-link-file-not-found"));
                    }
                }
            }
            Control::Image(index) => {
                if let Some(image) = self.agent.chat.images.get(index) {
                    let path = image.path.clone();
                    self.open_path(&path);
                }
            }
            Control::RemoveImage(index) => {
                self.agent.chat.images.remove(index);
                self.focus_agent(Control::Input);
            }
            Control::Queued(key) => self.steer_agent_queue(key),
            Control::RemoveQueued(key) => {
                self.agent.chat.session.remove_queued(key);
                self.focus_agent(Control::Input);
            }
            Control::Send if self.agent.chat.session.busy() => self.stop_agent_chat(),
            Control::Send | Control::Enqueue | Control::Input => self.send_agent_prompt(),
            Control::AnswerChoice(_, q, index) => {
                if let Some(form) = self.agent.chat.session.user_input_mut() {
                    form.questions[q].select(index);
                }
            }
            Control::AnswerPage(key, page) | Control::ContinueAnswers(key, page) => {
                if let Some(form) = self.agent.chat.session.user_input_mut() {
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
                    self.agent.chat.reveal_user_input = true;
                    self.focus_agent(focus);
                }
            }
            Control::SubmitAnswers(key) => {
                if let Some((message, transcript)) = self.agent.chat.session.answer_user_input(key)
                {
                    if self.send_to_codex(message) {
                        self.agent.chat.session.record_answers(transcript);
                        self.agent.chat.from_end = 0.0;
                    }
                    self.sync_user_input(Some(key));
                }
            }
            Control::AnswerText(..) => {}
            Control::Quick | Control::Model | Control::Permission => self.open_agent_menu(control),
            Control::Usage if self.agent.usage_open => self.dismiss_agent_usage(),
            Control::Usage => self.agent.usage_open = true,
            Control::Deny(key) | Control::Allow(key) => {
                if let Some(message) = self
                    .agent
                    .chat
                    .session
                    .resolve(key, control == Control::Allow(key))
                {
                    self.send_to_codex(message);
                    if self.agent.chat.session.approval().is_some() {
                        self.agent.chat.reveal_approval = true;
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
                    .chat
                    .transcript_controls
                    .iter()
                    .find(|(c, _)| *c == control)
                {
                    let scroll = self.agent.chat.max_scroll - self.agent.chat.from_end;
                    self.agent.chat.transcript_anchor = Some((control, rect.y - scroll));
                    if !self.agent.chat.expanded.remove(&control) {
                        self.agent.chat.expanded.insert(control);
                    } else if let Control::Changes(key) = control {
                        self.agent.chat.expanded.retain(
                            |c| !matches!(c, Control::FilePreview(owner, _) if *owner == key),
                        );
                    }
                }
            }
            Control::SubagentOpen(key, index) => self.open_agent_subagent(key, index),
            Control::SubagentAction(key, index, action) => {
                self.prepare_subagent_action(key, index, action)
            }
            Control::SubagentParent => self.open_subagent_parent(),
            Control::SubagentRefresh => self.refresh_subagent_view(),
            Control::CopyCommand(key) => {
                if let Some(activity) = self.agent.chat.session.history.iter().find_map(|m| {
                    m.activity
                        .as_ref()
                        .filter(|a| a.key == key && a.has_full_command)
                }) {
                    self.set_clipboard(activity.details.clone(), false);
                }
            }
            Control::FileDiff(key, index) => self.open_agent_file_diff(key, index),
            Control::Link(..) => self.open_agent_link(control),
            Control::CopyBubble(key) | Control::RestoreDraft(key) => {
                if let Some(message) = self
                    .agent
                    .chat
                    .session
                    .history
                    .iter()
                    .find(|m| m.key == key)
                {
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
            Control::Context | Control::Transcript | Control::Bubble(_) | Control::Voice => {}
        }
        self.request_redraw();
    }

    fn agent_file_change(&self, key: u64, index: usize) -> Option<(&str, Option<&FilePatch>)> {
        let message = self
            .agent
            .chat
            .session
            .history
            .iter()
            .find(|m| m.key == key)?;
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
            .agent_chat_root()
            .and_then(|root| path.strip_prefix(root).ok());
        let path = relative.unwrap_or(path).to_string_lossy();
        let title = t!("agent-file-diff-title", path = path.as_ref());
        let index = self.editor.show_diff(&title, view);
        self.focus = Focus::Editor;
        self.relayout();
        if let Some(top) = self.diff_hunk_scroll(index, 0) {
            scroll::set_scroll_line(&mut self.editor.documents[index], top);
        }
        self.clamp_scroll();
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
        if self.agent_outline_at(x, y).is_some() && self.agent.chat.outline.card.contains(x, y) {
            self.scroll_agent_outline(dy);
            return true;
        }
        if parts.queue.contains(x, y) {
            let max = (self.agent.chat.session.queue.len() as f32 * 44.0 - parts.queue.h).max(0.0);
            self.agent.chat.queue_scroll =
                (self.agent.chat.queue_scroll.min(max) - dy).clamp(0.0, max);
        } else if parts.images.contains(x, y) {
            let max = (images::height(parts.images.w, self.agent.chat.images.len())
                - parts.images.h)
                .max(0.0);
            self.agent.chat.image_scroll = (self.agent.chat.image_scroll - dy).clamp(0.0, max);
        } else if parts.input.contains(x, y) {
            self.agent.chat.draft.wheel_scroll(dy);
        } else if parts.history.contains(x, y) || parts.outline.contains(x, y) {
            self.agent.chat.from_end =
                (self.agent.chat.from_end - dy).clamp(0.0, self.agent.chat.max_scroll);
            if dy < 0.0 && self.agent.chat.max_scroll - self.agent.chat.from_end < parts.history.h {
                self.load_agent_history(true);
            }
        } else {
            return false;
        }
        self.request_redraw();
        true
    }
}
