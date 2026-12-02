//! Data from the internet (spec 1.2 §8): calendars by the user's https link, public GitHub (no token, ETag), YouTube
//! RSS of a channel. Fetched only while an active panel shows the block; nothing is written to disk.

use crate::ai::{parse_iso8601, unix_now};
use crate::config::Config;
use crate::https::{self, Fail};
use crate::ics;
use crate::state::AppState;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const TICK: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(20);
const CAL_EVERY: f64 = 15.0 * 60.0;
const GH_EVERY: f64 = 15.0 * 60.0;
const YT_EVERY: f64 = 30.0 * 60.0;
/// After a failure.
const RETRY: f64 = 120.0;
const MAX_ICS: usize = 2 * 1024 * 1024;
const MAX_BODY: usize = 1024 * 1024;
/// Requests left to other programs on this address (GitHub: 60 per hour without a token).
const GH_RESERVE: u64 = 5;
const CAL_DAYS: i64 = 15;

// ------------------------------------------------------------------------------ calendar

/// Encrypted link -> link (never logged).
pub fn open_link(dpapi: &str) -> Result<String, String> {
    let raw = crate::obs::decode_b64(dpapi).ok_or("ссылка не задана")?;
    #[cfg(windows)]
    let raw = crate::platform::dpapi_unprotect(&raw).map_err(|_| "ссылка зашифрована другим пользователем Windows".to_string())?;
    let s = String::from_utf8(raw).map_err(|_| "ссылка повреждена".to_string())?;
    https::parse_url(&s).ok_or_else(|| Fail::BadUrl.text().to_string())?;
    Ok(s.trim().to_string())
}

fn fetch_ics(dpapi: &str) -> Result<String, String> {
    let url = open_link(dpapi)?;
    let r = https::get_follow(&url, &[("Accept", "text/calendar, text/plain")], MAX_ICS, TIMEOUT, true).map_err(|f| match f {
        Fail::TooBig => "календарь слишком большой".to_string(),
        f => f.text().to_string(),
    })?;
    match r.code {
        200 => String::from_utf8(r.body).map_err(|_| "это не календарь".into()),
        401 | 403 => Err("ссылка не открывается без входа".into()),
        404 | 410 => Err("календаря по ссылке нет".into()),
        c => Err(format!("сервер ответил {c}")),
    }
}

/// POST /admin/calendar/test.
pub fn test_calendar(dpapi: &str) -> Value {
    let now = unix_now() as i64;
    match fetch_ics(dpapi).and_then(|t| ics::events(&t, now - ics::DAY, now + CAL_DAYS * ics::DAY, &ics::local_to_unix).map_err(String::from)) {
        Ok(v) => json!({"ok": true, "count": v.len()}),
        Err(e) => json!({"ok": false, "error": e}),
    }
}

/// `calendar` in /api/v1/state from the texts of all sources.
pub fn calendar_value(parts: &[(String, Result<String, String>)], busy_only: bool, now: i64) -> Value {
    let mut all: Vec<(ics::Event, String)> = Vec::new();
    let mut errs: Vec<String> = Vec::new();
    for (name, text) in parts {
        let r = text.as_ref().map_err(String::clone).and_then(|t| ics::events(t, now - 3600, now + CAL_DAYS * ics::DAY, &ics::local_to_unix).map_err(String::from));
        match r {
            Ok(list) => all.extend(list.into_iter().map(|e| (e, name.clone()))),
            Err(e) => errs.push(if name.is_empty() { e } else { format!("{name}: {e}") }),
        }
    }
    all.sort_by(|a, b| a.0.start.cmp(&b.0.start));
    all.truncate(ics::MAX_ITEMS);
    let items: Vec<Value> = all
        .into_iter()
        .map(|(e, src)| {
            let mut o = Map::new();
            // an empty title = «Занято», the panel writes it in its language
            o.insert("title".into(), json!(if busy_only { "" } else { e.title.as_str() }));
            o.insert("start".into(), json!(e.start));
            o.insert("end".into(), json!(e.end));
            o.insert("allDay".into(), json!(e.all_day));
            o.insert("source".into(), json!(src));
            if !busy_only && !e.location.is_empty() {
                o.insert("location".into(), json!(e.location));
            }
            Value::Object(o)
        })
        .collect();
    let mut v = json!({"items": items});
    if !errs.is_empty() {
        v["err"] = json!(errs.join("; "));
    }
    v
}

// ------------------------------------------------------------------------------ GitHub

