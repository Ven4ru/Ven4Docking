//! adb: which phones are on a USB cable (spec 1.4 §5, §6.1).
//!
//! `track-devices` of the adb server (127.0.0.1:5037, started with `adb start-server` when it is not running):
//! the server sends the full device list on every change, so the agent holds one idle socket and wakes only when a
//! cable is plugged or pulled. A new device in state `device` gets a one-time code by `am broadcast`; the launcher
//! returns it with its token (`POST /api/v1/monitor/probe`), which ties the serial to the paired phone until the
//! cable goes. adb.exe comes from the editor (`%LOCALAPPDATA%\Ven4Docking\platform-tools`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const LAUNCHER_PACKAGE: &str = "ru.ven4tools.docking";
/// How long a one-time code lives.
pub const PROBE_LIFE: Duration = Duration::from_secs(10);
/// A device nobody answered for is asked again after this pause (the launcher may have been asleep).
pub const PROBE_RETRY: Duration = Duration::from_secs(60);

/// `%LOCALAPPDATA%\Ven4Docking\platform-tools\adb.exe` (`VEN4DOCKING_ADB` for development and the test bench).
pub fn adb_path() -> PathBuf {
    if let Some(p) = std::env::var_os("VEN4DOCKING_ADB") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Ven4Docking").join("platform-tools").join("adb.exe")
}

/// One entry of the device list: serial and state (`device`, `unauthorized`, `offline`, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dev {
    pub serial: String,
    pub state: String,
}

/// Reads `track-devices` messages (4 hex digits of length, then `serial\tstate\n` lines) from a growing buffer;
/// returns every complete list, the rest stays in `buf`. `Err` — the stream is broken.
pub fn parse_track(buf: &mut Vec<u8>) -> Result<Vec<Vec<Dev>>, String> {
    let mut out = Vec::new();
    loop {
        if buf.len() < 4 {
            return Ok(out);
        }
        let hex = std::str::from_utf8(&buf[..4]).map_err(|_| "bad length")?;
        let len = usize::from_str_radix(hex, 16).map_err(|_| format!("bad length {hex:?}"))?;
        if buf.len() < 4 + len {
            return Ok(out);
        }
        let body: Vec<u8> = buf.drain(..4 + len).skip(4).collect();
        out.push(parse_list(&String::from_utf8_lossy(&body)));
    }
}

/// `serial\tstate` lines (also the output of `adb devices`, header lines are skipped).
pub fn parse_list(text: &str) -> Vec<Dev> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            let serial = p.next()?.trim();
            let state = p.next()?.trim();
            (!serial.is_empty() && !state.is_empty()).then(|| Dev { serial: serial.into(), state: state.into() })
        })
        .collect()
}

/// A one-time code: 16 random bytes, hex.
pub fn new_nonce() -> String {
    super::random_hex(16)
}

