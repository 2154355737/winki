//! 原样显示的块：实时编辑时光标所在的块按源文字排版，可以带预览、分隔线或边框。

use super::*;

/// 代码框宽度 `width` 容得下语言按钮（至少放得下箭头）时，返回按钮左边缘相对 `x` 的偏移和可用
/// 宽度。
///
/// 右侧给右上角的按钮留位：复制按钮边长 28、离右边 6；可运行的代码块（`command` 为真）左侧另有
/// 一个边长 28、间隔 4 的运行按钮，再留 8 逻辑像素空隙。
pub(super) fn language_button_room(base: f32, width: f32, command: bool) -> Option<(f32, f32)> {
    let size = base * 0.8125;
    let (arrow, pad) = (size * 0.32, size * 0.9);
    let left = (base * 0.55).round();
    let right = if command {
        28.0 + 4.0 + 28.0 + 6.0 + 8.0
    } else {
        28.0 + 6.0 + 8.0
    };
    let room = width - left - right;
    (room >= pad * 2.0 + arrow * 2.0).then_some((left, room))
}

impl Cx<'_, '_> {
    /// 返回当前顶层块内解析之后的改动；不在光标所在的顶层块中时为 [`Drift::NONE`]。
    pub(super) fn drift(&self) -> Drift {
        self.raw.as_ref().map_or(Drift::NONE, |raw| raw.drift)
    }

    /// `block` 是否在光标所在的叶子块里（按块里第一处有原文对照的位置判断）。
    pub(super) fn raw_state(&mut self, block: &Block) -> RawState {
        let Some(raw) = &mut self.raw else {
            return RawState::Laid;
        };
        let start = match block {
            // 空段落（块之间多出的空行）没有对照，取段落的起点。
            Block::Paragraph(inline) | Block::Heading(_, inline) => {
                (!inline.map.is_empty() || inline.text.is_empty()).then_some(inline.source)
            }
            Block::Code { map, .. } => map.source(0),
            Block::Rule(at) => *at,
            Block::Table(_, rows, _) => rows
                .iter()
                .flatten()
                .find(|cell| !cell.map.is_empty())
                .map(|cell| cell.source),
            _ => None,
        };
        match start.map(|start| raw.drift.moved(start)) {
            Some(start) if raw.leaf.start <= start && start <= raw.parsed_end => {
                if std::mem::replace(&mut raw.done, true) {
                    // HTML 块生成的其余各块排在代码框下方，作为该块的渲染结果。
                    return match raw.kind {
                        RawKind::Html => RawState::Laid,
                        _ => RawState::Skip,
                    };
                }
                // 表格仍然排版，只有光标所在的那一格显示原文。
                if let Block::Table(_, rows, _) = block
                    && let Some(cell) = self.live_cell(rows)
                {
                    self.cell = Some(cell);
                    return RawState::Laid;
                }
                if matches!(block, Block::Paragraph(_) | Block::Heading(..))
                    && let Some(raw) = self.raw.as_ref().filter(|r| r.kind == RawKind::Prose)
                {
                    let (revealed, blanks, placed) = reveal(raw);
                    self.preedit |= placed;
                    return RawState::Reveal(Box::new(revealed), blanks);
                }
                if matches!(block, Block::Rule(_)) {
                    return RawState::Rule;
                }
                RawState::Show
            }
            _ => RawState::Laid,
        }
    }

    /// 列表项 `item` 的记号是否随正文显示为原文：光标在记号上时，光标所在的段落从记号所在行的
    /// 行首显示原文（见 [`Raw::leaf`]），记号就在其中。
    pub(super) fn shows_list_marker(&self, item: &ListItem) -> bool {
        let Some(raw) = (self.raw.as_ref()).filter(|r| !r.done && r.kind == RawKind::Prose) else {
            return false;
        };
        let Some(Block::Paragraph(body) | Block::Heading(_, body)) = item.blocks.first() else {
            return false;
        };
        let body = raw.drift.moved(body.source);
        body <= raw.parsed_end
            && raw.block.get(raw.leaf.start..body).is_some_and(|prefix| {
                !prefix.contains(['\n', '\r'])
                    && winc_preview::markdown::enter::has_list_marker(prefix)
            })
    }

