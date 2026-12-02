//! 逐行追溯的测试：行号栏标注、未提交的行、悬停提示与跳到日志中的提交。

use super::*;

mod diff;

/// 在 `root` 中以作者 `who`（姓名、邮箱）提交 `file`，提交时间设为 `days` 天前。
fn dated_commit(root: &Path, file: &str, text: &str, message: &str, who: (&str, &str), days: i64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let date = format!("{} +0800", now - days * 86_400);
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    git_in(root, &["add", "."]);
    let ok = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", &format!("user.name={}", who.0), "-c"])
        .arg(format!("user.email={}", who.1))
        .args(["commit", "-q", "-m", message])
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(ok, "commit {message}");
}

/// 为 `src/server.rs` 生成三次提交：两个作者分别修改监听地址与连接处理，供逐行追溯使用。
fn blame_repo(root: &Path) {
    let zhang = ("张伟", "zhang@example.com");
    let alice = ("Alice Chen", "alice@example.com");
    let v1 = "use std::net::TcpListener;\n\nfn main() {\n    let listener = TcpListener::bind(\"127.0.0.1:8080\").unwrap();\n    for stream in listener.incoming() {\n        handle(stream.unwrap());\n    }\n}\n";
    dated_commit(
        root,
        "src/server.rs",
        v1,
        "服务器：监听 8080 端口",
        zhang,
        120,
    );
    let v2 = v1.replace("127.0.0.1:8080", "0.0.0.0:8080");
    dated_commit(root, "src/server.rs", &v2, "服务器：对外网开放", alice, 30);
    let v3 = v2.replace(
        "        handle(stream.unwrap());\n",
        "        let stream = stream.unwrap();\n        log::info!(\"连接 {:?}\", stream.peer_addr());\n        handle(stream);\n",
    );
    dated_commit(root, "src/server.rs", &v3, "记录每个连接的来源", zhang, 1);
}

#[test]
fn blame_annotates_lines_and_jumps_to_the_commit_in_the_log() {
    use crate::app::git::blame::BLAME_W;

    let Some((mut app, root)) = git_app("git-blame", false) else {
        return;
    };
    blame_repo(&root);
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    paint(&mut app);
    let width = app.layout.gutter.w;

    // 打开：行号栏多出一栏 `BLAME_W`；每一行的作者对应到各自的提交。
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    assert_eq!(app.layout.gutter.w, width + BLAME_W);
    let id = app.editor.active().unwrap().id;
    let blame = app.blame_of(id).expect("算好了");
    let summary = |line: usize| blame.commits[blame.lines[line] as usize].summary.clone();
    assert_eq!(summary(0), "服务器：监听 8080 端口");
    assert_eq!(summary(3), "服务器：对外网开放");
    assert_eq!(summary(5), "记录每个连接的来源");

    // 修改一行但不保存：重算后该行标记为「未提交」，其余行的归属不变。
    let at = app.editor.active().unwrap().text().line_start(1);
    app.select(at, at);
    app.run(winc_editor::Command::Insert("// 新加的一行\n".into()));
    paint(&mut app);
    let blame = app.blame_of(id).unwrap();
    assert!(blame.commits[blame.lines[1] as usize].uncommitted);
    assert_eq!(
        blame.commits[blame.lines[4] as usize].summary,
        "服务器：对外网开放"
    );

    // 悬停提示显示提交号和说明；点击在日志里选中那次提交。
    let l = app.layout;
    let y = l.text.y + 4.5 * app.fonts.line_height;
    let x = l.gutter.x + 40.0;
    assert_eq!(app.hover_at(x, y), Hover::Blame(4));
    let tip = app.blame_tip(4).unwrap().1;
    assert!(tip.contains("服务器：对外网开放"), "{tip}");
    click(&mut app, (x, y));
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    let selected = view.selected.map(|i| view.commits[i].subject.clone());
    assert_eq!(selected.as_deref(), Some("服务器：对外网开放"));
    // 日志显示完整的历史，不按该提交筛选。
    assert!(view.query.text.is_empty() && app.git.log.filter.text().is_empty());
    assert!(view.commits.len() > 1);

    // 回到文件再关闭追溯：行号栏恢复原来的宽度。
    app.open_path(&root.join("src/server.rs"));
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    assert_eq!(app.layout.gutter.w, width);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn blame_click_finds_a_commit_older_than_the_first_log_batch() {
    use std::fmt::Write as _;
    use std::io::Write as _;
    use std::process::Stdio;
    use winc_editor::git::log::BATCH;

    let Some((mut app, root)) = git_app("git-blame-deep-log", false) else {
        return;
    };
    blame_repo(&root);
    let head = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(head.status.success());
    let head = std::str::from_utf8(&head.stdout).unwrap().trim();
    // 一次写入整批空提交，使目标超出首批日志，同时保留原文件的逐行归属。
    let mut history = String::new();
    for i in 0..BATCH {
        let time = 1_800_000_000 + i;
        writeln!(
            history,
            "commit refs/heads/main\ncommitter Test <t@t> {time} +0000\ndata 7\nhistory"
        )
        .unwrap();
        if i == 0 {
            writeln!(history, "from {head}").unwrap();
        }
        history.push('\n');
    }
    let mut import = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    import
        .stdin
        .take()
        .unwrap()
        .write_all(history.as_bytes())
        .unwrap();
    assert!(import.wait().unwrap().success());

    app.git_refresh();
    let path = root.join("src/server.rs");
    app.open_path(&path);
    assert!(app.run_action(Action::GitBlame));
    let target = app.blame_commit(0).unwrap();
    assert_eq!(target.summary, "服务器：监听 8080 端口");

    assert!(app.run_action(Action::GitShowLog));
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.commits.len(), BATCH);
    assert!(view.commits.iter().all(|c| c.oid != target.oid));

    app.open_path(&path);
    paint(&mut app);
    let x = app.layout.gutter.x + 40.0;
    let y = app.layout.text.y + app.fonts.line_height / 2.0;
    assert_eq!(app.hover_at(x, y), Hover::Blame(0));
    click(&mut app, (x, y));

    // 逐批读取到该提交后选中；日志仍是完整的历史，不按该提交筛选。
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(target.oid.as_str()));
    assert!(view.query.text.is_empty() && app.git.log.filter.text().is_empty());
    assert!(view.commits.len() > BATCH);
    let details = view.details.as_ref().unwrap();
    assert_eq!(details.oid, target.oid);
    assert!(details.files.is_some());
    let _ = std::fs::remove_dir_all(&root);
}

