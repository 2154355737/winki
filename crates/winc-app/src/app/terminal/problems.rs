//! 失败命令的报错显示为诊断：命令块结束或运行配置的程序退出时，按 F8 的规则认出输出中的文件
//! 位置，变成所在文件的诊断。
//!
//! 每个标签保留最近一次结束的命令得到的诊断：失败时替换，成功时清除，关闭标签时清除。诊断装入
//! 已打开的文档，之后打开的文件读取完成时装入，存放在文档的运行诊断中，与语言服务器无关。
//!
//! 一处位置的说明依次取：位置所在行中位置之后的文字（开头的 `error:`、`warning:` 等级别词
//! 决定级别），之前最近的以级别词开头的一行（`rustc` 的 `error[E0425]: …` 之后才是 `-->`），
//! Python 调用栈中输出的最后一个异常行，命令运行失败的通用说明。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use winc_core::Lines;
use winc_i18n::t;
use winc_lsp::{Diagnostic, Position, Range, Severity};
use winc_pty::protocol::{Block, Line};
use winc_pty::width::cells as char_cells;

use super::blocks::path_from_bytes;
use super::helper::reported_path;
use super::locate::locations;
use super::{App, Request, TermTab};

/// 一条命令最多变成诊断的位置数（处）。
const SPOT_LIMIT: usize = 500;
/// 每条说明保留的字符数（字符）。
const MESSAGE_CHARS: usize = 500;
/// 最多查看的输出行数（行），同 F8。
const OUTPUT_LINES: u64 = 20_000;
/// 找行首第一个非空字符时最多读取的字节数（字节）。
const LINE_PREFIX: usize = 4_096;
/// 通用说明中命令行保留的字符数（字符）。
const COMMAND_CHARS: usize = 80;
/// 尚未按文本计算范围的位置。
const NOWHERE: Position = Position {
    line: 0,
    character: 0,
};

/// 各终端标签最近一次结束的命令得到的诊断，以及正在取回输出的命令。
#[derive(Default)]
pub(crate) struct RunProblems {
    /// 各标签的报错位置，按标签编号。没有位置的标签不在其中。
    sets: HashMap<u16, Vec<RunSpot>>,
    /// 正在取回输出的命令，按标签编号。
    loading: HashMap<u16, Pending>,
}

/// 一处报错位置及其诊断。
struct RunSpot {
    /// 文件路径，写法同文档路径。
    path: PathBuf,
    /// 行号，从 0 起。
    line: usize,
    /// 列号（Unicode 标量），从 0 起，输出中没写时为 `None`。
    col: Option<usize>,
    /// 级别、说明和来源。范围在装入文档时按文本计算。
    diagnostic: Diagnostic,
}

/// 正在取回输出的一条命令。
struct Pending {
    /// 输出的行号范围（左闭右开）。
    lines: (u64, u64),
    /// 命令运行时的目录。
    cwd: Option<PathBuf>,
    /// 命令行。
    command: String,
    /// 已经取回的回滚缓冲各段：（起始行，行）。
    got: Vec<(u64, Vec<Line>)>,
    /// 块先于含输出的一帧到达：屏幕上还没有这些行，等那一帧到了再取。
    frame: bool,
}

/// 输出中认出的一处报错，尚未确认文件存在。
struct Found {
    /// 路径，相对路径已按命令运行时的目录补全。
    path: PathBuf,
    /// 行号，从 0 起。
    line: usize,
    /// 列号，从 0 起。
    col: Option<usize>,
    /// 级别。
    severity: Severity,
    /// 说明，为 `None` 时使用命令运行失败的通用说明。
    message: Option<String>,
}

impl App {
    /// 标签 `id` 中的一条命令结束了：失败时认出输出中的报错位置，成功时清除该标签的诊断。
    ///
    /// `early` 为真时块先于含输出的一帧到达，等那一帧到了再认。没有退出码时不处理。
    pub(super) fn run_block_finished(&mut self, id: u16, block: &Block, early: bool) {
        let Some(code) = block.exit else { return };
        let (Some(output), Some(end)) = (block.output, block.end) else {
            self.set_run_problems(id, Vec::new());
            return;
        };
        if code == 0 || end <= output {
            self.set_run_problems(id, Vec::new());
            return;
        }
        let root = self.editor.root().map(PathBuf::from);
        let cwd = match block.cwd.is_empty() {
            true => root,
            false => reported_path(root.as_deref(), path_from_bytes(&block.cwd)),
        };
        let command = block.text.trim().to_owned();
        self.load_run_output(id, (output, end), cwd, command, early);
    }

