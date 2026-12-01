//! 补全说明卡片内容的测试。

use winc_lsp::{Markup, MarkupKind};

use super::*;

#[test]
fn doc_lines_put_the_signature_above_the_documentation() {
    let markdown = Markup {
        kind: MarkupKind::Markdown,
        value: "Appends an **element**.\n\n```rust\nv.push(1);\n```".to_owned(),
    };
    let lines = doc_lines(Some("  fn push(&mut self, value: T)\n"), Some(&markdown));
    assert_eq!(
        lines,
        vec![
            HoverLine::code("fn push(&mut self, value: T)".to_owned(), None, true),
            HoverLine::rule(),
            HoverLine::text("Appends an element.".to_owned()),
            HoverLine::code("v.push(1);".to_owned(), Some("rust".to_owned()), true),
        ]
    );
}

#[test]
fn doc_lines_keep_plain_text_and_skip_missing_parts() {
    let plain = Markup {
        kind: MarkupKind::PlainText,
        value: "Returns the length.".to_owned(),
    };
    assert_eq!(
        doc_lines(None, Some(&plain)),
        vec![HoverLine::text("Returns the length.".to_owned())]
    );
    assert_eq!(
        doc_lines(Some("usize"), None),
        vec![HoverLine::code("usize".to_owned(), None, true)]
    );
    assert!(doc_lines(Some("  "), None).is_empty());
}
