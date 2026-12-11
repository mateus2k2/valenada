//! Draws the map onto a 2D canvas: the rasterised layers and paths in map
//! space, everything else (icons, areas, labels) in screen space so that
//! line widths and icon sizes do not depend on the zoom level.

use super::client_structures::{Area, AreaKind, ClientStructure, HitBoxes, Line, LineKind, Ramp};
use super::shapes::{curtain_wave, ramp_chevrons, threshold_grooves};
use super::structures::{segment_label_lines, MapStructure, Point, SegmentLabel};
use super::transform::{is_suffering_from_safari, HiDpi, ViewTransform};
use super::zones::Zone;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement};

const FONT: &str = "\"IBM Plex Sans\", \"Helvetica\", sans-serif";

/// How CSS pixels become canvas pixels in this browser (the original's
/// `considerHiDPI`, including its Safari special case).
pub fn current_hidpi() -> HiDpi {
    let Some(window) = web_sys::window() else {
        return HiDpi::new(1.0, false);
    };
    let navigator = window.navigator();
    let user_agent = navigator.user_agent().unwrap_or_default();
    let vendor = js_sys::Reflect::get(&navigator, &JsValue::from_str("vendor"))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default();
    HiDpi::new(
        window.device_pixel_ratio(),
        is_suffering_from_safari(&user_agent, &vendor),
    )
}

/// The icons drawn on the map. They are Valetudo's own SVGs (see NOTICE),
/// embedded into the binary and decoded by the browser.
pub struct Icons {
    pub robot: HtmlImageElement,
    pub charger: HtmlImageElement,
    pub marker: HtmlImageElement,
    pub marker_active: HtmlImageElement,
    pub obstacle: HtmlImageElement,
    pub segment: HtmlImageElement,
    pub segment_selected: HtmlImageElement,
    pub delete_zone: HtmlImageElement,
    pub scale_zone: HtmlImageElement,
    pub move_zone: HtmlImageElement,
    pub rotate_zone: HtmlImageElement,
    /// The tile the carpet hatching is made of.
    carpet_tile: Option<HtmlCanvasElement>,
}

/// A small canvas with diagonal lines in both directions; repeated, it is
/// the hatching of carpets (`CarpetMapStructure.getPattern`).
fn carpet_tile(hidpi: HiDpi) -> Option<HtmlCanvasElement> {
    let canvas: HtmlCanvasElement = web_sys::window()?
        .document()?
        .create_element("canvas")
        .ok()?
        .dyn_into()
        .ok()?;
    let size = hidpi.px(10.0);
    canvas.set_width(size as u32);
    canvas.set_height(size as u32);
    let ctx: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
    ctx.set_stroke_style_str("rgba(0, 0, 0, 0.25)");
    ctx.set_line_width(1.0);
    ctx.begin_path();
    let mut i = -size;
    while i < size * 2.0 {
        ctx.move_to(i, -size);
        ctx.line_to(i + size, size * 2.0);
        ctx.move_to(-size, i + size);
        ctx.line_to(size * 2.0, i - size);
        i += 4.0;
    }
    ctx.stroke();
    Some(canvas)
}

fn svg_image(svg: &str) -> HtmlImageElement {
    // INFALLIBLE: creating an <img> cannot fail in a document.
    let img = HtmlImageElement::new().expect("img element");
    let encoded: String = js_sys::encode_uri_component(svg).into();
    img.set_src(&format!("data:image/svg+xml;charset=utf-8,{encoded}"));
    img
}

impl Icons {
    pub fn load() -> Self {
        Self {
            robot: svg_image(include_str!("../../assets/map/robot.svg")),
            charger: svg_image(include_str!("../../assets/map/charger.svg")),
            marker: svg_image(include_str!("../../assets/map/marker.svg")),
            marker_active: svg_image(include_str!("../../assets/map/marker_active.svg")),
            obstacle: svg_image(include_str!("../../assets/map/obstacle.svg")),
            segment: svg_image(include_str!("../../assets/map/segment.svg")),
            segment_selected: svg_image(include_str!("../../assets/map/segment_selected.svg")),
            delete_zone: svg_image(include_str!("../../assets/map/delete_zone.svg")),
            scale_zone: svg_image(include_str!("../../assets/map/scale_zone.svg")),
            move_zone: svg_image(include_str!("../../assets/map/move_zone.svg")),
            rotate_zone: svg_image(include_str!("../../assets/map/rotate_zone.svg")),
            carpet_tile: carpet_tile(current_hidpi()),
        }
    }

