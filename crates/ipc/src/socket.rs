use crate::dbus::DaemonEvent;
use calloop::channel::Sender;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::mpsc::{self},
    time::Duration,
};

const SOCKET_DIR_MODE: u32 = 0o700;
const SOCKET_FILE_MODE: u32 = 0o600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcCommand {
    Toggle,
    ToggleContext,
    Show,
    ShowContext,
    Hide,
    Status,
    Reload,
    Repeat,
    OpenPreferences,
    Quit,
    OpenPath { keys: String, toggle: bool },
    RunPath { keys: String },
}

impl IpcCommand {
    pub fn to_wire_line(&self) -> String {
        match self {
            Self::Toggle => "TOGGLE".to_string(),
            Self::ToggleContext => "TOGGLE_CONTEXT".to_string(),
            Self::Show => "SHOW".to_string(),
            Self::ShowContext => "SHOW_CONTEXT".to_string(),
            Self::Hide => "HIDE".to_string(),
            Self::Status => "STATUS".to_string(),
            Self::Reload => "RELOAD".to_string(),
            Self::Repeat => "REPEAT".to_string(),
            Self::OpenPreferences => "PREFERENCES".to_string(),
            Self::Quit => "QUIT".to_string(),
            Self::OpenPath { keys, toggle } => {
                if *toggle {
                    format!("OPEN_TOGGLE {keys}")
                } else {
                    format!("OPEN {keys}")
                }
            }
            Self::RunPath { keys } => format!("RUN {keys}"),
        }
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        let (head, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((h, r)) => (h, r.trim()),
            None => (trimmed, ""),
        };
        match head.to_ascii_uppercase().as_str() {
            "" | "TOGGLE" => Some(Self::Toggle),
            "TOGGLE_CONTEXT" => Some(Self::ToggleContext),
            "SHOW" => Some(Self::Show),
            "SHOW_CONTEXT" => Some(Self::ShowContext),
            "HIDE" => Some(Self::Hide),
            "STATUS" => Some(Self::Status),
            "RELOAD" => Some(Self::Reload),
            "REPEAT" => Some(Self::Repeat),
            "PREFERENCES" => Some(Self::OpenPreferences),
            "QUIT" => Some(Self::Quit),
            "OPEN" => Some(Self::OpenPath {
                keys: rest.to_string(),
                toggle: false,
            }),
            "OPEN_TOGGLE" => Some(Self::OpenPath {
                keys: rest.to_string(),
                toggle: true,
            }),
            "RUN" => Some(Self::RunPath {
                keys: rest.to_string(),
            }),
            _ => None,
        }
    }
}

pub fn send_socket_command(path: &Path, cmd: IpcCommand) -> std::io::Result<String> {
    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    stream.write_all(cmd.to_wire_line().as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    Ok(resp.trim().to_string())
}

pub fn default_socket_runtime() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime_dir.is_empty()
    {
        return PathBuf::from(runtime_dir)
            .join("pressflow")
            .join("pressflow.sock");
    }
    let uid: u32 = rustix::process::getuid().as_raw();
    PathBuf::from(format!("/tmp/pressflow-{}", uid)).join("pressflow.sock")
}

pub fn spawn_uds_server(tx: Sender<DaemonEvent>) {
    spawn_uds_server_at(default_socket_runtime(), tx);
}

pub fn spawn_uds_server_at(path: PathBuf, tx: Sender<DaemonEvent>) {
    if let Some(parent) = path.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        eprintln!(
            "Failed to create UDS socket directory {}: {}",
            parent.display(),
            e
        );
        return;
    }

    restrict_to_owner(path.parent(), SOCKET_DIR_MODE);
    let _ = fs::remove_file(&path);

    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Failed to bind UDS socket {}: {}", path.display(), e);
            return;
        }
    };

    restrict_to_owner(Some(path.as_path()), SOCKET_FILE_MODE);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let tx = tx.clone();
            std::thread::spawn(move || {
                handle_client_stream(stream, &tx);
            });
        }
    });
}

fn restrict_to_owner(path: Option<&Path>, mode: u32) {
    if let Some(path) = path
        && let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(mode))
    {
        eprintln!(
            "Failed to restrict permissions on {}: {}",
            path.display(),
            e
        );
    }
}

