//! Validated local configuration persistence, segment-aware folder root helpers,
//! and thread-safe atomic [`ConfigStore`].
//!
//! Fixes legacy defects:
//! - `D-08`: single typed [`StorageLayout`] eliminates `THUMBNAIL_DIR` vs `THUMBNAILS_DIR` typo.
//! - `D-11`: [`path_is_within_root`] compares path components instead of `LIKE path || '%'`,
//!   [`ConfigStore::remove_root`] removes by canonical path, and [`ConfigStore::reset`]
//!   resets every field including `batch_size`.
//! - `D-14`: [`path_is_within_any_root`] provides reusable containment checks for IPC commands.

use crate::CoreError;
use ideal_goggles_domain::{
    AppConfig, AppConfigPatch, ConfigUpdateOutcome, StorageLayout, MAX_BATCH_SIZE,
    MAX_MAX_MEMORY_MB, MAX_MAX_WORKERS, MAX_OCR_LANGUAGES, MAX_THUMBNAIL_QUALITY, MIN_BATCH_SIZE,
    MIN_MAX_MEMORY_MB, MIN_MAX_WORKERS, MIN_THUMBNAIL_QUALITY,
};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// Default JSON configuration file name inside the platform app config directory.
pub const DEFAULT_CONFIG_FILE_NAME: &str = "config.json";

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Builds a typed local [`StorageLayout`] from platform base directories.
#[must_use]
pub fn resolve_storage_layout(
    config_dir: impl Into<PathBuf>,
    data_dir: impl Into<PathBuf>,
    cache_dir: impl Into<PathBuf>,
    logs_dir: impl Into<PathBuf>,
    models_dir: impl Into<PathBuf>,
) -> StorageLayout {
    let config_dir = config_dir.into();
    let data_dir = data_dir.into();
    let cache_dir = cache_dir.into();
    StorageLayout {
        config_file: config_dir.join(DEFAULT_CONFIG_FILE_NAME),
        database_file: data_dir.join("photos.db"),
        thumbnails_dir: cache_dir.join("thumbs"),
        cache_dir,
        logs_dir: logs_dir.into(),
        models_dir: models_dir.into(),
    }
}

/// Returns `true` if `candidate` equals `root` or lies underneath `root` at a
/// **path-segment boundary** (fixing legacy `LIKE path || '%'` prefix-collision `D-11`).
///
/// For example, `/photos/2024_vacation/a.jpg` is **not** within `/photos/2024`,
/// whereas `/photos/2024/sub/a.jpg` **is** within `/photos/2024`.
#[must_use]
pub fn path_is_within_root(candidate: &Path, root: &Path) -> bool {
    if !candidate.is_absolute() || !root.is_absolute() {
        return false;
    }
    let mut candidate_components = candidate.components();

    for root_comp in root.components() {
        if matches!(root_comp, Component::CurDir) {
            continue;
        }
        if matches!(root_comp, Component::ParentDir) {
            return false;
        }
        match candidate_components.next() {
            Some(cand_comp) if cand_comp == root_comp => {}
            _ => return false,
        }
    }
    true
}

/// Returns `true` if `candidate` falls inside at least one configured library root.
///
/// Reused by media/reveal IPC commands to prevent escaping configured roots (`D-14`).
#[must_use]
pub fn path_is_within_any_root(candidate: &Path, roots: &[String]) -> bool {
    roots
        .iter()
        .any(|root| path_is_within_root(candidate, Path::new(root)))
}

