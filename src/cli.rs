use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "pressflow", about = "linux key-chord launcher and HUD daemon")]
pub struct Args {
    /// Override default config.toml path
    #[arg(short, long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Start the Pressflow daemon
    Daemon,
    /// Toggle HUD visibility
    Toggle,
    /// Open HUD
    Show,
    /// Close HUD
    Hide,
    /// Check whether the daemon is running
    Status,
    /// Ask the daemon to reload configuration
    Reload,
    /// Gracefully stop the running daemon
    Quit,
    /// Run an action directly by key path without opening HUD
    Run {
        /// Key path segments to execute (e.g. `a b`)
        #[arg(required = true)]
        keys: Vec<String>,
    },
    /// Open HUD directly at a group key path
    Open {
        /// Close HUD if already open at this key path
        #[arg(short, long)]
        toggle: bool,
        /// Group key path segments to open (e.g. `g x`)
        #[arg(required = true)]
        keys: Vec<String>,
    },
    /// Validate configuration file
    Check { path: Option<PathBuf> },
    /// Create a default configuration file
    Init {
        /// Overwrite existing configuration file
        #[arg(short, long)]
        force: bool,
    },
    /// Diagnose environment, configuration, daemon, and runtime tools
    Doctor,
    /// Open settings window
    #[command(visible_alias = "preferences")]
    Settings,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_run_keys() {
        let args = Args::try_parse_from(["pressflow", "run", "a", "b"]).expect("valid cli args");
        assert!(matches!(
            args.command,
            Some(Commands::Run { keys }) if keys == ["a", "b"]
        ));
    }

    #[test]
    fn parses_open_keys_and_toggle() {
        let args = Args::try_parse_from(["pressflow", "open", "--toggle", "g", "x"])
            .expect("valid cli args");
        assert!(matches!(
            args.command,
            Some(Commands::Open { toggle: true, keys }) if keys == ["g", "x"]
        ));

        let args_short =
            Args::try_parse_from(["pressflow", "open", "-t", "g"]).expect("valid cli args");
        assert!(matches!(
            args_short.command,
            Some(Commands::Open { toggle: true, keys }) if keys == ["g"]
        ));

        let args_no_toggle =
            Args::try_parse_from(["pressflow", "open", "g"]).expect("valid cli args");
        assert!(matches!(
            args_no_toggle.command,
            Some(Commands::Open { toggle: false, keys }) if keys == ["g"]
        ));
    }

    #[test]
    fn run_and_open_require_keys() {
        assert!(Args::try_parse_from(["pressflow", "run"]).is_err());
        assert!(Args::try_parse_from(["pressflow", "open"]).is_err());
        assert!(Args::try_parse_from(["pressflow", "open", "--toggle"]).is_err());
    }
}
