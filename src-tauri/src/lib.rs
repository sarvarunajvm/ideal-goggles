//! Tauri v2 desktop application bootstrap and IPC wiring.

pub mod commands;

use ideal_goggles_core::{init_file_logging, init_logging, FrontendErrorRateLimiter, LogConfig};
use tauri::Manager;

const DEFAULT_LOG_FILTER: &str = "ideal_goggles=info,warn";

/// Runs the Tauri v2 desktop shell.
///
/// # Panics
/// Panics if the underlying platform WebView runtime fails to initialize.
pub fn run() {
    tauri::Builder::default()
        .manage(FrontendErrorRateLimiter::default())
        .setup(|app| {
            let file_ready = match app.path().app_log_dir() {
                Ok(log_dir) => {
                    let config = LogConfig::new(log_dir, DEFAULT_LOG_FILTER);
                    match init_file_logging(&config) {
                        Ok(handle) => {
                            if handle.file_enabled() {
                                tracing::info!(
                                    file_logging = true,
                                    "initialized rotating local file logger"
                                );
                            }
                            true
                        }
                        Err(err) => {
                            eprintln!(
                                "warning: file logging unavailable ({err}); falling back to stderr"
                            );
                            false
                        }
                    }
                }
                Err(err) => {
                    eprintln!("warning: app_log_dir unavailable ({err}); falling back to stderr");
                    false
                }
            };

            if !file_ready {
                if let Err(err) = init_logging(DEFAULT_LOG_FILTER) {
                    eprintln!("warning: {err}");
                }
            }

            tracing::info!(
                version = env!("CARGO_PKG_VERSION"),
                platform = std::env::consts::OS,
                offline_only = true,
                "starting Ideal Goggles desktop shell"
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::report_frontend_error
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ideal Goggles desktop shell");
}
