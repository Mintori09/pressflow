use config::model::ActionNode;
use pressflow_core::{ExecutionError, ExecutionOutcome};

pub use config::action::{ActionKind, MediaAction, VolumeAction};

use crate::{ExecutorConfig, input_sim, spawner, target, terminal};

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
            vec![
                "set-mute".into(),
                DEFAULT_WPCTL_SINK.into(),
                "toggle".into(),
            ]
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
        VolumeAction::Mute => vec![
            "set-sink-mute".into(),
            DEFAULT_PACTL_SINK.into(),
            "1".into(),
        ],
        VolumeAction::Unmute => vec![
            "set-sink-mute".into(),
            DEFAULT_PACTL_SINK.into(),
            "0".into(),
        ],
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

pub fn dispatch_with_adapter(
    config: &ExecutorConfig,
    wm: &dyn crate::wm_adapter::WmAdapter,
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
        ActionKind::Snippet(text) => {
            let resolved = match input {
                Some(val) => target::interpolate_plain(text, val),
                None => text.to_string(),
            };
            input_sim::type_text(&resolved)?;
        }
        ActionKind::Key(combo) => {
            input_sim::send_key_combo(combo)?;
        }
        ActionKind::Wm(arg) => {
            crate::wm_actions::dispatch(wm, arg, input)?;
        }
    }

    Ok(ExecutionOutcome::Executed)
}

fn default_wm_adapter() -> &'static std::sync::Arc<dyn crate::wm_adapter::WmAdapter> {
    static ADAPTER: std::sync::OnceLock<std::sync::Arc<dyn crate::wm_adapter::WmAdapter>> =
        std::sync::OnceLock::new();
    ADAPTER.get_or_init(crate::wm_adapter::create_default_adapter)
}

pub fn dispatch_with_input(
    config: &ExecutorConfig,
    action: &ActionNode,
    input: Option<&str>,
) -> Result<ExecutionOutcome, ExecutionError> {
    dispatch_with_adapter(config, default_wm_adapter().as_ref(), action, input)
}

pub fn dispatch(
    config: &ExecutorConfig,
    action: &ActionNode,
) -> Result<ExecutionOutcome, ExecutionError> {
    dispatch_with_input(config, action, None)
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
