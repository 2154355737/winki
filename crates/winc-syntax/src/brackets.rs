//! 括号对：找出不在注释和字符串中的括号，给出配对关系、嵌套层级，以及括号对引导线的位置。
//!
//! 解析结果按行缓存。一行只在文本、行首词法状态、语言或 Tab 宽度变化时重新分析；配对关系每次
//! 按括号序列整体重建，代价与括号数成正比。文档中的一处连续改动只需重新分析改动所在的行到
//! 未改动的后缀之间的各行，其余行沿用缓存。
//!
//! 参与配对的括号来自 [`BracketPairs`]。位于注释、字符串和转义序列中的括号由逐行词法分析的
//! token 判断，与语法着色使用同一套规则。

use std::ops::Range;

use winc_core::text::{self, Lines, MAX_LINE_BYTES};

use crate::{Language, LineState, MAX_LINE_CHARS, Token, TokenKind};

/// `brackets`、`stack` 等表中表示「没有」的下标。
const NONE: u32 = u32::MAX;

/// 括号类型最多能有多少种：类型序号用一个字节保存。
const MAX_TYPES: usize = u8::MAX as usize;

/// 一对参与配对的括号字符。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BracketPair {
    /// 开括号字符。
    pub open: char,
    /// 闭括号字符。
    pub close: char,
}

/// 参与配对和引导线的括号集合。
///
/// 按给定顺序排列，配对类型用在该顺序中的下标表示。一个字符只能属于一项：与前面某项的开括号
/// 或闭括号重复的项被忽略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketPairs {
    pairs: Vec<BracketPair>,
}

impl Default for BracketPairs {
    fn default() -> Self {
        Self::new([('(', ')'), ('[', ']'), ('{', '}')])
    }
}

impl BracketPairs {
    /// 用括号对 `pairs` 创建集合，忽略与前面某项重复的项。
    pub fn new(pairs: impl IntoIterator<Item = (char, char)>) -> Self {
        let mut out: Vec<BracketPair> = Vec::new();
        for (open, close) in pairs {
            if out.len() == MAX_TYPES {
                break;
            }
            let duplicate = out.iter().any(|pair| {
                pair.open == open || pair.close == close || pair.open == close || pair.close == open
            });
            if !duplicate {
                out.push(BracketPair { open, close });
            }
        }
        Self { pairs: out }
    }

    /// 返回集合中的括号对。
    pub fn pairs(&self) -> &[BracketPair] {
        &self.pairs
    }

    /// 是否没有任何括号对。
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// 返回字符 `c` 的括号类型：类型序号和是否为开括号。
    fn kind(&self, c: char) -> Option<BracketKind> {
        for (ty, pair) in self.pairs.iter().enumerate() {
            if pair.open == c {
                return Some(BracketKind {
                    ty: ty as u8,
                    open: true,
                });
            }
            if pair.close == c {
                return Some(BracketKind {
                    ty: ty as u8,
                    open: false,
                });
            }
        }
        None
    }
}

/// 一个字符的括号类型。
#[derive(Debug, Clone, Copy)]
struct BracketKind {
    /// 在 [`BracketPairs::pairs`] 中的下标。
    ty: u8,
    /// 是否开括号。
    open: bool,
}

/// 文档中的一个位置：行号（从 0 起）和行内字符序号（从 0 起）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BracketPosition {
    /// 行号（从 0 起）。
    pub line: usize,
    /// 行内字符序号（从 0 起）。
    pub col: usize,
}

/// 文档中一个括号的解析结果。
///
/// 层级是括号所在的嵌套深度：最外层的开括号为 0，闭括号与其配对的开括号同级。没有配对的
/// 开括号是「未闭合」，没有配对的闭括号是「未开启」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedBracket {
    /// 括号的位置。
    pub position: BracketPosition,
    /// 括号字符。
    pub ch: char,
    /// 是否开括号。
    pub open: bool,
    /// 嵌套深度（从 0 起）。
    pub level: u32,
    /// 配对括号的位置；未闭合或未开启时为 `None`。
    pub pair: Option<BracketPosition>,
}

