//! /api/v1/* for the phone (token required).

use super::{err, ok_json, parse_body, phone_from, St};
use crate::actions::{run_action, AudioOp, PowerAction, SHUTDOWN_DELAY};
use crate::ai::unix_now;
use crate::layout::Layout;
use crate::poll::{state_key, DATA_BLOCKS};
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::Query;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// URL of an app/action icon: the configured file, else `icons/<id>.png` when it exists.
fn icon_url(st: &AppState, id: &str, icon: &Option<String>) -> Option<String> {
    match icon {
        Some(i) if !i.is_empty() => Some(format!("/{}", i.trim_start_matches('/').replace('\\', "/"))),
        _ => {
            let f = st.paths.icons.join(format!("{id}.png"));
            f.exists().then(|| format!("/icons/{id}.png"))
        }
    }
}

/// GET /api/v1/layout — the phone's layout + phone-level settings + theme, weather, apps, actions,
/// wake-on-LAN target and notification settings for the panel.
pub async fn layout(st: St, headers: HeaderMap) -> Response {
    let phone_id = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let st2 = st.0.clone();
    let wol = tokio::task::spawn_blocking(move || st2.wol_target()).await.ok().flatten();
    let l = st.layout_for(&phone_id);
    let cfg = st.cfg.read().unwrap();
    let phone = cfg.phones.iter().find(|p| p.id == phone_id);
    let mut v = serde_json::to_value(&l).unwrap_or(Value::Null);
    let o = v.as_object_mut().unwrap();
    o.insert("night".into(), phone.and_then(|p| p.night.clone()).map(|n| serde_json::to_value(n).unwrap()).unwrap_or(Value::Null));
    o.insert("dimWhenPcOffline".into(), json!(phone.map(|p| p.dim_when_pc_offline).unwrap_or(true)));
    o.insert("burnInShift".into(), json!(phone.map(|p| p.burn_in_shift).unwrap_or(true)));
    o.insert("theme".into(), json!(phone.and_then(|p| p.theme.as_deref()).unwrap_or(&cfg.theme)));
    o.insert("language".into(), json!(cfg.language));
    o.insert("saver".into(), phone.and_then(|p| p.saver.as_ref()).filter(|s| s.enabled).map(|s| serde_json::to_value(s).unwrap()).unwrap_or(Value::Null));
    o.insert("accentFromCover".into(), json!(phone.is_some_and(|p| p.accent_from_cover)));
    let hide = phone.and_then(|p| p.guest_hide.clone()).unwrap_or_else(|| crate::settings::GUEST_HIDE.iter().map(|s| s.to_string()).collect());
    o.insert("guestHide".into(), json!(hide));
    let a = cfg.alerts_cfg();
    o.insert("alerts".into(), json!({"enabled": a.enabled, "flash": a.flash, "sound": a.sound}));
    o.insert("weather".into(), cfg.weather.as_ref().map(|w| serde_json::to_value(w).unwrap()).unwrap_or(Value::Null));
    let apps: Vec<Value> = cfg.apps.iter().map(|a| json!({"id": a.id, "title": a.title, "icon": icon_url(&st, &a.id, &a.icon)})).collect();
    o.insert("apps".into(), Value::Array(apps));
    // the panel needs only what to draw; keys, text and steps stay on the PC
    let actions: Vec<Value> =
        cfg.actions.iter().map(|a| json!({"id": a.id, "title": a.title, "icon": icon_url(&st, &a.id, &a.icon), "kind": a.kind})).collect();
    o.insert("actions".into(), Value::Array(actions));
    o.insert("wol".into(), wol.map(|(mac, broadcast)| json!({"mac": mac, "broadcast": broadcast})).unwrap_or(Value::Null));
    o.insert("notify".into(), json!({"nightFlash": cfg.notify_cfg().night_flash}));
    drop(cfg);
    o.insert("camera".into(), crate::camera::http::layout_value(&st, &phone_id));
    ok_json(v)
}

