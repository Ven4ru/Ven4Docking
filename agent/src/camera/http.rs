//! HTTP side of the camera: editor API, phone API, the phone's WebSocket and the MPEG-TS stream for OBS.

use super::net::{self, NetInfo, Verdict};
use super::proto::{self, Frame};
use super::ts::Muxer;
use super::{drop_session, random_hex, CameraCfg, Ctl, Phase, Request, Session, Sink, Stats};
use crate::http::{err, ok_json, parse_body, phone_from, St};
use crate::state::AppState;
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Path};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

/// Most OBS clients at once.
const TS_CLIENTS: usize = 4;

/// MPEG-TS fan-out to local readers (OBS). A new reader starts at the next key frame.
pub struct TsHub {
    pub number: String,
    mux: Mutex<Muxer>,
    clients: Mutex<Vec<TsClient>>,
}

struct TsClient {
    tx: tokio::sync::mpsc::Sender<Bytes>,
    synced: bool,
}

impl TsHub {
    pub fn new(number: String) -> TsHub {
        TsHub { number, mux: Mutex::new(Muxer::new()), clients: Mutex::new(Vec::new()) }
    }

    pub fn push(&self, f: &Frame, stats: &Stats) {
        let mut cl = self.clients.lock().unwrap();
        if cl.is_empty() {
            return;
        }
        let mut out = Vec::with_capacity(f.data.len() + f.data.len() / 8 + 512);
        self.mux.lock().unwrap().frame(f.key, f.time_us, f.data, &mut out);
        let bytes = Bytes::from(out);
        let mut sent = false;
        cl.retain_mut(|c| {
            if !c.synced && !f.key {
                return true;
            }
            match c.tx.try_send(bytes.clone()) {
                Ok(()) => {
                    c.synced = true;
                    sent = true;
                    true
                }
                // slow reader: skip to the next key frame
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                    c.synced = false;
                    true
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
            }
        });
        if sent {
            stats.consumer_seen();
        }
    }

    fn subscribe(&self) -> Option<tokio::sync::mpsc::Receiver<Bytes>> {
        let mut cl = self.clients.lock().unwrap();
        cl.retain(|c| !c.tx.is_closed());
        if cl.len() >= TS_CLIENTS {
            return None;
        }
        let (tx, rx) = tokio::sync::mpsc::channel(60);
        cl.push(TsClient { tx, synced: false });
        Some(rx)
    }

    pub fn clients(&self) -> usize {
        self.clients.lock().unwrap().iter().filter(|c| !c.tx.is_closed()).count()
    }
}

fn cam_cfg(st: &AppState) -> CameraCfg {
    st.cfg.read().unwrap().camera.clone().unwrap_or_else(|| serde_json::from_str("{}").unwrap())
}

/// The module is installed and the phone is in `camera.phones`.
pub fn allowed(st: &AppState, phone: &str) -> bool {
    st.camera.installed() && st.cfg.read().unwrap().camera.as_ref().is_some_and(|c| c.phones.iter().any(|p| p == phone))
}

/// `camera` of GET /api/v1/layout.
pub fn layout_value(st: &AppState, phone: &str) -> Value {
    if !allowed(st, phone) {
        return Value::Null;
    }
    let c = cam_cfg(st);
    json!({"quality": c.quality, "camera": c.camera})
}

/// `camera` key of /api/v1/state (absent for phones without the camera).
pub fn state_value(st: &AppState, phone: &str) -> Option<Value> {
    allowed(st, phone).then(|| st.camera.phone_state(phone))
}

/// The camera works only on a network Windows marks private, or on a public one the person confirmed in the editor
/// (spec 1.3 §8, variant 1). `peer`: the phone's address (`None` — the PC's default network). Refused: 403 with
/// the network, which the editor then asks about.
async fn check_network(st: &AppState, peer: Option<IpAddr>) -> Result<(), Response> {
    match st.camera.network(peer).await {
        Some(n) if net::verdict(&n, &st.camera.trusted_networks()) == Verdict::Open => Ok(()),
        Some(n) => {
            let verdict = net::verdict(&n, &st.camera.trusted_networks());
            tracing::info!("camera: refused on the public network «{}» (not confirmed in the editor)", n.name);
            st.camera.note_refused_network(n.clone());
            Err((StatusCode::FORBIDDEN, axum::Json(json!({"error": "network not confirmed", "network": network_value(&n, verdict)}))).into_response())
        }
        None => Err(err(StatusCode::FORBIDDEN, "network unknown")),
    }
}

