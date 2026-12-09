//! 窗口里画出来的提示框（没有系统提示框时，见 `app/lifecycle/alert.rs`）：窗口上铺一层遮罩，
//! 中间一张卡片，上面是主句和说明，下面左边是「不再询问」这样的勾选框，右边一排按钮。
//! 第一个按钮是默认按钮（↩），排在最右边、铺强调色，危险操作的按钮文字用错误色。卡片的内边距，
//! 按钮和勾选框的样式，以及出现、消失时连同遮罩一起淡入淡出，都与功能对话框（`view/dialog.rs`）
//! 相同。卡片至少放得下一行按钮，窗口太窄时按钮分成几行。各部分的位置记回提示框，悬停和点击
//! 按它判断。

use super::*;
use crate::app::{AlertPart, AlertParts, InAppAlert};

/// 卡片的内边距（逻辑像素）。
const PAD: f32 = SETTINGS_PAD;
/// 按钮的高度（逻辑像素）。
const BUTTON_H: f32 = SETTINGS_CONTROL_H;
/// 相邻两个按钮的间距（逻辑像素）。
const BUTTON_GAP: f32 = 8.0;
/// 主句、说明一行的高度（逻辑像素）。
const LINE: f32 = 20.0;
/// 卡片的最小宽度（逻辑像素）。内容更宽时加宽，为文字最多加宽到功能对话框的宽度（`DIALOG_W`），
/// 按钮一行更宽时加宽到放得下按钮。
const MIN_W: f32 = 320.0;

/// 绘制窗口内的提示框（打开着时），并把各部分的位置记回提示框；关闭后淡出期间绘制最后一帧。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.track_card(Card::Alert, app.overlays.alert.is_some());
    let Some(alert) = app.overlays.alert.as_ref() else {
        if let Some((clock, _, _)) = app.motion.alert_card.closing() {
            let fade = dialog_curve(false, clock).0;
            let scrim = app.palette.scrim;
            frame.rect(app.layout.window, scrim.alpha(scrim.a * fade));
        }
        draw_card_ghost(app, frame, Card::Alert);
        return;
    };
    let p = &*app.palette;
    let window = app.layout.window;
    let (size, small) = (app.fonts.ui, app.fonts.ui_small);
    let widths: Vec<f32> = (alert.buttons.iter())
        .map(|b| fitted_button_w(frame, size, &b.title))
        .collect();
    let buttons = row_width(&widths);
    let checkbox = (alert.suppression.as_deref()).map_or(0.0, |text| {
        frame.measure(Font::ui(size), text) + 20.0 + 2.0 * BUTTON_GAP
    });
    // 按钮一行比 `DIALOG_W` 宽时加宽到放得下整行按钮，向上取整使内容区不窄于按钮一行，
    // 窗口太窄时以窗口为准，按钮另起一行。
    let width = (natural_width(frame, (size, small), alert, buttons + checkbox) + 2.0 * PAD)
        .clamp(MIN_W, DIALOG_W)
        .max(buttons.ceil() + 2.0 * PAD)
        .min(window.w - 32.0)
        .max(160.0)
        .round();
    let text_w = width - 2.0 * PAD;

    let message: Vec<String> = lines(frame, size, &alert.message, text_w);
    let detail: Vec<String> = if alert.detail.is_empty() {
        Vec::new()
    } else {
        lines(frame, small, &alert.detail, text_w)
    };
    let text_h = message.len() as f32 * LINE
        + if detail.is_empty() {
            0.0
        } else {
            6.0 + detail.len() as f32 * (LINE - 2.0)
        };
    let slots = place_buttons(&widths, text_w);
    let rows = slots.last().map_or(1, |slot| slot.row + 1);
    // 勾选框与按钮排不下，或按钮已分成几行时，勾选框另起一行，长标签不被截短。
    let stacked = checkbox > 0.0 && (rows > 1 || buttons + checkbox > text_w);
    let extra = if stacked { BUTTON_H + BUTTON_GAP } else { 0.0 };
    let buttons_h = rows as f32 * (BUTTON_H + BUTTON_GAP) - BUTTON_GAP;
    let height = PAD + text_h + PAD + extra + buttons_h + PAD;
    let card = Rect::new(
        (window.x + (window.w - width) / 2.0).round(),
        (window.y + (window.h - height) / 2.0).round(),
        width,
        height,
    );

    let fade = match app.motion.alert_card.motion {
        Some((true, clock)) => dialog_curve(true, clock).0,
        _ => 1.0,
    };
    frame.rect(window, p.scrim.alpha(p.scrim.a * fade));
    draw_moving_card(app, frame, Card::Alert, card, |app, frame| {
        draw_contents(app, frame, card, (&message, &detail), (&slots, stacked));
    });
}

