//! 差异视图中的查找标记。

use super::*;

/// 将可见差异显示行换算为查找一侧的字符范围。
pub(crate) fn visible_find_range(
    app: &App,
    view: &DiffView,
    parts: &DiffParts,
    (pos, x): (f64, f32),
    side: usize,
) -> Option<(usize, usize)> {
    let lh = app.fonts.line_height;
    let visible = f64::from(parts.body.h / lh);
    let scroll = Scroll {
        rows: [
            view.side_scroll(LEFT, pos, visible),
            view.side_scroll(RIGHT, pos, visible),
        ],
        x,
    };
    let text = &view.side(side).text;
    let range = drawn_rows(view, parts.body, (scroll, None), pos, lh)
        .into_iter()
        .filter_map(|row| {
            let line = if row.side == side {
                view.line_at(side, row.row)?
            } else if side == LEFT {
                row.old_line?
            } else {
                return None;
            };
            let start = text.line_to_char(line);
            let part = match &view.rows[row.side][row.row] {
                SideRow::Line { part, .. } => *part,
                SideRow::Fold { .. } => return None,
            };
            let line_content = text.line_content(line);
            let content = line_content.slice();
            let width = parts.panes[row.side].text.w;
            let cols = if view.is_wrapping() {
                let breaks = view.breaks(side, line);
                breaks.range(part.min(breaks.rows() - 1), content.len_chars())
            } else {
                let tab = app.editor.active_tab_width();
                let left = ((x - DIFF_TEXT_PAD) / app.metrics.cell).floor().max(0.0) as usize;
                let right = ((x + width) / app.metrics.cell).ceil() as usize;
                let col = |cell| winc_core::text::cell_to_col(content, cell, tab);
                col(left)..col(right)
            };
            Some((start + cols.start, start + cols.end))
        })
        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
    let end = text.len_chars();
    let tail = text.line_to_char(text.len_lines() - 1) == end
        && pos + visible >= view.pos_of(side, view.rows[side].len() as f64);
    if tail {
        Some((range.map_or(end, |(from, _)| from), end))
    } else {
        range
    }
}

/// 按是否为当前匹配选择颜色，空匹配保留两个逻辑像素的宽度。
pub(super) fn mark(
    app: &App,
    frame: &mut Frame<'_>,
    range: (usize, usize),
    (x0, x1, y): (f32, f32, f32),
    clip: Rect,
) {
    let color = if app.bars.search.current_match() == Some(range) {
        app.palette.search_current
    } else {
        app.palette.search_match
    };
    let rect = Rect::new(x0, y + 1.0, (x1 - x0).max(2.0), app.fonts.line_height - 2.0);
    frame.rect_clipped(rect, 3.0, color, clip);
}

/// 差异没有为末尾空行分配显示行，该处的空匹配与光标一样绘制在最后一行下方。
pub(super) fn mark_empty_last_line(
    app: &App,
    frame: &mut Frame<'_>,
    view: &DiffView,
    parts: &DiffParts,
    searched: Option<(usize, usize)>,
    (scroll_x, ends): (f32, [f32; 2]),
) {
    let Some((side, base)) = searched else {
        return;
    };
    let text = &view.side(side).text;
    let end = text.len_chars();
    let line = text.len_lines() - 1;
    if text.line_to_char(line) == end && view.row_of(side, line) == view.rows[side].len() {
        let pos = base + end;
        if app.bars.search.matches_in(pos, pos).contains(&(pos, pos)) {
            let clip = parts.panes[side].text;
            let x = clip.x + DIFF_TEXT_PAD - scroll_x;
            mark(app, frame, (pos, pos), (x, x, ends[side]), clip);
        }
    }
}
