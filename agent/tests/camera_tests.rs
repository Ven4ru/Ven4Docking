//! Module «Камера»: protocol parsing, access rules of the phone WebSocket (401/403/409, start number),
//! breaks on a > 1 MB frame and on 5 s of silence, MPEG-TS packets and tables, `.ts` only from 127.0.0.1,
//! editor/phone API shapes, decoder (Windows) and the shared-memory contract with vcam.

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;
use ven4docking_agent::camera::proto::{self, encode_frame, parse_frame, parse_start, split_access_units};
use ven4docking_agent::camera::ts::{self, crc32_mpeg, Muxer};
use ven4docking_agent::camera::net::{self, Category, NetInfo, TrustedNet, Verdict};
use ven4docking_agent::camera::Phase;
use ven4docking_agent::config::{new_token, Config, Paths};
use ven4docking_agent::metrics::media::RecordActions;
use ven4docking_agent::state::AppState;

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const FIXTURE: &[u8] = include_bytes!("fixtures/camera/test-320x240.h264");

struct Env {
    st: Arc<AppState>,
    t1: String,
    t2: String,
    dir: std::path::PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// p1 may use the camera, p2 is paired but not allowed.
fn env(name: &str, module: bool) -> Env {
    // the stream tests use the OBS path: on a PC where the virtual camera is registered, parallel tests would
    // otherwise create Windows virtual cameras at once and fail («camera error»)
    std::env::set_var("VEN4DOCKING_CAMERA_FORCE_OBS", "1");
    let dir = std::env::temp_dir().join(format!("v4d-cam-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("module")).unwrap();
    if module {
        std::fs::write(dir.join("module").join("module.json"), r#"{"id":"camera","version":"1.3.0","minVen4Docking":"1.3.0","files":{}}"#).unwrap();
    }
    let mut paths = Paths::from_home(dir.clone());
    paths.camera_module = dir.join("module");
    let (t1, h1) = new_token();
    let (t2, h2) = new_token();
    let cfg: Config = serde_json::from_value(json!({
        "version": 1, "port": 18765,
        "phones": [{"id": "p1", "name": "A", "tokenHash": h1}, {"id": "p2", "name": "B", "tokenHash": h2}],
        "camera": {"phones": ["p1"], "quality": "480p15", "camera": "back"}
    }))
    .unwrap();
    let st = Arc::new(AppState::new(paths, cfg, KEY.into(), Box::new(RecordActions::default())));
    // the tests do not depend on the network of the machine they run on
    st.camera.override_network(Some(net_info(Category::Private, "Дом", Some(MAC_A))));
    Env { st, t1, t2, dir }
}

const MAC_A: &str = "a0:b1:c2:d3:e4:f5";
const MAC_B: &str = "a0:b1:c2:d3:e4:00";

fn net_info(category: Category, name: &str, mac: Option<&str>) -> NetInfo {
    NetInfo { category, name: name.into(), gateway_mac: mac.map(String::from) }
}

async fn call(st: &Arc<AppState>, from: &str, method: &str, uri: &str, headers: &[(&str, &str)], body: Option<Value>) -> (StatusCode, Value) {
    let addr: SocketAddr = format!("{from}:50000").parse().unwrap();
    let app = ven4docking_agent::http::router(st.clone()).layer(MockConnectInfo(addr));
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let req = req.body(body.map(|b| Body::from(b.to_string())).unwrap_or_else(Body::empty)).unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn bearer(t: &str) -> String {
    format!("Bearer {t}")
}

const WS_HEADERS: [(&str, &str); 4] = [("upgrade", "websocket"), ("connection", "Upgrade"), ("sec-websocket-version", "13"), ("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")]; // RFC 6455 sample nonce, gitleaks:allow

async fn ws_pre(st: &Arc<AppState>, from: &str, token: Option<&str>) -> StatusCode {
    let b = token.map(bearer);
    let mut h: Vec<(&str, &str)> = WS_HEADERS.to_vec();
    if let Some(b) = &b {
        h.push(("authorization", b));
    }
    call(st, from, "GET", "/api/v1/camera", &h, None).await.0
}

/// Phone p1 gets a start number without the editor (button held on the panel).
async fn start_number(e: &Env) -> String {
    let (s, v) = call(&e.st, "192.168.1.50", "POST", "/api/v1/camera/start", &[("authorization", &bearer(&e.t1))], Some(json!({"request": null}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["start"].as_str().unwrap().to_string()
}

async fn serve(st: Arc<AppState>) -> u16 {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let app = ven4docking_agent::http::router(st);
    tokio::spawn(async move {
        let _ = axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    });
    port
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(port: u16, token: &str) -> Result<Ws, tokio_tungstenite::tungstenite::Error> {
    let mut req = format!("ws://127.0.0.1:{port}/api/v1/camera").into_client_request().unwrap();
    req.headers_mut().insert("authorization", bearer(token).parse().unwrap());
    tokio_tungstenite::connect_async(req).await.map(|(ws, _)| ws)
}

fn start_msg(number: &str) -> Message {
    Message::Text(json!({"v": 1, "start": number, "codec": "h264", "w": 320, "h": 240, "fps": 30, "camera": "1", "rotation": 0}).to_string().into())
}

/// Next close frame (or end) within `t`; returns the close code.
async fn closed(ws: &mut Ws, t: Duration) -> Option<u16> {
    let end = Instant::now() + t;
    while Instant::now() < end {
        match tokio::time::timeout(Duration::from_millis(200), ws.next()).await {
            Ok(Some(Ok(Message::Close(c)))) => return Some(c.map(|c| u16::from(c.code)).unwrap_or(1005)),
            Ok(Some(Ok(_))) => {}
            Ok(Some(Err(_))) | Ok(None) => return Some(0),
            Err(_) => {}
        }
    }
    None
}

// ---- protocol ----

#[test]
fn start_message_is_checked() {
    let ok = r#"{"v":1,"start":"abc","codec":"h264","w":1280,"h":720,"fps":30,"camera":"1","rotation":0}"#;
    let m = parse_start(ok).unwrap();
    assert_eq!((m.w, m.h, m.fps, m.start.as_str()), (1280, 720, 30, "abc"));
    assert!(parse_start(&ok.replace("\"v\":1", "\"v\":2")).is_err(), "version");
    assert!(parse_start(&ok.replace("h264", "vp8")).is_err(), "codec");
    assert!(parse_start(&ok.replace("\"abc\"", "\"\"")).is_err(), "no number");
    assert!(parse_start(&ok.replace("1280", "1920").replace("720", "1080")).is_err(), "too large");
    assert!(parse_start(&ok.replace("\"rotation\":0", "\"rotation\":45")).is_err(), "rotation");
    assert!(parse_start("not json").is_err());
    // portrait 720×1280 is fine
    assert!(parse_start(&ok.replace("1280", "X").replace("720", "1280").replace("X", "720")).is_ok());
}

#[test]
fn frames_are_parsed() {
    let b = encode_frame(true, 0x0102_0304_0506_0708, &[0, 0, 0, 1, 0x65]);
    assert_eq!(b[0], 1);
    let f = parse_frame(&b).unwrap();
    assert!(f.key);
    assert_eq!(f.time_us, 0x0102_0304_0506_0708);
    assert_eq!(f.data, &[0, 0, 0, 1, 0x65]);
    let b2 = encode_frame(false, 5, &[1]);
    assert!(!parse_frame(&b2).unwrap().key);
    assert!(parse_frame(&[1, 0, 0]).is_err(), "short");
    assert!(parse_frame(&encode_frame(true, 0, &vec![0u8; proto::MAX_FRAME + 1])).is_err(), "> 1 MB");
    assert!(parse_frame(&encode_frame(true, 0, &vec![0u8; proto::MAX_FRAME])).is_ok(), "exactly 1 MB");
}

#[test]
fn access_units_of_the_fixture() {
    let aus = split_access_units(FIXTURE);
    assert_eq!(aus.len(), 60);
    assert!(aus[0].0, "first is a key frame");
    assert_eq!(aus.iter().filter(|a| a.0).count(), 2, "key frame every 30");
    assert!(aus[30].0);
}

// ---- MPEG-TS ----

fn packets(b: &[u8]) -> Vec<&[u8]> {
    assert_eq!(b.len() % ts::PACKET, 0);
    b.chunks(ts::PACKET).collect()
}

fn pid(p: &[u8]) -> u16 {
    (((p[1] & 0x1f) as u16) << 8) | p[2] as u16
}

/// Section of a PSI packet (pointer field 0).
fn section(p: &[u8]) -> &[u8] {
    assert_eq!(p[4], 0, "pointer field");
    let len = (((p[6] & 0x0f) as usize) << 8) | p[7] as usize;
    &p[5..5 + 3 + len]
}

#[test]
fn ts_tables_and_packets() {
    let mut m = Muxer::new();
    let mut out = Vec::new();
    for (key, au) in split_access_units(FIXTURE).iter().take(35) {
        m.frame(*key, 1_000_000, au, &mut out);
    }
    let ps = packets(&out);
    assert!(ps.iter().all(|p| p[0] == 0x47), "sync bytes");
    // PAT first: program 1 → PMT PID
    assert_eq!(pid(ps[0]), 0);
    let pat = section(ps[0]);
    assert_eq!(pat[0], 0x00);
    assert_eq!(crc32_mpeg(pat), 0, "PAT CRC");
    assert_eq!(((pat[8] as u16) << 8) | pat[9] as u16, 1);
    assert_eq!((((pat[10] & 0x1f) as u16) << 8) | pat[11] as u16, ts::PID_PMT);
    // PMT: one H.264 stream on the video PID, PCR on it too
    assert_eq!(pid(ps[1]), ts::PID_PMT);
    let pmt = section(ps[1]);
    assert_eq!(pmt[0], 0x02);
    assert_eq!(crc32_mpeg(pmt), 0, "PMT CRC");
    assert_eq!((((pmt[8] & 0x1f) as u16) << 8) | pmt[9] as u16, ts::PID_VIDEO, "PCR PID");
    assert_eq!(pmt[12], ts::STREAM_TYPE_H264);
    assert_eq!((((pmt[13] & 0x1f) as u16) << 8) | pmt[14] as u16, ts::PID_VIDEO);
    // first video packet: payload start, adaptation field with PCR + random access, then the PES header
    let v = ps[2];
    assert_eq!(pid(v), ts::PID_VIDEO);
    assert_ne!(v[1] & 0x40, 0, "payload unit start");
    assert_eq!(v[3] & 0x30, 0x30, "adaptation + payload");
    assert_ne!(v[5] & 0x10, 0, "PCR");
    assert_ne!(v[5] & 0x40, 0, "random access");
    let pes = &v[5 + v[4] as usize..];
    assert_eq!(&pes[..4], &[0, 0, 1, 0xe0]);
    // continuity counters go 0..15 per PID
    let mut last: std::collections::HashMap<u16, u8> = Default::default();
    for p in &ps {
        let cc = p[3] & 0x0f;
        if let Some(l) = last.insert(pid(p), cc) {
            assert_eq!(cc, (l + 1) & 0x0f, "CC of PID {:#x}", pid(p));
        }
    }
    // tables repeat before the second key frame
    assert_eq!(ps.iter().filter(|p| pid(p) == 0).count(), 2);
}

#[test]
fn ts_stuffing_for_every_size() {
    // every payload length fills packets exactly (lone length byte, short and long stuffing)
    for n in 150..420 {
        let mut m = Muxer::new();
        let mut out = Vec::new();
        let au = vec![0x41u8; n];
        m.frame(false, 0, &au, &mut out);
        assert_eq!(out.len() % ts::PACKET, 0, "{n}");
    }
}

// ---- API shapes ----

#[tokio::test]
async fn without_module_everything_is_off() {
    let e = env("nomod", false);
    let (s, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["module"]["installed"], false);
    assert_eq!(v["mode"], "none");
    assert_eq!(v["state"], "off");
    let (_, l) = call(&e.st, "192.168.1.50", "GET", "/api/v1/layout", &[("authorization", &bearer(&e.t1))], None).await;
    assert_eq!(l["camera"], Value::Null);
    let (_, st) = call(&e.st, "192.168.1.50", "GET", "/api/v1/state?blocks=cpu", &[("authorization", &bearer(&e.t1))], None).await;
    assert!(st.get("camera").is_none());
    assert_eq!(ws_pre(&e.st, "192.168.1.50", Some(&e.t1)).await, StatusCode::FORBIDDEN);
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(json!({"op": "start", "phone": "p1"}))).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn reload_sees_a_just_installed_module() {
    // «Модули» installs the module and calls /admin/reload: the agent must not wait 10 s to notice it (1.3.1)
    let e = env("reloadmod", false);
    let installed = |v: &Value| v["module"]["installed"].as_bool();
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(installed(&v), Some(false));
    std::fs::write(e.dir.join("module").join("module.json"), r#"{"id":"camera","version":"1.3.1","minVen4Docking":"1.3.1","files":{}}"#).unwrap();
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(installed(&v), Some(false), "read at most every 10 s on its own");
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/reload", &[("x-admin-key", KEY)], None).await;
    assert_eq!(s, StatusCode::OK);
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(installed(&v), Some(true));
    assert_eq!(v["module"]["version"], "1.3.1");
    // and removal is noticed the same way
    std::fs::remove_file(e.dir.join("module").join("module.json")).unwrap();
    call(&e.st, "127.0.0.1", "POST", "/admin/reload", &[("x-admin-key", KEY)], None).await;
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(installed(&v), Some(false));
}

#[tokio::test]
async fn editor_request_goes_to_the_phone() {
    let e = env("ask", true);
    let (s, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["module"], json!({"installed": true, "version": "1.3.0"}));
    for k in ["mode", "vcamRegistered", "state", "phone", "w", "h", "fps", "kbps", "obsUrl", "error"] {
        assert!(v.get(k).is_some(), "admin camera .{k}");
    }
    let (_, l) = call(&e.st, "192.168.1.50", "GET", "/api/v1/layout", &[("authorization", &bearer(&e.t1))], None).await;
    assert_eq!(l["camera"], json!({"quality": "480p15", "camera": "back"}));
    let (_, l2) = call(&e.st, "192.168.1.50", "GET", "/api/v1/layout", &[("authorization", &bearer(&e.t2))], None).await;
    assert_eq!(l2["camera"], Value::Null, "p2 is not allowed");
    // not allowed phone cannot be asked
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(json!({"op": "start", "phone": "p2"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(json!({"op": "start", "phone": "p1"}))).await;
    assert_eq!((s, v), (StatusCode::OK, json!({"ok": true, "state": "asking"})));
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(json!({"op": "start", "phone": "p1"}))).await;
    assert_eq!(s, StatusCode::CONFLICT, "already asking");
    let (_, st) = call(&e.st, "192.168.1.50", "GET", "/api/v1/state?blocks=cpu", &[("authorization", &bearer(&e.t1))], None).await;
    assert_eq!(st["camera"]["state"], "asking");
    assert!(st["sig"]["camera"].is_string(), "the panel takes only keys listed in sig");
    let req = st["camera"]["request"].clone();
    assert_eq!(req["quality"], "480p15");
    assert_eq!(req["camera"], "back");
    let (_, st2) = call(&e.st, "192.168.1.50", "GET", "/api/v1/state?blocks=cpu", &[("authorization", &bearer(&e.t2))], None).await;
    assert!(st2.get("camera").is_none());
    // wrong request id, then the right one
    let (s, _) = call(&e.st, "192.168.1.50", "POST", "/api/v1/camera/start", &[("authorization", &bearer(&e.t1))], Some(json!({"request": "nope"}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = call(&e.st, "192.168.1.50", "POST", "/api/v1/camera/start", &[("authorization", &bearer(&e.t1))], Some(json!({"request": req["id"]}))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["start"].as_str().unwrap().len(), 32);
    assert_eq!((v["quality"].as_str(), v["camera"].as_str()), (Some("480p15"), Some("back")));
    // other phone cannot take it; p2 is not allowed at all
    let (s, _) = call(&e.st, "192.168.1.50", "POST", "/api/v1/camera/start", &[("authorization", &bearer(&e.t2))], Some(json!({}))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // the phone declines / switches off
    let (s, _) = call(&e.st, "192.168.1.50", "POST", "/api/v1/camera/stop", &[("authorization", &bearer(&e.t1))], None).await;
    assert_eq!(s, StatusCode::OK);
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["state"], "off");
}

#[tokio::test]
async fn ask_expires() {
    let e = env("expire", true);
    call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(json!({"op": "start", "phone": "p1"}))).await;
    if let Phase::Asking { until, .. } = &mut e.st.camera.inner.lock().unwrap().phase {
        *until = std::time::Instant::now() - Duration::from_secs(1);
    }
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["state"], "off");
    assert_eq!(v["error"], "Нет ответа на телефоне");
}

#[test]
fn config_camera_is_validated() {
    let ok = r#"{"version":1,"camera":{"phones":["p1"],"quality":"720p30","camera":"front"}}"#;
    assert!(Config::parse(ok).is_ok());
    assert!(Config::parse(&ok.replace("720p30", "1080p60")).is_err());
    assert!(Config::parse(&ok.replace("\"front\"", "\"a b\"")).is_err());
    let c = Config::parse(r#"{"version":1,"camera":{}}"#).unwrap();
    let cam = c.camera.unwrap();
    assert_eq!((cam.quality.as_str(), cam.camera.as_str()), ("720p30", "front"));
}

// ---- WebSocket access ----

// ---- the network (spec 1.3 §8, variant 1) ----

#[test]
fn network_verdicts() {
    let home = [TrustedNet { gateway_mac: MAC_A.into(), name: "Home-WiFi".into() }];
    // a private network: open at once, nothing to confirm
    assert_eq!(net::verdict(&net_info(Category::Private, "Дом", Some(MAC_B)), &[]), Verdict::Open);
    assert_eq!(net::verdict(&net_info(Category::Domain, "Офис", None), &[]), Verdict::Open);
    // a public network nobody confirmed: the editor asks
    assert_eq!(net::verdict(&net_info(Category::Public, "Home-WiFi", Some(MAC_A)), &[]), Verdict::Ask);
    // confirmed: open (the MAC in any case)
    assert_eq!(net::verdict(&net_info(Category::Public, "Home-WiFi", Some(&MAC_A.to_uppercase())), &home), Verdict::Open);
    // the same Wi-Fi name behind another router: asks again
    assert_eq!(net::verdict(&net_info(Category::Public, "Home-WiFi", Some(MAC_B)), &home), Verdict::Ask);
    // public without a gateway: nothing to remember, closed
    assert_eq!(net::verdict(&net_info(Category::Public, "Точка", None), &home), Verdict::Closed);
    assert_eq!(net::verdict(&net_info(Category::Unknown, "?", Some(MAC_A)), &home), Verdict::Open);
}

#[test]
fn mac_and_networks_file() {
    assert_eq!(net::parse_mac("A0-B1-C2-D3-E4-F5").as_deref(), Some(MAC_A));
    for bad in ["", "a0:b1:c2:d3:e4", "a0:b1:c2:d3:e4:f5:00", "zz:b1:c2:d3:e4:f5", "00:00:00:00:00:00", "ff:ff:ff:ff:ff:ff"] {
        assert_eq!(net::parse_mac(bad), None, "{bad}");
    }
    let dir = std::env::temp_dir().join(format!("v4d-nets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("networks.json");
    assert!(net::load(&f).is_empty(), "no file: no networks");
    let list = vec![TrustedNet { gateway_mac: MAC_A.into(), name: "Home-WiFi".into() }];
    net::save(&f, &list).unwrap();
    assert_eq!(net::load(&f), list);
    std::fs::write(&f, r#"{"networks":[{"gatewayMac":"A0:B1:C2:D3:E4:F5","name":"x"},{"gatewayMac":"nonsense"}]}"#).unwrap();
    assert_eq!(net::load(&f), vec![TrustedNet { gateway_mac: MAC_A.into(), name: "x".into() }], "bad entries dropped, MAC normalised");
    std::fs::write(&f, "not json").unwrap();
    assert!(net::load(&f).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

async fn phone_start_status(e: &Env) -> (StatusCode, Value) {
    call(&e.st, "192.168.1.50", "POST", "/api/v1/camera/start", &[("authorization", &bearer(&e.t1))], Some(json!({"request": null}))).await
}

async fn stop_camera(e: &Env) {
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(json!({"op": "stop"}))).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn public_network_needs_confirmation() {
    let e = env("net", true);
    let admin = |op: Value| call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(op));
    // private network: the phone starts at once
    assert_eq!(phone_start_status(&e).await.0, StatusCode::OK);
    stop_camera(&e).await;

    // public, not confirmed: phone start, WebSocket and the editor's «Включить» are refused
    e.st.camera.override_network(Some(net_info(Category::Public, "Home-WiFi", Some(MAC_A))));
    let (s, v) = phone_start_status(&e).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(v["error"], "network not confirmed");
    assert_eq!(v["network"], json!({"name": "Home-WiFi", "category": "public", "gatewayMac": MAC_A, "verdict": "ask"}));
    assert_eq!(ws_pre(&e.st, "192.168.1.50", Some(&e.t1)).await, StatusCode::FORBIDDEN);
    let (s, v) = admin(json!({"op": "start", "phone": "p1"})).await;
    assert_eq!((s, &v["error"]), (StatusCode::FORBIDDEN, &json!("network not confirmed")));
    // the editor sees the question
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["network"]["verdict"], "ask");
    assert_eq!(v["network"]["name"], "Home-WiFi");
    assert_eq!(v["trustedNetworks"], json!([]));
    // only the network shown can be remembered
    let (s, _) = admin(json!({"op": "trustNetwork", "gatewayMac": MAC_B})).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = admin(json!({"op": "trustNetwork", "gatewayMac": "nonsense"})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = admin(json!({"op": "trustNetwork", "gatewayMac": MAC_A.to_uppercase()})).await;
    assert_eq!((s, v), (StatusCode::OK, json!({"ok": true})));
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["network"]["verdict"], "open");
    assert_eq!(v["trustedNetworks"], json!([{"gatewayMac": MAC_A, "name": "Home-WiFi"}]));
    assert!(e.dir.join("networks.json").exists());

    // confirmed: open
    assert_eq!(phone_start_status(&e).await.0, StatusCode::OK);
    stop_camera(&e).await;

    // the same Wi-Fi name behind another router: refused again
    e.st.camera.override_network(Some(net_info(Category::Public, "Home-WiFi", Some(MAC_B))));
    let (s, v) = phone_start_status(&e).await;
    assert_eq!((s, &v["network"]["verdict"]), (StatusCode::FORBIDDEN, &json!("ask")));

    // the list survives a restart of the agent
    let again = ven4docking_agent::camera::Camera::new(e.dir.join("module"), e.dir.join("networks.json"));
    assert_eq!(again.trusted_networks(), vec![TrustedNet { gateway_mac: MAC_A.into(), name: "Home-WiFi".into() }]);

    // forgotten: the home network asks again
    let (s, v) = admin(json!({"op": "forgetNetwork", "gatewayMac": MAC_A})).await;
    assert_eq!((s, v), (StatusCode::OK, json!({"ok": true, "forgotten": true})));
    e.st.camera.override_network(Some(net_info(Category::Public, "Home-WiFi", Some(MAC_A))));
    assert_eq!(phone_start_status(&e).await.0, StatusCode::FORBIDDEN);

    // public without a gateway: closed, nothing to remember
    e.st.camera.override_network(Some(net_info(Category::Public, "Точка", None)));
    let (s, v) = phone_start_status(&e).await;
    assert_eq!((s, &v["network"]["verdict"]), (StatusCode::FORBIDDEN, &json!("closed")));
    // a phone without the pairing token never gets that far
    let (s, _) = call(&e.st, "192.168.1.50", "POST", "/api/v1/camera/start", &[("authorization", "Bearer nope")], Some(json!({}))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn ws_refuses_before_opening() {
    let e = env("wspre", true);
    assert_eq!(ws_pre(&e.st, "192.168.1.50", None).await, StatusCode::UNAUTHORIZED, "no token");
    assert_eq!(ws_pre(&e.st, "192.168.1.50", Some("bad-token")).await, StatusCode::UNAUTHORIZED, "foreign token");
    assert_eq!(ws_pre(&e.st, "192.168.1.50", Some(&e.t2)).await, StatusCode::FORBIDDEN, "phone without camera");
    assert_eq!(ws_pre(&e.st, "8.8.8.8", Some(&e.t1)).await, StatusCode::FORBIDDEN, "public network");
    assert_eq!(ws_pre(&e.st, "192.168.1.50", Some(&e.t1)).await, StatusCode::FORBIDDEN, "no start number");
    // expired start number
    start_number(&e).await;
    if let Phase::Starting { until, .. } = &mut e.st.camera.inner.lock().unwrap().phase {
        *until = std::time::Instant::now() - Duration::from_secs(1);
    }
    assert_eq!(ws_pre(&e.st, "192.168.1.50", Some(&e.t1)).await, StatusCode::FORBIDDEN, "expired number");
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["error"], "Телефон не подключился");
}

#[tokio::test]
async fn ws_wrong_number_is_closed() {
    let e = env("wsnum", true);
    let port = serve(e.st.clone()).await;
    start_number(&e).await;
    let mut ws = connect(port, &e.t1).await.unwrap();
    ws.send(start_msg("0000")).await.unwrap();
    assert_eq!(closed(&mut ws, Duration::from_secs(3)).await, Some(1008));
    // no start message at all: closed after 5 s
    let mut ws = connect(port, &e.t1).await.unwrap();
    assert_eq!(closed(&mut ws, Duration::from_secs(7)).await, Some(1008));
}

#[tokio::test]
async fn stream_on_second_camera_409_and_ts() {
    let e = env("wson", true);
    let port = serve(e.st.clone()).await;
    let number = start_number(&e).await;
    let mut ws = connect(port, &e.t1).await.unwrap();
    ws.send(start_msg(&number)).await.unwrap();
    let aus = split_access_units(FIXTURE);
    let mut i = 0usize;
    let mut send = |ws_frames: &mut Vec<Message>| {
        for _ in 0..10 {
            let (k, au) = &aus[i % aus.len()];
            ws_frames.push(Message::Binary(encode_frame(*k, (i as u64) * 33_333, au).into()));
            i += 1;
        }
    };
    let mut batch = Vec::new();
    send(&mut batch);
    for m in batch.drain(..) {
        ws.send(m).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["state"], "on", "{v}");
    assert_eq!(v["phone"], "p1");
    assert_eq!((v["w"].as_u64(), v["h"].as_u64()), (Some(320), Some(240)));
    let (_, st) = call(&e.st, "192.168.1.50", "GET", "/api/v1/state?blocks=cpu", &[("authorization", &bearer(&e.t1))], None).await;
    assert_eq!(st["camera"]["state"], "on");
    // a second camera: 409 before the connection opens
    assert_eq!(ws_pre(&e.st, "192.168.1.50", Some(&e.t1)).await, StatusCode::CONFLICT);
    match connect(port, &e.t1).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => assert_eq!(r.status(), StatusCode::CONFLICT),
        other => panic!("second camera: {:?}", other.map(|_| ())),
    }
    if v["mode"] == "obs" {
        let url = v["obsUrl"].as_str().unwrap().to_string();
        let path = url.split_once(&format!(":{}", e.st.port)).unwrap().1.to_string();
        // only from this PC
        let (s, _) = call(&e.st, "192.168.1.50", "GET", &path, &[], None).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let (s, _) = call(&e.st, "127.0.0.1", "GET", "/camera/0000.ts", &[], None).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "unknown number");
        // a local reader gets TS packets starting with PAT at the next key frame
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tcp.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes()).await.unwrap();
        for _ in 0..6 {
            send(&mut batch);
            for m in batch.drain(..) {
                ws.send(m).await.unwrap();
            }
        }
        let mut buf = vec![0u8; 64 * 1024];
        let mut got = Vec::new();
        let end = Instant::now() + Duration::from_secs(3);
        while got.len() < 4096 && Instant::now() < end {
            if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_millis(300), tcp.read(&mut buf)).await {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
        }
        let text = String::from_utf8_lossy(&got);
        assert!(text.starts_with("HTTP/1.1 200"), "{}", &text[..text.len().min(200)]);
        assert!(text.to_lowercase().contains("video/mp2t"));
        // chunked body: find the first sync byte followed by PAT (PID 0, payload start)
        assert!(got.windows(3).any(|w| w == [0x47, 0x40, 0x00]), "PAT packet in the stream");
    }
    // the editor stops it: the phone gets {"op":"stop"} and a close
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/camera", &[("x-admin-key", KEY)], Some(json!({"op": "stop"}))).await;
    assert_eq!(s, StatusCode::OK);
    let mut stop_seen = false;
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        match tokio::time::timeout(Duration::from_millis(200), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) if t.contains("\"stop\"") => stop_seen = true,
            Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => break,
            _ => {}
        }
    }
    assert!(stop_seen);
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["state"], "off");
    assert_eq!(v["obsUrl"], Value::Null);
}

#[tokio::test]
async fn frame_over_1mb_breaks() {
    let e = env("wsbig", true);
    let port = serve(e.st.clone()).await;
    let number = start_number(&e).await;
    let mut ws = connect(port, &e.t1).await.unwrap();
    ws.send(start_msg(&number)).await.unwrap();
    let aus = split_access_units(FIXTURE);
    ws.send(Message::Binary(encode_frame(true, 0, &aus[0].1).into())).await.unwrap();
    let _ = ws.send(Message::Binary(encode_frame(false, 1, &vec![0u8; proto::MAX_FRAME + 1]).into())).await;
    assert!(closed(&mut ws, Duration::from_secs(3)).await.is_some());
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["state"], "off");
    assert_eq!(v["error"], "Кадр больше 1 МБ");
}

#[tokio::test]
async fn silence_5s_breaks() {
    let e = env("wsquiet", true);
    let port = serve(e.st.clone()).await;
    let number = start_number(&e).await;
    let mut ws = connect(port, &e.t1).await.unwrap();
    ws.send(start_msg(&number)).await.unwrap();
    let t0 = Instant::now();
    let mut stop = None;
    while t0.elapsed() < Duration::from_secs(8) {
        match tokio::time::timeout(Duration::from_millis(200), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => stop = Some(t.to_string()),
            Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => break,
            _ => {}
        }
    }
    let el = t0.elapsed();
    assert!(el >= Duration::from_millis(4500) && el < Duration::from_secs(8), "{el:?}");
    assert_eq!(stop.as_deref(), Some(r#"{"op":"stop","reason":"silence"}"#));
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/camera", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["state"], "off");
}

// ---- decoder and shared memory ----

#[cfg(windows)]
#[test]
fn decoder_gives_nv12() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        ven4docking_agent::camera::mf::startup().unwrap();
    }
    let mut d = ven4docking_agent::camera::decode::Decoder::new().unwrap();
    let mut n = 0;
    let mut size = (0, 0);
    let mut mean_y = 0u64;
    for (i, (_, au)) in split_access_units(FIXTURE).iter().enumerate() {
        d.push(au, i as i64 * 333_333, &mut |pic: &[u8], w: usize, h: usize| {
            assert_eq!(pic.len(), w * h * 3 / 2);
            if n == 0 {
                mean_y = pic[..w * h].iter().map(|&y| y as u64).sum::<u64>() / (w * h) as u64;
            }
            n += 1;
            size = (w, h);
        })
        .unwrap();
    }
    assert!(n >= 55, "decoded {n} of 60");
    assert_eq!(size, (320, 240));
    assert!((40..220).contains(&mean_y), "a real picture, mean luma {mean_y}");
}

#[cfg(windows)]
fn decode_fixture(d: &mut ven4docking_agent::camera::decode::Decoder) -> Vec<Vec<u8>> {
    let mut pics = Vec::new();
    for (i, (_, au)) in split_access_units(FIXTURE).iter().enumerate() {
        d.push(au, i as i64 * 333_333, &mut |pic: &[u8], w: usize, h: usize| {
            assert_eq!((w, h), (320, 240));
            pics.push(pic.to_vec());
        })
        .unwrap();
    }
    pics
}

#[cfg(windows)]
#[test]
fn hardware_decoder_matches_software() {
    use ven4docking_agent::camera::decode::Decoder;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        ven4docking_agent::camera::mf::startup().unwrap();
    }
    let mut sw = Decoder::with(false).unwrap();
    assert!(!sw.hardware());
    // without a video card that decodes H.264 (CI, virtual machines) the agent decodes in software
    assert!(Decoder::new().is_ok());
    let Ok(mut hw) = Decoder::with(true) else {
        eprintln!("no H.264 video card here: hardware path not checked");
        return;
    };
    assert!(hw.hardware());
    let (a, b) = (decode_fixture(&mut sw), decode_fixture(&mut hw));
    // the hardware path hands pictures out one frame behind
    assert!(b.len() + 1 >= a.len() && b.len() >= 55, "software {} / hardware {}", a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        let diff = x.iter().zip(y).map(|(p, q)| (*p as i32 - *q as i32).unsigned_abs() as u64).sum::<u64>() / x.len() as u64;
        assert!(diff <= 2, "frame {i}: mean difference {diff}");
    }
}

#[test]
fn rotation_round_trip() {
    use ven4docking_agent::camera::shm::rotate_nv12;
    let (w, h) = (6usize, 4usize);
    let src: Vec<u8> = (0..(w * h * 3 / 2)).map(|i| i as u8).collect();
    let mut a = Vec::new();
    let mut b = Vec::new();
    assert_eq!(rotate_nv12(&src, w, h, 90, &mut a), (4, 6));
    assert_eq!(rotate_nv12(&a, 4, 6, 270, &mut b), (6, 4));
    assert_eq!(src, b);
    assert_eq!(rotate_nv12(&src, w, h, 180, &mut a), (6, 4));
    assert_eq!(a[0], src[w * h - 1]);
}

#[test]
fn shared_memory_contract_matches_vcam() {
    use ven4docking_agent::camera::shm;
    let frames = include_str!("../../vcam/src/frames.rs");
    let lib = include_str!("../../vcam/src/lib.rs");
    for (name, v) in [("MAP_NAME", shm::MAP_NAME), ("FRAME_EVENT", shm::FRAME_EVENT), ("PULL_EVENT", shm::PULL_EVENT)] {
        assert!(frames.contains(&format!("pub const {name}: &str = \"{v}\";")), "{name}");
    }
    assert!(frames.contains("pub const MAGIC: u32 = 0x4344_3456;") && shm::MAGIC == 0x4344_3456);
    assert!(frames.contains(&format!("pub const VERSION: u32 = {};", shm::VERSION)));
    assert!(frames.contains("pub const MAX_PIXELS: usize = 1280 * 720;") && shm::MAX_PIXELS == 1280 * 720);
    assert!(frames.contains(&format!("pub const HEADER: usize = {};", shm::HEADER)));
    assert!(frames.contains(&format!("pub const SLOT_HEADER: usize = {};", shm::SLOT_HEADER)));
    assert!(frames.contains(&format!("pub const SLOTS: usize = {};", shm::SLOTS)));
    let clsid = ven4docking_agent::camera::VCAM_CLSID.to_lowercase().replace('-', "");
    let want = format!("0x{}_{}_{}_{}_{}", &clsid[..8], &clsid[8..12], &clsid[12..16], &clsid[16..20], &clsid[20..]);
    assert!(lib.contains(&want), "CLSID {want} in vcam/src/lib.rs");
    // DACL: the user writes, LocalService only reads / waits / signals
    let [m, f, p] = shm::sddl("S-1-5-21-1-2-3-1001");
    assert_eq!(m, "D:P(A;;GA;;;S-1-5-21-1-2-3-1001)(A;;GR;;;LS)");
    assert_eq!(f, "D:P(A;;GA;;;S-1-5-21-1-2-3-1001)(A;;0x100000;;;LS)");
    assert_eq!(p, "D:P(A;;GA;;;S-1-5-21-1-2-3-1001)(A;;0x100002;;;LS)");
}

#[test]
fn install_dir_is_locked_down() {
    use ven4docking_agent::camera::install::DIR_SDDL;
    assert!(DIR_SDDL.starts_with("O:BAD:PAI"), "owner Administrators, protected DACL");
    assert!(!DIR_SDDL.contains(";;;WD)") && !DIR_SDDL.contains(";;;AU)"), "no Everyone / Authenticated Users");
    assert!(DIR_SDDL.contains("(A;OICI;0x1200a9;;;BU)") && DIR_SDDL.contains("(A;OICI;0x1200a9;;;LS)"), "users and LocalService read only");
}

#[test]
fn media_foundation_is_loaded_at_run_time() {
    // a static import of mfplat / mfsensorgroup would keep the agent from starting on Windows 10 and N editions
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if p.file_name().is_some_and(|n| n == "mf.rs") || p.extension().is_none_or(|x| x != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            for f in ["MFStartup(", "MFShutdown(", "MFCreateSample(", "MFCreateMemoryBuffer(", "MFCreateMediaType(", "MFCreateVirtualCamera(", "MFCreateDXGIDeviceManager("] {
                assert!(!text.contains(f), "{} calls {f} directly", p.display());
            }
        }
    }
}