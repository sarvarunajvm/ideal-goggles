//! Real bundled-SQLite integration tests for `Database` and all M2.3 repositories.

use ideal_goggles_database::repos::{
    append_consent_record, attach_tag, count_embeddings, count_photos, create_or_get_tag,
    delete_drive_alias, delete_exif, delete_photo_by_id, delete_photos_under_root, delete_setting,
    delete_tag, detach_tag, get_drive_alias_by_alias, get_drive_alias_by_device, get_embedding,
    get_exif, get_ocr_text, get_photo_by_id, get_photo_by_path, get_setting, get_thumbnail,
    has_active_consent, latest_consent_for_feature, list_consent_records, list_drive_aliases,
    list_photo_ids_for_tag, list_photos_page, list_settings, list_tags, list_tags_for_photo,
    mark_photo_indexed, rename_tag, set_setting, upsert_drive_alias, upsert_embedding, upsert_exif,
    upsert_ocr_text, upsert_photo, upsert_thumbnail,
};
use ideal_goggles_database::{Database, DatabaseError};
use ideal_goggles_domain::{
    ConsentFeature, DriveAliasRecord, EmbeddingBlobFormat, EmbeddingRecord, ExifRecord,
    NewConsentRecord, NewPhoto, OcrTextRecord, ThumbnailRecord, ThumbnailSize,
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ideal-goggles-db-{label}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample_photo(path: &str, folder: &str, filename: &str) -> NewPhoto {
    NewPhoto {
        path: path.to_owned(),
        folder: folder.to_owned(),
        filename: filename.to_owned(),
        ext: "JPG".to_owned(),
        size: 4096,
        created_ts: 1_700_000_000.0,
        modified_ts: 1_700_000_010.0,
        content_hash: "a".repeat(64),
        phash: Some("deadbeefcafebabe".to_owned()),
        indexed_at: None,
        index_version: 1,
    }
}

#[test]
fn open_creates_private_on_disk_database_and_migrates() {
    let temp = TempDir::new("open");
    let db_dir = temp.0.join("data");
    let db_path = db_dir.join("photos.db");

    let db = Database::open(&db_path).expect("open on-disk database");
    assert_eq!(db.path(), Some(db_path.as_path()));
    assert_eq!(db.last_migration().applied_versions, vec![1, 2]);
    assert_eq!(
        db.schema_version().expect("schema_version").as_deref(),
        Some("2")
    );
    assert!(db.fts5_enabled().expect("fts5_enabled"));
    assert_eq!(db.integrity_check().expect("integrity_check"), "ok");
    assert_eq!(db.foreign_key_violations().expect("fk_check"), 0);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(&db_dir)
            .expect("dir meta")
            .permissions()
            .mode()
            & 0o777;
        let file_mode = fs::metadata(&db_path)
            .expect("file meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
    }

    drop(db);
    let reopened = Database::open(&db_path).expect("reopen existing database");
    assert!(reopened.last_migration().applied_versions.is_empty());
    assert_eq!(reopened.last_migration().current_version, 2);
}

#[test]
fn full_repository_crud_fts5_sync_and_cascade_delete() {
    let db = Database::open_in_memory().expect("open in-memory DB");
    let conn = db.connection();

    // photos upsert preserves primary key id and normalizes ext
    let inserted = upsert_photo(
        conn,
        &sample_photo("/photos/2024/beach.jpg", "/photos/2024", "beach.jpg"),
    )
    .expect("insert photo");
    assert_eq!(inserted.ext, "jpg");
    let mut updated_input = sample_photo("/photos/2024/beach.jpg", "/photos/2024", "beach.jpg");
    updated_input.size = 8192;
    let updated = upsert_photo(conn, &updated_input).expect("upsert existing photo");
    assert_eq!(updated.id, inserted.id);
    assert_eq!(updated.size, 8192);
    assert_eq!(
        get_photo_by_path(conn, "/photos/2024/beach.jpg")
            .expect("by path")
            .map(|p| p.id),
        Some(inserted.id)
    );
    assert!(mark_photo_indexed(conn, inserted.id, 1_700_000_020.0, 2).expect("mark indexed"));
    let reloaded = get_photo_by_id(conn, inserted.id)
        .expect("by id")
        .expect("exists");
    assert_eq!(reloaded.indexed_at, Some(1_700_000_020.0));
    assert_eq!(reloaded.index_version, 2);

    // exif
    let exif = ExifRecord {
        file_id: inserted.id,
        shot_dt: Some("2024-07-04T18:30:00Z".to_owned()),
        camera_make: Some("Fujifilm".to_owned()),
        camera_model: Some("X-T5".to_owned()),
        lens: Some("XF 23mm".to_owned()),
        iso: Some(125),
        aperture: Some(2.0),
        shutter_speed: Some("1/500".to_owned()),
        focal_length: Some(23.0),
        gps_lat: Some(37.7749),
        gps_lon: Some(-122.4194),
        orientation: Some(6),
    };
    upsert_exif(conn, &exif).expect("upsert exif");
    assert_eq!(get_exif(conn, inserted.id).expect("get exif"), Some(exif));

    // embeddings (including dimension/byte-length check)
    let bad_emb = EmbeddingRecord {
        file_id: inserted.id,
        clip_vector: vec![0u8; 8],
        embedding_model: "clip-vit-b-32".to_owned(),
        vector_dim: 4,
        blob_format: EmbeddingBlobFormat::F32LeV1,
        processed_at: 1_700_000_025.0,
    };
    assert!(matches!(
        upsert_embedding(conn, &bad_emb),
        Err(DatabaseError::InvalidInput(_))
    ));
    let emb = EmbeddingRecord {
        clip_vector: vec![0u8; 16],
        ..bad_emb
    };
    upsert_embedding(conn, &emb).expect("upsert embedding");
    assert_eq!(count_embeddings(conn).expect("count embeddings"), 1);
    assert_eq!(
        get_embedding(conn, inserted.id).expect("get embedding"),
        Some(emb)
    );

    // thumbnails
    let thumb = ThumbnailRecord {
        file_id: inserted.id,
        thumb_path: "01/00/1.webp".to_owned(),
        width: 384,
        height: 256,
        format: "WEBP".to_owned(),
        size_preset: ThumbnailSize::Medium,
        generated_at: 1_700_000_030.0,
    };
    upsert_thumbnail(conn, &thumb).expect("upsert thumbnail");
    let got_thumb = get_thumbnail(conn, inserted.id)
        .expect("get thumbnail")
        .expect("exists");
    assert_eq!(got_thumb.format, "webp");
    assert_eq!(got_thumb.size_preset, ThumbnailSize::Medium);

    // ocr_text
    let ocr = OcrTextRecord {
        file_id: inserted.id,
        extracted_text: "Boardwalk Cafe receipt".to_owned(),
        language: "eng".to_owned(),
        engine_version: "offline-1".to_owned(),
        confidence: Some(0.91),
        processed_at: 1_700_000_035.0,
    };
    upsert_ocr_text(conn, &ocr).expect("upsert ocr");
    assert_eq!(get_ocr_text(conn, inserted.id).expect("get ocr"), Some(ocr));
    assert!(matches!(
        upsert_ocr_text(
            conn,
            &OcrTextRecord {
                file_id: inserted.id,
                extracted_text: "bad".to_owned(),
                language: "eng".to_owned(),
                engine_version: "offline-1".to_owned(),
                confidence: Some(1.5),
                processed_at: 1_700_000_036.0,
            }
        ),
        Err(DatabaseError::InvalidInput(_))
    ));

    // tags + rename trigger into photos_fts
    let tag = create_or_get_tag(conn, "  summer  ", 1_700_000_040.0).expect("create tag");
    assert_eq!(tag.name, "summer");
    assert_eq!(
        create_or_get_tag(conn, "summer", 1_700_000_041.0)
            .expect("get existing tag")
            .id,
        tag.id
    );
    attach_tag(conn, inserted.id, tag.id, 1_700_000_042.0).expect("attach tag");
    attach_tag(conn, inserted.id, tag.id, 1_700_000_042.0).expect("idempotent attach");
    assert_eq!(
        list_tags_for_photo(conn, inserted.id)
            .expect("tags for photo")
            .len(),
        1
    );
    assert_eq!(
        list_photo_ids_for_tag(conn, tag.id).expect("photos for tag"),
        vec![inserted.id]
    );

    for q in ["beach", "Fujifilm", "Boardwalk", "summer"] {
        let hit: i64 = conn
            .query_row(
                "SELECT rowid FROM photos_fts WHERE photos_fts MATCH ?1",
                [q],
                |row| row.get(0),
            )
            .unwrap_or_else(|e| panic!("FTS5 query failed for {q}: {e}"));
        assert_eq!(hit, inserted.id);
    }

    assert!(rename_tag(conn, tag.id, "coastal").expect("rename tag"));
    let coastal_hits: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM photos_fts WHERE photos_fts MATCH 'coastal'",
            [],
            |row| row.get(0),
        )
        .expect("coastal hit");
    assert_eq!(coastal_hits, 1);

    // settings & drive_aliases
    set_setting(conn, "index_version", "2", 1_700_000_050.0).expect("set setting");
    assert_eq!(
        get_setting(conn, "index_version")
            .expect("get setting")
            .map(|s| s.value),
        Some("2".to_owned())
    );
    assert!(list_settings(conn).expect("list settings").len() >= 2);
    assert!(delete_setting(conn, "index_version").expect("delete setting"));

    let alias = DriveAliasRecord {
        device_id: "uuid-123".to_owned(),
        alias: "EXT_SSD".to_owned(),
        mount_point: Some("/Volumes/EXT_SSD".to_owned()),
        last_seen: 1_700_000_055.0,
    };
    upsert_drive_alias(conn, &alias).expect("upsert drive alias");
    assert_eq!(
        get_drive_alias_by_device(conn, "uuid-123").expect("by device"),
        Some(alias.clone())
    );
    assert_eq!(
        get_drive_alias_by_alias(conn, "EXT_SSD").expect("by alias"),
        Some(alias)
    );
    assert_eq!(list_drive_aliases(conn).expect("list aliases").len(), 1);
    assert!(delete_drive_alias(conn, "uuid-123").expect("delete alias"));

    // consent_records append-only audit log
    assert!(!has_active_consent(conn, ConsentFeature::FaceRecognition).expect("default denied"));
    append_consent_record(
        conn,
        &NewConsentRecord {
            feature: ConsentFeature::FaceRecognition,
            granted: true,
            policy_version: "v1".to_owned(),
            recorded_at: 100.0,
            notes: Some("explicit opt-in".to_owned()),
        },
    )
    .expect("grant consent");
    assert!(has_active_consent(conn, ConsentFeature::FaceRecognition).expect("granted"));
    append_consent_record(
        conn,
        &NewConsentRecord {
            feature: ConsentFeature::FaceRecognition,
            granted: false,
            policy_version: "v1".to_owned(),
            recorded_at: 200.0,
            notes: Some("revoked".to_owned()),
        },
    )
    .expect("revoke consent");
    assert!(!has_active_consent(conn, ConsentFeature::FaceRecognition).expect("revoked"));
    assert_eq!(
        latest_consent_for_feature(conn, ConsentFeature::FaceRecognition)
            .expect("latest consent")
            .map(|r| r.granted),
        Some(false)
    );
    assert_eq!(
        list_consent_records(conn, ConsentFeature::FaceRecognition)
            .expect("consent history")
            .len(),
        2
    );

    // detach + delete exif + cascade delete photo cleans dependent rows and FTS5
    assert!(detach_tag(conn, inserted.id, tag.id).expect("detach tag"));
    attach_tag(conn, inserted.id, tag.id, 1_700_000_060.0).expect("re-attach tag");
    assert!(delete_exif(conn, inserted.id).expect("delete exif"));
    assert!(delete_photo_by_id(conn, inserted.id).expect("delete photo"));
    assert_eq!(count_photos(conn).expect("count photos"), 0);
    assert_eq!(count_embeddings(conn).expect("count embeddings"), 0);
    assert_eq!(get_thumbnail(conn, inserted.id).expect("thumb gone"), None);
    assert_eq!(get_ocr_text(conn, inserted.id).expect("ocr gone"), None);
    assert_eq!(
        list_photo_ids_for_tag(conn, tag.id)
            .expect("join gone")
            .len(),
        0
    );
    assert_eq!(list_tags(conn).expect("tag preserved").len(), 1);
    assert!(delete_tag(conn, tag.id).expect("delete tag"));
    let fts_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM photos_fts", [], |row| row.get(0))
        .expect("fts count");
    assert_eq!(fts_count, 0);
    assert_eq!(db.foreign_key_violations().expect("fk clean"), 0);
}