/// Validates a root path string structurally (without requiring disk presence).
///
/// Used when validating persisted configs so temporarily disconnected external drives
/// are preserved rather than wiped on startup (supporting M3.3 offline drives).
pub fn validate_root_syntax(raw: &str) -> Result<PathBuf, CoreError> {
    if raw.contains('\0') {
        return Err(CoreError::InvalidRootPath(
            "root path must not contain NUL bytes".to_owned(),
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidRootPath(
            "root path must not be empty".to_owned(),
        ));
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err(CoreError::InvalidRootPath(format!(
            "root path must be absolute: '{trimmed}'"
        )));
    }
    if path
        .components()
        .any(|comp| matches!(comp, Component::ParentDir))
    {
        return Err(CoreError::InvalidRootPath(format!(
            "root path must not contain '..' segments: '{trimmed}'"
        )));
    }
    Ok(path)
}

/// Validates, confirms existence as a directory, and canonicalizes a library root path.
pub fn normalize_root_path(raw: &str) -> Result<PathBuf, CoreError> {
    let syntax_ok = validate_root_syntax(raw)?;
    let canonical = fs::canonicalize(&syntax_ok).map_err(|err| {
        CoreError::InvalidRootPath(format!(
            "root path '{}' is not accessible: {err}",
            syntax_ok.display()
        ))
    })?;
    let meta = fs::metadata(&canonical).map_err(|err| {
        CoreError::InvalidRootPath(format!(
            "cannot inspect root path '{}': {err}",
            canonical.display()
        ))
    })?;
    if !meta.is_dir() {
        return Err(CoreError::InvalidRootPath(format!(
            "root path '{}' is not a directory",
            canonical.display()
        )));
    }
    Ok(canonical)
}

/// Validates, canonicalizes, and deduplicates a list of active library root folders.
pub fn validate_and_dedup_roots(raw_roots: &[String]) -> Result<Vec<String>, CoreError> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(raw_roots.len());
    for raw in raw_roots {
        let canonical = normalize_root_path(raw)?;
        let as_str = canonical.to_string_lossy().into_owned();
        if seen.insert(canonical) {
            out.push(as_str);
        }
    }
    Ok(out)
}

/// Computes `(added_roots, removed_roots)` comparing normalized path strings.
#[must_use]
pub fn root_diff(old_roots: &[String], new_roots: &[String]) -> (Vec<String>, Vec<String>) {
    let old_set: HashSet<&str> = old_roots.iter().map(String::as_str).collect();
    let new_set: HashSet<&str> = new_roots.iter().map(String::as_str).collect();

    let added = new_roots
        .iter()
        .filter(|root| !old_set.contains(root.as_str()))
        .cloned()
        .collect();
    let removed = old_roots
        .iter()
        .filter(|root| !new_set.contains(root.as_str()))
        .cloned()
        .collect();
    (added, removed)
}

fn validate_ocr_languages(langs: &[String]) -> Result<(), CoreError> {
    if langs.len() > MAX_OCR_LANGUAGES {
        return Err(CoreError::ConfigValidation(format!(
            "too many OCR languages ({}, max {MAX_OCR_LANGUAGES})",
            langs.len()
        )));
    }
    let mut seen = HashSet::new();
    for lang in langs {
        let valid_chars = !lang.is_empty()
            && lang.len() <= 16
            && lang
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
        if !valid_chars {
            return Err(CoreError::ConfigValidation(format!(
                "invalid OCR language code '{lang}'"
            )));
        }
        if !seen.insert(lang.as_str()) {
            return Err(CoreError::ConfigValidation(format!(
                "duplicate OCR language code '{lang}'"
            )));
        }
    }
    Ok(())
}

