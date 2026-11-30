//! 光标停留处的快速修复及其菜单。

use std::time::{Duration, Instant};

use winc_core::Selection;
use winc_lsp::{CodeAction, InteractiveRequest, Range, Request, ServerCommand};

use super::features::{Feature, Lane};
use super::workspace::AfterEdit;
use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel, MenuTarget, menu_below};
use crate::app::status::breadcrumb::MENU_TITLE_INSET;

/// 光标停留后查询修复操作的时长（毫秒，250）。
///
/// 略晚于键入时的补全，连续移动光标时不请求每一处。
const ACTIONS_DELAY: Duration = Duration::from_millis(250);

/// 代码操作查询所依据的文档及选择范围。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Anchor {
    /// 当前文档。
    doc: DocumentId,
    /// 文档的版本。
    revision: u64,
    /// 查询时的光标或选区。
    selection: Selection,
}

/// 查询条件及已经准备好的操作。
#[derive(Default)]
pub(super) struct Actions {
    /// 当前查询的依据。
    anchor: Option<Anchor>,
    /// 停留足够久之后查询的时间。
    due: Option<Instant>,
    /// 完成后是否应打开菜单。
    show: bool,
    /// 最近一次查询的服务器以及操作，已经查询但没有操作时列表为空。
    found: Option<(u64, Vec<CodeAction>)>,
}

impl App {
    /// 光标或文本变化后取消旧操作，停稳时请求目前位置的操作。
    pub(super) fn lsp_action_tick(&mut self, now: Instant) -> Option<Instant> {
        let anchor = self.actions_anchor();
        if anchor != self.lsp.actions.anchor {
            let redraw = self.lsp.actions.found.take().is_some();
            self.cancel_lsp(Lane::Actions);
            self.lsp.actions.anchor = anchor;
            self.lsp.actions.due = anchor.map(|_| now + ACTIONS_DELAY);
            self.lsp.actions.show = false;
            if redraw {
                self.request_redraw();
            }
        }
        let due = self.lsp.actions.due?;
        if now < due {
            return Some(due);
        }
        self.lsp.actions.due = None;
        self.request_actions();
        None
    }

    /// 当前文档是否关联了支持代码操作的已就绪服务器。
    pub(in crate::app) fn lsp_code_actions_available(&self) -> bool {
        self.lsp_caps()
            .is_some_and(|caps| caps.interactive.code_actions)
    }

    /// 由快捷键、菜单或行号栏灯泡打开代码操作菜单。
    pub(in crate::app) fn show_lsp_actions(&mut self) {
        if !self
            .lsp_caps()
            .is_some_and(|caps| caps.interactive.code_actions)
        {
            self.hint_at_name(t!("lsp-no-actions"));
            return;
        }
        let Some(anchor) = self.actions_anchor() else {
            return;
        };
        if self.lsp.actions.anchor == Some(anchor) && self.lsp.actions.found.is_some() {
            self.open_action_menu();
            return;
        }
        self.lsp.actions.anchor = Some(anchor);
        self.lsp.actions.show = true;
        self.lsp.actions.due = None;
        self.lsp.actions.found = None;
        if !self.request_actions() {
            self.lsp.actions.show = false;
            self.hint_at_name(t!("lsp-no-actions"));
        }
    }

    /// 返回当前适用的查询依据。
    fn actions_anchor(&self) -> Option<Anchor> {
        let doc = self.editor.active()?;
        if self.focus != crate::app::Focus::Editor || doc.readonly_reason().is_some() {
            return None;
        }
        Some(Anchor {
            doc: doc.id,
            revision: doc.revision,
            selection: doc.selection,
        })
    }

    /// 查询光标或选区，附上和该位置重叠的诊断。
    fn request_actions(&mut self) -> bool {
        self.request_lsp(Feature::Actions, |doc, caps| {
            let rope = doc.text().rope()?;
            let encoding = caps.encoding;
            let protocol = |from, to| {
                Some(Range {
                    start: encoding.position(rope, from)?,
                    end: encoding.position(rope, to)?,
                })
            };
            let selection = doc.selection.range();
            let first = rope.char_to_line(selection.start);
            let last = rope.char_to_line(selection.end);
            let diagnostics = doc
                .lsp_diagnostics(first..last + 1)
                .filter_map(|(span, diagnostic)| {
                    if span.start > selection.end || span.end < selection.start {
                        return None;
                    }
                    let mut item = diagnostic.clone();
                    item.range = protocol(span.start, span.end)?;
                    Some(item)
                })
                .collect();
            let range = protocol(selection.start, selection.end)?;
            Some(Request::Interactive(InteractiveRequest::Actions {
                range,
                diagnostics,
            }))
        })
    }

    /// 保留当前查询的操作，并把优先操作排到前面。
    pub(super) fn lsp_actions_result(&mut self, wake: u64, mut actions: Vec<CodeAction>) {
        if self.lsp.actions.anchor != self.actions_anchor() {
            return;
        }
        actions.sort_by_key(|action| !action.preferred);
        self.lsp.actions.found = Some((wake, actions));
        if std::mem::take(&mut self.lsp.actions.show) {
            self.open_action_menu();
        }
        self.request_redraw();
    }

