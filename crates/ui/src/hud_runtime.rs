use std::rc::Rc;

use config::key_binding::{KeyBinding, KeyCode};
use config::model::{AppearanceConfig, Config, LayoutMode};
use pressflow_core::backend::{
    BackendError, DisplayBackend, InputEvent, SurfaceBlurRegion, SurfaceGeometry, SurfacePlacement,
};
use pressflow_core::presenter::{HudMode, HudViewModel};
use slint::SharedString;
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};
use slint::platform::{Key, WindowEvent};

use crate::HudWindow;
use crate::hud_platform::{sanitize_scale, set_window_physical_size_and_scale};
use crate::hud_sync::{clear_input_state, sync_appearance, sync_items, sync_view_model};

const DEFAULT_CLASSIC_WIDTH: u32 = 360;
const DEFAULT_COMPACT_WIDTH: u32 = 290;
const DEFAULT_MODAL_WIDTH: u32 = 340;
const DEFAULT_WHICH_KEY_COL_WIDTH: u32 = 180;
const DEFAULT_MIN_HEIGHT: u32 = 40;
const DEFAULT_INDICATOR_WIDTH: u32 = 56;
const DEFAULT_INDICATOR_HEIGHT: u32 = 56;

pub struct HudRuntime {
    window: Rc<MinimalSoftwareWindow>,
    hud: HudWindow,
    last_size: SurfaceGeometry,
    last_scale: f32,
    last_model: Option<HudViewModel>,
    last_appearance: AppearanceConfig,
    placement_dirty: bool,
    pixel_buf: Vec<PremultipliedRgbaColor>,
}

impl HudRuntime {
    pub fn new(
        window: Rc<MinimalSoftwareWindow>,
        config: &Config,
    ) -> Result<Self, slint::PlatformError> {
        let hud = HudWindow::new()?;
        sync_appearance(&hud, &config.appearance);
        let initial_size = SurfaceGeometry {
            width: DEFAULT_CLASSIC_WIDTH,
            height: DEFAULT_MIN_HEIGHT,
        };
        set_window_physical_size_and_scale(&window, initial_size.width, initial_size.height, 1.0);
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        Ok(Self {
            window,
            hud,
            last_size: initial_size,
            last_scale: 1.0,
            last_model: None,
            last_appearance: config.appearance.clone(),
            placement_dirty: true,
            pixel_buf: Vec::new(),
        })
    }

    #[must_use]
    pub fn hud(&self) -> &HudWindow {
        &self.hud
    }

    #[must_use]
    pub fn last_size(&self) -> SurfaceGeometry {
        self.last_size
    }

    pub fn sync_theme(&mut self, appearance: &AppearanceConfig) {
        if self.last_appearance == *appearance {
            return;
        }
        if self.last_appearance.hud_anchor != appearance.hud_anchor
            || self.last_appearance.hud_margin != appearance.hud_margin
        {
            self.placement_dirty = true;
        }
        sync_appearance(&self.hud, appearance);
        self.last_appearance = appearance.clone();
    }

    #[must_use]
    pub fn measure_logical_size(&self, model: &HudViewModel) -> SurfaceGeometry {
        let raw_w = self.hud.get_card_width().round().max(0.0) as u32;
        let raw_h = self.hud.get_card_height().round().max(0.0) as u32;

        let (min_w, min_h) = if model.is_confirm_mode || model.is_input_mode {
            (DEFAULT_MODAL_WIDTH, DEFAULT_MIN_HEIGHT)
        } else if model.compact_indicator {
            (DEFAULT_INDICATOR_WIDTH, DEFAULT_INDICATOR_HEIGHT)
        } else {
            match self.last_appearance.layout {
                LayoutMode::Compact => (DEFAULT_COMPACT_WIDTH, DEFAULT_MIN_HEIGHT),
                LayoutMode::WhichKey => {
                    let cols = self.last_appearance.columns.max(1);
                    (
                        cols.saturating_mul(DEFAULT_WHICH_KEY_COL_WIDTH),
                        DEFAULT_MIN_HEIGHT,
                    )
                }
                LayoutMode::Classic => (DEFAULT_CLASSIC_WIDTH, DEFAULT_MIN_HEIGHT),
            }
        };

        SurfaceGeometry {
            width: raw_w.max(min_w),
            height: raw_h.max(min_h),
        }
    }

