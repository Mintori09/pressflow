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
            .unzip();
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

fn offset_to_line_col(content: &str, offset: usize) -> (usize, usize) {
    let mut end = offset.min(content.len());
    while end > 0 && !content.is_char_boundary(end) {
        end -= 1;
    }
    let prefix = &content[..end];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rsplit_once('\n')
        .map_or(prefix, |(_, tail)| tail)
        .chars()
        .count()
        + 1;
    (line, col)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_to_line_col_handles_multibyte_utf8_and_mid_char_offset() {
        let content = "label = \"Xin chào\"\ninvalid = [";
        let line_two_start = content.find("invalid").unwrap();
        assert_eq!(offset_to_line_col(content, line_two_start), (2, 1));
        // Mid-char byte inside 'à' should floor cleanly without panicking.
        let mid_char = content.find('à').unwrap() + 1;
        let (line, col) = offset_to_line_col(content, mid_char);
        assert_eq!(line, 1);
        assert!(col > 1);
    }
}
