//! Typed, WASM-compatible configuration models and privacy invariants for Ideal Goggles.
//!
//! Reconciles legacy divergences between `backend/src/core/config.py` and
//! `backend/src/api/config.py` (defaulting opt-in `face_search_enabled` to `false`,
//! standardizing `batch_size` to `32`, typing `thumbnail_size`, retaining OCR fields,
//! and enforcing offline-only / zero-telemetry invariants).

use crate::ThemePreference;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Current configuration schema version for forward-compatible JSON persistence.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Minimum allowed processing batch size.
pub const MIN_BATCH_SIZE: u32 = 1;

/// Maximum allowed processing batch size.
pub const MAX_BATCH_SIZE: u32 = 500;

/// Default processing batch size (matches legacy `core/config.py`).
pub const DEFAULT_BATCH_SIZE: u32 = 32;

/// Minimum allowed bounded worker concurrency.
pub const MIN_MAX_WORKERS: u32 = 1;

/// Maximum allowed bounded worker concurrency.
pub const MAX_MAX_WORKERS: u32 = 64;

/// Default bounded worker concurrency.
pub const DEFAULT_MAX_WORKERS: u32 = 4;

/// Minimum allowed memory ceiling in MiB.
pub const MIN_MAX_MEMORY_MB: u32 = 128;

/// Maximum allowed memory ceiling in MiB.
pub const MAX_MAX_MEMORY_MB: u32 = 16_384;

/// Default memory ceiling in MiB.
pub const DEFAULT_MAX_MEMORY_MB: u32 = 512;

/// Minimum allowed thumbnail JPEG/WebP quality.
pub const MIN_THUMBNAIL_QUALITY: u8 = 50;

/// Maximum allowed thumbnail JPEG/WebP quality.
pub const MAX_THUMBNAIL_QUALITY: u8 = 100;

/// Default thumbnail compression quality.
pub const DEFAULT_THUMBNAIL_QUALITY: u8 = 85;

/// Default index format version.
pub const DEFAULT_INDEX_VERSION: u32 = 1;

/// Maximum number of OCR language codes accepted in configuration.
pub const MAX_OCR_LANGUAGES: usize = 16;

/// Typed thumbnail size preset replacing untyped legacy strings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThumbnailSize {
    /// Compact grid thumbnail (`192 px` longest edge).
    Small,
    /// Balanced default thumbnail (`384 px` longest edge).
    #[default]
    Medium,
    /// High-detail preview thumbnail (`768 px` longest edge).
    Large,
}

impl ThumbnailSize {
    /// Longest-edge pixel dimension used by the thumbnail pipeline (M3.5).
    #[must_use]
    pub const fn max_edge_px(self) -> u32 {
        match self {
            Self::Small => 192,
            Self::Medium => 384,
            Self::Large => 768,
        }
    }

    /// Stable lowercase identifier suitable for cache keys and SQLite storage.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    /// Parses a stored lowercase thumbnail size preset identifier.
    #[must_use]
    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "large" => Some(Self::Large),
            _ => None,
        }
    }
}

/// User-controlled feature toggles with privacy-first defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeatureToggles {
    /// Enable offline natural-language semantic search when a local model pack is installed.
    pub semantic_search_enabled: bool,
    /// Enable offline OCR extraction (deferred engine lands in M3.8; preserved instead of dropped).
    pub ocr_enabled: bool,
    /// Offline OCR language codes (e.g. `["eng"]`).
    pub ocr_languages: Vec<String>,
    /// Opt-in face detection/search (defaults `false`; requires explicit consent record in M4.8).
    pub face_search_enabled: bool,
    /// Explicit developer diagnostics toggle (replaces hardcoded `'1996'` passcode `D-18`).
    pub developer_mode: bool,
    /// Enable filesystem watcher monitoring for configured library roots (M3.2).
    pub watch_folders: bool,
}

impl Default for FeatureToggles {
    fn default() -> Self {
        Self {
            semantic_search_enabled: true,
            ocr_enabled: false,
            ocr_languages: vec!["eng".to_owned()],
            face_search_enabled: false,
            developer_mode: false,
            watch_folders: true,
        }
    }
}

