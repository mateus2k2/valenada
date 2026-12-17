//! Settings lists (`components/list_menu/*`): a [`ListMenu`] with a header
//! holds rows that each pair a description with one control.
//!
//! Rows are separated by dividers automatically (pure CSS: a row following a
//! row gets a line), except next to a [`SpacerListMenuItem`]. Rows that are
//! not rendered (unsupported capability) leave no trace.

use super::form::transformed_input;
use super::{ConfirmationDialog, Dialog, HelpButton, IconView, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::router::href;
use leptos::prelude::*;
use leptos::text_prop::TextProp;

/// A list of setting rows with a two-line header and optional help button
/// (`help_text` is Markdown).
#[component]
pub fn ListMenu(
    #[prop(into)] primary_header: String,
    #[prop(into)] secondary_header: String,
    #[prop(optional, into)] help_text: Option<String>,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="list-menu">
            <div class="list-menu-header">
                <div class="list-item-text">
                    <span>{primary_header}</span>
                    <span class="secondary-text">{secondary_header}</span>
                </div>
                {help_text.map(|text| view! { <HelpButton help_text=text/> })}
            </div>
            {children()}
        </div>
    }
}

/// The frame all rows share: avatar icon, two lines of text, then the
/// control passed as children. Use it directly for custom rows.
#[component]
pub fn ListMenuItem(
    #[prop(optional, into)] icon: Option<Icon>,
    #[prop(into)] primary_label: TextProp,
    #[prop(optional, into)] secondary_label: Option<TextProp>,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="list-item">
            {icon
                .map(|icon| {
                    view! {
                        <span class="list-item-avatar">
                            <IconView icon=icon/>
                        </span>
                    }
                })}
            <div class="list-item-text">
                <span>{move || primary_label.get().to_string()}</span>
                {secondary_label
                    .map(|label| {
                        view! { <span class="secondary-text">{move || label.get().to_string()}</span> }
                    })}
            </div>
            {children()}
        </div>
    }
}

/// A row with an on/off switch. `on_change` gets the value the user picked;
/// `value` should follow the backend's state.
#[component]
pub fn ToggleSwitchListMenuItem(
    icon: Icon,
    #[prop(into)] primary_label: TextProp,
    #[prop(into)] secondary_label: TextProp,
    #[prop(into)] value: Signal<bool>,
    #[prop(optional, into)] disabled: Signal<bool>,
    /// Shows "Error" instead of the switch.
    #[prop(optional, into)]
    load_error: Signal<bool>,
    #[prop(into)] on_change: Callback<bool>,
) -> impl IntoView {
    view! {
        <ListMenuItem icon=icon primary_label=primary_label secondary_label=secondary_label>
            {move || {
                if load_error.get() {
                    view! { <span class="error-text list-item-error">{tr("Error")}</span> }.into_any()
                } else {
                    view! {
                        <label class="switch">
                            <input
                                type="checkbox"
                                prop:checked=move || value.get()
                                disabled=move || disabled.get()
                                on:change=move |ev| on_change.run(event_target_checked(&ev))
                            />
                            <span class="switch-track"></span>
                        </label>
                    }
                        .into_any()
                }
            }}
        </ListMenuItem>
    }
}

/// One choice of a [`SelectListMenuItem`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// A row with a drop-down. `on_change` gets the picked option's value.
#[component]
pub fn SelectListMenuItem(
    icon: Icon,
    #[prop(into)] primary_label: TextProp,
    #[prop(into)] secondary_label: TextProp,
    #[prop(into)] options: Signal<Vec<SelectOption>>,
    /// The `value` of the current option.
    #[prop(into)]
    value: Signal<String>,
    #[prop(optional, into)] disabled: Signal<bool>,
    /// Shows a spinner instead of the drop-down.
    #[prop(optional, into)]
    loading_options: Signal<bool>,
    /// Shows "Error" instead of the drop-down.
    #[prop(optional, into)]
    load_error: Signal<bool>,
    #[prop(into)] on_change: Callback<String>,
) -> impl IntoView {
    view! {
        <ListMenuItem icon=icon primary_label=primary_label secondary_label=secondary_label>
            {move || {
                if loading_options.get() {
                    view! { <Spinner/> }.into_any()
                } else if load_error.get() {
                    view! { <span class="error-text list-item-error">{tr("Error")}</span> }.into_any()
                } else {
                    view! {
                        <select
                            class="select"
                            disabled=move || disabled.get()
                            on:change=move |ev| on_change.run(event_target_value(&ev))
                        >
                            {move || {
                                let current = value.get();
                                options
                                    .get()
                                    .into_iter()
                                    .map(|o| {
                                        let selected = o.value == current;
                                        view! {
                                            <option value=o.value selected=selected>
                                                {o.label}
                                            </option>
                                        }
                                    })
                                    .collect_view()
                            }}
                        </select>
                    }
                        .into_any()
                }
            }}
        </ListMenuItem>
    }
}

