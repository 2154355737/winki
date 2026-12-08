//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use crate::lang::Language;

/// `ini` 的元数据。
pub(in crate::lang) static INI: Language = Language {
    id: "ini",
    name: "INI",
    extensions: &[
        "ini", "cfg", "conf", "desktop", "service", "inf", "tscn", "tres",
    ],
    file_names: &[
        ".editorconfig",
        ".gitconfig",
        ".gitmodules",
        ".npmrc",
        ".pylintrc",
        ".flake8",
        ".coveragerc",
        "project.godot",
    ],
    limn: Some(limn::lang::ini),
    line_comments: &["#", ";"],
    single_quote_string: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `jai` 的元数据。
pub(in crate::lang) static JAI: Language = Language {
    id: "jai",
    name: "Jai",
    extensions: &["jai"],
    limn: Some(limn::lang::jai),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `java` 的元数据。
pub(in crate::lang) static JAVA: Language = Language {
    id: "java",
    name: "Java",
    extensions: &["java"],
    limn: Some(limn::lang::java),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `javascript` 的元数据。
pub(in crate::lang) static JAVASCRIPT: Language = Language {
    id: "javascript",
    name: "JavaScript",
    extensions: &["js", "mjs", "cjs", "jsx"],
    interpreters: &["node", "nodejs", "deno", "bun"],
    limn: Some(limn::lang::jsx),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `json` 的元数据。
pub(in crate::lang) static JSON: Language = Language {
    id: "json",
    name: "JSON",
    extensions: &[
        "json",
        "jsonc",
        "json5",
        "jsonl",
        "ndjson",
        "geojson",
        "webmanifest",
        "code-workspace",
        "winc-project",
        "sublime-project",
    ],
    file_names: &[
        ".babelrc",
        ".eslintrc",
        ".prettierrc",
        ".jshintrc",
        ".swcrc",
        "composer.lock",
        "flake.lock",
    ],
    limn: Some(limn::lang::json),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `julia` 的元数据。
pub(in crate::lang) static JULIA: Language = Language {
    id: "julia",
    name: "Julia",
    extensions: &["jl"],
    interpreters: &["julia"],
    limn: Some(limn::lang::julia),
    capitalized_types: true,
    line_comments: &["#"],
    block_comments: &[("#=", "=#")],
    nested_comments: true,
    triple_quotes: true,
    string_prefixes: &["r", "b", "raw"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `kotlin` 的元数据。
pub(in crate::lang) static KOTLIN: Language = Language {
    id: "kotlin",
    name: "Kotlin",
    extensions: &["kt", "kts"],
    interpreters: &["kotlin", "kscript"],
    limn: Some(limn::lang::kt),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `latex` 的元数据。
pub(in crate::lang) static LATEX: Language = Language {
    id: "latex",
    name: "LaTeX",
    extensions: &["tex", "ltx", "sty", "cls", "dtx"],
    limn: Some(limn::lang::tex),
    line_comments: &["%"],
    surround: &['$'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `less` 的元数据。
pub(in crate::lang) static LESS: Language = Language {
    id: "less",
    name: "Less",
    extensions: &["less"],
    limn: Some(limn::lang::scss),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-', '@'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `liquid` 的元数据。
pub(in crate::lang) static LIQUID: Language = Language {
    id: "liquid",
    name: "Liquid",
    extensions: &["liquid"],
    limn: Some(limn::lang::liquid),
    block_comments: &[("{% comment %}", "{% endcomment %}"), ("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `log` 的元数据。
pub(in crate::lang) static LOG: Language = Language {
    id: "log",
    name: "Log",
    extensions: &["log"],
    limn: Some(limn::lang::log),
    ..crate::lang::DEFAULT
};

/// `lua` 的元数据。
pub(in crate::lang) static LUA: Language = Language {
    id: "lua",
    name: "Lua",
    extensions: &["lua", "luau", "rockspec"],
    interpreters: &["lua", "luajit"],
    limn: Some(limn::lang::lua),
    line_comments: &["--"],
    single_quote_string: true,
    long_brackets: Some("--"),
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `makefile` 的元数据。
pub(in crate::lang) static MAKEFILE: Language = Language {
    id: "makefile",
    name: "Makefile",
    extensions: &["mk", "mak"],
    file_names: &["Makefile", "makefile", "GNUmakefile", "OCamlMakefile"],
    name_prefixes: &["Makefile."],
    interpreters: &["make"],
    limn: Some(limn::lang::make),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['-'],
    indent_after: &['{'],
    indent_unit: "\t",
    ..crate::lang::DEFAULT
};

/// `markdown` 的元数据。
pub(in crate::lang) static MARKDOWN: Language = Language {
    id: "markdown",
    name: "Markdown",
    extensions: &["md", "markdown", "mdown", "mkd", "mkdn"],
    limn: Some(limn::lang::md),
    block_comments: &[("<!--", "-->")],
    cjk_pairs: true,
    surround: &['*', '_', '~', '$'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `matlab` 的元数据。
pub(in crate::lang) static MATLAB: Language = Language {
    id: "matlab",
    name: "MATLAB",
    limn: Some(limn::lang::matlab),
    line_comments: &["%"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `mermaid` 的元数据。
pub(in crate::lang) static MERMAID: Language = Language {
    id: "mermaid",
    name: "Mermaid",
    extensions: &["mmd", "mermaid"],
    limn: Some(limn::lang::mermaid),
    line_comments: &["%%"],
    ..crate::lang::DEFAULT
};

/// `nix` 的元数据。
pub(in crate::lang) static NIX: Language = Language {
    id: "nix",
    name: "Nix",
    extensions: &["nix"],
    limn: Some(limn::lang::nix),
    line_comments: &["#"],
    block_comments: &[("/*", "*/")],
    name_chars: &['\'', '-'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `nunjucks` 的元数据。
pub(in crate::lang) static NUNJUCKS: Language = Language {
    id: "nunjucks",
    name: "Nunjucks",
    extensions: &["njk", "nunjucks"],
    limn: Some(limn::lang::nunjucks),
    block_comments: &[("{#", "#}"), ("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `nushell` 的元数据。
pub(in crate::lang) static NUSHELL: Language = Language {
    id: "nushell",
    name: "Nushell",
    extensions: &["nu"],
    interpreters: &["nu"],
    limn: Some(limn::lang::nu),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['-'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `objective-c` 的元数据。
pub(in crate::lang) static OBJECTIVE_C: Language = Language {
    id: "objective-c",
    name: "Objective-C",
    extensions: &["m"],
    limn: Some(limn::lang::objc),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `objective-cpp` 的元数据。
pub(in crate::lang) static OBJECTIVE_CPP: Language = Language {
    id: "objective-cpp",
    name: "Objective-C++",
    extensions: &["mm"],
    limn: Some(limn::lang::objcpp),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8", "R", "LR", "uR", "u8R"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `ocaml` 的元数据。
pub(in crate::lang) static OCAML: Language = Language {
    id: "ocaml",
    name: "OCaml",
    extensions: &["ml", "mli", "mll", "mly"],
    interpreters: &["ocaml"],
    limn: Some(limn::lang::ocaml),
    capitalized_types: true,
    block_comments: &[("(*", "*)")],
    nested_comments: true,
    name_chars: &['\''],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `perl` 的元数据。
pub(in crate::lang) static PERL: Language = Language {
    id: "perl",
    name: "Perl",
    extensions: &["pl", "pm", "t", "psgi", "pod"],
    file_names: &["latexmkrc", ".latexmkrc", "LatexMk"],
    interpreters: &["perl"],
    limn: Some(limn::lang::perl),
    line_comments: &["#"],
    block_comments: &[
        ("=pod", "=cut"),
        ("=head", "=cut"),
        ("=over", "=cut"),
        ("=item", "=cut"),
        ("=begin", "=cut"),
        ("=for", "=cut"),
        ("=encoding", "=cut"),
    ],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `php` 的元数据。
pub(in crate::lang) static PHP: Language = Language {
    id: "php",
    name: "PHP",
    extensions: &["php", "phtml", "php3", "php4", "php5", "php8", "phps"],
    interpreters: &["php"],
    limn: Some(limn::lang::php),
    capitalized_types: true,
    ignore_case: true,
    line_comments: &["//", "#"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    name_sigils: &['$'],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `powershell` 的元数据。
pub(in crate::lang) static POWERSHELL: Language = Language {
    id: "powershell",
    name: "PowerShell",
    extensions: &["ps1", "psm1", "psd1"],
    interpreters: &["pwsh", "powershell"],
    limn: Some(limn::lang::powershell),
    ignore_case: true,
    line_comments: &["#"],
    block_comments: &[("<#", "#>")],
    single_quote_string: true,
    name_chars: &['-'],
    name_sigils: &['$'],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `properties` 的元数据。
pub(in crate::lang) static PROPERTIES: Language = Language {
    id: "properties",
    name: "Properties",
    extensions: &["properties"],
    file_names: &[
        "Cargo.lock",
        "Pipfile",
        "poetry.lock",
        "uv.lock",
        "pdm.lock",
    ],
    limn: Some(limn::lang::ini),
    line_comments: &["#", "!"],
    single_quote_string: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `protobuf` 的元数据。
pub(in crate::lang) static PROTOBUF: Language = Language {
    id: "protobuf",
    name: "Protocol Buffers",
    extensions: &["proto"],
    limn: Some(limn::lang::proto),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `python` 的元数据。
pub(in crate::lang) static PYTHON: Language = Language {
    id: "python",
    name: "Python",
    extensions: &["py", "pyi", "pyw", "bzl", "star"],
    file_names: &[
        "SConstruct",
        "SConscript",
        "BUILD",
        "BUILD.bazel",
        "WORKSPACE",
        "WORKSPACE.bazel",
        "MODULE.bazel",
        "BUCK",
    ],
    interpreters: &["python", "pypy"],
    limn: Some(limn::lang::py),
    capitalized_types: true,
    line_comments: &["#"],
    single_quote_string: true,
    triple_quotes: true,
    string_prefixes: &["f", "b", "u", "r", "t", "rb", "br", "fr", "rf", "tr", "rt"],
    indent_after: &[':', '(', '[', '{'],
    ..crate::lang::DEFAULT
};

/// `r` 的元数据。
pub(in crate::lang) static R: Language = Language {
    id: "r",
    name: "R",
    extensions: &["r", "rprofile"],
    file_names: &[".Rprofile"],
    interpreters: &["Rscript"],
    limn: Some(limn::lang::r),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `ruby` 的元数据。
pub(in crate::lang) static RUBY: Language = Language {
    id: "ruby",
    name: "Ruby",
    extensions: &["rb", "rake", "gemspec", "rbi", "podspec", "jbuilder"],
    file_names: &[
        "config.ru",
        "Gemfile",
        "Rakefile",
        "Podfile",
        "Vagrantfile",
        "Brewfile",
        "Fastfile",
        "Appfile",
        "Guardfile",
        "Capfile",
        "Dangerfile",
        "Steepfile",
    ],
    interpreters: &["ruby", "jruby"],
    limn: Some(limn::lang::rb),
    capitalized_types: true,
    line_comments: &["#"],
    block_comments: &[("=begin", "=end")],
    single_quote_string: true,
    backtick_string: true,
    name_sigils: &['@', '$'],
    name_suffixes: &['?', '!'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `rust` 的元数据。
pub(in crate::lang) static RUST: Language = Language {
    id: "rust",
    name: "Rust",
    extensions: &["rs"],
    limn: Some(limn::lang::rs),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    string_prefixes: &["b", "r", "br", "c", "cr"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `sass` 的元数据。
pub(in crate::lang) static SASS: Language = Language {
    id: "sass",
    name: "Sass",
    extensions: &["sass"],
    limn: Some(limn::lang::sass),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-', '$'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};
