use std::{
    env,
    fmt::Display,
    fs,
    io::{self, IsTerminal},
    path::{self, Path, PathBuf},
};

use indexmap::IndexMap;

use crate::{
    error::ConfigError,
    key_binding::KeyBinding,
    model::{ChordNode, Config},
};

const VALID_PREFIXES: &[&str] = &[
    "app:", "cmd:", "snippet:", "key:", "wm:", "media:", "volume:", "http://", "https://",
];

const VALID_MEDIA_ACTIONS: &[&str] = &[
    "play_pause",
    "play",
    "pause",
    "next",
    "previous",
    "stop",
    "mute",
];

const VALID_VOLUME_ACTIONS: &[&str] = &["up", "down", "toggle_mute", "mute", "unmute", "set"];

const VALID_WM_ACTIONS: &[&str] = &[
    "focus_left",
    "focus_right",
    "focus_up",
    "focus_down",
    "move_left",
    "move_right",
    "move_up",
    "move_down",
    "resize_grow_width",
    "resize_shrink_width",
    "resize_grow_height",
    "resize_shrink_height",
    "toggle_floating",
    "toggle_fullscreen",
    "move_next_desktop",
    "move_prev_desktop",
    "move_last_desktop",
    "move_to_desktop",
    "move_next_desktop_silent",
    "move_prev_desktop_silent",
    "move_to_desktop_silent",
    "switch_next_desktop",
    "switch_prev_desktop",
    "switch_last_desktop",
    "switch_to_desktop",
    "move_next_monitor",
    "move_prev_monitor",
];

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub key: String,
    pub message: String,
    pub help: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ValidateReport {
    pub warnings: Vec<Diagnostic>,
    pub errors: Vec<Diagnostic>,
}

impl Diagnostic {
    fn new(key: impl Into<String>, message: impl Into<String>, help: Option<&str>) -> Self {
        Self {
            key: key.into(),
            message: message.into(),
            help: help.map(str::to_string),
        }
    }
}

impl ValidateReport {
    fn error(&mut self, key: impl Into<String>, message: impl Into<String>, help: Option<&str>) {
        self.errors.push(Diagnostic::new(key, message, help));
    }

    fn warning(&mut self, key: impl Into<String>, message: impl Into<String>, help: Option<&str>) {
        self.warnings.push(Diagnostic::new(key, message, help));
    }
}

fn check_between<T: PartialOrd + Display>(
    report: &mut ValidateReport,
    key: &str,
    val: T,
    min: T,
    max: T,
    example: T,
) {
    if val < min || val > max {
        report.error(
            key,
            format!("{key} must be between {min} and {max} (got {val})"),
            Some(&format!(
                "Set a value between {min} and {max} (e.g. {example})."
            )),
        );
    }
}

fn check_min<T: PartialOrd + Display>(
    report: &mut ValidateReport,
    key: &str,
    val: T,
    min: T,
    example: T,
) {
    if val < min {
        report.error(
            key,
            format!("{key} must be >= {min} (got {val})"),
            Some(&format!("Set a value >= {min} (e.g. {example}).")),
        );
    }
}

pub fn validate(config: &Config) -> ValidateReport {
    let mut report = ValidateReport::default();
    let app = &config.appearance;

    check_between(
        &mut report,
        "appearance.window_opacity",
        app.window_opacity,
        0.0,
        1.0,
        0.85,
    );
    check_min(&mut report, "appearance.columns", app.columns, 1, 4);
    check_min(
        &mut report,
        "appearance.corner_radius",
        app.corner_radius,
        0.0,
        12.0,
    );
    check_min(
        &mut report,
        "appearance.border_width",
        app.border_width,
        0.0,
        1.0,
    );
    check_min(
        &mut report,
        "behavior.watchdog_timeout_secs",
        config.behavior.watchdog_timeout_secs,
        1,
        10,
    );
    // cheatsheet_delay_ms is u64 (>= 0); no upper cap required for numeric input.

    if config.behavior.default_terminal.trim().is_empty() {
        report.error(
            "behavior.default_terminal",
            "behavior.default_terminal cannot be empty".to_string(),
            Some("Use \"auto\" or a terminal command."),
        );
    }

    validate_nodes(&config.keys, "keys", &mut report);

    report
}

