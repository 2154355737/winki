//! 日志模块的测试：提交时间的显示和本地时间的换算，改动的文件按目录分组的排法，以及标题栏与
//! 各栏对齐。

use super::*;

/// 日志标签的标题，测试中与 [`log_title`] 在默认语言下的结果比较。
#[cfg(unix)]
pub(crate) const LOG_TITLE: &str = "Git 日志";

#[test]
fn local_text_converts_with_the_offset() {
    let at = naive_seconds("2026-10-26 14:32").unwrap() - 8 * 3600;
    assert_eq!(local_text(at, 8 * 3600), "2026-10-26 14:32");
    assert_eq!(local_text(at, 0), "2026-10-26 06:32");
    assert_eq!(civil_from_days(days_from_civil(2000, 2, 29)), (2000, 2, 29));
}

#[test]
fn civil_dates_round_trip() {
    for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (2026, 10, 26), (2026, 12, 31)] {
        assert_eq!(civil_from_days(days_from_civil(y, m, d)), (y, m, d));
    }
    assert_eq!(days_from_civil(1970, 1, 2), 1);
}

/// 当前文本的行号换算成 `HEAD` 中的行号：改动之后的按增减的行数平移，改动里的换成这段在
/// `HEAD` 中的开头，新加的行换成它前面的一行。
#[test]
fn caret_lines_map_back_to_head() {
    use super::filter::head_line;
    use winc_core::diff::LineHunk;
    // 第 2 行后插入两行（新 2..4），原第 6 行改成两行（旧 6..7，新 8..10）。
    let hunks = [
        LineHunk {
            old: 2..2,
            new: 2..4,
        },
        LineHunk {
            old: 6..7,
            new: 8..10,
        },
    ];
    assert_eq!(head_line(&hunks, 1), 1);
    assert_eq!(head_line(&hunks, 2), 1);
    assert_eq!(head_line(&hunks, 3), 1);
    assert_eq!(head_line(&hunks, 5), 3);
    assert_eq!(head_line(&hunks, 9), 6);
    assert_eq!(head_line(&hunks, 10), 7);
}

/// 标题栏三段分别与分支面板、提交列表、详情一栏同宽同列。
#[test]
fn log_headers_follow_the_three_panes() {
    let editor = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let parts = log_parts(editor, (None, 1.0), (None, 1.0));
    assert!(!parts.stacked);
    assert!(parts.branches.w > 0.0);
    assert_eq!(parts.branches_header.w, parts.branches.w);
    assert_eq!(parts.branches_header.x, parts.branches.x);
    assert_eq!(parts.list_header.w, parts.list.w);
    assert_eq!(parts.list_header.x, parts.list.x);
    assert_eq!(parts.details_header.w, parts.details.w);
    assert_eq!(parts.details_header.x, parts.details.x);
    assert_eq!(parts.branches_header.bottom(), parts.branches.y);
    assert_eq!(parts.list_header.bottom(), parts.list.y);
    assert!(parts.refresh_button().x >= parts.list_header.x);
    assert!(parts.refresh_button().right() <= parts.list_header.right());
    assert!(parts.details_toggle().x >= parts.details_header.x);
    assert!(parts.details_toggle().right() <= parts.details_header.right());
    assert!(parts.branches_button().right() <= parts.list.x);
    assert!(parts.search().x >= parts.list_header.x);
    assert!(parts.branch_search().w > 0.0);
    assert!(parts.branch_search().right() <= parts.branches_header.right());
}

/// 分支面板关着时搜索框消失，开关回到列表标题栏左边。
#[test]
fn a_closed_branch_panel_moves_the_toggle_into_the_list_header() {
    let editor = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let parts = log_parts(editor, (None, 1.0), (None, 0.0));
    assert_eq!(parts.branches.w, 0.0);
    assert_eq!(parts.branches_header.w, 0.0);
    assert_eq!(parts.branch_search().w, 0.0);
    assert!(parts.branches_button().x >= parts.list_header.x);
    assert!(parts.branches_button().right() <= parts.search().x);
}

/// 详情收起或上下排列时刷新留在列表标题栏，开关仍在该栏最右边。
#[test]
fn hiding_or_stacking_details_keeps_refresh_in_the_list_header() {
    let hidden = log_parts(Rect::new(0.0, 0.0, 1200.0, 800.0), (None, 0.0), (None, 1.0));
    assert_eq!(hidden.details_header.w, 0.0);
    assert!(hidden.refresh_button().x >= hidden.list_header.x);
    assert!(hidden.refresh_button().right() <= hidden.details_toggle().x);
    assert!(hidden.details_toggle().right() <= hidden.list_header.right());

    let stacked = log_parts(Rect::new(0.0, 0.0, 600.0, 800.0), (None, 1.0), (None, 1.0));
    assert!(stacked.stacked);
    assert_eq!(stacked.details_header.w, 0.0);
    assert!(stacked.refresh_button().x >= stacked.list_header.x);
    assert!(stacked.refresh_button().right() <= stacked.details_toggle().x);
    assert!(stacked.details_toggle().right() <= stacked.list_header.right());
}

/// 分支面板最窄时搜索框变窄，不超出标题栏。
#[test]
fn a_narrow_branch_panel_shrinks_the_branch_search() {
    let parts = log_parts(
        Rect::new(0.0, 0.0, 1200.0, 800.0),
        (None, 1.0),
        (Some(140.0), 1.0),
    );
    assert_eq!(parts.branches.w, 140.0);
    let search = parts.branch_search();
    assert!(search.w > 0.0);
    assert!(search.right() <= parts.branches_header.right());
}

/// 开合动画途中三段标题仍与各栏对齐。
#[test]
fn headers_stay_aligned_while_the_panes_animate() {
    let parts = log_parts(Rect::new(0.0, 0.0, 1200.0, 800.0), (None, 0.5), (None, 0.5));
    assert_eq!(parts.branches_header.w, parts.branches.w);
    assert_eq!(parts.list_header.w, parts.list.w);
    assert_eq!(parts.details_header.w, parts.details.w);
    assert_eq!(
        parts.branches_header.x + parts.branches_header.w,
        parts.list_header.x
    );
    assert_eq!(
        parts.list_header.x + parts.list_header.w,
        parts.details_header.x
    );
}
