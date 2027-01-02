use std::env;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use config::action::WmAction;
use executor::wm_adapter::WmAdapter;
use executor::wm_kwin::KWinAdapter;
use zbus::blocking::connection::Builder;
use zbus::interface;
use zbus::object_server::SignalEmitter;

#[derive(Default)]
struct DesktopMockState {
    current_desktop: i32,
    current_desktop_queries: u32,
    next_script_id: i32,
}

fn lock_state(state: &Mutex<DesktopMockState>) -> MutexGuard<'_, DesktopMockState> {
    state.lock().expect("mock state lock poisoned")
}

struct MockKWin {
    state: Arc<Mutex<DesktopMockState>>,
}

#[interface(name = "org.kde.KWin")]
impl MockKWin {
    #[zbus(name = "currentDesktop")]
    fn current_desktop(&self) -> i32 {
        let mut state = lock_state(&self.state);
        state.current_desktop_queries += 1;
        state.current_desktop
    }

    #[zbus(name = "setCurrentDesktop")]
    fn set_current_desktop(&self, desktop: i32) -> bool {
        lock_state(&self.state).current_desktop = desktop;
        true
    }

    #[zbus(signal, name = "currentDesktopChanged")]
    async fn current_desktop_changed(emitter: &SignalEmitter<'_>, desktop: i32)
    -> zbus::Result<()>;
}

struct MockScripting {
    state: Arc<Mutex<DesktopMockState>>,
}

#[interface(name = "org.kde.kwin.Scripting")]
impl MockScripting {
    #[zbus(name = "loadScript")]
    fn load_script(&self, _path: &str, _plugin_name: &str) -> i32 {
        lock_state(&self.state).next_script_id
    }

    #[zbus(name = "unloadScript")]
    fn unload_script(&self, _plugin_name: &str) -> bool {
        true
    }

    #[zbus(name = "isScriptLoaded")]
    fn is_script_loaded(&self, _name: &str) -> bool {
        false
    }
}

struct MockScript;

#[interface(name = "org.kde.kwin.Script")]
impl MockScript {
    #[zbus(name = "run")]
    fn run(&self) -> zbus::fdo::Result<()> {
        Ok(())
    }
}

struct MockVdm;

#[interface(name = "org.kde.KWin.VirtualDesktopManager")]
impl MockVdm {
    #[zbus(signal, name = "currentChanged")]
    async fn current_changed(emitter: &SignalEmitter<'_>, id: &str) -> zbus::Result<()>;
}

fn start_mock_kwin(state: Arc<Mutex<DesktopMockState>>) -> zbus::blocking::Connection {
    Builder::session()
        .unwrap()
        .name("org.kde.KWin")
        .unwrap()
        .serve_at(
            "/KWin",
            MockKWin {
                state: Arc::clone(&state),
            },
        )
        .unwrap()
        .serve_at(
            "/Scripting",
            MockScripting {
                state: Arc::clone(&state),
            },
        )
        .unwrap()
        .serve_at("/Scripting/Script1", MockScript)
        .unwrap()
        .serve_at("/VirtualDesktopManager", MockVdm)
        .unwrap()
        .build()
        .expect("run inside dbus-run-session")
}

fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    cond()
}

fn wait_for_switch_last(
    adapter: &KWinAdapter,
    state: &Mutex<DesktopMockState>,
    expected_desktop: i32,
    context: &str,
) {
    let mut last_err = None;
    assert!(
        wait_until(Duration::from_secs(1), || {
            if let Err(err) = adapter.execute(WmAction::SwitchLastDesktop) {
                last_err = Some(err);
            }
            lock_state(state).current_desktop == expected_desktop
        }),
        "expected SwitchLastDesktop to return to desktop {expected_desktop} \
         after {context} (last_err: {last_err:?})"
    );
}

#[test]
fn desktop_listener_tracks_external_signals_and_drops_cleanly() {
    if env::var_os("PRESSFLOW_RUN_KWIN_DBUS_TEST").is_none() {
        eprintln!(
            "skipping wm_kwin_desktop_listener \
             (set PRESSFLOW_RUN_KWIN_DBUS_TEST=1 inside dbus-run-session)"
        );
        return;
    }

    let state = Arc::new(Mutex::new(DesktopMockState {
        current_desktop: 2,
        current_desktop_queries: 0,
        next_script_id: 1,
    }));
    let mock_conn = start_mock_kwin(Arc::clone(&state));

    let adapter = KWinAdapter::new();
    adapter.prepare().unwrap();

    lock_state(&state).current_desktop = 4;
    let emitter = SignalEmitter::new(mock_conn.inner(), "/KWin").unwrap();
    zbus::block_on(MockKWin::current_desktop_changed(&emitter, 4)).unwrap();

    // Duplicate signal (4 -> 4) must not overwrite last_desktop (2).
    zbus::block_on(MockKWin::current_desktop_changed(&emitter, 4)).unwrap();

    wait_for_switch_last(&adapter, &state, 2, "currentDesktopChanged");

    // Move through a distinct pair (3 -> 5) so SwitchLastDesktop cannot pass on stale state (2).
    let vdm_emitter = SignalEmitter::new(mock_conn.inner(), "/VirtualDesktopManager").unwrap();
    let queries_before = lock_state(&state).current_desktop_queries;
    lock_state(&state).current_desktop = 3;
    zbus::block_on(MockVdm::current_changed(&vdm_emitter, "desktop-uuid-3")).unwrap();
    assert!(
        wait_until(Duration::from_secs(1), || {
            lock_state(&state).current_desktop_queries > queries_before
        }),
        "timed out waiting for listener to query desktop 3"
    );
    lock_state(&state).current_desktop = 5;
    zbus::block_on(MockVdm::current_changed(&vdm_emitter, "desktop-uuid-5")).unwrap();

    wait_for_switch_last(&adapter, &state, 3, "VDM currentChanged");

    let start = Instant::now();
    drop(adapter);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "KWinAdapter drop took too long: {:?}",
        start.elapsed()
    );
}