/// 一对括号及其引导线的位置。
///
/// 开、闭括号不在同一行时提供竖线所在的列；在同一行内闭合时也提供，但只画横线（见
/// [`Guide::single_line`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guide {
    /// 括号对的嵌套深度（从 0 起）。
    pub level: u32,
    /// 开括号的位置。
    pub open: BracketPosition,
    /// 闭括号的位置。
    pub close: BracketPosition,
    /// 开括号所在的显示列（从 0 起）。
    pub open_cells: u32,
    /// 闭括号所在的显示列（从 0 起）。
    pub close_cells: u32,
    /// 竖线所在的显示列：开括号、闭括号和括号内各行缩进的最小值。
    pub cells: u32,
    /// 是否在同一行内闭合：这样的括号对只画一条横线，不画竖线。
    pub single_line: bool,
}

impl Guide {
    /// 竖线是否与开括号对齐，即开括号所在行不需要横向引导线。
    pub fn open_aligned(&self) -> bool {
        self.cells >= self.open_cells
    }

    /// 竖线是否与闭括号对齐，即闭括号所在行不需要横向引导线。
    pub fn close_aligned(&self) -> bool {
        self.cells >= self.close_cells
    }
}

/// 一个括号在文档中的位置、配对关系和引导线列。
#[derive(Debug)]
struct Bracket {
    line: u32,
    col: u32,
    /// 字符所在的显示列。
    cells: u32,
    /// 括号类型序号，见 [`BracketPairs`]。
    ty: u8,
    open: bool,
    /// 所在的嵌套深度（从 0 起）。
    level: u32,
    /// 配对括号在本表中的下标；没有配对时为 [`NONE`]。
    partner: u32,
    /// 所在括号对的开括号（本表中的下标）；最外层时为 [`NONE`]。
    parent: u32,
    /// 引导线所在的显示列；单行括号对和未闭合的括号不使用。
    guide: u32,
}

/// 尚未配对的括号及其内容的最小缩进。
#[derive(Debug, Clone, Copy)]
struct OpenBracket {
    /// `Brackets::brackets` 中的下标。
    index: u32,
    /// 括号内各行的最小缩进；还没有内容行时为 [`NONE`]。
    min_indent: u32,
}

/// 一行中检出的括号。
#[derive(Debug, Clone, Copy)]
struct RawBracket {
    /// 行内字符序号。
    col: u32,
    /// 字符所在的显示列。
    cells: u32,
    ty: u8,
    open: bool,
}

/// 一行的词法状态和检出的括号。
#[derive(Debug)]
struct LineRecord {
    /// 行首的词法状态。
    start: LineState,
    /// 下一行行首的词法状态。
    end: LineState,
    /// 行首非空白字符所在的显示列；整行只有空白时为 `None`。
    indent: Option<u32>,
    brackets: Box<[RawBracket]>,
}

/// 更新解析结果所需的参数。
#[derive(Debug, Clone, Copy)]
pub struct ParseContext<'a> {
    /// 词法分析使用的语言。
    pub language: &'static Language,
    /// 参与配对的括号。
    pub pairs: &'a BracketPairs,
    /// Tab 的显示宽度（显示列）。
    pub tab_width: usize,
    /// 文档版本。
    pub revision: u64,
    /// 自上次更新以来第一处可能改动的行。
    pub first_changed_line: usize,
    /// 未改动内容在新文档中的起始行；旧文档中的对应行按行数差算出。
    ///
    /// 为 `None` 时重新分析整个文档。
    pub reuse: Option<usize>,
}

/// 一个文档的括号对解析结果。
#[derive(Debug)]
pub struct Brackets {
    /// 词法分析使用的语言。
    language: &'static Language,
    /// 参与配对的括号。
    pairs: BracketPairs,
    /// Tab 的显示宽度（显示列）。
    tab_width: usize,
    /// 上次更新时的文档版本。
    revision: u64,
    /// 是否已经解析过：新建的结果还没有各行记录，不能因为版本相同就跳过。
    parsed: bool,
    /// 上次更新时重新分析的行数。
    analyzed: usize,
    /// 各行的词法状态和括号。
    lines: Vec<LineRecord>,
    /// 全部括号，按位置排列。
    brackets: Vec<Bracket>,
    /// 每行行首最内层的开括号（`brackets` 中的下标）；没有时为 [`NONE`]。
    line_open: Vec<u32>,
    /// 每行第一个括号的下标；末尾多一项，为最后一行的最后一个括号之后。
    line_first: Vec<u32>,
    /// 组装配对关系时使用的开括号栈，保留容量。
    stack: Vec<OpenBracket>,
    /// 栈中每种括号类型各有几个开括号：没有时不必扫描整个栈。
    open_counts: Vec<u32>,
}

