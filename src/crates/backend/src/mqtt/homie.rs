//! The Homie convention's vocabulary: device states, data types, and the
//! conversion of values to and from their MQTT payloads.

use serde_json::Value as Json;
use valetudo_types::core::json_number;

/// The device lifecycle state published at `$state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomieState {
    /// Being configured or reconfigured.
    Init,
    Ready,
    /// Shut down cleanly.
    Disconnected,
    /// Gone without saying goodbye; also the last will.
    Lost,
    Alert,
}

impl HomieState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Ready => "ready",
            Self::Disconnected => "disconnected",
            Self::Lost => "lost",
            Self::Alert => "alert",
        }
    }
}

/// `$datatype` of a property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataType {
    String,
    /// A number, rounded on the way out.
    Integer,
    Float,
    Boolean,
    /// A string out of the comma separated list in `$format`.
    Enum,
    Color,
    DateTime,
    /// A number of seconds, sent as an ISO 8601 duration.
    Duration,
}

impl DataType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Float => "float",
            Self::Boolean => "boolean",
            Self::Enum => "enum",
            Self::Color => "color",
            Self::DateTime => "datetime",
            Self::Duration => "duration",
        }
    }
}

/// What a property getter returns.
#[derive(Clone, Debug, PartialEq)]
pub enum HomieValue {
    /// `Json::Null` means "nothing to publish".
    Json(Json),
    /// Raw bytes; only string properties may send them.
    Bytes(Vec<u8>),
}

impl From<Json> for HomieValue {
    fn from(value: Json) -> Self {
        Self::Json(value)
    }
}

impl From<&str> for HomieValue {
    fn from(value: &str) -> Self {
        Self::Json(Json::String(value.to_owned()))
    }
}

/// A payload ready to be published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Text(String),
    Bytes(Vec<u8>),
}

impl Payload {
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes,
        }
    }

    /// The length the original counts in its statistics: UTF-16 code units
    /// of a string, bytes of a buffer.
    pub fn counted_length(&self) -> u64 {
        match self {
            Self::Text(text) => text.encode_utf16().count() as u64,
            Self::Bytes(bytes) => bytes.len() as u64,
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        match self {
            Self::Text(text) => text.into_bytes(),
            Self::Bytes(bytes) => bytes,
        }
    }
}

