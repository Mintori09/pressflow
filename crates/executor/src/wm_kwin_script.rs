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
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.x -= {MOVE_STEP_PX};\nwin.frameGeometry = g;"
        ),
        WmAction::MoveRight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.x += {MOVE_STEP_PX};\nwin.frameGeometry = g;"
        ),
        WmAction::MoveUp => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.y -= {MOVE_STEP_PX};\nwin.frameGeometry = g;"
        ),
        WmAction::MoveDown => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.y += {MOVE_STEP_PX};\nwin.frameGeometry = g;"
        ),
        WmAction::ResizeGrowWidth => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.width += {RESIZE_STEP_PX};\nwin.frameGeometry = g;"
        ),
        WmAction::ResizeShrinkWidth => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.width = Math.min(g.width, Math.max(100, g.width - {RESIZE_STEP_PX}));\nwin.frameGeometry = g;"
        ),
        WmAction::ResizeGrowHeight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.height += {RESIZE_STEP_PX};\nwin.frameGeometry = g;"
        ),
        WmAction::ResizeShrinkHeight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.height = Math.min(g.height, Math.max(100, g.height - {RESIZE_STEP_PX}));\nwin.frameGeometry = g;"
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
