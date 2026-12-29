//! Persistent application shell chrome: header navigation, status bar, and error fallback.

use crate::router::RouterState;
use ideal_goggles_domain::{AppInfo, AppRoute};
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

const NAV_MENU_ID: &str = "ig-primary-nav-menu";
const WIDE_NAV_QUERY: &str = "(min-width: 760px)";

#[wasm_bindgen]
extern "C" {
    type NavMediaQueryList;

    #[wasm_bindgen(method, getter)]
    fn matches(this: &NavMediaQueryList) -> bool;

    #[wasm_bindgen(method, js_name = addEventListener)]
    fn add_event_listener(this: &NavMediaQueryList, event_type: &str, handler: &JsValue);

    #[wasm_bindgen(method, js_name = removeEventListener)]
    fn remove_event_listener(this: &NavMediaQueryList, event_type: &str, handler: &JsValue);

    type NavElement;

    #[wasm_bindgen(method, js_name = setAttribute)]
    fn set_attribute(this: &NavElement, name: &str, value: &str);

    #[wasm_bindgen(method, js_name = removeAttribute)]
    fn remove_attribute(this: &NavElement, name: &str);

    #[wasm_bindgen(method, catch, js_name = hidePopover)]
    fn hide_popover(this: &NavElement) -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["document"], js_name = getElementById)]
    fn get_element_by_id(id: &str) -> Option<JsValue>;

    #[wasm_bindgen(js_namespace = ["window"], js_name = matchMedia)]
    fn match_media(query: &str) -> Option<NavMediaQueryList>;
}

/// Shell connection state derived from live `get_app_info` IPC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellLoadState {
    /// Initial or refreshed IPC query is in flight.
    Loading,
    /// Desktop shell responded with real [`AppInfo`].
    Loaded(AppInfo),
    /// IPC unavailable (e.g. standalone browser preview or shell error).
    Error(String),
}

fn nav_menu_element() -> Option<NavElement> {
    get_element_by_id(NAV_MENU_ID).map(|val| val.unchecked_into::<NavElement>())
}

fn sync_nav_popover_mode(is_wide: bool) {
    if let Some(menu) = nav_menu_element() {
        if is_wide {
            let _ = menu.hide_popover();
            menu.remove_attribute("popover");
        } else {
            menu.set_attribute("popover", "auto");
        }
    }
}

fn hide_nav_if_collapsed(is_wide: bool) {
    if !is_wide {
        if let Some(menu) = nav_menu_element() {
            let _ = menu.hide_popover();
        }
    }
}

/// Semantic `<header>` and single `<nav>` landmark shared across narrow and wide layouts.
///
/// Uses real `<a href="#/...">` links with `aria-current="page"` (never `role="tablist"`).
/// Below `760px`, the list acts as a native `popover="auto"` menu; at or above `760px`,
/// `popover` is removed so links render inline.
#[component]
pub fn AppHeader(
    /// Shared hash-router state.
    router: RouterState,
    /// Whether developer-only routes (`Deps`, `Logs`) are shown.
    dev_mode: RwSignal<bool>,
) -> impl IntoView {
    let is_wide = RwSignal::new(match_media(WIDE_NAV_QUERY).is_some_and(|mql| mql.matches()));

    Effect::new(move |_| {
        sync_nav_popover_mode(is_wide.get());

        if let Some(mql) = match_media(WIDE_NAV_QUERY) {
            let cb = Closure::<dyn Fn(JsValue)>::new(move |_ev: JsValue| {
                let wide = match_media(WIDE_NAV_QUERY).is_some_and(|list| list.matches());
                is_wide.set(wide);
                sync_nav_popover_mode(wide);
            });
            mql.add_event_listener("change", cb.as_ref());
            let mql_stored = StoredValue::new_local(mql);
            let cb_stored = StoredValue::new_local(cb);
            on_cleanup(move || {
                mql_stored.with_value(|list| {
                    cb_stored.with_value(|closure| {
                        list.remove_event_listener("change", closure.as_ref());
                    });
                });
            });
        }
    });

    view! {
        <header class=move || if is_wide.get() { "ig-header is-wide" } else { "ig-header" }>
            <div class="ig-header-inner">
                <a
                    class="ig-brand"
                    href=AppRoute::Search.hash()
                    on:click=move |ev| {
                        ev.prevent_default();
                        router.navigate(AppRoute::Search);
                        hide_nav_if_collapsed(is_wide.get_untracked());
                    }
                >
                    <span class="signal-dot" aria-hidden="true"></span>
                    <span class="ig-brand-name">"Ideal Goggles"</span>
                </a>

                <nav class="ig-nav" aria-label="Primary">
                    <button
                        type="button"
                        class="btn ig-nav-toggle"
                        popovertarget=NAV_MENU_ID
                        popovertargetaction="toggle"
                        aria-controls=NAV_MENU_ID
                    >
                        <span aria-hidden="true">"[≡]"</span>
                        <span>"Menu"</span>
                    </button>

                    <ul id=NAV_MENU_ID class="ig-nav-list" popover="auto">
                        {move || {
                            AppRoute::visible_routes(dev_mode.get())
                                .iter()
                                .copied()
                                .map(|route| {
                                    view! {
                                        <li>
                                            <a
                                                class="ig-nav-link"
                                                href=route.hash()
                                                aria-current=move || {
                                                    (router.route() == route).then_some("page")
                                                }
                                                on:click=move |ev| {
                                                    ev.prevent_default();
                                                    router.navigate(route);
                                                    hide_nav_if_collapsed(is_wide.get_untracked());
                                                }
                                            >
                                                {route.label()}
                                            </a>
                                        </li>
                                    }
                                })
                                .collect_view()
                        }}
                    </ul>
                </nav>
            </div>
        </header>
    }
}

