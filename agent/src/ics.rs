//! Calendar files (RFC 5545), only what the `calendar` block needs (spec 1.2 §8): VEVENT with DTSTART, DTEND or
//! DURATION, SUMMARY, LOCATION, STATUS; TZID by the VTIMEZONE of the file; RRULE (DAILY, WEEKLY, MONTHLY, YEARLY with
//! INTERVAL, COUNT, UNTIL, BYDAY, BYMONTHDAY), EXDATE, RECURRENCE-ID.

use std::collections::{HashMap, HashSet};

pub const MAX_ITEMS: usize = 50;
pub const MAX_EVENTS: usize = 20_000;
/// Occurrences of one event looked at (54 years of a daily one).
const MAX_STEPS: usize = 20_000;
pub const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub title: String,
    pub location: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

// ------------------------------------------------------------------------------ dates

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// 0 = Monday … 6 = Sunday.
pub fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

fn month_len(y: i64, m: i64) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)
}

/// `n`-th weekday of a month (negative from the end); None when the month has no such day.
fn nth_weekday(y: i64, m: i64, n: i64, wd: i64) -> Option<i64> {
    let (first, len) = (days_from_civil(y, m, 1), month_len(y, m));
    let d = if n > 0 {
        first + (wd - weekday(first)).rem_euclid(7) + (n - 1) * 7
    } else {
        let last = first + len - 1;
        last - (weekday(last) - wd).rem_euclid(7) + (n + 1) * 7
    };
    (d >= first && d < first + len).then_some(d)
}

/// A moment as written in the file: seconds of the wall clock as if it were UTC.
#[derive(Debug, Clone, PartialEq)]
struct When {
    naive: i64,
    date_only: bool,
    zone: Zone,
}

#[derive(Debug, Clone, PartialEq)]
enum Zone {
    Utc,
    Local,
    Named(String),
}

fn parse_when(value: &str, params: &str) -> Option<When> {
    let v = value.trim();
    let b = v.as_bytes();
    if b.len() < 8 || !b[..8].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = |r: std::ops::Range<usize>| v.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(4..6)?, n(6..8)?);
    if !(1900..=2200).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > month_len(y, m) {
        return None;
    }
    let day = days_from_civil(y, m, d) * DAY;
    if b.len() == 8 {
        return Some(When { naive: day, date_only: true, zone: Zone::Local });
    }
    if b.len() < 15 || b[8] != b'T' || !b[9..15].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let (h, mi, s) = (n(9..11)?, n(11..13)?, n(13..15)?);
    if h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let zone = if b.get(15) == Some(&b'Z') {
        Zone::Utc
    } else {
        match param(params, "TZID") {
            Some(z) => Zone::Named(z),
            None => Zone::Local,
        }
    };
    Some(When { naive: day + h * 3600 + mi * 60 + s, date_only: false, zone })
}

fn param(params: &str, name: &str) -> Option<String> {
    params.split(';').filter_map(|p| p.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim_matches('"').to_string())
}

/// "PT1H30M", "P1D", "P2W" -> seconds.
fn parse_duration(v: &str) -> Option<i64> {
    let v = v.trim().strip_prefix(['+']).unwrap_or(v.trim()).strip_prefix('P')?;
    let (mut total, mut num) = (0i64, String::new());
    for c in v.chars() {
        match c {
            '0'..='9' if num.len() < 7 => num.push(c),
            'T' => {}
            _ => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += n * match c {
                    'W' => 7 * DAY,
                    'D' => DAY,
                    'H' => 3600,
                    'M' => 60,
                    'S' => 1,
                    _ => return None,
                };
            }
        }
    }
    Some(total)
}

/// "+0300" -> 10800.
fn parse_offset(v: &str) -> Option<i64> {
    let v = v.trim();
    let sign = match v.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let h: i64 = v.get(1..3)?.parse().ok()?;
    let m: i64 = v.get(3..5)?.parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}

// ------------------------------------------------------------------------------ RRULE

#[derive(Debug, Clone, Default, PartialEq)]
struct Rule {
    freq: char, // D W M Y
    interval: i64,
    count: Option<usize>,
    until: Option<When>,
    /// (n-th or 0, weekday)
    byday: Vec<(i64, i64)>,
    bymonthday: Vec<i64>,
    bymonth: Vec<i64>,
}

const WD: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

