//! Parameterized SQLite repositories for core Ideal Goggles tables.
//!
//! All functions accept `&rusqlite::Connection` (which `Transaction` derefs to) so
//! callers can compose single-statement calls or multi-step atomic transactions.

use crate::DatabaseError;
use ideal_goggles_domain::{
    ConsentFeature, ConsentRecord, DriveAliasRecord, EmbeddingBlobFormat, EmbeddingRecord,
    ExifRecord, NewConsentRecord, NewPhoto, OcrTextRecord, PhotoRecord, SettingRecord, TagRecord,
    ThumbnailRecord, ThumbnailSize,
};
use rusqlite::{params, Connection, OptionalExtension, Row};

fn validate_non_empty(value: &str, field: &str) -> Result<(), DatabaseError> {
    if value.trim().is_empty() {
        return Err(DatabaseError::InvalidInput(format!(
            "{field} must not be empty"
        )));
    }
    Ok(())
}

fn validate_epoch(ts: f64, field: &str) -> Result<(), DatabaseError> {
    if !ts.is_finite() || ts < 0.0 {
        return Err(DatabaseError::InvalidInput(format!(
            "{field} must be a finite non-negative epoch timestamp, got {ts}"
        )));
    }
    Ok(())
}

fn validate_optional_epoch(ts: Option<f64>, field: &str) -> Result<(), DatabaseError> {
    if let Some(value) = ts {
        validate_epoch(value, field)?;
    }
    Ok(())
}

fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            c => out.push(c),
        }
    }
    out
}

fn normalize_root_prefix(root: &str) -> Result<String, DatabaseError> {
    let trimmed = root.trim();
    validate_non_empty(trimmed, "root path")?;
    if trimmed.contains('\0') {
        return Err(DatabaseError::InvalidInput(
            "root path must not contain NUL bytes".to_owned(),
        ));
    }

    // Preserve bare POSIX root `/` or Windows drive root `C:\` / `C:/`.
    let bytes = trimmed.as_bytes();
    let is_drive_root = bytes.len() == 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\');
    if trimmed == "/" || is_drive_root {
        return Ok(trimmed.to_owned());
    }

    let stripped = trimmed.trim_end_matches(['/', '\\']);
    if stripped.is_empty() {
        Ok("/".to_owned())
    } else if stripped.len() == 2 && stripped.as_bytes()[1] == b':' {
        Ok(format!("{stripped}\\"))
    } else {
        Ok(stripped.to_owned())
    }
}

fn map_photo_row(row: &Row<'_>) -> rusqlite::Result<PhotoRecord> {
    Ok(PhotoRecord {
        id: row.get(0)?,
        path: row.get(1)?,
        folder: row.get(2)?,
        filename: row.get(3)?,
        ext: row.get(4)?,
        size: row.get(5)?,
        created_ts: row.get(6)?,
        modified_ts: row.get(7)?,
        content_hash: row.get(8)?,
        phash: row.get(9)?,
        indexed_at: row.get(10)?,
        index_version: row.get(11)?,
    })
}

const PHOTO_SELECT_COLS: &str =
    "id, path, folder, filename, ext, size, created_ts, modified_ts, sha1, phash, indexed_at, index_version";

// ---------------------------------------------------------------------------
// photos
// ---------------------------------------------------------------------------

/// Inserts a new photo or updates the existing row matching `photo.path` while
/// preserving its primary key `id` (and foreign-key / FTS5 relationships).
pub fn upsert_photo(conn: &Connection, photo: &NewPhoto) -> Result<PhotoRecord, DatabaseError> {
    validate_non_empty(&photo.path, "photo.path")?;
    validate_non_empty(&photo.filename, "photo.filename")?;
    validate_non_empty(&photo.content_hash, "photo.content_hash")?;
    if photo.size < 0 {
        return Err(DatabaseError::InvalidInput(
            "photo.size must be non-negative".to_owned(),
        ));
    }
    if photo.index_version < 1 {
        return Err(DatabaseError::InvalidInput(
            "photo.index_version must be >= 1".to_owned(),
        ));
    }
    validate_epoch(photo.created_ts, "photo.created_ts")?;
    validate_epoch(photo.modified_ts, "photo.modified_ts")?;
    validate_optional_epoch(photo.indexed_at, "photo.indexed_at")?;

    let sql = format!(
        "INSERT INTO photos (
             path, folder, filename, ext, size, created_ts, modified_ts,
             sha1, phash, indexed_at, index_version
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(path) DO UPDATE SET
             folder = excluded.folder,
             filename = excluded.filename,
             ext = excluded.ext,
             size = excluded.size,
             created_ts = excluded.created_ts,
             modified_ts = excluded.modified_ts,
             sha1 = excluded.sha1,
             phash = excluded.phash,
             indexed_at = excluded.indexed_at,
             index_version = excluded.index_version
         RETURNING {PHOTO_SELECT_COLS}"
    );
    Ok(conn.query_row(
        &sql,
        params![
            photo.path,
            photo.folder,
            photo.filename,
            photo.ext.to_ascii_lowercase(),
            photo.size,
            photo.created_ts,
            photo.modified_ts,
            photo.content_hash,
            photo.phash,
            photo.indexed_at,
            photo.index_version,
        ],
        map_photo_row,
    )?)
}

