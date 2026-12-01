//! 补全说明卡片位置的测试。

use super::doc::{place, slot};
use super::*;

/// 编辑区：宽 1000、高 600 逻辑像素。
const AREA: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 1000.0,
    h: 600.0,
};

/// 第 10 行（行高 20 逻辑像素）上的光标所占的字符区域。
const CARET: Rect = Rect {
    x: 100.0,
    y: 200.0,
    w: 8.0,
    h: 20.0,
};

#[test]
fn doc_card_sits_right_of_a_list_below_the_caret() {
    let list = Rect::new(80.0, 224.0, 300.0, 150.0);
    let slot = slot(list, CARET, AREA).unwrap();
    assert!(slot.right && slot.below);
    assert_eq!(slot.max.0, WIDTH.1);
    let card = place(slot, list, (260.0, 400.0));
    assert_eq!((card.x, card.y), (list.right() + 4.0, list.y));
    assert!(card.y >= CARET.bottom());
    assert!(slot.max.1 <= AREA.bottom() - list.y);
}

#[test]
fn doc_card_flips_left_when_the_right_side_is_narrow() {
    let list = Rect::new(600.0, 224.0, 300.0, 150.0);
    let slot = slot(list, CARET, AREA).unwrap();
    assert!(!slot.right);
    let card = place(slot, list, (260.0, 80.0));
    assert_eq!(card.right(), list.x - 4.0);

    // 右侧窄于最大宽度、左侧更宽时同样放在左侧，右侧更宽时仍放在右侧。
    let middle = Rect::new(400.0, 224.0, 300.0, 150.0);
    assert!(!super::doc::slot(middle, CARET, AREA).unwrap().right);
    let left = Rect::new(200.0, 224.0, 450.0, 150.0);
    assert!(super::doc::slot(left, CARET, AREA).unwrap().right);

    // 两侧都放不下最小宽度时不显示。
    let wide = Rect::new(150.0, 224.0, 700.0, 150.0);
    assert!(super::doc::slot(wide, CARET, AREA).is_none());
}

#[test]
fn doc_card_above_the_caret_grows_upward_without_covering_the_line() {
    let caret = Rect::new(100.0, 500.0, 8.0, 20.0);
    let list = Rect::new(80.0, 346.0, 300.0, 150.0);
    let slot = slot(list, caret, AREA).unwrap();
    assert!(!slot.below);
    assert_eq!(slot.max.1, list.bottom() - 8.0);
    let card = place(slot, list, (260.0, 300.0));
    assert_eq!(card.bottom(), list.bottom());
    assert!(card.bottom() <= caret.y);
}
