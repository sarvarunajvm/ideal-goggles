//! Typed Tauri IPC command handlers for the Ideal Goggles desktop shell.

use ideal_goggles_core::build_app_info;
use ideal_goggles_domain::AppInfo;

/// Returns application identity, offline-policy flags, and crate readiness state.
#[tauri::command]
pub fn get_app_info() -> AppInfo {
    build_app_info(std::env::consts::OS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_app_info_returns_offline_non_telemetry_payload() {
        let info = get_app_info();
        assert_eq!(info.name, "Ideal Goggles");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(info.offline_only);
        assert!(!info.telemetry_enabled);
        assert_eq!(info.platform, std::env::consts::OS);
    }
}
