use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::PhysicalSize;
use slint::PlatformError;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, SetPlatformError, WindowAdapter};

pub struct HudPlatform {
    window: Rc<MinimalSoftwareWindow>,
    start_time: Instant,
}

impl HudPlatform {
    #[must_use]
    pub fn new(window: Rc<MinimalSoftwareWindow>) -> Self {
        Self {
            window,
            start_time: Instant::now(),
        }
    }
}

impl Platform for HudPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.start_time.elapsed()
    }
}

pub fn install_hud_platform() -> Result<Rc<MinimalSoftwareWindow>, SetPlatformError> {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(HudPlatform::new(window.clone())))?;
    Ok(window)
}

#[must_use]
pub fn sanitize_scale(raw: f64) -> f32 {
    let s = raw as f32;
    if s.is_finite() {
        s.clamp(1.0, 8.0)
    } else {
        1.0
    }
}

pub fn set_window_physical_size_and_scale(
    window: &MinimalSoftwareWindow,
    phys_w: u32,
    phys_h: u32,
    scale: f32,
) {
    window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
        scale_factor: scale,
    });
    window.set_size(PhysicalSize::new(phys_w.max(1), phys_h.max(1)));
}
