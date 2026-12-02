//! Git 更改列表的跨平台显示模式测试，不依赖外部 Git 进程。

use super::*;
use winc_editor::git::{Change, Entry, Status};

#[test]
fn copy_path_shortcuts_follow_the_changes_list_selection() {
    use crate::app::CommitTarget;
    use crate::keymap::{self, Action, Context, Preset};

    let folder = sample_folder("git-changes-copy-paths");
    let mut app = app_with(&folder, false);
    let root = app.editor.root().unwrap().to_path_buf();
    app.open_path(&root.join("short.rs"));
    let current = root.join("a");
    let other = root.join("b");
    let status = |repo: &Path| Status {
        entries: ["first.rs", "second.rs"]
            .map(|name| Entry {
                path: repo.join(name),
                from: None,
                staged: None,
                unstaged: Some(Change::Modified),
                is_dir: false,
            })
            .to_vec(),
        ..Status::default()
    };
    // 离开 b 会保留它的状态，供「显示全部仓库」的文件列表读取。
    app.git.root = Some(other.clone());
    app.git.status = Some(status(&other));
    app.git_set_root(None);
    app.git.repositories = vec![current.clone(), other.clone()];
    app.git.root = Some(current.clone());
    app.git.status = Some(status(&current));
    app.state.commit_all_repositories = Some(true);
    app.git.commit.other_selected = Some((other.clone(), other.join("first.rs")));
    app.focus = Focus::CommitList;
    let mut custom = keymap::Custom::default();
    custom.set(
        Action::CopyFileName,
        vec![keymap::parse_spec("ctrl+alt+f12").unwrap()],
    );
    keymap::install(Preset::VsCode, &custom);
    let copy = |app: &mut App, action| {
        let bindings = keymap::current();
        let binding = bindings
            .iter()
            .find(|b| b.action == action && b.when.covers(Context::Changes))
            .unwrap();
        assert!(app.on_shortcut(binding.first));
        if let Some(second) = binding.second {
            assert!(app.on_shortcut(second));
        }
    };
    copy(&mut app, Action::CopyPath);
    assert_eq!(
        app.clipboard.copied.as_deref().map(Path::new),
        Some(other.join("first.rs").as_path())
    );
    copy(&mut app, Action::CopyFileName);
    assert_eq!(app.clipboard.copied.as_deref(), Some("first.rs"));

    // Ctrl/⌘ 单击切回当前仓库并加选，快捷键按列表顺序复制，普通文档仍留在编辑区。
    let toggle = |app: &mut App, index| {
        app.pointer.modifiers = command_modifiers();
        app.press_commit(CommitTarget::File(index));
        app.pointer.modifiers = Default::default();
    };
    app.git.commit.hits_generation = app.git.generation;
    toggle(&mut app, 1);
    copy(&mut app, Action::CopyPath);
    assert_eq!(
        app.clipboard.copied.as_deref().map(Path::new),
        Some(current.join("second.rs").as_path())
    );
    toggle(&mut app, 0);
    copy(&mut app, Action::CopyRelativePath);
    let copied = app.clipboard.copied.clone().unwrap();
    assert_eq!(
        copied.lines().map(Path::new).collect::<Vec<_>>(),
        [Path::new("a/first.rs"), Path::new("a/second.rs")]
    );
    copy(&mut app, Action::CopyFileName);
    assert_eq!(app.clipboard.copied.as_deref(), Some("first.rs\nsecond.rs"));

    // 取消全部选择后，不能复制活动文档或之前在 b 中选过的文件。
    toggle(&mut app, 1);
    toggle(&mut app, 0);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(root.join("short.rs").as_path())
    );
    copy(&mut app, Action::CopyPath);
    copy(&mut app, Action::CopyFileName);
    assert_eq!(app.clipboard.copied.as_deref(), Some("first.rs\nsecond.rs"));
    std::fs::remove_dir_all(&folder).unwrap();
}

/// 暂存区视图按暂存区和工作区分组；切换视图只改变分组，不改变仓库状态。
#[test]
fn staging_groups_partition_index_and_worktree_changes() {
    use crate::app::CommitGroup::{Changes, Conflicts, Staged, Untracked};

    let folder = sample_folder("git-staging-groups");
    let mut app = app_with(&folder, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let status = Status {
        entries: [
            ("src/added.rs", Some(Change::Added), None),
            ("src/modified.rs", None, Some(Change::Modified)),
            (
                "src/partial.rs",
                Some(Change::Modified),
                Some(Change::Modified),
            ),
            ("src/untracked.rs", None, Some(Change::Untracked)),
            ("src/conflict.rs", None, Some(Change::Conflicted)),
        ]
        .into_iter()
        .map(|(path, staged, unstaged)| Entry {
            path: root.join(path),
            from: None,
            staged,
            unstaged,
            is_dir: false,
        })
        .collect(),
        ..Status::default()
    };
    app.git.root = Some(root);
    app.git.status = Some(status.clone());
    app.settings_toggle(Setting::GitStagingArea);

    let rows = app.commit_rows();
    assert_eq!(rows.group(Staged), [0, 2]);
    assert_eq!(rows.group(Changes), [1, 2, 3]);
    assert_eq!(rows.group(Conflicts), [4]);
    assert!(rows.group(Untracked).is_empty());

    // 显式切回勾选式会重新分组，但不能改动暂存区或工作区的状态。
    app.settings_toggle(Setting::GitStagingArea);
    let rows = app.commit_rows();
    assert!(rows.group(Staged).is_empty());
    assert_eq!(rows.group(Changes), [0, 1, 2]);
    assert_eq!(rows.group(Untracked), [3]);
    assert_eq!(app.git.status.as_ref(), Some(&status));

    std::fs::remove_dir_all(&folder).unwrap();
}
