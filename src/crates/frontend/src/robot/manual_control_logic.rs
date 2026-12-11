//! Manual control without the browser: turning joystick, D-pad and keyboard
//! input into movement vectors, vectors into commands, and the bookkeeping
//! of the periodic sender (`robot/manual_control/*` of the original).

use crate::api::types::{ManualControlCommand, ValetudoManualMovementVector};

pub type Vector = ValetudoManualMovementVector;

pub const ZERO: Vector = Vector {
    velocity: 0.0,
    angle: 0.0,
};

/// The angle sent at full sideways deflection. 180 would be the limit of the
/// API, but as the original notes, 120 is far saner.
pub const MAX_ANGLE: f64 = 120.0;

/// While a movement is held, the current vector is sent this often.
pub const SAMPLE_INTERVAL_MS: u64 = 250;

pub fn is_zero(vector: Vector) -> bool {
    vector.velocity == 0.0 && vector.angle == 0.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    Joystick,
    Dpad,
    Keyboard,
}

impl InputMode {
    pub const ALL: [InputMode; 3] = [InputMode::Joystick, InputMode::Dpad, InputMode::Keyboard];

    pub fn label(self) -> &'static str {
        match self {
            InputMode::Joystick => "Joystick",
            InputMode::Dpad => "D-Pad",
            InputMode::Keyboard => "Keyboard",
        }
    }
}

/// Where the stick sits for a pointer `(dx, dy)` away from the centre of a
/// base with the given radius (screen coordinates, y down): the pointer
/// position, pulled back onto the rim when outside.
pub fn joystick_stick_offset(dx: f64, dy: f64, radius: f64) -> (f64, f64) {
    let distance = dx.hypot(dy);
    if radius <= 0.0 || distance <= radius {
        (dx, dy)
    } else {
        (dx / distance * radius, dy / distance * radius)
    }
}

