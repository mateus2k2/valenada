//! Labelled values flowing in a row (`components/TextInformationGrid.tsx`).

use leptos::prelude::*;

/// `(header, body)` pairs: a small grey header above each value.
#[component]
pub fn TextInformationGrid(#[prop(into)] items: Signal<Vec<(String, String)>>) -> impl IntoView {
    view! {
        <div class="text-information-grid">
            {move || {
                items
                    .get()
                    .into_iter()
                    .map(|(header, body)| {
                        view! {
                            <div class="text-information">
                                <span class="caption">{header}</span>
                                <span>{body}</span>
                            </div>
                        }
                    })
                    .collect_view()
            }}
        </div>
    }
}
