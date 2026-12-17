//! The robot controls on the home page (the original's `controls/`).

use super::logic::{
    basic_control_buttons, battery_label, battery_levels, battery_tone, dock_components,
    dock_components_tone, dock_status, preset_friendly_name, preset_index, robot_status,
    selectable_presets, DockContext, Tone,
};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{
    capability_to_preset_type, BasicControlCommand, Capability, DockTriggerCommand,
    ValetudoDataPointType,
};
use crate::map::layers::process_layers;
use valetudo_types::map::{entity_type, LayerType};
use valetudo_types::Json;
use crate::components::{ConfirmationDialog, ControlsCard, IconView, Spinner};
use crate::i18n::tr;
use crate::icons::{preset_icon, Icon, PresetKind};
use crate::util::format::{stat_name, stat_value};
use leptos::prelude::*;
use valetudo_types::state::{DockStatusValue, StateAttribute, StatusFlag, StatusValue};

#[component]
fn BasicControls() -> impl IntoView {
    let store = use_store();
    let executing = RwSignal::new(false);
    let confirm_open = RwSignal::new(false);
    let status = Memo::new(move |_| store.attributes.with(|a| a.and_then(|a| robot_status(a))));

    let execute = move |command: BasicControlCommand| {
        store.run_command(
            executing,
            Capability::BasicControl.as_str(),
            client::send_basic_control_command(command),
            move |()| store.attributes.refetch(),
        );
    };
    let send = move |command: BasicControlCommand| {
        // With a selection on the map, "start" might not be what was meant.
        if command == BasicControlCommand::Start && store.has_pending_map_action.get_untracked() {
            confirm_open.set(true);
        } else {
            execute(command);
        }
    };

    view! {
        <section class="card">
            {move || {
                if store.attributes.is_pending() {
                    return view! { <div class="skeleton"></div> }.into_any();
                }
                let Some((value, flag)) = status.get() else {
                    return view! {
                        <p class="error-text">{tr("Error loading basic controls")}</p>
                    }
                        .into_any();
                };
                view! {
                    <div class="button-group basic-controls">
                        {basic_control_buttons(value, flag)
                            .into_iter()
                            .map(|button| {
                                let (icon, filled) = match button.command {
                                    BasicControlCommand::Start => (Icon::Play, true),
                                    BasicControlCommand::Pause => (Icon::Pause, false),
                                    BasicControlCommand::Stop => (Icon::Stop, true),
                                    BasicControlCommand::Home => (Icon::Home, false),
                                };
                                view! {
                                    <button
                                        class="btn"
                                        title=tr(button.label)
                                        aria-label=tr(button.label)
                                        disabled=move || !button.enabled || executing.get()
                                        on:click=move |_| send(button.command)
                                    >
                                        <IconView icon=icon filled=filled/>
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                }
                    .into_any()
            }}
        </section>
        <ConfirmationDialog
            open=confirm_open
            title=tr("Are you sure you want to start a full cleanup?")
            on_accept=Callback::new(move |()| execute(BasicControlCommand::Start))
        >
            <p>{tr("You currently have a pending MapAction.")}</p>
            <p>
                <strong>{tr("Hint:")}</strong>
                <br/>
                {tr("You might instead be looking for the button on the bottom right of the map.")}
            </p>
        </ConfirmationDialog>
    }
}

#[component]
fn RobotStatus() -> impl IntoView {
    let store = use_store();
    let status = Memo::new(move |_| store.attributes.with(|a| a.and_then(|a| robot_status(a))));
    let batteries = Memo::new(move |_| {
        store
            .attributes
            .with(|a| a.map(|a| battery_levels(a)).unwrap_or_default())
    });
    let loading = Signal::derive(move || store.attributes.is_pending());

    view! {
        <ControlsCard icon=Icon::Robot title=tr("Robot") loading=loading>
            {move || {
                if store.attributes.is_error() {
                    view! { <p class="error-text">{tr("Error loading robot state")}</p> }.into_any()
                } else {
                    status
                        .get()
                        .map(|(value, flag)| {
                            let text = if flag == StatusFlag::None {
                                tr(value.as_str())
                            } else {
                                format!(
                                    "{} \u{2013} {}",
                                    tr(value.as_str()),
                                    tr(flag.as_str()),
                                )
                            };
                            view! { <span class="overline">{text}</span> }
                        })
                        .into_any()
                }
            }}
            <div class="batteries">
                {move || {
                    let levels = batteries.get();
                    let count = levels.len();
                    levels
                        .into_iter()
                        .enumerate()
                        .map(|(index, level)| {
                            let color = battery_tone(level).css_var();
                            view! {
                                <div class="battery">
                                    <span class="overline" style:color=color>
                                        {battery_label(index, count, level)}
                                    </span>
                                    <div class="progress">
                                        <div
                                            class="progress-bar"
                                            style:width=format!("{}%", level.clamp(0.0, 100.0))
                                            style:background-color=color
                                        ></div>
                                    </div>
                                </div>
                            }
                        })
                        .collect_view()
                }}
            </div>
        </ControlsCard>
    }
}

/// What marks a level on a preset slider: its icon where there is one, else
/// its name (`getPresetIconOrLabel` in the original's `presetUtils.tsx`).
fn preset_mark(capability: Capability, preset: &str) -> AnyView {
    let kind = match capability {
        Capability::FanSpeedControl => Some(PresetKind::FanSpeed),
        Capability::WaterUsageControl => Some(PresetKind::WaterGrade),
        Capability::OperationModeControl => Some(PresetKind::OperationMode),
        _ => None,
    };
    match kind.and_then(|kind| preset_icon(kind, preset)) {
        Some(icon) => view! {
            <svg class="icon preset-icon" viewBox="0 0 24 24" aria-hidden="true">
                <path class="faint" d=icon.faint></path>
                <path class="fill" d=icon.fill></path>
                <path d=icon.strong></path>
            </svg>
        }
        .into_any(),
        None => tr(preset_friendly_name(preset)).into_any(),
    }
}

#[component]
fn PresetSelection(capability: Capability, label: &'static str, icon: Icon) -> impl IntoView {
    let store = use_store();
    let open = RwSignal::new(false);
    let sending = RwSignal::new(false);
    let presets_query = Query::new(move || client::fetch_preset_selections(capability));
    let presets = Memo::new(move |_| {
        presets_query.with(|p| p.map(|p| selectable_presets(p)).unwrap_or_default())
    });
    let preset_type = capability_to_preset_type(capability);
    let current = Memo::new(move |_| {
        store.attributes.with(|a| {
            a?.iter().find_map(|a| match a {
                StateAttribute::PresetSelection { type_, value, .. }
                    if Some(*type_) == preset_type =>
                {
                    Some(value.clone())
                }
                _ => None,
            })
        })
    });
    // While a change is on its way, the slider shows what the user picked
    // rather than snapping back. We drop the optimistic pick only once the
    // robot actually reports that value (or after 5s) — a transient stale
    // reading that still shows the old value must not strand the slider.
    let picked = RwSignal::new(None::<usize>);
    Effect::new(move |_| {
        let confirmed = preset_index(&presets.get(), current.get().as_deref());
        if picked.get() == Some(confirmed) {
            picked.set(None);
        }
    });
    let slider_value = move || {
        picked
            .get()
            .unwrap_or_else(|| preset_index(&presets.get(), current.get().as_deref()))
    };
    let pending = move || sending.get() || picked.get().is_some();
    let commit = move |index: usize| {
        let Some(level) = presets.get_untracked().get(index).cloned() else {
            return;
        };
        if Some(&level) == current.get_untracked().as_ref() {
            picked.set(None);
            return;
        }
        picked.set(Some(index));
        set_timeout(
            move || {
                picked.try_set(None);
            },
            std::time::Duration::from_millis(5000),
        );
        store.run_command(
            sending,
            capability.as_str(),
            async move { client::update_preset_selection(capability, &level).await },
            move |()| store.attributes.refetch(),
        );
    };

    view! {
        <section class="card">
            <header class="card-header clickable" on:click=move |_| open.update(|o| *o = !*o)>
                <IconView icon=icon/>
                <h2>{tr(label)}</h2>
                <Show when=pending>
                    <Spinner/>
                </Show>
                <span class="grow"></span>
                <Show when=move || !pending()>
                    <span class="preset-value">
                        {move || {
                            current.get().map(|c| tr(preset_friendly_name(&c))).unwrap_or_default()
                        }}
                    </span>
                </Show>
                {move || {
                    let icon = if open.get() { Icon::ExpandLess } else { Icon::ExpandMore };
                    view! { <IconView icon=icon/> }
                }}
            </header>
            <div class="card-body preset-body" class:hidden=move || !open.get()>
                {move || {
                    if presets_query.is_pending() {
                        return view! { <div class="skeleton"></div> }.into_any();
                    }
                    if presets_query.is_error() || current.get().is_none() {
                        return view! {
                            <p class="error-text">{tr("Error loading")} " " {capability.as_str()}</p>
                        }
                            .into_any();
                    }
                    let options = presets.get();
                    let max = options.len().saturating_sub(1);
                    view! {
                        <input
                            type="range"
                            class="slider"
                            min="0"
                            max=max
                            step="1"
                            aria-label=tr(label)
                            prop:value=move || slider_value().to_string()
                            on:input=move |ev| {
                                picked.set(event_target_value(&ev).parse().ok());
                            }
                            on:change=move |ev| {
                                if let Ok(index) = event_target_value(&ev).parse() {
                                    commit(index);
                                }
                            }
                        />
                        <div class="slider-marks">
                            {options
                                .into_iter()
                                .enumerate()
                                .map(|(index, preset)| {
                                    let name = tr(preset_friendly_name(&preset));
                                    view! {
                                        <button
                                            class="slider-mark"
                                            class:selected=move || slider_value() == index
                                            title=name.clone()
                                            aria-label=name
                                            on:click=move |_| commit(index)
                                        >
                                            {preset_mark(capability, &preset)}
                                        </button>
                                    }
                                })
                                .collect_view()}
                        </div>
                    }
                        .into_any()
                }}
            </div>
        </section>
    }
}

#[component]
fn DockComponents() -> impl IntoView {
    let store = use_store();
    let components = Memo::new(move |_| {
        let supported = store
            .robot_information
            .with(|i| i.map(|i| i.model_details.supported_dock_components.clone()))
            .unwrap_or_default();
        store
            .attributes
            .with(|a| dock_components(&supported, a.map_or(&[], Vec::as_slice)))
    });
    let tone = move || dock_components_tone(&components.get());
    // Starts out open when something needs attention.
    let expanded = RwSignal::new(tone() != Tone::Green);

    view! {
        <Show when=move || !components.get().is_empty()>
            <div class="outlined">
                <div class="row clickable" on:click=move |_| expanded.update(|e| *e = !*e)>
                    <span class="subtitle grow">{tr("Components")}</span>
                    <span class="caption strong" style:color=move || tone().css_var()>
                        {move || if tone() == Tone::Green { tr("OK") } else { tr("Not OK") }}
                    </span>
                    {move || {
                        let icon = if expanded.get() { Icon::ExpandLess } else { Icon::ExpandMore };
                        view! { <IconView icon=icon/> }
                    }}
                </div>
                <div class="dock-components" class:hidden=move || !expanded.get()>
                    {move || {
                        components
                            .get()
                            .into_iter()
                            .map(|c| {
                                view! {
                                    <div class="dock-component">
                                        <span>{tr(c.label)}</span>
                                        <span class="caption strong" style:color=c.tone.css_var()>
                                            {tr(c.status_text)}
                                        </span>
                                    </div>
                                }
                            })
                            .collect_view()
                    }}
                </div>
            </div>
        </Show>
    }
}

#[component]
fn Dock() -> impl IntoView {
    let store = use_store();
    let executing = RwSignal::new(false);
    // Set when a mop command was sent; cleared when the dock state changes
    // or after 25 seconds.
    let feedback_pending = RwSignal::new(false);
    let supports = move |c| {
        store
            .capabilities
            .with_untracked(|caps| caps.is_some_and(|caps| caps.contains(&c)))
    };
    let clean_supported = supports(Capability::MopDockCleanManualTrigger);
    let dry_supported = supports(Capability::MopDockDryManualTrigger);
    let empty_supported = supports(Capability::AutoEmptyDockManualTrigger);

    let dock_state = Memo::new(move |_| store.attributes.with(|a| a.and_then(|a| dock_status(a))));
    Effect::new(move |_| {
        dock_state.track();
        feedback_pending.set(false);
    });
    let context = Memo::new(move |_| {
        store
            .attributes
            .with(|a| DockContext::from_attributes(a?, executing.get(), feedback_pending.get()))
    });
    let loading = Signal::derive(move || {
        store.attributes.is_pending() || store.robot_information.is_pending()
    });
    let wait_for_feedback = move || {
        feedback_pending.set(true);
        set_timeout(
            move || {
                feedback_pending.try_set(false);
            },
            std::time::Duration::from_millis(25_000),
        );
    };
    let trigger = |stops: bool| {
        if stops {
            DockTriggerCommand::Stop
        } else {
            DockTriggerCommand::Start
        }
    };

    view! {
        <ControlsCard icon=Icon::Dock title=tr("Dock") loading=loading pending=feedback_pending>
            {move || {
                // The dock state only matters to robots that can wash or dry.
                let state_missing = (clean_supported || dry_supported) && dock_state.get().is_none();
                let Some(ctx) = context.get().filter(|_| !state_missing) else {
                    return view! {
                        <p class="error-text">{tr("Error loading dock controls")}</p>
                    }
                        .into_any();
                };
                let (clean, dry, empty) = (ctx.clean_button(), ctx.dry_button(), ctx.empty_button());
                view! {
                    <span class="overline">
                        {tr(dock_state.get().unwrap_or(DockStatusValue::Idle).as_str())}
                    </span>
                    <DockComponents/>
                    <div class="row wrap dock-buttons">
                        {clean_supported
                            .then(|| {
                                view! {
                                    <button
                                        class="btn grow"
                                        disabled=!clean.enabled
                                        on:click=move |_| {
                                            store
                                                .run_command(
                                                    executing,
                                                    Capability::MopDockCleanManualTrigger.as_str(),
                                                    client::send_mop_dock_clean_manual_trigger_command(
                                                        trigger(clean.stops),
                                                    ),
                                                    |()| {},
                                                );
                                            wait_for_feedback();
                                        }
                                    >
                                        <IconView icon=Icon::Water/>
                                        {tr(clean.label)}
                                    </button>
                                }
                            })}
                        {dry_supported
                            .then(|| {
                                view! {
                                    <button
                                        class="btn grow"
                                        disabled=!dry.enabled
                                        on:click=move |_| {
                                            store
                                                .run_command(
                                                    executing,
                                                    Capability::MopDockDryManualTrigger.as_str(),
                                                    client::send_mop_dock_dry_manual_trigger_command(
                                                        trigger(dry.stops),
                                                    ),
                                                    |()| {},
                                                );
                                            wait_for_feedback();
                                        }
                                    >
                                        <IconView icon=Icon::Wind/>
                                        {tr(dry.label)}
                                    </button>
                                }
                            })}
                        {empty_supported
                            .then(|| {
                                view! {
                                    <button
                                        class="btn grow"
                                        disabled=!empty.enabled
                                        on:click=move |_| {
                                            store
                                                .run_command(
                                                    executing,
                                                    Capability::AutoEmptyDockManualTrigger.as_str(),
                                                    client::send_auto_empty_dock_manual_trigger_command(),
                                                    |()| {},
                                                );
                                        }
                                    >
                                        <IconView icon=Icon::Trash/>
                                        {tr(empty.label)}
                                    </button>
                                }
                            })}
                    </div>
                }
                    .into_any()
            }}
        </ControlsCard>
    }
}

#[component]
fn Attachments() -> impl IntoView {
    let store = use_store();
    let attachments = Memo::new(move |_| {
        store.attributes.with(|a| {
            a.map(|a| {
                a.iter()
                    .filter_map(|a| match a {
                        StateAttribute::Attachment {
                            type_, attached, ..
                        } => Some((*type_, *attached)),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
        })
    });
    let loading = Signal::derive(move || store.attributes.is_pending());

    view! {
        <ControlsCard icon=Icon::Attachment title=tr("Attachments") loading=loading>
            {move || match attachments.get() {
                None => {
                    view! { <p class="error-text">{tr("Error loading attachment state")}</p> }
                        .into_any()
                }
                Some(list) if list.is_empty() => {
                    view! { <p class="secondary-text">{tr("No attachments found")}</p> }.into_any()
                }
                Some(list) => {
                    view! {
                        <div class="button-group toggles">
                            {list
                                .into_iter()
                                .map(|(type_, attached)| {
                                    view! {
                                        <span class="toggle" class:selected=attached>
                                            {type_.as_str()}
                                        </span>
                                    }
                                })
                                .collect_view()}
                        </div>
                    }
                        .into_any()
                }
            }}
        </ControlsCard>
    }
}

#[component]
fn CurrentStatistics() -> impl IntoView {
    let statistics = Query::new(client::fetch_current_statistics);
    statistics.refetch_every(30_000);
    let loading = Signal::derive(move || statistics.is_pending());

    view! {
        <ControlsCard icon=Icon::Statistics title=tr("Current Statistics") loading=loading>
            {move || match statistics.data() {
                None => {
                    view! {
                        <p class="error-text">{tr("Error loading current statistics")}</p>
                    }
                        .into_any()
                }
                Some(stats) => {
                    view! {
                        <div class="row statistics">
                            {stats
                                .iter()
                                .map(|stat| {
                                    view! {
                                        <div class="statistic grow">
                                            <span class="subtitle">{stat_name(stat)}</span>
                                            <span>{stat_value(stat)}</span>
                                        </div>
                                    }
                                })
                                .collect_view()}
                        </div>
                    }
                        .into_any()
                }
            }}
        </ControlsCard>
    }
}

/// Live cleaning progress: an overall coverage bar (area cleaned so far vs the
/// map's total floor area) and the segment the robot is in right now. Shown only
/// while the robot is actively cleaning. All derived from data we already have —
/// current-statistics area, the map's layer areas, the robot-position entity and
/// the per-pixel segment lookup — since the firmware reports no cleaning plan.
#[component]
fn CleaningProgress() -> impl IntoView {
    let store = use_store();
    let statistics = Query::new(client::fetch_current_statistics);
    statistics.refetch_every(5_000);

    let cleaning = Memo::new(move |_| {
        matches!(
            store.attributes.with(|a| a.and_then(|a| robot_status(a))),
            Some((StatusValue::Cleaning, _))
        )
    });

    // Area cleaned so far (cm²).
    let cleaned = move || {
        statistics.with(|s| {
            s.and_then(|s| {
                s.iter()
                    .find(|d| d.type_ == ValetudoDataPointType::Area)
                    .map(|d| d.value)
            })
            .unwrap_or(0.0)
        })
    };
    // Total cleanable area (cm²): the floor plus all segment layers.
    let total = Memo::new(move |_| {
        store.map.with(|m| {
            m.map(|m| {
                m.layers
                    .iter()
                    .filter(|l| matches!(l.type_, LayerType::Floor | LayerType::Segment))
                    .filter_map(|l| l.meta_data.get("area").and_then(Json::as_f64))
                    .sum::<f64>()
            })
            .unwrap_or(0.0)
        })
    });
    let percent = move || {
        let t = total.get();
        if t <= 0.0 {
            0.0
        } else {
            (cleaned() / t * 100.0).clamp(0.0, 100.0)
        }
    };

    // Per-pixel segment lookup, rebuilt only when the map changes.
    let raster = Memo::new(move |_| {
        store
            .map
            .with(|m| m.map(|m| process_layers(&m.layers, m.pixel_size, false, &[])))
    });
    let current_segment = move || {
        store
            .map
            .with(|m| {
                let m = m?;
                let robot = m
                    .entities
                    .iter()
                    .find(|e| e.type_ == entity_type::ROBOT_POSITION && e.points.len() == 2)?;
                // Robot position is in cm; the lookup is in map pixels.
                let (px, py) = (
                    robot.points[0] as f64 / m.pixel_size as f64,
                    robot.points[1] as f64 / m.pixel_size as f64,
                );
                let id = raster.with(|r| {
                    r.as_ref()
                        .and_then(|r| r.intersecting_segment(px, py).map(str::to_owned))
                })?;
                m.segments().into_iter().find(|s| s.id == id).map(|s| s.name)
            })
            .flatten()
    };

    view! {
        <Show when=move || cleaning.get() fallback=|| ()>
            <ControlsCard icon=Icon::Statistics title=tr("Cleaning Progress")>
                <div class="clean-progress">
                    <div class="clean-progress-bar">
                        <div
                            class="clean-progress-fill"
                            style:width=move || format!("{:.0}%", percent())
                        ></div>
                    </div>
                    <div class="clean-progress-meta">
                        <span class="clean-progress-percent">
                            {move || format!("{:.0}%", percent())}
                        </span>
                        <span class="subtitle">
                            {move || {
                                format!(
                                    "{:.1} / {:.1} m²",
                                    cleaned() / 10000.0,
                                    total.get() / 10000.0,
                                )
                            }}
                        </span>
                    </div>
                    {move || {
                        current_segment()
                            .map(|name| {
                                view! {
                                    <div class="clean-progress-segment">
                                        <span class="subtitle">{tr("Now cleaning")}</span>
                                        <span>{name}</span>
                                    </div>
                                }
                            })
                    }}
                </div>
            </ControlsCard>
        </Show>
    }
}

/// All controls, each shown only if the robot has the capability for it.
#[component]
pub fn ControlsBody() -> impl IntoView {
    let store = use_store();
    let supports = move |c| {
        store
            .capabilities
            .with_untracked(|caps| caps.is_some_and(|caps| caps.contains(&c)))
    };
    let dock = [
        Capability::AutoEmptyDockManualTrigger,
        Capability::MopDockCleanManualTrigger,
        Capability::MopDockDryManualTrigger,
    ]
    .into_iter()
    .any(supports);
    let has_attachments = move || {
        store
            .robot_information
            .with(|i| i.is_some_and(|i| !i.model_details.supported_attachments.is_empty()))
    };

    view! {
        <div class="controls">
            {supports(Capability::BasicControl).then(|| view! { <BasicControls/> })}
            <RobotStatus/>
            {supports(Capability::OperationModeControl)
                .then(|| {
                    view! {
                        <PresetSelection
                            capability=Capability::OperationModeControl
                            label="Mode"
                            icon=Icon::Mode
                        />
                    }
                })}
            {supports(Capability::FanSpeedControl)
                .then(|| {
                    view! {
                        <PresetSelection
                            capability=Capability::FanSpeedControl
                            label="Fan"
                            icon=Icon::Fan
                        />
                    }
                })}
            {supports(Capability::WaterUsageControl)
                .then(|| {
                    view! {
                        <PresetSelection
                            capability=Capability::WaterUsageControl
                            label="Water"
                            icon=Icon::Water
                        />
                    }
                })}
            {dock.then(|| view! { <Dock/> })}
            <Show when=has_attachments>
                <Attachments/>
            </Show>
            {supports(Capability::CurrentStatistics).then(|| view! { <CleaningProgress/> })}
            {supports(Capability::CurrentStatistics).then(|| view! { <CurrentStatistics/> })}
        </div>
    }
}