fn network_value(n: &NetInfo, verdict: Verdict) -> Value {
    json!({"name": n.name, "category": n.category, "gatewayMac": n.gateway_mac, "verdict": verdict})
}

/// The network the editor shows: the one a phone was just refused on, otherwise the PC's default one.
async fn shown_network(st: &AppState) -> Option<NetInfo> {
    match st.camera.refused_network() {
        Some(n) => Some(n),
        None => st.camera.network(None).await,
    }
}

// ---- editor ----

pub async fn admin_get(st: St) -> Response {
    let cam = &st.camera;
    let shown = shown_network(&st).await;
    let trusted = cam.trusted_networks();
    cam.tick();
    let module = cam.module();
    let mode = cam.mode();
    let registered = super::install::is_registered();
    let i = cam.inner.lock().unwrap();
    let mut v = json!({
        "module": {"installed": module.is_some(), "version": module.as_ref().map(|m| m.version.clone())},
        "mode": mode,
        "vcamRegistered": registered,
        "state": i.phase.name(),
        "phone": i.phase.phone(),
        "w": null, "h": null, "fps": null, "kbps": null, "decoder": null,
        "obsUrl": null,
        "error": i.error,
        "network": shown.as_ref().map(|n| network_value(n, net::verdict(n, &trusted))),
        "trustedNetworks": trusted,
    });
    if let Phase::On(s) = &i.phase {
        v["w"] = json!(s.w);
        v["h"] = json!(s.h);
        v["fps"] = json!(s.stats.fps10.load(Ordering::Relaxed) as f64 / 10.0);
        v["kbps"] = json!(s.stats.kbps.load(Ordering::Relaxed));
        if matches!(s.sink, Sink::Vcam(_)) {
            v["decoder"] = json!(if s.stats.hw_decoder.load(Ordering::Relaxed) { "hardware" } else { "software" });
        }
        if let Sink::Ts(h) = &s.sink {
            v["obsUrl"] = json!(format!("http://127.0.0.1:{}/camera/{}.ts", st.port, h.number));
        }
    }
    ok_json(v)
}

#[derive(Deserialize)]
struct AdminOp {
    op: String,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default, rename = "gatewayMac")]
    gateway_mac: Option<String>,
}

pub async fn admin_post(st: St, body: Bytes) -> Response {
    let b: AdminOp = match parse_body(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match b.op.as_str() {
        "stop" => {
            let cam = &st.camera;
            let s = cam.stop("user");
            cam.inner.lock().unwrap().error = None;
            drop_session(s);
            ok_json(json!({"ok": true}))
        }
        "start" => {
            let Some(phone) = b.phone.filter(|p| !p.is_empty()) else { return err(StatusCode::BAD_REQUEST, "no phone") };
            if !st.camera.installed() {
                return err(StatusCode::CONFLICT, "module not installed");
            }
            if !st.cfg.read().unwrap().phones.iter().any(|p| p.id == phone) || !allowed(&st, &phone) {
                return err(StatusCode::BAD_REQUEST, "camera not allowed for this phone");
            }
            if let Err(r) = check_network(&st, None).await {
                return r;
            }
            let c = cam_cfg(&st);
            st.camera.tick();
            let mut i = st.camera.inner.lock().unwrap();
            if !matches!(i.phase, Phase::Off) {
                return err(StatusCode::CONFLICT, "busy");
            }
            let req = Request { id: random_hex(6), quality: c.quality, camera: c.camera };
            i.phase = Phase::Asking { phone, req, until: Instant::now() + proto::ASK_TTL };
            i.error = None;
            ok_json(json!({"ok": true, "state": "asking"}))
        }
        // «Это ваша сеть? Запомнить»: only the network shown right now, by its gateway MAC
        "trustNetwork" => {
            let Some(mac) = b.gateway_mac.as_deref().and_then(net::parse_mac) else { return err(StatusCode::BAD_REQUEST, "bad gatewayMac") };
            let Some(n) = shown_network(&st).await else { return err(StatusCode::CONFLICT, "network unknown") };
            if n.gateway_mac.as_deref() != Some(mac.as_str()) {
                return err(StatusCode::CONFLICT, "network changed");
            }
            match st.camera.trust_network(net::TrustedNet { gateway_mac: mac, name: n.name.clone() }) {
                Ok(()) => {
                    tracing::info!("camera: network «{}» confirmed in the editor", n.name);
                    ok_json(json!({"ok": true}))
                }
                Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &format!("networks.json: {e}")),
            }
        }
        "forgetNetwork" => {
            let Some(mac) = b.gateway_mac.as_deref().and_then(net::parse_mac) else { return err(StatusCode::BAD_REQUEST, "bad gatewayMac") };
            match st.camera.forget_network(&mac) {
                Ok(found) => ok_json(json!({"ok": true, "forgotten": found})),
                Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &format!("networks.json: {e}")),
            }
        }
        _ => err(StatusCode::BAD_REQUEST, "bad op"),
    }
}

