//! Workspace-level contract and offline-policy smoke tests.

use ideal_goggles_core::{
    build_app_info, init_logging, path_is_within_root, ConfigStore, LogConfig,
};
use ideal_goggles_domain::{
    is_supported_image_extension, AppConfigPatch, AppRoute, CapabilityState, FrontendErrorReport,
    LogLevel, ThemePreference, MIN_RUST_VERSION,
};
use std::path::Path;

#[test]
fn workspace_crates_report_honest_initial_migration_state() {
    assert_eq!(ideal_goggles_migrations::status(), CapabilityState::Ready);
    assert_eq!(ideal_goggles_database::status(), CapabilityState::Ready);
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

#[test]
fn config_store_contract_enforces_segment_safety_and_full_reset() {
    #[cfg(unix)]
    let (inside, outside, root) = ("/lib/2024/img.jpg", "/lib/2024_extra/img.jpg", "/lib/2024");
    #[cfg(windows)]
    let (inside, outside, root) = (
        r"C:\lib\2024\img.jpg",
        r"C:\lib\2024_extra\img.jpg",
        r"C:\lib\2024",
    );

    assert!(path_is_within_root(Path::new(inside), Path::new(root)));
    assert!(!path_is_within_root(Path::new(outside), Path::new(root)));

    let temp = std::env::temp_dir().join(format!("ig-cfg-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    let cfg_path = temp.join("config.json");

    let store = ConfigStore::load_or_default(&cfg_path).expect("init store");
    assert!(!store.get().toggles.face_search_enabled);
    assert_eq!(store.get().batch_size, 32);

    let updated = store
        .update(&AppConfigPatch {
            batch_size: Some(200),
            ocr_enabled: Some(true),
            ..AppConfigPatch::default()
        })
        .expect("update store");
    assert_eq!(updated.batch_size, 200);
    assert!(updated.toggles.ocr_enabled);

    let reset = store.reset().expect("reset store");
    assert_eq!(reset.config.batch_size, 32);
    assert!(!reset.config.toggles.ocr_enabled);

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn authoritative_migrations_registry_contract() {
    ideal_goggles_migrations::validate_registry(ideal_goggles_migrations::MIGRATIONS)
        .expect("migration registry must validate");
    assert_eq!(ideal_goggles_migrations::LATEST_SCHEMA_VERSION, 2);
    assert_eq!(
        ideal_goggles_migrations::AUTHORITATIVE_CORE_INDEXES.len(),
        19
    );
    let pending =
        ideal_goggles_migrations::plan_pending_migrations(&[]).expect("plan from empty DB");
    assert_eq!(pending.len(), 2);
}

#[test]
fn database_open_in_memory_and_migrate_smoke() {
    let db = ideal_goggles_database::Database::open_in_memory().expect("open & migrate");
    assert!(db.fts5_enabled().expect("fts5 enabled"));
    assert_eq!(db.integrity_check().expect("integrity"), "ok");
    assert_eq!(db.foreign_key_violations().expect("fk check"), 0);
    assert_eq!(
        db.schema_version().expect("schema_version").as_deref(),
        Some("2")
    );
}

#[test]
fn crawler_config_and_header_sniff_contract() {
    let cfg = ideal_goggles_indexing::CrawlConfig::default();
    cfg.validate().expect("default CrawlConfig valid");
    assert_eq!(cfg.max_workers, 4);
    assert!(ideal_goggles_indexing::sniff_image_header(
        "jpeg",
        &[0xFF, 0xD8, 0xFF, 0xE0]
    ));
    assert!(!ideal_goggles_indexing::sniff_image_header("jpg", b"text"));
}
