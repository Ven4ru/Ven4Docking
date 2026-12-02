//! «Почему» (spec 1.2 §8): when the PC was started, why it was restarted (System log: 1074, 41, 6005, 6006, 6008) and
//! whether Windows waits for a restart.

use crate::ai::parse_iso8601;
use serde_json::{json, Map, Value};

/// One record of the System log.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SysEvent {
    pub id: u32,
    pub provider: String,
    /// unix seconds
    pub time: f64,
    pub data: Vec<(String, String)>,
}

impl SysEvent {
    fn get(&self, key: &str) -> &str {
        self.data.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("")
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Value of `name='…'` / `name="…"` inside a tag.
fn attr(tag: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        let rest = tag[at + name.len()..].trim_start();
        let before = tag[..at].chars().next_back().is_none_or(|c| c.is_whitespace());
        if let Some(v) = rest.strip_prefix('=').map(str::trim_start) {
            if let Some(q) = v.chars().next().filter(|c| before && (*c == '\'' || *c == '"')) {
                let v = &v[1..];
                return v.find(q).map(|e| unescape(&v[..e]));
            }
        }
        from = at + name.len();
    }
    None
}

/// Event XML as EvtRender gives it (a fixed, flat shape; no XML library needed).
pub fn parse_event(xml: &str) -> Option<SysEvent> {
    let tag = |name: &str| -> Option<&str> {
        let i = xml.find(&format!("<{name}"))?;
        let rest = &xml[i..];
        rest.find('>').map(|e| &rest[..e])
    };
    let id = {
        let i = xml.find("<EventID")?;
        let rest = &xml[i..];
        let s = rest.find('>')? + 1;
        rest[s..s + rest[s..].find('<')?].trim().parse().ok()?
    };
    let provider = attr(tag("Provider")?, "Name")?;
    let time = parse_iso8601(&attr(tag("TimeCreated")?, "SystemTime")?)?;
    let mut data = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<Data") {
        rest = &rest[i..];
        let Some(end) = rest.find('>') else { break };
        let head = &rest[..end];
        let key = attr(head, "Name").unwrap_or_default();
        if head.ends_with('/') {
            data.push((key, String::new()));
            rest = &rest[end + 1..];
            continue;
        }
        let Some(close) = rest[end..].find("</Data>") else { break };
        data.push((key, unescape(&rest[end + 1..end + close])));
        rest = &rest[end + close..];
    }
    Some(SysEvent { id, provider, time, data })
}

/// Records after the start may belong to it only this long.
const AFTER_BOOT: f64 = 600.0;

/// A planned stop (1074) belongs to the clean end of the log (6006) when it is not older than this: updates
/// install for a while, but a cancelled shutdown of last week explains nothing.
const PLANNED_BEFORE: f64 = 3600.0;

/// Why the PC was restarted: the records of this start first (41 — crash or power loss, 6008 — unexpected),
/// then the planned restart or shutdown (1074) before it; a clean end of the log (6006) without it — planned too.
pub fn reason(events: &[SysEvent], boot: f64) -> Value {
    let mine = |e: &&SysEvent| e.time >= boot - 120.0 && e.time <= boot + AFTER_BOOT;
    if let Some(e) = events.iter().filter(mine).find(|e| e.id == 41 && e.provider.contains("Kernel-Power")) {
        let code = e.get("BugcheckCode").parse::<u64>().unwrap_or(0);
        return if code != 0 { json!({"kind": "crash", "code": format!("0x{code:X}"), "time": e.time}) } else { json!({"kind": "power", "time": e.time}) };
    }
    if let Some(e) = events.iter().filter(mine).find(|e| e.id == 6008) {
        return json!({"kind": "unexpected", "time": e.time});
    }
    let newest = |id: u32, before: f64| events.iter().filter(|e| e.id == id && e.time < before).max_by(|a, b| a.time.total_cmp(&b.time));
    let stop = newest(6006, boot + 60.0).filter(|s| newest(6005, boot - 60.0).is_none_or(|prev| prev.time < s.time));
    let planned = newest(1074, boot + 60.0).filter(|p| stop.is_none_or(|s| p.time >= s.time - PLANNED_BEFORE));
    match planned {
        Some(e) => {
            let mut o = Map::new();
            o.insert("kind".into(), json!("planned"));
            o.insert("time".into(), json!(e.time));
            // "C:\Windows\System32\shutdown.exe (PC)" -> "shutdown.exe"
            let p = e.get("param1");
            let p = p.rsplit_once(" (").map(|(a, _)| a).unwrap_or(p);
            let p = crate::status_d::clean(crate::platform::file_name(p), 64);
            if !p.is_empty() {
                o.insert("process".into(), json!(p));
            }
            Value::Object(o)
        }
        None if stop.is_some() => json!({"kind": "planned", "time": stop.map(|s| s.time)}),
        None => json!({"kind": "unknown"}),
    }
}

