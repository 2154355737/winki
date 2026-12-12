//! Right-edge conversation outline, using the native popup, typography and pin glyph.

use super::*;
use crate::app::agent::{Parts, outline::RAIL_WIDTH};
use std::time::Instant;

pub(super) fn prompt_title(body: &str) -> String {
    let title = body
        .split_whitespace()
        .take(48)
        .collect::<Vec<_>>()
        .join(" ");
    if title.is_empty() {
        t!("agent-outline-image").into()
    } else {
        title
    }
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, parts: &Parts) {
    let mut outline = std::mem::take(&mut app.agent.chat.outline);
    draw_inner(app, frame, parts, &mut outline);
    app.agent.chat.outline = outline;
}

fn draw_inner(
    app: &mut App,
    frame: &mut Frame<'_>,
    parts: &Parts,
    outline: &mut crate::app::agent::outline::Outline,
) {
    let was_open = outline.card.w > 0.0;
    outline.hits.clear();
    outline.card = Rect::default();
    if parts.outline.w <= 0.0 || parts.outline.h < 48.0 || outline.entries.is_empty() {
        outline.rest = None;
        return;
    }
    let area = parts.outline;
    let p = &*app.palette;
    let scroll = app.agent.chat.max_scroll - app.agent.chat.from_end;
    let picked = outline
        .picked
        .filter(|(_, top)| (top - scroll).abs() < 0.5)
        .and_then(|(key, _)| outline.entries.iter().position(|e| e.key == key));
    if picked.is_none() {
        outline.picked = None;
    }
    let current = picked.or_else(|| {
        let at_end = app.agent.chat.max_scroll > 0.0 && app.agent.chat.from_end < 0.5;
        outline
            .entries
            .iter()
            .rposition(|e| e.top <= scroll + if at_end { area.h - 14.0 } else { 14.0 })
    });
    let moved = outline.current != current;
    outline.current = current;
    let hovered = matches!(app.pointer.hover, Hover::Agent(c) if c.is_outline());
    if !hovered {
        outline.rest = None;
        outline.dismissed = false;
    } else if !outline.dismissed {
        outline.rest.get_or_insert_with(Instant::now);
    }
    let waiting = outline
        .rest
        .map(|since| since + crate::theme::TOC_HOVER_DELAY)
        .filter(|due| *due > Instant::now());
    if let Some(due) = waiting {
        app.agent.indicator_due = Some(app.agent.indicator_due.map_or(due, |old| old.min(due)));
    }
    let pinned = area.w > RAIL_WIDTH;
    let focused = app.focus == Focus::AgentPanel && app.agent.focus.is_outline();
    let open = pinned || (!outline.dismissed && (focused || (hovered && waiting.is_none())));
    let x = area.right() - 15.0;
    let y = area.y + 18.0;
    let step = ((area.h - 36.0) / outline.entries.len() as f32).clamp(0.0, 8.0);
    if !open {
        // Sample very long conversations instead of clipping away the newest entries.
        let count = outline
            .entries
            .len()
            .min(((area.h - 36.0) / 3.5) as usize)
            .max(1);
        for slot in 0..count {
            let index = if count > 1 {
                slot * (outline.entries.len() - 1) / (count - 1)
            } else {
                0
            };
            let selected = current.is_some_and(|c| {
                c >= index
                    && (slot + 1 == count
                        || c < (slot + 1) * (outline.entries.len() - 1) / (count - 1))
            });
            let color = if selected {
                p.accent
            } else {
                p.text_dim.alpha(p.text_dim.a * 0.65)
            };
            let width = if selected {
                14.0
            } else if outline.entries[index].depth == 0 {
                10.0
            } else {
                7.0
            };
            let at = if count == outline.entries.len() {
                slot as f32 * step
            } else {
                slot as f32 * 3.5
            };
            frame.rect_clipped(
                Rect::new(x, y + at, width, if selected { 2.5 } else { 1.5 }),
                0.5,
                color,
                area,
            );
        }
        let height = if count == outline.entries.len() {
            (count - 1) as f32 * step
        } else {
            (count - 1) as f32 * 3.5
        };
        let rail = Rect::new(area.x, area.y + 8.0, area.w, height + 24.0).intersect(area);
        outline.hits.push((Control::Outline, rail));
        if app.agent_focus_visible(Control::Outline) {
            focus_outline(frame, rail, RADIUS_ROW, p.accent, area);
        }
        return;
    }
    let row_h = crate::theme::TREE_ROW;
    let rows = (((area.h - 16.0) / row_h).floor() as usize)
        .max(1)
        .min(outline.entries.len());
    if moved || !was_open {
        outline.first = current.unwrap_or(0).saturating_sub(rows / 2);
    }
    if let Control::OutlineEntry(index) = app.agent.focus
        && app.agent_focus_visible(app.agent.focus)
    {
        outline.first = outline.first.min(index).max(index.saturating_sub(rows - 1));
    }
    outline.first = outline.first.min(outline.entries.len() - rows);
    outline.rows = rows;
    let width = if pinned {
        area.w
    } else {
        260.0_f32.min(area.right() - parts.history.x)
    };
    let card = Rect::new(
        area.right() - width,
        area.y + 8.0,
        width,
        rows as f32 * row_h + 8.0,
    );
    outline.card = card;
    if !pinned {
        draw_card(frame, p, card, crate::theme::RADIUS_POPUP, p.popup_bg);
    }
    for (n, index) in (outline.first..outline.first + rows).enumerate() {
        let row = Rect::new(
            card.x + 4.0,
            card.y + 4.0 + n as f32 * row_h,
            card.w - 8.0,
            row_h,
        );
        let control = Control::OutlineEntry(index);
        let entry = &outline.entries[index];
        if app.pointer.hover == Hover::Agent(control) {
            frame.rect_clipped(row, RADIUS_ROW, p.hover, card);
        }
        let active = current == Some(index);
        let color = if active { p.accent } else { p.text_dim };
        frame.rect_clipped(
            Rect::new(
                row.x + 8.0,
                row.y + row.h / 2.0 - 1.0,
                10.0,
                if active { 2.0 } else { 1.5 },
            ),
            0.5,
            color,
            card,
        );
        let text_x = row.x + 30.0 + f32::from(entry.depth.saturating_sub(1).min(3)) * 10.0;
        let room = (row.right() - text_x - 8.0 - if n == 0 { row_h } else { 0.0 }).max(0.0);
        let title = ellipsize(frame, &entry.title, app.fonts.ui_small, room);
        let font = Font::ui(app.fonts.ui_small);
        frame.text(
            if active { font.bold() } else { font },
            (text_x, ui_baseline(app, row, app.fonts.ui_small)),
            &title,
            p.text,
            card,
        );
        if app.agent_focus_visible(control) {
            focus_outline(frame, row, RADIUS_ROW, p.accent, card);
        }
        outline.hits.push((control, row));
    }
    let pin = Rect::new(card.right() - 4.0 - row_h, card.y + 4.0, row_h, row_h);
    let pin_hovered = app.pointer.hover == Hover::Agent(Control::OutlinePin);
    if pin_hovered {
        frame.rect_clipped(pin, RADIUS_ROW, p.hover, card);
    }
    icons::pin(
        frame,
        center(pin),
        if app.config.agent_outline_pinned == Some(true) {
            p.accent
        } else {
            p.text_dim
        },
        card,
    );
    if app.agent_focus_visible(Control::OutlinePin) {
        focus_outline(frame, pin, RADIUS_ROW, p.accent, card);
    }
    outline.hits.insert(0, (Control::OutlinePin, pin));
    outline.hits.push((Control::Outline, card));
}
