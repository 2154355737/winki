//! 语言服务器的状态文案、菜单和按文件分组的问题列表。

use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel};

use super::*;

impl App {
    /// 是否有适用于该语言的内置命令或配置覆盖。
    fn lsp_language(&self, doc: &Document) -> bool {
        let language = doc.highlighter.language().id;
        self.config.lsp_commands.contains_key(language)
            || winc_lsp::servers_for(language).next().is_some()
    }

    /// 说明当前文档不适合交给服务器的原因。
    fn lsp_unavailable(&self, doc: &Document) -> &'static str {
        if doc.path.as_deref().is_some_and(winc_backend::is_remote) {
            t!("lsp-local-only")
        } else if doc.is_large() {
            t!("lsp-large-file")
        } else {
            t!("lsp-unavailable")
        }
    }

    /// 返回当前文档的状态栏文案。
    pub(crate) fn lsp_status(&self) -> Option<String> {
        let doc = self.editor.active()?;
        if !self.lsp_language(doc) {
            return None;
        }
        if !doc.supports_lsp() {
            return Some(t!("lsp-unavailable-short").to_owned());
        }
        let Some(key) = self.lsp.key(doc.id) else {
            return Some(
                if self.lsp.pending.contains_key(&doc.id) {
                    t!("lsp-searching")
                } else if self.lsp.probes.contains_key(&doc.id) {
                    t!("lsp-missing")
                } else {
                    t!("lsp-idle")
                }
                .to_owned(),
            );
        };
        let name = key.name();
        let Some(server) = self.lsp.servers.get(key) else {
            return Some(t!("lsp-idle").to_owned());
        };
        Some(if server.error.is_some() {
            t!("lsp-failed", server = name)
        } else if server.client.is_none() {
            t!("lsp-idle").to_owned()
        } else if server.stopping {
            t!("lsp-stopping", server = name)
        } else if let Some((_, title, percent)) = server.progress.last() {
            if let Some(percent) = percent {
                t!(
                    "lsp-progress-percent",
                    title = title.as_str(),
                    percent = *percent
                )
            } else {
                title.clone()
            }
        } else if server.caps.is_some() {
            let (errors, warnings) = server
                .documents
                .get(&doc.id)
                .map_or((0, 0), |sent| sent.counts);
            t!(
                "lsp-ready",
                server = name,
                errors = errors,
                warnings = warnings
            )
        } else {
            t!("lsp-starting", server = name)
        })
    }

    /// 返回状态栏的完整说明，小状态项可由提示补充原因、服务器和进度。
    pub(crate) fn lsp_status_tip(&self) -> Option<String> {
        let doc = self.editor.active()?;
        if !doc.supports_lsp() {
            return Some(self.lsp_unavailable(doc).to_owned());
        }
        match self.lsp.probes.get(&doc.id).map(|probe| &probe.server) {
            Some(Err(error)) => Some(t!("lsp-start-failed", error = error.as_str())),
            Some(Ok(key))
                if self
                    .lsp
                    .servers
                    .get(key)
                    .is_none_or(|server| server.client.is_none() && server.error.is_none()) =>
            {
                Some(t!("lsp-idle-name", server = key.name()))
            }
            _ => self.lsp_status(),
        }
    }

    /// 构造状态栏菜单或编辑区的启停子菜单。
    pub(in crate::app) fn lsp_menu(&self, id: DocumentId, full: bool) -> Vec<MenuEntry> {
        let Some(doc) = self
            .editor
            .document(id)
            .filter(|doc| self.lsp_language(doc))
        else {
            return Vec::new();
        };
        let key = self.lsp.key(id);
        let server = key.and_then(|key| self.lsp.servers.get(key));
        let running = server.is_some_and(|s| s.client.is_some() && !s.stopping);
        let failed = server.is_some_and(|s| s.error.is_some());
        let eligible = doc.supports_lsp();
        let mut entries = vec![
            MenuEntry::Item(MenuCommand::LspStart, eligible && !running && !failed),
            MenuEntry::Item(MenuCommand::LspStop, running),
            MenuEntry::Item(MenuCommand::LspRestart, eligible && (running || failed)),
        ];
        if full {
            entries.extend([
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::LspLog, server.is_some()),
                MenuEntry::Item(MenuCommand::LspSilence, key.is_some()),
            ]);
            entries
        } else if eligible {
            vec![MenuEntry::Submenu(t!("lsp-menu").into(), entries)]
        } else {
            Vec::new()
        }
    }

    /// 为已经找到的命令在启动项中显示服务器名称。
    pub(in crate::app) fn lsp_start_label(&self) -> MenuLabel {
        let label = self
            .editor
            .active()
            .and_then(|doc| self.lsp.key(doc.id))
            .map_or_else(
                || t!("lsp-start").to_owned(),
                |key| t!("lsp-start-name", server = key.name()),
            );
        MenuLabel::plain(&label)
    }

    /// 执行语言服务器菜单命令。其余命令仍由原调用方处理。
    pub(in crate::app) fn run_lsp_command(&mut self, command: MenuCommand, id: DocumentId) -> bool {
        let key = self.lsp.key(id).cloned();
        match command {
            MenuCommand::LspStart => self.probe_lsp(id, true),
            MenuCommand::LspStop | MenuCommand::LspRestart => {
                if let Some(key) = key {
                    self.stop_lsp(&key, command == MenuCommand::LspRestart);
                }
            }
            MenuCommand::LspLog => {
                if let Some(key) = key {
                    self.show_lsp_log(&key);
                }
            }
            MenuCommand::LspSilence => {
                if let Some(key) = key {
                    self.silence_lsp(key);
                }
            }
            _ => return false,
        }
        true
    }

    /// 用新的查找结果启动服务器，找不到命令时显示查找失败的原因。
    pub(super) fn lsp_start_found(&mut self, id: DocumentId) {
        match self.lsp.probes.get(&id).map(|p| &p.server) {
            Some(Ok(key)) => self.start_lsp(key.clone()),
            Some(Err(error)) => self.notify(
                crate::app::NoticeKind::Error,
                t!("lsp-start-failed", error = error.as_str()),
            ),
            None => {}
        }
    }

    /// 将协议日志、标准错误和退出说明放入只读标签。
    fn show_lsp_log(&mut self, key: &ServerKey) {
        let Some(server) = self.lsp.servers.get(key) else {
            return;
        };
        let mut text = server.log.join("\n");
        if let Some(client) = &server.client {
            text.push('\n');
            text.push_str(&client.stderr());
        }
        if let Some(error) = &server.error {
            text.push('\n');
            text.push_str(error);
        }
        self.editor
            .show_output(&t!("lsp-log-name", server = key.name()), text.trim());
        self.relayout();
        self.request_redraw();
    }
}
