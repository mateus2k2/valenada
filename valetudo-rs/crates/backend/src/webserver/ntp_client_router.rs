//! `/api/v2/ntpclient`: the NTP client's state and configuration.

use super::http::{json, send_status, JsonBody};
use super::AppState;
use crate::logger;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::Value as Json;
use valetudo_types::services::NtpClientStatus;

pub fn router(app: AppState) -> Router {
    Router::new()
        .route(
            "/status",
            get(|State(app): State<AppState>| async move {
                json(&NtpClientStatus {
                    state: app.services.ntp_client.state(),
                    robot_time: logger::iso_now(),
                })
            }),
        )
        .route(
            "/config",
            get(|State(app): State<AppState>| async move { json(&app.config.get("ntpClient")) })
                .put(
                    |State(app): State<AppState>, JsonBody(body): JsonBody| async move {
                        // Only the known settings are stored; one the body lacks is dropped.
                        let mut config = serde_json::Map::new();
                        for key in ["enabled", "server", "port", "interval", "timeout"] {
                            if let Some(value) = body.get(key) {
                                config.insert(key.to_string(), value.clone());
                            }
                        }
                        app.config.set("ntpClient", Json::Object(config));
                        send_status(StatusCode::OK)
                    },
                ),
        )
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_configuration_body_fits_the_shared_type() {
        let example_config = || json!({"enabled": true, "server": "pool.ntp.org", "port": 123, "interval": 28800000, "timeout": 10000});
        let config: valetudo_types::services::NtpClientConfig =
            serde_json::from_value(example_config()).unwrap();
        assert_eq!(config.port, 123);
        assert_eq!(serde_json::to_value(&config).unwrap(), example_config());
    }
}