/// Fetches a photo by primary key `photos.id`.
pub fn get_photo_by_id(conn: &Connection, id: i64) -> Result<Option<PhotoRecord>, DatabaseError> {
    let sql = format!("SELECT {PHOTO_SELECT_COLS} FROM photos WHERE id = ?1");
    Ok(conn.query_row(&sql, [id], map_photo_row).optional()?)
}

/// Fetches a photo by exact canonical path.
pub fn get_photo_by_path(
    conn: &Connection,
    path: &str,
) -> Result<Option<PhotoRecord>, DatabaseError> {
    let sql = format!("SELECT {PHOTO_SELECT_COLS} FROM photos WHERE path = ?1");
    Ok(conn.query_row(&sql, [path], map_photo_row).optional()?)
}

/// Returns a deterministic page of photos ordered by `id ASC`.
pub fn list_photos_page(
    conn: &Connection,
    limit: u32,
    offset: u64,
) -> Result<Vec<PhotoRecord>, DatabaseError> {
    let sql = format!("SELECT {PHOTO_SELECT_COLS} FROM photos ORDER BY id ASC LIMIT ?1 OFFSET ?2");
    let mut stmt = conn.prepare(&sql)?;
    let offset_i64 = i64::try_from(offset)
        .map_err(|_| DatabaseError::InvalidInput("offset exceeds i64::MAX".to_owned()))?;
    let rows = stmt.query_map(params![i64::from(limit), offset_i64], map_photo_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Counts total rows in `photos`.
pub fn count_photos(conn: &Connection) -> Result<u64, DatabaseError> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM photos", [], |row| row.get(0))?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Updates `indexed_at` and `index_version` for an existing photo.
pub fn mark_photo_indexed(
    conn: &Connection,
    id: i64,
    indexed_at: f64,
    index_version: i64,
) -> Result<bool, DatabaseError> {
    validate_epoch(indexed_at, "indexed_at")?;
    if index_version < 1 {
        return Err(DatabaseError::InvalidInput(
            "index_version must be >= 1".to_owned(),
        ));
    }
    let changed = conn.execute(
        "UPDATE photos SET indexed_at = ?1, index_version = ?2 WHERE id = ?3",
        params![indexed_at, index_version, id],
    )?;
    Ok(changed > 0)
}

/// Updates filesystem timestamps and `index_version` when content hash is unchanged,
/// preserving `indexed_at` and `phash`.
pub fn touch_photo_metadata(
    conn: &Connection,
    id: i64,
    created_ts: f64,
    modified_ts: f64,
    index_version: i64,
) -> Result<bool, DatabaseError> {
    validate_epoch(created_ts, "created_ts")?;
    validate_epoch(modified_ts, "modified_ts")?;
    if index_version < 1 {
        return Err(DatabaseError::InvalidInput(
            "index_version must be >= 1".to_owned(),
        ));
    }
    let changed = conn.execute(
        "UPDATE photos SET created_ts = ?1, modified_ts = ?2, index_version = ?3 WHERE id = ?4",
        params![created_ts, modified_ts, index_version, id],
    )?;
    Ok(changed > 0)
}

/// Deletes a photo by primary key, cascading dependent rows and FTS5 entry.
pub fn delete_photo_by_id(conn: &Connection, id: i64) -> Result<bool, DatabaseError> {
    let changed = conn.execute("DELETE FROM photos WHERE id = ?1", [id])?;
    Ok(changed > 0)
}

/// Deletes all photos equal to or nested beneath `root` using segment boundaries
/// (preventing legacy `D-11` prefix collisions such as `/photos/2024` deleting `/photos/2024_vacation`).
pub fn delete_photos_under_root(conn: &Connection, root: &str) -> Result<usize, DatabaseError> {
    let normalized = normalize_root_prefix(root)?;
    let escaped = escape_like_pattern(&normalized);

    let deleted = if normalized.ends_with(['/', '\\']) {
        let pattern = format!("{escaped}%");
        conn.execute(
            "DELETE FROM photos WHERE path LIKE ?1 ESCAPE '\\'",
            params![pattern],
        )?
    } else {
        let posix_pattern = format!("{escaped}/%");
        let win_pattern = format!("{escaped}\\\\%");
        conn.execute(
            "DELETE FROM photos WHERE path = ?1 OR path LIKE ?2 ESCAPE '\\' OR path LIKE ?3 ESCAPE '\\'",
            params![normalized, posix_pattern, win_pattern],
        )?
    };
    Ok(deleted)
}

/// Lists minimal [`PhotoFingerprint`] rows equal to or nested beneath `root` using
/// segment boundaries (matching [`delete_photos_under_root`] so overlapping prefixes
/// like `/photos/2024` vs `/photos/2024_vacation` never collide).
pub fn list_photo_fingerprints_under_root(
    conn: &Connection,
    root: &str,
) -> Result<Vec<ideal_goggles_domain::PhotoFingerprint>, DatabaseError> {
    let normalized = normalize_root_prefix(root)?;
    let escaped = escape_like_pattern(&normalized);

    let map_fp = |row: &Row<'_>| {
        Ok(ideal_goggles_domain::PhotoFingerprint {
            id: row.get(0)?,
            path: row.get(1)?,
            size: row.get(2)?,
            modified_ts: row.get(3)?,
            content_hash: row.get(4)?,
            indexed_at: row.get(5)?,
            index_version: row.get(6)?,
        })
    };

    let mut out = Vec::new();
    if normalized.ends_with(['/', '\\']) {
        let pattern = format!("{escaped}%");
        let mut stmt = conn.prepare(
            "SELECT id, path, size, modified_ts, sha1, indexed_at, index_version
               FROM photos
              WHERE path LIKE ?1 ESCAPE '\\'
              ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![pattern], map_fp)?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let posix_pattern = format!("{escaped}/%");
        let win_pattern = format!("{escaped}\\\\%");
        let mut stmt = conn.prepare(
            "SELECT id, path, size, modified_ts, sha1, indexed_at, index_version
               FROM photos
              WHERE path = ?1 OR path LIKE ?2 ESCAPE '\\' OR path LIKE ?3 ESCAPE '\\'
              ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![normalized, posix_pattern, win_pattern], map_fp)?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// exif
// ---------------------------------------------------------------------------

/// Inserts or updates EXIF metadata keyed explicitly by `exif.file_id` (fixing `D-03`).
pub fn upsert_exif(conn: &Connection, exif: &ExifRecord) -> Result<(), DatabaseError> {
    conn.execute(
        "INSERT INTO exif (
             file_id, shot_dt, camera_make, camera_model, lens, iso,
             aperture, shutter_speed, focal_length, gps_lat, gps_lon, orientation
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(file_id) DO UPDATE SET
             shot_dt = excluded.shot_dt,
             camera_make = excluded.camera_make,
             camera_model = excluded.camera_model,
             lens = excluded.lens,
             iso = excluded.iso,
             aperture = excluded.aperture,
             shutter_speed = excluded.shutter_speed,
             focal_length = excluded.focal_length,
             gps_lat = excluded.gps_lat,
             gps_lon = excluded.gps_lon,
             orientation = excluded.orientation",
        params![
            exif.file_id,
            exif.shot_dt,
            exif.camera_make,
            exif.camera_model,
            exif.lens,
            exif.iso,
            exif.aperture,
            exif.shutter_speed,
            exif.focal_length,
            exif.gps_lat,
            exif.gps_lon,
            exif.orientation,
        ],
    )?;
    Ok(())
}

/// Fetches EXIF metadata for `file_id`.
pub fn get_exif(conn: &Connection, file_id: i64) -> Result<Option<ExifRecord>, DatabaseError> {
    Ok(conn
        .query_row(
            "SELECT file_id, shot_dt, camera_make, camera_model, lens, iso,
                    aperture, shutter_speed, focal_length, gps_lat, gps_lon, orientation
               FROM exif
              WHERE file_id = ?1",
            [file_id],
            |row| {
                Ok(ExifRecord {
                    file_id: row.get(0)?,
                    shot_dt: row.get(1)?,
                    camera_make: row.get(2)?,
                    camera_model: row.get(3)?,
                    lens: row.get(4)?,
                    iso: row.get(5)?,
                    aperture: row.get(6)?,
                    shutter_speed: row.get(7)?,
                    focal_length: row.get(8)?,
                    gps_lat: row.get(9)?,
                    gps_lon: row.get(10)?,
                    orientation: row.get(11)?,
                })
            },
        )
        .optional()?)
}

/// Deletes EXIF metadata for `file_id`.
pub fn delete_exif(conn: &Connection, file_id: i64) -> Result<bool, DatabaseError> {
    let changed = conn.execute("DELETE FROM exif WHERE file_id = ?1", [file_id])?;
    Ok(changed > 0)
}

// ---------------------------------------------------------------------------
// embeddings
// ---------------------------------------------------------------------------

/// Inserts or updates a photo's semantic vector embedding with explicit format metadata.
pub fn upsert_embedding(
    conn: &Connection,
    embedding: &EmbeddingRecord,
) -> Result<(), DatabaseError> {
    validate_non_empty(&embedding.embedding_model, "embedding.embedding_model")?;
    if embedding.vector_dim <= 0 {
        return Err(DatabaseError::InvalidInput(
            "embedding.vector_dim must be > 0".to_owned(),
        ));
    }
    let expected_bytes = usize::try_from(embedding.vector_dim)
        .ok()
        .and_then(|d| d.checked_mul(4));
    if expected_bytes != Some(embedding.clip_vector.len()) {
        return Err(DatabaseError::InvalidInput(format!(
            "embedding.clip_vector length {} does not match vector_dim {} * 4 bytes",
            embedding.clip_vector.len(),
            embedding.vector_dim
        )));
    }
    validate_epoch(embedding.processed_at, "embedding.processed_at")?;

    conn.execute(
        "INSERT INTO embeddings (
             file_id, clip_vector, embedding_model, vector_dim, blob_format, processed_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(file_id) DO UPDATE SET
             clip_vector = excluded.clip_vector,
             embedding_model = excluded.embedding_model,
             vector_dim = excluded.vector_dim,
             blob_format = excluded.blob_format,
             processed_at = excluded.processed_at",
        params![
            embedding.file_id,
            embedding.clip_vector,
            embedding.embedding_model,
            embedding.vector_dim,
            embedding.blob_format.as_db_str(),
            embedding.processed_at,
        ],
    )?;
    Ok(())
}

/// Fetches the embedding record for `file_id`.
pub fn get_embedding(
    conn: &Connection,
    file_id: i64,
) -> Result<Option<EmbeddingRecord>, DatabaseError> {
    let raw = conn
        .query_row(
            "SELECT file_id, clip_vector, embedding_model, vector_dim, blob_format, processed_at
               FROM embeddings
              WHERE file_id = ?1",
            [file_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, f64>(5)?,
                ))
            },
        )
        .optional()?;

    let Some((file_id, clip_vector, embedding_model, vector_dim, fmt_str, processed_at)) = raw
    else {
        return Ok(None);
    };
    let blob_format = EmbeddingBlobFormat::from_db_str(&fmt_str).ok_or_else(|| {
        DatabaseError::InvalidData(format!("unknown embeddings.blob_format '{fmt_str}'"))
    })?;

    Ok(Some(EmbeddingRecord {
        file_id,
        clip_vector,
        embedding_model,
        vector_dim,
        blob_format,
        processed_at,
    }))
}

/// Counts total rows in `embeddings`.
pub fn count_embeddings(conn: &Connection) -> Result<u64, DatabaseError> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM embeddings", [], |row| row.get(0))?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Deletes the embedding record for `file_id`.
pub fn delete_embedding(conn: &Connection, file_id: i64) -> Result<bool, DatabaseError> {
    let changed = conn.execute("DELETE FROM embeddings WHERE file_id = ?1", [file_id])?;
    Ok(changed > 0)
}

// ---------------------------------------------------------------------------
// thumbnails
// ---------------------------------------------------------------------------

/// Inserts or updates cached thumbnail metadata (preserving actual dimensions and `size_preset`).
pub fn upsert_thumbnail(conn: &Connection, thumb: &ThumbnailRecord) -> Result<(), DatabaseError> {
    validate_non_empty(&thumb.thumb_path, "thumbnail.thumb_path")?;
    validate_non_empty(&thumb.format, "thumbnail.format")?;
    if thumb.width <= 0 || thumb.height <= 0 {
        return Err(DatabaseError::InvalidInput(
            "thumbnail dimensions must be > 0".to_owned(),
        ));
    }
    validate_epoch(thumb.generated_at, "thumbnail.generated_at")?;

    conn.execute(
        "INSERT INTO thumbnails (
             file_id, thumb_path, width, height, format, size_preset, generated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(file_id) DO UPDATE SET
             thumb_path = excluded.thumb_path,
             width = excluded.width,
             height = excluded.height,
             format = excluded.format,
             size_preset = excluded.size_preset,
             generated_at = excluded.generated_at",
        params![
            thumb.file_id,
            thumb.thumb_path,
            thumb.width,
            thumb.height,
            thumb.format.to_ascii_lowercase(),
            thumb.size_preset.as_str(),
            thumb.generated_at,
        ],
    )?;
    Ok(())
}

/// Fetches thumbnail cache metadata for `file_id`.
pub fn get_thumbnail(
    conn: &Connection,
    file_id: i64,
) -> Result<Option<ThumbnailRecord>, DatabaseError> {
    let raw = conn
        .query_row(
            "SELECT file_id, thumb_path, width, height, format, size_preset, generated_at
               FROM thumbnails
              WHERE file_id = ?1",
            [file_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, f64>(6)?,
                ))
            },
        )
        .optional()?;

    let Some((file_id, thumb_path, width, height, format, preset_str, generated_at)) = raw else {
        return Ok(None);
    };
    let size_preset = ThumbnailSize::from_db_str(&preset_str).ok_or_else(|| {
        DatabaseError::InvalidData(format!("unknown thumbnails.size_preset '{preset_str}'"))
    })?;

    Ok(Some(ThumbnailRecord {
        file_id,
        thumb_path,
        width,
        height,
        format,
        size_preset,
        generated_at,
    }))
}

