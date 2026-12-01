use super::*;

/// 贴边拆分的一条按窗格大小取一成，大窗格不超过上限，小窗格不小于下限，且不超过窗格的一半。
#[test]
fn the_split_edge_is_a_narrow_band() {
    assert_eq!(drop_edge(2000.0), DROP_EDGE_MAX);
    assert_eq!(drop_edge(600.0), 60.0);
    assert_eq!(drop_edge(200.0), DROP_EDGE_MIN);
    assert_eq!(drop_edge(40.0), 20.0);
}

fn pane(id: u32) -> Node {
    Node::Pane(PaneId(id))
}

fn split(axis: Axis, share: f32, first: Node, second: Node) -> Node {
    Node::Split {
        axis,
        share,
        first: Box::new(first),
        second: Box::new(second),
    }
}

/// 不经过 `App`，按与 `App::place_node` 相同的规则把 `node` 排进 `area`：`front` 是展开的前台窗格。
fn lay(node: &Node, area: Rect, front: Option<PaneId>, out: &mut Vec<(PaneId, Rect)>) {
    match node {
        Node::Pane(id) => out.push((*id, area)),
        Node::Split {
            axis,
            share,
            first,
            second,
        } => {
            let size = match axis {
                Axis::Row => area.w,
                Axis::Column => area.h,
            };
            let share = (front)
                .and_then(|front| expand::expanded_share(*axis, size, *share, first, second, front))
                .unwrap_or(*share);
            let (a, _, b) = split_area(area, *axis, share);
            lay(first, a, front, out);
            lay(second, b, front, out);
        }
    }
}

fn rect_of(rects: &[(PaneId, Rect)], id: u32) -> Rect {
    rects.iter().find(|(p, _)| *p == PaneId(id)).unwrap().1
}

/// 按展开 `front` 把 `tree` 排进 `area`，返回窗格 `id` 的位置。
fn expanded_rect(tree: &Node, area: Rect, front: u32, id: u32) -> Rect {
    let mut rects = Vec::new();
    lay(tree, area, Some(PaneId(front)), &mut rects);
    rect_of(&rects, id)
}

/// 按 `axis` 拆成 `first`、`second`、长 `size`、保存的比例为 `share` 的拆分展开 `front` 时两侧
/// 的长度；按保存的比例划分时为 `None`。
fn expanded_lengths(
    axis: Axis,
    (size, share): (f32, f32),
    first: &Node,
    second: &Node,
    front: u32,
) -> Option<(f32, f32)> {
    let share = expand::expanded_share(axis, size, share, first, second, PaneId(front))?;
    let area = match axis {
        Axis::Row => Rect::new(0.0, 0.0, size, 500.0),
        Axis::Column => Rect::new(0.0, 0.0, 500.0, size),
    };
    let (a, _, b) = split_area(area, axis, share);
    Some(match axis {
        Axis::Row => (a.w, b.w),
        Axis::Column => (a.h, b.h),
    })
}

#[test]
fn the_minimum_extent_adds_up_along_the_axis_and_takes_the_larger_across_it() {
    assert_eq!(expand::min_extent(&pane(0), Axis::Row), PANE_MIN);
    assert_eq!(expand::min_extent(&pane(0), Axis::Column), PANE_MIN);
    let side_by_side = split(Axis::Row, 0.5, pane(0), pane(1));
    assert_eq!(
        expand::min_extent(&side_by_side, Axis::Row),
        2.0 * PANE_MIN + DIVIDER
    );
    assert_eq!(expand::min_extent(&side_by_side, Axis::Column), PANE_MIN);
    // 左边一个，右边上下两个：横向是两列，纵向是右边的两行。
    let nested = split(
        Axis::Row,
        0.5,
        pane(0),
        split(Axis::Column, 0.5, pane(1), pane(2)),
    );
    assert_eq!(
        expand::min_extent(&nested, Axis::Row),
        2.0 * PANE_MIN + DIVIDER
    );
    assert_eq!(
        expand::min_extent(&nested, Axis::Column),
        2.0 * PANE_MIN + DIVIDER
    );
}

