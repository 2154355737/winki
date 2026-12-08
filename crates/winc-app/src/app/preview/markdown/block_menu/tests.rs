//! 块操作的纯函数测试：字符串进字符串出、`ArcMD` 转换显隐规则、列表项原位转换与光标落点。

use std::ops::Range;

use winc_preview::markdown::{Alert, Block, Item, parse, split_list_items};

use super::*;

/// 按解析结果给出各顶层块的字节范围，与预览里用的范围相同。
fn ranges(text: &str) -> Vec<Range<usize>> {
    parse(text).with_blank_lines(text).ranges
}

/// 依次应用各处改动。
fn apply(text: &str, moved: &TextMove) -> String {
    let mut out = text.to_owned();
    for edit in &moved.edits {
        out.replace_range(edit.range.clone(), &edit.text);
    }
    out
}

/// 删除顶层块后的原文。
fn delete(text: &str, block: usize) -> String {
    let moved = plan_delete(text, &ranges(text), Element::Block(block), None, "\n")
        .expect("应生成删除方案");
    apply(text, &moved)
}

/// 删除列表项后的原文；列表是文档的第一个块。
fn delete_item(text: &str, item: usize) -> String {
    let list = split_list_items(text).expect("应拆出列表项");
    let moved = plan_delete(
        text,
        &ranges(text),
        Element::Item { block: 0, item },
        Some(&list),
        "\n",
    )
    .expect("应生成删除方案");
    apply(text, &moved)
}

/// 粘贴到顶层块之后的原文。
fn paste(text: &str, clip: &str) -> String {
    let moved = plan_paste(text, &ranges(text), Element::Block(0), None, clip, "\n")
        .expect("应生成粘贴方案");
    apply(text, &moved)
}

/// 粘贴到列表项之后的原文。
fn paste_item(text: &str, item: usize, clip: &str) -> String {
    let list = split_list_items(text).expect("应拆出列表项");
    let moved = plan_paste(
        text,
        &ranges(text),
        Element::Item { block: 0, item },
        Some(&list),
        clip,
        "\n",
    )
    .expect("应生成粘贴方案");
    apply(text, &moved)
}

/// 转换顶层块之后的原文。
fn convert(text: &str, target: BlockTarget) -> String {
    let moved = plan_convert(text, &ranges(text), Element::Block(0), None, target, "\n")
        .expect("应生成转换方案");
    apply(text, &moved)
}

/// 转换列表项之后的原文。
fn convert_item(text: &str, item: usize, target: BlockTarget) -> String {
    let list = split_list_items(text).expect("应拆出列表项");
    let moved = plan_convert(
        text,
        &ranges(text),
        Element::Item { block: 0, item },
        Some(&list),
        target,
        "\n",
    )
    .expect("应生成转换方案");
    apply(text, &moved)
}

/// 解析结果中第一个顶层块的种类名。
fn kind_of(block: &Block) -> String {
    match block {
        Block::Paragraph(_) => "paragraph".to_owned(),
        Block::Heading(level, _) => format!("heading{level}"),
        Block::Code { .. } => "code".to_owned(),
        Block::Quote(None, _) => "quote".to_owned(),
        Block::Quote(Some(alert), _) => format!("callout{alert:?}"),
        Block::List(Some(_), _) => "ordered".to_owned(),
        Block::List(None, items) => {
            if items.first().is_some_and(|item| item.task.is_some()) {
                "task".to_owned()
            } else {
                "bullet".to_owned()
            }
        }
        Block::Math(_, _) => "math".to_owned(),
        Block::Table(..) => "table".to_owned(),
        Block::Rule(..) => "rule".to_owned(),
        Block::Footnote(..) => "footnote".to_owned(),
        Block::Details { .. } => "details".to_owned(),
    }
}

/// 目标类型转换后应当是哪种块。
fn kind_after(target: BlockTarget) -> String {
    match target {
        BlockTarget::Paragraph => "paragraph".to_owned(),
        BlockTarget::Heading(level) => format!("heading{level}"),
        BlockTarget::Bullet => "bullet".to_owned(),
        BlockTarget::Ordered => "ordered".to_owned(),
        BlockTarget::Task => "task".to_owned(),
        BlockTarget::Quote => "quote".to_owned(),
        BlockTarget::Callout(alert) => format!("callout{alert:?}"),
        BlockTarget::Code => "code".to_owned(),
    }
}

