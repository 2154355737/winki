//! 行尾追溯的历史差异，以提交时的文件名和行号定位。

use super::*;

/// 单份悬停差异缓存的字节上限。
const MAX_PATCH: usize = 512 * 1024;
/// 一次最多显示的差异行数。
const PREVIEW_LINES: usize = 8;

/// 一个历史文件的统一差异。
pub struct BlamePatch(String);

/// 有行数限制的差异块预览。
pub struct BlamePreview<'a> {
    /// 带统一差异标记的行。
    pub lines: Vec<&'a str>,
    /// 块内还有未显示的行。
    pub truncated: bool,
    /// 块内包含被替换的旧行。
    pub modified: bool,
}

impl BlamePatch {
    /// 返回包含提交时第 line 行（从 1 起）的差异块，只保留该行附近的内容。
    pub fn preview(&self, line: u32) -> Option<BlamePreview<'_>> {
        let mut patch = self.0.split('\n').peekable();
        while let Some(header) = patch.next() {
            let Some(range) = header
                .strip_prefix("@@ ")
                .and_then(|h| h.split_whitespace().nth(1))
            else {
                continue;
            };
            let Some(range) = range.strip_prefix('+') else {
                continue;
            };
            let (start, count) = range.split_once(',').unwrap_or((range, "1"));
            let (Ok(start), Ok(count)) = (start.parse::<u32>(), count.parse::<u32>()) else {
                continue;
            };
            if !(start..start.saturating_add(count)).contains(&line) {
                continue;
            }
            let mut before = std::collections::VecDeque::with_capacity(PREVIEW_LINES);
            let mut after = Vec::with_capacity(PREVIEW_LINES);
            let (mut new_line, mut total, mut modified, mut found) = (start, 0, false, false);
            for raw in patch.by_ref() {
                let text = raw.strip_suffix('\r').unwrap_or(raw);
                match text.as_bytes().first() {
                    Some(b'\\') => continue,
                    Some(b' ' | b'+' | b'-') => {}
                    _ => break,
                }
                let removed = text.starts_with('-');
                modified |= removed;
                total += 1;
                if !found && !removed && new_line == line {
                    found = true;
                }
                if found {
                    if after.len() < PREVIEW_LINES {
                        after.push(text);
                    }
                } else {
                    if before.len() == PREVIEW_LINES - 1 {
                        before.pop_front();
                    }
                    before.push_back(text);
                }
                new_line += u32::from(!removed);
            }
            if !found {
                return None;
            }
            let keep_after = after
                .len()
                .min(PREVIEW_LINES - before.len().min(PREVIEW_LINES / 2));
            let keep_before = before.len().min(PREVIEW_LINES - keep_after);
            let lines = before
                .into_iter()
                .rev()
                .take(keep_before)
                .collect::<Vec<_>>();
            let lines = lines
                .into_iter()
                .rev()
                .chain(after.into_iter().take(keep_after))
                .collect();
            return Some(BlamePreview {
                lines,
                truncated: total > PREVIEW_LINES,
                modified,
            });
        }
        None
    }
}

impl Git {
    /// 读取逐行追溯指向的历史文件差异。比较改名前后的两个文件版本，根提交直接读取提交差异。
    ///
    /// # Errors
    ///
    /// Git 无法读取该版本、超时或被取消时返回说明。
    pub fn blame_patch(
        &self,
        root: &Path,
        oid: &str,
        file: &BlameFile,
        cancel: &Cancel,
    ) -> Result<Option<BlamePatch>, String> {
        let mut command = self.command(root);
        let path = slash_path(root, &root.join(&file.path))?;
        let options = [
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--word-diff=none",
            "--no-relative",
            "--ignore-submodules=all",
            "--unified=2",
            "--inter-hunk-context=0",
            "--output-indicator-new=+",
            "--output-indicator-old=-",
            "--output-indicator-context= ",
        ];
        if let Some((parent, from)) = &file.previous {
            let from = slash_path(root, &root.join(from))?;
            command
                .args(["diff"])
                .args(options)
                .arg("--end-of-options")
                .arg(joined_arg(&[OsStr::new(parent), OsStr::new(":"), &from]))
                .arg(joined_arg(&[OsStr::new(oid), OsStr::new(":"), &path]))
                .arg("--");
        } else {
            command
                .args([
                    "--literal-pathspecs",
                    "show",
                    "--format=",
                    "--root",
                    "--first-parent",
                    "-m",
                ])
                .args(options)
                .args(["--end-of-options", oid, "--"])
                .arg(path);
        }
        let bytes = self.run(&mut command, SHOW_TIMEOUT, cancel)?;
        Ok((bytes.len() <= MAX_PATCH)
            .then(|| BlamePatch(String::from_utf8_lossy(&bytes).into_owned())))
    }
}
