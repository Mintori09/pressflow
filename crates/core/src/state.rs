use std::time::Duration;

use config::key_binding::KeyBinding;
use config::model::{ActionNode, Config};

use crate::backend::{InputEvent, KeyboardMode};

#[path = "state_handlers.rs"]
mod handlers;
pub(crate) use handlers::resolve_chord_map;
use handlers::{
    default_cheatsheet_visible, maybe_schedule_cheatsheet_timer, resolve_group_label,
    watchdog_duration,
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SessionState {
    #[default]
    Idle,
    Active {
        path: Vec<KeyBinding>,
        sticky: bool,
        cheatsheet_visible: bool,
        last_error: Option<String>,
        context_label: Option<String>,
    },
    Confirm {
        path: Vec<KeyBinding>,
        action: ActionNode,
        input: Option<String>,
    },
    Input {
        path: Vec<KeyBinding>,
        action: ActionNode,
        prompt: String,
    },
    Repeat {
        path: Vec<KeyBinding>,
        binding: KeyBinding,
        action: ActionNode,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateEffect {
    RenderHud,
    HideHud,
    ExecuteAction {
        action: ActionNode,
        input: Option<String>,
    },
    ScheduleCheatsheetTimer(Duration),
    CancelCheatsheetTimer,
    ScheduleWatchdogTimer(Duration),
    CancelWatchdogTimer,
    SetKeyboardMode(KeyboardMode),
    OpenPreferences,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateEvent {
    Open,
    OpenAt(Vec<KeyBinding>),
    Close,
    Toggle,
    Input(InputEvent),
    InputSubmitted(String),
    InputCancelled,
    CheatsheetTimeout,
    WatchdogTimeout,
}

#[derive(Debug, Clone, Default)]
pub struct StateMachine {
    pub(crate) state: SessionState,
}

impl StateMachine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &SessionState {
        &self.state
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        !matches!(self.state, SessionState::Idle)
    }

    #[must_use]
    pub fn current_path(&self) -> &[KeyBinding] {
        match &self.state {
            SessionState::Idle => &[],
            SessionState::Active { path, .. }
            | SessionState::Confirm { path, .. }
            | SessionState::Input { path, .. }
            | SessionState::Repeat { path, .. } => path.as_slice(),
        }
    }

    pub fn handle(&mut self, event: StateEvent, config: &Config) -> Vec<StateEffect> {
        match event {
            StateEvent::Open => self.open_at(Vec::new(), config),
            StateEvent::OpenAt(path) => self.open_at(path, config),
            StateEvent::Close => self.close(),
            StateEvent::Toggle => {
                if self.is_active() {
                    self.close()
                } else {
                    self.open_at(Vec::new(), config)
                }
            }
            StateEvent::CheatsheetTimeout => self.on_cheatsheet_timeout(),
            StateEvent::WatchdogTimeout => self.close(),
            StateEvent::InputSubmitted(text) => self.on_input_submitted(text, config),
            StateEvent::InputCancelled => self.on_input_cancelled(config),
            StateEvent::Input(input_event) => self.on_input_event(input_event, config),
        }
    }

    fn open_at(&mut self, path: Vec<KeyBinding>, config: &Config) -> Vec<StateEffect> {
        if resolve_chord_map(&config.keys, &path).is_none() {
            return Vec::new();
        }

        let behavior = &config.behavior;
        let cheatsheet_visible = default_cheatsheet_visible(config);
        let context_label = resolve_group_label(&config.keys, &path);

        self.state = SessionState::Active {
            path,
            sticky: !behavior.auto_close,
            cheatsheet_visible,
            last_error: None,
            context_label,
        };

        let mut effects = vec![
            StateEffect::SetKeyboardMode(KeyboardMode::Exclusive),
            StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
            StateEffect::RenderHud,
        ];
        maybe_schedule_cheatsheet_timer(&mut effects, config);
        effects
    }

    pub(crate) fn close(&mut self) -> Vec<StateEffect> {
        if matches!(self.state, SessionState::Idle) {
            return Vec::new();
        }
        self.state = SessionState::Idle;
        vec![
            StateEffect::CancelCheatsheetTimer,
            StateEffect::CancelWatchdogTimer,
            StateEffect::SetKeyboardMode(KeyboardMode::None),
            StateEffect::HideHud,
        ]
    }

    fn on_cheatsheet_timeout(&mut self) -> Vec<StateEffect> {
        if let SessionState::Active {
            cheatsheet_visible, ..
        } = &mut self.state
            && !*cheatsheet_visible
        {
            *cheatsheet_visible = true;
            return vec![StateEffect::RenderHud];
        }
        Vec::new()
    }

    fn on_input_cancelled(&mut self, config: &Config) -> Vec<StateEffect> {
        if let SessionState::Input { path, .. } = &self.state {
            let path = path.clone();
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
            return effects;
        }
        Vec::new()
    }

    fn on_input_submitted(&mut self, text: String, config: &Config) -> Vec<StateEffect> {
        if !matches!(self.state, SessionState::Input { .. }) {
            return Vec::new();
        }
        let SessionState::Input { path, action, .. } = self.state.clone() else {
            unreachable!()
        };

        if action.options.ask {
            self.state = SessionState::Confirm {
                path,
                action,
                input: Some(text),
            };
            let mut effects = vec![
                StateEffect::ScheduleWatchdogTimer(watchdog_duration(config)),
                StateEffect::RenderHud,
            ];
            maybe_schedule_cheatsheet_timer(&mut effects, config);
            return effects;
        }

        self.finish_action(path, None, action, Some(text), config)
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "state_edge_tests.rs"]
mod edge_tests;