/// 解析出第一个顶层块。
fn first_block(text: &str) -> Block {
    parse(text).blocks[0].clone()
}

/// 解析出第一个顶层列表的第 `i` 项。
fn nth_item(text: &str, i: usize) -> Item {
    match parse(text).blocks[0].clone() {
        Block::List(_, items) => items[i].clone(),
        _ => panic!("{text:?} 不是列表"),
    }
}

/// 用指定的行尾转换顶层块之后的原文。
fn convert_with(text: &str, target: BlockTarget, eol: &str) -> String {
    let moved = plan_convert(text, &ranges(text), Element::Block(0), None, target, eol)
        .expect("应生成转换方案");
    apply(text, &moved)
}

/// 用指定的行尾删除顶层块之后的原文。
fn delete_with(text: &str, block: usize, eol: &str) -> String {
    let moved =
        plan_delete(text, &ranges(text), Element::Block(block), None, eol).expect("应生成删除方案");
    apply(text, &moved)
}

/// 用指定的行尾粘贴到顶层块之后的原文。
fn paste_with(text: &str, clip: &str, eol: &str) -> String {
    let moved = plan_paste(text, &ranges(text), Element::Block(0), None, clip, eol)
        .expect("应生成粘贴方案");
    apply(text, &moved)
}

/// 转换到目标类型时没有改动（已经是该类型）。
fn convert_is_none(text: &str, target: BlockTarget) -> bool {
    plan_convert(text, &ranges(text), Element::Block(0), None, target, "\n").is_none()
}

/// 顶层块的 `ArcMD` 转换菜单选项：`(快捷转换网格, 是否展示提示块子菜单)`。
fn options(text: &str) -> (Vec<BlockTarget>, bool) {
    turn_options(current_target(&first_block(text), None))
}

/// 顶层列表某一项的 `ArcMD` 转换菜单选项。
fn item_options(text: &str, i: usize) -> (Vec<BlockTarget>, bool) {
    let item = nth_item(text, i);
    turn_options(current_target(&first_block(text), Some(&item)))
}

/// 只有一个范围的范围表。
fn only(range: Range<usize>) -> Vec<Range<usize>> {
    std::iter::once(range).collect()
}

#[test]
fn turn_options_follow_arcmd_rules_for_every_block_kind() {
    // 正文、标题 1..=6、列表、引用：展示全部 11 个快捷按钮和「转换为提示块」子菜单。
    for text in [
        "甲",
        "# 甲",
        "## 甲",
        "### 甲",
        "#### 甲",
        "##### 甲",
        "###### 甲",
        "- 甲\n- 乙",
        "1. 甲\n2. 乙",
        "- [ ] 甲\n- [ ] 乙",
        "> 甲",
    ] {
        let (quick, callout) = options(text);
        assert_eq!(quick, QUICK_TARGETS.to_vec(), "{text:?} 应展示全部 11 项");
        assert!(callout, "{text:?} 应展示提示块子菜单");
    }

    // 代码块：展示全部 11 个快捷按钮，隐藏「转换为提示块」子菜单。
    let (quick, callout) = options("```rust\n甲\n```");
    assert_eq!(quick, QUICK_TARGETS.to_vec());
    assert!(!callout, "代码块应隐藏提示块子菜单");

    // 提示块：隐藏「代码块」和「引用」（展示其余 9 项），展示「转换为提示块」子菜单。
    let (quick, callout) = options("> [!NOTE]\n> 甲");
    assert_eq!(
        quick,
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
        ]
    );
    assert!(callout, "提示块应展示提示块子菜单");

    // 表格、分隔线、折叠块、公式块、含图段落、脚注：两者全部隐藏。
    for text in [
        "| a | b |\n| --- | --- |\n| 1 | 2 |",
        "---",
        "<details>\n<summary>甲</summary>\n\n乙\n</details>",
        "$$甲$$",
        "```math\n甲\n```",
        "![图](a.png)",
        "甲 ![图](a.png)",
        "<img src=\"a.png\">",
        "[^1]: 甲\n",
    ] {
        let (quick, callout) = options(text);
        assert!(quick.is_empty(), "{text:?} 不应有快捷转换按钮");
        assert!(!callout, "{text:?} 不应有提示块子菜单");
    }
}

