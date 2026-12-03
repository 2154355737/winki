//! 联网配置项的读写规则。

use super::*;

/// `network` 一节。
pub(super) const NETWORK: &[Field] = &[bool_field!("systemProxy", system_proxy)];
