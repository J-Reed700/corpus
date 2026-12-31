//! Mapping application, domain, I/O, database and serialization errors onto `ApiError`.
use super::*;
use crate::shared::error::SanitizeLog;

/// The code of a domain error.
impl From<&DomainError> for ErrorCode {
    fn from(err: &DomainError) -> Self {
        match err {
            DomainError::EntityNotFound { .. } => ErrorCode::NotFound,
            DomainError::InvalidState { .. } => ErrorCode::InvalidState,
            DomainError::ValidationFailed { .. } => ErrorCode::ValidationError,
            DomainError::UnsupportedFileType { .. } => ErrorCode::UnsupportedFileType,
            DomainError::FileTooLarge { .. } => ErrorCode::FileTooLarge,
            DomainError::ConcurrentModification { .. } => ErrorCode::ConcurrentModification,
            DomainError::ConstraintViolation { .. } => ErrorCode::ConstraintViolation,
        }
    }
}

/// The code of an application error.
impl From<&ApplicationError> for ErrorCode {
    fn from(err: &ApplicationError) -> Self {
        match err {
            ApplicationError::Domain(domain_err) => ErrorCode::from(domain_err),
            ApplicationError::InvalidConfig { .. } => ErrorCode::InvalidConfig,
            ApplicationError::ServiceNotAvailable { .. } => ErrorCode::ServiceNotAvailable,
            ApplicationError::SerializationFailed { .. } => ErrorCode::SerializationError,
            ApplicationError::DeserializationFailed { .. } => ErrorCode::DeserializationError,
            ApplicationError::JsonError { .. } | ApplicationError::ParsingError { .. } => {
                ErrorCode::ParsingError
            }
            ApplicationError::UseCaseFailed { .. } | ApplicationError::MappingError { .. } => {
                ErrorCode::ProcessingError
            }
        }
    }
}

/// The one code of an error, for the frontend, the logs and the audit records.
impl From<&AppError> for ErrorCode {
    fn from(err: &AppError) -> Self {
        err.describe().code
    }
}

/// Project a [`DomainError`] reference into an [`ApiError`].
pub(crate) fn domain_error_to_api(err: &DomainError) -> ApiError {
    let code = ErrorCode::from(err);
    match err {
        DomainError::EntityNotFound {
            entity_type,
            identifier,
        } => ApiError {
            code,
            message: format!("{entity_type} not found"),
            details: Some(format!("Identifier: {identifier}")),
        },
        DomainError::InvalidState { details } => ApiError {
            code,
            message: "Invalid state".to_string(),
            details: Some(details.clone()),
        },
        DomainError::ValidationFailed { field, reason } => ApiError {
            code,
            message: format!("Validation failed for field '{field}'"),
            details: Some(reason.clone()),
        },
        DomainError::UnsupportedFileType {
            path,
            detected_type,
        } => ApiError {
            code,
            message: format!("Unsupported file type: {}", path.display()),
            details: detected_type.clone(),
        },
        DomainError::FileTooLarge {
            path,
            size_bytes,
            max_size_bytes,
        } => ApiError {
            code,
            message: format!("File too large: {}", path.display()),
            details: Some(format!(
                "Size: {size_bytes} bytes, Max: {max_size_bytes} bytes"
            )),
        },
        DomainError::ConcurrentModification { resource, details } => ApiError {
            code,
            message: format!("Concurrent modification: {resource}"),
            details: Some(details.clone()),
        },
        DomainError::ConstraintViolation { constraint } => ApiError {
            code,
            message: "Constraint violation".to_string(),
            details: Some(constraint.clone()),
        },
    }
}

