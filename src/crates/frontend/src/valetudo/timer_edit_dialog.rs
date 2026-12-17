//! The dialog for adding and editing a timer
//! (`valetudo/timers/TimerEditDialog.tsx`, `ActionControls.tsx`,
//! `PreActionControls.tsx`).
//!
//! Differences to the original: the weekdays are toggle buttons at every
//! screen width (the original switches to checkboxes on narrow screens,
//! which also allow deselecting every day), and the UTC time shown below the
//! time input is computed with the same offset that is used when saving.

use super::timer_logic::{
    action_label, add_segment, convert_timer, custom_order, is_valid_action, iteration_label,
    iterations, label_from_input, move_segment, parse_time_input, pre_action_label,
    pre_action_value, remove_segment, segment_config_field, segment_ids, segment_label,
    set_custom_order, set_iterations, set_pre_action, set_segment_config_field, time_label,
    toggle_weekday, MAX_LABEL_LENGTH, SEGMENT_FAN_SPEEDS, SEGMENT_OPERATION_MODES, SEGMENT_PASSES,
    SEGMENT_WATER_GRADES, WEEKDAYS,
};
use super::timers::timezone_offset;
use crate::api::client;
use crate::api::store::Query;
use crate::api::types::{
    Capability, Timer, TimerProperties, ValetudoTimerActionType, ValetudoTimerPreActionType,
};
use crate::components::{IconView, Spinner};
use crate::home::logic::{preset_friendly_name, selectable_presets};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;
use valetudo_types::{Json, JsonMap};

/// The browser's time zone name, e.g. "Europe/Berlin".
fn browser_time_zone() -> String {
    let options = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &js_sys::Object::new())
        .resolved_options();
    js_sys::Reflect::get(&options, &"timeZone".into())
        .ok()
        .and_then(|zone| zone.as_string())
        .unwrap_or_else(|| "local time".to_owned())
}

fn pre_action_capability(pre_action: ValetudoTimerPreActionType) -> Capability {
    match pre_action {
        ValetudoTimerPreActionType::FanSpeedControl => Capability::FanSpeedControl,
        ValetudoTimerPreActionType::WaterUsageControl => Capability::WaterUsageControl,
        ValetudoTimerPreActionType::OperationModeControl => Capability::OperationModeControl,
    }
}

/// A divider with a section name on it.
#[component]
fn Section(title: &'static str) -> impl IntoView {
    view! { <div class="timer-section">{tr(title)}</div> }
}

/// "Set Fan to [preset]": a checkbox and the preset to select before the
/// timer's action runs.
#[component]
fn PreActionControl(
    pre_action: ValetudoTimerPreActionType,
    edit: RwSignal<Timer>,
) -> impl IntoView {
    let capability = pre_action_capability(pre_action);
    let existing = edit.with_untracked(|timer| pre_action_value(timer, pre_action));
    let enabled = RwSignal::new(existing.is_some());
    let selected = RwSignal::new(existing.unwrap_or_default());
    let presets = Query::new(move || client::fetch_preset_selections(capability));
    let available = Memo::new(move |_| {
        presets
            .with(|presets| presets.map(|presets| selectable_presets(presets)))
            .unwrap_or_default()
    });
    let apply = move || {
        edit.update(|timer| {
            set_pre_action(
                timer,
                pre_action,
                enabled.get_untracked(),
                &selected.get_untracked(),
                &available.get_untracked(),
            );
        });
    };

    view! {
        {move || {
            if presets.is_pending() {
                return view! { <div class="timer-pre-action"><Spinner/></div> }.into_any();
            }
            if presets.is_error() {
                return view! {
                    <p class="error-text">{tr("Error loading")} " " {capability.as_str()}</p>
                }
                    .into_any();
            }
            view! {
                <div class="timer-pre-action">
                    <label class="checkbox">
                        <input
                            type="checkbox"
                            prop:checked=move || enabled.get()
                            on:change=move |ev| {
                                enabled.set(event_target_checked(&ev));
                                apply();
                            }
                        />
                        <span>{tr(pre_action_label(pre_action))}</span>
                    </label>
                    <label class="field">
                        <span class="field-label">{tr("Preset")}</span>
                        <select
                            class="select"
                            on:change=move |ev| {
                                selected.set(event_target_value(&ev));
                                apply();
                            }
                        >
                            // Nothing is selected until the user picks a preset.
                            <option value="" selected=move || selected.with(String::is_empty) hidden=true></option>
                            {available
                                .get()
                                .into_iter()
                                .map(|preset| {
                                    let is_selected = selected.with_untracked(|s| *s == preset);
                                    view! {
                                        <option value=preset.clone() selected=is_selected>
                                            {tr(preset_friendly_name(&preset))}
                                        </option>
                                    }
                                })
                                .collect_view()}
                        </select>
                    </label>
                </div>
            }
                .into_any()
        }}
    }
}

