//! A Swagger UI at `/swagger`, serving an OpenAPI 3.0 document generated at
//! runtime. The paths come from two sources: the embedded request-validation
//! spec (`res/valetudo.openapi.validation.json`), which holds every PUT/POST
//! route with its request-body schema and path params, plus a small curated
//! list of the main read (GET) routes and the Valenada-specific b108gl routes
//! (maps, camera, audio, debug) that are not in the upstream spec. Response
//! schemas are not modelled (the upstream spec doesn't ship them in a form we
//! kept), so operations advertise a generic 200/400.

use serde_json::{json, Map, Value as Json};
use std::sync::OnceLock;

/// The same reduced spec the validator uses — our source of write routes.
const VALIDATION_SPEC: &str = include_str!("../../res/valetudo.openapi.validation.json");

/// Curated extra routes not in the validation spec: `(method, path, tag,
/// summary)`. These are read endpoints and the b108gl-specific additions.
const EXTRA_ROUTES: &[(&str, &str, &str, &str)] = &[
    // Core reads.
    ("get", "/api/v2/robot", "robot", "Robot info (manufacturer, model, implementation)"),
    ("get", "/api/v2/robot/state", "robot", "Full robot state"),
    ("get", "/api/v2/robot/state/attributes", "robot", "Robot state attributes"),
    ("get", "/api/v2/robot/state/map", "robot", "Current map as a ValetudoMap"),
    ("get", "/api/v2/robot/capabilities", "robot", "List of supported capabilities"),
    ("get", "/api/v2/timers", "timers", "List configured timers"),
    ("get", "/api/v2/timers/properties", "timers", "Timer properties (supported actions)"),
    ("get", "/api/v2/valetudo/version", "valetudo", "Valetudo/Valenada version"),
    ("get", "/api/v2/valetudo/log/content", "valetudo", "Log file content"),
    ("get", "/api/v2/system/host/info", "system", "Host system info"),
    ("get", "/api/v2/updater/state", "updater", "Updater state"),
    ("get", "/api/v2/ntpclient/state", "ntpclient", "NTP client state"),
    ("get", "/api/v2/ntpclient/config", "ntpclient", "NTP client config"),
    ("get", "/api/v2/networkadvertisement/config", "networkadvertisement", "Network advertisement config"),
    ("get", "/api/v2/mqtt/config", "mqtt", "MQTT config"),
    // b108gl / Valenada custom routes.
    ("get", "/api/v2/robot/maps", "maps (b108gl)", "The robot's saved maps and the active one"),
    ("put", "/api/v2/robot/maps/current", "maps (b108gl)", "Switch the active map. Body: {\"id\": <index>}"),
    ("put", "/api/v2/robot/maps/name", "maps (b108gl)", "Rename a saved map. Body: {\"id\": <index>, \"name\": \"...\"}"),
    ("get", "/api/v2/robot/camera/stream", "camera (b108gl)", "Live MJPEG camera stream (multipart/x-mixed-replace)"),
    ("get", "/api/v2/robot/camera/frame", "camera (b108gl)", "A single camera JPEG frame"),
    ("get", "/api/v2/robot/debug/sensors", "debug (b108gl)", "Live debug sensor readings"),
    ("get", "/api/v2/robot/audio/files", "audio (b108gl)", "List on-robot audio clips"),
    ("put", "/api/v2/robot/audio/play", "audio (b108gl)", "Play a sound on the robot speaker"),
];

/// The path's second segment (`/api/v2/<tag>/...`) as the OpenAPI tag.
fn tag_for(path: &str) -> String {
    path.split('/').nth(3).unwrap_or("api").to_string()
}

/// One generated operation.
fn operation(tag: &str, summary: &str, params: &[String], body: Option<&Json>) -> Json {
    let mut op = Map::new();
    op.insert("tags".into(), json!([tag]));
    if !summary.is_empty() {
        op.insert("summary".into(), json!(summary));
    }
    let parameters: Vec<Json> = params
        .iter()
        .map(|name| {
            json!({
                "name": name, "in": "path", "required": true,
                "schema": { "type": "string" }
            })
        })
        .collect();
    if !parameters.is_empty() {
        op.insert("parameters".into(), json!(parameters));
    }
    if let Some(schema) = body {
        op.insert(
            "requestBody".into(),
            json!({
                "required": true,
                "content": { "application/json": { "schema": schema } }
            }),
        );
    }
    op.insert(
        "responses".into(),
        json!({
            "200": { "description": "Success" },
            "400": { "description": "Invalid request" }
        }),
    );
    Json::Object(op)
}

/// Builds the full OpenAPI 3.0 document (cached).
fn build_openapi() -> String {
    let mut paths: Map<String, Json> = Map::new();

    // Write routes from the validation spec (full path + method + body + params).
    if let Ok(Json::Object(spec)) = serde_json::from_str::<Json>(VALIDATION_SPEC) {
        if let Some(Json::Array(routes)) = spec.get("routes") {
            for r in routes {
                let (Some(path), Some(method)) = (
                    r.get("path").and_then(Json::as_str),
                    r.get("method").and_then(Json::as_str),
                ) else {
                    continue;
                };
                let params: Vec<String> = r
                    .get("params")
                    .and_then(Json::as_array)
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default();
                let body = r.get("body");
                let op = operation(&tag_for(path), "", &params, body);
                let entry = paths.entry(path.to_string()).or_insert_with(|| json!({}));
                if let Json::Object(m) = entry {
                    m.insert(method.to_lowercase(), op);
                }
            }
        }
    }

    // Curated read and b108gl-custom routes.
    for (method, path, tag, summary) in EXTRA_ROUTES {
        // A path param like {name} becomes a path parameter.
        let params: Vec<String> = path
            .split('/')
            .filter_map(|seg| seg.strip_prefix('{').and_then(|s| s.strip_suffix('}')).map(str::to_owned))
            .collect();
        let op = operation(tag, summary, &params, None);
        let entry = paths.entry((*path).to_string()).or_insert_with(|| json!({}));
        if let Json::Object(m) = entry {
            // Don't overwrite a write route already described by the validation spec.
            m.entry((*method).to_string()).or_insert(op);
        }
    }

    let doc = json!({
        "openapi": "3.0.0",
        "info": {
            "title": "Valenada API",
            "version": crate::tools::valetudo_version(),
            "description": "HTTP API of the Valenada daemon (a cloud-free Valetudo port). \
                Write endpoints and their request schemas come from the embedded OpenAPI \
                validation spec; read and b108gl-specific endpoints are curated. Response \
                bodies are not modelled here."
        },
        "servers": [{ "url": "/" }],
        "paths": Json::Object(paths)
    });
    serde_json::to_string(&doc).unwrap_or_else(|_| "{}".to_string())
}

/// The cached OpenAPI document as a JSON string.
pub fn openapi_json() -> &'static str {
    static DOC: OnceLock<String> = OnceLock::new();
    DOC.get_or_init(build_openapi)
}

/// The Swagger UI page. Loads swagger-ui from a CDN and points it at the spec.
pub const SWAGGER_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8"/>
  <meta name="viewport" content="width=device-width, initial-scale=1"/>
  <title>Valenada API</title>
  <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/swagger-ui-dist@5/swagger-ui.css"/>
</head>
<body>
  <div id="swagger-ui"></div>
  <script src="https://cdn.jsdelivr.net/npm/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
  <script>
    window.onload = function () {
      window.ui = SwaggerUIBundle({
        url: "/swagger/openapi.json",
        dom_id: "#swagger-ui",
        deepLinking: true,
        tryItOutEnabled: true
      });
    };
  </script>
</body>
</html>
"##;
