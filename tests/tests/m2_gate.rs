//! End-to-end Milestone M2 integration gate exercising real SQLite fixtures across
//! `migrations` (M2.2/M2.4), `database` (M2.3), `core` config & legacy import (M2.1/M2.5),
//! and `domain` contracts.

use ideal_goggles_core::{
    import_legacy_settings_entries, merge_legacy_onboarding_into_config,
    parse_legacy_onboarding_json, ConfigStore,
};
use ideal_goggles_database::repos::{
    attach_tag, create_or_get_tag, delete_photos_under_root, has_active_consent, list_settings,
    upsert_ocr_text,
};
use ideal_goggles_database::Database;
use ideal_goggles_domain::{
    AppConfig, CapabilityState, ConsentFeature, OcrTextRecord, ThumbnailSize,
};
use ideal_goggles_migrations::migrate_legacy_database;
use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ig-m2-gate-{label}-{}-{}",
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

fn raw_f32_blob(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn length_prefixed_f32_blob(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + values.len() * 4);
    out.extend_from_slice(&(values.len() as u32).to_le_bytes());
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[test]
fn m2_end_to_end_legacy_db_onboarding_config_and_fts5_gate() {
    assert_eq!(ideal_goggles_migrations::status(), CapabilityState::Ready);
    assert_eq!(ideal_goggles_database::status(), CapabilityState::Ready);

    let temp = TempDir::new("e2e");
    let legacy_db = temp.0.join("legacy").join("photos.db");
    let backup_dir = temp.0.join("backups");
    let target_db = temp.0.join("data").join("photos.db");
    let config_path = temp.0.join("config").join("config.json");
    fs::create_dir_all(legacy_db.parent().unwrap()).expect("mkdir legacy");

    #[cfg(unix)]
    let (root_main, root_extra, root_bad, photo_a, photo_b, folder_a, folder_b) = (
        "/photos/2024",
        "/photos/2024_vacation",
        "/photos/../secret",
        "/photos/2024/mountain.jpg",
        "/photos/2024_vacation/harbor.jpg",
        "/photos/2024",
        "/photos/2024_vacation",
    );
    #[cfg(windows)]
    let (root_main, root_extra, root_bad, photo_a, photo_b, folder_a, folder_b) = (
        r"C:\photos\2024",
        r"C:\photos\2024_vacation",
        r"C:\photos\..\secret",
        r"C:\photos\2024\mountain.jpg",
        r"C:\photos\2024_vacation\harbor.jpg",
        r"C:\photos\2024",
        r"C:\photos\2024_vacation",
    );

    // 1. Seed a realistic pre-Rust SQLite database using exact legacy 001 DDL.
    let legacy_sql = include_str!("../../backend/src/db/migrations/001_initial_schema.sql");
    let src = Connection::open(&legacy_db).expect("create legacy DB");
    src.execute_batch(legacy_sql).expect("seed legacy schema");
    let roots_json = serde_json::to_string(&vec![root_main, root_bad]).unwrap();

    src.execute(
        "INSERT INTO photos (id, path, folder, filename, ext, size, created_ts, modified_ts, sha1, indexed_at)
         VALUES (1, ?1, ?2, 'mountain.jpg', 'JPG', 3000, 1700000000.0, 1700000010.0, ?3, '2025-02-01T12:00:00Z')",
        rusqlite::params![photo_a, folder_a, "c".repeat(64)],
    )
    .unwrap();
    src.execute(
        "INSERT INTO photos (id, path, folder, filename, ext, size, created_ts, modified_ts, sha1, indexed_at)
         VALUES (2, ?1, ?2, 'harbor.jpg', 'jpg', 4000, 1700000000.0, 1700000010.0, ?3, '2025-02-02 08:00:00')",
        rusqlite::params![photo_b, folder_b, "d".repeat(40)],
    )
    .unwrap();
    src.execute(
        "INSERT INTO exif (file_id, camera_make, camera_model) VALUES (1, 'Leica', 'Q3')",
        [],
    )
    .unwrap();
    src.execute(
        "INSERT INTO exif (file_id, camera_make) VALUES (404, 'GhostCam')",
        [],
    )
    .unwrap();
    src.execute(
        "INSERT INTO embeddings (file_id, clip_vector, embedding_model, processed_at)
         VALUES (1, ?1, 'clip-vit-b-32', '2025-02-01T12:05:00Z')",
        [raw_f32_blob(&vec![0.0625f32; 512])],
    )
    .unwrap();
    src.execute(
        "INSERT INTO people (id, name, face_vector, sample_count, created_at, updated_at, active)
         VALUES (1, 'Sam', ?1, 1, 1700000000.0, '2025-02-01 00:00:00', 1)",
        [length_prefixed_f32_blob(&[0.5, 0.5, 0.5, 0.5])],
    )
    .unwrap();
    src.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES ('roots', ?1, '2025-02-01 00:00:00')",
        [&roots_json],
    )
    .unwrap();
    for (k, v) in [
        ("face_search_enabled", "true"),
        ("semantic_search_enabled", "true"),
        ("ocr_enabled", "true"),
        ("ocr_languages", "eng,deu"),
        ("batch_size", "64"),
        ("thumbnail_size", "large"),
        ("thumbnail_quality", "90"),
    ] {
        src.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, '2025-02-01 00:00:00')",
            [k, v],
        )
        .unwrap();
    }
    let source_bytes_before = fs::read(&legacy_db).expect("snapshot source bytes");
    drop(src);

    // 2. Migrate into fresh authoritative schema-v2 DB with rollback backup.
    let mig_report = migrate_legacy_database(&legacy_db, &target_db, &backup_dir, 1_738_400_000.0)
        .expect("migrate legacy DB");
    assert_eq!(mig_report.photos_migrated, 2);
    assert_eq!(mig_report.dropped_orphan_exif, 1);
    assert_eq!(mig_report.non_sha256_hashes, 1);
    assert_eq!(mig_report.people_quarantined, 1);
    assert!(mig_report.backup_path.as_ref().is_some_and(|p| p.exists()));
    assert_eq!(
        fs::read(&legacy_db).expect("source untouched"),
        source_bytes_before
    );

    assert!(mig_report
        .warnings
        .iter()
        .any(|w| w.contains("face_search_enabled=true overridden to false")));

    // 3. Reopen via Database::open (M2.3), import settings + onboarding (M2.5), save ConfigStore (M2.1).
    let db = Database::open(&target_db).expect("open migrated DB");
    assert_eq!(db.integrity_check().unwrap(), "ok");
    assert_eq!(db.foreign_key_violations().unwrap(), 0);
    assert!(db.fts5_enabled().unwrap());
    assert!(!has_active_consent(db.connection(), ConsentFeature::FaceRecognition).unwrap());

    let settings_pairs: Vec<(String, String)> = list_settings(db.connection())
        .expect("list settings")
        .into_iter()
        .map(|r| (r.key, r.value))
        .collect();
    let cfg_import = import_legacy_settings_entries(&settings_pairs, &AppConfig::default());
    // M2.4 already rewrote face_search_enabled='false'; verify M2.5 independently blocks raw 'true'.
    assert!(!cfg_import.skipped_face_enable);
    assert!(!cfg_import.config.toggles.face_search_enabled);
    let raw_face_import = import_legacy_settings_entries(
        &[("face_search_enabled".to_owned(), "true".to_owned())],
        &AppConfig::default(),
    );
    assert!(raw_face_import.skipped_face_enable);
    assert!(!raw_face_import.config.toggles.face_search_enabled);
    assert!(cfg_import.config.toggles.ocr_enabled);
    assert_eq!(cfg_import.config.toggles.ocr_languages, vec!["eng", "deu"]);
    assert_eq!(cfg_import.config.batch_size, 64);
    assert_eq!(cfg_import.config.thumbnail_size, ThumbnailSize::Large);
    assert_eq!(cfg_import.config.thumbnail_quality, 90);
    assert_eq!(cfg_import.quarantined_roots.len(), 1);

    let onboarding_json = serde_json::json!({
        "state": {
            "completed": true,
            "currentStep": 3,
            "selectedFolders": [root_main, root_extra, "relative/ignored"],
            "indexingStarted": true,
            "skipOnboarding": false
        },
        "version": 1
    })
    .to_string();
    let onboarding = parse_legacy_onboarding_json(&onboarding_json).expect("parse onboarding");
    assert_eq!(onboarding.accepted_roots.len(), 2);
    assert_eq!(onboarding.rejected_roots.len(), 1);

    let merged = merge_legacy_onboarding_into_config(&cfg_import.config, &onboarding);
    assert_eq!(merged.roots.len(), 2);
    assert!(merged.offline_only);
    assert!(!merged.telemetry_enabled);
    assert!(!merged.toggles.face_search_enabled);

    ideal_goggles_core::save_config_atomic(&config_path, &merged)
        .expect("persist merged config atomically");
    let reloaded = ConfigStore::load_or_default(&config_path).expect("reload ConfigStore");
    assert_eq!(reloaded.get(), merged);

    // 4. Exercise FTS5 OCR/tag triggers and segment-aware deletion on migrated rows.
    upsert_ocr_text(
        db.connection(),
        &OcrTextRecord {
            file_id: 1,
            extracted_text: "Alpine trailhead sign".to_owned(),
            language: "eng".to_owned(),
            engine_version: "offline-1".to_owned(),
            confidence: Some(0.9),
            processed_at: 1_738_400_010.0,
        },
    )
    .unwrap();
    let tag = create_or_get_tag(db.connection(), "expedition", 1_738_400_011.0).unwrap();
    attach_tag(db.connection(), 1, tag.id, 1_738_400_012.0).unwrap();

    for q in ["mountain", "Leica", "Alpine", "expedition"] {
        let hit: i64 = db
            .connection()
            .query_row(
                "SELECT rowid FROM photos_fts WHERE photos_fts MATCH ?1",
                [q],
                |r| r.get(0),
            )
            .unwrap_or_else(|e| panic!("FTS5 failed for {q}: {e}"));
        assert_eq!(hit, 1);
    }

    assert_eq!(
        delete_photos_under_root(db.connection(), root_main).unwrap(),
        1
    );
    let remaining_id: i64 = db
        .connection()
        .query_row("SELECT id FROM photos", [], |r| r.get(0))
        .unwrap();
    assert_eq!(remaining_id, 2);
}
