//! Plain text hit boxes follow the same rows and fonts used to draw the transcript.

use super::*;
use crate::app::agent::{TextBlock, TextHit};

pub(super) fn block<'a>(
    frame: &mut Frame<'_>,
    key: TextKey,
    source: Option<&str>,
    lines: impl IntoIterator<Item = (&'a str, Rect, Font)>,
) -> TextBlock {
    let mut text = String::new();
    let mut hits = Vec::new();
    let (mut byte, mut chars) = (0, 0);
    for (i, (line, mut area, font)) in lines.into_iter().enumerate() {
        if let Some(source) = source {
            // Keep real newlines and whitespace elided at soft wraps, without copying extra line breaks.
            if let Some(gap) = source[byte..].find(line) {
                chars += source[byte..byte + gap].chars().count();
                byte += gap + line.len();
            }
        } else {
            if i > 0 {
                text.push('\n');
                chars += 1;
            }
            text.push_str(line);
        }
        let letters = line.chars().collect::<Vec<_>>();
        if !letters.is_empty() {
            let advances = frame.advances(font, &letters);
            area.w = area.w.min(advances.iter().sum());
            hits.push(TextHit {
                area,
                start: chars,
                advances: advances.into(),
            });
            chars += letters.len();
        }
    }
    TextBlock {
        key,
        origin: (0.0, 0.0),
        text: source.unwrap_or(&text).into(),
        hits: hits.into(),
    }
}

pub(super) fn highlight(app: &App, frame: &mut Frame<'_>, key: TextKey, offset: f32, clip: Rect) {
    let Some((block, range)) = app.agent.chat.transcript_text.selected(key) else {
        return;
    };
    for hit in block.hits.iter() {
        let y = block.origin.1 + hit.area.y + offset;
        if y + hit.area.h <= clip.y || y >= clip.bottom() {
            continue;
        }
        if let Some((left, width)) = hit.edges(&range) {
            frame.rect_clipped(
                Rect::new(
                    left + block.origin.0,
                    y,
                    width.min(hit.area.right() - left).max(0.0),
                    hit.area.h,
                ),
                2.0,
                app.palette.selection,
                clip,
            );
        }
    }
}
