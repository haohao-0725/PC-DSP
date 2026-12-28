use thiserror::Error;

/// Error type for real-time audio engine, measurement, routing, NAM, and plugin operations.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("core error: {0}")]
    Core(#[from] pcdsp_core::CoreError),

    #[error("audio device error: {0}")]
    Device(String),

    #[error("routing / stream error: {0}")]
    Stream(String),

    #[error("measurement error: {0}")]
    Measurement(String),

    #[error("NAM inference error: {0}")]
    Nam(String),

    #[error("plugin host error: {0}")]
    Plugin(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
