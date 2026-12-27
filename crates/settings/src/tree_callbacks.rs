use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

use super::state::SettingsState;

fn map_rows(s: &SettingsState) -> Vec<ui::TreeNodeItem> {
    s.flat_rows
        .iter()
        .map(ui::mappers::flat_chord_row_to_slint)
        .collect()
}

fn sync_window_flags(
    win: &ui::PreferencesWindow,
    has_unsaved: bool,
    dup_count: i32,
    cfg_invalid: bool,
    cfg_err_summary: String,
) {
    win.set_has_unsaved_changes(has_unsaved);
    win.set_config_invalid(cfg_invalid);
    win.set_config_error_summary(cfg_err_summary.into());
    win.set_duplicate_count(dup_count);
}

pub(super) fn apply_tree_mutation(
    weak: &slint::Weak<ui::PreferencesWindow>,
    state: &Rc<RefCell<SettingsState>>,
    tree_model: &Rc<slint::VecModel<ui::TreeNodeItem>>,
    f: impl FnOnce(&mut SettingsState),
) {
    let Some(win) = weak.upgrade() else { return };
    let (has_unsaved, dup_count, cfg_invalid, cfg_err_summary, items) = {
        let mut s = state.borrow_mut();
        f(&mut s);
        (
            s.has_unsaved_changes,
            s.duplicate_count,
            s.config_invalid,
            s.config_error_summary.clone(),
            map_rows(&s),
        )
    };
    tree_model.set_vec(items);
    sync_window_flags(&win, has_unsaved, dup_count, cfg_invalid, cfg_err_summary);
}

fn apply_row_mutation(
    weak: &slint::Weak<ui::PreferencesWindow>,
    state: &Rc<RefCell<SettingsState>>,
    tree_model: &Rc<slint::VecModel<ui::TreeNodeItem>>,
    row_idx: i32,
    f: impl FnOnce(&mut SettingsState),
) {
    use slint::Model;
    if !state.borrow().search_query.trim().is_empty() {
        apply_tree_mutation(weak, state, tree_model, f);
        return;
    }
    let Some(win) = weak.upgrade() else { return };
    let (has_unsaved, dup_count, row_item) = {
        let mut s = state.borrow_mut();
        f(&mut s);
        let item = usize::try_from(row_idx)
            .ok()
            .and_then(|i| s.flat_rows.get(i))
            .map(ui::mappers::flat_chord_row_to_slint);
        (s.has_unsaved_changes, s.duplicate_count, item)
    };
    win.set_has_unsaved_changes(has_unsaved);
    win.set_duplicate_count(dup_count);
    if let (Some(item), Ok(idx)) = (row_item, usize::try_from(row_idx))
        && idx < tree_model.row_count()
    {
        tree_model.set_row_data(idx, item);
    }
}

fn reset_drag_ui(win: &ui::PreferencesWindow) {
    win.set_drag_active(false);
    win.set_drag_src_idx(-1);
    win.set_drag_src_end(-1);
    win.set_drag_target_idx(-1);
    win.set_drop_into_idx(-1);
    win.set_drop_indicator_y(-1.0);
    win.set_drop_indicator_x(0.0);
}

