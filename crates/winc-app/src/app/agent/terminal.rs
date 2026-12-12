//! Codex dynamic tool backed by Winc's dedicated, local task terminal.

use crate::app::{AlertButton, AlertKey, App, UserEvent};
use std::path::PathBuf;
use winc_config::{AgentTerminalAccess, Json};
use winc_i18n::t;

const TOOL: &str = "run_in_ide_terminal";
const MAX_COMMAND: usize = 4096;

pub(super) struct Job {
    tab: u64,
    turn: u64,
    rpc: Json,
    item: String,
    command: String,
    output: String,
    auto_close: bool,
}

pub(super) struct Pending {
    job: Job,
    params: Json,
    root: PathBuf,
    argv: Vec<String>,
}

pub(super) fn tool_spec() -> Json {
    Json::parse(r#"{
        "type":"function",
        "name":"run_in_ide_terminal",
        "description":"Run a finite local command in a dedicated Winc IDE terminal in this chat's workspace or worktree. Requires Full Access; the user's terminal policy may disable calls or require confirmation of every command. Respect denials and use the normal sandboxed execution tool in other permission modes. Winc controls tab reuse and closing; each call runs an isolated process, without retaining shell state. Pass argv, e.g. [\"cargo\", \"build\"], not a shell command line. Returns exit code and recent output.",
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
        if field(message, "method") == Some("serverRequest/resolved")
            && message.get("id").is_none()
            && let Some(request) = message.get("params").and_then(|p| p.get("requestId"))
            && let Some((&id, _)) = self
                .agent
                .terminal_requests
                .iter()
                .find(|(_, pending)| pending.job.tab == tab && &pending.job.rpc == request)
        {
            self.agent.terminal_requests.remove(&id);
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
        if self.agent.terminal_jobs.values().any(|job| &job.rpc == id)
            || self
                .agent
                .terminal_requests
                .values()
                .any(|p| &p.job.rpc == id)
        {
            return true;
        }
        if let Err(error) = self.queue_agent_terminal(tab, id.clone(), params) {
            self.send_to_codex(response(id.clone(), None, "", Some(&error)));
        }
        true
    }

    fn queue_agent_terminal(&mut self, tab: u64, rpc: Json, params: &Json) -> Result<(), String> {
        let access = self.config.agent_terminal_access.unwrap_or_default();
        if access == AgentTerminalAccess::Disabled {
            return Err("IDE terminal calls are disabled in Agent settings.".into());
        }
        let unavailable = "The IDE terminal requires Full Access for the current turn. Use the normal Codex execution tool in other modes.";
        let chat = self.agent.chat_at(tab).ok_or(unavailable)?;
        if !chat.session.can_run_terminal(params) || chat.stop_pending {
            return Err(unavailable.into());
        }
        let turn = chat.session.active_turn().ok_or(unavailable)?;
        if self.agent.terminal_jobs.values().any(|job| job.tab == tab)
            || self
                .agent
                .terminal_requests
                .values()
                .any(|p| p.job.tab == tab)
        {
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
        let pending = Pending {
            job: Job {
                tab,
                turn,
                rpc,
                item,
                command,
                output: String::new(),
                auto_close: self.config.agent_terminal_auto_close == Some(true),
            },
            params: params.clone(),
            root,
            argv,
        };
        if access == AgentTerminalAccess::Confirm {
            self.agent.next_terminal_request += 1;
            let request = self.agent.next_terminal_request;
            let generation = self.agent.generation;
            let detail = format!(
                "{}\n\n{}\n{}",
                t!("agent-terminal-confirm-detail"),
                pending.root.display(),
                pending.job.command
            );
            self.agent.terminal_requests.insert(request, pending);
            let shown = self.present_alert(
                t!("agent-terminal-confirm-title"),
                &detail,
                vec![
                    AlertButton::cancel(t!("common-cancel")),
                    AlertButton {
                        key: Some(AlertKey::Command('r')),
                        ..AlertButton::new(t!("agent-terminal-confirm-run")).mnemonic('r')
                    },
                ],
                None,
                move |choice, _| {
                    Some(UserEvent::AgentTerminalDecision(
                        generation,
                        request,
                        choice == 1,
                    ))
                },
            );
            if !shown {
                self.agent.terminal_requests.remove(&request);
                return Err(
                    "Cannot request IDE terminal approval while another dialog is open.".into(),
                );
            }
            return Ok(());
        }
        self.launch_agent_terminal(pending)
    }

    pub(in crate::app) fn agent_terminal_decision(
        &mut self,
        generation: u64,
        request: u64,
        allow: bool,
    ) {
        if generation != self.agent.generation {
            return;
        }
        let Some(pending) = self.agent.terminal_requests.remove(&request) else {
            return;
        };
        let tab = pending.job.tab;
        let valid = self.config.agent_terminal_access.unwrap_or_default()
            != AgentTerminalAccess::Disabled
            && self.agent_enabled()
            && self.agent.chat_at(tab).is_some_and(|chat| {
                !chat.stop_pending
                    && chat.session.active_turn() == Some(pending.job.turn)
                    && chat.session.can_run_terminal(&pending.params)
                    && chat.worktree.as_ref().or(self.agent.root.as_ref()) == Some(&pending.root)
            });
        let rpc = pending.job.rpc.clone();
        let error = if !allow {
            Some("The user declined this IDE terminal command.".to_owned())
        } else if !valid {
            Some("The IDE terminal request is no longer authorized for this turn.".to_owned())
        } else {
            self.launch_agent_terminal(pending).err()
        };
        if let Some(error) = error {
            self.send_to_codex(response(rpc, None, "", Some(&error)));
        }
        self.request_redraw();
    }

    fn launch_agent_terminal(&mut self, pending: Pending) -> Result<(), String> {
        let Pending {
            job, root, argv, ..
        } = pending;
        let tab = job.tab;
        let previous = (self.config.agent_terminal_reuse == Some(true))
            .then(|| self.agent.chat_at(tab).and_then(|chat| chat.terminal))
            .flatten();
        let terminal = match self.start_agent_terminal(&root, &argv, &job.command, previous) {
            Ok(id) => id,
            Err(error) => {
                if let Some(chat) = self.agent.chat_at_mut(tab) {
                    chat.session.terminal_activity(
                        &job.item,
                        &command_item(&job.command, None, &error, "failed"),
                        true,
                    );
                }
                self.request_redraw();
                return Err(error);
            }
        };
        let chat = self.agent.chat_at_mut(tab).expect("checked chat");
        chat.terminal = Some(terminal);
        chat.session.terminal_activity(
            &job.item,
            &command_item(&job.command, None, "", "inProgress"),
            false,
        );
        self.agent.terminal_jobs.insert(terminal, job);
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
        if job.auto_close {
            self.close_agent_terminal(id);
        }
    }

    pub(in crate::app) fn fail_agent_terminals(&mut self, error: &str) {
        let pending = std::mem::take(&mut self.agent.terminal_requests);
        for (_, pending) in pending {
            self.send_to_codex(response(pending.job.rpc, None, "", Some(error)));
        }
        let ids: Vec<_> = self.agent.terminal_jobs.keys().copied().collect();
        for id in ids {
            self.stop_agent_terminal(id);
            self.agent_terminal_ended(id, None, Some(error));
        }
    }

    pub(super) fn cancel_agent_terminals(&mut self, tab: Option<u64>) {
        self.agent
            .terminal_requests
            .retain(|_, p| !tab.is_none_or(|tab| tab == p.job.tab));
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
            if job.auto_close {
                self.close_agent_terminal(id);
            }
        }
    }
}
