//! 语言服务补全的触发、版本校验和本地筛选。

use std::time::{Duration, Instant};

use ropey::Rope;
use winc_core::{EditKind, Selection, Transaction};
use winc_lsp::{
    Completion, CompletionEdit, CompletionItem, CompletionLabelDetails, CompletionTrigger,
    PositionEncoding, Request, TextEdit,
};

use super::features::{Feature, Lane};
use super::*;
use crate::app::preview::markdown::suggest::{Hit, Kind};

/// 连续输入后请求补全的等待时间（毫秒，120）。
///
/// 合并快速的键入，同时在输入暂停后很快给出候选。
const DEBOUNCE: Duration = Duration::from_millis(120);

/// 用于筛选的标识符前缀长度上限（字符，128）。
///
/// 超长行上的连续标识符不会使查询成本随行长增长。
const PREFIX_CHARS: usize = 128;

/// 补全列表最多同时保留的匹配项（项，128）。
///
/// 限制为界面复制的标签及说明数量，仍允许滚动查看超过一屏的候选。
const MATCHES: usize = 128;

/// 一次补全查询的文档位置。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Cursor {
    /// 发起查询的文档。
    doc: DocumentId,
    /// 文档的版本。
    revision: u64,
    /// 光标的字符位置。
    head: usize,
    /// 已输入前缀的起始位置。
    start: usize,
}

/// 可本地筛选的服务器结果及编辑所依据的快照。
struct List {
    /// 请求时的光标位置。
    cursor: Cursor,
    /// 请求时的全文。
    text: Rope,
    /// 响应的位置编码。
    encoding: PositionEncoding,
    /// 服务器是否还可以返回更多候选。
    incomplete: bool,
    /// 候选按服务器给出的顺序字段排列。
    items: Vec<CompletionItem>,
    /// 候选用于筛选的小写名称，与候选按相同顺序保存。
    filters: Vec<String>,
}

/// 用户接受候选时，保持原范围所依据的快照和当前前缀。
pub(super) struct Choice {
    /// 原请求的光标位置。
    original: Cursor,
    /// 原请求的文本快照。
    text: Rope,
    /// 原请求的位置编码。
    encoding: PositionEncoding,
    /// 用户接受候选时的光标。
    accepted: Cursor,
    /// 用户在请求之后连续输入的字符数。
    extra: usize,
    /// 补全候选原有的文本编辑。
    item: CompletionItem,
}

/// 语言服务的补全列表状态。
#[derive(Default)]
pub(super) struct CompletionState {
    /// 最近一次观察到的光标。
    seen: Option<(DocumentId, u64, usize)>,
    /// 下一次发送查询的时间及原因。
    due: Option<(Instant, CompletionTrigger)>,
    /// 仍可应用的候选和原始快照。
    list: Option<List>,
}

impl App {
    /// 按键触发立即查询。
    pub(in crate::app) fn show_lsp_completion(&mut self) {
        self.request_completion(CompletionTrigger::Invoked);
    }

    /// 编辑后筛选现有结果或安排一次补全查询。
    pub(super) fn lsp_completion_tick(&mut self, now: Instant) -> Option<Instant> {
        let context = self.completion_cursor();
        let seen = context.map(|cursor| (cursor.doc, cursor.revision, cursor.head));
        let before = std::mem::replace(&mut self.lsp.completion.seen, seen);
        if seen != before {
            self.cancel_lsp(Lane::Completion);
            self.lsp.completion.due = None;
            let Some(cursor) = context else {
                self.dismiss_lsp_completion();
                return None;
            };
            let typed = before.is_some_and(|(doc, revision, head)| {
                doc == cursor.doc && revision != cursor.revision && head < cursor.head
            });
            let valid = self.lsp.completion.list.as_ref().is_some_and(|list| {
                self.editor
                    .active()
                    .is_some_and(|doc| growth(doc, list, cursor).is_some())
            });
            let incomplete = self
                .lsp
                .completion
                .list
                .as_ref()
                .is_some_and(|list| list.incomplete);
            if valid && !incomplete {
                self.show_completion_rows(cursor);
                return None;
            }
            self.dismiss_lsp_completion();
            if typed {
                let doc = self.editor.active()?;
                let after = cursor
                    .head
                    .checked_sub(1)
                    .and_then(|at| doc.text().rope()?.get_char(at));
                let trigger = self
                    .lsp_caps()?
                    .completion
                    .as_ref()?
                    .trigger_characters
                    .iter()
                    .find(|trigger| {
                        after.is_some_and(|ch| ch.encode_utf8(&mut [0; 4]) == trigger.as_str())
                    });
                if trigger.is_some() || cursor.head > cursor.start {
                    let trigger = if valid && incomplete {
                        CompletionTrigger::Incomplete
                    } else if let Some(trigger) = trigger {
                        CompletionTrigger::Character(trigger.clone())
                    } else {
                        CompletionTrigger::Invoked
                    };
                    self.lsp.completion.due = Some((now + DEBOUNCE, trigger));
                }
            }
        }

        let (due, _) = self.lsp.completion.due.as_ref()?;
        if now < *due {
            return Some(*due);
        }
        let (_, trigger) = self.lsp.completion.due.take()?;
        self.request_completion(trigger);
        None
    }

