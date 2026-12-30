use std::sync::Mutex;

use config::action::WmAction;
use pressflow_core::ExecutionError;
use zbus::blocking::Connection;

use crate::wm_adapter::{WM_CLI_TIMEOUT, WmAdapter, WmBackendKind};

#[path = "wm_kwin_runner.rs"]
mod runner;
#[path = "wm_kwin_script.rs"]
mod script;

pub use script::{build_kwin_script, krohnkite_shortcut_for, shortcut_name_for};

#[derive(Default)]
struct KWinState {
    conn: Option<Connection>,
    /// Tracks the previous virtual desktop switched *via this adapter*.
    /// Note: external desktop switches outside Pressflow are not observed.
    last_desktop: Option<u32>,
}

struct KWinExecError {
    err: ExecutionError,
    reset_conn: bool,
}

impl KWinExecError {
    fn transport(err: ExecutionError) -> Self {
        Self {
            err,
            reset_conn: true,
        }
    }

    fn logical(err: ExecutionError) -> Self {
        Self {
            err,
            reset_conn: false,
        }
    }
}

impl KWinState {
    fn connection(&mut self) -> Result<&Connection, KWinExecError> {
        if self.conn.is_none() {
            let builder = zbus::blocking::connection::Builder::session()
                .map_err(|err| {
                    KWinExecError::transport(ExecutionError::CommandFailed(format!(
                        "failed to build session D-Bus connection: {err}"
                    )))
                })?
                .method_timeout(WM_CLI_TIMEOUT);
            let conn = builder.build().map_err(|err| {
                KWinExecError::transport(ExecutionError::CommandFailed(format!(
                    "failed to connect to session D-Bus: {err}"
                )))
            })?;
            self.conn = Some(conn);
        }
        self.conn.as_ref().ok_or_else(|| {
            KWinExecError::transport(ExecutionError::CommandFailed(
                "D-Bus connection unavailable".into(),
            ))
        })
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

    fn execute_with_state(state: &mut KWinState, action: WmAction) -> Result<(), KWinExecError> {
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

impl WmAdapter for KWinAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::KWinWayland
    }

    fn execute(&self, action: WmAction) -> Result<(), ExecutionError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match Self::execute_with_state(&mut state, action) {
            Ok(()) => Ok(()),
            Err(exec_err) => {
                if exec_err.reset_conn {
                    state.conn = None;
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
}
