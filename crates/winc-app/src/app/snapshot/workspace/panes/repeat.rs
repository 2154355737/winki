//! 展开前台窗格时，两次按下之间布局改变后的连击识别：在文字上连击、双击标签和双击顶栏空白处。

use super::*;

/// 回归：两个窗格都有 short.rs。单击展开的左窗格中的这个标签，用键盘换到右窗格，再在原处单击
/// 落到右窗格的 short.rs 标签上：不是两下按在同一个窗格的同一个标签上，不切换。
#[test]
fn clicking_the_same_document_in_another_pane_does_not_toggle() {
    let dir = sample_folder("panes-expand-other-pane-tab");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.open_path(&dir.join("Dockerfile"));
    app.open_path(&dir.join("short.rs"));
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["a.txt", "Dockerfile", "short.rs"]);
    let first = app.hits.tabs.iter().find(|h| h.index == 2).unwrap().tab;
    app.run_action(Action::NextPane);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["short.rs"]);
    let second = app.hits.tabs.iter().find(|h| h.index == 0).unwrap().tab;
    let at = (first.x.max(second.x) + 8.0, first.y + first.h / 2.0);
    assert!(
        at.0 + 8.0 < first.right().min(second.right()),
        "{first:?} {second:?}"
    );
    app.focus_pane(left);
    paint(&mut app);

    app.pointer.last_click = None;
    click(&mut app, at);
    assert_eq!(app.editor.panes.focused, left);
    assert!(app.pointer.tab_press.is_some());
    app.run_action(Action::NextPane);
    paint(&mut app);
    click(&mut app, at);
    assert_eq!(app.editor.panes.focused, right);
    assert!(app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：按在压小的右窗格标签栏的空白处，用键盘换回左窗格，再在原处按下：第二次按下时右窗格
/// 换到前台、布局改变，仍和没有展开时一样识别为双击顶栏（双击已识别时顶栏的按下记录被取走）。
#[test]
fn a_title_bar_double_click_survives_the_layout_change() {
    for expand in [false, true] {
        let dir = sample_folder("panes-expand-title-double");
        let mut app = app_with(&dir.join("short.rs"), false);
        let left = app.editor.panes.focused;
        app.run_action(Action::SplitRight);
        let right = app.editor.panes.focused;
        app.focus_pane(left);
        if expand {
            app.run_action(Action::ToggleExpandedPane);
        }
        paint(&mut app);
        let tabs = pane_rect(&app, right).tabs;
        let at = (tabs.right() - 4.0, tabs.y + tabs.h / 2.0);
        app.pointer.title_click = None;
        click(&mut app, at);
        assert!(app.pointer.title_click.is_some(), "{expand}");
        app.run_action(Action::NextPane);
        paint(&mut app);
        assert_eq!(app.editor.panes.focused, left);
        app.on_mouse_move(at.0, at.1);
        app.on_mouse_down(MouseButton::Left);
        assert_eq!(app.editor.panes.focused, right, "{expand}");
        assert!(app.pointer.title_click.is_none(), "{expand}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 回归：在前台窗格的文字上单击，再按压小的窗格标签栏的空白处使它展开，然后在原处单击：落在
/// 另一个文档上，是单击，光标不选中词。
#[test]
fn a_click_after_the_title_bar_expands_a_pane_is_a_single_click() {
    let dir = sample_folder("panes-expand-title-then-text");
    let mut app = app_with(&dir.join("short.rs"), false);
    let left = app.editor.panes.focused;
    app.open_path(&dir.join("src/main.rs"));
    let other = app.editor.active().unwrap().id;
    app.run_action(Action::MoveToSplitRight);
    let right = app.editor.panes.focused;
    assert_ne!(right, left);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    // 右窗格展开时它第一行 `main` 上的一点；左窗格展开时这一点在左窗格的文字上。
    let text = app.layout.text;
    let at = (text.x + 40.0, text.y + app.fonts.line_height / 2.0);
    app.focus_pane(left);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["short.rs"]);
    let squeezed = pane_rect(&app, right);
    assert!(pane_rect(&app, left).editor.contains(at.0, at.1));
    let blank = (
        squeezed.tabs.right() - 4.0,
        squeezed.tabs.y + squeezed.tabs.h / 2.0,
    );

    app.pointer.last_click = None;
    click(&mut app, at);
    assert_eq!(app.editor.panes.focused, left);
    app.pointer.title_click = None;
    click(&mut app, blank);
    // 按下到了顶栏的处理。
    assert!(app.pointer.title_click.is_some());
    assert_eq!(app.editor.panes.focused, right);
    assert!(pane_rect(&app, right).whole.w > PANE_MIN);
    paint(&mut app);
    click(&mut app, at);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.id, other);
    assert_eq!(doc.selection.anchor, doc.selection.head);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：上下拆分，双击下面窗格的普通标签开启展开，它向上长大，原处已是它的文字；双击时限内
/// 在原处再按：是单击，不选中整行。
#[test]
fn a_click_after_a_tab_double_click_expands_the_pane_is_a_single_click() {
    let dir = sample_folder("panes-expand-tab-then-text");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitDown);
    let bottom = app.editor.panes.focused;
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), &text).unwrap();
    app.open_path(&dir.join("long.txt"));
    app.run_action(Action::CloseOtherTabs);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["long.txt"]);
    // 标签上、文字那一列里的一点：展开后它在文字上，不在行号上。
    let hit = &app.hits.tabs[0];
    let at = (app.layout.text.x + 20.0, hit.tab.y + hit.tab.h / 2.0);
    assert!(hit.tab.contains(at.0, at.1) && !hit.close.contains(at.0, at.1));
    app.pointer.last_click = None;
    click(&mut app, at);
    click(&mut app, at);
    assert!(app.editor.panes.expanded);
    paint(&mut app);
    assert!(pane_rect(&app, bottom).editor.contains(at.0, at.1));
    click(&mut app, at);
    assert!(app.editor.panes.expanded);
    assert_eq!(app.editor.panes.focused, bottom);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection.anchor, doc.selection.head);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：左窗格展开时在一处单击，用键盘换到右窗格（它展开后这一处是它的文字），双击时限内在
