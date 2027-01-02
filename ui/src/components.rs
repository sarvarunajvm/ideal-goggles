//! Accessible core UI primitives built on native HTML APIs and `tokens.css`.
//!
//! Fixes legacy defect `D-15` (DIY `dialog.tsx`/`select.tsx` without focus traps,
//! keyboard navigation, or displayed selected value). Zero external JS polyfills.

use leptos::ev::{KeyboardEvent, PointerEvent};
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[wasm_bindgen]
extern "C" {
    type RawDialog;

    #[wasm_bindgen(method, getter)]
    fn open(this: &RawDialog) -> bool;

    #[wasm_bindgen(method, getter, js_name = returnValue)]
    fn return_value(this: &RawDialog) -> String;

    #[wasm_bindgen(method, setter, js_name = returnValue)]
    fn set_return_value(this: &RawDialog, value: &str);

    #[wasm_bindgen(method, js_name = showModal)]
    fn show_modal(this: &RawDialog);

    #[wasm_bindgen(method)]
    fn close(this: &RawDialog);

    #[wasm_bindgen(method, js_name = getBoundingClientRect)]
    fn bounding_rect(this: &RawDialog) -> RawDomRect;

    type RawDomRect;

    #[wasm_bindgen(method, getter)]
    fn left(this: &RawDomRect) -> f64;

    #[wasm_bindgen(method, getter)]
    fn right(this: &RawDomRect) -> f64;

    #[wasm_bindgen(method, getter)]
    fn top(this: &RawDomRect) -> f64;

    #[wasm_bindgen(method, getter)]
    fn bottom(this: &RawDomRect) -> f64;

    type RawPopover;

    #[wasm_bindgen(method, catch, js_name = showPopover)]
    fn show_popover(this: &RawPopover) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch, js_name = hidePopover)]
    fn hide_popover(this: &RawPopover) -> Result<(), JsValue>;

    type RawElement;

    #[wasm_bindgen(method)]
    fn focus(this: &RawElement);

    #[wasm_bindgen(js_namespace = ["document"], js_name = getElementById)]
    fn get_element_by_id(id: &str) -> Option<JsValue>;

    #[wasm_bindgen(thread_local_v2, js_namespace = ["window"], js_name = "HTMLDialogElement")]
    static HTML_DIALOG_ELEMENT: JsValue;

    #[wasm_bindgen(js_namespace = Reflect, js_name = has)]
    fn reflect_has(target: &JsValue, key: &JsValue) -> bool;

    #[wasm_bindgen(js_namespace = Reflect, js_name = get)]
    fn reflect_get(target: &JsValue, key: &JsValue) -> JsValue;
}

fn dialog_by_id(id: &str) -> Option<RawDialog> {
    get_element_by_id(id).map(|val| val.unchecked_into::<RawDialog>())
}

fn popover_by_id(id: &str) -> Option<RawPopover> {
    get_element_by_id(id).map(|val| val.unchecked_into::<RawPopover>())
}

fn focus_by_id(id: &str) {
    if let Some(el) = get_element_by_id(id) {
        el.unchecked_into::<RawElement>().focus();
    }
}

fn supports_closed_by() -> bool {
    let proto = HTML_DIALOG_ELEMENT.with(|ctor| reflect_get(ctor, &JsValue::from_str("prototype")));
    if proto.is_undefined() || proto.is_null() {
        return false;
    }
    reflect_has(&proto, &JsValue::from_str("closedBy"))
}

fn pointer_outside_dialog(ev: &PointerEvent, dialog: &RawDialog) -> bool {
    let rect = dialog.bounding_rect();
    let x = f64::from(ev.client_x());
    let y = f64::from(ev.client_y());
    x < rect.left() || x > rect.right() || y < rect.top() || y > rect.bottom()
}

/// Option entry for [`StyledSelect`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    /// Submitted/bound option value.
    pub value: String,
    /// Human-readable option label.
    pub label: String,
}

/// Tab descriptor for [`Tabs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabItem {
    /// Stable tab identifier.
    pub id: String,
    /// Visible tab button label.
    pub label: String,
}

/// Severity level for [`ToastItem`], always paired with a non-color text glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    /// Informational message.
    Info,
    /// Confirmation / success message.
    Success,
    /// Non-blocking warning.
    Warning,
    /// Recoverable error notification.
    Error,
}

impl ToastLevel {
    /// Text-safe badge prefix so state is never conveyed by color alone.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Info => "[i]",
            Self::Success => "[●]",
            Self::Warning => "[▲]",
            Self::Error => "[!]",
        }
    }

    /// CSS modifier class consuming semantic design tokens.
    #[must_use]
    pub const fn css_class(self) -> &'static str {
        match self {
            Self::Info => "ig-toast ig-toast-info",
            Self::Success => "ig-toast ig-toast-success",
            Self::Warning => "ig-toast ig-toast-warning",
            Self::Error => "ig-toast ig-toast-error",
        }
    }
}

