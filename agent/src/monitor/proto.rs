//! Messages of the two channels between the agent and the phone's monitor screen (spec 1.4 §6.3).
//!
//! Video, PC → phone: 1 byte type, 4 bytes length (big-endian), data. Type 1 — JSON header, type 2 — 8 bytes
//! capture time (µs, big-endian) + H.264 Annex-B of one frame, type 3 — JSON `{"locked":bool}`.
//! Control, both ways: ASCII lines ending with `\n`.

/// Ports the monitor screen listens on (127.0.0.1 of the phone, reached through `adb forward`).
pub const VIDEO_PORT: u16 = 27183;
pub const CONTROL_PORT: u16 = 27184;

pub const T_HEADER: u8 = 1;
pub const T_FRAME: u8 = 2;
pub const T_STATE: u8 = 3;

/// A frame larger than this breaks the channel (the phone does the same).
pub const MAX_FRAME: usize = 2 * 1024 * 1024;

/// One message of the video channel.
pub fn message(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + data.len());
    out.push(kind);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// Type 1: `{"v":1,"codec":"h264","w":W,"h":H}`.
pub fn header(w: u32, h: u32) -> Vec<u8> {
    message(T_HEADER, serde_json::json!({"v": 1, "codec": "h264", "w": w, "h": h}).to_string().as_bytes())
}

/// PC → phone after `hello`: show the debug line (`config.monitor.debugOverlay`).
pub fn debug_line(on: bool) -> String {
    format!("debug {}\n", if on { 1 } else { 0 })
}

/// Type 2: capture time + one access unit; `None` when the frame is over 2 MB.
pub fn frame(time_us: u64, annexb: &[u8]) -> Option<Vec<u8>> {
    if annexb.len() + 8 > MAX_FRAME {
        return None;
    }
    let mut out = Vec::with_capacity(13 + annexb.len());
    out.push(T_FRAME);
    out.extend_from_slice(&((annexb.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(&time_us.to_be_bytes());
    out.extend_from_slice(annexb);
    Some(out)
}

/// Type 3: Windows is locked (capture stops, the phone shows «ПК заблокирован»).
pub fn locked(locked: bool) -> Vec<u8> {
    message(T_STATE, serde_json::json!({"locked": locked}).to_string().as_bytes())
}

/// Reads one video message back (tests and tools): `(type, data, bytes used)`.
pub fn parse_message(b: &[u8]) -> Option<(u8, &[u8], usize)> {
    if b.len() < 5 {
        return None;
    }
    let len = u32::from_be_bytes([b[1], b[2], b[3], b[4]]) as usize;
    if len > MAX_FRAME || b.len() < 5 + len {
        return None;
    }
    Some((b[0], &b[5..5 + len], 5 + len))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchKind {
    Down,
    Move,
    Up,
}

/// A line of the control channel from the phone.
#[derive(Debug, Clone, PartialEq)]
pub enum PhoneMsg {
    /// size of the picture area in landscape (without the camera cut-out and system bars), dpi
    Hello { w: u32, h: u32, dpi: u32 },
    /// x, y — shares 0..1 of the picture area; `ms` — the phone's clock
    Touch { kind: TouchKind, id: u32, x: f64, y: f64, ms: u64 },
    /// a key frame, please (the decoder was made anew)
    Key,
    /// «← Панель»
    Exit,
}

/// Largest side of the picture area a `hello` may report.
pub const MAX_SIDE: u32 = 4096;

/// Parses one line (without `\n`); unknown or broken lines → `None` (ignored).
pub fn parse_line(line: &str) -> Option<PhoneMsg> {
    let mut p = line.split_ascii_whitespace();
    let cmd = p.next()?;
    match cmd {
        "hello" => {
            let w = p.next()?.parse().ok()?;
            let h = p.next()?.parse().ok()?;
            let dpi = p.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            // the size becomes a mode in the driver's settings file and the textures of capture and encoder: no phone
            // screen is bigger than 4096 (also the usual limit of hardware H.264 encoders), a larger one is a broken
            // or foreign line
            (w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE).then_some(PhoneMsg::Hello { w, h, dpi })
        }
        "d" | "m" | "u" => {
            let kind = match cmd {
                "d" => TouchKind::Down,
                "m" => TouchKind::Move,
                _ => TouchKind::Up,
            };
            let id: u32 = p.next()?.parse().ok()?;
            let x: f64 = p.next()?.parse().ok()?;
            let y: f64 = p.next()?.parse().ok()?;
            let ms = p.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            (x.is_finite() && y.is_finite() && id < 64).then_some(PhoneMsg::Touch { kind, id, x, y, ms })
        }
        "key" => Some(PhoneMsg::Key),
        "exit" => Some(PhoneMsg::Exit),
        _ => None,
    }
}

/// PC → phone: the mode is being turned off.
pub fn bye(reason: &str) -> String {
    let r: String = reason.chars().filter(|c| c.is_ascii_graphic()).collect();
    format!("bye {}\n", if r.is_empty() { "stop" } else { &r })
}

/// Splits complete lines off a receive buffer; the rest (a partial line) stays. Lines over 512 bytes are dropped.
pub fn take_lines(buf: &mut Vec<u8>) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(i) = buf.iter().position(|&b| b == b'\n') {
        let line: Vec<u8> = buf.drain(..=i).collect();
        if line.len() <= 512 {
            out.push(String::from_utf8_lossy(&line[..line.len() - 1]).trim().to_string());
        }
    }
    if buf.len() > 4096 {
        buf.clear();
    }
    out
}

/// Monitor resolution for a picture area: width down to a multiple of 8, height to a multiple of 2 (spec §4.2).
pub fn monitor_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = if w >= h { (w, h) } else { (h, w) };
    (w / 8 * 8, h / 2 * 2)
}
