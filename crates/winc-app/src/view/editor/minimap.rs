//! 编辑区右侧的缩略图：按语法颜色绘制微缩字形，半透明的滑块标出当前显示的范围。
//!
//! 只绘制缩略图容纳得下的行；文档长于缩略图时，缩略图随滚动位置按比例移动。自动换行时每个显示行
//! 各占一行；按整行断开的长行只读取缩略图范围内的若干段。

use std::collections::{HashMap, hash_map::Entry};
use std::ops::ControlFlow;
use std::rc::Rc;

use winc_editor::panes::PaneId;
use winc_syntax::Token;

use super::*;
use raster::{Geometry, Raster};

mod raster;

/// 微缩文字的字体大小（逻辑像素）。
const FONT_SIZE: f32 = 2.0;
/// 显示列之间的距离（逻辑像素），独立于实际字形的宽度。
const COLUMN_WIDTH: f32 = 0.75;
/// 文字左边留出的空隙（逻辑像素）。
const PAD: f32 = 4.0;
/// 滑块的圆角半径（逻辑像素）。
const SLIDER_RADIUS: f32 = 3.0;
/// 注释字形的不透明度（0 到 1）。
const COMMENT_OPACITY: f32 = 0.85;

/// 窗口内共用字形位图，每个窗格独立保留自己的行位图。
#[derive(Default)]
pub(crate) struct MinimapCache {
    panes: HashMap<PaneId, MinimapRows>,
    font_revision: u64,
    scale: f32,
    palette: Option<Arc<Palette>>,
    raster: Option<Raster>,
}

impl MinimapCache {
    pub(crate) fn sync_fonts(&mut self, revision: u64) {
        if self.font_revision != revision {
            *self = Self {
                font_revision: revision,
                ..Self::default()
            };
        }
    }

    pub(crate) fn retain_panes(&mut self, alive: &[PaneId]) {
        self.panes.retain(|pane, _| alive.contains(pane));
    }

    fn prepare(&mut self, app: &App, scale: f32) {
        if self.scale != scale
            || self
                .palette
                .as_ref()
                .is_none_or(|palette| !Arc::ptr_eq(palette, &app.palette))
        {
            self.scale = scale;
            self.palette = Some(Arc::clone(&app.palette));
            self.raster = Raster::new(
                scale,
                app.palette.frame_bg,
                &crate::app::font_set(&app.config),
            );
            self.panes.clear();
        }
    }

    #[cfg(test)]
    pub(crate) fn prepared_rows(&self, pane: PaneId) -> Option<usize> {
        self.panes.get(&pane).map(|rows| rows.prepared)
    }
}

#[derive(Default)]
struct MinimapRows {
    key: Option<RowsKey>,
    revision: u64,
    line_count: usize,
    rows: HashMap<usize, CachedRow>,
    pixels: Vec<u8>,
    last_bitmap: Option<(Vec<MinimapGlyph>, Rc<[u8]>)>,
    #[cfg(test)]
    prepared: usize,
}

#[derive(PartialEq)]
struct RowsKey {
    document: winc_editor::DocumentId,
    columns: usize,
    tab_width: usize,
    language: &'static str,
    geometry: Geometry,
}

impl MinimapRows {
    fn sync_document(&mut self, doc: &winc_editor::Document, key: RowsKey) {
        let line_count = doc.text().line_count();
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.rows.clear();
            self.last_bitmap = None;
        } else if self.revision != doc.revision {
            let start = doc.unchanged_lines_since(self.revision);
            let end = doc
                .text()
                .rope()
                .filter(|_| self.line_count == line_count)
                .zip(doc.byte_edit_since(self.revision))
                .map_or(usize::MAX, |(rope, edit)| {
                    rope.byte_to_line(edit.new.end.min(rope.len_bytes()))
                });
            // 行号未改变的行可以复用。后续的词法状态在逐行绘制时另行核对。
            self.rows.retain(|&line, _| line < start || line > end);
        }
        self.revision = doc.revision;
        self.line_count = line_count;
    }
}

/// 缓存的一行：行首与下一行行首的高亮状态，以及绘制内容。
struct CachedRow {
    state: LineState,
    next: LineState,
    ink: RowInk,
}

