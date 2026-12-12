//! The "Map Options" page (`options/MapManagement.tsx`): what the robot
//! offers around its map (persistent maps, mapping pass, reset, the
//! editors) and a few utilities built on the map data.

use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::Capability;
use crate::components::{
    ButtonListMenuItem, ConfirmationDialog, LinkListMenuItem, ListMenu, ListMenuItem,
    PaperContainer, SpacerListMenuItem, ToggleSwitchListMenuItem,
};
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

    // Multi-map (b108gl custom endpoint): the robot's saved maps, shown only
    // when it keeps more than one. On robots without the endpoint this 404s and
    // the section stays hidden.
    let robot_maps = Query::new(client::fetch_robot_maps);
    let switching_map = RwSignal::new(None::<i64>);
    let switch_map = move |id: i64| {
        switching_map.set(Some(id));
        spawn_local(async move {
            let result = client::switch_robot_map(id).await;
            switching_map.set(None);
            match result {
                Ok(()) => {
                    store.toast("Switched map", false);
                    robot_maps.refetch();
                }
                Err(e) => store.toast(format!("Failed to switch map: {e}"), true),
            }
        });
    };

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
                primary_header="Robot-managed Map Features"
                secondary_header="These features are managed and provided by the robot's firmware"
                help_text=help::MAP_MANAGEMENT
            >
                {persistent_map
                    .then(|| {
                        view! {
                            <ToggleSwitchListMenuItem
                                icon=Icon::Save
                                primary_label="Persistent maps"
                                secondary_label="Store a persistent map"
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
                                primary_label="Mapping Pass"
                                secondary_label="Create a new map"
                                button_label="Go"
                                confirmation=(
                                    "Start mapping pass?".to_owned(),
                                    "Do you really want to start a mapping pass?".to_owned(),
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
                                primary_label="Map Reset"
                                secondary_label="Delete the current map"
                                button_label="Go"
                                button_color="error"
                                confirmation=(
                                    "Reset map?".to_owned(),
                                    "Do you really want to reset the map?".to_owned(),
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
                                primary_label="Segment Management"
                                secondary_label="Modify the maps segments"
                            />
                        }
                    })}
                {restrictions
                    .then(|| {
                        view! {
                            <LinkListMenuItem
                                url="/options/map_management/virtual_restrictions"
                                icon=Icon::Blocked
                                primary_label="Virtual Restriction Management"
                                secondary_label="Create, modify and delete various virtual restrictions"
                            />
                        }
                    })}
                {annotations
                    .then(|| {
                        view! {
                            <LinkListMenuItem
                                url="/options/map_management/annotations"
                                icon=Icon::Note
                                primary_label="Map Annotation Management"
                                secondary_label="Create, modify and delete various other map stuff"
                            />
                        }
                    })}
            </ListMenu>
            {move || {
                let data = robot_maps.data().unwrap_or_default();
                (data.maps.len() >= 2)
                    .then(|| {
                        view! {
                            <div class="list-menu-gap"></div>
                            <ListMenu
                                primary_header="Saved Maps"
                                secondary_header="Switch between the maps the robot has stored (e.g. one per floor)"
                            >
                                {data
                                    .maps
                                    .into_iter()
                                    .map(|m| {
                                        let id = m.id;
                                        let label = if m.name.trim().is_empty() {
                                            format!("Map {id}")
                                        } else {
                                            m.name.clone()
                                        };
                                        if m.active {
                                            view! {
                                                <ListMenuItem
                                                    icon=Icon::Map
                                                    primary_label=label
                                                >
                                                    <span class="map-row-active">"Active"</span>
                                                </ListMenuItem>
                                            }
                                                .into_any()
                                        } else {
                                            view! {
                                                <ButtonListMenuItem
                                                    icon=Icon::Map
                                                    primary_label=label
                                                    secondary_label="Switch to this map"
                                                    button_label="Switch"
                                                    loading=Signal::derive(move || {
                                                        switching_map.get() == Some(id)
                                                    })
                                                    action=move |()| switch_map(id)
                                                />
                                            }
                                                .into_any()
                                        }
                                    })
                                    .collect_view()}
                            </ListMenu>
                        }
                    })
            }}
            <div class="list-menu-gap"></div>
            <ListMenu
                primary_header="Map Utilities"
                secondary_header="Do neat things with the map"
                help_text=help::MAP_UTILITIES
            >
                <LinkListMenuItem
                    url="/options/map_management/robot_coverage"
                    icon=Icon::Crop
                    primary_label="Robot Coverage Map"
                    secondary_label="Check the robots coverage"
                />
                {move || {
                    spectator()
                        .then(|| {
                            view! {
                                <LinkListMenuItem
                                    url="/options/map_management/spectator"
                                    icon=Icon::Video
                                    primary_label="Spectator Map"
                                    secondary_label="Watch it clean"
                                />
                            }
                        })
                }}
                <ButtonListMenuItem
                    icon=Icon::Download
                    primary_label="Export ValetudoMap"
                    secondary_label="Download a ValetudoMap data export to use with other tools"
                    button_label="Go"
                    loading=Signal::derive(move || {
                        exporting.get() || store.valetudo_information.is_pending()
                    })
                    action=export
                />
            </ListMenu>
            <ConfirmationDialog
                open=disable_dialog_open
                title="Disable persistent maps?"
                on_accept=Callback::new(move |()| set_persistent(false))
            >
                <p>
                    "Do you really want to disable persistent maps?" <br/>
                    "This will delete the currently stored map."
                </p>
            </ConfirmationDialog>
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
