//! Valetudo options (`options/ValetudoOptions.tsx`) with the camera
//! streaming row (`components/list_menu/DuststreamingListMenuItem.tsx`).
//!
//! Not ported: the April Fools "activation" row (`ValetudoActivation.tsx`),
//! an easter egg that needs a tracker music file and a 3D model.

use super::common::{save_setting, supports};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{
    Capability, DuststreamingConfiguration, UpdaterConfiguration, ValetudoCustomizations,
};
use crate::components::{
    ButtonListMenuItem, ConfirmationDialog, Dialog, IconView, InfoBox, LinkListMenuItem, ListMenu,
    Markdown, PaperContainer, SelectListMenuItem, SelectOption, SpacerListMenuItem,
    TextEditModalListMenuItem,
};
use crate::i18n::{active, tr, Lang, LANG_KEY};
use crate::icons::Icon;
use crate::options::settings_logic::{
    duststreamer_path, sanitize_friendly_name, understand_label, UPDATE_PROVIDERS,
};
use crate::util::browser::{local_storage_set, Listener};
use leptos::prelude::*;

const FRIENDLY_NAME_DESCRIPTION: &str =
    "Set a custom friendly name for Network Advertisement, MQTT etc.";

/// How long the "I understand" button stays disabled.
const CONFIRMATION_COOLDOWN_SECONDS: u32 = 60;
/// Typing this while the dialog is open skips the wait.
const SKIP_COOLDOWN_CODE: &str = "skip";

const DUSTSTREAMING_LECTURE: &str = r#"
Hey,

Quick pause for a second.

You're about to enable a feature that is really cool, but also fundamentally changes your whole threat model.<br/>
And not just for you but **also(!)** for the people that live with you or might visit you.

Where previously a vacuum robot was just a vacuum robot, it can now act as a hidden spy cam, leaving bystanders with absolutely no way of knowing they might be recorded.

This is bad for third-parties like your partner or visiting friends, because privacy is a fundamental human right. Disregarding it - even just through lack of care - may result in loss of trust, loss of faith and all the downstream consequences that follow.
Additionally, it is simply bad for you too, because it might affect you in the same way, as any network connected device might at one point be controlled by a possibly hostile third-party.

Therefore, anyone visiting your space **needs** to be aware that someone or something may be watching them through the robot.
This is an ethical requirement, and, depending on where you live, it might also be a legal requirement.

Because you are affected in the exact same way, you need to stay aware of this too.
You will, however, eventually, forget that that is the case, and you should plan for that likely inevitable outcome.

It might make sense to play around with this feature for a while, have some fun and then just disable it again instead of letting the capability linger unused, ready to be misused.
While doing so, you will see just how inconspicuous it is, and just how much these bots can see.

In a better world, vendors would build robots with cameras that have hardwired activity LEDs. And, ideally, they would work fully offline.

<br/>

**Note**:

This feature comes with an unauthenticated remote killswitch, enabling weird internet vigilantes to do damage control while doomscrolling accidentally exposed IoT on shodan. That however only somewhat helps and only does so against outside threats, which are the far less likely failure mode here.

It should go without saying that surveillance fundamentally cannot fix a lack of trust, even though security vendors would love to make you believe otherwise.
More cameras do not make your home more secure and they certainly can't fix relationships either.

- Do not unilaterally decide to enable this in secret.
- Do not ask for consent in a way engineered so that saying yes is the only easy option.
- Do not place the burden of refusal on the other party.
- Do not take lack of complaining as consent.

Essentially, resist the defaults.<br/>
Be the antithesis to current market trends: make opting out and saying no entirely frictionless.

We do have to live in this world, but we do not have to be part of it.<br/>
Now go have some ethical™ fun.
"#;

const DUSTSTREAMING_LECTURE_PT: &str = r#"
Ei,

Uma pausa rápida por um segundo.

Você está prestes a ativar um recurso que é muito legal, mas que também muda fundamentalmente todo o seu modelo de ameaças.<br/>
E não só para você, mas **também(!)** para as pessoas que moram com você ou que possam visitá-lo.

