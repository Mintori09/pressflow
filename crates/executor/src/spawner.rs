use std::process::{Command, Stdio};

use pressflow_core::ExecutionError;

#[must_use]
pub(crate) fn build_shell_command(command: &str) -> Command {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(command);
    configure_detached(&mut cmd);
    cmd
}

#[must_use]
pub(crate) fn build_program_command(program: &str, args: &[String]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args);
    configure_detached(&mut cmd);
    cmd
}

fn configure_detached(cmd: &mut Command) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
}

pub fn spawn_shell(command: &str) -> Result<(), ExecutionError> {
    let mut cmd = build_shell_command(command);
    cmd.spawn()
        .map(|_| ())
        .map_err(|err| ExecutionError::CommandFailed(format!("failed to spawn shell command '{command}': {err}")))
}

pub fn spawn_program(program: &str, args: &[String]) -> Result<(), ExecutionError> {
    let mut cmd = build_program_command(program, args);
    cmd.spawn()
        .map(|_| ())
        .map_err(|err| ExecutionError::CommandFailed(format!("failed to spawn '{program}': {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_shell_command_uses_sh_c() {
        let cmd = build_shell_command("echo hello");
        assert_eq!(cmd.get_program(), "sh");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, vec!["-c", "echo hello"]);
    }

    #[test]
    fn build_program_command_preserves_program_and_args() {
        let args = vec!["-e".to_string(), "sh".to_string(), "-c".to_string(), "ls".to_string()];
        let cmd = build_program_command("kitty", &args);
        assert_eq!(cmd.get_program(), "kitty");
        let got: Vec<_> = cmd.get_args().collect();
        assert_eq!(got, vec!["-e", "sh", "-c", "ls"]);
    }

    #[test]
    fn spawn_shell_succeeds_for_true() {
        assert!(spawn_shell("true").is_ok());
    }

    #[test]
    fn spawn_program_fails_for_missing_binary() {
        let result = spawn_program("pressflow-nonexistent-binary-xyz", &[]);
        assert!(matches!(result, Err(ExecutionError::CommandFailed(_))));
    }
}
