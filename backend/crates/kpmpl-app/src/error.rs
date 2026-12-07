//! Application error type

use kpmpl_domain::MoneyError;

/// Application error - 13-code union
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("unauthenticated")]
    Unauthenticated,

    #[error("forbidden")]
    Forbidden,

    #[error("not found: {0}")]
    NotFound(String),

    #[error("validation failed: {0}")]
    ValidationFailed(String),

    #[error("domain rule violated: {0}")]
    DomainRule(String),

    #[error("duplicate candidate: {0}")]
    DuplicateCandidate(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("version conflict")]
    VersionConflict,

    #[error("rate limited")]
    RateLimited,

    #[error("network unavailable")]
    NetworkUnavailable,

    #[error("ERP unavailable")]
    ERPUnavailable,

    #[error("ERP query failed: {0}")]
    ERPQueryFailed(String),

    #[error("server error: {0}")]
    ServerError(String),
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => Self::NotFound("Resource not found".to_string()),
            sqlx::Error::Database(db_err) => {
                if db_err.message().contains("unique constraint") {
                    Self::DuplicateCandidate("Duplicate record".to_string())
                } else {
                    Self::ServerError(db_err.message().to_string())
                }
            }
            _ => Self::ServerError(err.to_string()),
        }
    }
}

impl From<MoneyError> for AppError {
    fn from(err: MoneyError) -> Self {
        match err {
            MoneyError::NegativeValue => Self::DomainRule("Negative value not allowed".to_string()),
            MoneyError::Overflow => Self::DomainRule("Overflow".to_string()),
            MoneyError::InvalidFormat => Self::DomainRule("Invalid decimal format".to_string()),
        }
    }
}
