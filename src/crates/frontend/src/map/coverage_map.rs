//! The robot coverage map (`RobotCoverageMapPage.tsx`, `RobotCoverageMap.tsx`):
//! the map with the robot's path drawn as a wide band, which shows the
//! spots the robot did not reach. Pan and zoom only.

use super::canvas::{CanvasConfig, CanvasUi, MapCanvasView, MapPageFrame, Paths, Taps};
use super::help;
use crate::api::store::use_store;
use crate::components::{HelpDialog, IconView};
use crate::i18n::{tr, tr_or};
use crate::icons::Icon;
use leptos::prelude::*;

#[component]
pub fn RobotCoverageMapPage() -> impl IntoView {
    view! {
        <MapPageFrame needs_status=true>
            <RobotCoverageMap/>
        </MapPageFrame>
    }
}

#[component]
fn RobotCoverageMap() -> impl IntoView {
    let store = use_store();
    let map = Signal::derive(move || store.map.data());
    let help_open = RwSignal::new(false);
    let config = CanvasConfig {
        shows_entity: |_| true,
        segment_labels: false,
        paths: Paths::Coverage,
        taps: Taps::None,
    };

    view! {
        <div class="map-container">
            <MapCanvasView map=map config=config ui=CanvasUi::passive()/>
            <div class="map-tools">
                <button class="fab" title=tr("Help") on:click=move |_| help_open.set(true)>
                    <IconView icon=Icon::Help/>
                </button>
            </div>
            <HelpDialog open=help_open help_text=tr_or(help::ROBOT_COVERAGE_MAP, help::ROBOT_COVERAGE_MAP_PT)/>
        </div>
    }
}