/// Deletes thumbnail cache metadata for `file_id`.
pub fn delete_thumbnail(conn: &Connection, file_id: i64) -> Result<bool, DatabaseError> {
    let changed = conn.execute("DELETE FROM thumbnails WHERE file_id = ?1", [file_id])?;
    Ok(changed > 0)
}

// ---------------------------------------------------------------------------
// settings
// ---------------------------------------------------------------------------

/// Sets a key/value entry in `settings` using a numeric Unix epoch timestamp.
pub fn set_setting(
    conn: &Connection,
    key: &str,
    value: &str,
    updated_at: f64,
) -> Result<(), DatabaseError> {
    validate_non_empty(key, "setting.key")?;
    validate_epoch(updated_at, "setting.updated_at")?;
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET
             value = excluded.value,
             updated_at = excluded.updated_at",
        params![key, value, updated_at],
    )?;
    Ok(())
}

/// Fetches a single entry from `settings`.
pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<SettingRecord>, DatabaseError> {
    Ok(conn
        .query_row(
            "SELECT key, value, updated_at FROM settings WHERE key = ?1",
            [key],
            |row| {
                Ok(SettingRecord {
                    key: row.get(0)?,
                    value: row.get(1)?,
                    updated_at: row.get(2)?,
                })
            },
        )
        .optional()?)
}

