//! 语言服务器的状态文案、菜单和按文件分组的问题列表。

use winc_core::Lines;
use winc_lsp::{Position, PositionEncoding, Severity};

use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel, MenuTarget};

use super::*;

/// 问题菜单最多列出的诊断数（条，200）。
///
/// 菜单每帧为各项生成标签。两行的问题项高 40 逻辑像素，1600 逻辑像素高的窗口约可同时显示
/// 40 项；上限取其 5 倍，滚动浏览仍然足够，同时使每帧的开销有界。
const MENU_PROBLEMS: usize = 200;

/// 打开问题菜单时保存的一条诊断位置。
pub(super) struct Problem {
    /// 本机文件路径。
    path: PathBuf,
    /// 协议位置。
    position: Position,
    /// 当前文档中的字符偏移，文档未打开时为空。
    offset: Option<usize>,
    /// 字符偏移所对应的文档版本。
    revision: Option<u64>,
    /// 服务器协商的位置编码。
    encoding: PositionEncoding,
    /// 诊断说明。
    message: String,
    /// 诊断级别；条数超过上限时先舍去级别低的。
    severity: Option<Severity>,
}

impl App {
    /// 语言服务器模块开启，并且有适用于该语言的内置命令或配置覆盖。
    fn lsp_language(&self, doc: &Document) -> bool {
        let language = doc.highlighter.language().id;
        self.lsp_enabled()
            && (self.config.lsp_commands.contains_key(language)
                || winc_lsp::servers_for(language).next().is_some())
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
        // 无事件循环时不自动查找服务器，仅在已有查找记录或正在查找时显示状态项。
        if self.link.proxy.is_none()
            && !self.lsp.pending.contains_key(&doc.id)
            && !self.lsp.probes.contains_key(&doc.id)
        {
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
                    server = name,
                    title = title.as_str(),
                    percent = *percent
                )
            } else {
                t!("lsp-progress", server = name, title = title.as_str())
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
            Some(Err(error)) => Some(error.clone()),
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
                MenuEntry::Item(MenuCommand::LspProblems, self.lsp.running > 0),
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
                || t!("cmd-lsp-start").to_owned(),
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
            MenuCommand::LspProblems => self.open_lsp_problems(),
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
            Some(Ok(key)) => {
                let key = key.clone();
                self.approve_lsp(&key);
                self.start_lsp(key);
            }
            Some(Err(error)) => self.notify(crate::app::NoticeKind::Error, error.clone()),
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

    /// 固定诊断条目并打开问题菜单，菜单结构和行样式与编译问题一致。
    fn open_lsp_problems(&mut self) {
        let mut problems = Vec::new();
        for server in self.lsp.servers.values() {
            let Some(caps) = &server.caps else { continue };
            if server.stopping {
                continue;
            }
            for diagnostics in server.diagnostics.values() {
                // 已打开的文档按发送时的 URI 对应，不比较还原出的路径：路径的写法（符号链接、
                // Windows 的 `\\?\` 前缀）可能与文档记录的不同。
                let open = (server.documents.iter())
                    .find(|(_, sent)| sent.uri == diagnostics.uri)
                    .and_then(|(&id, _)| self.editor.document(id))
                    .filter(|doc| doc.lsp_attached());
                if let Some((doc, path)) = open.and_then(|doc| Some((doc, doc.path.clone()?))) {
                    for (range, item) in doc.lsp_diagnostics(0..usize::MAX) {
                        problems.push(Problem {
                            path: path.clone(),
                            position: doc
                                .text()
                                .rope()
                                .and_then(|text| caps.encoding.position(text, range.start))
                                .unwrap_or(item.range.start),
                            offset: Some(range.start),
                            revision: Some(doc.revision),
                            encoding: caps.encoding,
                            message: item.message.clone(),
                            severity: item.severity,
                        });
                    }
                } else {
                    let Some(path) = winc_lsp::file_path(&diagnostics.uri)
                        .filter(|path| !winc_backend::is_remote(path))
                    else {
                        continue;
                    };
                    for item in &diagnostics.items {
                        problems.push(Problem {
                            path: path.clone(),
                            position: item.range.start,
                            offset: None,
                            revision: None,
                            encoding: caps.encoding,
                            message: item.message.clone(),
                            severity: item.severity,
                        });
                    }
                }
            }
        }
        if problems.len() > MENU_PROBLEMS {
            problems.sort_by_key(|problem| rank(problem.severity));
        }
        self.lsp.problems_hidden = problems.len().saturating_sub(MENU_PROBLEMS);
        problems.truncate(MENU_PROBLEMS);
        problems
            .sort_by(|a, b| (&a.path, a.offset, a.position).cmp(&(&b.path, b.offset, b.position)));
        self.lsp.problems = problems;
        if self.lsp.problems.is_empty() {
            self.flash(t!("lsp-no-problems"));
            return;
        }
        let at = self
            .hits
            .status
            .iter()
            .find(|(_, item)| *item == crate::app::StatusItem::Lsp)
            .map_or(
                (self.layout.editor.right(), self.layout.editor.bottom()),
                |(rect, _)| (rect.right(), rect.y),
            );
        self.open_context_menu(MenuTarget::LspProblems, at);
    }

    /// 在同一菜单中按文件列出诊断。每组第一行是文件名，各诊断可直接点击。
    pub(in crate::app) fn lsp_problem_menu(&self) -> Vec<MenuEntry> {
        let mut menu = Vec::new();
        let mut index = 0;
        for group in self.lsp.problems.chunk_by(|a, b| a.path == b.path) {
            if index != 0 {
                menu.push(MenuEntry::Separator);
            }
            menu.push(MenuEntry::Item(MenuCommand::LspProblemFile(index), false));
            menu.extend(
                (index..index + group.len())
                    .map(|i| MenuEntry::Item(MenuCommand::LspProblem(i), true)),
            );
            index += group.len();
        }
        if self.lsp.problems_hidden > 0 {
            menu.push(MenuEntry::Separator);
            menu.push(MenuEntry::Item(MenuCommand::LspProblemsHidden, false));
        }
        menu
    }

    /// 返回问题菜单末尾说明未列出条数的文字。
    pub(in crate::app) fn lsp_problems_hidden_label(&self) -> MenuLabel {
        MenuLabel::plain(&t!("lsp-problems-hidden", count = self.lsp.problems_hidden))
    }

    /// 返回一组诊断所属的文件名和路径。
    pub(in crate::app) fn lsp_problem_file(&self, i: usize) -> MenuLabel {
        self.lsp.problems.get(i).map_or_else(
            || MenuLabel::plain(""),
            |problem| {
                MenuLabel::plain(&winc_editor::display_path(
                    &problem.path,
                    self.editor.root(),
                ))
            },
        )
    }

    /// 返回问题的说明和行号，沿用编译问题的两行标签。
    pub(in crate::app) fn lsp_problem_label(&self, i: usize) -> MenuLabel {
        let Some(problem) = self.lsp.problems.get(i) else {
            return MenuLabel::plain("");
        };
        MenuLabel {
            title: problem.message.clone(),
            subtitle: Some(t!("lsp-problem-line", line = problem.position.line + 1)),
            tooltip: None,
        }
    }

    /// 打开问题所在的源码并定位到对应的字符。
    pub(in crate::app) fn show_lsp_problem(&mut self, i: usize) {
        let Some(problem) = self.lsp.problems.get(i) else {
            return;
        };
        let path = problem.path.clone();
        let (position, encoding, offset, revision) = (
            problem.position,
            problem.encoding,
            problem.offset,
            problem.revision,
        );
        self.open_path_then(&path, move |app| {
            let Some(doc) = app.editor.active() else {
                return;
            };
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let offset = offset
                .filter(|_| revision == Some(doc.revision))
                .or_else(|| encoding.offset(rope, position));
            if let Some(offset) = offset {
                let line = rope.line_of(offset);
                app.jump_to(line, offset - rope.line_start(line), 0);
            }
        });
    }
}

/// 返回诊断级别的先后：错误在前，提示在后。未标明级别的按错误处理，与协议对客户端的建议一致。
fn rank(severity: Option<Severity>) -> u8 {
    match severity {
        None | Some(Severity::Error) => 0,
        Some(Severity::Warning) => 1,
        Some(Severity::Information) => 2,
        Some(Severity::Hint) => 3,
    }
}

#[cfg(test)]
mod tests {
    use winc_config::Config;
    use winc_editor::Editor;

    use super::*;

    /// 无事件循环时打开受支持的源码文件不自动显示语言服务器状态项。
    #[test]
    fn headless_app_omits_lsp_status_until_probed() {
        let dir = std::env::temp_dir().join(format!("winc-lsp-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.rs");
        std::fs::write(&file, "fn main() {}\n").unwrap();

        let mut app = App::for_test(Editor::default(), Config::default());
        app.open_path(&file);
        assert_eq!(app.lsp_status(), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