/// Single persistent toast notification payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastItem {
    /// Monotonic identifier used for keying and dismissal.
    pub id: u64,
    /// Short uppercase heading.
    pub title: String,
    /// Descriptive message body.
    pub message: String,
    /// Severity determining glyph prefix and border token.
    pub level: ToastLevel,
}

/// Reactive notification state shared via Leptos context.
///
/// Suppresses surfacing new background toasts while a modal `<dialog>` is open,
/// queuing them until the modal closes so announcements are never buried behind
/// an inert backdrop.
#[derive(Clone, Copy)]
pub struct ToastController {
    items: RwSignal<Vec<ToastItem>>,
    queued: RwSignal<Vec<ToastItem>>,
    next_id: RwSignal<u64>,
    announcement: RwSignal<String>,
    open_modals: RwSignal<usize>,
    return_focus_id: RwSignal<Option<String>>,
}

impl ToastController {
    /// Creates a new isolated toast notification store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            items: RwSignal::new(Vec::new()),
            queued: RwSignal::new(Vec::new()),
            next_id: RwSignal::new(1),
            announcement: RwSignal::new(String::new()),
            open_modals: RwSignal::new(0),
            return_focus_id: RwSignal::new(None),
        }
    }

    /// Enqueues a persistent toast notification (or defers while a modal is open).
    pub fn push(&self, level: ToastLevel, title: impl Into<String>, message: impl Into<String>) {
        let id = self.next_id.get_untracked();
        self.next_id.set(id + 1);
        let item = ToastItem {
            id,
            title: title.into(),
            message: message.into(),
            level,
        };

        if self.open_modals.get_untracked() > 0 {
            self.queued.update(|q| q.push(item));
            return;
        }
        self.show_item(item);
    }

    fn show_item(&self, item: ToastItem) {
        let announce_text = format!("{} {}: {}", item.level.prefix(), item.title, item.message);
        self.items.update(|list| {
            // Bound visible stack to 5 persistent items so small viewports remain usable.
            if list.len() >= 5 {
                let oldest = list.remove(0);
                if let Some(pop) = popover_by_id(&format!("ig-toast-{}", oldest.id)) {
                    pop.hide_popover().ok();
                }
            }
            list.push(item);
        });
        self.announcement.set(announce_text);
    }

    /// Dismisses a toast and moves focus to the next toast or prior trigger.
    pub fn dismiss(&self, id: u64) {
        if let Some(pop) = popover_by_id(&format!("ig-toast-{id}")) {
            pop.hide_popover().ok();
        }
        let mut next_focus: Option<String> = None;
        self.items.update(|list| {
            if let Some(idx) = list.iter().position(|t| t.id == id) {
                list.remove(idx);
                if let Some(neighbor) = list.get(idx).or_else(|| list.last()) {
                    next_focus = Some(format!("ig-toast-close-{}", neighbor.id));
                }
            }
        });
        if let Some(target) = next_focus.or_else(|| self.return_focus_id.get_untracked()) {
            focus_by_id(&target);
        }
    }

    /// Tracks an open modal `<dialog>` so background toasts are deferred.
    pub fn modal_opened(&self) {
        self.open_modals.update(|count| *count += 1);
    }

    /// Marks a modal `<dialog>` closed and flushes deferred toasts once none remain open.
    pub fn modal_closed(&self) {
        let remaining = {
            let mut next = 0usize;
            self.open_modals.update(|count| {
                *count = count.saturating_sub(1);
                next = *count;
            });
            next
        };
        if remaining == 0 {
            let pending = std::mem::take(&mut *self.queued.write());
            for item in pending {
                self.show_item(item);
            }
        }
    }
}

impl Default for ToastController {
    fn default() -> Self {
        Self::new()
    }
}