impl From<String> for Payload {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for Payload {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

/// `"true"` or `"false"`.
pub fn marshal_bool(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

fn enum_error(value: &str, format: &str) -> String {
    format!("Value '{value}' is invalid for enum with format [{format}]!")
}

fn in_format(value: &str, format: Option<&str>) -> bool {
    format.unwrap_or_default().split(',').any(|f| f == value)
}

/// JavaScript's `Math.round`: halves go up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// A number printed as JavaScript does (`3`, `2.5`, `NaN`).
fn js_number_string(value: f64) -> String {
    if value.is_nan() {
        "NaN".into()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else {
        json_number(value).to_string()
    }
}

fn as_number(value: &Json) -> f64 {
    match value {
        Json::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Json::Bool(b) => f64::from(u8::from(*b)),
        Json::String(s) if s.trim().is_empty() => 0.0,
        Json::String(s) => s.trim().parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

fn truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Json::String(s) => !s.is_empty(),
        Json::Array(_) | Json::Object(_) => true,
    }
}

/// A number of seconds as the `PT1H2M3S` form Homie asks for.
pub fn number_to_duration(mut value: f64) -> String {
    let part = |n: f64, suffix: &str| {
        let n = js_number_string(n.floor());
        if n == "0" {
            String::new()
        } else {
            n + suffix
        }
    };
    let hours = part(value / 3600.0, "H");
    value %= 3600.0;
    let minutes = part(value / 60.0, "M");
    let seconds = js_number_string((value % 60.0).floor());
    format!("PT{hours}{minutes}{seconds}S")
}

/// Seconds of an ISO 8601 duration (`P1DT2H3M4.5S`); months count 30 days
/// and years twelve of those.
pub fn duration_to_number(value: &str) -> Result<f64, String> {
    let invalid = || format!("'{value}' is not an ISO 8601 duration");
    let rest = value.strip_prefix('P').ok_or_else(invalid)?;
    let (date, time) = match rest.split_once('T') {
        Some((date, time)) => (date, Some(time)),
        None => (rest, None),
    };
    // Takes "<digits><unit>" off the front, if the unit is the expected one.
    fn take(text: &str, unit: char, fraction: bool) -> (Option<&str>, &str) {
        let end = text
            .find(|c: char| !(c.is_ascii_digit() || (fraction && c == '.')))
            .unwrap_or(text.len());
        if end > 0 && text[end..].starts_with(unit) {
            (Some(&text[..end]), &text[end + 1..])
        } else {
            (None, text)
        }
    }
    let whole = |digits: Option<&str>| -> Result<f64, String> {
        digits.map_or(Ok(0.0), |d| d.parse::<f64>().map_err(|_| invalid()))
    };
    let (years, date) = take(date, 'Y', false);
    let (months, date) = take(date, 'M', false);
    let (days, date) = take(date, 'D', false);
    if !date.is_empty() {
        return Err(invalid());
    }
    let mut seconds = whole(years)? * 31_104_000.0 + whole(months)? * 2_592_000.0;
    seconds += whole(days)? * 86_400.0;
    if let Some(time) = time {
        let (hours, time) = take(time, 'H', false);
        let (minutes, time) = take(time, 'M', false);
        let (secs, time) = take(time, 'S', true);
        if !time.is_empty() {
            return Err(invalid());
        }
        seconds += whole(hours)? * 3600.0 + whole(minutes)? * 60.0 + whole(secs)?;
    }
    Ok(seconds)
}

/// Turns a value into the payload for a property of `datatype`. `Ok(None)`
/// means there is nothing to publish; `Err` that the value does not fit.
pub fn marshal(
    value: HomieValue,
    datatype: DataType,
    format: Option<&str>,
) -> Result<Option<Payload>, String> {
    let value = match value {
        HomieValue::Bytes(bytes) => {
            return if datatype == DataType::String {
                Ok(Some(Payload::Bytes(bytes)))
            } else {
                Err("Outbound Buffer is only allowed for data of type STRING".into())
            };
        }
        HomieValue::Json(Json::Null) => return Ok(None),
        HomieValue::Json(value) => value,
    };
    let text = match datatype {
        DataType::String | DataType::Enum | DataType::Color => {
            let text = match value {
                Json::String(text) => text,
                Json::Object(_) | Json::Array(_) => value.to_string(),
                _ => return Err("Value must be a string or a buffer!".into()),
            };
            if datatype == DataType::Enum && !in_format(&text, format) {
                return Err(enum_error(&text, format.unwrap_or_default()));
            }
            text
        }
        DataType::Integer => js_number_string(js_round(as_number(&value))),
        DataType::Float => match &value {
            Json::Number(n) => js_number_string(n.as_f64().unwrap_or(f64::NAN)),
            Json::String(text) => text.clone(),
            other => other.to_string(),
        },
        // The original reads `value.prototype`, which no value has: a datetime
        // property can never be published. Nothing uses the type.
        DataType::DateTime => return Err("Date value must be a Date object!".into()),
        DataType::Duration => number_to_duration(as_number(&value)),
        DataType::Boolean => marshal_bool(truthy(&value)).to_owned(),
    };
    Ok(Some(Payload::Text(text)))
}

/// JavaScript's `parseInt(text, 10)`; `None` is NaN.
fn js_parse_int(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let value: f64 = digits[..end].parse().ok()?;
    Some(if negative { -value } else { value })
}

/// JavaScript's `parseFloat`: the longest numeric prefix; `None` is NaN.
fn js_parse_float(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E')))
        .unwrap_or(text.len());
    (1..=end)
        .rev()
        .filter(|&len| !text[..len].ends_with(['e', 'E', '+', '-']))
        .find_map(|len| text[..len].parse::<f64>().ok())
}

fn number_or_nan(value: Option<f64>) -> Json {
    // NaN has no JSON form; null stands in for it.
    value.map_or(Json::Null, json_number)
}

/// Turns a received payload into the value a property setter gets: a string,
/// a number (`Json::Null` for NaN) or a boolean.
pub fn unmarshal(value: &str, datatype: DataType, format: Option<&str>) -> Result<Json, String> {
    Ok(match datatype {
        DataType::Enum => {
            if !in_format(value, format) {
                return Err(enum_error(value, format.unwrap_or_default()));
            }
            Json::String(value.to_owned())
        }
        DataType::Integer => number_or_nan(js_parse_int(value)),
        DataType::Float => number_or_nan(js_parse_float(value)),
        DataType::Boolean => Json::Bool(value == "true"),
        DataType::Duration => json_number(duration_to_number(value)?),
        // A datetime stays the string it came as; nothing uses the type.
        DataType::String | DataType::Color | DataType::DateTime => Json::String(value.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(
        value: Json,
        datatype: DataType,
        format: Option<&str>,
    ) -> Result<Option<String>, String> {
        marshal(value.into(), datatype, format).map(|p| {
            p.map(|p| match p {
                Payload::Text(t) => t,
                Payload::Bytes(_) => panic!("unexpected bytes"),
            })
        })
    }

    #[test]
    fn marshals_by_datatype() {
        assert_eq!(text(json!(null), DataType::String, None), Ok(None));
        assert_eq!(
            text(json!("a"), DataType::String, None),
            Ok(Some("a".into()))
        );
        assert_eq!(text(json!(""), DataType::String, None), Ok(Some("".into())));
        assert_eq!(
            text(json!({"b": 1, "a": [2.5]}), DataType::String, None),
            Ok(Some(r#"{"b":1,"a":[2.5]}"#.into()))
        );
        assert!(text(json!(false), DataType::Enum, Some("a,b")).is_err());
        assert!(text(json!(5), DataType::String, None).is_err());
        assert_eq!(
            text(json!("b"), DataType::Enum, Some("a,b")),
            Ok(Some("b".into()))
        );
        assert_eq!(
            text(json!("c"), DataType::Enum, Some("a,b")),
            Err("Value 'c' is invalid for enum with format [a,b]!".into())
        );
        assert_eq!(
            text(json!(2.5), DataType::Integer, None),
            Ok(Some("3".into()))
        );
        assert_eq!(
            text(json!(-2.5), DataType::Integer, None),
            Ok(Some("-2".into()))
        );
        assert_eq!(
            text(json!(1440), DataType::Integer, None),
            Ok(Some("1440".into()))
        );
        assert_eq!(
            text(json!(2.5), DataType::Float, None),
            Ok(Some("2.5".into()))
        );
        assert_eq!(
            text(json!(3.0), DataType::Float, None),
            Ok(Some("3".into()))
        );
        assert_eq!(
            text(json!(true), DataType::Boolean, None),
            Ok(Some("true".into()))
        );
        assert_eq!(
            text(json!(0), DataType::Boolean, None),
            Ok(Some("false".into()))
        );
        assert_eq!(
            text(json!(3725), DataType::Duration, None),
            Ok(Some("PT1H2M5S".into()))
        );
        assert!(text(json!("2024-01-01"), DataType::DateTime, None).is_err());
        assert_eq!(
            marshal(HomieValue::Bytes(vec![1, 2]), DataType::String, None),
            Ok(Some(Payload::Bytes(vec![1, 2])))
        );
        assert!(marshal(HomieValue::Bytes(vec![1]), DataType::Integer, None).is_err());
    }

    #[test]
    fn unmarshals_by_datatype() {
        assert_eq!(
            unmarshal("START", DataType::Enum, Some("START,STOP")),
            Ok(json!("START"))
        );
        assert!(unmarshal("start", DataType::Enum, Some("START,STOP")).is_err());
        assert_eq!(unmarshal("42", DataType::Integer, None), Ok(json!(42)));
        assert_eq!(unmarshal(" -7.9x", DataType::Integer, None), Ok(json!(-7)));
        assert_eq!(unmarshal("x", DataType::Integer, None), Ok(json!(null)));
        assert_eq!(unmarshal("2.5e1abc", DataType::Float, None), Ok(json!(25)));
        assert_eq!(unmarshal("1.5", DataType::Float, None), Ok(json!(1.5)));
        assert_eq!(unmarshal("abc", DataType::Float, None), Ok(json!(null)));
        assert_eq!(unmarshal("true", DataType::Boolean, None), Ok(json!(true)));
        assert_eq!(unmarshal("1", DataType::Boolean, None), Ok(json!(false)));
        assert_eq!(
            unmarshal("{\"a\":1}", DataType::String, None),
            Ok(json!("{\"a\":1}"))
        );
        assert_eq!(
            unmarshal("PT1H2M5S", DataType::Duration, None),
            Ok(json!(3725))
        );
        assert_eq!(
            unmarshal("P1DT0.5S", DataType::Duration, None),
            Ok(json!(86400.5))
        );
        assert!(unmarshal("1h", DataType::Duration, None).is_err());
    }

    #[test]
    fn durations_and_lengths() {
        assert_eq!(number_to_duration(59.0), "PT59S");
        assert_eq!(number_to_duration(3600.0), "PT1H0S");
        assert_eq!(number_to_duration(0.0), "PT0S");
        assert_eq!(Payload::from("cm²").counted_length(), 3);
        assert_eq!(Payload::from("cm²").as_bytes().len(), 4);
        assert_eq!(Payload::Bytes(vec![0; 7]).counted_length(), 7);
    }
}
