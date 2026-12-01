//! 括号对引导线的测试：竖线、横线、激活色、设置组合，以及折叠、换行和多光标。

use winc_config::BracketGuides;

use super::whitespace::changed;
use super::*;

/// 返回绘制一帧后的全部像素。
fn pixels(app: &mut App) -> Vec<u32> {
    paint(app);
    app.frame
        .renderer
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap()
        .pixels
        .clone()
}

/// 在 `name` 目录下打开内容为 `text` 的 Rust 文件，返回界面和目录。
fn app_with_rust(name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("guides.rs");
    std::fs::write(&path, text).unwrap();
    (app_with(&path, false), dir)
}

/// 两层嵌套的花括号：外层在 0、4 列，内层在 1、3 列。
const NESTED: &str = "fn f() {\n    if x {\n        y();\n    }\n}\n";

/// 设置两个引导线开关并返回一帧的像素。
fn render(app: &mut App, vertical: BracketGuides, horizontal: BracketGuides) -> Vec<u32> {
    app.config.bracket_pair_guides = Some(vertical);
    app.config.bracket_pair_guides_horizontal = Some(horizontal);
    pixels(app)
}

#[test]
fn vertical_and_horizontal_guides_are_drawn() {
    let (mut app, dir) = app_with_rust("guides-basic", NESTED);
    let off = render(&mut app, BracketGuides::Off, BracketGuides::Off);
    let vertical = render(&mut app, BracketGuides::All, BracketGuides::Off);
    assert!(changed(&off, &vertical) > 0, "打开后画出竖线");

    // 开括号不在竖线所在的列时补横线。
    let text = "foo(\n    a,\n    b\n);\n";
    let (mut app, dir2) = app_with_rust("guides-horizontal", text);
    let off = render(&mut app, BracketGuides::All, BracketGuides::Off);
    let horizontal = render(&mut app, BracketGuides::All, BracketGuides::All);
    assert!(changed(&off, &horizontal) > 0, "对齐不了的地方补横线");
    let _ = std::fs::remove_dir_all(&dir2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_active_pair_is_drawn_alone_and_in_a_stronger_color() {
    let (mut app, dir) = app_with_rust("guides-active", NESTED);
    let all = render(&mut app, BracketGuides::All, BracketGuides::Off);
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(21);
    let inner = render(&mut app, BracketGuides::Active, BracketGuides::Off);
    assert!(changed(&inner, &all) > 0, "只显示光标所在的一层");
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(8);
    let outer = render(&mut app, BracketGuides::Active, BracketGuides::Off);
    assert!(changed(&inner, &outer) > 0, "激活对随之切换");

    app.config.highlight_active_bracket_pair = Some(false);
    let plain = pixels(&mut app);
    assert!(changed(&outer, &plain) > 0, "关掉激活色后改用普通色");
    assert_ne!(outer, plain);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 跨行时三种括号都有竖线，光标在任一种括号内都能成为激活对。
#[test]
fn all_three_bracket_kinds_draw_guides() {
    let text = "fn main() {\n    foo(\n        1,\n        2,\n    );\n    let a = [\n        1,\n    ];\n    let b = {\n        x();\n    };\n}\n";
    let (mut app, dir) = app_with_rust("guides-three-kinds", text);
    let all = render(&mut app, BracketGuides::All, BracketGuides::Off);
    let brackets = app.editor.active().unwrap().brackets().unwrap();
    let found = brackets.pairs_in(0..14);
    assert_eq!(found.len(), 4, "外层花括号、圆括号、方括号、内层花括号");
    let mut kinds: Vec<char> = found
        .iter()
        .map(|guide| {
            text.lines()
                .nth(guide.open.line)
                .unwrap()
                .chars()
                .nth(guide.open.col)
                .unwrap()
        })
        .collect();
    kinds.sort_unstable();
    assert_eq!(kinds, ['(', '[', '{', '{']);
    for guide in &found {
        let open = brackets
            .innermost_pair_at(guide.open.line, guide.open.col + 1)
            .expect("光标在括号对内");
        assert_eq!(
            brackets.guide(open).map(|g| (g.open, g.close)),
            Some((guide.open, guide.close))
        );
    }
    let off = render(&mut app, BracketGuides::Off, BracketGuides::Off);
    assert!(changed(&off, &all) > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 同一行内闭合的三种括号：光标进入哪一种，哪一种就是激活对并画出横线。
#[test]
fn the_three_bracket_kinds_are_active_on_one_line() {
    let text = "fn main() {\n    foo(1, 2);\n    bar[3];\n    baz { 4 };\n}\n";
    let (mut app, dir) = app_with_rust("guides-three-one-line", text);
    let caret_at = |needle: &str, offset: usize| text.find(needle).unwrap() + offset;
    let cases = [
        (caret_at("foo(", 4), '('),
        (caret_at("bar[", 4), '['),
        (caret_at("baz {", 5), '{'),
    ];
    let mut previous: Option<Vec<u32>> = None;
    for (point, expected) in cases {
        app.editor.active_mut().unwrap().selection = winc_core::Selection::point(point);
        let on = render(&mut app, BracketGuides::Active, BracketGuides::Active);
        {
            let doc = app.editor.active().unwrap();
            let (line, col) = doc.text().pos_to_line_col(point);
            let brackets = doc.brackets().unwrap();
            let open = brackets.innermost_pair_at(line, col).expect("在括号对内");
            let guide = brackets.guide(open).expect("有引导线");
            assert!(guide.single_line);
            let ch = text
                .lines()
                .nth(guide.open.line)
                .unwrap()
                .chars()
                .nth(guide.open.col)
                .unwrap();
            assert_eq!(ch, expected);
        }
        if let Some(prev) = &previous {
            assert!(changed(prev, &on) > 0, "激活对切换后横线移动");
        }
        let off = render(&mut app, BracketGuides::Active, BracketGuides::Off);
        assert!(changed(&off, &on) > 0, "横线由横向开关控制");
        previous = Some(on);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 单行括号对的横线遵循两个三态设置的组合。
#[test]
fn single_line_connectors_follow_the_settings() {
    let text = "foo(1, 2);\nbar[3];\n";
    let (mut app, dir) = app_with_rust("guides-single-matrix", text);
    app.editor.active_mut().unwrap().selection =
        winc_core::Selection::point(text.find("foo(").unwrap() + 4);
    use BracketGuides::{Active, All, Off};

    let off_off = render(&mut app, Off, Off);
    // 单行括号对没有竖线。
    assert_eq!(render(&mut app, Active, Off), off_off);
    assert_eq!(render(&mut app, All, Off), off_off);

    let active_active = render(&mut app, Active, Active);
    assert!(changed(&active_active, &off_off) > 0);
    assert_eq!(render(&mut app, Active, All), active_active);
    assert_eq!(render(&mut app, All, Active), active_active);
    let all_all = render(&mut app, All, All);
    assert!(changed(&all_all, &active_active) > 0, "非激活的单行对也画");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 编辑后同一帧更新引导线。
#[test]
fn guides_follow_edits_in_the_same_frame() {
    let (mut app, dir) = app_with_rust("guides-edit", "fn f() {\n}\n");
    app.config.bracket_pair_guides = Some(BracketGuides::All);
    app.config.bracket_pair_guides_horizontal = Some(BracketGuides::Off);
    let before = pixels(&mut app);
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(9);
    app.run(winc_editor::Command::Newline);
    let after = pixels(&mut app);
    assert!(changed(&before, &after) > 0);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .brackets()
            .unwrap()
            .pairs_in(0..3)
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 折叠隐藏的行不画引导线；自动换行的续行沿用同一个横坐标。
#[test]
fn folded_and_wrapped_lines_keep_or_hide_guides() {
    let (mut app, dir) = app_with_rust("guides-fold", NESTED);
    app.config.bracket_pair_guides = Some(BracketGuides::All);
    app.config.bracket_pair_guides_horizontal = Some(BracketGuides::Off);
    let unfolded = pixels(&mut app);
    app.editor.active_mut().unwrap().toggle_fold_at(1, 4);
    let folded = pixels(&mut app);
    assert!(changed(&unfolded, &folded) > 0);

    let text = format!("foo(\n    {}\n    b\n    );\n", "x ".repeat(200));
    let (mut app, dir2) = app_with_rust("guides-wrap", &text);
    app.config.bracket_pair_guides = Some(BracketGuides::All);
    app.config.bracket_pair_guides_horizontal = Some(BracketGuides::Off);
    app.run_action(crate::keymap::Action::ToggleWordWrap);
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(doc.rows_of(1) > 2);
    assert_eq!(doc.brackets().unwrap().pairs_in(0..4)[0].cells, 3);
    let origin = app.layout.text.x + app.text_pad() - doc.scroll_x;
    let x = origin + 3.0 * app.metrics.cell + 0.5;
    let top = app.layout.text.y + doc.row_of(1) as f32 * app.fonts.line_height;
    let y = top + 2.0 * app.fonts.line_height + app.fonts.line_height / 2.0;
    let with_guide = pixel(&app, (x, y));
    app.config.bracket_pair_guides = Some(BracketGuides::Off);
    paint(&mut app);
    assert_ne!(with_guide, pixel(&app, (x, y)), "续行上也有竖线");
    let _ = std::fs::remove_dir_all(&dir2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 每个光标所在的括号对都是激活对。
#[test]
fn every_cursor_contributes_its_active_pair() {
    let (mut app, dir) = app_with_rust("guides-multi", NESTED);
    app.config.bracket_pair_guides = Some(BracketGuides::All);
    app.config.bracket_pair_guides_horizontal = Some(BracketGuides::Off);
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(8);
    let single = pixels(&mut app);
    assert!(
        app.editor
            .active_mut()
            .unwrap()
            .add_cursor_vertically(true, 4)
    );
    let multiple = pixels(&mut app);
    assert!(changed(&single, &multiple) > 0);
    assert_eq!(app.editor.active().unwrap().extra_selections().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 两个三态设置的 9 种组合。
#[test]
fn the_nine_combinations_of_the_two_settings() {
    let (mut app, dir) = app_with_rust("guides-nine", NESTED);
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(21);
    use BracketGuides::{Active, All, Off};

    let off_off = render(&mut app, Off, Off);
    assert_eq!(render(&mut app, Off, Active), off_off);
    assert_eq!(render(&mut app, Off, All), off_off);

    let active_off = render(&mut app, Active, Off);
    let active_active = render(&mut app, Active, Active);
    assert_ne!(active_off, off_off);
    assert_ne!(active_active, active_off);
    assert_eq!(render(&mut app, Active, All), active_active);

    let all_off = render(&mut app, All, Off);
    let all_active = render(&mut app, All, Active);
    let all_all = render(&mut app, All, All);
    assert_ne!(all_off, active_off);
    assert_ne!(all_active, all_off);
    assert_ne!(all_all, all_active);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 设置菜单与开关；关闭时不构建解析结果。
#[test]
fn settings_toggle_the_guides_and_off_means_no_parse() {
    let (mut app, dir) = app_with_rust("guides-settings", NESTED);
    app.open_settings();
    app.settings_show_page(Setting::BracketGuides.page());
    assert_eq!(app.config.bracket_pair_guides, None);

    app.settings_open_menu(Setting::BracketGuides);
    let commands: Vec<_> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        commands,
        (0..3)
            .map(|i| MenuCommand::BracketGuides(Setting::BracketGuides, i))
            .collect::<Vec<_>>()
    );
    app.run_menu_command(MenuCommand::BracketGuides(Setting::BracketGuides, 2));
    assert_eq!(app.config.bracket_pair_guides, Some(BracketGuides::All));
    assert_eq!(
        app.choice_text(Setting::BracketGuides).0,
        crate::layout::bracket_guides_label(BracketGuides::All)
    );
    app.settings_open_menu(Setting::BracketGuidesHorizontal);
    app.run_menu_command(MenuCommand::BracketGuides(
        Setting::BracketGuidesHorizontal,
        1,
    ));
    assert_eq!(
        app.config.bracket_pair_guides_horizontal,
        Some(BracketGuides::Active)
    );
    assert_eq!(Config::parse(&app.config.to_json()).0, app.config);
    assert!(app.switch_on(Setting::HighlightActiveBracketPair));
    app.settings_toggle(Setting::HighlightActiveBracketPair);
    assert_eq!(app.config.highlight_active_bracket_pair, Some(false));

    // 关闭后丢弃解析结果，重新打开再构建。
    app.config.bracket_pair_guides = Some(BracketGuides::Off);
    paint(&mut app);
    assert!(app.editor.active().unwrap().brackets().is_none());
    app.config.bracket_pair_guides = Some(BracketGuides::All);
    paint(&mut app);
    assert!(app.editor.active().unwrap().brackets().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：三种括号的引导线，单行圆括号为激活态（深色和浅色各一张）。
#[test]
#[ignore]
fn shoot_three_bracket_kinds() {
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        let dir = sample_folder(&format!("guides-three-kinds-shot-{theme}"));
        let path = dir.join("guides.rs");
        std::fs::write(
            &path,
            "fn main() {\n    let a = foo(1, 2);\n    let b = list[0];\n    let c = point { x: 1 };\n    multi(\n        1,\n    );\n    items[\n        0\n    ];\n    block {\n        x();\n    }\n}\n",
        )
        .unwrap();
        let mut app = app_with(&path, dark);
        app.config.bracket_pair_guides = Some(BracketGuides::All);
        app.config.bracket_pair_guides_horizontal = Some(BracketGuides::All);
        app.editor.active_mut().unwrap().selection = winc_core::Selection::point(30);
        shoot(&mut app, &format!("bracket-guides-three-kinds-{theme}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
