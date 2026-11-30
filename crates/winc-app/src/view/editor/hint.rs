//! 名字旁边的提示气泡：一张小卡片，带一个指向名字的小三角；诊断的说明使用同样的气泡。
//!
//! 气泡在名字所在行的上方，上方放不下时在下方；出现时向名字那一侧滑出并淡入，消失时原地淡出，
//! 与位置浮窗的过渡一致。

use cpui_render::{Font, Stroke};

use super::*;

/// 单行气泡的高度（逻辑像素）。
const HEIGHT: f32 = 34.0;
/// 多行气泡中每行文字的高度（逻辑像素）。
const LINE_HEIGHT: f32 = 20.0;
/// 文字左右的留白（逻辑像素）。
const PAD: f32 = 14.0;
/// 小三角的高度（逻辑像素），底边宽为它的两倍。
const POINTER: f32 = 6.0;
/// 小三角尖端与名字所在行之间的距离（逻辑像素）。
const GAP: f32 = 2.0;
/// 出现时滑动的距离（逻辑像素）。
const SLIDE: f32 = 3.0;

/// 将提示文字按换行切分并按宽度 `room`（逻辑像素）折行，保留每一行的原有换行位置。
pub(in crate::view) fn hint_lines(
    text: &str,
    room: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<&str> {
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let mut lines = Vec::new();
    for part in trimmed.split('\n') {
        let part = part.trim_end_matches('\r');
        lines.extend(crate::layout::wrap_text(part, room, &mut measure));
    }
    if lines.is_empty() {
        lines.push("");
    }
    lines
}

/// 绘制名字旁的提示气泡；没有气泡或它挂的文档不是当前文档时不绘制。
pub(in crate::view) fn draw_name_hint(app: &App, frame: &mut Frame<'_>) {
    let Some(hint) = &app.jumps.name_hint else {
        return;
    };
    if app.editor.active().map(|d| d.id) != Some(hint.doc) {
        return;
    }
    // 出现：不透明度二次缓出，位置三次缓出；消失：原地淡出，二次缓入。
    let motion = match (hint.fade_in, hint.fade_out) {
        (_, Some(out)) => {
            let t = out.linear();
            (1.0 - t * t, 0.0)
        }
        (Some(fade_in), None) => {
            let t = fade_in.linear();
            (1.0 - (1.0 - t).powi(2), (1.0 - t).powi(3))
        }
        (None, None) => (1.0, 0.0),
    };
    let text = (hint.anchor, hint.text.as_str(), hint.severity);
    draw_hint_card(app, frame, text, motion);
}

/// 在当前文档的字符偏移 `anchor` 处绘制一张提示气泡，返回卡片的位置。
///
/// 气泡在该位置所在行的上方，上方放不下时在下方，不遮挡这一行。`severity` 不为 `None` 时
/// 文字前是与行号栏问题圆点同色的圆点。`motion` 是不透明度和出现时尚未滑过的比例（0 到 1）。
/// 位置不在屏幕上（包括编辑区被铺满的终端面板遮住）时不绘制。
pub(in crate::view) fn draw_hint_card(
    app: &App,
    frame: &mut Frame<'_>,
    (anchor, text, severity): (usize, &str, Option<winc_lsp::Severity>),
    (opacity, away): (f32, f32),
) -> Option<Rect> {
    if app.overlay_area() != app.layout.editor {
        return None;
    }
    let editor = app.layout.editor;
    let line_h = app.fonts.line_height;
    let (name_x, top) = app
        .anchor_point(anchor)
        .filter(|&(_, y)| y >= editor.y && y + line_h <= editor.bottom())?;

    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui);
    // 圆点与文字之间留出与圆点等宽的间隔，各行文字从同一位置开始。
    let mark = if severity.is_some() {
        2.0 * PROBLEM_DOT
    } else {
        0.0
    };
    let max_w =
        TOOLTIP_MAX_WIDTH.min((editor.w - SCROLLBAR_HIT - 16.0).max(2.0 * PAD + mark + 1.0));
    let room = (max_w - 2.0 * PAD - mark).max(1.0);
    let mut lines = hint_lines(text, room, |piece| frame.measure(font, piece));
    let pad_y = (HEIGHT - LINE_HEIGHT) / 2.0;
    let max_lines = (((editor.h / 2.0) - 2.0 * pad_y) / LINE_HEIGHT)
        .floor()
        .max(1.0) as usize;
    lines.truncate(max_lines);
    let text_w = lines
        .iter()
        .map(|line| frame.measure(font, line))
        .fold(0.0, f32::max);
    let w = (text_w + 2.0 * PAD + mark).min(max_w);
    let h = HEIGHT + LINE_HEIGHT * lines.len().saturating_sub(1) as f32;
    let right = editor.right() - SCROLLBAR_HIT - 8.0;
    let x = (name_x - 20.0).min(right - w).max(editor.x + 8.0).round();
    let above = top - GAP - POINTER - h >= editor.y + 4.0;
    let y = if above {
        top - GAP - POINTER - h
    } else {
        top + line_h + GAP + POINTER
    };

    let toward_name = if above { 1.0 } else { -1.0 };
    let card = Rect::new(x, (y + toward_name * SLIDE * away).round(), w, h);
    let tip_x = (name_x + 6.0)
        .clamp(card.x + 16.0, (card.right() - 16.0).max(card.x + 16.0))
        .round();

    frame.with_opacity(opacity, |frame| {
        draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
        draw_pointer(frame, p, card, tip_x, above);
        for (i, line) in lines.iter().enumerate() {
            let row = Rect::new(
                card.x,
                card.y + pad_y + LINE_HEIGHT * i as f32,
                card.w,
                LINE_HEIGHT,
            );
            if i == 0
                && let Some(severity) = severity
            {
                let cy = icon_center_y(app, row, app.fonts.ui);
                let r = PROBLEM_DOT / 2.0;
                let dot = Rect::new(card.x + PAD, cy - r, PROBLEM_DOT, PROBLEM_DOT);
                frame.rect_clipped(dot, r, severity_color(p, Some(severity)), card);
            }
            ui_text(frame, app, card.x + PAD + mark, row, line, p.text, card);
        }
    });
    Some(card)
}

/// 在卡片 `card` 的下边（`down` 为真）或上边绘制一个尖端横坐标为 `tip_x` 的小三角，填充与
/// 卡片相同，两条斜边描上卡片的边框色；三角的底边遮住卡片在那一段的边框，与卡片连成一体。
fn draw_pointer(frame: &mut Frame<'_>, p: &Palette, card: Rect, tip_x: f32, down: bool) {
    let edge = if down { card.bottom() } else { card.y };
    let dir = if down { 1.0 } else { -1.0 };
    // 每半个逻辑像素一条，自底边向尖端逐条收窄；第一条压住卡片的边框。
    let steps = (POINTER * 2.0) as usize;
    for i in 0..=steps {
        let d = i as f32 * 0.5;
        let half = POINTER - d;
        let y = if down { edge + d - 1.0 } else { edge - d + 0.5 };
        let strip = Rect::new(tip_x - half, y, 2.0 * half, 0.5);
        frame.rect(strip, p.popup_bg);
    }
    let tip = (tip_x, edge + dir * POINTER);
    let lines = [
        Stroke::Line(tip_x - POINTER, edge, tip.0, tip.1),
        Stroke::Line(tip.0, tip.1, tip_x + POINTER, edge),
    ];
    frame.stroke(&lines, 1.0, p.popup_border, frame.bounds());
}
