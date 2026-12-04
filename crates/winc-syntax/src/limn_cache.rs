//! 将连续词法分析得到的字节范围转换成紧凑的行内字符范围。

use std::cell::RefCell;
use std::ops::{ControlFlow, Range};

use winc_core::text::{Lines, MAX_LINE_BYTES, MAX_LINE_CHARS};

use crate::{Language, Token, TokenKind, limn_tokens};

/// 从代码起点精确分析的字节上限，用于限制编辑后的重扫耗时。
pub(crate) const EXACT_LIMIT: usize = 512 * 1024;
/// 近似分析的行块宽度。每个行块从前一个行块开始分析。
pub(crate) const HIGHLIGHT_LOOKBACK: usize = 256;
/// 精确缓存沿滚动方向预读的行数下限。
const WINDOW_AHEAD: usize = 128;
/// 普通前视最多检查 256 字节，每字节至多跨一行。
const LOOKAHEAD: usize = 256;
/// 行起始条目中表示该行从字面量内部开始的标志。
const QUOTED: u32 = 1 << 31;
/// 保留相邻窗口以供同一帧中的编辑区和粘滞行复用。
const WINDOWS: usize = 4;

/// 一段行内着色范围，起点与终点以字符计。
#[derive(Clone, Debug)]
struct Compact {
    start: u16,
    end: u16,
    kind: TokenKind,
    /// 保存正则范围及其括号是否参与配对。
    flags: u8,
}

/// 调用方需要的范围类别。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Read {
    Color,
    Code,
    Brackets,
}

impl Read {
    pub(crate) fn keep_dfa(self, kind: TokenKind) -> bool {
        match self {
            Self::Color | Self::Code => true,
            Self::Brackets => is_literal(Some(kind)),
        }
    }
}

/// 一段连续代码的词法缓存，供文档及嵌入区域共用。
#[derive(Clone, Debug, Default)]
pub(crate) struct Cache {
    exact: Rows,
    windows: Vec<Rows>,
    /// 编辑后首次补齐时按当前请求预读，避免沿用编辑前的增长幅度。
    edited: bool,
}

/// 连续各行的偏移表和共用的着色范围数组。
#[derive(Clone, Debug, Default)]
struct Rows {
    from: usize,
    starts: Vec<u32>,
    tokens: Vec<Compact>,
}

impl Rows {
    fn end(&self) -> usize {
        self.from + self.starts.len()
    }

    fn has(&self, line: usize) -> bool {
        (self.from..self.end()).contains(&line)
    }

    fn truncate(&mut self, line: usize) {
        let kept = line.saturating_sub(self.from);
        if let Some(&offset) = self.starts.get(kept) {
            self.tokens.truncate((offset & !QUOTED) as usize);
            self.starts.truncate(kept);
        }
    }

    fn row(&self, line: usize) -> Option<(bool, &[Compact])> {
        let i = line.checked_sub(self.from)?;
        let start = *self.starts.get(i)?;
        let end = self
            .starts
            .get(i + 1)
            .map_or(self.tokens.len(), |n| (n & !QUOTED) as usize);
        Some((
            start & QUOTED != 0,
            &self.tokens[(start & !QUOTED) as usize..end],
        ))
    }

    /// 从已读取的代码生成各行的着色范围。起始行之前的代码仅提供词法上下文。
    fn fill(&mut self, language: &Language, input: &Buffer) {
        let (mut from, mut start) = (input.from, 0);
        // 无法读取的行隔开近似分析段，避免把之前未闭合的注释带入后续代码。
        for lines in input.lines.split_inclusive(|line| line.skipped) {
            let last = &lines[lines.len() - 1];
            let end = if last.skipped {
                last.bytes.end
            } else {
                input.source.len()
            };
            self.fill_run(language, &input.source, start..end, from, lines);
            from += lines.len();
            start = end + usize::from(input.source.as_bytes().get(end) == Some(&b'\n'));
        }
    }

