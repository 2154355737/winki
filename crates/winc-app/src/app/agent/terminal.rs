//! Codex dynamic tool backed by Winc's dedicated, local task terminal.

use crate::app::App;
use winc_config::Json;

const TOOL: &str = "run_in_ide_terminal";
const MAX_COMMAND: usize = 4096;

pub(super) struct Job {
    tab: u64,
    turn: u64,
    rpc: Json,
    item: String,
    command: String,
    output: String,
}

pub(super) fn tool_spec() -> Json {
    Json::parse(r#"{
        "type":"function",
        "name":"run_in_ide_terminal",
        "description":"Run a finite local build, test, or other command in its own visible Winc IDE terminal, in the current chat's workspace or worktree. Use this for builds and tests when the user has selected Full Access. In other modes, use the normal sandboxed execution tool. Pass argv, e.g. [\"cargo\", \"build\"], not a shell command line. Returns the exit code and recent output.",
        "inputSchema":{
            "type":"object",
            "properties":{"argv":{"type":"array","items":{"type":"string"},"minItems":1}},
            "required":["argv"],
            "additionalProperties":false
        }
    }"#)
    .expect("IDE terminal tool schema")
}

fn field<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

fn is_tool(value: &Json) -> bool {
    field(value, "tool") == Some(TOOL)
        && value
            .get("namespace")
            .is_none_or(|value| *value == Json::Null)
}

pub(super) fn is_tool_item(item: &Json) -> bool {
    field(item, "type") == Some("dynamicToolCall") && is_tool(item)
}

fn argv(value: &Json) -> Option<Vec<String>> {
    let values = value.get("argv")?.as_array()?;
    if values.is_empty() || values.len() > 128 {
        return None;
    }
    let mut bytes = 0;
    let argv: Vec<_> = values
        .iter()
        .map(|arg| {
            let arg = arg.as_str()?;
            bytes += arg.len() + 1;
            (bytes <= MAX_COMMAND && !arg.chars().any(char::is_control)).then(|| arg.to_owned())
        })
        .collect::<Option<_>>()?;
    (!argv[0].trim().is_empty()).then_some(argv)
}