    pub fn all(&self) -> [&HtmlImageElement; 11] {
        [
            &self.robot,
            &self.charger,
            &self.marker,
            &self.marker_active,
            &self.obstacle,
            &self.segment,
            &self.segment_selected,
            &self.delete_zone,
            &self.scale_zone,
            &self.move_zone,
            &self.rotate_zone,
        ]
    }
}

/// Everything one frame shows. Start from [`Scene::new`] and set what the
/// map at hand has.
pub struct Scene<'a> {
    pub view: ViewTransform,
    pub hidpi: HiDpi,
    pub dark: bool,
    pub pixel_size: i64,
    /// The rasterised layers and where their top left corner is on the map.
    pub layers: Option<(&'a HtmlCanvasElement, f64, f64)>,
    /// Drawn below the paths with a stroke 5 map pixels wide (the robot
    /// coverage map).
    pub coverage_paths: &'a [Vec<Point>],
    pub paths: &'a [Vec<Point>],
    pub predicted_paths: &'a [Vec<Point>],
    pub path_opacity: f64,
    pub structures: &'a [MapStructure],
    /// The structures of the map editors.
    pub clients: &'a [ClientStructure],
    pub zones: &'a [Zone],
    pub go_to_target: Option<Point>,
}

impl Scene<'_> {
    /// A scene that shows nothing yet.
    pub fn new(view: ViewTransform, hidpi: HiDpi, dark: bool, pixel_size: i64) -> Self {
        Self {
            view,
            hidpi,
            dark,
            pixel_size,
            layers: None,
            coverage_paths: &[],
            paths: &[],
            predicted_paths: &[],
            path_opacity: 1.0,
            structures: &[],
            clients: &[],
            zones: &[],
            go_to_target: None,
        }
    }

    /// CSS pixels to device pixels (the original's `considerHiDPI`).
    fn hi(&self, value: f64) -> f64 {
        self.hidpi.px(value)
    }

    fn screen(&self, p: Point) -> Point {
        self.view.to_screen(p.0, p.1)
    }

    /// On-screen size of an icon that is `divisor` map-scale units small.
    fn icon_size(&self, img: &HtmlImageElement, divisor: f64) -> (f64, f64) {
        let factor = self.view.scale / self.hi(divisor);
        (
            self.hi(f64::from(img.width())) * factor,
            self.hi(f64::from(img.height())) * factor,
        )
    }

    /// Size of the handles of client structures (zone delete/resize).
    pub fn handle_size(&self, img: &HtmlImageElement) -> (f64, f64) {
        let (w, h) = self.icon_size(img, 5.5);
        (w.min(self.hi(70.0)), h.min(self.hi(70.0)))
    }

    /// Half the edge of the square around a handle that counts as hitting
    /// it. Like the original, this applies the display density a second
    /// time (`calculateBoxAroundPoint`), which makes the targets generous
    /// on phones.
    pub fn handle_padding(&self, img: &HtmlImageElement) -> f64 {
        let (w, h) = self.handle_size(img);
        self.hi(w.max(h) / 2.0)
    }

    /// The hit boxes of the editor structures at the current zoom.
    pub fn hit_boxes(&self, icons: &Icons) -> HitBoxes {
        HitBoxes {
            delete: self.handle_padding(&icons.delete_zone),
            move_: self.handle_padding(&icons.move_zone),
            scale: self.handle_padding(&icons.scale_zone),
            rotate: self.handle_padding(&icons.rotate_zone),
            line: self.hi(22.5),
        }
    }
}

fn set_fill(ctx: &CanvasRenderingContext2d, style: &str) {
    ctx.set_fill_style_str(style);
}

fn set_stroke(ctx: &CanvasRenderingContext2d, style: &str) {
    ctx.set_stroke_style_str(style);
}

fn dash(ctx: &CanvasRenderingContext2d, segments: &[f64]) {
    let array = js_sys::Array::new();
    for s in segments {
        array.push(&JsValue::from_f64(*s));
    }
    let _ = ctx.set_line_dash(&array);
}

fn trace(ctx: &CanvasRenderingContext2d, points: &[Point], close: bool) {
    ctx.begin_path();
    for (i, p) in points.iter().enumerate() {
        if i == 0 {
            ctx.move_to(p.0, p.1);
        } else {
            ctx.line_to(p.0, p.1);
        }
    }
    if close {
        ctx.close_path();
    }
}

