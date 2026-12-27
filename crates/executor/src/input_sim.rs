use std::env;

use pressflow_core::ExecutionError;

use crate::{evdev, spawner};

const WTYPE_BIN: &str = "wtype";
const YDOTOOL_BIN: &str = "ydotool";
const XDOTOOL_BIN: &str = "xdotool";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Wayland,
    X11,
    Unknown,
}

#[must_use]
fn detect_session_from_env(
    wayland_display: Option<&str>,
    x11_display: Option<&str>,
) -> SessionKind {
    if wayland_display.is_some_and(|v| !v.trim().is_empty()) {
        SessionKind::Wayland
    } else if x11_display.is_some_and(|v| !v.trim().is_empty()) {
        SessionKind::X11
    } else {
        SessionKind::Unknown
    }
}

#[must_use]
pub fn detect_session() -> SessionKind {
    let wayland = env::var("WAYLAND_DISPLAY").ok();
    let x11 = env::var("DISPLAY").ok();
    detect_session_from_env(wayland.as_deref(), x11.as_deref())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Ctrl,
    Shift,
    Alt,
    Super,
}

impl Modifier {
    #[must_use]
    pub const fn as_wtype_name(self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::Shift => "shift",
            Self::Alt => "alt",
            Self::Super => "logo",
        }
    }

    #[must_use]
    pub const fn as_xdotool_name(self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::Shift => "shift",
            Self::Alt => "alt",
            Self::Super => "super",
        }
    }

    #[must_use]
    pub const fn as_evdev_code(self) -> u16 {
        match self {
            Self::Ctrl => evdev::KEY_LEFTCTRL,
            Self::Shift => evdev::KEY_LEFTSHIFT,
            Self::Alt => evdev::KEY_LEFTALT,
            Self::Super => evdev::KEY_LEFTMETA,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCombo {
    pub modifiers: Vec<Modifier>,
    pub key: String,
}

fn parse_modifier(token: &str) -> Option<Modifier> {
    match token.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(Modifier::Ctrl),
        "shift" => Some(Modifier::Shift),
        "alt" | "mod1" | "meta" => Some(Modifier::Alt),
        "super" | "logo" | "win" | "mod4" => Some(Modifier::Super),
        _ => None,
    }
}

fn parse_function_key_number(token: &str) -> Option<u8> {
    let rest = token
        .strip_prefix('f')
        .or_else(|| token.strip_prefix('F'))?;
    let num = rest.parse::<u8>().ok()?;
    (1..=24).contains(&num).then_some(num)
}

fn parse_function_key(lower: &str) -> Option<String> {
    parse_function_key_number(lower).map(|num| format!("F{num}"))
}

fn normalize_key_name(token: &str) -> Result<String, ExecutionError> {
    let lower = token.to_ascii_lowercase();
    let named = match lower.as_str() {
        "enter" | "return" => Some("Return"),
        "esc" | "escape" => Some("Escape"),
        "backspace" => Some("BackSpace"),
        "space" => Some("space"),
        "tab" => Some("Tab"),
        "delete" | "del" => Some("Delete"),
        "home" => Some("Home"),
        "end" => Some("End"),
        "pageup" | "page_up" | "pgup" => Some("Page_Up"),
        "pagedown" | "page_down" | "pgdn" => Some("Page_Down"),
        "insert" | "ins" => Some("Insert"),
        "up" => Some("Up"),
        "down" => Some("Down"),
        "left" => Some("Left"),
        "right" => Some("Right"),
        _ => None,
    };
    if let Some(mapped) = named {
        return Ok(mapped.to_string());
    }

    if let Some(fkey) = parse_function_key(&lower) {
        return Ok(fkey);
    }

    let mut chars = token.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return Ok(if ch.is_ascii_alphabetic() {
            ch.to_ascii_lowercase().to_string()
        } else {
            ch.to_string()
        });
    }

    Err(ExecutionError::Unsupported(format!(
        "unsupported key name '{token}'"
    )))
}

pub fn parse_key_combo(raw: &str) -> Result<KeyCombo, ExecutionError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ExecutionError::Unsupported("empty key combo".into()));
    }

    let tokens: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    if tokens.iter().any(|t| t.is_empty()) {
        return Err(ExecutionError::Unsupported(format!(
            "invalid key combo '{raw}'"
        )));
    }

    let mut modifiers = Vec::new();
    for token in &tokens[..tokens.len() - 1] {
        let Some(modifier) = parse_modifier(token) else {
            return Err(ExecutionError::Unsupported(format!(
                "unknown modifier '{token}' in key combo '{raw}'"
            )));
        };
        if !modifiers.contains(&modifier) {
            modifiers.push(modifier);
        }
    }

    let last = tokens[tokens.len() - 1];
    if parse_modifier(last).is_some() {
        return Err(ExecutionError::Unsupported(format!(
            "key combo '{raw}' is missing a main key"
        )));
    }

    let key = normalize_key_name(last)?;
    Ok(KeyCombo { modifiers, key })
}

