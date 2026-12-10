agent-module = Agent
agent-provider = Codex
agent-toggle = Codex: Toggle Chat
agent-attach = Codex: Add Selection to Chat
agent-placeholder = Ask Codex
agent-local-only = Open a local folder to use Codex.
agent-new = New chat
agent-quick = Quick actions (/)
agent-pick-model = Choose model
agent-pick-permission = Choose permissions
agent-new-description = Start a separate conversation
agent-compact-description = Summarize history to free context space
agent-pick-model-description = Change model and reasoning effort
agent-pick-permission-description = Switch between read-only and workspace access
agent-usage-description = Check context usage and cache hits
agent-compact = Compact conversation
agent-compacting = Compacting conversation…
agent-compacted = Conversation compacted
agent-close = Close
agent-sessions = Manage sessions
agent-session-back = Back to chat
agent-sessions-active = Sessions
agent-sessions-archived = Archived
agent-session-archive = Archive
agent-session-restore = Restore
agent-session-untitled = Untitled session
agent-session-running = This session is running
agent-session-writer-conflict = Could not resume the session. Close it in the other window or terminal, then retry.
agent-sessions-empty = No sessions
agent-sessions-archived-empty = No archived sessions
agent-sessions-loading = Loading…
agent-sessions-more = Load more
agent-sessions-refresh = Refresh list
agent-send = Send
agent-stop = Stop
agent-stopping = Stopping…
agent-working = Working…
agent-starting = Starting Codex…
agent-sending = Sending…
agent-thinking = Thinking…
agent-replying = Responding…
agent-reading = Reading files…
agent-listing = Listing files…
agent-searching = Searching files…
agent-writing = Editing files…
agent-files-updated = Files changed
agent-file-created = Created { $file }
agent-file-edited = Edited { $file }
agent-file-deleted = Deleted { $file }
agent-file-moved = Moved { $file }
agent-changed-files =
    { $count ->
        [one] 1 file changed
       *[other] { $count } files changed
    }
agent-changed-files-partial = Files changed ({ $count } shown)
agent-workspace-changed-files =
    { $count ->
        [one] 1 workspace file changed
       *[other] { $count } workspace files changed
    }
agent-review = Review
agent-open-file-diff = Open file diff
agent-file-diff-title = { $path } · AI
agent-file-diff-before = Before
agent-file-diff-after = After
agent-file-diff-unavailable = No captured text diff for { $name }
agent-running-command = Running a command…
agent-running-tool = Running a tool…
agent-web-search = Searching the web…
agent-web-searched = Searched the web
agent-web-open = Opening a page…
agent-web-opened = Opened a page
agent-web-find = Searching this page…
agent-web-found = Searched this page
agent-read-file = Read files
agent-listed-files = Listed files
agent-searched-files = Searched files
agent-command-completed = Command completed
agent-tool-completed = Tool call completed
agent-activity-failed = Failed
agent-activity-declined = Declined
agent-activity-unknown = Outcome unknown
agent-activities-completed = { $count } operations completed
agent-turn-operations =
    { $count ->
        [one] One operation
       *[other] { $count } operations
    }
agent-turn-operations-incomplete =
    { $count ->
        [one] One operation · { $incomplete } not completed
       *[other] { $count } operations · { $incomplete } not completed
    }
agent-summary-files = File checks { $count }
agent-summary-edits = Edits { $count }
agent-summary-commands = Commands { $count }
agent-summary-web = Web { $count }
agent-summary-tools = Tools { $count }
agent-summary-approvals = Approvals { $count }
agent-exit-code = Exit code: { $code }
agent-copy-command = Copy command
agent-planning = Planning…
agent-awaiting-approval = Waiting for approval
agent-awaiting-input = Waiting for your answer
agent-answer-other = Other answer
agent-answer-placeholder = Your answer
agent-answer-submit = Submit answers
agent-answer-continue = Continue
agent-answer-previous = Previous question
agent-answer-next = Next question
agent-answer-count =
    { $count ->
        [one] 1 question
       *[other] { $count } questions
    }
agent-copy-message = Copy
agent-restore-draft = Restore as draft
agent-turn-duration = Duration { $time }
agent-turn-tokens = { $count } tokens
agent-turn-tokens-unknown = Tokens —
agent-stopped = Stopped
agent-deny = Deny
agent-allow = Allow once
agent-approve-command = Approve command?
agent-approve-files = Approve file changes?
agent-approve-network = Approve network access?
agent-approval-command = Command approval
agent-approval-files = File change approval
agent-approval-network = Network approval
agent-approval-allowed = Allowed once
agent-approval-expired = Request closed
agent-approval-unavailable = Declined a request with incomplete approval details.
agent-user-input-unavailable = Could not display a question from Codex.
agent-remove-selection = Remove selection: { $file }
agent-remove-image = Remove image: { $file }
agent-selection-too-large = Select less text to attach it to the chat.
agent-prompt-too-large = Shorten the message before sending.
agent-not-installed = Codex not found on PATH. Install the Codex CLI and sign in with codex login, then try again.
agent-protocol-error = Invalid response from the Codex App Server.
agent-policy-error = Codex did not apply the selected permission mode.
agent-model-default = Default
agent-model-loading = Loading models…
agent-model-empty = No models listed
agent-model-retry = Retry loading models
agent-model-tooltip = Model: { $model }
agent-effort-title = Reasoning effort
agent-effort-none = Off
agent-effort-minimal = Minimal
agent-effort-low = Low
agent-effort-medium = Medium
agent-effort-high = High
agent-effort-xhigh = Extra high
agent-effort-ultra = Ultra
agent-permission-workspace = Workspace
agent-permission-workspace-description = Write in the workspace; ask before escalation.
agent-permission-read-only = Read only
agent-permission-read-only-description = No file writes or escalation.
agent-permission-tooltip = Permissions: { $mode }
agent-voice-unavailable = Voice input is not available
agent-usage-title = Context window
agent-usage-tooltip = Context window: { $percent } used
agent-usage-used = Current context tokens
agent-usage-remaining = Tokens remaining
agent-usage-limit = Window limit
agent-usage-model = Selected model
agent-usage-total = Session total tokens
agent-usage-last-cache = Latest call cache hits
agent-usage-thread-cache = Thread cache hits
agent-process-error = Could not connect to Codex: { $detail }
agent-disconnected = Codex disconnected.
agent-turn-failed = Codex could not finish the request.
