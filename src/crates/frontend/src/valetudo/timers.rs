//! The timers page (`valetudo/timers/Timers.tsx`, `TimerCard.tsx`).

use super::run_setting;
use super::texts::{TIMERS_HELP, TIMERS_HELP_PT};
use super::timer_edit_dialog::TimerEditDialog;
use super::timer_logic::{
    action_label, convert_timer, dialog_timer_text, pre_action_summary, template, time_label,
    timer_title, weekday_short, WEEKDAYS,
};
use crate::api::store::{use_store, Query, Store};
use crate::api::types::{Timer, TimerInformation, TimerProperties};
use crate::api::{client, ApiError};
use crate::components::{ConfirmationDialog, HelpDialog, IconView, PaperContainer, Skeleton};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use leptos::prelude::*;
use std::future::Future;

/// JavaScript's `getTimezoneOffset()`: UTC minus local time, in minutes.
pub(super) fn timezone_offset() -> i32 {
    js_sys::Date::new_0().get_timezone_offset() as i32
}

/// Sends a change to the timers and loads them again.
fn mutate(
    store: Store,
    pending: RwSignal<bool>,
    timers: Query<TimerInformation>,
    request: impl Future<Output = Result<(), ApiError>> + 'static,
) {
    run_setting(
        store,
        pending,
        "Timer",
        async move {
            request.await?;
            client::fetch_timer_information().await
        },
        move |information| timers.set(information),
    );
}

#[component]
fn TimerCard(
    timer: Timer,
    properties: TimerProperties,
    timers: Query<TimerInformation>,
    pending: RwSignal<bool>,
) -> impl IntoView {
    let store = use_store();
    let delete_open = RwSignal::new(false);
    let edit_open = RwSignal::new(false);
    let execute_open = RwSignal::new(false);

    let local = convert_timer(&timer, -timezone_offset());
    let id = StoredValue::new(timer.id.clone());
    let dialog_text = StoredValue::new(dialog_timer_text(&timer));
    let local_stored = StoredValue::new(local.clone());
    let properties = StoredValue::new(properties);
    // The stored (UTC) timer, for toggling `enabled` straight from the card.
    let timer_toggle = StoredValue::new(timer.clone());

    let on_delete = Callback::new(move |()| {
        mutate(store, pending, timers, async move {
            client::delete_timer(&id.get_value()).await
        });
    });
    let on_execute = Callback::new(move |()| {
        // The original reports a failure here like a failed settings change too.
        mutate(store, pending, timers, async move {
            client::send_timer_action(&id.get_value(), "execute_now").await
        });
    });
    let on_save = Callback::new(move |edited: Timer| {
        edit_open.set(false);
        let utc = convert_timer(&edited, timezone_offset());
        mutate(store, pending, timers, async move {
            client::send_timer_update(&utc).await
        });
    });

    view! {
        <section class="card timer-card">
            <header class="timer-card-header">
                <label class="checkbox timer-card-title">
                    <input
                        type="checkbox"
                        prop:checked=timer.enabled
                        disabled=move || pending.get()
                        on:change=move |ev| {
                            let mut t = timer_toggle.get_value();
                            t.enabled = event_target_checked(&ev);
                            mutate(
                                store,
                                pending,
                                timers,
                                async move { client::send_timer_update(&t).await },
                            );
                        }
                    />
                    <span title=timer.id.clone()>{timer_title(&timer)}</span>
                </label>
                <button
                    class="icon-button timer-delete"
                    title=tr("Delete")
                    on:click=move |_| delete_open.set(true)
                >
                    <IconView icon=Icon::Trash/>
                </button>
                <button
                    class="icon-button timer-edit"
                    title=tr("Edit")
                    on:click=move |_| edit_open.set(true)
                >
                    <IconView icon=Icon::Edit/>
                </button>
                <button
                    class="icon-button timer-execute"
                    title=tr("Execute now")
                    on:click=move |_| execute_open.set(true)
                >
                    <IconView icon=Icon::Play filled=true/>
                </button>
            </header>
            <hr/>
            <div class="timer-weekdays">
                {WEEKDAYS
                    .iter()
                    .map(|(label, dow)| {
                        view! {
                            <span class:secondary-text=!local.dow.contains(dow)>
                                {weekday_short(&tr(label))}
                            </span>
                        }
                    })
                    .collect_view()}
            </div>
            <div class="timer-time">
                <span class="timer-time-local">{time_label(local.hour, local.minute)}</span>
                <span class="timer-time-utc secondary-text">
                    {time_label(timer.hour, timer.minute)} " UTC"
                </span>
            </div>
            <p class="timer-action">{tr(action_label(timer.action.type_))}</p>
            {pre_action_summary(&timer).map(|summary| view! { <p class="timer-action">{summary}</p> })}
        </section>

        <ConfirmationDialog open=delete_open title=tr("Delete timer?") on_accept=on_delete>
            <p>{tr("Do you really want to delete ")} {dialog_text.get_value()} "?"</p>
        </ConfirmationDialog>
        <ConfirmationDialog open=execute_open title=tr("Execute timer?") on_accept=on_execute>
            <p>{tr("Do you really want to execute ")} {dialog_text.get_value()} {tr(" right now?")}</p>
        </ConfirmationDialog>
        <Show when=move || edit_open.get()>
            <TimerEditDialog
                timer_in_local_time=local_stored.get_value()
                properties=properties.get_value()
                on_save=on_save
                on_cancel=Callback::new(move |()| edit_open.set(false))
            />
        </Show>
    }
}

