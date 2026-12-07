//! The real steps of a session (Windows): adb, the driver's screen, capture → H.264 → video channel, touches from the
//! control channel. Runs on the session thread; the control channel has its own thread (touches and hold frames).

use super::adb;
use super::capture::{now_100ns, Capture};
use super::encode::{ensure_params, Converter, Encoded, Encoder, Gpu, Params, HW_TRIES};
use super::proto::{self, PhoneMsg};
use super::session::{Hello, Steps, Stop};
use super::touch::{Area, Touch, WinInjector};
use super::vdisplay::{self, Rect};
use super::{MonitorCfg, Stats};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// From the start of the monitor screen to its `hello`.
const HELLO_WAIT: Duration = Duration::from_secs(10);
/// From `hello` to the video channel being accepted.
const VIDEO_WAIT: Duration = Duration::from_secs(5);

struct Shared {
    /// the phone ended it (`exit`, channel closed)
    end: Stop,
    key: AtomicBool,
    locked: AtomicBool,
}

struct Video {
    gpu: Gpu,
    cap: Capture,
    conv: Converter,
    enc: Encoder,
    sock: TcpStream,
    params: Params,
    hw_failures: u32,
    size: (u32, u32),
}

pub struct Live {
    serial: String,
    cfg: MonitorCfg,
    stats: Arc<Stats>,
    shared: Arc<Shared>,
    control: Option<TcpStream>,
    control_thread: Option<std::thread::JoinHandle<()>>,
    touch: Option<WinInjector>,
    video: Option<Video>,
    com: bool,
}

impl Live {
    pub fn new(serial: &str, cfg: MonitorCfg, stats: Arc<Stats>) -> Live {
        // COM (MTA) for capture and Media Foundation on this (session) thread
        let com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) }.is_ok();
        let _ = crate::camera::mf::startup();
        Live {
            serial: serial.to_string(),
            cfg,
            stats,
            shared: Arc::new(Shared { end: Stop::default(), key: AtomicBool::new(false), locked: AtomicBool::new(false) }),
            control: None,
            control_thread: None,
            touch: None,
            video: None,
            com,
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.video = None;
        crate::camera::mf::shutdown();
        if self.com {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

fn local(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// Windows shows the lock screen (the input desktop is not ours).
fn is_locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP};
    match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) } {
        Ok(d) => {
            let _ = unsafe { CloseDesktop(d) };
            false
        }
        Err(_) => true,
    }
}

