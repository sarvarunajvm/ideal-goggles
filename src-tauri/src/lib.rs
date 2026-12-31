//! Tauri v2 desktop application bootstrap and IPC wiring.

pub mod commands;

use ideal_goggles_core::{
    init_file_logging, init_logging, ConfigStore, FrontendErrorRateLimiter, LogConfig,
    DEFAULT_CONFIG_FILE_NAME,
};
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

            let managed_config = match app.path().app_config_dir() {
                Ok(cfg_dir) => {
                    let cfg_path = cfg_dir.join(DEFAULT_CONFIG_FILE_NAME);
                    match ConfigStore::load_or_default(&cfg_path) {
                        Ok(store) => {
                            tracing::info!(
                                roots_count = store.get().roots.len(),
                                "loaded local configuration store"
                            );
                            commands::ManagedConfig::ready(store)
                        }
                        Err(err) => {
                            tracing::error!(
                                error = %err,
                                "configuration load failed; existing file left untouched"
                            );
                            commands::ManagedConfig::unavailable(err.to_string())
                        }
                    }
                }
                Err(err) => {
                    tracing::error!(error = %err, "app_config_dir unavailable");
                    commands::ManagedConfig::unavailable(err.to_string())
                }
            };
            app.manage(managed_config);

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
            commands::report_frontend_error,
            commands::get_config,
            commands::update_config,
            commands::set_library_roots,
            commands::remove_library_root,
            commands::reset_config
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ideal Goggles desktop shell");
}
