use thiserror::Error;

use crate::validate::Diagnostic;

/// Errors that can occur when loading, validating, or watching configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid TOML{}: {source}", format_location(*.line, *.col))]
    Toml {
        #[source]
        source: toml::de::Error,
        line: Option<usize>,
        col: Option<usize>,
    },

    #[error("File watcher error: {0}")]
    Watch(#[from] notify::Error),

    #[error("Config validation failed ({} error(s))", .0.len())]
    Validation(Vec<Diagnostic>),

    #[error("Configuration file was modified on disk by another process")]
    Conflict,

    #[error("Configuration is write-locked while running in fallback mode")]
    WriteLocked,

    #[error(transparent)]
    KeyBinding(#[from] KeyBindingError),
}

impl ConfigError {
    /// Build a `ConfigError::Toml` with 1-based line and column extracted from `toml::de::Error::span()`.
    pub fn from_toml(source: toml::de::Error, content: &str) -> Self {
        let (line, col) = source
            .span()
            .map(|span| offset_to_line_col(content, span.start))
            .unwrap_or((None, None));
        Self::Toml { source, line, col }
    }
}

fn format_location(line: Option<usize>, col: Option<usize>) -> String {
    match (line, col) {
        (Some(l), Some(c)) => format!(" at line {l}, column {c}"),
        (Some(l), None) => format!(" at line {l}"),
        _ => String::new(),
    }
}

fn offset_to_line_col(content: &str, offset: usize) -> (Option<usize>, Option<usize>) {
    let clamped = offset.min(content.len());
    let prefix = &content[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rsplit_once('\n')
        .map(|(_, tail)| tail.chars().count() + 1)
        .unwrap_or_else(|| prefix.chars().count() + 1);
    (Some(line), Some(col))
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
