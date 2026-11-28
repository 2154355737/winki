//! 搜索对话框在未打开目录时的布局与输入处理。

use winit::keyboard::{Key, NamedKey};

use super::*;

impl App {
    /// 搜索对话框是否正在提示打开目录。
    pub(crate) fn search_folder_prompt_shown(&self) -> bool {
        self.search_dialog.open && self.editor.workspace.is_none()
    }

    /// 在窗口内居中放置提示卡片，尺寸独立于搜索结果对话框。
    pub(super) fn search_folder_prompt_rect(&self) -> Rect {
        let window = self.layout.window;
        let w = 400.0_f32.min((window.w - 16.0).max(0.0));
        let h = 184.0_f32.min((window.h - 16.0).max(0.0));
        let x = (window.x + (window.w - w) / 2.0).round();
        let y = (window.y + (window.h - h) / 2.0).round();
        Rect::new(x, y, w, h)
    }

    /// 返回提示卡片上的命中目标，卡片的空白处遮挡下方的部件。
    pub(super) fn search_folder_prompt_part_at(
        &self,
        parts: &DialogParts,
        x: f32,
        y: f32,
    ) -> Option<DialogPart> {
        if !parts.card.contains(x, y) {
            return None;
        }
        Some(if parts.close.contains(x, y) {
            DialogPart::Close
        } else if self
            .hits
            .search_dialog_open_folder
            .is_some_and(|rect| rect.contains(x, y))
        {
            DialogPart::OpenFolder
        } else {
            DialogPart::Body
        })
    }

    /// 提示显示时只响应 Esc 和回车，其余不是快捷键的按键不交给输入框。
    pub(in crate::app) fn search_folder_prompt_key(&mut self, key: &Key) -> bool {
        if !self.search_folder_prompt_shown() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => self.close_search_dialog(),
            Key::Named(NamedKey::Enter) => self.open_folder_from_search_dialog(),
            _ => {}
        }
        true
    }

    /// 先关闭搜索对话框，再打开目录选择面板。
    pub(super) fn open_folder_from_search_dialog(&mut self) {
        self.close_search_dialog();
        self.pick_search_folder();
    }
}
