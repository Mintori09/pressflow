use config::{
    default_config_path,
    model::{Config, HeaderMode},
};
use slint::ComponentHandle;
use slint::winit_030::{WinitWindowAccessor, winit::window::ResizeDirection};

pub fn open_settings() {
    let config = std::fs::read_to_string(default_config_path())
        .ok()
        .and_then(|s| toml::from_str::<Config>(&s).ok())
        .unwrap_or_default();

    let prefs = ui::PreferencesWindow::new().expect("Failed to create PreferencesWindow");

    prefs.set_header_mode(match config.appearance.header_mode {
        HeaderMode::System => "system".into(),
        HeaderMode::Integrated => "integrated".into(),
    });

    let is_kde = std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.to_ascii_uppercase().contains("KDE"))
        .unwrap_or(false);
    prefs.set_window_control_style(if is_kde { "kde".into() } else { "gnome".into() });

    wire_preferences_window_controls(&prefs);
    prefs.run().expect("Failed to run PreferencesWindow");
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
            win.window().with_winit_window(|winit_win| {
                let _ = winit_win.drag_window();
            });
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
            win.window().with_winit_window(|winit_win| {
                let _ = winit_win.drag_resize_window(direction);
            });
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
