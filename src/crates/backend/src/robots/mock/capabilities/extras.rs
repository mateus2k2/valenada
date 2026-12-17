//! Mock implementations of the remaining capabilities, so every capability
//! type has a reference implementation even where a real robot has none.

use crate::core::capabilities::auto_empty_dock_auto_empty_duration_control::AutoEmptyDockAutoEmptyDurationControlCapability;
use crate::core::capabilities::clean_route_control::CleanRouteControlCapability;
use crate::core::capabilities::combined_virtual_restrictions::CombinedVirtualRestrictionsCapability;
use crate::core::capabilities::duststreaming::DuststreamingCapability;
use crate::core::capabilities::high_resolution_manual_control::HighResolutionManualControlCapability;
use crate::core::capabilities::map_annotations::MapAnnotationsCapability;
use crate::core::capabilities::map_segment_edit::MapSegmentEditCapability;
use crate::core::capabilities::map_segment_material_control::MapSegmentMaterialControlCapability;
use crate::core::capabilities::map_segment_rename::MapSegmentRenameCapability;
use crate::core::capabilities::map_snapshot::MapSnapshotCapability;
use crate::core::capabilities::mop_dock_mop_drying_time_control::MopDockMopDryingTimeControlCapability;
use crate::core::capabilities::mop_dock_mop_wash_temperature_control::MopDockMopWashTemperatureControlCapability;
use crate::core::capabilities::obstacle_images::ObstacleImagesCapability;
use crate::core::capabilities::quirks::{Quirk, QuirksCapability};
use crate::core::capabilities::CapResult;
use crate::core::RobotCore;
use axum::body::Bytes;
use serde_json::{json, Value as Json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use valetudo_types::core::{
    AutoEmptyDockAutoEmptyDuration, CleanRoute, ImageFileFormat, MapAnnotationType,
    MopDockMopDryingTime, MopDockMopWashTemperature, ValetudoManualMovementVector,
    ValetudoMapAnnotation, ValetudoMapSnapshot, ValetudoVirtualRestrictions,
};
use valetudo_types::map::{material, ValetudoMap, ValetudoMapSegment};

/// A selection kept in memory, reported with the full list of its variants.
pub struct MockAutoEmptyDockAutoEmptyDurationControl(Mutex<AutoEmptyDockAutoEmptyDuration>);

impl MockAutoEmptyDockAutoEmptyDurationControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(AutoEmptyDockAutoEmptyDuration::Medium)))
    }
}

#[async_trait::async_trait]
impl AutoEmptyDockAutoEmptyDurationControlCapability for MockAutoEmptyDockAutoEmptyDurationControl {
    async fn get_duration(&self) -> CapResult<AutoEmptyDockAutoEmptyDuration> {
        Ok(*self.0.lock().unwrap())
    }
    async fn set_duration(&self, value: AutoEmptyDockAutoEmptyDuration) -> CapResult {
        *self.0.lock().unwrap() = value;
        Ok(())
    }
    fn properties(&self) -> Json {
        json!({ "supportedDurations": AutoEmptyDockAutoEmptyDuration::ALL })
    }
}

pub struct MockCleanRouteControl(Mutex<CleanRoute>);

impl MockCleanRouteControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(CleanRoute::Normal)))
    }
}

#[async_trait::async_trait]
impl CleanRouteControlCapability for MockCleanRouteControl {
    async fn get_route(&self) -> CapResult<CleanRoute> {
        Ok(*self.0.lock().unwrap())
    }
    async fn set_route(&self, value: CleanRoute) -> CapResult {
        *self.0.lock().unwrap() = value;
        Ok(())
    }
    fn properties(&self) -> Json {
        json!({ "supportedRoutes": CleanRoute::ALL, "mopOnly": [], "oneTime": [] })
    }
}

pub struct MockMopDockMopDryingTimeControl(Mutex<MopDockMopDryingTime>);

impl MockMopDockMopDryingTimeControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(MopDockMopDryingTime::ThreeHours)))
    }
}

