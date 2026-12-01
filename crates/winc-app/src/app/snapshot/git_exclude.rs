//! 文件树的本地 Git 忽略规则测试。

use std::process::Command as GitCommand;

use super::*;

#[test]
fn tree_excludes_files_and_folders_in_the_shared_git_directory() {
    let dir = sample_folder("git-exclude");
    if GitCommand::new("git").arg("--version").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "CI 上必须能运行 git");
        eprintln!("跳过：无法运行 git");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let git = |root: &Path, args: &[&str]| {
        let out = GitCommand::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    };
    let primary = dir.join("primary");
    let linked = dir.join("linked");
    std::fs::create_dir(&primary).unwrap();
    git(&primary, &["init", "-q"]);
    git(
        &primary,
        &[
            "-c",
            "user.name=Winc",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--allow-empty",
            "-qm",
            "Initial commit",
        ],
    );
    git(
        &primary,
        &["worktree", "add", "-qb", "linked", linked.to_str().unwrap()],
    );
    let exclude = primary.join(".git/info/exclude");
    let original = b"# Existing comment \xff\r\n/private";
    std::fs::write(&exclude, original).unwrap();
    std::fs::write(primary.join("report[1].txt"), "").unwrap();
    std::fs::create_dir(linked.join("generated data")).unwrap();
    std::fs::write(linked.join("generated data/result.txt"), "").unwrap();
    std::fs::write(linked.join(".gitignore"), "cache/\n").unwrap();

    let add = |app: &mut App, path: &Path, is_dir: bool| {
        paint(app);
        let ws = app.editor.workspace.as_ref().unwrap();
        let at = tree_row_center(app, ws.row_of(path).unwrap());
        right_click(app, at);
        if !is_dir && std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
            shoot(app, "git-exclude-file-menu");
        }
        let item = MenuCommand::GitExclude { is_dir };
        assert!(menu_commands(app).contains(&(item, true)));
        app.run_menu_command(item);
        app.poll_branch_ops();
    };

    let mut app = app_with(&primary, false);
    app.settings_toggle(Setting::GitModule);
    add(&mut app, &primary.join("report[1].txt"), false);
    git(&primary, &["check-ignore", "-q", "--", "report[1].txt"]);

    let mut app = app_with(&linked, false);
    app.settings_toggle(Setting::GitModule);
    add(&mut app, &linked.join("generated data"), true);
    git(
        &linked,
        &["check-ignore", "-q", "--", "generated data/result.txt"],
    );
    assert_eq!(
        std::fs::read(&exclude).unwrap(),
        b"# Existing comment \xff\r\n/private\r\n/report\\[1\\].txt\r\n/generated data/\r\n"
    );
    let before = std::fs::read(&exclude).unwrap();
    app.git_exclude(&linked.join("generated data"), true);
    app.poll_branch_ops();
    assert_eq!(std::fs::read(&exclude).unwrap(), before);
    assert_eq!(
        std::fs::read(linked.join(".gitignore")).unwrap(),
        b"cache/\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
