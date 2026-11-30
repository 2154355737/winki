//! 启用提示与启用记录。
//!
//! 语言服务器可能运行项目中的代码（构建脚本、插件），因此只在用户为该项目启用过同一服务器后
//! 才允许自动启动；启用提示中写明这一点。

use crate::app::{NoticeAction, NoticeKind};

use super::*;

impl ServerKey {
    /// 将根目录、可执行文件和参数编码为可持久化的标识。
    fn record(&self) -> String {
        use winc_config::Json;
        let path = |path: &std::path::Path| {
            Json::String(
                winc_lsp::file_uri(path).unwrap_or_else(|| path.to_string_lossy().into_owned()),
            )
        };
        let mut identity = vec![path(&self.root), path(&self.program)];
        identity.extend(
            self.args
                .iter()
                .map(|arg| Json::String(arg.to_string_lossy().into_owned())),
        );
        Json::Array(identity).compact()
    }
}

impl App {
    /// 分发后台查找的结果。
    pub(in crate::app) fn lsp_task(&mut self, task: Background) {
        match task {
            Background::Probe(probe) => self.lsp_probed(probe),
            Background::Semantic(result) => self.accept_lsp_semantic(result),
            Background::Workspace(result) => self.finish_lsp_workspace(result),
            Background::Installed(rows) => {
                self.lsp.installed = rows;
                if self.settings.open {
                    self.settings.cache = None;
                    self.request_redraw();
                }
            }
        }
    }

    /// 为尚未询问过的工作区给出一次启用提示。
    pub(super) fn offer_lsp(&mut self, key: ServerKey) {
        let record = key.record();
        if self.lsp.servers.contains_key(&key)
            || self.state.lsp_ignored.contains(&key.root)
            || !self
                .link
                .shared
                .lsp_asked
                .borrow_mut()
                .insert(record.clone())
        {
            return;
        }
        self.post_lsp_offer(key);
    }

    /// 是否不经询问直接启动 `key`：模块开启、设置为自动启动，且用户为该项目启用过同一服务器。
    ///
    /// 上次启动失败或异常退出的服务器不再自动启动，避免每打开一个文件就重试一次；由用户启动或
    /// 重新启动时再次尝试。
    pub(super) fn auto_starts_lsp(&self, key: &ServerKey) -> bool {
        self.lsp_enabled()
            && self.config.lsp_auto_start == Some(true)
            && !self.state.lsp_ignored.contains(&key.root)
            && self.state.lsp_approved.contains(&key.record())
            && !(self.lsp.servers.get(key))
                .is_some_and(|server| server.client.is_none() && server.error.is_some())
    }

    /// 记下用户为该项目启用了 `key`，之后可按设置自动启动。
    pub(super) fn approve_lsp(&mut self, key: &ServerKey) {
        let record = key.record();
        if !self.state.lsp_approved.contains(&record) {
            self.update_state(move |state| {
                if !state.lsp_approved.contains(&record) {
                    state.lsp_approved.push(record);
                }
            });
        }
    }

    /// 开关语言服务器模块后更新本窗口。
    ///
    /// 关闭时停止全部服务器，收起启用提示，并清除查找结果和本窗口服务器的已询问记录。开启时重新
    /// 查找已打开的文档，无需重新打开文件即可给出启用提示或自动启动。
    pub(in crate::app) fn lsp_module_changed(&mut self) {
        if self.lsp_enabled() {
            self.lsp.servers.retain(|_, server| server.client.is_some());
            let ids: Vec<_> = self.editor.documents.iter().map(|doc| doc.id).collect();
            for id in ids {
                self.probe_lsp(id, false);
            }
            self.request_redraw();
            return;
        }
        self.stop_all_lsp();
        self.close_lsp_offers(|_| true);
        let mut asked = self.link.shared.lsp_asked.borrow_mut();
        for probe in self.lsp.probes.values() {
            if let Ok(key) = &probe.server {
                asked.remove(&key.record());
            }
        }
        drop(asked);
        self.lsp.probes.clear();
        self.lsp.pending.clear();
        self.lsp.requested = None;
        self.lsp.servers.retain(|_, server| server.client.is_some());
        self.request_redraw();
    }

    /// 收起服务器满足 `offered` 的启用提示。
    fn close_lsp_offers(&mut self, offered: impl Fn(&ServerKey) -> bool) {
        let ids: Vec<_> = self
            .notices
            .cards()
            .iter()
            .filter_map(|notice| match &notice.action {
                Some(NoticeAction::EnableLsp(key)) if offered(key) => Some(notice.id),
                _ => None,
            })
            .collect();
        for id in ids {
            self.close_notice(id);
        }
    }

    /// 打开自动启用时，为窗口中已找到服务器的文档启动服务器，并收起这些服务器的启用提示。
    pub(in crate::app) fn auto_start_lsp(&mut self) {
        let mut keys: Vec<ServerKey> = Vec::new();
        for doc in &self.editor.documents {
            if let Some(key) = self.lsp.key(doc.id).filter(|key| self.auto_starts_lsp(key))
                && doc.supports_lsp()
                && !keys.contains(key)
            {
                keys.push(key.clone());
            }
        }
        self.close_lsp_offers(|offered| keys.contains(offered));
        for key in keys {
            self.start_lsp(key);
        }
    }

    /// 点击状态栏时，为尚未启动服务器的文档重新给出启用提示。
    ///
    /// 不受本次会话已询问和本项目不再询问的限制。提示已在显示时不重复添加。没有可启动的服务器时
    /// 返回 `false`，由调用方改为弹出状态菜单。
    pub(in crate::app) fn reoffer_lsp(&mut self, id: DocumentId) -> bool {
        let Some(probe) = self.lsp.probes.get(&id) else {
            return false;
        };
        let Ok(key) = probe.server.clone() else {
            return false;
        };
        if self.lsp.servers.contains_key(&key) {
            return false;
        }
        let showing = self.notices.cards().iter().any(
            |notice| matches!(&notice.action, Some(NoticeAction::EnableLsp(offered)) if *offered == key),
        );
        if showing {
            return true;
        }
        self.lsp.requested = Some(key.clone());
        self.post_lsp_offer(key);
        true
    }

    /// 使用提示栈的计时和淡出，给出启用服务器的选择。
    ///
    /// 提示写明服务器可能运行项目中的代码。
    pub(super) fn post_lsp_offer(&mut self, key: ServerKey) {
        let requested = self.lsp.requested.as_ref() == Some(&key);
        if requested {
            self.lsp.requested = None;
        }
        if !self.lsp_enabled()
            || self.lsp.servers.contains_key(&key)
            || (!requested && self.state.lsp_ignored.contains(&key.root))
            || !self
                .editor
                .documents
                .iter()
                .any(|doc| self.lsp.key(doc.id) == Some(&key))
        {
            return;
        }
        let mut text = t!("lsp-offer", server = key.name());
        let project = winc_editor::file_name(&key.root)
            .unwrap_or_else(|| winc_editor::display_path(&key.root, None).into());
        text.push('\n');
        text.push_str(&project);
        text.push('\n');
        text.push_str(t!("lsp-offer-trust"));
        self.notify_with(NoticeKind::Info, text, NoticeAction::EnableLsp(key));
    }

    /// 写入本项目不再询问的选择。
    pub(super) fn silence_lsp(&mut self, key: ServerKey) {
        let root = key.root;
        self.close_lsp_offers(|offered| offered.root == root);
        self.update_state(move |state| {
            if !state.lsp_ignored.contains(&root) {
                state.lsp_ignored.push(root);
            }
        });
    }
}
