use config::model::ActionNode;
use pressflow_core::{ExecutionError, ExecutionOutcome};

pub use config::action::{ActionKind, MediaAction, VolumeAction};

use crate::{ExecutorConfig, spawner, target, terminal};

pub fn parse_action_kind(raw: &str) -> Result<ActionKind<'_>, ExecutionError> {
    config::action::parse_action_kind(raw)
        .map_err(|err| ExecutionError::Unsupported(err.to_string()))
}

const PLAYERCTL_BIN: &str = "playerctl";
const WPCTL_BIN: &str = "wpctl";
const PACTL_BIN: &str = "pactl";
const WPCTL_VOLUME_LIMIT: &str = "1.5";
const DEFAULT_WPCTL_SINK: &str = "@DEFAULT_AUDIO_SINK@";
const DEFAULT_PACTL_SINK: &str = "@DEFAULT_SINK@";

/// Returns the `playerctl` invocation for `op`, or `None` for [`MediaAction::Mute`]
/// which callers delegate to [`VolumeAction::ToggleMute`].
#[must_use]
pub fn build_media_command(op: MediaAction) -> Option<(&'static str, Vec<String>)> {
    let subcommand = match op {
        MediaAction::PlayPause => "play-pause",
        MediaAction::Play => "play",
        MediaAction::Pause => "pause",
        MediaAction::Next => "next",
        MediaAction::Previous => "previous",
        MediaAction::Stop => "stop",
        MediaAction::Mute => return None,
    };
    Some((PLAYERCTL_BIN, vec![subcommand.to_string()]))
}

#[must_use]
pub fn build_wpctl_args(op: VolumeAction) -> Vec<String> {
    match op {
        VolumeAction::Up(n) => vec![
            "set-volume".into(),
            "-l".into(),
            WPCTL_VOLUME_LIMIT.into(),
            DEFAULT_WPCTL_SINK.into(),
            format!("{n}%+"),
        ],
        VolumeAction::Down(n) => vec![
            "set-volume".into(),
            DEFAULT_WPCTL_SINK.into(),
            format!("{n}%-"),
        ],
        VolumeAction::Set(n) => vec![
            "set-volume".into(),
            "-l".into(),
            WPCTL_VOLUME_LIMIT.into(),
            DEFAULT_WPCTL_SINK.into(),
            format!("{n}%"),
        ],
        VolumeAction::ToggleMute => {
            vec!["set-mute".into(), DEFAULT_WPCTL_SINK.into(), "toggle".into()]
        }
        VolumeAction::Mute => vec!["set-mute".into(), DEFAULT_WPCTL_SINK.into(), "1".into()],
        VolumeAction::Unmute => vec!["set-mute".into(), DEFAULT_WPCTL_SINK.into(), "0".into()],
    }
}

#[must_use]
pub fn build_pactl_args(op: VolumeAction) -> Vec<String> {
    match op {
        VolumeAction::Up(n) => vec![
            "set-sink-volume".into(),
            DEFAULT_PACTL_SINK.into(),
            format!("+{n}%"),
        ],
        VolumeAction::Down(n) => vec![
            "set-sink-volume".into(),
            DEFAULT_PACTL_SINK.into(),
            format!("-{n}%"),
        ],
        VolumeAction::Set(n) => vec![
            "set-sink-volume".into(),
            DEFAULT_PACTL_SINK.into(),
            format!("{n}%"),
        ],
        VolumeAction::ToggleMute => {
            vec![
                "set-sink-mute".into(),
                DEFAULT_PACTL_SINK.into(),
                "toggle".into(),
            ]
        }
        VolumeAction::Mute => vec!["set-sink-mute".into(), DEFAULT_PACTL_SINK.into(), "1".into()],
        VolumeAction::Unmute => vec!["set-sink-mute".into(), DEFAULT_PACTL_SINK.into(), "0".into()],
    }
}

fn dispatch_volume(op: VolumeAction) -> Result<(), ExecutionError> {
    if spawner::is_executable_in_path(WPCTL_BIN) {
        spawner::spawn_program(WPCTL_BIN, &build_wpctl_args(op))
    } else if spawner::is_executable_in_path(PACTL_BIN) {
        spawner::spawn_program(PACTL_BIN, &build_pactl_args(op))
    } else {
        Err(ExecutionError::CommandFailed(
            "neither wpctl nor pactl found in PATH".into(),
        ))
    }
}

