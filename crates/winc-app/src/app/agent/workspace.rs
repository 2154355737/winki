//! Local fallback for changes made by commands rather than Codex patch tools.
//! Snapshots are bounded, taken on the transport threads, and never sent to Codex.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use winc_config::Json;

use super::protocol::{EditKind, FileEdit, PATCH_BUDGET};

const MAX_FILES: usize = 8192;
const MAX_FILE_BYTES: u64 = 256 << 10;
const MAX_BYTES: usize = 32 << 20;

pub(in crate::app) struct TurnFiles {
    root: PathBuf,
    pending: Mutex<Option<Pending>>,
}

struct Pending {
    request: Option<Json>,
    thread: String,
    turn: Option<String>,
    may_have_written: bool,
    before: Snapshot,
}

impl TurnFiles {
    pub(in crate::app) fn new(root: PathBuf) -> Self {
        Self {
            root,
            pending: Mutex::new(None),
        }
    }

    pub(in crate::app) fn before_send(&self, message: &Json) {
        if field(message, "method") != Some("turn/start") {
            return;
        }
        let baseline = message
            .get("params")
            .and_then(|params| field(params, "threadId"))
            .and_then(|thread| {
                Some(Pending {
                    request: message.get("id").cloned(),
                    thread: thread.to_owned(),
                    turn: None,
                    may_have_written: false,
                    before: Snapshot::take(&self.root)?,
                })
            });
        *self.pending.lock().unwrap() = baseline;
    }

    pub(in crate::app) fn receive(&self, message: &Json) -> Option<Vec<FileEdit>> {
        let Some(method) = field(message, "method") else {
            let request = message.get("id")?;
            let mut slot = self.pending.lock().unwrap();
            let pending = slot
                .as_mut()
                .filter(|pending| pending.request.as_ref() == Some(request))?;
            if message.get("error").is_some() {
                slot.take();
            } else if pending.turn.is_none() {
                pending.turn = message
                    .get("result")
                    .and_then(|r| r.get("turn"))
                    .and_then(|turn| field(turn, "id"))
                    .map(str::to_owned);
            }
            return None;
        };
        if !matches!(
            method,
            "turn/started" | "turn/completed" | "item/started" | "item/completed"
        ) {
            return None;
        }
        let params = message.get("params")?;
        let mut slot = self.pending.lock().unwrap();
        let pending = slot.as_mut()?;
        if field(params, "threadId") != Some(pending.thread.as_str()) {
            return None;
        }
        let id = params.get("turn").and_then(|turn| field(turn, "id"));
        match method {
            "turn/started" if pending.turn.is_none() => pending.turn = id.map(str::to_owned),
            "item/started" | "item/completed"
                if pending.turn.is_some() && pending.turn.as_deref() == field(params, "turnId") =>
            {
                pending.may_have_written |= matches!(
                    params.get("item").and_then(|item| field(item, "type")),
                    Some("commandExecution" | "fileChange")
                );
            }
            "turn/completed" if id.is_some() && pending.turn.as_deref() == id => {
                let pending = slot.take().unwrap();
                drop(slot);
                if pending.may_have_written {
                    return pending.before.changes(&self.root);
                }
            }
            _ => {}
        }
        None
    }
}

fn field<'a>(value: &'a Json, name: &str) -> Option<&'a str> {
    value.get(name)?.as_str()
}

struct Snapshot(BTreeMap<String, Version>);

#[derive(PartialEq)]
enum Version {
    Small(Vec<u8>),
    Large(u64, SystemTime),
}

impl Version {
    fn text(&self) -> Option<std::borrow::Cow<'_, str>> {
        let Self::Small(bytes) = self else {
            return None;
        };
        if winc_search::looks_binary(bytes) {
            return None;
        }
        let decoded = winc_search::text::decode(bytes);
        (!decoded.lossy()).then_some(decoded.text)
    }
}

impl Snapshot {
    fn take(root: &Path) -> Option<Self> {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut files = BTreeMap::new();
        let mut bytes = 0;
        for entry in winc_search::walker(root).build() {
            if Instant::now() >= deadline {
                return None;
            }
            let entry = entry.ok()?;
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let Some(path) = winc_search::slashed(entry.path().strip_prefix(root).ok()?) else {
                continue;
            };
            if files.len() >= MAX_FILES {
                return None;
            }
            let meta = entry.metadata().ok()?;
            let version = if meta.len() > MAX_FILE_BYTES {
                Version::Large(meta.len(), meta.modified().ok()?)
            } else {
                let mut body = Vec::with_capacity(meta.len() as usize);
                File::open(entry.path())
                    .ok()?
                    .take(MAX_FILE_BYTES + 1)
                    .read_to_end(&mut body)
                    .ok()?;
                bytes += body.len();
                if bytes > MAX_BYTES || body.len() as u64 > MAX_FILE_BYTES {
                    return None;
                }
                Version::Small(body)
            };
            files.insert(path, version);
        }
        Some(Self(files))
    }

    fn changes(self, root: &Path) -> Option<Vec<FileEdit>> {
        let mut after = Self::take(root)?.0;
        let mut edits = Vec::new();
        let mut budget = PATCH_BUDGET;
        for (path, before) in self.0 {
            match after.remove(&path) {
                Some(version) if version != before => {
                    let old = before.text();
                    let new = version.text();
                    let text = old
                        .as_deref()
                        .zip(new.as_deref())
                        .map(|(old, new)| (Some(old), Some(new)));
                    edits.extend(FileEdit::observed(
                        path,
                        EditKind::Update,
                        text,
                        &mut budget,
                    ));
                }
                // A changed ignore rule can hide a path without deleting it.
                None if fs::symlink_metadata(root.join(&path))
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
                {
                    let old = before.text();
                    let text = old.as_deref().map(|old| (Some(old), None));
                    edits.extend(FileEdit::observed(
                        path,
                        EditKind::Delete,
                        text,
                        &mut budget,
                    ));
                }
                _ => {}
            }
        }
        for (path, version) in after {
            let new = version.text();
            let text = new.as_deref().map(|new| (None, Some(new)));
            edits.extend(FileEdit::observed(path, EditKind::Add, text, &mut budget));
        }
        Some(edits)
    }
}
