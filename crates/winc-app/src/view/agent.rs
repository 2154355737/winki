//! 右侧 Codex 面板。输入框、按钮、卡片样式和配色与编辑器其他区域共用。

use super::*;
use crate::app::Focus;
use crate::app::agent::{
    CHAT_TAB_LABEL_END, CHAT_TAB_LABEL_START, ChatActivity, Control, LineCounts, Progress, Role,
    StepState, TextBlock, TextKey, effort_label,
};

mod activities;
mod approval;
mod attachments;
mod indicator;
mod markdown;
mod outline;
mod rows;
mod selectable;
mod sessions;
mod usage;
mod user_input;
mod welcome;

pub(crate) use markdown::AgentMarkdown;
pub(crate) use rows::AgentRows;

const CHANGE_INSET: f32 = 16.0;
const CHANGE_BOTTOM: f32 = 7.0;

pub(super) fn tip(app: &App, frame: &mut Frame<'_>, control: Control) -> Option<(Rect, String)> {
    let mut parts = || app.agent_parts_with(|font, text| frame.measure(font, text));
    let label = match control {
        Control::OutlinePin => {
            let (_, rect) = app
                .agent
                .chat
                .outline
                .hits
                .iter()
                .find(|(c, _)| *c == control)?;
            let label = if app.config.agent_outline_pinned == Some(true) {
                t!("preview-markdown-toc-unpin")
            } else {
                t!("preview-markdown-toc-pin")
            };
            return Some((*rect, label.into()));
        }
        Control::Maximize if app.agent.maximized => t!("agent-restore-panel"),
        Control::Maximize => t!("agent-maximize-panel"),
        Control::New => t!("agent-new"),
        Control::Close => t!("agent-close"),
        Control::Sessions if app.agent.sessions.open => t!("agent-session-back"),
        Control::Sessions => t!("agent-chat-history"),
        Control::ChatMore => t!("agent-chat-more-tabs"),
        Control::ChatTab(key) => {
            let rect = parts()?
                .controls
                .into_iter()
                .find(|(c, _)| *c == control)?
                .1;
            let mut title = app.agent_chat_title(key).into_owned();
            match app.agent_chat_activity(key) {
                ChatActivity::Idle => {}
                ChatActivity::Running => title.push_str(&format!("\n{}", t!("agent-chat-running"))),
                ChatActivity::Waiting => {
                    title.push_str(&format!("\n{}", t!("agent-chat-needs-input")))
                }
            }
            if let Some(path) = app.agent_worktree_path(key) {
                title.push('\n');
                title.push_str(&path.to_string_lossy());
            }
            return Some((rect, title));
        }
        Control::ChatClose(_) => t!("agent-chat-close-tab"),
        Control::SessionArchive(index) => return sessions::action_tip(app, index),
        Control::Quick => t!("agent-quick"),
        Control::Plan if app.agent.chat.session.plan_mode => t!("agent-plan-disable"),
        Control::Plan => t!("agent-plan-enable"),
        Control::HistoryImage(index) => {
            let image = app.agent.chat.history_images.get(index)?;
            let history = parts()?.history;
            let mut rect = app
                .agent
                .chat
                .transcript_controls
                .iter()
                .find(|(c, _)| *c == control)?
                .1;
            rect.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
            return Some((
                rect.intersect(history),
                image.path.file_name()?.to_string_lossy().into_owned(),
            ));
        }
        Control::ActivityImage(key) => {
            let path = app.agent_activity_image(key)?;
            let history = parts()?.history;
            let mut rect = app
                .agent
                .chat
                .transcript_controls
                .iter()
                .find(|(c, _)| *c == control)?
                .1;
            rect.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
            return Some((rect.intersect(history), path.to_string_lossy().into_owned()));
        }
        Control::Image(index) | Control::RemoveImage(index) => {
            let image = app.agent.chat.images.get(index)?;
            let parts = parts()?;
            let rect = parts.controls.iter().find(|(c, _)| *c == control)?.1;
            let name = image.path.file_name().unwrap_or_default().to_string_lossy();
            let label = if matches!(control, Control::RemoveImage(_)) {
                t!("agent-remove-image", file = name.as_ref())
            } else if let Some(Err(error)) = &image.preview {
                format!("{name}: {error}")
            } else {
                name.into_owned()
            };
            return Some((rect, label));
        }
        Control::Queued(_) => t!("agent-queue-steer"),
        Control::RemoveQueued(_) => t!("agent-queue-remove"),
        Control::Enqueue => t!("agent-queue-add"),
        Control::Send if app.agent.chat.session.progress() == Some(Progress::Stopping) => {
            t!("agent-stopping")
        }
        Control::Send if app.agent.chat.session.busy() => t!("agent-stop"),
        Control::Send => t!("agent-send"),
        Control::Voice => t!("agent-voice-unavailable"),
        Control::Usage => {
            if app.agent_usage_popup().is_some() {
                return None;
            }
            let (_, rect) = parts()?
                .controls
                .into_iter()
                .find(|(c, r)| *c == control && r.w > 0.0)?;
            return Some((
                rect,
                app.agent
                    .chat
                    .session
                    .context_usage
                    .and_then(|usage| usage.fraction())
                    .map_or_else(
                        || t!("agent-usage-title").to_owned(),
                        |fraction| {
                            t!(
                                "agent-usage-tooltip",
                                percent = usage::percent(fraction, false)
                            )
                        },
                    ),
            ));
        }
        Control::Model => {
            return parts()?
                .controls
                .into_iter()
                .find(|(c, _)| *c == control)
                .map(|(_, rect)| {
                    let preferences = &app.agent.chat.session.preferences;
                    let model = preferences.model_label();
                    let label = preferences.active_effort().map_or_else(
                        || model.to_owned(),
                        |effort| format!("{model} · {}", effort_label(effort)),
                    );
                    (rect, t!("agent-model-tooltip", model = label))
                });
        }
        Control::Permission => {
            return parts()?
                .controls
                .into_iter()
                .find(|(c, _)| *c == control)
                .map(|(_, rect)| {
                    (
                        rect,
                        t!(
                            "agent-permission-tooltip",
                            mode = app.agent.chat.session.preferences.permission.label()
                        ),
                    )
                });
        }
        Control::CopyBubble(_) | Control::RestoreDraft(_) => {
            let history = parts()?.history;
            let (_, mut rect) = *app
                .agent
                .chat
                .bubble_actions
                .iter()
                .find(|(c, _)| *c == control)?;
            rect.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
            let label = match control {
                Control::CopyBubble(_) => t!("agent-copy-message"),
                _ => t!("agent-restore-draft"),
            };
            return (rect.y >= history.y
                && rect.bottom() <= history.bottom()
                && app.agent_control_enabled(control))
            .then(|| (rect, label.to_owned()));
        }
        Control::FileDiff(..) => {
            let history = parts()?.history;
            let (_, mut rect) = *app
                .agent
                .chat
                .transcript_controls
                .iter()
                .find(|(c, _)| *c == control)?;
            rect.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
            let visible = rect.intersect(history);
            return (visible.h > 0.0).then(|| (visible, t!("agent-open-file-diff").to_owned()));
        }
        Control::Link(..) => {
            if !app.agent_control_enabled(control) {
                return None;
            }
            let history = parts()?.history;
            let (x, y) = app.mouse_position();
            let offset = history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
            let (_, mut rect) = *app
                .agent
                .chat
                .transcript_controls
                .iter()
                .find(|(c, rect)| {
                    *c == control && rect.contains(x, y - offset) && history.contains(x, y)
                })?;
            rect.y += offset;
            let url = app.agent.chat.transcript_links.get(&control)?;
            return Some((rect.intersect(history), url.to_string()));
        }
        Control::AnswerPage(key, page) => {
            let form = app
                .agent
                .chat
                .session
                .user_input()
                .filter(|form| form.key == key)?;
            let history = parts()?.history;
            let (_, mut rect) = *app
                .agent
                .chat
                .transcript_controls
                .iter()
                .find(|(c, _)| *c == control)?;
            rect.y += history.y - app.agent.chat.max_scroll + app.agent.chat.from_end;
            return (rect.y >= history.y
                && rect.bottom() <= history.bottom()
                && form.can_visit(page))
            .then(|| {
                (
                    rect,
                    if page < form.page {
                        t!("agent-answer-previous")
                    } else {
                        t!("agent-answer-next")
                    }
                    .to_owned(),
                )
            });
        }
        _ => return None,
    };
    let (_, rect) = parts()?
        .controls
        .into_iter()
        .find(|(c, r)| *c == control && r.w > 0.0)?;
    Some((rect, label.to_owned()))
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.agent.indicator_due = None;
    let Some(mut parts) = app.agent_parts() else {
        app.agent.welcome_motion = None;
        return;
    };
    app.advance_agent_images();
    let card = app.layout.agent;
    let p = std::sync::Arc::clone(&app.palette);
    let manager = app.agent_session_parts();
    let local = parts.input.w > 0.0;
    let focused = app.focus == Focus::Agent && app.agent.focus == Control::Input;
    let chooser_font = Font::ui(app.fonts.ui_small);
    let preferences = &app.agent.chat.session.preferences;
    let model = frame.measure(chooser_font, preferences.model_label()) + 12.0;
    let effort = preferences
        .active_effort()
        .map_or(0.0, |e| frame.measure(chooser_font, effort_label(e)) + 6.0);
    let usage = app
        .agent
        .chat
        .session
        .context_usage
        .and_then(|usage| usage.fraction());
    app.agent.chat.footer_widths = [
        (model + effort).ceil().clamp(36.0, 226.0),
        usage::entry_width(frame, chooser_font, usage),
    ];
    let wrapped = local.then(|| {
        let tokens = app.agent_draft_tokens();
        let mut draft = std::mem::take(&mut app.agent.chat.draft);
        let wrapped =
            wrap_area_field(app, frame, parts.input.w, &mut draft, focused).with_tokens(tokens);
        app.agent.chat.draft = draft;
        wrapped
    });
    app.agent.chat.input_lines = wrapped.as_ref().map_or(1, AreaWrap::lines);
    parts = app
        .agent_parts_with(|font, text| frame.measure(font, text))
        .expect("visible Codex panel");
    let progress = app.agent.chat.session.progress();
    frame.surface(card, p.sidebar_bg);
    let inner = card.inset(14.0, 0.0);
    let controls = app.layout.controls;
    let header_end = if controls.w > 0.0 {
        inner.right().min(controls.x - TAB_GAP)
    } else {
        inner.right()
    };
    let header = Rect::new(card.x, card.y, header_end - card.x, TOP_BAR);
    let logo = (header.x + header.h / 2.0, center(header).1);
    let logo_size = 13.0 * 1.05;
    if let Some(progress) = progress {
        indicator::draw(app, frame, progress, logo, header);
        if app.animations_on() {
            app.agent.indicator_due =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(50));
        }
    } else {
        icons::gpt(frame, logo, logo_size, p.text, header);
    }
    ui_text(
        frame,
        app,
        logo.0 + logo_size / 2.0 + 6.0,
        header,
        "Codex",
        p.text,
        header,
    );
    let status_x = logo.0 + logo_size / 2.0 + 18.0 + frame.measure(Font::ui(app.fonts.ui), "Codex");
    let status_row = Rect::new(
        status_x,
        header.y,
        (header.right() - status_x - 8.0).max(0.0),
        header.h,
    );
    let status_label = ellipsize(
        frame,
        progress.map_or(t!("agent-ready"), Progress::label),
        chooser_font.size,
        status_row.w,
    );
    if progress.is_some() && app.animations_on() {
        indicator::label(
            app,
            frame,
            chooser_font,
            status_row,
            &status_label,
            p.text_muted,
            status_row,
        );
    } else {
        frame.text(
            chooser_font,
            (status_x, ui_baseline(app, status_row, chooser_font.size)),
            &status_label,
            p.text_muted,
            status_row,
        );
    }
    if manager.is_some() {
        let row = parts.chat_row;
        let title = ellipsize(frame, t!("agent-chat-history"), app.fonts.ui, row.w);
        ui_text(frame, app, row.x, row, &title, p.text, row);
    }
    frame.rect(
        Rect::new(inner.x, parts.chat_row.bottom(), inner.w, 1.0),
        p.border,
    );
    let status = parts.terminal_status;
    if status.h > 0.0 {
        icons::terminal(
            frame,
            (status.x + 12.0, center(status).1),
            p.text_muted,
            status,
        );
        let x = status.x + 24.0;
        let label = ellipsize(
            frame,
            t!("agent-waiting-for-terminal"),
            chooser_font.size,
            status.right() - x,
        );
        frame.text(
            chooser_font,
            (x, ui_baseline(app, status, chooser_font.size)),
            &label,
            p.text_muted,
            status,
        );
    }
    if let Some(wrapped) = wrapped {
        field_box(app, frame, parts.composer, p.sidebar_bg, focused, false);
        let area = parts.input;
        let mut draft = std::mem::take(&mut app.agent.chat.draft);
        let caret = draw_area_field(
            app,
            frame,
            area,
            &mut draft,
            wrapped,
            t!("agent-placeholder"),
            focused,
        );
        app.agent.chat.draft = draft;
        if focused {
            app.ime.cursor = caret;
        }
    }
    attachments::draw(app, frame, parts.images);
    if let Some(parts) = manager {
        app.agent.welcome_motion = None;
        sessions::draw(app, frame, &parts);
    } else {
        draw_transcript(
            app,
            frame,
            parts.history,
            app.agent.chat.session.transcript_progress(),
        );
        outline::draw(app, frame, &parts);
    }

    for (control, rect) in parts.controls.into_iter().filter(|(_, rect)| rect.w > 0.0) {
        if let Control::ChatTab(key) = control {
            let selected = app.agent.sessions.active_tab() == key;
            let enabled = app.agent_control_enabled(control);
            let hovered = matches!(app.pointer.hover, Hover::Agent(Control::ChatTab(k) | Control::ChatClose(k)) if k == key);
            draw_button(frame, &p, rect, card, hovered && enabled, false);
            let ink = if selected || hovered && enabled {
                p.text
            } else {
                p.text_muted
            };
            let title = app.agent_chat_title(key);
            let font = Font::ui(app.fonts.ui_small);
            let left = rect.x + CHAT_TAB_LABEL_START;
            let right = rect.right() - CHAT_TAB_LABEL_END;
            let label = truncate_end(frame, &title, font.size, right - left);
            frame.text(
                font,
                (left, ui_baseline(app, rect, font.size)),
                &label,
                ink,
                rect,
            );
            let status = match app.agent_chat_activity(key) {
                ChatActivity::Running => Some(p.accent),
                ChatActivity::Waiting => Some(p.warning),
                ChatActivity::Idle => None,
            };
            if let Some(color) = status {
                frame.rect_clipped(
                    Rect::new(rect.right() - 15.0, rect.y + (rect.h - 6.0) / 2.0, 6.0, 6.0),
                    3.0,
                    color,
                    rect,
                );
            }
            card_focus(app, frame, control, rect, card);
            continue;
        }
        if let Control::Queued(key) = control {
            let Some(entry) = app
                .agent
                .chat
                .session
                .queue
                .iter()
                .find(|entry| entry.key == key)
            else {
                continue;
            };
            let enabled = app.agent_control_enabled(control);
            draw_button(
                frame,
                &p,
                rect,
                card,
                enabled && app.pointer.hover == Hover::Agent(control),
                false,
            );
            let font = Font::ui(app.fonts.ui_small);
            let text = entry.text.replace(['\n', '\r'], " ");
            let label = ellipsize(frame, &text, font.size, (rect.w - 90.0).max(0.0));
            frame.text(
                font,
                (rect.x + 8.0, ui_baseline(app, rect, font.size)),
                &label,
                p.text_muted,
                rect,
            );
            let action = if app.agent.chat.session.queued_in_flight(key) {
                t!("agent-sending")
            } else {
                t!("agent-queue-steer")
            };
            frame.text(
                font,
                (rect.right() - 64.0, ui_baseline(app, rect, font.size)),
                action,
                if enabled { p.accent } else { p.text_muted },
                rect,
            );
            card_focus(app, frame, control, rect, card);
            continue;
        }
        let (label, icon, active, role) = match control {
            Control::Maximize => (
                Cow::Borrowed(""),
                Some(if app.agent.maximized {
                    icons::Icon::Shrink
                } else {
                    icons::Icon::Expand
                }),
                true,
                None,
            ),
            Control::New => (
                Cow::Borrowed(""),
                Some(icons::Icon::Plus),
                app.agent_control_enabled(control),
                None,
            ),
            Control::RemoveQueued(_) | Control::Close => {
                (Cow::Borrowed(""), Some(icons::Icon::Close), true, None)
            }
            Control::ChatMore => (Cow::Borrowed(""), Some(icons::Icon::More), true, None),
            Control::ChatClose(key) if app.agent_chat_activity(key) != ChatActivity::Idle => {
                continue;
            }
            Control::ChatClose(_) => (
                Cow::Borrowed(""),
                Some(icons::Icon::Close),
                app.agent_control_enabled(control),
                None,
            ),
            Control::Sessions => (
                Cow::Borrowed(""),
                Some(if app.agent.sessions.open {
                    icons::Icon::ArrowLeft
                } else {
                    icons::Icon::History
                }),
                true,
                None,
            ),
            Control::Quick => (
                Cow::Borrowed(""),
                Some(icons::Icon::Plus),
                app.agent_control_enabled(control),
                None,
            ),
            Control::Enqueue => (
                Cow::Borrowed(""),
                Some(icons::Icon::ArrowUp),
                app.agent_control_enabled(control),
                Some(ButtonRole::Primary),
            ),
            Control::Voice => (Cow::Borrowed(""), Some(icons::Icon::Mic), false, None),
            Control::Plan => (
                Cow::Borrowed(""),
                Some(icons::Icon::ListOrdered),
                app.agent_control_enabled(control),
                None,
            ),
            Control::Usage => (Cow::Borrowed(""), None, true, None),
            Control::Context => {
                let Some((name, _)) = &app.agent.chat.context else {
                    continue;
                };
                (
                    Cow::Owned(t!("agent-remove-selection", file = name.as_str())),
                    None,
                    !app.agent.chat.session.waiting(),
                    None,
                )
            }
            Control::Input => continue,
            Control::Send if progress.is_some() => (
                Cow::Borrowed(""),
                Some(icons::Icon::Stop),
                progress != Some(Progress::Stopping) && app.agent_control_enabled(control),
                Some(ButtonRole::Normal),
            ),
            Control::Send => (
                Cow::Borrowed(""),
                Some(icons::Icon::ArrowUp),
                local
                    && app.agent_control_enabled(control)
                    && (!app.agent.chat.draft.text().trim().is_empty()
                        || !app.agent.chat.images.is_empty()),
                Some(ButtonRole::Primary),
            ),
            Control::Model => (
                Cow::Borrowed(app.agent.chat.session.preferences.model_label()),
                None,
                app.agent_control_enabled(control),
                None,
            ),
            Control::Permission => (
                Cow::Borrowed(""),
                Some(icons::agent_permission(
                    app.agent.chat.session.preferences.permission,
                )),
                app.agent_control_enabled(control),
                None,
            ),
            Control::Queued(_)
            | Control::Divider
            | Control::HistoryImage(_)
            | Control::ActivityImage(_)
            | Control::Image(_)
            | Control::RemoveImage(_)
            | Control::Group(_)
            | Control::Activity(_)
            | Control::CopyCommand(_)
            | Control::SubagentOpen(..)
            | Control::SubagentAction(..)
            | Control::SubagentParent
            | Control::SubagentRefresh
            | Control::Allow(_)
            | Control::Deny(_)
            | Control::Approval(_)
            | Control::Summary(_)
            | Control::Changes(_)
            | Control::FilePreview(..)
            | Control::FileDiff(..)
            | Control::Link(..)
            | Control::Transcript
            | Control::Outline
            | Control::OutlineEntry(_)
            | Control::OutlinePin
            | Control::Bubble(_)
            | Control::CopyBubble(_)
            | Control::RestoreDraft(_)
            | Control::AnswerChoice(..)
            | Control::AnswerText(..)
            | Control::AnswerPage(..)
            | Control::ContinueAnswers(..)
            | Control::SubmitAnswers(_)
            | Control::SessionTab(_)
            | Control::ChatTab(_)
            | Control::SessionOpen(_)
            | Control::SessionArchive(_)
            | Control::SessionMore => continue,
        };
        let focused = app.agent_focus_visible(control);
        let hovered = app.pointer.hover == Hover::Agent(control);
        let chooser = control == Control::Model;
        let label_size = if chooser {
            app.fonts.ui_small
        } else {
            app.fonts.ui
        };
        let font = Font::ui(label_size);
        let label_room = rect.w - 12.0;
        let effort = (control == Control::Model)
            .then(|| {
                app.agent
                    .chat
                    .session
                    .preferences
                    .active_effort()
                    .map(effort_label)
            })
            .flatten()
            .map(|label| (label, frame.measure(font, label) + 6.0))
            .filter(|(_, width)| label_room >= frame.measure(font, &label) + width);
        let text = ellipsize(
            frame,
            &label,
            label_size,
            label_room - effort.map_or(0.0, |(_, w)| w),
        );
        if control == Control::Usage {
            usage::draw_entry(app, frame, card, rect, hovered, focused);
        } else if let Some(role) = role {
            draw_action_button(app, frame, rect, &text, role, active, hovered);
            if let Some(icon) = icon {
                let color = if !active {
                    p.text_dim
                } else if role == ButtonRole::Primary {
                    p.text_on_accent
                } else {
                    p.text
                };
                icons::stroke(frame, icon, center(rect), color, rect);
            }
        } else {
            let chip = control == Control::Context;
            let selected = control == Control::Plan && app.agent.chat.session.plan_mode;
            draw_button(frame, &p, rect, card, active && hovered, chip || selected);
            let x = if chip || chooser {
                rect.x + 8.0
            } else {
                rect.x + (rect.w - frame.measure(Font::ui(app.fonts.ui), &text)) / 2.0
            };
            let color = if active && selected {
                p.accent
            } else if active && (hovered || focused || chip) {
                p.text
            } else if active {
                p.text_muted
            } else {
                p.text_dim
            };
            if chooser {
                frame.text(
                    font,
                    (x, ui_baseline(app, rect, label_size)),
                    &text,
                    color,
                    rect,
                );
                if let Some((effort, _)) = effort {
                    let effort_x = x + frame.measure(font, &text) + 6.0;
                    frame.text(
                        font,
                        (effort_x, ui_baseline(app, rect, label_size)),
                        effort,
                        if active { p.text_muted } else { p.text_dim },
                        rect,
                    );
                }
            } else if let Some(icon) = icon {
                icons::stroke(frame, icon, center(rect), color, rect);
            } else {
                ui_text(frame, app, x, rect, &text, color, rect);
            }
        }
        card_focus(app, frame, control, rect, card);
    }
    round_island(app, frame, card);
    let divider = app.agent_divider();
    if divider.w > 0.0 {
        let hot = app.agent_divider_hot();
        let h = if hot { divider.h - 16.0 } else { 24.0 };
        frame.rect(
            Rect::new(divider.x + 2.0, divider.y + (divider.h - h) / 2.0, 2.0, h),
            if hot { p.accent } else { p.border },
        );
    }
    if let Some(card) = app.agent_usage_popup() {
        usage::draw(app, frame, card);
    }
}

