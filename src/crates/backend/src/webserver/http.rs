//! Response helpers that answer the way the original's Express app does.

use super::validation::ParsedBody;
use crate::core::capabilities::CapabilityError;
use crate::log_warn;
use axum::body::{Body, Bytes};
use axum::extract::{FromRequest, Request};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Value as Json;

const JSON_TYPE: HeaderValue = HeaderValue::from_static("application/json; charset=utf-8");
const TEXT_TYPE: HeaderValue = HeaderValue::from_static("text/plain; charset=utf-8");
const HTML_TYPE: HeaderValue = HeaderValue::from_static("text/html; charset=utf-8");

fn with_type(status: StatusCode, content_type: HeaderValue, body: impl Into<Body>) -> Response {
    let mut res = Response::new(body.into());
    *res.status_mut() = status;
    res.headers_mut().insert(header::CONTENT_TYPE, content_type);
    res
}

/// `res.json(value)`.
pub fn json<T: Serialize + ?Sized>(value: &T) -> Response {
    json_status(StatusCode::OK, value)
}

/// `res.status(status).json(value)`.
pub fn json_status<T: Serialize + ?Sized>(status: StatusCode, value: &T) -> Response {
    match serde_json::to_vec(value) {
        Ok(body) => with_type(status, JSON_TYPE, body),
        Err(_) => send_status(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

/// `res.sendStatus(status)`: the reason phrase as a plain-text body.
pub fn send_status(status: StatusCode) -> Response {
    text(
        status,
        status.canonical_reason().unwrap_or_default().to_string(),
    )
}

/// `res.status(status).send(text)`. Express sends strings as HTML.
pub fn text(status: StatusCode, body: String) -> Response {
    with_type(status, TEXT_TYPE, body)
}

pub fn html(status: StatusCode, body: String) -> Response {
    with_type(status, HTML_TYPE, body)
}

/// The 500 a capability router answers with: the error message as a JSON string.
pub fn capability_error(router: &str, path: &str, body: &Json, err: &CapabilityError) -> Response {
    let message = err.message();
    match err {
        CapabilityError::Firmware(_) => log_warn!(
            "{router}: Received error from robot while handling route \"{path}\" {{ body: {body}, message: '{message}' }}"
        ),
        _ => log_warn!("{router}: Error while handling route \"{path}\" {{ body: {body}, message: '{message}' }}"),
    }
    json_status(StatusCode::INTERNAL_SERVER_ERROR, message)
}

/// The JSON body of a PUT or POST: what the body parser of
/// [`validation`](super::validation) read, which on a route of the OpenAPI
/// spec has passed validation by now and may well be `{}`.
///
/// Where no body was parsed (a route outside the spec, or a router used
/// without the web server's layers) an absent or empty body is a 400, and a
/// body that is not a JSON object or array a 500.
pub struct JsonBody(pub Json);

impl<S: Send + Sync> FromRequest<S> for JsonBody {
    type Rejection = Response;

    async fn from_request(mut req: Request, state: &S) -> Result<Self, Self::Rejection> {
        if let Some(ParsedBody(Some(body))) = req.extensions_mut().remove::<ParsedBody>() {
            return Ok(JsonBody(body));
        }
        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|_| send_status(StatusCode::INTERNAL_SERVER_ERROR))?;
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Err(send_status(StatusCode::BAD_REQUEST));
        }
        match serde_json::from_slice::<Json>(&bytes) {
            Ok(Json::Object(m)) if m.is_empty() => Err(send_status(StatusCode::BAD_REQUEST)),
            Ok(Json::Array(a)) if a.is_empty() => Err(send_status(StatusCode::BAD_REQUEST)),
            Ok(v @ (Json::Object(_) | Json::Array(_))) => Ok(JsonBody(v)),
            _ => Err(send_status(StatusCode::INTERNAL_SERVER_ERROR)),
        }
    }
}

/// The 400 for a body that does not fit the route.
pub fn invalid_payload(errors: Json) -> Response {
    json_status(
        StatusCode::BAD_REQUEST,
        &serde_json::json!({ "message": "Request payload is invalid.", "error": errors }),
    )
}

impl IntoResponse for JsonBody {
    fn into_response(self) -> Response {
        json(&self.0)
    }
}
