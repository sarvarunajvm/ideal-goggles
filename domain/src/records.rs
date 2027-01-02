//! Typed, WASM-compatible database record models for Ideal Goggles.
//!
//! Field types mirror the authoritative SQLite schema (`migrations/sql/0001_*`
//! and `0002_*`), enforcing numeric epoch timestamps (`f64`, never ISO `TEXT`,
//! fixing `D-04`) and explicit `blob_format` / `vector_dim` metadata (`D-05`).

use crate::config::ThumbnailSize;
use serde::{Deserialize, Serialize};

/// Canonical input for inserting or updating a row in `photos`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewPhoto {
    /// Absolute canonical photo path on disk.
    pub path: String,
    /// Parent directory path.
    pub folder: String,
    /// Basename including extension.
    pub filename: String,
    /// Normalized lowercase extension without leading dot.
    pub ext: String,
    /// File size in bytes (`>= 0`).
    pub size: i64,
    /// File creation timestamp in Unix epoch seconds.
    pub created_ts: f64,
    /// File modification timestamp in Unix epoch seconds.
    pub modified_ts: f64,
    /// 64-character lowercase SHA-256 hex digest (stored in legacy `photos.sha1` column).
    pub content_hash: String,
    /// Optional perceptual hash hex string.
    pub phash: Option<String>,
    /// Optional last-indexed timestamp in Unix epoch seconds.
    pub indexed_at: Option<f64>,
    /// Index pipeline version (`>= 1`).
    pub index_version: i64,
}

/// Persisted row from the `photos` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoRecord {
    /// Primary key (`photos.id`).
    pub id: i64,
    /// Absolute photo path on disk.
    pub path: String,
    /// Parent directory path.
    pub folder: String,
    /// Basename including extension.
    pub filename: String,
    /// Normalized lowercase extension without leading dot.
    pub ext: String,
    /// File size in bytes.
    pub size: i64,
    /// File creation timestamp in Unix epoch seconds.
    pub created_ts: f64,
    /// File modification timestamp in Unix epoch seconds.
    pub modified_ts: f64,
    /// Content hash stored in legacy `photos.sha1` column (64-char SHA-256 hex in Rust).
    pub content_hash: String,
    /// Optional perceptual hash hex string.
    pub phash: Option<String>,
    /// Optional last-indexed timestamp in Unix epoch seconds.
    pub indexed_at: Option<f64>,
    /// Index pipeline version (`>= 1`).
    pub index_version: i64,
}

/// Minimal persisted fingerprint queried during incremental crawling (`D-10`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoFingerprint {
    /// Primary key (`photos.id`).
    pub id: i64,
    /// Canonical persisted path.
    pub path: String,
    /// File size in bytes.
    pub size: i64,
    /// File modification timestamp in Unix epoch seconds.
    pub modified_ts: f64,
    /// Persisted content hash (`photos.sha1` column).
    pub content_hash: String,
    /// Optional downstream-indexed timestamp in Unix epoch seconds.
    pub indexed_at: Option<f64>,
    /// Index pipeline version (`>= 1`).
    pub index_version: i64,
}

/// Persisted row from the `exif` table (keyed explicitly by `file_id`, fixing `D-03`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExifRecord {
    /// Foreign key to `photos.id`.
    pub file_id: i64,
    /// Capture date/time text (EXIF `DateTimeOriginal` or normalized ISO string).
    pub shot_dt: Option<String>,
    /// Camera manufacturer name.
    pub camera_make: Option<String>,
    /// Camera model name.
    pub camera_model: Option<String>,
    /// Lens model name.
    pub lens: Option<String>,
    /// ISO sensitivity (`> 0`).
    pub iso: Option<i64>,
    /// Aperture f-number (`> 0.0`).
    pub aperture: Option<f64>,
    /// Shutter speed display string (e.g. `"1/250"`).
    pub shutter_speed: Option<String>,
    /// Focal length in millimeters (`> 0.0`).
    pub focal_length: Option<f64>,
    /// WGS-84 latitude (`-90.0..=90.0`).
    pub gps_lat: Option<f64>,
    /// WGS-84 longitude (`-180.0..=180.0`).
    pub gps_lon: Option<f64>,
    /// EXIF orientation tag (`1..=8`).
    pub orientation: Option<i64>,
}

/// Explicit binary encoding identifier for `embeddings.clip_vector` (fixing `D-05`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddingBlobFormat {
    /// Canonical little-endian IEEE 754 `f32` vector bytes.
    #[default]
    F32LeV1,
    /// Legacy raw `float32` bytes read from pre-Rust databases.
    LegacyRawF32,
}

impl EmbeddingBlobFormat {
    /// Database `CHECK`-constrained string representation.
    #[must_use]
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::F32LeV1 => "f32_le_v1",
            Self::LegacyRawF32 => "legacy_raw_f32",
        }
    }

    /// Parses the database column text value.
    #[must_use]
    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "f32_le_v1" => Some(Self::F32LeV1),
            "legacy_raw_f32" => Some(Self::LegacyRawF32),
            _ => None,
        }
    }
}