/// 绘制卡片 `card` 和其中的主句、说明、按钮、勾选框，并把各部分的位置记回提示框。
fn draw_contents(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    (message, detail): (&[String], &[String]),
    (slots, stacked): (&[Slot], bool),
) {
    let Some(alert) = app.overlays.alert.as_ref() else {
        return;
    };
    let p = &*app.palette;
    let size = app.fonts.ui;
    let text_w = card.w - 2.0 * PAD;
    draw_card(frame, p, card, RADIUS_CARD, p.editor_bg);

    // 主句和说明。
    let mut y = card.y + PAD;
    for line in message {
        let row = Rect::new(card.x + PAD, y, text_w, LINE);
        ui_text(frame, app, row.x, row, line, p.text, card);
        y += LINE;
    }
    if !detail.is_empty() {
        y += 6.0;
        for line in detail {
            let row = Rect::new(card.x + PAD, y, text_w, LINE - 2.0);
            ui_text_small(frame, app, row.x, row, line, p.text_muted, card);
            y += LINE - 2.0;
        }
    }

    // 按钮：第一个在最下面一行的最右边，其余依次向左，排不下时接到上面一行。
    let row_y = card.bottom() - PAD - BUTTON_H;
    let mut buttons = Vec::with_capacity(alert.buttons.len());
    for (i, (button, slot)) in alert.buttons.iter().zip(slots).enumerate() {
        let y = row_y - slot.row as f32 * (BUTTON_H + BUTTON_GAP);
        let rect = Rect::new(
            card.right() - PAD - slot.right - slot.w,
            y,
            slot.w,
            BUTTON_H,
        );
        let title = match slot.cut {
            true => truncate_end(frame, &button.title, size, slot.w - 2.0 * DIALOG_BUTTON_PAD),
            false => Cow::Borrowed(button.title.as_str()),
        };
        let hovered = alert.hover == Some(AlertPart::Button(i));
        let role = if i == 0 && button.key.is_none() {
            ButtonRole::Primary
        } else if button.destructive {
            ButtonRole::Destructive
        } else {
            ButtonRole::Normal
        };
        draw_action_button(app, frame, rect, &title, role, true, hovered);
        buttons.push(rect);
    }
    let rows = slots.last().map_or(1, |slot| slot.row + 1);
    // 最下面一行按钮左边剩下的空间（含与勾选框之间的间距）。
    let right = (buttons.iter().zip(slots))
        .filter(|(_, slot)| slot.row == 0)
        .map(|(rect, _)| rect.x - BUTTON_GAP)
        .fold(card.right() - PAD, f32::min);

    // 勾选框在最下面一行按钮的左边，排不下时在所有按钮上方占一行。
    let checkbox = alert.suppression.as_ref().map(|text| {
        let w = frame.measure(Font::ui(size), text) + 20.0;
        let (y, room) = match stacked {
            true => (row_y - rows as f32 * (BUTTON_H + BUTTON_GAP), text_w),
            false => (row_y, right - card.x - PAD),
        };
        let row = Rect::new(card.x + PAD, y, w.min(room), BUTTON_H);
        let label = truncate_end(frame, text, size, row.w - 20.0);
        draw_check_option(app, frame, row, &label, alert.checked);
        row
    });

    if let Some(alert) = app.overlays.alert.as_mut() {
        alert.parts = AlertParts { buttons, checkbox };
    }
}

/// 返回不折行时提示框内容的宽度（逻辑像素）：主句、说明各段与按钮一行（`row`，含勾选框）中
/// 最宽的。
fn natural_width(
    frame: &mut Frame<'_>,
    (size, small): (f32, f32),
    alert: &InAppAlert,
    row: f32,
) -> f32 {
    let mut widest = |size: f32, text: &str| {
        (text.split('\n'))
            .map(|line| frame.measure(Font::ui(size), line))
            .fold(0.0, f32::max)
    };
    let text = widest(size, &alert.message).max(widest(small, &alert.detail));
    text.max(row)
}

/// 一个按钮在卡片中的位置。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    /// 所在的行，0 为最下面一行，向上递增。
    row: usize,
    /// 按钮右边到内容区右边的距离（逻辑像素）。
    right: f32,
    /// 按钮的宽度（逻辑像素）。
    w: f32,
    /// 按钮比按文字定的宽度窄，文字需要截短。
    cut: bool,
}

/// 在宽 `room` 的内容区里从右向左排宽 `widths` 的按钮，一行排不下时其余按钮接到上面一行。
/// 比 `room` 还宽的按钮缩到 `room`。
fn place_buttons(widths: &[f32], room: f32) -> Vec<Slot> {
    let mut slots = Vec::with_capacity(widths.len());
    let (mut row, mut used) = (0, 0.0);
    for &full in widths {
        let w = full.min(room);
        if used > 0.0 && used + w > room {
            row += 1;
            used = 0.0;
        }
        let cut = w < full;
        slots.push(Slot {
            row,
            right: used,
            w,
            cut,
        });
        used += w + BUTTON_GAP;
    }
    slots
}

/// 返回宽 `widths` 的按钮排成一行的宽度，与 [`place_buttons`] 的累加方式相同，内容区不窄于
/// 它时按钮恰好排在一行。
fn row_width(widths: &[f32]) -> f32 {
    (place_buttons(widths, f32::INFINITY).last()).map_or(0.0, |slot| slot.right + slot.w)
}

/// 按宽度 `width` 折好 `text`：先按换行符分段，每段再折行；空行保留。
fn lines(frame: &mut Frame<'_>, size: f32, text: &str, width: f32) -> Vec<String> {
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            out.push(String::new());
            continue;
        }
        out.extend(
            git::log::wrap(frame, size, paragraph, width)
                .into_iter()
                .map(str::to_owned),
        );
    }
    out
}
