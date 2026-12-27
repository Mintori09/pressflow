use pressflow_core::ExecutionError;

pub const KEY_ESC: u16 = 1;
pub const KEY_1: u16 = 2;
pub const KEY_2: u16 = 3;
pub const KEY_3: u16 = 4;
pub const KEY_4: u16 = 5;
pub const KEY_5: u16 = 6;
pub const KEY_6: u16 = 7;
pub const KEY_7: u16 = 8;
pub const KEY_8: u16 = 9;
pub const KEY_9: u16 = 10;
pub const KEY_0: u16 = 11;
pub const KEY_MINUS: u16 = 12;
pub const KEY_EQUAL: u16 = 13;
pub const KEY_BACKSPACE: u16 = 14;
pub const KEY_TAB: u16 = 15;
pub const KEY_Q: u16 = 16;
pub const KEY_W: u16 = 17;
pub const KEY_E: u16 = 18;
pub const KEY_R: u16 = 19;
pub const KEY_T: u16 = 20;
pub const KEY_Y: u16 = 21;
pub const KEY_U: u16 = 22;
pub const KEY_I: u16 = 23;
pub const KEY_O: u16 = 24;
pub const KEY_P: u16 = 25;
pub const KEY_LEFTBRACE: u16 = 26;
pub const KEY_RIGHTBRACE: u16 = 27;
pub const KEY_ENTER: u16 = 28;
pub const KEY_LEFTCTRL: u16 = 29;
pub const KEY_A: u16 = 30;
pub const KEY_S: u16 = 31;
pub const KEY_D: u16 = 32;
pub const KEY_F: u16 = 33;
pub const KEY_G: u16 = 34;
pub const KEY_H: u16 = 35;
pub const KEY_J: u16 = 36;
pub const KEY_K: u16 = 37;
pub const KEY_L: u16 = 38;
pub const KEY_SEMICOLON: u16 = 39;
pub const KEY_APOSTROPHE: u16 = 40;
pub const KEY_GRAVE: u16 = 41;
pub const KEY_LEFTSHIFT: u16 = 42;
pub const KEY_BACKSLASH: u16 = 43;
pub const KEY_Z: u16 = 44;
pub const KEY_X: u16 = 45;
pub const KEY_C: u16 = 46;
pub const KEY_V: u16 = 47;
pub const KEY_B: u16 = 48;
pub const KEY_N: u16 = 49;
pub const KEY_M: u16 = 50;
pub const KEY_COMMA: u16 = 51;
pub const KEY_DOT: u16 = 52;
pub const KEY_SLASH: u16 = 53;
pub const KEY_LEFTALT: u16 = 56;
pub const KEY_SPACE: u16 = 57;
pub const KEY_F1_BASE: u16 = 58; // F1=59 .. F10=68
pub const KEY_F11: u16 = 87;
pub const KEY_F12: u16 = 88;
pub const KEY_HOME: u16 = 102;
pub const KEY_UP: u16 = 103;
pub const KEY_PAGEUP: u16 = 104;
pub const KEY_LEFT: u16 = 105;
pub const KEY_RIGHT: u16 = 106;
pub const KEY_END: u16 = 107;
pub const KEY_DOWN: u16 = 108;
pub const KEY_PAGEDOWN: u16 = 109;
pub const KEY_INSERT: u16 = 110;
pub const KEY_DELETE: u16 = 111;
pub const KEY_LEFTMETA: u16 = 125;
pub const KEY_F13_BASE: u16 = 170; // F13=183 .. F24=194

pub fn key_name_to_code(
    key: &str,
    parse_function_key_number: impl Fn(&str) -> Option<u8>,
) -> Result<u16, ExecutionError> {
    let code = match key {
        "Return" => KEY_ENTER,
        "Escape" => KEY_ESC,
        "BackSpace" => KEY_BACKSPACE,
        "space" => KEY_SPACE,
        "Tab" => KEY_TAB,
        "Delete" => KEY_DELETE,
        "Home" => KEY_HOME,
        "End" => KEY_END,
        "Page_Up" => KEY_PAGEUP,
        "Page_Down" => KEY_PAGEDOWN,
        "Insert" => KEY_INSERT,
        "Up" => KEY_UP,
        "Down" => KEY_DOWN,
        "Left" => KEY_LEFT,
        "Right" => KEY_RIGHT,
        "a" => KEY_A,
        "b" => KEY_B,
        "c" => KEY_C,
        "d" => KEY_D,
        "e" => KEY_E,
        "f" => KEY_F,
        "g" => KEY_G,
        "h" => KEY_H,
        "i" => KEY_I,
        "j" => KEY_J,
        "k" => KEY_K,
        "l" => KEY_L,
        "m" => KEY_M,
        "n" => KEY_N,
        "o" => KEY_O,
        "p" => KEY_P,
        "q" => KEY_Q,
        "r" => KEY_R,
        "s" => KEY_S,
        "t" => KEY_T,
        "u" => KEY_U,
        "v" => KEY_V,
        "w" => KEY_W,
        "x" => KEY_X,
        "y" => KEY_Y,
        "z" => KEY_Z,
        "1" => KEY_1,
        "2" => KEY_2,
        "3" => KEY_3,
        "4" => KEY_4,
        "5" => KEY_5,
        "6" => KEY_6,
        "7" => KEY_7,
        "8" => KEY_8,
        "9" => KEY_9,
        "0" => KEY_0,
        "-" => KEY_MINUS,
        "=" => KEY_EQUAL,
        "[" => KEY_LEFTBRACE,
        "]" => KEY_RIGHTBRACE,
        "\\" => KEY_BACKSLASH,
        ";" => KEY_SEMICOLON,
        "'" => KEY_APOSTROPHE,
        "`" => KEY_GRAVE,
        "," => KEY_COMMA,
        "." => KEY_DOT,
        "/" => KEY_SLASH,
        _ => {
            if let Some(num) = parse_function_key_number(key) {
                let n = u16::from(num);
                return Ok(match n {
                    1..=10 => KEY_F1_BASE + n,
                    11 => KEY_F11,
                    12 => KEY_F12,
                    13..=24 => KEY_F13_BASE + n,
                    _ => unreachable!("parse_function_key_number guarantees 1..=24"),
                });
            }
            return Err(ExecutionError::Unsupported(format!(
                "no evdev keycode mapping for '{key}' (install wtype for full keysym support)"
            )));
        }
    };
    Ok(code)
}
