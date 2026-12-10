//! Zones the user draws on the live map for zone cleaning (the original's
//! `ZoneClientStructure`), and the shared rules of the live map actions.

use super::structures::{pixels_to_cm, Point};
use super::transform::{js_round, ViewTransform};
use crate::api::types::ZonePoints;
use valetudo_types::state::StatusValue;

/// A rectangle in map pixels. The active zone shows its handles and can be
/// moved, resized and deleted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub active: bool,
    pub resizing: bool,
}

/// What a tap on a zone leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneTap {
    /// The delete handle was hit: remove the zone.
    Delete,
    /// The zone took the tap (and is active now).
    Handled,
    /// Not this zone's business; `redraw` if it just lost focus.
    Ignored { redraw: bool },
}

fn inside(p: Point, top_left: Point, bottom_right: Point) -> bool {
    p.0 >= top_left.0 && p.0 <= bottom_right.0 && p.1 >= top_left.1 && p.1 <= bottom_right.1
}

fn around(p: Point, center: Point, padding: f64) -> bool {
    inside(
        p,
        (center.0 - padding, center.1 - padding),
        (center.0 + padding, center.1 + padding),
    )
}

impl Zone {
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64, active: bool) -> Self {
        Self {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
            active,
            resizing: false,
        }
    }

    /// A new 30x30 pixel zone around a point (the centre of the view).
    pub fn around(center: Point) -> Self {
        Self::new(
            center.0 - 15.0,
            center.1 - 15.0,
            center.0 + 15.0,
            center.1 + 15.0,
            true,
        )
    }

    /// "1.50 x 2.00m"
    pub fn label(&self, pixel_size: i64) -> String {
        let meters = |a: f64, b: f64| (js_round(b) - js_round(a)) * pixel_size as f64 / 100.0;
        format!(
            "{:.2} x {:.2}m",
            meters(self.x0, self.x1),
            meters(self.y0, self.y1)
        )
    }

    /// A tap at `point` (canvas pixels). `handle_padding` is half the size of
    /// the delete handle, which sits on the top left corner.
    pub fn tap(&mut self, point: Point, view: &ViewTransform, handle_padding: f64) -> ZoneTap {
        let p0 = view.to_screen(self.x0, self.y0);
        let p1 = view.to_screen(self.x1, self.y1);
        if self.active && around(point, p0, handle_padding) {
            ZoneTap::Delete
        } else if inside(point, p0, p1) {
            self.active = true;
            ZoneTap::Handled
        } else if self.active {
            self.active = false;
            ZoneTap::Ignored { redraw: true }
        } else {
            ZoneTap::Ignored { redraw: false }
        }
    }

    /// A drag step from `last` to `current` (canvas pixels). Returns whether
    /// the zone used it: dragging the bottom right handle resizes, dragging
    /// inside moves, dragging elsewhere deactivates the zone.
    pub fn translate(
        &mut self,
        last: Point,
        current: Point,
        view: &ViewTransform,
        pixel_size: i64,
        handle_padding: f64,
    ) -> bool {
        if !self.active {
            return false;
        }
        let p0 = view.to_screen(self.x0, self.y0);
        let p1 = view.to_screen(self.x1, self.y1);
        if !self.resizing && around(last, p1, handle_padding) {
            self.resizing = true;
        }
        let last_map = view.to_map(last.0, last.1);
        let current_map = view.to_map(current.0, current.1);
        let (dx, dy) = (current_map.0 - last_map.0, current_map.1 - last_map.1);
        let min = pixel_size as f64;
        if self.resizing {
            if current_map.0 > self.x0 + min && self.x1 + dx > self.x0 + min {
                self.x1 += dx;
            }
            if current_map.1 > self.y0 + min && self.y1 + dy > self.y0 + min {
                self.y1 += dy;
            }
            true
        } else if inside(last, p0, p1) {
            self.x0 += dx;
            self.y0 += dy;
            self.x1 += dx;
            self.y1 += dy;
            true
        } else {
            self.active = false;
            false
        }
    }

    /// After a drag ends: stop resizing and snap to whole pixels.
    pub fn post_process(&mut self) {
        self.resizing = false;
        self.x0 = js_round(self.x0);
        self.y0 = js_round(self.y0);
        self.x1 = js_round(self.x1);
        self.y1 = js_round(self.y1);
    }

    /// The zone's corners in centimetres, as the API wants them.
    pub fn to_api(&self, pixel_size: i64) -> ZonePoints {
        let cm = |x: f64, y: f64| {
            let (x, y) = pixels_to_cm(x, y, pixel_size);
            crate::api::types::Point { x, y }
        };
        ZonePoints {
            p_a: cm(self.x0, self.y0),
            p_b: cm(self.x1, self.y0),
            p_c: cm(self.x1, self.y1),
            p_d: cm(self.x0, self.y1),
        }
    }
}

/// Segment cleaning, zone cleaning and go-to can only be started in these
/// robot states.
pub fn can_start_map_action(status: Option<StatusValue>) -> bool {
    matches!(
        status,
        Some(
            StatusValue::Idle
                | StatusValue::Docked
                | StatusValue::Paused
                | StatusValue::Returning
                | StatusValue::Error
        )
    )
}

/// The iteration count after pressing the iteration button: 1, 2, .. max, 1.
pub fn next_iteration_count(current: u32, max: u32) -> u32 {
    if max == 0 {
        return 1;
    }
    current % max + 1
}

