//! Touches of the phone → multi-touch of Windows on the monitor (spec 1.4 §5, checked in the probe of 08.12).
//!
//! Windows ignores synthetic touches unless (1) every injected frame carries the full set of contacts, (2) a contact
//! that lies still is repeated by «hold» frames about 60 times a second, (3) a tap lasts at least 40 ms. The logic
//! lives in [`Touch`] and talks to an [`Injector`]: the real one is `CreateSyntheticPointerDevice`, tests use a fake.

use super::proto::TouchKind;
use std::time::{Duration, Instant};

/// Hold frames: about 60 Hz.
pub const HOLD_EVERY: Duration = Duration::from_millis(16);
/// Shortest tap Windows takes.
pub const MIN_TAP: Duration = Duration::from_millis(40);
/// Contacts at once (`CreateSyntheticPointerDevice(PT_TOUCH, 10, …)`).
pub const MAX_CONTACTS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Down,
    Update,
    Up,
}

/// One contact of an injected frame (pixels of the virtual desktop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contact {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub phase: Phase,
}

pub trait Injector {
    /// One frame with all contacts; `false` — Windows refused it (logged by the caller, the touch goes on).
    fn inject(&mut self, frame: &[Contact]) -> bool;
}

/// Where the monitor is on the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// Shares 0..1 of the picture area → a pixel of the monitor (clamped to it).
pub fn to_pixel(a: Area, fx: f64, fy: f64) -> (i32, i32) {
    let px = ((fx * a.w as f64).floor() as i64).clamp(0, a.w.saturating_sub(1) as i64);
    let py = ((fy * a.h as f64).floor() as i64).clamp(0, a.h.saturating_sub(1) as i64);
    (a.x + px as i32, a.y + py as i32)
}

struct Active {
    id: u32,
    x: i32,
    y: i32,
    down_at: Instant,
    /// the phone lifted the finger before 40 ms: lift at this moment
    up_at: Option<Instant>,
}

pub struct Touch<I: Injector> {
    area: Area,
    inj: I,
    active: Vec<Active>,
    last: Option<Instant>,
    /// Windows is locked: touches are dropped
    pub paused: bool,
    pub failed: u64,
}

impl<I: Injector> Touch<I> {
    pub fn new(area: Area, inj: I) -> Touch<I> {
        Touch { area, inj, active: Vec::new(), last: None, paused: false, failed: 0 }
    }

    pub fn injector(&self) -> &I {
        &self.inj
    }

    pub fn active(&self) -> usize {
        self.active.len()
    }

    fn send(&mut self, now: Instant, changed: &[(u32, Phase)]) {
        if self.active.is_empty() {
            return;
        }
        let frame: Vec<Contact> = self
            .active
            .iter()
            .map(|a| Contact { id: a.id, x: a.x, y: a.y, phase: changed.iter().find(|(id, _)| *id == a.id).map(|c| c.1).unwrap_or(Phase::Update) })
            .collect();
        if !self.inj.inject(&frame) {
            self.failed += 1;
        }
        self.last = Some(now);
    }

    fn lift(&mut self, now: Instant, id: u32) {
        self.send(now, &[(id, Phase::Up)]);
        self.active.retain(|a| a.id != id);
    }

    /// A touch line of the phone.
    pub fn event(&mut self, now: Instant, kind: TouchKind, id: u32, fx: f64, fy: f64) {
        if self.paused {
            return;
        }
        self.tick(now);
        let (x, y) = to_pixel(self.area, fx, fy);
        match kind {
            TouchKind::Down => {
                if self.active.iter().any(|a| a.id == id) {
                    // a lost «up»: finish the old contact first
                    self.lift(now, id);
                }
                if self.active.len() >= MAX_CONTACTS {
                    return;
                }
                self.active.push(Active { id, x, y, down_at: now, up_at: None });
                self.send(now, &[(id, Phase::Down)]);
            }
            TouchKind::Move => {
                if let Some(a) = self.active.iter_mut().find(|a| a.id == id && a.up_at.is_none()) {
                    a.x = x;
                    a.y = y;
                    self.send(now, &[]);
                }
            }
            TouchKind::Up => {
                let Some(a) = self.active.iter_mut().find(|a| a.id == id && a.up_at.is_none()) else { return };
                a.x = x;
                a.y = y;
                let ends = a.down_at + MIN_TAP;
                if now < ends {
                    // too short: keep it down (hold frames go on) and lift at 40 ms
                    a.up_at = Some(ends);
                    self.send(now, &[]);
                } else {
                    self.send(now, &[]);
                    self.lift(now, id);
                }
            }
        }
    }