/// Unix time of the start of Windows.
pub fn boot_time(now: f64) -> f64 {
    #[cfg(windows)]
    {
        let ms = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        (now - ms as f64 / 1000.0).round()
    }
    #[cfg(not(windows))]
    {
        now
    }
}

/// `system` in /api/v1/state. The log is read once per agent run, the pending flag every 5 min.
pub struct Reboot {
    boot: f64,
    reason: Value,
}

impl Reboot {
    pub fn new(now: f64) -> Reboot {
        let boot = boot_time(now);
        let reason = match read_log() {
            Ok(list) => reason(&list, boot),
            Err(e) => {
                tracing::debug!("System log: {e}");
                json!({"kind": "unknown"})
            }
        };
        Reboot { boot, reason }
    }

    pub fn sample(&self) -> Value {
        json!({"boot": self.boot, "reason": self.reason, "pending": pending()})
    }
}

#[cfg(windows)]
pub fn pending() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
    ]
    .iter()
    .any(|k| unsafe {
        let mut h = HKEY::default();
        let ok = RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(*k), None, KEY_READ | KEY_WOW64_64KEY, &mut h).is_ok();
        if ok {
            let _ = RegCloseKey(h);
        }
        ok
    })
}

#[cfg(not(windows))]
pub fn pending() -> bool {
    false
}

#[cfg(windows)]
fn read_log() -> Result<Vec<SysEvent>, String> {
    use windows::core::w;
    use windows::Win32::System::EventLog::{EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml, EVT_HANDLE};
    let mut out = Vec::new();
    unsafe {
        let q = EvtQuery(
            None,
            w!("System"),
            w!("*[System[(EventID=1074 or EventID=41 or EventID=6005 or EventID=6006 or EventID=6008)]]"),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
        .map_err(|e| e.message())?;
        while out.len() < 60 {
            let mut handles = [0isize; 1];
            let mut got = 0u32;
            if EvtNext(q, &mut handles, 1000, 0, &mut got).is_err() || got == 0 {
                break;
            }
            let ev = EVT_HANDLE(handles[0]);
            let (mut used, mut props) = (0u32, 0u32);
            let mut buf = vec![0u16; 8192];
            let r = EvtRender(None, ev, EvtRenderEventXml.0, (buf.len() * 2) as u32, Some(buf.as_mut_ptr() as *mut _), &mut used, &mut props);
            let _ = EvtClose(ev);
            if r.is_ok() {
                let n = (used as usize / 2).min(buf.len());
                let xml = String::from_utf16_lossy(&buf[..n]);
                if let Some(e) = parse_event(xml.trim_end_matches('\0')) {
                    out.push(e);
                }
            }
        }
        let _ = EvtClose(q);
    }
    Ok(out)
}

#[cfg(not(windows))]
fn read_log() -> Result<Vec<SysEvent>, String> {
    Ok(Vec::new())
}
