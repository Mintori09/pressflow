use config::model::ActionNode;
use pressflow_core::{ExecutionError, ExecutionOutcome};

use crate::ExecutorConfig;

pub fn dispatch(
    _config: &ExecutorConfig,
    action: &ActionNode,
) -> Result<ExecutionOutcome, ExecutionError> {
    let command = action.command.trim();
    if command.is_empty() {
        return Err(ExecutionError::Unsupported("empty action command".into()));
    }

    Err(ExecutionError::Unsupported(format!(
        "action execution not yet implemented for: {command}"
    )))
}
