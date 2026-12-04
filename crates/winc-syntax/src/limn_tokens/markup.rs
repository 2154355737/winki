//! 从标记词法范围确定嵌入代码的注释写法。

use std::borrow::Cow;
use std::ops::{ControlFlow, Range};

use limn::TokenKind as L;

use winc_core::text::{Lines, MAX_LINE_BYTES};

use crate::{Language, TokenKind, by_id};

/// 标记文档中嵌入的代码类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Embedded {
    Script,
    Style,
}

/// 转换标记范围时跨行保留的状态：是否在标签内、标签将开始的嵌入区域和当前所在的嵌入区域。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct State {
    tag: bool,
    pending: Option<Embedded>,
    embedded: Option<Embedded>,
}

impl State {
    pub(super) fn in_script(self) -> bool {
        self.embedded == Some(Embedded::Script)
    }

    pub(super) fn comment_language(self, host: &'static Language) -> &'static Language {
        match self.embedded {
            Some(Embedded::Script) => by_id("typescript"),
            Some(Embedded::Style) => by_id("css"),
            None => None,
        }
        .unwrap_or(host)
    }

    pub(super) fn color(
        &mut self,
        language: &Language,
        source: &str,
        span: &Range<usize>,
        raw: L,
    ) -> Option<TokenKind> {
        let token = &source[span.clone()];
        let prefix = &source[..span.start];
        if matches!(raw, L::Keyword | L::Type) && (prefix.ends_with('<') || prefix.ends_with("</"))
        {
            let kind = if embeds(language) && token.eq_ignore_ascii_case("script") {
                Some(Embedded::Script)
            } else if embeds(language) && token.eq_ignore_ascii_case("style") {
                Some(Embedded::Style)
            } else {
                None
            };
            let closes = prefix.ends_with("</");
            if self.embedded.is_none() || (closes && kind == self.embedded) {
                self.tag = true;
                if closes {
                    self.embedded = None;
                } else {
                    self.pending = kind;
                }
                return Some(TokenKind::Tag);
            }
        }
        if self.tag
            && raw == L::Punctuation
            && let Some(end) = token.find('>')
        {
            self.tag = false;
            if let Some(kind) = self.pending.take()
                && source.as_bytes().get((span.start + end).wrapping_sub(1)) != Some(&b'/')
            {
                self.embedded = Some(kind);
            }
        }
        if self.tag && matches!(raw, L::Property | L::Keyword) {
            return Some(TokenKind::Attribute);
        }
        super::color(raw)
    }
}

/// 该语言的文档是否含有按其他语言注释的嵌入代码。
pub(crate) fn embeds(language: &Language) -> bool {
    matches!(language.id, "html" | "astro" | "vue" | "svelte")
}

/// 从文档起点分析到该行，返回该行所在嵌入区域的语言。超过 `budget` 行时返回宿主语言。
pub(crate) fn language_at(
    language: &'static Language,
    text: &impl Lines,
    line: usize,
    budget: usize,
) -> &'static Language {
    if line == 0 || line > budget {
        return language;
    }

    let mut source = String::new();
    let mut target = 0;
    text.visit_short_lines(0, MAX_LINE_BYTES, |index, _, content| {
        if index == line {
            target = source.len();
        }
        source.push_str(content.unwrap_or_default());
        source.push('\n');
        if index == line {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });

    let mut state = State::default();
    let grammar = language.limn.expect("缺少词法规则")();
    limn::each_token_while(&source, Some(grammar), super::registry(language), |token| {
        let (start, end) = token.span();
        if start >= target {
            return false;
        }
        if let Some(span) = crate::limn_cache::clip_to_chars(&source, start, end.min(target)) {
            state.color(language, &source, &span, token.kind);
        }
        true
    });
    state.comment_language(language)
}

/// 选中各行落在开头的 frontmatter 中时，返回其中的首行和末行。分隔行不计入，没有内容行时末行为空。
pub(crate) fn frontmatter(
    text: &impl Lines,
    first: usize,
    last: usize,
    budget: usize,
) -> Option<(usize, Option<usize>)> {
    let open = text.line_prefix(0, MAX_LINE_BYTES);
    if Cow::from(open.slice()).trim_ascii_end() != "---" || first > budget {
        return None;
    }
    let first = first.max(1);
    let mut close = None;
    text.visit_short_lines(1, MAX_LINE_BYTES, |line, _, content| {
        if line > last.max(first) {
            return ControlFlow::Break(());
        }
        if content.is_some_and(|line| line.trim_ascii_end() == "---") {
            close = Some(line);
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    if close.is_some_and(|line| line < first) {
        return None;
    }
    let last = close.map_or(last, |line| last.min(line - 1));
    Some((first, (first <= last).then_some(last)))
}
