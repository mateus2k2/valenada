//! The consumables page (`robot/Consumables.tsx`).

use super::consumables_logic::{consumable_row, find_state, CONSUMABLES_HELP, CONSUMABLES_HELP_PT};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{Capability, ConsumableId, ConsumableMeta, ConsumableState};
use crate::components::{ConfirmationDialog, ListMenu, PaperContainer, Skeleton, Spinner};
use crate::i18n::{tr, tr_or};
use leptos::prelude::*;

/// One consumable: name, what is left (with a bar where a share can be
/// told) and the reset button with its confirmation.
///
/// A row of its own rather than `ButtonListMenuItem`, because that one's
/// secondary label is text only and this one holds a progress bar.
#[component]
fn ConsumableItem(meta: ConsumableMeta, states: Query<Vec<ConsumableState>>) -> impl IntoView {
    let store = use_store();
    let resetting = RwSignal::new(false);
    let dialog_open = RwSignal::new(false);
    let id = ConsumableId {
        type_: meta.type_.clone(),
        sub_type: Some(meta.sub_type.clone()),
    };
    let row = Memo::new(move |_| {
        states.with(|states| {
            consumable_row(&meta, find_state(&meta, states.map_or(&[], Vec::as_slice)))
        })
    });
    let reset = Callback::new(move |()| {
        let id = id.clone();
        store.run_command(
            resetting,
            Capability::ConsumableMonitoring.as_str(),
            async move {
                client::send_consumable_reset(&id).await?;
                client::fetch_consumable_state_information().await
            },
            move |new_states| states.set(new_states),
        );
    });

    view! {
        <div class="list-item consumable">
            <div class="list-item-text">
                <span>{move || row.get().name}</span>
                <span class="secondary-text">
                    {move || {
                        row.get()
                            .percent
                            .map(|percent| {
                                view! {
                                    <span
                                        class="progress consumable-progress"
                                        role="progressbar"
                                        aria-valuemin="0"
                                        aria-valuemax="100"
                                        aria-valuenow=percent
                                    >
                                        <span
                                            class="progress-bar consumable-progress-bar"
                                            style:width=format!("{percent}%")
                                        ></span>
                                    </span>
                                }
                            })
                    }}
                    <span>{move || row.get().remaining}</span>
                </span>
            </div>
            <button
                class="btn list-item-button"
                class:warning=move || row.get().depleted
                disabled=move || resetting.get()
                on:click=move |_| dialog_open.set(true)
            >
                {move || {
                    if resetting.get() {
                        view! { <Spinner/> }.into_any()
                    } else {
                        tr("Reset").into_any()
                    }
                }}
            </button>
            <ConfirmationDialog open=dialog_open title=tr("Reset consumable?") on_accept=reset>
                <p>{move || row.get().reset_question()}</p>
            </ConfirmationDialog>
        </div>
    }
}

#[component]
pub fn Consumables() -> impl IntoView {
    let properties = Query::new(client::fetch_consumable_properties);
    let states = Query::new(client::fetch_consumable_state_information);
    states.refetch_every(300_000);

    // As in the original, the list stays empty until both answers are in.
    let consumables = move || {
        if states.with(|s| s.is_none()) {
            return Vec::new();
        }
        properties
            .data()
            .map(|p| p.available_consumables)
            .unwrap_or_default()
    };

    view! {
        <PaperContainer>
            <ListMenu
                primary_header=tr("Consumables")
                secondary_header=tr("Monitor and reset consumable states")
                help_text=tr_or(CONSUMABLES_HELP, CONSUMABLES_HELP_PT)
            >
                <For
                    each=consumables
                    key=|meta| format!("{}_{}", meta.type_, meta.sub_type)
                    let:meta
                >
                    <ConsumableItem meta=meta states=states/>
                </For>
            </ListMenu>
            <Show when=move || properties.is_pending() || states.is_pending()>
                <Skeleton height="24rem"/>
            </Show>
        </PaperContainer>
    }
}
