use std::time::Duration;

use config::key_binding::KeyBinding;
use config::model::{ChordNode, Config, GroupNode};

use crate::state::StateEffect;

pub(crate) fn default_cheatsheet_visible(config: &Config) -> bool {
    !config.behavior.cheatsheet_hidden && config.behavior.cheatsheet_delay_ms == 0
}

pub(crate) fn maybe_schedule_cheatsheet_timer(effects: &mut Vec<StateEffect>, config: &Config) {
    if config.behavior.cheatsheet_delay_ms > 0 && !config.behavior.cheatsheet_hidden {
        effects.push(StateEffect::ScheduleCheatsheetTimer(Duration::from_millis(
            config.behavior.cheatsheet_delay_ms,
        )));
    } else {
        effects.push(StateEffect::CancelCheatsheetTimer);
    }
}

pub(crate) fn watchdog_duration(config: &Config) -> Duration {
    Duration::from_secs(config.behavior.watchdog_timeout_secs.max(1))
}

pub(crate) fn resolve_chord_map<'a>(
    root: &'a indexmap::IndexMap<KeyBinding, ChordNode>,
    path: &[KeyBinding],
) -> Option<&'a indexmap::IndexMap<KeyBinding, ChordNode>> {
    let mut current = root;
    for key in path {
        match current.get(key)? {
            ChordNode::Group(GroupNode { children, .. }) => current = children,
            ChordNode::Action(_) => return None,
        }
    }
    Some(current)
}

pub(crate) fn resolve_group_label(
    root: &indexmap::IndexMap<KeyBinding, ChordNode>,
    path: &[KeyBinding],
) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let mut current = root;
    let mut label = None;
    for key in path {
        match current.get(key)? {
            ChordNode::Group(group) => {
                label = Some(group.label.clone());
                current = &group.children;
            }
            ChordNode::Action(_) => return None,
        }
    }
    label
}

pub(crate) fn extract_input_prompt(command: &str) -> String {
    if let Some(start) = command.find("{input:") {
        let rest = &command[start + "{input:".len()..];
        if let Some(end) = rest.find('}') {
            let prompt = rest[..end].trim();
            if !prompt.is_empty() {
                return prompt.to_string();
            }
        }
    }
    "Input".to_string()
}