    /// 运行配置的标签 `id` 中的程序以退出码 `code` 退出了：规则同 [`Self::run_block_finished`]，
    /// 输出是标签的全部内容。用户停止或重新运行而结束的程序不处理。
    pub(super) fn run_program_exited(&mut self, id: u16, code: i32) {
        let Some(tab) = self
            .terminal
            .by_id(id)
            .filter(|tab| !tab.stopped && !tab.rerun)
        else {
            return;
        };
        let Some(entry) = &tab.run else { return };
        let config = &entry.config;
        let cwd =
            (config.cwd.as_ref()).map_or_else(|| entry.folder.clone(), |c| entry.folder.join(c));
        let command = config.command.clone();
        let lines = (tab.history.0, tab.history.1 + tab.rows.len() as u64);
        if code == 0 {
            self.set_run_problems(id, Vec::new());
        } else {
            self.load_run_output(id, lines, Some(cwd), command, false);
        }
    }

    /// 取回标签 `id` 中 `lines` 范围的输出后认出报错位置，同一标签此前还没取完的不再要。
    fn load_run_output(
        &mut self,
        id: u16,
        (start, end): (u64, u64),
        cwd: Option<PathBuf>,
        command: String,
        frame: bool,
    ) {
        let t = &mut self.terminal;
        t.requests.retain(|r| (r.1, r.2) != (id, Request::Problems));
        let pending = Pending {
            lines: (start, end.min(start + OUTPUT_LINES)),
            cwd,
            command,
            got: Vec::new(),
            frame,
        };
        t.problems.loading.insert(id, pending);
        if !frame {
            self.fetch_run_output(id);
        }
    }

    /// 标签 `id` 的一帧到了：有等着这一帧的命令时开始取回它的输出。
    pub(super) fn run_output_frame(&mut self, id: u16) {
        let loading = &mut self.terminal.problems.loading;
        if let Some(pending) = loading.get_mut(&id).filter(|p| p.frame) {
            pending.frame = false;
            self.fetch_run_output(id);
        }
    }

    /// 取回标签 `id` 等着的输出：屏幕上的现成，回滚缓冲里的向辅助进程要。
    fn fetch_run_output(&mut self, id: u16) {
        let t = &mut self.terminal;
        let Some(history_end) = t.by_id(id).map(|tab| tab.history.1) else {
            t.problems.loading.remove(&id);
            return;
        };
        let Some(&Pending {
            lines: (start, end),
            ..
        }) = t.problems.loading.get(&id)
        else {
            return;
        };
        let history_end = end.min(history_end);
        if start < history_end {
            t.request(id, (start, history_end), Request::Problems);
        } else {
            self.run_output_loaded(id);
        }
    }

    /// 回滚缓冲中从 `start` 起的 `lines` 取回来了：都回来以后认出报错位置。
    pub(super) fn run_history_loaded(&mut self, id: u16, start: u64, lines: Vec<Line>) {
        let t = &mut self.terminal;
        let Some(pending) = t.problems.loading.get_mut(&id) else {
            return;
        };
        pending.got.push((start, lines));
        if !t.waiting(id, Request::Problems) {
            self.run_output_loaded(id);
        }
    }

    /// 标签 `id` 等着的输出都取回来了：认出报错位置，替换该标签的诊断。
    fn run_output_loaded(&mut self, id: u16) {
        let root = self.editor.root().map(PathBuf::from);
        let t = &mut self.terminal;
        let Some(pending) = t.problems.loading.remove(&id) else {
            return;
        };
        let Some(tab) = t
            .tabs
            .iter()
            .flat_map(TermTab::panes)
            .find(|tab| tab.id == id)
        else {
            return;
        };
        let (start, end) = pending.lines;
        let history = (pending.got.iter())
            .flat_map(|(from, lines)| (*from..).zip(lines))
            .filter(|(number, _)| *number < tab.history.1);
        let screen = (tab.history.1..).zip(&tab.rows);
        let lines: Vec<&Line> = (history.chain(screen))
            .filter(|(number, _)| (start..end).contains(number))
            .map(|(_, line)| line)
            .collect();
        let local = |path| reported_path(root.as_deref(), path);
        let found = scan(&lines, pending.cwd.as_deref(), local);

        let source = program(&pending.command);
        let short: String = pending.command.chars().take(COMMAND_CHARS).collect();
        let fallback = t!("terminal-run-failed-diagnostic", command = short);
        // 不是文件的位置不算。同一个文件通常报很多处，每个文件只查一次磁盘。
        let mut files: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
        let mut spots = Vec::new();
        for found in found {
            let path = files.entry(found.path.clone()).or_insert_with(|| {
                let path = &found.path;
                (self.terminal_target(path, true) && !self.is_folder(path))
                    .then(|| self.editor.document_path(path))
            });
            let Some(path) = path.clone() else { continue };
            let message = found.message.as_deref().unwrap_or(&fallback);
            spots.push(RunSpot {
                path,
                line: found.line,
                col: found.col,
                diagnostic: Diagnostic {
                    range: Range {
                        start: NOWHERE,
                        end: NOWHERE,
                    },
                    severity: Some(found.severity),
                    message: message.chars().take(MESSAGE_CHARS).collect(),
                    source: source.clone(),
                    code: None,
                    tags: Default::default(),
                },
            });
            if spots.len() == SPOT_LIMIT {
                break;
            }
        }
        self.set_run_problems(id, spots);
    }