pub fn valid_nonce(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// What the agent knows about one cable.
#[derive(Debug, Clone)]
pub struct Usb {
    pub state: String,
    /// paired phone, after its probe
    pub phone: Option<String>,
    pub nonce: Option<(String, Instant)>,
    pub last_probe: Option<Instant>,
}

/// Devices of the adb server and the serial ↔ phone ties (memory only).
#[derive(Default)]
pub struct Devices {
    pub map: Mutex<BTreeMap<String, Usb>>,
    /// adb answered (track-devices is connected)
    pub online: std::sync::atomic::AtomicBool,
}

impl Devices {
    /// A new list from the server. Returns serials that need a code now (new `device`s, or old ones due a retry).
    pub fn update(&self, list: &[Dev], now: Instant) -> Vec<(String, String)> {
        let mut m = self.map.lock().unwrap();
        m.retain(|s, _| list.iter().any(|d| &d.serial == s));
        for d in list {
            let e = m.entry(d.serial.clone()).or_insert(Usb { state: d.state.clone(), phone: None, nonce: None, last_probe: None });
            if e.state != d.state {
                e.state = d.state.clone();
                if d.state != "device" {
                    e.phone = None;
                    e.nonce = None;
                    // the cable went away for a moment (or the phone re-authorized): ask again as soon as it is back,
                    // not after PROBE_RETRY — the button is hidden until the phone is known
                    e.last_probe = None;
                }
            }
        }
        drop(m);
        self.due_probes(now)
    }

    /// Serials in state `device` without a phone whose code is due; each gets a fresh code.
    pub fn due_probes(&self, now: Instant) -> Vec<(String, String)> {
        let mut m = self.map.lock().unwrap();
        let mut out = Vec::new();
        for (s, u) in m.iter_mut() {
            if u.state != "device" || u.phone.is_some() {
                continue;
            }
            if u.nonce.as_ref().is_some_and(|(_, t)| now.duration_since(*t) < PROBE_LIFE) {
                continue;
            }
            if u.last_probe.is_some_and(|t| now.duration_since(t) < PROBE_RETRY) {
                continue;
            }
            let n = new_nonce();
            u.nonce = Some((n.clone(), now));
            u.last_probe = Some(now);
            out.push((s.clone(), n));
        }
        out
    }

    /// The launcher of `phone` returned a code: true when this agent made it (and it is fresh).
    pub fn answer(&self, nonce: &str, phone: &str, now: Instant) -> bool {
        let mut m = self.map.lock().unwrap();
        for u in m.values_mut() {
            let ok = u.nonce.as_ref().is_some_and(|(n, t)| super::ct_eq_str(n, nonce) && now.duration_since(*t) < PROBE_LIFE);
            if ok {
                u.nonce = None;
                u.phone = Some(phone.to_string());
                return true;
            }
        }
        false
    }

    /// Serial of the cable of `phone` (state `device`).
    pub fn serial_of(&self, phone: &str) -> Option<String> {
        self.map.lock().unwrap().iter().find(|(_, u)| u.state == "device" && u.phone.as_deref() == Some(phone)).map(|(s, _)| s.clone())
    }

    /// Some cable waits for «Разрешить отладку по USB» on the phone.
    pub fn any_unauthorized(&self) -> bool {
        self.map.lock().unwrap().values().any(|u| u.state == "unauthorized")
    }

    pub fn clear(&self) {
        self.map.lock().unwrap().clear();
        self.online.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Runs adb.exe hidden and returns stdout (`Err` with stderr on a non-zero exit). Blocking.
#[cfg(windows)]
pub fn run(args: &[&str], timeout: Duration) -> Result<String, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    let exe = adb_path();
    if !exe.is_file() {
        return Err(format!("нет {}", exe.display()));
    }
    let mut child = std::process::Command::new(&exe)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .map_err(|e| format!("adb: {e}"))?;
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = so.read_to_string(&mut s);
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let end = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("adb {}: нет ответа", args.join(" ")));
            }
        }
    };
    let out = t_out.join().unwrap_or_default();
    let err = t_err.join().unwrap_or_default();
    if status.success() {
        // `adb shell am …` reports errors on stderr with exit code 0: callers look at both
        Ok(if err.trim().is_empty() { out } else { format!("{out}\n{err}") })
    } else {
        Err(format!("adb {}: {}", args.join(" "), err.trim()))
    }
}

#[cfg(not(windows))]
pub fn run(_args: &[&str], _timeout: Duration) -> Result<String, String> {
    Err("Windows only".into())
}

const CMD: Duration = Duration::from_secs(10);

/// `adb -s <s> forward tcp:0 tcp:<remote>` → the PC port adb picked.
pub fn forward(serial: &str, remote: u16) -> Result<u16, String> {
    let r = format!("tcp:{remote}");
    let out = run(&["-s", serial, "forward", "tcp:0", &r], CMD)?;
    // the port is the first line; «* daemon started» and the like come after it (stderr)
    out.lines().map(str::trim).find_map(|l| l.parse().ok()).ok_or_else(|| format!("adb forward: непонятный ответ {:?}", out.trim()))
}

pub fn forward_remove(serial: &str, local: u16) -> Result<(), String> {
    let l = format!("tcp:{local}");
    run(&["-s", serial, "forward", "--remove", &l], CMD).map(|_| ())
}

