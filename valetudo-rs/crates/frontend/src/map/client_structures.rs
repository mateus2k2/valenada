//! The structures the map editors let the user place, move and delete (the
//! original's `structures/client_structures`, apart from the cleaning zone
//! and go-to target of the live map, which live in `zones.rs`):
//!
//! - lines: cutting line, virtual wall, threshold, curtain;
//! - axis-aligned areas: no-go and no-mop;
//! - the ramp, a rectangle that can also be rotated.
//!
//! Structure coordinates are map pixels; taps and drags come in canvas
//! pixels together with the view transform. Also here: how the editors load
//! their structures from a map and the request bodies they save.

use super::structures::{cm_to_pixels, pixels_to_cm, Point};
use super::transform::{js_round, ViewTransform};
use crate::api::types::{
    CombinedVirtualRestrictionsUpdateRequestParameters, LinePoints, ValetudoMapAnnotation,
    ValetudoMapAnnotationType, ValetudoRestrictedZone, ValetudoRestrictedZoneType,
    ValetudoVirtualWall, ZonePoints,
};
use valetudo_types::map::{entity_type, MapEntity, ValetudoMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    CuttingLine,
    VirtualWall,
    Threshold,
    Curtain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaKind {
    NoGo,
    NoMop,
}

/// Which editor a structure belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    CuttingLine,
    VirtualRestrictions,
    Annotations,
}

/// Half the edge length of the square hit boxes around the handles, and
/// half the width of the band around a line, in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitBoxes {
    pub delete: f64,
    pub move_: f64,
    pub scale: f64,
    pub rotate: f64,
    pub line: f64,
}

/// What a structure made of a tap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TapOutcome {
    /// The structure took the tap; nothing else gets it.
    pub stop: bool,
    /// Its delete handle was hit.
    pub delete: bool,
    /// It changed (lost focus) although it did not take the tap.
    pub redraw: bool,
}

impl TapOutcome {
    const IGNORED: Self = Self {
        stop: false,
        delete: false,
        redraw: false,
    };
    const TAKEN: Self = Self {
        stop: true,
        delete: false,
        redraw: false,
    };
    const DELETE: Self = Self {
        stop: true,
        delete: true,
        redraw: false,
    };
    const UNFOCUSED: Self = Self {
        stop: false,
        delete: false,
        redraw: true,
    };
}

fn inside_box(p: Point, top_left: Point, bottom_right: Point) -> bool {
    p.0 >= top_left.0 && p.0 <= bottom_right.0 && p.1 >= top_left.1 && p.1 <= bottom_right.1
}

fn around(p: Point, center: Point, padding: f64) -> bool {
    inside_box(
        p,
        (center.0 - padding, center.1 - padding),
        (center.0 + padding, center.1 + padding),
    )
}

/// Even-odd point in polygon test.
pub fn inside_polygon(point: Point, polygon: &[Point]) -> bool {
    let mut inside = false;
    let mut j = polygon.len().wrapping_sub(1);
    for i in 0..polygon.len() {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        if (yi > point.1) != (yj > point.1) && point.0 < (xj - xi) * (point.1 - yi) / (yj - yi) + xi
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn screen(view: &ViewTransform, p: Point) -> Point {
    view.to_screen(p.0, p.1)
}

/// How far a drag step moved, in map pixels, and where it ended.
fn map_delta(last: Point, current: Point, view: &ViewTransform) -> (f64, f64, Point) {
    let last_map = view.to_map(last.0, last.1);
    let current_map = view.to_map(current.0, current.1);
    (
        current_map.0 - last_map.0,
        current_map.1 - last_map.1,
        current_map,
    )
}

fn shift(p: &mut Point, dx: f64, dy: f64) {
    p.0 += dx;
    p.1 += dy;
}

/// A line from `a` (which carries the delete handle) to `b` (the move
/// handle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub kind: LineKind,
    pub a: Point,
    pub b: Point,
    pub active: bool,
    pub resizing: bool,
}

impl Line {
    pub fn new(kind: LineKind, a: Point, b: Point, active: bool) -> Self {
        Self {
            kind,
            a,
            b,
            active,
            resizing: false,
        }
    }

    /// Whether a canvas point lies in the band around the line. The original
    /// rotates the point into a frame in which the line is vertical and
    /// tests a box there; this is the same test written with projections.
    fn hit(&self, point: Point, view: &ViewTransform, padding: f64) -> bool {
        let (p0, p1) = (screen(view, self.a), screen(view, self.b));
        let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
        let length = dx.hypot(dy);
        // A line without length has no direction; the original's rotation
        // is the identity then.
        let (ux, uy) = if length > 0.0 {
            (dx / length, dy / length)
        } else {
            (0.0, 1.0)
        };
        let (rx, ry) = (point.0 - p0.0, point.1 - p0.1);
        let along = rx * ux + ry * uy;
        let across = rx * uy - ry * ux;
        (0.0..=length).contains(&along) && across.abs() <= padding
    }

    fn tap(&mut self, point: Point, view: &ViewTransform, boxes: &HitBoxes) -> TapOutcome {
        if self.active && around(point, screen(view, self.a), boxes.delete) {
            TapOutcome::DELETE
        } else if self.hit(point, view, boxes.line) {
            self.active = true;
            TapOutcome::TAKEN
        } else if self.active {
            self.active = false;
            TapOutcome::UNFOCUSED
        } else {
            TapOutcome::IGNORED
        }
    }

    fn translate(
        &mut self,
        last: Point,
        current: Point,
        view: &ViewTransform,
        boxes: &HitBoxes,
    ) -> bool {
        if !self.active {
            return false;
        }
        if !self.resizing && around(last, screen(view, self.b), boxes.move_) {
            self.resizing = true;
        }
        let (dx, dy, _) = map_delta(last, current, view);
        if self.resizing {
            shift(&mut self.b, dx, dy);
            true
        } else if self.hit(last, view, boxes.line) {
            shift(&mut self.a, dx, dy);
            shift(&mut self.b, dx, dy);
            true
        } else {
            false
        }
    }

    /// After a drag: the start snaps to whole pixels, the length to whole
    /// pixels and the angle to steps of 5 degrees. A line shorter than one
    /// pixel is stretched first so that it stays editable.
    fn post_process(&mut self) {
        self.resizing = false;
        self.a = (js_round(self.a.0), js_round(self.a.1));
        loop {
            let delta_x = (self.a.0 - self.b.0).abs();
            let delta_y = (self.a.1 - self.b.1).abs();
            let distance = delta_x.hypot(delta_y);
            if distance < 1.0 {
                if self.a == self.b {
                    self.b.0 += 1.0;
                    self.b.1 += 1.0;
                } else {
                    if self.a.0 > self.b.0 {
                        self.b.0 -= 1.0;
                    } else if self.a.0 < self.b.0 {
                        self.b.0 += 1.0;
                    }
                    if self.a.1 > self.b.1 {
                        self.b.1 -= 1.0;
                    } else if self.a.1 < self.b.1 {
                        self.b.1 += 1.0;
                    }
                }
                continue;
            }
            let angle = delta_y.atan2(delta_x).to_degrees();
            let snapped = (js_round(angle / 5.0) * 5.0).to_radians();
            let length = js_round(distance);
            let mut x_offset = length * snapped.cos();
            let mut y_offset = length * snapped.sin();
            if self.a.0 > self.b.0 {
                x_offset = -x_offset;
            }
            if self.a.1 > self.b.1 {
                y_offset = -y_offset;
            }
            self.b = (self.a.0 + x_offset, self.a.1 + y_offset);
            return;
        }
    }
}

/// A no-go or no-mop area. `corners[0]` carries the delete handle,
/// `corners[2]` the resize handle; the editor keeps it axis-aligned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub kind: AreaKind,
    pub corners: [Point; 4],
    pub active: bool,
    pub resizing: bool,
}