    /// 以 `spots` 替换标签 `id` 的诊断，并装入已打开的文档。
    fn set_run_problems(&mut self, id: u16, spots: Vec<RunSpot>) {
        let sets = &mut self.terminal.problems.sets;
        if spots.is_empty() {
            if sets.remove(&id).is_none() {
                return;
            }
        } else {
            sets.insert(id, spots);
        }
        for index in 0..self.editor.documents.len() {
            self.apply_run_problems(index, id);
        }
        self.request_redraw();
    }

    /// 把标签 `id` 的诊断装入第 `index` 个文档，其中没有该文档的位置时清除。
    fn apply_run_problems(&mut self, index: usize, id: u16) {
        let doc = &mut self.editor.documents[index];
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let spots = self.terminal.problems.sets.get(&id).into_iter().flatten();
        let items: Vec<Diagnostic> = (spots.filter(|spot| spot.path == path))
            .map(|spot| Diagnostic {
                range: spot_range(doc.text(), spot.line, spot.col),
                ..spot.diagnostic.clone()
            })
            .collect();
        if items.is_empty() {
            doc.clear_run_diagnostics(u64::from(id));
        } else {
            doc.set_run_diagnostics(u64::from(id), items);
        }
    }

    /// 第 `index` 个文档读取完成：装入各标签中属于它的诊断。
    pub(in crate::app) fn run_problems_opened(&mut self, index: usize) {
        let ids: Vec<u16> = self.terminal.problems.sets.keys().copied().collect();
        for id in ids {
            self.apply_run_problems(index, id);
        }
    }

    /// 标签 `id` 关闭了：清除它的诊断，不再取回它的输出。
    pub(super) fn forget_run_problems(&mut self, id: u16) {
        self.terminal.problems.loading.remove(&id);
        self.set_run_problems(id, Vec::new());
    }
}

/// 认出一条命令的输出 `lines` 中的报错位置及各自的级别和说明，同一文件的同一行只取第一处。
///
/// 相对路径相对于 `cwd`，`local` 把输出中的路径换成编辑器使用的写法（见 `reported_path`）。
fn scan(
    lines: &[&Line],
    cwd: Option<&Path>,
    local: impl Fn(PathBuf) -> Option<PathBuf>,
) -> Vec<Found> {
    let exception = (lines.iter().rev()).find_map(|line| exception(&line.text));
    let mut header: Option<(Severity, &str)> = None;
    let mut seen: HashSet<(PathBuf, usize)> = HashSet::new();
    let mut out = Vec::new();
    for line in lines {
        for found in locations(line, false) {
            let Some(number) = found.line else { continue };
            let Some(path) = local(PathBuf::from(&found.path)) else {
                continue;
            };
            let path = match (cwd, path.is_absolute()) {
                (Some(cwd), false) => cwd.join(path),
                _ => path,
            };
            if !seen.insert((path.clone(), number)) {
                continue;
            }
            let text = line.text.as_str();
            let (before, after) = (
                &text[..byte_at(text, found.start)],
                &text[byte_at(text, found.end)..],
            );
            let python = before.ends_with("File \"");
            let (severity, message) = describe((before, after), python, header, exception);
            out.push(Found {
                path,
                line: number - 1,
                col: found.col.map(|col| col - 1),
                severity,
                message: message.map(str::to_owned),
            });
        }
        if let Some(found) = severity_prefix(line.text.trim_start()) {
            header = Some(found);
        }
    }
    out
}

