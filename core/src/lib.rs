//! Core runtime services, typed errors, offline invariants, configuration store, and logging setup.

pub mod config;
pub mod legacy_import;
pub mod logging;

pub use config::{
    load_config, normalize_root_path, path_is_within_any_root, path_is_within_root,
    resolve_storage_layout, root_diff, save_config_atomic, validate_and_dedup_roots,
    validate_config, validate_root_syntax, ConfigStore, DEFAULT_CONFIG_FILE_NAME,
};
use ideal_goggles_domain::{AppInfo, CapabilityState, SubsystemStatus};
pub use legacy_import::{
    import_legacy_settings_entries, merge_legacy_onboarding_into_config,
    parse_legacy_onboarding_json, MAX_LEGACY_ONBOARDING_VERSION,
};
pub use logging::{
    init_file_logging, record_frontend_error, record_frontend_error_limited,
    FrontendErrorRateLimiter, LogConfig, LogHandle, RotatingFileWriter, SharedRotatingWriter,
};
use thiserror::Error;
use tracing_subscriber::EnvFilter;

/// Top-level error enum for core bootstrap and configuration operations.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Failed to initialize the global tracing subscriber.
    #[error("logging initialization failed: {0}")]
    LoggingInit(String),
    /// Invalid rotating log configuration (e.g. path traversal or zero limit).
    #[error("invalid logging configuration: {0}")]
    LoggingConfig(String),
    /// Filesystem failure while creating or opening local log files.
    #[error("logging filesystem error: {0}")]
    LoggingIo(String),
    /// Invalid configuration field value or violated offline/privacy invariant.
    #[error("invalid configuration: {0}")]
    ConfigValidation(String),
    /// JSON serialization or parse failure on local configuration file.
    #[error("configuration format error: {0}")]
    ConfigParse(String),
    /// Filesystem error during atomic configuration load or save.
    #[error("configuration I/O error: {0}")]
    ConfigIo(String),
    /// Invalid, missing, relative, or non-directory library root path.
    #[error("invalid library root path: {0}")]
    InvalidRootPath(String),
}

/// Initializes structured logging once per process using `RUST_LOG` when present.
///
/// Repeated calls are safe no-ops once a subscriber is registered.
pub fn init_logging(default_filter: &str) -> Result<(), CoreError> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));

    match tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .try_init()
    {
        Ok(()) => Ok(()),
        Err(err) => {
            let msg = err.to_string();
            if msg.contains("global default trace dispatcher has already been set") {
                Ok(())
            } else {
                Err(CoreError::LoggingInit(msg))
            }
        }
    }
}

/// Builds the typed [`AppInfo`] payload with enforced offline-only invariants.
#[must_use]
pub fn build_app_info(platform: &str) -> AppInfo {
    AppInfo {
        name: "Ideal Goggles".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        platform: platform.to_owned(),
        offline_only: true,
        telemetry_enabled: false,
        milestone: "M2.6 — Data & Migration Gate".to_owned(),
        subsystems: vec![
            SubsystemStatus {
                name: "desktop-shell".to_owned(),
                state: CapabilityState::Ready,
                target_slice: "M1.2".to_owned(),
            },
            SubsystemStatus {
                name: "database".to_owned(),
                state: CapabilityState::Ready,
                target_slice: "M2.6".to_owned(),
            },
            SubsystemStatus {
                name: "indexing".to_owned(),
                state: CapabilityState::NotYetMigrated,
                target_slice: "M3.1".to_owned(),
            },
            SubsystemStatus {
                name: "media".to_owned(),
                state: CapabilityState::NotYetMigrated,
                target_slice: "M3.4".to_owned(),
            },
            SubsystemStatus {
                name: "ocr".to_owned(),
                state: CapabilityState::NotYetMigrated,
                target_slice: "M3.8".to_owned(),
            },
            SubsystemStatus {
                name: "search".to_owned(),
                state: CapabilityState::NotYetMigrated,
                target_slice: "M4.1".to_owned(),
            },
            SubsystemStatus {
                name: "face".to_owned(),
                state: CapabilityState::NotYetMigrated,
                target_slice: "M4.7".to_owned(),
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_enforces_offline_privacy_invariants() {
        let info = build_app_info("linux");
        assert!(info.offline_only);
        assert!(!info.telemetry_enabled);
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.platform, "linux");
        assert!(info
            .subsystems
            .iter()
            .any(|s| s.name == "desktop-shell" && s.state == CapabilityState::Ready));
        assert!(info
            .subsystems
            .iter()
            .any(|s| s.name == "database" && s.state == CapabilityState::Ready));
        assert!(info
            .subsystems
            .iter()
            .filter(|s| s.name != "desktop-shell" && s.name != "database")
            .all(|s| s.state == CapabilityState::NotYetMigrated));
    }
}
