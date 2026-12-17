//! Text formatting shared by several pages (the original's `utils.ts`).

use crate::api::types::{ValetudoDataPoint, ValetudoDataPointType};
use crate::i18n::tr;

/// "1d 02h 03m 04s"; days and seconds can be left out.
pub fn seconds_to_humans(seconds: u64, show_seconds: bool, show_days: bool) -> String {
    let mut out = if show_days {
        format!(
            "{}d {:02}h {:02}m",
            seconds / 86400,
            seconds % 86400 / 3600,
            seconds % 3600 / 60
        )
    } else {
        format!("{:02}h {:02}m", seconds / 3600, seconds % 3600 / 60)
    };
    if show_seconds {
        out.push_str(&format!(" {:02}s", seconds % 60));
    }
    out
}

pub fn bytes_to_humans(bytes: f64) -> String {
    const KIB: f64 = 1024.0;
    if bytes >= KIB * KIB * KIB {
        format!("{:.2} GiB", bytes / KIB / KIB / KIB)
    } else if bytes >= KIB * KIB {
        format!("{:.2} MiB", bytes / KIB / KIB)
    } else if bytes >= KIB {
        format!("{:.2} KiB", bytes / KIB)
    } else {
        format!("{bytes} bytes")
    }
}

/// The display name of a consumable, e.g. "Right Brush".
pub fn consumable_name(type_: &str, sub_type: Option<&str>) -> String {
    let sub = match sub_type {
        Some("main") => "Main",
        Some("secondary") => "Secondary",
        Some("side_right") => "Right",
        Some("side_left") => "Left",
        Some("dock") => "Dock",
        Some("sensor") => "Sensor",
        Some("wheel") => "Wheel",
        _ => "",
    };
    let main = match type_ {
        "brush" => "Brush",
        "filter" => "Filter",
        "cleaning" => "Cleaning",
        "mop" => "Mop",
        "detergent" => "Detergent",
        "bin" => "Bin",
        _ => "",
    };
    let name = format!("{sub} {main}");
    let name = name.trim();
    if name.is_empty() {
        format!(
            "Unknown consumable: {type_}, {}",
            sub_type.unwrap_or("undefined")
        )
    } else {
        name.to_owned()
    }
}

pub fn stat_name(stat: &ValetudoDataPoint) -> &'static str {
    match stat.type_ {
        ValetudoDataPointType::Area => "Area",
        ValetudoDataPointType::Time => "Time",
        ValetudoDataPointType::Count => "Count",
    }
}

pub fn stat_value(stat: &ValetudoDataPoint) -> String {
    match stat.type_ {
        ValetudoDataPointType::Area => format!("{:06.2} m²", stat.value / 10000.0),
        ValetudoDataPointType::Time => seconds_to_humans(stat.value.max(0.0) as u64, true, false),
        ValetudoDataPointType::Count => stat.value.to_string(),
    }
}

/// How long ago something happened, given both times in milliseconds since
/// the epoch. `None` once it is a day or more ago: callers then show the date.
pub fn relative_time(timestamp_ms: f64, now_ms: f64) -> Option<String> {
    let seconds = ((now_ms - timestamp_ms) / 1000.0).floor();
    if seconds < 0.0 {
        return Some(tr("In the future"));
    }
    if seconds < 60.0 {
        return Some(tr("Just now"));
    }
    let plural = |n: f64| if n == 1.0 { "" } else { "s" };
    let minutes = (seconds / 60.0).floor();
    if minutes < 60.0 {
        return Some(format!("{minutes} minute{} ago", plural(minutes)));
    }
    let hours = (minutes / 60.0).floor();
    if hours < 24.0 {
        return Some(format!("{hours} hour{} ago", plural(hours)));
    }
    None
}

/// "2024-01-31 09:05:00" from broken-down local time.
pub fn format_8601ish(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> String {
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(type_: ValetudoDataPointType, value: f64) -> ValetudoDataPoint {
        ValetudoDataPoint {
            timestamp: String::new(),
            type_,
            value,
        }
    }

    #[test]
    fn durations_and_sizes() {
        assert_eq!(seconds_to_humans(93784, true, true), "1d 02h 03m 04s");
        assert_eq!(seconds_to_humans(93784, false, true), "1d 02h 03m");
        assert_eq!(seconds_to_humans(93784, true, false), "26h 03m 04s");
        assert_eq!(seconds_to_humans(59, false, false), "00h 00m");
        assert_eq!(bytes_to_humans(512.0), "512 bytes");
        assert_eq!(bytes_to_humans(1536.0), "1.50 KiB");
        assert_eq!(bytes_to_humans(5.0 * 1024.0 * 1024.0), "5.00 MiB");
        assert_eq!(bytes_to_humans(3.25 * 1024.0 * 1024.0 * 1024.0), "3.25 GiB");
    }

    #[test]
    fn consumables() {
        assert_eq!(consumable_name("brush", Some("side_right")), "Right Brush");
        assert_eq!(consumable_name("filter", Some("main")), "Main Filter");
        assert_eq!(consumable_name("mop", Some("all")), "Mop");
        assert_eq!(consumable_name("bin", None), "Bin");
        assert_eq!(
            consumable_name("laser", Some("odd")),
            "Unknown consumable: laser, odd"
        );
    }

    #[test]
    fn statistics() {
        let area = stat(ValetudoDataPointType::Area, 123_456.0);
        assert_eq!(
            (stat_name(&area), stat_value(&area).as_str()),
            ("Area", "012.35 m²")
        );
        let time = stat(ValetudoDataPointType::Time, 3725.0);
        assert_eq!(stat_value(&time), "01h 02m 05s");
        assert_eq!(stat_value(&stat(ValetudoDataPointType::Count, 12.0)), "12");
    }

    #[test]
    fn relative_times() {
        let now = 1_700_000_000_000.0;
        let ago = |s: f64| relative_time(now - s * 1000.0, now);
        assert_eq!(ago(-5.0).as_deref(), Some("In the future"));
        assert_eq!(ago(59.0).as_deref(), Some("Just now"));
        assert_eq!(ago(60.0).as_deref(), Some("1 minute ago"));
        assert_eq!(ago(150.0).as_deref(), Some("2 minutes ago"));
        assert_eq!(ago(3600.0).as_deref(), Some("1 hour ago"));
        assert_eq!(ago(23.5 * 3600.0).as_deref(), Some("23 hours ago"));
        assert_eq!(ago(24.0 * 3600.0), None);
        assert_eq!(format_8601ish(2024, 1, 31, 9, 5, 0), "2024-01-31 09:05:00");
    }
}
