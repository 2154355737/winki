//! 文档高亮的失效、回看范围与嵌入区域。

use ropey::Rope;

use super::*;

#[test]
fn capitalized_plain_identifiers_keep_their_type_color() {
    for (path, source, expected) in [
        (
            "a.rs",
            "let value: HashMap<Shape> = Build();",
            &[
                ("HashMap", Some(TokenKind::Type)),
                ("Shape", Some(TokenKind::Type)),
                ("Build", Some(TokenKind::Function)),
            ][..],
        ),
        (
            "a.html",
            "<script>const x = /Error/; const result = Promise;</script>",
            &[
                ("Error", Some(TokenKind::String)),
                ("Promise", Some(TokenKind::Type)),
            ][..],
        ),
        ("a.go", "var x Shape", &[("Shape", None)][..]),
    ] {
        let row = &highlight_block(detect(path), source)[0];
        for (name, kind) in expected {
            let start = source.find(name).expect("词存在");
            let token = row
                .iter()
                .find(|token| (token.start..token.end).contains(&start));
            assert_eq!(token.map(|token| token.kind), *kind, "{path}: {name}");
        }
    }
}

#[test]
fn limn_cache_matches_fresh_scan_after_edits() {
    let language = detect("a.rs");
    let mut source = Rope::from_str("fn main() {\r\n\tlet 名字 = 1;\r\n\tlet y = 2;\r\n}\r\n");
    let mut highlighter = Highlighter::new(language);
    let check = |source: &Rope, highlighter: &mut Highlighter| {
        let fresh = highlight_block(highlighter.language(), &source.to_string());
        highlighter.prepare(source, source.len_lines() - 1, 0);
        let mut tokens = Vec::new();
        for (line, expected) in fresh.iter().enumerate() {
            assert!(highlighter.known_tokens(source, line, &mut tokens));
            assert_eq!(&tokens, expected, "第 {line} 行");
        }
    };
    check(&source, &mut highlighter);
    let open = source.line_to_char(1) + 1;
    source.insert(open, "/* ");
    highlighter.invalidate_from(1);
    check(&source, &mut highlighter);
    assert_eq!(highlighter.known_quoted(2), Some(true));
    let close = source.line_to_char(2) + 1;
    source.insert(close, "*/ ");
    highlighter.invalidate_from(2);
    check(&source, &mut highlighter);
    assert_eq!(highlighter.known_quoted(2), Some(true));
    assert_eq!(highlighter.known_quoted(3), Some(false));
    assert!(
        highlight_block(language, &source.to_string())[2].contains(&Token {
            start: 4,
            end: 7,
            kind: TokenKind::Keyword,
        })
    );

    for (path, prefix, closing) in [
        ("a.rb", "%w#first\nsecond\nthird\n", "#\n"),
        ("a.ex", "~s|first\\\nsecond\\\nthird\\\n", "|\n"),
        (
            "a.rs",
            "let value = build::</*\nfirst\nsecond\n",
            "*/Type>();\n",
        ),
        (
            "a.js",
            "const func = (\n  first,\n  second\n",
            ") => first;\n",
        ),
    ] {
        let language = detect(path);
        let prefix = match path {
            "a.rb" => format!("{prefix}{}", "more\n".repeat(300)),
            "a.ex" => format!("{prefix}{}", "more\\\n".repeat(300)),
            _ => prefix.to_owned(),
        };
        let mut source = Rope::from_str(&prefix);
        let mut highlighter = Highlighter::new(language);
        let mut before = Vec::new();
        highlighter.tokens(&source, 0, 0, &mut before);
        let line = source.len_lines() - 1;
        source.insert(source.len_chars(), closing);
        highlighter.invalidate_from(line);
        let expected = highlight_block(language, &source.to_string());
        assert_ne!(before, expected[0], "{path}");
        check(&source, &mut highlighter);
    }
}

#[test]
fn limn_large_window_reuses_nearby_lines() {
    let mut input = "let value = 123;\n".repeat(40_000);
    input.push_str("/* 注释\r\n\t第二行\r\n*/\nlet number = 4;\n");
    let source = Rope::from_str(&input);
    let mut highlighter = Highlighter::new(detect("a.rs"));
    highlighter.prepare(&source, 40_001, 0);
    assert_eq!(highlighter.known_quoted(40_001), Some(true));
    assert_eq!(highlighter.known_quoted(40_003), Some(false));
    assert_eq!(highlighter.known_quoted(0), None);
    let mut tokens = Vec::new();
    assert!(highlighter.known_tokens(&source, 40_003, &mut tokens));
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Number));
}

#[test]
fn embedded_limn_region_carries_comments_across_lines() {
    let text = Rope::from_str("<style>.a { /* 注\r\n\t释 */ color: red; }</style><p>\n");
    let mut highlighter = Highlighter::new(detect("a.html"));
    assert!(highlighter.prepare(&text, 1, 10));
    let mut tokens = Vec::new();
    assert!(highlighter.known_tokens(&text, 1, &mut tokens));
    assert!(
        tokens.contains(&Token {
            start: 0,
            end: 5,
            kind: TokenKind::Comment,
        }),
        "{tokens:?}"
    );
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Property));
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Tag));
    assert_eq!(
        highlighter
            .known_state(1)
            .and_then(LineState::embedded_language)
            .map(|l| l.id),
        Some("css")
    );
}

/// Astro 从文件第一行开始识别 frontmatter，关闭后的模板行恢复普通状态。
#[test]
fn astro_frontmatter_states() {
    let text = Rope::from_str("---\nconst a = 1;\n---\n<p>{a}</p>\n");
    let mut highlighter = Highlighter::new(detect("a.astro"));

    assert_eq!(highlighter.known_state(0), Some(LineState::Start));
    for line in [1, 2] {
        let state = highlighter.state_at(&text, line, 10);
        let language = state.and_then(|s| s.embedded_language()).map(|l| l.id);
        assert_eq!(language, Some("typescript"), "line {line}");
    }
    assert_eq!(highlighter.state_at(&text, 3, 10), Some(LineState::Normal));
}
