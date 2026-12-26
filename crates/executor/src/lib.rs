pub mod actions;
pub mod dynamic;
pub mod focus;
pub mod handoff;
pub mod input_sim;
pub mod notice;
pub mod spawner;
pub mod target;
pub mod terminal;
pub mod wm_actions;
pub mod wm_adapter;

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
}

impl ActionExecutor for PressflowExecutor {
    type Action = ActionNode;

    fn execute(&mut self, action: &Self::Action) -> Result<ExecutionOutcome, ExecutionError> {
        actions::dispatch(&self.config, action)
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
}
