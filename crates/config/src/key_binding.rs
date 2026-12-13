use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::KeyBindingError;
use std::{borrow::Cow, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct KeyModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
}

impl KeyModifiers {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn has_non_shift(&self) -> bool {
        self.ctrl || self.alt || self.super_key
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Space,
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Function(u8),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyBinding {
    pub modifiers: KeyModifiers,
    pub code: KeyCode,
}

impl KeyBinding {
    pub fn new(modifiers: KeyModifiers, code: KeyCode) -> Self {
        Self { modifiers, code }.canonicalize()
    }

    fn bare(code: KeyCode) -> Self {
        Self {
            modifiers: KeyModifiers::default(),
            code,
        }
    }

    pub fn char(c: char) -> Self {
        Self::bare(if c == ' ' {
            KeyCode::Space
        } else {
            KeyCode::Char(c)
        })
    }

    pub fn space() -> Self {
        Self::bare(KeyCode::Space)
    }

    pub fn escape() -> Self {
        Self::bare(KeyCode::Escape)
    }

    pub fn backspace() -> Self {
        Self::bare(KeyCode::Backspace)
    }

    fn canonicalize(mut self) -> Self {
        match self.code {
            KeyCode::Char(' ') => self.code = KeyCode::Space,
            KeyCode::Char(c) if self.modifiers.has_non_shift() => {
                self.code = KeyCode::Char(c.to_lowercase().next().unwrap_or(c));
            }
            KeyCode::Char(c) if self.modifiers.shift && c.is_ascii_alphabetic() => {
                self.code = KeyCode::Char(c.to_ascii_uppercase());
                self.modifiers.shift = false;
            }
            _ => {}
        }
        self
    }

    pub fn parse(raw: &str) -> Result<Self, KeyBindingError> {
        if raw == " " {
            return Ok(Self::space());
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(KeyBindingError::Empty);
        }

        if let Some(c) = single_char(trimmed) {
            return Ok(Self::char(c));
        }

        let inner = trimmed
            .strip_prefix('<')
            .and_then(|s| s.strip_suffix('>'))
            .ok_or_else(|| KeyBindingError::MissingBrackets(raw.to_string()))?;
        if inner.is_empty() {
            return Err(KeyBindingError::EmptyBrackets);
        }

        let (mod_prefix, key_str) = if inner == "-" {
            (None, "-")
        } else if let Some(prefix) = inner.strip_suffix("--") {
            (Some(prefix).filter(|p| !p.is_empty()), "-")
        } else {
            inner
                .rsplit_once('-')
                .map_or((None, inner), |(p, k)| (Some(p), k))
        };
        if key_str.is_empty() {
            return Err(KeyBindingError::MissingKeyName(raw.to_string()));
        }

        let mut modifiers = KeyModifiers::default();
        if let Some(prefix) = mod_prefix {
            for m in prefix.split('-') {
                match m.to_ascii_lowercase().as_str() {
                    "c" | "ctrl" | "control" => modifiers.ctrl = true,
                    "a" | "alt" | "m" | "meta" => modifiers.alt = true,
                    "s" | "shift" => modifiers.shift = true,
                    "d" | "super" | "mod4" | "win" | "cmd" => modifiers.super_key = true,
                    other => {
                        return Err(KeyBindingError::UnknownModifier {
                            modifier: other.to_string(),
                            raw: raw.to_string(),
                        });
                    }
                }
            }
        }

        Ok(Self::new(modifiers, parse_key_code(key_str)?))
    }

    fn append_modifiers(&self, s: &mut String) {
        for (enabled, prefix) in [
            (self.modifiers.ctrl, "C-"),
            (self.modifiers.alt, "A-"),
            (self.modifiers.shift, "S-"),
            (self.modifiers.super_key, "D-"),
        ] {
            if enabled {
                s.push_str(prefix);
            }
        }
    }

    pub fn to_canonical_string(&self) -> String {
        if self.modifiers.is_empty()
            && let KeyCode::Char(c) = self.code
        {
            return c.to_string();
        }

        let mut s = String::from("<");
        self.append_modifiers(&mut s);
        s.push_str(&key_code_canonical_name(self.code));
        s.push('>');
        s
    }

