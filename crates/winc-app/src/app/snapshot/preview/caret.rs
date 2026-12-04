//! Markdown 预览中可编辑光标的移动动画：复用编辑区 smoothCaretMovement 的曲线和时长。

use super::*;

use crate::app::Focus;
use crate::app::animation::CaretTarget;
use crate::app::scroll::{PaneGlide, ScrollTarget};
use crate::keymap::Action;
use winc_config::SmoothCaret;
use winit::event::Ime;

/// 返回预览光标的目标矩形（窗口坐标），与绘制时使用的矩形相同。
fn caret_target(app: &App) -> Rect {
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let (x, y, h) = laid.caret_point(app.live_caret_source().unwrap()).unwrap();
    Rect::new(
        laid.left + x,
        app.preview.markdown.area.y - app.preview.markdown.scroll() + y,
        2.0,
        h,
    )
}

/// 打开只能预览的文档并显示可编辑光标，开启平滑光标。
fn animated_doc(name: &str, text: &str, style: SmoothCaret) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.set_smooth_caret(style);
    app.focus = Focus::Editor;
    app.start_live_editing();
    (app, dir)
}

/// 向右移动一格并绘制一帧。
fn move_right(app: &mut App) {
    app.run(winc_editor::Command::MoveRight {
        word: false,
        extend: false,
    });
    paint(app);
}