impl Brackets {
    /// 创建空的解析结果。
    pub fn new(language: &'static Language, pairs: BracketPairs, tab_width: usize) -> Self {
        let pairs_len = pairs.pairs().len();
        Self {
            language,
            pairs,
            tab_width,
            revision: 0,
            parsed: false,
            analyzed: 0,
            lines: Vec::new(),
            brackets: Vec::new(),
            line_open: Vec::new(),
            line_first: Vec::new(),
            stack: Vec::new(),
            open_counts: vec![0; pairs_len],
        }
    }

    /// 返回上次更新时的文档版本。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// 解析参数是否与给定的相同。
    fn matches(&self, language: &Language, pairs: &BracketPairs, tab_width: usize) -> bool {
        self.language.id == language.id && self.pairs == *pairs && self.tab_width == tab_width
    }

    /// 按文档当前内容更新解析结果。
    ///
    /// 语言、括号集合或 Tab 宽度变化时丢弃全部缓存。版本和参数都没变时不做任何事。
    pub fn update(&mut self, text: &impl Lines, context: &ParseContext<'_>) {
        let ParseContext {
            language,
            pairs,
            tab_width,
            revision,
            first_changed_line,
            reuse,
        } = *context;
        if self.parsed && self.revision == revision && self.matches(language, pairs, tab_width) {
            self.analyzed = 0;
            return;
        }
        let params_changed = !self.matches(language, pairs, tab_width);
        if params_changed {
            self.language = language;
            self.pairs = pairs.clone();
            self.tab_width = tab_width;
            self.lines.clear();
        }
        self.revision = revision;
        let line_count = text.line_count();
        let first = first_changed_line.min(line_count);
        // 复用的后缀必须与改动后的文档行数一致，且不能伸进改动的各行。
        let reuse = reuse.and_then(|new_line| {
            let old_line = (new_line as i64) - (line_count as i64 - self.lines.len() as i64);
            (0 <= old_line
                && !params_changed
                && new_line <= line_count
                && first <= new_line
                && first <= old_line as usize
                && line_count - new_line == self.lines.len() - old_line as usize)
                .then_some((new_line, old_line as usize))
        });
        match reuse {
            Some((new_line, old_line)) => {
                let mut old = std::mem::take(&mut self.lines);
                let suffix = old.split_off(old_line);
                old.truncate(first);
                self.lines = old;
                self.analyzed = new_line - first;
                let start = self
                    .lines
                    .last()
                    .map_or_else(|| language.start_state(), |record| record.end);
                let end = scan_lines(&mut self.lines, text, context, first..new_line, start);
                if suffix.first().is_none_or(|record| record.start == end) {
                    self.lines.extend(suffix);
                } else {
                    scan_lines(&mut self.lines, text, context, new_line..line_count, end);
                    self.analyzed = line_count - first;
                }
            }
            None => {
                self.lines.clear();
                scan_lines(
                    &mut self.lines,
                    text,
                    context,
                    0..line_count,
                    language.start_state(),
                );
                self.analyzed = line_count;
            }
        }
        self.parsed = true;
        self.assemble();
    }

