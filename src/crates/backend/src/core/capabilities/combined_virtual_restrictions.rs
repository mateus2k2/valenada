//! Virtual walls and restricted zones, edited together.

use super::{coordinate, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::{
    AreaPoints, Coordinate, LinePoints, RestrictedZoneType, ValetudoRestrictedZone,
    ValetudoVirtualRestrictions, ValetudoVirtualWall,
};
use valetudo_types::map::{entity_type, EntityClass, ValetudoMap};

const ROUTER: &str = "CombinedVirtualRestrictionsCapabilityRouter";

#[async_trait::async_trait]
pub trait CombinedVirtualRestrictionsCapability: Send + Sync {
    /// The robot's current map, which is where the restrictions are read from.
    fn map(&self) -> Arc<ValetudoMap>;

    fn supported_restricted_zone_types(&self) -> Vec<RestrictedZoneType> {
        vec![RestrictedZoneType::Regular]
    }

    async fn get_virtual_restrictions(&self) -> CapResult<ValetudoVirtualRestrictions> {
        Ok(restrictions_from_map(&self.map()))
    }

    async fn set_virtual_restrictions(
        &self,
        restrictions: ValetudoVirtualRestrictions,
    ) -> CapResult;

    fn properties(&self) -> Json {
        json!({ "supportedRestrictedZoneTypes": self.supported_restricted_zone_types() })
    }
}

fn point(points: &[i64], index: usize) -> Option<Coordinate> {
    Some(Coordinate::new(
        *points.get(index * 2)? as f64,
        *points.get(index * 2 + 1)? as f64,
    ))
}

/// Collects the virtual walls and no-go/no-mop areas drawn on a map.
/// Entities with too few points are left out.
pub fn restrictions_from_map(map: &ValetudoMap) -> ValetudoVirtualRestrictions {
    let mut restrictions = ValetudoVirtualRestrictions::default();
    for entity in &map.entities {
        let p = |i| point(&entity.points, i);
        match (entity.class, entity.type_.as_str()) {
            (EntityClass::Line, entity_type::VIRTUAL_WALL) => {
                if let (Some(p_a), Some(p_b)) = (p(0), p(1)) {
                    restrictions
                        .virtual_walls
                        .push(ValetudoVirtualWall::new(LinePoints { p_a, p_b }));
                }
            }
            (
                EntityClass::Polygon,
                type_ @ (entity_type::NO_GO_AREA | entity_type::NO_MOP_AREA),
            ) => {
                let zone_type = if type_ == entity_type::NO_MOP_AREA {
                    RestrictedZoneType::Mop
                } else {
                    RestrictedZoneType::Regular
                };
                if let (Some(p_a), Some(p_b), Some(p_c), Some(p_d)) = (p(0), p(1), p(2), p(3)) {
                    restrictions
                        .restricted_zones
                        .push(ValetudoRestrictedZone::new(
                            AreaPoints { p_a, p_b, p_c, p_d },
                            Some(zone_type),
                        ));
                }
            }
            _ => {}
        }
    }
    restrictions
}

/// Reads the named corners of `item.points`.
///
/// A missing `points` or corner makes the original's handler throw, which its
/// web server answers with a bare 500. A corner whose coordinates are not
/// numbers is a 400 here; the original would hand `undefined` to the robot.
fn corners<const N: usize>(item: &Json, names: [&str; N]) -> Result<[Coordinate; N], Response> {
    let thrown = || send_status(StatusCode::INTERNAL_SERVER_ERROR);
    let points = match item.get("points") {
        None | Some(Json::Null) => return Err(thrown()),
        Some(points) => points,
    };
    let mut out = [Coordinate::new(0.0, 0.0); N];
    for (slot, name) in out.iter_mut().zip(names) {
        *slot = match points.get(name) {
            None | Some(Json::Null) => return Err(thrown()),
            corner => coordinate(corner).ok_or_else(|| send_status(StatusCode::BAD_REQUEST))?,
        };
    }
    Ok(out)
}

fn parse(walls: &[Json], zones: &[Json]) -> Result<ValetudoVirtualRestrictions, Response> {
    let mut restrictions = ValetudoVirtualRestrictions::default();
    for wall in walls {
        let [p_a, p_b] = corners(wall, ["pA", "pB"])?;
        restrictions
            .virtual_walls
            .push(ValetudoVirtualWall::new(LinePoints { p_a, p_b }));
    }
    for zone in zones {
        let [p_a, p_b, p_c, p_d] = corners(zone, ["pA", "pB", "pC", "pD"])?;
        let type_ = match zone.get("type") {
            None => None,
            Some(t) => Some(
                t.as_str()
                    .and_then(RestrictedZoneType::parse)
                    .ok_or_else(|| send_status(StatusCode::BAD_REQUEST))?,
            ),
        };
        restrictions
            .restricted_zones
            .push(ValetudoRestrictedZone::new(
                AreaPoints { p_a, p_b, p_c, p_d },
                type_,
            ));
    }
    Ok(restrictions)
}

pub fn register(cap: Arc<dyn CombinedVirtualRestrictionsCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.get_virtual_restrictions().await) }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let (Some(walls), Some(zones)) = (
                    body.get("virtualWalls").and_then(Json::as_array),
                    body.get("restrictedZones").and_then(Json::as_array),
                ) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                let restrictions = match parse(walls, zones) {
                    Ok(r) => r,
                    Err(response) => return response,
                };
                super::answer(
                    ROUTER,
                    "/",
                    &body,
                    c.set_virtual_restrictions(restrictions).await,
                )
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::CombinedVirtualRestrictions,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get as get_request, put};
    use std::sync::Mutex;
    use valetudo_types::map::{MapEntity, MapSize};
    use valetudo_types::MetaData;

    struct Fake {
        map: Arc<ValetudoMap>,
        set: Mutex<Option<ValetudoVirtualRestrictions>>,
    }

    #[async_trait::async_trait]
    impl CombinedVirtualRestrictionsCapability for Fake {
        fn map(&self) -> Arc<ValetudoMap> {
            self.map.clone()
        }
        async fn set_virtual_restrictions(&self, r: ValetudoVirtualRestrictions) -> CapResult {
            *self.set.lock().unwrap() = Some(r);
            Ok(())
        }
    }

    fn fake() -> Arc<Fake> {
        let entity = |class, type_: &str, points: Vec<i64>| {
            MapEntity::new(class, type_, points, MetaData::new()).unwrap()
        };
        let map = ValetudoMap::new(
            MetaData::new(),
            MapSize { x: 10, y: 10 },
            5,
            vec![],
            vec![
                entity(
                    EntityClass::Line,
                    entity_type::VIRTUAL_WALL,
                    vec![1, 2, 3, 4],
                ),
                entity(EntityClass::Point, entity_type::ROBOT_POSITION, vec![0, 0]),
                entity(
                    EntityClass::Polygon,
                    entity_type::NO_MOP_AREA,
                    vec![0, 0, 9, 0, 9, 9, 0, 9],
                ),
                entity(
                    EntityClass::Polygon,
                    entity_type::NO_GO_AREA,
                    vec![0, 0, 9, 0],
                ),
            ],
            "n".into(),
        );
        Arc::new(Fake {
            map: Arc::new(map),
            set: Mutex::new(None),
        })
    }

    #[tokio::test]
    async fn lists_the_restrictions_on_the_map() {
        let cap = register(fake());
        let (status, body) = get_request(&cap, "/").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            concat!(
                r#"{"__class":"ValetudoVirtualRestrictions","metaData":{},"virtualWalls":["#,
                r#"{"__class":"ValetudoVirtualWall","metaData":{},"points":{"pA":{"x":1,"y":2},"pB":{"x":3,"y":4}}}],"#,
                r#""restrictedZones":[{"__class":"ValetudoRestrictedZone","metaData":{},"points":"#,
                r#"{"pA":{"x":0,"y":0},"pB":{"x":9,"y":0},"pC":{"x":9,"y":9},"pD":{"x":0,"y":9}},"type":"mop"}]}"#
            )
        );
        assert_eq!(
            get_request(&cap, "/properties").await.1,
            r#"{"supportedRestrictedZoneTypes":["regular"]}"#
        );
    }

    #[tokio::test]
    async fn stores_what_the_request_holds() {
        let fake = fake();
        let cap = register(fake.clone());
        let p = r#"{"x":1,"y":2}"#;
        let body = format!(
            r#"{{"virtualWalls":[{{"points":{{"pA":{p},"pB":{p}}}}}],"restrictedZones":[{{"points":{{"pA":{p},"pB":{p},"pC":{p},"pD":{p}}},"type":"regular"}}]}}"#
        );
        assert_eq!(put(&cap, "/", &body).await, (StatusCode::OK, "OK".into()));
        let set = fake.set.lock().unwrap().clone().unwrap();
        assert_eq!(set.virtual_walls.len(), 1);
        assert_eq!(
            set.restricted_zones[0].type_,
            Some(RestrictedZoneType::Regular)
        );
        assert_eq!(
            set.restricted_zones[0].points.p_d,
            Coordinate::new(1.0, 2.0)
        );
    }

    #[tokio::test]
    async fn rejects_malformed_requests() {
        let cap = register(fake());
        assert_eq!(
            put(&cap, "/", r#"{"virtualWalls":[]}"#).await.0,
            StatusCode::BAD_REQUEST
        );
        // The original's handler throws on these.
        for body in [
            r#"{"virtualWalls":[{}],"restrictedZones":[]}"#,
            r#"{"virtualWalls":[{"points":{"pA":{"x":1,"y":1}}}],"restrictedZones":[]}"#,
            r#"{"virtualWalls":[],"restrictedZones":[null]}"#,
        ] {
            assert_eq!(
                put(&cap, "/", body).await,
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Internal Server Error".into()
                ),
                "{body}"
            );
        }
        assert_eq!(
            put(
                &cap,
                "/",
                r#"{"virtualWalls":[{"points":{"pA":{"x":1},"pB":{"x":1,"y":1}}}],"restrictedZones":[]}"#
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
}
