use config::key_binding::KeyBinding;
use config::model::HudAnchor;
use std::env;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendType {
    WaylandLayerShell,
    X11,
    GnomeCompatibility,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceGeometry {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfacePlacement {
    pub anchor: HudAnchor,
    pub margin: u32,
}

/// Rounded-rectangle blur region in surface-logical coordinates.
/// Backends without compositor blur-region support ignore this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceBlurRegion {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: i32,
}

impl Default for SurfacePlacement {
    fn default() -> Self {
        Self {
            anchor: HudAnchor::default(),
            margin: 16,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardMode {
    #[default]
    None,
    Exclusive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    KeyPress {
        binding: KeyBinding,
        text: Option<String>,
        is_repeat: bool,
    },
    KeyRelease {
        binding: KeyBinding,
    },
    SurfaceClosed,
    Resized {
        width: u32,
        height: u32,
        scale: u32,
    },
}

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("connection failed: {0}")]
    ConnectionFailed(String),
    #[error("render callback failed: {0}")]
    RenderFailed(String),
}

pub trait DisplayBackend {
    fn backend_type(&self) -> BackendType;
    fn show(&mut self, geometry: SurfaceGeometry) -> Result<(), BackendError>;
    fn hide(&mut self) -> Result<(), BackendError>;
    fn is_visible(&self) -> bool;

    fn draw_with_buffer<F>(&mut self, width: u32, height: u32, f: F) -> Result<(), BackendError>
    where
        F: FnOnce(&mut [u8], usize) -> Result<(), BackendError>;

    fn set_placement(&mut self, _placement: SurfacePlacement) {}

    /// Sets an optional rounded-rectangle blur region in surface-logical coordinates.
    ///
    /// The default implementation is a no-op for backends without blur support.
    fn set_blur_region(&mut self, _region: Option<SurfaceBlurRegion>) {}

    fn set_keyboard_mode(&mut self, _mode: KeyboardMode) -> Result<(), BackendError> {
        Ok(())
    }

    fn scale_factor(&self) -> f64 {
        1.0
    }
}

pub fn swizzle_rgba_to_bgra(buf: &mut [u8]) {
    let (chunks, remainder) = buf.as_chunks_mut::<4>();
    debug_assert!(
        remainder.is_empty(),
        "RGBA buffer length ({}) must be a multiple of 4",
        buf.len()
    );
    for px in chunks {
        px.swap(0, 2);
    }
}

pub struct EnvironmentDetector;

impl EnvironmentDetector {
    #[must_use]
    pub fn detect() -> BackendType {
        let wayland = env::var("WAYLAND_DISPLAY").ok().filter(|s| !s.is_empty());
        let x11 = env::var("DISPLAY").ok().filter(|s| !s.is_empty());
        let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        Self::detect_from(wayland.as_deref(), x11.as_deref(), &desktop)
    }

    #[must_use]
    pub fn detect_from(
        wayland_display: Option<&str>,
        x11_display: Option<&str>,
        xdg_current_desktop: &str,
    ) -> BackendType {
        if wayland_display.is_some_and(|s| !s.is_empty()) {
            let is_gnome = xdg_current_desktop
                .split(':')
                .any(|part| part.trim().eq_ignore_ascii_case("GNOME"));
            if is_gnome {
                return BackendType::GnomeCompatibility;
            }
            return BackendType::WaylandLayerShell;
        }
        if x11_display.is_some_and(|s| !s.is_empty()) {
            return BackendType::X11;
        }
        BackendType::WaylandLayerShell
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorRect {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

impl MonitorRect {
    #[must_use]
    pub fn contains(&self, px: i32, py: i32) -> bool {
        let px = i64::from(px);
        let py = i64::from(py);
        let x = i64::from(self.x);
        let y = i64::from(self.y);
        px >= x && py >= y && px < x + i64::from(self.width) && py < y + i64::from(self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_backend_from_env() {
        assert_eq!(
            EnvironmentDetector::detect_from(Some("wayland-0"), Some(":0"), "Hyprland"),
            BackendType::WaylandLayerShell
        );
        assert_eq!(
            EnvironmentDetector::detect_from(Some("wayland-0"), Some(":0"), "ubuntu:GNOME"),
            BackendType::GnomeCompatibility
        );
        assert_eq!(
            EnvironmentDetector::detect_from(None, Some(":0"), "i3"),
            BackendType::X11
        );
        assert_eq!(
            EnvironmentDetector::detect_from(Some(""), Some(":0"), "i3"),
            BackendType::X11
        );
        assert_eq!(
            EnvironmentDetector::detect_from(Some(""), Some(""), "i3"),
            BackendType::WaylandLayerShell
        );
    }

    #[test]
    fn monitor_rect_contains_point() {
        let rect = MonitorRect {
            name: "DP-1".into(),
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
            is_primary: true,
        };
        assert!(rect.contains(1920, 0));
        assert!(rect.contains(3839, 1079));
        assert!(!rect.contains(1919, 0));
        assert!(!rect.contains(3840, 0));
    }

    #[test]
    fn monitor_rect_contains_overflow_and_large_width() {
        let rect = MonitorRect {
            name: "DP-1".into(),
            x: i32::MAX - 10,
            y: 0,
            width: u32::MAX,
            height: 1080,
            is_primary: true,
        };
        assert!(rect.contains(i32::MAX, 0));
        assert!(!rect.contains(i32::MAX - 11, 0));
    }

    #[test]
    fn swizzles_rgba_to_bgra_in_place() {
        let mut buf = [0x11, 0x22, 0x33, 0xFF, 0xAA, 0xBB, 0xCC, 0x80];
        swizzle_rgba_to_bgra(&mut buf);
        assert_eq!(buf, [0x33, 0x22, 0x11, 0xFF, 0xCC, 0xBB, 0xAA, 0x80]);
    }
}
