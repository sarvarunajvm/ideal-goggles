//! Leptos CSR frontend entry point for the Ideal Goggles desktop shell.

mod tauri_bridge;
mod theme;

use ideal_goggles_domain::{AppInfo, CapabilityState};
use leptos::prelude::*;
use leptos::task::spawn_local;
use theme::ThemeSelector;

#[derive(Clone, Debug, PartialEq, Eq)]
enum LoadState {
    Loading,
    Loaded(AppInfo),
    Error(String),
}

fn format_capability(state: CapabilityState) -> (&'static str, &'static str) {
    match state {
        CapabilityState::Ready => ("[●] READY", "state-ready"),
        CapabilityState::NotYetMigrated => ("[○] NOT YET MIGRATED", "state-pending"),
    }
}

/// M1.3 launch screen showing live shell metadata, honest subsystem status,
/// and the verified technical-display visual system / theme selector.
#[component]
fn App() -> impl IntoView {
    let (state, set_state) = signal(LoadState::Loading);
    let (sample_selected, set_sample_selected) = signal(true);

    let load_info = move || {
        set_state.set(LoadState::Loading);
        spawn_local(async move {
            match tauri_bridge::invoke_get_app_info().await {
                Ok(info) => set_state.set(LoadState::Loaded(info)),
                Err(err) => set_state.set(LoadState::Error(err)),
            }
        });
    };

    Effect::new(move |_| load_info());

    view! {
        <main class="shell">
            <header class="topbar">
                <div class="brand">
                    <span class="signal-dot" aria-hidden="true"></span>
                    <h1 class="title">"Ideal Goggles"</h1>
                </div>
                <span class="tag">"Rust · Tauri · Leptos"</span>
            </header>

            <section class="panel" aria-labelledby="runtime-heading">
                <div class="panel-header">
                    <h2 id="runtime-heading" class="panel-title">"Runtime Status"</h2>
                    <button
                        type="button"
                        class="btn"
                        disabled=move || matches!(state.get(), LoadState::Loading)
                        on:click=move |_| load_info()
                    >
                        "Refresh"
                    </button>
                </div>

                {move || match state.get() {
                    LoadState::Loading => view! {
                        <p class="state-loading" role="status">
                            <span class="state-loading-bar" aria-hidden="true"></span>
                            <span>"Querying desktop shell..."</span>
                        </p>
                    }.into_any(),
                    LoadState::Error(message) => view! {
                        <div class="state-error" role="alert">
                            <strong>"[!] Desktop IPC unavailable: "</strong>
                            <span>{message}</span>
                        </div>
                    }.into_any(),
                    LoadState::Loaded(info) => view! {
                        <div class="metrics">
                            <div class="metric">
                                <div class="metric-label">"Version"</div>
                                <div class="metric-value">{info.version}</div>
                            </div>
                            <div class="metric">
                                <div class="metric-label">"Platform"</div>
                                <div class="metric-value">{info.platform}</div>
                            </div>
                            <div class="metric">
                                <div class="metric-label">"Offline Only"</div>
                                <div class="metric-value">{if info.offline_only { "TRUE" } else { "FALSE" }}</div>
                            </div>
                            <div class="metric">
                                <div class="metric-label">"Telemetry"</div>
                                <div class="metric-value">{if info.telemetry_enabled { "ENABLED" } else { "DISABLED" }}</div>
                            </div>
                            <div class="metric">
                                <div class="metric-label">"Milestone"</div>
                                <div class="metric-value">{info.milestone}</div>
                            </div>
                        </div>
                    }.into_any(),
                }}
            </section>

            <section class="panel" aria-labelledby="theme-heading">
                <div class="panel-header">
                    <h2 id="theme-heading" class="panel-title">"Theme & Visual Tokens"</h2>
                    <ThemeSelector />
                </div>

                <div class="token-grid" aria-label="Surface and accent tokens">
                    <div class="swatch">
                        <div class="swatch-chip swatch-surface" aria-hidden="true"></div>
                        <div class="swatch-meta">"Surface"</div>
                    </div>
                    <div class="swatch">
                        <div class="swatch-chip swatch-panel" aria-hidden="true"></div>
                        <div class="swatch-meta">"Panel"</div>
                    </div>
                    <div class="swatch">
                        <div class="swatch-chip swatch-ink" aria-hidden="true"></div>
                        <div class="swatch-meta">"Ink"</div>
                    </div>
                    <div class="swatch">
                        <div class="swatch-chip swatch-signal" aria-hidden="true"></div>
                        <div class="swatch-meta">"Signal Accent"</div>
                    </div>
                </div>

                <div class="state-row" aria-label="Interactive control states">
                    <button
                        type="button"
                        class="btn"
                        aria-pressed=move || sample_selected.get().to_string()
                        on:click=move |_| set_sample_selected.update(|v| *v = !*v)
                    >
                        {move || if sample_selected.get() { "[■] Selected" } else { "[ ] Default" }}
                    </button>
                    <button type="button" class="btn" disabled=true>
                        "Disabled"
                    </button>
                    <span class="state-badge state-badge-ready">"[●] Ready"</span>
                    <span class="state-badge state-badge-warn">"[▲] Warning"</span>
                    <span class="state-badge state-badge-error">"[!] Error"</span>
                    <span class="state-badge">"[○] Pending"</span>
                </div>

                <p class="panel-note">
                    "System monospace typography · Sparse dot-grid · WCAG AA contrast · Reduced-motion opt-in · Forced-colors fallbacks"
                </p>
            </section>

            <section class="panel" aria-labelledby="subsystems-heading">
                <div class="panel-header">
                    <h2 id="subsystems-heading" class="panel-title">"Subsystem Migration State"</h2>
                </div>
                {move || match state.get() {
                    LoadState::Loaded(info) => view! {
                        <table class="status-table">
                            <thead>
                                <tr>
                                    <th scope="col">"Crate"</th>
                                    <th scope="col">"State"</th>
                                    <th scope="col">"Target Slice"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {info.subsystems.into_iter().map(|sub| {
                                    let (label, css) = format_capability(sub.state);
                                    view! {
                                        <tr>
                                            <td>{sub.name}</td>
                                            <td class=css>{label}</td>
                                            <td class="tabular">{sub.target_slice}</td>
                                        </tr>
                                    }
                                }).collect_view()}
                            </tbody>
                        </table>
                    }.into_any(),
                    LoadState::Loading => view! {
                        <p class="state-pending">"Waiting for shell metadata..."</p>
                    }.into_any(),
                    LoadState::Error(_) => view! {
                        <p class="state-pending">"Run inside the Tauri desktop shell to inspect native crate readiness."</p>
                    }.into_any(),
                }}
            </section>

            <footer class="footer">
                "Local-only photo search rebuild · No cloud services · No telemetry · Slice M1.3"
            </footer>
        </main>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(App);
}
