//! `lexer` 模块的测试：各语言的 token、跨行状态、原始字符串与反引号转义、注释规则与键识别。

use super::*;
use crate::lang::detect;

mod astro;
mod http;
mod log;
mod template;

fn lex(file: &str, line: &str, state: LineState) -> (Vec<(String, TokenKind)>, LineState) {
    lex_as(detect(file), line, state)
}

/// 同 [`lex`]，直接指定语言（没有对应文件名的语言用）。
fn lex_as(
    language: &Language,
    line: &str,
    state: LineState,
) -> (Vec<(String, TokenKind)>, LineState) {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    let next = highlight_line(language, &chars, state, &mut tokens);
    assert_eq!(
        scan_line(language, line, state),
        next,
        "只推算状态时结果应一致"
    );

    let out = tokens
        .iter()
        .map(|t| (chars[t.start..t.end].iter().collect(), t.kind))
        .collect();
    (out, next)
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

    // `constructor` 在 ArkTS 中按关键字着色。
    let (tokens, _) = lex("Index.ets", "  constructor() {}", LineState::Normal);
    assert!(tokens.contains(&("constructor".into(), TokenKind::Keyword)));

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
    let (tokens, next) = lex("a.md", "# 注释 `x", open);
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
    assert_eq!(lex("a.md", "```", next).1, next);
    let (_, next) = lex("a.md", "~~~", next);
    assert_eq!(next, LineState::Normal);

    // 信息字符串中有反引号的是行内代码，不是代码块。
    let (_, next) = lex("a.md", "``` a ```", LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

/// 返回 `file` 中 `line` 里类别为 `kind` 的 token 文本。
fn texts(file: &str, line: &str, state: LineState, kind: TokenKind) -> Vec<String> {
    lex(file, line, state)
        .0
        .into_iter()
        .filter(|(_, k)| *k == kind)
        .map(|(s, _)| s)
        .collect()
}

#[test]
fn markup_tags_attributes_and_text() {
    let line = r#"<div class="a" id=x>Tom &amp; "Jerry" don't</div>"#;
    let (tokens, next) = lex("a.html", line, LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("div".into(), TokenKind::Tag),
            ("class".into(), TokenKind::Attribute),
            ("\"a\"".into(), TokenKind::String),
            ("id".into(), TokenKind::Attribute),
            ("x".into(), TokenKind::String),
            ("&amp;".into(), TokenKind::Escape),
            ("div".into(), TokenKind::Tag),
        ]
    );
    assert_eq!(next, LineState::Normal);

    // 属性跨行时状态停在标签内部。
    let (_, next) = lex("a.html", "<a", LineState::Normal);
    let (tokens, next) = lex("a.html", "  href=\"/\">x</a>", next);
    assert_eq!(tokens[0], ("href".into(), TokenKind::Attribute));
    assert_eq!(next, LineState::Normal);

    // XML 中没有内嵌脚本。
    let (_, next) = lex("a.xml", "<script>", LineState::Normal);
    assert_eq!(next, LineState::Normal);
}

#[test]
fn html_embeds_script_and_style() {
    let (_, next) = lex("a.vue", "<script setup lang=\"ts\">", LineState::Normal);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));
    let (_, next) = lex("a.vue", "const s = `a ${b}`; /* c", next);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));
    let (tokens, next) = lex("a.vue", "*/ </script><p>", next);
    assert_eq!(
        tokens,
        [
            ("script".into(), TokenKind::Tag),
            ("p".into(), TokenKind::Tag)
        ]
    );
    assert_eq!(next, LineState::Normal);
}

/// WXML 中 `<wxs>` 的内容按脚本着色。HTML 中的 `<wxs>` 是普通标签。
#[test]
fn wxml_embeds_wxs_as_script() {
    let (_, next) = lex("index.wxml", "<wxs module=\"m\">", LineState::Normal);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("wxs"));
    let source = "<wxs module=\"m\">\nmodule.exports = { count: 1 };\n</wxs><view>";
    let highlighted = crate::highlight_block(detect("index.wxml"), source);
    assert!(
        highlighted[1]
            .iter()
            .any(|token| token.kind == TokenKind::Number)
    );
    assert!(
        highlighted[2]
            .iter()
            .any(|token| token.kind == TokenKind::Tag)
    );
    let (_, state) = lex("index.html", "<wxs>", LineState::Normal);
    assert!(state.embedded_language().is_none());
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
fn language_specific_strings_and_comments() {
    // PHP 的 here 文档可用缩进的结束行，结束标记后可接分号。
    let (_, next) = lex("a.php", "echo <<<EOT", LineState::Normal);
    let (_, next) = lex("a.php", "  EOT;", next);
    assert_eq!(next, LineState::Normal);
    // LaTeX 的命令、`\%` 转义和数学公式。
    let (tokens, _) = lex("a.tex", r"\emph{a} 50\% $x$ % c", LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            (r"\emph".into(), TokenKind::Keyword),
            ("$x$".into(), TokenKind::String),
            ("% c".into(), TokenKind::Comment),
        ]
    );
}

