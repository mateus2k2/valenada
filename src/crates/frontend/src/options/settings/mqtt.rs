//! MQTT connectivity (`options/connectivity/MQTTConnectivityPage.tsx`):
//! connection status with statistics, and the configuration form.
//!
//! Differences to the original: the port is kept as text while editing and
//! "Save" stays disabled until it is a port number (the original would send
//! `null`); instead of an arrow popping up below the topic preview, the part
//! of the preview that the focused field controls is underlined.

use super::common::{save_setting, HeroIcon, SaveButton, StatusHero};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{MQTTConfiguration, MQTTStatus};
use crate::components::{
    transformed_input, DetailPageHeaderRow, IconView, InfoBox, LoadState, PaperContainer, Skeleton,
    TextInformationGrid,
};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::options::settings_logic::{
    extract_host_from_url, mqtt_config_for_saving, mqtt_invalid_fields, mqtt_state_label,
    mqtt_topic_preview, parse_port, sanitize_string_for_mqtt, sanitize_topic_prefix_input,
    MqttField,
};
use crate::util::format::bytes_to_humans;
use leptos::prelude::*;

/// What the form edits: the configuration, with the port as typed.
#[derive(Clone, Debug, PartialEq)]
struct Form {
    config: MQTTConfiguration,
    port: String,
}

type Getter = fn(&Form) -> String;
type Setter = fn(&mut Form, String);
type FlagGetter = fn(&Form) -> bool;
type FlagSetter = fn(&mut Form, bool);

/// The form state all inputs share.
#[derive(Clone, Copy)]
struct FormState {
    form: RwSignal<Option<Form>>,
    modified: RwSignal<bool>,
    /// Which part of the topic preview the focused field controls.
    focused: RwSignal<Option<TopicPart>>,
    invalid: Memo<Vec<MqttField>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopicPart {
    Prefix,
    Identifier,
}

impl FormState {
    fn text(self, get: Getter) -> String {
        self.form.with(|f| f.as_ref().map(get).unwrap_or_default())
    }

    fn flag(self, get: FlagGetter) -> bool {
        self.form.with(|f| f.as_ref().is_some_and(get))
    }

    fn set_text(self, set: Setter, value: String) {
        self.form.update(|f| {
            if let Some(f) = f {
                set(f, value);
            }
        });
        self.modified.set(true);
    }

