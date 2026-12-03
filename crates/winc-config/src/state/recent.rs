//! 最近列表的排序、移除和别名。

use super::{BTreeMap, Json, MAX_RECENT, MAX_RECENT_FILES, Path, PathBuf, State};

/// 最近列表的附加状态。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecentDetails {
    folder_times: BTreeMap<PathBuf, u64>,
    file_times: BTreeMap<PathBuf, u64>,
    system_files: Option<Vec<PathBuf>>,
    aliases: BTreeMap<PathBuf, String>,
    cleared: u64,
    removed_files: BTreeMap<PathBuf, u64>,
}

/// 别名允许的最大字符数。
const ALIAS_LENGTH: usize = 128;

impl State {
    /// 移除最近目录，保留现场和下次启动所需的记录。
    pub fn remove_recent_folder(&mut self, folder: &Path, open: bool) {
        self.recent.retain(|path| path != folder);
        self.forget_folder_details(folder, open);
        self.assign_badges();
    }

    /// 清空最近列表，保留现场、下次启动所需的记录和打开项目的别名。
    pub fn clear_recent(&mut self, open: &[PathBuf], time: u64) {
        self.recent.clear();
        self.recent_files.clear();
        self.recent_details.system_files = None;
        self.recent_details.folder_times.clear();
        self.recent_details.file_times.clear();
        self.recent_details.cleared = self.recent_details.cleared.max(time);
        self.recent_details
            .removed_files
            .retain(|_, removed| *removed > time);
        let keep = |path: &PathBuf| {
            open.contains(path) || self.last.as_ref() == Some(path) || self.others.contains(path)
        };
        self.recent_details.aliases.retain(|path, _| keep(path));
        for session in &mut self.sessions {
            if session.project.is_none() && !keep(&session.folder) {
                session.name = None;
            }
        }
        self.assign_badges();
    }

    /// 移除最近文件，防止之前打开的记录在稍后写入时恢复。
    pub fn remove_recent_file(&mut self, file: &Path, time: u64) {
        self.forget_file(file);
        let removed = &mut self.recent_details.removed_files;
        removed.insert(file.to_path_buf(), time);
        if removed.len() > MAX_RECENT_FILES
            && let Some(oldest) = removed
                .iter()
                .min_by_key(|(_, time)| *time)
                .map(|(p, _)| p.clone())
        {
            removed.remove(&oldest);
        }
    }

    /// 返回列表中的打开时间，旧记录没有时间。
    pub fn recent_opened(&self, path: &Path, folder: bool) -> Option<u64> {
        let times = if folder {
            &self.recent_details.folder_times
        } else {
            &self.recent_details.file_times
        };
        times.get(path).copied()
    }

    /// 记录一次打开目录的时间。
    pub fn remember_recent_folder(&mut self, folder: &Path, time: u64) {
        if self
            .recent_opened(folder, true)
            .is_some_and(|previous| previous > time)
        {
            return;
        }
        self.remember(folder);
        self.recent_details
            .folder_times
            .insert(folder.to_path_buf(), time);
    }

    /// 记录从窗口外打开的文件，系统列表沿用该来源及其原有上限。
    pub fn remember_external_file(&mut self, file: &Path, time: u64) {
        if let Some(files) = &mut self.recent_details.system_files {
            files.retain(|path| path != file);
            files.insert(0, file.to_path_buf());
            files.truncate(MAX_RECENT_FILES);
        }
        self.merge_recent_files(&[(file.to_path_buf(), time)], true);
    }

    /// 合并窗口积累的文件打开记录，保留各窗口实际打开的先后顺序。
    pub fn merge_recent_files(&mut self, files: &[(PathBuf, u64)], external: bool) {
        if !external && !files.is_empty() && self.recent_details.system_files.is_none() {
            self.recent_details.system_files = Some(self.recent_files.clone());
        }
        for (file, time) in files {
            if *time <= self.recent_details.cleared
                || self
                    .recent_details
                    .removed_files
                    .get(file)
                    .is_some_and(|removed| time <= removed)
                || self
                    .recent_opened(file, false)
                    .is_some_and(|previous| previous > *time)
            {
                continue;
            }
            self.recent_files.retain(|path| path != file);
            self.recent_files.insert(0, file.clone());
            self.recent_details.file_times.insert(file.clone(), *time);
        }
        let opened = &self.recent_details.file_times;
        self.recent_files
            .sort_by_key(|path| std::cmp::Reverse(opened.get(path)));
        self.recent_files.truncate(MAX_RECENT_FILES);
        self.prune_recent_details();
    }

