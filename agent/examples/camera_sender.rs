//! Test tool: plays a recorded H.264 Annex-B file to the agent like the phone camera module does.
//!   camera_sender <host:port> <phone token> <file.h264> [seconds] [request-id]
//! Gets a one-time number (POST /api/v1/camera/start), opens WS /api/v1/camera, sends the start message and
//! frames at 30 fps in a loop. Prints the agent's commands ({"op":"key"}, {"op":"stop"}).

use futures_util::{SinkExt, StreamExt};
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use ven4docking_agent::camera::proto::{encode_frame, split_access_units};

fn post(host: &str, path: &str, token: &str, body: &str) -> Result<String, String> {
    let mut s = std::net::TcpStream::connect(host).map_err(|e| e.to_string())?;
    let req = format!(
        "POST {path} HTTP/1.0\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut out = String::new();
    s.read_to_string(&mut out).map_err(|e| e.to_string())?;
    Ok(out.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or(out))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: camera_sender <host:port> <token> <file.h264> [seconds] [request-id]");
        std::process::exit(2);
    }
    let (host, token) = (a[1].clone(), a[2].clone());
    let data = std::fs::read(&a[3]).expect("h264 file");
    let secs: u64 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(30);
    let req = a.get(5).map(|r| format!("\"{r}\"")).unwrap_or_else(|| "null".into());
    let aus = split_access_units(&data);
    println!("{} access units", aus.len());
    let r = post(&host, "/api/v1/camera/start", &token, &format!("{{\"request\":{req}}}")).expect("start");
    println!("start: {r}");
    let v: serde_json::Value = serde_json::from_str(&r).expect("json");
    let number = v["start"].as_str().expect("start number").to_string();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async move {
        let mut rq = format!("ws://{host}/api/v1/camera").into_client_request().unwrap();
        rq.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
        let (mut ws, _) = tokio_tungstenite::connect_async(rq).await.expect("connect");
        let start = serde_json::json!({"v": 1, "start": number, "codec": "h264", "w": 1280, "h": 720, "fps": 30, "camera": "1", "rotation": 0});
        ws.send(Message::Text(start.to_string().into())).await.unwrap();
        let t0 = Instant::now();
        let mut i = 0usize;
        let mut tick = tokio::time::interval(Duration::from_micros(33_333));
        while t0.elapsed() < Duration::from_secs(secs) {
            tokio::select! {
                _ = tick.tick() => {
                    let (k, au) = &aus[i % aus.len()];
                    if ws.send(Message::Binary(encode_frame(*k, t0.elapsed().as_micros() as u64, au).into())).await.is_err() {
                        println!("send failed");
                        break;
                    }
                    i += 1;
                }
                m = ws.next() => match m {
                    Some(Ok(Message::Text(t))) => println!("agent: {t}"),
                    Some(Ok(Message::Close(c))) => { println!("closed: {c:?}"); break; }
                    Some(Err(e)) => { println!("error: {e}"); break; }
                    None => break,
                    _ => {}
                }
            }
        }
        println!("sent {i} frames in {:.1} s", t0.elapsed().as_secs_f32());
        let _ = ws.close(None).await;
    });
}