#[async_trait::async_trait]
impl MopDockMopDryingTimeControlCapability for MockMopDockMopDryingTimeControl {
    async fn get_duration(&self) -> CapResult<MopDockMopDryingTime> {
        Ok(*self.0.lock().unwrap())
    }
    async fn set_duration(&self, value: MopDockMopDryingTime) -> CapResult {
        *self.0.lock().unwrap() = value;
        Ok(())
    }
    fn properties(&self) -> Json {
        json!({ "supportedDurations": MopDockMopDryingTime::ALL })
    }
}

pub struct MockMopDockMopWashTemperatureControl(Mutex<MopDockMopWashTemperature>);

impl MockMopDockMopWashTemperatureControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(MopDockMopWashTemperature::Warm)))
    }
}

#[async_trait::async_trait]
impl MopDockMopWashTemperatureControlCapability for MockMopDockMopWashTemperatureControl {
    async fn get_temperature(&self) -> CapResult<MopDockMopWashTemperature> {
        Ok(*self.0.lock().unwrap())
    }
    async fn set_temperature(&self, value: MopDockMopWashTemperature) -> CapResult {
        *self.0.lock().unwrap() = value;
        Ok(())
    }
    fn properties(&self) -> Json {
        json!({ "supportedTemperatures": MopDockMopWashTemperature::ALL })
    }
}

/// Virtual walls and zones, read from the robot's map; writes are discarded.
pub struct MockCombinedVirtualRestrictions {
    core: Arc<RobotCore>,
}

impl MockCombinedVirtualRestrictions {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }
}

#[async_trait::async_trait]
impl CombinedVirtualRestrictionsCapability for MockCombinedVirtualRestrictions {
    fn map(&self) -> Arc<ValetudoMap> {
        self.core.map()
    }
    async fn set_virtual_restrictions(&self, _r: ValetudoVirtualRestrictions) -> CapResult {
        Ok(())
    }
}

pub struct MockMapSegmentEdit;

#[async_trait::async_trait]
impl MapSegmentEditCapability for MockMapSegmentEdit {
    async fn join_segments(&self, _a: ValetudoMapSegment, _b: ValetudoMapSegment) -> CapResult {
        Ok(())
    }
    async fn split_segment(
        &self,
        _segment: ValetudoMapSegment,
        _p_a: valetudo_types::core::Coordinate,
        _p_b: valetudo_types::core::Coordinate,
    ) -> CapResult {
        Ok(())
    }
}

pub struct MockMapSegmentRename;

#[async_trait::async_trait]
impl MapSegmentRenameCapability for MockMapSegmentRename {
    async fn rename_segment(&self, _segment: ValetudoMapSegment, _name: &str) -> CapResult {
        Ok(())
    }
}

pub struct MockMapSegmentMaterialControl;

#[async_trait::async_trait]
impl MapSegmentMaterialControlCapability for MockMapSegmentMaterialControl {
    async fn set_material(&self, _segment: ValetudoMapSegment, _material: &str) -> CapResult {
        Ok(())
    }
    fn properties(&self) -> Json {
        json!({
            "supportedMaterials": [material::GENERIC, material::WOOD, material::TILE, material::CARPET]
        })
    }
}

pub struct MockMapAnnotations;

#[async_trait::async_trait]
impl MapAnnotationsCapability for MockMapAnnotations {
    fn supported_annotation_types(&self) -> Vec<MapAnnotationType> {
        vec![
            MapAnnotationType::Threshold,
            MapAnnotationType::Curtain,
            MapAnnotationType::Ramp,
        ]
    }
    async fn set_map_annotations(&self, _annotations: Vec<ValetudoMapAnnotation>) -> CapResult {
        Ok(())
    }
}

pub struct MockMapSnapshot;

#[async_trait::async_trait]
impl MapSnapshotCapability for MockMapSnapshot {
    async fn get_snapshots(&self) -> CapResult<Vec<ValetudoMapSnapshot>> {
        Ok(vec![
            ValetudoMapSnapshot::new("snapshot_a"),
            ValetudoMapSnapshot::new("snapshot_b"),
        ])
    }
    async fn restore_snapshot(&self, _snapshot: ValetudoMapSnapshot) -> CapResult {
        Ok(())
    }
}

/// High-resolution manual control: an in-memory active flag; moves are dropped.
pub struct MockHighResolutionManualControl(AtomicBool);

impl MockHighResolutionManualControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(AtomicBool::new(false)))
    }
}