/// Lists all rows in `settings` ordered by `key ASC`.
pub fn list_settings(conn: &Connection) -> Result<Vec<SettingRecord>, DatabaseError> {
    let mut stmt = conn.prepare("SELECT key, value, updated_at FROM settings ORDER BY key ASC")?;
    let rows = stmt.query_map([], |row| {
        Ok(SettingRecord {
            key: row.get(0)?,
            value: row.get(1)?,
            updated_at: row.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Deletes a key from `settings`.
pub fn delete_setting(conn: &Connection, key: &str) -> Result<bool, DatabaseError> {
    let changed = conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
    Ok(changed > 0)
}

// ---------------------------------------------------------------------------
// drive_aliases
// ---------------------------------------------------------------------------

/// Inserts or updates a removable/external drive alias mapping.
pub fn upsert_drive_alias(
    conn: &Connection,
    record: &DriveAliasRecord,
) -> Result<(), DatabaseError> {
    validate_non_empty(&record.device_id, "drive_alias.device_id")?;
    validate_non_empty(&record.alias, "drive_alias.alias")?;
    validate_epoch(record.last_seen, "drive_alias.last_seen")?;

    conn.execute(
        "INSERT INTO drive_aliases (device_id, alias, mount_point, last_seen)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(device_id) DO UPDATE SET
             alias = excluded.alias,
             mount_point = excluded.mount_point,
             last_seen = excluded.last_seen",
        params![
            record.device_id,
            record.alias,
            record.mount_point,
            record.last_seen
        ],
    )?;
    Ok(())
}

/// Fetches a drive alias by stable `device_id`.
pub fn get_drive_alias_by_device(
    conn: &Connection,
    device_id: &str,
) -> Result<Option<DriveAliasRecord>, DatabaseError> {
    Ok(conn
        .query_row(
            "SELECT device_id, alias, mount_point, last_seen FROM drive_aliases WHERE device_id = ?1",
            [device_id],
            |row| {
                Ok(DriveAliasRecord {
                    device_id: row.get(0)?,
                    alias: row.get(1)?,
                    mount_point: row.get(2)?,
                    last_seen: row.get(3)?,
                })
            },
        )
        .optional()?)
}

/// Fetches a drive alias by unique short `alias`.
pub fn get_drive_alias_by_alias(
    conn: &Connection,
    alias: &str,
) -> Result<Option<DriveAliasRecord>, DatabaseError> {
    Ok(conn
        .query_row(
            "SELECT device_id, alias, mount_point, last_seen FROM drive_aliases WHERE alias = ?1",
            [alias],
            |row| {
                Ok(DriveAliasRecord {
                    device_id: row.get(0)?,
                    alias: row.get(1)?,
                    mount_point: row.get(2)?,
                    last_seen: row.get(3)?,
                })
            },
        )
        .optional()?)
}

/// Lists all drive aliases ordered by `alias ASC`.
pub fn list_drive_aliases(conn: &Connection) -> Result<Vec<DriveAliasRecord>, DatabaseError> {
    let mut stmt = conn.prepare(
        "SELECT device_id, alias, mount_point, last_seen FROM drive_aliases ORDER BY alias ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(DriveAliasRecord {
            device_id: row.get(0)?,
            alias: row.get(1)?,
            mount_point: row.get(2)?,
            last_seen: row.get(3)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Deletes a drive alias mapping by `device_id`.
pub fn delete_drive_alias(conn: &Connection, device_id: &str) -> Result<bool, DatabaseError> {
    let changed = conn.execute(
        "DELETE FROM drive_aliases WHERE device_id = ?1",
        [device_id],
    )?;
    Ok(changed > 0)
}

// ---------------------------------------------------------------------------
// tags & photo_tags
// ---------------------------------------------------------------------------

/// Creates a normalized trimmed tag or returns the existing row with the same name.
pub fn create_or_get_tag(
    conn: &Connection,
    name: &str,
    created_at: f64,
) -> Result<TagRecord, DatabaseError> {
    let trimmed = name.trim();
    validate_non_empty(trimmed, "tag.name")?;
    validate_epoch(created_at, "tag.created_at")?;

    conn.execute(
        "INSERT OR IGNORE INTO tags (name, created_at) VALUES (?1, ?2)",
        params![trimmed, created_at],
    )?;
    Ok(conn.query_row(
        "SELECT id, name, created_at FROM tags WHERE name = ?1",
        [trimmed],
        |row| {
            Ok(TagRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        },
    )?)
}

/// Renames an existing tag (trigger `trg_tags_fts_rename` updates `photos_fts`).
pub fn rename_tag(conn: &Connection, tag_id: i64, new_name: &str) -> Result<bool, DatabaseError> {
    let trimmed = new_name.trim();
    validate_non_empty(trimmed, "tag.name")?;
    let changed = conn.execute(
        "UPDATE tags SET name = ?1 WHERE id = ?2",
        params![trimmed, tag_id],
    )?;
    Ok(changed > 0)
}

/// Deletes a tag and cascades its `photo_tags` links.
pub fn delete_tag(conn: &Connection, tag_id: i64) -> Result<bool, DatabaseError> {
    let changed = conn.execute("DELETE FROM tags WHERE id = ?1", [tag_id])?;
    Ok(changed > 0)
}

/// Lists all tags ordered by `name ASC`.
pub fn list_tags(conn: &Connection) -> Result<Vec<TagRecord>, DatabaseError> {
    let mut stmt = conn.prepare("SELECT id, name, created_at FROM tags ORDER BY name ASC")?;
    let rows = stmt.query_map([], |row| {
        Ok(TagRecord {
            id: row.get(0)?,
            name: row.get(1)?,
            created_at: row.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Attaches `tag_id` to `file_id` idempotently (updating `photos_fts` via trigger).
pub fn attach_tag(
    conn: &Connection,
    file_id: i64,
    tag_id: i64,
    created_at: f64,
) -> Result<(), DatabaseError> {
    validate_epoch(created_at, "photo_tag.created_at")?;
    conn.execute(
        "INSERT OR IGNORE INTO photo_tags (file_id, tag_id, created_at) VALUES (?1, ?2, ?3)",
        params![file_id, tag_id, created_at],
    )?;
    Ok(())
}

/// Detaches `tag_id` from `file_id` (updating `photos_fts` via trigger).
pub fn detach_tag(conn: &Connection, file_id: i64, tag_id: i64) -> Result<bool, DatabaseError> {
    let changed = conn.execute(
        "DELETE FROM photo_tags WHERE file_id = ?1 AND tag_id = ?2",
        params![file_id, tag_id],
    )?;
    Ok(changed > 0)
}

/// Lists all tags attached to `file_id` ordered by `name ASC`.
pub fn list_tags_for_photo(
    conn: &Connection,
    file_id: i64,
) -> Result<Vec<TagRecord>, DatabaseError> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.created_at
           FROM tags t
           JOIN photo_tags pt ON pt.tag_id = t.id
          WHERE pt.file_id = ?1
          ORDER BY t.name ASC",
    )?;
    let rows = stmt.query_map([file_id], |row| {
        Ok(TagRecord {
            id: row.get(0)?,
            name: row.get(1)?,
            created_at: row.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Lists all `file_id` values carrying `tag_id`, ordered ascending.
pub fn list_photo_ids_for_tag(conn: &Connection, tag_id: i64) -> Result<Vec<i64>, DatabaseError> {
    let mut stmt =
        conn.prepare("SELECT file_id FROM photo_tags WHERE tag_id = ?1 ORDER BY file_id ASC")?;
    let rows = stmt.query_map([tag_id], |row| row.get(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// ocr_text
// ---------------------------------------------------------------------------

/// Inserts or updates offline OCR text for a photo (synced into `photos_fts` via trigger).
pub fn upsert_ocr_text(conn: &Connection, ocr: &OcrTextRecord) -> Result<(), DatabaseError> {
    validate_non_empty(&ocr.language, "ocr.language")?;
    validate_epoch(ocr.processed_at, "ocr.processed_at")?;
    if let Some(conf) = ocr.confidence {
        if !conf.is_finite() || !(0.0..=1.0).contains(&conf) {
            return Err(DatabaseError::InvalidInput(format!(
                "ocr.confidence must be in 0.0..=1.0, got {conf}"
            )));
        }
    }

    conn.execute(
        "INSERT INTO ocr_text (
             file_id, extracted_text, language, engine_version, confidence, processed_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(file_id) DO UPDATE SET
             extracted_text = excluded.extracted_text,
             language = excluded.language,
             engine_version = excluded.engine_version,
             confidence = excluded.confidence,
             processed_at = excluded.processed_at",
        params![
            ocr.file_id,
            ocr.extracted_text,
            ocr.language.trim(),
            ocr.engine_version,
            ocr.confidence,
            ocr.processed_at,
        ],
    )?;
    Ok(())
}

/// Fetches OCR text for `file_id`.
pub fn get_ocr_text(
    conn: &Connection,
    file_id: i64,
) -> Result<Option<OcrTextRecord>, DatabaseError> {
    Ok(conn
        .query_row(
            "SELECT file_id, extracted_text, language, engine_version, confidence, processed_at
               FROM ocr_text
              WHERE file_id = ?1",
            [file_id],
            |row| {
                Ok(OcrTextRecord {
                    file_id: row.get(0)?,
                    extracted_text: row.get(1)?,
                    language: row.get(2)?,
                    engine_version: row.get(3)?,
                    confidence: row.get(4)?,
                    processed_at: row.get(5)?,
                })
            },
        )
        .optional()?)
}

/// Deletes OCR text for `file_id` (clears `photos_fts.ocr_text` via trigger).
pub fn delete_ocr_text(conn: &Connection, file_id: i64) -> Result<bool, DatabaseError> {
    let changed = conn.execute("DELETE FROM ocr_text WHERE file_id = ?1", [file_id])?;
    Ok(changed > 0)
}

// ---------------------------------------------------------------------------
// consent_records (append-only audit log)
// ---------------------------------------------------------------------------

/// Appends an immutable biometric consent grant or revocation entry.
pub fn append_consent_record(
    conn: &Connection,
    record: &NewConsentRecord,
) -> Result<ConsentRecord, DatabaseError> {
    let policy = record.policy_version.trim();
    validate_non_empty(policy, "consent.policy_version")?;
    validate_epoch(record.recorded_at, "consent.recorded_at")?;

    let id: i64 = conn.query_row(
        "INSERT INTO consent_records (feature, granted, policy_version, recorded_at, notes)
         VALUES (?1, ?2, ?3, ?4, ?5)
         RETURNING id",
        params![
            record.feature.as_db_str(),
            i64::from(record.granted),
            policy,
            record.recorded_at,
            record.notes,
        ],
        |row| row.get(0),
    )?;

    Ok(ConsentRecord {
        id,
        feature: record.feature,
        granted: record.granted,
        policy_version: policy.to_owned(),
        recorded_at: record.recorded_at,
        notes: record.notes.clone(),
    })
}

fn map_consent_row(row: &Row<'_>) -> Result<ConsentRecord, DatabaseError> {
    let id: i64 = row.get(0)?;
    let feature_str: String = row.get(1)?;
    let granted_int: i64 = row.get(2)?;
    let policy_version: String = row.get(3)?;
    let recorded_at: f64 = row.get(4)?;
    let notes: Option<String> = row.get(5)?;
    let feature = ConsentFeature::from_db_str(&feature_str).ok_or_else(|| {
        DatabaseError::InvalidData(format!("unknown consent_records.feature '{feature_str}'"))
    })?;
    Ok(ConsentRecord {
        id,
        feature,
        granted: granted_int != 0,
        policy_version,
        recorded_at,
        notes,
    })
}

/// Returns the most recent consent record for `feature` (ordered by `recorded_at DESC, id DESC`).
pub fn latest_consent_for_feature(
    conn: &Connection,
    feature: ConsentFeature,
) -> Result<Option<ConsentRecord>, DatabaseError> {
    let mut stmt = conn.prepare(
        "SELECT id, feature, granted, policy_version, recorded_at, notes
           FROM consent_records
          WHERE feature = ?1
          ORDER BY recorded_at DESC, id DESC
          LIMIT 1",
    )?;
    let mut rows = stmt.query([feature.as_db_str()])?;
    match rows.next()? {
        Some(row) => Ok(Some(map_consent_row(row)?)),
        None => Ok(None),
    }
}

/// Lists full append-only consent audit history for `feature` (newest first).
pub fn list_consent_records(
    conn: &Connection,
    feature: ConsentFeature,
) -> Result<Vec<ConsentRecord>, DatabaseError> {
    let mut stmt = conn.prepare(
        "SELECT id, feature, granted, policy_version, recorded_at, notes
           FROM consent_records
          WHERE feature = ?1
          ORDER BY recorded_at DESC, id DESC",
    )?;
    let mut rows = stmt.query([feature.as_db_str()])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(map_consent_row(row)?);
    }
    Ok(out)
}

/// Returns `true` strictly when the latest recorded consent event for `feature` is granted.
pub fn has_active_consent(
    conn: &Connection,
    feature: ConsentFeature,
) -> Result<bool, DatabaseError> {
    Ok(latest_consent_for_feature(conn, feature)?.is_some_and(|r| r.granted))
}
