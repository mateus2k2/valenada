//! Pieces the settings pages share.

use crate::api::store::Store;
use crate::api::types::Capability;
use crate::api::ApiError;
use crate::components::{IconView, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::future::Future;

/// Saves a setting. Like [`Store::run_command`], but failures are reported
/// the way the original reports failed settings changes.
pub fn save_setting<T: 'static>(
    store: Store,
    pending: RwSignal<bool>,
    setting: &'static str,
    request: impl Future<Output = Result<T, ApiError>> + 'static,
    on_success: impl FnOnce(T) + 'static,
) {
    pending.set(true);
    spawn_local(async move {
        let result = request.await;
        pending.try_set(false);
        match result {
            Ok(value) => on_success(value),
            Err(e) => store.toast(
                format!("An error occurred while updating {setting} settings: {e}"),
                true,
            ),
        }
    });
}

/// The right-aligned "Save configuration" button below a form, with the
/// divider above it.
#[component]
pub fn SaveButton(
    #[prop(into)] disabled: Signal<bool>,
    #[prop(into)] saving: Signal<bool>,
    #[prop(into)] on_save: Callback<()>,
) -> impl IntoView {
    view! {
        <hr class="form-divider"/>
        <div class="form-actions">
            <button
                class="btn list-item-button"
                disabled=move || disabled.get() || saving.get()
                on:click=move |_| on_save.run(())
            >
                {move || saving.get().then(|| view! { <Spinner/> })}
                {tr("Save configuration")}
            </button>
        </div>
    }
}

/// The centred status block at the top of a connectivity page: a large icon
/// ([`HeroIcon`]) with headline and details below.
#[component]
pub fn StatusHero(children: Children) -> impl IntoView {
    view! { <div class="status-hero">{children()}</div> }
}

/// The large icon of a [`StatusHero`].
#[component]
pub fn HeroIcon(#[prop(into)] icon: Signal<Icon>) -> impl IntoView {
    view! { <span class="status-hero-icon">{move || view! { <IconView icon=icon.get()/> }}</span> }
}

/// Whether the robot has the capability. Not reactive: the capabilities are
/// loaded before any page is shown and never change.
pub fn supports(store: Store, capability: Capability) -> bool {
    store
        .capabilities
        .with_untracked(|c| c.is_some_and(|c| c.contains(&capability)))
}
