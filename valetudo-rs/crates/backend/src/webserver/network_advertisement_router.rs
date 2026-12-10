//! `/api/v2/networkadvertisement`: whether the robot announces itself on the
//! network, and under which name.

use super::http::{json, send_status, JsonBody};
use super::AppState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::Value as Json;

pub fn router(app: AppState) -> Router {
    Router::new()
        .route(
            "/config",
            get(|State(app): State<AppState>| async move {
                json(&app.config.get("networkAdvertisement"))
            })
            .put(
                |State(app): State<AppState>, JsonBody(body): JsonBody| async move {
                    let Some(enabled) = body.get("enabled").and_then(Json::as_bool) else {
                        return send_status(StatusCode::BAD_REQUEST);
                    };
                    let mut config = match app.config.get("networkAdvertisement") {
                        Json::Object(config) => config,
                        _ => Default::default(),
                    };
                    config.insert("enabled".into(), enabled.into());
                    app.config.set("networkAdvertisement", Json::Object(config));
                    send_status(StatusCode::OK)
                },
            ),
        )
        .route(
            "/properties",
            get(|State(app): State<AppState>| async move {
                json(&app.services.network_advertisement.properties())
            }),
        )
        .with_state(app)
}
