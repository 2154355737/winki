//! 缩略图的点击定位和滑块拖动。

use super::*;

/// 点击滑块外时，以点击之前缩略图显示的行为准。
#[test]
fn minimap_click_reveals_the_row_that_was_under_the_pointer() {
    let dir = sample_folder("minimap-press");
    let row = crate::theme::MINIMAP_ROW;
    let scroll = |app: &App| app.editor.active().unwrap().scroll_line;
    for (name, lines, start) in [
        ("long.rs", 20_000, 4200.0),
        ("short.rs", 150, 0.0),
        ("wrapped.rs", 600, 60.0),
    ] {
        let text: String = (0..lines)
            .map(|i| format!("let row_{i} = {i};\n"))
            .collect();
        let text = if name == "wrapped.rs" {
            let long = "word ".repeat(130);
            format!(
                "fn folded() {{\n    let hidden = 1;\n    let hidden = 2;\n}}\n// {long}\n// {long}\n{text}"
            )
        } else {
            text
        };
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        let mut app = app_with(&file, true);
        app.settings_toggle(Setting::Minimap);
        if name == "wrapped.rs" {
            let tab_width = app.editor.active_tab_width();
            let doc = app.editor.active_mut().unwrap();
            let fold = doc.fold_ranges(tab_width)[0].start;
            assert!(doc.toggle_fold_at(fold, tab_width));
            app.run_action(crate::keymap::Action::ToggleWordWrap);
            paint(&mut app);
            let doc = app.editor.active().unwrap();
            assert!(doc.is_wrapping());
            assert!(doc.row_of(4) < 4);
            assert!(doc.row_of(5) > doc.row_of(4) + 1);
        }
        app.editor.active_mut().unwrap().scroll_line = start;
        paint(&mut app);
        let map = app.layout.minimap;
        let x = map.x + 8.0;
        let (first, slider, _) = app.minimap_view();
        let offset = 120;
        let y = map.y + (offset as f32 + 0.5) * row;
        assert!(y > slider.bottom() && y < map.bottom());
        let target = first + offset;
        assert!(target < app.row_count());
        let expected = (target as f64 + 0.5 - app.visible_lines() as f64 / 2.0)
            .clamp(0.0, app.max_scroll_line());

        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        if name == "long.rs" {
            shoot_if_asked(&mut app, "minimap-click-long.rs");
        }
        let pressed = scroll(&app);
        assert_eq!(pressed, expected, "{name}");

        // 保持指针位置不变时不会再次跳转，开始拖动后从新的滚动位置接着移动。
        app.on_mouse_move(x, y);
        assert_eq!(scroll(&app), pressed, "{name}");
        app.on_mouse_move(x, y - row);
        let dragged = scroll(&app);
        assert!(dragged < pressed, "{name}");
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(scroll(&app), dragged, "{name}");

        let (_, slider, _) = app.minimap_view();
        let inside = slider.y + slider.h / 2.0;
        app.on_mouse_move(x, inside);
        app.on_mouse_down(MouseButton::Left);
        assert_eq!(scroll(&app), dragged, "{name}");
        app.on_mouse_move(x, inside + row);
        assert!((scroll(&app) - pressed).abs() < 1e-6, "{name}");
        app.on_mouse_up(MouseButton::Left);

        if name == "short.rs" {
            let blank = map.y + (app.row_count() as f32 + 0.5) * row;
            assert!(blank < map.bottom());
            app.on_mouse_move(x, blank);
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
            assert!((scroll(&app) - pressed).abs() < 1e-6, "{name}");
        }
    }
}
