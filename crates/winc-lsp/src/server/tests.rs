//! 内置服务器选择、工作区查找和本机文件 URI 的测试。

use super::*;

/// 验证 Python 的候选顺序，以及共用服务器的语言与协议标识。
#[test]
fn defaults_preserve_python_priority_and_share_language_servers() {
    let names = |language| {
        servers_for(language)
            .map(|server| server.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names("python"),
        ["basedpyright-langserver", "pyright-langserver", "pylsp"]
    );
    assert_eq!(names("c"), ["clangd"]);
    assert_eq!(names("cpp"), names("c"));
    assert_eq!(names("javascript"), ["typescript-language-server"]);
    assert_eq!(names("typescript"), names("javascript"));
    assert_eq!(names("tsx"), names("typescript"));
    assert_eq!(language_id("tsx", Path::new("a.tsx")), "typescriptreact");
    assert_eq!(
        language_id("javascript", Path::new("a.jsx")),
        "javascriptreact"
    );
    assert_eq!(language_id("python", Path::new("a.py")), "python");
    assert_eq!(names("latex"), ["texlab"]);
    assert!(names("text").is_empty());
}

/// 验证最近标记优先，查找不会越过包含该文件的已打开目录。
#[test]
fn root_is_nearest_marker_within_the_open_folder() {
    let dir = std::env::temp_dir().join(format!("winc-lsp-root-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let opened = dir.join("opened");
    let project = opened.join("project");
    let src = project.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(dir.join("go.mod"), "").unwrap();
    let file = src.join("test.rs");
    assert_eq!(root_for(&file, None), Some(dir.clone()));
    assert_eq!(root_for(&file, Some(&opened)), Some(opened.clone()));
    std::fs::write(project.join("Cargo.toml"), "").unwrap();
    assert_eq!(root_for(&file, Some(&opened)), Some(project.clone()));
    std::fs::write(src.join(".git"), "").unwrap();
    assert_eq!(root_for(&file, Some(&opened)), Some(src));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证 Unicode 文件名和 URI 分隔符可往返转换，并拒绝无效地址。
#[test]
fn file_uris_round_trip_unicode_and_uri_delimiters() {
    let path = std::env::current_dir().unwrap().join("a #%中?.rs");
    let uri = file_uri(&path).unwrap();
    assert!(uri.ends_with("/a%20%23%25%E4%B8%AD%3F.rs"));
    assert_eq!(file_path(&uri), Some(path));
    assert_eq!(file_path("https://example.com/file"), None);
    assert_eq!(file_path("file:///bad%2"), None);
    assert_eq!(file_path("file:///bad%00"), None);
    assert_eq!(file_uri(Path::new("relative.rs")), None);
}
