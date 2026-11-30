use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct KeyModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
}

impl KeyModifiers {
    pub fn is_empty(&self) -> bool {
        !self.ctrl && !self.alt && !self.shift && !self.super_key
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
    Leader,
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

    pub fn char(c: char) -> Self {
        if c == ' ' {
            Self::space()
        } else {
            Self {
                modifiers: KeyModifiers::default(),
                code: KeyCode::Char(c),
            }
        }
    }

    pub fn space() -> Self {
        Self {
            modifiers: KeyModifiers::default(),
            code: KeyCode::Space,
        }
    }

    pub fn escape() -> Self {
        Self {
            modifiers: KeyModifiers::default(),
            code: KeyCode::Escape,
        }
    }

    pub fn backspace() -> Self {
        Self {
            modifiers: KeyModifiers::default(),
            code: KeyCode::Backspace,
        }
    }

    pub fn leader() -> Self {
        Self {
            modifiers: KeyModifiers::default(),
            code: KeyCode::Leader,
        }
    }

    fn canonicalize(mut self) -> Self {
        match self.code {
            KeyCode::Char(' ') => {
                self.code = KeyCode::Space;
            }
            KeyCode::Char(c) if !self.modifiers.has_non_shift() => {
                if self.modifiers.shift && c.is_ascii_alphabetic() {
                    self.code = KeyCode::Char(c.to_ascii_uppercase());
                    self.modifiers.shift = false;
                }
            }
            KeyCode::Char(c) if self.modifiers.has_non_shift() => {
                let lower = c.to_lowercase().next().unwrap_or(c);
                self.code = KeyCode::Char(lower);
            }
            _ => {}
        }
        self
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw == " " {
            return Ok(Self::space());
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Key binding cannot be empty".to_string());
        }

        if trimmed.chars().count() == 1 {
            let c = trimmed.chars().next().unwrap();
            return Ok(Self::char(c));
        }

        if !(trimmed.starts_with('<') && trimmed.ends_with('>')) {
            return Err(format!(
                "Invalid key notation '{raw}': multi-character keys must use <...> syntax"
            ));
        }

        let inner = &trimmed[1..trimmed.len() - 1];
        if inner.is_empty() {
            return Err("Empty <> key notation".to_string());
        }

        let (mod_parts, key_str): (Vec<&str>, &str) = if inner == "-" {
            (Vec::new(), "-")
        } else if let Some(prefix) = inner.strip_suffix("--") {
            let mods = if prefix.is_empty() {
                Vec::new()
            } else {
                prefix.split('-').collect()
            };
            (mods, "-")
        } else {
            let parts: Vec<&str> = inner.split('-').collect();
            let (mods, key_part) = parts.split_at(parts.len() - 1);
            (mods.to_vec(), key_part[0])
        };
        if key_str.is_empty() {
            return Err(format!("Missing key name in '{raw}'"));
        }

        let mut mods = KeyModifiers::default();
        for m in mod_parts {
            match m.to_ascii_lowercase().as_str() {
                "c" | "ctrl" | "control" => mods.ctrl = true,
                "a" | "alt" | "m" | "meta" => mods.alt = true,
                "s" | "shift" => mods.shift = true,
                "d" | "super" | "mod4" | "win" | "cmd" => mods.super_key = true,
                other => return Err(format!("Unknown modifier '{other}' in '{raw}'")),
            }
        }

        let code = parse_key_code(key_str)?;
        Ok(Self {
            modifiers: mods,
            code,
        }
        .canonicalize())
    }

    fn append_modifiers(&self, s: &mut String) {
        if self.modifiers.ctrl {
            s.push_str("C-");
        }
        if self.modifiers.alt {
            s.push_str("A-");
        }
        if self.modifiers.shift {
            s.push_str("S-");
        }
        if self.modifiers.super_key {
            s.push_str("D-");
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
        if self.modifiers.is_empty() {
            return match self.code {
                KeyCode::Space => "␣".to_string(),
                KeyCode::Char(c) => c.to_string(),
                _ => key_code_canonical_name(self.code),
            };
        }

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

fn parse_key_code(s: &str) -> Result<KeyCode, String> {
    if s.chars().count() == 1 {
        let c = s.chars().next().unwrap();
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
        "leader" => Ok(KeyCode::Leader),
        lower if lower.starts_with('f') => {
            if let Ok(n) = lower[1..].parse::<u8>()
                && (1..=24).contains(&n)
            {
                return Ok(KeyCode::Function(n));
            }
            Err(format!("Unknown key '<{s}>'"))
        }
        _ => Err(format!("Unknown key '<{s}>'")),
    }
}

fn key_code_canonical_name(code: KeyCode) -> String {
    match code {
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Space => "Space".to_string(),
        KeyCode::Enter => "CR".to_string(),
        KeyCode::Tab => "Tab".to_string(),
        KeyCode::Backspace => "BS".to_string(),
        KeyCode::Delete => "Del".to_string(),
        KeyCode::Escape => "Esc".to_string(),
        KeyCode::Up => "Up".to_string(),
        KeyCode::Down => "Down".to_string(),
        KeyCode::Left => "Left".to_string(),
        KeyCode::Right => "Right".to_string(),
        KeyCode::Home => "Home".to_string(),
        KeyCode::End => "End".to_string(),
        KeyCode::PageUp => "PageUp".to_string(),
        KeyCode::PageDown => "PageDown".to_string(),
        KeyCode::Insert => "Insert".to_string(),
        KeyCode::Function(n) => format!("F{n}"),
        KeyCode::Leader => "Leader".to_string(),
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
        assert_eq!(KeyBinding::parse("f").unwrap().to_canonical_string(), "f");
        assert_eq!(KeyBinding::parse("F").unwrap().to_canonical_string(), "F");
        assert_eq!(
            KeyBinding::parse("<S-f>").unwrap().to_canonical_string(),
            "F"
        );
        assert_eq!(
            KeyBinding::parse(" ").unwrap().to_canonical_string(),
            "<Space>"
        );
        assert_eq!(
            KeyBinding::parse("<space>").unwrap().to_canonical_string(),
            "<Space>"
        );
        assert_eq!(
            KeyBinding::parse("<c-s-k>").unwrap().to_canonical_string(),
            "<C-S-k>"
        );
        assert_eq!(
            KeyBinding::parse("<M-F12>").unwrap().to_canonical_string(),
            "<A-F12>"
        );
        assert_eq!(
            KeyBinding::parse("<leader>").unwrap().to_canonical_string(),
            "<Leader>"
        );
        assert_eq!(
            KeyBinding::parse("<Super-CR>")
                .unwrap()
                .to_canonical_string(),
            "<D-CR>"
        );
        assert_eq!(
            KeyBinding::parse("<C-->").unwrap().to_canonical_string(),
            "<C-->"
        );
        assert_eq!(
            KeyBinding::parse("<Space>").unwrap().to_display_label(),
            "␣"
        );
        assert_eq!(
            KeyBinding::parse("<C-S-k>").unwrap().to_display_label(),
            "C-S-k"
        );
        assert_eq!(KeyBinding::parse("<").unwrap().to_canonical_string(), "<");
        assert_eq!(
            KeyBinding::parse("<S-1>").unwrap().to_canonical_string(),
            "<S-1>"
        );
        assert_eq!(
            KeyBinding::parse("<Esc>").unwrap().to_display_label(),
            "Esc"
        );
    }

    #[test]
    fn reject_invalid_notations() {
        assert!(KeyBinding::parse("").is_err());
        assert!(KeyBinding::parse("<C->").is_err());
        assert!(KeyBinding::parse("<UnknownKey>").is_err());
        assert!(KeyBinding::parse("<F0>").is_err());
        assert!(KeyBinding::parse("<F25>").is_err());
        assert!(KeyBinding::parse("abc").is_err());
    }
}
