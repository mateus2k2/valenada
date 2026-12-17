//! The map canvas of every map view except the live map: the editors, the
//! robot coverage map and the spectator map (the original's `BaseMap` as
//! those subclasses use it). The live map (`live_map.rs`) predates this
//! module and has its own copy of the pan/zoom plumbing.
//!
//! [`MapCanvas`] owns what is not reactive (canvas, view transform,
//! rasterised layers). The segment selection and the editor structures are
//! signals in [`CanvasUi`], so the buttons around the map can read and
//! change them; the canvas redraws when they change.

use super::client_structures::{
    cutting_line, tap_structures, translate_structures, ClientStructure,
};
use super::edit_logic::segment_tap_allowed;
use super::gestures::{GestureEvent, GestureTracker};
use super::layers::{process_layers, Bounds, Rasterised};
use super::render::{current_hidpi, draw, Icons, Scene};
use super::structures::{
    build_structures_filtered, path_lines, retain_existing_segments, toggle_segment, MapStructure,
    Point,
};
use super::transform::{clamp_zoom_factor, pinch_step, wheel_zoom_factor, ViewTransform};
use crate::api::store::use_store;
use crate::app::use_theme;
use crate::components::Spinner;
use crate::home::logic::robot_status;
use crate::i18n::tr;
use crate::util::browser::{now_ms, Listener};
use leptos::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use valetudo_types::map::{entity_type, ValetudoMap};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData};

/// Map updates are held back this long after the last wheel event.
const SCROLL_SETTLE_MS: f64 = 250.0;

/// Which paths a map view draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paths {
    None,
    /// The path and the predicted path.
    All,
    /// Only the path, with this opacity.
    Dimmed(f64),
    /// The path as a wide band, with the regular paths on top.
    Coverage,
}

/// What a tap on the map does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taps {
    /// Nothing.
    None,
    /// Editor structures react (focus, delete).
    Structures,
    /// Editor structures react; otherwise the tapped segment is selected.
    SelectSegments,
}

#[derive(Clone, Copy)]
pub struct CanvasConfig {
    /// Which entity types are shown as map structures.
    pub shows_entity: fn(&str) -> bool,
    pub segment_labels: bool,
    pub paths: Paths,
    pub taps: Taps,
}

/// The reactive side of the canvas.
#[derive(Clone, Copy)]
pub struct CanvasUi {
    pub selected_segments: RwSignal<Vec<String>>,
    pub clients: RwSignal<Vec<ClientStructure>>,
    /// Taps are ignored while this is false (the editors: robot not docked).
    pub taps_enabled: Signal<bool>,
}

impl CanvasUi {
    /// For views without anything to select or edit.
    pub fn passive() -> Self {
        Self {
            selected_segments: RwSignal::new(Vec::new()),
            clients: RwSignal::new(Vec::new()),
            taps_enabled: Signal::derive(|| false),
        }
    }
}

pub struct MapCanvas {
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
    coverage_paths: Vec<Vec<Point>>,
    paths: Vec<Vec<Point>>,
    predicted_paths: Vec<Vec<Point>>,
    dark: bool,
    gestures: GestureTracker,
    drag_anchor: Option<Point>,
    last_pointer: Point,
    last_pinch_scale: f64,
    last_scroll_ms: f64,
    /// A map update arrived while the user was interacting or the page was
    /// hidden.
    pending_update: bool,
    frame_requested: bool,
    config: CanvasConfig,
    ui: CanvasUi,
}

type Shared = Rc<RefCell<MapCanvas>>;

/// A resize observer together with the callback it keeps calling.
type SizeObserver = (web_sys::ResizeObserver, Closure<dyn FnMut()>);

/// Lets the buttons around a map ask its canvas for things.
#[derive(Clone, Copy)]
pub struct CanvasHandle(StoredValue<Option<Shared>, LocalStorage>);

impl CanvasHandle {
    pub fn new() -> Self {
        Self(StoredValue::new_local(None))
    }

    /// The map point (in map pixels) in the middle of the canvas; new
    /// editor structures are placed there.
    pub fn viewport_center(&self) -> Option<Point> {
        let shared = self.0.try_get_value()??;
        let canvas = shared.borrow();
        Some(canvas.view.to_map(
            f64::from(canvas.canvas.width()) / 2.0,
            f64::from(canvas.canvas.height()) / 2.0,
        ))
    }
}