fn draw_transcript(app: &mut App, frame: &mut Frame<'_>, area: Rect, progress: Option<Progress>) {
    let body_width = area.w;
    let environment = AgentMarkdown::prepare(app, body_width, frame.scale());
    let mut row_cache = std::mem::take(&mut app.agent.chat.rows);
    row_cache.prepare(environment);
    let mut transcript = activities::transcript(
        &app.agent.chat.session.history,
        &app.agent.chat.message_images,
        &app.agent.chat.expanded,
        (app.focus == Focus::AgentPanel).then_some(app.agent.focus),
        app.agent.chat.session.active_turn(),
    );
    if app.agent.chat.subagent_parent.is_some() {
        transcript.insert(
            0,
            activities::Row {
                compact: true,
                control: Some(Control::SubagentParent),
                ..activities::Row::text(Role::Activity, t!("agent-subagent-parent"))
            },
        );
        transcript.insert(
            1,
            activities::Row {
                compact: true,
                control: Some(Control::SubagentRefresh),
                ..activities::Row::text(Role::Activity, t!("agent-subagent-refresh"))
            },
        );
    }
    let approval = app
        .agent
        .chat
        .session
        .approval()
        .map(|a| activities::approval_row(a, &app.agent.chat.expanded));
    let local_only = app.agent_root().is_none().then(|| activities::Row {
        key: Some(TextKey::Status(false)),
        ..activities::Row::text(Role::Activity, t!("agent-local-only"))
    });
    transcript.extend(approval);
    transcript.extend(local_only);
    transcript.extend(progress.map(|progress| activities::Row {
        compact: true,
        key: Some(TextKey::Status(true)),
        marker: Some(activities::Marker::Progress(progress)),
        ..activities::Row::text(Role::Activity, progress.label())
    }));
    let show_welcome = transcript.is_empty()
        && !app.agent.chat.session.loading_history()
        && app.agent_chat_activity(app.agent.sessions.active_tab()) == ChatActivity::Idle;
    let p = &*app.palette;
    let cache = &mut app.agent.chat.markdown;
    let mut height = 14.0;
    let mut text_blocks = Vec::new();
    let mut bubbles = Vec::new();
    let mut actions = Vec::new();
    let mut link_controls = Vec::new();
    let mut links = std::collections::HashMap::new();
    let mut outline_entries = Vec::new();
    let blocks = transcript
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let role = item.role;
            let body = item.body.as_ref();
            let compact = item.compact;
            let approval = item.approval.map(|(request, expanded)| {
                approval::Card::layout(
                    frame,
                    request,
                    expanded,
                    Rect::new(area.x, height, body_width, area.h),
                    app.fonts.ui,
                    app.fonts.ui_small,
                    p,
                )
            });
            let answers = (!item.answers.is_empty()).then(|| {
                user_input::Record::layout(
                    frame,
                    item.answers,
                    Rect::new(area.x, height, body_width, area.h),
                    app.fonts.ui,
                    app.fonts.ui_small,
                    p,
                )
            });
            let change_card = changes_card(item);
            let (line_h, pad_x, pad_y, gap) = match role {
                _ if compact => (
                    20.0,
                    if change_card {
                        if item.marker.is_some() || item.disclosure.is_some() {
                            CHANGE_INSET + 18.0
                        } else {
                            CHANGE_INSET
                        }
                    } else if item.marker.is_some() && item.disclosure.is_some() {
                        40.0
                    } else if item.marker.is_some() || item.disclosure.is_some() {
                        22.0
                    } else if item.control.is_some() || item.card.is_some() {
                        10.0
                    } else {
                        0.0
                    },
                    if item.review { 10.0 } else { 5.0 },
                    4.0,
                ),
                Role::User => (22.0, 12.0, 8.0, 6.0),
                Role::Codex | Role::Answered => (22.0, 0.0, 0.0, 8.0),
                Role::Command if item.preview => (17.0, 10.0, 5.0, 6.0),
                Role::Command => (18.0, 10.0, 7.0, 12.0),
                Role::Timing { .. } => (20.0, 0.0, 5.0, 4.0),
                Role::Activity | Role::Error => (18.0, 0.0, 3.0, 8.0),
            };
            let pad_right = if compact { activity_inset(item) } else { pad_x };
            let (font, color, fill) = match role {
                Role::Command if compact => (Font::mono(app.fonts.ui_small), p.text_muted, None),
                _ if compact => (
                    Font::ui(app.fonts.ui_small),
                    if matches!(role, Role::Error) {
                        p.warning
                    } else if matches!(
                        item.marker,
                        Some(activities::Marker::Step(StepState::InProgress))
                    ) {
                        p.text
                    } else {
                        p.text_muted
                    },
                    None,
                ),
                Role::User => (Font::ui(app.fonts.ui), p.text, Some(p.group_bg)),
                Role::Codex | Role::Answered => (Font::ui(app.fonts.ui), p.text, None),
                Role::Command => (
                    Font::mono(app.fonts.ui_small),
                    p.text_muted,
                    Some(
                        if item.preview && app.pointer.hover != Hover::Agent(item.control.unwrap())
                        {
                            if change_card {
                                p.sidebar_bg
                            } else {
                                p.group_bg
                            }
                        } else {
                            p.hover
                        },
                    ),
                ),
                Role::Activity | Role::Timing { .. } => {
                    (Font::ui(app.fonts.ui_small), p.text_muted, None)
                }
                Role::Error => (Font::ui(app.fonts.ui), p.warning, None),
            };
            let user = matches!(role, Role::User);
            let preview_inset = if item.preview { CHANGE_INSET } else { 0.0 };
            let nesting_inset = if item.nested { 18.0 } else { 0.0 };
            let max_w = if user {
                body_width * 0.88
            } else {
                (body_width - 2.0 * preview_inset - nesting_inset).max(0.0)
            };
            let markdown = matches!(role, Role::Codex)
                .then(|| cache.layout(frame, body, max_w, app.fonts.ui, p))
                .filter(|layout| layout.height > 0.0);
            let review_width = if item.review {
                frame.measure(Font::ui(app.fonts.ui), t!("agent-review")) + 20.0
            } else {
                0.0
            };
            let tail = review_width
                + item
                    .counts
                    .map_or(0.0, |counts| stat_width(frame, font, counts))
                + if item.review { 8.0 } else { 0.0 }
                + if item.counts.is_some() || item.review {
                    4.0
                } else {
                    0.0
                };
            let room = (max_w - pad_x - pad_right - tail).max(0.0);
            let wrap_compact =
                item.review || matches!(item.marker, Some(activities::Marker::Step(_)));
            let signature = winc_typeset::memo_key(|h| {
                use std::hash::Hash;
                body.hash(h);
                item.breakdown.hash(h);
                for value in [room, max_w, font.size, pad_x, pad_y, pad_right, line_h] {
                    value.to_bits().hash(h);
                }
                (
                    user,
                    compact,
                    wrap_compact,
                    item.preview,
                    matches!(role, Role::Command),
                    markdown.is_some(),
                    approval.is_some(),
                    answers.is_some(),
                    item.images.len(),
                    matches!(item.control, Some(Control::CopyCommand(_))),
                )
                    .hash(h);
            });
            let plain = row_cache.layout(item.key, signature, || {
                let lines: Vec<Cow<'_, str>> = if body.is_empty() && !item.images.is_empty() {
                    Vec::new()
                } else if wrap_compact {
                    crate::layout::wrap_text(body, room, |s| frame.measure(font, s))
                        .into_iter()
                        .map(Cow::Borrowed)
                        .collect()
                } else if item.preview || (compact && matches!(role, Role::Command)) {
                    body.lines()
                        .map(|line| fit_with(frame, line, font.size, Font::mono, room, false))
                        .collect()
                } else if compact {
                    let mut lines = vec![truncate_end(frame, body, app.fonts.ui_small, room)];
                    if let Some(breakdown) = &item.breakdown {
                        lines.extend(
                            crate::layout::wrap_text(breakdown, room, |s| frame.measure(font, s))
                                .into_iter()
                                .map(Cow::Borrowed),
                        );
                    }
                    lines
                } else if markdown.is_some() || approval.is_some() || answers.is_some() {
                    Vec::new()
                } else {
                    body.split('\n')
                        .flat_map(|line| {
                            crate::layout::wrap_text(line, max_w - 2.0 * pad_x, |text| {
                                frame.measure(font, text)
                            })
                        })
                        .map(Cow::Borrowed)
                        .collect()
                };
                let width = if user {
                    let longest = lines
                        .iter()
                        .map(|line| frame.measure(font, line.as_ref()))
                        .fold(0.0, f32::max);
                    let images_width = (item.images.len() as f32 * 120.0 - 8.0).max(0.0);
                    (longest.max(images_width) + 2.0 * pad_x).ceil().min(max_w)
                } else if matches!(item.control, Some(Control::CopyCommand(_))) {
                    (frame.measure(font, body) + 20.0).ceil().min(max_w)
                } else {
                    max_w
                };
                let lines: std::rc::Rc<[String]> = lines.into_iter().map(Cow::into_owned).collect();
                let selection = item
                    .key
                    .filter(|_| markdown.is_none() && approval.is_none() && answers.is_none())
                    .map(|key| {
                        selectable::block(
                            frame,
                            key,
                            ((!compact && !item.preview) || wrap_compact).then_some(body),
                            lines.iter().enumerate().map(|(i, text)| {
                                (
                                    text.as_str(),
                                    transcript_line(
                                        Rect::new(0.0, 0.0, width, 0.0),
                                        (pad_x, pad_y, pad_right, line_h),
                                        i,
                                    ),
                                    font,
                                )
                            }),
                        )
                    });
                rows::Plain {
                    lines,
                    width,
                    selection,
                }
            });
            let lines = std::rc::Rc::clone(&plain.lines);
            let width = plain.width;
            let x = if user {
                area.x + body_width - width
            } else {
                area.x + preview_inset + nesting_inset
            };
            let text_h = markdown
                .as_ref()
                .map_or(lines.len() as f32 * line_h, |m| m.height);
            let image_top = text_h
                + if text_h > 0.0 && !item.images.is_empty() {
                    8.0
                } else {
                    0.0
                };
            let image_tiles = attachments::bubble_tiles(
                Rect::new(
                    x + pad_x,
                    height + pad_y + image_top,
                    (width - 2.0 * pad_x).max(1.0),
                    0.0,
                ),
                item.images.len(),
            );
            let content_h = image_tiles
                .last()
                .map_or(text_h, |tile| tile.bottom() - height - pad_y);
            // 绘制和命中共享排版后的坐标（包括 Markdown 实际高度）。
            let tiles: Vec<_> = item
                .images
                .iter()
                .zip(image_tiles)
                .filter_map(|(path, tile)| {
                    let index = app
                        .agent
                        .chat
                        .history_images
                        .iter()
                        .position(|image| &image.path == path)?;
                    link_controls.push((Control::HistoryImage(index), tile));
                    Some((index, tile))
                })
                .collect();
            let block = Rect::new(
                x,
                height,
                width,
                approval
                    .as_ref()
                    .map(|a| a.height)
                    .or_else(|| answers.as_ref().map(|a| a.height))
                    .unwrap_or(content_h + 2.0 * pad_y),
            );
            let mut bottom = block.bottom();
            if let Some(key) = item.bubble {
                if user {
                    outline_entries.push(crate::app::agent::outline::Entry {
                        key: (key, 0),
                        title: outline::prompt_title(body),
                        depth: 0,
                        top: block.y,
                    });
                } else if let Some(markdown) = &markdown {
                    outline_entries.extend(markdown.headings.iter().enumerate().map(
                        |(index, (level, title, top))| crate::app::agent::outline::Entry {
                            key: (key, index + 1),
                            title: title.clone(),
                            depth: (*level).min(3),
                            top: block.y + top,
                        },
                    ));
                }
            }
            if let Some(key) = item.bubble {
                let strip = bubble_actions(area, block, key, user, &mut actions);
                bottom = strip.bottom();
                // Anchor the action strip to the bubble, including the short gap between them.
                let x = block.x.min(strip.x);
                bubbles.push((
                    key,
                    Rect::new(x, block.y, block.right() - x, bottom - block.y),
                ));
                if let Some(markdown) = &markdown {
                    for (i, link) in markdown.links.iter().enumerate() {
                        let control = Control::Link(key, i);
                        links.insert(control, link.url.clone());
                        link_controls.extend(link.rects.iter().map(|rect| {
                            (
                                control,
                                Rect::new(block.x + rect.x, block.y + rect.y, rect.w, rect.h),
                            )
                        }));
                    }
                }
            }
            if let Some(key) = item.key {
                let selection = if let Some(answers) = &answers {
                    answers.text_block(frame, key)
                } else if let Some(markdown) = &markdown {
                    TextBlock {
                        key,
                        origin: (block.x, block.y),
                        text: markdown.text.clone(),
                        hits: markdown.hits.clone(),
                    }
                } else {
                    let mut selection = plain.selection.clone().expect("keyed row selection");
                    selection.origin = (block.x, block.y);
                    selection
                };
                if !selection.hits.is_empty() {
                    text_blocks.push(selection);
                }
            }
            if let Some(card) = &approval {
                text_blocks.push(card.text_block(frame));
            }
            height = bottom
                + if let Some(card) = &approval {
                    if card.buttons.is_some() && area.h < 48.0 {
                        2.0
                    } else {
                        10.0
                    }
                } else if item.card.is_some()
                    && transcript
                        .get(index + 1)
                        .is_some_and(|next| next.card == item.card)
                {
                    0.0
                } else {
                    gap + if change_card { CHANGE_BOTTOM } else { 0.0 }
                };
            (
                block,
                (pad_x, pad_y, pad_right, line_h),
                role,
                font,
                color,
                fill,
                lines,
                markdown,
                tiles,
                answers,
                review_width,
                approval,
                item,
            )
        })
        .collect::<Vec<_>>();
    row_cache.finish();
    app.agent.chat.rows = row_cache;

    let mut controls: Vec<(Control, Rect)> = blocks
        .iter()
        .flat_map(|(block, .., review_width, approval, item)| {
            let hit = item.control.map(|c| {
                let mut hit = *block;
                if approval.is_some() {
                    hit.h = hit.h.min(49.0);
                }
                if item.review {
                    hit.w -= review_width + CHANGE_INSET + 8.0;
                }
                (c, hit)
            });
            hit.into_iter().chain(
                approval
                    .as_ref()
                    .and_then(|a| a.buttons)
                    .into_iter()
                    .flatten(),
            )
        })
        .collect();
    controls.extend(link_controls);
    let question = app.agent.chat.session.user_input().map(|form| {
        let mut card =
            user_input::Card::layout(app, frame, form, Rect::new(area.x, height, area.w, area.h));
        card.shift((area.h - card.bounds.bottom()).max(0.0));
        height = card.bounds.bottom();
        controls.extend(card.controls());
        text_blocks.push(card.text_block(frame));
        card
    });
    app.agent.chat.transcript_text.layout(text_blocks);
    app.agent.chat.bubbles = bubbles;
    app.agent.chat.bubble_actions = actions;
    app.agent.chat.outline.entries = outline_entries;
    // 滚离底部后保持文档顶部坐标，不能用旧的距底距离跟随流式增量。
    let top = app.agent.chat.max_scroll - app.agent.chat.from_end;
    app.agent.chat.max_scroll = (height - area.h).max(0.0);
    if app.agent.chat.from_end > 0.0 {
        app.agent.chat.from_end = (app.agent.chat.max_scroll - top).max(0.0);
    }
    let reveal_approval = std::mem::take(&mut app.agent.chat.reveal_approval)
        .then(|| {
            blocks
                .iter()
                .find(|(.., card, _)| card.as_ref().is_some_and(|card| card.buttons.is_some()))
                .map(|(block, ..)| *block)
        })
        .flatten();
    let reveal_question = std::mem::take(&mut app.agent.chat.reveal_user_input)
        .then(|| question.as_ref().map(|form| form.bounds))
        .flatten();
    if let Some(block) = reveal_question {
        app.agent.chat.transcript_anchor = None;
        let top = (block.bottom() - area.h).clamp(0.0, block.y);
        app.agent.chat.from_end = (app.agent.chat.max_scroll - top).max(0.0);
    } else if let Some(block) = reveal_approval {
        app.agent.chat.transcript_anchor = None;
        app.agent.chat.from_end = if block.h > area.h {
            (app.agent.chat.max_scroll - block.y).max(0.0)
        } else {
            0.0
        };
    }
    if let Some((key, old_y)) = app.agent.chat.history_anchor.take()
        && let Some(y) = app.agent.chat.transcript_text.top(key)
    {
        app.agent.chat.from_end = (app.agent.chat.max_scroll + old_y - y).max(0.0);
    }
    if let Some((control, old_y)) = app.agent.chat.transcript_anchor.take()
        && let Some((_, row)) = controls.iter().find(|(c, _)| *c == control)
    {
        app.agent.chat.from_end = (app.agent.chat.max_scroll + old_y - row.y).max(0.0);
    }
    if let Some(top) = app
        .agent
        .chat
        .outline
        .jump_target(app.agent.chat.max_scroll)
    {
        app.agent.chat.from_end = app.agent.chat.max_scroll - top;
        app.agent.chat.transcript_anchor = None;
    }
    app.agent.chat.from_end = app.agent.chat.from_end.min(app.agent.chat.max_scroll);
    let scroll = app.agent.chat.max_scroll - app.agent.chat.from_end;
    let offset = area.y - scroll;
    for card in blocks.chunk_by(|(.., a), (.., b)| a.card.is_some() && a.card == b.card) {
        let Some((first, .., item)) = card.first().filter(|(.., item)| item.card.is_some()) else {
            continue;
        };
        let mut bounds = *first;
        bounds.h = card.last().unwrap().0.bottom() - bounds.y;
        if item.review {
            bounds.h += CHANGE_BOTTOM;
        }
        bounds.y += offset;
        if bounds.bottom() > area.y && bounds.y < area.bottom() {
            card_surface(frame, bounds, area, p.group_bg, None);
        }
    }
    let start = blocks.partition_point(|(block, ..)| block.bottom() <= scroll);
    for (
        mut block,
        (pad_x, pad_y, pad_right, line_h),
        role,
        font,
        mut color,
        fill,
        lines,
        markdown,
        tiles,
        answers,
        review_width,
        approval,
        item,
    ) in blocks.into_iter().skip(start)
    {
        block.y += offset;
        if block.y >= area.bottom() {
            break;
        }
        if let Some(fill) = fill {
            frame.rect_clipped(block, RADIUS_ROW, fill, area);
        }
        let clip = area.intersect(block);
        for (index, mut tile) in tiles {
            tile.y += offset;
            if tile.bottom() > clip.y && tile.y < clip.bottom() {
                attachments::thumbnail(
                    app,
                    frame,
                    &app.agent.chat.history_images[index],
                    tile,
                    clip,
                    app.agent_focus_visible(Control::HistoryImage(index)),
                );
            }
        }
        if let Some(approval) = approval {
            approval.draw(app, frame, block, clip, offset);
            continue;
        }
        if let Some(answers) = answers {
            answers.draw(
                app,
                frame,
                item.key.expect("answers belong to a message"),
                block,
                clip,
                offset,
            );
            continue;
        }
        if let Some(control) = item.control {
            let focused = app.agent_focus_visible(control);
            let hovered = app.pointer.hover == Hover::Agent(control);
            if matches!(control, Control::CopyCommand(_)) {
                frame.rect_clipped(block, RADIUS_ROW, p.hover, area);
            }
            if (hovered || focused) && !matches!(role, Role::Error) {
                color = p.text;
            }
            if let Some(expanded) = item.disclosure {
                icons::chevron(
                    frame,
                    (
                        block.x
                            + if changes_card(item) {
                                CHANGE_INSET + 6.0
                            } else {
                                10.0
                            },
                        block.y + pad_y + line_h / 2.0,
                    ),
                    6.5,
                    if expanded {
                        icons::Direction::Down
                    } else {
                        icons::Direction::Right
                    },
                    color,
                    clip,
                );
            }
        }
        if let Some(marker) = item.marker {
            draw_marker(
                app,
                frame,
                marker,
                (block.x + pad_x - 12.0, block.y + pad_y + line_h / 2.0),
                color,
                clip,
            );
        }
        let tail_x = draw_activity_tail(app, frame, item, block, clip, review_width);
        if let Some(markdown) = markdown {
            let selection = item
                .key
                .and_then(|key| app.agent.chat.transcript_text.range(key));
            preview::markdown::draw_plain(
                frame,
                p,
                &markdown.items,
                (block.x, block.y),
                clip,
                selection,
            );
            continue;
        }
        if let Some(key) = item.key {
            selectable::highlight(app, frame, key, offset, clip);
        }
        for (i, text) in lines.iter().enumerate() {
            let color = if i > 0 && item.breakdown.is_some() {
                p.text_muted
            } else {
                color
            };
            let row = transcript_line(block, (pad_x, pad_y, pad_right, line_h), i);
            if row.y >= clip.bottom() {
                break;
            }
            if row.bottom() <= clip.y {
                continue;
            }
            let size = font.size;
            if matches!(item.marker, Some(activities::Marker::Progress(_))) && app.animations_on() {
                // 只在动态行可见时唤醒。滚动、流式更新已有重绘时不额外安排一帧。
                app.agent.indicator_due =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(50));
                indicator::label(app, frame, font, row, text, color, clip);
            } else if matches!(role, Role::Command) {
                let color = if item.preview {
                    match text.as_bytes().first() {
                        Some(b'+') => p.git_added,
                        Some(b'-') => p.git_deleted,
                        _ => p.text_dim,
                    }
                } else {
                    color
                };
                mono_label(frame, app, size, (row.x, row), text.as_ref(), color, clip);
            } else {
                let label_clip = if item.counts.is_some() || item.review {
                    clip.intersect(Rect::new(
                        clip.x,
                        clip.y,
                        (tail_x - clip.x - 4.0).max(0.0),
                        clip.h,
                    ))
                } else {
                    clip
                };
                frame.text(
                    font,
                    (row.x, ui_baseline(app, row, size)),
                    text.as_ref(),
                    color,
                    label_clip,
                );
                if i == 0
                    && let Some(directory) = item.directory
                {
                    let x = row.x + frame.measure(font, text) + 8.0;
                    let end = (tail_x - 8.0).min(row.right());
                    if end - x >= 20.0 {
                        let dir = ellipsize(frame, directory, size, end - x);
                        frame.text(
                            font,
                            (x, ui_baseline(app, row, size)),
                            &dir,
                            p.text_dim,
                            label_clip,
                        );
                    }
                }
            }
        }
    }
    for &(control, mut rect) in controls.iter().filter(|(control, _)| {
        app.agent_focus_visible(*control)
            && matches!(
                control,
                Control::Activity(_)
                    | Control::ActivityImage(_)
                    | Control::Group(_)
                    | Control::CopyCommand(_)
                    | Control::SubagentOpen(..)
                    | Control::SubagentAction(..)
                    | Control::SubagentParent
                    | Control::SubagentRefresh
                    | Control::Summary(_)
                    | Control::Changes(_)
                    | Control::FilePreview(..)
                    | Control::FileDiff(..)
                    | Control::Link(..)
            )
    }) {
        rect.y += offset;
        card_focus(app, frame, control, rect, area);
    }
    draw_bubble_actions(app, frame, area, offset);
    if let Some(question) = question {
        question.draw(app, frame, area, offset);
        user_input::draw_fields(app, frame, area, offset, &controls);
    }
    app.agent.chat.transcript_controls = controls;
    app.agent.chat.transcript_links = links;
    app.agent.chat.expanded.retain(|control| match *control {
        Control::Group(key) | Control::Activity(key) => {
            app.agent.chat.session.history.iter().any(|message| {
                message
                    .activity
                    .as_ref()
                    .is_some_and(|activity| activity.key == key)
            })
        }
        Control::Summary(turn) => app
            .agent
            .chat
            .session
            .history
            .iter()
            .any(|m| m.turn_key == Some(turn)),
        Control::Changes(key) | Control::FilePreview(key, _) => {
            app.agent.chat.session.history.iter().any(|m| m.key == key)
        }
        Control::Approval(key) => app
            .agent
            .chat
            .session
            .history
            .iter()
            .any(|m| m.approval.as_ref().is_some_and(|a| a.key == key)),
        _ => false,
    });
    if show_welcome {
        welcome::draw(app, frame, area);
    } else {
        app.agent.welcome_motion = None;
    }
}

