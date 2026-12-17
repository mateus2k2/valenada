//! Connectivity options: the overview and the auth, network advertisement,
//! NTP and Wi-Fi pages (`options/connectivity/*.tsx`). MQTT is in `mqtt.rs`.

use super::common::{save_setting, supports, HeroIcon, SaveButton, StatusHero};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{
    ntp_state, Capability, HTTPBasicAuthConfiguration, NTPClientConfiguration,
    NetworkAdvertisementConfiguration, WifiConfiguration,
};
use crate::components::{
    Checkbox, ConfirmationDialog, DetailPageHeaderRow, Dialog, InfoBox, LinkListMenuItem, ListMenu,
    LoadState, PaperContainer, SpacerListMenuItem, TextField,
};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::options::settings_logic::{
    extract_host_from_url, format_ratio, parse_ntp_numbers, wifi_signal_bars, MS_PER_HOUR,
};
use leptos::prelude::*;

/// `ConnectivityOptions.tsx`: links to the pages below.
#[component]
pub fn ConnectivityOptions() -> impl IntoView {
    let store = use_store();
    let wifi = supports(store, Capability::WifiConfiguration);
    view! {
        <PaperContainer>
            <ListMenu
                primary_header=tr("Connectivity Options")
                secondary_header=tr("Configure how Valenada and your robot communicate with the outside world")
            >
                {wifi
                    .then(|| {
                        view! {
                            <LinkListMenuItem
                                url="/options/connectivity/wifi"
                                primary_label=tr("Wi-Fi Connectivity")
                                secondary_label=tr("Check connection details and modify the configuration")
                                icon=Icon::Connectivity
                            />
                            <SpacerListMenuItem/>
                        }
                    })}
                <LinkListMenuItem
                    url="/options/connectivity/mqtt"
                    primary_label=tr("MQTT Connectivity")
                    secondary_label=tr("Connect Valenada to your MQTT Broker")
                    icon=Icon::Server
                />
                <LinkListMenuItem
                    url="/options/connectivity/ntp"
                    primary_label=tr("NTP Connectivity")
                    secondary_label=tr("Configure the integrated Network Time Protocol (NTP) client")
                    icon=Icon::Clock
                />
                <LinkListMenuItem
                    url="/options/connectivity/networkadvertisement"
                    primary_label=tr("Network Advertisement")
                    secondary_label=tr("Control Bonjour/mDNS and SSDP/UPnP discoverability")
                    icon=Icon::Broadcast
                />
                <LinkListMenuItem
                    url="/options/connectivity/auth"
                    primary_label=tr("Auth Settings")
                    secondary_label=tr("Restrict access to Valenada")
                    icon=Icon::Key
                />
            </ListMenu>
        </PaperContainer>
    }
}

/// `AuthSettingsPage.tsx`: HTTP basic auth.
#[component]
pub fn AuthSettingsPage() -> impl IntoView {
    let store = use_store();
    let config = Query::new(client::fetch_http_basic_auth_configuration);
    let enabled = RwSignal::new(false);
    let username = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let modified = RwSignal::new(false);
    let saving = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(stored) = config.data() {
            enabled.set(stored.enabled);
            username.set(stored.username);
            password.set(stored.password);
        }
    });
    let touch = Callback::new(move |_: String| modified.set(true));
    let disabled = Signal::derive(move || !enabled.get());
    let save = move |()| {
        let new = HTTPBasicAuthConfiguration {
            enabled: enabled.get_untracked(),
            username: username.get_untracked(),
            password: password.get_untracked(),
        };
        modified.set(false);
        save_setting(
            store,
            saving,
            "HTTP Basic Auth",
            async move { client::send_http_basic_auth_configuration(&new).await },
            move |()| config.refetch(),
        );
    };

    view! {
        <PaperContainer>
            <DetailPageHeaderRow title=tr("HTTP Basic Auth") icon=Icon::Lock/>
            <Show
                when=move || config.with(|c| c.is_some())
                fallback=move || {
                    view! {
                        <LoadState
                            is_error=Signal::derive(move || config.is_error())
                            error=tr("Error loading HTTP Basic Auth configuration")
                        />
                    }
                }
            >
                <Checkbox
                    label=tr("HTTP Basic Auth enabled")
                    checked=enabled
                    on_change=move |_| modified.set(true)
                />
                <div class="form-row">
                    <TextField label=tr("Username") value=username disabled=disabled on_input=touch/>
                    <TextField
                        label=tr("Password")
                        value=password
                        input_type="password"
                        disabled=disabled
                        on_input=touch
                    />
                </div>
                <div class="form-info">
                    <InfoBox>
                        <p class="info-text">
                            {tr("Valenada will by default try to block access from public-routable IP addresses for your safety and convenience.")}
                            <br/>
                            {tr("If you want to allow external access to your Valenada instance, consider using a VPN such as WireGuard or OpenVPN to ensure the safety of your network.")}
                            <br/> <br/>
                            {tr("If you don't want to use a VPN, usage of a reverse proxy in front of Valenada and all of your other IoT and network services (e.g. Home Assistant, Jellyfin) is strongly recommended. ")}
                            {tr("A proper Webserver (e.g. nginx, Apache) is engineered and hardened to be public-facing. ")}
                            {tr("Additionally, a setup like that provides you with central access logs and the ability to implement a central auth.")}
                        </p>
                    </InfoBox>
                </div>
                <SaveButton
                    disabled=Signal::derive(move || !modified.get())
                    saving=saving
                    on_save=save
                />
            </Show>
        </PaperContainer>
    }
}

