//! The manual control page (`robot/ManualControl.tsx`, `manual_control/*`).
//!
//! Joystick, D-pad and keyboard all write one movement vector; a sampler
//! sends it to the robot four times a second while it is not zero. With the
//! high resolution capability the vector goes out as it is, with the classic
//! one it is turned into one of the four step commands.
//!
//! Differences to the original, on purpose: when the tab is hidden while a
//! movement is held, a final zero vector is sent (the original only stops
//! sending); the joystick is not throttled, since only the sampler sends; the
//! easter egg notification goes away by itself.

use super::camera::{camera_view, CameraQueries};
use super::camera_logic::embeds_camera;
use super::manual_control_logic::{
    active_keycaps, dpad_vector, is_zero, joystick_stick_offset, joystick_vector, move_key,
    standard_command, DpadDirection, InputMode, KonamiCode, PressedKeys, Sampler, SamplerStep,
    Vector, SAMPLE_INTERVAL_MS, ZERO,
};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{
    Capability, HighResolutionManualControlInteraction, ManualControlAction,
    ManualControlInteraction, ManualControlProperties, SimpleToggleState,
};
use crate::api::ApiError;
use crate::components::{IconView, PaperContainer, Skeleton};
use crate::i18n::tr;
use crate::icons::Icon;
use leptos::ev;
use leptos::leptos_dom::helpers::IntervalHandle;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;
use wasm_bindgen::JsCast;

/// Which of the two capabilities drives the robot.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    HighResolution,
    Standard,
}

impl Variant {
    fn capability(self) -> Capability {
        match self {
            Variant::HighResolution => Capability::HighResolutionManualControl,
            Variant::Standard => Capability::ManualControl,
        }
    }

    async fn fetch_state(self) -> Result<SimpleToggleState, ApiError> {
        match self {
            Variant::HighResolution => client::fetch_high_resolution_manual_control_state().await,
            Variant::Standard => client::fetch_manual_control_state().await,
        }
    }

    /// Switches manual control on or off and reports the new state.
    async fn toggle(self, enable: bool) -> Result<SimpleToggleState, ApiError> {
        let action = if enable {
            ManualControlAction::Enable
        } else {
            ManualControlAction::Disable
        };
        match self {
            Variant::HighResolution => {
                client::send_high_resolution_manual_control_interaction(
                    &HighResolutionManualControlInteraction {
                        action,
                        vector: None,
                    },
                )
                .await?;
            }
            Variant::Standard => {
                client::send_manual_control_interaction(&ManualControlInteraction {
                    action,
                    movement_command: None,
                })
                .await?;
            }
        }
        self.fetch_state().await
    }
}

/// Sends one movement. Failures are ignored, as in the original: the next
/// sample follows in a moment anyway.
async fn send_movement(
    variant: Variant,
    vector: Vector,
    properties: Query<ManualControlProperties>,
) {
    match variant {
        Variant::HighResolution => {
            let _ = client::send_high_resolution_manual_control_interaction(
                &HighResolutionManualControlInteraction {
                    action: ManualControlAction::Move,
                    vector: Some(vector),
                },
            )
            .await;
        }
        Variant::Standard => {
            let command = properties.with_untracked(|p| {
                p.and_then(|p| standard_command(vector, &p.supported_movement_commands))
            });
            if let Some(command) = command {
                let _ = client::send_manual_control_interaction(&ManualControlInteraction {
                    action: ManualControlAction::Move,
                    movement_command: Some(command),
                })
                .await;
            }
        }
    }
}

/// The movement vector all inputs share (`VirtualController.tsx`).
#[derive(Clone, Copy)]
struct Controller {
    vector: RwSignal<Vector>,
}

impl Controller {
    fn set(&self, vector: Vector) {
        if self.vector.try_get_untracked() != Some(vector) {
            self.vector.try_set(vector);
        }
    }

    fn reset(&self) {
        self.set(ZERO);
    }
}