fn handle_client_stream(mut stream: UnixStream, tx: &Sender<DaemonEvent>) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));

    let mut line = String::new();
    {
        let mut reader = BufReader::new(&stream);
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => {
                let _ = stream.write_all(b"ERR: empty or timed-out command\n");
                let _ = stream.flush();
                return;
            }
            Ok(_) => {}
        }
    }

    let response: String = match IpcCommand::from_line(&line) {
        Some(IpcCommand::Toggle) => {
            let _ = tx.send(DaemonEvent::ToggleHud);
            "OK\n".to_string()
        }
        Some(IpcCommand::ToggleContext) => {
            let _ = tx.send(DaemonEvent::ToggleHudContext);
            "OK\n".to_string()
        }
        Some(IpcCommand::Show) => {
            let _ = tx.send(DaemonEvent::ShowHud);
            "OK\n".to_string()
        }
        Some(IpcCommand::ShowContext) => {
            let _ = tx.send(DaemonEvent::ShowHudContext);
            "OK\n".to_string()
        }
        Some(IpcCommand::Hide) => {
            let _ = tx.send(DaemonEvent::HideHud);
            "OK\n".to_string()
        }
        Some(IpcCommand::Reload) => {
            let _ = tx.send(DaemonEvent::ReloadConfig);
            "OK\n".to_string()
        }
        Some(IpcCommand::OpenPreferences) => {
            let _ = tx.send(DaemonEvent::OpenPreferences);
            "OK\n".to_string()
        }
        Some(IpcCommand::Quit) => {
            let _ = tx.send(DaemonEvent::Quit);
            "OK\n".to_string()
        }
        Some(IpcCommand::Repeat) => {
            let (r_tx, r_rx) = mpsc::sync_channel(1);
            let _ = tx.send(DaemonEvent::RepeatLast { reply: Some(r_tx) });
            await_reply(r_rx)
        }
        Some(IpcCommand::OpenPath { keys, toggle }) => {
            let (r_tx, r_rx) = mpsc::sync_channel(1);
            let _ = tx.send(DaemonEvent::OpenGroupPath {
                keys,
                toggle,
                reply: Some(r_tx),
            });
            await_reply(r_rx)
        }
        Some(IpcCommand::RunPath { keys }) => {
            let (r_tx, r_rx) = mpsc::sync_channel(1);
            let _ = tx.send(DaemonEvent::RunActionPath {
                keys,
                reply: Some(r_tx),
            });
            await_reply(r_rx)
        }
        Some(IpcCommand::Status) => "running\n".to_string(),
        None => "ERR: unknown command\n".to_string(),
    };

    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn await_reply(rx: mpsc::Receiver<Result<(), String>>) -> String {
    match rx.recv_timeout(Duration::from_millis(400)) {
        Ok(Ok(())) => "OK\n".to_string(),
        Ok(Err(e)) => format!("ERR: {e}\n"),
        Err(_) => "ERR: daemon timed out\n".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_command_wire_round_trip() {
        for cmd in [
            IpcCommand::Repeat,
            IpcCommand::OpenPath {
                keys: "u,p".into(),
                toggle: false,
            },
            IpcCommand::OpenPath {
                keys: "w".into(),
                toggle: true,
            },
            IpcCommand::RunPath { keys: "u,p".into() },
        ] {
            let line = cmd.to_wire_line();
            assert_eq!(IpcCommand::from_line(&line), Some(cmd));
        }
    }

    #[test]
    fn uds_server_handles_commands_and_responds_immediately() {
        let dir = std::env::temp_dir().join(format!(
            "pressflow-uds-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sock_path = dir.join("nested").join("pressflow.sock");
        let (tx, rx) = calloop::channel::channel::<DaemonEvent>();

        spawn_uds_server_at(sock_path.clone(), tx);

        for _ in 0..20 {
            if sock_path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        {
            use std::os::unix::fs::PermissionsExt;
            // The socket appears at bind() and is restricted right after.
            let mut sock_mode = 0;
            for _ in 0..100 {
                sock_mode = fs::metadata(&sock_path).unwrap().permissions().mode() & 0o777;
                if sock_mode == 0o600 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let dir_mode = fs::metadata(sock_path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(sock_mode, 0o600, "socket must be owner-only");
            assert_eq!(dir_mode, 0o700, "socket directory must be owner-only");
        }

        let resp = send_socket_command(&sock_path, IpcCommand::Status).unwrap();
        assert_eq!(resp, "running");

        let resp = send_socket_command(&sock_path, IpcCommand::Show).unwrap();
        assert_eq!(resp, "OK");
        assert!(matches!(rx.try_recv(), Ok(DaemonEvent::ShowHud)));

        let resp = send_socket_command(&sock_path, IpcCommand::Hide).unwrap();
        assert_eq!(resp, "OK");
        assert!(matches!(rx.try_recv(), Ok(DaemonEvent::HideHud)));

        let resp = send_socket_command(&sock_path, IpcCommand::Reload).unwrap();
        assert_eq!(resp, "OK");
        assert!(matches!(rx.try_recv(), Ok(DaemonEvent::ReloadConfig)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn uds_server_handles_concurrent_status_requests() {
        let dir = std::env::temp_dir().join(format!(
            "pressflow-uds-conc-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sock_path = dir.join("pressflow.sock");
        let (tx, _rx) = calloop::channel::channel::<DaemonEvent>();

        spawn_uds_server_at(sock_path.clone(), tx);

        for _ in 0..20 {
            if sock_path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let handles: Vec<_> = (0..8)
            .map(|_| {
                let p = sock_path.clone();
                std::thread::spawn(move || send_socket_command(&p, IpcCommand::Status))
            })
            .collect();

        for h in handles {
            let resp = h.join().expect("thread should not panic").unwrap();
            assert_eq!(resp, "running");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_socket_runtime_respects_xdg_and_fallback() {
        let prev = std::env::var_os("XDG_RUNTIME_DIR");

        // SAFETY: single-threaded test mutation of process environment.
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", "/run/user/9999") };
        assert_eq!(
            default_socket_runtime(),
            PathBuf::from("/run/user/9999/pressflow/pressflow.sock")
        );

        // SAFETY: single-threaded test mutation of process environment.
        unsafe { std::env::remove_var("XDG_RUNTIME_DIR") };
        let uid = rustix::process::getuid().as_raw();
        assert_eq!(
            default_socket_runtime(),
            PathBuf::from(format!("/tmp/pressflow-{uid}/pressflow.sock"))
        );

        // SAFETY: restore previous environment state.
        unsafe {
            match prev {
                Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
                None => std::env::remove_var("XDG_RUNTIME_DIR"),
            }
        }
    }
}