    /// 返回第 `line` 行行首仍处于打开状态的括号对的开括号，从最内层到最外层。
    ///
    /// 结果可能包含未闭合的开括号：它们的引导线不绘制，但其中的括号对仍按各自的层级绘制。
    pub fn enclosing(&self, line: usize) -> Enclosing<'_> {
        Enclosing {
            brackets: &self.brackets,
            next: self.line_open.get(line).copied().unwrap_or(NONE),
        }
    }

    /// 返回第 `line` 行上开始的括号的开括号下标，按出现顺序；包括同一行内闭合的括号对。
    ///
    /// 调用方用 [`Brackets::guide`] 过滤掉没有引导线的括号对。
    pub fn opening_on(&self, line: usize) -> OpeningOn<'_> {
        let start = self.line_first.get(line).copied().unwrap_or(NONE);
        let end = self.line_first.get(line + 1).copied().unwrap_or(NONE);
        let (start, end) = if start == NONE || end == NONE {
            (0, 0)
        } else {
            (start as usize, end as usize)
        };
        OpeningOn {
            brackets: &self.brackets,
            next: start,
            end,
            line,
        }
    }

    /// 返回开括号 `open` 所属括号对的引导线；没有配对时为 `None`。
    pub fn guide(&self, open: u32) -> Option<Guide> {
        let bracket = self.brackets.get(open as usize)?;
        if !bracket.open || bracket.partner == NONE {
            return None;
        }
        let close = &self.brackets[bracket.partner as usize];
        Some(Guide {
            level: bracket.level,
            open: BracketPosition {
                line: bracket.line as usize,
                col: bracket.col as usize,
            },
            close: BracketPosition {
                line: close.line as usize,
                col: close.col as usize,
            },
            open_cells: bracket.cells,
            close_cells: close.cells,
            cells: bracket.guide,
            single_line: bracket.line == close.line,
        })
    }

    /// 返回包含位置 `line` 行 `col` 列（光标位于该字符之前）的最内层括号对的开括号。
    ///
    /// 同一行内闭合的括号对也算：光标在 `foo(a|)` 中时取圆括号，而不是外层跨行的括号对
    /// （与 VS Code 1.63 起的行为一致）。
    pub fn innermost_pair_at(&self, line: usize, col: usize) -> Option<u32> {
        let mut best: Option<u32> = None;
        for open in self.opening_on(line) {
            let bracket = &self.brackets[open as usize];
            if bracket.partner == NONE {
                continue;
            }
            if self.contains(open, line, col) {
                let deeper = best.is_none_or(|id| self.brackets[id as usize].level < bracket.level);
                if deeper {
                    best = Some(open);
                }
            }
        }
        if best.is_some() {
            return best;
        }
        self.enclosing(line).find(|&open| {
            self.brackets[open as usize].partner != NONE && self.contains(open, line, col)
        })
    }

    /// 返回与行范围 `lines` 相交的全部多行括号对，按开括号位置排列。
    pub fn pairs_in(&self, lines: Range<usize>) -> Vec<Guide> {
        let mut out = Vec::new();
        if lines.is_empty() {
            return out;
        }
        for line in lines.clone() {
            for open in self.opening_on(line) {
                if let Some(guide) = self.guide(open)
                    && !guide.single_line
                {
                    out.push(guide);
                }
            }
        }
        // 范围以前打开、仍在范围以内的括号对。
        for open in self.enclosing(lines.start) {
            if let Some(guide) = self.guide(open)
                && !guide.single_line
                && guide.open.line < lines.start
                && lines.start <= guide.close.line
            {
                out.push(guide);
            }
        }
        out.sort_by_key(|guide| (guide.open.line, guide.open.col));
        out.dedup_by_key(|guide| (guide.open.line, guide.open.col));
        out
    }

    /// 返回文档中全部括号的解析结果，按位置排列。
    pub fn parsed(&self) -> Vec<ParsedBracket> {
        (0..self.brackets.len() as u32)
            .map(|index| self.parsed_at(index))
            .collect()
    }

    /// 返回第 `line` 行的第一个非空白字符所在的显示列；整行只有空白时为 `None`。
    pub fn indent(&self, line: usize) -> Option<u32> {
        self.lines.get(line).and_then(|record| record.indent)
    }

    /// 返回下标为 `index` 的括号的解析结果。
    fn parsed_at(&self, index: u32) -> ParsedBracket {
        let bracket = &self.brackets[index as usize];
        let pair = (bracket.partner != NONE).then(|| {
            let partner = &self.brackets[bracket.partner as usize];
            BracketPosition {
                line: partner.line as usize,
                col: partner.col as usize,
            }
        });
        let ch = self
            .pairs
            .pairs()
            .get(bracket.ty as usize)
            .map(|pair| if bracket.open { pair.open } else { pair.close })
            .unwrap_or(' ');
        ParsedBracket {
            position: BracketPosition {
                line: bracket.line as usize,
                col: bracket.col as usize,
            },
            ch,
            open: bracket.open,
            level: bracket.level,
            pair,
        }
    }

    /// 位置 (`line`, `col`) 是否在开括号 `open` 所属的括号对内。
    fn contains(&self, open: u32, line: usize, col: usize) -> bool {
        let bracket = &self.brackets[open as usize];
        if bracket.partner == NONE {
            return false;
        }
        let close = &self.brackets[bracket.partner as usize];
        let at = (line, col);
        (bracket.line as usize, bracket.col as usize) <= at
            && at <= (close.line as usize, close.col as usize)
    }

    /// 按行记录重建全部括号的配对关系、层级、引导线列和每行行首的栈顶。
    ///
    /// 组装时顺带维护每个开括号内各行的最小缩进：每行行首的缩进计入所有跨过该行的开括号。
    /// 配对时用它的最小缩进、开括号列和闭括号列取最小值，就是竖线所在的列。
    fn assemble(&mut self) {
        let lines = self.lines.len();
        self.brackets.clear();
        self.stack.clear();
        self.open_counts.clear();
        self.open_counts.resize(self.pairs.pairs().len(), 0);
        self.line_open.clear();
        self.line_open.resize(lines, NONE);
        self.line_first.clear();
        self.line_first.reserve(lines + 1);
        for line in 0..lines {
            if let Some(indent) = self.lines[line].indent {
                for open in &mut self.stack {
                    open.min_indent = open.min_indent.min(indent);
                }
            }
            self.line_open[line] = self.stack.last().map_or(NONE, |open| open.index);
            self.line_first.push(self.brackets.len() as u32);
            for index in 0..self.lines[line].brackets.len() {
                let raw = self.lines[line].brackets[index];
                if raw.open {
                    let parent = self.stack.last().map_or(NONE, |open| open.index);
                    let level = self.stack.len() as u32;
                    let index = self.brackets.len() as u32;
                    self.brackets.push(Bracket {
                        line: line as u32,
                        col: raw.col,
                        cells: raw.cells,
                        ty: raw.ty,
                        open: true,
                        level,
                        partner: NONE,
                        parent,
                        guide: NONE,
                    });
                    self.stack.push(OpenBracket {
                        index,
                        min_indent: NONE,
                    });
                    self.open_counts[raw.ty as usize] += 1;
                    continue;
                }
                // 栈中没有这种开括号时不可能配上，不必扫描整个栈。
                let matched = if self.open_counts[raw.ty as usize] == 0 {
                    None
                } else {
                    self.stack
                        .iter()
                        .rposition(|open| self.brackets[open.index as usize].ty == raw.ty)
                };
                let index = self.brackets.len() as u32;
                match matched {
                    Some(position) => {
                        let open = self.stack[position].index;
                        let indent = self.stack[position].min_indent;
                        for popped in &self.stack[position..] {
                            let ty = self.brackets[popped.index as usize].ty as usize;
                            self.open_counts[ty] -= 1;
                        }
                        self.stack.truncate(position);
                        self.brackets[open as usize].partner = index;
                        self.brackets[open as usize].guide = self.brackets[open as usize]
                            .cells
                            .min(raw.cells)
                            .min(indent);
                        let level = self.brackets[open as usize].level;
                        let parent = self.brackets[open as usize].parent;
                        self.brackets.push(Bracket {
                            line: line as u32,
                            col: raw.col,
                            cells: raw.cells,
                            ty: raw.ty,
                            open: false,
                            level,
                            partner: open,
                            parent,
                            guide: NONE,
                        });
                    }
                    None => {
                        let level = self.stack.len() as u32;
                        let parent = self.stack.last().map_or(NONE, |open| open.index);
                        self.brackets.push(Bracket {
                            line: line as u32,
                            col: raw.col,
                            cells: raw.cells,
                            ty: raw.ty,
                            open: false,
                            level,
                            partner: NONE,
                            parent,
                            guide: NONE,
                        });
                    }
                }
            }
        }
        self.line_first.push(self.brackets.len() as u32);
    }
}