/// Data keys a phone may get: sound only with `mixer`/`keys`, OBS and notifications only with their block,
/// `running` only with program screens.
fn key_allowed(l: &Layout, key: &str) -> bool {
    match key {
        "audio" => l.has_block("mixer") || l.has_block("keys") || l.has_block("call"),
        "obs" => l.has_block("obs"),
        "notify" => l.has_block("notify"),
        "running" => !l.watched_exes().is_empty(),
        "status" => l.has_block("status"),
        "system" => l.has_block("system"),
        "ramTop" => l.block_flag("ram", "top", false),
        "call" => l.has_block("call") || l.has_auto("call"),
        "game" => l.has_block("game") || l.has_auto("game"),
        "calendar" => l.has_block("calendar"),
        "github" => l.has_block("github"),
        "youtube" => l.has_block("youtube"),
        "qr" => l.has_block("qr"),
        _ => true,
    }
}

/// Only this phone's repositories and channels of a shared list.
fn own_items(v: &Value, field: &str, own: &[String]) -> Value {
    v.as_array().map(|a| a.iter().filter(|x| x[field].as_str().is_some_and(|n| own.iter().any(|o| o == n))).cloned().collect()).unwrap_or(Value::Null)
}

/// `have=cpu:1a2b3c4d,ram:…` — fingerprints the panel already has.
fn parse_have(s: &str) -> HashMap<&str, &str> {
    s.split(',').filter_map(|p| p.split_once(':')).take(64).collect()
}

/// GET /api/v1/state?blocks=cpu,gpu,...[&have=cpu:1a2b3c4d,...] — only the requested keys; missing data -> null +
/// errors.<key>. Keys whose fingerprint is in `have` are left out (1.2); `sig` and `ages` come for all of them.
pub async fn state(st: St, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let phone_id = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let l = st.layout_for(&phone_id);
    let mut blocks: Vec<&'static str> = match q.get("blocks") {
        Some(b) => {
            let mut v: Vec<&'static str> = b.split(',').filter_map(|x| DATA_BLOCKS.iter().find(|d| **d == x.trim()).copied()).collect();
            v.dedup();
            v
        }
        None => DATA_BLOCKS.to_vec(),
    };
    blocks.retain(|b| state_key(b).is_some_and(|k| key_allowed(&l, k)));
    // program screens need `running` whatever the panel asked for
    if key_allowed(&l, "running") && !blocks.contains(&"running") {
        blocks.push("running");
    }
    st.demand.touch(&phone_id, &blocks);
    st.phones.lock().unwrap().entry(phone_id.clone()).or_default().last_state = Some(std::time::Instant::now());

    let mut out = Map::new();
    out.insert("time".into(), json!(unix_now()));
    out.insert("host".into(), json!(crate::util::host_name()));
    out.insert("uptime".into(), json!(sysinfo::System::uptime().unwrap_or(0)));
    out.insert("layoutVersion".into(), json!(l.version));
    let mut errors = Map::new();
    let paused = st.paused();
    let data = st.data.lock().unwrap().clone();
    let mut done: Vec<&str> = Vec::new();
    let mut ages = Map::new();
    for b in blocks {
        let key = state_key(b).unwrap();
        if done.contains(&key) {
            continue;
        }
        done.push(key);
        if paused {
            out.insert(key.into(), Value::Null);
            errors.insert(key.into(), json!("агент на паузе"));
            continue;
        }
        if let Some(d) = data.get(key).filter(|_| key != "running" && key != "servers") {
            ages.insert(key.into(), json!(crate::util::round1(d.t.elapsed().as_secs_f64())));
        }
        if key == "qr" {
            out.insert(key.into(), st.qr_value());
            continue;
        }
        if key == "servers" {
            let cfg_has = !st.cfg.read().unwrap().servers.is_empty();
            let snap = st.watch.snapshot();
            if snap.is_empty() && cfg_has {
                out.insert(key.into(), Value::Null);
                errors.insert(key.into(), json!("серверы подключаются…"));
            } else {
                // the age in steps of 5 s: otherwise the list would change on every request
                let snap = snap.into_iter().map(|mut s| {
                    if let Some(a) = s["age"].as_u64() {
                        s["age"] = json!(a / 5 * 5);
                    }
                    s
                });
                out.insert(key.into(), snap.collect());
            }
            continue;
        }
        if key == "running" {
            // only names from this phone's program screens, spelled as in its layout
            let on: Vec<String> = data.get(key).and_then(|d| d.value.as_array().cloned()).unwrap_or_default().iter().filter_map(|x| x.as_str().map(String::from)).collect();
            let list: Vec<Value> = l.watched_exes().into_iter().filter(|n| on.iter().any(|r| r.eq_ignore_ascii_case(n))).map(Value::from).collect();
            out.insert(key.into(), Value::Array(list));
            continue;
        }
        match data.get(key) {
            Some(d) => {
                let v = match key {
                    "github" => own_items(&d.value, "repo", &l.repos()),
                    "youtube" => own_items(&d.value, "channel", &l.channels()),
                    _ => d.value.clone(),
                };
                out.insert(key.into(), v);
                if let Some(e) = &d.err {
                    errors.insert(key.into(), json!(e));
                }
            }
            None => {
                out.insert(key.into(), Value::Null);
                errors.insert(key.into(), json!("данные собираются"));
            }
        }
    }
    let have = q.get("have").map(|s| parse_have(s)).unwrap_or_default();
    let mut sig = Map::new();
    for key in done {
        let Some(v) = out.get(key) else { continue };
        let f = format!("{:08x}", crate::util::fnv1a(v.to_string().as_bytes()));
        if have.get(key) == Some(&f.as_str()) {
            out.remove(key);
        }
        sig.insert(key.into(), json!(f));
    }
    // the camera state comes in every answer (it is small and must not wait for `have`), but it is listed in `sig`
    // like every key: the panel takes from an answer only the keys named there
    if let Some(c) = crate::camera::http::state_value(&st, &phone_id) {
        sig.insert("camera".into(), json!(format!("{:08x}", crate::util::fnv1a(c.to_string().as_bytes()))));
        out.insert("camera".into(), c);
    }
    // the monitor state too: small, and the button must follow the cable at once
    if let Some(m) = crate::monitor::http::state_value(&st, &phone_id) {
        sig.insert("monitor".into(), json!(format!("{:08x}", crate::util::fnv1a(m.to_string().as_bytes()))));
        out.insert("monitor".into(), m);
    }
    out.insert("sig".into(), Value::Object(sig));
    out.insert("ages".into(), Value::Object(ages));
    out.insert("errors".into(), Value::Object(errors));
    ok_json(Value::Object(out))
}

