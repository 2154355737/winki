//! Markdown 预览段落边界与补行记录的回归测试。

use super::*;

/// 回归：段落末尾回车，下一行是标题时，新的一段在标题之前另起，光标停在空段落上，标题
/// 仍按排版显示；输入的文字成为独立的段落，标题不被破坏。
#[test]
fn enter_before_a_heading_starts_a_new_paragraph() {
    use winit::event::Ime;
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc(
        "md-live-enter-heading",
        "段落一\n\n测试\n### 功能特性\n\n正文\n",
    );
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "段落一\n\n测试\n\n\n### 功能特性\n\n正文\n");
    // 光标停在新的一段上，标题仍在下一行、按排版显示，不露出原文的标题标记。
    assert_eq!(
        with_caret(&app),
        "段落一\n\n测试\n\n|\n### 功能特性\n\n正文\n"
    );
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(!shown.contains("###"), "{shown}");

    // 输入法提交的文字成为标题之前的独立段落，与标题之间补上一个空行。
    app.on_ime(Ime::Commit("厕所".into()));
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "段落一\n\n测试\n\n厕所\n\n### 功能特性\n\n正文\n"
    );
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(shown.contains("厕所") && !shown.contains("###"), "{shown}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在两个段落之间按回车后输入的文字另起一段，不与下一段连成一段。
#[test]
fn typing_between_paragraphs_keeps_them_apart() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc(
        "md-live-enter-between",
        "甲\n\n测试\n\n测试\n\n### 功能特性\n",
    );
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "甲\n\n测试\n\n|\n测试\n\n### 功能特性\n");

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "甲\n\n测试\n\n厕所\n\n测试\n\n### 功能特性\n"
    );
    // 预览中「厕所」是独立的一段，不与下一段「测试」连成一段。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let typed = laid
        .blocks
        .iter()
        .find(|b| b.block.text.contains("厕所"))
        .unwrap();
    assert!(!typed.block.text.contains("测试"), "{:?}", typed.block.text);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 光标停在两个段落之间唯一的空行上时，输入的文字前后各补一个空行，成为独立的一段。