/// [`Brackets::enclosing`] 的迭代器：从最内层到最外层。
pub struct Enclosing<'a> {
    brackets: &'a [Bracket],
    next: u32,
}

impl Iterator for Enclosing<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next == NONE {
            return None;
        }
        let bracket = self.brackets.get(self.next as usize)?;
        let index = self.next;
        self.next = bracket.parent;
        Some(index)
    }
}

/// [`Brackets::opening_on`] 的迭代器：只交出这一行上开始的开括号。
pub struct OpeningOn<'a> {
    brackets: &'a [Bracket],
    next: usize,
    end: usize,
    line: usize,
}

impl Iterator for OpeningOn<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<Self::Item> {
        while self.next < self.end {
            let index = self.next as u32;
            self.next += 1;
            let bracket = &self.brackets[index as usize];
            if bracket.open && bracket.line as usize == self.line {
                return Some(index);
            }
        }
        None
    }
}

/// 从第 `range.start` 行起逐行分析到 `range.end`，结果追加到 `lines`；返回下一行行首的词法状态。
fn scan_lines(
    lines: &mut Vec<LineRecord>,
    text: &impl Lines,
    context: &ParseContext<'_>,
    range: Range<usize>,
    start: LineState,
) -> LineState {
    let mut scanner = Scanner::new(context.language, context.pairs, context.tab_width);
    let mut state = start;
    for line in range {
        let record = scanner.analyze(text, line, state);
        state = record.end;
        lines.push(record);
    }
    state
}

