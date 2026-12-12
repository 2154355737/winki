//! Conversation navigation uses transcript coordinates, never estimates message heights.

use cpui_render::Rect;
use std::time::Instant;

use super::{Control, Role};
use crate::app::{App, Focus};

pub(crate) const RAIL_WIDTH: f32 = 24.0;
pub(crate) const PINNED_WIDTH: f32 = 188.0;

pub(crate) struct Entry {
    pub key: (u64, usize),
    pub title: String,
    pub depth: u8,
    pub top: f32,
}

#[derive(Default)]
pub(crate) struct Outline {
    pub entries: Vec<Entry>,
    pub hits: Vec<(Control, Rect)>,
    pub card: Rect,
    pub rest: Option<Instant>,
    pub dismissed: bool,
    pub first: usize,
    pub rows: usize,
    pub wheel: f32,
    pub current: Option<usize>,
    pub picked: Option<((u64, usize), f32)>,
    pub pending: Option<(u64, usize)>,
}

impl Outline {
    pub(crate) fn jump_target(&mut self, max_scroll: f32) -> Option<f32> {
        let key = self.pending.take()?;
        let entry = self.entries.iter().find(|e| e.key == key)?;
        let top = entry.top.min(max_scroll).max(0.0);
        self.picked = Some((key, top));
        Some(top)
    }
}

impl Control {
    pub(crate) fn is_outline(self) -> bool {
        matches!(
            self,
            Self::Outline | Self::OutlineEntry(_) | Self::OutlinePin
        )
    }
}

impl App {
    pub(crate) fn agent_outline_enabled(&self) -> bool {
        self.config.agent_outline != Some(false)
            && !self.agent.sessions.open
            && self
                .agent
                .chat
                .session
                .history
                .iter()
                .any(|m| matches!(m.role, Role::User | Role::Codex))
    }

    pub(in crate::app) fn agent_outline_at(&self, x: f32, y: f32) -> Option<Control> {
        if !self.agent_outline_enabled() {
            return None;
        }
        self.agent
            .chat
            .outline
            .hits
            .iter()
            .find_map(|&(control, rect)| rect.contains(x, y).then_some(control))
    }

    pub(in crate::app) fn press_agent_outline(&mut self, control: Control) {
        self.agent.chat.outline.dismissed = false;
        match control {
            Control::OutlinePin => {
                // Keep the reading position when the pinned column reflows the transcript.
                let index = self.agent.chat.outline.current.unwrap_or(0);
                self.agent.chat.outline.pending = self
                    .agent
                    .chat
                    .outline
                    .entries
                    .get(index)
                    .map(|entry| entry.key);
                self.config.agent_outline_pinned =
                    Some(self.config.agent_outline_pinned != Some(true));
                self.save_config();
            }
            Control::OutlineEntry(index) => {
                self.agent.chat.outline.pending = self
                    .agent
                    .chat
                    .outline
                    .entries
                    .get(index)
                    .map(|entry| entry.key);
                self.settle_agent_outline_jump();
            }
            _ => {}
        }
        self.request_redraw();
    }

    pub(crate) fn settle_agent_outline_jump(&mut self) {
        let Some(top) = self
            .agent
            .chat
            .outline
            .jump_target(self.agent.chat.max_scroll)
        else {
            return;
        };
        self.agent.chat.from_end = self.agent.chat.max_scroll - top;
        self.agent.chat.transcript_anchor = None;
    }

    pub(in crate::app) fn scroll_agent_outline(&mut self, dy: f32) {
        self.agent.keyboard_focus = false;
        let outline = &mut self.agent.chat.outline;
        outline.wheel -= dy;
        let step = (outline.wheel / crate::theme::TREE_ROW).trunc() as isize;
        outline.wheel -= step as f32 * crate::theme::TREE_ROW;
        outline.first = outline
            .first
            .saturating_add_signed(step)
            .min(outline.entries.len().saturating_sub(outline.rows));
        self.request_redraw();
    }

    pub(in crate::app) fn agent_outline_key(&mut self, key: &winit::keyboard::Key) -> bool {
        use winit::keyboard::{Key, NamedKey};
        if self.focus != Focus::AgentPanel
            || !self.agent.focus.is_outline()
            || !self.agent_outline_enabled()
        {
            return false;
        }
        let outline = &self.agent.chat.outline;
        let current = match self.agent.focus {
            Control::OutlineEntry(i) => i,
            _ => outline.current.unwrap_or(0),
        };
        let last = outline.entries.len().saturating_sub(1);
        let index = match key {
            Key::Named(NamedKey::ArrowDown) => current.saturating_add(1).min(last),
            Key::Named(NamedKey::ArrowUp) => current.saturating_sub(1),
            Key::Named(NamedKey::Home) => 0,
            Key::Named(NamedKey::End) => last,
            Key::Named(NamedKey::PageDown) => (current + outline.rows.max(1)).min(last),
            Key::Named(NamedKey::PageUp) => current.saturating_sub(outline.rows.max(1)),
            Key::Named(NamedKey::Escape) => {
                self.agent.chat.outline.dismissed = true;
                self.focus_agent(Control::Input);
                self.request_redraw();
                return true;
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => {
                self.agent.keyboard_focus = true;
                self.press_agent_outline(self.agent.focus);
                return true;
            }
            _ => return false,
        };
        self.agent.keyboard_focus = true;
        self.agent.chat.outline.dismissed = false;
        self.focus_agent(Control::OutlineEntry(index));
        self.request_redraw();
        true
    }
}
