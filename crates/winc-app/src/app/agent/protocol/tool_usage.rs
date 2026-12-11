//! Tool calls reported by App Server, independent of the trimmed transcript.

use std::collections::{BTreeMap, HashSet};

use super::{Json, at};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ToolKind {
    Mcp,
    Terminal,
    FileChange,
    Web,
    Dynamic,
    Subagent,
    Image,
    Wait,
}

#[derive(Default)]
pub(crate) struct ToolUsage {
    pub(crate) counts: BTreeMap<ToolKind, usize>,
    pub(crate) mcp: BTreeMap<(String, String), usize>,
    /// Earlier turns are outside the page returned by thread/resume.
    pub(crate) partial: bool,
    seen: HashSet<String>,
}

impl ToolUsage {
    pub(super) fn record(&mut self, id: &str, item: &Json) -> bool {
        use ToolKind::*;
        let kind = match at(item, "type") {
            Some("mcpToolCall") => Mcp,
            Some("commandExecution") => Terminal,
            Some("fileChange") => FileChange,
            Some("webSearch") => Web,
            Some("dynamicToolCall") if super::super::terminal::is_tool_item(item) => Terminal,
            Some("dynamicToolCall") => Dynamic,
            Some("collabAgentToolCall") => Subagent,
            Some("imageView" | "imageGeneration") => Image,
            Some("sleep") => Wait,
            // A function output or a subagent lifecycle event does not identify a separate call.
            _ => return false,
        };
        if self.seen.contains(id) {
            return false;
        }
        self.seen.insert(id.to_owned());
        *self.counts.entry(kind).or_default() += 1;
        if kind == Mcp
            && let (Some(server), Some(tool)) = (name(item, "server"), name(item, "tool"))
        {
            *self.mcp.entry((server, tool)).or_default() += 1;
        }
        true
    }

    pub(super) fn finish_turn(&mut self) {
        self.seen.clear();
    }
}

fn name(item: &Json, field: &str) -> Option<String> {
    let value = at(item, field)?;
    (!value.trim().is_empty() && !value.chars().any(char::is_control)).then(|| value.to_owned())
}
