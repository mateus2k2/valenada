//! The arithmetic of `components/RatioBar.tsx`: a bar split into coloured
//! partitions of a total.

/// One part of the whole.
#[derive(Clone, Debug, PartialEq)]
pub struct RatioBarPartition {
    pub label: String,
    /// Shown as tooltip of the bar segment.
    pub value_label: Option<String>,
    pub value: f64,
    /// A CSS colour.
    pub color: String,
}

/// A partition with its place on the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct RatioBarSegment {
    pub label: String,
    pub value_label: Option<String>,
    pub color: String,
    /// Where the segment ends, in percent of the bar (0 to 100).
    pub end_percent: f64,
}

/// Places the partitions one after the other. A total of zero (or less)
/// yields empty segments instead of dividing by zero.
pub fn segments(total: f64, partitions: &[RatioBarPartition]) -> Vec<RatioBarSegment> {
    let mut end = 0.0;
    partitions
        .iter()
        .map(|p| {
            if total > 0.0 && p.value.is_finite() {
                end += p.value / total * 100.0;
            }
            RatioBarSegment {
                label: p.label.clone(),
                value_label: p.value_label.clone(),
                color: p.color.clone(),
                end_percent: end.clamp(0.0, 100.0),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(value: f64) -> RatioBarPartition {
        RatioBarPartition {
            label: format!("{value}"),
            value_label: None,
            value,
            color: "red".to_owned(),
        }
    }

    #[test]
    fn segments_accumulate() {
        let s = segments(200.0, &[part(50.0), part(100.0)]);
        assert_eq!(s[0].end_percent, 25.0);
        assert_eq!(s[1].end_percent, 75.0);
    }

    #[test]
    fn degenerate_totals() {
        assert!(segments(0.0, &[part(5.0)])
            .iter()
            .all(|s| s.end_percent == 0.0));
        assert_eq!(
            segments(10.0, &[part(8.0), part(8.0)])[1].end_percent,
            100.0
        );
        assert_eq!(segments(10.0, &[part(f64::NAN)])[0].end_percent, 0.0);
    }
}