/// 保存 `git blame` 算不了的文件（未跟踪、被忽略、不在仓库里）后不留下过了时刻的重算；已跟踪
/// 且已有追溯结果的文件保存后立即重算。
#[test]
fn saving_reblames_only_files_git_can_blame() {
    let Some((mut app, root)) = git_app("git-blame-saved", false) else {
        return;
    };
    blame_repo(&root);
    std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
    std::fs::write(root.join("run.log"), "x\n").unwrap();
    std::fs::write(root.join("src/draft.rs"), "x\n").unwrap();
    let outside = root.with_file_name("git-blame-saved-outside.rs");
    std::fs::write(&outside, "x\n").unwrap();
    app.git_refresh();
    app.poll_git();
    let edit_and_save = |app: &mut App, path: &Path| {
        app.open_path(path);
        paint(app);
        app.select(0, 0);
        app.run(winc_editor::Command::Insert("// 改\n".into()));
        paint(app);
        assert!(app.run_action(Action::Save));
        app.poll_blame();
        let now = Instant::now();
        app.blame_tick(now).filter(|&at| at <= now)
    };
    let unblamed = [
        root.join("src/draft.rs"),
        root.join("run.log"),
        outside.clone(),
    ];
    for path in unblamed {
        assert_eq!(edit_and_save(&mut app, &path), None, "{path:?}");
    }

    // 已跟踪的文件：不等停止输入就按保存的内容重算，不再留着重算的时刻。
    let server = root.join("src/server.rs");
    assert_eq!(edit_and_save(&mut app, &server), None);
    let id = app.editor.active().unwrap().id;
    let blame = app.blame_of(id).expect("算好了");
    assert!(blame.commits[blame.lines[0] as usize].uncommitted);
    assert_eq!(app.blame_tick(Instant::now()), None);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(&outside);
}

