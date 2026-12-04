//! 文档词法高亮。limn 连续分析代码并缓存行内着色范围，内置规则按行推算跨行状态。
//!
//! [`Highlighter`] 按需要分析文档，编辑后失效受影响的范围。着色类别由本库提供，颜色由主题决定。

pub mod brackets;

pub use brackets::{BracketPosition, Brackets, Guide, ParseContext, ParsedBracket};

pub mod columns;
mod dfa;
mod embedded;
mod lang;
mod lexer;
mod limn_cache;
mod limn_tokens;

pub use limn_cache::highlight_block;

use std::borrow::Cow;
use std::ops::ControlFlow;

use winc_core::Selection;
/// 着色时一行最多分析的字符数，见 [`winc_core::text::MAX_LINE_CHARS`]；调用方据此跳过更长的行。
pub use winc_core::text::MAX_LINE_CHARS;
use winc_core::text::{Lines, MAX_LINE_BYTES};

pub use lang::{
    Language, by_id, detect, detect_with_first_line, fence, find, languages,
    set_extension_languages, unrecognized_extension,
};
pub use lexer::LineState;
use lexer::highlight_text;
pub use lexer::{Token, TokenKind};

/// 编译后规则数据的格式，供 `xtask` 编译语言定义时使用。
#[doc(hidden)]
pub use dfa::format as dfa_format;

/// 一个文档的词法缓存，按语言保存行内着色范围或行首状态。
#[derive(Debug, Clone)]
pub struct Highlighter {
    /// 文档使用的语言规则。
    language: &'static Language,
    cache: Cache,
}

#[derive(Debug, Clone)]
enum Cache {
    Limn(Box<limn_cache::Cache>),
    Dfa(Box<DfaCache>),
}

#[derive(Debug, Clone)]
struct DfaCache {
    /// 已推算行的行首状态，第 0 项是语言的起始状态。
    states: Vec<LineState>,
    /// 从大文件中一处附近开始推算的行首状态。
    near: Vec<LineState>,
    /// 近似状态的第一项对应的行号。
    near_from: usize,
    tokens: std::cell::RefCell<embedded::Cache>,
}

/// 已分析的行所用的词法上下文，供同一文档版本内的显示缓存使用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenContext {
    from: usize,
    state: LineState,
}

impl Highlighter {
    /// 创建指定语言的文档词法缓存。
    pub fn new(language: &'static Language) -> Self {
        let cache = if language.limn.is_some() {
            Cache::Limn(Box::default())
        } else {
            Cache::Dfa(Box::new(DfaCache {
                states: vec![language.start_state()],
                near: Vec::new(),
                near_from: 0,
                tokens: Default::default(),
            }))
        };
        Self { language, cache }
    }

