//! 聊天活动使用原生侧栏的展开行；正文和审批仍交由聊天记录渲染。

use super::*;
use crate::app::agent::{
    Activity, ActivityState, AnsweredQuestion, Approval, ApprovalState, Development, EditKind,
    FilePatch, LineCounts, Message, StepState,
};
use std::collections::{HashSet, VecDeque};

pub(super) struct Row<'a> {
    pub(super) role: Role,
    pub(super) images: &'a [std::path::PathBuf],
    pub(super) body: Cow<'a, str>,
    pub(super) breakdown: Option<String>,
    pub(super) compact: bool,
    pub(super) nested: bool,
    pub(super) approval: Option<(&'a Approval, bool)>,
    pub(super) answers: &'a [AnsweredQuestion],
    pub(super) control: Option<Control>,
    pub(super) disclosure: Option<bool>,
    pub(super) key: Option<TextKey>,
    pub(super) bubble: Option<u64>,
    pub(super) card: Option<u64>,
    pub(super) marker: Option<Marker<'a>>,
    pub(super) counts: Option<LineCounts>,
    pub(super) directory: Option<&'a str>,
    pub(super) review: bool,
    pub(super) preview: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Marker<'a> {
    Progress(Progress),
    Step(StepState),
    File(&'a str),
    Terminal,
    Image,
}

impl<'a> Row<'a> {
    pub(super) fn text(role: Role, text: &'a str) -> Self {
        Self {
            role,
            body: Cow::Borrowed(text),
            images: &[],
            breakdown: None,
            compact: false,
            nested: false,
            approval: None,
            answers: &[],
            control: None,
            disclosure: None,
            key: None,
            bubble: None,
            card: None,
            marker: None,
            counts: None,
            directory: None,
            review: false,
            preview: false,
        }
    }
}

pub(super) fn transcript<'a>(
    history: &'a VecDeque<Message>,
    images: &'a std::collections::HashMap<u64, crate::app::agent::images::MessageImages>,
    open: &HashSet<Control>,
    focused: Option<Control>,
    active_turn: Option<u64>,
) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    let mut at = 0;
    let mut summary = None;
    while let Some(message) = history.get(at) {
        at += 1;
        if let Some(development) = &message.development {
            development_rows(&mut rows, open, message.key, development);
            continue;
        }
        let operation = message.activity.as_ref().is_some_and(Activity::summarized)
            || message.approval.is_some();
        if let Some(turn) = message.turn_key.filter(|key| Some(*key) != active_turn)
            && operation
        {
            let control = Control::Summary(turn);
            let expanded = open.contains(&control);
            if summary != Some(turn) {
                summary = Some(turn);
                let mut count = 0;
                let mut incomplete = 0;
                let (mut files, mut edits, mut commands, mut web, mut tools, mut approvals) =
                    (0, 0, 0, 0, 0, 0);
                for message in history
                    .range(at - 1..)
                    .take_while(|m| m.turn_key == Some(turn))
                {
                    if let Some(activity) = &message.activity {
                        if !activity.summarized() {
                            continue;
                        }
                        count += 1;
                        incomplete += u32::from(activity.state != ActivityState::Completed);
                        match activity.kind {
                            Progress::Reading | Progress::Listing | Progress::Searching => {
                                files += 1
                            }
                            Progress::Writing => edits += 1,
                            Progress::Command => commands += 1,
                            Progress::WebSearch | Progress::OpenWebPage | Progress::FindInPage => {
                                web += 1
                            }
                            Progress::Tool | Progress::ViewingImage => tools += 1,
                            _ => {}
                        }
                    } else if let Some(approval) = &message.approval {
                        count += 1;
                        approvals += 1;
                        incomplete += u32::from(approval.state != ApprovalState::Allowed);
                    }
                }
                let breakdown = [
                    (files > 0).then(|| t!("agent-summary-files", count = files)),
                    (edits > 0).then(|| t!("agent-summary-edits", count = edits)),
                    (commands > 0).then(|| t!("agent-summary-commands", count = commands)),
                    (web > 0).then(|| t!("agent-summary-web", count = web)),
                    (tools > 0).then(|| t!("agent-summary-tools", count = tools)),
                    (approvals > 0).then(|| t!("agent-summary-approvals", count = approvals)),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
                rows.push(Row {
                    body: Cow::Owned(if incomplete > 0 {
                        t!(
                            "agent-turn-operations-incomplete",
                            count = count,
                            incomplete = incomplete
                        )
                    } else {
                        t!("agent-turn-operations", count = count)
                    }),
                    breakdown: (!breakdown.is_empty()).then_some(breakdown),
                    compact: true,
                    control: Some(control),
                    disclosure: Some(expanded),
                    key: Some(TextKey::Message(message.key, 0)),
                    ..Row::text(Role::Activity, "")
                });
            }
            if !expanded {
                continue;
            }
            if let Some(activity) = &message.activity {
                push(open, &mut rows, message.key, activity);
            }
            if let Some(approval) = &message.approval {
                rows.push(approval_row(approval, open));
            }
            continue;
        }
        if let Some(approval) = &message.approval {
            rows.push(approval_row(approval, open));
            continue;
        }
        let Some(activity) = &message.activity else {
            let timing = if let Role::Timing {
                elapsed,
                clock: (h, m, s),
                tokens,
            } = message.role
            {
                let clock = format!("{h:02}:{m:02}:{s:02}");
                let total = elapsed.as_secs();
                let time = if total >= 3600 {
                    format!(
                        "{}:{:02}:{:02}",
                        total / 3600,
                        total % 3600 / 60,
                        total % 60
                    )
                } else {
                    format!("{}:{:02}", total / 60, total % 60)
                };
                let duration = t!("agent-turn-duration", time = time);
                let usage = tokens.map_or_else(
                    || t!("agent-turn-tokens-unknown").to_owned(),
                    |count| t!("agent-turn-tokens", count = usage::number(count)),
                );
                Some(format!("{clock} · {duration} · {usage}"))
            } else {
                None
            };
            let (body, images) =
                if let Some(parsed) = images.get(&message.key).filter(|m| !m.paths.is_empty()) {
                    (Cow::Borrowed(parsed.body.as_str()), parsed.paths.as_slice())
                } else {
                    (
                        timing.map_or(Cow::Borrowed(message.text.as_str()), Cow::Owned),
                        &[][..],
                    )
                };
            rows.push(Row {
                key: Some(TextKey::Message(message.key, 0)),
                bubble: matches!(message.role, Role::User | Role::Codex | Role::Answered)
                    .then_some(message.key),
                body,
                images,
                answers: &message.answers,
                ..Row::text(message.role, "")
            });
            continue;
        };
        if let Some(group) = group_kind(activity) {
            let end = history
                .range(at..)
                .take_while(|m| {
                    m.turn_key == message.turn_key
                        && m.activity.as_ref().and_then(group_kind) == Some(group)
                })
                .count()
                + at;
            let count = end - at + 1;
            if count > 1 {
                let items = history
                    .range(at - 1..end)
                    .filter_map(|m| Some((m.key, m.activity.as_ref()?)));
                let control = Control::Group(activity.key);
                let expanded = open.contains(&control)
                    || items.clone().any(|(message, a)| match focused {
                        Some(Control::Activity(key) | Control::CopyCommand(key)) => key == a.key,
                        Some(Control::FilePreview(key, _) | Control::FileDiff(key, _)) => {
                            key == message
                        }
                        _ => false,
                    });
                let commands = group == GroupKind::Commands;
                let incomplete = if commands {
                    items
                        .clone()
                        .filter(|(_, a)| a.state != ActivityState::Completed)
                        .count()
                } else {
                    0
                };
                let body = if incomplete > 0 {
                    t!(
                        "agent-command-group-incomplete",
                        count = count,
                        incomplete = incomplete
                    )
                } else if commands {
                    t!("agent-command-group", count = count)
                } else {
                    t!("agent-activities-completed", count = count)
                };
                rows.push(Row {
                    body: Cow::Owned(body),
                    marker: commands.then_some(Marker::Terminal),
                    compact: true,
                    control: Some(control),
                    disclosure: Some(expanded),
                    key: Some(TextKey::Message(message.key, 0)),
                    ..Row::text(
                        if incomplete > 0 {
                            Role::Error
                        } else {
                            Role::Activity
                        },
                        "",
                    )
                });
                if expanded {
                    let start = rows.len();
                    for (key, activity) in items {
                        push(open, &mut rows, key, activity);
                    }
                    if commands {
                        for row in &mut rows[start..] {
                            row.nested = true;
                        }
                    }
                }
                at = end;
                continue;
            }
        }
        push(open, &mut rows, message.key, activity);
    }
    rows
}