fn validate_action_payload(node_path: &str, command: &str, report: &mut ValidateReport) {
    if let Some(arg) = command.strip_prefix("media:") {
        if !VALID_MEDIA_ACTIONS.contains(&arg) {
            report.error(
                node_path,
                format!("{node_path}: unknown media action '{arg}'"),
                Some("Use one of: play_pause, play, pause, next, previous, stop, mute."),
            );
        }
    } else if let Some(arg) = command.strip_prefix("volume:") {
        let mut parts = arg.split(':');
        let op = parts.next().unwrap_or("");
        let step = parts.next();
        let extra = parts.next();
        if !VALID_VOLUME_ACTIONS.contains(&op) || extra.is_some() {
            report.error(
                node_path,
                format!("{node_path}: invalid volume action '{arg}'"),
                Some("Use up[:step], down[:step], set:<value>, toggle_mute, mute, or unmute."),
            );
        } else if let Some(step_str) = step
            && (!matches!(op, "up" | "down" | "set") || step_str.parse::<u32>().is_err())
        {
            report.error(
                node_path,
                format!("{node_path}: invalid volume step '{step_str}'"),
                Some("Provide a non-negative integer step for up, down, or set."),
            );
        }
    } else if let Some(arg) = command.strip_prefix("wm:")
        && !VALID_WM_ACTIONS.contains(&arg)
    {
        report.error(
            node_path,
            format!("{node_path}: unknown wm action '{arg}'"),
            None,
        );
    }
}

fn validate_nodes(
    nodes: &IndexMap<KeyBinding, ChordNode>,
    path: &str,
    report: &mut ValidateReport,
) {
    for (key, node) in nodes {
        let node_path = format!("{path}.{key:?}");
        match node {
            ChordNode::Action(action) => {
                if action.command.trim().is_empty() {
                    report.error(
                        &node_path,
                        format!("{node_path}: action command cannot be empty"),
                        None,
                    );
                } else if !VALID_PREFIXES.iter().any(|p| action.command.starts_with(p)) {
                    report.error(
                        &node_path,
                        format!("{node_path}: unknown action prefix in '{}'", action.command),
                        Some("Use a valid prefix: app:, cmd:, snippet:, key:, wm:, media:, volume:, http://, https://"),
                    );
                }

                validate_action_payload(&node_path, action.command.trim(), report);

                if action.options.terminal
                    && !action.command.starts_with("cmd:")
                    && !action.command.starts_with("app:")
                {
                    report.warning(
                        &node_path,
                        format!("{node_path}: 'terminal' only applies to app: and cmd: actions"),
                        None,
                    );
                }

                if action.options.focus && !action.command.starts_with("app:") {
                    report.warning(
                        &node_path,
                        format!("{node_path}: 'focus' only applies to app: actions"),
                        None,
                    );
                }

                if action.label.trim().is_empty() {
                    report.error(
                        &node_path,
                        format!("{node_path}: action label cannot be empty"),
                        None,
                    );
                }
            }
            ChordNode::Group(group) => {
                if group.label.trim().is_empty() {
                    report.error(
                        &node_path,
                        format!("{node_path}: group label cannot be empty"),
                        None,
                    );
                }
                if group.children.is_empty() {
                    report.warning(
                        &node_path,
                        format!("{node_path}: group has no children"),
                        None,
                    );
                } else {
                    validate_nodes(&group.children, &node_path, report);
                }
            }
        }
    }
}

#[derive(Default)]
struct Colors {
    red: &'static str,
    yellow: &'static str,
    green: &'static str,
    cyan: &'static str,
    bold: &'static str,
    dim: &'static str,
    reset: &'static str,
}

const ANSI: Colors = Colors {
    red: "\x1b[1;31m",
    yellow: "\x1b[1;33m",
    green: "\x1b[1;32m",
    cyan: "\x1b[36m",
    bold: "\x1b[1m",
    dim: "\x1b[2m",
    reset: "\x1b[0m",
};

impl Colors {
    fn detect() -> Self {
        if io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
            ANSI
        } else {
            Self::default()
        }
    }
}

fn find_key_span(content: &str, key_path: &str) -> Option<(usize, usize)> {
    let (target_section, target_key) = key_path.rsplit_once('.')?;
    let mut current_section = "";

    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(section) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current_section = section.trim();
            continue;
        }
        if current_section == target_section
            && let Some(eq_pos) = line.find('=')
            && line[..eq_pos].trim() == target_key
        {
            return Some((idx + 1, line.find(target_key)? + 1));
        }
    }
    None
}