fn draw_marker(
    app: &App,
    frame: &mut Frame<'_>,
    marker: activities::Marker<'_>,
    at: (f32, f32),
    color: Color,
    clip: Rect,
) {
    let p = &*app.palette;
    match marker {
        activities::Marker::Progress(progress) => indicator::draw(app, frame, progress, at, clip),
        activities::Marker::Step(StepState::Completed) => {
            icons::done(frame, at, p.text_muted, clip)
        }
        activities::Marker::Step(state) => {
            let fraction = if state == StepState::InProgress {
                0.5
            } else {
                0.0
            };
            icons::progress_ring(frame, at, fraction, p.accent, p.text_dim, clip);
        }
        activities::Marker::File(name) => {
            let (glyph, color) = p.file_icon(name);
            // The file glyph takes the top-left of its 12 × 15 slot.
            icons::file(frame, (at.0 - 6.0, at.1 - 7.5), glyph, color, clip);
        }
        activities::Marker::Terminal => icons::terminal(frame, at, color, clip),
        activities::Marker::Image => icons::stroke(frame, icons::Icon::Image, at, color, clip),
    }
}

fn stat_labels(counts: LineCounts) -> [String; 2] {
    [format!("+{}", counts.added), format!("−{}", counts.removed)]
}

fn stat_width(frame: &mut Frame<'_>, font: Font, counts: LineCounts) -> f32 {
    stat_labels(counts)
        .iter()
        .map(|s| frame.measure(font, s) + 4.0)
        .sum()
}