/// Persisted row from the `embeddings` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingRecord {
    /// Foreign key to `photos.id`.
    pub file_id: i64,
    /// Raw encoded embedding bytes.
    pub clip_vector: Vec<u8>,
    /// Canonical embedding model identifier (e.g. `"clip-vit-b-32"`).
    pub embedding_model: String,
    /// Vector dimensionality (`> 0`).
    pub vector_dim: i64,
    /// Binary format discriminator for [`Self::clip_vector`].
    pub blob_format: EmbeddingBlobFormat,
    /// Processing timestamp in Unix epoch seconds.
    pub processed_at: f64,
}

/// Persisted row from the `thumbnails` table (includes `size_preset`, fixing `D-09`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThumbnailRecord {
    /// Foreign key to `photos.id`.
    pub file_id: i64,
    /// Relative thumbnail cache path under `StorageLayout.thumbnails_dir`.
    pub thumb_path: String,
    /// Actual cached image width in pixels (`> 0`).
    pub width: i64,
    /// Actual cached image height in pixels (`> 0`).
    pub height: i64,
    /// Image format token (e.g. `"webp"`, `"jpeg"`).
    pub format: String,
    /// Size preset bucket corresponding to this cached entry.
    pub size_preset: ThumbnailSize,
    /// Generation timestamp in Unix epoch seconds.
    pub generated_at: f64,
}

/// Persisted key/value row from the `settings` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingRecord {
    /// Setting key.
    pub key: String,
    /// Setting string value.
    pub value: String,
    /// Update timestamp in Unix epoch seconds.
    pub updated_at: f64,
}

/// Persisted row from the `drive_aliases` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveAliasRecord {
    /// Stable device or volume identifier.
    pub device_id: String,
    /// Unique short alias used in portable paths.
    pub alias: String,
    /// Last known mount point, if currently connected.
    pub mount_point: Option<String>,
    /// Last-seen timestamp in Unix epoch seconds.
    pub last_seen: f64,
}

/// Persisted normalized tag from the `tags` table (fixing `D-06`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagRecord {
    /// Primary key (`tags.id`).
    pub id: i64,
    /// Unique trimmed tag display name.
    pub name: String,
    /// Creation timestamp in Unix epoch seconds.
    pub created_at: f64,
}

/// Persisted offline OCR extraction from the `ocr_text` table (`F-04`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrTextRecord {
    /// Foreign key to `photos.id`.
    pub file_id: i64,
    /// Extracted plain text indexed into `photos_fts`.
    pub extracted_text: String,
    /// Language code (e.g. `"eng"`).
    pub language: String,
    /// Offline OCR engine identifier and version string.
    pub engine_version: String,
    /// Optional confidence score (`0.0..=1.0`).
    pub confidence: Option<f64>,
    /// Processing timestamp in Unix epoch seconds.
    pub processed_at: f64,
}

/// Biometric/opt-in feature identifiers governed by `consent_records` (`D-07`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentFeature {
    /// Local face detection, enrollment, grouping, and face search.
    FaceRecognition,
}

impl ConsentFeature {
    /// Database `CHECK`-constrained feature identifier.
    #[must_use]
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::FaceRecognition => "face_recognition",
        }
    }

    /// Parses the database column text value.
    #[must_use]
    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "face_recognition" => Some(Self::FaceRecognition),
            _ => None,
        }
    }
}

/// Input payload for appending a biometric consent audit entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewConsentRecord {
    /// Governed feature.
    pub feature: ConsentFeature,
    /// `true` for explicit opt-in grant; `false` for revocation.
    pub granted: bool,
    /// Non-empty consent policy text version shown to the user.
    pub policy_version: String,
    /// Event timestamp in Unix epoch seconds.
    pub recorded_at: f64,
    /// Optional user-visible context note.
    pub notes: Option<String>,
}

/// Persisted append-only audit row from `consent_records`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConsentRecord {
    /// Monotonic primary key (`consent_records.id`).
    pub id: i64,
    /// Governed feature.
    pub feature: ConsentFeature,
    /// `true` for grant; `false` for revocation.
    pub granted: bool,
    /// Policy version shown when recorded.
    pub policy_version: String,
    /// Event timestamp in Unix epoch seconds.
    pub recorded_at: f64,
    /// Optional context note.
    pub notes: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_format_and_consent_feature_roundtrip_db_strings() {
        for fmt in [
            EmbeddingBlobFormat::F32LeV1,
            EmbeddingBlobFormat::LegacyRawF32,
        ] {
            assert_eq!(EmbeddingBlobFormat::from_db_str(fmt.as_db_str()), Some(fmt));
        }
        assert_eq!(EmbeddingBlobFormat::from_db_str("pickle"), None);

        assert_eq!(
            ConsentFeature::from_db_str(ConsentFeature::FaceRecognition.as_db_str()),
            Some(ConsentFeature::FaceRecognition)
        );
        assert_eq!(ConsentFeature::from_db_str("telemetry"), None);
    }
}
