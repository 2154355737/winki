//! Git 模块的绘制：提交视图、日志标签、行号栏改动的卡片、文件里的合并冲突。
//!
//! 提交视图在侧栏，日志标签占一个编辑器标签页，改动卡片浮在编辑区上，合并冲突画在文件内容里。
//! 要画的数据（状态、日志、选中的提交、冲突位置）都在 `crate::app::git` 的字段里，这里只读取
//! 和绘制，并把可点击的范围写回 `App`。

pub(super) mod changes;
pub(super) mod commit;
pub(super) mod log;
pub(super) mod merge;
pub(super) mod panel;
pub(super) mod picker;

use cpui_render::{Color, Font, Frame, Rect};
use winc_editor::git::Branch;

use super::ui_text_small;
use crate::app::App;
use crate::theme::Palette;

/// 分支名与领先/落后计数之间的间距（逻辑像素）。
pub(super) const BRANCH_TRACK_GAP: f32 = 8.0;

/// 相对上游的一侧：落后是要拉的提交，领先是要推的提交。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrackSide {
    /// 落后上游（incoming）。
    Behind,
    /// 领先上游（outgoing）。
    Ahead,
}

/// 计数文案的一段：落后或领先各画一次，分叉时先落后再领先。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrackPart {
    pub text: String,
    pub side: TrackSide,
}

/// 相对上游的计数：没有差异时为空；只领先或只落后各一段，两边都有时是 `↓N` 再 `↑M`。
pub(crate) fn branch_track_parts(ahead: u32, behind: u32) -> Vec<TrackPart> {
    match (behind, ahead) {
        (0, 0) => Vec::new(),
        (0, ahead) => vec![TrackPart {
            text: format!("↑{ahead}"),
            side: TrackSide::Ahead,
        }],
        (behind, 0) => vec![TrackPart {
            text: format!("↓{behind}"),
            side: TrackSide::Behind,
        }],
        (behind, ahead) => vec![
            TrackPart {
                text: format!("↓{behind}"),
                side: TrackSide::Behind,
            },
            TrackPart {
                text: format!("↑{ahead}"),
                side: TrackSide::Ahead,
            },
        ],
    }
}

/// 本地分支相对上游的计数；没有差异时为空。
pub(super) fn branch_track(branch: &Branch) -> Vec<TrackPart> {
    branch_track_parts(u32::from(branch.ahead), u32::from(branch.behind))
}

/// 落后用 Git 修改的蓝色，领先用 Git 新增的绿色；浅色、深色各套主题里本来就是蓝和绿。
pub(crate) fn branch_track_ink(p: &Palette, side: TrackSide) -> Color {
    match side {
        TrackSide::Behind => p.git_modified,
        TrackSide::Ahead => p.git_added,
    }
}

/// 各段与段间空格的总宽度（逻辑像素）；没有计数时为 0。
pub(crate) fn branch_track_width(frame: &mut Frame<'_>, size: f32, parts: &[TrackPart]) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    let font = Font::ui(size);
    let mut width = 0.0;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            width += frame.measure(font, " ");
        }
        width += frame.measure(font, &part.text);
    }
    width
}

/// 从 `x` 起绘制领先/落后计数，落后蓝色、领先绿色，段与段之间一个空格；返回末尾的 x。
pub(crate) fn draw_branch_track(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    row: Rect,
    parts: &[TrackPart],
    clip: Rect,
) -> f32 {
    draw_branch_track_faded(frame, app, x, row, parts, clip, 1.0)
}

/// 同 [`draw_branch_track`]，颜色乘以 `alpha`（状态栏淡入淡出时用）。
pub(crate) fn draw_branch_track_faded(
    frame: &mut Frame<'_>,
    app: &App,
    mut x: f32,
    row: Rect,
    parts: &[TrackPart],
    clip: Rect,
    alpha: f32,
) -> f32 {
    let font = Font::ui(app.fonts.ui_small);
    let p = &*app.palette;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            x += frame.measure(font, " ");
        }
        let ink = branch_track_ink(p, part.side);
        x = ui_text_small(
            frame,
            app,
            x,
            row,
            &part.text,
            ink.alpha(ink.a * alpha),
            clip,
        );
    }
    x
}

#[cfg(test)]
mod tests {
    use super::{TrackSide, branch_track_ink, branch_track_parts};
    use crate::theme::{DARK, LIGHT};

    fn texts(ahead: u32, behind: u32) -> Vec<String> {
        branch_track_parts(ahead, behind)
            .into_iter()
            .map(|p| p.text)
            .collect()
    }

    fn sides(ahead: u32, behind: u32) -> Vec<TrackSide> {
        branch_track_parts(ahead, behind)
            .into_iter()
            .map(|p| p.side)
            .collect()
    }

    #[test]
    fn branch_track_follows_picker_rules() {
        assert!(branch_track_parts(0, 0).is_empty());
        assert_eq!(texts(3, 0), ["↑3"]);
        assert_eq!(sides(3, 0), [TrackSide::Ahead]);
        assert_eq!(texts(0, 2), ["↓2"]);
        assert_eq!(sides(0, 2), [TrackSide::Behind]);
        assert_eq!(texts(1, 4), ["↓4", "↑1"]);
        assert_eq!(sides(1, 4), [TrackSide::Behind, TrackSide::Ahead]);
        // Status 用 u32，计数可以超过 Branch 的 u16。
        assert_eq!(texts(70_000, 0), ["↑70000"]);
    }

    #[test]
    fn branch_track_inks_are_git_blue_and_green() {
        for p in [&LIGHT, &DARK] {
            let behind = branch_track_ink(p, TrackSide::Behind);
            let ahead = branch_track_ink(p, TrackSide::Ahead);
            assert_eq!(behind, p.git_modified);
            assert_eq!(ahead, p.git_added);
            assert_ne!(behind, ahead);
        }
    }
}