// ---- phone ----

fn phone_allowed(st: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    let phone = phone_from(st, headers)?;
    if !allowed(st, &phone) {
        return Err(err(StatusCode::FORBIDDEN, "camera not allowed"));
    }
    Ok(phone)
}

#[derive(Deserialize, Default)]
struct StartBody {
    #[serde(default)]
    request: Option<String>,
}

/// POST /api/v1/camera/start — after the person agreed on the panel; gives a one-time number (30 s).
pub async fn phone_start(st: St, ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Bytes) -> Response {
    let phone = match phone_allowed(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if let Err(r) = check_network(&st, Some(addr.ip())).await {
        return r;
    }
    let b: StartBody = match parse_body(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let c = cam_cfg(&st);
    st.camera.tick();
    let mut i = st.camera.inner.lock().unwrap();
    let (quality, camera) = match (&i.phase, &b.request) {
        (Phase::Off, None) => (c.quality, c.camera),
        (Phase::Asking { phone: p, req, .. }, Some(id)) if *p == phone && super::ct_eq_str(&req.id, id) => (req.quality.clone(), req.camera.clone()),
        (Phase::Asking { phone: p, req, .. }, None) if *p == phone => (req.quality.clone(), req.camera.clone()),
        (Phase::Starting { phone: p, quality, camera, .. }, _) if *p == phone => (quality.clone(), camera.clone()),
        (Phase::Asking { phone: p, .. }, Some(_)) if *p == phone => return err(StatusCode::NOT_FOUND, "no such request"),
        (Phase::Off, Some(_)) => return err(StatusCode::NOT_FOUND, "no such request"),
        _ => return err(StatusCode::CONFLICT, "busy"),
    };
    let number = random_hex(16);
    i.phase = Phase::Starting { phone, number: number.clone(), until: Instant::now() + proto::START_TTL, quality: quality.clone(), camera: camera.clone() };
    i.error = None;
    ok_json(json!({"start": number, "quality": quality, "camera": camera}))
}

/// POST /api/v1/camera/stop — the phone switches the camera off (or declines the request).
pub async fn phone_stop(st: St, headers: HeaderMap) -> Response {
    let phone = match phone_allowed(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let cam = &st.camera;
    let mine = cam.inner.lock().unwrap().phase.phone() == Some(phone.as_str());
    if mine {
        let s = cam.stop("phone");
        drop_session(s);
    }
    ok_json(json!({"ok": true}))
}

/// GET /api/v1/camera (WebSocket upgrade). Checks before the connection opens: token (401), camera allowed (403),
/// the network (403), no other camera (409), a start number was given to this phone (403).
pub async fn ws(st: St, headers: HeaderMap, mut req: axum::extract::Request) -> Response {
    let phone = match phone_allowed(&st, &headers) {
        Ok(p) => p,
        Err(r) => return r,
    };
    if let Err(r) = check_network(&st, crate::http::peer(&req).map(|a| a.ip())).await {
        return r;
    }
    st.camera.tick();
    {
        let i = st.camera.inner.lock().unwrap();
        match &i.phase {
            Phase::On(_) => return err(StatusCode::CONFLICT, "camera busy"),
            Phase::Starting { phone: p, .. } if *p == phone => {}
            _ => return err(StatusCode::FORBIDDEN, "not confirmed on the phone"),
        }
    }
    let h = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    let key = headers.get("sec-websocket-key").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    if h("upgrade") != "websocket" || !h("connection").contains("upgrade") || h("sec-websocket-version") != "13" || key.is_empty() {
        return err(StatusCode::BAD_REQUEST, "websocket upgrade expected");
    }
    let on_upgrade = hyper::upgrade::on(&mut req);
    let st2 = st.0.clone();
    tokio::spawn(async move {
        match on_upgrade.await {
            Ok(up) => run_ws(st2, phone, hyper_util::rt::TokioIo::new(up)).await,
            Err(e) => tracing::warn!("camera: upgrade failed: {e}"),
        }
    });
    Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header(header::UPGRADE, "websocket")
        .header(header::CONNECTION, "upgrade")
        .header("sec-websocket-accept", tokio_tungstenite::tungstenite::handshake::derive_accept_key(key.as_bytes()))
        .body(Body::empty())
        .unwrap_or_else(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "upgrade"))
}

async fn close<S>(ws: &mut WebSocketStream<S>, code: CloseCode, reason: &str)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let _ = ws.send(Message::Close(Some(CloseFrame { code, reason: reason.to_string().into() }))).await;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), ws.close(None)).await;
}

