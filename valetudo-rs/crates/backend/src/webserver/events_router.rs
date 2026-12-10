//! `/api/v2/events`: list events and interact with them.

use super::http::{html, json, send_status, JsonBody};
use super::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::Router;
use serde_json::Value as Json;

pub fn router(app: AppState) -> Router {
    Router::new()
        .route("/", get(|State(app): State<AppState>| async move { json(&app.event_store.get_all()) }))
        .route(
            "/{id}",
            get(|State(app): State<AppState>, Path(id): Path<String>| async move {
                match app.event_store.get_by_id(&id) {
                    Some(event) => json(&event),
                    None => send_status(StatusCode::NOT_FOUND),
                }
            }),
        )
        .route(
            "/{id}/interact",
            put(|State(app): State<AppState>, Path(id): Path<String>, JsonBody(body): JsonBody| async move {
                let Some(event) = app.event_store.get_by_id(&id) else {
                    return send_status(StatusCode::NOT_FOUND);
                };
                let Some(interaction) = body.get("interaction").and_then(Json::as_str).filter(|i| !i.is_empty())
                else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                if let Err(e) = app.event_store.interact(&event, interaction).await {
                    return html(StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to interact with event: {e}"));
                }
                match app.event_store.get_by_id(&id) {
                    Some(event) => json(&event),
                    None => send_status(StatusCode::NOT_FOUND),
                }
            }),
        )
        .with_state(app)
}
