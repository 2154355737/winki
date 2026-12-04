//! 各语言的字面量、跨行字符串与注释。

use super::*;

#[test]
fn language_specific_strings_and_comments() {
    // Lua 的长字符串与长注释。
    let (_, next) = lex("a.lua", "local s = [==[a", LineState::Normal);
    assert!(next.is_quoted());
    let (_, next) = lex("a.lua", "]] ]==] --[[ c", next);
    assert!(next.is_quoted());
    // CMake 的括号注释。
    let (_, next) = lex("a.cmake", "#[=====[.rst:", LineState::Normal);
    assert!(next.is_quoted());
    // Ruby、Perl 的块注释只在行首开始和结束。
    let (_, next) = lex("a.rb", "=begin", LineState::Normal);
    assert!(next.is_quoted());
    let (_, next) = lex("a.rb", " =end", next);
    assert!(next.is_quoted());
    let (_, next) = lex("a.rb", "=end", next);
    assert_eq!(next, LineState::Normal);
    // Ruby 的 here 文档：结束标记之后可以紧跟方法调用；`a << b` 是运算符。
    let (_, next) = lex("a.rb", "sql = <<~SQL.strip", LineState::Normal);
    let (tokens, next) = lex("a.rb", "    SELECT 1", next);
    assert_eq!(tokens, [("    SELECT 1".into(), TokenKind::String)]);
    let (_, next) = lex("a.rb", "  SQL", next);
    assert_eq!(next, LineState::Normal);
    let (_, next) = lex("a.rb", "arr << item", LineState::Normal);
    assert_eq!(next, LineState::Normal);
    // Ruby 的百分号字面量可以跨行，内部括号配对。
    let source = ropey::Rope::from_str("re = %r{a{2}\n}x\nx");
    let mut highlighter = crate::Highlighter::new(detect("a.rb"));
    assert!(highlighter.prepare(&source, 2, usize::MAX));
    assert_eq!(highlighter.known_quoted(1), Some(true));
    assert_eq!(highlighter.known_quoted(2), Some(false));
    assert_eq!(
        texts(
            "a.rb",
            "f(:ok, :`, @a, $`)",
            LineState::Normal,
            TokenKind::Variable
        ),
        ["@a"]
    );
    // PHP 的 here 文档：结束行可以缩进，之后紧跟 `;`。
    let (_, next) = lex("a.php", "echo <<<EOT", LineState::Normal);
    let (_, next) = lex("a.php", "  EOT;", next);
    assert_eq!(next, LineState::Normal);
    // PowerShell 的转义字符是反引号，here 字符串可以跨行。
    assert_eq!(
        texts("a.ps1", r#""a`"b""#, LineState::Normal, TokenKind::Escape),
        ["`\""]
    );
    let (_, next) = lex("a.ps1", "$h = @\"", LineState::Normal);
    assert!(next.is_quoted());
    // C# 的逐字字符串：`""` 是引号，反斜杠不转义。
    assert_eq!(
        texts(
            "a.cs",
            r#"@"C:\d""q" x"#,
            LineState::Normal,
            TokenKind::String
        ),
        [r#"@"C:\d"#, "q\""]
    );
    // Zig 的多行字符串行、Haskell 的嵌套块注释与批处理的变量。
    assert_eq!(
        texts("a.zig", r"    \\line", LineState::Normal, TokenKind::String),
        [r"\\line"]
    );
    let (_, next) = lex("a.hs", "{- a {- b -}", LineState::Normal);
    assert!(next.is_quoted());
    assert_eq!(
        texts(
            "a.bat",
            "echo %~dp0 %%i !x! %PATH%",
            LineState::Normal,
            TokenKind::Variable
        ),
        ["%~dp0", "%%i", "!x!", "%PATH%"]
    );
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
