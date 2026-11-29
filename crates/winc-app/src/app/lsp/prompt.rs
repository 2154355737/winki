//! 启用提示与常驻内存估算。目录扫描和进程采样均在后台执行。

use std::sync::Weak;
use std::time::Duration;

use crate::app::{NoticeAction, NoticeKind};

use super::*;

/// 估算时最多遍历的目录项数（项，12 000）。
///
/// 足以覆盖常见项目的文件数量。遇到大型工作区时采用收集到的样本，以限制提示前的读取时间。
const ESTIMATE_ENTRIES: usize = 12_000;

/// 常驻内存的采样间隔（3 秒）。
///
/// 服务器的索引阶段通常持续数秒以上，定期采样可记录开销，也避免频繁查询系统进程表。
const SAMPLE_INTERVAL: Duration = Duration::from_secs(3);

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
    /// 分发查找、估算及采样的结果。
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
            Background::Offer(key, estimate) => self.post_lsp_offer(key, estimate),
            Background::Peak(key, bytes) => {
                let record = key.record();
                if self.state.lsp_memory.get(&record) != Some(&bytes) {
                    self.update_state(move |state| {
                        state.lsp_memory.insert(record, bytes);
                    });
                }
            }
        }
    }

    /// 为尚未询问过的工作区安排一次启用提示。
    pub(super) fn offer_lsp(&mut self, key: ServerKey, language: &'static str) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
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
        if let Some(&bytes) = self.state.lsp_memory.get(&record) {
            self.post_lsp_offer(key, Some(bytes));
        } else {
            winc_editor::background::spawn(move || {
                let bytes = estimate(&key, language);
                let _ =
                    proxy.send_event(UserEvent::LspTask(Box::new(Background::Offer(key, bytes))));
            });
        }
    }

    /// 语言服务模块开启、设置为自动启用且本项目未选择不再询问时，找到服务器后直接启动。
    pub(super) fn auto_starts_lsp(&self, key: &ServerKey) -> bool {
        self.lsp_enabled()
            && self.config.lsp_auto_start == Some(true)
            && !self.state.lsp_ignored.contains(&key.root)
    }

    /// 开关语言服务模块后更新本窗口。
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
        let language = probe.language;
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
        if let Some(&bytes) = self.state.lsp_memory.get(&key.record()) {
            self.post_lsp_offer(key, Some(bytes));
        } else if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn(move || {
                let bytes = estimate(&key, language);
                let _ =
                    proxy.send_event(UserEvent::LspTask(Box::new(Background::Offer(key, bytes))));
            });
        } else {
            let bytes = estimate(&key, language);
            self.post_lsp_offer(key, bytes);
        }
        true
    }

    /// 使用提示栈的计时和淡出，给出启用服务器的选择。
    pub(super) fn post_lsp_offer(&mut self, key: ServerKey, bytes: Option<u64>) {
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
        if let Some(bytes) = bytes {
            text.push('\n');
            text.push_str(&memory_label(bytes));
        }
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

    /// 在独立线程采样进程。会话结束后停止，只在峰值提高时回传。
    pub(super) fn sample_lsp(&self, key: ServerKey, pid: u32, live: Weak<()>) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        winc_editor::background::spawn_blocking(move || {
            let mut peak = 0;
            while live.strong_count() != 0 {
                if let Some(bytes) = resident(pid).filter(|&bytes| bytes > peak) {
                    peak = bytes;
                    if proxy
                        .send_event(UserEvent::LspTask(Box::new(Background::Peak(
                            key.clone(),
                            peak,
                        ))))
                        .is_err()
                    {
                        break;
                    }
                }
                std::thread::sleep(SAMPLE_INTERVAL);
            }
        });
    }
}

/// 使用与工作区搜索相同的忽略规则，从源码文件数和总字节数估算内存。
fn estimate(key: &ServerKey, language: &str) -> Option<u64> {
    let name = key.name();
    let built_in = winc_lsp::SERVERS.iter().find(|server| server.name == name);
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in winc_search::walker(&key.root)
        .build()
        .take(ESTIMATE_ENTRIES)
        .flatten()
    {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Some(file) = entry.file_name().to_str() else {
            continue;
        };
        let id = winc_syntax::detect(file).id;
        if id != language && !built_in.is_some_and(|server| server.languages.contains(&id)) {
            continue;
        }
        if let Ok(metadata) = entry.metadata() {
            files += 1;
            bytes = bytes.saturating_add(metadata.len());
        }
    }
    if files == 0 {
        return None;
    }
    // 词法数据、语法树和符号索引按源码字节数增长，每份文件还有固定的索引开销。
    let (base, weight) = match name.as_str() {
        "rust-analyzer" => (220, 36),
        "clangd" => (90, 24),
        "typescript-language-server" => (130, 20),
        "basedpyright-langserver" | "pyright-langserver" => (100, 18),
        _ => (50, 12),
    };
    Some((base << 20) + bytes.saturating_mul(weight).min(8 << 30) + files * 4096)
}

/// 将估算值舍入为易读的兆字节或吉字节。
fn memory_label(bytes: u64) -> String {
    let mib = bytes as f64 / (1u64 << 20) as f64;
    if mib >= 1024.0 {
        t!("lsp-memory-gb", size = format!("{:.1}", mib / 1024.0))
    } else {
        t!("lsp-memory-mb", size = (mib / 10.0).ceil() as u64 * 10)
    }
}

/// 通过系统进程查询读取常驻内存的字节数。
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "查询服务器进程的常驻内存")]
fn resident(pid: u32) -> Option<u64> {
    // SAFETY: 结构仅由整数和固定数组组成，全零有效，缓冲区可由系统填写。
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    // SAFETY: 指针指向正确大小的结构，系统调用仅在调用期间使用它。
    let ok = unsafe {
        libc::proc_pid_rusage(
            i32::try_from(pid).ok()?,
            libc::RUSAGE_INFO_V2,
            (&raw mut info).cast(),
        )
    };
    (ok == 0).then_some(info.ri_resident_size)
}

/// 从进程状态中的常驻内存字段换算字节数。
#[cfg(target_os = "linux")]
fn resident(pid: u32) -> Option<u64> {
    let status =
        winc_backend::fs::read(std::path::Path::new(&format!("/proc/{pid}/status"))).ok()?;
    let status = std::str::from_utf8(&status).ok()?;
    let kib = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    kib.checked_mul(1024)
}

/// 使用进程查询句柄取得工作集大小。
#[cfg(windows)]
#[allow(unsafe_code, reason = "查询服务器进程的工作集")]
fn resident(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: 请求查询权限，返回的句柄在本函数内关闭。
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: 计数器仅包含整数，全零有效。
    let mut info: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    info.cb = std::mem::size_of_val(&info) as u32;
    // SAFETY: 句柄尚未关闭，缓冲区与其声明大小一致。
    let ok = unsafe { K32GetProcessMemoryInfo(handle, &mut info, info.cb) };
    // SAFETY: 只关闭本函数打开的句柄。
    unsafe { CloseHandle(handle) };
    (ok != 0).then_some(info.WorkingSetSize as u64)
}

/// 没有进程采样接口时，只使用源码估算。
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn resident(_pid: u32) -> Option<u64> {
    None
}
