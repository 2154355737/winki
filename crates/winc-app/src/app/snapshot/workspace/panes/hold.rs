//! 展开前台窗格时按下保持的布局在什么时候结束：保持的窗格被关掉、按下交给了系统的窗口菜单。

use super::*;

/// 回归：上中下三个窗格，上面的 A 展开。中键按住中间窗格 B 的文字（保持 A 展开），用键盘换到
/// A 并关掉它唯一的标签，A 随之合并掉；中键仍按着，左键按在压小的 C 的一行上：这次按下按屏幕
/// 上的布局处理，光标落在按下的那一行。
#[test]
fn a_press_after_the_held_pane_is_closed_is_handled_in_the_layout_on_screen() {
    let dir = sample_folder("panes-expand-hold-closed");
    let mut app = app_with(&dir.join("short.rs"), false);
    let a = app.editor.panes.focused;
    app.run_action(Action::SplitDown);
    let b = app.editor.panes.focused;
    app.run_action(Action::SplitDown);
    let c = app.editor.panes.focused;
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), &text).unwrap();
    app.open_path(&dir.join("long.txt"));
    app.run_action(Action::CloseOtherTabs);
    app.focus_pane(a);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert_eq!(pane_rect(&app, c).whole.h, PANE_MIN);

    let at = text_point(&mut app, b, 0.5);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Middle);
    assert_eq!(app.editor.panes.focused, b);
    app.run_action(Action::PreviousPane);
    assert_eq!(app.editor.panes.focused, a);
    app.run_action(Action::CloseTab);
    assert!(app.panes.rects.iter().all(|r| r.id != a));
    paint(&mut app);

    let at = line_point(&mut app, c, 1.0);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, c);
    assert_eq!(caret_line(&app), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：右键按在压小的窗格标签栏的空白处，弹出系统的窗口菜单：菜单收走这次按下的松开，保持
/// 的布局当即结束，这个窗格展开。
#[test]
fn a_press_handed_to_the_window_menu_ends_the_hold() {
    let dir = sample_folder("panes-expand-window-menu");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.window.controls = true;
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let squeezed = pane_rect(&app, right);
    assert_eq!(squeezed.whole.w, PANE_MIN);
    // 窗口按钮占去了标签栏的一部分：取其中一处空白。
    let tabs = squeezed.tabs;
    let y = tabs.y + tabs.h / 2.0;
    let x = (0..tabs.w as usize)
        .map(|i| tabs.x + i as f32)
        .find(|&x| app.over_title_bar(x, y))
        .unwrap();
    let at = (x, y);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Right);
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.editor.panes.focused, right);
    assert!(pane_rect(&app, right).whole.w > PANE_MIN);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 左键按住压小的窗格的文字（保持布局），同时右键按在顶栏空白处：窗口菜单只关系到右键的这次
/// 按下，左键的保持不变、布局不动；松开左键时才结束。
#[test]
fn the_window_menu_leaves_the_hold_of_another_button() {
    let dir = sample_folder("panes-expand-window-menu-chord");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.window.controls = true;
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let rects = app.panes.rects.clone();
    let squeezed = pane_rect(&app, right);
    let tabs = squeezed.tabs;
    let y = tabs.y + tabs.h / 2.0;
    let blank = (0..tabs.w as usize)
        .map(|i| tabs.x + i as f32)
        .find(|&x| app.over_title_bar(x, y))
        .unwrap();

    let at = text_point(&mut app, right, 0.5);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, right);
    app.on_mouse_move(blank, y);
    // 布局还保持着，这一处仍是顶栏空白：右键走到窗口菜单的分支。
    assert!(app.over_title_bar(blank, y));
    app.on_mouse_down(MouseButton::Right);
    app.on_mouse_up(MouseButton::Right);
    assert_eq!(app.panes.rects, rects);
    app.on_mouse_up(MouseButton::Left);
    assert!(pane_rect(&app, right).whole.w > PANE_MIN);
    let _ = std::fs::remove_dir_all(&dir);
}
