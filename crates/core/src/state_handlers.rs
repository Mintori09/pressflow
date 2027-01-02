use config::key_binding::{KeyBinding, KeyCode};
use config::model::{ActionNode, ChordNode, Config};

use crate::backend::{InputEvent, KeyboardMode};
use crate::state::{SessionState, StateEffect, StateMachine};
#[path = "state_lookup.rs"]
mod lookup;
pub(crate) use lookup::{
    default_cheatsheet_visible, extract_input_prompt, maybe_schedule_cheatsheet_timer,
    resolve_chord_map, resolve_group_label, watchdog_duration,
};

fn is_open_preferences_shortcut(binding: &KeyBinding) -> bool {
    binding.code == KeyCode::Char(',')
        && binding.modifiers.ctrl
        && !binding.modifiers.alt
        && !binding.modifiers.super_key
        && !binding.modifiers.shift
}

impl StateMachine {
    pub(crate) fn on_input_event(
        &mut self,
        event: InputEvent,
        config: &Config,
    ) -> Vec<StateEffect> {
        match event {
            InputEvent::SurfaceClosed => self.close(),
            InputEvent::KeyPress {
                binding, is_repeat, ..
            } => self.on_key_press(binding, is_repeat, config),
            InputEvent::KeyRelease { .. } | InputEvent::Resized { .. } => Vec::new(),
        }
    }

    fn on_key_press(
        &mut self,
        binding: KeyBinding,
        is_repeat: bool,
        config: &Config,
    ) -> Vec<StateEffect> {
        if matches!(self.state, SessionState::Idle | SessionState::Input { .. }) {
            return Vec::new();
        }
        if is_repeat
            && config.behavior.key_repeat_suppression
            && matches!(
                self.state,
                SessionState::Active { .. } | SessionState::Confirm { .. }
            )
        {
            return Vec::new();
        }
        let has_explicit_binding = match &self.state {
            SessionState::Active { path, .. } => {
                resolve_chord_map(&config.keys, path).is_some_and(|map| map.contains_key(&binding))
            }
            _ => false,
        };
        if is_open_preferences_shortcut(&binding) && !has_explicit_binding {
            let mut effects = self.close();
            effects.push(StateEffect::OpenPreferences);
            return effects;
        }

        match self.state.clone() {
            SessionState::Idle | SessionState::Input { .. } => unreachable!(),
            SessionState::Active {
                path,
                sticky,
                cheatsheet_visible,
                ..
            } => self.on_active_key_press(
                path,
                sticky,
                cheatsheet_visible,
                binding,
                is_repeat,
                config,
            ),
            SessionState::Confirm {
                path,
                action,
                input,
            } => self.on_confirm_key_press(path, action, input, binding, is_repeat, config),
            SessionState::Repeat {
                path,
                binding: repeat_binding,
                action,
            } => self.on_repeat_key_press(path, repeat_binding, action, binding, is_repeat, config),
        }
    }

    fn on_active_key_press(
        &mut self,
        path: Vec<KeyBinding>,
        sticky: bool,
        cheatsheet_visible: bool,
        binding: KeyBinding,
        is_repeat: bool,
        config: &Config,
    ) -> Vec<StateEffect> {
        if is_repeat && config.behavior.key_repeat_suppression {
            return Vec::new();
        }

        let matched = resolve_chord_map(&config.keys, &path)
            .and_then(|m| m.get(&binding))
            .cloned();
        if let Some(node) = matched {
            return self.handle_matched_node(
                path,
                sticky,
                cheatsheet_visible,
                binding,
                node,
                config,
            );
        }

        self.handle_unmatched_key(path, sticky, cheatsheet_visible, binding, config)
    }

    fn handle_matched_node(
        &mut self,
        mut path: Vec<KeyBinding>,
        sticky: bool,
        cheatsheet_visible: bool,
        binding: KeyBinding,
        node: ChordNode,
        config: &Config,
    ) -> Vec<StateEffect> {
        match node {
            ChordNode::Group(group) => {
                path.push(binding);
                self.state = SessionState::Active {
                    path,
                    sticky,
                    cheatsheet_visible,
                    last_error: None,
                    context_label: Some(group.label),
                };
                vec![
                    StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                    StateEffect::RenderHud,
                ]
            }
            ChordNode::Action(action) => self.handle_action_node(path, binding, action, config),
        }
    }

    fn handle_action_node(
        &mut self,
        path: Vec<KeyBinding>,
        binding: KeyBinding,
        action: ActionNode,
        config: &Config,
    ) -> Vec<StateEffect> {
        if action.has_input() {
            let prompt = extract_input_prompt(&action.command);
            self.state = SessionState::Input {
                path,
                action,
                prompt,
            };
            return vec![
                StateEffect::CancelCheatsheetTimer,
                StateEffect::CancelWatchdogTimer,
                StateEffect::RenderHud,
            ];
        }
        if action.options.ask {
            self.state = SessionState::Confirm {
                path,
                action,
                input: None,
            };
            return vec![
                StateEffect::CancelCheatsheetTimer,
                StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                StateEffect::RenderHud,
            ];
        }
        self.finish_action(path, Some(binding), action, None, config)
    }