    /// 返回可显示灯泡的文档和行，结果必须与当前光标的状态一致。
    pub(crate) fn lsp_action_line(&self) -> Option<(DocumentId, usize)> {
        let anchor = self.lsp.actions.anchor?;
        let doc = self.editor.active()?;
        if self.lsp.actions.anchor != self.actions_anchor()
            || !doc.lsp_attached()
            || !self
                .lsp
                .actions
                .found
                .as_ref()?
                .1
                .iter()
                .any(|action| action.disabled.is_none())
        {
            return None;
        }
        Some((
            anchor.doc,
            doc.text().rope()?.char_to_line(anchor.selection.head),
        ))
    }

    /// 用鼠标或光标作为弹出菜单的定位基准。
    fn open_action_menu(&mut self) {
        if self
            .lsp
            .actions
            .found
            .as_ref()
            .is_none_or(|(_, items)| items.is_empty())
        {
            self.hint_at_name(t!("lsp-no-actions"));
            return;
        }
        // 菜单在光标所在行的下方，菜单项文字与代码的第 0 列对齐，不贴着行号栏。
        let at = (self.editor.active())
            .and_then(|doc| self.anchor_point(doc.selection.head))
            .map_or_else(
                || self.mouse(),
                |(_, y)| {
                    let x = self.layout.text.x + self.text_pad() - MENU_TITLE_INSET;
                    menu_below(cpui_render::Rect::new(x, y, 0.0, self.fonts.line_height))
                },
            );
        self.open_context_menu(MenuTarget::LspActions, at);
    }

    /// 返回供通用菜单显示的操作。
    pub(in crate::app) fn lsp_action_menu(&self) -> Vec<MenuEntry> {
        self.lsp
            .actions
            .found
            .iter()
            .flat_map(|(_, items)| items.iter())
            .enumerate()
            .map(|(index, action)| {
                MenuEntry::Item(
                    MenuCommand::LspApplyAction(index),
                    action.disabled.is_none(),
                )
            })
            .collect()
    }

    /// 返回服务器提供的操作标题和不可用原因。
    pub(in crate::app) fn lsp_action_label(&self, index: usize) -> MenuLabel {
        if let Some(action) = self
            .lsp
            .actions
            .found
            .as_ref()
            .and_then(|(_, items)| items.get(index))
        {
            MenuLabel {
                title: action.title.clone(),
                subtitle: None,
                tooltip: action.disabled.clone(),
            }
        } else {
            MenuLabel::plain("")
        }
    }

    /// 应用菜单中的操作，或在需要时先延迟解析它。
    pub(in crate::app) fn accept_lsp_action(&mut self, index: usize) {
        if self.lsp.actions.anchor != self.actions_anchor() {
            return;
        }
        let Some((wake, items)) = &self.lsp.actions.found else {
            return;
        };
        let wake = *wake;
        let Some(action) = items
            .get(index)
            .filter(|action| action.disabled.is_none())
            .cloned()
        else {
            return;
        };
        if action.needs_resolve() {
            self.request_lsp(Feature::ResolveAction, |_, caps| {
                caps.interactive
                    .resolve_action
                    .then_some(Request::Interactive(InteractiveRequest::ResolveAction(
                        Box::new(action),
                    )))
            });
        } else {
            self.apply_lsp_action(wake, action);
        }
    }

    /// 先应用操作内的文本修改，再执行其命令。
    pub(super) fn apply_lsp_action(&mut self, wake: u64, action: CodeAction) {
        if let Some(edit) = action.edit {
            self.apply_lsp_workspace(wake, edit, AfterEdit::Action(action.command));
        } else if let Some(command) = action.command {
            self.execute_lsp_action(wake, command);
        }
    }

    /// 按原服务器的会话执行操作中的命令。
    pub(super) fn execute_lsp_action(&mut self, wake: u64, command: ServerCommand) {
        let owner = self.lsp_owner();
        let hub = self.lsp_hub();
        let mut hub = hub.borrow_mut();
        let Some(key) = hub.find(wake).map(|(key, _)| key.clone()) else {
            return;
        };
        let session = self.lsp.sessions.get(&key);
        if let Some(sent) = session.and_then(|session| session.documents.values().next()) {
            let request = Request::Interactive(InteractiveRequest::Execute(command));
            hub.request(&key, owner, sent.uri.clone(), sent.revision, request);
        }
    }

    /// 返回编辑器菜单里当前文档支持的符号操作。
    pub(in crate::app) fn lsp_editor_commands(&self, doc: DocumentId) -> Vec<MenuEntry> {
        if self.editor.active().is_none_or(|active| active.id != doc) {
            return Vec::new();
        }
        let Some(caps) = self.lsp_caps() else {
            return Vec::new();
        };
        [
            (MenuCommand::LspCodeActions, caps.interactive.code_actions),
            (MenuCommand::LspRename, caps.interactive.rename),
        ]
        .into_iter()
        .filter_map(|(command, enabled)| enabled.then_some(MenuEntry::Item(command, true)))
        .collect()
    }
}
