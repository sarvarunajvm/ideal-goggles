//! Opt-in encrypted face recognition and people grouping (Milestone M4).

use ideal_goggles_domain::CapabilityState;

/// Reports the current native implementation status of this crate.
#[must_use]
pub const fn status() -> CapabilityState {
    CapabilityState::NotYetMigrated
}
