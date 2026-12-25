use thiserror::Error;

#[derive(Debug, Error)]
pub enum WaylandError {
    #[error("failed to connect to Wayland display: {0}")]
    Connection(String),
    #[error("failed to initialize Wayland globals: {0}")]
    Globals(String),
    #[error("failed to allocate SHM buffer: {0}")]
    Shm(String),
}
