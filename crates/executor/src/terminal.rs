use std::env;
use std::path::Path;

use pressflow_core::ExecutionError;

use crate::spawner;

const AUTO_TERMINALS: &[&str] = &[
    "kitty",
    "alacritty",
    "foot",
    "wezterm",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "xterm",
];

fn resolve_terminal_in_env(env_term: &str) -> Option<String> {
    let env_term = env_term.trim();
    if !env_term.is_empty() && spawner::is_executable_in_path(env_term) {
        return Some(env_term.to_string());
    }
    None
}

pub fn resolve_terminal(default_terminal: &str) -> Result<String, ExecutionError> {
    let trimmed = default_terminal.trim();
    if trimmed.is_empty() {
        return Err(ExecutionError::CommandFailed(
            "default_terminal is empty".into(),
        ));
    }

    if !trimmed.eq_ignore_ascii_case("auto") {
        return Ok(trimmed.to_string());
    }

    if let Ok(env_term) = env::var("TERMINAL")
        && let Some(resolved) = resolve_terminal_in_env(&env_term)
    {
        return Ok(resolved);
    }

    for candidate in AUTO_TERMINALS {
        if spawner::is_executable_in_path(candidate) {
            return Ok((*candidate).to_string());
        }
    }

    Err(ExecutionError::CommandFailed(
        "no supported terminal found for default_terminal = \"auto\"".into(),
    ))
}

pub fn build_terminal_command_with_input(
    default_terminal: &str,
    command: &str,
    input: Option<&str>,
) -> Result<(String, Vec<String>), ExecutionError> {
    let terminal = resolve_terminal(default_terminal)?;
    let bin_name = Path::new(&terminal)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(terminal.as_str());

    let mut args = match bin_name {
        "gnome-terminal" => vec!["--".into(), "sh".into(), "-c".into(), command.into()],
        _ => vec!["-e".into(), "sh".into(), "-c".into(), command.into()],
    };
    // Note: some legacy terminals (e.g. older xfce4-terminal / xterm builds)
    // may handle `-e` followed by multiple argv elements inconsistently.
    if let Some(val) = input {
        args.push("--".into());
        args.push(val.into());
    }

    Ok((terminal, args))
}

pub fn build_terminal_command(
    default_terminal: &str,
    command: &str,
) -> Result<(String, Vec<String>), ExecutionError> {
    build_terminal_command_with_input(default_terminal, command, None)
}

pub fn spawn_in_terminal_with_input(
    default_terminal: &str,
    command: &str,
    input: Option<&str>,
) -> Result<(), ExecutionError> {
    let (terminal, args) = build_terminal_command_with_input(default_terminal, command, input)?;
    spawner::spawn_program(&terminal, &args)
}

pub fn spawn_in_terminal(default_terminal: &str, command: &str) -> Result<(), ExecutionError> {
    spawn_in_terminal_with_input(default_terminal, command, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_terminal_command_rejects_empty_terminal() {
        let result = build_terminal_command("   ", "ls");
        assert!(matches!(result, Err(ExecutionError::CommandFailed(_))));
    }

    #[test]
    fn build_terminal_command_uses_dash_e_for_kitty_and_alacritty() {
        let (prog, args) = build_terminal_command("kitty", "echo hi").unwrap();
        assert_eq!(prog, "kitty");
        assert_eq!(args, vec!["-e", "sh", "-c", "echo hi"]);

        let (prog, args) = build_terminal_command("alacritty", "echo hi").unwrap();
        assert_eq!(prog, "alacritty");
        assert_eq!(args, vec!["-e", "sh", "-c", "echo hi"]);
    }

    #[test]
    fn build_terminal_command_uses_double_dash_for_gnome_terminal() {
        let (prog, args) = build_terminal_command("gnome-terminal", "echo hi").unwrap();
        assert_eq!(prog, "gnome-terminal");
        assert_eq!(args, vec!["--", "sh", "-c", "echo hi"]);
    }

    #[test]
    fn build_terminal_command_fallback_uses_dash_e() {
        let (prog, args) = build_terminal_command("my-custom-term", "top").unwrap();
        assert_eq!(prog, "my-custom-term");
        assert_eq!(args, vec!["-e", "sh", "-c", "top"]);
    }

    #[test]
    fn build_terminal_command_with_input_appends_double_dash_and_arg() {
        let (prog, args) =
            build_terminal_command_with_input("kitty", "echo \"$1\"", Some("hello")).unwrap();
        assert_eq!(prog, "kitty");
        assert_eq!(args, vec!["-e", "sh", "-c", "echo \"$1\"", "--", "hello"]);

        let (prog, args) =
            build_terminal_command_with_input("gnome-terminal", "echo \"$1\"", Some("hello"))
                .unwrap();
        assert_eq!(prog, "gnome-terminal");
        assert_eq!(args, vec!["--", "sh", "-c", "echo \"$1\"", "--", "hello"]);
    }
}
