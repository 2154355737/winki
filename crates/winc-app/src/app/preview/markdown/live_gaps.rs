//! Markdown 预览实时编辑的补行、段落回收和 ⇧ 回车状态记录。
//!
//! 这些记录只在补行/删除/撤销时维护，具体规则见各方法。

use super::*;

impl App {
    /// 返回在可编辑预览的空行上输入 `text` 后要补的空行；不需要补时返回 `None`。
    ///
    /// 只处理键入（[`App::insert_typed_text`]），不处理粘贴等程序化插入。Markdown 的段落之间
    /// 要有空行：光标在空行上时，输入的第一个字占掉这一行，上一行是段落时新字与它连成一段，
    /// 下一行是段落的续行时新字与它连成一段。输入后按需要在文字前后补上空行，使输入的文字成为
    /// 独立的一段。代码块、公式等按原文显示的块中的空行是内容的一部分，不补。
    pub(in crate::app) fn live_typed_gaps(&self, text: &str) -> Option<LiveGaps> {
        if !self.markdown_live()
            || text.is_empty()
            || text.contains(['\n', '\r'])
            // 纯空白输入只是占住空行，不补段间空行；否则空行连同补行会被排成两个空段落。
            || text.chars().all(char::is_whitespace)
        {
            return None;
        }
        let doc = self.editor.active()?;
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return None;
        }
        let rope = doc.text().rope()?;
        let head = doc.selection.head.min(rope.len_chars());
        let line = rope.char_to_line(head);
        let start = rope.line_to_char(line);
        // 只处理空白行；光标之前只能有空白（先输入的空格保留），正文从光标处开始。
        let before = rope.slice(start..head).to_string();
        if !super::writing::line_text(rope, line).trim().is_empty()
            || !before.chars().all(char::is_whitespace)
        {
            return None;
        }
        // 只补正文里的空行；按原文显示的块里的空行是内容的一部分。
        if self.live_leaf().is_some_and(|l| !l.prose) {
            return None;
        }
        // ⇧ 回车插入的段内换行不是段落之间的分隔。
        if self
            .preview
            .markdown
            .soft_break
            .is_some_and(|soft| soft.doc == doc.id && soft.start == start)
        {
            return None;
        }
        let blank = |l: usize| rope.line(l).chars().all(char::is_whitespace);
        let leading = line > 0 && !blank(line - 1);
        // 下一行不是空白行时，输入的文字会和它并成一段：`---` 会被当成 Setext 标题的下划线，
        // `2. 项`、`<https://…>` 等也会并进来，因此要在文字之后补一行。
        if line + 1 < rope.len_lines() && !blank(line + 1) {
            return Some(LiveGaps {
                start,
                leading,
                trailing: true,
            });
        }
        // 下一行是空白行、之后还有非空行时，下面的空行本身就是分隔；上一行是段落时仍要在
        // 文字之前补一行，否则新字会和上一段连成一段。
        if (line + 1..rope.len_lines()).any(|l| !blank(l)) {
            return leading.then_some(LiveGaps {
                start,
                leading: true,
                trailing: false,
            });
        }
        // 之后全是空行或文末：上一行是段落时在其下补一行，使新字不与它并成一段。
        leading.then_some(LiveGaps {
            start,
            leading: true,
            trailing: false,
        })
    }

    /// 键入文字 `text`：普通字符和输入法提交都走这里，按 [`App::live_typed_gaps`] 补上空行。
    ///
    /// 粘贴、表格、围栏补全等程序化插入仍走 [`App::run`]，不补空行。
    pub(in crate::app) fn insert_typed_text(&mut self, text: String) {
        let gaps = self.live_typed_gaps(&text);
        self.run_with_gaps(winc_editor::Command::Insert(text), gaps);
    }

    /// 补上键入时记下的空行（见 [`App::live_typed_gaps`]），并入输入文字的撤销单元。
    ///
    /// `leading` 先在文字之前补一行，`trailing` 再在移动后的行末补一行。换行直接用文档的行尾
    /// 风格，不借道编辑命令；补行用 `Document::amend` 并入刚发生的键入，不另开撤销分组，撤销
    /// 一次即连同补上的空行一起撤回。
    pub(in crate::app) fn live_apply_gaps(&mut self, gaps: LiveGaps) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let ending = doc.line_ending.as_str().to_owned();
        let ending_len = ending.chars().count();
        let doc_id = doc.id;
        let (before_lines, insertion_line) = {
            let Some(rope) = doc.text().rope() else {
                return;
            };
            (
                rope.len_lines(),
                rope.char_to_line(gaps.start.min(rope.len_chars())),
            )
        };
        let mut caret = doc.selection.head;
        if gaps.leading {
            let after = caret + ending_len;
            let change = winc_core::Change {
                start: gaps.start,
                removed: String::new(),
                inserted: ending.clone(),
            };
            doc.amend(winc_core::Transaction::new(
                vec![change],
                winc_core::Selection::point(caret),
                winc_core::Selection::point(after),
                winc_core::EditKind::Other,
            ));
            caret = after;
        }
        if gaps.trailing {
            let end = doc.text().rope().map(|rope| {
                let line = rope.char_to_line(caret.min(rope.len_chars()));
                line_end(rope, line)
            });
            if let Some(end) = end {
                let change = winc_core::Change {
                    start: end,
                    removed: String::new(),
                    inserted: ending,
                };
                doc.amend(winc_core::Transaction::new(
                    vec![change],
                    winc_core::Selection::point(caret),
                    winc_core::Selection::point(caret),
                    winc_core::EditKind::Other,
                ));
            }
        }
        doc.selection = winc_core::Selection::point(caret);
        let (after_lines, line) = {
            let Some(rope) = doc.text().rope() else {
                return;
            };
            (
                rope.len_lines(),
                rope.char_to_line(caret.min(rope.len_chars())),
            )
        };
        // 补行插在别的段落之前时，下移后面已有记录的行号，删空时仍能对上。
        let delta = after_lines as isize - before_lines as isize;
        if delta != 0 {
            for typed in self.preview.markdown.typed_gaps.iter_mut() {
                if typed.doc == doc_id && typed.line > insertion_line {
                    typed.line = (typed.line as isize + delta).max(0) as usize;
                }
            }
            for (id, line) in self.preview.markdown.emptied.iter_mut() {
                if *id == doc_id && *line > insertion_line {
                    *line = (*line as isize + delta).max(0) as usize;
                }
            }
        }
        // 记下这一段的位置和补行方向：文字删空后据此收回补上的空行。
        self.preview.markdown.typed_gaps.push(TypedGaps {
            doc: doc_id,
            line,
            leading: gaps.leading,
            trailing: gaps.trailing,
        });
    }

    /// 返回是否还有补行记录所在的段落有文字（见 [`Self::live_collapse_typed_gaps`]）。
    pub(in crate::app) fn live_typed_line_has_text(&self) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        self.preview.markdown.typed_gaps.iter().any(|typed| {
            typed.doc == doc.id
                && typed.line < rope.len_lines()
                && !super::writing::line_text(rope, typed.line)
                    .trim()
                    .is_empty()
        })
    }

    /// 去掉已经不对应文字的补行记录（撤销、重做之后）。
    pub(in crate::app) fn live_prune_typed_gaps(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let doc_id = doc.id;
        self.preview.markdown.typed_gaps.retain(|typed| {
            typed.doc != doc_id
                || (typed.line < rope.len_lines()
                    && !super::writing::line_text(rope, typed.line)
                        .trim()
                        .is_empty())
        });
    }

    /// ⇧ 回车状态只在光标仍位于原来那段内换行时有效；该行结构变了就清掉。
    pub(in crate::app) fn live_prune_soft_break(&mut self) {
        let Some(soft) = self.preview.markdown.soft_break else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            self.preview.markdown.soft_break = None;
            return;
        };
        let Some(rope) = doc.text().rope() else {
            self.preview.markdown.soft_break = None;
            return;
        };
        let stale = doc.id != soft.doc
            || soft.start >= rope.len_chars()
            || rope.line_to_char(rope.char_to_line(soft.start)) != soft.start
            || rope.len_lines() != soft.lines;
        if stale {
            self.preview.markdown.soft_break = None;
        }
    }

    /// 编辑增删行后平移补行记录的行号：光标所在行之前的记录不动，之后的跟着上下移动；
    /// 在行首插入行时，光标所在行的记录也一起下移。
    pub(in crate::app) fn live_shift_typed_gaps(
        &mut self,
        before_lines: usize,
        before_line: usize,
        at_line_start: bool,
    ) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let delta = rope.len_lines() as isize - before_lines as isize;
        if delta == 0 {
            return;
        }
        let doc_id = doc.id;
        for typed in self.preview.markdown.typed_gaps.iter_mut() {
            let same_line_inserted = at_line_start && delta > 0 && typed.line == before_line;
            if typed.doc == doc_id && (typed.line > before_line || same_line_inserted) {
                typed.line = (typed.line as isize + delta).max(0) as usize;
            }
        }
    }

    /// 输入过的段落在退格、删除后变回空行时，去掉当时补上的空行，回到输入前的一个空段落。
    ///
    /// 补行用 `Document::amend` 并入刚发生的删除，撤销一次可以连同文字一起恢复。返回是否
    /// 收回了某一段的补行；光标所在行还有文字、或没有匹配的记录时返回 `false`，记录保持不变。
    pub(in crate::app) fn live_collapse_typed_gaps(&mut self) -> bool {
        let records = self.preview.markdown.typed_gaps.clone();
        if records.is_empty() {
            return false;
        }
        let done = {
            let Some(doc) = self.editor.active_mut() else {
                return false;
            };
            records.iter().find_map(|typed| {
                collapse_typed_gaps(doc, *typed).then_some((typed.doc, typed.line))
            })
        };
        let collapsed = done.is_some();
        if let Some((doc, line)) = done {
            self.preview
                .markdown
                .typed_gaps
                .retain(|typed| typed.doc != doc || typed.line != line);
        }
        collapsed
    }

    /// 文字刚删空时记下这一行：下一次退格把这一段连同分隔空行一起删掉。
    pub(in crate::app) fn live_note_emptied(&mut self, doc: DocumentId, line: usize) {
        if !self.markdown_live() {
            return;
        }
        let Some(active) = self.editor.active() else {
            return;
        };
        if active.id != doc {
            return;
        }
        let Some(rope) = active.text().rope() else {
            return;
        };
        if line >= rope.len_lines() {
            return;
        }
        let head = active.selection.head.min(rope.len_chars());
        if rope.char_to_line(head) != line {
            return;
        }
        if super::writing::line_text(rope, line).trim().is_empty()
            && !self.preview.markdown.emptied.contains(&(doc, line))
        {
            self.preview.markdown.emptied.push((doc, line));
        }
    }

    /// 编辑增删行后平移刚删空段落的行号；在行首插入行时，光标所在行的记录也一起下移。
    pub(in crate::app) fn live_shift_emptied(
        &mut self,
        before_lines: usize,
        before_line: usize,
        at_line_start: bool,
    ) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let delta = rope.len_lines() as isize - before_lines as isize;
        if delta == 0 {
            return;
        }
        let doc_id = doc.id;
        for (id, line) in self.preview.markdown.emptied.iter_mut() {
            let same_line_inserted = at_line_start && delta > 0 && *line == before_line;
            if *id == doc_id && (*line > before_line || same_line_inserted) {
                *line = (*line as isize + delta).max(0) as usize;
            }
        }
    }

    /// 去掉已经不再是空行、或行号已不存在的记录。
    pub(in crate::app) fn live_prune_emptied(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let doc_id = doc.id;
        self.preview.markdown.emptied.retain(|(id, line)| {
            *id != doc_id
                || (*line < rope.len_lines()
                    && super::writing::line_text(rope, *line).trim().is_empty())
        });
    }
}