/// Authoritative local application configuration persisted atomically as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Version of this config JSON schema.
    pub schema_version: u32,
    /// Canonical absolute paths of user-selected photo library roots.
    pub roots: Vec<String>,
    /// Feature toggles with privacy-first defaults.
    pub toggles: FeatureToggles,
    /// Light/dark/system theme preference.
    pub theme: ThemePreference,
    /// Batch size for indexing/embedding tasks (`1..=500`).
    pub batch_size: u32,
    /// Bounded worker thread/task count (`1..=64`).
    pub max_workers: u32,
    /// Soft memory ceiling target in MiB (`128..=16_384`).
    pub max_memory_mb: u32,
    /// Thumbnail preset controlling size-keyed cache generation.
    pub thumbnail_size: ThumbnailSize,
    /// Thumbnail encoder quality (`50..=100`).
    pub thumbnail_quality: u8,
    /// Index schema version marker used for incremental re-indexing.
    pub index_version: u32,
    /// Enforced invariant: Ideal Goggles runs strictly offline (`true`).
    pub offline_only: bool,
    /// Enforced invariant: telemetry and analytics are disabled (`false`).
    pub telemetry_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            roots: Vec::new(),
            toggles: FeatureToggles::default(),
            theme: ThemePreference::System,
            batch_size: DEFAULT_BATCH_SIZE,
            max_workers: DEFAULT_MAX_WORKERS,
            max_memory_mb: DEFAULT_MAX_MEMORY_MB,
            thumbnail_size: ThumbnailSize::Medium,
            thumbnail_quality: DEFAULT_THUMBNAIL_QUALITY,
            index_version: DEFAULT_INDEX_VERSION,
            offline_only: true,
            telemetry_enabled: false,
        }
    }
}

/// Partial update payload applied atomically to [`AppConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfigPatch {
    /// Optional update to `toggles.semantic_search_enabled`.
    pub semantic_search_enabled: Option<bool>,
    /// Optional update to `toggles.ocr_enabled`.
    pub ocr_enabled: Option<bool>,
    /// Optional replacement of `toggles.ocr_languages`.
    pub ocr_languages: Option<Vec<String>>,
    /// Optional update to `toggles.face_search_enabled`.
    pub face_search_enabled: Option<bool>,
    /// Optional update to `toggles.developer_mode`.
    pub developer_mode: Option<bool>,
    /// Optional update to `toggles.watch_folders`.
    pub watch_folders: Option<bool>,
    /// Optional theme preference update.
    pub theme: Option<ThemePreference>,
    /// Optional batch size update (`1..=500`).
    pub batch_size: Option<u32>,
    /// Optional max worker count update (`1..=64`).
    pub max_workers: Option<u32>,
    /// Optional soft memory ceiling update (`128..=16_384`).
    pub max_memory_mb: Option<u32>,
    /// Optional thumbnail size preset update.
    pub thumbnail_size: Option<ThumbnailSize>,
    /// Optional thumbnail compression quality update (`50..=100`).
    pub thumbnail_quality: Option<u8>,
}