enum RowInk {
    Blank,
    Glyphs(Vec<MinimapGlyph>),
    Bitmap(Rc<[u8]>),
}

/// 缩略图中一个字符的内容、显示列、占用列数及语法类别。
#[derive(Clone, Copy, PartialEq, Eq)]
struct MinimapGlyph {
    ch: char,
    column: u16,
    width: u8,
    kind: TokenKind,
}

/// [`MinimapRows`] 的行数回收阈值；超出时保留当前显示的行。
///
/// 远大于缩略图通常可同时显示的行数，连续滚动时不会反复清空。
const ROWS_MAX: usize = 4096;
/// 每个窗格的行位图回收阈值，至少保留当前可见范围。
const BITMAP_BYTES: usize = 4 << 20;

/// 绘制缩略图；当前布局没有缩略图时不执行任何操作。
///
/// # Panics
///
/// `index` 超出 `documents` 的范围时 panic。
pub(super) fn draw_minimap(app: &mut App, frame: &mut Frame<'_>, index: usize) {
    let area = app.layout.minimap;
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let p = &*app.palette;
    let (first, slider, active) = app.minimap_view();
    let row_height = app.layout.minimap_row_height;
    let shown = app.layout.minimap_visible_rows();
    let doc = &app.editor.documents[index];
    let tab_width = doc.tab_width(app.editor.tab_width).max(1);
    let segments = doc.folds().segments(first, shown, doc.text().line_count());
    let language = doc.highlighter.language();

    let color = p.text.alpha(if active { 0.16 } else { 0.08 });
    frame.rect_clipped(slider, SLIDER_RADIUS, color, area);

    // 光标所在行的底色绘制在代码下方，标出光标的位置。
    let caret = doc.row_of(doc.text().line_of(doc.selection.head));
    // 行号先相减再转为 `f32`：超过 2²⁴ 的行号 `f32` 无法逐一表示。
    let row_y = |row: usize| area.y + (row as f64 - first as f64) as f32 * row_height;
    let caret = Rect::new(area.x, row_y(caret), area.w, row_height);
    frame.rect_clipped(caret, 0.0, p.accent.alpha(p.accent.a * 0.5), area);

    let font = Font::mono(FONT_SIZE.min(row_height + 0.25)).bold();
    let metrics = frame.metrics(font);
    let glyph_cell = metrics.cell;
    // 行高是整物理像素，基线也对齐后，同一个字形滚到另一行时保持相同的像素形状。
    let scale = frame.scale();
    let baseline_px = ((row_height + metrics.cap_height) * 0.5 * scale).round();
    let baseline = ((area.y * scale).round() + baseline_px) / scale - area.y;
    let row_pixels = (row_height * scale).round();
    let row_clip = |y: f32| {
        // 文字裁剪向外取整。把上下边各缩进半个物理像素，使它们稳定取整到本行边界。
        let top = ((y * scale).round() + 0.5) / scale;
        let height = (row_pixels - 1.0) / scale;
        area.intersect(Rect::new(area.x, top, area.w, height))
    };
    let columns = ((area.w - PAD) / COLUMN_WIDTH) as usize;
    // 大文件不换行时每行只读取可见列附近的字节。
    // 缩略图同时显示数百行，在每行约 1 MB 的文件中按 `MAX_LINE_BYTES` 读取，实测约占一帧的
    // 七成（约 15 ms）。普通文档仍读取 `MAX_LINE_BYTES`，使高亮状态的顺推与编辑区一致。
    let cap = if doc.is_large() && !doc.is_wrapping() {
        (columns + 1) * 4
    } else {
        MAX_LINE_BYTES
    };
    let (mut chars, mut tokens) = (Vec::new(), Vec::new());
    let text_x = area.x + PAD;
    let draw = |frame: &mut Frame<'_>, at: (f32, f32), clip: Rect, glyph: &MinimapGlyph| {
        let x = at.0 + f32::from(glyph.column) * COLUMN_WIDTH;
        frame.cell_char(
            font,
            (x, at.1),
            glyph_cell,
            usize::from(glyph.width),
            glyph.ch,
            glyph.color(p),
            clip,
        );
    };

    if !doc.is_wrapping() {
        let cache = &mut *app.caches.minimap.borrow_mut();
        cache.prepare(app, scale);
        let raster = cache.raster.as_mut();
        let rows = cache.panes.entry(app.editor.panes.focused).or_default();
        let image_x = (area.x * scale).floor();
        let geometry = Geometry {
            width: ((area.right() * scale).ceil() - image_x) as usize,
            height: row_pixels as usize,
            text_x: text_x * scale - image_x,
            baseline: baseline_px as i32,
        };
        rows.sync_document(
            doc,
            RowsKey {
                document: doc.id,
                columns,
                tab_width,
                language: language.id,
                geometry,
            },
        );
        let row_bytes = geometry.width * geometry.height * 4;
        let max_rows = (BITMAP_BYTES / row_bytes).min(ROWS_MAX).max(shown);
        if rows.rows.len() > max_rows {
            rows.rows
                .retain(|line, _| segments.iter().any(|range| range.contains(line)));
        }
        if raster.is_some() {
            rows.pixels.resize(row_bytes * shown, 0);
            rows.pixels.fill(0);
        }
        let mut raster = raster;
        let mut row_glyphs = Vec::new();
        for range in &segments {
            let mut state = LineState::Normal;
            for line in range.clone() {
                let display_row = doc.row_of(line);
                let y = row_y(display_row);
                if y >= area.bottom() {
                    break;
                }
                // 不额外推算高亮：已推算出的行首状态直接采用，其余的行由上一行顺推。
                state = doc.known_highlight_state(line).unwrap_or(state);
                let row = match rows.rows.entry(line) {
                    Entry::Occupied(row) if row.get().state == state => row.into_mut(),
                    entry => {
                        let content = doc.text().line_prefix(line, cap);
                        chars.clear();
                        chars.extend(content.slice().chars().take(MAX_LINE_CHARS + 1));
                        // 超过 `MAX_LINE_CHARS` 个字符或只读取了前若干列（见 `cap`）的行
                        // 不改变下一行的状态，只需着色缩略图显示的列。
                        let cut = cap < MAX_LINE_BYTES && chars.len() > columns;
                        let long = cut || chars.len() > MAX_LINE_CHARS;
                        chars.truncate(if long { columns } else { MAX_LINE_CHARS });
                        let next =
                            app.highlight_cached(doc, line, language, &chars, state, &mut tokens);
                        row_glyphs.clear();
                        glyphs(
                            (&chars, &tokens),
                            (0..chars.len(), 0),
                            tab_width,
                            columns,
                            |glyph| row_glyphs.push(glyph),
                        );
                        let ink = match raster.as_deref_mut() {
                            Some(_) if row_glyphs.is_empty() => RowInk::Blank,
                            Some(raster) => {
                                #[cfg(test)]
                                {
                                    rows.prepared += 1;
                                }
                                let (previous, bitmap) =
                                    rows.last_bitmap.get_or_insert_with(Default::default);
                                if *previous != row_glyphs {
                                    *bitmap =
                                        raster.row(geometry, font, glyph_cell, p, &row_glyphs);
                                    previous.clone_from(&row_glyphs);
                                }
                                RowInk::Bitmap(Rc::clone(bitmap))
                            }
                            None => RowInk::Glyphs(std::mem::take(&mut row_glyphs)),
                        };
                        entry
                            .insert_entry(CachedRow {
                                state,
                                next: if long { state } else { next },
                                ink,
                            })
                            .into_mut()
                    }
                };
                state = row.next;
                if y + row_height > area.y {
                    match &row.ink {
                        RowInk::Blank => {}
                        RowInk::Glyphs(glyphs) => {
                            let clip = row_clip(y);
                            for glyph in glyphs {
                                draw(frame, (text_x, y + baseline), clip, glyph);
                            }
                        }
                        RowInk::Bitmap(row) => {
                            let start = (display_row - first) * row_bytes;
                            rows.pixels[start..start + row.len()].copy_from_slice(row);
                        }
                    }
                }
            }
        }
        if raster.is_some() {
            frame.pixels(
                (image_x / scale, area.y),
                geometry.width as u32,
                (geometry.height * shown) as u32,
                &rows.pixels,
                area,
            );
        }
        return;
    }

    for range in &segments {
        let mut state = LineState::Normal;
        doc.text()
            .visit_lines(range.start, cap, |line, _, content| {
                let top = doc.row_of(line);
                if line >= range.end || row_y(top) >= area.bottom() {
                    return ControlFlow::Break(());
                }
                chars.clear();
                chars.extend(content.chars().take(MAX_LINE_CHARS + 1));
                // 不额外推算高亮：已推算出的行首状态直接采用，其余的行由上一行顺推。
                // 超过 `MAX_LINE_CHARS` 个字符或没有读到行尾的行不改变下一行开头的状态。
                let long = chars.len() > MAX_LINE_CHARS || content.len() + 3 >= cap;
                chars.truncate(MAX_LINE_CHARS);
                state = doc.known_highlight_state(line).unwrap_or(state);
                let next = app.highlight_cached(doc, line, language, &chars, state, &mut tokens);
                if !long {
                    state = next;
                }
                // 按整行断开且 `content` 超出默认显示的部分时，只取缩略图范围内的行内窗口；
                // 着色只覆盖前 `MAX_LINE_CHARS` 个字符，其后按普通文本绘制。
                let rows = doc.rows_of(line);
                let window = (rows > 1 && exceeds_head(content))
                    .then(|| {
                        let from = first.saturating_sub(top).min(rows - 1);
                        let to = (first + shown).saturating_sub(top).min(rows);
                        doc.line_window(line, from..to)
                    })
                    .flatten();
                let (shown_chars, breaks) = match &window {
                    Some(w) => (&w.chars[..], w.breaks.clone()),
                    None => (&chars[..], fit_breaks(doc.line_breaks(line), chars.len())),
                };
                let (first_part, first_col) = window.as_deref().map_or((0, 0), |w| (w.part, w.col));
                if first_col > 0 {
                    tokens.retain_mut(|token| {
                        token.start = token.start.saturating_sub(first_col);
                        token.end = token.end.saturating_sub(first_col);
                        token.end > 0
                    });
                }
                for part in 0..breaks.rows() {
                    let y = row_y(top + first_part + part);
                    if y + row_height <= area.y {
                        continue;
                    }
                    if y >= area.bottom() {
                        break;
                    }
                    let len = shown_chars.len();
                    let range = breaks.range(part, len);
                    let segment = (range.start..range.end.min(len), breaks.indent_of(part));
                    let clip = row_clip(y);
                    glyphs(
                        (shown_chars, &tokens),
                        segment,
                        tab_width,
                        columns,
                        |glyph| draw(frame, (text_x, y + baseline), clip, &glyph),
                    );
                }
                ControlFlow::Continue(())
            });
    }
}

