use std::process::ExitCode;

use clap::Parser;
use config::{default_config_path, model::Config};
use ipc::socket::{IpcCommand, default_socket_runtime, send_socket_command};
use pressflow::cli::{Args, Commands};

fn dispatch_ipc(cmd: IpcCommand) -> ExitCode {
    let sock_path = default_socket_runtime();
    let is_status = matches!(cmd, IpcCommand::Status);

    match send_socket_command(&sock_path, cmd) {
        Err(e) => {
            if is_status {
                println!("not running");
            } else {
                eprintln!("Error: pressflow daemon is not running ({e})");
            }
            ExitCode::from(1)
        }
        Ok(resp) if resp.starts_with("ERR:") => {
            eprintln!("{resp}");
            ExitCode::from(1)
        }
        Ok(_) => {
            if is_status {
                println!("running");
            }
            ExitCode::SUCCESS
        }
    }
}

fn main() -> ExitCode {
    let cli = Args::parse();

    match cli.command {
        None | Some(Commands::Daemon) => {
            if let Err(err) = daemon::run(cli.config) {
                eprintln!("{err}");
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Some(Commands::Toggle) => dispatch_ipc(IpcCommand::Toggle),
        Some(Commands::Show) => dispatch_ipc(IpcCommand::Show),
        Some(Commands::Hide) => dispatch_ipc(IpcCommand::Hide),
        Some(Commands::Status) => dispatch_ipc(IpcCommand::Status),
        Some(Commands::Reload) => dispatch_ipc(IpcCommand::Reload),
        Some(Commands::Quit) => dispatch_ipc(IpcCommand::Quit),
        Some(Commands::Run { keys }) => dispatch_ipc(IpcCommand::RunPath {
            keys: keys.join(" "),
        }),
        Some(Commands::Open { toggle, keys }) => dispatch_ipc(IpcCommand::OpenPath {
            keys: keys.join(" "),
            toggle,
        }),
        Some(Commands::Check { path }) => {
            let target = path.or(cli.config).unwrap_or_else(default_config_path);
            if Config::validate(target).is_err() {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Some(Commands::Init { force }) => {
            let target = cli.config.unwrap_or_else(config::user_config_path);
            match pressflow::init::init_config(&target, force) {
                Ok(()) => {
                    println!("Created default configuration at '{}'", target.display());
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("Error: {err}");
                    ExitCode::from(1)
                }
            }
        }
        Some(Commands::Doctor) => {
            let target = cli.config.unwrap_or_else(default_config_path);
            pressflow::doctor::run_doctor(target)
        }
        Some(Commands::Settings) => {
            if let Err(err) = settings::open_settings(cli.config) {
                eprintln!("Failed to open settings window: {err}");
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
    }
}
