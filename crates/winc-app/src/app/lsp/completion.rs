//! 语言服务器补全的触发、版本校验和本地筛选。

use std::time::{Duration, Instant};

use ropey::Rope;
use winc_core::{EditKind, Selection, Transaction};
use winc_editor::ByteEdit;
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

/// 把服务器按请求时文本给出的范围换算到接受候选时文本所需的快照。
struct Origin {
    /// 原请求的光标位置。
    cursor: Cursor,
    /// 原请求的文本快照。
    text: Rope,
    /// 原请求的位置编码。
    encoding: PositionEncoding,
    /// 用户在请求之后、接受候选之前连续输入的字符数。
    extra: usize,
}

impl Origin {
    /// 把请求时文本中的附加修改范围换算为接受时文本中的字符范围。
    ///
    /// 范围跨过请求之后输入的内容时无法换算，返回 `None`。
    fn additional(&self, range: winc_lsp::Range) -> Option<std::ops::Range<usize>> {
        let mut at = self.encoding.char_range(&self.text, range)?;
        let head = self.cursor.head;
        if self.extra != 0 && at.start < head && at.end > head {
            return None;
        }
        if at.start >= head {
            at.start += self.extra;
            at.end += self.extra;
        }
        Some(at)
    }
}

/// 已插入主编辑、等待服务器补充附加修改（例如自动导入）的候选。
pub(super) struct Resolving {
    /// 请求时的快照。
    origin: Origin,
    /// 接受候选的文档。
    doc: DocumentId,
    /// 接受候选时、插入主编辑之前的文档版本。
    revision: u64,
    /// 接受候选时的全文，附加修改先换算到此文本，再映射到当前版本。
    accepted: Rope,
    /// 主编辑在接受时文本中的字符范围，附加修改不得与它重叠。
    span: std::ops::Range<usize>,
    /// 插入主编辑之后的文档版本。此后没有其他修改时，附加修改并入同一个撤销单元；
    /// 主编辑没有改变文本时为 `None`，附加修改单独成为一个撤销单元。
    applied: Option<u64>,
}

/// 语言服务器的补全列表状态。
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

    /// 关闭语言服务器补全并取消尚未回到界面的查询。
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

    /// 立即应用候选。服务器需要延迟补充附加修改时，在应答到达后另行应用。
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
        let origin = Origin {
            cursor: list.cursor,
            text: list.text,
            encoding: list.encoding,
            extra,
        };
        let resolve = self
            .lsp_caps()
            .and_then(|caps| caps.completion.as_ref())
            .is_some_and(|options| options.resolve)
            && item.additional_text_edits.is_empty();
        let request = resolve.then(|| Request::Resolve(Box::new(item.clone())));
        let Some((accepted, span, applied)) = self.apply_lsp_completion(&origin, cursor, item)
        else {
            return;
        };
        if let Some(request) = request {
            let resolving = Resolving {
                origin,
                doc: cursor.doc,
                revision: cursor.revision,
                accepted,
                span,
                applied,
            };
            self.request_lsp(Feature::ResolveCompletion(Box::new(resolving)), |_, _| {
                Some(request)
            });
        }
    }

    /// 用一个事务应用候选的主编辑和已有的附加修改。
    ///
    /// 返回接受时的全文、主编辑在其中的字符范围，以及应用之后的文档版本；没有改变文本时
    /// 版本为 `None`。
    fn apply_lsp_completion(
        &mut self,
        origin: &Origin,
        cursor: Cursor,
        item: CompletionItem,
    ) -> Option<(Rope, std::ops::Range<usize>, Option<u64>)> {
        let encoding = origin.encoding;
        let doc = self.editor.active_mut().filter(|doc| {
            doc.id == cursor.doc
                && doc.revision == cursor.revision
                && doc.selection.head == cursor.head
                && doc.readonly_reason().is_none()
        })?;
        let rope = doc.text().rope()?.clone();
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
            let mut span = encoding.char_range(&origin.text, edit.range)?;
            if span.start > origin.cursor.head {
                span.start += origin.extra;
            }
            if span.end >= origin.cursor.head {
                span.end += origin.extra;
            }
            (span, edit.new_text)
        } else {
            (
                cursor.start..cursor.head,
                item.insert_text.unwrap_or(item.label),
            )
        };
        let mut combined = Vec::with_capacity(item.additional_text_edits.len() + 1);
        for edit in item.additional_text_edits {
            let at = origin.additional(edit.range)?;
            combined.push(protocol_edit(&rope, encoding, at, edit.new_text)?);
        }
        let other = edits::changes(&rope, encoding, combined.clone())?;
        let shift: isize = other
            .iter()
            .filter(|change| change.start < span.start)
            .map(|change| {
                change.inserted.chars().count() as isize - change.removed.chars().count() as isize
            })
            .sum();
        let target = span.start + inserted.chars().count();
        combined.push(protocol_edit(&rope, encoding, span.clone(), inserted)?);
        let changes = edits::changes(&rope, encoding, combined)?;
        let after = Selection::point(target.saturating_add_signed(shift));
        doc.apply(Transaction::new(
            changes,
            doc.selection,
            after,
            EditKind::Other,
        ));
        let applied = (doc.revision != cursor.revision).then_some(doc.revision);
        self.lsp.completion.seen = Some((doc.id, doc.revision, doc.selection.head));
        self.relayout();
        self.request_redraw();
        Some((rope, span, applied))
    }

    /// 应用服务器延迟补充的附加修改，范围逐次映射过接受候选之后的每一次修改。
    ///
    /// 范围与其中某次修改相交、其间的修改无法逐次换算（多个光标、重新读取），或与主编辑重叠时
    /// 丢弃整组附加修改，不修改文档。
    pub(super) fn lsp_completion_resolved(
        &mut self,
        resolving: Resolving,
        item: CompletionItem,
    ) -> Option<()> {
        if item.additional_text_edits.is_empty() {
            return None;
        }
        let encoding = resolving.origin.encoding;
        let doc = self.editor.document_mut(resolving.doc).filter(|doc| {
            doc.lsp_attached()
                && doc.readonly_reason().is_none()
                && doc.extra_selections().is_empty()
        })?;
        let rope = doc.text().rope()?;
        let since = doc.byte_edits_since(resolving.revision)?;
        let mut edits = Vec::with_capacity(item.additional_text_edits.len());
        for edit in item.additional_text_edits {
            let at = resolving.origin.additional(edit.range)?;
            if at.start < resolving.span.end && at.end > resolving.span.start {
                return None;
            }
            let at = map_through(&resolving.accepted, rope, &since, at)?;
            edits.push(protocol_edit(rope, encoding, at, edit.new_text)?);
        }
        let changes = edits::changes(rope, encoding, edits)?;
        if changes.is_empty() {
            return None;
        }
        let after = winc_core::edit::shift_selection(doc.selection, &changes);
        let transaction = Transaction::new(changes, doc.selection, after, EditKind::Other);
        if resolving.applied == Some(doc.revision) {
            doc.amend(transaction);
        } else {
            doc.apply(transaction);
        }
        if self
            .lsp
            .completion
            .seen
            .is_some_and(|(id, ..)| id == resolving.doc)
            && let Some(doc) = self.editor.document(resolving.doc)
        {
            self.lsp.completion.seen = Some((doc.id, doc.revision, doc.selection.head));
        }
        self.relayout();
        self.request_redraw();
        Some(())
    }
}

