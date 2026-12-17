//! The map editors: segments (join, split, rename, material), virtual
//! restrictions (walls, no-go and no-mop areas) and map annotations
//! (thresholds, curtains, ramps). Ports `EditMapPage.tsx`, `EditMap.tsx` and
//! `actions/edit_map_actions/*`.
//!
//! The geometry and the rules are in `client_structures.rs` and
//! `edit_logic.rs`; this file wires them to the canvas and the buttons.

use super::canvas::{
    CanvasConfig, CanvasHandle, CanvasUi, MapCanvasView, MapPageFrame, Paths, Taps,
};
use super::client_structures::{
    annotations_from_map, annotations_payload, cutting_line, remove_group, restrictions_from_map,
    restrictions_payload, to_api_point, ClientStructure, Group, LineKind,
};
use super::edit_logic::{
    can_edit, join_label, material_label, segment_material, segment_name, AddKind, EditMode,
    SegmentEditState,
};
use super::help;
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{
    Capability, MapSegmentEditJoinRequestParameters, MapSegmentEditSplitRequestParameters,
    MapSegmentMaterialControlRequestParameters, MapSegmentRenameRequestParameters,
};
use crate::components::{Dialog, HelpDialog, IconView, Spinner, TextField};
use crate::home::logic::robot_status;
use crate::i18n::tr;
use crate::icons::Icon;
use super::colors::segment_id;
use leptos::prelude::*;
use std::sync::Arc;
use std::time::Duration;
use valetudo_types::map::ValetudoMap;

type MapSignal = Signal<Option<Arc<ValetudoMap>>>;

/// The structures an editor starts with (and reloads on "Refresh").
fn structures_of(mode: EditMode, map: &ValetudoMap) -> Vec<ClientStructure> {
    match mode {
        EditMode::Segments => Vec::new(),
        EditMode::VirtualRestrictions => restrictions_from_map(map),
        EditMode::Annotations => annotations_from_map(map),
    }
}

/// One of the map editors, with the loading and error states of the page.
#[component]
pub fn EditMapPage(mode: EditMode) -> impl IntoView {
    view! {
        <MapPageFrame needs_status=true>
            <EditMap mode=mode/>
        </MapPageFrame>
    }
}

#[component]
fn EditMap(mode: EditMode) -> impl IntoView {
    let store = use_store();
    let map: MapSignal = Signal::derive(move || store.map.data());
    // Only a docked robot accepts map changes.
    let docked = Signal::derive(move || {
        can_edit(
            store
                .attributes
                .with(|a| a.and_then(|a| robot_status(a)).map(|(value, _)| value)),
        )
    });
    let initial = map.with_untracked(|m| m.as_ref().map(|m| structures_of(mode, m)));
    let ui = CanvasUi {
        selected_segments: RwSignal::new(Vec::new()),
        clients: RwSignal::new(initial.unwrap_or_default()),
        taps_enabled: docked,
    };
    let handle = CanvasHandle::new();
    let help_open = RwSignal::new(false);

    // The structures on screen are the user's work in progress, so map
    // updates do not touch them, except for the first one after saving,
    // which brings back what the robot made of it.
    // Like the original, a map counts as new when its nonce changed.
    let reload_on_update = StoredValue::new(false);
    let nonce =
        Memo::new(move |_| map.with(|m| m.as_ref().and_then(|m| m.nonce().map(str::to_owned))));
    Effect::new(move |previous: Option<()>| {
        nonce.track();
        if previous.is_some() && reload_on_update.get_value() {
            if let Some(current) = map.get_untracked() {
                reload_on_update.set_value(false);
                ui.clients.update(|clients| {
                    remove_group(clients, mode.group());
                    clients.extend(structures_of(mode, &current));
                });
            }
        }
    });

    let config = CanvasConfig {
        shows_entity: EditMode::shows_entity,
        segment_labels: mode.shows_segment_labels(),
        paths: mode.path_opacity().map_or(Paths::None, Paths::Dimmed),
        taps: if mode == EditMode::Segments {
            Taps::SelectSegments
        } else {
            Taps::Structures
        },
    };
    let help_text = match mode {
        EditMode::Segments => help::SEGMENT_EDIT,
        EditMode::VirtualRestrictions => help::VIRTUAL_RESTRICTION_EDIT,
        EditMode::Annotations => help::MAP_ANNOTATIONS,
    };

    view! {
        <div class="map-container">
            <MapCanvasView map=map config=config ui=ui handle=handle/>
            <div class="map-tools">
                <button class="fab" title=tr("Help") on:click=move |_| help_open.set(true)>
                    <IconView icon=Icon::Help/>
                </button>
            </div>
            <div class="map-actions edit">
                {match mode {
                    EditMode::Segments => {
                        view! { <SegmentActions ui=ui map=map handle=handle docked=docked/> }
                            .into_any()
                    }
                    _ => {
                        view! {
                            <StructureActions
                                mode=mode
                                ui=ui
                                map=map
                                handle=handle
                                docked=docked
                                reload_on_update=reload_on_update
                            />
                        }
                            .into_any()
                    }
                }}
            </div>
            <HelpDialog open=help_open help_text=tr(help_text)/>
        </div>
    }
}

