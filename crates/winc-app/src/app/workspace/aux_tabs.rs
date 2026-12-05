//! 辅助栏：编辑区下方和右侧的两个停靠面板。除终端外，大纲（移到辅助栏时）和放进面板的结果
//! （查找结果、书签、用法、定义）也以标签的形式放在这里，统称辅助标签。
//!
//! 辅助标签不属于哪个终端，一起排在其中一个面板第一栏的标签栏最左边（见 [`App::aux_dock`]），
//! 可以整体移到另一个面板。大纲在辅助栏时，辅助标签跟着它的位置（`editor.outlinePosition`）；
//! 否则跟着本次运行中移过的位置，没有移过时在默认面板。

use winc_config::OutlinePosition;

use super::search_dialog::ResultTab;
use super::*;
use crate::app::terminal::{DEFAULT_HEIGHT, Dock};

/// 面板标签栏上的一个辅助标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuxTab {
    /// 大纲。
    Outline,
    /// 结果标签，见 [`ResultTab`]。
    Result(ResultTab),
}

impl App {
    /// 大纲作为辅助标签显示在辅助栏中（`editor.outlinePosition` 为 `bottom` 或 `right`），而不是
    /// 在文件树下方。
    pub(crate) fn outline_docked(&self) -> bool {
        self.config.outline != Some(false)
            && (self.config.outline_position).is_some_and(|p| p != OutlinePosition::Sidebar)
    }

    /// 辅助标签所在的一侧是否在编辑区右侧（见本模块的说明）。
    pub(crate) fn aux_right(&self) -> bool {
        match self.config.outline_position {
            Some(OutlinePosition::Right) if self.outline_docked() => true,
            Some(OutlinePosition::Bottom) if self.outline_docked() => false,
            _ => (self.search_dialog.panel_right).unwrap_or_else(|| self.terminal_right()),
        }
    }

    /// 辅助标签所在的停靠面板。
    pub(crate) fn aux_dock(&self) -> Dock {
        if self.aux_right() == self.terminal_right() {
            Dock::Primary
        } else {
            Dock::Other
        }
    }

    /// 面板里有没有辅助标签。
    pub(crate) fn has_aux_tabs(&self) -> bool {
        self.outline_docked() || self.has_result_tabs()
    }

    /// 标签栏上的各个辅助标签，按顺序：大纲在前，其后是结果标签。
    pub(crate) fn aux_tabs(&self) -> Vec<AuxTab> {
        let outline = self.outline_docked().then_some(AuxTab::Outline);
        let results = self.result_tabs().into_iter().map(AuxTab::Result);
        outline.into_iter().chain(results).collect()
    }

    /// 辅助标签所在的面板正在显示某个辅助标签（而不是终端）。
    pub(crate) fn aux_tab_shown(&self) -> bool {
        self.outline_tab_shown() || self.docked_search_shown()
    }

    /// 大纲的标签正在显示。
    pub(crate) fn outline_tab_shown(&self) -> bool {
        self.panels.outline.in_panel
            && self.outline_docked()
            && self.terminal.dock_visible(self.aux_dock())
    }

    /// 正在显示的辅助标签。
    pub(crate) fn shown_aux_tab(&self) -> Option<AuxTab> {
        if self.outline_tab_shown() {
            Some(AuxTab::Outline)
        } else if self.docked_search_shown() {
            Some(AuxTab::Result(self.search_dialog.pinned))
        } else {
            None
        }
    }

    /// 第 `group` 栏放着辅助标签：辅助标签所在面板的第一栏。
    pub(crate) fn aux_tab_group(&self, group: usize) -> bool {
        self.terminal.dock_groups(self.aux_dock()).next() == Some(group)
    }

    /// 面板 `dock` 改为显示终端：其中的辅助标签不再显示。
    pub(in crate::app) fn hide_aux_tab(&mut self, dock: Dock) {
        if dock == self.aux_dock() {
            self.search_dialog.in_panel = false;
            self.panels.outline.in_panel = false;
        }
    }

    /// 打开辅助标签所在的面板，换到放辅助标签的第一栏（没有栏时建一个空栏）。
    pub(in crate::app) fn reveal_aux_panel(&mut self) {
        let dock = self.aux_dock();
        self.reveal_terminal_dock(dock);
        let group = self.ensure_terminal_dock_group(dock);
        self.focus_terminal_group(group);
        if !self.terminal.dock(dock).open {
            self.set_dock_open(dock, true);
        }
        if self.terminal.height <= 0.0 {
            self.terminal.height = DEFAULT_HEIGHT;
        }
    }

