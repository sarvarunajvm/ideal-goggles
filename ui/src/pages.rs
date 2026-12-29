//! Honest M1.5 route views hosting live shell status, theme tokens, and UI primitives.
//!
//! No mocked photos, fake statistics, or fabricated log entries are rendered here.

use crate::components::{
    ModalDialog, PopoverPanel, SelectOption, StyledSelect, TabItem, Tabs, ToastController,
    ToastLevel,
};
use crate::router::RouterState;
use crate::shell::ShellLoadState;
use crate::theme::ThemeSelector;
use ideal_goggles_domain::{AppRoute, CapabilityState};
use leptos::prelude::*;

fn format_capability(state: CapabilityState) -> (&'static str, &'static str) {
    match state {
        CapabilityState::Ready => ("[●] READY", "state-ready"),
        CapabilityState::NotYetMigrated => ("[○] NOT YET MIGRATED", "state-pending"),
    }
}

/// Primary Search route view (`#/` and `#/search`).
#[component]
pub fn SearchView(
    /// Desktop shell metadata query state.
    shell_state: ReadSignal<ShellLoadState>,
    /// Callback to re-invoke `get_app_info`.
    on_refresh: Callback<()>,
    /// Router handle for cross-view navigation.
    router: RouterState,
) -> impl IntoView {
    view! {
        <section class="panel" aria-labelledby="search-heading">
            <div class="panel-header">
                <h1 id="search-heading" class="panel-title">"Search Workspace"</h1>
                <span class="tag">{format!("TARGET: {}", AppRoute::Search.target_slice())}</span>
            </div>
            <p class="ig-copy">
                "Local-only photo crawling, FTS5 text search, semantic CLIP search, and reverse image search are scheduled for Milestones M3–M4. No sample photos or simulated search results are shown."
            </p>
            <div class="ig-action-row">
                <button
                    type="button"
                    class="btn"
                    on:click=move |_| router.navigate(AppRoute::Stats)
                >
                    "Inspect Runtime Status"
                </button>
                <button
                    type="button"
                    class="btn"
                    on:click=move |_| router.navigate(AppRoute::Settings)
                >
                    "Open Theme & Primitives"
                </button>
            </div>
        </section>

        <RuntimeStatusCard shell_state=shell_state on_refresh=on_refresh />
    }
}

/// People route view (`#/people`).
#[component]
pub fn PeopleView() -> impl IntoView {
    view! {
        <section class="panel" aria-labelledby="people-heading">
            <div class="panel-header">
                <h1 id="people-heading" class="panel-title">"People & Face Search"</h1>
                <span class="tag">{format!("TARGET: {}", AppRoute::People.target_slice())}</span>
            </div>
            <div class="state-warning">
                <strong>"[▲] Disabled Until Biometric Controls Ship (M4.8–M4.10)"</strong>
                <p class="ig-copy">
                    "Face enrollment and recognition will require explicit opt-in consent and AEAD-encrypted vector storage backed by the OS keyring. Legacy unencrypted vectors are never activated automatically."
                </p>
            </div>
        </section>
    }
}

/// Library Statistics & Subsystem Readiness view (`#/stats`).
#[component]
pub fn StatsView(
    /// Desktop shell metadata query state.
    shell_state: ReadSignal<ShellLoadState>,
    /// Callback to re-invoke `get_app_info`.
    on_refresh: Callback<()>,
) -> impl IntoView {
    view! {
        <section class="panel" aria-labelledby="stats-heading">
            <div class="panel-header">
                <h1 id="stats-heading" class="panel-title">"Statistics & System Status"</h1>
                <span class="tag">{format!("TARGET: {}", AppRoute::Stats.target_slice())}</span>
            </div>
            <p class="ig-copy">
                "Photo, EXIF, embedding, and face counts appear once SQLite persistence ships in Milestone M2. Live desktop-shell identity and native crate migration status are shown below."
            </p>
        </section>

        <RuntimeStatusCard shell_state=shell_state on_refresh=on_refresh />
        <SubsystemTableCard shell_state=shell_state />
    }
}

/// Settings view hosting the M1.3 Theme & Visual Tokens and M1.4 Core UI Primitives.
#[component]
pub fn SettingsView(
    /// Explicit developer-mode toggle signal.
    dev_mode: RwSignal<bool>,
    /// Shared toast controller for interactive primitive verification.
    toast_controller: ToastController,
) -> impl IntoView {
    let (sample_selected, set_sample_selected) = signal(true);
    let active_tab = RwSignal::new(0usize);
    let export_format = RwSignal::new("webp".to_owned());
    let dialog_open = RwSignal::new(false);
    let last_dialog_result = RwSignal::new("none".to_owned());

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
        <section class="panel" aria-labelledby="settings-heading">
            <div class="panel-header">
                <h1 id="settings-heading" class="panel-title">"Settings & Diagnostics"</h1>
                <span class="tag">"M1.3–M1.5"</span>
            </div>
            <div class="ig-control-row">
                <button
                    type="button"
                    class="btn"
                    aria-pressed=move || dev_mode.get().to_string()
                    on:click=move |_| dev_mode.update(|on| *on = !*on)
                >
                    {move || if dev_mode.get() { "[■] Developer Mode On" } else { "[ ] Developer Mode Off" }}
                </button>
            </div>
            <p class="panel-note">
                "Developer mode exposes Deps and Logs routes explicitly without hidden clicks or hardcoded passcodes (fixes legacy D-18). Library folder persistence arrives in M2.1."
            </p>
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
    }
}