    /// Esc 也可以取消尚未显示列表的补全查询。
    pub(in crate::app) fn escape_lsp_completion(&mut self) -> bool {
        if self.lsp.running == 0 {
            return false;
        }
        let active = self.lsp.completion.list.is_some()
            || self.lsp.completion.due.is_some()
            || self
                .lsp
                .servers
                .values()
                .any(|server| server.requests.contains_key(&Lane::Completion));
        if active {
            self.dismiss_lsp_completion();
        }
        active
    }

    /// 关闭语言服务补全并取消尚未回到界面的查询。
    pub(in crate::app) fn dismiss_lsp_completion(&mut self) {
        self.lsp.completion.list = None;
        self.lsp.completion.due = None;
        self.cancel_lsp(Lane::Completion);
        let suggest = &mut self.preview.markdown.suggest;
        if matches!(suggest.at, Some((_, _, Kind::LanguageServer))) {
            suggest.at = None;
            suggest.hits.clear();
            self.hits.suggest_card = None;
            self.request_redraw();
        }
    }

    /// 当前有一个可补全的普通光标时返回有界前缀。
    fn completion_cursor(&self) -> Option<Cursor> {
        if self.focus != crate::app::Focus::Editor
            || !self.vim_typing()
            || self.modal_open()
            || self.overlays.picker.open
        {
            return None;
        }
        let doc = self.editor.active().filter(|doc| {
            doc.lsp_attached()
                && doc.selection.is_empty()
                && doc.extra_selections().is_empty()
                && doc.readonly_reason().is_none()
        })?;
        let rope = doc.text().rope()?;
        let head = doc.selection.head;
        let mut chars = rope.chars_at(head);
        let mut start = head;
        for _ in 0..PREFIX_CHARS {
            if !chars
                .prev()
                .is_some_and(|ch| ch.is_alphanumeric() || ch == '_' || ch == '$')
            {
                break;
            }
            start -= 1;
        }
        Some(Cursor {
            doc: doc.id,
            revision: doc.revision,
            head,
            start,
        })
    }

    /// 以最新的文档和光标位置排入补全查询。
    fn request_completion(&mut self, trigger: CompletionTrigger) {
        if !self
            .lsp_caps()
            .is_some_and(|caps| caps.completion.is_some())
        {
            return;
        }
        let Some(cursor) = self.completion_cursor() else {
            return;
        };
        self.lsp.completion.seen = Some((cursor.doc, cursor.revision, cursor.head));
        self.request_lsp(Feature::Completion, |doc, caps| {
            let position = caps
                .encoding
                .position(doc.text().rope()?, doc.selection.head)?;
            Some(Request::Completion { position, trigger })
        });
    }

