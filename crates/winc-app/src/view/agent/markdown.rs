//! 聊天正文复用预览排版；本地图片由附件层异步加载。

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use cpui_render::{FontKind, Frame, Rect};
use winc_typeset::{Colors, Cx, Env, Item, Memo, Out};

use crate::app::App;
use crate::app::agent::TextHit;
use crate::app::preview::markdown::laid::line_box;
use crate::theme::Palette;

pub(super) struct Layout {
    pub(super) height: f32,
    pub(super) items: Vec<Item>,
    pub(super) text: Rc<str>,
    pub(super) hits: Rc<[TextHit]>,
    pub(super) links: Vec<Link>,
    pub(super) headings: Vec<(u8, String, f32)>,
}

pub(super) struct Link {
    pub(super) url: Arc<str>,
    pub(super) rects: Vec<Rect>,
}

fn links(items: &[Item]) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    let mut indices = HashMap::new();
    for item in items {
        let Item::Link {
            rect,
            url,
            text: Some(_),
            ..
        } = item
        else {
            continue;
        };
        // 排版为同一链接的所有折行、样式段保留同一个 Arc；相邻的同地址链接仍是不同目标。
        if url.starts_with(['\u{1}', '#']) || url.is_empty() {
            continue;
        }
        let index = *indices.entry(Arc::as_ptr(url)).or_insert_with(|| {
            let i = links.len();
            links.push(Link {
                url: url.clone(),
                rects: Vec::new(),
            });
            i
        });
        links[index].rects.push(*rect);
    }
    links
}

#[derive(Default)]
pub(crate) struct AgentMarkdown {
    key: u64,
    layouts: HashMap<String, Rc<Layout>>,
    memo: Memo,
}

impl AgentMarkdown {
    #[cfg(test)]
    pub(crate) fn items(&self, body: &str) -> &[Item] {
        self.layouts
            .get(body)
            .map_or(&[], |laid| laid.items.as_slice())
    }

    pub(super) fn prepare(app: &mut App, width: f32, scale: f32) -> u64 {
        let key = winc_typeset::memo_key(|h| {
            for value in [width, scale, app.fonts.ui, app.fonts.ui_small] {
                value.to_bits().hash(h);
            }
            std::sync::Arc::as_ptr(&app.palette).hash(h);
            app.config.ui_font.hash(h);
            app.config.ui_font_weight.hash(h);
            app.config.editor_font.hash(h);
            app.config.editor_font_weight.hash(h);
            app.config.editor_font_ligatures.hash(h);
        });
        let cache = &mut app.agent.chat.markdown;
        if cache.key != key {
            cache.layouts.clear();
            cache.memo.prepare(key);
            cache.key = key;
        } else if !cache.layouts.is_empty() {
            // 流式文本更新、历史被裁剪后，不保留旧版本的排版。
            let active: HashSet<_> = app
                .agent
                .chat
                .session
                .history
                .iter()
                .filter(|m| matches!(m.role, crate::app::agent::Role::Codex))
                .map(|m| {
                    app.agent
                        .chat
                        .message_images
                        .get(&m.key)
                        .map_or(m.text.as_str(), |parsed| parsed.body.as_str())
                })
                .collect();
            cache
                .layouts
                .retain(|body, _| active.contains(body.as_str()));
        }
        key
    }

    pub(super) fn layout(
        &mut self,
        frame: &mut Frame<'_>,
        body: &str,
        width: f32,
        base: f32,
        palette: &Palette,
    ) -> Rc<Layout> {
        if let Some(laid) = self.layouts.get(body) {
            return Rc::clone(laid);
        }
        let doc = winc_preview::markdown::parse(body);
        let mut cx = Cx {
            frame,
            base,
            prose: FontKind::Ui,
            token: &|kind| palette.token(kind),
            surface: palette.sidebar_bg,
            accent: palette.accent,
            colors: Colors::new(
                palette.text,
                palette.text_muted,
                palette.accent,
                palette.dark,
            ),
            dark: palette.dark,
            images: &HashMap::new(),
            image_path: &|_| None,
            wanted: Vec::new(),
            memo: &mut self.memo,
            toggled: &HashSet::new(),
            text: String::new(),
            chars: 0,
            raw: None,
            cell: None,
            preedit: false,
            line_numbers: false,
            tall: 300.0,
            repeat: 0,
            toggles: HashMap::new(),
            bleed: (0.0, 0.0),
            heading_number: None,
        };
        let mut out = Out::default();
        let env = Env {
            color: palette.text,
            depth: 0,
        };
        let height = cx
            .blocks(&doc.blocks, 0.0, 0.0, width, env, &mut out)
            .height;
        let mut headings = Vec::new();
        let mut previous = -1.0;
        for block in &doc.blocks {
            if let winc_preview::markdown::Block::Heading(level, inline) = block {
                let slug = winc_preview::markdown::slug(&inline.text);
                if let Some((_, top)) = out
                    .anchors
                    .iter()
                    .find(|(id, top)| *id == slug && *top > previous)
                {
                    previous = *top;
                    let title = inline.text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !title.is_empty() {
                        headings.push((*level, title, *top));
                    }
                }
            }
        }
        let laid = Rc::new(Layout {
            height,
            headings,
            text: cx.text.into(),
            links: links(&out.items),
            hits: out
                .items
                .iter()
                .filter_map(|item| {
                    let Item::Text {
                        x,
                        baseline,
                        font,
                        span: Some(span),
                        ..
                    } = item
                    else {
                        return None;
                    };
                    let (y, h) = line_box(*baseline, font.size);
                    Some(TextHit {
                        area: Rect::new(*x, y, span.advances.iter().sum(), h),
                        start: span.start,
                        advances: span.advances.clone(),
                    })
                })
                .collect(),
            items: out.items,
        });
        // 流式回复只改变末尾时复用前文段落、代码行和表格测量，定期剔除旧版本。
        let live = self.memo.take_touched();
        self.memo.sweep(std::iter::once(live.as_ref()));
        self.layouts.insert(body.to_owned(), Rc::clone(&laid));
        laid
    }
}