/// Checks the start number and switches starting → on.
fn claim(st: &AppState, phone: &str, m: &proto::StartMsg, ctl: tokio::sync::mpsc::UnboundedSender<Ctl>, stats: Arc<Stats>) -> Result<u64, &'static str> {
    st.camera.tick();
    let mut i = st.camera.inner.lock().unwrap();
    match &i.phase {
        Phase::Starting { phone: p, number, .. } if p == phone && super::ct_eq_str(number, &m.start) => {}
        Phase::On(_) => return Err("camera busy"),
        _ => return Err("bad or expired start number"),
    }
    let id = st.camera.next_session_id();
    i.phase = Phase::On(Box::new(Session {
        id,
        phone: phone.to_string(),
        w: m.w,
        h: m.h,
        fps: m.fps,
        rotation: m.rotation,
        started: Instant::now(),
        ctl,
        stats,
        sink: Sink::Pending,
    }));
    Ok(id)
}

fn deliver(st: &AppState, id: u64, f: &Frame) -> bool {
    let i = st.camera.inner.lock().unwrap();
    let Phase::On(s) = &i.phase else { return false };
    if s.id != id {
        return false;
    }
    match &s.sink {
        Sink::Vcam(v) => v.push(super::vcam::Job { key: f.key, time_us: f.time_us, data: f.data.to_vec() }),
        Sink::Ts(h) => h.push(f, &s.stats),
        Sink::Pending => {}
    }
    true
}

