//! The live map: canvas, pan/zoom handling and the map actions (segment
//! cleaning, zone cleaning, go to). Ports `LiveMapPage`, `LiveMap`, `BaseMap`
//! and `actions/live_map_actions` of the original.
//!
//! [`MapView`] owns everything that is not reactive (canvas, view transform,
//! rasterised layers). What the surrounding UI needs to know about (mode,
//! selection, zones, go-to target) is mirrored into signals in [`MapUi`].

use super::gestures::{GestureEvent, GestureTracker};
use super::layers::{process_layers, Bounds, Rasterised};
use super::render::{current_hidpi, draw, Icons, Scene};
use super::structures::{
    build_structures, path_lines, pixels_to_cm, retain_existing_segments, toggle_segment,
    MapStructure, Point,
};
use super::transform::{clamp_zoom_factor, wheel_zoom_factor, ViewTransform};
use super::zones::{can_start_map_action, next_iteration_count, LiveMapMode, Zone, ZoneTap};
use crate::api::client;
use crate::api::store::{use_store, Query};
use crate::api::types::{
    Capability, MapSegmentationActionRequestParameters, ZoneActionRequestParameters,
};
use crate::app::use_theme;
use crate::components::{IconView, Spinner};
use crate::home::integration_help::{
    go_to_payload, segment_payload, zone_payload, IntegrationHelp,
};
use crate::home::logic::robot_status;
use crate::home::map_extras::{
    IntegrationHelpDialog, LiveMapModeSwitcher, LongPressButton, ObstacleDialog,
};
use crate::home::obstacles::{obstacle_tap_padding, tapped_obstacle, TappedObstacle};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::util::browser::{local_storage_get, local_storage_set, now_ms, Listener};
use leptos::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use valetudo_types::map::{entity_type, ValetudoMap};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData};

const MODE_STORAGE_KEY: &str = "live-map-mode";
/// Map updates are held back this long after the last wheel event.
const SCROLL_SETTLE_MS: f64 = 250.0;

/// The reactive side of the map, shared with the action buttons.
#[derive(Clone, Copy)]
struct MapUi {
    mode: RwSignal<LiveMapMode>,
    selected_segments: RwSignal<Vec<String>>,
    zones: RwSignal<Vec<Zone>>,
    go_to_target: RwSignal<Option<Point>>,
    /// The obstacle whose dialog is open.
    obstacle: RwSignal<Option<TappedObstacle>>,
    /// How long the last full update (rasterising + structures) took, in ms.
    last_update_ms: RwSignal<f64>,
}

struct MapView {
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    /// Off-screen canvas holding the rasterised layers.
    layer_canvas: HtmlCanvasElement,
    layer_ctx: CanvasRenderingContext2d,
    /// Pixel data is dropped after upload; the segment lookup stays.
    raster: Rasterised,
    icons: Icons,
    view: ViewTransform,
    fitted: bool,
    map: Option<Arc<ValetudoMap>>,
    structures: Vec<MapStructure>,
    paths: Vec<Vec<Point>>,
    predicted_paths: Vec<Vec<Point>>,
    dark: bool,
    gestures: GestureTracker,
    drag_anchor: Option<Point>,
    last_pointer: Point,
    last_pinch_scale: f64,
    last_scroll_ms: f64,
    /// A map update arrived while the user was interacting.
    pending_update: bool,
    frame_requested: bool,
    ui: MapUi,
}

type Shared = Rc<RefCell<MapView>>;

/// A resize observer together with the callback it keeps calling.
type SizeObserver = (web_sys::ResizeObserver, Closure<dyn FnMut()>);

fn context_2d(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    canvas.get_context("2d").ok()??.dyn_into().ok()
}

impl MapView {
    fn new(canvas: HtmlCanvasElement, ui: MapUi, dark: bool) -> Option<Self> {
        let layer_canvas: HtmlCanvasElement =
            document().create_element("canvas").ok()?.dyn_into().ok()?;
        Some(Self {
            ctx: context_2d(&canvas)?,
            layer_ctx: context_2d(&layer_canvas)?,
            canvas,
            layer_canvas,
            raster: Rasterised::default(),
            icons: Icons::load(),
            view: ViewTransform::default(),
            fitted: false,
            map: None,
            structures: Vec::new(),
            paths: Vec::new(),
            predicted_paths: Vec::new(),
            dark,
            gestures: GestureTracker::default(),
            drag_anchor: None,
            last_pointer: (0.0, 0.0),
            last_pinch_scale: 1.0,
            last_scroll_ms: 0.0,
            pending_update: false,
            frame_requested: false,
            ui,
        })
    }

