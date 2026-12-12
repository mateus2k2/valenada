//! Thin fetch wrapper: JSON in, JSON out, errors as [`ApiError`].
//!
//! All paths are relative to [`BASE`], which itself is relative to the page so
//! the UI also works behind a reverse proxy that mounts it under a sub-path.

use gloo_net::http::{Request, RequestBuilder, Response};
use serde::{de::DeserializeOwned, Serialize};
use std::cell::RefCell;

pub const BASE: &str = "./api/v2";

pub use super::error::ApiError;

thread_local! {
    /// Commit id the backend reported on the first response we saw.
    static COMMIT_ID: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn url(path: &str) -> String {
    format!("{BASE}{path}")
}

/// A frontend that is older than the backend it talks to can do real damage,
/// so the page reloads itself as soon as the backend's commit id changes.
fn check_commit_id(res: &Response) {
    let Some(id) = res.headers().get("x-valetudo-commit-id") else {
        return;
    };
    let changed = COMMIT_ID.with(|c| {
        let mut c = c.borrow_mut();
        match c.as_deref() {
            None => {
                *c = Some(id);
                false
            }
            Some(known) => known != id,
        }
    });
    if changed {
        if let Some(w) = web_sys::window() {
            let _ = w.location().reload();
        }
    }
}

async fn finish(res: Result<Response, gloo_net::Error>) -> Result<Response, ApiError> {
    let res = res.map_err(|e| ApiError::network(e.to_string()))?;
    check_commit_id(&res);
    if res.ok() {
        return Ok(res);
    }
    let body = res.text().await.unwrap_or_default();
    Err(ApiError::status(res.status(), &res.status_text(), &body))
}

async fn send(req: RequestBuilder) -> Result<Response, ApiError> {
    finish(req.send().await).await
}

async fn send_json<B: Serialize + ?Sized>(
    req: RequestBuilder,
    body: &B,
) -> Result<Response, ApiError> {
    let req = req
        .json(body)
        .map_err(|e| ApiError::network(e.to_string()))?;
    finish(req.send().await).await
}

async fn parse<T: DeserializeOwned>(res: Response) -> Result<T, ApiError> {
    let text = res
        .text()
        .await
        .map_err(|e| ApiError::network(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| ApiError::decode(e.to_string()))
}

/// `GET` returning JSON.
pub async fn get<T: DeserializeOwned>(path: &str) -> Result<T, ApiError> {
    parse(send(Request::get(&url(path))).await?).await
}

/// `GET` returning the body as text.
pub async fn get_text(path: &str) -> Result<String, ApiError> {
    send(Request::get(&url(path)))
        .await?
        .text()
        .await
        .map_err(|e| ApiError::network(e.to_string()))
}

/// `PUT` with a JSON body; the response body is ignored.
pub async fn put<B: Serialize + ?Sized>(path: &str, body: &B) -> Result<(), ApiError> {
    send_json(Request::put(&url(path)), body).await.map(drop)
}

/// `PUT` with a JSON body, returning JSON.
pub async fn put_returning<B: Serialize + ?Sized, T: DeserializeOwned>(
    path: &str,
    body: &B,
) -> Result<T, ApiError> {
    parse(send_json(Request::put(&url(path)), body).await?).await
}

/// `PUT` with a raw (non-JSON) body such as a `File`/`Blob`; response ignored.
pub async fn put_body(
    path: &str,
    body: impl Into<wasm_bindgen::JsValue>,
) -> Result<(), ApiError> {
    let req = Request::put(&url(path))
        .body(body)
        .map_err(|e| ApiError::network(e.to_string()))?;
    finish(req.send().await).await.map(drop)
}

/// `POST` with a JSON body; the response body is ignored.
pub async fn post<B: Serialize + ?Sized>(path: &str, body: &B) -> Result<(), ApiError> {
    send_json(Request::post(&url(path)), body).await.map(drop)
}

/// `DELETE`; the response body is ignored.
pub async fn delete(path: &str) -> Result<(), ApiError> {
    send(Request::delete(&url(path))).await.map(drop)
}
