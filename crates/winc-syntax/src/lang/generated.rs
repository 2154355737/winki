//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use super::{BASE, Language};

/// `arkts` 在编译后规则中的下标。
pub(crate) const ARKTS: u8 = 0;
/// `c` 在编译后规则中的下标。
pub(crate) const C: u8 = 1;
/// `common-lisp` 在编译后规则中的下标。
pub(crate) const COMMON_LISP: u8 = 2;
/// `cpp` 在编译后规则中的下标。
pub(crate) const CPP: u8 = 3;
/// `csharp` 在编译后规则中的下标。
pub(crate) const CSHARP: u8 = 4;
/// `dart` 在编译后规则中的下标。
pub(crate) const DART: u8 = 5;
/// `go` 在编译后规则中的下标。
pub(crate) const GO: u8 = 6;
/// `graphql` 在编译后规则中的下标。
pub(crate) const GRAPHQL: u8 = 7;
/// `groovy` 在编译后规则中的下标。
pub(crate) const GROOVY: u8 = 8;
/// `hcl` 在编译后规则中的下标。
pub(crate) const HCL: u8 = 9;
/// `html` 在编译后规则中的下标。
pub(crate) const HTML: u8 = 10;
/// `java` 在编译后规则中的下标。
pub(crate) const JAVA: u8 = 11;
/// `javascript` 在编译后规则中的下标。
pub(crate) const JAVASCRIPT: u8 = 12;
/// `json` 在编译后规则中的下标。
pub(crate) const JSON: u8 = 13;
/// `kotlin` 在编译后规则中的下标。
pub(crate) const KOTLIN: u8 = 14;
/// `markdown` 在编译后规则中的下标。
pub(crate) const MARKDOWN: u8 = 15;
/// `objective-c` 在编译后规则中的下标。
pub(crate) const OBJECTIVE_C: u8 = 16;
/// `objective-cpp` 在编译后规则中的下标。
pub(crate) const OBJECTIVE_CPP: u8 = 17;
/// `protobuf` 在编译后规则中的下标。
pub(crate) const PROTOBUF: u8 = 18;
/// `rust` 在编译后规则中的下标。
pub(crate) const RUST: u8 = 19;
/// `scala` 在编译后规则中的下标。
pub(crate) const SCALA: u8 = 20;
/// `shell` 在编译后规则中的下标。
pub(crate) const SHELL: u8 = 21;
/// `swift` 在编译后规则中的下标。
pub(crate) const SWIFT: u8 = 22;
/// `tsx` 在编译后规则中的下标。
pub(crate) const TSX: u8 = 23;
/// `typescript` 在编译后规则中的下标。
pub(crate) const TYPESCRIPT: u8 = 24;
/// `typst` 在编译后规则中的下标。
pub(crate) const TYPST: u8 = 25;
/// `vue` 在编译后规则中的下标。
pub(crate) const VUE: u8 = 26;
/// `wxs` 在编译后规则中的下标。
pub(crate) const WXS: u8 = 27;
/// `zig` 在编译后规则中的下标。
pub(crate) const ZIG: u8 = 28;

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

/// TSX。
pub(crate) static TSX_LANGUAGE: Language = Language {
    id: "tsx",
    name: "TSX",
    extensions: &["tsx"],
    file_names: &[],
    name_prefixes: &[],
    interpreters: &[],
    ignore_case: false,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: false,
    indent_after: &['{', '(', '['],
    compiled: Some(TSX),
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
pub(crate) static LANGUAGES: &[&Language] =
    &[&COMMON_LISP_LANGUAGE, &TSX_LANGUAGE, &TYPST_LANGUAGE];
