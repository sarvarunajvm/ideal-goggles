//! Shared, WASM-compatible domain contracts for Ideal Goggles.
//!
//! No I/O, network access, or platform-specific dependencies belong in this crate.

use serde::{Deserialize, Serialize};

/// Minimum supported Rust version shared with remote build sandboxes (e.g. Instabox).
pub const MIN_RUST_VERSION: &str = "1.99.0";

/// Supported image file extensions carried forward from the baseline audit.
pub const SUPPORTED_IMAGE_EXTENSIONS: &[&str] =
    &["jpg", "jpeg", "png", "tiff", "tif", "webp", "heic", "heif"];

/// Upper bound for search result limits enforced uniformly across UI and backend.
pub const MAX_SEARCH_TOP_K: u32 = 200;

/// Migration state reported honestly by each native Rust service crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityState {
    /// Native Rust implementation is active and verified.
    Ready,
    /// Crate scaffold exists; implementation is scheduled in a later slice.
    NotYetMigrated,
}

/// Summary status for a single subsystem displayed on the launch screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubsystemStatus {
    /// Short human-readable subsystem identifier.
    pub name: String,
    /// Current native migration state.
    pub state: CapabilityState,
    /// Roadmap slice where implementation is scheduled.
    pub target_slice: String,
}

/// Typed application identity and offline-policy readout returned by the desktop shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    /// Application display name.
    pub name: String,
    /// Semantic version synchronized with the workspace manifest.
    pub version: String,
    /// Operating system reported by the desktop runtime.
    pub platform: String,
    /// Always `true`; Ideal Goggles operates offline without required cloud services.
    pub offline_only: bool,
    /// Always `false`; telemetry and analytics are prohibited.
    pub telemetry_enabled: bool,
    /// Current migration milestone indicator.
    pub milestone: String,
    /// Honest status list of native Rust subsystem crates.
    pub subsystems: Vec<SubsystemStatus>,
}

/// User color-scheme preference persisted locally and reflected into `<meta name="color-scheme">`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    /// Follow the operating system preference (no stored override).
    #[default]
    System,
    /// Pin the warm off-white light theme regardless of OS preference.
    Light,
    /// Pin the near-black dark theme regardless of OS preference.
    Dark,
}

impl ThemePreference {
    /// Exact `content` attribute value written to `<meta name="color-scheme">`.
    #[must_use]
    pub const fn meta_content(self) -> &'static str {
        match self {
            Self::System => "light dark",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Value stored in `localStorage`; returns `None` for `System` so the key is removed.
    #[must_use]
    pub const fn storage_value(self) -> Option<&'static str> {
        match self {
            Self::System => None,
            Self::Light => Some("light"),
            Self::Dark => Some("dark"),
        }
    }

    /// Parses a stored override value, falling back to [`Self::System`] for unknown values.
    #[must_use]
    pub fn from_storage(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::System,
        }
    }
}

/// Top-level client-side routes for the Ideal Goggles desktop shell.
///
/// Uses hash fragments (`#/path`) so routing remains independent of the
/// underlying Tauri asset protocol (fixing legacy `file://` navigation defect `D-16`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppRoute {
    /// Primary photo search workspace (`#/` and `#/search`).
    #[default]
    Search,
    /// People enrollment, grouping, and face-search management (`#/people`).
    People,
    /// Library statistics and native subsystem readiness (`#/stats`).
    Stats,
    /// Theme, library roots, privacy, and app preferences (`#/settings`).
    Settings,
    /// Developer-only native dependency/model status view (`#/dependencies`).
    Dependencies,
    /// Developer-only structured log viewer (`#/logs`).
    Logs,
}

impl AppRoute {
    /// Primary routes shown regardless of developer mode.
    pub const PRIMARY: &[Self] = &[Self::Search, Self::People, Self::Stats, Self::Settings];

    /// All routes including developer-mode diagnostics views.
    pub const ALL: &[Self] = &[
        Self::Search,
        Self::People,
        Self::Stats,
        Self::Settings,
        Self::Dependencies,
        Self::Logs,
    ];