/// Persistent manual-popover notification stack with live-region announcement fallback.
#[component]
pub fn ToastRegion(controller: ToastController) -> impl IntoView {
    Effect::new(move |_| {
        let snapshot = controller.items.get();
        for item in snapshot {
            if let Some(pop) = popover_by_id(&format!("ig-toast-{}", item.id)) {
                let _ = pop.show_popover();
            }
        }
    });

    view! {
        <div
            class="ig-toast-region"
            role="region"
            aria-label="Notifications"
        >
            <p class="sr-only">"Screen reader announcements"</p>
            <div class="sr-only" aria-live="polite" aria-atomic="true">
                {move || controller.announcement.get()}
            </div>
            <For
                each=move || controller.items.get()
                key=|item| item.id
                children=move |item| {
                    let id = item.id;
                    let dom_id = format!("ig-toast-{id}");
                    let close_id = format!("ig-toast-close-{id}");
                    view! {
                        <div
                            id=dom_id
                            class=item.level.css_class()
                            popover="manual"
                        >
                            <div class="ig-toast-body">
                                <span class="ig-toast-title">
                                    {format!("{} {}", item.level.prefix(), item.title)}
                                </span>
                                <span class="ig-toast-message">{item.message}</span>
                            </div>
                            <button
                                id=close_id
                                type="button"
                                class="btn"
                                aria-label=format!("Dismiss notification: {}", item.title)
                                on:click=move |_| controller.dismiss(id)
                            >
                                "Close"
                            </button>
                        </div>
                    }
                }
            />
        </div>
    }
}

/// Native modal `<dialog>` wrapper using `showModal()`.
///
/// Omits redundant `role="dialog"`, `aria-modal`, manual focus traps, and root
/// scroll locking because `showModal()` provides those natively. Reads and clears
/// `dialog.returnValue` on `close` to prevent stale values after Escape dismissal.
#[component]
pub fn ModalDialog(
    /// Unique DOM identifier for the `<dialog>` element.
    id: &'static str,
    /// Accessible heading displayed at level `<h1>` inside the modal.
    title: &'static str,
    /// Controlled open signal toggled by the caller.
    open: RwSignal<bool>,
    /// Optional description element ID for `aria-describedby`.
    #[prop(optional)]
    description_id: Option<&'static str>,
    /// Optional callback invoked with the close button's `returnValue` (empty string on Escape/backdrop).
    #[prop(optional)]
    on_result: Option<Callback<String>>,
    /// Optional toast controller so background toasts are deferred while open.
    #[prop(optional)]
    toast_controller: Option<ToastController>,
    /// Main dialog body content.
    children: Children,
) -> impl IntoView {
    let title_id = format!("{id}-title");
    let pressed_outside = RwSignal::new(false);
    let was_open = RwSignal::new(false);

    Effect::new(move |_| {
        let should_open = open.get();
        let Some(dlg) = dialog_by_id(id) else {
            return;
        };
        if should_open && !dlg.open() {
            dlg.show_modal();
            if !was_open.get_untracked() {
                was_open.set(true);
                if let Some(tc) = toast_controller {
                    tc.modal_opened();
                }
            }
        } else if !should_open && dlg.open() {
            dlg.close();
        }
    });

    let handle_close = move |_| {
        if let Some(dlg) = dialog_by_id(id) {
            let value = dlg.return_value();
            dlg.set_return_value("");
            if let Some(cb) = on_result {
                cb.run(value);
            }
        }
        if was_open.get_untracked() {
            was_open.set(false);
            if let Some(tc) = toast_controller {
                tc.modal_closed();
            }
        }
        open.set(false);
    };

    // Light-dismiss fallback for engines lacking HTMLDialogElement.prototype.closedBy.
    let handle_pointer_down = move |ev: PointerEvent| {
        if supports_closed_by() {
            return;
        }
        if let Some(dlg) = dialog_by_id(id) {
            pressed_outside.set(pointer_outside_dialog(&ev, &dlg));
        }
    };

    let handle_pointer_up = move |ev: PointerEvent| {
        if supports_closed_by() {
            return;
        }
        if pressed_outside.get_untracked() {
            pressed_outside.set(false);
            if let Some(dlg) = dialog_by_id(id) {
                if pointer_outside_dialog(&ev, &dlg) {
                    dlg.close();
                }
            }
        }
    };

    view! {
        <dialog
            id=id
            class="ig-dialog"
            aria-labelledby=title_id.clone()
            aria-describedby=description_id
            closedby="any"
            on:close=handle_close
            on:pointerdown=handle_pointer_down
            on:pointerup=handle_pointer_up
        >
            <div class="ig-dialog-header">
                <h1 id=title_id.clone() class="ig-dialog-title">{title}</h1>
                <form method="dialog">
                    <button
                        type="submit"
                        class="btn"
                        value="cancel"
                        aria-label="Close dialog"
                        autofocus=true
                    >
                        "Close"
                    </button>
                </form>
            </div>
            <div class="ig-dialog-body">
                {children()}
            </div>
            <div class="ig-dialog-footer">
                <form method="dialog">
                    <button type="submit" class="btn" value="cancel">"Cancel"</button>
                    " "
                    <button type="submit" class="btn btn-signal" value="confirm">"Confirm"</button>
                </form>
            </div>
        </dialog>
    }
}

