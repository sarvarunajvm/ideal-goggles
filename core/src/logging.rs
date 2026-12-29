//! Size-bounded rotating file logging, log-injection sanitization, and rate limiting.
//!
//! Replaces legacy `<cwd>/logs/` HTTP logging and fixes defect `D-14` (log injection
//! via raw newlines / ANSI escapes / control characters) with zero extra crates.

use crate::CoreError;
use ideal_goggles_domain::{FrontendErrorReport, LogLevel};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

/// Default active log file name stored inside the platform app log directory.
pub const DEFAULT_LOG_FILE_NAME: &str = "ideal-goggles.log";

/// Default per-file rotation threshold matching legacy baseline (`10 MiB`).
pub const DEFAULT_MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;

/// Default number of rotated backup files retained (`.1` through `.10`).
pub const DEFAULT_MAX_ROTATED_FILES: usize = 10;

/// Default maximum frontend error reports accepted per rate-limit window.
pub const DEFAULT_FRONTEND_ERROR_LIMIT: usize = 60;

/// Default rate-limit sliding window duration (`60s`).
pub const DEFAULT_FRONTEND_ERROR_WINDOW: Duration = Duration::from_secs(60);

/// Configuration for the size-bounded rotating tracing file appender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfig {
    /// Directory where the active log file and rotated backups reside.
    pub log_dir: PathBuf,
    /// Single file name (must not contain path separators or `..`).
    pub file_name: String,
    /// Maximum byte size of the active file before rotating to `.1`.
    pub max_file_bytes: u64,
    /// Maximum number of rotated backups kept (`.1` .. `.N`).
    pub max_rotated_files: usize,
    /// Fallback tracing filter used when `RUST_LOG` is unset.
    pub default_filter: String,
}

impl LogConfig {
    /// Creates a configuration using legacy-compatible 10 MiB × 10 rotation defaults.
    #[must_use]
    pub fn new(log_dir: impl Into<PathBuf>, default_filter: impl Into<String>) -> Self {
        Self {
            log_dir: log_dir.into(),
            file_name: DEFAULT_LOG_FILE_NAME.to_owned(),
            max_file_bytes: DEFAULT_MAX_LOG_BYTES,
            max_rotated_files: DEFAULT_MAX_ROTATED_FILES,
            default_filter: default_filter.into(),
        }
    }

    /// Validates configuration invariants before creating directories or files.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.log_dir.as_os_str().is_empty() {
            return Err(CoreError::LoggingConfig(
                "log directory must not be empty".to_owned(),
            ));
        }
        if self.file_name.trim().is_empty() {
            return Err(CoreError::LoggingConfig(
                "log file name must not be empty".to_owned(),
            ));
        }
        let mut components = Path::new(&self.file_name).components();
        let is_single_normal = matches!(components.next(), Some(Component::Normal(_)))
            && components.next().is_none()
            && !self.file_name.contains('/')
            && !self.file_name.contains('\\');
        if !is_single_normal {
            return Err(CoreError::LoggingConfig(format!(
                "invalid log file name '{}': must be a single filename without separators",
                self.file_name
            )));
        }
        if self.max_file_bytes == 0 {
            return Err(CoreError::LoggingConfig(
                "max_file_bytes must be greater than zero".to_owned(),
            ));
        }
        Ok(())
    }

    /// Returns the full path to the active log file.
    #[must_use]
    pub fn active_log_path(&self) -> PathBuf {
        self.log_dir.join(&self.file_name)
    }

    /// Returns the rotated backup path for 1-based `index` (e.g. `ideal-goggles.log.1`).
    #[must_use]
    pub fn rotated_path(&self, index: usize) -> PathBuf {
        self.log_dir.join(format!("{}.{}", self.file_name, index))
    }
}

/// Handle returned by [`init_file_logging`] describing active log output state.
#[derive(Debug, Clone)]
pub struct LogHandle {
    log_dir: PathBuf,
    active_log_path: PathBuf,
    file_enabled: bool,
    writer: Option<SharedRotatingWriter>,
}

impl LogHandle {
    /// Directory configured for log files.
    #[must_use]
    pub fn log_dir(&self) -> &Path {
        &self.log_dir
    }

    /// Full path to the active log file.
    #[must_use]
    pub fn active_log_path(&self) -> &Path {
        &self.active_log_path
    }

    /// Returns `true` if this call attached the rotating file writer.
    #[must_use]
    pub const fn file_enabled(&self) -> bool {
        self.file_enabled
    }

    /// Flushes buffered bytes on the rotating file writer, if attached.
    pub fn flush(&self) -> io::Result<()> {
        if let Some(writer) = &self.writer {
            writer.flush_inner()?;
        }
        Ok(())
    }
}

fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o700);
        fs::set_permissions(dir, perms)?;
    }
    Ok(())
}

fn open_private_log_file(path: &Path, truncate: bool) -> io::Result<(File, u64)> {
    let mut opts = OpenOptions::new();
    opts.create(true).write(true);
    if truncate {
        opts.truncate(true);
    } else {
        opts.append(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    let len = file.metadata()?.len();
    Ok((file, len))
}

/// Pure-Rust size-bounded rotating file writer with private Unix permissions.
#[derive(Debug)]
pub struct RotatingFileWriter {
    config: LogConfig,
    file: Option<File>,
    current_bytes: u64,
}

impl RotatingFileWriter {
    /// Opens (creating if needed) the configured active log file inside a private directory.
    pub fn open(config: LogConfig) -> Result<Self, CoreError> {
        config.validate()?;
        ensure_private_dir(&config.log_dir)
            .map_err(|err| CoreError::LoggingIo(format!("create log dir: {err}")))?;
        let active = config.active_log_path();
        let (file, len) = open_private_log_file(&active, false)
            .map_err(|err| CoreError::LoggingIo(format!("open log file: {err}")))?;
        Ok(Self {
            config,
            file: Some(file),
            current_bytes: len,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        if let Some(mut file) = self.file.take() {
            let _ = file.flush();
        }

        let active = self.config.active_log_path();
        if self.config.max_rotated_files == 0 {
            let (file, len) = open_private_log_file(&active, true)?;
            self.file = Some(file);
            self.current_bytes = len;
            return Ok(());
        }

        let oldest = self.config.rotated_path(self.config.max_rotated_files);
        if oldest.exists() {
            fs::remove_file(&oldest)?;
        }

        for idx in (1..self.config.max_rotated_files).rev() {
            let src = self.config.rotated_path(idx);
            if src.exists() {
                let dst = self.config.rotated_path(idx + 1);
                fs::rename(&src, &dst)?;
            }
        }

        if active.exists() {
            fs::rename(&active, self.config.rotated_path(1))?;
        }

        let (file, len) = open_private_log_file(&active, true)?;
        self.file = Some(file);
        self.current_bytes = len;
        Ok(())
    }
}

impl Write for RotatingFileWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        let incoming = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        if self.current_bytes > 0
            && self.current_bytes.saturating_add(incoming) > self.config.max_file_bytes
        {
            self.rotate()?;
        }

        if self.file.is_none() {
            let (file, len) = open_private_log_file(&self.config.active_log_path(), false)?;
            self.file = Some(file);
            self.current_bytes = len;
        }

        let written = if let Some(file) = self.file.as_mut() {
            file.write(buf)?
        } else {
            return Err(io::Error::other("log file handle unavailable"));
        };
        self.current_bytes = self
            .current_bytes
            .saturating_add(u64::try_from(written).unwrap_or(u64::MAX));
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = self.file.as_mut() {
            file.flush()?;
        }
        Ok(())
    }
}

/// Thread-safe handle implementing [`Write`] and [`MakeWriter`] for `tracing_subscriber`.
#[derive(Debug, Clone)]
pub struct SharedRotatingWriter {
    inner: Arc<Mutex<RotatingFileWriter>>,
}

impl SharedRotatingWriter {
    /// Wraps a [`RotatingFileWriter`] for concurrent multi-thread tracing writes.
    #[must_use]
    pub fn new(writer: RotatingFileWriter) -> Self {
        Self {
            inner: Arc::new(Mutex::new(writer)),
        }
    }

    fn flush_inner(&self) -> io::Result<()> {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        guard.flush()
    }
}

impl Write for SharedRotatingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        guard.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_inner()
    }
}

impl<'a> MakeWriter<'a> for SharedRotatingWriter {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Initializes structured logging to both `stderr` and a size-bounded rotating file.
///
/// Safe to call repeatedly: if a global subscriber is already registered, returns a
/// [`LogHandle`] with `file_enabled() == false` instead of failing.
pub fn init_file_logging(config: &LogConfig) -> Result<LogHandle, CoreError> {
    config.validate()?;
    let active_path = config.active_log_path();
    let writer = SharedRotatingWriter::new(RotatingFileWriter::open(config.clone())?);

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(&config.default_filter));

    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_target(true);

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer.clone())
        .with_ansi(false)
        .with_target(true);

    let result = tracing_subscriber::registry()
        .with(filter)
        .with(stderr_layer)
        .with(file_layer)
        .try_init();

    match result {
        Ok(()) => Ok(LogHandle {
            log_dir: config.log_dir.clone(),
            active_log_path: active_path,
            file_enabled: true,
            writer: Some(writer),
        }),
        Err(err) => {
            let msg = err.to_string();
            if msg.contains("global default trace dispatcher has already been set") {
                Ok(LogHandle {
                    log_dir: config.log_dir.clone(),
                    active_log_path: active_path,
                    file_enabled: false,
                    writer: None,
                })
            } else {
                Err(CoreError::LoggingInit(msg))
            }
        }
    }
}

