//! Compatibility importers for legacy `onboarding-storage` JSON and SQLite `settings`.
//!
//! Enforces privacy-first invariants during upgrade:
//! - Legacy `face_search_enabled = true` is never carried over automatically; it stays
//!   `false` until explicit opt-in consent and AEAD re-encryption occur (M4.8–M4.10).
//! - Offline-only (`true`) and telemetry-disabled (`false`) invariants remain locked.
//! - OCR fields (`ocr_enabled`, `ocr_languages`) are preserved rather than dropped.
//! - Imported folder paths are validated strictly for absolute syntax without traversal.

use crate::config::{normalize_root_path, validate_config, validate_root_syntax};
use crate::CoreError;
use ideal_goggles_domain::{
    AppConfig, LegacyConfigImportResult, LegacyOnboardingImportResult, LegacyOnboardingState,
    ThumbnailSize, MAX_BATCH_SIZE, MAX_OCR_LANGUAGES, MAX_THUMBNAIL_QUALITY, MIN_BATCH_SIZE,
    MIN_THUMBNAIL_QUALITY,
};
use std::collections::HashSet;

/// Highest Zustand `onboarding-storage` persist envelope version understood.
pub const MAX_LEGACY_ONBOARDING_VERSION: u32 = 1;

/// Parses legacy `localStorage['onboarding-storage']` JSON (Zustand persist v1 envelope
/// `{ "state": { ... }, "version": 1 }` or a bare state object) and validates folder syntax.
pub fn parse_legacy_onboarding_json(raw: &str) -> Result<LegacyOnboardingImportResult, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::ConfigParse(
            "legacy onboarding-storage payload is empty".to_owned(),
        ));
    }

    let value: serde_json::Value = serde_json::from_str(trimmed)
        .map_err(|err| CoreError::ConfigParse(format!("invalid onboarding-storage JSON: {err}")))?;

    let (mut state, version) = if let Some(inner) = value.get("state") {
        let parsed_state: LegacyOnboardingState =
            serde_json::from_value(inner.clone()).map_err(|err| {
                CoreError::ConfigParse(format!("invalid Zustand onboarding envelope state: {err}"))
            })?;
        let version = match value.get("version") {
            None => 0,
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| {
                    CoreError::ConfigParse("invalid Zustand onboarding envelope version".to_owned())
                })?,
        };
        (parsed_state, version)
    } else {
        let bare: LegacyOnboardingState = serde_json::from_value(value).map_err(|err| {
            CoreError::ConfigParse(format!("invalid onboarding state object: {err}"))
        })?;
        (bare, 1)
    };

    if version > MAX_LEGACY_ONBOARDING_VERSION {
        return Err(CoreError::ConfigValidation(format!(
            "unsupported legacy onboarding-storage version {version} (max {MAX_LEGACY_ONBOARDING_VERSION})"
        )));
    }

    let mut warnings = Vec::new();
    let (accepted_roots, rejected_roots) =
        partition_and_dedup_roots(&state.selected_folders, &mut warnings);
    state.selected_folders = accepted_roots.clone();

    Ok(LegacyOnboardingImportResult {
        state,
        accepted_roots,
        rejected_roots,
        warnings,
    })
}

