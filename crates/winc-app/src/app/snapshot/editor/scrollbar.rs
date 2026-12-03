//! 缩略图的测试：字形、滚动映射、缓存复用和滑块拖动。

use super::*;

/// 返回缩略图第 `line` 行的内部像素，避开滑块的圆角。
fn minimap_row_pixels(app: &App, line: usize) -> Vec<u32> {
    let map = app.layout.minimap;
    let renderer = app.frame.renderer.as_ref().unwrap();
    let scale = renderer.scale();
    let image = renderer.snapshot().unwrap();
    let y = |line: usize| {
        ((map.y + line as f32 * app.layout.minimap_row_height) * scale).round() as usize
    };
    let x0 = ((map.x + 4.0) * scale).ceil() as usize;
    let x1 = ((map.right() - 4.0) * scale).floor() as usize;
    (y(line)..y(line + 1))
        .flat_map(|y| {
            let start = y * image.width as usize;
            image.pixels[start + x0..start + x1].iter().copied()
        })
        .collect()
}

#[test]
fn minimap_preserves_glyph_shapes() {
    let dir = sample_folder("minimap-glyphs");
    let path = dir.join("glyphs.txt");
    std::fs::write(&path, "\n\tiiiiiiii\n\n\tWWWWWWWW\n\n\n").unwrap();

    for wrap in [false, true] {
        let mut app = app_with(&path, false);
        app.config.word_wrap = Some(wrap);
        app.settings_toggle(Setting::Minimap);
        for scale in [1.0, 1.25, SCALE] {
            app.frame.renderer = Some(offscreen(&app, SIZE, scale));
            paint(&mut app);
            assert_eq!(app.editor.active().unwrap().is_wrapping(), wrap);

            let [narrow, wide, blank] = [1, 3, 5].map(|line| minimap_row_pixels(&app, line));
            assert_eq!(narrow.len(), blank.len());
            assert_eq!(narrow.len(), wide.len());
            assert!(
                narrow != blank && wide != blank,
                "自动换行 {wrap}、缩放 {scale} 时应绘制字符"
            );
            assert!(
                narrow != wide,
                "自动换行 {wrap}、缩放 {scale} 时应保留等长文本的字形差异"
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn minimap_shows_code_after_deep_indentation() {
    let dir = sample_folder("minimap-indent");
    let path = dir.join("indent.txt");
    std::fs::write(&path, format!("\n{}HHHHHHHH\n\n", " ".repeat(64))).unwrap();
    let mut app = app_with(&path, false);
    app.config.word_wrap = Some(false);
    app.settings_toggle(Setting::Minimap);
    for scale in [1.0, 1.25, SCALE] {
        app.frame.renderer = Some(offscreen(&app, SIZE, scale));
        paint(&mut app);
        assert!(
            minimap_row_pixels(&app, 1) != minimap_row_pixels(&app, 2),
            "缩放 {scale} 时深缩进行应显示代码"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn minimap_keeps_glyphs_out_of_adjacent_blank_rows() {
    let dir = sample_folder("minimap-descenders");
    let path = dir.join("descenders.txt");
    std::fs::write(&path, "\n\n\n\nppppggjj}}中\n\n\n\n").unwrap();
    for wrap in [false, true] {
        let mut app = app_with(&path, false);
        app.config.word_wrap = Some(wrap);
        app.settings_toggle(Setting::Minimap);
        for scale in [1.0, 1.25, 1.75, SCALE] {
            app.frame.renderer = Some(offscreen(&app, SIZE, scale));
            paint(&mut app);
            let [blank, above, glyphs, below] =
                [2, 3, 4, 5].map(|line| minimap_row_pixels(&app, line));
            assert!(
                glyphs != blank,
                "自动换行 {wrap}、缩放 {scale} 时应绘制字符"
            );
            assert!(
                above == blank && below == blank,
                "自动换行 {wrap}、缩放 {scale} 时字形侵入了相邻空行"
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn large_file_minimap_keeps_row_boundaries() {
    let dir = sample_folder("minimap-bitmap");
    let path = dir.join("large.txt");
    let mut text = format!("\n\n\n{}ggggppjj中\n\n\n", " ".repeat(64));
    text.push_str(&" ".repeat(winc_editor::LARGE_FILE as usize + 1));
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    assert!(app.editor.active().unwrap().is_large());
    app.frame.renderer = Some(offscreen(&app, SIZE, 1.25));
    app.settings_toggle(Setting::Minimap);
    paint(&mut app);

    let [before, ink, after] = [2, 3, 4].map(|line| minimap_row_pixels(&app, line));
    assert!(ink != before, "应显示深缩进后的字形");
    assert!(before == after, "字形不得覆盖相邻空行");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn minimap_maps_scroll_to_whole_physical_rows() {
    let dir = sample_folder("minimap-pixel-rows");
    let path = dir.join("rows.txt");
    std::fs::write(&path, "HHHHHHHHHH\n".repeat(1500)).unwrap();
    let mut app = app_with(&path, false);
    app.settings_toggle(Setting::Minimap);

    for scale in [1.25, 1.75] {
        app.frame.renderer = Some(offscreen(&app, SIZE, scale));
        let mut previous = 0;
        for scroll in [400.0, 401.0, 402.0, 1200.0] {
            app.editor.active_mut().unwrap().scroll_line = scroll;
            paint(&mut app);
            let map = app.layout.minimap;
            let row = app.layout.minimap_row_height;
            let (first, slider, _) = app.minimap_view();
            assert!(map.w > 0.0);
            assert!((row * scale - (row * scale).round()).abs() < 0.0001);
            assert!(first >= previous && first as f64 <= scroll);
            assert!(slider.bottom() <= map.bottom() + row);
            let slider_line = first as f64 + f64::from((slider.y - map.y) / row);
            assert!((slider_line - scroll).abs() < 0.001);
            previous = first;
        }
        assert!(previous > 0);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn split_minimaps_reuse_rows_when_either_pane_scrolls() {
    let dir = sample_folder("minimap-split");
    let large = dir.join("large.txt");
    let small = dir.join("small.rs");
    let mut text = "left pane\n".repeat(2000);
    text.push_str(&" ".repeat(winc_editor::LARGE_FILE as usize));
    std::fs::write(&large, text).unwrap();
    std::fs::write(&small, "fn right() {}\n".repeat(2000)).unwrap();
    let mut app = app_with(&large, false);
    app.config.word_wrap = Some(false);
    app.settings_toggle(Setting::Minimap);
    app.run_action(crate::keymap::Action::SplitDown);
    app.open_path(&small);
    paint(&mut app);

    let [top, bottom] = app.editor.panes.tree.panes()[..] else {
        panic!("应存在两个窗格");
    };
    let prepared = |app: &App, pane| app.caches.minimap.borrow().prepared_rows(pane).unwrap();
    let (top_rows, bottom_rows) = (prepared(&app, top), prepared(&app, bottom));
    assert!(top_rows > 100 && bottom_rows > 100);

    app.editor.active_mut().unwrap().scroll_line += 4.0;
    paint(&mut app);
    assert_eq!(prepared(&app, top), top_rows);
    assert!((bottom_rows + 1..=bottom_rows + 5).contains(&prepared(&app, bottom)));
    let bottom_rows = prepared(&app, bottom);

    app.focus_pane(top);
    app.editor.active_mut().unwrap().scroll_line += 4.0;
    paint(&mut app);
    assert!((top_rows + 1..=top_rows + 5).contains(&prepared(&app, top)));
    assert_eq!(prepared(&app, bottom), bottom_rows);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn minimap_rebuilds_rows_when_another_window_updates_shared_fonts() {
    let dir = sample_folder("minimap-shared-fonts");
    let path = dir.join("han.txt");
    std::fs::write(&path, "汉字と漢字\n".repeat(1500)).unwrap();
    let mut receiver = app_with(&path, false);
    let mut sender = app_with(&path, false);
    let mut fonts = crate::app::font_set(&receiver.config);
    let shared = cpui_render::FontSystem::new(&fonts).unwrap();
    for app in [&mut receiver, &mut sender] {
        app.frame.fonts = shared.clone();
        app.frame.renderer = Some(offscreen(app, SIZE, SCALE));
    }
    receiver.config.word_wrap = Some(false);
    receiver.settings_toggle(Setting::Minimap);
    let pane = receiver.editor.panes.focused;
    let prepared = |app: &App| app.caches.minimap.borrow().prepared_rows(pane).unwrap();
    paint(&mut receiver);
    receiver.editor.active_mut().unwrap().scroll_line += 4.0;
    paint(&mut receiver);
    let before = prepared(&receiver);

    fonts.cjk_language = Some("ja".into());
    sender
        .frame
        .renderer
        .as_mut()
        .unwrap()
        .set_fonts(&fonts)
        .unwrap();
    paint(&mut receiver);
    let after = prepared(&receiver);
    assert!(
        after > 100 && after < before,
        "应丢弃旧字形和位图，并重绘可见行"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn minimap_reuses_rows_after_editing_one_line() {
    let dir = sample_folder("minimap-edit");
    let path = dir.join("edit.rs");
    std::fs::write(&path, "fn paint() {}\n".repeat(1500)).unwrap();
    let mut app = app_with(&path, false);
    app.config.word_wrap = Some(false);
    app.settings_toggle(Setting::Minimap);
    paint(&mut app);

    let pane = app.editor.panes.focused;
    let prepared = |app: &App| app.caches.minimap.borrow().prepared_rows(pane).unwrap();
    let before = prepared(&app);
    assert!(before > 100);
    app.run(Command::Insert("pub ".into()));
    paint(&mut app);
    assert_eq!(prepared(&app), before + 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sticky_scroll_does_not_draw_a_band_across_the_minimap() {
    let dir = sample_folder("minimap-sticky-band");
    let path = super::navigation::sticky_file(&dir);
    let mut app = app_with(&path, false);
    app.settings_toggle(Setting::Minimap);
    app.frame.renderer = Some(offscreen(&app, SIZE, 1.25));
    app.editor.active_mut().unwrap().scroll_line = 12.5;

    let map_top = |app: &App| {
        let map = app.layout.minimap;
        let scale = 1.25;
        let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let x = ((map.x + 4.0) * scale).ceil() as usize;
        let y = ((map.y + 1.0) * scale).ceil() as usize;
        (y..y + 85)
            .flat_map(|row| {
                let start = row * image.width as usize + x;
                image.pixels[start..start + 60].iter().copied()
            })
            .collect::<Vec<_>>()
    };
    app.config.sticky_scroll = Some(false);
    paint(&mut app);
    let plain = map_top(&app);

    app.config.sticky_scroll = Some(true);
    paint(&mut app);
    assert!(!app.hits.sticky.is_empty());
    assert!(map_top(&app) == plain, "固定行的底色或阴影进入了缩略图");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn pressing_the_minimap_puts_the_slider_under_the_pointer_once() {
    let dir = sample_folder("minimap-press");
    let scroll = |app: &App| app.editor.active().unwrap().scroll_line;
    let center = |app: &App| {
        let (_, slider, _) = app.minimap_view();
        slider.y + slider.h / 2.0
    };
    // 远长于缩略图和短于缩略图的文档：滑块都位于指针下方。
    for (name, lines) in [("long.rs", 20_000), ("short.rs", 150)] {
        let text: String = (0..lines)
            .map(|i| format!("let row_{i} = {i};\n"))
            .collect();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        let mut app = app_with(&file, true);
        app.frame.renderer = Some(offscreen(&app, SIZE, 1.25));
        app.settings_toggle(Setting::Minimap);
        paint(&mut app);
        let map = app.layout.minimap;
        let row = app.layout.minimap_row_height;
        let x = map.x + 8.0;

        let (_, slider, _) = app.minimap_view();
        let y = (slider.bottom() + 120.0)
            .min(map.y + map.h * 0.75)
            .max(slider.bottom() + 1.0);
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        let pressed = scroll(&app);
        assert!(pressed > 0.0, "{name}");
        assert!(
            (center(&app) - y).abs() <= row,
            "{name}: {} {y}",
            center(&app)
        );

        // 指针不动：继续移动事件和松开都不改变位置。
        app.on_mouse_move(x, y);
        assert_eq!(scroll(&app), pressed, "{name}");
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(scroll(&app), pressed, "{name}");
        paint(&mut app);
        assert_eq!(scroll(&app), pressed, "{name}");
    }
}
