//! Real-filesystem and real-SQLite integration tests for the M3.1 incremental crawler.

use ideal_goggles_database::repos::{count_photos, get_photo_by_path, mark_photo_indexed};
use ideal_goggles_database::Database;
use ideal_goggles_indexing::{
    crawl_roots, crawl_roots_cancellable, sniff_image_header, CrawlConfig, CrawlError,
    CrawlIssueKind,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

static SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ig-crawler-{label}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir temp");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn minimal_jpeg(tag: &[u8]) -> Vec<u8> {
    let mut data = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    data.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    data.extend_from_slice(tag);
    data.extend_from_slice(&[0xFF, 0xD9]);
    data
}

fn minimal_png(tag: &[u8]) -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
    data.extend_from_slice(tag);
    data
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir parent");
    }
    fs::write(path, bytes).expect("write file");
}

#[test]
fn sniff_image_header_validates_all_supported_formats() {
    assert!(sniff_image_header("jpg", &[0xFF, 0xD8, 0xFF, 0xE0]));
    assert!(sniff_image_header(".JPEG", &[0xFF, 0xD8, 0xFF, 0xDB]));
    assert!(sniff_image_header("png", b"\x89PNG\r\n\x1a\n\0\0"));
    assert!(sniff_image_header("webp", b"RIFF\x10\0\0\0WEBP"));
    assert!(sniff_image_header("tif", b"II*\0\x08\0\0\0"));
    assert!(sniff_image_header("tiff", b"MM\0*\0\0\0\x08"));
    assert!(sniff_image_header("heic", b"\0\0\0\x18ftypheic"));
    assert!(sniff_image_header("heif", b"\0\0\0\x18ftypmif1"));

    assert!(!sniff_image_header("jpg", b"not a jpeg file!"));
    assert!(!sniff_image_header("png", b"\x89PNG"));
    assert!(!sniff_image_header("webp", b"RIFF\x10\0\0\0WAVE"));
    assert!(!sniff_image_header("heic", b"\0\0\0\x18ftypisom"));
    assert!(!sniff_image_header("txt", b"hello world"));
}

