# 设计：Git 日志文件树全部展开 / 全部收起

## 架构与边界

改动落在两个视图共用的「文件列表标题行」与 `FileFolds` 状态，不引入新的持久化状态、后台任务或设置项。

- 视图：`crates/winc-app/src/view/git/log/files.rs::draw_files_title` 改为返回标题行内三个按钮的位置（平铺/树切换、全部展开、全部收起），由两个调用方分别登记 hit。
- 调用方：`view/git/log/files.rs::draw_files`（提交详情栏）与 `view/diff/files.rs::draw_list`（差异文件栏）。
- 状态：`app/git/log/details.rs::FileFolds` 增加 `expand_all(id)` / `collapse_all(id, dirs)`；集合变化时 `version` 自增，`RowsKey.folds` 变化使行缓存失效。
- 动作：`App` 增加两对方法（详情栏、文件栏各一对）；点击时用纯函数 `log_file_rows` 枚举「完全展开后的目录键」写入折叠集合，并清掉进行中的 `details_fold` / `panel_fold`。
- 交互：`LogTarget` / `DiffTarget` 各加 `FilesExpandAll`、`FilesCollapseAll` 两个枚举值，`press_log` / `press_diff` 分发；`Hover::has_tooltip`、`view/tooltip.rs::log_tip`、`view/workspace/panel.rs` 的分支提示补上新目标。
- 文案：`git-log-files-expand-all` / `git-log-files-collapse-all`（zh-CN、en-US 的 `git.ftl`）。

## 数据流

绘制：`draw_files`/`draw_list` 先取当前行 → 由行算出可用状态 → `draw_files_title` 画按钮 → hits 记录 `FilesExpandAll`/`FilesCollapseAll`。

点击：`press_log`/`press_diff` → `App::expand_log_details_dirs`/`collapse_log_details_dirs`（或 `expand_log_files_dirs`/`collapse_log_files_dirs`）→ `FileFolds` 更新（version +1）→ 下一次绘制 `log_file_rows_of`/`log_files_rows` 缓存 miss 重排 → `request_redraw`。

「全部收起」的目录键来源：对当前文件组调用 `log_file_rows(root, files, shape, &HashSet::new())`（完全展开）并筛出所有 `LogFileRow::Dir{dir}`。只在点击时算一次，O(n log n)，n 为改动文件数；不走 `rows_cache`（单行缓存，临时清空折叠再恢复会污染缓存）。

## 按钮布局

标题行右端从右到左：平铺/树切换（位置不变）、全部收起、全部展开；按钮 24×24、间隔 2px（同合并差异工具栏）。统计文字「更改了 N 个文件 +A −D」裁剪到最左按钮左侧 4px。

可用状态取自当前行（O(行数)，不重排）：`has_open` = 存在 `Dir{open:true}`，`has_folded` = 存在 `Dir{open:false}`，`has_dirs` = 存在任何 `Dir`。`has_dirs == false` 时不画两个按钮；否则按 `has_folded`/`has_open` 决定是否置灰（置灰用 `p.text_dim`，不铺悬停底色，不产生可点击命中也可以保留命中——统一保留命中，点击为空操作）。

## 兼容性与迁移

- 纯 UI 计算，不写状态文件，不影响 `commit_tree`/`log_files_tree`/`diff_files_tree` 等已有持久化项。
- 单目录折叠、`PanelFold` 动画、键盘文件导航、滚动沿用原逻辑；全量操作为「直接到位」。
- 无平台与 Git 版本差异。

## 权衡与回滚

- 两个按钮比单按钮多占 48px：按用户选择，换来两个动作随时可用；窄栏统计文字被裁剪而不是压住按钮。
- 全量收起不做整行动画：与提交视图 `set_all_commit_collapsed` 一致，避免一次动画大量行。
- 回滚：只动视图/状态/文案若干文件，无数据迁移；单次提交内可整体回退。

## 验证

- 单元：`FileFolds::expand_all`/`collapse_all` 的集合与版本号行为、按组 id 隔离。
- 离屏：详情栏与差异文件栏各一组全量展开/收起断言（含置灰用的 `has_open`/`has_folded` 推导）。
- 人工（可选）：`#[ignore]` 的日志截图测试，检查标题行不重叠。