Onde antes um robô aspirador era apenas um robô aspirador, ele agora pode atuar como uma câmera espiã oculta, deixando as pessoas ao redor sem absolutamente nenhuma forma de saber que podem estar sendo gravadas.

Isso é ruim para terceiros, como seu parceiro ou amigos em visita, porque a privacidade é um direito humano fundamental. Desconsiderá-la - mesmo que apenas por falta de cuidado - pode resultar em perda de confiança, perda de fé e todas as consequências subsequentes que vêm disso.
Além disso, é simplesmente ruim para você também, porque pode afetá-lo da mesma forma, já que qualquer dispositivo conectado à rede pode, em algum momento, ser controlado por um terceiro possivelmente hostil.

Portanto, qualquer pessoa que visite o seu espaço **precisa** estar ciente de que alguém ou algo pode estar observando-a através do robô.
Isso é uma exigência ética e, dependendo de onde você mora, também pode ser uma exigência legal.

Como você é afetado exatamente da mesma forma, precisa se manter ciente disso também.
No entanto, em algum momento você vai esquecer que esse é o caso, e deveria se planejar para esse desfecho provavelmente inevitável.

Pode fazer sentido brincar com esse recurso por um tempo, se divertir um pouco e então simplesmente desativá-lo de novo, em vez de deixar a capacidade ociosa, pronta para ser usada de forma indevida.
Ao fazer isso, você verá o quão discreto ele é e o quanto esses robôs conseguem ver.

Em um mundo melhor, os fabricantes construiriam robôs com câmeras que tivessem LEDs de atividade com fiação física. E, idealmente, eles funcionariam totalmente offline.

<br/>

**Nota**:

Este recurso vem com um killswitch remoto não autenticado, permitindo que justiceiros estranhos da internet façam o controle de danos enquanto fazem doomscrolling em dispositivos IoT acidentalmente expostos no shodan. Isso, porém, só ajuda um pouco e só o faz contra ameaças externas, que são o modo de falha bem menos provável aqui.

Nem é preciso dizer que a vigilância fundamentalmente não consegue consertar a falta de confiança, por mais que os fornecedores de segurança adorariam fazer você acreditar no contrário.
Mais câmeras não deixam sua casa mais segura e certamente também não consertam relacionamentos.

- Não decida unilateralmente ativar isso em segredo.
- Não peça consentimento de uma forma arquitetada para que dizer sim seja a única opção fácil.
- Não coloque o peso da recusa sobre a outra parte.
- Não tome a ausência de reclamações como consentimento.

Essencialmente, resista aos padrões.<br/>
Seja a antítese das tendências atuais do mercado: torne o opt-out e o dizer não totalmente sem atrito.

Nós temos que viver neste mundo, mas não temos que fazer parte dele.<br/>
Agora vá se divertir de forma ética™.
"#;