#[test]
fn comment_prefixes_end_with_a_space() {
    for (file, prefix) in [
        ("a.rs", "// "),
        ("a.py", "# "),
        ("a.sql", "-- "),
        ("a.clj", "; "),
        ("a.erl", "% "),
        ("a.tex", "% "),
        ("a.bat", ":: "),
    ] {
        assert_eq!(detect(file).comment_prefix(), Some(prefix), "{file}");
    }
}

#[test]
fn markdown_fences_highlight_by_language() {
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

    // Astro 代码块同样识别开头的 frontmatter。
    let (_, next) = lex("a.md", "```astro", LineState::Normal);
    let (tokens, next) = lex("a.md", "---", next);
    assert_eq!(tokens, vec![("---".into(), TokenKind::Decorator)]);
    // 跨行的块注释也保持在 frontmatter 中，后面的代码仍按 TypeScript 着色。
    let (_, next) = lex("a.md", "/* note", next);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));
    let (_, next) = lex("a.md", "---", next);
    let (tokens, _) = lex("a.md", "<p>", next);
    assert_eq!(tokens[0], ("p".into(), TokenKind::Tag));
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

#[test]
fn shell_variables_in_code_and_strings() {
    let (tokens, _) = lex(
        "a.sh",
        "echo $HOME ${PATH} $1 $? \"$USER/x\" '$NO' $(pwd)",
        LineState::Normal,
    );
    assert_eq!(
        tokens,
        vec![
            ("echo".into(), TokenKind::Builtin),
            ("$HOME".into(), TokenKind::Variable),
            ("${PATH}".into(), TokenKind::Variable),
            ("$1".into(), TokenKind::Variable),
            ("$?".into(), TokenKind::Variable),
            ("\"".into(), TokenKind::String),
            ("$USER".into(), TokenKind::Variable),
            ("/x\"".into(), TokenKind::String),
            ("'$NO'".into(), TokenKind::String),
            ("pwd".into(), TokenKind::Builtin),
        ]
    );
}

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
    let mut state = LineState::Normal;
    for line in [r#"x="$(cat <<'EOF'"#, "(", "EOF", r#")""#] {
        state = lex("a.sh", line, state).1;
    }
    assert_eq!(state, LineState::Normal);
    assert_eq!(
        texts("a.sh", r#"printf '%s\n' "$x""#, state, TokenKind::Builtin),
        ["printf"]
    );

    let (tokens, next) = lex("a.sh", "cat <<EOF | grep x # c", LineState::Normal);
    assert_eq!(tokens[0], ("<<EOF".into(), TokenKind::Keyword));
    assert_eq!(tokens.last(), Some(&("# c".into(), TokenKind::Comment)));
    let body = next;
    assert!(body.is_quoted());

    // 内容中的撇号与反引号不影响之后的行，变量单独着色。
    let (tokens, next) = lex("a.sh", "Don't `run` $HOME", body);
    assert_eq!(
        tokens,
        vec![
            ("Don't `run` ".into(), TokenKind::String),
            ("$HOME".into(), TokenKind::Variable),
        ]
    );
    assert_eq!(next, body);
    // 只有与结束标记完全相同的行才结束 here 文档。
    let (_, next) = lex("a.sh", " EOF", body);
    assert_eq!(next, body);
    let (tokens, next) = lex("a.sh", "EOF", body);
    assert_eq!(tokens, vec![("EOF".into(), TokenKind::Keyword)]);
    assert_eq!(next, LineState::Normal);

    // 带引号的结束标记禁止展开内容中的变量。`<<-` 允许结束行用制表符缩进。
    let (_, body) = lex("a.sh", "cat <<-'END'", LineState::Normal);
    let (tokens, _) = lex("a.sh", "$HOME", body);
    assert_eq!(tokens, vec![("$HOME".into(), TokenKind::String)]);
    let (_, next) = lex("a.sh", "\t\tEND", body);
    assert_eq!(next, LineState::Normal);

    // here 字符串与算术左移不是 here 文档。
    for line in ["cat <<< \"$x\"", "echo $((1 << 2))"] {
        let (_, next) = lex("a.sh", line, LineState::Normal);
        assert_eq!(next, LineState::Normal, "{line}");
    }
}

