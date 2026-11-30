//! 将文件比较中的一段改动复制到另一侧的文档。

use std::ops::Range;
use std::path::PathBuf;

use ropey::Rope;

use super::*;

type SideUpdate = Option<((DocumentId, u64), Rope)>;

/// 等待目标文档读入时保留的复制操作。
pub(in crate::app) struct Transfer {
    tab: DocumentId,
    destination: DocumentId,
    paths: [PathBuf; 2],
    shown: [Rope; 2],
    to: usize,
    lines: Range<usize>,
    inserted: String,
}

impl App {
    /// 返回文件比较中已读入的文本文件。
    pub(in crate::app) fn file_compare_document(&self, path: &Path) -> Option<&Document> {
        self.editor
            .documents
            .iter()
            .find(|doc| doc.path.as_deref() == Some(path) && doc.holds_file_text())
    }

    fn file_pair_updates(&self, view: &DiffView) -> [SideUpdate; 2] {
        [LEFT, RIGHT].map(|side| {
            let pair = view.file_pair.as_ref()?;
            let doc = self.file_compare_document(&pair.paths[side])?;
            let version = (doc.id, doc.revision);
            let text = doc.text().rope()?;
            (pair.versions[side] != Some(version)).then(|| (version, text.clone()))
        })
    }

    pub(in crate::app) fn refresh_file_pair(&self, view: &mut DiffView) {
        let updates = self.file_pair_updates(view);
        update_sides(view, updates);
    }

    pub(super) fn sync_file_pair(&mut self, index: usize) {
        let Some(view) = self
            .editor
            .documents
            .get(index)
            .and_then(|doc| doc.diff.as_deref())
        else {
            return;
        };
        if view.file_pair.is_some() {
            let updates = self.file_pair_updates(view);
            let view = self.editor.documents[index].diff.as_deref_mut().unwrap();
            update_sides(view, updates);
        }
    }

    pub(in crate::app) fn file_pair_active(&self) -> bool {
        self.editor
            .active()
            .and_then(|doc| doc.diff.as_deref())
            .is_some_and(|view| view.file_pair.is_some())
    }

    /// 返回只读光标所在的改动，未放置光标时取导航选中的改动。
    pub(in crate::app) fn file_pair_hunk(&self) -> Option<usize> {
        let doc = self.editor.active()?;
        let view = doc.diff.as_deref()?;
        view.file_pair.as_ref()?;
        if let Some((side, pos)) = view.read_caret() {
            let line = view.side(side).text.char_to_line(pos);
            return view.hunks.iter().position(|hunk| {
                let range = if side == LEFT { &hunk.old } else { &hunk.new };
                range.contains(&line) || (range.is_empty() && range.start == line)
            });
        }
        view.current_hunk(doc.scroll_line)
            .or_else(|| view.hunk_at_pos(doc.scroll_line.max(0.0) + 3.0))
    }

    pub(in crate::app) fn copy_file_hunk_here(&mut self, to: usize) {
        if let Some(hunk) = self.file_pair_hunk() {
            self.copy_file_hunk(hunk, to);
        } else {
            self.flash(t!("git-diff-none-at-caret"));
        }
    }

    /// 按当前显示的内容准备复制，在文档中执行一次可撤销的替换。
    pub(super) fn copy_file_hunk(&mut self, hunk: usize, to: usize) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(view) = doc.diff.as_deref() else {
            return;
        };
        let (Some(pair), Some(hunk)) = (&view.file_pair, view.hunks.get(hunk)) else {
            return;
        };
        let ranges = [&hunk.old, &hunk.new];
        let from = 1 - to;
        let shown = [view.old.text.clone(), view.new.text.clone()];
        let inserted = ranges[from]
            .clone()
            .flat_map(|line| shown[from].line(line).chunks())
            .collect::<String>();
        let (tab, paths, lines) = (doc.id, pair.paths.clone(), ranges[to].clone());
        let destination = self.editor.open_pending(&paths[to]);
        let doc = &self.editor.documents[destination];
        self.disk.compares.transfer = Some(Transfer {
            tab,
            destination: doc.id,
            paths,
            shown,
            to,
            lines,
            inserted,
        });
        if doc.is_pending() {
            self.load_in_background(destination);
        } else {
            self.finish_file_transfer(destination);
        }
    }

    /// 读取完成后校验两侧的文本，避免在变化后的内容上使用旧行号。
    pub(in crate::app) fn finish_file_transfer(&mut self, destination: usize) {
        let doc = &self.editor.documents[destination];
        let Some(transfer) = self
            .disk
            .compares
            .transfer
            .take_if(|t| t.destination == doc.id)
        else {
            return;
        };
        let Some(index) = self.editor.active.filter(|&i| {
            let doc = &self.editor.documents[i];
            doc.id == transfer.tab
                && doc
                    .diff
                    .as_deref()
                    .and_then(|v| v.file_pair.as_ref())
                    .is_some_and(|pair| pair.paths == transfer.paths)
        }) else {
            return;
        };
        if !doc.holds_file_text() || doc.text().rope().is_none() {
            self.flash(t!("editor-compare-no-text"));
            return;
        }
        let from = 1 - transfer.to;
        let source = self
            .file_compare_document(&transfer.paths[from])
            .and_then(|doc| doc.text().rope());
        if doc.text().rope() != Some(&transfer.shown[transfer.to])
            || source.is_some_and(|text| text != &transfer.shown[from])
        {
            self.sync_file_pair(index);
            self.hits.diff.clear();
            self.flash(t!("editor-original-changed"));
            return;
        }
        let doc = &mut self.editor.documents[destination];
        if let Err(reason) = replace_lines(doc, transfer.lines, transfer.inserted) {
            self.flash(reason);
            return;
        }
        self.sync_file_pair(index);
        self.hits.diff.clear();
        self.clamp_scroll();
        self.request_redraw();
    }
}

fn update_sides(view: &mut DiffView, updates: [SideUpdate; 2]) {
    for (side, update) in updates.into_iter().enumerate() {
        let Some((version, text)) = update else {
            continue;
        };
        view.file_pair.as_mut().unwrap().versions[side] = Some(version);
        if view.side(side).text != text {
            view.read_selection = None;
            if side == LEFT {
                view.set_old_text(text);
            } else {
                view.set_new_text(text);
            }
        }
    }
}
