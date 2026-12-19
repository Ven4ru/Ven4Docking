//! HTTP: panel API v1 (LAN, phone token), hello (re-finding the PC, no token), pairing, static panel/icons/APK, editor API (127.0.0.1 + X-Admin-Key).

pub mod admin;
pub mod files;
pub mod hello;
pub mod pair;
pub mod panel;

use crate::config::ct_eq;
use crate::state::AppState;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;

pub type St = State<Arc<AppState>>;

pub fn err(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({"error": msg}))).into_response()
}

pub fn ok_json(v: Value) -> Response {
    Json(v).into_response()
}

/// Parse a JSON body ourselves so every error is JSON (`{"error":"badJson"}`).
pub fn parse_body<T: DeserializeOwned>(body: &[u8]) -> Result<T, Response> {
    let body = if body.is_empty() { b"{}".as_slice() } else { body };
    serde_json::from_slice(body).map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({"error": "badJson", "detail": e.to_string()}))).into_response())
}

pub(crate) fn peer(req: &Request) -> Option<SocketAddr> {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0)
        .or_else(|| req.extensions().get::<axum::extract::connect_info::MockConnectInfo<SocketAddr>>().map(|c| c.0))
}

/// Everything: client must come from a private network (403 otherwise).
async fn private_only(req: Request, next: Next) -> Response {
    match peer(&req) {
        Some(a) if crate::util::is_private(a.ip()) => {
            let mut r = next.run(req).await;
            // Windows PowerShell 5.1 otherwise decodes even UTF-8 JSON as Latin-1.
            // Cover the editor, panel and error payloads without changing binary streams.
            if r.headers().get(header::CONTENT_TYPE).is_some_and(|v| v == "application/json") {
                r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
            }
            r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }
        _ => err(StatusCode::FORBIDDEN, "lan only"),
    }
}

/// /admin/*: only 127.0.0.1 (403) and a matching X-Admin-Key (401).
async fn admin_only(State(st): St, req: Request, next: Next) -> Response {
    match peer(&req) {
        Some(a) if crate::util::is_loopback(a.ip()) => {}
        _ => return err(StatusCode::FORBIDDEN, "localhost only"),
    }
    let key = req.headers().get("x-admin-key").and_then(|v| v.to_str().ok()).unwrap_or("");
    if key.is_empty() || !ct_eq(key.as_bytes(), st.admin_key.as_bytes()) {
        return err(StatusCode::UNAUTHORIZED, "bad admin key");
    }
    next.run(req).await
}

/// Phone id from `Authorization: Bearer <token>`; 401 when missing or unknown.
pub fn phone_from(st: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    let h = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("");
    let token = h.strip_prefix("Bearer ").or_else(|| h.strip_prefix("bearer ")).unwrap_or("").trim();
    if token.is_empty() {
        return Err(err(StatusCode::UNAUTHORIZED, "no token"));
    }
    st.cfg.read().unwrap().phone_by_token(token).map(|p| p.id.clone()).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "bad token"))
}

pub fn router(st: Arc<AppState>) -> Router {
    let admin = admin::router().layer(middleware::from_fn_with_state(st.clone(), admin_only));
    Router::new()
        .route("/api/v1/layout", get(panel::layout))
        .route("/api/v1/state", get(panel::state))
        .route("/api/v1/launch", post(panel::launch))
        .route("/api/v1/media", post(panel::media))
        .route("/api/v1/phone", post(panel::phone))
        .route("/api/v1/power", post(panel::power))
        .route("/api/v1/action", post(panel::action))
        .route("/api/v1/audio", post(panel::audio))
        .route("/api/v1/obs", post(panel::obs))
        .route("/api/v1/notify", post(panel::notify))
        .route("/api/v1/alert", post(panel::alert))
        .route("/api/v1/cover", get(panel::cover))
        .route("/api/v1/hello", post(hello::hello))
        .route("/api/v1/camera", get(crate::camera::http::ws))
        .route("/api/v1/camera/start", post(crate::camera::http::phone_start))
        .route("/api/v1/camera/stop", post(crate::camera::http::phone_stop))
        .route("/camera/{file}", get(crate::camera::http::ts_stream))
        .route("/api/v1/monitor/start", post(crate::monitor::http::phone_start))
        .route("/api/v1/monitor/stop", post(crate::monitor::http::phone_stop))
        .route("/api/v1/monitor/probe", post(crate::monitor::http::probe))
        .route("/api/{*rest}", get(api_404).post(api_404))
        .route("/pair/start", post(pair::start))
        .route("/pair/{id}", get(pair::status))
        .route("/apk/{file}", get(files::apk))
        .route("/icons/{file}", get(files::icon))
        .nest("/admin", admin)
        .fallback(get(files::panel))
        .layer(middleware::from_fn(private_only))
        .with_state(st)
}

async fn api_404() -> Response {
    err(StatusCode::NOT_FOUND, "no such api")
}
