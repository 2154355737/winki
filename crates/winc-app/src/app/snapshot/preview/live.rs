//! Markdown 预览中实时编辑的测试：光标、按键和围栏代码块。

use super::*;

#[test]
fn split_preview_follows_edits() {
    let (mut app, dir) = readme("md-edit", false, PreviewMode::Split);
    let before = app.preview.markdown.height;
    // 在文末追加两段：预览变高。
    app.run(winc_editor::Command::DocEnd { extend: false });
    app.run(winc_editor::Command::Insert(
        "\n\n多一段\n\n再多一段\n".into(),
    ));
    settle(&mut app);
    assert!(app.preview.markdown.height > before);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_full_preview_edits_the_document() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = readme("md-live", false, PreviewMode::Preview);
    // 刚打开时整篇按排版显示。
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(!shown.contains("**Rust**"));
    // 点击「启动快」：光标移到原文中对应的位置，被点击的文字位置不变。该段落仍按排版显示，
    // 只显示光标接触到的标记，即「启动快」两侧的 `*`；未接触的 `**Rust**` 不显示标记。
    let at = shown[..shown.find("启动快").unwrap()].chars().count();
    let (x, y) = point_of(&app, at);
    super::click(&mut app, (x, y));
    assert_eq!(after_caret(&app, 3), "启动快");
    let before = caret_screen_y(&app);
    paint(&mut app);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(
        shown.contains("一个用 Rust 写的") && shown.contains("*启动快*"),
        "{shown}"
    );
    assert!(!shown.contains("# winc"));
    assert!((caret_screen_y(&app) - before).abs() < 1.0);

    // 输入修改的是文档；重新解析之前，预览已显示刚输入的文字。
    app.run(winc_editor::Command::Insert("很".into()));
    paint(&mut app);
    assert!(
        crate::app::preview::markdown::laid::full_text(&app)
            .unwrap()
            .contains("很启动快")
    );
    settle(&mut app);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("*很启动快*")
    );

    // ↓ 按显示行向下移动，移出该段后到达下一段；↑ 返回。
    let start = app.live_caret_source().unwrap();
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    paint(&mut app);
    let down = app.live_caret_source().unwrap();
    assert!(down > start);
    // 继续向下：经过提示块的标题（没有对应的原文，取块的开头），到达其正文的最后一行；保持
    // 原来的横坐标，落在该行末尾。一段折成几行取决于字体，因此逐行移动到该处，每一步都向前。
    let mut last = down;
    for _ in 0..8 {
        if after_caret(&app, 12).starts_with("\n\n## 安装") {
            break;
        }
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
        paint(&mut app);
        let now = app.live_caret_source().unwrap();
        assert!(now > last);
        last = now;
    }
    assert!(
        after_caret(&app, 12).starts_with("\n\n## 安装"),
        "{}",
        after_caret(&app, 12)
    );
    // 继续向下：越过块间留白到达下一个标题（保持横坐标，落在该行末尾），
    // 不因留白高于一行而停在原处或跳到文末。
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    paint(&mut app);
    assert!(
        after_caret(&app, 5).starts_with("\n\n1. "),
        "{:?}",
        after_caret(&app, 8)
    );
    // ⇧↑ 扩展选区。
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowUp), false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert!(!app.editor.active().unwrap().selection.is_empty());
    // 其他键交给编辑区。
    assert!(!app.markdown_key(&Key::Character("x".into()), false));
    assert!(!app.markdown_key(&Key::Named(NamedKey::ArrowLeft), false));

    // 光标到达文末：预览滚动到光标可见。
    app.run(winc_editor::Command::DocEnd { extend: false });
    paint(&mut app);
    paint(&mut app);
    let y = caret_screen_y(&app);
    let area = app.preview.markdown.area;
    assert!(y >= area.y && y < area.bottom(), "{y} {area:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：只看预览时文件被其他程序改写，整个重新读入之后预览仍可直接编辑，左侧仍写原文行号。
#[test]
fn the_full_preview_stays_editable_after_the_file_changes_on_disk() {
    let (mut app, dir) = live_doc("md-live-reload", "# 标题\n\n第一段\n");
    assert!(app.markdown_live());

    // 改的不只是末尾，整个重新读入；文件变长了，修改时间相同也能检测到变化。
    let changed = "# 标题\n\n改过的第一段\n\n第二段\n";
    std::fs::write(dir.join("LIVE.md"), changed).unwrap();
    app.sync_documents(|_| true);
    settle(&mut app);
    assert_eq!(doc_text(&app), changed);
    assert!(app.markdown_live());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：输入之后、重新解析之前，光标所在块的范围来自上一版文档。文档变短或范围落在多字节
/// 字符中间时，绘制或按回车不应 panic（发布版中 panic 即进程中止）。
#[test]
fn edits_before_the_next_parse_keep_the_live_block_inside_the_text() {
    use winit::keyboard::{Key, NamedKey};

    let text =
        "第一段中文\n\n第二段中文内容\n\n| 表头 | 中 |\n| - | - |\n| 一 | 二 |\n\n最后一段\n";
    for keep in ["", "中", "中文\n\n表", "第一段中文\n\n第"] {
        let (mut app, dir) = live_doc("md-stale", text);
        // 按后台解析处理：输入之后的排版与按键仍依据上一版的解析结果。
        app.preview.markdown.cost = Some(std::time::Duration::MAX);
        let doc = app.editor.active_mut().unwrap();
        let count = doc.text().rope().unwrap().len_chars();
        doc.selection = winc_core::Selection::new(0, count);
        // 整篇替换为更短的文字，不等待重新解析：后台的解析结果仍属于上一版。
        app.run(winc_editor::Command::Insert(keep.into()));
        let count = app
            .editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .len_chars();
        for at in 0..=count {
            app.editor.active_mut().unwrap().selection = winc_core::Selection::point(at);
            let rope = app.editor.active().unwrap().text().rope().unwrap().clone();
            if let Some(live) = app.live_leaf() {
                let _ = rope.byte_slice(live.range.clone());
                let _ = rope.byte_slice(live.leaf.clone());
            }
            app.markdown_key(&Key::Named(NamedKey::Enter), false);
            paint(&mut app);
            app.run(winc_editor::Command::Undo);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn enter_after_a_fence_closes_the_block() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);

    let (mut app, dir) = live_doc("md-fence", "前文\n\n后文\n");
    put_caret(&mut app, "前文", true);
    for text in ["\n\n", "```rust"] {
        app.run(winc_editor::Command::Insert(text.into()));
    }
    // 尚未解析（仍为正文段落）时同样补全闭围栏，光标位于两行围栏之间；后文不会变为代码。
    assert!(app.markdown_key(&enter, false));
    assert_eq!(with_caret(&app), "前文\n\n```rust\n|\n```\n\n后文\n");
    settle(&mut app);
    app.run(winc_editor::Command::Insert("fn x() {}".into()));
    settle(&mut app);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(
        shown.contains("fn x() {}") && shown.contains("后文"),
        "{shown}"
    );
    // 在已闭合的围栏上按回车：按普通换行处理。
    put_caret(&mut app, "```rust", true);
    let _ = app.markdown_key(&enter, false);
    assert_eq!(doc_text(&app).matches("```").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backspace_after_a_marker_removes_it() {
    use winit::keyboard::{Key, NamedKey};
    let backspace = Key::Named(NamedKey::Backspace);

    let (mut app, dir) = live_doc(
        "md-backspace",
        "- [ ] 甲\n- 乙\n\n> 引\n\n```\n- x\n```\n\n## 题\n",
    );
    put_caret(&mut app, "甲", false);
    // 逐层移除任务框和列表记号；「乙」成为上一项中的另一段。
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).starts_with("- |甲\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    put_caret(&mut app, "乙", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).contains("\n  |乙\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    put_caret(&mut app, "引", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(with_caret(&app).contains("\n|引\n"), "{}", with_caret(&app));
    settle(&mut app);
    // 标题的 `#` 全部移除，成为段落。
    put_caret(&mut app, "题", false);
    assert!(app.markdown_key(&backspace, false));
    assert!(
        with_caret(&app).ends_with("\n|题\n"),
        "{}",
        with_caret(&app)
    );
    settle(&mut app);
    // 光标前还有文字或位于代码块中时，按普通删除处理，删除一个字符。
    put_caret(&mut app, "引", true);
    assert!(!app.markdown_key(&backspace, false));
    put_caret(&mut app, "x", false);
    assert!(!app.markdown_key(&backspace, false));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enter_in_the_preview_continues_lists_and_splits_paragraphs() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);

    let (mut app, dir) = live_doc("md-enter", "- 一\n- 二\n\n段落一\n\n```\ncode\n```\n");
    put_caret(&mut app, "二", true);
    // 列表里回车续一项，空项再回车结束列表、另起一段。
    assert!(app.markdown_key(&enter, false));
    assert_eq!(
        with_caret(&app),
        "- 一\n- 二\n- |\n\n段落一\n\n```\ncode\n```\n"
    );
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    app.run(winc_editor::Command::Insert("新".into()));
    assert_eq!(
        with_caret(&app),
        "- 一\n- 二\n\n新|\n\n段落一\n\n```\ncode\n```\n"
    );
    // 段落中回车另起一段，⇧ 回车段内换行。
    put_caret(&mut app, "段落", true);
    assert!(app.markdown_key(&enter, false));
    assert!(with_caret(&app).contains("段落\n\n|一"));
    settle(&mut app);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&enter, false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    assert!(
        with_caret(&app).contains("段落\n\n\n|一"),
        "{}",
        with_caret(&app)
    );
    // 代码块中交给编辑区按普通方式换行。
    put_caret(&mut app, "code", true);
    assert!(!app.markdown_key(&enter, false));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：单独成行的公式中没有可定位的文字，点击后光标仍应进入公式的原文，公式随之显示原文、
/// 可以编辑（`$$…$$` 和语言为 math 的围栏代码块都是如此）。
#[test]
fn clicking_a_block_formula_puts_the_caret_in_its_source() {
    for (name, formula) in [
        ("md-math-dollars", "$$\nx^2 + y^2 = z^2\n$$"),
        ("md-math-fence", "```math\nx^2 + y^2 = z^2\n```"),
    ] {
        let text = format!("前文\n\n{formula}\n\n后文\n");
        let (mut app, dir) = live_doc(name, &text);
        let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
        let at = |c: &str| shown[..shown.find(c).unwrap()].chars().count();
        let (above, below) = (point_of(&app, at("前文")), point_of(&app, at("后文")));
        // 公式在两段之间居中显示：从上往下找第一处落在公式上的点（正文的字不会落到公式的原文处）。
        let area = app.preview.markdown.area;
        let start = text.find(formula).unwrap();
        let x = area.x + area.w / 2.0;
        let middle = (above.1 as usize..below.1 as usize)
            .map(|y| (x, y as f32))
            .find(|&(x, y)| {
                crate::app::preview::markdown::laid::source_at(&app, x, y) == Some(start)
            })
            .expect("点得到公式");
        app.on_mouse_move(middle.0, middle.1);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        settle(&mut app);
        let caret = app.live_caret_source().unwrap();
        assert!(
            (start..start + formula.len()).contains(&caret),
            "{name}: {}",
            with_caret(&app)
        );
        // 光标在公式里：公式显示原文，可以直接编辑。
        let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
        assert!(shown.contains("x^2 + y^2 = z^2"), "{name}: {shown}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 回归：行内公式（如希腊字母、运算符）中没有可定位的字，点击公式时光标仍应进入公式的原文。
#[test]
fn clicking_inline_math_puts_the_caret_in_its_source() {
    let text = "前文\n\n$\\alpha\\beta\\gamma \\nabla\\partial\\infty$\n\n后文\n";
    let (mut app, dir) = live_doc("md-inline-math", text);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    let at = |c: &str| shown[..shown.find(c).unwrap()].chars().count();
    let (above, below) = (point_of(&app, at("前文")), point_of(&app, at("后文")));
    let tex = text.find("\\alpha").unwrap();
    let area = app.preview.markdown.area;
    // 从左到右、从上到下找第一处落在公式原文上的点（正文的字不会落到公式的原文处）。
    let spot = (above.1 as usize..below.1 as usize)
        .flat_map(|y| {
            (area.x as usize..area.right() as usize)
                .step_by(4)
                .map(move |x| (x, y))
        })
        .map(|(x, y)| (x as f32, y as f32))
        .find(|&(x, y)| crate::app::preview::markdown::laid::source_at(&app, x, y) == Some(tex))
        .expect("点得到公式");
    app.on_mouse_move(spot.0, spot.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    let caret = app.live_caret_source().unwrap();
    let end = text.find("$\n\n后文").unwrap();
    assert!((tex..=end).contains(&caret), "{}", with_caret(&app));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 删除键：空项上先移除记号，再删除留下的缩进并回到上一行末尾。
#[test]
fn backspace_on_an_empty_item_removes_it_in_two_steps() {
    use winit::keyboard::{Key, NamedKey};
    let back = Key::Named(NamedKey::Backspace);
    let (mut app, dir) = live_doc("md-back-item", "- 甲\n  - 乙\n  - \n\n后文\n");
    put_caret(&mut app, "  - \n", true);
    let doc = app.editor.active_mut().unwrap();
    doc.selection = winc_core::Selection::point(doc.selection.head - 1);
    settle(&mut app);
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙\n    |\n\n后文\n");
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 甲\n  - 乙|\n\n后文\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 有序列表中间回车续出一项：其后各项的序号顺延，光标停在新的一项里，撤销一步恢复原文。
#[test]
fn enter_in_an_ordered_list_renumbers_the_items_below() {
    use winit::keyboard::{Key, NamedKey};
    let text = "1. 一\n2. 二\n   - 子项\n3. 三\n\n后文\n";
    let (mut app, dir) = live_doc("md-renumber", text);
    put_caret(&mut app, "一", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "1. 一\n2. |\n3. 二\n   - 子项\n4. 三\n\n后文\n"
    );
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 行内格式的命令只在可编辑的预览中可用：选中的文字加上、去掉标记，没有选区时插入一对标记；
/// 代码块中不修改。
#[test]
fn format_commands_toggle_inline_marks_in_the_live_preview() {
    use crate::keymap::Action;
    let (mut app, dir) = live_doc("md-format", "正文 粗体 字\n\n```\ncode\n```\n");
    let select = |app: &mut App, needle: &str| {
        let at = doc_text(app).find(needle).unwrap();
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let (a, b) = (rope.byte_to_char(at), rope.byte_to_char(at + needle.len()));
        doc.selection = winc_core::Selection::new(a, b);
        settle(app);
    };
    select(&mut app, "粗体");
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 **粗体** 字\n"));
    let sel = app.editor.active().unwrap().selection;
    assert_eq!(sel.to() - sel.from(), 2);
    assert!(app.run_action(Action::MarkdownBold));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 字\n"));
    // 高亮同样是行内格式：选中的文字加上 `==`，再来一次去掉。
    select(&mut app, "字");
    assert!(app.run_action(Action::MarkdownHighlight));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 ==字==\n"));
    assert!(app.run_action(Action::MarkdownHighlight));
    settle(&mut app);
    assert!(doc_text(&app).starts_with("正文 粗体 字\n"));
    put_caret(&mut app, "字", true);
    assert!(app.run_action(Action::MarkdownCode));
    assert_eq!(with_caret(&app), "正文 粗体 字`|`\n\n```\ncode\n```\n");
    app.run(winc_editor::Command::Undo);
    put_caret(&mut app, "code", false);
    let before = doc_text(&app);
    assert!(app.run_action(Action::MarkdownItalic));
    assert_eq!(doc_text(&app), before);
    // 源代码中同样可用（`markdown.shortcuts` 默认开着），关闭后同一个键执行其他命令。
    app.set_preview_mode(PreviewMode::Source);
    paint(&mut app);
    assert!(app.action_available(Action::MarkdownBold));
    app.config.markdown_shortcuts = Some(false);
    assert!(!app.action_available(Action::MarkdownBold));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shift_enter_breaks_the_line_inside_the_paragraph() {
    use crate::app::preview::markdown::laid::full_text;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc("md-break", "甲\n\n丙\n");
    put_caret(&mut app, "甲", true);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    app.run(winc_editor::Command::Insert("乙".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n乙\n\n丙\n");
    assert!(full_text(&app).unwrap().contains("甲\n乙"));
    // 段内换行紧凑，段落之间留出段距。
    let y = |app: &mut App, needle| {
        put_caret(app, needle, false);
        caret_screen_y(app)
    };
    let (first, second, next) = (y(&mut app, "甲"), y(&mut app, "乙"), y(&mut app, "丙"));
    assert!(
        next - second > second - first + 5.0,
        "{first} {second} {next}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在空的引用段落上回车或退格退出引用时，上面那行空引用行一并去掉，引用的末尾不多出一个
/// 空行。
#[test]
fn leaving_a_quote_drops_the_empty_quote_line() {
    use winit::keyboard::{Key, NamedKey};
    let enter = Key::Named(NamedKey::Enter);
    let backspace = Key::Named(NamedKey::Backspace);

    let (mut app, dir) = live_doc("md-quote-exit", "> 引用\n");
    put_caret(&mut app, "引用", true);
    assert!(app.markdown_key(&enter, false));
    assert_eq!(with_caret(&app), "> 引用\n>\n> |\n");
    settle(&mut app);
    assert!(app.markdown_key(&enter, false));
    assert_eq!(with_caret(&app), "> 引用\n\n|\n");

    let (mut app, _) = live_doc("md-quote-back", "> 引用\n");
    put_caret(&mut app, "引用", true);
    assert!(app.markdown_key(&enter, false));
    settle(&mut app);
    assert!(app.markdown_key(&backspace, false));
    assert_eq!(with_caret(&app), "> 引用\n\n|\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 源代码中按回车：引用、列表续写记号，空的项退出；普通段落和代码块中按普通方式换行。
#[test]
fn enter_in_markdown_source_continues_quotes_and_lists() {
    let dir = sample_folder("md-source-enter");
    let path = dir.join("SOURCE.md");
    std::fs::write(&path, "> 引用\n\n- 一\n\n段落\n\n```\n- 代码\n```\n").unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    let caret = |app: &App| {
        let doc = app.editor.active().unwrap();
        let mut text = doc_text(app);
        let at = doc.text().rope().unwrap().char_to_byte(doc.selection.head);
        text.insert(at, '|');
        text
    };
    let put = |app: &mut App, needle: &str| {
        let text = doc_text(app);
        let byte = text.find(needle).unwrap() + needle.len();
        let doc = app.editor.active_mut().unwrap();
        let pos = doc.text().rope().unwrap().byte_to_char(byte);
        doc.selection = winc_core::Selection::point(pos);
    };

    put(&mut app, "引用");
    assert!(app.source_markdown_enter());
    assert!(caret(&app).starts_with("> 引用\n> |\n"), "{}", caret(&app));
    assert!(app.source_markdown_enter());
    assert!(caret(&app).starts_with("> 引用\n\n|\n"), "{}", caret(&app));

    put(&mut app, "- 一");
    assert!(app.source_markdown_enter());
    assert!(caret(&app).contains("- 一\n- |\n"), "{}", caret(&app));
    assert!(app.source_markdown_enter());
    assert!(caret(&app).contains("- 一\n\n|\n"), "{}", caret(&app));

    put(&mut app, "段落");
    assert!(!app.source_markdown_enter());
    put(&mut app, "- 代码");
    assert!(!app.source_markdown_enter());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 全文解析超过 `INLINE_PARSE` 时，只涉及一个段落的输入仍在当帧解析，结果与全文解析相同；
/// 窗口超出预算时改为在后台解析全文。
#[test]
fn edits_to_one_block_are_parsed_in_the_same_frame() {
    use crate::app::preview::markdown::INLINE_PARSE;

    let text = "# 标题\n\n第一段正文。\n\n第二段正文。\n\n第三段正文。\n";
    let (mut app, dir) = live_doc("md-local-parse", text);
    put_caret(&mut app, "第二段正文", true);
    // 全文解析略超过预算：按比例只能当帧重新解析约八成的文字，足够解析一个段落。
    app.preview.markdown.cost = Some(INLINE_PARSE * 5 / 4);
    let serial = app.preview.markdown.parse_serial;
    app.run(winc_editor::Command::Insert("（续写）".into()));
    paint(&mut app);

    assert_ne!(app.preview.markdown.parse_serial, serial);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(shown.contains("第二段正文（续写）。"), "{shown:?}");
    let current = doc_text(&app);
    let expected = winc_preview::markdown::parse(&current).with_blank_lines(&current);
    assert_eq!(app.preview.markdown.parsed.as_deref(), Some(&expected));

    // 全文解析远超预算：一个段落也超出当帧能解析的字节数，不在界面线程上解析。
    app.preview.markdown.cost = Some(INLINE_PARSE * 1000);
    let serial = app.preview.markdown.parse_serial;
    app.run(winc_editor::Command::Insert("又".into()));
    assert!(!app.parse_markdown_inline());
    assert_eq!(app.preview.markdown.parse_serial, serial);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回预览现在的排版结果。
fn laid(app: &App) -> &crate::app::preview::markdown::laid::Laid {
    app.preview.markdown.layout.as_ref().unwrap()
}

/// 很长的文档滚动到保留的范围之外时就地刷新：视口附近的块重新排好，远处的块释放要画的项，
/// 各块的位置不变；之后输入文字，后面的块随这一块的高度变化移动。
#[test]
fn a_long_document_refreshes_the_kept_range_when_scrolled_far() {
    let mut text = String::new();
    for i in 0..600 {
        text.push_str(&format!("第 {i} 段正文，用于测试长文档的滚动和输入。\n\n"));
    }
    let (mut app, dir) = live_doc("md-near-refresh", &text);
    assert!(laid(&app).near.is_some());
    assert!(!laid(&app).blocks[0].block.is_shed());
    assert!(laid(&app).blocks[599].block.is_shed());
    let (tops, height) = (laid(&app).tops.clone(), laid(&app).height);

    app.preview.markdown.scroll_to(tops[300]);
    paint(&mut app);
    assert!(!laid(&app).blocks[300].block.is_shed());
    assert!(laid(&app).blocks[599].block.is_shed());
    assert!(laid(&app).blocks[0].block.is_shed());
    assert_eq!((&laid(&app).tops, laid(&app).height), (&tops, height));

    put_caret(
        &mut app,
        "第 300 段正文，用于测试长文档的滚动和输入。",
        true,
    );
    let next = laid(&app).tops[301];
    let extra = "补充一段较长的文字，使这一段在当前宽度下多折几行。".repeat(4);
    app.run(winc_editor::Command::Insert(extra));
    settle(&mut app);
    let dy = laid(&app).tops[301] - next;
    assert!(dy > 10.0, "{dy}");
    assert!((laid(&app).height - height - dy).abs() < 0.5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：很长的文档中收起一节后滚动到远处再滚回来，这一节里的块仍不显示。
#[test]
fn folded_blocks_stay_hidden_after_scrolling_far_and_back() {
    let mut text = String::from("# 甲\n\n");
    for i in 0..20 {
        text.push_str(&format!("甲节第 {i} 段。\n\n"));
    }
    text.push_str("# 乙\n\n");
    for i in 0..700 {
        text.push_str(&format!("乙节第 {i} 段。\n\n"));
    }
    let (mut app, dir) = live_doc("md-near-folded", &text);
    put_caret(&mut app, "乙节第 650 段", false);
    app.toggle_heading_fold("甲");
    settle(&mut app);
    let hidden = |app: &App| {
        (1..=20)
            .map(|i| laid(app).blocks[i].block.height)
            .sum::<f32>()
    };
    app.preview.markdown.scroll_to(0.0);
    settle(&mut app);
    let after_fold = laid(&app).tops[21];
    assert_eq!(hidden(&app), 0.0);

    let middle = laid(&app).tops[350];
    app.preview.markdown.scroll_to(middle);
    settle(&mut app);
    app.preview.markdown.scroll_to(0.0);
    settle(&mut app);
    assert_eq!(hidden(&app), 0.0);
    assert_eq!(laid(&app).tops[21], after_fold);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：解析超过预算、在后台进行时连续输入汉字，光标越过下一块、下一项或下一格在解析结果
/// 中的起点，跳到其中。
#[test]
fn async_multibyte_typing_stays_in_current_block_and_table_cell() {
    let text = "甲\n\n乙\n\n- 项一\n- 项二\n\n| 左 | 右 |\n| --- | --- |\n| 一 | 二 |\n";
    let (mut app, dir) = live_doc("md-async-cjk", text);
    let caret = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        laid.caret_point(app.live_caret_source().unwrap()).unwrap()
    };

    // 段落：落后于后台解析时输入多个汉字，光标仍停在第一段同一行并向右推进。
    put_caret(&mut app, "甲", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    let p0 = caret(&app);
    for ch in ["一", "二", "三", "四"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
        let p = caret(&app);
        assert!((p.1 - p0.1).abs() < 1.0, "段落光标跳行: {p0:?} -> {p:?}");
        assert!(p.0 > p0.0, "段落光标未前进: {p0:?} -> {p:?}");
    }
    settle(&mut app);

    // 列表项：同一容器内的兄弟项同步平移，光标不跳到下一项。
    put_caret(&mut app, "项一", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    let l0 = caret(&app);
    for ch in ["丙", "丁", "戊"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
        let l = caret(&app);
        assert!((l.1 - l0.1).abs() < 1.0, "列表光标跳项: {l0:?} -> {l:?}");
        assert!(l.0 > l0.0, "列表光标未前进: {l0:?} -> {l:?}");
    }
    settle(&mut app);

    // 表格单元格：后续列同步平移，输入多字节中文不跳列。
    put_caret(&mut app, "| 一", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    let t0 = caret(&app);
    let mut prev_x = t0.0;
    for ch in ["天", "地", "玄", "黄"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
        let t = caret(&app);
        assert!(
            (t.1 - t0.1).abs() < 1.0,
            "表格光标换行/跳行: {t0:?} -> {t:?}"
        );
        assert!(t.0 > prev_x, "表格光标未前进: {prev_x} -> {t:?}");
        prev_x = t.0;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在段首或单元格末尾输入空格，空格不显示，光标不前进。
#[test]
fn leading_spaces_in_paragraph_and_table_cell_advance_caret() {
    let text = "正文\n\n| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n";
    let (mut app, dir) = live_doc("md-live-spaces", text);
    let caret_x = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        laid.caret_point(app.live_caret_source().unwrap())
            .unwrap()
            .0
    };

    put_caret(&mut app, "正文", false);
    let p0 = caret_x(&app);
    app.run(winc_editor::Command::Insert(" ".into()));
    settle(&mut app);
    assert!(caret_x(&app) > p0 + 1.0, "段首空格未推动光标");

    put_caret(&mut app, "| 甲", true);
    let c0 = caret_x(&app);
    app.run(winc_editor::Command::Insert(" ".into()));
    settle(&mut app);
    assert!(caret_x(&app) > c0 + 1.0, "单元格尾空格未推动光标");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：脚注末尾生成的 ` ↩` 与正文排在同一段文字中，带有原文位置。
#[test]
fn the_footnote_backlink_has_no_source_position() {
    let text = "正文[^1]\n\n[^1]: 脚注说明\n";
    let (app, dir) = live_doc("md-footnote-span", text);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let footnote_block = laid
        .blocks
        .iter()
        .find(|entry| entry.block.text.contains("脚注说明"))
        .expect("应存在脚注块");
    for item in &footnote_block.block.items {
        if let winc_typeset::Item::Text {
            text,
            span: Some(span),
            ..
        } = item
            && text.contains('↩')
        {
            assert!(
                span.source.is_none(),
                "生成字符 `↩` 不应带原文起点: text={text:?} source={:?}",
                span.source
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 将光标放到第一处 `needle` 之后（`after` 为假时之前）并重绘，不等待后台解析。
fn move_caret(app: &mut App, needle: &str, after: bool) {
    let text = doc_text(app);
    let byte = text.find(needle).unwrap() + if after { needle.len() } else { 0 };
    let doc = app.editor.active_mut().unwrap();
    let pos = doc.text().rope().unwrap().byte_to_char(byte);
    doc.selection = winc_core::Selection::point(pos);
    paint(app);
}

/// 回归：解析在后台进行时输入，之后把光标移回前面（行首、上一块），光标所在的块被识别为上一块。
#[test]
fn moving_back_before_the_parse_keeps_the_caret_block() {
    let (mut app, dir) = live_doc("md-async-back", "甲\n\n乙\n\n丙\n");
    put_caret(&mut app, "丙", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    app.run(winc_editor::Command::Insert("一".into()));
    paint(&mut app);
    app.run(winc_editor::Command::LineStart { extend: false });
    paint(&mut app);
    let text = doc_text(&app);
    let live = app.live_leaf().unwrap();
    assert_eq!(live.leaf.start, text.find("丙").unwrap());
    // 移到改动之前的块：该块与其后未改动的块位置不变，改动之后的块按新增的字节后移。
    move_caret(&mut app, "甲", true);
    let live = app.live_leaf().unwrap();
    assert_eq!((live.block, live.leaf.start), (0, 0));
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let starts: Vec<usize> = laid.ranges.iter().map(|r| r.start).collect();
    assert!(starts.contains(&text.find("乙").unwrap()), "{starts:?}");
    assert!(starts.contains(&text.find("丙").unwrap()), "{starts:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：光标在单元格的边距（`|` 与文字之间的空格）中移动时，单元格的文字左右移动。
#[test]
fn a_cell_keeps_its_text_still_when_the_caret_enters_the_padding() {
    let text = "| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n";
    let (mut app, dir) = live_doc("md-live-cell-padding", text);
    let end = text.find("甲").unwrap() + "甲".len();
    let x = |app: &App| {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        laid.caret_point(end).unwrap().0
    };
    put_caret(&mut app, "甲", false);
    let inside = x(&app);
    put_caret(&mut app, " 甲", false);
    assert!((x(&app) - inside).abs() < 0.5);
    put_caret(&mut app, "甲 ", true);
    assert!((x(&app) - inside).abs() < 0.5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：解析在后台进行时在任务列表的一项中输入，其后各项的勾选框仍指向解析结果中的位置，
/// 点击后修改的是其他文字。
#[test]
fn later_checkboxes_follow_text_typed_before_the_parse() {
    let (mut app, dir) = live_doc("md-async-tasks", "- [ ] 一\n- [ ] 二\n");
    put_caret(&mut app, "一", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    for ch in ["甲", "乙"] {
        app.run(winc_editor::Command::Insert(ch.into()));
        paint(&mut app);
    }
    let text = doc_text(&app);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let start = laid.ranges[0].start;
    let checks: Vec<usize> = (laid.blocks[0].block.items.iter())
        .filter_map(|item| match item {
            winc_typeset::Item::Check { source, .. } => Some(start + *source as usize),
            _ => None,
        })
        .collect();
    assert_eq!(checks.len(), 2);
    for at in checks {
        assert_eq!(&text[at..at + 3], "[ ]", "{at} 处不是勾选框：{text:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 在可编辑预览中按一次回车并等待排版完成。
fn press_live_enter(app: &mut App) {
    use winit::keyboard::{Key, NamedKey};
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(app);
}

/// 在可编辑预览中按一次退格（未拦截时交由编辑区退格）并等待排版完成。
fn press_live_backspace(app: &mut App) {
    use winit::keyboard::{Key, NamedKey};
    if !app.markdown_key(&Key::Named(NamedKey::Backspace), false) {
        app.run(Command::Backspace { word: false });
    }
    settle(app);
}

/// 返回可编辑预览中当前光标的横坐标（相对内容栏左侧）。
fn live_caret_x(app: &App) -> f32 {
    laid(app)
        .caret_point(app.live_caret_source().unwrap())
        .unwrap()
        .0
}

/// 收集当前预览排版中所有由排版生成的有序列表记号文字。
fn ordered_markers(app: &App) -> Vec<String> {
    laid(app)
        .blocks
        .iter()
        .flat_map(|e| &e.block.items)
        .filter_map(|item| match item {
            winc_typeset::Item::Text {
                text, span: None, ..
            } => Some(text.trim().to_owned()),
            _ => None,
        })
        .collect()
}

/// 回归：列表（无序、有序、任务）中间多次按回车退出列表后，光标停在对齐左边缘的新空行，
/// 继续按回车逐行下移、退格逐行收回、左右方向键对称经过空行；后一项保持正常排版，
/// 不露出原始 `-` / `2.` / `- [ ]` / 行内代码标记，不残留空记号。
#[test]
fn repeated_enter_in_middle_of_lists_keeps_caret_and_following_items_rendered() {
    use winit::keyboard::{Key, NamedKey};

    let press_arrow = |app: &mut App, key: NamedKey| {
        if !app.markdown_key(&Key::Named(key), false) {
            let doc = app.editor.active_mut().unwrap();
            let head = doc.selection.head;
            let next = if key == NamedKey::ArrowLeft {
                head - 1
            } else {
                head + 1
            };
            doc.selection = winc_core::Selection::point(next);
        }
        settle(app);
    };
    let screen_y_of = |app: &App, byte: usize| {
        let (_, y, _) = laid(app).caret_point(byte).unwrap();
        app.preview.markdown.area.y + y - app.preview.markdown.scroll()
    };

    // 1. 无序列表：连续按回车 1/2/3/4 次、Undo、左右方向键经过空行、退格收回与输入拆段。
    let (mut app, dir) = live_doc("md-list-multi-enter-ul", "- 追踪\n- 监控\n- 调试\n- 评估\n");
    put_caret(&mut app, "监控", false);
    let item_x = live_caret_x(&app);
    assert!(item_x > 10.0, "列表项内容应缩进: {item_x}");
    put_caret(&mut app, "监控", true);
    let y_above = caret_screen_y(&app);

    // 第 1 次回车生成空列表项：光标停在圆点右侧的内容起点（与列表项文字对齐，不跳到最左）。
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "- 追踪\n- 监控\n- |\n- 调试\n- 评估\n");
    assert!(
        (live_caret_x(&app) - item_x).abs() < 0.5,
        "空列表项光标应留在圆点右侧: expected={item_x}, got={}",
        live_caret_x(&app)
    );

    // 第 2 次回车退出列表：光标停在空行，位于「监控」之下、后一项之上且对齐正文左边缘。
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "- 追踪\n- 监控\n\n|\n- 调试\n- 评估\n");
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert_eq!(shown, "追踪\n监控\n调试\n评估\n");
    let y_enter2 = caret_screen_y(&app);
    let x_enter2 = live_caret_x(&app);
    assert!(
        y_enter2 > y_above + 1.0,
        "光标不应跳回上一项: y_above={y_above}, y_enter2={y_enter2}"
    );
    let y_below = screen_y_of(&app, doc_text(&app).find("调试").unwrap());
    assert!(
        y_enter2 < y_below - 1.0,
        "光标应停在后一项之上的空行: y_enter2={y_enter2}, y_below={y_below}"
    );
    assert!(
        x_enter2.abs() < 0.5,
        "退出列表后的空行光标应靠左: {x_enter2}"
    );

    // Undo 回到第 1 次回车后的空列表项，光标重新对齐列表项内容起点；再回车回到空行。
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "- 追踪\n- 监控\n- |\n- 调试\n- 评估\n");
    assert!((live_caret_x(&app) - item_x).abs() < 0.5);
    press_live_enter(&mut app);
    let height2 = laid(&app).height;

    // 右/左方向键对称经过列表内的空行，不跳过空行。
    press_arrow(&mut app, NamedKey::ArrowRight);
    assert_eq!(with_caret(&app), "- 追踪\n- 监控\n\n\n- |调试\n- 评估\n");
    press_arrow(&mut app, NamedKey::ArrowLeft);
    assert_eq!(with_caret(&app), "- 追踪\n- 监控\n\n|\n- 调试\n- 评估\n");

    // 第 3、4 次回车：每次多出一行高度，光标逐行下移。
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "- 追踪\n- 监控\n\n\n|\n- 调试\n- 评估\n");
    let y_enter3 = caret_screen_y(&app);
    let height3 = laid(&app).height;
    assert!(y_enter3 > y_enter2 + 1.0, "{y_enter2} -> {y_enter3}");
    assert!(height3 > height2 + 1.0, "{height2} -> {height3}");

    press_live_enter(&mut app);
    let y_enter4 = caret_screen_y(&app);
    assert!(y_enter4 > y_enter3 + 1.0, "{y_enter3} -> {y_enter4}");

    // 连续退格逐行收回空行，最后一条空行收回后重新合并为一个列表并回到「监控」末尾。
    for expected in [
        "- 追踪\n- 监控\n\n\n|\n- 调试\n- 评估\n",
        "- 追踪\n- 监控\n\n|\n- 调试\n- 评估\n",
        "- 追踪\n- 监控|\n- 调试\n- 评估\n",
    ] {
        press_live_backspace(&mut app);
        assert_eq!(with_caret(&app), expected);
    }

    // 再次回车两次后输入文字：成为两段列表之间的独立段落，首字左边缘与空行一致不跳动。
    press_live_enter(&mut app);
    press_live_enter(&mut app);
    let x_before_type = live_caret_x(&app);
    app.insert_typed_text("新段落".into());
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 追踪\n- 监控\n\n新段落|\n\n- 调试\n- 评估\n"
    );
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(!shown.contains("- 调试"), "{shown:?}");
    let typed_start = doc_text(&app).find("新段落").unwrap();
    let x_typed = laid(&app).caret_point(typed_start).unwrap().0;
    assert!(
        (x_typed - x_before_type).abs() < 0.5,
        "{x_before_type} -> {x_typed}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // 2. 有序列表：第 1 次回车空项光标在序号右侧，第 2 次回车后拆为两个独立列表并让下方从 1
    // 重新编号，且不露出原始 `1. `。
    let (mut app, dir) = live_doc(
        "md-list-multi-enter-ol",
        "1. 安装依赖\n2. 配置环境变量\n3. 运行验证测试\n",
    );
    put_caret(&mut app, "安装依赖", false);
    let ol_item_x = live_caret_x(&app);
    put_caret(&mut app, "安装依赖", true);
    let y_ol1 = caret_screen_y(&app);
    press_live_enter(&mut app);
    assert!((live_caret_x(&app) - ol_item_x).abs() < 0.5);
    press_live_enter(&mut app);
    assert_eq!(
        with_caret(&app),
        "1. 安装依赖\n\n|\n1. 配置环境变量\n2. 运行验证测试\n"
    );
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert_eq!(shown, "安装依赖\n配置环境变量\n运行验证测试\n");
    assert!(caret_screen_y(&app) > y_ol1 + 1.0);
    assert!(live_caret_x(&app).abs() < 0.5);
    assert_eq!(ordered_markers(&app), ["1.", "1.", "2."]);
    let _ = std::fs::remove_dir_all(&dir);

    // 3. 任务列表：第 1 次回车空项光标在勾选框右侧，第 2 次回车后后一项保持勾选框与行内代码排版。
    let (mut app, dir) = live_doc(
        "md-list-multi-enter-task",
        "- [x] 第一项\n- [ ] 悬停短横线变为 `+` 并显示左侧提示\n- [ ] 第三项\n",
    );
    put_caret(&mut app, "第一项", false);
    let task_item_x = live_caret_x(&app);
    put_caret(&mut app, "第一项", true);
    let y_task1 = caret_screen_y(&app);
    press_live_enter(&mut app);
    assert!((live_caret_x(&app) - task_item_x).abs() < 0.5);
    press_live_enter(&mut app);
    assert_eq!(
        with_caret(&app),
        "- [x] 第一项\n\n|\n- [ ] 悬停短横线变为 `+` 并显示左侧提示\n- [ ] 第三项\n"
    );
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert_eq!(shown, "第一项\n悬停短横线变为 + 并显示左侧提示\n第三项\n");
    assert!(caret_screen_y(&app) > y_task1 + 1.0);
    assert!(live_caret_x(&app).abs() < 0.5);
    let checks: Vec<bool> = laid(&app)
        .blocks
        .iter()
        .flat_map(|e| &e.block.items)
        .filter_map(|item| match item {
            winc_typeset::Item::Check { checked, .. } => Some(*checked),
            _ => None,
        })
        .collect();
    assert_eq!(checks, [true, false, false]);
    let _ = std::fs::remove_dir_all(&dir);

    // 4. 列表中的单个分隔空行：不露出下一项的原始标记。
    let (mut app, dir) = live_doc("md-list-single-blank", "- 监控\n\n- 调试\n");
    move_caret(&mut app, "\n- 调试", false);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert_eq!(shown, "监控\n\n调试\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 5. 跨顶层块边界：光标位于引用首行 `>` 时属于引用块，不跨块回退到上一段导致范围重叠。
    let (mut app, dir) = live_doc("md-cross-block-quote", "前段\n\n>\n> 引用\n");
    move_caret(&mut app, ">", true);
    let live = app.live_leaf().unwrap();
    assert_eq!(live.block, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：无序/有序列表退格清空项并移除记号后应回到行首，再按退格才删除该空行回到上一项；
/// 任务列表删除项以及松散任务列表编辑时，前一项不应重复显示 `[ ]`；连续回车两次应将列表
/// 拆为两个独立列表并让下方有序列表从 1 重新编号，退格删除空行后再合并为一个列表。
#[test]
fn list_backspace_to_line_start_task_render_and_double_enter_split_merge() {
    // 1. 有序列表回车新增项后退格（含项内空格）：先逐个删空格到记号，再退格回到行首，
    // 再退格才删空行。
    let (mut app, dir) = live_doc("md-list-bs-ol", "1. aa\n2. bb\n3. cc\n4. dd\n5. ee\n");
    put_caret(&mut app, "4. dd", true);
    press_live_backspace(&mut app);
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n3. cc\n4. |\n5. ee\n");
    // 在空项上输入空格再退格：逐个删除空格，不提前删掉列表记号。
    app.insert_typed_text(" ".into());
    app.insert_typed_text(" ".into());
    settle(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n3. cc\n4.   |\n5. ee\n");
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n3. cc\n4.  |\n5. ee\n");
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n3. cc\n4. |\n5. ee\n");
    // 在 `4. |` 上退格：移除记号并回到行首（x = 0），而不是停在缩进位置或直接删除该行。
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n3. cc\n\n|\n1. ee\n");
    assert!(
        live_caret_x(&app).abs() < 0.5,
        "退格移除列表记号后光标应回到行首: {}",
        live_caret_x(&app)
    );
    // 已到行首再退格：删除空行并合并为一个列表，序号恢复连续。
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n3. cc|\n4. ee\n");
    assert_eq!(ordered_markers(&app), ["1.", "2.", "3.", "4."]);
    let _ = std::fs::remove_dir_all(&dir);

    // 2. 无序列表：回车新增项后退格先回到行首，再退格才回到上一项末尾。
    let (mut app, dir) = live_doc("md-list-bs-ul", "- aa\n- bb\n- cc\n- ee\n");
    put_caret(&mut app, "- cc", true);
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "- aa\n- bb\n- cc\n- |\n- ee\n");
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "- aa\n- bb\n- cc\n\n|\n- ee\n");
    assert!(
        live_caret_x(&app).abs() < 0.5,
        "无序列表退格移除记号后光标应回到行首: {}",
        live_caret_x(&app)
    );
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "- aa\n- bb\n- cc|\n- ee\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 3. 任务列表：删除项与松散任务列表编辑时，前一项不应重复显示 `[ ]`。
    let (mut app, dir) = live_doc(
        "md-list-bs-task",
        "- [ ] dd\n- [ ] dd\n- [ ] gg\n- [ ] hh\n- [ ] hh\n",
    );
    put_caret(&mut app, "gg", true);
    press_live_backspace(&mut app);
    press_live_backspace(&mut app);
    assert_eq!(
        with_caret(&app),
        "- [ ] dd\n- [ ] dd\n- [ ] |\n- [ ] hh\n- [ ] hh\n"
    );
    press_live_backspace(&mut app);
    assert_eq!(
        with_caret(&app),
        "- [ ] dd\n- [ ] dd\n- |\n- [ ] hh\n- [ ] hh\n"
    );
    press_live_backspace(&mut app);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(
        !shown.contains("[ ]"),
        "任务列表删除后不应重复渲染 `[ ]`: {shown:?}"
    );
    assert!(
        live_caret_x(&app).abs() < 0.5,
        "任务列表移除 `- ` 后光标应回到行首: {}",
        live_caret_x(&app)
    );
    press_live_backspace(&mut app);
    assert_eq!(
        with_caret(&app),
        "- [ ] dd\n- [ ] dd|\n- [ ] hh\n- [ ] hh\n"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // 3b. 松散任务列表进入编辑时也不应重复渲染 `[ ]`。
    let (mut app, dir) = live_doc("md-loose-task-edit", "- [ ] dd\n\n- [ ] hh\n");
    put_caret(&mut app, "dd", true);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert_eq!(shown, "dd\nhh\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 4. 连续回车两次分割为两个独立有序列表，下方从 1 重新编号；退格删除空行后再合并为一个列表。
    let (mut app, dir) = live_doc("md-list-split-merge", "1. aa\n2. ff\n3. dd\n4. ff\n");
    put_caret(&mut app, "2. ff", true);
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. ff\n3. |\n4. dd\n5. ff\n");
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. ff\n\n|\n1. dd\n2. ff\n");
    assert_eq!(
        app.preview.markdown.parsed.as_ref().unwrap().blocks.len(),
        3,
        "连续回车两次应拆成两个独立列表夹一个空段落"
    );
    assert_eq!(ordered_markers(&app), ["1.", "2.", "1.", "2."]);
    assert!(live_caret_x(&app).abs() < 0.5);
    // 退格删除空行：重新合并为一个有序列表，下方序号恢复为 3、4。
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. ff|\n3. dd\n4. ff\n");
    assert_eq!(
        app.preview.markdown.parsed.as_ref().unwrap().blocks.len(),
        1,
        "退格删除空行后应合并为一个列表"
    );
    assert_eq!(ordered_markers(&app), ["1.", "2.", "3.", "4."]);
    // 撤销一步回到拆分状态。
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. ff\n\n|\n1. dd\n2. ff\n");
    assert_eq!(ordered_markers(&app), ["1.", "2.", "1.", "2."]);
    // 继续回车再多一条空行：先删掉一条空行仍保持两个独立列表，再删最后一条空行才合并。
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. ff\n\n\n|\n1. dd\n2. ff\n");
    assert_eq!(ordered_markers(&app), ["1.", "2.", "1.", "2."]);
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. ff\n\n|\n1. dd\n2. ff\n");
    assert_eq!(ordered_markers(&app), ["1.", "2.", "1.", "2."]);
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. ff|\n3. dd\n4. ff\n");
    assert_eq!(ordered_markers(&app), ["1.", "2.", "3.", "4."]);
    let _ = std::fs::remove_dir_all(&dir);

    // 5. 列表末尾（下方有其他块）回车新增项后退格：回到行首且不多留空块，再退格回到末项。
    let (mut app, dir) = live_doc("md-list-bs-end", "1. aa\n2. bb\n\n后文\n");
    put_caret(&mut app, "2. bb", true);
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n3. |\n\n后文\n");
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb\n\n|\n后文\n");
    assert!(live_caret_x(&app).abs() < 0.5);
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. aa\n2. bb|\n\n后文\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 6. 有序任务列表（含任务框后多余空格）与松散有序列表连按两次回车：均应拆分并让下方从 1
    // 重新编号，撤销后恢复单点光标而非跨行选区，一次退格合并。
    let (mut app, dir) = live_doc("md-ordered-task-split", "1. [ ] a\n2. [ ] b\n3. [ ] c\n");
    put_caret(&mut app, "2. [ ] b", true);
    press_live_enter(&mut app);
    app.insert_typed_text(" ".into());
    settle(&mut app);
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "1. [ ] a\n2. [ ] b\n\n|\n1. [ ] c\n");
    app.run(Command::Undo);
    settle(&mut app);
    assert!(
        app.editor.active().unwrap().selection.is_empty(),
        "撤销拆分后应恢复单点光标而非跨行选区"
    );
    assert_eq!(
        with_caret(&app),
        "1. [ ] a\n2. [ ] b\n3. [ ]  |\n4. [ ] c\n"
    );
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "1. [ ] a\n2. [ ] b\n\n|\n1. [ ] c\n");
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. [ ] a\n2. [ ] b|\n3. [ ] c\n");
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app, dir) = live_doc("md-loose-ol-split", "1. a\n\n2. b\n");
    put_caret(&mut app, "1. a", true);
    press_live_enter(&mut app);
    press_live_enter(&mut app);
    assert_eq!(with_caret(&app), "1. a\n\n|\n1. b\n");
    press_live_backspace(&mut app);
    assert_eq!(with_caret(&app), "1. a|\n2. b\n");
    let _ = std::fs::remove_dir_all(&dir);
}
