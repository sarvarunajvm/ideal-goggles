//! Legacy SQLite compatibility reader, backup helper, and migration pipeline.
//!
//! Safely migrates pre-Rust Ideal Goggles databases (`001_initial_schema.sql` or
//! Alembic) into a fresh authoritative schema-v2 database without modifying the
//! source file:
//! - Creates a private `0o600` rollback backup via `VACUUM INTO` (capturing WAL state).
//! - Coerces SQLite `TEXT` timestamps (`datetime('now')` and ISO-8601) into Unix epoch `REAL`.
//! - Preserves legacy `photos.sha1` values verbatim while counting non-SHA-256 hashes.
//! - Decodes raw little-endian `f32` embedding blobs (`D-05`) and validates `<I`-prefixed
//!   face vector headers without activating plaintext biometrics.
//! - Quarantines plaintext legacy `people` (`encrypted = 0, active = 0`) and `faces`
//!   (`encrypted = 0, verified = 0`), forces `face_search_enabled = 'false'`, and records
//!   an explicit `granted = 0` consent audit row (`D-07`).
//! - Drops orphan `exif`/`thumbnails`/`embeddings`/`faces` rows (`D-19`) and renames
//!   duplicate `drive_aliases.alias` values deterministically while reporting every change.
//! - Never loads Python `pickle` or legacy FAISS files (`D-20`).

use crate::{apply_connection_pragmas, run_migrations, MigrationError};
use ideal_goggles_domain::EmbeddingBlobFormat;
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};

/// Detailed audit report produced by [`migrate_legacy_database`] or
/// [`migrate_legacy_into_connection`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyMigrationReport {
    /// Rollback backup path created before opening the source database for migration.
    pub backup_path: Option<PathBuf>,
    /// Rows migrated into `photos`.
    pub photos_migrated: usize,
    /// Rows migrated into `exif`.
    pub exif_migrated: usize,
    /// Rows migrated into `embeddings`.
    pub embeddings_migrated: usize,
    /// Rows migrated into `thumbnails`.
    pub thumbnails_migrated: usize,
    /// Rows migrated into `settings` (excluding legacy `schema_version`).
    pub settings_migrated: usize,
    /// Rows migrated into `drive_aliases`.
    pub drive_aliases_migrated: usize,
    /// Legacy `people` rows quarantined with `encrypted = 0, active = 0`.
    pub people_quarantined: usize,
    /// Legacy `faces` rows quarantined with `encrypted = 0, verified = 0`.
    pub faces_quarantined: usize,
    /// Count of `TEXT` timestamps coerced to numeric epoch `REAL` values.
    pub timestamps_coerced: usize,
    /// Count of `photos.sha1` values whose length is not 64 hex chars (legacy SHA-1 or unknown).
    pub non_sha256_hashes: usize,
    /// Orphan `exif` rows dropped because their `file_id` was absent from `photos`.
    pub dropped_orphan_exif: usize,
    /// Orphan `thumbnails` rows dropped because their `file_id` was absent from `photos`.
    pub dropped_orphan_thumbnails: usize,
    /// Orphan `embeddings` rows dropped because their `file_id` was absent from `photos`.
    pub dropped_orphan_embeddings: usize,
    /// Orphan `faces` rows dropped because their `file_id` was absent from `photos`.
    pub dropped_orphan_faces: usize,
    /// Corrupt/truncated/non-finite embedding blobs skipped rather than migrated.
    pub dropped_corrupt_embeddings: usize,
    /// Legacy `drive_aliases` rows renamed to satisfy the `UNIQUE(alias)` constraint.
    pub duplicate_aliases_renamed: usize,
    /// Human-readable summary of every coercion, quarantine, drop, or privacy override.
    pub warnings: Vec<String>,
}

/// Decodes a legacy raw little-endian `float32` CLIP embedding blob (no header, `D-05`).
pub fn decode_legacy_clip_embedding_blob(
    blob: &[u8],
) -> Result<(Vec<f32>, EmbeddingBlobFormat), MigrationError> {
    if blob.is_empty() || !blob.len().is_multiple_of(4) {
        return Err(MigrationError::InvalidData(format!(
            "legacy embedding blob length {} must be a positive multiple of 4 bytes",
            blob.len()
        )));
    }
    let mut values = Vec::with_capacity(blob.len() / 4);
    for chunk in blob.as_chunks::<4>().0 {
        let value = f32::from_le_bytes(*chunk);
        if !value.is_finite() {
            return Err(MigrationError::InvalidData(
                "legacy embedding blob contains NaN or infinite value".to_owned(),
            ));
        }
        values.push(value);
    }
    Ok((values, EmbeddingBlobFormat::LegacyRawF32))
}