    fn fill_run(
        &mut self,
        language: &Language,
        input: &str,
        range: Range<usize>,
        from: usize,
        lines: &[Row],
    ) {
        let first = self.end() - from;
        if first >= lines.len() {
            return;
        }
        let (mut row, mut cursor, mut col) = (first, lines[first].bytes.start, lines[first].column);
        self.starts.push(self.tokens.len() as u32);
        let offset = from + first - self.from;
        let base = range.start;
        let source = &input[range];
        let ascii = source.is_ascii();
        let mut block = matches!(language.id, "ruby" | "yaml").then(BlockLiteral::default);
        let first_byte = cursor - base;
        let scan_from = if block.is_some() { 0 } else { first_byte };
        limn_tokens::each(language, source, scan_from, |span, kind, flags| {
            let block_start = block
                .as_mut()
                .and_then(|block| block.first_payload(language.id, source, &span, kind))
                .map(|start| start + base);
            if span.end <= first_byte {
                return true;
            }
            let span = span.start + base..span.end + base;
            while let Some(line) = lines.get(row).filter(|line| line.bytes.start <= span.end) {
                if block_start == Some(line.bytes.start)
                    || (span.start < line.bytes.start
                        && span.end > line.bytes.start
                        && (is_literal(kind) || flags & limn_tokens::REGEX != 0))
                {
                    self.starts[row - first + offset] |= QUOTED;
                }
                let start = span.start.max(line.bytes.start);
                let end = span.end.min(line.bytes.end);
                if line.color && start < end && (kind.is_some() || flags != 0) {
                    let width = if ascii {
                        col += start - cursor;
                        end - start
                    } else {
                        col += char_count(&input[cursor..start]);
                        char_count(&input[start..end])
                    };
                    self.tokens.push(Compact {
                        start: col as u16,
                        end: (col + width) as u16,
                        kind: kind.unwrap_or(TokenKind::Text),
                        flags,
                    });
                    col += width;
                    cursor = end;
                }
                if span.end <= line.bytes.end {
                    return true;
                }
                row += 1;
                if let Some(next) = lines.get(row) {
                    cursor = next.bytes.start;
                    col = next.column;
                    self.starts.push(self.tokens.len() as u32);
                }
            }
            row < lines.len()
        });
        self.starts
            .resize(from + lines.len() - self.from, self.tokens.len() as u32);
    }
}

/// 根据定界符识别从首个词法范围开始才着色的多行字面量。
#[derive(Default)]
struct BlockLiteral {
    body: Option<usize>,
    indent: usize,
}

impl BlockLiteral {
    fn first_payload(
        &mut self,
        language: &str,
        source: &str,
        span: &Range<usize>,
        kind: Option<TokenKind>,
    ) -> Option<usize> {
        let ruby = language == "ruby";
        let token = &source[span.clone()];
        if let Some(body) = self.body {
            if span.end <= body {
                return None;
            }
            let start = span.start.max(body);
            let content = &source[start..span.end];
            let literal = kind == Some(TokenKind::String)
                || (ruby && kind == Some(TokenKind::Keyword) && token.starts_with("#{"));
            if literal {
                self.body = None;
                let line = source[body..start]
                    .rfind('\n')
                    .map_or(body, |at| body + at + 1);
                let indent = &source[line..start];
                return (indent.trim_matches([' ', '\t']).is_empty()
                    && (ruby || indent.len() > self.indent))
                    .then_some(line);
            }
            if content.trim_ascii().is_empty() || (!ruby && kind == Some(TokenKind::Comment)) {
                return None;
            }
            self.body = None;
        }

        let before = &source[..span.start];
        let opens = if ruby {
            kind == Some(TokenKind::Keyword)
                && !token.starts_with("#{")
                && ["<<", "<<-", "<<~"]
                    .iter()
                    .any(|opener| before.ends_with(opener))
        } else {
            kind.is_none()
                && matches!(token.as_bytes(), [b'|' | b'>', suffix @ ..] if suffix.len() <= 2
                    && suffix.iter().all(|b| matches!(b, b'+' | b'-' | b'1'..=b'9')))
        };
        if opens {
            self.body =
                memchr::memchr(b'\n', &source.as_bytes()[span.end..]).map(|at| span.end + at + 1);
            if !ruby {
                let prefix = before.rsplit('\n').next().unwrap_or_default();
                self.indent = prefix.bytes().take_while(|&byte| byte == b' ').count();
            }
        }
        None
    }
}

struct Row {
    bytes: Range<usize>,
    column: usize,
    color: bool,
    skipped: bool,
}

