//! Form controls in the style of MUI's standard text field and checkbox.

use super::IconView;
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;

/// What the user typed into the input of `ev`, passed through `transform`.
/// If that changed the text, the field is corrected right away (a signal
/// that ends up with its old value would not touch the DOM).
pub fn transformed_input(
    ev: &leptos::ev::Event,
    transform: impl FnOnce(String) -> String,
) -> String {
    let typed = event_target_value(ev);
    let new = transform(typed.clone());
    if new != typed {
        event_target::<web_sys::HtmlInputElement>(ev).set_value(&new);
    }
    new
}

/// A labelled text input bound to `value`. With `error` set, the field is
/// red and shows the message below it; otherwise `helper_text`, if any.
/// `input_type` defaults to "text"; "password" adds a show/hide button.
#[component]
pub fn TextField(
    #[prop(into)] label: String,
    value: RwSignal<String>,
    #[prop(optional)] input_type: Option<&'static str>,
    #[prop(optional, into)] error: Signal<Option<String>>,
    #[prop(optional, into)] helper_text: Option<String>,
    #[prop(optional, into)] disabled: Signal<bool>,
    /// Text in front of the input, e.g. "mqtt://".
    #[prop(optional, into)]
    prefix: Signal<String>,
    #[prop(optional, into)] placeholder: Option<String>,
    /// Applied to what the user typed before it is stored, e.g. to strip
    /// characters that are not allowed.
    #[prop(optional, into)]
    transform: Option<Callback<String, String>>,
    /// Called after every change the user makes.
    #[prop(optional, into)]
    on_input: Option<Callback<String>>,
) -> impl IntoView {
    let input_type = input_type.unwrap_or("text");
    let is_password = input_type == "password";
    let reveal = RwSignal::new(false);
    let helper = StoredValue::new(helper_text);
    view! {
        <label class="field" class:invalid=move || error.with(Option::is_some)>
            <span class="field-label">{label}</span>
            <span class="field-control">
                {move || {
                    let prefix = prefix.get();
                    (!prefix.is_empty()).then(|| view! { <span class="field-prefix">{prefix}</span> })
                }}
                <input
                    class="input"
                    type=move || if is_password && reveal.get() { "text" } else { input_type }
                    placeholder=placeholder
                    autocomplete="off"
                    spellcheck="false"
                    disabled=move || disabled.get()
                    prop:value=move || value.get()
                    on:input=move |ev| {
                        let new = match transform {
                            Some(transform) => transformed_input(&ev, |typed| transform.run(typed)),
                            None => event_target_value(&ev),
                        };
                        value.set(new.clone());
                        if let Some(on_input) = on_input {
                            on_input.run(new);
                        }
                    }
                />
                {is_password
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="icon-button field-adornment"
                                title=tr("Toggle visibility")
                                on:click=move |ev| {
                                    ev.prevent_default();
                                    reveal.update(|r| *r = !*r);
                                }
                            >
                                {move || {
                                    let icon = if reveal.get() { Icon::EyeOff } else { Icon::Eye };
                                    view! { <IconView icon=icon/> }
                                }}
                            </button>
                        }
                    })}
            </span>
            {move || {
                error
                    .get()
                    .or_else(|| helper.get_value())
                    .map(|text| view! { <span class="field-helper">{text}</span> })
            }}
        </label>
    }
}

/// A checkbox with its label to the right, bound to `checked`.
#[component]
pub fn Checkbox(
    #[prop(into)] label: String,
    checked: RwSignal<bool>,
    #[prop(optional, into)] disabled: Signal<bool>,
    /// Called after every change the user makes.
    #[prop(optional, into)]
    on_change: Option<Callback<bool>>,
) -> impl IntoView {
    view! {
        <label class="checkbox">
            <input
                type="checkbox"
                prop:checked=move || checked.get()
                disabled=move || disabled.get()
                on:change=move |ev| {
                    let new = event_target_checked(&ev);
                    checked.set(new);
                    if let Some(on_change) = on_change {
                        on_change.run(new);
                    }
                }
            />
            <span>{label}</span>
        </label>
    }
}

/// A switch with its label to the right, bound to `checked`.
#[component]
pub fn LabelledSwitch(
    #[prop(into)] label: String,
    checked: RwSignal<bool>,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(optional, into)] on_change: Option<Callback<bool>>,
) -> impl IntoView {
    view! {
        <label class="labelled-switch">
            <span class="switch">
                <input
                    type="checkbox"
                    prop:checked=move || checked.get()
                    disabled=move || disabled.get()
                    on:change=move |ev| {
                        let new = event_target_checked(&ev);
                        checked.set(new);
                        if let Some(on_change) = on_change {
                            on_change.run(new);
                        }
                    }
                />
                <span class="switch-track"></span>
            </span>
            <span>{label}</span>
        </label>
    }
}
