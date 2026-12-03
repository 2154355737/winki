# 实施清单

## 1. 状态：折叠集合的全量操作

`crates/winc-app/src/app/git/log/details.rs`

- `FileFolds` 增加 `expand_all(&mut self, id: &str)` 与 `collapse_all(&mut self, id: &str, dirs: impl IntoIterator<Item = String>)`：
  - 与 `toggle` / `reveal` 相同，先按 `id` 切换文件组（换组时清空集合）；
  - 集合实际变化时才 `version += 1`；
  - 单测覆盖「换组、已全展开再展开、已全收起再收起」。
- 在 `toggle_log_details_dir` 附近增加：
  - `pub(in crate::app) fn expand_log_details_dirs(&mut self)`；
  - `pub(in crate::app) fn collapse_log_details_dirs(&mut self)`；
  - 二者用 `log_shown_files()` + `log_details_shape()` + `active_log_root()`，以纯函数 `log_file_rows(..., &HashSet::new())` 得到全部目录键，写入 `self.git.log.details_folds`，清 `self.git.log.details_fold = None`，`request_redraw()`。

## 2. 状态：差异文件栏

`crates/winc-app/src/app/git/log/tree.rs`

- 增加 `expand_log_files_dirs` / `collapse_log_files_dirs`：用 `git.log.tree.source` 的 `files`/`root`/`id()` 与 `diff_files_shape()` 算目录键，写 `git.log.files.folds`，清 `git.log.panel_fold = None`，`request_redraw()`。

## 3. 视图：共用标题行

`crates/winc-app/src/view/git/log/files.rs`

- 新增 `pub(in crate::view) struct FilesTitle { layout: Rect, expand: Option<Rect>, collapse: Option<Rect> }`（或等价元组），`draw_files_title` 返回它：
  - 树形时在最左按钮左侧按 24px 间距排「全部展开」「全部收起」，图标用 `icons::expand_all` / `icons::collapse_all`；
  - 由新增入参 `(has_dirs, has_open, has_folded)` 决定画不画、是否置灰；
  - 统计文字先算按钮位置，再裁剪到最左按钮左侧 4px。
- `draw_files`：先取行（`fold` 动画中取动画行），据此算 `has_dirs/has_open/has_folded`，再 `draw_files_title`；把 `expand`/`collapse` 登记为 `LogTarget::FilesExpandAll` / `LogTarget::FilesCollapseAll`。

`crates/winc-app/src/view/diff/files.rs`

- 已有 `rows`，同样计算三个布尔、调用新签名、登记 `DiffTarget::FilesExpandAll` / `DiffTarget::FilesCollapseAll`。

## 4. 目标枚举与分发

- `crates/winc-app/src/app/git/log.rs`：`LogTarget` 加 `FilesExpandAll`、`FilesCollapseAll`；`press_log` 分发到 `expand_log_details_dirs` / `collapse_log_details_dirs`。
- `crates/winc-app/src/app/diff.rs`：`DiffTarget` 加同名两项；`press_diff` 分发到 `expand_log_files_dirs` / `collapse_log_files_dirs`。

## 5. 悬停提示与文案

- `crates/winc-app/src/app/hover.rs`：`has_tooltip` 的 `Hover::Log(...)`、`Hover::Diff(...)` 两个列表加入新变体。
- `crates/winc-app/src/view/tooltip.rs::log_tip`：对两个新目标返回其 hit 矩形与文案。
- `crates/winc-app/src/view/workspace/panel.rs`：`Hover::Diff` 的提示分支加两个新目标。
- `crates/winc-i18n/locales/zh-CN/git.ftl`、`en-US/git.ftl`：加 `git-log-files-expand-all`、`git-log-files-collapse-all`。

## 6. 测试

- `crates/winc-app/src/app/git/log/tests.rs`：`FileFolds::expand_all/collapse_all` 单元测试（版本号、换组、幂等）。
- `crates/winc-app/src/app/snapshot/git/log_details.rs`：
  - 在测试仓库里做一个改动文件跨 `src/...`、`docs/...` 的提交，打开日志选中它；
  - 点 `LogTarget::FilesCollapseAll` 后断言只剩顶层目录（无 `open:true` 的 `Dir`）且文件行数减少；点 `FilesExpandAll` 后断言所有 `Dir` 都 `open:true`；
  - 打开一个文件进差异标签，`paint` 后点 `DiffTarget::FilesCollapseAll` / `FilesExpandAll`，断言 `app.log_files_rows()` 同样变化；
  - 断言平铺模式下不产生这两个 hit。

## 7. 验证命令

```bash
cd /mnt/_disk1/code/Winc
cargo fmt --check
cargo test -p winc-app --lib app::git::log
cargo test -p winc-app --lib app::snapshot::git::log   # 以实际测试过滤名为准
cargo clippy -p winc-app --all-targets
```

（构建耗时较长，可先 `cargo check -p winc-app` 再跑测试；快照截图测试带 `#[ignore]`，需要时手动跑。）

## 质量检查（2026-12-03 已执行）

- `cargo fmt --check`：通过。
- `cargo check -p winc-app --all-targets`：通过。
- `cargo test -p winc-app --lib`：1377 passed，0 failed，34 ignored（含新增的 `file_folds_expand_and_collapse_all_dirs` 与 `the_log_file_trees_expand_and_collapse_all_dirs`）。
- `cargo test -p winc-i18n`：9 passed（含各语言键一致性与源码引用校验）。
- `cargo clippy -p winc-app --all-targets`：只有仓库既有的告警（未使用的工作区依赖、既有循环写法），本次改动无新增告警。
- 人工截图（`WINC_SNAPSHOT_DIR=/tmp/winc-shots` 产出）：`git-log-files-fold-all.png`、`git-diff-files-fold-all.png`，确认标题行「更改了 N 个文件 +A −D」与三个按钮不重叠、全展开时「全部展开」正确置灰。

## 风险文件 / 回滚点

- `view/git/log/files.rs::draw_files_title` 被两处调用：签名改后必须同时改 `view/git/log/files.rs::draw_files` 与 `view/diff/files.rs::draw_list`，否则编译失败（可及时发现）。
- `app/hover.rs::has_tooltip`、`view/tooltip.rs::log_tip`、`view/workspace/panel.rs` 是「漏加不报错」的清单，靠离屏断言 hits 与人工悬停确认。
- 回滚：整任务只动上述文件，`git revert` 一次提交即可。