/// 把文本中的字符范围换算为协议编辑。
fn protocol_edit(
    rope: &Rope,
    encoding: PositionEncoding,
    at: std::ops::Range<usize>,
    new_text: String,
) -> Option<TextEdit> {
    Some(TextEdit {
        range: winc_lsp::Range {
            start: encoding.position(rope, at.start)?,
            end: encoding.position(rope, at.end)?,
        },
        new_text,
    })
}

/// 把旧文本 `before` 中的字符范围映射到依次经过 `edits` 修改后的文本 `now`。
///
/// 对每次修改：范围位于其前时不变，位于其后时按增减的字节数平移，与它相交时返回 `None`。
/// `edits` 为空表示其间没有修改。
fn map_through(
    before: &Rope,
    now: &Rope,
    edits: &[ByteEdit],
    at: std::ops::Range<usize>,
) -> Option<std::ops::Range<usize>> {
    let mut start = before.try_char_to_byte(at.start).ok()?;
    let mut end = before.try_char_to_byte(at.end).ok()?;
    for edit in edits {
        if end <= edit.old.start {
            continue;
        }
        if start < edit.old.end {
            return None;
        }
        let grown = edit.new.end as isize - edit.old.end as isize;
        start = start.checked_add_signed(grown)?;
        end = end.checked_add_signed(grown)?;
    }
    Some(now.try_byte_to_char(start).ok()?..now.try_byte_to_char(end).ok()?)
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

    #[test]
    fn map_through_keeps_moves_or_drops_ranges_around_later_edits() {
        let before = Rope::from_str("use a;\nfn mainland() {}\n");
        let now = Rope::from_str("use a;\nfn mainland(é) {}\n");
        // 插入的「é」占 2 个字节、1 个字符。
        let edit = ByteEdit {
            old: 19..19,
            new: 19..21,
        };
        let edits = [edit];
        assert_eq!(map_through(&before, &now, &edits, 0..0), Some(0..0));
        assert_eq!(map_through(&before, &now, &edits, 20..22), Some(21..23));
        assert_eq!(map_through(&before, &now, &edits, 18..20), None);
        assert_eq!(map_through(&before, &before, &[], 3..5), Some(3..5));
        assert_eq!(map_through(&before, &before, &[], 3..99), None);
    }

    /// 范围夹在先后两次修改之间时保留：逐次换算，只与某一次修改相交时才放弃。
    #[test]
    fn map_through_keeps_ranges_between_two_later_edits() {
        let before = Rope::from_str("use a;\nfn main() {}\n");
        // 先在开头插入「x」，再在 `{` 之后插入「y」（位置相对于第一次修改之后的文本）。
        let now = Rope::from_str("xuse a;\nfn main() {y}\n");
        let edits = [
            ByteEdit {
                old: 0..0,
                new: 0..1,
            },
            ByteEdit {
                old: 19..19,
                new: 19..20,
            },
        ];
        assert_eq!(map_through(&before, &now, &edits, 6..7), Some(7..8));
        assert_eq!(map_through(&before, &now, &edits, 0..1), Some(1..2));
        assert_eq!(map_through(&before, &now, &edits, 17..19), None);
    }
}
