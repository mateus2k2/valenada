//! The System Information page (`valetudo/SystemInformation.tsx`).

use super::system_logic::{
    cpu_partitions, host_items, memory_bar, robot_items, runtime_items, valetudo_items, Item,
};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::SystemRuntimeInfo;
use crate::components::{
    Dialog, PaperContainer, RatioBar, ReloadableCard, Skeleton, TextInformationGrid,
};
use crate::i18n::tr;
use leptos::prelude::*;

/// A header/body pair as used inside the dialogs.
fn text_information(header: &'static str, body: String) -> impl IntoView {
    view! {
        <div class="text-information">
            <span class="caption">{header}</span>
            <span>{body}</span>
        </div>
    }
}

/// The dialogs behind the two buttons of the runtime card: the runtime's
/// executable and component versions, and its environment.
#[component]
fn RuntimeDetails(runtime: SystemRuntimeInfo) -> impl IntoView {
    let versions_open = RwSignal::new(false);
    let environment_open = RwSignal::new(false);
    // The original's button says "Node"; other backends are not Node.
    let runtime_name = if runtime.versions.contains_key("node") {
        "Node"
    } else {
        "Runtime"
    };
    let runtime = StoredValue::new(runtime);

    view! {
        <div class="button-group runtime-buttons">
            <button class="btn" on:click=move |_| versions_open.set(true)>
                {runtime_name}
            </button>
            <button class="btn" on:click=move |_| environment_open.set(true)>
                {tr("Environment")}
            </button>
        </div>
        <Dialog
            open=versions_open
            title=format!("{runtime_name} information")
            on_close=Callback::new(move |()| versions_open.set(false))
        >
            <div class="dialog-content system-dialog">
                {move || {
                    runtime
                        .with_value(|runtime| {
                            view! {
                                <div class="text-information-grid">
                                    {text_information("execPath", runtime.exec_path.clone())}
                                    {text_information("execArgv", runtime.exec_argv.join(" "))}
                                </div>
                                <table class="system-table">
                                    <thead>
                                        <tr>
                                            <th>{tr("Dependency")}</th>
                                            <th class="right">{tr("Version")}</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {runtime
                                            .versions
                                            .iter()
                                            .map(|(library, version)| {
                                                view! {
                                                    <tr>
                                                        <th scope="row">{library.clone()}</th>
                                                        <td class="right">{version.clone()}</td>
                                                    </tr>
                                                }
                                            })
                                            .collect_view()}
                                    </tbody>
                                </table>
                            }
                        })
                }}
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| versions_open.set(false)>
                    {tr("Close")}
                </button>
            </div>
        </Dialog>
        <Dialog
            open=environment_open
            title=tr("Environment")
            on_close=Callback::new(move |()| environment_open.set(false))
        >
            <div class="dialog-content system-dialog">
                <table class="system-table">
                    <thead>
                        <tr>
                            <th>{tr("Key")}</th>
                            <th>{tr("Value")}</th>
                        </tr>
                    </thead>
                    <tbody>
                        {move || {
                            runtime
                                .with_value(|runtime| {
                                    // A `BTreeMap`: sorted by key, as the original sorts.
                                    runtime
                                        .env
                                        .iter()
                                        .map(|(key, value)| {
                                            view! {
                                                <tr>
                                                    <th scope="row">{key.clone()}</th>
                                                    <td>{value.clone()}</td>
                                                </tr>
                                            }
                                        })
                                        .collect_view()
                                })
                        }}
                    </tbody>
                </table>
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| environment_open.set(false)>
                    {tr("Close")}
                </button>
            </div>
        </Dialog>
    }
}

#[component]
fn SystemRuntimeInfoCard() -> impl IntoView {
    let runtime = Query::new(client::fetch_system_runtime_info);
    // Re-rendered when the data changes, not on every identical answer.
    let current = Memo::new(move |_| runtime.data());
    view! {
        <ReloadableCard
            title=tr("Runtime Information")
            loading=Signal::derive(move || runtime.is_fetching())
            on_reload=move |()| runtime.refetch()
        >
            {move || match current.get() {
                None if runtime.is_pending() => view! { <Skeleton height="6rem"/> }.into_any(),
                None => view! { <p class="error-text">{tr("No runtime information")}</p> }.into_any(),
                Some(info) => {
                    view! {
                        <TextInformationGrid items=runtime_items(&info)/>
                        <RuntimeDetails runtime=info/>
                    }
                        .into_any()
                }
            }}
        </ReloadableCard>
    }
}

/// A card with a text grid that is loading, missing, or there.
fn information_view(loading: bool, items: Option<Vec<Item>>, missing: &'static str) -> AnyView {
    if loading {
        return view! { <Skeleton height="4rem"/> }.into_any();
    }
    match items {
        Some(items) => view! { <TextInformationGrid items=items/> }.into_any(),
        None => view! { <p class="error-text">{tr(missing)}</p> }.into_any(),
    }
}

#[component]
pub fn SystemInformation() -> impl IntoView {
    let store = use_store();
    let version = Query::new(client::fetch_valetudo_version_information);
    let properties = Query::new(client::fetch_robot_properties);
    let host = Query::new(client::fetch_system_host_info);
    host.refetch_every(5_000);

    // A query that failed is no longer pending; the card then shows what the
    // other one delivered.
    let robot_view = move || {
        let loading = (store.robot_information.is_pending()
            && store.robot_information.error().is_none())
            || properties.is_pending();
        let items = store
            .robot_information
            .with(|information| properties.with(|properties| robot_items(information, properties)));
        information_view(loading, items, "No robot information")
    };
    let valetudo_view = move || {
        let loading = version.is_pending() || store.valetudo_information.is_pending();
        let items = version.with(|version| {
            store
                .valetudo_information
                .with(|information| valetudo_items(version, information))
        });
        information_view(loading, items, "No valetudo information")
    };
    let host_view = move || {
        let Some(info) = host.data() else {
            return if host.is_pending() {
                view! { <Skeleton height="12rem"/> }.into_any()
            } else {
                view! { <p class="secondary-text">{tr("No system host information")}</p> }.into_any()
            };
        };
        let memory = memory_bar(&info.mem);
        let last_cpu = info.cpus.len().saturating_sub(1);
        view! {
            <TextInformationGrid items=host_items(&info)/>
            <div class="system-bars">
                <span class="caption">{tr("System Memory (RAM)")}</span>
                <RatioBar
                    total=memory.total
                    total_label=memory.total_label
                    partitions=memory.partitions
                    none_legend_label=tr("Free")
                />
            </div>
            <div class="system-bars">
                <span class="caption">{tr("CPU Usage")}</span>
                {info
                    .cpus
                    .iter()
                    .enumerate()
                    .map(|(index, cpu)| {
                        view! {
                            <div class="system-cpu">
                                <RatioBar
                                    total=100.0
                                    partitions=cpu_partitions(&cpu.usage)
                                    hide_legend=index != last_cpu
                                    none_legend_label=tr("idle")
                                />
                            </div>
                        }
                    })
                    .collect_view()}
            </div>
        }
        .into_any()
    };

    view! {
        <PaperContainer>
            <div class="system-cards">
                <ReloadableCard title=tr("Robot")>{robot_view}</ReloadableCard>
                <ReloadableCard title=tr("Valenada")>{valetudo_view}</ReloadableCard>
                <ReloadableCard
                    title=tr("System Host Information")
                    loading=Signal::derive(move || host.is_fetching())
                    on_reload=move |()| host.refetch()
                >
                    {host_view}
                </ReloadableCard>
                <SystemRuntimeInfoCard/>
            </div>
        </PaperContainer>
    }
}
