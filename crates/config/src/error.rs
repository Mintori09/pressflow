use thiserror::Error;

/// Errors that can occur when loading, validating, or watching configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid TOML: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("File watcher error: {0}")]
    Watch(#[from] notify::Error),

    #[error("Config validation failed: {0}")]
    Validation(String),

    #[error(transparent)]
    KeyBinding(#[from] KeyBindingError),
}

/// Errors that can occur when parsing a key binding notation.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum KeyBindingError {
    #[error("Key binding cannot be empty")]
    Empty,

    #[error("Invalid key notation '{0}': multi-character keys must use <...> syntax")]
    MissingBrackets(String),

    #[error("Empty <> key notation")]
    EmptyBrackets,

    #[error("Missing key name in '{0}'")]
    MissingKeyName(String),

    #[error("Unknown modifier '{modifier}' in '{raw}'")]
    UnknownModifier { modifier: String, raw: String },

    #[error("Unknown key '<{0}>'")]
    UnknownKey(String),
}
