use clap::Parser;
use pressflow::{
    cli::{Args, Commands},
    config::{default_config_path, model::Config},
};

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
            let target = path.unwrap_or_else(default_config_path);
            let _ = Config::validate(target);
        }
        Some(Commands::Settings) => {
            print!("Settings")
        }
        _ => {
            print!("None")
        }
    }
}
