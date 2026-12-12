use super::development::{EditKind, FileEdit, PATCH_BUDGET};
use super::{Json, MAX_TEXT, Progress, at, utf8_end};
use winc_i18n::t;

const MAX_OUTPUT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActivityState {
    Running,
    Completed,
    Failed,
    Declined,
    Interrupted,
    Unknown,
}

pub(crate) struct Activity {
    pub(crate) key: u64,
    pub(crate) kind: Progress,
    pub(crate) state: ActivityState,
    subject: String,
    pub(crate) details: String,
    pub(crate) output: String,
    output_truncated: bool,
    pub(crate) exit: Option<i32>,
    pub(crate) has_full_command: bool,
    pub(crate) read_path: Option<String>,
    pub(crate) image_path: Option<String>,
    pub(crate) edits: Vec<FileEdit>,
    pub(crate) collaboration: Option<super::subagents::Collaboration>,
    pub(super) edits_omitted: bool,
}

impl Activity {
    pub(super) fn from_item(key: u64, item: &Json, completed: bool) -> Option<Self> {
        let ty = at(item, "type")?;
        let collaboration = super::subagents::Collaboration::parse(item);
        let kind = Progress::item(item)?;
        let mut has_full_command = false;
        let mut exit = None;
        let mut output = String::new();
        let mut output_truncated = false;
        let mut read_path = None;
        let mut image_path = None;
        let mut edits = Vec::new();
        let mut edits_omitted = false;
        let (subject, details) = match ty {
            "imageView" => {
                image_path = at(item, "path")
                    .filter(|path| {
                        !path.trim().is_empty()
                            && path.len() <= MAX_TEXT
                            && !path.chars().any(char::is_control)
                            && !path.contains("://")
                    })
                    .map(str::to_owned);
                let name = at(item, "path")
                    .unwrap_or_default()
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default();
                (name.to_owned(), String::new())
            }
            "commandExecution" => {
                let command = at(item, "command").unwrap_or_default();
                has_full_command = !command.is_empty() && command.len() <= MAX_TEXT;
                exit = item
                    .get("exitCode")
                    .and_then(Json::as_number)
                    .filter(|n| n.fract() == 0.0 && *n >= i32::MIN as f64 && *n <= i32::MAX as f64)
                    .map(|n| n as i32);
                let aggregated = at(item, "aggregatedOutput").unwrap_or_default();
                output = limited(aggregated, MAX_OUTPUT);
                output_truncated = aggregated.len() > MAX_OUTPUT;
                let action = array(item, "commandActions").first();
                if kind == Progress::Reading {
                    read_path = action
                        .and_then(|action| at(action, "path").or_else(|| at(action, "name")))
                        .filter(|path| !path.is_empty() && !path.chars().any(char::is_control))
                        .map(|path| limited(path, 512));
                }
                let target = action.and_then(|action| match kind {
                    Progress::Reading => at(action, "name")
                        .filter(|name| !name.is_empty())
                        .or_else(|| at(action, "path")),
                    Progress::Listing => at(action, "path").or(Some(".")),
                    Progress::Searching => at(action, "query").or_else(|| at(action, "path")),
                    _ => None,
                });
                (
                    target.map_or_else(|| command_preview(command), str::to_owned),
                    limited(command, MAX_TEXT),
                )
            }
            "fileChange" => {
                let changes = array(item, "changes");
                let mut budget = PATCH_BUDGET;
                edits = changes
                    .iter()
                    .take(100)
                    .filter_map(|change| FileEdit::parse(change, &mut budget))
                    .collect();
                edits_omitted = edits.len() < changes.len();
                let paths = changes
                    .iter()
                    .filter_map(|change| at(change, "path"))
                    .take(30)
                    .collect::<Vec<_>>();
                (
                    paths.first().copied().unwrap_or_default().to_owned(),
                    paths.join("\n"),
                )
            }
            "webSearch" => {
                let query = at(item, "query").unwrap_or_default();
                let action = item.get("action");
                match kind {
                    Progress::OpenWebPage | Progress::FindInPage => {
                        let action = action?;
                        let url = at(action, "url").unwrap_or_default();
                        let pattern = at(action, "pattern").unwrap_or_default();
                        let subject = if pattern.is_empty() { url } else { pattern };
                        (
                            subject.to_owned(),
                            [url, pattern]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    }
                    _ => {
                        let mut queries = Vec::new();
                        for text in [
                            (!query.is_empty()).then_some(query),
                            action.and_then(|a| at(a, "query")),
                        ]
                        .into_iter()
                        .flatten()
                        .chain(
                            action
                                .into_iter()
                                .flat_map(|a| array(a, "queries").iter().filter_map(Json::as_str)),
                        )
                        .take(16)
                        {
                            if !text.is_empty() && !queries.contains(&text) {
                                queries.push(text);
                            }
                        }
                        (
                            queries.first().copied().unwrap_or_default().to_owned(),
                            queries.join("\n"),
                        )
                    }
                }
            }
            "collabAgentToolCall" | "subAgentActivity" => {
                let call = collaboration.as_ref()?;
                (
                    call.label().to_owned(),
                    at(item, "prompt").unwrap_or_default().to_owned(),
                )
            }
            "mcpToolCall" | "dynamicToolCall" => {
                let name = [
                    at(item, "server").or_else(|| at(item, "namespace")),
                    at(item, "tool"),
                ]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("/");
                let error = item.get("error").and_then(|error| at(error, "message"));
                (name, error.unwrap_or_default().to_owned())
            }
            _ => return None,
        };
        use ActivityState::*;
        let state = if !completed {
            Running
        } else {
            match at(item, "status") {
                _ if ty == "subAgentActivity" && at(item, "kind") == Some("interrupted") => {
                    Interrupted
                }
                _ if ty == "subAgentActivity"
                    && matches!(
                        at(item, "kind"),
                        Some("started" | "interacted" | "completed")
                    ) =>
                {
                    Completed
                }
                Some("declined") => Declined,
                Some("failed") => Failed,
                Some("interrupted") => Interrupted,
                _ if matches!(item.get("success"), Some(Json::Bool(false))) => Failed,
                _ if exit.is_some_and(|code| code != 0) => Failed,
                Some("completed") => Completed,
                None if matches!(ty, "webSearch" | "imageView") => Completed,
                _ => Unknown,
            }
        };
        Some(Self {
            key,
            kind,
            state,
            subject: subject
                .chars()
                .take(160)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect(),
            details: limited(&details, MAX_TEXT),
            output,
            output_truncated,
            exit,
            has_full_command,
            read_path,
            image_path,
            edits,
            edits_omitted,
            collaboration,
        })
    }

    pub(super) fn update(&mut self, mut next: Self) {
        next.key = self.key;
        if next.subject.is_empty() {
            next.subject = std::mem::take(&mut self.subject);
            next.kind = self.kind;
        }
        if next.details.is_empty() {
            next.details = std::mem::take(&mut self.details);
            next.has_full_command = self.has_full_command;
        }
        if next.read_path.is_none() {
            next.read_path = self.read_path.take();
        }
        if next.image_path.is_none() {
            next.image_path = self.image_path.take();
        }
        if next.edits.is_empty() && !next.edits_omitted {
            next.edits = std::mem::take(&mut self.edits);
            next.edits_omitted = self.edits_omitted;
        }
        if let (Some(previous), Some(next)) = (&self.collaboration, &mut next.collaboration) {
            next.merge(previous);
        }
        if next.output.is_empty() {
            next.output = std::mem::take(&mut self.output);
        }
        *self = next;
    }

    pub(super) fn append_command_output(&mut self, delta: &str) -> bool {
        if delta.is_empty() || self.output_truncated {
            return false;
        }
        if delta.len() <= MAX_OUTPUT - self.output.len() {
            self.output.push_str(delta);
        } else {
            let limit = MAX_OUTPUT - '…'.len_utf8();
            self.output.truncate(utf8_end(&self.output, limit));
            self.output
                .push_str(&delta[..utf8_end(delta, limit - self.output.len())]);
            self.output.push('…');
            self.output_truncated = true;
        }
        true
    }

    pub(super) fn show_tool_progress(&mut self, message: &str) -> bool {
        if message.trim().is_empty() {
            return false;
        }
        let output = limited(message, MAX_OUTPUT);
        if self.output == output {
            return false;
        }
        self.output = output;
        true
    }

    pub(crate) fn is_featured_file(&self) -> bool {
        self.state == ActivityState::Completed
            && (self.read_path.is_some()
                || self.edits.iter().any(|edit| edit.kind != EditKind::Unknown))
    }

    pub(crate) fn summarized(&self) -> bool {
        self.collaboration.is_none() && self.kind != Progress::Command && !self.is_featured_file()
    }

    pub(crate) fn summary(&self) -> String {
        use ActivityState::*;
        let label = match (self.state, self.kind) {
            (Running, kind) => kind.label(),
            (Completed, Progress::ViewingImage) => t!("agent-viewed-image"),
            (Completed, Progress::Reading) => t!("agent-read-file"),
            (Completed, Progress::Listing) => t!("agent-listed-files"),
            (Completed, Progress::Searching) => t!("agent-searched-files"),
            (Completed, Progress::Writing) => t!("agent-files-updated"),
            (Completed, Progress::WebSearch) => t!("agent-web-searched"),
            (Completed, Progress::OpenWebPage) => t!("agent-web-opened"),
            (Completed, Progress::FindInPage) => t!("agent-web-found"),
            (Completed, Progress::Tool) => t!("agent-tool-completed"),
            (Completed, _) => t!("agent-command-completed"),
            (state, kind) => {
                let outcome = match state {
                    Failed => t!("agent-activity-failed"),
                    Declined => t!("agent-activity-declined"),
                    Interrupted => t!("agent-stopped"),
                    _ => t!("agent-activity-unknown"),
                };
                return if self.subject.is_empty() {
                    format!("{} · {outcome}", kind.label().trim_end_matches('…'))
                } else {
                    format!("{outcome} · {}", self.subject)
                };
            }
        };
        if self.subject.is_empty() {
            label.to_owned()
        } else {
            format!("{} · {}", label.trim_end_matches('…'), self.subject)
        }
    }

    pub(crate) fn expandable(&self) -> bool {
        self.collaboration.is_some()
            || !self.details.is_empty()
            || self.exit.is_some()
            || !self.output.is_empty()
    }
}

fn array<'a>(item: &'a Json, field: &str) -> &'a [Json] {
    item.get(field).and_then(Json::as_array).unwrap_or_default()
}