    /// 返回创建时传入的语言规则。
    pub fn language(&self) -> &'static Language {
        self.language
    }

    /// 将词法分析推进到第 `line` 行，返回该行的行首信息是否可用。
    pub fn prepare(&mut self, text: &impl Lines, line: usize, budget: usize) -> bool {
        if let Cache::Limn(cache) = &mut self.cache {
            cache.prepare(
                self.language,
                text,
                line.min(text.line_count().saturating_sub(1)),
            );
            true
        } else if text.line_byte_end(line).is_none() {
            self.state_near(text, line, limn_cache::HIGHLIGHT_LOOKBACK);
            true
        } else {
            self.state_at(text, line, budget).is_some()
        }
    }

    /// 判断位置 `pos` 处的引号是否结束它所在的字符串（光标在字符串内、正停在结束引号之前）。
    ///
    /// 所在行的行首状态按 [`Self::peek_state`] 推算，要推算的行数超过 `budget` 时、所在行超过
    /// [`MAX_LINE_CHARS`] 个字符时返回 `false`。没有编译规则的语言只认双引号，按反斜杠转义计算。
    pub fn closes_quote(&self, text: &impl Lines, pos: usize, budget: usize) -> bool {
        let line = text.line_of(pos);
        let col = pos - text.line_start(line);
        let content = text.line_content(line);
        let slice = content.slice();
        if col >= slice.len_chars() || slice.len_chars() > MAX_LINE_CHARS {
            return false;
        }
        let at = slice.char_to_byte(col);
        let source = slice
            .as_str()
            .map_or_else(|| Cow::Owned(slice.to_string()), Cow::Borrowed);
        let bytes = source.as_bytes();
        if !matches!(bytes[at], b'"' | b'\'' | b'`') {
            return false;
        }
        if let Cache::Limn(cache) = &self.cache {
            if (bytes[at] == b'\'' && !self.language.single_quote_string)
                || (bytes[at] == b'`' && !self.language.backtick_string)
            {
                return false;
            }
            return cache.closes_quote(self.language, text, line, at, budget);
        }
        if let Some(index) = self.language.compiled {
            let Some(state) = self.peek_state(text, line, budget) else {
                return false;
            };
            return dfa::closes_quote(index, &source, state, at);
        }
        if bytes[at] != b'"' {
            return false;
        }
        let (mut quoted, mut escaped) = (false, false);
        for &byte in &bytes[..at] {
            if byte == b'"' && !escaped {
                quoted = !quoted;
            }
            escaped = byte == b'\\' && !escaped;
        }
        quoted && !escaped
    }

    /// 分析指定范围内可精确分析的行。内置规则最多推进 `budget` 行。
    pub fn prepare_exact_range(
        &mut self,
        text: &impl Lines,
        range: std::ops::Range<usize>,
        budget: usize,
    ) -> bool {
        match &mut self.cache {
            Cache::Limn(cache) => {
                cache.prepare_exact_range(self.language, text, range);
                true
            }
            Cache::Dfa(_) if text.line_byte_end(range.start).is_some() => range
                .last()
                .is_none_or(|last| self.state_at(text, last, budget).is_some()),
            Cache::Dfa(_) => true,
        }
    }

    /// 返回已分析的行是否从字符串、注释或其他跨行结构内开始。
    pub fn known_quoted(&self, line: usize) -> Option<bool> {
        match &self.cache {
            Cache::Limn(cache) => cache.quoted(line),
            Cache::Dfa(_) => self.known_state(line).map(LineState::is_quoted),
        }
    }

    /// 返回该行缓存使用的词法上下文，供视图判断能否复用已排好的结果。
    pub fn token_context(&self, line: usize) -> Option<TokenContext> {
        match &self.cache {
            Cache::Limn(cache) => Some(TokenContext {
                from: cache.context(line)?,
                state: LineState::Normal,
            }),
            Cache::Dfa(cache) => Some(TokenContext {
                from: if line < cache.states.len() {
                    0
                } else {
                    cache.near_from + 1
                },
                state: self.known_state(line)?,
            }),
        }
    }

    /// 将已分析的行内着色范围写入 `out`，尚未分析时返回 `false`。
    pub fn known_tokens(&self, text: &impl Lines, line: usize, out: &mut Vec<Token>) -> bool {
        self.known_tokens_for(text, line, out, limn_cache::Read::Color)
    }

    /// 使用已读取的行首绘制受字节上限限制的预览，不再访问原文。
    pub fn prefix_tokens(&self, line: usize, prefix: &str, out: &mut Vec<Token>) {
        match &self.cache {
            Cache::Limn(cache) => {
                out.clear();
                cache.read(line, out, limn_cache::Read::Color);
            }
            Cache::Dfa(_) => {
                let start = self
                    .known_state(line)
                    .unwrap_or_else(|| self.language.start_state());
                highlight_text(self.language, prefix, start, out);
            }
        }
    }

    /// 读取已分析的范围，正则字面量按字符串返回。
    pub fn known_code_tokens(&self, text: &impl Lines, line: usize, out: &mut Vec<Token>) -> bool {
        self.known_tokens_for(text, line, out, limn_cache::Read::Code)
    }

    fn known_tokens_for(
        &self,
        text: &impl Lines,
        line: usize,
        out: &mut Vec<Token>,
        read: limn_cache::Read,
    ) -> bool {
        out.clear();
        match &self.cache {
            Cache::Limn(cache) => cache.read(line, out, read).is_some(),
            Cache::Dfa(cache) => {
                let Some(state) = self.known_state(line) else {
                    return false;
                };
                cache
                    .tokens
                    .borrow_mut()
                    .read(self, text, line, state, out, read);
                true
            }
        }
    }

    /// 按需分析第 `line` 行，将行内着色范围写入 `out`。
    pub fn tokens(&mut self, text: &impl Lines, line: usize, budget: usize, out: &mut Vec<Token>) {
        self.tokens_for(text, line, budget, out, limn_cache::Read::Color);
    }

    /// 按需分析一行，正则字面量按字符串返回，供定义和用法识别使用。
    pub fn code_tokens(
        &mut self,
        text: &impl Lines,
        line: usize,
        budget: usize,
        out: &mut Vec<Token>,
    ) {
        self.tokens_for(text, line, budget, out, limn_cache::Read::Code);
    }

    fn tokens_for(
        &mut self,
        text: &impl Lines,
        line: usize,
        budget: usize,
        out: &mut Vec<Token>,
        read: limn_cache::Read,
    ) {
        if line >= text.line_count() {
            out.clear();
            return;
        }
        self.prepare(text, line, budget);
        if !self.known_tokens_for(text, line, out, read) {
            self.state_near(text, line, limn_cache::HIGHLIGHT_LOOKBACK);
            self.known_tokens_for(text, line, out, read);
        }
    }

    /// 使用括号分析已经推算出的外层状态。
    fn record_dfa_state(&mut self, line: usize, start: LineState, next: LineState) {
        if let Cache::Dfa(cache) = &mut self.cache
            && cache.states.len() == line + 1
            && cache.states[line] == start
        {
            cache.states.push(next);
        }
    }

    fn dfa_bracket_exclusions(
        &self,
        text: &impl Lines,
        line: usize,
        state: LineState,
        out: &mut Vec<Token>,
    ) -> embedded::Line {
        match &self.cache {
            Cache::Dfa(cache) => cache.tokens.borrow_mut().read(
                self,
                text,
                line,
                state,
                out,
                limn_cache::Read::Brackets,
            ),
            Cache::Limn(_) => embedded::Line::default(),
        }
    }

    /// 嵌入字面量范围相同时返回该行是否使用近似分析，否则返回空值。
    fn embedded_literals_match(
        &self,
        text: &impl Lines,
        line: usize,
        state: LineState,
        id: u8,
        old: &brackets::LineRecord,
    ) -> Option<bool> {
        let Cache::Dfa(cache) = &self.cache else {
            return None;
        };
        let index = self.language.compiled?;
        cache
            .tokens
            .borrow_mut()
            .literals_match(text, index, (line, state, id), old)
    }

    fn dfa_invalidated_line(&mut self) -> Option<usize> {
        match &mut self.cache {
            Cache::Dfa(cache) => cache.tokens.get_mut().invalidated.take(),
            Cache::Limn(_) => None,
        }
    }

    /// 判断该区域的近似窗口是否早于改动开始使用。
    fn embedded_approximate_before(
        &self,
        text: &impl Lines,
        line: usize,
        id: u8,
        first: usize,
    ) -> bool {
        match &self.cache {
            Cache::Dfa(cache) => cache
                .tokens
                .borrow()
                .approximate_before(text, line, id, first),
            Cache::Limn(_) => false,
        }
    }

    /// 返回已推算出的第 `line` 行行首的状态，不做新的推算；尚未推算到该行时返回 `None`。
    fn known_state(&self, line: usize) -> Option<LineState> {
        let Cache::Dfa(cache) = &self.cache else {
            return None;
        };
        let near = || cache.near.get(line.checked_sub(cache.near_from)?);
        cache.states.get(line).or_else(near).copied()
    }

    /// 在第 `line` 行发生编辑后，丢弃可能受影响的状态与着色范围。
    pub fn invalidate_from(&mut self, line: usize) {
        match &mut self.cache {
            Cache::Limn(cache) => {
                cache.invalidate_from(self.language, line);
            }
            Cache::Dfa(cache) => {
                cache.tokens.get_mut().invalidate(line);
                cache.invalidate_states(line);
            }
        }
    }

    /// 标记改动范围及未改动后缀在两个版本中的起始行。
    pub fn invalidate_edit(
        &mut self,
        text: &impl Lines,
        line: usize,
        old_suffix: usize,
        new_suffix: usize,
    ) {
        match &mut self.cache {
            Cache::Limn(cache) => {
                cache.invalidate_edit(self.language, text, line, old_suffix, new_suffix);
            }
            Cache::Dfa(cache) => {
                cache
                    .tokens
                    .get_mut()
                    .invalidate_edit(text, line, old_suffix, new_suffix);
                cache.invalidate_states(line);
            }
        }
    }

    /// 返回第 `line` 行行首的状态（行号从 0 起）；本次推算后仍未到达该行时返回 `None`。
    ///
    /// 从已推算到的位置向后推进，最多处理 `budget` 行。预算耗尽时返回 `None`，绘制可以先用
    /// 近似状态，下一帧再推进。`line` 超出时按末行计算。
    fn state_at(&mut self, text: &impl Lines, line: usize, budget: usize) -> Option<LineState> {
        let Cache::Dfa(cache) = &mut self.cache else {
            return None;
        };
        let target = line.min(text.line_count() - 1);
        let start = cache.states.len() - 1;
        let end = start + target.saturating_sub(start).min(budget);

        if end > start {
            let (language, states) = (self.language, &mut cache.states);

            text.visit_short_lines(start, MAX_LINE_BYTES, |index, _, content| {
                if index >= end {
                    return ControlFlow::Break(());
                }

                let state = states[states.len() - 1];
                states.push(content.map_or(state, |line| scan(language, line, state)));
                ControlFlow::Continue(())
            });
        }

        cache.states.get(target).copied()
    }

    /// 返回切换注释时处理的选区和注释所用的语言（选区第一行所在那段代码的语言）。
    ///
    /// Astro frontmatter 两端的 `---` 分隔行不参与：选区从开头的分隔行开始时从下一行算起，从
    /// frontmatter 中开始时到结束的分隔行之前为止。分隔行注释后 frontmatter 不再闭合，之后的
    /// 模板会被当作 TypeScript。选区只含分隔行时选区为 `None`。
    pub fn comment_scope(
        &self,
        text: &impl Lines,
        sel: Selection,
        budget: usize,
    ) -> (Option<Selection>, &'static Language) {
        let language = self.language();
        let (first, last) = winc_core::edit::selected_lines(text, sel);
        if let Cache::Limn(cache) = &self.cache
            && limn_tokens::markup::embeds(language)
        {
            if language.first_line
                && let Some((start, end)) =
                    limn_tokens::markup::frontmatter(text, first, last, budget)
            {
                let code = by_id("typescript").unwrap_or(language);
                return (
                    end.map(|end| {
                        if start == first && end == last {
                            sel
                        } else {
                            Selection::new(text.line_start(start), text.line_end(end))
                        }
                    }),
                    code,
                );
            }
            let code = cache
                .comment_language(language, first)
                .unwrap_or_else(|| limn_tokens::markup::language_at(language, text, first, budget));
            return (Some(sel), code);
        }
        let code = self
            .peek_state(text, first, budget)
            .and_then(LineState::embedded_language)
            .unwrap_or(language);
        (Some(sel), code)
    }

    /// 推算内置规则的行首状态而不写入缓存。超过 `budget` 行时返回 `None`。
    fn peek_state(&self, text: &impl Lines, line: usize, budget: usize) -> Option<LineState> {
        let Cache::Dfa(cache) = &self.cache else {
            return None;
        };
        let target = line.min(text.line_count().saturating_sub(1));
        if let Some(state) = self.known_state(target) {
            return Some(state);
        }
        let start = cache.states.len() - 1;
        if target.saturating_sub(start) > budget {
            return None;
        }
        let mut state = cache.states[start];
        text.visit_short_lines(start, MAX_LINE_BYTES, |index, _, content| {
            if index >= target {
                return ControlFlow::Break(());
            }
            state = content.map_or(state, |line| scan(self.language, line, state));
            ControlFlow::Continue(())
        });
        Some(state)
    }

    /// 返回第 `line` 行行首的状态，从 `line` 之前 `lookback` 行处开始推算。
    ///
    /// 推算起点是第 0 行时按 [`Language::start_state`]（通常是 `Normal`）开始，否则按
    /// `Normal` 开始。
    ///
    /// 查看大文件末尾时无需从文件开头扫描；代价是跨度超过 `lookback` 行的块注释和多行
    /// 字符串可能着色错误。
    ///
    /// 推算出的一段状态保留在 `near` 中，`line` 落在其中时直接返回，否则从该段末尾继续推算。
    fn state_near(&mut self, text: &impl Lines, line: usize, lookback: usize) -> LineState {
        let Cache::Dfa(cache) = &mut self.cache else {
            return LineState::Normal;
        };
        let end = cache.near_from + cache.near.len();
        if cache.near.is_empty() || line < cache.near_from || line > end + lookback {
            cache.near_from = line.saturating_sub(lookback);
            cache.tokens.get_mut().invalidate(0);
            cache.near = vec![if cache.near_from == 0 {
                self.language.start_state()
            } else {
                LineState::Normal
            }];
        }
        let (language, near) = (self.language, &mut cache.near);
        let from = cache.near_from;
        if line >= from + near.len() {
            text.visit_short_lines(
                from + near.len() - 1,
                MAX_LINE_BYTES,
                |index, _, content| {
                    if index >= line {
                        return ControlFlow::Break(());
                    }
                    let state = near[near.len() - 1];
                    near.push(content.map_or(state, |line| scan(language, line, state)));
                    ControlFlow::Continue(())
                },
            );
        }
        near.get(line - from).copied().unwrap_or(LineState::Normal)
    }
}

/// 推算 `language` 中行首状态为 `state` 的一行 `line` 之后，下一行行首的状态（位于注释、字符串
/// 中等）；高亮以外，大纲识别符号时也据此跳过注释和多行字符串。
///
/// 超过 `MAX_LINE_CHARS` 个字符的行不分析，直接返回 `state`，避免截断位置落在字符串或块注释
/// 中间时后续整个文件都按字符串着色。
pub fn scan(language: &Language, line: &str, state: LineState) -> LineState {
    if line.len() > MAX_LINE_CHARS && line.chars().nth(MAX_LINE_CHARS).is_some() {
        return state;
    }
    lexer::scan_line(language, line, state)
}

impl DfaCache {
    fn invalidate_states(&mut self, line: usize) {
        self.states.truncate(line + 1);
        match line.checked_sub(self.near_from) {
            Some(kept) => self.near.truncate(kept + 1),
            None => self.near.clear(),
        }
    }
}

#[cfg(test)]
mod tests;
