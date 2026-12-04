//! 按格式化工具实际运行的位置查询并保存查找结果。

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use winc_backend::{Target, host_path, remote};

use super::{Formatter, Program, is_executable};

/// 格式化工具使用的系统环境。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum ToolPlace {
    /// 本机。
    #[default]
    Local,
    /// WSL 发行版。
    Wsl(String),
    /// 远端连接。
    Remote(Target),
}

impl ToolPlace {
    /// 按文件的位置确定运行工具的系统，不执行文件操作。
    pub fn of(file: &Path) -> Self {
        if let Some(at) = winc_backend::locate(file) {
            return Self::Remote(at.target);
        }
        match crate::wsl::locate_here(file) {
            Some(at) => Self::Wsl(at.distro),
            None => Self::Local,
        }
    }

    fn uses_windows_paths(&self) -> bool {
        matches!(self, Self::Remote(target) if remote::host(target).is_some_and(remote::Host::is_windows))
    }

    pub(super) fn command_path(&self, name: &str, base: &Path) -> Option<Program> {
        let windows = self.uses_windows_paths();
        let absolute = match self {
            Self::Local => name.contains('/') && Path::new(name).is_absolute(),
            Self::Wsl(_) => {
                name.starts_with('/') || crate::wsl::locate_here(Path::new(name)).is_some()
            }
            Self::Remote(_) => {
                name.starts_with('/') || windows && host_path::from_windows_text(name).is_some()
            }
        };
        if absolute {
            return Some(Program::Path(PathBuf::from(name)));
        }
        if !name.contains('/') && !(windows && name.contains('\\')) {
            return None;
        }
        let path = match self {
            Self::Remote(_) if windows => winc_backend::join(base, &name.replace('\\', "/")),
            Self::Remote(_) => winc_backend::join(base, name),
            _ => base.join(name),
        };
        Some(Program::Project {
            path,
            folder: base.to_path_buf(),
            searchable: false,
        })
    }

    /// 外层 `None` 表示无法检查，内层 `None` 表示文件不存在或无法执行。
    pub(super) fn locate_path(&self, file: &Path, path: &Path) -> Option<Option<PathBuf>> {
        let (access, native) = match self {
            Self::Local => return Some(is_executable(path).then(|| path.to_path_buf())),
            Self::Wsl(distro) => {
                let at = crate::wsl::locate_here(file)?;
                if let Some(tool) = crate::wsl::locate_here(path) {
                    if !tool.distro.eq_ignore_ascii_case(distro) {
                        return Some(None);
                    }
                    (path.to_path_buf(), PathBuf::from(tool.path))
                } else {
                    let text = path.to_str()?;
                    if !text.starts_with('/') {
                        return Some(None);
                    }
                    (at.windows_path(text), path.to_path_buf())
                }
            }
            Self::Remote(target) => {
                let windows = remote::host(target)?.is_windows();
                let wire = if let Some(at) = winc_backend::locate(path) {
                    if at.target != *target {
                        return Some(None);
                    }
                    at.path
                } else if windows {
                    host_path::from_windows_text(path.to_str()?)
                        .unwrap_or_else(|| host_path::bytes(path.as_os_str()))
                } else {
                    host_path::bytes(path.as_os_str())
                };
                let native = if windows {
                    PathBuf::from(host_path::windows_text(&wire)?)
                } else {
                    PathBuf::from(host_path::os_string(&wire).ok()?)
                };
                (winc_backend::virtual_path(target, &wire), native)
            }
        };
        match winc_backend::fs::metadata(access) {
            Ok(m) => {
                Some((m.is_file() && m.unix.is_none_or(|u| u.mode & 0o111 != 0)).then_some(native))
            }
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                Some(None)
            }
            Err(_) => None,
        }
    }

    fn search(&self, name: &str) -> Option<Option<PathBuf>> {
        match self {
            Self::Local => unreachable!(),
            Self::Wsl(distro) => {
                let path = crate::wsl::login_path(distro);
                crate::wsl::find_program(distro, path.as_deref(), name)
            }
            Self::Remote(target) => crate::remote_env::find_program(target, name),
        }
    }
}

/// 每轮保留的查询数上限，未取得结果的查询也占用一项。
const MAX_PROBES: usize = 256;

/// 外层 `None` 表示没有结果，内层 `None` 表示已经确认找不到程序。
type SearchResult = Option<Option<PathBuf>>;

#[derive(Debug, Default)]
pub(super) struct Probes {
    round: u64,
    entries: Vec<(ToolPlace, String, SearchResult)>,
}

impl Probes {
    fn index(&self, place: &ToolPlace, name: &str) -> Option<usize> {
        self.entries.iter().position(|(p, n, _)| {
            n == name
                && match (p, place) {
                    (ToolPlace::Wsl(a), ToolPlace::Wsl(b)) => a.eq_ignore_ascii_case(b),
                    _ => p == place,
                }
        })
    }

