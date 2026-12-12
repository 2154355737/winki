//! 图片草稿和会话缩略图。显示层解析本地引用，不改写聊天原文。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui_render::Rect;
use pulldown_cmark::{Event, Parser, Tag};
use winc_config::Json;
use winc_preview::image::{self, Pixels};

use super::{App, Chat, Control};
use crate::app::UserEvent;
use crate::app::terminal::local_paste;

pub(crate) struct Attachment {
    pub(crate) path: PathBuf,
    pub(crate) preview: Option<Result<Arc<Pixels>, String>>,
}

pub(crate) struct MessageImages {
    source: String,
    root: Option<PathBuf>,
    pub(crate) body: String,
    pub(crate) paths: Vec<PathBuf>,
}

const TILE: f32 = 56.0;
const GAP: f32 = 8.0;

fn columns(width: f32) -> usize {
    ((width + GAP) / (TILE + GAP)).floor().max(1.0) as usize
}

pub(super) fn reveal(area: Rect, index: usize, scroll: f32) -> f32 {
    let y = (index / columns(area.w)) as f32 * (TILE + GAP);
    scroll.min(y).max(y + TILE - area.h).max(0.0)
}

pub(super) fn height(width: f32, count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    count.div_ceil(columns(width)) as f32 * (TILE + GAP) - GAP
}

pub(crate) fn tiles(area: Rect, count: usize, scroll: f32) -> Vec<(usize, Rect, Rect)> {
    if area.h <= 0.0 {
        return Vec::new();
    }
    let columns = columns(area.w);
    let scroll = scroll.clamp(0.0, (height(area.w, count) - area.h).max(0.0));
    (0..count)
        .filter_map(|index| {
            let tile = Rect::new(
                area.x + (index % columns) as f32 * (TILE + GAP),
                area.y + (index / columns) as f32 * (TILE + GAP) - scroll,
                TILE,
                TILE,
            );
            let visible = tile.intersect(area);
            (visible.h > 0.0).then(|| {
                (
                    index,
                    tile,
                    Rect::new(tile.right() - 26.0, tile.y + 2.0, 24.0, 24.0),
                )
            })
        })
        .collect()
}

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["png", "jpg", "jpeg", "webp", "gif"]
                .iter()
                .any(|format| ext.eq_ignore_ascii_case(format))
        })
}

impl App {
    pub(crate) fn agent_activity_image(&self, key: u64) -> Option<PathBuf> {
        let path = self.agent.chat.session.history.iter().find_map(|message| {
            message
                .activity
                .as_ref()
                .filter(|activity| activity.key == key)?
                .image_path
                .as_deref()
        })?;
        // Tool paths are literal filenames, not Markdown URLs: keep spaces, # and % intact.
        let path = Path::new(path);
        let path = if path.is_absolute() {
            path.to_owned()
        } else if path.has_root()
            || path
                .components()
                .any(|part| matches!(part, std::path::Component::Prefix(_)))
        {
            return None;
        } else {
            self.agent_chat_root()?.join(path)
        };
        (!winc_backend::is_remote(&path)).then_some(path)
    }

