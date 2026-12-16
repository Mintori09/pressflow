use std::{
    env,
    fmt::Display,
    fs, io,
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
        if !VALID_VOLUME_ACTIONS.contains(&op) || extra.is_some() || (op == "set" && step.is_none()) {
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
        let node_path = format!("{path}.{key}");
        match node {
            ChordNode::Action(action) => {
                if action.command.trim().is_empty() {
                    report.error(
                        &node_path,
                        format!("{node_path}: action command cannot be empty"),
                        None,
                    );
                } else if !VALID_PREFIXES.iter().any(|p| action.command.starts_with(p)) {
                    let is_plugin_prefix = action
                        .command
                        .split_once(':')
                        .is_some_and(|(prefix, value)| {
                            !prefix.is_empty()
                                && !value.trim().is_empty()
                                && prefix
                                    .bytes()
                                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
                        });
                    if is_plugin_prefix {
                        report.warning(
                            &node_path,
                            format!("{node_path}: non-builtin action prefix in '{}'", action.command),
                            Some("Ensure a plugin handles this prefix, or use a built-in prefix."),
                        );
                    } else {
                        report.error(
                            &node_path,
                            format!("{node_path}: unknown action prefix in '{}'", action.command),
                            Some("Use a valid prefix: app:, cmd:, snippet:, key:, wm:, media:, volume:, http://, https://"),
                        );
                    }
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

#[path = "validate_format.rs"]
mod validate_format;

use validate_format::{Colors, print_diagnostic};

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
#[path = "validate_tests.rs"]
mod tests;
