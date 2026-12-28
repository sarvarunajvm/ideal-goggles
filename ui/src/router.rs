//! Minimal dependency-free hash router compatible with Tauri asset protocols.
//!
//! Avoids legacy `file://` root-relative `<a href="/settings">` breakage (`D-16`)
//! and ensures both `#/` and `#/search` map cleanly to [`AppRoute::Search`].

use ideal_goggles_domain::AppRoute;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "location"], getter, js_name = hash)]
    fn location_hash() -> String;

    #[wasm_bindgen(js_namespace = ["window", "location"], setter, js_name = hash)]
    fn set_location_hash(value: &str);

    #[wasm_bindgen(js_namespace = ["window"], js_name = addEventListener)]
    fn window_add_event_listener(event_type: &str, handler: &JsValue);

    #[wasm_bindgen(js_namespace = ["window"], js_name = removeEventListener)]
    fn window_remove_event_listener(event_type: &str, handler: &JsValue);
}

/// Reads the current route from `window.location.hash`.
#[must_use]
pub fn current_route() -> AppRoute {
    AppRoute::parse_hash(&location_hash())
}

/// Shared reactive navigation state synced with browser `hashchange` events.
#[derive(Clone, Copy)]
pub struct RouterState {
    route: RwSignal<AppRoute>,
}

impl RouterState {
    /// Initializes router state from the current hash and listens to `hashchange`.
    #[must_use]
    pub fn new() -> Self {
        let route = RwSignal::new(current_route());
        let cb = Closure::<dyn Fn(JsValue)>::new(move |_ev: JsValue| {
            route.set(current_route());
        });
        window_add_event_listener("hashchange", cb.as_ref());
        let stored_cb = StoredValue::new_local(cb);
        on_cleanup(move || {
            stored_cb.with_value(|closure| {
                window_remove_event_listener("hashchange", closure.as_ref());
            });
        });

        Self { route }
    }

    /// Reactive accessor for the active [`AppRoute`].
    #[must_use]
    pub fn route(self) -> AppRoute {
        self.route.get()
    }

    /// Navigates to the given route by updating `window.location.hash`.
    pub fn navigate(self, target: AppRoute) {
        set_location_hash(target.hash());
        self.route.set(target);
    }
}

impl Default for RouterState {
    fn default() -> Self {
        Self::new()
    }
}
