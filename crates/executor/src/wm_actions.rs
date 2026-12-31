use config::action::WmAction;
use pressflow_core::ExecutionError;

use crate::{target, wm_adapter::WmAdapter};

pub fn dispatch(wm: &dyn WmAdapter, raw: &str, input: Option<&str>) -> Result<(), ExecutionError> {
    let resolved = match input {
        Some(value) => target::interpolate_plain(raw, value),
        None => raw.to_string(),
    };
    let action =
        WmAction::parse(&resolved).map_err(|err| ExecutionError::Unsupported(err.to_string()))?;
    wm.execute(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wm_adapter::MockWmAdapter;

    #[test]
    fn dispatch_executes_plain_and_parameterized_actions() {
        let mock = MockWmAdapter::new();
        dispatch(&mock, "toggle_floating", None).unwrap();
        dispatch(&mock, "switch_to_desktop:2", None).unwrap();
        dispatch(&mock, "switch_to_desktop:{input:Desktop}", Some("3")).unwrap();

        assert_eq!(
            mock.calls(),
            vec![
                WmAction::ToggleFloating,
                WmAction::SwitchToDesktop(2),
                WmAction::SwitchToDesktop(3),
            ]
        );
    }

    #[test]
    fn dispatch_rejects_invalid_action() {
        let mock = MockWmAdapter::new();
        let err = dispatch(&mock, "fly_away", None).unwrap_err();
        assert!(matches!(err, ExecutionError::Unsupported(_)));
        assert!(mock.calls().is_empty());
    }
}
