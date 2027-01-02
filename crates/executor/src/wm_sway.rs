use config::action::WmAction;
use pressflow_core::ExecutionError;

use crate::{
    spawner,
    wm_adapter::{WM_CLI_TIMEOUT, WmAdapter, WmBackendKind, run_cli_with_timeout},
};

const SWAYMSG_BIN: &str = "swaymsg";

#[must_use]
pub fn build_swaymsg_args(action: WmAction) -> Vec<String> {
    let args: Vec<String> = match action {
        WmAction::FocusLeft => vec!["focus".into(), "left".into()],
        WmAction::FocusRight => vec!["focus".into(), "right".into()],
        WmAction::FocusUp => vec!["focus".into(), "up".into()],
        WmAction::FocusDown => vec!["focus".into(), "down".into()],
        WmAction::MoveLeft => vec!["move".into(), "left".into()],
        WmAction::MoveRight => vec!["move".into(), "right".into()],
        WmAction::MoveUp => vec!["move".into(), "up".into()],
        WmAction::MoveDown => vec!["move".into(), "down".into()],
        WmAction::ResizeGrowWidth => {
            vec![
                "resize".into(),
                "grow".into(),
                "width".into(),
                "40px".into(),
            ]
        }
        WmAction::ResizeShrinkWidth => vec![
            "resize".into(),
            "shrink".into(),
            "width".into(),
            "40px".into(),
        ],
        WmAction::ResizeGrowHeight => vec![
            "resize".into(),
            "grow".into(),
            "height".into(),
            "40px".into(),
        ],
        WmAction::ResizeShrinkHeight => vec![
            "resize".into(),
            "shrink".into(),
            "height".into(),
            "40px".into(),
        ],
        WmAction::ToggleFloating => vec!["floating".into(), "toggle".into()],
        WmAction::ToggleFullscreen => vec!["fullscreen".into(), "toggle".into()],
        WmAction::SwitchNextDesktop => vec!["workspace".into(), "next".into()],
        WmAction::SwitchPrevDesktop => vec!["workspace".into(), "prev".into()],
        WmAction::SwitchLastDesktop => vec!["workspace".into(), "back_and_forth".into()],
        WmAction::SwitchToDesktop(n) => vec![
            "workspace".into(),
            "--no-auto-back-and-forth".into(),
            "number".into(),
            n.to_string(),
        ],
        WmAction::MoveNextDesktop => {
            vec!["move container to workspace next; workspace next".into()]
        }
        WmAction::MovePrevDesktop => {
            vec!["move container to workspace prev; workspace prev".into()]
        }
        WmAction::MoveLastDesktop => {
            vec!["move container to workspace back_and_forth; workspace back_and_forth".into()]
        }
        WmAction::MoveToDesktop(n) => {
            vec![format!(
                "move container to workspace number {n}; workspace --no-auto-back-and-forth number {n}"
            )]
        }
        WmAction::MoveNextDesktopSilent => vec![
            "move".into(),
            "container".into(),
            "to".into(),
            "workspace".into(),
            "next".into(),
        ],
        WmAction::MovePrevDesktopSilent => vec![
            "move".into(),
            "container".into(),
            "to".into(),
            "workspace".into(),
            "prev".into(),
        ],
        WmAction::MoveToDesktopSilent(n) => vec![
            "move".into(),
            "container".into(),
            "to".into(),
            "workspace".into(),
            "number".into(),
            n.to_string(),
        ],
        WmAction::MoveNextMonitor => vec![
            "move".into(),
            "container".into(),
            "to".into(),
            "output".into(),
            "right".into(),
        ],
        WmAction::MovePrevMonitor => vec![
            "move".into(),
            "container".into(),
            "to".into(),
            "output".into(),
            "left".into(),
        ],
    };
    args
}

#[derive(Debug, Default)]
pub struct SwayAdapter;

impl SwayAdapter {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl WmAdapter for SwayAdapter {
    fn backend(&self) -> WmBackendKind {
        WmBackendKind::Sway
    }

    fn execute(&self, action: WmAction) -> Result<(), ExecutionError> {
        if !spawner::is_executable_in_path(SWAYMSG_BIN) {
            return Err(ExecutionError::CommandFailed(
                "swaymsg not found in PATH".into(),
            ));
        }
        let args = build_swaymsg_args(action);
        let (success, stdout, stderr) = run_cli_with_timeout(SWAYMSG_BIN, &args, WM_CLI_TIMEOUT)?;
        if !success {
            let detail = match (stderr.trim(), stdout.trim()) {
                ("", out) if !out.is_empty() => out,
                (err, _) => err,
            };
            return Err(ExecutionError::CommandFailed(format!(
                "swaymsg failed: {detail}"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_swaymsg_args_covers_all_27_actions() {
        let cases: Vec<(WmAction, &[&str])> = vec![
            (WmAction::FocusLeft, &["focus", "left"]),
            (WmAction::FocusRight, &["focus", "right"]),
            (WmAction::FocusUp, &["focus", "up"]),
            (WmAction::FocusDown, &["focus", "down"]),
            (WmAction::MoveLeft, &["move", "left"]),
            (WmAction::MoveRight, &["move", "right"]),
            (WmAction::MoveUp, &["move", "up"]),
            (WmAction::MoveDown, &["move", "down"]),
            (
                WmAction::ResizeGrowWidth,
                &["resize", "grow", "width", "40px"],
            ),
            (
                WmAction::ResizeShrinkWidth,
                &["resize", "shrink", "width", "40px"],
            ),
            (
                WmAction::ResizeGrowHeight,
                &["resize", "grow", "height", "40px"],
            ),
            (
                WmAction::ResizeShrinkHeight,
                &["resize", "shrink", "height", "40px"],
            ),
            (WmAction::ToggleFloating, &["floating", "toggle"]),
            (WmAction::ToggleFullscreen, &["fullscreen", "toggle"]),
            (WmAction::SwitchNextDesktop, &["workspace", "next"]),
            (WmAction::SwitchPrevDesktop, &["workspace", "prev"]),
            (
                WmAction::SwitchLastDesktop,
                &["workspace", "back_and_forth"],
            ),
            (
                WmAction::SwitchToDesktop(2),
                &["workspace", "--no-auto-back-and-forth", "number", "2"],
            ),
            (
                WmAction::MoveNextDesktop,
                &["move container to workspace next; workspace next"],
            ),
            (
                WmAction::MovePrevDesktop,
                &["move container to workspace prev; workspace prev"],
            ),
            (
                WmAction::MoveLastDesktop,
                &["move container to workspace back_and_forth; workspace back_and_forth"],
            ),
            (
                WmAction::MoveToDesktop(3),
                &[
                    "move container to workspace number 3; workspace --no-auto-back-and-forth number 3",
                ],
            ),
            (
                WmAction::MoveNextDesktopSilent,
                &["move", "container", "to", "workspace", "next"],
            ),
            (
                WmAction::MovePrevDesktopSilent,
                &["move", "container", "to", "workspace", "prev"],
            ),
            (
                WmAction::MoveToDesktopSilent(4),
                &["move", "container", "to", "workspace", "number", "4"],
            ),
            (
                WmAction::MoveNextMonitor,
                &["move", "container", "to", "output", "right"],
            ),
            (
                WmAction::MovePrevMonitor,
                &["move", "container", "to", "output", "left"],
            ),
        ];

        for (action, expected) in cases {
            assert_eq!(build_swaymsg_args(action), expected, "for {action:?}");
        }
    }
}
