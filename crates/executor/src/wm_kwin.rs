use std::sync::{Mutex, MutexGuard};

use config::action::WmAction;
use pressflow_core::ExecutionError;
use zbus::blocking::Connection;

use crate::wm_adapter::{WmAdapter, WmBackendKind};

#[path = "wm_kwin_bridge.rs"]
mod bridge;
#[path = "wm_kwin_runner.rs"]
mod runner;
#[path = "wm_kwin_script.rs"]
mod script;

use bridge::{KWinExecError, KWinState};
use script::refocus_target_window_script;

pub use script::{build_kwin_script, krohnkite_shortcut_for, shortcut_name_for};

#[derive(Default)]
pub struct KWinAdapter {
    state: Mutex<KWinState>,
}

impl KWinAdapter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn invoke_shortcut(conn: &Connection, shortcut: &str) -> Result<(), KWinExecError> {
        conn.call_method(
            Some("org.kde.kglobalaccel"),
            "/component/kwin",
            Some("org.kde.kglobalaccel.Component"),
            "invokeShortcut",
            &(shortcut,),
        )
        .map_err(|err| {
            KWinExecError::transport(ExecutionError::CommandFailed(format!(
                "kglobalaccel invokeShortcut failed: {err}"
            )))
        })?;
        Ok(())
    }

    fn current_desktop(conn: &Connection) -> Result<u32, KWinExecError> {
        let reply = conn
            .call_method(
                Some("org.kde.KWin"),
                "/KWin",
                Some("org.kde.KWin"),
                "currentDesktop",
                &(),
            )
            .map_err(|err| {
                KWinExecError::transport(ExecutionError::CommandFailed(format!(
                    "KWin currentDesktop failed: {err}"
                )))
            })?;
        let desktop: i32 = reply.body().deserialize().map_err(|err| {
            KWinExecError::transport(ExecutionError::CommandFailed(format!(
                "invalid currentDesktop reply: {err}"
            )))
        })?;
        u32::try_from(desktop).map_err(|_| {
            KWinExecError::logical(ExecutionError::CommandFailed(format!(
                "unexpected negative desktop index: {desktop}"
            )))
        })
    }

    fn set_current_desktop(conn: &Connection, target: u32) -> Result<(), KWinExecError> {
        let desktop = i32::try_from(target).map_err(|_| {
            KWinExecError::logical(ExecutionError::CommandFailed(format!(
                "desktop index out of i32 range: {target}"
            )))
        })?;
        conn.call_method(
            Some("org.kde.KWin"),
            "/KWin",
            Some("org.kde.KWin"),
            "setCurrentDesktop",
            &(desktop,),
        )
        .map_err(|err| {
            KWinExecError::transport(ExecutionError::CommandFailed(format!(
                "KWin setCurrentDesktop failed: {err}"
            )))
        })?;
        Ok(())
    }

    fn call_kwin_void(conn: &Connection, method: &str) -> Result<(), KWinExecError> {
        conn.call_method(
            Some("org.kde.KWin"),
            "/KWin",
            Some("org.kde.KWin"),
            method,
            &(),
        )
        .map_err(|err| {
            KWinExecError::transport(ExecutionError::CommandFailed(format!(
                "KWin {method} failed: {err}"
            )))
        })?;
        Ok(())
    }

    fn desktop_count(conn: &Connection) -> Result<u32, KWinExecError> {
        let reply = conn
            .call_method(
                Some("org.kde.KWin"),
                "/VirtualDesktopManager",
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.kde.KWin.VirtualDesktopManager", "count"),
            )
            .map_err(|err| {
                KWinExecError::transport(ExecutionError::CommandFailed(format!(
                    "KWin VirtualDesktopManager.count query failed: {err}"
                )))
            })?;
        let val: zbus::zvariant::OwnedValue = reply.body().deserialize().map_err(|err| {
            KWinExecError::transport(ExecutionError::CommandFailed(format!(
                "invalid VirtualDesktopManager.count reply: {err}"
            )))
        })?;
        u32::try_from(val).map_err(|err| {
            KWinExecError::logical(ExecutionError::CommandFailed(format!(
                "invalid VirtualDesktopManager.count value: {err}"
            )))
        })
    }

    fn validate_desktop_target(conn: &Connection, target: u32) -> Result<(), KWinExecError> {
        if target == 0 {
            return Err(KWinExecError::logical(ExecutionError::CommandFailed(
                "KWin desktop index must be >= 1".into(),
            )));
        }
        let count = Self::desktop_count(conn)?;
        if target > count {
            return Err(KWinExecError::logical(ExecutionError::CommandFailed(
                format!("KWin desktop {target} is out of range (available: {count})"),
            )));
        }
        Ok(())
    }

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

    fn needs_active_window(action: WmAction) -> bool {
        !matches!(
            action,
            WmAction::SwitchNextDesktop
                | WmAction::SwitchPrevDesktop
                | WmAction::SwitchLastDesktop
                | WmAction::SwitchToDesktop(_)
        )
    }

    fn refocus_target_window(
        conn: &Connection,
        target_window_id: Option<&str>,
    ) -> Result<(), KWinExecError> {
        let script = refocus_target_window_script(target_window_id, std::process::id());
        runner::run_kwin_script(conn, &script).map_err(KWinExecError::transport)
    }

    fn execute_with_state(state: &mut KWinState, action: WmAction) -> Result<(), KWinExecError> {
        let last_desktop = state.last_desktop;
        // Establish the connection first so a lazily started watcher is active
        // before we snapshot the most recently tracked active window.
        state.connection()?;
        let target_window = state.last_active_window();
        let conn = state.connection()?;

        if Self::needs_active_window(action) {
            Self::refocus_target_window(conn, target_window.as_deref())?;
        }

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
                    return Err(KWinExecError::logical(ExecutionError::CommandFailed(
                        format!("KWin failed to switch to desktop {target} (current: {after})"),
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
                    return Err(KWinExecError::logical(ExecutionError::CommandFailed(
                        format!("KWin failed to switch to desktop {target} (current: {after})"),
                    )));
                }
                Ok(())
            }
            WmAction::MoveNextDesktop | WmAction::MovePrevDesktop => {
                let prev = Self::current_desktop(conn)?;
                let script = build_kwin_script(action, last_desktop).ok_or_else(|| {
                    KWinExecError::logical(ExecutionError::Unsupported(format!(
                        "missing KWin script for {action:?}"
                    )))
                })?;
                runner::run_kwin_script(conn, &script).map_err(KWinExecError::transport)?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                Ok(())
            }
            WmAction::MoveToDesktop(target) => {
                Self::validate_desktop_target(conn, target)?;
                let prev = Self::current_desktop(conn)?;
                let script = build_kwin_script(action, last_desktop).ok_or_else(|| {
                    KWinExecError::logical(ExecutionError::Unsupported(format!(
                        "missing KWin script for {action:?}"
                    )))
                })?;
                runner::run_kwin_script(conn, &script).map_err(KWinExecError::transport)?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                Ok(())
            }
            WmAction::MoveToDesktopSilent(target) => {
                Self::validate_desktop_target(conn, target)?;
                let script = build_kwin_script(action, last_desktop).ok_or_else(|| {
                    KWinExecError::logical(ExecutionError::Unsupported(format!(
                        "missing KWin script for {action:?}"
                    )))
                })?;
                runner::run_kwin_script(conn, &script).map_err(KWinExecError::transport)
            }
            WmAction::MoveLastDesktop => {
                let Some(target) = last_desktop else {
                    return Ok(());
                };
                Self::validate_desktop_target(conn, target)?;
                let prev = Self::current_desktop(conn)?;
                let script = build_kwin_script(WmAction::MoveToDesktop(target), last_desktop)
                    .ok_or_else(|| {
                        KWinExecError::logical(ExecutionError::Unsupported(format!(
                            "missing KWin script for MoveToDesktop({target})"
                        )))
                    })?;
                runner::run_kwin_script(conn, &script).map_err(KWinExecError::transport)?;
                let after = Self::current_desktop(conn)?;
                if after != prev {
                    state.last_desktop = Some(prev);
                }
                Ok(())
            }
            other => {
                let script = build_kwin_script(other, last_desktop).ok_or_else(|| {
                    KWinExecError::logical(ExecutionError::Unsupported(format!(
                        "unsupported KWin action: {other:?}"
                    )))
                })?;
                runner::run_kwin_script(conn, &script).map_err(KWinExecError::transport)
            }
        }
    }
}

