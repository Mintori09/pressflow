use std::sync::mpsc::SyncSender;

use calloop::channel::Sender;
use zbus::{Connection, interface};

pub const DBUS_NAME: &str = "org.pressflow.Daemon";
pub const DBUS_PATH: &str = "/org/pressflow/Daemon";

#[derive(Debug, Clone)]
pub enum DaemonEvent<T = ()> {
    ToggleHud,
    ToggleHudContext,
    ShowHud,
    ShowHudContext,
    HideHud,
    ReloadConfig,
    /// Config file changed on disk and was reloaded by the watcher.
    ConfigChanged,
    Quit,
    /// Background favicon download wrote new icons; refresh the HUD.
    FaviconsReady,
    OpenPreferences,
    DynamicResolved {
        request_id: u64,
        result: Result<T, String>,
    },
    RepeatLast {
        reply: Option<SyncSender<Result<(), String>>>,
    },
    OpenGroupPath {
        keys: String,
        toggle: bool,
        reply: Option<SyncSender<Result<(), String>>>,
    },
    /// A focus handoff cycle finished; `generation` is the HUD session that started it.
    HandoffDone {
        generation: u64,
    },
    RunActionPath {
        keys: String,
        reply: Option<SyncSender<Result<(), String>>>,
    },
}

struct DaemonService {
    tx: Sender<DaemonEvent>,
}

#[interface(name = "org.pressflow.Daemon")]
impl DaemonService {
    fn toggle_hud(&self) {
        let _ = self.tx.send(DaemonEvent::ToggleHud);
    }

    fn toggle_hud_context(&self) {
        let _ = self.tx.send(DaemonEvent::ToggleHudContext);
    }

    fn show_hud(&self) {
        let _ = self.tx.send(DaemonEvent::ShowHud);
    }

    fn show_hud_context(&self) {
        let _ = self.tx.send(DaemonEvent::ShowHudContext);
    }

    fn hide_hud(&self) {
        let _ = self.tx.send(DaemonEvent::HideHud);
    }

    fn reload_config(&self) {
        let _ = self.tx.send(DaemonEvent::ReloadConfig);
    }

    fn open_preferences(&self) {
        let _ = self.tx.send(DaemonEvent::OpenPreferences);
    }

    fn repeat_last(&self) {
        let _ = self.tx.send(DaemonEvent::RepeatLast { reply: None });
    }

    fn open_path(&self, keys: &str, toggle: bool) {
        let _ = self.tx.send(DaemonEvent::OpenGroupPath {
            keys: keys.to_string(),
            toggle,
            reply: None,
        });
    }

    fn run_path(&self, keys: &str) {
        let _ = self.tx.send(DaemonEvent::RunActionPath {
            keys: keys.to_string(),
            reply: None,
        });
    }
}

pub fn spawn_dbus_server(tx: Sender<DaemonEvent>) {
    std::thread::spawn(move || {
        if let Err(err) = zbus::block_on(async move {
            let service = DaemonService { tx };
            let _conn = zbus::connection::Builder::session()
                .name(DBUS_NAME)
                .serve_at(DBUS_PATH, service)
                .build()
                .await?;
            std::future::pending::<()>().await;
            Ok::<(), zbus::Error>(())
        }) {
            eprintln!("Failed to start D-Bus server: {err}");
        }
    });
}

pub fn send_toggle_signal() -> Result<(), zbus::Error> {
    zbus::block_on(async {
        let conn = Connection::session().await?;
        conn.call_method(
            Some(DBUS_NAME),
            DBUS_PATH,
            Some(DBUS_NAME),
            "ToggleHud",
            &(),
        )
        .await?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_service_forwards_events() {
        let (tx, rx) = calloop::channel::channel();
        let svc = DaemonService { tx };

        svc.toggle_hud();
        assert!(matches!(rx.try_recv(), Ok(DaemonEvent::ToggleHud)));

        svc.reload_config();
        assert!(matches!(rx.try_recv(), Ok(DaemonEvent::ReloadConfig)));

        svc.open_path("w c", true);
        assert!(matches!(
            rx.try_recv(),
            Ok(DaemonEvent::OpenGroupPath {
                keys,
                toggle: true,
                reply: None
            }) if keys == "w c"
        ));

        svc.run_path("a b");
        assert!(matches!(
            rx.try_recv(),
            Ok(DaemonEvent::RunActionPath {
                keys,
                reply: None
            }) if keys == "a b"
        ));
    }
}