/// One compact per-segment override dropdown. `field` is the key under a
/// segment's `segment_configs` entry; `options` are (value, label) pairs. The
/// empty value is a "Default" option that clears the field. With `numeric`,
/// the chosen value is stored as a JSON number (used for the pass count).
fn segment_config_select(
    edit: RwSignal<Timer>,
    id: String,
    field: &'static str,
    label: &'static str,
    current: String,
    options: Vec<(String, String)>,
    numeric: bool,
) -> impl IntoView {
    view! {
        <label class="field timer-segment-config-field">
            <span class="field-label">{tr(label)}</span>
            <select
                class="select"
                on:change=move |ev| {
                    let value = event_target_value(&ev);
                    let json = if value.is_empty() {
                        None
                    } else if numeric {
                        value.parse::<u64>().ok().map(Json::from)
                    } else {
                        Some(Json::String(value.clone()))
                    };
                    let id = id.clone();
                    edit.update(|timer| {
                        set_segment_config_field(&mut timer.action.params, &id, field, json);
                    });
                }
            >
                <option value="" selected=current.is_empty()>
                    {tr("Default")}
                </option>
                {options
                    .into_iter()
                    .map(|(value, text)| {
                        let is_selected = value == current;
                        view! {
                            <option value=value.clone() selected=is_selected>
                                {text}
                            </option>
                        }
                    })
                    .collect_view()}
            </select>
        </label>
    }
}

/// The four per-segment override dropdowns (fan, water, clean type, passes) for
/// one selected segment row. Values come from the current `params` snapshot, so
/// a parameter change re-renders the row with the new selection.
fn segment_config_controls(
    edit: RwSignal<Timer>,
    params: &JsonMap<String, Json>,
    id: &str,
) -> impl IntoView {
    let friendly = |values: &[&str]| {
        values
            .iter()
            .map(|v| ((*v).to_owned(), tr(preset_friendly_name(v))))
            .collect::<Vec<_>>()
    };
    let fan = friendly(&SEGMENT_FAN_SPEEDS);
    let water = friendly(&SEGMENT_WATER_GRADES);
    let mode = friendly(&SEGMENT_OPERATION_MODES);
    let passes = SEGMENT_PASSES
        .iter()
        .map(|n| (n.to_string(), iteration_label(*n)))
        .collect::<Vec<_>>();
    let value = |field| segment_config_field(params, id, field).unwrap_or_default();

    view! {
        <div class="timer-segment-config">
            {segment_config_select(edit, id.to_owned(), "fanSpeed", "Fan speed", value("fanSpeed"), fan, false)}
            {segment_config_select(edit, id.to_owned(), "waterGrade", "Water", value("waterGrade"), water, false)}
            {segment_config_select(edit, id.to_owned(), "operationMode", "Clean type", value("operationMode"), mode, false)}
            {segment_config_select(edit, id.to_owned(), "iterations", "Passes", value("iterations"), passes, true)}
        </div>
    }
}

