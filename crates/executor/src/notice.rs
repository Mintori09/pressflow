use pressflow_core::ExecutionError;

use crate::spawner;

const NOTIFY_SEND_BIN: &str = "notify-send";
const APP_NAME: &str = "Pressflow";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}

impl Urgency {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::Critical => "critical",
        }
    }
}

#[must_use]
fn build_notify_send_args(summary: &str, body: &str, urgency: Urgency) -> Vec<String> {
    vec![
        "--app-name".into(),
        APP_NAME.into(),
        "--urgency".into(),
        urgency.as_str().into(),
        "--".into(),
        summary.into(),
        body.into(),
    ]
}

pub fn send(summary: &str, body: &str, urgency: Urgency) -> Result<(), ExecutionError> {
    if !spawner::is_executable_in_path(NOTIFY_SEND_BIN) {
        return Err(ExecutionError::CommandFailed(
            "notify-send not found in PATH".into(),
        ));
    }
    let args = build_notify_send_args(summary, body, urgency);
    spawner::spawn_program(NOTIFY_SEND_BIN, &args)
}

fn notify(summary: &str, body: &str, urgency: Urgency, prefix: &str) {
    if let Err(err) = send(summary, body, urgency) {
        eprintln!("[notice] {prefix}{summary}: {body} ({err})");
    }
}

pub fn notify_info(summary: &str, body: &str) {
    notify(summary, body, Urgency::Normal, "");
}

pub fn notify_error(summary: &str, body: &str) {
    notify(summary, body, Urgency::Critical, "ERROR ");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_args_for_all_urgencies() {
        assert_eq!(
            build_notify_send_args("Hello", "World", Urgency::Low),
            vec![
                "--app-name",
                "Pressflow",
                "--urgency",
                "low",
                "--",
                "Hello",
                "World",
            ]
        );
        assert_eq!(
            build_notify_send_args("Info", "Body", Urgency::Normal),
            vec![
                "--app-name",
                "Pressflow",
                "--urgency",
                "normal",
                "--",
                "Info",
                "Body",
            ]
        );
        assert_eq!(
            build_notify_send_args("Fail", "Reason", Urgency::Critical),
            vec![
                "--app-name",
                "Pressflow",
                "--urgency",
                "critical",
                "--",
                "Fail",
                "Reason",
            ]
        );
    }

    #[test]
    fn build_args_guards_leading_dash_summary() {
        let args = build_notify_send_args("--weird", "msg", Urgency::Normal);
        assert_eq!(args[4], "--");
        assert_eq!(args[5], "--weird");
        assert_eq!(args[6], "msg");
    }
}