/// Sends the controller's vector periodically while it is not zero
/// (`MovementSampler.tsx`).
fn start_sampler(
    controller: Controller,
    enabled: Signal<bool>,
    variant: Variant,
    properties: Query<ManualControlProperties>,
) {
    let sampler = StoredValue::new(Sampler::default());
    let interval = StoredValue::new(None::<IntervalHandle>);

    let try_send = move |vector: Vector| {
        let Some(first) = sampler.try_update_value(|s| s.offer(vector)).flatten() else {
            return;
        };
        spawn_local(async move {
            let mut next = Some(first);
            while let Some(vector) = next {
                send_movement(variant, vector, properties).await;
                next = sampler.try_update_value(Sampler::finished).flatten();
            }
        });
    };
    let stop_interval = move || {
        if let Some(handle) = interval.try_update_value(Option::take).flatten() {
            handle.clear();
        }
    };

    Effect::new(move |_| {
        let vector = controller.vector.get();
        match sampler.try_update_value(|s| s.vector_changed(vector)) {
            Some(SamplerStep::Start) => {
                try_send(vector);
                let handle = set_interval_with_handle(
                    move || {
                        if let Some(vector) = controller.vector.try_get_untracked() {
                            try_send(vector);
                        }
                    },
                    Duration::from_millis(SAMPLE_INTERVAL_MS),
                );
                interval.set_value(handle.ok());
            }
            Some(SamplerStep::Stop) => {
                stop_interval();
                try_send(ZERO);
            }
            Some(SamplerStep::Nothing) | None => {}
        }
    });

    // Never keep driving in a tab nobody looks at.
    let visibility = window_event_listener_untyped("visibilitychange", move |_| {
        if document().hidden() {
            stop_interval();
            let was_active = sampler.try_update_value(Sampler::halt).unwrap_or(false);
            controller.reset();
            if was_active {
                try_send(ZERO);
            }
        }
    });

    Effect::new(move |_| {
        if !enabled.get() {
            stop_interval();
            sampler.try_update_value(Sampler::halt);
            controller.reset();
        }
    });

    on_cleanup(move || {
        visibility.remove();
        stop_interval();
    });
}