/// 所选代码的历史：只列出改过这几行的提交；前面有未提交的新增行时，行号先换算成 `HEAD`
/// 中的行号再查。
#[test]
fn the_history_of_selected_lines_lists_only_their_commits() {
    let Some((mut app, root)) = git_app("git-lines-history", false) else {
        return;
    };
    blame_repo(&root);
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    // 前面插入两行（不保存）：原来的第 4 行（监听地址）现在是第 6 行。
    app.select(0, 0);
    app.run(winc_editor::Command::Insert("// 一\n// 二\n".into()));
    paint(&mut app);
    let text = app.editor.active().unwrap().text();
    let (from, to) = (text.line_start(5), text.line_start(6) - 1);
    app.select(from, to);
    // 从编辑区的右键菜单选「显示所选代码的历史」。
    let id = app.editor.active().unwrap().id;
    let target = crate::app::input::context_menu::MenuTarget::Editor(id);
    app.open_context_menu(target, (0.0, 0.0));
    let action = Action::GitSelectionHistory;
    app.run_menu_command(crate::app::MenuCommand::GitAction(action));
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.query.lines, Some((4, 4)));
    let subjects: Vec<&str> = view.commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["服务器：对外网开放", "服务器：监听 8080 端口"]);
    let title = app
        .editor
        .active()
        .unwrap()
        .title
        .clone()
        .unwrap_or_default();
    assert!(title.starts_with("server.rs:4–4"), "{title}");
    let _ = std::fs::remove_dir_all(&root);
}

