//! 在名称处打开通用单行输入框，并应用语言服务器返回的编辑。

use winc_lsp::{InteractiveRequest, PositionEncoding, RenameTarget, Request};

use super::features::Feature;
use super::*;
use crate::app::Focus;
use crate::field::TextField;

/// 重命名的输入和原始查询位置。
pub(crate) struct RenameInput {
    /// 输入的新名称。
    pub(crate) field: TextField,
    /// 输入框所在的字符位置。
    pub(crate) anchor: usize,
    /// 编辑发生前的光标位置。
    position: usize,
    /// 输入框所属文档。
    doc: DocumentId,
    /// 服务器验证时的文本版本。
    revision: u64,
}

impl App {
    /// 请求服务器验证光标处的名称，或直接使用当前名称。
    pub(in crate::app) fn show_lsp_rename(&mut self) {
        let Some(caps) = self.lsp_caps().filter(|caps| caps.interactive.rename) else {
            self.hint_at_name(t!("lsp-rename-unavailable"));
            return;
        };
        if caps.interactive.prepare_rename {
            self.request_lsp(Feature::PrepareRename, |doc, caps| {
                let position = caps
                    .encoding
                    .position(doc.text().rope()?, doc.selection.head)?;
                Some(Request::Interactive(InteractiveRequest::PrepareRename(
                    position,
                )))
            });
        } else {
            self.lsp_rename_target(caps.encoding, Some(RenameTarget::Default));
        }
    }

    /// 根据服务器报告的范围和初始名称打开输入框。
    pub(super) fn lsp_rename_target(
        &mut self,
        encoding: PositionEncoding,
        target: Option<RenameTarget>,
    ) {
        let Some(target) = target else {
            self.hint_at_name(t!("lsp-rename-unavailable"));
            return;
        };
        let Some(doc) = self
            .editor
            .active()
            .filter(|doc| doc.readonly_reason().is_none())
        else {
            return;
        };
        let (span, placeholder) = match target {
            RenameTarget::Default => (self.name_span().map(|(start, end)| start..end), None),
            RenameTarget::Range { range, placeholder } => (
                doc.text()
                    .rope()
                    .and_then(|rope| encoding.char_range(rope, range)),
                placeholder,
            ),
        };
        let Some(span) = span.filter(|span| !span.is_empty()) else {
            self.hint_at_name(t!("lsp-rename-unavailable"));
            return;
        };
        let Some(initial) = placeholder.or_else(|| doc.text_range(span.start, span.end)) else {
            return;
        };
        let mut field = TextField::default();
        field.set_text(&initial);
        field.select_all();
        let input = RenameInput {
            field,
            anchor: span.start,
            position: doc.selection.head,
            doc: doc.id,
            revision: doc.revision,
        };
        self.close_prompt();
        self.dismiss_lsp_hover();
        self.dismiss_lsp_completion();
        self.focus = Focus::Prompt;
        self.lsp.rename = Some(input);
        self.reset_blink();
        self.request_redraw();
    }

    /// 取出输入框，绘制完成后原样放回。
    pub(crate) fn take_lsp_rename(&mut self) -> Option<RenameInput> {
        self.lsp.rename.take()
    }

    /// 放回本帧绘制后的输入框。
    pub(crate) fn restore_lsp_rename(&mut self, input: RenameInput) {
        self.lsp.rename = Some(input);
    }

    /// 返回当前持有焦点的重命名输入框。
    pub(in crate::app) fn lsp_rename_field(&mut self) -> Option<&mut TextField> {
        self.lsp.rename.as_mut().map(|input| &mut input.field)
    }

    /// 当前是否正在输入符号的新名称。
    pub(in crate::app) fn lsp_renaming(&self) -> bool {
        self.lsp.rename.is_some()
    }

    /// 放弃尚未发出的重命名，恢复编辑区焦点。
    pub(in crate::app) fn cancel_lsp_rename(&mut self) {
        if self.lsp.rename.take().is_some() {
            self.focus = Focus::Editor;
            self.ime.field_preedit.clear();
            self.request_redraw();
        }
    }

    /// 确认新名称，按验证时的位置发出查询。
    pub(in crate::app) fn submit_lsp_rename(&mut self) {
        let Some(input) = self.lsp.rename.take() else {
            return;
        };
        self.focus = Focus::Editor;
        self.ime.field_preedit.clear();
        self.request_redraw();
        let name = input.field.text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        if !self.request_lsp(Feature::Rename, |doc, caps| {
            if doc.id != input.doc || doc.revision != input.revision || !caps.interactive.rename {
                return None;
            }
            let position = caps.encoding.position(doc.text().rope()?, input.position)?;
            Some(Request::Interactive(InteractiveRequest::Rename {
                position,
                name,
            }))
        }) {
            self.hint_at_name(t!("lsp-rename-unavailable"));
        }
    }
}
