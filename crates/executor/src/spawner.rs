use std::{
    env,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{OnceLock, mpsc},
    time::Duration,
};

use pressflow_core::ExecutionError;

const REAP_POLL_INTERVAL: Duration = Duration::from_secs(2);

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub(crate) fn is_executable_in_path(name: &str) -> bool {
    let path = Path::new(name);
    if path.is_absolute() {
        return is_executable_file(path);
    }

    let Some(paths) = env::var_os("PATH") else {
        return false;
    };

    env::split_paths(&paths).any(|dir| is_executable_file(&dir.join(name)))
}

fn child_reaper() -> &'static mpsc::Sender<Child> {
    static REAPER: OnceLock<mpsc::Sender<Child>> = OnceLock::new();
    REAPER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Child>();
        std::thread::spawn(move || {
            let mut children: Vec<Child> = Vec::new();
            loop {
                while let Ok(child) = rx.try_recv() {
                    children.push(child);
                }
                children.retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_)) | Err(_)));
                if children.is_empty() {
                    match rx.recv() {
                        Ok(child) => children.push(child),
                        Err(_) => break,
                    }
                } else if let Ok(child) = rx.recv_timeout(REAP_POLL_INTERVAL) {
                    children.push(child);
                }
            }
        });
        tx
    })
}

#[must_use]
pub(crate) fn build_shell_command_with_input(command: &str, input: Option<&str>) -> Command {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(command);
    if let Some(val) = input {
        cmd.arg("--").arg(val);
    }
    configure_detached(&mut cmd);
    cmd
}

#[cfg(test)]
#[must_use]
pub(crate) fn build_shell_command(command: &str) -> Command {
    build_shell_command_with_input(command, None)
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

fn spawn_and_reap(cmd: &mut Command, description: &str) -> Result<(), ExecutionError> {
    let child = cmd
        .spawn()
        .map_err(|err| ExecutionError::CommandFailed(format!("failed to spawn {description}: {err}")))?;
    if child_reaper().send(child).is_err() {
        eprintln!("[executor] child reaper channel closed");
    }
    Ok(())
}

pub fn spawn_shell_with_input(command: &str, input: Option<&str>) -> Result<(), ExecutionError> {
    let mut cmd = build_shell_command_with_input(command, input);
    spawn_and_reap(&mut cmd, &format!("shell command '{command}'"))
}

pub fn spawn_shell(command: &str) -> Result<(), ExecutionError> {
    spawn_shell_with_input(command, None)
}

pub fn spawn_program(program: &str, args: &[String]) -> Result<(), ExecutionError> {
    let mut cmd = build_program_command(program, args);
    spawn_and_reap(&mut cmd, &format!("'{program}'"))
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
    fn build_shell_command_with_input_appends_double_dash_and_arg() {
        let cmd = build_shell_command_with_input("echo \"$1\"", Some("hello world"));
        assert_eq!(cmd.get_program(), "sh");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, vec!["-c", "echo \"$1\"", "--", "hello world"]);
    }

    #[test]
    fn build_shell_command_without_input_omits_extra_args() {
        let cmd = build_shell_command_with_input("echo hi", None);
        assert_eq!(cmd.get_program(), "sh");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, vec!["-c", "echo hi"]);
    }

    #[test]
    fn build_program_command_preserves_program_and_args() {
        let args = vec![
            "-e".to_string(),
            "sh".to_string(),
            "-c".to_string(),
            "ls".to_string(),
        ];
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
