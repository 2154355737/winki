//! 收集 DFA 标出的嵌入区域，按区域连续分析内部的代码。

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::ops::{ControlFlow, Range};

use winc_core::text::{Lines, MAX_LINE_BYTES};

use crate::{Highlighter, Language, LineState, Token, dfa, lang, limn_cache};

/// DFA 语言编号之后的区间存放 limn 语言编号。
pub(crate) const FIRST: u8 = 128;

/// 一行中交给 limn 的字节范围及其跨行边界。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    id: u8,
    start: usize,
    end: usize,
    before: bool,
    after: bool,
}

/// 将 DFA 的原文标记转换为本行的嵌入范围。
pub(crate) fn spans(
    line: &str,
    raw: impl Iterator<Item = (u8, u32, u32)>,
    state: LineState,
    next: LineState,
    out: &mut Vec<Span>,
) {
    let before = dfa::limn_region(state);
    let after = dfa::limn_region(next);
    out.clear();
    out.extend(raw.filter_map(|(id, start, end)| {
        if !(FIRST..u8::MAX).contains(&id) {
            return None;
        }
        let Range { start, end } = limn_cache::clip_to_chars(line, start as usize, end as usize)?;
        Some(Span {
            id,
            start,
            end,
            before: before == Some(id) && start == 0,
            after: after == Some(id) && end == line.len(),
        })
    }));
    if let Some(id) = after
        && out.last().is_none_or(|span| !span.after)
    {
        out.push(Span {
            id,
            start: line.len(),
            end: line.len(),
            before: before == Some(id) && line.is_empty(),
            after: true,
        });
    }
}

/// 嵌入区域的起始行与起始字节列。
type Origin = (usize, usize);

/// 区域扫描进度与着色范围，起始标记所在行可含其他区域。
#[derive(Clone, Debug)]
struct Region {
    span: Span,
    state: LineState,
    /// 首行状态可用且区域起点已经定位。
    exact: bool,
    /// 已检查到的最后一行之后的位置。
    reached: usize,
    /// 已知的最后一行之后的位置。
    end: Option<usize>,
    rows: limn_cache::Cache,
}

/// 供括号分析复用合并后的行。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Line {
    /// 整行位于同一个嵌入区域内。
    pub(crate) whole: bool,
    /// 含有来自近似窗口的代码。
    pub(crate) approximate: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Cache {
    /// 有界的外层行缓存，复用连续帧的合并结果。
    rows: HashMap<usize, (LineState, Vec<Token>, Line)>,
    regions: BTreeMap<Origin, Region>,
    /// 最早需要更新括号记录的行。
    pub(crate) invalidated: Option<usize>,
}

impl Cache {
    pub(crate) fn invalidate(&mut self, line: usize) {
        self.invalidate_with(line, |cache, language| {
            cache.invalidate_from(language, line)
        });
    }

    pub(crate) fn invalidate_edit(
        &mut self,
        text: &impl Lines,
        line: usize,
        old_suffix: usize,
        new_suffix: usize,
    ) {
        self.invalidate_with(line, |cache, language| {
            cache.invalidate_edit(language, text, line, old_suffix, new_suffix)
        });
    }

    fn invalidate_with(
        &mut self,
        line: usize,
        mut dirty: impl FnMut(&mut limn_cache::Cache, &Language) -> Option<usize>,
    ) {
        let mut invalid = line;
        self.regions.retain(|&(first, _), region| {
            if first >= line {
                return false;
            }
            if region.end.is_none_or(|end| end > line) {
                if let Some(language) = lang::language_at(region.span.id - FIRST) {
                    let window = limn_cache::window_start(line, limn_cache::HIGHLIGHT_LOOKBACK);
                    let exact = dirty(&mut region.rows, language);
                    let earliest = exact.map_or(window, |line| line.min(window));
                    invalid = invalid.min(earliest.max(first));
                }
                region.reached = region.reached.min(line);
                region.end = None;
            }
            true
        });
        self.rows.retain(|&i, _| i < invalid);
        self.invalidated = Some(self.invalidated.map_or(invalid, |first| first.min(invalid)));
    }

