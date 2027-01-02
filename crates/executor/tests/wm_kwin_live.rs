//! Live E2E test suite for `KWinAdapter` against a real `kwin_wayland` session
//! (e.g. `kwin_wayland --virtual` or a KDE Plasma 6 VM).
//!
//! Marked `#[ignore]` so regular `cargo test` never touches the host desktop.
//! Run inside a virtual/VM KWin session with:
//!   cargo test -p executor --test wm_kwin_live -- --ignored --nocapture

use std::{
    env, fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

static PROBE_STEP: AtomicU32 = AtomicU32::new(1);

use config::action::WmAction;
use executor::{wm_adapter::WmAdapter, wm_kwin::KWinAdapter};
use zbus::{blocking::Connection, interface};

#[derive(Debug, Clone)]
struct WindowState {
    caption: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    desktop: u32,
    desktop_count: u32,
}

struct ProbeService {
    tx: mpsc::Sender<String>,
}

#[interface(name = "org.pressflow.KWinProbe")]
impl ProbeService {
    #[zbus(name = "report")]
    fn report(&self, payload: &str) {
        let _ = self.tx.send(payload.to_owned());
    }
}

fn pressflow_runtime_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(|dir| PathBuf::from(dir).join("pressflow"))
        .unwrap_or_else(|| env::temp_dir().join(format!("pressflow-{}", std::process::id())))
}

struct ProbeScriptGuard<'a> {
    conn: &'a Connection,
    dir: PathBuf,
    script_path: PathBuf,
    plugin_name: String,
    loaded: bool,
}

impl Drop for ProbeScriptGuard<'_> {
    fn drop(&mut self) {
        if self.loaded {
            let _ = self.conn.call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                "unloadScript",
                &(self.plugin_name.as_str(),),
            );
        }
        let _ = fs::remove_file(&self.script_path);
        let _ = fs::remove_dir(&self.dir);
    }
}

fn probe_window_state(conn: &Connection, rx: &mpsc::Receiver<String>, step: u32) -> WindowState {
    let dir = env::temp_dir().join(format!("pressflow-probe-{}-{step}", std::process::id()));
    let mut dir_builder = fs::DirBuilder::new();
    dir_builder.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir_builder.mode(0o700);
    }
    let _ = fs::remove_dir_all(&dir);
    dir_builder.create(&dir).expect("create private probe dir");
    let script_path = dir.join("probe.js");
    let plugin_name = format!("pressflow-probe-{}-{step}", std::process::id());
    let mut guard = ProbeScriptGuard {
        conn,
        dir,
        script_path: script_path.clone(),
        plugin_name: plugin_name.clone(),
        loaded: false,
    };
    let js = r#"
const w = workspace.activeWindow;
const d = workspace.currentDesktop;
const desktops = workspace.desktops || [];
const dIdx = desktops.indexOf(d) + 1;
const count = desktops.length;
const parts = w
  ? [
      String(w.caption || "").replace(/\|/g, " "),
      Math.round(w.frameGeometry.x),
      Math.round(w.frameGeometry.y),
      Math.round(w.frameGeometry.width),
      Math.round(w.frameGeometry.height),
      dIdx,
      count,
    ]
  : ["", 0, 0, 0, 0, dIdx, count];
callDBus("org.pressflow.KWinProbe", "/Probe", "org.pressflow.KWinProbe", "report", parts.join("|"));
"#;
    fs::write(&script_path, js).expect("write probe script");

    guard.loaded = true;
    let script_id: i32 = conn
        .call_method(
            Some("org.kde.KWin"),
            "/Scripting",
            Some("org.kde.kwin.Scripting"),
            "loadScript",
            &(script_path.to_string_lossy().as_ref(), plugin_name.as_str()),
        )
        .expect("loadScript probe")
        .body()
        .deserialize()
        .expect("deserialize script id");
    if script_id < 0 {
        guard.loaded = false;
        panic!("KWin failed to load probe script");
    }

    let obj_path = format!("/Scripting/Script{script_id}");
    conn.call_method(
        Some("org.kde.KWin"),
        obj_path.as_str(),
        Some("org.kde.kwin.Script"),
        "run",
        &(),
    )
    .expect("run probe script");

    let raw = rx
        .recv_timeout(Duration::from_secs(3))
        .expect("timed out waiting for KWin probe callback");

    drop(guard);

    let cols: Vec<&str> = raw.split('|').collect();
    assert_eq!(cols.len(), 7, "unexpected probe payload: {raw}");
    WindowState {
        caption: cols[0].to_owned(),
        x: cols[1].parse().expect("parse x"),
        y: cols[2].parse().expect("parse y"),
        width: cols[3].parse().expect("parse width"),
        height: cols[4].parse().expect("parse height"),
        desktop: cols[5].parse().expect("parse desktop"),
        desktop_count: cols[6].parse().expect("parse desktop_count"),
    }
}

