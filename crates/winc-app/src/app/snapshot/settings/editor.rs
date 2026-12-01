//! 「编辑器」页设置的测试：字重、连字开关、长行参考线、换行符与光标样式。

use super::*;

#[test]
fn auto_pair_switches_apply_to_the_open_document_and_reset_independently() {
    use winc_config::AutoPair;
    use winc_editor::Command;

    let dir = sample_folder("settings-auto-pairs");
    let path = dir.join("pairs.md");
    std::fs::write(&path, "").unwrap();
    let mut app = app_with(&path, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Editor);

    for pair in AutoPair::ALL {
        let setting = Setting::AutoPair(pair);
        assert!(app.switch_on(setting));
        app.settings_toggle(setting);
        assert!(!app.switch_on(setting));
    }
    app.close_settings();
    let typed = "([{\"'`（";
    for c in typed.chars() {
        app.run(Command::Insert(c.to_string()));
    }
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap()
    };
    assert_eq!(text(&app), typed);

    app.settings_reset(Setting::AutoPair(AutoPair::Parentheses));
    app.run(Command::DocEnd { extend: false });
    app.run(Command::Insert("(".into()));
    assert_eq!(text(&app), format!("{typed}()"));
    assert!(!app.switch_on(Setting::AutoPair(AutoPair::SquareBrackets)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 连字是编辑器页的开关，默认关闭；打开、关闭都写回配置。字体是否真的连写取决于字体，这里只核对
/// 开关本身。
#[test]
fn the_ligature_switch_writes_the_config() {
    let dir = sample_folder("settings-editor-ligatures");
    let mut app = app_with(&dir.join("short.rs"), false);
    assert_eq!(Setting::EditorLigatures.page(), SettingsPage::Editor);
    assert!(!app.switch_on(Setting::EditorLigatures));
    app.settings_toggle(Setting::EditorLigatures);
    assert_eq!(app.config.editor_font_ligatures, Some(true));
    app.settings_toggle(Setting::EditorLigatures);
    assert_eq!(app.config.editor_font_ligatures, Some(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn italic_comments_can_be_disabled_in_wrapped_and_unwrapped_code() {
    let dir = sample_folder("settings-italic-comments");
    let path = dir.join("comments.rs");
    std::fs::write(&path, "const VALUE: u32 = 42;\n// Slanted comments\n").unwrap();
    let mut app = app_with(&path, false);
    let setting = Setting::ItalicComments;
    assert_eq!(setting.page(), SettingsPage::Editor);
    assert!(app.switch_on(setting));

    let rows = |app: &mut App| {
        paint(app);
        let renderer = app.frame.renderer.as_ref().unwrap();
        let scale = renderer.scale();
        let image = renderer.snapshot().unwrap();
        let width = image.width as usize;
        let area = app.layout.text;
        let x0 = ((area.x + crate::theme::TEXT_PAD + app.metrics.cell) * scale) as usize;
        let x1 = ((area.x + area.w.min(360.0)) * scale) as usize;
        [0, 1].map(|row| {
            let y = area.y + row as f32 * app.fonts.line_height;
            let y0 = (y * scale) as usize;
            let y1 = ((y + app.fonts.line_height) * scale) as usize;
            (y0..y1)
                .flat_map(|y| image.pixels[y * width + x0..y * width + x1].iter().copied())
                .collect::<Vec<_>>()
        })
    };

    let screenshots = std::env::var_os("WINC_SNAPSHOT_DIR").is_some();
    for wrapped in [false, true] {
        if wrapped {
            app.settings_toggle(Setting::WordWrap);
        } else if screenshots {
            shoot(&mut app, "italic-comments-enabled");
        }
        let before = rows(&mut app);
        app.settings_toggle(setting);
        let (saved, problems) = Config::parse(&app.config.to_json());
        assert!(problems.is_empty());
        assert_eq!(saved.editor_italic_comments, Some(false));
        let after = rows(&mut app);
        assert!(before[0] == after[0], "the code row changed");
        assert!(before[1] != after[1], "the comment row did not change");
        if !wrapped && screenshots {
            shoot(&mut app, "italic-comments-disabled");
        }
        app.settings_toggle(setting);
        assert!(app.switch_on(setting));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