/// The movement for a stick offset: up is full speed ahead, right turns
/// clockwise.
pub fn joystick_vector(dx: f64, dy: f64, radius: f64) -> Vector {
    if radius <= 0.0 {
        return ZERO;
    }
    let (x, y) = joystick_stick_offset(dx, dy, radius);
    Vector {
        velocity: -y / radius,
        angle: x / radius * MAX_ANGLE,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpadDirection {
    Forward,
    Backward,
    RotateLeft,
    RotateRight,
}

pub fn dpad_vector(direction: DpadDirection) -> Vector {
    let (velocity, angle) = match direction {
        DpadDirection::Forward => (1.0, 0.0),
        DpadDirection::Backward => (-1.0, 0.0),
        DpadDirection::RotateLeft => (0.0, -MAX_ANGLE),
        DpadDirection::RotateRight => (0.0, MAX_ANGLE),
    };
    Vector { velocity, angle }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKey {
    W,
    A,
    S,
    D,
}

/// The movement key for a `KeyboardEvent.key`: WASD or the arrow keys.
pub fn move_key(key: &str) -> Option<MoveKey> {
    match key.to_lowercase().as_str() {
        "w" | "arrowup" => Some(MoveKey::W),
        "a" | "arrowleft" => Some(MoveKey::A),
        "s" | "arrowdown" => Some(MoveKey::S),
        "d" | "arrowright" => Some(MoveKey::D),
        _ => None,
    }
}

/// The movement keys currently held down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PressedKeys {
    w: bool,
    a: bool,
    s: bool,
    d: bool,
}

impl PressedKeys {
    fn slot(&mut self, key: MoveKey) -> &mut bool {
        match key {
            MoveKey::W => &mut self.w,
            MoveKey::A => &mut self.a,
            MoveKey::S => &mut self.s,
            MoveKey::D => &mut self.d,
        }
    }

    /// Returns false when the key was already down (auto-repeat).
    pub fn press(&mut self, key: MoveKey) -> bool {
        !std::mem::replace(self.slot(key), true)
    }

    pub fn release(&mut self, key: MoveKey) {
        *self.slot(key) = false;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The movement for the held keys. With high resolution control the keys
    /// combine (W+D drives a right curve); without, forward/backward win over
    /// rotation, as only one command can be sent at a time.
    pub fn vector(&self, high_resolution: bool) -> Vector {
        let axis =
            |positive: bool, negative: bool| f64::from(i8::from(positive) - i8::from(negative));
        let (x, y) = (axis(self.d, self.a), axis(self.w, self.s));
        if high_resolution {
            if x == 0.0 && y == 0.0 {
                return ZERO;
            }
            let distance = x.hypot(y);
            Vector {
                velocity: y / distance,
                angle: x / distance * MAX_ANGLE,
            }
        } else if y != 0.0 {
            Vector {
                velocity: y,
                angle: 0.0,
            }
        } else {
            Vector {
                velocity: 0.0,
                angle: x * MAX_ANGLE,
            }
        }
    }
}

/// Which of the W, A, S and D key caps light up for a vector.
pub fn active_keycaps(vector: Vector) -> [bool; 4] {
    let moving = vector.velocity.abs() > 0.1;
    let turning = vector.angle.abs() > 10.0;
    [
        moving && vector.velocity > 0.0,
        turning && vector.angle < 0.0,
        moving && vector.velocity < 0.0,
        turning && vector.angle > 0.0,
    ]
}

/// The command of the classic (step-wise) manual control for a vector, if
/// the robot supports it. Small deflections do nothing.
pub fn standard_command(
    vector: Vector,
    supported: &[ManualControlCommand],
) -> Option<ManualControlCommand> {
    use ManualControlCommand as C;
    let has = |c| supported.contains(&c);
    if vector.velocity > 0.3 && has(C::Forward) {
        Some(C::Forward)
    } else if vector.velocity < -0.3 && has(C::Backward) {
        Some(C::Backward)
    } else if vector.angle > 30.0 && has(C::RotateClockwise) {
        Some(C::RotateClockwise)
    } else if vector.angle < -30.0 && has(C::RotateCounterclockwise) {
        Some(C::RotateCounterclockwise)
    } else {
        None
    }
}

/// What the sender has to do with its timer after the vector changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SamplerStep {
    /// Start sending the current vector every [`SAMPLE_INTERVAL_MS`], and
    /// once right away.
    Start,
    /// Stop the timer and send a final zero vector.
    Stop,
    Nothing,
}

/// Bookkeeping of the periodic sender (`MovementSampler.tsx`): at most one
/// request is in flight; while it is, only the newest vector is kept.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sampler {
    active: bool,
    busy: bool,
    pending: Option<Vector>,
}

impl Sampler {
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The controller's vector changed.
    pub fn vector_changed(&mut self, vector: Vector) -> SamplerStep {
        if !is_zero(vector) {
            if self.active {
                SamplerStep::Nothing
            } else {
                self.active = true;
                SamplerStep::Start
            }
        } else if self.active {
            self.active = false;
            SamplerStep::Stop
        } else {
            SamplerStep::Nothing
        }
    }

    /// The timer was stopped from outside (controls disabled, page hidden).
    /// Returns whether it was running.
    pub fn halt(&mut self) -> bool {
        std::mem::replace(&mut self.active, false)
    }

    /// Wants to send `vector`. Returns it if it can go out now; otherwise it
    /// replaces whatever was waiting.
    pub fn offer(&mut self, vector: Vector) -> Option<Vector> {
        if self.busy {
            self.pending = Some(vector);
            None
        } else {
            self.busy = true;
            Some(vector)
        }
    }

    /// The request in flight finished. Returns the vector to send next.
    pub fn finished(&mut self) -> Option<Vector> {
        self.busy = false;
        let next = self.pending.take()?;
        self.offer(next)
    }
}

const KONAMI_SEQUENCE: [&str; 11] = [
    "arrowup",
    "arrowup",
    "arrowdown",
    "arrowdown",
    "arrowleft",
    "arrowright",
    "arrowleft",
    "arrowright",
    "b",
    "a",
    "enter",
];

/// Recognises the key sequence of the keyboard mode's easter egg.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KonamiCode {
    index: usize,
}

