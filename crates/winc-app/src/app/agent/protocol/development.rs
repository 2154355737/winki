use super::{Json, at};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

const MAX_FILES: usize = 100;
const MAX_PATH: usize = 512;
// Attachments have their own per-message cap so a patch does not evict chat text.
pub(in crate::app::agent) const PATCH_BUDGET: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StepState {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub(crate) text: String,
    pub(crate) state: StepState,
}

pub(super) fn plan(params: &Json) -> Option<Vec<Step>> {
    Some(
        params
            .get("plan")?
            .as_array()?
            .iter()
            .take(24)
            .filter_map(|step| {
                let text = at(step, "step")?;
                let end = super::utf8_end(text, 1200);
                let text = text[..end].split_whitespace().collect::<Vec<_>>().join(" ");
                let state = match at(step, "status")? {
                    "pending" => StepState::Pending,
                    "inProgress" => StepState::InProgress,
                    "completed" => StepState::Completed,
                    _ => return None,
                };
                (!text.is_empty()).then(|| Step {
                    text: text.chars().take(300).collect(),
                    state,
                })
            })
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineCounts {
    pub(crate) added: usize,
    pub(crate) removed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    Add,
    Update,
    Delete,
    Move,
    Unknown,
}

/// A complete, read-only unified diff. Never fill its gaps from the live workspace.
#[derive(Clone, Debug)]
pub(crate) struct FilePatch(Arc<str>);

impl FilePatch {
    pub(crate) fn text(&self) -> &str {
        &self.0
    }

    pub(crate) fn changed_lines(&self) -> impl Iterator<Item = &str> {
        self.0
            .lines()
            .skip_while(|line| !line.starts_with("@@ "))
            .filter(|line| line.starts_with(['+', '-']))
    }

    fn capture(body: String, budget: &mut usize) -> Option<Self> {
        if body.len() > *budget || body.contains('\0') {
            return None;
        }
        *budget -= body.len();
        Some(Self(body.into()))
    }
}

#[derive(Debug)]
pub(crate) struct FileEdit {
    pub(crate) path: String,
    pub(crate) kind: EditKind,
    pub(crate) counts: Option<LineCounts>,
    pub(crate) patch: Option<FilePatch>,
    from: Option<String>,
}

impl FileEdit {
    pub(in crate::app) fn observed(
        path: String,
        kind: EditKind,
        text: Option<(Option<&str>, Option<&str>)>,
        budget: &mut usize,
    ) -> Option<Self> {
        let path = self::path(&path)?;
        let (counts, patch) = text.map_or((None, None), |(old, new)| {
            let hunks =
                winc_core::diff::line_hunks(old.unwrap_or_default(), new.unwrap_or_default());
            let mut counts = LineCounts::default();
            for hunk in &hunks {
                counts.added += hunk.new.len();
                counts.removed += hunk.old.len();
            }
            (Some(counts), text_patch(&path, old, new, &hunks, budget))
        });
        Some(Self {
            path,
            kind,
            counts,
            patch,
            from: None,
        })
    }

    pub(super) fn bytes(&self) -> usize {
        self.path.len() + self.from.as_ref().map_or(0, String::len) + 24
    }

    pub(super) fn parse(change: &Json, budget: &mut usize) -> Option<Self> {
        let path = path(at(change, "path")?)?;
        let kind = change.get("kind");
        let to = kind
            .and_then(|k| at(k, "move_path").or_else(|| at(k, "movePath")))
            .and_then(self::path);
        let kind = match kind.and_then(|k| at(k, "type")) {
            Some("add") => EditKind::Add,
            Some("delete") => EditKind::Delete,
            Some("update") if to.is_some() => EditKind::Move,
            Some("update") => EditKind::Update,
            _ => EditKind::Unknown,
        };
        // For add/delete the protocol carries the file contents; update carries a unified patch.
        let diff = at(change, "diff");
        let counts = diff.and_then(|diff| match kind {
            EditKind::Add => Some(LineCounts {
                added: diff.lines().count(),
                removed: 0,
            }),
            EditKind::Delete => Some(LineCounts {
                added: 0,
                removed: diff.lines().count(),
            }),
            EditKind::Update | EditKind::Move => {
                let (counts, has_hunk) = count_hunks(diff.lines());
                (has_hunk || (kind == EditKind::Move && diff.is_empty())).then_some(counts)
            }
            EditKind::Unknown => None,
        });
        let (path, from) = if let Some(to) = to {
            (to, Some(path))
        } else {
            (path, None)
        };
        let patch = diff
            .filter(|diff| diff.len() <= *budget)
            .and_then(|diff| match kind {
                EditKind::Add | EditKind::Delete => {
                    let (old, new) = if kind == EditKind::Add {
                        (None, Some(diff))
                    } else {
                        (Some(diff), None)
                    };
                    let hunks = winc_core::diff::line_hunks(
                        old.unwrap_or_default(),
                        new.unwrap_or_default(),
                    );
                    text_patch(&path, old, new, &hunks, budget)
                }
                EditKind::Update | EditKind::Move if counts.is_some() => {
                    let old = from.as_deref().unwrap_or(&path);
                    let body = if diff.starts_with("--- ") || diff.starts_with("diff --git ") {
                        diff.to_owned()
                    } else {
                        format!("--- a/{old}\n+++ b/{path}\n{diff}")
                    };
                    FilePatch::capture(body, budget)
                }
                _ => None,
            });
        Some(Self {
            path,
            kind,
            counts,
            patch,
            from,
        })
    }
}

fn text_patch(
    path: &str,
    old: Option<&str>,
    new: Option<&str>,
    hunks: &[winc_core::diff::LineHunk],
    budget: &mut usize,
) -> Option<FilePatch> {
    let mut patch = match (old, new) {
        (None, _) => format!("--- /dev/null\n+++ b/{path}\n"),
        (_, None) => format!("--- a/{path}\n+++ /dev/null\n"),
        _ if hunks.is_empty() => return None,
        _ => format!("--- a/{path}\n+++ b/{path}\n"),
    };
    let old = winc_core::diff::lines(old.unwrap_or_default());
    let new = winc_core::diff::lines(new.unwrap_or_default());
    for hunk in hunks {
        let start = |range: &std::ops::Range<usize>| range.start + usize::from(!range.is_empty());
        writeln!(
            patch,
            "@@ -{},{} +{},{} @@",
            start(&hunk.old),
            hunk.old.len(),
            start(&hunk.new),
            hunk.new.len(),
        )
        .ok()?;
        for (prefix, lines) in [('-', &old[hunk.old.clone()]), ('+', &new[hunk.new.clone()])] {
            for line in lines {
                if patch.len() + line.len() + 2 > *budget {
                    return None;
                }
                patch.push(prefix);
                patch.push_str(line.trim_end_matches(['\r', '\n']));
                patch.push('\n');
                if !line.ends_with(['\r', '\n']) {
                    patch.push_str("\\ No newline at end of file\n");
                }
            }
        }
    }
    FilePatch::capture(patch, budget)
}

fn path(value: &str) -> Option<String> {
    (!value.is_empty() && value.len() <= MAX_PATH && !value.chars().any(char::is_control))
        .then(|| value.replace('\\', "/"))
}

// Git quotes paths containing non-ASCII bytes, backslashes, or double quotes.
fn git_path(value: &str, prefix: &str) -> Option<String> {
    let value = value.trim_end_matches('\t');
    if !value.starts_with('"') {
        return path(value.strip_prefix(prefix)?);
    }
    let value = value.strip_prefix('"')?.strip_suffix('"')?;
    let mut bytes = value.bytes();
    let mut decoded = Vec::new();
    while let Some(b) = bytes.next() {
        decoded.push(if b != b'\\' {
            b
        } else {
            match bytes.next()? {
                b @ (b'\\' | b'"') => b,
                b @ b'0'..=b'3' => {
                    let octal = |b| (b'0'..=b'7').contains(&b).then(|| b - b'0');
                    (b - b'0') * 64 + octal(bytes.next()?)? * 8 + octal(bytes.next()?)?
                }
                _ => return None,
            }
        });
    }
    path(std::str::from_utf8(&decoded).ok()?.strip_prefix(prefix)?)
}

fn count_hunks<'a>(lines: impl Iterator<Item = &'a str>) -> (LineCounts, bool) {
    let mut counts = LineCounts::default();
    let mut in_hunk = false;
    for line in lines {
        if line.starts_with("@@") {
            in_hunk = true;
        } else if in_hunk {
            match line.as_bytes().first() {
                Some(b'+') => counts.added += 1,
                Some(b'-') => counts.removed += 1,
                _ => {}
            }
        }
    }
    (counts, in_hunk)
}

#[derive(Default)]
pub(crate) struct ChangeSet {
    files: BTreeMap<String, ChangedFile>,
    omitted: bool,
    patch_bytes: usize,
}

struct ChangedFile {
    counts: Option<LineCounts>,
    workspace_kind: Option<EditKind>,
    patch: Option<FilePatch>,
}

impl ChangeSet {
    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty() && !self.omitted
    }

    pub(crate) fn files(&self) -> impl ExactSizeIterator<Item = (&str, Option<LineCounts>)> {
        self.files
            .iter()
            .map(|(path, file)| (path.as_str(), file.counts))
    }

    pub(crate) fn omitted(&self) -> bool {
        self.omitted
    }

    pub(crate) fn has_workspace_edits(&self) -> bool {
        self.files
            .values()
            .any(|file| file.workspace_kind.is_some())
    }

    pub(crate) fn workspace_kind(&self, path: &str) -> Option<EditKind> {
        self.files.get(path)?.workspace_kind
    }

    pub(crate) fn patch(&self, path: &str) -> Option<&FilePatch> {
        self.files.get(path)?.patch.as_ref()
    }

    fn keep_patch(&mut self, patch: Option<FilePatch>) -> Option<FilePatch> {
        let patch = patch?;
        let bytes = patch.text().len();
        if bytes > PATCH_BUDGET - self.patch_bytes {
            return None;
        }
        self.patch_bytes += bytes;
        Some(patch)
    }

    pub(super) fn include_workspace(
        &mut self,
        root: &Path,
        edits: Vec<FileEdit>,
        cumulative: bool,
    ) {
        let same_path = |a: &str, b: &str| {
            if cfg!(windows) {
                a.trim_start_matches("//?/")
                    .eq_ignore_ascii_case(b.trim_start_matches("//?/"))
            } else {
                a == b
            }
        };
        for edit in edits {
            let absolute = root.join(&edit.path).to_string_lossy().replace('\\', "/");
            if let Some(path) = self
                .files
                .keys()
                .find(|p| same_path(p, &edit.path) || same_path(p, &absolute))
                .cloned()
            {
                let file = self.files.get_mut(&path).unwrap();
                // An item patch covers one edit. The before/after snapshot also includes
                // later command edits to the same file when no turn diff was supplied.
                if !cumulative && edit.counts.is_some() {
                    file.counts = edit.counts;
                    if let Some(previous) = file.patch.take() {
                        self.patch_bytes -= previous.text().len();
                    }
                }
                if file.patch.is_none()
                    && (file.counts.is_none() || file.counts == edit.counts)
                    && let Some(patch) = self.keep_patch(edit.patch)
                {
                    let file = self.files.get_mut(&path).unwrap();
                    file.patch = Some(patch);
                    file.counts = edit.counts;
                }
                continue;
            }
            if self.files.len() == MAX_FILES {
                self.omitted = true;
                break;
            }
            let patch = self.keep_patch(edit.patch);
            self.files.insert(
                edit.path,
                ChangedFile {
                    counts: edit.counts,
                    workspace_kind: Some(edit.kind),
                    patch,
                },
            );
        }
    }

    pub(crate) fn totals(&self) -> Option<LineCounts> {
        if self.omitted {
            return None;
        }
        self.files
            .values()
            .try_fold(LineCounts::default(), |sum, file| {
                let counts = file.counts?;
                Some(LineCounts {
                    added: sum.added + counts.added,
                    removed: sum.removed + counts.removed,
                })
            })
    }

    fn insert(&mut self, path: String, counts: Option<LineCounts>, patch: Option<FilePatch>) {
        if let Some(previous) = self.files.get_mut(&path) {
            // Without a cumulative diff we can't tell which overlapping edits cancel out.
            previous.counts = None;
            if let Some(patch) = previous.patch.take() {
                self.patch_bytes -= patch.text().len();
            }
        } else if self.files.len() < MAX_FILES {
            let patch = self.keep_patch(patch);
            self.files.insert(
                path,
                ChangedFile {
                    counts,
                    workspace_kind: None,
                    patch,
                },
            );
        } else {
            self.omitted = true;
        }
    }

    pub(super) fn record(&mut self, edits: &[FileEdit], omitted: bool) {
        self.omitted |= omitted;
        for edit in edits {
            let previous = edit.from.as_ref().and_then(|from| self.files.remove(from));
            if let Some(patch) = previous.as_ref().and_then(|file| file.patch.as_ref()) {
                self.patch_bytes -= patch.text().len();
            }
            self.insert(
                edit.path.clone(),
                if previous.is_some() {
                    None
                } else {
                    edit.counts
                },
                if previous.is_some() {
                    None
                } else {
                    edit.patch.clone()
                },
            );
        }
    }

    /// The server sends a replacement snapshot, not a stream of incremental hunks.
    pub(super) fn from_diff(diff: &str) -> Option<Self> {
        let mut result = Self::default();
        let mut files = diff.split("\ndiff --git ");
        let Some(first) = files.next()?.strip_prefix("diff --git ") else {
            return diff.trim().is_empty().then_some(result);
        };
        for file in std::iter::once(first).chain(files) {
            let mut lines = file.lines();
            let header = lines.next()?;
            let mut old = None;
            let mut new = None;
            let mut binary = false;
            let mut no_content_change = false;
            let mut counts = None;
            while let Some(line) = lines.next() {
                if line.starts_with("@@") {
                    counts = Some(count_hunks(std::iter::once(line).chain(lines)).0);
                    break;
                }
                if let Some(p) = line.strip_prefix("--- ") {
                    old = git_path(p, "a/");
                } else if let Some(p) = line.strip_prefix("+++ ") {
                    new = git_path(p, "b/");
                } else if let Some(p) = line.strip_prefix("rename to ") {
                    new = git_path(p, "");
                }
                binary |= line.starts_with("Binary files ") || line == "GIT binary patch";
                no_content_change |= line.starts_with("index ") || line.starts_with("rename to ");
            }
            // Empty files and content-preserving moves can lack ---/+++ headers.
            let destination = new.or(old).or_else(|| {
                if header.ends_with('"') {
                    header
                        .rsplit_once(" \"b/")
                        .and_then(|(a, _)| git_path(header.get(a.len() + 1..)?, "b/"))
                } else {
                    header.rsplit_once(" b/").and_then(|(_, p)| path(p))
                }
            });
            if let Some(path) = destination {
                let mut budget = PATCH_BUDGET - result.patch_bytes;
                let patch = if !binary && file.len() + "diff --git ".len() <= budget {
                    FilePatch::capture(format!("diff --git {file}"), &mut budget)
                } else {
                    None
                };
                result.insert(
                    path,
                    counts.or_else(|| {
                        (no_content_change && !binary).then_some(LineCounts::default())
                    }),
                    patch,
                );
            } else {
                result.omitted = true;
            }
        }
        Some(result)
    }

    pub(super) fn bytes(&self) -> usize {
        self.files.keys().map(|path| path.len() + 24).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_diff_counts_payload_lines_and_handles_spaces_deletions_and_empty_files() {
        let diff = "diff --git a/C:/Repo with spaces/a.rs b/C:/Repo with spaces/a.rs\n\
                    --- a/C:/Repo with spaces/a.rs\n+++ b/C:/Repo with spaces/a.rs\n\
                    @@ -1 +1,2 @@\n---old\n+++new\n+more\n\\ No newline at end of file\n\
                    diff --git a/deleted b/deleted\n--- a/deleted\n+++ /dev/null\n\
                    @@ -1,2 +0,0 @@\n-a\n-b\n\
                    diff --git a/empty b/empty\nnew file mode 100644\nindex 0..e69de29\n";
        let changes = ChangeSet::from_diff(diff).unwrap();
        let stats = |added, removed| Some(LineCounts { added, removed });
        assert_eq!(
            changes.files().collect::<Vec<_>>(),
            [
                ("C:/Repo with spaces/a.rs", stats(2, 1)),
                ("deleted", stats(0, 2)),
                ("empty", stats(0, 0)),
            ]
        );
        assert_eq!(changes.totals(), stats(2, 3));
        assert_eq!(
            changes
                .patch("C:/Repo with spaces/a.rs")
                .unwrap()
                .changed_lines()
                .collect::<Vec<_>>(),
            ["---old", "+++new", "+more"],
        );
        assert!(!changes.patch("deleted").unwrap().text().contains("+more"));
        assert!(ChangeSet::from_diff("").unwrap().is_empty());
        assert!(ChangeSet::from_diff("unknown layout").is_none());
    }

    #[test]
    fn fallback_does_not_present_two_patches_as_a_net_count() {
        let mut budget = PATCH_BUDGET;
        let edit = FileEdit::parse(&Json::parse(r#"{"path":"src\\main.rs","kind":{"type":"update"},"diff":"@@ -1 +1 @@\n-old\n+new\n"}"#).unwrap(), &mut budget).unwrap();
        let mut set = ChangeSet::default();
        set.record(std::slice::from_ref(&edit), false);
        assert_eq!(
            set.totals(),
            Some(LineCounts {
                added: 1,
                removed: 1
            })
        );
        set.record(&[edit], false);
        assert_eq!(set.files().collect::<Vec<_>>(), [("src/main.rs", None)]);
        assert_eq!(set.totals(), None);
        assert!(set.patch("src/main.rs").is_none());
    }

    #[test]
    fn quoted_git_paths_keep_their_own_diff() {
        let diff = r#"diff --git "a/\344\270\255.rs" "b/\344\270\255.rs"
--- "a/\344\270\255.rs"
+++ "b/\344\270\255.rs"
@@ -1 +1 @@
-before
+after
"#;
        let changes = ChangeSet::from_diff(diff).unwrap();
        let (name, _) = changes.files().next().unwrap();
        assert_eq!(name, "中.rs");
        assert_eq!(
            changes
                .patch(name)
                .unwrap()
                .changed_lines()
                .collect::<Vec<_>>(),
            ["-before", "+after"]
        );
    }

    #[test]
    fn a_large_file_does_not_use_up_the_old_64_kib_turn_budget() {
        let body = "+a sufficiently long line for a large patch\n".repeat(1800);
        assert!(body.len() > 64 * 1024);
        let diff = format!(
            "diff --git a/a.rs b/a.rs\n--- /dev/null\n+++ b/a.rs\n@@ -0,0 +1,1800 @@\n{body}\
             diff --git a/z.rs b/z.rs\n--- a/z.rs\n+++ b/z.rs\n@@ -1 +1 @@\n-a\n+z\n"
        );
        let changes = ChangeSet::from_diff(&diff).unwrap();
        assert_eq!(changes.patch("a.rs").unwrap().changed_lines().count(), 1800);
        assert_eq!(
            changes.patch("z.rs").unwrap().changed_lines().last(),
            Some("+z")
        );
    }

    #[test]
    fn large_file_does_not_offer_an_incomplete_patch() {
        let text = "long line\n".repeat(PATCH_BUDGET / 10 + 1);
        let edit = FileEdit::observed(
            "large.txt".into(),
            EditKind::Add,
            Some((None, Some(&text))),
            &mut PATCH_BUDGET.clone(),
        )
        .unwrap();
        assert_eq!(edit.counts.unwrap().added, text.lines().count());
        assert!(edit.patch.is_none());
    }
}