/// Validates all numeric bounds, feature fields, root syntax, and offline invariants.
pub fn validate_config(config: &AppConfig) -> Result<(), CoreError> {
    if config.schema_version == 0 {
        return Err(CoreError::ConfigValidation(
            "schema_version must be >= 1".to_owned(),
        ));
    }
    if config.index_version == 0 {
        return Err(CoreError::ConfigValidation(
            "index_version must be >= 1".to_owned(),
        ));
    }
    if !config.offline_only {
        return Err(CoreError::ConfigValidation(
            "offline_only must remain true".to_owned(),
        ));
    }
    if config.telemetry_enabled {
        return Err(CoreError::ConfigValidation(
            "telemetry_enabled must remain false".to_owned(),
        ));
    }
    if !(MIN_BATCH_SIZE..=MAX_BATCH_SIZE).contains(&config.batch_size) {
        return Err(CoreError::ConfigValidation(format!(
            "batch_size {} out of range {MIN_BATCH_SIZE}..={MAX_BATCH_SIZE}",
            config.batch_size
        )));
    }
    if !(MIN_MAX_WORKERS..=MAX_MAX_WORKERS).contains(&config.max_workers) {
        return Err(CoreError::ConfigValidation(format!(
            "max_workers {} out of range {MIN_MAX_WORKERS}..={MAX_MAX_WORKERS}",
            config.max_workers
        )));
    }
    if !(MIN_MAX_MEMORY_MB..=MAX_MAX_MEMORY_MB).contains(&config.max_memory_mb) {
        return Err(CoreError::ConfigValidation(format!(
            "max_memory_mb {} out of range {MIN_MAX_MEMORY_MB}..={MAX_MAX_MEMORY_MB}",
            config.max_memory_mb
        )));
    }
    if !(MIN_THUMBNAIL_QUALITY..=MAX_THUMBNAIL_QUALITY).contains(&config.thumbnail_quality) {
        return Err(CoreError::ConfigValidation(format!(
            "thumbnail_quality {} out of range {MIN_THUMBNAIL_QUALITY}..={MAX_THUMBNAIL_QUALITY}",
            config.thumbnail_quality
        )));
    }
    validate_ocr_languages(&config.toggles.ocr_languages)?;

    let mut seen_roots = HashSet::new();
    for root in &config.roots {
        let parsed = validate_root_syntax(root)?;
        if !seen_roots.insert(parsed) {
            return Err(CoreError::ConfigValidation(format!(
                "duplicate root path in config: '{root}'"
            )));
        }
    }
    Ok(())
}

fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(unix)]
fn sync_parent_dir(dir: &Path) {
    if let Ok(handle) = File::open(dir) {
        let _ = handle.sync_all();
    }
}

fn create_temp_file_path(target: &Path) -> Result<(PathBuf, File), io::Error> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let base_name = target
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| "config.json".into());

    for _ in 0..8 {
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp_name = format!(".{base_name}.tmp.{}.{seq}", std::process::id());
        let temp_path = parent.join(temp_name);
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&temp_path) {
            Ok(file) => return Ok((temp_path, file)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "failed to allocate unique temporary config file",
    ))
}

/// Validates and persists `config` atomically using a private sibling temp file + `fsync` + `rename`.
pub fn save_config_atomic(path: &Path, config: &AppConfig) -> Result<(), CoreError> {
    validate_config(config)?;
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_private_dir(parent)
        .map_err(|err| CoreError::ConfigIo(format!("create config dir: {err}")))?;

    let mut payload = serde_json::to_vec_pretty(config)
        .map_err(|err| CoreError::ConfigParse(format!("serialize config: {err}")))?;
    payload.push(b'\n');

    let (temp_path, mut temp_file) = create_temp_file_path(path)
        .map_err(|err| CoreError::ConfigIo(format!("create temp config file: {err}")))?;

    let write_res = (|| -> io::Result<()> {
        temp_file.write_all(&payload)?;
        temp_file.sync_all()?;
        Ok(())
    })();

    drop(temp_file);
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(CoreError::ConfigIo(format!(
            "write temp config file: {err}"
        )));
    }

    if let Err(err) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(CoreError::ConfigIo(format!("replace config file: {err}")));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        sync_parent_dir(parent);
    }

    Ok(())
}

/// Loads and validates [`AppConfig`] from `path`.
///
/// Returns [`AppConfig::default`] when the file does not yet exist. Corrupted JSON or
/// invalid values return an explicit error and **never** overwrite the existing file.
pub fn load_config(path: &Path) -> Result<AppConfig, CoreError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(AppConfig::default()),
        Err(err) => return Err(CoreError::ConfigIo(format!("read config file: {err}"))),
    };

    let config: AppConfig = serde_json::from_slice(&bytes)
        .map_err(|err| CoreError::ConfigParse(format!("parse config JSON: {err}")))?;
    validate_config(&config)?;
    Ok(config)
}

/// Thread-safe local configuration store backed by atomic JSON persistence.
///
/// Writes atomically to disk **before** updating in-memory state so I/O failures
/// never leave memory and disk out of sync.
#[derive(Debug)]
pub struct ConfigStore {
    path: PathBuf,
    current: Mutex<AppConfig>,
}

