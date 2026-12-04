//! 终端链接的测试：`file://` 地址换成路径，Windows 盘符路径按打开的目录所在的主机解析。

use super::*;

#[test]
fn file_urls_become_paths() {
    assert_eq!(
        file_url("file://host/Users/a%20b/x.rs"),
        Some((PathBuf::from("/Users/a b/x.rs"), None))
    );
    assert_eq!(file_url("https://x"), None);
}

#[cfg(windows)]
#[test]
fn windows_drive_uris_name_local_files() {
    let path = |root: Option<&Path>, url| match file_url_target(root, file_url(url).unwrap()) {
        Some(Target::File { path, .. }) => path,
        other => panic!("{other:?}"),
    };
    let wsl = Path::new(r"\\wsl.localhost\Ubuntu\work");
    for root in [None, Some(Path::new(r"C:\work")), Some(wsl)] {
        assert_eq!(
            path(root, "file:///C:/a%20b/x.txt"),
            PathBuf::from("C:/a b/x.txt")
        );
    }
    // 远端 Windows 主机上的路径同样写作 `/C:/…`，属于那台主机。
    let target = winc_backend::Target::new("me@windows-host").unwrap();
    let root = winc_backend::virtual_path(&target, b"/C:/work");
    assert_eq!(
        path(Some(&root), "file:///C:/x"),
        winc_backend::virtual_path(&target, b"/C:/x")
    );
}

/// 通过真实终端仿真生成格子、样式段与 OSC 8 链接事件。
fn terminal(output: &str) -> TermTab {
    let size = winc_pty::protocol::Size {
        cols: 120,
        rows: 5,
        ..Default::default()
    };
    let mut term = winc_pty::Terminal::new(120, 5, 100);
    term.feed(output.as_bytes());
    let mut tab = TermTab::new(1, size);
    tab.apply(term.take_frame().unwrap());
    for event in term.take_events() {
        if let winc_pty::protocol::Event::Link(id, uri) = event {
            tab.set_link(id, uri);
        }
    }
    tab
}

#[test]
fn terminal_file_uris_keep_their_line_and_column() {
    for (suffix, line, col) in [
        (":42", Some(42), None),
        (":42:5", Some(42), Some(5)),
        ("#L42", Some(42), None),
        ("#L42C5", Some(42), Some(5)),
        ("#42:5", Some(42), Some(5)),
        ("?line=42", Some(42), None),
        ("?line=42&col=5", Some(42), Some(5)),
        ("?col=5&line=42", Some(42), Some(5)),
        ("?unused=true#L42C5", Some(42), Some(5)),
        ("?line=0&col=5", None, None),
        ("?line=9999999999999999999999999999", None, None),
        ("#section", None, None),
    ] {
        let uri = format!("file:///work/a%20b.rs{suffix}");
        for output in [uri.clone(), format!("\x1b]8;;{uri}\x07label\x1b]8;;\x07")] {
            let tab = terminal(&output);
            let target = link_at(&tab, 0, 0, None, &|_, _| true).map(|(_, _, t)| t);
            assert_eq!(
                target,
                Some(Target::File {
                    path: PathBuf::from("/work/a b.rs"),
                    line,
                    col,
                }),
                "{output:?}"
            );
        }
    }
}

#[test]
fn osc8_file_locations_follow_the_label_or_its_suffix() {
    for (label, suffix) in [
        ("foo.rs:42:5", ""),
        ("foo.rs(42,5)", ""),
        ("foo.rs", ":42:5"),
        ("foo.rs", "(42,5)"),
        ("foo\x1b[31m.rs", ":42:5"),
        ("文e\u{301}.rs", ":42:5"),
    ] {
        let output = format!("\x1b]8;;file:///work/foo.rs\x07{label}\x1b]8;;\x07{suffix}");
        let tab = terminal(&output);
        let cells = winc_pty::width::cells(&tab.line(0).unwrap().text)
            .map(|(_, n)| n)
            .sum();
        for at in 0..cells {
            assert_eq!(
                link_at(&tab, 0, at, None, &|_, _| true),
                Some((
                    0,
                    cells,
                    Target::File {
                        path: PathBuf::from("/work/foo.rs"),
                        line: Some(42),
                        col: Some(5),
                    }
                )),
                "{output:?}, cell {at}"
            );
        }
        assert_eq!(
            link_at(&tab, 0, cells, None, &|_, _| true),
            None,
            "past {output:?}"
        );
    }
}