impl KWinAdapter {
    fn lock_state(&self) -> MutexGuard<'_, KWinState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                *guard = KWinState::default();
                self.state.clear_poison();
                guard
            }
        }
    }
}

impl WmAdapter for KWinAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::KWinWayland
    }

    fn execute(&self, action: WmAction) -> Result<(), ExecutionError> {
        let mut state = self.lock_state();
        match Self::execute_with_state(&mut state, action) {
            Ok(()) => Ok(()),
            Err(exec_err) => {
                if exec_err.reset_conn {
                    state.reset_connection();
                }
                Err(exec_err.err)
            }
        }
    }

    fn prepare(&self) -> Result<(), ExecutionError> {
        let mut state = self.lock_state();
        let result = state.connection().map(|_| ());
        match result {
            Ok(()) => Ok(()),
            Err(exec_err) => {
                if exec_err.reset_conn {
                    state.reset_connection();
                }
                Err(exec_err.err)
            }
        }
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
    fn poisoned_state_resets_to_default() {
        let adapter = KWinAdapter::new();
        let poison = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut guard = adapter.state.lock().unwrap();
            guard.last_desktop = Some(7);
            panic!("poison kwin state");
        }));
        assert!(poison.is_err());
        let mut guard = adapter.lock_state();
        assert_eq!(guard.last_desktop, None);
        assert!(guard.conn.is_none());
        assert!(!adapter.state.is_poisoned());

        guard.last_desktop = Some(3);
        drop(guard);
        let guard = adapter.lock_state();
        assert_eq!(
            guard.last_desktop,
            Some(3),
            "subsequent locks must not reset recovered state"
        );
    }
}
