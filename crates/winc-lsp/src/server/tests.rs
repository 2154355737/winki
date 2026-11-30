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

/// 验证设置中写入的命令带有默认参数，且没有版本参数的只有两个 Pyright 系列的入口。
#[test]
fn servers_spell_their_commands_and_version_queries() {
    let find = |name| SERVERS.iter().find(|server| server.name == name).unwrap();
    assert_eq!(find("rust-analyzer").command_line(), "rust-analyzer");
    assert_eq!(
        find("pyright-langserver").command_line(),
        "pyright-langserver --stdio"
    );
    assert_eq!(find("gopls").version, Some(&["version"][..]));
    // 设置中写入的命令按内置服务器识别，参数不同即为自定义命令。
    let pyright = server_with_command("python", " pyright-langserver --stdio ");
    assert_eq!(
        pyright.map(|server| server.name),
        Some("pyright-langserver")
    );
    assert_eq!(server_with_command("python", "pyright-langserver"), None);
    assert_eq!(server_with_command("go", "rust-analyzer"), None);
    let unversioned: Vec<_> = (SERVERS.iter())
        .filter(|server| server.version.is_none())
        .map(|server| server.name)
        .collect();
    assert_eq!(
        unversioned,
        ["basedpyright-langserver", "pyright-langserver"]
    );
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
    assert_eq!(root_for(&file, None, &[]), Some(dir.clone()));
    assert_eq!(root_for(&file, Some(&opened), &[]), Some(opened.clone()));
    std::fs::write(project.join("Cargo.toml"), "").unwrap();
    assert_eq!(root_for(&file, Some(&opened), &[]), Some(project.clone()));
    std::fs::write(src.join(".git"), "").unwrap();
    assert_eq!(root_for(&file, Some(&opened), &[]), Some(src));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 主目录及其上级目录只在作为打开的文件夹时成为根，其中的项目标记不起作用。
#[test]
fn root_never_climbs_to_the_home_directory_or_above() {
    let dir = std::env::temp_dir().join(format!("winc-lsp-home-{}", std::process::id()));
    let home = dir.join("home");
    let notes = home.join("notes");
    let project = home.join("project");
    let outside = dir.join("outside");
    for path in [&notes, &project, &outside] {
        std::fs::create_dir_all(path).unwrap();
    }
    std::fs::write(dir.join("go.mod"), "").unwrap();
    std::fs::write(home.join("package.json"), "").unwrap();
    std::fs::create_dir(home.join(".git")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "").unwrap();
    let homes = [home.clone()];
    let root = |file: &Path| root_for(file, None, &homes);
    assert_eq!(root(&notes.join("a.py")), Some(notes.clone()));
    assert_eq!(root(&home.join("a.py")), None);
    assert_eq!(root(&dir.join("a.go")), None);
    assert_eq!(root_for(&home.join("a.py"), Some(&project), &homes), None);
    assert_eq!(
        root_for(&home.join("a.py"), Some(&home), &homes),
        Some(home.clone())
    );
    assert_eq!(root(&project.join("src/a.rs")), Some(project.clone()));
    assert_eq!(root(&outside.join("a.go")), Some(outside.clone()));
    assert_eq!(root_for(&notes.join("a.py"), None, &[]), Some(home.clone()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 主目录经符号链接访问时，文档路径用链接写法或真实路径都能识别为主目录。
#[cfg(unix)]
#[test]
fn the_home_directory_is_recognised_through_a_symlink() {
    let dir = std::env::temp_dir().join(format!("winc-lsp-home-link-{}", std::process::id()));
    let real = dir.join("real-home");
    let link = dir.join("home");
    std::fs::create_dir_all(real.join(".git")).unwrap();
    std::fs::create_dir_all(real.join("notes")).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let homes = [link.clone(), real.clone()];
    // 只认链接写法时，真实路径下的文件仍会因 `.git` 把主目录选为根。
    assert_eq!(
        root_for(&real.join("notes/a.py"), None, &homes[..1]),
        Some(real.clone())
    );
    assert_eq!(
        root_for(&real.join("notes/a.py"), None, &homes),
        Some(real.join("notes"))
    );
    assert_eq!(root_for(&real.join("a.py"), None, &homes), None);
    assert_eq!(root_for(&link.join("a.py"), None, &homes), None);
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

/// Windows 路径的 `\\?\` 与 `\\?\UNC\` 前缀不进入 URI，与不带前缀的路径得到相同的地址。
#[test]
fn windows_verbatim_prefixes_are_removed_from_uris() {
    for (path, expected) in [
        (r"C:\x\a.rs", "/C:/x/a.rs"),
        (r"\\?\C:\x\a.rs", "/C:/x/a.rs"),
        (r"\\server\share\a.rs", "server/share/a.rs"),
        (r"\\?\UNC\server\share\a.rs", "server/share/a.rs"),
    ] {
        assert_eq!(windows_uri_path(path), expected, "{path:?}");
    }
}
