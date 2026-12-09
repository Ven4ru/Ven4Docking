//! The virtual monitor of the Virtual Display Driver (spec 1.4 §4.2, checked on the test PC on 08.12).
//!
//! The driver always keeps one screen; the agent detaches it from the desktop while the mode is off and attaches it
//! (right of the other screens, the phone's resolution, 60 Hz) while it is on — `ChangeDisplaySettingsExW`, no
//! administrator rights. A resolution the driver does not offer yet is added to `vdd_settings.xml` and the driver is
//! told to reload it through its pipe (`RELOAD_DRIVER`, UTF-16); after that the screen comes back under a new
//! `\\.\DISPLAYn` name, so it is looked up again.

use std::path::PathBuf;
use std::time::Duration;

pub const PIPE: &str = r"\\.\pipe\MTTVirtualDisplayPipe";
/// `DeviceString` of the driver's adapter (MttVDD.inf `DeviceName`).
pub const ADAPTER_NAME: &str = "Virtual Display Driver";
pub const REFRESH: u32 = 60;
/// How long the screen may take to come back after `RELOAD_DRIVER`.
pub const RELOAD_WAIT: Duration = Duration::from_secs(10);

/// Is this adapter the driver's? (`DeviceString`, hardware id)
pub fn is_vdd(device_string: &str, device_id: &str) -> bool {
    device_string.contains(ADAPTER_NAME) || device_id.to_ascii_lowercase().contains("mttvdd")
}

/// Adds `w×h@hz` to the `<resolutions>` of the settings file; `None` when it is there already (or the file has no
/// `<resolutions>`, which is an error the caller reports).
pub fn add_resolution(xml: &str, w: u32, h: u32, hz: u32) -> Result<Option<String>, String> {
    if has_resolution(xml, w, h, hz) {
        return Ok(None);
    }
    let Some(i) = xml.find("<resolutions>") else { return Err("в vdd_settings.xml нет <resolutions>".into()) };
    let at = i + "<resolutions>".len();
    let entry = format!("\n        <resolution>\n            <width>{w}</width>\n            <height>{h}</height>\n            <refresh_rate>{hz}</refresh_rate>\n        </resolution>");
    let mut out = String::with_capacity(xml.len() + entry.len());
    out.push_str(&xml[..at]);
    out.push_str(&entry);
    out.push_str(&xml[at..]);
    Ok(Some(out))
}

/// The file lists `w×h` with refresh `hz` (or lists `hz` among the global refresh rates).
pub fn has_resolution(xml: &str, w: u32, h: u32, hz: u32) -> bool {
    let global = tags(xml, "g_refresh_rate").iter().any(|v| v.trim().parse::<u32>().ok() == Some(hz));
    tags(xml, "resolution").iter().any(|r| {
        let n = |t: &str| tags(r, t).first().and_then(|v| v.trim().parse::<u32>().ok());
        n("width") == Some(w) && n("height") == Some(h) && (global || n("refresh_rate") == Some(hz))
    })
}

/// Text of every `<tag>…</tag>` (no nesting of the same tag; comments are skipped).
fn tags<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let before = &rest[..i];
        // inside a comment?
        if before.rfind("<!--").is_some_and(|c| before[c..].find("-->").is_none()) {
            match rest[i..].find("-->") {
                Some(e) => {
                    rest = &rest[i + e + 3..];
                    continue;
                }
                None => break,
            }
        }
        let body = &rest[i + open.len()..];
        let Some(j) = body.find(&close) else { break };
        out.push(&body[..j]);
        rest = &body[j + close.len()..];
    }
    out
}

/// The command for the driver's pipe: UTF-16LE without a terminator.
pub fn pipe_message(cmd: &str) -> Vec<u8> {
    cmd.encode_utf16().flat_map(|c| c.to_le_bytes()).collect()
}

/// Folder of the driver's settings: `VDDPATH` of the driver (HKLM), else `%ProgramData%\Ven4Docking\vdd`.
pub fn settings_dir() -> PathBuf {
    vddpath_reg().map(PathBuf::from).unwrap_or_else(default_settings_dir)
}

pub fn default_settings_dir() -> PathBuf {
    super::install::program_data_dir().join("vdd")
}

pub const VDD_REG_KEY: &str = r"SOFTWARE\MikeTheTech\VirtualDisplayDriver";

