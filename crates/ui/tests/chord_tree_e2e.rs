mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{init_testing, send_ctrl_key, send_escape, send_key};
use i_slint_backend_testing::ElementHandle;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use ui::{DesktopAppItem, PreferencesWindow, TreeNodeItem};

fn sample_node(action_type: &str, command: &str) -> TreeNodeItem {
    TreeNodeItem {
        key: SharedString::from("a"),
        label: SharedString::from("Test Action"),
        action_type: SharedString::from(action_type),
        command: SharedString::from(command),
        volume_step: SharedString::from("5"),
        visible: true,
        ..Default::default()
    }
}

fn setup_preferences_with_node(node: TreeNodeItem) -> PreferencesWindow {
    init_testing();
    let win = PreferencesWindow::new().unwrap();
    win.window().set_size(slint::PhysicalSize::new(1000, 800));
    win.set_active_tab(2); // ChordTreeTab
    let model = Rc::new(VecModel::from(vec![node]));
    win.set_tree_nodes(ModelRc::from(model));
    win.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    win
}

#[ignore = "TODO: ChordTreeTab ListView items are not materialized in headless init_no_event_loop()"]
#[test]
fn keycap_recorder_maps_modifiers_and_ignores_lone_modifier_and_esc() {
    let win = setup_preferences_with_node(sample_node("Key", ""));
    let recorded: Rc<RefCell<Vec<(i32, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded_clone = recorded.clone();
    win.on_update_command(move |idx, cmd| {
        recorded_clone.borrow_mut().push((idx, cmd.to_string()));
    });

    let rec_btn = ElementHandle::find_by_accessible_label(&win, "Record key combo")
        .next()
        .expect("Record key combo button must exist for Key action");
    rec_btn.invoke_accessible_default_action();
    assert!(
        ElementHandle::find_by_accessible_label(&win, "Press shortcut keys")
            .next()
            .is_some(),
        "Clicking Record must enter recording state"
    );

    // Lone modifier must be ignored and keep recording active.
    let ctrl: SharedString = Key::Control.into();
    win.window()
        .dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
    win.window()
        .dispatch_event(WindowEvent::KeyReleased { text: ctrl });
    assert!(recorded.borrow().is_empty());
    assert!(
        ElementHandle::find_by_accessible_label(&win, "Press shortcut keys")
            .next()
            .is_some(),
        "Lone modifier must not exit recording state"
    );

    // Escape must cancel recording without emitting update_command.
    send_escape(&win);
    assert!(recorded.borrow().is_empty());
    assert!(
        ElementHandle::find_by_accessible_label(&win, "Record key combo")
            .next()
            .is_some(),
        "Escape must cancel recording state"
    );

    // Re-enter recording and send Ctrl+b.
    let rec_btn = ElementHandle::find_by_accessible_label(&win, "Record key combo")
        .next()
        .expect("Record key combo button must exist");
    rec_btn.invoke_accessible_default_action();
    send_ctrl_key(&win, "b");
    assert_eq!(recorded.borrow().as_slice(), &[(0, "Ctrl+b".to_string())]);
}

#[ignore = "TODO: ChordTreeTab ListView items are not materialized in headless init_no_event_loop()"]
#[test]
fn dynamic_target_volume_step_visibility() {
    let win = setup_preferences_with_node(sample_node("Volume", "up"));
    assert!(
        ElementHandle::find_by_accessible_label(&win, "Volume step percent")
            .next()
            .is_some(),
        "Volume step input must be visible for Volume 'up' command"
    );

    win.set_tree_nodes(ModelRc::from(Rc::new(VecModel::from(vec![sample_node(
        "Volume", "mute",
    )]))));
    assert!(
        ElementHandle::find_by_accessible_label(&win, "Volume step percent")
            .next()
            .is_none(),
        "Volume step input must be hidden for Volume 'mute' command"
    );
}

#[ignore = "TODO: ChordTreeTab ListView items are not materialized in headless init_no_event_loop()"]
#[test]
fn drag_handle_locks_on_search_query() {
    let win = setup_preferences_with_node(sample_node("Command", "echo hi"));
    let drag_handle = ElementHandle::find_by_accessible_label(&win, "Drag to reorder")
        .next()
        .expect("Drag handle must exist");
    assert!(
        drag_handle.accessible_enabled().unwrap_or(true),
        "Drag handle must be enabled when search query is empty"
    );

    win.set_chord_search_query(SharedString::from("echo"));
    assert!(
        !drag_handle.accessible_enabled().unwrap_or(true),
        "Drag handle must be disabled when search query is active"
    );

    win.set_chord_search_query(SharedString::from(""));
    assert!(
        drag_handle.accessible_enabled().unwrap_or(true),
        "Drag handle must be re-enabled when search query is cleared"
    );
}

#[ignore = "TODO: ChordTreeTab ListView items are not materialized in headless init_no_event_loop()"]
#[test]
fn app_picker_opens_and_triggers_filter() {
    let win = setup_preferences_with_node(sample_node("Application", "firefox"));
    let apps = Rc::new(VecModel::from(vec![
        DesktopAppItem {
            name: SharedString::from("Firefox"),
            exec: SharedString::from("firefox"),
            ..Default::default()
        },
        DesktopAppItem {
            name: SharedString::from("Alacritty"),
            exec: SharedString::from("alacritty"),
            ..Default::default()
        },
    ]));
    win.set_desktop_apps(ModelRc::from(apps));

    let filtered: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let f1 = filtered.clone();
    win.on_filter_apps(move |q| f1.borrow_mut().push(q.to_string()));

    let picker = ElementHandle::find_by_accessible_label(&win, "firefox")
        .next()
        .expect("AppPicker must exist with current value accessible label");
    picker.invoke_accessible_default_action();
    send_key(&win, "\n");
    assert!(
        !filtered.borrow().is_empty(),
        "Opening AppPicker must trigger filter_apps"
    );
}
