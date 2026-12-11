//! A structured answer form in the existing transcript scroll area.

use super::*;
use crate::app::agent::{AnsweredQuestion, UserInput};

const PAD: f32 = 10.0;
const LINE: f32 = 18.0;
const TARGET: f32 = 30.0;
const NAV: f32 = 24.0;

pub(super) struct Card<'a> {
    pub(super) bounds: Rect,
    key: TextKey,
    lines: Vec<Line<'a>>,
    nav: Vec<(Option<Control>, Rect, icons::Direction)>,
    options: Vec<(Control, Rect, bool)>,
    fields: Vec<(Control, Rect)>,
    action: (Control, Rect),
}

type Line<'a> = (Cow<'a, str>, Rect, Font, Color);

impl<'a> Card<'a> {
    pub(super) fn layout(
        app: &App,
        frame: &mut Frame<'_>,
        form: &'a UserInput,
        mut bounds: Rect,
    ) -> Self {
        let p = &*app.palette;
        let left = bounds.x + PAD;
        let width = bounds.w - 2.0 * PAD;
        let action_h = TARGET.min((bounds.h - 2.0).max(1.0));
        let compact = Font::ui(app.fonts.ui_small);
        let normal = Font::ui(app.fonts.ui);
        let mut y = bounds.y + PAD;
        let mut lines = Vec::new();
        let mut nav = Vec::new();
        let mut options = Vec::new();
        let mut fields = Vec::new();
        let right = left + width;
        let index_w = 24.0;
        let page = form.page;
        let total = form.questions.len();
        let question = &form.questions[page];
        let next = (page + 1 < total).then_some(page + 1);
        let header_y = y;
        let step = (total > 1).then(|| format!("{}/{total}", page + 1));
        let title_right = step.as_ref().map_or(right, |step| {
            right - 2.0 * NAV - frame.measure(compact, step) - 14.0
        });
        push_lines(
            frame,
            &mut lines,
            &mut y,
            (left, title_right),
            &question.prompt,
            normal.bold(),
            p.text,
        );
        if let Some(step) = step {
            for (target, x, direction) in [
                (
                    page.checked_sub(1),
                    title_right + 8.0,
                    icons::Direction::Left,
                ),
                (next, right - NAV, icons::Direction::Right),
            ] {
                nav.push((
                    target.map(|i| Control::AnswerPage(form.key, i)),
                    Rect::new(x, header_y - 3.0, NAV, NAV),
                    direction,
                ));
            }
            let x = title_right + 8.0 + NAV + 3.0;
            lines.push((
                Cow::Owned(step),
                Rect::new(x, header_y, right - NAV - x, LINE),
                compact,
                p.text_muted,
            ));
            y = y.max(header_y + NAV - 3.0);
        }
        y += 6.0;
        for (index, option) in question.options.iter().enumerate() {
            let start = y;
            y += 6.0;
            let x = left + index_w;
            let label_w = frame.measure(normal, &option.label);
            let description_x = x + label_w + 8.0;
            let inline = option.description.is_empty()
                || (!option.label.contains('\n')
                    && !option.description.contains('\n')
                    && description_x + frame.measure(compact, &option.description) <= right - PAD);
            lines.push((
                Cow::Owned((index + 1).to_string()),
                Rect::new(left + 6.0, y, index_w - 6.0, LINE),
                compact,
                p.text_muted,
            ));
            let label_y = y;
            push_lines(
                frame,
                &mut lines,
                &mut y,
                (x, right - PAD),
                &option.label,
                normal,
                p.text,
            );
            if !option.description.is_empty() {
                if inline {
                    lines.push((
                        Cow::Borrowed(&option.description),
                        Rect::new(description_x, label_y, right - PAD - description_x, LINE),
                        compact,
                        p.text_muted,
                    ));
                } else {
                    push_lines(
                        frame,
                        &mut lines,
                        &mut y,
                        (x, right - PAD),
                        &option.description,
                        compact,
                        p.text_muted,
                    );
                }
            }
            let height = (y + 6.0 - start).max(TARGET);
            options.push((
                Control::AnswerChoice(form.key, page, index),
                Rect::new(left, start, width, height),
                question.selected == Some(index),
            ));
            y = start + height + 2.0;
        }
        if question.field.is_some() {
            let field_x = if question.options.is_empty() {
                left
            } else {
                left + index_w
            };
            if !question.options.is_empty() {
                lines.push((
                    Cow::Owned((question.options.len() + 1).to_string()),
                    Rect::new(left + 6.0, y + (action_h - LINE) / 2.0, index_w - 6.0, LINE),
                    compact,
                    p.text_muted,
                ));
            }
            fields.push((
                Control::AnswerText(form.key, page),
                Rect::new(field_x, y, right - field_x, action_h),
            ));
            y += action_h + 2.0;
        }
        y += 4.0;
        let control = next.map_or(Control::SubmitAnswers(form.key), |next| {
            Control::ContinueAnswers(form.key, next)
        });
        let width_button = fitted_button_w(frame, app.fonts.ui, action_label(control)).min(width);
        let action = (
            control,
            Rect::new(left + width - width_button, y, width_button, action_h),
        );
        bounds.h = action.1.bottom() + PAD - bounds.y;
        Self {
            bounds,
            key: TextKey::Question(form.key, page),
            lines,
            nav,
            options,
            fields,
            action,
        }
    }