#[must_use]
fn build_wtype_text_args(text: &str) -> Vec<String> {
    vec!["--".into(), text.into()]
}

#[must_use]
fn build_ydotool_text_args(text: &str) -> Vec<String> {
    vec!["type".into(), "--".into(), text.into()]
}

#[must_use]
fn build_wtype_key_args(combo: &KeyCombo) -> Vec<String> {
    let mut args = Vec::with_capacity(combo.modifiers.len() * 4 + 2);
    for m in &combo.modifiers {
        args.push("-M".into());
        args.push(m.as_wtype_name().into());
    }
    args.push("-k".into());
    args.push(combo.key.clone());
    for m in combo.modifiers.iter().rev() {
        args.push("-m".into());
        args.push(m.as_wtype_name().into());
    }
    args
}

#[must_use]
fn build_xdotool_text_args(text: &str) -> Vec<String> {
    vec![
        "type".into(),
        "--clearmodifiers".into(),
        "--delay".into(),
        "0".into(),
        "--".into(),
        text.into(),
    ]
}

fn build_ydotool_key_args(combo: &KeyCombo) -> Result<Vec<String>, ExecutionError> {
    let key_code = evdev::key_name_to_code(&combo.key, parse_function_key_number)?;
    let mut args = Vec::with_capacity(combo.modifiers.len() * 2 + 3);
    args.push("key".into());
    for m in &combo.modifiers {
        args.push(format!("{}:1", m.as_evdev_code()));
    }
    args.push(format!("{key_code}:1"));
    args.push(format!("{key_code}:0"));
    for m in combo.modifiers.iter().rev() {
        args.push(format!("{}:0", m.as_evdev_code()));
    }
    Ok(args)
}

#[must_use]
fn build_xdotool_key_args(combo: &KeyCombo) -> Vec<String> {
    let mut chord: Vec<&str> = combo
        .modifiers
        .iter()
        .map(|m| m.as_xdotool_name())
        .collect();
    chord.push(&combo.key);
    vec![
        "key".into(),
        "--clearmodifiers".into(),
        "--".into(),
        chord.join("+"),
    ]
}

fn spawn_for_session(
    action: &str,
    build_wtype: impl FnOnce() -> Vec<String>,
    build_ydotool: impl FnOnce() -> Result<Vec<String>, ExecutionError>,
    build_xdotool: impl FnOnce() -> Vec<String>,
) -> Result<(), ExecutionError> {
    match detect_session() {
        SessionKind::Wayland => {
            if spawner::is_executable_in_path(WTYPE_BIN) {
                return spawner::spawn_program(WTYPE_BIN, &build_wtype());
            }
            if spawner::is_executable_in_path(YDOTOOL_BIN) {
                let args = build_ydotool()?;
                return spawner::spawn_program(YDOTOOL_BIN, &args);
            }
            Err(ExecutionError::CommandFailed(format!(
                "neither wtype nor ydotool found in PATH (install wtype or ydotool for Wayland {action})"
            )))
        }
        SessionKind::X11 => {
            if spawner::is_executable_in_path(XDOTOOL_BIN) {
                return spawner::spawn_program(XDOTOOL_BIN, &build_xdotool());
            }
            Err(ExecutionError::CommandFailed(format!(
                "xdotool not found in PATH (install xdotool for X11 {action})"
            )))
        }
        SessionKind::Unknown => Err(ExecutionError::CommandFailed(format!(
            "cannot {action}: neither WAYLAND_DISPLAY nor DISPLAY is set"
        ))),
    }
}

pub fn type_text(text: &str) -> Result<(), ExecutionError> {
    spawn_for_session(
        "type text",
        || build_wtype_text_args(text),
        || Ok(build_ydotool_text_args(text)),
        || build_xdotool_text_args(text),
    )
}

pub fn send_key_combo(raw: &str) -> Result<(), ExecutionError> {
    let combo = parse_key_combo(raw)?;
    spawn_for_session(
        "send key combo",
        || build_wtype_key_args(&combo),
        || build_ydotool_key_args(&combo),
        || build_xdotool_key_args(&combo),
    )
}

#[cfg(test)]
#[path = "input_sim_tests.rs"]
mod tests;