#[async_trait::async_trait]
impl HighResolutionManualControlCapability for MockHighResolutionManualControl {
    async fn enable_manual_control(&self) -> CapResult {
        self.0.store(true, Ordering::Relaxed);
        Ok(())
    }
    async fn disable_manual_control(&self) -> CapResult {
        self.0.store(false, Ordering::Relaxed);
        Ok(())
    }
    async fn manual_control_active(&self) -> CapResult<bool> {
        Ok(self.0.load(Ordering::Relaxed))
    }
    async fn manual_control(&self, _vector: ValetudoManualMovementVector) -> CapResult {
        Ok(())
    }
}

/// Obstacle images: toggleable, but the mock stores no images on disk.
pub struct MockObstacleImages(AtomicBool);

impl MockObstacleImages {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(AtomicBool::new(true)))
    }
}

#[async_trait::async_trait]
impl ObstacleImagesCapability for MockObstacleImages {
    fn file_format(&self) -> ImageFileFormat {
        ImageFileFormat::Jpg
    }
    fn dimensions(&self) -> (u32, u32) {
        (640, 480)
    }
    async fn is_enabled(&self) -> CapResult<bool> {
        Ok(self.0.load(Ordering::Relaxed))
    }
    async fn enable(&self) -> CapResult {
        self.0.store(true, Ordering::Relaxed);
        Ok(())
    }
    async fn disable(&self) -> CapResult {
        self.0.store(false, Ordering::Relaxed);
        Ok(())
    }
    async fn image(&self, _image: &Json) -> CapResult<Option<Vec<u8>>> {
        Ok(None)
    }
}

/// One firmware setting with an in-memory value.
struct MockQuirk {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    options: Vec<String>,
    value: Mutex<String>,
}

#[async_trait::async_trait]
impl Quirk for MockQuirk {
    fn id(&self) -> &str {
        self.id
    }
    fn options(&self) -> Vec<String> {
        self.options.clone()
    }
    fn title(&self) -> &str {
        self.title
    }
    fn description(&self) -> &str {
        self.description
    }
    async fn get(&self) -> CapResult<String> {
        Ok(self.value.lock().unwrap().clone())
    }
    async fn set(&self, value: &str) -> CapResult {
        *self.value.lock().unwrap() = value.to_owned();
        Ok(())
    }
}

pub struct MockQuirks(Vec<Arc<dyn Quirk>>);

impl MockQuirks {
    pub fn new() -> Arc<Self> {
        let quirk = |id, title, description, options: &[&str], value: &str| {
            Arc::new(MockQuirk {
                id,
                title,
                description,
                options: options.iter().map(|s| (*s).to_owned()).collect(),
                value: Mutex::new(value.to_owned()),
            }) as Arc<dyn Quirk>
        };
        Arc::new(Self(vec![
            quirk(
                "mock-carpet-mode-sensitivity",
                "Carpet Mode Sensitivity",
                "How eagerly the mock boosts suction on carpet.",
                &["low", "medium", "high"],
                "medium",
            ),
            quirk(
                "mock-button-leds",
                "Button LEDs",
                "Whether the mock lights up its buttons.",
                &["on", "off"],
                "on",
            ),
        ]))
    }
}

#[async_trait::async_trait]
impl QuirksCapability for MockQuirks {
    fn quirks(&self) -> &[Arc<dyn Quirk>] {
        &self.0
    }
}

/// Duststreaming: reports a stream, but the mock produces no frames.
pub struct MockDuststreaming(AtomicBool);

impl MockDuststreaming {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(AtomicBool::new(true)))
    }
}

#[async_trait::async_trait]
impl DuststreamingCapability for MockDuststreaming {
    fn dimensions(&self) -> (u32, u32) {
        (672, 504)
    }
    fn is_duststreamer_installed(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    fn can_subscribe(&self) -> bool {
        true
    }
    fn register_subscriber(&self) -> mpsc::Receiver<Bytes> {
        // No frames: the sender is dropped at once, ending the stream.
        let (_tx, rx) = mpsc::channel(1);
        rx
    }
    async fn self_destruct(&self) -> CapResult {
        self.0.store(false, Ordering::Relaxed);
        Ok(())
    }
}
