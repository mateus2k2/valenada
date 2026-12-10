//! Plain logic of the settings pages: input sanitising and validation,
//! option ordering and labels, time conversion. Tested on the host.

use crate::api::types::{CleanRouteControlProperties, DoNotDisturbTime, MQTTConfiguration, Quirk};

// --- text inputs ---------------------------------------------------------

/// Reduces what the user typed or pasted to a host name: no scheme, nothing
/// from the first slash on (`utils.ts`, `extractHostFromUrl`).
pub fn extract_host_from_url(value: &str) -> String {
    let mut rest = value;
    if let Some(at) = value.find("://") {
        let scheme = &value[..at];
        if !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphabetic()) {
            rest = &value[at + 3..];
        }
    }
    rest.split('/').next().unwrap_or("").trim().to_owned()
}

/// Keeps what Home Assistant accepts in a topic: letters, digits, `_`, `-`
/// and, if allowed, `/`.
pub fn sanitize_string_for_mqtt(value: &str, allow_slashes: bool) -> String {
    value
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || (allow_slashes && *c == '/')
        })
        .collect()
}

/// What typing into the "Topic prefix" field yields.
pub fn sanitize_topic_prefix_input(value: &str) -> String {
    sanitize_string_for_mqtt(value, true).replace("//", "/")
}

/// The topic prefix as it is saved: without a leading or trailing slash.
pub fn sanitize_topic_prefix(value: &str) -> String {
    let value = value.strip_prefix('/').unwrap_or(value);
    value.strip_suffix('/').unwrap_or(value).to_owned()
}

/// What typing into the "Custom Friendly Name" dialog yields: letters,
/// digits, spaces and dashes, at most 24 characters.
pub fn sanitize_friendly_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-')
        .take(24)
        .collect()
}

/// Parses a whole number field like JavaScript's `parseInt` does for sane
/// input: leading digits count, anything else is no number.
pub fn parse_int(value: &str) -> Option<u64> {
    let value = value.trim();
    let digits = value.bytes().take_while(u8::is_ascii_digit).count();
    value[..digits].parse().ok()
}

// --- MQTT ----------------------------------------------------------------

/// The fields of the MQTT form that can be invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MqttField {
    Host,
    Port,
    Username,
    Certificate,
    Key,
}

/// The required fields that are empty (or, for the port, no port number).
/// Like the original, sub-sections are checked whether enabled or not; the
/// page only shows the fields of enabled sections.
pub fn mqtt_invalid_fields(config: &MQTTConfiguration, port_text: &str) -> Vec<MqttField> {
    let mut invalid = Vec::new();
    if config.connection.host.is_empty() {
        invalid.push(MqttField::Host);
    }
    if parse_port(port_text).is_none() {
        invalid.push(MqttField::Port);
    }
    let auth = &config.connection.authentication;
    if auth.credentials.username.is_empty() {
        invalid.push(MqttField::Username);
    }
    if auth.client_certificate.certificate.is_empty() {
        invalid.push(MqttField::Certificate);
    }
    if auth.client_certificate.key.is_empty() {
        invalid.push(MqttField::Key);
    }
    invalid
}

/// A TCP port from a text field.
pub fn parse_port(value: &str) -> Option<u16> {
    let port = parse_int(value)?;
    u16::try_from(port).ok().filter(|p| *p > 0)
}

/// The two variable parts of the topic preview: prefix and identifier, each
/// falling back to the default when left empty.
pub fn mqtt_topic_preview(
    config: &MQTTConfiguration,
    default_prefix: &str,
    default_identifier: &str,
) -> (String, String) {
    let prefix = sanitize_topic_prefix(&config.customizations.topic_prefix);
    let prefix = if prefix.is_empty() {
        default_prefix.to_owned()
    } else {
        prefix
    };
    let identifier = if config.identity.identifier.is_empty() {
        default_identifier.to_owned()
    } else {
        config.identity.identifier.clone()
    };
    (prefix, identifier)
}

/// The configuration as it is sent: with the topic prefix cleaned up.
pub fn mqtt_config_for_saving(config: &MQTTConfiguration, port: u16) -> MQTTConfiguration {
    let mut config = config.clone();
    config.connection.port = port;
    config.customizations.topic_prefix = sanitize_topic_prefix(&config.customizations.topic_prefix);
    config
}