impl Area {
    pub fn new(kind: AreaKind, corners: [Point; 4], active: bool) -> Self {
        Self {
            kind,
            corners,
            active,
            resizing: false,
        }
    }

    fn tap(&mut self, point: Point, view: &ViewTransform, boxes: &HitBoxes) -> TapOutcome {
        let p0 = screen(view, self.corners[0]);
        let p2 = screen(view, self.corners[2]);
        if self.active && around(point, p0, boxes.delete) {
            TapOutcome::DELETE
        } else if inside_box(point, p0, p2) {
            self.active = true;
            TapOutcome::TAKEN
        } else if self.active {
            self.active = false;
            TapOutcome::UNFOCUSED
        } else {
            TapOutcome::IGNORED
        }
    }

    fn translate(
        &mut self,
        last: Point,
        current: Point,
        view: &ViewTransform,
        pixel_size: i64,
        boxes: &HitBoxes,
    ) -> bool {
        if !self.active {
            return false;
        }
        let p0 = screen(view, self.corners[0]);
        let p2 = screen(view, self.corners[2]);
        if !self.resizing && around(last, p2, boxes.scale) {
            self.resizing = true;
        }
        let (dx, dy, current_map) = map_delta(last, current, view);
        let min = pixel_size as f64;
        let c = &mut self.corners;
        if self.resizing {
            if current_map.0 > c[0].0 + min && c[1].0 + dx > c[0].0 + min {
                c[1].0 += dx;
                c[2].0 += dx;
            }
            if current_map.1 > c[0].1 + min && c[2].1 + dy > c[0].1 + min {
                c[2].1 += dy;
                c[3].1 += dy;
            }
            true
        } else if inside_box(last, p0, p2) {
            for corner in c.iter_mut() {
                shift(corner, dx, dy);
            }
            true
        } else {
            self.active = false;
            false
        }
    }

    fn post_process(&mut self) {
        self.resizing = false;
        for corner in &mut self.corners {
            *corner = (js_round(corner.0), js_round(corner.1));
        }
    }
}

/// A ramp: a rectangle at any angle. `corners[0]` carries the delete
/// handle, `corners[1]` the rotate handle, `corners[2]` the resize handle.
/// The edge from corner 0 to corner 1 is the top of the ramp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    pub corners: [Point; 4],
    pub active: bool,
    pub resizing: bool,
    pub rotating: bool,
}

fn rotate_around(p: Point, center: Point, angle: f64) -> Point {
    let (sin, cos) = angle.sin_cos();
    let (dx, dy) = (p.0 - center.0, p.1 - center.1);
    (
        center.0 + (dx * cos - dy * sin),
        center.1 + (dx * sin + dy * cos),
    )
}

impl Ramp {
    pub fn new(corners: [Point; 4], active: bool) -> Self {
        Self {
            corners,
            active,
            resizing: false,
            rotating: false,
        }
    }

    fn centroid(&self) -> Point {
        let c = &self.corners;
        (
            (c[0].0 + c[1].0 + c[2].0 + c[3].0) / 4.0,
            (c[0].1 + c[1].1 + c[2].1 + c[3].1) / 4.0,
        )
    }

    fn on_screen(&self, view: &ViewTransform) -> [Point; 4] {
        self.corners.map(|c| screen(view, c))
    }

    fn tap(&mut self, point: Point, view: &ViewTransform, boxes: &HitBoxes) -> TapOutcome {
        let p = self.on_screen(view);
        if self.active {
            if around(point, p[0], boxes.delete) {
                return TapOutcome::DELETE;
            }
            if around(point, p[1], boxes.rotate) || around(point, p[2], boxes.scale) {
                return TapOutcome::TAKEN;
            }
        }
        if inside_polygon(point, &p) {
            self.active = true;
            TapOutcome {
                stop: true,
                delete: false,
                redraw: true,
            }
        } else if self.active {
            self.active = false;
            TapOutcome::UNFOCUSED
        } else {
            TapOutcome::IGNORED
        }
    }

