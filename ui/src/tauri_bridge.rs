//! Minimal typed bridge to Tauri v2's global `invoke` API without extra JS tooling.

use ideal_goggles_domain::{AppInfo, FrontendErrorReport};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = ["window", "__TAURI__", "core"], js_name = invoke)]
    async fn tauri_invoke(cmd: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__TAURI__", "core"], js_name = invoke)]
    async fn tauri_invoke_with_args(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

/// Checks whether Tauri's IPC global is injected in the current WebView.
#[must_use]
fn has_tauri_global() -> bool {
    let Some(window) = web_sys_window_global() else {
        return false;
    };
    !window.is_undefined() && !window.is_null()
}

fn web_sys_window_global() -> Option<JsValue> {
    let global = js_sys_global();
    let tauri = js_property(&global, "__TAURI__")?;
    let core = js_property(&tauri, "core")?;
    js_property(&core, "invoke")
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(thread_local_v2, js_name = globalThis)]
    static GLOBAL_THIS: JsValue;
}

fn js_sys_global() -> JsValue {
    GLOBAL_THIS.with(Clone::clone)
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Reflect, js_name = get)]
    fn reflect_get(target: &JsValue, key: &JsValue) -> JsValue;
}

fn js_property(target: &JsValue, name: &str) -> Option<JsValue> {
    if target.is_null() || target.is_undefined() {
        return None;
    }
    let val = reflect_get(target, &JsValue::from_str(name));
    if val.is_null() || val.is_undefined() {
        None
    } else {
        Some(val)
    }
}

/// Invokes the `get_app_info` command on the Tauri desktop shell.
///
/// Returns a descriptive error when launched outside Tauri instead of mocking data.
pub async fn invoke_get_app_info() -> Result<AppInfo, String> {
    if !has_tauri_global() {
        return Err(
            "window.__TAURI__.core.invoke is not available (browser-only preview)".to_owned(),
        );
    }
    let raw = tauri_invoke("get_app_info")
        .await
        .map_err(|err| format!("{err:?}"))?;
    serde_wasm_bindgen::from_value(raw).map_err(|err| format!("failed to decode AppInfo: {err}"))
}

#[derive(Serialize)]
struct ReportFrontendErrorArgs<'a> {
    report: &'a FrontendErrorReport,
}

/// Sends a sanitized frontend error report to the Tauri shell's rotating log appender.
///
/// Replaces legacy HTTP `POST /api/logs` (`D-16`). Returns `Err` cleanly in standalone
/// browser previews with zero network fallback.
pub async fn invoke_report_frontend_error(report: FrontendErrorReport) -> Result<(), String> {
    if !has_tauri_global() {
        return Err(
            "window.__TAURI__.core.invoke is not available (browser-only preview)".to_owned(),
        );
    }
    let sanitized = report.sanitized();
    let args = serde_wasm_bindgen::to_value(&ReportFrontendErrorArgs { report: &sanitized })
        .map_err(|err| format!("failed to encode FrontendErrorReport: {err}"))?;
    tauri_invoke_with_args("report_frontend_error", args)
        .await
        .map(|_| ())
        .map_err(|err| format!("{err:?}"))
}
