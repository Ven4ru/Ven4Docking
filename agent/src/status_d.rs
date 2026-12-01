//! status.d (spec 1.2 §3): other programs drop `*.json` files with their state, the agent only reads them.
//! Foreign input: at most 32 files of 8 KB, no reparse points (links, junctions), every text is cut and cleaned.

use crate::ai::parse_iso8601;
use crate::config::valid_id;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const MAX_FILES: usize = 32;
pub const MAX_BYTES: u64 = 8 * 1024;
pub const MAX_TITLE: usize = 64;
pub const MAX_VALUE: usize = 32;
pub const MAX_TEXT: usize = 200;
pub const DEFAULT_TTL: u64 = 3600;
pub const MIN_TTL: u64 = 10;
pub const MAX_TTL: u64 = 604_800;
/// A `ts` further than this in the future is not trusted.
const FUTURE: f64 = 300.0;

/// One valid file.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// ok | warn | bad
    pub state: String,
    pub value: String,
    pub text: String,
    pub ts: f64,
    pub ttl: u64,
}

impl Item {
    pub fn stale(&self, now: f64) -> bool {
        now - self.ts > self.ttl as f64
    }

    /// What the panel gets: an expired item has no value and text.
    pub fn view(&self, now: f64) -> Value {
        let stale = self.stale(now);
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("title".into(), json!(self.title));
        o.insert("state".into(), json!(if stale { "stale" } else { self.state.as_str() }));
        if !stale && !self.value.is_empty() {
            o.insert("value".into(), json!(self.value));
        }
        if !stale && !self.text.is_empty() {
            o.insert("text".into(), json!(self.text));
        }
        o.insert("ts".into(), json!(self.ts));
        o.insert("ttl".into(), json!(self.ttl));
        Value::Object(o)
    }
}

/// Text of a foreign program: no control or direction-changing characters, whitespace collapsed, at most `max` characters.
pub fn clean(s: &str, max: usize) -> String {
    let bidi = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
    let spaced: String = s.chars().take(max * 8 + 64).filter(|c| !bidi(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= max {
        return joined;
    }
    let mut cut: String = joined.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// Parses one file. `mtime` replaces a missing or future `ts`.
pub fn parse(text: &str, mtime: f64, now: f64) -> Result<Item, String> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("не JSON: {e}"))?;
    let o = v.as_object().ok_or("нужен объект {…}")?;
    let field = |k: &str| o.get(k).and_then(Value::as_str);
    let id = field("id").ok_or("нет поля id")?;
    if !valid_id(id) {
        return Err("id: только латиница, цифры, «-» и «_», до 64 знаков".into());
    }
    let state = field("state").ok_or("нет поля state")?;
    if !matches!(state, "ok" | "warn" | "bad") {
        return Err("state: ok, warn или bad".into());
    }
    let short = |k: &str, max: usize| match o.get(k) {
        Some(Value::String(s)) => clean(s, max),
        Some(Value::Number(n)) => clean(&n.to_string(), max),
        _ => String::new(),
    };
    let ts = match o.get("ts") {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => parse_iso8601(s),
        None | Some(Value::Null) => Some(mtime),
        _ => None,
    };
    let ts = ts.filter(|t| t.is_finite() && *t > 0.0).ok_or("ts: время Unix в секундах или RFC 3339")?;
    let ts = if ts > now + FUTURE { mtime.min(now) } else { ts };
    let ttl = match o.get("ttl") {
        None | Some(Value::Null) => DEFAULT_TTL,
        Some(n) => n.as_u64().filter(|n| (MIN_TTL..=MAX_TTL).contains(n)).ok_or("ttl: от 10 до 604800 секунд")?,
    };
    let title = short("title", MAX_TITLE);
    Ok(Item {
        id: id.to_string(),
        title: if title.is_empty() { id.to_string() } else { title },
        state: state.to_string(),
        value: short("value", MAX_VALUE),
        text: short("text", MAX_TEXT),
        ts,
        ttl,
    })
}

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// Is the folder itself a plain folder (not a link or a junction)?
#[cfg(windows)]
fn plain_dir(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

#[cfg(not(windows))]
fn plain_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// Opens a plain file without following links; the check is made on the open handle.
#[cfg(windows)]
fn open_plain(p: &Path) -> Result<(std::fs::File, std::fs::Metadata), String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let f = std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(p).map_err(|e| e.to_string())?;
    let m = f.metadata().map_err(|e| e.to_string())?;
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !m.is_file() {
        return Err("это ссылка, а не файл".into());
    }
    Ok((f, m))
}

#[cfg(not(windows))]
fn open_plain(p: &Path) -> Result<(std::fs::File, std::fs::Metadata), String> {
    let l = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    if !l.is_file() {
        return Err("это ссылка, а не файл".into());
    }
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let m = f.metadata().map_err(|e| e.to_string())?;
    Ok((f, m))
}

fn unix(t: SystemTime) -> f64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

struct Cached {
    path: PathBuf,
    mtime: f64,
    len: u64,
    parsed: Result<Item, String>,
}

/// Reader of the folder: files that did not change (time + size) are not read again.
#[derive(Default)]
pub struct StatusDir {
    cache: Vec<Cached>,
}

/// Result of one scan.
#[derive(Debug, Default)]
pub struct Scan {
    pub items: Vec<Item>,
    /// (file name, what is wrong)
    pub errors: Vec<(String, String)>,
}

impl StatusDir {
    pub fn scan(&mut self, dir: &Path, now: f64) -> Scan {
        let mut out = Scan::default();
        if !plain_dir(dir) {
            self.cache.clear();
            return out;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return out };
        let mut files: Vec<PathBuf> =
            rd.take(4096).filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))).collect();
        files.sort();
        for extra in files.iter().skip(MAX_FILES) {
            out.errors.push((name(extra), format!("больше {MAX_FILES} файлов")));
            if out.errors.len() >= MAX_FILES {
                break;
            }
        }
        files.truncate(MAX_FILES);
        let mut old = std::mem::take(&mut self.cache);
        for p in files {
            let (parsed, mtime, len) = match open_plain(&p) {
                Err(e) => (Err(e), -1.0, 0),
                Ok((f, m)) => {
                    let (mtime, len) = (m.modified().map(unix).unwrap_or(0.0), m.len());
                    match old.iter().position(|c| c.path == p && c.mtime == mtime && c.len == len) {
                        Some(i) => (old.swap_remove(i).parsed, mtime, len),
                        None => (read(f, len).and_then(|t| parse(&t, mtime, now)), mtime, len),
                    }
                }
            };
            match &parsed {
                Ok(it) if out.items.iter().any(|x| x.id == it.id) => out.errors.push((name(&p), format!("id «{}» уже занят другим файлом", it.id))),
                Ok(it) => out.items.push(it.clone()),
                Err(e) => out.errors.push((name(&p), e.clone())),
            }
            self.cache.push(Cached { path: p, mtime, len, parsed });
        }
        out
    }
}

fn read(f: std::fs::File, len: u64) -> Result<String, String> {
    use std::io::Read;
    if len > MAX_BYTES {
        return Err(format!("больше {} КБ", MAX_BYTES / 1024));
    }
    let mut buf = Vec::new();
    f.take(MAX_BYTES + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_BYTES {
        return Err(format!("больше {} КБ", MAX_BYTES / 1024));
    }
    String::from_utf8(buf).map_err(|_| "файл не в UTF-8".into())
}

fn name(p: &Path) -> String {
    clean(&p.file_name().unwrap_or_default().to_string_lossy(), 80)
}
