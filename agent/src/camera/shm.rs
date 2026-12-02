//! Shared memory agent → ven4docking-vcam.dll. Layout and names must match vcam/src/frames.rs.
//!
//! Created in the agent's session namespace (`Local\`): creating a mapping in `Global\` needs SeCreateGlobalPrivilege,
//! which a normal user does not have. The DLL in the Frame Server (session 0) opens `Session\<id>\<name>`.
//! DACL: the current user — full access; LocalService — read the mapping, wait on the frame event, set the pull event.

pub const MAP_NAME: &str = "Ven4DockingVcam";
pub const FRAME_EVENT: &str = "Ven4DockingVcamFrame";
pub const PULL_EVENT: &str = "Ven4DockingVcamPull";
pub const MAGIC: u32 = 0x4344_3456;
pub const VERSION: u32 = 1;
pub const MAX_PIXELS: usize = 1280 * 720;
pub const HEADER: usize = 64;
pub const SLOT_HEADER: usize = 64;
pub const SLOT_DATA: usize = MAX_PIXELS * 3 / 2;
pub const SLOTS: usize = 3;
pub const MAP_SIZE: usize = HEADER + SLOTS * (SLOT_HEADER + SLOT_DATA);

/// SDDL of the three objects for a user SID.
pub fn sddl(user_sid: &str) -> [String; 3] {
    [
        format!("D:P(A;;GA;;;{user_sid})(A;;GR;;;LS)"),
        format!("D:P(A;;GA;;;{user_sid})(A;;0x100000;;;LS)"),
        format!("D:P(A;;GA;;;{user_sid})(A;;0x100002;;;LS)"),
    ]
}

/// Rotates an NV12 frame clockwise by 0/90/180/270 degrees; returns the new size.
pub fn rotate_nv12(src: &[u8], w: usize, h: usize, rot: i32, dst: &mut Vec<u8>) -> (usize, usize) {
    let (dw, dh) = if rot == 90 || rot == 270 { (h, w) } else { (w, h) };
    dst.resize(w * h * 3 / 2, 0);
    let map = |x: usize, y: usize, w: usize, h: usize| -> (usize, usize) {
        match rot {
            90 => (h - 1 - y, x),
            180 => (w - 1 - x, h - 1 - y),
            270 => (y, w - 1 - x),
            _ => (x, y),
        }
    };
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = map(x, y, w, h);
            dst[ny * dw + nx] = src[y * w + x];
        }
    }
    let (cw, ch, dcw) = (w / 2, h / 2, dw / 2);
    let (s0, d0) = (w * h, dw * dh);
    for y in 0..ch {
        for x in 0..cw {
            let (nx, ny) = map(x, y, cw, ch);
            dst[d0 + ny * dcw * 2 + nx * 2] = src[s0 + y * cw * 2 + x * 2];
            dst[d0 + ny * dcw * 2 + nx * 2 + 1] = src[s0 + y * cw * 2 + x * 2 + 1];
        }
    }
    (dw, dh)
}

