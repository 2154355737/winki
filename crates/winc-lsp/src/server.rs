//! 内置命令、项目根目录与本地文件 URI。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// 一种内置语言服务器及其默认参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Server {
    /// 可执行文件名，同时用作默认的服务器名称。
    pub name: &'static str,
    /// 传给可执行文件的参数。
    pub args: &'static [&'static str],
    /// 使用此服务器的语言标识。
    pub languages: &'static [&'static str],
    /// 查询版本的参数，用于确认程序能够运行；没有可靠的版本参数时为 `None`。
    ///
    /// 参数须只打印信息后退出，不读取标准输入、不访问项目文件。
    pub version: Option<&'static [&'static str]>,
}

impl Server {
    /// 返回在设置中选用此服务器时写入配置的命令：程序名与默认参数，以空格分隔。
    pub fn command_line(&self) -> String {
        std::iter::once(self.name)
            .chain(self.args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// 内置服务器（项，9）。同一语言按表中顺序选取第一个已安装的命令。
///
/// 共用服务器的语言列在同一项中。为 Python 保留多个候选，可使用已安装的实现。
/// basedpyright 与 pyright 的服务器入口没有版本参数，未指定通信方式时报错并以非零状态退出，
/// 因此不查询版本，只检查程序是否存在。
pub const SERVERS: &[Server] = &[
    Server {
        name: "rust-analyzer",
        args: &[],
        languages: &["rust"],
        version: Some(&["--version"]),
    },
    Server {
        name: "basedpyright-langserver",
        args: &["--stdio"],
        languages: &["python"],
        version: None,
    },
    Server {
        name: "pyright-langserver",
        args: &["--stdio"],
        languages: &["python"],
        version: None,
    },
    Server {
        name: "pylsp",
        args: &[],
        languages: &["python"],
        version: Some(&["--version"]),
    },
    Server {
        name: "clangd",
        args: &[],
        languages: &["c", "cpp"],
        version: Some(&["--version"]),
    },
    Server {
        name: "gopls",
        args: &[],
        languages: &["go"],
        version: Some(&["version"]),
    },
    Server {
        name: "typescript-language-server",
        args: &["--stdio"],
        languages: &["typescript", "tsx", "javascript"],
        version: Some(&["--version"]),
    },
    Server {
        name: "texlab",
        args: &[],
        languages: &["latex"],
        version: Some(&["--version"]),
    },
    Server {
        name: "lua-language-server",
        args: &[],
        languages: &["lua"],
        version: Some(&["--version"]),
    },
];

/// 按优先顺序返回支持该语言的内置服务器。
pub fn servers_for(language: &str) -> impl Iterator<Item = &'static Server> {
    SERVERS
        .iter()
        .filter(move |server| server.languages.contains(&language))
}

/// 返回 `language` 的内置服务器中 [`Server::command_line`] 与配置的命令 `configured` 相同的一个；
/// 没有时返回 `None`，即自定义命令。
pub fn server_with_command(language: &str, configured: &str) -> Option<&'static Server> {
    servers_for(language).find(|server| server.command_line() == configured.trim())
}

/// 返回打开文档时发送的协议语言标识。
pub fn language_id<'a>(language: &'a str, file: &Path) -> &'a str {
    match language {
        "tsx" => "typescriptreact",
        "javascript"
            if file
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jsx")) =>
        {
            "javascriptreact"
        }
        _ => language,
    }
}

/// 返回有项目标记的最近目录。打开的文件夹包含该文件时，查找止于该文件夹。
///
/// 没有标记时使用打开的文件夹或文件的目录。用户主目录及其上级目录只在作为打开的文件夹时
/// 成为根，否则返回 `None`，以免服务器索引整个主目录。`homes` 是主目录的各种写法（原样的和
/// 解析符号链接后的），为空时不限制。调用方应在后台传入本机的绝对路径。
pub fn root_for(file: &Path, folder: Option<&Path>, homes: &[PathBuf]) -> Option<PathBuf> {
    /// 向上查找工作区时识别的项目文件和目录（项，8）。
    ///
    /// 覆盖内置服务器常用的项目入口与版本库边界。任一标记存在即可选定该目录。
    const MARKERS: &[&str] = &[
        "Cargo.toml",
        "pyproject.toml",
        "setup.py",
        "compile_commands.json",
        "go.mod",
        "package.json",
        "tsconfig.json",
        ".git",
    ];
    let dir = file.parent().filter(|dir| dir.is_absolute())?;
    let folder = folder.filter(|folder| dir.starts_with(folder));
    let in_home = |dir: &Path| homes.iter().any(|home| home.starts_with(dir));
    let mut root = dir;
    loop {
        // 主目录中常有版本库或项目文件，但其中的内容不属于同一个项目。
        if in_home(root) {
            break;
        }
        if MARKERS.iter().any(|marker| root.join(marker).exists()) {
            return Some(root.to_owned());
        }
        if Some(root) == folder {
            break;
        }
        let Some(parent) = root.parent() else { break };
        root = parent;
    }
    match folder {
        Some(folder) => Some(folder.to_owned()),
        None if in_home(dir) => None,
        None => Some(dir.to_owned()),
    }
}

/// 将本机的绝对路径转为文件 URI，保留 Unix 路径中的原始字节。
pub fn file_uri(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let mut uri = String::from("file://");
    #[cfg(unix)]
    let bytes = {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes()
    };
    #[cfg(windows)]
    let windows_path = windows_uri_path(path.to_str()?);
    #[cfg(windows)]
    let bytes = windows_path.as_bytes();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~' | b':') {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    Some(uri)
}

/// 将 Windows 绝对路径改写为文件 URI 中 `file://` 之后、编码之前的部分。
///
/// 盘符路径以 `/` 开头，UNC 路径以主机名开头。`\\?\` 与 `\\?\UNC\` 前缀只关闭 Windows 的
/// 路径规范化，不属于路径本身，因此先去掉。
#[cfg(any(windows, test))]
fn windows_uri_path(path: &str) -> String {
    let path = match path.strip_prefix(r"\\?\UNC\") {
        Some(unc) => format!("//{unc}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    };
    let path = path.replace('\\', "/");
    match path.strip_prefix("//") {
        Some(unc) => unc.to_owned(),
        None => format!("/{path}"),
    }
}

/// 将文件 URI 还原为本机路径。Unix 上不接受非本机的主机名。
pub fn file_path(uri: &str) -> Option<PathBuf> {
    let uri = uri.strip_prefix("file://")?;
    let slash = uri.find('/')?;
    let (host, path) = uri.split_at(slash);
    if path.contains(['#', '?']) {
        return None;
    }
    let local = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    let mut bytes = Vec::with_capacity(path.len());
    if !local {
        if !cfg!(windows)
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        {
            return None;
        }
        bytes.extend_from_slice(b"//");
        bytes.extend_from_slice(host.as_bytes());
    }
    let mut rest = path.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte == b'%' {
            let hex = std::str::from_utf8(rest.get(..2)?).ok()?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &rest[2..];
        } else {
            bytes.push(byte);
        }
    }
    if bytes.contains(&0) {
        return None;
    }
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(bytes))
    };
    #[cfg(windows)]
    let path = {
        let decoded = String::from_utf8(bytes).ok()?;
        let decoded = if local {
            decoded.strip_prefix('/')?
        } else {
            &decoded
        };
        PathBuf::from(decoded.replace('/', "\\"))
    };
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests;