/// Sliding-window rate limiter preventing runaway UI errors from flooding disk logs.
#[derive(Debug)]
pub struct FrontendErrorRateLimiter {
    max_events: usize,
    window: Duration,
    state: Mutex<RateLimiterState>,
}

#[derive(Debug)]
struct RateLimiterState {
    timestamps: VecDeque<Instant>,
    dropped_since_notice: u64,
}

impl Default for FrontendErrorRateLimiter {
    fn default() -> Self {
        Self::new(DEFAULT_FRONTEND_ERROR_LIMIT, DEFAULT_FRONTEND_ERROR_WINDOW)
    }
}

impl FrontendErrorRateLimiter {
    /// Creates a rate limiter accepting up to `max_events` per `window`.
    #[must_use]
    pub fn new(max_events: usize, window: Duration) -> Self {
        Self {
            max_events,
            window,
            state: Mutex::new(RateLimiterState {
                timestamps: VecDeque::new(),
                dropped_since_notice: 0,
            }),
        }
    }

    /// Evaluates whether an incoming report at `now` should be logged.
    ///
    /// Returns `(allowed, suppressed_count_before_notice)`. When a report is the first
    /// dropped event in a burst, `allowed` is `false` and `suppressed_count_before_notice`
    /// is `Some(1)` so the caller can emit one summary warning instead of flooding.
    pub fn check_at(&self, now: Instant) -> (bool, Option<u64>) {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while let Some(oldest) = guard.timestamps.front().copied() {
            if now.saturating_duration_since(oldest) >= self.window {
                let _ = guard.timestamps.pop_front();
            } else {
                break;
            }
        }

        if guard.timestamps.len() < self.max_events {
            let previous_drops = if guard.dropped_since_notice > 0 {
                let count = guard.dropped_since_notice;
                guard.dropped_since_notice = 0;
                Some(count)
            } else {
                None
            };
            guard.timestamps.push_back(now);
            (true, previous_drops)
        } else {
            guard.dropped_since_notice = guard.dropped_since_notice.saturating_add(1);
            let emit_notice = (guard.dropped_since_notice == 1).then_some(1);
            (false, emit_notice)
        }
    }
}

/// Sanitizes a frontend error report and emits it to the structured tracing pipeline.
///
/// Enforces legacy defect `D-14` protection by neutralizing newlines, ANSI escape
/// sequences, bidi overrides, and control characters before logging.
pub fn record_frontend_error(report: &FrontendErrorReport) -> FrontendErrorReport {
    let clean = report.sanitized();
    let detail = clean.detail.as_deref().unwrap_or("");
    match clean.level {
        LogLevel::Debug => tracing::debug!(
            target: "ideal_goggles::frontend",
            source = %clean.source,
            route = %clean.route,
            detail = %detail,
            "{}",
            clean.message
        ),
        LogLevel::Info => tracing::info!(
            target: "ideal_goggles::frontend",
            source = %clean.source,
            route = %clean.route,
            detail = %detail,
            "{}",
            clean.message
        ),
        LogLevel::Warn => tracing::warn!(
            target: "ideal_goggles::frontend",
            source = %clean.source,
            route = %clean.route,
            detail = %detail,
            "{}",
            clean.message
        ),
        LogLevel::Error => tracing::error!(
            target: "ideal_goggles::frontend",
            source = %clean.source,
            route = %clean.route,
            detail = %detail,
            "{}",
            clean.message
        ),
    }
    clean
}

