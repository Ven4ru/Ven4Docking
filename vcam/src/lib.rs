//! ven4docking-vcam.dll — frame source of the «Ven4Docking» virtual camera (Windows 11, MFCreateVirtualCamera).
//!
//! Windows Camera Frame Server (LocalService) loads this DLL through COM: class factory → IMFActivate →
//! media source (IMFMediaSource2, IMFGetService, IKsControl, IMFSampleAllocatorControl) with one stream
//! (IMFMediaStream2, IKsControl). Output: NV12 1280×720 or 640×480, 30 fps.
//!
//! The DLL never touches the network or files: frames come only from the shared memory written by the agent
//! (see `frames`); without frames it shows a grey picture «Камера телефона выключена».

#![allow(non_snake_case)]

mod activator;
pub mod frames;
mod picture;
mod source;
mod stream;
mod trace;

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_POINTER, S_FALSE, S_OK};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows_core::{implement, IUnknown, Interface, Ref, BOOL, GUID, HRESULT};

/// CLSID of the frame source. Must match `VCAM_CLSID` in agent/src/camera/mod.rs.
pub const CLSID_VCAM: GUID = GUID::from_u128(0x8a392b4e_57b4_4d58_bd8e_d9845cfe1ee2);

/// Live COM objects and LockServer locks: DllCanUnloadNow answers S_OK only at zero, so the Frame Server can
/// release the DLL (and --camera remove can delete it) once the camera is gone.
static OBJECTS: AtomicIsize = AtomicIsize::new(0);

/// Field of every COM object of this DLL.
pub(crate) struct Counted;

impl Counted {
    pub fn new() -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[implement(IClassFactory)]
struct Factory(#[allow(dead_code)] Counted);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, ppv: *mut *mut c_void) -> windows_core::Result<()> {
        if ppv.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppv = std::ptr::null_mut() };
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let act = activator::create()?;
        unsafe { act.query(iid, ppv).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> windows_core::Result<()> {
        OBJECTS.fetch_add(if lock.as_bool() { 1 } else { -1 }, Ordering::SeqCst);
        Ok(())
    }
}

/// COM entry point.
///
/// # Safety
/// Called by COM with valid pointers.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, iid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    if ppv.is_null() || clsid.is_null() || iid.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if *clsid != CLSID_VCAM {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    trace::log("DllGetClassObject");
    let f: IClassFactory = Factory(Counted::new()).into();
    f.query(iid, ppv)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) <= 0 {
        S_OK
    } else {
        S_FALSE
    }
}
