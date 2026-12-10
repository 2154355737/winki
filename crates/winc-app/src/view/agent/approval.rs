//! Inline approval card. Archived cards retain the decision and stay read-only.

use super::*;
use crate::app::agent::{Approval, ApprovalState};

const PAD: f32 = 10.0;
const LINE: f32 = 18.0;

pub(super) struct Card<'a> {
    approval: &'a Approval,
    expanded: bool,
    title: String,
    status: String,
    lines: Vec<(&'a str, Color, Font)>,
    bounds: Rect,
    size: f32,
    small: f32,
    ink: (Color, Color),
    pub(super) height: f32,
    pub(super) buttons: Option<[(Control, Rect); 2]>,
}

impl<'a> Card<'a> {
    pub(super) fn layout(
        frame: &mut Frame<'_>,
        approval: &'a Approval,
        expanded: bool,
        rect: Rect,
        size: f32,
        small: f32,
        palette: &Palette,
    ) -> Self {
        let pending = approval.state == ApprovalState::Pending;
        let title = ellipsize(
            frame,
            approval.title(),
            size,
            rect.w - 2.0 * PAD - if pending { 0.0 } else { 13.0 },
        )
        .into_owned();
        let status = if pending {
            String::new()
        } else if expanded {
            approval.status().to_owned()
        } else {
            format!(
                "{} · {}",
                approval.status(),
                approval.target.lines().next().unwrap_or_default()
            )
        };
        let status = ellipsize(frame, &status, small, rect.w - 2.0 * PAD - 13.0).into_owned();
        let mut lines = Vec::new();
        if expanded {
            let mut add = |text: &'a str, font: Font, color| {
                for line in text.split('\n') {
                    lines.extend(
                        crate::layout::wrap_text(line, rect.w - 2.0 * PAD, |s| {
                            frame.measure(font, s)
                        })
                        .into_iter()
                        .map(|text| (text, color, font)),
                    );
                }
            };
            add(&approval.target, Font::mono(size), palette.text);
            if let Some(location) = &approval.location {
                add(location, Font::mono(size), palette.text_muted);
            }
            if let Some(reason) = &approval.reason {
                add(reason, Font::ui(size), palette.text_muted);
            }
        }
        let details_y = PAD + LINE + 3.0 + if pending { 0.0 } else { LINE };
        let bottom = details_y + lines.len() as f32 * LINE;
        let buttons = pending.then(|| {
            let y = rect.y + bottom + 8.0;
            let allow_w = (frame.measure(Font::ui(size), t!("agent-allow")) + 20.0)
                .ceil()
                .max(76.0);
            let deny_w = (frame.measure(Font::ui(size), t!("agent-deny")) + 20.0)
                .ceil()
                .max(52.0);
            let x = rect.right() - PAD - allow_w;
            [
                (
                    Control::Deny(approval.key),
                    Rect::new(x - deny_w - 6.0, y, deny_w, 28.0),
                ),
                (Control::Allow(approval.key), Rect::new(x, y, allow_w, 28.0)),
            ]
        });
        let footer = if pending {
            36.0 + (rect.h - 30.0).clamp(0.0, PAD)
        } else {
            PAD
        };
        Self {
            approval,
            expanded,
            title,
            status,
            lines,
            bounds: rect,
            size,
            small,
            ink: (palette.text, palette.text_muted),
            height: bottom + footer,
            buttons,
        }
    }

    fn rows(&self) -> impl Iterator<Item = (&str, Rect, Font, Color)> {
        let pending = self.approval.state == ApprovalState::Pending;
        let bounds = self.bounds.inset(PAD, 0.0);
        let x = bounds.x + if pending { 0.0 } else { 13.0 };
        let title = Rect::new(x, bounds.y + PAD, bounds.right() - x, LINE);
        let status = Rect::new(x, title.bottom() + 3.0, title.w, LINE);
        let details_y = if pending { status.y } else { status.bottom() };
        std::iter::once((
            self.title.as_str(),
            title,
            Font::ui(self.size).bold(),
            self.ink.0,
        ))
        .chain((!pending).then_some((
            self.status.as_str(),
            status,
            Font::ui(self.small),
            self.ink.1,
        )))
        .chain(
            self.lines
                .iter()
                .enumerate()
                .map(move |(i, &(text, ink, font))| {
                    (
                        text,
                        Rect::new(bounds.x, details_y + i as f32 * LINE, bounds.w, LINE),
                        font,
                        ink,
                    )
                }),
        )
    }

    pub(super) fn text_block(&self, frame: &mut Frame<'_>) -> TextBlock {
        selectable::block(
            frame,
            TextKey::Approval(self.approval.key),
            None,
            self.rows().map(|(text, row, font, _)| (text, row, font)),
        )
    }

    pub(super) fn draw(
        &self,
        app: &App,
        frame: &mut Frame<'_>,
        card: Rect,
        clip: Rect,
        offset: f32,
    ) {
        let p = &*app.palette;
        let pending = self.approval.state == ApprovalState::Pending;
        card_surface(
            frame,
            card,
            clip,
            if pending { p.group_bg } else { p.hover },
            pending.then_some(p.warning),
        );
        if !pending {
            let control = Control::Approval(self.approval.key);
            icons::chevron(
                frame,
                (card.x + PAD + 3.0, card.y + PAD + LINE / 2.0),
                6.5,
                if self.expanded {
                    icons::Direction::Down
                } else {
                    icons::Direction::Right
                },
                p.text_muted,
                clip,
            );
            if app.focus == Focus::AgentPanel && app.agent.focus == control {
                frame.rect_clipped(
                    Rect::new(card.x + PAD, card.y + 1.0, card.w - 2.0 * PAD, 1.0),
                    0.0,
                    p.accent,
                    clip,
                );
            }
        }
        selectable::highlight(
            app,
            frame,
            TextKey::Approval(self.approval.key),
            offset,
            clip,
        );
        for (text, mut row, font, ink) in self.rows() {
            row.y += offset;
            if row.y >= clip.bottom() {
                break;
            }
            if row.bottom() <= clip.y {
                continue;
            }
            frame.text(
                font,
                (row.x, ui_baseline(app, row, font.size)),
                text,
                ink,
                clip.intersect(row),
            );
        }
        for (control, mut button) in self.buttons.into_iter().flatten() {
            button.y += offset;
            if button.y < clip.y || button.bottom() > clip.bottom() {
                continue;
            }
            let (text, role) = if matches!(control, Control::Allow(_)) {
                (t!("agent-allow"), ButtonRole::Primary)
            } else {
                (t!("agent-deny"), ButtonRole::Normal)
            };
            draw_action_button(
                app,
                frame,
                button,
                text,
                role,
                app.agent_control_enabled(control),
                app.pointer.hover == Hover::Agent(control),
            );
            card_focus(app, frame, control, button, clip);
        }
    }
}
