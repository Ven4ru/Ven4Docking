//! Settings added in 1.2 (spec 1.2 §4): alerts, calls, games, calendars, screen saver, guest mode, panel themes.
//! Kept apart from config.rs, which owns the file itself.

use crate::config::{valid_id, Config};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Panel themes: the four of 1.0 (`dark` is the default look) and three new ones.
pub const THEMES: &[&str] = &["dark", "teal", "green", "light", "terminal", "neon", "paper"];

/// Block types hidden by the guest mode by default.
pub const GUEST_HIDE: &[&str] = &["notify", "media", "servers", "calendar", "ai", "status"];

pub const ALERT_KINDS: &[&str] = &["server", "temp", "disk", "ram", "status"];
pub const MAX_ALERT_RULES: usize = 30;
pub const MAX_CALENDARS: usize = 5;
/// Exe names in `games.exes` and `call.ignore`.
pub const MAX_EXES: usize = 50;

fn yes() -> bool {
    true
}

/// Screen saver of a phone: big clock after `afterMin` minutes without touches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Saver {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "default_saver_min")]
    pub after_min: u32,
    #[serde(default = "yes")]
    pub venchik: bool,
    #[serde(default = "yes")]
    pub weather: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_saver_min() -> u32 {
    10
}

/// From/to "HH:MM" of the PC clock; `from > to` goes over midnight.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Hours {
    pub from: String,
    pub to: String,
}

/// One alert rule (spec 1.2 §4, §7).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AlertRule {
    pub id: String,
    /// server | temp | disk | ram | status
    pub kind: String,
    /// `*`, a server id, a disk (`C:`), `cpu`/`gpu` or a status id
    #[serde(default = "any_target")]
    pub target: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<f64>,
    #[serde(default)]
    pub hyst: f64,
    #[serde(default)]
    pub for_sec: u64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn any_target() -> String {
    "*".into()
}

/// Alerts of the panel.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AlertsCfg {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "yes")]
    pub flash: bool,
    #[serde(default)]
    pub sound: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<Hours>,
    #[serde(default = "default_alert_rules")]
    pub rules: Vec<AlertRule>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub fn default_alert_rules() -> Vec<AlertRule> {
    let r = |id: &str, kind: &str, target: &str, enabled: bool, above: Option<f64>, hyst: f64, for_sec: u64| AlertRule {
        id: id.into(),
        kind: kind.into(),
        target: target.into(),
        enabled,
        above,
        hyst,
        for_sec,
        extra: Map::new(),
    };
    vec![
        r("server", "server", "*", true, None, 0.0, 60),
        r("cpu", "temp", "cpu", true, Some(90.0), 5.0, 30),
        r("gpu", "temp", "gpu", true, Some(88.0), 5.0, 30),
        r("disk", "disk", "*", true, Some(95.0), 1.0, 0),
        r("ram", "ram", "", false, Some(95.0), 5.0, 60),
        r("status", "status", "*", true, None, 0.0, 0),
    ]
}

impl Default for AlertsCfg {
    fn default() -> Self {
        AlertsCfg { enabled: true, flash: true, sound: false, quiet: None, rules: default_alert_rules(), extra: Map::new() }
    }
}

impl AlertsCfg {
    /// An enabled rule of this kind (and target, for `temp`)?
    pub fn watches(&self, kind: &str, target: Option<&str>) -> bool {
        self.enabled && self.rules.iter().any(|r| r.enabled && r.kind == kind && target.is_none_or(|t| r.target == t || r.target == "*"))
    }
}

