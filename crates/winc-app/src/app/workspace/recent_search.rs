//! 开始页「最近」列表和项目名菜单共用的最近项搜索：按名称、别名或路径筛选目录、项目和文件。

use std::path::Path;

use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, PopupRow};

/// 查询 `query` 是否命中 `texts` 中的任一段（不区分大小写）；空白查询视为全部命中。
pub(crate) fn recent_query_matches(query: &str, texts: &[&str]) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }
    let query = query.to_lowercase();
    texts
        .iter()
        .any(|text| text.to_lowercase().contains(&query))
}

/// 按打开时间选择最近的行。两类均有记录且能显示两行时，各保留至少一行。
/// 未记录时间的条目排在末尾，目录在文件之前。
pub(crate) fn recent_rows(
    state: &winc_config::State,
    limit: usize,
) -> Vec<(crate::app::Recent<'_>, usize)> {
    use crate::app::Recent;

    if limit == 0 {
        return Vec::new();
    }
    let folders = state.recent.iter().map(|p| Recent::Folder(p)).enumerate();
    let files = state
        .recent_files
        .iter()
        .map(|p| Recent::File(p))
        .enumerate();
    let mut rows: Vec<_> = folders.chain(files).map(|(i, entry)| (entry, i)).collect();
    rows.sort_by_key(|(entry, _)| {
        let time = match entry {
            Recent::Folder(path) => state.recent_opened(path, true),
            Recent::File(path) => state.recent_opened(path, false),
        };
        std::cmp::Reverse(time)
    });
    if limit >= 2 && rows.len() > limit {
        let folder = matches!(rows[0].0, Recent::Folder(_));
        let same_kind =
            |(entry, _): &(Recent<'_>, usize)| matches!(entry, Recent::Folder(_)) == folder;
        if rows[..limit].iter().all(same_kind)
            && let Some(other) = rows[limit..].iter().find(|row| !same_kind(row)).copied()
        {
            rows[limit - 1] = other;
        }
    }
    rows.truncate(limit);
    rows
}

impl App {
    /// 开始页「最近」列表要画出的行：查询为空时与官方的混合列表相同；有查询时在完整列表中
    /// 筛选目录和文件，至多返回 `limit` 条，保持打开时间顺序。
    pub(crate) fn start_recent_rows<'a>(
        &'a self,
        query: &str,
        limit: usize,
    ) -> Vec<(crate::app::Recent<'a>, usize)> {
        use crate::app::Recent;

        if query.trim().is_empty() {
            return recent_rows(&self.state, limit);
        }
        recent_rows(&self.state, usize::MAX)
            .into_iter()
            .filter(|(entry, i)| match entry {
                Recent::Folder(_) => self.recent_item_matches(*i, query),
                Recent::File(path) => self.recent_file_matches(path, query),
            })
            .take(limit)
            .collect()
    }

    /// 最近文件是否与查询 `query` 匹配：显示名和路径片段均可命中。
    pub(crate) fn recent_file_matches(&self, file: &Path, query: &str) -> bool {
        let name = winc_editor::display_name(file);
        let path = file.to_string_lossy();
        let display = winc_editor::display_path(file, None);
        recent_query_matches(query, &[name.as_ref(), path.as_ref(), display.as_str()])
    }

    /// 最近列表第 `index` 项是否与查询 `query` 匹配：显示名、项目标注、别名和路径均可命中。
    pub(crate) fn recent_item_matches(&self, index: usize, query: &str) -> bool {
        let Some(folder) = self.state.recent.get(index) else {
            return false;
        };
        self.recent_folder_matches(folder, query, Some(index))
    }

    /// 目录或项目 `folder` 是否与查询 `query` 匹配；`index` 为它在最近列表中的下标，用于读取
    /// 菜单标题（含「（项目）」标注）。
    pub(crate) fn recent_folder_matches(
        &self,
        folder: &Path,
        query: &str,
        index: Option<usize>,
    ) -> bool {
        let title = self.recent_title(folder);
        let tag = self.recent_tag(folder).unwrap_or("");
        let label = index.map(|i| self.recent_label(i));
        let path = folder.to_string_lossy();
        let display = winc_editor::display_path(folder, None);
        recent_query_matches(
            query,
            &[
                title.as_str(),
                tag,
                label.as_ref().map_or("", |label| label.title.as_str()),
                label
                    .as_ref()
                    .and_then(|label| label.subtitle.as_deref())
                    .unwrap_or(""),
                path.as_ref(),
                display.as_str(),
            ],
        )
    }

    /// 开始页「最近」搜索框上的按键：`Esc` 先清空查询，已空时交还焦点；`↩` 打开第一条命中的
    /// 目录。其余按键按输入框处理。不绑定查找快捷键，以免抢走其他查找界面的 `Ctrl+F`。
    pub(in crate::app) fn on_key_start_recent(&mut self, event: &KeyEvent, base: &str, cmd: bool) {
        match &event.logical_key {
            Key::Named(NamedKey::Escape) if !self.start_recent.text().is_empty() => {
                self.edit_field(|field| {
                    field.set_text("");
                    true
                });
            }
            Key::Named(NamedKey::Escape) => {
                self.focus = Focus::Editor;
                self.request_redraw();
            }
            Key::Named(NamedKey::Enter) => {
                use crate::app::Recent;

                let action = self
                    .start_recent_rows(self.start_recent.text(), 1)
                    .into_iter()
                    .next()
                    .map(|(entry, index)| match entry {
                        Recent::Folder(_) => StartAction::Recent(index),
                        Recent::File(_) => StartAction::RecentFile(index),
                    });
                if let Some(action) = action {
                    self.run_start_action(action);
                }
            }
            _ => self.on_key_field(event, base, cmd),
        }
    }

    /// 为刚打开的项目名菜单加上最近列表搜索框，并把焦点放到搜索框上。
    pub(in crate::app) fn prepare_project_recent_search(&mut self) {
        let entries = self
            .overlays
            .context_menu
            .as_ref()
            .map(|menu| menu.entries.clone())
            .unwrap_or_default();
        let mut tag = 0isize;
        let mut new_window = None;
        collect_new_window_tag(&entries, &mut tag, &mut new_window);
        let Some(new_window) = new_window else {
            return;
        };
        let searchable = {
            let Some(popup) = self.popup_mut() else {
                return;
            };
            let rows = &popup.levels[0].rows;
            // 「从最近列表移除」子菜单和清空属于动作项，应始终可见，不要划进可筛选的最近段。
            let pos = rows.iter().position(|row| {
                is_recent_management_row(row, &entries)
                    || matches!(row, PopupRow::Item { tag, .. } if *tag == new_window)
            });
            let Some(pos) = pos else {
                return;
            };
            let until = if pos > 0 && matches!(rows[pos - 1], PopupRow::Separator) {
                pos - 1
            } else {
                pos
            };
            popup.enable_recent_search(until);
            popup.recent_searchable()
        };
        if searchable {
            self.project_recent = crate::field::TextField::default();
            self.focus = Focus::ProjectRecent;
        }
    }

    /// 按项目名菜单搜索框中的文字，重新列出第一级中的最近项；动作项保持不变。
    pub(in crate::app) fn apply_project_recent_filter(&mut self) {
        let query = self.project_recent.text().to_owned();
        let entries = self
            .overlays
            .context_menu
            .as_ref()
            .map(|menu| menu.entries.clone())
            .unwrap_or_default();
        let Some(popup) = self.popup() else {
            return;
        };
        let Some(until) = popup.recent_until else {
            return;
        };
        let all = popup.unfiltered(0);
        let hits: Vec<bool> = all
            .iter()
            .take(until)
            .map(|row| self.project_recent_row_matches(row, &query, &entries))
            .collect();
        if let Some(popup) = self.popup_mut() {
            popup.apply_recent_filter(&query, &hits);
        }
        self.request_redraw();
    }

    /// 菜单中的一行是否为与 `query` 匹配的最近项。
    fn project_recent_row_matches(
        &self,
        row: &PopupRow,
        query: &str,
        entries: &[MenuEntry],
    ) -> bool {
        match row {
            PopupRow::Item { tag, .. } => match MenuEntry::command_at(entries, *tag) {
                Some(MenuCommand::OpenRecent(i) | MenuCommand::OpenGroup(i)) => {
                    self.recent_item_matches(i, query)
                }
                _ => false,
            },
            PopupRow::Submenu { rows, label, .. } => {
                recent_query_matches(query, &[label.title.as_str()])
                    || rows
                        .iter()
                        .any(|row| self.project_recent_row_matches(row, query, entries))
            }
            _ => false,
        }
    }
}

