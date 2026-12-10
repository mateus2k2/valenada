//! `/api/v2/updater`: the updater's state, its steps and its configuration.

use super::http::{json, json_status, send_status, JsonBody};
use super::AppState;
use crate::log_warn;
use crate::updater::provider::{GithubValetudoNightlyUpdateProvider, GithubValetudoUpdateProvider};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, put};
use axum::Router;
use serde_json::{json as j, Value as Json};
use valetudo_types::services::UpdaterConfig;

async fn put_action(State(app): State<AppState>, JsonBody(body): JsonBody) -> Response {
    let updater = &app.services.updater;
    let action = body.get("action").and_then(Json::as_str);
    let result = match action {
        Some("check") => updater.trigger_check(body.get("force") == Some(&Json::Bool(true))),
        Some("download") => updater.trigger_download(),
        Some("apply") => updater.trigger_apply(),
        _ => Err("Invalid action".to_string()),
    };
    match result {
        Ok(()) => send_status(StatusCode::OK),
        Err(message) => {
            log_warn!(
                "Error while executing action \"{}\" for Updater {message}",
                action.unwrap_or("undefined")
            );
            json_status(StatusCode::BAD_REQUEST, &message)
        }
    }
}

async fn put_config(State(app): State<AppState>, JsonBody(body): JsonBody) -> Response {
    let provider = match body.get("updateProvider").and_then(Json::as_str) {
        Some(
            type_
            @ (GithubValetudoUpdateProvider::TYPE | GithubValetudoNightlyUpdateProvider::TYPE),
        ) => type_,
        _ => return send_status(StatusCode::BAD_REQUEST),
    };
    let mut config = match app.config.get("updater") {
        Json::Object(config) => config,
        _ => Default::default(),
    };
    config.insert(
        "updateProvider".into(),
        j!({ "type": provider, "implementationSpecificConfig": {} }),
    );
    app.config.set("updater", Json::Object(config));
    send_status(StatusCode::OK)
}

pub fn router(app: AppState) -> Router {
    Router::new()
        .route(
            "/state",
            get(|State(app): State<AppState>| async move { json(&app.services.updater.state()) }),
        )
        .route("/", put(put_action))
        .route(
            "/config",
            get(|State(app): State<AppState>| async move {
                let update_provider = app
                    .config
                    .get_path(&["updater", "updateProvider", "type"])
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                json(&UpdaterConfig { update_provider })
            })
            .put(put_config),
        )
        .with_state(app)
}