    pub(crate) fn agent_image_tiles(&self, area: Rect) -> Vec<(usize, Rect, Rect)> {
        tiles(
            area,
            self.agent.chat.images.len(),
            self.agent.chat.image_scroll,
        )
    }
    pub(in crate::app) fn paste_agent_image(&mut self) -> bool {
        let files: Vec<_> = self
            .clipboard_files()
            .into_iter()
            .filter(|path| supported(path) && path.is_file())
            .collect();
        if !files.is_empty() {
            for path in files {
                self.attach_agent_image(&path);
            }
            return true;
        }
        // 富文本复制可能同时带有文字和渲染图片，保留原有的文字粘贴行为。
        if self.clipboard_text().is_some_and(|text| !text.is_empty()) {
            return false;
        }
        let Some(image) = self.clipboard.image() else {
            return false;
        };
        let epoch = self.agent.project_epoch;
        let tab = self.agent.sessions.active_tab();
        self.agent.chat.pending_images += 1;
        let task = move || {
            local_paste::save(&local_paste::paste_dir(), image).map_err(|error| error.to_string())
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(UserEvent::AgentImageSaved(epoch, tab, task()));
            });
        } else {
            self.agent_image_saved(epoch, tab, task());
        }
        true
    }

    pub(in crate::app) fn agent_image_saved(
        &mut self,
        epoch: u64,
        tab: u64,
        result: Result<std::path::PathBuf, String>,
    ) {
        if epoch != self.agent.project_epoch {
            return;
        }
        let Some(chat) = self.agent.chat_at_mut(tab) else {
            return;
        };
        chat.pending_images = chat.pending_images.saturating_sub(1);
        match result {
            Ok(path) => chat.insert_image(&path),
            Err(error) => self.notify_agent_error(error),
        }
        if tab == self.agent.sessions.active_tab() {
            self.request_redraw();
        }
    }
    pub(in crate::app) fn attach_agent_image(&mut self, path: &Path) -> bool {
        if !supported(path)
            || !path.is_file()
            || !self.agent.open
            || self.agent.sessions.open
            || self.agent.sessions.blocks_chat()
        {
            return false;
        }
        self.agent.chat.insert_image(path);
        self.focus_agent(Control::Input);
        self.request_redraw();
        true
    }

    pub(crate) fn advance_agent_images(&mut self) {
        let root = self.agent_chat_root().map(Path::to_owned);
        let chat = &mut self.agent.chat;
        let mut history_paths = Vec::new();
        let mut live = std::collections::HashSet::new();
        for message in &chat.session.history {
            if !matches!(message.role, super::Role::User | super::Role::Codex)
                || !message.text.contains("![")
            {
                continue;
            }
            live.insert(message.key);
            // 滚动和状态动画不重新解析历史 Markdown。只有变更的消息需要更新。
            let cached = chat.message_images.get(&message.key);
            if cached.is_none_or(|m| m.source != message.text || m.root != root) {
                let (body, paths) = if matches!(message.role, super::Role::User) {
                    message_images(&message.text)
                } else {
                    extract_images(&message.text, |url| {
                        super::links::file_target(root.as_deref(), url).map(|(path, _)| path)
                    })
                };
                chat.message_images.insert(
                    message.key,
                    MessageImages {
                        source: message.text.clone(),
                        root: root.clone(),
                        body,
                        paths,
                    },
                );
            }
            history_paths.extend(chat.message_images[&message.key].paths.iter().cloned());
        }
        chat.message_images.retain(|key, _| live.contains(key));
        self.agent
            .chat
            .history_images
            .retain(|image| history_paths.contains(&image.path));
        for path in history_paths {
            if !self
                .agent
                .chat
                .history_images
                .iter()
                .any(|image| image.path == path)
            {
                let preview = self
                    .agent
                    .chat
                    .images
                    .iter()
                    .find(|image| image.path == path)
                    .and_then(|image| image.preview.clone());
                self.agent
                    .chat
                    .history_images
                    .push(Attachment { path, preview });
            }
        }
        // 大量图片不要一次占满后台解码队列，完成后的重绘会继续取下一批。
        let available = 4usize.saturating_sub(self.agent.chat.image_loading.len());
        let paths: std::collections::HashSet<_> = self
            .agent
            .chat
            .images
            .iter()
            .chain(self.agent.chat.history_images.iter())
            .filter(|image| {
                image.preview.is_none() && !self.agent.chat.image_loading.contains(&image.path)
            })
            .take(available)
            .map(|image| image.path.clone())
            .collect();
        for path in paths {
            self.agent.chat.image_loading.insert(path.clone());
            let epoch = self.agent.project_epoch;
            let tab = self.agent.sessions.active_tab();
            let load = |path: &Path| {
                let picture = image::load(path)?;
                let scale = 176.0 / picture.width.max(picture.height).max(1) as f32;
                Ok(Arc::new(picture.render(
                    (picture.width as f32 * scale).round().max(1.0) as u32,
                    (picture.height as f32 * scale).round().max(1.0) as u32,
                )))
            };
            if let Some(proxy) = self.link.proxy.clone() {
                winc_editor::background::spawn_blocking(move || {
                    let result = load(&path);
                    let _ = proxy.send_event(UserEvent::AgentImageReady(epoch, tab, path, result));
                });
            } else {
                let result = load(&path);
                self.agent_image_ready(epoch, tab, path, result);
            }
        }
    }

    pub(in crate::app) fn agent_image_ready(
        &mut self,
        epoch: u64,
        tab: u64,
        path: PathBuf,
        result: Result<Arc<Pixels>, String>,
    ) {
        if epoch != self.agent.project_epoch {
            return;
        }
        let Some(chat) = self.agent.chat_at_mut(tab) else {
            return;
        };
        chat.image_loading.remove(&path);
        for image in chat.images.iter_mut().chain(chat.history_images.iter_mut()) {
            if image.path == path {
                image.preview = Some(result.clone());
            }
        }
        if tab == self.agent.sessions.active_tab() {
            self.request_redraw();
        }
    }
    #[cfg(test)]
    pub(in crate::app) fn agent_draft_message(&self) -> String {
        self.agent.chat.draft_message()
    }
    pub(in crate::app) fn restore_agent_draft(&mut self, text: &str) {
        let (text, paths) = message_images(text);
        self.agent.chat.draft.set_text(text.trim());
        self.agent.chat.images.clear();
        self.agent.chat.references.clear();
        for path in paths {
            self.agent.chat.insert_image(&path);
        }
    }
}