pub fn dispatch_with_input(
    config: &ExecutorConfig,
    action: &ActionNode,
    input: Option<&str>,
) -> Result<ExecutionOutcome, ExecutionError> {
    match parse_action_kind(&action.command)? {
        ActionKind::Cmd(payload) | ActionKind::App(payload) => {
            let cmd_str = match input {
                Some(_) => target::interpolate_shell_param(payload),
                None => payload.to_string(),
            };
            if action.options.terminal {
                terminal::spawn_in_terminal_with_input(&config.default_terminal, &cmd_str, input)?;
            } else {
                spawner::spawn_shell_with_input(&cmd_str, input)?;
            }
        }
        ActionKind::Url(url) => {
            let resolved = match input {
                Some(val) => target::interpolate_url(url, val),
                None => url.to_string(),
            };
            spawner::spawn_program("xdg-open", &[resolved])?;
        }
        ActionKind::Media(op) => match build_media_command(op) {
            Some((prog, args)) => spawner::spawn_program(prog, &args)?,
            None => dispatch_volume(VolumeAction::ToggleMute)?,
        },
        ActionKind::Volume(op) => dispatch_volume(op)?,
        ActionKind::Snippet(_) => {
            return Err(ExecutionError::Unsupported(
                "snippet action is not implemented yet".into(),
            ));
        }
        ActionKind::Key(_) => {
            return Err(ExecutionError::Unsupported(
                "key action is not implemented yet".into(),
            ));
        }
        ActionKind::Wm(_) => {
            return Err(ExecutionError::Unsupported(
                "wm action is not implemented yet".into(),
            ));
        }
    }

    Ok(ExecutionOutcome::Executed)
}

