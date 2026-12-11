//! Virtual walls and no-go / no-mop zones for the S20+. Formats reverse-
//! engineered from libsweep_iot.so (do_set_forbidden_wall @0x24e50,
//! do_set_forbidden_area @0x25200):
//!   walls -> set siid2/piid12 = {"restricted_walls":[{"id","wall_points":[x0,y0,x1,y1]}]}  (2 pts, flat)
//!   no-go -> set siid2/piid11 = {"forbidden_regions":[{"id","fb_attr","fb_point":[x0,y0,..,x3,y3]}]}  (4 pts, flat)
//! fb_point/wall_points are FLAT int arrays (parser reads cJSON children as
//! consecutive ints; nested [x,y] arrays null-deref and crash wifi_app_server).
//! Coordinates are robot world-mm (= Valetudo cm * 10). Valetudo sends the full
//! set each time (replace-all). These are reversible (set an empty set to clear).

use crate::core::capabilities::combined_virtual_restrictions::CombinedVirtualRestrictionsCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use crate::robots::b108gl::map;
use valetudo_types::core::{Coordinate, RestrictedZoneType, ValetudoVirtualRestrictions};
use valetudo_types::map::ValetudoMap;

pub struct B108glVirtualRestrictions {
    transport: Transport,
    core: Arc<RobotCore>,
}

impl B108glVirtualRestrictions {
    pub fn new(transport: Transport, core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { transport, core })
    }
}

fn mm(c: f64) -> i64 {
    (c * 10.0).round() as i64
}
fn coords(c: &Coordinate) -> String {
    // flat "x,y" (no brackets) — points are concatenated into one flat int array
    format!("{},{}", mm(c.x), mm(c.y))
}
/// Where the current restrictions are mirrored for the UI. The robot applies
/// them but does not echo them back via get_properties, so we keep a local copy.
fn restrictions_path() -> std::path::PathBuf {
    map::map_dir().join("restrictions.json")
}

#[async_trait::async_trait]
impl CombinedVirtualRestrictionsCapability for B108glVirtualRestrictions {
    fn map(&self) -> Arc<ValetudoMap> {
        self.core.map()
    }

    fn supported_restricted_zone_types(&self) -> Vec<RestrictedZoneType> {
        vec![RestrictedZoneType::Regular, RestrictedZoneType::Mop]
    }

    async fn get_virtual_restrictions(&self) -> CapResult<ValetudoVirtualRestrictions> {
        // The robot applies restrictions but does not report them back, so we
        // return the local mirror written by the last set.
        Ok(std::fs::read_to_string(restrictions_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| ValetudoVirtualRestrictions::new(vec![], vec![])))
    }

    async fn set_virtual_restrictions(&self, r: ValetudoVirtualRestrictions) -> CapResult {
        let walls: Vec<String> = r
            .virtual_walls
            .iter()
            .enumerate()
            .map(|(i, w)| {
                format!(
                    r#"{{"id":{},"wall_points":[{},{}]}}"#,
                    i + 1,
                    coords(&w.points.p_a),
                    coords(&w.points.p_b)
                )
            })
            .collect();
        let regions: Vec<String> = r
            .restricted_zones
            .iter()
            .enumerate()
            .map(|(i, z)| {
                let attr = match z.type_ {
                    Some(RestrictedZoneType::Mop) => 2,
                    _ => 1,
                };
                let p = &z.points;
                format!(
                    r#"{{"id":{},"fb_attr":{},"fb_point":[{},{},{},{}]}}"#,
                    i + 1,
                    attr,
                    coords(&p.p_a),
                    coords(&p.p_b),
                    coords(&p.p_c),
                    coords(&p.p_d)
                )
            })
            .collect();
        let walls_json = format!(r#"{{"restricted_walls":[{}]}}"#, walls.join(","));
        let regions_json = format!(r#"{{"forbidden_regions":[{}]}}"#, regions.join(","));
        self.transport
            .set_property_slow(2, 12, json!(walls_json))
            .await
            .map_err(CapabilityError::msg)?;
        self.transport
            .set_property_slow(2, 11, json!(regions_json))
            .await
            .map_err(CapabilityError::msg)?;
        // Mirror for the UI (the robot does not echo restrictions back).
        if let Ok(data) = serde_json::to_vec(&r) {
            let _ = std::fs::write(restrictions_path(), data);
        }
        Ok(())
    }
}
