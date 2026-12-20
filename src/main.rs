mod settings;

use clap::Parser;
use config::{default_config_path, model::Config};
use pressflow::cli::{Args, Commands};

fn main() {
    let cli = Args::parse();

    match cli.command {
        Some(Commands::Toggle) => {
            print!("toggle");
        }
        Some(Commands::Show) => {
            print!("Show");
        }
        Some(Commands::Hide) => {
            print!("Hide");
        }
        Some(Commands::Check { path }) => {
            if Config::validate(path.unwrap_or_else(default_config_path)).is_err() {
                std::process::exit(1);
            }
        }
        Some(Commands::Settings) => {
            if let Err(err) = settings::open_settings() {
                eprintln!("Failed to open settings window: {err}");
                std::process::exit(1);
            }
        }
        _ => {
            print!("None")
        }
    }
}