impl ConfigStore {
    /// Loads existing config from `path`, or initializes defaults when missing.
    pub fn load_or_default(path: impl Into<PathBuf>) -> Result<Self, CoreError> {
        let path = path.into();
        let config = load_config(&path)?;
        Ok(Self {
            path,
            current: Mutex::new(config),
        })
    }

    /// Returns the path backing this configuration store.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns a snapshot of the current validated configuration.
    #[must_use]
    pub fn get(&self) -> AppConfig {
        self.current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Applies a partial [`AppConfigPatch`], validates invariants, and persists atomically.
    pub fn update(&self, patch: &AppConfigPatch) -> Result<AppConfig, CoreError> {
        if patch.is_empty() {
            return Err(CoreError::ConfigValidation(
                "configuration patch contains no fields".to_owned(),
            ));
        }
        let mut guard = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        let next = patch.apply_to(&guard);
        validate_config(&next)?;
        save_config_atomic(&self.path, &next)?;
        *guard = next.clone();
        Ok(next)
    }

    /// Replaces configured library roots after verifying each directory exists and
    /// canonicalizing/deduplicating entries.
    pub fn set_roots(&self, raw_roots: &[String]) -> Result<ConfigUpdateOutcome, CoreError> {
        let normalized = validate_and_dedup_roots(raw_roots)?;
        let mut guard = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        let (added_roots, removed_roots) = root_diff(&guard.roots, &normalized);
        let mut next = guard.clone();
        next.roots = normalized;
        validate_config(&next)?;
        save_config_atomic(&self.path, &next)?;
        *guard = next.clone();
        Ok(ConfigUpdateOutcome {
            config: next,
            added_roots,
            removed_roots,
        })
    }

    /// Removes a library root by canonical or exact path string (never fragile index).
    pub fn remove_root(&self, root_path: &str) -> Result<ConfigUpdateOutcome, CoreError> {
        let target_canonical = fs::canonicalize(root_path).ok();
        let target_str = target_canonical
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| root_path.trim().to_owned());

        let mut guard = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next_roots = Vec::with_capacity(guard.roots.len());
        let mut removed_roots = Vec::new();
        for existing in &guard.roots {
            if *existing == root_path || *existing == target_str {
                removed_roots.push(existing.clone());
            } else {
                next_roots.push(existing.clone());
            }
        }
        if removed_roots.is_empty() {
            return Err(CoreError::InvalidRootPath(format!(
                "root path not configured: '{root_path}'"
            )));
        }

        let mut next = guard.clone();
        next.roots = next_roots;
        save_config_atomic(&self.path, &next)?;
        *guard = next.clone();
        Ok(ConfigUpdateOutcome {
            config: next,
            added_roots: Vec::new(),
            removed_roots,
        })
    }

