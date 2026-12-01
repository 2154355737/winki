use super::*;
use crate::view::tooltip::TIP_LINE;

#[test]
fn single_line_cards_match_a_single_row_menu() {
    // 行高 20 的说明与行高 24 的菜单项，单行时卡片都高 34。
    assert_eq!(2.0 * pad_y(20.0) + 20.0, 2.0 * POPUP_PAD + ROW);
    assert_eq!(2.0 * pad_y(TIP_LINE) + TIP_LINE, 34.0);
    assert_eq!(FOOTER_PAD + ROW / 2.0, LINE_CENTER);
}

#[test]
fn rules_sit_halfway_between_text_boxes() {
    for scale in [1.0, 2.0] {
        for (above, below) in [(10.0, 20.0), (10.3, 21.7), (3.26, 13.69)] {
            let y = rule_y(above, below, scale);
            let middle = (above + below) / 2.0;
            assert!(
                (y + 0.5 - middle).abs() <= 0.5 / scale,
                "{above} {below} {y}"
            );
            assert_eq!((y * scale).fract(), 0.0);
        }
    }
}

#[test]
fn card_edges_land_on_line_boundaries() {
    // 细边框画在卡片矩形之外，外沿落在行的边界上。
    assert_eq!(edge_below(64.0) - EDGE, 64.0);
    assert_eq!(edge_above(46.0) + EDGE, 46.0);
}