/// `NetworkAdvertisementSettingsPage.tsx`.
#[component]
pub fn NetworkAdvertisementSettingsPage() -> impl IntoView {
    let store = use_store();
    let config = Query::new(client::fetch_network_advertisement_configuration);
    let properties = Query::new(client::fetch_network_advertisement_properties);
    let enabled = RwSignal::new(false);
    let hostname = RwSignal::new(String::new());
    let modified = RwSignal::new(false);
    let saving = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(stored) = config.data() {
            enabled.set(stored.enabled);
        }
    });
    Effect::new(move |_| {
        if let Some(properties) = properties.data() {
            hostname.set(properties.zeroconf_hostname);
        }
    });
    let save = move |()| {
        let new = NetworkAdvertisementConfiguration {
            enabled: enabled.get_untracked(),
        };
        modified.set(false);
        save_setting(
            store,
            saving,
            "Network Advertisement",
            async move { client::send_network_advertisement_configuration(&new).await },
            move |()| config.refetch(),
        );
    };

    view! {
        <PaperContainer>
            <DetailPageHeaderRow title=tr("Network Advertisement") icon=Icon::Broadcast/>
            <Show
                when=move || config.with(|c| c.is_some()) && properties.with(|p| p.is_some())
                fallback=move || {
                    view! {
                        <LoadState
                            is_error=Signal::derive(move || {
                                config.is_error() || properties.is_error()
                            })
                            error=tr("Error loading Network Advertisement configuration")
                        />
                    }
                }
            >
                <Checkbox
                    label=tr("Network Advertisement enabled")
                    checked=enabled
                    on_change=move |_| modified.set(true)
                />
                <div class="form-row">
                    <TextField label=tr("Zeroconf Hostname") value=hostname disabled=true/>
                </div>
                <div class="form-info">
                    <InfoBox>
                        <p class="info-text">
                            {tr("To allow quick autodiscovery by the companion apps, Valenada advertises its presence on your local network using mDNS/Bonjour and SSDP/UPnP. ")}
                            {tr("It is not recommended to disable this feature, as it will break those companion apps.")}
                            <br/> <br/>
                            {tr("One common pitfall of these \"it just works\" technologies is that they're incredibly hard to debug the moment they don't anymore. ")}
                            {tr("They're using Multicast broadcasts, which, by-default, cannot traverse subnet boundaries. ")}
                            {tr("It is also a networking feature obscure enough to still sometimes be broken by bad Wi-Fi driver or OS updates, misconfiguration or just broken hardware in general.")}
                            <br/>
                            {tr("They are, however, optional, as you just need to know the IP of the robot to talk with Valenada. ")}
                            {tr("You can get that from your router's webinterface and then e.g., create a browser bookmark for it.")}
                        </p>
                    </InfoBox>
                </div>
                <SaveButton
                    disabled=Signal::derive(move || !modified.get())
                    saving=saving
                    on_save=save
                />
            </Show>
        </PaperContainer>
    }
}