pub fn dispatch(
    config: &ExecutorConfig,
    action: &ActionNode,
) -> Result<ExecutionOutcome, ExecutionError> {
    dispatch_with_input(config, action, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::model::ActionOptions;

    fn test_config() -> ExecutorConfig {
        ExecutorConfig {
            default_terminal: "kitty".into(),
            allow_external_url_triggers: false,
        }
    }

    fn make_action(command: &str) -> ActionNode {
        ActionNode {
            command: command.into(),
            label: "Test".into(),
            options: ActionOptions::default(),
        }
    }

    #[test]
    fn parse_valid_prefixes() {
        assert_eq!(
            parse_action_kind("cmd:echo hi").unwrap(),
            ActionKind::Cmd("echo hi")
        );
        assert_eq!(
            parse_action_kind("app:kitty").unwrap(),
            ActionKind::App("kitty")
        );
        assert_eq!(
            parse_action_kind("https://example.com").unwrap(),
            ActionKind::Url("https://example.com")
        );
        assert_eq!(
            parse_action_kind("http://example.com/a").unwrap(),
            ActionKind::Url("http://example.com/a")
        );
        assert_eq!(
            parse_action_kind("snippet:hello").unwrap(),
            ActionKind::Snippet("hello")
        );
        assert_eq!(
            parse_action_kind("key:Ctrl+C").unwrap(),
            ActionKind::Key("Ctrl+C")
        );
        assert_eq!(
            parse_action_kind("wm:toggle_floating").unwrap(),
            ActionKind::Wm("toggle_floating")
        );
    }

    #[test]
    fn parse_all_media_actions() {
        assert_eq!(
            parse_action_kind("media:play_pause").unwrap(),
            ActionKind::Media(MediaAction::PlayPause)
        );
        assert_eq!(
            parse_action_kind("media:play").unwrap(),
            ActionKind::Media(MediaAction::Play)
        );
        assert_eq!(
            parse_action_kind("media:pause").unwrap(),
            ActionKind::Media(MediaAction::Pause)
        );
        assert_eq!(
            parse_action_kind("media:next").unwrap(),
            ActionKind::Media(MediaAction::Next)
        );
        assert_eq!(
            parse_action_kind("media:previous").unwrap(),
            ActionKind::Media(MediaAction::Previous)
        );
        assert_eq!(
            parse_action_kind("media:stop").unwrap(),
            ActionKind::Media(MediaAction::Stop)
        );
        assert_eq!(
            parse_action_kind("media:mute").unwrap(),
            ActionKind::Media(MediaAction::Mute)
        );
    }

    #[test]
    fn parse_all_volume_actions() {
        assert_eq!(
            parse_action_kind("volume:up").unwrap(),
            ActionKind::Volume(VolumeAction::Up(5))
        );
        assert_eq!(
            parse_action_kind("volume:up:10").unwrap(),
            ActionKind::Volume(VolumeAction::Up(10))
        );
        assert_eq!(
            parse_action_kind("volume:down").unwrap(),
            ActionKind::Volume(VolumeAction::Down(5))
        );
        assert_eq!(
            parse_action_kind("volume:down:3").unwrap(),
            ActionKind::Volume(VolumeAction::Down(3))
        );
        assert_eq!(
            parse_action_kind("volume:set:42").unwrap(),
            ActionKind::Volume(VolumeAction::Set(42))
        );
        assert_eq!(
            parse_action_kind("volume:toggle_mute").unwrap(),
            ActionKind::Volume(VolumeAction::ToggleMute)
        );
        assert_eq!(
            parse_action_kind("volume:mute").unwrap(),
            ActionKind::Volume(VolumeAction::Mute)
        );
        assert_eq!(
            parse_action_kind("volume:unmute").unwrap(),
            ActionKind::Volume(VolumeAction::Unmute)
        );
    }

    #[test]
    fn parse_rejects_invalid_commands() {
        for invalid in [
            "",
            "   ",
            "unknown:foo",
            "true",
            "cmd:   ",
            "app:   ",
            "media:invalid",
            "volume:set",
            "volume:mute:5",
            "volume:up:abc",
        ] {
            assert!(
                matches!(
                    parse_action_kind(invalid),
                    Err(ExecutionError::Unsupported(_))
                ),
                "expected Unsupported for '{invalid}'"
            );
        }
    }

    #[test]
    fn build_media_command_maps_playerctl_subcommands() {
        assert_eq!(
            build_media_command(MediaAction::PlayPause),
            Some(("playerctl", vec!["play-pause".into()]))
        );
        assert_eq!(
            build_media_command(MediaAction::Play),
            Some(("playerctl", vec!["play".into()]))
        );
        assert_eq!(
            build_media_command(MediaAction::Pause),
            Some(("playerctl", vec!["pause".into()]))
        );
        assert_eq!(
            build_media_command(MediaAction::Next),
            Some(("playerctl", vec!["next".into()]))
        );
        assert_eq!(
            build_media_command(MediaAction::Previous),
            Some(("playerctl", vec!["previous".into()]))
        );
        assert_eq!(
            build_media_command(MediaAction::Stop),
            Some(("playerctl", vec!["stop".into()]))
        );
        assert_eq!(build_media_command(MediaAction::Mute), None);
    }

    #[test]
    fn build_volume_args_for_wpctl_and_pactl() {
        assert_eq!(
            build_wpctl_args(VolumeAction::Up(5)),
            vec!["set-volume", "-l", "1.5", "@DEFAULT_AUDIO_SINK@", "5%+"]
        );
        assert_eq!(
            build_wpctl_args(VolumeAction::Down(5)),
            vec!["set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"]
        );
        assert_eq!(
            build_wpctl_args(VolumeAction::Set(50)),
            vec!["set-volume", "-l", "1.5", "@DEFAULT_AUDIO_SINK@", "50%"]
        );
        assert_eq!(
            build_wpctl_args(VolumeAction::ToggleMute),
            vec!["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]
        );
        assert_eq!(
            build_wpctl_args(VolumeAction::Mute),
            vec!["set-mute", "@DEFAULT_AUDIO_SINK@", "1"]
        );
        assert_eq!(
            build_wpctl_args(VolumeAction::Unmute),
            vec!["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]
        );

        assert_eq!(
            build_pactl_args(VolumeAction::Up(5)),
            vec!["set-sink-volume", "@DEFAULT_SINK@", "+5%"]
        );
        assert_eq!(
            build_pactl_args(VolumeAction::Down(5)),
            vec!["set-sink-volume", "@DEFAULT_SINK@", "-5%"]
        );
        assert_eq!(
            build_pactl_args(VolumeAction::Set(50)),
            vec!["set-sink-volume", "@DEFAULT_SINK@", "50%"]
        );
        assert_eq!(
            build_pactl_args(VolumeAction::ToggleMute),
            vec!["set-sink-mute", "@DEFAULT_SINK@", "toggle"]
        );
        assert_eq!(
            build_pactl_args(VolumeAction::Mute),
            vec!["set-sink-mute", "@DEFAULT_SINK@", "1"]
        );
        assert_eq!(
            build_pactl_args(VolumeAction::Unmute),
            vec!["set-sink-mute", "@DEFAULT_SINK@", "0"]
        );
    }

    #[test]
    fn dispatch_executes_cmd_and_app_shell_commands() {
        let config = test_config();
        assert_eq!(
            dispatch(&config, &make_action("cmd:true")).unwrap(),
            ExecutionOutcome::Executed
        );
        assert_eq!(
            dispatch(&config, &make_action("app:true")).unwrap(),
            ExecutionOutcome::Executed
        );
    }

    #[test]
    fn dispatch_with_input_executes_cmd_and_app_placeholders() {
        let config = test_config();
        assert_eq!(
            dispatch_with_input(&config, &make_action("cmd:true {input:Arg}"), Some("hello"))
                .unwrap(),
            ExecutionOutcome::Executed
        );
        assert_eq!(
            dispatch_with_input(&config, &make_action("app:true {input}"), Some("world")).unwrap(),
            ExecutionOutcome::Executed
        );
    }

    #[test]
    fn dispatch_terminal_fails_when_terminal_missing() {
        let config = ExecutorConfig {
            default_terminal: "pressflow-nonexistent-term-xyz".into(),
            allow_external_url_triggers: false,
        };
        let action = ActionNode {
            command: "cmd:echo hi".into(),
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

    #[test]
    fn dispatch_returns_unsupported_for_deferred_prefixes() {
        let config = test_config();
        for cmd in ["snippet:hi", "key:Ctrl+C", "wm:toggle_floating"] {
            assert!(
                matches!(
                    dispatch(&config, &make_action(cmd)),
                    Err(ExecutionError::Unsupported(_))
                ),
                "expected Unsupported for '{cmd}'"
            );
        }
    }
}
