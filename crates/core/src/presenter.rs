use config::key_binding::KeyBinding;
use config::model::{ActionNode, CheatsheetIdleMode, ChordNode, Config};
use thiserror::Error;

use crate::state::{SessionState, resolve_chord_map};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HudMode {
    #[default]
    Hidden,
    Indicator,
    Cheatsheet,
    Confirm,
    Input,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudItem {
    pub key: String,
    pub label: String,
    pub desc: String,
    pub icon: Option<String>,
    pub is_group: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HudViewModel {
    pub mode: HudMode,
    pub title: String,
    pub breadcrumb: Vec<String>,
    pub items: Vec<HudItem>,
    pub visible: bool,
    pub prompt_hint: String,
    pub error_message: String,
    pub is_sticky: bool,
    pub is_repeat_mode: bool,
    pub repeat_hint: String,
    pub compact_indicator: bool,
    pub compact_keys: String,
    pub compact_label: String,
    pub is_confirm_mode: bool,
    pub confirm_label: String,
    pub confirm_command: String,
    pub is_input_mode: bool,
    pub input_prompt: String,
    pub input_value: String,
}

#[derive(Debug, Error)]
pub enum PresenterError {
    #[error("failed to render HUD: {0}")]
    RenderFailed(String),
}

pub trait HudPresenter {
    fn show(&mut self, model: &HudViewModel) -> Result<(), PresenterError>;
    fn update(&mut self, model: &HudViewModel) -> Result<(), PresenterError>;
    fn hide(&mut self) -> Result<(), PresenterError>;
    fn is_visible(&self) -> bool;
}

#[must_use]
pub fn build_hud_view_model(
    state: &SessionState,
    config: &Config,
    last_repeatable: Option<&(KeyBinding, ActionNode)>,
) -> HudViewModel {
    match state {
        SessionState::Idle => HudViewModel::default(),
        SessionState::Active {
            path,
            sticky,
            cheatsheet_visible,
            last_error,
            context_label,
        } => build_active_view_model(
            path,
            *sticky,
            *cheatsheet_visible,
            last_error.as_deref(),
            context_label.as_deref(),
            config,
            last_repeatable,
        ),
        SessionState::Confirm {
            path,
            action,
            input,
        } => build_confirm_view_model(path, action, input.as_deref()),
        SessionState::Input {
            path,
            action,
            prompt,
        } => build_input_view_model(path, action, prompt),
        SessionState::Repeat {
            path,
            binding,
            action,
        } => build_repeat_view_model(path, binding, action),
    }
}

fn build_active_view_model(
    path: &[KeyBinding],
    sticky: bool,
    cheatsheet_visible: bool,
    last_error: Option<&str>,
    context_label: Option<&str>,
    config: &Config,
    last_repeatable: Option<&(KeyBinding, ActionNode)>,
) -> HudViewModel {
    let breadcrumb: Vec<String> = path.iter().map(ToString::to_string).collect();
    let items = build_hud_items(config, path);
    let (mode, visible, compact_indicator) = if cheatsheet_visible {
        (HudMode::Cheatsheet, true, false)
    } else if config.behavior.cheatsheet_idle_mode == CheatsheetIdleMode::Indicator
        || last_error.is_some()
    {
        (HudMode::Indicator, true, true)
    } else {
        (HudMode::Hidden, false, false)
    };
    let compact_keys = breadcrumb.join(" ");
    let compact_label = context_label.unwrap_or_default().to_string();
    let title = if compact_label.is_empty() {
        "Pressflow".to_string()
    } else {
        compact_label.clone()
    };

    HudViewModel {
        mode,
        title,
        breadcrumb,
        items,
        visible,
        prompt_hint: if cheatsheet_visible {
            String::new()
        } else {
            "Press ? for cheatsheet".to_string()
        },
        error_message: last_error.unwrap_or_default().to_string(),
        is_sticky: sticky,
        is_repeat_mode: false,
        repeat_hint: last_repeatable
            .map(|(k, a)| format!("{k} — {}", a.label))
            .unwrap_or_default(),
        compact_indicator,
        compact_keys,
        compact_label,
        ..Default::default()
    }
}

fn build_hud_items(config: &Config, path: &[KeyBinding]) -> Vec<HudItem> {
    resolve_chord_map(&config.keys, path)
        .map(|map| {
            map.iter()
                .map(|(key, node)| match node {
                    ChordNode::Group(group) => HudItem {
                        key: key.to_string(),
                        label: group.label.clone(),
                        desc: format!("{} items", group.children.len()),
                        icon: None,
                        is_group: true,
                        active: false,
                    },
                    ChordNode::Action(action) => HudItem {
                        key: key.to_string(),
                        label: action.label.clone(),
                        desc: action.command.clone(),
                        icon: None,
                        is_group: false,
                        active: false,
                    },
                })
                .collect()
        })
        .unwrap_or_default()
}

fn build_confirm_view_model(
    path: &[KeyBinding],
    action: &ActionNode,
    input: Option<&str>,
) -> HudViewModel {
    let confirm_command = match input {
        Some(text) => interpolate_preview(&action.command, text),
        None => action.command.clone(),
    };
    HudViewModel {
        mode: HudMode::Confirm,
        title: action.label.clone(),
        breadcrumb: path.iter().map(ToString::to_string).collect(),
        visible: true,
        is_confirm_mode: true,
        confirm_label: action.label.clone(),
        confirm_command,
        prompt_hint: "y / Enter to confirm, n / Esc to cancel".to_string(),
        ..Default::default()
    }
}

fn build_input_view_model(
    path: &[KeyBinding],
    action: &ActionNode,
    prompt: &str,
) -> HudViewModel {
    HudViewModel {
        mode: HudMode::Input,
        title: action.label.clone(),
        breadcrumb: path.iter().map(ToString::to_string).collect(),
        visible: true,
        is_input_mode: true,
        input_prompt: prompt.to_string(),
        prompt_hint: "Enter to submit, Esc to cancel".to_string(),
        ..Default::default()
    }
}

fn build_repeat_view_model(
    path: &[KeyBinding],
    binding: &KeyBinding,
    action: &ActionNode,
) -> HudViewModel {
    HudViewModel {
        mode: HudMode::Indicator,
        title: action.label.clone(),
        breadcrumb: path.iter().map(ToString::to_string).collect(),
        visible: true,
        is_repeat_mode: true,
        repeat_hint: format!("{binding} — repeat, Esc to exit"),
        compact_indicator: true,
        compact_keys: binding.to_string(),
        compact_label: action.label.clone(),
        ..Default::default()
    }
}

fn interpolate_preview(command: &str, input: &str) -> String {
    let mut out = String::with_capacity(command.len() + input.len());
    let mut rest = command;

    while let Some(start) = rest.find("{input") {
        out.push_str(&rest[..start]);
        let after_prefix = &rest[start + "{input".len()..];

        if let Some(after_brace) = after_prefix.strip_prefix('}') {
            out.push_str(input);
            rest = after_brace;
        } else if let Some(after_colon) = after_prefix.strip_prefix(':')
            && let Some(end) = after_colon.find('}')
        {
            out.push_str(input);
            rest = &after_colon[end + 1..];
        } else {
            out.push_str("{input");
            rest = after_prefix;
        }
    }

    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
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
}