fn draw_icon(
    ctx: &CanvasRenderingContext2d,
    img: &HtmlImageElement,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) {
    if w >= 1.0 && h >= 1.0 && img.complete() && img.natural_width() > 0 {
        let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(img, x, y, w, h);
    }
}

/// A rounded dark box with centred white text lines, its top edge at `y`.
fn draw_pill(ctx: &CanvasRenderingContext2d, x: f64, y: f64, lines: &[(String, f64)]) {
    let Some(base) = lines.first().map(|l| l.1) else {
        return;
    };
    let (padding_h, padding_v, spacing) = (base * 0.6, base * 0.3, base * 0.15);
    let mut width: f64 = 0.0;
    let mut height = spacing * (lines.len() - 1) as f64;
    for (text, size) in lines {
        ctx.set_font(&format!("{size}px {FONT}"));
        width = width.max(ctx.measure_text(text).map_or(0.0, |m| m.width()));
        height += size;
    }
    let (pill_w, pill_h) = (width + padding_h * 2.0, height + padding_v * 2.0);
    set_fill(ctx, "rgba(0, 0, 0, 0.5)");
    ctx.begin_path();
    let _ = ctx.round_rect_with_f64(x - pill_w / 2.0, y, pill_w, pill_h, pill_h * 0.2);
    ctx.fill();
    set_fill(ctx, "rgba(255, 255, 255, 1)");
    ctx.set_text_align("center");
    ctx.set_text_baseline("top");
    let mut text_y = y + padding_v;
    for (text, size) in lines {
        ctx.set_font(&format!("{size}px {FONT}"));
        let _ = ctx.fill_text(text, x, text_y);
        text_y += size + spacing;
    }
}

fn draw_area(
    ctx: &CanvasRenderingContext2d,
    scene: &Scene,
    corners: &[Point],
    stroke: &str,
    fill: &str,
) {
    let points: Vec<Point> = corners.iter().map(|p| scene.screen(*p)).collect();
    ctx.save();
    set_stroke(ctx, stroke);
    set_fill(ctx, fill);
    ctx.set_line_width(scene.hi(2.0));
    trace(ctx, &points, true);
    ctx.stroke();
    ctx.fill();
    ctx.restore();
}

fn draw_line(
    ctx: &CanvasRenderingContext2d,
    scene: &Scene,
    a: Point,
    b: Point,
    stroke: &str,
    width: f64,
) {
    ctx.save();
    set_stroke(ctx, stroke);
    ctx.set_line_width(scene.hi(width));
    ctx.set_line_cap("round");
    trace(ctx, &[scene.screen(a), scene.screen(b)], false);
    ctx.stroke();
    ctx.restore();
}

/// Runs `f` in a frame whose origin is the start of the line from `a` to
/// `b` (map pixels) and whose x axis runs along it; `f` gets its length.
fn along_line(
    ctx: &CanvasRenderingContext2d,
    scene: &Scene,
    a: Point,
    b: Point,
    f: impl FnOnce(f64),
) {
    let (p0, p1) = (scene.screen(a), scene.screen(b));
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    ctx.save();
    let _ = ctx.translate(p0.0, p0.1);
    let _ = ctx.rotate(dy.atan2(dx));
    f(dx.hypot(dy));
    ctx.restore();
}

/// A threshold: a strip one map pixel wide with eight grooves.
fn draw_threshold(
    ctx: &CanvasRenderingContext2d,
    scene: &Scene,
    a: Point,
    b: Point,
    fill: &str,
    grooves: &str,
) {
    let width = scene.view.scale;
    along_line(ctx, scene, a, b, |length| {
        set_fill(ctx, fill);
        ctx.fill_rect(0.0, -width / 2.0, length, width);
        ctx.begin_path();
        ctx.set_line_width(scene.hi(0.5).max(0.5));
        set_stroke(ctx, grooves);
        for y in threshold_grooves(width) {
            ctx.move_to(0.0, y);
            ctx.line_to(length, y);
        }
        ctx.stroke();
        ctx.set_line_width(scene.hi(1.0));
        set_stroke(ctx, "rgb(16, 185, 129)");
        ctx.stroke_rect(0.0, -width / 2.0, length, width);
    });
}