    fn translate(
        &mut self,
        last: Point,
        current: Point,
        view: &ViewTransform,
        boxes: &HitBoxes,
    ) -> bool {
        if !self.active {
            return false;
        }
        let p = self.on_screen(view);
        if !self.resizing && !self.rotating {
            if around(last, p[2], boxes.scale) {
                self.resizing = true;
            } else if around(last, p[1], boxes.rotate) {
                self.rotating = true;
            }
        }
        let (dx, dy, current_map) = map_delta(last, current, view);
        if self.rotating {
            let centroid = self.centroid();
            let center = screen(view, centroid);
            let angle_last = (last.1 - center.1).atan2(last.0 - center.0);
            let angle_current = (current.1 - center.1).atan2(current.0 - center.0);
            let delta = angle_current - angle_last;
            self.corners = self.corners.map(|c| rotate_around(c, centroid, delta));
            true
        } else if self.resizing {
            let c = &mut self.corners;
            let (wx, wy) = (c[1].0 - c[0].0, c[1].1 - c[0].1);
            let width = wx.hypot(wy);
            if width < 0.001 {
                return true;
            }
            let (ux, uy) = (wx / width, wy / width);
            let (hx, hy) = (c[3].0 - c[0].0, c[3].1 - c[0].1);
            let height = hx.hypot(hy);
            let (vx, vy) = if height < 0.001 {
                (-uy, ux)
            } else {
                (hx / height, hy / height)
            };
            let (mx, my) = (current_map.0 - c[0].0, current_map.1 - c[0].1);
            let new_width = (mx * ux + my * uy).max(5.0);
            let new_height = (mx * vx + my * vy).max(5.0);
            c[1] = (c[0].0 + new_width * ux, c[0].1 + new_width * uy);
            c[3] = (c[0].0 + new_height * vx, c[0].1 + new_height * vy);
            c[2] = (
                c[0].0 + new_width * ux + new_height * vx,
                c[0].1 + new_width * uy + new_height * vy,
            );
            true
        } else if inside_polygon(last, &p) {
            for corner in &mut self.corners {
                shift(corner, dx, dy);
            }
            true
        } else {
            false
        }
    }

    /// After a drag: makes the shape a proper rectangle again, with whole
    /// pixel width and height, the angle in steps of 5 degrees and the
    /// (unrotated) top left corner on a whole pixel.
    fn post_process(&mut self) {
        self.rotating = false;
        self.resizing = false;
        let c = &self.corners;
        let (cx, cy) = self.centroid();
        let dist = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1);
        let width = (dist(c[1], c[0]) + dist(c[2], c[3])) / 2.0;
        let height = (dist(c[3], c[0]) + dist(c[2], c[1])) / 2.0;
        let angle = (c[1].1 - c[0].1).atan2(c[1].0 - c[0].0).to_degrees();
        let angle = (js_round(angle / 5.0) * 5.0).to_radians();
        let (half_w, half_h) = (js_round(width) / 2.0, js_round(height) / 2.0);
        let center = (
            js_round(cx - half_w) + half_w,
            js_round(cy - half_h) + half_h,
        );
        let (sin, cos) = angle.sin_cos();
        let corner = |u: f64, v: f64| {
            (
                center.0 + (u * cos - v * sin),
                center.1 + (u * sin + v * cos),
            )
        };
        self.corners = [
            corner(-half_w, -half_h),
            corner(half_w, -half_h),
            corner(half_w, half_h),
            corner(-half_w, half_h),
        ];
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClientStructure {
    Line(Line),
    Area(Area),
    Ramp(Ramp),
}

impl ClientStructure {
    /// A new, active line across the given point (the centre of the view).
    pub fn new_line(kind: LineKind, center: Point) -> Self {
        let half = match kind {
            LineKind::CuttingLine | LineKind::VirtualWall => 15.0,
            LineKind::Threshold | LineKind::Curtain => 10.0,
        };
        Self::Line(Line::new(
            kind,
            (center.0 - half, center.1 - half),
            (center.0 + half, center.1 + half),
            true,
        ))
    }

    fn square(center: Point, half: f64) -> [Point; 4] {
        [
            (center.0 - half, center.1 - half),
            (center.0 + half, center.1 - half),
            (center.0 + half, center.1 + half),
            (center.0 - half, center.1 + half),
        ]
    }

    /// A new, active 30x30 pixel area around the given point.
    pub fn new_area(kind: AreaKind, center: Point) -> Self {
        Self::Area(Area::new(kind, Self::square(center, 15.0), true))
    }

    /// A new, active 10x10 pixel ramp around the given point.
    pub fn new_ramp(center: Point) -> Self {
        Self::Ramp(Ramp::new(Self::square(center, 5.0), true))
    }

    pub fn group(&self) -> Group {
        match self {
            Self::Line(Line {
                kind: LineKind::CuttingLine,
                ..
            }) => Group::CuttingLine,
            Self::Line(Line {
                kind: LineKind::VirtualWall,
                ..
            })
            | Self::Area(_) => Group::VirtualRestrictions,
            Self::Line(_) | Self::Ramp(_) => Group::Annotations,
        }
    }

    pub fn is_active(&self) -> bool {
        match self {
            Self::Line(s) => s.active,
            Self::Area(s) => s.active,
            Self::Ramp(s) => s.active,
        }
    }

    fn deactivate(&mut self) {
        match self {
            Self::Line(s) => s.active = false,
            Self::Area(s) => s.active = false,
            Self::Ramp(s) => s.active = false,
        }
    }

    /// A tap at `point` (canvas pixels).
    pub fn tap(&mut self, point: Point, view: &ViewTransform, boxes: &HitBoxes) -> TapOutcome {
        match self {
            Self::Line(s) => s.tap(point, view, boxes),
            Self::Area(s) => s.tap(point, view, boxes),
            Self::Ramp(s) => s.tap(point, view, boxes),
        }
    }

