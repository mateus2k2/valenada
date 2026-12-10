//! The payloads the live map shows for use by other applications: a long
//! press on "Clean segments", "Clean zones" or "Go To Location" opens a
//! dialog with the JSON that triggers the same action over MQTT or REST
//! (`handleLongClick` in `map/actions/live_map_actions/*`).

use crate::api::types::{Point, ZonePoints};
use serde_json::json;

/// Holding a button this long counts as a long press.
pub const LONG_PRESS_MS: u64 = 500;

/// What the dialog explains, depending on the action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrationHelp {
    Segments,
    Zones,
    GoTo,
}

impl IntegrationHelp {
    pub fn helper_text(self) -> &'static str {
        match self {
            IntegrationHelp::Segments => {
                "To start a cleanup of the currently selected segments with the currently configured parameters via MQTT or REST, simply use this payload."
            }
            IntegrationHelp::Zones => {
                "To start a cleanup of the currently drawn zones with the currently configured parameters via MQTT or REST, simply use this payload."
            }
            IntegrationHelp::GoTo => {
                "To trigger a \"Go To\" to the currently selected location via MQTT or REST, simply use this payload."
            }
        }
    }

    /// Payloads with coordinates stop working when the map changes.
    pub fn coordinates_warning(self) -> bool {
        !matches!(self, IntegrationHelp::Segments)
    }
}

fn pretty(value: &serde_json::Value) -> String {
    // INFALLIBLE: a `Value` built with `json!` always serialises.
    serde_json::to_string_pretty(value).unwrap_or_default()
}

pub fn segment_payload(segment_ids: &[String], iterations: u32, custom_order: bool) -> String {
    pretty(&json!({
        "action": "start_segment_action",
        "segment_ids": segment_ids,
        "iterations": iterations,
        "customOrder": custom_order,
    }))
}

pub fn zone_payload(zones: &[ZonePoints], iterations: u32) -> String {
    let zones: Vec<_> = zones
        .iter()
        .map(|points| json!({ "points": points.to_floored_json() }))
        .collect();
    pretty(&json!({
        "action": "clean",
        "zones": zones,
        "iterations": iterations,
    }))
}

pub fn go_to_payload(target: Point) -> String {
    pretty(&json!({
        "action": "goto",
        "coordinates": target.to_floored_json(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments() {
        let payload = segment_payload(&["17".into(), "3".into()], 2, true);
        assert_eq!(
            payload,
            r#"{
  "action": "start_segment_action",
  "segment_ids": [
    "17",
    "3"
  ],
  "iterations": 2,
  "customOrder": true
}"#
        );
        assert!(!IntegrationHelp::Segments.coordinates_warning());
    }

    #[test]
    fn zones() {
        let p = |x, y| Point { x, y };
        let zone = ZonePoints {
            p_a: p(100.0, 200.0),
            p_b: p(300.9, 200.0),
            p_c: p(300.9, 400.5),
            p_d: p(100.0, 400.5),
        };
        let payload = zone_payload(&[zone], 1);
        assert_eq!(
            payload,
            r#"{
  "action": "clean",
  "zones": [
    {
      "points": {
        "pA": {
          "x": 100,
          "y": 200
        },
        "pB": {
          "x": 300,
          "y": 200
        },
        "pC": {
          "x": 300,
          "y": 400
        },
        "pD": {
          "x": 100,
          "y": 400
        }
      }
    }
  ],
  "iterations": 1
}"#
        );
        assert!(IntegrationHelp::Zones.coordinates_warning());
    }

    #[test]
    fn go_to() {
        let payload = go_to_payload(Point {
            x: 2575.0,
            y: 2609.7,
        });
        assert_eq!(
            payload,
            "{\n  \"action\": \"goto\",\n  \"coordinates\": {\n    \"x\": 2575,\n    \"y\": 2609\n  }\n}"
        );
        assert!(IntegrationHelp::GoTo.coordinates_warning());
        assert!(IntegrationHelp::GoTo.helper_text().contains("\"Go To\""));
    }
}
