//! `ven4docking-agent.exe --monitor install|remove` (elevated, from the editor; spec 1.4 §4.1, SEAMS §2).
//!
//! install: checks the driver files against module.json, copies them to `%ProgramData%\Ven4Docking\vdd\driver\` and
//! the settings to `%ProgramData%\Ven4Docking\vdd\vdd_settings.xml` (writable by the installing user, so the agent
//! adds resolutions without elevation), points the driver there (`VDDPATH`), trusts the driver's publisher (no
//! «trust this publisher?» window), creates the root device `Root\MttVDD` through SetupAPI and installs the driver on
//! it, detaches the new screen from the desktop and adds the firewall rule «Ven4Docking adb» (adb.exe of the editor,
//! 127.0.0.1 only). A second install updates the files and the driver, no second device.
//! remove: the device, the driver package, the certificate (unless it was trusted before Ven4Docking), the registry
//! value, the folder and the rule.
//! 1.4.1: only the driver files pinned in this agent are installed (`PINNED`).
//! Exit code 0 — done; otherwise one line in Russian on stderr.

use super::{module_dir, sha256_file, ModuleInfo};
use std::path::{Path, PathBuf};

pub const HWID: &str = r"Root\MttVDD";
pub const FW_RULE: &str = "Ven4Docking adb";
pub const DRIVER_FILES: [&str; 3] = ["MttVDD.inf", "MttVDD.dll", "mttvdd.cat"];

/// SHA-256 of the driver this agent installs (`monitor/vdd`, Virtual Display Driver 25.7.23). module.json lives in a
/// folder the user can write, so the elevated step trusts only these bytes: a swapped package cannot make Windows trust
/// another publisher or load another driver. A new driver comes with a new agent (the module has the agent's version).
pub const PINNED: [(&str, &str); 3] = [
    ("MttVDD.inf", "550d211fe481e74dfe3f9d724ed78be48b3a9113405965d683d9373e8d672f5d"),
    ("MttVDD.dll", "c9ca837f57a98fbd43bc416a7f535a95843626e7759eaf85cf0cd7ce334dbb05"),
    ("mttvdd.cat", "08a0093fc9b2e32b287a6f8a77ca4de0a31830d29fc33d2b13a918dc859468f6"),
];

/// `%ProgramData%\Ven4Docking\vdd\publisher-kept`: the driver's publisher was in TrustedPublisher before Ven4Docking,
/// so removal leaves it there. No mark (also every 1.4.0 install) — Ven4Docking trusted it and takes it out.
const PUBLISHER_KEPT: &str = "publisher-kept";

/// The driver files in `driver_dir` are the pinned ones.
pub fn check_pinned(driver_dir: &Path) -> Result<(), String> {
    for (f, want) in PINNED {
        let p = driver_dir.join(f);
        let got = sha256_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if !got.eq_ignore_ascii_case(want) {
            return Err(format!("файл драйвера {} не тот, что выпущен с этой версией Ven4Docking — переустановите модуль «Монитор»", p.display()));
        }
    }
    Ok(())
}

/// Whether removal must leave the publisher trusted. `trusted_before` — the certificate was in TrustedPublisher
/// before this install; `kept` — the «kept» mark is there already; `ours_before` — our driver was installed before
/// (then the certificate there is our own trust, from this or an earlier version).
pub fn publisher_kept(trusted_before: bool, kept: bool, ours_before: bool) -> bool {
    trusted_before && (kept || !ours_before)
}

pub fn program_data_dir() -> PathBuf {
    crate::camera::install::program_data_dir()
}

pub fn vdd_dir() -> PathBuf {
    program_data_dir().join("vdd")
}

pub fn run_cli(action: &str) -> i32 {
    let r = match action {
        "install" => install(),
        "remove" => remove(),
        _ => {
            eprintln!("использование: ven4docking-agent.exe --monitor install|remove");
            return 2;
        }
    };
    match r {
        Ok(()) => {
            tracing::info!("monitor {action}: done");
            0
        }
        Err(e) => {
            tracing::warn!("monitor {action}: {e}");
            eprintln!("{}", e.replace(['\r', '\n'], " "));
            1
        }
    }
}

