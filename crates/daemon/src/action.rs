use std::{
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{OnceLock, mpsc},
    time::Duration,
};

use config::{
    key_binding::KeyBinding,
    model::{ActionNode, ChordNode, Config},
};

pub(crate) fn parse_key_path(keys: &str) -> Result<Vec<KeyBinding>, String> {
    let parts: Vec<&str> = keys
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("empty key path".into());
    }
    parts
        .into_iter()
        .map(|part| KeyBinding::parse(part).map_err(|err| format!("invalid key '{part}': {err}")))
        .collect()
}

pub(crate) fn resolve_action_path(config: &Config, path: &[KeyBinding]) -> Option<ActionNode> {
    if path.is_empty() {
        return None;
    }
    let mut current_map = &config.keys;
    for (idx, key) in path.iter().enumerate() {
        let node = current_map.get(key)?;
        if idx + 1 == path.len() {
            return match node {
                ChordNode::Action(action) => Some(action.clone()),
                _ => None,
            };
        }
        match node {
            ChordNode::Group(group) => current_map = &group.children,
            _ => return None,
        }
    }
    None
}

pub(crate) fn interpolate_shell_param(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    let mut rest = command;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    while let Some(start) = rest.find("{input") {
        let prefix = &rest[..start];
        for ch in prefix.chars() {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' if !in_single => escaped = true,
                '\'' if !in_double => in_single = !in_single,
                '"' if !in_single => in_double = !in_double,
                _ => {}
            }
        }
        out.push_str(prefix);

        let after = &rest[start + "{input".len()..];
        let matched_tail = if let Some(tail) = after.strip_prefix('}') {
            Some(tail)
        } else if let Some(after_colon) = after.strip_prefix(':')
            && let Some(end) = after_colon.find('}')
        {
            Some(&after_colon[end + 1..])
        } else {
            None
        };

        if !escaped
            && let Some(tail) = matched_tail
        {
            if in_single {
                out.push_str("'\"${1}\"'");
            } else if in_double {
                out.push_str("${1}");
            } else {
                out.push_str("\"${1}\"");
            }
            rest = tail;
        } else {
            escaped = false;
            out.push_str("{input");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

const REAP_POLL_INTERVAL: Duration = Duration::from_secs(2);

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

fn spawn_detached_shell(cmd_str: &str, input: Option<&str>) -> Result<(), String> {
    let mut command = Command::new("sh");
    command.arg("-c").arg(cmd_str);
    if let Some(val) = input {
        command.arg("--").arg(val);
    }
    command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let child = command
        .spawn()
        .map_err(|err| format!("failed to spawn command '{cmd_str}': {err}"))?;

    let _ = child_reaper().send(child);
    Ok(())
}

pub(crate) fn execute_action_command(
    action: &ActionNode,
    input: Option<&str>,
) -> Result<(), String> {
    let raw = action.command.trim();
    let Some(shell_cmd) = raw.strip_prefix("cmd:") else {
        return Err(format!("unsupported action prefix in daemon: '{raw}'"));
    };
    let cmd_str = match input {
        Some(_) => interpolate_shell_param(shell_cmd),
        None => shell_cmd.to_string(),
    };
    if cmd_str.trim().is_empty() {
        return Err("empty action command".into());
    }
    spawn_detached_shell(&cmd_str, input)
}
