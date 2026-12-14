//! Error types for kuid

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Error, Debug)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Model error: {0}")]
    Model(String),

    #[error("Backend error: {0}")]
    Backend(String),

    #[error("Scheduler error: {0}")]
    Scheduler(String),

    #[error("IPC error: {0}")]
    Ipc(String),

    #[error("Model not found: {0}")]
    ModelNotFound(String),

    #[error("Model already loaded: {0}")]
    ModelAlreadyLoaded(String),

    #[error("Out of memory")]
    OutOfMemory,

    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    #[error("Backend not available: {0}")]
    BackendNotAvailable(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Error::Internal(e.to_string())
    }
}