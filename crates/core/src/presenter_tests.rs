use super::*;

fn sample_config() -> Config {
    toml::from_str(
        r#"
[behavior]
cheatsheet_idle_mode = "invisible"

[keys]
t = ["cmd:alacritty", "Terminal"]
"#,
    )
    .unwrap()
}

#[test]
fn interpolate_preview_replaces_all_placeholders() {
    assert_eq!(
        interpolate_preview("cp {input:File} {input:File}.bak", "a.txt"),
        "cp a.txt a.txt.bak"
    );
    assert_eq!(
        interpolate_preview("echo {input:Msg} -- {input}", "hello"),
        "echo hello -- hello"
    );
    assert_eq!(
        interpolate_preview("echo {input_other} {input}", "world"),
        "echo {input_other} world"
    );
}

#[test]
fn active_error_forces_indicator_when_idle_mode_hidden() {
    let cfg = sample_config();
    let state = SessionState::Active {
        path: Vec::new(),
        sticky: false,
        cheatsheet_visible: false,
        last_error: Some("No binding for z".to_string()),
        context_label: None,
    };

    let vm = build_hud_view_model(&state, &cfg, None);
    assert_eq!(vm.mode, HudMode::Indicator);
    assert!(vm.visible);
    assert!(vm.compact_indicator);
    assert_eq!(vm.error_message, "No binding for z");
}

#[test]
fn idle_returns_hidden_view_model() {
    let cfg = sample_config();
    let vm = build_hud_view_model(&SessionState::Idle, &cfg, None);
    assert_eq!(vm.mode, HudMode::Hidden);
    assert!(!vm.visible);
    assert!(vm.items.is_empty());
}

#[test]
fn active_modes_items_title_and_repeat_hint() {
    let mut cfg: Config = toml::from_str(
        r#"
[behavior]
cheatsheet_idle_mode = "invisible"

[keys]
t = ["cmd:alacritty", "Terminal"]

[keys.w]
label = "Window"
f = ["cmd:toggle-float", "Float"]
"#,
    )
    .unwrap();

    let last_rep = (
        KeyBinding::char('t'),
        ActionNode {
            command: "cmd:alacritty".into(),
            label: "Terminal".into(),
            options: Default::default(),
        },
    );

    let hidden_state = SessionState::Active {
        path: Vec::new(),
        sticky: false,
        cheatsheet_visible: false,
        last_error: None,
        context_label: None,
    };
    let vm_hidden = build_hud_view_model(&hidden_state, &cfg, Some(&last_rep));
    assert_eq!(vm_hidden.mode, HudMode::Hidden);
    assert!(!vm_hidden.visible);
    assert_eq!(vm_hidden.title, "Pressflow");
    assert_eq!(vm_hidden.prompt_hint, "Press ? for cheatsheet");
    assert_eq!(vm_hidden.repeat_hint, "t — Terminal");

    cfg.behavior.cheatsheet_idle_mode = CheatsheetIdleMode::Indicator;
    let vm_ind = build_hud_view_model(&hidden_state, &cfg, None);
    assert_eq!(vm_ind.mode, HudMode::Indicator);
    assert!(vm_ind.visible);
    assert!(vm_ind.compact_indicator);

    let sheet_state = SessionState::Active {
        path: Vec::new(),
        sticky: true,
        cheatsheet_visible: true,
        last_error: None,
        context_label: Some("Window".into()),
    };
    let vm_sheet = build_hud_view_model(&sheet_state, &cfg, None);
    assert_eq!(vm_sheet.mode, HudMode::Cheatsheet);
    assert!(vm_sheet.visible);
    assert!(!vm_sheet.compact_indicator);
    assert!(vm_sheet.is_sticky);
    assert_eq!(vm_sheet.title, "Window");
    assert!(vm_sheet.prompt_hint.is_empty());
    assert_eq!(vm_sheet.items.len(), 2);
    let group = vm_sheet.items.iter().find(|i| i.is_group).unwrap();
    assert_eq!(group.label, "Window");
    assert_eq!(group.desc, "1 items");
    let action = vm_sheet.items.iter().find(|i| !i.is_group).unwrap();
    assert_eq!(action.label, "Terminal");
    assert_eq!(action.desc, "cmd:alacritty");
}

#[test]
fn confirm_input_and_repeat_view_models() {
    let cfg = sample_config();
    let action = ActionNode {
        command: "cmd:rm {input:File}".into(),
        label: "Delete".into(),
        options: Default::default(),
    };

    let confirm_with_input = SessionState::Confirm {
        path: vec![KeyBinding::char('w')],
        action: action.clone(),
        input: Some("a.txt".into()),
    };
    let vm_c1 = build_hud_view_model(&confirm_with_input, &cfg, None);
    assert_eq!(vm_c1.mode, HudMode::Confirm);
    assert!(vm_c1.is_confirm_mode);
    assert_eq!(vm_c1.confirm_command, "cmd:rm a.txt");

    let confirm_no_input = SessionState::Confirm {
        path: Vec::new(),
        action: action.clone(),
        input: None,
    };
    let vm_c2 = build_hud_view_model(&confirm_no_input, &cfg, None);
    assert_eq!(vm_c2.confirm_command, "cmd:rm {input:File}");

    let input_state = SessionState::Input {
        path: Vec::new(),
        action: action.clone(),
        prompt: "File".into(),
    };
    let vm_i = build_hud_view_model(&input_state, &cfg, None);
    assert_eq!(vm_i.mode, HudMode::Input);
    assert!(vm_i.is_input_mode);
    assert_eq!(vm_i.input_prompt, "File");
    assert_eq!(vm_i.prompt_hint, "Enter to submit, Esc to cancel");

    let repeat_state = SessionState::Repeat {
        path: Vec::new(),
        binding: KeyBinding::char('v'),
        action,
    };
    let vm_r = build_hud_view_model(&repeat_state, &cfg, None);
    assert_eq!(vm_r.mode, HudMode::Indicator);
    assert!(vm_r.is_repeat_mode);
    assert!(vm_r.compact_indicator);
    assert_eq!(vm_r.compact_keys, "v");
    assert_eq!(vm_r.compact_label, "Delete");
    assert_eq!(vm_r.repeat_hint, "v — repeat, Esc to exit");
}

#[test]
fn interpolate_preview_edge_cases() {
    assert_eq!(
        interpolate_preview("echo {input:File", "a.txt"),
        "echo {input:File"
    );
    assert_eq!(interpolate_preview("echo {input:}", "a.txt"), "echo a.txt");
}