#[test]
fn a_disabled_smooth_caret_moves_the_preview_caret_without_animation() {
    let (mut app, dir) = animated_doc("md-caret-off", "甲乙丙\n", SmoothCaret::Off);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());
    let before = caret_target(&app);
    move_right(&mut app);
    // 光标直接落在目标处，不建立动画状态。
    assert!(app.motion.preview_caret_motion.is_none());
    let after = caret_target(&app);
    assert!(after.x > before.x);
    assert_eq!(app.ime.cursor, Some(after));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turning_animations_off_disables_the_preview_caret_motion() {
    let (mut app, dir) = animated_doc("md-caret-no-animations", "甲乙丙\n", SmoothCaret::Snappy);
    app.config.ui_animations = Some(false);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    move_right(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turning_smooth_caret_off_clears_the_preview_motion() {
    let (mut app, dir) = animated_doc("md-caret-turn-off", "甲乙丙\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    move_right(&mut app);
    assert!(app.motion.preview_caret_motion.is_some());
    app.set_smooth_caret(SmoothCaret::Off);
    assert!(app.motion.preview_caret_motion.is_none());
    paint(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_preview_caret_animates_with_the_editor_curves() {
    for (name, style) in [
        ("md-caret-snappy", SmoothCaret::Snappy),
        ("md-caret-gliding", SmoothCaret::Gliding),
    ] {
        let (mut app, dir) = animated_doc(name, "甲乙丙\n", style);
        put_caret(&mut app, "甲", true);
        paint(&mut app);
        assert!(app.motion.preview_caret_motion.is_some(), "{name}");
        move_right(&mut app);
        let motion = app.motion.preview_caret_motion.unwrap();
        assert!(motion.moving(), "{name}");
        // 输入法候选框对齐目标位置，不随滑动中的光标移动。
        assert_eq!(app.ime.cursor, Some(caret_target(&app)), "{name}");
        // 拨过完整时长后再画一帧：动画结束，光标停在目标处。
        app.motion
            .preview_caret_motion
            .as_mut()
            .unwrap()
            .seek(std::time::Duration::from_secs(1));
        paint(&mut app);
        let motion = app.motion.preview_caret_motion.unwrap();
        assert!(!motion.moving(), "{name}");
        let (from, to) = motion.span();
        assert_eq!(from, to, "{name}");
        assert_eq!(to, caret_target(&app), "{name}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_second_preview_move_continues_from_the_painted_position() {
    let (mut app, dir) = animated_doc("md-caret-run", "甲乙丙丁\n", SmoothCaret::Gliding);
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    let start = app.motion.preview_caret_motion.unwrap().span().0;
    move_right(&mut app);
    let first_target = app.motion.preview_caret_motion.unwrap().span().1;
    assert!(first_target.x > start.x);
    // 让第一次移动停在中途：Gliding 曲线在四分之一时长处约走完四成距离。
    app.motion
        .preview_caret_motion
        .as_mut()
        .unwrap()
        .seek(std::time::Duration::from_millis(30));
    let doc = app.editor.active().unwrap().id;
    let source = app.live_caret_source().unwrap();
    let mid = app.advance_preview_caret(CaretTarget::new(doc, source, first_target, false));
    assert!(
        mid.x > start.x + 0.5 && mid.x < first_target.x - 0.5,
        "{mid:?}"
    );
    // 再一次移动从画面上的位置继续，不回退到第一次移动的起点。
    move_right(&mut app);
    let motion = app.motion.preview_caret_motion.unwrap();
    let (from, to) = motion.span();
    assert!(from.x > start.x + 0.5, "{from:?} {start:?}");
    assert!(to.x > from.x, "{from:?} {to:?}");
    assert!(motion.moving());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 有选区、预览选区、组字或焦点不在编辑区时，不在预览中建立光标的移动动画。
#[test]
fn the_preview_caret_does_not_animate_while_blocked() {
    let (mut app, dir) = animated_doc("md-caret-guards", "甲乙丙丁\n", SmoothCaret::Snappy);
    put_caret(&mut app, "甲", true);
    paint(&mut app);

    // 文档中有选区。
    let doc = app.editor.active_mut().unwrap();
    doc.selection = winc_core::Selection::new(0, 2);
    paint(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());

    // 预览中有选区。
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(2);
    app.preview.markdown.selection = Some((0, 1));
    paint(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());
    app.preview.markdown.selection = None;
    paint(&mut app);
    move_right(&mut app);
    assert!(app.motion.preview_caret_motion.is_some_and(|m| m.moving()));

    // 输入法组字。
    app.on_ime(Ime::Preedit("ni".into(), None));
    paint(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());
    app.ime.preedit.clear();
    paint(&mut app);
    move_right(&mut app);
    assert!(app.motion.preview_caret_motion.is_some_and(|m| m.moving()));

    // 焦点不在编辑区。
    app.focus = Focus::Tree;
    paint(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());
    app.focus = Focus::Editor;
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_vim_shaped_caret_does_not_animate_in_the_preview() {
    let (mut app, dir) = animated_doc("md-caret-vim", "甲乙丙\n", SmoothCaret::Snappy);
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    assert!(app.vim_caret().is_some());
    assert!(app.motion.preview_caret_motion.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 按住块把手或拖动块期间，光标直接画在目标处。
#[test]
fn dragging_a_block_does_not_animate_the_preview_caret() {
    use crate::app::preview::markdown::drag::Element;

    let (mut app, dir) = animated_doc("md-caret-drag", "甲\n\n乙\n\n丙\n", SmoothCaret::Snappy);
    app.config.markdown_drag = Some(true);
    put_caret(&mut app, "甲", true);
    settle(&mut app);
    assert!(app.motion.preview_caret_motion.is_some());

    // 把鼠标移到第一块，再移到它的把手上。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[0];
    let height = laid.blocks[0].block.height;
    app.on_mouse_move(laid.left + 30.0, top + height / 2.0);
    paint(&mut app);
    let rect = app
        .preview
        .markdown
        .handle_rect(&app, Element::Block(0))
        .expect("应显示把手");
    let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_move(x, y);
    paint(&mut app);

    // 按住把手：不建立动画。
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    assert!(app.preview.markdown.drag.press.is_some());
    assert!(app.motion.preview_caret_motion.is_none());

    // 移动超过阈值形成拖动：仍然不建立动画。
    let top = app.preview.markdown.block_top(2).unwrap();
    app.on_mouse_move(x, top - 4.0);
    paint(&mut app);
    assert!(app.preview.markdown.drag.session.is_some());
    assert!(app.motion.preview_caret_motion.is_none());

    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Markdown 面板的跳转/打字机过渡算作跟随滚动，普通滚动不算。
#[test]
fn markdown_pane_glides_are_treated_as_following_scroll() {
    let (mut app, dir) = animated_doc("md-caret-follow", "甲乙丙\n", SmoothCaret::Snappy);
    assert!(!app.markdown_caret_scrolls());
    app.scroll.pane_glides.push(PaneGlide {
        target: ScrollTarget::Markdown,
        from: 0.0,
        clock: crate::app::Clock::frozen(
            std::time::Duration::from_millis(10),
            std::time::Duration::from_millis(120),
        ),
    });
    assert!(app.markdown_caret_scrolls());
    app.scroll.pane_glides.clear();
    assert!(!app.markdown_caret_scrolls());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 后台窗格绘制时不能清掉前台预览光标的动画：拆分窗格后仍应继续滑动。
#[test]
fn a_background_pane_does_not_clear_the_foreground_preview_caret_animation() {
    let (mut app, dir) = animated_doc("md-caret-panes", "甲乙丙\n", SmoothCaret::Snappy);
    app.run_action(Action::SplitRight);
    paint(&mut app);
    // 拆分改变了预览宽度，等块的过渡结束，后面只测光标自身的移动。
    std::thread::sleep(std::time::Duration::from_millis(200));
    paint(&mut app);
    // 拆分后重新进入实时编辑：前台预览要像单窗格一样建立可编辑光标。
    app.start_live_editing();
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    paint(&mut app);
    move_right(&mut app);
    app.motion
        .preview_caret_motion
        .as_mut()
        .unwrap()
        .seek(std::time::Duration::from_millis(30));
    assert!(app.motion.preview_caret_motion.is_some_and(|m| m.moving()));

    // 前台与后台窗格都会绘制；后台窗格不能清掉前台正在进行的动画。
    paint(&mut app);
    assert!(
        app.motion.preview_caret_motion.is_some_and(|m| m.moving()),
        "后台窗格清掉了前台的光标动画"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 分栏预览只画镜像的竖线，不建立可编辑光标的动画；编辑区与预览的动画状态互不覆盖。
#[test]
fn split_preview_keeps_editor_and_preview_caret_motion_separate() {
    let (mut app, dir) = live_doc("md-caret-split", "甲乙丙\n");
    app.set_preview_mode(PreviewMode::Split);
    app.set_smooth_caret(SmoothCaret::Snappy);
    app.focus = Focus::Editor;
    put_caret(&mut app, "甲", true);
    settle(&mut app);
    move_right(&mut app);
    assert!(app.motion.caret_motion.is_some());

    let doc = app.editor.active().unwrap().id;
    let source = app.live_caret_source().unwrap();
    let target = Rect::new(10.0, 20.0, 2.0, 10.0);
    let next = Rect::new(30.0, 20.0, 2.0, 10.0);
    assert_eq!(
        app.advance_preview_caret(CaretTarget::new(doc, source, target, false)),
        target
    );
    assert_eq!(
        app.advance_preview_caret(CaretTarget::new(doc, source + 1, next, false)),
        target
    );
    assert!(app.motion.preview_caret_motion.is_some());
    // 分栏的预览不是可编辑预览：绘制一帧只清掉预览的动画，编辑区的保留。
    paint(&mut app);
    assert!(app.motion.preview_caret_motion.is_none());
    assert!(app.motion.caret_motion.is_some());

    // 清除其中一个不影响另一个。
    assert_eq!(
        app.advance_preview_caret(CaretTarget::new(doc, source, target, false)),
        target
    );
    app.preview_caret_hidden();
    assert!(app.motion.preview_caret_motion.is_none());
    assert!(app.motion.caret_motion.is_some());
    assert_eq!(
        app.advance_preview_caret(CaretTarget::new(doc, source, target, false)),
        target
    );
    app.caret_hidden();
    assert!(app.motion.caret_motion.is_none());
    assert!(app.motion.preview_caret_motion.is_some());

    let _ = std::fs::remove_dir_all(&dir);
}
