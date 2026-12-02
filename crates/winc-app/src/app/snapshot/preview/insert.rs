//! Markdown 预览中插入块按钮的测试：悬停把手显示上下插入提示与目标块高亮、悬停按钮切换为
//! 加号与工具提示、点击在上方或下方插入新块并定位光标（不多渲染空行、不残留把手），以及
//! 紧凑列表项防抢占、折叠章节边界、分栏模式和一次撤销恢复。

use super::*;
use crate::app::Hover;
use crate::app::preview::markdown::drag::{Element, GutterHover, InsertSide, can_insert};

/// 打开测试文档并开启块操作把手。
fn insert_doc(name: &str, text: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("INSERT.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, dark);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.config.markdown_drag = Some(true);
    app.pointer.cursor_inside = true;
    settle(&mut app);
    (app, dir)
}

/// 返回第 `block` 块在屏幕上的正文位置。
fn block_point(app: &App, block: usize) -> (f32, f32) {
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[block];
    let height = laid.blocks[block].block.height;
    (laid.left + 30.0, top + height / 2.0)
}

/// 返回单元拖动把手的中心（窗口坐标）。
fn handle_center(app: &App, element: Element) -> (f32, f32) {
    let rect = app
        .preview
        .markdown
        .handle_rect(app, element)
        .expect("应显示拖动把手");
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 返回单元上方或下方插入按钮的中心（窗口坐标）。
fn insert_center(app: &App, element: Element, side: InsertSide) -> (f32, f32) {
    let rect = app
        .preview
        .markdown
        .insert_rect(app, element, side)
        .expect("应有插入块按钮");
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 把鼠标移到单元的拖动把手上并绘制。
fn hover_handle(app: &mut App, element: Element) -> (f32, f32) {
    let (bx, by) = block_point(app, element.block());
    app.on_mouse_move(bx, by);
    paint(app);
    let (hx, hy) = handle_center(app, element);
    app.on_mouse_move(hx, hy);
    paint(app);
    (hx, hy)
}

#[test]
fn hovering_handle_and_insert_buttons_updates_hover_cursor_and_tooltip() {
    let sample = "# 1、LangSmith概述\n\n## 1.1 什么是LangSmith?\n\nLangSmith 是 LangChain 生态系统中专门用于 LLM 应用调试、监控、评估和管理的平台。\n\n- 追踪 (tracing)\n- 监控 (monitoring)\n";
    let (mut app, dir) = insert_doc("md-insert-hover", sample, true);

    // 悬停正文：只显示把手，不进入左侧操作列悬停状态。
    let (bx, by) = block_point(&app, 2);
    app.on_mouse_move(bx, by);
    paint(&mut app);
    assert_eq!(app.preview.markdown.drag.hover, Some(Element::Block(2)));
    assert_eq!(app.preview.markdown.drag.gutter, None);

    // 移到把手上：请求重绘，光标为 Grab，把手上方和下方各有插入按钮。
    let (hx, hy) = handle_center(&app, Element::Block(2));
    app.clear_frame_dirty();
    app.on_mouse_move(hx, hy);
    assert!(app.frame_dirty(), "移入把手应重绘以显示高亮与上下插入提示");
    assert_eq!(app.preview.markdown.drag.gutter, Some(GutterHover::Handle));
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Grab);
    paint(&mut app);

    // 移到下方插入按钮：保持悬停在原块上，光标变为 Pointer，并显示「下方插入块」提示。
    let (dx, dy) = insert_center(&app, Element::Block(2), InsertSide::Below);
    app.on_mouse_move(dx, dy);
    assert_eq!(app.preview.markdown.drag.hover, Some(Element::Block(2)));
    assert_eq!(
        app.preview.markdown.drag.gutter,
        Some(GutterHover::Insert(InsertSide::Below))
    );
    assert_eq!(
        app.pointer.hover,
        Hover::MarkdownInsert(Element::Block(2), InsertSide::Below)
    );
    assert!(app.pointer.hover.has_tooltip());
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Pointer);
    app.overlays.tooltip.since = Some(
        std::time::Instant::now()
            - crate::theme::TOOLTIP_DELAY
            - crate::app::animation::TOOLTIP_FADE,
    );
    app.overlays.tooltip.shown = true;
    paint(&mut app);
    let (_, below_label, below_place) = app
        .overlays
        .tooltip
        .last
        .borrow()
        .clone()
        .expect("应绘制下方插入块提示");
    assert_eq!(below_label, winc_i18n::t!("preview-markdown-insert-below"));
    assert_eq!(below_place, crate::app::animation::TipPlace::Beside);

    // 移到上方插入按钮：保持悬停在原块上，并显示「上方插入块」提示。
    let (ux, uy) = insert_center(&app, Element::Block(2), InsertSide::Above);
    app.on_mouse_move(ux, uy);
    assert_eq!(app.preview.markdown.drag.hover, Some(Element::Block(2)));
    assert_eq!(
        app.preview.markdown.drag.gutter,
        Some(GutterHover::Insert(InsertSide::Above))
    );
    assert_eq!(
        app.pointer.hover,
        Hover::MarkdownInsert(Element::Block(2), InsertSide::Above)
    );
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Pointer);
    app.overlays.tooltip.since = Some(
        std::time::Instant::now()
            - crate::theme::TOOLTIP_DELAY
            - crate::app::animation::TOOLTIP_FADE,
    );
    app.overlays.tooltip.shown = true;
    paint(&mut app);
    let (_, above_label, above_place) = app
        .overlays
        .tooltip
        .last
        .borrow()
        .clone()
        .expect("应绘制上方插入块提示");
    assert_eq!(above_label, winc_i18n::t!("preview-markdown-insert-above"));
    assert_eq!(above_place, crate::app::animation::TipPlace::Beside);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicking_insert_above_keeps_single_empty_line_hides_handle_and_undoes_cleanly() {
    let (mut app, dir) = insert_doc("md-insert-blocks", "## 标题\n\n第一段\n\n第二段\n", false);

    // 在「第一段」上方插入块：屏幕上只多出一行带光标空块，且把手不残留。
    hover_handle(&mut app, Element::Block(1));
    let above = insert_center(&app, Element::Block(1), InsertSide::Above);
    app.on_mouse_move(above.0, above.1);
    super::click(&mut app, above);
    settle(&mut app);
    assert_eq!(with_caret(&app), "## 标题\n\n|\n第一段\n\n第二段\n");
    assert!(app.live_caret_shown(), "点击后应进入实时编辑并显示光标");
    assert_eq!(app.preview.markdown.drag.hover, None);
    assert_eq!(app.preview.markdown.drag.gutter, None);
    assert_eq!(
        app.preview.markdown.element_at(&app, above.0, above.1),
        None,
        "点击插入后指针未移动前不应把把手跳到上方块残留"
    );

    // 记录「第一段」此刻的纵坐标，输入文字后「第一段」位置不应跳动。
    let before_typing_top = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let idx = laid
            .blocks
            .iter()
            .position(|b| b.block.text.contains("第一段"))
            .unwrap();
        laid.tops[idx]
    };
    app.insert_typed_text("新段落".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "## 标题\n\n新段落\n\n第一段\n\n第二段\n");
    let after_typing_top = {
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let idx = laid
            .blocks
            .iter()
            .position(|b| b.block.text.contains("第一段"))
            .unwrap();
        laid.tops[idx]
    };
    assert!(
        (before_typing_top - after_typing_top).abs() < 0.5,
        "输入首个字时下方块不应跳动：{before_typing_top} vs {after_typing_top}"
    );

    // 撤销输入、再撤销插入，恢复原文。
    app.run(Command::Undo);
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "## 标题\n\n第一段\n\n第二段\n");

    // 鼠标移到最后一块「第二段」后可恢复悬停并在下方插入块。
    hover_handle(&mut app, Element::Block(2));
    let below = insert_center(&app, Element::Block(2), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    super::click(&mut app, below);
    settle(&mut app);
    assert_eq!(with_caret(&app), "## 标题\n\n第一段\n\n第二段\n\n|");

    app.insert_typed_text("尾段".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "## 标题\n\n第一段\n\n第二段\n\n尾段");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 在可编辑预览中按下退格键或向前删除键：预览未处理时交给编辑区，随后等待排版。
fn press_edit_key(app: &mut App, key: winit::keyboard::NamedKey) {
    use winit::keyboard::{Key, NamedKey};
    let k = Key::Named(key);
    if !app.markdown_key(&k, false) {
        match key {
            NamedKey::Backspace => app.run(Command::Backspace { word: false }),
            NamedKey::Delete => app.run(Command::Delete { word: false }),
            _ => panic!("未处理按键 {key:?}"),
        }
    }
    settle(app);
}

#[test]
fn backspace_after_inserting_block_leaves_no_extra_empty_blocks() {
    use winit::keyboard::NamedKey;

    let (mut app, dir) = insert_doc("md-insert-backspace", "前文\n\n测试\n", false);

    // 1. 插入新块后不输入直接退格：立刻回到前文末尾，不残留多余空块。
    hover_handle(&mut app, Element::Block(0));
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    super::click(&mut app, below);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");
    press_edit_key(&mut app, NamedKey::Backspace);
    assert_eq!(with_caret(&app), "前文|\n\n测试\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        2
    );

    // 2. 插入新块后输入文字，再逐字退格删空并退回前文：全过程不多出空块。
    hover_handle(&mut app, Element::Block(0));
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    super::click(&mut app, below);
    settle(&mut app);
    app.insert_typed_text("测".into());
    app.insert_typed_text("试".into());
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n测试|\n\n测试\n");
    press_edit_key(&mut app, NamedKey::Backspace);
    assert_eq!(with_caret(&app), "前文\n\n测|\n\n测试\n");
    press_edit_key(&mut app, NamedKey::Backspace);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        3,
        "删空中间段落后应仍只有一个空段落占位"
    );
    press_edit_key(&mut app, NamedKey::Backspace);
    assert_eq!(with_caret(&app), "前文|\n\n测试\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        2,
        "继续退格删除空块后不应残留多余空块"
    );

    // 3. 插入新块后输入多个空格再逐次退格：每次只删一个空格，删到行首前不删除该块，
    // 删完所有空格后再退格才删除该空块。
    hover_handle(&mut app, Element::Block(0));
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    super::click(&mut app, below);
    settle(&mut app);
    for _ in 0..5 {
        app.insert_typed_text(" ".into());
    }
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n     |\n测试\n");
    for left in (0..5).rev() {
        press_edit_key(&mut app, NamedKey::Backspace);
        let spaces = " ".repeat(left);
        assert_eq!(
            with_caret(&app),
            format!("前文\n\n{spaces}|\n测试\n"),
            "退格应逐个删除空格，剩余 {left} 个空格时不应提前删除空块"
        );
        assert_eq!(
            app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
            3
        );
    }
    press_edit_key(&mut app, NamedKey::Backspace);
    assert_eq!(with_caret(&app), "前文|\n\n测试\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        2
    );

    // 4. 在首块上方插入新块后输入多个空格逐个退格，再向前删除：均不提前删块也不残留空块。
    hover_handle(&mut app, Element::Block(0));
    let above = insert_center(&app, Element::Block(0), InsertSide::Above);
    app.on_mouse_move(above.0, above.1);
    super::click(&mut app, above);
    settle(&mut app);
    assert_eq!(with_caret(&app), "|\n前文\n\n测试\n");
    for _ in 0..3 {
        app.insert_typed_text(" ".into());
    }
    settle(&mut app);
    for left in (0..3).rev() {
        press_edit_key(&mut app, NamedKey::Backspace);
        assert_eq!(
            with_caret(&app),
            format!("{}|\n前文\n\n测试\n", " ".repeat(left))
        );
    }
    press_edit_key(&mut app, NamedKey::Delete);
    assert_eq!(with_caret(&app), "|前文\n\n测试\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        2
    );

    // 5. 模拟大文档后台解析尚未同步（超过内联解析预算）：空块多空格退格仍逐格删除。
    hover_handle(&mut app, Element::Block(0));
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    super::click(&mut app, below);
    settle(&mut app);
    app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
    for _ in 0..3 {
        app.insert_typed_text(" ".into());
    }
    assert!(app.markdown_key(&winit::keyboard::Key::Named(NamedKey::Backspace), false));
    assert_eq!(with_caret(&app), "前文\n\n  |\n测试\n");
    app.preview.markdown.cost = None;
    settle(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn crlf_insert_and_backspace_preserve_line_endings_without_extra_blocks() {
    use winit::keyboard::NamedKey;

    let (mut app, dir) = insert_doc("md-insert-crlf", "前文\r\n\r\n测试\r\n", false);
    hover_handle(&mut app, Element::Block(0));
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    super::click(&mut app, below);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\r\n\r\n|\r\n测试\r\n");

    press_edit_key(&mut app, NamedKey::Backspace);
    assert_eq!(with_caret(&app), "前文|\r\n\r\n测试\r\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        2
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn paste_and_writing_commands_on_inserted_block_stay_apart_from_next_block() {
    let (mut app, dir) = insert_doc("md-insert-paste-format", "前文\n\n测试\n", false);

    // 1. 插入新块后直接粘贴文本：自动与下一块隔开，且一次撤销连同补行恢复。
    hover_handle(&mut app, Element::Block(0));
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    super::click(&mut app, below);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");

    app.paste_text_as("粘贴内容".into(), true);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n粘贴内容|\n\n测试\n");
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");

    // 2. 插入新块后直接插入链接或代码块：均自动与下一块隔开，不粘连。
    app.markdown_link(false);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n[|]()\n\n测试\n");
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");

    app.markdown_fenced("```");
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n```|\n\n```\n\n测试\n");
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");

    // 3. 插入新块后直接触发行内格式（如加粗 ⌘B）：自动补齐分隔空行，不与下一块粘连，
    // 且一次撤销即可恢复。
    app.live_format("**");
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n**|**\n\n测试\n");
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scrolling_markdown_refreshes_drag_hover_gutter_and_tooltip() {
    let mut text = String::new();
    for i in 1..=30 {
        text.push_str(&format!(
            "第 {i} 段正文内容用于验证滚动后悬停状态实时更新。\n\n"
        ));
    }
    let (mut app, dir) = insert_doc("md-insert-scroll-hover", &text, false);

    // 悬停到第 1 块的下方插入按钮上，确认高亮与提示处于激活状态。
    hover_handle(&mut app, Element::Block(1));
    let below = insert_center(&app, Element::Block(1), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    assert_eq!(app.preview.markdown.drag.hover, Some(Element::Block(1)));
    assert_eq!(
        app.preview.markdown.drag.gutter,
        Some(GutterHover::Insert(InsertSide::Below))
    );
    assert_eq!(
        app.pointer.hover,
        Hover::MarkdownInsert(Element::Block(1), InsertSide::Below)
    );

    // 鼠标不动直接向下滚动：悬停状态应刷新，高亮和插入按钮不再粘在滚走的旧块上。
    app.scroll_markdown_to(240.0);
    assert_ne!(
        app.preview.markdown.drag.hover,
        Some(Element::Block(1)),
        "滚动后悬停块不应停留在已滚走的旧块上"
    );
    assert_ne!(
        app.pointer.hover,
        Hover::MarkdownInsert(Element::Block(1), InsertSide::Below),
        "滚动后旧块的插入按钮提示不应残留"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tight_list_items_avoid_invisible_hijack_and_stay_anchored_from_handle() {
    let (mut app, dir) = insert_doc("md-insert-list", "1. 甲\n2. 乙\n3. 丙\n", false);
    let item0 = Element::Item { block: 0, item: 0 };
    let item1 = Element::Item { block: 0, item: 1 };

    // 仅悬停第一项正文（尚未经过第一项把手）时，斜向移到第二项把手应直接命中第二项把手，
    // 不会被第一项不可见的下方插入按钮截获。
    let laid_left = app.preview.markdown.layout.as_ref().unwrap().left;
    let (_, h0y) = handle_center(&app, item0);
    app.on_mouse_move(laid_left + 30.0, h0y);
    paint(&mut app);
    assert_eq!(app.preview.markdown.drag.hover, Some(item0));
    assert_eq!(app.preview.markdown.drag.gutter, None);
    let (h1x, h1y) = handle_center(&app, item1);
    app.on_mouse_move(h1x, h1y);
    assert_eq!(app.preview.markdown.drag.hover, Some(item1));
    assert_eq!(app.preview.markdown.drag.gutter, Some(GutterHover::Handle));
    assert_eq!(app.markdown_insert_at(h1x, h1y), None);

    // 经过第一项把手再下移到下方插入按钮：保持锁定第一项并顺延后续项编号。
    hover_handle(&mut app, item0);
    let below = insert_center(&app, item0, InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    assert_eq!(
        app.pointer.hover,
        Hover::MarkdownInsert(item0, InsertSide::Below)
    );
    super::click(&mut app, below);
    settle(&mut app);
    assert_eq!(with_caret(&app), "1. 甲\n2. |\n3. 乙\n4. 丙\n");

    app.run(Command::Insert("插入项".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 甲\n2. 插入项\n3. 乙\n4. 丙\n");

    // 撤销输入和插入。
    app.run(Command::Undo);
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 甲\n2. 乙\n3. 丙\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn heading_after_folded_section_disallows_insert_above() {
    let (mut app, dir) = insert_doc(
        "md-insert-fold",
        "# 一节\n\n内容\n\n# 二节\n\n下文\n",
        false,
    );
    let key = app.preview.markdown.layout.as_ref().unwrap().sections[0]
        .as_ref()
        .unwrap()
        .key
        .clone();
    let doc_id = app.editor.active().unwrap().id;
    app.preview
        .markdown
        .folds
        .entry(doc_id)
        .or_default()
        .insert(key);
    app.preview.markdown.refold = true;
    settle(&mut app);

    // 「# 二节」是第 2 个顶层块，位于已折叠的一节之后：上方不可插入，下方仍可插入。
    let next_heading = Element::Block(2);
    assert!(!can_insert(&app, next_heading, InsertSide::Above));
    assert_eq!(
        app.preview
            .markdown
            .insert_rect(&app, next_heading, InsertSide::Above),
        None
    );
    assert!(can_insert(&app, next_heading, InsertSide::Below));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn insert_buttons_work_in_split_mode_and_hide_while_dragging() {
    let (mut app, dir) = insert_doc("md-insert-split", "甲\n\n乙\n", false);
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    // 此前在分栏右侧预览里点过：点击插入按钮后应把焦点交还左侧源码编辑区。
    app.preview.markdown.focused = true;

    hover_handle(&mut app, Element::Block(1));
    let above = insert_center(&app, Element::Block(1), InsertSide::Above);
    app.on_mouse_move(above.0, above.1);
    assert_eq!(
        app.pointer.hover,
        Hover::MarkdownInsert(Element::Block(1), InsertSide::Above)
    );
    super::click(&mut app, above);
    settle(&mut app);
    assert_eq!(with_caret(&app), "甲\n\n|\n\n乙\n");
    assert!(
        !app.preview.markdown.focused,
        "分栏模式点击插入后焦点应回到左侧源码编辑区，不应滞留预览"
    );

    // 拖动块期间不命中插入按钮。
    app.run(Command::Undo);
    settle(&mut app);
    let (hx, hy) = hover_handle(&mut app, Element::Block(0));
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    assert_eq!(app.markdown_insert_at(below.0, below.1), None);
    app.on_mouse_move(hx, hy);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_insert_block_buttons() {
    let sample = "# 1、LangSmith概述\n\n## 1.1 什么是LangSmith?\n\nLangSmith 是 LangChain 生态系统中专门用于 LLM（大语言模型）应用调试、监控、评估和管理的平台。\n\n- 🔍 追踪 (tracing)：记录每次 LLM 调用的详细信息\n- 📊 监控 (monitoring)：实时查看应用性能\n- 🐛 调试 (debug)：排查问题和优化性能\n";
    let (mut app, dir) = insert_doc("md-insert-shot", sample, true);

    hover_handle(&mut app, Element::Block(2));
    shoot(&mut app, "md-insert-handle-dashes");

    let below = insert_center(&app, Element::Block(2), InsertSide::Below);
    app.on_mouse_move(below.0, below.1);
    app.overlays.tooltip.since = Some(
        std::time::Instant::now()
            - crate::theme::TOOLTIP_DELAY
            - crate::app::animation::TOOLTIP_FADE,
    );
    app.overlays.tooltip.shown = true;
    shoot(&mut app, "md-insert-below-hover");

    let above = insert_center(&app, Element::Block(2), InsertSide::Above);
    app.on_mouse_move(above.0, above.1);
    app.overlays.tooltip.since = Some(
        std::time::Instant::now()
            - crate::theme::TOOLTIP_DELAY
            - crate::app::animation::TOOLTIP_FADE,
    );
    app.overlays.tooltip.shown = true;
    shoot(&mut app, "md-insert-above-hover");

    super::click(&mut app, above);
    settle(&mut app);
    shoot(&mut app, "md-insert-above-clicked");

    let _ = std::fs::remove_dir_all(&dir);
}
