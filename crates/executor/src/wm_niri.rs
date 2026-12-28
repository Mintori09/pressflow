use std::process::Command;

use config::action::WmAction;
use pressflow_core::ExecutionError;

use crate::{
    spawner,
    wm_adapter::{WmAdapter, WmBackendKind},
};

const NIRI_BIN: &str = "niri";

pub fn build_niri_args(action: WmAction) -> Result<Vec<String>, ExecutionError> {
    let args: Vec<String> = match action {
        WmAction::FocusLeft => vec!["msg".into(), "action".into(), "focus-column-left".into()],
        WmAction::FocusRight => vec!["msg".into(), "action".into(), "focus-column-right".into()],
        WmAction::FocusUp => vec!["msg".into(), "action".into(), "focus-window-up".into()],
        WmAction::FocusDown => vec!["msg".into(), "action".into(), "focus-window-down".into()],
        WmAction::MoveLeft => vec!["msg".into(), "action".into(), "move-column-left".into()],
        WmAction::MoveRight => vec!["msg".into(), "action".into(), "move-column-right".into()],
        WmAction::MoveUp => vec!["msg".into(), "action".into(), "move-window-up".into()],
        WmAction::MoveDown => vec!["msg".into(), "action".into(), "move-window-down".into()],
        WmAction::ResizeGrowWidth => vec![
            "msg".into(),
            "action".into(),
            "set-column-width".into(),
            "+10%".into(),
        ],
        WmAction::ResizeShrinkWidth => vec![
            "msg".into(),
            "action".into(),
            "set-column-width".into(),
            "--".into(),
            "-10%".into(),
        ],
        WmAction::ResizeGrowHeight => vec![
            "msg".into(),
            "action".into(),
            "set-window-height".into(),
            "+10%".into(),
        ],
        WmAction::ResizeShrinkHeight => vec![
            "msg".into(),
            "action".into(),
            "set-window-height".into(),
            "--".into(),
            "-10%".into(),
        ],
        WmAction::ToggleFloating => {
            vec![
                "msg".into(),
                "action".into(),
                "toggle-window-floating".into(),
            ]
        }
        WmAction::ToggleFullscreen => {
            vec!["msg".into(), "action".into(), "fullscreen-window".into()]
        }
        WmAction::SwitchNextDesktop => {
            vec!["msg".into(), "action".into(), "focus-workspace-down".into()]
        }
        WmAction::SwitchPrevDesktop => {
            vec!["msg".into(), "action".into(), "focus-workspace-up".into()]
        }
        WmAction::SwitchLastDesktop => vec![
            "msg".into(),
            "action".into(),
            "focus-workspace-previous".into(),
        ],
        WmAction::SwitchToDesktop(n) => vec![
            "msg".into(),
            "action".into(),
            "focus-workspace".into(),
            n.to_string(),
        ],
        WmAction::MoveNextDesktop => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-workspace-down".into(),
        ],
        WmAction::MovePrevDesktop => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-workspace-up".into(),
        ],
        WmAction::MoveLastDesktop => {
            return Err(ExecutionError::Unsupported(
                "move_last_desktop is not supported by niri IPC".into(),
            ));
        }
        WmAction::MoveToDesktop(n) => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-workspace".into(),
            n.to_string(),
        ],
        WmAction::MoveNextDesktopSilent => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-workspace-down".into(),
            "--focus".into(),
            "false".into(),
        ],
        WmAction::MovePrevDesktopSilent => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-workspace-up".into(),
            "--focus".into(),
            "false".into(),
        ],
        WmAction::MoveToDesktopSilent(n) => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-workspace".into(),
            "--focus".into(),
            "false".into(),
            n.to_string(),
        ],
        WmAction::MoveNextMonitor => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-monitor-next".into(),
        ],
        WmAction::MovePrevMonitor => vec![
            "msg".into(),
            "action".into(),
            "move-window-to-monitor-previous".into(),
        ],
    };
    Ok(args)
}

#[derive(Debug, Default)]
pub struct NiriAdapter;

