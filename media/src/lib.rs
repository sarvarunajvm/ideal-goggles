//! Image decoding, thumbnail caching, EXIF metadata, and batch export (Milestone M3).

use ideal_goggles_domain::CapabilityState;

/// Reports the current native implementation status of this crate.
#[must_use]
pub const fn status() -> CapabilityState {
    CapabilityState::NotYetMigrated
}
