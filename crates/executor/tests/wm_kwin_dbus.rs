use std::{
    env, fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use config::action::WmAction;
use executor::{wm_adapter::WmAdapter, wm_kwin::KWinAdapter};
use pressflow_core::ExecutionError;
use zbus::{blocking::connection::Builder, interface};

#[derive(Default)]
struct MockState {
    current_desktop: i32,
    next_script_id: i32,
    fail_run: bool,
    unloaded_plugins: Vec<String>,
    invoked_shortcuts: Vec<String>,
    loaded_plugins: Vec<String>,
    set_desktop_calls: Vec<i32>,
    script_ran: bool,
    krohnkite_loaded: bool,
}

struct MockKWin {
    state: Arc<Mutex<MockState>>,
}

#[interface(name = "org.kde.KWin")]
impl MockKWin {
    #[zbus(name = "currentDesktop")]
    fn current_desktop(&self) -> i32 {
        self.state.lock().unwrap().current_desktop
    }

    #[zbus(name = "setCurrentDesktop")]
    fn set_current_desktop(&self, desktop: i32) -> bool {
        let mut s = self.state.lock().unwrap();
        s.set_desktop_calls.push(desktop);
        s.current_desktop = desktop;
        true
    }

    #[zbus(name = "nextDesktop")]
    fn next_desktop(&self) {
        let mut s = self.state.lock().unwrap();
        s.current_desktop += 1;
    }

    #[zbus(name = "previousDesktop")]
    fn previous_desktop(&self) {
        let mut s = self.state.lock().unwrap();
        if s.current_desktop > 1 {
            s.current_desktop -= 1;
        }
    }
}

struct MockScripting {
    state: Arc<Mutex<MockState>>,
}

#[interface(name = "org.kde.kwin.Scripting")]
impl MockScripting {
    #[zbus(name = "loadScript")]
    fn load_script(&self, _path: &str, plugin_name: &str) -> i32 {
        let mut s = self.state.lock().unwrap();
        s.loaded_plugins.push(plugin_name.to_string());
        s.next_script_id
    }

    #[zbus(name = "unloadScript")]
    fn unload_script(&self, plugin_name: &str) -> bool {
        self.state
            .lock()
            .unwrap()
            .unloaded_plugins
            .push(plugin_name.to_string());
        true
    }

    #[zbus(name = "isScriptLoaded")]
    fn is_script_loaded(&self, name: &str) -> bool {
        name == "krohnkite" && self.state.lock().unwrap().krohnkite_loaded
    }
}

struct MockScript {
    state: Arc<Mutex<MockState>>,
}

#[interface(name = "org.kde.kwin.Script")]
impl MockScript {
    #[zbus(name = "run")]
    fn run(&self) -> zbus::fdo::Result<()> {
        let mut s = self.state.lock().unwrap();
        s.script_ran = true;
        if s.fail_run {
            return Err(zbus::fdo::Error::Failed("mock script run failed".into()));
        }
        Ok(())
    }
}

struct MockKGlobalAccel {
    state: Arc<Mutex<MockState>>,
}

#[interface(name = "org.kde.kglobalaccel.Component")]
impl MockKGlobalAccel {
    #[zbus(name = "invokeShortcut")]
    fn invoke_shortcut(&self, shortcut: &str) {
        self.state
            .lock()
            .unwrap()
            .invoked_shortcuts
            .push(shortcut.to_string());
    }
}

fn start_mock_services(state: Arc<Mutex<MockState>>) -> zbus::blocking::Connection {
    let conn = Builder::session()
        .unwrap()
        .name("org.kde.KWin")
        .unwrap()
        .name("org.kde.kglobalaccel")
        .unwrap()
        .serve_at(
            "/KWin",
            MockKWin {
                state: state.clone(),
            },
        )
        .unwrap()
        .serve_at(
            "/Scripting",
            MockScripting {
                state: state.clone(),
            },
        )
        .unwrap()
        .serve_at(
            "/Scripting/Script1",
            MockScript {
                state: state.clone(),
            },
        )
        .unwrap()
        .serve_at(
            "/component/kwin",
            MockKGlobalAccel {
                state: state.clone(),
            },
        )
        .unwrap()
        .build()
        .expect("run inside dbus-run-session");
    thread::sleep(Duration::from_millis(20));
    conn
}

fn pressflow_runtime_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(|dir| PathBuf::from(dir).join("pressflow"))
        .unwrap_or_else(|| env::temp_dir().join(format!("pressflow-{}", std::process::id())))
}

