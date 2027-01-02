//! Bounded, cancellable incremental filesystem crawler for Ideal Goggles.
//!
//! Replaces legacy `backend/src/workers/crawler.py` (`D-10`, `F-22`) with:
//! - Real SQLite fingerprint diffing (canonical path + size + mtime + SHA-256).
//! - Fast-path skip when `size`, `mtime` (within tolerance), and `index_version` match.
//! - Bounded worker threads (`std::thread::scope`) and fixed 64 KiB streaming hash buffers.
//! - Lightweight magic-header sniffing that isolates zero-byte and corrupted/disguised files.
//! - Safe disconnected-root handling (never deletes indexed photos from offline drives).
//! - Atomic SQLite commit gated by an `AtomicBool` cancellation flag.

use ideal_goggles_database::repos::{
    delete_photo_by_id, list_photo_fingerprints_under_root, touch_photo_metadata, upsert_photo,
};
use ideal_goggles_database::{Database, DatabaseError};
use ideal_goggles_domain::{is_supported_image_extension, NewPhoto, PhotoFingerprint};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use walkdir::WalkDir;

const HASH_BUFFER_BYTES: usize = 64 * 1024;
const HEADER_SNIFF_BYTES: usize = 16;

/// Upper bound on worker threads spawned by the crawler.
pub const MAX_CRAWL_WORKERS: usize = 64;

/// Configuration controlling bounded incremental crawling behavior.
#[derive(Debug, Clone, PartialEq)]
pub struct CrawlConfig {
    /// Maximum worker threads used for parallel header sniffing and SHA-256 hashing (`1..=64`).
    pub max_workers: usize,
    /// Optional recursion depth limit passed to `WalkDir`.
    pub max_depth: Option<usize>,
    /// Whether to follow directory/file symlinks during traversal.
    pub follow_symlinks: bool,
    /// Whether to skip hidden files and subdirectories (names starting with `.`).
    pub skip_hidden: bool,
    /// Active index version persisted on discovered photos (`>= 1`).
    pub index_version: i64,
    /// Filesystem modification-time comparison tolerance in seconds.
    pub mtime_tolerance_secs: f64,
    /// When `true`, disables the size+mtime fast path and re-verifies every file's SHA-256.
    pub force_full_rehash: bool,
}

impl Default for CrawlConfig {
    fn default() -> Self {
        Self {
            max_workers: 4,
            max_depth: None,
            follow_symlinks: false,
            skip_hidden: true,
            index_version: 1,
            mtime_tolerance_secs: 0.001,
            force_full_rehash: false,
        }
    }
}

impl CrawlConfig {
    /// Validates configuration bounds before starting a crawl.
    pub fn validate(&self) -> Result<(), CrawlError> {
        if self.max_workers == 0 || self.max_workers > MAX_CRAWL_WORKERS {
            return Err(CrawlError::InvalidConfig(format!(
                "max_workers must be in 1..={MAX_CRAWL_WORKERS}, got {}",
                self.max_workers
            )));
        }
        if self.index_version < 1 {
            return Err(CrawlError::InvalidConfig(format!(
                "index_version must be >= 1, got {}",
                self.index_version
            )));
        }
        if !self.mtime_tolerance_secs.is_finite() || self.mtime_tolerance_secs < 0.0 {
            return Err(CrawlError::InvalidConfig(format!(
                "mtime_tolerance_secs must be finite and >= 0.0, got {}",
                self.mtime_tolerance_secs
            )));
        }
        Ok(())
    }
}

/// Classification of an isolated file or root error encountered while crawling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrawlIssueKind {
    /// File has zero bytes.
    ZeroByte,
    /// File header bytes do not match its declared image extension.
    InvalidHeader,
    /// OS denied permission to read the file or directory.
    PermissionDenied,
    /// Other filesystem I/O failure.
    IoError,
    /// Path canonicalization or non-directory root failure.
    PathError,
    /// Configured root folder is missing or offline (indexed DB rows are preserved).
    DisconnectedRoot,
}

/// Non-fatal issue isolated so remaining library files continue indexing cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlIssue {
    /// Affected file or root path.
    pub path: String,
    /// Structured issue category.
    pub kind: CrawlIssueKind,
    /// Human-readable error context.
    pub message: String,
}

