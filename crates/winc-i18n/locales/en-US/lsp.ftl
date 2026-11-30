## Status bar.

lsp-idle = LSP not started
lsp-idle-name = { $server } · Not started
lsp-searching = Finding a language server…
lsp-missing = Language server not found
lsp-local-only = Language servers support only local files
lsp-large-file = Language servers don’t support large files
lsp-unavailable = Language servers can’t be used with this document
lsp-unavailable-short = LSP unavailable
lsp-starting = Starting { $server }…
lsp-stopping = Stopping { $server }…
lsp-ready = { $server } · { $errors ->
    [one] { $errors } error
   *[other] { $errors } errors
}, { $warnings ->
    [one] { $warnings } warning
   *[other] { $warnings } warnings
}
lsp-progress = { $server } · { $title }
lsp-progress-percent = { $server } · { $title } · { $percent }%
lsp-failed = { $server } · Failed

## Status bar menu and problem list.

lsp-menu = Language Server
lsp-start-name = Start { $server }
lsp-log = Show Server Log
lsp-log-name = { $server } Log
lsp-problems = Show Problems
lsp-no-problems = No problems reported by language servers
lsp-problem-line = Line { $line }
lsp-problems-hidden = { $count ->
    [one] { $count } more problem not listed
   *[other] { $count } more problems not listed
}
lsp-silence = Don’t Ask for This Project

## Enable prompt.

lsp-offer = Enable { $server } for this project?
lsp-offer-trust = Language servers may run code from this project
lsp-enable = Enable
lsp-not-now = Not Now

## Server start failures and exits.

lsp-exited = The language server exited
lsp-command-empty = The language server command is empty
lsp-command-relative = The language server command must be an absolute path or a program name
lsp-command-invalid = Invalid language server command: { $error }
lsp-command-not-found = Language server command “{ $command }” not found
lsp-start-failed = Could not start the language server: { $error }

## Command status on the settings page.

lsp-cannot-run = Cannot run
lsp-command-missing = Command not found
lsp-server-detail = { $path } · { $detail }

## Formatting, code actions, and renaming.

lsp-format-failed = The language server could not format this text
lsp-no-actions = No code actions available at this position
lsp-rename-placeholder = New name
lsp-rename-unavailable = The language server can’t rename the symbol at this position
lsp-edit-failed = Could not apply the edits from the language server
