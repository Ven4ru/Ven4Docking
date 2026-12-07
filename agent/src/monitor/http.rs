//! HTTP side of the monitor: the panel's button (`/api/v1/monitor/start|stop`), the launcher's cable probe
//! (`/api/v1/monitor/probe`) and the editor (`/admin/monitor`). Contract: SEAMS 1.4 §3–§5.

use super::MonitorCfg;
use crate::http::{err, ok_json, parse_body, phone_from, St};
use crate::state::AppState;
use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::Instant;

pub fn cfg(st: &AppState) -> MonitorCfg {
    st.cfg.read().unwrap().monitor.clone().unwrap_or_default()
}

/// `monitor` key of /api/v1/state (absent without the module).
pub fn state_value(st: &AppState, phone: &str) -> Option<Value> {
    st.monitor.phone_state(phone, &cfg(st))
}

fn refuse(status: u16, reason: &str) -> Response {
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::PRECONDITION_FAILED);
    // the panel reads `reason`, the editor `error`
    (code, axum::Json(json!({"error": reason, "reason": reason}))).into_response()
}

/// Checks and starts the mode for `phone` (panel and editor).
fn start_for(st: &AppState, phone: &str) -> Response {
    let m = &st.monitor;
    let c = cfg(st);
    if !m.installed() {
        return refuse(412, "no_module");
    }
    if !m.driver_installed() {
        return refuse(412, "no_driver");
    }
    if c.blocked.iter().any(|b| b == phone) {
        return refuse(412, "blocked");
    }
    match m.start(phone, c) {
        Ok(()) => (StatusCode::ACCEPTED, axum::Json(json!({"ok": true}))).into_response(),
        Err((s, r)) => refuse(s, r),
    }
}

/// POST /api/v1/monitor/start → 202 / 409 (another phone) / 412 (no cable, driver, module; blocked).
pub async fn phone_start(st: St, headers: HeaderMap) -> Response {
    let phone = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    start_for(&st, &phone)
}

/// POST /api/v1/monitor/stop → 200 (turns off the mode of this phone; nothing to do — still 200).
pub async fn phone_stop(st: St, headers: HeaderMap) -> Response {
    let phone = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if st.monitor.active_phone().is_some_and(|(p, _)| p == phone) {
        st.monitor.stop("stop");
    }
    ok_json(json!({"ok": true}))
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    nonce: String,
}

/// POST /api/v1/monitor/probe `{"nonce"}` → 200 (this agent sent that code: the cable is this phone's), 404 (not
/// ours — normal, the launcher asks every PC of its list), 401 (not paired).
pub async fn probe(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let phone = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let b: Probe = match parse_body(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if !st.monitor.installed() || !super::adb::valid_nonce(&b.nonce) || !st.monitor.devices.answer(&b.nonce, &phone, Instant::now()) {
        return err(StatusCode::NOT_FOUND, "unknown nonce");
    }
    tracing::info!("monitor: USB cable belongs to phone {phone}");
    ok_json(json!({"ok": true}))
}

/// GET /admin/monitor (SEAMS §3).
pub async fn admin_get(st: St) -> Response {
    let m = &st.monitor;
    let installed = m.installed();
    let c = cfg(&st);
    let phones: Vec<String> = st.cfg.read().unwrap().phones.iter().map(|p| p.id.clone()).collect();
    let driver = if installed { m.driver_state() } else if m.driver_installed() { "installed" } else { "missing" };
    let active = m.active_phone().map(|(p, _)| p);
    let online = m.devices.online.load(Ordering::Relaxed);
    let unauthorized = m.devices.any_unauthorized();
    let list: Vec<Value> = phones
        .iter()
        .map(|id| {
            let usb = m.devices.serial_of(id).is_some();
            let reason = if c.blocked.iter().any(|b| b == id) {
                "blocked"
            } else if usb {
                "ok"
            } else if !online {
                "unknown"
            } else if unauthorized {
                "unauthorized"
            } else {
                "no_usb"
            };
            let s = m.stats_of(id);
            json!({
                "id": id,
                "usb": usb,
                "reason": reason,
                "fps": s.as_ref().map(|s| s.fps.load(Ordering::Relaxed)),
                "encoder": s.as_ref().and_then(|s| s.encoder_name()),
                "latencyMs": s.as_ref().map(|s| s.latency_ms.load(Ordering::Relaxed)),
            })
        })
        .collect();
    let error = active.as_ref().map(|_| Value::Null).unwrap_or_else(|| json!(m.shared.errors.lock().unwrap().values().last()));
    ok_json(json!({
        "module": installed,
        "version": m.module().map(|x| x.version),
        "driver": driver,
        "active": active,
        "phones": list,
        "error": error,
    }))
}

#[derive(Deserialize)]
struct AdminOp {
    op: String,
    #[serde(default)]
    phone: Option<String>,
}

/// POST /admin/monitor `{"op":"stop"}` | `{"op":"start","phone":"<id>"}`.
pub async fn admin_post(st: St, body: Bytes) -> Response {
    let b: AdminOp = match parse_body(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match b.op.as_str() {
        "stop" => {
            st.monitor.stop("editor");
            ok_json(json!({"ok": true}))
        }
        // 202 like the panel; 409/412 with {"error"}
        "start" => {
            let Some(phone) = b.phone.filter(|p| st.cfg.read().unwrap().phones.iter().any(|x| &x.id == p)) else {
                return err(StatusCode::BAD_REQUEST, "unknown phone");
            };
            start_for(&st, &phone)
        }
        _ => err(StatusCode::BAD_REQUEST, "unknown op"),
    }
}