/// `am start` of the monitor screen of the launcher.
pub fn start_monitor_activity(serial: &str, key: &super::proto::SessionKey) -> Result<(), String> {
    let c = format!("{LAUNCHER_PACKAGE}/.MonitorActivity");
    let k = key.extra();
    if !super::proto::is_hex(&k, 64) {
        return Err("bad key".into());
    }
    // an explicit component: only the launcher's screen gets the key (spec §10)
    let out = run(&["-s", serial, "shell", "am", "start", "-n", &c, "--es", "key", &k], CMD)?;
    if out.contains("Error") || out.contains("does not exist") {
        let line = out.lines().map(str::trim).filter(|l| l.contains("Error") || l.contains("does not exist")).last().unwrap_or("").to_string();
        return Err(format!("лаунчер на телефоне не открыл экран монитора (обновите лаунчер): {line}"));
    }
    Ok(())
}

/// The one-time code to the launcher's `UsbProbeReceiver`.
pub fn send_probe(serial: &str, nonce: &str) -> Result<(), String> {
    if !valid_nonce(nonce) {
        return Err("bad nonce".into());
    }
    let c = format!("{LAUNCHER_PACKAGE}/.UsbProbeReceiver");
    run(&["-s", serial, "shell", "am", "broadcast", "-n", &c, "--es", "nonce", nonce], CMD).map(|_| ())
}

/// Follows the adb server until `stop`; every list goes to `devices`, codes are sent from a blocking thread.
/// Restarts after a break (adb gone, server killed) with a growing pause, at most 30 s.
pub async fn track(devices: std::sync::Arc<Devices>, stop: std::sync::Arc<tokio::sync::Notify>, on_change: std::sync::Arc<dyn Fn() + Send + Sync>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut pause = Duration::from_secs(1);
    loop {
        let session = async {
            let mut s = match tokio::net::TcpStream::connect(("127.0.0.1", 5037)).await {
                Ok(s) => s,
                Err(_) => {
                    // no server yet: start it (adb.exe stays as the server, like any adb use)
                    tokio::task::spawn_blocking(|| run(&["start-server"], Duration::from_secs(20))).await.map_err(|e| e.to_string())??;
                    tokio::net::TcpStream::connect(("127.0.0.1", 5037)).await.map_err(|e| format!("adb server: {e}"))?
                }
            };
            let req = "host:track-devices";
            s.write_all(format!("{:04x}{req}", req.len()).as_bytes()).await.map_err(|e| e.to_string())?;
            let mut okay = [0u8; 4];
            s.read_exact(&mut okay).await.map_err(|e| e.to_string())?;
            if &okay != b"OKAY" {
                return Err::<(), String>("adb server refused track-devices".into());
            }
            devices.online.store(true, std::sync::atomic::Ordering::Relaxed);
            tracing::info!("monitor: adb track-devices connected");
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = s.read(&mut chunk).await.map_err(|e| e.to_string())?;
                if n == 0 {
                    return Err("adb server closed track-devices".into());
                }
                buf.extend_from_slice(&chunk[..n]);
                for list in parse_track(&mut buf)? {
                    let due = devices.update(&list, Instant::now());
                    send_probes(due);
                    on_change();
                }
            }
        };
        let retry = async {
            // codes of devices nobody answered for are retried while the socket idles
            loop {
                tokio::time::sleep(PROBE_RETRY).await;
                send_probes(devices.due_probes(Instant::now()));
            }
        };
        let r = tokio::select! {
            r = session => r,
            _ = retry => Ok(()),
            _ = stop.notified() => {
                devices.clear();
                on_change();
                return;
            }
        };
        if devices.online.load(std::sync::atomic::Ordering::Relaxed) {
            pause = Duration::from_secs(1);
        }
        devices.clear();
        on_change();
        if let Err(e) = r {
            tracing::info!("monitor: adb: {e}; again in {} s", pause.as_secs());
        }
        tokio::select! {
            _ = tokio::time::sleep(pause) => {}
            _ = stop.notified() => return,
        }
        pause = (pause * 2).min(Duration::from_secs(30));
    }
}

fn send_probes(due: Vec<(String, String)>) {
    for (serial, nonce) in due {
        tokio::task::spawn_blocking(move || {
            if let Err(e) = send_probe(&serial, &nonce) {
                tracing::info!("monitor: probe to {serial}: {e}");
            }
        });
    }
}