fn changes_card(item: &activities::Row<'_>) -> bool {
    item.card.is_some() && !matches!(item.marker, Some(activities::Marker::Step(_)))
}

fn activity_inset(item: &activities::Row<'_>) -> f32 {
    if changes_card(item) {
        CHANGE_INSET
    } else {
        10.0
    }
}

fn draw_activity_tail(
    app: &App,
    frame: &mut Frame<'_>,
    item: &activities::Row<'_>,
    row: Rect,
    clip: Rect,
    review_width: f32,
) -> f32 {
    let p = &*app.palette;
    let inset = activity_inset(item);
    let mut x = row.right() - inset;
    if item.review {
        x -= review_width;
        let button = Rect::new(x, center(row).1 - 13.0, review_width, 26.0);
        if button.y >= clip.y && button.bottom() <= clip.bottom() {
            draw_action_button(
                app,
                frame,
                button,
                t!("agent-review"),
                ButtonRole::Normal,
                false,
                false,
            );
        }
        if item.disclosure == Some(true) {
            frame.rect_clipped(
                Rect::new(row.x + inset, row.bottom() - 1.0, row.w - 2.0 * inset, 1.0),
                0.0,
                p.border,
                clip,
            );
        }
        x -= 8.0;
    }
    if let Some(counts) = item.counts {
        let size = app.fonts.ui_small;
        let font = Font::ui(size);
        let baseline = ui_baseline(app, row, size);
        let [added, removed] = stat_labels(counts);
        for (text, color) in [(removed, p.git_deleted), (added, p.git_added)] {
            x -= frame.measure(font, &text);
            frame.text(font, (x, baseline), &text, color, clip);
            x -= 4.0;
        }
    }
    x
}

