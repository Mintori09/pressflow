use std::{
    env,
    io::Read,
    process::{Command, Stdio},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use config::action::WmAction;
use pressflow_core::ExecutionError;

pub const WM_CLI_TIMEOUT: Duration = Duration::from_secs(3);

fn spawn_pipe_reader(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut reader) = pipe {
            let _ = reader.read_to_string(&mut buf);
        }
        let _ = tx.send(buf);
    });
    rx
}

pub fn run_cli_with_timeout(
    program: &str,
    args: &[String],
    timeout: Duration,
) -> Result<(bool, String, String), ExecutionError> {
    let mut child = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| ExecutionError::CommandFailed(format!("{program} failed: {err}")))?;

    let stdout_rx = spawn_pipe_reader(child.stdout.take());
    let stderr_rx = spawn_pipe_reader(child.stderr.take());

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ExecutionError::CommandFailed(format!(
                        "{program} timed out after {}ms",
                        timeout.as_millis()
                    )));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                return Err(ExecutionError::CommandFailed(format!(
                    "{program} wait failed: {err}"
                )));
            }
        }
    };

    let remaining = deadline.saturating_duration_since(Instant::now());
    let stdout = stdout_rx.recv_timeout(remaining).map_err(|_| {
        ExecutionError::CommandFailed(format!(
            "{program} timed out draining stdout after {}ms",
            timeout.as_millis()
        ))
    })?;
    let remaining = deadline.saturating_duration_since(Instant::now());
    let stderr = stderr_rx.recv_timeout(remaining).map_err(|_| {
        ExecutionError::CommandFailed(format!(
            "{program} timed out draining stderr after {}ms",
            timeout.as_millis()
        ))
    })?;
    Ok((status.success(), stdout, stderr))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WmBackendKind {
    Hyprland,
    Sway,
    Niri,
    KWinWayland,
    Unsupported,
}

impl WmBackendKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hyprland => "hyprland",
            Self::Sway => "sway",
            Self::Niri => "niri",
            Self::KWinWayland => "kwin-wayland",
            Self::Unsupported => "unsupported",
        }
    }
}

fn non_empty(val: Option<&str>) -> Option<&str> {
    val.map(str::trim).filter(|s| !s.is_empty())
}

#[must_use]
pub fn detect_wm_from_env(
    hyprland_sig: Option<&str>,
    sway_sock: Option<&str>,
    niri_sock: Option<&str>,
    wayland_display: Option<&str>,
    xdg_current_desktop: Option<&str>,
) -> WmBackendKind {
    if non_empty(hyprland_sig).is_some() {
        return WmBackendKind::Hyprland;
    }
    if non_empty(sway_sock).is_some() {
        return WmBackendKind::Sway;
    }
    if non_empty(niri_sock).is_some() {
        return WmBackendKind::Niri;
    }
    if non_empty(wayland_display).is_some()
        && non_empty(xdg_current_desktop).is_some_and(|desk| {
            desk.split(':')
                .any(|part| part.trim().eq_ignore_ascii_case("kde"))
        })
    {
        return WmBackendKind::KWinWayland;
    }
    WmBackendKind::Unsupported
}

#[must_use]
pub fn detect_wm() -> WmBackendKind {
    let hyprland_sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();
    let sway_sock = env::var("SWAYSOCK").ok();
    let niri_sock = env::var("NIRI_SOCKET").ok();
    let wayland_display = env::var("WAYLAND_DISPLAY").ok();
    let xdg_current_desktop = env::var("XDG_CURRENT_DESKTOP").ok();
    detect_wm_from_env(
        hyprland_sig.as_deref(),
        sway_sock.as_deref(),
        niri_sock.as_deref(),
        wayland_display.as_deref(),
        xdg_current_desktop.as_deref(),
    )
}

pub trait WmAdapter: Send + Sync {
    fn backend(&self) -> WmBackendKind;
    fn execute(&self, action: WmAction) -> Result<(), ExecutionError>;
}

#[derive(Debug, Default)]
pub struct UnsupportedWmAdapter {
    reason: Option<String>,
}

impl UnsupportedWmAdapter {
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into()),
        }
    }
}

impl WmAdapter for UnsupportedWmAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Unsupported
    }

    fn execute(&self, _action: WmAction) -> Result<(), ExecutionError> {
        let msg = self
            .reason
            .as_deref()
            .unwrap_or("no supported window manager detected");
        Err(ExecutionError::Unsupported(format!(
            "wm action unsupported: {msg}"
        )))
    }
}

#[must_use]
pub fn create_default_adapter() -> Arc<dyn WmAdapter> {
    match detect_wm() {
        WmBackendKind::Hyprland => Arc::new(crate::wm_hyprland::HyprlandAdapter::new()),
        WmBackendKind::Sway => Arc::new(crate::wm_sway::SwayAdapter::new()),
        WmBackendKind::Niri => Arc::new(crate::wm_niri::NiriAdapter::new()),
        WmBackendKind::KWinWayland => Arc::new(crate::wm_kwin::KWinAdapter::new()),
        WmBackendKind::Unsupported => Arc::new(UnsupportedWmAdapter::new(
            "no supported compositor (hyprland, sway, niri, kwin-wayland) detected in environment",
        )),
    }
}

#[cfg(test)]
pub struct MockWmAdapter {
    calls: std::sync::Mutex<Vec<WmAction>>,
}

#[cfg(test)]
impl MockWmAdapter {
    #[must_use]
    pub fn new() -> Self {
        Self {
            calls: std::sync::Mutex::new(Vec::new()),
        }
    }

    #[must_use]
    pub fn calls(&self) -> Vec<WmAction> {
        self.calls.lock().expect("mock wm mutex poisoned").clone()
    }
}

#[cfg(test)]
impl Default for MockWmAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl WmAdapter for MockWmAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Unsupported
    }

    fn execute(&self, action: WmAction) -> Result<(), ExecutionError> {
        self.calls
            .lock()
            .expect("mock wm mutex poisoned")
            .push(action);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_wm_precedence_and_fallbacks() {
        assert_eq!(
            detect_wm_from_env(
                Some("sig"),
                Some("/tmp/sway.sock"),
                Some("/tmp/niri.sock"),
                Some("wayland-0"),
                Some("KDE"),
            ),
            WmBackendKind::Hyprland
        );
        assert_eq!(
            detect_wm_from_env(
                Some("   "),
                Some("/tmp/sway.sock"),
                Some("/tmp/niri.sock"),
                Some("wayland-0"),
                Some("KDE"),
            ),
            WmBackendKind::Sway
        );
        assert_eq!(
            detect_wm_from_env(
                Some(""),
                Some(""),
                Some("/tmp/niri.sock"),
                Some("wayland-0"),
                Some("KDE"),
            ),
            WmBackendKind::Niri
        );
        assert_eq!(
            detect_wm_from_env(None, None, None, Some("wayland-0"), Some("plasma:KDE")),
            WmBackendKind::KWinWayland
        );
        assert_eq!(
            detect_wm_from_env(None, None, None, None, Some("KDE")),
            WmBackendKind::Unsupported
        );
        assert_eq!(
            detect_wm_from_env(None, None, None, Some("wayland-0"), Some("GNOME")),
            WmBackendKind::Unsupported
        );
    }

    #[test]
    fn unsupported_adapter_returns_error() {
        let adapter = UnsupportedWmAdapter::new("test env");
        let err = adapter.execute(WmAction::FocusLeft).unwrap_err();
        assert!(matches!(err, ExecutionError::Unsupported(_)));
    }
}
