//! Typed Tauri IPC command handlers for the Ideal Goggles desktop shell.

use ideal_goggles_core::{
    build_app_info, record_frontend_error_limited, ConfigStore, FrontendErrorRateLimiter,
};
use ideal_goggles_domain::{
    AppConfig, AppConfigPatch, AppInfo, ConfigUpdateOutcome, FrontendErrorReport,
};

/// Managed configuration store state preserving explicit load errors without overwriting files.
pub struct ManagedConfig(Result<ConfigStore, String>);

impl ManagedConfig {
    /// Wraps a successfully loaded [`ConfigStore`].
    #[must_use]
    pub const fn ready(store: ConfigStore) -> Self {
        Self(Ok(store))
    }

    /// Wraps a startup load failure so callers receive an honest error instead of silent reset.
    #[must_use]
    pub const fn unavailable(reason: String) -> Self {
        Self(Err(reason))
    }

    fn store(&self) -> Result<&ConfigStore, String> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

/// Returns application identity, offline-policy flags, and crate readiness state.
#[tauri::command]
pub fn get_app_info() -> AppInfo {
    build_app_info(std::env::consts::OS)
}

/// Records a sanitized frontend error or diagnostic event in the rotating local log.
///
/// Replaces legacy HTTP `POST /api/logs` (`D-16`) and neutralizes control/ANSI log injection
/// (`D-14`). Callers must never attach photo paths or biometric/user data.
#[tauri::command]
pub fn report_frontend_error(
    report: FrontendErrorReport,
    limiter: tauri::State<'_, FrontendErrorRateLimiter>,
) -> Result<(), String> {
    let _ = record_frontend_error_limited(&report, &limiter);
    Ok(())
}

/// Returns the current validated local [`AppConfig`].
#[tauri::command]
pub fn get_config(config: tauri::State<'_, ManagedConfig>) -> Result<AppConfig, String> {
    Ok(config.store()?.get())
}

/// Applies a partial [`AppConfigPatch`], validates bounds/invariants, and saves atomically.
#[tauri::command]
pub fn update_config(
    patch: AppConfigPatch,
    config: tauri::State<'_, ManagedConfig>,
) -> Result<AppConfig, String> {
    config
        .store()?
        .update(&patch)
        .map_err(|err| err.to_string())
}

/// Replaces configured library root folders after directory verification and canonicalization.
#[tauri::command]
pub fn set_library_roots(
    roots: Vec<String>,
    config: tauri::State<'_, ManagedConfig>,
) -> Result<ConfigUpdateOutcome, String> {
    config
        .store()?
        .set_roots(&roots)
        .map_err(|err| err.to_string())
}

/// Removes a single configured library root by canonical or exact path string.
#[tauri::command]
pub fn remove_library_root(
    root_path: String,
    config: tauri::State<'_, ManagedConfig>,
) -> Result<ConfigUpdateOutcome, String> {
    config
        .store()?
        .remove_root(&root_path)
        .map_err(|err| err.to_string())
}

/// Resets every configuration field (including `batch_size`, fixing legacy `D-11`) to defaults.
#[tauri::command]
pub fn reset_config(
    config: tauri::State<'_, ManagedConfig>,
) -> Result<ConfigUpdateOutcome, String> {
    config.store()?.reset().map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ideal_goggles_domain::LogLevel;
    use std::time::Duration;

    #[test]
    fn get_app_info_returns_offline_non_telemetry_payload() {
        let info = get_app_info();
        assert_eq!(info.name, "Ideal Goggles");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(info.offline_only);
        assert!(!info.telemetry_enabled);
        assert_eq!(info.platform, std::env::consts::OS);
    }

    #[test]
    fn report_helper_sanitizes_and_limits_frontend_errors() {
        let limiter = FrontendErrorRateLimiter::new(1, Duration::from_secs(60));
        let report = FrontendErrorReport {
            level: LogLevel::Error,
            source: "route_error".to_owned(),
            route: "#/settings".to_owned(),
            message: "line1\r\nline2".to_owned(),
            detail: None,
        };
        let recorded = record_frontend_error_limited(&report, &limiter).expect("first allowed");
        assert!(!recorded.message.contains('\n'));
        assert!(record_frontend_error_limited(&report, &limiter).is_none());
    }

    #[test]
    fn managed_config_preserves_unavailable_error_message() {
        let state = ManagedConfig::unavailable("corrupt config.json".to_owned());
        assert_eq!(state.store().err().as_deref(), Some("corrupt config.json"));
    }
}
