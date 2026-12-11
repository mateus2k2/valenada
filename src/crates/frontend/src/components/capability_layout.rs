//! Cards in columns (`robot/capabilities/CapabilityLayout.tsx`).

use super::reloadable_card;
use leptos::prelude::*;

/// Lays [`CapabilityItem`]s out in three columns on wide screens, two on
/// medium ones and one on phones.
#[component]
pub fn CapabilityContainer(children: Children) -> impl IntoView {
    view! { <div class="capability-container">{children()}</div> }
}

/// One card of a [`CapabilityContainer`]; the props are those of
/// [`super::ReloadableCard`].
#[component]
pub fn CapabilityItem(
    #[prop(into)] title: String,
    #[prop(optional, into)] on_reload: Option<Callback<()>>,
    #[prop(optional, into)] loading: Signal<bool>,
    #[prop(optional, into)] help_text: Option<String>,
    children: Children,
) -> impl IntoView {
    let card = reloadable_card::render(title, on_reload, loading, false, help_text, children);
    view! { <div class="capability-item">{card}</div> }
}