    fn hi(&self, value: f64) -> f64 {
        current_hidpi().px(value)
    }

    fn pixel_size(&self) -> i64 {
        self.map.as_ref().map_or(5, |m| m.pixel_size)
    }

    /// Matches the canvas resolution to its size on screen. Returns false
    /// while the canvas is not laid out (e.g. hidden behind the controls).
    fn resize(&mut self) -> bool {
        let (w, h) = (self.canvas.client_width(), self.canvas.client_height());
        if w == 0 || h == 0 {
            return false;
        }
        let (w, h) = (self.hi(f64::from(w)) as u32, self.hi(f64::from(h)) as u32);
        if self.canvas.width() != w || self.canvas.height() != h {
            self.canvas.set_width(w);
            self.canvas.set_height(h);
        }
        if !self.fitted {
            self.fit();
        }
        true
    }

    /// Centres the whole map in the canvas.
    fn fit(&mut self) {
        let Some(bounds) = self.map.as_ref().and_then(|m| Bounds::of(&m.layers)) else {
            return;
        };
        self.view = ViewTransform::fit(
            f64::from(self.canvas.width()),
            f64::from(self.canvas.height()),
            (
                bounds.min_x as f64,
                bounds.min_y as f64,
                bounds.max_x as f64,
                bounds.max_y as f64,
            ),
        );
        self.fitted = true;
    }

    fn is_interacting(&self) -> bool {
        self.gestures.is_active() || now_ms() - self.last_scroll_ms < SCROLL_SETTLE_MS
    }

    /// Rasterises the layers with the current selection into the layer canvas.
    fn rasterise(&mut self) {
        let Some(map) = self.map.clone() else {
            return;
        };
        let selected = self.ui.selected_segments.get_untracked();
        let mut raster = process_layers(&map.layers, map.pixel_size, self.dark, &selected);
        let (w, h) = (raster.width.max(1) as u32, raster.height.max(1) as u32);
        if self.layer_canvas.width() != w || self.layer_canvas.height() != h {
            self.layer_canvas.set_width(w);
            self.layer_canvas.set_height(h);
        } else {
            self.layer_ctx
                .clear_rect(0.0, 0.0, f64::from(w), f64::from(h));
        }
        if raster.width > 0 && raster.height > 0 {
            if let Ok(image) = ImageData::new_with_u8_clamped_array_and_sh(
                Clamped(&raster.pixels),
                raster.width as u32,
                raster.height as u32,
            ) {
                let _ = self.layer_ctx.put_image_data(&image, 0.0, 0.0);
            }
        }
        raster.pixels = Vec::new();
        self.raster = raster;
    }

    fn rebuild_structures(&mut self) {
        let Some(map) = self.map.clone() else {
            return;
        };
        let selected = self.ui.selected_segments.get_untracked();
        self.structures = build_structures(&map, &selected, true);
    }

    /// Brings everything derived from the map data up to date.
    fn update_drawables(&mut self) {
        let Some(map) = self.map.clone() else {
            return;
        };
        let started = now_ms();
        let mut selected = self.ui.selected_segments.get_untracked();
        let before = selected.len();
        retain_existing_segments(&mut selected, &map);
        if selected.len() != before {
            self.ui.selected_segments.set(selected);
        }
        self.rasterise();
        self.rebuild_structures();
        self.paths = path_lines(&map, entity_type::PATH);
        self.predicted_paths = path_lines(&map, entity_type::PREDICTED_PATH);
        self.pending_update = false;
        if !self.fitted && self.canvas.width() > 0 {
            self.resize();
        }
        self.ui.last_update_ms.set(now_ms() - started);
    }

    fn draw_now(&mut self) {
        self.frame_requested = false;
        let scene = Scene {
            layers: (self.raster.width > 0).then_some((
                &self.layer_canvas,
                self.raster.left as f64,
                self.raster.top as f64,
            )),
            paths: &self.paths,
            predicted_paths: &self.predicted_paths,
            structures: &self.structures,
            zones: &self.ui.zones.get_untracked(),
            go_to_target: self.ui.go_to_target.get_untracked(),
            ..Scene::new(self.view, current_hidpi(), self.dark, self.pixel_size())
        };
        draw(
            &self.ctx,
            f64::from(self.canvas.width()),
            f64::from(self.canvas.height()),
            &scene,
            &self.icons,
        );
    }

