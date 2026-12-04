//! 终端里的链接：按住 ⌘ 时认鼠标所在那一行里的 OSC 8 超链接、网址和存在的文件
//! （`路径:行:列`，也认不带行号的路径），画下划线；⌘ 单击打开：网址交给系统，文件在
//! 编辑区打开到那一行那一列，⌘⇧ 单击在文件树里定位。
//!
//! 只看鼠标所在的一行（网址连同折行的相邻行），不扫整屏和回滚缓冲。相对路径按那一行所在的
//! 命令运行时的目录解析（命令块记着 OSC 7 报的目录），没有块时用 shell 最近报的目录，再没有
//! 用打开的目录。

use std::path::{Path, PathBuf};

use super::App;
use super::blocks::path_from_bytes;
use super::locate::{locations, position, url_across};
use super::tab::{TermTab, cells_text};
use crate::app::NoticeKind;
use crate::system;
use winc_editor::goto::{self, TargetPos};
use winc_pty::protocol::Line;

/// 链接指向哪里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// 网址，交给系统打开。
    Url(String),
    /// 文件或目录；行号、列号从 1 起。
    File {
        path: PathBuf,
        line: Option<usize>,
        col: Option<usize>,
    },
}

/// 按住 ⌘ 时鼠标下的链接。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TermLink {
    /// 链接所在的标签。
    pub tab: u16,
    /// 链接所在的绝对行号。
    pub line: u64,
    /// 链接在这一行里从第几格开始。
    pub start: usize,
    /// 链接的结束格（不含）。
    pub end: usize,
    /// 链接指向哪里。
    pub target: Target,
}