    /// 返回光标所在的表格（`rows` 是解析出的各行）里光标所在的单元格。
    ///
    /// 按现在的原文切分（见 `winc_preview::markdown::cells`）；光标在表头下面那一行上、原文的
    /// 行数或列数与解析结果对不上（加了一行、一列还没解析）时为 `None`，整张表显示原文。
    pub(super) fn live_cell(&self, rows: &[Vec<Inline>]) -> Option<LiveCell> {
        use winc_preview::markdown::cells;
        let raw = self.raw.as_ref()?;
        let text = raw.block.get(raw.leaf.clone())?;
        let mut start = raw.leaf.start;
        let mut row = 0;
        let mut found = None;
        for line in text.split('\n') {
            let end = start + line.len();
            let here = (start..=end).contains(&raw.caret);
            if cells::is_delimiter(line) {
                if here {
                    return None;
                }
            } else if !line.trim().is_empty() {
                if here {
                    let cells = cells::cells(line);
                    let col = cells
                        .iter()
                        .position(|c| raw.caret - start <= c.segment.end)?;
                    let segment = &cells[col].segment;
                    found = Some((row, col, start + segment.start..start + segment.end));
                }
                row += 1;
            }
            start = end + 1;
        }
        let (r, c, range) = found?;
        (row == rows.len() && c < rows[r].len()).then_some((r, c, range))
    }

    /// 排版光标所在叶子块的原文。
    ///
    /// 公式、mermaid 图和 HTML 的下方另外绘制渲染结果，编辑时可以直接查看效果。
    /// 渲染结果来自最近一次的解析结果，可能比原文滞后一个解析周期。
    pub fn raw_with_preview(
        &mut self,
        block: &Block,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let flow = self.raw(x, y, width, &mut out.items);
        let boxed = self
            .raw
            .as_ref()
            .is_some_and(|r| matches!(r.kind, RawKind::Fenced(_) | RawKind::Html));
        let gap = (self.base * 0.75).round();
        // 代码框自带底色，与下方的渲染结果之间不再绘制分隔线。
        let below = if boxed {
            y + flow.height + gap
        } else {
            y + flow.height + gap * 2.0 + 1.0
        };
        let html = self.raw.as_ref().is_some_and(|r| r.kind == RawKind::Html);
        let first = out.items.len() as u32;
        let preview = match block {
            Block::Math(..) => self.preview(block, x, below, width, env, out),
            Block::Code { lang, text, .. } if lang == "mermaid" => {
                self.diagram(text, x, below, width, env, &mut out.items)
            }
            _ if html => self.preview(block, x, below, width, env, out),
            _ => None,
        };
        let Some(preview) = preview.filter(|p| p.height > 0.0) else {
            return flow;
        };
        out.preview = Some((first, below));
        if !boxed {
            // 原文与渲染结果之间绘制一条细分隔线。
            out.items.push(Item::Fill {
                rect: Rect::new(x, y + flow.height + gap, width, 1.0),
                color: self.colors.border,
                radius: 0.0,
            });
        }
        Flow {
            height: below + preview.height - y,
            first_baseline: flow.first_baseline,
        }
    }

