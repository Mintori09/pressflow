use config::key_binding::{KeyBinding, KeyCode, KeyModifiers};
use smithay_client_toolkit::seat::keyboard::{Keysym, Modifiers};

#[must_use]
pub fn map_modifiers(mods: &Modifiers) -> KeyModifiers {
    KeyModifiers {
        ctrl: mods.ctrl,
        alt: mods.alt,
        shift: mods.shift,
        super_key: mods.logo,
    }
}

#[must_use]
pub fn is_standalone_modifier(keysym: Keysym) -> bool {
    matches!(
        keysym,
        Keysym::Shift_L
            | Keysym::Shift_R
            | Keysym::Control_L
            | Keysym::Control_R
            | Keysym::Alt_L
            | Keysym::Alt_R
            | Keysym::Super_L
            | Keysym::Super_R
            | Keysym::Meta_L
            | Keysym::Meta_R
            | Keysym::Caps_Lock
            | Keysym::Num_Lock
    )
}

#[must_use]
pub fn map_keysym_to_binding(keysym: Keysym, mods: &Modifiers) -> Option<KeyBinding> {
    if is_standalone_modifier(keysym) {
        return None;
    }

    let mut modifiers = map_modifiers(mods);
    if let Some(code) = map_special_keysym(keysym) {
        return Some(KeyBinding::new(modifiers, code));
    }

    let ch = map_char_keysym(keysym)?;
    let normalized = if ch.is_alphabetic() {
        ch.to_lowercase().next().unwrap_or(ch)
    } else {
        if modifiers.shift && !modifiers.ctrl && !modifiers.alt && !modifiers.super_key {
            modifiers.shift = false;
        }
        ch
    };

    Some(KeyBinding::new(modifiers, KeyCode::Char(normalized)))
}

fn map_special_keysym(keysym: Keysym) -> Option<KeyCode> {
    let code = match keysym {
        Keysym::space => KeyCode::Space,
        Keysym::Return | Keysym::KP_Enter => KeyCode::Enter,
        Keysym::Tab | Keysym::ISO_Left_Tab => KeyCode::Tab,
        Keysym::BackSpace => KeyCode::Backspace,
        Keysym::Delete => KeyCode::Delete,
        Keysym::Escape => KeyCode::Escape,
        Keysym::Up => KeyCode::Up,
        Keysym::Down => KeyCode::Down,
        Keysym::Left => KeyCode::Left,
        Keysym::Right => KeyCode::Right,
        Keysym::Home => KeyCode::Home,
        Keysym::End => KeyCode::End,
        Keysym::Page_Up => KeyCode::PageUp,
        Keysym::Page_Down => KeyCode::PageDown,
        Keysym::Insert => KeyCode::Insert,
        Keysym::F1 => KeyCode::Function(1),
        Keysym::F2 => KeyCode::Function(2),
        Keysym::F3 => KeyCode::Function(3),
        Keysym::F4 => KeyCode::Function(4),
        Keysym::F5 => KeyCode::Function(5),
        Keysym::F6 => KeyCode::Function(6),
        Keysym::F7 => KeyCode::Function(7),
        Keysym::F8 => KeyCode::Function(8),
        Keysym::F9 => KeyCode::Function(9),
        Keysym::F10 => KeyCode::Function(10),
        Keysym::F11 => KeyCode::Function(11),
        Keysym::F12 => KeyCode::Function(12),
        _ => return None,
    };
    Some(code)
}

fn map_char_keysym(keysym: Keysym) -> Option<char> {
    let ch = keysym.key_char()?;
    if ch.is_control() {
        return None;
    }
    Some(ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(ctrl: bool, alt: bool, shift: bool, logo: bool) -> Modifiers {
        Modifiers {
            ctrl,
            alt,
            shift,
            caps_lock: false,
            num_lock: false,
            logo,
        }
    }

    #[test]
    fn ignores_standalone_modifiers() {
        let none = mods(false, false, false, false);
        assert_eq!(map_keysym_to_binding(Keysym::Shift_L, &none), None);
        assert_eq!(map_keysym_to_binding(Keysym::Control_L, &none), None);
        assert_eq!(map_keysym_to_binding(Keysym::Alt_L, &none), None);
        assert_eq!(map_keysym_to_binding(Keysym::Super_L, &none), None);
        assert_eq!(map_keysym_to_binding(Keysym::Caps_Lock, &none), None);
    }

    #[test]
    fn maps_special_and_chord_keys() {
        let none = mods(false, false, false, false);
        assert_eq!(
            map_keysym_to_binding(Keysym::space, &none),
            Some(KeyBinding::space())
        );
        assert_eq!(
            map_keysym_to_binding(Keysym::Escape, &none),
            Some(KeyBinding::escape())
        );
        assert_eq!(
            map_keysym_to_binding(Keysym::BackSpace, &none),
            Some(KeyBinding::backspace())
        );
        assert_eq!(
            map_keysym_to_binding(Keysym::Return, &none),
            Some(KeyBinding::new(KeyModifiers::default(), KeyCode::Enter))
        );

        let ctrl_shift = mods(true, false, true, false);
        assert_eq!(
            map_keysym_to_binding(Keysym::k, &ctrl_shift),
            Some(KeyBinding::parse("<C-S-k>").unwrap())
        );

        let ctrl = mods(true, false, false, false);
        assert_eq!(
            map_keysym_to_binding(Keysym::minus, &ctrl),
            Some(KeyBinding::parse("<C-->").unwrap())
        );
    }

    #[test]
    fn maps_xkb_shifted_and_capslock_keysyms() {
        let ctrl_shift = mods(true, false, true, false);
        assert_eq!(
            map_keysym_to_binding(Keysym::K, &ctrl_shift),
            Some(KeyBinding::parse("<C-S-k>").unwrap())
        );

        let shift = mods(false, false, true, false);
        assert_eq!(
            map_keysym_to_binding(Keysym::question, &shift),
            Some(KeyBinding::char('?'))
        );

        let caps_only = Modifiers {
            caps_lock: true,
            ..mods(false, false, false, false)
        };
        assert_eq!(
            map_keysym_to_binding(Keysym::T, &caps_only),
            Some(KeyBinding::char('t'))
        );
    }
}
