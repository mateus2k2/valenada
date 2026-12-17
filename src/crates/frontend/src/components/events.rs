//! The bell in the app bar with the list of events and their actions
//! (`components/ValetudoEvents.tsx`, `ValetudoEventControls.tsx`).

use super::{IconView, Spinner};
use crate::api::client;
use crate::api::store::use_store;
use crate::api::types::ValetudoEvent;
use crate::i18n::tr;
use crate::icons::Icon;
use crate::util::browser::{format_local, format_relative, parse_timestamp};
use crate::util::event_text::present;
use leptos::prelude::*;

#[component]
fn EventRow(event: ValetudoEvent) -> impl IntoView {
    let store = use_store();
    let presentation = present(&event);
    let processed = event.processed;
    let absolute = parse_timestamp(&event.timestamp).map(format_local);
    let id = StoredValue::new(event.id.clone());
    let sending = RwSignal::new(false);
    view! {
        <div class="event-row">
            <div class="event-text">
                <span class="caption" title=absolute>
                    {format_relative(&event.timestamp)}
                </span>
                <span
                    class:error-text=presentation.is_error && !processed
                    class:processed=processed
                >
                    {presentation.text}
                </span>
            </div>
            <div class="button-group">
                {presentation
                    .buttons
                    .into_iter()
                    .map(|(label, interaction, class)| {
                        view! {
                            <button
                                class=format!("btn small contained {class}")
                                disabled=move || processed || sending.get()
                                on:click=move |_| {
                                    let id = id.get_value();
                                    store
                                        .run_command(
                                            sending,
                                            "Events",
                                            async move {
                                                client::send_valetudo_event_interaction(&id, interaction)
                                                    .await
                                            },
                                            move |()| store.events.refetch(),
                                        );
                                }
                            >
                                {tr(label)}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
        </div>
    }
}

#[component]
pub fn ValetudoEvents() -> impl IntoView {
    let store = use_store();
    let open = RwSignal::new(false);
    // The original polls events as well; they are not part of any SSE stream.
    store.events.refetch_every(30_000);

    let unprocessed = move || {
        store
            .events
            .with(|e| e.map_or(0, |e| e.iter().filter(|e| !e.processed).count()))
    };
    let badge = move || {
        if store.events.is_error() {
            Some("!".to_owned())
        } else {
            Some(unprocessed())
                .filter(|n| *n > 0)
                .map(|n| n.to_string())
        }
    };

    view! {
        <button
            class="icon-button"
            aria-label=tr("Events")
            title=tr("Events and Notifications")
            on:click=move |_| open.update(|o| *o = !*o)
        >
            <IconView icon=Icon::Bell/>
            {move || badge().map(|text| view! { <span class="badge">{text}</span> })}
        </button>
        <Show when=move || open.get()>
            <div class="popover-backdrop" on:click=move |_| open.set(false)></div>
            <section class="popover card" aria-label=tr("Events")>
                <header class="card-header">
                    <h2>{tr("Events")}</h2>
                    <span class="grow"></span>
                    <button
                        class="icon-button"
                        title=tr("Refresh")
                        disabled=move || store.events.is_fetching()
                        on:click=move |_| store.events.refetch()
                    >
                        {move || {
                            if store.events.is_fetching() {
                                view! { <Spinner/> }.into_any()
                            } else {
                                view! { <IconView icon=Icon::Refresh/> }.into_any()
                            }
                        }}
                    </button>
                </header>
                <hr/>
                <div class="event-list">
                    {move || {
                        let events = store.events.data().unwrap_or_default();
                        if store.events.is_error() {
                            view! { <p class="error-text">{tr("Error loading events")}</p> }
                                .into_any()
                        } else if events.is_empty() {
                            view! { <p class="secondary-text">{tr("No events")}</p> }.into_any()
                        } else {
                            events
                                .into_iter()
                                .map(|event| view! { <EventRow event=event/> })
                                .collect_view()
                                .into_any()
                        }
                    }}
                </div>
                <hr/>
                <div class="dialog-actions">
                    <button class="btn text" on:click=move |_| open.set(false)>
                        {tr("Close")}
                    </button>
                </div>
            </section>
        </Show>
    }
}
