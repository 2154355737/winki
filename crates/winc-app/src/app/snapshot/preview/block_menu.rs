//! Markdown 预览中块把手菜单与块操作的集成测试：
//! - 顶部横排快捷转换网格与激活态
//! - `ArcMD` 转换显隐规则与「转换为提示块」子菜单
//! - 剪切、复制、粘贴、删除（含危险样式）、上移、下移、在上方/下方插入块
//! - 全部菜单项无快捷键
//! - 转换后当帧立即以渲染态呈现（不先露源码标记）

use winc_preview::markdown::Alert;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::input::context_menu::{BlockOp, MenuCommand, MenuTarget, PopupRow};
use crate::app::preview::markdown::BlockTarget;
use crate::app::preview::markdown::drag::{DocStamp, Element, MoveDir};

/// 打开块操作测试文档，并显式打开默认关闭的把手开关。
fn block_doc(name: &str, text: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.config.markdown_drag = Some(true);
    settle(&mut app);
    (app, dir)
}

/// 返回单元把手中心（窗口坐标）。
fn handle_center(app: &App, element: Element) -> (f32, f32) {
    let rect = app
        .preview
        .markdown
        .handle_rect(app, element)
        .expect("应显示把手");
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 在把手上单击，弹出窗口内块把手菜单，返回菜单中的全部命令。
fn open_block_menu(app: &mut App, element: Element) -> Vec<(MenuCommand, bool)> {
    let (x, y) = handle_center(app, element);
    app.on_mouse_move(x, y);
    paint(app);
    app.on_mouse_down(MouseButton::Left);
    paint(app);
    app.on_mouse_up(MouseButton::Left);
    settle(app);
    menu_commands(app)
}

/// 菜单里除转换外的操作项（按显示顺序）。
fn action_items(commands: &[(MenuCommand, bool)]) -> Vec<(BlockOp, bool)> {
    commands
        .iter()
        .filter_map(|(command, enabled)| match command {
            MenuCommand::MarkdownBlock(BlockOp::Convert(_)) => None,
            MenuCommand::MarkdownBlock(op) => Some((*op, *enabled)),
            _ => None,
        })
        .collect()
}

/// 菜单里快捷转换网格的目标列表（不含提示块子菜单）。
fn grid_targets(commands: &[(MenuCommand, bool)]) -> Vec<BlockTarget> {
    commands
        .iter()
        .filter_map(|(command, _)| match command {
            MenuCommand::MarkdownBlock(BlockOp::Convert(BlockTarget::Callout(_))) => None,
            MenuCommand::MarkdownBlock(BlockOp::Convert(target)) => Some(*target),
            _ => None,
        })
        .collect()
}

/// 菜单里「转换为提示块」子菜单的目标列表。
fn callout_targets(commands: &[(MenuCommand, bool)]) -> Vec<Alert> {
    commands
        .iter()
        .filter_map(|(command, _)| match command {
            MenuCommand::MarkdownBlock(BlockOp::Convert(BlockTarget::Callout(alert))) => {
                Some(*alert)
            }
            _ => None,
        })
        .collect()
}

/// 复制顶层块：单元的 Markdown 原文写进剪贴板，原文不变。
#[test]
fn copying_a_block_puts_its_source_in_the_clipboard() {
    let (mut app, dir) = block_doc("md-block-copy", "甲\n\n乙\n");
    assert!(app.markdown_block_copy(Element::Block(0)));
    assert_eq!(app.clipboard_text().as_deref(), Some("甲\n"));
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 复制列表项：只复制该项的原文。
#[test]
fn copying_a_list_item_copies_only_that_item() {
    let (mut app, dir) = block_doc("md-block-copy-item", "- 甲\n- 乙\n");
    assert!(app.markdown_block_copy(Element::Item { block: 0, item: 1 }));
    assert_eq!(app.clipboard_text().as_deref(), Some("- 乙\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 删除顶层块：原文少掉这一块，撤销一次恢复。
#[test]
fn deleting_a_block_rewrites_the_text_and_undo_restores_it() {
    let (mut app, dir) = block_doc("md-block-delete", "甲\n\n乙\n\n丙\n");
    assert!(app.markdown_block_delete(Element::Block(1)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n丙\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 删除列表项：有序列表按新的位置重新编号。
#[test]
fn deleting_a_list_item_renumbers_the_list() {
    let (mut app, dir) = block_doc("md-block-delete-item", "1. 甲\n2. 乙\n3. 丙\n");
    assert!(app.markdown_block_delete(Element::Item { block: 0, item: 0 }));
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 乙\n2. 丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 转换为：支持 H1–H5，撤销一次恢复原文。
#[test]
fn converting_a_block_rewrites_its_lines_and_undo_restores_it() {
    let (mut app, dir) = block_doc("md-block-convert", "甲\n乙\n\n丙\n");
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Heading(4)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "#### 甲 乙\n\n丙\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n乙\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 列表项原位转换：任务框切换不拆列表，其余类型原位替换并重编号有序列表。
#[test]
fn converting_a_list_item_updates_in_place() {
    let (mut app, dir) = block_doc("md-block-convert-item-task", "- 甲\n- 乙\n");
    assert!(app.markdown_block_convert(Element::Item { block: 0, item: 0 }, BlockTarget::Task));
    settle(&mut app);
    assert_eq!(doc_text(&app), "- [ ] 甲\n- 乙\n");
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app, dir) = block_doc("md-block-convert-item-split", "1. 甲\n2. 乙\n3. 丙\n");
    assert!(
        app.markdown_block_convert(Element::Item { block: 0, item: 1 }, BlockTarget::Heading(2))
    );
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 甲\n\n## 乙\n\n1. 丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 粘贴：剪贴板的内容插在当前块之下，撤销一次恢复原文。
#[test]
fn pasting_below_a_block_inserts_the_clipboard() {
    let (mut app, dir) = block_doc("md-block-paste", "甲\n\n乙\n");
    app.set_clipboard("丁\n".to_string(), false);
    assert!(app.markdown_block_paste(Element::Block(0)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n丁\n\n乙\n");
    let doc = app.editor.active_mut().unwrap();
    assert_eq!(doc.selection.head, "甲\n\n丁".chars().count());
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 粘贴到列表项之下：新项与原项同级，有序列表重新编号。
#[test]
fn pasting_below_a_list_item_adds_a_sibling_item() {
    let (mut app, dir) = block_doc("md-block-paste-item", "1. 甲\n2. 乙\n");
    app.set_clipboard("丁\n".to_string(), false);
    assert!(app.markdown_block_paste(Element::Item { block: 0, item: 0 }));
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 甲\n2. 丁\n3. 乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 剪切：剪贴板里是这一块的原文，原文里少掉这一块。
#[test]
fn cutting_a_block_copies_it_and_deletes_it() {
    let (mut app, dir) = block_doc("md-block-cut", "甲\n\n乙\n");
    assert!(app.markdown_block_cut(Element::Block(0)));
    settle(&mut app);
    assert_eq!(app.clipboard_text().as_deref(), Some("甲\n"));
    assert_eq!(doc_text(&app), "乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 上移 / 下移：顶层块、多项有序列表项、边界置灰与单步撤销。
#[test]
fn moving_blocks_and_list_items_up_and_down() {
    // 顶层块上移与下移。
    let (mut app, dir) = block_doc("md-block-move", "甲\n\n乙\n\n丙\n");
    let first = open_block_menu(&mut app, Element::Block(0));
    assert_eq!(
        action_items(&first),
        vec![
            (BlockOp::Cut, true),
            (BlockOp::Copy, true),
            (BlockOp::Paste, false),
            (BlockOp::Delete, true),
            (BlockOp::MoveUp, false),
            (BlockOp::MoveDown, true),
            (BlockOp::InsertAbove, true),
            (BlockOp::InsertBelow, true),
        ]
    );
    app.dismiss_popup();
    let last = open_block_menu(&mut app, Element::Block(2));
    assert!(action_items(&last).contains(&(BlockOp::MoveUp, true)));
    assert!(action_items(&last).contains(&(BlockOp::MoveDown, false)));
    app.dismiss_popup();

    assert!(app.move_markdown_block(Element::Block(0), MoveDir::Down));
    settle(&mut app);
    assert_eq!(doc_text(&app), "乙\n\n甲\n\n丙\n");
    assert!(app.move_markdown_block(Element::Block(1), MoveDir::Up));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n\n丙\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "乙\n\n甲\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 多项有序列表项上移 / 下移并自动重编号。
    let (mut app, dir) = block_doc("md-block-move-list", "1. 甲\n2. 乙\n3. 丙\n");
    assert!(app.move_markdown_block(Element::Item { block: 0, item: 0 }, MoveDir::Down));
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 乙\n2. 甲\n3. 丙\n");
    assert!(app.move_markdown_block(Element::Item { block: 0, item: 2 }, MoveDir::Up));
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 乙\n2. 丙\n3. 甲\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 文档不可编辑时不动原文。
#[test]
fn a_read_only_document_is_not_changed() {
    let (mut app, dir) = block_doc("md-block-readonly", "甲\n\n乙\n");
    app.editor.active_mut().unwrap().readonly = true;
    assert!(!app.markdown_block_delete(Element::Block(0)));
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 块把手菜单在所有平台上打开窗口内自绘 `PopupMenu`，展示 11 格快捷转换网格、当前块激活态、
/// 危险删除样式、无快捷键，以及正确的 `ArcMD` 显隐规则。
#[test]
fn block_menu_structure_active_state_and_arcmd_visibility() {
    // 1. 段落：11 个快捷转换格（第 0 格正文激活）+ 5 项提示块子菜单 + 8 个操作项，无快捷键。
    let (mut app, dir) = block_doc("md-block-menu-para", "甲\n\n乙\n");
    let commands = open_block_menu(&mut app, Element::Block(0));
    assert_eq!(
        grid_targets(&commands),
        vec![
            BlockTarget::Paragraph,
            BlockTarget::Heading(1),
            BlockTarget::Heading(2),
            BlockTarget::Heading(3),
            BlockTarget::Heading(4),
            BlockTarget::Heading(5),
            BlockTarget::Ordered,
            BlockTarget::Bullet,
            BlockTarget::Task,
            BlockTarget::Code,
            BlockTarget::Quote,
        ]
    );
    assert_eq!(
        callout_targets(&commands),
        vec![
            Alert::Note,
            Alert::Tip,
            Alert::Important,
            Alert::Warning,
            Alert::Caution,
        ]
    );
    let popup = app.popup().expect("块把手菜单应使用窗口内自绘 PopupMenu");
    assert!(popup.line.is_some(), "菜单应附着在把手上下边界");
    let level0 = &popup.levels[0];
    let PopupRow::Grid(cells) = &level0.rows[0] else {
        panic!("首行应为快捷转换图标网格");
    };
    assert_eq!(cells.len(), 11);
    assert!(cells[0].checked, "正文段落应高亮第 0 格正文按钮");
    assert!(cells[1..].iter().all(|c| !c.checked));
    // 删除项标记为 danger，且全部菜单项均不带快捷键。
    let mut saw_danger_delete = false;
    for row in &level0.rows {
        if let PopupRow::Item { key, danger, .. } = row {
            assert!(key.is_empty(), "块把手菜单不应显示任何快捷键");
            if *danger {
                saw_danger_delete = true;
            }
        }
        if let PopupRow::Submenu { rows, .. } = row {
            for sub in rows {
                if let PopupRow::Item { key, .. } = sub {
                    assert!(key.is_empty(), "提示块子菜单不应显示任何快捷键");
                }
            }
        }
    }
    assert!(saw_danger_delete, "删除项应标记为危险红色样式");
    let _ = std::fs::remove_dir_all(&dir);

    // 2. 代码块：展示全部 11 格（Code 激活），隐藏提示块子菜单。
    let (mut app, dir) = block_doc("md-block-menu-code", "```rust\n甲\n```\n");
    let commands = open_block_menu(&mut app, Element::Block(0));
    assert_eq!(grid_targets(&commands).len(), 11);
    assert!(
        callout_targets(&commands).is_empty(),
        "代码块隐藏提示块子菜单"
    );
    let PopupRow::Grid(cells) = &app.popup().unwrap().levels[0].rows[0] else {
        panic!("首行应为网格");
    };
    assert!(cells[9].checked, "代码块应激活第 10 格（Code）");
    let _ = std::fs::remove_dir_all(&dir);

    // 3. 提示块：隐藏 Code 和 Quote（剩 9 格），展示提示块子菜单且当前种类打勾。
    let (mut app, dir) = block_doc("md-block-menu-callout", "> [!WARNING]\n> 甲\n");
    let commands = open_block_menu(&mut app, Element::Block(0));
    let grid = grid_targets(&commands);
    assert_eq!(grid.len(), 9);
    assert!(!grid.contains(&BlockTarget::Code));
    assert!(!grid.contains(&BlockTarget::Quote));
    assert_eq!(callout_targets(&commands).len(), 5);
    let level0 = &app.popup().unwrap().levels[0];
    let sub_rows = level0
        .rows
        .iter()
        .find_map(|row| match row {
            PopupRow::Submenu { rows, .. } => Some(rows),
            _ => None,
        })
        .expect("应有转换为提示块子菜单");
    let checked_indices: Vec<usize> = sub_rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| match r {
            PopupRow::Item { checked: true, .. } => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(checked_indices, vec![3], "WARNING 应为第 4 项并打勾");
    let _ = std::fs::remove_dir_all(&dir);

    // 4. 不可转换块（表格、分隔线、折叠块、公式块、含图段落）：隐藏快捷转换网格和提示块子菜单。
    for (name, text, block) in [
        ("md-bm-table", "| 甲 | 乙 |\n|:--|:--|\n| 1 | 2 |\n", 0),
        ("md-bm-rule", "甲\n\n---\n\n乙\n", 1),
        (
            "md-bm-details",
            "<details>\n<summary>标题</summary>\n\n甲\n\n</details>\n",
            0,
        ),
        ("md-bm-math", "$$甲$$\n", 0),
        ("md-bm-image", "![图](a.png)\n", 0),
    ] {
        let (mut app, dir) = block_doc(name, text);
        let commands = open_block_menu(&mut app, Element::Block(block));
        assert!(grid_targets(&commands).is_empty(), "{name} 应隐藏转换网格");
        assert!(callout_targets(&commands).is_empty(), "{name} 应隐藏提示块");
        assert_eq!(action_items(&commands).len(), 8);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 键盘与鼠标在顶部图标网格上的导航、点击以及点击已激活按钮的无害收起。
#[test]
fn popup_grid_supports_keyboard_mouse_and_active_noop() {
    let (mut app, dir) = block_doc("md-block-menu-grid-nav", "甲\n\n乙\n");
    open_block_menu(&mut app, Element::Block(0));

    // 点击已激活的正文按钮：收起菜单，不改写文档。
    let rev = app.editor.active().unwrap().revision;
    let cell0 = app.popup().unwrap().levels[0].cell_rects[0].2;
    app.on_mouse_move(cell0.x + cell0.w / 2.0, cell0.y + cell0.h / 2.0);
    assert_eq!(app.popup().unwrap().levels[0].hover_cell, Some(0));
    paint(&mut app);
    app.on_mouse_down(MouseButton::Left);
    settle(&mut app);
    assert!(app.popup().is_none(), "点击已激活按钮应关闭菜单");
    assert_eq!(app.editor.active().unwrap().revision, rev);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");

    // 重新打开菜单，用键盘进入网格：↓ 到第 0 格，→ 到第 1 格（H1），Enter 执行转换。
    open_block_menu(&mut app, Element::Block(0));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowDown)));
    assert_eq!(app.popup().unwrap().levels[0].hover, Some(0));
    assert_eq!(app.popup().unwrap().levels[0].hover_cell, Some(0));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowRight)));
    assert_eq!(app.popup().unwrap().levels[0].hover_cell, Some(1));
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Enter)));
    settle(&mut app);
    assert!(app.popup().is_none());
    assert_eq!(doc_text(&app), "# 甲\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 需求 5：实时预览编辑态下点击块把手转换类型，无需移动光标，当帧立即呈现目标预览样式，
/// 不先露出原始 `# `、`- `、`> `、`> [!NOTE]` 或围栏 ```` ``` ```` 标记。
#[test]
fn converting_from_live_editing_renders_preview_immediately_without_raw_markers() {
    let cases: &[(&str, BlockTarget, &[&str])] = &[
        ("h1", BlockTarget::Heading(1), &["# "]),
        ("h4", BlockTarget::Heading(4), &["#### "]),
        ("bullet", BlockTarget::Bullet, &["- "]),
        ("quote", BlockTarget::Quote, &["> "]),
        (
            "callout",
            BlockTarget::Callout(Alert::Note),
            &["[!NOTE]", "> "],
        ),
        ("code", BlockTarget::Code, &["```"]),
    ];
    for (suffix, target, forbidden) in cases {
        let (mut app, dir) = block_doc(&format!("md-block-immediate-{suffix}"), "甲\n\n乙\n");
        // 先进入实时预览编辑态。
        put_caret(&mut app, "甲", true);
        app.start_live_editing();
        settle(&mut app);
        assert!(app.live_editing(), "{suffix}: 转换前应处于实时编辑态");

        // 点击块把手并执行转换，之后不移动光标直接排版绘制。
        open_block_menu(&mut app, Element::Block(0));
        app.run_menu_command(MenuCommand::MarkdownBlock(BlockOp::Convert(*target)));
        settle(&mut app);

        assert!(
            !app.live_editing(),
            "{suffix}: 转换后应立即退出源码编辑态直接渲染预览"
        );
        let rendered = crate::app::preview::markdown::laid::full_text(&app).unwrap_or_default();
        for marker in *forbidden {
            assert!(
                !rendered.contains(marker),
                "{suffix}: 渲染结果不应露出原始标记 {marker:?}，实际：{rendered:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 菜单项作用于被点击把手的块，与光标所在的块无关。
#[test]
fn the_menu_item_acts_on_the_clicked_block() {
    let (mut app, dir) = block_doc("md-block-menu-command", "甲\n\n乙\n");
    put_caret(&mut app, "甲", false);
    let commands = open_block_menu(&mut app, Element::Block(1));
    let copy = commands
        .iter()
        .find(|(command, _)| *command == MenuCommand::MarkdownBlock(BlockOp::Copy))
        .expect("菜单里应有「复制」");
    app.run_menu_command(copy.0);
    assert_eq!(app.clipboard_text().as_deref(), Some("乙\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 单击把手弹出菜单：菜单的目标是那个单元，文档与选区都不变。
#[test]
fn clicking_the_handle_opens_the_menu_without_editing() {
    let (mut app, dir) = block_doc("md-block-menu-open", "甲\n\n乙\n");
    let revision = app.editor.active().unwrap().revision;
    let commands = open_block_menu(&mut app, Element::Block(1));
    let menu = app.overlays.context_menu.as_ref().expect("应弹出菜单");
    assert_eq!(
        menu.target,
        MenuTarget::MarkdownBlock(Element::Block(1), DocStamp::of(&app).expect("应有活动文档"))
    );
    assert!(!commands.is_empty(), "菜单里应有各项");
    assert_eq!(app.editor.active().unwrap().revision, revision);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    assert!(app.editor.active().unwrap().selection.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 菜单打开期间文档被修改过：块序号可能已经指向别的块，菜单里的命令不再执行。
#[test]
fn a_menu_command_is_ignored_after_the_document_changed() {
    let (mut app, dir) = block_doc("md-block-menu-stale", "甲\n\n乙\n");
    let commands = open_block_menu(&mut app, Element::Block(1));
    let delete = commands
        .iter()
        .find(|(command, _)| *command == MenuCommand::MarkdownBlock(BlockOp::Delete))
        .expect("菜单里应有「删除」");
    app.run(winc_editor::Command::Insert("丙\n\n".to_owned()));
    settle(&mut app);
    let before = doc_text(&app);
    assert_eq!(before, "丙\n\n甲\n\n乙\n");
    app.run_menu_command(delete.0);
    settle(&mut app);
    assert_eq!(doc_text(&app), before, "文档变了之后菜单里的命令不应再执行");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `CommonMark` 边界写法（Setext 标题、4 空格/制表符缩进代码块、ATX 闭合 `#` 与 1–3 格前导空格）
/// 通过真实 App 块把手转换后，文档改写与 `pulldown-cmark` 块结构校验全部一致通过。
#[test]
fn converting_commonmark_edge_cases_end_to_end() {
    // 1. Setext H1 / H2 转换（不泄漏 `===` / `---`）。
    let (mut app, dir) = block_doc("md-bm-setext-h1", "标题\n===\n\n正文\n");
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Paragraph));
    settle(&mut app);
    assert_eq!(doc_text(&app), "标题\n\n正文\n");
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app, dir) = block_doc("md-bm-setext-h2", "第一行\n第二行\n---\n");
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Heading(1)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "# 第一行 第二行\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 2. 4 空格与制表符缩进代码块转换（不吞首尾行，剥离每行至多 4 列缩进）。
    let (mut app, dir) = block_doc("md-bm-indented-spaces", "    let x = 1;\n    let y = 2;\n");
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Quote));
    settle(&mut app);
    assert_eq!(doc_text(&app), "> let x = 1;\n> let y = 2;\n");
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app, dir) = block_doc("md-bm-indented-tabs", "\tlet x = 1;\n\tlet y = 2;\n");
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Paragraph));
    settle(&mut app);
    assert_eq!(doc_text(&app), "let x = 1;\nlet y = 2;\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 3. ATX 闭合 `#` 与保留词尾 `#`（`# 标题 ##` vs `# C#`）。
    let (mut app, dir) = block_doc("md-bm-atx-closing", "# 标题 ##\n\n# C#\n");
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Paragraph));
    settle(&mut app);
    assert!(app.markdown_block_convert(Element::Block(1), BlockTarget::Paragraph));
    settle(&mut app);
    assert_eq!(doc_text(&app), "标题\n\nC#\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 4. 1–3 个前导空格（标题、引用、提示块、围栏代码块）。
    let (mut app, dir) = block_doc(
        "md-bm-leading-spaces",
        "   ## 标题 ##\n\n  > 引用\n\n   > [!TIP]\n   > 提示\n\n  ```rust\n  甲\n  ```\n",
    );
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Paragraph));
    settle(&mut app);
    assert!(app.markdown_block_convert(Element::Block(1), BlockTarget::Paragraph));
    settle(&mut app);
    assert!(app.markdown_block_convert(Element::Block(2), BlockTarget::Paragraph));
    settle(&mut app);
    assert!(app.markdown_block_convert(Element::Block(3), BlockTarget::Paragraph));
    settle(&mut app);
    assert_eq!(doc_text(&app), "标题\n\n引用\n\n提示\n\n甲\n");
    let _ = std::fs::remove_dir_all(&dir);
}
