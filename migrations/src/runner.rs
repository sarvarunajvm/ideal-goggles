//! Live `rusqlite` migration runner for Ideal Goggles.
//!
//! Executes each pending migration inside its own `BEGIN IMMEDIATE` transaction,
//! verifies SHA-256 checksums against `schema_migrations`, refuses newer DB schema
//! versions without mutating the database, and rolls back atomically on failure.

use crate::{
    plan_pending_migrations_with, validate_registry, Migration, MigrationError, CONNECTION_PRAGMAS,
    MIGRATIONS,
};
use rusqlite::{params, Connection, TransactionBehavior};
use std::time::{SystemTime, UNIX_EPOCH};

/// Summary returned after running pending migrations on a SQLite connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    /// Versions applied during this call (empty if the database was already current).
    pub applied_versions: Vec<u32>,
    /// Highest migration version recorded in `schema_migrations` after this call.
    pub current_version: u32,
}

/// Returns current Unix epoch seconds as a finite `f64` timestamp.
#[must_use]
pub fn now_epoch_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Applies [`CONNECTION_PRAGMAS`] (WAL mode, foreign keys ON, 8 MiB cache, 5s busy timeout).
pub fn apply_connection_pragmas(conn: &Connection) -> Result<(), MigrationError> {
    conn.execute_batch(CONNECTION_PRAGMAS)
        .map_err(|err| MigrationError::Sqlite(err.to_string()))
}

/// Returns SQLite compile options reported by `PRAGMA compile_options`.
pub fn sqlite_compile_options(conn: &Connection) -> Result<Vec<String>, MigrationError> {
    let mut stmt = conn
        .prepare("PRAGMA compile_options")
        .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
    let mut options = Vec::new();
    for row in rows {
        options.push(row.map_err(|err| MigrationError::Sqlite(err.to_string()))?);
    }
    Ok(options)
}

/// Returns `true` when the linked SQLite build enables the FTS5 virtual table module.
pub fn has_fts5(conn: &Connection) -> Result<bool, MigrationError> {
    Ok(sqlite_compile_options(conn)?
        .iter()
        .any(|opt| opt == "ENABLE_FTS5"))
}

/// Reads applied `(version, checksum_sha256)` pairs without creating or altering tables.
pub fn read_applied_migrations(conn: &Connection) -> Result<Vec<(u32, String)>, MigrationError> {
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations')",
            [],
            |row| row.get(0),
        )
        .map_err(|err| MigrationError::Sqlite(err.to_string()))?;

    if !exists {
        return Ok(Vec::new());
    }

    let mut stmt = conn
        .prepare("SELECT version, checksum_sha256 FROM schema_migrations ORDER BY version ASC")
        .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| MigrationError::Sqlite(err.to_string()))?;

    let mut applied = Vec::new();
    for row in rows {
        applied.push(row.map_err(|err| MigrationError::Sqlite(err.to_string()))?);
    }
    Ok(applied)
}

/// Runs all pending migrations from [`MIGRATIONS`] atomically using `now_epoch_secs`.
pub fn run_migrations(
    conn: &mut Connection,
    now_secs: f64,
) -> Result<MigrationReport, MigrationError> {
    run_migrations_with(conn, MIGRATIONS, now_secs)
}

/// Runs all pending migrations from an explicit slice (used directly by runner tests).
pub fn run_migrations_with(
    conn: &mut Connection,
    migrations: &[Migration],
    now_secs: f64,
) -> Result<MigrationReport, MigrationError> {
    validate_registry(migrations)?;
    if !now_secs.is_finite() || now_secs < 0.0 {
        return Err(MigrationError::InvalidTimestamp(format!(
            "applied_at must be a finite non-negative epoch timestamp, got {now_secs}"
        )));
    }

    let applied = read_applied_migrations(conn)?;
    let pending = plan_pending_migrations_with(migrations, &applied)?;

    let mut applied_versions = Vec::with_capacity(pending.len());
    for mig in pending {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| MigrationError::Sqlite(err.to_string()))?;

        tx.execute_batch(mig.sql).map_err(|err| {
            MigrationError::Sqlite(format!("migration {} ({}): {err}", mig.version, mig.name))
        })?;

        tx.execute(
            "INSERT INTO schema_migrations (version, name, checksum_sha256, applied_at) VALUES (?1, ?2, ?3, ?4)",
            params![mig.version, mig.name, mig.checksum_sha256(), now_secs],
        )
        .map_err(|err| {
            MigrationError::Sqlite(format!(
                "recording migration {} ({}) in schema_migrations: {err}",
                mig.version, mig.name
            ))
        })?;

        tx.commit().map_err(|err| {
            MigrationError::Sqlite(format!(
                "committing migration {} ({}): {err}",
                mig.version, mig.name
            ))
        })?;
        applied_versions.push(mig.version);
    }

    let current_version = applied
        .iter()
        .map(|(v, _)| *v)
        .chain(applied_versions.iter().copied())
        .max()
        .unwrap_or(0);

    Ok(MigrationReport {
        applied_versions,
        current_version,
    })
}
