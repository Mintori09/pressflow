use super::*;

#[test]
fn detect_session_prefers_wayland_over_x11() {
    assert_eq!(
        detect_session_from_env(Some("wayland-0"), Some(":0")),
        SessionKind::Wayland
    );
    assert_eq!(
        detect_session_from_env(Some("  "), Some(":0")),
        SessionKind::X11
    );
    assert_eq!(detect_session_from_env(None, Some(":0")), SessionKind::X11);
    assert_eq!(detect_session_from_env(None, None), SessionKind::Unknown);
    assert_eq!(
        detect_session_from_env(Some(""), Some("  ")),
        SessionKind::Unknown
    );
}

#[test]
fn parse_key_combo_handles_aliases_whitespace_and_case() {
    assert_eq!(
        parse_key_combo("Ctrl + Shift + C").unwrap(),
        KeyCombo {
            modifiers: vec![Modifier::Ctrl, Modifier::Shift],
            key: "c".into(),
        }
    );
    assert_eq!(
        parse_key_combo("control+ctrl+meta+win+Enter").unwrap(),
        KeyCombo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt, Modifier::Super],
            key: "Return".into(),
        }
    );
    assert_eq!(
        parse_key_combo("mod1+mod4+pgup").unwrap(),
        KeyCombo {
            modifiers: vec![Modifier::Alt, Modifier::Super],
            key: "Page_Up".into(),
        }
    );
    assert_eq!(
        parse_key_combo("del").unwrap(),
        KeyCombo {
            modifiers: vec![],
            key: "Delete".into(),
        }
    );
    assert_eq!(
        parse_key_combo("f24").unwrap(),
        KeyCombo {
            modifiers: vec![],
            key: "F24".into(),
        }
    );
    assert_eq!(
        parse_key_combo("esc").unwrap(),
        KeyCombo {
            modifiers: vec![],
            key: "Escape".into(),
        }
    );
}

#[test]
fn parse_key_combo_rejects_invalid_inputs() {
    for invalid in [
        "",
        "   ",
        "Ctrl",
        "Ctrl+Shift",
        "Ctrl+",
        "Foo+C",
        "Ctrl+UnknownKey",
        "f25",
        "f0",
    ] {
        assert!(
            matches!(
                parse_key_combo(invalid),
                Err(ExecutionError::Unsupported(_))
            ),
            "expected Unsupported for '{invalid}'"
        );
    }
}

#[test]
fn build_text_args_for_all_backends() {
    assert_eq!(build_wtype_text_args("Xin chào"), vec!["--", "Xin chào"]);
    assert_eq!(
        build_ydotool_text_args("hello"),
        vec!["type", "--", "hello"]
    );
    assert_eq!(
        build_xdotool_text_args("hello"),
        vec!["type", "--clearmodifiers", "--delay", "0", "--", "hello"]
    );
}

#[test]
fn build_key_args_for_wtype_and_xdotool() {
    let combo = parse_key_combo("Ctrl+Shift+C").unwrap();
    assert_eq!(
        build_wtype_key_args(&combo),
        vec![
            "-M", "ctrl", "-M", "shift", "-k", "c", "-m", "shift", "-m", "ctrl"
        ]
    );
    assert_eq!(
        build_xdotool_key_args(&combo),
        vec!["key", "--clearmodifiers", "--", "ctrl+shift+c"]
    );
    assert_eq!(
        build_ydotool_key_args(&combo).unwrap(),
        vec!["key", "29:1", "42:1", "46:1", "46:0", "42:0", "29:0"]
    );
}

#[test]
fn build_ydotool_key_args_maps_special_and_function_keys() {
    let enter = parse_key_combo("Alt+Return").unwrap();
    assert_eq!(
        build_ydotool_key_args(&enter).unwrap(),
        vec!["key", "56:1", "28:1", "28:0", "56:0"]
    );
    let f12 = parse_key_combo("F12").unwrap();
    assert_eq!(
        build_ydotool_key_args(&f12).unwrap(),
        vec!["key", "88:1", "88:0"]
    );
    let f24 = parse_key_combo("F24").unwrap();
    assert_eq!(
        build_ydotool_key_args(&f24).unwrap(),
        vec!["key", "194:1", "194:0"]
    );
}