#[test]
fn kwin_mock_dbus_covers_i32_last_desktop_and_drop_guard() {
    let state = Arc::new(Mutex::new(MockState {
        current_desktop: 1,
        next_script_id: 1,
        ..MockState::default()
    }));
    let _mock_conn = start_mock_services(state.clone());

    let adapter = KWinAdapter::new();
    let runtime_dir = pressflow_runtime_dir();
    let _ = fs::remove_dir_all(&runtime_dir);

    // 1. None last_desktop is a no-op Ok(())
    adapter.execute(WmAction::SwitchLastDesktop).unwrap();
    adapter.execute(WmAction::MoveLastDesktop).unwrap();

    // 2. Shortcut invocation (Krohnkite off -> Wave 1 shortcut)
    adapter.execute(WmAction::FocusLeft).unwrap();
    assert_eq!(
        state.lock().unwrap().invoked_shortcuts,
        vec!["Switch Window Left"]
    );

    // 2b. Krohnkite enabled runtime without reconnecting D-Bus
    state.lock().unwrap().krohnkite_loaded = true;
    adapter.execute(WmAction::FocusLeft).unwrap();
    adapter.execute(WmAction::ToggleFloating).unwrap();
    state.lock().unwrap().krohnkite_loaded = false;
    adapter.execute(WmAction::FocusLeft).unwrap();
    assert_eq!(
        state.lock().unwrap().invoked_shortcuts,
        vec![
            "Switch Window Left",
            "KrohnkiteFocusLeft",
            "KrohnkiteToggleFloat",
            "Switch Window Left",
        ]
    );

    // 3. i32 signature & ping-pong last_desktop tracking
    adapter.execute(WmAction::SwitchToDesktop(2)).unwrap();
    assert_eq!(state.lock().unwrap().current_desktop, 2);
    assert_eq!(state.lock().unwrap().set_desktop_calls, vec![2i32]);

    // Self-switch should not overwrite last_desktop (which is 1)
    adapter.execute(WmAction::SwitchToDesktop(2)).unwrap();
    adapter.execute(WmAction::SwitchLastDesktop).unwrap();
    assert_eq!(state.lock().unwrap().current_desktop, 1);

    adapter.execute(WmAction::SwitchLastDesktop).unwrap();
    assert_eq!(state.lock().unwrap().current_desktop, 2);

    // 4. Script run success -> unloadScript called + temp file deleted
    adapter.execute(WmAction::ResizeGrowWidth).unwrap();
    {
        let s = state.lock().unwrap();
        assert!(s.script_ran);
        assert_eq!(s.unloaded_plugins.len(), 1);
    }
    let leftover = fs::read_dir(&runtime_dir).map(|rd| rd.count()).unwrap_or(0);
    assert_eq!(leftover, 0, "temp KWin script leaked");

    // 5. loadScript returns -1 -> Err, NO unloadScript, temp file still deleted
    state.lock().unwrap().next_script_id = -1;
    let err = adapter.execute(WmAction::ResizeGrowWidth).unwrap_err();
    assert!(matches!(err, ExecutionError::CommandFailed(_)));
    assert_eq!(
        state.lock().unwrap().unloaded_plugins.len(),
        1,
        "unloadScript must not be called when loadScript returned -1"
    );
    let leftover = fs::read_dir(&runtime_dir).map(|rd| rd.count()).unwrap_or(0);
    assert_eq!(leftover, 0, "temp KWin script leaked after loadScript -1");

    // 6. run() fails -> Err, unloadScript STILL called, temp file still deleted
    {
        let mut s = state.lock().unwrap();
        s.next_script_id = 1;
        s.fail_run = true;
    }
    let err = adapter.execute(WmAction::ResizeGrowWidth).unwrap_err();
    assert!(matches!(err, ExecutionError::CommandFailed(_)));
    assert_eq!(
        state.lock().unwrap().unloaded_plugins.len(),
        2,
        "unloadScript must be called when run() fails"
    );
    let leftover = fs::read_dir(&runtime_dir).map(|rd| rd.count()).unwrap_or(0);
    assert_eq!(leftover, 0, "temp KWin script leaked after run() error");
}