#[cfg(windows)]
pub use imp::Writer;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
    use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows::Win32::Security::{GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE};
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, OpenProcessToken, SetEvent, WaitForSingleObject};

    pub fn user_sid() -> Result<String, String> {
        unsafe {
            let mut tok = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).map_err(|e| e.to_string())?;
            let mut len = 0u32;
            let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut len);
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            let r = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), len, &mut len);
            let _ = CloseHandle(tok);
            r.map_err(|e| e.to_string())?;
            let tu = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut s = PWSTR::null();
            ConvertSidToStringSidW(tu.User.Sid, &mut s).map_err(|e| e.to_string())?;
            let out = s.to_string().unwrap_or_default();
            let _ = LocalFree(Some(HLOCAL(s.0 as _)));
            Ok(out)
        }
    }

    struct Sd(PSECURITY_DESCRIPTOR);
    impl Drop for Sd {
        fn drop(&mut self) {
            unsafe {
                let _ = LocalFree(Some(HLOCAL(self.0 .0)));
            }
        }
    }

    fn sd(s: &str) -> Result<Sd, String> {
        let mut p = PSECURITY_DESCRIPTOR::default();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(s), SDDL_REVISION_1, &mut p, None) }.map_err(|e| e.to_string())?;
        Ok(Sd(p))
    }

    fn sa(d: &Sd) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: d.0 .0, bInheritHandle: false.into() }
    }

    pub struct Writer {
        map: HANDLE,
        view: *mut u8,
        frame_ev: HANDLE,
        pull_ev: HANDLE,
        n: u64,
    }

    // the raw view pointer is only used by the owning thread
    unsafe impl Send for Writer {}

    impl Writer {
        pub fn new() -> Result<Writer, String> {
            let [m, f, p] = sddl(&user_sid()?);
            let (dm, df, dp) = (sd(&m)?, sd(&f)?, sd(&p)?);
            unsafe {
                let map = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&sa(&dm)), PAGE_READWRITE, 0, MAP_SIZE as u32, &HSTRING::from(format!("Local\\{MAP_NAME}")))
                    .map_err(|e| format!("shared memory: {e}"))?;
                let view = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, MAP_SIZE).Value as *mut u8;
                if view.is_null() {
                    let _ = CloseHandle(map);
                    return Err("shared memory: no view".into());
                }
                let frame_ev = CreateEventW(Some(&sa(&df)), false, false, &HSTRING::from(format!("Local\\{FRAME_EVENT}"))).map_err(|e| e.to_string())?;
                let pull_ev = CreateEventW(Some(&sa(&dp)), false, false, &HSTRING::from(format!("Local\\{PULL_EVENT}"))).map_err(|e| e.to_string())?;
                *(view as *mut u32) = MAGIC;
                *(view.add(4) as *mut u32) = VERSION;
                (*(view.add(8) as *const AtomicU32)).store(u32::MAX, Ordering::Release);
                (*(view.add(12) as *const AtomicU32)).store(1, Ordering::Release);
                Ok(Writer { map, view, frame_ev, pull_ev, n: 0 })
            }
        }

        /// Publishes one NV12 frame (`w`×`h`, packed, w·h ≤ 1280·720).
        pub fn write(&mut self, nv12: &[u8], w: usize, h: usize) {
            let len = w * h * 3 / 2;
            if w * h > MAX_PIXELS || nv12.len() < len {
                return;
            }
            let slot = (self.n % SLOTS as u64) as usize;
            unsafe {
                let base = self.view.add(HEADER + slot * (SLOT_HEADER + SLOT_DATA));
                let seq = &*(base as *const AtomicU64);
                let s = seq.load(Ordering::Relaxed);
                seq.store(s | 1, Ordering::Release); // odd: being written
                std::sync::atomic::fence(Ordering::Release);
                *(base.add(8) as *mut u32) = w as u32;
                *(base.add(12) as *mut u32) = h as u32;
                std::ptr::copy_nonoverlapping(nv12.as_ptr(), base.add(SLOT_HEADER), len);
                seq.store((s | 1) + 1, Ordering::Release);
                (*(self.view.add(8) as *const AtomicU32)).store(slot as u32, Ordering::Release);
                self.n += 1;
                (*(self.view.add(16) as *const AtomicU64)).store(self.n, Ordering::Release);
                (*(self.view.add(24) as *const AtomicU64)).store(GetTickCount64(), Ordering::Release);
                let _ = SetEvent(self.frame_ev);
            }
        }

        /// True when the DLL delivered a frame to a consumer since the previous call.
        pub fn pulled(&self) -> bool {
            unsafe { WaitForSingleObject(self.pull_ev, 0) == WAIT_OBJECT_0 }
        }
    }

    impl Drop for Writer {
        fn drop(&mut self) {
            unsafe {
                (*(self.view.add(12) as *const AtomicU32)).store(0, Ordering::Release);
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.view as _ });
                let _ = CloseHandle(self.map);
                let _ = CloseHandle(self.frame_ev);
                let _ = CloseHandle(self.pull_ev);
            }
        }
    }
}
