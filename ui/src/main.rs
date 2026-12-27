//! Leptos CSR frontend entry point for the Ideal Goggles desktop shell.

mod components;
mod tauri_bridge;
mod theme;

use components::{
    ModalDialog, PopoverPanel, SelectOption, StyledSelect, TabItem, Tabs, ToastController,
    ToastLevel, ToastRegion,
};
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

/// M1.4 launch screen showing live shell metadata, theme controls, accessible core
/// UI primitives, and honest native subsystem readiness.
#[component]
fn App() -> impl IntoView {
    let (state, set_state) = signal(LoadState::Loading);
    let (sample_selected, set_sample_selected) = signal(true);

    let toast_controller = ToastController::new();
    provide_context(toast_controller);

    let active_tab = RwSignal::new(0usize);
    let export_format = RwSignal::new("webp".to_owned());
    let dialog_open = RwSignal::new(false);
    let last_dialog_result = RwSignal::new("none".to_owned());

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

    let tab_items = vec![
        TabItem {
            id: "controls".to_owned(),
            label: "Select & Input".to_owned(),
        },
        TabItem {
            id: "overlays".to_owned(),
            label: "Dialog & Popover".to_owned(),
        },
        TabItem {
            id: "toasts".to_owned(),
            label: "Toasts".to_owned(),
        },
    ];

    let format_options = vec![
        SelectOption {
            value: "original".to_owned(),
            label: "Original file".to_owned(),
        },
        SelectOption {
            value: "jpeg".to_owned(),
            label: "JPEG (.jpg)".to_owned(),
        },
        SelectOption {
            value: "png".to_owned(),
            label: "PNG (.png)".to_owned(),
        },
        SelectOption {
            value: "webp".to_owned(),
            label: "WebP (.webp)".to_owned(),
        },
    ];

    let on_dialog_result = Callback::new(move |val: String| {
        let display = if val.is_empty() {
            "dismissed (Esc / backdrop)".to_owned()
        } else {
            val
        };
        last_dialog_result.set(display.clone());
        toast_controller.push(
            ToastLevel::Info,
            "Dialog Closed",
            format!("Result: {display}"),
        );
    });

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

            <section class="panel" aria-labelledby="primitives-heading">
                <div class="panel-header">
                    <h2 id="primitives-heading" class="panel-title">"Core UI Primitives"</h2>
                    <span class="tag">"M1.4 · Fixes D-15"</span>
                </div>

                <Tabs
                    aria_label="Core UI primitive previews"
                    id_prefix="m14-demo"
                    tabs=tab_items
                    active=active_tab
                >
                    <div hidden=move || active_tab.get() != 0>
                        <div class="ig-control-row">
                            <StyledSelect
                                id="demo-export-format"
                                name="export_format"
                                label="Export Format"
                                value=export_format
                                options=format_options
                            />
                        </div>
                        <p class="ig-inline-readout">
                            {move || format!("Selected value: {}", export_format.get())}
                        </p>
                    </div>

                    <div hidden=move || active_tab.get() != 1>
                        <div class="ig-control-row">
                            <button
                                type="button"
                                class="btn btn-signal"
                                on:click=move |_| dialog_open.set(true)
                            >
                                "Open Modal Dialog"
                            </button>
                            <PopoverPanel
                                id="demo-popover"
                                trigger_label="Open Popover"
                                title="Offline Guarantee"
                            >
                                <p class="ig-popover-text">
                                    "All overlays use native top-layer HTML APIs with zero external polyfills."
                                </p>
                            </PopoverPanel>
                        </div>
                        <p class="ig-inline-readout">
                            {move || format!("Last dialog result: {}", last_dialog_result.get())}
                        </p>
                    </div>

                    <div hidden=move || active_tab.get() != 2>
                        <div class="ig-control-row">
                            <button
                                type="button"
                                class="btn"
                                on:click=move |_| {
                                    toast_controller.push(
                                        ToastLevel::Success,
                                        "Ready",
                                        "Persistent manual popover notification queued.",
                                    );
                                }
                            >
                                "Show Success Toast"
                            </button>
                            <button
                                type="button"
                                class="btn"
                                on:click=move |_| {
                                    toast_controller.push(
                                        ToastLevel::Warning,
                                        "Notice",
                                        "Dismiss explicitly via Close button.",
                                    );
                                }
                            >
                                "Show Warning Toast"
                            </button>
                            <button
                                type="button"
                                class="btn btn-signal"
                                on:click=move |_| {
                                    toast_controller.push(
                                        ToastLevel::Error,
                                        "Action Failed",
                                        "Recoverable error notification example.",
                                    );
                                }
                            >
                                "Show Error Toast"
                            </button>
                        </div>
                    </div>
                </Tabs>

                <ModalDialog
                    id="demo-modal"
                    title="Confirm Action"
                    open=dialog_open
                    description_id="demo-modal-desc"
                    on_result=on_dialog_result
                    toast_controller=toast_controller
                >
                    <p id="demo-modal-desc">
                        "Native <dialog> via showModal(): focus stays contained, background scroll is contained where supported, and Escape returns focus to the trigger."
                    </p>
                </ModalDialog>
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
                "Local-only photo search rebuild · No cloud services · No telemetry · Slice M1.4"
            </footer>
        </main>

        <ToastRegion controller=toast_controller />
    }
}

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(App);
}