/// GET /api/v1/cover?k=<fingerprint>[&blur=1] — album cover of the current track (memory only), only with a `media`
/// block and only the current picture.
pub async fn cover(st: St, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let (_, l) = match phone_layout(&st, &headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    if !l.has_block("media") {
        return err(StatusCode::FORBIDDEN, "not in layout");
    }
    let c = st.cover.lock().unwrap().clone();
    match c.filter(|c| q.get("k") == Some(&c.k) && !st.paused()) {
        Some(c) => {
            let body = if q.get("blur").is_some_and(|b| b == "1") { c.blur.clone() } else { c.jpeg.clone() };
            ([(axum::http::header::CONTENT_TYPE, "image/jpeg"), (axum::http::header::X_CONTENT_TYPE_OPTIONS, "nosniff")], body).into_response()
        }
        None => err(StatusCode::NOT_FOUND, "no cover"),
    }
}

#[derive(Deserialize)]
struct AlertReq {
    op: String,
    id: String,
}

/// POST /api/v1/alert {"op":"ack","id"} — «Понял»: silent until the condition passes.
pub async fn alert(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let phone_id = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let req: AlertReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if req.op != "ack" {
        return err(StatusCode::BAD_REQUEST, "bad op");
    }
    let items = {
        let mut a = st.alerts.lock().unwrap();
        if !a.ack(&req.id) {
            return err(StatusCode::NOT_FOUND, "unknown alert");
        }
        a.items()
    };
    // the other panels see it without waiting for the next evaluation
    if let Some(d) = st.data.lock().unwrap().get_mut("alerts") {
        d.value["items"] = Value::Array(items);
    }
    tracing::info!("alert acknowledged (phone {phone_id})");
    ok_json(json!({"ok": true}))
}

#[derive(Deserialize)]
struct LaunchReq {
    app: String,
}

/// POST /api/v1/launch {"app":"id"} — only apps from the config list.
pub async fn launch(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let phone_id = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let req: LaunchReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let app = st.cfg.read().unwrap().apps.iter().find(|a| a.id == req.app).cloned();
    let Some(app) = app else { return err(StatusCode::NOT_FOUND, "unknown app") };
    let st2 = st.0.clone();
    let res = tokio::task::spawn_blocking(move || st2.actions.launch(&app)).await.unwrap_or_else(|e| Err(e.to_string()));
    match res {
        Ok(()) => {
            tracing::info!("launch {} (phone {phone_id})", req.app);
            ok_json(json!({"ok": true}))
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

#[derive(Deserialize)]
struct MediaReq {
    action: String,
}

/// POST /api/v1/media {"action": playpause|next|prev|stop|volup|voldown|mute}
pub async fn media(st: St, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(r) = phone_from(&st, &headers) {
        return r;
    }
    let req: MediaReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if crate::metrics::media::media_vk(&req.action).is_none() {
        return err(StatusCode::BAD_REQUEST, "unknown action");
    }
    let st2 = st.0.clone();
    let action = req.action.clone();
    let res = tokio::task::spawn_blocking(move || st2.actions.media(&action)).await.unwrap_or_else(|e| Err(e.to_string()));
    match res {
        Ok(crate::metrics::media::MediaOutcome::Done) => ok_json(json!({"ok": true})),
        Ok(crate::metrics::media::MediaOutcome::Unsupported) => ok_json(json!({"ok": false, "reason": "unsupported"})),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// POST /api/v1/phone {battery, temp, charging, webview, android, model, launcherVersion} — from the launcher;
/// {panelError} — from the panel page: goes to the journal only (the launcher has no console).
pub async fn phone(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let phone_id = match phone_from(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let v: Value = match parse_body(&body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(obj) = v.as_object() else { return err(StatusCode::BAD_REQUEST, "badJson") };
    const KEYS: &[&str] = &["battery", "temp", "charging", "webview", "android", "model", "launcherVersion"];
    let info: Map<String, Value> = obj.iter().filter(|(k, _)| KEYS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    let overheat = st.cfg.read().unwrap().overheat_temp;
    if let Some(t) = info.get("temp").and_then(Value::as_f64) {
        if t >= overheat {
            tracing::warn!("phone {phone_id} overheated: {t} °C");
        }
    }
    let mut phones = st.phones.lock().unwrap();
    let e = phones.entry(phone_id.clone()).or_default();
    if let Some(msg) = obj.get("panelError").and_then(Value::as_str) {
        if e.last_panel_error.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(10)) {
            e.last_panel_error = Some(std::time::Instant::now());
            tracing::warn!("panel error (phone {phone_id}): {}", crate::status_d::clean(msg, 300));
        }
    }
    e.info.extend(info);
    e.last_seen = Some(unix_now());
    ok_json(json!({"ok": true}))
}

/// Phone id and its layout, or the 401 response.
fn phone_layout(st: &AppState, headers: &HeaderMap) -> Result<(String, Layout), Response> {
    let id = phone_from(st, headers)?;
    let l = st.layout_for(&id);
    Ok((id, l))
}

/// Runs a blocking side effect off the runtime.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(e.to_string()))
}

#[derive(Deserialize)]
struct PowerReq {
    action: String,
}

/// POST /api/v1/power {"action": lock|sleep|restart|shutdown|cancel} — only buttons of the phone's `power` block.
pub async fn power(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let (phone_id, l) = match phone_layout(&st, &headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let req: PowerReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let Some(action) = PowerAction::parse(&req.action) else { return err(StatusCode::BAD_REQUEST, "unknown action") };
    if !l.power_allowed(action.as_str()) {
        return err(StatusCode::FORBIDDEN, "not in layout");
    }
    tracing::info!("power {} (phone {phone_id})", action.as_str());
    let st2 = st.0.clone();
    match blocking(move || st2.actions.power(action)).await {
        Ok(()) if matches!(action, PowerAction::Restart | PowerAction::Shutdown) => ok_json(json!({"ok": true, "delay": SHUTDOWN_DELAY})),
        Ok(()) => ok_json(json!({"ok": true})),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

#[derive(Deserialize)]
struct ActionReq {
    id: String,
}

/// POST /api/v1/action {"id"} — an action from `config.actions` listed in the phone's `keys` block.
pub async fn action(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let (phone_id, l) = match phone_layout(&st, &headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let req: ActionReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let (a, apps) = {
        let cfg = st.cfg.read().unwrap();
        (cfg.actions.iter().find(|a| a.id == req.id).cloned(), cfg.apps.clone())
    };
    let Some(a) = a else { return err(StatusCode::NOT_FOUND, "unknown action") };
    if !l.action_allowed(&a.id) {
        return err(StatusCode::FORBIDDEN, "not in layout");
    }
    let st2 = st.0.clone();
    let kind = a.kind.clone();
    match blocking(move || run_action(st2.actions.as_ref(), &a, &apps)).await {
        Ok(()) => {
            tracing::info!("action {} (phone {phone_id})", req.id);
            if kind == "mic" || kind == "audioOut" {
                st.audio_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
                st.demand.wake();
            }
            ok_json(json!({"ok": true}))
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

#[derive(Deserialize)]
struct AudioReq {
    op: String,
    id: Option<String>,
    pid: Option<u32>,
    value: Option<f64>,
    muted: Option<bool>,
}

/// POST /api/v1/audio {"op": output|volume|appMute|mic, ...} — only with a `mixer` block.
pub async fn audio(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let (_, l) = match phone_layout(&st, &headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let req: AudioReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    // the call block has only the microphone and the output device
    let allowed = l.has_block("mixer") || (l.has_block("call") && matches!(req.op.as_str(), "mic" | "output"));
    if !allowed {
        return err(StatusCode::FORBIDDEN, "not in layout");
    }
    let op = match (req.op.as_str(), req.id, req.pid, req.value, req.muted) {
        ("output", Some(id), ..) if !id.is_empty() && id.len() <= 512 => AudioOp::Output(id),
        ("volume", _, Some(pid), Some(v), _) if v.is_finite() => AudioOp::Volume { pid, value: v.clamp(0.0, 1.0) as f32 },
        ("appMute", _, Some(pid), _, Some(m)) => AudioOp::AppMute { pid, muted: m },
        ("mic", _, _, _, Some(m)) => AudioOp::Mic(m),
        ("mic", _, _, _, None) => AudioOp::MicToggle,
        _ => return err(StatusCode::BAD_REQUEST, "bad op"),
    };
    let st2 = st.0.clone();
    match blocking(move || st2.actions.audio(&op)).await {
        Ok(()) => {
            st.audio_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
            st.demand.wake();
            ok_json(json!({"ok": true}))
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

#[derive(Deserialize)]
struct ObsReq {
    op: String,
    name: Option<String>,
}

/// POST /api/v1/obs {"op": stream|record|scene|mute, "name"?} — only with an `obs` block.
pub async fn obs(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let (_, l) = match phone_layout(&st, &headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let req: ObsReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if !l.has_block("obs") {
        return err(StatusCode::FORBIDDEN, "not in layout");
    }
    let Some(cmd) = crate::obs::Cmd::parse(&req.op, req.name.as_deref()) else { return err(StatusCode::BAD_REQUEST, "bad op") };
    let (tx, rx) = tokio::sync::oneshot::channel();
    if st.obs_tx.try_send((cmd, tx)).is_err() {
        return err(StatusCode::SERVICE_UNAVAILABLE, "OBS занят, повторите");
    }
    match tokio::time::timeout(std::time::Duration::from_secs(5), rx).await {
        Ok(Ok(Ok(()))) => ok_json(json!({"ok": true})),
        Ok(Ok(Err(e))) => err(StatusCode::CONFLICT, &e),
        _ => err(StatusCode::GATEWAY_TIMEOUT, "OBS не ответил"),
    }
}

#[derive(Deserialize)]
struct NotifyReq {
    op: String,
    id: Value,
}

/// POST /api/v1/notify {"op": open|dismiss, "id"} — only items on the panel, only with a `notify` block.
pub async fn notify(st: St, headers: HeaderMap, body: Bytes) -> Response {
    let (_, l) = match phone_layout(&st, &headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let req: NotifyReq = match parse_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if !l.has_block("notify") {
        return err(StatusCode::FORBIDDEN, "not in layout");
    }
    let id = match &req.id {
        Value::String(s) => s.parse::<u32>().ok(),
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
        _ => None,
    };
    let Some(id) = id else { return err(StatusCode::BAD_REQUEST, "bad id") };
    match req.op.as_str() {
        "dismiss" => {
            if crate::notify::dismiss(&st, id) {
                ok_json(json!({"ok": true}))
            } else {
                err(StatusCode::NOT_FOUND, "unknown notification")
            }
        }
        "open" => {
            let Some(aumid) = crate::notify::app_of(&st, id) else { return err(StatusCode::NOT_FOUND, "unknown notification") };
            let st2 = st.0.clone();
            match blocking(move || st2.actions.notify_open(&aumid)).await {
                Ok(()) => ok_json(json!({"ok": true})),
                Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
            }
        }
        _ => err(StatusCode::BAD_REQUEST, "bad op"),
    }
}
