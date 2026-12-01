#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SessionState {
    #[default]
    Idle,
    Active {
        path: Vec<String>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct StateMachine {
    state: SessionState,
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
        matches!(self.state, SessionState::Active { .. })
    }

    pub fn open(&mut self) {
        self.state = SessionState::Active { path: Vec::new() };
    }

    pub fn close(&mut self) {
        self.state = SessionState::Idle;
    }

    pub fn push_group(&mut self, key: impl Into<String>) {
        match &mut self.state {
            SessionState::Idle => {
                self.state = SessionState::Active {
                    path: vec![key.into()],
                };
            }
            SessionState::Active { path } => {
                path.push(key.into());
            }
        }
    }

    #[must_use]
    pub fn current_path(&self) -> &[String] {
        match &self.state {
            SessionState::Idle => &[],
            SessionState::Active { path } => path.as_slice(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine_transitions() {
        let mut sm = StateMachine::new();
        assert!(!sm.is_active());
        assert!(sm.current_path().is_empty());

        sm.open();
        assert!(sm.is_active());

        sm.push_group("w");
        sm.push_group("s");
        assert_eq!(sm.current_path(), &["w", "s"]);

        sm.close();
        assert!(!sm.is_active());
        assert!(sm.current_path().is_empty());
    }
}