#[test]
fn segment_aware_root_delete_pagination_and_transaction_rollback() {
    let mut db = Database::open_in_memory().expect("open in-memory DB");
    let conn = db.connection();

    let p1 = upsert_photo(
        conn,
        &sample_photo("/photos/2024/a.jpg", "/photos/2024", "a.jpg"),
    )
    .expect("p1");
    let p2 = upsert_photo(
        conn,
        &sample_photo(
            "/photos/2024_vacation/b.jpg",
            "/photos/2024_vacation",
            "b.jpg",
        ),
    )
    .expect("p2");
    let p3 = upsert_photo(
        conn,
        &sample_photo(r"C:\shots\100%_raw\c.jpg", r"C:\shots\100%_raw", "c.jpg"),
    )
    .expect("p3");
    let _p4 = upsert_photo(
        conn,
        &sample_photo(
            r"C:\shots\100%_raw_backup\d.jpg",
            r"C:\shots\100%_raw_backup",
            "d.jpg",
        ),
    )
    .expect("p4");

    assert_eq!(count_photos(conn).expect("4 photos"), 4);
    let page = list_photos_page(conn, 2, 1).expect("page 2");
    assert_eq!(
        page.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![p2.id, p3.id]
    );

    // Deleting /photos/2024 must NOT touch /photos/2024_vacation (fixes D-11).
    assert_eq!(
        delete_photos_under_root(conn, "/photos/2024/").expect("delete 2024"),
        1
    );
    assert!(get_photo_by_id(conn, p1.id).expect("p1 gone").is_none());
    assert!(get_photo_by_id(conn, p2.id).expect("p2 kept").is_some());

    // LIKE metacharacters (% and _) must be escaped literally.
    assert_eq!(
        delete_photos_under_root(conn, r"C:\shots\100%_raw").expect("delete literal wildcard"),
        1
    );
    assert_eq!(count_photos(conn).expect("2 remain"), 2);

    // Transaction rollback leaves state untouched on Err.
    let res: Result<(), DatabaseError> = db.with_transaction(|tx| {
        upsert_photo(
            tx,
            &sample_photo(
                "/photos/temp/rolled_back.jpg",
                "/photos/temp",
                "rolled_back.jpg",
            ),
        )?;
        Err(DatabaseError::InvalidInput("force rollback".to_owned()))
    });
    assert!(res.is_err());
    assert_eq!(count_photos(db.connection()).expect("still 2"), 2);
}