    /// 在 `(x, y)` 处按排版显示 `block`（不显示原文），作为原文下方的渲染结果。
    pub(super) fn preview(
        &mut self,
        block: &Block,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Option<Flow> {
        let raw = self.raw.take();
        let flow = self.block(block, x, y, width, env, out);
        self.raw = raw;
        Some(flow)
    }

    /// 排版光标所在叶子块的原文（见 [`Raw`]）。
    ///
    /// 代码、公式、HTML 放入代码框（见 `Cx::raw_box`）；其余块使用等宽字体并按 Markdown 着色，
    /// 保留原有换行，过长时在字符之间折行。每段文字的原文位置即其在原文中的位置。
    pub fn raw(&mut self, x: f32, y: f32, width: f32, out: &mut Vec<Item>) -> Flow {
        let Some(raw) = &self.raw else {
            return Flow {
                height: 0.0,
                first_baseline: None,
            };
        };
        match &raw.kind {
            RawKind::Fenced(lang) => {
                let lang = lang.clone();
                return self.raw_box(&lang, x, y, width, out);
            }
            RawKind::Html => return self.raw_box("html", x, y, width, out),
            RawKind::Prose | RawKind::Plain => {}
        }
        let (block, leaf) = (Arc::clone(&raw.block), raw.leaf.clone());
        let text = block.get(leaf.clone()).unwrap_or_default();
        let size = self.base * 0.85;
        let line_h = (size * 1.45).round();
        let m = self.frame.metrics(Font::mono(size));
        let row = Row {
            room: width.max(size),
            size,
            line_h,
            ascent: m.ascent,
            descent: m.descent,
        };
        let language = winc_syntax::find("markdown");
        let tokens = language.map_or_else(Vec::new, |l| winc_syntax::highlight_block(l, text));
        let (mut top, mut first_baseline) = (y, None);
        let mut start = leaf.start;
        for (i, line) in text.split('\n').enumerate() {
            let source = u32::try_from(start).unwrap_or(0);
            start += line.len() + 1;
            let piece = self.code_piece(line, source, super::code::line_tokens(&tokens, i), row);
            first_baseline.get_or_insert(top + piece.first_baseline.unwrap_or(0.0));
            self.paste(&piece, x, top, source, out);
            top += piece.height;
        }
        Flow {
            height: top - y,
            first_baseline,
        }
    }

    /// 排版光标所在的分隔线：只显示原文（`---`），以次要色写出，不画分隔线；光标离开这一行后
    /// 按排版画成整条分隔线。
    ///
    /// 高度与排版后的分隔线相同，原文的一行在分隔线上下的外边距中垂直居中：光标移入、移出
    /// 分隔线时其下方的内容不移动。
    pub(super) fn raw_rule(&mut self, x: f32, y: f32, width: f32, out: &mut Out) -> Flow {
        let h = rule_height(self.base);
        let flow = Flow {
            height: h,
            first_baseline: None,
        };
        let Some(raw) = &self.raw else {
            return flow;
        };
        let (block, leaf) = (Arc::clone(&raw.block), raw.leaf.clone());
        let text = block.get(leaf.clone()).unwrap_or_default();
        let line = text.split('\n').next().unwrap_or_default();
        let line = line.trim_end_matches('\r');
        let size = self.base * 0.85;
        let m = self.frame.metrics(Font::mono(size));
        let row = Row {
            room: width.max(size),
            size,
            line_h: (size * 1.45).round(),
            ascent: m.ascent,
            descent: m.descent,
        };
        let language = winc_syntax::find("markdown");
        let tokens = language.map_or_else(Vec::new, |l| winc_syntax::highlight_block(l, line));
        let source = u32::try_from(leaf.start).unwrap_or(0);
        let piece = self.code_piece(line, source, super::code::line_tokens(&tokens, 0), row);
        let first = out.items.len();
        self.paste(
            &piece,
            x,
            y + (h - piece.height) / 2.0,
            source,
            &mut out.items,
        );
        for item in &mut out.items[first..] {
            if let Item::Text { color, .. } = item {
                *color = self.colors.muted;
            }
        }
        flow
    }

    /// 将光标所在的代码、公式或 HTML 块的原文放入代码框，内容按 `lang` 着色。
    ///
    /// 代码框的底色、边距、字号与排版后的代码块相同；框后光标所在的空行排在框外。围栏行只在
    /// 光标位于其上时显示，并以较淡的颜色绘制。因此点击进入代码块时外观不变、文字不移动；
    /// 用 ←→ 移出内容首尾时显示围栏，可以修改语言标识。
    pub(super) fn raw_box(
        &mut self,
        lang: &str,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Vec<Item>,
    ) -> Flow {
        let Some(raw) = &self.raw else {
            return Flow {
                height: 0.0,
                first_baseline: None,
            };
        };
        let (block, leaf) = (Arc::clone(&raw.block), raw.leaf.clone());
        let fenced = matches!(raw.kind, RawKind::Fenced(_));
        let blanks = blanks(raw);
        let text = block.get(leaf.clone()).unwrap_or_default();
        let text = &text[..text.trim_end().len()];
        // 围栏代码块在左上角显示语言按钮：代码内容按展开的程度下移，给按钮腾出位置；放不下按钮
        // 时不留空白带。
        let command = fenced && !matches!(lang, "mermaid" | "latex") && runs_in_terminal(lang);
        let room = language_button_room(self.base, width, command);
        let button = code_language(text)
            .map(|lang| (lang, raw.head.clamp(0.0, 1.0)))
            .filter(|_| room.is_some());
        let band = button.map_or(0.0, |(_, head)| head * self.base * CODE_HEAD);
        let pad = self.base;
        let size = self.base * 0.85;
        let m = self.frame.metrics(Font::mono(size));
        let row = Row {
            room: (width - pad * 2.0).max(size),
            size,
            line_h: (size * 1.45).round(),
            ascent: m.ascent,
            descent: m.descent,
        };
        // 与语言按钮的标签用同一套识别（`fence`）：别名、扩展名写法的代码块同样着色。
        let language = winc_syntax::fence(lang);
        let markdown = winc_syntax::find("markdown");
        let body = if fenced { fenced_code(text) } else { text };
        let tokens = language.map_or_else(Vec::new, |l| winc_syntax::highlight_block(l, body));
        let bg_at = out.len();
        let (mut top, mut first_baseline) = (y + pad + band, None);
        let mut start = leaf.start;
        let count = text.split('\n').count();
        let caret = raw.caret;
        for (i, line) in text.split('\n').enumerate() {
            let source = u32::try_from(start).unwrap_or(0);
            let here = (start..=start + line.len()).contains(&caret);
            start += line.len() + 1;
            // 第一行，以及（行数不少于两行且确为围栏时）最后一行是围栏，按 Markdown 着色。
            let fence = fenced && count > 1 && (i == 0 || (i + 1 == count && is_fence(line)));
            if fence && !here {
                continue;
            }
            let piece = if fence {
                let tokens =
                    markdown.map_or_else(Vec::new, |l| winc_syntax::highlight_block(l, line));
                self.code_piece(line, source, super::code::line_tokens(&tokens, 0), row)
            } else {
                self.code_piece(
                    line,
                    source,
                    super::code::line_tokens(&tokens, i.saturating_sub(usize::from(fenced))),
                    row,
                )
            };
            first_baseline.get_or_insert(top + piece.first_baseline.unwrap_or(0.0));
            let at = out.len();
            self.paste(&piece, x + pad, top, source, out);
            if fence {
                // 围栏只是标记，以较淡的颜色绘制。
                let muted = self.colors.muted;
                for item in &mut out[at..] {
                    if let Item::Text { color, .. } = item {
                        *color = muted;
                    }
                }
            }
            top += piece.height;
        }
        let height = top + pad - y;
        let rect = Rect::new(x, y, width, height);
        out.insert(
            bg_at,
            Item::Fill {
                rect,
                color: self.colors.code_block,
                radius: 6.0,
            },
        );
        // 语言按钮画在代码之上，随展开的程度淡入。
        if let (Some((lang, head)), Some(room)) = (button.filter(|(_, head)| *head > 0.0), room) {
            self.language_button(lang, head, (x, y), room, true, out);
        }
        // 代码块在编辑时同样显示复制按钮，复制围栏之间的代码。
        if fenced && !matches!(lang, "mermaid" | "latex") {
            out.push(Item::Code {
                rect,
                text: fenced_code(text).into(),
                diagram: false,
                command: runs_in_terminal(lang),
            });
        }
        let mut blank_out = Out::default();
        let extra = self.blank_lines(&blanks, x, y + height, width, &mut blank_out);
        out.append(&mut blank_out.items);
        Flow {
            height: height + extra,
            first_baseline,
        }
    }

    /// 在代码框左上角 `(x, y)` 处绘制语言按钮：当前的语言和朝下的箭头，点击弹出语言菜单。
    ///
    /// `lang` 是开围栏上写的语言标识；`head` 是按钮展开的程度（0 到 1），按钮随它淡入；`origin`
    /// 是代码框的左上角；`room` 是 [`language_button_room`] 算出的左边缘偏移和可用宽度；
    /// `interactive` 为假时只画外观（收起途中的按钮不响应点击）。文字不属于块文字：不能选中，
    /// 也不随复制带出。
    pub(super) fn language_button(
        &mut self,
        lang: &str,
        head: f32,
        origin: (f32, f32),
        room: (f32, f32),
        interactive: bool,
        out: &mut Vec<Item>,
    ) {
        let (x, y) = origin;
        let name = match winc_syntax::fence(lang) {
            Some(language) => language.name,
            None if lang.is_empty() => winc_syntax::detect("").name,
            None => lang,
        };
        let size = self.base * 0.8125;
        let font = Font::new(self.prose, size);
        let (arrow, gap, pad) = (size * 0.32, size * 0.4, size * 0.9);
        let (left, room) = room;
        let label = self.fit_label(
            name,
            font,
            (room - (pad * 2.0 + gap + arrow * 2.0)).max(0.0),
        );
        let text_w = self.frame.measure(font, &label);
        // 放不下文字时只保留箭头。
        let gap = if label.is_empty() { 0.0 } else { gap };
        let pill_w = (pad * 2.0 + text_w + gap + arrow * 2.0).min(room);
        let pill_h = (size * 1.7).round();
        let pill = Rect::new(
            (x + left).round(),
            (y + self.base * 0.4).round(),
            pill_w,
            pill_h,
        );
        out.push(Item::Fill {
            rect: pill,
            color: self.colors.text.alpha(self.colors.text.a * 0.08 * head),
            radius: pill_h / 2.0,
        });
        let color = self.colors.muted.alpha(self.colors.muted.a * head);
        if !label.is_empty() {
            out.push(Item::Text {
                x: pill.x + pad,
                baseline: pill.y + pill_h / 2.0 + size * 0.35,
                text: label.as_str().into(),
                font,
                color,
                span: None,
            });
        }
        let (ax, ay) = (pill.x + pad + text_w + gap + arrow, pill.y + pill_h / 2.0);
        out.push(Item::Path {
            rect: Rect::new(ax - arrow, ay - arrow, arrow * 2.0, arrow * 2.0),
            strokes: Arc::from([
                Stroke::Line(ax - arrow, ay - arrow * 0.5, ax, ay + arrow * 0.5),
                Stroke::Line(ax, ay + arrow * 0.5, ax + arrow, ay - arrow * 0.5),
            ]),
            width: 1.3,
            color,
        });
        if interactive {
            out.push(Item::Link {
                rect: pill,
                url: CODE_LANGUAGE.into(),
                text: None,
            });
        }
    }

    /// 返回不超过 `room` 宽度的 `name`：放不下时逐字截短，并在末尾加省略号。
    fn fit_label(&mut self, name: &str, font: Font, room: f32) -> String {
        if self.frame.measure(font, name) <= room {
            return name.to_owned();
        }
        const ELLIPSIS: &str = "…";
        let ellipsis = self.frame.measure(font, ELLIPSIS);
        if room < ellipsis {
            return String::new();
        }
        let mut kept = String::new();
        for c in name.chars() {
            let mut next = kept.clone();
            next.push(c);
            if self.frame.measure(font, &next) + ellipsis > room {
                break;
            }
            kept = next;
        }
        kept.push_str(ELLIPSIS);
        kept
    }
}
