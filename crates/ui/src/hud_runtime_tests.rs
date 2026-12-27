use std::rc::Rc;

use config::key_binding::{KeyBinding, KeyCode, KeyModifiers};
use config::model::{Config, LayoutMode};
use pressflow_core::backend::{BackendError, BackendType, DisplayBackend, SurfaceGeometry};
use pressflow_core::presenter::{HudItem, HudMode, HudViewModel};
use slint::SharedString;
use slint::platform::Key;
use slint::platform::software_renderer::MinimalSoftwareWindow;

use crate::hud_platform::install_hud_platform;
use crate::hud_runtime::{HudRuntime, key_event_text};
use crate::hud_sync::{clear_input_state, sync_view_model};

struct MockBackend {
    visible: bool,
    last_geometry: Option<SurfaceGeometry>,
    pixels: Vec<u8>,
}

impl MockBackend {
    fn new() -> Self {
        Self {
            visible: false,
            last_geometry: None,
            pixels: Vec::new(),
        }
    }

    fn has_nonzero_pixel(&self) -> bool {
        self.pixels.iter().any(|&b| b != 0)
    }
}

impl DisplayBackend for MockBackend {
    fn backend_type(&self) -> BackendType {
        BackendType::X11
    }

    fn show(&mut self, geometry: SurfaceGeometry) -> Result<(), BackendError> {
        self.visible = true;
        self.last_geometry = Some(geometry);
        Ok(())
    }

    fn hide(&mut self) -> Result<(), BackendError> {
        self.visible = false;
        Ok(())
    }

    fn is_visible(&self) -> bool {
        self.visible
    }

    fn draw_with_buffer<F>(&mut self, width: u32, height: u32, f: F) -> Result<(), BackendError>
    where
        F: FnOnce(&mut [u8], usize) -> Result<(), BackendError>,
    {
        let stride = (width as usize) * 4;
        self.pixels.resize(stride * (height as usize), 0);
        f(&mut self.pixels, stride)
    }
}

thread_local! {
    static TEST_WINDOW: Rc<MinimalSoftwareWindow> = install_hud_platform()
        .expect("install_hud_platform should succeed in test thread");
}

fn with_runtime<F>(layout: LayoutMode, f: F)
where
    F: FnOnce(HudRuntime),
{
    TEST_WINDOW.with(|win| {
        let mut cfg = Config::default();
        cfg.appearance.layout = layout;
        let runtime = HudRuntime::new(win.clone(), &cfg).expect("create HudRuntime");
        f(runtime);
    });
}

fn sample_items() -> Vec<HudItem> {
    vec![HudItem {
        key: "t".into(),
        label: "Terminal".into(),
        desc: "alacritty".into(),
        icon: None,
        is_group: false,
        active: false,
    }]
}

#[test]
fn hud_runtime_window_suite() {
    smoke_renders_all_layouts_and_modes();
    sync_view_model_is_idempotent();
    clear_input_state_empties_value_and_flag();
    hidden_frame_clears_input_and_allows_reshow();
}

fn smoke_renders_all_layouts_and_modes() {
    let cases = [
        (
            "classic",
            LayoutMode::Classic,
            HudViewModel {
                mode: HudMode::Cheatsheet,
                visible: true,
                breadcrumb: vec!["w".into()],
                items: sample_items(),
                ..Default::default()
            },
        ),
        (
            "which-key",
            LayoutMode::WhichKey,
            HudViewModel {
                mode: HudMode::Cheatsheet,
                visible: true,
                items: sample_items(),
                ..Default::default()
            },
        ),
        (
            "compact",
            LayoutMode::Compact,
            HudViewModel {
                mode: HudMode::Cheatsheet,
                visible: true,
                items: sample_items(),
                ..Default::default()
            },
        ),
        (
            "compact-indicator",
            LayoutMode::Classic,
            HudViewModel {
                mode: HudMode::Indicator,
                visible: true,
                compact_indicator: true,
                compact_keys: "SPC".into(),
                compact_label: "Leader".into(),
                ..Default::default()
            },
        ),
        (
            "confirm",
            LayoutMode::Classic,
            HudViewModel {
                mode: HudMode::Confirm,
                visible: true,
                is_confirm_mode: true,
                confirm_label: "Delete?".into(),
                confirm_command: "rm -rf /tmp/x".into(),
                ..Default::default()
            },
        ),
        (
            "input",
            LayoutMode::Classic,
            HudViewModel {
                mode: HudMode::Input,
                visible: true,
                is_input_mode: true,
                input_prompt: "Search".into(),
                ..Default::default()
            },
        ),
    ];

    for (name, layout, model) in cases {
        with_runtime(layout, |mut runtime| {
            let mut backend = MockBackend::new();
            runtime
                .render_frame(&mut backend, &model)
                .unwrap_or_else(|e| panic!("render_frame failed for {name}: {e}"));
            assert!(
                backend.has_nonzero_pixel(),
                "expected non-zero pixel buffer for mode {name}"
            );
            assert!(
                backend
                    .last_geometry
                    .is_some_and(|g| g.width > 0 && g.height > 0),
                "expected valid geometry for mode {name}"
            );
        });
    }
}

