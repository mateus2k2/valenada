//! The spectator map (`SpectatorMapPage.tsx`): the live map without any
//! controls and, if the robot streams its camera, the camera picture on top
//! of it. A click on the picture cycles through its sizes; on tall, narrow
//! screens the picture sits below the map instead.
//!
//! The layout switch is a CSS media query (`max-aspect-ratio: 3/5`), so
//! there is one DOM for both. Not ported: tapping an obstacle to see its
//! picture.

use super::canvas::{CanvasConfig, CanvasUi, MapCanvasView, MapPageFrame, Paths, Taps};
use super::edit_logic::CameraSize;
use crate::api::store::use_store;
use crate::robot::camera::{camera_view, CameraQueries};
use crate::robot::camera_logic::embeds_camera;
use crate::util::browser::now_ms;
use leptos::ev;
use leptos::prelude::*;

/// Clicks arriving faster than this are one click (touch plus mouse event).
const CYCLE_LOCK_MS: f64 = 75.0;

#[component]
pub fn SpectatorMapPage() -> impl IntoView {
    view! {
        <MapPageFrame>
            <SpectatorMap/>
        </MapPageFrame>
    }
}

#[component]
fn SpectatorMap() -> impl IntoView {
    let store = use_store();
    let map = Signal::derive(move || store.map.data());
    let camera = CameraQueries::new();
    let size = RwSignal::new(CameraSize::Small);
    let last_cycle = StoredValue::new(f64::NEG_INFINITY);
    // The camera only shows while streaming is switched on.
    let content = Memo::new(move |_| {
        let shown = embeds_camera(
            camera.properties.data().as_ref(),
            camera.configuration.data().as_ref(),
        );
        camera.content().filter(|_| shown)
    });

    let escape = window_event_listener(ev::keydown, move |event| {
        if event.key() == "Escape" && size.get_untracked() == CameraSize::Fullscreen {
            size.set(CameraSize::Small);
        }
    });
    on_cleanup(move || escape.remove());

    let config = CanvasConfig {
        shows_entity: |_| true,
        segment_labels: true,
        paths: Paths::All,
        taps: Taps::None,
    };

    view! {
        <div class="spectator" class:with-camera=move || content.with(Option::is_some)>
            <div class="spectator-map map-container">
                <MapCanvasView map=map config=config ui=CanvasUi::passive()/>
            </div>
            {move || {
                content
                    .get()
                    .map(|(content, properties)| {
                        let ratio = format!("{} / {}", properties.width, properties.height);
                        let aspect = f64::from(properties.width)
                            / f64::from(properties.height.max(1));
                        view! {
                            <div
                                class=move || format!("spectator-camera {}", size.get().as_str())
                                style=format!("--camera-ratio: {ratio}; --camera-aspect: {aspect}")
                                on:click=move |_| {
                                    let now = now_ms();
                                    if now - last_cycle.get_value() >= CYCLE_LOCK_MS {
                                        last_cycle.set_value(now);
                                        size.update(|s| *s = s.next());
                                    }
                                }
                            >
                                {camera_view(content, properties)}
                            </div>
                        }
                    })
            }}
        </div>
    }
}