    /// Called often (every few ms): due lifts and hold frames.
    pub fn tick(&mut self, now: Instant) {
        let due: Vec<u32> = self.active.iter().filter(|a| a.up_at.is_some_and(|t| now >= t)).map(|a| a.id).collect();
        for id in due {
            self.lift(now, id);
        }
        if !self.active.is_empty() && self.last.is_none_or(|t| now.duration_since(t) >= HOLD_EVERY) {
            self.send(now, &[]);
        }
    }

    /// Lifts every finger (end of the mode, Windows locked).
    pub fn release_all(&mut self, now: Instant) {
        let ids: Vec<u32> = self.active.iter().map(|a| a.id).collect();
        for id in ids {
            self.lift(now, id);
        }
    }

    /// The screen was dragged elsewhere in the display settings: fingers on it are lifted where they were, the next
    /// touches land at the new place.
    pub fn move_to(&mut self, now: Instant, area: Area) {
        if area != self.area {
            self.release_all(now);
            self.area = area;
        }
    }

    /// When the next tick is needed (`None` — no finger is down).
    pub fn next_due(&self, now: Instant) -> Option<Duration> {
        if self.active.is_empty() {
            return None;
        }
        let hold = self.last.map(|t| (t + HOLD_EVERY).saturating_duration_since(now)).unwrap_or_default();
        let up = self.active.iter().filter_map(|a| a.up_at).map(|t| t.saturating_duration_since(now)).min();
        Some(up.map_or(hold, |u| u.min(hold)))
    }
}

/// The real injector: a synthetic touch device of Windows (gone with the value).
#[cfg(windows)]
pub struct WinInjector {
    dev: windows::Win32::UI::Controls::HSYNTHETICPOINTERDEVICE,
}

#[cfg(windows)]
// the handle is used only by the thread that owns the session, one at a time
unsafe impl Send for WinInjector {}

#[cfg(windows)]
impl WinInjector {
    pub fn new() -> Result<WinInjector, String> {
        use windows::Win32::UI::Controls::{CreateSyntheticPointerDevice, POINTER_FEEDBACK_DEFAULT};
        use windows::Win32::UI::WindowsAndMessaging::PT_TOUCH;
        let dev = unsafe { CreateSyntheticPointerDevice(PT_TOUCH, MAX_CONTACTS as u32, POINTER_FEEDBACK_DEFAULT) }.map_err(|e| format!("синтетическое касание: {e}"))?;
        Ok(WinInjector { dev })
    }
}

#[cfg(windows)]
impl Drop for WinInjector {
    fn drop(&mut self) {
        unsafe { windows::Win32::UI::Controls::DestroySyntheticPointerDevice(self.dev) };
    }
}

#[cfg(windows)]
impl Injector for WinInjector {
    fn inject(&mut self, frame: &[Contact]) -> bool {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::Controls::{POINTER_TYPE_INFO, POINTER_TYPE_INFO_0};
        use windows::Win32::UI::Input::Pointer::*;
        use windows::Win32::UI::WindowsAndMessaging::PT_TOUCH;
        let infos: Vec<POINTER_TYPE_INFO> = frame
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let mut flags = match c.phase {
                    Phase::Down => POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT,
                    Phase::Update => POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT,
                    Phase::Up => POINTER_FLAG_UP,
                };
                if k == 0 {
                    flags |= POINTER_FLAG_PRIMARY;
                }
                let mut ti = POINTER_TOUCH_INFO::default();
                ti.pointerInfo.pointerType = PT_TOUCH;
                ti.pointerInfo.pointerId = c.id;
                ti.pointerInfo.pointerFlags = flags;
                ti.pointerInfo.ptPixelLocation.x = c.x;
                ti.pointerInfo.ptPixelLocation.y = c.y;
                // CONTACTAREA | ORIENTATION | PRESSURE
                ti.touchMask = 0x1 | 0x2 | 0x4;
                ti.rcContact = RECT { left: c.x - 2, top: c.y - 2, right: c.x + 2, bottom: c.y + 2 };
                ti.orientation = 90;
                ti.pressure = 32000;
                POINTER_TYPE_INFO { r#type: PT_TOUCH, Anonymous: POINTER_TYPE_INFO_0 { touchInfo: ti } }
            })
            .collect();
        unsafe { InjectSyntheticPointerInput(self.dev, &infos) }.is_ok()
    }
}
