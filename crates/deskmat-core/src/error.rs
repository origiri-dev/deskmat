//! Error types for `deskmat-core`.

use thiserror::Error;

/// Core domain and configuration errors.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Configuration error: {0}")]
    Config(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization / Deserialization error: {0}")]
    Serialization(String),

    #[error("Invalid state transition: {0}")]
    InvalidState(String),
}

/// Convenience result type for `deskmat-core`.
pub type Result<T> = std::result::Result<T, CoreError>;
