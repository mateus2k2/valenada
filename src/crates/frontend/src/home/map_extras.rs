//! Pieces the live map's overlay is built from: the mode switcher
//! (`map/LiveMapModeSwitcher.tsx`), a button that tells a click from a long
//! press (the original's `use-long-press`), and the "connect with other
//! applications" dialog (`components/IntegrationHelpDialog.tsx`).

use super::integration_help::{IntegrationHelp, LONG_PRESS_MS};
use super::obstacles::TappedObstacle;
use crate::api::http;
use crate::api::store::Query;
use crate::api::types::ObstacleImagesProperties;
use crate::components::{Dialog, IconView, InfoBox, Skeleton, Spinner};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::map::zones::LiveMapMode;
use crate::robot::camera_logic::{obstacle_image_path, placeholder_data_url};
use leptos::leptos_dom::helpers::TimeoutHandle;
use leptos::prelude::*;
use std::time::Duration;

fn mode_icon(mode: LiveMapMode) -> Icon {
    match mode {
        LiveMapMode::Segments => Icon::Layers,
        LiveMapMode::Zones => Icon::Zone,
        LiveMapMode::GoTo => Icon::Pin,
        LiveMapMode::None => Icon::Question,
    }
}

/// A speed dial: one round button showing the current mode; clicking it
/// unfolds the supported modes below it, each with its name next to it.
#[component]
pub fn LiveMapModeSwitcher(
    /// In the order they are listed.
    supported_modes: Vec<LiveMapMode>,
    #[prop(into)] current_mode: Signal<LiveMapMode>,
    set_mode: Callback<LiveMapMode>,
) -> impl IntoView {
    let open = RwSignal::new(false);
    view! {
        <div class="speed-dial" class:open=move || open.get()>
            <button
                class="fab speed-dial-fab"
                title=tr("Map Mode Selector")
                aria-label=tr("Map Mode Selector")
                aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|o| *o = !*o)
            >
                {move || view! { <IconView icon=mode_icon(current_mode.get())/> }}
            </button>
            <div class="speed-dial-actions" role="menu">
                {supported_modes
                    .into_iter()
                    .map(|mode| {
                        view! {
                            <button
                                class="speed-dial-action"
                                role="menuitem"
                                aria-label=tr(mode.label())
                                on:click=move |_| {
                                    set_mode.run(mode);
                                    open.set(false);
                                }
                            >
                                <span class="speed-dial-label">{tr(mode.label())}</span>
                                <span class="fab small">
                                    <IconView icon=mode_icon(mode)/>
                                </span>
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
        </div>
    }
}

/// A button with two actions: `on_click` for a normal click, `on_long_press`
/// when it is held for half a second. Moving off the button cancels both.
#[component]
pub fn LongPressButton(
    class: &'static str,
    #[prop(into)] disabled: Signal<bool>,
    #[prop(into, optional)] busy: Signal<bool>,
    on_click: Callback<()>,
    on_long_press: Callback<()>,
    children: Children,
) -> impl IntoView {
    let pressed = StoredValue::new(false);
    let timer = StoredValue::new(None::<TimeoutHandle>);
    let cancel = move || {
        pressed.try_set_value(false);
        if let Some(handle) = timer.try_update_value(Option::take).flatten() {
            handle.clear();
        }
    };
    on_cleanup(cancel);

    view! {
        <button
            class=class
            disabled=move || disabled.get()
            on:pointerdown=move |event| {
                // Browsers deliver pointer events to disabled buttons too.
                if disabled.get_untracked()
                    || (event.pointer_type() == "mouse" && event.button() != 0)
                {
                    return;
                }
                cancel();
                pressed.set_value(true);
                let handle = set_timeout_with_handle(
                    move || {
                        if pressed.try_get_value() == Some(true) {
                            pressed.set_value(false);
                            on_long_press.run(());
                        }
                    },
                    Duration::from_millis(LONG_PRESS_MS),
                );
                timer.set_value(handle.ok());
            }
            on:pointerup=move |_| {
                // Still pressed: the long press has not fired.
                if pressed.get_value() {
                    cancel();
                    on_click.run(());
                }
            }
            on:pointerleave=move |_| cancel()
            on:pointercancel=move |_| cancel()
            on:click=move |event| {
                // Pointer clicks were handled above; this is the keyboard.
                if event.detail() == 0 {
                    on_click.run(());
                }
            }
            on:contextmenu=move |event| event.prevent_default()
        >
            <Show when=move || busy.get()>
                <Spinner/>
            </Show>
            {children()}
        </button>
    }
}

/// The picture the robot took of an obstacle (`components/ObstacleImage.tsx`).
/// If it cannot be loaded, the placeholder picture takes its place.
#[component]
pub fn ObstacleImage(
    id: String,
    /// The size the pictures have, once known.
    properties: Query<ObstacleImagesProperties>,
) -> impl IntoView {
    let failed = RwSignal::new(false);
    let loaded = RwSignal::new(false);
    let src = http::url(&obstacle_image_path(&id));
    view! {
        {move || match properties.data() {
            // The live map loads the properties up front, so this is rare.
            None => view! { <Skeleton height="3rem"/> }.into_any(),
            Some(properties) => {
                let (width, height) = (properties.dimensions.width, properties.dimensions.height);
                let src = src.clone();
                view! {
                    <img
                        class="obstacle-image"
                        class:loading=move || !loaded.get()
                        alt=tr("Obstacle")
                        width=width
                        height=height
                        src=move || {
                            if failed.get() {
                                placeholder_data_url(width, height)
                            } else {
                                src.clone()
                            }
                        }
                        on:load=move |_| {
                            if !failed.get_untracked() {
                                loaded.set(true);
                            }
                        }
                        on:error=move |_| failed.set(true)
                    />
                }
                    .into_any()
            }
        }}
    }
}

/// The dialog a tapped obstacle opens: its picture, if the robot has the
/// capability and the obstacle a picture, and its label.
#[component]
pub fn ObstacleDialog(
    obstacle: RwSignal<Option<TappedObstacle>>,
    /// `None` on robots without obstacle pictures.
    image_properties: Option<Query<ObstacleImagesProperties>>,
) -> impl IntoView {
    let close = move || obstacle.set(None);
    view! {
        <Dialog
            open=Signal::derive(move || obstacle.with(Option::is_some))
            title=tr("Obstacle Information")
            on_close=Callback::new(move |()| close())
        >
            <div class="dialog-content obstacle-dialog">
                {move || {
                    obstacle
                        .get()
                        .map(|obstacle| {
                            let image = obstacle
                                .id
                                .zip(image_properties)
                                .map(|(id, properties)| {
                                    view! { <ObstacleImage id=id properties=properties/> }
                                });
                            view! {
                                {image}
                                <p class="obstacle-label">{obstacle.label}</p>
                            }
                        })
                }}
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| close()>
                    {tr("OK")}
                </button>
            </div>
        </Dialog>
    }
}

/// Shows the payload that triggers a map action from other applications.
#[component]
pub fn IntegrationHelpDialog(
    open: RwSignal<bool>,
    help: IntegrationHelp,
    #[prop(into)] payload: Signal<String>,
) -> impl IntoView {
    view! {
        <Dialog
            open=open
            title=tr("Connect with other applications")
            on_close=Callback::new(move |()| open.set(false))
        >
            <div class="dialog-content integration-help">
                <p>{tr(help.helper_text())}</p>
                {help
                    .coordinates_warning()
                    .then(|| {
                        view! {
                            <InfoBox>
                                <p class="integration-help-warning">
                                    {tr("Please note that the coordinates displayed here can become invalid if the underlying map changes.")}
                                </p>
                            </InfoBox>
                        }
                    })}
                <pre class="integration-help-payload">{move || payload.get()}</pre>
            </div>
            <div class="dialog-actions">
                <button class="btn text" on:click=move |_| open.set(false)>
                    {tr("OK")}
                </button>
            </div>
        </Dialog>
    }
}
