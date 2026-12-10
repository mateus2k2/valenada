//! Mock capabilities that move the robot or work on the map.

use crate::core::capabilities::basic_control::BasicControlCapability;
use crate::core::capabilities::go_to_location::GoToLocationCapability;
use crate::core::capabilities::manual_control::ManualControlCapability;
use crate::core::capabilities::map_reset::MapResetCapability;
use crate::core::capabilities::map_segmentation::{
    MapSegmentationCapability, SegmentActionOptions,
};
use crate::core::capabilities::mapping_pass::MappingPassCapability;
use crate::core::capabilities::pending_map_change_handling::PendingMapChangeHandlingCapability;
use crate::core::capabilities::zone_cleaning::ZoneCleaningCapability;
use crate::core::capabilities::{CapResult, CapabilityError, CapabilityType};
use crate::core::RobotCore;
use serde_json::{json, Value as Json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use valetudo_types::core::{
    json_number, ManualControlMovementCommand, ValetudoGoToLocation, ValetudoZone,
};
use valetudo_types::map::{entity_type, EntityClass, MapEntity, ValetudoMap, ValetudoMapSegment};
use valetudo_types::MetaData;

/// Serializes changes to the map, which is replaced as a whole.
static MAP_UPDATE: Mutex<()> = Mutex::new(());

/// Applies a change to the robot's map in place: the map keeps its nonce.
fn update_map(core: &RobotCore, change: impl FnOnce(&mut ValetudoMap)) {
    let _guard = MAP_UPDATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = (*core.map()).clone();
    change(&mut map);
    core.set_map(map);
}

/// Like [`update_map`], but only if the map is still the one with `nonce`.
/// A delayed change must not touch a map that was rebuilt in the meantime.
fn update_map_if_current(
    core: &RobotCore,
    nonce: Option<&str>,
    change: impl FnOnce(&mut ValetudoMap),
) -> bool {
    if core.map().nonce() != nonce {
        return false;
    }
    update_map(core, change);
    true
}

fn robot_entity(map: &ValetudoMap) -> CapResult<&MapEntity> {
    map.entities
        .iter()
        .find(|e| e.type_ == entity_type::ROBOT_POSITION && e.points.len() >= 2)
        // The original fails with a TypeError when the map has no robot.
        .ok_or_else(|| {
            CapabilityError::msg("Cannot read properties of undefined (reading 'points')")
        })
}

fn robot_entity_mut(map: &mut ValetudoMap) -> Option<&mut MapEntity> {
    map.entities
        .iter_mut()
        .find(|e| e.type_ == entity_type::ROBOT_POSITION)
}

fn path_entity(type_: &str, points: Vec<i64>) -> CapResult<MapEntity> {
    MapEntity::new(EntityClass::Path, type_, points, MetaData::new())
        .map_err(|e| CapabilityError::msg(e.0))
}

/// Map coordinates are whole numbers in the port's map model; the original
/// mock stores whatever fraction it is given.
fn to_map_unit(v: f64) -> i64 {
    v.round() as i64
}

pub struct MockGoToLocation {
    core: Arc<RobotCore>,
}

impl MockGoToLocation {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }
}