    /// Client coordinates to canvas (device) pixels.
    fn to_canvas(&self, client_x: f64, client_y: f64) -> Point {
        let rect = self.canvas.get_bounding_client_rect();
        (
            self.hi(client_x - rect.left()),
            self.hi(client_y - rect.top()),
        )
    }

    fn handle_padding(&self, img: &web_sys::HtmlImageElement) -> f64 {
        Scene::new(self.view, current_hidpi(), self.dark, self.pixel_size()).handle_padding(img)
    }

    /// Changes the segment selection and everything that shows it.
    fn set_selection(&mut self, selected: Vec<String>) {
        self.ui.selected_segments.set(selected);
        self.rebuild_structures();
        self.rasterise();
    }

    fn tap(&mut self, x: f64, y: f64) {
        let point = self.to_canvas(x, y);
        let view = self.view;

        // Zones get the first say.
        let padding = self.handle_padding(&self.icons.delete_zone);
        let mut zones = self.ui.zones.get_untracked();
        let mut changed = false;
        let mut handled = false;
        let mut index = 0;
        while index < zones.len() {
            match zones[index].tap(point, &view, padding) {
                ZoneTap::Delete => {
                    zones.remove(index);
                    changed = true;
                    handled = true;
                    break;
                }
                ZoneTap::Handled => {
                    changed = true;
                    handled = true;
                    break;
                }
                ZoneTap::Ignored { redraw } => changed |= redraw,
            }
            index += 1;
        }
        if changed {
            self.ui.zones.set(zones);
        }
        if handled {
            return;
        }

        // Then the obstacles: tapping one shows what the robot saw.
        let padding = obstacle_tap_padding(
            view.scale,
            current_hidpi(),
            f64::from(self.icons.obstacle.width()),
        );
        if let Some(obstacle) =
            padding.and_then(|padding| tapped_obstacle(&self.structures, &view, point, padding))
        {
            self.ui.obstacle.set(Some(obstacle));
            return;
        }

        let (map_x, map_y) = view.to_map(point.0, point.1);
        match self.ui.mode.get_untracked() {
            LiveMapMode::Segments => {
                if let Some(id) = self.raster.intersecting_segment(map_x, map_y) {
                    let id = id.to_owned();
                    let mut selected = self.ui.selected_segments.get_untracked();
                    toggle_segment(&mut selected, &id);
                    self.set_selection(selected);
                }
            }
            LiveMapMode::GoTo => {
                if self.ui.zones.with_untracked(Vec::is_empty) {
                    self.ui.go_to_target.set(Some((map_x, map_y)));
                }
            }
            LiveMapMode::Zones | LiveMapMode::None => {}
        }
    }

    fn pan_start(&mut self, x: f64, y: f64) {
        self.last_pointer = self.to_canvas(x, y);
        self.drag_anchor = Some(self.view.to_map(self.last_pointer.0, self.last_pointer.1));
    }

    fn pan_move(&mut self, x: f64, y: f64) {
        let current = self.to_canvas(x, y);
        let last = std::mem::replace(&mut self.last_pointer, current);
        let Some(anchor) = self.drag_anchor else {
            return;
        };
        // An active zone under the pointer is moved or resized instead.
        let padding = self.handle_padding(&self.icons.scale_zone);
        let (view, pixel_size) = (self.view, self.pixel_size());
        let mut zones = self.ui.zones.get_untracked();
        let before = zones.clone();
        let used = zones
            .iter_mut()
            .any(|z| z.translate(last, current, &view, pixel_size, padding));
        if zones != before {
            self.ui.zones.set(zones);
        }
        if !used {
            self.view.drag_to(anchor, current);
        }
    }

    fn gesture_end(&mut self) {
        self.drag_anchor = None;
        let mut zones = self.ui.zones.get_untracked();
        let before = zones.clone();
        zones.iter_mut().for_each(Zone::post_process);
        if zones != before {
            self.ui.zones.set(zones);
        }
    }

    fn pinch_start(&mut self, x: f64, y: f64) {
        self.last_pinch_scale = 1.0;
        self.pan_start(x, y);
    }

