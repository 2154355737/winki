//! Read-only Codex context window details anchored to the composer.

use std::f32::consts::{FRAC_PI_2, TAU};

use super::*;
use crate::app::agent::ContextUsage;

const UNKNOWN: &str = "—";

pub(super) fn entry_width(frame: &mut Frame<'_>, font: Font, fraction: Option<f32>) -> f32 {
    fraction.map_or(crate::app::agent::AGENT_BUTTON, |fraction| {
        (frame.measure(font, &percent(fraction, false)) + 19.0)
            .ceil()
            .max(crate::app::agent::AGENT_BUTTON + 1.0)
    })
}

pub(super) fn percent(fraction: f32, detail: bool) -> String {
    match (fraction, detail) {
        (x, false) if x > 0.0 && x < 0.01 => "<1%".into(),
        (x, true) if x > 0.0 && x < 0.001 => "<0.1%".into(),
        (x, true) => format!("{:.1}%", x * 100.0),
        (x, false) => format!("{:.0}%", x * 100.0),
    }
}

pub(super) fn draw_entry(
    app: &App,
    frame: &mut Frame<'_>,
    panel: Rect,
    button: Rect,
    hovered: bool,
    focused: bool,
) {
    let p = &app.palette;
    let open = app.agent_usage_popup().is_some();
    let fraction = app
        .agent
        .session
        .context_usage
        .and_then(ContextUsage::fraction);
    draw_button(frame, p, button, panel, hovered, open);
    let font = Font::ui(app.fonts.ui_small);
    let label = fraction
        .filter(|_| button.w > button.h)
        .map(|x| percent(x, false));
    let (cx, cy) = center(button);
    let x = label
        .as_ref()
        .map_or(cx, |text| cx - (frame.measure(font, text) + 3.0) / 2.0);
    frame.stroke(&[Stroke::Circle(x, cy, 5.0)], 1.5, p.text_dim, button);
    if let Some(fraction) = fraction.filter(|x| *x > 0.0) {
        let start = -FRAC_PI_2;
        frame.stroke(
            &[Stroke::Arc(x, cy, 5.0, start, start + TAU * fraction)],
            1.5,
            p.accent,
            button,
        );
    }
    if let Some(label) = label {
        frame.text(
            font,
            (x + 8.0, ui_baseline(app, button, font.size)),
            &label,
            if hovered || focused || open {
                p.text
            } else {
                p.text_muted
            },
            button,
        );
    }
}

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, card: Rect) {
    let p = &app.palette;
    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
    let inner = card.inset(crate::view::popover::PAD_X, 8.0);
    let usage = app.agent.session.context_usage;
    let window = usage.and_then(|usage| usage.window);
    let fraction = usage.and_then(ContextUsage::fraction);
    let header = Rect::new(inner.x, inner.y, inner.w, 20.0);
    let title_font = Font::ui(app.fonts.ui).bold();
    frame.text(
        title_font,
        (header.x, ui_baseline(app, header, title_font.size)),
        t!("agent-usage-title"),
        p.text,
        header,
    );
    let font = Font::ui(app.fonts.ui_small);
    let label = fraction.map_or_else(|| UNKNOWN.into(), |x| percent(x, true));
    let label_w = frame.measure(font, &label);
    frame.text(
        font,
        (
            header.right() - label_w,
            ui_baseline(app, header, font.size),
        ),
        &label,
        p.text_muted,
        header,
    );

    let track = Rect::new(inner.x, header.bottom() + 3.0, inner.w, 5.0);
    frame.rounded(track, 2.5, p.border);
    if let Some(fraction) = fraction.filter(|x| *x > 0.0) {
        let filled = Rect::new(track.x, track.y, track.w * fraction, track.h);
        frame.rounded(filled, (filled.w / 2.0).min(2.5), p.accent);
    }

    let used = usage.and_then(|usage| usage.used);
    let format_count = |count: Option<u64>| count.map_or_else(|| UNKNOWN.into(), |n| n.to_string());
    let stats = [
        (t!("agent-usage-used"), format_count(used)),
        (
            t!("agent-usage-remaining"),
            format_count(
                window
                    .zip(used)
                    .map(|(window, used)| window.saturating_sub(used)),
            ),
        ),
        (t!("agent-usage-limit"), format_count(window)),
        (
            t!("agent-usage-model"),
            app.agent.session.preferences.model_label().to_owned(),
        ),
        (
            t!("agent-usage-total"),
            format_count(usage.map(|usage| usage.total)),
        ),
        (
            t!("agent-usage-last-cache"),
            cache(usage.and_then(|usage| usage.last_cache)),
        ),
        (
            t!("agent-usage-thread-cache"),
            cache(usage.and_then(|usage| usage.thread_cache)),
        ),
    ];
    let gap = crate::view::popover::RULE_GAP;
    let mut y = track.bottom() + 5.0;
    let line = (inner.bottom() - y - gap) / stats.len() as f32;
    for (i, (label, value)) in stats.into_iter().enumerate() {
        if i == 3 {
            frame.rect(
                Rect::new(inner.x, y + (gap - 1.0) / 2.0, inner.w, 1.0),
                p.border,
            );
            y += gap;
        }
        let row = Rect::new(inner.x, y, inner.w, line);
        let label_w = frame.measure(font, label);
        let value = ellipsize(frame, &value, font.size, inner.w - label_w - 8.0);
        let value_w = frame.measure(font, &value);
        let baseline = ui_baseline(app, row, font.size);
        frame.text(font, (row.x, baseline), label, p.text_muted, row);
        frame.text(font, (row.right() - value_w, baseline), &value, p.text, row);
        y += line;
    }
}

fn cache(hits: Option<(u64, u64)>) -> String {
    hits.map_or_else(
        || UNKNOWN.into(),
        |(cached, input)| format!("{:.1}% · {cached}", cached as f64 / input as f64 * 100.0),
    )
}
