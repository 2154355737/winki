//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use super::{BASE, Language};

/// `arkts` 在编译后规则中的下标。
pub(crate) const ARKTS: u8 = 0;
/// `batch` 在编译后规则中的下标。
pub(crate) const BATCH: u8 = 1;
/// `c` 在编译后规则中的下标。
pub(crate) const C: u8 = 2;
/// `clojure` 在编译后规则中的下标。
pub(crate) const CLOJURE: u8 = 3;
/// `cmake` 在编译后规则中的下标。
pub(crate) const CMAKE: u8 = 4;
/// `common-lisp` 在编译后规则中的下标。
pub(crate) const COMMON_LISP: u8 = 5;
/// `cpp` 在编译后规则中的下标。
pub(crate) const CPP: u8 = 6;
/// `csharp` 在编译后规则中的下标。
pub(crate) const CSHARP: u8 = 7;
/// `csv` 在编译后规则中的下标。
pub(crate) const CSV: u8 = 8;
/// `dart` 在编译后规则中的下标。
pub(crate) const DART: u8 = 9;
/// `diff` 在编译后规则中的下标。
pub(crate) const DIFF: u8 = 10;
/// `dockerfile` 在编译后规则中的下标。
pub(crate) const DOCKERFILE: u8 = 11;
/// `dotenv` 在编译后规则中的下标。
pub(crate) const DOTENV: u8 = 12;
/// `elixir` 在编译后规则中的下标。
pub(crate) const ELIXIR: u8 = 13;
/// `erlang` 在编译后规则中的下标。
pub(crate) const ERLANG: u8 = 14;
/// `fish` 在编译后规则中的下标。
pub(crate) const FISH: u8 = 15;
/// `fsharp` 在编译后规则中的下标。
pub(crate) const FSHARP: u8 = 16;
/// `go` 在编译后规则中的下标。
pub(crate) const GO: u8 = 17;
/// `graphql` 在编译后规则中的下标。
pub(crate) const GRAPHQL: u8 = 18;
/// `groovy` 在编译后规则中的下标。
pub(crate) const GROOVY: u8 = 19;
/// `haskell` 在编译后规则中的下标。
pub(crate) const HASKELL: u8 = 20;
/// `hcl` 在编译后规则中的下标。
pub(crate) const HCL: u8 = 21;
/// `html` 在编译后规则中的下标。
pub(crate) const HTML: u8 = 22;
/// `http` 在编译后规则中的下标。
pub(crate) const HTTP: u8 = 23;
/// `ignore` 在编译后规则中的下标。
pub(crate) const IGNORE: u8 = 24;
/// `ini` 在编译后规则中的下标。
pub(crate) const INI: u8 = 25;
/// `java` 在编译后规则中的下标。
pub(crate) const JAVA: u8 = 26;
/// `javascript` 在编译后规则中的下标。
pub(crate) const JAVASCRIPT: u8 = 27;
/// `json` 在编译后规则中的下标。
pub(crate) const JSON: u8 = 28;
/// `julia` 在编译后规则中的下标。
pub(crate) const JULIA: u8 = 29;
/// `kotlin` 在编译后规则中的下标。
pub(crate) const KOTLIN: u8 = 30;
/// `latex` 在编译后规则中的下标。
pub(crate) const LATEX: u8 = 31;
/// `log` 在编译后规则中的下标。
pub(crate) const LOG: u8 = 32;
/// `lua` 在编译后规则中的下标。
pub(crate) const LUA: u8 = 33;
/// `makefile` 在编译后规则中的下标。
pub(crate) const MAKEFILE: u8 = 34;
/// `markdown` 在编译后规则中的下标。
pub(crate) const MARKDOWN: u8 = 35;
/// `nix` 在编译后规则中的下标。
pub(crate) const NIX: u8 = 36;
/// `objective-c` 在编译后规则中的下标。
pub(crate) const OBJECTIVE_C: u8 = 37;
/// `objective-cpp` 在编译后规则中的下标。
pub(crate) const OBJECTIVE_CPP: u8 = 38;
/// `ocaml` 在编译后规则中的下标。
pub(crate) const OCAML: u8 = 39;
/// `perl` 在编译后规则中的下标。
pub(crate) const PERL: u8 = 40;
/// `php` 在编译后规则中的下标。
pub(crate) const PHP: u8 = 41;
/// `powershell` 在编译后规则中的下标。
pub(crate) const POWERSHELL: u8 = 42;
/// `properties` 在编译后规则中的下标。
pub(crate) const PROPERTIES: u8 = 43;
/// `protobuf` 在编译后规则中的下标。
pub(crate) const PROTOBUF: u8 = 44;
/// `python` 在编译后规则中的下标。
pub(crate) const PYTHON: u8 = 45;
/// `r` 在编译后规则中的下标。
pub(crate) const R: u8 = 46;
/// `ruby` 在编译后规则中的下标。
pub(crate) const RUBY: u8 = 47;
/// `rust` 在编译后规则中的下标。
pub(crate) const RUST: u8 = 48;
/// `scala` 在编译后规则中的下标。
pub(crate) const SCALA: u8 = 49;
/// `shell` 在编译后规则中的下标。
pub(crate) const SHELL: u8 = 50;
/// `sql` 在编译后规则中的下标。
pub(crate) const SQL: u8 = 51;
/// `swift` 在编译后规则中的下标。
pub(crate) const SWIFT: u8 = 52;
/// `toml` 在编译后规则中的下标。
pub(crate) const TOML: u8 = 53;
/// `tsv` 在编译后规则中的下标。
pub(crate) const TSV: u8 = 54;
/// `tsx` 在编译后规则中的下标。
pub(crate) const TSX: u8 = 55;
/// `typescript` 在编译后规则中的下标。
pub(crate) const TYPESCRIPT: u8 = 56;
/// `typst` 在编译后规则中的下标。
pub(crate) const TYPST: u8 = 57;
/// `vue` 在编译后规则中的下标。
pub(crate) const VUE: u8 = 58;
/// `wxs` 在编译后规则中的下标。
pub(crate) const WXS: u8 = 59;
/// `yaml` 在编译后规则中的下标。
pub(crate) const YAML: u8 = 60;
/// `zig` 在编译后规则中的下标。
pub(crate) const ZIG: u8 = 61;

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
