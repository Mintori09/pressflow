pub mod backend;
pub mod executor;
pub mod presenter;
pub mod state;

pub use backend::{
    BackendError, BackendType, DisplayBackend, EnvironmentDetector, MonitorRect, SurfaceGeometry,
};
pub use executor::{ActionExecutor, ExecutionError, ExecutionOutcome};
pub use presenter::{HudItem, HudPresenter, HudViewModel, PresenterError};
pub use state::{SessionState, StateMachine};