#[component]
pub fn Timers() -> impl IntoView {
    let store = use_store();
    let timers = Query::new(client::fetch_timer_information);
    let properties = Query::new(client::fetch_timer_properties);
    let pending = RwSignal::new(false);
    let add_open = RwSignal::new(false);
    let help_open = RwSignal::new(false);
    // Only a real change re-renders the cards.
    let current = Memo::new(move |_| timers.data().zip(properties.data()));

    let on_create = Callback::new(move |timer: Timer| {
        add_open.set(false);
        let utc = convert_timer(&timer, timezone_offset());
        mutate(store, pending, timers, async move {
            client::send_timer_creation(&utc).await
        });
    });

    view! {
        <PaperContainer>
            {move || {
                let Some((information, timer_properties)) = current.get() else {
                    return if timers.is_error() || properties.is_error() {
                        view! { <p class="error-text">{tr("Error loading timers")}</p> }.into_any()
                    } else {
                        view! { <Skeleton height="16rem"/> }.into_any()
                    };
                };
                let properties_for_dialog = StoredValue::new(timer_properties.clone());
                view! {
                    <div class="timers-help">
                        <button class="icon-button" title=tr("Help") on:click=move |_| help_open.set(true)>
                            <IconView icon=Icon::Help/>
                        </button>
                    </div>
                    <div class="timer-cards">
                        {if information.is_empty() {
                            view! {
                                <p class="timers-empty">
                                    {tr("You currently don't have any timers configured in Valetudo.")}
                                </p>
                            }
                                .into_any()
                        } else {
                            information
                                .into_values()
                                .map(|timer| {
                                    view! {
                                        <TimerCard
                                            timer=timer
                                            properties=timer_properties.clone()
                                            timers=timers
                                            pending=pending
                                        />
                                    }
                                })
                                .collect_view()
                                .into_any()
                        }}
                    </div>
                    <div class="timers-add">
                        <button
                            class="fab timers-add-button"
                            aria-label="add"
                            title=tr("Add new timer")
                            on:click=move |_| add_open.set(true)
                        >
                            <IconView icon=Icon::Plus/>
                        </button>
                    </div>
                    <Show when=move || add_open.get()>
                        <TimerEditDialog
                            timer_in_local_time=template()
                            properties=properties_for_dialog.get_value()
                            on_save=on_create
                            on_cancel=Callback::new(move |()| add_open.set(false))
                        />
                    </Show>
                }
                    .into_any()
            }}
            <HelpDialog open=help_open help_text=tr_or(TIMERS_HELP, TIMERS_HELP_PT)/>
        </PaperContainer>
    }
}