fn sync_view_model_is_idempotent() {
    with_runtime(LayoutMode::Classic, |runtime| {
        let model = HudViewModel {
            mode: HudMode::Cheatsheet,
            visible: true,
            breadcrumb: vec!["SPC".into(), "w".into()],
            prompt_hint: "Press key".into(),
            ..Default::default()
        };
        assert!(sync_view_model(runtime.hud(), &model));
        assert!(!sync_view_model(runtime.hud(), &model));
    });
}

fn clear_input_state_empties_value_and_flag() {
    with_runtime(LayoutMode::Classic, |runtime| {
        runtime.hud().set_is_input_mode(true);
        runtime
            .hud()
            .set_input_value(SharedString::from("hello world"));

        clear_input_state(runtime.hud());

        assert_eq!(runtime.hud().get_input_value().as_str(), "");
        assert!(!runtime.hud().get_is_input_mode());
    });
}

#[test]
fn key_event_text_maps_special_and_char_keys() {
    assert_eq!(
        key_event_text(&KeyBinding::escape(), None),
        Some(SharedString::from(Key::Escape))
    );
    assert_eq!(
        key_event_text(&KeyBinding::backspace(), None),
        Some(SharedString::from(Key::Backspace))
    );
    assert_eq!(
        key_event_text(
            &KeyBinding::new(KeyModifiers::default(), KeyCode::Enter),
            None
        ),
        Some(SharedString::from(Key::Return))
    );
    assert_eq!(
        key_event_text(&KeyBinding::char('a'), None),
        Some(SharedString::from("a"))
    );
    assert_eq!(
        key_event_text(&KeyBinding::space(), None),
        Some(SharedString::from(" "))
    );
    assert_eq!(
        key_event_text(
            &KeyBinding::new(
                KeyModifiers {
                    ctrl: true,
                    ..Default::default()
                },
                KeyCode::Char('c')
            ),
            None
        ),
        None
    );
    assert_eq!(
        key_event_text(
            &KeyBinding::new(KeyModifiers::default(), KeyCode::Enter),
            Some("\r")
        ),
        Some(SharedString::from(Key::Return))
    );
    assert_eq!(
        key_event_text(
            &KeyBinding::new(
                KeyModifiers {
                    ctrl: true,
                    ..Default::default()
                },
                KeyCode::Char('c')
            ),
            Some("\x03")
        ),
        None
    );
    assert_eq!(
        key_event_text(&KeyBinding::char('x'), Some("X")),
        Some(SharedString::from("X"))
    );
}

fn hidden_frame_clears_input_and_allows_reshow() {
    with_runtime(LayoutMode::Classic, |mut runtime| {
        let mut backend = MockBackend::new();
        let input_model = HudViewModel {
            mode: HudMode::Input,
            visible: true,
            is_input_mode: true,
            input_prompt: "Search".into(),
            ..Default::default()
        };

        runtime.render_frame(&mut backend, &input_model).unwrap();
        assert!(backend.is_visible());
        runtime.hud().set_input_value(SharedString::from("draft"));

        runtime
            .render_frame(&mut backend, &HudViewModel::default())
            .unwrap();
        assert!(!backend.is_visible());
        assert!(!runtime.hud().get_is_input_mode());
        assert_eq!(runtime.hud().get_input_value().as_str(), "");

        runtime.render_frame(&mut backend, &input_model).unwrap();
        assert!(backend.is_visible());
        assert!(runtime.hud().get_is_input_mode());
        assert_eq!(runtime.hud().get_input_value().as_str(), "");
    });
}
