mod action;
mod state;
mod wm_worker;

use std::{path::PathBuf, sync::Arc, time::Duration};

use calloop::EventLoop;
use config::{ConfigHealth, ConfigManager, default_config_path};
use ipc::{
    dbus::{DaemonEvent, spawn_dbus_server},
    socket::{IpcCommand, default_socket_runtime, send_socket_command, spawn_uds_server},
    tray::spawn_tray,
};
use pressflow_core::StateEvent;
use ui::{hud_platform::install_hud_platform, hud_runtime::HudRuntime};
use wayland::{WaylandBackend, WaylandError, attach_to_calloop};

pub use state::DaemonState;

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("pressflow daemon is already running")]
    AlreadyRunning,
    #[error("failed to run daemon event loop: {0}")]
    Calloop(#[from] calloop::Error),
    #[error("failed to initialize Wayland backend: {0}")]
    Wayland(#[from] WaylandError),
    #[error("failed to initialize HUD platform: {0}")]
    Platform(String),
    #[error("failed to launch settings window: {0}")]
    Io(#[from] std::io::Error),
}

pub fn run(config_path: Option<PathBuf>) -> Result<(), DaemonError> {
    let sock_path = default_socket_runtime();
    let lock_path = sock_path.with_extension("lock");
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    let _lock_file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)?;
    match _lock_file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(DaemonError::AlreadyRunning),
        Err(std::fs::TryLockError::Error(err)) => return Err(DaemonError::Io(err)),
    }

    if let Ok(resp) = send_socket_command(&sock_path, IpcCommand::Status)
        && resp == "running"
    {
        return Err(DaemonError::AlreadyRunning);
    }

    let resolved_path = config_path.unwrap_or_else(default_config_path);
    let path_str = resolved_path.to_string_lossy().into_owned();
    let config_manager = Arc::new(ConfigManager::new_or_fallback(&path_str));

    let (tx, rx) = calloop::channel::channel::<DaemonEvent>();
    let health_tx = tx.clone();
    config_manager.set_on_health_change(Arc::new(move |health| match health {
        ConfigHealth::Valid => {
            eprintln!("[daemon] config health: valid");
            let _ = health_tx.send(DaemonEvent::ConfigChanged);
        }
        ConfigHealth::ValidWithWarnings(warnings) => {
            eprintln!(
                "[daemon] config health: valid with {} warning(s)",
                warnings.len()
            );
            let _ = health_tx.send(DaemonEvent::ConfigChanged);
        }
        ConfigHealth::Invalid {
            error,
            using_fallback,
        } => {
            eprintln!("[daemon] config health: invalid ({error}), using_fallback={using_fallback}");
        }
    }));

    if let Err(err) = ConfigManager::watch_for_changes(Arc::clone(&config_manager)) {
        eprintln!("[daemon] warning: config watcher failed to start: {err}");
    }

    let mut backend = WaylandBackend::connect()?;
    let conn = backend.connection();
    let event_queue = backend
        .take_event_queue()
        .expect("fresh WaylandBackend must have an event queue");

    let window = install_hud_platform().map_err(|err| DaemonError::Platform(err.to_string()))?;
    let initial_cfg = config_manager.get();
    let hud = HudRuntime::new(window, &initial_cfg)
        .map_err(|err| DaemonError::Platform(err.to_string()))?;

    let mut event_loop: EventLoop<'_, DaemonState> = EventLoop::try_new()?;
    let (state_tx, state_rx) = calloop::channel::channel::<StateEvent>();
    let (wm_done_tx, wm_done_rx) = calloop::channel::channel::<()>();

    let submit_tx = state_tx.clone();
    let cancel_tx = state_tx;
    hud.bind_input_callbacks(
        move |text| {
            let _ = submit_tx.send(StateEvent::InputSubmitted(text));
        },
        move || {
            let _ = cancel_tx.send(StateEvent::InputCancelled);
        },
    );

    event_loop
        .handle()
        .insert_source(rx, |event, _, state| {
            if let calloop::channel::Event::Msg(daemon_event) = event {
                state.handle_event(daemon_event);
            }
        })
        .map_err(|err| DaemonError::Calloop(err.error))?;

    event_loop
        .handle()
        .insert_source(state_rx, |event, _, state| {
            if let calloop::channel::Event::Msg(state_event) = event {
                state.handle_state_event(state_event);
            }
        })
        .map_err(|err| DaemonError::Calloop(err.error))?;

    event_loop
        .handle()
        .insert_source(wm_done_rx, |event, _, state| {
            if let calloop::channel::Event::Msg(()) = event {
                state.handle_wm_job_done();
            }
        })
        .map_err(|err| DaemonError::Calloop(err.error))?;

    attach_to_calloop(
        conn,
        event_queue,
        &event_loop.handle(),
        |input_event, state| {
            state.handle_input_event(input_event);
        },
    )?;

    let signals = calloop::signals::Signals::new(&[
        calloop::signals::Signal::SIGTERM,
        calloop::signals::Signal::SIGINT,
    ])
    .map_err(DaemonError::Calloop)?;
    event_loop
        .handle()
        .insert_source(signals, |event, _, state| {
            if matches!(
                event.signal(),
                calloop::signals::Signal::SIGTERM | calloop::signals::Signal::SIGINT
            ) {
                state.handle_event(ipc::dbus::DaemonEvent::Quit);
            }
        })
        .map_err(|err| DaemonError::Calloop(err.error))?;

    spawn_uds_server(tx.clone());
    spawn_dbus_server(tx.clone());
    spawn_tray(tx);

    let mut state = DaemonState::with_runtime(config_manager, backend, hud, wm_done_tx);
    eprintln!("[daemon] pressflow daemon started (config: {path_str})");

    let mut loop_result: Result<(), DaemonError> = Ok(());
    while state.is_running() {
        if let Err(err) = event_loop.dispatch(None, &mut state) {
            loop_result = Err(DaemonError::Calloop(err));
            break;
        }
        let handle = event_loop.handle();
        state.apply_pending_timers(&handle);
    }

    state.shutdown_wm_worker(Duration::from_secs(5));

    if let Err(err) = std::fs::remove_file(&sock_path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!(
            "[daemon] warning: failed to remove socket {}: {err}",
            sock_path.display()
        );
    }
    state.reap_settings_child();

    loop_result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::model::ActionNode;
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
    fn handle_event_run_action_path_replies_err_when_missing() {
        let mut state = test_state();
        let (r_tx, r_rx) = std::sync::mpsc::sync_channel(1);

        state.handle_event(DaemonEvent::RunActionPath {
            keys: "a b".into(),
            reply: Some(r_tx),
        });

        let res = r_rx.recv_timeout(Duration::from_millis(50));
        assert!(matches!(res, Ok(Err(msg)) if msg.contains("no action found")));
    }

    #[test]
    fn handle_event_repeat_last_replies_err_when_empty() {
        let mut state = test_state();
        let (r_tx, r_rx) = std::sync::mpsc::sync_channel(1);

        state.handle_event(DaemonEvent::RepeatLast { reply: Some(r_tx) });

        let res = r_rx.recv_timeout(Duration::from_millis(50));
        assert!(matches!(res, Ok(Err(msg)) if msg == "no previous action"));
    }

    #[test]
    fn handle_event_open_group_path_rejects_empty_and_missing_group() {
        let mut state = test_state();
        let (r_tx, r_rx) = std::sync::mpsc::sync_channel(1);

        state.handle_event(DaemonEvent::OpenGroupPath {
            keys: "".into(),
            toggle: false,
            reply: Some(r_tx),
        });
        let res = r_rx.recv_timeout(Duration::from_millis(50));
        assert!(matches!(res, Ok(Err(msg)) if msg == "empty key path"));

        let (r_tx, r_rx) = std::sync::mpsc::sync_channel(1);
        state.handle_event(DaemonEvent::OpenGroupPath {
            keys: "a".into(),
            toggle: false,
            reply: Some(r_tx),
        });
        let res = r_rx.recv_timeout(Duration::from_millis(50));
        assert!(matches!(res, Ok(Err(msg)) if msg.contains("no group found")));
        assert!(!state.is_active());
    }

    #[test]
    fn handle_event_run_action_path_accepts_wm_input_placeholder() {
        let toml = r#"
[keys]
w = ["wm:switch_to_desktop:{input:Desktop}", "Switch Desktop"]
"#;
        let path = temp_socket_path("wm-input").with_extension("toml");
        std::fs::write(&path, toml).unwrap();
        let cfg_mgr = Arc::new(ConfigManager::new_or_fallback(path.to_str().unwrap()));
        let mut state = DaemonState::new(cfg_mgr);

        let (r_tx, r_rx) = std::sync::mpsc::sync_channel(1);
        state.handle_event(DaemonEvent::RunActionPath {
            keys: "w".into(),
            reply: Some(r_tx),
        });
        let res = r_rx.recv_timeout(Duration::from_millis(50));
        assert!(
            matches!(res, Ok(Err(msg)) if msg.contains("requires interactive confirmation or input"))
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn handle_event_repeat_last_blocks_ask_action() {
        let mut state = test_state();
        let action = ActionNode {
            command: "cmd:true".into(),
            label: "Confirm Test".into(),
            options: config::model::ActionOptions {
                ask: true,
                ..Default::default()
            },
        };
        state.apply_effects(vec![pressflow_core::StateEffect::ExecuteAction {
            action,
            input: None,
        }]);

        let (r_tx, r_rx) = std::sync::mpsc::sync_channel(1);
        state.handle_event(DaemonEvent::RepeatLast { reply: Some(r_tx) });
        let res = r_rx.recv_timeout(Duration::from_millis(50));
        assert!(matches!(res, Ok(Err(msg)) if msg.contains("requires interactive confirmation")));
    }

    #[test]
    fn handle_event_open_group_path_toggle_switches_then_closes() {
        let toml = r#"
[keys.w]
label = "Window"
a = ["cmd:true", "A"]

[keys.m]
label = "Media"
b = ["cmd:true", "B"]
"#;
        let path = temp_socket_path("toggle-groups").with_extension("toml");
        std::fs::write(&path, toml).unwrap();
        let cfg_mgr = Arc::new(ConfigManager::new_or_fallback(path.to_str().unwrap()));
        let mut state = DaemonState::new(cfg_mgr);

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        state.handle_event(DaemonEvent::OpenGroupPath {
            keys: "w".into(),
            toggle: false,
            reply: Some(tx),
        });
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(50)),
            Ok(Ok(()))
        ));
        assert!(state.is_active());

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        state.handle_event(DaemonEvent::OpenGroupPath {
            keys: "m".into(),
            toggle: true,
            reply: Some(tx),
        });
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(50)),
            Ok(Ok(()))
        ));
        assert!(state.is_active());

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        state.handle_event(DaemonEvent::OpenGroupPath {
            keys: "m".into(),
            toggle: true,
            reply: Some(tx),
        });
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(50)),
            Ok(Ok(()))
        ));
        assert!(!state.is_active());

        let _ = std::fs::remove_file(&path);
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
