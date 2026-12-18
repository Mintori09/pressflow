mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{init_testing, send_ctrl_key, send_escape, send_key};
use i_slint_backend_testing::ElementHandle;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use ui::{DesktopAppItem, PreferencesWindow, TreeNodeItem};

const ESTIMATED_ROW_HEIGHT: f32 = 34.0;
const LIST_VERTICAL_PADDING: f32 = 16.0;

fn element_center(el: &ElementHandle) -> slint::LogicalPosition {
    let pos = el.absolute_position();
    let size = el.size();
    slint::LogicalPosition::new(pos.x + size.width / 2.0, pos.y + size.height / 2.0)
}

fn pointer_press(win: &PreferencesWindow, position: slint::LogicalPosition) {
    win.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: slint::platform::PointerEventButton::Left,
    });
}

fn pointer_move(win: &PreferencesWindow, position: slint::LogicalPosition) {
    win.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
}

fn pointer_release(win: &PreferencesWindow, position: slint::LogicalPosition) {
    win.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: slint::platform::PointerEventButton::Left,
    });
}

fn click_element(win: &PreferencesWindow, el: &ElementHandle) {
    let pos = element_center(el);
    pointer_press(win, pos);
    pointer_release(win, pos);
}

fn first_visible_drag_handle(win: &PreferencesWindow) -> ElementHandle {
    ElementHandle::find_by_accessible_label(win, "Drag to reorder")
        .find(|el| el.absolute_position().y > 0.0 && el.absolute_position().y < 300.0)
        .expect("Visible drag handle must exist")
}

fn sample_node(action_type: &str, command: &str) -> TreeNodeItem {
    TreeNodeItem {
        key: SharedString::from("a"),
        label: SharedString::from("Test Action"),
        action_type: SharedString::from(action_type),
        command: SharedString::from(command),
        volume_step: SharedString::from("5"),
        visible: true,
        matches_filter: true,
        ..Default::default()
    }
}

fn setup_preferences_with_node(node: TreeNodeItem) -> PreferencesWindow {
    setup_preferences_with_nodes(vec![node])
}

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
    click_element(&win, &rec_btn);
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
    click_element(&win, &rec_btn);
    send_ctrl_key(&win, "b");
    assert_eq!(recorded.borrow().as_slice(), &[(0, "Ctrl+b".to_string())]);
}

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

    let picker = ElementHandle::find_by_accessible_label(&win, "Test Action")
        .next()
        .expect("AppPicker must exist with node label as accessible label");
    click_element(&win, &picker);
    send_key(&win, "\n");
    assert!(
        !filtered.borrow().is_empty(),
        "Opening AppPicker must trigger filter_apps"
    );
}

fn setup_preferences_with_nodes(nodes: Vec<TreeNodeItem>) -> PreferencesWindow {
    init_testing();
    let win = PreferencesWindow::new().unwrap();
    win.window().set_size(slint::PhysicalSize::new(1000, 800));
    win.set_active_tab(2); // ChordTreeTab
    let model = Rc::new(VecModel::from(nodes));
    win.set_tree_nodes(ModelRc::from(model));
    win.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    win
}

#[test]
fn drag_threshold_ignores_click_and_small_jitter() {
    let win = setup_preferences_with_nodes(vec![
        sample_node("Command", "echo 1"),
        sample_node("Command", "echo 2"),
    ]);

    let moves = Rc::new(RefCell::new(0usize));
    let drops = Rc::new(RefCell::new(0usize));
    let m1 = moves.clone();
    let d1 = drops.clone();
    win.on_drag_move(move |_, _, _| *m1.borrow_mut() += 1);
    win.on_drag_drop(move |_, _, _| *d1.borrow_mut() += 1);

    let handle = first_visible_drag_handle(&win);
    let start = element_center(&handle);

    // Small 2px jitter should not activate drag
    pointer_press(&win, start);
    pointer_move(&win, slint::LogicalPosition::new(start.x, start.y + 2.0));
    assert!(!win.get_drag_active());
    assert_eq!(*moves.borrow(), 0);
    pointer_release(&win, slint::LogicalPosition::new(start.x, start.y + 2.0));
    assert_eq!(*drops.borrow(), 0);
    assert!(!win.get_drag_active());

    // Moving >= 4px should activate drag and emit drag_move / drag_drop
    pointer_press(&win, start);
    let moved = slint::LogicalPosition::new(start.x, start.y + 8.0);
    pointer_move(&win, moved);
    assert!(win.get_drag_active());
    assert!(*moves.borrow() >= 1);
    pointer_release(&win, moved);
    assert_eq!(*drops.borrow(), 1);
    assert!(!win.get_drag_active());
}

