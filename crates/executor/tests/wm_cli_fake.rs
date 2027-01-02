use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

use config::action::WmAction;
use executor::{
    wm_adapter::WmAdapter, wm_hyprland::HyprlandAdapter, wm_niri::NiriAdapter, wm_sway::SwayAdapter,
};
use pressflow_core::ExecutionError;

static PATH_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("pressflow-wm-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_fake_bin(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).unwrap();
}

struct PathGuard(std::ffi::OsString);

impl Drop for PathGuard {
    fn drop(&mut self) {
        unsafe { env::set_var("PATH", &self.0) };
    }
}

fn with_fake_path<T>(dir: &Path, f: impl FnOnce() -> T) -> T {
    let _guard = PATH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let orig_path = env::var_os("PATH").unwrap_or_default();
    let new_path = format!("{}:{}", dir.display(), orig_path.to_string_lossy());
    let _restore = PathGuard(orig_path);
    // SAFETY: serialized via PATH_LOCK in integration tests.
    unsafe { env::set_var("PATH", &new_path) };
    f()
}

fn read_args(log_path: &Path) -> Vec<String> {
    fs::read_to_string(log_path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn hyprland_fake_cli_handles_args_ok_stdout_error_and_exit_code() {
    let dir = temp_dir("hyprland");
    let log = dir.join("args.log");
    let adapter = HyprlandAdapter::new();

    write_fake_bin(
        &dir,
        "hyprctl",
        &format!(
            "printf '%s\\n' \"$@\" > \"{}\"\necho ok\nexit 0",
            log.display()
        ),
    );
    with_fake_path(&dir, || {
        adapter.execute(WmAction::ToggleFloating).unwrap();
        assert_eq!(read_args(&log), ["dispatch", "togglefloating", "active"]);

        adapter.execute(WmAction::ResizeShrinkWidth).unwrap();
        assert_eq!(
            read_args(&log),
            ["dispatch", "--", "resizeactive", "-40", "0"]
        );
    });

    write_fake_bin(&dir, "hyprctl", "echo 'Invalid dispatcher'\nexit 0");
    let err = with_fake_path(&dir, || adapter.execute(WmAction::FocusLeft).unwrap_err());
    assert!(
        matches!(err, ExecutionError::CommandFailed(msg) if msg.contains("Invalid dispatcher"))
    );

    write_fake_bin(&dir, "hyprctl", "echo 'boom' >&2\nexit 1");
    let err = with_fake_path(&dir, || adapter.execute(WmAction::FocusLeft).unwrap_err());
    assert!(matches!(err, ExecutionError::CommandFailed(msg) if msg.contains("boom")));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sway_fake_cli_handles_single_compound_arg_and_error_exit() {
    let dir = temp_dir("sway");
    let log = dir.join("args.log");
    let adapter = SwayAdapter::new();

    write_fake_bin(
        &dir,
        "swaymsg",
        &format!("printf '%s\\n' \"$@\" > \"{}\"\nexit 0", log.display()),
    );
    with_fake_path(&dir, || {
        adapter.execute(WmAction::SwitchToDesktop(2)).unwrap();
        assert_eq!(
            read_args(&log),
            ["workspace", "--no-auto-back-and-forth", "number", "2"]
        );

        adapter.execute(WmAction::SwitchLastDesktop).unwrap();
        assert_eq!(read_args(&log), ["workspace", "back_and_forth"]);

        adapter.execute(WmAction::MoveToDesktop(2)).unwrap();
        assert_eq!(
            read_args(&log),
            ["move container to workspace number 2; workspace --no-auto-back-and-forth number 2"]
        );
    });

    write_fake_bin(&dir, "swaymsg", "echo 'sway err' >&2\nexit 2");
    let err = with_fake_path(&dir, || adapter.execute(WmAction::FocusLeft).unwrap_err());
    assert!(matches!(err, ExecutionError::CommandFailed(msg) if msg.contains("sway err")));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn niri_fake_cli_handles_negative_resize_focus_false_and_unsupported() {
    let dir = temp_dir("niri");
    let log = dir.join("args.log");
    let adapter = NiriAdapter::new();

    write_fake_bin(
        &dir,
        "niri",
        &format!("printf '%s\\n' \"$@\" > \"{}\"\nexit 0", log.display()),
    );
    with_fake_path(&dir, || {
        adapter.execute(WmAction::ResizeShrinkWidth).unwrap();
        assert_eq!(
            read_args(&log),
            ["msg", "action", "set-column-width", "--", "-10%"]
        );

        adapter.execute(WmAction::MoveToDesktopSilent(2)).unwrap();
        assert_eq!(
            read_args(&log),
            [
                "msg",
                "action",
                "move-window-to-workspace",
                "--focus",
                "false",
                "2"
            ]
        );

        let err = adapter.execute(WmAction::MoveLastDesktop).unwrap_err();
        assert!(matches!(err, ExecutionError::Unsupported(_)));
    });

    write_fake_bin(
        &dir,
        "niri",
        "echo \"unexpected argument '--focus'\" >&2\nexit 2",
    );
    let err = with_fake_path(&dir, || {
        adapter
            .execute(WmAction::MoveToDesktopSilent(2))
            .unwrap_err()
    });
    assert!(
        matches!(err, ExecutionError::CommandFailed(msg) if msg.contains("unexpected argument '--focus'"))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wm_cli_timeout_kills_hung_process() {
    let _guard = PATH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let err = executor::wm_adapter::run_cli_with_timeout(
        "sleep",
        &["10".into()],
        std::time::Duration::from_millis(50),
    )
    .unwrap_err();
    assert!(matches!(err, ExecutionError::CommandFailed(msg) if msg.contains("timed out")));
}

#[test]
fn wm_cli_drains_large_output_without_deadlock() {
    let _guard = PATH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (ok, stdout, _stderr) = executor::wm_adapter::run_cli_with_timeout(
        "sh",
        &["-c".into(), "head -c 131072 /dev/zero | tr '\\0' a".into()],
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    assert!(ok);
    assert_eq!(stdout.len(), 131_072);
}

#[test]
fn wm_cli_times_out_when_descendant_holds_pipe_open() {
    let _guard = PATH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let start = std::time::Instant::now();
    let err = executor::wm_adapter::run_cli_with_timeout(
        "sh",
        &["-c".into(), "sleep 5 & exit 0".into()],
        std::time::Duration::from_millis(150),
    )
    .unwrap_err();
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "timeout drain took too long: {:?}",
        start.elapsed()
    );
    assert!(matches!(err, ExecutionError::CommandFailed(msg) if msg.contains("timed out")));
}
