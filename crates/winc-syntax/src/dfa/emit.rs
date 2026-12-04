//! 将编译规则输出的字节范围转换成行内字符范围。

use super::{KINDS, Raw, Token, TokenKind};

/// 把字节范围的 token 换成字符偏移的 [`Token`]，合并同一字面量中相邻的段，丢弃普通文本。
pub(super) fn emit(line: &str, raw: &[Raw], tokens: &mut Vec<Token>) {
    tokens.clear();
    if line.is_ascii() {
        emit_tokens(raw, tokens, |b| b as usize);
        return;
    }
    // token 的边界按位置递增，从上一个边界起数到下一个边界之间的字符（不计 UTF-8 后续字节）。
    let bytes = line.as_bytes();
    let (mut byte, mut chars) = (0, 0);
    emit_tokens(raw, tokens, |b| {
        let b = b as usize;
        if b >= byte {
            chars += bytes[byte..b].iter().filter(|&&c| c & 0xC0 != 0x80).count();
        } else {
            chars -= bytes[b..byte].iter().filter(|&&c| c & 0xC0 != 0x80).count();
        }
        byte = b;
        chars
    });
}

/// 按 `at` 换算位置，写出合并后的 token。
fn emit_tokens(raw: &[Raw], tokens: &mut Vec<Token>, mut at: impl FnMut(u32) -> usize) {
    let mut group = u32::MAX;
    for t in raw {
        let Some(Some(kind)) = KINDS.get(usize::from(t.kind)).map(|k| k.1) else {
            continue;
        };
        if kind == TokenKind::Text {
            continue;
        }
        let (start, end) = (at(t.start), at(t.end));
        // 相邻的字符串段与注释段合成一个 token。其他类别只合并同一组中的段（`${PATH}`），
        // 相邻的转义序列逐个保留。
        let joins = matches!(kind, TokenKind::String | TokenKind::Comment)
            || (kind != TokenKind::Escape && t.group != u32::MAX && group == t.group);
        match tokens.last_mut() {
            Some(last) if joins && last.kind == kind && last.end == start => last.end = end,
            _ => tokens.push(Token { start, end, kind }),
        }
        group = t.group;
    }
}
