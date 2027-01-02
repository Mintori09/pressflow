use std::fmt::Write as _;

use config::action::WmAction;

const MOVE_STEP_PX: i32 = 80;
const RESIZE_STEP_PX: i32 = 80;

pub(crate) const KWIN_BRIDGE_PATH: &str = "/org/pressflow/KWinBridge";
pub(crate) const KWIN_BRIDGE_INTERFACE: &str = "org.pressflow.KWinBridge";

fn escape_js_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            ch if ch.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(ch));
            }
            ch => out.push(ch),
        }
    }
    out
}

pub(crate) fn active_window_watcher_script(service: &str, hud_pid: u32) -> String {
    let service = escape_js_string(service);
    format!(
        r#"(() => {{
const service = "{service}";
const hudPid = {hud_pid};
function report(win) {{
    if (!win || !win.normalWindow || win.pid === hudPid) return;
    const id = String(win.internalId || "");
    if (!id) return;
    callDBus(service, "{KWIN_BRIDGE_PATH}", "{KWIN_BRIDGE_INTERFACE}", "recordActiveWindow", id);
}}
report(workspace.activeWindow);
if (workspace.windowActivated && workspace.windowActivated.connect) {{
    workspace.windowActivated.connect(report);
}}
}})();"#
    )
}

/// Fallback limitation: if no identity was recorded yet or the tracked window
/// is gone, minimized, or on another desktop, the stacking-order heuristic can
/// pick the wrong window under focus-follows-mouse or when the intended window
/// was not the most recently raised one.
#[must_use]
pub(crate) fn refocus_target_window_script(target_window_id: Option<&str>, hud_pid: u32) -> String {
    let saved_id = match target_window_id {
        Some(id) if !id.is_empty() => format!("\"{}\"", escape_js_string(id)),
        _ => "null".to_string(),
    };
    format!(
        r#"(() => {{
const hudPid = {hud_pid};
const savedId = {saved_id};
const aw = workspace.activeWindow;
if (aw && aw.normalWindow && aw.pid !== hudPid) return;
const curDesk = workspace.currentDesktop;
function isCandidate(w) {{
    if (!w || !w.normalWindow || w.minimized || w.pid === hudPid) return false;
    return w.onAllDesktops || (w.desktops && w.desktops.includes(curDesk));
}}
const stack = workspace.stackingOrder || [];
if (savedId) {{
    for (let i = stack.length - 1; i >= 0; i--) {{
        const w = stack[i];
        if (isCandidate(w) && String(w.internalId) === savedId) {{
            workspace.activeWindow = w;
            return;
        }}
    }}
}}
for (let i = stack.length - 1; i >= 0; i--) {{
    const w = stack[i];
    if (isCandidate(w)) {{
        workspace.activeWindow = w;
        return;
    }}
}}
}})();"#
    )
}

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
        // Krohnkite registers this shortcut with a lowercase 'g'.
        WmAction::ResizeGrowWidth => Some("KrohnkitegrowWidth"),
        WmAction::ResizeShrinkWidth => Some("KrohnkiteShrinkWidth"),
        WmAction::ResizeGrowHeight => Some("KrohnkiteGrowHeight"),
        WmAction::ResizeShrinkHeight => Some("KrohnkiteShrinkHeight"),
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
    fn refocus_script_restores_saved_window_then_falls_back_to_stacking_order() {
        let script = refocus_target_window_script(Some("window-\"id"), 4242);
        assert!(script.contains("const hudPid = 4242;"));
        assert!(script.contains(r#"const savedId = "window-\"id";"#));
        assert!(script.contains("aw.pid !== hudPid"));
        assert!(script.contains("w.pid === hudPid"));
        assert!(script.contains("String(w.internalId) === savedId"));
        assert!(script.contains("workspace.stackingOrder"));
        assert!(script.contains("workspace.activeWindow = w"));
        assert!(!script.contains("resourceClass"));
        assert!(!script.contains("pressflow-hud"));

        let fallback = refocus_target_window_script(None, 4242);
        assert!(fallback.contains("const savedId = null;"));
    }

    #[test]
    fn watcher_script_reports_activations_to_bridge() {
        let script = active_window_watcher_script(":1.42", 777);
        assert!(script.contains(r#"const service = ":1.42";"#));
        assert!(script.contains("workspace.activeWindow"));
        assert!(script.contains("workspace.windowActivated.connect(report)"));
        assert!(script.contains("recordActiveWindow"));
        assert!(script.contains(r#"const hudPid = 777;"#));
    }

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
    fn krohnkite_shortcut_maps_focus_move_resize_and_toggle_float() {
        assert_eq!(
            krohnkite_shortcut_for(WmAction::FocusLeft),
            Some("KrohnkiteFocusLeft")
        );
        assert_eq!(
            krohnkite_shortcut_for(WmAction::MoveRight),
            Some("KrohnkiteShiftRight")
        );
        assert_eq!(
            krohnkite_shortcut_for(WmAction::ResizeGrowWidth),
            Some("KrohnkitegrowWidth")
        );
        assert_eq!(
            krohnkite_shortcut_for(WmAction::ResizeShrinkWidth),
            Some("KrohnkiteShrinkWidth")
        );
        assert_eq!(
            krohnkite_shortcut_for(WmAction::ResizeGrowHeight),
            Some("KrohnkiteGrowHeight")
        );
        assert_eq!(
            krohnkite_shortcut_for(WmAction::ResizeShrinkHeight),
            Some("KrohnkiteShrinkHeight")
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