    pub(crate) fn read(
        &mut self,
        highlighter: &Highlighter,
        text: &impl Lines,
        line: usize,
        state: LineState,
        out: &mut Vec<Token>,
        read: limn_cache::Read,
    ) -> Line {
        if read == limn_cache::Read::Color
            && let Some((_, tokens, info)) = self.rows.get(&line).filter(|(s, ..)| *s == state)
        {
            out.extend_from_slice(tokens);
            return *info;
        }
        let Some(index) = highlighter.language().compiled else {
            return Line::default();
        };
        let mut spans = Vec::new();
        let line_text = text.line_prefix(line, MAX_LINE_BYTES);
        let source = Cow::from(line_text.slice());
        if limn_cache::short(&source) {
            dfa::highlight_regions(index, &source, state, out, &mut spans);
        } else {
            let end = source
                .char_indices()
                .nth(crate::MAX_LINE_CHARS)
                .map_or(source.len(), |(i, _)| i);
            dfa::highlight(index, &source[..end], state, out);
        }
        if read == limn_cache::Read::Brackets {
            out.retain(|token| read.keep_dfa(token.kind));
        }
        let mut info = Line {
            whole: matches!(spans.as_slice(), [span] if span.before && span.after),
            approximate: false,
        };
        for span in spans {
            let Some(language) = lang::language_at(span.id - FIRST) else {
                continue;
            };
            let origin = self.origin(highlighter, text, index, line, state, span);
            if let Some(region) = self.regions.get_mut(&origin) {
                region.prepare(language, text, index, origin, line, state);
                region.rows.read(line, out, read);
                info.approximate |= region.rows.context(line).is_some_and(|from| from != 0);
            }
        }
        out.sort_unstable_by_key(|token| token.start);
        if read == limn_cache::Read::Color {
            if self.rows.len() >= 1024 {
                self.rows.clear();
            }
            self.rows.insert(line, (state, out.clone(), info));
        }
        info
    }

    /// 返回能覆盖该行的最近一个已定位区域。
    fn covering(
        &self,
        line: usize,
        id: u8,
        accept: impl Fn(Origin, &Region) -> bool,
    ) -> Option<Origin> {
        for (&origin, region) in self.regions.range(..=(line, 0)).rev() {
            if region.span.id == id
                && line <= region.reached
                && region.end.is_none_or(|end| line < end)
                && accept(origin, region)
            {
                return Some(origin);
            }
            // 向前跨过真实起点后，不可能再找到覆盖当前行的区域。
            if region.exact {
                break;
            }
        }
        None
    }

    /// 复用已定位的区域，或为当前窗口保留了足够前缀的近似区域。
    fn reusable(
        &self,
        text: &impl Lines,
        line: usize,
        id: u8,
        (window, end): (usize, Option<usize>),
    ) -> Option<Origin> {
        self.covering(line, id, |(first, _), region| {
            region.exact
                || (first <= window
                    && end.is_none_or(|end| {
                        byte_start(text, first)
                            .is_some_and(|start| end - start > limn_cache::EXACT_LIMIT)
                    }))
        })
    }

    /// 字面量范围相同时返回该行是否使用近似分析，否则返回空值。
    pub(crate) fn literals_match(
        &mut self,
        text: &impl Lines,
        index: u8,
        (line, state, id): (usize, LineState, u8),
        old: &crate::brackets::LineRecord,
    ) -> Option<bool> {
        let context = (window_context(line), text.line_byte_end(line));
        let origin = self.reusable(text, line, id, context)?;
        let language = lang::language_at(id - FIRST)?;
        let region = self.regions.get_mut(&origin)?;
        region.prepare(language, text, index, origin, line, state);
        region
            .rows
            .literals_match(line, old)
            .then(|| region.rows.context(line).is_some_and(|from| from != 0))
    }

    /// 区域的精确分析边界是否已经落在改动的各行之前。
    pub(crate) fn approximate_before(
        &self,
        text: &impl Lines,
        line: usize,
        id: u8,
        first: usize,
    ) -> bool {
        let Some((origin, col)) = self.covering(line, id, |_, region| region.exact) else {
            return false;
        };
        origin < first
            && byte_start(text, origin)
                .zip(byte_start(text, first))
                .is_some_and(|(start, edit)| edit - start - col >= limn_cache::EXACT_LIMIT)
    }