    /// 保存可筛选的候选，并把匹配项交给现有补全列表。
    pub(super) fn lsp_completion_result(
        &mut self,
        encoding: PositionEncoding,
        completion: Option<Completion>,
    ) {
        let (Some(cursor), Some(mut completion)) = (self.completion_cursor(), completion) else {
            self.dismiss_lsp_completion();
            return;
        };
        let Some(text) = self
            .editor
            .active()
            .and_then(|doc| doc.text().rope())
            .cloned()
        else {
            return;
        };
        completion
            .items
            .retain(|item| item.insert_text_format != Some(2));
        completion.items.sort_by(|a, b| order(a).cmp(order(b)));
        let filters = completion
            .items
            .iter()
            .map(|item| {
                item.filter_text
                    .as_deref()
                    .unwrap_or(&item.label)
                    .to_lowercase()
            })
            .collect();
        self.lsp.completion.list = Some(List {
            cursor,
            text,
            encoding,
            incomplete: completion.incomplete,
            items: completion.items,
            filters,
        });
        self.show_completion_rows(cursor);
    }

    /// 从完整列表按当前前缀筛选，使用公共补全列表的行和滚动状态。
    fn show_completion_rows(&mut self, cursor: Cursor) {
        let Some(list) = &self.lsp.completion.list else {
            return;
        };
        let Some(rope) = self.editor.active().and_then(|doc| doc.text().rope()) else {
            return;
        };
        let query = rope
            .slice(cursor.start..cursor.head)
            .to_string()
            .to_lowercase();
        let hits: Vec<_> = list
            .items
            .iter()
            .zip(&list.filters)
            .enumerate()
            .filter(|(_, (_, filter))| filter.starts_with(&query))
            .take(MATCHES)
            .map(|(i, (item, _))| {
                Hit::LanguageServer(
                    i,
                    item.label.clone(),
                    completion_detail(item.label_details.as_ref(), item.detail.as_deref()),
                    item.kind,
                )
            })
            .collect();
        let suggest = &mut self.preview.markdown.suggest;
        suggest.at = Some((cursor.doc, cursor.start, Kind::LanguageServer));
        (suggest.hits, suggest.selected, suggest.first) = (hits, 0, 0);
        self.request_redraw();
    }

    /// 使用同一个事务应用候选和附加修改。
    pub(in crate::app) fn accept_lsp_completion(&mut self, index: usize) {
        let Some(cursor) = self.completion_cursor() else {
            return;
        };
        let Some(list) = self.lsp.completion.list.take() else {
            return;
        };
        self.dismiss_lsp_completion();
        let Some(extra) = self
            .editor
            .active()
            .and_then(|doc| growth(doc, &list, cursor))
        else {
            return;
        };
        let Some(item) = list.items.into_iter().nth(index) else {
            return;
        };
        let choice = Choice {
            original: list.cursor,
            text: list.text,
            encoding: list.encoding,
            accepted: cursor,
            extra,
            item,
        };
        if self
            .lsp_caps()
            .and_then(|caps| caps.completion.as_ref())
            .is_some_and(|options| options.resolve)
            && choice.item.additional_text_edits.is_empty()
        {
            let request = Request::Resolve(Box::new(choice.item.clone()));
            self.request_lsp(Feature::ResolveCompletion(Box::new(choice)), |_, _| {
                Some(request)
            });
        } else {
            self.finish_lsp_completion(choice, None);
        }
    }

