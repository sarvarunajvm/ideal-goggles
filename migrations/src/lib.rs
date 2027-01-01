//! Authoritative SQLite schema, versioned migration registry, and live `rusqlite`
//! runner for Ideal Goggles.
//!
//! Embedded SQL files live under `migrations/sql/` and serve as the single source
//! of truth replacing legacy dual Alembic / raw-SQL scripts (`D-19`).

pub mod legacy;
pub mod runner;

use ideal_goggles_domain::CapabilityState;
pub use legacy::{
    coerce_legacy_timestamp, create_rollback_backup, decode_legacy_clip_embedding_blob,
    decode_legacy_face_vector_blob, migrate_legacy_database, migrate_legacy_into_connection,
    parse_legacy_timestamp_str, LegacyMigrationReport,
};
pub use runner::{
    apply_connection_pragmas, has_fts5, now_epoch_secs, read_applied_migrations, run_migrations,
    run_migrations_with, sqlite_compile_options, MigrationReport,
};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt::Write as _;
use thiserror::Error;

/// Current highest migration version in [`MIGRATIONS`].
pub const LATEST_SCHEMA_VERSION: u32 = 2;

/// Connection-level SQLite PRAGMAs applied before running migrations or queries.
///
/// Matches legacy WAL/FK posture while raising page cache from 2 MiB to 8 MiB and
/// configuring a 5-second busy timeout for concurrent reader/writer safety.
pub const CONNECTION_PRAGMAS: &str = "\
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA cache_size = -8000;
PRAGMA busy_timeout = 5000;
PRAGMA temp_store = MEMORY;
";

/// All 19 authoritative core indexes from legacy `001_initial_schema.sql`
/// (restoring the 11 missing in Alembic, fixing defect `D-19`).
pub const AUTHORITATIVE_CORE_INDEXES: &[&str] = &[
    "idx_photos_sha1",
    "idx_photos_folder",
    "idx_photos_ext",
    "idx_photos_indexed_at",
    "idx_exif_shot_dt",
    "idx_faces_person_id",
    "idx_faces_confidence",
    "idx_thumbnails_format",
    "idx_photos_filename",
    "idx_photos_modified_ts",
    "idx_photos_created_ts",
    "idx_photos_folder_indexed",
    "idx_faces_file_id",
    "idx_exif_camera_make",
    "idx_exif_camera_model",
    "idx_exif_gps",
    "idx_embeddings_model",
    "idx_people_active",
    "idx_people_name",
];

/// Additional indexes introduced in migration `0002` for tags, OCR, and consent history.
pub const V2_EXTENSION_INDEXES: &[&str] = &[
    "idx_photo_tags_tag_id",
    "idx_ocr_text_language",
    "idx_consent_records_feature_time",
];

/// A single immutable, versioned SQLite migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration {
    /// Strictly increasing 1-based schema version identifier.
    pub version: u32,
    /// Stable human-readable migration name (unique across [`MIGRATIONS`]).
    pub name: &'static str,
    /// Embedded SQL body executed inside a runner-managed transaction.
    pub sql: &'static str,
}

impl Migration {
    /// Computes the lowercase 64-character SHA-256 hex digest of [`Self::sql`].
    #[must_use]
    pub fn checksum_sha256(&self) -> String {
        sha256_hex(self.sql.as_bytes())
    }
}

/// Ordered registry of all authoritative SQLite migrations.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "0001_authoritative_schema",
        sql: include_str!("../sql/0001_authoritative_schema.sql"),
    },
    Migration {
        version: 2,
        name: "0002_tags_ocr_consent_fts",
        sql: include_str!("../sql/0002_tags_ocr_consent_fts.sql"),
    },
];

/// Errors produced when validating migration metadata or detecting applied drift.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum MigrationError {
    /// Registry is empty or violates ordering/uniqueness invariants.
    #[error("invalid migration registry: {0}")]
    InvalidRegistry(String),
    /// Applied migration SQL digest differs from the compiled binary.
    #[error(
        "checksum mismatch for migration {version} ({name}): expected {expected}, found {actual}"
    )]
    ChecksumMismatch {
        /// Version number of the drifted migration.
        version: u32,
        /// Migration name.
        name: &'static str,
        /// Digest recorded in `schema_migrations`.
        expected: String,
        /// Digest of the embedded SQL in this build.
        actual: String,
    },
    /// Database reports a newer schema version than this build supports.
    #[error("database schema version {found} is newer than supported version {supported}")]
    UnsupportedNewerVersion {
        /// Schema version found in the database.
        found: u32,
        /// Highest schema version known to this build.
        supported: u32,
    },
    /// Supplied `applied_at` epoch timestamp is non-finite or negative.
    #[error("invalid migration timestamp: {0}")]
    InvalidTimestamp(String),
    /// Legacy database value could not be parsed or decoded safely.
    #[error("invalid legacy data: {0}")]
    InvalidData(String),
    /// Filesystem error while creating backups or writing migrated database files.
    #[error("migration I/O error: {0}")]
    Io(String),
    /// Underlying SQLite error raised while inspecting or executing migrations.
    #[error("sqlite migration error: {0}")]
    Sqlite(String),
}