    /// 沿外层行首状态定位区域开头，优先复用已有的定位结果。
    fn origin(
        &mut self,
        highlighter: &Highlighter,
        text: &impl Lines,
        index: u8,
        mut line: usize,
        mut state: LineState,
        mut span: Span,
    ) -> Origin {
        let end_byte = text.line_byte_end(line);
        let window = window_context(line);
        let mut tokens = Vec::new();
        let mut spans = Vec::new();
        while span.before {
            if let Some(origin) = self.reusable(text, line, span.id, (window, end_byte)) {
                return origin;
            }
            let Some(previous) = line.checked_sub(1) else {
                break;
            };
            let within = end_byte
                .zip(byte_start(text, line))
                .is_some_and(|(end, before)| end - before <= limn_cache::EXACT_LIMIT);
            if line <= window && !within {
                break;
            }
            let Some(prior_state) = highlighter.known_state(previous) else {
                break;
            };
            let prior = text.line_prefix(previous, MAX_LINE_BYTES);
            let content = Cow::from(prior.slice());
            if limn_cache::short(&content) {
                dfa::highlight_regions(index, &content, prior_state, &mut tokens, &mut spans);
                let Some(last) = spans.last().filter(|s| s.id == span.id && s.after) else {
                    break;
                };
                span = *last;
            }
            state = prior_state;
            line = previous;
        }
        let origin = (line, span.start);
        self.regions.entry(origin).or_insert_with(|| Region {
            span,
            state,
            exact: !span.before,
            reached: line + 1,
            end: None,
            rows: limn_cache::Cache::default(),
        });
        origin
    }
}

impl Region {
    /// 按区域边界读入当前请求所需的行，随后交给共用的连续分析缓存。
    fn prepare(
        &mut self,
        language: &Language,
        text: &impl Lines,
        index: u8,
        (first, start): Origin,
        line: usize,
        state: LineState,
    ) {
        let total = self.end.unwrap_or_else(|| text.line_count());
        let code_start = byte_start(text, first);
        let code_start = code_start.filter(|_| self.exact).map(|n| n + start);
        let mut end = self.end;
        let mut reached = self.reached;
        self.rows.prepare_with(
            language,
            line,
            first..total,
            limn_cache::HIGHLIGHT_LOOKBACK,
            |line| Some(text.line_byte_end(line)?.saturating_sub(code_start?)),
            |buffer, range, limit| {
                let terminator = (line != first)
                    .then(|| dfa::RegionEnd::new(state))
                    .flatten()
                    .or_else(|| {
                        let source = text.line_prefix(first, MAX_LINE_BYTES);
                        let source = Cow::from(source.slice());
                        dfa::RegionEnd::new(dfa::scan(index, &source, self.state))
                    });
                let mut complete = true;
                let scan_long = limn_cache::scan_long_lines(language);
                let cap = if scan_long {
                    limit.min(limn_cache::EXACT_LIMIT)
                } else {
                    MAX_LINE_BYTES
                };
                text.visit_short_lines(range.start, cap, |line, _, content| {
                    if line >= range.end {
                        return ControlFlow::Break(());
                    }
                    let skipped = scan_long && content.is_none();
                    let content = content
                        .filter(|line| scan_long || limn_cache::short(line))
                        .unwrap_or_default();
                    let (offset, finish, continues) = if line == first && !self.span.before {
                        (self.span.start, self.span.end, self.span.after)
                    } else {
                        match terminator.as_ref().and_then(|mark| mark.find(content)) {
                            Some(end) => (0, end, false),
                            None => (0, content.len(), true),
                        }
                    };
                    let Some(part) = content.get(offset..finish) else {
                        complete = false;
                        return ControlFlow::Break(());
                    };
                    let ending = continues && line + 1 < text.line_count();
                    let opener = line == first && part.is_empty() && ending && language.first_line;
                    if !buffer.push(
                        (!skipped && !opener).then_some(part),
                        content[..offset].chars().count(),
                        ending,
                        limit,
                    ) {
                        complete = false;
                        return ControlFlow::Break(());
                    }
                    reached = reached.max(line + 1);
                    if !continues {
                        end = Some(line + 1);
                        return ControlFlow::Break(());
                    }
                    ControlFlow::Continue(())
                });
                complete
            },
        );
        self.end = end;
        self.reached = reached;
    }
}

fn byte_start(text: &impl Lines, line: usize) -> Option<usize> {
    line.checked_sub(1)
        .map_or(Some(0), |previous| text.line_byte_end(previous))
}

fn window_context(line: usize) -> usize {
    let width = limn_cache::HIGHLIGHT_LOOKBACK;
    limn_cache::window_start(line, width).saturating_sub(width)
}
