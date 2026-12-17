//! Building blocks shared by all pages: icons, cards, dialogs, toasts, the
//! app bar with its drawer, the events list and the welcome dialog.

mod app_bar;
mod events;
mod splash;
mod welcome_dialog;

// Shared building blocks of the pages (see "Shared components" in the README).
mod capability_layout;
mod detail_page_header_row;
mod form;
mod help_dialog;
mod info_box;
mod list_menu;
mod loading;
mod paper_container;
mod ratio_bar;
mod reloadable_card;
mod text_information_grid;

pub use capability_layout::{CapabilityContainer, CapabilityItem};
pub use detail_page_header_row::DetailPageHeaderRow;
pub use form::{transformed_input, Checkbox, LabelledSwitch, TextField};
pub use help_dialog::{HelpButton, HelpDialog, Markdown};
pub use info_box::InfoBox;
pub use list_menu::{
    ButtonListMenuItem, LinkListMenuItem, ListMenu, ListMenuItem, SelectListMenuItem, SelectOption,
    SpacerListMenuItem, SubHeaderListMenuItem, TextEditModalListMenuItem, ToggleSwitchListMenuItem,
};
pub use loading::{LoadState, LoadingFade, Skeleton};
pub use paper_container::PaperContainer;
pub use ratio_bar::{RatioBar, RatioBarPartition};
pub use reloadable_card::ReloadableCard;
pub use text_information_grid::TextInformationGrid;

pub use app_bar::AppBar;
pub use events::ValetudoEvents;
pub use splash::Splash;
pub use welcome_dialog::WelcomeDialog;

use crate::api::store::use_store;
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;

/// One of the line icons from [`crate::icons`].
#[component]
pub fn IconView(icon: Icon, #[prop(optional)] filled: bool) -> impl IntoView {
    view! {
        <svg class="icon" class:filled=filled viewBox="0 0 24 24" aria-hidden="true">
            <path d=icon.path()></path>
        </svg>
    }
}

/// A small rotating ring.
#[component]
pub fn Spinner() -> impl IntoView {
    view! { <span class="spinner" role="progressbar" aria-label="Loading"></span> }
}

/// The Valetudo logo with name (Valetudo's own artwork, see NOTICE).
#[component]
pub fn Logo() -> impl IntoView {
    view! {
        <span
            class="logo"
            inner_html=include_str!("../../assets/valetudo_logo_with_name.svg")
        ></span>
    }
}

/// A titled card as used for the controls on the home page.
#[component]
pub fn ControlsCard(
    icon: Icon,
    #[prop(into)] title: String,
    /// Shows a spinner next to the title.
    #[prop(into, optional)]
    pending: Signal<bool>,
    /// Shows a placeholder instead of the content.
    #[prop(into, optional)]
    loading: Signal<bool>,
    children: ChildrenFn,
) -> impl IntoView {
    view! {
        <section class="card">
            <header class="card-header">
                <IconView icon=icon/>
                <h2>{title}</h2>
                <Show when=move || pending.get()>
                    <Spinner/>
                </Show>
            </header>
            <div class="card-body">
                <Show when=move || !loading.get() fallback=|| view! { <div class="skeleton"></div> }>
                    {children()}
                </Show>
            </div>
        </section>
    }
}

/// A modal dialog. Clicking the backdrop calls `on_close`, if given.
#[component]
pub fn Dialog(
    #[prop(into)] open: Signal<bool>,
    #[prop(into)] title: String,
    #[prop(optional)] on_close: Option<Callback<()>>,
    children: ChildrenFn,
) -> impl IntoView {
    let title = StoredValue::new(title);
    view! {
        <Show when=move || open.get()>
            <div
                class="dialog-backdrop"
                on:click=move |_| {
                    if let Some(on_close) = on_close {
                        on_close.run(());
                    }
                }
            >
                <div class="dialog" role="dialog" aria-modal="true" on:click=|e| e.stop_propagation()>
                    <h2 class="dialog-title">{title.get_value()}</h2>
                    {children()}
                </div>
            </div>
        </Show>
    }
}

/// Asks "are you sure" before running `on_accept`.
#[component]
pub fn ConfirmationDialog(
    open: RwSignal<bool>,
    #[prop(into)] title: String,
    on_accept: Callback<()>,
    children: ChildrenFn,
) -> impl IntoView {
    let close = Callback::new(move |()| open.set(false));
    view! {
        <Dialog open=open title=title on_close=close>
            <div class="dialog-content">{children()}</div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| open.set(false)>
                    {tr("No")}
                </button>
                <button
                    class="btn text"
                    on:click=move |_| {
                        open.set(false);
                        on_accept.run(());
                    }
                >
                    {tr("Yes")}
                </button>
            </div>
        </Dialog>
    }
}

/// The stack of transient messages at the bottom of the screen.
#[component]
pub fn Toasts() -> impl IntoView {
    let store = use_store();
    view! {
        <div class="toasts">
            <For each=move || store.toasts.get() key=|t| t.id let:toast>
                <div
                    class="toast"
                    class:error=toast.is_error
                    role="alert"
                    on:click=move |_| store.dismiss_toast(toast.id)
                >
                    {toast.message.clone()}
                </div>
            </For>
        </div>
    }
}

/// Stands in for a page of the original that has not been ported yet.
#[component]
pub fn NotPorted(title: &'static str, route: &'static str, source: &'static str) -> impl IntoView {
    view! {
        <div class="page">
            <section class="card not-ported">
                <h2>{tr(title)}</h2>
                <p>{tr("This page has not been ported to the Rust frontend yet.")}</p>
                <p class="secondary-text">
                    "Route " <code>{route}</code> " \u{2013} original: " <code>{source}</code>
                </p>
                <a class="btn" href="#/">
                    {tr("Back to Home")}
                </a>
            </section>
        </div>
    }
}