pub(super) fn wire_chord_tree_crud(
    prefs: &ui::PreferencesWindow,
    state: Rc<RefCell<SettingsState>>,
    tree_model: Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    macro_rules! wire_idx {
        ($cb:ident, $method:ident) => {{
            let weak = prefs.as_weak();
            let st = Rc::clone(&state);
            let tm = Rc::clone(&tree_model);
            prefs.$cb(move |idx| {
                apply_tree_mutation(&weak, &st, &tm, |s| s.$method(idx));
            });
        }};
    }
    macro_rules! wire_unit {
        ($cb:ident, $method:ident) => {{
            let weak = prefs.as_weak();
            let st = Rc::clone(&state);
            let tm = Rc::clone(&tree_model);
            prefs.$cb(move || {
                apply_tree_mutation(&weak, &st, &tm, |s| s.$method());
            });
        }};
    }

    {
        let weak = prefs.as_weak();
        let st = Rc::clone(&state);
        let tm = Rc::clone(&tree_model);
        prefs.on_update_key(move |idx, val| {
            let Some(win) = weak.upgrade() else { return };
            let outcome = {
                let mut s = st.borrow_mut();
                match s.update_key(idx, val.as_str()) {
                    Ok(()) => Ok((
                        s.has_unsaved_changes,
                        s.duplicate_count,
                        s.config_invalid,
                        s.config_error_summary.clone(),
                        map_rows(&s),
                    )),
                    Err(msg) => Err(msg),
                }
            };
            match outcome {
                Ok((has_unsaved, dup_count, cfg_invalid, cfg_err_summary, items)) => {
                    tm.set_vec(items);
                    sync_window_flags(&win, has_unsaved, dup_count, cfg_invalid, cfg_err_summary);
                }
                Err(msg) => {
                    win.set_config_invalid(true);
                    win.set_config_error_summary(msg.into());
                }
            }
        });
    }
    macro_rules! wire_row_idx_str {
        ($cb:ident, $method:ident) => {{
            let weak = prefs.as_weak();
            let st = Rc::clone(&state);
            let tm = Rc::clone(&tree_model);
            prefs.$cb(move |idx, val| {
                apply_row_mutation(&weak, &st, &tm, idx, |s| s.$method(idx, val.as_str()));
            });
        }};
    }
    macro_rules! wire_row_idx {
        ($cb:ident, $method:ident) => {{
            let weak = prefs.as_weak();
            let st = Rc::clone(&state);
            let tm = Rc::clone(&tree_model);
            prefs.$cb(move |idx| {
                apply_row_mutation(&weak, &st, &tm, idx, |s| s.$method(idx));
            });
        }};
    }
    wire_row_idx_str!(on_set_type, set_type);
    wire_row_idx_str!(on_update_label, update_label);
    wire_row_idx_str!(on_update_command, update_command);
    wire_row_idx_str!(on_update_volume_step, update_volume_step);

    wire_row_idx!(on_toggle_focus_app, toggle_focus_app);
    wire_row_idx!(on_toggle_repeat_mode, toggle_repeat_mode);
    wire_row_idx!(on_toggle_input, toggle_input);
    wire_row_idx!(on_toggle_ask, toggle_ask);
    wire_row_idx!(on_toggle_terminal, toggle_terminal);
    wire_idx!(on_add_child_action, add_child_action);
    wire_idx!(on_add_child_group, add_child_group);
    wire_idx!(on_duplicate_node, duplicate_node);
    wire_idx!(on_delete_node, delete_node);

    wire_unit!(on_add_action, add_action);
    wire_unit!(on_add_group, add_group);

    wire_idx!(on_toggle_expand, toggle_expand);
    wire_unit!(on_expand_all, expand_all);
    wire_unit!(on_collapse_all, collapse_all);

    macro_rules! wire_str {
        ($cb:ident, $method:ident) => {{
            let weak = prefs.as_weak();
            let st = Rc::clone(&state);
            let tm = Rc::clone(&tree_model);
            prefs.$cb(move |val| {
                apply_tree_mutation(&weak, &st, &tm, |s| s.$method(val.as_str()));
            });
        }};
    }
    wire_str!(on_filter_nodes, filter_nodes);
    wire_str!(on_sort_tree, sort_tree);

    wire_drag_and_drop(prefs, state, tree_model);
}

fn wire_drag_and_drop(
    prefs: &ui::PreferencesWindow,
    state: Rc<RefCell<SettingsState>>,
    tree_model: Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    prefs.on_drag_move(move |src_idx, _x, y| {
        let Some(win) = weak.upgrade() else { return };
        let target_idx = win.get_drag_target_idx();
        let is_new_drag = !win.get_drag_active() || win.get_drag_src_idx() != src_idx;
        let (src_end, preview) = {
            let mut s = st.borrow_mut();
            if is_new_drag {
                s.drag_start(src_idx);
            }
            let src_end = is_new_drag.then(|| s.drag_src_end(src_idx));
            let preview = s.compute_drop_preview(src_idx, target_idx, y);
            (src_end, preview)
        };
        if !win.get_drag_active() {
            win.set_drag_active(true);
        }
        if win.get_drag_src_idx() != src_idx {
            win.set_drag_src_idx(src_idx);
        }
        if let Some(src_end) = src_end
            && win.get_drag_src_end() != src_end
        {
            win.set_drag_src_end(src_end);
        }
        if (win.get_drop_indicator_y() - preview.indicator_y).abs() > 0.5 {
            win.set_drop_indicator_y(preview.indicator_y);
        }
        if (win.get_drop_indicator_x() - preview.indicator_x).abs() > 0.5 {
            win.set_drop_indicator_x(preview.indicator_x);
        }
        if win.get_drop_into_idx() != preview.drop_into_idx {
            win.set_drop_into_idx(preview.drop_into_idx);
        }
    });

    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    let tm = Rc::clone(&tree_model);
    prefs.on_drag_drop(move |src_idx, _x, y| {
        let Some(win) = weak.upgrade() else { return };
        let target_idx = win.get_drag_target_idx();
        let (has_unsaved, dup_count, cfg_invalid, cfg_err_summary, items) = {
            let mut s = st.borrow_mut();
            let moved = if y >= 0.0 && target_idx >= 0 {
                s.drag_drop_at(src_idx, target_idx, y)
            } else {
                s.drag_cancel();
                false
            };
            let items = moved.then(|| map_rows(&s));
            (
                s.has_unsaved_changes,
                s.duplicate_count,
                s.config_invalid,
                s.config_error_summary.clone(),
                items,
            )
        };
        if let Some(items) = items {
            tm.set_vec(items);
        }
        sync_window_flags(&win, has_unsaved, dup_count, cfg_invalid, cfg_err_summary);
        reset_drag_ui(&win);
    });

    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    prefs.on_drag_cancel(move || {
        st.borrow_mut().drag_cancel();
        if let Some(win) = weak.upgrade() {
            reset_drag_ui(&win);
        }
    });
}
