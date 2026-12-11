//! `/api/v2/mqtt`: the state of the broker connection, and what the MQTT
//! settings default to.

use super::http::json;
use super::AppState;
use axum::extract::State;
use axum::routing::get;
use axum::Router;
use serde_json::json as value;

pub fn router(app: AppState) -> Router {
    Router::new()
        .route(
            "/status",
            get(|State(app): State<AppState>| async move { json(&app.services.mqtt.status()) }),
        )
        .route(
            "/properties",
            get(|State(app): State<AppState>| async move {
                let mqtt = &app.services.mqtt;
                json(&value!({
                    "defaults": mqtt.config_defaults(),
                    "optionalExposableCapabilities": mqtt.optional_exposable_capabilities()
                }))
            }),
        )
        .with_state(app)
}
