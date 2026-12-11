//! Recognises taps, pans and pinches from raw pointer positions
//! (the original's `TouchHandler` and its gesture classes).
//!
//! The tracker is fed pointer down/move/up events (mouse and touch alike) and
//! answers with the gesture events the map reacts to. Positions are whatever
//! the caller passes in; the map uses client coordinates.

/// A pointer that moves further than this from where it went down is panning.
const TAP_SLOP: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GestureEvent {
    /// A pointer went down and up again without moving. `duration` is in ms.
    Tap {
        x: f64,
        y: f64,
        duration: f64,
    },
    PanStart {
        x: f64,
        y: f64,
    },
    PanMove {
        x: f64,
        y: f64,
    },
    PanEnd,
    /// Two pointers are down; `x`/`y` is the point between them.
    PinchStart {
        x: f64,
        y: f64,
    },
    /// `scale` is the current finger distance relative to the initial one.
    PinchMove {
        x: f64,
        y: f64,
        scale: f64,
    },
    PinchEnd,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pointer {
    id: i32,
    x: f64,
    y: f64,
}

impl Pointer {
    fn distance(&self, other: &Pointer) -> f64 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    None,
    PossibleTap {
        start: Pointer,
        last: Pointer,
        started_at: f64,
    },
    Pan {
        pointer: Pointer,
    },
    Pinch {
        a: Pointer,
        b: Pointer,
        initial_distance: f64,
    },
}

#[derive(Clone, Debug)]
pub struct GestureTracker {
    gesture: Gesture,
}

impl Default for GestureTracker {
    fn default() -> Self {
        Self {
            gesture: Gesture::None,
        }
    }
}

impl GestureTracker {
    /// Whether a pan or pinch is in progress.
    pub fn is_active(&self) -> bool {
        matches!(self.gesture, Gesture::Pan { .. } | Gesture::Pinch { .. })
    }

    /// A pointer went down. `now` is a timestamp in milliseconds.
    pub fn pointer_down(&mut self, id: i32, x: f64, y: f64, now: f64) -> Vec<GestureEvent> {
        let pointer = Pointer { id, x, y };
        let mut events = Vec::new();
        match self.gesture {
            Gesture::None => {
                self.gesture = Gesture::PossibleTap {
                    start: pointer,
                    last: pointer,
                    started_at: now,
                };
            }
            // A second finger turns a tap or a pan into a pinch.
            Gesture::PossibleTap { last: first, .. } | Gesture::Pan { pointer: first } => {
                if first.id == id {
                    return events;
                }
                if matches!(self.gesture, Gesture::Pan { .. }) {
                    events.push(GestureEvent::PanEnd);
                }
                self.gesture = Gesture::Pinch {
                    a: first,
                    b: pointer,
                    initial_distance: first.distance(&pointer).max(1.0),
                };
                events.push(GestureEvent::PinchStart {
                    x: (first.x + x) / 2.0,
                    y: (first.y + y) / 2.0,
                });
            }
            // Third and further fingers are ignored.
            Gesture::Pinch { .. } => {}
        }
        events
    }

    pub fn pointer_move(&mut self, id: i32, x: f64, y: f64) -> Vec<GestureEvent> {
        match &mut self.gesture {
            Gesture::None => vec![],
            Gesture::PossibleTap { start, last, .. } => {
                if start.id != id {
                    return vec![];
                }
                *last = Pointer { id, x, y };
                if start.distance(last) <= TAP_SLOP {
                    return vec![];
                }
                // Too far for a tap: this is a pan, starting where the
                // pointer went down so the map does not jump.
                let start = *start;
                self.gesture = Gesture::Pan {
                    pointer: Pointer { id, x, y },
                };
                vec![
                    GestureEvent::PanStart {
                        x: start.x,
                        y: start.y,
                    },
                    GestureEvent::PanMove { x, y },
                ]
            }
            Gesture::Pan { pointer } => {
                if pointer.id != id {
                    return vec![];
                }
                *pointer = Pointer { id, x, y };
                vec![GestureEvent::PanMove { x, y }]
            }
            Gesture::Pinch {
                a,
                b,
                initial_distance,
            } => {
                if a.id == id {
                    *a = Pointer { id, x, y };
                } else if b.id == id {
                    *b = Pointer { id, x, y };
                } else {
                    return vec![];
                }
                vec![GestureEvent::PinchMove {
                    x: (a.x + b.x) / 2.0,
                    y: (a.y + b.y) / 2.0,
                    scale: a.distance(b) / *initial_distance,
                }]
            }
        }
    }

    /// A pointer went up (or was cancelled / left the element).
    pub fn pointer_up(&mut self, id: i32, now: f64) -> Vec<GestureEvent> {
        match self.gesture {
            Gesture::None => vec![],
            Gesture::PossibleTap {
                start, started_at, ..
            } => {
                if start.id != id {
                    return vec![];
                }
                self.gesture = Gesture::None;
                vec![GestureEvent::Tap {
                    x: start.x,
                    y: start.y,
                    duration: now - started_at,
                }]
            }
            Gesture::Pan { pointer } => {
                if pointer.id != id {
                    return vec![];
                }
                self.gesture = Gesture::None;
                vec![GestureEvent::PanEnd]
            }
            Gesture::Pinch { a, b, .. } => {
                // The finger that stays down carries on as a pan.
                let remaining = if a.id == id {
                    b
                } else if b.id == id {
                    a
                } else {
                    return vec![];
                };
                self.gesture = Gesture::Pan { pointer: remaining };
                vec![
                    GestureEvent::PinchEnd,
                    GestureEvent::PanStart {
                        x: remaining.x,
                        y: remaining.y,
                    },
                ]
            }
        }
    }

    /// Forgets everything, e.g. when the browser cancels all pointers.
    pub fn reset(&mut self) -> Vec<GestureEvent> {
        let events = match self.gesture {
            Gesture::Pan { .. } => vec![GestureEvent::PanEnd],
            Gesture::Pinch { .. } => vec![GestureEvent::PinchEnd],
            _ => vec![],
        };
        self.gesture = Gesture::None;
        events
    }
}

#[cfg(test)]
mod tests {
    use super::GestureEvent::*;
    use super::*;

    #[test]
    fn a_still_pointer_is_a_tap() {
        let mut t = GestureTracker::default();
        assert!(t.pointer_down(1, 10.0, 10.0, 1000.0).is_empty());
        assert!(t.pointer_move(1, 12.0, 13.0).is_empty());
        assert_eq!(
            t.pointer_up(1, 1120.0),
            vec![Tap {
                x: 10.0,
                y: 10.0,
                duration: 120.0
            }]
        );
        assert!(!t.is_active());
        // Nothing is left over.
        assert!(t.pointer_up(1, 1200.0).is_empty());
        assert!(t.pointer_move(1, 50.0, 50.0).is_empty());
    }

    #[test]
    fn moving_past_the_slop_pans() {
        let mut t = GestureTracker::default();
        t.pointer_down(0, 10.0, 10.0, 0.0);
        assert_eq!(
            t.pointer_move(0, 20.0, 10.0),
            vec![PanStart { x: 10.0, y: 10.0 }, PanMove { x: 20.0, y: 10.0 }]
        );
        assert!(t.is_active());
        assert_eq!(
            t.pointer_move(0, 25.0, 12.0),
            vec![PanMove { x: 25.0, y: 12.0 }]
        );
        // Other pointers do not interfere with a mouse drag.
        assert!(t.pointer_move(7, 0.0, 0.0).is_empty());
        assert_eq!(t.pointer_up(0, 10.0), vec![PanEnd]);
        assert!(!t.is_active());
    }

    #[test]
    fn two_pointers_pinch_and_the_remaining_one_pans() {
        let mut t = GestureTracker::default();
        t.pointer_down(1, 0.0, 0.0, 0.0);
        assert_eq!(
            t.pointer_down(2, 100.0, 0.0, 5.0),
            vec![PinchStart { x: 50.0, y: 0.0 }]
        );
        assert_eq!(
            t.pointer_move(2, 200.0, 0.0),
            vec![PinchMove {
                x: 100.0,
                y: 0.0,
                scale: 2.0
            }]
        );
        assert_eq!(
            t.pointer_move(1, 100.0, 0.0),
            vec![PinchMove {
                x: 150.0,
                y: 0.0,
                scale: 1.0
            }]
        );
        // A third finger changes nothing.
        assert!(t.pointer_down(3, 5.0, 5.0, 6.0).is_empty());
        assert!(t.pointer_up(3, 7.0).is_empty());
        assert_eq!(
            t.pointer_up(1, 8.0),
            vec![PinchEnd, PanStart { x: 200.0, y: 0.0 }]
        );
        assert_eq!(
            t.pointer_move(2, 210.0, 0.0),
            vec![PanMove { x: 210.0, y: 0.0 }]
        );
        assert_eq!(t.pointer_up(2, 9.0), vec![PanEnd]);
    }

    #[test]
    fn a_pan_upgrades_to_a_pinch() {
        let mut t = GestureTracker::default();
        t.pointer_down(1, 0.0, 0.0, 0.0);
        t.pointer_move(1, 30.0, 0.0);
        assert_eq!(
            t.pointer_down(2, 30.0, 40.0, 1.0),
            vec![PanEnd, PinchStart { x: 30.0, y: 20.0 }]
        );
        assert_eq!(t.reset(), vec![PinchEnd]);
        assert!(t.reset().is_empty());
    }

    // --- recorded touch sequences ------------------------------------------
    //
    // Pointer event streams as a phone's browser delivers them (pointer id,
    // event, x, y, time in ms), replayed through the tracker and through the
    // same view arithmetic the map canvas applies to the gesture events.

    use super::super::transform::{pinch_step, ViewTransform};

    #[derive(Clone, Copy)]
    enum Kind {
        Down,
        Move,
        Up,
        Cancel,
    }
    use Kind::{Cancel, Down, Move, Up};

    type Record = (i32, Kind, f64, f64, f64);

    /// What the canvas does with gesture events, minus the drawing.
    struct Replay {
        tracker: GestureTracker,
        view: ViewTransform,
        anchor: Option<(f64, f64)>,
        last_scale: f64,
        taps: Vec<(f64, f64)>,
        log: Vec<&'static str>,
    }

    impl Replay {
        fn new() -> Self {
            Self {
                tracker: GestureTracker::default(),
                view: ViewTransform {
                    scale: 2.0,
                    tx: 0.0,
                    ty: 0.0,
                },
                anchor: None,
                last_scale: 1.0,
                taps: Vec::new(),
                log: Vec::new(),
            }
        }

        fn feed(&mut self, records: &[Record]) {
            for &(id, kind, x, y, time) in records {
                let events = match kind {
                    Down => self.tracker.pointer_down(id, x, y, time),
                    Move => self.tracker.pointer_move(id, x, y),
                    Up => self.tracker.pointer_up(id, time),
                    Cancel => self.tracker.reset(),
                };
                for event in events {
                    self.apply(event);
                }
            }
        }

        fn apply(&mut self, event: GestureEvent) {
            match event {
                Tap { x, y, .. } => {
                    self.log.push("tap");
                    self.taps.push((x, y));
                }
                PanStart { x, y } => {
                    self.log.push("pan-start");
                    self.anchor = Some(self.view.to_map(x, y));
                }
                PanMove { x, y } => {
                    if self.log.last() != Some(&"pan") {
                        self.log.push("pan");
                    }
                    if let Some(anchor) = self.anchor {
                        self.view.drag_to(anchor, (x, y));
                    }
                }
                PinchStart { x, y } => {
                    self.log.push("pinch-start");
                    self.last_scale = 1.0;
                    self.anchor = Some(self.view.to_map(x, y));
                }
                PinchMove { x, y, scale } => {
                    if self.log.last() != Some(&"pinch") {
                        self.log.push("pinch");
                    }
                    if let Some(anchor) = self.anchor {
                        pinch_step(&mut self.view, anchor, (x, y), scale / self.last_scale);
                    }
                    self.last_scale = scale;
                }
                PanEnd => {
                    self.log.push("pan-end");
                    self.anchor = None;
                }
                PinchEnd => {
                    self.log.push("pinch-end");
                    self.anchor = None;
                }
            }
        }
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn recorded_tap_with_finger_jitter() {
        // A finger tip rolls a little while it is down.
        let mut r = Replay::new();
        r.feed(&[
            (7, Down, 181.3, 402.6, 1000.0),
            (7, Move, 181.9, 403.1, 1016.7),
            (7, Move, 182.6, 404.0, 1033.4),
            (7, Move, 183.0, 404.9, 1050.0),
            (7, Up, 183.0, 404.9, 1071.2),
        ]);
        assert_eq!(r.log, ["tap"]);
        // The tap is where the finger went down.
        assert_eq!(r.taps, [(181.3, 402.6)]);
        assert!(!r.tracker.is_active());
    }

    #[test]
    fn recorded_one_finger_pan() {
        let mut r = Replay::new();
        let under_finger = r.view.to_map(200.0, 300.0);
        r.feed(&[
            (3, Down, 200.0, 300.0, 0.0),
            (3, Move, 202.1, 300.4, 16.0),
            (3, Move, 207.9, 302.0, 33.0),
            (3, Move, 221.5, 306.3, 50.0),
            (3, Move, 240.2, 311.8, 66.0),
        ]);
        assert!(r.tracker.is_active());
        // The map point first touched follows the finger exactly.
        assert!(near(
            r.view.to_screen(under_finger.0, under_finger.1),
            (240.2, 311.8)
        ));
        r.feed(&[(3, Up, 240.2, 311.8, 80.0)]);
        assert_eq!(r.log, ["pan-start", "pan", "pan-end"]);
        assert_eq!(r.view.scale, 2.0);
        assert!(r.taps.is_empty());
    }

    #[test]
    fn recorded_pinch_out_then_pan_with_the_remaining_finger() {
        // Two fingers land 100px apart and spread to 250px while drifting
        // to the right; then the first one lifts and the second pans on.
        let mut r = Replay::new();
        r.feed(&[(1, Down, 150.0, 400.0, 0.0), (2, Down, 250.0, 400.0, 22.0)]);
        let between = r.view.to_map(200.0, 400.0);
        r.feed(&[
            (1, Move, 141.0, 401.0, 38.0),
            (2, Move, 262.0, 399.0, 39.0),
            (1, Move, 118.0, 403.0, 55.0),
            (2, Move, 291.0, 398.0, 56.0),
            (1, Move, 100.0, 404.0, 72.0),
            (2, Move, 350.0, 396.0, 73.0),
        ]);
        assert_eq!(r.log, ["pinch-start", "pinch"]);
        // 250.1 / 100 apart now.
        let expected_scale = 2.0 * (250.0f64.hypot(8.0) / 100.0);
        assert!(
            (r.view.scale - expected_scale).abs() < 1e-6,
            "{}",
            r.view.scale
        );
        // The map point that was between the fingers still is.
        assert!(near(r.view.to_screen(between.0, between.1), (225.0, 400.0)));

        let under_second = r.view.to_map(350.0, 396.0);
        r.feed(&[
            (1, Up, 100.0, 404.0, 90.0),
            (2, Move, 340.0, 420.0, 106.0),
            (2, Move, 330.0, 450.0, 122.0),
            (2, Up, 330.0, 450.0, 140.0),
        ]);
        assert_eq!(
            r.log,
            [
                "pinch-start",
                "pinch",
                "pinch-end",
                "pan-start",
                "pan",
                "pan-end"
            ]
        );
        // No jump when the pinch turned into a pan, and no zoom change.
        assert!(near(
            r.view.to_screen(under_second.0, under_second.1),
            (330.0, 450.0)
        ));
        assert!((r.view.scale - expected_scale).abs() < 1e-6);
        assert!(r.taps.is_empty());
    }

    #[test]
    fn recorded_pinch_in_where_the_second_finger_lifts_first() {
        let mut r = Replay::new();
        r.feed(&[
            (10, Down, 100.0, 200.0, 0.0),
            // The first finger already moved a bit: this was a pan.
            (10, Move, 110.0, 200.0, 16.0),
            (11, Down, 310.0, 200.0, 30.0),
            (10, Move, 160.0, 200.0, 48.0),
            (11, Move, 260.0, 200.0, 49.0),
            (11, Up, 260.0, 200.0, 70.0),
            (10, Up, 160.0, 200.0, 85.0),
        ]);
        assert_eq!(
            r.log,
            [
                "pan-start",
                "pan",
                "pan-end",
                "pinch-start",
                "pinch",
                "pinch-end",
                "pan-start",
                "pan-end"
            ]
        );
        // 200px apart became 100px.
        assert!((r.view.scale - 1.0).abs() < 1e-6);
        assert!(!r.tracker.is_active());
    }

    #[test]
    fn recorded_two_finger_tap_is_not_a_tap() {
        let mut r = Replay::new();
        r.feed(&[
            (1, Down, 100.0, 100.0, 0.0),
            (2, Down, 160.0, 110.0, 8.0),
            (2, Up, 160.0, 110.0, 60.0),
            (1, Up, 100.0, 100.0, 66.0),
        ]);
        assert_eq!(r.log, ["pinch-start", "pinch-end", "pan-start", "pan-end"]);
        assert!(r.taps.is_empty());
        assert_eq!(r.view, Replay::new().view);
    }

    #[test]
    fn recorded_cancel_in_the_middle_of_a_pinch() {
        // The browser takes the touches away (e.g. a system gesture).
        let mut r = Replay::new();
        r.feed(&[
            (1, Down, 100.0, 100.0, 0.0),
            (2, Down, 200.0, 100.0, 10.0),
            (2, Move, 240.0, 100.0, 26.0),
            (1, Cancel, 100.0, 100.0, 40.0),
            // Stray events of the cancelled pointers change nothing.
            (2, Move, 300.0, 100.0, 50.0),
            (2, Up, 300.0, 100.0, 60.0),
        ]);
        assert_eq!(r.log, ["pinch-start", "pinch", "pinch-end"]);
        assert!(!r.tracker.is_active());
        // A fresh gesture works afterwards.
        r.feed(&[(5, Down, 50.0, 50.0, 100.0), (5, Up, 50.0, 50.0, 150.0)]);
        assert_eq!(r.taps, [(50.0, 50.0)]);
    }

    #[test]
    fn recorded_third_finger_during_a_pinch_is_ignored() {
        let mut r = Replay::new();
        r.feed(&[
            (1, Down, 100.0, 100.0, 0.0),
            (2, Down, 200.0, 100.0, 10.0),
            (2, Move, 300.0, 100.0, 26.0),
        ]);
        let view = r.view;
        r.feed(&[
            (3, Down, 500.0, 500.0, 40.0),
            (3, Move, 400.0, 400.0, 56.0),
            (3, Up, 400.0, 400.0, 70.0),
        ]);
        // The original restarts the pinch here, which makes the map jump.
        assert_eq!(r.view, view);
        assert_eq!(r.log, ["pinch-start", "pinch"]);
    }
}
