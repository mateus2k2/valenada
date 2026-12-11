//! The geometry of the annotation drawings (curtain wave, ramp arrows,
//! threshold grooves), kept apart from the canvas calls so it can be tested.
//! All lengths are canvas pixels.

use super::structures::Point;

/// The wavy line of a curtain, in a frame whose x axis runs along the
/// curtain from its start. `scale` is the map scale (canvas pixels per map
/// pixel), `step` the sampling distance. The wave fades out towards both
/// ends so that it starts and ends on the axis.
pub fn curtain_wave(distance: f64, scale: f64, step: f64) -> Vec<Point> {
    let wavelength = 6.0 * scale;
    let amplitude = scale;
    let fade_length = wavelength * 0.35;
    let mut points = vec![(0.0, 0.0)];
    if step > 0.0 && wavelength > 0.0 {
        let mut x = 0.0;
        while x <= distance {
            let raw = (x / wavelength * std::f64::consts::TAU).sin();
            let fade = (x.min(distance - x) / fade_length).clamp(0.0, 1.0);
            let smooth = fade * fade * (3.0 - 2.0 * fade);
            points.push((x, raw * amplitude * smooth));
            x += step;
        }
    }
    points.push((distance, 0.0));
    points
}

/// The y offsets of the eight grooves of a threshold that is `width` wide,
/// relative to its centre line.
pub fn threshold_grooves(width: f64) -> [f64; 8] {
    let step = width / 9.0;
    std::array::from_fn(|i| -width / 2.0 + step * (i as f64 + 1.0))
}

/// The arrows drawn inside an (active) ramp: chevrons pointing at the top
/// edge (`p0` to `p1`), repeated down the side edge (`p0` to `p3`). Each is
/// returned as left end, tip, right end. The drawing is clipped to the ramp.
pub fn ramp_chevrons(p0: Point, p1: Point, p3: Point, scale: f64) -> Vec<[Point; 3]> {
    let (wx, wy) = (p1.0 - p0.0, p1.1 - p0.1);
    let (hx, hy) = (p3.0 - p0.0, p3.1 - p0.1);
    let (len_w, len_h) = (wx.hypot(wy), hx.hypot(hy));
    if len_w <= 0.0 || len_h <= 0.0 {
        return Vec::new();
    }
    let (uwx, uwy) = (wx / len_w, wy / len_w);
    let (uhx, uhy) = (hx / len_h, hy / len_h);
    let arrow_width = (len_w * 0.75).min(50.0 * scale);
    let arrow_height = arrow_width * 0.5;
    let spacing = arrow_height * 1.4;
    if spacing <= 0.0 {
        return Vec::new();
    }
    let top_center = (p0.0 + wx * 0.5, p0.1 + wy * 0.5);
    let count = (len_h / spacing).ceil() as usize + 1;
    (0..count)
        .map(|i| {
            let dist = arrow_height * 0.75 + i as f64 * spacing;
            let (cx, cy) = (top_center.0 + uhx * dist, top_center.1 + uhy * dist);
            let half_h = arrow_height * 0.5;
            let half_w = arrow_width * 0.5;
            let tip = (cx - uhx * half_h, cy - uhy * half_h);
            let base = (cx + uhx * half_h, cy + uhy * half_h);
            [
                (base.0 - uwx * half_w, base.1 - uwy * half_w),
                tip,
                (base.0 + uwx * half_w, base.1 + uwy * half_w),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curtain_wave_starts_and_ends_on_the_axis() {
        // Scale 10: wavelength 60, amplitude 10, fade over 21 px.
        let wave = curtain_wave(120.0, 10.0, 2.0);
        assert_eq!(wave.first(), Some(&(0.0, 0.0)));
        assert_eq!(wave.last(), Some(&(120.0, 0.0)));
        // 0, 2, .. 120 plus the two fixed ends.
        assert_eq!(wave.len(), 63);
        assert!(wave.windows(2).all(|w| w[0].0 <= w[1].0));
        // Full swing in the middle: a quarter wavelength past one period.
        let crest = wave.iter().find(|p| p.0 == 76.0).unwrap();
        assert!((crest.1 - 10.0 * (76.0f64 / 60.0 * std::f64::consts::TAU).sin()).abs() < 1e-9);
        assert!(crest.1 > 9.0);
        // Faded near the ends.
        let early = wave.iter().find(|p| p.0 == 4.0).unwrap();
        assert!(early.1.abs() < 1.0, "{early:?}");
        assert!(wave.iter().all(|p| p.1.abs() <= 10.0));
        // Degenerate input still yields a drawable line.
        assert_eq!(curtain_wave(0.0, 10.0, 2.0).len(), 3);
        assert_eq!(curtain_wave(50.0, 10.0, 0.0), vec![(0.0, 0.0), (50.0, 0.0)]);
    }

    #[test]
    fn threshold_has_eight_evenly_spaced_grooves() {
        let grooves = threshold_grooves(18.0);
        assert_eq!(grooves[0], -7.0);
        assert_eq!(grooves[7], 7.0);
        assert!(grooves.windows(2).all(|w| (w[1] - w[0] - 2.0).abs() < 1e-9));
    }

    #[test]
    fn ramp_chevrons_point_at_the_top_edge() {
        // An upright ramp, 40 wide and 60 high.
        let chevrons = ramp_chevrons((0.0, 0.0), (40.0, 0.0), (0.0, 60.0), 10.0);
        // Arrow 30 wide and 15 high, every 21 px: ceil(60 / 21) + 1.
        assert_eq!(chevrons.len(), 4);
        let [left, tip, right] = chevrons[0];
        assert_eq!(tip, (20.0, 3.75));
        assert_eq!(left, (5.0, 18.75));
        assert_eq!(right, (35.0, 18.75));
        assert_eq!(chevrons[1][1], (20.0, 24.75));
        // Small scale limits the arrow width.
        let chevrons = ramp_chevrons((0.0, 0.0), (40.0, 0.0), (0.0, 60.0), 0.2);
        assert_eq!(chevrons[0][2].0 - chevrons[0][0].0, 10.0);
        // Rotated a quarter turn: the top edge points down the y axis.
        let chevrons = ramp_chevrons((0.0, 0.0), (0.0, 40.0), (-60.0, 0.0), 10.0);
        let [left, tip, right] = chevrons[0];
        assert!((tip.0 + 3.75).abs() < 1e-9 && (tip.1 - 20.0).abs() < 1e-9);
        assert!((left.1 - 5.0).abs() < 1e-9 && (right.1 - 35.0).abs() < 1e-9);
        // No area, no arrows.
        assert!(ramp_chevrons((0.0, 0.0), (0.0, 0.0), (0.0, 60.0), 10.0).is_empty());
    }
}