#[test]
fn list_item_current_and_options_follow_arcmd_rules() {
    assert_eq!(
        current_target(&first_block("- 甲\n- 乙"), Some(&nth_item("- 甲\n- 乙", 0))),
        Some(BlockTarget::Bullet)
    );
    assert_eq!(
        current_target(
            &first_block("- [ ] 甲\n- 乙"),
            Some(&nth_item("- [ ] 甲\n- 乙", 0))
        ),
        Some(BlockTarget::Task)
    );
    assert_eq!(
        current_target(
            &first_block("1. 甲\n2. 乙"),
            Some(&nth_item("1. 甲\n2. 乙", 1))
        ),
        Some(BlockTarget::Ordered)
    );
    for text in ["- 甲\n- 乙", "- [ ] 甲\n- [ ] 乙", "1. 甲\n2. 乙"] {
        let (quick, callout) = item_options(text, 0);
        assert_eq!(quick, QUICK_TARGETS.to_vec());
        assert!(callout);
    }
}

#[test]
fn converts_blocks_including_h4_and_h5() {
    let cases: &[(&str, BlockTarget, &str)] = &[
        ("甲\n乙", BlockTarget::Heading(1), "# 甲 乙"),
        ("甲\n乙", BlockTarget::Heading(2), "## 甲 乙"),
        ("甲\n乙", BlockTarget::Heading(3), "### 甲 乙"),
        ("甲\n乙", BlockTarget::Heading(4), "#### 甲 乙"),
        ("甲\n乙", BlockTarget::Heading(5), "##### 甲 乙"),
        ("甲\n乙", BlockTarget::Bullet, "- 甲\n  乙"),
        ("甲\n乙", BlockTarget::Ordered, "1. 甲\n   乙"),
        ("甲\n乙", BlockTarget::Task, "- [ ] 甲\n      乙"),
        ("甲\n乙", BlockTarget::Quote, "> 甲\n> 乙"),
        (
            "甲\n乙",
            BlockTarget::Callout(Alert::Note),
            "> [!NOTE]\n> 甲\n> 乙",
        ),
        (
            "甲\n乙",
            BlockTarget::Callout(Alert::Tip),
            "> [!TIP]\n> 甲\n> 乙",
        ),
        (
            "甲\n乙",
            BlockTarget::Callout(Alert::Important),
            "> [!IMPORTANT]\n> 甲\n> 乙",
        ),
        (
            "甲\n乙",
            BlockTarget::Callout(Alert::Warning),
            "> [!WARNING]\n> 甲\n> 乙",
        ),
        (
            "甲\n乙",
            BlockTarget::Callout(Alert::Caution),
            "> [!CAUTION]\n> 甲\n> 乙",
        ),
        ("甲\n乙", BlockTarget::Code, "```\n甲\n乙\n```"),
        ("## 甲\n乙", BlockTarget::Paragraph, "甲\n乙"),
        ("## 甲\n乙", BlockTarget::Heading(1), "# 甲\n乙"),
        ("## 甲\n乙", BlockTarget::Heading(4), "#### 甲\n乙"),
        ("## 甲\n乙", BlockTarget::Heading(5), "##### 甲\n乙"),
        ("## 甲\n乙", BlockTarget::Bullet, "- 甲\n乙"),
        ("## 甲\n乙", BlockTarget::Ordered, "1. 甲\n乙"),
        ("## 甲\n乙", BlockTarget::Quote, "> 甲\n乙"),
        ("- 甲\n- 乙", BlockTarget::Paragraph, "甲\n乙"),
        ("- 甲\n- 乙", BlockTarget::Ordered, "1. 甲\n2. 乙"),
        ("- 甲\n- 乙", BlockTarget::Task, "- [ ] 甲\n- [ ] 乙"),
        ("- 甲\n- 乙", BlockTarget::Quote, "> 甲\n> 乙"),
        ("1. 甲\n2. 乙", BlockTarget::Bullet, "- 甲\n- 乙"),
        ("1. 甲\n2. 乙", BlockTarget::Task, "- [ ] 甲\n- [ ] 乙"),
        ("> 甲\n> 乙", BlockTarget::Paragraph, "甲\n乙"),
        (
            "> 甲\n> 乙",
            BlockTarget::Callout(Alert::Note),
            "> [!NOTE]\n> 甲\n> 乙",
        ),
        ("> [!NOTE]\n> 甲\n> 乙", BlockTarget::Paragraph, "甲\n乙"),
        (
            "> [!NOTE]\n> 甲\n> 乙",
            BlockTarget::Heading(4),
            "#### 甲 乙",
        ),
        (
            "> [!NOTE]\n> 甲\n> 乙",
            BlockTarget::Callout(Alert::Tip),
            "> [!TIP]\n> 甲\n> 乙",
        ),
        ("```rust\n甲\n```", BlockTarget::Paragraph, "甲"),
        ("```rust\n甲\n```", BlockTarget::Heading(2), "## 甲"),
        ("```rust\n甲\n```", BlockTarget::Quote, "> 甲"),
    ];
    for (source, target, expected) in cases {
        let out = convert(source, *target);
        assert_eq!(&out, expected, "{source:?} 转换成 {target:?}");
    }
}

