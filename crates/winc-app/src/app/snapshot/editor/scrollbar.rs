//! 缩略图的测试：行缓存复用、字体更新和滑块拖动。

use super::*;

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
fn clicking_the_minimap_centers_the_row_shown_under_the_pointer() {
    let dir = sample_folder("minimap-press");
    let scroll = |app: &App| app.editor.active().unwrap().scroll_line;
    for (name, lines, starts) in [
        ("long.rs", 5_000, &[0.0, 2_500.0][..]),
        ("short.rs", 150, &[0.0][..]),
    ] {
        let text: String = (0..lines)
            .map(|i| format!("let row_{i} = {i};\n"))
            .collect();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        let mut app = app_with(&file, true);
        app.frame.renderer = Some(offscreen(&app, SIZE, 1.25));
        app.settings_toggle(Setting::Minimap);
        for &start in starts {
            app.set_active_scroll(start);
            paint(&mut app);
            let map = app.layout.minimap;
            let (first, slider, _) = app.minimap_view();
            let x = map.x + 8.0;
            let y = map.y + 100.25 * app.layout.minimap_row_height;
            assert!(map.contains(x, y) && !slider.contains(x, y));
            let clicked_row = first as f64 + 100.5;

            app.on_mouse_move(x, y);
            app.on_mouse_down(MouseButton::Left);
            let pressed = scroll(&app);
            let viewport_center = pressed + app.visible_lines() as f64 / 2.0;
            assert!(
                (viewport_center - clicked_row).abs() < 0.001,
                "{name} 从 {start} 开始，点中 {clicked_row}，实际居中 {viewport_center}"
            );

            app.on_mouse_move(x, y);
            assert_eq!(scroll(&app), pressed);
            app.on_mouse_move(x, y + 10.0);
            assert!(scroll(&app) > pressed);
            app.on_mouse_move(x, y);
            app.on_mouse_up(MouseButton::Left);
            paint(&mut app);
            assert_eq!(scroll(&app), pressed);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