/// Imports legacy SQLite `settings` key/value pairs into a validated [`AppConfig`].
#[must_use]
pub fn import_legacy_settings_entries(
    entries: &[(String, String)],
    base: &AppConfig,
) -> LegacyConfigImportResult {
    let mut config = base.clone();
    config.offline_only = true;
    config.telemetry_enabled = false;

    let mut imported_keys = Vec::new();
    let mut warnings = Vec::new();
    let mut quarantined_roots = Vec::new();
    let mut skipped_face_enable = false;

    for (raw_key, raw_value) in entries {
        let key = raw_key.trim();
        let value = raw_value.trim();

        match key {
            "roots" => match serde_json::from_str::<Vec<String>>(value) {
                Ok(parsed) => {
                    let (accepted, rejected) = partition_and_dedup_roots(&parsed, &mut warnings);
                    quarantined_roots.extend(rejected);
                    config.roots = accepted;
                    imported_keys.push(key.to_owned());
                }
                Err(err) => {
                    warnings.push(format!("ignored malformed legacy roots JSON: {err}"));
                }
            },
            "face_search_enabled" => {
                if parse_legacy_bool(value) {
                    skipped_face_enable = true;
                    warnings.push(
                        "legacy face_search_enabled=true was NOT imported; face recognition stays disabled pending explicit opt-in consent".to_owned(),
                    );
                }
                config.toggles.face_search_enabled = false;
                imported_keys.push(key.to_owned());
            }
            "semantic_search_enabled" => {
                config.toggles.semantic_search_enabled = parse_legacy_bool(value);
                imported_keys.push(key.to_owned());
            }
            "ocr_enabled" => {
                config.toggles.ocr_enabled = parse_legacy_bool(value);
                imported_keys.push(key.to_owned());
            }
            "ocr_languages" => {
                let parsed_langs: Vec<String> = serde_json::from_str::<Vec<String>>(value)
                    .unwrap_or_else(|_| {
                        value
                            .split(',')
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .collect()
                    });
                let mut valid_langs = Vec::new();
                let mut seen = HashSet::new();
                for lang in parsed_langs {
                    let code = lang.trim().to_ascii_lowercase();
                    let valid = !code.is_empty()
                        && code.len() <= 16
                        && code
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                    if valid && seen.insert(code.clone()) && valid_langs.len() < MAX_OCR_LANGUAGES {
                        valid_langs.push(code);
                    } else if !valid {
                        warnings.push(format!("dropped invalid legacy ocr_language '{lang}'"));
                    }
                }
                if !valid_langs.is_empty() {
                    config.toggles.ocr_languages = valid_langs;
                    imported_keys.push(key.to_owned());
                }
            }
            "batch_size" => match value.parse::<u32>() {
                Ok(n) if (MIN_BATCH_SIZE..=MAX_BATCH_SIZE).contains(&n) => {
                    config.batch_size = n;
                    imported_keys.push(key.to_owned());
                }
                Ok(n) => {
                    let clamped = n.clamp(MIN_BATCH_SIZE, MAX_BATCH_SIZE);
                    config.batch_size = clamped;
                    warnings.push(format!(
                        "clamped out-of-range legacy batch_size {n} to {clamped}"
                    ));
                    imported_keys.push(key.to_owned());
                }
                Err(_) => {
                    warnings.push(format!("ignored invalid legacy batch_size '{value}'"));
                }
            },
            "thumbnail_size" => match ThumbnailSize::from_db_str(&value.to_ascii_lowercase()) {
                Some(size) => {
                    config.thumbnail_size = size;
                    imported_keys.push(key.to_owned());
                }
                None => {
                    warnings.push(format!("ignored unknown legacy thumbnail_size '{value}'"));
                }
            },
            "thumbnail_quality" => match value.parse::<u8>() {
                Ok(q) if (MIN_THUMBNAIL_QUALITY..=MAX_THUMBNAIL_QUALITY).contains(&q) => {
                    config.thumbnail_quality = q;
                    imported_keys.push(key.to_owned());
                }
                Ok(q) => {
                    let clamped = q.clamp(MIN_THUMBNAIL_QUALITY, MAX_THUMBNAIL_QUALITY);
                    config.thumbnail_quality = clamped;
                    warnings.push(format!(
                        "clamped out-of-range legacy thumbnail_quality {q} to {clamped}"
                    ));
                    imported_keys.push(key.to_owned());
                }
                Err(_) => {
                    warnings.push(format!(
                        "ignored invalid legacy thumbnail_quality '{value}'"
                    ));
                }
            },
            "index_version" => match value.parse::<u32>() {
                Ok(v) if v >= 1 => {
                    config.index_version = v;
                    imported_keys.push(key.to_owned());
                }
                _ => {
                    warnings.push(format!("ignored invalid legacy index_version '{value}'"));
                }
            },
            _ => {}
        }
    }

    // Final safety check ensures returned AppConfig always satisfies invariants.
    if let Err(err) = validate_config(&config) {
        warnings.push(format!(
            "legacy config validation fallback applied after error: {err}"
        ));
        config = base.clone();
        config.offline_only = true;
        config.telemetry_enabled = false;
        config.toggles.face_search_enabled = false;
    }

    LegacyConfigImportResult {
        config,
        imported_keys,
        skipped_face_enable,
        quarantined_roots,
        warnings,
    }
}

/// Merges accepted folders from a parsed [`LegacyOnboardingImportResult`] into `config.roots`
/// without duplicating entries or altering privacy invariants.
#[must_use]
pub fn merge_legacy_onboarding_into_config(
    config: &AppConfig,
    onboarding: &LegacyOnboardingImportResult,
) -> AppConfig {
    let mut merged = config.clone();
    merged.offline_only = true;
    merged.telemetry_enabled = false;
    merged.toggles.face_search_enabled = false;

    let mut seen: HashSet<String> = merged.roots.iter().cloned().collect();
    for root in &onboarding.accepted_roots {
        if seen.insert(root.clone()) {
            merged.roots.push(root.clone());
        }
    }
    merged
}

fn parse_legacy_bool(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes"
    )
}