/// 暂存本次分析的代码及其行边界。嵌入代码另存起始列，用于还原行内位置。
#[derive(Default)]
pub(crate) struct Buffer {
    source: String,
    lines: Vec<Row>,
    from: usize,
}

impl Buffer {
    /// 记录一行的内容。超长行只提供词法上下文，缺失的行隔开分析段。
    pub(crate) fn push(
        &mut self,
        content: Option<&str>,
        column: usize,
        ending: bool,
        limit: usize,
    ) -> bool {
        let line = content.unwrap_or_default();
        if self.source.len() + line.len() + usize::from(ending) > limit {
            return false;
        }
        let start = self.source.len();
        self.source.push_str(line);
        self.lines.push(Row {
            bytes: start..self.source.len(),
            column,
            color: short(line),
            skipped: content.is_none(),
        });
        if ending {
            self.source.push('\n');
        }
        true
    }

    fn reset(&mut self, from: usize) {
        self.from = from;
        self.source.clear();
        self.lines.clear();
    }

    /// 在总字节上限内读取指定范围，保留跨行注释所需的超长行。
    fn read(
        &mut self,
        text: &impl Lines,
        language: &Language,
        range: Range<usize>,
        limit: usize,
    ) -> bool {
        let scan_long = scan_long_lines(language);
        let cap = if scan_long {
            limit.min(EXACT_LIMIT)
        } else {
            MAX_LINE_BYTES
        };
        text.visit_short_lines(range.start, cap, |line, _, content| {
            let content = if scan_long {
                content
            } else {
                Some(content.filter(|line| short(line)).unwrap_or_default())
            };
            if line >= range.end || !self.push(content, 0, line + 1 < text.line_count(), limit) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        self.lines.len() == range.len()
    }
}

thread_local! {
    static BUFFER: RefCell<Buffer> = RefCell::new(Buffer::default());
}

/// 在同一词法上下文中复查定界符，区别字符串的起始引号与结束引号。
pub(crate) fn closes_quote(
    text: &impl Lines,
    line: usize,
    column: usize,
    grammar: &limn::Grammar,
    budget: usize,
) -> bool {
    if line > budget || document_exact_end(text, line + 1) <= line {
        return false;
    }
    BUFFER.with_borrow_mut(|buffer| {
        buffer.reset(0);
        if !buffer.read(text, 0..line + 1, EXACT_LIMIT) || column >= buffer.lines[line].bytes.len()
        {
            return false;
        }
        let at = buffer.lines[line].bytes.start + column;
        let source = &mut buffer.source;
        let quote = source.as_bytes()[at];
        let mut end = at;
        limn::each_token_while(source, Some(grammar), None, |token| {
            let (start, stop) = token.span();
            if start <= at && at < stop && token.kind == limn::TokenKind::String {
                end = stop;
            }
            stop <= at
        });
        let suffix = &source.as_bytes()[at..end];
        if suffix.is_empty()
            || !suffix
                .iter()
                .all(|&b| b == quote || (b == b'#' && grammar.name() == "rs"))
        {
            return false;
        }
        source.replace_range(at..end, "x");
        let mut closes = false;
        limn::each_token_while(source, Some(grammar), None, |token| {
            let (start, stop) = token.span();
            closes |= start <= at && at < stop && token.kind == limn::TokenKind::String;
            stop <= at
        });
        closes
    })
}

impl Cache {
    /// 丢弃可能受改动影响的精确行与近似窗口。
    pub(crate) fn invalidate_from(&mut self, language: &Language, line: usize) -> Option<usize> {
        let first = invalidated_line(language, line).max(self.exact.from);
        let end = self.exact.end();
        let scanned = end + lookahead(language).unwrap_or_default();
        let exact = (first < end && line <= scanned).then_some(first);
        if let Some(first) = exact {
            self.exact.truncate(first);
            self.edited = true;
        }
        self.windows.retain(|rows| {
            window_start(rows.from, HIGHLIGHT_LOOKBACK) + HIGHLIGHT_LOOKBACK <= line
        });
        exact
    }

    pub(crate) fn prepare(&mut self, language: &Language, text: &impl Lines, line: usize) {
        self.prepare_with(
            language,
            line,
            0..text.line_count(),
            |line| text.line_byte_end(line),
            |buffer, range, limit| buffer.read(text, language, range, limit),
        );
    }

    /// 补齐所需的行。字节偏移以该段代码起点为基准。
    pub(crate) fn prepare_with(
        &mut self,
        language: &Language,
        line: usize,
        bounds: Range<usize>,
        bytes: impl Fn(usize) -> Option<usize>,
        mut read: impl FnMut(&mut Buffer, Range<usize>, usize) -> bool,
    ) {
        if !bounds.contains(&line) || self.rows(line).is_some() {
            return;
        }
        BUFFER.with_borrow_mut(|buffer| {
            if bytes(line).is_some_and(|n| n <= EXACT_LIMIT) {
                self.exact.from = bounds.start;
                let lookahead = lookahead(language);
                let ahead = lookahead.unwrap_or_default();
                let needed = (line + 1 + WINDOW_AHEAD + ahead).min(bounds.end);
                let grow = if self.edited || self.exact.starts.is_empty() {
                    0
                } else {
                    bytes(self.exact.end() - 1)
                        .unwrap_or_default()
                        .saturating_mul(2)
                };
                let goal = if lookahead.is_some() {
                    grow.max(bytes(needed - 1).unwrap_or_default())
                        .min(EXACT_LIMIT)
                } else {
                    EXACT_LIMIT
                };
                let end = exact_end(line..bounds.end, &bytes, goal);
                buffer.reset(bounds.start);
                read(buffer, bounds.start..end, EXACT_LIMIT);
                self.exact.fill(language, buffer);
                if self.exact.end() == end
                    && end < bounds.end
                    && bytes(end).is_some_and(|n| n <= EXACT_LIMIT)
                {
                    // 下一次续读可能改变块尾的前视判定，只缓存已经读足上下文的行。
                    self.exact.truncate(end.saturating_sub(ahead).max(line + 1));
                }
                self.edited = false;
            } else {
                let mut width = HIGHLIGHT_LOOKBACK;
                loop {
                    let start = window_start(line, width);
                    let from = start.saturating_sub(width).max(bounds.start);
                    let end = (start + width).min(bounds.end);
                    buffer.reset(from);
                    let complete = read(buffer, from..end, EXACT_LIMIT);
                    if complete || width == 1 {
                        let mut rows = if self.windows.len() == WINDOWS {
                            self.windows.remove(0)
                        } else {
                            Rows::default()
                        };
                        // 窗口跨过精确分析边界时，只保留边界之后的各行。
                        rows.from = exact_end(start.max(bounds.start)..line, &bytes, EXACT_LIMIT);
                        rows.starts.clear();
                        rows.tokens.clear();
                        rows.fill(language, buffer);
                        self.windows.push(rows);
                        break;
                    }
                    width /= 2;
                }
            }
            buffer.reset(0);
        });
    }

    pub(crate) fn prepare_exact_range(
        &mut self,
        language: &Language,
        text: &impl Lines,
        range: Range<usize>,
    ) {
        let end = document_exact_end(text, range.end);
        if end > range.start {
            self.prepare(language, text, end - 1);
        }
    }

    fn rows(&self, line: usize) -> Option<&Rows> {
        if self.exact.has(line) {
            Some(&self.exact)
        } else {
            self.windows.iter().find(|rows| rows.has(line))
        }
    }

    pub(crate) fn read(&self, line: usize, out: &mut Vec<Token>, read: Read) -> Option<bool> {
        let (quoted, row) = self.rows(line)?.row(line)?;
        if read != Read::Brackets {
            out.reserve(row.len());
        }
        out.extend(row.iter().filter_map(|span| {
            let kind = match read {
                Read::Code if span.flags & limn_tokens::REGEX != 0 => TokenKind::String,
                Read::Color | Read::Code if span.kind != TokenKind::Text => span.kind,
                Read::Brackets if span.flags & limn_tokens::NO_BRACKETS != 0 => TokenKind::String,
                _ => return None,
            };
            Some(Token {
                start: span.start.into(),
                end: span.end.into(),
                kind,
            })
        }));
        Some(quoted)
    }

    /// 只检查未改动行的括号位置是否仍被词法范围屏蔽。
    pub(crate) fn literals_match(&self, line: usize, old: &crate::brackets::LineRecord) -> bool {
        self.rows(line)
            .and_then(|rows| rows.row(line))
            .is_some_and(|(_, row)| {
                old.exclusions_match(|col| {
                    let index = row.partition_point(|s| usize::from(s.end) <= col);
                    row.get(index).is_some_and(|s| {
                        usize::from(s.start) <= col && s.flags & limn_tokens::NO_BRACKETS != 0
                    })
                })
            })
    }

    pub(crate) fn context(&self, line: usize) -> Option<usize> {
        let rows = self.rows(line)?;
        Some(if std::ptr::eq(rows, &self.exact) {
            0
        } else {
            rows.from + 1
        })
    }

    pub(crate) fn quoted(&self, line: usize) -> Option<bool> {
        self.rows(line)?.row(line).map(|(quoted, _)| quoted)
    }
}

/// 返回行所在的近似行块的起点。
pub(crate) fn window_start(line: usize, width: usize) -> usize {
    line / width * width
}

/// 返回文档中精确分析的结束行，不含该行。
pub(crate) fn document_exact_end(text: &impl Lines, end: usize) -> usize {
    exact_end(
        0..end.min(text.line_count()),
        |line| text.line_byte_end(line),
        EXACT_LIMIT,
    )
}

/// 按字节上限找出最后一个可读取行之后的位置。
fn exact_end(
    mut range: Range<usize>,
    bytes: impl Fn(usize) -> Option<usize>,
    limit: usize,
) -> usize {
    while range.start < range.end {
        let mid = range.start + (range.end - range.start) / 2;
        if bytes(mid).is_some_and(|n| n <= limit) {
            range.start = mid + 1;
        } else {
            range.end = mid;
        }
    }
    range.start
}

/// 前视能影响的前置行数。Ruby 和 Elixir 的部分字面量需要查找跨行结束符。
fn lookahead(language: &Language) -> Option<usize> {
    match language.id {
        "ruby" | "elixir" => None,
        _ => Some(LOOKAHEAD),
    }
}

/// 返回需要重新生成着色范围的首行。
pub(crate) fn invalidated_line(language: &Language, line: usize) -> usize {
    lookahead(language).map_or(0, |ahead| line.saturating_sub(ahead))
}

pub(crate) fn short(line: &str) -> bool {
    line.len() <= MAX_LINE_BYTES
        && (line.len() <= MAX_LINE_CHARS || line.chars().nth(MAX_LINE_CHARS).is_none())
}

pub(crate) fn scan_long_lines(language: &Language) -> bool {
    !language.block_comments.is_empty() || language.long_brackets.is_some()
}

fn char_count(s: &str) -> usize {
    s.as_bytes().iter().filter(|&&b| b & 0xc0 != 0x80).count()
}

fn is_literal(kind: Option<TokenKind>) -> bool {
    matches!(
        kind,
        Some(TokenKind::String | TokenKind::Escape | TokenKind::Comment)
    )
}

/// 取原始字节区间内的完整 UTF-8 字符。
pub(crate) fn clip_to_chars(
    source: &str,
    mut start: usize,
    mut end: usize,
) -> Option<Range<usize>> {
    if start >= end || end > source.len() {
        return None;
    }
    while !source.is_char_boundary(start) {
        start += 1;
    }
    while !source.is_char_boundary(end) {
        end -= 1;
    }
    (start < end).then_some(start..end)
}

/// 分析代码块，结果按行排列。
pub fn highlight_block(language: &'static Language, source: &str) -> Vec<Vec<Token>> {
    let text = ropey::Rope::from_str(source);
    let count = text.len_lines();
    if language.limn.is_some() {
        BUFFER.with_borrow_mut(|buffer| {
            buffer.reset(0);
            buffer.read(&text, language, 0..count, usize::MAX);
            let mut rows = Rows::default();
            rows.fill(language, buffer);
            let cache = Cache {
                exact: rows,
                ..Cache::default()
            };
            let result = (0..count)
                .map(|line| {
                    let mut out = Vec::new();
                    cache.read(line, &mut out, Read::Color);
                    out
                })
                .collect();
            buffer.reset(0);
            result
        })
    } else {
        let mut highlighter = crate::Highlighter::new(language);
        highlighter.state_at(&text, count - 1, usize::MAX);
        (0..count)
            .map(|line| {
                let mut out = Vec::new();
                highlighter.known_tokens(&text, line, &mut out);
                out
            })
            .collect()
    }
}