/// Headline for an MQTT status state.
pub fn mqtt_state_label(state: &str) -> &'static str {
    match state {
        "disconnected" => "Disconnected",
        "ready" => "Connected",
        "init" => "Connecting/Reconfiguring",
        "lost" | "alert" => "Connection error",
        _ => "Unknown",
    }
}

// --- NTP -----------------------------------------------------------------

pub const MS_PER_HOUR: u64 = 3_600_000;

/// The NTP form's numeric fields, parsed: port, interval and timeout in
/// milliseconds. `None` while any of them is not a number.
pub fn parse_ntp_numbers(port: &str, hours: &str, seconds: &str) -> Option<(u16, u64, u64)> {
    Some((
        parse_port(port)?,
        parse_int(hours)?.checked_mul(MS_PER_HOUR)?,
        parse_int(seconds)?.checked_mul(1000)?,
    ))
}

/// A duration in a coarser unit for a number field: "8", or "1.5".
pub fn format_ratio(value: u64, unit: u64) -> String {
    if unit == 0 {
        return String::new();
    }
    if value.is_multiple_of(unit) {
        (value / unit).to_string()
    } else {
        format!("{}", value as f64 / unit as f64)
    }
}

// --- Wi-Fi ---------------------------------------------------------------

/// Signal strength in bars, 0 to 4 (thresholds as in Android 7.1.2).
pub fn wifi_signal_bars(signal: Option<f64>) -> u8 {
    match signal {
        None => 4,
        Some(s) if s >= -55.0 => 4,
        Some(s) if s >= -66.0 => 3,
        Some(s) if s >= -77.0 => 2,
        Some(s) if s >= -88.0 => 1,
        Some(_) => 0,
    }
}

// --- do not disturb ------------------------------------------------------

/// "07:05".
pub fn format_time(hour: u8, minute: u8) -> String {
    format!("{hour:02}:{minute:02}")
}

