//! 项目名菜单中的键入搜索：菜单打开后直接键入文字，菜单顶部出现一行写出键入的文字，下面只列出
//! 与之匹配的最近目录和项目。
//!
//! 搜索范围是整个最近目录列表，含菜单没有列出的部分，不含当前目录，也不含单独打开的文件。匹配
//! 规则与「打开最近的项目」面板相同（见 [`entry_rank`]）。`⌫` 删去最后一个字，`Esc` 先清空
//! 搜索，清空后回到原来的菜单。

use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::input::palette::needle;
use crate::app::workspace::recent::entry_rank;

/// 项目名菜单键入搜索的状态。
#[derive(Debug, Clone, Default)]
pub(crate) struct RecentSearch {
    /// 可供搜索的各个最近目录，第一次键入时准备，还没有键入时为 `None`。
    found: Option<Vec<Candidate>>,
    /// 输入法正在组字的文字。
    pub preedit: String,
}

/// 可供搜索的一个最近目录。
#[derive(Debug, Clone)]
struct Candidate {
    /// 在最近列表中的下标。
    index: usize,
    /// 查找时用到的显示的名字、本身的名字和上级目录。
    keys: (String, String, String),
    /// 列在菜单中的一行。
    row: PopupRow,
}

/// 搜索结果中最近列表第 `index` 项那一行的编号：取负数，与菜单项从 1 起的编号区分开。
fn found_tag(index: usize) -> isize {
    -1 - index as isize
}

impl App {
    /// 项目名菜单打开着、可以键入搜索时返回其搜索状态。
    fn recent_search(&self) -> Option<&RecentSearch> {
        self.popup()?.search.as_ref()
    }

    /// 是否打开着可以键入搜索的项目名菜单：此时输入法的文字交给菜单。
    pub(in crate::app) fn recent_search_open(&self) -> bool {
        self.recent_search().is_some()
    }

    /// 项目名菜单上的按键 `key`，`text` 为这次按键输入的文字。交给搜索处理时返回 `true`。
    ///
    /// 可以打印的文字追加到搜索文字后面。搜索文字不空时，空格是文字，`⌫` 删去最后一个字，
    /// `Esc` 清空搜索。带 `⌘` 或 `⌃` 的按键以及方向键、回车仍按菜单处理。
    pub(super) fn recent_search_key(&mut self, key: &Key, text: Option<&str>) -> bool {
        let mods = self.pointer.modifiers;
        if mods.control_key() || mods.super_key() || !self.recent_search_open() {
            return false;
        }
        let Some(popup) = self.popup() else {
            return false;
        };
        let mut query = popup.query.clone();
        match key {
            Key::Character(typed) => {
                let typed = text.unwrap_or(typed);
                if typed.chars().any(char::is_control) {
                    return false;
                }
                query.push_str(typed);
            }
            Key::Named(NamedKey::Space) if !query.is_empty() => query.push(' '),
            Key::Named(NamedKey::Backspace) if !query.is_empty() => _ = query.pop(),
            Key::Named(NamedKey::Escape) if !query.is_empty() => query.clear(),
            _ => return false,
        }
        self.search_recent(query);
        true
    }

    /// 项目名菜单打开着时处理输入法事件 `ime`：组字的文字写在搜索文字后面，提交的文字追加到搜索
    /// 文字中。已处理时返回 `true`。
    pub(in crate::app) fn recent_search_ime(&mut self, ime: &winit::event::Ime) -> bool {
        use winit::event::Ime;

        let Some(popup) = self.popup_mut() else {
            return false;
        };
        let query = popup.query.clone();
        let Some(search) = popup.search.as_mut() else {
            return false;
        };
        match ime {
            Ime::Preedit(text, _) => {
                search.preedit.clone_from(text);
                self.search_recent(query);
            }
            Ime::Commit(text) => {
                search.preedit.clear();
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                self.search_recent(query + &text);
            }
            Ime::Disabled => {
                search.preedit.clear();
                self.search_recent(query);
            }
            Ime::Enabled => return false,
        }
        true
    }