    /// Resets **all** configuration fields (including `batch_size`, workers, memory,
    /// thumbnails, toggles, theme, and roots) to privacy-first defaults (fixes `D-11`).
    pub fn reset(&self) -> Result<ConfigUpdateOutcome, CoreError> {
        let defaults = AppConfig::default();
        let mut guard = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        let (added_roots, removed_roots) = root_diff(&guard.roots, &defaults.roots);
        save_config_atomic(&self.path, &defaults)?;
        *guard = defaults.clone();
        Ok(ConfigUpdateOutcome {
            config: defaults,
            added_roots,
            removed_roots,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ideal_goggles_domain::{ThemePreference, ThumbnailSize};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "ideal-goggles-cfg-test-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn segment_aware_root_containment_prevents_prefix_collision() {
        #[cfg(unix)]
        let (
            root_s,
            root_slash,
            child_s,
            sibling_s,
            shorter_s,
            trav_cand,
            trav_root,
            archive_s,
            archive_child,
            prefix20240,
        ) = (
            "/photos/2024",
            "/photos/2024/",
            "/photos/2024/summer/img.jpg",
            "/photos/2024_vacation/img.jpg",
            "/photos/202",
            "/photos/2024/../2023/a.jpg",
            "/photos/2024/..",
            "/archive",
            "/archive/a.png",
            "/photos/20240/a.png",
        );
        #[cfg(windows)]
        let (
            root_s,
            root_slash,
            child_s,
            sibling_s,
            shorter_s,
            trav_cand,
            trav_root,
            archive_s,
            archive_child,
            prefix20240,
        ) = (
            r"C:\photos\2024",
            r"C:\photos\2024\",
            r"C:\photos\2024\summer\img.jpg",
            r"C:\photos\2024_vacation\img.jpg",
            r"C:\photos\202",
            r"C:\photos\2024\..\2023\a.jpg",
            r"C:\photos\2024\..",
            r"C:\archive",
            r"C:\archive\a.png",
            r"C:\photos\20240\a.png",
        );

        let root = Path::new(root_s);
        assert!(path_is_within_root(Path::new(root_s), root));
        assert!(path_is_within_root(Path::new(root_slash), root));
        assert!(path_is_within_root(Path::new(child_s), root));
        assert!(!path_is_within_root(Path::new(sibling_s), root));
        assert!(!path_is_within_root(Path::new(shorter_s), root));
        assert!(!path_is_within_root(Path::new("photos/2024/a.jpg"), root));
        assert!(!path_is_within_root(
            Path::new(trav_cand),
            Path::new(trav_root)
        ));

        let roots = vec![root_s.to_owned(), archive_s.to_owned()];
        assert!(path_is_within_any_root(Path::new(archive_child), &roots));
        assert!(!path_is_within_any_root(Path::new(prefix20240), &roots));
    }

    #[test]
    fn validation_enforces_bounds_offline_invariants_and_ocr_codes() {
        let mut cfg = AppConfig::default();
        validate_config(&cfg).expect("defaults valid");

        cfg.offline_only = false;
        assert!(validate_config(&cfg).is_err());
        cfg.offline_only = true;

        cfg.telemetry_enabled = true;
        assert!(validate_config(&cfg).is_err());
        cfg.telemetry_enabled = false;

        cfg.batch_size = 0;
        assert!(validate_config(&cfg).is_err());
        cfg.batch_size = 501;
        assert!(validate_config(&cfg).is_err());
        cfg.batch_size = 32;

        cfg.thumbnail_quality = 49;
        assert!(validate_config(&cfg).is_err());
        cfg.thumbnail_quality = 101;
        assert!(validate_config(&cfg).is_err());
        cfg.thumbnail_quality = 85;

        cfg.toggles.ocr_languages = vec!["../bad".to_owned()];
        assert!(validate_config(&cfg).is_err());
        cfg.toggles.ocr_languages = vec!["eng".to_owned(), "eng".to_owned()];
        assert!(validate_config(&cfg).is_err());
        cfg.toggles.ocr_languages = vec!["eng".to_owned(), "jpn".to_owned()];
        validate_config(&cfg).expect("valid language list");

        cfg.roots = vec!["relative/photos".to_owned()];
        assert!(validate_config(&cfg).is_err());
        #[cfg(unix)]
        let traversal = "/photos/../secret";
        #[cfg(windows)]
        let traversal = r"C:\photos\..\secret";
        cfg.roots = vec![traversal.to_owned()];
        assert!(validate_config(&cfg).is_err());
    }

    #[test]
    fn config_store_persists_atomically_sets_private_mode_and_resets_batch_size() {
        let temp = TempDir::new("store");
        let cfg_dir = temp.0.join("cfg");
        let cfg_path = cfg_dir.join(DEFAULT_CONFIG_FILE_NAME);
        let root_a = temp.0.join("photos_2024");
        let root_b = temp.0.join("photos_2024_vacation");
        fs::create_dir_all(&root_a).expect("mkdir root_a");
        fs::create_dir_all(&root_b).expect("mkdir root_b");
        let not_dir = temp.0.join("file.txt");
        fs::write(&not_dir, b"x").expect("write file");

        let store = ConfigStore::load_or_default(&cfg_path).expect("load missing -> default");
        assert_eq!(store.get(), AppConfig::default());

        // Reject non-directory root.
        assert!(store
            .set_roots(&[not_dir.to_string_lossy().into_owned()])
            .is_err());

        // Dedup duplicate roots and canonicalize.
        let outcome = store
            .set_roots(&[
                root_a.to_string_lossy().into_owned(),
                root_b.to_string_lossy().into_owned(),
                root_a.to_string_lossy().into_owned(),
            ])
            .expect("set valid roots");
        assert_eq!(outcome.config.roots.len(), 2);
        assert_eq!(outcome.added_roots.len(), 2);
        assert!(outcome.removed_roots.is_empty());

        // Reject empty patch.
        assert!(store.update(&AppConfigPatch::default()).is_err());

        let updated = store
            .update(&AppConfigPatch {
                batch_size: Some(128),
                thumbnail_size: Some(ThumbnailSize::Large),
                thumbnail_quality: Some(92),
                ocr_enabled: Some(true),
                theme: Some(ThemePreference::Dark),
                ..AppConfigPatch::default()
            })
            .expect("update config");
        assert_eq!(updated.batch_size, 128);
        assert_eq!(updated.thumbnail_size, ThumbnailSize::Large);
        assert_eq!(updated.thumbnail_quality, 92);
        assert!(updated.toggles.ocr_enabled);
        assert_eq!(updated.theme, ThemePreference::Dark);

        // Reload from disk and verify no leftover temp files.
        let reloaded = ConfigStore::load_or_default(&cfg_path).expect("reload config");
        assert_eq!(reloaded.get(), updated);
        let entries: Vec<_> = fs::read_dir(&cfg_dir)
            .expect("readdir cfg_dir")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec![DEFAULT_CONFIG_FILE_NAME]);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = fs::metadata(&cfg_path)
                .expect("stat cfg")
                .permissions()
                .mode()
                & 0o777;
            let dir_mode = fs::metadata(&cfg_dir)
                .expect("stat cfg_dir")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(file_mode, 0o600);
            assert_eq!(dir_mode, 0o700);
        }

        // Removing root_a must NOT touch root_b (segment-aware).
        let removed = reloaded
            .remove_root(&root_a.to_string_lossy())
            .expect("remove root_a");
        assert_eq!(removed.removed_roots.len(), 1);
        assert_eq!(removed.config.roots.len(), 1);
        assert!(removed.config.roots[0].ends_with("photos_2024_vacation"));

        // Reset restores EVERY field including batch_size (fixing legacy D-11).
        let reset = reloaded.reset().expect("reset config");
        assert_eq!(reset.config, AppConfig::default());
        assert_eq!(reset.config.batch_size, 32);
        assert_eq!(reset.removed_roots.len(), 1);
    }

