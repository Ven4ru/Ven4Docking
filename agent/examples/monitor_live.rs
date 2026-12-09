//! Test bench of the «Монитор» module without the panel: turns the mode on for an adb serial (no probe, no pairing),
//! prints the counters every second and turns it off after N seconds, on «← Панель» or a break.
//! Run in the user's session (capture and touch do not work from session 0):
//!   set VEN4DOCKING_ADB=C:\…\adb.exe
//!   monitor_live.exe <serial> [seconds=30] [log file]

#[cfg(windows)]
fn main() {
    use std::io::Write;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use ven4docking_agent::monitor::{live::Live, session, MonitorCfg, Stats};

    tracing_subscriber::fmt().with_ansi(false).with_writer(std::io::stderr).init();
    let args: Vec<String> = std::env::args().collect();
    let serial = args.get(1).cloned().expect("usage: monitor_live <serial> [seconds] [log]");
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(30);
    let log: Box<dyn Write + Send> = match args.get(3) {
        Some(p) => Box::new(std::fs::File::create(p).expect("log file")),
        None => Box::new(std::io::stdout()),
    };
    let log = Arc::new(std::sync::Mutex::new(log));
    let say = {
        let log = log.clone();
        move |s: String| {
            let mut l = log.lock().unwrap();
            let _ = writeln!(l, "{s}");
            let _ = l.flush();
        }
    };
    let stats = Arc::new(Stats::default());
    let stop = Arc::new(session::Stop::default());
    let (st2, stop2, say2) = (stats.clone(), stop.clone(), say.clone());
    let started = Instant::now();
    let watcher = std::thread::spawn(move || {
        while !stop2.requested() {
            std::thread::sleep(Duration::from_secs(1));
            say2(format!(
                "{:>3} s: {} к/с, {} кбит/с, кодер {:?}, захват→отправка {} мс",
                started.elapsed().as_secs(),
                st2.fps.load(Ordering::Relaxed),
                st2.kbps.load(Ordering::Relaxed),
                st2.encoder_name(),
                st2.latency_ms.load(Ordering::Relaxed)
            ));
            if started.elapsed() > Duration::from_secs(secs) {
                stop2.request("timeout");
            }
        }
    });
    let live = Live::new(&serial, MonitorCfg { blocked: vec![], debug_overlay: true }, stats);
    // serial "fake:<video port>:<control port>" — a phone stand-in on this PC, no adb at all
    let fake: Option<(u16, u16)> = serial.strip_prefix("fake:").and_then(|p| {
        let mut it = p.split(':').filter_map(|x| x.parse().ok());
        Some((it.next()?, it.next()?))
    });
    let mut steps: Box<dyn session::Steps> = match fake {
        Some(ports) => {
            // the stand-in shows the first half in `hello` / `video` and expects `auth <second half>` (spec §10)
            say(format!("ключ сеанса для подставного телефона: {}", live.key_extra()));
            Box::new(NoAdb(live, ports))
        }
        None => Box::new(live),
    };
    let t0 = Instant::now();
    let out = session::run(steps.as_mut(), &stop, &mut |h, r| {
        say(format!("включён за {} мс: телефон {}×{} dpi {}, экран {}×{} в ({},{})", t0.elapsed().as_millis(), h.w, h.h, h.dpi, r.w, r.h, r.x, r.y))
    });
    drop(steps);
    stop.request("end");
    let _ = watcher.join();
    say(format!("итог: {out:?}; экран драйвера на рабочем столе: {:?}", ven4docking_agent::monitor::vdisplay::find().map(|s| s.attached)));
}

/// The real steps without adb: the phone's ports are local ports of a stand-in.
#[cfg(windows)]
struct NoAdb(ven4docking_agent::monitor::live::Live, (u16, u16));

#[cfg(windows)]
impl ven4docking_agent::monitor::session::Steps for NoAdb {
    fn forward(&mut self, remote: u16) -> Result<u16, String> {
        Ok(if remote == ven4docking_agent::monitor::proto::VIDEO_PORT { self.1 .0 } else { self.1 .1 })
    }
    fn start_activity(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn connect_control(&mut self, p: u16) -> Result<ven4docking_agent::monitor::session::Hello, String> {
        self.0.connect_control(p)
    }
    fn attach_display(&mut self, w: u32, h: u32) -> Result<ven4docking_agent::monitor::vdisplay::Rect, String> {
        self.0.attach_display(w, h)
    }
    fn keep_awake(&mut self, on: bool) {
        self.0.keep_awake(on)
    }
    fn create_touch(&mut self, a: ven4docking_agent::monitor::vdisplay::Rect) -> Result<(), String> {
        self.0.create_touch(a)
    }
    fn start_video(&mut self, p: u16, a: ven4docking_agent::monitor::vdisplay::Rect) -> Result<(), String> {
        self.0.start_video(p, a)
    }
    fn run(&mut self, s: &ven4docking_agent::monitor::session::Stop) -> String {
        self.0.run(s)
    }
    fn stop_video(&mut self) {
        self.0.stop_video()
    }
    fn close_control(&mut self, r: &str) {
        self.0.close_control(r)
    }
    fn remove_forward(&mut self, _l: u16) {}
    fn detach_display(&mut self) {
        self.0.detach_display()
    }
    fn remove_touch(&mut self) {
        self.0.remove_touch()
    }
}

#[cfg(not(windows))]
fn main() {}