    /// A drag step from `last` to `current` (canvas pixels). Returns whether
    /// the structure used it; otherwise the map is panned.
    pub fn translate(
        &mut self,
        last: Point,
        current: Point,
        view: &ViewTransform,
        pixel_size: i64,
        boxes: &HitBoxes,
    ) -> bool {
        match self {
            Self::Line(s) => s.translate(last, current, view, boxes),
            Self::Area(s) => s.translate(last, current, view, pixel_size, boxes),
            Self::Ramp(s) => s.translate(last, current, view, boxes),
        }
    }

    /// Called when a drag ends: snapping.
    pub fn post_process(&mut self) {
        match self {
            Self::Line(s) => s.post_process(),
            Self::Area(s) => s.post_process(),
            Self::Ramp(s) => s.post_process(),
        }
    }
}

/// Offers a tap to the structures in order (the original's
/// `BaseMap.onTap`). Returns whether one of them took it; if none did, all
/// of them lose focus. `changed` reports whether anything needs redrawing.
pub fn tap_structures(
    structures: &mut Vec<ClientStructure>,
    point: Point,
    view: &ViewTransform,
    boxes: &HitBoxes,
    changed: &mut bool,
) -> bool {
    for index in 0..structures.len() {
        let outcome = structures[index].tap(point, view, boxes);
        *changed |= outcome.redraw;
        if outcome.stop {
            if outcome.delete {
                structures.remove(index);
            }
            *changed = true;
            return true;
        }
    }
    for structure in structures.iter_mut() {
        if structure.is_active() {
            *changed = true;
        }
        structure.deactivate();
    }
    false
}

/// Offers a drag step to the structures in order; the first that uses it
/// wins.
pub fn translate_structures(
    structures: &mut [ClientStructure],
    last: Point,
    current: Point,
    view: &ViewTransform,
    pixel_size: i64,
    boxes: &HitBoxes,
) -> bool {
    structures
        .iter_mut()
        .any(|s| s.translate(last, current, view, pixel_size, boxes))
}

/// Removes the structures of a group.
pub fn remove_group(structures: &mut Vec<ClientStructure>, group: Group) {
    structures.retain(|s| s.group() != group);
}

/// The cutting line, if there is one.
pub fn cutting_line(structures: &[ClientStructure]) -> Option<&Line> {
    structures.iter().find_map(|s| match s {
        ClientStructure::Line(line) if line.kind == LineKind::CuttingLine => Some(line),
        _ => None,
    })
}

pub fn count_lines(structures: &[ClientStructure], kind: LineKind) -> usize {
    structures
        .iter()
        .filter(|s| matches!(s, ClientStructure::Line(l) if l.kind == kind))
        .count()
}

pub fn count_areas(structures: &[ClientStructure], kind: AreaKind) -> usize {
    structures
        .iter()
        .filter(|s| matches!(s, ClientStructure::Area(a) if a.kind == kind))
        .count()
}

pub fn count_ramps(structures: &[ClientStructure]) -> usize {
    structures
        .iter()
        .filter(|s| matches!(s, ClientStructure::Ramp(_)))
        .count()
}

fn entity_point(entity: &MapEntity, index: usize, pixel_size: i64) -> Option<Point> {
    let x = *entity.points.get(index * 2)?;
    let y = *entity.points.get(index * 2 + 1)?;
    Some(cm_to_pixels(x as f64, y as f64, pixel_size))
}

fn entity_quad(entity: &MapEntity, pixel_size: i64) -> Option<[Point; 4]> {
    Some([
        entity_point(entity, 0, pixel_size)?,
        entity_point(entity, 1, pixel_size)?,
        entity_point(entity, 2, pixel_size)?,
        entity_point(entity, 3, pixel_size)?,
    ])
}

fn structures_from_map(
    map: &ValetudoMap,
    convert: impl Fn(&MapEntity) -> Option<ClientStructure>,
) -> Vec<ClientStructure> {
    map.entities.iter().filter_map(convert).collect()
}

/// The virtual walls and restricted areas of a map as (inactive) editor
/// structures, in the order of the map data.
pub fn restrictions_from_map(map: &ValetudoMap) -> Vec<ClientStructure> {
    let size = map.pixel_size;
    structures_from_map(map, |e| {
        Some(match e.type_.as_str() {
            entity_type::VIRTUAL_WALL => ClientStructure::Line(Line::new(
                LineKind::VirtualWall,
                entity_point(e, 0, size)?,
                entity_point(e, 1, size)?,
                false,
            )),
            entity_type::NO_GO_AREA => {
                ClientStructure::Area(Area::new(AreaKind::NoGo, entity_quad(e, size)?, false))
            }
            entity_type::NO_MOP_AREA => {
                ClientStructure::Area(Area::new(AreaKind::NoMop, entity_quad(e, size)?, false))
            }
            _ => return None,
        })
    })
}

/// The thresholds, curtains and ramps of a map as (inactive) editor
/// structures, in the order of the map data.
pub fn annotations_from_map(map: &ValetudoMap) -> Vec<ClientStructure> {
    let size = map.pixel_size;
    structures_from_map(map, |e| {
        let line = |kind| {
            Some(ClientStructure::Line(Line::new(
                kind,
                entity_point(e, 0, size)?,
                entity_point(e, 1, size)?,
                false,
            )))
        };
        match e.type_.as_str() {
            entity_type::THRESHOLD => line(LineKind::Threshold),
            entity_type::CURTAIN => line(LineKind::Curtain),
            entity_type::RAMP => Some(ClientStructure::Ramp(Ramp::new(
                entity_quad(e, size)?,
                false,
            ))),
            _ => None,
        }
    })
}

/// Map pixels to the centimetres the API wants (floored, as the original's
/// `convertPixelCoordinatesToCMSpace`).
pub fn to_api_point(p: Point, pixel_size: i64) -> crate::api::types::Point {
    let (x, y) = pixels_to_cm(p.0, p.1, pixel_size);
    crate::api::types::Point { x, y }
}

/// The body the virtual restrictions editor saves: all walls, then the
/// no-go areas followed by the no-mop areas.
pub fn restrictions_payload(
    structures: &[ClientStructure],
    pixel_size: i64,
) -> CombinedVirtualRestrictionsUpdateRequestParameters {
    let point = |p| to_api_point(p, pixel_size);
    let virtual_walls = structures
        .iter()
        .filter_map(|s| match s {
            ClientStructure::Line(l) if l.kind == LineKind::VirtualWall => {
                Some(ValetudoVirtualWall {
                    points: LinePoints {
                        p_a: point(l.a),
                        p_b: point(l.b),
                    },
                })
            }
            _ => None,
        })
        .collect();
    let zones_of = |kind: AreaKind, type_: ValetudoRestrictedZoneType| {
        structures.iter().filter_map(move |s| match s {
            ClientStructure::Area(a) if a.kind == kind => Some(ValetudoRestrictedZone {
                type_,
                points: ZonePoints {
                    p_a: to_api_point(a.corners[0], pixel_size),
                    p_b: to_api_point(a.corners[1], pixel_size),
                    p_c: to_api_point(a.corners[2], pixel_size),
                    p_d: to_api_point(a.corners[3], pixel_size),
                },
            }),
            _ => None,
        })
    };
    let restricted_zones = zones_of(AreaKind::NoGo, ValetudoRestrictedZoneType::Regular)
        .chain(zones_of(AreaKind::NoMop, ValetudoRestrictedZoneType::Mop))
        .collect();
    CombinedVirtualRestrictionsUpdateRequestParameters {
        virtual_walls,
        restricted_zones,
    }
}

/// The body the annotations editor saves: thresholds, curtains, ramps.
pub fn annotations_payload(
    structures: &[ClientStructure],
    pixel_size: i64,
) -> Vec<ValetudoMapAnnotation> {
    let point = |p| to_api_point(p, pixel_size);
    let lines_of = |kind: LineKind, type_: ValetudoMapAnnotationType| {
        structures.iter().filter_map(move |s| match s {
            ClientStructure::Line(l) if l.kind == kind => Some(ValetudoMapAnnotation {
                type_,
                points: vec![to_api_point(l.a, pixel_size), to_api_point(l.b, pixel_size)],
            }),
            _ => None,
        })
    };
    let ramps = structures.iter().filter_map(|s| match s {
        ClientStructure::Ramp(r) => Some(ValetudoMapAnnotation {
            type_: ValetudoMapAnnotationType::Ramp,
            points: r.corners.iter().map(|c| point(*c)).collect(),
        }),
        _ => None,
    });
    lines_of(LineKind::Threshold, ValetudoMapAnnotationType::Threshold)
        .chain(lines_of(
            LineKind::Curtain,
            ValetudoMapAnnotationType::Curtain,
        ))
        .chain(ramps)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use valetudo_types::map::{EntityClass, MapSize};
    use valetudo_types::MetaData;

    /// 2 canvas pixels per map pixel, shifted by (10, 20).
    const VIEW: ViewTransform = ViewTransform {
        scale: 2.0,
        tx: 10.0,
        ty: 20.0,
    };
    const BOXES: HitBoxes = HitBoxes {
        delete: 8.0,
        move_: 8.0,
        scale: 8.0,
        rotate: 8.0,
        line: 6.0,
    };

    fn close(a: Point, b: Point) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    fn line(a: Point, b: Point, active: bool) -> Line {
        Line::new(LineKind::VirtualWall, a, b, active)
    }

    #[test]
    fn line_hit_band_follows_the_line_at_any_angle() {
        // Diagonal: on screen from (30, 60) to (70, 100).
        let l = line((10.0, 20.0), (30.0, 40.0), false);
        assert!(l.hit((50.0, 80.0), &VIEW, 6.0));
        // 4 px off the line, perpendicular.
        assert!(l.hit((53.0, 77.0), &VIEW, 6.0));
        // 10 px off.
        assert!(!l.hit((57.0, 73.0), &VIEW, 6.0));
        // Beyond either end, even though on the line's extension.
        assert!(!l.hit((28.0, 58.0), &VIEW, 6.0));
        assert!(!l.hit((72.0, 102.0), &VIEW, 6.0));
        // Horizontal and reversed lines work the same.
        let l = line((30.0, 20.0), (10.0, 20.0), false);
        assert!(l.hit((50.0, 65.0), &VIEW, 6.0));
        assert!(!l.hit((50.0, 67.0), &VIEW, 6.0));
        assert!(!l.hit((75.0, 60.0), &VIEW, 6.0));
    }

    #[test]
    fn line_taps() {
        let mut l = line((10.0, 20.0), (30.0, 20.0), false);
        // The delete handle only exists while active: this is a plain hit.
        assert_eq!(l.tap((30.0, 60.0), &VIEW, &BOXES), TapOutcome::TAKEN);
        assert!(l.active);
        assert_eq!(l.tap((24.0, 55.0), &VIEW, &BOXES), TapOutcome::DELETE);
        assert_eq!(l.tap((300.0, 300.0), &VIEW, &BOXES), TapOutcome::UNFOCUSED);
        assert!(!l.active);
        assert_eq!(l.tap((300.0, 300.0), &VIEW, &BOXES), TapOutcome::IGNORED);
        // Inactive: the spot next to the start that deleted before is
        // outside the band and does nothing.
        assert_eq!(l.tap((24.0, 55.0), &VIEW, &BOXES), TapOutcome::IGNORED);
    }

    #[test]
    fn line_dragging_moves_or_reshapes() {
        let mut l = line((10.0, 20.0), (30.0, 20.0), false);
        // Inactive lines ignore drags.
        assert!(!l.translate((50.0, 60.0), (54.0, 60.0), &VIEW, &BOXES));
        l.active = true;
        // On the body: both ends move (4 canvas px = 2 map px).
        assert!(l.translate((50.0, 60.0), (54.0, 66.0), &VIEW, &BOXES));
        assert_eq!((l.a, l.b), ((12.0, 23.0), (32.0, 23.0)));
        // On the end handle (screen 74, 66): only the end moves, and keeps
        // moving although the pointer leaves the handle.
        assert!(l.translate((74.0, 66.0), (74.0, 86.0), &VIEW, &BOXES));
        assert!(l.resizing);
        assert!(l.translate((174.0, 186.0), (176.0, 186.0), &VIEW, &BOXES));
        assert_eq!((l.a, l.b), ((12.0, 23.0), (33.0, 33.0)));
        l.post_process();
        assert!(!l.resizing);
        // Elsewhere: not used, but the line stays active (unlike areas).
        assert!(!l.translate((300.0, 300.0), (310.0, 300.0), &VIEW, &BOXES));
        assert!(l.active);
    }

    #[test]
    fn line_snapping() {
        // Length 21.4, angle 25.1 degrees: snaps to 21 at 25 degrees.
        let mut l = line((12.4, 22.6), (31.4, 32.1), true);
        l.post_process();
        assert_eq!(l.a, (12.0, 23.0));
        let length = (l.b.0 - l.a.0).hypot(l.b.1 - l.a.1);
        let angle = (l.b.1 - l.a.1).atan2(l.b.0 - l.a.0).to_degrees();
        assert!((length - 21.0).abs() < 1e-9, "{length}");
        assert!((angle - 25.0).abs() < 1e-9, "{angle}");

        // The direction is kept in all four quadrants.
        let mut l = line((10.0, 10.0), (0.2, 19.9), true);
        l.post_process();
        assert!(close(
            l.b,
            (
                10.0 - 14.0 * 45f64.to_radians().cos(),
                10.0 + 14.0 * 45f64.to_radians().sin()
            )
        ));
        let mut l = line((10.0, 10.0), (10.0, 0.0), true);
        l.post_process();
        assert!(close(l.b, (10.0, 0.0)));

        // Too short to grab: stretched before snapping.
        let mut l = line((5.0, 5.0), (5.0, 5.0), true);
        l.post_process();
        assert!(close(
            l.b,
            (5.0 + 2f64.sqrt() / 2.0, 5.0 + 2f64.sqrt() / 2.0)
        ));
        let mut l = line((5.0, 5.0), (4.6, 5.0), true);
        l.post_process();
        assert!(close(l.b, (4.0, 5.0)), "{:?}", l.b);
    }

    fn area() -> Area {
        // On screen (30, 60) .. (70, 100).
        Area::new(
            AreaKind::NoGo,
            [(10.0, 20.0), (30.0, 20.0), (30.0, 40.0), (10.0, 40.0)],
            false,
        )
    }

    #[test]
    fn area_taps_and_drags() {
        let mut a = area();
        assert_eq!(a.tap((25.0, 55.0), &VIEW, &BOXES), TapOutcome::IGNORED);
        assert_eq!(a.tap((50.0, 80.0), &VIEW, &BOXES), TapOutcome::TAKEN);
        assert_eq!(a.tap((25.0, 55.0), &VIEW, &BOXES), TapOutcome::DELETE);

        // Move.
        assert!(a.translate((50.0, 80.0), (54.0, 82.0), &VIEW, 5, &BOXES));
        assert_eq!(
            a.corners,
            [(12.0, 21.0), (32.0, 21.0), (32.0, 41.0), (12.0, 41.0)]
        );
        // Resize from the bottom right handle (screen 74, 102).
        assert!(a.translate((74.0, 102.0), (84.0, 112.0), &VIEW, 5, &BOXES));
        assert!(a.resizing);
        assert_eq!(
            a.corners,
            [(12.0, 21.0), (37.0, 21.0), (37.0, 46.0), (12.0, 46.0)]
        );
        // Never smaller than the pixel size: x is refused, y still applies.
        assert!(a.translate((84.0, 112.0), (20.0, 110.0), &VIEW, 5, &BOXES));
        assert_eq!(a.corners[2], (37.0, 45.0));
        a.corners[2] = (36.6, 44.5);
        a.post_process();
        assert!(!a.resizing);
        assert_eq!(a.corners[2], (37.0, 45.0));
        // A drag elsewhere deactivates the area and pans the map.
        assert!(!a.translate((500.0, 500.0), (510.0, 500.0), &VIEW, 5, &BOXES));
        assert!(!a.active);
    }

    fn ramp() -> Ramp {
        // 20x10 map pixels; on screen (30, 60) .. (70, 80).
        Ramp::new(
            [(10.0, 20.0), (30.0, 20.0), (30.0, 30.0), (10.0, 30.0)],
            true,
        )
    }

    #[test]
    fn ramp_taps() {
        let mut r = ramp();
        assert_eq!(r.tap((30.0, 60.0), &VIEW, &BOXES), TapOutcome::DELETE);
        // The rotate and resize handles swallow taps.
        assert_eq!(r.tap((76.0, 58.0), &VIEW, &BOXES), TapOutcome::TAKEN);
        assert_eq!(r.tap((76.0, 84.0), &VIEW, &BOXES), TapOutcome::TAKEN);
        assert!(!r.tap((200.0, 200.0), &VIEW, &BOXES).stop);
        assert!(!r.active);
        // Inactive: handles do not exist, the body activates.
        assert_eq!(r.tap((76.0, 58.0), &VIEW, &BOXES), TapOutcome::IGNORED);
        let outcome = r.tap((50.0, 70.0), &VIEW, &BOXES);
        assert!(outcome.stop && outcome.redraw && r.active);
    }

    #[test]
    fn ramp_moves_resizes_and_rotates() {
        let mut r = ramp();
        assert!(r.translate((50.0, 70.0), (60.0, 70.0), &VIEW, &BOXES));
        assert_eq!(r.corners[0], (15.0, 20.0));
        assert!(!r.resizing && !r.rotating);

        // Resize: the handle is at corner 2, screen (80, 80). Dragging it to
        // map (45, 40) makes the ramp 30 wide and 20 high.
        assert!(r.translate((80.0, 80.0), (100.0, 100.0), &VIEW, &BOXES));
        assert!(r.resizing);
        assert_eq!(
            r.corners,
            [(15.0, 20.0), (45.0, 20.0), (45.0, 40.0), (15.0, 40.0)]
        );
        // Not smaller than 5x5.
        assert!(r.translate((100.0, 100.0), (0.0, 0.0), &VIEW, &BOXES));
        assert_eq!(r.corners[2], (20.0, 25.0));
        r.post_process();
        assert!(!r.resizing);

        // Rotate: a quarter turn around the centre, grabbed at corner 1.
        let mut r = ramp();
        let center = VIEW.to_screen(20.0, 25.0);
        let start = VIEW.to_screen(30.0, 20.0);
        let (dx, dy) = (start.0 - center.0, start.1 - center.1);
        let end = (center.0 - dy, center.1 + dx);
        assert!(r.translate(start, end, &VIEW, &BOXES));
        assert!(r.rotating);
        assert!(close(r.corners[0], (25.0, 15.0)), "{:?}", r.corners);
        assert!(close(r.corners[1], (25.0, 35.0)));
        assert!(close(r.corners[2], (15.0, 35.0)));
        r.post_process();
        assert!(!r.rotating);
        // Still 20 by 10, now standing upright.
        assert!(close(r.corners[0], (25.0, 15.0)), "{:?}", r.corners);
        assert!(close(r.corners[2], (15.0, 35.0)));

        // A drag outside does nothing and keeps the ramp active.
        let mut r = ramp();
        assert!(!r.translate((300.0, 300.0), (310.0, 300.0), &VIEW, &BOXES));
        assert!(r.active);
    }

    #[test]
    fn ramp_snapping() {
        // A slightly skewed, slightly rotated shape becomes a clean
        // rectangle at a multiple of 5 degrees.
        let mut r = Ramp::new(
            [(10.2, 20.1), (30.1, 22.0), (29.0, 32.2), (9.1, 30.0)],
            true,
        );
        r.post_process();
        let c = r.corners;
        let dist = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1);
        assert!((dist(c[0], c[1]) - 20.0).abs() < 1e-9);
        assert!((dist(c[1], c[2]) - 10.0).abs() < 1e-9);
        assert!((dist(c[0], c[2]) - dist(c[1], c[3])).abs() < 1e-9);
        let angle = (c[1].1 - c[0].1).atan2(c[1].0 - c[0].0).to_degrees();
        assert!((angle - 5.0).abs() < 1e-9, "{angle}");
        // The centre sits where an unrotated, pixel-aligned box has it.
        let center = ((c[0].0 + c[2].0) / 2.0, (c[0].1 + c[2].1) / 2.0);
        assert!(close(center, (20.0, 26.0)), "{center:?}");
    }

