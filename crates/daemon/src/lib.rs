use std::{
    path::PathBuf,
    process::{Child, Command},
    sync::Arc,
};

use calloop::EventLoop;
use config::{ConfigHealth, ConfigManager, default_config_path};
use pressflow_core::{StateEvent, StateMachine};
use ipc::{
    dbus::{DaemonEvent, spawn_dbus_server},
    socket::{IpcCommand, default_socket_runtime, send_socket_command, spawn_uds_server},
    tray::spawn_tray,
};

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("pressflow daemon is already running")]
    AlreadyRunning,
    #[error("failed to run daemon event loop: {0}")]
    Calloop(#[from] calloop::Error),
    #[error("failed to launch settings window: {0}")]
    Io(#[from] std::io::Error),
}

pub struct DaemonState {
    config_manager: Arc<ConfigManager>,
    state_machine: StateMachine,
    running: bool,
    settings_child: Option<Child>,
}

impl DaemonState {
    pub fn new(config_manager: Arc<ConfigManager>) -> Self {
        Self {
            config_manager,
            state_machine: StateMachine::new(),
            running: true,
            settings_child: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.state_machine.is_active()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn handle_event(&mut self, event: DaemonEvent) {
        match event {
            DaemonEvent::ToggleHud | DaemonEvent::ToggleHudContext => {
                let cfg = self.config_manager.get();
                let _effects = self.state_machine.handle(StateEvent::Toggle, &cfg);
                if self.state_machine.is_active() {
                    eprintln!("[daemon] HUD opened (toggle)");
                } else {
                    eprintln!("[daemon] HUD closed (toggle)");
                }
            }
            DaemonEvent::ShowHud | DaemonEvent::ShowHudContext => {
                let cfg = self.config_manager.get();
                let _effects = self.state_machine.handle(StateEvent::Open, &cfg);
                eprintln!("[daemon] HUD opened");
            }
            DaemonEvent::HideHud => {
                let cfg = self.config_manager.get();
                let _effects = self.state_machine.handle(StateEvent::Close, &cfg);
                eprintln!("[daemon] HUD closed");
            }
            DaemonEvent::ReloadConfig => match self.config_manager.reload() {
                Ok(()) => eprintln!("[daemon] config reloaded"),
                Err(err) => eprintln!("[daemon] config reload failed: {err}"),
            },
            DaemonEvent::OpenPreferences => self.open_preferences_subprocess(),
            DaemonEvent::Quit => {
                eprintln!("[daemon] quitting");
                self.running = false;
            }
            DaemonEvent::RepeatLast { reply }
            | DaemonEvent::OpenGroupPath { reply, .. }
            | DaemonEvent::RunActionPath { reply, .. } => {
                if let Some(r_tx) = reply {
                    let _ = r_tx.send(Err("not yet implemented".into()));
                }
            }
            DaemonEvent::FaviconsReady
            | DaemonEvent::DynamicResolved { .. }
            | DaemonEvent::HandoffDone { .. } => {}
        }
    }

    fn open_preferences_subprocess(&mut self) {
        if let Some(child) = self.settings_child.as_mut() {
            match child.try_wait() {
                Ok(None) => return,
                Ok(Some(_)) | Err(_) => {
                    self.settings_child = None;
                }
            }
        }

        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(err) => {
                eprintln!("[daemon] failed to resolve current executable: {err}");
                return;
            }
        };

        match Command::new(exe).arg("settings").spawn() {
            Ok(child) => self.settings_child = Some(child),
            Err(err) => eprintln!("[daemon] failed to spawn settings window: {err}"),
        }
    }

    pub fn reap_settings_child(&mut self) {
        if let Some(child) = self.settings_child.as_mut() {
            let _ = child.try_wait();
        }
    }
}

pub fn run(config_path: Option<PathBuf>) -> Result<(), DaemonError> {
    let sock_path = default_socket_runtime();

    if let Ok(resp) = send_socket_command(&sock_path, IpcCommand::Status)
        && resp == "running"
    {
        return Err(DaemonError::AlreadyRunning);
    }

    let resolved_path = config_path.unwrap_or_else(default_config_path);
    let path_str = resolved_path.to_string_lossy().into_owned();
    let config_manager = Arc::new(ConfigManager::new_or_fallback(&path_str));

    config_manager.set_on_health_change(Arc::new(|health| match health {
        ConfigHealth::Valid => eprintln!("[daemon] config health: valid"),
        ConfigHealth::ValidWithWarnings(warnings) => {
            eprintln!("[daemon] config health: valid with {} warning(s)", warnings.len());
        }
        ConfigHealth::Invalid {
            error,
            using_fallback,
        } => {
            eprintln!(
                "[daemon] config health: invalid ({error}), using_fallback={using_fallback}"
            );
        }
    }));

    if let Err(err) = ConfigManager::watch_for_changes(Arc::clone(&config_manager)) {
        eprintln!("[daemon] warning: config watcher failed to start: {err}");
    }

    let mut event_loop: EventLoop<'_, DaemonState> = EventLoop::try_new()?;
    let (tx, rx) = calloop::channel::channel::<DaemonEvent>();

    event_loop
        .handle()
        .insert_source(rx, |event, _, state| {
            if let calloop::channel::Event::Msg(daemon_event) = event {
                state.handle_event(daemon_event);
            }
        })
        .expect("failed to register daemon event channel");

    spawn_uds_server(tx.clone());
    spawn_dbus_server(tx.clone());
    spawn_tray(tx);

    let mut state = DaemonState::new(config_manager);
    eprintln!("[daemon] pressflow daemon started (config: {path_str})");

    while state.is_running() {
        event_loop.dispatch(None, &mut state)?;
    }

    if let Err(err) = std::fs::remove_file(&sock_path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("[daemon] warning: failed to remove socket {}: {err}", sock_path.display());
    }
    state.reap_settings_child();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ipc::socket::spawn_uds_server_at;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn test_state() -> DaemonState {
        let config_manager = Arc::new(ConfigManager::new_or_fallback(
            "/nonexistent/pressflow-test-config.toml",
        ));
        DaemonState::new(config_manager)
    }

    fn temp_socket_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("pressflow-daemon-{label}-{nanos}.sock"))
    }

    #[test]
    fn handle_event_toggles_shows_hides_and_quits() {
        let mut state = test_state();
        assert!(!state.is_active());
        assert!(state.is_running());

        state.handle_event(DaemonEvent::ShowHud);
        assert!(state.is_active());

        state.handle_event(DaemonEvent::HideHud);
        assert!(!state.is_active());

        state.handle_event(DaemonEvent::ToggleHud);
        assert!(state.is_active());

        state.handle_event(DaemonEvent::ToggleHud);
        assert!(!state.is_active());

        state.handle_event(DaemonEvent::Quit);
        assert!(!state.is_running());
    }

    #[test]
    fn handle_event_run_action_path_replies_immediately_with_err() {
        let mut state = test_state();
        let (r_tx, r_rx) = std::sync::mpsc::sync_channel(1);

        state.handle_event(DaemonEvent::RunActionPath {
            keys: "a b".into(),
            reply: Some(r_tx),
        });

        let res = r_rx.recv_timeout(Duration::from_millis(50));
        assert!(matches!(res, Ok(Err(msg)) if msg == "not yet implemented"));
    }

    #[test]
    fn uds_server_drives_daemon_state() {
        let sock_path = temp_socket_path("uds");
        let (tx, rx) = calloop::channel::channel::<DaemonEvent>();
        spawn_uds_server_at(sock_path.clone(), tx);

        for _ in 0..50 {
            if sock_path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let mut state = test_state();
        let drain = |state: &mut DaemonState| {
            while let Ok(ev) = rx.try_recv() {
                state.handle_event(ev);
            }
        };

        assert_eq!(
            send_socket_command(&sock_path, IpcCommand::Status).unwrap(),
            "running"
        );

        assert_eq!(
            send_socket_command(&sock_path, IpcCommand::Show).unwrap(),
            "OK"
        );
        drain(&mut state);
        assert!(state.is_active());

        assert_eq!(
            send_socket_command(&sock_path, IpcCommand::Toggle).unwrap(),
            "OK"
        );
        drain(&mut state);
        assert!(!state.is_active());

        assert_eq!(
            send_socket_command(&sock_path, IpcCommand::Hide).unwrap(),
            "OK"
        );
        drain(&mut state);
        assert!(!state.is_active());

        assert_eq!(
            send_socket_command(&sock_path, IpcCommand::Reload).unwrap(),
            "OK"
        );
        drain(&mut state);

        let _ = std::fs::remove_file(&sock_path);
    }
}
