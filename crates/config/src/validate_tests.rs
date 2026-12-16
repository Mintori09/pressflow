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