    fn handle_unmatched_key(
        &mut self,
        mut path: Vec<KeyBinding>,
        sticky: bool,
        cheatsheet_visible: bool,
        binding: KeyBinding,
        config: &Config,
    ) -> Vec<StateEffect> {
        if matches!(binding.code, KeyCode::Escape | KeyCode::Backspace)
            && binding.modifiers.is_empty()
        {
            if path.pop().is_some() {
                self.set_active_state(path, sticky, cheatsheet_visible, None, config);
                return vec![
                    StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                    StateEffect::RenderHud,
                ];
            }
            return self.close();
        }

        if binding.code == KeyCode::Char('?') && !binding.modifiers.has_non_shift() {
            if cheatsheet_visible {
                return Vec::new();
            }
            self.set_active_state(path, sticky, true, None, config);
            return vec![
                StateEffect::CancelCheatsheetTimer,
                StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                StateEffect::RenderHud,
            ];
        }

        let err = format!("No binding for {binding}");
        self.set_active_state(path, sticky, cheatsheet_visible, Some(err), config);
        vec![
            StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
            StateEffect::RenderHud,
        ]
    }

    fn on_confirm_key_press(
        &mut self,
        path: Vec<KeyBinding>,
        action: ActionNode,
        input: Option<String>,
        binding: KeyBinding,
        is_repeat: bool,
        config: &Config,
    ) -> Vec<StateEffect> {
        if is_repeat && config.behavior.key_repeat_suppression {
            return Vec::new();
        }
        let no_modifiers = binding.modifiers.is_empty();
        let allow_shift_only = !binding.modifiers.has_non_shift();

        match binding.code {
            KeyCode::Enter if no_modifiers => self.finish_action(path, None, action, input, config),
            KeyCode::Char('y' | 'Y') if allow_shift_only => {
                self.finish_action(path, None, action, input, config)
            }
            KeyCode::Escape if no_modifiers => {
                self.set_active_state(
                    path,
                    !config.behavior.auto_close,
                    default_cheatsheet_visible(config),
                    None,
                    config,
                );
                let mut effects = vec![
                    StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                    StateEffect::RenderHud,
                ];
                maybe_schedule_cheatsheet_timer(&mut effects, config);
                effects
            }
            KeyCode::Char('n' | 'N') if allow_shift_only => {
                self.set_active_state(
                    path,
                    !config.behavior.auto_close,
                    default_cheatsheet_visible(config),
                    None,
                    config,
                );
                let mut effects = vec![
                    StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                    StateEffect::RenderHud,
                ];
                maybe_schedule_cheatsheet_timer(&mut effects, config);
                effects
            }
            _ => Vec::new(),
        }
    }

    fn on_repeat_key_press(
        &mut self,
        path: Vec<KeyBinding>,
        repeat_binding: KeyBinding,
        action: ActionNode,
        binding: KeyBinding,
        is_repeat: bool,
        config: &Config,
    ) -> Vec<StateEffect> {
        if binding == repeat_binding {
            return vec![
                StateEffect::ExecuteAction {
                    action,
                    input: None,
                },
                StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
            ];
        }
        if binding.code == KeyCode::Escape && binding.modifiers.is_empty() {
            if !config.behavior.auto_close {
                self.set_active_state(path, true, default_cheatsheet_visible(config), None, config);
                let mut effects = vec![
                    StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                    StateEffect::RenderHud,
                ];
                maybe_schedule_cheatsheet_timer(&mut effects, config);
                return effects;
            }
            return self.close();
        }

        if is_repeat && config.behavior.key_repeat_suppression {
            return Vec::new();
        }

        self.set_active_state(
            path,
            !config.behavior.auto_close,
            default_cheatsheet_visible(config),
            None,
            config,
        );
        self.on_key_press(binding, is_repeat, config)
    }

    pub(crate) fn set_active_state(
        &mut self,
        path: Vec<KeyBinding>,
        sticky: bool,
        cheatsheet_visible: bool,
        last_error: Option<String>,
        config: &Config,
    ) {
        let context_label = resolve_group_label(&config.keys, &path);
        self.state = SessionState::Active {
            path,
            sticky,
            cheatsheet_visible,
            last_error,
            context_label,
        };
    }

    pub(crate) fn finish_action(
        &mut self,
        path: Vec<KeyBinding>,
        binding: Option<KeyBinding>,
        action: ActionNode,
        input: Option<String>,
        config: &Config,
    ) -> Vec<StateEffect> {
        let mut effects = vec![StateEffect::ExecuteAction {
            action: action.clone(),
            input,
        }];

        if action.options.repeatable
            && let Some(binding) = binding
        {
            self.state = SessionState::Repeat {
                path,
                binding,
                action,
            };
            effects.push(StateEffect::CancelCheatsheetTimer);
            effects.push(StateEffect::ScheduleWatchdogTimer(watchdog_duration(
                config,
            )));
            effects.push(StateEffect::RenderHud);
            return effects;
        }

        if config.behavior.auto_close {
            self.state = SessionState::Idle;
            effects.push(StateEffect::CancelCheatsheetTimer);
            effects.push(StateEffect::CancelWatchdogTimer);
            effects.push(StateEffect::SetKeyboardMode(KeyboardMode::None));
            effects.push(StateEffect::HideHud);
        } else {
            self.set_active_state(path, true, default_cheatsheet_visible(config), None, config);
            effects.push(StateEffect::ScheduleWatchdogTimer(watchdog_duration(
                config,
            )));
            maybe_schedule_cheatsheet_timer(&mut effects, config);
            effects.push(StateEffect::RenderHud);
        }

        effects
    }
}
