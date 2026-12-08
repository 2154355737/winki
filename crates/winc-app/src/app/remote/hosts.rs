//! 各台远端主机的设置（`remote.hosts`）在本进程中的副本：启动、改动配置时登记，供不持有配置的
//! 一方（连接、终端、在远端启动的工具）按主机取用。

use winc_backend::Target;
use winc_backend::remote;
use winc_config::Config;

/// 按配置 `config` 登记各台主机的设置，此前的登记全部替换。
///
/// 环境变量登记到连接层（见 `winc_backend::remote::set_envs`），由在远端启动工具和终端的一方
/// 取用。键不是有效连接目标的主机在读入配置时已报告并略过。
pub(crate) fn install(config: &Config) {
    let envs = (config.remote_hosts.iter()).filter_map(|(host, settings)| {
        let target = Target::new(host)?;
        let env = (settings.env.iter()).map(|(k, v)| (k.clone(), v.clone()));
        Some((target, env.collect()))
    });
    remote::set_envs(envs);
}