#[async_trait::async_trait]
impl GoToLocationCapability for MockGoToLocation {
    /// Shows the way as a predicted path at once, and two seconds later puts
    /// the robot at the target and extends the path it has driven.
    async fn go_to(&self, location: ValetudoGoToLocation) -> CapResult {
        let target = [
            to_map_unit(location.coordinates.x),
            to_map_unit(location.coordinates.y),
        ];
        let map = self.core.map();
        let robot = robot_entity(&map)?;
        let start = [robot.points[0], robot.points[1]];
        let predicted = path_entity(
            entity_type::PREDICTED_PATH,
            vec![start[0], start[1], target[0], target[1]],
        )?;
        let path = path_entity(entity_type::PATH, start.to_vec())?;
        let nonce = map.nonce().map(str::to_owned);

        update_map_if_current(&self.core, nonce.as_deref(), |map| {
            map.entities.push(predicted.clone());
        });
        self.core.emit_map_updated();
        update_map_if_current(&self.core, nonce.as_deref(), |map| {
            if !map.entities.iter().any(|e| e.type_ == entity_type::PATH) {
                map.entities.push(path);
            }
        });

        let core = self.core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let arrived = update_map_if_current(&core, nonce.as_deref(), |map| {
                if let Some(i) = map.entities.iter().position(|e| *e == predicted) {
                    map.entities.remove(i);
                }
                if let Some(path) = map
                    .entities
                    .iter_mut()
                    .find(|e| e.type_ == entity_type::PATH)
                {
                    path.points.extend(target);
                }
                if let Some(robot) = robot_entity_mut(map) {
                    robot.points = target.to_vec();
                }
            });
            if arrived {
                core.emit_map_updated();
            }
        });
        Ok(())
    }
}

pub struct MockManualControl {
    core: Arc<RobotCore>,
    active: AtomicBool,
}

impl MockManualControl {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self {
            core,
            active: AtomicBool::new(false),
        })
    }
}

/// Where a movement command takes a robot at `position` facing `angle`
/// (degrees, 0 is up): 30 pixels forward or backward, or a turn of 30°.
fn moved(
    position: [f64; 2],
    angle: f64,
    pixel_size: i64,
    command: ManualControlMovementCommand,
) -> ([f64; 2], f64) {
    let heading = (angle - 90.0).to_radians();
    let step = pixel_size as f64 * 30.0;
    let (dx, dy) = (heading.cos() * step, heading.sin() * step);
    match command {
        ManualControlMovementCommand::Forward => ([position[0] + dx, position[1] + dy], angle),
        ManualControlMovementCommand::Backward => ([position[0] - dx, position[1] - dy], angle),
        ManualControlMovementCommand::RotateClockwise => (position, angle + 30.0),
        ManualControlMovementCommand::RotateCounterclockwise => (position, angle - 30.0),
    }
}

#[async_trait::async_trait]
impl ManualControlCapability for MockManualControl {
    fn supported_movement_commands(&self) -> Vec<ManualControlMovementCommand> {
        ManualControlMovementCommand::ALL.to_vec()
    }
    async fn enable_manual_control(&self) -> CapResult {
        self.active.store(true, Ordering::Relaxed);
        Ok(())
    }
    async fn disable_manual_control(&self) -> CapResult {
        self.active.store(false, Ordering::Relaxed);
        Ok(())
    }
    async fn manual_control_active(&self) -> CapResult<bool> {
        Ok(self.active.load(Ordering::Relaxed))
    }
    async fn manual_control(&self, command: ManualControlMovementCommand) -> CapResult {
        if !self.active.load(Ordering::Relaxed) {
            return Err(CapabilityError::msg("Manual control mode is not active."));
        }
        let map = self.core.map();
        let robot = robot_entity(&map)?;
        let angle = robot
            .meta_data
            .get("angle")
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        let (position, angle) = moved(
            [robot.points[0] as f64, robot.points[1] as f64],
            angle,
            map.pixel_size,
            command,
        );
        let nonce = map.nonce().map(str::to_owned);
        let core = self.core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let done = update_map_if_current(&core, nonce.as_deref(), |map| {
                if let Some(robot) = robot_entity_mut(map) {
                    robot.points = position.map(to_map_unit).to_vec();
                    robot.meta_data.insert("angle".into(), json_number(angle));
                }
            });
            if done {
                core.emit_map_updated();
            }
        });
        Ok(())
    }
}

pub struct MockMapReset {
    core: Arc<RobotCore>,
}

impl MockMapReset {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }
}

#[async_trait::async_trait]
impl MapResetCapability for MockMapReset {
    async fn reset(&self) -> CapResult {
        let _guard = MAP_UPDATE.lock().unwrap_or_else(|e| e.into_inner());
        super::super::build_map(&self.core);
        Ok(())
    }
}

