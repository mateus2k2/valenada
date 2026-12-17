//! The title row of a detail page (`components/DetailPageHeaderRow.tsx`).

use super::{HelpButton, IconView, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;

/// Icon and title on the left; optional help and refresh buttons on the
/// right; a divider below.
#[component]
pub fn DetailPageHeaderRow(
    #[prop(into)] title: String,
    icon: Icon,
    /// Markdown; adds a help button.
    #[prop(optional, into)]
    help_text: Option<String>,
    /// Adds a refresh button.
    #[prop(optional, into)]
    on_refresh: Option<Callback<()>>,
    /// Shows a spinner in place of the refresh icon.
    #[prop(optional, into)]
    refreshing: Signal<bool>,
) -> impl IntoView {
    view! {
        <div class="detail-header">
            <IconView icon=icon/>
            <span class="detail-header-title">{title}</span>
            {help_text.map(|text| view! { <HelpButton help_text=text/> })}
            {on_refresh
                .map(|on_refresh| {
                    view! {
                        <button
                            class="icon-button"
                            title=tr("Refresh")
                            disabled=move || refreshing.get()
                            on:click=move |_| on_refresh.run(())
                        >
                            {move || {
                                if refreshing.get() {
                                    view! { <Spinner/> }.into_any()
                                } else {
                                    view! { <IconView icon=Icon::Refresh/> }.into_any()
                                }
                            }}
                        </button>
                    }
                })}
        </div>
        <hr class="detail-header-divider"/>
    }
}