#[test]
fn the_expanded_side_takes_the_rest_and_the_other_side_its_minimum() {
    let (a, b) = (pane(0), pane(1));
    assert_eq!(
        expanded_lengths(Axis::Row, (1000.0, 0.5), &a, &b, 0),
        Some((1000.0 - DIVIDER - PANE_MIN, PANE_MIN))
    );
    assert_eq!(
        expanded_lengths(Axis::Column, (700.0, 0.5), &a, &b, 1),
        Some((PANE_MIN, 700.0 - DIVIDER - PANE_MIN))
    );
    // 长度不是整数时前一半取整，后一半不小于最小尺寸。
    let (first, second) = expanded_lengths(Axis::Row, (1000.5, 0.5), &a, &b, 0).unwrap();
    assert_eq!(first, 839.0);
    assert!(second >= PANE_MIN);
}

#[test]
fn splits_without_the_front_pane_keep_their_share_but_not_below_the_minimums() {
    let (a, b) = (pane(0), pane(1));
    // 保存的比例已使两侧都不小于最小尺寸：照原样。
    assert_eq!(expanded_lengths(Axis::Row, (1000.0, 0.5), &a, &b, 7), None);
    assert_eq!(
        expanded_lengths(Axis::Column, (800.0, 0.2), &a, &b, 7),
        None
    );
    // 越过最小尺寸的一侧拉回到最小尺寸。
    assert_eq!(
        expanded_lengths(Axis::Column, (800.0, 0.9), &a, &b, 7),
        Some((800.0 - DIVIDER - PANE_MIN, PANE_MIN))
    );
    assert_eq!(
        expanded_lengths(Axis::Row, (1000.0, 0.05), &a, &b, 7),
        Some((PANE_MIN, 1000.0 - DIVIDER - PANE_MIN))
    );
}

#[test]
fn nested_splits_squeeze_to_the_minimum_of_the_whole_other_side() {
    // 同向嵌套：右边是左右两个窗格，压小时至少放得下两个。
    let same = split(Axis::Row, 0.5, pane(1), pane(2));
    assert_eq!(
        expanded_lengths(Axis::Row, (1000.0, 0.5), &pane(0), &same, 0),
        Some((
            1000.0 - 2.0 * DIVIDER - 2.0 * PANE_MIN,
            2.0 * PANE_MIN + DIVIDER
        ))
    );
    assert_eq!(
        expanded_lengths(Axis::Row, (1000.0, 0.5), &pane(0), &same, 2),
        Some((PANE_MIN, 1000.0 - DIVIDER - PANE_MIN))
    );
    // 异向嵌套：右边是上下两个窗格，横向压到一个窗格的宽度。
    let across = split(Axis::Column, 0.5, pane(1), pane(2));
    assert_eq!(
        expanded_lengths(Axis::Row, (1000.0, 0.5), &pane(0), &across, 0),
        Some((1000.0 - DIVIDER - PANE_MIN, PANE_MIN))
    );

    // 排整棵树：前台是右下的窗格，左边压到最小，右上压到最小。
    let tree = split(
        Axis::Row,
        0.3,
        pane(0),
        split(Axis::Column, 0.4, pane(1), pane(2)),
    );
    let area = Rect::new(0.0, 0.0, 1200.0, 800.0);
    assert_eq!(expanded_rect(&tree, area, 2, 0).w, PANE_MIN);
    assert_eq!(expanded_rect(&tree, area, 2, 1).h, PANE_MIN);
    let front = expanded_rect(&tree, area, 2, 2);
    assert_eq!(front.w, 1200.0 - DIVIDER - PANE_MIN);
    assert_eq!(front.h, 800.0 - DIVIDER - PANE_MIN);
    // 前台换到左边：右边整列压到一个窗格宽，其中上下（异向）仍按保存的 0.4 分。
    assert_eq!(
        expanded_rect(&tree, area, 0, 0).w,
        1200.0 - DIVIDER - PANE_MIN
    );
    assert_eq!(expanded_rect(&tree, area, 0, 1).h, 320.0);
}