    fn pinch_move(&mut self, x: f64, y: f64, scale: f64) {
        let center = self.to_canvas(x, y);
        let factor = clamp_zoom_factor(
            self.view.scale,
            scale / self.last_pinch_scale,
            current_hidpi().zoom_ratio(),
        );
        self.last_pinch_scale = scale;
        let (map_x, map_y) = self.view.to_map(center.0, center.1);
        self.view.scale_around(factor, map_x, map_y);
        self.last_pointer = center;
        if let Some(anchor) = self.drag_anchor {
            self.view.drag_to(anchor, center);
        }
    }

    fn wheel(&mut self, delta_y: f64, offset_x: f64, offset_y: f64) {
        self.last_scroll_ms = now_ms();
        let factor = clamp_zoom_factor(
            self.view.scale,
            wheel_zoom_factor(delta_y),
            current_hidpi().zoom_ratio(),
        );
        let (x, y) = self.view.to_map(self.hi(offset_x), self.hi(offset_y));
        self.view.scale_around(factor, x, y);
    }

    fn apply(&mut self, event: GestureEvent) {
        match event {
            GestureEvent::Tap { x, y, .. } => self.tap(x, y),
            GestureEvent::PanStart { x, y } => self.pan_start(x, y),
            GestureEvent::PanMove { x, y } => self.pan_move(x, y),
            GestureEvent::PinchStart { x, y } => self.pinch_start(x, y),
            GestureEvent::PinchMove { x, y, scale } => self.pinch_move(x, y, scale),
            GestureEvent::PanEnd | GestureEvent::PinchEnd => self.gesture_end(),
        }
    }
}

/// Draws on the next animation frame; several requests share one frame.
fn request_draw(shared: &Shared) {
    {
        let mut view = shared.borrow_mut();
        if view.frame_requested {
            return;
        }
        view.frame_requested = true;
    }
    let weak = Rc::downgrade(shared);
    request_animation_frame(move || {
        if let Some(shared) = weak.upgrade() {
            shared.borrow_mut().draw_now();
        }
    });
}

/// Applies a map update that was held back during an interaction or while
/// the tab was hidden.
fn flush_pending(shared: &Shared) {
    let mut view = shared.borrow_mut();
    if view.pending_update && !view.is_interacting() && !document().hidden() {
        view.update_drawables();
        drop(view);
        request_draw(shared);
    }
}

fn pointer_listeners(shared: &Shared, canvas: &HtmlCanvasElement) -> Vec<Listener> {
    let pointer =
        |name: &'static str,
         handler: fn(&mut MapView, &web_sys::PointerEvent) -> Vec<GestureEvent>| {
            let shared = shared.clone();
            let target = canvas.clone();
            Listener::new(canvas, name, move |event| {
                let Some(event) = event.dyn_ref::<web_sys::PointerEvent>() else {
                    return;
                };
                event.prevent_default();
                if name == "pointerdown" {
                    // Keep receiving this pointer's events when it leaves the canvas.
                    let _ = target.set_pointer_capture(event.pointer_id());
                }
                let ended = {
                    let mut view = shared.borrow_mut();
                    let events = handler(&mut view, event);
                    let ended = events
                        .iter()
                        .any(|e| matches!(e, GestureEvent::PanEnd | GestureEvent::PinchEnd));
                    for e in events {
                        view.apply(e);
                    }
                    ended
                };
                if ended {
                    flush_pending(&shared);
                }
                request_draw(&shared);
            })
        };
    fn xy(e: &web_sys::PointerEvent) -> (f64, f64) {
        (f64::from(e.client_x()), f64::from(e.client_y()))
    }

    let wheel = {
        let shared = shared.clone();
        Listener::new(canvas, "wheel", move |event| {
            let Some(event) = event.dyn_ref::<web_sys::WheelEvent>() else {
                return;
            };
            event.prevent_default();
            shared.borrow_mut().wheel(
                event.delta_y(),
                f64::from(event.offset_x()),
                f64::from(event.offset_y()),
            );
            request_draw(&shared);
            let shared = shared.clone();
            set_timeout(
                move || flush_pending(&shared),
                std::time::Duration::from_millis(SCROLL_SETTLE_MS as u64 + 10),
            );
        })
    };

    vec![
        pointer("pointerdown", |v, e| {
            // Only the primary mouse button drags.
            if e.pointer_type() == "mouse" && e.button() != 0 {
                return vec![];
            }
            let (x, y) = xy(e);
            v.gestures
                .pointer_down(e.pointer_id(), x, y, e.time_stamp())
        }),
        pointer("pointermove", |v, e| {
            let (x, y) = xy(e);
            v.gestures.pointer_move(e.pointer_id(), x, y)
        }),
        pointer("pointerup", |v, e| {
            v.gestures.pointer_up(e.pointer_id(), e.time_stamp())
        }),
        pointer("pointercancel", |v, e| {
            // A cancelled pointer must not count as a tap.
            let _ = e;
            v.gestures.reset()
        }),
        wheel,
    ]
}