fn limited(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        text.to_owned()
    } else {
        format!("{}…", &text[..utf8_end(text, limit - '…'.len_utf8())])
    }
}

/// 只缩短已知的外层 shell 路径，不解码参数，也不靠命令文本推断行为。
fn command_preview(command: &str) -> String {
    let line = command
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .trim();
    let (exe, args) = if let Some(line) = line.strip_prefix('"') {
        line.split_once('"').unwrap_or((line, ""))
    } else {
        line.split_once(char::is_whitespace).unwrap_or((line, ""))
    };
    let basename = exe.rsplit(['/', '\\']).next().unwrap_or(exe);
    let shell = match basename.to_ascii_lowercase().as_str() {
        "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe" => "PowerShell",
        "cmd" | "cmd.exe" => "cmd",
        "bash" | "bash.exe" => "bash",
        "zsh" | "zsh.exe" => "zsh",
        "sh" | "sh.exe" => "sh",
        _ => return limited(line, 360),
    };
    let mut args = args.trim();
    if shell == "PowerShell" {
        loop {
            let (flag, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
            if !["-NoLogo", "-NoProfile", "-NonInteractive"]
                .iter()
                .any(|known| flag.eq_ignore_ascii_case(known))
            {
                break;
            }
            args = rest.trim_start();
        }
    }
    if args.is_empty() {
        shell.to_owned()
    } else {
        let (flag, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        let script = ["-command", "-c", "/c"]
            .iter()
            .any(|f| flag.eq_ignore_ascii_case(f));
        let rest = rest.trim_start();
        let snippet = rest
            .strip_prefix(['\'', '"'])
            .map_or(rest, |text| text.strip_suffix(&rest[..1]).unwrap_or(text));
        if script && snippet.starts_with(|c: char| c.is_alphanumeric()) {
            // 窄侧栏优先显示真正的命令，不用外层 shell 名称挤掉命令名。
            limited(snippet, 340)
        } else {
            format!(
                "{shell} · {}",
                limited(if script { snippet } else { args }, 340)
            )
        }
    }
}