/// Decodes a legacy `<I` length-prefixed little-endian `float32` face vector blob
/// (4-byte `u32` dimension header + `dim * 4` bytes).
pub fn decode_legacy_face_vector_blob(blob: &[u8]) -> Result<Vec<f32>, MigrationError> {
    if blob.len() < 4 {
        return Err(MigrationError::InvalidData(
            "legacy face vector blob is shorter than 4-byte dimension header".to_owned(),
        ));
    }
    let dim = u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]) as usize;
    if dim == 0 {
        return Err(MigrationError::InvalidData(
            "legacy face vector dimension must be > 0".to_owned(),
        ));
    }
    let expected = dim
        .checked_mul(4)
        .and_then(|bytes| bytes.checked_add(4))
        .ok_or_else(|| MigrationError::InvalidData("face vector dimension overflow".to_owned()))?;
    if blob.len() != expected {
        return Err(MigrationError::InvalidData(format!(
            "legacy face vector blob length mismatch: expected {expected}, found {}",
            blob.len()
        )));
    }

    let mut values = Vec::with_capacity(dim);
    for chunk in blob[4..].as_chunks::<4>().0 {
        let value = f32::from_le_bytes(*chunk);
        if !value.is_finite() {
            return Err(MigrationError::InvalidData(
                "legacy face vector contains NaN or infinite value".to_owned(),
            ));
        }
        values.push(value);
    }
    Ok(values)
}

/// Converts a SQLite `ValueRef` into a finite non-negative Unix epoch `f64`.
///
/// Returns `(timestamp, was_text_coerced)`. Accepts numeric `REAL`/`INTEGER`,
/// numeric strings, SQLite `datetime('now')` (`YYYY-MM-DD HH:MM:SS[.frac]`), and
/// ISO-8601 (`YYYY-MM-DDTHH:MM:SS[.frac][Z|+HH:MM|-HH:MM]`).
pub fn coerce_legacy_timestamp(
    value: ValueRef<'_>,
    fallback: f64,
    field: &str,
) -> Result<(f64, bool), MigrationError> {
    match value {
        ValueRef::Null => Ok((fallback, false)),
        ValueRef::Integer(i) if i >= 0 => Ok((i as f64, false)),
        ValueRef::Real(r) if r.is_finite() && r >= 0.0 => Ok((r, false)),
        ValueRef::Text(bytes) => {
            let raw = std::str::from_utf8(bytes)
                .map_err(|_| {
                    MigrationError::InvalidData(format!("non-UTF-8 timestamp in {field}"))
                })?
                .trim();
            if raw.is_empty() {
                return Ok((fallback, true));
            }
            let parsed = parse_legacy_timestamp_str(raw)?;
            Ok((parsed, true))
        }
        _ => Err(MigrationError::InvalidData(format!(
            "unsupported SQLite timestamp value in {field}"
        ))),
    }
}

/// Parses a legacy timestamp string into Unix epoch seconds (`f64`).
pub fn parse_legacy_timestamp_str(raw: &str) -> Result<f64, MigrationError> {
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<f64>() {
        if num.is_finite() && num >= 0.0 {
            return Ok(num);
        }
    }

    // Split date and time on 'T' or single space (' ').
    let (date_part, rest) = trimmed
        .split_once('T')
        .or_else(|| trimmed.split_once('t'))
        .or_else(|| trimmed.split_once(' '))
        .ok_or_else(|| {
            MigrationError::InvalidData(format!("unrecognized legacy timestamp '{trimmed}'"))
        })?;

    let (year, month, day) = parse_ymd(date_part)?;
    let (time_body, offset_secs) = split_timezone_offset(rest)?;
    let (hour, minute, second, frac) = parse_hms_frac(time_body)?;

    let days = days_from_civil(year, month, day);
    let secs = (days as f64) * 86_400.0
        + f64::from(hour) * 3_600.0
        + f64::from(minute) * 60.0
        + f64::from(second)
        + frac
        - (offset_secs as f64);

    if !secs.is_finite() || secs < 0.0 {
        return Err(MigrationError::InvalidData(format!(
            "legacy timestamp '{trimmed}' resolves before Unix epoch"
        )));
    }
    Ok(secs)
}

