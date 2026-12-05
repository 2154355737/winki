# 语言定义

每种内置语言的元数据保存在 `languages/<id>.syntax`，`order.txt` 指定语言的先后。
`cargo xtask syntax` 将文件类型、注释符和编辑元数据写入 `src/lang/generated.rs`。
内置定义用 `limn` 指令指定语法函数，首次分析时才初始化该语法。
`cargo xtask syntax --check` 检查生成的元数据是否最新。

## 增加一种内置语言

1. 写 `languages/<id>.syntax`，用 `limn 函数名` 选用语法。
2. 需要排在特定位置时在 `order.txt` 中列出，否则按 id 排在最后。
3. 运行 `cargo xtask syntax` 更新元数据。

## 规则定义格式

顶格的行是指令，缩进的行属于上一条 `mode`、`fragment` 或 `keywords`。`#` 开始注释。
正则写在 `/…/` 中，正则中的斜线写成 `\/`。

```text
language example              # id
name Example
extensions example
files Makefile                # 完整文件名
prefixes Dockerfile.          # 文件名开头
interpreters node deno        # `#!` 中的解释器
comment line //
comment block /* */ nested

keywords keyword              # 用 replace 替换继承来的同类组
  as async await …
role word capitalized -> type          # 角色推断：首字母大写且含小写字母
role word before ( -> function         # 后一个 token 以 `(` 开头
role word after let set -> variable    # 前一个 token 是 `let` 或 `set`
role string before : -> property       # 后一个 token 以 `:` 开头

mode code                     # 第一个模式是起始模式
  @spaces                     # 展开片段
  /b?r#*"/   string push raw delim "br\"" "\"$"
  /[A-Za-z_][A-Za-z0-9_]*/   word        # 按关键字表分类
mode raw kind string until-delim         # 延续到动态定界符

fragment spaces
  /[ \t]+/                    skip
```

内置定义用 `limn 函数名` 选用语法。可用 `role word capitalized -> type`
将普通标识符中首字母大写且含小写字母的名字着色为类型。例如：

```text
language rust
name Rust
extensions rs
comment line //
comment block /* */ nested
limn rs
role word capitalized -> type
```

用 `extends <id>` 继承另一份规则定义。同名模式中本语言的规则排在父语言的之前，片段可以覆盖。
文件类型不继承，注释符与编辑元数据写出的替换父语言的，没有写出的沿用。

**编辑元数据**：`name-chars`、`name-sigils`、`name-suffixes`（名字中间、开头、末尾可以有的字符），
`indent-after`（行末是这些字符时回车多缩进）、`tag-indent`（开始标签之后多缩进）、`indent-unit`，
`surround`（包围选区的字符），`long-bracket-comments`（长注释的开头），`string-prefixes`（可以直接
接起始引号的字符串前缀，如 `f`、`rb`，不区分大小写），`ignore-case`（关键字与名字不区分大小写），
`editor` 之后列出 `single-quotes`、`backticks`、`triple-quotes`（引号的自动配对）、
`cjk-pairs`（中文标点的自动配对）、`names-in-strings`（字符串中的名字算作用法）。

**类别**：`text skip word keyword builtin type string escape number comment function decorator
property variable tag attribute heading emphasis strong link inserted deleted warning separator interpolation`。

**规则的动作**（每条至多一个）：

| 动作 | 含义 |
|---|---|
| `push 模式` / `pop` / `switch 模式` | 进入、退出、替换模式 |
| `open` / `close` | 当前模式的括号计数加一、减一，计数为零时 `close` 退出 |
| `embed 语言` | 嵌入另一种语言，直到定界符 |
| `embed-info` | 嵌入信息字符串指明的语言（代码块的围栏） |

**规则的选项**：

| 选项 | 含义 |
|---|---|
| `delim "去除" "模板"` | 动态定界符：匹配文字去掉两端的指定字符后代入模板的 `$` |
| `delim-run` | 定界符取开头同一字符的连续部分（围栏） |
| `delim-line` | 定界符只在独占一行时结束 |
| `next-line` | 进入的模式从下一行开始（here 文档。一行有多个时第一个生效） |
| `ahead N` / `ahead /正则/` | 之后的部分只用于判断，不属于本 token |
| `lead N` / `lead /正则/` | 开头的部分按普通文本着色 |
| `lead-space` | 开头的空白不着色 |
| `else 类别` | `word` 规则中不是关键字的名字的类别（选择器中的元素名） |
| `if-not-value` | 前一个 token 不是值时启用（区分正则与除号） |
| `value` / `not-value` | 本 token 是否算作值。与 `close` 合用时只在退出模式时生效 |

**模式的选项**：

| 选项 | 含义 |
|---|---|
| `kind 类别` | 没有规则匹配的字符的类别 |
| `eol-pop` | 行尾退出 |
| `fallthrough` | 没有规则匹配时不消耗字符，退回上一层 |
| `base 模式` | 本模式的规则之后再试另一个模式的规则 |
| `until-delim` | 延续到动态定界符。`line` 独占一行，`indent` 可缩进，`prefix` 之后可有文字 |
| `close 类别` | 定界符的类别 |

## 用户自定义的语言（设计，尚未实现）

上面的规则格式保留给运行时定义。运行时拟在后台编译规则，首次需要着色时才开始编译。
