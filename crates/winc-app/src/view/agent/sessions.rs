//! The Agent dock's session list, using the same rows and focus treatment as the chat.

use super::*;
use crate::app::agent::SessionParts;

pub(super) fn action_tip(app: &App, index: usize) -> Option<(Rect, String)> {
    let parts = app.agent_session_parts()?;
    let rect = parts.row(index).1.intersect(parts.list);
    (rect.h > 0.0 && app.agent_control_enabled(Control::SessionArchive(index))).then(|| {
        let label = if app.agent.sessions.archived {
            t!("agent-session-restore")
        } else {
            t!("agent-session-archive")
        };
        (rect, label.to_owned())
    })
}

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, parts: &SessionParts) {
    let p = &app.palette;
    let sessions = &app.agent.sessions;
    let hovered = |control| app.pointer.hover == Hover::Agent(control);
    let focused = |control| app.focus == Focus::AgentPanel && app.agent.focus == control;
    for (archived, rect) in [false, true].into_iter().zip(parts.tabs) {
        let control = Control::SessionTab(archived);
        let selected = archived == sessions.archived;
        draw_toggle(frame, p, rect, rect, hovered(control), selected);
        label(
            app,
            frame,
            rect,
            rect,
            if archived {
                t!("agent-sessions-archived")
            } else {
                t!("agent-sessions-active")
            },
            if selected || hovered(control) {
                p.text
            } else {
                p.text_muted
            },
        );
        focus_line(app, frame, rect, rect, focused(control));
    }

    let clip = parts.list;
    if sessions.entries.is_empty() && !sessions.failed() {
        let empty = if sessions.loading() {
            t!("agent-sessions-loading")
        } else if sessions.archived {
            t!("agent-sessions-archived-empty")
        } else {
            t!("agent-sessions-empty")
        };
        label(app, frame, clip, parts.footer(0), empty, p.text_muted);
    }

    for (index, entry) in sessions.entries.iter().enumerate().skip(parts.first_row()) {
        let (row, action) = parts.row(index);
        if row.y >= clip.bottom() {
            break;
        }
        let open = Control::SessionOpen(index);
        let archive = Control::SessionArchive(index);
        let current = sessions.current(&app.agent.session, index);
        let row_enabled = app.agent_control_enabled(open);
        let action_enabled = app.agent_control_enabled(archive);
        if let Some(bg) = row_color(p, current, focused(open), row_enabled && hovered(open)) {
            frame.rect_clipped(Rect::new(row.x, row.y, clip.w, row.h), RADIUS_ROW, bg, clip);
        }
        let title = truncate_end(frame, &entry.title, app.fonts.ui, row.w - 12.0);
        ui_text(
            frame,
            app,
            row.x + 8.0,
            row,
            &title,
            if row_enabled || sessions.archived || current {
                p.text
            } else {
                p.text_muted
            },
            row.intersect(clip),
        );
        focus_line(app, frame, row, clip, focused(open));
        draw_button(
            frame,
            p,
            action,
            clip,
            action_enabled && hovered(archive),
            false,
        );
        icons::stroke(
            frame,
            if sessions.archived {
                icons::Icon::Undo
            } else {
                icons::Icon::Archive
            },
            center(action),
            if !action_enabled {
                p.text_dim
            } else if hovered(archive) || focused(archive) {
                p.text
            } else {
                p.text_muted
            },
            action.intersect(clip),
        );
        focus_line(app, frame, action, clip, focused(archive));
    }

    let footer = parts.footer(sessions.entries.len());
    if sessions.has_more() {
        let control = Control::SessionMore;
        draw_button(frame, p, footer, clip, hovered(control), false);
        let text = if sessions.loading() {
            t!("agent-sessions-loading")
        } else if sessions.failed() {
            t!("agent-sessions-refresh")
        } else {
            t!("agent-sessions-more")
        };
        label(app, frame, clip, footer, text, p.text_muted);
        focus_line(app, frame, footer, clip, focused(control));
    }
    let track = Rect::new(clip.right() + 4.0, clip.y, 4.0, clip.h);
    let content =
        footer.y + parts.scroll - clip.y + if sessions.has_more() { footer.h } else { 0.0 };
    if let Some(thumb) = scrollbar_thumb(track, parts.scroll, content) {
        frame.rounded(thumb, 2.0, p.scrollbar);
    }
}

fn label(app: &App, frame: &mut Frame<'_>, clip: Rect, rect: Rect, text: &str, color: Color) {
    let width = frame.measure(Font::ui(app.fonts.ui), text);
    ui_text(
        frame,
        app,
        rect.x + ((rect.w - width) / 2.0).max(4.0),
        rect,
        text,
        color,
        rect.intersect(clip),
    );
}

fn focus_line(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect, focused: bool) {
    if focused {
        let line = Rect::new(rect.x + 5.0, rect.bottom() - 1.0, rect.w - 10.0, 1.0);
        frame.rect(line.intersect(clip), app.palette.accent);
    }
}