/// Files of module.json under `driver/` that must match (all three driver files are required).
pub fn check_files(dir: &Path, info: &ModuleInfo) -> Result<(), String> {
    for f in DRIVER_FILES {
        let key = format!("driver/{f}");
        let want = info.files.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)).map(|(_, v)| v).ok_or_else(|| format!("в module.json нет SHA-256 файла {key}"))?;
        let p = dir.join("driver").join(f);
        let got = sha256_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if !got.eq_ignore_ascii_case(want) {
            return Err(format!("SHA-256 файла {} не совпадает с module.json", p.display()));
        }
    }
    for (k, want) in &info.files {
        let p = dir.join(k.replace('/', "\\"));
        if p.is_file() {
            let got = sha256_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            if !got.eq_ignore_ascii_case(want) {
                return Err(format!("SHA-256 файла {} не совпадает с module.json", p.display()));
            }
        }
    }
    Ok(())
}

fn exe_dir() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())?.parent().map(Path::to_path_buf).ok_or_else(|| "нет папки программы".into())
}

fn install() -> Result<(), String> {
    let dir = module_dir(&exe_dir()?);
    let info = ModuleInfo::read(&dir).ok_or_else(|| format!("модуль «Монитор» не найден: {}", dir.join("module.json").display()))?;
    check_files(&dir, &info)?;
    check_pinned(&dir.join("driver"))?;
    let root = vdd_dir();
    let drv = root.join("driver");
    // our driver was installed before (by 1.4.0 too, which left no mark)
    let ours_before = drv.join("mttvdd.cat").is_file();
    std::fs::create_dir_all(&drv).map_err(|e| format!("{}: {e}", drv.display()))?;
    crate::camera::install::secure_dir(&program_data_dir())?;
    crate::camera::install::secure_dir(&root)?;
    for f in DRIVER_FILES.iter().chain(["LICENSE"].iter()) {
        let src = dir.join("driver").join(f);
        if !src.is_file() {
            continue;
        }
        let dst = drv.join(f);
        if std::fs::copy(&src, &dst).is_err() {
            // held by Windows: move aside, delete at reboot
            let old = drv.join(format!("{f}.{}.old", std::process::id()));
            std::fs::rename(&dst, &old).map_err(|e| format!("{}: {e}", dst.display()))?;
            crate::camera::install::delete_at_reboot(&old);
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        }
    }
    let settings = root.join("vdd_settings.xml");
    let template = dir.join("driver").join("vdd_settings.xml");
    if !settings.is_file() || !std::fs::read_to_string(&settings).is_ok_and(|t| t.contains("<resolutions>")) {
        std::fs::copy(&template, &settings).map_err(|e| format!("{}: {e}", template.display()))?;
    }
    win::settings_writable_by_user(&settings)?;
    win::set_vddpath(&root)?;
    let cat = drv.join("mttvdd.cat");
    // the copies in ProgramData (admin-only folder) are checked again: they are what Windows installs
    check_pinned(&drv)?;
    tracing::info!("monitor install: files, settings and VDDPATH done; trusting the publisher");
    let kept = root.join(PUBLISHER_KEPT);
    let trusted_before = win::publisher_trusted(&cat)?;
    win::trust_publisher(&cat)?;
    if publisher_kept(trusted_before, kept.is_file(), ours_before) {
        tracing::info!("monitor install: the publisher was trusted before Ven4Docking, it stays on removal");
        std::fs::write(&kept, b"").map_err(|e| format!("{}: {e}", kept.display()))?;
    } else {
        let _ = std::fs::remove_file(&kept);
    }
    tracing::info!("monitor install: publisher trusted; installing the device");
    win::install_device(&drv.join("MttVDD.inf"))?;
    // the new screen appears on the desktop by itself: take it off until the mode is turned on
    let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        match super::vdisplay::detach_if_attached() {
            Ok(true) => break,
            Ok(false) if super::vdisplay::driver_present() => break,
            _ => {}
        }
        if std::time::Instant::now() > end {
            tracing::warn!("monitor install: the driver's screen did not show up in 15 s");
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    add_firewall_rule()?;
    Ok(())
}

fn remove() -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(e) = super::vdisplay::detach_if_attached() {
        tracing::info!("monitor remove: detach: {e}");
    }
    let root = vdd_dir();
    let cat = root.join("driver").join("mttvdd.cat");
    // the certificate is found by the catalog, read it before the files go; only one Ven4Docking trusted goes
    if cat.is_file() && !root.join(PUBLISHER_KEPT).is_file() {
        if let Err(e) = win::untrust_publisher(&cat) {
            errors.push(e);
        }
    }
    if let Err(e) = win::remove_devices() {
        errors.push(e);
    }
    if let Err(e) = win::clear_vddpath(&root) {
        errors.push(e);
    }
    if root.exists() {
        remove_tree(&root);
    }
    let pd = program_data_dir();
    if pd.exists() && std::fs::remove_dir(&pd).is_err() {
        // the camera module may still keep its files there
    }
    let _ = crate::firewall::netsh(&format!("advfirewall firewall delete rule name=\"{FW_RULE}\""));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn remove_tree(p: &Path) {
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                remove_tree(&e.path());
            }
        }
        if std::fs::remove_dir(p).is_err() {
            crate::camera::install::delete_at_reboot(p);
        }
    } else if std::fs::remove_file(p).is_err() {
        crate::camera::install::delete_at_reboot(p);
    }
}

