//! HTTPS GET over WinHTTP (system proxy and certificates): update check, GitHub, YouTube RSS, calendars.
//! Redirects are never followed by WinHTTP itself: `get_follow` follows at most 3, only https and, for calendars,
//! never to a local address. Errors never contain the address (a calendar link is a secret).

use std::time::Duration;

pub const MAX_REDIRECTS: usize = 3;

/// Part of an address after `https://`.
#[derive(Debug, Clone, PartialEq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// Only `https://host[:port]/path?query`; no user names, spaces or control characters. `webcal://` = https.
pub fn parse_url(u: &str) -> Option<Url> {
    let u = u.trim();
    let lower = u.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &u[8..]
    } else if lower.starts_with("webcal://") || lower.starts_with("webcals://") {
        &u[u.find("://")? + 3..]
    } else {
        return None;
    };
    if u.len() > 4096 || rest.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return None;
    }
    let cut = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (auth, tail) = rest.split_at(cut);
    if auth.contains('@') {
        return None;
    }
    let (host, port) = match auth.strip_prefix('[') {
        Some(v6) => {
            let (h, p) = v6.split_once(']')?;
            (h.to_string(), p.strip_prefix(':').map(|p| p.parse().ok()).unwrap_or(Some(443))?)
        }
        None => match auth.split_once(':') {
            Some((h, p)) => (h.to_string(), p.parse().ok()?),
            None => (auth.to_string(), 443),
        },
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    let tail = tail.split('#').next().unwrap_or("");
    let path = if tail.starts_with('/') { tail.to_string() } else { format!("/{tail}") };
    Some(Url { host, port, path })
}

/// Address a redirect must not lead to: this PC, the home network, link-local. (`198.18/15` and `fc00::/8` are what
/// fake-IP DNS of VPN routers gives for usual sites, so they are allowed.)
pub fn is_local_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v) => crate::util::is_private(ip) || v.is_link_local() || v.is_unspecified() || v.is_broadcast() || v.is_multicast(),
        std::net::IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(m) => is_local_ip(std::net::IpAddr::V4(m)),
            None => v.is_loopback() || v.is_unspecified() || v.is_multicast() || (v.segments()[0] & 0xffc0) == 0xfe80 || (v.segments()[0] & 0xff00) == 0xfd00,
        },
    }
}

