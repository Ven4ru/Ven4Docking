//! Optional module «Монитор» (spec 1.4): a phone on a USB cable becomes a second Windows screen with touch.
//!
//! Present only when `<exe_dir>\modules\monitor\module.json` exists (or `VEN4DOCKING_MONITOR_MODULE` points to such a
//! folder). Without it the agent behaves like 1.3.1: no adb, no tasks beyond a look at that file every 30 s. With the
//! module but the mode off only `adb.rs` runs (one idle socket to the adb server, and only while a phone is paired).
//! While the mode is on, one session thread owns the monitor, capture, encoder and touch device (`session.rs`).

pub mod adb;
#[cfg(windows)]
pub mod capture;
pub mod encode;
pub mod http;
pub mod install;
#[cfg(windows)]
pub mod live;
pub mod proto;
pub mod session;
pub mod touch;
pub mod vdisplay;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use crate::camera::{ct_eq_str, random_hex, sha256_file};

/// `module.json`, read like the camera's (`id`, `minVen4Docking`); the package also writes `module`/`requires`
/// with the same values, either name is accepted.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModuleInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub module: String,
    pub version: String,
    #[serde(default)]
    pub min_ven4_docking: String,
    #[serde(default)]
    pub requires: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

impl ModuleInfo {
    pub fn read(dir: &Path) -> Option<ModuleInfo> {
        let text = std::fs::read_to_string(dir.join("module.json")).ok()?;
        let m: ModuleInfo = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        (m.id == "monitor" || (m.id.is_empty() && m.module == "monitor")).then_some(m)
    }
}

/// `<exe_dir>\modules\monitor` (or `VEN4DOCKING_MONITOR_MODULE` for development and tests).
pub fn module_dir(exe_dir: &Path) -> PathBuf {
    match std::env::var_os("VEN4DOCKING_MONITOR_MODULE") {
        Some(p) => PathBuf::from(p),
        None => exe_dir.join("modules").join("monitor"),
    }
}

/// `config.json` → `monitor` (written by the editor): phones not allowed to become a monitor, debug line on the phone.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MonitorCfg {
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub debug_overlay: bool,
}

pub fn validate_cfg(c: &MonitorCfg) -> Result<(), String> {
    if c.blocked.iter().any(|p| p.is_empty() || p.len() > 64) {
        return Err("bad phone id in monitor.blocked".into());
    }
    Ok(())
}

/// Counters of the running mode (the editor shows them).
#[derive(Default)]
pub struct Stats {
    pub fps: AtomicU32,
    /// 0 — not known yet, 1 — hardware, 2 — software
    pub encoder: AtomicU32,
    /// capture → frame written to the cable, ms (average of the last second)
    pub latency_ms: AtomicU32,
    pub kbps: AtomicU32,
}

impl Stats {
    pub fn encoder_name(&self) -> Option<&'static str> {
        match self.encoder.load(Ordering::Relaxed) {
            1 => Some("hardware"),
            2 => Some("software"),
            _ => None,
        }
    }
}

/// The phone that is (becoming) a monitor.
pub struct Active {
    pub phone: String,
    pub serial: String,
    pub running: bool,
    pub stop: Arc<session::Stop>,
    pub stats: Arc<Stats>,
    pub thread: Option<std::thread::JoinHandle<()>>,
}

/// A mode that ended on its own for a reason the person should know (the panel shows it as an error).
pub fn ended_error(reason: &str) -> Option<&'static str> {
    match reason {
        "display" => Some("экран монитора изменили в настройках Windows (разрешение или отключение) — включите монитор снова"),
        _ => None,
    }
}

/// Why a phone cannot become a monitor now (`ok` — it can).
pub fn reason_for(installed: bool, driver: bool, blocked: bool, busy: bool, usb: bool) -> &'static str {
    if !installed {
        "no_module"
    } else if !driver {
        "no_driver"
    } else if blocked {
        "blocked"
    } else if busy {
        "busy"
    } else if !usb {
        "no_usb"
    } else {
        "ok"
    }
}