/// A curtain: a wavy line.
fn draw_curtain(ctx: &CanvasRenderingContext2d, scene: &Scene, a: Point, b: Point) {
    along_line(ctx, scene, a, b, |length| {
        ctx.set_line_cap("round");
        ctx.set_line_join("round");
        trace(
            ctx,
            &curtain_wave(length, scene.view.scale, scene.hi(2.0)),
            false,
        );
        ctx.set_line_width(scene.hi(5.0));
        set_stroke(ctx, "rgba(0, 0, 0, 0.6)");
        ctx.stroke();
        ctx.set_line_width(scene.hi(3.0));
        set_stroke(ctx, "rgb(6, 182, 212)");
        ctx.stroke();
    });
}

/// A carpet: its outline filled with a hatching that moves with the map
/// when panning but keeps its density when zooming.
fn draw_carpet(ctx: &CanvasRenderingContext2d, scene: &Scene, icons: &Icons, points: &[Point]) {
    if points.len() < 3 {
        return;
    }
    let Some(pattern) = icons.carpet_tile.as_ref().and_then(|tile| {
        ctx.create_pattern_with_html_canvas_element(tile, "repeat")
            .ok()
            .flatten()
    }) else {
        return;
    };
    // The original shifts the pattern by the pan offset; shifting the
    // canvas instead and drawing the outline relative to it is the same.
    let (tx, ty) = (scene.view.tx, scene.view.ty);
    let outline: Vec<Point> = points
        .iter()
        .map(|p| {
            let s = scene.screen(*p);
            (s.0 - tx, s.1 - ty)
        })
        .collect();
    ctx.save();
    let _ = ctx.translate(tx, ty);
    trace(ctx, &outline, true);
    ctx.set_fill_style_canvas_pattern(&pattern);
    ctx.fill();
    ctx.restore();
}

/// A handle icon centred on `at`, turned by `angle`.
fn draw_handle(
    ctx: &CanvasRenderingContext2d,
    scene: &Scene,
    img: &HtmlImageElement,
    at: Point,
    angle: f64,
) {
    let (w, h) = scene.handle_size(img);
    ctx.save();
    let _ = ctx.translate(at.0, at.1);
    let _ = ctx.rotate(angle);
    draw_icon(ctx, img, -w / 2.0, -h / 2.0, w, h);
    ctx.restore();
}

fn draw_client_line(ctx: &CanvasRenderingContext2d, scene: &Scene, icons: &Icons, line: &Line) {
    match line.kind {
        LineKind::Threshold => draw_threshold(
            ctx,
            scene,
            line.a,
            line.b,
            "rgba(16, 185, 129, 0.6)",
            "rgba(16, 185, 129, 0.9)",
        ),
        LineKind::Curtain => draw_curtain(ctx, scene, line.a, line.b),
        LineKind::CuttingLine | LineKind::VirtualWall => {
            let (color, gap) = if line.kind == LineKind::CuttingLine {
                ("rgb(255, 255, 255)", 10.0)
            } else {
                ("rgb(239, 68, 68)", 5.0)
            };
            let points = [scene.screen(line.a), scene.screen(line.b)];
            ctx.save();
            ctx.set_line_cap("round");
            if line.active {
                dash(ctx, &[scene.hi(15.0), scene.hi(gap)]);
            }
            trace(ctx, &points, false);
            set_stroke(ctx, "rgba(0, 0, 0, 0.8)");
            ctx.set_line_width(scene.hi(5.0) + scene.hi(2.0));
            ctx.stroke();
            set_stroke(ctx, color);
            ctx.set_line_width(scene.hi(5.0));
            ctx.stroke();
            ctx.restore();
        }
    }
    if line.active {
        let (p0, p1) = (scene.screen(line.a), scene.screen(line.b));
        let angle = (p1.1 - p0.1).atan2(p1.0 - p0.0);
        draw_handle(ctx, scene, &icons.delete_zone, p0, angle);
        draw_handle(ctx, scene, &icons.move_zone, p1, angle);
    }
}