fn print_diagnostic(is_error: bool, diag: &Diagnostic, content: &str, c: &Colors) {
    let (badge, color) = if is_error {
        ("×", c.red)
    } else {
        ("⚠", c.yellow)
    };

    let loc = find_key_span(content, &diag.key)
        .map(|(line_no, col)| format!("{}[{line_no}:{col}]{} ", c.dim, c.reset))
        .unwrap_or_default();

    eprintln!(
        "  {color}{badge}{} {loc}{}{}{}",
        c.reset, c.bold, diag.message, c.reset
    );

    if let Some(help) = &diag.help {
        eprintln!("    {}help:{} {}{help}{}", c.cyan, c.reset, c.dim, c.reset);
    }
}

impl Config {
    pub fn validate(path: PathBuf) -> Result<Self, ConfigError> {
        let c = Colors::detect();
        let tilde_path = Self::to_tilde_path(&path)?.display().to_string();

        let content = fs::read_to_string(&path).inspect_err(|e| {
            eprintln!("{}×{} Failed to read '{}': {e}", c.red, c.reset, tilde_path);
        })?;

        let config: Config = toml::from_str(&content).map_err(|e| {
            eprintln!(
                "{}×{} Invalid TOML in '{}':\n{e}",
                c.red, c.reset, tilde_path
            );
            ConfigError::from_toml(e, &content)
        })?;

        let report = validate(&config);

        for warning in &report.warnings {
            print_diagnostic(false, warning, &content, &c);
        }
        for error in &report.errors {
            print_diagnostic(true, error, &content, &c);
        }

        if !report.errors.is_empty() {
            eprintln!(
                "\n{}Found {} error(s) and {} warning(s){} in {}{}{}",
                c.red,
                report.errors.len(),
                report.warnings.len(),
                c.reset,
                c.bold,
                tilde_path,
                c.reset
            );
            return Err(ConfigError::Validation(report.errors));
        }

        let (prefix, warn_suffix) = if report.warnings.is_empty() {
            ("", String::new())
        } else {
            (
                "\n",
                format!(
                    " ({}{} warning(s){})",
                    c.yellow,
                    report.warnings.len(),
                    c.reset
                ),
            )
        };
        println!(
            "{prefix}{}✓{} Config is valid{warn_suffix}: {}{}{}",
            c.green, c.reset, c.bold, tilde_path, c.reset
        );

        Ok(config)
    }

    fn to_tilde_path(path: &Path) -> io::Result<PathBuf> {
        let home = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let expanded = path
            .strip_prefix("~")
            .ok()
            .and_then(|rest| home.as_ref().map(|h| h.join(rest)))
            .unwrap_or_else(|| path.to_path_buf());
        let abs_path = path::absolute(&expanded)?;

        let Some(home) = home else {
            return Ok(abs_path);
        };
        Ok(match abs_path.strip_prefix(&home) {
            Ok(rest) if rest.as_os_str().is_empty() => PathBuf::from("~"),
            Ok(rest) => Path::new("~").join(rest),
            Err(_) => abs_path,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_parses() {
        let src = include_str!("../../../examples/config.example.toml");
        let c: Config = toml::from_str(src).unwrap();
        assert!(validate(&c).errors.is_empty());
        let keys: Vec<String> = c.keys.keys().map(|k| format!("{k:?}")).collect();
        assert_eq!(keys.len(), 11, "{keys:?}");
        match c.keys.values().next().unwrap() {
            ChordNode::Action(a) => assert!(a.options.focus),
            _ => panic!("t should be action"),
        }
        let ChordNode::Group(m) = c.keys.values().last().unwrap() else {
            panic!()
        };
        assert_eq!(m.label, "Media & Audio");
        let ChordNode::Group(s) = m
            .children
            .values()
            .find(|n| matches!(n, ChordNode::Group(_)))
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(s.label, "Media");
    }

    #[test]
    fn terminal_and_focus_option_warnings() {
        let cfg: Config = toml::from_str(
            r#"
            [keys]
            a = ["app:htop", "Htop", { terminal = true, focus = true }]
            c = ["cmd:ls", "List", { terminal = true, focus = true }]
            m = ["media:play_pause", "Play", { terminal = true }]
            "#,
        )
        .unwrap();
        let report = validate(&cfg);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.warnings.len(), 2, "{:?}", report.warnings);
    }

    #[test]
    fn invalid_media_volume_wm_rejected() {
        let cfg: Config = toml::from_str(
            r#"
            [keys]
            a = ["media:rewind", "Rewind"]
            b = ["volume:up:abc", "Vol"]
            c = ["wm:fly_away", "Fly"]
            "#,
        )
        .unwrap();
        let report = validate(&cfg);
        assert_eq!(report.errors.len(), 3, "{:?}", report.errors);
    }
}
