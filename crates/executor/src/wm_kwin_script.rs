use config::action::WmAction;

const MOVE_STEP_PX: i32 = 80;
const RESIZE_STEP_PX: i32 = 80;

#[must_use]
pub fn shortcut_name_for(action: WmAction) -> Option<&'static str> {
    match action {
        WmAction::FocusLeft => Some("Switch Window Left"),
        WmAction::FocusRight => Some("Switch Window Right"),
        WmAction::FocusUp => Some("Switch Window Up"),
        WmAction::FocusDown => Some("Switch Window Down"),
        WmAction::ToggleFullscreen => Some("Window Fullscreen"),
        WmAction::MoveNextMonitor => Some("Window to Next Screen"),
        WmAction::MovePrevMonitor => Some("Window to Previous Screen"),
        _ => None,
    }
}

#[must_use]
pub fn krohnkite_shortcut_for(action: WmAction) -> Option<&'static str> {
    match action {
        WmAction::FocusLeft => Some("KrohnkiteFocusLeft"),
        WmAction::FocusRight => Some("KrohnkiteFocusRight"),
        WmAction::FocusUp => Some("KrohnkiteFocusUp"),
        WmAction::FocusDown => Some("KrohnkiteFocusDown"),
        WmAction::MoveLeft => Some("KrohnkiteShiftLeft"),
        WmAction::MoveRight => Some("KrohnkiteShiftRight"),
        WmAction::MoveUp => Some("KrohnkiteShiftUp"),
        WmAction::MoveDown => Some("KrohnkiteShiftDown"),
        WmAction::ToggleFloating => Some("KrohnkiteToggleFloat"),
        _ => None,
    }
}