/// `NTPConnectivityPage.tsx`: client status and configuration.
#[component]
pub fn NTPConnectivityPage() -> impl IntoView {
    let store = use_store();
    let status = Query::new(client::fetch_ntp_client_status);
    status.refetch_every(5_000);
    let config = Query::new(client::fetch_ntp_client_configuration);
    let enabled = RwSignal::new(false);
    let server = RwSignal::new(String::new());
    let port = RwSignal::new(String::new());
    let hours = RwSignal::new(String::new());
    let seconds = RwSignal::new(String::new());
    let modified = RwSignal::new(false);
    let saving = RwSignal::new(false);
    Effect::new(move |_| {
        if let Some(stored) = config.data() {
            enabled.set(stored.enabled);
            server.set(stored.server);
            port.set(stored.port.to_string());
            hours.set(format_ratio(stored.interval, MS_PER_HOUR));
            seconds.set(format_ratio(stored.timeout, 1000));
        }
    });
    let touch = Callback::new(move |_: String| modified.set(true));
    let disabled = Signal::derive(move || !enabled.get());
    let numbers = Memo::new(move |_| parse_ntp_numbers(&port.get(), &hours.get(), &seconds.get()));
    let number_error = move |field: RwSignal<String>| {
        Signal::derive(move || {
            crate::options::settings_logic::parse_int(&field.get())
                .is_none()
                .then(|| tr("Not a number"))
        })
    };
    let save = move |()| {
        // Without valid numbers the button is disabled.
        let Some((port, interval, timeout)) = numbers.get_untracked() else {
            return;
        };
        let new = NTPClientConfiguration {
            enabled: enabled.get_untracked(),
            server: server.get_untracked(),
            port,
            interval,
            timeout,
        };
        modified.set(false);
        save_setting(
            store,
            saving,
            "NTP Client",
            async move { client::send_ntp_client_configuration(&new).await },
            move |()| {
                config.refetch();
                status.refetch();
            },
        );
    };
    let state_class = move || status.with(|s| s.map(|s| s.state.class.clone()).unwrap_or_default());
    let icon = Signal::derive(move || match state_class().as_str() {
        ntp_state::SYNCED => Icon::Check,
        ntp_state::ERROR => Icon::Warning,
        ntp_state::DISABLED => Icon::Close,
        _ => Icon::Sync,
    });

    view! {
        <PaperContainer>
            <DetailPageHeaderRow
                title=tr("NTP Connectivity")
                icon=Icon::Clock
                on_refresh=move |()| status.refetch()
                refreshing=Signal::derive(move || status.is_fetching())
            />
            <Show
                when=move || status.with(|s| s.is_some()) && config.with(|c| c.is_some())
                fallback=move || {
                    view! {
                        <LoadState
                            is_error=Signal::derive(move || status.is_error() || config.is_error())
                            error=tr("Error loading NTP Client configuration")
                        />
                    }
                }
            >
                <StatusHero>
                    <HeroIcon icon=icon/>
                    {move || {
                        let state = status.with(|s| s.map(|s| s.state.clone()))?;
                        let view = match state.class.as_str() {
                            ntp_state::ERROR => {
                                view! {
                                    <span class="status-hero-title error-text">
                                        {tr("Error: ")} {state.type_.unwrap_or_default()}
                                    </span>
                                    <span class="error-text">{state.message.unwrap_or_default()}</span>
                                }
                                    .into_any()
                            }
                            ntp_state::ENABLED => {
                                view! { <span class="status-hero-title">{tr("Time sync enabled")}</span> }
                                    .into_any()
                            }
                            ntp_state::DISABLED => {
                                view! { <span class="status-hero-title">{tr("Time sync disabled")}</span> }
                                    .into_any()
                            }
                            ntp_state::SYNCED => {
                                view! {
                                    <span class="status-hero-title">{tr("Time sync successful")}</span>
                                    <span>
                                        {tr("Offset: ")} {state.offset.map(|o| o.to_string()).unwrap_or_default()}
                                        " ms"
                                    </span>
                                }
                                    .into_any()
                            }
                            _ => ().into_any(),
                        };
                        Some(view)
                    }}
                    <span class="status-hero-detail">
                        {tr("Current robot time: ")}
                        {move || status.with(|s| s.map(|s| s.robot_time.clone()).unwrap_or_default())}
                    </span>
                </StatusHero>
                <hr class="form-divider"/>
                <Checkbox label=tr("NTP enabled") checked=enabled on_change=move |_| modified.set(true)/>
                <div class="form-row">
                    <TextField
                        label=tr("Server")
                        value=server
                        disabled=disabled
                        transform=Callback::new(|typed: String| extract_host_from_url(&typed))
                        on_input=touch
                    />
                    <TextField
                        label=tr("Port")
                        value=port
                        input_type="number"
                        disabled=disabled
                        error=number_error(port)
                        on_input=touch
                    />
                    <TextField
                        label=tr("Interval (hours)")
                        value=hours
                        input_type="number"
                        disabled=disabled
                        error=number_error(hours)
                        on_input=touch
                    />
                    <TextField
                        label=tr("Timeout (seconds)")
                        value=seconds
                        input_type="number"
                        disabled=disabled
                        error=number_error(seconds)
                        on_input=touch
                    />
                </div>
                <div class="form-info">
                    <InfoBox>
                        <p class="info-text">
                            {tr("Valenada needs a synchronized clock for timers to work and the log timestamps to make sense. ")}
                            {tr("Additionally, anything using TLS (e.g. the inbuilt Updater) also requires the correct current time to work.")}
                        </p>
                    </InfoBox>
                </div>
                <SaveButton
                    disabled=Signal::derive(move || !modified.get() || numbers.get().is_none())
                    saving=saving
                    on_save=save
                />
            </Show>
        </PaperContainer>
    }
}