fn parse_ymd(raw: &str) -> Result<(i64, u32, u32), MigrationError> {
    let mut parts = raw.split('-');
    let (Some(y_s), Some(m_s), Some(d_s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(MigrationError::InvalidData(format!(
            "invalid date component '{raw}'"
        )));
    };
    let year: i64 = y_s
        .parse()
        .map_err(|_| MigrationError::InvalidData(format!("invalid year '{y_s}'")))?;
    let month: u32 = m_s
        .parse()
        .map_err(|_| MigrationError::InvalidData(format!("invalid month '{m_s}'")))?;
    let day: u32 = d_s
        .parse()
        .map_err(|_| MigrationError::InvalidData(format!("invalid day '{d_s}'")))?;
    if !(1..=12).contains(&month) {
        return Err(MigrationError::InvalidData(format!(
            "month out of range: {month}"
        )));
    }
    let max_day = days_in_month(year, month);
    if !(1..=max_day).contains(&day) {
        return Err(MigrationError::InvalidData(format!(
            "day out of range for {year:04}-{month:02}: {day}"
        )));
    }
    Ok((year, month, day))
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Howard Hinnant's proleptic Gregorian civil-date to Unix days algorithm.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn split_timezone_offset(raw: &str) -> Result<(&str, i64), MigrationError> {
    if let Some(stripped) = raw.strip_suffix('Z').or_else(|| raw.strip_suffix('z')) {
        return Ok((stripped, 0));
    }
    if let Some(idx) = raw.rfind(['+', '-']) {
        let sign: i64 = if &raw[idx..=idx] == "+" { 1 } else { -1 };
        let tz = &raw[idx + 1..];
        let (h_s, m_s) = tz.split_once(':').unwrap_or_else(|| {
            if tz.len() == 4 {
                (&tz[..2], &tz[2..])
            } else {
                (tz, "0")
            }
        });
        let hh: i64 = h_s
            .parse()
            .map_err(|_| MigrationError::InvalidData(format!("invalid tz hour '{tz}'")))?;
        let mm: i64 = m_s
            .parse()
            .map_err(|_| MigrationError::InvalidData(format!("invalid tz minute '{tz}'")))?;
        if hh > 23 || mm > 59 {
            return Err(MigrationError::InvalidData(format!(
                "timezone offset out of range '{tz}'"
            )));
        }
        return Ok((&raw[..idx], sign * (hh * 3_600 + mm * 60)));
    }
    Ok((raw, 0))
}

fn parse_hms_frac(raw: &str) -> Result<(u32, u32, u32, f64), MigrationError> {
    let mut parts = raw.split(':');
    let (Some(h_s), Some(m_s), Some(s_s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(MigrationError::InvalidData(format!(
            "invalid time component '{raw}'"
        )));
    };
    let hour: u32 = h_s
        .parse()
        .map_err(|_| MigrationError::InvalidData(format!("invalid hour '{h_s}'")))?;
    let minute: u32 = m_s
        .parse()
        .map_err(|_| MigrationError::InvalidData(format!("invalid minute '{m_s}'")))?;
    let (sec_i_s, frac) = match s_s.split_once('.') {
        Some((int_part, frac_part)) => {
            let f: f64 = format!("0.{frac_part}")
                .parse()
                .map_err(|_| MigrationError::InvalidData(format!("invalid fraction '{s_s}'")))?;
            (int_part, f)
        }
        None => (s_s, 0.0),
    };
    let second: u32 = sec_i_s
        .parse()
        .map_err(|_| MigrationError::InvalidData(format!("invalid second '{s_s}'")))?;
    if hour > 23 || minute > 59 || second > 59 {
        return Err(MigrationError::InvalidData(format!(
            "time out of range '{raw}'"
        )));
    }
    Ok((hour, minute, second, frac))
}

/// Creates a consistent, private (`0o600` on Unix) rollback backup of `source_db`
/// using SQLite's `VACUUM INTO` (capturing WAL state cleanly without mutating `source_db`).
pub fn create_rollback_backup(
    source_db: &Path,
    backup_dir: &Path,
) -> Result<PathBuf, MigrationError> {
    fs::create_dir_all(backup_dir)
        .map_err(|err| MigrationError::Io(format!("create backup dir: {err}")))?;
    set_private_dir(backup_dir)?;

    let stem = source_db
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "photos.db".to_owned());

    let backup_path = pick_unique_backup_path(backup_dir, &stem)?;
    let source_conn = Connection::open_with_flags(source_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|err| MigrationError::Sqlite(format!("open legacy DB read-only: {err}")))?;

    let backup_str = backup_path
        .to_str()
        .ok_or_else(|| MigrationError::Io("backup path is not valid UTF-8".to_owned()))?;
    if let Err(err) = source_conn.execute("VACUUM INTO ?1", [backup_str]) {
        let _ = fs::remove_file(&backup_path);
        return Err(MigrationError::Sqlite(format!(
            "creating rollback backup via VACUUM INTO: {err}"
        )));
    }
    set_private_file(&backup_path)?;
    Ok(backup_path)
}

fn pick_unique_backup_path(dir: &Path, stem: &str) -> Result<PathBuf, MigrationError> {
    for attempt in 0..1000u32 {
        let candidate = if attempt == 0 {
            dir.join(format!("{stem}.pre-v2.bak"))
        } else {
            dir.join(format!("{stem}.pre-v2.{attempt}.bak"))
        };
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(MigrationError::Io(
        "could not allocate unique rollback backup filename".to_owned(),
    ))
}

/// Safely migrates a legacy SQLite database file into a new authoritative schema-v2 file.
///
/// - Leaves `source_db` completely untouched (opened `SQLITE_OPEN_READ_ONLY`).
/// - Creates a rollback backup inside `backup_dir` first.
/// - Writes into a sibling temp file and atomically renames into `target_db` only after
///   `PRAGMA integrity_check == "ok"` and zero foreign-key violations pass.
pub fn migrate_legacy_database(
    source_db: &Path,
    target_db: &Path,
    backup_dir: &Path,
    now_secs: f64,
) -> Result<LegacyMigrationReport, MigrationError> {
    if !now_secs.is_finite() || now_secs < 0.0 {
        return Err(MigrationError::InvalidTimestamp(format!(
            "now_secs must be finite and non-negative, got {now_secs}"
        )));
    }
    if target_db.exists() {
        return Err(MigrationError::Io(format!(
            "refusing to overwrite existing target database '{}'",
            target_db.display()
        )));
    }

    let backup_path = create_rollback_backup(source_db, backup_dir)?;

    let parent = target_db.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|err| MigrationError::Io(format!("create target dir: {err}")))?;
    set_private_dir(parent)?;

    let temp_target = parent.join(format!(
        ".{}.migrating.{}",
        target_db
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "photos.db".to_owned()),
        std::process::id()
    ));
    let _ = fs::remove_file(&temp_target);
    // Reserve temp file atomically with private mode before SQLite opens it.
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_target)
        .map_err(|err| MigrationError::Io(format!("create temp target DB: {err}")))?;
    set_private_file(&temp_target)?;

    let result = (|| {
        let source_conn = Connection::open_with_flags(source_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|err| MigrationError::Sqlite(format!("open source DB read-only: {err}")))?;
        let mut target_conn = Connection::open(&temp_target)
            .map_err(|err| MigrationError::Sqlite(format!("open temp target DB: {err}")))?;
        apply_connection_pragmas(&target_conn)?;
        run_migrations(&mut target_conn, now_secs)?;

        let mut report = migrate_legacy_into_connection(&source_conn, &mut target_conn, now_secs)?;
        report.backup_path = Some(backup_path.clone());

        let integrity: String = target_conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
        if integrity != "ok" {
            return Err(MigrationError::InvalidData(format!(
                "migrated DB failed integrity_check: {integrity}"
            )));
        }
        let fk_count = {
            let mut stmt = target_conn
                .prepare("PRAGMA foreign_key_check")
                .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
            let rows = stmt
                .query_map([], |_row| Ok(()))
                .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
            let mut count = 0usize;
            for row in rows {
                row.map_err(|err| MigrationError::Sqlite(err.to_string()))?;
                count += 1;
            }
            count
        };
        if fk_count > 0 {
            return Err(MigrationError::InvalidData(format!(
                "migrated DB has {fk_count} foreign key violations"
            )));
        }
        // Checkpoint WAL into main file before atomic rename.
        target_conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
        drop(target_conn);

        fs::rename(&temp_target, target_db)
            .map_err(|err| MigrationError::Io(format!("rename migrated DB: {err}")))?;
        set_private_file(target_db)?;
        Ok(report)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_target);
        // Remove SQLite sidecars using the exact `<name>-wal`/`<name>-shm` suffix.
        let mut wal_name = temp_target.as_os_str().to_owned();
        wal_name.push("-wal");
        let _ = fs::remove_file(PathBuf::from(wal_name));
        let mut shm_name = temp_target.as_os_str().to_owned();
        shm_name.push("-shm");
        let _ = fs::remove_file(PathBuf::from(shm_name));
    }
    result
}

