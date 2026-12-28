use std::{env, fs, path::PathBuf, process::ExitCode};

use config::model::Config;
use ipc::socket::{IpcCommand, default_socket_runtime, send_socket_command};

#[path = "doctor_format.rs"]
mod format;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Environment,
    RuntimeTools,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    pub section: Section,
    pub category: &'static str,
    pub status: CheckStatus,
    pub summary: String,
    pub hint: Option<String>,
}

impl CheckResult {
    fn ok(section: Section, category: &'static str, summary: impl Into<String>) -> Self {
        Self {
            section,
            category,
            status: CheckStatus::Ok,
            summary: summary.into(),
            hint: None,
        }
    }

    fn warn(
        section: Section,
        category: &'static str,
        summary: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            section,
            category,
            status: CheckStatus::Warn,
            summary: summary.into(),
            hint: Some(hint.into()),
        }
    }

    fn fail(
        section: Section,
        category: &'static str,
        summary: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            section,
            category,
            status: CheckStatus::Fail,
            summary: summary.into(),
            hint: Some(hint.into()),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolAvailability {
    pub wtype: bool,
    pub ydotool: bool,
    pub xdotool: bool,
    pub wl_copy: bool,
    pub wl_paste: bool,
    pub xclip: bool,
    pub xsel: bool,
    pub notify_send: bool,
    pub playerctl: bool,
    pub wpctl: bool,
    pub pactl: bool,
    pub xdg_open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentSnapshot {
    pub wayland_display: Option<String>,
    pub x11_display: Option<String>,
    pub dbus_session_bus: Option<String>,
    pub config_path: PathBuf,
    pub config_exists: bool,
    pub config_parse_error: Option<String>,
    pub config_errors: usize,
    pub config_warnings: usize,
    pub socket_path: PathBuf,
    pub daemon_running: bool,
    pub tools: ToolAvailability,
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}

fn has_binary(name: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|dir| {
        let candidate = dir.join(name);
        if !candidate.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            candidate
                .metadata()
                .is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

fn check_tool(
    available: bool,
    category: &'static str,
    name: &'static str,
    hint: &'static str,
) -> CheckResult {
    if available {
        CheckResult::ok(Section::RuntimeTools, category, name)
    } else {
        CheckResult::warn(
            Section::RuntimeTools,
            category,
            format!("{name} not found"),
            hint,
        )
    }
}

fn check_tool_pair(
    category: &'static str,
    first: (bool, &'static str),
    second: (bool, &'static str),
    hint: &'static str,
) -> CheckResult {
    match available_pair(first.0, first.1, second.0, second.1) {
        Some(found) => CheckResult::ok(Section::RuntimeTools, category, found),
        None => CheckResult::warn(
            Section::RuntimeTools,
            category,
            format!("{}/{} not found", first.1, second.1),
            hint,
        ),
    }
}

fn available_pair(a_ok: bool, a_name: &str, b_ok: bool, b_name: &str) -> Option<String> {
    let found: Vec<&str> = [(a_ok, a_name), (b_ok, b_name)]
        .into_iter()
        .filter_map(|(ok, name)| ok.then_some(name))
        .collect();
    (!found.is_empty()).then(|| found.join(", "))
}

const DAEMON_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

fn probe_daemon_running(socket_path: &std::path::Path, timeout: std::time::Duration) -> bool {
    let path = socket_path.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let running = matches!(
            send_socket_command(&path, IpcCommand::Status),
            Ok(resp) if resp == "running"
        );
        let _ = tx.send(running);
    });
    rx.recv_timeout(timeout).unwrap_or(false)
}

pub fn probe(config_path: PathBuf) -> EnvironmentSnapshot {
    let config_exists = config_path.exists();
    let mut config_parse_error = None;
    let mut config_errors = 0;
    let mut config_warnings = 0;

    if config_exists {
        match fs::read_to_string(&config_path) {
            Ok(content) => match Config::parse_str(&content) {
                Ok(cfg) => {
                    let report = config::validate(&cfg);
                    config_errors = report.errors.len();
                    config_warnings = report.warnings.len();
                }
                Err(err) => config_parse_error = Some(err.to_string()),
            },
            Err(err) => config_parse_error = Some(err.to_string()),
        }
    }

    let socket_path = default_socket_runtime();
    let daemon_running = probe_daemon_running(&socket_path, DAEMON_PROBE_TIMEOUT);

    EnvironmentSnapshot {
        wayland_display: non_empty_env("WAYLAND_DISPLAY"),
        x11_display: non_empty_env("DISPLAY"),
        dbus_session_bus: non_empty_env("DBUS_SESSION_BUS_ADDRESS"),
        config_path,
        config_exists,
        config_parse_error,
        config_errors,
        config_warnings,
        socket_path,
        daemon_running,
        tools: ToolAvailability {
            wtype: has_binary("wtype"),
            ydotool: has_binary("ydotool"),
            xdotool: has_binary("xdotool"),
            wl_copy: has_binary("wl-copy"),
            wl_paste: has_binary("wl-paste"),
            xclip: has_binary("xclip"),
            xsel: has_binary("xsel"),
            notify_send: has_binary("notify-send"),
            playerctl: has_binary("playerctl"),
            wpctl: has_binary("wpctl"),
            pactl: has_binary("pactl"),
            xdg_open: has_binary("xdg-open"),
        },
    }
}

fn check_display(snap: &EnvironmentSnapshot) -> CheckResult {
    if let Some(wl) = &snap.wayland_display {
        CheckResult::ok(Section::Environment, "display", format!("Wayland ({wl})"))
    } else if let Some(x11) = &snap.x11_display {
        CheckResult::ok(Section::Environment, "display", format!("X11 ({x11})"))
    } else {
        CheckResult::fail(
            Section::Environment,
            "display",
            "no display session found",
            "Start pressflow inside a Wayland or X11 session",
        )
    }
}

fn shell_quote(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    let escaped = raw.replace('\'', "'\\''");
    format!("'{escaped}'")
}

fn check_config(snap: &EnvironmentSnapshot) -> CheckResult {
    let cfg_display = snap.config_path.display();
    let cfg_arg = shell_quote(&snap.config_path);
    if !snap.config_exists {
        CheckResult::warn(
            Section::Environment,
            "config",
            format!("{cfg_display} (missing)"),
            format!("Run `pressflow --config {cfg_arg} init` to create a default configuration"),
        )
    } else if let Some(err) = &snap.config_parse_error {
        CheckResult::fail(
            Section::Environment,
            "config",
            format!("{cfg_display} (parse error: {err})"),
            format!("Run `pressflow --config {cfg_arg} check` for detailed diagnostics"),
        )
    } else if snap.config_errors > 0 {
        CheckResult::fail(
            Section::Environment,
            "config",
            format!(
                "{cfg_display} ({} error(s), {} warning(s))",
                snap.config_errors, snap.config_warnings
            ),
            format!("Run `pressflow --config {cfg_arg} check` to inspect and fix errors"),
        )
    } else if snap.config_warnings > 0 {
        CheckResult::warn(
            Section::Environment,
            "config",
            format!("{cfg_display} ({} warning(s))", snap.config_warnings),
            format!("Run `pressflow --config {cfg_arg} check` to review warnings"),
        )
    } else {
        CheckResult::ok(Section::Environment, "config", format!("{cfg_display}"))
    }
}

fn check_daemon(snap: &EnvironmentSnapshot) -> CheckResult {
    if snap.daemon_running {
        CheckResult::ok(
            Section::Environment,
            "daemon",
            format!("running ({})", snap.socket_path.display()),
        )
    } else {
        CheckResult::warn(
            Section::Environment,
            "daemon",
            format!("not running ({})", snap.socket_path.display()),
            "Run `pressflow daemon` to start the daemon",
        )
    }
}

fn check_dbus(snap: &EnvironmentSnapshot) -> CheckResult {
    if snap.dbus_session_bus.is_some() {
        CheckResult::ok(Section::Environment, "dbus", "session bus available")
    } else {
        CheckResult::warn(
            Section::Environment,
            "dbus",
            "session bus not set",
            "D-Bus integration and system tray may be unavailable",
        )
    }
}

fn check_tools(snap: &EnvironmentSnapshot, results: &mut Vec<CheckResult>) {
    let is_wayland = snap.wayland_display.is_some();
    let is_x11 = !is_wayland && snap.x11_display.is_some();
    let t = &snap.tools;

    if is_wayland {
        results.push(check_tool_pair(
            "input",
            (t.wtype, "wtype"),
            (t.ydotool, "ydotool"),
            "Install `wtype` or `ydotool` for `snippet:` and `key:` actions",
        ));
        results.push(if t.wl_copy && t.wl_paste {
            CheckResult::ok(Section::RuntimeTools, "clipboard", "wl-copy, wl-paste")
        } else {
            CheckResult::warn(
                Section::RuntimeTools,
                "clipboard",
                "wl-copy/wl-paste missing",
                "Install `wl-clipboard` for clipboard actions and `{clipboard}`",
            )
        });
    } else if is_x11 {
        results.push(check_tool(
            t.xdotool,
            "input",
            "xdotool",
            "Install `xdotool` for `snippet:` and `key:` actions on X11",
        ));
        results.push(check_tool_pair(
            "clipboard",
            (t.xclip, "xclip"),
            (t.xsel, "xsel"),
            "Install `xclip` or `xsel` for clipboard support on X11",
        ));
    }

    results.extend([
        check_tool(
            t.notify_send,
            "notify",
            "notify-send",
            "Install `libnotify` for desktop notifications",
        ),
        check_tool(
            t.playerctl,
            "media",
            "playerctl",
            "Install `playerctl` for `media:` actions",
        ),
        check_tool_pair(
            "volume",
            (t.wpctl, "wpctl"),
            (t.pactl, "pactl"),
            "Install PipeWire (`wpctl`) or PulseAudio (`pactl`) for `volume:` actions",
        ),
        check_tool(
            t.xdg_open,
            "url",
            "xdg-open",
            "Install `xdg-utils` for opening URLs",
        ),
    ]);
}

pub fn evaluate(snap: &EnvironmentSnapshot) -> Vec<CheckResult> {
    let mut results = vec![
        check_display(snap),
        check_config(snap),
        check_daemon(snap),
        check_dbus(snap),
    ];
    check_tools(snap, &mut results);
    results
}

pub fn run_doctor(config_path: PathBuf) -> ExitCode {
    let snap = probe(config_path);
    let results = evaluate(&snap);
    if format::print_report(&results) > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy_wayland_snapshot() -> EnvironmentSnapshot {
        EnvironmentSnapshot {
            wayland_display: Some("wayland-0".into()),
            x11_display: None,
            dbus_session_bus: Some("unix:path=/run/user/1000/bus".into()),
            config_path: PathBuf::from("/tmp/config.toml"),
            config_exists: true,
            config_parse_error: None,
            config_errors: 0,
            config_warnings: 0,
            socket_path: PathBuf::from("/run/user/1000/pressflow.sock"),
            daemon_running: true,
            tools: ToolAvailability {
                wtype: true,
                ydotool: false,
                xdotool: false,
                wl_copy: true,
                wl_paste: true,
                xclip: false,
                xsel: false,
                notify_send: true,
                playerctl: true,
                wpctl: true,
                pactl: false,
                xdg_open: true,
            },
        }
    }

    #[test]
    fn healthy_wayland_environment_has_all_ok() {
        let results = evaluate(&healthy_wayland_snapshot());
        assert!(results.iter().all(|r| r.status == CheckStatus::Ok));
    }

    #[test]
    fn missing_display_and_invalid_config_report_fail() {
        let mut snap = healthy_wayland_snapshot();
        snap.wayland_display = None;
        snap.x11_display = None;
        snap.config_errors = 2;

        let results = evaluate(&snap);
        let fails: Vec<&str> = results
            .iter()
            .filter(|r| r.status == CheckStatus::Fail)
            .map(|r| r.category)
            .collect();
        assert_eq!(fails, vec!["display", "config"]);
    }

    #[test]
    fn missing_config_warns_with_init_hint() {
        let mut snap = healthy_wayland_snapshot();
        snap.config_exists = false;

        let results = evaluate(&snap);
        let cfg = results.iter().find(|r| r.category == "config").unwrap();
        assert_eq!(cfg.status, CheckStatus::Warn);
        assert!(
            cfg.hint
                .as_deref()
                .is_some_and(|h| h.contains("pressflow --config '/tmp/config.toml' init"))
        );
        assert!(results.iter().all(|r| r.status != CheckStatus::Fail));
    }

    #[test]
    fn missing_wayland_tools_only_warn() {
        let mut snap = healthy_wayland_snapshot();
        snap.tools = ToolAvailability::default();

        let results = evaluate(&snap);
        assert!(results.iter().all(|r| r.status != CheckStatus::Fail));
        for cat in ["input", "clipboard", "notify", "media", "volume", "url"] {
            let item = results.iter().find(|r| r.category == cat).unwrap();
            assert_eq!(item.status, CheckStatus::Warn, "expected warn for {cat}");
        }
    }

    #[test]
    fn format_result_respects_color_toggle() {
        let warn = CheckResult::warn(
            Section::RuntimeTools,
            "media",
            "playerctl not found",
            "Install `playerctl`",
        );
        let plain = format::format_result(&warn, &format::Colors::new(false));
        assert!(!plain.contains("\x1b["));
        assert!(plain.contains("  !  media      playerctl not found"));
        assert!(plain.contains("                ↳ Install `playerctl`"));

        let colored = format::format_result(&warn, &format::Colors::new(true));
        assert!(colored.contains("\x1b[1;33m!\x1b[0m"));
        assert!(colored.contains("\x1b[2m↳ Install `playerctl`\x1b[0m"));
    }
}
