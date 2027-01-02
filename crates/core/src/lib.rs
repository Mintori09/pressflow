pub mod backend;
pub mod executor;
pub mod presenter;
pub mod state;

pub use backend::{
    BackendError, BackendType, DisplayBackend, EnvironmentDetector, InputEvent, KeyboardMode,
    MonitorRect, SurfaceBlurRegion, SurfaceGeometry, SurfacePlacement, swizzle_rgba_to_bgra,
};
pub use executor::{ActionExecutor, ExecutionError, ExecutionOutcome};
pub use presenter::{
    HudItem, HudMode, HudPresenter, HudViewModel, PresenterError, build_hud_view_model,
};
pub use state::{SessionState, StateEffect, StateEvent, StateMachine};
