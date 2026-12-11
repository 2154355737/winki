//! 工作树按项目存放，创建与 Git 调用都不在界面线程进行。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use winc_editor::git::Git;
use winc_i18n::t;

use crate::app::{App, UserEvent, git};

use super::Control;

fn storage(root: &Path) -> Option<PathBuf> {
    let config = winc_config::config_path()?;
    let digest = Sha256::digest(root.as_os_str().as_encoded_bytes());
    Some(
        config
            .parent()?
            .join("agent-worktrees")
            .join(format!("{digest:x}")),
    )
}

fn create(git: &Git, root: &Path, storage: &Path) -> Result<PathBuf, String> {
    if !git
        .operate(root, &["rev-parse", "--show-prefix"])?
        .trim()
        .is_empty()
    {
        return Err(t!("agent-worktree-repository-root").to_owned());
    }
    if storage.starts_with(root) {
        return Err(t!("agent-worktree-outside-project").to_owned());
    }
    std::fs::create_dir_all(storage).map_err(|error| error.to_string())?;
    let real_root = root.canonicalize().map_err(|error| error.to_string())?;
    let real_storage = storage.canonicalize().map_err(|error| error.to_string())?;
    if real_storage.starts_with(real_root) {
        return Err(t!("agent-worktree-outside-project").to_owned());
    }
    let path = tempfile::Builder::new()
        .prefix("chat-")
        .tempdir_in(storage)
        .map_err(|error| error.to_string())?
        .keep();
    let args = [
        OsStr::new("worktree"),
        OsStr::new("add"),
        OsStr::new("--detach"),
        OsStr::new("--"),
        path.as_os_str(),
        OsStr::new("HEAD"),
    ];
    if let Err(error) = git.operate(root, &args) {
        // Do not remove any files or Git metadata left by the operation.
        let _ = std::fs::remove_dir(&path);
        return Err(error);
    }
    Ok(path)
}

pub(super) fn known(root: &Path) -> Vec<PathBuf> {
    storage(root)
        .and_then(|base| std::fs::read_dir(base).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| path.join(".git").is_file())
        .collect()
}

impl App {
    pub(super) fn new_agent_worktree_chat(&mut self) {
        self.new_agent_chat();
        self.agent.chat.worktree_requested = true;
        self.focus_agent(Control::Input);
        self.request_redraw();
    }

    pub(super) fn create_agent_worktree(&mut self, tab: u64) {
        let Some(project) = self.agent.root.clone() else {
            return;
        };
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let epoch = self.agent.project_epoch;
        let shell = self.format.formatter.shell().clone();
        let tool = self.git.tool.clone();
        let program = self.config.git_path.clone();
        self.agent.chat.worktree_prompt = Some(self.agent.chat.prompt_text());
        winc_editor::background::spawn_blocking(move || {
            let result = (|| {
                let storage =
                    storage(&project).ok_or_else(|| t!("agent-worktree-storage").to_owned())?;
                let git = tool
                    .resolve(&shell, program.as_deref())
                    .map_err(|error| git::unusable(&error))?;
                create(&git, &project, &storage)
            })();
            let _ = proxy.send_event(UserEvent::AgentWorktreeReady(epoch, tab, result));
        });
        self.request_redraw();
    }

    pub(in crate::app) fn agent_worktree_ready(
        &mut self,
        epoch: u64,
        tab: u64,
        result: Result<PathBuf, String>,
    ) {
        if self.agent.project_epoch != epoch || self.agent.root.as_deref() != self.agent_root() {
            return;
        }
        let Some(chat) = self.agent.chat_at_mut(tab) else {
            return;
        };
        let Some(prompt) = chat.worktree_prompt.take() else {
            return;
        };
        match result {
            Ok(path) => {
                chat.worktree = Some(path.clone());
                self.agent.sessions.track_worktree(path);
                if self.git_enabled() {
                    self.git_refresh();
                }
                self.submit_agent_chat(tab, prompt);
            }
            Err(error) => {
                self.notify_agent_error(t!("agent-worktree-create-failed", error = error.as_str()))
            }
        }
        self.request_redraw();
    }

    pub(crate) fn agent_worktree_path(&self, tab: u64) -> Option<&Path> {
        self.agent.chat_at(tab)?.worktree.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_worktrees_start_at_head_and_do_not_touch_project_files() {
        let Ok(git) = Git::find(&winc_editor::shell::Shell::default()) else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        git.operate(&root, &["init"]).unwrap();
        std::fs::write(root.join("shared.txt"), "committed").unwrap();
        git.operate(&root, &["add", "shared.txt"]).unwrap();
        git.operate(
            &root,
            &[
                "-c",
                "user.name=Winc",
                "-c",
                "user.email=winc@example.invalid",
                "commit",
                "-m",
                "fixture",
            ],
        )
        .unwrap();
        std::fs::write(root.join("shared.txt"), "local unsaved in Git").unwrap();
        let storage = tmp.path().join("worktrees");
        let a = create(&git, &root, &storage).unwrap();
        let b = create(&git, &root, &storage).unwrap();
        assert_ne!(a, b);
        assert_eq!(
            std::fs::read_to_string(a.join("shared.txt")).unwrap(),
            "committed"
        );
        std::fs::write(a.join("shared.txt"), "only A").unwrap();
        std::fs::write(b.join("shared.txt"), "only B").unwrap();
        assert_eq!(
            std::fs::read_to_string(a.join("shared.txt")).unwrap(),
            "only A"
        );
        assert_eq!(
            std::fs::read_to_string(b.join("shared.txt")).unwrap(),
            "only B"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("shared.txt")).unwrap(),
            "local unsaved in Git"
        );
    }
}
