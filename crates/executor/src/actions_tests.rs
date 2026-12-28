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
        dispatch_with_input(&config, &make_action("cmd:true {input:Arg}"), Some("hello")).unwrap(),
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
fn dispatch_wm_actions_through_mock_adapter() {
    use config::action::WmAction;
    use std::sync::Arc;

    let mock = Arc::new(crate::wm_adapter::MockWmAdapter::new());
    let mut executor = crate::PressflowExecutor::with_wm_adapter(test_config(), mock.clone());

    assert_eq!(
        executor
            .execute_with_input(&make_action("wm:toggle_floating"), None)
            .unwrap(),
        ExecutionOutcome::Executed
    );
    assert_eq!(
        executor
            .execute_with_input(&make_action("wm:switch_to_desktop:2"), None)
            .unwrap(),
        ExecutionOutcome::Executed
    );
    assert_eq!(
        executor
            .execute_with_input(
                &make_action("wm:switch_to_desktop:{input:Desktop}"),
                Some("3")
            )
            .unwrap(),
        ExecutionOutcome::Executed
    );
    assert!(matches!(
        executor.execute_with_input(&make_action("wm:fly_away"), None),
        Err(ExecutionError::Unsupported(_))
    ));

    assert_eq!(
        mock.calls(),
        vec![
            WmAction::ToggleFloating,
            WmAction::SwitchToDesktop(2),
            WmAction::SwitchToDesktop(3),
        ]
    );
}