impl AppConfigPatch {
    /// Returns `true` if no fields were provided in this patch.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.semantic_search_enabled.is_none()
            && self.ocr_enabled.is_none()
            && self.ocr_languages.is_none()
            && self.face_search_enabled.is_none()
            && self.developer_mode.is_none()
            && self.watch_folders.is_none()
            && self.theme.is_none()
            && self.batch_size.is_none()
            && self.max_workers.is_none()
            && self.max_memory_mb.is_none()
            && self.thumbnail_size.is_none()
            && self.thumbnail_quality.is_none()
    }

    /// Applies present fields onto a cloned [`AppConfig`] without mutating the original.
    #[must_use]
    pub fn apply_to(&self, current: &AppConfig) -> AppConfig {
        let mut next = current.clone();
        if let Some(val) = self.semantic_search_enabled {
            next.toggles.semantic_search_enabled = val;
        }
        if let Some(val) = self.ocr_enabled {
            next.toggles.ocr_enabled = val;
        }
        if let Some(langs) = &self.ocr_languages {
            next.toggles.ocr_languages = langs.clone();
        }
        if let Some(val) = self.face_search_enabled {
            next.toggles.face_search_enabled = val;
        }
        if let Some(val) = self.developer_mode {
            next.toggles.developer_mode = val;
        }
        if let Some(val) = self.watch_folders {
            next.toggles.watch_folders = val;
        }
        if let Some(val) = self.theme {
            next.theme = val;
        }
        if let Some(val) = self.batch_size {
            next.batch_size = val;
        }
        if let Some(val) = self.max_workers {
            next.max_workers = val;
        }
        if let Some(val) = self.max_memory_mb {
            next.max_memory_mb = val;
        }
        if let Some(val) = self.thumbnail_size {
            next.thumbnail_size = val;
        }
        if let Some(val) = self.thumbnail_quality {
            next.thumbnail_quality = val;
        }
        next
    }
}

/// Result returned when root folders change or configuration resets, enabling
/// transactional DB pruning of removed roots in later slices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigUpdateOutcome {
    /// Persisted updated configuration.
    pub config: AppConfig,
    /// Canonical roots added compared to the prior configuration.
    pub added_roots: Vec<String>,
    /// Canonical roots removed compared to the prior configuration.
    pub removed_roots: Vec<String>,
}

/// Single compile-time-checked local directory layout (eliminates legacy `THUMBNAIL_DIR` typo `D-08`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageLayout {
    /// Atomic JSON configuration file path (`<config_dir>/config.json`).
    pub config_file: PathBuf,
    /// Primary SQLite database file path (`<data_dir>/photos.db`).
    pub database_file: PathBuf,
    /// Root cache directory.
    pub cache_dir: PathBuf,
    /// Size-keyed thumbnail cache directory (`<cache_dir>/thumbs`).
    pub thumbnails_dir: PathBuf,
    /// Rotating structured logs directory.
    pub logs_dir: PathBuf,
    /// Read-only or user-installed local ML models directory.
    pub models_dir: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_enforce_privacy_first_invariants_and_reconciled_values() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        assert!(cfg.roots.is_empty());
        assert!(!cfg.toggles.face_search_enabled);
        assert!(cfg.toggles.semantic_search_enabled);
        assert!(!cfg.toggles.ocr_enabled);
        assert_eq!(cfg.toggles.ocr_languages, vec!["eng"]);
        assert!(!cfg.toggles.developer_mode);
        assert_eq!(cfg.batch_size, 32);
        assert_eq!(cfg.thumbnail_size, ThumbnailSize::Medium);
        assert_eq!(cfg.thumbnail_size.max_edge_px(), 384);
        assert_eq!(cfg.thumbnail_quality, 85);
        assert!(cfg.offline_only);
        assert!(!cfg.telemetry_enabled);
    }

    #[test]
    fn patch_updates_only_supplied_fields_and_roundtrips_json() {
        let base = AppConfig::default();
        let empty = AppConfigPatch::default();
        assert!(empty.is_empty());
        assert_eq!(empty.apply_to(&base), base);

        let patch = AppConfigPatch {
            ocr_enabled: Some(true),
            ocr_languages: Some(vec!["eng".to_owned(), "deu".to_owned()]),
            batch_size: Some(64),
            thumbnail_size: Some(ThumbnailSize::Large),
            ..AppConfigPatch::default()
        };
        assert!(!patch.is_empty());
        let updated = patch.apply_to(&base);
        assert!(updated.toggles.ocr_enabled);
        assert_eq!(updated.toggles.ocr_languages, vec!["eng", "deu"]);
        assert_eq!(updated.batch_size, 64);
        assert_eq!(updated.thumbnail_size, ThumbnailSize::Large);
        assert!(!updated.toggles.face_search_enabled);

        let json = serde_json::to_string(&updated).expect("serialize AppConfig");
        let decoded: AppConfig = serde_json::from_str(&json).expect("deserialize AppConfig");
        assert_eq!(updated, decoded);
    }
}