pub(super) fn approval_row<'a>(approval: &'a Approval, open: &HashSet<Control>) -> Row<'a> {
    let pending = approval.state == ApprovalState::Pending;
    let control = Control::Approval(approval.key);
    Row {
        approval: Some((approval, pending || open.contains(&control))),
        control: (!pending).then_some(control),
        ..Row::text(Role::Activity, "")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupKind {
    Commands,
    Operations,
}

fn group_kind(a: &Activity) -> Option<GroupKind> {
    // Keep running commands visible, and never mix terminal runs with file or web activity.
    if a.kind == Progress::Command {
        return (a.state != ActivityState::Running).then_some(GroupKind::Commands);
    }
    (a.state == ActivityState::Completed
        && !a.is_featured_file()
        && matches!(
            a.kind,
            Progress::Listing | Progress::Searching | Progress::Writing
        ))
    .then_some(GroupKind::Operations)
}

fn push<'a>(open: &HashSet<Control>, rows: &mut Vec<Row<'a>>, key: u64, activity: &'a Activity) {
    if activity.state == ActivityState::Completed && !activity.edits.is_empty() {
        for (i, edit) in activity.edits.iter().enumerate() {
            let (file, directory) = file_parts(&edit.path);
            push_file(
                rows,
                open,
                (key, i),
                file,
                edit.patch.as_ref(),
                Row {
                    body: Cow::Owned(file_label(edit.kind, file)),
                    compact: true,
                    marker: Some(Marker::File(file)),
                    counts: edit.counts,
                    directory,
                    key: Some(TextKey::ActivityFile(activity.key, 2 * i)),
                    ..Row::text(Role::Activity, "")
                },
                TextKey::ActivityFile(activity.key, 2 * i + 1),
            );
        }
        return;
    }

    if let Some(call) = &activity.collaboration {
        let control = Control::Activity(activity.key);
        let expanded = open.contains(&control);
        rows.push(Row {
            body: Cow::Owned(activity.summary()),
            compact: true,
            control: Some(control),
            disclosure: Some(expanded),
            key: Some(TextKey::Activity(activity.key, 0)),
            ..Row::text(Role::Activity, "")
        });
        // Agent identity and state stay visible even when tool arguments are collapsed.
        for (index, member) in call.members.iter().enumerate() {
            rows.push(Row {
                body: Cow::Owned(member.label()),
                compact: true,
                nested: true,
                control: Some(Control::SubagentOpen(activity.key, index)),
                key: Some(TextKey::Activity(activity.key, 100 + index * 8)),
                ..Row::text(Role::Activity, "")
            });
            if expanded {
                if !member.message.is_empty() {
                    rows.push(Row {
                        key: Some(TextKey::Activity(activity.key, 101 + index * 8)),
                        ..Row::text(Role::Codex, &member.message)
                    });
                }
                for action in [
                    crate::app::agent::SubagentAction::Message,
                    crate::app::agent::SubagentAction::Followup,
                    crate::app::agent::SubagentAction::Wait,
                    crate::app::agent::SubagentAction::Interrupt,
                    crate::app::agent::SubagentAction::Resume,
                    crate::app::agent::SubagentAction::Close,
                ] {
                    if member.allows(action) {
                        rows.push(Row {
                            compact: true,
                            nested: true,
                            control: Some(Control::SubagentAction(activity.key, index, action)),
                            ..Row::text(Role::Activity, action.label())
                        });
                    }
                }
            }
        }
        if expanded {
            if !call.model.is_empty() || !call.effort.is_empty() {
                rows.push(Row {
                    body: Cow::Owned(
                        [call.model.as_str(), call.effort.as_str()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · "),
                    ),
                    key: Some(TextKey::Activity(activity.key, 1)),
                    ..Row::text(Role::Activity, "")
                });
            }
            if !activity.details.is_empty() {
                rows.push(Row {
                    key: Some(TextKey::Activity(activity.key, 2)),
                    ..Row::text(Role::Activity, &activity.details)
                });
            }
        }
        return;
    }
    let control = Control::Activity(activity.key);
    let expandable = activity.expandable();
    let expanded = expandable && open.contains(&control);
    let role = if matches!(
        activity.state,
        ActivityState::Failed | ActivityState::Declined
    ) {
        Role::Error
    } else {
        Role::Activity
    };
    let command = activity.kind == Progress::Command;
    let marker = if activity.state == ActivityState::Running {
        Some(Marker::Progress(activity.kind))
    } else if command {
        Some(Marker::Terminal)
    } else if activity.kind == Progress::ViewingImage {
        Some(Marker::Image)
    } else {
        activity
            .read_path
            .as_deref()
            .map(|path| Marker::File(file_parts(path).0))
    };
    rows.push(Row {
        body: Cow::Owned(activity.summary()),
        marker,
        compact: true,
        control: if activity.image_path.is_some() {
            Some(Control::ActivityImage(activity.key))
        } else {
            expandable.then_some(control)
        },
        disclosure: expandable.then_some(expanded),
        key: Some(TextKey::Activity(activity.key, 0)),
        ..Row::text(role, "")
    });
    if !expanded {
        if command
            && activity.state == ActivityState::Running
            && let Some(last) = activity
                .output
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
        {
            rows.push(Row {
                compact: true,
                key: Some(TextKey::Activity(activity.key, 6)),
                ..Row::text(Role::Command, last)
            });
        }
        return;
    }
    let details_start = rows.len();
    if !activity.details.is_empty() {
        let role = if activity.has_full_command
            || matches!(
                activity.kind,
                Progress::Command | Progress::Reading | Progress::Listing | Progress::Searching
            ) {
            Role::Command
        } else {
            Role::Activity
        };
        rows.push(Row::text(role, &activity.details));
    }
    if let Some(code) = activity.exit {
        rows.push(Row {
            body: Cow::Owned(t!("agent-exit-code", code = code)),
            compact: true,
            ..Row::text(Role::Activity, "")
        });
    }
    if !activity.output.is_empty() {
        let role = if activity.kind == Progress::Tool {
            Role::Activity
        } else {
            Role::Command
        };
        rows.push(Row::text(role, &activity.output));
    }
    if activity.has_full_command {
        rows.push(Row {
            compact: true,
            control: Some(Control::CopyCommand(activity.key)),
            ..Row::text(Role::Activity, t!("agent-copy-command"))
        });
    }
    for (part, row) in rows[details_start..].iter_mut().enumerate() {
        if row.control.is_none() {
            row.key = Some(TextKey::Activity(activity.key, part + 1));
        }
    }
}

fn development_rows<'a>(
    rows: &mut Vec<Row<'a>>,
    open: &HashSet<Control>,
    key: u64,
    content: &'a Development,
) {
    match content {
        Development::Plan(steps) => {
            for (i, step) in steps.iter().enumerate() {
                rows.push(Row {
                    compact: true,
                    card: Some(key),
                    marker: Some(Marker::Step(step.state)),
                    key: Some(TextKey::Message(key, i)),
                    ..Row::text(Role::Activity, &step.text)
                });
            }
        }
        Development::Changes(changes) => {
            let control = Control::Changes(key);
            let count = changes.files().len();
            let expanded = open.contains(&control);
            rows.push(Row {
                body: Cow::Owned(if changes.omitted() {
                    t!("agent-changed-files-partial", count = count)
                } else {
                    t!("agent-changed-files", count = count)
                }),
                compact: true,
                card: Some(key),
                control: (count != 0).then_some(control),
                disclosure: (count != 0).then_some(expanded),
                counts: changes.totals(),
                review: true,
                key: Some(TextKey::Message(key, 0)),
                ..Row::text(Role::Activity, "")
            });
            if expanded {
                for (i, (path, counts)) in changes.files().enumerate() {
                    let (file, directory) = file_parts(path);
                    let kind = changes.kind(path);
                    push_file(
                        rows,
                        open,
                        (key, i),
                        file,
                        changes.patch(path),
                        Row {
                            body: kind.map_or(Cow::Borrowed(file), |kind| {
                                Cow::Owned(file_label(kind, file))
                            }),
                            compact: true,
                            card: Some(key),
                            marker: Some(Marker::File(file)),
                            counts,
                            directory,
                            key: Some(TextKey::Message(key, i + 1)),
                            ..Row::text(Role::Activity, "")
                        },
                        TextKey::Message(key, count + i + 1),
                    );
                }
            }
        }
    }
}

