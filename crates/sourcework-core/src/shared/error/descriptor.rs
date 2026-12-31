//! Single source of truth for classifying [`AppError`] variants.
//!
//! Previously, every new `AppError` variant had to be added across separate
//! ~50-arm match tables (`ErrorCode`, `ApiError`, `to_user_friendly_message`,
//! `is_fatal`). Consolidating all classification metadata into
//! [`AppError::describe`] ensures the compiler enforces one complete definition
//! per variant.

use crate::shared::error::AppError;
use crate::shared::ipc::{
    application_error_to_api, domain_error_to_api, sanitize_database_error, ErrorCode,
};

/// Sanitization log notice emitted when converting an error whose raw message
/// is scrubbed before crossing the IPC boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SanitizeLog {
    Error(&'static str),
    Warn(&'static str),
}

/// Complete classification metadata for an [`AppError`] value.
#[derive(Debug, Clone)]
pub struct AppErrorDescriptor {
    /// Machine-readable IPC error code.
    pub code: ErrorCode,
    /// Human-readable IPC summary message.
    pub ipc_message: String,
    /// Optional sanitized IPC details (`None` when raw details must stay server-side).
    pub ipc_details: Option<String>,
    /// Optional override used by [`AppError::to_user_friendly_message`]; `None`
    /// falls back to `Display`.
    pub user_friendly_override: Option<&'static str>,
    /// Whether this failure is fatal (requires restart or operator intervention).
    pub fatal: bool,
    /// Optional server-side log entry emitted when scrubbing raw details at the
    /// IPC boundary.
    pub sanitize_log: Option<SanitizeLog>,
}

impl AppErrorDescriptor {
    fn new(code: ErrorCode, ipc_message: impl Into<String>, ipc_details: Option<String>) -> Self {
        Self {
            code,
            ipc_message: ipc_message.into(),
            ipc_details,
            user_friendly_override: None,
            fatal: false,
            sanitize_log: None,
        }
    }

    fn fatal(mut self) -> Self {
        self.fatal = true;
        self
    }

    fn user_friendly(mut self, message: &'static str) -> Self {
        self.user_friendly_override = Some(message);
        self
    }

    fn sanitize_log(mut self, log: SanitizeLog) -> Self {
        self.sanitize_log = Some(log);
        self
    }
}

impl AppError {
    /// Single descriptor table classifying every [`AppError`] variant for IPC
    /// error codes, sanitized `ApiError` payloads, user-friendly messaging, and
    /// fatality checks.
    pub fn describe(&self) -> AppErrorDescriptor {
        match self {
            AppError::Context { context, source } => {
                let mut inner = source.describe();
                inner.ipc_message = format!("{context}: {}", inner.ipc_message);
                inner
            }
            AppError::Domain(domain_err) => {
                let api = domain_error_to_api(domain_err);
                AppErrorDescriptor::new(api.code, api.message, api.details)
            }
            AppError::Application(app_err) => {
                let api = application_error_to_api(app_err);
                AppErrorDescriptor::new(api.code, api.message, api.details)
            }

            // Configuration errors
            AppError::InvalidConfig(details) => AppErrorDescriptor::new(
                ErrorCode::InvalidConfig,
                "Invalid configuration",
                Some(details.clone()),
            ),
            AppError::WindowTooSmall(details) => AppErrorDescriptor::new(
                ErrorCode::WindowTooSmall,
                "Context window is too small",
                Some(details.clone()),
            ),
            AppError::LearningModelNotSet(details) => AppErrorDescriptor::new(
                ErrorCode::LearningModelNotSet,
                "No Learning model is set",
                Some(details.clone()),
            ),
            AppError::ModelServerCannotStart(details) => AppErrorDescriptor::new(
                ErrorCode::ModelLoadError,
                "The model server could not start",
                Some(details.clone()),
            ),

            // Resource & permission errors
            AppError::NotFound(msg) => {
                AppErrorDescriptor::new(ErrorCode::NotFound, format!("Not found: {msg}"), None)
            }
            AppError::PermissionDenied(msg) => AppErrorDescriptor::new(
                ErrorCode::PermissionDenied,
                format!("Permission denied: {msg}"),
                None,
            )
            .user_friendly("Access denied. Please check file permissions."),

            // Validation & state errors
            AppError::InvalidInput(msg) => {
                AppErrorDescriptor::new(ErrorCode::InvalidInput, msg.clone(), None)
            }
            AppError::PromptExceedsWindow { message, .. } => {
                AppErrorDescriptor::new(ErrorCode::PromptExceedsWindow, message.clone(), None)
            }
            AppError::ValidationFailed(msg) => AppErrorDescriptor::new(
                ErrorCode::ValidationError,
                format!("Validation failed: {msg}"),
                None,
            ),
            AppError::Conflict(msg) => {
                AppErrorDescriptor::new(ErrorCode::Conflict, msg.clone(), None)
            }
            AppError::InvalidState(msg) => {
                AppErrorDescriptor::new(ErrorCode::InvalidState, msg.clone(), None)
            }
            AppError::Cancelled(msg) => {
                AppErrorDescriptor::new(ErrorCode::Cancelled, msg.clone(), None)
            }

            // File errors
            AppError::FileNotFound { path } => AppErrorDescriptor::new(
                ErrorCode::FileNotFound,
                format!("File not found: {path}"),
                None,
            ),
            AppError::FileTooLarge {
                path,
                size_bytes,
                max_size_bytes,
            } => AppErrorDescriptor::new(
                ErrorCode::FileTooLarge,
                format!("File too large: {path}"),
                Some(format!(
                    "Size: {size_bytes} bytes, Max: {max_size_bytes} bytes"
                )),
            )
            .user_friendly("This file is too large to process. Try a smaller file."),
            AppError::UnsupportedFileType {
                path,
                detected_type,
            } => AppErrorDescriptor::new(
                ErrorCode::UnsupportedFileType,
                format!("Unsupported file type: {path}"),
                Some(format!("Detected type: {detected_type}")),
            )
            .user_friendly("This file type is not supported."),
            AppError::FileRead { path, reason } => AppErrorDescriptor::new(
                ErrorCode::FileReadError,
                format!("Failed to read file: {path}"),
                Some(reason.clone()),
            ),
            AppError::FileStorage(msg) | AppError::FileSystem(msg) => AppErrorDescriptor::new(
                ErrorCode::FileSystemError,
                "File system error",
                Some(msg.clone()),
            ),
            AppError::Io { message, .. } => AppErrorDescriptor::new(
                ErrorCode::FileSystemError,
                "I/O error",
                Some(message.clone()),
            ),

            // Database errors
            AppError::DatabaseBusy(msg) => AppErrorDescriptor::new(
                ErrorCode::DatabaseBusy,
                "Database busy",
                Some(sanitize_database_error(msg)),
            ),
            AppError::Database(msg) => AppErrorDescriptor::new(
                ErrorCode::DatabaseError,
                "Database error",
                Some(sanitize_database_error(msg)),
            )
            .fatal(),
            AppError::Migration(msg) => AppErrorDescriptor::new(
                ErrorCode::MigrationError,
                "Database migration failed",
                Some(sanitize_database_error(msg)),
            )
            .fatal()
            .sanitize_log(SanitizeLog::Error(
                "Database migration error sanitized at IPC boundary",
            )),

            // Network errors
            AppError::Network(msg) => {
                AppErrorDescriptor::new(ErrorCode::NetworkError, "Network error", Some(msg.clone()))
                    .user_friendly(
                        "Network connection issue. Please check your internet connection.",
                    )
            }
            AppError::HttpStatus { message, .. } => {
                AppErrorDescriptor::new(ErrorCode::HttpStatus, message.clone(), None)
            }
            AppError::InvalidUrl(msg) => {
                AppErrorDescriptor::new(ErrorCode::InvalidInput, "Invalid URL", Some(msg.clone()))
            }
            AppError::RateLimitExceeded(msg) => AppErrorDescriptor::new(
                ErrorCode::RateLimitExceeded,
                "Rate limit exceeded",
                Some(msg.clone()),
            ),

            // Service & model errors
            AppError::ServiceNotAvailable(msg) => AppErrorDescriptor::new(
                ErrorCode::ServiceNotAvailable,
                "Service not available",
                Some(msg.clone()),
            ),
            AppError::InsufficientMemory(msg) => AppErrorDescriptor::new(
                ErrorCode::ServiceNotAvailable,
                "Insufficient memory",
                Some(msg.clone()),
            ),
            AppError::ModelRejected(msg) => AppErrorDescriptor::new(
                ErrorCode::ModelRejected,
                "The model rejected the request",
                Some(msg.clone()),
            ),
            AppError::ModelAnswerUnusable(msg) | AppError::AnswerOverBudget(msg) => {
                AppErrorDescriptor::new(
                    ErrorCode::ModelAnswerUnusable,
                    "The model's answer could not be used",
                    Some(msg.clone()),
                )
            }
            AppError::AnswerCutOff(msg) => AppErrorDescriptor::new(
                ErrorCode::AnswerCutOff,
                "The model's answer could not be used",
                Some(msg.clone()),
            ),
            AppError::AiModelsNotInstalled(msg) => AppErrorDescriptor::new(
                ErrorCode::ModelNotLoaded,
                if msg.trim().is_empty() {
                    "AI model not available".to_string()
                } else {
                    msg.clone()
                },
                Some(msg.clone()),
            ),
            AppError::ModelLoadFailed(msg) => AppErrorDescriptor::new(
                ErrorCode::ModelLoadError,
                if msg.trim().is_empty() {
                    "Failed to load AI model".to_string()
                } else {
                    msg.clone()
                },
                Some(msg.clone()),
            ),

            // Processing errors
            AppError::EmbeddingFailed { reason } => AppErrorDescriptor::new(
                ErrorCode::EmbeddingError,
                "Embedding generation failed",
                Some(reason.clone()),
            ),
            AppError::ContentExtraction { path, reason } => AppErrorDescriptor::new(
                ErrorCode::ExtractionError,
                format!("Content extraction failed: {path} ({reason})"),
                Some(reason.clone()),
            ),
            AppError::TokenizationError { reason } => AppErrorDescriptor::new(
                ErrorCode::TokenizationError,
                "Tokenization error",
                Some(reason.clone()),
            ),
            AppError::Serialization(msg) => AppErrorDescriptor::new(
                ErrorCode::SerializationError,
                "Serialization failed",
                Some(msg.clone()),
            ),
            AppError::Deserialization(msg) | AppError::Parsing(msg) => AppErrorDescriptor::new(
                ErrorCode::DeserializationError,
                "Deserialization failed",
                Some(msg.clone()),
            ),
            AppError::Json {
                message,
                line,
                column,
            } => AppErrorDescriptor::new(
                ErrorCode::ParsingError,
                "JSON parsing error",
                Some(format!("{line}:{column}: {message}")),
            ),

            // Concurrency errors
            AppError::ConcurrentModification { resource, details } => AppErrorDescriptor::new(
                ErrorCode::ConcurrentModification,
                format!("Concurrent modification: {resource}"),
                Some(details.clone()),
            ),

            // Backup errors
            AppError::BackupCreationFailed(msg) => AppErrorDescriptor::new(
                ErrorCode::BackupCreationFailed,
                "Backup creation failed",
                Some(msg.clone()),
            ),
            AppError::BackupRestoreFailed(msg) => AppErrorDescriptor::new(
                ErrorCode::BackupRestoreFailed,
                "Backup restore failed",
                Some(msg.clone()),
            ),
            AppError::BackupCorrupted(msg) => AppErrorDescriptor::new(
                ErrorCode::BackupCorrupted,
                "Backup file is corrupted",
                Some(msg.clone()),
            )
            .fatal(),

            // Security errors
            AppError::Security(msg) => AppErrorDescriptor::new(
                ErrorCode::SecurityViolation,
                "Security error",
                Some(msg.clone()),
            ),
            AppError::KeyringError(_) => AppErrorDescriptor::new(
                ErrorCode::SecurityViolation,
                "Credential storage error",
                None,
            )
            .sanitize_log(SanitizeLog::Warn("Keyring error sanitized at IPC boundary")),

            // Generic & domain-specific errors
            AppError::InvalidData(msg) => {
                AppErrorDescriptor::new(ErrorCode::InvalidInput, "Invalid data", Some(msg.clone()))
            }
            AppError::Storage(msg) => AppErrorDescriptor::new(
                ErrorCode::InternalError,
                "Storage error",
                Some(msg.clone()),
            ),
            AppError::LessonHeld(msg) => AppErrorDescriptor::new(
                ErrorCode::LessonHeld,
                if msg.trim().is_empty() {
                    "Lesson held back for review".to_string()
                } else {
                    msg.clone()
                },
                None,
            ),
            AppError::ForUser(msg) => {
                AppErrorDescriptor::new(ErrorCode::InternalError, msg.clone(), None)
            }
            AppError::InternalError(_) | AppError::Other(_) => {
                AppErrorDescriptor::new(ErrorCode::InternalError, "Internal error", None)
                    .sanitize_log(SanitizeLog::Error(
                        "Internal error sanitized at IPC boundary",
                    ))
            }
        }
    }
}