    /// 返回程序坞和跳转列表使用的历史。
    pub fn system_recent_files(&self) -> &[PathBuf] {
        self.recent_details
            .system_files
            .as_deref()
            .unwrap_or(&self.recent_files)
    }

    /// 返回目录、项目或远端目录的别名，兼容现场中原有的组名。
    pub fn recent_alias(&self, folder: &Path) -> Option<&str> {
        self.recent_details
            .aliases
            .get(folder)
            .map(String::as_str)
            .or_else(|| {
                let session = self.session_for(folder)?;
                (session.project.is_none() && !session.folders.is_empty())
                    .then_some(session.name.as_deref())
                    .flatten()
            })
    }

    /// 保存显示用的别名，空白时清除。
    pub fn set_recent_alias(&mut self, folder: &Path, name: &str) {
        let name: String = name.trim().chars().take(ALIAS_LENGTH).collect();
        if let Some(session) = self
            .sessions
            .iter_mut()
            .find(|session| session.folder == folder)
            && session.project.is_none()
            && !session.folders.is_empty()
        {
            session.name = (!name.is_empty()).then_some(name);
            self.recent_details.aliases.remove(folder);
            return;
        }
        if name.is_empty() {
            self.recent_details.aliases.remove(folder);
        } else {
            let aliases = &mut self.recent_details.aliases;
            if aliases.len() < MAX_RECENT + super::MAX_SESSIONS || aliases.contains_key(folder) {
                aliases.insert(folder.to_path_buf(), name);
            }
        }
    }

    /// 最近列表的显示内容是否变化。
    pub fn recent_display_changed(&self, previous: &Self) -> bool {
        self.recent != previous.recent
            || self.recent_files != previous.recent_files
            || self.recent_details.folder_times != previous.recent_details.folder_times
            || self.recent_details.file_times != previous.recent_details.file_times
            || self.recent_details.aliases != previous.recent_details.aliases
            || self.recent.iter().any(|path| {
                let current = self
                    .session_for(path)
                    .map(|s| (s.folders.len(), s.name.as_deref()));
                let earlier = previous
                    .session_for(path)
                    .map(|s| (s.folders.len(), s.name.as_deref()));
                current != earlier
            })
    }

    pub(super) fn forget_folder_details(&mut self, folder: &Path, open: bool) {
        self.recent_details.folder_times.remove(folder);
        if !open
            && self.last.as_deref() != Some(folder)
            && !self.others.iter().any(|path| path == folder)
        {
            self.recent_details.aliases.remove(folder);
            if let Some(session) = self
                .sessions
                .iter_mut()
                .find(|session| session.folder == folder)
                && session.project.is_none()
            {
                session.name = None;
            }
        }
    }

    pub(super) fn forget_file_details(&mut self, file: &Path) {
        self.recent_details.file_times.remove(file);
        if let Some(files) = &mut self.recent_details.system_files {
            files.retain(|path| path != file);
        }
    }

    pub(super) fn prune_recent_details(&mut self) {
        self.recent_details
            .folder_times
            .retain(|path, _| self.recent.contains(path));
        self.recent_details
            .file_times
            .retain(|path, _| self.recent_files.contains(path));
        self.recent_details.aliases.retain(|path, _| {
            self.recent.contains(path)
                || self.sessions.iter().any(|session| session.folder == *path)
        });
    }

    pub(super) fn rename_recent_details(&mut self, from: &Path, to: &Path) {
        if let Some(name) = self.recent_details.aliases.remove(from) {
            self.recent_details
                .aliases
                .entry(to.to_path_buf())
                .or_insert(name);
        }
        if let Some(time) = self.recent_details.folder_times.remove(from) {
            self.recent_details
                .folder_times
                .entry(to.to_path_buf())
                .or_insert(time);
        }
    }