/// The map with its mode switcher and action buttons.
#[component]
fn LiveMap(map: Signal<Option<Arc<ValetudoMap>>>) -> impl IntoView {
    let store = use_store();
    let theme = use_theme();

    let mut supported_modes = Vec::new();
    for (capability, mode) in [
        (Capability::MapSegmentation, LiveMapMode::Segments),
        (Capability::ZoneCleaning, LiveMapMode::Zones),
        (Capability::GoToLocation, LiveMapMode::GoTo),
    ] {
        if store
            .capabilities
            .with_untracked(|c| c.is_some_and(|c| c.contains(&capability)))
        {
            supported_modes.push(mode);
        }
    }
    let ui = MapUi {
        mode: RwSignal::new(LiveMapMode::initial(
            &supported_modes,
            local_storage_get(MODE_STORAGE_KEY).as_deref(),
        )),
        selected_segments: RwSignal::new(Vec::new()),
        zones: RwSignal::new(Vec::new()),
        go_to_target: RwSignal::new(None),
        obstacle: RwSignal::new(None),
        last_update_ms: RwSignal::new(0.0),
    };
    // Loaded up front, so that the size of the obstacle pictures is known by
    // the time an obstacle is tapped.
    let obstacle_image_properties = store
        .capabilities
        .with_untracked(|c| c.is_some_and(|c| c.contains(&Capability::ObstacleImages)))
        .then(|| Query::new(client::fetch_obstacle_images_properties));

    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let shared: StoredValue<Option<Shared>, LocalStorage> = StoredValue::new_local(None);
    let listeners: StoredValue<Vec<Listener>, LocalStorage> = StoredValue::new_local(Vec::new());
    let observer: StoredValue<Option<SizeObserver>, LocalStorage> = StoredValue::new_local(None);
    let with_view = move |f: &dyn Fn(&Shared)| {
        if let Some(Some(view)) = shared.try_get_value() {
            f(&view);
        }
    };

    // Set up the canvas once it exists.
    Effect::new(move |_| {
        let Some(canvas) = canvas_ref.get() else {
            return;
        };
        if shared.with_value(Option::is_some) {
            return;
        }
        let Some(view) = MapView::new(canvas.clone(), ui, theme.dark.get_untracked()) else {
            return;
        };
        let view: Shared = Rc::new(RefCell::new(view));
        let mut handles = pointer_listeners(&view, &canvas);

        // Icons decode asynchronously; draw again once they are there.
        for img in view.borrow().icons.all() {
            let weak = Rc::downgrade(&view);
            handles.push(Listener::new(img, "load", move |_| {
                if let Some(view) = weak.upgrade() {
                    request_draw(&view);
                }
            }));
        }

        // Follow size changes of the canvas (window resize, controls sheet).
        let weak = Rc::downgrade(&view);
        let on_resize = Closure::<dyn FnMut()>::new(move || {
            if let Some(view) = weak.upgrade() {
                if view.borrow_mut().resize() {
                    request_draw(&view);
                }
            }
        });
        if let Ok(resize_observer) =
            web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref())
        {
            resize_observer.observe(&canvas);
            observer.set_value(Some((resize_observer, on_resize)));
        }

        {
            let mut v = view.borrow_mut();
            v.resize();
            // The map may have arrived before the canvas.
            if let Some(map) = map.get_untracked() {
                v.map = Some(map);
                v.resize();
                v.update_drawables();
            }
        }
        // Updates held back while the tab was hidden.
        let weak = Rc::downgrade(&view);
        handles.push(Listener::new(&document(), "visibilitychange", move |_| {
            if let Some(view) = weak.upgrade() {
                flush_pending(&view);
            }
        }));

        request_draw(&view);
        listeners.set_value(handles);
        shared.set_value(Some(view));
    });
    on_cleanup(move || {
        observer.try_update_value(|o| {
            if let Some((resize_observer, _)) = o.take() {
                resize_observer.disconnect();
            }
        });
        listeners.try_set_value(Vec::new());
        shared.try_set_value(None);
    });

    // New map data.
    Effect::new(move |_| {
        let Some(map) = map.get() else {
            return;
        };
        with_view(&|view| {
            let mut v = view.borrow_mut();
            v.map = Some(map.clone());
            // Nobody sees updates of a hidden tab; they are applied when it
            // is shown again.
            if v.is_interacting() || document().hidden() {
                v.pending_update = true;
            } else {
                v.resize();
                v.update_drawables();
            }
            drop(v);
            request_draw(view);
        });
    });

    // Theme changes repaint the layers.
    Effect::new(move |_| {
        let dark = theme.dark.get();
        with_view(&|view| {
            let mut v = view.borrow_mut();
            if v.dark != dark {
                v.dark = dark;
                v.rasterise();
                drop(v);
                request_draw(view);
            }
        });
    });

    // Zones and the go-to target are changed from the buttons as well.
    Effect::new(move |_| {
        ui.zones.track();
        ui.go_to_target.track();
        with_view(&|view| request_draw(view));
    });

    // Tell the rest of the app that there is an unfinished map action.
    Effect::new(move |_| {
        let pending = !ui.selected_segments.with(Vec::is_empty)
            || !ui.zones.with(Vec::is_empty)
            || ui.go_to_target.with(Option::is_some);
        store.has_pending_map_action.set(pending);
    });
    on_cleanup(move || {
        store.has_pending_map_action.try_set(false);
    });

    let clear_selection = move || {
        with_view(&|view| {
            view.borrow_mut().set_selection(Vec::new());
            request_draw(view);
        });
    };
    let set_mode = move |mode: LiveMapMode| {
        clear_selection();
        ui.zones.set(Vec::new());
        ui.go_to_target.set(None);
        ui.mode.set(mode);
        local_storage_set(MODE_STORAGE_KEY, mode.as_str());
    };
    let fit = move |_| {
        with_view(&|view| {
            view.borrow_mut().fit();
            request_draw(view);
        });
    };
    let add_zone = move || {
        with_view(&|view| {
            let v = view.borrow();
            let center = v.view.to_map(
                f64::from(v.canvas.width()) / 2.0,
                f64::from(v.canvas.height()) / 2.0,
            );
            drop(v);
            ui.zones.update(|zones| {
                zones.iter_mut().for_each(|z| z.active = false);
                zones.push(Zone::around(center));
            });
        });
    };
    let pixel_size = move || map.with(|m| m.as_ref().map_or(5, |m| m.pixel_size));

    let modes = supported_modes.clone();
    view! {
        <div class="map-container">
            <canvas
                node_ref=canvas_ref
                class="map-canvas"
                data-update-ms=move || format!("{:.1}", ui.last_update_ms.get())
            ></canvas>
            <div class="map-tools">
                {(!modes.is_empty())
                    .then(|| {
                        view! {
                            <LiveMapModeSwitcher
                                supported_modes=modes
                                current_mode=ui.mode
                                set_mode=Callback::new(set_mode)
                            />
                        }
                    })}
                <button class="fab small" title=tr("Fit map to view") on:click=fit>
                    <IconView icon=Icon::Fit/>
                </button>
            </div>
            <ObstacleDialog obstacle=ui.obstacle image_properties=obstacle_image_properties/>
            <div class="map-actions">
                {move || match ui.mode.get() {
                    LiveMapMode::Segments => {
                        view! { <SegmentActions ui=ui on_clear=clear_selection/> }.into_any()
                    }
                    LiveMapMode::Zones => {
                        view! { <ZoneActions ui=ui pixel_size=pixel_size on_add=add_zone/> }
                            .into_any()
                    }
                    LiveMapMode::GoTo => {
                        view! { <GoToActions ui=ui pixel_size=pixel_size/> }.into_any()
                    }
                    LiveMapMode::None => ().into_any(),
                }}
            </div>
        </div>
    }
}

