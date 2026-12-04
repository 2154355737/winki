//! Astro 的词法测试：文件开头 `---` 之间的 TypeScript frontmatter，以及之后的 HTML 模板。

use super::*;

/// Astro 的文件开头 `---` 之间按 TypeScript 着色，之后的模板按 HTML；关闭后的 `---` 不再
/// 开始 frontmatter。
#[test]
fn astro_frontmatter_and_template() {
    let (tokens, next) = lex("a.astro", "---", LineState::Start);
    assert_eq!(tokens, vec![("---".into(), TokenKind::Decorator)]);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));

    let source = "---\nimport Layout from './Layout.astro';\n---\n";
    let highlighted = crate::highlight_block(detect("a.astro"), source);
    assert!(
        highlighted[1]
            .iter()
            .any(|t| t.kind == TokenKind::Keyword && t.start == 0)
    );
    assert!(highlighted[1].iter().any(|t| t.kind == TokenKind::String));

    let (tokens, next) = lex("a.astro", "---", next);
    assert_eq!(tokens, vec![("---".into(), TokenKind::Decorator)]);
    assert_eq!(next, LineState::Normal);

    // 模板沿用 HTML 的标签、属性与内嵌脚本。
    let (tokens, next) = lex("a.astro", "<h1 class=\"title\">{title}</h1>", next);
    assert_eq!(tokens[0], ("h1".into(), TokenKind::Tag));
    assert!(tokens.contains(&("class".into(), TokenKind::Attribute)));
    assert_eq!(next, LineState::Normal);

    let (tokens, next) = lex("a.astro", "---", next);
    assert!(tokens.is_empty());
    assert_eq!(next, LineState::Normal);

    let (_, next) = lex("a.astro", "<script>", next);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));

    let source = "---\n/* note\nstill note */\nconst s = `a\nb`;\nlet x = 1;\n---";
    let highlighted = crate::highlight_block(detect("a.astro"), source);
    assert_eq!(highlighted[1][0].kind, TokenKind::Comment);
    assert_eq!(highlighted[2][0].kind, TokenKind::Comment);
    assert_eq!(highlighted[3][0].kind, TokenKind::Keyword);
    assert_eq!(highlighted[4][0].kind, TokenKind::String);
    assert_eq!(highlighted[5][0].kind, TokenKind::Keyword);
}

/// 首行不是 `---` 时没有 frontmatter；只有第一行的 `---` 才算开始，普通行传入 `Normal`
/// 不会开始 frontmatter。
#[test]
fn astro_frontmatter_starts_only_at_the_first_line() {
    let (tokens, next) = lex("a.astro", "<p>Hello</p>", LineState::Start);
    assert_eq!(tokens[0], ("p".into(), TokenKind::Tag));
    assert_eq!(next, LineState::Normal);

    let (tokens, next) = lex("a.astro", "---", LineState::Normal);
    assert!(tokens.is_empty());
    assert_eq!(next, LineState::Normal);

    // 分隔线可以带行尾空白。
    let (_, next) = lex("a.astro", "---  ", LineState::Start);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));
}

/// 独占一行的分隔符结束 frontmatter，无论内层规则处于何种状态。
#[test]
fn astro_fence_closes_frontmatter_inside_a_literal() {
    for body in ["const md = `", "/* note"] {
        let (_, next) = lex("a.astro", "---", LineState::Start);
        let (_, next) = lex("a.astro", body, next);
        let (_, next) = lex("a.astro", "----", next);
        assert!(next.in_frontmatter());
        let (tokens, next) = lex("a.astro", "---", next);
        assert_eq!(tokens, vec![("---".into(), TokenKind::Decorator)]);
        assert_eq!(next, LineState::Normal);
    }
}
