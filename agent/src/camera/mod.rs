//! Optional module «Камера» (spec 1.3): the phone camera as a PC webcam.
//!
//! Present only when `<exe_dir>\modules\camera\module.json` exists (or `VEN4DOCKING_CAMERA_MODULE` points to such a
//! folder). Without it the agent behaves like 1.2. With the camera off the agent holds nothing for it: no decoder,
//! no shared memory, no virtual camera, no tasks.
//!
//! States: off → asking (the editor asked, the phone shows «Включить камеру для ПК?») → starting (a one-time number
//! was given to the phone, 30 s) → on (the phone's WebSocket presented the number and streams). Windows 11 with the
//! source registered: frames are decoded into the shared memory of the virtual camera; otherwise (Windows 10) the
//! H.264 stream is repackaged as MPEG-TS for OBS at `http://127.0.0.1:<port>/camera/<number>.ts`.

#[cfg(windows)]
pub mod decode;
#[cfg(windows)]
pub mod mf;
pub mod http;
pub mod install;
pub mod net;
pub mod proto;
pub mod shm;
pub mod ts;
pub mod vcam;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

/// CLSID of the frame source in ven4docking-vcam.dll (vcam/src/lib.rs `CLSID_VCAM`).
pub const VCAM_CLSID: &str = "8A392B4E-57B4-4D58-BD8E-D9845CFE1EE2";
pub const VCAM_DLL: &str = "ven4docking-vcam.dll";
pub const MODULE_APK: &str = "ven4docking-camera.apk";
pub const QUALITIES: [&str; 2] = ["720p30", "480p15"];

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModuleInfo {
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub min_ven4_docking: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

impl ModuleInfo {
    pub fn read(dir: &Path) -> Option<ModuleInfo> {
        let text = std::fs::read_to_string(dir.join("module.json")).ok()?;
        let m: ModuleInfo = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        (m.id == "camera").then_some(m)
    }
}

/// `<exe_dir>\modules\camera` (or `VEN4DOCKING_CAMERA_MODULE` for development and tests).
pub fn module_dir(exe_dir: &Path) -> PathBuf {
    match std::env::var_os("VEN4DOCKING_CAMERA_MODULE") {
        Some(p) => PathBuf::from(p),
        None => exe_dir.join("modules").join("camera"),
    }
}

pub fn sha256_file(p: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let data = std::fs::read(p)?;
    let d = Sha256::digest(&data);
    Ok(d.iter().map(|b| format!("{b:02x}")).collect())
}

/// `config.json` → `camera`: phones allowed to stream, quality, which phone camera.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CameraCfg {
    #[serde(default)]
    pub phones: Vec<String>,
    #[serde(default = "default_quality")]
    pub quality: String,
    #[serde(default = "default_camera")]
    pub camera: String,
}

fn default_quality() -> String {
    "720p30".into()
}
fn default_camera() -> String {
    "front".into()
}

pub fn validate_cfg(c: &CameraCfg) -> Result<(), String> {
    if !QUALITIES.contains(&c.quality.as_str()) {
        return Err(format!("camera.quality must be 720p30 or 480p15: {}", c.quality));
    }
    let id_ok = !c.camera.is_empty() && c.camera.len() <= 64 && c.camera.chars().all(|ch| ch.is_ascii_alphanumeric() || "-_.:".contains(ch));
    if !id_ok {
        return Err(format!("bad camera.camera: {}", c.camera));
    }
    if c.phones.iter().any(|p| p.is_empty() || p.len() > 64) {
        return Err("bad phone id in camera.phones".into());
    }
    Ok(())
}

/// Commands to the phone's connection.
#[derive(Debug, Clone, PartialEq)]
pub enum Ctl {
    Key,
    Stop(String),
}

/// Counters of the running stream (shared with the worker thread / TS clients).
pub struct Stats {
    epoch: Instant,
    pub frames: AtomicU64,
    pub bytes: AtomicU64,
    pub decoded: AtomicU64,
    pub dropped: AtomicU64,
    pub need_key: AtomicBool,
    /// H.264 decoding of the virtual camera: on the video card
    pub hw_decoder: AtomicBool,
    consumer_ms: AtomicU64,
    /// measured once a second by the connection
    pub fps10: AtomicU32,
    pub kbps: AtomicU32,
}

impl Default for Stats {
    fn default() -> Self {
        Self::new()
    }
}

impl Stats {
    pub fn new() -> Self {
        Stats {
            epoch: Instant::now(),
            frames: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            decoded: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            need_key: AtomicBool::new(false),
            hw_decoder: AtomicBool::new(false),
            consumer_ms: AtomicU64::new(0),
            fps10: AtomicU32::new(0),
            kbps: AtomicU32::new(0),
        }
    }

