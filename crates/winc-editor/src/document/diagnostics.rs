//! 文档的诊断：语言服务器发布的诊断和运行命令得到的诊断分开保存、分别替换，查询时按位置合并。
//!
//! 运行命令得到的诊断不属于语言服务器的状态：没有接入服务器的文档同样保存和显示，解除或重置
//! 服务器时保留。

mod index;

use std::cell::OnceCell;
use std::ops::Range;

use ropey::Rope;
use winc_lsp::{Diagnostic, PositionEncoding, Severity};

use super::Document;
pub(crate) use index::Diagnostics;

/// 按轻重排列的级别，下标即 [`rank`] 的结果。
const SEVERITIES: [Severity; 4] = [
    Severity::Hint,
    Severity::Information,
    Severity::Warning,
    Severity::Error,
];

/// 返回诊断级别的轻重，数值越大越严重。未标明级别的诊断按警告处理。
fn rank(severity: Option<Severity>) -> usize {
    match severity {
        Some(Severity::Error) => 3,
        Some(Severity::Warning) | None => 2,
        Some(Severity::Information) => 1,
        Some(Severity::Hint) => 0,
    }
}

/// 错误和警告起点所在的行（从 0 起），每组升序且不重复。
///
/// 同一行既有错误又有警告时只计入错误。未标明级别的诊断按警告计入，信息和提示级诊断不计入。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ProblemLines {
    /// 有错误的行。
    pub errors: Vec<usize>,
    /// 有警告、没有错误的行。
    pub warnings: Vec<usize>,
}

impl ProblemLines {
    /// 由按起点排序的诊断及其字符范围统计各行最严重的级别。
    pub(super) fn collect<'a>(
        text: &Rope,
        items: impl Iterator<Item = (Range<usize>, &'a Diagnostic)>,
    ) -> Self {
        let mut lines = Self::default();
        let mut current: Option<(usize, bool)> = None;
        for (range, item) in items {
            let error = match item.severity {
                Some(Severity::Error) => true,
                Some(Severity::Warning) | None => false,
                Some(Severity::Information | Severity::Hint) => continue,
            };
            let line = text.char_to_line(range.start.min(text.len_chars()));
            current = match current {
                Some((at, worst)) if at == line => Some((at, worst || error)),
                Some(done) => {
                    lines.push(done);
                    Some((line, error))
                }
                None => Some((line, error)),
            };
        }
        if let Some(done) = current {
            lines.push(done);
        }
        lines
    }

    /// 将一行按是否有错误加入对应的分组。
    fn push(&mut self, (line, error): (usize, bool)) {
        if error {
            self.errors.push(line);
        } else {
            self.warnings.push(line);
        }
    }
}

/// 运行命令得到的诊断。文档没有这类诊断时不分配。
pub(crate) struct RunDiagnostics {
    /// 各次运行的诊断，按运行的标识整体替换。
    index: Diagnostics,
    /// 错误和警告起点所在的行，首次查询时由 `index` 计算，诊断更新或行的划分改变时清空。
    problems: OnceCell<ProblemLines>,
}

impl RunDiagnostics {
    /// 按修改前的文本移动诊断的端点。
    pub(crate) fn edit(
        &mut self,
        text: Option<&Rope>,
        start: usize,
        removed: usize,
        inserted: &str,
    ) {
        if removed == 0 && inserted.is_empty() {
            return;
        }
        let end = start + removed;
        if lines_changed(text, start, end, inserted) {
            self.problems.take();
        }
        self.index.edit(start, end, inserted);
    }
}

/// 按修改前的文本 `text` 判断把 `start..end` 替换为 `inserted` 是否可能改变诊断起点所在的行。
///
/// 诊断起点只在行内移动时，所在的行不变。CR 与 LF 相邻时合并为一个换行，因此修改紧接 CR 之后的
/// 位置同样可能改变行的划分。
pub(super) fn lines_changed(text: Option<&Rope>, start: usize, end: usize, inserted: &str) -> bool {
    inserted.contains(['\n', '\r'])
        || text.is_none_or(|text| {
            let line = |at: usize| text.char_to_line(at.min(text.len_chars()));
            line(start) != line(end)
                || start.checked_sub(1).and_then(|at| text.get_char(at)) == Some('\r')
        })
}

/// 返回行范围 `lines`（从 0 起，末端不含）的起止字符偏移，以及范围是否到达文档末尾。范围为空或
/// 起点超出文档时返回 `None`。
pub(super) fn char_span(text: &Rope, lines: &Range<usize>) -> Option<(usize, usize, bool)> {
    if lines.start >= text.len_lines() || lines.start >= lines.end {
        return None;
    }
    let start = text.line_to_char(lines.start);
    let end = text.line_to_char(lines.end.min(text.len_lines()));
    Some((start, end, lines.end >= text.len_lines()))
}

