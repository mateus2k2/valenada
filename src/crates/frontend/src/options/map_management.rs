//! The "Map Options" page (`options/MapManagement.tsx`): what the robot
//! offers around its map (persistent maps, mapping pass, reset, the
//! editors) and a few utilities built on the map data.

use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::Capability;
use crate::components::{
    ButtonListMenuItem, ConfirmationDialog, Dialog, IconView, LinkListMenuItem, ListMenu,
    ListMenuItem, PaperContainer, SpacerListMenuItem, Spinner, ToggleSwitchListMenuItem,
};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use crate::map::edit_logic::{map_export_file_name, map_export_json};
use crate::map::help;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::{JsCast, JsValue};

/// Offers `text` to the user as a file download.
fn download_json(file_name: &str, text: &str) -> Result<(), JsValue> {
    let parts = js_sys::Array::of1(&JsValue::from_str(text));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/json");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let link: web_sys::HtmlAnchorElement = document().create_element("a")?.unchecked_into();
    link.set_href(&url);
    link.set_download(file_name);
    link.click();
    // The download has its own reference by now.
    set_timeout(
        move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        },
        std::time::Duration::from_secs(60),
    );
    Ok(())
}

#[component]
pub fn MapManagement() -> impl IntoView {
    let store = use_store();
    let supports = |capability| {
        store
            .capabilities
            .with_untracked(|c| c.is_some_and(|c| c.contains(&capability)))
    };
    let persistent_map = supports(Capability::PersistentMapControl);
    let mapping_pass = supports(Capability::MappingPass);
    let map_reset = supports(Capability::MapReset);
    let segments = supports(Capability::MapSegmentEdit) || supports(Capability::MapSegmentRename);
    let restrictions = supports(Capability::CombinedVirtualRestrictions);
    let annotations = supports(Capability::MapAnnotations);
    let duststreaming = supports(Capability::Duststreaming);

    // Persistent maps: switching off deletes the map, so that is confirmed.
    let persistent_state = Query::new_if(persistent_map, client::fetch_persistent_map_state);
    let persistent_changing = RwSignal::new(false);
    let disable_dialog_open = RwSignal::new(false);
    let set_persistent = move |enable: bool| {
        store.run_command(
            persistent_changing,
            Capability::PersistentMapControl.as_str(),
            client::send_persistent_map_enabled(enable),
            move |()| persistent_state.refetch(),
        );
    };

    let mapping_pass_starting = RwSignal::new(false);
    let map_resetting = RwSignal::new(false);

    // Multi-map (b108gl custom endpoint): the robot's saved maps live on their
    // own page (SavedMapsPage). We fetch here only to decide whether to show the
    // link. On robots without the endpoint this 404s and the link stays hidden.
    let robot_maps = Query::new(client::fetch_robot_maps);

    // The spectator map is for robots that stream their camera.
    let duststreaming_configuration =
        Query::new_if(duststreaming, client::fetch_duststreaming_configuration);
    let spectator =
        move || duststreaming && duststreaming_configuration.with(|c| c.is_some_and(|c| c.enabled));

    let exporting = RwSignal::new(false);
    let export = move |()| {
        let Some(system_id) = store
            .valetudo_information
            .with_untracked(|i| i.map(|i| i.system_id.clone()))
        else {
            return;
        };
        store.run_command(
            exporting,
            "the map export",
            client::fetch_map_json(),
            move |raw| {
                let now: String = js_sys::Date::new_0().to_iso_string().into();
                let done = map_export_json(&raw)
                    .map_err(|e| e.to_string())
                    .and_then(|json| {
                        download_json(&map_export_file_name(&system_id, &now), &json)
                            .map_err(|e| format!("{e:?}"))
                    });
                if let Err(message) = done {
                    store.toast(format!("The map export failed:\n{message}"), true);
                }
            },
        );
    };

    view! {
        <PaperContainer>
            <ListMenu
                primary_header=tr("Robot-managed Map Features")
                secondary_header=tr("These features are managed and provided by the robot's firmware")
                help_text=tr_or(help::MAP_MANAGEMENT, help::MAP_MANAGEMENT_PT)
            >
                {persistent_map
                    .then(|| {
                        view! {
                            <ToggleSwitchListMenuItem
                                icon=Icon::Save
                                primary_label=tr("Persistent maps")
                                secondary_label=tr("Store a persistent map")
                                value=Signal::derive(move || {
                                    persistent_state.with(|s| s.is_some_and(|s| s.enabled))
                                })
                                disabled=Signal::derive(move || {
                                    persistent_state.is_fetching() || persistent_changing.get()
                                })
                                load_error=Signal::derive(move || persistent_state.is_error())
                                on_change=move |enable| {
                                    if enable {
                                        set_persistent(true);
                                    } else {
                                        disable_dialog_open.set(true);
                                    }
                                }
                            />
                        }
                    })}
                {mapping_pass
                    .then(|| {
                        view! {
                            <ButtonListMenuItem
                                icon=Icon::Layers
                                primary_label=tr("Mapping Pass")
                                secondary_label=tr("Create a new map")
                                button_label=tr("Go")
                                confirmation=(
                                    tr("Start mapping pass?"),
                                    tr("Do you really want to start a mapping pass?"),
                                )
                                loading=mapping_pass_starting
                                action=move |()| {
                                    store
                                        .run_command(
                                            mapping_pass_starting,
                                            Capability::MappingPass.as_str(),
                                            client::send_start_mapping_pass(),
                                            |()| {},
                                        );
                                }
                            />
                        }
                    })}
                {map_reset
                    .then(|| {
                        view! {
                            <ButtonListMenuItem
                                icon=Icon::LayersClear
                                primary_label=tr("Map Reset")
                                secondary_label=tr("Delete the current map")
                                button_label=tr("Go")
                                button_color="error"
                                confirmation=(
                                    tr("Reset map?"),
                                    tr("Do you really want to reset the map?"),
                                )
                                loading=map_resetting
                                action=move |()| {
                                    store
                                        .run_command(
                                            map_resetting,
                                            Capability::MapReset.as_str(),
                                            client::send_map_reset(),
                                            |()| {},
                                        );
                                }
                            />
                        }
                    })}
                {((persistent_map || mapping_pass || map_reset) && (segments || restrictions))
                    .then(|| view! { <SpacerListMenuItem/> })}
                {segments
                    .then(|| {
                        view! {
                            <LinkListMenuItem
                                url="/options/map_management/segments"
                                icon=Icon::Mode
                                primary_label=tr("Segment Management")
                                secondary_label=tr("Modify the maps segments")
                            />
                        }
                    })}
                {restrictions
                    .then(|| {
                        view! {
                            <LinkListMenuItem
                                url="/options/map_management/virtual_restrictions"
                                icon=Icon::Blocked
                                primary_label=tr("Virtual Restriction Management")
                                secondary_label=tr("Create, modify and delete various virtual restrictions")
                            />
                        }
                    })}
                {annotations
                    .then(|| {
                        view! {
                            <LinkListMenuItem
                                url="/options/map_management/annotations"
                                icon=Icon::Note
                                primary_label=tr("Map Annotation Management")
                                secondary_label=tr("Create, modify and delete various other map stuff")
                            />
                        }
                    })}
                {move || {
                    (!robot_maps.data().unwrap_or_default().maps.is_empty())
                        .then(|| {
                            view! {
                                <LinkListMenuItem
                                    url="/options/map_management/saved_maps"
                                    icon=Icon::Map
                                    primary_label=tr("Saved Maps")
                                    secondary_label=tr("Switch between and rename stored maps")
                                />
                            }
                        })
                }}
            </ListMenu>
            <div class="list-menu-gap"></div>
            <ListMenu
                primary_header=tr("Map Utilities")
                secondary_header=tr("Do neat things with the map")
                help_text=tr_or(help::MAP_UTILITIES, help::MAP_UTILITIES_PT)
            >
                <LinkListMenuItem
                    url="/options/map_management/robot_coverage"
                    icon=Icon::Crop
                    primary_label=tr("Robot Coverage Map")
                    secondary_label=tr("Check the robots coverage")
                />
                {move || {
                    spectator()
                        .then(|| {
                            view! {
                                <LinkListMenuItem
                                    url="/options/map_management/spectator"
                                    icon=Icon::Video
                                    primary_label=tr("Spectator Map")
                                    secondary_label=tr("Watch it clean")
                                />
                            }
                        })
                }}
                <ButtonListMenuItem
                    icon=Icon::Download
                    primary_label=tr("Export ValetudoMap")
                    secondary_label=tr("Download a ValetudoMap data export to use with other tools")
                    button_label=tr("Go")
                    loading=Signal::derive(move || {
                        exporting.get() || store.valetudo_information.is_pending()
                    })
                    action=export
                />
            </ListMenu>
            <ConfirmationDialog
                open=disable_dialog_open
                title=tr("Disable persistent maps?")
                on_accept=Callback::new(move |()| set_persistent(false))
            >
                <p>
                    {tr("Do you really want to disable persistent maps?")} <br/>
                    {tr("This will delete the currently stored map.")}
                </p>
            </ConfirmationDialog>
        </PaperContainer>
    }
}

