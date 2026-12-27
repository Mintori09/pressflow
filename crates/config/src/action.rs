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
