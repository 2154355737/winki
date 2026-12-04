//! 终端链接的测试：`file://` 地址换成路径。

use super::*;

#[test]
fn file_urls_become_paths() {
    assert_eq!(
        file_url("file://host/Users/a%20b/x.rs"),
        Some(PathBuf::from("/Users/a b/x.rs"))
    );
    assert_eq!(file_url("https://x"), None);
}

#[cfg(windows)]
#[test]
fn terminal_links_open_a_windows_file_uri() {
    use winc_pty::protocol::{Event, Size};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("linked file.txt");
    let contents = "linked file contents";
    std::fs::write(&path, contents).unwrap();
    let uri = winc_lsp::file_uri(&path).unwrap();
    assert!(uri.starts_with("file:///"));
    for output in [
        uri.clone(),
        format!("\x1b]8;;{uri}\x07linked file\x1b]8;;\x07"),
    ] {
        let mut term = winc_pty::Terminal::new(120, 5, 100);
        term.feed(output.as_bytes());
        let size = Size {
            cols: 120,
            rows: 5,
            width: 0,
            height: 0,
        };
        let mut tab = TermTab::new(1, size);
        tab.apply(term.take_frame().unwrap());
        for event in term.take_events() {
            if let Event::Link(id, uri) = event {
                tab.set_link(id, uri);
            }
        }
        let (_, _, target) = link_at(&tab, 0, 2, Some(dir.path()), &|_, _| false).unwrap();
        let Target::File { path, .. } = target else {
            panic!("{target:?}");
        };
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            contents,
            "{path:?}"
        );
    }
}