#[test]
fn convert_places_caret_at_inner_content_end() {
    let check = |src: &str, target: BlockTarget, expected_prefix: &str| {
        let moved = plan_convert(src, &ranges(src), Element::Block(0), None, target, "\n")
            .expect("应生成转换方案");
        let out = apply(src, &moved);
        let caret = moved.caret.expect("应有光标位置");
        assert_eq!(
            &out[..caret],
            expected_prefix,
            "{src:?} -> {target:?}: out={out:?}, caret={caret}"
        );
    };
    check("甲\n", BlockTarget::Heading(1), "# 甲");
    check("甲\n", BlockTarget::Heading(4), "#### 甲");
    check("甲\n", BlockTarget::Bullet, "- 甲");
    check("甲\n", BlockTarget::Ordered, "1. 甲");
    check("甲\n", BlockTarget::Task, "- [ ] 甲");
    check("甲\n", BlockTarget::Quote, "> 甲");
    check("甲\n", BlockTarget::Callout(Alert::Note), "> [!NOTE]\n> 甲");
    // 代码块：光标落在闭合围栏之前最后一行代码末尾。
    check("甲\n", BlockTarget::Code, "```\n甲");
    check("甲\n乙\n", BlockTarget::Code, "```\n甲\n乙");
}

#[test]
fn converting_keeps_the_number_of_blocks() {
    let cases: &[(&str, BlockTarget)] = &[
        ("甲\n乙\n\n丙\n", BlockTarget::Heading(1)),
        ("甲\n乙\n\n丙\n", BlockTarget::Heading(4)),
        ("甲\n乙\n\n丙\n", BlockTarget::Heading(5)),
        ("甲\n乙\n\n丙\n", BlockTarget::Bullet),
        ("甲\n乙\n\n丙\n", BlockTarget::Code),
        ("## 甲\n\n乙\n", BlockTarget::Paragraph),
        ("- 甲\n- 乙\n\n丙\n", BlockTarget::Paragraph),
        ("- 甲\n- 乙\n\n丙\n", BlockTarget::Ordered),
        ("> 甲\n> 乙\n\n丙\n", BlockTarget::Callout(Alert::Tip)),
        ("```rust\n甲\n```\n\n丙\n", BlockTarget::Paragraph),
    ];
    for (source, target) in cases {
        let out = convert(source, *target);
        let before = parse(source).with_blank_lines(source);
        let after = parse(&out).with_blank_lines(&out);
        assert_eq!(
            after.blocks.len(),
            before.blocks.len(),
            "{source:?} 转换成 {target:?} 后块数变了：{out:?}"
        );
        assert_eq!(
            kind_of(&after.blocks[0]),
            kind_after(*target),
            "{source:?} 转换成 {target:?} 后类型不对：{out:?}"
        );
    }
}

