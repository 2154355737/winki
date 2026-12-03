//! 最近列表的移除。

use super::{Path, State};

impl State {
    /// 移除最近目录，保留现场和下次启动所需的记录。
    pub fn remove_recent_folder(&mut self, folder: &Path) {
        self.recent.retain(|path| path != folder);
        self.assign_badges();
    }

    /// 清空最近列表，保留现场和下次启动所需的记录。
    pub fn clear_recent(&mut self) {
        self.recent.clear();
        self.recent_files.clear();
        self.assign_badges();
    }

    /// 最近列表的显示内容是否变化。
    pub fn recent_display_changed(&self, previous: &Self) -> bool {
        self.recent != previous.recent || self.recent_files != previous.recent_files
    }
}