#[test]
fn osc8_links_merge_style_runs_and_stop_at_the_last_text_cell() {
    let tab = terminal("\x1b]8;;https://example.com/\x07文e\u{301}\x1b[31m-link\x1b]8;;\x07");
    for col in 0..8 {
        assert_eq!(
            link_at(&tab, 0, col, None, &|_, _| true),
            Some((0, 8, Target::Url("https://example.com/".into())))
        );
    }
    assert_eq!(link_at(&tab, 0, 8, None, &|_, _| true), None);
}

#[test]
fn file_uri_locations_preserve_encoded_names_and_project_hosts() {
    assert_eq!(
        file_url("file:///work/a%23L42%3A5.rs#L7C2"),
        Some((
            PathBuf::from("/work/a#L42:5.rs"),
            Some(TargetPos::point(7, Some(2)))
        ))
    );
    assert_eq!(
        file_url("file:///work/a%3A42"),
        Some((PathBuf::from("/work/a:42"), None))
    );
    let host = winc_backend::Target::new("me@remote-host").unwrap();
    let root = winc_backend::virtual_path(&host, b"/work");
    assert_eq!(
        file_url_target(
            Some(&root),
            file_url("file://remote-host/work/a.rs#L42C5").unwrap()
        ),
        Some(Target::File {
            path: winc_backend::virtual_path(&host, b"/work/a.rs"),
            line: Some(42),
            col: Some(5)
        })
    );
    #[cfg(windows)]
    {
        let wsl = Path::new(r"\\wsl.localhost\Ubuntu\work");
        let file = file_url("file:///work/a.rs?line=42&col=5").unwrap();
        assert_eq!(
            file_url_target(Some(wsl), file),
            Some(Target::File {
                path: wsl.join("a.rs"),
                line: Some(42),
                col: Some(5),
            })
        );
        let tab = terminal(r"D:\work\main.rs:42:5");
        assert_eq!(
            link_at(&tab, 0, 0, Some(Path::new(r"C:\other")), &|_, _| true),
            Some((
                0,
                20,
                Target::File {
                    path: PathBuf::from(r"D:\work\main.rs"),
                    line: Some(42),
                    col: Some(5)
                }
            ))
        );
    }
}

#[test]
fn osc8_uri_positions_take_precedence_and_adjacent_links_stay_separate() {
    let tab = terminal("\x1b]8;;file:///work/first.rs#L7C2\x07first.rs:42:5\x1b]8;;\x07:99:3");
    assert_eq!(
        link_at(&tab, 0, 15, None, &|_, _| true),
        Some((
            0,
            18,
            Target::File {
                path: PathBuf::from("/work/first.rs"),
                line: Some(7),
                col: Some(2),
            }
        ))
    );
    let tab = terminal(
        "\x1b]8;;file:///work/first.rs\x07first.rs\x1b]8;;file:///work/second.rs\x07:42\x1b]8;;\x07",
    );
    assert_eq!(
        link_at(&tab, 0, 2, None, &|_, _| true),
        Some((
            0,
            8,
            Target::File {
                path: PathBuf::from("/work/first.rs"),
                line: None,
                col: None,
            }
        ))
    );
    assert_eq!(
        link_at(&tab, 0, 9, None, &|_, _| true),
        Some((
            8,
            11,
            Target::File {
                path: PathBuf::from("/work/second.rs"),
                line: None,
                col: None,
            }
        ))
    );
    let tab = terminal("\x1b]8;;https://example.com/\x07example\x1b]8;;\x07:42:5");
    assert_eq!(
        link_at(&tab, 0, 3, None, &|_, _| true),
        Some((0, 7, Target::Url("https://example.com/".into())))
    );
    assert_eq!(link_at(&tab, 0, 8, None, &|_, _| true), None);
}
