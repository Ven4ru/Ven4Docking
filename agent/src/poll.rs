//! Smart polling (spec §3.2): a panel is "active" while its phone asked for state in the last 10 s.
//! Only blocks somebody needs are polled; with no active panel — CPU/GPU/RAM/net every 10 s, nothing else.

use crate::ai::{unix_now, AiReader, AiRoots};
use crate::metrics::procs::{MemTop, Procs};
use crate::metrics::{audio::Audio, cpu::Cpu, disks::Disks, gpu::Gpu, media::Media, mem::Mem, net::Net};
use crate::presence::Games;
use crate::reboot::Reboot;
use crate::state::AppState;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant};

pub const ACTIVE_WINDOW: Duration = Duration::from_secs(10);
const TRIM_ABOVE: u64 = 12 * 1024 * 1024;

/// Data blocks the agent can fill. 1.1: `audio` (blocks `mixer` and `keys` may ask by their own names),
/// `obs`, `notify`, `running` (program screens). 1.2: from `status` on.
pub const DATA_BLOCKS: &[&str] = &[
    "cpu", "gpu", "ram", "disks", "net", "media", "servers", "ai", "audio", "mixer", "keys", "obs", "notify", "running", "status", "ramTop",
    "system", "alerts", "call", "game", "calendar", "github", "youtube", "qr",
];

/// Response key of a block in /api/v1/state.
pub fn state_key(block: &str) -> Option<&'static str> {
    Some(match block {
        "cpu" => "cpu",
        "gpu" | "gpus" => "gpus",
        "ram" => "ram",
        "disks" => "disks",
        "net" => "net",
        "media" => "media",
        "servers" => "servers",
        "ai" => "ai",
        "audio" | "mixer" | "keys" => "audio",
        "obs" => "obs",
        "notify" => "notify",
        "running" => "running",
        "status" => "status",
        "ramTop" => "ramTop",
        "system" => "system",
        "alerts" => "alerts",
        "call" => "call",
        "game" => "game",
        "calendar" => "calendar",
        "github" => "github",
        "youtube" => "youtube",
        "qr" => "qr",
        _ => return None,
    })
}

#[derive(Default)]
pub struct Demand {
    inner: Mutex<HashMap<String, (Instant, HashSet<String>)>>,
    sampler: OnceLock<Thread>,
}

impl Demand {
    /// A phone asked for state. Wakes the sampler when this phone was not active.
    pub fn touch(&self, phone: &str, blocks: &[&'static str]) {
        let mut m = self.inner.lock().unwrap();
        let now = Instant::now();
        let was_active = m.get(phone).map(|(t, b)| now.duration_since(*t) < ACTIVE_WINDOW && blocks.iter().all(|x| b.contains(*x))).unwrap_or(false);
        m.insert(phone.to_string(), (now, blocks.iter().map(|s| s.to_string()).collect()));
        drop(m);
        if !was_active {
            if let Some(t) = self.sampler.get() {
                t.unpark();
            }
        }
    }

    /// (number of active panels, union of their blocks).
    pub fn active(&self) -> (usize, HashSet<String>) {
        let now = Instant::now();
        let m = self.inner.lock().unwrap();
        let mut n = 0;
        let mut set = HashSet::new();
        for (t, b) in m.values() {
            if now.duration_since(*t) < ACTIVE_WINDOW {
                n += 1;
                set.extend(b.iter().cloned());
            }
        }
        (n, set)
    }

    pub fn is_active(&self, phone: &str) -> bool {
        self.inner.lock().unwrap().get(phone).map(|(t, _)| t.elapsed() < ACTIVE_WINDOW).unwrap_or(false)
    }

    /// Something changed on demand (e.g. sound from the panel): poll now.
    pub fn wake(&self) {
        if let Some(t) = self.sampler.get() {
            t.unpark();
        }
    }

    pub fn set_sampler(&self, t: Thread) {
        let _ = self.sampler.set(t);
    }
}

/// Collectors, created on first use.
struct Sampler {
    st: Arc<AppState>,
    cpu: Option<Cpu>,
    mem: Option<Mem>,
    net: Option<Net>,
    gpu: Option<Gpu>,
    disks: Option<Disks>,
    procs: Option<Procs>,
    media: Option<Media>,
    ai: Option<AiReader>,
    ai_cfg: Option<crate::config::AiCfg>,
    audio: Option<Audio>,
    mem_top: MemTop,
    reboot: Option<Reboot>,
    games: Games,
    /// valid files of status.d at the last scan (for the alerts)
    status: Vec<crate::status_d::Item>,
    last: HashMap<&'static str, Instant>,
    top: Value,
}

impl Sampler {
    fn due(&mut self, key: &'static str, every: Duration) -> bool {
        let now = Instant::now();
        match self.last.get(key) {
            Some(t) if now.duration_since(*t) < every => false,
            _ => {
                self.last.insert(key, now);
                true
            }
        }
    }