fn transcript_line(
    block: Rect,
    (pad_x, pad_y, pad_right, line_h): (f32, f32, f32, f32),
    i: usize,
) -> Rect {
    Rect::new(
        block.x + pad_x,
        block.y + pad_y + i as f32 * line_h,
        block.w - pad_x - pad_right,
        line_h,
    )
}

fn bubble_actions(
    area: Rect,
    block: Rect,
    key: u64,
    user: bool,
    actions: &mut Vec<(Control, Rect)>,
) -> Rect {
    let controls = [Control::CopyBubble(key), Control::RestoreDraft(key)];
    let count = if user { 2 } else { 1 };
    let gap = (count - 1) as f32 * 2.0;
    let width = ((area.w - gap) / count as f32).clamp(0.0, 22.0);
    let span = width * count as f32 + gap;
    let mut x = if user { block.right() - span } else { block.x };
    let row = Rect::new(x, block.bottom() + 2.0, span, 22.0);
    for control in controls.into_iter().take(count) {
        actions.push((control, Rect::new(x, row.y, width, row.h)));
        x += width + 2.0;
    }
    row
}

fn draw_bubble_actions(app: &App, frame: &mut Frame<'_>, area: Rect, offset: f32) {
    let p = &*app.palette;
    for &(control, mut rect) in &app.agent.chat.bubble_actions {
        if !app
            .agent
            .bubble_revealed(control.bubble_key().unwrap(), app.focus, app.pointer.hover)
            || !app.agent_control_enabled(control)
        {
            continue;
        }
        rect.y += offset;
        if rect.y < area.y || rect.bottom() > area.bottom() {
            continue;
        }
        let active = app.pointer.hover == Hover::Agent(control)
            || (app.focus == Focus::AgentPanel && app.agent.focus == control);
        let color = if active { p.text } else { p.text_muted };
        let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let clip = area.intersect(rect);
        match control {
            Control::CopyBubble(_) => icons::copy(frame, center, color, clip),
            Control::RestoreDraft(_) => {
                icons::stroke(frame, icons::Icon::Edit, center, color, clip)
            }
            _ => {}
        }
        card_focus(app, frame, control, rect, area);
    }
}

fn card_surface(
    frame: &mut Frame<'_>,
    bounds: Rect,
    clip: Rect,
    fill: Color,
    accent: Option<Color>,
) {
    frame.rect_clipped(bounds, RADIUS_ROW, fill, clip);
    if let Some(accent) = accent {
        frame.rect_clipped(
            Rect::new(bounds.x, bounds.y + 8.0, 2.0, bounds.h - 16.0),
            1.0,
            accent,
            clip,
        );
    }
}

fn card_focus(app: &App, frame: &mut Frame<'_>, control: Control, rect: Rect, clip: Rect) {
    if app.agent_focus_visible(control) && rect.w > 2.0 && rect.h > 2.0 {
        focus_outline(
            frame,
            rect.inset(1.0, 1.0),
            RADIUS_ROW,
            app.palette.accent,
            clip,
        );
    }
}