fn ensure_two_desktops(conn: &Connection, current_count: u32) {
    if current_count >= 2 {
        return;
    }
    let _ = conn.call_method(
        Some("org.kde.KWin"),
        "/VirtualDesktopManager",
        Some("org.kde.KWin.VirtualDesktopManager"),
        "createDesktop",
        &(current_count, "Desktop 2"),
    );
    thread::sleep(Duration::from_millis(150));
}

fn has_kglobalaccel(conn: &Connection) -> bool {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &("org.kde.kglobalaccel",),
    )
    .ok()
    .and_then(|msg| msg.body().deserialize::<bool>().ok())
    .unwrap_or(false)
}

#[test]
#[ignore = "requires a live kwin_wayland session (virtual or VM)"]
fn kwin_live_e2e_resize_move_desktops_and_cleanup() {
    let (tx, rx) = mpsc::channel();
    let probe_conn = zbus::blocking::connection::Builder::session()
        .expect("session bus builder")
        .name("org.pressflow.KWinProbe")
        .expect("request probe bus name")
        .serve_at("/Probe", ProbeService { tx })
        .expect("serve /Probe")
        .build()
        .expect("connect probe service");

    let adapter = KWinAdapter::new();
    let probe = |conn: &Connection| {
        let step = PROBE_STEP.fetch_add(1, Ordering::Relaxed);
        probe_window_state(conn, &rx, step)
    };
    let wait_for = |conn: &Connection, pred: &dyn Fn(&WindowState) -> bool| -> WindowState {
        let mut last = probe(conn);
        for _ in 0..40 {
            if pred(&last) {
                return last;
            }
            thread::sleep(Duration::from_millis(50));
            last = probe(conn);
        }
        last
    };

    let initial = wait_for(&probe_conn, &|s| s.width > 0 && s.height > 0);
    assert!(
        initial.width > 0 && initial.height > 0,
        "expected an active window in KWin session, got {initial:?}"
    );

    // 1. ToggleFloating (un-tile / unmaximize) before geometry assertions
    adapter
        .execute(WmAction::ToggleFloating)
        .expect("ToggleFloating");
    thread::sleep(Duration::from_millis(120));
    let before = probe(&probe_conn);

    // 2. Resize + Repeat + Focus preservation
    // Shrink first so windows that open near full-screen width/height have room to grow back.
    for _ in 0..3 {
        adapter
            .execute(WmAction::ResizeShrinkWidth)
            .expect("ResizeShrinkWidth");
    }
    let after_shrink_w = wait_for(&probe_conn, &|s| s.width < before.width);
    assert_eq!(
        after_shrink_w.caption, before.caption,
        "active window changed during repeated ResizeShrinkWidth"
    );
    assert!(
        after_shrink_w.width < before.width,
        "expected width to shrink: before={}, after={}",
        before.width,
        after_shrink_w.width
    );

    for _ in 0..2 {
        adapter
            .execute(WmAction::ResizeGrowWidth)
            .expect("ResizeGrowWidth");
    }
    let after_grow_w = wait_for(&probe_conn, &|s| s.width > after_shrink_w.width);
    assert_eq!(
        after_grow_w.caption, before.caption,
        "active window changed during repeated ResizeGrowWidth"
    );
    assert!(
        after_grow_w.width > after_shrink_w.width,
        "expected width to grow: before={}, after={}",
        after_shrink_w.width,
        after_grow_w.width
    );

    for _ in 0..2 {
        adapter
            .execute(WmAction::ResizeShrinkHeight)
            .expect("ResizeShrinkHeight");
    }
    let after_shrink_h = wait_for(&probe_conn, &|s| s.height < after_grow_w.height);
    assert!(
        after_shrink_h.height < after_grow_w.height,
        "expected height to shrink: before={}, after={}",
        after_grow_w.height,
        after_shrink_h.height
    );

    adapter
        .execute(WmAction::ResizeGrowHeight)
        .expect("ResizeGrowHeight");
    let after_grow_h = wait_for(&probe_conn, &|s| s.height > after_shrink_h.height);
    assert!(
        after_grow_h.height > after_shrink_h.height,
        "expected height to grow: before={}, after={}",
        after_shrink_h.height,
        after_grow_h.height
    );

    // 3. Move window (right/left/down/up)
    adapter.execute(WmAction::MoveRight).expect("MoveRight");
    let after_right = wait_for(&probe_conn, &|s| s.x > after_grow_h.x);
    assert!(
        after_right.x > after_grow_h.x,
        "expected x to increase: before={}, after={}",
        after_grow_h.x,
        after_right.x
    );
    adapter.execute(WmAction::MoveLeft).expect("MoveLeft");
    let after_left = wait_for(&probe_conn, &|s| s.x < after_right.x);
    assert!(after_left.x < after_right.x, "expected x to decrease");

    adapter.execute(WmAction::MoveDown).expect("MoveDown");
    let after_down = wait_for(&probe_conn, &|s| s.y > after_left.y);
    assert!(after_down.y > after_left.y, "expected y to increase");
    adapter.execute(WmAction::MoveUp).expect("MoveUp");
    let after_up = wait_for(&probe_conn, &|s| s.y < after_down.y);
    assert!(after_up.y < after_down.y, "expected y to decrease");

    // 4. Desktop switching & moving (ensure >= 2 desktops)
    ensure_two_desktops(&probe_conn, after_up.desktop_count);
    let d_state = probe(&probe_conn);
    assert!(
        d_state.desktop_count >= 2,
        "expected at least 2 desktops for desktop tests, got {}",
        d_state.desktop_count
    );
    {
        adapter
            .execute(WmAction::SwitchToDesktop(1))
            .expect("SwitchToDesktop(1) baseline");
        assert_eq!(probe(&probe_conn).desktop, 1);

        adapter
            .execute(WmAction::SwitchToDesktop(2))
            .expect("SwitchToDesktop(2)");
        assert_eq!(probe(&probe_conn).desktop, 2);

        adapter
            .execute(WmAction::SwitchLastDesktop)
            .expect("SwitchLastDesktop");
        assert_eq!(probe(&probe_conn).desktop, 1);

        adapter
            .execute(WmAction::SwitchNextDesktop)
            .expect("SwitchNextDesktop");
        assert_eq!(probe(&probe_conn).desktop, 2);

        adapter
            .execute(WmAction::SwitchPrevDesktop)
            .expect("SwitchPrevDesktop");
        assert_eq!(probe(&probe_conn).desktop, 1);

        adapter
            .execute(WmAction::MoveToDesktopSilent(2))
            .expect("MoveToDesktopSilent(2)");
        assert_eq!(
            probe(&probe_conn).desktop,
            1,
            "silent move must not switch current desktop"
        );

        adapter
            .execute(WmAction::SwitchToDesktop(2))
            .expect("SwitchToDesktop(2) after silent move");
        assert_eq!(probe(&probe_conn).desktop, 2);

        adapter
            .execute(WmAction::MoveToDesktop(1))
            .expect("MoveToDesktop(1)");
        assert_eq!(probe(&probe_conn).desktop, 1);

        adapter
            .execute(WmAction::MoveNextDesktop)
            .expect("MoveNextDesktop");
        assert_eq!(probe(&probe_conn).desktop, 2);

        adapter
            .execute(WmAction::MovePrevDesktop)
            .expect("MovePrevDesktop");
        assert_eq!(probe(&probe_conn).desktop, 1);

        adapter
            .execute(WmAction::MoveLastDesktop)
            .expect("MoveLastDesktop");
        assert_eq!(probe(&probe_conn).desktop, 2);

        adapter
            .execute(WmAction::MovePrevDesktopSilent)
            .expect("MovePrevDesktopSilent");
        assert_eq!(probe(&probe_conn).desktop, 2);

        adapter
            .execute(WmAction::MoveNextDesktopSilent)
            .expect("MoveNextDesktopSilent");
        assert_eq!(probe(&probe_conn).desktop, 2);
    }

    // 5. Shortcut-based actions (only when kglobalaccel is running, e.g. full Plasma 6 VM)
    if has_kglobalaccel(&probe_conn) {
        for action in [
            WmAction::FocusLeft,
            WmAction::FocusRight,
            WmAction::FocusUp,
            WmAction::FocusDown,
            WmAction::ToggleFullscreen,
            WmAction::ToggleFullscreen,
            WmAction::MoveNextMonitor,
            WmAction::MovePrevMonitor,
        ] {
            adapter.execute(action).expect("kglobalaccel action");
        }
    }

    // 6. Verify 0 leftover temp scripts in $XDG_RUNTIME_DIR/pressflow
    let rt_dir = pressflow_runtime_dir();
    if rt_dir.exists() {
        let leftovers: Vec<_> = fs::read_dir(&rt_dir)
            .expect("read runtime dir")
            .filter_map(Result::ok)
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("kwin-") && name.ends_with(".js")
            })
            .collect();
        assert!(
            leftovers.is_empty(),
            "leftover KWin scripts found in {}: {leftovers:?}",
            rt_dir.display()
        );
    }
}