    /// Returns the hash href used by semantic navigation links.
    #[must_use]
    pub const fn hash(self) -> &'static str {
        match self {
            Self::Search => "#/",
            Self::People => "#/people",
            Self::Stats => "#/stats",
            Self::Settings => "#/settings",
            Self::Dependencies => "#/dependencies",
            Self::Logs => "#/logs",
        }
    }

    /// Short human-readable navigation label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Search => "Search",
            Self::People => "People",
            Self::Stats => "Stats",
            Self::Settings => "Settings",
            Self::Dependencies => "Deps",
            Self::Logs => "Logs",
        }
    }

    /// Returns `true` for routes hidden unless developer mode is explicitly enabled.
    #[must_use]
    pub const fn is_dev_only(self) -> bool {
        matches!(self, Self::Dependencies | Self::Logs)
    }

    /// Roadmap slice scheduled to deliver this route's full feature implementation.
    #[must_use]
    pub const fn target_slice(self) -> &'static str {
        match self {
            Self::Search => "M5.3",
            Self::People => "M5.8",
            Self::Stats => "M5.9",
            Self::Settings => "M5.10",
            Self::Dependencies => "M5.10",
            Self::Logs => "M1.6 / M5.10",
        }
    }

    /// Returns the routes visible for the given developer-mode flag.
    #[must_use]
    pub const fn visible_routes(dev_mode: bool) -> &'static [Self] {
        if dev_mode {
            Self::ALL
        } else {
            Self::PRIMARY
        }
    }

    /// Parses a browser `location.hash` value, ignoring query parameters and trailing slashes.
    ///
    /// Both `#/` and `#/search` (including `#/search?face=...`) resolve to [`Self::Search`].
    /// Unknown fragments safely fall back to [`Self::Search`].
    #[must_use]
    pub fn parse_hash(raw: &str) -> Self {
        let stripped = raw.trim().trim_start_matches('#');
        let path = stripped.split('?').next().unwrap_or("");
        let normalized = path.trim_matches('/').to_ascii_lowercase();
        match normalized.as_str() {
            "" | "search" => Self::Search,
            "people" => Self::People,
            "stats" => Self::Stats,
            "settings" => Self::Settings,
            "dependencies" => Self::Dependencies,
            "logs" => Self::Logs,
            _ => Self::Search,
        }
    }
}

/// Returns `true` if the provided extension (with or without leading dot) is supported.
#[must_use]
pub fn is_supported_image_extension(ext: &str) -> bool {
    let normalized = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_IMAGE_EXTENSIONS
        .iter()
        .any(|candidate| *candidate == normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_extensions_case_insensitively() {
        assert!(is_supported_image_extension(".JPG"));
        assert!(is_supported_image_extension("heic"));
        assert!(is_supported_image_extension("  WebP "));
        assert!(!is_supported_image_extension("exe"));
        assert!(!is_supported_image_extension(""));
    }

    #[test]
    fn theme_preference_maps_meta_and_storage_values() {
        assert_eq!(ThemePreference::default(), ThemePreference::System);
        assert_eq!(ThemePreference::System.meta_content(), "light dark");
        assert_eq!(ThemePreference::Light.meta_content(), "light");
        assert_eq!(ThemePreference::Dark.meta_content(), "dark");

        assert_eq!(ThemePreference::System.storage_value(), None);
        assert_eq!(ThemePreference::Light.storage_value(), Some("light"));
        assert_eq!(ThemePreference::Dark.storage_value(), Some("dark"));

        assert_eq!(ThemePreference::from_storage(None), ThemePreference::System);
        assert_eq!(
            ThemePreference::from_storage(Some("light")),
            ThemePreference::Light
        );
        assert_eq!(
            ThemePreference::from_storage(Some(" dark ")),
            ThemePreference::Dark
        );
        assert_eq!(
            ThemePreference::from_storage(Some("invalid")),
            ThemePreference::System
        );

        let json = serde_json::to_string(&ThemePreference::Dark).expect("serialize theme");
        assert_eq!(json, "\"dark\"");
        let decoded: ThemePreference = serde_json::from_str(&json).expect("deserialize theme");
        assert_eq!(decoded, ThemePreference::Dark);
    }

    #[test]
    fn app_route_parses_hashes_and_filters_dev_routes() {
        assert_eq!(AppRoute::default(), AppRoute::Search);
        assert_eq!(AppRoute::parse_hash(""), AppRoute::Search);
        assert_eq!(AppRoute::parse_hash("#/"), AppRoute::Search);
        assert_eq!(AppRoute::parse_hash("#/search"), AppRoute::Search);
        assert_eq!(AppRoute::parse_hash("#/search?face=42"), AppRoute::Search);
        assert_eq!(AppRoute::parse_hash("#/people/"), AppRoute::People);
        assert_eq!(AppRoute::parse_hash("#/STATS"), AppRoute::Stats);
        assert_eq!(AppRoute::parse_hash("#/settings"), AppRoute::Settings);
        assert_eq!(
            AppRoute::parse_hash("#/dependencies"),
            AppRoute::Dependencies
        );
        assert_eq!(AppRoute::parse_hash("#/logs"), AppRoute::Logs);
        assert_eq!(AppRoute::parse_hash("#/unknown"), AppRoute::Search);

        assert_eq!(AppRoute::visible_routes(false).len(), 4);
        assert_eq!(AppRoute::visible_routes(true).len(), 6);
        assert!(!AppRoute::Search.is_dev_only());
        assert!(AppRoute::Dependencies.is_dev_only());
        assert!(AppRoute::Logs.is_dev_only());
    }

    #[test]
    fn app_info_roundtrips_via_serde() {
        let info = AppInfo {
            name: "Ideal Goggles".to_owned(),
            version: "1.1.26".to_owned(),
            platform: "linux".to_owned(),
            offline_only: true,
            telemetry_enabled: false,
            milestone: "M1.2".to_owned(),
            subsystems: vec![SubsystemStatus {
                name: "desktop-shell".to_owned(),
                state: CapabilityState::Ready,
                target_slice: "M1.2".to_owned(),
            }],
        };

        let json = serde_json::to_string(&info).expect("serialize AppInfo");
        let decoded: AppInfo = serde_json::from_str(&json).expect("deserialize AppInfo");
        assert_eq!(info, decoded);
    }
}