/// Makes the steps of a session (the real ones or, in tests, fakes).
/// Called on the session thread (the real steps hold COM objects of that thread).
pub type StepsFactory = Arc<dyn Fn(&str, MonitorCfg, Arc<Stats>) -> Box<dyn session::Steps> + Send + Sync>;

pub struct Shared {
    pub active: Mutex<Option<Active>>,
    /// last failure per phone (the panel shows «Не удалось включить монитор: …»)
    pub errors: Mutex<BTreeMap<String, String>>,
}

/// End of a session thread: clears `active` for its phone. After a panic the normal clean-up of `session::run` did not
/// run, so the virtual screen is detached here and the panel gets an error instead of a mode stuck at "busy".
struct SessionEnd {
    shared: Arc<Shared>,
    phone: String,
}

impl Drop for SessionEnd {
    fn drop(&mut self) {
        if std::thread::panicking() {
            tracing::error!("monitor: the session thread failed, cleaning up");
            if let Err(e) = vdisplay::detach_if_attached() {
                tracing::warn!("monitor: could not detach the screen: {e}");
            }
            self.shared.errors.lock().unwrap_or_else(|p| p.into_inner()).insert(self.phone.clone(), "внутренняя ошибка".into());
        }
        let mut a = self.shared.active.lock().unwrap_or_else(|p| p.into_inner());
        if a.as_ref().is_some_and(|x| x.phone == self.phone) {
            *a = None;
        }
    }
}

pub struct Monitor {
    dir: PathBuf,
    module: Mutex<(Option<ModuleInfo>, Option<Instant>)>,
    pub devices: Arc<adb::Devices>,
    pub shared: Arc<Shared>,
    tracker: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// wakes the supervisor (module installed or removed, phones changed)
    pub wake: Arc<tokio::sync::Notify>,
    driver: Mutex<Option<(Instant, bool)>>,
    driver_override: Mutex<Option<bool>>,
    steps: Mutex<Option<StepsFactory>>,
}

impl Monitor {
    pub fn new(dir: PathBuf) -> Monitor {
        Monitor {
            dir,
            module: Mutex::new((None, None)),
            devices: Arc::new(adb::Devices::default()),
            shared: Arc::new(Shared { active: Mutex::new(None), errors: Mutex::new(BTreeMap::new()) }),
            tracker: Mutex::new(None),
            wake: Arc::new(tokio::sync::Notify::new()),
            driver: Mutex::new(None),
            driver_override: Mutex::new(None),
            steps: Mutex::new(None),
        }
    }

