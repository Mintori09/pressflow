use std::process::Command;

use config::action::WmAction;
use pressflow_core::ExecutionError;

use crate::{
    spawner,
    wm_adapter::{WmAdapter, WmBackendKind},
};

const HYPRCTL_BIN: &str = "hyprctl";

#[must_use]
pub fn build_hyprctl_args(action: WmAction) -> Vec<String> {
    let args: Vec<&str> = match action {
        WmAction::FocusLeft => vec!["dispatch", "movefocus", "l"],
        WmAction::FocusRight => vec!["dispatch", "movefocus", "r"],
        WmAction::FocusUp => vec!["dispatch", "movefocus", "u"],
        WmAction::FocusDown => vec!["dispatch", "movefocus", "d"],
        WmAction::MoveLeft => vec!["dispatch", "movewindow", "l"],
        WmAction::MoveRight => vec!["dispatch", "movewindow", "r"],
        WmAction::MoveUp => vec!["dispatch", "movewindow", "u"],
        WmAction::MoveDown => vec!["dispatch", "movewindow", "d"],
        WmAction::ResizeGrowWidth => vec!["dispatch", "--", "resizeactive", "40", "0"],
        WmAction::ResizeShrinkWidth => vec!["dispatch", "--", "resizeactive", "-40", "0"],
        WmAction::ResizeGrowHeight => vec!["dispatch", "--", "resizeactive", "0", "40"],
        WmAction::ResizeShrinkHeight => vec!["dispatch", "--", "resizeactive", "0", "-40"],
        WmAction::ToggleFloating => vec!["dispatch", "togglefloating", "active"],
        WmAction::ToggleFullscreen => vec!["dispatch", "fullscreen", "0"],
        WmAction::SwitchNextDesktop => vec!["dispatch", "workspace", "r+1"],
        WmAction::SwitchPrevDesktop => vec!["dispatch", "workspace", "r-1"],
        WmAction::SwitchLastDesktop => vec!["dispatch", "workspace", "previous"],
        WmAction::SwitchToDesktop(n) => {
            return vec!["dispatch".into(), "workspace".into(), n.to_string()];
        }
        WmAction::MoveNextDesktop => vec!["dispatch", "movetoworkspace", "r+1"],
        WmAction::MovePrevDesktop => vec!["dispatch", "movetoworkspace", "r-1"],
        WmAction::MoveLastDesktop => vec!["dispatch", "movetoworkspace", "previous"],
        WmAction::MoveToDesktop(n) => {
            return vec!["dispatch".into(), "movetoworkspace".into(), n.to_string()];
        }
        WmAction::MoveNextDesktopSilent => vec!["dispatch", "movetoworkspacesilent", "r+1"],
        WmAction::MovePrevDesktopSilent => vec!["dispatch", "movetoworkspacesilent", "r-1"],
        WmAction::MoveToDesktopSilent(n) => {
            return vec![
                "dispatch".into(),
                "movetoworkspacesilent".into(),
                n.to_string(),
            ];
        }
        WmAction::MoveNextMonitor => vec!["dispatch", "movewindow", "mon:+1"],
        WmAction::MovePrevMonitor => vec!["dispatch", "movewindow", "mon:-1"],
    };
    args.into_iter().map(str::to_string).collect()
}

#[derive(Debug, Default)]
pub struct HyprlandAdapter;

impl HyprlandAdapter {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl WmAdapter for HyprlandAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Hyprland
    }

    fn execute(&self, action: WmAction) -> Result<(), ExecutionError> {
        if !spawner::is_executable_in_path(HYPRCTL_BIN) {
            return Err(ExecutionError::CommandFailed(
                "hyprctl not found in PATH".into(),
            ));
        }
        let args = build_hyprctl_args(action);
        let output = Command::new(HYPRCTL_BIN)
            .args(&args)
            .output()
            .map_err(|err| ExecutionError::CommandFailed(format!("hyprctl failed: {err}")))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(ExecutionError::CommandFailed(format!(
                "hyprctl exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }
        let trimmed = stdout.trim();
        if !trimmed.is_empty() && trimmed != "ok" {
            return Err(ExecutionError::CommandFailed(format!(
                "hyprctl error: {trimmed}"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_hyprctl_args_covers_all_27_actions() {
        let cases: Vec<(WmAction, &[&str])> = vec![
            (WmAction::FocusLeft, &["dispatch", "movefocus", "l"]),
            (WmAction::FocusRight, &["dispatch", "movefocus", "r"]),
            (WmAction::FocusUp, &["dispatch", "movefocus", "u"]),
            (WmAction::FocusDown, &["dispatch", "movefocus", "d"]),
            (WmAction::MoveLeft, &["dispatch", "movewindow", "l"]),
            (WmAction::MoveRight, &["dispatch", "movewindow", "r"]),
            (WmAction::MoveUp, &["dispatch", "movewindow", "u"]),
            (WmAction::MoveDown, &["dispatch", "movewindow", "d"]),
            (
                WmAction::ResizeGrowWidth,
                &["dispatch", "--", "resizeactive", "40", "0"],
            ),
            (
                WmAction::ResizeShrinkWidth,
                &["dispatch", "--", "resizeactive", "-40", "0"],
            ),
            (
                WmAction::ResizeGrowHeight,
                &["dispatch", "--", "resizeactive", "0", "40"],
            ),
            (
                WmAction::ResizeShrinkHeight,
                &["dispatch", "--", "resizeactive", "0", "-40"],
            ),
            (
                WmAction::ToggleFloating,
                &["dispatch", "togglefloating", "active"],
            ),
            (WmAction::ToggleFullscreen, &["dispatch", "fullscreen", "0"]),
            (
                WmAction::SwitchNextDesktop,
                &["dispatch", "workspace", "r+1"],
            ),
            (
                WmAction::SwitchPrevDesktop,
                &["dispatch", "workspace", "r-1"],
            ),
            (
                WmAction::SwitchLastDesktop,
                &["dispatch", "workspace", "previous"],
            ),
            (
                WmAction::SwitchToDesktop(2),
                &["dispatch", "workspace", "2"],
            ),
            (
                WmAction::MoveNextDesktop,
                &["dispatch", "movetoworkspace", "r+1"],
            ),
            (
                WmAction::MovePrevDesktop,
                &["dispatch", "movetoworkspace", "r-1"],
            ),
            (
                WmAction::MoveLastDesktop,
                &["dispatch", "movetoworkspace", "previous"],
            ),
            (
                WmAction::MoveToDesktop(3),
                &["dispatch", "movetoworkspace", "3"],
            ),
            (
                WmAction::MoveNextDesktopSilent,
                &["dispatch", "movetoworkspacesilent", "r+1"],
            ),
            (
                WmAction::MovePrevDesktopSilent,
                &["dispatch", "movetoworkspacesilent", "r-1"],
            ),
            (
                WmAction::MoveToDesktopSilent(4),
                &["dispatch", "movetoworkspacesilent", "4"],
            ),
            (
                WmAction::MoveNextMonitor,
                &["dispatch", "movewindow", "mon:+1"],
            ),
            (
                WmAction::MovePrevMonitor,
                &["dispatch", "movewindow", "mon:-1"],
            ),
        ];

        for (action, expected) in cases {
            assert_eq!(build_hyprctl_args(action), expected, "for {action:?}");
        }
    }
}
