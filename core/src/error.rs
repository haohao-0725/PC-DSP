use thiserror::Error;

/// Error type for all pure-logic operations in `pcdsp-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid parameter: {0}")]
    InvalidParameter(String),

    #[error("DAG graph validation failed: {0}")]
    GraphInvalid(String),

    #[error("acoustic analysis failed: {0}")]
    Acoustic(String),

    #[error("AutoEQ optimization failed: {0}")]
    AutoEq(String),

    #[error("codec parse error: {0}")]
    Parse(String),
}
