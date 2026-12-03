//! 缩略图的点击定位和滑块拖动。

use super::*;

/// 点在滑块外时，把点击之前缩略图上指针下的那一行居中；指针不动时不再跳动，之后从新的滚动
/// 位置接着拖动。按在滑块上只开始拖动，按在文档末尾之后的空白处不滚动。
#[test]
fn minimap_click_reveals_the_row_that_was_under_the_pointer() {
    let dir = sample_folder("minimap-press");
    let row = crate::theme::MINIMAP_ROW;
    let scroll = |app: &App| app.editor.active().unwrap().scroll_line;
    // 远长于缩略图（缩略图只显示滚动位置附近的一段）和短于缩略图的文档。
    for (name, lines, start) in [("long.rs", 20_000, 4200.0), ("short.rs", 150, 0.0)] {
        let text: String = (0..lines)
            .map(|i| format!("let row_{i} = {i};\n"))
            .collect();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        let mut app = app_with(&file, true);
        app.settings_toggle(Setting::Minimap);
        app.editor.active_mut().unwrap().scroll_line = start;
        paint(&mut app);
        let map = app.layout.minimap;
        let x = map.x + 8.0;

        let (first, slider, _) = app.minimap_view();
        let offset = 120;
        let y = map.y + (offset as f32 + 0.5) * row;
        assert!(y > slider.bottom() && y < map.bottom(), "{name}");
        let centered = (first + offset) as f64 + 0.5 - app.visible_lines() as f64 / 2.0;
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        let pressed = scroll(&app);
        assert_eq!(
            pressed,
            centered.clamp(0.0, app.max_scroll_line()),
            "{name}"
        );
        app.on_mouse_move(x, y);
        assert_eq!(scroll(&app), pressed, "{name}");
        app.on_mouse_move(x, y - row);
        assert!(scroll(&app) < pressed, "{name}");
        app.on_mouse_up(MouseButton::Left);

        let before = scroll(&app);
        let (_, slider, _) = app.minimap_view();
        app.on_mouse_move(x, slider.y + slider.h / 2.0);
        app.on_mouse_down(MouseButton::Left);
        assert_eq!(scroll(&app), before, "{name}");
        app.on_mouse_up(MouseButton::Left);

        if name == "short.rs" {
            let blank = map.y + (app.row_count() as f32 + 0.5) * row;
            assert!(blank < map.bottom());
            app.on_mouse_move(x, blank);
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
            assert_eq!(scroll(&app), before);
        }
    }
}
