//! The dialog greeting first-time users (`components/WelcomeDialog.tsx`).

use super::{ConfirmationDialog, Dialog, IconView, Spinner};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{BasicControlCommand, Capability};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;

/// A row with a description on the left and a control on the right.
#[component]
fn MenuRow(
    icon: Icon,
    primary: &'static str,
    secondary: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="menu-row">
            <IconView icon=icon/>
            <div class="menu-row-text">
                <span>{tr(primary)}</span>
                <span class="secondary-text">{tr(secondary)}</span>
            </div>
            {children()}
        </div>
    }
}

#[component]
fn PersistentMapSwitch() -> impl IntoView {
    let store = use_store();
    let state = Query::new(client::fetch_persistent_map_state);
    let changing = RwSignal::new(false);
    view! {
        <MenuRow
            icon=Icon::Map
            primary="Persistent maps"
            secondary="Store a persistent map"
        >
            <label class="switch">
                <input
                    type="checkbox"
                    prop:checked=move || state.with(|s| s.is_some_and(|s| s.enabled))
                    disabled=move || state.is_pending() || changing.get()
                    on:change=move |ev| {
                        let enable = event_target_checked(&ev);
                        store
                            .run_command(
                                changing,
                                Capability::PersistentMapControl.as_str(),
                                client::send_persistent_map_enabled(enable),
                                move |()| state.refetch(),
                            );
                    }
                />
                <span class="switch-track"></span>
            </label>
        </MenuRow>
    }
}

/// A row with a button that asks for confirmation first.
#[component]
fn ConfirmedActionRow(
    icon: Icon,
    primary: &'static str,
    secondary: &'static str,
    dialog_title: &'static str,
    dialog_body: &'static str,
    #[prop(into)] loading: Signal<bool>,
    action: Callback<()>,
) -> impl IntoView {
    let confirm_open = RwSignal::new(false);
    view! {
        <MenuRow icon=icon primary=primary secondary=secondary>
            <button
                class="btn"
                disabled=move || loading.get()
                on:click=move |_| confirm_open.set(true)
            >
                {move || {
                    if loading.get() {
                        view! { <Spinner/> }.into_any()
                    } else {
                        tr("Go").into_any()
                    }
                }}
            </button>
        </MenuRow>
        <ConfirmationDialog open=confirm_open title=tr(dialog_title) on_accept=action>
            <p>{tr(dialog_body)}</p>
        </ConfirmationDialog>
    }
}

/// Shown until the user dismisses it for good; `hide` only closes it for
/// this visit.
#[component]
pub fn WelcomeDialog(open: Signal<bool>, hide: Callback<()>) -> impl IntoView {
    let store = use_store();
    let executing = RwSignal::new(false);
    let dismissing = RwSignal::new(false);
    let supports = move |c| {
        store
            .capabilities
            .with_untracked(|caps| caps.is_some_and(|caps| caps.contains(&c)))
    };
    let persistent_map = supports(Capability::PersistentMapControl);
    let mapping_pass = supports(Capability::MappingPass);
    let basic_control = supports(Capability::BasicControl);

    let start_mapping = Callback::new(move |()| {
        store.run_command(
            executing,
            Capability::MappingPass.as_str(),
            client::send_start_mapping_pass(),
            |()| {},
        );
    });
    let start_cleanup = Callback::new(move |()| {
        store.run_command(
            executing,
            Capability::BasicControl.as_str(),
            client::send_basic_control_command(BasicControlCommand::Start),
            move |()| store.attributes.refetch(),
        );
    });
    let dismiss = move |_| {
        store.run_command(
            dismissing,
            "Valenada",
            client::send_dismiss_welcome_dialog_action(),
            move |()| store.valetudo_information.refetch(),
        );
    };

    view! {
        <Dialog open=open title=tr("Welcome to Valenada")>
            <div class="dialog-content">
                <p>
                    {tr(
                        "It looks like it might be the first time that you're using Valenada on this robot.",
                    )}
                </p>
                <p>
                    {tr("The first step is usually to let the robot create a new map of your home. ")}
                    {tr(
                        "Depending on your firmware, the map will allow you to clean specific rooms, add virtual walls and more.",
                    )}
                </p>
                <p>
                    {tr(
                        "There are some variations in the map creation process based on the model of robot. ",
                    )}
                    {tr(
                        "For example, some robots might require you to enable map persistence first, whereas others might offer a dedicated Mapping Pass.",
                    )}
                </p>
                <p>{tr("For the initial mapping, please ensure that:")}</p>
                <ul>
                    <li>{tr("the robot is docked")}</li>
                    <li>{tr("all relevant doors are open")}</li>
                    <li>{tr("there are no loose cables lying around")}</li>
                    <li>{tr("all areas you don't want it to go are blocked off")}</li>
                </ul>
                <p>
                    {tr("With that done, here's what you'll need to let your robot create a new map:")}
                </p>
                {persistent_map.then(|| view! { <div class="card raised"><PersistentMapSwitch/></div> })}
                {mapping_pass
                    .then(|| {
                        view! {
                            <div class="card raised">
                                <ConfirmedActionRow
                                    icon=Icon::Layers
                                    primary="Mapping Pass"
                                    secondary="Create a new map"
                                    dialog_title="Start mapping pass?"
                                    dialog_body="Do you really want to start a mapping pass?"
                                    loading=executing
                                    action=start_mapping
                                />
                            </div>
                        }
                    })}
                {(basic_control && !mapping_pass)
                    .then(|| {
                        view! {
                            <div class="card raised">
                                <ConfirmedActionRow
                                    icon=Icon::Layers
                                    primary="Full Cleanup"
                                    secondary="Create a new map"
                                    dialog_title="Start full cleanup?"
                                    dialog_body="The robot needs to return to the dock on its own to save the newly created map. Do not interfere with the cleanup or else it won't be saved."
                                    loading=executing
                                    action=start_cleanup
                                />
                            </div>
                        }
                    })}
                <p>
                    {tr("While watching your robot zip around, you might want to ")}
                    <a href="https://github.com/sponsors/Hypfer" target="_blank" rel="noopener">
                        {tr("consider donating")}
                    </a> ". "
                    {tr(
                        "If you'd rather decide later, the donation link can also be found hiding unobtrusively at the bottom of the sidebar menu.",
                    )}
                </p>
                <p>{tr("Now, please enjoy your cloud-free robot :)")}</p>
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| hide.run(())>
                    {tr("Hide")}
                </button>
                <button class="btn text" disabled=move || dismissing.get() on:click=dismiss>
                    {tr("Do not show again")}
                </button>
            </div>
        </Dialog>
    }
}