    #[test]
    fn taps_go_to_the_first_structure_that_wants_them() {
        let mut list = vec![
            ClientStructure::Area(area()),
            ClientStructure::Line(line((10.0, 20.0), (30.0, 40.0), true)),
        ];
        // Inside the area and on the line: the area is first.
        let mut changed = false;
        assert!(tap_structures(
            &mut list,
            (50.0, 80.0),
            &VIEW,
            &BOXES,
            &mut changed
        ));
        assert!(changed && list[0].is_active() && list[1].is_active());
        // Delete handle of the area.
        assert!(tap_structures(
            &mut list,
            (30.0, 60.0),
            &VIEW,
            &BOXES,
            &mut changed
        ));
        assert_eq!(list.len(), 1);
        // A tap on nothing unfocuses everything and falls through.
        let mut changed = false;
        assert!(!tap_structures(
            &mut list,
            (400.0, 400.0),
            &VIEW,
            &BOXES,
            &mut changed
        ));
        assert!(changed && !list[0].is_active());
        let mut changed = false;
        assert!(!tap_structures(
            &mut list,
            (400.0, 400.0),
            &VIEW,
            &BOXES,
            &mut changed
        ));
        assert!(!changed);
    }

    #[test]
    fn new_structures_surround_the_view_centre() {
        let ClientStructure::Line(l) =
            ClientStructure::new_line(LineKind::CuttingLine, (100.0, 50.0))
        else {
            panic!()
        };
        assert_eq!((l.a, l.b, l.active), ((85.0, 35.0), (115.0, 65.0), true));
        let ClientStructure::Line(l) = ClientStructure::new_line(LineKind::Curtain, (100.0, 50.0))
        else {
            panic!()
        };
        assert_eq!((l.a, l.b), ((90.0, 40.0), (110.0, 60.0)));
        let ClientStructure::Area(a) = ClientStructure::new_area(AreaKind::NoMop, (100.0, 50.0))
        else {
            panic!()
        };
        assert_eq!(
            a.corners,
            [(85.0, 35.0), (115.0, 35.0), (115.0, 65.0), (85.0, 65.0)]
        );
        let ClientStructure::Ramp(r) = ClientStructure::new_ramp((100.0, 50.0)) else {
            panic!()
        };
        assert_eq!(r.corners[0], (95.0, 45.0));
        assert_eq!(r.corners[2], (105.0, 55.0));
        assert_eq!(
            ClientStructure::new_ramp((0.0, 0.0)).group(),
            Group::Annotations
        );
        assert_eq!(
            ClientStructure::new_line(LineKind::Threshold, (0.0, 0.0)).group(),
            Group::Annotations
        );
        assert_eq!(
            ClientStructure::new_line(LineKind::VirtualWall, (0.0, 0.0)).group(),
            Group::VirtualRestrictions
        );
        assert_eq!(
            ClientStructure::new_line(LineKind::CuttingLine, (0.0, 0.0)).group(),
            Group::CuttingLine
        );
    }

