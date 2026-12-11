//! Codex App Server 的 stdio 传输。查找程序、管道读写和退出等待均在后台进行。

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use winc_config::Json;
use winc_editor::shell::Shell;

use crate::app::UserEvent;
use crate::winc::WindowProxy;

/// 每条消息的最大字节数；超出即关闭连接，不将不完整的 JSON 交给界面。
const MAX_LINE: u64 = 8 << 20;

pub(super) fn start(
    shell: Shell,
    path: Option<String>,
    proxy: WindowProxy,
    generation: u64,
) -> Sender<Json> {
    let (tx, rx) = mpsc::channel::<Json>();
    std::thread::spawn(move || {
        let mut child = match start_child(&shell, path.as_deref()) {
            Ok(child) => child,
            Err(error) => {
                let _ = proxy.send_event(UserEvent::AgentClosed(generation, Some(error.kind())));
                return;
            }
        };
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let reader_proxy = proxy.clone();
        let reader = std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            let mut line = String::new();
            let error = loop {
                line.clear();
                match (&mut output).take(MAX_LINE + 1).read_line(&mut line) {
                    Ok(0) => break None,
                    Ok(_) if !line.ends_with('\n') || line.len() as u64 > MAX_LINE => {
                        break Some(io::ErrorKind::InvalidData);
                    }
                    Ok(_) => {}
                    Err(error) => break Some(error.kind()),
                }
                let Some(message) = Json::parse(&line) else {
                    break Some(io::ErrorKind::InvalidData);
                };
                if reader_proxy
                    .send_event(UserEvent::AgentMessage(generation, Box::new(message)))
                    .is_err()
                {
                    return;
                }
            };
            let _ = reader_proxy.send_event(UserEvent::AgentClosed(generation, error));
        });
        for message in rx {
            if let Err(error) = writeln!(input, "{}", message.compact()) {
                let _ = proxy.send_event(UserEvent::AgentClosed(generation, Some(error.kind())));
                break;
            }
        }
        // npm 在 Windows 上可能通过 .cmd 启动 Codex。先关闭 stdin，让真正的服务进程自行退出。
        drop(input);
        let until = Instant::now() + Duration::from_secs(2);
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = child.kill();
        let _ = child.wait();
        // 包装程序的后代可能仍持有 stdout，不在这里等待管道关闭。
        drop(reader);
    });
    tx
}

pub(in crate::app) fn valid_program_path(text: &str) -> bool {
    let path = Path::new(text);
    path.is_absolute() && path.file_name().is_some() && !text.chars().any(char::is_control)
}

