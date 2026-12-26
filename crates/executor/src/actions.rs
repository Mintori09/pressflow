use config::model::ActionNode;
use pressflow_core::{ExecutionError, ExecutionOutcome};

use crate::{spawner, terminal, ExecutorConfig};

pub fn dispatch(
    config: &ExecutorConfig,
    action: &ActionNode,
) -> Result<ExecutionOutcome, ExecutionError> {
    let command = action.command.trim();
    if command.is_empty() {
        return Err(ExecutionError::Unsupported("empty action command".into()));
    }

    if action.options.terminal {
        terminal::spawn_in_terminal(&config.default_terminal, command)?;
    } else {
        spawner::spawn_shell(command)?;
    }

    Ok(ExecutionOutcome::Executed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::model::ActionOptions;

    #[test]
    fn dispatch_executes_shell_command() {
        let config = ExecutorConfig {
            default_terminal: "kitty".into(),
            allow_external_url_triggers: false,
        };
        let action = ActionNode {
            command: "true".into(),
            label: "Noop".into(),
            options: ActionOptions::default(),
        };

        assert_eq!(dispatch(&config, &action).unwrap(), ExecutionOutcome::Executed);
    }

    #[test]
    fn dispatch_terminal_fails_when_terminal_missing() {
        let config = ExecutorConfig {
            default_terminal: "pressflow-nonexistent-term-xyz".into(),
            allow_external_url_triggers: false,
        };
        let action = ActionNode {
            command: "echo hi".into(),
            label: "Term".into(),
            options: ActionOptions {
                terminal: true,
                ..ActionOptions::default()
            },
        };

        assert!(matches!(
            dispatch(&config, &action),
            Err(ExecutionError::CommandFailed(_))
        ));
    }
}
