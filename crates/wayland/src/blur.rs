//! KDE `org_kde_kwin_blur_manager` integration and rounded-rectangle scanline helper.

use pressflow_core::SurfaceBlurRegion;
use smithay_client_toolkit::compositor::{CompositorState, Region};
use smithay_client_toolkit::reexports::client::QueueHandle;
use smithay_client_toolkit::reexports::client::globals::{BindError, GlobalList};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur::OrgKdeKwinBlur;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur_manager::OrgKdeKwinBlurManager;

use crate::backend::WaylandState;

/// Axis-aligned integer rectangle within a `wl_surface` (in logical coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlurRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Approximates a rounded rectangle as horizontal scanline strips
/// suitable for `wl_region::add`.
///
/// Returns an empty `Vec` when `width <= 0` or `height <= 0`.
#[must_use]
pub fn rounded_rect_strips(x: i32, y: i32, width: i32, height: i32, radius: i32) -> Vec<BlurRect> {
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    let max_r = width.min(height) / 2;
    let r = radius.clamp(0, max_r);
    if r == 0 {
        return vec![BlurRect {
            x,
            y,
            width,
            height,
        }];
    }

    let mut strips = Vec::with_capacity(usize::try_from(r).unwrap_or(0) * 2 + 1);
    let r_f = f64::from(r);

    let corner_strip = |dy: f64, row_y: i32| {
        let inset = corner_inset(r_f, dy);
        let strip_w = width - 2 * inset;
        (strip_w > 0).then_some(BlurRect {
            x: x + inset,
            y: row_y,
            width: strip_w,
            height: 1,
        })
    };

    // Sample at each row's vertical center so top and bottom corners stay symmetric.
    for row in 0..r {
        if let Some(rect) = corner_strip(r_f - (f64::from(row) + 0.5), y + row) {
            strips.push(rect);
        }
    }

    let body_h = height - 2 * r;
    if body_h > 0 {
        strips.push(BlurRect {
            x,
            y: y + r,
            width,
            height: body_h,
        });
    }

    for row in 0..r {
        if let Some(rect) = corner_strip(f64::from(row) + 0.5, y + height - r + row) {
            strips.push(rect);
        }
    }

    strips
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "bounded by non-negative i32 radius"
)]
fn corner_inset(r_f: f64, dy: f64) -> i32 {
    let dx = (r_f * r_f - dy * dy).max(0.0).sqrt();
    (r_f - dx).round() as i32
}

pub(crate) struct BlurState {
    manager: Option<OrgKdeKwinBlurManager>,
    blur: Option<OrgKdeKwinBlur>,
    last_region: Option<SurfaceBlurRegion>,
}

impl Drop for BlurState {
    fn drop(&mut self) {
        self.release();
    }
}

impl BlurState {
    pub(crate) fn new(globals: &GlobalList, qh: &QueueHandle<WaylandState>) -> Self {
        let manager = match globals.bind::<OrgKdeKwinBlurManager, _, _>(qh, 1..=1, ()) {
            Ok(manager) => Some(manager),
            Err(BindError::NotPresent) => None,
            Err(err) => {
                eprintln!("failed to bind org_kde_kwin_blur_manager: {err}");
                None
            }
        };
        Self {
            manager,
            blur: None,
            last_region: None,
        }
    }

    pub(crate) fn release(&mut self) -> bool {
        let released = if let Some(active) = self.blur.take() {
            active.release();
            true
        } else {
            false
        };
        self.last_region = None;
        released
    }

    fn clear_and_commit(&mut self, layer: Option<&LayerSurface>) {
        if let (Some(manager), Some(layer)) = (self.manager.as_ref(), layer) {
            manager.unset(layer.wl_surface());
        }
        let released = self.release();
        // KWin applies blur removal on the next surface commit.
        if (released || self.manager.is_some())
            && let Some(layer) = layer
        {
            layer.commit();
        }
    }

    pub(crate) fn apply(
        &mut self,
        layer: Option<&LayerSurface>,
        compositor_state: &CompositorState,
        qh: &QueueHandle<WaylandState>,
        region: Option<SurfaceBlurRegion>,
    ) {
        if region == self.last_region {
            return;
        }
        let Some(region) = region else {
            self.clear_and_commit(layer);
            return;
        };
        let Some(layer) = layer else {
            self.release();
            return;
        };
        let Some(manager) = self.manager.as_ref() else {
            return;
        };
        let strips = rounded_rect_strips(
            region.x,
            region.y,
            region.width,
            region.height,
            region.radius,
        );
        if strips.is_empty() {
            self.clear_and_commit(Some(layer));
            self.last_region = Some(region);
            return;
        }
        let region_obj = match Region::new(compositor_state) {
            Ok(obj) => obj,
            Err(err) => {
                eprintln!("failed to create blur region: {err}");
                self.clear_and_commit(Some(layer));
                return;
            }
        };
        for strip in strips {
            region_obj.add(strip.x, strip.y, strip.width, strip.height);
        }
        if let Some(prev) = self.blur.take() {
            prev.release();
        }
        let active = manager.create(layer.wl_surface(), qh, ());
        active.set_region(Some(region_obj.wl_region()));
        active.commit();
        self.blur = Some(active);
        // KWin applies newly attached/updated blur state on the next surface commit.
        layer.commit();
        self.last_region = Some(region);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_for_non_positive_dims() {
        assert!(rounded_rect_strips(0, 0, 0, 10, 4).is_empty());
        assert!(rounded_rect_strips(0, 0, 10, -1, 4).is_empty());
    }

    #[test]
    fn zero_radius_is_single_rect() {
        assert_eq!(
            rounded_rect_strips(2, 3, 100, 40, 0),
            vec![BlurRect {
                x: 2,
                y: 3,
                width: 100,
                height: 40
            }]
        );
    }

    #[test]
    fn rounded_corners_are_narrower_than_body() {
        let strips = rounded_rect_strips(0, 0, 40, 40, 10);
        assert!(strips.len() >= 3);
        let [first, .., last] = strips.as_slice() else {
            panic!("expected at least 3 strips");
        };
        let mid = &strips[strips.len() / 2];
        assert!(first.width < mid.width);
        assert_eq!(first.width, last.width);
        assert_eq!(mid.width, 40);
    }
}