#[cfg(windows)]
pub fn vddpath_reg() -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let e = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(VDD_REG_KEY), &HSTRING::from("VDDPATH"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut len)) };
    if e.is_err() {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
    (!s.trim().is_empty()).then(|| s.trim().to_string())
}

#[cfg(not(windows))]
pub fn vddpath_reg() -> Option<String> {
    None
}

/// A screen on the desktop (pixels of the virtual desktop).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// The driver's screen.
#[derive(Debug, Clone, PartialEq)]
pub struct VddScreen {
    pub name: String,
    pub attached: bool,
}

/// What happened to the monitor's screen during a session (checked twice a second).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenNow {
    Same,
    /// dragged elsewhere in the display settings: touches follow it
    Moved(Rect),
    /// another resolution, or no longer on the desktop: the picture does not fit the phone any more
    Changed,
}

pub fn screen_now(was: Rect, now: Option<Rect>) -> ScreenNow {
    match now {
        Some(r) if r == was => ScreenNow::Same,
        Some(r) if (r.w, r.h) == (was.w, was.h) => ScreenNow::Moved(r),
        _ => ScreenNow::Changed,
    }
}

/// Screen coordinates on this thread in real pixels. The agent process is DPI-unaware: Windows gives such a thread
/// coordinates scaled by each screen's scaling (a 1600×900 screen at 150 % is 1067×600 to it), while the display modes
/// the monitor's place comes from are in real pixels — the two must not meet in MonitorFromPoint and touches.
#[cfg(windows)]
pub fn physical_pixels() {
    use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Where to put the monitor: right of every other attached screen, top-aligned with the main one.
pub fn place_right(others: &[Rect]) -> (i32, i32) {
    let x = others.iter().map(|r| r.x + r.w as i32).max().unwrap_or(0);
    (x, 0)
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Graphics::Gdi::*;

    fn wstr(b: &[u16]) -> String {
        let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf16_lossy(&b[..n])
    }

    /// All display adapters' outputs: (name, device string, device id, attached).
    pub fn outputs() -> Vec<(String, String, String, bool)> {
        let mut out = Vec::new();
        let mut i = 0;
        loop {
            let mut d = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut d, 0) }.as_bool() {
                break;
            }
            out.push((wstr(&d.DeviceName), wstr(&d.DeviceString), wstr(&d.DeviceID), (d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP).0 != 0));
            i += 1;
        }
        out
    }

    pub fn find() -> Option<VddScreen> {
        outputs().into_iter().find(|o| is_vdd(&o.1, &o.2)).map(|o| VddScreen { name: o.0, attached: o.3 })
    }

    fn devmode() -> DEVMODEW {
        DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() }
    }

    pub fn current(name: &str) -> Option<Rect> {
        let mut dm = devmode();
        let ok = unsafe { EnumDisplaySettingsExW(&HSTRING::from(name), ENUM_CURRENT_SETTINGS, &mut dm, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool();
        if !ok || dm.dmPelsWidth == 0 {
            return None;
        }
        let pos = unsafe { dm.Anonymous1.Anonymous2.dmPosition };
        Some(Rect { x: pos.x, y: pos.y, w: dm.dmPelsWidth, h: dm.dmPelsHeight })
    }

    /// The driver offers `w×h@hz` on this screen.
    pub fn has_mode(name: &str, w: u32, h: u32, hz: u32) -> bool {
        let n = HSTRING::from(name);
        let mut i = 0;
        loop {
            let mut dm = devmode();
            if !unsafe { EnumDisplaySettingsExW(&n, ENUM_DISPLAY_SETTINGS_MODE(i), &mut dm, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool() {
                return false;
            }
            if dm.dmPelsWidth == w && dm.dmPelsHeight == h && (dm.dmDisplayFrequency == hz || dm.dmDisplayFrequency <= 1) {
                return true;
            }
            i += 1;
        }
    }

    fn apply(name: &str, dm: &DEVMODEW) -> Result<(), String> {
        let r = unsafe { ChangeDisplaySettingsExW(&HSTRING::from(name), Some(dm), None, CDS_UPDATEREGISTRY | CDS_NORESET, None) };
        if r != DISP_CHANGE_SUCCESSFUL {
            return Err(format!("ChangeDisplaySettingsEx({name}) = {}", r.0));
        }
        let r = unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None) };
        if r != DISP_CHANGE_SUCCESSFUL {
            return Err(format!("ChangeDisplaySettingsEx(применить) = {}", r.0));
        }
        Ok(())
    }

    pub fn attach(name: &str, x: i32, y: i32, w: u32, h: u32, hz: u32) -> Result<(), String> {
        let mut dm = devmode();
        dm.dmFields = DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
        dm.Anonymous1.Anonymous2.dmPosition = windows::Win32::Foundation::POINTL { x, y };
        dm.dmPelsWidth = w;
        dm.dmPelsHeight = h;
        dm.dmDisplayFrequency = hz;
        apply(name, &dm)
    }

    pub fn detach(name: &str) -> Result<(), String> {
        let mut dm = devmode();
        dm.dmFields = DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT;
        apply(name, &dm)
    }

    /// Attached screens other than the driver's.
    pub fn others() -> Vec<Rect> {
        outputs().into_iter().filter(|o| o.3 && !is_vdd(&o.1, &o.2)).filter_map(|o| current(&o.0)).collect()
    }

    pub fn hmonitor(r: Rect) -> Option<HMONITOR> {
        let p = windows::Win32::Foundation::POINT { x: r.x + r.w as i32 / 2, y: r.y + r.h as i32 / 2 };
        let m = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONULL) };
        (!m.is_invalid()).then_some(m)
    }

    pub fn send_pipe(cmd: &str) -> Result<(), String> {
        use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE};
        use windows::Win32::Storage::FileSystem::*;
        let h = unsafe { CreateFileW(&HSTRING::from(PIPE), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }
            .map_err(|e| format!("канал драйвера монитора: {e}"))?;
        let msg = pipe_message(cmd);
        let mut written = 0u32;
        let r = unsafe { WriteFile(h, Some(&msg), Some(&mut written), None) };
        // the driver's short answer is not read: a blocking read could wait forever on a silent driver
        let _ = unsafe { FlushFileBuffers(h) };
        unsafe {
            let _ = CloseHandle(h);
        }
        r.map_err(|e| format!("канал драйвера монитора: {e}"))
    }
}

