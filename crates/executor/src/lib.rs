pub mod actions;
pub mod dynamic;
mod evdev;
pub mod focus;
pub mod handoff;
pub mod input_sim;
pub mod notice;
pub mod spawner;
pub mod target;
pub mod terminal;
pub mod wm_actions;
pub mod wm_adapter;
pub mod wm_hyprland;
pub mod wm_kwin;
pub mod wm_niri;
pub mod wm_sway;

use config::model::{ActionNode, BehaviorConfig};
use pressflow_core::{ActionExecutor, ExecutionError, ExecutionOutcome};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutorConfig {
    pub default_terminal: String,
    pub allow_external_url_triggers: bool,
}

impl From<&BehaviorConfig> for ExecutorConfig {
    fn from(behavior: &BehaviorConfig) -> Self {
        Self {
            default_terminal: behavior.default_terminal.clone(),
            allow_external_url_triggers: behavior.allow_external_url_triggers,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PressflowExecutor {
    config: ExecutorConfig,
}

impl PressflowExecutor {
    #[must_use]
    pub fn new(config: ExecutorConfig) -> Self {
        Self { config }
    }

    #[must_use]
    pub fn config(&self) -> &ExecutorConfig {
        &self.config
    }

    pub fn update_config(&mut self, config: ExecutorConfig) {
        self.config = config;
    }

    pub fn execute_with_input(
        &mut self,
        action: &ActionNode,
        input: Option<&str>,
    ) -> Result<ExecutionOutcome, ExecutionError> {
        actions::dispatch_with_input(&self.config, action, input)
    }
}

impl ActionExecutor for PressflowExecutor {
    type Action = ActionNode;

    fn execute(&mut self, action: &Self::Action) -> Result<ExecutionOutcome, ExecutionError> {
        self.execute_with_input(action, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::model::ActionOptions;

    #[test]
    fn executor_rejects_empty_command() {
        let mut executor = PressflowExecutor::new(ExecutorConfig {
            default_terminal: "kitty".into(),
            allow_external_url_triggers: false,
        });
        let action = ActionNode {
            command: "   ".into(),
            label: "Empty".into(),
            options: ActionOptions::default(),
        };

        let result = executor.execute(&action);
        assert!(matches!(result, Err(ExecutionError::Unsupported(_))));
    }

    #[test]
    fn executor_updates_config() {
        let mut executor = PressflowExecutor::new(ExecutorConfig {
            default_terminal: "kitty".into(),
            allow_external_url_triggers: false,
        });
        let updated = ExecutorConfig {
            default_terminal: "alacritty".into(),
            allow_external_url_triggers: true,
        };
        executor.update_config(updated.clone());
        assert_eq!(executor.config(), &updated);
    }

    #[test]
    fn executor_executes_prefixed_command() {
        let mut executor = PressflowExecutor::new(ExecutorConfig {
            default_terminal: "kitty".into(),
            allow_external_url_triggers: false,
        });
        let action = ActionNode {
            command: "cmd:true".into(),
            label: "Noop".into(),
            options: ActionOptions::default(),
        };
        assert_eq!(
            executor.execute(&action).unwrap(),
            ExecutionOutcome::Executed
        );
    }
}
