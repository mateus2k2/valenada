//! Loading placeholders (`components/LoadingFade.tsx`, MUI `Skeleton`).

use super::Spinner;
use leptos::prelude::*;

/// A centred spinner that fades in after half a second, so quick loads do
/// not flash it.
#[component]
pub fn LoadingFade() -> impl IntoView {
    view! {
        <div class="loading-fade">
            <Spinner/>
        </div>
    }
}

/// A pulsing grey block standing in for content; `height` is a CSS length
/// (default: one line of controls).
#[component]
pub fn Skeleton(#[prop(optional, into)] height: Option<String>) -> impl IntoView {
    view! { <div class="skeleton" style:height=height></div> }
}

/// What a page shows while its data loads or after loading failed:
/// a spinner, or `error` in red. Use as the `fallback` of a `Show`.
#[component]
pub fn LoadState(
    /// Loading failed (and there is no data).
    #[prop(into)]
    is_error: Signal<bool>,
    /// E.g. "Error loading MQTT configuration".
    #[prop(into)]
    error: String,
) -> impl IntoView {
    let error = StoredValue::new(error);
    view! {
        {move || {
            if is_error.get() {
                view! { <p class="error-text load-state">{error.get_value()}</p> }.into_any()
            } else {
                view! { <LoadingFade/> }.into_any()
            }
        }}
    }
}