#[test]
fn converts_list_items_in_place() {
    // 原位替换首项。
    assert_eq!(
        convert_item("- 甲\n- 乙", 0, BlockTarget::Paragraph),
        "甲\n\n- 乙"
    );
    assert_eq!(
        convert_item("- 甲\n- 乙", 0, BlockTarget::Heading(1)),
        "# 甲\n\n- 乙"
    );
    assert_eq!(
        convert_item("- 甲\n- 乙", 0, BlockTarget::Quote),
        "> 甲\n\n- 乙"
    );
    // 有序列表首项转段落：后续项重新从 1 编号。
    assert_eq!(
        convert_item("1. 甲\n2. 乙\n3. 丙", 0, BlockTarget::Paragraph),
        "甲\n\n1. 乙\n2. 丙"
    );
    // 中间项原位替换：拆成三块，后段有序列表重新编号。
    assert_eq!(
        convert_item("1. 甲\n2. 乙\n3. 丙", 1, BlockTarget::Heading(4)),
        "1. 甲\n\n#### 乙\n\n1. 丙"
    );
    assert_eq!(
        convert_item("1. 甲\n2. 乙\n3. 丙", 1, BlockTarget::Code),
        "1. 甲\n\n```\n乙\n```\n\n1. 丙"
    );
    assert_eq!(
        convert_item("1. 甲\n2. 乙\n3. 丙", 1, BlockTarget::Bullet),
        "1. 甲\n\n- 乙\n\n1. 丙"
    );
    // 末项原位替换。
    assert_eq!(
        convert_item("- 甲\n- 乙", 1, BlockTarget::Callout(Alert::Tip)),
        "- 甲\n\n> [!TIP]\n> 乙"
    );
    // 无序列表项之间切换普通项与任务项：原位改记号，不拆列表。
    assert_eq!(
        convert_item("- 甲\n- 乙", 0, BlockTarget::Task),
        "- [ ] 甲\n- 乙"
    );
    assert_eq!(
        convert_item("- [ ] 甲\n- [ ] 乙", 0, BlockTarget::Bullet),
        "- 甲\n- [ ] 乙"
    );
    // 列表只剩一项时整块替换。
    let list = ListItems {
        ranges: only(0..5),
        ordered: None,
    };
    let moved = plan_convert(
        "- 甲",
        &ranges("- 甲"),
        Element::Item { block: 0, item: 0 },
        Some(&list),
        BlockTarget::Paragraph,
        "\n",
    )
    .expect("应生成转换方案");
    assert_eq!(apply("- 甲", &moved), "甲");
}

#[test]
fn converting_to_the_current_type_changes_nothing() {
    assert!(convert_is_none("甲", BlockTarget::Paragraph));
    assert!(convert_is_none("## 甲", BlockTarget::Heading(2)));
    assert!(convert_is_none("#### 甲", BlockTarget::Heading(4)));
    assert!(convert_is_none("##### 甲", BlockTarget::Heading(5)));
    assert!(convert_is_none("- 甲\n- 乙", BlockTarget::Bullet));
    assert!(convert_is_none("1. 甲\n2. 乙", BlockTarget::Ordered));
    assert!(convert_is_none("- [ ] 甲\n- [ ] 乙", BlockTarget::Task));
    assert!(convert_is_none("> 甲", BlockTarget::Quote));
    assert!(convert_is_none(
        "> [!NOTE]\n> 甲",
        BlockTarget::Callout(Alert::Note)
    ));
    assert!(convert_is_none("```rust\n甲\n```", BlockTarget::Code));
    let text = "- 甲\n- 乙";
    let list = split_list_items(text).expect("应拆出列表项");
    assert!(
        plan_convert(
            text,
            &ranges(text),
            Element::Item { block: 0, item: 0 },
            Some(&list),
            BlockTarget::Bullet,
            "\n"
        )
        .is_none()
    );
}