    /// 用一个事务应用候选和服务器延迟补充的修改。
    pub(super) fn finish_lsp_completion(
        &mut self,
        choice: Choice,
        resolved: Option<CompletionItem>,
    ) {
        let Choice {
            original,
            text,
            encoding,
            accepted: cursor,
            extra,
            item,
        } = choice;
        let Some(doc) = self.editor.active_mut().filter(|doc| {
            doc.id == cursor.doc
                && doc.revision == cursor.revision
                && doc.selection.head == cursor.head
                && doc.readonly_reason().is_none()
        }) else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let edits = resolved
            .map(|item| item.additional_text_edits)
            .filter(|edits| !edits.is_empty())
            .unwrap_or(item.additional_text_edits);
        let main = match item.text_edit {
            Some(CompletionEdit::Replace(edit)) => Some(edit),
            Some(CompletionEdit::InsertReplace {
                insert, new_text, ..
            }) => Some(TextEdit {
                range: insert,
                new_text,
            }),
            None => None,
        };
        let (span, inserted) = if let Some(edit) = main {
            let Some(mut span) = encoding.char_range(&text, edit.range) else {
                return;
            };
            if span.start > original.head {
                span.start += extra;
            }
            if span.end >= original.head {
                span.end += extra;
            }
            (span, edit.new_text)
        } else {
            (
                cursor.start..cursor.head,
                item.insert_text.unwrap_or(item.label),
            )
        };
        let to_protocol = |start, end, new_text| {
            Some(TextEdit {
                range: winc_lsp::Range {
                    start: encoding.position(rope, start)?,
                    end: encoding.position(rope, end)?,
                },
                new_text,
            })
        };
        let mut combined = Vec::with_capacity(edits.len() + 1);
        for edit in edits {
            let Some(mut at) = encoding.char_range(&text, edit.range) else {
                return;
            };
            if extra != 0 && at.start < original.head && at.end > original.head {
                return;
            }
            if at.start >= original.head {
                at.start += extra;
                at.end += extra;
            }
            let Some(edit) = to_protocol(at.start, at.end, edit.new_text) else {
                return;
            };
            combined.push(edit);
        }
        let target = span.start + inserted.chars().count();
        let Some(main) = to_protocol(span.start, span.end, inserted) else {
            return;
        };
        let Some(other) = edits::changes(rope, encoding, combined.clone()) else {
            return;
        };
        let shift: isize = other
            .iter()
            .filter(|change| change.start < span.start)
            .map(|change| {
                change.inserted.chars().count() as isize - change.removed.chars().count() as isize
            })
            .sum();
        combined.push(main);
        let Some(changes) = edits::changes(rope, encoding, combined) else {
            return;
        };
        let after = Selection::point(target.saturating_add_signed(shift));
        doc.apply(Transaction::new(
            changes,
            doc.selection,
            after,
            EditKind::Other,
        ));
        self.lsp.completion.seen = Some((doc.id, doc.revision, doc.selection.head));
        self.relayout();
        self.request_redraw();
    }
}

/// 本地筛选只接受原光标处的连续插入。返回新插入的字符数。
fn growth(doc: &Document, list: &List, cursor: Cursor) -> Option<usize> {
    let old = list.cursor;
    if cursor.doc != old.doc || cursor.start != old.start {
        return None;
    }
    if cursor.revision == old.revision {
        return (cursor.head == old.head).then_some(0);
    }
    let edit = doc.byte_edit_since(old.revision)?;
    let start = list.text.char_to_byte(old.head);
    let head = doc.text().rope()?.char_to_byte(cursor.head);
    (edit.old == (start..start) && edit.new == (start..head)).then(|| cursor.head - old.head)
}

/// 返回排序字段，没有字段时按候选的名称排序。
fn order(item: &CompletionItem) -> &str {
    item.sort_text.as_deref().unwrap_or(&item.label)
}

/// 组合候选标签的附加说明与次要说明，去掉首尾空白并避免重复。
fn completion_detail(
    label_details: Option<&CompletionLabelDetails>,
    detail: Option<&str>,
) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let candidates = [
        label_details.and_then(|details| details.detail.as_deref()),
        label_details.and_then(|details| details.description.as_deref()),
        detail,
    ];
    for text in candidates {
        if let Some(piece) = text.map(str::trim).filter(|piece| !piece.is_empty())
            && !parts.contains(&piece)
        {
            parts.push(piece);
        }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_detail_formats_label_details_for_secondary_column() {
        let trait_detail = CompletionLabelDetails {
            detail: Some(" (as TryInto)".to_owned()),
            description: None,
        };
        assert_eq!(completion_detail(Some(&trait_detail), None), "(as TryInto)");

        let import_detail = CompletionLabelDetails {
            detail: Some("(use std::any::Any)".to_owned()),
            description: Some("fn(&self) -> TypeId".to_owned()),
        };
        assert_eq!(
            completion_detail(Some(&import_detail), Some("fn(&self) -> TypeId")),
            "(use std::any::Any) fn(&self) -> TypeId"
        );

        assert_eq!(completion_detail(None, Some("fn() -> u32")), "fn() -> u32");
    }
}