/// 悬停在行尾当前行追溯标注上时异步读取完整提交说明并显示详情提示，点击后跳转到日志中的提交。
/// 仅开启当前行追溯即可生效，未提交的行不显示提示且点击无效果。
#[test]
fn inline_blame_hover_shows_full_commit_and_click_opens_log() {
    let Some((mut app, root)) = git_app("git-inline-blame-hover", false) else {
        return;
    };
    let who = ("Alice Chen", "alice@example.com");
    let body = "改用全网卡地址监听\n\n方便容器环境直接转发请求";
    dated_commit(
        &root,
        "src/server.rs",
        "fn main() {\n    let addr = \"0.0.0.0:8080\";\n}\n",
        body,
        who,
        1,
    );
    app.git_refresh();
    app.open_path(&root.join("src/server.rs"));
    paint(&mut app);
    assert_eq!(app.blame_width(), 0.0);

    let line_start = app.editor.active().unwrap().text().line_start(1);
    app.select(line_start, line_start);
    paint(&mut app);
    let (rect, hit_line) = app.hits.inline_blame.expect("行尾追溯标注已记录命中区");
    assert_eq!(hit_line, 1);

    let cx = rect.x + rect.w / 2.0;
    let cy = rect.y + rect.h / 2.0;
    assert_eq!(app.hover_at(cx, cy), Hover::InlineBlame(1));
    app.on_mouse_move(cx, cy);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Pointer);
    paint(&mut app);

    let commit = app.blame_commit(1).expect("该行有提交");
    let (_, tip) = app.inline_blame_tip(1).expect("悬停提示可用");
    assert!(tip.contains("改用全网卡地址监听"), "{tip}");
    assert!(tip.contains("方便容器环境直接转发请求"), "{tip}");
    assert!(tip.contains("Alice Chen"), "{tip}");
    assert!(tip.contains(&commit.oid), "{tip}");
    assert_eq!(commit.oid.len(), 40);
    let abs = crate::app::git::log::local_text(commit.time, commit.offset);
    assert!(tip.contains(&abs), "{tip}");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let rel = crate::app::git::blame::blame_time(&commit, now);
    assert!(tip.contains(&rel), "{tip}");

    // 点击标注跳转到日志并选中该提交。
    click(&mut app, (cx, cy));
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(commit.oid.as_str()));

    // 回到文件并编辑为未提交的行：不显示标注的点击区域和提示。
    app.open_path(&root.join("src/server.rs"));
    let pos = app.editor.active().unwrap().text().line_start(1);
    app.select(pos, pos);
    app.run(winc_editor::Command::Insert("// 未提交\n".into()));
    paint(&mut app);
    let pos = app.editor.active().unwrap().text().line_start(1);
    app.select(pos, pos);
    paint(&mut app);
    assert_eq!(app.hits.inline_blame, None);
    assert_eq!(app.inline_blame_tip(1), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// 把离屏界面的窗口改为 `size`（逻辑像素）并重新布局。
fn resize_app(app: &mut App, size: (f32, f32)) {
    let renderer = offscreen(app, size, SCALE);
    app.frame.renderer = Some(renderer);
    app.relayout();
    app.clamp_scroll();
}

/// 窄窗口、长行与自动换行下，行尾当前行追溯会避让滚动条并分级截短；放不下时自动降级到状态栏，
/// 悬停状态栏项可打开完整的提交详情卡片，点击状态栏项或卡片中的链接均可跳转到 Git 日志。
#[test]
fn narrow_window_truncates_inline_blame_and_falls_back_to_status_bar() {
    use crate::app::StatusItem;
    use crate::app::git::blame::InlineBlameDisplay;
    use crate::app::lsp::tip::TipCard;
    use crate::theme::SCROLLBAR_HIT;

    let Some((mut app, root)) = git_app("git-inline-blame-narrow", false) else {
        return;
    };
    let who = ("Alice Chen", "alice@example.com");
    let body = "这是一条非常长的提交说明，用来验证窗口变窄时行内追溯会自动截短并在放不下时转由状态栏承接\n\n补充细节：完整说明依然可以在详情卡片中查看";
    let short_line = "let x = 1;";
    let long_line = "let very_long_variable_name = compute_something_with_many_arguments(alpha, beta, gamma, delta, epsilon);";
    let content = format!("{short_line}\n{long_line}\n");
    dated_commit(&root, "src/narrow.rs", &content, body, who, 2);
    app.git_refresh();
    app.open_path(&root.join("src/narrow.rs"));
    paint(&mut app);

    // 较窄窗口 + 短行：行尾能显示但放不下整句长说明，截短且不侵入垂直滚动条区域；状态栏不重复显示。
    resize_app(&mut app, (640.0, 500.0));
    app.select(0, 0);
    paint(&mut app);
    assert_eq!(app.inline_blame_display(), InlineBlameDisplay::Truncated);
    let (hit_rect, hit_line) = app.hits.inline_blame.expect("行尾截短后仍保留命中区");
    assert_eq!(hit_line, 0);
    assert!(
        hit_rect.right() <= app.layout.text.right() - SCROLLBAR_HIT,
        "行尾标注不应与垂直滚动条重叠: hit={hit_rect:?}, text={:?}",
        app.layout.text
    );
    assert!(
        !app.hits
            .status
            .iter()
            .any(|(_, item)| *item == StatusItem::Blame),
        "行尾已显示时状态栏不重复显示"
    );

    // 窄窗口 + 长行：行尾空间不足自动隐藏，转由状态栏兜底展示。
    let line1 = app.editor.active().unwrap().text().line_start(1);
    app.select(line1, line1);
    paint(&mut app);
    assert_eq!(app.inline_blame_display(), InlineBlameDisplay::Hidden);
    assert_eq!(app.hits.inline_blame, None);
    let status_rect = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Blame)
        .expect("行尾放不下时状态栏应出现当前行追溯兜底项")
        .0;

    // 悬停状态栏兜底项并停留满延迟后，弹出交互式提交详情卡片；移入卡片后保持显示。
    let sx = status_rect.x + status_rect.w / 2.0;
    let sy = status_rect.y + status_rect.h / 2.0;
    app.pointer.cursor_inside = true;
    app.on_mouse_move(sx, sy);
    assert_eq!(app.pointer.hover, Hover::Status(StatusItem::Blame));
    app.overlays.tooltip.since = Some(
        std::time::Instant::now()
            - crate::theme::TOOLTIP_DELAY
            - crate::app::animation::TOOLTIP_FADE,
    );
    paint(&mut app);
    let card = app
        .hits
        .lsp_tips
        .iter()
        .find(|hit| hit.card == TipCard::Blame)
        .copied()
        .expect("悬停状态栏追溯项应绘制提交详情卡片");
    let full_text: String = app
        .blame_card_layout()
        .borrow()
        .lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        full_text.contains("补充细节：完整说明依然可以在详情卡片中查看"),
        "{full_text}"
    );
    assert!(full_text.contains("Alice Chen"), "{full_text}");

    // 鼠标移入详情卡片：保持悬停与卡片显示。
    app.on_mouse_move(
        card.view.x + card.view.w / 2.0,
        card.view.y + card.view.h / 2.0,
    );
    paint(&mut app);
    assert_eq!(app.pointer.hover, Hover::Status(StatusItem::Blame));
    assert!(
        app.hits
            .lsp_tips
            .iter()
            .any(|hit| hit.card == TipCard::Blame)
    );

    // 开启自动换行且末段顶到右边界：同样隐藏行尾并由状态栏兜底（先清除切换自动换行的临时提示）。
    app.config.word_wrap = Some(true);
    app.word_wrap_changed();
    app.status.message = None;
    app.status.until = None;
    app.on_mouse_move(0.0, 0.0);
    let wrap_cells =
        ((app.layout.text.w - app.text_pad() - SCROLLBAR_HIT) / app.metrics.cell).floor() as usize;
    let wrapped_line = "a".repeat(wrap_cells.saturating_sub(2));
    dated_commit(
        &root,
        "src/wrapped.rs",
        &format!("{wrapped_line}\n"),
        body,
        who,
        2,
    );
    app.open_path(&root.join("src/wrapped.rs"));
    app.select(0, 0);
    paint(&mut app);
    assert_eq!(app.inline_blame_display(), InlineBlameDisplay::Hidden);
    assert!(
        app.hits
            .status
            .iter()
            .any(|(_, item)| *item == StatusItem::Blame)
    );

    // 点击状态栏兜底项跳转到 Git 日志并选中该提交。
    let commit = app.blame_commit(0).expect("该行有提交");
    let status_rect = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Blame)
        .expect("状态栏兜底项可用")
        .0;
    click(
        &mut app,
        (
            status_rect.x + status_rect.w / 2.0,
            status_rect.y + status_rect.h / 2.0,
        ),
    );
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(commit.oid.as_str()));
    let _ = std::fs::remove_dir_all(&root);
}