/// Waits for `hello` on a fresh connection; `Ok(None)` — adb closed it (the screen does not listen yet).
fn try_hello(port: u16, until: Instant) -> Result<Option<(TcpStream, Hello)>, String> {
    let Ok(s) = TcpStream::connect_timeout(&local(port), Duration::from_secs(2)) else { return Ok(None) };
    let _ = s.set_nodelay(true);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
    let mut r = &s;
    while Instant::now() < until {
        match r.read(&mut chunk) {
            Ok(0) => return Ok(None),
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                for l in proto::take_lines(&mut buf) {
                    if let Some(PhoneMsg::Hello { w, h, dpi }) = proto::parse_line(&l) {
                        return Ok(Some((s, Hello { w, h, dpi })));
                    }
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return Ok(None),
        }
    }
    Err("экран монитора на телефоне не ответил".into())
}

/// The control thread: touches with hold frames, `key`, `exit`; ends when the channel closes.
fn control_loop(sock: TcpStream, mut touch: Touch<WinInjector>, shared: Arc<Shared>) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut r = &sock;
    loop {
        let now = Instant::now();
        let wait = touch.next_due(now).unwrap_or(Duration::from_millis(100)).max(Duration::from_millis(1));
        let _ = sock.set_read_timeout(Some(wait));
        match r.read(&mut chunk) {
            Ok(0) => {
                shared.end.request("phone");
                break;
            }
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                for l in proto::take_lines(&mut buf) {
                    match proto::parse_line(&l) {
                        Some(PhoneMsg::Touch { kind, id, x, y, .. }) => touch.event(Instant::now(), kind, id, x, y),
                        Some(PhoneMsg::Key) => shared.key.store(true, Ordering::Relaxed),
                        Some(PhoneMsg::Exit) => shared.end.request("exit"),
                        _ => {}
                    }
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => {
                shared.end.request("phone");
                break;
            }
        }
        let locked = shared.locked.load(Ordering::Relaxed);
        if locked && !touch.paused {
            touch.release_all(Instant::now());
        }
        touch.paused = locked;
        touch.tick(Instant::now());
    }
    touch.release_all(Instant::now());
    if touch.failed > 0 {
        tracing::info!("monitor: {} touch frames refused by Windows", touch.failed);
    }
}

impl Video {
    fn open(port: u16, area: Rect) -> Result<Video, String> {
        let gpu = Gpu::new().map_err(|e| format!("видеокарта: {e}"))?;
        let hmon = vdisplay::hmonitor(area).ok_or("экран монитора не найден")?;
        let cap = Capture::new(&gpu.device, hmon).map_err(|e| format!("захват экрана: {e}"))?;
        let (w, h) = (area.w, area.h);
        let conv = Converter::new(&gpu, w, h).map_err(|e| format!("преобразование кадра: {e}"))?;
        let enc = Encoder::new(&gpu, w, h, 0).map_err(|e| format!("кодер H.264: {e}"))?;
        tracing::info!("monitor: encoder «{}» ({})", enc.name(), if enc.hardware() { "hardware" } else { "software" });
        let until = Instant::now() + VIDEO_WAIT;
        let sock = loop {
            if let Ok(s) = TcpStream::connect_timeout(&local(port), Duration::from_secs(2)) {
                let _ = s.set_nodelay(true);
                let mut w8 = &s;
                if w8.write_all(&proto::header(w, h)).is_ok() {
                    // adb takes the connection even when the phone does not listen yet, then closes it
                    let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
                    let mut one = [0u8; 1];
                    let mut r = &s;
                    match r.read(&mut one) {
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break s,
                        _ => {}
                    }
                }
            }
            if Instant::now() > until {
                return Err("телефон не принял видео".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let _ = sock.set_write_timeout(Some(Duration::from_secs(3)));
        Ok(Video { gpu, cap, conv, enc, sock, params: Params::default(), hw_failures: 0, size: (w, h) })
    }

    /// The encoder failed: a new one (software after three hardware failures).
    fn renew(&mut self, e: windows::core::Error) -> Result<(), String> {
        let was_hw = self.enc.hardware();
        tracing::warn!("monitor: encoder error: {e}");
        if !was_hw {
            return Err("кодер H.264 сбился".into());
        }
        self.hw_failures += 1;
        self.enc = Encoder::new(&self.gpu, self.size.0, self.size.1, self.hw_failures).map_err(|e| format!("кодер H.264: {e}"))?;
        if self.hw_failures >= HW_TRIES {
            tracing::warn!("monitor: hardware encoder failed {HW_TRIES} times, software from now on");
        }
        Ok(())
    }
}

impl Steps for Live {
    fn forward(&mut self, remote: u16) -> Result<u16, String> {
        adb::forward(&self.serial, remote)
    }

    fn start_activity(&mut self) -> Result<(), String> {
        adb::start_monitor_activity(&self.serial)
    }

    fn connect_control(&mut self, port: u16) -> Result<Hello, String> {
        let until = Instant::now() + HELLO_WAIT;
        loop {
            if let Some((s, h)) = try_hello(port, until)? {
                let mut w = &s;
                let _ = w.write_all(proto::debug_line(self.cfg.debug_overlay).as_bytes());
                self.control = Some(s);
                return Ok(h);
            }
            if Instant::now() > until {
                return Err("экран монитора на телефоне не открылся".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn attach_display(&mut self, w: u32, h: u32) -> Result<Rect, String> {
        vdisplay::attach_monitor(w, h).map(|(_, r)| r)
    }

    fn keep_awake(&mut self, on: bool) {
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
        let f = if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
        unsafe { SetThreadExecutionState(f) };
    }

    fn create_touch(&mut self, area: Rect) -> Result<(), String> {
        let inj = WinInjector::new()?;
        let sock = self.control.as_ref().ok_or("нет канала управления")?.try_clone().map_err(|e| e.to_string())?;
        let touch = Touch::new(Area { x: area.x, y: area.y, w: area.w, h: area.h }, inj);
        let shared = self.shared.clone();
        let t = std::thread::Builder::new().name("monitor-touch".into()).spawn(move || control_loop(sock, touch, shared)).map_err(|e| e.to_string())?;
        self.control_thread = Some(t);
        Ok(())
    }

    fn start_video(&mut self, port: u16, area: Rect) -> Result<(), String> {
        let v = Video::open(port, area)?;
        self.stats.encoder.store(if v.enc.hardware() { 1 } else { 2 }, Ordering::Relaxed);
        self.video = Some(v);
        Ok(())
    }

    fn run(&mut self, stop: &Stop) -> String {
        let Some(v) = self.video.as_mut() else { return "error".into() };
        let mut out: Vec<Encoded> = Vec::new();
        let mut pending: Option<(windows::Win32::Graphics::Direct3D11::ID3D11Texture2D, i64)> = None;
        let mut first = true;
        let mut locked = false;
        let mut lock_check = Instant::now() - Duration::from_secs(1);
        let mut last_push = Instant::now() - Duration::from_secs(1);
        let (mut frames, mut bytes, mut lat_sum, mut lat_n) = (0u32, 0u64, 0i64, 0i64);
        let mut second = Instant::now();
        loop {
            if stop.requested() {
                return stop.reason().unwrap_or_else(|| "stop".into());
            }
            if self.shared.end.requested() {
                return self.shared.end.reason().unwrap_or_else(|| "phone".into());
            }
            let now = Instant::now();
            if now.duration_since(lock_check) >= Duration::from_millis(500) {
                lock_check = now;
                let l = is_locked();
                if l != locked {
                    locked = l;
                    self.shared.locked.store(l, Ordering::Relaxed);
                    tracing::info!("monitor: Windows {}", if l { "locked" } else { "unlocked" });
                    if (&v.sock).write_all(&proto::locked(l)).is_err() {
                        return "video".into();
                    }
                    if !l {
                        first = true;
                    }
                }
            }
            if let Err(e) = v.enc.poll(&mut out) {
                if let Err(m) = v.renew(e) {
                    return m;
                }
                first = true;
            }
            for e in out.drain(..) {
                let data = ensure_params(e.data, &mut v.params);
                let Some(msg) = proto::frame((e.time_100ns / 10).max(0) as u64, &data) else { return "frame_too_big".into() };
                if (&v.sock).write_all(&msg).is_err() {
                    return "video".into();
                }
                frames += 1;
                bytes += msg.len() as u64;
                lat_sum += (now_100ns() - e.time_100ns) / 10_000;
                lat_n += 1;
            }
            if second.elapsed() >= Duration::from_secs(1) {
                self.stats.fps.store(frames, Ordering::Relaxed);
                self.stats.kbps.store((bytes * 8 / 1000) as u32, Ordering::Relaxed);
                if lat_n > 0 {
                    self.stats.latency_ms.store((lat_sum / lat_n).max(0) as u32, Ordering::Relaxed);
                }
                self.stats.encoder.store(if v.enc.hardware() { 1 } else { 2 }, Ordering::Relaxed);
                (frames, bytes, lat_sum, lat_n) = (0, 0, 0, 0);
                second = Instant::now();
            }
            // the newest picture, converted right away (an older one not encoded yet is skipped)
            let wait = if v.enc.pending() || pending.is_some() { Duration::from_millis(1) } else { Duration::from_millis(50) };
            if v.cap.wait(wait) {
                match v.cap.latest() {
                    Ok(Some(shot)) if shot.size.0 >= v.size.0 && shot.size.1 >= v.size.1 => match v.conv.convert(&v.gpu, &shot.texture) {
                        Ok(t) => pending = Some((t, shot.time_100ns)),
                        Err(e) => tracing::info!("monitor: convert: {e}"),
                    },
                    Ok(_) => {}
                    Err(e) => tracing::info!("monitor: capture: {e}"),
                }
            }
            let key_req = self.shared.key.swap(false, Ordering::Relaxed);
            if key_req && pending.is_none() {
                // a still screen: send the last picture again as a key frame
                if let Some(t) = v.conv.last.clone() {
                    pending = Some((t, now_100ns()));
                }
            }
            let key = first || key_req;
            let gap = Duration::from_millis(1000 / v.enc.fps() as u64);
            if pending.is_some() && v.enc.ready() && (v.enc.hardware() || last_push.elapsed() >= gap) {
                let (t, time) = pending.take().unwrap();
                match v.enc.push(&v.gpu, &t, time, key, &mut out) {
                    Ok(()) => {
                        first = false;
                        last_push = Instant::now();
                    }
                    Err(e) => {
                        if let Err(m) = v.renew(e) {
                            return m;
                        }
                        first = true;
                    }
                }
            } else if key_req {
                self.shared.key.store(true, Ordering::Relaxed);
            }
            if pending.is_some() && !v.enc.ready() && !v.enc.pending() {
                // waiting for the encoder to ask for input
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    fn stop_video(&mut self) {
        if let Some(v) = self.video.take() {
            let _ = v.sock.shutdown(Shutdown::Both);
        }
        self.stats.fps.store(0, Ordering::Relaxed);
    }

    fn close_control(&mut self, reason: &str) {
        if let Some(s) = self.control.take() {
            let mut w = &s;
            let _ = w.write_all(proto::bye(reason).as_bytes());
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    fn remove_forward(&mut self, local: u16) {
        if let Err(e) = adb::forward_remove(&self.serial, local) {
            tracing::info!("monitor: {e}");
        }
    }

    fn detach_display(&mut self) {
        if let Err(e) = vdisplay::detach_if_attached() {
            tracing::warn!("monitor: detaching the virtual screen: {e}");
        }
    }

    fn remove_touch(&mut self) {
        // the control channel is closed by now: the thread lifts every finger and removes the device
        if let Some(t) = self.control_thread.take() {
            let _ = t.join();
        }
        self.touch = None;
    }
}
