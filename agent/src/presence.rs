//! What the person is doing (spec 1.2 §8): a call — some program uses the microphone (Windows' own privacy
//! registry, no audio, windows or messenger APIs); a game — the foreground window of a known or store game.

use crate::ai::unix_now;
use crate::notify::unix_from_universal;
use crate::platform::{file_name, process_names};
use crate::settings::{CallCfg, GamesCfg};
use serde_json::{json, Value};
use std::collections::HashSet;

/// One program of the microphone consent store.
#[derive(Debug, Clone, PartialEq)]
pub struct MicUse {
    /// registry key name: package family name or a path with `#` instead of `\`
    pub key: String,
    /// plain exe (key under NonPackaged)
    pub exe: bool,
    /// FILETIME of the last start / stop; stop 0 = still in use
    pub start: i64,
    pub stop: i64,
}

/// "C:#Program Files#Zoom#Zoom.exe" -> "Zoom.exe"; "Microsoft.Teams_8wekyb3d8bbwe" -> "Teams".
pub fn mic_name(u: &MicUse) -> String {
    if u.exe {
        let path = u.key.replace('#', "\\");
        return file_name(&path).to_string();
    }
    let n = u.key.split('_').next().unwrap_or(&u.key);
    n.rsplit('.').next().unwrap_or(n).to_string()
}

/// `call` in /api/v1/state. After a crash the stop time stays 0, so a plain exe must also be running.
pub fn call_state(uses: &[MicUse], running: &HashSet<String>, cfg: &CallCfg) -> Value {
    let mut apps: Vec<(String, f64)> = Vec::new();
    for u in uses.iter().filter(|u| u.stop == 0 && u.start > 0) {
        let name = mic_name(u);
        if u.exe && !running.contains(&name.to_lowercase()) {
            continue;
        }
        if cfg.ignore.iter().any(|i| i.eq_ignore_ascii_case(&name)) || name.to_lowercase().starts_with("ven4docking") {
            continue;
        }
        let shown = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(&name);
        let shown = crate::status_d::clean(shown, 48);
        if !apps.iter().any(|(n, _)| *n == shown) {
            apps.push((shown, unix_from_universal(u.start).round()));
        }
    }
    apps.sort_by(|a, b| a.1.total_cmp(&b.1));
    json!({"active": !apps.is_empty(), "apps": apps.iter().map(|(n, t)| json!({"name": n, "since": t})).collect::<Vec<_>>()})
}

/// Reads the store and, only when something is in use, the process list.
pub fn call(cfg: &CallCfg) -> Value {
    let uses = mic_uses();
    let running = if uses.iter().any(|u| u.exe && u.stop == 0) { process_names() } else { HashSet::new() };
    call_state(&uses, &running, cfg)
}

#[cfg(windows)]
const MIC_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

#[cfg(windows)]
fn mic_uses() -> Vec<MicUse> {
    let mut v = Vec::new();
    for (path, exe) in [(MIC_KEY.to_string(), false), (format!("{MIC_KEY}\\NonPackaged"), true)] {
        for k in reg_subkeys(&path) {
            if k == "NonPackaged" {
                continue;
            }
            let p = format!("{path}\\{k}");
            if let (Some(start), Some(stop)) = (reg_qword(&p, "LastUsedTimeStart"), reg_qword(&p, "LastUsedTimeStop")) {
                v.push(MicUse { key: k, exe, start, stop });
            }
        }
    }
    v
}

#[cfg(not(windows))]
fn mic_uses() -> Vec<MicUse> {
    Vec::new()
}

#[cfg(windows)]
fn reg_subkeys(path: &str) -> Vec<String> {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};
    let mut out = Vec::new();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut h).is_err() {
            return out;
        }
        for i in 0..256 {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            if RegEnumKeyExW(h, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(h);
    }
    out
}

#[cfg(windows)]
fn reg_qword(path: &str, name: &str) -> Option<i64> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_QWORD};
    let mut v = 0i64;
    let mut len = 8u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_QWORD, None, Some(&mut v as *mut i64 as *mut _), Some(&mut len))
    };
    r.is_ok().then_some(v)
}

// ---------------------------------------------------------------------------------------- game

/// Folders of game stores: a full-screen program inside one of them is a game. The second value tells how many
/// folders deep the game's own folder is.
const STORES: &[&str] = &[
    r"\steamapps\common\",
    r"\epic games\",
    r"\gog galaxy\games\",
    r"\xboxgames\",
    r"\riot games\",
    r"\ubisoft game launcher\games\",
];

/// Parts of the stores themselves and helper programs that live in the same folders.
const NOT_GAMES: &[&str] = &["epicgameslauncher.exe", "riotclientservices.exe", "riotclientux.exe", "leagueclientux.exe", "gamelaunchhelper.exe", "crashreportclient.exe", "unitycrashhandler64.exe", "steamwebhelper.exe"];

/// Name of the game when this program is one: (name, recognised by the list). `full` — the window covers the screen.
pub fn game_name(path: &str, full: bool, cfg: &GamesCfg) -> Option<String> {
    let exe = file_name(path);
    let lower = path.to_lowercase();
    let folder = STORES.iter().find_map(|s| lower.find(s).map(|i| i + s.len())).and_then(|at| path.get(at..)).and_then(|r| r.split_once('\\')).map(|(n, _)| n);
    let listed = cfg.exes.iter().any(|e| e.trim().eq_ignore_ascii_case(exe));
    let auto = cfg.auto && full && folder.is_some() && !NOT_GAMES.contains(&exe.to_lowercase().as_str());
    if !listed && !auto {
        return None;
    }
    let name = folder.unwrap_or_else(|| exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe));
    Some(crate::status_d::clean(name, 48))
}

/// Session of the current game: lasts while its process lives, also when the person switched to another window.
#[derive(Debug, Default)]
pub struct Games {
    now: Option<(u32, String, String, f64)>,
}

impl Games {
    /// `fg`: (pid, exe path, covers the screen) of the foreground window; `alive(pid, exe)` — is it still running.
    pub fn step(&mut self, fg: Option<(u32, String, bool)>, alive: &dyn Fn(u32, &str) -> bool, cfg: &GamesCfg, now: f64) -> Value {
        if let Some((pid, path, full)) = fg {
            if let Some(name) = game_name(&path, full, cfg) {
                let exe = file_name(&path).to_string();
                if !matches!(&self.now, Some((p, _, e, _)) if *p == pid && *e == exe) {
                    self.now = Some((pid, name, exe, now.round()));
                }
            }
        }
        if self.now.as_ref().is_some_and(|(pid, _, exe, _)| !alive(*pid, exe)) {
            self.now = None;
        }
        match &self.now {
            Some((_, name, exe, since)) => json!({"active": true, "name": name, "exe": exe, "since": since}),
            None => json!({"active": false}),
        }
    }

    pub fn sample(&mut self, cfg: &GamesCfg) -> Value {
        self.step(foreground(), &|pid, exe| crate::platform::exe_path(pid).is_some_and(|p| file_name(&p) == exe), cfg, unix_now())
    }
}

#[cfg(windows)]
fn foreground() -> Option<(u32, String, bool)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};
    unsafe {
        let w = GetForegroundWindow();
        if w.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let path = crate::platform::exe_path(pid)?;
        let mut r = RECT::default();
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let full = GetWindowRect(w, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() && {
            let m = mi.rcMonitor;
            r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
        };
        Some((pid, path, full))
    }
}

#[cfg(not(windows))]
fn foreground() -> Option<(u32, String, bool)> {
    None
}
