//! The robot's Wi-Fi connection: its status, and joining a network.

use super::{property_read_error, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::{
    wifi_credentials_type, ValetudoWifiConfiguration, ValetudoWifiStatus, WifiCredentials,
    WifiTypeSpecificSettings,
};

const ROUTER: &str = "WifiConfigurationCapabilityRouter";

#[async_trait::async_trait]
pub trait WifiConfigurationCapability: Send + Sync {
    async fn get_wifi_status(&self) -> CapResult<ValetudoWifiStatus>;
    async fn set_wifi_configuration(&self, config: ValetudoWifiConfiguration) -> CapResult;
    fn properties(&self) -> Json {
        json!({ "provisionedReconfigurationSupported": false })
    }
}

/// An optional string member; `Err` (a 400) when it is something else, which
/// the original's schema does not let through.
fn optional_string(value: Option<&Json>) -> Result<Option<String>, Response> {
    match value {
        None => Ok(None),
        Some(Json::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(send_status(StatusCode::BAD_REQUEST)),
    }
}

/// Builds the configuration a request asks for. The outer error is a
/// response to send as is; the inner one is what the original's handler
/// throws when the request lacks the objects it reads from.
fn parse(body: &Json) -> Result<CapResult<ValetudoWifiConfiguration>, Response> {
    let credentials = body.get("credentials");
    if let Some(e) = property_read_error(credentials, "type") {
        return Ok(Err(e));
    }
    let type_ = optional_string(credentials.and_then(|c| c.get("type")))?;
    let mut settings = WifiTypeSpecificSettings::default();
    if type_.as_deref() == Some(wifi_credentials_type::WPA2_PSK) {
        let specific = credentials.and_then(|c| c.get("typeSpecificSettings"));
        if let Some(e) = property_read_error(specific, "password") {
            return Ok(Err(e));
        }
        settings.password = optional_string(specific.and_then(|s| s.get("password")))?;
    }
    let force = body.get("metaData").and_then(|m| m.get("force")) == Some(&Json::Bool(true));
    Ok(Ok(ValetudoWifiConfiguration::new(
        optional_string(body.get("ssid"))?,
        WifiCredentials {
            type_,
            type_specific_settings: settings,
        },
        force,
    )))
}

pub fn register(cap: Arc<dyn WifiConfigurationCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.get_wifi_status().await) }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let result = match parse(&body) {
                    Err(response) => return response,
                    Ok(Err(e)) => Err(e),
                    Ok(Ok(config)) => c.set_wifi_configuration(config).await,
                };
                super::answer(ROUTER, "/", &body, result)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::WifiConfiguration,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(body: Json) -> CapResult<ValetudoWifiConfiguration> {
        parse(&body).unwrap_or_else(|_| panic!("unexpected 400"))
    }

    #[test]
    fn parses_wpa2_and_other_credentials() {
        let c = config(json!({
            "ssid": "net",
            "credentials": {"type": "wpa2_psk", "typeSpecificSettings": {"password": "pw"}},
            "metaData": {"force": true}
        }))
        .unwrap();
        assert_eq!(c.ssid.as_deref(), Some("net"));
        assert_eq!(
            c.credentials.type_specific_settings.password.as_deref(),
            Some("pw")
        );
        assert!(c.force());

        // Settings of an unknown credentials type are dropped.
        let c = config(json!({
            "ssid": "net",
            "credentials": {"type": "wep", "typeSpecificSettings": {"password": "pw"}}
        }))
        .unwrap();
        assert_eq!(c.credentials.type_.as_deref(), Some("wep"));
        assert_eq!(c.credentials.type_specific_settings.password, None);
        assert!(!c.force());
    }

    #[test]
    fn fails_like_the_original_on_missing_objects() {
        assert_eq!(
            config(json!({"ssid": "net"})).unwrap_err().message(),
            "Cannot read properties of undefined (reading 'type')"
        );
        assert_eq!(
            config(json!({"ssid": "net", "credentials": {"type": "wpa2_psk"}}))
                .unwrap_err()
                .message(),
            "Cannot read properties of undefined (reading 'password')"
        );
        assert!(config(json!({"credentials": {}})).unwrap().ssid.is_none());
        assert!(parse(&json!({"ssid": 5, "credentials": {}})).is_err());
    }
}
