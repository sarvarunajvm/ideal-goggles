//! CSP-safe light/dark/system theme preference management and selector component.

use ideal_goggles_domain::ThemePreference;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

const STORAGE_KEY: &str = "ig-color-scheme";
const MEDIA_DARK_QUERY: &str = "(prefers-color-scheme: dark)";

#[wasm_bindgen]
extern "C" {
    type MediaQueryList;

    #[wasm_bindgen(method, getter)]
    fn matches(this: &MediaQueryList) -> bool;

    #[wasm_bindgen(method, js_name = addEventListener)]
    fn add_event_listener(this: &MediaQueryList, event_type: &str, handler: &JsValue);

    #[wasm_bindgen(method, js_name = removeEventListener)]
    fn remove_event_listener(this: &MediaQueryList, event_type: &str, handler: &JsValue);

    #[wasm_bindgen(catch, js_namespace = ["localStorage"], js_name = getItem)]
    fn storage_get_item(key: &str) -> Result<Option<String>, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["localStorage"], js_name = setItem)]
    fn storage_set_item(key: &str, value: &str) -> Result<(), JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["localStorage"], js_name = removeItem)]
    fn storage_remove_item(key: &str) -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = ["document"], js_name = querySelector)]
    fn query_selector(selector: &str) -> Option<JsValue>;

    #[wasm_bindgen(js_namespace = ["window"], js_name = matchMedia)]
    fn match_media(query: &str) -> Option<MediaQueryList>;

    #[wasm_bindgen(js_namespace = ["window"], js_name = addEventListener)]
    fn window_add_event_listener(event_type: &str, handler: &JsValue);

    #[wasm_bindgen(js_namespace = ["window"], js_name = removeEventListener)]
    fn window_remove_event_listener(event_type: &str, handler: &JsValue);

    #[wasm_bindgen(js_namespace = Reflect, js_name = get)]
    fn reflect_get(target: &JsValue, key: &JsValue) -> JsValue;

    #[wasm_bindgen(js_namespace = Reflect, js_name = set)]
    fn reflect_set(target: &JsValue, key: &JsValue, value: &JsValue) -> bool;
}

fn read_stored_preference() -> ThemePreference {
    let raw = storage_get_item(STORAGE_KEY).ok().flatten();
    ThemePreference::from_storage(raw.as_deref())
}

fn apply_meta_content(pref: ThemePreference) {
    if let Some(meta) = query_selector("meta[name=\"color-scheme\"]") {
        let _ = reflect_set(
            &meta,
            &JsValue::from_str("content"),
            &JsValue::from_str(pref.meta_content()),
        );
    }
}

fn persist_preference(pref: ThemePreference) {
    match pref.storage_value() {
        Some(value) => {
            let _ = storage_set_item(STORAGE_KEY, value);
        }
        None => {
            let _ = storage_remove_item(STORAGE_KEY);
        }
    }
    apply_meta_content(pref);
}

fn system_prefers_dark() -> bool {
    match_media(MEDIA_DARK_QUERY).is_some_and(|mql| mql.matches())
}

fn storage_event_is_theme_key(event: &JsValue) -> bool {
    match reflect_get(event, &JsValue::from_str("key")).as_string() {
        Some(key) => key == STORAGE_KEY,
        // `key === null` means localStorage.clear() fired in another window.
        None => true,
    }
}

/// Three-state (`System` / `Light` / `Dark`) accessible color-scheme selector.
///
/// Reflects explicit overrides into `<meta name="color-scheme">` and removes the
/// `localStorage` entry when returning to `System`. Never deletes a stored override
/// when the OS preference shifts to match it.
#[component]
pub fn ThemeSelector() -> impl IntoView {
    let (preference, set_preference) = signal(read_stored_preference());
    let (os_dark, set_os_dark) = signal(system_prefers_dark());

    Effect::new(move |_| {
        apply_meta_content(preference.get());

        // Track OS color-scheme changes for the "System (Light/Dark)" label.
        if let Some(mql) = match_media(MEDIA_DARK_QUERY) {
            let cb = Closure::<dyn Fn(JsValue)>::new(move |_ev: JsValue| {
                set_os_dark.set(system_prefers_dark());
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

        // Keep multiple windows synchronized when storage changes.
        let storage_cb = Closure::<dyn Fn(JsValue)>::new(move |ev: JsValue| {
            if storage_event_is_theme_key(&ev) {
                let next = read_stored_preference();
                apply_meta_content(next);
                set_preference.set(next);
            }
        });
        window_add_event_listener("storage", storage_cb.as_ref());
        let storage_cb = StoredValue::new_local(storage_cb);
        on_cleanup(move || {
            storage_cb.with_value(|closure| {
                window_remove_event_listener("storage", closure.as_ref());
            });
        });
    });

    let choose = move |next: ThemePreference| {
        persist_preference(next);
        set_preference.set(next);
    };

    let system_label = move || {
        if os_dark.get() {
            "System (Dark)"
        } else {
            "System (Light)"
        }
    };

    view! {
        <div
            class="segment-group"
            role="group"
            aria-label="Color theme preference"
        >
            <button
                type="button"
                class="segment-btn"
                aria-pressed=move || (preference.get() == ThemePreference::System).to_string()
                on:click=move |_| choose(ThemePreference::System)
            >
                {system_label}
            </button>
            <button
                type="button"
                class="segment-btn"
                aria-pressed=move || (preference.get() == ThemePreference::Light).to_string()
                on:click=move |_| choose(ThemePreference::Light)
            >
                "Light"
            </button>
            <button
                type="button"
                class="segment-btn"
                aria-pressed=move || (preference.get() == ThemePreference::Dark).to_string()
                on:click=move |_| choose(ThemePreference::Dark)
            >
                "Dark"
            </button>
        </div>
    }
}