    /// 在辅助栏中显示大纲的标签，焦点交给大纲。
    pub(in crate::app) fn show_outline_tab(&mut self) {
        if !self.outline_docked() {
            return;
        }
        self.search_dialog.in_panel = false;
        self.panels.outline.in_panel = true;
        self.reveal_aux_panel();
        self.focus = Focus::Outline;
        self.panels.outline.selected = None;
        self.relayout();
        self.sync_outline(std::time::Instant::now());
        self.request_redraw();
    }

    /// 显示辅助标签 `tab`。
    pub(in crate::app) fn show_aux_tab(&mut self, tab: AuxTab) {
        match tab {
            AuxTab::Outline => self.show_outline_tab(),
            AuxTab::Result(tab) => {
                self.panels.outline.in_panel = false;
                self.show_result_tab(tab);
            }
        }
    }

    /// 关闭辅助标签 `tab`：大纲放回文件树下方，结果标签关掉。
    pub(in crate::app) fn close_aux_tab(&mut self, tab: AuxTab) {
        match tab {
            AuxTab::Outline => self.set_outline_position(OutlinePosition::Sidebar),
            AuxTab::Result(tab) => self.close_result_tab(tab),
        }
    }

    /// 把大纲放到 `position`：文件树下方，或下方、右侧的辅助栏（成为辅助标签，其余辅助标签随之
    /// 移过去），写回配置。移进辅助栏时显示它的标签。
    pub(in crate::app) fn set_outline_position(&mut self, position: OutlinePosition) {
        let was_shown = self.outline_tab_shown();
        let old = self.aux_dock();
        self.config.outline_position = Some(position);
        self.panels.outline.motion = None;
        self.save_config();
        if position == OutlinePosition::Sidebar {
            self.panels.outline.in_panel = false;
            if self.focus == Focus::Outline {
                self.focus = Focus::Editor;
            }
            if was_shown {
                self.after_aux_tab_closed(old);
            }
        } else {
            // 大纲回到文件树下方以后，其余辅助标签留在这一侧。
            self.search_dialog.panel_right = Some(position == OutlinePosition::Right);
            self.leave_aux_dock(old);
            self.show_outline_tab();
        }
        self.relayout();
        self.request_redraw();
    }

    /// 把辅助标签整体移到右侧（`right` 为真）或下方的面板；大纲在辅助栏时写回它的位置。
    pub(in crate::app) fn move_aux_tabs(&mut self, right: bool) {
        if right == self.aux_right() {
            return;
        }
        let old = self.aux_dock();
        let shown = self.shown_aux_tab();
        self.search_dialog.panel_right = Some(right);
        if self.outline_docked() {
            let position = if right {
                OutlinePosition::Right
            } else {
                OutlinePosition::Bottom
            };
            self.config.outline_position = Some(position);
            self.save_config();
        }
        self.leave_aux_dock(old);
        match shown {
            Some(tab) => self.show_aux_tab(tab),
            None => self.relayout(),
        }
        self.request_redraw();
    }

    /// 辅助标签离开了面板 `old`：面板里没有终端时收起。
    fn leave_aux_dock(&mut self, old: Dock) {
        if old != self.aux_dock() && !self.terminal.dock_has_tabs(old) {
            self.set_dock_open(old, false);
        }
    }

    /// 面板 `dock` 中显示的辅助标签关掉了：还有别的辅助标签时显示最后一个，否则显示终端；面板
    /// 里也没有终端时收起。
    pub(in crate::app) fn after_aux_tab_closed(&mut self, dock: Dock) {
        if let Some(&next) = self.aux_tabs().last() {
            return self.show_aux_tab(next);
        }
        self.search_dialog.in_panel = false;
        self.panels.outline.in_panel = false;
        if matches!(self.focus, Focus::Outline | Focus::SearchDock) {
            self.focus = Focus::Editor;
        }
        if !self.terminal.dock_has_tabs(dock) {
            self.set_dock_open(dock, false);
        }
        self.relayout();
        self.request_redraw();
    }
}
