//! Read-only selection over the text actually laid out in the conversation.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use cpui_render::Rect;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TextKey {
    Message(u64, usize),
    Activity(u64, usize),
    ActivityFile(u64, usize),
    Approval(u64),
    Question(u64, usize),
    Status(bool),
}

#[derive(Clone)]
pub(crate) struct TextHit {
    pub(crate) area: Rect,
    pub(crate) start: usize,
    pub(crate) advances: Arc<[f32]>,
}

impl TextHit {
    pub(crate) fn edges(&self, span: &Range<usize>) -> Option<(f32, f32)> {
        let start = span.start.max(self.start);
        let end = span.end.min(self.start + self.advances.len());
        (start < end).then(|| {
            let left = self.area.x + self.advances[..start - self.start].iter().sum::<f32>();
            let width = self.advances[start - self.start..end - self.start]
                .iter()
                .sum();
            (left, width)
        })
    }

    fn at(&self, x: f32) -> usize {
        let mut edge = self.area.x;
        for (i, advance) in self.advances.iter().enumerate() {
            if x < edge + advance / 2.0 {
                return self.start + i;
            }
            edge += advance;
        }
        self.start + self.advances.len()
    }
}

#[derive(Clone)]
pub(crate) struct TextBlock {
    pub(crate) key: TextKey,
    pub(crate) origin: (f32, f32),
    pub(crate) text: Rc<str>,
    pub(crate) hits: Rc<[TextHit]>,
}

type Point = (TextKey, usize);

#[derive(Default)]
pub(crate) struct Selection {
    blocks: Vec<TextBlock>,
    indices: HashMap<TextKey, usize>,
    ends: Option<(Point, Point)>,
}

impl Selection {
    pub(crate) fn layout(&mut self, blocks: Vec<TextBlock>) {
        self.blocks = blocks;
        self.indices.clear();
        for (i, block) in self.blocks.iter().enumerate() {
            self.indices.entry(block.key).or_insert(i);
        }
        if let Some((a, b)) = self.ends
            && !(self.index(a.0).is_some() && self.index(b.0).is_some())
        {
            self.clear();
        }
    }

    fn index(&self, key: TextKey) -> Option<usize> {
        self.indices.get(&key).copied()
    }

    /// The first visible text row, expressed relative to the viewport.
    pub(crate) fn anchor(&self, top: f32) -> Option<(TextKey, f32)> {
        self.blocks
            .iter()
            .find(|block| {
                block
                    .hits
                    .iter()
                    .any(|hit| block.origin.1 + hit.area.bottom() > top)
            })
            .map(|block| (block.key, block.origin.1 - top))
    }

    pub(crate) fn top(&self, key: TextKey) -> Option<f32> {
        Some(self.blocks.get(self.index(key)?)?.origin.1)
    }

    fn hit(&self, x: f32, y: f32, nearest: bool) -> Option<(&TextBlock, &TextHit, f32)> {
        let delta = |a: f32, low: f32, high: f32| (low - a).max(a - high).max(0.0);
        self.blocks
            .iter()
            .flat_map(|block| {
                let (left, top) = block.origin;
                block.hits.iter().filter_map(move |hit| {
                    let vertical = delta(y - top, hit.area.y, hit.area.bottom());
                    let horizontal = delta(x - left, hit.area.x, hit.area.right());
                    (nearest || (vertical == 0.0 && horizontal == 0.0)).then_some((
                        vertical,
                        horizontal,
                        (block, hit, x - left),
                    ))
                })
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
            .map(|(_, _, found)| found)
    }

    fn locate(&self, x: f32, y: f32, nearest: bool) -> Option<Point> {
        self.hit(x, y, nearest).map(|(block, hit, x)| {
            let at = hit.at(x);
            let text = &block.text;
            let Some((byte, _)) = text.char_indices().nth(at) else {
                return (block.key, at);
            };
            let mut cursor = unicode_segmentation::GraphemeCursor::new(byte, text.len(), true);
            let boundary = if cursor.is_boundary(text, 0).unwrap_or(true) {
                byte
            } else {
                let from = cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0);
                let to = cursor
                    .next_boundary(text, 0)
                    .ok()
                    .flatten()
                    .unwrap_or(text.len());
                if byte - from < to - byte { from } else { to }
            };
            (
                block.key,
                if boundary == byte {
                    at
                } else {
                    text[..boundary].chars().count()
                },
            )
        })
    }

    pub(in crate::app) fn contains(&self, x: f32, y: f32) -> bool {
        self.hit(x, y, false).is_some()
    }

    pub(in crate::app) fn press(&mut self, x: f32, y: f32, count: u8, extend: bool) -> bool {
        let Some((key, at)) = self.locate(x, y, false) else {
            self.clear();
            return false;
        };
        let text = &self.blocks[self.index(key).expect("visible text")].text;
        self.ends = Some(if extend && let Some((anchor, _)) = self.ends {
            (anchor, (key, at))
        } else if count >= 3 {
            ((key, 0), (key, text.chars().count()))
        } else if count == 2 {
            let mut start = 0;
            let mut bounds = (at, at);
            for word in text.split_word_bounds() {
                let end = start + word.chars().count();
                if at < end || (at == end && end == text.chars().count()) {
                    bounds = (start, end);
                    break;
                }
                start = end;
            }
            ((key, bounds.0), (key, bounds.1))
        } else {
            ((key, at), (key, at))
        });
        true
    }

    pub(in crate::app) fn drag(&mut self, x: f32, y: f32) {
        if let Some((anchor, _)) = self.ends
            && let Some(head) = self.locate(x, y, true)
        {
            self.ends = Some((anchor, head));
        }
    }

    pub(in crate::app) fn select_all(&mut self) {
        if let (Some(first), Some(last)) = (self.blocks.first(), self.blocks.last()) {
            self.ends = Some(((first.key, 0), (last.key, last.text.chars().count())));
        }
    }

    pub(in crate::app) fn clear(&mut self) {
        self.ends = None;
    }

    pub(crate) fn range(&self, key: TextKey) -> Option<Range<usize>> {
        let (a, b) = self.ends?;
        let a = (self.index(a.0)?, a.1);
        let b = (self.index(b.0)?, b.1);
        let (from, to) = (a.min(b), a.max(b));
        let index = self.index(key)?;
        if !(from.0..=to.0).contains(&index) {
            return None;
        }
        let text = &self.blocks[index].text;
        let start = if index == from.0 { from.1 } else { 0 };
        let end = if index == to.0 {
            to.1
        } else {
            text.chars().count()
        };
        (start < end).then_some(start..end)
    }

    pub(crate) fn selected(&self, key: TextKey) -> Option<(&TextBlock, Range<usize>)> {
        Some((&self.blocks[self.index(key)?], self.range(key)?))
    }

    pub(in crate::app) fn text(&self) -> Option<String> {
        let chosen = self
            .blocks
            .iter()
            .filter_map(|block| {
                let span = self.range(block.key)?;
                let out = block
                    .text
                    .chars()
                    .skip(span.start)
                    .take(span.len())
                    .collect::<String>();
                (!out.is_empty()).then_some(out)
            })
            .collect::<Vec<_>>();
        (!chosen.is_empty()).then(|| chosen.join("\n\n"))
    }
}