/// A row with a button. With `confirmation` (dialog title and body) the
/// action only runs after the user agreed.
#[component]
pub fn ButtonListMenuItem(
    #[prop(optional, into)] icon: Option<Icon>,
    #[prop(into)] primary_label: TextProp,
    #[prop(into)] secondary_label: TextProp,
    #[prop(into)] button_label: String,
    /// One of "success", "info", "warning", "error".
    #[prop(optional)]
    button_color: Option<&'static str>,
    #[prop(optional, into)] confirmation: Option<(String, String)>,
    /// Disables the button and shows a spinner in it.
    #[prop(optional, into)]
    loading: Signal<bool>,
    #[prop(into)] action: Callback<()>,
) -> impl IntoView {
    let dialog_open = RwSignal::new(false);
    let has_confirmation = confirmation.is_some();
    let class = format!("btn list-item-button {}", button_color.unwrap_or(""));
    let button_label = StoredValue::new(button_label);
    view! {
        <div class="list-item">
            {icon
                .map(|icon| {
                    view! {
                        <span class="list-item-avatar">
                            <IconView icon=icon/>
                        </span>
                    }
                })}
            <div class="list-item-text">
                <span>{move || primary_label.get().to_string()}</span>
                <span class="secondary-text">{move || secondary_label.get().to_string()}</span>
            </div>
            <button
                class=class
                disabled=move || loading.get()
                on:click=move |_| {
                    if has_confirmation {
                        dialog_open.set(true);
                    } else {
                        action.run(());
                    }
                }
            >
                {move || {
                    if loading.get() {
                        view! { <Spinner/> }.into_any()
                    } else {
                        button_label.get_value().into_any()
                    }
                }}
            </button>
            // Inside the row so that it does not disturb the dividers.
            {confirmation
                .map(|(title, body)| {
                    let body = StoredValue::new(body);
                    view! {
                        <ConfirmationDialog open=dialog_open title=title on_accept=action>
                            <p class="pre-wrap">{body.get_value()}</p>
                        </ConfirmationDialog>
                    }
                })}
        </div>
    }
}

/// A row with an edit button that opens a dialog with one text field.
/// `validating_transformer` is applied to every keystroke (e.g. to strip
/// invalid characters); `on_save` gets the text when "Save" is clicked.
#[component]
pub fn TextEditModalListMenuItem(
    icon: Icon,
    #[prop(into)] primary_label: TextProp,
    #[prop(into)] secondary_label: TextProp,
    #[prop(into)] dialog_title: String,
    #[prop(optional, into)] dialog_description: String,
    #[prop(optional, into)] validating_transformer: Option<Callback<String, String>>,
    #[prop(into)] value: Signal<String>,
    #[prop(optional, into)] loading: Signal<bool>,
    #[prop(into)] on_save: Callback<String>,
) -> impl IntoView {
    let dialog_open = RwSignal::new(false);
    let editor_value = RwSignal::new(String::new());
    let description = StoredValue::new(dialog_description);
    let close = Callback::new(move |()| dialog_open.set(false));
    view! {
        <div class="list-item">
            <span class="list-item-avatar">
                <IconView icon=icon/>
            </span>
            <div class="list-item-text">
                <span>{move || primary_label.get().to_string()}</span>
                <span class="secondary-text">{move || secondary_label.get().to_string()}</span>
            </div>
            <button
                class="btn list-item-button"
                title=tr("Edit")
                disabled=move || loading.get()
                on:click=move |_| {
                    editor_value.set(value.get_untracked());
                    dialog_open.set(true);
                }
            >
                {move || {
                    if loading.get() {
                        view! { <Spinner/> }.into_any()
                    } else {
                        view! { <IconView icon=Icon::Edit/> }.into_any()
                    }
                }}
            </button>
            <Dialog open=dialog_open title=dialog_title on_close=close>
                <div class="dialog-content">
                    {move || {
                        let text = description.get_value();
                        (!text.is_empty()).then(|| view! { <p class="pre-wrap">{text}</p> })
                    }}
                    <input
                        class="input text-edit-input"
                        type="text"
                        prop:value=move || editor_value.get()
                        on:input=move |ev| {
                            let new = match validating_transformer {
                                Some(transform) => {
                                    transformed_input(&ev, |typed| transform.run(typed))
                                }
                                None => event_target_value(&ev),
                            };
                            editor_value.set(new);
                        }
                    />
                </div>
                <div class="dialog-actions">
                    <button
                        class="btn text"
                        on:click=move |_| {
                            on_save.run(editor_value.get_untracked());
                            dialog_open.set(false);
                        }
                    >
                        {tr("Save")}
                    </button>
                    <button class="btn text" on:click=move |_| dialog_open.set(false)>
                        {tr("Cancel")}
                    </button>
                </div>
            </Dialog>
        </div>
    }
}

/// A row that leads to another page; `url` is a route like
/// `/options/robot/quirks`.
#[component]
pub fn LinkListMenuItem(
    #[prop(into)] url: String,
    icon: Icon,
    #[prop(into)] primary_label: TextProp,
    #[prop(into)] secondary_label: TextProp,
) -> impl IntoView {
    view! {
        <a class="list-item list-item-link" href=href(&url)>
            <span class="list-item-avatar">
                <IconView icon=icon/>
            </span>
            <div class="list-item-text">
                <span>{move || primary_label.get().to_string()}</span>
                <span class="secondary-text">{move || secondary_label.get().to_string()}</span>
            </div>
            <IconView icon=Icon::ChevronRight/>
        </a>
    }
}

/// A section title inside a list.
#[component]
pub fn SubHeaderListMenuItem(
    #[prop(into)] primary_label: String,
    #[prop(optional, into)] icon: Option<Icon>,
) -> impl IntoView {
    view! {
        <div class="list-item list-subheader">
            {icon.map(|icon| view! { <IconView icon=icon/> })}
            <span>{primary_label}</span>
        </div>
    }
}

/// Vertical space between groups of rows (no dividers next to it).
#[component]
pub fn SpacerListMenuItem(#[prop(optional)] half_height: bool) -> impl IntoView {
    view! { <div class="list-spacer" class:half=half_height></div> }
}