/// 命令「查看当前行提交详情」在极窄窗口、关闭行内追溯或长提交说明时均可立即弹出可滚动卡片，
/// 点击卡片内的「在日志中显示」或执行「在日志中查看当前行提交」可直接跳转到 Git 日志，按 Esc 关闭。
#[test]
fn blame_card_command_scrolls_long_commit_and_links_to_log() {
    use crate::app::lsp::tip::TipCard;
    use winit::event::{MouseScrollDelta, TouchPhase};
    use winit::keyboard::{Key, NamedKey};

    let Some((mut app, root)) = git_app("git-blame-card-command", false) else {
        return;
    };
    let who = ("Bob Lin", "bob@example.com");
    let mut body = String::from("重构布局模块以适配极窄窗口\n");
    for i in 1..=30 {
        body.push_str(&format!(
            "\n第 {i} 条改动说明：确保长提交正文在卡片内可滚动查看全部内容。"
        ));
    }
    dated_commit(
        &root,
        "src/layout.rs",
        "pub fn layout_all_the_panels_with_a_very_long_signature_that_fills_narrow_viewport() {}\n",
        &body,
        who,
        3,
    );
    app.config.git_inline_blame = Some(false);
    app.git_refresh();
    app.open_path(&root.join("src/layout.rs"));
    resize_app(&mut app, (640.0, 480.0));
    app.select(0, 0);
    paint(&mut app);

    // 右键菜单中包含「查看当前行提交详情」。
    let id = app.editor.active().unwrap().id;
    app.open_context_menu(
        crate::app::input::context_menu::MenuTarget::Editor(id),
        (0.0, 0.0),
    );
    assert!(menu_commands(&app).contains(&(
        crate::app::MenuCommand::GitAction(Action::GitLineCommitDetails),
        true
    )));
    app.dismiss_popup();

    // 即使关闭了行内追溯，执行命令后仍能读取并立即在光标处弹出可滚动详情卡片。
    assert!(app.run_action(Action::GitLineCommitDetails));
    paint(&mut app);
    // 后台读取完整提交说明后再次绘制。
    paint(&mut app);
    let card = app
        .hits
        .lsp_tips
        .iter()
        .find(|hit| hit.card == TipCard::Blame)
        .copied()
        .expect("命令应立即弹出提交详情卡片");
    assert!(card.max_scroll() > 0.0, "长提交说明应可滚动: {card:?}");
    assert!(
        card.view.y >= 0.0 && card.view.bottom() <= app.layout.window.bottom(),
        "卡片应限制在窗口范围内: {card:?}"
    );

    // 滚轮滚动到底部后，点击卡片尾部的「在日志中显示」链接直接跳转到日志。
    app.pointer.cursor_inside = true;
    app.on_mouse_move(
        card.view.x + card.view.w / 2.0,
        card.view.y + card.view.h / 2.0,
    );
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -3.0), TouchPhase::Moved);
    paint(&mut app);
    assert!(app.lsp_tip_scroll(TipCard::Blame, card.stamp) > 0.0);

    // 滚到底部并定位链接坐标后点击，应关闭卡片并跳转到日志。
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -50.0), TouchPhase::Moved);
    paint(&mut app);
    let card = app
        .hits
        .lsp_tips
        .iter()
        .find(|hit| hit.card == TipCard::Blame)
        .copied()
        .expect("卡片仍在显示");
    let link_at = {
        let layout = app.blame_card_layout().borrow();
        let (para, range) = layout
            .lines
            .iter()
            .enumerate()
            .find_map(|(i, line)| line.links.first().map(|(r, _)| (i, r.clone())))
            .expect("卡片包含跳转日志链接");
        let row = layout
            .map
            .rows
            .iter()
            .find(|r| r.para == para && r.bytes.start <= range.start && range.start < r.bytes.end)
            .expect("链接所在行已排版");
        let x0 = layout.map.x_of(row, range.start);
        let x1 = layout.map.x_of(row, range.end.min(row.bytes.end));
        let scroll = app.lsp_tip_scroll(TipCard::Blame, card.stamp);
        let section = card.sections[0].unwrap();
        (
            section.x + (x0 + x1) / 2.0,
            card.view.y - scroll + section.y + row.top + row.height / 2.0,
        )
    };
    let commit = app.blame_commit(0).expect("已有提交");
    click(&mut app, link_at);
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(commit.oid.as_str()));

    // 回到文件：再打开卡片按 Esc 关闭，再通过命令「在日志中查看当前行提交」跳转。
    app.open_path(&root.join("src/layout.rs"));
    app.select(0, 0);
    paint(&mut app);
    assert!(app.run_action(Action::GitLineCommitDetails));
    paint(&mut app);
    assert!(
        app.hits
            .lsp_tips
            .iter()
            .any(|hit| hit.card == TipCard::Blame)
    );
    assert!(!app.lsp_card_stroke(&Key::Named(NamedKey::Escape), None));
    paint(&mut app);
    assert!(
        !app.hits
            .lsp_tips
            .iter()
            .any(|hit| hit.card == TipCard::Blame)
    );

    assert!(app.run_action(Action::GitLineCommitInLog));
    paint(&mut app);
    assert!(app.log_active());
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(commit.oid.as_str()));
    let _ = std::fs::remove_dir_all(&root);
}

