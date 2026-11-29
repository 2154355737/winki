//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use super::{BASE, Language};

/// `common-lisp` 在编译后规则中的下标。
pub(crate) const COMMON_LISP: u8 = 0;
/// `javascript` 在编译后规则中的下标。
pub(crate) const JAVASCRIPT: u8 = 1;
/// `json` 在编译后规则中的下标。
pub(crate) const JSON: u8 = 2;
/// `markdown` 在编译后规则中的下标。
pub(crate) const MARKDOWN: u8 = 3;
/// `rust` 在编译后规则中的下标。
pub(crate) const RUST: u8 = 4;
/// `typescript` 在编译后规则中的下标。
pub(crate) const TYPESCRIPT: u8 = 5;
/// `typst` 在编译后规则中的下标。
pub(crate) const TYPST: u8 = 6;

/// Common Lisp。
pub(crate) static COMMON_LISP_LANGUAGE: Language = Language {
    id: "common-lisp",
    name: "Common Lisp",
    extensions: &["lisp", "lsp", "cl", "asd"],
    file_names: &[],
    name_prefixes: &[],
    interpreters: &[],
    ignore_case: false,
    line_comments: &[";"],
    block_comments: &[("#|", "|#")],
    nested_comments: true,
    indent_after: &['{', '(', '['],
    compiled: Some(COMMON_LISP),
    ..BASE
};

/// Typst。
pub(crate) static TYPST_LANGUAGE: Language = Language {
    id: "typst",
    name: "Typst",
    extensions: &["typ"],
    file_names: &[],
    name_prefixes: &[],
    interpreters: &[],
    ignore_case: false,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: false,
    indent_after: &['{', '(', '['],
    compiled: Some(TYPST),
    ..BASE
};

/// 元数据由定义文件生成的语言，排在 Rust 语言表之后识别。
pub(crate) static LANGUAGES: &[&Language] = &[&COMMON_LISP_LANGUAGE, &TYPST_LANGUAGE];