/// Reports the current native implementation status of this crate.
#[must_use]
pub const fn status() -> CapabilityState {
    CapabilityState::Ready
}

/// Computes lowercase SHA-256 hex digest using the workspace `sha2` crate.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Validates ordering, uniqueness, non-empty bodies, and runner-owned transactions.
pub fn validate_registry(migrations: &[Migration]) -> Result<(), MigrationError> {
    if migrations.is_empty() {
        return Err(MigrationError::InvalidRegistry(
            "migration list must not be empty".to_owned(),
        ));
    }

    let mut prev_version = 0u32;
    let mut seen_names = HashSet::new();

    for mig in migrations {
        if mig.version == 0 || mig.version <= prev_version {
            return Err(MigrationError::InvalidRegistry(format!(
                "version {} must be strictly greater than {prev_version}",
                mig.version
            )));
        }
        prev_version = mig.version;

        if mig.name.trim().is_empty() || !seen_names.insert(mig.name) {
            return Err(MigrationError::InvalidRegistry(format!(
                "duplicate or empty migration name '{}'",
                mig.name
            )));
        }

        if mig.sql.trim().is_empty() {
            return Err(MigrationError::InvalidRegistry(format!(
                "migration {} ({}) SQL body is empty",
                mig.version, mig.name
            )));
        }

        if contains_top_level_tx_control(mig.sql) {
            return Err(MigrationError::InvalidRegistry(format!(
                "migration {} ({}) must not embed BEGIN/COMMIT/ROLLBACK; runner owns transactions",
                mig.version, mig.name
            )));
        }
    }

    Ok(())
}

/// Checks applied `(version, checksum_sha256)` pairs against [`MIGRATIONS`] and returns
/// the ordered slice of pending migrations to apply next.
pub fn plan_pending_migrations(
    applied: &[(u32, String)],
) -> Result<Vec<&'static Migration>, MigrationError> {
    plan_pending_migrations_with(MIGRATIONS, applied)
}

/// Checks applied `(version, checksum_sha256)` pairs against an explicit migration slice
/// and returns pending migrations in ascending version order.
pub fn plan_pending_migrations_with<'a>(
    migrations: &'a [Migration],
    applied: &[(u32, String)],
) -> Result<Vec<&'a Migration>, MigrationError> {
    validate_registry(migrations)?;
    let supported = migrations.last().map(|m| m.version).unwrap_or(0);

    for (version, recorded_checksum) in applied {
        let Some(known) = migrations.iter().find(|m| m.version == *version) else {
            if *version > supported {
                return Err(MigrationError::UnsupportedNewerVersion {
                    found: *version,
                    supported,
                });
            }
            return Err(MigrationError::InvalidRegistry(format!(
                "unknown applied migration version {version}"
            )));
        };

        let expected = known.checksum_sha256();
        if !recorded_checksum.eq_ignore_ascii_case(&expected) {
            return Err(MigrationError::ChecksumMismatch {
                version: *version,
                name: known.name,
                expected,
                actual: recorded_checksum.clone(),
            });
        }
    }

    let applied_versions: HashSet<u32> = applied.iter().map(|(v, _)| *v).collect();
    let pending = migrations
        .iter()
        .filter(|m| !applied_versions.contains(&m.version))
        .collect();
    Ok(pending)
}