pub(crate) fn message_images(text: &str) -> (String, Vec<PathBuf>) {
    let (body, paths) = extract_images(text, |url| {
        let path = Path::new(url);
        path.is_absolute().then(|| path.to_owned())
    });
    (body.trim().to_owned(), paths)
}

fn extract_images(text: &str, resolve: impl Fn(&str) -> Option<PathBuf>) -> (String, Vec<PathBuf>) {
    let mut spans = Vec::new();
    let mut paths = Vec::new();
    let mut depth = 0;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                if depth == 0
                    && let Some(path) = resolve(&dest_url)
                    && supported(&path)
                {
                    spans.push(range);
                    paths.push(path);
                }
                depth += 1;
            }
            Event::End(pulldown_cmark::TagEnd::Image) => depth -= 1,
            _ => {}
        }
    }
    let mut text = text.to_owned();
    for span in spans.into_iter().rev() {
        text.replace_range(span, "");
    }
    (text, paths)
}

impl Chat {
    fn insert_image(&mut self, path: &Path) {
        let Ok(path) = std::path::absolute(path) else {
            return;
        };
        if !self.images.iter().any(|image| image.path == path) {
            self.images.push(Attachment {
                path,
                preview: None,
            });
        }
    }

    pub(super) fn draft_message(&self) -> String {
        let mut text = self.draft.text().trim().to_owned();
        for image in &self.images {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!(
                "![image](<{}>)",
                image.path.to_string_lossy().replace('\\', "/")
            ));
        }
        text
    }
}

/// 保留原始文字，并把真实的本地图片引用作为独立的视觉输入发送；代码块和普通链接不算附件。
pub(super) fn input(prompt: &str, draft: &str) -> Json {
    let string = |value: &str| Json::String(value.to_owned());
    let mut input = vec![Json::Object(
        [
            ("type".into(), string("text")),
            ("text".into(), string(prompt)),
        ]
        .into_iter()
        .collect(),
    )];
    let mut seen = std::collections::HashSet::new();
    for event in Parser::new(draft) {
        if let Event::Start(Tag::Image { dest_url, .. }) = event {
            let path = Path::new(dest_url.as_ref());
            if path.is_absolute()
                && supported(path)
                && path.is_file()
                && seen.insert(dest_url.to_string())
            {
                input.push(Json::Object(
                    [
                        ("type".into(), string("localImage")),
                        ("path".into(), string(&dest_url)),
                    ]
                    .into_iter()
                    .collect(),
                ));
            }
        }
    }
    let mut link = None;
    for event in Parser::new(prompt) {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                link = Some((dest_url.to_string(), String::new()))
            }
            Event::Text(text) => {
                if let Some((_, label)) = &mut link {
                    label.push_str(&text);
                }
            }
            Event::End(pulldown_cmark::TagEnd::Link) => {
                if let Some((path, label)) = link.take()
                    && let Some(name) = label.strip_prefix('$').filter(|name| !name.is_empty())
                {
                    let kind = if path.starts_with("mcp://") {
                        "mention"
                    } else if Path::new(&path).is_absolute()
                        && Path::new(&path)
                            .file_name()
                            .is_some_and(|f| f == "SKILL.md")
                    {
                        "skill"
                    } else {
                        continue;
                    };
                    if seen.insert(format!("{kind}:{path}")) {
                        input.push(Json::Object(
                            [
                                ("type".into(), string(kind)),
                                ("name".into(), string(name)),
                                ("path".into(), string(&path)),
                            ]
                            .into_iter()
                            .collect(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    Json::Array(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_references_are_hidden_but_code_and_remote_links_remain_text() {
        let (body, paths) = message_images(
            "Look\n![image](<C:/pictures/one.png>)\n![web](https://example.com/a.png)\n`![code](<C:/pictures/code.png>)`",
        );
        assert_eq!(paths, [PathBuf::from("C:/pictures/one.png")]);
        assert!(!body.contains("one.png"));
        assert!(body.contains("https://example.com/a.png"));
        assert!(body.contains("code.png"));
        assert_eq!(message_images("![image](<C:/pictures/one.png>)").0, "");
    }
}