pub async fn run_ws<S>(st: Arc<AppState>, phone: String, io: S)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let max = proto::MAX_FRAME + proto::FRAME_HEADER;
    let cfg = WebSocketConfig::default().max_message_size(Some(max)).max_frame_size(Some(max));
    let mut ws = WebSocketStream::from_raw_socket(io, Role::Server, Some(cfg)).await;
    let start = match tokio::time::timeout(proto::START_WAIT, ws.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => proto::parse_start(t.as_str()),
        _ => Err("no start message"),
    };
    let m = match start {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("camera: phone {phone}: {e}");
            close(&mut ws, CloseCode::Policy, e).await;
            return;
        }
    };
    let (ctl_tx, mut ctl_rx) = tokio::sync::mpsc::unbounded_channel();
    let stats = Arc::new(Stats::new());
    let id = match claim(&st, &phone, &m, ctl_tx.clone(), stats.clone()) {
        Ok(id) => id,
        Err(e) => {
            tracing::warn!("camera: phone {phone}: {e}");
            close(&mut ws, CloseCode::Policy, e).await;
            return;
        }
    };
    let sink = if st.camera.vcam_possible() {
        let (s2, c2, rot) = (stats.clone(), ctl_tx.clone(), m.rotation);
        match tokio::task::spawn_blocking(move || super::vcam::VcamSink::start(s2, rot, c2)).await {
            Ok(Ok(v)) => Ok(Sink::Vcam(v)),
            Ok(Err(e)) => Err(e),
            Err(e) => Err(e.to_string()),
        }
    } else {
        Ok(Sink::Ts(Arc::new(TsHub::new(random_hex(16)))))
    };
    match sink {
        Ok(sink) => {
            let mut i = st.camera.inner.lock().unwrap();
            match &mut i.phase {
                Phase::On(s) if s.id == id => s.sink = sink,
                _ => {
                    // stopped meanwhile
                    drop(i);
                    drop_session(Some(Box::new(Session {
                        id,
                        phone: phone.clone(),
                        w: 0,
                        h: 0,
                        fps: 0,
                        rotation: 0,
                        started: Instant::now(),
                        ctl: ctl_tx.clone(),
                        stats: stats.clone(),
                        sink,
                    })));
                }
            }
        }
        Err(e) => {
            tracing::warn!("camera: {e}");
            drop_session(st.camera.end(id, Some(format!("Виртуальная камера: {e}"))));
            let _ = ws.send(Message::Text(proto::op_stop("error").into())).await;
            close(&mut ws, CloseCode::Error, "camera error").await;
            return;
        }
    }
    tracing::info!("camera: on, phone {phone}, {}x{} {} fps", m.w, m.h, m.fps);
    let started = Instant::now();
    let mut last_frame = tokio::time::Instant::now();
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    let (mut f0, mut b0, mut t0) = (0u64, 0u64, Instant::now());
    let mut error: Option<String> = None;
    loop {
        tokio::select! {
            r = tokio::time::timeout_at(last_frame + proto::SILENCE, ws.next()) => match r {
                Err(_) => {
                    error = Some("Нет кадров от телефона 5 с".into());
                    let _ = ws.send(Message::Text(proto::op_stop("silence").into())).await;
                    close(&mut ws, CloseCode::Policy, "no frames").await;
                    break;
                }
                Ok(None) => break,
                Ok(Some(Err(e))) => {
                    error = Some(match e {
                        tokio_tungstenite::tungstenite::Error::Capacity(_) => "Кадр больше 1 МБ".into(),
                        _ => "Связь с телефоном прервалась".into(),
                    });
                    close(&mut ws, CloseCode::Size, "frame too large").await;
                    break;
                }
                Ok(Some(Ok(Message::Binary(b)))) => match proto::parse_frame(&b) {
                    Ok(f) => {
                        last_frame = tokio::time::Instant::now();
                        stats.frames.fetch_add(1, Ordering::Relaxed);
                        stats.bytes.fetch_add(f.data.len() as u64, Ordering::Relaxed);
                        if !deliver(&st, id, &f) {
                            break;
                        }
                    }
                    Err(e) => {
                        error = Some(if e.contains("1 MB") { "Кадр больше 1 МБ".into() } else { "Неверный кадр".into() });
                        close(&mut ws, CloseCode::Size, e).await;
                        break;
                    }
                },
                Ok(Some(Ok(Message::Close(_)))) => break,
                Ok(Some(Ok(_))) => {}
            },
            c = ctl_rx.recv() => match c {
                Some(Ctl::Key) => {
                    let _ = ws.send(Message::Text(proto::op_key().into())).await;
                }
                Some(Ctl::Stop(reason)) => {
                    let _ = ws.send(Message::Text(proto::op_stop(&reason).into())).await;
                    close(&mut ws, CloseCode::Normal, &reason).await;
                    break;
                }
                None => break,
            },
            _ = tick.tick() => {
                let (f, b) = (stats.frames.load(Ordering::Relaxed), stats.bytes.load(Ordering::Relaxed));
                let dt = t0.elapsed().as_secs_f64().max(0.001);
                stats.fps10.store(((f - f0) as f64 * 10.0 / dt).round() as u32, Ordering::Relaxed);
                stats.kbps.store(((b - b0) as f64 * 8.0 / 1000.0 / dt).round() as u32, Ordering::Relaxed);
                (f0, b0, t0) = (f, b, Instant::now());
                let reason = if stats.idle_for() > proto::IDLE {
                    Some("idle")
                } else if started.elapsed() > proto::MAX_ON {
                    Some("limit")
                } else {
                    None
                };
                if let Some(r) = reason {
                    tracing::info!("camera: off ({r})");
                    let _ = ws.send(Message::Text(proto::op_stop(r).into())).await;
                    close(&mut ws, CloseCode::Normal, r).await;
                    break;
                }
            }
        }
    }
    tracing::info!("camera: connection of phone {phone} closed");
    drop_session(st.camera.end(id, error));
}

/// GET /camera/<number>.ts — MPEG-TS for OBS, only from this PC and only while the camera is on.
pub async fn ts_stream(st: St, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path(file): Path<String>) -> Response {
    if !crate::util::is_loopback(addr.ip()) {
        return err(StatusCode::FORBIDDEN, "localhost only");
    }
    let Some(number) = file.strip_suffix(".ts") else { return err(StatusCode::NOT_FOUND, "no such stream") };
    let rx = {
        let i = st.camera.inner.lock().unwrap();
        match &i.phase {
            Phase::On(s) => match &s.sink {
                Sink::Ts(h) if super::ct_eq_str(&h.number, number) => {
                    let rx = h.subscribe();
                    if rx.is_some() {
                        let _ = s.ctl.send(Ctl::Key);
                    }
                    rx
                }
                _ => return err(StatusCode::NOT_FOUND, "no such stream"),
            },
            _ => return err(StatusCode::NOT_FOUND, "no such stream"),
        }
    };
    let Some(rx) = rx else { return err(StatusCode::TOO_MANY_REQUESTS, "too many readers") };
    let stream = futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|b| (Ok::<Bytes, std::io::Error>(b), rx)) });
    ([(header::CONTENT_TYPE, "video/mp2t"), (header::CACHE_CONTROL, "no-store")], Body::from_stream(stream)).into_response()
}