    pub fn render_frame<B: DisplayBackend>(
        &mut self,
        backend: &mut B,
        model: &HudViewModel,
    ) -> Result<(), BackendError> {
        if !model.visible || model.mode == HudMode::Hidden {
            clear_input_state(&self.hud);
            self.last_model = None;
            if backend.is_visible() {
                self.window
                    .dispatch_event(WindowEvent::WindowActiveChanged(false));
                backend.hide()?;
            }
            return Ok(());
        }

        self.sync_model_if_changed(model);
        if self.placement_dirty {
            self.apply_placement(backend);
            self.placement_dirty = false;
        }

        let scale = sanitize_scale(backend.scale_factor());
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "surface logical dimensions fit in f32 and scaled result is clamped to >= 1.0"
        )]
        let to_phys = |w: u32, h: u32| {
            (
                ((w as f32) * scale).round().max(1.0) as u32,
                ((h as f32) * scale).round().max(1.0) as u32,
            )
        };
        let prev_size = self.last_size;
        let next_size = self.ensure_surface_size(backend, model)?;
        let (phys_w, phys_h) = to_phys(next_size.width, next_size.height);
        if next_size != prev_size || (scale - self.last_scale).abs() > f32::EPSILON {
            set_window_physical_size_and_scale(&self.window, phys_w, phys_h, scale);
            self.last_scale = scale;
        }
        self.render_into_backend(backend, phys_w, phys_h)?;
        // Conditional Slint children (e.g. compact indicator keys/error) may expand card size
        // only after the first layout pass; resize and re-render once so the surface never clips.
        let post_size = self.measure_logical_size(model);
        if post_size != next_size {
            backend.show(post_size)?;
            self.last_size = post_size;
            let (post_phys_w, post_phys_h) = to_phys(post_size.width, post_size.height);
            set_window_physical_size_and_scale(&self.window, post_phys_w, post_phys_h, scale);
            self.render_into_backend(backend, post_phys_w, post_phys_h)?;
        }
        // Read card geometry after rendering so Slint has evaluated the current frame's layout.
        let region = (!self.hud.get_is_frameless_indicator()).then(|| SurfaceBlurRegion {
            x: round_logical_i32(self.hud.get_card_x()),
            y: round_logical_i32(self.hud.get_card_y()),
            width: round_logical_i32(self.hud.get_card_width().max(0.0)),
            height: round_logical_i32(self.hud.get_card_height().max(0.0)),
            radius: round_logical_i32(self.hud.get_card_radius().max(0.0)),
        });
        backend.set_blur_region(region);
        Ok(())
    }

    pub fn apply_placement<B: DisplayBackend>(&self, backend: &mut B) {
        backend.set_placement(SurfacePlacement {
            anchor: self.last_appearance.hud_anchor,
            margin: self.last_appearance.hud_margin,
        });
    }

    fn sync_model_if_changed(&mut self, model: &HudViewModel) {
        if self.last_model.as_ref() == Some(model) {
            return;
        }
        let items_changed = self
            .last_model
            .as_ref()
            .is_none_or(|prev| prev.items != model.items);
        if items_changed {
            sync_items(&self.hud, &model.items);
        }
        sync_view_model(&self.hud, model);
        self.last_model = Some(model.clone());
    }

    fn ensure_surface_size<B: DisplayBackend>(
        &mut self,
        backend: &mut B,
        model: &HudViewModel,
    ) -> Result<SurfaceGeometry, BackendError> {
        let was_hidden = !backend.is_visible();
        let next_size = self.measure_logical_size(model);
        if next_size != self.last_size || was_hidden {
            backend.show(next_size)?;
            if was_hidden {
                self.window
                    .dispatch_event(WindowEvent::WindowActiveChanged(true));
            }
            self.last_size = next_size;
        }
        Ok(next_size)
    }

    fn render_into_backend<B: DisplayBackend>(
        &mut self,
        backend: &mut B,
        phys_w: u32,
        phys_h: u32,
    ) -> Result<(), BackendError> {
        let width_usize = phys_w as usize;
        let height_usize = phys_h as usize;
        let px_count = width_usize * height_usize;
        if self.pixel_buf.len() != px_count {
            self.pixel_buf
                .resize(px_count, PremultipliedRgbaColor::default());
        }
        self.pixel_buf.fill(PremultipliedRgbaColor::default());
        self.window.request_redraw();
        let window = &self.window;
        let pixel_buf = &mut self.pixel_buf;
        backend.draw_with_buffer(phys_w, phys_h, |buf, stride_bytes| {
            if stride_bytes > width_usize * 4 {
                buf.fill(0);
            }
            window.draw_if_needed(|renderer| {
                renderer.render(pixel_buf, width_usize);
            });
            copy_premul_to_buffer(pixel_buf, width_usize, height_usize, buf, stride_bytes);
            Ok(())
        })
    }

    pub fn forward_input_event(&self, event: &InputEvent) {
        if !self.hud.get_is_input_mode() {
            return;
        }
        match event {
            InputEvent::KeyPress {
                binding,
                text,
                is_repeat,
            } => {
                if let Some(s) = key_event_text(binding, text.as_deref()) {
                    let ev = if *is_repeat {
                        WindowEvent::KeyPressRepeated { text: s }
                    } else {
                        WindowEvent::KeyPressed { text: s }
                    };
                    self.window.dispatch_event(ev);
                }
            }
            InputEvent::KeyRelease { binding } => {
                if let Some(s) = key_event_text(binding, None) {
                    self.window
                        .dispatch_event(WindowEvent::KeyReleased { text: s });
                }
            }
            InputEvent::SurfaceClosed | InputEvent::Resized { .. } => {}
        }
    }

    pub fn bind_input_callbacks<FSubmit, FCancel>(&self, mut on_submit: FSubmit, on_cancel: FCancel)
    where
        FSubmit: FnMut(String) + 'static,
        FCancel: FnMut() + 'static,
    {
        self.hud.on_input_submitted(move |text| {
            on_submit(text.into());
        });
        self.hud.on_input_cancelled(on_cancel);
    }

    #[must_use]
    pub fn tick_animations(&self) -> bool {
        slint::platform::update_timers_and_animations();
        self.window.has_active_animations()
    }
}