    #[test]
    fn corrupt_config_returns_error_without_overwriting_and_offline_root_loads() {
        let temp = TempDir::new("corrupt");
        let cfg_path = temp.0.join("config.json");
        fs::write(&cfg_path, b"{ not valid json").expect("write corrupt");

        let err = load_config(&cfg_path).expect_err("corrupt JSON must fail");
        assert!(matches!(err, CoreError::ConfigParse(_)));
        assert_eq!(
            fs::read_to_string(&cfg_path).expect("read untouched"),
            "{ not valid json"
        );

        // Temporarily disconnected absolute root remains loadable.
        #[cfg(unix)]
        let offline_root = "/nonexistent-disconnected-drive/photos";
        #[cfg(windows)]
        let offline_root = r"Z:\nonexistent-disconnected-drive\photos";

        let offline_cfg = AppConfig {
            roots: vec![offline_root.to_owned()],
            ..AppConfig::default()
        };
        save_config_atomic(&cfg_path, &offline_cfg).expect("save offline root");
        let loaded = load_config(&cfg_path).expect("load offline root");
        assert_eq!(loaded.roots, offline_cfg.roots);
    }

    #[test]
    fn storage_layout_derives_consistent_thumbnails_path() {
        let layout = resolve_storage_layout("/cfg", "/data", "/cache", "/logs", "/models");
        assert_eq!(layout.config_file, PathBuf::from("/cfg/config.json"));
        assert_eq!(layout.database_file, PathBuf::from("/data/photos.db"));
        assert_eq!(layout.thumbnails_dir, PathBuf::from("/cache/thumbs"));
        assert_eq!(layout.logs_dir, PathBuf::from("/logs"));
        assert_eq!(layout.models_dir, PathBuf::from("/models"));
    }
}
