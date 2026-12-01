//! 编辑区窗格的测试：拆分、点击换前台、拖动分隔线、关掉窗格最后一个标签时合并，以及随现场保存
//! 和恢复。

use super::*;
use crate::app::workspace::panes::{DIVIDER, PANE_MIN, PaneRects, TabDrop};
use crate::keymap::Action;
use winc_editor::panes::{Axis, PaneId};

mod hold;
mod repeat;

#[test]
fn panes_take_focus_on_click_resize_and_close_with_their_last_tab() {
    let dir = sample_folder("panes-split");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let whole = app.layout.editor;

    app.run_action(Action::SplitRight);
    paint(&mut app);
    let [left, right] = app.panes.rects[..] else {
        panic!("{:?}", app.panes.rects);
    };
    assert_eq!(app.editor.panes.focused, right.id);
    assert_eq!(app.layout.editor, right.editor);
    assert!(left.editor.right() < right.editor.x);
    assert_eq!(app.editor.tab_count(), 1);
    // 两个窗格的标签栏都在顶栏上，各占自己那一列。
    assert_eq!(left.tabs.y, right.tabs.y);
    assert!(left.tabs.right() <= right.tabs.x);

    // 点另一个窗格：它换到前台。
    click(&mut app, (left.editor.x + 120.0, left.editor.y + 60.0));
    assert_eq!(app.editor.panes.focused, left.id);
    assert_eq!(app.layout.editor, left.editor);

    // 拖动分隔线：左边变窄。
    let line = app.panes.dividers[0].line;
    let y = line.y + 80.0;
    app.on_mouse_move(line.x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(line.x - 120.0, y);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panes.rects[0].whole.w < whole.w / 2.0 - 100.0);

    // 关掉右边窗格唯一的标签：文件在左边还开着，不询问，右边的窗格合并掉。
    app.focus_pane(right.id);
    app.run_action(Action::CloseTab);
    assert!(!app.editor.panes.is_split());
    assert!(app.panes.rects.is_empty());
    assert_eq!(app.editor.tab_count(), 1);
    assert_eq!(app.layout.editor, whole);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn splits_are_saved_with_the_session_and_restored() {
    let dir = sample_folder("panes-session");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.run_action(Action::SplitDown);
    app.save_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let session = app.state.session_for(&root).cloned().unwrap();
    let panes = session.panes.clone().unwrap();
    assert_eq!(panes.panes.len(), 2);
    assert_eq!(panes.focused, 1);
    assert_eq!(panes.panes[1].tabs.len(), 1);

    let mut editor = winc_editor::Editor::default();
    editor.open_folder(&root).unwrap();
    crate::app::lifecycle::backup::restore_tabs(&mut editor, Some(&session), None);
    assert!(editor.panes.is_split());
    assert_eq!(editor.panes.focused, PaneId(1));
    assert_eq!(editor.tab_count(), 1);
    assert!(
        editor
            .active()
            .unwrap()
            .path
            .as_ref()
            .unwrap()
            .ends_with("src/main.rs")
    );
    editor.focus_pane(PaneId(0));
    assert_eq!(editor.tab_count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn drawing_other_panes_leaves_the_focused_panes_layout_alone() {
    let dir = sample_folder("panes-parts");
    std::fs::write(dir.join("notes.md"), "# Notes\n\nSome text.\n").unwrap();
    let mut app = app_with(&dir.join("notes.md"), false);
    app.config.minimap = Some(true);
    app.run_action(Action::SplitRight);
    app.relayout();
    let parts = |app: &App| {
        let l = &app.layout;
        (l.tabs, l.text, l.preview, l.minimap)
    };
    let placed = parts(&app);
    assert!(placed.2.w > 0.0);
    // 画的时候其他窗格临时换到前台；画完前台窗格的标签栏、按钮和文字区域不变。
    paint(&mut app);
    assert_eq!(parts(&app), placed);
    // 其他窗格按它自己的位置放这些部分。
    let left = app.panes.rects[0];
    let (minimap, preview) = app.with_pane(left.id, |app| (app.layout.minimap, app.layout.preview));
    assert_eq!(minimap.right() + SCROLLBAR_HIT, left.editor.right());
    assert!(preview.right() <= left.tabs.right() && preview.x > left.tabs.x);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 按住前台窗格的当前标签，拖到 `to` 松开；`alt` 为真时松开前按着 `⌥`。
fn drag_active_tab(app: &mut App, to: (f32, f32), alt: bool) -> Option<TabDrop> {
    paint(app);
    let index = app.editor.active.unwrap();
    let tab = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    let (x, y) = (tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, y + 30.0);
    // 拖出了标签栏：标签回到原位，卡片跟着鼠标。
    assert!(app.dragged_tab().is_none());
    assert_eq!(app.tabs_dragged_out().len(), 1);
    if alt {
        app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    }
    app.on_mouse_move(to.0, to.1);
    let drop = app.panes.drop.map(|(d, _)| d);
    app.on_mouse_up(MouseButton::Left);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    drop
}

#[test]
fn dragging_a_tab_to_an_edge_splits_and_onto_another_pane_moves_it() {
    let dir = sample_folder("panes-drag");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    let first = app.editor.panes.focused;
    let name = |app: &App| app.editor.active().unwrap().name().into_owned();

    // 拖到编辑区右边：拆出右边的窗格，标签从原窗格移过去。
    let editor = app.layout.editor;
    let to = (editor.right() - 20.0, editor.y + editor.h / 2.0);
    let drop = drag_active_tab(&mut app, to, false);
    let split = TabDrop::Split {
        pane: first,
        axis: Axis::Row,
        before: false,
    };
    assert_eq!(drop, Some(split));
    let right = app.editor.panes.focused;
    assert_ne!(right, first);
    assert_eq!(app.editor.panes.tree.panes(), [first, right]);
    assert_eq!(name(&app), "main.rs");
    assert_eq!(app.editor.tab_count(), 1);
    assert_eq!(app.editor.pane_tabs(first).0.len(), 1);

    // 只有这一个标签的窗格，拖到它自己的边上什么也不变。
    let rects = app.panes.rects[1];
    let to = (rects.editor.x + 10.0, rects.editor.y + rects.editor.h / 2.0);
    assert_eq!(drag_active_tab(&mut app, to, false), None);
    assert_eq!(app.editor.panes.tree.panes(), [first, right]);

    // 按着 ⌥ 拖到左边窗格的下半部：左边上下拆开，右边仍留着这个标签。
    let left = app.panes.rects[0];
    let to = (
        left.editor.x + left.editor.w / 2.0,
        left.editor.bottom() - 10.0,
    );
    let drop = drag_active_tab(&mut app, to, true);
    assert!(matches!(
        drop,
        Some(TabDrop::Split {
            axis: Axis::Column,
            before: false,
            ..
        })
    ));
    let below = app.editor.panes.focused;
    assert_eq!(app.editor.panes.tree.panes(), [first, below, right]);
    assert_eq!(app.editor.pane_tabs(right).0.len(), 1);

    // 拖到右边窗格的标签栏上：放进那个窗格，下面的窗格空了就合并掉。
    let tabs = app.panes.rects.iter().find(|r| r.id == right).unwrap().tabs;
    let drop = drag_active_tab(
        &mut app,
        (tabs.x + tabs.w / 2.0, tabs.y + tabs.h / 2.0),
        false,
    );
    assert!(matches!(drop, Some(TabDrop::Into { pane, at: Some(_) }) if pane == right));
    assert_eq!(app.editor.panes.focused, right);
    assert_eq!(app.editor.panes.tree.panes(), [first, right]);
    assert_eq!(app.editor.tab_count(), 1);
    assert_eq!(name(&app), "main.rs");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn other_panes_load_their_current_file_and_hover_only_where_the_mouse_is() {
    let dir = sample_folder("panes-load");
    let mut app = app_with(&dir.join("short.rs"), false);
    let index = app.editor.open_tab(&dir.join("src/main.rs"));
    app.editor.active = Some(index);
    let id = app.editor.documents[index].id;
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("short.rs"));
    // 左边窗格的当前标签还没读：排版时交给后台读取（测试中没有窗口，就地读完）。
    assert!(!app.editor.document(id).unwrap().is_pending());
    assert_eq!(app.editor.document(id).unwrap().text().line_count(), 4);

    // 鼠标在右边（前台）窗格的新建按钮上：只有右边显示悬停。
    paint(&mut app);
    let hovers = |app: &mut App| {
        let mut seen = Vec::new();
        app.draw_panes(|app, _| seen.push((app.editor.panes.focused, app.pointer.hover)));
        seen
    };
    let [left, right] = [app.panes.rects[0].id, app.panes.rects[1].id];
    let plus = app.tabs.new_tab;
    app.on_mouse_move(plus.x + plus.w / 2.0, plus.y + plus.h / 2.0);
    assert_eq!(app.pointer.hover, Hover::NewTab);
    assert_eq!(
        hovers(&mut app),
        [(left, Hover::None), (right, Hover::NewTab)]
    );

    // 鼠标移到左边窗格的新建按钮上：左边显示悬停，右边不显示。
    let plus = app.with_pane(left, |app| app.tabs.new_tab);
    app.on_mouse_move(plus.x + plus.w / 2.0, plus.y + plus.h / 2.0);
    assert_eq!(
        hovers(&mut app),
        [(left, Hover::NewTab), (right, Hover::None)]
    );
    assert_eq!(app.pointer.hover, Hover::NewTab);
    assert_eq!(app.panes.hover, Some(left));

    // 左边窗格的文字上是文本光标。
    let text = app.with_pane(left, |app| app.layout.text);
    app.on_mouse_move(text.x + 40.0, text.y + 10.0);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn buttons_appearing_in_the_focused_pane_do_not_show_in_other_panes() {
    use crate::app::animation::{Clock, MODULE_FADE};
    let dir = sample_folder("panes-buttons");
    std::fs::write(dir.join("notes.md"), "# Notes\n").unwrap();
    let mut app = app_with(&dir.join("a.txt"), false);
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("notes.md"));
    // 右边（前台）切到 Markdown，「源代码 / 分栏 / 预览」正在展开。
    let fx = &mut app.motion.module_fx.preview;
    fx.track(false, None);
    fx.track(true, Some(Clock::frozen(MODULE_FADE / 3, MODULE_FADE)));
    app.relayout();
    let mut seen = Vec::new();
    app.draw_panes(|app, front| {
        // 不在前台的窗格画得淡一些（当前标签）。
        assert_eq!(app.panes.drawing_background, !front);
        seen.push(app.layout.preview.w);
    });
    let [left, right] = seen[..] else {
        panic!("{seen:?}");
    };
    assert_eq!(left, 0.0);
    assert!(
        right > 0.0 && right < crate::layout::PREVIEW_GROUP_W,
        "{right}"
    );
    assert!(app.motion.module_fx.preview.moving());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_pane_keeps_its_own_markdown_preview() {
    use winc_editor::PreviewMode;
    let dir = sample_folder("panes-preview");
    std::fs::write(dir.join("a.md"), "# Alpha\n").unwrap();
    std::fs::write(dir.join("b.md"), "# Beta\n").unwrap();
    let mut app = app_with(&dir.join("a.md"), false);
    app.editor
        .active_mut()
        .unwrap()
        .set_preview_mode(PreviewMode::Preview);
    let a = app.editor.active().unwrap().id;
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("b.md"));
    app.editor
        .active_mut()
        .unwrap()
        .set_preview_mode(PreviewMode::Preview);
    let b = app.editor.active().unwrap().id;
    let left = app.panes.rects[0].id;
    for _ in 0..2 {
        paint(&mut app);
        app.wait_for_markdown();
        app.with_pane(left, |app| app.wait_for_markdown());
    }
    paint(&mut app);
    // 左边画的是 a.md 的预览，右边（前台）是 b.md 的，各自解析好了。
    let shown = |app: &App| {
        let md = &app.preview.markdown;
        (md.doc, md.parsed.is_some(), md.area.w > 0.0)
    };
    assert_eq!(shown(&app), (Some(b), true, true));
    assert_eq!(app.with_pane(left, |app| shown(app)), (Some(a), true, true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_a_document_removes_it_from_every_pane() {
    let dir = sample_folder("panes-close");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    let main = app.editor.active().unwrap().id;
    // 左边留着 short.rs 和 main.rs，右边只开 short.rs。
    app.editor.active = app.editor.index_of(app.editor.tabs()[0].id);
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    // 文件删掉了：只在左边开着的 main.rs 也关掉。
    app.close_documents(&[main]);
    assert!(app.editor.document(main).is_none());
    assert!(app.editor.panes.is_split());
    assert_eq!(app.editor.panes.focused, right);
    // 左边唯一剩下的 short.rs 也关掉：两边都去掉，只剩一个空的窗格。
    let short = app.editor.active().unwrap().id;
    app.close_documents(&[short]);
    assert!(app.editor.documents.is_empty());
    assert!(!app.editor.panes.is_split());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wheel_glide_over_another_pane_scrolls_that_pane() {
    use crate::app::animation::{Clock, MODULE_FADE};
    let dir = sample_folder("panes-wheel");
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), text).unwrap();
    let mut app = app_with(&dir.join("long.txt"), false);
    app.run_action(Action::SplitRight);
    paint(&mut app);
    let left = app.panes.rects[0];
    app.pointer.mouse = (left.editor.x + 100.0, left.editor.y + 100.0);
    // 鼠标滚轮在左边（不在前台）开始一段平滑滚动，之后逐帧推进。
    let clock = Clock::frozen(MODULE_FADE, MODULE_FADE);
    app.with_pane(left.id, |app| app.start_wheel_glide((0.0, -400.0), clock));
    app.advance_wheel_glide();
    let scrolled = |app: &mut App| app.editor.active().unwrap().scroll_line;
    assert!(app.with_pane(left.id, scrolled) > 0.0);
    assert_eq!(scrolled(&mut app), 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pane_commands_are_unavailable_without_a_split() {
    let dir = sample_folder("panes-available");
    let mut app = app_with(&dir.join("short.rs"), false);
    for action in [
        Action::Unsplit,
        Action::NextPane,
        Action::MoveToSplitRight,
        Action::ToggleExpandedPane,
    ] {
        assert!(!app.action_available(action), "{action:?}");
    }
    assert!(!app.action_available(Action::NextTerminalPane));
    assert!(app.action_available(Action::SplitRight));
    app.run_action(Action::SplitRight);
    assert!(app.action_available(Action::NextPane));
    assert!(app.action_available(Action::Unsplit));
    assert!(app.action_available(Action::ToggleExpandedPane));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 前台窗格中第 `index` 个标签的中点。
fn tab_point(app: &App, index: usize) -> (f32, f32) {
    let rect = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    (rect.x + 20.0, rect.y + rect.h / 2.0)
}

#[test]
fn the_tab_menu_counts_only_the_tabs_of_its_pane() {
    use MenuCommand::*;
    let dir = sample_folder("panes-tab-menu");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    // 右侧窗格只有未保存的 main.rs，左侧窗格保留已保存的 short.rs。
    app.run_action(Action::MoveToSplitRight);
    app.run(Command::Insert("// x\n".into()));
    paint(&mut app);
    assert_eq!(app.editor.tab_count(), 1);

    let at = tab_point(&app, 0);
    right_click(&mut app, at);
    let commands = menu_commands(&app);
    for command in [
        CloseOthers,
        CloseLeft,
        CloseRight,
        CloseSaved,
        MoveToSplitRight,
        MoveToSplitDown,
    ] {
        assert!(commands.contains(&(command, false)), "{command:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_stale_selection_stays_within_its_pane() {
    let dir = sample_folder("panes-tab-selection");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    let short = app.editor.tabs()[0].id;
    let main = app.editor.tabs()[1].id;
    // 右侧窗格同样打开 short.rs；在左侧窗格选中两个标签后，关闭其中的 short.rs。
    app.activate_tab(0);
    app.run_action(Action::SplitRight);
    paint(&mut app);
    let left = app.panes.rects[0];
    click(&mut app, (left.editor.x + 120.0, left.editor.y + 60.0));
    app.activate_tab(0);
    app.select_tab_range(1);
    app.close_tab(0);
    paint(&mut app);
    assert_eq!(app.tabs.marked, [short, main]);
    assert_eq!(app.tab_selection(), [main]);

    let at = tab_point(&app, 0);
    right_click(&mut app, at);
    assert!(menu_commands(&app).contains(&(MenuCommand::CloseRight, false)));
    app.run_menu_command(MenuCommand::CloseRight);
    assert_eq!(app.editor.tabs()[0].id, main);
    assert!(app.editor.document(short).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_dropped_at_a_pane_edge_open_in_a_new_split() {
    let dir = sample_folder("panes-file-drop");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let first = app.editor.panes.focused;
    let editor = app.layout.editor;
    let at = (editor.x + editor.w / 2.0, editor.bottom() - 20.0);
    // 同一次拖进来两个文件，落在下边：下面拆出一个窗格，两个文件都开在里面。
    app.hover_file();
    app.drop_file_at(&dir.join("a.txt"), at.0, at.1);
    app.drop_file_at(&dir.join("Cargo.toml"), at.0, at.1);
    let below = app.editor.panes.focused;
    assert_eq!(app.editor.panes.tree.panes(), [first, below]);
    let names: Vec<String> = (app.editor.tabs().iter())
        .map(|d| d.name().into_owned())
        .collect();
    assert_eq!(names, ["a.txt", "Cargo.toml"]);
    assert_eq!(app.editor.pane_tabs(first).0.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tab_dropped_after_the_last_tab_of_a_pane_goes_last() {
    let dir = sample_folder("panes-slot");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.open_path(&dir.join("a.txt"));
    let left = app.editor.panes.focused;
    let short = app.editor.tabs()[0].id;
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("short.rs"));
    // 右边的 short.rs 复制到左边标签栏的最后：左边原有的 short.rs 挪到最后。
    let into = TabDrop::Into {
        pane: left,
        at: Some(3),
    };
    app.drop_tabs(&[short], short, into, true);
    assert_eq!(app.editor.panes.focused, left);
    let names: Vec<String> = (app.editor.tabs().iter())
        .map(|d| d.name().into_owned())
        .collect();
    assert_eq!(names, ["main.rs", "a.txt", "short.rs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 手动运行：截一张三个窗格（右边再上下拆）加上拆分过的终端的图。
#[cfg(unix)]
#[test]
#[ignore = "截图，手动运行"]
fn shoot_split_panes() {
    let dir = sample_folder("panes-shot");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("short.rs"));
    app.run_action(Action::SplitDown);
    let _term = super::super::terminal::show_terminal(&mut app, "$ cargo test\r\nok\r\n");
    let size = app.terminal_size();
    let (mut all, at) = app.terminal.take_group(0);
    all.push(crate::app::terminal::TermTab::new(99, size));
    app.terminal.put_group(0, all, at);
    app.focus = Focus::Editor;
    app.relayout();
    shoot(&mut app, "split-panes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：编辑区卡片的圆角按整张卡片修整。此前按前台窗格的编辑区计算，上下拆分、前台在上时
/// 圆角修在了两个窗格之间，卡片底部反而是直角；三栏合并时同样修在了操作栏上沿。
#[test]
fn the_editor_card_keeps_its_corners_when_split() {
    let dir = sample_folder("panes-corners");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.panels.sidebar.visible = true;
    app.relayout();
    paint(&mut app);
    let card = app.editor_card();
    let bar = app.layout.top_bar;
    assert_eq!((card.x, card.right(), card.y), (bar.x, bar.right(), bar.y));

    app.run_action(Action::SplitDown);
    paint(&mut app);
    let top = app.panes.rects[0];
    app.focus_pane(top.id);
    paint(&mut app);
    assert_eq!(app.editor.panes.focused, top.id);
    let card = app.editor_card();
    let frame = app.palette.frame_bg;
    // 卡片底部的两个角在圆弧外侧露出窗口底色；上面窗格的底边在卡片中间，不修圆角。
    assert!(near(
        pixel(&app, (card.x + 0.5, card.bottom() - 0.5)),
        frame
    ));
    assert!(near(
        pixel(&app, (card.right() - 0.5, card.bottom() - 0.5)),
        frame
    ));
    let inner = top.editor;
    assert!(!near(
        pixel(&app, (inner.x + 0.5, inner.bottom() - 0.5)),
        frame
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 拆分、合并时各窗格一开始就在最终的位置，变化之前的画面在上面淡出。
#[test]
fn panes_crossfade_when_split_and_merged() {
    let dir = sample_folder("panes-motion");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.panes.animate_without_window = true;
    paint(&mut app);
    let whole = app.layout.editor;

    app.run_action(Action::SplitRight);
    assert!(app.panes.motion.is_some());
    paint(&mut app);
    let right = app.panes.rects[1].whole;
    let line = app.panes.dividers[0].line;
    let at = (line.x + 0.5, line.y + line.h / 2.0);
    // 刚开始时画面还是拆分之前的，结束时是新布局。
    app.freeze_pane_motion(std::time::Duration::ZERO);
    paint(&mut app);
    let start = pixel(&app, at);
    app.freeze_pane_motion(std::time::Duration::from_secs(1));
    paint(&mut app);
    let end = pixel(&app, at);
    assert_ne!(start, end);
    app.settle_animations();
    assert!(app.panes.motion.is_none());
    paint(&mut app);
    assert_eq!(app.panes.rects[1].whole, right);
    assert_eq!(pixel(&app, at), end);

    app.run_action(Action::Unsplit);
    assert!(app.panes.motion.is_some());
    paint(&mut app);
    assert_eq!(app.layout.editor, whole);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 其他窗格中的文档不属于查找结果：不标注匹配，绘制时也不计入匹配窗口应覆盖的范围。
#[test]
fn other_panes_neither_mark_nor_report_find_matches() {
    let dir = sample_folder("panes-find");
    std::fs::write(dir.join("long.txt"), "foo bar\n".repeat(3000)).unwrap();
    std::fs::write(dir.join("short.txt"), "foo\nfoo\n").unwrap();
    let mut app = app_with(&dir.join("long.txt"), false);
    paint(&mut app);
    app.run(winc_editor::Command::DocEnd { extend: false });
    app.ensure_caret_visible();
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("short.txt"));
    // Vim 的查找高亮在查找条关闭后仍标注匹配，每个窗格均会绘制。
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.focus = crate::app::Focus::Editor;
    for key in winc_vim::notation::parse("/") {
        app.vim_press(key);
    }
    app.edit_field(|field| field.insert("foo"));
    app.submit_prompt();
    assert!(app.vim_highlights());
    app.advance_search();
    app.bars.search.take_queried_range();
    paint(&mut app);
    let (_, to) = app.bars.search.take_queried_range().unwrap();
    assert!(to <= "foo\nfoo\n".len(), "{to}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 窗格 `id` 的位置。
fn pane_rect(app: &App, id: PaneId) -> PaneRects {
    *app.panes.rects.iter().find(|r| r.id == id).unwrap()
}

/// 在 `(x, y)` 双击。
fn double_click(app: &mut App, at: (f32, f32)) {
    app.pointer.last_click = None;
    click(app, at);
    click(app, at);
    app.pointer.last_click = None;
}

/// 按住第 `index` 个分隔线的前沿拖过 `by`（左右拆分为横向，上下拆分为纵向）。
fn drag_divider(app: &mut App, index: usize, by: f32) {
    let divider = *app
        .panes
        .dividers
        .iter()
        .find(|d| d.index == index)
        .unwrap();
    let line = divider.line;
    let ((x, y), to) = match divider.axis {
        Axis::Row => {
            let y = line.y + line.h / 2.0;
            ((line.x, y), (line.x + by, y))
        }
        Axis::Column => {
            let x = line.x + line.w / 2.0;
            ((x, line.y), (x, line.y + by))
        }
    };
    app.pointer.last_click = None;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(to.0, to.1);
    app.on_mouse_up(MouseButton::Left);
    app.pointer.last_click = None;
}

#[test]
fn expanding_gives_the_focused_pane_the_room_and_turning_it_off_restores_the_layout() {
    let dir = sample_folder("panes-expand");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitRight);
    paint(&mut app);
    // 先把分隔线拖离正中，开启再关闭后回到这里，而不是一半。
    drag_divider(&mut app, 0, -120.0);
    paint(&mut app);
    let before = app.panes.rects.clone();
    let tree = app.editor.panes.tree.clone();
    let card = app.editor_card();
    let [left, right] = [before[0].id, before[1].id];
    assert_eq!(app.editor.panes.focused, right);

    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert!(app.editor.panes.expanded);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN);
    let front = pane_rect(&app, right);
    assert_eq!(front.whole.w, card.w - PANE_MIN - DIVIDER);
    assert_eq!(front.whole.right(), card.right());
    assert_eq!(app.layout.editor, front.editor);
    // 保存的比例不变。
    assert_eq!(app.editor.panes.tree, tree);

    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert!(!app.editor.panes.expanded);
    assert_eq!(app.panes.rects, before);
    assert_eq!(app.editor.panes.tree, tree);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_expanded_pane_follows_focus() {
    let dir = sample_folder("panes-expand-focus");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitRight);
    // 切换用窗格增减时的淡入淡出过渡；之后换前台不过渡，画面与命中测试始终是同一个布局。
    app.panes.animate_without_window = true;
    app.run_action(Action::ToggleExpandedPane);
    assert!(app.panes.motion.is_some());
    // 过渡已结束。
    app.panes.motion = None;
    paint(&mut app);
    let card = app.editor_card();
    let wide = card.w - PANE_MIN - DIVIDER;
    let [left, right] = [app.panes.rects[0].id, app.panes.rects[1].id];
    let squeezed = pane_rect(&app, left);
    assert_eq!(squeezed.whole.w, PANE_MIN);

    // 点压小的窗格：它换到前台并展开。
    let at = (squeezed.editor.x + 60.0, squeezed.editor.y + 40.0);
    click(&mut app, at);
    assert!(app.panes.motion.is_none());
    paint(&mut app);
    assert_eq!(app.editor.panes.focused, left);
    assert_eq!(app.focus, Focus::Editor);
    let grown = pane_rect(&app, left);
    assert_eq!(grown.whole.w, wide);
    assert_eq!(pane_rect(&app, right).whole.w, PANE_MIN);
    assert_eq!(app.layout.editor, grown.editor);

    // 换到下一个窗格：展开的随之换。
    app.run_action(Action::NextPane);
    assert!(app.panes.motion.is_none());
    paint(&mut app);
    assert_eq!(app.editor.panes.focused, right);
    assert_eq!(pane_rect(&app, right).whole.w, wide);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_splits_squeeze_every_split_on_the_way_to_the_focused_pane() {
    let dir = sample_folder("panes-expand-nested");
    let mut app = app_with(&dir.join("short.rs"), false);
    // 左边一个窗格，右边上下两个，前台在右下。
    app.run_action(Action::SplitRight);
    app.run_action(Action::SplitDown);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let card = app.editor_card();
    let [left, top, bottom] = [0, 1, 2].map(|i| app.panes.rects[i].id);
    assert_eq!(app.editor.panes.focused, bottom);
    let (l, t, b) = (
        pane_rect(&app, left).whole,
        pane_rect(&app, top).whole,
        pane_rect(&app, bottom).whole,
    );
    assert_eq!(l.w, PANE_MIN);
    assert_eq!(t.h, PANE_MIN);
    assert_eq!(b.w, card.w - PANE_MIN - DIVIDER);
    assert_eq!(b.h, card.h - PANE_MIN - DIVIDER);
    assert_eq!((t.x, t.w), (b.x, b.w));

    // 前台换到左边：右边整列压到一个窗格宽，其中上下仍按保存的比例各占一半。
    app.focus_pane(left);
    paint(&mut app);
    let (l, t, b) = (
        pane_rect(&app, left).whole,
        pane_rect(&app, top).whole,
        pane_rect(&app, bottom).whole,
    );
    assert_eq!(l.w, card.w - PANE_MIN - DIVIDER);
    assert_eq!((t.w, b.w), (PANE_MIN, PANE_MIN));
    assert_eq!(t.h, (card.h / 2.0).round());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn moving_a_divider_leaves_the_expanded_mode_where_the_panes_are() {
    let dir = sample_folder("panes-expand-divider");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitRight);
    app.run_action(Action::SplitDown);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let expanded = app.panes.rects.clone();
    let [left, top, bottom] = [0, 1, 2].map(|i| expanded[i].id);

    // 拖动左右之间的分隔线：退出模式，左边跟着鼠标变宽，上下之间的分隔线留在眼前的位置。
    drag_divider(&mut app, 0, 100.0);
    paint(&mut app);
    assert!(!app.editor.panes.expanded);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN + 100.0);
    assert_eq!(pane_rect(&app, top).whole.h, PANE_MIN);
    assert_eq!(pane_rect(&app, bottom).whole.h, expanded[2].whole.h);
    // 之后再开、再关，回到拖动后的布局。
    let dragged = app.panes.rects.clone();
    app.run_action(Action::ToggleExpandedPane);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert_eq!(app.panes.rects, dragged);

    // 双击上下之间的分隔线：退出模式，这一道恢复各占一半，左右之间的留在展开时的位置。
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let line = app.panes.dividers[1].line;
    double_click(&mut app, (line.x + line.w / 2.0, line.y));
    paint(&mut app);
    assert!(!app.editor.panes.expanded);
    assert_eq!(pane_rect(&app, left).whole.w, PANE_MIN);
    let t = pane_rect(&app, top).whole;
    let b = pane_rect(&app, bottom).whole;
    assert!((t.h - b.h).abs() <= DIVIDER, "{t:?} {b:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn double_clicking_a_tab_toggles_the_expanded_mode_unless_it_is_a_preview_tab() {
    let dir = sample_folder("panes-expand-tab");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.preview_on_click = Some(true);
    paint(&mut app);
    // 没有拆分：双击普通标签什么也不切换。
    let at = tab_point(&app, 0);
    double_click(&mut app, at);
    assert!(!app.editor.panes.expanded);

    app.run_action(Action::SplitRight);
    paint(&mut app);
    // 第二下松开时才切换。
    let at = tab_point(&app, 0);
    app.pointer.last_click = None;
    click(&mut app, at);
    app.on_mouse_down(MouseButton::Left);
    assert!(!app.editor.panes.expanded);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.editor.panes.expanded);
    app.pointer.last_click = None;
    paint(&mut app);
    // 标签栏跟着窗格换了位置；再双击一次还原。
    let at = tab_point(&app, 0);
    double_click(&mut app, at);
    paint(&mut app);
    assert!(!app.editor.panes.expanded);

    // 双击预览标签：只使它成为普通标签，不切换；再双击就是普通标签，切换。
    app.preview_path(&dir.join("a.txt"));
    paint(&mut app);
    let preview = app.preview_index().unwrap();
    let at = tab_point(&app, preview);
    double_click(&mut app, at);
    assert_eq!(app.preview_index(), None);
    assert!(!app.editor.panes.expanded);
    paint(&mut app);
    let at = tab_point(&app, preview);
    double_click(&mut app, at);
    assert!(app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_expanded_mode_is_saved_with_the_session_and_cleared_when_joined() {
    let dir = sample_folder("panes-expand-session");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.run_action(Action::SplitDown);
    app.run_action(Action::ToggleExpandedPane);
    app.save_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let session = app.state.session_for(&root).cloned().unwrap();
    assert!(session.panes.as_ref().unwrap().expanded);

    let mut editor = winc_editor::Editor::default();
    editor.open_folder(&root).unwrap();
    crate::app::lifecycle::backup::restore_tabs(&mut editor, Some(&session), None);
    assert!(editor.panes.is_split());
    assert!(editor.panes.expanded);

    // 合并全部窗格：模式清除，没有拆分时现场也不再记窗格。
    app.run_action(Action::Unsplit);
    assert!(!app.editor.panes.expanded);
    app.save_session();
    let session = app.state.session_for(&root).cloned().unwrap();
    assert!(session.panes.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 绘制、悬停、滚动其他窗格时临时把它换到前台（`App::with_pane`）：展开的仍是用户的前台窗格。
#[test]
fn working_in_another_pane_for_a_moment_keeps_the_expanded_layout() {
    use winit::event::{MouseScrollDelta, TouchPhase};
    let dir = sample_folder("panes-expand-with-pane");
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), text).unwrap();
    let mut app = app_with(&dir.join("long.txt"), false);
    app.run_action(Action::SplitRight);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let rects = app.panes.rects.clone();
    let dividers = app.panes.dividers.clone();
    let front = rects[1];
    let left = rects[0];
    assert_eq!(app.editor.panes.focused, front.id);

    // 悬停、滚轮（含之后逐帧的平滑滚动）和重绘都在压小的左边窗格上。
    app.on_mouse_move(left.editor.x + 60.0, left.editor.y + 40.0);
    assert_eq!(app.panes.hover, Some(left.id));
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -3.0), TouchPhase::Moved);
    for _ in 0..3 {
        app.advance_wheel_glide();
        paint(&mut app);
    }
    assert_eq!(app.panes.rects, rects);
    assert_eq!(app.panes.dividers, dividers);
    assert_eq!(app.editor.panes.focused, front.id);
    assert_eq!(app.layout.editor, front.editor);

    // 即使在临时换到前台期间重新排版，展开的也不是临时换上来的窗格。
    app.with_pane(left.id, |app| {
        app.relayout();
        assert_eq!(app.layout.editor, left.editor);
    });
    assert_eq!(app.panes.rects, rects);
    assert_eq!(app.layout.editor, front.editor);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 压小的一侧里同向的拆分不论保存的比例是多少，每个窗格都正好是 [`PANE_MIN`]，窗格树中保存的
/// 比例不变。
#[test]
fn squeezed_panes_split_the_same_way_are_each_at_the_minimum() {
    let dir = sample_folder("panes-expand-squeezed");
    let mut app = app_with(&dir.join("short.rs"), false);
    // 左边一个窗格，右边再左右拆成两个，其中左边的占七成。
    app.run_action(Action::SplitRight);
    app.run_action(Action::SplitRight);
    let [left, middle, right] = app.editor.panes.tree.panes()[..] else {
        panic!("{:?}", app.editor.panes.tree);
    };
    *app.editor.panes.tree.share_mut(1).unwrap() = 0.7;
    let tree = app.editor.panes.tree.clone();
    app.focus_pane(left);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    assert_eq!(pane_rect(&app, middle).whole.w, PANE_MIN);
    assert_eq!(pane_rect(&app, right).whole.w, PANE_MIN);
    assert_eq!(app.editor.panes.tree, tree);
    // 关掉后回到保存的比例：中间的窗格占右边的七成。
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let (m, r) = (pane_rect(&app, middle).whole, pane_rect(&app, right).whole);
    assert_eq!(m.w, ((m.w + r.w + DIVIDER) * 0.7).round());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 上下拆分、两边各开一个三百行的文件：上面是 long.txt，下面的窗格另开 other.txt（同时留着
/// long.txt 的标签），前台换回上面。返回下面的窗格和两个文档。
fn stacked_long_files(app: &mut App, dir: &Path) -> (PaneId, DocumentId, DocumentId) {
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), &text).unwrap();
    std::fs::write(dir.join("other.txt"), &text).unwrap();
    app.open_path(&dir.join("long.txt"));
    let long = app.editor.active().unwrap().id;
    let top = app.editor.panes.focused;
    app.run_action(Action::SplitDown);
    let bottom = app.editor.panes.focused;
    app.open_path(&dir.join("other.txt"));
    let other = app.editor.active().unwrap().id;
    app.focus_pane(top);
    paint(app);
    (bottom, long, other)
}

/// 下面的窗格里文字区域中纵向 `at` 比例处的一点。
fn text_point(app: &mut App, pane: PaneId, at: f32) -> (f32, f32) {
    let text = app.with_pane(pane, |app| app.layout.text);
    (text.x + 40.0, text.y + text.h * at)
}

/// 没有展开前台窗格时，按在另一个窗格上先把它换到前台，这次按下照常处理。
#[test]
fn without_the_expanded_mode_a_press_on_another_pane_is_handled_where_it_lands() {
    let dir = sample_folder("panes-press-other");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, _, other) = stacked_long_files(&mut app, &dir);
    let rects = app.panes.rects.clone();
    let at = text_point(&mut app, bottom, 0.5);
    let selection = app.editor.document(other).unwrap().selection;
    app.pointer.last_click = None;
    click(&mut app, at);
    assert_eq!(app.editor.panes.focused, bottom);
    assert_eq!(app.panes.rects, rects);
    assert_ne!(app.editor.document(other).unwrap().selection, selection);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 双击普通标签的第二下按住拖动：开始拖动标签，把它挪到后面，不切换展开前台窗格。
#[test]
fn pressing_a_tab_again_and_dragging_it_moves_the_tab_without_toggling() {
    let dir = sample_folder("panes-expand-tab-drag");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("a.txt"));
    paint(&mut app);
    assert_eq!(tab_names(&app), ["main.rs", "a.txt"]);
    let at = tab_point(&app, 0);
    let past = app
        .hits
        .tabs
        .iter()
        .map(|h| h.tab.right())
        .fold(0.0, f32::max)
        + 10.0;
    app.pointer.last_click = None;
    click(&mut app, at);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(past, at.1);
    assert!(app.tab_dragging());
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.editor.panes.expanded);
    assert_eq!(tab_names(&app), ["a.txt", "main.rs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 前台窗格的标签名，按标签栏中的顺序。
fn tab_names(app: &App) -> Vec<String> {
    (app.editor.tabs().iter())
        .map(|d| d.name().into_owned())
        .collect()
}

/// 下面窗格中文字区域里第 `line` 个显示行的一点。
fn line_point(app: &mut App, pane: PaneId, line: f32) -> (f32, f32) {
    let text = app.with_pane(pane, |app| app.layout.text);
    let h = app.fonts.line_height;
    (text.x + 40.0, text.y + h * (line + 0.5))
}

/// 前台文档光标所在的行。
fn caret_line(app: &App) -> usize {
    let doc = app.editor.active().unwrap();
    doc.text().line_of(doc.selection.head)
}

/// 展开前台窗格时按在压小的窗格显示的一行上：按住期间布局不变，这次按下按看到的布局处理，光标
/// 落在按下的那一行；松开后才展开这个窗格。
#[test]
fn a_press_on_a_squeezed_pane_is_handled_in_the_layout_it_was_pressed_in() {
    let dir = sample_folder("panes-expand-press");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, _, other) = stacked_long_files(&mut app, &dir);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let card = app.editor_card();
    let rects = app.panes.rects.clone();
    assert_eq!(pane_rect(&app, bottom).whole.h, PANE_MIN);
    let at = line_point(&mut app, bottom, 2.0);

    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, bottom);
    assert_eq!(app.editor.active().unwrap().id, other);
    assert_eq!(app.panes.rects, rects);
    assert_eq!(caret_line(&app), 2);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(caret_line(&app), 2);
    assert_eq!(pane_rect(&app, bottom).whole.h, card.h - PANE_MIN - DIVIDER);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 按在压小的窗格的另一个标签上：切换到那个标签，松开后展开这个窗格。
#[test]
fn a_press_on_another_tab_of_a_squeezed_pane_activates_it() {
    let dir = sample_folder("panes-expand-press-tab");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, long, _) = stacked_long_files(&mut app, &dir);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let rects = app.panes.rects.clone();
    let tab = app.with_pane(bottom, |app| {
        let index = app.editor.index_of(long).unwrap();
        app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab
    });
    let at = (tab.x + 20.0, tab.y + tab.h / 2.0);
    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, bottom);
    assert_eq!(app.editor.active().map(|d| d.id), Some(long));
    assert_eq!(app.panes.rects, rects);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.active().map(|d| d.id), Some(long));
    assert!(pane_rect(&app, bottom).whole.h > PANE_MIN);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 一次按下就能把压小的窗格的标签拖到另一个窗格里。
#[test]
fn a_tab_can_be_dragged_out_of_a_squeezed_pane_in_one_gesture() {
    let dir = sample_folder("panes-expand-drag-out");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, _, other) = stacked_long_files(&mut app, &dir);
    let top = app.editor.panes.focused;
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let tab = app.with_pane(bottom, |app| {
        let index = app.editor.index_of(other).unwrap();
        app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab
    });
    let at = (tab.x + 20.0, tab.y + tab.h / 2.0);
    let bar = pane_rect(&app, top).tabs;
    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(at.0, at.1 - 40.0);
    app.on_mouse_move(bar.x + bar.w / 2.0, bar.y + bar.h / 2.0);
    assert!(matches!(app.panes.drop, Some((TabDrop::Into { pane, .. }, _)) if pane == top));
    app.on_mouse_up(MouseButton::Left);
    assert!(app.editor.pane_tabs(top).0.contains(&other));
    assert!(!app.editor.pane_tabs(bottom).0.contains(&other));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：输入法正在组字时按在另一个窗格上，组字文字被清除，展开前台窗格时与不展开时相同；
/// 不会在换到前台以后提交进新的前台文档。
#[test]
fn a_press_on_another_pane_clears_the_composition_in_either_mode() {
    use winit::event::Ime;
    for expanded in [false, true] {
        let dir = sample_folder(&format!("panes-expand-ime-{expanded}"));
        let mut app = app_with(&dir.join("short.rs"), false);
        let (bottom, _, _) = stacked_long_files(&mut app, &dir);
        if expanded {
            app.run_action(Action::ToggleExpandedPane);
        }
        paint(&mut app);
        app.focus = Focus::Editor;
        app.on_ime(Ime::Preedit("ni".into(), None));
        assert_eq!(app.ime.preedit, "ni");
        let at = line_point(&mut app, bottom, 1.0);
        app.on_mouse_move(at.0, at.1);
        app.on_mouse_down(MouseButton::Left);
        assert_eq!(app.editor.panes.focused, bottom);
        assert!(app.ime.preedit.is_empty(), "{expanded}");
        app.on_mouse_up(MouseButton::Left);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 回归：终端标签正在改名时按在压小的窗格上，名字照输入的算，改名结束。
#[test]
fn a_press_on_a_squeezed_pane_commits_a_terminal_rename() {
    let dir = sample_folder("panes-expand-rename");
    let mut app = app_with(&dir.join("short.rs"), false);
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    app.run_action(Action::ToggleExpandedPane);
    let _term = super::super::terminal::show_terminal(&mut app, "$ ");
    app.open_terminal_rename(0);
    app.edit_field(|field| field.insert("server"));
    paint(&mut app);
    let squeezed = pane_rect(&app, right);
    assert_eq!(squeezed.whole.w, PANE_MIN);
    let at = (squeezed.editor.x + 60.0, squeezed.editor.y + 20.0);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, right);
    assert!(app.terminal.rename.is_none());
    assert_eq!(app.terminal.tabs[0].name, "server");
    app.on_mouse_up(MouseButton::Left);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 松开后布局变了：紧接着在同一处再按，下面已是别的内容，按单击处理，不与上一次合成双击。
#[test]
fn after_a_release_that_moves_the_panes_a_second_press_there_is_a_single_click() {
    let dir = sample_folder("panes-expand-second-press");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, _, _) = stacked_long_files(&mut app, &dir);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let at = line_point(&mut app, bottom, 1.0);
    app.pointer.last_click = None;
    click(&mut app, at);
    paint(&mut app);
    click(&mut app, at);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection.anchor, doc.selection.head);
    assert_ne!(caret_line(&app), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 按下以后没有收到松开（切到别的应用，或者直接又一次按下）：保持的布局在下一次按下之前、或
/// 窗口失去焦点时结束，不会一直停在按下时的布局。
#[test]
fn a_press_without_its_release_does_not_hold_the_layout() {
    let dir = sample_folder("panes-expand-stale");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, _, _) = stacked_long_files(&mut app, &dir);
    let top = app.editor.panes.focused;
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let card = app.editor_card();
    let wide = card.h - PANE_MIN - DIVIDER;

    // 又一次按下：在命中测试之前就按新的前台窗格排版。
    let at = line_point(&mut app, bottom, 1.0);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(pane_rect(&app, bottom).whole.h, PANE_MIN);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(pane_rect(&app, bottom).whole.h, wide);
    app.on_mouse_up(MouseButton::Left);

    // 窗口失去焦点。
    app.focus_pane(top);
    paint(&mut app);
    let at = line_point(&mut app, bottom, 1.0);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(pane_rect(&app, bottom).whole.h, PANE_MIN);
    app.focus_changed(false);
    assert_eq!(pane_rect(&app, bottom).whole.h, wide);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 展开的窗格换了（这里是开启展开的淡出还没结束就换到下一个窗格）：正在进行的过渡结束。只开启
/// 展开时照常过渡。
#[test]
fn changing_the_expanded_pane_ends_a_fade_in_progress() {
    let dir = sample_folder("panes-expand-fade");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitRight);
    app.panes.animate_without_window = true;
    app.run_action(Action::ToggleExpandedPane);
    assert!(app.panes.motion.is_some());
    app.run_action(Action::NextPane);
    assert!(app.panes.motion.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：双击标签的第二下按住期间用键盘关掉这个标签，松开时不切换展开前台窗格。
#[test]
fn closing_the_pressed_tab_before_release_does_not_toggle() {
    let dir = sample_folder("panes-expand-close-held");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("a.txt"));
    paint(&mut app);
    let at = tab_point(&app, 1);
    app.pointer.last_click = None;
    click(&mut app, at);
    app.on_mouse_down(MouseButton::Left);
    app.run_action(Action::CloseTab);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：双击标签的第二下按住期间换到另一个窗格再松开，不切换；之后点回原来窗格的编辑区也不
/// 切换。
#[test]
fn switching_panes_before_release_does_not_toggle_now_or_later() {
    let dir = sample_folder("panes-expand-switch-held");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    paint(&mut app);
    let at = tab_point(&app, 0);
    app.pointer.last_click = None;
    click(&mut app, at);
    app.on_mouse_down(MouseButton::Left);
    app.run_action(Action::NextPane);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.editor.panes.expanded);
    paint(&mut app);
    let body = pane_rect(&app, right).editor;
    app.pointer.last_click = None;
    click(&mut app, (body.x + 80.0, body.y + 40.0));
    assert_eq!(app.editor.panes.focused, right);
    assert!(!app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：把第一个标签拖到后面、第二个标签补上它的位置后，在原处单击那个标签不算双击，不切换。
#[test]
fn a_click_where_a_tab_was_dragged_from_is_not_a_double_click() {
    let dir = sample_folder("panes-expand-drag-then-click");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("a.txt"));
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    app.focus_pane(left);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["short.rs", "a.txt"]);
    let at = tab_point(&app, 0);
    let past = app
        .hits
        .tabs
        .iter()
        .map(|h| h.tab.right())
        .fold(0.0, f32::max)
        + 10.0;
    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(past, at.1);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(tab_names(&app), ["a.txt", "short.rs"]);
    paint(&mut app);
    click(&mut app, at);
    assert!(!app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 左键按在压小的窗格上还没松开时，在仍展开着的窗格上按右键：布局不变，菜单属于这个窗格的
/// 文档；两个键都松开后展开的是前台窗格。
#[test]
fn a_second_button_is_handled_in_the_layout_on_screen() {
    let dir = sample_folder("panes-expand-two-buttons");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, long, _) = stacked_long_files(&mut app, &dir);
    let top = app.editor.panes.focused;
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let rects = app.panes.rects.clone();
    let card = app.editor_card();
    let at = line_point(&mut app, bottom, 1.0);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, bottom);

    let text = pane_rect(&app, top).editor;
    app.on_mouse_move(text.x + 80.0, text.y + 200.0);
    app.on_mouse_down(MouseButton::Right);
    assert_eq!(app.panes.rects, rects);
    assert_eq!(app.editor.panes.focused, top);
    assert_eq!(app.editor.active().map(|d| d.id), Some(long));
    assert!(app.popup().is_some());
    app.on_mouse_up(MouseButton::Right);
    assert_eq!(app.panes.rects, rects);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, top);
    assert_eq!(pane_rect(&app, top).whole.h, card.h - PANE_MIN - DIVIDER);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 松开另一个键不结束保持：左键按住期间在前台窗格上按下又松开右键，压小的窗格仍压小；松开
/// 左键后才展开。
#[test]
fn releasing_another_button_keeps_the_layout_held() {
    let dir = sample_folder("panes-expand-other-release");
    let mut app = app_with(&dir.join("short.rs"), false);
    let (bottom, _, _) = stacked_long_files(&mut app, &dir);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let at = line_point(&mut app, bottom, 1.0);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_down(MouseButton::Right);
    app.on_mouse_up(MouseButton::Right);
    assert_eq!(app.editor.panes.focused, bottom);
    assert_eq!(pane_rect(&app, bottom).whole.h, PANE_MIN);
    app.on_mouse_up(MouseButton::Left);
    assert!(pane_rect(&app, bottom).whole.h > PANE_MIN);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 按在压小的窗格标签栏的空白处：这次按下交给窗口管理器拖动窗口，可能收不到松开；保持的布局
/// 当即结束，这个窗格展开。
#[test]
fn a_press_handed_to_the_window_manager_ends_the_hold() {
    let dir = sample_folder("panes-expand-title-bar");
    let mut app = app_with(&dir.join("short.rs"), false);
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    app.run_action(Action::ToggleExpandedPane);
    paint(&mut app);
    let squeezed = pane_rect(&app, right);
    assert_eq!(squeezed.whole.w, PANE_MIN);
    let at = (
        squeezed.tabs.right() - 4.0,
        squeezed.tabs.y + squeezed.tabs.h / 2.0,
    );
    app.pointer.title_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    // 按下到了标题栏的处理，之后没有松开。
    assert!(app.pointer.title_click.is_some());
    assert_eq!(app.editor.panes.focused, right);
    assert!(pane_rect(&app, right).whole.w > PANE_MIN);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：单击一个标签、用键盘关掉它，在原处单击补上来的另一个标签，不算双击同一个标签，不切换。
#[test]
fn clicking_the_tab_that_replaced_a_closed_one_does_not_toggle() {
    let dir = sample_folder("panes-expand-closed-then-click");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("a.txt"));
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    app.focus_pane(left);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["short.rs", "a.txt"]);
    let at = tab_point(&app, 0);
    app.pointer.last_click = None;
    click(&mut app, at);
    app.run_action(Action::CloseTab);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["a.txt"]);
    click(&mut app, at);
    assert!(!app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：标签按住时换到另一个窗格松开、再换回来，⇧ 单击这个标签：它不拖动，不算双击，不切换。
#[test]
fn a_shift_click_after_a_parked_press_does_not_toggle() {
    let dir = sample_folder("panes-expand-shift-click");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitRight);
    paint(&mut app);
    let at = tab_point(&app, 0);
    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    app.run_action(Action::NextPane);
    app.on_mouse_up(MouseButton::Left);
    app.run_action(Action::NextPane);
    paint(&mut app);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    click(&mut app, at);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    assert!(!app.editor.panes.expanded);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 没有拆分时与上游相同：把预览标签拖开再拖回原处，紧接着在原处单击，它成为普通标签。
#[test]
fn a_preview_tab_dragged_back_and_clicked_again_is_kept() {
    let dir = sample_folder("panes-preview-drag-back");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.preview_on_click = Some(true);
    app.preview_path(&dir.join("a.txt"));
    paint(&mut app);
    let preview = app.preview_index().unwrap();
    let at = tab_point(&app, preview);
    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(at.0 + 20.0, at.1);
    assert!(app.tab_dragging());
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.preview_index(), Some(preview));
    click(&mut app, at);
    assert_eq!(app.preview_index(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 手动运行：截一张展开前台窗格（左右拆分，右边再上下拆，前台在右下）的图。
#[cfg(unix)]
#[test]
#[ignore = "截图，手动运行"]
fn shoot_expanded_pane() {
    let dir = sample_folder("panes-expand-shot");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("short.rs"));
    app.run_action(Action::SplitDown);
    app.run_action(Action::ToggleExpandedPane);
    app.focus = Focus::Editor;
    app.relayout();
    shoot(&mut app, "expanded-pane");
    let _ = std::fs::remove_dir_all(&dir);
}