/// `WifiConnectivityPage.tsx`: connection status and, where the robot allows
/// it, a new SSID and password.
#[component]
pub fn WifiConnectivityPage() -> impl IntoView {
    let store = use_store();
    let status = Query::new(client::fetch_wifi_status);
    let properties = Query::new(client::fetch_wifi_configuration_properties);
    let ssid = RwSignal::new(String::new());
    let psk = RwSignal::new(String::new());
    let modified = RwSignal::new(false);
    let saving = RwSignal::new(false);
    let confirmation_open = RwSignal::new(false);
    let final_open = RwSignal::new(false);
    let ap_dialog = RwSignal::new(false);
    let ap_info = RwSignal::new(None::<client::ApModeInfo>);
    let enter_ap = move |_| {
        store.run_command(
            saving,
            "WifiAccessPoint",
            async move { client::enter_ap_mode().await },
            move |info: client::ApModeInfo| {
                ap_info.set(Some(info));
                ap_dialog.set(true);
            },
        );
    };
    let touch = Callback::new(move |_: String| modified.set(true));
    let reconfigurable = Signal::derive(move || {
        properties.with(|p| p.is_some_and(|p| p.provisioned_reconfiguration_supported))
    });
    let apply = Callback::new(move |()| {
        let new = WifiConfiguration::wpa2_psk(ssid.get_untracked(), psk.get_untracked());
        store.run_command(
            saving,
            Capability::WifiConfiguration.as_str(),
            async move { client::send_wifi_configuration(&new).await },
            move |()| {
                status.refetch();
                final_open.set(true);
            },
        );
    });
    let state = move || status.with(|s| s.map(|s| s.state.clone()).unwrap_or_default());
    let icon = Signal::derive(move || match state().as_str() {
        "connected" => Icon::Connectivity,
        "not_connected" => Icon::Close,
        _ => Icon::Help,
    });

    view! {
        <PaperContainer>
            <DetailPageHeaderRow
                title=tr("Wi-Fi Connectivity")
                icon=Icon::Connectivity
                on_refresh=move |()| status.refetch()
                refreshing=Signal::derive(move || status.is_fetching())
            />
            <Show
                when=move || status.with(|s| s.is_some()) && properties.with(|p| p.is_some())
                fallback=move || {
                    view! {
                        <LoadState
                            is_error=Signal::derive(move || status.is_error() || properties.is_error())
                            error=tr("Error loading Wi-Fi Status")
                        />
                    }
                }
            >
                <StatusHero>
                    <HeroIcon icon=icon/>
                    {move || {
                        let status = status.data()?;
                        let view = match status.state.as_str() {
                            "not_connected" => {
                                view! { <span class="status-hero-title">{tr("Not connected")}</span> }
                                    .into_any()
                            }
                            "connected" => {
                                let details = status.details;
                                let bars = wifi_signal_bars(details.signal);
                                view! {
                                    <span class="status-hero-title">
                                        {details.ssid.unwrap_or_else(|| tr("Unknown SSID"))}
                                    </span>
                                    {details
                                        .signal
                                        .map(|signal| {
                                            view! {
                                                <span
                                                    class="status-hero-muted"
                                                    title=format!("{bars} of 4 bars")
                                                >
                                                    {signal.to_string()}
                                                    " dBm"
                                                </span>
                                            }
                                        })}
                                    {details
                                        .ips
                                        .map(|ips| {
                                            view! {
                                                <span class="status-hero-muted selectable">
                                                    {ips
                                                        .into_iter()
                                                        .map(|ip| view! { <span>{ip}</span> <br/> })
                                                        .collect_view()}
                                                </span>
                                            }
                                        })}
                                }
                                    .into_any()
                            }
                            _ => view! { <span class="status-hero-title">{tr("Unknown")}</span> }.into_any(),
                        };
                        Some(view)
                    }}
                </StatusHero>
                <hr class="form-divider"/>
                <h3 class="form-title">{tr("Change Wi-Fi configuration")}</h3>
                <Show
                    when=move || reconfigurable.get()
                    fallback=|| {
                        view! {
                            <div class="form-info">
                                <InfoBox>
                                    <p class="info-text">
                                        {tr("To connect your robot to a different Wi-Fi network, you need to do a Wi-Fi reset and then configure the new one using Valenada. ")}
                                        {tr("For most Xiaomi-ecosystem-style robots, this means pressing and holding the two outer buttons (usually \"Home\" and \"Spot Clean\" or \"Home\" and \"Power\" if there are just two) until the robot talks to you.")}
                                        <br/> <br/>
                                        {tr("Some supported robots may have dedicated connectivity buttons you need to press and hold. ")}
                                        {tr("If it is anything more special than that, you will find guidance for your model of robot on the \"Supported Robots\" page in the docs on ")}
                                        <a href="https://valetudo.cloud" target="_blank" rel="noreferrer">
                                            "valetudo.cloud"
                                        </a> "." <br/>
                                        {tr("The robot may also have come with a manual by the vendor, which might contain guidance.")}
                                        <br/> <br/> <strong>{tr("Note:")}</strong> <br/>
                                        {tr("Don't be confused by buttons labelled \"Reset\" close to a Wi-Fi LED.")}
                                        <br/>
                                        {tr("Proximity does not mean that they're related. Instead, they usually factory-reset the machine, which is not what you want.")}
                                    </p>
                                </InfoBox>
                            </div>
                            <hr class="form-divider"/>
                        }
                    }
                >
                    <div class="form-row">
                        <TextField label=tr("SSID/Wi-Fi name") value=ssid on_input=touch/>
                        <TextField
                            label=tr("PSK/Password")
                            value=psk
                            input_type="password"
                            on_input=touch
                        />
                    </div>
                    <SaveButton
                        disabled=Signal::derive(move || {
                            !(modified.get() && !ssid.with(String::is_empty)
                                && !psk.with(String::is_empty))
                        })
                        saving=saving
                        on_save=move |()| confirmation_open.set(true)
                    />
                </Show>
                <hr class="form-divider"/>
                <h3 class="form-title">{tr("Wi-Fi setup hotspot")}</h3>
                <div class="form-info">
                    <InfoBox>
                        <p class="info-text">
                            {tr("Can't reach the robot on your network, or want a clean setup? Switch it to its own Wi-Fi setup hotspot and reconfigure from there — no reset buttons, no SSH, no app. The robot returns to its previous Wi-Fi by itself if you don't finish.")}
                        </p>
                    </InfoBox>
                </div>
                <button class="btn" on:click=enter_ap>
                    {tr("Switch to setup hotspot (AP mode)")}
                </button>
            </Show>
            <ConfirmationDialog
                open=confirmation_open
                title=tr("Apply new Wi-Fi configuration?")
                on_accept=apply
            >
                <p>
                    {tr("Are you sure you want to apply the new Wifi settings?")} <br/> <br/>
                    <strong>{tr("Hint:")}</strong> <br/>
                    {tr("You can always revert back to the integrated Wifi Hotspot. ")}
                    {tr("Check the documentation supplied with your robot for instructions on how to do so.")}
                </p>
            </ConfirmationDialog>
            <Dialog open=final_open title=tr("New Wifi configuration is applying")>
                <div class="dialog-content">
                    <p>
                        {tr("After pressing OK the page will refresh. However, you will most likely need to change the URL since the robot will connect to a new Wifi.")}
                    </p>
                </div>
                <div class="dialog-actions">
                    <button
                        class="btn text"
                        on:click=|_| {
                            let _ = window().location().reload();
                        }
                    >
                        {tr("OK")}
                    </button>
                </div>
            </Dialog>
            <Dialog open=ap_dialog title=tr("Setup hotspot starting")>
                <div class="dialog-content">
                    <p>
                        {tr("The robot is switching to a Wi-Fi setup hotspot. In about 15 seconds, connect your phone or computer to the open Wi-Fi network ")}
                        <strong>{move || ap_info.get().map(|i| i.ssid).unwrap_or_default()}</strong>
                        {tr(", then open ")}
                        <strong>{move || ap_info.get().map(|i| i.url).unwrap_or_default()}</strong>
                        {tr(" and set your home Wi-Fi there.")} <br/> <br/>
                        {tr("If you don't finish, the robot returns to its previous Wi-Fi by itself after a few minutes.")}
                    </p>
                </div>
                <div class="dialog-actions">
                    <button class="btn text" on:click=move |_| ap_dialog.set(false)>
                        {tr("OK")}
                    </button>
                </div>
            </Dialog>
        </PaperContainer>
    }
}
