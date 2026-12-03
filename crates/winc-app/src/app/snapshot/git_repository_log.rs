//! 从文件树打开仓库日志的跨平台测试。

use std::process::Command as GitCommand;

use super::*;
use crate::keymap::{self, Action, Preset};

/// 文件树菜单和同一个快捷键都打开选中的仓库，支持编辑区和面板两种日志位置。
#[test]
fn repository_log_uses_the_selected_tree_root() {
    let dir = sample_folder("git-repository-log");
    if GitCommand::new("git").arg("--version").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "CI 上必须能运行 git");
        eprintln!("跳过：无法运行 git");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let repo = |name: &str| {
        let root = dir.join(name);
        let init = GitCommand::new("git")
            .args(["init", "-q", "-b", "main"])
            .arg(&root)
            .output()
            .unwrap();
        assert!(init.status.success(), "{init:?}");
        let commit = GitCommand::new("git")
            .arg("-C")
            .arg(&root)
            .args([
                "-c",
                "user.name=Winc",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgSign=false",
                "commit",
                "--allow-empty",
                "-qm",
                name,
            ])
            .output()
            .unwrap();
        assert!(commit.status.success(), "{commit:?}");
        root
    };
    let backend = repo("backend");
    let frontend = repo("frontend");
    let menu = MenuCommand::GitAction(Action::GitShowLog);
    let key = if cfg!(target_os = "macos") {
        "cmd+9"
    } else {
        "alt+9"
    };
    let (shortcut, _) = keymap::parse_spec(key).unwrap();
    for placement in [
        winc_config::LogPlacement::Editor,
        winc_config::LogPlacement::Panel,
    ] {
        let mut app = app_with(&dir, false);
        app.config.git_log_placement = Some(placement);
        app.git.panel.docked = placement == winc_config::LogPlacement::Panel;
        app.settings_toggle(Setting::GitModule);
        assert!(app.git.repositories.contains(&frontend));
        app.git_set_root(Some(backend.clone()));
        paint(&mut app);
        let tree_row = |app: &App, path: &Path| {
            let ws = app.editor.workspace.as_ref().unwrap();
            tree_row_center(app, ws.row_of(path).unwrap())
        };
        let ordinary = tree_row(&app, &dir.join("src"));
        right_click(&mut app, ordinary);
        assert!(!menu_commands(&app).contains(&(menu, true)));
        app.dismiss_popup();
        let position = tree_row(&app, &frontend);
        right_click(&mut app, position);
        if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() && !app.git.panel.docked {
            shoot(&mut app, "tree-repository-log");
        }
        assert!(menu_commands(&app).contains(&(menu, true)));
        app.run_menu_command(menu);
        app.poll_log();
        assert_eq!(app.focus, app.log_focus());
        assert_eq!(app.active_log_root(), Some(frontend.as_path()));
        let log = app.log_view().unwrap();
        assert_eq!(log.query.branches, ["main"]);
        assert_eq!(log.commits[0].subject, "frontend");

        paint(&mut app);
        let position = tree_row(&app, &backend);
        click(&mut app, position);
        assert_eq!(app.focus, Focus::Tree);
        keymap::install(Preset::Idea, &Default::default());
        assert!(app.on_shortcut(shortcut));
        app.poll_log();
        assert_eq!(app.focus, app.log_focus());
        assert_eq!(app.active_log_root(), Some(backend.as_path()));
        let log = app.log_view().unwrap();
        assert_eq!(log.query.branches, ["main"]);
        assert_eq!(log.commits[0].subject, "backend");
    }

    // 分支尚在首次读取时，对当前仓库打开日志要等待分支，首次重绘不会提前加载全部分支。
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    app.git_set_root(Some(backend.clone()));
    app.git.branches.clear();
    app.git.status = None;
    app.set_git_running(true);
    app.git_show_log_for(backend.clone());
    paint(&mut app);
    {
        let log = app.log_view().unwrap();
        assert!(app.log_loading(log));
        assert!(!log.is_loading());
        assert!(log.commits.is_empty());
    }
    app.set_git_running(false);
    app.git_refresh();
    app.poll_git();
    app.poll_log();
    {
        let log = app.log_view().unwrap();
        assert_eq!(log.query.branches, ["main"]);
        assert_eq!(log.commits[0].subject, "backend");
    }

    // 仓库内指向另一已知仓库的符号链接仍识别为目标仓库根目录。
    #[cfg(unix)]
    {
        let link = backend.join("linked-frontend");
        std::os::unix::fs::symlink(&frontend, &link).unwrap();
        assert_eq!(app.git_root_at(&link), Some(frontend));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开差异后，详情栏继续标出刚打开的文件。
#[test]
fn the_git_panel_keeps_the_opened_file_selected() {
    use crate::app::git::log::LogTarget;

    let root = sample_folder("git-panel-file-selection");
    if GitCommand::new("git").arg("--version").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "CI 上必须能运行 git");
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    let git = |args: &[&str]| {
        let output = GitCommand::new("git")
            .arg("-C")
            .arg(&root)
            .args([
                "-c",
                "user.name=Winc",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "Add sample"]);
    std::fs::write(
        root.join("a.txt"),
        "changed
",
    )
    .unwrap();
    git(&["add", "a.txt", "short.rs"]);
    git(&["commit", "-qm", "Update samples"]);

    let mut app = app_with(&root, false);
    app.git.panel.docked = true;
    app.settings_toggle(Setting::GitModule);
    app.git_set_root(Some(root.clone()));
    app.git_show_log_for(root.clone());
    app.poll_log();
    app.git.panel.height = Some(460.0);
    app.relayout();
    paint(&mut app);
    let file_point = |app: &App, wanted: usize| {
        let (row, _) = app
            .hits
            .log
            .iter()
            .find(|(rect, target)| *target == LogTarget::File(wanted) && rect.h > 10.0)
            .expect("a visible changed file");
        (row.x + row.w * 0.65, row.y + row.h / 2.0)
    };
    let point = file_point(&app, 0);
    click(&mut app, point);
    assert!(app.editor.active().is_some_and(|doc| doc.diff.is_some()));
    assert_eq!(app.log_view().unwrap().opened_file, Some(0));
    app.on_mouse_move(16.0, 16.0);
    shoot_if_asked(&mut app, "git-panel-opened-file");

    paint(&mut app);
    let point = file_point(&app, 1);
    click(&mut app, point);
    assert_eq!(app.log_view().unwrap().opened_file, Some(1));
    app.press_log(LogTarget::Row(1));
    assert_eq!(app.log_view().unwrap().opened_file, None);
    let _ = std::fs::remove_dir_all(&root);
}
