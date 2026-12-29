#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use config::action::WmAction;
use pressflow_core::ExecutionError;
use zbus::blocking::Connection;

use crate::wm_adapter::{WM_CLI_TIMEOUT, WmAdapter, WmBackendKind};

const MOVE_STEP_PX: i32 = 80;
const RESIZE_STEP_PX: i32 = 80;
static SCRIPT_COUNTER: AtomicU64 = AtomicU64::new(1);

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
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.width = Math.max(100, g.width - {RESIZE_STEP_PX});\nwin.frameGeometry = g;"
        ),
        WmAction::ResizeGrowHeight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.height += {RESIZE_STEP_PX};\nwin.frameGeometry = g;"
        ),
        WmAction::ResizeShrinkHeight => format!(
            "const win = workspace.activeWindow;\nif (!win) return;\nconst g = Object.assign({{}}, win.frameGeometry);\ng.height = Math.max(100, g.height - {RESIZE_STEP_PX});\nwin.frameGeometry = g;"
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

#[derive(Default)]
struct KWinState {
    conn: Option<Connection>,
    current_desktop: Option<u32>,
    last_desktop: Option<u32>,
}

impl KWinState {
    fn connection(&mut self) -> Result<&Connection, ExecutionError> {
        if self.conn.is_none() {
            let builder = zbus::blocking::connection::Builder::session()
                .map_err(|err| {
                    ExecutionError::CommandFailed(format!(
                        "failed to build session D-Bus connection: {err}"
                    ))
                })?
                .method_timeout(WM_CLI_TIMEOUT);
            let conn = builder.build().map_err(|err| {
                ExecutionError::CommandFailed(format!("failed to connect to session D-Bus: {err}"))
            })?;
            if let Ok(cur) = KWinAdapter::current_desktop(&conn) {
                self.current_desktop = Some(cur);
            }
            self.conn = Some(conn);
        }
        Ok(self.conn.as_ref().expect("connection initialized"))
    }
}

struct KWinScriptGuard<'a> {
    conn: &'a Connection,
    path: PathBuf,
    temp_dir: Option<PathBuf>,
    plugin_name: String,
    loaded: bool,
}

impl Drop for KWinScriptGuard<'_> {
    fn drop(&mut self) {
        if self.loaded {
            let _ = self.conn.call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                "unloadScript",
                &(self.plugin_name.as_str(),),
            );
        }
        let _ = fs::remove_file(&self.path);
        if let Some(dir) = &self.temp_dir {
            let _ = fs::remove_dir(dir);
        }
    }
}

#[derive(Default)]
pub struct KWinAdapter {
    state: Mutex<KWinState>,
}

