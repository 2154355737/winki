//! 标准输入输出的帧格式与服务器进程的管道。

use std::io::{self, BufRead, Read, Write};
use std::process::{Child, Command, Stdio};

/// 接收的单帧消息头上限（8 KiB）。
///
/// 常见报头只包含长度和类型。留出附加字段的空间，同时限制缺失结束空行时读取的数据量。
const MAX_HEADER: u64 = 8 << 10;
/// 接收的单帧正文上限（64 MiB）。
///
/// 诊断与补全可能一次返回许多条目。限制缓冲区的开销，同时允许接收较大的正常响应。
const MAX_MESSAGE: usize = 64 << 20;

/// 读取一帧，在 `body` 中写入按 `Content-Length` 定界的正文。帧前遇到文件结束时返回 `false`。
///
/// # Errors
///
/// 读取失败、报头无效、正文超出上限或帧未读完时返回错误。
pub(crate) fn read(reader: &mut impl BufRead, body: &mut Vec<u8>) -> io::Result<bool> {
    let mut header = Vec::new();
    let mut reader = reader.take(MAX_HEADER);
    let mut length = None;
    loop {
        header.clear();
        if reader.read_until(b'\n', &mut header)? == 0 {
            if reader.limit() == MAX_HEADER {
                return Ok(false);
            }
            return Err(invalid("Incomplete language server header"));
        }
        if header == b"\r\n" {
            break;
        }
        let header = std::str::from_utf8(&header)
            .ok()
            .filter(|line| line.is_ascii())
            .and_then(|line| line.strip_suffix("\r\n"))
            .and_then(|line| line.split_once(':'))
            .ok_or_else(|| invalid("Invalid language server header"))?;
        if header.0.eq_ignore_ascii_case("Content-Length") {
            let number = header.1.trim();
            if length.is_some() || !number.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid("Invalid Content-Length"));
            }
            length = number.parse::<usize>().ok();
            if length.is_none_or(|n| n > MAX_MESSAGE) {
                return Err(invalid("Invalid Content-Length"));
            }
        }
    }
    let length = length.ok_or_else(|| invalid("Missing Content-Length"))?;
    body.resize(length, 0);
    reader.into_inner().read_exact(body)?;
    Ok(true)
}

/// 构造报头数据无效时的读取错误。
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// 按 UTF-8 字节数写入帧头和正文，然后刷新写入缓冲区。
///
/// # Errors
///
/// 写入或刷新失败时返回管道错误。
pub(crate) fn write(writer: &mut impl Write, body: &str) -> io::Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(body.as_bytes())?;
    writer.flush()
}

/// 服务器子进程，释放时负责终止并回收尚未退出的进程。
pub(crate) struct Process(
    /// 可取出管道或检查退出状态的子进程句柄。
    pub Child,
);

impl Process {
    /// 启动服务器，将标准输入、标准输出和标准错误接至管道。Unix 上为服务器建立独立进程组。
    ///
    /// # Errors
    ///
    /// 进程无法启动或无法创建管道时返回错误。
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(Self)
    }

    /// 请求终止服务器，Unix 上同时通知服务器所在的进程组。
    #[allow(unsafe_code, reason = "按进程组终止服务器及其子进程")]
    pub fn kill(&mut self) {
        #[cfg(unix)]
        if let Ok(pid) = libc::pid_t::try_from(self.0.id()) {
            // SAFETY: 子进程在独立进程组中，负的进程号指定该组。
            unsafe { libc::kill(-pid, libc::SIGKILL) };
        }
        let _ = self.0.kill();
    }
}

impl Drop for Process {
    /// 关闭仍在运行的服务器并等待其退出，以回收进程。
    fn drop(&mut self) {
        if !self.0.try_wait().is_ok_and(|status| status.is_some()) {
            self.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg(test)]
mod tests;