/// 截图：逐行追溯（`blame-light`、`blame-dark`）。
#[test]
#[ignore]
fn shoot_blame() {
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let Some((mut app, root)) = git_app_in(&format!("git-blame-shot-{theme}"), false, dark)
        else {
            return;
        };
        blame_repo(&root);
        app.git_refresh();
        app.open_path(&root.join("src/server.rs"));
        app.run_action(Action::GitBlame);
        let at = app.editor.active().unwrap().text().line_start(1);
        app.select(at, at);
        app.run(winc_editor::Command::Insert(
            "// TODO：限制并发连接数\n".into(),
        ));
        paint(&mut app);
        // 鼠标停在第 7 行（「记录每个连接的来源」）上，提示已显示。
        let l = app.layout;
        let y = l.text.y + 6.5 * app.fonts.line_height;
        app.on_mouse_move(l.gutter.x + 40.0, y);
        app.overlays.tooltip.since = Some(
            std::time::Instant::now()
                - crate::theme::TOOLTIP_DELAY
                - crate::app::animation::TOOLTIP_FADE,
        );
        shoot(&mut app, &format!("blame-{theme}"));
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// 截图：当前行追溯（`inline-blame-light`、`inline-blame-dark`），光标在第 4 行。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_inline_blame() {
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let name = format!("git-inline-blame-shot-{theme}");
        let Some((mut app, root)) = git_app_in(&name, false, dark) else {
            return;
        };
        blame_repo(&root);
        app.git_refresh();
        app.open_path(&root.join("src/server.rs"));
        paint(&mut app);
        let at = app.editor.active().unwrap().text().line_start(3) + 8;
        app.select(at, at);
        shoot(&mut app, &format!("inline-blame-{theme}"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