/// 按起点合并两组已按起点排序的诊断，起点相同时 `first` 中的在前。
fn merge<'a>(
    first: impl Iterator<Item = (Range<usize>, &'a Diagnostic)>,
    second: impl Iterator<Item = (Range<usize>, &'a Diagnostic)>,
) -> impl Iterator<Item = (Range<usize>, &'a Diagnostic)> {
    let (mut first, mut second) = (first.peekable(), second.peekable());
    std::iter::from_fn(move || match (first.peek(), second.peek()) {
        (Some(a), Some(b)) if b.0.start < a.0.start => second.next(),
        (Some(_), _) => first.next(),
        (None, _) => second.next(),
    })
}

impl Document {
    /// 返回与行范围 `lines`（从 0 起，末端不含）相交的全部诊断及其当前字符范围：语言服务器发布的
    /// 和运行命令得到的，按字符起点排序，起点相同时服务器的在前。
    ///
    /// 同一参数下各项的先后在两次编辑之间不变，可按序号指认其中一条。
    pub fn diagnostics(
        &self,
        lines: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, &Diagnostic)> {
        merge(
            self.lsp_diagnostics(lines.clone()),
            self.run_diagnostics(lines),
        )
    }

    /// 是否有任何诊断。为假时 [`Document::diagnostics`] 不返回任何诊断。
    pub fn has_diagnostics(&self) -> bool {
        self.run.is_some() || (self.lsp.as_ref()).is_some_and(|lsp| lsp.has_diagnostics())
    }

    /// 依次返回服务器诊断和运行命令诊断中错误和警告起点所在的行，供概览标尺绘制。两组分别统计
    /// 和缓存，同一行可同时出现在两组中。
    pub fn problem_lines(&self) -> impl Iterator<Item = &ProblemLines> {
        let run = (self.run.as_ref().zip(self.text.rope())).map(|(run, text)| {
            run.problems.get_or_init(|| {
                ProblemLines::collect(text, run.index.intersect(0, text.len_chars(), true))
            })
        });
        self.lsp_problem_lines().into_iter().chain(run)
    }

    /// 对行范围 `lines`（从 0 起，末端不含）中与诊断相交的各行，按行号升序调用
    /// `f(行号, 该行最严重的级别)`，未标明级别的诊断按警告计。
    ///
    /// 对整个范围只查询一次诊断，耗时与范围内的诊断数和行数成正比，不分配内存。
    pub fn diagnostic_lines(&self, lines: Range<usize>, mut f: impl FnMut(usize, Severity)) {
        let Some(text) = self.text.rope().filter(|_| self.has_diagnostics()) else {
            return;
        };
        let len = text.len_chars();
        let line_of = |at: usize| text.char_to_line(at.min(len));
        // 已经过的诊断中，各级别覆盖到的最后一行，下标为级别的轻重。
        let mut reach = [None::<usize>; 4];
        let mut next = lines.start;
        let mut emit = |until: usize, reach: &[Option<usize>; 4], next: &mut usize| {
            while *next < until {
                let line = *next;
                let covered = |rank: &usize| reach[*rank].is_some_and(|last| last >= line);
                let Some(worst) = (0..4).rev().find(covered) else {
                    // 覆盖不到这一行的诊断同样覆盖不到其后各行。
                    *next = until;
                    break;
                };
                f(line, SEVERITIES[worst]);
                *next += 1;
            }
        };
        for (range, item) in self.diagnostics(lines.clone()) {
            let first = line_of(range.start).max(lines.start);
            emit(first.min(lines.end), &reach, &mut next);
            let last = match range.end > range.start {
                true => line_of(range.end - 1).max(first),
                false => first,
            };
            let slot = &mut reach[rank(item.severity)];
            *slot = Some(slot.map_or(last, |old| old.max(last)));
        }
        emit(lines.end, &reach, &mut next);
    }

    /// 返回与行范围相交的运行命令诊断，按字符起点排序。行范围从 0 起，末端不含。
    fn run_diagnostics(
        &self,
        lines: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, &Diagnostic)> {
        let visible =
            (self.run.as_ref().and(self.text.rope())).and_then(|text| char_span(text, &lines));
        self.run.iter().flat_map(move |run| {
            (visible.into_iter())
                .flat_map(move |(start, end, eof)| run.index.intersect(start, end, eof))
        })
    }

    /// 以 `items` 替换运行 `key` 得到的诊断，其他运行的诊断保留。文档没有文本时返回 `false`。
    ///
    /// `items` 的范围按行和列给出（从 0 起，列按 Unicode 标量计），列超出行尾时取行尾，行超出
    /// 文本时取文末。此后诊断随编辑移动，与服务器的诊断相同。`items` 为空且没有其他运行的诊断时
    /// 释放存储。
    pub fn set_run_diagnostics(&mut self, key: u64, items: Vec<Diagnostic>) -> bool {
        let Some(text) = self.text.rope() else {
            return false;
        };
        let items: Vec<_> = (items.into_iter())
            .filter_map(|item| Some((PositionEncoding::Utf32.char_range(text, item.range)?, item)))
            .collect();
        if items.is_empty() {
            self.clear_run_diagnostics(key);
            return true;
        }
        let run = self.run.get_or_insert_with(|| {
            Box::new(RunDiagnostics {
                index: Diagnostics::default(),
                problems: OnceCell::new(),
            })
        });
        run.index.replace(key, items);
        run.problems.take();
        true
    }

    /// 清除运行 `key` 得到的诊断。没有其他运行的诊断时释放存储。
    pub fn clear_run_diagnostics(&mut self, key: u64) {
        let Some(run) = &mut self.run else { return };
        if run.index.replace(key, Vec::new()) {
            run.problems.take();
        }
        if run.index.is_empty() {
            self.run = None;
        }
    }
}
