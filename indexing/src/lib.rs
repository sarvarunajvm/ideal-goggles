//! Incremental crawling, folder watching, and drive alias handling (Milestone M3).

pub mod crawler;

pub use crawler::{
    crawl_roots, crawl_roots_cancellable, sniff_image_header, CrawlConfig, CrawlError, CrawlIssue,
    CrawlIssueKind, CrawlReport, MAX_CRAWL_WORKERS,
};
use ideal_goggles_domain::CapabilityState;

/// Reports the current native implementation status of this crate.
///
/// Stays [`CapabilityState::NotYetMigrated`] until filesystem watching (M3.2)
/// and drive alias / offline drive handling (M3.3) complete.
#[must_use]
pub const fn status() -> CapabilityState {
    CapabilityState::NotYetMigrated
}