/// `file://主机/路径` 里的路径和行列号；先分出位置，再解码路径中的百分号编码。
fn file_url(url: &str) -> Option<(PathBuf, Option<TargetPos>)> {
    let rest = url.strip_prefix("file://")?;
    let rest = &rest[rest.find('/')?..];
    let (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (path, pos) = goto::split_position(path);
    let pos = pos
        .or_else(|| goto::parse_anchor(&fragment.replacen(':', "C", 1)))
        .or_else(|| query_position(query));
    Some((PathBuf::from(percent_decode(path)), pos))
}

/// 文件链接查询中的 `line` 和可选的 `col`；使用导航位置相同的正整数范围。
fn query_position(query: &str) -> Option<TargetPos> {
    let value = |name| {
        query
            .split('&')
            .filter_map(|field| field.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| percent_decode(value))
    };
    let line = value("line")?;
    let anchor = match value("col") {
        Some(col) => format!("L{line}C{col}"),
        None => format!("L{line}"),
    };
    goto::parse_anchor(&anchor)
}

/// `file://` 地址中的路径与位置指向的文件。
///
/// 地址中的 Windows 盘符路径写作 `/C:/…`。打开的目录在远端主机上时，这正是那台主机上路径的
/// 写法，交给 [`in_project`] 换算；否则在 Windows 上是本机路径，去掉开头的斜杠，不再当作
/// WSL 发行版中的路径。
fn file_url_target(
    root: Option<&Path>,
    (path, pos): (PathBuf, Option<TargetPos>),
) -> Option<Target> {
    let remote = root.is_some_and(|root| winc_backend::locate(root).is_some());
    let path = match path.to_str() {
        Some(text) if cfg!(windows) && !remote && drive_path(text) => PathBuf::from(&text[1..]),
        _ => in_project(root, path)?,
    };
    Some(Target::File {
        path,
        line: pos.map(|pos| pos.line as usize),
        col: pos.and_then(|pos| pos.col),
    })
}

/// `text` 是否为 `/C:/…` 形式的盘符路径。
fn drive_path(text: &str) -> bool {
    matches!(text.as_bytes(), [b'/', drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = text
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 把终端输出中的路径换成编辑器使用的路径：打开的目录位于 WSL 发行版中时，绝对路径属于同一
/// 发行版。写成虚拟路径的不作为链接，返回 `None`。
fn in_project(root: Option<&Path>, path: PathBuf) -> Option<PathBuf> {
    super::helper::reported_path(root, path)
}

/// 向前、向后各查看的折行数上限：128 行在 80 列时约 1 万个字符，超过常见网址的长度上限；
/// 限制它避免在很长的单行输出上逐行回溯。
const WRAP_ROWS: usize = 128;

/// 第 `line` 行所在的逻辑行：折行连在一起的各显示行，以及第 `line` 行在其中的下标。
///
/// 回滚缓冲中尚未取回的行截断逻辑行。
fn logical_rows(tab: &TermTab, line: u64) -> (Vec<&Line>, usize) {
    let wraps = |l: u64| tab.line(l).is_some_and(|row| row.wrapped);
    let mut first = line;
    while first > tab.history.0 && line - first < WRAP_ROWS as u64 && wraps(first - 1) {
        first -= 1;
    }
    let mut rows = Vec::new();
    let mut at = first;
    while let Some(row) = tab.line(at) {
        rows.push(row);
        if !row.wrapped || at >= line + WRAP_ROWS as u64 {
            break;
        }
        at += 1;
    }
    (rows, (line - first) as usize)
}

/// OSC 8 的命中范围按链接编号合并样式段，并止于行中实际存在的格子。
fn osc8_at(
    tab: &TermTab,
    text: &Line,
    col: usize,
    root: Option<&Path>,
) -> Option<(usize, usize, Target)> {
    let width = winc_pty::width::cells(&text.text)
        .map(|(_, width)| width)
        .sum::<usize>();
    if col >= width {
        return None;
    }
    let mut runs = text
        .runs
        .chunk_by(|a, b| a.style.link == b.style.link)
        .peekable();
    while let Some(group) = runs.next() {
        let run = group.first()?;
        let start = usize::from(run.start);
        let mut end = runs
            .peek()
            .map_or(width, |group| usize::from(group[0].start))
            .min(width);
        if run.style.link == 0 || col < start {
            continue;
        }
        let Some(uri) = tab.link(run.style.link) else {
            continue;
        };
        let target = match file_url(uri) {
            Some(file) => {
                let mut target = file_url_target(root, file)?;
                // 链接外紧接的位置只从未链接文字中读取，不跨入另一个 OSC 8 链接。
                let limit = text
                    .runs
                    .iter()
                    .find(|r| usize::from(r.start) >= end && r.style.link != 0)
                    .map_or(width, |r| usize::from(r.start));
                let suffix: Vec<char> = cells_text(text, end, limit).chars().collect();
                let trailing = position(&suffix, 0);
                if let Target::File { line, col, .. } = &mut target
                    && line.is_none()
                {
                    let label = cells_text(text, start, end);
                    let (_, pos) = goto::split_position(&label);
                    let found = pos
                        .map(|p| (p.line as usize, p.col))
                        .or_else(|| trailing.map(|(line, col, _)| (line, col)));
                    if let Some((found_line, found_col)) = found {
                        *line = Some(found_line);
                        *col = found_col;
                    }
                }
                if let Some((_, _, stop)) = trailing {
                    end += stop;
                }
                target
            }
            None if system::openable_url(uri) => Target::Url(uri.clone()),
            None => continue,
        };
        if (start..end).contains(&col) {
            return Some((start, end, target));
        }
    }
    None
}

/// 第 `line` 行第 `col` 格上的链接。
fn link_at(
    tab: &TermTab,
    line: u64,
    col: usize,
    root: Option<&Path>,
    exists: &dyn Fn(&Path, bool) -> bool,
) -> Option<(usize, usize, Target)> {
    let text = tab.line(line)?;
    if let Some(link) = osc8_at(tab, text, col, root) {
        return Some(link);
    }
    // 网址按折行连在一起的逻辑行识别：超过面板宽度的网址取完整的地址。
    let (rows, at) = logical_rows(tab, line);
    if let Some((start, end, url)) = url_across(&rows, at, col) {
        let target = match file_url(&url) {
            Some(path) => file_url_target(root, path)?,
            None => Target::Url(url),
        };
        return Some((start, end, target));
    }
    let found = locations(text, true)
        .into_iter()
        .find(|l| (l.start..l.end).contains(&col))?;
    let path = in_project(root, PathBuf::from(&found.path))?;
    let path = if path.is_absolute() {
        path
    } else {
        let block = tab.block_at(line).map(|i| &tab.blocks[i]);
        // 命令块的目录是 shell 报告的原值；标签的目录已经换算过。
        let cwd = match block.map(|b| &b.cwd).filter(|c| !c.is_empty()) {
            Some(cwd) => in_project(root, path_from_bytes(cwd)),
            None => Some(&tab.cwd).filter(|c| !c.is_empty()).map(|cwd| {
                let cwd = path_from_bytes(cwd);
                match root {
                    Some(root) => super::helper::terminal_path(root, cwd),
                    None => cwd,
                }
            }),
        }
        .or_else(|| root.map(Path::to_path_buf))?;
        cwd.join(path)
    };
    exists(&path, found.line.is_some()).then_some((
        found.start,
        found.end,
        Target::File {
            path,
            line: found.line,
            col: found.col,
        },
    ))
}

impl App {
    /// 鼠标动了或者修饰键变了：按住 ⌘（别的系统上是 Ctrl）、鼠标在网格上时认鼠标下的链接。
    pub(in crate::app) fn update_terminal_link(&mut self) {
        let held = if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        };
        let (x, y) = self.pointer.mouse;
        let view = self.terminal_view();
        let root = self.editor.root().map(Path::to_path_buf);
        // 吸顶的命令行、折起的那一行底下的字看不见，不认链接。
        let link = if held && view.contains(x, y) && self.terminal_shows_line(y) {
            self.terminal_point(x, y, false).and_then(|point| {
                let tab = self.terminal.tab()?;
                let exists = |path: &Path, numbered| self.terminal_target(path, numbered);
                let root = root.as_deref();
                let (start, end, target) = link_at(tab, point.line, point.col, root, &exists)?;
                Some(TermLink {
                    tab: tab.id,
                    line: point.line,
                    start,
                    end,
                    target,
                })
            })
        } else {
            None
        };
        if link != self.terminal.link {
            self.terminal.link = link;
            self.update_cursor_icon();
            self.request_redraw();
        }
    }

    /// ⌘ 单击：打开鼠标下的链接（`reveal` 为真时文件在文件树里定位）。
    ///
    /// 有链接时返回真。
    pub(in crate::app) fn open_terminal_link(&mut self, reveal: bool) -> bool {
        self.update_terminal_link();
        let Some(link) = self.terminal.link.take() else {
            return false;
        };
        match link.target {
            Target::Url(url) => {
                if let Err(e) = system::open_url(&url) {
                    self.notify(
                        NoticeKind::Error,
                        winc_i18n::t!("terminal-link-open-failed", error = e.to_string()),
                    );
                }
            }
            Target::File { path, .. } if reveal || self.is_folder(&path) => {
                self.reveal_path(&path);
            }
            Target::File { path, line, col } => {
                self.open_path(&path);
                if let Some(line) = line {
                    self.jump_to(line - 1, col.unwrap_or(1) - 1, 0);
                }
            }
        }
        self.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests;
