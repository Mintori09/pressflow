use std::path::PathBuf;

pub mod action;
pub mod error;
pub mod key_binding;
pub mod model;
pub mod validate;
pub mod watcher;

pub use error::{ConfigError, KeyBindingError};
pub use validate::{Colors, Diagnostic, ValidateReport, validate};
pub use watcher::{ConfigHealth, ConfigManager};

pub fn user_config_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("pressflow/config.toml");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config/pressflow/config.toml")
}

pub fn default_config_path() -> PathBuf {
    if cfg!(debug_assertions) {
        return PathBuf::from("examples/config.example.toml");
    }
    user_config_path()
}