/// A button of the action bar. Hidden unless `shown`; `busy` adds a spinner.
#[component]
fn ActionButton(
    icon: Icon,
    #[prop(into)] label: Signal<String>,
    #[prop(into, optional)] shown: Option<Signal<bool>>,
    #[prop(into, optional)] disabled: Signal<bool>,
    #[prop(into, optional)] busy: Signal<bool>,
    #[prop(into)] on_click: Callback<()>,
) -> impl IntoView {
    view! {
        <Show when=move || shown.is_none_or(|s| s.get())>
            <button
                class="btn map-action"
                disabled=move || disabled.get()
                on:click=move |_| on_click.run(())
            >
                <IconView icon=icon/>
                {move || label.get()}
                <Show when=move || busy.get()>
                    <Spinner/>
                </Show>
            </button>
        </Show>
    }
}

#[component]
fn SegmentActions(
    ui: CanvasUi,
    map: MapSignal,
    handle: CanvasHandle,
    docked: Signal<bool>,
) -> impl IntoView {
    let store = use_store();
    let supports = |capability| {
        store
            .capabilities
            .with_untracked(|c| c.is_some_and(|c| c.contains(&capability)))
    };
    let supports_edit = supports(Capability::MapSegmentEdit);
    let supports_rename = supports(Capability::MapSegmentRename);
    let supports_material = supports(Capability::MapSegmentMaterialControl);

    let buttons = Memo::new(move |_| {
        SegmentEditState {
            supports_edit,
            supports_rename,
            supports_material,
            selected: ui.selected_segments.with(Vec::len),
            has_cutting_line: ui.clients.with(|c| cutting_line(c).is_some()),
            can_edit: docked.get(),
        }
        .buttons()
    });
    // The names of the selected segments, in selection order.
    let names = Memo::new(move |_| {
        let selected = ui.selected_segments.get();
        map.with(|m| {
            selected
                .iter()
                .map(|id| match m {
                    Some(m) => segment_name(&m.layers, id),
                    None => id.clone(),
                })
                .collect::<Vec<_>>()
        })
    });
    let first_name = move || names.with(|n| n.first().cloned().unwrap_or_default());
    let pixel_size = move || map.with_untracked(|m| m.as_ref().map_or(5, |m| m.pixel_size));

    let joining = RwSignal::new(false);
    let splitting = RwSignal::new(false);
    let renaming = RwSignal::new(false);
    let setting_material = RwSignal::new(false);
    let rename_open = RwSignal::new(false);
    let material_open = RwSignal::new(false);
    let new_name = RwSignal::new(String::new());
    let new_material = RwSignal::new(String::new());
    let materials = Query::new_if(
        supports_material,
        client::fetch_map_segment_material_control_properties,
    );

    let clear = move || {
        ui.selected_segments.set(Vec::new());
        ui.clients
            .update(|clients| remove_group(clients, Group::CuttingLine));
    };
    // What the original does after every successful edit.
    let done = move |()| {
        store.attributes.refetch();
        clear();
    };

    // Join/split are slow: the robot only ACKs the request, then regenerates
    // the map a few seconds later. `processing` keeps the triggering button's
    // spinner (and the selection) alive until the new segmentation arrives — so
    // the UI isn't silent while the robot works. A signature of the segment-id
    // set tells us the regeneration landed (join removes an id, split adds one).
    let processing = RwSignal::new(false);
    let seg_signature = Memo::new(move |_| {
        map.with(|m| {
            m.as_ref().map(|m| {
                let mut ids: Vec<String> =
                    m.layers.iter().filter_map(|l| segment_id(l)).collect();
                ids.sort();
                ids
            })
        })
    });
    Effect::new(move |_| {
        seg_signature.track();
        if processing.get_untracked() {
            processing.set(false);
            clear();
        }
    });
    // Like `done`, but holds the busy state until the map reflects the edit
    // (or 25s, so a no-op edit can't spin forever). Keeps the selection so the
    // button that triggered it stays on screen, spinning, meanwhile.
    let done_structural = move |()| {
        store.attributes.refetch();
        processing.set(true);
        set_timeout(
            move || {
                processing.try_set(false);
            },
            Duration::from_millis(25_000),
        );
    };
    let single_selection = move || {
        let selected = ui.selected_segments.get_untracked();
        (docked.get_untracked() && selected.len() == 1).then(|| selected[0].clone())
    };

    let join = move |()| {
        let selected = ui.selected_segments.get_untracked();
        if !docked.get_untracked() || selected.len() != 2 {
            return;
        }
        let parameters = MapSegmentEditJoinRequestParameters {
            segment_a_id: selected[0].clone(),
            segment_b_id: selected[1].clone(),
        };
        store.run_command(
            joining,
            Capability::MapSegmentEdit.as_str(),
            async move { client::send_join_segments_command(&parameters).await },
            done_structural,
        );
    };
    let split = move |()| {
        let Some(segment_id) = single_selection() else {
            return;
        };
        let Some(line) = ui.clients.with_untracked(|c| cutting_line(c).copied()) else {
            return;
        };
        let size = pixel_size();
        let parameters = MapSegmentEditSplitRequestParameters {
            segment_id,
            p_a: to_api_point(line.a, size),
            p_b: to_api_point(line.b, size),
        };
        store.run_command(
            splitting,
            Capability::MapSegmentEdit.as_str(),
            async move { client::send_split_segment_command(&parameters).await },
            done_structural,
        );
    };
    let rename = move || {
        let Some(segment_id) = single_selection() else {
            return;
        };
        rename_open.set(false);
        let parameters = MapSegmentRenameRequestParameters {
            segment_id,
            name: new_name.get_untracked().trim().to_owned(),
        };
        store.run_command(
            renaming,
            Capability::MapSegmentRename.as_str(),
            async move { client::send_rename_segment_command(&parameters).await },
            done,
        );
    };
    let set_material = move || {
        let Some(segment_id) = single_selection() else {
            return;
        };
        material_open.set(false);
        let parameters = MapSegmentMaterialControlRequestParameters {
            segment_id,
            material: new_material.get_untracked(),
        };
        store.run_command(
            setting_material,
            Capability::MapSegmentMaterialControl.as_str(),
            async move { client::send_set_segment_material_command(&parameters).await },
            done,
        );
    };
    let add_cutting_line = move |()| {
        if let Some(center) = handle.viewport_center() {
            ui.clients.update(|clients| {
                clients.push(ClientStructure::new_line(LineKind::CuttingLine, center));
            });
        }
    };
    let open_rename = move |()| {
        new_name.set(first_name());
        rename_open.set(true);
    };
    let open_material = move |()| {
        let selected = ui.selected_segments.get_untracked();
        let current = match (selected.first(), map.get_untracked()) {
            (Some(id), Some(m)) => segment_material(&m.layers, id),
            _ => valetudo_types::map::material::GENERIC.to_owned(),
        };
        new_material.set(current);
        material_open.set(true);
    };

    view! {
        <ActionButton
            icon=Icon::Join
            label=Signal::derive(move || names.with(|n| join_label(n)))
            shown=Signal::derive(move || buttons.get().join.is_some())
            disabled=Signal::derive(move || {
                joining.get() || processing.get() || buttons.get().join != Some(true)
            })
            busy=Signal::derive(move || joining.get() || processing.get())
            on_click=join
        />
        <ActionButton
            icon=Icon::Cut
            label=Signal::derive(move || format!("Split {}", first_name()))
            shown=Signal::derive(move || buttons.get().split.is_some())
            disabled=Signal::derive(move || {
                splitting.get() || processing.get() || buttons.get().split != Some(true)
            })
            busy=Signal::derive(move || splitting.get() || processing.get())
            on_click=split
        />
        <ActionButton
            icon=Icon::Edit
            label=tr("Rename")
            shown=Signal::derive(move || buttons.get().rename.is_some())
            disabled=Signal::derive(move || renaming.get() || buttons.get().rename != Some(true))
            busy=renaming
            on_click=open_rename
        />
        <ActionButton
            icon=Icon::Mode
            label=tr("Material")
            shown=Signal::derive(move || buttons.get().material.is_some())
            disabled=Signal::derive(move || {
                setting_material.get() || buttons.get().material != Some(true)
            })
            busy=setting_material
            on_click=open_material
        />
        <ActionButton
            icon=Icon::Plus
            label=tr("Cutting Line")
            shown=Signal::derive(move || buttons.get().cutting_line.is_some())
            disabled=Signal::derive(move || {
                joining.get() || buttons.get().cutting_line != Some(true)
            })
            on_click=add_cutting_line
        />
        <ActionButton
            icon=Icon::Close
            label=tr("Clear")
            shown=Signal::derive(move || buttons.get().clear)
            on_click=move |()| clear()
        />
        {move || buttons.get().hint.map(|hint| view! { <span class="map-hint">{tr(hint)}</span> })}

        <Dialog
            open=rename_open
            title=tr("Rename Segment")
            on_close=Callback::new(move |()| rename_open.set(false))
        >
            <div
                class="dialog-content"
                on:keydown=move |ev| {
                    if ev.key() == "Enter" {
                        ev.prevent_default();
                        rename();
                    }
                }
            >
                <p>{move || format!("How should the segment '{}' be called?", first_name())}</p>
                <TextField label=tr("Segment name") value=new_name/>
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| rename_open.set(false)>
                    {tr("Cancel")}
                </button>
                <button class="btn text" on:click=move |_| rename()>
                    {tr("Rename")}
                </button>
            </div>
        </Dialog>
        <Dialog
            open=material_open
            title=tr("Segment Material")
            on_close=Callback::new(move |()| material_open.set(false))
        >
            <div class="dialog-content">
                <p>
                    {move || {
                        format!("What material is the floor of segment '{}' made of?", first_name())
                    }}
                </p>
                <Show when=move || !materials.is_pending() fallback=|| view! { <Spinner/> }>
                    <div class="radio-group" role="radiogroup">
                        {move || {
                            materials
                                .with(|p| p.map(|p| p.supported_materials.clone()))
                                .unwrap_or_default()
                                .into_iter()
                                .map(|material| {
                                    let label = tr(material_label(&material));
                                    let value = material.clone();
                                    view! {
                                        <label class="radio">
                                            <input
                                                type="radio"
                                                name="segment-material"
                                                prop:checked=move || new_material.get() == material
                                                on:change=move |_| new_material.set(value.clone())
                                            />
                                            <span>{label}</span>
                                        </label>
                                    }
                                })
                                .collect_view()
                        }}
                    </div>
                </Show>
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| material_open.set(false)>
                    {tr("Cancel")}
                </button>
                <button class="btn text" on:click=move |_| set_material()>
                    {tr("Save")}
                </button>
            </div>
        </Dialog>
    }
}

