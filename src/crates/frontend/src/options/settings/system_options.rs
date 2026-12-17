//! System options (`robot/capabilities/SystemRobotOptions.tsx` with
//! `Speaker.tsx`, `VoicePackManagement.tsx` and `DoNotDisturb.tsx`).

use super::common::supports;
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{Capability, DoNotDisturbConfiguration, VoicePackManagementCommand};
use crate::components::{
    CapabilityContainer, CapabilityItem, Checkbox, IconView, PaperContainer, Spinner, TextField,
};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use crate::options::settings_logic::{format_time, local_to_utc, parse_time, utc_to_local};
use leptos::prelude::*;

const DO_NOT_DISTURB_HELP: &str = r#"
## Do not disturb

Some firmwares allow you to define a do not disturb period where certain features of the robot are disabled.
What exactly changes may differ based on robot vendor, model and firmware version.

For example, the robot might not continue a partially finished task which has been interrupted due to the
robot having to charge.
As charging back up to 100% battery may take a few hours, it could happen that the robot attempts to continue cleaning
at 3am, which is often considered undesirable.

Another thing that can be affected by the DND setting is the auto empty dock as those are usually pretty loud.


**Please note that DND times are evaluated and stored as UTC. They are only displayed in your current browser timezone
for your convenience.**
"#;

const DO_NOT_DISTURB_HELP_PT: &str = r#"
## Não perturbe

Alguns firmwares permitem que você defina um período de "não perturbe" no qual certos recursos do robô são desativados.
O que exatamente muda pode variar conforme o fabricante, o modelo e a versão de firmware do robô.

Por exemplo, o robô pode não continuar uma tarefa parcialmente concluída que foi interrompida porque o
robô precisou carregar.
Como recarregar até 100% da bateria pode levar algumas horas, pode acontecer de o robô tentar continuar a limpeza
às 3h da manhã, o que muitas vezes é considerado indesejável.

Outra coisa que pode ser afetada pela configuração de não perturbe é a base de autoesvaziamento, pois elas geralmente são bem barulhentas.


**Observe que os horários de não perturbe são avaliados e armazenados em UTC. Eles são exibidos apenas no fuso horário atual do seu navegador
para a sua conveniência.**
"#;

const VOICEPACK_HELP: &str = r#"
## Voice packs

Custom voice packs are a bit more complicated as the exact format differs depending on your choice of robot.

As I personally don't really care about them, this feature is a bit rough around the edges.
For me, these things are first and foremost tools that should simply work and do so reliably.
Thus, I'm fine with it just talking english as that's perfectly serviceable for a tool.

If you want to install a custom one anyways, you will need a voicepack in the correct format as required by your
robot hosted on some http server. Note that the official CDN is often blocked in the robots firmware meaning that just
using the official URL likely won't work.

Depending on the model of robot, you will also need a hash of that voice pack file.
The type of hash differs depending on the firmware.

Furthermore, you'll also need to specify a language code. That value largely doesn't matter much unless you use a reserved code.
"EN", "CN" etc are often codes reserved for the inbuilt voice packs of the firmware.

Usually it's possible to revert to the initially installed voice pack by specifying one of those inbuilt voicepack codes during the install.
"#;

const VOICEPACK_HELP_PT: &str = r#"
## Pacotes de voz

Pacotes de voz personalizados são um pouco mais complicados, pois o formato exato difere dependendo do robô que você escolher.

Como pessoalmente eu não ligo muito para eles, este recurso é um pouco tosco nas bordas.
Para mim, essas coisas são, antes de tudo, ferramentas que devem simplesmente funcionar e fazê-lo de forma confiável.
Portanto, não me incomodo que ele apenas fale inglês, já que isso é perfeitamente aceitável para uma ferramenta.

Se mesmo assim você quiser instalar um personalizado, vai precisar de um pacote de voz no formato correto exigido pelo seu
robô, hospedado em algum servidor http. Note que o CDN oficial muitas vezes é bloqueado no firmware do robô, o que significa que apenas
usar a URL oficial provavelmente não funcionará.