#[test]
fn typing_on_the_only_blank_line_starts_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-blank-line", "甲\n\n乙\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 代码块中的空行是内容的一部分：在空行上输入时不补空行，代码块不被拆开。
#[test]
fn typing_on_a_blank_line_in_code_keeps_it_in_code() {
    let fence = "\u{60}\u{60}\u{60}";
    let text = format!("{fence}\n甲\n\n乙\n{fence}\n");
    let (mut app, dir) = live_doc("md-live-code-blank", &text);
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("x".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), format!("{fence}\n甲\nx\n乙\n{fence}\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 补上的空行并入文字的撤销单元：撤销一次回到输入之前，不留孤立的空行。
#[test]
fn undo_removes_the_typed_paragraph_and_its_blank_lines_together() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-undo-enter", "甲\n\n测试\n\n测试\n\n### 功能特性\n");
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    let entered = doc_text(&app);

    // 逐字键入：补上的空行与两次键入在同一个撤销单元中，撤销一次即回到输入之前。
    app.insert_typed_text("厕".into());
    app.insert_typed_text("所".into());
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "甲\n\n测试\n\n厕所\n\n测试\n\n### 功能特性\n"
    );
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), entered);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 只在文字之前补行（文末的空行）时，连续键入的撤销粒度不变：撤销一次回到输入之前。
#[test]
fn undo_removes_a_leading_gap_with_the_typed_text() {
    let (mut app, dir) = live_doc("md-live-undo-leading", "甲\n\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕".into());
    app.insert_typed_text("所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：段落末尾回车，下一行是列表时同样另起一段，列表的记号不被破坏。
#[test]
fn enter_before_a_list_starts_a_new_paragraph() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-enter-list", "甲\n\n测试\n- 一\n- 二\n");
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "甲\n\n测试\n\n|\n- 一\n- 二\n");

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n测试\n\n厕所\n\n- 一\n- 二\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在 `---` 之前的空行上输入文字时，文字成为独立的段落，`---` 仍是分隔线，不被当成
/// 上一段的 Setext 标题的下划线。
#[test]
fn typing_before_a_setext_underline_keeps_it_a_rule() {
    let (mut app, dir) = live_doc("md-live-setext", "甲\n\n\n---\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n---\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在 `2. 项` 之前的空行上输入文字时，文字与这一项之间补上空行，不与它并成一段。
#[test]
fn typing_before_a_numbered_line_keeps_it_apart() {
    let (mut app, dir) = live_doc("md-live-numbered", "甲\n\n\n2. 项\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n2. 项\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在自动链接之前的空行上输入文字时，文字成为独立的段落，自动链接不被并进这一段。
#[test]
fn typing_before_an_autolink_keeps_it_apart() {
    let (mut app, dir) = live_doc("md-live-autolink", "甲\n\n\n<https://example.com>\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n<https://example.com>\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 文末的空行上输入文字时，在上一段之下补一个空行，新字不与它并成一段。
#[test]
fn typing_on_a_trailing_blank_line_adds_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-trailing-blank", "甲\n\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：⇧ 回车在段内换行后输入的文字仍在这一段里，不被补成新的段落。
#[test]
fn shift_enter_then_typing_stays_in_the_paragraph() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc("md-live-soft-break", "甲\n乙\n");
    put_caret(&mut app, "甲", true);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");

    app.insert_typed_text("丙".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n丙\n乙\n");
    // 「甲」「丙」「乙」是同一段里的紧行，中间不多出段距。
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(shown.contains("甲\n丙\n乙"), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 先输入空格时，空格落在补行之后的行内，后续文字仍与下一段分开。
#[test]
fn typing_a_space_first_still_keeps_the_paragraph_apart() {
    let (mut app, dir) = live_doc("md-live-space-first", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text(" ".into());
    settle(&mut app);
    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n 厕所\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 补行只属于键入：程序化插入（粘贴等）走 [`App::run`]，不补空行。
#[test]
fn programmatic_insertion_does_not_add_paragraph_gaps() {
    let (mut app, dir) = live_doc("md-live-programmatic", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);

    app.run(Command::Insert("厕所".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 光标停在含空格的空白行上时，已有的空格保留，输入的文字仍成为独立的段落。
#[test]
fn typing_on_a_whitespace_blank_line_starts_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-spaces", "甲\n   \n乙\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所   \n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// CRLF 文档中补行使用文档的行尾风格，光标也按两个字符修正。
#[test]
fn typing_on_a_blank_line_in_a_crlf_document() {
    let (mut app, dir) = live_doc("md-live-crlf", "甲\r\n\r\n\r\n乙\r\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\r\n\r\n厕所\r\n\r\n乙\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在新增的空段落上只输入空格时不补段间空行，预览仍只有一个空段落。
#[test]
fn typing_a_space_on_a_blank_line_keeps_one_empty_paragraph() {
    let (mut app, dir) = live_doc("md-live-space-only", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text(" ".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n \n乙\n");
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let empty = laid
        .blocks
        .iter()
        .filter(|b| b.block.text.trim().is_empty())
        .count();
    assert_eq!(
        empty,
        1,
        "{:?}",
        laid.blocks
            .iter()
            .map(|b| &*b.block.text)
            .collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：输入文字后退格删到空行，当时补上的空行一并收回，回到回车后的一个空段落。
#[test]
fn deleting_a_new_paragraph_removes_its_blank_line() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-delete-new", "甲\n\n测试\n\n测试\n\n乙\n");
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    let entered = doc_text(&app);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n测试\n\n厕所\n\n测试\n\n乙\n");
    for _ in 0..2 {
        press_backspace(&mut app);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), entered);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let empty = laid
        .blocks
        .iter()
        .filter(|b| b.block.text.trim().is_empty())
        .count();
    assert_eq!(
        empty,
        1,
        "{:?}",
        laid.blocks
            .iter()
            .map(|b| &*b.block.text)
            .collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：两个段落只有一个空行时，输入文字再删空，前后补上的空行都收回，恢复原来的单个空行。
#[test]
fn deleting_a_paragraph_between_blocks_restores_the_original() {
    let (mut app, dir) = live_doc("md-live-delete-between", "甲\n\n乙\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n乙\n");
    for _ in 0..2 {
        press_backspace(&mut app);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：空段落里的空格按普通文字逐个删除，空格删完后按退格才删除空段落。
#[test]
fn backspace_removes_the_space_before_removing_the_paragraph() {
    let (mut app, dir) = live_doc("md-live-backspace-space", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text(" ".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n \n乙\n");

    // 先删空格，空段落仍然在。
    press_backspace(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n\n乙\n");

    // 没有空格时，退格才删除这个空段落。
    press_backspace(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：连续新建两段并逐段删空后，不应留下多出的空段落。
#[test]
fn deleting_two_new_paragraphs_leaves_the_original() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-two-paragraphs", "前文\n\n## 标题\n");
    put_caret(&mut app, "前文", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    app.insert_typed_text("ab".into());
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    app.insert_typed_text("cd".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "前文\n\nab\n\ncd\n\n## 标题\n");

    for _ in 0..6 {
        press_backspace(&mut app);
        settle(&mut app);
    }
    assert_eq!(doc_text(&app), "前文\n\n## 标题\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：从第一段开始向下连续删空三段新段落，也不应留下空段落。
#[test]
fn deleting_three_new_paragraphs_from_the_top_leaves_the_original() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc(
        "md-live-three-top",
        "前文\n\n## 测试\n\n测试\n\n测试\n\n测试\n",
    );
    put_caret(&mut app, "## 测试\n\n测试", true);
    for text in ["ab", "cd", "ef"] {
        assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
        settle(&mut app);
        app.insert_typed_text(text.into());
        settle(&mut app);
    }
    assert_eq!(
        doc_text(&app),
        "前文\n\n## 测试\n\n测试\n\nab\n\ncd\n\nef\n\n测试\n\n测试\n"
    );

    // 从第一段开始向下逐段删空。
    for text in ["ab", "cd", "ef"] {
        put_caret(&mut app, text, true);
        press_backspace(&mut app);
        press_backspace(&mut app);
        settle(&mut app);
        press_backspace(&mut app);
        settle(&mut app);
    }
    assert_eq!(doc_text(&app), "前文\n\n## 测试\n\n测试\n\n测试\n\n测试\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：反复新建三段再自上而下删空，每一轮都应恢复原文。
#[test]
fn repeated_new_paragraph_deletion_keeps_the_original() {
    use winit::keyboard::{Key, NamedKey};

    let original = "前文\n\n## 测试\n\n测试\n\n测试\n\n测试\n";
    let (mut app, dir) = live_doc("md-live-repeat", original);
    for _ in 0..3 {
        put_caret(&mut app, "## 测试\n\n测试", true);
        for text in ["ab", "cd", "ef"] {
            assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
            settle(&mut app);
            app.insert_typed_text(text.into());
            settle(&mut app);
        }
        for text in ["ab", "cd", "ef"] {
            put_caret(&mut app, text, true);
            press_backspace(&mut app);
            press_backspace(&mut app);
            settle(&mut app);
            press_backspace(&mut app);
            settle(&mut app);
        }
        assert_eq!(doc_text(&app), original);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：逐段删除已有段落（不涉及补行记录）时，每次都应只去掉一个空行。
#[test]
fn deleting_existing_paragraphs_repeatedly_keeps_one_blank_line() {
    let (mut app, dir) = live_doc(
        "md-live-existing-repeat",
        "前文\n\n## 测试\n\n测试\n\n测试\n\n测试\n\n测试\n",
    );
    for _ in 0..3 {
        put_caret(&mut app, "## 测试\n\n测试\n\n测试", true);
        press_backspace(&mut app);
        press_backspace(&mut app);
        settle(&mut app);
        press_backspace(&mut app);
        settle(&mut app);
    }
    assert_eq!(doc_text(&app), "前文\n\n## 测试\n\n测试\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：先后删空两段、先删后一段的段落行，再删前一段时仍应只留一个空行。
#[test]
fn removing_two_pending_empty_paragraphs_keeps_spacing() {
    let (mut app, dir) = live_doc(
        "md-live-two-pending",
        "前文\n\n## 测试\n\n测试\n\n测试\n\n测试\n\n测试\n",
    );
    // 删空第 2 段。
    put_caret_at_line_end(&mut app, 6);
    press_backspace(&mut app);
    press_backspace(&mut app);
    settle(&mut app);
    // 删空第 3 段。
    put_caret_at_line_end(&mut app, 8);
    press_backspace(&mut app);
    press_backspace(&mut app);
    settle(&mut app);
    // 先删第 3 段的空行，再删第 2 段的空行。
    put_caret_at_line_end(&mut app, 8);
    press_backspace(&mut app);
    settle(&mut app);
    put_caret_at_line_end(&mut app, 6);
    press_backspace(&mut app);
    settle(&mut app);
    assert_eq!(doc_text(&app), "前文\n\n## 测试\n\n测试\n\n测试\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在连续多个空行中的第一条上输入时，新字也要成为独立段落。
#[test]
fn typing_on_the_first_blank_of_a_run_starts_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-first-blank", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("新".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n新\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：撤销 ⇧ 回车后清掉段内换行状态，随后在空行输入仍是独立段落。
#[test]
fn undoing_a_soft_break_clears_the_soft_break_state() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc("md-live-soft-undo", "甲\n\n乙\n");
    put_caret(&mut app, "甲", true);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);

    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert!(app.preview.markdown.soft_break.is_none());
    put_caret_at_line(&mut app, 1);
    app.insert_typed_text("丙".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n丙\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在输入过的段落行首回车，补行记录跟着这一行一起下移。
#[test]
fn enter_at_the_start_of_a_typed_paragraph_moves_its_gap_record() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-line-start", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);
    app.insert_typed_text("新".into());
    settle(&mut app);
    let line_of = |app: &App, needle: &str| {
        let text = doc_text(app);
        let byte = text.find(needle).unwrap();
        let doc = app.editor.active().unwrap();
        let rope = doc.text().rope().unwrap();
        rope.char_to_line(rope.byte_to_char(byte))
    };
    let before = app.preview.markdown.typed_gap_lines()[0];
    assert_eq!(before, line_of(&app, "新"));

    put_caret(&mut app, "新", false);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(app.preview.markdown.typed_gap_lines()[0], before + 1);
    assert_eq!(
        app.preview.markdown.typed_gap_lines()[0],
        line_of(&app, "新")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：段内换行后在行首退格取消它，段内换行状态也应清掉。
#[test]
fn backspacing_the_soft_break_line_clears_the_soft_break_state() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc("md-live-soft-back", "甲\n\n乙\n");
    put_caret(&mut app, "甲", true);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);

    press_backspace(&mut app);
    settle(&mut app);
    assert!(app.preview.markdown.soft_break.is_none());
    put_caret_at_line(&mut app, 1);
    app.insert_typed_text("新".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n新\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：撤销无关编辑时不应丢掉其他段落的补行记录。
#[test]
fn undo_of_an_unrelated_edit_keeps_typed_gap_records() {
    let (mut app, dir) = live_doc("md-live-undo-gaps", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);
    app.insert_typed_text("新".into());
    settle(&mut app);
    let lines = app.preview.markdown.typed_gap_lines();
    assert_eq!(lines.len(), 1);

    put_caret(&mut app, "甲", true);
    app.insert_typed_text("x".into());
    settle(&mut app);
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(app.preview.markdown.typed_gap_lines(), lines);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：隐藏再显示同一文档的预览时保留补行记录，切换到别的文档时清掉。
#[test]
fn hiding_and_showing_the_same_preview_keeps_typed_gap_records() {
    let (mut app, dir) = live_doc("md-live-reset", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);
    app.insert_typed_text("新".into());
    settle(&mut app);
    let lines = app.preview.markdown.typed_gap_lines();
    assert_eq!(lines.len(), 1);

    let id = app.editor.active().unwrap().id;
    app.preview.markdown.reset_for_test(None);
    app.preview.markdown.reset_for_test(Some(id));
    assert_eq!(app.preview.markdown.typed_gap_lines(), lines);

    app.preview
        .markdown
        .reset_for_test(Some(winc_editor::DocumentId(9999)));
    assert!(app.preview.markdown.typed_gap_lines().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