#[test]
fn drag_preserves_group_footer_and_row_geometry() {
    let group = TreeNodeItem {
        key: SharedString::from("g"),
        label: SharedString::from("Group"),
        is_group: true,
        expanded: true,
        visible: true,
        matches_filter: true,
        child_count: 1,
        ..Default::default()
    };
    let mut child = sample_node("Command", "echo child");
    child.indent = 1;
    let footer = TreeNodeItem {
        is_group_footer: true,
        footer_group_idx: 0,
        indent: 0,
        visible: true,
        matches_filter: true,
        ..Default::default()
    };
    let mut trailing = sample_node("Command", "echo trailing");
    trailing.label = SharedString::from("Trailing Row");

    let win = setup_preferences_with_nodes(vec![group, child, footer, trailing]);

    let trailing_el = ElementHandle::find_by_accessible_label(&win, "Row label: Trailing Row")
        .next()
        .or_else(|| ElementHandle::find_by_accessible_label(&win, "Trailing Row").next());
    let before_y = trailing_el
        .as_ref()
        .map(|el| el.absolute_position().y)
        .unwrap_or_else(|| {
            ElementHandle::find_by_accessible_label(&win, "Drag to reorder")
                .last()
                .expect("Trailing drag handle must exist")
                .absolute_position()
                .y
        });

    let first_handle = first_visible_drag_handle(&win);
    let start = element_center(&first_handle);
    pointer_press(&win, start);
    pointer_move(&win, slint::LogicalPosition::new(start.x, start.y + 10.0));
    assert!(win.get_drag_active());

    let after_y = trailing_el
        .as_ref()
        .map(|el| el.absolute_position().y)
        .unwrap_or_else(|| {
            ElementHandle::find_by_accessible_label(&win, "Drag to reorder")
                .last()
                .expect("Trailing drag handle must exist")
                .absolute_position()
                .y
        });
    assert_eq!(before_y, after_y, "Row geometry must not shift during drag");
    pointer_release(&win, slint::LogicalPosition::new(start.x, start.y + 10.0));
}

#[test]
fn drag_escape_cancels_and_resets_state() {
    let win = setup_preferences_with_nodes(vec![
        sample_node("Command", "echo 1"),
        sample_node("Command", "echo 2"),
    ]);

    let cancels = Rc::new(RefCell::new(0usize));
    let c1 = cancels.clone();
    win.on_drag_cancel(move || *c1.borrow_mut() += 1);

    let handle = first_visible_drag_handle(&win);
    let start = element_center(&handle);
    pointer_press(&win, start);
    pointer_move(&win, slint::LogicalPosition::new(start.x, start.y + 10.0));
    assert!(win.get_drag_active());

    win.set_drop_indicator_y(42.0);
    win.set_drop_into_idx(1);
    send_escape(&win);

    assert_eq!(*cancels.borrow(), 1);
    assert!(!win.get_drag_active());
    assert_eq!(win.get_drag_src_idx(), -1);
    assert!(win.get_drop_indicator_y() < 0.0);
    assert_eq!(win.get_drop_into_idx(), -1);
    assert_eq!(win.get_drag_target_idx(), -1);
}

#[test]
fn drag_cancels_on_search_query_and_tab_switch() {
    let win = setup_preferences_with_nodes(vec![
        sample_node("Command", "echo 1"),
        sample_node("Command", "echo 2"),
    ]);

    let cancels = Rc::new(RefCell::new(0usize));
    let c1 = cancels.clone();
    win.on_drag_cancel(move || *c1.borrow_mut() += 1);

    let handle = first_visible_drag_handle(&win);
    let start = element_center(&handle);
    pointer_press(&win, start);
    pointer_move(&win, slint::LogicalPosition::new(start.x, start.y + 10.0));
    assert!(win.get_drag_active());

    win.set_chord_search_query(SharedString::from("echo"));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert!(!win.get_drag_active());
    assert_eq!(win.get_drag_src_idx(), -1);
    assert!(*cancels.borrow() >= 1);
    pointer_release(&win, slint::LogicalPosition::new(start.x, start.y + 10.0));

    // Clear search, start drag again, and switch tab
    win.set_chord_search_query(SharedString::from(""));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    let handle2 = first_visible_drag_handle(&win);
    let start2 = element_center(&handle2);
    pointer_press(&win, start2);
    pointer_move(&win, slint::LogicalPosition::new(start2.x, start2.y + 10.0));
    assert!(win.get_drag_active());

    let prev_cancels = *cancels.borrow();
    win.set_active_tab(0);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert!(!win.get_drag_active());
    assert_eq!(win.get_drag_src_idx(), -1);
    assert!(*cancels.borrow() > prev_cancels);
}