#[test]
fn incremental_crawl_diffs_new_unchanged_modified_deleted_corrupt_and_offline_roots() {
    let temp = TempDir::new("diff");
    let lib_a = temp.0.join("photos");
    let lib_sub = lib_a.join("2024");
    let lib_offline = temp.0.join("unmounted_drive");

    let img_a = lib_a.join("2024").join("alpha.JPG");
    let img_b = lib_a.join("beta.png");
    let img_hidden = lib_a.join(".hidden.jpg");
    let img_hidden_dir = lib_a.join(".cache").join("secret.jpg");
    let img_zero = lib_a.join("empty.jpg");
    let img_bad = lib_a.join("disguised.jpg");
    let ignored_txt = lib_a.join("notes.txt");

    write_file(&img_a, &minimal_jpeg(b"alpha-v1"));
    write_file(&img_b, &minimal_png(b"beta-v1"));
    write_file(&img_hidden, &minimal_jpeg(b"hidden"));
    write_file(&img_hidden_dir, &minimal_jpeg(b"hidden-dir"));
    write_file(&img_zero, b"");
    write_file(&img_bad, b"this is plain text disguised as jpg");
    write_file(&ignored_txt, b"ignore me");

    // Seed an offline drive root beforehand, then remove the folder to simulate disconnect.
    let offline_img = lib_offline.join("external.jpg");
    write_file(&offline_img, &minimal_jpeg(b"offline-keep"));

    let mut db = Database::open_in_memory().expect("open DB");
    let cfg = CrawlConfig {
        max_workers: 2,
        ..CrawlConfig::default()
    };

    // Pass 1: discover alpha + beta + external, isolate empty + disguised, dedup overlapping sub-root.
    let r1 = crawl_roots(
        &mut db,
        &[
            lib_a.to_string_lossy().into_owned(),
            lib_sub.to_string_lossy().into_owned(),
            lib_offline.to_string_lossy().into_owned(),
        ],
        &cfg,
    )
    .expect("pass 1 crawl");
    assert_eq!(r1.roots_scanned, 3);
    assert_eq!(r1.roots_offline, 0);
    assert_eq!(r1.new_files, 3);
    assert_eq!(r1.modified_files, 0);
    assert_eq!(r1.unchanged_files, 0);
    assert_eq!(r1.deleted_files, 0);
    assert_eq!(r1.corrupted_files, 2);
    assert_eq!(r1.errors, 0);
    assert!(r1.issues.iter().any(|i| i.kind == CrawlIssueKind::ZeroByte));
    assert!(r1
        .issues
        .iter()
        .any(|i| i.kind == CrawlIssueKind::InvalidHeader));
    assert_eq!(count_photos(db.connection()).unwrap(), 3);

    let canonical_a = fs::canonicalize(&img_a)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let rec_a = get_photo_by_path(db.connection(), &canonical_a)
        .unwrap()
        .expect("alpha row");
    assert_eq!(rec_a.ext, "jpg");
    assert_eq!(rec_a.content_hash.len(), 64);
    assert!(rec_a.indexed_at.is_none());
    mark_photo_indexed(db.connection(), rec_a.id, 1_735_689_600.0, 1).unwrap();

    // Disconnect external drive before Pass 2.
    fs::remove_dir_all(&lib_offline).expect("simulate disconnect");

    // Pass 2: unchanged fast-path, offline drive preserved (not deleted!).
    let r2 = crawl_roots(
        &mut db,
        &[
            lib_a.to_string_lossy().into_owned(),
            lib_offline.to_string_lossy().into_owned(),
        ],
        &cfg,
    )
    .expect("pass 2 crawl");
    assert_eq!(r2.roots_scanned, 1);
    assert_eq!(r2.roots_offline, 1);
    assert_eq!(r2.new_files, 0);
    assert_eq!(r2.modified_files, 0);
    assert_eq!(r2.unchanged_files, 2);
    assert_eq!(r2.deleted_files, 0);
    assert_eq!(count_photos(db.connection()).unwrap(), 3);

    // Pass 3: touch alpha with identical bytes (same SHA-256 -> preserves indexed_at),
    // modify beta content (different SHA-256 -> modified), remove nothing yet.
    thread::sleep(Duration::from_millis(20));
    write_file(&img_a, &minimal_jpeg(b"alpha-v1"));
    write_file(&img_b, &minimal_png(b"beta-v2-changed"));
    let r3 =
        crawl_roots(&mut db, &[lib_a.to_string_lossy().into_owned()], &cfg).expect("pass 3 crawl");
    assert_eq!(r3.new_files, 0);
    assert_eq!(r3.modified_files, 1);
    assert_eq!(r3.unchanged_files, 1);
    assert_eq!(r3.deleted_files, 0);
    let rec_a_after = get_photo_by_path(db.connection(), &canonical_a)
        .unwrap()
        .expect("alpha still present");
    assert_eq!(rec_a_after.id, rec_a.id);
    assert_eq!(rec_a_after.indexed_at, Some(1_735_689_600.0));

    // Pass 4: delete beta from disk -> deleted from DB; corrupt alpha -> quarantined & NOT deleted!
    fs::remove_file(&img_b).expect("delete beta");
    write_file(&img_a, b"corrupted bytes now");
    let r4 =
        crawl_roots(&mut db, &[lib_a.to_string_lossy().into_owned()], &cfg).expect("pass 4 crawl");
    assert_eq!(r4.deleted_files, 1);
    assert_eq!(r4.corrupted_files, 3); // empty, disguised, and now alpha
    assert!(get_photo_by_path(db.connection(), &canonical_a)
        .unwrap()
        .is_some());
    assert_eq!(count_photos(db.connection()).unwrap(), 2); // alpha + offline external
}

#[test]
fn cancellation_aborts_before_committing_and_config_bounds_are_enforced() {
    let temp = TempDir::new("cancel");
    write_file(&temp.0.join("one.jpg"), &minimal_jpeg(b"1"));
    let mut db = Database::open_in_memory().expect("open DB");

    let bad_cfg = CrawlConfig {
        max_workers: 0,
        ..CrawlConfig::default()
    };
    assert!(matches!(
        crawl_roots(&mut db, &[temp.0.to_string_lossy().into_owned()], &bad_cfg),
        Err(CrawlError::InvalidConfig(_))
    ));

    let cancel = AtomicBool::new(true);
    let err = crawl_roots_cancellable(
        &mut db,
        &[temp.0.to_string_lossy().into_owned()],
        &CrawlConfig::default(),
        &cancel,
    )
    .expect_err("cancelled crawl must return Err");
    assert!(matches!(err, CrawlError::Cancelled));
    assert_eq!(count_photos(db.connection()).unwrap(), 0);
}
