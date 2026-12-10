//! The view transform of the map canvas (pan and zoom) and the zoom rules.
//!
//! The original keeps a full canvas matrix; since the map is never rotated or
//! skewed, a uniform scale plus an offset is all that is needed here.

/// Maps map pixels to canvas (device) pixels: `screen = map * scale + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewTransform {
    pub scale: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self {
            scale: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }
}

impl ViewTransform {
    /// Map pixels to canvas pixels.
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.scale + self.tx, y * self.scale + self.ty)
    }

    /// Canvas pixels to map pixels.
    pub fn to_map(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.tx) / self.scale, (y - self.ty) / self.scale)
    }

    /// Moves the view by a distance given in map pixels.
    pub fn translate(&mut self, dx: f64, dy: f64) {
        self.tx += dx * self.scale;
        self.ty += dy * self.scale;
    }

    /// Zooms by `factor`, keeping the map point `(x, y)` where it is on screen.
    pub fn scale_around(&mut self, factor: f64, x: f64, y: f64) {
        self.translate(x, y);
        self.scale *= factor;
        self.translate(-x, -y);
    }

    /// Moves the view so that the map point `anchor` ends up under the canvas
    /// point `screen` (what dragging does).
    pub fn drag_to(&mut self, anchor: (f64, f64), screen: (f64, f64)) {
        let (x, y) = self.to_map(screen.0, screen.1);
        self.translate(x - anchor.0, y - anchor.1);
    }

    /// The initial view: the bounding box (map pixels) centred, filling 1/1.1
    /// of the canvas in the tighter direction.
    pub fn fit(
        canvas_width: f64,
        canvas_height: f64,
        (min_x, min_y, max_x, max_y): (f64, f64, f64, f64),
    ) -> Self {
        let (w, h) = (max_x - min_x, max_y - min_y);
        let scale = (canvas_width / (w * 1.1)).min(canvas_height / (h * 1.1));
        if !scale.is_finite() || scale <= 0.0 {
            return Self::default();
        }
        Self {
            scale,
            tx: (canvas_width - w * scale) / 2.0 - min_x * scale,
            ty: (canvas_height - h * scale) / 2.0 - min_y * scale,
        }
    }
}

/// One step of a pinch: zooms by `factor` around the point between the
/// fingers (`center`, canvas pixels), then moves the view so that the map
/// point the pinch started on (`anchor`) is under that point again.
pub fn pinch_step(view: &mut ViewTransform, anchor: (f64, f64), center: (f64, f64), factor: f64) {
    let (x, y) = view.to_map(center.0, center.1);
    view.scale_around(factor, x, y);
    view.drag_to(anchor, center);
}

/// JavaScript's `Math.round`.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// The original's `considerHiDPI`: CSS pixels to canvas pixels. On Safari
/// (and everything else on iOS) the original leaves values alone and runs
/// the canvas at CSS resolution, because HiDPI canvases perform badly there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HiDpi {
    pub ratio: f64,
    pub safari: bool,
}

impl HiDpi {
    pub const fn new(ratio: f64, safari: bool) -> Self {
        Self { ratio, safari }
    }

    /// CSS pixels to canvas pixels.
    pub fn px(self, value: f64) -> f64 {
        if self.safari {
            value
        } else {
            js_round(value * self.ratio)
        }
    }

    /// The density to pass to [`zoom_limits`] and [`clamp_zoom_factor`].
    pub fn zoom_ratio(self) -> f64 {
        if self.safari {
            1.0
        } else {
            self.ratio
        }
    }
}

/// The original's `isSufferingFromSafari`, from `navigator.userAgent` and
/// `navigator.vendor`.
pub fn is_suffering_from_safari(user_agent: &str, vendor: &str) -> bool {
    ["iPad", "iPhone", "iPod"]
        .iter()
        .any(|device| user_agent.contains(device))
        || vendor == "Apple Computer, Inc."
}

/// Zoom limits depend on the display density, as the scale is in device pixels.
pub fn zoom_limits(device_pixel_ratio: f64) -> (f64, f64) {
    (
        js_round(0.4 * device_pixel_ratio).max(0.4),
        js_round(150.0 * device_pixel_ratio).min(180.0),
    )
}

/// Limits a zoom step so the resulting scale stays within the zoom limits.
pub fn clamp_zoom_factor(current_scale: f64, factor: f64, device_pixel_ratio: f64) -> f64 {
    let (min, max) = zoom_limits(device_pixel_ratio);
    if factor * current_scale < min && factor < 1.0 {
        min / current_scale
    } else if factor * current_scale > max && factor > 1.0 {
        max / current_scale
    } else {
        factor
    }
}

