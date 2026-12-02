//! Phone → agent stream protocol (spec §4): first a text message, then binary frames.
//!
//! Start: `{"v":1,"start":"<number>","codec":"h264","w":1280,"h":720,"fps":30,"camera":"1","rotation":0}`.
//! Frame: 1 byte flags (bit 0 — key frame), 8 bytes frame time (µs, big-endian), H.264 Annex-B.
//! Agent → phone (text): `{"op":"key"}`, `{"op":"stop","reason":"…"}`, `{"op":"rate","kbps":N}`.

use serde::Deserialize;
use std::time::Duration;

/// A frame larger than this breaks the connection.
pub const MAX_FRAME: usize = 1024 * 1024;
pub const FRAME_HEADER: usize = 9;
/// No frames for this long — the agent closes the connection.
pub const SILENCE: Duration = Duration::from_secs(5);
/// The first (start) message must come this soon after the connection opens.
pub const START_WAIT: Duration = Duration::from_secs(5);
/// Life of a one-time start number.
pub const START_TTL: Duration = Duration::from_secs(30);
/// The phone asks the person for 15 s; a few more seconds for the panel to see the request.
pub const ASK_TTL: Duration = Duration::from_secs(20);
/// Nobody on the PC takes frames for this long — the camera is switched off.
pub const IDLE: Duration = Duration::from_secs(60);
/// The camera is never on longer than this.
pub const MAX_ON: Duration = Duration::from_secs(4 * 3600);
/// Largest picture accepted (either orientation).
pub const MAX_PIXELS: u32 = 1280 * 720;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct StartMsg {
    pub v: u32,
    pub start: String,
    pub codec: String,
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    #[serde(default)]
    pub camera: String,
    #[serde(default)]
    pub rotation: i32,
}

/// Parses and checks the start message (the number is checked by the caller).
pub fn parse_start(text: &str) -> Result<StartMsg, &'static str> {
    let m: StartMsg = serde_json::from_str(text).map_err(|_| "bad start message")?;
    if m.v != 1 {
        return Err("unsupported protocol version");
    }
    if m.codec != "h264" {
        return Err("unsupported codec");
    }
    if m.start.is_empty() {
        return Err("no start number");
    }
    if m.w == 0 || m.h == 0 || m.w % 2 == 1 || m.h % 2 == 1 || m.w.saturating_mul(m.h) > MAX_PIXELS {
        return Err("bad picture size");
    }
    if m.fps == 0 || m.fps > 60 {
        return Err("bad frame rate");
    }
    if ![0, 90, 180, 270].contains(&m.rotation) {
        return Err("bad rotation");
    }
    Ok(m)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame<'a> {
    pub key: bool,
    pub time_us: u64,
    pub data: &'a [u8],
}

pub fn parse_frame(b: &[u8]) -> Result<Frame<'_>, &'static str> {
    if b.len() <= FRAME_HEADER {
        return Err("short frame");
    }
    if b.len() - FRAME_HEADER > MAX_FRAME {
        return Err("frame larger than 1 MB");
    }
    let mut t = [0u8; 8];
    t.copy_from_slice(&b[1..9]);
    Ok(Frame { key: b[0] & 1 == 1, time_us: u64::from_be_bytes(t), data: &b[FRAME_HEADER..] })
}

/// Builds a binary frame (tests and the test sender).
pub fn encode_frame(key: bool, time_us: u64, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(FRAME_HEADER + data.len());
    v.push(key as u8);
    v.extend_from_slice(&time_us.to_be_bytes());
    v.extend_from_slice(data);
    v
}

pub fn op_key() -> String {
    r#"{"op":"key"}"#.into()
}

pub fn op_stop(reason: &str) -> String {
    serde_json::json!({"op": "stop", "reason": reason}).to_string()
}

pub fn op_rate(kbps: u32) -> String {
    serde_json::json!({"op": "rate", "kbps": kbps}).to_string()
}

/// NAL units of an Annex-B buffer (without start codes).
pub fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut start: Option<usize> = None;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            if let Some(s) = start {
                let mut e = i;
                while e > s && data[e - 1] == 0 {
                    e -= 1;
                }
                out.push(&data[s..e]);
            }
            i += 3;
            start = Some(i);
        } else {
            i += 1;
        }
    }
    if let Some(s) = start {
        if s < data.len() {
            out.push(&data[s..]);
        }
    }
    out
}

/// Splits an Annex-B elementary stream into access units at AUD / first-slice boundaries
/// (test sender; the phone sends one access unit per message).
pub fn split_access_units(data: &[u8]) -> Vec<(bool, Vec<u8>)> {
    let mut aus: Vec<(bool, Vec<u8>)> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut cur_key = false;
    let mut has_slice = false;
    for nal in nal_units(data) {
        if nal.is_empty() {
            continue;
        }
        let t = nal[0] & 0x1f;
        // first_mb_in_slice == 0 <=> the first bit after the header is 1 (ue(v) of 0)
        let first_slice = (t == 1 || t == 5) && nal.len() > 1 && nal[1] & 0x80 != 0;
        let boundary = t == 9 || ((t == 7 || t == 8 || t == 6) && has_slice) || (first_slice && has_slice);
        if boundary && !cur.is_empty() {
            aus.push((cur_key, std::mem::take(&mut cur)));
            cur_key = false;
            has_slice = false;
        }
        if t == 5 {
            cur_key = true;
        }
        if t == 1 || t == 5 {
            has_slice = true;
        }
        cur.extend_from_slice(&[0, 0, 0, 1]);
        cur.extend_from_slice(nal);
    }
    if !cur.is_empty() {
        aus.push((cur_key, cur));
    }
    aus
}
