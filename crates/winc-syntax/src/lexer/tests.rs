//! `lexer` 模块的测试：各语言的 token、跨行状态、原始字符串与反引号转义、注释规则与键识别。

use super::*;
use crate::lang::detect;

mod http;
mod jsx;
mod literals;
mod log;
mod template;

/// 用已读原文分析下一行，并在读到新行后检查其词法上下文。
#[derive(Clone, Debug)]
struct FollowingLine {
    text: String,
    state: LineState,
    quoted: bool,
}

impl From<LineState> for FollowingLine {
    fn from(state: LineState) -> Self {
        Self {
            text: String::new(),
            state,
            quoted: state.is_quoted(),
        }
    }
}

impl PartialEq for FollowingLine {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state && self.quoted == other.quoted
    }
}

impl PartialEq<LineState> for FollowingLine {
    fn eq(&self, other: &LineState) -> bool {
        self.state == *other && self.quoted == other.is_quoted()
    }
}

impl FollowingLine {
    fn is_quoted(&self) -> bool {
        self.quoted
    }

    fn embedded_language(&self) -> Option<&'static Language> {
        self.state.embedded_language()
    }
}

fn lex(
    file: &str,
    line: &str,
    state: impl Into<FollowingLine>,
) -> (Vec<(String, TokenKind)>, FollowingLine) {
    lex_as(detect(file), line, state)
}

/// 同 [lex]，直接指定语言。
fn lex_as(
    language: &'static Language,
    line: &str,
    state: impl Into<FollowingLine>,
) -> (Vec<(String, TokenKind)>, FollowingLine) {
    let mut state = state.into();
    if state.text.is_empty() && state.state == LineState::Normal && language.first_line {
        state.text.push('\n');
    }
    let n = state.text.lines().count();
    state.text.push_str(line);
    state.text.push('\n');
    // 提供下一行的原文，使跨行字面量在末尾仍能定位到该行。
    let indent = if language.id == "yaml" {
        line.len() - line.trim_start().len() + 4
    } else {
        0
    };
    let rope = ropey::Rope::from_str(&format!("{}{}x", state.text, " ".repeat(indent)));
    let mut highlighter = crate::Highlighter::new(language);
    highlighter.prepare(&rope, n + 1, usize::MAX);
    let mut tokens = Vec::new();
    highlighter.tokens(&rope, n, usize::MAX, &mut tokens);
    if let Some(current) = highlighter.known_state(n) {
        let mut ignored = Vec::new();
        let next = highlight_text(language, line, current, &mut ignored);
        assert_eq!(highlighter.known_state(n + 1), Some(next));
    }
    state.state = highlighter.known_state(n + 1).unwrap_or(LineState::Normal);
    state.quoted = highlighter.known_quoted(n + 1).unwrap();
    let out = tokens
        .iter()
        .map(|t| {
            (
                line.chars().skip(t.start).take(t.end - t.start).collect(),
                t.kind,
            )
        })
        .collect();
    (out, state)
}

#[test]
fn apostrophes_in_markup_text_do_not_open_strings() {
    let (tokens, next) = lex(
        "a.html",
        "<p>Don't stop</p> <a title='x'>",
        LineState::Normal,
    );
    let strings: Vec<&str> = tokens
        .iter()
        .filter(|(_, k)| *k == TokenKind::String)
        .map(|(s, _)| s.as_str())
        .collect();
    assert_eq!(strings, ["'x'"]);
    assert_eq!(next, LineState::Normal);
    // 忽略规则文件里的撇号和 `yes` 是普通文本，`#` 开头的是注释。
    let (tokens, _) = lex(".gitignore", "it's/yes", LineState::Normal);
    assert!(tokens.is_empty(), "{tokens:?}");
    let (tokens, _) = lex(".gitignore", "# build", LineState::Normal);
    assert_eq!(tokens, [("# build".into(), TokenKind::Comment)]);
}

#[test]
fn types_and_macros() {
    let (tokens, _) = lex(
        "a.rs",
        "let c: Config = vec![MAX]; println!(\"x\");",
        LineState::Normal,
    );
    assert!(tokens.contains(&("Config".into(), TokenKind::Type)));
    assert!(tokens.contains(&("vec!".into(), TokenKind::Function)));
    assert!(tokens.contains(&("println!".into(), TokenKind::Function)));
    // 全大写的常量不是类型；`a != b` 中的 `a` 不是宏。
    assert!(!tokens.iter().any(|(s, _)| s == "MAX"));
    let (tokens, _) = lex("a.rs", "if a != b {}", LineState::Normal);
    assert!(!tokens.iter().any(|(s, _)| s == "a"));
    // Go 中以大写字母开头的是导出的函数。
    let (tokens, _) = lex("a.go", "fmt.Println(x)", LineState::Normal);
    assert!(tokens.contains(&("Println".into(), TokenKind::Function)));
}