/// Developer-only Dependencies & Offline Models view (`#/dependencies`).
#[component]
pub fn DependenciesView(
    /// Desktop shell metadata query state.
    shell_state: ReadSignal<ShellLoadState>,
    /// Developer mode flag to guard direct hash navigation honestly.
    dev_mode: RwSignal<bool>,
) -> impl IntoView {
    view! {
        <section class="panel" aria-labelledby="deps-heading">
            <div class="panel-header">
                <h1 id="deps-heading" class="panel-title">"Dependencies & Offline Models"</h1>
                <span class="tag">"DEV ONLY"</span>
            </div>
            {move || {
                if dev_mode.get() {
                    view! {
                        <p class="ig-copy">
                            "Runtime package installation and silent model downloads are prohibited. Model pack verification will inspect local files only once M3.8 and M4.4 ship."
                        </p>
                    }
                    .into_any()
                } else {
                    view! {
                        <div class="state-warning">
                            <strong>"[▲] Developer Mode Off"</strong>
                            <p class="ig-copy">
                                "Enable Developer Mode from the status bar or Settings to inspect developer diagnostics."
                            </p>
                        </div>
                    }
                    .into_any()
                }
            }}
        </section>

        {move || {
            dev_mode
                .get()
                .then(|| view! { <SubsystemTableCard shell_state=shell_state /> })
        }}
    }
}

/// Developer-only Logs view (`#/logs`).
#[component]
pub fn LogsView(
    /// Developer mode flag to guard direct hash navigation honestly.
    dev_mode: RwSignal<bool>,
) -> impl IntoView {
    view! {
        <section class="panel" aria-labelledby="logs-heading">
            <div class="panel-header">
                <h1 id="logs-heading" class="panel-title">"Structured Logs"</h1>
                <span class="tag">{format!("TARGET: {}", AppRoute::Logs.target_slice())}</span>
            </div>
            {move || {
                if dev_mode.get() {
                    view! {
                        <p class="ig-copy">
                            "Rotating file-backed tracing logs (10 MiB × 10 backups, private Unix permissions) and the rate-limited, sanitized frontend error bridge are active in the desktop shell (M1.6). The paginated log viewer ships in M5.10; no placeholder log entries are fabricated."
                        </p>
                    }
                    .into_any()
                } else {
                    view! {
                        <div class="state-warning">
                            <strong>"[▲] Developer Mode Off"</strong>
                            <p class="ig-copy">
                                "Enable Developer Mode from the status bar or Settings to access Logs."
                            </p>
                        </div>
                    }
                    .into_any()
                }
            }}
        </section>
    }
}

#[component]
fn RuntimeStatusCard(
    shell_state: ReadSignal<ShellLoadState>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    view! {
        <section class="panel" aria-labelledby="runtime-heading">
            <div class="panel-header">
                <h2 id="runtime-heading" class="panel-title">"Runtime Status"</h2>
                <button
                    type="button"
                    class="btn"
                    disabled=move || matches!(shell_state.get(), ShellLoadState::Loading)
                    on:click=move |_| on_refresh.run(())
                >
                    "Refresh"
                </button>
            </div>

            {move || match shell_state.get() {
                ShellLoadState::Loading => view! {
                    <p class="state-loading" role="status">
                        <span class="state-loading-bar" aria-hidden="true"></span>
                        <span>"Querying desktop shell..."</span>
                    </p>
                }.into_any(),
                ShellLoadState::Error(message) => view! {
                    <div class="state-error" role="alert">
                        <strong>"[!] Desktop IPC unavailable: "</strong>
                        <span>{message}</span>
                    </div>
                }.into_any(),
                ShellLoadState::Loaded(info) => view! {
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
    }
}

#[component]
fn SubsystemTableCard(shell_state: ReadSignal<ShellLoadState>) -> impl IntoView {
    view! {
        <section class="panel" aria-labelledby="subsystems-heading">
            <div class="panel-header">
                <h2 id="subsystems-heading" class="panel-title">"Subsystem Migration State"</h2>
            </div>
            {move || match shell_state.get() {
                ShellLoadState::Loaded(info) => view! {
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
                ShellLoadState::Loading => view! {
                    <p class="state-pending">"Waiting for shell metadata..."</p>
                }.into_any(),
                ShellLoadState::Error(_) => view! {
                    <p class="state-pending">"Run inside the Tauri desktop shell to inspect native crate readiness."</p>
                }.into_any(),
            }}
        </section>
    }
}