fn add_firewall_rule() -> Result<(), String> {
    let adb = super::adb::adb_path();
    let a = adb.display().to_string();
    if a.contains('"') || !adb.is_absolute() {
        return Err(format!("плохой путь adb: {a}"));
    }
    let _ = crate::firewall::netsh(&format!("advfirewall firewall delete rule name=\"{FW_RULE}\""));
    crate::firewall::netsh(&format!("advfirewall firewall add rule name=\"{FW_RULE}\" dir=in action=allow program=\"{a}\" remoteip=127.0.0.1 profile=any"))
        .map_err(|e| format!("правило брандмауэра: {e}"))
}

/// `REG_MULTI_SZ` of one string (UTF-16LE, two terminators).
pub fn multi_sz(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0, 0]).flat_map(|c| c.to_le_bytes()).collect()
}

/// Strings of a `REG_MULTI_SZ` buffer.
pub fn parse_multi_sz(b: &[u8]) -> Vec<String> {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    w.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(not(windows))]
mod win {
    use std::path::Path;
    pub fn settings_writable_by_user(_p: &Path) -> Result<(), String> {
        Err("только Windows".into())
    }
    pub fn set_vddpath(_p: &Path) -> Result<(), String> {
        Err("только Windows".into())
    }
    pub fn clear_vddpath(_p: &Path) -> Result<(), String> {
        Ok(())
    }
    pub fn trust_publisher(_p: &Path) -> Result<(), String> {
        Err("только Windows".into())
    }
    pub fn publisher_trusted(_p: &Path) -> Result<bool, String> {
        Err("только Windows".into())
    }
    pub fn untrust_publisher(_p: &Path) -> Result<(), String> {
        Ok(())
    }
    pub fn install_device(_p: &Path) -> Result<(), String> {
        Err("только Windows".into())
    }
    pub fn remove_devices() -> Result<(), String> {
        Ok(())
    }
}

