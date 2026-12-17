//! The top bar with the navigation drawer (`components/ValetudoAppBar.tsx`).

use super::{IconView, ValetudoEvents};
use crate::api::store::use_store;
use crate::api::types::Capability;
use crate::app::use_theme;
use crate::i18n::tr;
use crate::icons::Icon;
use crate::router::{drawer_item_enabled, drawer_items, href, resolve, use_location, MenuKind};
use leptos::prelude::*;

#[component]
fn ExternalLink(href: &'static str, icon: Icon, label: &'static str) -> impl IntoView {
    view! {
        <a class="drawer-item" href=href target="_blank" rel="noopener">
            <IconView icon=icon/>
            <span>{tr(label)}</span>
        </a>
    }
}

#[component]
pub fn AppBar() -> impl IntoView {
    let store = use_store();
    let theme = use_theme();
    let location = use_location();
    let drawer_open = RwSignal::new(false);

    let capabilities = move || store.capabilities.data().unwrap_or_default();
    let current = Memo::new(move |_| *resolve(&location.0.get(), &capabilities()));
    let parent = move || match current.get().kind {
        MenuKind::SubEntry { parent } => Some(parent),
        _ => None,
    };

    view! {
        <header class="app-bar">
            {move || match parent() {
                Some(parent) => {
                    view! {
                        <a class="icon-button" href=href(parent) aria-label="back" title=tr("Back")>
                            <IconView icon=Icon::Back/>
                        </a>
                    }
                        .into_any()
                }
                None => {
                    view! {
                        <button
                            class="icon-button"
                            aria-label="menu"
                            title=tr("Menu")
                            on:click=move |_| {
                                // The camera entry follows a setting that may
                                // have been changed on the options page.
                                if store.capabilities.with_untracked(|c| {
                                    c.is_some_and(|c| c.contains(&Capability::Duststreaming))
                                }) {
                                    store.duststreaming_configuration.refetch();
                                }
                                drawer_open.set(true);
                            }
                        >
                            <IconView icon=Icon::Menu/>
                        </button>
                    }
                        .into_any()
                }
            }}
            <h1 class="app-bar-title">{move || tr(current.get().title)}</h1>
            <ValetudoEvents/>
        </header>

        <div
            class="drawer-backdrop"
            class:open=move || drawer_open.get()
            on:click=move |_| drawer_open.set(false)
        ></div>
        <nav class="drawer" class:open=move || drawer_open.get() aria-label="Navigation">
            <div class="drawer-list" on:click=move |_| drawer_open.set(false)>
                {move || {
                    let path = current.get().route;
                    let duststreaming_enabled = store.duststreaming_enabled();
                    drawer_items(&capabilities())
                        .into_iter()
                        .filter(|item| drawer_item_enabled(item.route, duststreaming_enabled))
                        .map(|item| match item.kind {
                            MenuKind::Subheader => {
                                view! { <div class="drawer-subheader">{tr(item.title)}</div> }
                                    .into_any()
                            }
                            _ => {
                                view! {
                                    <a
                                        class="drawer-item"
                                        class:selected=item.route == path
                                        href=href(item.route)
                                    >
                                        {item.icon.map(|icon| view! { <IconView icon=icon/> })}
                                        <span>{tr(item.title)}</span>
                                    </a>
                                }
                                    .into_any()
                            }
                        })
                        .collect_view()
                }}
            </div>
            <hr/>
            <label class="drawer-item">
                <IconView icon=Icon::DarkMode/>
                <span>{tr("Dark mode")}</span>
                <span class="switch">
                    <input
                        type="checkbox"
                        prop:checked=move || theme.dark.get()
                        on:change=move |ev| theme.set_dark(event_target_checked(&ev))
                    />
                    <span class="switch-track"></span>
                </span>
            </label>
            <div class="drawer-subheader">{tr("Links")}</div>
            <ExternalLink href="./swagger/" icon=Icon::Code label="Swagger UI"/>
            <hr/>
            <ExternalLink href="https://valetudo.cloud" icon=Icon::Docs label="Docs"/>
            <ExternalLink
                href="https://github.com/Hypfer/Valetudo"
                icon=Icon::Link
                label="Hypfer/Valetudo"
            />
            <ExternalLink
                href="https://github.com/sponsors/Hypfer"
                icon=Icon::Heart
                label="Donate"
            />
        </nav>
    }
}