#[test]
fn deletes_blocks() {
    assert_eq!(delete("甲\n\n乙\n\n丙\n", 0), "乙\n\n丙\n");
    assert_eq!(delete("甲\n\n乙\n\n丙\n", 1), "甲\n\n丙\n");
    assert_eq!(delete("甲\n\n乙\n\n丙\n", 2), "甲\n\n乙\n");
    assert_eq!(delete("甲\n\n乙\n", 1), "甲\n");
    assert_eq!(delete("甲\n", 0), "");
    assert_eq!(delete("\n\n甲\n", 2), "\n\n");
}

#[test]
fn deletes_list_items() {
    assert_eq!(delete_item("- 甲\n- 乙\n- 丙\n", 0), "- 乙\n- 丙\n");
    assert_eq!(delete_item("- 甲\n- 乙\n- 丙\n", 1), "- 甲\n- 丙\n");
    assert_eq!(delete_item("- 甲\n- 乙\n- 丙\n", 2), "- 甲\n- 乙\n");
    assert_eq!(delete_item("1. 甲\n2. 乙\n3. 丙\n", 0), "1. 乙\n2. 丙\n");
    assert_eq!(delete_item("1. 甲\n2. 乙\n3. 丙\n", 1), "1. 甲\n2. 丙\n");
    assert_eq!(delete_item("1. 甲\n2. 乙\n3. 丙\n", 2), "1. 甲\n2. 乙\n");
    assert_eq!(delete_item("- 甲\n\n- 乙\n", 1), "- 甲\n");
}

#[test]
fn deletes_the_only_item_of_a_list() {
    let list = ListItems {
        ranges: only(0..6),
        ordered: None,
    };
    let moved = plan_delete(
        "- 甲\n",
        &ranges("- 甲\n"),
        Element::Item { block: 0, item: 0 },
        Some(&list),
        "\n",
    )
    .expect("应生成删除方案");
    assert_eq!(apply("- 甲\n", &moved), "");
}

#[test]
fn pastes_below_a_block() {
    assert_eq!(paste("甲\n\n乙\n", "丙"), "甲\n\n丙\n\n乙\n");
    assert_eq!(paste("甲\n\n乙\n", "丙\n\n丁"), "甲\n\n丙\n\n丁\n\n乙\n");
    assert_eq!(paste("甲\n", "丙"), "甲\n\n丙\n");
    assert!(
        plan_paste(
            "甲\n",
            &ranges("甲\n"),
            Element::Block(0),
            None,
            "  \n\n",
            "\n"
        )
        .is_none()
    );
}

#[test]
fn pastes_below_a_list_item() {
    assert_eq!(paste_item("- 甲\n- 乙\n", 0, "丙"), "- 甲\n- 丙\n- 乙\n");
    assert_eq!(paste_item("- 甲\n- 乙\n", 1, "丙"), "- 甲\n- 乙\n- 丙\n");
    assert_eq!(
        paste_item("1. 甲\n2. 乙\n", 0, "丙"),
        "1. 甲\n2. 丙\n3. 乙\n"
    );
    assert_eq!(
        paste_item("- [ ] 甲\n- [ ] 乙\n", 0, "丙"),
        "- [ ] 甲\n- [ ] 丙\n- [ ] 乙\n"
    );
    assert_eq!(
        paste_item("- 甲\n- 乙\n", 0, "丙\n丁"),
        "- 甲\n- 丙\n  丁\n- 乙\n"
    );
}

#[test]
fn copies_the_source_of_a_block_or_an_item() {
    let text = "甲\n\n乙\n";
    assert_eq!(
        element_source(text, &ranges(text), Element::Block(0), None).as_deref(),
        Some("甲\n")
    );
    let text = "- 甲\n- 乙\n";
    let list = split_list_items(text).expect("应拆出列表项");
    assert_eq!(
        element_source(
            text,
            &ranges(text),
            Element::Item { block: 0, item: 0 },
            Some(&list)
        )
        .as_deref(),
        Some("- 甲\n")
    );
    assert_eq!(
        element_source(
            text,
            &ranges(text),
            Element::Item { block: 0, item: 1 },
            Some(&list)
        )
        .as_deref(),
        Some("- 乙\n")
    );
}

