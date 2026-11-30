## 状态栏。

lsp-idle = LSP 未启动
lsp-idle-name = { $server } · 未启动
lsp-searching = 正在查找语言服务器…
lsp-missing = 未找到语言服务器
lsp-local-only = 语言服务器仅支持本机文件
lsp-large-file = 语言服务器不支持大文件
lsp-unavailable = 此文档无法使用语言服务器
lsp-unavailable-short = LSP 不可用
lsp-starting = 正在启动 { $server }…
lsp-stopping = 正在停止 { $server }…
lsp-ready = { $server } · { $errors } 个错误、{ $warnings } 个警告
lsp-progress = { $server } · { $title }
lsp-progress-percent = { $server } · { $title } · { $percent }%
lsp-failed = { $server } · 失败

## 状态栏菜单和问题列表。

lsp-menu = 语言服务器
lsp-start-name = 启动 { $server }
lsp-log = 查看服务器日志
lsp-log-name = { $server } 日志
lsp-problems = 查看问题
lsp-no-problems = 暂无语言服务器报告的问题
lsp-problem-line = 第 { $line } 行
lsp-problems-hidden = 另有 { $count } 个问题未列出
lsp-silence = 不再为此项目询问

## 启用提示。

lsp-offer = 要为此项目启用 { $server } 吗？
lsp-offer-trust = 语言服务器可能运行此项目中的代码
lsp-enable = 启用
lsp-not-now = 暂不启用

## 服务器启动失败与退出。

lsp-exited = 语言服务器已退出
lsp-command-empty = 语言服务器命令为空
lsp-command-relative = 语言服务器命令须为绝对路径或程序名
lsp-command-invalid = 语言服务器命令无效：{ $error }
lsp-command-not-found = 未找到语言服务器命令「{ $command }」
lsp-start-failed = 无法启动语言服务器：{ $error }

## 设置页中的命令状态。

lsp-cannot-run = 无法运行
lsp-command-missing = 未找到此命令
lsp-server-detail = { $path } · { $detail }

## 格式化、代码操作和重命名。

lsp-format-failed = 语言服务器无法格式化此文本
lsp-no-actions = 此位置无可用的代码操作
lsp-rename-placeholder = 新名称
lsp-rename-unavailable = 语言服务器无法重命名此位置的符号
lsp-edit-failed = 无法应用语言服务器返回的修改
