//! The application shell: theme, boot sequence, routing
//! (`App.tsx`, `RouterChoice.tsx`, `MainApp.tsx`, `AppRouter.tsx`).

use crate::api::client;
use crate::api::store::{provide_store, use_store, Query};
use crate::api::types::Capability;
use crate::components::{AppBar, NotPorted, Splash, Toasts, WelcomeDialog};
use crate::home::HomePage;
use crate::provisioning::logic::needs_provisioning;
use crate::provisioning::ProvisioningPage;
use crate::router::{
    document_title, navigate, provide_location, resolve, route_possible, use_location,
};
use crate::util::browser::{local_storage_get_json, local_storage_set_json, prefers_dark_mode};
use leptos::prelude::*;

const PALETTE_MODE_KEY: &str = "palette-mode";

/// Light or dark. Persisted like the original does, so both frontends share
/// the setting.
#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: RwSignal<bool>,
}

impl Theme {
    pub fn set_dark(&self, dark: bool) {
        self.dark.set(dark);
        local_storage_set_json(PALETTE_MODE_KEY, if dark { "dark" } else { "light" });
    }
}

fn provide_theme() -> Theme {
    let dark = match local_storage_get_json(PALETTE_MODE_KEY).as_deref() {
        Some("dark") => true,
        Some("light") => false,
        _ => prefers_dark_mode(),
    };
    let theme = Theme {
        dark: RwSignal::new(dark),
    };
    // The stylesheet switches its variables on this attribute.
    Effect::new(move |_| {
        if let Some(root) = document().document_element() {
            let mode = if theme.dark.get() { "dark" } else { "light" };
            let _ = root.set_attribute("data-theme", mode);
        }
    });
    provide_context(theme);
    theme
}

pub fn use_theme() -> Theme {
    expect_context::<Theme>()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BootStage {
    Loading,
    Failed,
    Ready,
}

/// The root component: waits for the data every page relies on
/// (capabilities, Valetudo information), then shows the app.
#[component]
pub fn App() -> impl IntoView {
    provide_theme();
    let store = provide_store();
    provide_location();

    let stage = Memo::new(move |_| {
        if store.capabilities.is_error() || store.valetudo_information.is_error() {
            BootStage::Failed
        } else if store.capabilities.is_pending() || store.valetudo_information.is_pending() {
            BootStage::Loading
        } else {
            BootStage::Ready
        }
    });
    let error = Signal::derive(move || {
        store
            .capabilities
            .error()
            .or_else(|| store.valetudo_information.error())
            .map(|e| e.to_string())
    });
    let retry = Callback::new(move |()| {
        store.capabilities.refetch();
        store.valetudo_information.refetch();
        store.robot_information.refetch();
    });

    view! {
        {move || match stage.get() {
            BootStage::Ready => view! { <RouterChoice/> }.into_any(),
            BootStage::Failed => view! { <Splash error=error on_retry=retry/> }.into_any(),
            BootStage::Loading => {
                view! { <Splash error=Signal::derive(|| None::<String>) on_retry=retry/> }.into_any()
            }
        }}
        <Toasts/>
    }
}

/// On a robot that is not connected to a Wi-Fi network yet, the original
/// shows its provisioning page instead of the app.
#[component]
fn RouterChoice() -> impl IntoView {
    let store = use_store();
    let embedded = store
        .valetudo_information
        .with_untracked(|i| i.is_some_and(|i| i.embedded));
    let needs_check = embedded
        && store
            .capabilities
            .with_untracked(|c| c.is_some_and(|c| c.contains(&Capability::WifiConfiguration)));
    let wifi = Query::new_if(needs_check, client::fetch_wifi_status);
    let bypassed = RwSignal::new(false);
    // Once connected, a later disconnect does not bring the page back.
    Effect::new(move |_| {
        if wifi.with(|w| w.is_some_and(|w| w.state == "connected")) {
            bypassed.set(true);
        }
    });
    // 0: still asking the robot, 1: provisioning, 2: the app.
    let stage = Memo::new(move |_| {
        if needs_check && wifi.is_pending() {
            0
        } else if needs_provisioning(
            embedded,
            needs_check,
            wifi.with(|w| w.map(|w| w.state.clone())).as_deref(),
            bypassed.get(),
        ) {
            1
        } else {
            2
        }
    });

    view! {
        {move || match stage.get() {
            0 => {
                view! {
                    <Splash
                        error=Signal::derive(|| None::<String>)
                        on_retry=Callback::new(move |()| wifi.refetch())
                    />
                }
                    .into_any()
            }
            1 => {
                // The robot may be on the network by the time it answers.
                view! { <ProvisioningPage on_applied=Callback::new(move |()| wifi.refetch())/> }
                    .into_any()
            }
            _ => view! { <MainApp/> }.into_any(),
        }}
    }
}

#[component]
fn MainApp() -> impl IntoView {
    let store = use_store();
    let location = use_location();
    let hidden = RwSignal::new(false);
    let welcome_open = Signal::derive(move || {
        !hidden.get()
            && store
                .valetudo_information
                .with(|i| i.is_some_and(|i| !i.welcome_dialog_dismissed))
    });

    // The page for the current location. A memo, so that pages are only
    // recreated when the route really changes.
    let route = Memo::new(move |_| {
        let capabilities = store.capabilities.data().unwrap_or_default();
        let route = resolve(&location.0.get(), &capabilities).route;
        // The camera pages also depend on the camera stream being enabled.
        if route_possible(route, store.duststreaming_enabled()) {
            route
        } else {
            "/"
        }
    });
    Effect::new(move |_| {
        let (path, route) = (location.0.get(), route.get());
        // Unknown or unavailable routes lead to where `resolve` sent them.
        if path != route {
            navigate(route);
        }
        document().set_title(&document_title(route));
    });

    view! {
        <div class="app">
            <AppBar/>
            <main class="content">{move || page(route.get())}</main>
        </div>
        <WelcomeDialog open=welcome_open hide=Callback::new(move |()| hidden.set(true))/>
    }
}

/// The component for a route. Each area of the app resolves its own routes;
/// whatever nobody claims gets the "not ported" placeholder.
fn page(route: &'static str) -> AnyView {
    if route == "/" {
        return view! { <HomePage/> }.into_any();
    }
    crate::robot::page(route)
        .or_else(|| crate::options::page(route))
        .or_else(|| crate::valetudo::page(route))
        .unwrap_or_else(|| {
            let item = resolve(route, Capability::ALL);
            view! { <NotPorted title=item.title route=item.route source="(unknown)"/> }.into_any()
        })
}