#[cfg(windows)]
mod win {
    use super::{multi_sz, parse_multi_sz, HWID};
    use crate::monitor::vdisplay::VDD_REG_KEY;
    use std::path::Path;
    use windows::core::{GUID, HSTRING, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Foundation::{LocalFree, HLOCAL, HWND};
    use windows::Win32::Security::Cryptography::*;
    use windows::Win32::System::Registry::*;

    fn werr(what: &str, e: windows::core::Error) -> String {
        format!("{what}: {}", e.message().trim())
    }

    /// The installing user may write the settings file (the agent adds resolutions without elevation).
    pub fn settings_writable_by_user(p: &Path) -> Result<(), String> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Security::Authorization::*;
        use windows::Win32::Security::*;
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        unsafe {
            let mut tok = windows::Win32::Foundation::HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).map_err(|e| werr("токен процесса", e))?;
            let mut need = 0u32;
            let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut need);
            let mut buf = vec![0u8; need as usize];
            let r = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), need, &mut need);
            let _ = CloseHandle(tok);
            r.map_err(|e| werr("токен процесса", e))?;
            let tu = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut s = windows::core::PWSTR::null();
            ConvertSidToStringSidW(tu.User.Sid, &mut s).map_err(|e| werr("SID", e))?;
            let sid = s.to_string().unwrap_or_default();
            let _ = LocalFree(Some(HLOCAL(s.0 as _)));
            let sddl = format!("D:PAI(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;LS)(A;;0x12019f;;;{sid})");
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(sddl), SDDL_REVISION_1, &mut sd, None).map_err(|e| werr("права файла", e))?;
            let mut present = windows::core::BOOL(0);
            let mut def = windows::core::BOOL(0);
            let mut dacl: *mut ACL = std::ptr::null_mut();
            let r = GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut def).map_err(|e| werr("права файла", e)).and_then(|_| {
                let e = SetNamedSecurityInfoW(&HSTRING::from(p.as_os_str()), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, None, None, Some(dacl), None);
                if e.is_ok() {
                    Ok(())
                } else {
                    Err(format!("{}: права: {}", p.display(), windows::core::Error::from(e.to_hresult()).message().trim()))
                }
            });
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            r
        }
    }

    pub fn set_vddpath(dir: &Path) -> Result<(), String> {
        let mut k = HKEY::default();
        let e = unsafe { RegCreateKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(VDD_REG_KEY), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut k, None) };
        if e.is_err() {
            return Err(format!("реестр {VDD_REG_KEY}: {}", windows::core::Error::from(e.to_hresult()).message().trim()));
        }
        let v: Vec<u8> = dir.display().to_string().encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect();
        let r = unsafe { RegSetValueExW(k, &HSTRING::from("VDDPATH"), None, REG_SZ, Some(&v)) };
        unsafe {
            let _ = RegCloseKey(k);
        }
        if r.is_err() {
            return Err(format!("реестр VDDPATH: {}", windows::core::Error::from(r.to_hresult()).message().trim()));
        }
        Ok(())
    }

    /// Removes `VDDPATH` when it points to our folder (and the key when it is empty then).
    pub fn clear_vddpath(dir: &Path) -> Result<(), String> {
        let cur = crate::monitor::vdisplay::vddpath_reg();
        if cur.is_some_and(|c| Path::new(&c) == dir) {
            let e = unsafe { RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(VDD_REG_KEY), &HSTRING::from("VDDPATH")) };
            if e.is_err() {
                return Err(format!("реестр VDDPATH: {}", windows::core::Error::from(e.to_hresult()).message().trim()));
            }
            // empty key and its empty parent go too (no error if something else lives there)
            unsafe {
                let _ = RegDeleteKeyW(HKEY_LOCAL_MACHINE, &HSTRING::from(VDD_REG_KEY));
                let _ = RegDeleteKeyW(HKEY_LOCAL_MACHINE, &HSTRING::from(r"SOFTWARE\MikeTheTech"));
            }
        }
        Ok(())
    }

    const ENC: CERT_QUERY_ENCODING_TYPE = CERT_QUERY_ENCODING_TYPE(X509_ASN_ENCODING.0 | PKCS_7_ASN_ENCODING.0);

    /// The signer certificate of a catalog file (caller frees it).
    unsafe fn signer_of(cat: &Path) -> Result<*mut CERT_CONTEXT, String> {
        let path = HSTRING::from(cat.as_os_str());
        let mut store = HCERTSTORE::default();
        let mut msg: *mut core::ffi::c_void = std::ptr::null_mut();
        CryptQueryObject(
            CERT_QUERY_OBJECT_FILE,
            path.as_ptr() as _,
            // as a signed message: with the CTL flag a catalog comes back as a CTL and without a message handle
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED,
            CERT_QUERY_FORMAT_FLAG_ALL,
            0,
            None,
            None,
            None,
            Some(&mut store),
            Some(&mut msg),
            None,
        )
        .map_err(|e| werr("подпись драйвера", e))?;
        if msg.is_null() {
            let _ = CertCloseStore(Some(store), 0);
            return Err("подпись драйвера: нет подписанного сообщения".into());
        }
        let mut len = 0u32;
        let r = CryptMsgGetParam(msg, CMSG_SIGNER_CERT_INFO_PARAM, 0, None, &mut len).and_then(|_| {
            let mut buf = vec![0u8; len as usize];
            CryptMsgGetParam(msg, CMSG_SIGNER_CERT_INFO_PARAM, 0, Some(buf.as_mut_ptr() as _), &mut len)?;
            Ok(buf)
        });
        let out = match r {
            Ok(info) => {
                let c = CertFindCertificateInStore(store, ENC, 0, CERT_FIND_SUBJECT_CERT, Some(info.as_ptr() as _), None);
                if c.is_null() {
                    Err("сертификат подписи драйвера не найден".to_string())
                } else {
                    Ok(c)
                }
            }
            Err(e) => Err(werr("подпись драйвера", e)),
        };
        let _ = CryptMsgClose(Some(msg));
        let _ = CertCloseStore(Some(store), 0);
        out
    }

    unsafe fn trusted_store() -> Result<HCERTSTORE, String> {
        let name = HSTRING::from("TrustedPublisher");
        CertOpenStore(CERT_STORE_PROV_SYSTEM_W, CERT_QUERY_ENCODING_TYPE(0), None, CERT_OPEN_STORE_FLAGS(CERT_SYSTEM_STORE_LOCAL_MACHINE), Some(name.as_ptr() as _))
            .map_err(|e| werr("хранилище TrustedPublisher", e))
    }

    pub fn trust_publisher(cat: &Path) -> Result<(), String> {
        unsafe {
            let c = signer_of(cat)?;
            let r = trusted_store().and_then(|s| {
                let r = CertAddCertificateContextToStore(Some(s), c, CERT_STORE_ADD_REPLACE_EXISTING, None).map_err(|e| werr("доверенный издатель", e));
                let _ = CertCloseStore(Some(s), 0);
                r
            });
            let _ = CertFreeCertificateContext(Some(c));
            r
        }
    }

    /// SHA-1 of the catalog's signer certificate (how TrustedPublisher finds it).
    unsafe fn signer_sha1(cat: &Path) -> Result<([u8; 20], u32), String> {
        let c = signer_of(cat)?;
        let mut hash = [0u8; 20];
        let mut len = hash.len() as u32;
        let got = CertGetCertificateContextProperty(c, CERT_SHA1_HASH_PROP_ID, Some(hash.as_mut_ptr() as _), &mut len);
        let _ = CertFreeCertificateContext(Some(c));
        got.map_err(|e| werr("сертификат", e))?;
        Ok((hash, len))
    }

    /// The catalog's signer is in LocalMachine\TrustedPublisher now.
    pub fn publisher_trusted(cat: &Path) -> Result<bool, String> {
        unsafe {
            let (mut hash, len) = signer_sha1(cat)?;
            let s = trusted_store()?;
            let blob = CRYPT_INTEGER_BLOB { cbData: len, pbData: hash.as_mut_ptr() };
            let found = CertFindCertificateInStore(s, ENC, 0, CERT_FIND_SHA1_HASH, Some(&blob as *const _ as _), None);
            let yes = !found.is_null();
            if yes {
                let _ = CertFreeCertificateContext(Some(found));
            }
            let _ = CertCloseStore(Some(s), 0);
            Ok(yes)
        }
    }

    pub fn untrust_publisher(cat: &Path) -> Result<(), String> {
        unsafe {
            let (mut hash, len) = signer_sha1(cat)?;
            let s = trusted_store()?;
            let blob = CRYPT_INTEGER_BLOB { cbData: len, pbData: hash.as_mut_ptr() };
            let found = CertFindCertificateInStore(s, ENC, 0, CERT_FIND_SHA1_HASH, Some(&blob as *const _ as _), None);
            let r = if found.is_null() { Ok(()) } else { CertDeleteCertificateFromStore(found).map_err(|e| werr("доверенный издатель", e)) };
            let _ = CertCloseStore(Some(s), 0);
            r
        }
    }

    struct List(HDEVINFO);
    impl Drop for List {
        fn drop(&mut self) {
            unsafe {
                let _ = SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }

    fn devinfo() -> SP_DEVINFO_DATA {
        SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() }
    }

    /// Devices (present or not) whose hardware id is `Root\MttVDD`.
    fn our_devices() -> Result<(List, Vec<SP_DEVINFO_DATA>), String> {
        let set = unsafe { SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES) }.map_err(|e| werr("список устройств", e))?;
        let list = List(set);
        let mut out = Vec::new();
        let mut i = 0;
        loop {
            let mut d = devinfo();
            if unsafe { SetupDiEnumDeviceInfo(set, i, &mut d) }.is_err() {
                break;
            }
            i += 1;
            let mut buf = vec![0u8; 2048];
            let mut need = 0u32;
            if unsafe { SetupDiGetDeviceRegistryPropertyW(set, &d, SPDRP_HARDWAREID, None, Some(&mut buf), Some(&mut need)) }.is_err() {
                continue;
            }
            if parse_multi_sz(&buf[..(need as usize).min(buf.len())]).iter().any(|h| h.eq_ignore_ascii_case(HWID)) {
                out.push(d);
            }
        }
        Ok((list, out))
    }

    pub fn install_device(inf: &Path) -> Result<(), String> {
        let inf_h = HSTRING::from(inf.as_os_str());
        let (_l, existing) = our_devices()?;
        if existing.is_empty() {
            let mut guid = GUID::zeroed();
            let mut cls = [0u16; 64];
            unsafe { SetupDiGetINFClassW(&inf_h, &mut guid, &mut cls, None) }.map_err(|e| werr("класс драйвера", e))?;
            let set = List(unsafe { SetupDiCreateDeviceInfoList(Some(&guid), None) }.map_err(|e| werr("устройство", e))?);
            let mut d = devinfo();
            unsafe { SetupDiCreateDeviceInfoW(set.0, PCWSTR(cls.as_ptr()), &guid, PCWSTR::null(), None, DICD_GENERATE_ID, Some(&mut d)) }.map_err(|e| werr("устройство", e))?;
            let hw = multi_sz(HWID);
            unsafe { SetupDiSetDeviceRegistryPropertyW(set.0, &mut d, SPDRP_HARDWAREID, Some(&hw)) }.map_err(|e| werr("устройство", e))?;
            unsafe { SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set.0, Some(&d)) }.map_err(|e| werr("регистрация устройства", e))?;
        }
        let mut reboot = windows::core::BOOL(0);
        unsafe { UpdateDriverForPlugAndPlayDevicesW(None, &HSTRING::from(HWID), &inf_h, INSTALLFLAG_FORCE, Some(&mut reboot)) }.map_err(|e| werr("установка драйвера", e))?;
        Ok(())
    }

    /// `InfPath` of the device's driver (`oemNN.inf`).
    fn inf_of(set: HDEVINFO, d: &SP_DEVINFO_DATA) -> Option<String> {
        let k = unsafe { SetupDiOpenDevRegKey(set, d, DICS_FLAG_GLOBAL.0, 0, DIREG_DRV, KEY_READ.0) }.ok()?;
        let mut buf = vec![0u16; 260];
        let mut len = (buf.len() * 2) as u32;
        let e = unsafe { RegGetValueW(k, PCWSTR::null(), &HSTRING::from("InfPath"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut len)) };
        unsafe {
            let _ = RegCloseKey(k);
        }
        if e.is_err() {
            return None;
        }
        let s = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
        (s.to_ascii_lowercase().starts_with("oem") && s.to_ascii_lowercase().ends_with(".inf")).then_some(s)
    }

    pub fn remove_devices() -> Result<(), String> {
        let (l, devs) = our_devices()?;
        let mut infs: Vec<String> = Vec::new();
        let mut errors = Vec::new();
        for d in &devs {
            if let Some(i) = inf_of(l.0, d) {
                if !infs.contains(&i) {
                    infs.push(i);
                }
            }
            if let Err(e) = unsafe { DiUninstallDevice(HWND::default(), l.0, d, 0, None) } {
                errors.push(werr("удаление устройства", e));
            }
        }
        for i in infs {
            if !unsafe { SetupUninstallOEMInfW(&HSTRING::from(i.as_str()), SUOI_FORCEDELETE, None) }.as_bool() {
                errors.push(format!("пакет драйвера {i}: {}", windows::core::Error::from_thread().message().trim()));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}