/// 逐行分析的缓冲区，跨行复用。
struct Scanner<'a> {
    language: &'static Language,
    pairs: &'a BracketPairs,
    tab_width: usize,
    /// 当前行的文字。
    buffer: String,
    /// 当前行的 token。
    tokens: Vec<Token>,
}

impl<'a> Scanner<'a> {
    fn new(language: &'static Language, pairs: &'a BracketPairs, tab_width: usize) -> Self {
        Self {
            language,
            pairs,
            tab_width,
            buffer: String::new(),
            tokens: Vec::new(),
        }
    }

    /// 分析一行：推算词法状态，检出不在注释、字符串和转义序列中的括号。
    fn analyze(&mut self, text: &impl Lines, line: usize, start: LineState) -> LineRecord {
        self.buffer.clear();
        let content = text.line_prefix(line, MAX_LINE_BYTES);
        let slice = content.slice();
        let mut long = false;
        for (index, c) in slice.chars().enumerate() {
            if index == MAX_LINE_CHARS {
                long = true;
                break;
            }
            self.buffer.push(c);
        }
        // 超长行不分析：与高亮状态的推算一致，保持行首状态，其后的行也不受这一行影响。
        if long {
            let indent = indent_of(&self.buffer, self.tab_width);
            return LineRecord {
                start,
                end: start,
                indent,
                brackets: Box::new([]),
            };
        }
        let content = self.buffer.as_str();
        // 没有括号的行只需要推算词法状态，不必生成 token。纯文本没有注释和字符串，所有括号都
        // 参与配对，同样不需要 token。
        let has_brackets =
            !self.pairs.is_empty() && content.chars().any(|c| self.pairs.kind(c).is_some());
        let end = if self.language.compiled.is_some() && !has_brackets {
            crate::lexer::scan_line(self.language, content, start)
        } else {
            crate::highlight_text(self.language, content, start, &mut self.tokens)
        };
        let brackets: Box<[RawBracket]> = if has_brackets {
            detect(content, &self.tokens, self.pairs, self.tab_width)
        } else {
            Box::new([])
        };
        LineRecord {
            start,
            end,
            indent: indent_of(content, self.tab_width),
            brackets,
        }
    }
}

/// 返回 `line` 行首非空白字符所在的显示列；整行只有空白时为 `None`。
fn indent_of(line: &str, tab_width: usize) -> Option<u32> {
    let mut cells = 0usize;
    let mut behind = text::Behind::default();
    for c in line.chars() {
        if c != ' ' && c != '\t' {
            return Some(cells as u32);
        }
        cells += behind.cells(c, cells, tab_width);
    }
    None
}

/// 检出 `line` 中不在注释、字符串和转义序列中的括号。
fn detect(
    line: &str,
    tokens: &[Token],
    pairs: &BracketPairs,
    tab_width: usize,
) -> Box<[RawBracket]> {
    let mut out = Vec::new();
    let mut token = 0;
    let mut cells = 0usize;
    let mut behind = text::Behind::default();
    for (col, c) in line.chars().enumerate() {
        while tokens.get(token).is_some_and(|token| token.end <= col) {
            token += 1;
        }
        let quoted = tokens
            .get(token)
            .is_some_and(|token| token.start <= col && is_quoted(token.kind));
        if !quoted && let Some(kind) = pairs.kind(c) {
            out.push(RawBracket {
                col: col as u32,
                cells: cells as u32,
                ty: kind.ty,
                open: kind.open,
            });
        }
        cells += behind.cells(c, cells, tab_width);
    }
    out.into_boxed_slice()
}

/// 类别为 `kind` 的 token 中的括号不参与配对。
fn is_quoted(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Comment | TokenKind::String | TokenKind::Escape
    )
}

#[cfg(test)]
mod tests;