#[must_use]
pub fn build_kwin_script(action: WmAction, last_desktop: Option<u32>) -> Option<String> {
    let script = match action {
        WmAction::MoveLeft => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x - {MOVE_STEP_PX}, y: g.y, width: g.width, height: g.height }};"
        ),
        WmAction::MoveRight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x + {MOVE_STEP_PX}, y: g.y, width: g.width, height: g.height }};"
        ),
        WmAction::MoveUp => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x, y: g.y - {MOVE_STEP_PX}, width: g.width, height: g.height }};"
        ),
        WmAction::MoveDown => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x, y: g.y + {MOVE_STEP_PX}, width: g.width, height: g.height }};"
        ),
        WmAction::ResizeGrowWidth => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x, y: g.y, width: g.width + {RESIZE_STEP_PX}, height: g.height }};"
        ),
        WmAction::ResizeShrinkWidth => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x, y: g.y, width: Math.min(g.width, Math.max(100, g.width - {RESIZE_STEP_PX})), height: g.height }};"
        ),
        WmAction::ResizeGrowHeight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x, y: g.y, width: g.width, height: g.height + {RESIZE_STEP_PX} }};"
        ),
        WmAction::ResizeShrinkHeight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = win.frameGeometry;\nwin.frameGeometry = {{ x: g.x, y: g.y, width: g.width, height: Math.min(g.height, Math.max(100, g.height - {RESIZE_STEP_PX})) }};"
        ),
        WmAction::ToggleFloating => {
            // On stock floating KWin this is a one-way un-tile / unmaximize.
            "const win = workspace.activeWindow;\nif (!win) return;\nif (win.tile) { win.tile = null; }\nwin.setMaximize(false, false);".to_string()
        }
        WmAction::MoveNextDesktop => {
            "const win = workspace.activeWindow;\nif (!win) return;\nconst cur = workspace.desktops.indexOf(workspace.currentDesktop);\nif (cur < 0 || workspace.desktops.length === 0) return;\nconst next = workspace.desktops[(cur + 1) % workspace.desktops.length];\nwin.desktops = [next];\nworkspace.currentDesktop = next;".to_string()
        }
        WmAction::MovePrevDesktop => {
            "const win = workspace.activeWindow;\nif (!win) return;\nconst cur = workspace.desktops.indexOf(workspace.currentDesktop);\nif (cur < 0 || workspace.desktops.length === 0) return;\nconst prev = workspace.desktops[(cur - 1 + workspace.desktops.length) % workspace.desktops.length];\nwin.desktops = [prev];\nworkspace.currentDesktop = prev;".to_string()
        }
        WmAction::MoveLastDesktop => {
            let target = last_desktop?;
            let idx = target.saturating_sub(1);
            format!(
                "const win = workspace.activeWindow;\nif (!win) return;\nconst idx = {idx};\nif (idx < 0 || idx >= workspace.desktops.length) return;\nconst target = workspace.desktops[idx];\nwin.desktops = [target];\nworkspace.currentDesktop = target;"
            )
        }
        WmAction::MoveToDesktop(n) => {
            let idx = n.saturating_sub(1);
            format!(
                "const win = workspace.activeWindow;\nif (!win) return;\nconst idx = {idx};\nif (idx < 0 || idx >= workspace.desktops.length) return;\nconst target = workspace.desktops[idx];\nwin.desktops = [target];\nworkspace.currentDesktop = target;"
            )
        }
        WmAction::MoveNextDesktopSilent => {
            "const win = workspace.activeWindow;\nif (!win) return;\nconst cur = workspace.desktops.indexOf(workspace.currentDesktop);\nif (cur < 0 || workspace.desktops.length === 0) return;\nconst next = workspace.desktops[(cur + 1) % workspace.desktops.length];\nwin.desktops = [next];".to_string()
        }
        WmAction::MovePrevDesktopSilent => {
            "const win = workspace.activeWindow;\nif (!win) return;\nconst cur = workspace.desktops.indexOf(workspace.currentDesktop);\nif (cur < 0 || workspace.desktops.length === 0) return;\nconst prev = workspace.desktops[(cur - 1 + workspace.desktops.length) % workspace.desktops.length];\nwin.desktops = [prev];".to_string()
        }
        WmAction::MoveToDesktopSilent(n) => {
            let idx = n.saturating_sub(1);
            format!(
                "const win = workspace.activeWindow;\nif (!win) return;\nconst idx = {idx};\nif (idx < 0 || idx >= workspace.desktops.length) return;\nconst target = workspace.desktops[idx];\nwin.desktops = [target];"
            )
        }
        _ => return None,
    };
    Some(format!("(() => {{\n{script}\n}})();"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_name_maps_expected_actions() {
        assert_eq!(
            shortcut_name_for(WmAction::FocusLeft),
            Some("Switch Window Left")
        );
        assert_eq!(
            shortcut_name_for(WmAction::ToggleFullscreen),
            Some("Window Fullscreen")
        );
        assert_eq!(
            shortcut_name_for(WmAction::MoveNextMonitor),
            Some("Window to Next Screen")
        );
        assert_eq!(shortcut_name_for(WmAction::ToggleFloating), None);
    }

    #[test]
    fn krohnkite_shortcut_maps_focus_move_and_toggle_float() {
        assert_eq!(
            krohnkite_shortcut_for(WmAction::FocusLeft),
            Some("KrohnkiteFocusLeft")
        );
        assert_eq!(
            krohnkite_shortcut_for(WmAction::MoveRight),
            Some("KrohnkiteShiftRight")
        );
        assert_eq!(
            krohnkite_shortcut_for(WmAction::ToggleFloating),
            Some("KrohnkiteToggleFloat")
        );
        assert_eq!(krohnkite_shortcut_for(WmAction::ToggleFullscreen), None);
    }

    #[test]
    fn build_kwin_script_uses_plasma_6_api_and_guards() {
        let actions = [
            WmAction::MoveLeft,
            WmAction::MoveRight,
            WmAction::MoveUp,
            WmAction::MoveDown,
            WmAction::ResizeGrowWidth,
            WmAction::ResizeShrinkWidth,
            WmAction::ResizeGrowHeight,
            WmAction::ResizeShrinkHeight,
            WmAction::ToggleFloating,
            WmAction::MoveNextDesktop,
            WmAction::MovePrevDesktop,
            WmAction::MoveLastDesktop,
            WmAction::MoveToDesktop(2),
            WmAction::MoveNextDesktopSilent,
            WmAction::MovePrevDesktopSilent,
            WmAction::MoveToDesktopSilent(3),
        ];

        for action in actions {
            let script = build_kwin_script(action, Some(1))
                .unwrap_or_else(|| panic!("expected script for {action:?}"));
            assert!(
                script.starts_with("(() => {\n") && script.ends_with("\n})();"),
                "script must be wrapped in IIFE for QJSEngine: {action:?}"
            );
            assert!(
                script.contains("workspace.activeWindow"),
                "missing activeWindow for {action:?}"
            );
            assert!(
                script.contains("if (!win) return;"),
                "missing null guard for {action:?}"
            );
            assert!(
                !script.contains("activeClient"),
                "found Plasma 5 activeClient in {action:?}"
            );
        }

        let resize = build_kwin_script(WmAction::ResizeGrowWidth, None).unwrap();
        assert!(resize.contains(
            "win.frameGeometry = { x: g.x, y: g.y, width: g.width + 80, height: g.height }"
        ));

        let floating = build_kwin_script(WmAction::ToggleFloating, None).unwrap();
        assert!(floating.contains("win.tile = null"));
        assert!(floating.contains("win.setMaximize(false, false)"));

        let to_desktop = build_kwin_script(WmAction::MoveToDesktop(2), None).unwrap();
        assert!(to_desktop.contains("const idx = 1;"));
        assert!(to_desktop.contains("idx >= workspace.desktops.length"));

        let silent = build_kwin_script(WmAction::MoveToDesktopSilent(3), None).unwrap();
        assert!(silent.contains("win.desktops = [target];"));
        assert!(!silent.contains("workspace.currentDesktop = target"));

        assert!(build_kwin_script(WmAction::MoveLastDesktop, None).is_none());
    }
}