    fn tick(&mut self) {
        let (n_active, active) = self.st.demand.active();
        let idle = n_active == 0;
        let want: HashSet<String> = if idle {
            self.st.layout_blocks().into_iter().filter(|b| matches!(b.as_str(), "cpu" | "gpu" | "ram" | "net" | "disks")).collect()
        } else {
            active
        };
        let fast = if idle { Duration::from_secs(10) } else { Duration::from_secs(2) };
        // alerts look at data nobody shows: such data is polled rarely
        let alerts = if !idle && want.contains("alerts") { self.st.cfg.read().unwrap().alerts_cfg() } else { crate::settings::AlertsCfg { enabled: false, ..Default::default() } };
        let every = |shown: bool, watched: bool, rare: u64| match (shown, watched) {
            (true, _) => Some(fast),
            (false, true) => Some(Duration::from_secs(rare)),
            _ => None,
        };
        let game = want.contains("game");

        if every(want.contains("cpu"), alerts.watches("temp", Some("cpu")) || game, 10).is_some_and(|d| self.due("cpu", d)) {
            let lhm = self.st.cfg.read().unwrap().lhm_url.clone();
            let c = self.cpu.get_or_insert_with(|| Cpu::new(lhm.as_deref()));
            let v = c.sample();
            self.st.set_block("cpu", v, None);
        }
        if every(want.contains("ram"), alerts.watches("ram", None), 10).is_some_and(|d| self.due("ram", d)) {
            let v = self.mem.get_or_insert_with(Mem::new).sample();
            self.st.set_block("ram", v, None);
        }
        if want.contains("net") && self.due("net", fast) {
            let (down, up) = self.net.get_or_insert_with(Net::new).sample();
            if !idle && self.due("procs", Duration::from_secs(5)) {
                let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
                self.top = self.procs.get_or_insert_with(|| Procs::new(ncpu)).sample().unwrap_or(Value::Null);
            }
            self.st.set_block("net", json!({"down": down, "up": up, "topProcess": self.top}), None);
        }
        if idle {
            // processes are not polled without a panel; drop the list to free memory
            self.procs = None;
        }
        if every(want.contains("gpu"), alerts.watches("temp", Some("gpu")) || game, 10).is_some_and(|d| self.due("gpu", d)) {
            match self.gpu.get_or_insert_with(Gpu::new).sample() {
                Some(v) => self.st.set_block("gpus", v, None),
                None => self.st.set_block("gpus", Value::Null, Some("видеокарта не найдена".into())),
            }
        }
        let disks_every = Duration::from_secs(if idle || !want.contains("disks") { 60 } else { 15 });
        if (want.contains("disks") || alerts.watches("disk", None)) && self.due("disks", disks_every) {
            let v = self.disks.get_or_insert_with(Disks::new).sample();
            self.st.set_block("disks", v, None);
        }
        if !idle && want.contains("media") && self.due("media", Duration::from_secs(2)) {
            let covers = self.covers();
            let m = self.media.get_or_insert_with(Media::new);
            let now = m.now(covers);
            *self.st.cover.lock().unwrap() = m.cover();
            match now {
                Ok(v) => self.st.set_block("media", v.map(|m| serde_json::to_value(m).unwrap_or(Value::Null)).unwrap_or(Value::Null), None),
                Err(e) => self.st.set_block("media", Value::Null, Some(e)),
            }
        }
        if !idle && want.contains("ai") && self.due("ai", Duration::from_secs(5)) {
            let cfg = self.st.cfg.read().unwrap().ai.clone();
            if self.ai_cfg.as_ref() != Some(&cfg) {
                self.ai = Some(AiReader::new(AiRoots::from_env(), cfg.enabled.clone(), cfg.claude_code_file.clone().map(Into::into), cfg.lmstudio_port));
                self.ai_cfg = Some(cfg);
            }
            let reader = self.ai.as_mut().unwrap();
            let list = reader.poll(unix_now());
            *self.st.ai_sources.lock().unwrap() = reader.sources();
            let v = serde_json::to_value(list).unwrap_or(Value::Null);
            self.st.set_block("ai", v, None);
        }
        let wants_audio = ["audio", "mixer", "keys"].iter().any(|k| want.contains(*k));
        if idle || !wants_audio {
            self.audio = None;
        } else {
            let dirty = self.st.audio_dirty.swap(false, std::sync::atomic::Ordering::Relaxed);
            let due = self.due("audio", Duration::from_secs(2));
            if dirty || due {
                match self.audio.get_or_insert_with(Audio::new).sample() {
                    Ok(v) => self.st.set_block("audio", v, None),
                    Err(e) => self.st.set_block("audio", Value::Null, Some(e)),
                }
            }
        }
        if !idle && want.contains("notify") && self.due("notify", Duration::from_secs(3)) {
            crate::notify::refresh(&self.st);
        }
        if !idle && want.contains("running") && self.due("running", Duration::from_secs(5)) {
            self.running();
        }
        self.tick_12(idle, &want, &alerts);
    }

