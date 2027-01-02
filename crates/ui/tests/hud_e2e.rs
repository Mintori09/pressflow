mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{init_testing, send_escape, send_key};
use slint::{ComponentHandle, SharedString};
use ui::HudWindow;

#[test]
fn confirm_mode_keyboard_flow() {
    init_testing();
    let win = HudWindow::new().unwrap();
    win.show().unwrap();

    let confirmed = Rc::new(RefCell::new(0usize));
    let cancelled = Rc::new(RefCell::new(0usize));
    let c1 = confirmed.clone();
    let c2 = cancelled.clone();
    win.on_confirmed(move || *c1.borrow_mut() += 1);
    win.on_confirm_cancelled(move || *c2.borrow_mut() += 1);

    win.set_is_confirm_mode(true);
    send_key(&win, "y");
    assert_eq!(*confirmed.borrow(), 1);

    send_key(&win, "\n");
    assert_eq!(*confirmed.borrow(), 2);

    send_key(&win, "n");
    assert_eq!(*cancelled.borrow(), 1);

    send_escape(&win);
    assert_eq!(*cancelled.borrow(), 2);
}

#[test]
fn input_mode_keyboard_flow() {
    init_testing();
    let win = HudWindow::new().unwrap();
    win.show().unwrap();

    let submitted: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let cancelled = Rc::new(RefCell::new(0usize));
    let s1 = submitted.clone();
    let c1 = cancelled.clone();
    win.on_input_submitted(move |val| s1.borrow_mut().push(val.to_string()));
    win.on_input_cancelled(move || *c1.borrow_mut() += 1);

    win.set_is_input_mode(true);
    win.set_input_value(SharedString::from("hello"));
    send_key(&win, "\n");
    assert_eq!(submitted.borrow().as_slice(), &["hello"]);

    win.set_input_value(SharedString::from("world"));
    send_escape(&win);
    assert_eq!(*cancelled.borrow(), 1);
}

#[test]
fn confirm_mode_takes_priority_over_input_mode_and_restores_focus() {
    init_testing();
    let win = HudWindow::new().unwrap();
    win.show().unwrap();

    let confirmed = Rc::new(RefCell::new(0usize));
    let submitted: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let c1 = confirmed.clone();
    let s1 = submitted.clone();
    win.on_confirmed(move || *c1.borrow_mut() += 1);
    win.on_input_submitted(move |val| s1.borrow_mut().push(val.to_string()));

    win.set_is_input_mode(true);
    win.set_is_confirm_mode(true);

    // Confirm takes priority
    send_key(&win, "y");
    assert_eq!(*confirmed.borrow(), 1);
    assert!(submitted.borrow().is_empty());

    // Turning off confirm restores focus to input_panel
    win.set_is_confirm_mode(false);
    win.set_input_value(SharedString::from("after"));
    send_key(&win, "\n");
    assert_eq!(submitted.borrow().as_slice(), &["after"]);
}

#[test]
fn layout_geometry_matches_hud_modes() {
    init_testing();
    let win = HudWindow::new().unwrap();
    win.show().unwrap();

    win.set_layout(SharedString::from("classic"));
    let classic_w = win.get_card_width();
    assert_eq!(classic_w, 360.0);
    assert!(win.get_card_height() > 0.0);

    win.set_layout(SharedString::from("compact"));
    let compact_w = win.get_card_width();
    assert_eq!(compact_w, 290.0);
    assert!(compact_w < classic_w);

    win.set_layout(SharedString::from("which-key"));
    let which_key_w = win.get_card_width();
    assert!(which_key_w > compact_w);
    assert!(win.get_card_height() > 0.0);

    win.set_compact_indicator(true);
    let indicator_w = win.get_card_width();
    assert!(indicator_w > 0.0);
    assert!(indicator_w < classic_w);
}

#[test]
fn which_key_height_grows_for_multiple_rows() {
    init_testing();
    let win = HudWindow::new().unwrap();
    win.show().unwrap();
    win.set_layout(SharedString::from("which-key"));
    win.set_columns(4);

    let make_items = |n: usize| {
        let items: Vec<ui::HudChordItem> = (0..n)
            .map(|i| ui::HudChordItem {
                key: SharedString::from(format!("{i}")),
                label: SharedString::from(format!("Action {i}")),
                desc: SharedString::default(),
                is_group: false,
                active: false,
                icon: slint::Image::default(),
            })
            .collect();
        slint::ModelRc::new(slint::VecModel::from(items))
    };

    win.set_items(make_items(4));
    let one_row_h = win.get_card_height();

    win.set_items(make_items(9));
    let three_rows_h = win.get_card_height();

    assert!(
        three_rows_h > one_row_h + 40.0,
        "expected 3 rows ({three_rows_h}) to be significantly taller than 1 row ({one_row_h})"
    );
}
