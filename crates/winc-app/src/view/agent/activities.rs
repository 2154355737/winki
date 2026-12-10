//! 聊天活动使用原生侧栏的展开行；正文和审批仍交由聊天记录渲染。

use super::*;
use crate::app::agent::{
    Activity, ActivityState, AnsweredQuestion, Approval, ApprovalState, Development, EditKind,
    FilePatch, LineCounts, Message, StepState,
};
use std::collections::{HashSet, VecDeque};

pub(super) struct Row<'a> {
    pub(super) role: Role,
    pub(super) images: Vec<std::path::PathBuf>,
    pub(super) body: Cow<'a, str>,
    pub(super) breakdown: Option<String>,
    pub(super) compact: bool,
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
    Step(StepState),
    File(&'a str),
}

impl<'a> Row<'a> {
    pub(super) fn text(role: Role, text: &'a str) -> Self {
        Self {
            role,
            body: Cow::Borrowed(text),
            images: Vec::new(),
            breakdown: None,
            compact: false,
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
        let operation = message
            .activity
            .as_ref()
            .is_some_and(|a| !a.is_featured_file())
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
                    .iter()
                    .skip(at - 1)
                    .take_while(|m| m.turn_key == Some(turn))
                {
                    if let Some(activity) = &message.activity {
                        if activity.is_featured_file() {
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
                            Progress::Tool => tools += 1,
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
                    |count| t!("agent-turn-tokens", count = count.to_string()),
                );
                Some(format!("{clock} · {duration} · {usage}"))
            } else {
                None
            };
            let (body, images) = if matches!(message.role, Role::User) {
                let (body, images) = crate::app::agent::images::message_images(&message.text);
                let body = if images.is_empty() {
                    Cow::Borrowed(message.text.as_str())
                } else {
                    Cow::Owned(body)
                };
                (body, images)
            } else {
                (
                    timing.map_or(Cow::Borrowed(message.text.as_str()), Cow::Owned),
                    Vec::new(),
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
        if groupable(activity) {
            let end = history
                .iter()
                .skip(at)
                .take_while(|m| {
                    m.turn_key == message.turn_key && m.activity.as_ref().is_some_and(groupable)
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
                    || items.clone().any(|(_, a)| {
                        matches!(focused, Some(Control::Activity(key) | Control::CopyCommand(key)) if key == a.key)
                    });
                rows.push(Row {
                    body: Cow::Owned(t!("agent-activities-completed", count = count as u32)),
                    compact: true,
                    control: Some(control),
                    disclosure: Some(expanded),
                    key: Some(TextKey::Message(message.key, 0)),
                    ..Row::text(Role::Activity, "")
                });
                if expanded {
                    for (key, activity) in items {
                        push(open, &mut rows, key, activity);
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

fn groupable(a: &Activity) -> bool {
    // 命令、读取的文件、工具名和网页目标在回复期间也应一眼可见。
    // 只折叠成功的目录列表、文件搜索和修改等整理性操作。
    a.state == ActivityState::Completed
        && !a.is_featured_file()
        && matches!(
            a.kind,
            Progress::Listing | Progress::Searching | Progress::Writing
        )
}

const MAX_PREVIEWS: usize = 3;

fn push<'a>(open: &HashSet<Control>, rows: &mut Vec<Row<'a>>, key: u64, activity: &'a Activity) {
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
    let heading = |body, marker, counts, part| {
        let first = part == 0;
        Row {
            body,
            marker,
            counts,
            compact: true,
            control: (expandable && first).then_some(control),
            disclosure: (expandable && first).then_some(expanded),
            key: Some(TextKey::ActivityFile(activity.key, part)),
            ..Row::text(role, "")
        }
    };
    if activity.state == ActivityState::Completed && !activity.edits.is_empty() {
        let mut previews = 0;
        for (i, edit) in activity.edits.iter().enumerate() {
            let file = file_parts(&edit.path).0;
            let label = file_label(edit.kind, file);
            let mut row = heading(Cow::Owned(label), Some(Marker::File(file)), edit.counts, i);
            let diff = Control::FileDiff(key, i);
            let preview = edit
                .patch
                .as_ref()
                .filter(|_| expanded && previews < MAX_PREVIEWS)
                .and_then(|patch| diff_preview(patch, diff, None, TextKey::Message(key, i)));
            if expanded && preview.is_none() && row.control.is_none() && edit.patch.is_some() {
                row.control = Some(diff);
            }
            rows.push(row);
            if let Some(preview) = preview {
                previews += 1;
                rows.push(preview);
            }
        }
    } else {
        let file = activity.read_path.as_deref().map(|path| file_parts(path).0);
        let mut row = heading(
            Cow::Owned(activity.summary()),
            file.map(Marker::File),
            None,
            0,
        );
        row.key = Some(TextKey::Activity(activity.key, 0));
        rows.push(row);
    }
    if !expanded {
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
            // Keep short lists visible by default and keep long turns easy to scroll past.
            let expanded = (count <= 5) ^ open.contains(&control);
            rows.push(Row {
                body: Cow::Owned(if changes.omitted() {
                    t!("agent-changed-files-partial", count = count)
                } else if changes.has_workspace_edits() {
                    t!("agent-workspace-changed-files", count = count)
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
                let mut previews = 0;
                for (i, (path, counts)) in changes.files().enumerate() {
                    let (file, directory) = file_parts(path);
                    let kind = changes.workspace_kind(path);
                    let patch = changes.patch(path);
                    let diff = Control::FileDiff(key, i);
                    rows.push(Row {
                        body: kind.map_or(Cow::Borrowed(file), |kind| {
                            Cow::Owned(file_label(kind, file))
                        }),
                        compact: true,
                        card: Some(key),
                        marker: Some(Marker::File(file)),
                        counts,
                        directory,
                        control: Some(diff),
                        key: Some(TextKey::Message(key, i + 1)),
                        ..Row::text(Role::Activity, "")
                    });
                    if kind.is_some()
                        && previews < MAX_PREVIEWS
                        && let Some(preview) = patch.and_then(|patch| {
                            diff_preview(
                                patch,
                                diff,
                                Some(key),
                                TextKey::Message(key, count + i + 1),
                            )
                        })
                    {
                        previews += 1;
                        rows.push(preview);
                    }
                }
            }
        }
    }
}

fn diff_preview<'a>(
    patch: &'a FilePatch,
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
