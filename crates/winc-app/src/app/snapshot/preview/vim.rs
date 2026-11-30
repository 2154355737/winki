//! 可编辑的 Markdown 预览中的 Vim 模式：按键归 Vim 层处理而不输入文字，上下移动按预览的显示行，
//! 编辑命令作用于原文，光标按模式绘制，滚动命令滚动预览。

use super::*;
use crate::app::Focus;
use crate::app::vim::CaretShape;
use winc_vim::notation;

/// 打开内容为 `text` 的 Markdown 文档，只显示预览，开启 Vim 模式。
fn vim_preview(name: &str, text: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.focus = Focus::Editor;
    (app, dir)
}

/// 依次把按键记法 `keys` 中的按键交给 Vim 层，每个按键之后重新排版；返回是否全部由 Vim 层处理。
fn vim(app: &mut App, keys: &str) -> bool {
    let mut claimed = true;
    for key in notation::parse(keys) {
        claimed &= app.vim_press(key);
        settle(app);
    }
    claimed
}

#[test]
fn vim_keys_move_by_preview_rows_and_edit_the_source() {
    let text = "# Title\n\nfirst paragraph here\n\nsecond paragraph\n\n- item one\n- item two\n";
    let (mut app, dir) = vim_preview("md-vim", text);
    put_caret(&mut app, "first", false);
    assert!(matches!(app.vim_caret(), Some((_, CaretShape::Block))));

    // 普通模式的字母不输入文字；`j` `k` 按原文的行移动，经过段落之间的空行；`gj` `gk` 按预览
    // 的显示行移动，越过空行到下一段、上一段。
    assert!(vim(&mut app, "j"));
    assert_eq!(doc_text(&app), text);
    assert!(
        with_caret(&app).contains("here\n|\n"),
        "{}",
        with_caret(&app)
    );
    assert!(vim(&mut app, "k"));
    assert!(with_caret(&app).contains("|first"));
    assert!(vim(&mut app, "gj"));
    assert!(with_caret(&app).contains("|second"), "{}", with_caret(&app));
    assert!(vim(&mut app, "gk"));
    assert!(with_caret(&app).contains("|first"), "{}", with_caret(&app));

    // 按词移动与编辑作用于原文，可以撤销。
    assert!(vim(&mut app, "wx"));
    assert!(doc_text(&app).contains("first aragraph"));
    assert!(vim(&mut app, "u"));
    assert_eq!(doc_text(&app), text);
    put_caret(&mut app, "item two", false);
    assert!(vim(&mut app, "dd"));
    assert!(!doc_text(&app).contains("item two"));
    assert!(vim(&mut app, "u"));

    // 插入模式中的文字由预览照常输入，`Esc` 回到普通模式。
    put_caret(&mut app, "second", false);
    assert!(vim(&mut app, "i"));
    assert!(app.vim_caret().is_none());
    app.run(winc_editor::Command::Insert("New ".into()));
    assert!(vim(&mut app, "<Esc>"));
    assert!(doc_text(&app).contains("New second"));
    assert!(matches!(app.vim_caret(), Some((_, CaretShape::Block))));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vim_vertical_motion_draws_the_caret_at_the_start_of_each_table_row() {
    let text = "| 姓名  | 职位      | 部门  | 入职日期       |\n\
                | --- | ------- | --- | ---------- |\n\
                | 张伟  | 高级软件工程师 | 研发部 | 2021-03-15 |\n\
                | 李娜  | 产品经理    | 产品部 | 2020-07-01 |\n";
    let (mut app, dir) = vim_preview("md-vim-table-motion", text);
    put_caret(&mut app, "高级", false);
    for (keys, name, column) in [
        ("0", "张伟", 0),
        ("j", "李娜", 0),
        ("k", "张伟", 0),
        ("lll", "张伟", "| 张".len()),
        ("j", "李娜", "| 李".len()),
        ("k", "张伟", "| 张".len()),
    ] {
        assert!(vim(&mut app, keys));
        let first = text.find(name).unwrap();
        let start = text[..first].rfind('\n').unwrap() + 1;
        let source = app.live_caret_source().unwrap();
        assert_eq!(source, start + column, "{keys}");
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let (x, y, _) = laid.caret_point(source).unwrap();
        let (expected_x, expected_y, _) = laid.caret_point(first.max(source)).unwrap();
        assert!((x - expected_x).abs() < 0.5, "{keys}: {x} {expected_x}");
        assert!((y - expected_y).abs() < 0.5, "{keys}: {y} {expected_y}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vim_vertical_motion_keeps_the_source_column_in_wrapped_table_cells() {
    let long = "连续中文长段".repeat(14);
    let text = format!(
        "| ID | 说明 | Notes |\n| --- | --- | --- |\n\
         | 甲 | {long}前一 | abc |\n| 乙 | {long}后一 | def |\n"
    );
    let (mut app, dir) = vim_preview("md-vim-wrapped-motion", &text);
    put_caret(&mut app, "前一", false);
    for (keys, word) in [("j", "后一"), ("k", "前一")] {
        assert!(vim(&mut app, keys));
        let source = app.live_caret_source().unwrap();
        assert_eq!(source, text.find(word).unwrap());
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let row = text[..source].rfind('\n').unwrap() + 1;
        let first_cell = row + "| ".len();
        assert!(laid.caret_point(source).unwrap().1 > laid.caret_point(first_cell).unwrap().1);
    }
    assert!(vim(&mut app, "0j"));
    let row = text.find("| 乙").unwrap();
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    assert_eq!(app.live_caret_source(), Some(row));
    assert_eq!(laid.caret_point(row), laid.caret_point(row + "| ".len()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vim_yank_flashes_the_selected_text_in_the_preview() {
    let text = format!(
        "alpha beta gamma\n\n| 名称 | 说明 | Code |\n| --- | --- | --- |\n\
         | 甲 | 开始{}终点 | abc |\n| 乙 | 其他 | def |\n",
        "中文内容".repeat(30)
    );
    let (mut app, dir) = vim_preview("md-vim-yank", &text);
    app.config.vim_yank_highlight = Some(10_000);
    let point = |app: &App, word: &str| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let (x, y, _) = laid.caret_point(text.find(word).unwrap()).unwrap();
        (
            laid.left + x + 2.0,
            app.preview.markdown.area.y + y - app.preview.markdown.scroll() + 3.0,
        )
    };
    for (start, keys, marked, clear) in [
        ("alpha", "yy", &["alpha", "gamma"][..], "名称"),
        ("alpha", "yw", &["alpha"][..], "beta"),
        ("alpha", "vly", &["alpha"][..], "pha"),
        ("甲", "yy", &["甲", "开始", "终点", "abc"][..], "乙"),
    ] {
        put_caret(&mut app, start, false);
        assert!(vim(&mut app, keys));
        app.blink.visible = false;
        paint(&mut app);
        if start == "甲" {
            assert!(point(&app, "终点").1 > point(&app, "开始").1);
        }
        let points: Vec<_> = marked.iter().map(|word| point(&app, word)).collect();
        let lit: Vec<_> = points.iter().map(|&p| pixel(&app, p)).collect();
        let clear = point(&app, clear);
        let unmarked = pixel(&app, clear);
        app.vim_tick(std::time::Instant::now() + std::time::Duration::from_secs(11));
        paint(&mut app);
        for ((&p, lit), word) in points.iter().zip(lit).zip(marked) {
            assert_ne!(pixel(&app, p), lit, "{keys}: {word}");
        }
        assert_eq!(pixel(&app, clear), unmarked, "{keys}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scrolling_commands_scroll_the_preview() {
    let text: String = (0..120).map(|i| format!("paragraph {i}\n\n")).collect();
    let (mut app, dir) = vim_preview("md-vim-scroll", &text);
    put_caret(&mut app, "paragraph 0", false);
    assert!(vim(&mut app, "<C-d>"));
    let half = app.preview.markdown.scroll();
    assert!(half > 0.0);
    assert!(vim(&mut app, "<C-d>"));
    assert!(app.preview.markdown.scroll() > half);

    // `G` 到最后一段，`zt` 把光标所在的一行放到窗口顶部。
    assert!(vim(&mut app, "G"));
    let head = app.editor.active().unwrap().selection.head;
    assert!(head > doc_text(&app).find("paragraph 119").unwrap());
    put_caret(&mut app, "paragraph 60", false);
    assert!(vim(&mut app, "zt"));
    let top = caret_screen_y(&app) - app.preview.markdown.area.y;
    assert!(top < 80.0, "{top}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 只读的预览不进入模态：`j` `k` `Ctrl-D` `G` `gg` 滚动预览，按键不输入文字。
#[test]
fn read_only_previews_scroll_with_vim_keys() {
    let text: String = (0..120).map(|i| format!("paragraph {i}\n\n")).collect();
    let (mut app, dir) = vim_preview("md-vim-read", &text);
    app.toggle_read_only();
    settle(&mut app);
    assert!(!app.markdown_live());
    let key = |c: &str| winit::keyboard::Key::Character(c.into());
    assert!(app.vim_list_key(&key("j"), "j"));
    let step = app.preview.markdown.scroll();
    assert!(step > 0.0);
    app.pointer.modifiers = winit::keyboard::ModifiersState::CONTROL;
    assert!(app.vim_list_key(&key("d"), "d"));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    settle(&mut app);
    assert!(app.preview.markdown.scroll() > step);
    assert!(app.vim_list_key(&key("G"), "G"));
    settle(&mut app);
    assert!((app.preview.markdown.scroll() - app.preview.markdown.max_scroll()).abs() < 1.0);
    assert!(app.vim_list_key(&key("g"), "g") && app.vim_list_key(&key("g"), "g"));
    settle(&mut app);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    assert_eq!(doc_text(&app), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 截取预览中 Vim 模式的块状光标和可视模式的选区。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_vim_preview() {
    let text = "# Title\n\nfirst paragraph with **bold** words here\n\nsecond paragraph\n";
    let (mut app, dir) = vim_preview("md-vim-shot", text);
    put_caret(&mut app, "paragraph with", false);
    vim(&mut app, "l");
    shoot(&mut app, "vim-preview-normal");
    vim(&mut app, "vee");
    shoot(&mut app, "vim-preview-visual");
    let _ = std::fs::remove_dir_all(&dir);
}