pub struct MockPendingMapChangeHandling {
    core: Arc<RobotCore>,
}

impl MockPendingMapChangeHandling {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }
}

#[async_trait::async_trait]
impl PendingMapChangeHandlingCapability for MockPendingMapChangeHandling {
    async fn has_pending_change(&self) -> CapResult<bool> {
        Ok(self.core.map().meta_data.get("pendingMapChange") == Some(&Json::Bool(true)))
    }
    // The mock's pending change never goes away.
    async fn accept_change(&self) -> CapResult {
        Ok(())
    }
    async fn reject_change(&self) -> CapResult {
        Ok(())
    }
}

pub struct MockMapSegmentation {
    core: Arc<RobotCore>,
}

impl MockMapSegmentation {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }
}

#[async_trait::async_trait]
impl MapSegmentationCapability for MockMapSegmentation {
    fn map(&self) -> Arc<ValetudoMap> {
        self.core.map()
    }
    /// Made-up segments; the mock's map has none.
    async fn get_segments(&self) -> CapResult<Vec<ValetudoMapSegment>> {
        let segment = |id: &str, name: Option<&str>| ValetudoMapSegment {
            meta_data: MetaData::new(),
            id: id.to_owned(),
            name: name.map(str::to_owned),
            material: None,
        };
        Ok(vec![
            segment("foo_id", Some("Foo")),
            segment("bar_id", Some("Bar")),
            segment("b774401e-4227-43bb-8fde-c166cfa7a028", None),
        ])
    }
    async fn execute_segment_action(
        &self,
        _segments: Vec<ValetudoMapSegment>,
        _options: SegmentActionOptions,
    ) -> CapResult {
        let basic_control = self
            .core
            .capability::<dyn BasicControlCapability>(CapabilityType::BasicControl)
            .ok_or_else(|| {
                CapabilityError::msg("Cannot read properties of undefined (reading 'start')")
            })?;
        basic_control.start().await
    }
    fn properties(&self) -> Json {
        json!({
            "iterationCount": { "min": 1, "max": 2 },
            "customOrderSupport": true
        })
    }
}

/// Accepts zones and does nothing with them, as the original mock.
pub struct MockZoneCleaning;

#[async_trait::async_trait]
impl ZoneCleaningCapability for MockZoneCleaning {
    async fn start(&self, _zones: Vec<ValetudoZone>, _iterations: f64) -> CapResult {
        Ok(())
    }
}

pub struct MockMappingPass;

