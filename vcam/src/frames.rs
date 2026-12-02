//! Shared memory between the agent (writer, user session) and this DLL (reader, Frame Server, session 0).
//!
//! The agent creates the objects in its own session namespace (`Local\…`: creating a file mapping in
//! `Global\` needs SeCreateGlobalPrivilege, which a normal user does not have). The DLL reaches them through
//! `Session\<id>\…`; DACL: the user — full access, LocalService — read (mapping), wait (frame event),
//! signal (pull event). The layout below must match agent/src/camera/shm.rs.
//!
//! Mapping `Ven4DockingVcam`, `MAP_SIZE` bytes:
//!   header (64): 0 magic u32 · 4 version u32 · 8 latest slot u32 (u32::MAX — none) · 12 active u32 ·
//!                16 frame counter u64 · 24 GetTickCount64 of the last frame u64
//!   3 slots, each: 64-byte slot header (0 seq u64, odd while being written · 8 width u32 · 12 height u32)
//!                  + NV12 data, width×height ≤ 1280×720 (rows packed, stride = width).
//! Event `Ven4DockingVcamFrame` (auto-reset) — set by the agent after each frame.
//! Event `Ven4DockingVcamPull` (auto-reset) — set by the DLL after each delivered sample (consumer alive).

use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS};
use windows::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE};
use windows_core::PCWSTR;

pub const MAP_NAME: &str = "Ven4DockingVcam";
pub const FRAME_EVENT: &str = "Ven4DockingVcamFrame";
pub const PULL_EVENT: &str = "Ven4DockingVcamPull";
pub const MAGIC: u32 = 0x4344_3456; // "V4DC"
pub const VERSION: u32 = 1;
pub const MAX_PIXELS: usize = 1280 * 720;
pub const HEADER: usize = 64;
pub const SLOT_HEADER: usize = 64;
pub const SLOT_DATA: usize = MAX_PIXELS * 3 / 2;
pub const SLOTS: usize = 3;
pub const MAP_SIZE: usize = HEADER + SLOTS * (SLOT_HEADER + SLOT_DATA);
/// A frame older than this is not shown (agent stalled or the phone stopped).
pub const FRESH_MS: u64 = 1500;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Mapping {
    map: HANDLE,
    view: *mut u8,
    frame_ev: Option<HANDLE>,
    pull_ev: Option<HANDLE>,
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.view as _ });
            let _ = CloseHandle(self.map);
            if let Some(h) = self.frame_ev {
                let _ = CloseHandle(h);
            }
            if let Some(h) = self.pull_ev {
                let _ = CloseHandle(h);
            }
        }
    }
}

fn open_in(prefix: &str) -> Option<Mapping> {
    let name = wide(&format!("{prefix}{MAP_NAME}"));
    let map = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(name.as_ptr())) }.ok()?;
    let view = unsafe { MapViewOfFile(map, FILE_MAP_READ, 0, 0, MAP_SIZE) };
    if view.Value.is_null() {
        unsafe {
            let _ = CloseHandle(map);
        }
        return None;
    }
    let p = view.Value as *mut u8;
    let ok = unsafe { *(p as *const u32) == MAGIC && *(p.add(4) as *const u32) == VERSION };
    let fe = wide(&format!("{prefix}{FRAME_EVENT}"));
    let pe = wide(&format!("{prefix}{PULL_EVENT}"));
    let m = Mapping {
        map,
        view: p,
        frame_ev: unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(fe.as_ptr())) }.ok(),
        pull_ev: unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(pe.as_ptr())) }.ok(),
    };
    if !ok {
        return None;
    }
    crate::trace::log(&format!("opened {prefix}{MAP_NAME}"));
    Some(m)
}

