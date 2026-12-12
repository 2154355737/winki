//! 进度行只改变墨色和图形，不改变行高、文字宽度或命中坐标。
use super::*;
use cpui_render::{LineCap, Path, StrokeStyle};

fn ink(base: Color, highlight: Color, turn: f32) -> Color {
    base.mix(highlight, 0.42 - 0.42 * (turn * std::f32::consts::PI).cos())
}

// 保留整行的字形排版，只让亮度波从图标依次经过状态文字。文件名和命令不参与动画。
pub(super) fn label(
    app: &App,
    frame: &mut Frame<'_>,
    font: Font,
    row: Rect,
    text: &str,
    color: Color,
    clip: Rect,
) {
    let baseline = ui_baseline(app, row, font.size);
    let turn = if app.animations_on() {
        icons::spin_turn()
    } else {
        0.0
    };
    let label = text.split_once(" · ").map_or(text, |(label, _)| label);
    let mut x = row.x;
    for (i, (start, ch)) in label.char_indices().enumerate() {
        let tint = ink(color, app.palette.text, turn - 0.16 - i as f32 * 0.09);
        x = frame.text_in(
            font,
            (x, baseline),
            text,
            start..start + ch.len_utf8(),
            tint,
            clip,
        );
    }
    if label.len() < text.len() {
        frame.text_in(
            font,
            (x, baseline),
            text,
            label.len()..text.len(),
            color,
            clip,
        );
    }
}

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    progress: Progress,
    at: (f32, f32),
    clip: Rect,
) {
    let p = &app.palette;
    let turn = if app.animations_on() {
        icons::spin_turn()
    } else {
        0.0
    };
    let color = ink(p.text_muted, p.accent, turn);
    match progress {
        Progress::Thinking => brain(frame, at, turn, color, clip),
        Progress::ViewingImage | Progress::GeneratingImage => {
            icons::stroke(frame, icons::Icon::Image, at, color, clip);
        }
        Progress::Command => icons::terminal(frame, at, color, clip),
        Progress::Working | Progress::Replying | Progress::Starting | Progress::Sending => {
            let size = 14.0 + 0.7 * (std::f32::consts::PI * turn).sin();
            icons::gpt(frame, at, size, color, clip);
        }
        _ => icons::spinner(frame, at, 5.5, turn, color, clip),
    }
}

// 左右脑交替轻微起伏，轮廓始终在原有 16px 标记槽内。
fn brain(frame: &mut Frame<'_>, (cx, cy): (f32, f32), turn: f32, color: Color, clip: Rect) {
    let mut path = Path::new();
    for side in [-1.0, 1.0] {
        let pulse = (std::f32::consts::PI * turn).sin() * side;
        let x = |v: f32| cx + side * v * (1.0 + 0.06 * pulse);
        let y = |v: f32| cy + v - 0.55 * pulse;
        path.move_to(x(0.8), y(-4.5))
            .cubic_to(x(0.8), y(-7.4), x(4.5), y(-7.0), x(4.5), y(-4.0))
            .cubic_to(x(6.7), y(-3.6), x(7.1), y(-1.0), x(6.0), y(0.0))
            .cubic_to(x(7.8), y(1.6), x(6.1), y(4.6), x(4.7), y(4.4))
            .cubic_to(x(4.1), y(7.6), x(0.8), y(6.7), x(0.8), y(4.2))
            .close()
            .move_to(x(4.5), y(-4.0))
            .quad_to(x(4.5), y(-2.8), x(3.5), y(-2.4))
            .move_to(x(0.8), y(1.3))
            .quad_to(x(2.5), y(1.3), x(3.0), y(0.0))
            .move_to(x(4.7), y(4.4))
            .quad_to(x(3.6), y(4.0), x(3.7), y(3.0));
    }
    frame.stroke_path(
        &path,
        StrokeStyle::new(1.2).cap(LineCap::Round),
        color,
        clip,
    );
}