Dependendo do modelo de robô, você também precisará de um hash desse arquivo de pacote de voz.
O tipo de hash difere dependendo do firmware.

Além disso, você também precisará especificar um código de idioma. Esse valor em geral não importa muito, a menos que você use um código reservado.
"EN", "CN" etc. são frequentemente códigos reservados para os pacotes de voz embutidos do firmware.

Normalmente é possível reverter para o pacote de voz instalado inicialmente especificando um desses códigos de pacote de voz embutidos durante a instalação.
"#;

/// A button in the "success" colour that shows a spinner while busy.
#[component]
fn ActionButton(
    label: &'static str,
    #[prop(into)] busy: Signal<bool>,
    #[prop(optional)] plain: bool,
    #[prop(into)] on_click: Callback<()>,
) -> impl IntoView {
    view! {
        <button
            class="btn list-item-button"
            class:success=!plain
            disabled=move || busy.get()
            on:click=move |_| on_click.run(())
        >
            {move || busy.get().then(|| view! { <Spinner/> })}
            {tr(label)}
        </button>
    }
}

/// Speaker volume and (if the robot supports it) a test sound.
#[component]
fn Speaker(show_test: bool) -> impl IntoView {
    let store = use_store();
    let volume = Query::new(client::fetch_speaker_volume_state);
    let changing = RwSignal::new(false);
    let testing = RwSignal::new(false);
    // While the user drags and until the robot confirmed, the slider shows
    // what was picked.
    let picked = RwSignal::new(None::<f64>);
    let slider_value = move || {
        picked
            .get()
            .unwrap_or_else(|| volume.with(|v| v.map_or(0.0, |v| v.volume)))
    };
    let commit = move |value: f64| {
        picked.set(Some(value));
        // Whatever happens, the slider follows the robot again after 5s.
        set_timeout(
            move || {
                picked.try_set(None);
            },
            std::time::Duration::from_millis(5_000),
        );
        store.run_command(
            changing,
            Capability::SpeakerVolumeControl.as_str(),
            async move {
                client::send_speaker_volume(value).await?;
                client::fetch_speaker_volume_state().await
            },
            move |state| {
                volume.set(state);
                picked.set(None);
            },
        );
    };
    let loading =
        Signal::derive(move || changing.get() || volume.is_fetching() || volume.is_pending());
    view! {
        <CapabilityItem title=tr("Speaker") loading=loading>
            <Show
                when=move || !volume.is_error()
                fallback=|| view! { <p class="error-text">{tr("Error loading speaker state.")}</p> }
            >
                <div class="volume-row">
                    <IconView icon=Icon::Volume/>
                    <input
                        type="range"
                        class="slider"
                        min="0"
                        max="100"
                        aria-label=tr("Volume")
                        title=move || format!("{}", slider_value())
                        disabled=move || volume.is_fetching()
                        prop:value=move || slider_value().to_string()
                        on:input=move |ev| {
                            if let Ok(value) = event_target_value(&ev).parse::<f64>() {
                                picked.set(Some(value));
                            }
                        }
                        on:change=move |ev| {
                            if let Ok(value) = event_target_value(&ev).parse::<f64>() {
                                commit(value);
                            }
                        }
                    />
                    <span class="volume-value">{move || format!("{}", slider_value())}</span>
                </div>
                {show_test
                    .then(|| {
                        view! {
                            <ActionButton
                                label="Test sound volume"
                                busy=testing
                                on_click=move |()| {
                                    store
                                        .run_command(
                                            testing,
                                            Capability::SpeakerTest.as_str(),
                                            client::send_speaker_test_command(),
                                            |()| {},
                                        );
                                }
                            />
                        }
                    })}
            </Show>
        </CapabilityItem>
    }
}

