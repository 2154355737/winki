//! 写入仓库本地的忽略规则。

use std::io::ErrorKind;

use winc_backend::fs::{self, SaveOptions};
use winc_i18n::t;

use super::*;

impl Git {
    /// 将一行忽略规则加入仓库的 `info/exclude`。附属工作树使用同一份文件。
    ///
    /// # Errors
    ///
    /// 仓库未受信任、规则无法表示为一行、Git 未能解析路径或文件操作失败时返回原因。
    pub fn add_to_exclude(&self, root: &Path, rule: &str) -> Result<(), String> {
        self.require_trust(root)?;
        if rule.is_empty() || rule.contains(['\r', '\n']) {
            return Err(t!("git-ignore-invalid-pattern").to_owned());
        }
        let mut command = self.command(root);
        command.args(["rev-parse", "--git-path", "info/exclude"]);
        let out = self.run(&mut command, STATUS_TIMEOUT, &Cancel::default())?;
        let path = String::from_utf8(out).map_err(|e| e.utf8_error().to_string())?;
        let path = path.trim_end_matches(['\r', '\n']);
        if path.is_empty() {
            return Err(t!("git-not-a-repository").to_owned());
        }
        let file = crate::host::resolve(root, path);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // 同一仓库可在几个窗口或工作树中打开，读取并写回规则期间锁住这份共用文件。
        let lock = file.with_extension("lock");
        fs::create_new(&lock, b"").map_err(|e| format!("{}: {e}", lock.display()))?;
        let written = write_rule(&file, rule.as_bytes());
        let unlocked = fs::remove_file(&lock).map_err(|e| format!("{}: {e}", lock.display()));
        written.and(unlocked)
    }
}

/// 保留原文件的字节及换行方式，只添加缺少的规则。
fn write_rule(file: &Path, rule: &[u8]) -> Result<(), String> {
    let mut content = match fs::read(file) {
        Ok(content) => content,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    if content
        .split(|&b| b == b'\n')
        .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == rule)
    {
        return Ok(());
    }
    let newline = if content.windows(2).any(|pair| pair == b"\r\n") {
        b"\r\n".as_slice()
    } else {
        b"\n".as_slice()
    };
    if !content.is_empty() && !content.ends_with(b"\n") {
        content.extend_from_slice(newline);
    }
    content.extend_from_slice(rule);
    content.extend_from_slice(newline);
    fs::save(file, &SaveOptions::default(), |out| out.write_all(&content))
        .map(|_| ())
        .map_err(|e| e.to_string())
}
