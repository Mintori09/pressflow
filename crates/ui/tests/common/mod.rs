#![allow(dead_code)]

use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};

/// Initialize Slint's headless testing backend for the current thread.
/// Note: `i_slint_backend_testing::init_no_event_loop()` is thread-local, so
/// each test thread (and each `cargo nextest` process) must call it.
pub fn init_testing() {
    i_slint_backend_testing::init_no_event_loop();
}

pub fn send_key<W: ComponentHandle>(win: &W, key: &str) {
    win.window().dispatch_event(WindowEvent::KeyPressed {
        text: SharedString::from(key),
    });
    win.window().dispatch_event(WindowEvent::KeyReleased {
        text: SharedString::from(key),
    });
}

pub fn send_escape<W: ComponentHandle>(win: &W) {
    let esc: SharedString = Key::Escape.into();
    win.window()
        .dispatch_event(WindowEvent::KeyPressed { text: esc.clone() });
    win.window()
        .dispatch_event(WindowEvent::KeyReleased { text: esc });
}

pub fn send_ctrl_key<W: ComponentHandle>(win: &W, key: &str) {
    let ctrl: SharedString = Key::Control.into();
    win.window()
        .dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
    send_key(win, key);
    win.window()
        .dispatch_event(WindowEvent::KeyReleased { text: ctrl });
}
