//! 经 XDG 桌面门户的 `org.freedesktop.portal.Settings` 读取 GNOME 的窗口按钮排布（`button-layout`
//! 的解析见上级模块）：建窗口之前读出一次，此后跟随设置的变化。
//!
//! 门户不可用、没有该设置（非 GNOME 桌面）时没有结果，调用方使用默认排布。

use std::sync::{Condvar, Mutex};
use std::time::Duration;

use zbus::blocking::proxy::SignalIterator;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

use crate::app::WindowControls;

/// 设置所在的命名空间。
const NAMESPACE: &str = "org.gnome.desktop.wm.preferences";
/// 设置项：标题栏两端各放哪些按钮、按什么顺序（`minimize`、`maximize`、`close`）。
const KEY: &str = "button-layout";

/// [`current`] 等待首次读取的最长时间。
const FIRST_READ: Duration = Duration::from_millis(100);

/// 门户的回答：还没读到时为 `None`；读到后为 `Some(排布)`，取不到时排布为 `None`。
static ANSWER: Mutex<Option<Option<WindowControls>>> = Mutex::new(None);
/// 首次读到时唤醒等待中的 [`current`]。
static ANSWERED: Condvar = Condvar::new();

/// 在后台读取桌面的窗口按钮排布并等待它变化，每次读到都以该排布调用 `changed`；建窗口之前调用一次。
///
/// 设置存在时先调用一次 `changed`，与之后变化时一样。
pub fn watch(changed: impl Fn(WindowControls) + Send + 'static) {
    std::thread::spawn(move || {
        let Ok((settings, changes)) = subscribe() else {
            publish(None);
            return;
        };
        let layout = read(&settings);
        publish(layout.clone());
        if let Some(layout) = layout {
            changed(layout);
        }
        for message in changes {
            let body = message.body();
            let Ok((_, _, value)) = body.deserialize::<(&str, &str, Value<'_>)>() else {
                continue;
            };
            if let Some(layout) = layout_of(&value) {
                publish(Some(layout.clone()));
                changed(layout);
            }
        }
    });
}

/// 桌面当前的窗口按钮排布，取不到时返回 `None`；首次读取最多等待 [`FIRST_READ`]，之后不再等待。
pub fn current() -> Option<WindowControls> {
    let answer = ANSWER.lock().ok()?;
    let (answer, _) = ANSWERED
        .wait_timeout_while(answer, FIRST_READ, |answer| answer.is_none())
        .ok()?;
    answer.as_ref().cloned().flatten()
}

/// 记下门户的回答，唤醒等待中的 [`current`]。
fn publish(layout: Option<WindowControls>) {
    if let Ok(mut answer) = ANSWER.lock() {
        *answer = Some(layout);
    }
    ANSWERED.notify_all();
}

/// 连接会话总线，订阅该设置的变化；在读取之前调用。
fn subscribe() -> zbus::Result<(Proxy<'static>, SignalIterator<'static>)> {
    let connection = Connection::session()?;
    let settings = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    let changes =
        settings.receive_signal_with_args("SettingChanged", &[(0, NAMESPACE), (1, KEY)])?;
    Ok((settings, changes))
}

/// 读取门户当前的排布；门户不可用或没有该设置时返回 `None`。
fn read(settings: &Proxy<'_>) -> Option<WindowControls> {
    let value: OwnedValue = settings.call("Read", &(NAMESPACE, KEY)).ok()?;
    layout_of(&value)
}

/// 门户的回答 `value`（可以套着变体）对应的排布；不是字符串时返回 `None`。
fn layout_of(value: &Value<'_>) -> Option<WindowControls> {
    match value {
        Value::Value(inner) => layout_of(inner),
        Value::Str(text) => super::layout_of(text.as_str()),
        _ => None,
    }
}
