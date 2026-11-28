//! 并排差异中文字区的宽度分配。

use super::*;
use crate::app::diff_parts;
use winc_editor::diff_view::{DiffSide, DiffView, LEFT};

fn split_view() -> DiffView {
    let language = winc_syntax::detect("sample.rs");
    DiffView::new(
        DiffSide::new("old", "one\n", None, language),
        DiffSide::new("new", "two\n", None, language),
    )
}

#[test]
fn default_split_preserves_the_equal_layout() {
    let view = split_view();
    for width in [800.0, 801.0, 801.5, 300.0, 100.0] {
        let area = Rect::new(17.0, 5.0, width, 300.0);
        let implicit = diff_parts(area, &view, 8.0, None);
        let explicit = diff_parts(area, &view, 8.0, Some(0.5));
        assert_eq!(implicit, explicit);
        let middle = 2.0 * 36.0 + 48.0;
        let old_left = ((area.w - middle) / 2.0).max(0.0).floor();
        let old_right_x = area.x + old_left + middle;
        assert_eq!(implicit.panes[LEFT].text.w, old_left);
        assert_eq!(implicit.panes[RIGHT].text.x, old_right_x);
        assert_eq!(
            implicit.panes[RIGHT].text.w,
            (area.right() - old_right_x).max(0.0)
        );
    }
}

#[test]
fn asymmetric_split_floors_the_left_width_and_keeps_columns_contiguous() {
    let mut view = split_view();
    view.panel = 200.0;
    view.panel_shown = 1.0;
    view.blamed = [true, true];
    let area = Rect::new(17.0, 5.0, 1122.0, 300.0);
    let parts = diff_parts(area, &view, 8.0, Some(0.3));
    let [left, right] = parts.panes;
    let columns = [
        parts.files,
        left.text,
        left.gutter,
        left.blame,
        parts.ribbon,
        right.blame,
        right.gutter,
        right.text,
    ];
    let middle: f32 = columns[2..7].iter().map(|col| col.w).sum();
    let free = area.w - parts.files.w - middle;
    assert_eq!(parts.files.w, 200.0);
    assert_eq!(free, 482.0);
    assert_eq!(left.text.w, 144.0);
    assert_eq!(right.text.w, 338.0);
    for pair in columns.windows(2) {
        assert_eq!(pair[0].right(), pair[1].x);
    }
    assert_eq!(right.text.right(), area.right());
}

#[test]
fn split_clamps_extremes_and_divides_narrow_areas_equally() {
    let view = split_view();
    let widths = |width, share| {
        diff_parts(Rect::new(17.0, 5.0, width, 300.0), &view, 8.0, Some(share))
            .panes
            .map(|pane| pane.text.w)
    };
    assert_eq!(widths(800.0, 0.0), [120.0, 560.0]);
    assert_eq!(widths(800.0, 1.0), [560.0, 120.0]);
    assert_eq!(widths(800.5, 1.0), [560.0, 120.5]);
    for share in [0.0, 0.3, 1.0] {
        assert_eq!(widths(360.0, share), [120.0, 120.0]);
        assert_eq!(widths(359.0, share), [119.0, 120.0]);
        assert_eq!(widths(300.0, share), [90.0, 90.0]);
    }
}

#[test]
fn unified_layout_ignores_the_split_share() {
    let mut view = split_view();
    view.set_unified(true);
    let area = Rect::new(17.0, 5.0, 801.0, 300.0);
    let default = diff_parts(area, &view, 8.0, None);
    for share in [0.0, 0.3, 0.5, 1.0] {
        assert_eq!(diff_parts(area, &view, 8.0, Some(share)), default);
    }
}
