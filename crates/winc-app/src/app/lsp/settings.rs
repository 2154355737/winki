//! 设置中的服务器清单，按格式化工具使用的环境查找命令。

use crate::layout::Setting;

use super::*;

impl App {
    /// 列出内置服务器和配置覆盖的命令，后台检查它们是否安装。
    pub(in crate::app) fn refresh_lsp_settings(&mut self) {
        self.lsp.installed.clear();
        let commands: Vec<_> = self
            .config
            .lsp_commands
            .iter()
            .filter_map(|(id, command)| Some((winc_syntax::by_id(id)?.id, command.clone())))
            .collect();
        self.settings.listed.lsp = commands.iter().map(|&(id, _)| id).collect();
        let shell = self.format.formatter.shell().clone();
        let root = self
            .editor
            .root()
            .filter(|dir| !winc_backend::is_remote(dir))
            .map(PathBuf::from);
        let work = move || {
            let root = root.or_else(|| std::env::current_dir().ok());
            let mut rows: Vec<_> = winc_lsp::SERVERS
                .iter()
                .enumerate()
                .map(|(i, server)| (Setting::LspServer(i), shell.find(server.name).is_some()))
                .collect();
            rows.extend(commands.into_iter().map(|(id, command)| {
                let found = root
                    .as_ref()
                    .is_some_and(|root| shell.lsp_command(id, root, Some(&command)).is_ok());
                (Setting::LspCommand(id), found)
            }));
            Background::Installed(rows)
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn(move || {
                let _ = proxy.send_event(UserEvent::LspTask(Box::new(work())));
            });
        } else {
            self.lsp_task(work());
        }
    }

    /// 返回内置或自定义命令的查找状态。
    pub(crate) fn lsp_setting_status(&self, setting: Setting) -> String {
        let status = match self
            .lsp
            .installed
            .iter()
            .find(|row| row.0 == setting)
            .map(|row| row.1)
        {
            Some(true) => t!("lsp-installed"),
            Some(false) => t!("lsp-not-installed"),
            None => t!("lsp-searching"),
        };
        let command = match setting {
            Setting::LspCommand(language) => self.config.lsp_commands.get(language),
            _ => None,
        };
        command.map_or_else(
            || status.to_owned(),
            |command| {
                t!(
                    "lsp-command-status",
                    command = command.as_str(),
                    status = status
                )
            },
        )
    }
}