/// 压小的一侧整体只有它的最小尺寸：其中同向的拆分不论保存的比例是多少，每个窗格都正好是
/// [`PANE_MIN`]。
#[test]
fn squeezed_panes_split_the_same_way_are_each_exactly_the_minimum() {
    let area = Rect::new(0.0, 0.0, 1200.0, 800.0);
    for share in [0.05, 0.3, 0.5, 0.7, 0.95] {
        let tree = split(
            Axis::Row,
            0.5,
            pane(0),
            split(
                Axis::Row,
                share,
                pane(1),
                split(Axis::Row, 1.0 - share, pane(2), pane(3)),
            ),
        );
        for id in 1..=3 {
            assert_eq!(
                expanded_rect(&tree, area, 0, id).w,
                PANE_MIN,
                "{share} {id}"
            );
        }
    }
}

#[test]
fn splits_too_small_for_both_minimums_keep_their_saved_share() {
    let (a, b) = (pane(0), pane(1));
    let need = 2.0 * PANE_MIN + DIVIDER;
    assert!(expanded_lengths(Axis::Row, (need, 0.5), &a, &b, 0).is_some());
    for front in [0, 7] {
        assert_eq!(
            expand::expanded_share(Axis::Row, need - 1.0, 0.9, &a, &b, PaneId(front)),
            None
        );
    }
    let same = split(Axis::Row, 0.5, pane(1), pane(2));
    assert_eq!(
        expand::expanded_share(
            Axis::Row,
            3.0 * PANE_MIN + DIVIDER,
            0.5,
            &a,
            &same,
            PaneId(0)
        ),
        None
    );
}

/// 区域放得下整棵树两个方向的最小尺寸时，不论前台是哪个窗格、保存的比例是多少，每个窗格都不小于
/// [`PANE_MIN`]。
#[test]
fn every_pane_keeps_the_minimum_when_the_area_fits_the_tree() {
    let trees = [
        split(
            Axis::Row,
            0.9,
            pane(0),
            split(
                Axis::Column,
                0.95,
                pane(1),
                split(Axis::Row, 0.05, pane(2), pane(3)),
            ),
        ),
        split(
            Axis::Column,
            0.1,
            split(Axis::Row, 0.8, pane(0), pane(1)),
            split(
                Axis::Column,
                0.7,
                pane(2),
                split(Axis::Row, 0.3, pane(3), pane(4)),
            ),
        ),
        split(
            Axis::Row,
            0.5,
            split(Axis::Row, 0.95, pane(0), pane(1)),
            split(Axis::Row, 0.05, pane(2), pane(3)),
        ),
    ];
    for tree in &trees {
        let (w, h) = (
            expand::min_extent(tree, Axis::Row),
            expand::min_extent(tree, Axis::Column),
        );
        // 正好放得下、宽松，以及位置和大小带小数的区域。
        let areas = [
            Rect::new(0.0, 0.0, w, h),
            Rect::new(40.0, 30.0, w + 700.0, h + 300.0),
            Rect::new(12.5, 7.5, w + 333.5, h + 0.5),
        ];
        let count = tree.panes().len() as u32;
        for area in areas {
            for front in 0..count {
                let mut rects = Vec::new();
                lay(tree, area, Some(PaneId(front)), &mut rects);
                for (id, rect) in rects {
                    assert!(
                        rect.w >= PANE_MIN && rect.h >= PANE_MIN,
                        "{tree:?} {area:?} front {front}: {id:?} {rect:?}"
                    );
                }
            }
        }
    }
}
