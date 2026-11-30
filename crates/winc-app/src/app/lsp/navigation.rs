//! 按字符位置遍历当前文档的诊断，跳转后使用编辑器的提示气泡。

use winc_core::Lines;
use winc_lsp::Severity;

use super::*;

impl App {
    /// 跳到下一处或上一处非提示级诊断，越过文档边界时从另一端继续。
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
            if item.severity == Some(Severity::Hint) {
                continue;
            }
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

impl App {
    /// 查询光标处的协议定义或引用。
    pub(in crate::app) fn lsp_navigate(&mut self, references: bool) -> bool {
        use features::Feature;

        if !self.editor.active().is_some_and(Document::lsp_attached) {
            return false;
        }
        let Some(name) = self
            .name_span()
            .and_then(|(start, end)| self.editor.active()?.text_range(start, end))
        else {
            return false;
        };
        self.request_lsp(Feature::Navigate { references, name }, |doc, caps| {
            let position = caps
                .encoding
                .position(doc.text().rope()?, doc.selection.head)?;
            if references && caps.references {
                Some(winc_lsp::Request::References {
                    position,
                    include_declaration: false,
                })
            } else if !references && caps.definition {
                Some(winc_lsp::Request::Definition(position))
            } else {
                None
            }
        })
    }

    /// 将服务器报告的位置交给现有列表，单一定义直接跳转，空结果回退到文本查找。
    pub(super) fn lsp_navigation_result(
        &mut self,
        references: bool,
        name: String,
        encoding: winc_lsp::PositionEncoding,
        result: Result<winc_lsp::Response, winc_lsp::RequestError>,
    ) {
        use crate::app::editor::definition::PlacesKind;
        use winc_lsp::Response;

        let mut locations = match result {
            Ok(Response::Definition(locations) | Response::References(locations)) => locations,
            _ => Vec::new(),
        };
        // 服务器可能重复报告同一位置，列表中只保留首次出现的一项。
        let mut seen: Vec<(String, winc_lsp::Position)> = Vec::new();
        locations.retain(|location| {
            let key = (location.uri.clone(), location.selection.start);
            let fresh = !seen.contains(&key);
            if fresh {
                seen.push(key);
            }
            fresh
        });
        let items: Vec<_> = locations
            .into_iter()
            .filter_map(|location| self.lsp_place(location, encoding, &name))
            .collect();
        match items.as_slice() {
            [] if references => self.text_references(),
            [] => self.text_definition(),
            [only] if !references => self.open_place(only, &name),
            _ => {
                let kind = if references {
                    PlacesKind::Usages
                } else {
                    PlacesKind::Definitions
                };
                self.show_places(kind, name, items);
            }
        }
    }

    /// 为已打开的文档取行预览。尚未打开的文档在用户选择后再读取和换算范围。
    fn lsp_place(
        &self,
        location: winc_lsp::Location,
        encoding: winc_lsp::PositionEncoding,
        name: &str,
    ) -> Option<crate::app::editor::definition::Place> {
        use crate::app::editor::definition::{Place, local_place};

        let path = winc_lsp::file_path(&location.uri)?;
        let range = location.selection;
        let line = range.start.line;
        let relative = winc_editor::display_path(&path, self.editor.root());
        let protocol_range = Some((encoding, range));
        if let Some(rope) = self
            .editor
            .documents
            .iter()
            .find(|doc| doc.path.as_ref() == Some(&path))
            .and_then(|doc| doc.text().rope())
        {
            let chars = encoding.char_range(rope, range)?;
            let col = chars.start - rope.line_to_char(line);
            let end = chars.end.min(rope.line_to_char(line + 1));
            let mut place = local_place(&path, &relative, rope, line, col, end - chars.start);
            place.protocol_range = protocol_range;
            Some(place)
        } else {
            Some(Place {
                path,
                relative,
                line,
                col: None,
                protocol_range,
                preview: name.to_owned(),
                marks: Vec::new(),
            })
        }
    }
}