    pub(super) fn shift(&mut self, dy: f32) {
        self.bounds.y += dy;
        self.action.1.y += dy;
        for (_, rect, _) in &mut self.nav {
            rect.y += dy;
        }
        for (_, rect, ..) in &mut self.lines {
            rect.y += dy;
        }
        for (_, rect, _) in &mut self.options {
            rect.y += dy;
        }
        for (_, rect) in &mut self.fields {
            rect.y += dy;
        }
    }

    pub(super) fn text_block(&self, frame: &mut Frame<'_>) -> TextBlock {
        selectable::block(
            frame,
            self.key,
            None,
            self.lines
                .iter()
                .map(|(text, row, font, _)| (text.as_ref(), *row, *font)),
        )
    }

    pub(super) fn controls(&self) -> impl Iterator<Item = (Control, Rect)> + '_ {
        self.nav
            .iter()
            .filter_map(|&(control, rect, _)| control.map(|control| (control, rect)))
            .chain(self.options.iter().map(|&(c, r, _)| (c, r)))
            .chain(self.fields.iter().copied())
            .chain(std::iter::once(self.action))
    }

    pub(super) fn draw(&self, app: &App, frame: &mut Frame<'_>, clip: Rect, offset: f32) {
        let p = &*app.palette;
        let place = |mut rect: Rect| {
            rect.y += offset;
            rect
        };
        let bounds = place(self.bounds);
        if bounds.bottom() <= clip.y || bounds.y >= clip.bottom() {
            return;
        }
        card_surface(frame, bounds, clip, p.group_bg, None);
        for &(control, row, selected) in &self.options {
            let row = place(row);
            let focused = app.agent_focus_visible(control);
            let active = focused || selected || app.pointer.hover == Hover::Agent(control);
            frame.rect_clipped(
                row,
                RADIUS_ROW,
                if active {
                    p.selected_inactive
                } else {
                    p.group_bg
                },
                clip,
            );
            if selected {
                frame.rect_clipped(
                    Rect::new(row.x + 3.0, row.y + 5.0, 2.0, row.h - 10.0),
                    1.0,
                    p.accent,
                    clip,
                );
            }
            card_focus(app, frame, control, row, clip);
        }
        selectable::highlight(app, frame, self.key, offset, clip);
        draw_lines(app, frame, &self.lines, clip, offset);
        for &(control, row, dir) in &self.nav {
            let row = place(row);
            if row.y < clip.y || row.bottom() > clip.bottom() {
                continue;
            }
            let enabled = control.is_some_and(|c| app.agent_control_enabled(c));
            let active = control.is_some_and(|c| {
                app.pointer.hover == Hover::Agent(c)
                    || (app.focus == Focus::AgentPanel && app.agent.focus == c)
            });
            icons::chevron(
                frame,
                (row.x + row.w / 2.0, row.y + row.h / 2.0),
                7.0,
                dir,
                if enabled && active {
                    p.text
                } else if enabled {
                    p.text_muted
                } else {
                    p.border
                },
                clip,
            );
            if let Some(control) = control {
                card_focus(app, frame, control, row, clip);
            }
        }
        let (control, button) = self.action;
        let button = place(button);
        if button.y >= clip.y && button.bottom() <= clip.bottom() {
            draw_action_button(
                app,
                frame,
                button,
                action_label(control),
                ButtonRole::Primary,
                app.agent_control_enabled(control),
                app.pointer.hover == Hover::Agent(control),
            );
            card_focus(app, frame, control, button, clip);
        }
    }
}

fn action_label(control: Control) -> &'static str {
    if matches!(control, Control::ContinueAnswers(..)) {
        t!("agent-answer-continue")
    } else {
        t!("agent-answer-submit")
    }
}

/// One quiet, read-only group for the answers to an entire request.
pub(super) struct Record<'a> {
    pub(super) height: f32,
    lines: Vec<Line<'a>>,
    dividers: Vec<f32>,
    text: String,
}

