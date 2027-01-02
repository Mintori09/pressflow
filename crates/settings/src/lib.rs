mod desktop_scan;
mod io_callbacks;
mod lifecycle;
mod state;
mod toml_io;
mod tree_callbacks;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use config::{
    default_config_path,
    model::{CheatsheetIdleMode, ColorScheme, HeaderMode, HudAnchor, LayoutMode},
    validate::validate,
    watcher::ConfigManager,
};
use slint::ComponentHandle;
use slint::winit_030::{WinitWindowAccessor, winit::window::ResizeDirection};
use state::SettingsState;

pub fn open_settings(config_path: Option<PathBuf>) -> Result<(), slint::PlatformError> {
    let path_str = config_path
        .unwrap_or_else(default_config_path)
        .to_string_lossy()
        .into_owned();
    let manager = Arc::new(ConfigManager::new_or_fallback(&path_str));
    let config = (*manager.get()).clone();
    let health = manager.health();

    let report = validate(&config);
    let warnings = report
        .warnings
        .into_iter()
        .map(|w| format!("{}: {}", w.key, w.message))
        .collect();
    let mut initial_state = SettingsState::from_config(&config, health, warnings);
    initial_state.config_path = path_str;

    let prefs = ui::PreferencesWindow::new()?;
    let tree_model = Rc::new(slint::VecModel::from(Vec::<ui::TreeNodeItem>::new()));
    prefs.set_tree_nodes(slint::ModelRc::from(Rc::clone(&tree_model)));

    hydrate_preferences_window(&prefs, &initial_state, &tree_model);
    let state = Rc::new(RefCell::new(initial_state));

    let is_kde = std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.to_ascii_uppercase().contains("KDE"))
        .unwrap_or(false);
    prefs.set_window_control_style(if is_kde { "kde".into() } else { "gnome".into() });

    wire_preferences_window_controls(&prefs);
    lifecycle::wire_config_lifecycle(
        &prefs,
        Arc::clone(&manager),
        Rc::clone(&state),
        Rc::clone(&tree_model),
    );
    tree_callbacks::wire_chord_tree_crud(&prefs, Rc::clone(&state), Rc::clone(&tree_model));
    io_callbacks::wire_import_export(&prefs, Rc::clone(&state), Rc::clone(&tree_model));
    io_callbacks::wire_desktop_and_terminals(&prefs, Rc::clone(&state), Rc::clone(&tree_model));
    prefs.run()
}

pub fn hydrate_preferences_window(
    prefs: &ui::PreferencesWindow,
    state: &SettingsState,
    tree_model: &Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    let app = &state.config.appearance;
    prefs.set_header_mode(state.header_mode_str().into());
    prefs.set_color_scheme(state.color_scheme_str().into());
    prefs.set_hud_layout(state.hud_layout_str().into());
    prefs.set_corner_radius(app.corner_radius);
    prefs.set_border_width(app.border_width);
    prefs.set_window_opacity(app.window_opacity.clamp(0.0, 1.0) * 100.0);
    prefs.set_columns(app.columns as f32);
    prefs.set_hud_anchor(state.hud_anchor_str().into());
    prefs.set_hud_margin(app.hud_margin as f32);

    let beh = &state.config.behavior;
    prefs.set_cheatsheet_delay_ms(i32::try_from(beh.cheatsheet_delay_ms).unwrap_or(i32::MAX));
    prefs.set_cheatsheet_hidden(beh.cheatsheet_hidden);
    prefs.set_cheatsheet_idle_mode(state.cheatsheet_idle_mode_str().into());
    prefs.set_watchdog_secs(beh.watchdog_timeout_secs as f32);
    prefs.set_key_repeat_suppression(beh.key_repeat_suppression);
    prefs.set_auto_close(beh.auto_close);
    prefs.set_fetch_url_favicons(beh.fetch_url_favicons);
    prefs.set_show_app_icons(beh.show_app_icons);
    prefs.set_auto_reload_config(beh.auto_reload_config);
    prefs.set_allow_external_url_triggers(beh.allow_external_url_triggers);
    prefs.set_default_terminal(beh.default_terminal.as_str().into());

    prefs.set_config_invalid(state.config_invalid);
    prefs.set_config_error_summary(state.config_error_summary.as_str().into());
    prefs.set_config_error_location(state.config_error_location.as_str().into());
    prefs.set_config_path(state.config_path.as_str().into());
    prefs.set_has_unsaved_changes(state.has_unsaved_changes);

    let warnings: Vec<slint::SharedString> = state
        .validation_warnings
        .iter()
        .map(|w| w.as_str().into())
        .collect();
    prefs.set_validation_warnings(slint::ModelRc::new(slint::VecModel::from(warnings)));

    sync_tree_model(prefs, state, tree_model);
}

pub fn sync_tree_model(
    prefs: &ui::PreferencesWindow,
    state: &SettingsState,
    tree_model: &Rc<slint::VecModel<ui::TreeNodeItem>>,
) {
    let items: Vec<ui::TreeNodeItem> = state
        .flat_rows
        .iter()
        .map(ui::mappers::flat_chord_row_to_slint)
        .collect();
    tree_model.set_vec(items);
    prefs.set_duplicate_count(state.duplicate_count);
}