/// 决定一处报错的级别和说明（规则见模块说明），说明为 `None` 时使用通用说明。
///
/// `before`、`after` 是所在行中位置之前和之后的文字，`python` 表示位置是 Python 调用栈的一层，
/// `header` 是之前最近的以级别词开头的一行，`exception` 是输出的最后一个异常行。
fn describe<'a>(
    (before, after): (&'a str, &'a str),
    python: bool,
    header: Option<(Severity, &'a str)>,
    exception: Option<(Severity, &'a str)>,
) -> (Severity, Option<&'a str>) {
    let rest = after.trim_start_matches([':', ' ', '\t']).trim_end();
    if !python && !rest.is_empty() {
        if let Some((severity, message)) = severity_prefix(rest) {
            let header = header.map(|(_, message)| message);
            return (severity, Some(message).filter(|m| !m.is_empty()).or(header));
        }
        let severity = severity_prefix(before.trim_start()).or(header);
        return (
            severity.map_or(Severity::Error, |(severity, _)| severity),
            Some(rest),
        );
    }
    if let Some((severity, message)) = header.filter(|(_, message)| !message.is_empty()) {
        return (severity, Some(message));
    }
    match exception.filter(|_| python) {
        Some((severity, line)) => (severity, Some(line)),
        None => (Severity::Error, None),
    }
}

/// `text` 以级别词（`error`、`fatal error`、`warning`、`note`、`help`、`info`，不分大小写）开头
/// 时返回级别和其后的说明：去掉级别词之后的 `[编号]`、` 编号` 和冒号。
fn severity_prefix(text: &str) -> Option<(Severity, &str)> {
    const WORDS: [(&str, Severity); 6] = [
        ("fatal error", Severity::Error),
        ("error", Severity::Error),
        ("warning", Severity::Warning),
        ("note", Severity::Information),
        ("help", Severity::Information),
        ("info", Severity::Information),
    ];
    let starts = |word: &str| {
        text.get(..word.len())
            .is_some_and(|h| h.eq_ignore_ascii_case(word))
    };
    let &(word, severity) = WORDS.iter().find(|(word, _)| starts(word))?;
    let mut rest = &text[word.len()..];
    if let Some(code) = rest.strip_prefix('[') {
        rest = code.split_once(']')?.1;
    }
    let message = match rest.strip_prefix(':') {
        Some(message) => message,
        None => {
            let (code, message) = rest.strip_prefix(' ')?.split_once(':')?;
            if code.is_empty() || code.contains(char::is_whitespace) {
                return None;
            }
            message
        }
    };
    Some((severity, message.trim()))
}

/// `text` 是 Python 的异常行（`ValueError: x`、`KeyboardInterrupt`）时返回级别和去掉行尾空白的
/// 整行：异常名以 `Warning` 结尾时为警告，以 `Error`、`Exception`、`Interrupt`、`Exit` 结尾时为
/// 错误。
fn exception(text: &str) -> Option<(Severity, &str)> {
    let text = text.trim_end();
    let name = text.split(':').next()?;
    let valid = !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'));
    let short = name
        .rsplit('.')
        .next()
        .filter(|short| valid && !short.is_empty())?;
    if short.ends_with("Warning") {
        Some((Severity::Warning, text))
    } else {
        let errors = ["Error", "Exception", "Interrupt", "Exit"];
        errors
            .iter()
            .any(|end| short.ends_with(end))
            .then_some((Severity::Error, text))
    }
}

/// 返回 `text` 中第一个起始格不小于 `cell` 的字符的字节偏移，没有时为文字末尾。
fn byte_at(text: &str, cell: usize) -> usize {
    let mut col = 0;
    for ((at, _), (_, width)) in text.char_indices().zip(char_cells(text)) {
        if col >= cell {
            return at;
        }
        col += width;
    }
    text.len()
}

/// 命令行中程序的名字（不含目录），用作诊断的来源，跳过开头的环境变量赋值。
fn program(command: &str) -> Option<String> {
    let word = command
        .split_whitespace()
        .find(|word| !word.contains('='))?;
    let name = word.rsplit(['/', '\\']).next()?.trim_matches(['"', '\'']);
    (!name.is_empty()).then(|| name.to_owned())
}

/// 返回第 `line` 行上报错位置的范围（列按 Unicode 标量计）：写了列时从该列到所在词的末尾（至少
/// 一个字符），没写列时从第一个非空字符到行尾。
fn spot_range(text: &impl Lines, line: usize, col: Option<usize>) -> Range {
    let at = |character| Position { line, character };
    if line >= text.line_count() {
        return Range {
            start: at(0),
            end: at(0),
        };
    }
    let len = text.line_len(line);
    let prefix = text.line_prefix(line, LINE_PREFIX);
    let chars = prefix.slice().chars();
    let (start, end) = match col {
        None => (
            chars.take_while(|c| c.is_whitespace()).count().min(len),
            len,
        ),
        Some(col) => {
            let col = col.min(len);
            let word = (chars.skip(col))
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .count();
            (col, (col + word.max(1)).min(len))
        }
    };
    Range {
        start: at(start),
        end: at(end),
    }
}