fn push_file<'a>(
    rows: &mut Vec<Row<'a>>,
    open: &HashSet<Control>,
    (key, index): (u64, usize),
    file: &str,
    patch: Option<&FilePatch>,
    mut heading: Row<'a>,
    preview_key: TextKey,
) {
    let toggle = Control::FilePreview(key, index);
    let card = heading.card;
    heading.control = Some(toggle);
    rows.push(heading);
    if !open.contains(&toggle) {
        return;
    }

    let diff = Control::FileDiff(key, index);
    if let Some(preview) = patch.and_then(|patch| diff_preview(patch, diff, card, preview_key)) {
        rows.push(preview);
    } else {
        // Empty-file creation/deletion can still be opened in the native diff tab.
        let available = patch.is_some_and(|patch| patch.diff_view(file).is_some());
        rows.push(Row {
            body: if available {
                Cow::Borrowed(t!("agent-open-file-diff"))
            } else {
                Cow::Owned(t!("agent-file-diff-unavailable", name = file))
            },
            compact: true,
            control: available.then_some(diff),
            key: Some(preview_key),
            card,
            ..Row::text(Role::Activity, "")
        });
    }
}

fn diff_preview<'a>(
    patch: &FilePatch,
    control: Control,
    card: Option<u64>,
    key: TextKey,
) -> Option<Row<'a>> {
    const MAX_LINES: usize = 4;
    let mut lines = patch.changed_lines().peekable();
    lines.peek()?;
    let mut body = lines
        .by_ref()
        .take(MAX_LINES)
        .map(|line| {
            let mut excerpt = line
                .chars()
                .take(160)
                .collect::<String>()
                .replace('\t', "    ");
            if line.chars().nth(160).is_some() {
                excerpt.push('…');
            }
            excerpt
        })
        .collect::<Vec<_>>()
        .join("\n");
    if lines.next().is_some() {
        body.push_str("\n…");
    }
    Some(Row {
        body: Cow::Owned(body),
        control: Some(control),
        key: Some(key),
        card,
        preview: true,
        ..Row::text(Role::Command, "")
    })
}

fn file_parts(path: &str) -> (&str, Option<&str>) {
    path.rsplit_once(['/', '\\'])
        .map_or((path, None), |(dir, file)| (file, Some(dir)))
}

fn file_label(kind: EditKind, file: &str) -> String {
    match kind {
        EditKind::Add => t!("agent-file-created", file = file),
        EditKind::Update | EditKind::Unknown => t!("agent-file-edited", file = file),
        EditKind::Delete => t!("agent-file-deleted", file = file),
        EditKind::Move => t!("agent-file-moved", file = file),
    }
}