    fn entity(class: EntityClass, type_: &str, points: &[i64]) -> MapEntity {
        MapEntity::new(class, type_, points.to_vec(), MetaData::new()).unwrap()
    }

    fn map(entities: Vec<MapEntity>) -> ValetudoMap {
        ValetudoMap::new(
            MetaData::new(),
            MapSize { x: 5000, y: 5000 },
            5,
            vec![],
            entities,
            "nonce".into(),
        )
    }

    fn sample_map() -> ValetudoMap {
        map(vec![
            entity(
                EntityClass::Polygon,
                "no_mop_area",
                &[100, 100, 200, 100, 200, 200, 100, 200],
            ),
            entity(EntityClass::Line, "virtual_wall", &[1052, 999, 1500, 1203]),
            entity(
                EntityClass::Polygon,
                "no_go_area",
                &[300, 300, 400, 300, 400, 400, 300, 400],
            ),
            entity(EntityClass::Line, "threshold", &[10, 10, 110, 10]),
            entity(EntityClass::Line, "curtain", &[20, 20, 20, 120]),
            entity(
                EntityClass::Polygon,
                "ramp",
                &[500, 500, 600, 500, 600, 550, 500, 550],
            ),
            // Broken data is skipped.
            entity(EntityClass::Polygon, "no_go_area", &[1, 2, 3, 4]),
            entity(EntityClass::Point, "robot_position", &[50, 50]),
        ])
    }