fn duststreaming_install_instructions(binary_path: &str) -> String {
    format!(
        r#"
A parte de captura, processamento e codificação de vídeo do recurso de streaming da câmera fica no [duststreamer](https://github.com/hypfer/duststreamer), baseado em gstreamer.
Esse é, mais uma vez, outro binário único estaticamente vinculado para ser colocado no robô - e também para ser jogado fora e tornar o streaming da câmera tecnicamente impossível de novo.

Para concluir a configuração, coloque um binário executável `duststreamer` em `{binary_path}` e atualize.
"#
    )
}

#[component]
fn ConfigRestoreItem() -> impl IntoView {
    let store = use_store();
    let restoring = RwSignal::new(false);
    view! {
        <ButtonListMenuItem
            icon=Icon::Restore
            primary_label="Restore Default Configuration"
            secondary_label="This will only affect Valetudo"
            button_label="Go"
            button_color="error"
            confirmation=(
                "Restore default Valetudo configuration?".to_owned(),
                "Are you sure that you want to restore the default configuration? This will not affect Wi-Fi settings, Map data etc."
                    .to_owned(),
            )
            loading=restoring
            action=move |()| {
                save_setting(
                    store,
                    restoring,
                    "Config Restore",
                    client::send_restore_default_configuration_action(),
                    // The original refetches every query; everything this
                    // frontend has loaded may be stale now, so start over.
                    |()| {
                        let _ = window().location().reload();
                    },
                );
            }
        />
    }
}

#[component]
fn FriendlyNameItem() -> impl IntoView {
    let store = use_store();
    let customizations = Query::new(client::fetch_valetudo_customizations);
    let updating = RwSignal::new(false);
    let name = Signal::derive(move || {
        customizations.with(|c| c.map(|c| c.friendly_name.clone()).unwrap_or_default())
    });
    let secondary = move || {
        let name = name.get();
        if name.is_empty() {
            FRIENDLY_NAME_DESCRIPTION.to_owned()
        } else {
            name
        }
    };
    view! {
        <TextEditModalListMenuItem
            icon=Icon::Tag
            primary_label="Custom Friendly Name"
            secondary_label=secondary
            dialog_title="Custom Friendly Name"
            dialog_description=FRIENDLY_NAME_DESCRIPTION
            validating_transformer=Callback::new(|typed: String| sanitize_friendly_name(&typed))
            value=name
            loading=Signal::derive(move || customizations.is_pending() || updating.get())
            on_save=move |friendly_name: String| {
                let new = ValetudoCustomizations { friendly_name };
                save_setting(
                    store,
                    updating,
                    "Valetudo Customizations",
                    async move { client::send_valetudo_customizations(&new).await },
                    move |()| customizations.refetch(),
                );
            }
        />
    }
}

#[component]
fn UpdateProviderItem() -> impl IntoView {
    let store = use_store();
    let config = Query::new(client::fetch_updater_configuration);
    let updating = RwSignal::new(false);
    let options: Vec<SelectOption> = UPDATE_PROVIDERS
        .iter()
        .map(|(value, label)| SelectOption::new(*value, tr(label)))
        .collect();
    view! {
        <SelectListMenuItem
            icon=Icon::Updater
            primary_label="Update Channel"
            secondary_label="Select the channel used by the inbuilt updater"
            options=options
            value=Signal::derive(move || {
                config.with(|c| c.map(|c| c.update_provider.clone()).unwrap_or_default())
            })
            disabled=Signal::derive(move || {
                config.is_pending() || updating.get() || config.error().is_some()
            })
            load_error=Signal::derive(move || config.is_error())
            on_change=move |update_provider: String| {
                let new = UpdaterConfiguration { update_provider };
                save_setting(
                    store,
                    updating,
                    "Updater",
                    async move { client::send_updater_configuration(&new).await },
                    move |()| config.refetch(),
                );
            }
        />
    }
}

/// The language switcher. Changing the language writes `localStorage` and
/// reloads the page so every `tr` call re-reads the active language (the
/// i18n layer is intentionally non-reactive).
#[component]
fn LanguageItem() -> impl IntoView {
    let options = vec![
        SelectOption::new(Lang::En.code(), "English"),
        SelectOption::new(Lang::PtBr.code(), "Português (Brasil)"),
    ];
    view! {
        <SelectListMenuItem
            icon=Icon::Docs
            primary_label=tr("Language")
            secondary_label=tr("Select the language used by the Valenada UI")
            options=Signal::derive(move || options.clone())
            value=Signal::derive(|| active().code().to_string())
            on_change=move |code: String| {
                local_storage_set(LANG_KEY, &code);
                let _ = window().location().reload();
            }
        />
    }
}

/// The dialog one has to sit through before camera streaming is enabled.
/// The countdown only runs while the window has focus.
#[component]
fn DuststreamingEnableDialog(
    open: RwSignal<bool>,
    #[prop(into)] loading: Signal<bool>,
    on_confirm: Callback<()>,
) -> impl IntoView {
    let seconds_remaining = RwSignal::new(CONFIRMATION_COOLDOWN_SECONDS);
    let typed = StoredValue::new(String::new());
    Effect::new(move |_| {
        if !open.get() {
            seconds_remaining.set(CONFIRMATION_COOLDOWN_SECONDS);
            typed.set_value(String::new());
        }
    });
    if let Ok(handle) = set_interval_with_handle(
        move || {
            let focused = document().has_focus().unwrap_or(true);
            if open.get_untracked() && focused {
                seconds_remaining.update(|s| *s = s.saturating_sub(1));
            }
        },
        std::time::Duration::from_millis(1_000),
    ) {
        on_cleanup(move || handle.clear());
    }
    let key_listener = Listener::new(&window(), "keydown", move |ev| {
        if !open.get_untracked() {
            return;
        }
        let key = wasm_bindgen::JsCast::dyn_ref::<web_sys::KeyboardEvent>(&ev)
            .map(web_sys::KeyboardEvent::key)
            .unwrap_or_default();
        if key.chars().count() != 1 {
            return;
        }
        let matched = typed
            .try_update_value(|typed| {
                typed.push_str(&key);
                let excess = typed
                    .chars()
                    .count()
                    .saturating_sub(SKIP_COOLDOWN_CODE.len());
                *typed = typed.chars().skip(excess).collect();
                typed == SKIP_COOLDOWN_CODE
            })
            .unwrap_or(false);
        if matched {
            seconds_remaining.set(0);
            typed.set_value(String::new());
        }
    });
    let key_listener = StoredValue::new_local(Some(key_listener));
    on_cleanup(move || {
        key_listener.try_update_value(|listener| *listener = None);
    });
    let close = Callback::new(move |()| open.set(false));
    view! {
        <Dialog
            open=open
            title="Are you sure you want to enable camera streaming?"
            on_close=close
        >
            <div class="dialog-content">
                <Markdown text=crate::i18n::tr_or(DUSTSTREAMING_LECTURE, DUSTSTREAMING_LECTURE_PT)/>
            </div>
            <div class="dialog-actions">
                <button
                    class="btn text"
                    disabled=move || { seconds_remaining.get() != 0 || loading.get() }
                    on:click=move |_| on_confirm.run(())
                >
                    {move || understand_label(seconds_remaining.get())}
                </button>
                <button
                    class="btn text"
                    disabled=move || loading.get()
                    on:click=move |_| open.set(false)
                >
                    "Cancel"
                </button>
            </div>
        </Dialog>
    }
}

/// The camera streaming row: enabling takes a lecture, and the feature only
/// works once the duststreamer binary has been put on the robot by hand.
#[component]
fn DuststreamingItem() -> impl IntoView {
    let store = use_store();
    let properties = Query::new(client::fetch_duststreaming_properties);
    let configuration = Query::new(client::fetch_duststreaming_configuration);
    let runtime_info = Query::new(client::fetch_system_runtime_info);
    let updating = RwSignal::new(false);
    let enable_open = RwSignal::new(false);
    let disable_open = RwSignal::new(false);
    let instructions_open = RwSignal::new(false);
    let enabled = Signal::derive(move || configuration.with(|c| c.is_some_and(|c| c.enabled)));
    let installed =
        Signal::derive(move || properties.with(|p| p.is_some_and(|p| p.duststreamer_installed)));
    let update = move |enabled: bool| {
        let new = DuststreamingConfiguration { enabled };
        save_setting(
            store,
            updating,
            "Duststreaming",
            async move { client::send_duststreaming_configuration(&new).await },
            move |()| {
                configuration.refetch();
                properties.refetch();
            },
        );
    };
    let confirm_enable = Callback::new(move |()| {
        enable_open.set(false);
        update(true);
        if !installed.get_untracked() {
            instructions_open.set(true);
        }
    });
    let confirm_disable = Callback::new(move |()| update(false));
    let instructions = move || {
        let path = runtime_info
            .with(|r| r.and_then(|r| duststreamer_path(&r.exec_path)))
            .unwrap_or_else(|| "undefined".to_owned());
        duststreaming_install_instructions(&path)
    };
    let close_instructions = Callback::new(move |()| instructions_open.set(false));
    view! {
        <div class="list-item">
            <span class="list-item-avatar">
                <IconView icon=Icon::Camera/>
            </span>
            <div class="list-item-text">
                <span>"Camera Streaming"</span>
                <span class="secondary-text">
                    {move || {
                        if !enabled.get() {
                            "See what your robot sees".into_any()
                        } else if !installed.get() {
                            view! {
                                <button
                                    class="link-button"
                                    on:click=move |_| instructions_open.set(true)
                                >
                                    "Setup incomplete"
                                </button>
                            }
                                .into_any()
                        } else {
                            "Rockwell - Somebody's Watching Me \u{266b}".into_any()
                        }
                    }}
                </span>
            </div>
            {move || {
                if properties.is_error() || configuration.is_error() {
                    view! { <span class="error-text list-item-error">"Error"</span> }.into_any()
                } else {
                    view! {
                        <button
                            class="btn list-item-button"
                            disabled=move || {
                                properties.is_pending() || configuration.is_pending()
                                    || updating.get()
                            }
                            on:click=move |_| {
                                if enabled.get_untracked() {
                                    disable_open.set(true);
                                } else {
                                    enable_open.set(true);
                                }
                            }
                        >
                            {move || if enabled.get() { "Disable" } else { "Enable" }}
                        </button>
                    }
                        .into_any()
                }
            }}
            <DuststreamingEnableDialog open=enable_open loading=updating on_confirm=confirm_enable/>
            <ConfirmationDialog
                open=disable_open
                title="Disable camera streaming?"
                on_accept=confirm_disable
            >
                <p>
                    "This will also delete the duststreamer, so that it cannot be re-enabled with HTTP access alone."
                </p>
            </ConfirmationDialog>
            <Dialog open=instructions_open title="You're not done yet!" on_close=close_instructions>
                <div class="dialog-content">
                    {move || view! { <Markdown text=instructions()/> }}
                    <InfoBox>
                        <p class="info-text">
                            <strong>"Note"</strong>
                            ": The slight clunkiness of this feature is not an oversight but by-design."
                            <br/>
                            "Valetudo could easily be doing all this for you, but then it would be a one-button, no-thinking, no-skillcheck spycam."
                            <br/> <br/>
                            "It should go without saying that building one-button, no-thinking, no-skillcheck abuse tools is an unethical act not to be done by anyone with a desire to call themselves an adult."
                            <br/>
                            "Consequently, and making the subtext explicit here, wanting to \"helpfully\" pave over this engineered friction is either naive, careless, reckless or just straight dumb."
                            <br/> <br/> "For more information and additional thoughts, check out the "
                            <a
                                target="_blank"
                                rel="noopener"
                                href="https://github.com/Hypfer/Valetudo/releases/tag/2026.08.0"
                            >
                                "2026.08.0 release notes"
                            </a> ", featuring the first release of this functionality." <br/>
                            "(This box only exists because post-introduction, an unreasonable amount of people pinged me with \"Hey hypfer, look what I did! This is how you can make that easier for people!\")"
                        </p>
                    </InfoBox>
                </div>
                <div class="dialog-actions">
                    <button class="btn text" on:click=move |_| instructions_open.set(false)>
                        "Understood"
                    </button>
                </div>
            </Dialog>
        </div>
    }
}

/// The page.
#[component]
pub fn ValetudoOptions() -> impl IntoView {
    let store = use_store();
    let duststreaming = supports(store, Capability::Duststreaming);
    view! {
        <PaperContainer>
            <ListMenu
                primary_header=tr("Valenada Options")
                secondary_header=tr("Tunables and actions provided by Valenada")
            >
                <LanguageItem/>
                <SpacerListMenuItem/>
                <ConfigRestoreItem/>
                <SpacerListMenuItem/>
                <FriendlyNameItem/>
                <UpdateProviderItem/>
                <LinkListMenuItem
                    url="/options/valetudo/analytics"
                    icon=Icon::Statistics
                    primary_label=tr("Analytics")
                    secondary_label=tr("Learn how we use your data")
                />
                {duststreaming
                    .then(|| {
                        view! {
                            <SpacerListMenuItem/>
                            <DuststreamingItem/>
                        }
                    })}
            </ListMenu>
        </PaperContainer>
    }
}
