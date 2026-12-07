//! Order of turning the monitor mode on and off (spec 1.4 §6.2, §6.4). The steps themselves are behind [`Steps`]
//! (the real ones — `live.rs`, tests — fakes that fail at any step), so the order and the clean-up are checked
//! without a phone or a driver.
//!
//! On: `adb forward` video and control → `am start` of the monitor screen → control channel and `hello` →
//! monitor (driver screen attached) → display kept on → synthetic touch device → capture, encoder, video channel.
//! Off, for any reason and even after a failed step: capture and encoder → channels (`bye`) → `adb forward --remove`
//! → driver screen detached → display may sleep again → touch device removed. Every step of the clean-up runs on its
//! own; its errors only go to the journal.

use super::proto::{CONTROL_PORT, VIDEO_PORT};
use super::vdisplay::Rect;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// What the phone said in `hello`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hello {
    pub w: u32,
    pub h: u32,
    pub dpi: u32,
}

pub trait Steps {
    /// `adb forward tcp:0 tcp:<remote>` → the PC port.
    fn forward(&mut self, remote: u16) -> Result<u16, String>;
    fn start_activity(&mut self) -> Result<(), String>;
    /// Connects to the control channel and waits for `hello`.
    fn connect_control(&mut self, port: u16) -> Result<Hello, String>;
    /// Attaches the driver's screen with `w×h` (already rounded) and returns where it is.
    fn attach_display(&mut self, w: u32, h: u32) -> Result<Rect, String>;
    fn keep_awake(&mut self, on: bool);
    fn create_touch(&mut self, area: Rect) -> Result<(), String>;
    /// Capture, encoder, video channel and its header.
    fn start_video(&mut self, port: u16, area: Rect) -> Result<(), String>;
    /// The running mode until `stop` or a break; returns the reason it ended.
    fn run(&mut self, stop: &Stop) -> String;

    fn stop_video(&mut self);
    fn close_control(&mut self, reason: &str);
    fn remove_forward(&mut self, local: u16);
    fn detach_display(&mut self);
    fn remove_touch(&mut self);
}

/// Stop request shared with the agent (API, editor, cable pulled, agent exit).
#[derive(Default)]
pub struct Stop {
    flag: AtomicBool,
    reason: Mutex<Option<String>>,
}