fn partition_and_dedup_roots(
    candidates: &[String],
    warnings: &mut Vec<String>,
) -> (Vec<String>, Vec<String>) {
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    let mut seen = HashSet::new();

    for raw in candidates {
        let trimmed = raw.trim();
        if let Err(err) = validate_root_syntax(trimmed) {
            warnings.push(format!("rejected invalid legacy root '{raw}': {err}"));
            rejected.push(raw.clone());
            continue;
        }
        let normalized = if std::path::Path::new(trimmed).exists() {
            match normalize_root_path(trimmed) {
                Ok(p) => p.to_string_lossy().into_owned(),
                Err(err) => {
                    warnings.push(format!("rejected invalid legacy root '{raw}': {err}"));
                    rejected.push(raw.clone());
                    continue;
                }
            }
        } else {
            warnings.push(format!(
                "imported disconnected legacy root '{raw}' (not currently accessible)"
            ));
            strip_trailing_sep(trimmed)
        };
        if seen.insert(normalized.clone()) {
            accepted.push(normalized);
        }
    }
    (accepted, rejected)
}

fn strip_trailing_sep(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let is_drive_root = bytes.len() == 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\');
    if raw == "/" || is_drive_root {
        return raw.to_owned();
    }
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        "/".to_owned()
    } else if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        format!("{trimmed}\\")
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zustand_v1_onboarding_and_rejects_bad_roots_or_future_version() {
        #[cfg(unix)]
        let (good_a, good_b, bad_trav) = ("/photos/2024", "/photos/2024/", "/photos/../secret");
        #[cfg(windows)]
        let (good_a, good_b, bad_trav) = (
            r"C:\photos\2024",
            r"C:\photos\2024\",
            r"C:\photos\..\secret",
        );

        let raw = format!(
            r#"{{
                "state": {{
                    "completed": true,
                    "currentStep": 3,
                    "selectedFolders": ["{good_a}", "{good_b}", "relative/path", "{bad_trav}"],
                    "indexingStarted": true,
                    "skipOnboarding": false
                }},
                "version": 1
            }}"#,
            good_a = good_a.replace('\\', "\\\\"),
            good_b = good_b.replace('\\', "\\\\"),
            bad_trav = bad_trav.replace('\\', "\\\\"),
        );

        let imported = parse_legacy_onboarding_json(&raw).expect("parse v1 envelope");
        assert!(imported.state.completed);
        assert_eq!(imported.state.current_step, 3);
        assert!(imported.state.indexing_started);
        assert_eq!(imported.accepted_roots.len(), 1);
        assert_eq!(imported.rejected_roots.len(), 2);

        let future = r#"{"state":{"completed":false},"version":99}"#;
        assert!(matches!(
            parse_legacy_onboarding_json(future),
            Err(CoreError::ConfigValidation(_))
        ));
    }

    #[test]
    fn imports_legacy_settings_and_enforces_privacy_invariants() {
        #[cfg(unix)]
        let roots_json = r#"["/photos/trips","/photos/../oops"]"#;
        #[cfg(windows)]
        let roots_json = r#"["C:\\photos\\trips","C:\\photos\\..\\oops"]"#;

        let entries = vec![
            ("roots".to_owned(), roots_json.to_owned()),
            ("face_search_enabled".to_owned(), "true".to_owned()),
            ("semantic_search_enabled".to_owned(), "yes".to_owned()),
            ("ocr_enabled".to_owned(), "1".to_owned()),
            ("ocr_languages".to_owned(), "eng, JPN, ../bad".to_owned()),
            ("batch_size".to_owned(), "999".to_owned()),
            ("thumbnail_size".to_owned(), "LARGE".to_owned()),
            ("thumbnail_quality".to_owned(), "92".to_owned()),
            ("index_version".to_owned(), "3".to_owned()),
        ];

        let res = import_legacy_settings_entries(&entries, &AppConfig::default());
        assert!(res.skipped_face_enable);
        assert!(!res.config.toggles.face_search_enabled);
        assert!(res.config.toggles.semantic_search_enabled);
        assert!(res.config.toggles.ocr_enabled);
        assert_eq!(res.config.toggles.ocr_languages, vec!["eng", "jpn"]);
        assert_eq!(res.config.batch_size, MAX_BATCH_SIZE);
        assert_eq!(res.config.thumbnail_size, ThumbnailSize::Large);
        assert_eq!(res.config.thumbnail_quality, 92);
        assert_eq!(res.config.index_version, 3);
        assert!(res.config.offline_only);
        assert!(!res.config.telemetry_enabled);
        assert_eq!(res.config.roots.len(), 1);
        assert_eq!(res.quarantined_roots.len(), 1);
    }
}
