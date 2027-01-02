use std::sync::{Arc, Mutex};

use pressflow_core::ExecutionError;
use zbus::blocking::Connection;

use crate::wm_adapter::WM_CLI_TIMEOUT;

use super::runner;
use super::script::{KWIN_BRIDGE_PATH, active_window_watcher_script};

pub(super) struct KWinExecError {
    pub(super) err: ExecutionError,
    pub(super) reset_conn: bool,
}

impl KWinExecError {
    pub(super) fn transport(err: ExecutionError) -> Self {
        Self {
            err,
            reset_conn: true,
        }
    }

    pub(super) fn logical(err: ExecutionError) -> Self {
        Self {
            err,
            reset_conn: false,
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct KWinBridge {
    last_active_window: Arc<Mutex<Option<String>>>,
}

#[zbus::interface(name = "org.pressflow.KWinBridge")]
impl KWinBridge {
    #[zbus(name = "recordActiveWindow")]
    fn record_active_window(&self, internal_id: String) {
        *self
            .last_active_window
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(internal_id);
    }
}

impl KWinBridge {
    fn last_active_window(&self) -> Option<String> {
        self.last_active_window
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[derive(Default)]
pub(super) struct KWinState {
    pub(super) conn: Option<Connection>,
    /// Tracks the previous virtual desktop switched *via this adapter*.
    /// Note: external desktop switches outside Pressflow are not observed.
    pub(super) last_desktop: Option<u32>,
    bridge: Option<KWinBridge>,
    watcher_plugin: Option<String>,
}

impl KWinState {
    pub(super) fn connection(&mut self) -> Result<&Connection, KWinExecError> {
        if self.conn.is_none() {
            let bridge = KWinBridge::default();
            let builder = zbus::blocking::connection::Builder::session()
                .map_err(|err| {
                    KWinExecError::transport(ExecutionError::CommandFailed(format!(
                        "failed to build session D-Bus connection: {err}"
                    )))
                })?
                .method_timeout(WM_CLI_TIMEOUT)
                .serve_at(KWIN_BRIDGE_PATH, bridge.clone())
                .map_err(|err| {
                    KWinExecError::transport(ExecutionError::CommandFailed(format!(
                        "failed to serve KWin bridge object: {err}"
                    )))
                })?;
            let conn = builder.build().map_err(|err| {
                KWinExecError::transport(ExecutionError::CommandFailed(format!(
                    "failed to connect to session D-Bus: {err}"
                )))
            })?;
            let unique_name = conn.unique_name().map(ToString::to_string).ok_or_else(|| {
                KWinExecError::transport(ExecutionError::CommandFailed(
                    "session D-Bus connection has no unique name".into(),
                ))
            })?;
            let watcher = active_window_watcher_script(&unique_name, std::process::id());
            let plugin = runner::load_persistent_kwin_script(&conn, &watcher)
                .map_err(KWinExecError::transport)?;
            self.conn = Some(conn);
            self.bridge = Some(bridge);
            self.watcher_plugin = Some(plugin);
        }
        self.conn.as_ref().ok_or_else(|| {
            KWinExecError::transport(ExecutionError::CommandFailed(
                "D-Bus connection unavailable".into(),
            ))
        })
    }

    pub(super) fn last_active_window(&self) -> Option<String> {
        self.bridge.as_ref()?.last_active_window()
    }

    pub(super) fn reset_connection(&mut self) {
        let plugin = self.watcher_plugin.take();
        if let (Some(conn), Some(plugin)) = (self.conn.as_ref(), plugin)
            && let Err(err) = conn.call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                "unloadScript",
                &(plugin.as_str(),),
            )
        {
            eprintln!("[executor] warning: failed to unload KWin watcher script '{plugin}': {err}");
        }
        self.conn = None;
        self.bridge = None;
    }
}

impl Drop for KWinState {
    fn drop(&mut self) {
        self.reset_connection();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_records_last_active_window() {
        let bridge = KWinBridge::default();
        assert_eq!(bridge.last_active_window(), None);
        bridge.record_active_window("window-1".into());
        assert_eq!(bridge.last_active_window().as_deref(), Some("window-1"));
        bridge.record_active_window("window-2".into());
        assert_eq!(bridge.last_active_window().as_deref(), Some("window-2"));
    }
}
