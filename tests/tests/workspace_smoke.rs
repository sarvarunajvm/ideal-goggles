//! Workspace-level contract and offline-policy smoke tests.

use ideal_goggles_core::{build_app_info, init_logging, LogConfig};
use ideal_goggles_domain::{
    is_supported_image_extension, AppRoute, CapabilityState, FrontendErrorReport, LogLevel,
    ThemePreference, MIN_RUST_VERSION,
};

#[test]
fn workspace_crates_report_honest_initial_migration_state() {
    assert_eq!(
        ideal_goggles_migrations::status(),
        CapabilityState::NotYetMigrated
    );
    assert_eq!(
        ideal_goggles_database::status(),
        CapabilityState::NotYetMigrated
    );
    assert_eq!(
        ideal_goggles_indexing::status(),
        CapabilityState::NotYetMigrated
    );
    assert_eq!(
        ideal_goggles_search::status(),
        CapabilityState::NotYetMigrated
    );
    assert_eq!(
        ideal_goggles_media::status(),
        CapabilityState::NotYetMigrated
    );
    assert_eq!(
        ideal_goggles_face::status(),
        CapabilityState::NotYetMigrated
    );
    assert_eq!(ideal_goggles_ocr::status(), CapabilityState::NotYetMigrated);
}

#[test]
fn app_info_matches_workspace_version_and_offline_contract() {
    let info = build_app_info("linux");
    assert_eq!(info.name, "Ideal Goggles");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(MIN_RUST_VERSION, "1.99.0");
    assert!(info.offline_only);
    assert!(!info.telemetry_enabled);

    let encoded = serde_json::to_value(&info).expect("serialize AppInfo to JSON");
    assert_eq!(encoded["offline_only"], serde_json::Value::Bool(true));
    assert_eq!(encoded["telemetry_enabled"], serde_json::Value::Bool(false));
}

#[test]
fn logging_bootstrap_is_idempotent() {
    init_logging("warn").expect("first init_logging call");
    init_logging("warn").expect("second init_logging call should be a safe no-op");
}

#[test]
fn image_extension_contract_covers_legacy_baseline_formats() {
    for ext in ["jpg", "jpeg", "png", "tiff", "tif", "webp", "heic", "heif"] {
        assert!(
            is_supported_image_extension(ext),
            "missing baseline extension: {ext}"
        );
    }
    assert!(!is_supported_image_extension("svg"));
    assert!(!is_supported_image_extension("pdf"));
}

#[test]
fn theme_preference_defaults_to_system_without_storage_override() {
    assert_eq!(ThemePreference::default(), ThemePreference::System);
    assert_eq!(ThemePreference::System.storage_value(), None);
    assert_eq!(ThemePreference::System.meta_content(), "light dark");
    assert_eq!(
        ThemePreference::from_storage(ThemePreference::Light.storage_value()),
        ThemePreference::Light
    );
    assert_eq!(
        ThemePreference::from_storage(ThemePreference::Dark.storage_value()),
        ThemePreference::Dark
    );
}

#[test]
fn app_route_roundtrips_and_handles_search_alias() {
    for route in AppRoute::ALL {
        assert_eq!(AppRoute::parse_hash(route.hash()), *route);
    }
    assert_eq!(AppRoute::parse_hash("#/search"), AppRoute::Search);
    assert_eq!(AppRoute::parse_hash("#/search?face=7"), AppRoute::Search);
    assert_eq!(AppRoute::visible_routes(false), AppRoute::PRIMARY);
    assert_eq!(AppRoute::visible_routes(true), AppRoute::ALL);
}

#[test]
fn frontend_error_report_contract_sanitizes_and_validates_log_config() {
    let report = FrontendErrorReport {
        level: LogLevel::Error,
        source: "wasm_panic\nspoof".to_owned(),
        route: "#/settings".to_owned(),
        message: "bad\x1b[31mmsg\r\nforged".to_owned(),
        detail: Some("ui/src/main.rs:99:5".to_owned()),
    };
    let clean = report.sanitized();
    let json = serde_json::to_string(&clean).expect("serialize sanitized report");
    let decoded: FrontendErrorReport = serde_json::from_str(&json).expect("deserialize report");
    assert_eq!(clean, decoded);
    assert!(!decoded.source.contains('\n'));
    assert!(!decoded.message.contains('\x1b'));
    assert!(!decoded.message.contains('\n'));

    let cfg = LogConfig::new("/tmp/ideal-goggles-contract", "info");
    cfg.validate().expect("default log config must be valid");
    assert_eq!(cfg.max_file_bytes, 10 * 1024 * 1024);
    assert_eq!(cfg.max_rotated_files, 10);
}
