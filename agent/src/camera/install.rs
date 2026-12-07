//! `ven4docking-agent.exe --camera install|remove` (elevated, once per module install, like `--firewall`).
//!
//! install: checks the DLL against module.json, copies it to `%ProgramData%\Ven4Docking\vcam\` (the Frame Server
//! runs as LocalService and cannot read the user profile) and registers the CLSID in HKLM with
//! `ThreadingModel=Both`. Both folders get owner Administrators and a protected DACL (SYSTEM and
//! Administrators — full, Users and LocalService — read): a user must not be able to plant files next to a DLL
//! loaded by a service. remove: unregisters and deletes; a DLL still loaded is deleted at the next reboot.

use super::{module_dir, sha256_file, ModuleInfo, VCAM_CLSID, VCAM_DLL};
use std::path::{Path, PathBuf};

pub fn run_cli(action: &str) -> i32 {
    let r = match action {
        "install" => install(),
        "remove" => remove(),
        _ => {
            eprintln!("usage: ven4docking-agent.exe --camera install|remove");
            return 2;
        }
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("camera {action}: {e}");
            1
        }
    }
}

pub fn program_data_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("Ven4Docking")
}

pub fn installed_dll() -> PathBuf {
    program_data_dir().join("vcam").join(VCAM_DLL)
}

fn clsid_key() -> String {
    format!(r"SOFTWARE\Classes\CLSID\{{{VCAM_CLSID}}}")
}

fn install() -> Result<(), String> {
    let exe_dir = std::env::current_exe().map_err(|e| e.to_string())?.parent().map(Path::to_path_buf).ok_or("no exe dir")?;
    let dir = module_dir(&exe_dir);
    let info = ModuleInfo::read(&dir).ok_or_else(|| format!("{} is missing or broken", dir.join("module.json").display()))?;
    let src = dir.join(VCAM_DLL);
    let want = info.files.get(VCAM_DLL).ok_or("module.json has no hash of the DLL")?;
    let got = sha256_file(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    if !got.eq_ignore_ascii_case(want) {
        return Err(format!("SHA-256 of {} does not match module.json", src.display()));
    }
    let root = program_data_dir();
    let vdir = root.join("vcam");
    std::fs::create_dir_all(&vdir).map_err(|e| format!("{}: {e}", vdir.display()))?;
    secure_dir(&root)?;
    secure_dir(&vdir)?;
    let dst = vdir.join(VCAM_DLL);
    if std::fs::copy(&src, &dst).is_err() {
        // loaded by the Frame Server: move the old file aside, delete it at reboot
        let old = vdir.join(format!("{VCAM_DLL}.{}.old", std::process::id()));
        std::fs::rename(&dst, &old).map_err(|e| format!("{}: {e}", dst.display()))?;
        delete_at_reboot(&old);
        std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    }
    reg::create(&clsid_key(), "Ven4Docking camera source", None)?;
    reg::create(&format!(r"{}\InprocServer32", clsid_key()), &dst.display().to_string(), Some(("ThreadingModel", "Both")))?;
    Ok(())
}

fn remove() -> Result<(), String> {
    reg::delete_tree(&clsid_key())?;
    let vdir = program_data_dir().join("vcam");
    if vdir.exists() {
        for e in std::fs::read_dir(&vdir).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            if std::fs::remove_file(&p).is_err() {
                delete_at_reboot(&p);
            }
        }
        if std::fs::remove_dir(&vdir).is_err() {
            // queued after the files above, so the folder is empty by then
            delete_at_reboot(&vdir);
        }
    }
    // the root folder holds nothing else of ours
    let root = program_data_dir();
    if root.exists() && std::fs::remove_dir(&root).is_err() {
        delete_at_reboot(&root);
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn delete_at_reboot(p: &Path) {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
    let _ = unsafe { MoveFileExW(&HSTRING::from(p.as_os_str()), None, MOVEFILE_DELAY_UNTIL_REBOOT) };
}

#[cfg(not(windows))]
pub(crate) fn delete_at_reboot(_p: &Path) {}

/// Owner Administrators, protected DACL: SYSTEM, Administrators — full; Users, LocalService — read & execute.
pub const DIR_SDDL: &str = "O:BAD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;LS)";

#[cfg(windows)]
pub(crate) fn secure_dir(dir: &Path) -> Result<(), String> {
    use windows::core::{BOOL, HSTRING};
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::*;
    use windows::Win32::Security::*;
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(DIR_SDDL), SDDL_REVISION_1, &mut sd, None).map_err(|e| e.to_string())?;
        let mut owner = PSID::default();
        let mut def = BOOL(0);
        let mut present = BOOL(0);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let r = GetSecurityDescriptorOwner(sd, &mut owner, &mut def)
            .and_then(|_| GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut def))
            .map_err(|e| e.to_string())
            .and_then(|_| {
                let e = SetNamedSecurityInfoW(
                    &HSTRING::from(dir.as_os_str()),
                    SE_FILE_OBJECT,
                    OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    Some(owner),
                    None,
                    Some(dacl),
                    None,
                );
                if e.is_ok() {
                    Ok(())
                } else {
                    Err(format!("{}: access rules: {}", dir.display(), windows::core::Error::from(e.to_hresult())))
                }
            });
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        r
    }
}

#[cfg(not(windows))]
pub(crate) fn secure_dir(_dir: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub mod reg {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::*;

    fn err(what: &str, e: WIN32_ERROR) -> String {
        format!("HKLM\\{what}: {}", windows::core::Error::from(e.to_hresult()))
    }

    fn set_sz(k: HKEY, name: Option<&str>, value: &str) -> WIN32_ERROR {
        let data: Vec<u8> = value.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect();
        let n = name.map(HSTRING::from);
        unsafe {
            match &n {
                Some(n) => RegSetValueExW(k, n, None, REG_SZ, Some(&data)),
                None => RegSetValueExW(k, None, None, REG_SZ, Some(&data)),
            }
        }
    }

    /// Creates `HKLM\<path>` with the default value and optionally one more string value.
    pub fn create(path: &str, default: &str, extra: Option<(&str, &str)>) -> Result<(), String> {
        let mut k = HKEY::default();
        let e = unsafe { RegCreateKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut k, None) };
        if e.is_err() {
            return Err(err(path, e));
        }
        let mut r = set_sz(k, None, default);
        if r.is_ok() {
            if let Some((n, v)) = extra {
                r = set_sz(k, Some(n), v);
            }
        }
        unsafe {
            let _ = RegCloseKey(k);
        }
        if r.is_err() {
            return Err(err(path, r));
        }
        Ok(())
    }

    pub fn delete_tree(path: &str) -> Result<(), String> {
        let e = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, &HSTRING::from(path)) };
        if e.is_ok() || e == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(err(path, e))
        }
    }

    /// Path of the registered InprocServer32, if any (readable without elevation).
    pub fn read_inproc(path: &str) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let e = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(format!(r"{path}\InprocServer32")), None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut len))
        };
        if e.is_err() {
            return None;
        }
        let n = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

#[cfg(not(windows))]
pub mod reg {
    pub fn create(_p: &str, _d: &str, _e: Option<(&str, &str)>) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn delete_tree(_p: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn read_inproc(_p: &str) -> Option<String> {
        None
    }
}

/// Registered and the DLL is in place (GET /admin/camera `vcamRegistered`).
pub fn is_registered() -> bool {
    match reg::read_inproc(&clsid_key()) {
        Some(p) => Path::new(&p).is_file() && Path::new(&p) == installed_dll(),
        None => false,
    }
}
