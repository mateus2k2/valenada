//! Capabilities: the features a robot offers.
//!
//! Each kind of capability lives in its own module, which holds the trait a
//! robot implements, the HTTP routes for it, and a `register` function that
//! bundles both into a [`RegisteredCapability`]. Several capability types can
//! share one kind (every on/off setting is a [`simple_toggle`]).

pub mod auto_empty_dock_auto_empty_duration_control;
pub mod auto_empty_dock_auto_empty_interval_control;
pub mod auto_empty_dock_manual_trigger;
pub mod basic_control;
pub mod carpet_sensor_mode_control;
pub mod clean_route_control;
pub mod combined_virtual_restrictions;
pub mod consumable_monitoring;
pub mod do_not_disturb;
pub mod duststreaming;
pub mod go_to_location;
pub mod high_resolution_manual_control;
pub mod locate;
pub mod manual_control;
pub mod map_annotations;
pub mod map_reset;
pub mod map_segment_edit;
pub mod map_segment_material_control;
pub mod map_segment_rename;
pub mod map_segmentation;
pub mod map_snapshot;
pub mod mapping_pass;
pub mod mop_dock_clean_manual_trigger;
pub mod mop_dock_dry_manual_trigger;
pub mod mop_dock_mop_drying_time_control;
pub mod mop_dock_mop_wash_temperature_control;
pub mod obstacle_images;
pub mod pending_map_change_handling;
pub mod preset_selection;
pub mod quirks;
pub mod simple_toggle;
pub mod speaker_test;
pub mod speaker_volume_control;
pub mod statistics;
pub mod voice_pack_management;
pub mod wifi_configuration;
pub mod wifi_scan;
pub mod zone_cleaning;

use crate::webserver::http::{capability_error, json as json_response, send_status};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Router;
use serde::Serialize;
use serde_json::Value as Json;
use std::any::Any;
use std::sync::Arc;

macro_rules! capability_types {
    ($($variant:ident),+ $(,)?) => {
        /// Every capability type. The wire name is the variant plus `Capability`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum CapabilityType { $($variant),+ }

        impl CapabilityType {
            pub const ALL: &'static [CapabilityType] = &[$(CapabilityType::$variant),+];
            pub fn as_str(&self) -> &'static str {
                match self { $(CapabilityType::$variant => concat!(stringify!($variant), "Capability")),+ }
            }
            pub fn parse(s: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|t| t.as_str() == s)
            }
        }
    };
}

capability_types!(
    AutoEmptyDockAutoEmptyDurationControl,
    AutoEmptyDockAutoEmptyIntervalControl,
    AutoEmptyDockManualTrigger,
    BasicControl,
    CameraLightControl,
    CarpetModeControl,
    CarpetSensorModeControl,
    CleanRouteControl,
    CollisionAvoidantNavigationControl,
    CombinedVirtualRestrictions,
    ConsumableMonitoring,
    CurrentStatistics,
    DoNotDisturb,
    Duststreaming,
    FanSpeedControl,
    FloorMaterialDirectionAwareNavigationControl,
    GoToLocation,
    HighResolutionManualControl,
    KeyLock,
    Locate,
    ManualControl,
    MapAnnotations,
    MapReset,
    MapSegmentEdit,
    MapSegmentMaterialControl,
    MapSegmentRename,
    MapSegmentation,
    MapSnapshot,
    MappingPass,
    MopDockCleanManualTrigger,
    MopDockDryManualTrigger,
    MopDockMopAutoDryingControl,
    MopDockMopDryingTimeControl,
    MopDockMopWashTemperatureControl,
    MopExtensionControl,
    MopExtensionFurnitureLegHandlingControl,
    MopTwistControl,
    ObstacleAvoidanceControl,
    ObstacleImages,
    OperationModeControl,
    PendingMapChangeHandling,
    PersistentMapControl,
    PetObstacleAvoidanceControl,
    Quirks,
    SpeakerTest,
    SpeakerVolumeControl,
    TotalStatistics,
    VoicePackManagement,
    WaterUsageControl,
    WifiConfiguration,
    WifiScan,
    ZoneCleaning,
);

impl std::fmt::Display for CapabilityType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl serde::Serialize for CapabilityType {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// Why a capability call failed. The message is what the API returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapabilityError {
    /// The robot's firmware reported the error.
    Firmware(String),
    Other(String),
    NotImplemented,
}