/// `ci` from actions/runs?per_page=1.
pub fn parse_runs(body: &[u8]) -> Option<Value> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let r = v["workflow_runs"].as_array()?.first()?;
    let s = |k: &str| crate::status_d::clean(r[k].as_str().unwrap_or(""), 60);
    Some(json!({
        "status": s("status"), "conclusion": s("conclusion"), "name": s("name"), "branch": s("head_branch"),
        "time": r["updated_at"].as_str().and_then(parse_iso8601),
    }))
}

/// `release` from releases/latest.
pub fn parse_release(body: &[u8]) -> Option<Value> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let tag = crate::status_d::clean(v["tag_name"].as_str()?, 40);
    Some(json!({"tag": tag, "time": v["published_at"].as_str().and_then(parse_iso8601)}))
}

#[derive(Default)]
struct Cell {
    etag: Option<String>,
    value: Option<Value>,
}

#[derive(Default)]
struct Repo {
    next: f64,
    ci: Cell,
    release: Cell,
    err: Option<String>,
}

#[derive(Default)]
struct Github {
    repos: HashMap<String, Repo>,
    /// no requests until this time (rate limit)
    pause: f64,
}

impl Github {
    fn one(&mut self, repo: &str, release: bool) -> Result<(), String> {
        let cell_etag = self.repos.get(repo).and_then(|r| if release { r.release.etag.clone() } else { r.ci.etag.clone() });
        let url = if release { format!("https://api.github.com/repos/{repo}/releases/latest") } else { format!("https://api.github.com/repos/{repo}/actions/runs?per_page=1") };
        let mut headers = vec![("Accept", "application/vnd.github+json")];
        if let Some(e) = &cell_etag {
            headers.push(("If-None-Match", e.as_str()));
        }
        let r = https::get_follow(&url, &headers, MAX_BODY, TIMEOUT, true).map_err(|f| f.text().to_string())?;
        let now = unix_now();
        if r.rate_left.is_some_and(|n| n < GH_RESERVE) {
            self.pause = r.rate_reset.unwrap_or(now + 3600.0).min(now + 3700.0);
        }
        let parsed = match r.code {
            304 => return Ok(()),
            200 if release => parse_release(&r.body),
            200 => parse_runs(&r.body),
            404 if release => None,
            404 => return Err("хранилище не найдено".into()),
            403 | 429 => {
                self.pause = self.pause.max(now + 600.0);
                return Err("предел запросов GitHub".into());
            }
            c => return Err(format!("GitHub ответил {c}")),
        };
        let e = self.repos.entry(repo.to_string()).or_default();
        let cell = if release { &mut e.release } else { &mut e.ci };
        *cell = Cell { etag: r.etag, value: parsed };
        Ok(())
    }

    /// True when something was fetched.
    fn poll(&mut self, repos: &[String]) -> bool {
        self.repos.retain(|k, _| repos.contains(k));
        let mut changed = false;
        for repo in repos {
            let now = unix_now();
            let due = self.repos.get(repo).is_none_or(|r| now >= r.next);
            if !due || now < self.pause {
                continue;
            }
            let r = self.one(repo, false).and_then(|_| if unix_now() < self.pause { Ok(()) } else { self.one(repo, true) });
            let e = self.repos.entry(repo.clone()).or_default();
            e.next = now + if r.is_ok() { GH_EVERY } else { RETRY * 5.0 };
            e.err = r.err();
            changed = true;
        }
        changed
    }

    fn value(&self, repos: &[String]) -> Value {
        repos
            .iter()
            .filter_map(|n| self.repos.get(n).map(|r| (n, r)))
            .map(|(n, r)| {
                let mut v = json!({"repo": n});
                for (k, c) in [("ci", &r.ci), ("release", &r.release)] {
                    if let Some(x) = &c.value {
                        v[k] = x.clone();
                    }
                }
                if let Some(e) = &r.err {
                    v["err"] = json!(e);
                }
                v
            })
            .collect()
    }
}

// ------------------------------------------------------------------------------ YouTube

fn xml_text(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&amp;", "&")
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    Some(&s[i..i + s[i..].find(b)?])
}

/// Newest video of the channel feed (the first `<entry>`).
pub fn parse_youtube(xml: &str) -> Option<Value> {
    let entry = between(xml, "<entry>", "</entry>")?;
    let head = &xml[..xml.find("<entry>")?];
    Some(json!({
        "author": crate::status_d::clean(&xml_text(between(head, "<title>", "</title>").unwrap_or("")), 60),
        "title": crate::status_d::clean(&xml_text(between(entry, "<title>", "</title>")?), 120),
        "published": between(entry, "<published>", "</published>").and_then(parse_iso8601),
        "views": between(entry, "<media:statistics views=\"", "\"").and_then(|v| v.parse::<u64>().ok()),
    }))
}

#[derive(Default)]
struct Channel {
    next: f64,
    value: Value,
    err: Option<String>,
}