/// Applies rate limiting before forwarding a frontend error report to [`record_frontend_error`].
///
/// Returns `Ok(Some(sanitized))` if recorded, or `Ok(None)` when throttled.
pub fn record_frontend_error_limited(
    report: &FrontendErrorReport,
    limiter: &FrontendErrorRateLimiter,
) -> Option<FrontendErrorReport> {
    let (allowed, notice) = limiter.check_at(Instant::now());
    if !allowed {
        if notice.is_some() {
            tracing::warn!(
                target: "ideal_goggles::frontend",
                "frontend error reporting rate limit reached; suppressing duplicate entries"
            );
        }
        return None;
    }
    if let Some(suppressed) = notice {
        tracing::warn!(
            target: "ideal_goggles::frontend",
            suppressed,
            "resumed frontend error logging after throttling"
        );
    }
    Some(record_frontend_error(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempLogDir(PathBuf);

    impl TempLogDir {
        fn new(label: &str) -> Self {
            let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "ideal-goggles-log-test-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for TempLogDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn config_rejects_path_traversal_and_zero_limits() {
        let dir = PathBuf::from("/tmp/ig-test-unused");
        let mut cfg = LogConfig::new(&dir, "info");
        cfg.validate().expect("default config should be valid");

        cfg.file_name = "../escape.log".to_owned();
        assert!(cfg.validate().is_err());

        cfg.file_name = "sub/dir.log".to_owned();
        assert!(cfg.validate().is_err());

        cfg.file_name = "valid.log".to_owned();
        cfg.max_file_bytes = 0;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn rotating_writer_rotates_prunes_and_sets_private_mode() {
        let temp = TempLogDir::new("rotate");
        let mut cfg = LogConfig::new(&temp.0, "info");
        cfg.max_file_bytes = 20;
        cfg.max_rotated_files = 2;

        let mut writer = RotatingFileWriter::open(cfg.clone()).expect("open rotating writer");
        writer.write_all(b"012345678901234").expect("write 1 (15B)");
        writer
            .write_all(b"ABCDEFGHIJ")
            .expect("write 2 triggers rotate 1");
        writer
            .write_all(b"abcdefghijklmno")
            .expect("write 3 triggers rotate 2");
        writer
            .write_all(b"ZZZZZZZZZZ")
            .expect("write 4 prunes oldest");
        writer.flush().expect("flush");

        let active = fs::read_to_string(cfg.active_log_path()).expect("read active");
        let rot1 = fs::read_to_string(cfg.rotated_path(1)).expect("read .1");
        let rot2 = fs::read_to_string(cfg.rotated_path(2)).expect("read .2");
        let rot3 = cfg.rotated_path(3);

        assert_eq!(active, "ZZZZZZZZZZ");
        assert_eq!(rot1, "abcdefghijklmno");
        assert_eq!(rot2, "ABCDEFGHIJ");
        assert!(
            !rot3.exists(),
            "backups beyond max_rotated_files must be pruned"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = fs::metadata(cfg.active_log_path())
                .expect("stat active")
                .permissions()
                .mode()
                & 0o777;
            let dir_mode = fs::metadata(&temp.0)
                .expect("stat dir")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(file_mode, 0o600);
            assert_eq!(dir_mode, 0o700);
        }
    }

    #[test]
    fn rotating_writer_handles_oversized_single_write_and_zero_backups() {
        let temp = TempLogDir::new("oversize");
        let mut cfg = LogConfig::new(&temp.0, "info");
        cfg.max_file_bytes = 8;
        cfg.max_rotated_files = 0;

        let mut writer = RotatingFileWriter::open(cfg.clone()).expect("open");
        writer
            .write_all(b"1234567890ABCDEF")
            .expect("oversized write on empty file");
        writer
            .write_all(b"OK")
            .expect("second write truncates cleanly");
        writer.flush().expect("flush");

        assert_eq!(
            fs::read_to_string(cfg.active_log_path()).expect("read"),
            "OK"
        );
        assert!(!cfg.rotated_path(1).exists());
    }

    #[test]
    fn rate_limiter_throttles_bursts_and_recovers_after_window() {
        let limiter = FrontendErrorRateLimiter::new(2, Duration::from_secs(10));
        let start = Instant::now();

        assert_eq!(limiter.check_at(start), (true, None));
        assert_eq!(
            limiter.check_at(start + Duration::from_secs(1)),
            (true, None)
        );
        assert_eq!(
            limiter.check_at(start + Duration::from_secs(2)),
            (false, Some(1))
        );
        assert_eq!(
            limiter.check_at(start + Duration::from_secs(3)),
            (false, None)
        );
        assert_eq!(
            limiter.check_at(start + Duration::from_secs(11)),
            (true, Some(2))
        );
    }

    #[test]
    fn record_frontend_error_returns_sanitized_report() {
        let raw = FrontendErrorReport {
            level: LogLevel::Error,
            source: "route_error\r\nFAKE".to_owned(),
            route: "#/search\x1b[31m".to_owned(),
            message: "boom\nINFO forged line".to_owned(),
            detail: Some("trace\u{202e}spoof".to_owned()),
        };
        let sanitized = record_frontend_error(&raw);
        assert!(!sanitized.source.contains('\n'));
        assert!(!sanitized.source.contains('\r'));
        assert!(!sanitized.route.contains('\x1b'));
        assert!(!sanitized.message.contains('\n'));
        assert!(!sanitized.detail.unwrap_or_default().contains('\u{202e}'));
    }
}
