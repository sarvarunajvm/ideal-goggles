//! Versioned SQLite migrations for Ideal Goggles (scheduled for Milestone M2).

use ideal_goggles_domain::CapabilityState;

/// Reports the current native implementation status of this crate.
#[must_use]
pub const fn status() -> CapabilityState {
    CapabilityState::NotYetMigrated
}
