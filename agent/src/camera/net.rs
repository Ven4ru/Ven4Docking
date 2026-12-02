//! The network the phone reaches the PC through, and whether the camera may work there (spec 1.3 §8, variant 1).
//!
//! A network Windows marks as private (or a domain) is open. A public one opens only when the person confirmed in
//! the editor that it is theirs («Это ваша сеть? Запомнить»). The network is remembered by its router — the MAC of
//! the default gateway — not by the Wi-Fi name: another router with the same name stays closed. The list lives in
//! `networks.json` next to config.json and is changed only through the editor API.

use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Private,
    Public,
    Domain,
    Unknown,
}

/// The network of one interface: Windows category, name (Wi-Fi or network name) and the gateway MAC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetInfo {
    pub category: Category,
    pub name: String,
    pub gateway_mac: Option<String>,
}

/// A public network the person confirmed as theirs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedNet {
    pub gateway_mac: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// the camera may work
    Open,
    /// public and not confirmed: the editor asks «Это ваша сеть?»
    Ask,
    /// public without a gateway: nothing to remember, the camera stays off
    Closed,
}

pub fn verdict(n: &NetInfo, trusted: &[TrustedNet]) -> Verdict {
    match n.category {
        Category::Private | Category::Domain => Verdict::Open,
        Category::Public | Category::Unknown => match &n.gateway_mac {
            Some(m) if trusted.iter().any(|t| t.gateway_mac.eq_ignore_ascii_case(m)) => Verdict::Open,
            Some(_) => Verdict::Ask,
            None => Verdict::Closed,
        },
    }
}

/// `aa:bb:cc:dd:ee:ff`; `None` for anything but a real 6-byte address.
pub fn mac_text(b: &[u8]) -> Option<String> {
    (b.len() == 6 && b.iter().any(|&x| x != 0) && b.iter().any(|&x| x != 0xff)).then(|| b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(":"))
}

/// A MAC as the editor may send it: six hex pairs with `:` or `-`, lower-cased.
pub fn parse_mac(s: &str) -> Option<String> {
    let parts: Vec<&str> = s.trim().split([':', '-']).collect();
    if parts.len() != 6 || parts.iter().any(|p| p.len() != 2) {
        return None;
    }
    let b: Option<Vec<u8>> = parts.iter().map(|p| u8::from_str_radix(p, 16).ok()).collect();
    mac_text(&b?)
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    #[serde(default)]
    networks: Vec<TrustedNet>,
}

/// The confirmed networks; an unreadable file is an empty list.
pub fn load(path: &Path) -> Vec<TrustedNet> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let f: File = serde_json::from_str(&text).unwrap_or_default();
    f.networks.into_iter().filter_map(|t| parse_mac(&t.gateway_mac).map(|m| TrustedNet { gateway_mac: m, name: t.name })).collect()
}

pub fn save(path: &Path, list: &[TrustedNet]) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(&File { networks: list.to_vec() }).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// The network of the interface that reaches `peer` (the phone), or of the default route without one.
/// Blocking (IP Helper and the Network List Manager): call off the async threads.
#[cfg(windows)]
pub fn probe(peer: Option<IpAddr>) -> Option<NetInfo> {
    use std::net::Ipv4Addr;
    use windows::Win32::NetworkManagement::IpHelper::GetBestInterface;
    let target = match peer {
        Some(IpAddr::V4(a)) => a,
        // any public address works: only the route matters
        _ => Ipv4Addr::new(8, 8, 8, 8),
    };
    let mut idx = 0u32;
    if unsafe { GetBestInterface(u32::from_ne_bytes(target.octets()), &mut idx) } != 0 {
        return None;
    }
    let (adapter, gateway) = win::adapter(idx)?;
    let gateway_mac = gateway.and_then(|g| win::neighbour_mac(idx, g));
    let (category, name) = win::category(&adapter).unwrap_or((Category::Unknown, String::new()));
    Some(NetInfo { category, name, gateway_mac })
}

#[cfg(not(windows))]
pub fn probe(_peer: Option<IpAddr>) -> Option<NetInfo> {
    None
}

