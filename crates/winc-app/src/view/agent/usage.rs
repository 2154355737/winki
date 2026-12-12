//! Read-only Codex tool and context usage anchored to the composer.

use std::f32::consts::{FRAC_PI_2, TAU};

use super::*;
use crate::app::agent::{ContextUsage, ToolKind, USAGE_BAR, USAGE_PAD, USAGE_ROW, USAGE_RULE};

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
        .chat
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
    let body = card.inset(crate::view::popover::PAD_X, USAGE_PAD);
    let scroll = app.agent_usage_scroll(card);
    let content = app.agent_usage_content_height();
    frame.within(body, |frame| {
        let mut rows = Rows {
            frame,
            app,
            body,
            y: body.y - scroll,
        };
        rows.tools();
        rows.rule();
        rows.context();
        rows.rule();
        let session = &app.agent.chat.session;
        let usage = session.context_usage;
        rows.stat(t!("agent-usage-model"), session.preferences.model_label());
        rows.stat(
            t!("agent-usage-total"),
            &count(usage.map(|usage| usage.total)),
        );
        rows.stat(
            t!("agent-usage-last-cache"),
            &cache(usage.and_then(|usage| usage.last_cache)),
        );
        rows.stat(
            t!("agent-usage-thread-cache"),
            &cache(usage.and_then(|usage| usage.thread_cache)),
        );
    });
    let track = Rect::new(body.right(), body.y, crate::view::popover::PAD_X, body.h);
    if let Some(thumb) = scrollbar_thumb(track, scroll, content - 2.0 * USAGE_PAD) {
        frame.rounded(thumb, 3.0, p.scrollbar);
    }
}

struct Rows<'a, 'f> {
    frame: &'a mut Frame<'f>,
    app: &'a App,
    body: Rect,
    y: f32,
}

impl Rows<'_, '_> {
    fn next(&mut self, height: f32) -> Rect {
        let row = Rect::new(self.body.x, self.y, self.body.w, height);
        self.y += height;
        row
    }

    fn rule(&mut self) {
        let row = self.next(USAGE_RULE);
        self.frame.rect(
            Rect::new(row.x, center(row).1, row.w, 1.0),
            self.app.palette.border,
        );
    }

    fn title(&mut self, row: Rect, label: &str) {
        let font = Font::ui(self.app.fonts.ui).bold();
        self.frame.text(
            font,
            (row.x, ui_baseline(self.app, row, font.size)),
            label,
            self.app.palette.text,
            row,
        );
    }

