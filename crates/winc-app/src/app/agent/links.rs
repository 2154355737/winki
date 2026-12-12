//! 处理聊天正文里的链接；相对路径以会话目录（包括独立 worktree）为准。

use std::path::{Path, PathBuf};

use winc_editor::goto;
use winc_i18n::t;

use super::{App, Control};
use crate::app::NoticeKind;
use crate::app::preview::markdown::percent_decode;
use crate::system;

/// 解析 Markdown 本地目标。先分离位置再解码，避免把文件名中的 `%23` 当成锚点。
pub(super) fn file_target(
    root: Option<&Path>,
    url: &str,
) -> Option<(PathBuf, Option<goto::TargetPos>)> {
    let (url, file_uri) = match url.split_once("://") {
        Some((scheme, _)) if scheme.eq_ignore_ascii_case(crate::cli::LINK_SCHEME) => {
            let target = crate::cli::link(url)?;
            return (!winc_backend::is_remote(&target.path)).then_some((target.path, target.pos));
        }
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => {
            let (host, _) = rest.split_once('/')?;
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                return None;
            }
            (&rest[host.len()..], true)
        }
        Some(_) => return None,
        None => (url, false),
    };
    let (url, anchor) = url.split_once('#').unwrap_or((url, ""));
    let url = url.split('?').next()?;
    let (path, position) = goto::split_position(url);
    // 不把自定义协议（例如 command:）当成路径。Windows 盘符不属于协议。
    if let Some((scheme, rest)) = path.split_once(':')
        && !scheme.contains(['/', '\\'])
        && !(cfg!(windows)
            && matches!(scheme.as_bytes(), [drive] if drive.is_ascii_alphabetic())
            && rest.starts_with(['/', '\\']))
    {
        return None;
    }
    let path = percent_decode(path);
    if path.is_empty() || winc_backend::names_host(&path) || path.contains('\0') {
        return None;
    }
    // Codex 的 Windows 绝对路径经常写成 /C:/…，文件 URI 也使用这个写法。
    let local = match path.as_bytes() {
        [b'/', drive, b':', b'/' | b'\\', ..] if cfg!(windows) && drive.is_ascii_alphabetic() => {
            &path[1..]
        }
        _ => &path,
    };
    let local = Path::new(local);
    let path = if local.is_absolute() {
        local.to_path_buf()
    } else if file_uri || local.has_root() {
        return None;
    } else {
        root?.join(local)
    };
    (path.is_absolute() && !winc_backend::is_remote(&path))
        .then(|| (path, position.or_else(|| goto::parse_anchor(anchor))))
}

impl App {
    pub(super) fn open_agent_link(&mut self, control: Control) {
        let Some(url) = self.agent.chat.transcript_links.get(&control).cloned() else {
            return;
        };
        if system::openable_url(&url) {
            if let Err(error) = system::open_url(&url) {
                self.agent_link_error(&error.to_string());
            }
            return;
        }
        let Some((path, position)) = file_target(self.agent_chat_root(), &url) else {
            self.agent_link_error(t!("common-link-scheme-not-allowed"));
            return;
        };
        match winc_backend::fs::metadata(&path) {
            Ok(meta) if meta.is_file() => {
                self.open_path(&path);
                if let Some(position) = position {
                    self.jump_to_target(position);
                }
            }
            Ok(meta) if meta.is_dir() => {
                if self
                    .editor
                    .workspace
                    .as_ref()
                    .is_some_and(|ws| ws.folder_of(&path).is_some())
                {
                    self.show_files();
                    self.reveal_tree_folder(&path);
                } else {
                    self.reveal_in_file_manager(&path);
                }
            }
            _ => self.flash(t!("preview-markdown-link-file-not-found")),
        }
    }

    fn agent_link_error(&mut self, error: &str) {
        self.notify(
            NoticeKind::Error,
            t!("preview-markdown-link-open-failed", error = error),
        );
    }
}