/// The action bar of the restrictions and annotations editors: save, add,
/// clear, refresh.
#[component]
fn StructureActions(
    mode: EditMode,
    ui: CanvasUi,
    map: MapSignal,
    handle: CanvasHandle,
    docked: Signal<bool>,
    reload_on_update: StoredValue<bool>,
) -> impl IntoView {
    let store = use_store();
    let capability = if mode == EditMode::Annotations {
        Capability::MapAnnotations
    } else {
        Capability::CombinedVirtualRestrictions
    };
    // What can be added depends on the capability's properties.
    let kinds: Query<Vec<AddKind>> = if mode == EditMode::Annotations {
        Query::new(|| async {
            client::fetch_map_annotations_properties()
                .await
                .map(|p| AddKind::for_annotations(&p.supported_annotation_types))
        })
    } else {
        Query::new(|| async {
            client::fetch_combined_virtual_restrictions_properties()
                .await
                .map(|p| AddKind::for_restrictions(&p.supported_restricted_zone_types))
        })
    };
    let saving = RwSignal::new(false);
    let menu_open = RwSignal::new(false);
    // The menu closes when its button gets disabled.
    Effect::new(move |_| {
        if saving.get() {
            menu_open.set(false);
        }
    });
    let count = move || {
        ui.clients
            .with(|c| c.iter().filter(|s| s.group() == mode.group()).count())
    };

    let on_saved = move |()| {
        store.attributes.refetch();
        if mode == EditMode::Annotations {
            store.map.refetch();
        }
        reload_on_update.set_value(true);
        store.toast(tr("Saved successfully"), false);
    };
    let save = move |()| {
        if !docked.get_untracked() {
            return;
        }
        let clients = ui.clients.get_untracked();
        let size = map.with_untracked(|m| m.as_ref().map_or(5, |m| m.pixel_size));
        if mode == EditMode::Annotations {
            let body = annotations_payload(&clients, size);
            store.run_command(
                saving,
                capability.as_str(),
                async move { client::send_map_annotations_update(&body).await },
                on_saved,
            );
        } else {
            let body = restrictions_payload(&clients, size);
            store.run_command(
                saving,
                capability.as_str(),
                async move { client::send_combined_virtual_restrictions_update(&body).await },
                on_saved,
            );
        }
    };
    let add = move |kind: AddKind| {
        if let Some(center) = handle.viewport_center() {
            ui.clients
                .update(|clients| clients.push(kind.create(center)));
        }
        menu_open.set(false);
    };
    let clear = move |()| {
        ui.clients
            .update(|clients| remove_group(clients, mode.group()));
    };
    let refresh = move |()| {
        let fresh = map.with_untracked(|m| m.as_ref().map(|m| structures_of(mode, m)));
        ui.clients.update(|clients| {
            remove_group(clients, mode.group());
            clients.extend(fresh.unwrap_or_default());
        });
    };

    view! {
        {move || {
            if kinds.is_error() {
                return view! {
                    <div class="map-properties-error">
                        <p class="error-text">{format!("Error loading {capability} properties")}</p>
                        <button class="btn contained" on:click=move |_| kinds.refetch()>
                            <IconView icon=Icon::Refresh/>
                            {tr("Retry")}
                        </button>
                    </div>
                }
                    .into_any();
            }
            if kinds.is_pending() {
                return view! { <Spinner/> }.into_any();
            }
            if !docked.get() {
                return view! { <span class="map-hint">{tr(&mode.docked_hint())}</span> }.into_any();
            }
            view! {
                <ActionButton
                    icon=Icon::Save
                    label=tr("Save")
                    disabled=saving
                    busy=saving
                    on_click=save
                />
                <div class="map-add" class:open=move || menu_open.get()>
                    <Show when=move || menu_open.get()>
                        <div class="map-add-backdrop" on:click=move |_| menu_open.set(false)></div>
                        <div class="map-add-menu">
                            {move || {
                                kinds
                                    .data()
                                    .unwrap_or_default()
                                    .into_iter()
                                    .map(|kind| {
                                        view! {
                                            <ActionButton
                                                icon=kind.icon()
                                                label=Signal::derive(move || {
                                                    ui.clients.with(|c| kind.label(c))
                                                })
                                                on_click=move |()| add(kind)
                                            />
                                        }
                                    })
                                    .collect_view()
                            }}
                        </div>
                    </Show>
                    <ActionButton
                        icon=Icon::Plus
                        label=tr("Add")
                        disabled=saving
                        on_click=move |()| menu_open.update(|open| *open = !*open)
                    />
                </div>
                <ActionButton
                    icon=Icon::Close
                    label=tr("Clear")
                    disabled=Signal::derive(move || count() == 0)
                    on_click=clear
                />
                <ActionButton icon=Icon::Refresh label=tr("Refresh") on_click=refresh/>
            }
                .into_any()
        }}
    }
}
