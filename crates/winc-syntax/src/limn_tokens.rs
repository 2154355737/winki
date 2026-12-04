//! 转换 limn 的连续词法范围，保留正则字面量的范围供编辑功能使用。

use std::ops::Range;

use limn::TokenKind as L;

use crate::{Language, TokenKind, limn_cache::clip_to_chars};

mod jsx;
mod makefile;
pub(crate) mod markup;

/// 正则字面量的内容及其定界符。
pub(crate) const REGEX: u8 = 1;
/// 该范围的括号不参与代码配对。
pub(crate) const NO_BRACKETS: u8 = 2;

pub(crate) fn each(
    language: &Language,
    source: &str,
    first: usize,
    mut emit: impl FnMut(Range<usize>, Option<TokenKind>, u8) -> bool,
) {
    let grammar = language.limn.expect("缺少词法规则")();
    let regex_flags: &[u8] = match grammar.name() {
        "js" | "jsx" | "ts" | "tsx" | "html" | "astro" | "vue" | "svelte" => b"dgimsuvy",
        "rb" => b"imxouesn",
        _ => b"",
    };
    if language.id == "makefile" {
        makefile::each(source, grammar, first, emit);
        return;
    }
    let verilog = language.id == "verilog";
    let markup = matches!(language.id, "html" | "astro" | "vue" | "svelte" | "xml");
    let types = language.capitalized_types || markup;
    if regex_flags.is_empty() && !(verilog || types) {
        each_span(source, grammar, first, |span, raw| {
            let kind = match raw {
                L::String | L::Variable
                    if language.id == "sql" && source[span.clone()].starts_with(['"', '`']) =>
                {
                    Some(TokenKind::Property)
                }
                L::Variable => variable(language, source, &span),
                _ => color(raw),
            };
            emit(span, kind, if kind.is_some() { NO_BRACKETS } else { 0 })
        });
        return;
    }
    let mut in_regex = false;
    let mut flags_start = usize::MAX;
    let mut through = 0;
    let mut jsx = matches!(grammar.name(), "jsx" | "tsx").then(jsx::Jsx::default);
    let mut markup = markup.then(markup::State::default);
    // 前置标点用于确定 JSX 层级和标记区域。
    let first_span = if jsx.is_some() || markup.is_some() {
        0
    } else {
        first
    };
    let mut emit = |span: Range<usize>, kind, flags| span.end <= first || emit(span, kind, flags);
    each_span(source, grammar, first_span, |mut span, kind| {
        span.start = span.start.max(through);
        if span.is_empty() {
            return true;
        }
        // 正则字面量不跨行，遇到换行即恢复为代码。
        if in_regex && memchr::memchr(b'\n', &source.as_bytes()[span.clone()]).is_some() {
            in_regex = false;
        }
        let tint = if kind == L::Variable {
            let prefix = &source[..span.start];
            if jsx.as_ref().is_some_and(jsx::Jsx::in_tag)
                && (prefix.ends_with('<') || prefix.ends_with("</"))
            {
                Some(TokenKind::Variable)
            } else {
                variable(language, source, &span)
            }
        } else if let Some(markup) = &mut markup {
            markup.color(language, source, &span, kind)
        } else {
            color(kind)
        };
        if span.start == flags_start && kind == L::Keyword {
            let count = source.as_bytes()[span.clone()]
                .iter()
                .take_while(|byte| regex_flags.contains(byte))
                .count();
            if count != 0 {
                let end = span.start + count;
                if !emit(span.start..end, tint, REGEX | NO_BRACKETS) {
                    return false;
                }
                span.start = end;
                if span.is_empty() {
                    return true;
                }
            }
        }
        if verilog && kind == L::Number {
            span.end = time_literal_end(source.as_bytes(), &span);
            through = span.end;
        }

        if !regex_flags.is_empty() && kind == L::Punctuation {
            // 普通除号属于运算符。JSX 标签中的斜线与尖括号同属一个标点范围。
            let bytes = &source.as_bytes()[span.clone()];
            let mut start = span.start;
            for i in memchr::memchr_iter(b'/', bytes) {
                if !in_regex
                    && (i.checked_sub(1).is_some_and(|before| bytes[before] == b'<')
                        || bytes.get(i + 1) == Some(&b'>'))
                {
                    continue;
                }
                let slash = span.start + i;
                let (end, flags) = if in_regex {
                    flags_start = slash + 1;
                    (slash + 1, REGEX | NO_BRACKETS)
                } else {
                    (slash, 0)
                };
                if !in_regex && let Some(jsx) = &mut jsx {
                    jsx.punctuation(source.as_bytes(), start..end);
                }
                if start < end && !emit(start..end, None, flags) {
                    return false;
                }
                start = end;
                in_regex = !in_regex;
            }
            if !in_regex && let Some(jsx) = &mut jsx {
                jsx.punctuation(source.as_bytes(), start..span.end);
            }
            return start == span.end
                || emit(
                    start..span.end,
                    None,
                    if in_regex { REGEX | NO_BRACKETS } else { 0 },
                );
        }
        if in_regex {
            return emit(span, tint, REGEX | NO_BRACKETS);
        }
        if kind == L::Operator
            && let Some(jsx) = &mut jsx
        {
            jsx.operator(&source.as_bytes()[span.clone()]);
        }
        if matches!(kind, L::Plain | L::Variable) {
            if kind == L::Plain && jsx.as_ref().is_some_and(jsx::Jsx::in_text) {
                return emit(span, None, NO_BRACKETS);
            }
            if (language.capitalized_types || markup.as_ref().is_some_and(markup::State::in_script))
                && span.end > first
            {
                return capitalized(source, span, tint, &mut emit);
            }
        }
        emit(span, tint, if tint.is_some() { NO_BRACKETS } else { 0 })
    });
}