/// Parses the value of a time input ("07:05", "07:05:00").
pub fn parse_time(value: &str) -> Option<(u8, u8)> {
    let mut parts = value.split(':');
    let hour: u8 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next()?.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// Moves a time of day by `minutes` (may be negative), wrapping at midnight.
pub fn shift_time(hour: u8, minute: u8, minutes: i32) -> (u8, u8) {
    let total = (i32::from(hour) * 60 + i32::from(minute) + minutes).rem_euclid(24 * 60);
    // INFALLIBLE: `total` is within one day, so both parts fit into a u8.
    ((total / 60) as u8, (total % 60) as u8)
}

/// A UTC time of day in local time. `timezone_offset` is what JavaScript's
/// `Date.getTimezoneOffset()` returns: UTC minus local time, in minutes.
pub fn utc_to_local(time: DoNotDisturbTime, timezone_offset: i32) -> (u8, u8) {
    shift_time(time.hour, time.minute, -timezone_offset)
}

/// The inverse of [`utc_to_local`].
pub fn local_to_utc(hour: u8, minute: u8, timezone_offset: i32) -> DoNotDisturbTime {
    let (hour, minute) = shift_time(hour, minute, timezone_offset);
    DoNotDisturbTime { hour, minute }
}

// --- robot options -------------------------------------------------------

/// Value, label and position of the choices of a selectable setting.
pub type OptionTable = &'static [(&'static str, &'static str)];

pub const CARPET_SENSOR_MODES: OptionTable = &[
    ("lift", "Lift Mop"),
    ("avoid", "Avoid Carpet"),
    ("detach", "Detach Mop"),
    ("off", "None"),
];

pub const AUTO_EMPTY_INTERVALS: OptionTable = &[
    ("frequent", "Frequent"),
    ("normal", "Normal"),
    ("infrequent", "Infrequent"),
    ("off", "Off"),
];

pub const AUTO_EMPTY_DURATIONS: OptionTable = &[
    ("auto", "Auto"),
    ("short", "Short"),
    ("medium", "Medium"),
    ("long", "Long"),
];

pub const MOP_WASH_TEMPERATURES: OptionTable = &[
    ("cold", "Cold"),
    ("warm", "Warm"),
    ("hot", "Hot"),
    ("scalding", "Scalding"),
    ("boiling", "Boiling"),
];

pub const MOP_DRYING_TIMES: OptionTable = &[
    ("2h", "2 Hours"),
    ("3h", "3 Hours"),
    ("4h", "4 Hours"),
    ("5h", "5 Hours"),
    ("quiet", "Quiet"),
    ("cold", "Cold"),
];

pub const CLEAN_ROUTES: OptionTable = &[
    ("quick", "Quick"),
    ("normal", "Normal"),
    ("intensive", "Intensive"),
    ("deep", "Deep"),
];

pub const UPDATE_PROVIDERS: OptionTable = &[("github", "Release"), ("github_nightly", "Nightly")];

/// The supported values in the table's order, each with its label. Values
/// the table does not know come last, labelled with the value itself (the
/// original would show an empty entry).
pub fn sorted_options(supported: &[String], table: OptionTable) -> Vec<(String, String)> {
    let position = |value: &str| {
        table
            .iter()
            .position(|(v, _)| *v == value)
            .unwrap_or(table.len())
    };
    let mut values: Vec<&String> = supported.iter().collect();
    // Stable, so unknown values keep the order the robot reported them in.
    values.sort_by_key(|v| position(v));
    values
        .into_iter()
        .map(|value| {
            let label = table
                .iter()
                .find(|(v, _)| v == value)
                .map_or(value.as_str(), |(_, label)| label);
            (value.clone(), label.to_owned())
        })
        .collect()
}

fn quoted_route_labels(routes: &[String]) -> Vec<String> {
    routes
        .iter()
        .map(|route| {
            let label = CLEAN_ROUTES
                .iter()
                .find(|(v, _)| v == route)
                .map_or("unknown", |(_, label)| label);
            format!("\"{label}\"")
        })
        .collect()
}

/// The explanation below "Clean Route", naming the routes with restrictions.
pub fn clean_route_description(properties: Option<&CleanRouteControlProperties>) -> String {
    let mut description = "Trade speed for thoroughness and vice-versa.".to_owned();
    if let Some(properties) = properties {
        if !properties.mop_only.is_empty() {
            let labels = quoted_route_labels(&properties.mop_only);
            let verb = if labels.len() > 1 { "apply" } else { "applies" };
            description.push_str(&format!(" {} only {verb} when mopping.", labels.join(", ")));
        }
        if !properties.one_time.is_empty() {
            let labels = quoted_route_labels(&properties.one_time);
            let verb = if labels.len() > 1 { "are" } else { "is" };
            description.push_str(&format!(" {} {verb} one-time only.", labels.join(", ")));
        }
    }
    description
}

/// The explanation below "Mop Drying Time".
pub fn mop_drying_time_description(supported: Option<&[String]>) -> String {
    let mut description =
        "Select how long the mop should be dried with hot air after a cleanup.".to_owned();
    if supported.is_some_and(|s| s.iter().any(|d| d == "cold")) {
        description
            .push_str(" \"Cold\" disables the heater and compensates with far longer runtimes.");
    }
    description
}

/// The summary below the "System Options" link; `None` when the robot has
/// none of the features (then there is no link).
pub fn system_options_label(
    voice_packs: bool,
    do_not_disturb: bool,
    speaker_volume: bool,
    speaker_test: bool,
) -> Option<String> {
    if !(voice_packs || do_not_disturb || speaker_volume || speaker_test) {
        return None;
    }
    let mut parts = Vec::new();
    if voice_packs {
        parts.push("Voice packs");
    }
    if do_not_disturb {
        parts.push("Do not disturb");
    }
    if speaker_volume && speaker_test {
        parts.push("Speaker settings");
    }
    Some(parts.join(", "))
}

/// Quirks ordered by title, ignoring case.
pub fn sorted_quirks(mut quirks: Vec<Quirk>) -> Vec<Quirk> {
    quirks.sort_by_key(|q| q.title.to_lowercase());
    quirks
}

// --- Valetudo options ----------------------------------------------------

/// Where the duststreamer binary belongs: next to the Valetudo executable.
pub fn duststreamer_path(exec_path: &str) -> Option<String> {
    if exec_path.is_empty() {
        return None;
    }
    let separator = if exec_path.contains('/') { '/' } else { '\\' };
    let directory = exec_path.rfind(separator).map_or("", |i| &exec_path[..=i]);
    Some(format!("{directory}duststreamer"))
}

/// The seconds left on the "I understand" button of the camera streaming
/// dialog.
pub fn understand_label(seconds_remaining: u32) -> String {
    if seconds_remaining > 0 {
        format!("I understand ({seconds_remaining}s)")
    } else {
        "I understand".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    fn mqtt_config() -> MQTTConfiguration {
        serde_json::from_str(
            r#"{"enabled":false,"connection":{"host":"foobar.example","port":1883,"tls":{"enabled":false,"ca":"","ignoreCertificateErrors":false},"authentication":{"credentials":{"enabled":false,"username":"","password":""},"clientCertificate":{"enabled":false,"certificate":"","key":""}}},"identity":{"identifier":""},"customizations":{"topicPrefix":""},"optionalExposedCapabilities":[]}"#,
        )
        .expect("sample config")
    }

    #[test]
    fn hosts() {
        assert_eq!(extract_host_from_url("mqtt://broker.lan/"), "broker.lan");
        assert_eq!(extract_host_from_url("https://a.b:8883/x/y"), "a.b:8883");
        assert_eq!(extract_host_from_url(" 192.168.1.2 "), "192.168.1.2");
        assert_eq!(extract_host_from_url("pool.ntp.org"), "pool.ntp.org");
        // Only letters make a scheme.
        assert_eq!(extract_host_from_url("1://x"), "1:");
        assert_eq!(extract_host_from_url(""), "");
    }

    #[test]
    fn mqtt_sanitising() {
        assert_eq!(
            sanitize_string_for_mqtt("my robot/#1_a-b", false),
            "myrobot1_a-b"
        );
        assert_eq!(sanitize_string_for_mqtt("a/b c", true), "a/bc");
        assert_eq!(sanitize_topic_prefix_input("home//vac um+"), "home/vacum");
        assert_eq!(sanitize_topic_prefix("/home/vac/"), "home/vac");
        assert_eq!(sanitize_topic_prefix("home"), "home");
        assert_eq!(sanitize_topic_prefix("/"), "");
    }

    #[test]
    fn friendly_names() {
        assert_eq!(sanitize_friendly_name("Röbby_the 2nd!"), "Rbbythe 2nd");
        assert_eq!(sanitize_friendly_name(&"x".repeat(40)).len(), 24);
    }

    #[test]
    fn numbers() {
        assert_eq!(parse_int("12"), Some(12));
        assert_eq!(parse_int(" 12abc"), Some(12));
        assert_eq!(parse_int(""), None);
        assert_eq!(parse_int("abc"), None);
        assert_eq!(parse_port("1883"), Some(1883));
        assert_eq!(parse_port("0"), None);
        assert_eq!(parse_port("70000"), None);
    }

    #[test]
    fn mqtt_validation() {
        let mut config = mqtt_config();
        assert_eq!(
            mqtt_invalid_fields(&config, "1883"),
            [MqttField::Username, MqttField::Certificate, MqttField::Key]
        );
        config.connection.host.clear();
        config.connection.authentication.credentials.username = "u".into();
        assert_eq!(
            mqtt_invalid_fields(&config, "x"),
            [
                MqttField::Host,
                MqttField::Port,
                MqttField::Certificate,
                MqttField::Key
            ]
        );
    }

    #[test]
    fn mqtt_topic_and_saving() {
        let mut config = mqtt_config();
        assert_eq!(
            mqtt_topic_preview(&config, "valetudo", "Robby"),
            ("valetudo".to_owned(), "Robby".to_owned())
        );
        config.customizations.topic_prefix = "/home/".into();
        config.identity.identifier = "vac".into();
        assert_eq!(
            mqtt_topic_preview(&config, "valetudo", "Robby"),
            ("home".to_owned(), "vac".to_owned())
        );
        let saved = mqtt_config_for_saving(&config, 8883);
        assert_eq!(saved.customizations.topic_prefix, "home");
        assert_eq!(saved.connection.port, 8883);
        assert_eq!(mqtt_state_label("lost"), "Connection error");
        assert_eq!(mqtt_state_label("ready"), "Connected");
    }

    #[test]
    fn ntp_numbers() {
        assert_eq!(
            parse_ntp_numbers("123", "8", "10"),
            Some((123, 8 * MS_PER_HOUR, 10_000))
        );
        assert_eq!(parse_ntp_numbers("123", "", "10"), None);
        assert_eq!(format_ratio(28_800_000, MS_PER_HOUR), "8");
        assert_eq!(format_ratio(5_400_000, MS_PER_HOUR), "1.5");
        assert_eq!(format_ratio(10_000, 1000), "10");
    }

    #[test]
    fn wifi_bars() {
        assert_eq!(wifi_signal_bars(None), 4);
        assert_eq!(wifi_signal_bars(Some(-55.0)), 4);
        assert_eq!(wifi_signal_bars(Some(-60.0)), 3);
        assert_eq!(wifi_signal_bars(Some(-77.0)), 2);
        assert_eq!(wifi_signal_bars(Some(-80.0)), 1);
        assert_eq!(wifi_signal_bars(Some(-95.0)), 0);
    }

    #[test]
    fn times() {
        assert_eq!(format_time(7, 5), "07:05");
        assert_eq!(parse_time("07:05"), Some((7, 5)));
        assert_eq!(parse_time("23:59:30"), Some((23, 59)));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time(""), None);
        // Berlin in winter: getTimezoneOffset() is -60.
        let utc = DoNotDisturbTime {
            hour: 22,
            minute: 0,
        };
        assert_eq!(utc_to_local(utc, -60), (23, 0));
        assert_eq!(local_to_utc(23, 0, -60), utc);
        // Wrapping over midnight, both ways, with a half-hour zone.
        let utc = DoNotDisturbTime {
            hour: 23,
            minute: 45,
        };
        assert_eq!(utc_to_local(utc, -330), (5, 15));
        assert_eq!(local_to_utc(5, 15, -330), utc);
        assert_eq!(
            local_to_utc(1, 0, 480),
            DoNotDisturbTime { hour: 9, minute: 0 }
        );
        assert_eq!(
            utc_to_local(DoNotDisturbTime { hour: 1, minute: 0 }, 480),
            (17, 0)
        );
    }

    #[test]
    fn options_follow_the_table() {
        let options = sorted_options(
            &strings(&["off", "lift", "new", "avoid"]),
            CARPET_SENSOR_MODES,
        );
        let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["Lift Mop", "Avoid Carpet", "None", "new"]);
        assert_eq!(options[2].0, "off");
        let options = sorted_options(&strings(&["cold", "5h", "2h"]), MOP_DRYING_TIMES);
        assert_eq!(options[0], ("2h".to_owned(), "2 Hours".to_owned()));
        assert_eq!(options[2].1, "Cold");
    }

    #[test]
    fn descriptions() {
        assert_eq!(
            clean_route_description(None),
            "Trade speed for thoroughness and vice-versa."
        );
        let properties = CleanRouteControlProperties {
            supported_routes: strings(&["quick", "normal", "intensive", "deep"]),
            mop_only: strings(&["deep"]),
            one_time: strings(&["intensive", "deep"]),
        };
        assert_eq!(
            clean_route_description(Some(&properties)),
            "Trade speed for thoroughness and vice-versa. \"Deep\" only applies when mopping. \"Intensive\", \"Deep\" are one-time only."
        );
        assert!(mop_drying_time_description(Some(&strings(&["2h", "cold"]))).contains("\"Cold\""));
        assert!(!mop_drying_time_description(Some(&strings(&["2h"]))).contains("\"Cold\""));
        assert!(!mop_drying_time_description(None).contains("\"Cold\""));
    }

    #[test]
    fn system_options() {
        assert_eq!(system_options_label(false, false, false, false), None);
        assert_eq!(
            system_options_label(true, true, true, true).as_deref(),
            Some("Voice packs, Do not disturb, Speaker settings")
        );
        // The speaker settings need both capabilities; the link not.
        assert_eq!(
            system_options_label(false, false, true, false).as_deref(),
            Some("")
        );
    }

    #[test]
    fn quirks_are_sorted_by_title() {
        let quirk = |title: &str| Quirk {
            id: title.to_owned(),
            options: Vec::new(),
            title: title.to_owned(),
            description: String::new(),
            value: String::new(),
        };
        let sorted = sorted_quirks(vec![quirk("beta"), quirk("Alpha"), quirk("Gamma")]);
        let titles: Vec<&str> = sorted.iter().map(|q| q.title.as_str()).collect();
        assert_eq!(titles, ["Alpha", "beta", "Gamma"]);
    }

    #[test]
    fn valetudo_options() {
        assert_eq!(
            duststreamer_path("/data/valetudo").as_deref(),
            Some("/data/duststreamer")
        );
        assert_eq!(
            duststreamer_path("C:\\tools\\valetudo.exe").as_deref(),
            Some("C:\\tools\\duststreamer")
        );
        assert_eq!(
            duststreamer_path("valetudo").as_deref(),
            Some("duststreamer")
        );
        assert_eq!(duststreamer_path(""), None);
        assert_eq!(understand_label(60), "I understand (60s)");
        assert_eq!(understand_label(0), "I understand");
    }
}