/// Persistent technical status bar with real shell state and explicit dev-mode toggle.
///
/// Replaces the legacy hidden 6-click / hardcoded `'1996'` passcode flow (`D-18`)
/// with a plain, keyboard-accessible button.
#[component]
pub fn StatusBar(
    /// Current IPC connection status from `get_app_info`.
    shell_state: ReadSignal<ShellLoadState>,
    /// Active client-side route.
    router: RouterState,
    /// Explicit developer-mode toggle signal.
    dev_mode: RwSignal<bool>,
) -> impl IntoView {
    let conn_label = move || match shell_state.get() {
        ShellLoadState::Loading => ("[…] CONNECTING", "state-pending"),
        ShellLoadState::Loaded(_) => ("[●] SHELL READY", "state-ready"),
        ShellLoadState::Error(_) => ("[!] IPC OFFLINE", "state-warn"),
    };

    view! {
        <footer class="ig-statusbar">
            <div class="ig-status-group" role="status" aria-live="polite">
                <span class=move || conn_label().1>{move || conn_label().0}</span>
                <span class="ig-status-sep" aria-hidden="true">"|"</span>
                <span class="state-pending">"OFFLINE-ONLY"</span>
                <span class="ig-status-sep" aria-hidden="true">"|"</span>
                <span class="state-pending tabular">
                    {move || format!("VIEW: {}", router.route().label().to_ascii_uppercase())}
                </span>
            </div>

            <div class="ig-status-group">
                <button
                    type="button"
                    class="btn ig-status-btn"
                    aria-pressed=move || dev_mode.get().to_string()
                    on:click=move |_| dev_mode.update(|on| *on = !*on)
                >
                    {move || if dev_mode.get() { "[■] DEV MODE" } else { "[ ] DEV MODE" }}
                </button>
            </div>
        </footer>
    }
}

/// Theme-aware error boundary fallback view (replaces legacy light-only `RouteErrorBoundary`).
#[component]
pub fn RouteErrorFallback(
    /// Reactive error list supplied by Leptos `<ErrorBoundary>`.
    errors: ArcRwSignal<Errors>,
    /// Router handle for recovering back to Search.
    router: RouterState,
) -> impl IntoView {
    let last_reported = StoredValue::new_local(String::new());
    let errors_for_log = errors.clone();
    Effect::new(move |_| {
        let joined = errors_for_log
            .get()
            .into_iter()
            .map(|(_key, err)| err.to_string())
            .collect::<Vec<_>>()
            .join(" | ");
        if joined.is_empty() {
            return;
        }
        let already_sent = last_reported.with_value(|prev| *prev == joined);
        if already_sent {
            return;
        }
        last_reported.set_value(joined.clone());
        let report = ideal_goggles_domain::FrontendErrorReport {
            level: ideal_goggles_domain::LogLevel::Error,
            source: "route_error_boundary".to_owned(),
            route: router.route().hash().to_owned(),
            message: joined,
            detail: None,
        };
        leptos::task::spawn_local(async move {
            let _ = crate::tauri_bridge::invoke_report_frontend_error(report).await;
        });
    });

    let errors_home = errors.clone();
    let go_home = move |_| {
        errors_home.set(Errors::default());
        router.navigate(AppRoute::Search);
    };
    let errors_retry = errors.clone();
    let retry = move |_| {
        errors_retry.set(Errors::default());
    };

    view! {
        <section class="panel" role="alert" aria-labelledby="route-err-title">
            <div class="panel-header">
                <h1 id="route-err-title" class="panel-title">"[!] View Render Error"</h1>
            </div>
            <div class="state-error">
                <p>"The current view encountered a rendering error."</p>
                <ul class="ig-err-list">
                    {move || {
                        errors
                            .get()
                            .into_iter()
                            .map(|(_key, err)| view! { <li>{err.to_string()}</li> })
                            .collect_view()
                    }}
                </ul>
            </div>
            <div class="ig-action-row">
                <button type="button" class="btn btn-signal" on:click=go_home>
                    "Go to Search"
                </button>
                <button type="button" class="btn" on:click=retry>
                    "Retry View"
                </button>
            </div>
        </section>
    }
}