/// Project an [`ApplicationError`] reference into an [`ApiError`].
pub(crate) fn application_error_to_api(err: &ApplicationError) -> ApiError {
    let code = ErrorCode::from(err);
    match err {
        ApplicationError::Domain(domain_err) => domain_error_to_api(domain_err),
        ApplicationError::InvalidConfig { details } => ApiError {
            code,
            message: "Invalid configuration".to_string(),
            details: Some(details.clone()),
        },
        ApplicationError::ServiceNotAvailable { service, reason } => ApiError {
            code,
            message: format!("Service '{service}' not available"),
            details: Some(reason.clone()),
        },
        ApplicationError::SerializationFailed { context, reason } => ApiError {
            code,
            message: format!("Serialization failed for {context}"),
            details: Some(reason.clone()),
        },
        ApplicationError::DeserializationFailed { context, reason } => ApiError {
            code,
            message: format!("Deserialization failed for {context}"),
            details: Some(reason.clone()),
        },
        ApplicationError::JsonError {
            message,
            line,
            column,
        } => ApiError {
            code,
            message: "JSON parsing error".to_string(),
            details: Some(format!("{line}:{column}: {message}")),
        },
        ApplicationError::ParsingError { context, reason } => ApiError {
            code,
            message: format!("Parsing error in {context}"),
            details: Some(reason.clone()),
        },
        ApplicationError::UseCaseFailed { use_case, reason } => ApiError {
            code,
            message: format!("Use case '{use_case}' failed"),
            details: Some(reason.clone()),
        },
        ApplicationError::MappingError { context, reason } => ApiError {
            code,
            message: format!("Mapping error in {context}"),
            details: Some(reason.clone()),
        },
    }
}

/// Convert ApplicationError (application layer) to ApiError
impl From<ApplicationError> for ApiError {
    fn from(err: ApplicationError) -> Self {
        application_error_to_api(&err)
    }
}

/// Convert AppError (shared layer) to ApiError via [`AppError::describe`].
impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        let descriptor = err.describe();
        if let Some(log) = descriptor.sanitize_log {
            match log {
                SanitizeLog::Error(note) => tracing::error!(error = %err, "{note}"),
                SanitizeLog::Warn(note) => tracing::warn!(error = %err, "{note}"),
            }
        }
        ApiError {
            code: descriptor.code,
            message: descriptor.ipc_message,
            details: descriptor.ipc_details,
        }
    }
}

/// Convert DomainError to ApiError
impl From<DomainError> for ApiError {
    fn from(err: DomainError) -> Self {
        domain_error_to_api(&err)
    }
}

/// Convert anyhow::Error to ApiError
impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        tracing::error!(error = %format!("{:#}", err), "Unhandled error sanitized at IPC boundary");
        ApiError {
            code: ErrorCode::InternalError,
            message: "Internal error".to_string(),
            details: None,
        }
    }
}

/// Convert std::io::Error to ApiError
impl From<std::io::Error> for ApiError {
    fn from(err: std::io::Error) -> Self {
        use std::io::ErrorKind;

        let code = match err.kind() {
            ErrorKind::NotFound => ErrorCode::FileNotFound,
            ErrorKind::PermissionDenied => ErrorCode::PermissionDenied,
            ErrorKind::TimedOut => ErrorCode::Timeout,
            ErrorKind::InvalidInput | ErrorKind::InvalidData => ErrorCode::InvalidInput,
            _ => ErrorCode::FileSystemError,
        };

        ApiError {
            code,
            message: "I/O error".to_string(),
            details: Some(err.to_string()),
        }
    }
}

/// Convert serde_json::Error to ApiError
impl From<serde_json::Error> for ApiError {
    fn from(err: serde_json::Error) -> Self {
        ApiError {
            code: ErrorCode::SerializationError,
            message: "JSON serialization error".to_string(),
            details: Some(err.to_string()),
        }
    }
}

/// Convert a database failure to ApiError by what kind of failure it was.
impl From<crate::shared::persistence::PersistenceError> for ApiError {
    fn from(err: crate::shared::persistence::PersistenceError) -> Self {
        use crate::shared::persistence::PersistenceErrorKind as Kind;

        let (code, message) = match err.kind() {
            Kind::NotFound => (ErrorCode::NotFound, "Record not found"),
            Kind::Busy => (ErrorCode::DatabaseBusy, "Database busy"),
            Kind::Closed => (
                ErrorCode::DatabaseConnectionError,
                "Database connection error",
            ),
            Kind::Misconfigured => (ErrorCode::InvalidConfig, "Database configuration error"),
            Kind::Other => (ErrorCode::DatabaseError, "Database error"),
        };

        ApiError {
            code,
            message: message.to_string(),
            details: Some(sanitize_database_error(&err.to_string())),
        }
    }
}
