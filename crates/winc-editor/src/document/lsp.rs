//! 文档的语言服务器状态，在同一处捕获编辑和移动诊断。

mod diagnostics;

use std::ops::Range;

use ropey::Rope;
use winc_lsp::{Change, Diagnostic, DocumentChanges, PositionEncoding, SyncKind};

use super::Document;
use super::edits::ByteEdit;
use diagnostics::Diagnostics;

/// 已接入语言服务器的文档同步状态。未接入的文档不分配此状态。
pub(crate) struct Attached {
    /// 服务器协商的位置编码。
    encoding: PositionEncoding,
    /// 服务器接受的文本变更同步方式。
    sync: SyncKind,
    /// 尚未取走的增量改动，按实际编辑顺序排列。
    pending: Vec<Change>,
    /// 下次取走改动时是否返回当前全文。
    full: bool,
    /// 按当前文本中的字符位置查询的诊断。
    diagnostics: Diagnostics,
}

impl Attached {
    /// 按修改前的文本记录一处改动，并调整诊断端点。
    ///
    /// 任一协议端点无法表示时，舍弃尚未发送的增量改动，下一次改为发送全文。
    pub(crate) fn edit(
        &mut self,
        text: Option<&Rope>,
        start: usize,
        removed: usize,
        inserted: &str,
    ) {
        if removed == 0 && inserted.is_empty() {
            return;
        }
        let end = start + removed;
        if self.sync == SyncKind::Full {
            self.full = true;
        } else if self.sync == SyncKind::Incremental && !self.full {
            let range = text.and_then(|text| {
                let start = self.encoding.position(text, start)?;
                let end = if removed == 0 {
                    start
                } else {
                    self.encoding.position(text, end)?
                };
                Some(winc_lsp::Range { start, end })
            });
            if let Some(range) = range {
                self.pending.push(Change {
                    range,
                    text: inserted.to_owned(),
                });
            } else {
                // 协议位置不能表示 CRLF 中间的字符边界。
                self.pending.clear();
                self.full = true;
            }
        }
        self.diagnostics.edit(start, end, inserted);
    }
}

impl Document {
    /// 此文档是否可以交给本机语言服务器。
    pub fn supports_lsp(&self) -> bool {
        self.path
            .as_deref()
            .is_some_and(|path| path.is_absolute() && !winc_backend::is_remote(path))
            && !self.readonly
            && !self.is_pending()
            && self.shows_text()
            && self.text.rope().is_some()
    }

    /// 返回从版本 `revision` 至今的每一次字节改动，从早到晚排列，不合并。
    ///
    /// 服务器的应答晚于后续编辑到达时，据此逐次换算位置：合并成一处会覆盖两次改动之间未变的
    /// 文本。版本未变时返回空表；无法判断时（规则同 [`Document::byte_edit_since`]）返回 `None`。
    pub fn byte_edits_since(&self, revision: u64) -> Option<Vec<ByteEdit>> {
        self.edits.bytes_each_since(revision, self.revision)
    }

    /// 开始跟踪编辑，并返回打开通知所需的文本快照。不支持语言服务器时返回空值。
    ///
    /// 已有的跟踪状态由新的连接替换。初始快照对应当前编辑器版本。
    pub fn attach_lsp(&mut self, encoding: PositionEncoding, sync: SyncKind) -> Option<Rope> {
        if !self.supports_lsp() {
            return None;
        }
        self.lsp = Some(Box::new(Attached {
            encoding,
            sync,
            pending: Vec::new(),
            full: false,
            diagnostics: Diagnostics::default(),
        }));
        self.text.rope().cloned()
    }

    /// 停止跟踪，清除待发送的修改与当前诊断。
    pub fn detach_lsp(&mut self) {
        self.lsp = None;
    }

    /// 是否已开始跟踪此文档的编辑。
    pub fn lsp_attached(&self) -> bool {
        self.lsp.is_some()
    }

    /// 取走截至当前版本的改动。需要发送全文时返回当前文本的快照。
    pub fn drain_lsp_changes(&mut self) -> Option<DocumentChanges> {
        let lsp = self.lsp.as_mut()?;
        if std::mem::take(&mut lsp.full) {
            self.text.rope().cloned().map(DocumentChanges::Full)
        } else if lsp.pending.is_empty() {
            None
        } else {
            Some(DocumentChanges::Incremental(std::mem::take(
                &mut lsp.pending,
            )))
        }
    }

    /// 文本从磁盘重读或追加后，清除旧诊断和增量改动，按同步方式安排全文。
    ///
    /// 换入的内容不再符合接入条件时解除跟踪。
    pub(super) fn reset_lsp_text(&mut self) {
        if self.lsp.is_none() {
            return;
        }
        if !self.supports_lsp() {
            self.detach_lsp();
        } else if let Some(lsp) = &mut self.lsp {
            lsp.pending.clear();
            lsp.full = lsp.sync != SyncKind::None;
            lsp.diagnostics = Diagnostics::default();
        }
    }

    /// 安装与指定编辑器版本对应的诊断。版本落后或未跟踪此文档时返回 `false`。
    ///
    /// 调用方根据服务器的文档版本确定编辑器版本。未带版本的诊断以最近发送的文本版本为准。
    pub fn set_lsp_diagnostics(&mut self, revision: u64, items: Vec<Diagnostic>) -> bool {
        if revision != self.revision {
            return false;
        }
        let (Some(lsp), Some(text)) = (&mut self.lsp, self.text.rope()) else {
            return false;
        };
        lsp.diagnostics = Diagnostics::new(items.into_iter().filter_map(|item| {
            let range = lsp.encoding.char_range(text, item.range)?;
            Some((range, item))
        }));
        true
    }

    /// 返回与可见行范围相交的诊断，按字符起点排序。行范围从 0 起，末端不含。
    pub fn lsp_diagnostics(
        &self,
        lines: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, &Diagnostic)> {
        let visible = self.lsp.as_ref().and(self.text.rope()).and_then(|text| {
            if lines.start >= text.len_lines() {
                return None;
            }
            let start = text.line_to_char(lines.start);
            let end = text.line_to_char(lines.end.min(text.len_lines()));
            (lines.start < lines.end).then_some((start, end, lines.end >= text.len_lines()))
        });
        self.lsp.iter().flat_map(move |lsp| {
            visible
                .into_iter()
                .flat_map(move |(start, end, eof)| lsp.diagnostics.intersect(start, end, eof))
        })
    }
}

#[cfg(test)]
mod tests;
