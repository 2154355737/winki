//! 空会话欢迎区：标志只在进场时运动，标题和输入框始终保持稳定。

use super::*;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    const BADGE: f32 = 60.0;
    const MARK_ROW: f32 = 76.0;
    const GAP: f32 = 10.0;

    let text = t!("agent-welcome");
    let size = app.fonts.ui * 1.65;
    let width = frame.measure(Font::ui(size).bold(), text);
    let room = (area.w - 32.0).max(0.0);
    let size = size * (room / width).min(1.0);
    let font = Font::ui(size).bold();
    let title_h = size + 10.0;
    let show_mark = area.h >= MARK_ROW + GAP + title_h + 8.0;
    let mark_h = if show_mark { MARK_ROW + GAP } else { 0.0 };
    let top = area.y + (area.h * 0.45 - (mark_h + title_h) / 2.0).max(0.0);
    let (cx, _) = center(area);

    if show_mark {
        let t = app.agent_welcome_progress();
        let p = &app.palette;
        let rise = 8.0 * (1.0 - t);
        let cy = top + MARK_ROW / 2.0 + rise;
        let flare = 4.0 * t * (1.0 - t);
        let backdrop = p.sidebar_bg.mix(p.accent, 0.12 + 0.10 * flare);
        frame.rect_clipped(
            Rect::new(cx - BADGE / 2.0, cy - BADGE / 2.0, BADGE, BADGE),
            BADGE / 2.0,
            backdrop,
            area,
        );
        icons::gpt(
            frame,
            (cx, cy),
            30.0 + 4.0 * t,
            p.sidebar_bg.mix(p.text, 0.55 + 0.45 * t),
            area,
        );
        icons::sparkle(
            frame,
            (cx + 36.0 - rise, cy - 28.0),
            p.sidebar_bg.mix(p.accent, 0.35 + 0.55 * t),
            area,
        );
    } else {
        app.agent.welcome_motion = None;
    }

    if size > 0.0 && area.h >= title_h {
        let row = Rect::new(area.x, top + mark_h, area.w, title_h);
        let x = cx - frame.measure(font, text) / 2.0;
        frame.text(
            font,
            (x, ui_baseline(app, row, size)),
            text,
            app.palette.text,
            area,
        );
    }
}