/// 原处再按：是单击，不选中词。
#[test]
fn a_click_after_the_next_split_expands_is_a_single_click() {
    let dir = sample_folder("panes-expand-next-then-text");
    let mut app = app_with(&dir.join("short.rs"), false);
    let left = app.editor.panes.focused;
    app.open_path(&dir.join("src/main.rs"));
    let other = app.editor.active().unwrap().id;
    app.run_action(Action::MoveToSplitRight);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    // 右窗格展开时它第一行 `main` 上的一点；左窗格展开时这一点在左窗格的文字上。
    let text = app.layout.text;
    let at = (text.x + 40.0, text.y + app.fonts.line_height / 2.0);
    app.focus_pane(left);
    paint(&mut app);
    assert!(pane_rect(&app, left).editor.contains(at.0, at.1));

    app.pointer.last_click = None;
    click(&mut app, at);
    app.run_action(Action::NextPane);
    paint(&mut app);
    click(&mut app, at);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.id, other);
    assert_eq!(doc.selection.anchor, doc.selection.head);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 左窗格只有一个标签 a.txt（`preview` 时是预览标签），右窗格展开；返回左窗格和按在它标签栏
/// 左端那个标签上的一点。
fn shrunk_left_tab(app: &mut App, dir: &Path, preview: bool) -> (PaneId, (f32, f32)) {
    app.config.preview_on_click = Some(true);
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    if preview {
        app.preview_path(&dir.join("a.txt"));
    } else {
        app.open_path(&dir.join("a.txt"));
    }
    app.run_action(Action::CloseOtherTabs);
    paint(app);
    assert_eq!(tab_names(app), ["a.txt"]);
    assert_eq!(app.preview_index().is_some(), preview);
    app.focus_pane(right);
    app.run_action(Action::ToggleExpandedPane);
    paint(app);
    let tabs = pane_rect(app, left).tabs;
    (left, (tabs.x + 20.0, tabs.y + tabs.h / 2.0))
}