impl MinimapGlyph {
    fn color(&self, palette: &Palette) -> Color {
        let color = palette.token(self.kind);
        if self.kind == TokenKind::Comment {
            color.alpha(color.a * COMMENT_OPACITY)
        } else {
            color
        }
    }
}

/// 按编辑器的显示列计算前 `columns` 列的字形位置。空白推进列号，绘制时只提交有字形的字符。
///
/// `line` 是整行的字符和词法单元，`segment` 是该显示行的字符范围和缩进（列）。
fn glyphs(
    (chars, tokens): (&[char], &[Token]),
    (range, indent): (Range<usize>, usize),
    tab_width: usize,
    columns: usize,
    mut f: impl FnMut(MinimapGlyph),
) {
    let mut behind = text::Behind::before(chars, range.start);
    let mut cell = indent;
    let mut next = tokens.partition_point(|token| token.end <= range.start);
    for (i, &c) in chars.iter().enumerate().take(range.end).skip(range.start) {
        if cell >= columns {
            break;
        }
        let column = cell;
        let width = behind.cells(c, cell, tab_width);
        cell += width;
        if width == 0 || c.is_whitespace() {
            continue;
        }
        while next < tokens.len() && tokens[next].end <= i {
            next += 1;
        }
        let kind = tokens
            .get(next)
            .filter(|token| token.start <= i)
            .map_or(TokenKind::Text, |token| token.kind);
        f(MinimapGlyph {
            ch: c,
            column: column as u16,
            width: width as u8,
            kind,
        });
    }
}