#[test]
fn drag_edge_autoscroll_advances_pointer_without_drift() {
    let nodes: Vec<TreeNodeItem> = (0..30)
        .map(|i| {
            let mut n = sample_node("Command", &format!("echo {i}"));
            n.label = SharedString::from(format!("Item {i}"));
            n
        })
        .collect();
    let win = setup_preferences_with_nodes(nodes);

    let move_ys = Rc::new(RefCell::new(Vec::<f32>::new()));
    let my1 = move_ys.clone();
    win.on_drag_move(move |_, _, y| my1.borrow_mut().push(y));

    let handle = first_visible_drag_handle(&win);
    let start = element_center(&handle);
    pointer_press(&win, start);

    // Activate drag past 4px threshold, then move near bottom edge of nodes-flick
    pointer_move(&win, slint::LogicalPosition::new(start.x + 8.0, start.y));
    assert!(win.get_drag_active());
    let win_h = win.window().size().height as f32 / win.window().scale_factor();
    let near_bottom = slint::LogicalPosition::new(start.x, win_h - 80.0);
    pointer_move(&win, near_bottom);

    let count_before_scroll = move_ys.borrow().len();
    let y_before_scroll = *move_ys
        .borrow()
        .last()
        .expect("drag_move must fire before autoscroll");

    for _ in 0..8 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    }

    let ys = move_ys.borrow();
    assert!(
        ys.len() > count_before_scroll,
        "Auto-scroll should emit additional drag_move ticks"
    );
    let max_content_y = 30.0 * ESTIMATED_ROW_HEIGHT + LIST_VERTICAL_PADDING;
    assert!(
        ys.iter().all(|&y| (0.0..=max_content_y).contains(&y)),
        "Pointer y must stay within content bounds: {:?}",
        *ys
    );
    assert!(
        *ys.last().unwrap() > y_before_scroll,
        "Pointer y must advance downward during bottom auto-scroll: before={y_before_scroll}, ys={:?}",
        *ys
    );
    pointer_release(&win, near_bottom);
}

#[test]
fn drag_move_never_drops_target_idx_across_rows() {
    let win = setup_preferences_with_nodes(vec![
        sample_node("Command", "echo t"),
        sample_node("Command", "echo b"),
        sample_node("Command", "echo g"),
        sample_node("Command", "echo s"),
    ]);

    let target_indices = Rc::new(RefCell::new(Vec::<i32>::new()));
    let ti = target_indices.clone();
    let win_weak = win.as_weak();
    win.on_drag_move(move |_, _, _| {
        if let Some(w) = win_weak.upgrade() {
            ti.borrow_mut().push(w.get_drag_target_idx());
        }
    });

    let handle = first_visible_drag_handle(&win);
    let start = element_center(&handle);
    pointer_press(&win, start);

    // Drag across rows 1, 2, 3 in 2px increments (simulating continuous mouse movement)
    for dy in (10..=110).step_by(2) {
        pointer_move(
            &win,
            slint::LogicalPosition::new(start.x, start.y + dy as f32),
        );
    }
    pointer_release(&win, slint::LogicalPosition::new(start.x, start.y + 110.0));

    let indices = target_indices.borrow();
    assert!(!indices.is_empty(), "drag_move must be called");
    // Once pointer is past the first row, drag_target_idx must not flicker to -1
    let valid_seen = indices
        .iter()
        .position(|&idx| idx >= 1)
        .expect("Must hit row >= 1");
    assert!(
        indices[valid_seen..].iter().all(|&idx| idx >= 0),
        "drag_target_idx flickered to -1 during continuous drag: {:?}",
        *indices
    );
}

#[test]
fn drop_releases_drag_state_even_on_scrollable_list() {
    let nodes: Vec<TreeNodeItem> = (0..25)
        .map(|i| {
            let mut n = sample_node("Command", &format!("echo {i}"));
            n.label = SharedString::from(format!("Item {i}"));
            n
        })
        .collect();
    let win = setup_preferences_with_nodes(nodes);

    let moves = Rc::new(RefCell::new(0usize));
    let drops = Rc::new(RefCell::new(0usize));
    let m1 = moves.clone();
    let d1 = drops.clone();
    win.on_drag_move(move |_, _, _| *m1.borrow_mut() += 1);
    win.on_drag_drop(move |_, _, _| *d1.borrow_mut() += 1);

    let handle = first_visible_drag_handle(&win);
    let start = element_center(&handle);

    pointer_press(&win, start);
    let mid = slint::LogicalPosition::new(start.x, start.y + 40.0);
    pointer_move(&win, mid);
    assert!(win.get_drag_active());

    pointer_release(&win, mid);
    assert!(!win.get_drag_active());
    assert_eq!(win.get_drag_src_idx(), -1);
    assert_eq!(*drops.borrow(), 1);

    // Moving mouse after drop must NOT emit drag_move or reactivate drag
    let moves_at_drop = *moves.borrow();
    pointer_move(&win, slint::LogicalPosition::new(start.x, start.y + 80.0));
    pointer_move(&win, slint::LogicalPosition::new(start.x, start.y + 10.0));
    assert_eq!(*moves.borrow(), moves_at_drop);
    assert!(!win.get_drag_active());
}