#[test]
fn the_code_fence_is_longer_than_the_longest_backtick_run() {
    assert_eq!(
        convert("甲 ``` 乙", BlockTarget::Code),
        "````\n甲 ``` 乙\n````"
    );
    assert_eq!(convert("甲", BlockTarget::Code), "```\n甲\n```");
}

#[test]
fn converts_an_empty_code_block_to_a_list() {
    assert_eq!(convert("```\n```", BlockTarget::Bullet), "- ");
}

#[test]
fn converts_a_loose_list_to_another_list() {
    assert_eq!(
        convert("- 甲\n\n- 乙\n", BlockTarget::Ordered),
        "1. 甲\n2. 乙\n"
    );
}

#[test]
fn converts_a_crlf_document_without_extra_carriage_returns() {
    let out = convert_with("甲\r\n乙\r\n", BlockTarget::Bullet, "\r\n");
    assert_eq!(out, "- 甲\r\n  乙\r\n");
    assert!(!out.contains("\r\r\n"));
}

#[test]
fn deletes_in_a_crlf_document_without_extra_carriage_returns() {
    let out = delete_with("甲\r\n\r\n乙\r\n", 0, "\r\n");
    assert_eq!(out, "乙\r\n");
    assert!(!out.contains("\r\r\n"));
}

#[test]
fn pastes_in_a_crlf_document_without_extra_carriage_returns() {
    let out = paste_with("甲\r\n\r\n乙\r\n", "丙", "\r\n");
    assert_eq!(out, "甲\r\n\r\n丙\r\n\r\n乙\r\n");
    assert!(!out.contains("\r\r\n"));
}

#[test]
fn normalizes_carriage_returns_in_the_clipboard() {
    assert_eq!(paste("甲\n", "丙\r\n丁\r\n"), "甲\n\n丙\n丁\n");
    assert_eq!(paste("甲\n", "丙\r丁"), "甲\n\n丙\n丁\n");
}

#[test]
fn pastes_several_blocks_below_a_list_item() {
    assert_eq!(
        paste_item("- 甲\n- 乙\n", 0, "丙\n\n丁"),
        "- 甲\n- 丙\n- 丁\n- 乙\n"
    );
}

#[test]
fn deletes_a_block_separated_by_several_blank_lines() {
    assert_eq!(delete("甲\n\n\n乙\n", 0), "\n乙\n");
}

#[test]
fn converts_setext_headings_without_leaking_underline() {
    // 单行 Setext 1 级与 2 级标题。
    assert_eq!(convert("标题\n===", BlockTarget::Paragraph), "标题");
    assert_eq!(convert("标题\n===", BlockTarget::Heading(2)), "## 标题");
    assert_eq!(convert("标题\n===", BlockTarget::Quote), "> 标题");
    assert!(convert_is_none("标题\n===", BlockTarget::Heading(1)));

    assert_eq!(convert("标题\n---", BlockTarget::Paragraph), "标题");
    assert_eq!(convert("标题\n---", BlockTarget::Heading(1)), "# 标题");
    assert!(convert_is_none("标题\n---", BlockTarget::Heading(2)));

    // 多行 Setext 标题与带前导/尾随空白的下划线行。
    assert_eq!(
        convert("  第一行  \n  第二行  \n   ---  \t", BlockTarget::Paragraph),
        "第一行\n第二行"
    );
    assert_eq!(
        convert("第一行\n第二行\n---", BlockTarget::Heading(1)),
        "# 第一行 第二行"
    );
    assert_eq!(
        convert("第一行\n第二行\n===", BlockTarget::Quote),
        "> 第一行\n> 第二行"
    );

    // 4 格缩进的下划线行不是 Setext 标题，而是普通段落。
    assert!(convert_is_none("第一行\n    ---", BlockTarget::Paragraph));
    assert_eq!(
        convert("第一行\n    ---", BlockTarget::Heading(1)),
        "# 第一行 ---"
    );
}