/// Summary report returned after a completed incremental crawl.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrawlReport {
    /// Number of configured roots reachable and scanned.
    pub roots_scanned: usize,
    /// Number of configured roots missing/offline (their DB rows were kept intact).
    pub roots_offline: usize,
    /// Total deduplicated supported image files discovered under reachable roots.
    pub total_discovered: usize,
    /// Newly inserted rows in `photos`.
    pub new_files: usize,
    /// Existing rows whose content hash or size changed (`indexed_at` cleared for re-index).
    pub modified_files: usize,
    /// Existing rows unchanged by fast-path or identical SHA-256 verification.
    pub unchanged_files: usize,
    /// Rows removed because they no longer exist under a reachable root.
    pub deleted_files: usize,
    /// Supported-extension files quarantined as zero-byte or invalid-header.
    pub corrupted_files: usize,
    /// Other I/O, permission, path, or disconnected-root issues recorded.
    pub errors: usize,
    /// Wall-clock duration in milliseconds.
    pub duration_ms: u64,
    /// Detailed list of isolated issues.
    pub issues: Vec<CrawlIssue>,
    /// Canonical or observed paths quarantined due to corruption.
    pub quarantined_paths: Vec<String>,
}

/// Errors that abort a crawl cleanly without partial database commits.
#[derive(Debug, Error)]
pub enum CrawlError {
    /// Invalid [`CrawlConfig`] parameter.
    #[error("invalid crawl configuration: {0}")]
    InvalidConfig(String),
    /// Caller set the cancellation token before commit.
    #[error("crawl cancelled before database commit")]
    Cancelled,
    /// Database error reading fingerprints or committing changes.
    #[error("database error during crawl: {0}")]
    Database(#[from] DatabaseError),
}

struct HashCandidate {
    canonical_path: String,
    path_buf: PathBuf,
    folder: String,
    filename: String,
    ext: String,
    size: i64,
    created_ts: f64,
    modified_ts: f64,
    existing: Option<PhotoFingerprint>,
}

enum WorkerOutcome {
    Hashed(Box<(NewPhoto, Option<PhotoFingerprint>)>),
    Issue {
        issue: CrawlIssue,
        quarantined: bool,
    },
}

/// Checks leading magic bytes for all 8 supported Ideal Goggles image extensions.
///
/// Returns `true` when `header` matches the expected container signature for `ext`.
#[must_use]
pub fn sniff_image_header(ext: &str, header: &[u8]) -> bool {
    match ext
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => header.len() >= 3 && header[..3] == [0xFF, 0xD8, 0xFF],
        "png" => header.len() >= 8 && header[..8] == *b"\x89PNG\r\n\x1a\n",
        "webp" => header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP",
        "tif" | "tiff" => {
            header.len() >= 4 && matches!(&header[..4], b"II*\0" | b"MM\0*" | b"II+\0" | b"MM\0+")
        }
        "heic" | "heif" => {
            header.len() >= 12
                && &header[4..8] == b"ftyp"
                && matches!(
                    &header[8..12],
                    b"heic"
                        | b"heix"
                        | b"hevc"
                        | b"hevx"
                        | b"heim"
                        | b"heis"
                        | b"hevm"
                        | b"hevs"
                        | b"mif1"
                        | b"msf1"
                )
        }
        _ => false,
    }
}

/// Crawls `roots` incrementally against `db` without cancellation support.
pub fn crawl_roots(
    db: &mut Database,
    roots: &[String],
    config: &CrawlConfig,
) -> Result<CrawlReport, CrawlError> {
    let never_cancel = AtomicBool::new(false);
    crawl_roots_cancellable(db, roots, config, &never_cancel)
}

