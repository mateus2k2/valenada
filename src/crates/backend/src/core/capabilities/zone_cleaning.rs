//! Cleans rectangular zones drawn on the map.

use super::{
    coordinate, property_read_error, truthy, CapResult, CapabilityError, CapabilityType,
    RegisteredCapability,
};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::{AreaPoints, ValetudoZone};

const ROUTER: &str = "ZoneCleaningCapabilityRouter";

#[async_trait::async_trait]
pub trait ZoneCleaningCapability: Send + Sync {
    /// Cleans the zones, each `iterations` times.
    async fn start(&self, zones: Vec<ValetudoZone>, iterations: f64) -> CapResult;
    fn properties(&self) -> Json {
        json!({
            "zoneCount": { "min": 1, "max": 1 },
            "iterationCount": { "min": 1, "max": 1 }
        })
    }
}

/// Builds a zone from a request, failing the way the original's router and
/// entity constructor do.
fn parse_zone(zone: &Json) -> CapResult<ValetudoZone> {
    if let Some(e) = property_read_error(Some(zone), "points") {
        return Err(e);
    }
    let points = zone.get("points");
    if !truthy(points) {
        return Err(CapabilityError::msg("Invalid Zone"));
    }
    let corner = |name| coordinate(points.and_then(|p| p.get(name)));
    match (corner("pA"), corner("pB"), corner("pC"), corner("pD")) {
        (Some(p_a), Some(p_b), Some(p_c), Some(p_d)) => {
            Ok(ValetudoZone::new(AreaPoints { p_a, p_b, p_c, p_d }))
        }
        _ => Err(CapabilityError::msg("Invalid Zone points data")),
    }
}

pub fn register(cap: Arc<dyn ZoneCleaningCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let (Some("clean"), Some(zones)) = (
                    super::action(&body),
                    body.get("zones").and_then(Json::as_array),
                ) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                // One pass unless the request says otherwise. Anything but a
                // number does not get past the original's schema.
                let iterations = match body.get("iterations") {
                    None | Some(Json::Null) => 1.0,
                    Some(Json::Number(n)) => n.as_f64().unwrap_or(1.0),
                    Some(_) => return send_status(StatusCode::BAD_REQUEST),
                };
                let result = match zones.iter().map(parse_zone).collect::<CapResult<Vec<_>>>() {
                    Ok(zones) => c.start(zones, iterations).await,
                    Err(e) => Err(e),
                };
                super::answer(ROUTER, "/", &body, result)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::ZoneCleaning,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use valetudo_types::core::Coordinate;

    #[test]
    fn zones_need_four_numeric_corners() {
        let p = json!({"x": 1, "y": 2});
        let zone = parse_zone(&json!({"points": {"pA": p, "pB": p, "pC": p, "pD": p}})).unwrap();
        assert_eq!(zone.points.p_c, Coordinate::new(1.0, 2.0));
        for (zone, message) in [
            (json!({}), "Invalid Zone"),
            (json!({"points": null}), "Invalid Zone"),
            (json!({"points": {}}), "Invalid Zone points data"),
            (
                json!({"points": {"pA": p, "pB": p, "pC": p}}),
                "Invalid Zone points data",
            ),
            (
                json!({"points": {"pA": p, "pB": p, "pC": p, "pD": {"x": "1", "y": 2}}}),
                "Invalid Zone points data",
            ),
            (
                json!(null),
                "Cannot read properties of null (reading 'points')",
            ),
        ] {
            assert_eq!(parse_zone(&zone).unwrap_err().message(), message, "{zone}");
        }
    }
}
