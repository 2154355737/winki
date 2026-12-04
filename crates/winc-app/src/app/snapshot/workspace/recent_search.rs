//! 开始页和项目名菜单中最近项搜索的测试：按名称或路径筛选目录和文件、空状态、动作项不受影响。

use super::*;
use crate::app::StartAction;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, PopupRow};
use winit::event::MouseButton;

/// 规范化后的目录 `dir`，与最近列表中记录的形式相同。
fn canonical(dir: PathBuf) -> PathBuf {
    winc_config::files::canonicalize(&dir).unwrap()
}

/// 开始页「最近」列表里显示的目录下标（打开一项的动作）。
fn shown_recent(app: &App) -> Vec<usize> {
    app.hits
        .start
        .iter()
        .filter_map(|(_, action)| match action {
            StartAction::Recent(i) => Some(*i),
            _ => None,
        })
        .collect()
}

/// 开始页「最近」列表里显示的打开动作（目录和文件）。
fn shown_start_opens(app: &App) -> Vec<StartAction> {
    app.hits
        .start
        .iter()
        .filter_map(|(_, action)| match action {
            StartAction::Recent(_) | StartAction::RecentFile(_) => Some(*action),
            _ => None,
        })
        .collect()
}

/// 项目名菜单中是否仍有「清空」或「从最近列表移除」管理项。
fn has_recent_management(app: &App) -> bool {
    let menu = app.overlays.context_menu.as_ref().unwrap();
    fn walk(rows: &[PopupRow], entries: &[MenuEntry]) -> bool {
        rows.iter().any(|row| match row {
            PopupRow::Item { tag, .. } => matches!(
                MenuEntry::command_at(entries, *tag),
                Some(MenuCommand::ClearRecent | MenuCommand::RemoveRecentFolder(_))
            ),
            PopupRow::Submenu { rows, .. } => walk(rows, entries),
            _ => false,
        })
    }
    walk(&menu.popup.as_ref().unwrap().levels[0].rows, &menu.entries)
}

