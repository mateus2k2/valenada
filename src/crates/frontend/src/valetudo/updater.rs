//! The updater page (`valetudo/Updater.tsx`).

use super::texts::{UPDATER_HELP, UPDATER_HELP_PT};
use super::updater_logic::{control, icon, shows_apply_warning, view, UpdaterControl, UpdaterView};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::UpdaterState;
use crate::components::{
    ConfirmationDialog, DetailPageHeaderRow, IconView, Markdown, PaperContainer, Skeleton, Spinner,
};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use leptos::prelude::*;

/// A collapsible changelog (Markdown).
#[component]
fn Changelog(title: String, changelog: String, open: bool) -> impl IntoView {
    view! {
        <details class="updater-changelog" open=open>
            <summary>
                <span>{title}</span>
                <IconView icon=Icon::ExpandMore/>
            </summary>
            <div class="updater-changelog-text">
                <Markdown text=changelog/>
            </div>
        </details>
    }
}

fn state_content(state: UpdaterView) -> AnyView {
    match state {
        UpdaterView::Busy => view! { <p>{tr("The Updater is currently busy")}</p> }.into_any(),
        UpdaterView::Error { message } => view! { <p class="updater-error">{message}</p> }.into_any(),
        UpdaterView::Downloading { version, progress } => {
            view! {
                <p>
                    {tr("The Updater is currently downloading version")} <br/>
                    <span class="updater-version">{version}</span>
                </p>
                <div
                    class="progress updater-progress"
                    class:indeterminate=progress.is_none()
                    role="progressbar"
                    aria-valuenow=progress.map(|p| p.to_string())
                >
                    <div
                        class="progress-bar"
                        style:width=progress.map(|p| format!("{p}%"))
                    ></div>
                </div>
            }
                .into_any()
        }
        UpdaterView::ApprovalPending { version, changelog } => {
            view! {
                <Changelog
                    title=format!("Changelog for Valetudo {version}")
                    changelog=changelog
                    open=true
                />
            }
                .into_any()
        }
        UpdaterView::Idle { current_version } => {
            view! {
                <p>
                    {tr("You are currently running Valetudo ")} {current_version} "." <br/>
                    {tr("There may be newer versions of Valetudo available.")}
                </p>
            }
                .into_any()
        }
        UpdaterView::ApplyPending { version } => {
            view! { <p>{tr("Successfully downloaded ")} {version}</p> }.into_any()
        }
        UpdaterView::Disabled => {
            view! { <p>{tr("The Updater was disabled in the Valetudo config.")}</p> }.into_any()
        }
        UpdaterView::NoUpdateRequired {
            current_version,
            changelog,
        } => {
            let title = format!("Changelog for Valetudo {current_version}");
            view! {
                <p class="updater-latest">
                    {tr("You are already running the latest version of Valetudo (")} {current_version} ")"
                </p>
                {changelog
                    .map(|changelog| {
                        view! { <Changelog title=title changelog=changelog open=false/> }
                    })}
            }
                .into_any()
        }
        UpdaterView::Unknown => {
            view! { <p class="secondary-text">{tr("The Updater is in a state this interface does not know.")}</p> }
                .into_any()
        }
    }
}

/// The button for a state, with its confirmation dialog where it has one.
#[component]
fn UpdaterControls(
    control: UpdaterControl,
    busy: bool,
    state: Query<UpdaterState>,
) -> impl IntoView {
    let store = use_store();
    let executing = RwSignal::new(false);
    let dialog_open = RwSignal::new(false);
    let send = Callback::new(move |()| {
        store.run_command(
            executing,
            "Updater",
            client::send_updater_command(control.command),
            move |()| state.refetch(),
        );
    });
    view! {
        <button
            class="btn"
            disabled=move || busy || executing.get()
            on:click=move |_| {
                if control.confirmation.is_some() {
                    dialog_open.set(true);
                } else {
                    send.run(());
                }
            }
        >
            <Show when=move || executing.get()>
                <Spinner/>
            </Show>
            {tr(control.label)}
        </button>
        {control
            .confirmation
            .map(|(title, paragraphs)| {
                view! {
                    <ConfirmationDialog open=dialog_open title=tr(title) on_accept=send>
                        {paragraphs.iter().map(|text| view! { <p>{tr(*text)}</p> }).collect_view()}
                    </ConfirmationDialog>
                }
            })}
    }
}

#[component]
pub fn Updater() -> impl IntoView {
    let state = Query::new(client::fetch_updater_state);
    state.refetch_every(5_000);
    // Polling delivers the same state over and over; only changes re-render
    // (so an opened changelog stays open).
    let current = Memo::new(move |_| state.data());

    view! {
        <PaperContainer>
            <DetailPageHeaderRow
                title=tr("Updater")
                icon=Icon::Updater
                help_text=tr_or(UPDATER_HELP, UPDATER_HELP_PT)
                on_refresh=move |()| state.refetch()
                refreshing=Signal::derive(move || state.is_fetching())
            />
            {move || {
                let Some(updater_state) = current.get() else {
                    return if state.is_error() {
                        view! { <p class="error-text">{tr("Error loading Updater state")}</p> }.into_any()
                    } else {
                        view! { <Skeleton height="12rem"/> }.into_any()
                    };
                };
                let content = view(&updater_state);
                view! {
                    <div class="updater-state">
                        <span class="updater-icon">
                            <IconView icon=icon(&content)/>
                        </span>
                        <div class="updater-content">{state_content(content)}</div>
                        {shows_apply_warning(&updater_state)
                            .then(|| {
                                view! {
                                    <p class="updater-error updater-warning">
                                        {tr("Please keep in mind that each update can require troubleshooting post-update.")}
                                        <br/>
                                        {tr("Make sure that you've thoroughly read the changelog to be aware of possible breaking changes.")}
                                    </p>
                                }
                            })}
                    </div>
                    <hr/>
                    <div class="updater-controls">
                        {control(&updater_state)
                            .map(|control| {
                                view! {
                                    <UpdaterControls
                                        control=control
                                        busy=updater_state.busy
                                        state=state
                                    />
                                }
                            })}
                    </div>
                }
                    .into_any()
            }}
        </PaperContainer>
    }
}