/// Reads the latest frame from the agent's shared memory, reopening it when the agent comes and goes.
pub struct Reader {
    m: Option<Mapping>,
    next_try: u64,
    stale_since: u64,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Reader {
    pub fn new() -> Self {
        Reader { m: None, next_try: 0, stale_since: 0 }
    }

    pub fn close(&mut self) {
        self.m = None;
    }

    fn ensure(&mut self, now: u64) {
        if self.m.is_some() || now < self.next_try {
            return;
        }
        self.next_try = now + 1000;
        let console = unsafe { WTSGetActiveConsoleSessionId() };
        let mut prefixes = vec!["Global\\".to_string()];
        if console != u32::MAX {
            prefixes.push(format!("Session\\{console}\\"));
        }
        prefixes.extend((1..=8u32).filter(|&s| s != console).map(|s| format!("Session\\{s}\\")));
        // the DLL's own namespace (tests and a writer in the same session)
        prefixes.push(String::new());
        for p in prefixes {
            if let Some(m) = open_in(&p) {
                self.m = Some(m);
                self.stale_since = now;
                return;
            }
        }
    }

    /// Copies the newest fresh frame into `out`; returns its size.
    pub fn read(&mut self, out: &mut Vec<u8>) -> Option<(u32, u32)> {
        let now = unsafe { GetTickCount64() };
        self.ensure(now);
        let m = self.m.as_ref()?;
        let res = unsafe { read_frame(m.view, now, out) };
        if res.is_some() {
            self.stale_since = now;
        } else if now.saturating_sub(self.stale_since) > 3000 {
            // the agent may have restarted (maybe in another session): look again
            self.m = None;
        }
        res
    }

    /// Waits for the agent's «new frame» event (or just sleeps without it).
    pub fn wait(&self, d: Duration) {
        match self.m.as_ref().and_then(|m| m.frame_ev) {
            Some(h) => unsafe {
                WaitForSingleObject(h, d.as_millis() as u32);
            },
            None => std::thread::sleep(d),
        }
    }

    pub fn notify_pull(&self) {
        if let Some(h) = self.m.as_ref().and_then(|m| m.pull_ev) {
            unsafe {
                let _ = SetEvent(h);
            }
        }
    }
}

/// # Safety
/// `view` points to a mapping of `MAP_SIZE` bytes.
pub unsafe fn read_frame(view: *const u8, now: u64, out: &mut Vec<u8>) -> Option<(u32, u32)> {
    let active = (*(view.add(12) as *const AtomicU32)).load(Ordering::Acquire);
    if active == 0 {
        return None;
    }
    let tick = (*(view.add(24) as *const AtomicU64)).load(Ordering::Acquire);
    if now.saturating_sub(tick) > FRESH_MS {
        return None;
    }
    let slot = (*(view.add(8) as *const AtomicU32)).load(Ordering::Acquire) as usize;
    if slot >= SLOTS {
        return None;
    }
    let base = view.add(HEADER + slot * (SLOT_HEADER + SLOT_DATA));
    let seq = &*(base as *const AtomicU64);
    let s1 = seq.load(Ordering::Acquire);
    if s1 & 1 == 1 {
        return None;
    }
    let w = *(base.add(8) as *const u32);
    let h = *(base.add(12) as *const u32);
    if w == 0 || h == 0 || w % 2 == 1 || h % 2 == 1 || (w as usize) * (h as usize) > MAX_PIXELS {
        return None;
    }
    let len = w as usize * h as usize * 3 / 2;
    out.resize(len, 0);
    std::ptr::copy_nonoverlapping(base.add(SLOT_HEADER), out.as_mut_ptr(), len);
    fence(Ordering::Acquire);
    if seq.load(Ordering::Acquire) != s1 {
        return None;
    }
    Some((w, h))
}

/// Builds the picture for each requested sample.
pub struct Producer {
    reader: Reader,
    last: Option<Instant>,
    src: Vec<u8>,
    src_wh: (u32, u32),
    src_at: u64,
    off: Option<(u32, u32, Vec<u8>)>,
}

impl Default for Producer {
    fn default() -> Self {
        Self::new()
    }
}

impl Producer {
    pub fn new() -> Self {
        Producer { reader: Reader::new(), last: None, src: Vec::new(), src_wh: (0, 0), src_at: 0, off: None }
    }

    /// Keeps the delivery rate at about one frame per `frame_100ns` (waits for a new frame meanwhile).
    pub fn pace(&mut self, frame_100ns: i64) {
        let period = Duration::from_nanos(frame_100ns as u64 * 100);
        if let Some(t) = self.last {
            let el = t.elapsed();
            if el < period {
                self.reader.wait(period - el);
            }
            // a frame that came early still waits: never faster than the declared rate
            let min = period.saturating_sub(Duration::from_millis(3));
            let el = t.elapsed();
            if el < min {
                std::thread::sleep(min - el);
            }
        }
        self.last = Some(Instant::now());
    }

    pub fn fill(&mut self, out: &mut Vec<u8>, w: u32, h: u32) {
        let now = unsafe { GetTickCount64() };
        let len = (w * h * 3 / 2) as usize;
        out.resize(len, 0);
        if let Some(wh) = self.reader.read(&mut self.src) {
            self.src_wh = wh;
            self.src_at = now;
        }
        if self.src_wh.0 > 0 && now.saturating_sub(self.src_at) <= FRESH_MS {
            crate::picture::crop_scale_nv12(&self.src, self.src_wh.0, self.src_wh.1, out, w, h);
            return;
        }
        let fresh = matches!(&self.off, Some((ow, oh, _)) if *ow == w && *oh == h);
        if !fresh {
            self.off = Some((w, h, crate::picture::off_picture(w, h)));
        }
        if let Some((_, _, p)) = &self.off {
            out.copy_from_slice(p);
        }
    }

    pub fn notify_pull(&self) {
        self.reader.notify_pull();
    }

    /// Drops the mapping and buffers while the stream is stopped.
    pub fn release(&mut self) {
        self.reader.close();
        self.src = Vec::new();
        self.src_wh = (0, 0);
        self.last = None;
    }
}
