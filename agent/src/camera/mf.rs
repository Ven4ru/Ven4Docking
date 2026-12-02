//! Media Foundation entry points loaded at run time. A static import would stop the agent from starting where
//! they are missing: `MFCreateVirtualCamera` exists only on Windows 11, and Windows N editions have no mfplat.dll
//! without the Media Feature Pack. Without them the camera reports an error; the rest of the agent is unaffected.

use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{s, w, Interface, Result, GUID, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{E_NOTIMPL, HMODULE};
use windows::Win32::Media::MediaFoundation::{
    IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType, IMFSample, IMFVirtualCamera, MFVirtualCameraAccess_CurrentUser, MFVirtualCameraLifetime_Session,
    MFVirtualCameraType_SoftwareCameraSource, MFSTARTUP_FULL, MF_VERSION,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

type FnStartup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type FnShutdown = unsafe extern "system" fn() -> HRESULT;
type FnOut = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type FnBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type FnDxgiManager = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT;
type FnVcam = unsafe extern "system" fn(i32, i32, i32, PCWSTR, PCWSTR, *const GUID, u32, *mut *mut c_void) -> HRESULT;

struct Plat {
    startup: FnStartup,
    shutdown: FnShutdown,
    sample: FnOut,
    media_type: FnOut,
    buffer: FnBuffer,
    dxgi_manager: FnDxgiManager,
}

fn lib(name: PCWSTR) -> Option<HMODULE> {
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}

/// # Safety
/// `T` must be the function pointer type of `name`.
unsafe fn sym<T: Copy>(h: HMODULE, name: PCSTR) -> Option<T> {
    let f = GetProcAddress(h, name)?;
    Some(std::mem::transmute_copy(&f))
}

fn plat() -> Result<&'static Plat> {
    static P: OnceLock<Option<Plat>> = OnceLock::new();
    P.get_or_init(|| {
        let h = lib(w!("mfplat.dll"))?;
        unsafe {
            Some(Plat {
                startup: sym(h, s!("MFStartup"))?,
                shutdown: sym(h, s!("MFShutdown"))?,
                sample: sym(h, s!("MFCreateSample"))?,
                media_type: sym(h, s!("MFCreateMediaType"))?,
                buffer: sym(h, s!("MFCreateMemoryBuffer"))?,
                dxgi_manager: sym(h, s!("MFCreateDXGIDeviceManager"))?,
            })
        }
    })
    .as_ref()
    .ok_or_else(|| E_NOTIMPL.into())
}

fn vcam_fn() -> Option<FnVcam> {
    static F: OnceLock<Option<FnVcam>> = OnceLock::new();
    *F.get_or_init(|| unsafe { sym(lib(w!("mfsensorgroup.dll"))?, s!("MFCreateVirtualCamera")) })
}

/// Windows has the virtual camera API (Windows 11).
pub fn has_virtual_camera() -> bool {
    vcam_fn().is_some()
}

pub fn startup() -> Result<()> {
    unsafe { (plat()?.startup)(MF_VERSION, MFSTARTUP_FULL).ok() }
}

pub fn shutdown() {
    if let Ok(p) = plat() {
        let _ = unsafe { (p.shutdown)() };
    }
}

unsafe fn out<T: Interface>(f: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T> {
    let mut p = std::ptr::null_mut();
    f(&mut p).ok()?;
    Ok(T::from_raw(p))
}

pub fn create_sample() -> Result<IMFSample> {
    let p = plat()?;
    unsafe { out(|o| (p.sample)(o)) }
}

pub fn create_media_type() -> Result<IMFMediaType> {
    let p = plat()?;
    unsafe { out(|o| (p.media_type)(o)) }
}

pub fn create_memory_buffer(len: u32) -> Result<IMFMediaBuffer> {
    let p = plat()?;
    unsafe { out(|o| (p.buffer)(len, o)) }
}

/// `MFCreateDXGIDeviceManager`: the manager and its reset token.
pub fn create_dxgi_device_manager() -> Result<(IMFDXGIDeviceManager, u32)> {
    let p = plat()?;
    let mut token = 0u32;
    let m = unsafe { out(|o| (p.dxgi_manager)(&mut token, o))? };
    Ok((m, token))
}

/// `MFCreateVirtualCamera(SoftwareCameraSource, Session, CurrentUser, name, source CLSID)`.
pub fn create_virtual_camera(name: &str, source_clsid: &str) -> Result<IMFVirtualCamera> {
    let f = vcam_fn().ok_or(windows::core::Error::from(E_NOTIMPL))?;
    let n = windows::core::HSTRING::from(name);
    let c = windows::core::HSTRING::from(source_clsid);
    unsafe {
        out(|o| {
            f(
                MFVirtualCameraType_SoftwareCameraSource.0,
                MFVirtualCameraLifetime_Session.0,
                MFVirtualCameraAccess_CurrentUser.0,
                PCWSTR(n.as_ptr()),
                PCWSTR(c.as_ptr()),
                std::ptr::null(),
                0,
                o,
            )
        })
    }
}