impl Stop {
    pub fn request(&self, reason: &str) {
        let mut r = self.reason.lock().unwrap();
        if r.is_none() {
            *r = Some(reason.to_string());
        }
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn requested(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub fn reason(&self) -> Option<String> {
        self.reason.lock().unwrap().clone()
    }
}

/// What was done, for the clean-up.
#[derive(Default, Debug)]
struct Done {
    forwards: Vec<u16>,
    control: bool,
    display: bool,
    awake: bool,
    touch: bool,
    video: bool,
}

/// How the mode ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// it ran and ended for this reason (`exit`, `stop`, `usb`, `video`, …)
    Ended(String),
    /// a step of turning on failed
    Failed(String),
}

/// Turns the mode on, runs it and turns it off. `on_running` is called once everything is up.
pub fn run(steps: &mut dyn Steps, stop: &Stop, on_running: &mut dyn FnMut(Hello, Rect)) -> Outcome {
    let mut done = Done::default();
    let r = start(steps, stop, &mut done);
    let outcome = match r {
        Ok((hello, area)) => {
            on_running(hello, area);
            Outcome::Ended(steps.run(stop))
        }
        Err(e) => Outcome::Failed(e),
    };
    let reason = match &outcome {
        Outcome::Ended(r) => r.clone(),
        Outcome::Failed(_) => "error".to_string(),
    };
    cleanup(steps, &done, &reason);
    outcome
}

fn check(stop: &Stop) -> Result<(), String> {
    if stop.requested() {
        Err(format!("остановлено ({})", stop.reason().unwrap_or_default()))
    } else {
        Ok(())
    }
}

fn start(steps: &mut dyn Steps, stop: &Stop, done: &mut Done) -> Result<(Hello, Rect), String> {
    let video = steps.forward(VIDEO_PORT)?;
    done.forwards.push(video);
    let control = steps.forward(CONTROL_PORT)?;
    done.forwards.push(control);
    check(stop)?;
    steps.start_activity()?;
    check(stop)?;
    done.control = true;
    let hello = steps.connect_control(control)?;
    check(stop)?;
    let (w, h) = super::proto::monitor_size(hello.w, hello.h);
    if w < 320 || h < 200 {
        return Err(format!("слишком маленький экран телефона: {}×{}", hello.w, hello.h));
    }
    done.display = true;
    let area = steps.attach_display(w, h)?;
    check(stop)?;
    steps.keep_awake(true);
    done.awake = true;
    done.touch = true;
    steps.create_touch(area)?;
    check(stop)?;
    done.video = true;
    steps.start_video(video, area)?;
    check(stop)?;
    Ok((hello, area))
}

fn cleanup(steps: &mut dyn Steps, done: &Done, reason: &str) {
    if done.video {
        steps.stop_video();
    }
    if done.control {
        steps.close_control(reason);
    }
    for &p in done.forwards.iter().rev() {
        steps.remove_forward(p);
    }
    if done.display {
        steps.detach_display();
    }
    if done.awake {
        steps.keep_awake(false);
    }
    if done.touch {
        steps.remove_touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records calls; fails at the step named `fail`.
    struct Fake {
        fail: Option<&'static str>,
        log: Vec<String>,
        held: std::collections::BTreeSet<&'static str>,
    }

    impl Fake {
        fn new(fail: Option<&'static str>) -> Fake {
            Fake { fail, log: Vec::new(), held: Default::default() }
        }
        fn step(&mut self, name: &'static str, holds: Option<&'static str>) -> Result<(), String> {
            self.log.push(name.to_string());
            if let Some(h) = holds {
                // a failing step may have taken a part of its resource (a reloaded driver, a half-built encoder)
                self.held.insert(h);
            }
            if self.fail == Some(name) {
                return Err(format!("{name} failed"));
            }
            Ok(())
        }
        fn free(&mut self, name: &'static str, res: &'static str) {
            self.log.push(name.to_string());
            self.held.remove(res);
        }
    }

    impl Steps for Fake {
        fn forward(&mut self, remote: u16) -> Result<u16, String> {
            let name = if remote == VIDEO_PORT { "forward_video" } else { "forward_control" };
            self.step(name, None)?;
            self.held.insert(if remote == VIDEO_PORT { "fwd_v" } else { "fwd_c" });
            Ok(if remote == VIDEO_PORT { 5001 } else { 5002 })
        }
        fn start_activity(&mut self) -> Result<(), String> {
            self.step("start_activity", None)
        }
        fn connect_control(&mut self, port: u16) -> Result<Hello, String> {
            assert_eq!(port, 5002);
            self.step("connect_control", Some("control"))?;
            Ok(Hello { w: 1600, h: 720, dpi: 320 })
        }
        fn attach_display(&mut self, w: u32, h: u32) -> Result<Rect, String> {
            assert_eq!((w, h), (1600, 720));
            self.step("attach_display", Some("display"))?;
            Ok(Rect { x: 1920, y: 0, w, h })
        }
        fn keep_awake(&mut self, on: bool) {
            if on {
                self.log.push("awake_on".into());
                self.held.insert("awake");
            } else {
                self.free("awake_off", "awake");
            }
        }
        fn create_touch(&mut self, _area: Rect) -> Result<(), String> {
            self.step("create_touch", Some("touch"))
        }
        fn start_video(&mut self, port: u16, _area: Rect) -> Result<(), String> {
            assert_eq!(port, 5001);
            self.step("start_video", Some("video"))
        }
        fn run(&mut self, stop: &Stop) -> String {
            self.log.push("run".into());
            stop.reason().unwrap_or_else(|| "exit".into())
        }
        fn stop_video(&mut self) {
            self.free("stop_video", "video");
        }
        fn close_control(&mut self, reason: &str) {
            self.log.push(format!("close_control:{reason}"));
            self.held.remove("control");
        }
        fn remove_forward(&mut self, local: u16) {
            self.free(if local == 5001 { "unforward_video" } else { "unforward_control" }, if local == 5001 { "fwd_v" } else { "fwd_c" });
        }
        fn detach_display(&mut self) {
            self.free("detach_display", "display");
        }
        fn remove_touch(&mut self) {
            self.free("remove_touch", "touch");
        }
    }

    const ON: [&str; 8] = ["forward_video", "forward_control", "start_activity", "connect_control", "attach_display", "awake_on", "create_touch", "start_video"];

    #[test]
    fn full_run_order() {
        let mut f = Fake::new(None);
        let stop = Stop::default();
        let mut up = 0;
        let o = run(&mut f, &stop, &mut |h, a| {
            up += 1;
            assert_eq!(h.w, 1600);
            assert_eq!(a.x, 1920);
        });
        assert_eq!(o, Outcome::Ended("exit".into()));
        assert_eq!(up, 1);
        let mut want: Vec<String> = ON.iter().map(|s| s.to_string()).collect();
        want.push("run".into());
        for s in ["stop_video", "close_control:exit", "unforward_control", "unforward_video", "detach_display", "awake_off", "remove_touch"] {
            want.push(s.into());
        }
        assert_eq!(f.log, want);
        assert!(f.held.is_empty(), "left: {:?}", f.held);
    }

    #[test]
    fn failure_at_every_step_cleans_everything() {
        for (i, step) in ON.iter().enumerate() {
            if *step == "awake_on" {
                continue;
            }
            let mut f = Fake::new(Some(step));
            let stop = Stop::default();
            let o = run(&mut f, &stop, &mut |_, _| panic!("must not run"));
            assert!(matches!(o, Outcome::Failed(ref e) if e.contains(step)), "{step}: {o:?}");
            assert!(f.held.is_empty(), "after failing {step}: left {:?}", f.held);
            assert!(!f.log.contains(&"run".to_string()));
            // nothing after the failed step was started
            for later in &ON[i + 1..] {
                assert!(!f.log.contains(&later.to_string()), "{later} after failing {step}");
            }
            // the clean-up keeps its order
            let pos = |s: &str| f.log.iter().position(|x| x.starts_with(s));
            let order = ["stop_video", "close_control", "unforward_control", "unforward_video", "detach_display", "awake_off", "remove_touch"];
            let seen: Vec<usize> = order.iter().filter_map(|s| pos(s)).collect();
            assert!(seen.windows(2).all(|w| w[0] < w[1]), "{step}: {:?}", f.log);
        }
    }

    #[test]
    fn stop_during_start_cleans_up() {
        struct StopAt<'a>(Fake, &'a Stop);
        impl Steps for StopAt<'_> {
            fn forward(&mut self, r: u16) -> Result<u16, String> {
                self.0.forward(r)
            }
            fn start_activity(&mut self) -> Result<(), String> {
                self.0.start_activity()
            }
            fn connect_control(&mut self, p: u16) -> Result<Hello, String> {
                let h = self.0.connect_control(p);
                // the cable is pulled while the phone says hello
                self.1.request("usb");
                h
            }
            fn attach_display(&mut self, w: u32, h: u32) -> Result<Rect, String> {
                self.0.attach_display(w, h)
            }
            fn keep_awake(&mut self, on: bool) {
                self.0.keep_awake(on)
            }
            fn create_touch(&mut self, a: Rect) -> Result<(), String> {
                self.0.create_touch(a)
            }
            fn start_video(&mut self, p: u16, a: Rect) -> Result<(), String> {
                self.0.start_video(p, a)
            }
            fn run(&mut self, s: &Stop) -> String {
                self.0.run(s)
            }
            fn stop_video(&mut self) {
                self.0.stop_video()
            }
            fn close_control(&mut self, r: &str) {
                self.0.close_control(r)
            }
            fn remove_forward(&mut self, l: u16) {
                self.0.remove_forward(l)
            }
            fn detach_display(&mut self) {
                self.0.detach_display()
            }
            fn remove_touch(&mut self) {
                self.0.remove_touch()
            }
        }
        let stop = Stop::default();
        let mut s = StopAt(Fake::new(None), &stop);
        let o = run(&mut s, &stop, &mut |_, _| panic!("must not run"));
        assert!(matches!(o, Outcome::Failed(ref e) if e.contains("usb")), "{o:?}");
        assert!(!s.0.log.contains(&"attach_display".to_string()));
        assert!(s.0.held.is_empty(), "{:?}", s.0.held);
    }

    #[test]
    fn stop_reason_is_kept_first() {
        let s = Stop::default();
        s.request("usb");
        s.request("stop");
        assert!(s.requested());
        assert_eq!(s.reason().as_deref(), Some("usb"));
    }
}
