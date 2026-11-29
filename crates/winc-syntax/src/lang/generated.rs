//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use super::{BASE, Language};

/// `arkts` 在编译后规则中的下标。
pub(crate) const ARKTS: u8 = 0;
/// `astro` 在编译后规则中的下标。
pub(crate) const ASTRO: u8 = 1;
/// `batch` 在编译后规则中的下标。
pub(crate) const BATCH: u8 = 2;
/// `c` 在编译后规则中的下标。
pub(crate) const C: u8 = 3;
/// `clojure` 在编译后规则中的下标。
pub(crate) const CLOJURE: u8 = 4;
/// `cmake` 在编译后规则中的下标。
pub(crate) const CMAKE: u8 = 5;
/// `common-lisp` 在编译后规则中的下标。
pub(crate) const COMMON_LISP: u8 = 6;
/// `cpp` 在编译后规则中的下标。
pub(crate) const CPP: u8 = 7;
/// `csharp` 在编译后规则中的下标。
pub(crate) const CSHARP: u8 = 8;
/// `css` 在编译后规则中的下标。
pub(crate) const CSS: u8 = 9;
/// `csv` 在编译后规则中的下标。
pub(crate) const CSV: u8 = 10;
/// `dart` 在编译后规则中的下标。
pub(crate) const DART: u8 = 11;
/// `diff` 在编译后规则中的下标。
pub(crate) const DIFF: u8 = 12;
/// `dockerfile` 在编译后规则中的下标。
pub(crate) const DOCKERFILE: u8 = 13;
/// `dotenv` 在编译后规则中的下标。
pub(crate) const DOTENV: u8 = 14;
/// `elixir` 在编译后规则中的下标。
pub(crate) const ELIXIR: u8 = 15;
/// `erlang` 在编译后规则中的下标。
pub(crate) const ERLANG: u8 = 16;
/// `fish` 在编译后规则中的下标。
pub(crate) const FISH: u8 = 17;
/// `fsharp` 在编译后规则中的下标。
pub(crate) const FSHARP: u8 = 18;
/// `go` 在编译后规则中的下标。
pub(crate) const GO: u8 = 19;
/// `graphql` 在编译后规则中的下标。
pub(crate) const GRAPHQL: u8 = 20;
/// `groovy` 在编译后规则中的下标。
pub(crate) const GROOVY: u8 = 21;
/// `haskell` 在编译后规则中的下标。
pub(crate) const HASKELL: u8 = 22;
/// `hcl` 在编译后规则中的下标。
pub(crate) const HCL: u8 = 23;
/// `html` 在编译后规则中的下标。
pub(crate) const HTML: u8 = 24;
/// `http` 在编译后规则中的下标。
pub(crate) const HTTP: u8 = 25;
/// `ignore` 在编译后规则中的下标。
pub(crate) const IGNORE: u8 = 26;
/// `ini` 在编译后规则中的下标。
pub(crate) const INI: u8 = 27;
/// `java` 在编译后规则中的下标。
pub(crate) const JAVA: u8 = 28;
/// `javascript` 在编译后规则中的下标。
pub(crate) const JAVASCRIPT: u8 = 29;
/// `json` 在编译后规则中的下标。
pub(crate) const JSON: u8 = 30;
/// `julia` 在编译后规则中的下标。
pub(crate) const JULIA: u8 = 31;
/// `kotlin` 在编译后规则中的下标。
pub(crate) const KOTLIN: u8 = 32;
/// `latex` 在编译后规则中的下标。
pub(crate) const LATEX: u8 = 33;
/// `less` 在编译后规则中的下标。
pub(crate) const LESS: u8 = 34;
/// `liquid` 在编译后规则中的下标。
pub(crate) const LIQUID: u8 = 35;
/// `log` 在编译后规则中的下标。
pub(crate) const LOG: u8 = 36;
/// `lua` 在编译后规则中的下标。
pub(crate) const LUA: u8 = 37;
/// `makefile` 在编译后规则中的下标。
pub(crate) const MAKEFILE: u8 = 38;
/// `markdown` 在编译后规则中的下标。
pub(crate) const MARKDOWN: u8 = 39;
/// `nix` 在编译后规则中的下标。
pub(crate) const NIX: u8 = 40;
/// `nunjucks` 在编译后规则中的下标。
pub(crate) const NUNJUCKS: u8 = 41;
/// `objective-c` 在编译后规则中的下标。
pub(crate) const OBJECTIVE_C: u8 = 42;
/// `objective-cpp` 在编译后规则中的下标。
pub(crate) const OBJECTIVE_CPP: u8 = 43;
/// `ocaml` 在编译后规则中的下标。
pub(crate) const OCAML: u8 = 44;
/// `perl` 在编译后规则中的下标。
pub(crate) const PERL: u8 = 45;
/// `php` 在编译后规则中的下标。
pub(crate) const PHP: u8 = 46;
/// `powershell` 在编译后规则中的下标。
pub(crate) const POWERSHELL: u8 = 47;
/// `properties` 在编译后规则中的下标。
pub(crate) const PROPERTIES: u8 = 48;
/// `protobuf` 在编译后规则中的下标。
pub(crate) const PROTOBUF: u8 = 49;
/// `python` 在编译后规则中的下标。
pub(crate) const PYTHON: u8 = 50;
/// `r` 在编译后规则中的下标。
pub(crate) const R: u8 = 51;
/// `ruby` 在编译后规则中的下标。
pub(crate) const RUBY: u8 = 52;
/// `rust` 在编译后规则中的下标。
pub(crate) const RUST: u8 = 53;
/// `sass` 在编译后规则中的下标。
pub(crate) const SASS: u8 = 54;
/// `scala` 在编译后规则中的下标。
pub(crate) const SCALA: u8 = 55;
/// `scss` 在编译后规则中的下标。
pub(crate) const SCSS: u8 = 56;
/// `shell` 在编译后规则中的下标。
pub(crate) const SHELL: u8 = 57;
/// `sql` 在编译后规则中的下标。
pub(crate) const SQL: u8 = 58;
/// `svelte` 在编译后规则中的下标。
pub(crate) const SVELTE: u8 = 59;
/// `svg` 在编译后规则中的下标。
pub(crate) const SVG: u8 = 60;
/// `swift` 在编译后规则中的下标。
pub(crate) const SWIFT: u8 = 61;
/// `toml` 在编译后规则中的下标。
pub(crate) const TOML: u8 = 62;
/// `tsv` 在编译后规则中的下标。
pub(crate) const TSV: u8 = 63;
/// `tsx` 在编译后规则中的下标。
pub(crate) const TSX: u8 = 64;
/// `typescript` 在编译后规则中的下标。
pub(crate) const TYPESCRIPT: u8 = 65;
/// `typst` 在编译后规则中的下标。
pub(crate) const TYPST: u8 = 66;
/// `vue` 在编译后规则中的下标。
pub(crate) const VUE: u8 = 67;
/// `wxml` 在编译后规则中的下标。
pub(crate) const WXML: u8 = 68;
/// `wxs` 在编译后规则中的下标。
pub(crate) const WXS: u8 = 69;
/// `wxss` 在编译后规则中的下标。
pub(crate) const WXSS: u8 = 70;
/// `xml` 在编译后规则中的下标。
pub(crate) const XML: u8 = 71;
/// `yaml` 在编译后规则中的下标。
pub(crate) const YAML: u8 = 72;
/// `zig` 在编译后规则中的下标。
pub(crate) const ZIG: u8 = 73;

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