    /// module.json, read again at most every 10 s.
    pub fn module(&self) -> Option<ModuleInfo> {
        let mut m = self.module.lock().unwrap();
        if m.1.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            m.0 = ModuleInfo::read(&self.dir);
            m.1 = Some(Instant::now());
        }
        m.0.clone()
    }

    pub fn installed(&self) -> bool {
        self.module().is_some()
    }

    /// The editor installed or removed something: look again now.
    pub fn forget_module(&self) {
        self.module.lock().unwrap().1 = None;
        *self.driver.lock().unwrap() = None;
        self.wake.notify_one();
    }

    /// The driver's screen exists in Windows (checked at most every 5 s).
    pub fn driver_installed(&self) -> bool {
        if let Some(d) = *self.driver_override.lock().unwrap() {
            return d;
        }
        let mut c = self.driver.lock().unwrap();
        if let Some((t, d)) = *c {
            if t.elapsed() < Duration::from_secs(5) {
                return d;
            }
        }
        let d = vdisplay::driver_present();
        *c = Some((Instant::now(), d));
        d
    }

    /// `installed | missing | error` for the editor: `error` — the driver's settings are registered but Windows has
    /// no screen of it.
    pub fn driver_state(&self) -> &'static str {
        if self.driver_installed() {
            "installed"
        } else if self.driver_override.lock().unwrap().is_none() && vdisplay::vddpath_reg().is_some() {
            "error"
        } else {
            "missing"
        }
    }

    /// Tests: pretend the driver is (not) there.
    pub fn override_driver(&self, d: Option<bool>) {
        *self.driver_override.lock().unwrap() = d;
    }

    /// Tests: sessions use these steps instead of the real ones.
    pub fn set_steps(&self, f: Option<StepsFactory>) {
        *self.steps.lock().unwrap() = f;
    }

    pub fn active_phone(&self) -> Option<(String, bool)> {
        self.shared.active.lock().unwrap().as_ref().map(|a| (a.phone.clone(), a.running))
    }

    /// `monitor` of the panel state for a phone (`None` without the module).
    pub fn phone_state(&self, phone: &str, cfg: &MonitorCfg) -> Option<serde_json::Value> {
        if !self.installed() {
            return None;
        }
        let active = self.active_phone();
        let mine = active.as_ref().is_some_and(|(p, _)| p == phone);
        let busy = active.as_ref().is_some_and(|(p, _)| p != phone);
        let usb = self.devices.serial_of(phone).is_some();
        let reason = reason_for(true, self.driver_installed(), cfg.blocked.iter().any(|b| b == phone), busy, usb);
        let mut v = serde_json::json!({"available": reason == "ok" && !mine, "active": mine, "reason": reason});
        if let Some(e) = self.shared.errors.lock().unwrap().get(phone) {
            v["error"] = serde_json::Value::String(e.clone());
        }
        Some(v)
    }

    /// Turns the mode on for `phone` (already checked: module, driver, not blocked). `Err((status, reason))`.
    pub fn start(&self, phone: &str, cfg: MonitorCfg) -> Result<(), (u16, &'static str)> {
        let mut a = self.shared.active.lock().unwrap();
        if let Some(cur) = a.as_ref() {
            // the same phone tapping again while it starts is fine; while it is being switched off the start would be
            // lost (the thread ends and clears `active`), so the panel is told to try again in a moment
            return if cur.phone != phone {
                Err((409, "busy"))
            } else if cur.stop.requested() {
                Err((409, "stopping"))
            } else {
                Ok(())
            };
        }
        let Some(serial) = self.devices.serial_of(phone) else { return Err((412, "no_usb")) };
        let stop = Arc::new(session::Stop::default());
        let stats = Arc::new(Stats::default());
        let factory = match self.steps.lock().unwrap().clone() {
            Some(f) => f,
            None => real_steps()?,
        };
        let (serial2, stats2) = (serial.clone(), stats.clone());
        self.shared.errors.lock().unwrap().remove(phone);
        let shared = self.shared.clone();
        let st2 = stop.clone();
        let p2 = phone.to_string();
        tracing::info!("monitor: turning on for phone {phone} (adb {serial})");
        let thread = std::thread::Builder::new()
            .name("monitor".into())
            .spawn(move || {
                // whatever happens on this thread (a panic included), the mode ends and the screen does not stay
                let _end = SessionEnd { shared: shared.clone(), phone: p2.clone() };
                let sh = shared.clone();
                let mut on_running = |h: session::Hello, r: vdisplay::Rect| {
                    tracing::info!("monitor: on, phone area {}×{} dpi {}, screen {}×{} at ({},{})", h.w, h.h, h.dpi, r.w, r.h, r.x, r.y);
                    if let Some(a) = sh.active.lock().unwrap().as_mut() {
                        a.running = true;
                    }
                };
                let mut steps = factory(&serial2, cfg, stats2);
                let outcome = session::run(steps.as_mut(), &st2, &mut on_running);
                drop(steps);
                match &outcome {
                    session::Outcome::Ended(r) => {
                        tracing::info!("monitor: off ({r})");
                        if let Some(e) = ended_error(r) {
                            shared.errors.lock().unwrap().insert(p2.clone(), e.into());
                        }
                    }
                    session::Outcome::Failed(e) => {
                        tracing::warn!("monitor: could not turn on: {e}");
                        shared.errors.lock().unwrap().insert(p2.clone(), e.clone());
                    }
                }
            })
            .map_err(|_| (500, "error"))?;
        *a = Some(Active { phone: phone.to_string(), serial, running: false, stop, stats, thread: Some(thread) });
        Ok(())
    }

    /// Asks the running mode to end (it cleans up on its thread).
    pub fn stop(&self, reason: &str) {
        if let Some(a) = self.shared.active.lock().unwrap().as_ref() {
            a.stop.request(reason);
        }
    }

    /// Agent exit: stop and wait for the clean-up (the virtual screen must not stay on the desktop).
    pub fn shutdown(&self, wait: Duration) {
        let t = {
            let mut a = self.shared.active.lock().unwrap();
            a.as_mut().and_then(|a| {
                a.stop.request("agent");
                a.thread.take()
            })
        };
        if let Some(t) = t {
            let end = Instant::now() + wait;
            while !t.is_finished() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// The adb list changed: a running mode whose cable went away ends.
    pub fn on_devices_changed(&self) {
        let a = self.shared.active.lock().unwrap();
        if let Some(a) = a.as_ref() {
            let present = self.devices.map.lock().unwrap().get(&a.serial).is_some_and(|u| u.state == "device");
            if !present {
                a.stop.request("usb");
            }
        }
    }

    /// Counters of the running mode for `phone`.
    pub fn stats_of(&self, phone: &str) -> Option<Arc<Stats>> {
        self.shared.active.lock().unwrap().as_ref().filter(|a| a.phone == phone && a.running).map(|a| a.stats.clone())
    }

    fn tracker_running(&self) -> bool {
        self.tracker.lock().unwrap().is_some()
    }

    fn stop_tracker(&self) {
        if let Some(n) = self.tracker.lock().unwrap().take() {
            n.notify_one();
        }
    }
}

#[cfg(windows)]
fn real_steps() -> Result<StepsFactory, (u16, &'static str)> {
    Ok(Arc::new(|serial: &str, cfg: MonitorCfg, stats: Arc<Stats>| Box::new(live::Live::new(serial, cfg, stats)) as Box<dyn session::Steps>))
}

#[cfg(not(windows))]
fn real_steps() -> Result<StepsFactory, (u16, &'static str)> {
    Err((412, "no_driver"))
}

/// Supervisor: with the module and a paired phone — follows adb; without — nothing. At start (module present, mode
/// off) the driver's screen left on the desktop by a crashed agent is detached.
pub async fn run(st: Arc<crate::state::AppState>) {
    let mut first = true;
    loop {
        let installed = st.monitor.installed();
        if installed && first {
            first = false;
            if st.monitor.active_phone().is_none() {
                match tokio::task::spawn_blocking(vdisplay::detach_if_attached).await {
                    Ok(Ok(true)) => tracing::info!("monitor: detached the virtual screen left from a previous run"),
                    Ok(Err(e)) => tracing::warn!("monitor: detaching the virtual screen: {e}"),
                    _ => {}
                }
            }
        }
        let want = installed && !st.cfg.read().unwrap().phones.is_empty();
        let running = st.monitor.tracker_running();
        if want && !running {
            let stop = Arc::new(tokio::sync::Notify::new());
            *st.monitor.tracker.lock().unwrap() = Some(stop.clone());
            let st2 = st.clone();
            let cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || st2.monitor.on_devices_changed());
            tokio::spawn(adb::track(st.monitor.devices.clone(), stop, cb));
        } else if !want && running {
            st.monitor.stop_tracker();
            st.monitor.stop("module");
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            _ = st.monitor.wake.notified() => {}
        }
    }
}
