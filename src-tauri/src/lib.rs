//! Tauri v2 desktop application bootstrap and IPC wiring.

pub mod commands;

use ideal_goggles_core::init_logging;

/// Runs the Tauri v2 desktop shell.
///
/// # Panics
/// Panics if the underlying platform WebView runtime fails to initialize.
pub fn run() {
    if let Err(err) = init_logging("ideal_goggles=info,warn") {
        eprintln!("warning: {err}");
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        platform = std::env::consts::OS,
        offline_only = true,
        "starting Ideal Goggles desktop shell"
    );

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![commands::get_app_info])
        .run(tauri::generate_context!())
        .expect("error while running Ideal Goggles desktop shell");
}