/// Installing a voice pack from a URL.
#[component]
fn VoicePackManagement() -> impl IntoView {
    let store = use_store();
    let state = Query::new(client::fetch_voice_pack_management_state);
    let url = RwSignal::new(String::new());
    let language = RwSignal::new(String::new());
    let hash = RwSignal::new(String::new());
    let sending = RwSignal::new(false);
    let status_type = move || {
        state.with(|s| {
            s.map(|s| s.operation_status.type_.clone())
                .unwrap_or_default()
        })
    };
    let downloading = move || status_type() == "downloading";
    let working = move || matches!(status_type().as_str(), "downloading" | "installing");
    // While the robot is busy, its progress is polled every second.
    if let Ok(handle) = set_interval_with_handle(
        move || {
            let busy = state.with_untracked(|s| {
                s.is_some_and(|s| {
                    matches!(
                        s.operation_status.type_.as_str(),
                        "downloading" | "installing"
                    )
                })
            });
            if busy {
                state.refetch();
            }
        },
        std::time::Duration::from_millis(1_000),
    ) {
        on_cleanup(move || handle.clear());
    }
    let command_disabled = Signal::derive(move || state.with(|s| s.is_none()) || working());
    let progress = move || {
        state.with(|s| {
            s.and_then(|s| s.operation_status.progress)
                .filter(|p| *p > 0.0)
        })
    };
    let loading =
        Signal::derive(move || state.is_fetching() || sending.get() || state.with(|s| s.is_none()));
    view! {
        <CapabilityItem title=tr("Voice packs") loading=loading help_text=tr_or(VOICEPACK_HELP, VOICEPACK_HELP_PT)>
            <Show
                when=move || !state.is_error()
                fallback=|| {
                    view! { <p class="error-text">{tr("Error loading voice pack management state.")}</p> }
                }
            >
                <p class="voice-pack-language">
                    {tr("Current language: ")}
                    {move || state.with(|s| s.map(|s| s.current_language.clone()).unwrap_or_default())}
                </p>
                <Show when=move || status_type() == "error">
                    <p class="error-text">{tr("Error installing voice pack. Check the log for details.")}</p>
                </Show>
                <Show when=working>
                    <p class="subtitle">
                        {move || if downloading() { tr("Downloading...") } else { tr("Installing...") }}
                    </p>
                    <div class="progress voice-pack-progress" class:indeterminate=move || progress().is_none()>
                        <div
                            class="progress-bar"
                            style:width=move || format!("{}%", progress().unwrap_or(100.0).clamp(0.0, 100.0))
                            style:background-color=move || {
                                if downloading() { "var(--success)" } else { "var(--c-purple)" }
                            }
                        ></div>
                    </div>
                </Show>
                <TextField label=tr("URL") value=url placeholder="https://" disabled=command_disabled/>
                <TextField
                    label=tr("Language code")
                    value=language
                    placeholder="VA"
                    disabled=command_disabled
                />
                <TextField label=tr("Hash") value=hash disabled=command_disabled/>
                <ActionButton
                    label="Set voice pack"
                    plain=true
                    busy=Signal::derive(move || sending.get() || command_disabled.get())
                    on_click=move |()| {
                        let command = VoicePackManagementCommand {
                            action: "download".to_owned(),
                            url: url.get_untracked(),
                            language: language.get_untracked(),
                            hash: hash.get_untracked(),
                        };
                        store
                            .run_command(
                                sending,
                                Capability::VoicePackManagement.as_str(),
                                async move {
                                    client::send_voice_pack_management_command(&command).await
                                },
                                move |()| state.refetch(),
                            );
                    }
                />
            </Show>
        </CapabilityItem>
    }
}

/// Minutes between UTC and local time, as `Date.getTimezoneOffset()`.
fn timezone_offset() -> i32 {
    js_sys::Date::new_0().get_timezone_offset() as i32
}

