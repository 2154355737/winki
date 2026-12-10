//! Agent 图片附件：复用现有图片解码、像素绘制、主题和关闭图标。

use super::*;

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, area: Rect) {
    let p = &app.palette;
    for (index, tile, remove) in app.agent_image_tiles(area) {
        let image = &app.agent.images[index];
        let focused = app.focus == Focus::AgentPanel
            && matches!(app.agent.focus, Control::Image(i) | Control::RemoveImage(i) if i == index);
        thumbnail(app, frame, image, tile, area, focused);
        // 视觉上保持小按钮，命中区域为 44×44；不遮挡图片其余部分的查看操作。
        let badge = Rect::new(remove.right() - 26.0, remove.y + 2.0, 24.0, 24.0);
        let hovered = app.pointer.hover == Hover::Agent(Control::RemoveImage(index));
        frame.rect_clipped(
            badge,
            12.0,
            if hovered { p.editor_bg } else { p.sidebar_bg },
            area,
        );
        icons::stroke(frame, icons::Icon::Close, center(badge), p.text, area);
    }
}

pub(super) fn thumbnail(
    app: &App,
    frame: &mut Frame<'_>,
    image: &crate::app::agent::images::Attachment,
    tile: Rect,
    area: Rect,
    focused: bool,
) {
    let p = &app.palette;
    frame.rect_clipped(tile, 8.0, if focused { p.accent } else { p.border }, area);
    frame.rect_clipped(tile.inset(1.0, 1.0), 7.0, p.sidebar_bg, area);
    match image.preview.as_ref() {
        Some(Ok(pixels)) => {
            let inner = tile.inset(5.0, 5.0);
            let scale = (inner.w / pixels.width as f32).min(inner.h / pixels.height as f32);
            let (w, h) = (pixels.width as f32 * scale, pixels.height as f32 * scale);
            let rect = Rect::new(
                inner.x + (inner.w - w) / 2.0,
                inner.y + (inner.h - h) / 2.0,
                w,
                h,
            );
            frame.pixels_scaled(rect, pixels.width, pixels.height, &pixels.rgba, area);
        }
        Some(Err(_)) => {
            let name = image.path.file_name().unwrap_or_default().to_string_lossy();
            let label = ellipsize(frame, &name, app.fonts.ui_small, tile.w - 12.0);
            let row = Rect::new(
                tile.x + 6.0,
                tile.y + (tile.h - 26.0) / 2.0,
                tile.w - 12.0,
                26.0,
            );
            frame.text(
                Font::ui(app.fonts.ui_small),
                (row.x, ui_baseline(app, row, app.fonts.ui_small)),
                &label,
                p.text_muted,
                area,
            );
        }
        None => icons::spinner(
            frame,
            center(tile),
            7.0,
            icons::spin_turn(),
            p.text_muted,
            area,
        ),
    }
}

pub(super) fn bubble_tiles(area: Rect, count: usize) -> Vec<Rect> {
    let size = 112.0_f32.min(area.w);
    let columns = ((area.w + 8.0) / (size + 8.0)).floor().max(1.0) as usize;
    (0..count)
        .map(|index| {
            Rect::new(
                area.x + (index % columns) as f32 * (size + 8.0),
                area.y + (index / columns) as f32 * (size + 8.0),
                size,
                size,
            )
        })
        .collect()
}