    /// 按搜索文字 `query` 重新列出项目名菜单的第一级：搜索文字和组字的文字都为空时恢复原来的
    /// 菜单项。否则第一行写出键入的文字，下面是匹配的最近目录，先列匹配程度高的，同一等级内保持
    /// 最近列表的顺序。
    fn search_recent(&mut self, query: String) {
        if self.recent_search().is_some_and(|s| s.found.is_none()) {
            let found = self.recent_candidates();
            if let Some(search) = self.popup_mut().and_then(|p| p.search.as_mut()) {
                search.found = Some(found);
            }
        }
        let Some(popup) = self.popup_mut() else {
            return;
        };
        let Some(search) = &popup.search else {
            return;
        };
        let rows = (!query.is_empty() || !search.preedit.is_empty()).then(|| {
            let needle = needle(&query);
            let found = search.found.as_deref().unwrap_or_default();
            let mut ranked: Vec<(u8, usize)> = (found.iter().enumerate())
                .filter_map(|(i, candidate)| {
                    let (title, own, parent) = &candidate.keys;
                    if needle.is_empty() {
                        return Some((0, i));
                    }
                    entry_rank(&needle, title, own, parent).map(|rank| (rank, i))
                })
                .collect();
            ranked.sort_unstable();
            let mut rows = vec![PopupRow::Query(format!("{query}{}", search.preedit))];
            if ranked.is_empty() {
                rows.push(super::popup::no_match_row());
            }
            rows.extend(ranked.into_iter().map(|(_, i)| found[i].row.clone()));
            rows
        });
        popup.show_rows(query, rows);
        self.request_redraw();
    }

    /// 准备可供搜索的最近目录：最近列表中当前目录以外的各项，与弹出菜单时记下的最近列表对应。
    fn recent_candidates(&self) -> Vec<Candidate> {
        let Some(menu) = self.overlays.context_menu.as_ref() else {
            return Vec::new();
        };
        let current = self.session_path();
        (self.state.recent.iter().enumerate())
            .filter(|&(i, folder)| {
                Some(folder.as_path()) != current && menu.recent.get(i) == Some(folder)
            })
            .filter_map(|(index, _)| {
                let keys = self.recent_entry_keys(index)?;
                let command = MenuCommand::OpenRecent(index);
                let row = PopupRow::Item {
                    label: self.menu_label(command),
                    icon: self.menu_icon_kind(command),
                    key: String::new(),
                    enabled: true,
                    checked: false,
                    checkable: false,
                    danger: false,
                    tag: found_tag(index),
                };
                Some(Candidate { index, keys, row })
            })
            .collect()
    }

    /// 选中编号为 `tag` 的搜索结果：关掉菜单，打开这个最近目录，按住 `⌥` 时在新窗口中打开。
    /// `tag` 不是搜索结果时返回 `false`，不做什么。
    ///
    /// 搜索结果可能不在菜单项中（菜单只列出最近列表的前几项），不经过 [`App::run_menu_command`]
    /// 对菜单项的校验。
    pub(super) fn choose_recent_found(&mut self, tag: isize) -> bool {
        let found = self.recent_search().and_then(|search| {
            let found = search.found.as_deref()?;
            found.iter().find(|c| found_tag(c.index) == tag)
        });
        let Some(index) = found.map(|candidate| candidate.index) else {
            return false;
        };
        let Some(menu) = self.overlays.context_menu.take() else {
            return false;
        };
        self.overlays.menu_button = None;
        if let Some(folder) = menu.recent.get(index) {
            self.open_recent_folder(folder, self.pointer.modifiers.alt_key());
        }
        true
    }

    /// 窗口内菜单中编号为 `tag` 的命令。
    ///
    /// 项目名菜单中按住 `⌥` 选中最近目录时换成「在新窗口中打开」，与系统菜单中按住 `⌥` 显示的
    /// 备选项相同。
    pub(super) fn popup_command(&self, tag: isize) -> Option<MenuCommand> {
        let menu = self.overlays.context_menu.as_ref()?;
        let project = menu.target == MenuTarget::Project;
        Some(match MenuEntry::command_at(&menu.entries, tag)? {
            MenuCommand::OpenRecent(i) if project && self.pointer.modifiers.alt_key() => {
                MenuCommand::OpenRecentInNewWindow(i)
            }
            command => command,
        })
    }
}