fn parse_rule(v: &str) -> Option<Rule> {
    let mut r = Rule { freq: ' ', interval: 1, ..Default::default() };
    for (k, v) in v.split(';').filter_map(|p| p.split_once('=')) {
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => {
                r.freq = match v {
                    "DAILY" => 'D',
                    "WEEKLY" => 'W',
                    "MONTHLY" => 'M',
                    "YEARLY" => 'Y',
                    _ => return None,
                }
            }
            "INTERVAL" => r.interval = v.parse::<i64>().ok().filter(|n| (1..=1000).contains(n))?,
            "COUNT" => r.count = Some(v.parse().ok()?),
            "UNTIL" => r.until = Some(parse_when(v, "")?),
            "BYDAY" => {
                for d in v.split(',') {
                    let d = d.trim();
                    let cut = d.len().checked_sub(2)?;
                    let wd = WD.iter().position(|x| Some(*x) == d.get(cut..))? as i64;
                    let n = if cut == 0 { 0 } else { d.get(..cut)?.trim_start_matches('+').parse().ok()? };
                    r.byday.push((n, wd));
                }
            }
            "BYMONTHDAY" => r.bymonthday = v.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            "BYMONTH" => r.bymonth = v.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            "WKST" => {}
            // a rule with parts this reader does not know would show wrong days
            _ => return None,
        }
    }
    (r.freq != ' ').then_some(r)
}

/// Days of a month for MONTHLY (and YEARLY with BYDAY) rules.
fn month_days(r: &Rule, y: i64, m: i64, day: i64) -> Vec<i64> {
    let (first, len) = (days_from_civil(y, m, 1), month_len(y, m));
    let mut v: Vec<i64> = if !r.byday.is_empty() {
        r.byday
            .iter()
            .flat_map(|(n, wd)| match n {
                0 => (0..len).map(|i| first + i).filter(|d| weekday(*d) == *wd).collect::<Vec<_>>(),
                n => nth_weekday(y, m, *n, *wd).into_iter().collect(),
            })
            .collect()
    } else if !r.bymonthday.is_empty() {
        r.bymonthday.iter().map(|d| if *d < 0 { len + d + 1 } else { *d }).filter(|d| (1..=len).contains(d)).map(|d| first + d - 1).collect()
    } else if day <= len {
        vec![first + day - 1]
    } else {
        Vec::new()
    };
    v.sort_unstable();
    v.dedup();
    v
}

/// Calls `f` with the wall-clock start of every occurrence in order until it returns false.
fn occurrences(start: i64, r: &Rule, f: &mut dyn FnMut(i64) -> bool) {
    let (day0, tod) = (start.div_euclid(DAY), start.rem_euclid(DAY));
    let (y0, m0, d0) = civil(day0);
    let mut n = 0usize;
    for step in 0..MAX_STEPS as i64 {
        let k = step * r.interval;
        let days: Vec<i64> = match r.freq {
            'D' => {
                let d = day0 + k;
                let wd_ok = r.byday.is_empty() || r.byday.iter().any(|(_, w)| *w == weekday(d));
                if wd_ok {
                    vec![d]
                } else {
                    Vec::new()
                }
            }
            'W' => {
                let monday = day0 - weekday(day0) + k * 7;
                let mut w: Vec<i64> = if r.byday.is_empty() { vec![weekday(day0)] } else { r.byday.iter().map(|(_, w)| *w).collect() };
                w.sort_unstable();
                w.dedup();
                w.into_iter().map(|x| monday + x).collect()
            }
            'M' => {
                let t = (y0 * 12 + m0 - 1) + k;
                month_days(r, t.div_euclid(12), t.rem_euclid(12) + 1, d0)
            }
            _ => {
                let y = y0 + k;
                if y > 2200 {
                    return;
                }
                let months = if r.bymonth.is_empty() { vec![m0] } else { r.bymonth.iter().copied().filter(|m| (1..=12).contains(m)).collect() };
                months.into_iter().flat_map(|m| month_days(r, y, m, d0)).collect()
            }
        };
        for d in days {
            if d < day0 {
                continue;
            }
            if r.freq != 'Y' && !r.bymonth.is_empty() && !r.bymonth.contains(&civil(d).1) {
                continue;
            }
            n += 1;
            if r.count.is_some_and(|c| n > c) || !f(d * DAY + tod) {
                return;
            }
        }
    }
}

// ------------------------------------------------------------------------------ time zones

#[derive(Debug, Clone, Default)]
struct Observance {
    start: i64,
    offset: i64,
    rule: Option<Rule>,
}