impl NiriAdapter {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl WmAdapter for NiriAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Niri
    }

    fn execute(&self, action: WmAction) -> Result<(), ExecutionError> {
        let args = build_niri_args(action)?;
        if !spawner::is_executable_in_path(NIRI_BIN) {
            return Err(ExecutionError::CommandFailed(
                "niri not found in PATH".into(),
            ));
        }
        let output = Command::new(NIRI_BIN)
            .args(&args)
            .output()
            .map_err(|err| ExecutionError::CommandFailed(format!("niri failed: {err}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ExecutionError::CommandFailed(format!(
                "niri exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_niri_args_covers_all_27_actions() {
        let cases: Vec<(WmAction, &[&str])> = vec![
            (WmAction::FocusLeft, &["msg", "action", "focus-column-left"]),
            (
                WmAction::FocusRight,
                &["msg", "action", "focus-column-right"],
            ),
            (WmAction::FocusUp, &["msg", "action", "focus-window-up"]),
            (WmAction::FocusDown, &["msg", "action", "focus-window-down"]),
            (WmAction::MoveLeft, &["msg", "action", "move-column-left"]),
            (WmAction::MoveRight, &["msg", "action", "move-column-right"]),
            (WmAction::MoveUp, &["msg", "action", "move-window-up"]),
            (WmAction::MoveDown, &["msg", "action", "move-window-down"]),
            (
                WmAction::ResizeGrowWidth,
                &["msg", "action", "set-column-width", "+10%"],
            ),
            (
                WmAction::ResizeShrinkWidth,
                &["msg", "action", "set-column-width", "--", "-10%"],
            ),
            (
                WmAction::ResizeGrowHeight,
                &["msg", "action", "set-window-height", "+10%"],
            ),
            (
                WmAction::ResizeShrinkHeight,
                &["msg", "action", "set-window-height", "--", "-10%"],
            ),
            (
                WmAction::ToggleFloating,
                &["msg", "action", "toggle-window-floating"],
            ),
            (
                WmAction::ToggleFullscreen,
                &["msg", "action", "fullscreen-window"],
            ),
            (
                WmAction::SwitchNextDesktop,
                &["msg", "action", "focus-workspace-down"],
            ),
            (
                WmAction::SwitchPrevDesktop,
                &["msg", "action", "focus-workspace-up"],
            ),
            (
                WmAction::SwitchLastDesktop,
                &["msg", "action", "focus-workspace-previous"],
            ),
            (
                WmAction::SwitchToDesktop(2),
                &["msg", "action", "focus-workspace", "2"],
            ),
            (
                WmAction::MoveNextDesktop,
                &["msg", "action", "move-window-to-workspace-down"],
            ),
            (
                WmAction::MovePrevDesktop,
                &["msg", "action", "move-window-to-workspace-up"],
            ),
            (
                WmAction::MoveToDesktop(3),
                &["msg", "action", "move-window-to-workspace", "3"],
            ),
            (
                WmAction::MoveNextDesktopSilent,
                &[
                    "msg",
                    "action",
                    "move-window-to-workspace-down",
                    "--focus",
                    "false",
                ],
            ),
            (
                WmAction::MovePrevDesktopSilent,
                &[
                    "msg",
                    "action",
                    "move-window-to-workspace-up",
                    "--focus",
                    "false",
                ],
            ),
            (
                WmAction::MoveToDesktopSilent(4),
                &[
                    "msg",
                    "action",
                    "move-window-to-workspace",
                    "--focus",
                    "false",
                    "4",
                ],
            ),
            (
                WmAction::MoveNextMonitor,
                &["msg", "action", "move-window-to-monitor-next"],
            ),
            (
                WmAction::MovePrevMonitor,
                &["msg", "action", "move-window-to-monitor-previous"],
            ),
        ];

        for (action, expected) in cases {
            assert_eq!(build_niri_args(action).unwrap(), expected, "for {action:?}");
        }

        assert!(matches!(
            build_niri_args(WmAction::MoveLastDesktop),
            Err(ExecutionError::Unsupported(_))
        ));
    }
}
