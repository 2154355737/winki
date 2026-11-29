//! 按字符位置遍历当前文档的诊断，跳转后使用编辑器的提示气泡。

use winc_core::Lines;

use super::*;

impl App {
    /// 跳到下一处或上一处诊断，越过文档边界时从另一端继续。
    pub(in crate::app) fn step_lsp_problem(&mut self, forward: bool) {
        self.dismiss_lsp_tooltip();
        let Some(doc) = self.editor.active().filter(|doc| doc.lsp_attached()) else {
            return;
        };
        let head = doc.selection.head;
        let mut first = None;
        let mut last = None;
        let mut next = None;
        for (range, item) in doc.lsp_diagnostics(0..usize::MAX) {
            let at = range.start;
            first.get_or_insert((at, item));
            last = Some((at, item));
            if forward && at > head {
                next = Some((at, item));
                break;
            }
            if !forward && at < head {
                next = Some((at, item));
            }
        }
        let Some((offset, item)) = next.or(if forward { first } else { last }) else {
            return;
        };
        let message = item.message.clone();
        let line = doc.text().line_of(offset);
        self.jump_to(line, offset - doc.text().line_start(line), 0);
        self.hint_at_name(message);
    }
}
