pub mod backend;
pub mod backend_helpers;
pub mod blur;
pub mod error;
mod handlers;
pub mod keyboard;
pub mod layer;
pub mod pixel;
pub mod scale;

pub use backend::{WaylandBackend, WaylandState};
pub use backend_helpers::{
    attach_to_calloop, compute_buffer_layout, resolve_configured_size, select_shm_format,
};
pub use error::WaylandError;
pub use keyboard::{is_standalone_modifier, map_keysym_to_binding, map_modifiers};
pub use layer::{LayerPlacement, map_placement};
pub use pixel::{clear_transparent, swizzle_rgba_to_bgra};
pub use scale::ScaleTracker;