/// Whether the robot is in a state in which a map action can be started.
fn use_can_start() -> Signal<bool> {
    let store = use_store();
    Signal::derive(move || {
        store
            .attributes
            .with(|a| can_start_map_action(a.and_then(|a| robot_status(a)).map(|(value, _)| value)))
    })
}

#[component]
fn IterationButton(count: RwSignal<u32>, max: Signal<u32>) -> impl IntoView {
    view! {
        <Show when=move || { max.get() > 1 }>
            <button
                class="btn map-action"
                title=tr("Iteration Count")
                on:click=move |_| count.update(|c| *c = next_iteration_count(*c, max.get_untracked()))
            >
                <IconView icon=Icon::Repeat/>
                {move || format!("{}x", count.get())}
            </button>
        </Show>
    }
}

#[component]
fn SegmentActions(ui: MapUi, on_clear: impl Fn() + Copy + Send + Sync + 'static) -> impl IntoView {
    let store = use_store();
    let properties = Query::new(client::fetch_map_segmentation_properties);
    let can_start = use_can_start();
    let executing = RwSignal::new(false);
    let iterations = RwSignal::new(1u32);
    let count = move || ui.selected_segments.with(Vec::len);
    let max_iterations =
        Signal::derive(move || properties.with(|p| p.map_or(1, |p| p.iteration_count.max)));

    let clean = move |()| {
        let segment_ids = ui.selected_segments.get_untracked();
        if segment_ids.is_empty() || !can_start.get_untracked() {
            return;
        }
        let parameters = MapSegmentationActionRequestParameters {
            segment_ids,
            iterations: Some(iterations.get_untracked()),
            custom_order: properties.with_untracked(|p| p.map(|p| p.custom_order_support)),
        };
        store.run_command(
            executing,
            Capability::MapSegmentation.as_str(),
            async move { client::send_clean_segments_command(&parameters).await },
            move |()| on_clear(),
        );
    };
    // A long press shows how to trigger the same from other applications.
    let help_open = RwSignal::new(false);
    let help_payload = RwSignal::new(String::new());
    let show_help = move |()| {
        help_payload.set(segment_payload(
            &ui.selected_segments.get_untracked(),
            iterations.get_untracked(),
            properties.with_untracked(|p| p.is_some_and(|p| p.custom_order_support)),
        ));
        help_open.set(true);
    };

    view! {
        <LongPressButton
            class="btn map-action primary"
            disabled=Signal::derive(move || count() == 0 || executing.get() || !can_start.get())
            busy=executing
            on_click=Callback::new(clean)
            on_long_press=Callback::new(show_help)
        >
            {move || format!("Clean {} segments", count())}
        </LongPressButton>
        <IntegrationHelpDialog open=help_open help=IntegrationHelp::Segments payload=help_payload/>
        <IterationButton count=iterations max=max_iterations/>
        <Show when=move || { count() > 0 }>
            <button class="btn map-action" on:click=move |_| on_clear()>
                <IconView icon=Icon::Close/>
                {tr("Clear")}
            </button>
            <Show when=move || !can_start.get()>
                <span class="map-hint">{tr("Cannot start segment cleaning while the robot is busy")}</span>
            </Show>
        </Show>
    }
}