#[test]
fn python_docstring_spans_lines() {
    let (_, next) = lex("a.py", "    \"\"\"文档开始", LineState::Normal);
    assert!(next.is_quoted());
    let (tokens, next) = lex("a.py", "结束\"\"\" + x", next);
    assert_eq!(tokens[0], ("结束\"\"\"".into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);
}

#[test]
fn rust_comments_strings_and_lifetimes() {
    let (_, next) = lex("a.rs", "let x = 1; /* start", LineState::Normal);
    assert!(next.is_quoted());

    let (tokens, next) = lex("a.rs", "end */ fn f<'a>(c: char) { 'x' }", next);
    assert_eq!(tokens[0], ("end */".into(), TokenKind::Comment));
    assert!(tokens.contains(&("'x'".into(), TokenKind::String)));
    assert!(tokens.contains(&("'a".into(), TokenKind::Type)));
    assert_eq!(next, LineState::Normal);
    // 转义的字符字面量整段着色，被转义的单引号不收尾。
    let (tokens, _) = lex("a.rs", r"let q = '\''; let b = '\\';", LineState::Normal);
    assert!(tokens.contains(&(r"\'".into(), TokenKind::Escape)));
    assert!(tokens.contains(&(r"\\".into(), TokenKind::Escape)));

    let (_, next) = lex("a.rs", r#"let s = "first \"line"#, LineState::Normal);
    assert!(next.is_quoted());
    let (tokens, next) = lex("a.rs", "second\"; x", next);
    assert_eq!(tokens[0], ("second\"".into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);
}

#[test]
fn swift_attributes_directives_and_multiline_strings() {
    let (_, next) = lex("a.swift", "let value = \"\"\"a", LineState::Normal);
    assert!(next.is_quoted());
    let (_, next) = lex("a.swift", "b\"\"\"", next);
    assert!(!next.is_quoted());
}

#[test]
fn arkts_structs_decorators_and_components() {
    assert_eq!(detect("Index.ets").name, "ArkTS");
    let (tokens, _) = lex(
        "Index.ets",
        "@Entry @Component struct Index {",
        LineState::Normal,
    );
    assert_eq!(tokens[0], ("@Entry".into(), TokenKind::Decorator));
    assert!(tokens.contains(&("@Component".into(), TokenKind::Decorator)));

    // 状态管理装饰器沿用 `@` 装饰器的着色，`struct` 按关键字着色。
    let (tokens, _) = lex(
        "Index.ets",
        "@ComponentV2 struct Counter { @Local @Trace count: number = 0",
        LineState::Normal,
    );
    assert!(tokens.contains(&("@ComponentV2".into(), TokenKind::Decorator)));
    assert!(tokens.contains(&("@Local".into(), TokenKind::Decorator)));
    assert!(tokens.contains(&("@Trace".into(), TokenKind::Decorator)));
    assert!(tokens.contains(&("struct".into(), TokenKind::Keyword)));
    assert!(tokens.contains(&("number".into(), TokenKind::Builtin)));

    // `constructor` 在 ArkTS 里是硬关键字；TypeScript 中它是普通标识符。
    let (tokens, _) = lex("Index.ets", "  constructor() {}", LineState::Normal);
    assert!(tokens.contains(&("constructor".into(), TokenKind::Keyword)));
    let (tokens, _) = lex("a.ts", "  constructor() {}", LineState::Normal);
    assert!(!tokens.contains(&("constructor".into(), TokenKind::Keyword)));

    // 声明式界面：`build` 和属性方法按函数名着色，`Text` 这类大写开头的组件按命名习惯算类型。
    let (tokens, next) = lex(
        "Index.ets",
        "  build() { Text(this.message).fontSize(50) }",
        LineState::Normal,
    );
    assert!(tokens.contains(&("build".into(), TokenKind::Function)));
    assert!(tokens.contains(&("Text".into(), TokenKind::Type)));
    assert!(tokens.contains(&("fontSize".into(), TokenKind::Function)));
    assert!(tokens.contains(&("this".into(), TokenKind::Keyword)));
    assert_eq!(next, LineState::Normal);
}

#[test]
fn raw_strings_have_no_escapes_and_close_on_their_hashes() {
    // 反斜杠不转义：`r"C:\"` 在第二个引号处结束，之后仍按代码处理。
    let (tokens, next) = lex("a.rs", r#"let p = r"C:\"; x"#, LineState::Normal);
    assert!(tokens.contains(&(r#"r"C:\""#.into(), TokenKind::String)));
    assert_eq!(next, LineState::Normal);

    // `r#"…"#` 里的双引号不收尾，跨行时状态带到下一行。
    let (tokens, next) = lex("a.rs", r##"let j = r#"{"a": 1"##, LineState::Normal);
    assert_eq!(tokens.last().unwrap().1, TokenKind::String);
    assert!(next.is_quoted());
    let (tokens, next) = lex("a.rs", r##"  "b": 2}"#; y"##, next);
    assert_eq!(tokens[0], (r##"  "b": 2}"#"##.into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);

    // 名字里的 `r` 不是原始字符串的开头。
    let (_, next) = lex("a.rs", r#"let bar"#, LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn backslashes_escape_inside_backticks_only_where_they_do() {
    // Markdown 行内代码和 Go 原始字符串中的反斜杠不是转义，收尾的反引号仍然收尾。
    let (_, next) = lex("a.md", r"按 `\` 转义", LineState::Normal);
    assert_eq!(next, LineState::Normal);
    let (_, next) = lex("a.go", r"strings.TrimSuffix(p, `\`)", LineState::Normal);
    assert_eq!(next, LineState::Normal);
    // JS 模板字符串中的反斜杠是转义。
    let (_, next) = lex("a.js", r"const s = `a\`", LineState::Normal);
    assert!(next.is_quoted());
}

#[test]
fn tokens_are_ordered() {
    let chars: Vec<char> = "x = foo(1, \"a\")  # c".chars().collect();
    let mut tokens = Vec::new();
    crate::Highlighter::new(detect("a.py")).tokens(
        &ropey::Rope::from_str(&chars.iter().collect::<std::string::String>()),
        0,
        usize::MAX,
        &mut tokens,
    );
    assert!(tokens.windows(2).all(|w| w[0].end <= w[1].start));
    assert_eq!(tokens.last().map(|t| t.end), Some(chars.len()));
}

#[test]
fn prose_formats_do_not_color_code_tokens() {
    // 纯文本、表格和 Markdown 中的双引号、数字、字符字面量与函数名都按普通文字处理。
    for file in ["notes.txt", "a.csv", "a.md"] {
        let (tokens, next) = lex(
            file,
            "He said \"hi, call foo(1) at 3.5 'x'",
            LineState::Normal,
        );
        assert!(tokens.is_empty(), "{file}: {tokens:?}");
        assert_eq!(next, LineState::Normal);
    }
}

#[test]
fn markdown_code_spans_and_fences() {
    // 没有配对的反引号是普通文本，不影响下一行。
    let (tokens, next) = lex("a.md", "按下 ` 键", LineState::Normal);
    assert!(tokens.is_empty());
    assert_eq!(next, LineState::Normal);

    // 收尾的反引号串与开头等长：内部较短的反引号串属于行内代码。
    let (tokens, _) = lex("a.md", "用 `` a ` b `` 和 `c`", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("`` a ` b ``".into(), TokenKind::String),
            ("`c`".into(), TokenKind::String),
        ]
    );

    // 没有指明语言的代码块整块按字符串着色：以 `#` 开头的行不是标题，孤立的反引号
    // 结束代码块。
    let (_, open) = lex("a.md", "```", LineState::Normal);
    assert!(open.is_quoted() && open.embedded_language().is_none());
    let (tokens, next) = lex("a.md", "# 注释 `x", open.clone());
    assert_eq!(tokens, vec![("# 注释 `x".into(), TokenKind::String)]);
    assert_eq!(next, open);
    // 以 `~` 开头的行不结束反引号代码块。
    let (_, next) = lex("a.md", "~~~", next);
    assert_eq!(next, open);
    let (_, next) = lex("a.md", "  ```  ", next);
    assert_eq!(next, LineState::Normal);

    let (_, next) = lex("a.md", "~~~python", LineState::Normal);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("python"));
    // 以反引号开头的行不结束 `~` 代码块。
    assert_eq!(lex("a.md", "```", next.clone()).1, next);
    let (_, next) = lex("a.md", "~~~", next);
    assert_eq!(next, LineState::Normal);

    // 信息字符串中有反引号的是行内代码，不是代码块。
    let (_, next) = lex("a.md", "``` a ```", LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn js_template_interpolation_and_regex() {
    // 嵌套的模板字符串不会提前结束外层的字符串，插值内部按代码着色。
    let (tokens, next) = lex("a.js", "s = `a ${b ? `c` : 'd'} e`; x", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("`a ".into(), TokenKind::String),
            ("${".into(), TokenKind::Keyword),
            ("`c`".into(), TokenKind::String),
            ("'d'".into(), TokenKind::String),
            ("}".into(), TokenKind::Keyword),
            (" e`".into(), TokenKind::String),
        ]
    );
    assert_eq!(next, LineState::Normal);

    // 跨行的插值内部按代码着色，配对的 `}` 回到外层的字符串。
    let (_, next) = lex("a.js", "s = `a ${", LineState::Normal);
    assert!(!next.is_quoted());
    let (tokens, next) = lex("a.js", "b} c` + f(1)", next);
    assert_eq!(tokens[0], ("}".into(), TokenKind::Keyword));
    assert_eq!(tokens[1], (" c`".into(), TokenKind::String));
    assert!(tokens.contains(&("f".into(), TokenKind::Function)));
    assert_eq!(next, LineState::Normal);

    // 不能跨行的字符串里，插值中的 `#` 是格式说明，不是注释。
    let (tokens, _) = lex("a.py", "s = f\"{n:#x} done\"", LineState::Normal);
    // 格式说明及其后续状态暂不比较。
    assert_eq!(tokens[0], ("f\"".into(), TokenKind::String));

    // 正则中的反引号、引号和字符类中的斜杠不影响之后的代码。
    let (tokens, next) = lex("a.js", "s.replace(/`'[/]/g, '')", LineState::Normal);
    assert_eq!(
        tokens[1..4],
        [
            ("`'".into(), TokenKind::String),
            ("[/]".into(), TokenKind::Type),
            ("g".into(), TokenKind::Keyword)
        ]
    );
    assert_eq!(next, LineState::Normal);
    let (tokens, _) = lex("a.js", "return /a\\/b/.test(s)", LineState::Normal);
    assert_eq!(
        tokens[1..4],
        [
            ("a".into(), TokenKind::String),
            (r"\/".into(), TokenKind::Escape),
            ("b".into(), TokenKind::String)
        ]
    );

    // 值之后的斜杠是除号。
    for line in ["x = a / b / c", "x = f(a) / 2 / g(b)", "x = n[0] / 2 / 3"] {
        let (tokens, _) = lex("a.js", line, LineState::Normal);
        assert!(
            !tokens.iter().any(|(_, k)| *k == TokenKind::String),
            "{line}"
        );
    }

    // JSX：结束标签不是正则，正文中的撇号不开始字符串。
    let (tokens, _) = lex("a.jsx", "<li><a>Don't</a></li>", LineState::Normal);
    assert!(
        !tokens.iter().any(|(_, k)| *k == TokenKind::String),
        "{tokens:?}"
    );
}

// 单双引号字符串都可以跨行：未结束的状态带到下一行，下一行从字符串内部继续。
#[test]
fn shell_strings_span_lines() {
    let (_, next) = lex("a.sh", "awk '{", LineState::Normal);
    assert!(next.is_quoted());
    let (tokens, next) = lex("a.sh", "  print \"$1\" }' file", next);
    assert_eq!(tokens[0], ("  print \"$1\" }'".into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);

    let (_, next) = lex("a.sh", "echo \"a", LineState::Normal);
    assert!(next.is_quoted());
}

#[test]
fn shell_heredocs() {
    let (_, next) = lex("a.sh", "cat <<EOF", LineState::Normal);
    let (_, next) = lex("a.sh", "quoted $HOME", next);
    assert!(next.is_quoted());
    let (_, next) = lex("a.sh", "EOF", next);
    assert!(!next.is_quoted());
}

// 目标名单独着色，配方中只识别 Make 展开式和命令前缀。
#[test]
fn makefile_targets_variables_and_directives() {
    let tokens_for = |line| lex("Makefile", line, LineState::Normal).0;
    let tokens = tokens_for("all: $(OUT) build");
    assert_eq!(
        tokens,
        vec![
            ("all".into(), TokenKind::Function),
            (":".into(), TokenKind::Separator),
            ("$(".into(), TokenKind::Interpolation),
            ("OUT".into(), TokenKind::Variable),
            (")".into(), TokenKind::Interpolation),
        ]
    );
    let tokens = tokens_for("\t$(CC) -o $@ $^ $(SRC:.c=.o) $$HOME");
    assert_eq!(
        tokens,
        vec![
            ("$(".into(), TokenKind::Interpolation),
            ("CC".into(), TokenKind::Variable),
            (")".into(), TokenKind::Interpolation),
            ("$@".into(), TokenKind::Variable),
            ("$^".into(), TokenKind::Variable),
            ("$(".into(), TokenKind::Interpolation),
            ("SRC:.c=.o".into(), TokenKind::Variable),
            (")".into(), TokenKind::Interpolation),
            ("$$".into(), TokenKind::Variable),
        ]
    );
    let tokens = tokens_for("FILES := $(shell ls)");
    assert!(tokens.contains(&("shell".into(), TokenKind::Function)));
    assert!(tokens.iter().all(|(text, _)| text != "ls"));
    let tokens = tokens_for("ifeq ($(OS),Darwin)");
    assert_eq!(tokens[0], ("ifeq".into(), TokenKind::Keyword));
    let tokens = tokens_for("%.o: %.c");
    assert!(tokens.contains(&("%".into(), TokenKind::Builtin)));
    assert!(tokens.contains(&(".o".into(), TokenKind::Function)));
}

#[test]
fn makefile_assignments_targets_and_recipe_context() {
    use TokenKind::{Escape, Function, Interpolation, Keyword, Separator, Variable};

    let lines = [
        "MAKEFILE_SYNTAX_TEST_VAR := true",
        "export FLAGS += false 42 \"include\"",
        "ARGS := first \\",
        "  if echo $(CC)",
        "build check: all",
        "\t-@if true; then echo \"$(CC)\"; fi # shell text",
        "ifeq ($(OS),Linux)",
        "include $(LOCAL_PATH)/config.mk",
        "endif",
    ];
    let expected: &[&[(&str, TokenKind)]] = &[
        &[("MAKEFILE_SYNTAX_TEST_VAR", Variable), (":=", Separator)],
        &[("export", Keyword), ("FLAGS", Variable), ("+=", Separator)],
        &[("ARGS", Variable), (":=", Separator), ("\\", Escape)],
        &[
            ("$(", Interpolation),
            ("CC", Variable),
            (")", Interpolation),
        ],
        &[("build", Function), ("check", Function), (":", Separator)],
        &[
            ("-@", Keyword),
            ("$(", Interpolation),
            ("CC", Variable),
            (")", Interpolation),
        ],
        &[
            ("ifeq", Keyword),
            ("$(", Interpolation),
            ("OS", Variable),
            (")", Interpolation),
            (",", Separator),
        ],
        &[
            ("include", Keyword),
            ("$(", Interpolation),
            ("LOCAL_PATH", Variable),
            (")", Interpolation),
        ],
        &[("endif", Keyword)],
    ];
    let mut state = FollowingLine::from(LineState::Normal);
    for (line, expected) in lines.into_iter().zip(expected) {
        let (tokens, next) = lex("Makefile", line, state);
        state = next;
        let actual: Vec<_> = tokens
            .iter()
            .map(|(text, kind)| (text.as_str(), *kind))
            .collect();
        assert_eq!(actual, *expected, "{line}");
    }
}

// 跨行时收尾的定界符必须完全一致；C 不支持原始字符串，按普通字符串处理。
#[test]
fn cpp_raw_strings() {
    let (tokens, next) = lex(
        "a.cpp",
        r#"auto s = R"(say "hi")"; f();"#,
        LineState::Normal,
    );
    assert_eq!(tokens[1], (r#"R"(say "hi")""#.into(), TokenKind::String));
    assert_eq!(tokens[2], ("f".into(), TokenKind::Function));
    assert_eq!(next, LineState::Normal);

    // 跨行时只有定界符相同的收尾才结束字符串。
    let (_, next) = lex("a.cpp", r#"auto s = u8R"sql(SELECT ")""#, LineState::Normal);
    assert!(next.is_quoted());
    let (_, next) = lex("a.cpp", r#"  )" )x""#, next);
    assert!(next.is_quoted());
    let (tokens, next) = lex("a.cpp", r#")sql"; int x;"#, next);
    assert_eq!(tokens[0], (r#")sql""#.into(), TokenKind::String));
    assert_eq!(next, LineState::Normal);

    // C 没有原始字符串。
    let (tokens, _) = lex("a.c", r#"R"(a)""#, LineState::Normal);
    assert_eq!(tokens, vec![(r#""(a)""#.into(), TokenKind::String)]);
}

/// 返回 `file` 中 `line` 里类别为 `kind` 的 token 文本。
fn texts(file: &str, line: &str, state: impl Into<FollowingLine>, kind: TokenKind) -> Vec<String> {
    lex(file, line, state)
        .0
        .into_iter()
        .filter(|(_, k)| *k == kind)
        .map(|(s, _)| s)
        .collect()
}

#[test]
fn html_embeds_script_and_style() {
    let source = ropey::Rope::from_str(
        "<script>\nconst value = 1;\n</script>\n<style>\n.a { color: red; }\n</style>\n",
    );
    let highlighter = crate::Highlighter::new(detect("a.vue"));
    for (line, id) in [(1, "typescript"), (4, "css")] {
        let sel = winc_core::Selection::point(source.line_to_char(line));
        let (target, language) = highlighter.comment_scope(&source, sel, 16);
        assert_eq!(target, Some(sel));
        assert_eq!(language.id, id);
    }
}

/// WXML 中 `<wxs>` 的内容按脚本着色。
#[test]
fn wxml_embeds_wxs_as_script() {
    let (_, next) = lex("index.wxml", "<wxs module=\"m\">", LineState::Normal);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("wxs"));
    let (tokens, next) = lex("index.wxml", "var a = 1; </wxs><view>", next);
    assert_eq!(tokens[0], ("var".into(), TokenKind::Keyword));
    assert!(tokens.contains(&("wxs".into(), TokenKind::Tag)));
    assert_eq!(next, LineState::Normal);
}

#[test]
fn markdown_blocks_and_inlines() {
    let headings = |line: &str| texts("a.md", line, LineState::Normal, TokenKind::Heading);
    assert_eq!(headings("## Title"), ["## Title"]);
    // `#` 之后必须是空白，最多 6 个。
    assert!(headings("#hashtag").is_empty());
    assert!(headings("####### seven").is_empty());

    let (tokens, _) = lex(
        "a.md",
        "> - [x] *em* **bold** [a](http://b) <br> https://c.d.",
        LineState::Normal,
    );
    assert_eq!(
        tokens,
        vec![
            (">".into(), TokenKind::Keyword),
            ("-".into(), TokenKind::Keyword),
            ("[x]".into(), TokenKind::Keyword),
            ("*em*".into(), TokenKind::Emphasis),
            ("**bold**".into(), TokenKind::Strong),
            ("[a]".into(), TokenKind::Link),
            ("(http://b)".into(), TokenKind::String),
            ("<br>".into(), TokenKind::Tag),
            ("https://c.d".into(), TokenKind::Link),
        ]
    );
    // 单词内部的 `_` 与两侧有空格的 `*` 不是强调。
    let (tokens, _) = lex("a.md", "snake_case_name and 2 * 3 * 4", LineState::Normal);
    assert!(tokens.is_empty(), "{tokens:?}");
    assert_eq!(
        texts("a.md", "---", LineState::Normal, TokenKind::Keyword),
        ["---"]
    );
    // HTML 注释可以跨行。
    let (_, next) = lex("a.md", "<!-- a", LineState::Normal);
    assert!(next.is_quoted());
    let (tokens, _) = lex("a.md", "b --> *c*", next);
    assert_eq!(tokens[0], ("b -->".into(), TokenKind::Comment));
}

#[test]
fn nested_comments_attributes_and_escapes() {
    let (tokens, next) = lex("a.rs", "/* a /* b */ c */ fn f() {}", LineState::Normal);
    assert_eq!(tokens[0], ("/* a /* b */ c */".into(), TokenKind::Comment));
    assert_eq!(next, LineState::Normal);
    let (_, next) = lex("a.rs", "/* a /* b */", LineState::Normal);
    assert!(next.is_quoted());
    let (tokens, next) = lex("a.rs", "c */ fn g() {}", next);
    assert_eq!(tokens[0], ("c */".into(), TokenKind::Comment));
    assert_eq!(next, LineState::Normal);
    // C 的块注释不嵌套。
    let (tokens, _) = lex("a.c", "/* a /* b */ int x;", LineState::Normal);
    assert_eq!(tokens[0], ("/* a /* b */".into(), TokenKind::Comment));

    assert_eq!(
        texts(
            "a.rs",
            "#[derive(Debug)]",
            LineState::Normal,
            TokenKind::Variable
        ),
        ["derive"]
    );
    assert_eq!(
        texts(
            "a.rs",
            r#"let s = "a\u{1_F600}\n\x41";"#,
            LineState::Normal,
            TokenKind::Escape
        ),
        [r"\u{1_F600}\n\x41"]
    );
    // 原始字符串中没有转义序列。
    assert!(texts("a.py", r#"r"\d+""#, LineState::Normal, TokenKind::Escape).is_empty());
}

#[test]
fn comment_prefixes_end_with_a_space() {
    for (file, prefix) in [
        ("a.rs", "// "),
        ("a.py", "# "),
        ("a.sql", "-- "),
        ("a.ini", "# "),
        ("a.clj", "; "),
        ("a.erl", "% "),
        ("a.tex", "% "),
        ("a.bat", ":: "),
    ] {
        assert_eq!(detect(file).comment_prefix(), Some(prefix), "{file}");
    }
}

/// 回归：`if (…)` 之后的正则被当成除号，其中的引号开始字符串。
#[test]
fn regex_after_condition_parens() {
    let (tokens, _) = lex(
        "a.js",
        r#"if (ok) /a"b/.test(s); x = 1;"#,
        LineState::Normal,
    );
    assert_eq!(
        tokens,
        [
            ("if".into(), TokenKind::Keyword),
            (r#"a"b"#.into(), TokenKind::String),
            ("test".into(), TokenKind::Function),
            ("1".into(), TokenKind::Number),
        ],
    );
    // 其他右括号之后仍然是除号。
    let (tokens, _) = lex("a.js", "x = f(a) / 2 / g(b)", LineState::Normal);
    assert!(!tokens.iter().any(|(_, k)| *k == TokenKind::String));
}

#[test]
fn markdown_fences_highlight_by_language() {
    let (_, next) = lex("a.md", "```rust", LineState::Normal);
    let (tokens, next) = lex("a.md", "fn main() { /* a", next);
    assert_eq!(
        tokens,
        vec![
            ("fn".into(), TokenKind::Keyword),
            ("main".into(), TokenKind::Function),
            ("/* a".into(), TokenKind::Comment),
        ]
    );
    // 代码中的块注释跨行，代码块本身不结束。
    let (tokens, next) = lex("a.md", "b */ let x = 1; }", next);
    assert_eq!(tokens[0], ("b */".into(), TokenKind::Comment));
    let (_, next) = lex("a.md", "```", next);
    assert_eq!(next, LineState::Normal);

    // 扩展名、别名与带属性的信息字符串。
    for info in [
        "```py",
        "~~~python",
        "```js {1,3}",
        "```golang",
        "```c++",
        "```yml",
    ] {
        let (_, next) = lex("a.md", info, LineState::Normal);
        assert!(next.embedded_language().is_some(), "{info}");
    }
    // HTML 代码块中按标签着色。
    let (_, next) = lex("a.md", "```html", LineState::Normal);
    let (tokens, _) = lex("a.md", "<p class=\"a\">x</p>", next);
    assert_eq!(tokens[0], ("p".into(), TokenKind::Tag));

    // 代码块使用自身的起点分析首行分隔符。
    let (_, next) = lex("a.md", "```astro", LineState::Normal);
    let (_, next) = lex("a.md", "---", next);
    let (tokens, next) = lex("a.md", "/* note", next);
    assert_eq!(tokens, vec![("/* note".into(), TokenKind::Comment)]);
    let (tokens, _) = lex("a.md", "still note */", next);
    assert_eq!(tokens, vec![("still note */".into(), TokenKind::Comment)]);
}

#[test]
fn markdown_tables_and_setext_underlines() {
    let (tokens, _) = lex("a.md", "| a | `b|c` | **d** |", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("|".into(), TokenKind::Keyword),
            ("|".into(), TokenKind::Keyword),
            ("`b|c`".into(), TokenKind::String),
            ("|".into(), TokenKind::Keyword),
            ("**d**".into(), TokenKind::Strong),
            ("|".into(), TokenKind::Keyword),
        ]
    );
    assert_eq!(
        texts("a.md", "|:--|--:|", LineState::Normal, TokenKind::Keyword),
        ["|:--|--:|"]
    );
    assert_eq!(
        texts("a.md", "=====  ", LineState::Normal, TokenKind::Heading),
        ["=====  "]
    );
    // 正文中的竖线不是列分隔符。
    let (tokens, _) = lex("a.md", "a | b", LineState::Normal);
    assert!(tokens.is_empty(), "{tokens:?}");
}

#[test]
fn yaml_block_scalars() {
    let (tokens, next) = lex("a.yaml", "    run: |  # 脚本", LineState::Normal);
    assert_eq!(tokens[1], ("# 脚本".into(), TokenKind::Comment));
    let (tokens, next) = lex("a.yaml", "      echo \"it's\" # c", next);
    assert_eq!(
        tokens,
        vec![("echo \"it's\" # c".into(), TokenKind::String)]
    );
    let (tokens, next) = lex("a.yaml", "      key: value", next);
    assert_eq!(tokens, vec![("      key: value".into(), TokenKind::String)]);
    // 空行属于内容；与键同列的下一个键结束块标量。
    let (tokens, next) = lex("a.yaml", "", next);
    assert!(tokens.is_empty());
    let (tokens, next) = lex("a.yaml", "    env: x", next);
    assert_eq!(tokens[0], ("env".into(), TokenKind::Property));
    assert_eq!(next, LineState::Normal);

    // 列表项中的键、直接写在列表项上的块标量，以及带指示符的写法。
    for opener in ["  - run: >-", "  - |2"] {
        let (_, next) = lex("a.yaml", opener, LineState::Normal);
        let (tokens, _) = lex("a.yaml", "      command", next);
        assert_eq!(tokens, [("command".into(), TokenKind::String)]);
    }
    // 值中含 `|` 的不是块标量。
    let (_, next) = lex("a.yaml", "a: b|", LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn jsx_prose_quotes() {
    let (tokens, _) = lex(
        "a.jsx",
        r#"<p>He said "hi" and 'yo</p>; y = 2;"#,
        LineState::Normal,
    );
    assert!(
        !tokens.iter().any(|(_, k)| *k == TokenKind::String),
        "{tokens:?}"
    );
    assert!(tokens.contains(&("2".into(), TokenKind::Number)));
    // 关键字和标点之后仍然开始字符串。
    for line in [
        r#"import x from "y";"#,
        r#"return "s";"#,
        r#"case "k":"#,
        r#"f("x")"#,
        r#"const o = { a: "b" }"#,
        r#"declare module "m" {}"#,
    ] {
        let lang = if line.starts_with("declare") {
            "a.ts"
        } else {
            "a.js"
        };
        assert!(
            lex(lang, line, LineState::Normal)
                .0
                .iter()
                .any(|(_, k)| *k == TokenKind::String),
            "{line}"
        );
    }
}

#[test]
fn markdown_highlights_between_double_equals() {
    let (tokens, _) = lex("a.md", "a ==亮== 和 ==b== 与 == c ==", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("==亮==".into(), TokenKind::Emphasis),
            ("==b==".into(), TokenKind::Emphasis),
        ]
    );
    // 行内代码里的 `==` 是文字，`===` 不是高亮。
    let (tokens, _) = lex("a.md", "`==x==` a === b", LineState::Normal);
    assert!(tokens.iter().all(|(_, kind)| *kind == TokenKind::String));
    // 与预览的规则一致：三个以上的 `=` 不是标记，转义的不是标记，中间的行内代码不结束高亮，
    // 不成对的标记之后仍可开始一段。
    let marked = |line: &str| -> Vec<std::string::String> {
        let (tokens, _) = lex("a.md", line, LineState::Normal);
        (tokens.into_iter())
            .filter(|(_, kind)| *kind == TokenKind::Emphasis)
            .map(|(text, _)| text)
            .collect()
    };
    assert_eq!(marked("===x=="), [] as [&str; 0]);
    assert_eq!(marked("==a==="), [] as [&str; 0]);
    assert_eq!(marked("\\==a=="), [] as [&str; 0]);
    assert_eq!(marked("==a\\==b=="), ["==a\\==b=="]);
    assert_eq!(marked("==a `==` b=="), ["==a `==` b=="]);
    assert_eq!(marked("==a ==b=="), ["==b=="]);
    assert_eq!(marked("x == y 且 a==b==c"), ["==b=="]);
}