    fn tools(&mut self) {
        let usage = &self.app.agent.chat.session.tool_usage;
        let p = &self.app.palette;
        let total = usage.counts.values().sum::<usize>();
        let header = self.next(USAGE_ROW);
        self.title(
            header,
            if usage.partial {
                t!("agent-usage-tools-recent")
            } else {
                t!("agent-usage-tools")
            },
        );
        let total_text = if total == 0 && usage.partial {
            UNKNOWN.to_owned()
        } else {
            t!("agent-usage-tool-count", count = number(total as u64))
        };
        self.right(
            header,
            &total_text,
            Font::ui(self.app.fonts.ui_small),
            p.text_muted,
        );
        if total == 0 {
            return;
        }

        let bar = self.next(USAGE_BAR);
        let track = Rect::new(bar.x, center(bar).1 - 3.0, bar.w, 6.0);
        self.frame.rounded(track, 3.0, p.border);
        let mut cumulative = 0;
        for (&kind, &n) in &usage.counts {
            let start = track.w * share(cumulative, total);
            cumulative += n;
            let width = track.w * share(cumulative, total) - start;
            self.frame.rounded(
                Rect::new(track.x + start, track.y, width, track.h),
                3.0_f32.min(width / 2.0),
                tool_color(p, kind),
            );
        }

        let font = Font::ui(self.app.fonts.ui_small);
        let count_width = self.frame.measure(font, &number(total as u64)) + 10.0;
        let percent_width = self.frame.measure(font, "100.0%") + 6.0;
        for (&kind, &n) in &usage.counts {
            let row = self.next(USAGE_ROW);
            if row.bottom() > self.body.y && row.y < self.body.bottom() {
                self.frame.rounded(
                    Rect::new(row.x, center(row).1 - 3.0, 6.0, 6.0),
                    1.5,
                    tool_color(p, kind),
                );
                let share = percent(share(n, total), true);
                self.right(row, &share, font, p.text);
                let count_cell = Rect::new(row.x, row.y, row.w - percent_width, row.h);
                self.right(count_cell, &number(n as u64), font, p.text_muted);
                let label = Rect::new(
                    row.x + 12.0,
                    row.y,
                    count_cell.w - count_width - 12.0,
                    row.h,
                );
                self.left(label, tool_label(kind), font, p.text);
            }
            if kind == ToolKind::Mcp {
                for ((server, tool), n) in &usage.mcp {
                    let row = self.next(USAGE_ROW);
                    if row.bottom() <= self.body.y || row.y >= self.body.bottom() {
                        continue;
                    }
                    let count_cell = Rect::new(row.x, row.y, row.w - percent_width, row.h);
                    self.right(count_cell, &number(*n as u64), font, p.text_muted);
                    let label = Rect::new(
                        row.x + 19.0,
                        row.y,
                        count_cell.w - count_width - 19.0,
                        row.h,
                    );
                    self.left(label, &format!("{server}/{tool}"), font, p.text_muted);
                }
            }
        }
    }

    fn context(&mut self) {
        let header = self.next(USAGE_ROW);
        self.title(header, t!("agent-usage-title"));

        let p = &self.app.palette;
        let usage = self.app.agent.chat.session.context_usage;
        let fraction = usage.and_then(ContextUsage::fraction);
        let used = usage.and_then(|usage| usage.used);
        let window = usage.and_then(|usage| usage.window);
        let ring_width = 60.0;
        let ring = Rect::new(self.body.x, self.y, ring_width, 3.0 * USAGE_ROW);
        let (x, y) = center(ring);
        // Leave an opening at the bottom of the gauge, like the reference.
        let start = TAU * 3.0 / 8.0;
        let arc = TAU * 3.0 / 4.0;
        self.frame.stroke(
            &[Stroke::Arc(x, y, 24.0, start, start + arc)],
            4.0,
            p.border,
            ring,
        );
        if let Some(fraction) = fraction.filter(|&x| x > 0.0) {
            self.frame.stroke(
                &[Stroke::Arc(x, y, 24.0, start, start + arc * fraction)],
                4.0,
                p.accent,
                ring,
            );
        }
        let font = Font::ui(self.app.fonts.ui_small).bold();
        let label = fraction.map_or_else(|| UNKNOWN.to_owned(), |x| percent(x, true));
        let label_w = self.frame.measure(font, &label);
        self.frame.text(
            font,
            (x - label_w / 2.0, ui_baseline(self.app, ring, font.size)),
            &label,
            p.text,
            ring,
        );
        for (label, value) in [
            (t!("agent-usage-used"), used),
            (
                t!("agent-usage-remaining"),
                window.zip(used).map(|(w, u)| w.saturating_sub(u)),
            ),
            (t!("agent-usage-limit"), window),
        ] {
            let row = self.next(USAGE_ROW);
            self.pair(
                Rect::new(
                    row.x + ring_width + 6.0,
                    row.y,
                    row.w - ring_width - 6.0,
                    row.h,
                ),
                label,
                &count(value),
            );
        }
    }

    fn stat(&mut self, label: &str, value: &str) {
        let row = self.next(USAGE_ROW);
        self.pair(row, label, value);
    }

