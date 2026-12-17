//! The camera page (`robot/Duststream.tsx`) and the camera frame that the
//! manual control page embeds.
//!
//! Not ported: decoding the video. The original plays the robot's MPEG-TS
//! stream with the jsmpeg library; this frontend has no MPEG decoder, so
//! where the video would be it shows the placeholder with a note.

use super::camera_logic::{camera_content, placeholder_data_url, CameraContent};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{Capability, DuststreamingConfiguration, DuststreamingProperties};
use crate::components::PaperContainer;
use crate::i18n::tr;
use leptos::ev;
use leptos::prelude::*;

/// The placeholder picture filling its (black) frame, with an optional
/// caption along the bottom (`DuststreamPlaceholder`).
#[component]
pub fn DuststreamPlaceholder(
    properties: DuststreamingProperties,
    #[prop(optional)] caption: Option<&'static str>,
) -> impl IntoView {
    view! {
        <div class="camera-view">
            <img
                class="camera-placeholder"
                alt=""
                src=placeholder_data_url(properties.width, properties.height)
            />
            {caption.map(|caption| view! { <p class="camera-caption">{tr(caption)}</p> })}
        </div>
    }
}

/// Where the original shows the live video (`DuststreamCanvas`).
#[component]
pub fn DuststreamCanvas(properties: DuststreamingProperties) -> impl IntoView {
    view! {
        <DuststreamPlaceholder
            properties=properties
            caption="The camera is streaming, but this frontend cannot decode the video yet."
        />
    }
}

/// The two queries every camera view needs. Only sent to robots that have
/// the capability.
#[derive(Clone, Copy)]
pub struct CameraQueries {
    pub properties: Query<DuststreamingProperties>,
    pub configuration: Query<DuststreamingConfiguration>,
}

impl CameraQueries {
    pub fn new() -> Self {
        let store = use_store();
        let supported = store
            .capabilities
            .with_untracked(|c| c.is_some_and(|c| c.contains(&Capability::Duststreaming)));
        // The setting is shared with the app bar and the router; it may have
        // been changed on the options page since it was loaded.
        let configuration = store.duststreaming_configuration;
        if supported {
            configuration.refetch();
        }
        Self {
            properties: Query::new_if(supported, client::fetch_duststreaming_properties),
            configuration,
        }
    }

    /// What to show in the camera frame. Reactive.
    pub fn content(&self) -> Option<(CameraContent, DuststreamingProperties)> {
        let properties = self.properties.data()?;
        let content = camera_content(Some(&properties), self.configuration.data().as_ref())?;
        Some((content, properties))
    }
}

impl Default for CameraQueries {
    fn default() -> Self {
        Self::new()
    }
}

/// Video or placeholder, whatever `content` says.
pub fn camera_view(content: CameraContent, properties: DuststreamingProperties) -> AnyView {
    match content {
        CameraContent::Video => view! { <DuststreamCanvas properties=properties/> }.into_any(),
        CameraContent::Placeholder => {
            view! { <DuststreamPlaceholder properties=properties/> }.into_any()
        }
    }
}

/// The camera page: the picture in its aspect ratio; a click makes it fill
/// the window, another click or Escape goes back.
#[component]
pub fn Camera() -> impl IntoView {
    let queries = CameraQueries::new();
    let fullscreen = RwSignal::new(false);
    let content = Memo::new(move |_| queries.content());

    let escape = window_event_listener(ev::keydown, move |event| {
        if event.key() == "Escape" && fullscreen.get_untracked() {
            fullscreen.set(false);
        }
    });
    on_cleanup(move || escape.remove());

    view! {
        <PaperContainer>
            {move || {
                content
                    .get()
                    .map(|(content, properties)| {
                        let ratio = format!("{} / {}", properties.width, properties.height);
                        view! {
                            <div
                                class="camera-frame clickable"
                                class:fullscreen=move || fullscreen.get()
                                style:aspect-ratio=move || (!fullscreen.get()).then(|| ratio.clone())
                                on:click=move |_| fullscreen.update(|f| *f = !*f)
                            >
                                {camera_view(content, properties)}
                            </div>
                        }
                    })
            }}
        </PaperContainer>
    }
}