#[cfg(windows)]
mod win {
    use super::Category;
    use std::net::Ipv4Addr;
    use windows::core::GUID;
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GetIpNetEntry2, ResolveIpNetEntry2, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH, MIB_IPNET_ROW2,
    };
    use windows::Win32::Networking::NetworkListManager::{
        INetworkConnection, INetworkListManager, NetworkListManager, NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED, NLM_NETWORK_CATEGORY_PRIVATE,
        NLM_NETWORK_CATEGORY_PUBLIC,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

    /// The adapter's id (its GUID) and its first IPv4 gateway.
    pub fn adapter(idx: u32) -> Option<(GUID, Option<Ipv4Addr>)> {
        unsafe {
            let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_INCLUDE_GATEWAYS;
            let mut size = 16 * 1024u32;
            let mut buf: Vec<u64> = Vec::new();
            for _ in 0..3 {
                buf = vec![0u64; size as usize / 8 + 1];
                let r = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size);
                if r == 0 {
                    break;
                }
                if r != 111 {
                    // anything but ERROR_BUFFER_OVERFLOW
                    return None;
                }
            }
            let mut a = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !a.is_null() {
                let ad = &*a;
                if ad.Anonymous1.Anonymous.IfIndex == idx {
                    let name = ad.AdapterName.to_string().ok()?;
                    let guid = GUID::try_from(name.trim_matches(|c| c == '{' || c == '}')).ok()?;
                    let mut gw = None;
                    let mut g = ad.FirstGatewayAddress;
                    while !g.is_null() && gw.is_none() {
                        let sa = (*g).Address.lpSockaddr;
                        if !sa.is_null() && (*sa).sa_family == AF_INET {
                            let o = (*(sa as *const SOCKADDR_IN)).sin_addr.S_un.S_addr.to_ne_bytes();
                            gw = Some(Ipv4Addr::new(o[0], o[1], o[2], o[3]));
                        }
                        g = (*g).Next;
                    }
                    return Some((guid, gw));
                }
                a = ad.Next;
            }
            None
        }
    }

    /// MAC of a neighbour on this interface: from the neighbour cache, or asked on the network (ARP) once.
    pub fn neighbour_mac(idx: u32, ip: Ipv4Addr) -> Option<String> {
        unsafe {
            let mut row = MIB_IPNET_ROW2 { InterfaceIndex: idx, ..Default::default() };
            row.Address.Ipv4 = SOCKADDR_IN { sin_family: AF_INET, ..Default::default() };
            row.Address.Ipv4.sin_addr.S_un.S_addr = u32::from_ne_bytes(ip.octets());
            let mut found = GetIpNetEntry2(&mut row).is_ok();
            let mac = |r: &MIB_IPNET_ROW2| super::mac_text(&r.PhysicalAddress[..(r.PhysicalAddressLength as usize).min(32)]);
            if !found || mac(&row).is_none() {
                found = ResolveIpNetEntry2(&mut row, None).is_ok();
            }
            if found {
                mac(&row)
            } else {
                None
            }
        }
    }

    /// Windows category and name of the network on this adapter (Network List Manager).
    pub fn category(adapter: &GUID) -> Option<(Category, String)> {
        let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let r = (|| unsafe {
            let nlm: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
            let conns = nlm.GetNetworkConnections().ok()?;
            loop {
                let mut one: [Option<INetworkConnection>; 1] = [None];
                let mut got = 0u32;
                if conns.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                    return None;
                }
                let Some(c) = one[0].take() else { return None };
                if c.GetAdapterId().ok().as_ref() != Some(adapter) {
                    continue;
                }
                let net = c.GetNetwork().ok()?;
                let cat = match net.GetCategory().ok()? {
                    NLM_NETWORK_CATEGORY_PRIVATE => Category::Private,
                    NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED => Category::Domain,
                    NLM_NETWORK_CATEGORY_PUBLIC => Category::Public,
                    _ => Category::Unknown,
                };
                return Some((cat, net.GetName().map(|b| b.to_string()).unwrap_or_default()));
            }
        })();
        if inited {
            unsafe { CoUninitialize() };
        }
        r
    }
}