/// Copies data from an opened legacy SQLite database into a migrated schema-v2 `target_conn`.
pub fn migrate_legacy_into_connection(
    source_conn: &Connection,
    target_conn: &mut Connection,
    now_secs: f64,
) -> Result<LegacyMigrationReport, MigrationError> {
    if !now_secs.is_finite() || now_secs < 0.0 {
        return Err(MigrationError::InvalidTimestamp(format!(
            "now_secs must be finite and non-negative, got {now_secs}"
        )));
    }

    let mut report = LegacyMigrationReport::default();
    let tx = target_conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| MigrationError::Sqlite(err.to_string()))?;

    let mut valid_photo_ids = HashSet::new();
    let mut valid_people_ids = HashSet::new();

    if table_exists(source_conn, "photos")? {
        let mut stmt = source_conn
            .prepare(
                "SELECT id, path, folder, filename, ext, size, created_ts, modified_ts, sha1, phash, indexed_at, index_version
                   FROM photos
                  ORDER BY id ASC",
            )
            .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|err| MigrationError::Sqlite(err.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|err| MigrationError::Sqlite(err.to_string()))?
        {
            let id: i64 = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let path: String = row
                .get(1)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let folder: String = row
                .get(2)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let filename: String = row
                .get(3)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let ext: String = row
                .get(4)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let size: i64 = row
                .get(5)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let (created_ts, c1) = coerce_legacy_timestamp(
                row.get_ref(6)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                now_secs,
                "photos.created_ts",
            )?;
            let (modified_ts, c2) = coerce_legacy_timestamp(
                row.get_ref(7)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                created_ts,
                "photos.modified_ts",
            )?;
            let sha1: String = row
                .get(8)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let phash: Option<String> = row
                .get(9)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let indexed_ref = row
                .get_ref(10)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let (indexed_at, c3) = if matches!(indexed_ref, ValueRef::Null) {
                (None, false)
            } else {
                let (v, coerced) =
                    coerce_legacy_timestamp(indexed_ref, now_secs, "photos.indexed_at")?;
                (Some(v), coerced)
            };
            let index_version: i64 = row
                .get::<_, Option<i64>>(11)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .unwrap_or(1)
                .max(1);

            report.timestamps_coerced += usize::from(c1) + usize::from(c2) + usize::from(c3);
            if sha1.len() != 64 || !sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
                report.non_sha256_hashes += 1;
            }

            tx.execute(
                "INSERT INTO photos (
                     id, path, folder, filename, ext, size, created_ts, modified_ts,
                     sha1, phash, indexed_at, index_version
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id,
                    path,
                    folder,
                    filename,
                    ext.to_ascii_lowercase(),
                    size.max(0),
                    created_ts,
                    modified_ts,
                    sha1,
                    phash,
                    indexed_at,
                    index_version,
                ],
            )
            .map_err(|e| MigrationError::Sqlite(format!("insert photo {id}: {e}")))?;
            valid_photo_ids.insert(id);
            report.photos_migrated += 1;
        }
    }

    if report.non_sha256_hashes > 0 {
        report.warnings.push(format!(
            "{} legacy photos.sha1 value(s) are not 64-char SHA-256 hex; re-hashing scheduled during M3.1 crawl",
            report.non_sha256_hashes
        ));
    }

    if table_exists(source_conn, "exif")? {
        let mut stmt = source_conn
            .prepare(
                "SELECT file_id, shot_dt, camera_make, camera_model, lens, iso, aperture, shutter_speed, focal_length, gps_lat, gps_lon, orientation
                   FROM exif",
            )
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?
        {
            let file_id: i64 = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            if !valid_photo_ids.contains(&file_id) {
                report.dropped_orphan_exif += 1;
                continue;
            }
            let iso = row
                .get::<_, Option<i64>>(5)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .filter(|v| *v > 0);
            let aperture = row
                .get::<_, Option<f64>>(6)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .filter(|v| v.is_finite() && *v > 0.0);
            let focal_length = row
                .get::<_, Option<f64>>(8)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .filter(|v| v.is_finite() && *v > 0.0);
            let gps_lat = row
                .get::<_, Option<f64>>(9)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .filter(|v| v.is_finite() && (-90.0..=90.0).contains(v));
            let gps_lon = row
                .get::<_, Option<f64>>(10)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .filter(|v| v.is_finite() && (-180.0..=180.0).contains(v));
            let orientation = row
                .get::<_, Option<i64>>(11)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .filter(|v| (1..=8).contains(v));

            tx.execute(
                "INSERT INTO exif (
                     file_id, shot_dt, camera_make, camera_model, lens, iso,
                     aperture, shutter_speed, focal_length, gps_lat, gps_lon, orientation
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    file_id,
                    row.get::<_, Option<String>>(1)
                        .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                    row.get::<_, Option<String>>(2)
                        .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                    row.get::<_, Option<String>>(3)
                        .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                    row.get::<_, Option<String>>(4)
                        .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                    iso,
                    aperture,
                    row.get::<_, Option<String>>(7)
                        .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                    focal_length,
                    gps_lat,
                    gps_lon,
                    orientation,
                ],
            )
            .map_err(|e| MigrationError::Sqlite(format!("insert exif {file_id}: {e}")))?;
            report.exif_migrated += 1;
        }
    }

    if table_exists(source_conn, "embeddings")? {
        let mut stmt = source_conn
            .prepare("SELECT file_id, clip_vector, embedding_model, processed_at FROM embeddings")
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?
        {
            let file_id: i64 = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            if !valid_photo_ids.contains(&file_id) {
                report.dropped_orphan_embeddings += 1;
                continue;
            }
            let blob: Vec<u8> = row
                .get(1)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let (values, fmt) = match decode_legacy_clip_embedding_blob(&blob) {
                Ok(ok) => ok,
                Err(_) => {
                    report.dropped_corrupt_embeddings += 1;
                    continue;
                }
            };
            let model: String = row
                .get(2)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let (processed_at, coerced) = coerce_legacy_timestamp(
                row.get_ref(3)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                now_secs,
                "embeddings.processed_at",
            )?;
            report.timestamps_coerced += usize::from(coerced);

            tx.execute(
                "INSERT INTO embeddings (
                     file_id, clip_vector, embedding_model, vector_dim, blob_format, processed_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    file_id,
                    blob,
                    model,
                    values.len() as i64,
                    fmt.as_db_str(),
                    processed_at
                ],
            )
            .map_err(|e| MigrationError::Sqlite(format!("insert embedding {file_id}: {e}")))?;
            report.embeddings_migrated += 1;
        }
    }

    if table_exists(source_conn, "thumbnails")? {
        let mut stmt = source_conn
            .prepare(
                "SELECT file_id, thumb_path, width, height, format, generated_at FROM thumbnails",
            )
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?
        {
            let file_id: i64 = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            if !valid_photo_ids.contains(&file_id) {
                report.dropped_orphan_thumbnails += 1;
                continue;
            }
            let width: i64 = row
                .get(2)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let height: i64 = row
                .get(3)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            if width <= 0 || height <= 0 {
                report.dropped_orphan_thumbnails += 1;
                continue;
            }
            let (generated_at, coerced) = coerce_legacy_timestamp(
                row.get_ref(5)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                now_secs,
                "thumbnails.generated_at",
            )?;
            report.timestamps_coerced += usize::from(coerced);
            tx.execute(
                "INSERT INTO thumbnails (
                     file_id, thumb_path, width, height, format, size_preset, generated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, 'medium', ?6)",
                params![
                    file_id,
                    row.get::<_, String>(1)
                        .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                    width,
                    height,
                    row.get::<_, String>(4)
                        .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                        .to_ascii_lowercase(),
                    generated_at,
                ],
            )
            .map_err(|e| MigrationError::Sqlite(format!("insert thumbnail {file_id}: {e}")))?;
            report.thumbnails_migrated += 1;
        }
    }

    // Quarantine plaintext legacy people rows (encrypted = 0, active = 0).
    if table_exists(source_conn, "people")? {
        let mut stmt = source_conn
            .prepare("SELECT id, name, face_vector, sample_count, created_at, updated_at FROM people ORDER BY id ASC")
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?
        {
            let id: i64 = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let name: String = row
                .get(1)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let blob: Vec<u8> = row
                .get(2)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let _ = decode_legacy_face_vector_blob(&blob).map_err(|err| {
                MigrationError::InvalidData(format!("legacy people.face_vector id={id}: {err}"))
            })?;
            let sample_count: i64 = row
                .get(3)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let (created_at, c1) = coerce_legacy_timestamp(
                row.get_ref(4)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                now_secs,
                "people.created_at",
            )?;
            let (updated_at, c2) = coerce_legacy_timestamp(
                row.get_ref(5)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                created_at,
                "people.updated_at",
            )?;
            report.timestamps_coerced += usize::from(c1) + usize::from(c2);
            tx.execute(
                "INSERT INTO people (
                     id, name, face_vector, sample_count, encrypted, created_at, updated_at, active
                 ) VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, 0)",
                params![id, name, blob, sample_count.max(0), created_at, updated_at],
            )
            .map_err(|e| MigrationError::Sqlite(format!("quarantine person {id}: {e}")))?;
            valid_people_ids.insert(id);
            report.people_quarantined += 1;
        }
    }

    // Quarantine plaintext legacy faces rows (encrypted = 0, verified = 0).
    if table_exists(source_conn, "faces")? {
        let mut stmt = source_conn
            .prepare("SELECT id, file_id, person_id, box_xyxy, face_vector, confidence FROM faces ORDER BY id ASC")
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?
        {
            let id: i64 = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let file_id: i64 = row
                .get(1)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            if !valid_photo_ids.contains(&file_id) {
                report.dropped_orphan_faces += 1;
                continue;
            }
            let person_id: Option<i64> = row
                .get::<_, Option<i64>>(2)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .filter(|pid| valid_people_ids.contains(pid));
            let box_xyxy: String = row
                .get(3)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let blob: Vec<u8> = row
                .get(4)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let _ = decode_legacy_face_vector_blob(&blob).map_err(|err| {
                MigrationError::InvalidData(format!("legacy faces.face_vector id={id}: {err}"))
            })?;
            let confidence: f64 = row
                .get::<_, f64>(5)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?
                .clamp(0.0, 1.0);
            tx.execute(
                "INSERT INTO faces (
                     id, file_id, person_id, box_xyxy, face_vector, confidence, verified, encrypted
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0)",
                params![id, file_id, person_id, box_xyxy, blob, confidence],
            )
            .map_err(|e| MigrationError::Sqlite(format!("quarantine face {id}: {e}")))?;
            report.faces_quarantined += 1;
        }
    }

    if report.people_quarantined > 0 || report.faces_quarantined > 0 {
        tx.execute(
            "INSERT INTO consent_records (feature, granted, policy_version, recorded_at, notes)
             VALUES ('face_recognition', 0, 'legacy-import-v1', ?1, ?2)",
            params![
                now_secs,
                format!(
                    "quarantined {} legacy people and {} face rows (encrypted=0); requires opt-in consent and AEAD re-encryption",
                    report.people_quarantined, report.faces_quarantined
                )
            ],
        )
        .map_err(|e| MigrationError::Sqlite(format!("insert quarantine consent audit: {e}")))?;
        report.warnings.push(format!(
            "quarantined {} legacy people and {} face rows with encrypted=0, active/verified=0; face recognition stays disabled",
            report.people_quarantined, report.faces_quarantined
        ));
    }

    // Settings (never overwrite authoritative schema_version='2'; force face_search_enabled='false').
    if table_exists(source_conn, "settings")? {
        let mut stmt = source_conn
            .prepare("SELECT key, value, updated_at FROM settings ORDER BY key ASC")
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?
        {
            let key: String = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            if key == "schema_version" {
                continue;
            }
            let mut value: String = row
                .get(1)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let (updated_at, coerced) = coerce_legacy_timestamp(
                row.get_ref(2)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                now_secs,
                "settings.updated_at",
            )?;
            report.timestamps_coerced += usize::from(coerced);
            if key == "face_search_enabled"
                && matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes"
                )
            {
                value = "false".to_owned();
                report.warnings.push(
                    "legacy face_search_enabled=true overridden to false pending explicit opt-in consent".to_owned(),
                );
            }
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![key, value, updated_at],
            )
            .map_err(|e| MigrationError::Sqlite(format!("insert setting '{key}': {e}")))?;
            report.settings_migrated += 1;
        }
    }

    // Drive aliases (deterministically rename duplicate legacy aliases).
    if table_exists(source_conn, "drive_aliases")? {
        let mut seen_aliases: HashMap<String, usize> = HashMap::new();
        let mut stmt = source_conn
            .prepare("SELECT device_id, alias, mount_point, last_seen FROM drive_aliases ORDER BY device_id ASC")
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| MigrationError::Sqlite(e.to_string()))?
        {
            let device_id: String = row
                .get(0)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let raw_alias: String = row
                .get(1)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let mount_point: Option<String> = row
                .get(2)
                .map_err(|e| MigrationError::Sqlite(e.to_string()))?;
            let (last_seen, coerced) = coerce_legacy_timestamp(
                row.get_ref(3)
                    .map_err(|e| MigrationError::Sqlite(e.to_string()))?,
                now_secs,
                "drive_aliases.last_seen",
            )?;
            report.timestamps_coerced += usize::from(coerced);

            let count = seen_aliases.entry(raw_alias.clone()).or_insert(0);
            *count += 1;
            let final_alias = if *count == 1 {
                raw_alias
            } else {
                report.duplicate_aliases_renamed += 1;
                let mut suffix = *count;
                loop {
                    let candidate = format!("{raw_alias}_{suffix}");
                    if !seen_aliases.contains_key(&candidate) {
                        seen_aliases.insert(candidate.clone(), 1);
                        break candidate;
                    }
                    suffix += 1;
                }
            };

            tx.execute(
                "INSERT INTO drive_aliases (device_id, alias, mount_point, last_seen)
                 VALUES (?1, ?2, ?3, ?4)",
                params![device_id, final_alias, mount_point, last_seen],
            )
            .map_err(|e| {
                MigrationError::Sqlite(format!("insert drive_alias '{device_id}': {e}"))
            })?;
            report.drive_aliases_migrated += 1;
        }
        if report.duplicate_aliases_renamed > 0 {
            report.warnings.push(format!(
                "renamed {} duplicate legacy drive_aliases entry(ies) to satisfy UNIQUE(alias)",
                report.duplicate_aliases_renamed
            ));
        }
    }

    if report.dropped_orphan_exif > 0
        || report.dropped_orphan_thumbnails > 0
        || report.dropped_orphan_embeddings > 0
        || report.dropped_orphan_faces > 0
        || report.dropped_corrupt_embeddings > 0
    {
        report.warnings.push(format!(
            "dropped invalid legacy rows: exif={}, thumbnails={}, embeddings={}, faces={}, corrupt_embeddings={}",
            report.dropped_orphan_exif,
            report.dropped_orphan_thumbnails,
            report.dropped_orphan_embeddings,
            report.dropped_orphan_faces,
            report.dropped_corrupt_embeddings
        ));
    }

    tx.commit()
        .map_err(|e| MigrationError::Sqlite(format!("commit legacy migration: {e}")))?;
    Ok(report)
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, MigrationError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
    .map_err(|e| MigrationError::Sqlite(e.to_string()))
}

fn set_private_dir(dir: &Path) -> Result<(), MigrationError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|err| MigrationError::Io(format!("chmod backup/target dir: {err}")))?;
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn set_private_file(path: &Path) -> Result<(), MigrationError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|err| MigrationError::Io(format!("chmod file: {err}")))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