/// Does the host name lead to a local address (or not resolve at all)?
fn leads_home(u: &Url) -> bool {
    use std::net::ToSocketAddrs;
    if u.host.eq_ignore_ascii_case("localhost") || u.host.to_ascii_lowercase().ends_with(".localhost") {
        return true;
    }
    match (u.host.as_str(), u.port).to_socket_addrs() {
        Ok(list) => {
            let list: Vec<_> = list.collect();
            list.is_empty() || list.iter().any(|a| is_local_ip(a.ip()))
        }
        Err(_) => true,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Resp {
    pub code: u32,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub location: Option<String>,
    /// x-ratelimit-remaining / x-ratelimit-reset (GitHub)
    pub rate_left: Option<u64>,
    pub rate_reset: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// the address is not https or is malformed
    BadUrl,
    NoLink,
    TooBig,
    /// a redirect to http, to a local address, or too many of them
    Redirect,
}

impl Fail {
    pub fn text(&self) -> &'static str {
        match self {
            Fail::BadUrl => "нужна ссылка https://",
            Fail::NoLink => "нет связи",
            Fail::TooBig => "слишком большой ответ",
            Fail::Redirect => "перенаправление не разрешено",
        }
    }
}

/// Where a redirect leads: absolute https, `//host/…` or `/path`; None = not allowed.
pub fn redirect_target(from: &Url, location: &str) -> Option<Url> {
    let l = location.trim();
    if l.starts_with("//") {
        return parse_url(&format!("https:{l}"));
    }
    if l.starts_with('/') {
        return parse_url(&format!("https://{}:{}{l}", from.host, from.port));
    }
    if l.to_ascii_lowercase().starts_with("https://") {
        return parse_url(l);
    }
    None
}

/// GET with at most 3 redirects. `no_local`: a redirect must not lead into the home network.
pub fn get_follow(url: &str, headers: &[(&str, &str)], max: usize, timeout: Duration, no_local: bool) -> Result<Resp, Fail> {
    let mut u = parse_url(url).ok_or(Fail::BadUrl)?;
    for _ in 0..=MAX_REDIRECTS {
        let r = get(&u, headers, max, timeout)?;
        if !matches!(r.code, 301 | 302 | 303 | 307 | 308) {
            return Ok(r);
        }
        u = redirect_target(&u, r.location.as_deref().unwrap_or("")).ok_or(Fail::Redirect)?;
        if no_local && leads_home(&u) {
            return Err(Fail::Redirect);
        }
    }
    Err(Fail::Redirect)
}

#[cfg(windows)]
pub fn get(u: &Url, headers: &[(&str, &str)], max: usize, timeout: Duration) -> Result<Resp, Fail> {
    use std::ffi::c_void;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    /// WinHTTP handle closed on drop.
    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }
    let opt = |h: &H, o: u32, v: u32| unsafe { WinHttpSetOption(Some(h.0 as *const c_void), o, Some(&v.to_ne_bytes())) };
    let ms = timeout.as_millis() as i32;
    let ua = format!("Ven4Docking-Agent/{}", crate::config::AGENT_VERSION);
    unsafe {
        let s = H(WinHttpOpen(&HSTRING::from(ua), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if s.0.is_null() || WinHttpSetTimeouts(s.0, ms, ms, ms, ms).is_err() {
            return Err(Fail::NoLink);
        }
        let c = H(WinHttpConnect(s.0, &HSTRING::from(u.host.as_str()), u.port, 0));
        if c.0.is_null() {
            return Err(Fail::NoLink);
        }
        let r = H(WinHttpOpenRequest(c.0, &HSTRING::from("GET"), &HSTRING::from(u.path.as_str()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() {
            return Err(Fail::NoLink);
        }
        opt(&r, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER).map_err(|_| Fail::NoLink)?;
        // no saved logins (every request has its own session, nothing is kept between them); gzip is unpacked by WinHTTP
        opt(&r, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_AUTHENTICATION).map_err(|_| Fail::NoLink)?;
        let _ = opt(&r, WINHTTP_OPTION_DECOMPRESSION, WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE);
        let head: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        let head: Vec<u16> = head.encode_utf16().collect();
        WinHttpSendRequest(r.0, if head.is_empty() { None } else { Some(&head) }, None, 0, 0, 0).map_err(|_| Fail::NoLink)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(|_| Fail::NoLink)?;
        let mut code = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as *mut c_void), &mut len, std::ptr::null_mut())
            .map_err(|_| Fail::NoLink)?;
        let header = |name: &str| -> Option<String> {
            let mut buf = vec![0u16; 4096];
            let mut len = (buf.len() * 2) as u32;
            WinHttpQueryHeaders(r.0, WINHTTP_QUERY_CUSTOM, &HSTRING::from(name), Some(buf.as_mut_ptr() as *mut c_void), &mut len, std::ptr::null_mut()).ok()?;
            Some(String::from_utf16_lossy(&buf[..len as usize / 2]))
        };
        let mut out = Resp {
            code,
            etag: header("ETag"),
            location: header("Location"),
            rate_left: header("X-RateLimit-Remaining").and_then(|v| v.trim().parse().ok()),
            rate_reset: header("X-RateLimit-Reset").and_then(|v| v.trim().parse().ok()),
            body: Vec::new(),
        };
        let started = std::time::Instant::now();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(r.0, &mut avail).map_err(|_| Fail::NoLink)?;
            if avail == 0 {
                return Ok(out);
            }
            let start = out.body.len();
            if start + avail as usize > max {
                return Err(Fail::TooBig);
            }
            out.body.resize(start + avail as usize, 0);
            let mut got = 0u32;
            WinHttpReadData(r.0, out.body[start..].as_mut_ptr() as *mut c_void, avail, &mut got).map_err(|_| Fail::NoLink)?;
            out.body.truncate(start + got as usize);
            // a server that drips bytes must not hold the thread
            if started.elapsed() > timeout * 3 {
                return Err(Fail::NoLink);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn get(_u: &Url, _headers: &[(&str, &str)], _max: usize, _timeout: Duration) -> Result<Resp, Fail> {
    Err(Fail::NoLink)
}