/// The interaction modes of the live map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveMapMode {
    Segments,
    Zones,
    GoTo,
    None,
}

impl LiveMapMode {
    /// The value kept in local storage under `live-map-mode`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Segments => "segments",
            Self::Zones => "zones",
            Self::GoTo => "goto",
            Self::None => "none",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Segments => "Segments",
            Self::Zones => "Zones",
            Self::GoTo => "Go To",
            Self::None => "",
        }
    }

    /// The mode to start in: the one used last if it is still supported,
    /// else the first supported one.
    pub fn initial(supported: &[LiveMapMode], previous: Option<&str>) -> Self {
        supported
            .iter()
            .find(|m| Some(m.as_str()) == previous)
            .or(supported.first())
            .copied()
            .unwrap_or(Self::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: ViewTransform = ViewTransform {
        scale: 2.0,
        tx: 10.0,
        ty: 20.0,
    };

    #[test]
    fn construction_and_label() {
        let z = Zone::new(30.0, 40.0, 10.0, 20.0, false);
        assert_eq!((z.x0, z.y0, z.x1, z.y1), (10.0, 20.0, 30.0, 40.0));
        let z = Zone::around((100.0, 100.0));
        assert_eq!((z.x0, z.y0, z.x1, z.y1), (85.0, 85.0, 115.0, 115.0));
        assert!(z.active);
        assert_eq!(z.label(5), "1.50 x 1.50m");
    }

    #[test]
    fn taps() {
        // On screen the zone spans (30,60)..(70,100).
        let mut z = Zone::new(10.0, 20.0, 30.0, 40.0, false);
        // The delete handle only exists on an active zone.
        assert_eq!(
            z.tap((25.0, 55.0), &VIEW, 8.0),
            ZoneTap::Ignored { redraw: false }
        );
        assert_eq!(z.tap((50.0, 80.0), &VIEW, 8.0), ZoneTap::Handled);
        assert!(z.active);
        assert_eq!(z.tap((25.0, 55.0), &VIEW, 8.0), ZoneTap::Delete);
        assert_eq!(
            z.tap((500.0, 500.0), &VIEW, 8.0),
            ZoneTap::Ignored { redraw: true }
        );
        assert!(!z.active);
    }

    #[test]
    fn moving_and_resizing() {
        let mut z = Zone::new(10.0, 20.0, 30.0, 40.0, false);
        // Inactive zones ignore drags.
        assert!(!z.translate((50.0, 80.0), (54.0, 80.0), &VIEW, 5, 8.0));
        z.active = true;
        // Drag inside: 4 screen pixels are 2 map pixels.
        assert!(z.translate((50.0, 80.0), (54.0, 82.0), &VIEW, 5, 8.0));
        assert_eq!((z.x0, z.y0, z.x1, z.y1), (12.0, 21.0, 32.0, 41.0));
        // Drag on the bottom right handle (screen 74,102): resize.
        assert!(z.translate((74.0, 102.0), (84.0, 102.0), &VIEW, 5, 8.0));
        assert!(z.resizing);
        assert_eq!((z.x0, z.x1), (12.0, 37.0));
        // It keeps resizing even though the pointer left the handle, but
        // never below one robot pixel.
        assert!(z.translate((84.0, 102.0), (0.0, 102.0), &VIEW, 5, 8.0));
        assert_eq!(z.x1, 37.0);
        z.x1 = 36.6;
        z.post_process();
        assert!(!z.resizing);
        assert_eq!(z.x1, 37.0);
        // A drag elsewhere deactivates the zone and pans the map instead.
        assert!(!z.translate((500.0, 500.0), (510.0, 500.0), &VIEW, 5, 8.0));
        assert!(!z.active);
    }

    #[test]
    fn api_coordinates_are_centimetres() {
        let z = Zone::new(10.0, 20.0, 30.0, 40.0, false);
        let p = z.to_api(5);
        assert_eq!((p.p_a.x, p.p_a.y), (50.0, 100.0));
        assert_eq!((p.p_b.x, p.p_b.y), (150.0, 100.0));
        assert_eq!((p.p_c.x, p.p_c.y), (150.0, 200.0));
        assert_eq!((p.p_d.x, p.p_d.y), (50.0, 200.0));
    }

    #[test]
    fn action_rules() {
        assert!(can_start_map_action(Some(StatusValue::Docked)));
        assert!(can_start_map_action(Some(StatusValue::Returning)));
        assert!(!can_start_map_action(Some(StatusValue::Cleaning)));
        assert!(!can_start_map_action(Some(StatusValue::Moving)));
        assert!(!can_start_map_action(None));
        assert_eq!(next_iteration_count(1, 3), 2);
        assert_eq!(next_iteration_count(3, 3), 1);
        assert_eq!(next_iteration_count(1, 1), 1);
        assert_eq!(next_iteration_count(1, 0), 1);
    }

    #[test]
    fn initial_mode() {
        use LiveMapMode::{GoTo, Segments, Zones};
        assert_eq!(
            LiveMapMode::initial(&[Segments, Zones, GoTo], Some("zones")),
            Zones
        );
        assert_eq!(
            LiveMapMode::initial(&[Segments, Zones], Some("goto")),
            Segments
        );
        assert_eq!(LiveMapMode::initial(&[GoTo], None), GoTo);
        assert_eq!(LiveMapMode::initial(&[], Some("zones")), LiveMapMode::None);
    }
}
