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