/// Quiet hours. Stored in UTC, edited in local time.
#[component]
fn DoNotDisturb() -> impl IntoView {
    let store = use_store();
    let stored = Query::new(client::fetch_do_not_disturb_configuration);
    let edit = RwSignal::new(None::<DoNotDisturbConfiguration>);
    let enabled = RwSignal::new(false);
    let updating = RwSignal::new(false);
    let offset = timezone_offset();
    Effect::new(move |_| {
        if let Some(config) = stored.data() {
            enabled.set(config.enabled);
            edit.set(Some(config));
        }
    });
    let local = move |start: bool| {
        edit.with(|c| {
            c.as_ref().map_or_else(String::new, |c| {
                let (hour, minute) = utc_to_local(if start { c.start } else { c.end }, offset);
                format_time(hour, minute)
            })
        })
    };
    let set_local = move |start: bool, value: String| {
        let Some((hour, minute)) = parse_time(&value) else {
            return;
        };
        let time = local_to_utc(hour, minute, offset);
        edit.update(|c| {
            if let Some(c) = c {
                if start {
                    c.start = time;
                } else {
                    c.end = time;
                }
            }
        });
    };
    let utc = move || {
        let time = |t: Option<crate::api::types::DoNotDisturbTime>| {
            t.map_or_else(|| "??:??".to_owned(), |t| format_time(t.hour, t.minute))
        };
        edit.with(|c| {
            format!(
                "UTC: {} \u{2014} {}",
                time(c.as_ref().map(|c| c.start)),
                time(c.as_ref().map(|c| c.end))
            )
        })
    };
    let disabled = move || !enabled.get();
    let loading = Signal::derive(move || {
        updating.get() || stored.is_fetching() || stored.with(|s| s.is_none())
    });
    let time_field = move |label: &'static str, start: bool| {
        view! {
            <label class="field">
                <span class="field-label">{tr(label)}</span>
                <span class="field-control">
                    <input
                        class="input"
                        type="time"
                        disabled=disabled
                        prop:value=move || local(start)
                        on:change=move |ev| set_local(start, event_target_value(&ev))
                    />
                </span>
            </label>
        }
    };
    view! {
        <CapabilityItem title=tr("Do not disturb") loading=loading help_text=tr_or(DO_NOT_DISTURB_HELP, DO_NOT_DISTURB_HELP_PT)>
            <Show
                when=move || !stored.is_error()
                fallback=|| view! { <p class="error-text">{tr("Error loading DND configuration.")}</p> }
            >
                <Checkbox
                    label=tr("Enabled")
                    checked=enabled
                    on_change=move |value| {
                        edit.update(|c| {
                            if let Some(c) = c {
                                c.enabled = value;
                            }
                        });
                    }
                />
                <div class="form-row dnd-times">
                    {time_field("Start time", true)} {time_field("End time", false)}
                </div>
                <p class="secondary-text dnd-utc">{utc}</p>
                <ActionButton
                    label="Apply"
                    busy=updating
                    on_click=move |()| {
                        let Some(config) = edit.get_untracked() else {
                            return;
                        };
                        store
                            .run_command(
                                updating,
                                Capability::DoNotDisturb.as_str(),
                                async move {
                                    client::send_do_not_disturb_configuration(&config).await
                                },
                                move |()| stored.refetch(),
                            );
                    }
                />
            </Show>
        </CapabilityItem>
    }
}

/// The page: one card per supported feature.
#[component]
pub fn SystemRobotOptions() -> impl IntoView {
    let store = use_store();
    // Volume and test sound only make sense together.
    // The volume slider needs only SpeakerVolumeControl; the test-sound button
    // is shown on top of it only when the robot also has SpeakerTest.
    let speaker = supports(store, Capability::SpeakerVolumeControl);
    let speaker_test = supports(store, Capability::SpeakerTest);
    let voice_packs = supports(store, Capability::VoicePackManagement);
    let do_not_disturb = supports(store, Capability::DoNotDisturb);
    view! {
        <PaperContainer>
            <CapabilityContainer>
                {speaker.then(|| view! { <Speaker show_test=speaker_test/> })}
                {voice_packs.then(|| view! { <VoicePackManagement/> })}
                {do_not_disturb.then(|| view! { <DoNotDisturb/> })}
            </CapabilityContainer>
        </PaperContainer>
    }
}
