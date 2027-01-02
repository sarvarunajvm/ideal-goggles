//! WASM-compatible models for importing legacy Ideal Goggles configuration and
//! Zustand `onboarding-storage` state.

use crate::config::AppConfig;
use serde::{Deserialize, Serialize};

/// Legacy browser `localStorage['onboarding-storage']` Zustand persist v1 state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LegacyOnboardingState {
    /// Whether the user completed onboarding.
    pub completed: bool,
    /// Zero-based wizard step index.
    pub current_step: u32,
    /// Folder paths picked during legacy onboarding.
    pub selected_folders: Vec<String>,
    /// Whether indexing had been triggered.
    pub indexing_started: bool,
    /// Whether the user opted to skip onboarding.
    pub skip_onboarding: bool,
}

/// Outcome of parsing and validating legacy `onboarding-storage` JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyOnboardingImportResult {
    /// Parsed onboarding flags (with `selected_folders` normalized to accepted roots).
    pub state: LegacyOnboardingState,
    /// Valid, deduplicated absolute folder paths suitable for migration.
    pub accepted_roots: Vec<String>,
    /// Invalid paths rejected during validation (relative, `..` traversal, or NUL).
    pub rejected_roots: Vec<String>,
    /// Human-readable import notes and warnings.
    pub warnings: Vec<String>,
}

/// Outcome of importing legacy SQLite `settings` rows into [`AppConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyConfigImportResult {
    /// Resulting validated configuration enforcing offline-only / zero-telemetry invariants.
    pub config: AppConfig,
    /// Legacy setting keys successfully imported.
    pub imported_keys: Vec<String>,
    /// `true` when legacy `face_search_enabled=true` was deliberately held at `false`.
    pub skipped_face_enable: bool,
    /// Invalid legacy root entries excluded from [`AppConfig::roots`].
    pub quarantined_roots: Vec<String>,
    /// Human-readable import notes and warnings.
    pub warnings: Vec<String>,
}