fn key_event_text(binding: &KeyBinding, text: Option<&str>) -> Option<SharedString> {
    if binding.modifiers.has_non_shift() {
        return None;
    }
    let special = match binding.code {
        KeyCode::Enter => Some(SharedString::from(Key::Return)),
        KeyCode::Escape => Some(SharedString::from(Key::Escape)),
        KeyCode::Backspace => Some(SharedString::from(Key::Backspace)),
        KeyCode::Tab => Some(SharedString::from(Key::Tab)),
        KeyCode::Delete => Some(SharedString::from(Key::Delete)),
        KeyCode::Left => Some(SharedString::from(Key::LeftArrow)),
        KeyCode::Right => Some(SharedString::from(Key::RightArrow)),
        KeyCode::Up => Some(SharedString::from(Key::UpArrow)),
        KeyCode::Down => Some(SharedString::from(Key::DownArrow)),
        KeyCode::Home => Some(SharedString::from(Key::Home)),
        KeyCode::End => Some(SharedString::from(Key::End)),
        KeyCode::Space => Some(SharedString::from(" ")),
        _ => None,
    };
    if special.is_some() {
        return special;
    }
    if let Some(txt) = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) {
        return Some(SharedString::from(txt));
    }
    match binding.code {
        KeyCode::Char(c) => Some(SharedString::from(c.to_string())),
        _ => None,
    }
}

fn copy_premul_to_buffer(
    pixels: &[PremultipliedRgbaColor],
    width: usize,
    height: usize,
    dst: &mut [u8],
    stride_bytes: usize,
) {
    for y in 0..height {
        let row_start = y * stride_bytes;
        let row_end = (row_start + width * 4).min(dst.len());
        if row_start >= dst.len() {
            break;
        }
        let row = &mut dst[row_start..row_end];
        let src_start = y * width;
        for (x, dst_px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if let Some(px) = pixels.get(src_start + x) {
                dst_px[0] = px.red;
                dst_px[1] = px.green;
                dst_px[2] = px.blue;
                dst_px[3] = px.alpha;
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "logical HUD coordinates are bounded to screen dimensions"
)]
fn round_logical_i32(value: f32) -> i32 {
    value.round() as i32
}

#[cfg(test)]
#[path = "hud_runtime_tests.rs"]
mod tests;
