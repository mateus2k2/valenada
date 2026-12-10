//! Robot paths: thinning out the point list before it is stroked.

/// Squared distance from `p` to the segment `a`-`b`.
fn segment_distance_sq(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    (p.0 - cx).powi(2) + (p.1 - cy).powi(2)
}

/// Simplifies a polyline given as `[x0, y0, x1, y1, ...]`.
///
/// Two passes, as the original does: first points closer than `tolerance` to
/// the previously kept point are dropped, then Ramer-Douglas-Peucker removes
/// points that deviate less than `tolerance` from the line through their
/// neighbours. First and last point always survive.
pub fn simplify(points: &[i64], tolerance: f64) -> Vec<(f64, f64)> {
    let all: Vec<(f64, f64)> = points
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| (p[0] as f64, p[1] as f64))
        .collect();
    if all.len() <= 2 {
        return all;
    }
    let tolerance_sq = tolerance * tolerance;

    // Pass 1: radial distance.
    let mut near: Vec<(f64, f64)> = vec![all[0]];
    for &p in &all[1..] {
        // INFALLIBLE: `near` starts with one element and only grows.
        let last = near[near.len() - 1];
        if (p.0 - last.0).powi(2) + (p.1 - last.1).powi(2) > tolerance_sq {
            near.push(p);
        }
    }
    let end = all[all.len() - 1];
    if near[near.len() - 1] != end {
        near.push(end);
    }
    if near.len() <= 2 {
        return near;
    }

    // Pass 2: Douglas-Peucker with an explicit stack (paths can be long).
    let mut keep = vec![false; near.len()];
    keep[0] = true;
    keep[near.len() - 1] = true;
    let mut stack = vec![(0usize, near.len() - 1)];
    while let Some((first, last)) = stack.pop() {
        let mut worst = (tolerance_sq, None);
        for i in first + 1..last {
            let d = segment_distance_sq(near[i], near[first], near[last]);
            if d > worst.0 {
                worst = (d, Some(i));
            }
        }
        if let Some(i) = worst.1 {
            keep[i] = true;
            stack.push((first, i));
            stack.push((i, last));
        }
    }
    near.into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_inputs_are_returned_as_they_are() {
        assert!(simplify(&[], 0.8).is_empty());
        assert_eq!(simplify(&[1, 2], 0.8), vec![(1.0, 2.0)]);
        assert_eq!(simplify(&[1, 2, 3, 4], 0.8), vec![(1.0, 2.0), (3.0, 4.0)]);
        // A dangling coordinate is ignored.
        assert_eq!(simplify(&[1, 2, 3], 0.8), vec![(1.0, 2.0)]);
    }

    #[test]
    fn collinear_points_collapse_and_corners_stay() {
        let line = [0, 0, 10, 0, 20, 0, 30, 0, 30, 10, 30, 20];
        assert_eq!(
            simplify(&line, 0.8),
            vec![(0.0, 0.0), (30.0, 0.0), (30.0, 20.0)]
        );
    }

    #[test]
    fn small_wiggles_are_removed_but_real_detours_kept() {
        // A deviation of 0.5 is below the tolerance, one of 5 is not.
        let wiggle = [0, 0, 100, 0, 200, 0];
        assert_eq!(simplify(&wiggle, 0.8).len(), 2);
        let detour = [0, 0, 100, 5, 200, 0];
        assert_eq!(simplify(&detour, 0.8).len(), 3);
        // Duplicates of the previous point vanish in the first pass.
        let dup = [0, 0, 0, 0, 0, 0, 50, 50];
        assert_eq!(simplify(&dup, 0.8), vec![(0.0, 0.0), (50.0, 50.0)]);
    }
}