fn fetch_channel(id: &str) -> Result<Value, String> {
    let url = format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}");
    let r = https::get_follow(&url, &[], MAX_BODY, TIMEOUT, true).map_err(|f| f.text().to_string())?;
    match r.code {
        200 => parse_youtube(&String::from_utf8_lossy(&r.body)).ok_or_else(|| "на канале нет роликов".into()),
        404 => Err("канал не найден".into()),
        c => Err(format!("YouTube ответил {c}")),
    }
}

// ------------------------------------------------------------------------------ task

#[derive(Default)]
struct Feeds {
    cal_next: f64,
    cal_cfg: Option<crate::settings::CalendarCfg>,
    github: Github,
    channels: HashMap<String, Channel>,
}

/// Repositories and channels of all paired phones.
fn wanted(st: &AppState) -> (Vec<String>, Vec<String>) {
    let cfg: Config = st.cfg.read().unwrap().clone();
    let (mut repos, mut channels) = (Vec::new(), Vec::new());
    for p in &cfg.phones {
        let l = st.layout_for(&p.id);
        for r in l.repos() {
            if !repos.contains(&r) && repos.len() < crate::layout::MAX_REPOS {
                repos.push(r);
            }
        }
        for c in l.channels() {
            if !channels.contains(&c) && channels.len() < crate::layout::MAX_CHANNELS {
                channels.push(c);
            }
        }
    }
    (repos, channels)
}

impl Feeds {
    fn step(&mut self, st: &AppState) {
        let (_, active) = st.demand.active();
        let now = unix_now();
        if active.contains("calendar") {
            let cfg = st.cfg.read().unwrap().calendar.clone().unwrap_or_default();
            if now >= self.cal_next || self.cal_cfg.as_ref() != Some(&cfg) {
                let parts: Vec<(String, Result<String, String>)> = cfg.sources.iter().map(|s| (s.name.clone(), fetch_ics(&s.url_dpapi))).collect();
                let failed = parts.iter().any(|(_, r)| r.is_err());
                let all_failed = !parts.is_empty() && parts.iter().all(|(_, r)| r.is_err());
                self.cal_next = now + if failed { RETRY } else { CAL_EVERY };
                if cfg.sources.is_empty() {
                    st.set_block("calendar", Value::Null, Some("календарь не подключён".into()));
                } else if all_failed && st.has_value("calendar") && self.cal_cfg.as_ref() == Some(&cfg) {
                    // keep the last good list: its age grows and the panel shows it
                } else {
                    st.set_block("calendar", calendar_value(&parts, cfg.busy_only, now as i64), None);
                }
                self.cal_cfg = Some(cfg);
            }
        }
        if !active.contains("github") && !active.contains("youtube") {
            return;
        }
        let (repos, channels) = wanted(st);
        if active.contains("github") && self.github.poll(&repos) {
            st.set_block("github", self.github.value(&repos), None);
        }
        if active.contains("youtube") {
            self.channels.retain(|k, _| channels.contains(k));
            let mut changed = false;
            for id in &channels {
                let c = self.channels.entry(id.clone()).or_default();
                if now < c.next {
                    continue;
                }
                let r = fetch_channel(id);
                c.next = now + if r.is_ok() { YT_EVERY } else { RETRY * 5.0 };
                match r {
                    Ok(v) => {
                        c.value = v;
                        c.err = None;
                    }
                    Err(e) => c.err = Some(e),
                }
                changed = true;
            }
            if changed {
                let list: Vec<Value> = channels
                    .iter()
                    .filter_map(|id| self.channels.get(id).map(|c| (id, c)))
                    .map(|(id, c)| {
                        let mut v = if c.value.is_object() { c.value.clone() } else { json!({}) };
                        v["channel"] = json!(id);
                        if let Some(e) = &c.err {
                            v["err"] = json!(e);
                        }
                        v
                    })
                    .collect();
                st.set_block("youtube", Value::Array(list), None);
            }
        }
    }
}

/// The task of the runtime: requests run on a blocking thread, one at a time.
pub async fn run(st: Arc<AppState>) {
    let mut feeds = Feeds::default();
    loop {
        tokio::time::sleep(TICK).await;
        let (n, active) = st.demand.active();
        if n == 0 || st.paused() || !["calendar", "github", "youtube"].iter().any(|k| active.contains(*k)) {
            continue;
        }
        let st2 = st.clone();
        match tokio::task::spawn_blocking(move || {
            feeds.step(&st2);
            feeds
        })
        .await
        {
            Ok(f) => feeds = f,
            Err(e) => {
                tracing::error!("feeds: {e}");
                feeds = Feeds::default();
                tokio::time::sleep(Duration::from_secs(300)).await;
            }
        }
    }
}