/// The zoom step for a mouse wheel movement of `delta_y` pixels:
/// a full step (100px) changes the scale by a quarter.
///
/// The original's formula turns negative for a single event of more than
/// 400px (fast trackpads); here one event zooms by a factor of 4 at most.
pub fn wheel_zoom_factor(delta_y: f64) -> f64 {
    let scaled = (delta_y * (0.25 / 100.0)).clamp(-0.75, 0.75);
    if delta_y < 0.0 {
        1.0 / (1.0 + scaled)
    } else {
        1.0 - scaled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    #[test]
    fn screen_and_map_round_trip() {
        let t = ViewTransform {
            scale: 2.5,
            tx: 10.0,
            ty: -4.0,
        };
        assert!(close(t.to_screen(4.0, 2.0), (20.0, 1.0)));
        assert!(close(t.to_map(20.0, 1.0), (4.0, 2.0)));
    }

    #[test]
    fn fit_centres_the_bounding_box() {
        let t = ViewTransform::fit(1100.0, 2000.0, (100.0, 200.0, 300.0, 300.0));
        assert!((t.scale - 5.0).abs() < 1e-9);
        // The box centre lands on the canvas centre.
        assert!(close(t.to_screen(200.0, 250.0), (550.0, 1000.0)));
        // A degenerate box falls back to the identity.
        assert_eq!(
            ViewTransform::fit(100.0, 100.0, (5.0, 5.0, 5.0, 5.0)),
            ViewTransform::default()
        );
    }

    #[test]
    fn zooming_keeps_the_anchor_in_place() {
        let mut t = ViewTransform {
            scale: 2.0,
            tx: 30.0,
            ty: 40.0,
        };
        let before = t.to_screen(12.0, 7.0);
        t.scale_around(1.5, 12.0, 7.0);
        assert!((t.scale - 3.0).abs() < 1e-9);
        assert!(close(t.to_screen(12.0, 7.0), before));
    }

    #[test]
    fn dragging_moves_the_anchor_under_the_pointer() {
        let mut t = ViewTransform {
            scale: 4.0,
            tx: 0.0,
            ty: 0.0,
        };
        let anchor = t.to_map(100.0, 100.0);
        t.drag_to(anchor, (140.0, 90.0));
        assert!(close(t.to_screen(anchor.0, anchor.1), (140.0, 90.0)));
        assert!((t.scale - 4.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_is_limited() {
        assert_eq!(zoom_limits(1.0), (0.4, 150.0));
        assert_eq!(zoom_limits(2.0), (1.0, 180.0));
        assert!((clamp_zoom_factor(1.0, 0.1, 1.0) - 0.4).abs() < 1e-9);
        assert!((clamp_zoom_factor(100.0, 2.0, 1.0) - 1.5).abs() < 1e-9);
        assert!((clamp_zoom_factor(10.0, 2.0, 1.0) - 2.0).abs() < 1e-9);
        // Already beyond the limit: moving back towards it is not hindered.
        assert!((clamp_zoom_factor(0.2, 1.2, 1.0) - 1.2).abs() < 1e-9);
    }

    #[test]
    fn wheel_steps() {
        assert!((wheel_zoom_factor(100.0) - 0.75).abs() < 1e-9);
        assert!((wheel_zoom_factor(-100.0) - 1.0 / 0.75).abs() < 1e-9);
        assert!((wheel_zoom_factor(0.0) - 1.0).abs() < 1e-9);
        // Huge deltas stay positive and bounded.
        assert!((wheel_zoom_factor(-600.0) - 4.0).abs() < 1e-9);
        assert!((wheel_zoom_factor(600.0) - 0.25).abs() < 1e-9);
    }

    #[test]
    fn hidpi_follows_the_original_including_safari() {
        let chrome = HiDpi::new(2.0, false);
        assert_eq!(chrome.px(22.5), 45.0);
        assert_eq!(HiDpi::new(1.0, false).px(22.5), 23.0);
        assert_eq!(HiDpi::new(1.5, false).px(5.5), 8.0);
        // Safari: values pass through unrounded, zoom limits as at density 1.
        let safari = HiDpi::new(3.0, true);
        assert_eq!(safari.px(22.5), 22.5);
        assert_eq!(zoom_limits(safari.zoom_ratio()), (0.4, 150.0));
        assert_eq!(zoom_limits(chrome.zoom_ratio()), (1.0, 180.0));

        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15";
        let mac_safari =
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Version/17.0 Safari/605.1.15";
        let chrome_ua =
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/120.0 Safari/537.36";
        // Chrome on iOS is WebKit underneath and counts as well.
        assert!(is_suffering_from_safari(iphone, "Google Inc."));
        assert!(is_suffering_from_safari(mac_safari, "Apple Computer, Inc."));
        assert!(!is_suffering_from_safari(chrome_ua, "Google Inc."));
        assert!(!is_suffering_from_safari("", ""));
    }
}
