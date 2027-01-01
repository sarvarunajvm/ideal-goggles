//! Explicit error types for local SQLite persistence and repositories.

use ideal_goggles_migrations::MigrationError;
use thiserror::Error;

/// Errors returned by [`crate::Database`] operations and repository functions.
#[derive(Debug, Error)]
pub enum DatabaseError {
    /// Failed to create parent directory or adjust database file permissions.
    #[error("database I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Migration validation, drift detection, or execution failed.
    #[error("database migration error: {0}")]
    Migration(#[from] MigrationError),
    /// Underlying `rusqlite` operation failed.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Caller supplied invalid input (blank key, NaN timestamp, invalid range, etc.).
    #[error("invalid database input: {0}")]
    InvalidInput(String),
    /// Stored column value could not be decoded into the expected typed enum.
    #[error("corrupt or unrecognized database value: {0}")]
    InvalidData(String),
    /// Requested row does not exist.
    #[error("record not found: {0}")]
    NotFound(String),
}
