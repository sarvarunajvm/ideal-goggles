//! Unit and real-SQLite tests for M2.4 legacy DB compatibility reader & migration.

use ideal_goggles_domain::EmbeddingBlobFormat;
use ideal_goggles_migrations::{
    decode_legacy_clip_embedding_blob, decode_legacy_face_vector_blob, migrate_legacy_database,
    parse_legacy_timestamp_str,
};
use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ig-legacy-mig-{label}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_raw_f32_blob(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn make_face_blob(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + values.len() * 4);
    out.extend_from_slice(&(values.len() as u32).to_le_bytes());
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[test]
fn parses_legacy_timestamps_and_decodes_dual_blob_formats() {
    assert_eq!(
        parse_legacy_timestamp_str("1735689600").unwrap(),
        1_735_689_600.0
    );
    assert_eq!(
        parse_legacy_timestamp_str("2025-01-01 00:00:00").unwrap(),
        1_735_689_600.0
    );
    assert_eq!(
        parse_legacy_timestamp_str("2025-01-01T02:00:00+02:00").unwrap(),
        1_735_689_600.0
    );
    assert_eq!(
        parse_legacy_timestamp_str("2025-01-01T00:00:00.500Z").unwrap(),
        1_735_689_600.5
    );
    assert!(parse_legacy_timestamp_str("2025-02-30 00:00:00").is_err());
    assert!(parse_legacy_timestamp_str("not-a-date").is_err());

    let raw_clip = make_raw_f32_blob(&[0.5, -0.5, 1.0, 0.0]);
    let (decoded, fmt) = decode_legacy_clip_embedding_blob(&raw_clip).expect("decode clip");
    assert_eq!(fmt, EmbeddingBlobFormat::LegacyRawF32);
    assert_eq!(decoded, vec![0.5, -0.5, 1.0, 0.0]);
    assert!(decode_legacy_clip_embedding_blob(&[1, 2, 3]).is_err());
    assert!(decode_legacy_clip_embedding_blob(&make_raw_f32_blob(&[f32::NAN])).is_err());

    let face_blob = make_face_blob(&[0.25, 0.75]);
    assert_eq!(
        decode_legacy_face_vector_blob(&face_blob).expect("decode face"),
        vec![0.25, 0.75]
    );
    assert!(decode_legacy_face_vector_blob(&[2, 0, 0, 0, 1, 2]).is_err());
}

#[test]
fn migrates_legacy_db_with_backup_coercion_orphan_cleanup_and_face_quarantine() {
    let temp = TempDir::new("full");
    let source = temp.0.join("legacy.db");
    let target = temp.0.join("v2").join("photos.db");
    let backup_dir = temp.0.join("backups");

    let legacy_sql = include_str!("../../backend/src/db/migrations/001_initial_schema.sql");
    let src_conn = Connection::open(&source).expect("create legacy DB");
    src_conn
        .execute_batch(legacy_sql)
        .expect("apply exact legacy 001 schema");

    let clip_vec = make_raw_f32_blob(&vec![0.125f32; 512]);
    let face_vec = make_face_blob(&[0.25, 0.5, -0.25, 0.0]);
    let sha1_legacy = "b".repeat(40);
    let sha256_modern = "a".repeat(64);

    src_conn
        .execute(
            "INSERT INTO photos (id, path, folder, filename, ext, size, created_ts, modified_ts, sha1, indexed_at)
             VALUES (10, '/photos/sunset.jpg', '/photos', 'sunset.jpg', 'JPG', 2048, 1700000000.0, 1700000010.0, ?1, '2025-01-01T00:00:00Z')",
            [&sha256_modern],
        )
        .expect("insert photo 10");
    src_conn
        .execute(
            "INSERT INTO photos (id, path, folder, filename, ext, size, created_ts, modified_ts, sha1, indexed_at)
             VALUES (11, '/photos/old.png', '/photos', 'old.png', 'png', 1024, 1700000000.0, 1700000010.0, ?1, NULL)",
            [&sha1_legacy],
        )
        .expect("insert photo 11");
    // Valid + orphan EXIF, thumbnail, embedding
    src_conn
        .execute(
            "INSERT INTO exif (file_id, camera_make, camera_model, iso) VALUES (10, 'Ricoh', 'GR III', 200)",
            [],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO exif (file_id, camera_make) VALUES (999, 'OrphanCam')",
            [],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO thumbnails (file_id, thumb_path, width, height, format, generated_at)
             VALUES (10, '10/00/10.webp', 384, 256, 'webp', '2025-01-01 00:00:00')",
            [],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO thumbnails (file_id, thumb_path, width, height, format, generated_at)
             VALUES (999, '99/00/999.webp', 384, 256, 'webp', 1700000000.0)",
            [],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO embeddings (file_id, clip_vector, embedding_model, processed_at)
             VALUES (10, ?1, 'ViT-B/32', '2025-01-01T00:00:00Z')",
            [&clip_vec],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO embeddings (file_id, clip_vector, embedding_model, processed_at)
             VALUES (11, X'010203', 'ViT-B/32', 1700000000.0)",
            [],
        )
        .unwrap();
    // Plaintext people + faces (must be quarantined!) + orphan face
    src_conn
        .execute(
            "INSERT INTO people (id, name, face_vector, sample_count, created_at, updated_at, active)
             VALUES (3, 'Alex', ?1, 2, 1700000000.0, '2025-01-01 00:00:00', 1)",
            [&face_vec],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO faces (id, file_id, person_id, box_xyxy, face_vector, confidence, verified)
             VALUES (5, 10, 3, '[1,2,3,4]', ?1, 0.95, 1)",
            [&face_vec],
        )
        .unwrap();
    // Simulate a legacy DB written with foreign_keys = OFF containing an orphan face row.
    src_conn
        .execute_batch("PRAGMA foreign_keys = OFF;")
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO faces (id, file_id, person_id, box_xyxy, face_vector, confidence, verified)
             VALUES (6, 999, 3, '[1,2,3,4]', ?1, 0.5, 0)",
            [&face_vec],
        )
        .unwrap();
    // Duplicate alias + legacy face_search_enabled='true'
    src_conn
        .execute(
            "INSERT INTO drive_aliases (device_id, alias, mount_point, last_seen) VALUES ('dev-a', 'EXT', '/mnt/a', 100.0)",
            [],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO drive_aliases (device_id, alias, mount_point, last_seen) VALUES ('dev-b', 'EXT', '/mnt/b', '2025-01-01 00:00:00')",
            [],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO settings (key, value, updated_at) VALUES ('face_search_enabled', 'true', '2025-01-01 00:00:00')",
            [],
        )
        .unwrap();
    drop(src_conn);

    let report =
        migrate_legacy_database(&source, &target, &backup_dir, 1_735_689_700.0).expect("migrate");
    assert_eq!(report.photos_migrated, 2);
    assert_eq!(report.exif_migrated, 1);
    assert_eq!(report.dropped_orphan_exif, 1);
    assert_eq!(report.thumbnails_migrated, 1);
    assert_eq!(report.dropped_orphan_thumbnails, 1);
    assert_eq!(report.embeddings_migrated, 1);
    assert_eq!(report.dropped_corrupt_embeddings, 1);
    assert_eq!(report.people_quarantined, 1);
    assert_eq!(report.faces_quarantined, 1);
    assert_eq!(report.dropped_orphan_faces, 1);
    assert_eq!(report.non_sha256_hashes, 1);
    assert_eq!(report.duplicate_aliases_renamed, 1);
    assert!(report.timestamps_coerced >= 6);

    let backup = report.backup_path.expect("backup path created");
    assert!(backup.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Verify migrated DB integrity, privacy quarantine, numeric types, and FTS5 sync.
    let dst = Connection::open(&target).expect("open migrated DB");
    let (encrypted, active): (i64, i64) = dst
        .query_row(
            "SELECT encrypted, active FROM people WHERE id = 3",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((encrypted, active), (0, 0));

    let (f_enc, f_ver): (i64, i64) = dst
        .query_row(
            "SELECT encrypted, verified FROM faces WHERE id = 5",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((f_enc, f_ver), (0, 0));

    let consent_granted: i64 = dst
        .query_row(
            "SELECT granted FROM consent_records WHERE feature = 'face_recognition' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(consent_granted, 0);

    let face_setting: String = dst
        .query_row(
            "SELECT value FROM settings WHERE key = 'face_search_enabled'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(face_setting, "false");

    let schema_ver: String = dst
        .query_row(
            "SELECT value FROM settings WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(schema_ver, "2");

    let (indexed_type, indexed_val): (String, f64) = dst
        .query_row(
            "SELECT typeof(indexed_at), indexed_at FROM photos WHERE id = 10",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(indexed_type, "real");
    assert_eq!(indexed_val, 1_735_689_600.0);

    let (dim, fmt): (i64, String) = dst
        .query_row(
            "SELECT vector_dim, blob_format FROM embeddings WHERE file_id = 10",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(dim, 512);
    assert_eq!(fmt, "legacy_raw_f32");

    let fts_hit: i64 = dst
        .query_row(
            "SELECT rowid FROM photos_fts WHERE photos_fts MATCH 'Ricoh'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fts_hit, 10);

    // Refuses to overwrite existing target DB.
    assert!(migrate_legacy_database(&source, &target, &backup_dir, 1_735_689_700.0).is_err());
}