/// 回归：右窗格展开时双击压小的左窗格里的预览标签：第一下松开时左窗格展开、位置变了，第二下
/// 按在同一个标签上，仍和没有展开时一样保留这个标签。
#[test]
fn double_clicking_a_preview_tab_in_a_shrunk_pane_keeps_it() {
    let dir = sample_folder("panes-expand-shrunk-preview");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (left, at) = shrunk_left_tab(&mut app, &dir, true);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN);
    app.pointer.last_click = None;
    click(&mut app, at);
    assert_eq!(app.editor.panes.focused, left);
    assert!(pane_rect(&app, left).whole.w > PANE_MIN);
    assert!(app.preview_index().is_some());
    paint(&mut app);
    click(&mut app, at);
    assert_eq!(app.preview_index(), None);
    assert!(app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 同上，标签是普通标签：两下之间位置变了，不切换展开，左窗格仍展开着。
#[test]
fn double_clicking_a_normal_tab_in_a_shrunk_pane_does_not_toggle() {
    let dir = sample_folder("panes-expand-shrunk-normal");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (left, at) = shrunk_left_tab(&mut app, &dir, false);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN);
    app.pointer.last_click = None;
    click(&mut app, at);
    paint(&mut app);
    click(&mut app, at);
    assert!(app.editor.panes.expanded);
    assert_eq!(app.editor.panes.focused, left);
    assert!(pane_rect(&app, left).whole.w > PANE_MIN);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 同上，两下之间在别处按了一下：不是双击，预览标签不保留。
#[test]
fn a_press_elsewhere_between_two_tab_clicks_keeps_nothing() {
    let dir = sample_folder("panes-expand-shrunk-between");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (left, at) = shrunk_left_tab(&mut app, &dir, true);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN);
    app.pointer.last_click = None;
    click(&mut app, at);
    paint(&mut app);
    let text = pane_rect(&app, left).editor;
    click(&mut app, (text.x + 40.0, text.y + 40.0));
    click(&mut app, at);
    assert!(app.preview_index().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：右窗格展开时单击压小的左窗格里的预览标签，左窗格展开；双击时限内用命令退出展开，
/// 窗格又移动了；再在这个标签上离开几个像素处单击：和没有展开时一样不算双击，标签仍是预览。
#[test]
fn a_tab_click_after_the_layout_moves_again_is_a_single_click() {
    let dir = sample_folder("panes-expand-shrunk-then-off");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (left, at) = shrunk_left_tab(&mut app, &dir, true);
    app.pointer.last_click = None;
    click(&mut app, at);
    assert!(pane_rect(&app, left).whole.w > PANE_MIN);
    app.run_action(Action::ToggleExpandedPane);
    assert!(!app.editor.panes.expanded);
    paint(&mut app);
    let near = (at.0 + 8.0, at.1);
    assert!(app.hits.tabs[0].tab.contains(near.0, near.1));
    click(&mut app, near);
    assert!(app.preview_index().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：编辑区窄得放不下展开（左右拆分时卡片宽 311），展开前台窗格时双击另一个窗格的预览
/// 标签和文字：窗格都没有动，和没有展开时一样保留标签、选中词。
#[test]
fn where_nothing_moves_a_double_click_in_the_other_pane_is_kept() {
    let dir = sample_folder("panes-expand-too-small");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.frame.renderer = Some(offscreen(&app, (620.0, 820.0), SCALE));
    let (left, at) = shrunk_left_tab(&mut app, &dir, true);
    assert_eq!(app.panes.card.unwrap().w, 311.0);
    let rects = app.panes.rects.clone();
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert_eq!(app.panes.rects, rects);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);

    double_click(&mut app, at);
    assert_eq!(app.editor.panes.focused, left);
    assert_eq!(app.preview_index(), None);

    // 文字：`fn main` 的 `fn` 上一点。
    app.run_action(Action::NextPane);
    paint(&mut app);
    let text = app.with_pane(left, |app| app.layout.text);
    let word = (text.x + 4.0, text.y + app.fonts.line_height / 2.0);
    double_click(&mut app, word);
    assert_eq!(app.editor.panes.focused, left);
    assert!(app.editor.panes.expanded);
    let doc = app.editor.active().unwrap();
    assert_ne!(doc.selection.anchor, doc.selection.head);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：展开前台窗格时按在分隔线上，松开前指针移动了 1 像素（触控板上常见），双击时限内在
/// 原处再按：仍是双击分隔线，展开随之退出，两侧各占一半。
#[test]
fn a_divider_double_click_with_a_one_pixel_drag_resets_it() {
    let dir = sample_folder("panes-expand-divider-double");
    let mut app = app_with(&dir.join("short.rs"), false);
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    app.focus_pane(left);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let line = app.panes.dividers[0].line;
    let at = (line.x + line.w / 2.0, line.y + line.h / 2.0);
    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(at.0 + 1.0, at.1);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.editor.panes.expanded);
    assert_ne!(app.editor.panes.tree.share_mut(0).copied(), Some(0.5));
    paint(&mut app);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.editor.panes.expanded);
    assert_eq!(app.editor.panes.tree.share_mut(0).copied(), Some(0.5));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：卡片宽 1000，左右两侧已拖到 839 和 160。右窗格展开时单击压小的左窗格里的预览标签，左
/// 窗格展开；用命令退出展开，排出的位置恰好不变；再在这个标签上离开几个像素处单击：已退出展开，
/// 和没有展开时一样按位置判断，不算双击，标签仍是预览。
#[test]
fn after_leaving_the_mode_a_tab_click_is_judged_by_position() {
    let dir = sample_folder("panes-expand-off-same-rects");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.frame.renderer = Some(offscreen(&app, (1309.0, 820.0), SCALE));
    let (left, at) = shrunk_left_tab(&mut app, &dir, true);
    assert_eq!(app.panes.card.unwrap().w, 1000.0);
    let right = app.editor.panes.focused;
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let by = 839.0 - pane_rect(&app, left).whole.w;
    drag_divider(&mut app, 0, by);
    paint(&mut app);
    assert_eq!(pane_rect(&app, left).whole.w, 839.0);
    assert_eq!(pane_rect(&app, right).whole.w, PANE_MIN);
    app.focus_pane(right);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN);

    app.pointer.last_click = None;
    click(&mut app, at);
    assert_eq!(pane_rect(&app, left).whole.w, 839.0);
    let rects = app.panes.rects.clone();
    app.run_action(Action::ToggleExpandedPane);
    assert!(!app.editor.panes.expanded);
    assert_eq!(app.panes.rects, rects);
    paint(&mut app);
    let near = (at.0 + 8.0, at.1);
    assert!(app.hits.tabs[0].tab.contains(near.0, near.1));
    click(&mut app, near);
    assert!(app.preview_index().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