/// The parameters of a segment cleanup: iterations, order and the segments.
#[component]
fn SegmentCleanupControls(edit: RwSignal<Timer>) -> impl IntoView {
    let properties = Query::new(client::fetch_map_segmentation_properties);
    let segments = Query::new(client::fetch_segments);
    let params = Memo::new(move |_| edit.with(|timer| timer.action.params.clone()));
    let update = move |change: &dyn Fn(&mut JsonMap<String, valetudo_types::Json>)| {
        edit.update(|timer| change(&mut timer.action.params));
    };
    // Index of the selected segment currently being dragged (drag-to-reorder).
    let dragging = RwSignal::new(None::<usize>);

    view! {
        {move || {
            if properties.is_pending() || segments.is_pending() {
                return view! { <Spinner/> }.into_any();
            }
            let (Some(properties), Some(segments)) = (properties.data(), segments.data()) else {
                return view! {
                    <p class="error-text">
                        {tr("Error loading")} " " {Capability::MapSegmentation.as_str()}
                    </p>
                }
                    .into_any();
            };
            let params = params.get();
            let selected_ids = segment_ids(&params);
            let iteration_count = iterations(&params);
            let range = properties.iteration_count;
            let available: Vec<_> = segments
                .iter()
                .filter(|segment| !selected_ids.contains(&segment.id))
                .map(|segment| (segment.id.clone(), segment_label(&segments, &segment.id)))
                .collect();
            let selected: Vec<_> = selected_ids
                .iter()
                .map(|id| (id.clone(), segment_label(&segments, id)))
                .collect();

            view! {
                <label class="field timer-iterations">
                    <span class="field-label">{tr("Iterations")}</span>
                    <select
                        class="select"
                        on:change=move |ev| {
                            if let Ok(count) = event_target_value(&ev).parse::<u64>() {
                                update(&|params| set_iterations(params, count));
                            }
                        }
                    >
                        {(u64::from(range.min)..=u64::from(range.max))
                            .map(|count| {
                                view! {
                                    <option value=count.to_string() selected=count == iteration_count>
                                        {iteration_label(count)}
                                    </option>
                                }
                            })
                            .collect_view()}
                    </select>
                </label>
                {properties
                    .custom_order_support
                    .then(|| {
                        view! {
                            <label class="checkbox">
                                <input
                                    type="checkbox"
                                    checked=custom_order(&params)
                                    on:change=move |ev| {
                                        let checked = event_target_checked(&ev);
                                        update(&|params| set_custom_order(params, checked));
                                    }
                                />
                                <span>{tr("Use custom order")}</span>
                            </label>
                        }
                    })}
                <div class="timer-segments">
                    <span class="timer-segments-header">{tr("Available segments")}</span>
                    {available
                        .into_iter()
                        .map(|(id, label)| {
                            view! {
                                <div class="timer-segment">
                                    <span>{label}</span>
                                    <button
                                        class="icon-button"
                                        aria-label="add"
                                        title=tr("Add")
                                        on:click=move |_| update(&|params| add_segment(params, &id))
                                    >
                                        <IconView icon=Icon::Plus/>
                                    </button>
                                </div>
                            }
                        })
                        .collect_view()}
                </div>
                <div class="timer-segments">
                    <span class="timer-segments-header">{tr("Selected segments")}</span>
                    {selected
                        .into_iter()
                        .enumerate()
                        .map(|(index, (id, label))| {
                            // Built before the remove button moves `id`.
                            let config = segment_config_controls(edit, &params, &id);
                            view! {
                                <div
                                    class="timer-segment timer-segment-draggable"
                                    draggable="true"
                                    on:dragstart=move |_| dragging.set(Some(index))
                                    on:dragend=move |_| dragging.set(None)
                                    on:dragover=move |ev: web_sys::DragEvent| ev.prevent_default()
                                    on:drop=move |ev: web_sys::DragEvent| {
                                        ev.prevent_default();
                                        if let Some(from) = dragging.get_untracked() {
                                            update(&|params| move_segment(params, from, index));
                                        }
                                        dragging.set(None);
                                    }
                                >
                                    <div class="timer-segment-main">
                                        <span class="timer-segment-handle" title=tr("Drag to reorder")>
                                            <IconView icon=Icon::Menu/>
                                        </span>
                                        <span class="timer-segment-label">{label}</span>
                                        <button
                                            class="icon-button"
                                            aria-label="remove"
                                            title=tr("Remove")
                                            on:click=move |_| update(&|params| remove_segment(params, &id))
                                        >
                                            <IconView icon=Icon::Minus/>
                                        </button>
                                    </div>
                                    {config}
                                </div>
                            }
                        })
                        .collect_view()}
                </div>
            }
                .into_any()
        }}
    }
}

