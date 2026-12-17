//! Robot options (`robot/RobotOptions.tsx`): the toggles, selects and
//! actions the robot's capabilities offer, grouped under sub headers, plus
//! links to the system options and quirks.

use super::common::supports;
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{
    AutoEmptyDockAutoEmptyDurationPayload, AutoEmptyDockAutoEmptyIntervalPayload, Capability,
    CarpetSensorModePayload, CleanRouteControlProperties, CleanRoutePayload,
    MopDockMopDryingTimePayload, MopDockMopWashTemperaturePayload,
};
use crate::api::ApiError;
use crate::components::{
    ButtonListMenuItem, LinkListMenuItem, ListMenu, PaperContainer, SelectListMenuItem,
    SelectOption, SpacerListMenuItem, SubHeaderListMenuItem, ToggleSwitchListMenuItem,
};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::options::settings_logic::{
    clean_route_description, mop_drying_time_description, sorted_options, system_options_label,
    OptionTable, AUTO_EMPTY_DURATIONS, AUTO_EMPTY_INTERVALS, CARPET_SENSOR_MODES, CLEAN_ROUTES,
    MOP_DRYING_TIMES, MOP_WASH_TEMPERATURES,
};
use leptos::prelude::*;

/// A switch for a capability that is just on or off.
#[component]
fn ToggleItem(
    capability: Capability,
    icon: Icon,
    primary_label: &'static str,
    secondary_label: &'static str,
) -> impl IntoView {
    let store = use_store();
    let state = Query::new(move || client::fetch_toggle_state(capability));
    let changing = RwSignal::new(false);
    view! {
        <ToggleSwitchListMenuItem
            icon=icon
            primary_label=tr(primary_label)
            secondary_label=tr(secondary_label)
            value=Signal::derive(move || state.with(|s| s.is_some_and(|s| s.enabled)))
            disabled=Signal::derive(move || {
                state.is_fetching() || changing.get() || state.error().is_some()
            })
            load_error=Signal::derive(move || state.is_error())
            on_change=move |enable| {
                store
                    .run_command(
                        changing,
                        capability.as_str(),
                        client::send_toggle_state(capability, enable),
                        move |()| state.refetch(),
                    );
            }
        />
    }
}

/// The capabilities whose setting is one value out of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selectable {
    CarpetSensorMode,
    AutoEmptyInterval,
    AutoEmptyDuration,
    MopWashTemperature,
    MopDryingTime,
    CleanRoute,
}

/// What a selectable capability supports. The route lists are only filled
/// for the clean route.
#[derive(Clone, Debug, Default, PartialEq)]
struct Supported {
    values: Vec<String>,
    mop_only: Vec<String>,
    one_time: Vec<String>,
}

impl From<Vec<String>> for Supported {
    fn from(values: Vec<String>) -> Self {
        Self {
            values,
            ..Self::default()
        }
    }
}

impl Selectable {
    fn capability(self) -> Capability {
        match self {
            Self::CarpetSensorMode => Capability::CarpetSensorModeControl,
            Self::AutoEmptyInterval => Capability::AutoEmptyDockAutoEmptyIntervalControl,
            Self::AutoEmptyDuration => Capability::AutoEmptyDockAutoEmptyDurationControl,
            Self::MopWashTemperature => Capability::MopDockMopWashTemperatureControl,
            Self::MopDryingTime => Capability::MopDockMopDryingTimeControl,
            Self::CleanRoute => Capability::CleanRouteControl,
        }
    }

    fn table(self) -> OptionTable {
        match self {
            Self::CarpetSensorMode => CARPET_SENSOR_MODES,
            Self::AutoEmptyInterval => AUTO_EMPTY_INTERVALS,
            Self::AutoEmptyDuration => AUTO_EMPTY_DURATIONS,
            Self::MopWashTemperature => MOP_WASH_TEMPERATURES,
            Self::MopDryingTime => MOP_DRYING_TIMES,
            Self::CleanRoute => CLEAN_ROUTES,
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::CarpetSensorMode => Icon::Search,
            Self::AutoEmptyInterval => Icon::Trash,
            Self::AutoEmptyDuration | Self::MopDryingTime => Icon::Timer,
            Self::MopWashTemperature => Icon::Water,
            Self::CleanRoute => Icon::Map,
        }
    }