fn draw_client_area(ctx: &CanvasRenderingContext2d, scene: &Scene, icons: &Icons, area: &Area) {
    let (stroke, fill) = match area.kind {
        AreaKind::NoGo => ("rgb(239, 68, 68)", "rgba(239, 68, 68, 0.4)"),
        AreaKind::NoMop => ("rgb(217, 70, 239)", "rgba(217, 70, 239, 0.4)"),
    };
    let points = area.corners.map(|p| scene.screen(p));
    ctx.save();
    ctx.set_line_cap("round");
    if area.active {
        dash(ctx, &[scene.hi(8.0), scene.hi(6.0)]);
    }
    trace(ctx, &points, true);
    set_stroke(ctx, "rgba(0, 0, 0, 0.8)");
    ctx.set_line_width(scene.hi(5.0) + scene.hi(2.0));
    ctx.stroke();
    set_stroke(ctx, stroke);
    set_fill(ctx, fill);
    ctx.set_line_width(scene.hi(5.0));
    ctx.fill();
    ctx.stroke();
    ctx.restore();
    if area.active {
        draw_handle(ctx, scene, &icons.delete_zone, points[0], 0.0);
        draw_handle(ctx, scene, &icons.scale_zone, points[2], 0.0);
    }
}

fn draw_client_ramp(ctx: &CanvasRenderingContext2d, scene: &Scene, icons: &Icons, ramp: &Ramp) {
    let p = ramp.corners.map(|c| scene.screen(c));
    let (stroke, fill) = if ramp.active {
        ("rgb(6, 182, 212)", "rgba(6, 182, 212, 0.15)")
    } else {
        ("rgba(6, 182, 212, 0.7)", "rgba(6, 182, 212, 0.1)")
    };
    ctx.save();
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    trace(ctx, &p, true);
    set_stroke(ctx, "rgba(0, 0, 0, 0.6)");
    ctx.set_line_width(scene.hi(7.0));
    ctx.stroke();
    ctx.set_line_width(scene.hi(5.0));
    set_stroke(ctx, stroke);
    set_fill(ctx, fill);
    if ramp.active {
        dash(ctx, &[scene.hi(8.0), scene.hi(6.0)]);
    }
    ctx.fill();
    ctx.stroke();
    // The arrows, cut off at the outline.
    ctx.clip();
    ctx.set_line_width(scene.hi(3.0));
    dash(ctx, &[]);
    for [left, tip, right] in ramp_chevrons(p[0], p[1], p[3], scene.view.scale) {
        trace(ctx, &[left, tip, right], false);
        ctx.stroke();
    }
    ctx.restore();
    if ramp.active {
        let angle = (p[1].1 - p[0].1).atan2(p[1].0 - p[0].0);
        draw_handle(ctx, scene, &icons.delete_zone, p[0], angle);
        draw_handle(ctx, scene, &icons.rotate_zone, p[1], angle);
        draw_handle(ctx, scene, &icons.scale_zone, p[2], angle);
    }
}

fn draw_client(
    ctx: &CanvasRenderingContext2d,
    scene: &Scene,
    icons: &Icons,
    client: &ClientStructure,
) {
    match client {
        ClientStructure::Line(line) => draw_client_line(ctx, scene, icons, line),
        ClientStructure::Area(area) => draw_client_area(ctx, scene, icons, area),
        ClientStructure::Ramp(ramp) => draw_client_ramp(ctx, scene, icons, ramp),
    }
}

fn draw_segment_label(
    ctx: &CanvasRenderingContext2d,
    scene: &Scene,
    icons: &Icons,
    label: &SegmentLabel,
) {
    let scale = scene.view.scale;
    let p = scene.screen((label.x, label.y));
    let img = if label.selected {
        &icons.segment_selected
    } else {
        &icons.segment
    };
    let (w, h) = scene.icon_size(img, 4.0);
    let (anchor_x, anchor_y) = (w / 2.0, h / 3.0 * 2.0);

    ctx.save();
    let _ = ctx.translate(p.0, p.1);
    if label.active {
        // An upside-down marker shows the segment being cleaned.
        let _ = ctx.rotate(std::f64::consts::PI);
    }
    draw_icon(ctx, img, -anchor_x, -anchor_y, w, h);
    ctx.restore();

    let (above, below) = if label.active {
        (h - anchor_y, anchor_y)
    } else {
        (anchor_y, h - anchor_y)
    };
    if let Some(top) = &label.top_label {
        ctx.save();
        ctx.set_text_align("center");
        ctx.set_text_baseline("bottom");
        ctx.set_font(&format!("{}px {FONT}", 5.0 * scale));
        set_fill(ctx, "rgba(255, 255, 255, 1)");
        set_stroke(ctx, "rgba(18, 18, 18, 1)");
        let y = p.1 - above - scale;
        ctx.set_line_width(scene.hi(2.5));
        let _ = ctx.stroke_text(top, p.0, y);
        ctx.set_line_width(scene.hi(1.0));
        let _ = ctx.fill_text(top, p.0, y);
        ctx.restore();
    }
    let lines = segment_label_lines(label, scale, scene.hi(11.0));
    if !lines.is_empty() {
        ctx.save();
        draw_pill(ctx, p.0, p.1 + below + 0.75 * scale, &lines);
        ctx.restore();
    }
}

