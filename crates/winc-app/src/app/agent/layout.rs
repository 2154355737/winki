//! Agent 面板的几何：停靠位置、输入区、聊天记录与用量浮层。

use cpui_render::{Font, Rect};

use crate::app::{App, Drag, Focus, Hover};
use crate::theme::{ISLAND_GAP, TOP_BAR};

use super::{AGENT_GAP, CHAT_ROW, Chat, Control, Parts, images};

const MIN_AGENT_WIDTH: f32 = 320.0;
const MAX_AGENT_WIDTH: f32 = 720.0;
const MIN_EDITOR_WIDTH: f32 = 230.0;
const TERMINAL_STATUS_HEIGHT: f32 = 20.0;
pub(crate) const AGENT_BUTTON: f32 = 32.0;
pub(crate) const USAGE_ROW: f32 = crate::view::POPUP_ROW;
pub(crate) const USAGE_BAR: f32 = 15.0;
pub(crate) const USAGE_RULE: f32 = crate::view::POPUP_SEPARATOR;
pub(crate) const USAGE_PAD: f32 = crate::app::POPUP_PAD;

const COMPOSER_POPUP_GAP: f32 = 6.0;

impl Parts {
    fn new(card: Rect, local: bool, chat: &Chat) -> Self {
        use Control::*;
        let context = chat.context.is_some();
        let images = chat.images.len();
        let status_h = if local && chat.session.waiting_for_terminal() {
            TERMINAL_STATUS_HEIGHT
        } else {
            0.0
        };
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
        let maximize = Rect::new(
            new.x - header_button - AGENT_GAP,
            header_y,
            header_button,
            header_button,
        );
        let footer = card.bottom() - 14.0;
        let footer_y = footer - 8.0 - button_h;
        let body = inner.inset(8.0, 0.0);
        let send = Rect::new(body.right() - button_h, footer_y, button_h, button_h);
        let voice = Rect::new(send.x - button_h - AGENT_GAP, footer_y, button_h, button_h);
        let show_plan = local && chat.session.can_choose_plan() && !chat.busy();
        let plan_width = if show_plan { button_h + AGENT_GAP } else { 0.0 };
        // Keep a single rhythm when labels collapse; don't stretch the gaps.
        let room = body.w - button_h * 4.0 - AGENT_GAP * 5.0 - plan_width;
        let [model_w, usage_w] = chat.footer_widths;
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
        let plan = if show_plan {
            Rect::new(
                permission.x - AGENT_GAP - button_h,
                footer_y,
                button_h,
                button_h,
            )
        } else {
            Rect::default()
        };
        let line_h = crate::view::AREA_LINE;
        let image_height = images::height(body.w, images)
            .min(184.0)
            .min((card.h - TOP_BAR - CHAT_ROW - 150.0).max(0.0));
        // Grow only while space remains for the transcript (including an attached question).
        let available = (card.h
            - TOP_BAR
            - CHAT_ROW
            - 108.0
            - image_height
            - status_h
            - if context { 29.0 } else { 0.0 })
        .max(line_h);
        let cap = (available / line_h).floor().min(6.0);
        let input_h = line_h * (chat.input_lines as f32).clamp(1.0, cap);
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
        let queue_h = (chat.session.queue.len() as f32 * 44.0)
            .min(132.0)
            .min(((composer.y - history_y) * 0.45 / 44.0).floor() * 44.0);
        let queue = Rect::new(inner.x, composer.y - queue_h - 4.0, inner.w, queue_h);
        let history_bottom = if local {
            composer.y - 8.0 - status_h - queue_h
        } else {
            footer
        };
        let mut parts = Self {
            chat_row: Rect::new(
                inner.x,
                row_y,
                (maximize.x - inner.x - AGENT_GAP).max(0.0),
                CHAT_ROW,
            ),
            history: Rect::new(
                inner.x,
                history_y,
                inner.w,
                (history_bottom - history_y).max(0.0),
            ),
            outline: Rect::default(),
            terminal_status: if status_h > 0.0 {
                Rect::new(
                    inner.x,
                    composer.y - 4.0 - status_h - queue_h,
                    inner.w,
                    status_h,
                )
            } else {
                Rect::default()
            },
            composer,
            input: if local { input } else { Rect::default() },
            images: images_area,
            queue,
            controls: vec![
                (Maximize, maximize),
                (New, if local { new } else { Rect::default() }),
                (if local { Sessions } else { Close }, close),
                (Context, attachment),
                (Input, if local { input } else { Rect::default() }),
                (Quick, if local { quick } else { Rect::default() }),
                (Model, if local { model } else { Rect::default() }),
                (Plan, plan),
                (Permission, if local { permission } else { Rect::default() }),
                (Usage, if local { usage } else { Rect::default() }),
                (
                    if chat.session.busy() { Enqueue } else { Voice },
                    if local { voice } else { Rect::default() },
                ),
                (Send, if local { send } else { Rect::default() }),
            ],
        };
        if local && queue.h > 0.0 {
            let max = (chat.session.queue.len() as f32 * 44.0 - queue.h).max(0.0);
            let scroll = (chat.queue_scroll.min(max) / 44.0).round() * 44.0;
            for (index, entry) in chat.session.queue.iter().enumerate() {
                let row = Rect::new(
                    queue.x,
                    queue.y + index as f32 * 44.0 - scroll,
                    queue.w,
                    44.0,
                );
                if row.y >= queue.y && row.bottom() <= queue.bottom() {
                    parts.controls.push((
                        Queued(entry.key),
                        Rect::new(row.x, row.y, (row.w - 44.0).max(0.0), 44.0),
                    ));
                    parts.controls.push((
                        RemoveQueued(entry.key),
                        Rect::new(row.right() - 44.0, row.y, 44.0, 44.0),
                    ));
                }
            }
        }
        for (index, tile, remove) in images::tiles(images_area, images, chat.image_scroll) {
            // 保留真实圆心；附件栏滚动后裁剪可见区域，但不移动按钮。
            parts.controls.push((RemoveImage(index), remove));
            parts
                .controls
                .push((Image(index), tile.intersect(images_area)));
        }
        parts
    }
}