fn start_child(shell: &Shell, path: Option<&str>) -> io::Result<Child> {
    let program = match path {
        Some(path) => {
            // 用户配置只能给出一个绝对路径，不能传入命令或参数；也不相对工作区解析。
            if !valid_program_path(path) || !std::fs::metadata(path)?.is_file() {
                return Err(io::Error::from(io::ErrorKind::InvalidInput));
            }
            PathBuf::from(path)
        }
        None => shell
            .find("codex")
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?,
    };
    let mut command = shell.command(&program);
    // 不在项目目录启动包装程序。目录由 thread/start 显式传给 Codex。
    command
        .current_dir(program.parent().unwrap_or_else(|| Path::new(".")))
        // Enable the structured tool in the normal collaboration mode, not Plan mode.
        .args([
            "-c",
            "features.default_mode_request_user_input=true",
            "app-server",
            "--listen",
            "stdio://",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::protocol::{ModelCatalog, Permission, Session};

    #[test]
    fn configured_agent_executable_starts_without_path_lookup() {
        let directory = tempfile::Builder::new()
            .prefix("codex cli ")
            .tempdir()
            .unwrap();
        #[cfg(windows)]
        let program = {
            let path = directory.path().join("custom CLI.cmd");
            std::fs::write(&path, "@echo off\r\necho app-server-ready\r\n").unwrap();
            path
        };
        #[cfg(unix)]
        let program = {
            use std::os::unix::fs::PermissionsExt;
            let path = directory.path().join("custom CLI");
            std::fs::write(&path, "#!/bin/sh\nprintf 'app-server-ready\\n'\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            path
        };
        let shell = Shell::default();
        let output = start_child(&shell, program.to_str())
            .unwrap()
            .wait_with_output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            std::str::from_utf8(&output.stdout).unwrap().trim(),
            "app-server-ready"
        );
        assert_eq!(
            start_child(&shell, Some("custom CLI")).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            start_child(&shell, directory.path().join("missing").to_str())
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    #[ignore = "requires a local Codex CLI on PATH; does not send prompts or run commands"]
    fn app_server_lists_models_and_accepts_permission_modes() {
        for permission in [
            Permission::Workspace,
            Permission::ReadOnly,
            Permission::UnattendedWorkspace,
            Permission::FullAccess,
        ] {
            check_app_server(permission).unwrap_or_else(|error| panic!("{permission:?}: {error}"));
        }
    }

    #[test]
    #[ignore = "requires a local Codex CLI and an isolated CODEX_HOME; sends no turns"]
    fn app_server_opens_two_threads_with_distinct_workdirs_on_one_connection() {
        let dir = tempfile::tempdir().unwrap();
        let roots: Vec<_> = ["local", "worktree"]
            .into_iter()
            .map(|folder| {
                let path = dir.path().join(folder);
                std::fs::create_dir(&path).unwrap();
                winc_config::files::canonicalize(&path).unwrap()
            })
            .collect();
        let mut child = start_child(&Shell::default(), None).expect("start local Codex");
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let result = (|| -> Result<(), String> {
            let mut send = |message: &Json| {
                writeln!(input, "{}", message.compact()).map_err(|error| error.to_string())
            };
            let mut waiting = std::collections::HashSet::from([32u32, 33]);
            let mut threads = std::collections::HashSet::new();
            let mut session = Session::default();
            send(&session.initialize())?;
            for _ in 0..100 {
                let line = rx
                    .recv_timeout(Duration::from_secs(10))
                    .map_err(|error| error.to_string())?;
                let message = Json::parse(&line).ok_or_else(|| "Invalid JSON".to_owned())?;
                if let Some(error) = message.get("error") {
                    return Err(error.compact());
                }
                let Some(id) = message
                    .get("id")
                    .and_then(Json::as_number)
                    .map(|id| id as u32)
                else {
                    continue;
                };
                if id == 1 {
                    send(&Json::parse(r#"{"method":"initialized"}"#).unwrap())?;
                    for (id, root) in [32u32, 33].into_iter().zip(&roots) {
                        let cwd = Json::String(root.to_string_lossy().into_owned()).compact();
                        send(&Json::parse(&format!(r#"{{"id":{id},"method":"thread/start","params":{{"cwd":{cwd},"sandbox":"read-only","approvalPolicy":"never","ephemeral":true}}}}"#)).unwrap())?;
                    }
                } else if waiting.remove(&id) {
                    let thread = message
                        .get("result")
                        .and_then(|result| result.get("thread"))
                        .ok_or("Missing thread")?;
                    let cwd = thread
                        .get("cwd")
                        .and_then(Json::as_str)
                        .ok_or("Missing cwd")?;
                    let thread_id = thread
                        .get("id")
                        .and_then(Json::as_str)
                        .ok_or("Missing thread id")?;
                    if Path::new(cwd) != roots[(id - 32) as usize] {
                        return Err(format!("Wrong thread directory: {cwd}"));
                    }
                    if !threads.insert(thread_id.to_owned()) {
                        return Err("App Server reused a thread id".into());
                    }
                    if waiting.is_empty() {
                        return Ok(());
                    }
                }
            }
            Err("Did not receive both thread start responses".to_owned())
        })();
        drop(input);
        let _ = child.kill();
        let _ = child.wait();
        result.unwrap();
    }

    fn check_app_server(permission: Permission) -> Result<(), String> {
        let directory = tempfile::tempdir().unwrap();
        let root = winc_config::files::canonicalize(directory.path()).unwrap();
        let mut child = start_child(&Shell::default(), None).expect("start local Codex");
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let result = (|| -> Result<(), String> {
            let mut session = Session::default();
            session.preferences.permission = permission;
            let mut turn_ready = false;
            let submit = |input: &mut std::process::ChildStdin, message: &Json| {
                writeln!(input, "{}", message.compact()).map_err(|err| err.to_string())
            };
            for message in session.prompt(&root, "Not sent.".into(), "Not sent.".into(), true) {
                submit(&mut input, &message)?;
            }
            for _ in 0..40 {
                let line = rx
                    .recv_timeout(Duration::from_secs(10))
                    .map_err(|err| err.to_string())?
                    .map_err(|err| err.to_string())?;
                let json = Json::parse(&line).ok_or_else(|| "Invalid JSON".to_owned())?;
                if let Some(error) = json.get("error") {
                    return Err(error.compact());
                }
                for mut message in session.receive(&root, &json).0 {
                    match message.get("method").and_then(Json::as_str) {
                        Some("turn/start") => {
                            turn_ready = true;
                            continue;
                        }
                        Some("thread/start") => {
                            // 不为连通性检查保留会话记录，也不发送模型请求。
                            if let Json::Object(rpc) = &mut message
                                && let Some(Json::Object(params)) = rpc.get_mut("params")
                            {
                                params.insert("ephemeral".to_owned(), Json::Bool(true));
                            }
                        }
                        _ => {}
                    }
                    submit(&mut input, &message)?;
                }
                if turn_ready && matches!(session.preferences.catalog, ModelCatalog::Ready) {
                    return Ok(());
                }
                if !session.busy() {
                    return Err(session
                        .history
                        .back()
                        .map_or_else(|| "Did not open a thread".to_owned(), |m| m.text.clone()));
                }
            }
            Err("Did not receive a model list and a configured thread".to_owned())
        })();
        drop(input);
        let until = Instant::now() + Duration::from_secs(2);
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = child.kill();
        let _ = child.wait();
        result
    }
}