fn label(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains(|c: char| c.is_whitespace() || c == '"') {
                format!("{arg:?}")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn string(text: &str) -> Json {
    Json::String(text.to_owned())
}

fn result(exit: Option<i32>, output: &str, error: Option<&str>) -> Json {
    Json::object([
        (
            "exitCode",
            exit.map_or(Json::Null, |code| Json::Number(f64::from(code))),
        ),
        ("output", string(output)),
        ("error", error.map_or(Json::Null, string)),
    ])
}

fn response(id: Json, exit: Option<i32>, output: &str, error: Option<&str>) -> Json {
    let text = result(exit, output, error).compact();
    Json::object([
        ("id", id),
        (
            "result",
            Json::object([
                ("success", Json::Bool(exit == Some(0) && error.is_none())),
                (
                    "contentItems",
                    Json::Array(vec![Json::object([
                        ("type", string("inputText")),
                        ("text", string(&text)),
                    ])]),
                ),
            ]),
        ),
    ])
}

fn command_item(command: &str, exit: Option<i32>, output: &str, status: &str) -> Json {
    Json::object([
        ("type", string("commandExecution")),
        ("status", string(status)),
        ("command", string(command)),
        (
            "exitCode",
            exit.map_or(Json::Null, |code| Json::Number(f64::from(code))),
        ),
        ("aggregatedOutput", string(output)),
    ])
}

pub(super) fn replay_command(item: &Json) -> Option<Json> {
    let argv = argv(item.get("arguments")?)?;
    let result = item.get("contentItems")?.as_array()?.first()?;
    let result = Json::parse(field(result, "text")?)?;
    let exit = result
        .get("exitCode")
        .and_then(Json::as_number)
        .map(|code| code as i32);
    let output = field(&result, "error")
        .or_else(|| field(&result, "output"))
        .unwrap_or_default();
    Some(command_item(
        &label(&argv),
        exit,
        output,
        if exit == Some(0) {
            "completed"
        } else {
            "failed"
        },
    ))
}

impl App {
    pub(super) fn handle_agent_terminal_call(&mut self, tab: u64, message: &Json) -> bool {
        if field(message, "method") == Some("serverRequest/resolved")
            && message.get("id").is_none()
            && let Some(request) = message
                .get("params")
                .and_then(|params| params.get("requestId"))
            && let Some((&id, _)) = self
                .agent
                .terminal_jobs
                .iter()
                .find(|(_, job)| job.tab == tab && &job.rpc == request)
        {
            self.cancel_agent_terminal(id);
            return true;
        }
        if field(message, "method") != Some("item/tool/call") {
            return false;
        }
        let (Some(id), Some(params)) = (message.get("id"), message.get("params")) else {
            return false;
        };
        if !is_tool(params) {
            return false;
        }
        if self.agent.terminal_jobs.values().any(|job| &job.rpc == id) {
            return true;
        }
        if let Err(error) = self.queue_agent_terminal(tab, id.clone(), params) {
            self.send_to_codex(response(id.clone(), None, "", Some(&error)));
        }
        true
    }

    fn queue_agent_terminal(&mut self, tab: u64, rpc: Json, params: &Json) -> Result<(), String> {
        let unavailable = "The IDE terminal requires Full Access for the current turn. Use the normal Codex execution tool in other modes.";
        let chat = self.agent.chat_at(tab).ok_or(unavailable)?;
        if !chat.session.can_run_terminal(params) || chat.stop_pending {
            return Err(unavailable.into());
        }
        let turn = chat.session.active_turn().ok_or(unavailable)?;
        if self.agent.terminal_jobs.values().any(|job| job.tab == tab) {
            return Err("An IDE terminal command is already running in this chat.".into());
        }
        let call = field(params, "callId")
            .filter(|id| !id.is_empty() && id.len() <= 256)
            .ok_or("Missing or invalid IDE terminal call ID.")?;
        let argv = params
            .get("arguments")
            .and_then(argv)
            .ok_or("Expected a non-empty argv array.")?;
        let root = chat
            .worktree
            .as_ref()
            .or(self.agent.root.as_ref())
            .ok_or(unavailable)?
            .clone();
        let command = label(&argv);
        let chat = self.agent.chat_at_mut(tab).expect("checked chat");
        if !chat.session.remember_terminal_call(call) {
            return Err("Repeated IDE terminal call or too many calls in this turn.".into());
        }
        let item = format!("winc-ide-terminal:{turn}:{call}");
        let terminal = match self.start_agent_terminal(&root, &argv, &command) {
            Ok(id) => id,
            Err(error) => {
                if let Some(chat) = self.agent.chat_at_mut(tab) {
                    chat.session.terminal_activity(
                        &item,
                        &command_item(&command, None, &error, "failed"),
                        true,
                    );
                }
                self.request_redraw();
                return Err(error);
            }
        };
        let chat = self.agent.chat_at_mut(tab).expect("checked chat");
        chat.session.terminal_activity(
            &item,
            &command_item(&command, None, "", "inProgress"),
            false,
        );
        self.agent.terminal_jobs.insert(
            terminal,
            Job {
                tab,
                turn,
                rpc,
                item,
                command,
                output: String::new(),
            },
        );
        self.request_redraw();
        Ok(())
    }

    pub(in crate::app) fn agent_terminal_output(&mut self, id: u16, output: String) {
        if output.trim().is_empty() {
            return;
        }
        let Some(job) = self.agent.terminal_jobs.get(&id) else {
            return;
        };
        let (tab, item) = (job.tab, job.item.clone());
        let changed = self
            .agent
            .chat_at_mut(tab)
            .is_some_and(|chat| chat.session.terminal_preview(&item, &output));
        self.agent
            .terminal_jobs
            .get_mut(&id)
            .expect("checked job")
            .output = output;
        if changed {
            self.request_redraw();
        }
    }

    pub(in crate::app) fn agent_terminal_ended(
        &mut self,
        id: u16,
        exit: Option<i32>,
        error: Option<&str>,
    ) {
        let Some(job) = self.agent.terminal_jobs.remove(&id) else {
            return;
        };
        let held = response(job.rpc, exit, &job.output, error);
        if let Some(chat) = self.agent.chat_at_mut(job.tab)
            && chat.session.active_turn() == Some(job.turn)
        {
            let status = if exit == Some(0) && error.is_none() {
                "completed"
            } else {
                "failed"
            };
            let item = command_item(&job.command, exit, error.unwrap_or(&job.output), status);
            chat.session.terminal_activity(&job.item, &item, true);
            if let Some(process) = &self.agent.process {
                let _ = process.send(held);
            }
            self.request_redraw();
        }
    }

    pub(in crate::app) fn fail_agent_terminals(&mut self, error: &str) {
        let ids: Vec<_> = self.agent.terminal_jobs.keys().copied().collect();
        for id in ids {
            self.stop_agent_terminal(id);
            self.agent_terminal_ended(id, None, Some(error));
        }
    }

    pub(super) fn cancel_agent_terminals(&mut self, tab: Option<u64>) {
        let ids: Vec<_> = self
            .agent
            .terminal_jobs
            .iter()
            .filter_map(|(&id, job)| tab.is_none_or(|tab| tab == job.tab).then_some(id))
            .collect();
        for id in ids {
            self.cancel_agent_terminal(id);
        }
    }

    fn cancel_agent_terminal(&mut self, id: u16) {
        if let Some(job) = self.agent.terminal_jobs.remove(&id) {
            self.stop_agent_terminal(id);
            if let Some(chat) = self.agent.chat_at_mut(job.tab)
                && chat.session.active_turn() == Some(job.turn)
            {
                let item = command_item(&job.command, None, &job.output, "interrupted");
                chat.session.terminal_activity(&job.item, &item, true);
                self.request_redraw();
            }
        }
    }
}