impl App {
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
                &self.agent.chat,
            );
            if self.agent_outline_enabled() {
                let width =
                    if self.config.agent_outline_pinned == Some(true) && parts.history.w >= 500.0 {
                        super::outline::PINNED_WIDTH
                    } else {
                        super::outline::RAIL_WIDTH
                    };
                parts.outline = Rect::new(
                    parts.history.right() - width,
                    parts.history.y,
                    width,
                    parts.history.h,
                );
                parts.history.w = (parts.history.w - width - 4.0).max(0.0);
            }
            if self.agent.sessions.open {
                parts.history = Rect::default();
                parts.terminal_status = Rect::default();
                parts.composer = Rect::default();
                parts.input = Rect::default();
                parts.images = Rect::default();
                parts.queue = Rect::default();
                for (control, rect) in &mut parts.controls {
                    if !control.in_chat_bar() {
                        *rect = Rect::default();
                    }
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

    /// The command/resource list fills the composer width; other popovers stay compact.
    pub(crate) fn agent_composer_popup(
        &self,
        control: Control,
        content_width: f32,
        content_height: f32,
    ) -> Option<Rect> {
        let parts = self.agent_parts()?;
        if parts.composer.w <= 0.0 {
            return None;
        }
        let bottom = parts.composer.y - COMPOSER_POPUP_GAP;
        let width = if control == Control::Quick {
            parts.composer.w
        } else {
            content_width.min(parts.composer.w)
        };
        let x = if matches!(control, Control::Permission | Control::Usage) {
            parts.composer.right() - width
        } else {
            parts.composer.x
        };
        let height = content_height.min((bottom - parts.history.y).max(0.0));
        Some(Rect::new(x, bottom - height, width, height))
    }

    pub(crate) fn agent_usage_popup(&self) -> Option<Rect> {
        if !self.agent.usage_open {
            return None;
        }
        self.agent_composer_popup(
            Control::Usage,
            300.0,
            self.agent_usage_content_height().min(448.0),
        )
        .filter(|card| card.h > USAGE_PAD * 2.0)
    }

    pub(crate) fn agent_usage_content_height(&self) -> f32 {
        let usage = &self.agent.chat.session.tool_usage;
        let rows = usage.counts.len() + usage.mcp.len();
        let tools = if rows == 0 {
            USAGE_ROW
        } else {
            (1 + rows) as f32 * USAGE_ROW + USAGE_BAR
        };
        // Context heading, three capacity rows, and four model/cache rows.
        tools + 8.0 * USAGE_ROW + 2.0 * USAGE_RULE + 2.0 * USAGE_PAD
    }

    pub(crate) fn agent_usage_scroll(&self, card: Rect) -> f32 {
        self.agent
            .usage_scroll
            .min((self.agent_usage_content_height() - card.h).max(0.0))
    }

    pub(in crate::app) fn scroll_agent_usage(&mut self, card: Rect, delta: f32) {
        self.agent.usage_scroll = (self.agent_usage_scroll(card) + delta)
            .clamp(0.0, (self.agent_usage_content_height() - card.h).max(0.0));
        self.request_redraw();
    }

    pub(in crate::app) fn dismiss_agent_usage(&mut self) {
        if std::mem::take(&mut self.agent.usage_open) {
            self.agent.usage_scroll = 0.0;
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
        let minimum = if self.agent.maximized {
            MIN_AGENT_WIDTH
        } else {
            MIN_AGENT_WIDTH + MIN_EDITOR_WIDTH + ISLAND_GAP
        };
        if self.agent.open && width >= minimum && height >= 210.0 && !self.git.panel.full {
            let w = if self.agent.maximized {
                width
            } else {
                agent_width(width, self.agent.width)
            };
            let l = &mut self.layout;
            let cut = if self.agent.maximized {
                w
            } else {
                w + ISLAND_GAP
            };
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
        if dock.w <= 0.0 || self.agent.maximized {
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
        self.pointer.hover == Hover::Agent(Control::Divider)
            || matches!(self.pointer.drag, Drag::AgentDivider { .. })
            || self.agent_focus_visible(Control::Divider)
    }

    pub(in crate::app) fn drag_agent_width(&mut self, width: Option<f32>) {
        if self.layout.agent.w <= 0.0 || self.agent.maximized {
            return;
        }
        self.agent.width = width.map(|w| agent_width(self.agent.available_width, Some(w)));
        self.relayout();
        self.request_redraw();
    }

    pub(super) fn toggle_agent_maximized(&mut self) {
        if self.layout.agent.w <= 0.0 {
            return;
        }
        self.agent.maximized = !self.agent.maximized;
        self.dismiss_agent_menu();
        self.relayout();
        self.request_redraw();
    }
}

fn agent_width(available: f32, preferred: Option<f32>) -> f32 {
    preferred
        .unwrap_or_else(|| (available * 0.40).min(430.0))
        .round()
        .clamp(
            MIN_AGENT_WIDTH,
            (available - MIN_EDITOR_WIDTH - ISLAND_GAP).clamp(MIN_AGENT_WIDTH, MAX_AGENT_WIDTH),
        )
}