fn draw_structure(ctx: &CanvasRenderingContext2d, scene: &Scene, icons: &Icons, s: &MapStructure) {
    const RED: &str = "rgba(239, 68, 68, 0.75)";
    match s {
        MapStructure::NoGoArea(c) => draw_area(ctx, scene, c, RED, "rgba(239, 68, 68, 0.15)"),
        MapStructure::NoMopArea(c) => draw_area(
            ctx,
            scene,
            c,
            "rgba(217, 70, 239, 0.6)",
            "rgba(217, 70, 239, 0.15)",
        ),
        MapStructure::ActiveZone(c) => {
            draw_area(ctx, scene, c, "rgb(53, 145, 26)", "rgba(107, 244, 66, 0.3)")
        }
        MapStructure::VirtualWall(a, b) => draw_line(ctx, scene, *a, *b, RED, 5.0),
        MapStructure::Threshold(a, b) => draw_threshold(
            ctx,
            scene,
            *a,
            *b,
            "rgba(16, 185, 129, 0.15)",
            "rgba(16, 185, 129, 0.5)",
        ),
        MapStructure::Curtain(a, b) => draw_curtain(ctx, scene, *a, *b),
        MapStructure::Ramp(c) => {
            let points = c.map(|p| scene.screen(p));
            ctx.save();
            ctx.set_line_cap("round");
            ctx.set_line_join("round");
            trace(ctx, &points, true);
            set_fill(ctx, "rgba(6, 182, 212, 0.1)");
            ctx.fill();
            ctx.set_line_width(scene.hi(2.0));
            set_stroke(ctx, "rgba(6, 182, 212, 0.7)");
            dash(ctx, &[scene.hi(4.0), scene.hi(3.0)]);
            ctx.stroke();
            ctx.restore();
        }
        MapStructure::Carpet(points) => draw_carpet(ctx, scene, icons, points),
        MapStructure::Obstacle { at, label, .. } => {
            let p = scene.screen(*at);
            let (w, h) = scene.icon_size(&icons.obstacle, 8.0);
            draw_icon(ctx, &icons.obstacle, p.0 - w / 2.0, p.1 - h / 2.0, w, h);
            if let Some(label) = label
                .as_ref()
                .filter(|_| scene.view.scale >= scene.hi(28.0))
            {
                let scale = scene.view.scale;
                ctx.save();
                draw_pill(
                    ctx,
                    p.0,
                    p.1 + h / 2.0 + 0.25 * scale,
                    &[(label.clone(), 0.8 * scale)],
                );
                ctx.restore();
            }
        }
        MapStructure::SegmentLabel(label) => draw_segment_label(ctx, scene, icons, label),
        MapStructure::GoToTarget(at) => {
            let p = scene.screen(*at);
            let (w, h) = scene.icon_size(&icons.marker, 7.0);
            draw_icon(ctx, &icons.marker, p.0 - w / 2.0, p.1 - h, w, h);
        }
        MapStructure::Charger(at) => {
            let p = scene.screen(*at);
            let (w, h) = scene.icon_size(&icons.charger, 4.5);
            draw_icon(ctx, &icons.charger, p.0 - w / 2.0, p.1 - h / 2.0, w, h);
        }
        MapStructure::Robot { at, angle } => {
            let p = scene.screen(*at);
            let (w, h) = scene.icon_size(&icons.robot, 4.5);
            ctx.save();
            let _ = ctx.translate(p.0, p.1);
            let _ = ctx.rotate(angle.to_radians());
            draw_icon(ctx, &icons.robot, -w / 2.0, -h / 2.0, w, h);
            ctx.restore();
        }
    }
}