impl CapabilityError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }
    pub fn message(&self) -> &str {
        match self {
            Self::Firmware(m) | Self::Other(m) => m,
            Self::NotImplemented => "not implemented",
        }
    }
}

impl std::fmt::Display for CapabilityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}
impl std::error::Error for CapabilityError {}

pub type CapResult<T = ()> = Result<T, CapabilityError>;

/// A capability as the robot core stores it.
#[derive(Clone)]
pub struct RegisteredCapability {
    pub type_: CapabilityType,
    /// Routes below `/api/v2/robot/capabilities/<type>`, `/properties` included.
    pub router: Router,
    /// The `Arc<dyn Trait>` of the capability's kind, for typed lookups through
    /// [`RobotCore::capability`](crate::core::RobotCore::capability).
    pub handle: Arc<dyn Any + Send + Sync>,
}

impl RegisteredCapability {
    /// Bundles a capability: `handle` is its `Arc<dyn Trait>`, `properties`
    /// answers `GET /properties`, and `routes` are the kind's own routes.
    pub fn new<T: ?Sized + Send + Sync + 'static>(
        type_: CapabilityType,
        handle: Arc<T>,
        properties: impl Fn() -> Json + Clone + Send + Sync + 'static,
        routes: Router,
    ) -> Self {
        let router = Router::new()
            .route(
                "/properties",
                axum::routing::get(move || {
                    let p = properties.clone();
                    async move { crate::webserver::http::json(&p()) }
                }),
            )
            .merge(routes)
            .method_not_allowed_fallback(move |request: axum::extract::Request| async move {
                no_such_route(type_, request.method(), request.uri().path())
            });
        Self {
            type_,
            router,
            handle: Arc::new(handle),
        }
    }
}

/// The answer to a request for a capability path with a method it has no
/// route for. To Express that is no route at all: a GET ends at the 404
/// page, anything else at its "Cannot PUT /path" page.
///
/// `path` is the path below the capability's own.
fn no_such_route(type_: CapabilityType, method: &axum::http::Method, path: &str) -> Response {
    use crate::webserver::{http::html, NOT_FOUND_PAGE};
    if method == axum::http::Method::GET || method == axum::http::Method::HEAD {
        return html(StatusCode::NOT_FOUND, NOT_FOUND_PAGE.into());
    }
    let path = format!(
        "/api/v2/robot/capabilities/{type_}{}",
        if path == "/" { "" } else { path }
    );
    let escaped = path
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    html(
        StatusCode::NOT_FOUND,
        format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Error</title>\n</head>\n<body>\n<pre>Cannot {method} {escaped}</pre>\n</body>\n</html>\n"
        ),
    )
}

// --- helpers shared by the route handlers ---

/// Whether a body member is truthy in the JavaScript sense.
pub(crate) fn truthy(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Json::String(s)) => !s.is_empty(),
        Some(Json::Array(_) | Json::Object(_)) => true,
    }
}

/// The body's `action` member, if it is a string.
pub(crate) fn action(body: &Json) -> Option<&str> {
    body.get("action").and_then(Json::as_str)
}

/// A member that is a non-empty string.
pub(crate) fn non_empty_str<'a>(body: &'a Json, key: &str) -> Option<&'a str> {
    body.get(key)
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
}

/// A member that is a number.
pub(crate) fn number(value: Option<&Json>) -> Option<f64> {
    value.and_then(Json::as_f64)
}

/// The `{x, y}` of a member, if both are numbers.
pub(crate) fn coordinate(value: Option<&Json>) -> Option<valetudo_types::core::Coordinate> {
    let value = value?;
    Some(valetudo_types::core::Coordinate::new(
        number(value.get("x"))?,
        number(value.get("y"))?,
    ))
}

/// A map segment known only by its id, as requests name them.
pub(crate) fn segment(id: &str) -> valetudo_types::map::ValetudoMapSegment {
    valetudo_types::map::ValetudoMapSegment {
        meta_data: valetudo_types::MetaData::new(),
        id: id.to_owned(),
        name: None,
        material: None,
    }
}