/// Programs whose use of the microphone is not a call (exe names).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CallCfg {
    #[serde(default)]
    pub ignore: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Games for the `game` block: exe names and recognition by the store folders.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GamesCfg {
    #[serde(default)]
    pub exes: Vec<String>,
    #[serde(default = "yes")]
    pub auto: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for GamesCfg {
    fn default() -> Self {
        GamesCfg { exes: Vec::new(), auto: true, extra: Map::new() }
    }
}

/// Calendar link: the URL is a secret, DPAPI (current user) + base64, encrypted by the editor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarSource {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url_dpapi: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CalendarCfg {
    /// «Занято» instead of the titles
    #[serde(default)]
    pub busy_only: bool,
    #[serde(default)]
    pub sources: Vec<CalendarSource>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// "07:30" -> minutes after midnight.
pub fn parse_hhmm(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Is `min` (minutes after midnight) inside the hours? Equal ends = never.
pub fn in_hours(h: &Hours, min: u32) -> bool {
    match (parse_hhmm(&h.from), parse_hhmm(&h.to)) {
        (Some(a), Some(b)) if a < b => min >= a && min < b,
        (Some(a), Some(b)) if a > b => min >= a || min < b,
        _ => false,
    }
}

/// Checks of the 1.2 fields (called by `Config::validate`). The text never contains a secret value.
pub fn validate(c: &Config) -> Result<(), String> {
    for p in &c.phones {
        if let Some(t) = p.theme.as_deref().filter(|t| !THEMES.contains(t)) {
            return Err(format!("phone {}: unknown theme {t}", p.id));
        }
        if p.saver.as_ref().is_some_and(|s| !(1..=240).contains(&s.after_min)) {
            return Err(format!("phone {}: saver.afterMin must be 1-240", p.id));
        }
        if p.guest_hide.as_ref().is_some_and(|l| l.len() > 64 || l.iter().any(|t| t.len() > 64)) {
            return Err(format!("phone {}: bad guestHide", p.id));
        }
    }
    if let Some(a) = &c.alerts {
        if a.rules.len() > MAX_ALERT_RULES {
            return Err(format!("more than {MAX_ALERT_RULES} alert rules"));
        }
        if a.quiet.as_ref().is_some_and(|q| parse_hhmm(&q.from).is_none() || parse_hhmm(&q.to).is_none()) {
            return Err("alerts.quiet must be HH:MM".into());
        }
        let mut ids = std::collections::HashSet::new();
        for r in &a.rules {
            if !valid_id(&r.id) || !ids.insert(r.id.as_str()) {
                return Err(format!("bad or duplicate alert id: {}", r.id));
            }
            if !ALERT_KINDS.contains(&r.kind.as_str()) {
                return Err(format!("alert {}: unknown kind {}", r.id, r.kind));
            }
            if matches!(r.kind.as_str(), "temp" | "disk" | "ram") && !r.above.is_some_and(|x| (1.0..=150.0).contains(&x)) {
                return Err(format!("alert {}: above must be 1-150", r.id));
            }
            if !(0.0..=50.0).contains(&r.hyst) || r.for_sec > 3600 || r.target.len() > 64 {
                return Err(format!("alert {}: hyst 0-50, forSec 0-3600", r.id));
            }
        }
    }
    let (ignore, games) = (c.call.as_ref().map(|x| &x.ignore[..]).unwrap_or(&[]), c.games.as_ref().map(|x| &x.exes[..]).unwrap_or(&[]));
    if ignore.len() > MAX_EXES || games.len() > MAX_EXES {
        return Err(format!("more than {MAX_EXES} programs in a list"));
    }
    if let Some(e) = ignore.iter().chain(games).find(|e| !crate::layout::valid_exe_name(e)) {
        return Err(format!("not an exe name: {e}"));
    }
    if let Some(k) = &c.calendar {
        if k.sources.len() > MAX_CALENDARS {
            return Err(format!("more than {MAX_CALENDARS} calendars"));
        }
        let mut ids = std::collections::HashSet::new();
        for s in &k.sources {
            if !valid_id(&s.id) || !ids.insert(s.id.as_str()) {
                return Err(format!("bad or duplicate calendar id: {}", s.id));
            }
            if !s.url_dpapi.is_empty() && crate::obs::decode_b64(&s.url_dpapi).is_none() {
                return Err(format!("calendar {}: urlDpapi is not base64", s.id));
            }
        }
    }
    Ok(())
}
