//! 启用提示与常驻内存估算。目录扫描和进程采样均在后台执行。

use super::*;

impl App {
    /// 分发查找、估算及采样的结果。
    pub(in crate::app) fn lsp_task(&mut self, task: Background) {
        match task {
            Background::Probe(probe) => self.lsp_probed(probe),
        }
    }
}