impl KonamiCode {
    /// Feeds a `KeyboardEvent.key`; true when the sequence was completed.
    pub fn feed(&mut self, key: &str) -> bool {
        let key = key.to_lowercase();
        if key == KONAMI_SEQUENCE[self.index] {
            self.index += 1;
            if self.index == KONAMI_SEQUENCE.len() {
                self.index = 0;
                return true;
            }
        } else {
            self.index = usize::from(key == KONAMI_SEQUENCE[0]);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ManualControlCommand as C;

    fn v(velocity: f64, angle: f64) -> Vector {
        Vector { velocity, angle }
    }

    fn close(a: Vector, b: Vector) -> bool {
        (a.velocity - b.velocity).abs() < 1e-9 && (a.angle - b.angle).abs() < 1e-9
    }

    #[test]
    fn joystick_maps_offsets_to_vectors() {
        assert_eq!(joystick_vector(0.0, 0.0, 100.0), ZERO);
        assert!(close(joystick_vector(0.0, -100.0, 100.0), v(1.0, 0.0)));
        assert!(close(joystick_vector(0.0, 50.0, 100.0), v(-0.5, 0.0)));
        assert!(close(joystick_vector(100.0, 0.0, 100.0), v(0.0, 120.0)));
        assert!(close(joystick_vector(-25.0, 0.0, 100.0), v(0.0, -30.0)));
        // Outside the base the stick stays on the rim.
        assert!(close(joystick_vector(0.0, -500.0, 100.0), v(1.0, 0.0)));
        let diagonal = joystick_vector(300.0, -300.0, 100.0);
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!(close(diagonal, v(h, h * 120.0)));
        let (x, y) = joystick_stick_offset(300.0, -300.0, 100.0);
        assert!((x.hypot(y) - 100.0).abs() < 1e-9);
        assert_eq!(joystick_stick_offset(3.0, 4.0, 100.0), (3.0, 4.0));
        assert_eq!(joystick_vector(10.0, 10.0, 0.0), ZERO);
    }

    #[test]
    fn dpad_directions() {
        assert_eq!(dpad_vector(DpadDirection::Forward), v(1.0, 0.0));
        assert_eq!(dpad_vector(DpadDirection::Backward), v(-1.0, 0.0));
        assert_eq!(dpad_vector(DpadDirection::RotateLeft), v(0.0, -120.0));
        assert_eq!(dpad_vector(DpadDirection::RotateRight), v(0.0, 120.0));
    }

    #[test]
    fn keys_are_recognised() {
        assert_eq!(move_key("w"), Some(MoveKey::W));
        assert_eq!(move_key("W"), Some(MoveKey::W));
        assert_eq!(move_key("ArrowLeft"), Some(MoveKey::A));
        assert_eq!(move_key("ArrowDown"), Some(MoveKey::S));
        assert_eq!(move_key("ArrowRight"), Some(MoveKey::D));
        assert_eq!(move_key("q"), None);
        assert_eq!(move_key("Enter"), None);
    }

    #[test]
    fn keyboard_vectors() {
        let mut keys = PressedKeys::default();
        assert_eq!(keys.vector(true), ZERO);
        assert_eq!(keys.vector(false), ZERO);
        assert!(keys.press(MoveKey::W));
        assert!(!keys.press(MoveKey::W), "auto-repeat is not a new press");
        assert_eq!(keys.vector(true), v(1.0, 0.0));
        assert_eq!(keys.vector(false), v(1.0, 0.0));

        keys.press(MoveKey::D);
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!(close(keys.vector(true), v(h, h * 120.0)));
        // Without high resolution control, driving wins over turning.
        assert_eq!(keys.vector(false), v(1.0, 0.0));

        // Opposite keys cancel out.
        keys.press(MoveKey::S);
        assert_eq!(keys.vector(true), v(0.0, 120.0));
        assert_eq!(keys.vector(false), v(0.0, 120.0));

        keys.release(MoveKey::W);
        keys.release(MoveKey::D);
        keys.press(MoveKey::A);
        assert!(close(keys.vector(true), v(-h, -h * 120.0)));
        assert_eq!(keys.vector(false), v(-1.0, 0.0));

        keys.clear();
        assert_eq!(keys, PressedKeys::default());
    }

    #[test]
    fn keycaps_follow_the_vector() {
        assert_eq!(active_keycaps(ZERO), [false; 4]);
        assert_eq!(active_keycaps(v(1.0, 0.0)), [true, false, false, false]);
        assert_eq!(active_keycaps(v(-1.0, 0.0)), [false, false, true, false]);
        assert_eq!(active_keycaps(v(0.5, 60.0)), [true, false, false, true]);
        assert_eq!(active_keycaps(v(0.05, -60.0)), [false, true, false, false]);
        assert_eq!(active_keycaps(v(0.1, 10.0)), [false; 4]);
    }

    #[test]
    fn standard_commands() {
        let all = [
            C::Forward,
            C::Backward,
            C::RotateClockwise,
            C::RotateCounterclockwise,
        ];
        assert_eq!(standard_command(v(1.0, 0.0), &all), Some(C::Forward));
        assert_eq!(standard_command(v(-1.0, 0.0), &all), Some(C::Backward));
        assert_eq!(
            standard_command(v(0.0, 120.0), &all),
            Some(C::RotateClockwise)
        );
        assert_eq!(
            standard_command(v(0.0, -120.0), &all),
            Some(C::RotateCounterclockwise)
        );
        // Driving has priority over turning; small deflections do nothing.
        assert_eq!(standard_command(v(0.5, 100.0), &all), Some(C::Forward));
        assert_eq!(standard_command(v(0.3, 30.0), &all), None);
        assert_eq!(standard_command(ZERO, &all), None);
        // Unsupported commands fall through to the next rule.
        assert_eq!(
            standard_command(v(1.0, 90.0), &[C::RotateClockwise]),
            Some(C::RotateClockwise)
        );
        assert_eq!(standard_command(v(1.0, 0.0), &[C::Backward]), None);
    }

    #[test]
    fn sampler_starts_and_stops_with_the_vector() {
        let mut s = Sampler::default();
        assert_eq!(s.vector_changed(ZERO), SamplerStep::Nothing);
        assert_eq!(s.vector_changed(v(1.0, 0.0)), SamplerStep::Start);
        assert!(s.is_active());
        assert_eq!(s.vector_changed(v(0.5, 10.0)), SamplerStep::Nothing);
        assert_eq!(s.vector_changed(ZERO), SamplerStep::Stop);
        assert!(!s.is_active());
        assert_eq!(s.vector_changed(ZERO), SamplerStep::Nothing);

        // Halting from outside: the following reset to zero sends nothing.
        assert_eq!(s.vector_changed(v(1.0, 0.0)), SamplerStep::Start);
        assert!(s.halt());
        assert!(!s.halt());
        assert_eq!(s.vector_changed(ZERO), SamplerStep::Nothing);
    }

    #[test]
    fn sampler_sends_one_at_a_time_and_keeps_the_newest() {
        let mut s = Sampler::default();
        assert_eq!(s.offer(v(1.0, 0.0)), Some(v(1.0, 0.0)));
        // In flight: later vectors wait, only the newest survives.
        assert_eq!(s.offer(v(0.8, 0.0)), None);
        assert_eq!(s.offer(v(0.6, 0.0)), None);
        assert_eq!(s.finished(), Some(v(0.6, 0.0)));
        // That one is in flight now.
        assert_eq!(s.offer(ZERO), None);
        assert_eq!(s.finished(), Some(ZERO));
        assert_eq!(s.finished(), None);
        assert_eq!(s.offer(v(1.0, 0.0)), Some(v(1.0, 0.0)));
    }

    #[test]
    fn konami_code() {
        let sequence = [
            "ArrowUp",
            "ArrowUp",
            "ArrowDown",
            "ArrowDown",
            "ArrowLeft",
            "ArrowRight",
            "ArrowLeft",
            "ArrowRight",
            "b",
            "a",
            "Enter",
        ];
        let mut code = KonamiCode::default();
        let (last, start) = sequence.split_last().expect("not empty");
        assert!(start.iter().all(|k| !code.feed(k)));
        assert!(code.feed(last));

        // A wrong key starts over.
        assert!(!code.feed("ArrowUp"));
        assert!(!code.feed("x"));
        assert!(sequence[1..].iter().all(|k| !code.feed(k)));
        assert!(start.iter().all(|k| !code.feed(k)));
        assert!(code.feed("Enter"));
        // A wrong "up" counts as the first key again: of three ups, the
        // third restarts the sequence at its second key.
        assert!(["ArrowUp", "ArrowUp", "ArrowUp"]
            .iter()
            .all(|k| !code.feed(k)));
        assert!(sequence[1..10].iter().all(|k| !code.feed(k)));
        assert!(code.feed("Enter"));
    }
}