fn contains_top_level_tx_control(sql: &str) -> bool {
    let mut in_trigger_body = false;
    let mut expecting_trigger_begin = false;
    let mut case_depth = 0usize;
    let mut create_stage = 0u8;
    let mut at_stmt_start = true;

    let bytes = sql.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Skip single-line `--` comments.
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Skip block `/* ... */` comments.
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        // Skip single-quoted strings and double-quoted identifiers.
        if b == b'\'' || b == b'"' {
            let quote = b;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == quote {
                    if bytes.get(i + 1) == Some(&quote) {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            at_stmt_start = false;
            create_stage = 0;
            continue;
        }
        if b == b';' {
            at_stmt_start = true;
            create_stage = 0;
            i += 1;
            continue;
        }
        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = sql[start..i].to_ascii_uppercase();
            if in_trigger_body {
                if word == "CASE" {
                    case_depth = case_depth.saturating_add(1);
                } else if word == "END" {
                    if case_depth > 0 {
                        case_depth -= 1;
                    } else if at_stmt_start {
                        in_trigger_body = false;
                    }
                }
                at_stmt_start = false;
                continue;
            }

            if expecting_trigger_begin && word == "BEGIN" {
                expecting_trigger_begin = false;
                in_trigger_body = true;
                at_stmt_start = true;
                create_stage = 0;
                continue;
            }

            if at_stmt_start && matches!(word.as_str(), "BEGIN" | "COMMIT" | "ROLLBACK") {
                return true;
            }

            if at_stmt_start && word == "CREATE" {
                create_stage = 1;
            } else if create_stage == 1 && matches!(word.as_str(), "TEMP" | "TEMPORARY") {
                create_stage = 2;
            } else if matches!(create_stage, 1 | 2) && word == "TRIGGER" {
                expecting_trigger_begin = true;
                create_stage = 0;
            } else {
                create_stage = 0;
            }
            at_stmt_start = false;
            continue;
        }
        at_stmt_start = false;
        create_stage = 0;
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_registry_is_valid_monotonic_and_checksummed() {
        validate_registry(MIGRATIONS).expect("built-in migration registry must be valid");
        assert_eq!(
            MIGRATIONS.last().map(|m| m.version),
            Some(LATEST_SCHEMA_VERSION)
        );
        assert_eq!(AUTHORITATIVE_CORE_INDEXES.len(), 19);

        for mig in MIGRATIONS {
            let digest = mig.checksum_sha256();
            assert_eq!(digest.len(), 64);
            assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
        }

        for idx in AUTHORITATIVE_CORE_INDEXES {
            assert!(
                MIGRATIONS[0].sql.contains(idx),
                "missing index {idx} in migration 0001"
            );
        }
        for idx in V2_EXTENSION_INDEXES {
            assert!(
                MIGRATIONS[1].sql.contains(idx),
                "missing index {idx} in migration 0002"
            );
        }
    }

    #[test]
    fn validator_rejects_bad_order_duplicates_and_embedded_transactions() {
        let bad_order = [
            Migration {
                version: 2,
                name: "b",
                sql: "SELECT 1;",
            },
            Migration {
                version: 1,
                name: "a",
                sql: "SELECT 1;",
            },
        ];
        assert!(validate_registry(&bad_order).is_err());

        let embedded_tx = [Migration {
            version: 1,
            name: "tx",
            sql: "BEGIN TRANSACTION;\nCREATE TABLE t(id INTEGER);\nCOMMIT;",
        }];
        assert!(validate_registry(&embedded_tx).is_err());

        for bad_sql in [
            "BEGIN;\nSELECT 1;",
            "SELECT 1;\nCOMMIT;",
            "SELECT 1;\nROLLBACK;",
            "CREATE TRIGGER tr AFTER INSERT ON p\nBEGIN\n  SELECT 1;\nEND;\nCOMMIT;",
        ] {
            let bad = [Migration {
                version: 1,
                name: "bad",
                sql: bad_sql,
            }];
            assert!(
                validate_registry(&bad).is_err(),
                "expected rejection for: {bad_sql}"
            );
        }

        let trigger_body = [Migration {
            version: 1,
            name: "trig",
            sql: "-- BEGIN\nCREATE TEMP TRIGGER tr AFTER INSERT ON p\nBEGIN\n  SELECT CASE WHEN 1 THEN 'COMMIT' ELSE 'ROLLBACK' END;\nEND;",
        }];
        validate_registry(&trigger_body).expect("trigger BEGIN...END must be allowed");
    }

    #[test]
    fn plan_pending_detects_checksum_drift_and_newer_versions() {
        let all = plan_pending_migrations(&[]).expect("empty DB plans all");
        assert_eq!(all.len(), MIGRATIONS.len());

        let applied_v1 = vec![(1, MIGRATIONS[0].checksum_sha256())];
        let pending = plan_pending_migrations(&applied_v1).expect("v1 applied plans v2");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].version, 2);

        let drifted = vec![(1, "deadbeef".to_owned())];
        assert!(matches!(
            plan_pending_migrations(&drifted),
            Err(MigrationError::ChecksumMismatch { version: 1, .. })
        ));

        let newer = vec![(99, "0".repeat(64))];
        assert!(matches!(
            plan_pending_migrations(&newer),
            Err(MigrationError::UnsupportedNewerVersion {
                found: 99,
                supported: LATEST_SCHEMA_VERSION
            })
        ));
    }
}