/// Offset of a VTIMEZONE at a wall-clock time: the observance that began last.
fn offset_at(list: &[Observance], naive: i64) -> Option<i64> {
    let mut best: Option<(i64, i64)> = None;
    for o in list {
        let onset = match &o.rule {
            None => (o.start <= naive).then_some(o.start),
            Some(r) => {
                let (y, ..) = civil(naive.div_euclid(DAY));
                let month = r.bymonth.first().copied().unwrap_or_else(|| civil(o.start.div_euclid(DAY)).1);
                let day = civil(o.start.div_euclid(DAY)).2;
                (y - 1..=y)
                    .flat_map(|y| month_days(r, y, month, day))
                    .map(|d| d * DAY + o.start.rem_euclid(DAY))
                    .filter(|t| *t <= naive && *t >= o.start && r.until.as_ref().is_none_or(|u| *t <= u.naive + DAY))
                    .max()
            }
        };
        if let Some(t) = onset {
            if best.is_none_or(|(b, _)| t > b) {
                best = Some((t, o.offset));
            }
        }
    }
    best.map(|(_, o)| o).or_else(|| list.iter().min_by_key(|o| o.start).map(|o| o.offset))
}

// ------------------------------------------------------------------------------ file

/// Unfolded content lines: (name, params, value).
fn lines(text: &str) -> Vec<(String, String, String)> {
    let mut raw: Vec<String> = Vec::new();
    for l in text.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        match l.strip_prefix([' ', '\t']) {
            Some(rest) => {
                if let Some(last) = raw.last_mut() {
                    // a huge folded value (description, attachment) is not needed whole
                    if last.len() < 16 * 1024 {
                        last.push_str(rest);
                    }
                }
            }
            None => raw.push(l.to_string()),
        }
    }
    raw.into_iter()
        .filter_map(|l| {
            let mut quoted = false;
            let colon = l.char_indices().find(|(_, c)| {
                if *c == '"' {
                    quoted = !quoted;
                }
                *c == ':' && !quoted
            })?;
            let (head, value) = (&l[..colon.0], &l[colon.0 + 1..]);
            let (name, params) = head.split_once(';').unwrap_or((head, ""));
            Some((name.to_ascii_uppercase(), params.to_string(), value.to_string()))
        })
        .collect()
}

fn unescape(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n') | Some('N') => out.push(' '),
                Some(x) => out.push(x),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, Default)]
struct Raw {
    uid: String,
    title: String,
    location: String,
    start: Option<When>,
    end: Option<When>,
    duration: Option<i64>,
    rule: Option<String>,
    exdates: Vec<When>,
    recurrence: Option<When>,
    cancelled: bool,
}

