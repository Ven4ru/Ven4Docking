//! Alerts (spec 1.2 §7): rules over the data the agent already has. A condition must hold `forSec`, an alert goes
//! away only below `above - hyst`; «Понял» keeps it silent until the condition passes.

use crate::settings::{AlertRule, AlertsCfg};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Disk fill that makes the alert `bad`, °C over the limit that makes a temperature `bad`.
pub const DISK_BAD: f64 = 98.0;
pub const TEMP_BAD_OVER: f64 = 5.0;

/// What the rules look at; `None`/empty = not known now.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// (id, name, answers)
    pub servers: Vec<(String, String, bool)>,
    /// (`cpu`/`gpu`, name, °C)
    pub temps: Vec<(String, String, f64)>,
    /// (mount, used %)
    pub disks: Vec<(String, f64)>,
    /// used %
    pub ram: Option<f64>,
    /// (id, title, state, text)
    pub status: Vec<(String, String, String, String)>,
}

/// One thing a rule found.
struct Found {
    target: String,
    name: String,
    /// the condition is met
    on: bool,
    /// a raised alert stays (hysteresis)
    hold: bool,
    bad: bool,
    value: Option<f64>,
    limit: Option<f64>,
    text: String,
}

/// State of one alert between evaluations.
#[derive(Debug, Clone, Default)]
struct Track {
    /// the condition is met since
    since: Option<f64>,
    raised: Option<f64>,
    acked: bool,
    view: Value,
}

#[derive(Debug, Default)]
pub struct Engine {
    tracks: BTreeMap<String, Track>,
}

fn matches(rule: &AlertRule, target: &str) -> bool {
    rule.target == "*" || rule.target.is_empty() || rule.target.eq_ignore_ascii_case(target)
}

fn find(rule: &AlertRule, i: &Inputs) -> Vec<Found> {
    let limit = rule.above.unwrap_or(f64::MAX);
    let numeric = |target: &str, name: &str, v: f64, bad: bool| Found {
        target: target.into(),
        name: name.into(),
        on: v >= limit,
        hold: v >= limit - rule.hyst,
        bad,
        value: Some(v),
        limit: rule.above,
        text: String::new(),
    };
    match rule.kind.as_str() {
        "server" => i
            .servers
            .iter()
            .filter(|(id, ..)| matches(rule, id))
            .map(|(id, name, up)| Found { target: id.clone(), name: name.clone(), on: !up, hold: !up, bad: true, value: None, limit: None, text: String::new() })
            .collect(),
        "temp" => i.temps.iter().filter(|(t, ..)| matches(rule, t)).map(|(t, name, v)| numeric(t, name, *v, *v >= limit + TEMP_BAD_OVER)).collect(),
        "disk" => i.disks.iter().filter(|(m, _)| matches(rule, m)).map(|(m, v)| numeric(m, m, *v, *v >= DISK_BAD)).collect(),
        "ram" => i.ram.iter().map(|v| numeric("", "", *v, false)).collect(),
        "status" => i
            .status
            .iter()
            .filter(|(id, ..)| matches(rule, id))
            .map(|(id, title, state, text)| {
                let bad = state == "bad";
                Found { target: id.clone(), name: title.clone(), on: bad, hold: bad, bad: true, value: None, limit: None, text: text.clone() }
            })
            .collect(),
        _ => Vec::new(),
    }
}

impl Engine {
    /// One evaluation; `items` of the answer are the raised alerts, `bad` first, then the oldest.
    pub fn eval(&mut self, cfg: &AlertsCfg, i: &Inputs, now: f64) -> Vec<Value> {
        let mut next: BTreeMap<String, Track> = BTreeMap::new();
        if cfg.enabled {
            for rule in cfg.rules.iter().filter(|r| r.enabled) {
                for f in find(rule, i) {
                    let key = format!("{}:{}", rule.id, f.target);
                    let mut t = self.tracks.get(&key).cloned().unwrap_or_default();
                    if t.raised.is_some() {
                        if !f.hold {
                            t = Track::default();
                        }
                    } else if f.on {
                        let since = *t.since.get_or_insert(now);
                        if now - since >= rule.for_sec as f64 {
                            t.raised = Some(since);
                        }
                    } else {
                        t = Track::default();
                    }
                    if let Some(since) = t.raised {
                        let mut v = json!({
                            "id": key, "kind": rule.kind, "target": f.target, "name": f.name,
                            "level": if f.bad { "bad" } else { "warn" }, "since": since.round(), "acked": t.acked,
                        });
                        if let Some(x) = f.value {
                            v["value"] = json!(crate::util::round1(x));
                        }
                        if let Some(x) = f.limit {
                            v["limit"] = json!(x);
                        }
                        if !f.text.is_empty() {
                            v["text"] = json!(f.text);
                        }
                        t.view = v;
                    }
                    if t.since.is_some() || t.raised.is_some() {
                        next.insert(key, t);
                    }
                }
            }
        }
        self.tracks = next;
        self.items()
    }

    pub fn items(&self) -> Vec<Value> {
        let mut v: Vec<&Track> = self.tracks.values().filter(|t| t.raised.is_some()).collect();
        let rank = |t: &Track| t.view["level"] != "bad";
        v.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.raised.unwrap_or(0.0).total_cmp(&b.raised.unwrap_or(0.0))));
        v.into_iter()
            .map(|t| {
                let mut x = t.view.clone();
                x["acked"] = json!(t.acked);
                x
            })
            .collect()
    }

    /// «Понял»; false when there is no such alert.
    pub fn ack(&mut self, id: &str) -> bool {
        match self.tracks.get_mut(id).filter(|t| t.raised.is_some()) {
            Some(t) => {
                t.acked = true;
                true
            }
            None => false,
        }
    }
}

/// Inputs from the blocks of /api/v1/state (`servers` from the watch snapshot).
pub fn inputs(cpu: Option<&Value>, gpus: Option<&Value>, disks: Option<&Value>, ram: Option<&Value>, servers: &[Value], status: &[crate::status_d::Item], now: f64) -> Inputs {
    let mut i = Inputs::default();
    let arr = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
    if let Some(t) = cpu.and_then(|c| c["temp"].as_f64()) {
        i.temps.push(("cpu".into(), String::new(), t));
    }
    if let Some((name, t)) = arr(gpus).iter().filter_map(|g| Some((g["name"].as_str().unwrap_or("").to_string(), g["temp"].as_f64()?))).max_by(|a, b| a.1.total_cmp(&b.1)) {
        i.temps.push(("gpu".into(), name, t));
    }
    for d in arr(disks) {
        if let (Some(m), Some(p)) = (d["mount"].as_str(), d["pct"].as_f64()) {
            i.disks.push((m.into(), p));
        }
    }
    i.ram = ram.and_then(|r| r["pct"].as_f64());
    for s in servers {
        if let (Some(id), Some(st)) = (s["id"].as_str(), s["status"].as_str()) {
            i.servers.push((id.into(), s["name"].as_str().unwrap_or(id).into(), st != "down"));
        }
    }
    i.status = status.iter().filter(|s| !s.stale(now)).map(|s| (s.id.clone(), s.title.clone(), s.state.clone(), s.text.clone())).collect();
    i
}