pub(crate) fn read_ui_into_config(prefs: &ui::PreferencesWindow, state: &mut SettingsState) {
    let app = &mut state.config.appearance;
    app.header_mode = match prefs.get_header_mode().as_str() {
        "integrated" => HeaderMode::Integrated,
        _ => HeaderMode::System,
    };
    app.color_scheme = match prefs.get_color_scheme().as_str() {
        "light" => ColorScheme::Light,
        "dark" => ColorScheme::Dark,
        _ => ColorScheme::System,
    };
    app.layout = match prefs.get_hud_layout().as_str() {
        "which-key" => LayoutMode::WhichKey,
        "compact" => LayoutMode::Compact,
        _ => LayoutMode::Classic,
    };
    app.corner_radius = prefs.get_corner_radius().max(0.0);
    app.border_width = prefs.get_border_width().max(0.0);
    app.window_opacity = (prefs.get_window_opacity() / 100.0).clamp(0.0, 1.0);
    app.columns = prefs.get_columns().round().max(1.0) as u32;
    app.hud_anchor = match prefs.get_hud_anchor().as_str() {
        "top" => HudAnchor::Top,
        "left" => HudAnchor::Left,
        "right" => HudAnchor::Right,
        "center" => HudAnchor::Center,
        "top-left" => HudAnchor::TopLeft,
        "top-right" => HudAnchor::TopRight,
        "bottom-left" => HudAnchor::BottomLeft,
        "bottom-right" => HudAnchor::BottomRight,
        _ => HudAnchor::Bottom,
    };
    app.hud_margin = prefs.get_hud_margin().round().max(0.0) as u32;

    let beh = &mut state.config.behavior;
    beh.cheatsheet_delay_ms = prefs.get_cheatsheet_delay_ms().max(0) as u64;
    beh.cheatsheet_hidden = prefs.get_cheatsheet_hidden();
    beh.cheatsheet_idle_mode = match prefs.get_cheatsheet_idle_mode().as_str() {
        "invisible" => CheatsheetIdleMode::Invisible,
        _ => CheatsheetIdleMode::Indicator,
    };
    beh.watchdog_timeout_secs = prefs.get_watchdog_secs().round().max(1.0) as u64;
    beh.key_repeat_suppression = prefs.get_key_repeat_suppression();
    beh.auto_close = prefs.get_auto_close();
    beh.fetch_url_favicons = prefs.get_fetch_url_favicons();
    beh.show_app_icons = prefs.get_show_app_icons();
    beh.auto_reload_config = prefs.get_auto_reload_config();
    beh.allow_external_url_triggers = prefs.get_allow_external_url_triggers();
    beh.default_terminal = prefs.get_default_terminal().to_string();
}

fn schedule_synthetic_pointer_release(weak: slint::Weak<ui::PreferencesWindow>) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(w) = weak.upgrade() {
            w.window()
                .dispatch_event(slint::platform::WindowEvent::PointerReleased {
                    position: slint::LogicalPosition::new(-1.0, -1.0),
                    button: slint::platform::PointerEventButton::Left,
                });
            w.window()
                .dispatch_event(slint::platform::WindowEvent::PointerExited);
        }
    });
}

fn wire_preferences_window_controls(prefs: &ui::PreferencesWindow) {
    let weak = prefs.as_weak();
    prefs.on_minimize_window(move || {
        if let Some(win) = weak.upgrade() {
            win.window().set_minimized(true);
        }
    });

    let weak = prefs.as_weak();
    prefs.on_toggle_maximize_window(move || {
        if let Some(win) = weak.upgrade() {
            let next = !win.window().is_maximized();
            win.window().set_maximized(next);
            win.set_is_maximized(next);
        }
    });

    let weak = prefs.as_weak();
    prefs.on_close_window(move || {
        if let Some(win) = weak.upgrade() {
            let _ = win.hide();
        }
    });

    let weak = prefs.as_weak();
    prefs.on_start_window_drag(move || {
        if let Some(win) = weak.upgrade() {
            let started = win
                .window()
                .with_winit_window(|winit_win| winit_win.drag_window().is_ok())
                .unwrap_or(false);
            if started {
                schedule_synthetic_pointer_release(weak.clone());
            }
        }
    });

    let weak = prefs.as_weak();
    prefs.on_start_window_resize(move |dir| {
        let direction = match dir.as_str() {
            "n" => ResizeDirection::North,
            "s" => ResizeDirection::South,
            "e" => ResizeDirection::East,
            "w" => ResizeDirection::West,
            "ne" => ResizeDirection::NorthEast,
            "nw" => ResizeDirection::NorthWest,
            "se" => ResizeDirection::SouthEast,
            "sw" => ResizeDirection::SouthWest,
            _ => return,
        };
        if let Some(win) = weak.upgrade() {
            let started = win
                .window()
                .with_winit_window(|winit_win| winit_win.drag_resize_window(direction).is_ok())
                .unwrap_or(false);
            if started {
                schedule_synthetic_pointer_release(weak.clone());
            }
        }
    });

    let weak = prefs.as_weak();
    prefs
        .window()
        .on_winit_window_event(move |_slint_win, event| {
            if matches!(
                event,
                slint::winit_030::winit::event::WindowEvent::Resized(_)
            ) && let Some(win) = weak.upgrade()
            {
                let maximized = win.window().is_maximized();
                if win.get_is_maximized() != maximized {
                    win.set_is_maximized(maximized);
                }
            }
            slint::winit_030::EventResult::Propagate
        });
}
