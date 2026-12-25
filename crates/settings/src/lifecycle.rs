use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use config::{
    error::ConfigError,
    validate::validate,
    watcher::{ConfigHealth, ConfigManager},
};

use super::state::SettingsState;
use super::{hydrate_preferences_window, read_ui_into_config};

fn format_warnings(config: &config::model::Config) -> Vec<String> {
    validate(config)
        .warnings
        .into_iter()
        .map(|w| format!("{}: {}", w.key, w.message))
        .collect()
}

fn spawn_xdg_open(path: String) {
    std::thread::spawn(move || {
        match std::process::Command::new("xdg-open").arg(&path).spawn() {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(err) => eprintln!("Failed to open config file with xdg-open: {err}"),
        }
    });
}

fn save_from_ui(
    win: &ui::PreferencesWindow,
    mgr: &ConfigManager,
    state: &Rc<RefCell<SettingsState>>,
    force: bool,
) -> Result<(), ConfigError> {
    let config = {
        let mut s = state.borrow_mut();
        read_ui_into_config(win, &mut s);
        s.config.clone()
    };
    mgr.save(&config, force)
}

fn reload_from_manager(
    prefs: &ui::PreferencesWindow,
    manager: &ConfigManager,
    state: &Rc<RefCell<SettingsState>>,
    tree_model: &Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    let config = (*manager.get()).clone();
    let health = manager.health();
    let warnings = format_warnings(&config);
    let snapshot = {
        let mut s = state.borrow_mut();
        let path = s.config_path.clone();
        *s = SettingsState::from_config(&config, health, warnings);
        s.config_path = path;
        s.clone()
    };
    hydrate_preferences_window(prefs, &snapshot, tree_model);
}

fn apply_save_success(win: &ui::PreferencesWindow, state: &Rc<RefCell<SettingsState>>) {
    let warnings: Vec<slint::SharedString> = {
        let mut s = state.borrow_mut();
        s.has_unsaved_changes = false;
        s.config_invalid = false;
        s.config_error_summary.clear();
        s.config_error_location.clear();
        s.validation_warnings = format_warnings(&s.config);
        s.validation_warnings
            .iter()
            .map(|w| w.as_str().into())
            .collect()
    };
    win.set_validation_warnings(slint::ModelRc::new(slint::VecModel::from(warnings)));
    win.set_has_unsaved_changes(false);
    win.set_config_invalid(false);
    win.set_config_error_summary("".into());
    win.set_config_error_location("".into());
}

fn apply_config_error(
    win: &ui::PreferencesWindow,
    state: &Rc<RefCell<SettingsState>>,
    msg: String,
) {
    {
        let mut s = state.borrow_mut();
        s.config_invalid = true;
        s.config_error_summary = msg.clone();
        s.config_error_location.clear();
    }
    win.set_config_invalid(true);
    win.set_config_error_summary(msg.into());
    win.set_config_error_location("".into());
}

pub(super) fn wire_config_lifecycle(
    prefs: &ui::PreferencesWindow,
    manager: Arc<ConfigManager>,
    state: Rc<RefCell<SettingsState>>,
    tree_model: Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    let weak = prefs.as_weak();
    let mgr = Arc::clone(&manager);
    let st = Rc::clone(&state);
    prefs.on_save_and_apply(move || {
        let Some(win) = weak.upgrade() else { return };
        let res = save_from_ui(&win, &mgr, &st, false);
        match res {
            Ok(()) => {
                apply_save_success(&win, &st);
            }
            Err(ConfigError::Conflict) => {
                win.set_conflict_modal_open(true);
            }
            Err(err) => {
                apply_config_error(&win, &st, err.to_string());
            }
        }
    });

    let weak = prefs.as_weak();
    let mgr = Arc::clone(&manager);
    let st = Rc::clone(&state);
    prefs.on_conflict_overwrite(move || {
        let Some(win) = weak.upgrade() else { return };
        let res = save_from_ui(&win, &mgr, &st, true);
        win.set_conflict_modal_open(false);
        match res {
            Ok(()) => {
                apply_save_success(&win, &st);
            }
            Err(err) => {
                apply_config_error(&win, &st, err.to_string());
            }
        }
    });

    let weak = prefs.as_weak();
    let mgr = Arc::clone(&manager);
    let st = Rc::clone(&state);
    let tm = Rc::clone(&tree_model);
    prefs.on_conflict_reload(move || {
        let Some(win) = weak.upgrade() else { return };
        match mgr.reload() {
            Ok(()) => {
                reload_from_manager(&win, &mgr, &st, &tm);
                win.set_conflict_modal_open(false);
            }
            Err(err) => {
                win.set_conflict_modal_open(false);
                apply_config_error(&win, &st, format!("Reload failed: {err}"));
            }
        }
    });

    let weak = prefs.as_weak();
    prefs.on_conflict_cancel(move || {
        if let Some(win) = weak.upgrade() {
            win.set_conflict_modal_open(false);
        }
    });

    let weak = prefs.as_weak();
    let st = Rc::clone(&state);
    let tm = Rc::clone(&tree_model);
    prefs.on_reset_config(move || {
        let Some(win) = weak.upgrade() else { return };
        let snapshot = {
            let mut s = st.borrow_mut();
            let path = s.config_path.clone();
            *s = SettingsState::from_config(
                &config::model::Config::default(),
                ConfigHealth::Valid,
                vec![],
            );
            s.config_path = path;
            s.has_unsaved_changes = true;
            s.clone()
        };
        hydrate_preferences_window(&win, &snapshot, &tm);
        win.set_conflict_modal_open(false);
    });

    let weak = prefs.as_weak();
    let mgr = Arc::clone(&manager);
    let st = Rc::clone(&state);
    let tm = Rc::clone(&tree_model);
    prefs.on_reload_config(move || {
        let Some(win) = weak.upgrade() else { return };
        if let Err(err) = mgr.reload() {
            apply_config_error(&win, &st, format!("Reload failed: {err}"));
        } else {
            reload_from_manager(&win, &mgr, &st, &tm);
        }
    });

    let weak = prefs.as_weak();
    let mgr = Arc::clone(&manager);
    let st = Rc::clone(&state);
    let tm = Rc::clone(&tree_model);
    prefs.on_backup_and_reset_config(move || {
        let Some(win) = weak.upgrade() else { return };
        win.set_conflict_modal_open(false);
        if let Err(err) = mgr.backup_and_reset() {
            apply_config_error(&win, &st, format!("Backup and reset failed: {err}"));
        } else {
            reload_from_manager(&win, &mgr, &st, &tm);
        }
    });

    let path_for_open = manager.path().to_string();
    prefs.on_open_config_file(move || {
        spawn_xdg_open(path_for_open.clone());
    });

    let path_for_edit = manager.path().to_string();
    prefs.on_edit_toml(move || {
        spawn_xdg_open(path_for_edit.clone());
    });
}