    fn primary_label(self) -> &'static str {
        match self {
            Self::CarpetSensorMode => "Carpet Sensor",
            Self::AutoEmptyInterval => "Dock Auto-Empty",
            Self::AutoEmptyDuration => "Auto-Empty Duration",
            Self::MopWashTemperature => "Mop Wash Temperature",
            Self::MopDryingTime => "Mop Drying Time",
            Self::CleanRoute => "Clean Route",
        }
    }

    fn secondary_label(self, supported: Option<&Supported>) -> String {
        match self {
            Self::CarpetSensorMode => {
                tr("Select what action the robot should take if it detects carpet while mopping.")
            }
            Self::AutoEmptyInterval => {
                tr("Select if and/or how often the dock should auto-empty the robot.")
            }
            Self::AutoEmptyDuration => tr("Configure the duration of the auto-empty cycle."),
            Self::MopWashTemperature => {
                tr("Select if and/or how much the dock should heat the water used to rinse the mop pads.")
            }
            Self::MopDryingTime => {
                mop_drying_time_description(supported.map(|s| s.values.as_slice()))
            }
            Self::CleanRoute => {
                let properties = supported.map(|s| CleanRouteControlProperties {
                    supported_routes: s.values.clone(),
                    mop_only: s.mop_only.clone(),
                    one_time: s.one_time.clone(),
                });
                clean_route_description(properties.as_ref())
            }
        }
    }

    async fn fetch_supported(self) -> Result<Supported, ApiError> {
        Ok(match self {
            Self::CarpetSensorMode => client::fetch_carpet_sensor_mode_properties()
                .await?
                .supported_modes
                .into(),
            Self::AutoEmptyInterval => {
                client::fetch_auto_empty_dock_auto_empty_interval_properties()
                    .await?
                    .supported_intervals
                    .into()
            }
            Self::AutoEmptyDuration => {
                client::fetch_auto_empty_dock_auto_empty_duration_control_properties()
                    .await?
                    .supported_durations
                    .into()
            }
            Self::MopWashTemperature => client::fetch_mop_dock_mop_wash_temperature_properties()
                .await?
                .supported_temperatures
                .into(),
            Self::MopDryingTime => client::fetch_mop_dock_mop_drying_time_control_properties()
                .await?
                .supported_durations
                .into(),
            Self::CleanRoute => {
                let properties = client::fetch_clean_route_control_properties().await?;
                Supported {
                    values: properties.supported_routes,
                    mop_only: properties.mop_only,
                    one_time: properties.one_time,
                }
            }
        })
    }

    async fn fetch_value(self) -> Result<String, ApiError> {
        match self {
            Self::CarpetSensorMode => client::fetch_carpet_sensor_mode().await,
            Self::AutoEmptyInterval => client::fetch_auto_empty_dock_auto_empty_interval().await,
            Self::AutoEmptyDuration => client::fetch_auto_empty_dock_auto_empty_duration().await,
            Self::MopWashTemperature => client::fetch_mop_dock_mop_wash_temperature().await,
            Self::MopDryingTime => client::fetch_mop_dock_mop_drying_time().await,
            Self::CleanRoute => client::fetch_clean_route().await,
        }
    }

    async fn send(self, value: String) -> Result<(), ApiError> {
        match self {
            Self::CarpetSensorMode => {
                client::send_carpet_sensor_mode(&CarpetSensorModePayload { mode: value }).await
            }
            Self::AutoEmptyInterval => {
                client::send_auto_empty_dock_auto_empty_interval(
                    &AutoEmptyDockAutoEmptyIntervalPayload { interval: value },
                )
                .await
            }
            Self::AutoEmptyDuration => {
                client::send_auto_empty_dock_auto_empty_duration(
                    &AutoEmptyDockAutoEmptyDurationPayload { duration: value },
                )
                .await
            }
            Self::MopWashTemperature => {
                client::send_mop_dock_mop_wash_temperature(&MopDockMopWashTemperaturePayload {
                    temperature: value,
                })
                .await
            }
            Self::MopDryingTime => {
                client::send_mop_dock_mop_drying_time(&MopDockMopDryingTimePayload {
                    duration: value,
                })
                .await
            }
            Self::CleanRoute => client::send_clean_route(&CleanRoutePayload { route: value }).await,
        }
    }
}

