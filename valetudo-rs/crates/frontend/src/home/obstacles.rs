//! Tapping an obstacle on the live map opens a dialog with its label and,
//! if the robot keeps pictures of obstacles, its picture
//! (`map/structures/map_structures/ObstacleMapStructure.tsx`).

use crate::map::structures::{MapStructure, Point};
use crate::map::transform::{HiDpi, ViewTransform};

/// What the obstacle dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TappedObstacle {
    pub label: Option<String>,
    /// The id of the obstacle's picture, if it has one.
    pub id: Option<String>,
}

/// How far (in canvas pixels, in x and y) a tap may be from an obstacle's
/// centre to count. `None` when the map is zoomed out too far for obstacles
/// to be tapped at all. `icon_width` is the natural width of the obstacle
/// icon, which is drawn at an eighth of the map scale.
///
/// As in the original, the display density is applied twice
/// (`getIconSize`, then `calculateBoxAroundPoint`).
pub fn obstacle_tap_padding(scale: f64, hidpi: HiDpi, icon_width: f64) -> Option<f64> {
    if scale < hidpi.px(6.0) {
        return None;
    }
    let width = hidpi.px(icon_width) * scale / hidpi.px(8.0);
    Some(hidpi.px(width / 2.0))
}

/// The obstacle under a tap at `point` (canvas pixels), if any. Later
/// structures are drawn on top, so they win.
pub fn tapped_obstacle(
    structures: &[MapStructure],
    view: &ViewTransform,
    point: Point,
    padding: f64,
) -> Option<TappedObstacle> {
    structures.iter().rev().find_map(|structure| {
        let MapStructure::Obstacle { at, label, id } = structure else {
            return None;
        };
        let (x, y) = view.to_screen(at.0, at.1);
        let inside = (point.0 - x).abs() <= padding && (point.1 - y).abs() <= padding;
        inside.then(|| TappedObstacle {
            label: label.clone(),
            id: id.clone(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: ViewTransform = ViewTransform {
        scale: 10.0,
        tx: 100.0,
        ty: 50.0,
    };

    fn obstacle(x: f64, y: f64, label: &str, id: Option<&str>) -> MapStructure {
        MapStructure::Obstacle {
            at: (x, y),
            label: Some(label.to_owned()),
            id: id.map(str::to_owned),
        }
    }

    #[test]
    fn padding_follows_zoom_and_density() {
        let plain = HiDpi::new(1.0, false);
        // Too far out: obstacles are not tappable.
        assert_eq!(obstacle_tap_padding(5.9, plain, 32.0), None);
        // 32px icon at scale 16: drawn 64px wide, so 32px either way.
        assert_eq!(obstacle_tap_padding(16.0, plain, 32.0), Some(32.0));
        // On a 2x display everything is in device pixels; the threshold
        // doubles, and so does the box (density applied twice).
        let retina = HiDpi::new(2.0, false);
        assert_eq!(obstacle_tap_padding(11.9, retina, 32.0), None);
        assert_eq!(obstacle_tap_padding(16.0, retina, 32.0), Some(64.0));
    }

    #[test]
    fn taps_find_the_obstacle_under_them() {
        let structures = [
            MapStructure::Charger((0.0, 0.0)),
            obstacle(10.0, 10.0, "Sock (87%)", Some("abc")),
            obstacle(40.0, 10.0, "Cable (50%)", None),
        ];
        // Obstacle one is at (200, 150) on screen, two at (500, 150).
        let hit = tapped_obstacle(&structures, &VIEW, (210.0, 140.0), 20.0).expect("hit");
        assert_eq!(hit.label.as_deref(), Some("Sock (87%)"));
        assert_eq!(hit.id.as_deref(), Some("abc"));
        let hit = tapped_obstacle(&structures, &VIEW, (500.0, 170.0), 20.0).expect("on the edge");
        assert_eq!((hit.label.as_deref(), hit.id), (Some("Cable (50%)"), None));
        assert_eq!(
            tapped_obstacle(&structures, &VIEW, (350.0, 150.0), 20.0),
            None
        );
        assert_eq!(
            tapped_obstacle(&structures, &VIEW, (200.0, 171.0), 20.0),
            None
        );
        // Other structures are not obstacles.
        assert_eq!(
            tapped_obstacle(&structures, &VIEW, (100.0, 50.0), 20.0),
            None
        );
    }

    #[test]
    fn overlapping_obstacles_give_the_top_one() {
        let structures = [
            obstacle(10.0, 10.0, "below", None),
            obstacle(10.5, 10.0, "above", None),
        ];
        let hit = tapped_obstacle(&structures, &VIEW, (202.0, 150.0), 20.0).expect("hit");
        assert_eq!(hit.label.as_deref(), Some("above"));
    }
}