    pub(super) fn read_recent_details(&mut self, root: &BTreeMap<String, Json>) {
        let times = |key, limit| -> BTreeMap<PathBuf, u64> {
            root.get(key)
                .and_then(Json::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(path, value)| Some((PathBuf::from(path), read_time(value)?)))
                .take(limit)
                .collect()
        };
        self.recent_details.folder_times = times("recentFolderOpened", MAX_RECENT);
        self.recent_details.file_times = times("recentFileOpened", MAX_RECENT_FILES);
        self.recent_details.removed_files = times("recentRemovedFiles", MAX_RECENT_FILES);
        self.recent_details.cleared = root.get("recentCleared").and_then(read_time).unwrap_or(0);
        self.recent_details.system_files = root
            .get("systemRecentFiles")
            .and_then(Json::as_array)
            .map(|items| {
                let mut files = Vec::new();
                for file in items.iter().filter_map(Json::as_str).map(PathBuf::from) {
                    if !files.contains(&file) {
                        files.push(file);
                        if files.len() == MAX_RECENT_FILES {
                            break;
                        }
                    }
                }
                files
            });
        if let Some(aliases) = root.get("recentAliases").and_then(Json::as_object) {
            for (path, name) in aliases {
                let path = PathBuf::from(path);
                if let Some(name) = name.as_str().filter(|name| !name.trim().is_empty())
                    && (self.recent.contains(&path) || self.session_for(&path).is_some())
                {
                    self.set_recent_alias(&path, name);
                }
            }
        }
        self.prune_recent_details();
    }

    pub(super) fn write_recent_details(&self, fields: &mut Vec<(&'static str, Json)>) {
        let times = |entries: &BTreeMap<PathBuf, u64>| {
            Json::object(entries.iter().map(|(path, time)| {
                (
                    path.to_string_lossy().into_owned(),
                    Json::Number(*time as f64),
                )
            }))
        };
        let details = &self.recent_details;
        if !details.folder_times.is_empty() {
            fields.push(("recentFolderOpened", times(&details.folder_times)));
        }
        if !details.file_times.is_empty() {
            fields.push(("recentFileOpened", times(&details.file_times)));
        }
        if let Some(files) = &details.system_files {
            fields.push((
                "systemRecentFiles",
                Json::Array(
                    files
                        .iter()
                        .map(|path| Json::String(path.to_string_lossy().into_owned()))
                        .collect(),
                ),
            ));
        }
        if details.cleared != 0 {
            fields.push(("recentCleared", Json::Number(details.cleared as f64)));
        }
        if !details.removed_files.is_empty() {
            fields.push(("recentRemovedFiles", times(&details.removed_files)));
        }
        if !details.aliases.is_empty() {
            fields.push((
                "recentAliases",
                Json::object(details.aliases.iter().map(|(path, name)| {
                    (
                        path.to_string_lossy().into_owned(),
                        Json::String(name.clone()),
                    )
                })),
            ));
        }
    }
}

/// 读取可以在 JSON 数字中精确保存的时间。
fn read_time(value: &Json) -> Option<u64> {
    let time = value.as_number()?;
    (time > 0.0 && time < (1u64 << 53) as f64 && time.fract() == 0.0).then_some(time as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;

    #[test]
    fn recent_details_round_trip_and_preserve_legacy_lists() {
        let folder = Path::new("/projects/team.winc-project");
        let file = Path::new("/projects/example.rs");
        let external = Path::new("/elsewhere/outside.txt");
        let renamed = Path::new("/work/team.winc-project");
        let mut legacy = State::default();
        legacy.remember(folder);
        legacy.remember_file(external);
        let old = legacy.to_json();
        assert_eq!(State::parse(&old).to_json(), old);

        let mut state = State::parse(&old);
        state.remember_recent_folder(folder, 10);
        state.merge_recent_files(&[(file.to_path_buf(), 12)], false);
        state.set_recent_alias(folder, &"项".repeat(ALIAS_LENGTH + 10));
        state.rename_folder(folder, renamed);
        let text = state.to_json();
        let mut state = State::parse(&text);
        assert_eq!(state.to_json(), text);
        assert_eq!(state.recent_opened(renamed, true), Some(10));
        assert_eq!(state.recent_opened(file, false), Some(12));
        assert_eq!(state.recent_files, [file, external]);
        assert_eq!(state.system_recent_files(), [external]);
        assert_eq!(
            state.recent_alias(renamed).unwrap().chars().count(),
            ALIAS_LENGTH
        );

        state.set_session(Session {
            folder: renamed.to_path_buf(),
            ..Session::default()
        });
        state.last = Some(renamed.to_path_buf());
        state.clear_recent(&[renamed.to_path_buf()], 13);
        let mut state = State::parse(&state.to_json());
        state.merge_recent_files(&[(file.to_path_buf(), 12)], false);
        assert!(state.recent_files.is_empty() && state.system_recent_files().is_empty());
        assert!(state.last_session().is_some());
        assert!(state.recent_alias(renamed).is_some());
        state.last = None;
        state.remove_recent_folder(renamed, false);
        assert!(state.recent_alias(renamed).is_none());
        assert!(!state.to_json().contains("recentAliases"));
    }
}
