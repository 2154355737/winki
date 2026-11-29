//! 文件树的「复制为提示词」：在后台收集选中的文件及目录内容，整理成 Markdown 并写入剪贴板。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use winc_backend::fs::{self, Kind};
use winc_config::Config;
use winc_editor::{MAX_PROMPT_FILES, Prompt, PromptFile};
use winc_i18n::t;

use super::{App, NoticeKind, UserEvent};

/// 即使目录中的文件全部被过滤，也限制一次扫描的目录项数。
const MAX_SCAN_ENTRIES: usize = 16_384;

#[derive(Debug, Clone, Copy)]
pub(in crate::app) enum PromptCopyError {
    TooManyFiles,
    ScanLimit,
}

impl App {
    /// 在后台读取选中的文件和目录。
    pub(in crate::app) fn copy_as_prompt(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let Some(workspace) = &self.editor.workspace else {
            return;
        };
        let targets: Vec<_> = paths
            .into_iter()
            .filter_map(|path| {
                let folder = workspace.folder_of(&path)?.to_path_buf();
                Some((path, folder))
            })
            .collect();
        let remote = targets
            .iter()
            .any(|(path, _)| winc_backend::is_remote(path));
        let unsaved = self.dirty_ropes().into_iter().collect();
        let filters = Filters::from(&self.config);
        let read = move || collect_prompt(targets, unsaved, &filters);
        let Some(proxy) = self.link.proxy.clone() else {
            let result = winc_backend::remote::allow_blocking(read);
            self.prompt_copied(result);
            return;
        };
        let task = move || {
            let _ = proxy.send_event(UserEvent::PromptCopied(read()));
        };
        if remote {
            winc_editor::background::spawn_blocking(task);
        } else {
            winc_editor::background::spawn(task);
        }
    }

    /// 只在成功整理出非空提示词时替换剪贴板。
    pub(in crate::app) fn prompt_copied(&mut self, result: Result<Prompt, PromptCopyError>) {
        let prompt = match result {
            Ok(prompt) => prompt,
            Err(error) => {
                let message = match error {
                    PromptCopyError::TooManyFiles => {
                        t!("menu-copy-as-prompt-too-many", limit = MAX_PROMPT_FILES)
                    }
                    PromptCopyError::ScanLimit => t!("menu-copy-as-prompt-scan-limit").to_owned(),
                };
                self.notify(NoticeKind::Warning, message);
                return;
            }
        };
        if prompt.text.is_empty() {
            self.notify(NoticeKind::Warning, t!("menu-copy-as-prompt-empty"));
            return;
        }
        self.set_clipboard(prompt.text, false);
        self.flash(match prompt.skipped {
            0 => t!("menu-copied-as-prompt").to_owned(),
            count => t!("menu-copied-as-prompt-skipped", count = count),
        });
    }
}

#[derive(Default)]
struct Filters {
    include_extensions: Vec<String>,
    exclude_extensions: Vec<String>,
    include_folders: Vec<String>,
    exclude_folders: Vec<String>,
}

impl From<&Config> for Filters {
    fn from(config: &Config) -> Self {
        Self {
            include_extensions: rules(config.copy_prompt_include_extensions.as_deref(), true),
            exclude_extensions: rules(config.copy_prompt_exclude_extensions.as_deref(), true),
            include_folders: rules(config.copy_prompt_include_folders.as_deref(), false),
            exclude_folders: rules(config.copy_prompt_exclude_folders.as_deref(), false),
        }
    }
}

/// 用逗号分隔的规则为直接匹配的目录名或后缀，不是通配模式。
fn rules(text: Option<&str>, suffix: bool) -> Vec<String> {
    text.unwrap_or_default()
        .split([',', '，'])
        .map(str::trim)
        .filter(|rule| !rule.is_empty() && (!suffix || *rule != "."))
        .map(|rule| {
            if suffix && !rule.starts_with('.') {
                format!(".{}", rule.to_ascii_lowercase())
            } else if suffix {
                rule.to_ascii_lowercase()
            } else {
                rule.to_owned()
            }
        })
        .collect()
}

impl Filters {
    fn excludes_folder(&self, folder: &str) -> bool {
        folder.eq_ignore_ascii_case(".git")
            || self.exclude_folders.iter().any(|name| name == folder)
    }

    fn allows_file(&self, file: &str, folders: &[&str]) -> bool {
        let file = file.to_ascii_lowercase();
        // 工作树或子模块中的 .git 也可能是文件。
        if file == ".git" {
            return false;
        }
        let has_suffix = |suffix: &String| file.ends_with(suffix);
        !self.exclude_extensions.iter().any(has_suffix)
            && (self.include_extensions.is_empty()
                || self.include_extensions.iter().any(has_suffix))
            && (self.include_folders.is_empty()
                || self
                    .include_folders
                    .iter()
                    .any(|name| folders.contains(&name.as_str())))
    }
}

fn collect_prompt(
    targets: Vec<(PathBuf, PathBuf)>,
    mut unsaved: HashMap<PathBuf, ropey::Rope>,
    filters: &Filters,
) -> Result<Prompt, PromptCopyError> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut skipped = 0;
    let mut scanned = targets.len();
    if scanned > MAX_SCAN_ENTRIES {
        return Err(PromptCopyError::ScanLimit);
    }
    for (target, root) in targets {
        let kind = match fs::symlink_metadata(&target) {
            Ok(metadata) if target != root || !metadata.is_symlink() => metadata.kind,
            // 工作区本身允许通过符号链接打开。
            Ok(_) => Kind::Dir,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        let mut pending = vec![(target, kind)];
        while let Some((path, kind)) = pending.pop() {
            if !seen.insert(path.clone()) {
                continue;
            }
            let Some(relative) = winc_backend::relative_lossy(&path, &root) else {
                skipped += 1;
                continue;
            };
            let relative = if cfg!(windows) && !winc_backend::is_remote(&path) {
                relative.replace('\\', "/")
            } else {
                relative
            };
            let mut parts: Vec<_> = relative
                .split('/')
                .filter(|name| !name.is_empty())
                .collect();
            let name = if kind.is_dir() { None } else { parts.pop() };
            if parts.iter().any(|folder| filters.excludes_folder(folder)) {
                continue;
            }
            if kind.is_dir() {
                let Ok(entries) = fs::read_dir(&path) else {
                    skipped += 1;
                    continue;
                };
                let mut children = Vec::new();
                for entry in entries {
                    scanned += 1;
                    if scanned > MAX_SCAN_ENTRIES {
                        return Err(PromptCopyError::ScanLimit);
                    }
                    match entry {
                        Ok(entry) => children.push((entry.path(), entry.kind)),
                        Err(_) => skipped += 1,
                    }
                }
                children.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                pending.extend(children);
            } else if kind.is_file() {
                if name.is_some_and(|name| filters.allows_file(name, &parts)) {
                    if files.len() == MAX_PROMPT_FILES {
                        return Err(PromptCopyError::TooManyFiles);
                    }
                    let unsaved = unsaved.remove(&path);
                    files.push(PromptFile {
                        path,
                        name: relative,
                        unsaved,
                    });
                }
            } else {
                // 不顺着符号链接离开所选目录或进入循环。
                skipped += 1;
            }
        }
    }
    let mut prompt = winc_editor::prompt(files);
    prompt.skipped += skipped;
    Ok(prompt)
}
