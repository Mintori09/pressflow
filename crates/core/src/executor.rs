use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionOutcome {
    Executed,
    Submenu(String),
    Cancelled,
}

#[derive(Debug, Error)]
pub enum ExecutionError {
    #[error("command execution failed: {0}")]
    CommandFailed(String),
    #[error("input simulation failed: {0}")]
    InputFailed(String),
    #[error("unsupported action: {0}")]
    Unsupported(String),
}

pub trait ActionExecutor {
    type Action;

    fn execute(&mut self, action: &Self::Action) -> Result<ExecutionOutcome, ExecutionError>;
}