#[test]
fn converts_indented_code_blocks_with_spaces_and_tabs() {
    // 4 空格缩进代码块：保持全部代码行，剥离每行至多 4 列空白。
    let spaced = "    let x = 1;\n    let y = 2;";
    assert!(convert_is_none(spaced, BlockTarget::Code));
    assert_eq!(
        convert(spaced, BlockTarget::Paragraph),
        "let x = 1;\nlet y = 2;"
    );
    assert_eq!(
        convert(spaced, BlockTarget::Quote),
        "> let x = 1;\n> let y = 2;"
    );
    assert_eq!(
        convert(spaced, BlockTarget::Heading(2)),
        "## let x = 1; let y = 2;"
    );

    // 超过 4 空格的额外缩进应当保留。
    let extra = "    fn main() {\n      work();\n    }";
    assert_eq!(
        convert(extra, BlockTarget::Paragraph),
        "fn main() {\n  work();\n}"
    );

    // 制表符及「空格 + 制表符」混合缩进代码块。
    let tabbed = "\tlet x = 1;\n\tlet y = 2;";
    assert!(convert_is_none(tabbed, BlockTarget::Code));
    assert_eq!(
        convert(tabbed, BlockTarget::Paragraph),
        "let x = 1;\nlet y = 2;"
    );
    assert_eq!(
        convert(tabbed, BlockTarget::Quote),
        "> let x = 1;\n> let y = 2;"
    );

    let mixed = "  \tlet x = 1;\n\t\tlet y = 2;";
    assert_eq!(
        convert(mixed, BlockTarget::Paragraph),
        "let x = 1;\n\tlet y = 2;"
    );

    // 4 空格缩进的 `#`、`>`、`-` 等仍为缩进代码块，不误判为标题/引用/列表。
    assert!(convert_is_none("    # not heading", BlockTarget::Code));
    assert_eq!(
        convert("    # not heading", BlockTarget::Quote),
        "> # not heading"
    );
    assert!(convert_is_none("    > not quote", BlockTarget::Code));
    assert!(convert_is_none("    - not list", BlockTarget::Code));
}

#[test]
fn strips_atx_closing_hashes_and_leading_spaces() {
    // CommonMark ATX 闭合 `#` 序列。
    assert_eq!(convert("# 标题 ##", BlockTarget::Paragraph), "标题");
    assert_eq!(convert("# 标题 ##  \t", BlockTarget::Heading(2)), "## 标题");
    assert_eq!(convert("# ###", BlockTarget::Heading(2)), "## ");
    assert_eq!(convert("# C#", BlockTarget::Paragraph), "C#");
    assert_eq!(convert("# C# ##", BlockTarget::Paragraph), "C#");

    // 1–3 个前导空格：标题、引用、提示块、围栏代码块（``` 与 ~~~）及公式块。
    assert!(convert_is_none("   ## 标题", BlockTarget::Heading(2)));
    assert_eq!(convert("   ## 标题 ##", BlockTarget::Paragraph), "标题");
    assert_eq!(convert("  # 标题", BlockTarget::Heading(3)), "### 标题");

    assert!(convert_is_none("  > 甲\n  > 乙", BlockTarget::Quote));
    assert_eq!(convert("  > 甲\n   > 乙", BlockTarget::Paragraph), "甲\n乙");

    assert!(convert_is_none(
        "   > [!TIP]\n   > 甲",
        BlockTarget::Callout(Alert::Tip)
    ));
    assert_eq!(
        convert("   > [!TIP]\n   > 甲", BlockTarget::Paragraph),
        "甲"
    );
    assert_eq!(
        convert("  > [!NOTE]\n  > 甲", BlockTarget::Callout(Alert::Warning)),
        "> [!WARNING]\n> 甲"
    );

    assert!(convert_is_none("  ```rust\n  甲\n  ```", BlockTarget::Code));
    assert_eq!(
        convert("  ```rust\n  甲\n  ```", BlockTarget::Paragraph),
        "甲"
    );
    assert_eq!(
        convert("   ~~~py\n   甲\n   ~~~", BlockTarget::Quote),
        "> 甲"
    );

    // 1–3 个前导空格的公式块不可转换（与 pulldown-cmark 一致）。
    assert!(convert_is_none("  $$甲$$", BlockTarget::Paragraph));
}