/// Crawls `roots` incrementally against `db` using bounded worker threads and atomic
/// database diffing. Aborts cleanly with [`CrawlError::Cancelled`] without committing
/// partial state if `cancel` is set to `true`.
pub fn crawl_roots_cancellable(
    db: &mut Database,
    roots: &[String],
    config: &CrawlConfig,
    cancel: &AtomicBool,
) -> Result<CrawlReport, CrawlError> {
    config.validate()?;
    let started = Instant::now();
    let mut report = CrawlReport::default();

    let mut reachable_roots: Vec<PathBuf> = Vec::new();
    let mut seen_roots: HashSet<PathBuf> = HashSet::new();

    for raw_root in roots {
        check_cancelled(cancel)?;
        let path = Path::new(raw_root.trim());
        if raw_root.trim().is_empty() {
            record_issue(
                &mut report,
                CrawlIssue {
                    path: raw_root.clone(),
                    kind: CrawlIssueKind::PathError,
                    message: "configured root path is empty".to_owned(),
                },
                false,
            );
            continue;
        }
        match fs::canonicalize(path) {
            Ok(canonical) => match fs::metadata(&canonical) {
                Ok(meta) if meta.is_dir() => {
                    if seen_roots.insert(canonical.clone()) {
                        reachable_roots.push(canonical);
                    }
                }
                Ok(_) => {
                    record_issue(
                        &mut report,
                        CrawlIssue {
                            path: raw_root.clone(),
                            kind: CrawlIssueKind::PathError,
                            message: "configured root path is not a directory".to_owned(),
                        },
                        false,
                    );
                }
                Err(err) => {
                    report.roots_offline += 1;
                    record_issue(
                        &mut report,
                        CrawlIssue {
                            path: raw_root.clone(),
                            kind: CrawlIssueKind::DisconnectedRoot,
                            message: err.to_string(),
                        },
                        false,
                    );
                }
            },
            Err(err) => {
                report.roots_offline += 1;
                record_issue(
                    &mut report,
                    CrawlIssue {
                        path: raw_root.clone(),
                        kind: CrawlIssueKind::DisconnectedRoot,
                        message: err.to_string(),
                    },
                    false,
                );
            }
        }
    }

    report.roots_scanned = reachable_roots.len();

    // Load DB fingerprints strictly for reachable roots (offline roots are untouched).
    let mut existing_by_path: HashMap<String, PhotoFingerprint> = HashMap::new();
    for root in &reachable_roots {
        check_cancelled(cancel)?;
        let root_str = root.to_string_lossy();
        for fp in list_photo_fingerprints_under_root(db.connection(), &root_str)? {
            existing_by_path.insert(fp.path.clone(), fp);
        }
    }

    let mut seen_canonical: HashSet<String> = HashSet::new();
    let mut candidates: Vec<HashCandidate> = Vec::new();

    for root in &reachable_roots {
        let mut walker = WalkDir::new(root).follow_links(config.follow_symlinks);
        if let Some(depth) = config.max_depth {
            walker = walker.max_depth(depth);
        }

        let iter = walker.into_iter().filter_entry(|entry| {
            if !config.skip_hidden || entry.depth() == 0 {
                return true;
            }
            !is_hidden_name(entry.file_name())
        });

        for entry_res in iter {
            check_cancelled(cancel)?;
            let entry = match entry_res {
                Ok(entry) => entry,
                Err(err) => {
                    let path_str = err
                        .path()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.to_string_lossy().into_owned());
                    let kind = match err.io_error().map(io::Error::kind) {
                        Some(io::ErrorKind::PermissionDenied) => CrawlIssueKind::PermissionDenied,
                        _ => CrawlIssueKind::IoError,
                    };
                    record_issue(
                        &mut report,
                        CrawlIssue {
                            path: path_str,
                            kind,
                            message: err.to_string(),
                        },
                        false,
                    );
                    continue;
                }
            };

            if !entry.file_type().is_file() {
                continue;
            }

            let entry_path = entry.path();
            let Some(ext_os) = entry_path.extension() else {
                continue;
            };
            let ext_raw = ext_os.to_string_lossy();
            if !is_supported_image_extension(&ext_raw) {
                continue;
            }

            let canonical_buf = match fs::canonicalize(entry_path) {
                Ok(p) => p,
                Err(err) => {
                    let kind = if err.kind() == io::ErrorKind::PermissionDenied {
                        CrawlIssueKind::PermissionDenied
                    } else {
                        CrawlIssueKind::PathError
                    };
                    record_issue(
                        &mut report,
                        CrawlIssue {
                            path: entry_path.to_string_lossy().into_owned(),
                            kind,
                            message: err.to_string(),
                        },
                        false,
                    );
                    continue;
                }
            };
            let canonical_str = canonical_buf.to_string_lossy().into_owned();
            if !seen_canonical.insert(canonical_str.clone()) {
                continue;
            }
            report.total_discovered += 1;

            let meta = match fs::metadata(&canonical_buf) {
                Ok(m) => m,
                Err(err) => {
                    let kind = if err.kind() == io::ErrorKind::PermissionDenied {
                        CrawlIssueKind::PermissionDenied
                    } else {
                        CrawlIssueKind::IoError
                    };
                    record_issue(
                        &mut report,
                        CrawlIssue {
                            path: canonical_str,
                            kind,
                            message: err.to_string(),
                        },
                        false,
                    );
                    continue;
                }
            };

            if meta.len() == 0 {
                record_issue(
                    &mut report,
                    CrawlIssue {
                        path: canonical_str,
                        kind: CrawlIssueKind::ZeroByte,
                        message: "file is empty (0 bytes)".to_owned(),
                    },
                    true,
                );
                continue;
            }

            let size = match i64::try_from(meta.len()) {
                Ok(s) => s,
                Err(_) => {
                    record_issue(
                        &mut report,
                        CrawlIssue {
                            path: canonical_str,
                            kind: CrawlIssueKind::IoError,
                            message: format!("file size exceeds i64::MAX ({})", meta.len()),
                        },
                        false,
                    );
                    continue;
                }
            };
            let modified_ts = meta.modified().map(system_time_to_epoch).unwrap_or(0.0);
            let created_ts = meta
                .created()
                .map(system_time_to_epoch)
                .unwrap_or(modified_ts);

            let existing = existing_by_path.get(&canonical_str).cloned();
            if !config.force_full_rehash {
                if let Some(ref fp) = existing {
                    let same_size = fp.size == size;
                    let same_mtime =
                        (fp.modified_ts - modified_ts).abs() <= config.mtime_tolerance_secs;
                    let same_version = fp.index_version >= config.index_version;
                    if same_size && same_mtime && same_version {
                        report.unchanged_files += 1;
                        continue;
                    }
                }
            }

            let folder = canonical_buf
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let filename = canonical_buf
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();

            candidates.push(HashCandidate {
                canonical_path: canonical_str,
                path_buf: canonical_buf,
                folder,
                filename,
                ext: ext_raw.to_ascii_lowercase(),
                size,
                created_ts,
                modified_ts,
                existing,
            });
        }
    }

    // Bounded worker pool for magic-byte sniffing + streaming SHA-256 hashing.
    let outcomes = hash_candidates_bounded(candidates, config, cancel)?;
    check_cancelled(cancel)?;

    let mut to_upsert: Vec<(NewPhoto, Option<PhotoFingerprint>)> = Vec::new();
    for outcome in outcomes {
        match outcome {
            WorkerOutcome::Hashed(entry) => to_upsert.push(*entry),
            WorkerOutcome::Issue { issue, quarantined } => {
                record_issue(&mut report, issue, quarantined);
            }
        }
    }

    let deleted_ids: Vec<i64> = existing_by_path
        .iter()
        .filter(|(path, _)| !seen_canonical.contains(*path))
        .map(|(_, fp)| fp.id)
        .collect();

    check_cancelled(cancel)?;

    let (mut new_count, mut mod_count, mut unchanged_count, mut del_count) =
        (0usize, 0usize, 0usize, 0usize);
    db.with_transaction(|tx| {
        for (mut photo, existing) in to_upsert {
            match existing {
                None => {
                    photo.indexed_at = None;
                    let _ = upsert_photo(tx, &photo)?;
                    new_count += 1;
                }
                Some(fp) => {
                    if fp.content_hash == photo.content_hash && fp.size == photo.size {
                        // Content is identical (e.g. touched mtime or index_version bump);
                        // keep existing indexed_at and phash intact.
                        let _ = touch_photo_metadata(
                            tx,
                            fp.id,
                            photo.created_ts,
                            photo.modified_ts,
                            photo.index_version,
                        )?;
                        unchanged_count += 1;
                    } else {
                        photo.indexed_at = None;
                        let _ = upsert_photo(tx, &photo)?;
                        mod_count += 1;
                    }
                }
            }
        }
        for id in deleted_ids {
            if delete_photo_by_id(tx, id)? {
                del_count += 1;
            }
        }
        Ok(())
    })?;

    report.new_files = new_count;
    report.modified_files = mod_count;
    report.unchanged_files += unchanged_count;
    report.deleted_files = del_count;
    report.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    tracing::info!(
        target: "ideal_goggles_indexing",
        roots_scanned = report.roots_scanned,
        roots_offline = report.roots_offline,
        discovered = report.total_discovered,
        new_files = report.new_files,
        modified_files = report.modified_files,
        unchanged_files = report.unchanged_files,
        deleted_files = report.deleted_files,
        corrupted_files = report.corrupted_files,
        errors = report.errors,
        duration_ms = report.duration_ms,
        "incremental crawl finished"
    );

    Ok(report)
}