    fn pair(&mut self, row: Rect, label: &str, value: &str) {
        let p = &self.app.palette;
        let font = Font::ui(self.app.fonts.ui_small);
        let label_w = self.frame.measure(font, label);
        let value_w = self.frame.measure(font, value);
        let value_width = value_w.min(row.w * 0.58);
        let label_width = label_w.min(row.w - value_width - 6.0);
        self.left(
            Rect::new(row.x, row.y, label_width, row.h),
            label,
            font,
            p.text_muted,
        );
        let value = ellipsize(self.frame, value, font.size, row.w - label_width - 6.0);
        self.right(row, &value, font, p.text);
    }

    fn left(&mut self, row: Rect, label: &str, font: Font, color: Color) {
        let label = ellipsize(self.frame, label, font.size, row.w);
        self.frame.text(
            font,
            (row.x, ui_baseline(self.app, row, font.size)),
            &label,
            color,
            row,
        );
    }

    fn right(&mut self, row: Rect, label: &str, font: Font, color: Color) {
        let width = self.frame.measure(font, label);
        self.frame.text(
            font,
            (row.right() - width, ui_baseline(self.app, row, font.size)),
            label,
            color,
            row,
        );
    }
}

fn tool_color(p: &Palette, kind: ToolKind) -> Color {
    p.badges[kind as usize].0
}

fn tool_label(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Mcp => "MCP",
        ToolKind::Terminal => t!("agent-usage-tool-terminal"),
        ToolKind::FileChange => t!("agent-usage-tool-files"),
        ToolKind::Web => t!("agent-usage-tool-web"),
        ToolKind::Dynamic => t!("agent-usage-tool-dynamic"),
        ToolKind::Subagent => t!("agent-usage-tool-subagent"),
        ToolKind::Image => t!("agent-usage-tool-image"),
        ToolKind::Wait => t!("agent-usage-tool-wait"),
    }
}

fn share(count: usize, total: usize) -> f32 {
    (count as f64 / total as f64) as f32
}

fn count(count: Option<u64>) -> String {
    count.map_or_else(|| UNKNOWN.to_owned(), number)
}

/// Group exact counts for the transcript and usage popover without rounding.
pub(super) fn number(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + (digits.len() - 1) / 3);
    for (index, digit) in digits.bytes().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(char::from(digit));
    }
    grouped
}

fn cache(hits: Option<(u64, u64)>) -> String {
    hits.map_or_else(
        || UNKNOWN.into(),
        |(cached, input)| {
            format!(
                "{:.1}% · {}",
                cached as f64 / input as f64 * 100.0,
                number(cached)
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_keep_exact_digits_at_every_group_boundary() {
        for (value, expected) in [
            (0, "0"),
            (1, "1"),
            (999, "999"),
            (1_000, "1,000"),
            (1_001, "1,001"),
            (10_000, "10,000"),
            (258_400, "258,400"),
            (999_999, "999,999"),
            (1_000_000, "1,000,000"),
            (1_297_171, "1,297,171"),
            (4_914_063, "4,914,063"),
            (u64::MAX, "18,446,744,073,709,551,615"),
        ] {
            assert_eq!(number(value), expected);
            assert_eq!(
                number(value).replace(',', "").parse::<u64>().unwrap(),
                value
            );
        }
    }

    #[test]
    fn unknown_counts_stay_distinct_from_zero() {
        assert_eq!(count(None), "—");
        assert_eq!(count(Some(0)), "0");
        assert_eq!(cache(None), "—");
        assert_eq!(cache(Some((0, 1_000))), "0.0% · 0");
        assert_eq!(cache(Some((1_000, 1_000))), "100.0% · 1,000");
    }

    #[test]
    fn cache_counts_are_grouped_without_changing_percent_precision() {
        assert_eq!(cache(Some((146_944, 148_128))), "99.2% · 146,944");
        assert_eq!(cache(Some((4_713_216, 4_884_161))), "96.5% · 4,713,216");
        assert_eq!(percent(0.0001, true), "<0.1%");
        assert_eq!(percent(0.0001, false), "<1%");
    }
}