/// 段落删空后去掉 [`TypedGaps`] 记录的空行。
///
/// 记录仍在同一行、且这一行已经变回空白行时，删除补在行前/行后的空行。
fn collapse_typed_gaps(doc: &mut winc_editor::Document, typed: TypedGaps) -> bool {
    if doc.id != typed.doc {
        return false;
    }
    let (head, line) = {
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let head = doc.selection.head.min(rope.len_chars());
        let line = rope.char_to_line(head);
        if line != typed.line {
            return false;
        }
        if !super::writing::line_text(rope, line).trim().is_empty() {
            return false;
        }
        (head, line)
    };
    // 先去掉后面的补行，再去掉前面的；两次修改都并入刚发生的删除，撤销一次全部恢复。
    if typed.trailing {
        let change = {
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let next = line + 1;
            if next >= rope.len_lines() || !super::writing::line_text(rope, next).trim().is_empty()
            {
                None
            } else {
                let at = line_end(rope, line);
                let end = rope.line_to_char(next);
                Some(winc_core::Change {
                    start: at,
                    removed: rope.slice(at..end).to_string(),
                    inserted: String::new(),
                })
            }
        };
        if let Some(change) = change {
            doc.amend(winc_core::Transaction::new(
                vec![change],
                winc_core::Selection::point(head),
                winc_core::Selection::point(head),
                winc_core::EditKind::Other,
            ));
        }
    }
    if typed.leading {
        let change = {
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let Some(prev) = line.checked_sub(1) else {
                return true;
            };
            if !super::writing::line_text(rope, prev).trim().is_empty() {
                None
            } else {
                let at = line_end(rope, prev);
                let end = rope.line_to_char(line);
                Some(winc_core::Change {
                    start: at,
                    removed: rope.slice(at..end).to_string(),
                    inserted: String::new(),
                })
            }
        };
        if let Some(change) = change {
            let at = change.start;
            doc.amend(winc_core::Transaction::new(
                vec![change],
                winc_core::Selection::point(at),
                winc_core::Selection::point(at),
                winc_core::EditKind::Other,
            ));
        }
    }
    true
}
