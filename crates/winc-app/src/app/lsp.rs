//! 窗口内的语言服务器会话，处理文档关联与后台协议事件。

mod actions;
mod commands;
mod completion;
mod edits;
mod features;
pub(crate) mod hover;
mod navigation;
mod prompt;
mod rename;
mod semantic;
mod settings;
mod signature;
mod symbols;
mod workspace;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

use winc_editor::{Document, DocumentId};
use winc_i18n::t;
use winc_lsp::{Capabilities, Client, Diagnostics, Event, ProgressToken, ProgressValue};

use super::{App, UserEvent};

/// 工作区内的一种服务器命令。共享可执行文件的语言可以使用同一个进程。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ServerKey {
    /// 工作区根目录。
    pub(crate) root: PathBuf,
    /// 已解析的可执行文件路径。
    pub(crate) program: PathBuf,
    /// 启动参数。
    pub(crate) args: Vec<OsString>,
}

impl ServerKey {
    /// 返回可执行文件的显示名称。
    pub(crate) fn name(&self) -> String {
        self.program
            .file_name()
            .unwrap_or(self.program.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

/// 后台查找的结果，带有验证文档身份所需的信息。
#[derive(Debug)]
pub struct Probe {
    /// 发起查找的文档。
    id: DocumentId,
    /// 查找时的文件路径。
    path: PathBuf,
    /// 查找时的语言标识。
    language: &'static str,
    /// 查找时使用的工作区边界。
    folder: Option<PathBuf>,
    /// 查找时配置的命令。
    configured: Option<String>,
    /// 用户是否明确要求查找后启动。
    start: bool,
    /// 查找到的服务器和根目录。
    server: Result<ServerKey, String>,
}

/// 一份已向服务器登记的文档。
struct Sent {
    /// 序列化后发送的文档 URI。
    uri: String,
    /// 当前服务器使用的协议版本号。
    version: i32,
    /// 最后排入同步队列的文档版本。
    revision: u64,
    /// 最近诊断中的错误和警告数。
    counts: (usize, usize),
}

/// 一个工作区的服务器状态。
struct Server {
    /// 进程的操作句柄，收到退出事件后释放。
    client: Option<Client>,
    /// 此次运行的唤醒标识，用于区分重启前后的进程。
    wake: u64,
    /// 初始化后协商的选项。
    caps: Option<Capabilities>,
    /// 已经发送打开通知或登记同步的文档。
    documents: HashMap<DocumentId, Sent>,
    /// 最近的诊断通知，按 URI 缓存以供问题列表使用。
    diagnostics: HashMap<String, Diagnostics>,
    /// 活动的工作进度，最近更新的任务位于末尾。
    progress: Vec<(ProgressToken, String, Option<u32>)>,
    /// 是否已经要求关闭。
    stopping: bool,
    /// 进程结束后是否再次启动。
    restart: bool,
    /// 采样任务用弱引用判断进程是否归本会话管理。
    sample: Option<std::sync::Arc<()>>,
    /// 启动、传输或退出错误。
    error: Option<String>,
    /// 最近的协议日志。
    log: Vec<String>,
    /// 按类别保留尚未处理的查询。
    requests: HashMap<features::Lane, features::Pending>,
}

/// 当前窗口的文档查找记录及按根目录和命令区分的进程。
#[derive(Default)]
pub(crate) struct Manager {
    /// 已登记的服务器。
    servers: HashMap<ServerKey, Server>,
    /// 各文档最近一次查找的结果。
    probes: HashMap<DocumentId, Probe>,
    /// 正在查找的文档身份，避免重复提交后台任务。
    pending: HashMap<DocumentId, (PathBuf, &'static str)>,
    /// 当前活动的进程数，包含正在启动或关闭的进程。
    running: usize,
    /// 最近分配的唤醒标识。
    last_wake: u64,
    /// 上一次为它查找服务器的活动文档。
    active: Option<DocumentId>,
    /// 打开问题菜单时固定的条目。
    problems: Vec<commands::Problem>,
    /// 设置页最近一次查找各服务器命令的结果。
    installed: Vec<(crate::layout::Setting, bool)>,
    /// 鼠标或光标处的语言说明。
    hover: hover::HoverState,
    /// 当前调用的签名帮助。
    signature: signature::SignatureState,
    /// 语言服务的补全查询及候选。
    completion: completion::CompletionState,
    /// 光标处可执行的代码操作。
    actions: actions::Actions,
    /// 正在编辑的新名称。
    rename: Option<rename::RenameInput>,
    /// 语义标记的查询和文档缓存。
    semantic: semantic::Semantic,
    /// 供符号列表、大纲与粘滞滚动共用的缓存。
    symbols: symbols::Symbols,
    /// 用户从状态栏要求显示启用提示的服务器，提示不受本项目不再询问的限制。
    requested: Option<ServerKey>,
}

impl Manager {
    /// 返回该文档查找到的服务器。
    fn key(&self, id: DocumentId) -> Option<&ServerKey> {
        self.probes.get(&id)?.server.as_ref().ok()
    }
}

impl App {
    /// 语言服务模块是否开启，默认开启。关闭时不查找服务器，也不给出启用提示和状态栏项。
    pub(crate) fn lsp_enabled(&self) -> bool {
        self.config.lsp_enabled.unwrap_or(true)
    }

    /// 按语言和配置查找命令，并在后台探测项目根目录。
    pub(in crate::app) fn probe_lsp(&mut self, id: DocumentId, start: bool) {
        if !self.lsp_enabled() {
            return;
        }
        let Some(doc) = self.editor.document(id).filter(|doc| doc.supports_lsp()) else {
            return;
        };
        let language = doc.highlighter.language().id;
        let configured = self.config.lsp_commands.get(language);
        if configured.is_none() && winc_lsp::servers_for(language).next().is_none() {
            return;
        }
        let Some(path) = doc.path.as_ref() else {
            return;
        };
        let folder = self.editor.root();
        if !start
            && self.lsp.probes.get(&id).is_some_and(|p| {
                &p.path == path
                    && p.language == language
                    && p.folder.as_deref() == folder
                    && p.configured.as_ref() == configured
            })
        {
            return;
        }
        if !start
            && self
                .lsp
                .pending
                .get(&id)
                .is_some_and(|p| &p.0 == path && p.1 == language)
        {
            return;
        }
        let configured = configured.cloned();
        let path = path.clone();
        let folder = folder.map(PathBuf::from);
        self.lsp.pending.insert(id, (path.clone(), language));
        let shell = self.format.formatter.shell().clone();
        let work = move || {
            let homes = home_spellings(winc_editor::wsl::home_dir(&path));
            let server = winc_lsp::root_for(&path, folder.as_deref(), &homes)
                .ok_or_else(|| t!("lsp-unavailable").to_owned())
                .and_then(|root| {
                    let command = shell
                        .lsp_command(language, &root, configured.as_deref())
                        .map_err(|error| error.to_string())?;
                    Ok(ServerKey {
                        root,
                        program: PathBuf::from(command.get_program()),
                        args: command.get_args().map(OsString::from).collect(),
                    })
                });
            Probe {
                id,
                path,
                language,
                folder,
                configured,
                start,
                server,
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn(move || {
                let _ = proxy.send_event(UserEvent::LspTask(Box::new(Background::Probe(work()))));
            });
        } else {
            self.lsp_probed(work());
        }
    }

    /// 接收后台查找结果。文档、语言和配置均未改变时才使用。
    pub(in crate::app) fn lsp_probed(&mut self, probe: Probe) {
        let id = probe.id;
        if self
            .lsp
            .pending
            .get(&id)
            .is_some_and(|p| p.0 == probe.path && p.1 == probe.language)
        {
            self.lsp.pending.remove(&id);
        }
        let matches = self.editor.document(id).is_some_and(|doc| {
            doc.path.as_ref() == Some(&probe.path)
                && doc.highlighter.language().id == probe.language
                && doc.supports_lsp()
        });
        if !matches
            || !self.lsp_enabled()
            || probe.folder.as_deref() != self.editor.root()
            || probe.configured.as_ref() != self.config.lsp_commands.get(probe.language)
        {
            return;
        }
        let start = probe.start;
        let offer = (!start)
            .then(|| probe.server.as_ref().ok().cloned())
            .flatten();
        let language = probe.language;
        self.lsp.probes.insert(id, probe);
        if let Some(key) = offer {
            if self.auto_starts_lsp(&key) {
                self.start_lsp(key);
            } else {
                self.offer_lsp(key, language);
            }
        }
        if start {
            self.lsp_start_found(id);
        }
        self.sync_lsp_documents();
        self.request_redraw();
    }

    /// 接受启用提示，文档仍在窗口中时启动所列服务器。
    pub(in crate::app) fn enable_lsp(&mut self, key: ServerKey) {
        let present = self
            .editor
            .documents
            .iter()
            .any(|doc| doc.supports_lsp() && self.lsp.key(doc.id) == Some(&key));
        if present {
            self.start_lsp(key);
        }
    }

    /// 启动指定会话。运行中的会话保持原状，语言服务模块关闭时不启动。
    fn start_lsp(&mut self, key: ServerKey) {
        if !self.lsp_enabled()
            || self
                .lsp
                .servers
                .get(&key)
                .is_some_and(|entry| entry.client.is_some())
        {
            return;
        }
        self.lsp.last_wake += 1;
        let wake = self.lsp.last_wake;
        let proxy = self.link.proxy.clone();
        let shell = self.format.formatter.shell().clone();
        let program = key.program.clone();
        let args = key.args.clone();
        let client = Client::start(
            key.root.clone(),
            move || {
                let mut command = shell.command(&program);
                command.args(args);
                Ok(command)
            },
            move || {
                if let Some(proxy) = &proxy {
                    let _ = proxy.send_event(UserEvent::Lsp(wake));
                }
            },
        );
        let (client, error) = match client {
            Ok(client) => {
                self.lsp.running += 1;
                (Some(client), None)
            }
            Err(error) => (None, Some(error.to_string())),
        };
        self.lsp.servers.insert(
            key,
            Server {
                client,
                wake,
                caps: None,
                documents: HashMap::new(),
                diagnostics: HashMap::new(),
                progress: Vec::new(),
                stopping: false,
                restart: false,
                sample: None,
                error,
                log: Vec::new(),
                requests: HashMap::new(),
            },
        );
        self.lsp_documents_changed();
        self.request_redraw();
    }

    /// 解除文档关联并开始关闭握手。重新启动等旧进程退出后执行。
    pub(super) fn stop_lsp(&mut self, key: &ServerKey, restart: bool) {
        let Some(server) = self.lsp.servers.get_mut(key) else {
            return;
        };
        let Some(client) = server.client.as_ref() else {
            if restart {
                self.start_lsp(key.clone());
            }
            return;
        };
        let mut detached = Vec::with_capacity(server.documents.len());
        for (id, sent) in server.documents.drain() {
            detached.push(id);
            client.did_close(sent.uri);
            if let Some(doc) = self.editor.document_mut(id) {
                doc.detach_lsp();
            }
        }
        server.stopping = true;
        server.restart = restart;
        server.diagnostics.clear();
        for (_, pending) in server.requests.drain() {
            client.cancel(pending.id);
        }
        client.shutdown();
        for id in detached {
            self.forget_lsp_features(id);
        }
        self.request_redraw();
    }

    /// 窗口仍有服务器在运行或进行关闭握手。
    pub(crate) fn lsp_running(&self) -> bool {
        self.lsp.running != 0
    }

    /// 关闭本窗口所有服务器。事件循环继续处理各进程的退出事件。
    pub(crate) fn stop_all_lsp(&mut self) {
        if !self.lsp_running() {
            return;
        }
        let keys: Vec<_> = self
            .lsp
            .servers
            .iter()
            .filter(|(_, server)| server.client.is_some() && (!server.stopping || server.restart))
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            self.stop_lsp(&key, false);
        }
    }

    /// 在读取完成时查找该文档的服务器。
    pub(in crate::app) fn lsp_opened(&mut self, id: DocumentId) {
        if self.link.proxy.is_some() || self.lsp.running != 0 {
            self.probe_lsp(id, false);
        }
    }

    /// 处理文件更名、关闭等结构变化。只在有进程时遍历已打开的文档。
    pub(in crate::app) fn lsp_documents_changed(&mut self) {
        self.lsp
            .probes
            .retain(|id, _| self.editor.index_of(*id).is_some());
        self.lsp
            .pending
            .retain(|id, _| self.editor.index_of(*id).is_some());
        if self.lsp.running == 0 {
            return;
        }
        self.sync_lsp_documents();
        let ids: Vec<_> = self.editor.documents.iter().map(|doc| doc.id).collect();
        for id in ids {
            self.probe_lsp(id, false);
        }
    }

    /// 绘制前同步正在编辑的文档。其余文档在后台读取和批量修改完成时同步。
    pub(in crate::app) fn track_lsp(&mut self) {
        let active = self.editor.active().map(|doc| doc.id);
        let changed = std::mem::replace(&mut self.lsp.active, active) != active;
        let Some(id) = active else { return };
        if changed || self.lsp.running != 0 {
            self.lsp_opened(id);
        }
        if self.lsp.running == 0 {
            return;
        }
        let Some(probe) = self.lsp.probes.get(&id) else {
            return;
        };
        let Ok(key) = &probe.server else { return };
        let Some(server) = self.lsp.servers.get_mut(key) else {
            return;
        };
        if server.caps.is_none() || server.stopping {
            return;
        }
        let Some(client) = &server.client else { return };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if doc.path.as_ref() != Some(&probe.path)
            || doc.highlighter.language().id != probe.language
            || !doc.supports_lsp()
        {
            if let Some(sent) = server.documents.remove(&id) {
                client.did_close(sent.uri.clone());
                server.diagnostics.remove(&sent.uri);
                doc.detach_lsp();
                for (_, pending) in server.requests.extract_if(|_, pending| pending.doc == id) {
                    client.cancel(pending.id);
                }
                self.forget_lsp_features(id);
            }
            return;
        }
        if let Some(sent) = server.documents.get_mut(&id)
            && doc.revision != sent.revision
        {
            send_changes(client, doc, sent);
        } else if !doc.lsp_attached() {
            self.sync_lsp_documents();
        }
    }

    /// 关联同根目录下已读取的文档，解除已关闭、更名或换语言的文档。
    pub(in crate::app) fn sync_lsp_documents(&mut self) {
        if self.lsp.running == 0 {
            return;
        }
        let mut detached = Vec::new();
        let probes = &self.lsp.probes;
        let config = &self.config.lsp_commands;
        let folder = self.editor.root().map(PathBuf::from);
        for (key, server) in &mut self.lsp.servers {
            if server.stopping {
                continue;
            }
            let (Some(client), Some(caps)) = (&server.client, &server.caps) else {
                continue;
            };
            let belongs = |doc: &Document| {
                let Some(probe) = probes.get(&doc.id) else {
                    return false;
                };
                probe.server.as_ref().ok() == Some(key)
                    && doc.path.as_ref() == Some(&probe.path)
                    && doc.highlighter.language().id == probe.language
                    && probe.configured.as_ref() == config.get(probe.language)
                    && probe.folder == folder
                    && doc.supports_lsp()
            };
            let removed: Vec<_> = server
                .documents
                .extract_if(|id, _| !self.editor.document(*id).is_some_and(belongs))
                .collect();
            for (id, sent) in removed {
                detached.push(id);
                for (_, pending) in server.requests.extract_if(|_, pending| pending.doc == id) {
                    client.cancel(pending.id);
                }
                client.did_close(sent.uri.clone());
                server.diagnostics.remove(&sent.uri);
                if let Some(doc) = self.editor.document_mut(id) {
                    doc.detach_lsp();
                }
            }
            for doc in self.editor.documents.iter_mut().filter(|doc| belongs(doc)) {
                if let Some(sent) = server.documents.get_mut(&doc.id)
                    && doc.lsp_attached()
                {
                    if doc.revision != sent.revision {
                        send_changes(client, doc, sent);
                    }
                    continue;
                }
                let Some(path) = &doc.path else { continue };
                let Some(uri) = winc_lsp::file_uri(path) else {
                    continue;
                };
                let language =
                    winc_lsp::language_id(doc.highlighter.language().id, path).to_owned();
                if let Some(text) = doc.attach_lsp(caps.encoding, caps.sync.change) {
                    client.did_open(uri.clone(), language, 1, text);
                    server.documents.insert(
                        doc.id,
                        Sent {
                            uri,
                            version: 1,
                            revision: doc.revision,
                            counts: (0, 0),
                        },
                    );
                }
            }
        }
        for id in detached {
            self.forget_lsp_features(id);
        }
    }

    /// 在保存通知之前同步该文档已捕获的改动。
    pub(in crate::app) fn lsp_saved(&mut self, id: DocumentId) {
        if self.lsp.running == 0 {
            return;
        }
        self.sync_lsp_documents();
        let Some(key) = self
            .lsp
            .probes
            .get(&id)
            .and_then(|p| p.server.as_ref().ok())
        else {
            return;
        };
        let Some(server) = self.lsp.servers.get(key) else {
            return;
        };
        if let (Some(client), Some(sent), Some(doc)) = (
            &server.client,
            server.documents.get(&id),
            self.editor.document(id),
        ) {
            let text = server
                .caps
                .as_ref()
                .and_then(|caps| caps.sync.save)
                .filter(|include| *include)
                .and_then(|_| doc.text().rope().cloned());
            client.did_save(sent.uri.clone(), text);
        }
    }

    /// 成批收取协议事件。文档只采用与当前版本相符的诊断。
    pub(in crate::app) fn poll_lsp(&mut self, wake: Option<u64>) {
        if self.lsp.running == 0 {
            return;
        }
        let mut redraw = false;
        let mut restart = Vec::new();
        let mut sampling = Vec::new();
        let mut responses = Vec::new();
        let mut edits = Vec::new();
        let mut detached = Vec::new();
        // 语言服务模块关闭后，退出的服务器不再保留记录，重新开启时按新的查找结果给出启用提示。
        let enabled = self.lsp_enabled();
        let mut gone = Vec::new();
        let visible: Vec<_> = self
            .editor
            .panes
            .others
            .iter()
            .filter_map(|pane| pane.active)
            .chain(self.editor.active().map(|doc| doc.id))
            .collect();
        for (key, server) in &mut self.lsp.servers {
            // 只确认本次事件对应的唤醒。其他连接已排入队列的唤醒仍由各自的事件处理。
            if wake.is_some_and(|wake| wake != server.wake) {
                continue;
            }
            let Some(client) = &server.client else {
                continue;
            };
            let active = self.editor.active().is_some_and(|doc| {
                self.lsp
                    .probes
                    .get(&doc.id)
                    .is_some_and(|p| p.server.as_ref().ok() == Some(key))
            });
            let mut stopped = false;
            for event in client.drain() {
                match event {
                    Event::Ready(caps) => {
                        server.caps = Some(caps);
                        if let Some(pid) = client.process_id() {
                            let live = std::sync::Arc::new(());
                            sampling.push((key.clone(), pid, std::sync::Arc::downgrade(&live)));
                            server.sample = Some(live);
                        }
                        redraw |= active;
                    }
                    Event::Diagnostics(diagnostics) if !server.stopping => {
                        if let Some((&id, sent)) = server
                            .documents
                            .iter_mut()
                            .find(|(_, s)| s.uri == diagnostics.uri)
                        {
                            if diagnostics
                                .version
                                .is_some_and(|version| version != sent.version)
                            {
                                continue;
                            }
                            if let Some(doc) = self.editor.document_mut(id) {
                                if !doc
                                    .set_lsp_diagnostics(sent.revision, diagnostics.items.clone())
                                {
                                    continue;
                                }
                                sent.counts = counts(&diagnostics);
                                redraw |= visible.contains(&id);
                            }
                        }
                        server
                            .diagnostics
                            .insert(diagnostics.uri.clone(), diagnostics);
                    }
                    Event::Progress(progress) => {
                        let token = progress.token;
                        let i = server.progress.iter().position(|entry| entry.0 == token);
                        match progress.value {
                            ProgressValue::Begin {
                                title, percentage, ..
                            } => {
                                if let Some(i) = i {
                                    server.progress.remove(i);
                                }
                                server.progress.push((token, title, percentage));
                            }
                            ProgressValue::Report { percentage, .. } => {
                                if let Some(i) = i {
                                    let mut entry = server.progress.remove(i);
                                    if percentage.is_some() {
                                        entry.2 = percentage;
                                    }
                                    server.progress.push(entry);
                                }
                            }
                            ProgressValue::End { .. } => {
                                if let Some(i) = i {
                                    server.progress.remove(i);
                                }
                            }
                        }
                        redraw |= active;
                    }
                    Event::Log(log) => {
                        if server.log.len() == LOG_LINES {
                            server.log.remove(0);
                        }
                        server.log.push(log.message);
                    }
                    Event::Stopped { error } => {
                        let stderr = client.stderr();
                        if !stderr.is_empty() {
                            server.log.push(stderr);
                        }
                        server.error = error
                            .or_else(|| (!server.stopping).then(|| t!("lsp-exited").to_owned()));
                        stopped = true;
                    }
                    Event::Response {
                        id,
                        uri,
                        revision,
                        result,
                    } => {
                        if let Some(lane) = server
                            .requests
                            .iter()
                            .find_map(|(&lane, pending)| (pending.id == id).then_some(lane))
                            && let Some(pending) = server.requests.remove(&lane)
                            && !server.stopping
                            && revision == pending.revision
                            && server
                                .documents
                                .get(&pending.doc)
                                .is_some_and(|sent| sent.uri == uri)
                        {
                            responses.push((server.wake, pending, result));
                        }
                    }
                    Event::ApplyEdit { id, edit } if !server.stopping => {
                        edits.push((server.wake, id, edit));
                    }
                    _ => {}
                }
            }
            if stopped {
                self.lsp.running -= 1;
                server.client = None;
                server.sample = None;
                server.caps = None;
                server.diagnostics.clear();
                server.progress.clear();
                server.requests.clear();
                for (id, _) in server.documents.drain() {
                    detached.push(id);
                    if let Some(doc) = self.editor.document_mut(id) {
                        doc.detach_lsp();
                    }
                    redraw |= visible.contains(&id);
                }
                redraw |= active;
                if server.restart {
                    restart.push(key.clone());
                } else if !enabled {
                    gone.push(key.clone());
                }
            }
        }
        for id in detached {
            self.forget_lsp_features(id);
        }
        for key in gone {
            self.lsp.servers.remove(&key);
        }
        for (key, pid, live) in sampling {
            self.sample_lsp(key, pid, live);
        }
        for key in restart {
            self.start_lsp(key);
        }
        self.sync_lsp_documents();
        for (wake, pending, result) in responses {
            self.lsp_response(wake, pending, result);
        }
        for (wake, id, edit) in edits {
            self.apply_lsp_workspace(wake, edit, workspace::AfterEdit::Reply(id));
        }
        if redraw {
            self.request_redraw();
        }
    }
}

/// 保留最近的协议日志条数（条，100）。
///
/// 日志窗口需要保留运行问题的上下文，限制条数避免反复输出时持续堆积。
const LOG_LINES: usize = 100;

/// 统计发布中的错误与警告，供状态栏直接读取。
fn counts(diagnostics: &Diagnostics) -> (usize, usize) {
    diagnostics
        .items
        .iter()
        .fold((0, 0), |(errors, warnings), item| match item.severity {
            Some(winc_lsp::Severity::Error) => (errors + 1, warnings),
            Some(winc_lsp::Severity::Warning) => (errors, warnings + 1),
            _ => (errors, warnings),
        })
}

/// 发送一组编辑，并记住与协议版本对应的编辑器版本。
fn send_changes(client: &Client, doc: &mut Document, sent: &mut Sent) {
    if let Some(changes) = doc.drain_lsp_changes() {
        if matches!(&changes, winc_lsp::DocumentChanges::Full(_))
            && sent.counts != (0, 0)
            && doc.lsp_diagnostics(0..usize::MAX).next().is_none()
        {
            sent.counts = (0, 0);
        }
        sent.version = sent.version.saturating_add(1);
        client.did_change(sent.uri.clone(), sent.version, changes);
    }
    sent.revision = doc.revision;
}

/// 返回用户主目录 `home` 的各种写法：原样的，以及解析符号链接后不同于它的真实路径。
///
/// 文档路径可能沿用符号链接的写法，也可能是真实路径，两种都要能识别为主目录。会访问磁盘，
/// 应在后台线程调用。
fn home_spellings(home: Option<PathBuf>) -> Vec<PathBuf> {
    let Some(home) = home else {
        return Vec::new();
    };
    let real = winc_config::files::canonicalize(&home).ok();
    let real = real.filter(|real| *real != home);
    std::iter::once(home).chain(real).collect()
}

/// 需要回到界面线程处理的语言服务器后台结果。
#[derive(Debug)]
pub enum Background {
    /// 文档的服务器查找结果。
    Probe(Probe),
    /// 启用提示的数据。
    Offer(ServerKey, Option<u64>),
    /// 一次运行当前测得的峰值。
    Peak(ServerKey, u64),
    /// 设置页的可执行文件查找结果。
    Installed(Vec<(crate::layout::Setting, bool)>),
    /// 后台读取完毕的工作区编辑。
    Workspace(workspace::WorkspaceResult),
    /// 已从协议列换算为字符列的语义标记。
    Semantic(semantic::SemanticResult),
}

#[cfg(all(test, unix))]
mod tests;
