# Git 日志文件树支持全部展开与全部收起

## Goal

在 Git 日志的提交详情栏、以及从日志打开的差异标签左侧文件栏中，按目录树展示的改动文件列表支持一键「全部展开」「全部收起」，不必再逐个点击目录。

用户价值：提交改动跨多个目录（尤其深层 `src/...` 结构）时，逐级点开目录需要多次点击；全部收起便于先看顶层目录分布，全部展开便于直接定位文件。

## Background（已确认事实）

- 两个视图共用同一套文件列表：标题行由 `draw_files_title` 画（`crates/winc-app/src/view/git/log/files.rs:220`，「更改了 N 个文件 +A −D」+ 右端平铺/树切换按钮），各行由 `draw_file_list` 画。
- 树的排法在 `log_file_rows`（`crates/winc-app/src/app/git/log/details.rs:151`）；当前收起（折叠）的目录记在 `FileFolds`（`details.rs:79`），按文件组 id（提交 oid，或比较的两个版本 `from..to`）隔离，目录键为相对仓库根目录的路径（`compact_folders` 时是合并后的多级路径）。
- 两处折叠状态各记各的：详情栏 `git.log.details_folds`（`details.rs:547`），差异文件栏 `git.log.files.folds`（`crates/winc-app/src/app/git/log/tree.rs:41`）。
- 点击目录（`LogTarget::FilesDir` / `DiffTarget::FilesDir`）目前只切换一个目录（`app/git/log.rs:1222`、`app/diff.rs:386`），并播放 `PanelFold` 动画。
- 侧栏提交视图的「全部展开/全部折叠」（`app/git/commit/menu.rs`、`commit/state.rs::collapse_all`）只作用于工作区改动，不涉及日志的改动文件树，不是本需求的落点。
- 可复用图标：`icons::expand_all`（`crates/winc-app/src/icons/search.rs:224`）、`icons::collapse_all`（`crates/winc-app/src/icons.rs:485`）；按钮底色 `draw_button`（`crates/winc-app/src/view.rs:852`）。
- 文案在 `crates/winc-i18n/locales/{zh-CN,en-US}/git.ftl`，编译时嵌入（`crates/winc-i18n/src/catalog.rs`）。
- 行排版缓存的键包含折叠版本号（`RowsKey.folds`，`details.rs:32`），`FileFolds::version()` 变化即触发重排。
- 项目无知识库子仓库、`.trellis/spec` 不存在；Git 可用（`cargo 1.100.1`，`target/debug/winc` 已构建）。

## Requirements

- R1. 日志提交详情栏的改动文件列表在树形排列时，标题行右侧提供「全部展开」「全部收起」两个独立图标按钮；平铺排列时不显示。
- R2. 差异标签左侧文件栏同样提供这两个按钮（同样只在树形时显示）。
- R3. 「全部展开」：清空当前文件组收起的目录，所有目录展开。
- R4. 「全部收起」：把当前文件组内所有目录记为收起，只留下顶层目录行（根目录下直接的文件仍然显示）。目录键取自「完全展开后」的行，包含 `compact_folders` 合并后的多级路径。
- R5. 按钮可用状态：没有收起的目录时「全部展开」置灰；没有展开的目录时「全部收起」置灰；当前组没有任何目录行时两个按钮都不显示。
- R6. 悬停提示分别显示「全部展开」「全部收起」（中英文两套文案）。
- R7. 操作只作用于当前文件组（选中提交 / 比较的两个版本 / 差异标签对应的提交）；切换提交后沿用现有按组隔离的规则，不串状态。
- R8. 不改变既有的单目录点击折叠、平铺/树切换、键盘文件导航与滚动逻辑；若正好有单目录展开/收起动画在播，全量操作为直接到位（取消动画）。
- R9. 标题行的文件统计文字裁剪在最左按钮左侧，不与新增按钮重叠。

## Acceptance Criteria

- [ ] 打开 Git 日志，选中一个改动文件跨多个目录的提交，树形时标题行右侧出现「全部展开」「全部收起」两个按钮；切到平铺后两个按钮消失。
- [ ] 部分目录收起时点「全部展开」：所有目录行展开，全部文件可见，「全部展开」置灰。
- [ ] 点「全部收起」：只剩顶层目录行与根目录下的直接文件，各级目录收起，「全部收起」置灰；再点「全部展开」可全部恢复。
- [ ] 差异标签左侧文件栏同样生效，且与详情栏的折叠状态互不影响。
- [ ] 默认 280/300 逻辑像素宽的栏里，按钮不与「更改了 N 个文件 +A −D」重叠，窄栏文字被裁剪。
- [ ] 悬停两个按钮分别显示「全部展开」「全部收起」。
- [ ] 单目录折叠、平铺/树切换、打开文件、键盘上下选文件等原有行为不回归。
- [ ] 新增单元测试覆盖 `FileFolds` 全量展开/收起；离屏测试覆盖两个视图的全量操作与置灰判定。

## Out of Scope

- 侧栏提交视图（工作区改动）的「全部展开/全部折叠」不改动（已有能力）。
- 不为这两个操作增加快捷键或命令面板项（如后续需要再单开任务）。
- 不把全量展开/收起状态持久化到配置文件。
- 不改动「未提交的更改」合并差异视图的工具栏。

## Key Decisions

- 2026-12-03 用户选择：两处都做，标题行并排放两个独立图标按钮（不做单按钮切换）。取舍：两个动作随时可用、更直观；代价是标题行文字可用宽度约少 48px，需要裁剪统计文字。
- 全量操作直接到位、不做整行动画，与提交视图的 `set_all_commit_collapsed` 一致。
- 不新增持久化状态：折叠集合沿用 `FileFolds`，按文件组 id 隔离。
- 「全部收起」的目录键在点击时用纯函数 `log_file_rows(..., &HashSet::new())` 枚举一次；只缓存一行的 `rows_cache` 会被污染，故绕过缓存。

## Spec 依据

- 知识库探测：`get_context.py --mode packages` → `Status: disabled — 未配置 knowledge: 段（使用 .trellis/spec 与 .trellis/workspace）`、`Single-repo project`；仓库无 `starnet_knowledge/`、无 `.gitmodules`；`.trellis/` 下没有 `spec/`。本任务以代码与测试为准。
- 代码依据见 Background 的 file:line 锚点。

## Risks / Deferred

- 风险：`draw_files_title` 两处共用，改签名会同时影响详情栏与差异文件栏；用两个视图各自的离屏测试覆盖。
- 风险：`app/hover.rs::has_tooltip` 与 tooltip 分发是「漏加不报错」的清单，靠悬停断言或人工检查确认。
- 待定（不阻塞）：是否再提供右键菜单/快捷键入口；本次不做。
