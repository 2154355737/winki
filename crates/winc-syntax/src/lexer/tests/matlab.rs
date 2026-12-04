//! MATLAB 的词法测试：转置与字符数组、块注释、函数声明和虚数单位。

use super::*;
use crate::lang::by_id;

/// 按 MATLAB 切分一行（MATLAB 没有对应的文件名，按语言标识查找）。
fn lex_matlab(
    line: &str,
    state: impl Into<FollowingLine>,
) -> (Vec<(String, TokenKind)>, FollowingLine) {
    lex_as(by_id("matlab").unwrap(), line, state)
}

/// 一行中按字符串着色的文字，相邻的合并为一段。
fn strings(line: &str) -> Vec<String> {
    let (tokens, _) = lex_matlab(line, LineState::Normal);
    let mut out: Vec<String> = Vec::new();
    let mut last = false;
    for (text, kind) in tokens {
        let string = kind == TokenKind::String;
        match out.last_mut() {
            Some(prev) if string && last => prev.push_str(&text),
            _ if string => out.push(text),
            _ => {}
        }
        last = string;
    }
    out
}

/// 紧接在名字、右括号或另一个转置之后的 `'` 是转置，其余位置开始字符数组；`''` 是字面的引号。
#[test]
fn matlab_quotes_are_transposes_after_values() {
    assert!(strings("x = a' + b.' * c(1)'';").is_empty());
    assert_eq!(strings("disp('hi')"), ["'hi'"]);
    assert_eq!(strings("s = 'it''s';"), ["'it''s'"]);
    assert_eq!(strings("t = [a 'b'];"), ["'b'"]);
    assert_eq!(strings(r#"u = "say ""hi""";"#), [r#""say ""hi""""#]);
}

/// 独占一行的 `%{`、`%}` 包住块注释，同行有其他文字时只是行注释。
#[test]
fn matlab_block_comments_span_lines() {
    let mut state = FollowingLine::from(LineState::Normal);
    let mut lines = Vec::new();
    for line in [
        "  %{",
        "x = 'a'",
        "  %}",
        "y = 2 % note",
        "%{ not a block",
        "z = 3",
    ] {
        let (tokens, next) = lex_matlab(line, state);
        lines.push(tokens);
        state = next;
    }
    for (line, delimiter) in [(0, "%{"), (2, "%}")] {
        let [(text, TokenKind::Comment)] = lines[line].as_slice() else {
            panic!("{:?}", lines[line]);
        };
        assert_eq!(text.trim_start(), delimiter);
    }
    assert_eq!(lines[1], [("x = 'a'".into(), TokenKind::Comment)]);
    assert_eq!(
        lines[3],
        [
            ("2".into(), TokenKind::Number),
            ("% note".into(), TokenKind::Comment)
        ]
    );
    assert_eq!(lines[4], [("%{ not a block".into(), TokenKind::Comment)]);
    assert_eq!(lines[5], [("3".into(), TokenKind::Number)]);
}

/// 函数声明中的函数名着色。循环变量 `i` 和 `j` 保持普通文字。
#[test]
fn matlab_function_names_and_loop_variables() {
    let (tokens, _) = lex_matlab("function [a, b] = swap(x, y)", LineState::Normal);
    assert!(tokens.contains(&("swap".into(), TokenKind::Function)));
    let (tokens, _) = lex_matlab("for i = 1:n, x(i) = j; end", LineState::Normal);
    assert!(tokens.contains(&("for".into(), TokenKind::Keyword)));
    // 普通名字不着色，不产生 token。
    assert!(!tokens.iter().any(|(t, _)| t == "i" || t == "j"));
}