#[cfg(windows)]
pub use win::{attach, current, detach, find, has_mode, hmonitor, others, outputs, send_pipe};

/// The driver's adapter is in Windows (detached or not).
#[cfg(windows)]
pub fn driver_present() -> bool {
    find().is_some()
}

#[cfg(not(windows))]
pub fn driver_present() -> bool {
    false
}

/// Detaches the driver's screen if it is on the desktop (agent start, install, end of the mode).
#[cfg(windows)]
pub fn detach_if_attached() -> Result<bool, String> {
    match find() {
        Some(s) if s.attached => detach(&s.name).map(|_| true),
        _ => Ok(false),
    }
}

#[cfg(not(windows))]
pub fn detach_if_attached() -> Result<bool, String> {
    Ok(false)
}

/// Makes the driver offer `w×h@60` (settings file + `RELOAD_DRIVER` when missing) and attaches its screen right of
/// the others. Returns the screen's name and where it is.
#[cfg(windows)]
pub fn attach_monitor(w: u32, h: u32) -> Result<(String, Rect), String> {
    let s = find().ok_or("драйвер монитора не установлен")?;
    let mut name = s.name;
    if !has_mode(&name, w, h, REFRESH) {
        let file = settings_dir().join("vdd_settings.xml");
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        if let Some(new) = add_resolution(&text, w, h, REFRESH)? {
            std::fs::write(&file, new).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        // on a helper thread: a driver that does not read its pipe must not hang the mode
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(send_pipe("RELOAD_DRIVER"));
        });
        rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "драйвер монитора не отвечает".to_string())??;
        let end = std::time::Instant::now() + RELOAD_WAIT;
        // the driver drops its screen and makes it anew under another name
        std::thread::sleep(Duration::from_millis(500));
        loop {
            if let Some(s) = find() {
                if has_mode(&s.name, w, h, REFRESH) {
                    name = s.name;
                    break;
                }
            }
            if std::time::Instant::now() > end {
                return Err("драйвер монитора не отвечает".into());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    let (x, y) = place_right(&others());
    attach(&name, x, y, w, h, REFRESH)?;
    // Windows may move it a little (other screens); take what it set
    let end = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(r) = current(&name).filter(|r| r.w == w && r.h == h) {
            return Ok((name, r));
        }
        if std::time::Instant::now() > end {
            return Err("экран монитора не подключился".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