/// The "Saved Maps" page: the robot's stored maps (one per floor), where you
/// switch the active map and rename maps (rename is a local display-name
/// override; the robot's own name isn't editable cloud-free).
#[component]
pub fn SavedMapsPage() -> impl IntoView {
    let store = use_store();
    let robot_maps = Query::new(client::fetch_robot_maps);

    let switching = RwSignal::new(None::<i64>);
    let switch_map = Callback::new(move |id: i64| {
        switching.set(Some(id));
        spawn_local(async move {
            let result = client::switch_robot_map(id).await;
            switching.set(None);
            match result {
                Ok(()) => {
                    store.toast(tr("Switched map"), false);
                    robot_maps.refetch();
                }
                Err(e) => store.toast(format!("Failed to switch map: {e}"), true),
            }
        });
    });

    // Rename dialog shared across rows.
    let renaming = RwSignal::new(None::<i64>);
    let editor = RwSignal::new(String::new());
    let saving = RwSignal::new(false);
    let open_rename = Callback::new(move |(id, current): (i64, String)| {
        editor.set(current);
        renaming.set(Some(id));
    });
    let close_rename = Callback::new(move |()| renaming.set(None));
    let save_rename = move || {
        let Some(id) = renaming.get_untracked() else {
            return;
        };
        let name = editor.get_untracked();
        saving.set(true);
        spawn_local(async move {
            let result = client::rename_robot_map(id, name).await;
            saving.set(false);
            match result {
                Ok(()) => {
                    store.toast(tr("Renamed map"), false);
                    renaming.set(None);
                    robot_maps.refetch();
                }
                Err(e) => store.toast(format!("Failed to rename: {e}"), true),
            }
        });
    };

    view! {
        <PaperContainer>
            <ListMenu
                primary_header=tr("Saved Maps")
                secondary_header=tr("Switch between the maps the robot has stored (e.g. one per floor), and rename them")
            >
                {move || {
                    let data = robot_maps.data().unwrap_or_default();
                    if data.maps.is_empty() {
                        view! {
                            <ListMenuItem
                                icon=Icon::Map
                                primary_label=tr("No saved maps")
                                secondary_label=tr("This robot has no stored maps yet")
                            >
                                {""}
                            </ListMenuItem>
                        }
                            .into_any()
                    } else {
                        data.maps
                            .into_iter()
                            .map(|m| {
                                let id = m.id;
                                let stored = m.name.clone();
                                let label = if stored.trim().is_empty() {
                                    format!("Map {id}")
                                } else {
                                    stored.clone()
                                };
                                let edit_from = stored.clone();
                                let active = m.active;
                                view! {
                                    <ListMenuItem
                                        icon=Icon::Map
                                        primary_label=label
                                        secondary_label=if active {
                                            tr("Active")
                                        } else {
                                            tr("Switch to this map")
                                        }
                                    >
                                        {active.then(|| view! { <span class="map-row-active">{tr("Active")}</span> })}
                                        {(!active)
                                            .then(|| {
                                                view! {
                                                    <button
                                                        class="btn list-item-button"
                                                        disabled=move || switching.get() == Some(id)
                                                        on:click=move |_| switch_map.run(id)
                                                    >
                                                        {move || {
                                                            if switching.get() == Some(id) {
                                                                view! { <Spinner/> }.into_any()
                                                            } else {
                                                                tr("Switch").into_any()
                                                            }
                                                        }}
                                                    </button>
                                                }
                                            })}
                                        <button
                                            class="btn list-item-button"
                                            title=tr("Rename")
                                            on:click=move |_| open_rename.run((id, edit_from.clone()))
                                        >
                                            <IconView icon=Icon::Edit/>
                                        </button>
                                    </ListMenuItem>
                                }
                                    .into_any()
                            })
                            .collect_view()
                            .into_any()
                    }
                }}
            </ListMenu>
            <Dialog
                open=Signal::derive(move || renaming.get().is_some())
                title=tr("Rename map")
                on_close=close_rename
            >
                <div class="dialog-content">
                    <input
                        class="input text-edit-input"
                        type="text"
                        placeholder=tr("Map name")
                        prop:value=move || editor.get()
                        on:input=move |ev| editor.set(event_target_value(&ev))
                    />
                </div>
                <div class="dialog-actions">
                    <button
                        class="btn text"
                        disabled=move || saving.get()
                        on:click=move |_| save_rename()
                    >
                        {tr("Save")}
                    </button>
                    <button class="btn text" on:click=move |_| renaming.set(None)>
                        {tr("Cancel")}
                    </button>
                </div>
            </Dialog>
        </PaperContainer>
    }
}

/// The page for a route below `/options/map_management`, or `None`.
pub fn map_page(route: &str) -> Option<AnyView> {
    use crate::map::coverage_map::RobotCoverageMapPage;
    use crate::map::edit_logic::EditMode;
    use crate::map::edit_map::EditMapPage;
    use crate::map::spectator_map::SpectatorMapPage;
    Some(match route {
        "/options/map_management" => view! { <MapManagement/> }.into_any(),
        "/options/map_management/saved_maps" => view! { <SavedMapsPage/> }.into_any(),
        "/options/map_management/segments" => {
            view! { <EditMapPage mode=EditMode::Segments/> }.into_any()
        }
        "/options/map_management/virtual_restrictions" => {
            view! { <EditMapPage mode=EditMode::VirtualRestrictions/> }.into_any()
        }
        "/options/map_management/annotations" => {
            view! { <EditMapPage mode=EditMode::Annotations/> }.into_any()
        }
        "/options/map_management/robot_coverage" => view! { <RobotCoverageMapPage/> }.into_any(),
        "/options/map_management/spectator" => view! { <SpectatorMapPage/> }.into_any(),
        _ => return None,
    })
}
