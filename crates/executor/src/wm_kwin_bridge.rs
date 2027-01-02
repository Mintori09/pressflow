use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pressflow_core::ExecutionError;
use zbus::blocking::Connection;

use crate::wm_adapter::WM_CLI_TIMEOUT;

use super::listener::{DesktopListener, DesktopTracker, lock_tracker};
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
        *self.lock_active_window() = Some(internal_id);
    }
}

impl KWinBridge {
    fn lock_active_window(&self) -> MutexGuard<'_, Option<String>> {
        self.last_active_window
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn last_active_window(&self) -> Option<String> {
        self.lock_active_window().clone()
    }
}

#[derive(Default)]
pub(super) struct KWinState {
    conn: Option<Connection>,
    /// Tracks the current and previous virtual desktop switched via this adapter
    /// or observed from KWin.
    desktop_tracker: Arc<Mutex<DesktopTracker>>,
    bridge: Option<KWinBridge>,
    watcher_plugin: Option<String>,
    desktop_listener: Option<DesktopListener>,
}

impl KWinState {
    pub(super) fn ensure_connected(&mut self) -> Result<(), KWinExecError> {
        self.connection().map(|_| ())
    }

    pub(super) fn connection(&mut self) -> Result<&Connection, KWinExecError> {
        if let Some(ref conn) = self.conn {
            return Ok(conn);
        }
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
        self.bridge = Some(bridge);
        self.watcher_plugin = Some(plugin);
        self.desktop_listener = DesktopListener::spawn(Arc::clone(&self.desktop_tracker))
            .inspect_err(|err| eprintln!("[executor] warning: {err}"))
            .ok();
        Ok(self.conn.insert(conn))
    }

    pub(super) fn last_active_window(&self) -> Option<String> {
        self.bridge.as_ref()?.last_active_window()
    }

    pub(super) fn last_desktop(&self) -> Option<u32> {
        lock_tracker(&self.desktop_tracker).last()
    }

    pub(super) fn record_desktop_transition(&self, prev: u32, after: u32) {
        let listener_active = self
            .desktop_listener
            .as_ref()
            .is_some_and(DesktopListener::is_alive);
        lock_tracker(&self.desktop_tracker).record_transition(prev, after, listener_active);
    }

    #[cfg(test)]
    pub(super) fn has_connection(&self) -> bool {
        self.conn.is_some()
    }

    pub(super) fn reset_connection(&mut self) -> Option<DesktopListener> {
        let listener = self.desktop_listener.take();
        // Replace the Arc so the dying listener cannot mutate a future session's tracker.
        self.desktop_tracker = Arc::new(Mutex::new(DesktopTracker::default()));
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
        listener
    }
}

impl Drop for KWinState {
    fn drop(&mut self) {
        drop(self.reset_connection());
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