#[component]
fn ZoneActions(
    ui: MapUi,
    pixel_size: impl Fn() -> i64 + Copy + Send + Sync + 'static,
    on_add: impl Fn() + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let store = use_store();
    let properties = Query::new(client::fetch_zone_properties);
    let can_start = use_can_start();
    let executing = RwSignal::new(false);
    let iterations = RwSignal::new(1u32);
    let count = move || ui.zones.with(Vec::len);
    let max_iterations =
        Signal::derive(move || properties.with(|p| p.map_or(1, |p| p.iteration_count.max)));
    let max_zones = move || properties.with(|p| p.map(|p| p.zone_count.max));

    let clean = move |()| {
        let zones = ui.zones.get_untracked();
        if zones.is_empty() || !can_start.get_untracked() {
            return;
        }
        let size = pixel_size();
        let parameters = ZoneActionRequestParameters {
            zones: zones
                .iter()
                .map(|z| crate::api::types::Zone {
                    points: z.to_api(size),
                })
                .collect(),
            iterations: Some(iterations.get_untracked()),
        };
        store.run_command(
            executing,
            Capability::ZoneCleaning.as_str(),
            async move { client::send_clean_zones_command(&parameters).await },
            move |()| ui.zones.set(Vec::new()),
        );
    };
    // A long press shows how to trigger the same from other applications.
    let help_open = RwSignal::new(false);
    let help_payload = RwSignal::new(String::new());
    let show_help = move |()| {
        let size = pixel_size();
        let zones: Vec<_> = ui
            .zones
            .with_untracked(|zones| zones.iter().map(|z| z.to_api(size)).collect());
        help_payload.set(zone_payload(&zones, iterations.get_untracked()));
        help_open.set(true);
    };

    view! {
        <LongPressButton
            class="btn map-action primary"
            disabled=Signal::derive(move || count() == 0 || executing.get() || !can_start.get())
            busy=executing
            on_click=Callback::new(clean)
            on_long_press=Callback::new(show_help)
        >
            {move || format!("Clean {} zones", count())}
        </LongPressButton>
        <IntegrationHelpDialog open=help_open help=IntegrationHelp::Zones payload=help_payload/>
        <IterationButton count=iterations max=max_iterations/>
        <Show when=move || max_zones().is_some()>
            <button
                class="btn map-action"
                disabled=move || executing.get() || max_zones().is_some_and(|max| count() as u32 >= max)
                on:click=move |_| on_add()
            >
                <IconView icon=Icon::Plus/>
                {move || format!("Add ({}/{})", count(), max_zones().unwrap_or(0))}
            </button>
        </Show>
        <Show when=move || { count() > 0 }>
            <button
                class="btn map-action"
                disabled=move || executing.get()
                on:click=move |_| ui.zones.set(Vec::new())
            >
                <IconView icon=Icon::Close/>
                {tr("Clear")}
            </button>
            <Show when=move || !can_start.get()>
                <span class="map-hint">{tr("Cannot start zone cleaning while the robot is busy")}</span>
            </Show>
        </Show>
    }
}

