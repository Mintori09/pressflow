use std::str::FromStr;

pub const DEFAULT_VOLUME_STEP: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActionParseError {
    #[error("empty action command")]
    EmptyCommand,
    #[error("empty payload for '{0}' action")]
    EmptyPayload(&'static str),
    #[error("unknown media action '{0}'")]
    UnknownMediaAction(String),
    #[error("invalid volume action '{0}'")]
    InvalidVolumeAction(String),
    #[error("invalid volume step '{0}'")]
    InvalidVolumeStep(String),
    #[error("volume:set requires a value")]
    MissingVolumeValue,
    #[error("unknown wm action '{0}'")]
    UnknownWmAction(String),
    #[error("wm action '{0}' requires a desktop index")]
    MissingDesktopIndex(String),
    #[error("invalid desktop index '{0}' (expected integer >= 1)")]
    InvalidDesktopIndex(String),
    #[error("unsupported action prefix: '{0}'")]
    UnsupportedPrefix(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
    Stop,
    Mute,
}

impl MediaAction {
    pub fn parse(arg: &str) -> Result<Self, ActionParseError> {
        match arg.trim() {
            "play_pause" => Ok(Self::PlayPause),
            "play" => Ok(Self::Play),
            "pause" => Ok(Self::Pause),
            "next" => Ok(Self::Next),
            "previous" => Ok(Self::Previous),
            "stop" => Ok(Self::Stop),
            "mute" => Ok(Self::Mute),
            other => Err(ActionParseError::UnknownMediaAction(other.to_string())),
        }
    }
}

impl FromStr for MediaAction {
    type Err = ActionParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeAction {
    Up(u32),
    Down(u32),
    Set(u32),
    ToggleMute,
    Mute,
    Unmute,
}

fn parse_volume_step(val: &str) -> Result<u32, ActionParseError> {
    val.parse::<u32>()
        .map_err(|_| ActionParseError::InvalidVolumeStep(val.to_string()))
}

impl VolumeAction {
    pub fn parse(arg: &str) -> Result<Self, ActionParseError> {
        let trimmed = arg.trim();
        let mut parts = trimmed.split(':');
        let op = parts.next().unwrap_or("");
        let step = parts.next();
        let extra = parts.next();

        if extra.is_some() {
            return Err(ActionParseError::InvalidVolumeAction(trimmed.to_string()));
        }

        match (op, step) {
            ("up", None) => Ok(Self::Up(DEFAULT_VOLUME_STEP)),
            ("up", Some(val)) => Ok(Self::Up(parse_volume_step(val)?)),
            ("down", None) => Ok(Self::Down(DEFAULT_VOLUME_STEP)),
            ("down", Some(val)) => Ok(Self::Down(parse_volume_step(val)?)),
            ("set", Some(val)) => Ok(Self::Set(parse_volume_step(val)?)),
            ("set", None) => Err(ActionParseError::MissingVolumeValue),
            ("toggle_mute", None) => Ok(Self::ToggleMute),
            ("mute", None) => Ok(Self::Mute),
            ("unmute", None) => Ok(Self::Unmute),
            _ => Err(ActionParseError::InvalidVolumeAction(trimmed.to_string())),
        }
    }
}

impl FromStr for VolumeAction {
    type Err = ActionParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WmAction {
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    ResizeGrowWidth,
    ResizeShrinkWidth,
    ResizeGrowHeight,
    ResizeShrinkHeight,
    ToggleFloating,
    ToggleFullscreen,
    SwitchNextDesktop,
    SwitchPrevDesktop,
    SwitchLastDesktop,
    SwitchToDesktop(u32),
    MoveNextDesktop,
    MovePrevDesktop,
    MoveLastDesktop,
    MoveToDesktop(u32),
    MoveNextDesktopSilent,
    MovePrevDesktopSilent,
    MoveToDesktopSilent(u32),
    MoveNextMonitor,
    MovePrevMonitor,
}

fn parse_desktop_index(val: &str) -> Result<u32, ActionParseError> {
    if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ActionParseError::InvalidDesktopIndex(val.to_string()));
    }
    let idx = val
        .parse::<u32>()
        .map_err(|_| ActionParseError::InvalidDesktopIndex(val.to_string()))?;
    if idx == 0 {
        return Err(ActionParseError::InvalidDesktopIndex(val.to_string()));
    }
    Ok(idx)
}

fn is_input_placeholder(val: &str) -> bool {
    if val == "{input}" {
        return true;
    }
    val.strip_prefix("{input:")
        .and_then(|rest| rest.strip_suffix('}'))
        .is_some_and(|label| !label.is_empty() && !label.contains(['{', '}']))
}

impl WmAction {
    pub fn parse(arg: &str) -> Result<Self, ActionParseError> {
        let trimmed = arg.trim();
        let mut parts = trimmed.split(':');
        let op = parts.next().unwrap_or("");
        let desktop = parts.next();
        let extra = parts.next();

        if extra.is_some() {
            return Err(ActionParseError::UnknownWmAction(trimmed.to_string()));
        }

        match (op, desktop) {
            ("focus_left", None) => Ok(Self::FocusLeft),
            ("focus_right", None) => Ok(Self::FocusRight),
            ("focus_up", None) => Ok(Self::FocusUp),
            ("focus_down", None) => Ok(Self::FocusDown),
            ("move_left", None) => Ok(Self::MoveLeft),
            ("move_right", None) => Ok(Self::MoveRight),
            ("move_up", None) => Ok(Self::MoveUp),
            ("move_down", None) => Ok(Self::MoveDown),
            ("resize_grow_width", None) => Ok(Self::ResizeGrowWidth),
            ("resize_shrink_width", None) => Ok(Self::ResizeShrinkWidth),
            ("resize_grow_height", None) => Ok(Self::ResizeGrowHeight),
            ("resize_shrink_height", None) => Ok(Self::ResizeShrinkHeight),
            ("toggle_floating", None) => Ok(Self::ToggleFloating),
            ("toggle_fullscreen", None) => Ok(Self::ToggleFullscreen),
            ("switch_next_desktop", None) => Ok(Self::SwitchNextDesktop),
            ("switch_prev_desktop", None) => Ok(Self::SwitchPrevDesktop),
            ("switch_last_desktop", None) => Ok(Self::SwitchLastDesktop),
            ("switch_to_desktop", Some(val)) => {
                Ok(Self::SwitchToDesktop(parse_desktop_index(val)?))
            }
            ("switch_to_desktop", None) => {
                Err(ActionParseError::MissingDesktopIndex(op.to_string()))
            }
            ("move_next_desktop", None) => Ok(Self::MoveNextDesktop),
            ("move_prev_desktop", None) => Ok(Self::MovePrevDesktop),
            ("move_last_desktop", None) => Ok(Self::MoveLastDesktop),
            ("move_to_desktop", Some(val)) => Ok(Self::MoveToDesktop(parse_desktop_index(val)?)),
            ("move_to_desktop", None) => Err(ActionParseError::MissingDesktopIndex(op.to_string())),
            ("move_next_desktop_silent", None) => Ok(Self::MoveNextDesktopSilent),
            ("move_prev_desktop_silent", None) => Ok(Self::MovePrevDesktopSilent),
            ("move_to_desktop_silent", Some(val)) => {
                Ok(Self::MoveToDesktopSilent(parse_desktop_index(val)?))
            }
            ("move_to_desktop_silent", None) => {
                Err(ActionParseError::MissingDesktopIndex(op.to_string()))
            }
            ("move_next_monitor", None) => Ok(Self::MoveNextMonitor),
            ("move_prev_monitor", None) => Ok(Self::MovePrevMonitor),
            _ => Err(ActionParseError::UnknownWmAction(trimmed.to_string())),
        }
    }

    pub fn validate_template(arg: &str) -> Result<(), ActionParseError> {
        let trimmed = arg.trim();
        let Some((op, val)) = trimmed.split_once(':') else {
            return Self::parse(trimmed).map(|_| ());
        };
        if matches!(
            op,
            "switch_to_desktop" | "move_to_desktop" | "move_to_desktop_silent"
        ) && is_input_placeholder(val)
        {
            return Ok(());
        }
        Self::parse(trimmed).map(|_| ())
    }
}

impl FromStr for WmAction {
    type Err = ActionParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionKind<'a> {
    Cmd(&'a str),
    App(&'a str),
    Url(&'a str),
    Media(MediaAction),
    Volume(VolumeAction),
    Snippet(&'a str),
    Key(&'a str),
    Wm(&'a str),
}

fn require_non_empty<'a>(prefix: &'static str, rest: &'a str) -> Result<&'a str, ActionParseError> {
    let payload = rest.trim();
    if payload.is_empty() {
        return Err(ActionParseError::EmptyPayload(prefix));
    }
    Ok(payload)
}

pub fn parse_action_kind(raw: &str) -> Result<ActionKind<'_>, ActionParseError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ActionParseError::EmptyCommand);
    }

    if let Some(rest) = trimmed.strip_prefix("cmd:") {
        return Ok(ActionKind::Cmd(require_non_empty("cmd:", rest)?));
    }
    if let Some(rest) = trimmed.strip_prefix("app:") {
        return Ok(ActionKind::App(require_non_empty("app:", rest)?));
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Ok(ActionKind::Url(trimmed));
    }
    if let Some(rest) = trimmed.strip_prefix("media:") {
        return Ok(ActionKind::Media(MediaAction::parse(rest)?));
    }
    if let Some(rest) = trimmed.strip_prefix("volume:") {
        return Ok(ActionKind::Volume(VolumeAction::parse(rest)?));
    }
    if let Some(rest) = trimmed.strip_prefix("snippet:") {
        return Ok(ActionKind::Snippet(require_non_empty("snippet:", rest)?));
    }
    if let Some(rest) = trimmed.strip_prefix("key:") {
        return Ok(ActionKind::Key(require_non_empty("key:", rest)?));
    }
    if let Some(rest) = trimmed.strip_prefix("wm:") {
        return Ok(ActionKind::Wm(require_non_empty("wm:", rest)?));
    }

    Err(ActionParseError::UnsupportedPrefix(trimmed.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wm_action_parses_all_27_variants() {
        let cases = [
            ("focus_left", WmAction::FocusLeft),
            ("focus_right", WmAction::FocusRight),
            ("focus_up", WmAction::FocusUp),
            ("focus_down", WmAction::FocusDown),
            ("move_left", WmAction::MoveLeft),
            ("move_right", WmAction::MoveRight),
            ("move_up", WmAction::MoveUp),
            ("move_down", WmAction::MoveDown),
            ("resize_grow_width", WmAction::ResizeGrowWidth),
            ("resize_shrink_width", WmAction::ResizeShrinkWidth),
            ("resize_grow_height", WmAction::ResizeGrowHeight),
            ("resize_shrink_height", WmAction::ResizeShrinkHeight),
            ("toggle_floating", WmAction::ToggleFloating),
            ("toggle_fullscreen", WmAction::ToggleFullscreen),
            ("switch_next_desktop", WmAction::SwitchNextDesktop),
            ("switch_prev_desktop", WmAction::SwitchPrevDesktop),
            ("switch_last_desktop", WmAction::SwitchLastDesktop),
            ("switch_to_desktop:1", WmAction::SwitchToDesktop(1)),
            ("move_next_desktop", WmAction::MoveNextDesktop),
            ("move_prev_desktop", WmAction::MovePrevDesktop),
            ("move_last_desktop", WmAction::MoveLastDesktop),
            ("move_to_desktop:3", WmAction::MoveToDesktop(3)),
            ("move_next_desktop_silent", WmAction::MoveNextDesktopSilent),
            ("move_prev_desktop_silent", WmAction::MovePrevDesktopSilent),
            ("move_to_desktop_silent:2", WmAction::MoveToDesktopSilent(2)),
            ("move_next_monitor", WmAction::MoveNextMonitor),
            ("move_prev_monitor", WmAction::MovePrevMonitor),
        ];

        for (raw, expected) in cases {
            assert_eq!(WmAction::parse(raw), Ok(expected), "failed for '{raw}'");
        }
    }

    #[test]
    fn wm_action_rejects_invalid_desktop_indices_and_extras() {
        assert!(matches!(
            WmAction::parse("switch_to_desktop"),
            Err(ActionParseError::MissingDesktopIndex(_))
        ));
        assert!(matches!(
            WmAction::parse("switch_to_desktop:"),
            Err(ActionParseError::InvalidDesktopIndex(_))
        ));
        assert!(matches!(
            WmAction::parse("switch_to_desktop:0"),
            Err(ActionParseError::InvalidDesktopIndex(_))
        ));
        assert!(matches!(
            WmAction::parse("switch_to_desktop:+1"),
            Err(ActionParseError::InvalidDesktopIndex(_))
        ));
        assert!(matches!(
            WmAction::parse("switch_to_desktop: 2 "),
            Err(ActionParseError::InvalidDesktopIndex(_))
        ));
        assert!(matches!(
            WmAction::parse("switch_to_desktop:abc"),
            Err(ActionParseError::InvalidDesktopIndex(_))
        ));
        assert!(matches!(
            WmAction::parse("focus_left:2"),
            Err(ActionParseError::UnknownWmAction(_))
        ));
    }

    #[test]
    fn wm_action_validate_template_handles_placeholders() {
        assert!(WmAction::validate_template("switch_to_desktop:{input}").is_ok());
        assert!(WmAction::validate_template("switch_to_desktop:{input:Desktop}").is_ok());
        assert!(WmAction::validate_template("move_to_desktop:{input:WS}").is_ok());
        assert!(WmAction::validate_template("move_to_desktop_silent:{input}").is_ok());
        assert!(WmAction::validate_template("switch_to_desktop:{input:Desktop}foo").is_err());
        assert!(WmAction::validate_template("switch_to_desktop:{input:Desktop}:2").is_err());
        assert!(WmAction::validate_template("focus_left:{input}").is_err());
    }
}
