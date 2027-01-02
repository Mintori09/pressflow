use std::{
    env,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use config::action::WmAction;
use executor::{wm_adapter::WmAdapter, wm_kwin::KWinAdapter};
use pressflow_core::ExecutionError;
use zbus::{blocking::connection::Builder, interface};

#[derive(Default)]
struct MockState {
    current_desktop: i32,
    desktop_count: u32,
    next_script_id: i32,
    fail_run: bool,
    unloaded_plugins: Vec<String>,
    invoked_shortcuts: Vec<String>,
    loaded_plugins: Vec<String>,
    loaded_sources: Vec<String>,
    watcher_plugins: Vec<String>,
    loaded_paths: Vec<PathBuf>,
    set_desktop_calls: Vec<i32>,
    script_runs: usize,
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
    fn load_script(&self, path: &str, plugin_name: &str) -> i32 {
        let mut s = self.state.lock().unwrap();
        let source = std::fs::read_to_string(path).unwrap_or_default();
        if source.contains("windowActivated") {
            s.watcher_plugins.push(plugin_name.to_string());
        }
        s.loaded_sources.push(source);
        s.loaded_paths.push(PathBuf::from(path));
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
        s.script_runs += 1;
        if s.fail_run {
            return Err(zbus::fdo::Error::Failed("mock script run failed".into()));
        }
        Ok(())
    }
}

struct MockVirtualDesktopManager {
    state: Arc<Mutex<MockState>>,
}

#[interface(name = "org.kde.KWin.VirtualDesktopManager")]
impl MockVirtualDesktopManager {
    #[zbus(property, name = "count")]
    fn count(&self) -> u32 {
        self.state.lock().unwrap().desktop_count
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
    Builder::session()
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
            "/VirtualDesktopManager",
            MockVirtualDesktopManager {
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
        .expect("run inside dbus-run-session")
}

fn watcher_service(source: &str) -> String {
    source
        .split_once("const service = \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(service, _)| service.to_string())
        .expect("watcher script should contain its D-Bus service name")
}

fn assert_loaded_paths_cleaned(state: &Arc<Mutex<MockState>>, context: &str) {
    let paths = state.lock().unwrap().loaded_paths.clone();
    assert!(
        !paths.is_empty(),
        "expected recorded script paths ({context})"
    );
    let xdg_unset = env::var_os("XDG_RUNTIME_DIR").is_none();
    for path in paths {
        assert!(
            !path.exists(),
            "temp KWin script leaked ({context}): {}",
            path.display()
        );
        if xdg_unset && let Some(parent) = path.parent() {
            assert!(
                !parent.exists(),
                "fallback temp dir leaked ({context}): {}",
                parent.display()
            );
        }
    }
}

#[test]
fn kwin_mock_dbus_covers_i32_last_desktop_and_drop_guard() {
    if env::var_os("PRESSFLOW_RUN_KWIN_DBUS_TEST").is_none() {
        eprintln!(
            "skipping wm_kwin_dbus (set PRESSFLOW_RUN_KWIN_DBUS_TEST=1 inside dbus-run-session)"
        );
        return;
    }

    let state = Arc::new(Mutex::new(MockState {
        current_desktop: 1,
        desktop_count: 2,
        next_script_id: 1,
        ..MockState::default()
    }));
    let _mock_conn = start_mock_services(state.clone());

    let adapter = KWinAdapter::new();

    adapter.prepare().unwrap();
    adapter.prepare().unwrap();
    {
        let s = state.lock().unwrap();
        assert_eq!(s.loaded_sources.len(), 1);
        assert!(s.loaded_sources[0].contains("windowActivated.connect(report)"));
        assert!(s.loaded_sources[0].contains("recordActiveWindow"));
        assert_eq!(s.watcher_plugins.len(), 1);
        assert_eq!(s.unloaded_plugins.len(), 0);
    }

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

    let service = watcher_service(&state.lock().unwrap().loaded_sources[0]);
    let bridge_client = Builder::session()
        .unwrap()
        .build()
        .expect("session D-Bus client should connect");
    bridge_client
        .call_method(
            Some(service.as_str()),
            "/org/pressflow/KWinBridge",
            Some("org.pressflow.KWinBridge"),
            "recordActiveWindow",
            &("window-42",),
        )
        .expect("recordActiveWindow should succeed");

    let (unloaded_before, runs_before, loaded_before) = {
        let s = state.lock().unwrap();
        (
            s.unloaded_plugins.len(),
            s.script_runs,
            s.loaded_sources.len(),
        )
    };
    adapter.execute(WmAction::ResizeGrowWidth).unwrap();
    {
        let s = state.lock().unwrap();
        assert!(s.script_ran);
        assert_eq!(s.unloaded_plugins.len(), unloaded_before + 2);
        assert_eq!(s.script_runs, runs_before + 2);
        assert_eq!(s.loaded_sources.len(), loaded_before + 2);
        let refocus = &s.loaded_sources[loaded_before];
        assert!(refocus.contains("workspace.stackingOrder"));
        assert!(refocus.contains("const savedId = \"window-42\";"));
        assert!(s.loaded_sources[loaded_before + 1].contains("frameGeometry"));
    }
    assert_loaded_paths_cleaned(&state, "after script success");

    // 4b. Out-of-range explicit desktop move targets fail instead of silently succeeding
    let err = adapter.execute(WmAction::MoveToDesktop(3)).unwrap_err();
    assert!(matches!(err, ExecutionError::CommandFailed(_)));
    let err = adapter
        .execute(WmAction::MoveToDesktopSilent(3))
        .unwrap_err();
    assert!(matches!(err, ExecutionError::CommandFailed(_)));

    let unloaded_before = state.lock().unwrap().unloaded_plugins.len();
    state.lock().unwrap().next_script_id = -1;
    let err = adapter.execute(WmAction::ResizeGrowWidth).unwrap_err();
    assert!(matches!(err, ExecutionError::CommandFailed(_)));
    {
        let s = state.lock().unwrap();
        let failed_plugin = s.loaded_plugins.last().unwrap();
        assert!(!s.unloaded_plugins.contains(failed_plugin));
        assert_eq!(s.unloaded_plugins.len(), unloaded_before + 1);
    }
    assert_loaded_paths_cleaned(&state, "after loadScript -1");

    {
        let mut s = state.lock().unwrap();
        s.next_script_id = 1;
        s.fail_run = false;
    }
    adapter.prepare().unwrap();
    let (runs_before, loaded_before) = {
        let s = state.lock().unwrap();
        (s.script_runs, s.loaded_sources.len())
    };
    state.lock().unwrap().fail_run = true;
    let err = adapter.execute(WmAction::ResizeGrowWidth).unwrap_err();
    assert!(matches!(err, ExecutionError::CommandFailed(_)));
    {
        let s = state.lock().unwrap();
        assert_eq!(
            s.script_runs,
            runs_before + 1,
            "action must not run after refocus failure"
        );
        assert_eq!(s.loaded_sources.len(), loaded_before + 1);
        assert!(s.loaded_sources[loaded_before].contains("workspace.stackingOrder"));
        let last_watcher = s.watcher_plugins.last().unwrap();
        assert!(
            s.unloaded_plugins.contains(last_watcher),
            "refocus failure must reset the connection and unload the watcher"
        );
    }
    assert_loaded_paths_cleaned(&state, "after refocus run() error");

    state.lock().unwrap().fail_run = false;
    adapter.prepare().unwrap();
    drop(adapter);
    {
        let s = state.lock().unwrap();
        let last_watcher = s.watcher_plugins.last().unwrap();
        assert!(s.unloaded_plugins.contains(last_watcher));
    }
    assert_loaded_paths_cleaned(&state, "after adapter drop");
}
