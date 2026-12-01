//! 诊断卡片收集诊断的测试。

use winc_lsp::{DiagnosticTags, Position, PositionEncoding, Range as LspRange, SyncKind};

use super::*;

/// 返回第 0 行 `start..end` 列、级别为 `severity` 的诊断。
fn item(start: usize, end: usize, severity: Option<Severity>, message: &str) -> Diagnostic {
    let at = |character| Position { line: 0, character };
    Diagnostic {
        range: LspRange {
            start: at(start),
            end: at(end),
        },
        severity,
        message: message.into(),
        source: None,
        code: None,
        tags: DiagnosticTags::default(),
    }
}

/// 返回带有 `items` 诊断的已接入文档。
fn document(items: Vec<Diagnostic>) -> Document {
    let mut doc = Document::from_text(DocumentId(1), "let value = other;\nnext\n");
    doc.path = Some(std::env::current_dir().unwrap().join("card.rs"));
    doc.attach_lsp(PositionEncoding::Utf16, SyncKind::None)
        .unwrap();
    assert!(doc.set_lsp_diagnostics(doc.revision, items));
    doc
}

/// 卡片按级别从重到轻排列，同级保持起点顺序；下划线只收集与它重叠的诊断，圆点收集整行。
#[test]
fn cards_sort_by_severity_and_follow_the_span() {
    let doc = document(vec![
        item(0, 3, Some(Severity::Hint), "hint"),
        item(4, 9, None, "unlabelled"),
        item(4, 9, Some(Severity::Information), "info"),
        item(6, 8, Some(Severity::Error), "error"),
        item(12, 17, Some(Severity::Warning), "elsewhere"),
    ]);
    let messages = |card: &DiagnosticCard| {
        let list: Vec<_> = card.entries.iter().map(|e| e.message.clone()).collect();
        list
    };
    let card = DiagnosticCard::collect(&doc, 0, Some(4..9)).unwrap();
    assert_eq!(messages(&card), ["error", "unlabelled", "info"]);
    assert_eq!(card.at, 6);
    assert_eq!(card.hidden, 0);
    let card = DiagnosticCard::collect(&doc, 0, None).unwrap();
    assert_eq!(card.entries.len(), CARD_ENTRIES);
    assert_eq!(card.hidden, 1);
    assert_eq!(card.entries[0].message, "error");
    assert_eq!(card.entries.last().unwrap().message, "info");
    assert!(DiagnosticCard::collect(&doc, 1, None).is_none());
}

/// 来源与编号写作 `来源(编号)`，只有其一时单独写出；说明去掉末尾空白并限制长度。
#[test]
fn entries_combine_source_and_code() {
    let mut full = item(0, 3, Some(Severity::Error), "cannot find value\n");
    full.source = Some("rustc".into());
    full.code = Some("E0425".into());
    let entry = CardEntry::new(&full);
    assert_eq!(entry.detail.as_deref(), Some("rustc(E0425)"));
    assert_eq!(entry.message, "cannot find value");
    full.source = None;
    assert_eq!(CardEntry::new(&full).detail.as_deref(), Some("E0425"));
    full.code = None;
    full.source = Some("clippy".into());
    assert_eq!(CardEntry::new(&full).detail.as_deref(), Some("clippy"));
    full.source = None;
    assert_eq!(CardEntry::new(&full).detail, None);
    full.message = "x".repeat(MESSAGE_CHARS * 2);
    assert_eq!(CardEntry::new(&full).message.len(), MESSAGE_CHARS);
}