impl KWinAdapter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn invoke_shortcut(conn: &Connection, shortcut: &str) -> Result<(), ExecutionError> {
        conn.call_method(
            Some("org.kde.kglobalaccel"),
            "/component/kwin",
            Some("org.kde.kglobalaccel.Component"),
            "invokeShortcut",
            &(shortcut,),
        )
        .map_err(|err| {
            ExecutionError::CommandFailed(format!("kglobalaccel invokeShortcut failed: {err}"))
        })?;
        Ok(())
    }

    fn current_desktop(conn: &Connection) -> Result<u32, ExecutionError> {
        let reply = conn
            .call_method(
                Some("org.kde.KWin"),
                "/KWin",
                Some("org.kde.KWin"),
                "currentDesktop",
                &(),
            )
            .map_err(|err| {
                ExecutionError::CommandFailed(format!("KWin currentDesktop failed: {err}"))
            })?;
        let desktop: i32 = reply.body().deserialize().map_err(|err| {
            ExecutionError::CommandFailed(format!("invalid currentDesktop reply: {err}"))
        })?;
        u32::try_from(desktop).map_err(|_| {
            ExecutionError::CommandFailed(format!("unexpected negative desktop index: {desktop}"))
        })
    }

    fn set_current_desktop(conn: &Connection, target: u32) -> Result<(), ExecutionError> {
        let desktop = i32::try_from(target).map_err(|_| {
            ExecutionError::CommandFailed(format!("desktop index out of i32 range: {target}"))
        })?;
        conn.call_method(
            Some("org.kde.KWin"),
            "/KWin",
            Some("org.kde.KWin"),
            "setCurrentDesktop",
            &(desktop,),
        )
        .map_err(|err| {
            ExecutionError::CommandFailed(format!("KWin setCurrentDesktop failed: {err}"))
        })?;
        Ok(())
    }

    fn call_kwin_void(conn: &Connection, method: &str) -> Result<(), ExecutionError> {
        conn.call_method(
            Some("org.kde.KWin"),
            "/KWin",
            Some("org.kde.KWin"),
            method,
            &(),
        )
        .map_err(|err| ExecutionError::CommandFailed(format!("KWin {method} failed: {err}")))?;
        Ok(())
    }

    fn create_script_dir(id: u64, pid: u32) -> Result<(PathBuf, Option<PathBuf>), ExecutionError> {
        if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
            let base_dir = PathBuf::from(dir).join("pressflow");
            let mut dir_builder = fs::DirBuilder::new();
            dir_builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                dir_builder.mode(0o700);
            }
            dir_builder.create(&base_dir).map_err(|err| {
                ExecutionError::CommandFailed(format!(
                    "failed to create {}: {err}",
                    base_dir.display()
                ))
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let meta = fs::symlink_metadata(&base_dir).map_err(|err| {
                    ExecutionError::CommandFailed(format!(
                        "failed to stat {}: {err}",
                        base_dir.display()
                    ))
                })?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(ExecutionError::CommandFailed(format!(
                        "script dir {} is not a real directory",
                        base_dir.display()
                    )));
                }
                if (meta.permissions().mode() & 0o077) != 0 {
                    return Err(ExecutionError::CommandFailed(format!(
                        "script dir {} has insecure permissions",
                        base_dir.display()
                    )));
                }
            }
            return Ok((base_dir, None));
        }

        let fallback = env::temp_dir().join(format!("pressflow-{pid}-{id}"));
        let mut dir_builder = fs::DirBuilder::new();
        dir_builder.recursive(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir_builder.mode(0o700);
        }
        dir_builder.create(&fallback).map_err(|err| {
            ExecutionError::CommandFailed(format!(
                "failed to create private temp dir {}: {err}",
                fallback.display()
            ))
        })?;
        Ok((fallback.clone(), Some(fallback)))
    }

    fn run_kwin_script(conn: &Connection, script: &str) -> Result<(), ExecutionError> {
        let id = SCRIPT_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let (base_dir, temp_dir) = Self::create_script_dir(id, pid)?;

        let plugin_name = format!("pressflow-wm-{pid}-{id}");
        let path = base_dir.join(format!("kwin-{pid}-{id}.js"));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.open(&path).map_err(|err| {
            if let Some(dir) = &temp_dir {
                let _ = fs::remove_dir(dir);
            }
            ExecutionError::CommandFailed(format!("failed to create KWin script: {err}"))
        })?;

        let mut guard = KWinScriptGuard {
            conn,
            path: path.clone(),
            temp_dir,
            plugin_name: plugin_name.clone(),
            loaded: false,
        };

        file.write_all(script.as_bytes()).map_err(|err| {
            ExecutionError::CommandFailed(format!("failed to write KWin script: {err}"))
        })?;

        let path_str = path.to_string_lossy();
        let reply = conn
            .call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                "loadScript",
                &(path_str.as_ref(), plugin_name.as_str()),
            )
            .map_err(|err| {
                ExecutionError::CommandFailed(format!("KWin loadScript failed: {err}"))
            })?;

        let script_id: i32 = reply.body().deserialize().map_err(|err| {
            ExecutionError::CommandFailed(format!("invalid loadScript reply: {err}"))
        })?;
        if script_id < 0 {
            return Err(ExecutionError::CommandFailed(
                "KWin loadScript returned -1".into(),
            ));
        }
        guard.loaded = true;

        let obj_path = format!("/Scripting/Script{script_id}");
        conn.call_method(
            Some("org.kde.KWin"),
            obj_path.as_str(),
            Some("org.kde.kwin.Script"),
            "run",
            &(),
        )
        .map_err(|err| ExecutionError::CommandFailed(format!("KWin Script.run failed: {err}")))?;
        Ok(())
    }
}

