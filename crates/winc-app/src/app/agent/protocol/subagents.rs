//! Structured collaboration events. Tool completion is not agent completion.
use super::{Json, at};
use winc_i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Action {
    Message,
    Followup,
    Wait,
    Interrupt,
    Resume,
    Close,
}
impl Action {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Message => t!("agent-subagent-message"),
            Self::Followup => t!("agent-subagent-followup-request"),
            Self::Wait => t!("agent-subagent-wait-request"),
            Self::Interrupt => t!("agent-subagent-interrupt"),
            Self::Resume => t!("agent-subagent-resume"),
            Self::Close => t!("agent-subagent-close"),
        }
    }
    pub(crate) fn instruction(self, id: &str) -> String {
        let tool = match self {
            Self::Message => "send_message",
            Self::Followup => "followup_task",
            Self::Wait => "wait",
            Self::Interrupt => "interrupt_agent",
            Self::Resume => "resume_agent",
            Self::Close => "close_agent",
        };
        t!("agent-subagent-instruction", tool = tool, id = id)
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) status: String,
    pub(crate) message: String,
}
impl Member {
    pub(crate) fn label(&self) -> String {
        let status = match self.status.as_str() {
            "pendingInit" => t!("agent-subagent-pending"),
            "running" => t!("agent-subagent-running"),
            "completed" => t!("agent-subagent-completed"),
            "interrupted" => t!("agent-subagent-interrupted"),
            "errored" => t!("agent-subagent-errored"),
            "shutdown" => t!("agent-subagent-closed"),
            "notFound" => t!("agent-subagent-not-found"),
            _ => t!("agent-activity-unknown"),
        };
        format!(
            "{} · {status}",
            if self.name.is_empty() {
                &self.id
            } else {
                &self.name
            }
        )
    }
    pub(crate) fn allows(&self, action: Action) -> bool {
        match action {
            Action::Interrupt => matches!(self.status.as_str(), "running" | "pendingInit"),
            Action::Resume => {
                matches!(self.status.as_str(), "interrupted" | "shutdown" | "errored")
            }
            Action::Close => !matches!(self.status.as_str(), "shutdown" | "notFound"),
            Action::Wait => matches!(self.status.as_str(), "running" | "pendingInit"),
            Action::Followup | Action::Message => {
                !matches!(self.status.as_str(), "shutdown" | "notFound")
            }
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Collaboration {
    pub(crate) tool: String,
    pub(crate) members: Vec<Member>,
    pub(crate) model: String,
    pub(crate) effort: String,
}
fn text(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}
impl Collaboration {
    pub(super) fn parse(item: &Json) -> Option<Self> {
        let lifecycle = at(item, "type") == Some("subAgentActivity");
        if !lifecycle && at(item, "type") != Some("collabAgentToolCall") {
            return None;
        }
        let mut ids: Vec<&str> = item
            .get("receiverThreadIds")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(Json::as_str)
            .collect();
        if lifecycle {
            ids.extend(at(item, "agentThreadId"));
        }
        if let Some(Json::Object(states)) = item.get("agentsStates") {
            ids.extend(states.keys().map(String::as_str));
        }
        let mut members: Vec<Member> = Vec::new();
        for id in ids
            .into_iter()
            .filter(|id| !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control))
        {
            if members.len() >= 64 || members.iter().any(|m| m.id == id) {
                continue;
            }
            let state = item.get("agentsStates").and_then(|states| states.get(id));
            let status = state.and_then(|s| at(s, "status")).unwrap_or_else(|| {
                if lifecycle {
                    match at(item, "kind") {
                        Some("started" | "interacted") => "running",
                        Some("interrupted") => "interrupted",
                        Some("completed") => "completed",
                        _ => "unknown",
                    }
                } else {
                    "unknown"
                }
            });
            members.push(Member {
                id: id.to_owned(),
                name: text(at(item, "agentPath").unwrap_or_default(), 256),
                status: text(status, 64),
                message: text(
                    state.and_then(|s| at(s, "message")).unwrap_or_default(),
                    16384,
                ),
            });
        }
        Some(Self {
            tool: text(
                at(item, if lifecycle { "kind" } else { "tool" }).unwrap_or_default(),
                64,
            ),
            members,
            model: text(at(item, "model").unwrap_or_default(), 256),
            effort: text(at(item, "reasoningEffort").unwrap_or_default(), 64),
        })
    }
    pub(crate) fn label(&self) -> &'static str {
        match self.tool.as_str() {
            "spawnAgent" | "started" => t!("agent-subagent-spawn"),
            "sendInput" | "sendMessage" | "interacted" => t!("agent-subagent-message"),
            "followupTask" => t!("agent-subagent-followup"),
            "resumeAgent" => t!("agent-subagent-resume"),
            "closeAgent" => t!("agent-subagent-close"),
            "interruptAgent" | "interrupted" => t!("agent-subagent-interrupt"),
            "wait" => t!("agent-subagent-wait"),
            "listAgents" => t!("agent-subagent-list"),
            "completed" => t!("agent-subagent-completed"),
            _ => t!("agent-subagents"),
        }
    }
    pub(super) fn merge(&mut self, old: &Self) {
        if self.model.is_empty() {
            self.model.clone_from(&old.model);
        }
        if self.effort.is_empty() {
            self.effort.clone_from(&old.effort);
        }
        for member in &old.members {
            if let Some(next) = self.members.iter_mut().find(|m| m.id == member.id) {
                if next.name.is_empty() {
                    next.name.clone_from(&member.name);
                }
                if next.status == "unknown" {
                    next.status.clone_from(&member.status);
                }
                if next.message.is_empty() {
                    next.message.clone_from(&member.message);
                }
            } else if self.members.len() < 64 {
                self.members.push(member.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::protocol::{Activity, ActivityState};
    #[test]
    fn subagents_tool_completion_does_not_complete_running_children() {
        let item = Json::parse(r#"{"type":"collabAgentToolCall","tool":"spawnAgent","status":"completed","receiverThreadIds":["child","child"],"agentsStates":{"child":{"status":"running","message":null}},"prompt":"Review changes","model":"fixture","reasoningEffort":"high"}"#).unwrap();
        let activity = Activity::from_item(1, &item, true).unwrap();
        assert_eq!(activity.state, ActivityState::Completed);
        assert!(!activity.summarized());
        let call = activity.collaboration.unwrap();
        assert_eq!(call.members.len(), 1);
        assert_eq!(call.members[0].status, "running");
        assert!(call.members[0].allows(Action::Interrupt));
        assert!(!call.members[0].allows(Action::Resume));
        assert_eq!(call.model, "fixture");
    }
    #[test]
    fn subagents_lifecycle_and_partial_updates_preserve_identity() {
        let mut first = Activity::from_item(1, &Json::parse(r#"{"type":"subAgentActivity","kind":"started","agentThreadId":"child","agentPath":"/root/reviewer","model":"fixture"}"#).unwrap(), false).unwrap();
        let next = Activity::from_item(
            2,
            &Json::parse(
                r#"{"type":"subAgentActivity","kind":"completed","agentThreadId":"child"}"#,
            )
            .unwrap(),
            true,
        )
        .unwrap();
        first.update(next);
        let call = first.collaboration.unwrap();
        assert_eq!(call.members[0].name, "/root/reviewer");
        assert_eq!(call.members[0].status, "completed");
        assert_eq!(call.model, "fixture");
    }
    #[test]
    fn subagents_unknown_status_and_malformed_ids_do_not_enable_stop_or_resume() {
        let call = Collaboration::parse(&Json::parse(r#"{"type":"collabAgentToolCall","tool":"wait","receiverThreadIds":["","bad\nidentity","ok"]}"#).unwrap()).unwrap();
        assert_eq!(call.members.len(), 1);
        assert!(!call.members[0].allows(Action::Interrupt));
        assert!(!call.members[0].allows(Action::Resume));
    }
}