fn hash_candidates_bounded(
    candidates: Vec<HashCandidate>,
    config: &CrawlConfig,
    cancel: &AtomicBool,
) -> Result<Vec<WorkerOutcome>, CrawlError> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let worker_count = config.max_workers.min(candidates.len());
    let next_idx = AtomicUsize::new(0);
    let results: Mutex<Vec<WorkerOutcome>> = Mutex::new(Vec::with_capacity(candidates.len()));

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let candidates_ref = &candidates;
            let next_ref = &next_idx;
            let results_ref = &results;
            scope.spawn(move || {
                let mut buf = vec![0u8; HASH_BUFFER_BYTES];
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = candidates_ref.get(idx) else {
                        return;
                    };
                    let outcome = process_candidate(item, config.index_version, &mut buf, cancel);
                    if let Some(outcome) = outcome {
                        if let Ok(mut guard) = results_ref.lock() {
                            guard.push(outcome);
                        }
                    }
                }
            });
        }
    });

    check_cancelled(cancel)?;
    Ok(results.into_inner().unwrap_or_default())
}

fn process_candidate(
    item: &HashCandidate,
    index_version: i64,
    buf: &mut [u8],
    cancel: &AtomicBool,
) -> Option<WorkerOutcome> {
    let mut file = match File::open(&item.path_buf) {
        Ok(f) => f,
        Err(err) => {
            let kind = if err.kind() == io::ErrorKind::PermissionDenied {
                CrawlIssueKind::PermissionDenied
            } else {
                CrawlIssueKind::IoError
            };
            return Some(WorkerOutcome::Issue {
                issue: CrawlIssue {
                    path: item.canonical_path.clone(),
                    kind,
                    message: err.to_string(),
                },
                quarantined: false,
            });
        }
    };

    let mut header = [0u8; HEADER_SNIFF_BYTES];
    let mut header_len = 0usize;
    while header_len < HEADER_SNIFF_BYTES {
        match file.read(&mut header[header_len..]) {
            Ok(0) => break,
            Ok(n) => header_len += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Some(WorkerOutcome::Issue {
                    issue: CrawlIssue {
                        path: item.canonical_path.clone(),
                        kind: CrawlIssueKind::IoError,
                        message: err.to_string(),
                    },
                    quarantined: false,
                });
            }
        }
    }

    if header_len == 0 {
        return Some(WorkerOutcome::Issue {
            issue: CrawlIssue {
                path: item.canonical_path.clone(),
                kind: CrawlIssueKind::ZeroByte,
                message: "file is empty (0 bytes)".to_owned(),
            },
            quarantined: true,
        });
    }

    if !sniff_image_header(&item.ext, &header[..header_len]) {
        return Some(WorkerOutcome::Issue {
            issue: CrawlIssue {
                path: item.canonical_path.clone(),
                kind: CrawlIssueKind::InvalidHeader,
                message: format!(
                    "file header does not match declared '.{}' image format",
                    item.ext
                ),
            },
            quarantined: true,
        });
    }

    let mut hasher = Sha256::new();
    hasher.update(&header[..header_len]);

    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        match file.read(buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Some(WorkerOutcome::Issue {
                    issue: CrawlIssue {
                        path: item.canonical_path.clone(),
                        kind: CrawlIssueKind::IoError,
                        message: err.to_string(),
                    },
                    quarantined: false,
                });
            }
        }
    }

    let digest = hasher.finalize();
    let mut content_hash = String::with_capacity(64);
    for byte in digest {
        let _ = write!(content_hash, "{byte:02x}");
    }

    Some(WorkerOutcome::Hashed(Box::new((
        NewPhoto {
            path: item.canonical_path.clone(),
            folder: item.folder.clone(),
            filename: item.filename.clone(),
            ext: item.ext.clone(),
            size: item.size,
            created_ts: item.created_ts,
            modified_ts: item.modified_ts,
            content_hash,
            phash: None,
            indexed_at: item.existing.as_ref().and_then(|fp| fp.indexed_at),
            index_version,
        },
        item.existing.clone(),
    ))))
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), CrawlError> {
    if cancel.load(Ordering::Relaxed) {
        Err(CrawlError::Cancelled)
    } else {
        Ok(())
    }
}

fn record_issue(report: &mut CrawlReport, issue: CrawlIssue, quarantined: bool) {
    if quarantined {
        report.corrupted_files += 1;
        report.quarantined_paths.push(issue.path.clone());
    } else {
        report.errors += 1;
    }
    report.issues.push(issue);
}

fn is_hidden_name(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

fn system_time_to_epoch(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}
