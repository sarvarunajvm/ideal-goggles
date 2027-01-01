//! Local SQLite persistence layer and typed repositories for Ideal Goggles.
//!
//! Wraps a bundled `rusqlite::Connection` configured with WAL mode, `foreign_keys = ON`,
//! an 8 MiB page cache, a 5-second busy timeout, and versioned atomic migrations from
//! `ideal-goggles-migrations`.
//!
//! Encrypted biometric repositories for `people` and `faces` are intentionally scoped
//! to Milestone M4.8–M4.10 once opt-in consent and AEAD keyring integration land.

pub mod error;
pub mod repos;

pub use error::DatabaseError;

use ideal_goggles_domain::CapabilityState;
use ideal_goggles_migrations::{
    apply_connection_pragmas, has_fts5, now_epoch_secs, run_migrations, MigrationReport,
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::fs;
use std::path::{Path, PathBuf};

/// Reports the current native implementation status of this crate.
///
/// Stays [`CapabilityState::NotYetMigrated`] until legacy DB migration (M2.4),
/// config import (M2.5), and the M2.6 verification gate complete.
#[must_use]
pub const fn status() -> CapabilityState {
    CapabilityState::NotYetMigrated
}

/// Owned handle to a migrated local Ideal Goggles SQLite database.
pub struct Database {
    conn: Connection,
    path: Option<PathBuf>,
    last_migration: MigrationReport,
}

impl Database {
    /// Opens (or creates) a SQLite database at `path`, applies private permissions on
    /// Unix (`0o700` parent directory, `0o600` database file), enables PRAGMAs, and
    /// runs pending migrations atomically.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DatabaseError> {
        let path = path.as_ref().to_path_buf();
        let existed = path.exists();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            ensure_private_dir(parent)?;
        }

        let mut conn = Connection::open(&path)?;
        if !existed {
            set_private_file(&path)?;
        }
        apply_connection_pragmas(&conn)?;
        let last_migration = run_migrations(&mut conn, now_epoch_secs())?;
        tracing::info!(
            target: "ideal_goggles_database",
            schema_version = last_migration.current_version,
            applied = ?last_migration.applied_versions,
            "opened local SQLite database"
        );
        Ok(Self {
            conn,
            path: Some(path),
            last_migration,
        })
    }

    /// Opens a fresh in-memory SQLite database with PRAGMAs and authoritative migrations applied.
    pub fn open_in_memory() -> Result<Self, DatabaseError> {
        let mut conn = Connection::open_in_memory()?;
        apply_connection_pragmas(&conn)?;
        let last_migration = run_migrations(&mut conn, now_epoch_secs())?;
        Ok(Self {
            conn,
            path: None,
            last_migration,
        })
    }

    /// Returns the filesystem path of this database, or `None` for an in-memory instance.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Returns the migration report produced when this handle was opened.
    #[must_use]
    pub fn last_migration(&self) -> &MigrationReport {
        &self.last_migration
    }

    /// Borrows the underlying `rusqlite::Connection` for repository reads/writes.
    #[must_use]
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Mutably borrows the underlying `rusqlite::Connection` (e.g. for transactions).
    #[must_use]
    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Executes `f` inside an immediate SQLite transaction, committing on `Ok` and
    /// rolling back automatically on `Err`.
    pub fn with_transaction<T, F>(&mut self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Transaction<'_>) -> Result<T, DatabaseError>,
    {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    /// Reports whether the linked SQLite engine enables FTS5.
    pub fn fts5_enabled(&self) -> Result<bool, DatabaseError> {
        Ok(has_fts5(&self.conn)?)
    }

    /// Returns the persisted `schema_version` setting value if present.
    pub fn schema_version(&self) -> Result<Option<String>, DatabaseError> {
        Ok(repos::get_setting(&self.conn, "schema_version")?.map(|s| s.value))
    }

    /// Runs `PRAGMA integrity_check` and returns `"ok"` on a healthy database.
    pub fn integrity_check(&self) -> Result<String, DatabaseError> {
        Ok(self
            .conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))?)
    }

    /// Runs `PRAGMA foreign_key_check` and returns the count of FK violations (`0` when clean).
    pub fn foreign_key_violations(&self) -> Result<usize, DatabaseError> {
        let mut stmt = self.conn.prepare("PRAGMA foreign_key_check")?;
        let count = stmt.query_map([], |_row| Ok(()))?.count();
        Ok(count)
    }
}

fn ensure_private_dir(dir: &Path) -> Result<(), std::io::Error> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn set_private_file(path: &Path) -> Result<(), std::io::Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
