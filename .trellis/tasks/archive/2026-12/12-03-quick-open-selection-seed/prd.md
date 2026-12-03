# 快速打开预填选区文字

## Goal

在编辑区选中一段文字后按「快速打开」的快捷键（`⌘P` / `⌃P` / `⌃E`），面板的查询输入框自动带上
选区文字，并按它筛选文件；选中文字即刻可键入替换。没有选区时行为完全不变（列出最近打开的文件）。

## 背景与现状

- 快捷键 `Action::QuickOpen`（`crates/winc-app/src/keymap/presets.rs` 的 `Global` 行：`cmd+p`、
  `ctrl+p`、`ctrl+e`）经 `crates/winc-app/src/app/input/actions.rs:97` 落到
  `open_picker()` → `open_file_picker(false)`，
  后者在 `crates/winc-app/src/app/workspace/picker.rs:148` 无条件 `input.set_text("")`。
- 仓库已有「选区预填查询」的惯例：`crates/winc-app/src/app/editor/find.rs:78` 的 `search_seed()`
  优先取选区文字、无选区时取光标所在的词，并限制「选区单行且少于 200 字符」「无选区时词只含字母、
  数字、下划线」「范围 ≥1024 字符放弃」；`files_search_seed()`（`find.rs:67`）在其外包一层焦点判断
  （`Focus::Editor` / `Search` / `Replace`），供「在文件中查找」
  （`workspace/global.rs:488`）和查找对话框（`workspace/search_dialog.rs:214`）使用。
- `TextField::set_text` 自带全选（`crates/winc-app/src/field.rs:433`），预填后键入即替换整段查询。

## Requirements

- **R1** 焦点在编辑区、当前文档的选区非空且满足 `search_seed` 的长度/单行限制时，`open_file_picker(false)`
  用选区文字预填查询，并立即按它刷新结果（现有调用链末尾的 `picker_refresh()` 已覆盖）。
- **R2** 不满足 R1 时保持现状：查询清空、列出最近打开的文件。
- **R3** 只作用于「快速打开」面板；「打开最近的文件」（`open_file_picker(true)`）不预填。
- **R4** 不做额外转义或清洗：选区文字原样成为查询，`文件:行:列` 等既有查询语法照旧生效。
- **R5** 预填后查询处于全选状态（由 `TextField::set_text` 保证），连续键入直接替换，无需先删除。

## Acceptance Criteria

- **AC1** 在 `src/main.rs` 选中 `config` 后调用 `open_picker()`：`picker.input.text() == "config"`，
  且 `picker_refresh()` 后的命中文件均与 `config` 匹配。
- **AC2** 无选区（仅光标）时调用 `open_picker()`：`picker.input.text()` 为空，`picker.recent`
  仍按最近打开的文件排列（与改动前一致）。
- **AC3** 选中超过 200 字符或跨行的文字后调用 `open_picker()`：输入框为空（不预填）。
- **AC4** 「打开最近的文件」入口在有选区时仍不预填。
- **AC5** 新增的回归测试与既有 `picker`、`search_dialog`、`navigation` 测试全部通过；
  `cargo fmt --check` 与 `cargo clippy` 无新增告警。

## Out of Scope

- 不改变「无选区时取光标所在词」的行为（`⌘P` 不做这个词级预填，避免只按 `⌘P` 跳文件时列表被意外筛住）。
- 不作用于命令面板（`>`）、符号列表（`@`）、分支/位置选择器、Vim 列表、远端选择器等面板的其它列表模式。
- 不加设置项（`winc-config`）开关，不写 README/官网文档。
- 不处理 Vim 寄存器、终端选区、文件树多选等其它来源。

## Decisions

- **只对真实选区预填（用户确认）**：与「在文件中查找」相比不去预填光标所在的词，理由是 `⌘P` 的
  主用途是跳文件，无选区时的词级预填会改变高频路径。
- **复用 `search_seed` 的规则而不是新写一套**：上限与边界行为已经过调参并有测试覆盖。
- **本任务与产品型号无关**（仓库无知识库、无型号概念），任务记录不设 `product_model`。

## Risks / 已知边界

- 选区文字恰为 `foo:12` / `a.rs#L10` 时会被面板既有的位置语法解释成跳转（R4 接受，属既有语法）。
- 选区含前后空白时原样进入输入框，但 `file_query` 会 `trim`，匹配不受影响。
- 只覆盖编辑区文本选区：Markdown 预览、只读 diff 的选区、终端选区、文件树多选都不预填
  （`search_seed` 里预览/只读 diff 的分支需要 `doc.selection` 非空才会走到，本次没有放宽这个入口）。
- 焦点不在编辑区（文件树、终端、各种面板）时不预填。

## 验证

- `cargo test -p winc-app`：1376 passed，34 ignored，0 failed（含新增的
  `quick_open_prefills_the_selected_text`）。
- `cargo clippy -p winc-app --all-targets`：通过，无新增告警（仅既有 `needless_range_loop`）。
- `cargo fmt --all`：已格式化。

## Spec 依据

- `.trellis` 首轮接入（`task.py ensure-project`），仓库内无知识库子仓库（无 `starnet_knowledge/`、
  无 `.gitmodules`），spec 落到 `.trellis/spec/`。
- 代码依据：`crates/winc-app/src/app/workspace/picker.rs`、`crates/winc-app/src/app/editor/find.rs`、
  `crates/winc-app/src/app/input/actions.rs`、`crates/winc-app/src/app/snapshot/workspace/picker.rs`。