    fn remember(&mut self, place: &ToolPlace, name: &str, result: SearchResult) {
        if let Some(i) = self.index(place, name) {
            self.entries[i].2 = result;
        } else if self.entries.len() < MAX_PROBES {
            self.entries.push((place.clone(), name.to_owned(), result));
        }
    }
}

impl Formatter {
    /// 按所在系统的清单或缓存判断程序是否已安装，不执行文件操作或启动进程。
    pub fn has_at(&self, place: &ToolPlace, name: &str) -> Option<bool> {
        if *place == ToolPlace::Local {
            return self.has(name);
        }
        let probes = self.0.places.lock().unwrap_or_else(PoisonError::into_inner);
        let i = probes.index(place, name)?;
        probes.entries[i].2.as_ref().map(Option::is_some)
    }

    /// 开始新一轮查询，旧轮次尚未结束的查询结果失效。
    pub fn forget_tools(&self) {
        let mut probes = self.0.places.lock().unwrap_or_else(PoisonError::into_inner);
        probes.round += 1;
        probes.entries.clear();
    }

    /// 将本轮尚未检查的程序交给后台依次查询。
    ///
    /// 有查询提交时返回 `true`，并在该批完成后调用 `done`。
    pub fn probe_tools<'a>(
        &self,
        place: &ToolPlace,
        names: impl Iterator<Item = &'a str>,
        done: impl FnOnce() + Send + 'static,
    ) -> bool {
        if *place == ToolPlace::Local {
            return false;
        }
        let mut probes = self.0.places.lock().unwrap_or_else(PoisonError::into_inner);
        let mut pending = Vec::new();
        for name in names {
            if probes.entries.len() == MAX_PROBES {
                break;
            }
            if probes.index(place, name).is_none() {
                probes.remember(place, name, None);
                pending.push(name.to_owned());
            }
        }
        if pending.is_empty() {
            return false;
        }
        let round = probes.round;
        drop(probes);

        let formatter = self.clone();
        let place = place.clone();
        crate::background::spawn_blocking(move || {
            for name in pending {
                if !formatter.probe_one(round, &place, &name) {
                    break;
                }
            }
            done();
        });
        true
    }

    fn probe_one(&self, round: u64, place: &ToolPlace, name: &str) -> bool {
        let lock = || self.0.places.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let probes = lock();
            if round != probes.round {
                return false;
            }
            if probes
                .index(place, name)
                .is_some_and(|i| probes.entries[i].2.is_some())
            {
                return true;
            }
        }
        let Some(result) = place.search(name) else {
            return false;
        };
        let mut probes = lock();
        if round != probes.round {
            return false;
        }
        if let Some(i) = probes.index(place, name)
            && probes.entries[i].2.is_none()
        {
            probes.entries[i].2 = Some(result);
        }
        true
    }

    pub(super) fn find_for(&self, place: &ToolPlace, name: &str) -> SearchResult {
        if *place == ToolPlace::Local {
            return Some(self.in_path(name).or_else(|| self.xcrun(name)));
        }
        let lock = || self.0.places.lock().unwrap_or_else(PoisonError::into_inner);
        let round = lock().round;
        let result = place.search(name);
        let mut probes = lock();
        if round == probes.round {
            probes.remember(place, name, result.clone());
        }
        result
    }

    #[cfg(test)]
    pub(super) fn wsl_asked(&self, distro: &str, name: &str) -> SearchResult {
        let probes = self.0.places.lock().unwrap_or_else(PoisonError::into_inner);
        let i = probes.index(&ToolPlace::Wsl(distro.to_owned()), name)?;
        probes.entries[i].2.clone()
    }

    #[cfg(test)]
    pub(super) fn wsl_found(&self, distro: &str, name: &str, path: Option<&Path>) {
        self.0
            .places
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remember(
                &ToolPlace::Wsl(distro.to_owned()),
                name,
                Some(path.map(Path::to_path_buf)),
            );
    }
}

#[cfg(all(test, unix))]
#[test]
fn remote_formatter_status_is_scoped_to_its_host() {
    use std::sync::mpsc;
    use std::time::Duration;

    let formatter = Formatter::with_vars(Vec::new());
    let host = crate::test_util::loopback("format-host");
    let place = ToolPlace::Remote(host.clone());
    let other = ToolPlace::Remote(Target::new("other-host").unwrap());
    let missing = "winc-no-such-format-tool";
    assert_eq!(formatter.has_at(&place, "sh"), None);

    let (done, ready) = mpsc::channel();
    assert!(
        formatter.probe_tools(&place, ["sh", missing, "sh"].into_iter(), move || {
            let _ = done.send(());
        })
    );
    ready.recv_timeout(Duration::from_secs(20)).unwrap();

    assert_eq!(formatter.has_at(&place, "sh"), Some(true));
    assert_eq!(formatter.has_at(&place, missing), Some(false));
    assert_eq!(formatter.has_at(&other, "sh"), None);
    assert!(!formatter.probe_tools(&place, ["sh", missing].into_iter(), || {}));
    remote::disconnect(&host);
}