impl<'a> Record<'a> {
    pub(super) fn layout(
        frame: &mut Frame<'_>,
        answers: &'a [AnsweredQuestion],
        bounds: Rect,
        size: f32,
        small: f32,
        palette: &Palette,
    ) -> Self {
        let edge = (bounds.x + PAD, bounds.right() - PAD);
        let mut y = bounds.y + 4.0;
        let mut lines = Vec::new();
        let mut dividers = Vec::new();
        let title = t!("agent-answer-count", count = answers.len() as u32);
        let mut text = title.clone();
        lines.push((
            Cow::Owned(title),
            Rect::new(edge.0, y, edge.1 - edge.0, LINE),
            Font::ui(small),
            palette.text_muted,
        ));
        y += LINE + 4.0;
        for answer in answers {
            dividers.push(y);
            y += 6.0;
            text.push_str("\n\n");
            text.push_str(&answer.prompt);
            text.push('\n');
            text.push_str(&answer.answer);
            push_lines(
                frame,
                &mut lines,
                &mut y,
                edge,
                &answer.prompt,
                Font::ui(size),
                palette.text,
            );
            y += 2.0;
            push_lines(
                frame,
                &mut lines,
                &mut y,
                edge,
                &answer.answer,
                Font::ui(size),
                palette.text_muted,
            );
            y += 6.0;
        }
        Self {
            height: y - bounds.y,
            lines,
            dividers,
            text,
        }
    }

    pub(super) fn text_block(&self, frame: &mut Frame<'_>, key: TextKey) -> TextBlock {
        selectable::block(
            frame,
            key,
            Some(&self.text),
            self.lines
                .iter()
                .map(|(text, row, font, _)| (text.as_ref(), *row, *font)),
        )
    }

    pub(super) fn draw(
        &self,
        app: &App,
        frame: &mut Frame<'_>,
        key: TextKey,
        card: Rect,
        clip: Rect,
        offset: f32,
    ) {
        let p = &*app.palette;
        card_surface(frame, card, clip, p.border, None);
        frame.rect_clipped(card.inset(1.0, 1.0), RADIUS_ROW - 1.0, p.sidebar_bg, clip);
        for &y in &self.dividers {
            frame.rect_clipped(
                Rect::new(card.x + 1.0, y + offset, card.w - 2.0, 1.0),
                0.0,
                p.border,
                clip,
            );
        }
        selectable::highlight(app, frame, key, offset, clip);
        draw_lines(app, frame, &self.lines, clip, offset);
    }
}

fn draw_lines(app: &App, frame: &mut Frame<'_>, lines: &[Line<'_>], clip: Rect, offset: f32) {
    for (text, row, font, ink) in lines {
        let mut row = *row;
        row.y += offset;
        if row.bottom() > clip.y && row.y < clip.bottom() {
            frame.text(
                *font,
                (row.x, ui_baseline(app, row, font.size)),
                text,
                *ink,
                clip.intersect(row),
            );
        }
    }
}

fn push_lines<'a>(
    frame: &mut Frame<'_>,
    rows: &mut Vec<Line<'a>>,
    y: &mut f32,
    (x, right): (f32, f32),
    text: &'a str,
    font: Font,
    color: Color,
) {
    let width = right - x;
    for line in text.lines() {
        for part in crate::layout::wrap_text(line, width, |s| frame.measure(font, s)) {
            rows.push((
                Cow::Borrowed(part),
                Rect::new(x, *y, width, LINE),
                font,
                color,
            ));
            *y += LINE;
        }
    }
}

pub(super) fn draw_fields(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    offset: f32,
    controls: &[(Control, Rect)],
) {
    for &(control, mut row) in controls {
        let Control::AnswerText(_, q) = control else {
            continue;
        };
        row.y += offset;
        if row.y < clip.y || row.bottom() > clip.bottom() {
            continue;
        }
        let question = &mut app
            .agent
            .chat
            .session
            .user_input_mut()
            .expect("visible form")
            .questions[q];
        let placeholder = if question.options.is_empty() {
            t!("agent-answer-placeholder")
        } else {
            t!("agent-answer-other")
        };
        let mut field = question.field.take().expect("visible answer field");
        let focused = app.focus == Focus::Agent && app.agent.focus == control;
        field_box(app, frame, row, app.palette.group_bg, focused, false);
        let caret = draw_bar_field(
            app,
            frame,
            row.inset(8.0, 0.0),
            &mut field,
            placeholder,
            focused,
        );
        app.agent
            .chat
            .session
            .user_input_mut()
            .expect("visible form")
            .questions[q]
            .field = Some(field);
        if focused {
            app.ime.cursor = caret;
        }
    }
}