/// A drop-down for a [`Selectable`] capability.
#[component]
fn SelectItem(setting: Selectable) -> impl IntoView {
    let store = use_store();
    let supported = Query::new(move || setting.fetch_supported());
    let value = Query::new(move || setting.fetch_value());
    let changing = RwSignal::new(false);
    let options = Memo::new(move |_| {
        supported.with(|s| {
            s.map(|s| {
                sorted_options(&s.values, setting.table())
                    .into_iter()
                    .map(|(value, label)| SelectOption::new(value, tr(&label)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
    });
    let secondary = move || supported.with(|s| setting.secondary_label(s));
    view! {
        <SelectListMenuItem
            icon=setting.icon()
            primary_label=tr(setting.primary_label())
            secondary_label=secondary
            options=options
            value=Signal::derive(move || value.data().unwrap_or_default())
            disabled=Signal::derive(move || {
                value.is_fetching() || changing.get() || value.error().is_some()
            })
            loading_options=Signal::derive(move || supported.is_pending() || value.is_pending())
            load_error=Signal::derive(move || supported.is_error())
            on_change=move |new: String| {
                store
                    .run_command(
                        changing,
                        setting.capability().as_str(),
                        setting.send(new),
                        move |()| value.refetch(),
                    );
            }
        />
    }
}

#[component]
fn LocateItem() -> impl IntoView {
    let store = use_store();
    let locating = RwSignal::new(false);
    view! {
        <ButtonListMenuItem
            icon=Icon::Pin
            primary_label=tr("Locate Robot")
            secondary_label=tr("The robot will play a sound to announce its location")
            button_label=tr("Go")
            loading=locating
            action=move |()| {
                store
                    .run_command(
                        locating,
                        Capability::Locate.as_str(),
                        client::send_locate_command(),
                        |()| {},
                    );
            }
        />
    }
}

fn toggle(
    capability: Capability,
    icon: Icon,
    primary_label: &'static str,
    secondary_label: &'static str,
) -> AnyView {
    view! {
        <ToggleItem
            capability=capability
            icon=icon
            primary_label=primary_label
            secondary_label=secondary_label
        />
    }
    .into_any()
}

fn select(setting: Selectable) -> AnyView {
    view! { <SelectItem setting=setting/> }.into_any()
}

fn half_spacer() -> AnyView {
    view! { <SpacerListMenuItem half_height=true/> }.into_any()
}

/// The page.
#[component]
pub fn RobotOptions() -> impl IntoView {
    use Capability as C;
    let store = use_store();
    let has = move |capability| supports(store, capability);

    let mut general = Vec::new();
    if has(C::Locate) {
        general.push(view! { <LocateItem/> }.into_any());
    }
    if has(C::KeyLock) {
        general.push(toggle(
            C::KeyLock,
            Icon::Lock,
            "Lock Keys",
            "Prevents the robot from being operated using its physical buttons.",
        ));
    }

    // Groups of related settings are set apart by half a spacer; a trailing
    // one is dropped.
    let mut behavior = Vec::new();
    let mut behavior_ends_with_spacer = false;
    if has(C::CollisionAvoidantNavigation) {
        behavior.push(toggle(
            C::CollisionAvoidantNavigation,
            Icon::Fit,
            "Collision-avoidant Navigation",
            "Drive a more conservative route to reduce collisions. May cause missed spots.",
        ));
    }
    if has(C::FloorMaterialDirectionAwareNavigationControl) {
        behavior.push(toggle(
            C::FloorMaterialDirectionAwareNavigationControl,
            Icon::Layers,
            "Material-aligned Navigation",
            "Clean along the direction of the configured/detected floor material (if applicable).",
        ));
    }
    if has(C::CleanRouteControl) {
        behavior.push(select(Selectable::CleanRoute));
    }
    if !behavior.is_empty() {
        behavior.push(half_spacer());
        behavior_ends_with_spacer = true;
    }
    if has(C::CarpetModeControl) {
        behavior.push(toggle(
            C::CarpetModeControl,
            Icon::Carpet,
            "Carpet Mode",
            "When enabled, the vacuum will recognize carpets automatically and increase the suction.",
        ));
    }
    if has(C::CarpetSensorModeControl) {
        behavior.push(select(Selectable::CarpetSensorMode));
    }
    if has(C::CarpetModeControl) || has(C::CarpetSensorModeControl) {
        behavior.push(half_spacer());
        behavior_ends_with_spacer = true;
    }
    let mop_items_start = behavior.len();
    if has(C::MopExtensionControl) {
        behavior.push(toggle(
            C::MopExtensionControl,
            Icon::Mode,
            "Mop Extension",
            "Extend the mop outwards to reach closer to walls and furniture.",
        ));
    }
    if has(C::MopTwistControl) {
        let label = if has(C::MopExtensionControl) {
            "With the mop extended, twist the robot to further reach below furniture and other overhangs."
        } else {
            "Twist the robot to mop closer to walls and furniture. Will increase the cleanup duration."
        };
        behavior.push(toggle(C::MopTwistControl, Icon::Sync, "Mop Twist", label));
    }
    if has(C::MopExtensionFurnitureLegHandlingControl) {
        behavior.push(toggle(
            C::MopExtensionFurnitureLegHandlingControl,
            Icon::Attachment,
            "Mop Extension for Furniture Legs",
            "Use the extending mop to mop up close to legs of chairs and tables.",
        ));
    }
    if behavior.len() == mop_items_start && behavior_ends_with_spacer {
        behavior.pop();
    }

    let mut perception = Vec::new();
    if has(C::ObstacleAvoidanceControl) {
        perception.push(toggle(
            C::ObstacleAvoidanceControl,
            Icon::Collision,
            "Obstacle Avoidance",
            "Avoid obstacles using sensors such as lasers or cameras. May suffer from false positives.",
        ));
    }
    if has(C::PetObstacleAvoidanceControl) {
        perception.push(toggle(
            C::PetObstacleAvoidanceControl,
            Icon::Pet,
            "Pet Obstacle Avoidance",
            "Fine-tune obstacle avoidance to avoid obstacles left by pets. Will increase the general false positive rate.",
        ));
    }
    if has(C::ObstacleImages) {
        perception.push(toggle(
            C::ObstacleImages,
            Icon::Camera,
            "Obstacle Images",
            "Take pictures of all encountered obstacles.",
        ));
    }
    if has(C::CameraLightControl) {
        perception.push(toggle(
            C::CameraLightControl,
            Icon::Light,
            "Camera Light",
            "Illuminate the dark to improve the AI image recognition obstacle avoidance.",
        ));
    }

    let mut dock = Vec::new();
    if has(C::AutoEmptyDockAutoEmptyIntervalControl) {
        dock.push(select(Selectable::AutoEmptyInterval));
    }
    if has(C::AutoEmptyDockAutoEmptyDurationControl) {
        dock.push(select(Selectable::AutoEmptyDuration));
    }
    if !dock.is_empty() {
        dock.push(half_spacer());
    }
    if has(C::MopDockMopWashTemperatureControl) {
        dock.push(select(Selectable::MopWashTemperature));
    }
    if has(C::MopDockMopAutoDryingControl) {
        dock.push(toggle(
            C::MopDockMopAutoDryingControl,
            Icon::Wind,
            "Mop Auto-Drying",
            "Automatically dry the mop pads after a cleanup.",
        ));
    }
    if has(C::MopDockMopDryingTimeControl) {
        dock.push(select(Selectable::MopDryingTime));
    }

    let mut misc = Vec::new();
    let system = system_options_label(
        has(C::VoicePackManagement),
        has(C::DoNotDisturb),
        has(C::SpeakerVolumeControl),
        has(C::SpeakerTest),
    );
    if let Some(label) = system {
        misc.push(
            view! {
                <LinkListMenuItem
                    url="/options/robot/system"
                    icon=Icon::Settings
                    primary_label=tr("System Options")
                    secondary_label=label
                />
            }
            .into_any(),
        );
    }
    if has(C::Quirks) {
        misc.push(
            view! {
                <LinkListMenuItem
                    url="/options/robot/quirks"
                    icon=Icon::Star
                    primary_label=tr("Quirks")
                    secondary_label=tr("Configure firmware-specific quirks")
                />
            }
            .into_any(),
        );
    }
    // Custom S20+ (b108gl) pages, always available on this robot.
    misc.push(
        view! {
            <LinkListMenuItem
                url="/options/robot/audio_files"
                icon=Icon::Volume
                primary_label=tr("Audio Files")
                secondary_label=tr("Browse, download and replace the robot's voice prompts")
            />
        }
        .into_any(),
    );
    misc.push(
        view! {
            <LinkListMenuItem
                url="/options/robot/debug_sensors"
                icon=Icon::Code
                primary_label=tr("Debug Sensors")
                secondary_label=tr("Live motor and sensor telemetry")
            />
        }
        .into_any(),
    );

    let groups = [
        (general, "General", Icon::Settings),
        (behavior, "Behavior", Icon::Mode),
        (perception, "Perception", Icon::Eye),
        (dock, "Dock", Icon::Dock),
        (misc, "Misc", Icon::Tune),
    ];
    let mut items = Vec::new();
    for (group, title, icon) in groups {
        if group.is_empty() {
            continue;
        }
        if !items.is_empty() {
            items.push(view! { <SpacerListMenuItem/> }.into_any());
        }
        items.push(view! { <SubHeaderListMenuItem primary_label=tr(title) icon=icon/> }.into_any());
        items.extend(group);
    }

    view! {
        <PaperContainer>
            <ListMenu
                primary_header=tr("Robot Options")
                secondary_header=tr("Tunables and actions provided by the robot's firmware")
            >
                {items}
            </ListMenu>
        </PaperContainer>
    }
}
