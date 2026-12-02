//! 1.2 over HTTP: only changed keys, what a layout allows, alerts, cover, call audio, editor methods.

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use tower::ServiceExt;
use ven4docking_agent::actions::RecordActions;
use ven4docking_agent::alerts::Inputs;
use ven4docking_agent::config::{new_token, Config, Paths};
use ven4docking_agent::layout::Layout;
use ven4docking_agent::metrics::cover::Cover;
use ven4docking_agent::settings::AlertsCfg;
use ven4docking_agent::state::AppState;

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct Env {
    st: Arc<AppState>,
    token: String,
    dir: std::path::PathBuf,
    log: Arc<RecordActions>,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env(name: &str, blocks: Value) -> Env {
    let dir = std::env::temp_dir().join(format!("v4d-http12-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("status.d")).unwrap();
    let (token, hash) = new_token();
    let cfg: Config = serde_json::from_value(json!({
        "version": 1, "port": 18765, "language": "en",
        "phones": [{"id": "p1", "tokenHash": hash, "theme": "neon", "accentFromCover": true, "saver": {"afterMin": 5}}]
    }))
    .unwrap();
    let log = Arc::new(RecordActions::default());
    let st = Arc::new(AppState::new(Paths::from_home(dir.clone()), cfg, KEY.into(), Box::new(log.clone())));
    let l: Layout = serde_json::from_value(json!({"grid": {"cols": 8, "rows": 4}, "screens": [{"id": "s1", "blocks": blocks}]})).unwrap();
    st.layouts.write().unwrap().insert("p1".into(), l);
    Env { st, token, dir, log }
}

fn block(kind: &str, opts: Value) -> Value {
    json!({"id": kind, "type": kind, "x": 0, "y": 0, "w": 1, "h": 1, "opts": opts})
}

impl Env {
    async fn raw(&self, method: &str, uri: &str, body: Option<Value>, admin: bool) -> (StatusCode, Vec<u8>) {
        let addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        let app = ven4docking_agent::http::router(self.st.clone()).layer(MockConnectInfo(addr));
        let req = Request::builder().method(method).uri(uri);
        let req = if admin { req.header("x-admin-key", KEY) } else { req.header("authorization", format!("Bearer {}", self.token)) };
        let resp = app.oneshot(req.body(body.map(|b| Body::from(b.to_string())).unwrap_or_else(Body::empty)).unwrap()).await.unwrap();
        (resp.status(), resp.into_body().collect().await.unwrap().to_bytes().to_vec())
    }
    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (s, b) = self.raw(method, uri, body, false).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }
    async fn admin(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (s, b) = self.raw(method, uri, body, true).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }
}

#[tokio::test]
async fn only_changed_keys_are_sent() {
    let e = env("have", json!([block("cpu", json!({})), block("ram", json!({}))]));
    e.st.set_block("cpu", json!({"load": 1.0}), None);
    e.st.set_block("ram", json!({"pct": 50.0}), None);
    let (_, full) = e.call("GET", "/api/v1/state?blocks=cpu,ram", None).await;
    assert_eq!((full["cpu"]["load"].as_f64(), full["ram"]["pct"].as_f64()), (Some(1.0), Some(50.0)));
    let (sc, sr) = (full["sig"]["cpu"].as_str().unwrap().to_string(), full["sig"]["ram"].as_str().unwrap().to_string());
    assert_eq!(sc.len(), 8);
    assert!(full["ages"]["cpu"].as_f64().unwrap() < 5.0);

    e.st.set_block("ram", json!({"pct": 51.0}), None);
    let (_, part) = e.call("GET", &format!("/api/v1/state?blocks=cpu,ram&have=cpu:{sc},ram:{sr}"), None).await;
    assert!(part.get("cpu").is_none(), "not changed: {part}");
    assert_eq!(part["ram"]["pct"], 51.0);
    assert_eq!(part["sig"]["cpu"], json!(sc));
    assert!(part["ages"]["cpu"].is_number() && part["errors"].is_object() && part["time"].is_number());
    // garbage in `have` is harmless
    let (s, v) = e.call("GET", "/api/v1/state?blocks=cpu&have=cpu,:,x:y,cpu:zz", None).await;
    assert_eq!((s, v["cpu"]["load"].as_f64()), (StatusCode::OK, Some(1.0)));
}

#[tokio::test]
async fn keys_follow_the_layout() {
    let e = env("gate", json!([block("clock", json!({})), block("ram", json!({"top": false}))]));
    for k in ["status", "ramTop", "system", "call", "game", "calendar", "github", "youtube", "qr"] {
        e.st.set_block(k, json!([1]), None);
        let (_, v) = e.call("GET", &format!("/api/v1/state?blocks={k}"), None).await;
        assert!(v.get(k).is_none() && v["sig"].as_object().unwrap().is_empty(), "{k}: {v}");
    }
    let e = env("gate2", json!([block("github", json!({"repos": ["a/b", "bad"]})), block("ram", json!({"top": true}))]));
    e.st.set_block("github", json!([{"repo": "a/b"}, {"repo": "other/one"}]), None);
    e.st.set_block("ramTop", json!([]), None);
    let (_, v) = e.call("GET", "/api/v1/state?blocks=github,ramTop", None).await;
    assert_eq!(v["github"], json!([{"repo": "a/b"}]), "only this phone's repositories");
    assert!(v["ramTop"].is_array());
}

#[tokio::test]
async fn layout_carries_the_phone_settings() {
    let e = env("layout", json!([]));
    let (_, v) = e.call("GET", "/api/v1/layout", None).await;
    assert_eq!((v["theme"].as_str(), v["language"].as_str(), v["saver"]["afterMin"].as_u64()), (Some("neon"), Some("en"), Some(5)));
    assert_eq!(v["accentFromCover"], true);
    assert_eq!(v["alerts"], json!({"enabled": true, "flash": true, "sound": false}));
    assert!(v["guestHide"].as_array().unwrap().contains(&json!("notify")));
    assert!(v.get("calendar").is_none());
}

#[tokio::test]
async fn alert_is_acknowledged_once_raised() {
    let e = env("ack", json!([]));
    let i = Inputs { disks: vec![("C:".into(), 99.0)], ..Default::default() };
    let items = e.st.alerts.lock().unwrap().eval(&AlertsCfg::default(), &i, 1.0);
    e.st.set_block("alerts", json!({"items": items, "quiet": false}), None);
    assert_eq!(e.call("POST", "/api/v1/alert", Some(json!({"op": "ack", "id": "disk:D:"}))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(e.call("POST", "/api/v1/alert", Some(json!({"op": "run", "id": "disk:C:"}))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(e.call("POST", "/api/v1/alert", Some(json!({"op": "ack", "id": "disk:C:"}))).await.0, StatusCode::OK);
    let (_, v) = e.call("GET", "/api/v1/state?blocks=alerts", None).await;
    assert_eq!(v["alerts"]["items"][0]["acked"], true);
    assert_eq!(e.admin("GET", "/admin/alerts", None).await.1["items"][0]["id"], "disk:C:");
}

#[tokio::test]
async fn cover_needs_a_media_block_and_the_current_key() {
    let c = Cover { k: "0a0b0c0d".into(), jpeg: vec![1, 2, 3], blur: vec![9], accent: "#112233".into() };
    let e = env("cover", json!([block("media", json!({}))]));
    assert_eq!(e.raw("GET", "/api/v1/cover?k=0a0b0c0d", None, false).await.0, StatusCode::NOT_FOUND);
    *e.st.cover.lock().unwrap() = Some(Arc::new(c.clone()));
    assert_eq!(e.raw("GET", "/api/v1/cover?k=0a0b0c0d", None, false).await, (StatusCode::OK, vec![1, 2, 3]));
    assert_eq!(e.raw("GET", "/api/v1/cover?k=0a0b0c0d&blur=1", None, false).await.1, vec![9]);
    assert_eq!(e.raw("GET", "/api/v1/cover?k=ffffffff", None, false).await.0, StatusCode::NOT_FOUND);
    assert_eq!(e.raw("GET", "/api/v1/cover?k=0a0b0c0d", None, true).await.0, StatusCode::UNAUTHORIZED, "the admin key is not a phone token");
    let e = env("cover2", json!([block("clock", json!({}))]));
    *e.st.cover.lock().unwrap() = Some(Arc::new(c));
    assert_eq!(e.raw("GET", "/api/v1/cover?k=0a0b0c0d", None, false).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn call_block_allows_only_mic_and_output() {
    let e = env("call", json!([block("call", json!({}))]));
    assert_eq!(e.call("POST", "/api/v1/audio", Some(json!({"op": "mic", "muted": true}))).await.0, StatusCode::OK);
    assert_eq!(e.call("POST", "/api/v1/audio", Some(json!({"op": "output", "id": "x"}))).await.0, StatusCode::OK);
    assert_eq!(e.call("POST", "/api/v1/audio", Some(json!({"op": "volume", "pid": 1, "value": 1.0}))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(e.log.log.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn link_from_the_editor() {
    let e = env("qr", json!([block("qr", json!({}))]));
    for bad in ["javascript:alert(1)", "ftp://x", "file:///c:/", "https://x\ny"] {
        assert_eq!(e.admin("POST", "/admin/qr", Some(json!({"text": bad}))).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_eq!(e.admin("POST", "/admin/qr", Some(json!({"text": format!("https://{}", "x".repeat(600))}))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(e.admin("POST", "/admin/qr", Some(json!({"text": "https://example.com/a"}))).await.0, StatusCode::OK);
    assert_eq!(e.call("GET", "/api/v1/state?blocks=qr", None).await.1["qr"]["text"], "https://example.com/a");
    e.st.qr.lock().unwrap().as_mut().unwrap().1 -= 1801.0;
    assert_eq!(e.call("GET", "/api/v1/state?blocks=qr", None).await.1["qr"], Value::Null);
    // a phone cannot send links
    assert_eq!(e.call("POST", "/admin/qr", Some(json!({"text": "https://example.com"}))).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn editor_sees_status_files_and_calendar_errors() {
    let e = env("statusd", json!([]));
    std::fs::write(e.dir.join("status.d").join("ok.json"), r#"{"id":"a","state":"ok"}"#).unwrap();
    std::fs::write(e.dir.join("status.d").join("bad.json"), "{").unwrap();
    let (_, v) = e.admin("GET", "/admin/status-d", None).await;
    assert_eq!((v["items"][0]["id"].as_str(), v["errors"][0]["file"].as_str()), (Some("a"), Some("bad.json")));
    let (_, v) = e.admin("POST", "/admin/calendar/test", Some(json!({"urlDpapi": "!!!"}))).await;
    assert_eq!(v["ok"], false);
    #[cfg(windows)]
    {
        use base64::Engine;
        let enc = |s: &str| base64::engine::general_purpose::STANDARD.encode(ven4docking_agent::platform::dpapi_protect(s.as_bytes()).unwrap());
        let (_, v) = e.admin("POST", "/admin/calendar/test", Some(json!({"urlDpapi": enc("http://secret.example/x.ics")}))).await;
        assert_eq!(v["error"], "нужна ссылка https://");
        assert!(!v.to_string().contains("secret"));
    }
}

/// A bad file in status.d → the sampler raises the alert → /api/v1/state gives it to the panel. The answer is the
/// fixture of the panel test (panel/test/fixtures/state-alert.json): both sides check the same contract.
/// `V4D_WRITE_FIXTURE=1 cargo test` writes the fixture again.
#[tokio::test]
async fn alert_from_a_status_file_reaches_the_panel() {
    let e = env("drill", json!([block("alerts", json!({}))]));
    let file = json!({"id": "drill", "title": "Учебная тревога", "state": "bad", "value": "ТЕСТ", "text": "проверка", "ttl": 900});
    std::fs::write(e.dir.join("status.d").join("drill.json"), file.to_string()).unwrap();
    ven4docking_agent::poll::sample_once(&e.st, "p1", &["alerts"]);
    let (s, v) = e.call("GET", "/api/v1/state?blocks=alerts", None).await;
    assert_eq!(s, StatusCode::OK);
    let a = &v["alerts"];
    assert_eq!(a["quiet"], false);
    let it = &a["items"][0];
    assert_eq!((it["id"].as_str(), it["kind"].as_str(), it["level"].as_str(), it["acked"].as_bool()), (Some("status:drill"), Some("status"), Some("bad"), Some(false)));
    assert_eq!((it["name"].as_str(), it["text"].as_str()), (Some("Учебная тревога"), Some("проверка")));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../panel/test/fixtures/state-alert.json");
    if std::env::var("V4D_WRITE_FIXTURE").is_ok_and(|x| x == "1") {
        std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
    }
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let keys = |x: &Value| x.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(keys(&fixture), keys(&v), "keys of the answer");
    assert_eq!(keys(&fixture["alerts"]["items"][0]), keys(it), "keys of an alert");
    for k in ["id", "kind", "level", "name", "text", "acked", "target"] {
        assert_eq!(fixture["alerts"]["items"][0][k], it[k], "{k}");
    }
    // «Понял» from the panel, as the bar sends it
    assert_eq!(e.call("POST", "/api/v1/alert", Some(json!({"op": "ack", "id": "status:drill"}))).await.0, StatusCode::OK);
    assert_eq!(e.call("GET", "/api/v1/state?blocks=alerts", None).await.1["alerts"]["items"][0]["acked"], true);
}

#[tokio::test]
async fn panel_errors_go_to_the_journal_only() {
    let e = env("perr", json!([]));
    let (s, _) = e.call("POST", "/api/v1/phone", Some(json!({"panelError": "alerts: TypeError x\u{0007}", "model": "X"}))).await;
    assert_eq!(s, StatusCode::OK);
    let info = e.st.phones.lock().unwrap().get("p1").unwrap().info.clone();
    assert!(info.get("panelError").is_none() && info["model"] == "X");
}
