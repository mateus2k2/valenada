//! Installs voice packs (the robot's spoken announcements).

use super::{non_empty_str, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Map, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ValetudoVoicePackOperationStatus;

const ROUTER: &str = "VoicePackManagementCapabilityRouter";

/// A voice pack to fetch and install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoicePackDownload {
    pub url: String,
    pub language: Option<String>,
    pub hash: Option<String>,
}

#[async_trait::async_trait]
pub trait VoicePackManagementCapability: Send + Sync {
    /// The language code of the installed voice pack, if the robot knows it.
    async fn get_current_voice_language(&self) -> CapResult<Option<String>>;
    async fn download_voice_pack(&self, download: VoicePackDownload) -> CapResult;
    async fn get_voice_pack_operation_status(&self) -> CapResult<ValetudoVoicePackOperationStatus>;
    fn properties(&self) -> Json {
        json!({})
    }
}

async fn status(cap: &dyn VoicePackManagementCapability) -> CapResult<Json> {
    let mut out = Map::new();
    if let Some(language) = cap.get_current_voice_language().await? {
        out.insert("currentLanguage".into(), language.into());
    }
    let operation = cap.get_voice_pack_operation_status().await?;
    out.insert(
        "operationStatus".into(),
        serde_json::to_value(operation).unwrap_or(Json::Null),
    );
    Ok(Json::Object(out))
}

/// An optional string member; `Err` when it is something else.
fn optional_string(body: &Json, key: &str) -> Result<Option<String>, ()> {
    match body.get(key) {
        None => Ok(None),
        Some(Json::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

pub fn register(cap: Arc<dyn VoicePackManagementCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", status(g.as_ref()).await) }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                // Language and hash are strings if present; the original's
                // schema allows nothing else.
                let (Some("download"), Some(url), Ok(language), Ok(hash)) = (
                    super::action(&body),
                    non_empty_str(&body, "url"),
                    optional_string(&body, "language"),
                    optional_string(&body, "hash"),
                ) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                let download = VoicePackDownload {
                    url: url.to_owned(),
                    language,
                    hash,
                };
                super::answer(ROUTER, "/", &body, c.download_voice_pack(download).await)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::VoicePackManagement,
        cap,
        move || p.properties(),
        routes,
    )
}