    fn set_flag(self, set: FlagSetter, value: bool) {
        self.form.update(|f| {
            if let Some(f) = f {
                set(f, value);
            }
        });
        self.modified.set(true);
    }
}

/// One text input of the form (`MQTTInput`).
#[component]
fn MqttInput(
    state: FormState,
    title: &'static str,
    helper_text: &'static str,
    get: Getter,
    set: Setter,
    /// Set for required fields: which validation result marks it red.
    #[prop(optional)]
    required: Option<MqttField>,
    /// "number" or "password"; text otherwise.
    #[prop(optional)]
    input_type: Option<&'static str>,
    #[prop(optional)] multiline: bool,
    #[prop(optional, into)] placeholder: Signal<String>,
    /// Applied to what the user typed.
    #[prop(optional)]
    post_process: Option<fn(&str) -> String>,
    /// The part of the topic preview this field controls.
    #[prop(optional)]
    topic_part: Option<TopicPart>,
) -> impl IntoView {
    let input_type = input_type.unwrap_or("text");
    let is_password = input_type == "password";
    let reveal = RwSignal::new(false);
    let invalid = move || required.is_some_and(|field| state.invalid.with(|i| i.contains(&field)));
    let process = move |typed: String| match post_process {
        Some(post_process) => post_process(&typed),
        None => typed,
    };
    let label = if required.is_some() {
        format!("{} *", tr(title))
    } else {
        tr(title)
    };
    view! {
        <label class="field mqtt-field" class:invalid=invalid class:wide=multiline>
            <span class="field-label">{label}</span>
            <span class="field-control">
                {if multiline {
                    view! {
                        <textarea
                            class="input"
                            rows="3"
                            spellcheck="false"
                            prop:value=move || state.text(get)
                            on:input=move |ev| state.set_text(set, event_target_value(&ev))
                        ></textarea>
                    }
                        .into_any()
                } else {
                    view! {
                        <input
                            class="input"
                            type=move || if is_password && reveal.get() { "text" } else { input_type }
                            placeholder=move || placeholder.get()
                            autocomplete="off"
                            spellcheck="false"
                            prop:value=move || state.text(get)
                            on:input=move |ev| state.set_text(set, transformed_input(&ev, process))
                            on:focus=move |_| state.focused.set(topic_part)
                            on:blur=move |_| state.focused.set(None)
                        />
                    }
                        .into_any()
                }}
                {is_password
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="icon-button field-adornment"
                                title=tr("Toggle password visibility")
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
            <span class="field-helper">{tr(helper_text)}</span>
        </label>
    }
}

/// A titled group of inputs (`GroupBox`). With `toggle`, the title is a
/// checkbox and the content only shows while it is checked.
#[component]
fn GroupBox(
    state: FormState,
    title: &'static str,
    #[prop(optional)] toggle_get: Option<FlagGetter>,
    #[prop(optional)] toggle_set: Option<FlagSetter>,
    children: ChildrenFn,
) -> impl IntoView {
    let toggle = toggle_get.zip(toggle_set);
    let open = move || toggle.is_none_or(|(get, _)| state.flag(get));
    view! {
        <div class="group-box">
            {match toggle {
                Some((get, set)) => {
                    view! {
                        <label class="checkbox group-box-title">
                            <input
                                type="checkbox"
                                prop:checked=move || state.flag(get)
                                on:change=move |ev| state.set_flag(set, event_target_checked(&ev))
                            />
                            <span>{tr(title)}</span>
                        </label>
                    }
                        .into_any()
                }
                None => view! { <span class="group-box-title">{tr(title)}</span> }.into_any(),
            }}
            <Show when=open>
                <div class="group-box-content">{children()}</div>
            </Show>
        </div>
    }
}

fn status_icon(state: &str) -> Icon {
    match state {
        "ready" => Icon::Check,
        "init" => Icon::Sync,
        "disconnected" => Icon::Close,
        _ => Icon::Warning,
    }
}

/// `MQTTStatusComponent`: state and traffic statistics.
#[component]
fn MqttStatusView(status: Query<MQTTStatus>) -> impl IntoView {
    let state = move || status.with(|s| s.map(|s| s.state.clone()).unwrap_or_default());
    let icon = Signal::derive(move || status_icon(&state()));
    let message_stats = Signal::derive(move || {
        let Some(stats) = status.with(|s| s.map(|s| s.stats.messages)) else {
            return Vec::new();
        };
        vec![
            (tr("Messages Sent"), stats.count.sent.to_string()),
            (
                tr("Bytes Sent"),
                bytes_to_humans(stats.bytes.sent as f64),
            ),
            (
                tr("Messages Received"),
                stats.count.received.to_string(),
            ),
            (
                tr("Bytes Received"),
                bytes_to_humans(stats.bytes.received as f64),
            ),
        ]
    });
    let connection_stats = Signal::derive(move || {
        let Some(stats) = status.with(|s| s.map(|s| s.stats.connection)) else {
            return Vec::new();
        };
        vec![
            (tr("Connects"), stats.connects.to_string()),
            (tr("Disconnects"), stats.disconnects.to_string()),
            (tr("Reconnects"), stats.reconnects.to_string()),
            (tr("Errors"), stats.errors.to_string()),
        ]
    });
    view! {
        <Show
            when=move || status.with(|s| s.is_some())
            fallback=move || {
                if status.is_error() {
                    view! { <p class="error-text load-state">{tr("Error loading MQTT status")}</p> }
                        .into_any()
                } else {
                    view! { <Skeleton height="4rem"/> }.into_any()
                }
            }
        >
            <StatusHero>
                <HeroIcon icon=icon/>
                <span class="status-hero-title">{move || tr(mqtt_state_label(&state()))}</span>
                <div class="stat-cards">
                    <section class="card stat-card">
                        <h3>{tr("Message Statistics")}</h3>
                        <hr/>
                        <TextInformationGrid items=message_stats/>
                    </section>
                    <section class="card stat-card">
                        <h3>{tr("Connection Statistics")}</h3>
                        <hr/>
                        <TextInformationGrid items=connection_stats/>
                    </section>
                </div>
            </StatusHero>
        </Show>
    }
}

/// The configuration form (`MQTTConnectivity`).
#[component]
fn MqttForm() -> impl IntoView {
    let store = use_store();
    let stored = Query::new(client::fetch_mqtt_configuration);
    let properties = Query::new(client::fetch_mqtt_properties);
    let form = RwSignal::new(None::<Form>);
    let modified = RwSignal::new(false);
    let saving = RwSignal::new(false);
    let invalid = Memo::new(move |_| {
        form.with(|f| {
            f.as_ref()
                .map(|f| mqtt_invalid_fields(&f.config, &f.port))
                .unwrap_or_default()
        })
    });
    let state = FormState {
        form,
        modified,
        focused: RwSignal::new(None),
        invalid,
    };
    // The stored configuration fills the form, unless the user is editing.
    Effect::new(move |_| {
        if let Some(config) = stored.data() {
            if !modified.get() && !saving.get() {
                form.set(Some(Form {
                    port: config.connection.port.to_string(),
                    config,
                }));
            }
        }
    });
    let save = move |()| {
        let Some(new) = form.with_untracked(|f| {
            let f = f.as_ref()?;
            Some(mqtt_config_for_saving(&f.config, parse_port(&f.port)?))
        }) else {
            return;
        };
        modified.set(false);
        save_setting(
            store,
            saving,
            "MQTT",
            async move { client::send_mqtt_configuration(&new).await },
            move |()| stored.refetch(),
        );
    };
    let default_prefix = Signal::derive(move || {
        properties.with(|p| {
            p.map(|p| p.defaults.customizations.topic_prefix.clone())
                .unwrap_or_default()
        })
    });
    let default_identifier = Signal::derive(move || {
        properties.with(|p| {
            p.map(|p| p.defaults.identity.identifier.clone())
                .unwrap_or_default()
        })
    });
    let preview = Memo::new(move |_| {
        form.with(|f| {
            f.as_ref().map(|f| {
                mqtt_topic_preview(&f.config, &default_prefix.get(), &default_identifier.get())
            })
        })
        .unwrap_or_default()
    });
    let exposable = Memo::new(move |_| {
        properties.with(|p| {
            p.map(|p| p.optional_exposable_capabilities.clone())
                .unwrap_or_default()
        })
    });

    view! {
        <Show
            when=move || form.with(Option::is_some) && properties.with(|p| p.is_some())
            fallback=move || {
                view! {
                    <LoadState
                        is_error=Signal::derive(move || stored.is_error() || properties.is_error())
                        error=tr("Error loading MQTT configuration")
                    />
                }
            }
        >
            <label class="checkbox mqtt-enabled">
                <input
                    type="checkbox"
                    prop:checked=move || state.flag(|f| f.config.enabled)
                    on:change=move |ev| {
                        state.set_flag(|f, v| f.config.enabled = v, event_target_checked(&ev));
                    }
                />
                <span>{tr("MQTT enabled")}</span>
            </label>
            <GroupBox state=state title="Connection">
                <div class="mqtt-fields">
                    <MqttInput
                        state=state
                        title="Host"
                        helper_text="The MQTT Broker hostname"
                        required=MqttField::Host
                        get=|f| f.config.connection.host.clone()
                        set=|f, v| f.config.connection.host = v
                        post_process=extract_host_from_url
                    />
                    <MqttInput
                        state=state
                        title="Port"
                        helper_text="The MQTT Broker port"
                        required=MqttField::Port
                        input_type="number"
                        get=|f| f.port.clone()
                        set=|f, v| f.port = v
                    />
                </div>
                <GroupBox
                    state=state
                    title="TLS"
                    toggle_get=|f| f.config.connection.tls.enabled
                    toggle_set=|f, v| f.config.connection.tls.enabled = v
                >
                    <div class="mqtt-fields">
                        <MqttInput
                            state=state
                            title="CA"
                            helper_text="The optional Certificate Authority to verify the connection with"
                            multiline=true
                            get=|f| f.config.connection.tls.ca.clone()
                            set=|f, v| f.config.connection.tls.ca = v
                        />
                    </div>
                    <label class="labelled-switch">
                        <span class="switch">
                            <input
                                type="checkbox"
                                prop:checked=move || {
                                    state.flag(|f| f.config.connection.tls.ignore_certificate_errors)
                                }
                                on:change=move |ev| {
                                    state
                                        .set_flag(
                                            |f, v| f.config.connection.tls.ignore_certificate_errors = v,
                                            event_target_checked(&ev),
                                        );
                                }
                            />
                            <span class="switch-track"></span>
                        </span>
                        <span>{tr("Ignore certificate errors")}</span>
                    </label>
                </GroupBox>
                <GroupBox state=state title="Authentication">
                    <GroupBox
                        state=state
                        title="Credentials"
                        toggle_get=|f| f.config.connection.authentication.credentials.enabled
                    toggle_set=|f, v| f.config.connection.authentication.credentials.enabled = v
                    >
                        <div class="mqtt-fields">
                            <MqttInput
                                state=state
                                title="Username"
                                helper_text="Username for authentication"
                                required=MqttField::Username
                                get=|f| f.config.connection.authentication.credentials.username.clone()
                                set=|f, v| f.config.connection.authentication.credentials.username = v
                            />
                            <MqttInput
                                state=state
                                title="Password"
                                helper_text="Password for authentication"
                                input_type="password"
                                get=|f| f.config.connection.authentication.credentials.password.clone()
                                set=|f, v| f.config.connection.authentication.credentials.password = v
                            />
                        </div>
                    </GroupBox>
                    <GroupBox
                        state=state
                        title="Client certificate"
                        toggle_get=|f| f.config.connection.authentication.client_certificate.enabled
                    toggle_set=|f, v| f.config.connection.authentication.client_certificate.enabled = v
                    >
                        <div class="mqtt-fields">
                            <MqttInput
                                state=state
                                title="Certificate"
                                helper_text="The full certificate as a multi-line string"
                                required=MqttField::Certificate
                                multiline=true
                                get=|f| {
                                    f.config.connection.authentication.client_certificate.certificate.clone()
                                }
                                set=|f, v| {
                                    f.config.connection.authentication.client_certificate.certificate = v;
                                }
                            />
                            <MqttInput
                                state=state
                                title="Key"
                                helper_text="The full key as a multi-line string"
                                required=MqttField::Key
                                multiline=true
                                get=|f| f.config.connection.authentication.client_certificate.key.clone()
                                set=|f, v| f.config.connection.authentication.client_certificate.key = v
                            />
                        </div>
                    </GroupBox>
                </GroupBox>
            </GroupBox>
            <GroupBox state=state title="Customizations">
                <div class="mqtt-fields">
                    <MqttInput
                        state=state
                        title="Topic prefix"
                        helper_text="MQTT topic prefix"
                        placeholder=default_prefix
                        topic_part=TopicPart::Prefix
                        get=|f| f.config.customizations.topic_prefix.clone()
                        set=|f, v| f.config.customizations.topic_prefix = v
                        post_process=sanitize_topic_prefix_input
                    />
                    <MqttInput
                        state=state
                        title="Identifier"
                        helper_text="The machine-readable name of the robot"
                        placeholder=default_identifier
                        topic_part=TopicPart::Identifier
                        get=|f| f.config.identity.identifier.clone()
                        set=|f, v| f.config.identity.identifier = v
                        post_process=|typed| sanitize_string_for_mqtt(typed, false)
                    />
                </div>
                <p class="mqtt-topic-preview">
                    {tr("The MQTT Topic structure will look like this:")} <br/>
                    <code>
                        <span
                            class="topic-prefix"
                            class:highlight=move || state.focused.get() == Some(TopicPart::Prefix)
                        >
                            {move || preview.get().0}
                        </span>
                        "/"
                        <wbr/>
                        <span
                            class="topic-identifier"
                            class:highlight=move || state.focused.get() == Some(TopicPart::Identifier)
                        >
                            {move || preview.get().1}
                        </span>
                        "/"
                        <wbr/>
                        "BatteryStateAttribute/"
                        <wbr/>
                        "level"
                    </code>
                </p>
            </GroupBox>
            <Show when=move || !exposable.with(Vec::is_empty)>
                <GroupBox state=state title="Optionally exposable capabilities">
                    <div class="mqtt-capabilities">
                        <For each=move || exposable.get() key=|name| name.clone() let:name>
                            {
                                let name = StoredValue::new(name);
                                view! {
                                    <label class="checkbox">
                                        <input
                                            type="checkbox"
                                            prop:checked=move || {
                                                form.with(|f| {
                                                    f.as_ref()
                                                        .is_some_and(|f| {
                                                            name.with_value(|name| {
                                                                f.config.optional_exposed_capabilities.contains(name)
                                                            })
                                                        })
                                                })
                                            }
                                            on:change=move |ev| {
                                                let checked = event_target_checked(&ev);
                                                let name = name.get_value();
                                                form.update(|f| {
                                                    if let Some(f) = f {
                                                        let selection = &mut f.config.optional_exposed_capabilities;
                                                        selection.retain(|c| *c != name);
                                                        if checked {
                                                            selection.push(name);
                                                        }
                                                    }
                                                });
                                                modified.set(true);
                                            }
                                        />
                                        <span>{name.get_value()}</span>
                                    </label>
                                }
                            }
                        </For>
                    </div>
                </GroupBox>
            </Show>
            <div class="form-info">
                <InfoBox>
                    <p class="info-text">
                        {tr("Valenada is developed against and tested with the Mosquitto MQTT broker.")}
                        <br/>
                        {tr("In an ideal world, any broker would work, but in reality, some only implement subsets of the MQTT spec. ")}
                        {tr("Thus, if you're experiencing any issues, try Mosquitto.")}
                        <br/>
                        {tr("Another common issue are incorrectly configured ACLs. Because the MQTT v3 protocol does not provide feedback on ACL failures, Valenada cannot report these, meaning that things fail silently.")}
                    </p>
                </InfoBox>
            </div>
            <SaveButton
                disabled=Signal::derive(move || {
                    !modified.get() || invalid.with(|i| i.contains(&MqttField::Port))
                })
                saving=saving
                on_save=save
            />
        </Show>
    }
}

/// The page: header with refresh for the status, status, form.
#[component]
pub fn MQTTConnectivityPage() -> impl IntoView {
    let status = Query::new(client::fetch_mqtt_status);
    status.refetch_every(5_000);
    view! {
        <PaperContainer>
            <DetailPageHeaderRow
                title=tr("MQTT Connectivity")
                icon=Icon::Server
                on_refresh=move |()| status.refetch()
                refreshing=Signal::derive(move || status.is_fetching())
            />
            <MqttStatusView status=status/>
            <hr class="form-divider"/>
            <MqttForm/>
        </PaperContainer>
    }
}
