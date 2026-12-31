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

#[test]
fn valid_wm_actions_and_placeholders_accepted() {
    let cfg: Config = toml::from_str(
        r#"
        [keys]
        a = ["wm:focus_left", "Focus Left"]
        b = ["wm:switch_to_desktop:1", "Desktop 1"]
        c = ["wm:switch_to_desktop:9", "Desktop 9"]
        d = ["wm:move_to_desktop:3", "Move to 3"]
        e = ["wm:move_to_desktop_silent:2", "Move silent 2"]
        f = ["wm:switch_to_desktop:{input:Desktop}", "Switch desktop"]
        g = ["wm:move_to_desktop:{input}", "Move desktop"]
        "#,
    )
    .unwrap();
    let report = validate(&cfg);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn invalid_wm_desktop_indices_and_extras_rejected() {
    let cfg: Config = toml::from_str(
        r#"
        [keys]
        a = ["wm:switch_to_desktop", "Missing"]
        b = ["wm:switch_to_desktop:", "Empty"]
        c = ["wm:switch_to_desktop:0", "Zero"]
        d = ["wm:switch_to_desktop:+1", "Plus"]
        e = ["wm:switch_to_desktop:abc", "Non-numeric"]
        f = ["wm:switch_to_desktop:{input:Desktop}foo", "Partial"]
        g = ["wm:switch_to_desktop:{input:Desktop}:2", "Extra colon"]
        h = ["wm:focus_left:2", "Unexpected arg"]
        "#,
    )
    .unwrap();
    let report = validate(&cfg);
    assert_eq!(report.errors.len(), 8, "{:?}", report.errors);
}