/// Whether a key event belongs to a form field rather than to the page.
fn typed_into_field(event: &web_sys::KeyboardEvent) -> bool {
    event
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .is_some_and(|e| matches!(e.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT"))
}

#[component]
fn InputModeToggle(mode: RwSignal<InputMode>, controller: Controller) -> impl IntoView {
    view! {
        <div class="button-group input-mode-toggle" role="group" aria-label=tr("Input mode")>
            {InputMode::ALL
                .into_iter()
                .map(|m| {
                    view! {
                        <button
                            class="btn small"
                            class:selected=move || mode.get() == m
                            aria-pressed=move || (mode.get() == m).to_string()
                            on:click=move |_| {
                                if mode.get_untracked() != m {
                                    mode.set(m);
                                    controller.reset();
                                }
                            }
                        >
                            {tr(m.label())}
                        </button>
                    }
                })
                .collect_view()}
        </div>
    }
}

/// A round base with a stick that follows the pointer while it is held.
#[component]
fn Joystick(controller: Controller, enabled: Signal<bool>) -> impl IntoView {
    let base = NodeRef::<leptos::html::Div>::new();
    let dragging = RwSignal::new(false);
    let offset = RwSignal::new((0.0, 0.0));

    let update = move |event: &web_sys::PointerEvent| {
        let Some(base) = base.get_untracked() else {
            return;
        };
        let rect = base.get_bounding_client_rect();
        let radius = rect.width() / 2.0;
        let dx = f64::from(event.client_x()) - (rect.left() + radius);
        let dy = f64::from(event.client_y()) - (rect.top() + rect.height() / 2.0);
        offset.set(joystick_stick_offset(dx, dy, radius));
        controller.set(joystick_vector(dx, dy, radius));
    };
    let release = move || {
        if dragging.get_untracked() {
            dragging.set(false);
            offset.set((0.0, 0.0));
            controller.reset();
        }
    };
    // Switched off while held: let go.
    Effect::new(move |_| {
        if !enabled.get() {
            dragging.set(false);
            offset.set((0.0, 0.0));
        }
    });

    view! {
        <div
            node_ref=base
            class="joystick"
            class:disabled=move || !enabled.get()
            on:pointerdown=move |event| {
                if !enabled.get_untracked() {
                    return;
                }
                event.prevent_default();
                if let Some(base) = base.get_untracked() {
                    let _ = base.set_pointer_capture(event.pointer_id());
                }
                dragging.set(true);
                update(&event);
            }
            on:pointermove=move |event| {
                if dragging.get_untracked() {
                    update(&event);
                }
            }
            on:pointerup=move |_| release()
            on:pointercancel=move |_| release()
            on:lostpointercapture=move |_| release()
        >
            <div
                class="joystick-stick"
                style:transform=move || {
                    let (x, y) = offset.get();
                    format!("translate({x:.1}px, {y:.1}px)")
                }
            ></div>
        </div>
    }
}

#[component]
fn DpadButton(
    direction: DpadDirection,
    icon: Icon,
    label: &'static str,
    controller: Controller,
    enabled: Signal<bool>,
) -> impl IntoView {
    let button = NodeRef::<leptos::html::Button>::new();
    let held = RwSignal::new(false);
    let release = move || {
        if held.get_untracked() {
            held.set(false);
            controller.reset();
        }
    };
    view! {
        <button
            node_ref=button
            class="btn dpad-button"
            class:held=move || held.get()
            title=tr(label)
            aria-label=tr(label)
            disabled=move || !enabled.get()
            on:pointerdown=move |event| {
                if !enabled.get_untracked() {
                    return;
                }
                event.prevent_default();
                if let Some(button) = button.get_untracked() {
                    let _ = button.set_pointer_capture(event.pointer_id());
                }
                held.set(true);
                controller.set(dpad_vector(direction));
            }
            on:pointerup=move |_| release()
            on:pointercancel=move |_| release()
            on:lostpointercapture=move |_| release()
            on:contextmenu=move |event| event.prevent_default()
        >
            <IconView icon=icon/>
        </button>
    }
}

#[component]
fn Dpad(controller: Controller, enabled: Signal<bool>) -> impl IntoView {
    view! {
        <div class="dpad">
            <span></span>
            <DpadButton
                direction=DpadDirection::Forward
                icon=Icon::ArrowUp
                label="Forward"
                controller=controller
                enabled=enabled
            />
            <span></span>
            <DpadButton
                direction=DpadDirection::RotateLeft
                icon=Icon::RotateLeft
                label="Rotate counterclockwise"
                controller=controller
                enabled=enabled
            />
            <span></span>
            <DpadButton
                direction=DpadDirection::RotateRight
                icon=Icon::RotateRight
                label="Rotate clockwise"
                controller=controller
                enabled=enabled
            />
            <span></span>
            <DpadButton
                direction=DpadDirection::Backward
                icon=Icon::ArrowDown
                label="Backward"
                controller=controller
                enabled=enabled
            />
            <span></span>
        </div>
    }
}

/// The W/A/S/D key caps, lit while their key drives the robot.
#[component]
fn KeyboardVisual(controller: Controller, enabled: Signal<bool>) -> impl IntoView {
    let active = Memo::new(move |_| {
        if enabled.get() {
            active_keycaps(controller.vector.get())
        } else {
            [false; 4]
        }
    });
    let keycap = move |index: usize, label: &'static str| {
        view! {
            <span class="keycap" class:active=move || active.get()[index]>
                {label}
            </span>
        }
    };
    view! {
        <div class="keyboard-visual">
            <div class="keyboard-row">{keycap(0, "W")}</div>
            <div class="keyboard-row">{keycap(1, "A")} {keycap(2, "S")} {keycap(3, "D")}</div>
        </div>
    }
}

/// Listens for the movement keys for as long as it is mounted
/// (`KeyboardInput.tsx`).
#[component]
fn KeyboardInput(controller: Controller, high_resolution: bool) -> impl IntoView {
    let pressed = StoredValue::new(PressedKeys::default());
    let apply = move || {
        if let Some(vector) = pressed.try_with_value(|p| p.vector(high_resolution)) {
            controller.set(vector);
        }
    };
    let down = window_event_listener(ev::keydown, move |event| {
        if typed_into_field(&event) {
            return;
        }
        let Some(key) = move_key(&event.key()) else {
            return;
        };
        if pressed.try_update_value(|p| p.press(key)) != Some(true) {
            return;
        }
        event.prevent_default();
        apply();
    });
    let up = window_event_listener(ev::keyup, move |event| {
        if typed_into_field(&event) {
            return;
        }
        let Some(key) = move_key(&event.key()) else {
            return;
        };
        event.prevent_default();
        pressed.try_update_value(|p| p.release(key));
        apply();
    });
    // Key releases are not seen while another window has the focus.
    let blur = window_event_listener(ev::blur, move |_| {
        pressed.try_update_value(PressedKeys::clear);
        controller.reset();
    });
    on_cleanup(move || {
        down.remove();
        up.remove();
        blur.remove();
    });
}

/// The keyboard mode's easter egg (`useKonamiCode.ts`).
#[component]
fn KonamiListener() -> impl IntoView {
    let store = use_store();
    let code = StoredValue::new(KonamiCode::default());
    let listener = window_event_listener(ev::keydown, move |event| {
        if typed_into_field(&event) {
            return;
        }
        if code.try_update_value(|c| c.feed(&event.key())) == Some(true) {
            store.toast(
                tr("I found an easter egg and all I got was this lousy notification."),
                false,
            );
        }
    });
    on_cleanup(move || listener.remove());
}

/// The switch and the inputs of one capability.
#[component]
fn Controls(variant: Variant) -> impl IntoView {
    let store = use_store();
    let state = Query::new(move || variant.fetch_state());
    state.refetch_every(10_000);
    let properties = Query::new_if(
        variant == Variant::Standard,
        client::fetch_manual_control_properties,
    );
    let needs_properties = variant == Variant::Standard;
    let loading =
        Memo::new(move |_| state.is_pending() || (needs_properties && properties.is_pending()));
    let has_error = Memo::new(move |_| {
        state.error().is_some() || (needs_properties && properties.error().is_some())
    });
    let toggling = RwSignal::new(false);
    let enabled =
        Signal::derive(move || !loading.get() && state.with(|s| s.is_some_and(|s| s.enabled)));

    let is_on = move || state.with(|s| s.is_some_and(|s| s.enabled));
    let toggle = move |event: ev::Event| {
        let input = event_target::<web_sys::HtmlInputElement>(&event);
        let enable = input.checked();
        // The switch shows the robot's state, not what was clicked: it only
        // moves once the robot confirmed.
        input.set_checked(state.with_untracked(|s| s.is_some_and(|s| s.enabled)));
        store.run_command(
            toggling,
            variant.capability().as_str(),
            variant.toggle(enable),
            move |new_state| state.set(new_state),
        );
    };

    let high_resolution = variant == Variant::HighResolution;
    let mode = RwSignal::new(if high_resolution {
        InputMode::Joystick
    } else {
        InputMode::Dpad
    });
    let controller = Controller {
        vector: RwSignal::new(ZERO),
    };
    start_sampler(controller, enabled, variant, properties);

    view! {
        <Show when=move || !loading.get() fallback=|| view! { <Skeleton height="12rem"/> }>
            <Show when=move || has_error.get()>
                <p class="error-text">{tr("Error loading manual controls")}</p>
            </Show>
            <div class="manual-control-toggle">
                <label class="labelled-switch">
                    <span class="switch">
                        <input
                            type="checkbox"
                            prop:checked=is_on
                            disabled=move || state.is_pending() || toggling.get()
                            on:change=toggle
                        />
                        <span class="switch-track"></span>
                    </span>
                    <span>{tr("Enable manual control")}</span>
                </label>
            </div>
            <div class="manual-control-inputs">
                <InputModeToggle mode=mode controller=controller/>
                <div
                    class="manual-control-stage"
                    data-velocity=move || format!("{:.2}", controller.vector.get().velocity)
                    data-angle=move || format!("{:.0}", controller.vector.get().angle)
                    data-moving=move || (!is_zero(controller.vector.get())).to_string()
                >
                    {move || match mode.get() {
                        InputMode::Joystick => {
                            view! { <Joystick controller=controller enabled=enabled/> }.into_any()
                        }
                        InputMode::Dpad => {
                            view! { <Dpad controller=controller enabled=enabled/> }.into_any()
                        }
                        InputMode::Keyboard => {
                            view! {
                                <KeyboardVisual controller=controller enabled=enabled/>
                                <KonamiListener/>
                                <Show when=move || enabled.get()>
                                    <KeyboardInput
                                        controller=controller
                                        high_resolution=high_resolution
                                    />
                                </Show>
                            }
                                .into_any()
                        }
                    }}
                </div>
            </div>
        </Show>
    }
}

/// The page: the camera picture, if streaming is switched on, above the
/// controls of the best manual control capability the robot has.
#[component]
pub fn ManualControl() -> impl IntoView {
    let store = use_store();
    let supports = |capability| {
        store
            .capabilities
            .with_untracked(|c| c.is_some_and(|c| c.contains(&capability)))
    };
    let variant = if supports(Capability::HighResolutionManualControl) {
        Some(Variant::HighResolution)
    } else if supports(Capability::ManualControl) {
        Some(Variant::Standard)
    } else {
        None
    };
    let camera = CameraQueries::new();
    let camera_content = Memo::new(move |_| {
        embeds_camera(
            camera.properties.data().as_ref(),
            camera.configuration.data().as_ref(),
        )
        .then(|| camera.content())
        .flatten()
    });

    // Talk-back: call window.talkback.start()/stop() (defined in index.html).
    fn talkback_call(method: &str) {
        use wasm_bindgen::JsCast;
        if let Some(win) = web_sys::window() {
            if let Ok(tb) = js_sys::Reflect::get(&win, &wasm_bindgen::JsValue::from_str("talkback")) {
                if let Ok(f) = js_sys::Reflect::get(&tb, &wasm_bindgen::JsValue::from_str(method)) {
                    if let Ok(f) = f.dyn_into::<js_sys::Function>() {
                        let _ = f.call0(&tb);
                    }
                }
            }
        }
    }

    // The S20+ exposes its two grayscale cameras as an MJPEG stream, which an
    // <img> renders natively (no MPEG decoder needed, unlike duststreaming).
    let cam = RwSignal::new(1u8);
    let recording = RwSignal::new(false);
    let cam_src = move || {
        crate::api::http::url(&format!("/robot/camera/stream?cam={}", cam.get()))
    };
    let cam_ratio = move || if cam.get() == 0 { "680 / 380" } else { "800 / 480" };

    view! {
        <PaperContainer>
            <div class="manual-control">
                <div class="camera-frame embedded" style:aspect-ratio=cam_ratio>
                    <img src=cam_src alt=tr("camera") style="width:100%;height:100%;object-fit:contain"/>
                </div>
                <div class="button-group" role="group" aria-label=tr("Camera and talk-back")>
                    <button class="btn small" class:active=move || cam.get() == 1 on:click=move |_| cam.set(1)>{tr("Side")}</button>
                    <button class="btn small" class:active=move || cam.get() == 0 on:click=move |_| cam.set(0)>{tr("Front")}</button>
                    <button
                        class="btn small"
                        class:active=move || recording.get()
                        on:click=move |_| {
                            if recording.get() {
                                talkback_call("stop");
                                recording.set(false);
                            } else {
                                talkback_call("start");
                                recording.set(true);
                            }
                        }
                    >
                        {move || if recording.get() { tr("\u{23F9} Stop & send") } else { tr("\u{1F3A4} Talk") }}
                    </button>
                </div>
                <canvas
                    id="talkback-wave"
                    class="talkback-wave"
                    class:recording=move || recording.get()
                ></canvas>
                {move || {
                    camera_content
                        .get()
                        .map(|(content, properties)| {
                            let ratio = format!("{} / {}", properties.width, properties.height);
                            view! {
                                <div class="camera-frame embedded" style:aspect-ratio=ratio>
                                    {camera_view(content, properties)}
                                </div>
                            }
                        })
                }}
                {match variant {
                    Some(variant) => view! { <Controls variant=variant/> }.into_any(),
                    None => {
                        view! {
                            <p class="error-text">{tr("This robot does not support manual control.")}</p>
                        }
                            .into_any()
                    }
                }}
            </div>
        </PaperContainer>
    }
}