/// Events that touch `[from, to)` (unix seconds), sorted by start, at most 50. `local(naive)` turns the PC's wall-clock
/// time into unix seconds. Err — the text is not a calendar.
pub fn events(text: &str, from: i64, to: i64, local: &dyn Fn(i64) -> i64) -> Result<Vec<Event>, &'static str> {
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().to_ascii_uppercase().starts_with("BEGIN:VCALENDAR") {
        return Err("это не календарь");
    }
    let mut zones: HashMap<String, Vec<Observance>> = HashMap::new();
    let mut raws: Vec<Raw> = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let (mut tzid, mut obs, mut ev) = (String::new(), Observance::default(), Raw::default());
    for (name, params, value) in lines(text) {
        match name.as_str() {
            "BEGIN" => {
                let v = value.trim().to_ascii_uppercase();
                match v.as_str() {
                    "VEVENT" => ev = Raw::default(),
                    "STANDARD" | "DAYLIGHT" => obs = Observance::default(),
                    "VTIMEZONE" => tzid.clear(),
                    _ => {}
                }
                stack.push(v);
                if stack.len() > 8 {
                    return Err("это не календарь");
                }
            }
            "END" => {
                match stack.pop().as_deref() {
                    Some("VEVENT") => {
                        if raws.len() >= MAX_EVENTS {
                            return Err("слишком много событий");
                        }
                        raws.push(std::mem::take(&mut ev));
                    }
                    Some("STANDARD") | Some("DAYLIGHT") => zones.entry(tzid.clone()).or_default().push(std::mem::take(&mut obs)),
                    _ => {}
                };
            }
            _ => match stack.last().map(String::as_str) {
                Some("VTIMEZONE") if name == "TZID" => tzid = value.trim().to_string(),
                Some("STANDARD") | Some("DAYLIGHT") => match name.as_str() {
                    "DTSTART" => obs.start = parse_when(&value, "").map(|w| w.naive).unwrap_or(0),
                    "TZOFFSETTO" => obs.offset = parse_offset(&value).unwrap_or(0),
                    "RRULE" => obs.rule = parse_rule(&value),
                    _ => {}
                },
                Some("VEVENT") => match name.as_str() {
                    "UID" => ev.uid = value.trim().to_string(),
                    "SUMMARY" => ev.title = crate::status_d::clean(&unescape(&value), 120),
                    "LOCATION" => ev.location = crate::status_d::clean(&unescape(&value), 80),
                    "DTSTART" => ev.start = parse_when(&value, &params),
                    "DTEND" => ev.end = parse_when(&value, &params),
                    "DURATION" => ev.duration = parse_duration(&value),
                    "RRULE" => ev.rule = Some(value),
                    "EXDATE" => ev.exdates.extend(value.split(',').filter_map(|v| parse_when(v, &params))),
                    "RECURRENCE-ID" => ev.recurrence = parse_when(&value, &params),
                    "STATUS" => ev.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
                    _ => {}
                },
                _ => {}
            },
        }
    }

    let utc = |w: &When, naive: i64| -> i64 {
        match &w.zone {
            _ if w.date_only => local(naive),
            Zone::Utc => naive,
            Zone::Local => local(naive),
            Zone::Named(z) => match zones.get(z).and_then(|l| offset_at(l, naive)) {
                Some(o) => naive - o,
                None => local(naive),
            },
        }
    };
    // changed occurrences replace the ones of the series
    let moved: HashSet<(String, i64)> = raws.iter().filter_map(|r| r.recurrence.as_ref().map(|w| (r.uid.clone(), utc(w, w.naive)))).collect();
    let mut out: Vec<Event> = Vec::new();
    for r in &raws {
        let Some(s) = &r.start else { continue };
        if r.cancelled {
            continue;
        }
        let length = match (&r.end, r.duration) {
            (Some(e), _) if s.date_only => e.naive - s.naive,
            (Some(e), _) => utc(e, e.naive) - utc(s, s.naive),
            (None, Some(d)) => d,
            (None, None) if s.date_only => DAY,
            _ => 0,
        }
        .max(0);
        let mut push = |naive: i64| {
            let start = utc(s, naive);
            // whole days end at local midnight, also over a clock change
            let end = if s.date_only { local(naive + length.max(DAY)) } else { start + length };
            let touches = start < to && (end > from || (end == start && start >= from));
            if touches && out.len() < MAX_ITEMS * 20 {
                out.push(Event { title: r.title.clone(), location: r.location.clone(), start, end, all_day: s.date_only });
            }
            start
        };
        match r.rule.as_deref().map(parse_rule) {
            Some(Some(rule)) if r.recurrence.is_none() => {
                let skip: HashSet<i64> = r.exdates.iter().map(|w| utc(w, w.naive)).collect();
                let skip_days: HashSet<i64> = r.exdates.iter().filter(|w| w.date_only).map(|w| w.naive.div_euclid(DAY)).collect();
                occurrences(s.naive, &rule, &mut |naive| {
                    let start = utc(s, naive);
                    let over = rule.until.as_ref().is_some_and(|u| if u.date_only { naive.div_euclid(DAY) > u.naive.div_euclid(DAY) } else { start > utc(u, u.naive) });
                    if over || start >= to {
                        return false;
                    }
                    if !skip.contains(&start) && !skip_days.contains(&naive.div_euclid(DAY)) && !moved.contains(&(r.uid.clone(), start)) {
                        push(naive);
                    }
                    true
                });
            }
            // an unknown rule: only the event itself
            _ => {
                push(s.naive);
            }
        }
    }
    out.sort_by(|a, b| a.start.cmp(&b.start).then(a.end.cmp(&b.end)).then(a.title.cmp(&b.title)));
    out.truncate(MAX_ITEMS);
    Ok(out)
}

/// Wall-clock time of this PC -> unix seconds.
#[cfg(windows)]
pub fn local_to_unix(naive: i64) -> i64 {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Time::TzSpecificLocalTimeToSystemTime;
    let (y, m, d) = civil(naive.div_euclid(DAY));
    let t = naive.rem_euclid(DAY);
    let st = SYSTEMTIME {
        wYear: y as u16,
        wMonth: m as u16,
        wDay: d as u16,
        wHour: (t / 3600) as u16,
        wMinute: (t / 60 % 60) as u16,
        wSecond: (t % 60) as u16,
        ..Default::default()
    };
    let mut u = SYSTEMTIME::default();
    if unsafe { TzSpecificLocalTimeToSystemTime(None, &st, &mut u) }.is_err() {
        return naive;
    }
    days_from_civil(u.wYear as i64, u.wMonth as i64, u.wDay as i64) * DAY + u.wHour as i64 * 3600 + u.wMinute as i64 * 60 + u.wSecond as i64
}

#[cfg(not(windows))]
pub fn local_to_unix(naive: i64) -> i64 {
    naive
}

/// Minutes after midnight of the PC clock.
#[cfg(windows)]
pub fn local_minutes() -> u32 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    t.wHour as u32 * 60 + t.wMinute as u32
}

#[cfg(not(windows))]
pub fn local_minutes() -> u32 {
    (crate::ai::unix_now() as u64 / 60 % 1440) as u32
}