// 目标名单独着色，配方中只识别 Make 展开式和命令前缀。
#[test]
fn makefile_targets_variables_and_directives() {
    let tokens = make_tokens("all: $(OUT) build");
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
    let tokens = make_tokens("\t$(CC) -o $@ $^ $(SRC:.c=.o) $$HOME");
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
    let tokens = make_tokens("FILES := $(shell ls)");
    assert!(tokens.contains(&("shell".into(), TokenKind::Function)));
    assert!(tokens.iter().all(|(text, _)| text != "ls"));
    let tokens = make_tokens("ifeq ($(OS),Darwin)");
    assert_eq!(tokens[0], ("ifeq".into(), TokenKind::Keyword));
    let tokens = make_tokens("%.o: %.c");
    assert!(tokens.contains(&("%".into(), TokenKind::Builtin)));
    assert!(tokens.contains(&(".o".into(), TokenKind::Function)));
}

fn make_tokens(line: &str) -> Vec<(String, TokenKind)> {
    let chars: Vec<_> = line.chars().collect();
    crate::highlight_block(detect("Makefile"), line)[0]
        .iter()
        .map(|token| (chars[token.start..token.end].iter().collect(), token.kind))
        .collect()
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
    let rows = crate::highlight_block(detect("Makefile"), &lines.join("\n"));
    for ((line, row), expected) in lines.into_iter().zip(rows).zip(expected) {
        let actual: Vec<_> = row
            .iter()
            .map(|token| (&line[token.start..token.end], token.kind))
            .collect();
        assert_eq!(actual, *expected, "{line}");
    }
}

#[test]
fn shell_quotes_nest_inside_substitutions() {
    // 代码中转义的引号不开始字符串。
    let (tokens, next) = lex("a.sh", r#"sed "s/a/b/" \" x"#, LineState::Normal);
    assert_eq!(tokens, vec![(r#""s/a/b/""#.into(), TokenKind::String)]);
    assert_eq!(next, LineState::Normal);

    // 命令替换中嵌套的引号不结束外层的字符串，命令替换内部按代码着色。
    let (tokens, next) = lex("a.sh", r#"v="$(cat "$f") end""#, LineState::Normal);
    assert_eq!(
        tokens,
        vec![
            ("\"$(".into(), TokenKind::String),
            ("\"".into(), TokenKind::String),
            ("$f".into(), TokenKind::Variable),
            ("\") end\"".into(), TokenKind::String),
        ]
    );
    assert_eq!(next, LineState::Normal);

    // `${…}` 中嵌套的引号和花括号不提前结束变量。
    let (tokens, next) = lex("a.sh", r#"echo "${d#"${t}"/}" x"#, LineState::Normal);
    assert_eq!(tokens[2], (r#"${d#"${t}"/}"#.into(), TokenKind::Variable));
    assert_eq!(next, LineState::Normal);
}

#[test]
fn shell_arithmetic_shift_is_not_a_heredoc() {
    for line in ["echo $((a<<b))", "(( x <<= 2 ))", "y=$(( (a << b) + 1 ))"] {
        let (_, next) = lex("a.sh", line, LineState::Normal);
        assert_eq!(next, LineState::Normal, "{line}");
    }
    // 算术括号之后的 here 文档仍然识别。
    let (_, next) = lex("a.sh", "echo $((1+2)); cat <<EOF", LineState::Normal);
    assert!(next.is_quoted());
    assert_eq!(lex("a.sh", "EOF", next).1, LineState::Normal);
}

#[test]
fn sql_quoted_names_and_strings() {
    // SQL 中双引号与反引号括起标识符。单引号字符串中的 `''` 表示一个引号，反斜杠不转义。
    let (tokens, _) = lex(
        "a.sql",
        r#"SELECT "c", `t` FROM x WHERE a = 'it''s' AND b = 'C:\'"#,
        LineState::Normal,
    );
    assert!(tokens.contains(&("\"c\"".into(), TokenKind::Property)));
    assert!(tokens.contains(&("`t`".into(), TokenKind::Property)));
    assert!(tokens.contains(&("'it''s'".into(), TokenKind::String)));
    assert!(tokens.contains(&(r"'C:\'".into(), TokenKind::String)));
}

#[test]
fn cmake_bracket_comments_continue() {
    // CMake 的括号注释。
    let (_, next) = lex("a.cmake", "#[=====[.rst:", LineState::Normal);
    assert!(next.is_quoted());
}
