//! Ignore 文件的注释词法规则。

use std::sync::OnceLock;

pub(crate) fn grammar() -> &'static limn::Grammar {
    static GRAMMAR: OnceLock<limn::Grammar> = OnceLock::new();
    GRAMMAR.get_or_init(|| {
        limn::Grammar::new("ignore", &[], |source, emitter| {
            let mut start = 0;
            for line in source.split_inclusive('\n') {
                let end = start + line.len();
                let bytes = line.trim_end_matches(['\r', '\n']).as_bytes();
                if let Some(at) = bytes.iter().enumerate().position(|(at, &byte)| {
                    byte == b'#' && (at == 0 || matches!(bytes[at - 1], b' ' | b'\t'))
                }) {
                    emitter.emit(start + at, start + bytes.len(), limn::TokenKind::Comment);
                }
                if line.ends_with('\n') && !emitter.checkpoint(end, &[]) {
                    break;
                }
                start = end;
            }
        })
    })
}
