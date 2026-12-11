//! `/api/v2/robot`: robot info, state, map, their SSE streams and capabilities.

use super::http::{json, text};
use super::sse::SseHub;
use crate::core::{RobotEvent, ValetudoRobot};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::json as j;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

pub struct RobotSseHubs {
    pub state: Arc<SseHub>,
    pub attributes: Arc<SseHub>,
    pub map: Arc<SseHub>,
}

impl RobotSseHubs {
    pub fn shutdown(&self) {
        self.state.shutdown();
        self.attributes.shutdown();
        self.map.shutdown();
    }
}

fn to_string<T: serde::Serialize + ?Sized>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// Forwards the robot's update events to the SSE hubs.
fn init_sse(robot: Arc<dyn ValetudoRobot>) -> Arc<RobotSseHubs> {
    let hubs = Arc::new(RobotSseHubs {
        state: SseHub::new("State"),
        attributes: SseHub::new("Attributes"),
        map: SseHub::new("Map"),
    });
    let h = hubs.clone();
    let mut events = robot.core().events();
    tokio::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(e) => e,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            let core = robot.core();
            // Serialize only when someone is listening.
            match event {
                RobotEvent::StateUpdated if h.state.client_count() > 0 => {
                    h.state
                        .event(event.name(), &to_string(&core.state().to_json()));
                }
                RobotEvent::StateAttributesUpdated if h.attributes.client_count() > 0 => {
                    h.attributes
                        .event(event.name(), &to_string(&core.attributes()));
                }
                RobotEvent::MapUpdated if h.map.client_count() > 0 => {
                    h.map.event(event.name(), &to_string(&*core.map()));
                }
                _ => {}
            }
        }
    });
    hubs
}

pub fn router(robot: Arc<dyn ValetudoRobot>) -> (Router, Arc<RobotSseHubs>) {
    let hubs = init_sse(robot.clone());

    let mut capabilities = Router::new().route("/", {
        let r = robot.clone();
        get(move || async move { json(&r.core().capability_types()) })
    });
    for capability in robot.core().registered_capabilities() {
        capabilities = capabilities.nest(&format!("/{}", capability.type_), capability.router);
    }

    let (r1, r2, r3, r4, r5) = (
        robot.clone(),
        robot.clone(),
        robot.clone(),
        robot.clone(),
        robot.clone(),
    );
    let (h1, h2, h3) = (hubs.clone(), hubs.clone(), hubs.clone());
    let router = Router::new()
        .route(
            "/",
            get(move || async move {
                json(&j!({
                    "manufacturer": r1.manufacturer(),
                    "modelName": r1.model_name(),
                    "modelDetails": r1.model_details(),
                    "implementation": r1.implementation()
                }))
            }),
        )
        .route(
            "/properties",
            get(move || async move { json(&r2.properties()) }),
        )
        .route(
            "/state",
            get(move || async move {
                match r3.poll_state().await {
                    Ok(state) => json(&state.to_json()),
                    Err(e) => text(StatusCode::INTERNAL_SERVER_ERROR, e),
                }
            }),
        )
        .route(
            "/state/attributes",
            get(move || async move {
                match r4.poll_state().await {
                    Ok(state) => json(&state.attributes),
                    Err(e) => text(StatusCode::INTERNAL_SERVER_ERROR, e),
                }
            }),
        )
        .route(
            "/state/map",
            get(move || async move { json(&*r5.core().map()) }),
        )
        .route("/state/sse", get(move || async move { h1.state.connect() }))
        .route(
            "/state/attributes/sse",
            get(move || async move { h2.attributes.connect() }),
        )
        .route(
            "/state/map/sse",
            get(move || async move { h3.map.connect() }),
        )
        .nest("/capabilities", capabilities);
    (router, hubs)
}