    /// A program on the PC took a frame.
    pub fn consumer_seen(&self) {
        self.consumer_ms.store(self.epoch.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    /// Nobody took frames for `IDLE` (counted from the start too).
    pub fn idle_for(&self) -> Duration {
        self.epoch.elapsed().saturating_sub(Duration::from_millis(self.consumer_ms.load(Ordering::Relaxed)))
    }
}

/// Where the frames go.
pub enum Sink {
    /// being created (the virtual camera takes a moment)
    Pending,
    Vcam(vcam::VcamSink),
    Ts(Arc<http::TsHub>),
}

pub struct Session {
    pub id: u64,
    pub phone: String,
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    pub rotation: i32,
    pub started: Instant,
    pub ctl: UnboundedSender<Ctl>,
    pub stats: Arc<Stats>,
    pub sink: Sink,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Request {
    pub id: String,
    pub quality: String,
    pub camera: String,
}

pub enum Phase {
    Off,
    Asking { phone: String, req: Request, until: Instant },
    Starting { phone: String, number: String, until: Instant, quality: String, camera: String },
    On(Box<Session>),
}

impl Phase {
    pub fn name(&self) -> &'static str {
        match self {
            Phase::Off => "off",
            Phase::Asking { .. } | Phase::Starting { .. } => "asking",
            Phase::On(_) => "on",
        }
    }

    pub fn phone(&self) -> Option<&str> {
        match self {
            Phase::Off => None,
            Phase::Asking { phone, .. } | Phase::Starting { phone, .. } => Some(phone),
            Phase::On(s) => Some(&s.phone),
        }
    }
}

pub struct Inner {
    pub phase: Phase,
    pub error: Option<String>,
    module: Option<ModuleInfo>,
    module_at: Option<Instant>,
}

pub struct Camera {
    dir: PathBuf,
    pub inner: Mutex<Inner>,
    next_id: AtomicU64,
    build: std::sync::OnceLock<u32>,
    /// networks.json: public networks the person confirmed as theirs
    networks_path: PathBuf,
    trusted: Mutex<Vec<net::TrustedNet>>,
    /// tests: the network every check sees
    net_override: Mutex<Option<net::NetInfo>>,
    /// the last network a phone was refused on (the editor asks about it)
    refused_net: Mutex<Option<(Instant, net::NetInfo)>>,
    net_cache: Mutex<Option<(Instant, Option<std::net::IpAddr>, Option<net::NetInfo>)>>,
}

/// How long a probed network is reused and how long the editor keeps asking about a refused one.
const NET_CACHE: Duration = Duration::from_secs(5);
const REFUSED_NET: Duration = Duration::from_secs(600);

/// Random hex (one-time numbers, request ids, monitor session keys).
/// Without the system generator there is nothing safe to hand out: zeros would be a known key.
pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("os random");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn ct_eq_str(a: &str, b: &str) -> bool {
    crate::config::ct_eq(a.as_bytes(), b.as_bytes())
}

#[cfg(windows)]
fn windows_build() -> u32 {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = [0u16; 32];
    let mut len = (buf.len() * 2) as u32;
    let e = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            &HSTRING::from("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut len),
        )
    };
    if e.is_err() {
        return 0;
    }
    String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]).trim().parse().unwrap_or(0)
}

#[cfg(windows)]
fn has_vcam_api() -> bool {
    mf::has_virtual_camera()
}

#[cfg(not(windows))]
fn has_vcam_api() -> bool {
    false
}

#[cfg(not(windows))]
fn windows_build() -> u32 {
    0
}

impl Camera {
    /// `dir`: the module folder; `networks_path`: networks.json in the agent's home.
    pub fn new(dir: PathBuf, networks_path: PathBuf) -> Camera {
        let trusted = net::load(&networks_path);
        Camera {
            dir,
            inner: Mutex::new(Inner { phase: Phase::Off, error: None, module: None, module_at: None }),
            next_id: AtomicU64::new(1),
            build: std::sync::OnceLock::new(),
            networks_path,
            trusted: Mutex::new(trusted),
            net_override: Mutex::new(None),
            refused_net: Mutex::new(None),
            net_cache: Mutex::new(None),
        }
    }

    /// The network toward `peer` (the phone's address) or of the default route; probed at most every 5 s.
    pub async fn network(&self, peer: Option<std::net::IpAddr>) -> Option<net::NetInfo> {
        if let Some(n) = self.net_override.lock().unwrap().clone() {
            return Some(n);
        }
        if let Some((at, p, n)) = self.net_cache.lock().unwrap().clone() {
            if p == peer && at.elapsed() < NET_CACHE {
                return n;
            }
        }
        let n = tokio::task::spawn_blocking(move || net::probe(peer)).await.ok().flatten();
        *self.net_cache.lock().unwrap() = Some((Instant::now(), peer, n.clone()));
        n
    }

    /// Tests: every network check sees `n` (`None` — the real network again).
    pub fn override_network(&self, n: Option<net::NetInfo>) {
        *self.net_override.lock().unwrap() = n;
    }

    pub fn trusted_networks(&self) -> Vec<net::TrustedNet> {
        self.trusted.lock().unwrap().clone()
    }

