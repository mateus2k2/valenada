//! The home page layout (`HomePage.tsx`, `controls/MobileControls.tsx`).
//!
//! One DOM for both layouts: on wide screens map and controls sit side by
//! side; on phones the controls are a sheet that opens over the map. The
//! stylesheet does the switching, so the map is never recreated.

use super::ControlsBody;
use crate::components::{IconView, Logo};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::map::live_map::LiveMapPage;
use leptos::prelude::*;

#[component]
pub fn HomePage() -> impl IntoView {
    let controls_open = RwSignal::new(false);
    view! {
        <div class="home" class:controls-open=move || controls_open.get()>
            <div class="home-map">
                <LiveMapPage/>
            </div>
            <div class="home-controls">
                <div class="home-controls-body">
                    <ControlsBody/>
                </div>
                <button
                    class="sheet-handle"
                    aria-label=tr("Toggle controls")
                    on:click=move |_| controls_open.update(|o| *o = !*o)
                >
                    <Logo/>
                    {move || {
                        let icon = if controls_open.get() {
                            Icon::ExpandMore
                        } else {
                            Icon::ExpandLess
                        };
                        view! { <IconView icon=icon/> }
                    }}
                </button>
            </div>
        </div>
    }
}