impl KWinAdapter {
    fn is_krohnkite_loaded(conn: &Connection) -> bool {
        conn.call_method(
            Some("org.kde.KWin"),
            "/Scripting",
            Some("org.kde.kwin.Scripting"),
            "isScriptLoaded",
            &("krohnkite",),
        )
        .ok()
        .and_then(|reply| reply.body().deserialize::<bool>().ok())
        .unwrap_or(false)
    }

    fn execute_with_state(state: &mut KWinState, action: WmAction) -> Result<(), ExecutionError> {
        let last_desktop = state.last_desktop;
        let conn = state.connection()?;

        if let Some(krohnkite_shortcut) = krohnkite_shortcut_for(action)
            && Self::is_krohnkite_loaded(conn)
        {
            return Self::invoke_shortcut(conn, krohnkite_shortcut);
        }

        if let Some(shortcut) = shortcut_name_for(action) {
            return Self::invoke_shortcut(conn, shortcut);
        }

        match action {
            WmAction::SwitchNextDesktop => {
                let prev = Self::current_desktop(conn)?;
                Self::call_kwin_void(conn, "nextDesktop")?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                Ok(())
            }
            WmAction::SwitchPrevDesktop => {
                let prev = Self::current_desktop(conn)?;
                Self::call_kwin_void(conn, "previousDesktop")?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                Ok(())
            }
            WmAction::SwitchLastDesktop => {
                let Some(target) = last_desktop else {
                    return Ok(());
                };
                let prev = Self::current_desktop(conn)?;
                Self::set_current_desktop(conn, target)?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                if after != target {
                    return Err(ExecutionError::CommandFailed(format!(
                        "KWin failed to switch to desktop {target} (current: {after})"
                    )));
                }
                Ok(())
            }
            WmAction::SwitchToDesktop(target) => {
                let prev = Self::current_desktop(conn)?;
                Self::set_current_desktop(conn, target)?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                if after != target {
                    return Err(ExecutionError::CommandFailed(format!(
                        "KWin failed to switch to desktop {target} (current: {after})"
                    )));
                }
                Ok(())
            }
            WmAction::MoveNextDesktop | WmAction::MovePrevDesktop | WmAction::MoveToDesktop(_) => {
                let prev = Self::current_desktop(conn)?;
                let script = build_kwin_script(action, last_desktop).ok_or_else(|| {
                    ExecutionError::Unsupported(format!("missing KWin script for {action:?}"))
                })?;
                Self::run_kwin_script(conn, &script)?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                Ok(())
            }
            WmAction::MoveLastDesktop => {
                let Some(target) = last_desktop else {
                    return Ok(());
                };
                let prev = Self::current_desktop(conn)?;
                let script = build_kwin_script(WmAction::MoveToDesktop(target), last_desktop)
                    .ok_or_else(|| {
                        ExecutionError::Unsupported(format!(
                            "missing KWin script for MoveToDesktop({target})"
                        ))
                    })?;
                Self::run_kwin_script(conn, &script)?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                Ok(())
            }
            other => {
                let script = build_kwin_script(other, last_desktop).ok_or_else(|| {
                    ExecutionError::Unsupported(format!("unsupported KWin action: {other:?}"))
                })?;
                Self::run_kwin_script(conn, &script)
            }
        }
    }
}

impl WmAdapter for KWinAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::KWinWayland
    }

    fn execute(&self, action: WmAction) -> Result<(), ExecutionError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let res = Self::execute_with_state(&mut state, action);
        if res.is_err() {
            state.conn = None;
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kwin_adapter_new_is_lazy_without_dbus() {
        let adapter = KWinAdapter::new();
        assert_eq!(adapter.backend(), WmBackendKind::KWinWayland);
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
        assert!(resize.contains("Object.assign({}, win.frameGeometry)"));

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