    /// Remembers a public network as the person's own (by its gateway MAC).
    pub fn trust_network(&self, t: net::TrustedNet) -> std::io::Result<()> {
        let mut list = self.trusted.lock().unwrap();
        let mut next: Vec<net::TrustedNet> = list.iter().filter(|x| !x.gateway_mac.eq_ignore_ascii_case(&t.gateway_mac)).cloned().collect();
        next.push(t);
        net::save(&self.networks_path, &next)?;
        *list = next;
        *self.refused_net.lock().unwrap() = None;
        Ok(())
    }

    /// Forgets a remembered network; `false` when it was not in the list.
    pub fn forget_network(&self, gateway_mac: &str) -> std::io::Result<bool> {
        let mut list = self.trusted.lock().unwrap();
        let next: Vec<net::TrustedNet> = list.iter().filter(|x| !x.gateway_mac.eq_ignore_ascii_case(gateway_mac)).cloned().collect();
        if next.len() == list.len() {
            return Ok(false);
        }
        net::save(&self.networks_path, &next)?;
        *list = next;
        Ok(true)
    }

    pub fn note_refused_network(&self, n: net::NetInfo) {
        *self.refused_net.lock().unwrap() = Some((Instant::now(), n));
    }

    /// The network a phone was refused on in the last 10 minutes.
    pub fn refused_network(&self) -> Option<net::NetInfo> {
        self.refused_net.lock().unwrap().as_ref().filter(|(at, _)| at.elapsed() < REFUSED_NET).map(|(_, n)| n.clone())
    }

    /// module.json, read again at most every 10 s (the editor installs the module while the agent runs).
    pub fn module(&self) -> Option<ModuleInfo> {
        let mut i = self.inner.lock().unwrap();
        if i.module_at.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            i.module = ModuleInfo::read(&self.dir);
            i.module_at = Some(Instant::now());
        }
        i.module.clone()
    }

    /// The editor installed or removed the module: read module.json again at the next look, not in 10 s.
    pub fn forget_module(&self) {
        self.inner.lock().unwrap().module_at = None;
    }

    pub fn installed(&self) -> bool {
        self.module().is_some()
    }

    /// Windows 11 (22000+) with the source registered → virtual camera; otherwise MPEG-TS for OBS.
    pub fn mode(&self) -> &'static str {
        if !self.installed() {
            "none"
        } else if self.vcam_possible() {
            "vcam"
        } else {
            "obs"
        }
    }

    pub fn vcam_possible(&self) -> bool {
        if std::env::var_os("VEN4DOCKING_CAMERA_FORCE_OBS").is_some() {
            return false;
        }
        *self.build.get_or_init(windows_build) >= 22000 && has_vcam_api() && install::is_registered()
    }

    pub fn next_session_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Expires a stale request or start number (called before every look at the state).
    pub fn tick(&self) {
        let mut i = self.inner.lock().unwrap();
        let expired = match &i.phase {
            Phase::Asking { until, .. } if Instant::now() > *until => Some("Нет ответа на телефоне"),
            Phase::Starting { until, .. } if Instant::now() > *until => Some("Телефон не подключился"),
            _ => None,
        };
        if let Some(e) = expired {
            i.phase = Phase::Off;
            i.error = Some(e.into());
        }
    }

    /// Turns the camera off; returns the session to drop off the async thread (the worker joins).
    pub fn stop(&self, reason: &str) -> Option<Box<Session>> {
        let mut i = self.inner.lock().unwrap();
        match std::mem::replace(&mut i.phase, Phase::Off) {
            Phase::On(s) => {
                let _ = s.ctl.send(Ctl::Stop(reason.into()));
                Some(s)
            }
            _ => None,
        }
    }

    /// Ends session `id` if it is still the current one (the connection closed).
    pub fn end(&self, id: u64, error: Option<String>) -> Option<Box<Session>> {
        let mut i = self.inner.lock().unwrap();
        if matches!(&i.phase, Phase::On(s) if s.id == id) {
            if error.is_some() {
                i.error = error;
            }
            if let Phase::On(s) = std::mem::replace(&mut i.phase, Phase::Off) {
                return Some(s);
            }
        }
        None
    }

    /// `camera` key of /api/v1/state for an allowed phone.
    pub fn phone_state(&self, phone: &str) -> Value {
        self.tick();
        let i = self.inner.lock().unwrap();
        let request = match &i.phase {
            Phase::Asking { phone: p, req, .. } if p == phone => serde_json::to_value(req).unwrap_or(Value::Null),
            _ => Value::Null,
        };
        json!({"state": i.phase.name(), "request": request})
    }
}

/// Drops a finished session on a blocking thread (the virtual camera worker joins).
pub fn drop_session(s: Option<Box<Session>>) {
    if let Some(s) = s {
        if matches!(s.sink, Sink::Vcam(_)) {
            if tokio::runtime::Handle::try_current().is_ok() {
                tokio::task::spawn_blocking(move || drop(s));
            } else {
                drop(s);
            }
        }
    }
}