    #[test]
    fn structures_are_loaded_from_the_map() {
        let m = sample_map();
        let restrictions = restrictions_from_map(&m);
        assert_eq!(restrictions.len(), 3);
        assert!(restrictions.iter().all(|s| !s.is_active()));
        assert!(matches!(restrictions[0], ClientStructure::Area(a) if a.kind == AreaKind::NoMop));
        // Centimetres are floored to map pixels.
        assert_eq!(
            restrictions[1],
            ClientStructure::Line(line((210.0, 199.0), (300.0, 240.0), false))
        );
        assert_eq!(count_areas(&restrictions, AreaKind::NoGo), 1);
        assert_eq!(count_lines(&restrictions, LineKind::VirtualWall), 1);

        let annotations = annotations_from_map(&m);
        assert_eq!(annotations.len(), 3);
        assert_eq!(count_lines(&annotations, LineKind::Threshold), 1);
        assert_eq!(count_lines(&annotations, LineKind::Curtain), 1);
        assert_eq!(count_ramps(&annotations), 1);

        let mut all = restrictions;
        all.extend(annotations);
        all.push(ClientStructure::new_line(LineKind::CuttingLine, (0.0, 0.0)));
        assert!(cutting_line(&all).is_some());
        remove_group(&mut all, Group::VirtualRestrictions);
        assert_eq!(all.len(), 4);
        remove_group(&mut all, Group::CuttingLine);
        assert!(cutting_line(&all).is_none());
    }

