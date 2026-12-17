//! The provisioning page: pick or type a Wi-Fi network, enter its password,
//! send both to the robot.

use super::logic::{
    can_apply, list_networks, signal_bars, visible_networks, SCAN_RESULT_BATCH_SIZE,
};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{Capability, WifiConfiguration};
use crate::components::{Dialog, IconView, Logo, Skeleton, Spinner, TextField};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::prelude::*;

/// A Wi-Fi fan with as many segments lit as the signal has bars; all of
/// them when the strength is unknown.
#[component]
fn SignalStrengthIcon(signal: Option<f64>) -> impl IntoView {
    let bars = signal_bars(signal);
    let segment = move |index: u8, d: &'static str| {
        let lit = bars.is_none_or(|bars| index <= bars);
        view! { <path d=d class:faint=!lit></path> }
    };
    view! {
        <svg class="icon wifi-signal" viewBox="0 0 24 24" aria-hidden="true">
            {segment(1, "M12 19v.01")}
            {segment(2, "M9.2 16.2a4 4 0 0 1 5.6 0")}
            {segment(3, "M6.3 13.300a8 8 0 0 1 11.4 0")}
            {segment(4, "M3.500 10.500a12 12 0 0 1 17 0")}
        </svg>
    }
}

/// The networks the robot sees; picking one fills in the SSID.
#[component]
fn WifiScan(on_select: Callback<String>) -> impl IntoView {
    let scan = Query::new(client::fetch_wifi_scan);
    let limit = RwSignal::new(SCAN_RESULT_BATCH_SIZE);
    let networks =
        Memo::new(move |_| scan.with(|s| s.map(|s| list_networks(s)).unwrap_or_default()));

    view! {
        <div class="wifi-scan">
            {move || {
                let networks = networks.get();
                let (shown, more) = visible_networks(&networks, limit.get());
                if shown.is_empty() {
                    return view! {
                        <p class="wifi-scan-empty secondary-text">
                            {tr("No Wi-Fi networks found or background network scan still active")}
                        </p>
                    }
                        .into_any();
                }
                let rows = shown
                    .iter()
                    .cloned()
                    .map(|network| {
                        let label = network.signal_label();
                        let signal = network.signal;
                        let ssid = network.ssid.clone();
                        view! {
                            <button
                                class="wifi-network"
                                on:click=move |_| on_select.run(ssid.clone())
                            >
                                <SignalStrengthIcon signal=signal/>
                                <span class="wifi-network-text">
                                    <span>{network.ssid}</span>
                                    <span class="secondary-text">{label}</span>
                                </span>
                            </button>
                        }
                    })
                    .collect_view();
                view! {
                    {rows}
                    {more
                        .then(|| {
                            view! {
                                <button
                                    class="wifi-network more"
                                    on:click=move |_| limit.update(|l| *l += SCAN_RESULT_BATCH_SIZE)
                                >
                                    {tr("See more results")}
                                </button>
                            }
                        })}
                }
                    .into_any()
            }}
            <button
                class="wifi-network rescan"
                on:click=move |_| {
                    if !scan.is_fetching() {
                        scan.refetch();
                    }
                }
            >
                <IconView icon=Icon::Refresh/>
                <span>
                    {move || {
                        if scan.is_fetching() {
                            tr("Scanning...")
                        } else {
                            tr("Press to scan for Wi-Fi networks")
                        }
                    }}
                </span>
            </button>
        </div>
    }
}

/// Shown instead of the app while the robot is not connected to a Wi-Fi
/// network. `on_applied` runs after the robot accepted new credentials.
#[component]
pub fn ProvisioningPage(on_applied: Callback<()>) -> impl IntoView {
    let store = use_store();
    let scan_supported = store
        .capabilities
        .with_untracked(|c| c.is_some_and(|c| c.contains(&Capability::WifiScan)));
    let version = Query::new(client::fetch_valetudo_version_information);

    let ssid = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let applying = RwSignal::new(false);
    let success_dialog_open = RwSignal::new(false);

    let apply = move |_| {
        let configuration =
            WifiConfiguration::wpa2_psk(ssid.get_untracked(), password.get_untracked());
        store.run_command(
            applying,
            Capability::WifiConfiguration.as_str(),
            async move { client::send_wifi_configuration(&configuration).await },
            move |()| {
                success_dialog_open.set(true);
                on_applied.run(());
            },
        );
    };

    view! {
        <div class="provisioning">
            <section class="card provisioning-paper">
                <div class="provisioning-logo">
                    <Logo/>
                </div>
                <p class="provisioning-intro">
                    {tr("Please join the robot to your Wi-Fi network to start using Valenada")}
                </p>
                <hr/>
                {move || {
                    if store.robot_information.is_pending() || version.is_pending() {
                        return view! { <Skeleton height="6rem"/> }.into_any();
                    }
                    let (Some(robot), Some(version)) = (store.robot_information.data(), version.data())
                    else {
                        return view! { <p class="error-text">{tr("No robot information")}</p> }.into_any();
                    };
                    let facts = [
                        ("Valenada", version.release),
                        ("Manufacturer", robot.manufacturer),
                        ("Model", robot.model_name),
                    ]
                        .into_iter()
                        .map(|(header, body)| {
                            view! {
                                <div class="provisioning-fact">
                                    <span class="caption">{tr(header)}</span>
                                    <span>{body}</span>
                                </div>
                            }
                        })
                        .collect_view();
                    view! { <div class="provisioning-facts">{facts}</div> }.into_any()
                }}
                <hr/>
                {scan_supported
                    .then(|| {
                        view! {
                            <WifiScan on_select=Callback::new(move |name| ssid.set(name))/>
                            <hr/>
                        }
                    })}
                <div class="provisioning-form">
                    <TextField label=tr("SSID/Wi-Fi name") value=ssid/>
                    <TextField label=tr("PSK/Password") value=password input_type="password"/>
                    <button
                        class="btn success provisioning-apply"
                        disabled=move || {
                            applying.get() || !can_apply(&ssid.get(), &password.get())
                        }
                        on:click=apply
                    >
                        {move || {
                            if applying.get() {
                                view! { <Spinner/> }.into_any()
                            } else {
                                tr("Apply").into_any()
                            }
                        }}
                    </button>
                </div>
            </section>
        </div>
        <Dialog open=success_dialog_open title=tr("Wi-Fi configuration is applying")>
            <div class="dialog-content">
                <p>
                    {tr("If you've entered your Wi-Fi credentials correctly, the robot should now join your network.")}
                    <br/> {tr("You can now close this page.")}
                </p>
            </div>
        </Dialog>
    }
}
