use std::{
    env,
    io::{self, Read},
    os::unix::{io::AsRawFd, process::CommandExt},
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use config::action::WmAction;
use pressflow_core::ExecutionError;

pub const WM_CLI_TIMEOUT: Duration = Duration::from_secs(3);

fn set_nonblocking(fd: std::os::unix::io::RawFd) -> io::Result<()> {
    // SAFETY: `fd` is an open pipe descriptor owned by the child process handle.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: setting `O_NONBLOCK` on an owned pipe descriptor is safe.
    if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn drain_nonblocking<R: Read>(pipe: &mut Option<R>, buf: &mut Vec<u8>, deadline: Instant) {
    let Some(reader) = pipe.as_mut() else {
        return;
    };
    let mut chunk = [0u8; 4096];
    loop {
        if Instant::now() >= deadline {
            break;
        }
        match reader.read(&mut chunk) {
            Ok(0) => {
                *pipe = None;
                break;
            }
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                *pipe = None;
                break;
            }
        }
    }
}

pub fn run_cli_with_timeout(
    program: &str,
    args: &[String],
    timeout: Duration,
) -> Result<(bool, String, String), ExecutionError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: `setpgid(0, 0)` is async-signal-safe and puts the child in its own process group
    // so timeout cleanup can terminate descendant processes holding pipes open.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setpgid(0, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .map_err(|err| ExecutionError::CommandFailed(format!("{program} failed: {err}")))?;
    let child_pid = i32::try_from(child.id()).ok();

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    if let Some(ref p) = stdout_pipe
        && let Err(err) = set_nonblocking(p.as_raw_fd())
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ExecutionError::CommandFailed(format!(
            "{program} stdout fcntl failed: {err}"
        )));
    }
    if let Some(ref p) = stderr_pipe
        && let Err(err) = set_nonblocking(p.as_raw_fd())
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ExecutionError::CommandFailed(format!(
            "{program} stderr fcntl failed: {err}"
        )));
    }

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    let mut exit_status = None;
    let deadline = Instant::now() + timeout;

    loop {
        if exit_status.is_none() {
            match child.try_wait() {
                Ok(Some(status)) => exit_status = Some(status),
                Ok(None) => {}
                Err(err) => {
                    return Err(ExecutionError::CommandFailed(format!(
                        "{program} wait failed: {err}"
                    )));
                }
            }
        }

        drain_nonblocking(&mut stdout_pipe, &mut stdout_buf, deadline);
        drain_nonblocking(&mut stderr_pipe, &mut stderr_buf, deadline);

        if let Some(status) = exit_status
            && stdout_pipe.is_none()
            && stderr_pipe.is_none()
        {
            return Ok((
                status.success(),
                String::from_utf8_lossy(&stdout_buf).into_owned(),
                String::from_utf8_lossy(&stderr_buf).into_owned(),
            ));
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            if let Some(pgid) = child_pid {
                // SAFETY: `pgid` is the child's own process group created via `setpgid(0, 0)`.
                let _ = unsafe { libc::kill(-pgid, libc::SIGKILL) };
            }
            if exit_status.is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(ExecutionError::CommandFailed(format!(
                "{program} timed out after {}ms",
                timeout.as_millis()
            )));
        }

        let mut pollfds = Vec::with_capacity(2);
        if let Some(ref p) = stdout_pipe {
            pollfds.push(libc::pollfd {
                fd: p.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        if let Some(ref p) = stderr_pipe {
            pollfds.push(libc::pollfd {
                fd: p.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }

        if pollfds.is_empty() {
            thread::sleep(remaining.min(Duration::from_millis(10)));
        } else {
            let poll_ms = i32::try_from(remaining.min(Duration::from_millis(20)).as_millis())
                .unwrap_or(20)
                .max(1);
            // SAFETY: `pollfds` points to valid `libc::pollfd` entries with open pipe fds.
            let _ =
                unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, poll_ms) };
        }
    }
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

    /// Optional eager initialization (for example starting a watcher) so the
    /// adapter can observe state before the first action runs.
    fn prepare(&self) -> Result<(), ExecutionError> {
        Ok(())
    }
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
