//! 内置词法表的加载测试。

use super::index;
use crate::{Highlighter, LineState, TokenKind, lang};
use ropey::Rope;

#[test]
fn every_compiled_language_loads() {
    for i in 0..index().len() {
        assert!(
            super::available(i as u8),
            "compiled language {i} does not load"
        );
    }
}

#[test]
fn latex_cjk_punctuation_before_math() {
    let line = r"可充电 $\mathrm{Ni\text{-}Fe}$、$\mathrm{Ni\text{-}Zn}$、仿生";
    let text = Rope::from_str(&format!("{line}\n"));
    let latex = lang::by_id("latex").unwrap();
    let mut highlighter = Highlighter::new(latex);
    assert!(highlighter.prepare(&text, 1, usize::MAX));
    let mut tokens = Vec::new();
    highlighter.tokens(&text, 0, usize::MAX, &mut tokens);
    let strings: Vec<String> = tokens
        .into_iter()
        .filter(|token| token.kind == TokenKind::String)
        .map(|token| {
            line.chars()
                .skip(token.start)
                .take(token.end - token.start)
                .collect()
        })
        .collect();
    assert_eq!(highlighter.known_state(1), Some(LineState::Normal));
    assert_eq!(
        strings,
        [r"$\mathrm{Ni\text{-}Fe}$", r"$\mathrm{Ni\text{-}Zn}$"]
    );
}