    pub fn to_display_label(&self) -> String {
        let mut s = String::new();
        self.append_modifiers(&mut s);
        match self.code {
            KeyCode::Space => s.push('␣'),
            KeyCode::Char(c) => s.push(c),
            _ => s.push_str(&key_code_canonical_name(self.code)),
        }
        s
    }
}

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    chars.next().filter(|_| chars.next().is_none())
}

fn parse_key_code(s: &str) -> Result<KeyCode, KeyBindingError> {
    if let Some(c) = single_char(s) {
        return Ok(if c == ' ' {
            KeyCode::Space
        } else {
            KeyCode::Char(c)
        });
    }

    match s.to_ascii_lowercase().as_str() {
        "space" => Ok(KeyCode::Space),
        "cr" | "enter" | "return" => Ok(KeyCode::Enter),
        "tab" => Ok(KeyCode::Tab),
        "bs" | "backspace" => Ok(KeyCode::Backspace),
        "del" | "delete" => Ok(KeyCode::Delete),
        "esc" | "escape" => Ok(KeyCode::Escape),
        "up" => Ok(KeyCode::Up),
        "down" => Ok(KeyCode::Down),
        "left" => Ok(KeyCode::Left),
        "right" => Ok(KeyCode::Right),
        "home" => Ok(KeyCode::Home),
        "end" => Ok(KeyCode::End),
        "pageup" | "page_up" | "prior" => Ok(KeyCode::PageUp),
        "pagedown" | "page_down" | "next" => Ok(KeyCode::PageDown),
        "insert" => Ok(KeyCode::Insert),
        lower => lower
            .strip_prefix('f')
            .and_then(|rest| rest.parse::<u8>().ok())
            .filter(|n| (1..=24).contains(n))
            .map(KeyCode::Function)
            .ok_or_else(|| KeyBindingError::UnknownKey(s.to_string())),
    }
}

fn key_code_canonical_name(code: KeyCode) -> Cow<'static, str> {
    match code {
        KeyCode::Char(c) => c.to_string().into(),
        KeyCode::Space => "Space".into(),
        KeyCode::Enter => "CR".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::Backspace => "BS".into(),
        KeyCode::Delete => "Del".into(),
        KeyCode::Escape => "Esc".into(),
        KeyCode::Up => "Up".into(),
        KeyCode::Down => "Down".into(),
        KeyCode::Left => "Left".into(),
        KeyCode::Right => "Right".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        KeyCode::PageUp => "PageUp".into(),
        KeyCode::PageDown => "PageDown".into(),
        KeyCode::Insert => "Insert".into(),
        KeyCode::Function(n) => format!("F{n}").into(),
    }
}

impl fmt::Display for KeyBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_canonical_string())
    }
}

impl Serialize for KeyBinding {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_canonical_string())
    }
}

impl<'de> Deserialize<'de> for KeyBinding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_canonicalize_vim_notations() {
        for (input, expected) in [
            ("f", "f"),
            ("F", "F"),
            ("<S-f>", "F"),
            (" ", "<Space>"),
            ("<space>", "<Space>"),
            ("<c-s-k>", "<C-S-k>"),
            ("<M-F12>", "<A-F12>"),
            ("<Super-CR>", "<D-CR>"),
            ("<C-->", "<C-->"),
            ("<", "<"),
            ("<S-1>", "<S-1>"),
        ] {
            assert_eq!(
                KeyBinding::parse(input).unwrap().to_canonical_string(),
                expected
            );
        }

        for (input, expected) in [("<Space>", "␣"), ("<C-S-k>", "C-S-k"), ("<Esc>", "Esc")] {
            assert_eq!(
                KeyBinding::parse(input).unwrap().to_display_label(),
                expected
            );
        }
    }

    #[test]
    fn reject_invalid_notations() {
        for invalid in ["", "<C->", "<UnknownKey>", "<F0>", "<F25>", "abc"] {
            assert!(KeyBinding::parse(invalid).is_err(), "{invalid}");
        }
    }
}
