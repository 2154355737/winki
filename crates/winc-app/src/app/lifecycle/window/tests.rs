//! 窗口命令的原生测试。

#![allow(unsafe_code)] // 查询临时测试窗口的 Win32 样式。

use std::sync::Arc;

use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TOPMOST};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

use super::*;
use crate::keymap::Action;

fn is_on_top(window: &Window) -> bool {
    let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
        unreachable!()
    };
    // SAFETY: 句柄属于仍然存活的 `window`，该查询只读取窗口样式。
    let style = unsafe { GetWindowLongPtrW(handle.hwnd.get() as _, GWL_EXSTYLE) };
    style as u32 & WS_EX_TOPMOST != 0
}

#[test]
#[ignore = "creates temporary windows; requires an interactive Windows desktop"]
fn toggling_always_on_top_affects_only_the_current_window() {
    struct TestApp(bool);
    impl ApplicationHandler for TestApp {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let create_window = || {
                Arc::new(
                    event_loop
                        .create_window(Window::default_attributes().with_visible(false))
                        .unwrap(),
                )
            };
            let first = create_window();
            let second = create_window();
            let mut app = App::for_test(Default::default(), Default::default());
            app.window.handle = Some(Arc::clone(&first));
            assert!(!is_on_top(&first) && !is_on_top(&second));

            assert!(app.run_action(Action::ToggleAlwaysOnTop));
            assert!(is_on_top(&first) && !is_on_top(&second));
            assert!(app.run_action(Action::ToggleAlwaysOnTop));
            assert!(!is_on_top(&first) && !is_on_top(&second));
            self.0 = true;
            event_loop.exit();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();
    let mut app = TestApp(false);
    event_loop.run_app(&mut app).unwrap();
    assert!(app.0);
}