#[async_trait::async_trait]
impl MappingPassCapability for MockMappingPass {
    async fn start_mapping(&self) -> CapResult {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing;
    use crate::robots::mock::build_map;

    fn core_with_map() -> Arc<RobotCore> {
        let core = testing::core();
        build_map(&core);
        core
    }

    fn robot(core: &RobotCore) -> (Vec<i64>, Json) {
        let map = core.map();
        let robot = robot_entity(&map).unwrap();
        (robot.points.clone(), robot.meta_data["angle"].clone())
    }

    fn types(core: &RobotCore) -> Vec<String> {
        core.map()
            .entities
            .iter()
            .map(|e| e.type_.clone())
            .collect()
    }

    #[test]
    fn movement_follows_the_heading() {
        use ManualControlMovementCommand as C;
        // Facing down (180°) on a map with 5 cm pixels.
        let (p, a) = moved([1050.0, 1050.0], 180.0, 5, C::Forward);
        assert_eq!((p.map(to_map_unit), a), ([1050, 1200], 180.0));
        let (p, _) = moved([1050.0, 1050.0], 180.0, 5, C::Backward);
        assert_eq!(p.map(to_map_unit), [1050, 900]);
        assert_eq!(moved([0.0, 0.0], 180.0, 5, C::RotateClockwise).1, 210.0);
        assert_eq!(
            moved([0.0, 0.0], 0.0, 5, C::RotateCounterclockwise).1,
            -30.0
        );
        // Facing right (90°).
        let (p, _) = moved([0.0, 0.0], 90.0, 5, C::Forward);
        assert_eq!(p.map(to_map_unit), [150, 0]);
    }

    #[tokio::test]
    async fn manual_control_needs_to_be_enabled() {
        let core = core_with_map();
        let cap = MockManualControl::new(core.clone());
        assert_eq!(
            cap.manual_control(ManualControlMovementCommand::Forward)
                .await
                .unwrap_err()
                .message(),
            "Manual control mode is not active."
        );
        cap.enable_manual_control().await.unwrap();
        assert!(cap.manual_control_active().await.unwrap());
        let nonce = core.map().nonce().map(str::to_owned);
        cap.manual_control(ManualControlMovementCommand::Forward)
            .await
            .unwrap();
        cap.manual_control(ManualControlMovementCommand::RotateClockwise)
            .await
            .unwrap();
        assert_eq!(robot(&core), (vec![1050, 1050], json!(180)));
        tokio::time::sleep(Duration::from_millis(400)).await;
        // Both commands started from the same state; the later one wins.
        assert_eq!(robot(&core), (vec![1050, 1050], json!(210)));
        assert_eq!(core.map().nonce().map(str::to_owned), nonce);
    }

    #[tokio::test]
    async fn go_to_draws_the_way_and_moves_the_robot() {
        let core = core_with_map();
        let cap = MockGoToLocation::new(core.clone());
        cap.go_to(ValetudoGoToLocation::new(2000.0, 2500.4))
            .await
            .unwrap();
        assert_eq!(
            types(&core),
            [
                "charger_location",
                "robot_position",
                "predicted_path",
                "path"
            ]
        );
        assert_eq!(core.map().entities[2].points, [1050, 1050, 2000, 2500]);
        tokio::time::sleep(Duration::from_millis(2200)).await;
        assert_eq!(types(&core), ["charger_location", "robot_position", "path"]);
        assert_eq!(core.map().entities[2].points, [1050, 1050, 2000, 2500]);
        assert_eq!(robot(&core).0, [2000, 2500]);
    }

    #[tokio::test]
    async fn a_reset_map_is_left_alone_by_earlier_movements() {
        let core = core_with_map();
        let go_to = MockGoToLocation::new(core.clone());
        go_to
            .go_to(ValetudoGoToLocation::new(2000.0, 2000.0))
            .await
            .unwrap();
        let old_nonce = core.map().nonce().map(str::to_owned);
        MockMapReset::new(core.clone()).reset().await.unwrap();
        assert_ne!(core.map().nonce().map(str::to_owned), old_nonce);
        tokio::time::sleep(Duration::from_millis(2200)).await;
        assert_eq!(types(&core), ["charger_location", "robot_position"]);
        assert_eq!(robot(&core).0, [1050, 1050]);
    }

    #[tokio::test]
    async fn pending_change_and_segments() {
        let core = core_with_map();
        let pending = MockPendingMapChangeHandling::new(core.clone());
        assert!(pending.has_pending_change().await.unwrap());
        pending.accept_change().await.unwrap();
        assert!(pending.has_pending_change().await.unwrap());

        let segmentation = MockMapSegmentation::new(core.clone());
        let segments = segmentation.get_segments().await.unwrap();
        assert_eq!(
            serde_json::to_string(&segments[..2]).unwrap(),
            r#"[{"__class":"ValetudoMapSegment","metaData":{},"id":"foo_id","name":"Foo"},{"__class":"ValetudoMapSegment","metaData":{},"id":"bar_id","name":"Bar"}]"#
        );
        // Without basic control there is nothing to start.
        assert!(segmentation
            .execute_segment_action(segments, SegmentActionOptions::default())
            .await
            .is_err());
    }
}