fn each_span(
    source: &str,
    grammar: &limn::Grammar,
    first: usize,
    mut emit: impl FnMut(Range<usize>, L) -> bool,
) {
    limn::each_token_while(source, Some(grammar), registry(grammar), |token| {
        let (start, end) = token.span();
        end <= first || clip_to_chars(source, start, end).is_none_or(|span| emit(span, token.kind))
    });
}

/// 按名称查找嵌入区域的词法规则。
fn registry(grammar: &limn::Grammar) -> Option<&'static limn::Registry> {
    matches!(grammar.name(), "html" | "astro" | "vue" | "svelte" | "php").then(limn::lang::all)
}

/// 按字节找出完整的类型标识符，保留其余文字原有的着色。
fn capitalized(
    source: &str,
    span: Range<usize>,
    tint: Option<TokenKind>,
    emit: &mut impl FnMut(Range<usize>, Option<TokenKind>, u8) -> bool,
) -> bool {
    let is_word =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'@') || !b.is_ascii();
    let bytes = source.as_bytes();
    let mut plain = span.start;
    let mut i = plain;
    while i < span.end {
        if !is_word(bytes[i]) {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < span.end && is_word(bytes[i]) {
            i += 1;
        }
        let word = &bytes[start..i];
        let eligible = match word[0] {
            b'A'..=b'Z' => {
                word.iter().any(u8::is_ascii_lowercase)
                    || (!word.is_ascii() && crate::lexer::capitalized(&source[start..i]))
            }
            0x80..=0xff => crate::lexer::capitalized(&source[start..i]),
            _ => false,
        };
        if eligible
            && !(start > 0 && is_word(bytes[start - 1]))
            && !bytes.get(i).is_some_and(|&b| is_word(b))
        {
            if (plain < start && !emit(plain..start, tint, 0))
                || !emit(start..i, Some(TokenKind::Type), 0)
            {
                return false;
            }
            plain = i;
        }
    }
    plain == span.end || emit(plain..span.end, tint, 0)
}

/// 将紧跟十进制数的 `SystemVerilog` 时间单位并入数字范围。
fn time_literal_end(source: &[u8], span: &Range<usize>) -> usize {
    let rest = &source[span.end..];
    let width = match rest {
        [b'm' | b'u' | b'n' | b'p' | b'f', b's', ..] => 2,
        [b's', ..] => 1,
        _ => return span.end,
    };
    if rest
        .get(width)
        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        || !source[span.clone()]
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'_'))
    {
        return span.end;
    }
    span.end + width
}

/// 只给有词法标记的变量和专用语法中的变量着色。
fn variable(language: &Language, source: &str, span: &Range<usize>) -> Option<TokenKind> {
    let token = &source[span.clone()];
    let prefix = &source[..span.start];
    if language.id == "julia" && token.starts_with('@') {
        return Some(TokenKind::Decorator);
    }
    (token.starts_with(['$', '@', '%', '&', '*'])
        || language.id == "rust" && prefix.ends_with("#[")
        || language.id == "batch" && token.starts_with('!')
        || matches!(
            language.id,
            "dockerfile" | "nix" | "php" | "shell" | "typst"
        ))
    .then_some(TokenKind::Variable)
}

fn color(kind: L) -> Option<TokenKind> {
    Some(match kind {
        L::Plain | L::Operator | L::Punctuation => return None,
        L::Keyword => TokenKind::Keyword,
        L::Type => TokenKind::Type,
        L::Constant => TokenKind::Builtin,
        L::Number => TokenKind::Number,
        L::String => TokenKind::String,
        L::Escape => TokenKind::Escape,
        L::Comment => TokenKind::Comment,
        L::Func => TokenKind::Function,
        L::Variable => TokenKind::Variable,
        L::Property => TokenKind::Property,
        L::Section => TokenKind::Heading,
        L::Inserted => TokenKind::Inserted,
        L::Deleted | L::Error => TokenKind::Deleted,
    })
}