fn draw_zone(ctx: &CanvasRenderingContext2d, scene: &Scene, icons: &Icons, zone: &Zone) {
    let p0 = scene.screen((zone.x0, zone.y0));
    let p1 = scene.screen((zone.x1, zone.y1));
    let (w, h) = (p1.0 - p0.0, p1.1 - p0.1);
    let (delete_w, delete_h) = scene.handle_size(&icons.delete_zone);

    ctx.save();
    set_stroke(ctx, "rgba(0, 0, 0, 0.8)");
    ctx.set_line_width(scene.hi(4.0));
    ctx.stroke_rect(p0.0, p0.1, w, h);
    set_stroke(ctx, "rgb(255, 255, 255)");
    ctx.set_line_width(scene.hi(2.0));
    if zone.active {
        dash(ctx, &[scene.hi(15.0), scene.hi(5.0)]);
    } else {
        set_fill(ctx, "rgba(255, 255, 255, 0.4)");
        ctx.fill_rect(p0.0, p0.1, w, h);
    }
    ctx.stroke_rect(p0.0, p0.1, w, h);
    ctx.restore();

    let font_size = 4.0 * scene.view.scale;
    if font_size >= 20.0 {
        ctx.save();
        ctx.set_text_align("start");
        set_fill(ctx, "rgba(255, 255, 255, 1)");
        set_stroke(ctx, "rgba(18, 18, 18, 1)");
        ctx.set_font(&format!("{font_size}px {FONT}"));
        let label = zone.label(scene.pixel_size);
        let (x, y) = (p0.0 + delete_w / 2.0 + scene.hi(5.0), p0.1 - scene.hi(8.0));
        ctx.set_line_width(scene.hi(3.0));
        let _ = ctx.stroke_text(&label, x, y);
        ctx.set_line_width(scene.hi(1.0));
        let _ = ctx.fill_text(&label, x, y);
        ctx.restore();
    }

    if zone.active {
        draw_icon(
            ctx,
            &icons.delete_zone,
            p0.0 - delete_w / 2.0,
            p0.1 - delete_h / 2.0,
            delete_w,
            delete_h,
        );
        let (scale_w, scale_h) = scene.handle_size(&icons.scale_zone);
        draw_icon(
            ctx,
            &icons.scale_zone,
            p1.0 - scale_w / 2.0,
            p1.1 - scale_h / 2.0,
            scale_w,
            scale_h,
        );
    }
}

fn stroke_paths(ctx: &CanvasRenderingContext2d, paths: &[Vec<Point>], dashed: bool) {
    if paths.is_empty() {
        return;
    }
    ctx.begin_path();
    for path in paths {
        for (i, p) in path.iter().enumerate() {
            if i == 0 {
                ctx.move_to(p.0, p.1);
            } else {
                ctx.line_to(p.0, p.1);
            }
        }
    }
    dash(ctx, if dashed { &[1.0, 1.0] } else { &[] });
    ctx.stroke();
}

/// Paints one frame.
pub fn draw(ctx: &CanvasRenderingContext2d, width: f64, height: f64, scene: &Scene, icons: &Icons) {
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, width, height);

    // Map space: one unit is one map pixel.
    let v = scene.view;
    let _ = ctx.set_transform(v.scale, 0.0, 0.0, v.scale, v.tx, v.ty);
    if let Some((layers, left, top)) = scene.layers {
        ctx.set_image_smoothing_enabled(false);
        let _ = ctx.draw_image_with_html_canvas_element(layers, left, top);
        ctx.set_image_smoothing_enabled(true);
    }
    ctx.save();
    set_stroke(ctx, if scene.dark { "#000000" } else { "#ffffff" });
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    ctx.set_line_width(5.0);
    stroke_paths(ctx, scene.coverage_paths, false);
    ctx.set_line_width(0.5);
    ctx.set_global_alpha(scene.path_opacity);
    stroke_paths(ctx, scene.paths, false);
    stroke_paths(ctx, scene.predicted_paths, true);
    ctx.restore();

    // Screen space.
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    for structure in scene.structures {
        draw_structure(ctx, scene, icons, structure);
    }
    for client in scene.clients {
        draw_client(ctx, scene, icons, client);
    }
    for zone in scene.zones {
        draw_zone(ctx, scene, icons, zone);
    }
    if let Some(target) = scene.go_to_target {
        let p = scene.screen(target);
        let (w, h) = scene.icon_size(&icons.marker_active, 7.0);
        draw_icon(ctx, &icons.marker_active, p.0 - w / 2.0, p.1 - h, w, h);
    }
}
