mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{init_testing, send_ctrl_key, send_key};
use i_slint_backend_testing::ElementHandle;
use slint::{ComponentHandle, SharedString};
use ui::{PreferencesWindow, ThemeTokens};

#[ignore = "TODO: FocusScope (focus-on-click: false) and Key::Control modifier state in headless init_no_event_loop()"]
#[test]
fn global_shortcuts_and_modal_trap() {
    init_testing();
    let win = PreferencesWindow::new().unwrap();
    win.set_active_tab(1);
    win.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));

    // Focus an input inside the root FocusScope so key events bubble to it.
    let focus_target =
        ElementHandle::find_by_accessible_label(&win, "Delayed cheatsheet popover in milliseconds")
            .next()
            .expect("Focusable input must exist in BehaviorTab");
    focus_target.invoke_accessible_default_action();

    let saved = Rc::new(RefCell::new(0usize));
    let s1 = saved.clone();
    win.on_save_and_apply(move || *s1.borrow_mut() += 1);

    send_ctrl_key(&win, "s");
    assert_eq!(*saved.borrow(), 1, "Ctrl+S must trigger save_and_apply");

    send_ctrl_key(&win, "2");
    assert_eq!(
        win.get_active_tab(),
        1,
        "Ctrl+2 must switch to Behavior tab"
    );

    send_ctrl_key(&win, "3");
    assert_eq!(win.get_active_tab(), 2, "Ctrl+3 must switch to Chords tab");

    win.set_import_modal_open(true);
    send_ctrl_key(&win, "s");
    send_ctrl_key(&win, "1");
    assert_eq!(
        *saved.borrow(),
        1,
        "import modal must block global Ctrl+S shortcut"
    );
    assert_eq!(
        win.get_active_tab(),
        2,
        "import modal must block global Ctrl+1 tab switch"
    );
    win.set_import_modal_open(false);

    win.set_conflict_modal_open(true);
    send_ctrl_key(&win, "s");
    send_ctrl_key(&win, "1");
    assert_eq!(
        *saved.borrow(),
        1,
        "conflict modal must block global Ctrl+S shortcut"
    );
    assert_eq!(
        win.get_active_tab(),
        2,
        "conflict modal must block global Ctrl+1 tab switch"
    );
    win.set_conflict_modal_open(false);

    send_ctrl_key(&win, "1");
    assert_eq!(
        win.get_active_tab(),
        0,
        "Ctrl+1 must work again once modals are closed"
    );
}

#[test]
fn behavior_tab_clamping() {
    init_testing();
    let win = PreferencesWindow::new().unwrap();
    win.set_active_tab(1); // BehaviorTab
    win.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));

    win.set_cheatsheet_delay_ms(500);
    let delay_input =
        ElementHandle::find_by_accessible_label(&win, "Delayed cheatsheet popover in milliseconds")
            .next()
            .expect("Delayed cheatsheet popover input must exist");

    delay_input.invoke_accessible_default_action();
    delay_input.set_accessible_value("-10");
    send_key(&win, "\n");
    assert_eq!(
        win.get_cheatsheet_delay_ms(),
        0,
        "cheatsheet_delay_ms must clamp negative values to 0"
    );

    delay_input.set_accessible_value("99999");
    send_key(&win, "\n");
    assert_eq!(
        win.get_cheatsheet_delay_ms(),
        60000,
        "cheatsheet_delay_ms must clamp values > 60000 to 60000"
    );
}

#[test]
fn theme_tokens_sync_with_color_scheme_and_system_dark() {
    init_testing();
    let win = PreferencesWindow::new().unwrap();
    win.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));

    let tokens = win.global::<ThemeTokens>();

    win.set_color_scheme(SharedString::from("dark"));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert!(tokens.get_dark_mode());

    win.set_color_scheme(SharedString::from("light"));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert!(!tokens.get_dark_mode());

    win.set_color_scheme(SharedString::from("system"));
    win.set_system_is_dark(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert!(tokens.get_dark_mode());

    win.set_system_is_dark(false);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert!(!tokens.get_dark_mode());
}