    /// Blocks of 1.2.
    fn tick_12(&mut self, idle: bool, want: &HashSet<String>, alerts: &crate::settings::AlertsCfg) {
        let now = unix_now();
        if idle {
            self.mem_top = MemTop::default();
            *self.st.cover.lock().unwrap() = None;
            return;
        }
        if want.contains("ramTop") && self.due("ramTop", Duration::from_secs(5)) {
            let v = self.mem_top.sample();
            self.st.set_block("ramTop", v, None);
        }
        if want.contains("system") && self.due("system", Duration::from_secs(300)) {
            let v = self.reboot.get_or_insert_with(|| Reboot::new(now)).sample();
            self.st.set_block("system", v, None);
        }
        if want.contains("call") && self.due("call", Duration::from_secs(3)) {
            let cfg = self.st.cfg.read().unwrap().call.clone().unwrap_or_default();
            self.st.set_block("call", crate::presence::call(&cfg), None);
        }
        if want.contains("game") && self.due("game", Duration::from_secs(5)) {
            let cfg = self.st.cfg.read().unwrap().games.clone().unwrap_or_default();
            let v = self.games.sample(&cfg);
            self.st.set_block("game", v, None);
        }
        if (want.contains("status") || alerts.watches("status", None)) && self.due("status", Duration::from_secs(5)) {
            self.status = self.st.scan_status().items;
            let v = self.status.iter().map(|i| i.view(now)).collect();
            self.st.set_block("status", v, None);
        }
        if want.contains("alerts") && self.due("alerts", Duration::from_secs(5)) {
            let servers = self.st.watch.snapshot();
            let items = {
                let d = self.st.data.lock().unwrap();
                let g = |k: &str| d.get(k).map(|x| &x.value);
                let i = crate::alerts::inputs(g("cpu"), g("gpus"), g("disks"), g("ram"), &servers, &self.status, now);
                self.st.alerts.lock().unwrap().eval(alerts, &i, now)
            };
            let quiet = alerts.quiet.as_ref().is_some_and(|q| crate::settings::in_hours(q, crate::ics::local_minutes()));
            self.st.set_block("alerts", json!({"items": items, "quiet": quiet}), None);
        }
    }

    /// Album covers are read only when some phone shows them.
    fn covers(&self) -> bool {
        let phones: Vec<String> = self.st.cfg.read().unwrap().phones.iter().map(|p| p.id.clone()).collect();
        phones.iter().any(|p| self.st.layout_for(p).block_flag("media", "cover", true))
    }

    /// Program screens: which `forApp` names of the layouts run now (only those, not the whole process list).
    fn running(&mut self) {
        let phones: Vec<String> = self.st.cfg.read().unwrap().phones.iter().map(|p| p.id.clone()).collect();
        let mut names: Vec<String> = Vec::new();
        for p in phones {
            for n in self.st.layout_for(&p).watched_exes() {
                let n = n.to_lowercase();
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        let running = if names.is_empty() { Default::default() } else { crate::platform::process_names() };
        let v: Vec<Value> = names.into_iter().filter(|n| running.contains(n)).map(Value::from).collect();
        self.st.set_block("running", Value::Array(v), None);
    }
}

/// One pass of the sampler outside its thread (tests): what an active panel with these blocks gets.
pub fn sample_once(st: &Arc<AppState>, phone: &str, blocks: &[&'static str]) {
    st.demand.touch(phone, blocks);
    let mut s = Sampler {
        st: st.clone(),
        cpu: None,
        mem: None,
        net: None,
        gpu: None,
        disks: None,
        procs: None,
        media: None,
        ai: None,
        ai_cfg: None,
        audio: None,
        mem_top: MemTop::default(),
        reboot: None,
        games: Games::default(),
        status: Vec::new(),
        last: HashMap::new(),
        top: Value::Null,
    };
    s.tick();
}

/// Sampler thread: blocking collectors live here, off the async runtime.
pub fn spawn_sampler(st: Arc<AppState>) -> std::thread::JoinHandle<()> {
    let st2 = st.clone();
    let h = std::thread::Builder::new()
        .name("sampler".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            // Core Audio and WinRT (media, notifications) for the whole life of the thread
            #[cfg(windows)]
            let _com = crate::platform::Com::mta();
            let mut s = Sampler {
                st: st.clone(),
                cpu: None,
                mem: None,
                net: None,
                gpu: None,
                disks: None,
                procs: None,
                media: None,
                ai: None,
                ai_cfg: None,
                audio: None,
                mem_top: MemTop::default(),
                reboot: None,
                games: Games::default(),
                status: Vec::new(),
                last: HashMap::new(),
                top: Value::Null,
            };
            let mut trim_check = Instant::now();
            loop {
                if !st.paused() {
                    if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.tick())) {
                        tracing::error!("sampler tick panicked: {e:?}");
                    }
                }
                // memory budget (spec §3.2): every 30 s, trim cold pages when the working set exceeds 12 MB
                if trim_check.elapsed() >= Duration::from_secs(30) {
                    trim_check = Instant::now();
                    if crate::platform::process_times().1 > TRIM_ABOVE {
                        crate::platform::trim_working_set();
                    }
                }
                std::thread::park_timeout(Duration::from_secs(1));
            }
        })
        .expect("sampler thread");
    st2.demand.set_sampler(h.thread().clone());
    h
}