/// The TypeError JavaScript throws when `key` is read from `value`, or
/// `None` when that read does not throw.
pub(crate) fn property_read_error(value: Option<&Json>, key: &str) -> Option<CapabilityError> {
    let kind = match value {
        None => "undefined",
        Some(Json::Null) => "null",
        Some(_) => return None,
    };
    Some(CapabilityError::msg(format!(
        "Cannot read properties of {kind} (reading '{key}')"
    )))
}

/// 200 `OK`, or the capability's error as a 500.
pub(crate) fn answer(router: &str, path: &str, body: &Json, result: CapResult) -> Response {
    match result {
        Ok(()) => send_status(StatusCode::OK),
        Err(e) => capability_error(router, path, body, &e),
    }
}

/// The value as JSON, or the capability's error as a 500.
pub(crate) fn answer_json<T: Serialize>(
    router: &str,
    path: &str,
    result: CapResult<T>,
) -> Response {
    match result {
        Ok(value) => json_response(&value),
        Err(e) => capability_error(router, path, &Json::Null, &e),
    }
}

/// Defines a capability that holds one value out of a fixed set: its trait,
/// `GET /` answering `{key: value}`, `PUT /` taking the same shape, and
/// `register`.
macro_rules! selection_capability {
    (
        $(#[$doc:meta])*
        $trait_:ident for $type_:ident via $router:literal,
        $key:literal: $value:ty => $get:ident, $set:ident,
        properties $props:tt
    ) => {
        $(#[$doc])*
        #[async_trait::async_trait]
        pub trait $trait_: Send + Sync {
            async fn $get(&self) -> $crate::core::capabilities::CapResult<$value>;
            async fn $set(&self, value: $value) -> $crate::core::capabilities::CapResult;
            fn properties(&self) -> serde_json::Value {
                serde_json::json!($props)
            }
        }

        pub fn register(
            cap: std::sync::Arc<dyn $trait_>,
        ) -> $crate::core::capabilities::RegisteredCapability {
            use $crate::core::capabilities::{answer, answer_json};
            use $crate::webserver::http::{send_status, JsonBody};
            let (g, c) = (cap.clone(), cap.clone());
            let routes = axum::Router::new().route(
                "/",
                axum::routing::get(move || {
                    let g = g.clone();
                    async move {
                        let value = g.$get().await;
                        answer_json($router, "/", value.map(|v| serde_json::json!({ $key: v })))
                    }
                })
                .put(move |JsonBody(body): JsonBody| {
                    let c = c.clone();
                    async move {
                        // Anything but one of the known values is a 400; the
                        // original's schema allows nothing else either.
                        let Some(value) = body
                            .get($key)
                            .and_then(serde_json::Value::as_str)
                            .and_then(<$value>::parse)
                        else {
                            return send_status(axum::http::StatusCode::BAD_REQUEST);
                        };
                        answer($router, "/", &body, c.$set(value).await)
                    }
                }),
            );
            let p = cap.clone();
            $crate::core::capabilities::RegisteredCapability::new(
                $crate::core::capabilities::CapabilityType::$type_,
                cap,
                move || p.properties(),
                routes,
            )
        }
    };
}
pub(crate) use selection_capability;

/// Defines a capability whose only route is `PUT /` with one accepted
/// `action` per method: its trait and `register`.
macro_rules! action_capability {
    (
        $(#[$doc:meta])*
        $trait_:ident for $type_:ident via $router:literal,
        { $($action:literal => $method:ident),+ $(,)? }
    ) => {
        $(#[$doc])*
        #[async_trait::async_trait]
        pub trait $trait_: Send + Sync {
            $(async fn $method(&self) -> $crate::core::capabilities::CapResult;)+
            fn properties(&self) -> serde_json::Value {
                serde_json::json!({})
            }
        }

        pub fn register(
            cap: std::sync::Arc<dyn $trait_>,
        ) -> $crate::core::capabilities::RegisteredCapability {
            use $crate::webserver::http::{send_status, JsonBody};
            let c = cap.clone();
            let routes = axum::Router::new().route(
                "/",
                axum::routing::put(move |JsonBody(body): JsonBody| {
                    let c = c.clone();
                    async move {
                        let result = match $crate::core::capabilities::action(&body) {
                            $(Some($action) => c.$method().await,)+
                            _ => return send_status(axum::http::StatusCode::BAD_REQUEST),
                        };
                        $crate::core::capabilities::answer($router, "/", &body, result)
                    }
                }),
            );
            let p = cap.clone();
            $crate::core::capabilities::RegisteredCapability::new(
                $crate::core::capabilities::CapabilityType::$type_,
                cap,
                move || p.properties(),
                routes,
            )
        }
    };
}
pub(crate) use action_capability;

/// Helpers for the route tests of the capability modules.
#[cfg(test)]
pub(crate) mod testing {
    use super::RegisteredCapability;
    use crate::config::Configuration;
    use crate::core::{ModelDetails, RobotCore};
    use crate::events::ValetudoEventStore;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use std::sync::Arc;
    use tower::ServiceExt;

    pub fn core() -> Arc<RobotCore> {
        let path =
            std::env::temp_dir().join(format!("valetudo-rs-cap-{}.json", uuid::Uuid::new_v4()));
        RobotCore::new(
            Arc::new(Configuration::load(path)),
            Arc::new(ValetudoEventStore::new()),
            &ModelDetails::default(),
        )
    }

    /// Sends one request to a router and returns status, content type and body.
    pub async fn call(
        router: &axum::Router,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> (StatusCode, String, String) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .body(body.map(|b| Body::from(b.to_owned())).unwrap_or_default())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            content_type,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    pub async fn get(cap: &RegisteredCapability, path: &str) -> (StatusCode, String) {
        let (status, _, body) = call(&cap.router, "GET", path, None).await;
        (status, body)
    }

    pub async fn put(cap: &RegisteredCapability, path: &str, body: &str) -> (StatusCode, String) {
        let (status, _, body) = call(&cap.router, "PUT", path, Some(body)).await;
        (status, body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_method_without_a_route_is_not_found() {
        let cap = RegisteredCapability::new(
            CapabilityType::Locate,
            Arc::new(()),
            || serde_json::json!({}),
            Router::new().route("/", axum::routing::put(|| async { "done" })),
        );
        let (status, content_type, body) = testing::call(&cap.router, "GET", "/", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(content_type, "text/html; charset=utf-8");
        assert_eq!(body, crate::webserver::NOT_FOUND_PAGE);

        let (status, _, body) = testing::call(&cap.router, "DELETE", "/", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(
            body.contains("<pre>Cannot DELETE /api/v2/robot/capabilities/LocateCapability</pre>"),
            "{body}"
        );
        let (_, _, body) = testing::call(&cap.router, "PUT", "/properties", Some("{}")).await;
        assert!(
            body.contains(
                "<pre>Cannot PUT /api/v2/robot/capabilities/LocateCapability/properties</pre>"
            ),
            "{body}"
        );
        assert_eq!(testing::put(&cap, "/", "{}").await.1, "done");
    }

    #[test]
    fn truthiness_follows_javascript() {
        use serde_json::json;
        for falsy in [json!(null), json!(false), json!(0), json!("")] {
            assert!(!truthy(Some(&falsy)), "{falsy}");
        }
        for truthy_value in [json!(true), json!(1), json!("0"), json!([]), json!({})] {
            assert!(truthy(Some(&truthy_value)), "{truthy_value}");
        }
        assert!(!truthy(None));
    }

    #[test]
    fn property_reads_fail_as_in_javascript() {
        use serde_json::json;
        assert_eq!(
            property_read_error(None, "x").unwrap().message(),
            "Cannot read properties of undefined (reading 'x')"
        );
        assert_eq!(
            property_read_error(Some(&json!(null)), "type")
                .unwrap()
                .message(),
            "Cannot read properties of null (reading 'type')"
        );
        assert!(property_read_error(Some(&json!(5)), "x").is_none());
        assert_eq!(
            coordinate(Some(&json!({"x": 1, "y": 2.5}))),
            Some(valetudo_types::core::Coordinate::new(1.0, 2.5))
        );
        assert_eq!(coordinate(Some(&json!({"x": 1}))), None);
    }

    #[test]
    fn type_names_round_trip() {
        assert_eq!(
            CapabilityType::BasicControl.as_str(),
            "BasicControlCapability"
        );
        assert_eq!(
            CapabilityType::parse("WifiScanCapability"),
            Some(CapabilityType::WifiScan)
        );
        assert_eq!(CapabilityType::parse("Nope"), None);
        assert_eq!(CapabilityType::ALL.len(), 52);
    }
}