impl Default for CanvasHandle {
    fn default() -> Self {
        Self::new()
    }
}

fn context_2d(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    canvas.get_context("2d").ok()??.dyn_into().ok()
}

fn page_hidden() -> bool {
    document().hidden()
}

impl MapCanvas {
    fn new(
        canvas: HtmlCanvasElement,
        config: CanvasConfig,
        ui: CanvasUi,
        dark: bool,
    ) -> Option<Self> {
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
            coverage_paths: Vec::new(),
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
            config,
            ui,
        })
    }

    fn hi(&self, value: f64) -> f64 {
        current_hidpi().px(value)
    }

    fn pixel_size(&self) -> i64 {
        self.map.as_ref().map_or(5, |m| m.pixel_size)
    }

    /// A scene with the current view and nothing in it.
    fn scene(&self) -> Scene<'static> {
        Scene::new(self.view, current_hidpi(), self.dark, self.pixel_size())
    }

    /// Matches the canvas resolution to its size on screen. Returns false
    /// while the canvas is not laid out.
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
        self.structures = build_structures_filtered(
            &map,
            &selected,
            false,
            self.config.shows_entity,
            self.config.segment_labels,
        );
    }

    /// Brings everything derived from the map data up to date.
    fn update_drawables(&mut self) {
        let Some(map) = self.map.clone() else {
            return;
        };
        let mut selected = self.ui.selected_segments.get_untracked();
        let before = selected.len();
        retain_existing_segments(&mut selected, &map);
        if selected.len() != before {
            self.ui.selected_segments.set(selected);
        }
        self.rasterise();
        self.rebuild_structures();
        let path = || path_lines(&map, entity_type::PATH);
        let predicted = || path_lines(&map, entity_type::PREDICTED_PATH);
        (self.coverage_paths, self.paths, self.predicted_paths) = match self.config.paths {
            Paths::None => (Vec::new(), Vec::new(), Vec::new()),
            Paths::All => (Vec::new(), path(), predicted()),
            Paths::Dimmed(_) => (Vec::new(), path(), Vec::new()),
            Paths::Coverage => (path(), path(), predicted()),
        };
        self.pending_update = false;
        if !self.fitted && self.canvas.width() > 0 {
            self.resize();
        }
    }

    fn draw_now(&mut self) {
        self.frame_requested = false;
        let clients = self.ui.clients.get_untracked();
        let scene = Scene {
            layers: (self.raster.width > 0).then_some((
                &self.layer_canvas,
                self.raster.left as f64,
                self.raster.top as f64,
            )),
            coverage_paths: &self.coverage_paths,
            paths: &self.paths,
            predicted_paths: &self.predicted_paths,
            path_opacity: match self.config.paths {
                Paths::Dimmed(opacity) => opacity,
                _ => 1.0,
            },
            structures: &self.structures,
            clients: &clients,
            ..self.scene()
        };
        draw(
            &self.ctx,
            f64::from(self.canvas.width()),
            f64::from(self.canvas.height()),
            &scene,
            &self.icons,
        );
    }

    /// Client coordinates to canvas pixels.
    fn to_canvas(&self, client_x: f64, client_y: f64) -> Point {
        let rect = self.canvas.get_bounding_client_rect();
        (
            self.hi(client_x - rect.left()),
            self.hi(client_y - rect.top()),
        )
    }

    fn tap(&mut self, x: f64, y: f64) {
        if self.config.taps == Taps::None || !self.ui.taps_enabled.get_untracked() {
            return;
        }
        let point = self.to_canvas(x, y);
        let boxes = self.scene().hit_boxes(&self.icons);
        let mut clients = self.ui.clients.get_untracked();
        let mut changed = false;
        let handled = tap_structures(&mut clients, point, &self.view, &boxes, &mut changed);
        let has_cutting_line = cutting_line(&clients).is_some();
        if changed {
            self.ui.clients.set(clients);
        }
        if handled || self.config.taps != Taps::SelectSegments {
            return;
        }
        let (map_x, map_y) = self.view.to_map(point.0, point.1);
        if let Some(id) = self.raster.intersecting_segment(map_x, map_y) {
            let mut selected = self.ui.selected_segments.get_untracked();
            if segment_tap_allowed(&selected, id, has_cutting_line) {
                toggle_segment(&mut selected, id);
                // The effect watching the selection repaints the layers.
                self.ui.selected_segments.set(selected);
            }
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
        // An active structure under the pointer is moved instead of the map.
        let mut clients = self.ui.clients.get_untracked();
        let used = if clients.is_empty() {
            false
        } else {
            let boxes = self.scene().hit_boxes(&self.icons);
            let before = clients.clone();
            let used = translate_structures(
                &mut clients,
                last,
                current,
                &self.view,
                self.pixel_size(),
                &boxes,
            );
            if clients != before {
                self.ui.clients.set(clients);
            }
            used
        };
        if !used {
            self.view.drag_to(anchor, current);
        }
    }

    fn gesture_end(&mut self) {
        self.drag_anchor = None;
        let mut clients = self.ui.clients.get_untracked();
        let before = clients.clone();
        clients.iter_mut().for_each(ClientStructure::post_process);
        if clients != before {
            self.ui.clients.set(clients);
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
        self.last_pointer = center;
        if let Some(anchor) = self.drag_anchor {
            pinch_step(&mut self.view, anchor, center, factor);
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
        let mut canvas = shared.borrow_mut();
        if canvas.frame_requested {
            return;
        }
        canvas.frame_requested = true;
    }
    let weak = Rc::downgrade(shared);
    request_animation_frame(move || {
        if let Some(shared) = weak.upgrade() {
            shared.borrow_mut().draw_now();
        }
    });
}

/// Applies a map update that was held back.
fn flush_pending(shared: &Shared) {
    let mut canvas = shared.borrow_mut();
    if canvas.pending_update && !canvas.is_interacting() && !page_hidden() {
        canvas.update_drawables();
        drop(canvas);
        request_draw(shared);
    }
}

fn listeners(shared: &Shared, canvas: &HtmlCanvasElement) -> Vec<Listener> {
    let pointer =
        |name: &'static str,
         handler: fn(&mut MapCanvas, &web_sys::PointerEvent) -> Vec<GestureEvent>| {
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
                    let mut canvas = shared.borrow_mut();
                    let events = handler(&mut canvas, event);
                    let ended = events
                        .iter()
                        .any(|e| matches!(e, GestureEvent::PanEnd | GestureEvent::PinchEnd));
                    for e in events {
                        canvas.apply(e);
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
    // Updates that arrived while the page was hidden are applied when it
    // shows again.
    let visibility = {
        let weak = Rc::downgrade(shared);
        Listener::new(&document(), "visibilitychange", move |_| {
            if let Some(shared) = weak.upgrade() {
                flush_pending(&shared);
            }
        })
    };

    vec![
        pointer("pointerdown", |c, e| {
            // Only the primary mouse button drags.
            if e.pointer_type() == "mouse" && e.button() != 0 {
                return vec![];
            }
            let (x, y) = xy(e);
            c.gestures
                .pointer_down(e.pointer_id(), x, y, e.time_stamp())
        }),
        pointer("pointermove", |c, e| {
            let (x, y) = xy(e);
            c.gestures.pointer_move(e.pointer_id(), x, y)
        }),
        pointer("pointerup", |c, e| {
            c.gestures.pointer_up(e.pointer_id(), e.time_stamp())
        }),
        pointer("pointercancel", |c, e| {
            // A cancelled pointer must not count as a tap.
            let _ = e;
            c.gestures.reset()
        }),
        wheel,
        visibility,
    ]
}

/// The canvas of a map view. The parent provides the positioned container
/// (`.map-container`) and whatever floats above the map.
#[component]
pub fn MapCanvasView(
    map: Signal<Option<Arc<ValetudoMap>>>,
    config: CanvasConfig,
    ui: CanvasUi,
    #[prop(optional)] handle: Option<CanvasHandle>,
) -> impl IntoView {
    let theme = use_theme();
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let shared = handle.unwrap_or_default().0;
    let handles: StoredValue<Vec<Listener>, LocalStorage> = StoredValue::new_local(Vec::new());
    let observer: StoredValue<Option<SizeObserver>, LocalStorage> = StoredValue::new_local(None);
    let with_canvas = move |f: &dyn Fn(&Shared)| {
        if let Some(Some(canvas)) = shared.try_get_value() {
            f(&canvas);
        }
    };

    // Set up the canvas once it exists.
    Effect::new(move |_| {
        let Some(element) = canvas_ref.get() else {
            return;
        };
        if shared.with_value(Option::is_some) {
            return;
        }
        let Some(canvas) = MapCanvas::new(element.clone(), config, ui, theme.dark.get_untracked())
        else {
            return;
        };
        let canvas: Shared = Rc::new(RefCell::new(canvas));
        let mut listening = listeners(&canvas, &element);

        // Icons decode asynchronously; draw again once they are there.
        for img in canvas.borrow().icons.all() {
            let weak = Rc::downgrade(&canvas);
            listening.push(Listener::new(img, "load", move |_| {
                if let Some(canvas) = weak.upgrade() {
                    request_draw(&canvas);
                }
            }));
        }

        // Follow size changes of the canvas.
        let weak = Rc::downgrade(&canvas);
        let on_resize = Closure::<dyn FnMut()>::new(move || {
            if let Some(canvas) = weak.upgrade() {
                if canvas.borrow_mut().resize() {
                    request_draw(&canvas);
                }
            }
        });
        if let Ok(resize_observer) =
            web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref())
        {
            resize_observer.observe(&element);
            observer.set_value(Some((resize_observer, on_resize)));
        }

        {
            let mut c = canvas.borrow_mut();
            c.resize();
            // The map may have arrived before the canvas.
            if let Some(map) = map.get_untracked() {
                c.map = Some(map);
                c.resize();
                c.update_drawables();
            }
        }
        request_draw(&canvas);
        handles.set_value(listening);
        shared.set_value(Some(canvas));
    });
    on_cleanup(move || {
        observer.try_update_value(|o| {
            if let Some((resize_observer, _)) = o.take() {
                resize_observer.disconnect();
            }
        });
        handles.try_set_value(Vec::new());
        shared.try_set_value(None);
    });

    // New map data.
    Effect::new(move |_| {
        let Some(map) = map.get() else {
            return;
        };
        with_canvas(&|canvas| {
            let mut c = canvas.borrow_mut();
            // The signal also fires when only the loading state changed.
            if c.map
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &map))
            {
                return;
            }
            c.map = Some(map.clone());
            if c.is_interacting() || page_hidden() {
                c.pending_update = true;
            } else {
                c.resize();
                c.update_drawables();
            }
            drop(c);
            request_draw(canvas);
        });
    });

    // Theme and selection changes repaint the layers.
    Effect::new(move |_| {
        let dark = theme.dark.get();
        ui.selected_segments.track();
        with_canvas(&|canvas| {
            let mut c = canvas.borrow_mut();
            c.dark = dark;
            c.rasterise();
            c.rebuild_structures();
            drop(c);
            request_draw(canvas);
        });
    });

    // The editor structures are changed from the buttons as well.
    Effect::new(move |_| {
        ui.clients.track();
        with_canvas(&|canvas| request_draw(canvas));
    });

    view! { <canvas node_ref=canvas_ref class="map-canvas"></canvas> }
}

/// Loads the map (and, if asked, waits for the robot status) and shows the
/// loading and error states the map pages share; `children` is the page
/// once the data is there.
#[component]
pub fn MapPageFrame(#[prop(optional)] needs_status: bool, children: ChildrenFn) -> impl IntoView {
    let store = use_store();
    store.watch_map();
    // Only switch between the states when the state really changes; a new
    // map must not recreate the canvas.
    let stage = Memo::new(move |_| {
        let has_status = !needs_status
            || store
                .attributes
                .with(|a| a.is_some_and(|a| robot_status(a).is_some()));
        if store.map.with(|m| m.is_some()) && has_status {
            2
        } else if store.map.is_error() {
            1
        } else {
            0
        }
    });

    view! {
        {move || match stage.get() {
            2 => children().into_any(),
            1 => {
                view! {
                    <div class="centered">
                        <p class="error-text">{tr("Error loading map data")}</p>
                        <button class="btn contained" on:click=move |_| store.map.refetch()>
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