#[component]
fn GoToActions(
    ui: MapUi,
    pixel_size: impl Fn() -> i64 + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let store = use_store();
    let can_start = use_can_start();
    let executing = RwSignal::new(false);
    let has_target = move || ui.go_to_target.with(Option::is_some);

    let go = move |()| {
        let Some((x, y)) = ui.go_to_target.get_untracked() else {
            return;
        };
        if !can_start.get_untracked() {
            return;
        }
        let (x, y) = pixels_to_cm(x, y, pixel_size());
        store.run_command(
            executing,
            Capability::GoToLocation.as_str(),
            client::send_go_to_command(crate::api::types::Point { x, y }),
            move |()| ui.go_to_target.set(None),
        );
    };
    // A long press shows how to trigger the same from other applications.
    let help_open = RwSignal::new(false);
    let help_payload = RwSignal::new(String::new());
    let show_help = move |()| {
        let Some((x, y)) = ui.go_to_target.get_untracked() else {
            return;
        };
        let (x, y) = pixels_to_cm(x, y, pixel_size());
        help_payload.set(go_to_payload(crate::api::types::Point { x, y }));
        help_open.set(true);
    };

    view! {
        <LongPressButton
            class="btn map-action primary"
            disabled=Signal::derive(move || executing.get() || !can_start.get() || !has_target())
            busy=executing
            on_click=Callback::new(go)
            on_long_press=Callback::new(show_help)
        >
            {tr("Go To Location")}
        </LongPressButton>
        <IntegrationHelpDialog open=help_open help=IntegrationHelp::GoTo payload=help_payload/>
        <Show when=has_target>
            <button class="btn map-action" on:click=move |_| ui.go_to_target.set(None)>
                <IconView icon=Icon::Close/>
                {tr("Clear")}
            </button>
        </Show>
        <Show when=move || !can_start.get()>
            <span class="map-hint">{tr("Cannot go to point while the robot is busy")}</span>
        </Show>
    }
}

/// The map as shown on the home page, with its loading and error states.
#[component]
pub fn LiveMapPage() -> impl IntoView {
    let store = use_store();
    store.watch_map();
    let map = Signal::derive(move || store.map.data());
    // Only switch between the three states when the state really changes;
    // a new map must not recreate the canvas.
    let stage = Memo::new(move |_| {
        if store.map.with(|m| m.is_some()) {
            2
        } else if store.map.is_error() {
            1
        } else {
            0
        }
    });

    view! {
        {move || match stage.get() {
            2 => view! { <LiveMap map=map/> }.into_any(),
            1 => {
                view! {
                    <div class="centered">
                        <p class="error-text">{tr("Error loading map data")}</p>
                        <button class="btn" on:click=move |_| store.map.refetch()>
                            {tr("Retry")}
                        </button>
                    </div>
                }
                    .into_any()
            }
            _ => view! { <div class="centered"><Spinner/></div> }.into_any(),
        }}
    }
}