/// 是否为「从最近列表移除」或「清空」所在的行（含子菜单）。
fn is_recent_management_row(row: &PopupRow, entries: &[MenuEntry]) -> bool {
    match row {
        PopupRow::Item { tag, .. } => matches!(
            MenuEntry::command_at(entries, *tag),
            Some(MenuCommand::ClearRecent | MenuCommand::RemoveRecentFolder(_))
        ),
        PopupRow::Submenu { rows, .. } => rows
            .iter()
            .any(|row| is_recent_management_row(row, entries)),
        _ => false,
    }
}

/// 在菜单项中找到「新建窗口」的编号，供项目名菜单划分最近项和动作项。
fn collect_new_window_tag(entries: &[MenuEntry], tag: &mut isize, found: &mut Option<isize>) {
    for entry in entries {
        match entry {
            MenuEntry::Item(command, _) | MenuEntry::Alternate(command, _) => {
                *tag += 1;
                if *command == MenuCommand::NewWindow {
                    *found = Some(*tag);
                }
            }
            MenuEntry::Submenu(_, items) => collect_new_window_tag(items, tag, found),
            MenuEntry::Separator => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::recent_query_matches;

    #[test]
    fn empty_query_matches_every_text() {
        assert!(recent_query_matches("", &["Winc", "docs"]));
        assert!(recent_query_matches("   ", &["Winc"]));
    }

    #[test]
    fn matching_is_case_insensitive_and_accepts_path_fragments() {
        assert!(recent_query_matches("winc", &["Winc"]));
        assert!(recent_query_matches("DOC", &["docs"]));
        assert!(recent_query_matches(
            "idea",
            &["Winc", r"D:\IntelliJ\IdeaProjectsi"]
        ));
        assert!(!recent_query_matches("alpha", &["Winc", "docs"]));
    }

    #[test]
    fn project_labels_and_aliases_are_searchable() {
        assert!(recent_query_matches(
            "项目",
            &["mine", "mine（项目）", "项目"]
        ));
        assert!(recent_query_matches(
            "project",
            &["mine (Project)", "Project"]
        ));
        assert!(recent_query_matches("团队", &["团队空间"]));
    }
}