#[test]
fn the_start_page_filters_recent_folders_by_name_or_path() {
    let alpha = sample_folder("recent-search-alpha");
    let bravo = sample_folder("recent-search-bravo");
    let nest = sample_folder("recent-search-nest/charlie");
    let mut app = blank_app(false);
    app.state.recent = vec![
        canonical(alpha.clone()),
        canonical(bravo.clone()),
        canonical(nest.clone()),
    ];
    paint(&mut app);
    assert_eq!(shown_recent(&app), [0, 1, 2]);
    assert!(
        app.hits
            .start
            .iter()
            .any(|(_, action)| *action == StartAction::RecentSearch)
    );

    app.start_recent.set_text("BRAVO");
    paint(&mut app);
    assert_eq!(shown_recent(&app), [1]);

    app.start_recent.set_text("nest");
    paint(&mut app);
    assert_eq!(shown_recent(&app), [2]);

    app.start_recent.set_text("zzzz");
    paint(&mut app);
    assert!(shown_recent(&app).is_empty());

    app.start_recent.set_text("");
    paint(&mut app);
    assert_eq!(shown_recent(&app), [0, 1, 2]);

    // 筛选后移除的是原来的下标，不会误删其他项。
    app.start_recent.set_text("bravo");
    paint(&mut app);
    assert_eq!(shown_recent(&app), [1]);
    app.run_start_action(StartAction::Forget(1));
    assert_eq!(app.state.recent.len(), 2);
    assert_eq!(app.state.recent[0], canonical(alpha.clone()));
    assert_eq!(app.state.recent[1], canonical(nest.clone()));

    for dir in [&alpha, &bravo, nest.parent().unwrap()] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn clicking_the_start_page_search_focuses_the_field() {
    let folder = sample_folder("recent-search-focus");
    let mut app = blank_app(false);
    app.state.recent = vec![canonical(folder.clone())];
    paint(&mut app);
    let row = app
        .hits
        .start
        .iter()
        .find(|(_, action)| *action == StartAction::RecentSearch)
        .unwrap()
        .0;
    app.on_mouse_move(row.x + 20.0, row.y + row.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.focus, Focus::StartRecent);
    let _ = std::fs::remove_dir_all(&folder);
}

/// 开始页上某项的点击区域。
fn start_hit(app: &App, action: StartAction) -> Rect {
    app.hits.start.iter().find(|(_, a)| *a == action).unwrap().0
}

#[test]
fn filtering_recent_folders_does_not_move_the_start_page() {
    let mut app = blank_app(false);
    // 超过未筛选时的显示上限，用以确认有查询时也不会把最近一段拉高。
    app.state.recent = (0..12)
        .map(|i| PathBuf::from(format!("/tmp/recent-stable-item-{i}")))
        .collect();
    paint(&mut app);
    assert_eq!(shown_recent(&app).len(), 8);
    let settings = start_hit(&app, StartAction::Settings);
    let search = start_hit(&app, StartAction::RecentSearch);
    let clear = start_hit(&app, StartAction::ClearRecent);
    assert!(search.right() <= clear.x, "search must not overlap Clear");

    // 命中一条、命中多条、没有命中：标题、「开始」、搜索框和清空按钮的位置保持不变。
    app.start_recent.set_text("item-3");
    paint(&mut app);
    assert_eq!(shown_recent(&app), [3]);
    assert_eq!(start_hit(&app, StartAction::Settings), settings);
    assert_eq!(start_hit(&app, StartAction::RecentSearch), search);
    assert_eq!(start_hit(&app, StartAction::ClearRecent), clear);

    app.start_recent.set_text("item-");
    paint(&mut app);
    assert_eq!(shown_recent(&app).len(), 8);
    assert_eq!(start_hit(&app, StartAction::Settings), settings);
    assert_eq!(start_hit(&app, StartAction::RecentSearch), search);
    assert_eq!(start_hit(&app, StartAction::ClearRecent), clear);

    app.start_recent.set_text("zzzz");
    paint(&mut app);
    assert!(shown_recent(&app).is_empty());
    assert_eq!(start_hit(&app, StartAction::Settings), settings);
    assert_eq!(start_hit(&app, StartAction::RecentSearch), search);
    assert_eq!(start_hit(&app, StartAction::ClearRecent), clear);
}

#[test]
fn the_start_page_search_filters_recent_folders_and_files() {
    let folder = sample_folder("recent-search-mixed-dir");
    let nest = tempfile::tempdir().unwrap();
    let file = nest.path().join("unique-notes.txt");
    std::fs::write(&file, b"hi").unwrap();
    let mut app = blank_app(false);
    app.state.recent = vec![canonical(folder.clone())];
    app.state.remember_file(&file, 1);
    paint(&mut app);
    assert!(shown_start_opens(&app).contains(&StartAction::Recent(0)));
    assert!(
        shown_start_opens(&app)
            .iter()
            .any(|a| matches!(a, StartAction::RecentFile(_)))
    );
    assert!(
        app.hits
            .start
            .iter()
            .any(|(_, action)| *action == StartAction::ClearRecent)
    );

    app.start_recent.set_text("unique-notes");
    paint(&mut app);
    assert_eq!(shown_recent(&app), [] as [usize; 0]);
    assert_eq!(
        shown_start_opens(&app)
            .iter()
            .filter(|a| matches!(a, StartAction::RecentFile(_)))
            .count(),
        1
    );

    app.start_recent.set_text("mixed-dir");
    paint(&mut app);
    assert_eq!(shown_recent(&app), [0]);
    assert!(
        !shown_start_opens(&app)
            .iter()
            .any(|a| matches!(a, StartAction::RecentFile(_)))
    );

    app.start_recent.set_text("");
    paint(&mut app);
    assert!(shown_start_opens(&app).contains(&StartAction::Recent(0)));
    assert!(
        shown_start_opens(&app)
            .iter()
            .any(|a| matches!(a, StartAction::RecentFile(_)))
    );

    let _ = std::fs::remove_dir_all(&folder);
}

/// 项目名菜单第一级中的命令（含子菜单里的不算）。
fn top_commands(app: &App) -> Vec<MenuCommand> {
    let menu = app.overlays.context_menu.as_ref().unwrap();
    let popup = menu.popup.as_ref().unwrap();
    popup.levels[0]
        .rows
        .iter()
        .filter_map(|row| match row {
            PopupRow::Item {
                tag, enabled: true, ..
            } => MenuEntry::command_at(&menu.entries, *tag),
            _ => None,
        })
        .collect()
}

fn has_search(app: &App) -> bool {
    app.popup().is_some_and(|popup| {
        popup.levels[0]
            .rows
            .iter()
            .any(|row| matches!(row, PopupRow::Search))
    })
}

#[test]
fn the_project_menu_filters_recent_folders_and_keeps_actions() {
    let alpha = sample_folder("recent-menu-alpha");
    let bravo = sample_folder("recent-menu-bravo");
    let charlie = sample_folder("recent-menu-charlie");
    let mut app = blank_app(false);
    app.state.recent = vec![
        canonical(alpha.clone()),
        canonical(bravo.clone()),
        canonical(charlie.clone()),
    ];
    app.open_context_menu(MenuTarget::Project, (10.0, 10.0));
    assert!(has_search(&app));
    assert_eq!(app.focus, Focus::ProjectRecent);
    assert!(matches!(
        app.popup().unwrap().levels[0].rows[0],
        PopupRow::Search
    ));
    assert!(has_recent_management(&app));

    let commands = top_commands(&app);
    assert!(commands.contains(&MenuCommand::OpenRecent(0)));
    assert!(commands.contains(&MenuCommand::OpenRecent(1)));
    assert!(commands.contains(&MenuCommand::OpenRecent(2)));
    assert!(commands.contains(&MenuCommand::NewWindow));
    assert!(commands.contains(&MenuCommand::OpenFolder));

    app.project_recent.set_text("bravo");
    app.apply_project_recent_filter();
    let commands = top_commands(&app);
    assert!(!commands.contains(&MenuCommand::OpenRecent(0)));
    assert!(commands.contains(&MenuCommand::OpenRecent(1)));
    assert!(!commands.contains(&MenuCommand::OpenRecent(2)));
    assert!(commands.contains(&MenuCommand::NewWindow));
    assert!(commands.contains(&MenuCommand::OpenFolder));
    assert!(has_search(&app));
    assert!(has_recent_management(&app));

    app.project_recent.set_text("no-such-folder");
    app.apply_project_recent_filter();
    let commands = top_commands(&app);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, MenuCommand::OpenRecent(_)))
    );
    assert!(commands.contains(&MenuCommand::NewWindow));
    assert!(commands.contains(&MenuCommand::OpenFolder));
    assert!(has_search(&app));
    assert!(has_recent_management(&app));
    let popup = app.popup().unwrap();
    assert!(popup.levels[0].rows.iter().any(|row| matches!(
        row,
        PopupRow::Item { enabled: false, label, .. }
            if label.title.contains("无匹配") || label.title.contains("No matching")
    )));

    app.project_recent.set_text("");
    app.apply_project_recent_filter();
    let commands = top_commands(&app);
    assert!(commands.contains(&MenuCommand::OpenRecent(0)));
    assert!(commands.contains(&MenuCommand::OpenRecent(2)));

    for dir in [&alpha, &bravo, &charlie] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn start_page_and_project_menu_share_matching_rules() {
    let file = sample_folder("recent-match-main");
    let project = file.join("team.winc-project");
    std::fs::write(&project, r#"{ "folders": [ { "path": "." } ] }"#).unwrap();
    let other = sample_folder("recent-match-other");
    let mut app = blank_app(false);
    app.open_from_outside(&project);
    app.open_folder_now(&other);
    // 最近列表里既有项目文件也有普通目录。
    assert!(app.state.recent.iter().any(|p| p == &project));
    assert!(app.recent_item_matches(
        app.state.recent.iter().position(|p| p == &project).unwrap(),
        "team"
    ));
    assert!(app.recent_item_matches(
        app.state.recent.iter().position(|p| p == &project).unwrap(),
        "项目"
    ));
    let other_i = app
        .state
        .recent
        .iter()
        .position(|p| p == &canonical(other.clone()))
        .unwrap();
    assert!(app.recent_item_matches(other_i, "other"));
    assert!(!app.recent_item_matches(other_i, "team"));

    for dir in [&file, &other] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
