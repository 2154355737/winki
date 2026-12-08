//! 远端终端的环境变量：用户为那台主机设置的变量（见 `winc_backend::remote::env`）写进交给 `ssh`
//! 的远端命令，由那里的 shell 设置。

use winc_backend::Target;
use winc_backend::remote::{self, PATH_REFERENCE};
use winc_pty::scripts::single_quoted;

/// 在远端命令 `start`（以 `exec ` 开头，由 POSIX 写法的 shell 或 csh、fish 解释）中加上主机
/// `target` 的变量：改为经 `env` 设置变量后再运行原来的程序。没有变量时原样返回。
///
/// 每个变量写成一个单引号括起的 `名=值`。`PATH` 的值中的 `$PATH` 留在引号之外的双引号里，由
/// 那台主机的 shell 展开为它原有的 `PATH`。以 `-` 开头的变量名会被 `env` 当作选项，略过。
pub(super) fn with_posix_env(start: String, target: &Target) -> String {
    let mut words = String::new();
    for (name, value) in remote::env(target) {
        if name.starts_with('-') {
            continue;
        }
        let text = format!("{name}={value}");
        let quoted: Vec<String> = match name.as_str() {
            "PATH" => text.split(PATH_REFERENCE).map(single_quoted).collect(),
            _ => vec![single_quoted(&text)],
        };
        words.push(' ');
        words.push_str(&quoted.join("\"$PATH\""));
    }
    match start.strip_prefix("exec ") {
        Some(rest) if !words.is_empty() => format!("exec env{words} {rest}"),
        _ => start,
    }
}

/// 返回在登录 shell 为 PowerShell 的 Windows 主机 `target` 上设置变量的语句，接在远端命令的
/// 开头。没有变量时为空。
///
/// 值包在单引号里，其中的单引号写成两个。`PATH`（不分大小写）的值中的 `$PATH` 换成
/// `$env:PATH`，由 PowerShell 展开。变量名只接受字母、数字和 `_`，其余的略过。
pub(super) fn powershell_env(target: &Target) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', "''"));
    let mut line = String::new();
    for (name, value) in remote::env(target) {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let value = match name.eq_ignore_ascii_case("PATH") {
            true => (value.split(PATH_REFERENCE).map(quote))
                .collect::<Vec<_>>()
                .join(" + $env:PATH + "),
            false => quote(&value),
        };
        line.push_str(&format!("$env:{name} = {value}; "));
    }
    line
}