/// The dialog. `timer_in_local_time` has an empty id for a new timer; the
/// timer handed to `on_save` is in local time as well.
#[component]
pub fn TimerEditDialog(
    timer_in_local_time: Timer,
    properties: TimerProperties,
    on_save: Callback<Timer>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    let is_new = timer_in_local_time.id.is_empty();
    let edit = RwSignal::new(timer_in_local_time);
    let valid = Memo::new(move |_| edit.with(|timer| is_valid_action(&timer.action)));
    let action_type = Memo::new(move |_| edit.with(|timer| timer.action.type_));
    let time_zone = browser_time_zone();
    let utc_time = move || {
        let utc = edit.with(|timer| convert_timer(timer, timezone_offset()));
        time_label(utc.hour, utc.minute)
    };
    let supported_actions = properties.supported_actions.clone();
    let supported_pre_actions = properties.supported_pre_actions.clone();

    view! {
        <div class="dialog-backdrop timer-dialog-backdrop">
            <div class="dialog timer-dialog" role="dialog" aria-modal="true">
                <h2 class="dialog-title">
                    {if is_new { tr("Add timer") } else { tr("Edit timer") }}
                </h2>
                <div class="dialog-content timer-dialog-content">
                    <Section title="General"/>
                    <label class="checkbox">
                        <input
                            type="checkbox"
                            prop:checked=move || edit.with(|timer| timer.enabled)
                            on:change=move |ev| {
                                let checked = event_target_checked(&ev);
                                edit.update(|timer| timer.enabled = checked);
                            }
                        />
                        <span>{tr("Enabled")}</span>
                    </label>
                    <label class="field timer-label">
                        <span class="field-label">{tr("Custom Label")}</span>
                        <span class="field-control">
                            <input
                                class="input"
                                type="text"
                                autocomplete="off"
                                maxlength=MAX_LABEL_LENGTH.to_string()
                                prop:value=move || {
                                    edit.with(|timer| timer.label.clone().unwrap_or_default())
                                }
                                on:input=move |ev| {
                                    let label = label_from_input(&event_target_value(&ev));
                                    edit.update(|timer| timer.label = label);
                                }
                            />
                        </span>
                    </label>

                    <Section title="Schedule"/>
                    <div class="timer-weekday-buttons" role="group">
                        {WEEKDAYS
                            .iter()
                            .map(|(label, dow)| {
                                let dow = *dow;
                                let is_selected = move || edit.with(|timer| timer.dow.contains(&dow));
                                view! {
                                    <button
                                        type="button"
                                        class="btn small"
                                        class:selected=is_selected
                                        aria-label=tr(label)
                                        aria-pressed=move || is_selected().to_string()
                                        on:click=move |_| {
                                            edit.update(|timer| {
                                                toggle_weekday(&mut timer.dow, dow);
                                            });
                                        }
                                    >
                                        {tr(label)}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                    <label class="field timer-time-input">
                        <span class="field-label">{tr("Select time (")} {time_zone} ")"</span>
                        <span class="field-control">
                            <input
                                class="input"
                                type="time"
                                prop:value=move || {
                                    edit.with(|timer| time_label(timer.hour, timer.minute))
                                }
                                on:input=move |ev| {
                                    if let Some((hour, minute)) = parse_time_input(
                                        &event_target_value(&ev),
                                    ) {
                                        edit.update(|timer| {
                                            timer.hour = hour;
                                            timer.minute = minute;
                                        });
                                    }
                                }
                            />
                        </span>
                    </label>
                    <p class="subtitle secondary-text timer-utc">"UTC: " {utc_time}</p>

                    {(!supported_pre_actions.is_empty())
                        .then(|| {
                            view! {
                                <Section title="Pre-Actions"/>
                                {supported_pre_actions
                                    .iter()
                                    .map(|pre_action| {
                                        view! { <PreActionControl pre_action=*pre_action edit=edit/> }
                                    })
                                    .collect_view()}
                            }
                        })}

                    <Section title="Action"/>
                    <label class="field timer-action-select">
                        <span class="field-label">{tr("Action")}</span>
                        <select
                            class="select"
                            on:change=move |ev| {
                                if let Some(new_type) = ValetudoTimerActionType::parse(
                                    &event_target_value(&ev),
                                ) {
                                    edit.update(|timer| {
                                        timer.action.type_ = new_type;
                                        timer.action.params = JsonMap::new();
                                    });
                                }
                            }
                        >
                            {supported_actions
                                .iter()
                                .map(|action| {
                                    let action = *action;
                                    view! {
                                        <option
                                            value=action.as_str()
                                            selected=move || action_type.get() == action
                                        >
                                            {tr(action_label(action))}
                                        </option>
                                    }
                                })
                                .collect_view()}
                        </select>
                    </label>
                    <div class="timer-action-controls">
                        {move || match action_type.get() {
                            // A full cleanup has no parameters.
                            ValetudoTimerActionType::FullCleanup => ().into_any(),
                            ValetudoTimerActionType::SegmentCleanup => {
                                view! { <SegmentCleanupControls edit=edit/> }.into_any()
                            }
                        }}
                    </div>
                </div>
                <div class="dialog-actions">
                    <button class="btn text" on:click=move |_| on_cancel.run(())>
                        {tr("Cancel")}
                    </button>
                    <button
                        class="btn text"
                        disabled=move || !valid.get()
                        on:click=move |_| on_save.run(edit.get_untracked())
                    >
                        {tr("Save")}
                    </button>
                </div>
            </div>
        </div>
    }
}
