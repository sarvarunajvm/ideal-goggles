//! Leptos CSR frontend entry point for the Ideal Goggles desktop shell.

mod components;
mod pages;
mod router;
mod shell;
mod tauri_bridge;
mod theme;

use components::{ToastController, ToastRegion};
use ideal_goggles_domain::AppRoute;
use leptos::prelude::*;
use leptos::task::spawn_local;
use pages::{DependenciesView, LogsView, PeopleView, SearchView, SettingsView, StatsView};
use router::RouterState;
use shell::{AppHeader, RouteErrorFallback, ShellLoadState, StatusBar};

/// M1.5 desktop application shell combining hash routing, responsive header nav,
/// status bar, error boundary, toast region, and honest per-route views.
#[component]
fn App() -> impl IntoView {
    let router = RouterState::new();
    let toast_controller = ToastController::new();
    let dev_mode = RwSignal::new(false);
    let (shell_state, set_shell_state) = signal(ShellLoadState::Loading);

    provide_context(router);
    provide_context(toast_controller);

    let load_info = move || {
        set_shell_state.set(ShellLoadState::Loading);
        spawn_local(async move {
            match tauri_bridge::invoke_get_app_info().await {
                Ok(info) => set_shell_state.set(ShellLoadState::Loaded(info)),
                Err(err) => set_shell_state.set(ShellLoadState::Error(err)),
            }
        });
    };
    let on_refresh = Callback::new(move |()| load_info());

    Effect::new(move |_| load_info());

    view! {
        <div class="ig-app-shell">
            <AppHeader router=router dev_mode=dev_mode />

            <main class="ig-main">
                <ErrorBoundary
                    fallback=move |errors| view! {
                        <RouteErrorFallback errors=errors router=router />
                    }
                >
                    {move || match router.route() {
                        AppRoute::Search => view! {
                            <SearchView
                                shell_state=shell_state
                                on_refresh=on_refresh
                                router=router
                            />
                        }.into_any(),
                        AppRoute::People => view! { <PeopleView /> }.into_any(),
                        AppRoute::Stats => view! {
                            <StatsView
                                shell_state=shell_state
                                on_refresh=on_refresh
                            />
                        }.into_any(),
                        AppRoute::Settings => view! {
                            <SettingsView
                                dev_mode=dev_mode
                                toast_controller=toast_controller
                            />
                        }.into_any(),
                        AppRoute::Dependencies => view! {
                            <DependenciesView
                                shell_state=shell_state
                                dev_mode=dev_mode
                            />
                        }.into_any(),
                        AppRoute::Logs => view! {
                            <LogsView dev_mode=dev_mode />
                        }.into_any(),
                    }}
                </ErrorBoundary>
            </main>

            <StatusBar shell_state=shell_state router=router dev_mode=dev_mode />
        </div>

        <ToastRegion controller=toast_controller />
    }
}

fn install_panic_bridge() {
    thread_local! {
        static IN_PANIC_HOOK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    std::panic::set_hook(Box::new(|info| {
        console_error_panic_hook::hook(info);

        let reentered = IN_PANIC_HOOK.with(|flag| {
            let prev = flag.get();
            flag.set(true);
            prev
        });
        if reentered {
            return;
        }

        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()));
        let report = ideal_goggles_domain::FrontendErrorReport {
            level: ideal_goggles_domain::LogLevel::Error,
            source: "wasm_panic".to_owned(),
            route: router::current_route().hash().to_owned(),
            message: info.to_string(),
            detail: location,
        };
        spawn_local(async move {
            let _ = tauri_bridge::invoke_report_frontend_error(report).await;
        });

        IN_PANIC_HOOK.with(|flag| flag.set(false));
    }));
}

fn main() {
    install_panic_bridge();
    mount_to_body(App);
}