/// Accessible native `<select>` styled progressively with `appearance: base-select`.
#[component]
pub fn StyledSelect(
    /// Unique DOM ID linking `<label for>` and `<select id>`.
    id: &'static str,
    /// Native form field name.
    name: &'static str,
    /// Visible accessible label text.
    label: &'static str,
    /// Controlled selected value signal.
    value: RwSignal<String>,
    /// Option entries rendered natively (always visible and keyboard navigable).
    options: Vec<SelectOption>,
) -> impl IntoView {
    view! {
        <div class="ig-field">
            <label class="ig-label" for=id>{label}</label>
            <select
                id=id
                name=name
                class="ig-select"
                prop:value=move || value.get()
                on:change=move |ev| {
                    value.set(event_target_value(&ev));
                }
            >
                {options.into_iter().map(|opt| {
                    let is_selected = opt.value == value.get_untracked();
                    view! {
                        <option value=opt.value selected=is_selected>{opt.label}</option>
                    }
                }).collect_view()}
            </select>
        </div>
    }
}

/// Native `popover="auto"` overlay triggered by a button without manual light-dismiss JS.
#[component]
pub fn PopoverPanel(
    /// Unique DOM ID for the popover element.
    id: &'static str,
    /// Label of the trigger button.
    trigger_label: &'static str,
    /// Popover heading text.
    title: &'static str,
    /// Panel body text.
    children: Children,
) -> impl IntoView {
    let title_id = format!("{id}-title");
    view! {
        <button
            type="button"
            class="btn"
            popovertarget=id
        >
            {trigger_label}
        </button>
        <div
            id=id
            class="ig-popover"
            popover="auto"
            aria-labelledby=title_id.clone()
        >
            <div class="ig-popover-header">
                <h3 id=title_id.clone() class="ig-popover-title">{title}</h3>
                <button
                    type="button"
                    class="btn"
                    popovertarget=id
                    popovertargetaction="hide"
                    aria-label=format!("Close {title}")
                >
                    "Close"
                </button>
            </div>
            {children()}
        </div>
    }
}

/// Computes the next tab index for `ArrowLeft`, `ArrowRight`, `Home`, and `End`.
#[must_use]
fn next_tab_index(current: usize, len: usize, key: &str) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match key {
        "ArrowRight" => Some((current + 1) % len),
        "ArrowLeft" => Some((current + len - 1) % len),
        "Home" => Some(0),
        "End" => Some(len - 1),
        _ => None,
    }
}

/// WAI-ARIA tabbed interface with roving `tabindex` and arrow-key navigation.
///
/// Uses selection-follows-focus with a non-color-only border underline on the
/// active tab and places padding on an inner panel wrapper. Do not use for
/// top-level page navigation.
#[component]
pub fn Tabs(
    /// Accessible name for the `tablist`.
    aria_label: &'static str,
    /// Unique prefix for tab DOM IDs.
    id_prefix: &'static str,
    /// Tab headers rendered in a single horizontal row.
    tabs: Vec<TabItem>,
    /// Controlled index of the currently selected tab.
    active: RwSignal<usize>,
    /// Renders the content for the selected tab index.
    children: Children,
) -> impl IntoView {
    let tab_count = tabs.len();
    let tab_ids: Vec<String> = tabs
        .iter()
        .map(|t| format!("{id_prefix}-tab-{}", t.id))
        .collect();
    let tab_ids_for_keys = tab_ids.clone();

    let on_keydown = move |idx: usize, ev: KeyboardEvent| {
        if let Some(next) = next_tab_index(idx, tab_count, &ev.key()) {
            ev.prevent_default();
            active.set(next);
            if let Some(target_id) = tab_ids_for_keys.get(next) {
                focus_by_id(target_id);
            }
        }
    };

    let active_tab_id = move || tab_ids.get(active.get()).cloned().unwrap_or_default();

    view! {
        <div class="ig-tabs">
            <div class="ig-tablist" role="tablist" aria-label=aria_label>
                {tabs.into_iter().enumerate().map(|(idx, tab)| {
                    let dom_id = format!("{id_prefix}-tab-{}", tab.id);
                    let keys_handler = on_keydown.clone();
                    view! {
                        <button
                            id=dom_id
                            type="button"
                            class="ig-tab"
                            role="tab"
                            aria-selected=move || (active.get() == idx).to_string()
                            tabindex=move || if active.get() == idx { "0" } else { "-1" }
                            on:click=move |_| active.set(idx)
                            on:keydown=move |ev| keys_handler(idx, ev)
                        >
                            {tab.label}
                        </button>
                    }
                }).collect_view()}
            </div>
            <div
                class="ig-tabpanel"
                role="tabpanel"
                aria-labelledby=active_tab_id
                tabindex="0"
            >
                <div class="ig-tabpanel-inner">
                    {children()}
                </div>
            </div>
        </div>
    }
}
