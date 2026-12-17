//! A titled card with reload and help buttons (`components/ReloadableCard.tsx`).

use super::{HelpButton, IconView, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;

/// A card with a title row; `on_reload` adds a refresh button (a spinner
/// while `loading`), `help_text` (Markdown) a help button.
#[component]
pub fn ReloadableCard(
    #[prop(into)] title: String,
    #[prop(optional, into)] on_reload: Option<Callback<()>>,
    #[prop(optional, into)] loading: Signal<bool>,
    /// Leaves out the divider below the title.
    #[prop(optional)]
    no_divider: bool,
    #[prop(optional, into)] help_text: Option<String>,
    children: Children,
) -> impl IntoView {
    render(title, on_reload, loading, no_divider, help_text, children)
}

/// The card itself, for components that forward optional props.
pub(super) fn render(
    title: String,
    on_reload: Option<Callback<()>>,
    loading: Signal<bool>,
    no_divider: bool,
    help_text: Option<String>,
    children: Children,
) -> impl IntoView {
    view! {
        <section class="card reloadable-card">
            <header class="reloadable-card-header">
                <h2>{title}</h2>
                {help_text.map(|text| view! { <HelpButton help_text=text/> })}
                {on_reload
                    .map(|on_reload| {
                        view! {
                            <button
                                class="icon-button"
                                title=tr("Refresh")
                                disabled=move || loading.get()
                                on:click=move |_| on_reload.run(())
                            >
                                {move || {
                                    if loading.get() {
                                        view! { <Spinner/> }.into_any()
                                    } else {
                                        view! { <IconView icon=Icon::Refresh/> }.into_any()
                                    }
                                }}
                            </button>
                        }
                    })}
            </header>
            {(!no_divider).then(|| view! { <hr/> })}
            {children()}
        </section>
    }
}