    #[test]
    fn restrictions_payload_matches_the_original() {
        let mut list = restrictions_from_map(&sample_map());
        // A wall whose end is off the pixel grid after angle snapping.
        list.push(ClientStructure::Line(line(
            (10.0, 10.0),
            (10.0 + 14.0 * 45f64.to_radians().cos(), 20.9),
            true,
        )));
        let body = serde_json::to_value(restrictions_payload(&list, 5)).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "virtualWalls": [
                    {"points": {"pA": {"x": 1050.0, "y": 995.0}, "pB": {"x": 1500.0, "y": 1200.0}}},
                    // floor(19.899.. * 5) and floor(20.9 * 5)
                    {"points": {"pA": {"x": 50.0, "y": 50.0}, "pB": {"x": 99.0, "y": 104.0}}},
                ],
                // No-go areas first, then no-mop, whatever the map order.
                "restrictedZones": [
                    {"type": "regular", "points": {
                        "pA": {"x": 300.0, "y": 300.0}, "pB": {"x": 400.0, "y": 300.0},
                        "pC": {"x": 400.0, "y": 400.0}, "pD": {"x": 300.0, "y": 400.0}}},
                    {"type": "mop", "points": {
                        "pA": {"x": 100.0, "y": 100.0}, "pB": {"x": 200.0, "y": 100.0},
                        "pC": {"x": 200.0, "y": 200.0}, "pD": {"x": 100.0, "y": 200.0}}},
                ],
            })
        );
        // Nothing left: empty lists, not missing keys.
        let body = serde_json::to_value(restrictions_payload(&[], 5)).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"virtualWalls": [], "restrictedZones": []})
        );
    }

    #[test]
    fn annotations_payload_matches_the_original() {
        let mut list = annotations_from_map(&sample_map());
        // Listed by type, not by position in the list.
        list.insert(0, ClientStructure::new_ramp((10.0, 10.0)));
        let body = serde_json::to_value(annotations_payload(&list, 5)).unwrap();
        assert_eq!(
            body,
            serde_json::json!([
                {"type": "threshold", "points": [{"x": 10.0, "y": 10.0}, {"x": 110.0, "y": 10.0}]},
                {"type": "curtain", "points": [{"x": 20.0, "y": 20.0}, {"x": 20.0, "y": 120.0}]},
                {"type": "ramp", "points": [
                    {"x": 25.0, "y": 25.0}, {"x": 75.0, "y": 25.0},
                    {"x": 75.0, "y": 75.0}, {"x": 25.0, "y": 75.0}]},
                {"type": "ramp", "points": [
                    {"x": 500.0, "y": 500.0}, {"x": 600.0, "y": 500.0},
                    {"x": 600.0, "y": 550.0}, {"x": 500.0, "y": 550.0}]},
            ])
        );
    }
}
