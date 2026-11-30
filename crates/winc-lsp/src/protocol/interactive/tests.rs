//! 语言服务器交互消息的解码测试。

use super::*;

/// 参数位置以 UTF-16 传输，即使编辑器协商的位置用 UTF-32。
#[test]
fn signature_parameters_use_utf16() {
    let value = Value::parse(
        r#"{"signatures":[{"label":"f(😀, value)","parameters":[{"label":[2,4]},{"label":[6,11],"documentation":"Selected"}]}],"activeParameter":1}"#,
    ).unwrap();
    let decoded = signature(value).unwrap();
    assert_eq!(&decoded.label[decoded.parameter.unwrap()], "value");
    assert_eq!(decoded.documentation.unwrap().value, "Selected");
}

/// 同时覆盖由 URI 索引和携带版本的两种工作区修改。
#[test]
fn workspace_edits_preserve_versions_and_resources() {
    let value = Value::parse(
        r#"{"changes":{"file:///tmp/a%20b.rs":[{"range":{"start":{"line":1,"character":2},"end":{"line":1,"character":3}},"newText":"中"}]}}"#,
    ).unwrap();
    let edit = workspace_edit(value).unwrap();
    assert_eq!(edit.documents[0].uri, "file:///tmp/a%20b.rs");
    assert_eq!(edit.documents[0].edits[0].new_text, "中");
    let value = Value::parse(
        r#"{"documentChanges":[{"textDocument":{"uri":"file:///tmp/a.rs","version":3},"edits":[]},{"kind":"rename","oldUri":"file:///tmp/a.rs","newUri":"file:///tmp/b.rs"}]}"#,
    ).unwrap();
    let edit = workspace_edit(value).unwrap();
    assert_eq!(edit.documents[0].version, Some(3));
    assert!(edit.resource_operations);
}

/// 语义标记的数值直接进入紧凑数组，保持增量的位置。
#[test]
fn semantic_tokens_use_compact_full_and_delta_payloads() {
    let value = Value::parse(r#"{"resultId":"a","data":[0,3,1,1,0]}"#).unwrap();
    assert_eq!(
        semantic(value),
        Some(SemanticTokens::Full {
            id: Some("a".into()),
            data: vec![0, 3, 1, 1, 0]
        })
    );
    let value =
        Value::parse(r#"{"resultId":"b","edits":[{"start":3,"deleteCount":1,"data":[9]}]}"#)
            .unwrap();
    assert_eq!(
        semantic(value),
        Some(SemanticTokens::Delta {
            id: Some("b".into()),
            edits: vec![SemanticEdit {
                start: 3,
                delete: 1,
                data: vec![9]
            }]
        })
    );
    assert!(semantic(Value::parse(r#"{"data":[0,3]}"#).unwrap()).is_none());
}
