//! Typed Tauri IPC command handlers for the Ideal Goggles desktop shell.

use ideal_goggles_core::{build_app_info, record_frontend_error_limited, FrontendErrorRateLimiter};
use ideal_goggles_domain::{AppInfo, FrontendErrorReport};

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
}
