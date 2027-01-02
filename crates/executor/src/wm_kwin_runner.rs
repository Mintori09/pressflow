#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use pressflow_core::ExecutionError;
use zbus::blocking::Connection;

static SCRIPT_COUNTER: AtomicU64 = AtomicU64::new(1);

struct KWinScriptGuard<'a> {
    conn: &'a Connection,
    path: PathBuf,
    temp_dir: Option<PathBuf>,
    plugin_name: String,
    loaded: bool,
    unload_on_drop: bool,
}

impl Drop for KWinScriptGuard<'_> {
    fn drop(&mut self) {
        if self.loaded && self.unload_on_drop {
            let _ = self.conn.call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                "unloadScript",
                &(self.plugin_name.as_str(),),
            );
        }
        let _ = fs::remove_file(&self.path);
        if let Some(dir) = &self.temp_dir {
            let _ = fs::remove_dir(dir);
        }
    }
}

fn create_script_dir(id: u64, pid: u32) -> Result<(PathBuf, Option<PathBuf>), ExecutionError> {
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
        let base_dir = PathBuf::from(dir).join("pressflow");
        let mut dir_builder = fs::DirBuilder::new();
        dir_builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir_builder.mode(0o700);
        }
        dir_builder.create(&base_dir).map_err(|err| {
            ExecutionError::CommandFailed(format!("failed to create {}: {err}", base_dir.display()))
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::symlink_metadata(&base_dir).map_err(|err| {
                ExecutionError::CommandFailed(format!(
                    "failed to stat {}: {err}",
                    base_dir.display()
                ))
            })?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(ExecutionError::CommandFailed(format!(
                    "script dir {} is not a real directory",
                    base_dir.display()
                )));
            }
            if (meta.permissions().mode() & 0o077) != 0 {
                return Err(ExecutionError::CommandFailed(format!(
                    "script dir {} has insecure permissions",
                    base_dir.display()
                )));
            }
        }
        return Ok((base_dir, None));
    }

    let fallback = env::temp_dir().join(format!("pressflow-{pid}-{id}"));
    let mut dir_builder = fs::DirBuilder::new();
    dir_builder.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir_builder.mode(0o700);
    }
    dir_builder.create(&fallback).map_err(|err| {
        ExecutionError::CommandFailed(format!(
            "failed to create private temp dir {}: {err}",
            fallback.display()
        ))
    })?;
    Ok((fallback.clone(), Some(fallback)))
}

pub(super) fn run_kwin_script(conn: &Connection, script: &str) -> Result<(), ExecutionError> {
    run_kwin_script_inner(conn, script, true).map(|_| ())
}

/// Loads and runs a KWin script that keeps listening for signals after its initial
/// run (for example a `workspace.windowActivated` observer). The caller owns the
/// returned plugin name and must unload it via `unloadScript` when done.
pub(super) fn load_persistent_kwin_script(
    conn: &Connection,
    script: &str,
) -> Result<String, ExecutionError> {
    run_kwin_script_inner(conn, script, false)
}

fn run_kwin_script_inner(
    conn: &Connection,
    script: &str,
    unload_on_drop: bool,
) -> Result<String, ExecutionError> {
    let id = SCRIPT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let (base_dir, temp_dir) = create_script_dir(id, pid)?;

    let plugin_name = format!("pressflow-wm-{pid}-{id}");
    let path = base_dir.join(format!("kwin-{pid}-{id}.js"));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts.open(&path).map_err(|err| {
        if let Some(dir) = &temp_dir {
            let _ = fs::remove_dir(dir);
        }
        ExecutionError::CommandFailed(format!("failed to create KWin script: {err}"))
    })?;

    let mut guard = KWinScriptGuard {
        conn,
        path: path.clone(),
        temp_dir,
        plugin_name: plugin_name.clone(),
        loaded: false,
        unload_on_drop: true,
    };

    file.write_all(script.as_bytes()).map_err(|err| {
        ExecutionError::CommandFailed(format!("failed to write KWin script: {err}"))
    })?;

    let path_str = path.to_string_lossy();
    // Mark loaded before loadScript so Drop still attempts unloadScript on timeout or
    // unparsable-reply errors where KWin may have already registered plugin_name.
    guard.loaded = true;
    let reply = conn
        .call_method(
            Some("org.kde.KWin"),
            "/Scripting",
            Some("org.kde.kwin.Scripting"),
            "loadScript",
            &(path_str.as_ref(), plugin_name.as_str()),
        )
        .map_err(|err| ExecutionError::CommandFailed(format!("KWin loadScript failed: {err}")))?;

    let script_id: i32 = reply
        .body()
        .deserialize()
        .map_err(|err| ExecutionError::CommandFailed(format!("invalid loadScript reply: {err}")))?;
    if script_id < 0 {
        guard.loaded = false;
        return Err(ExecutionError::CommandFailed(
            "KWin loadScript returned -1".into(),
        ));
    }

    let obj_path = format!("/Scripting/Script{script_id}");
    conn.call_method(
        Some("org.kde.KWin"),
        obj_path.as_str(),
        Some("org.kde.kwin.Script"),
        "run",
        &(),
    )
    .map_err(|err| ExecutionError::CommandFailed(format!("KWin Script.run failed: {err}")))?;
    if !unload_on_drop {
        guard.unload_on_drop = false;
    }
    Ok(plugin_name)
}
