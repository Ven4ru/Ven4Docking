//! IMFActivate handed out by the class factory. Its attribute store is a plain MF attribute store;
//! ActivateObject creates the media source and copies these attributes into it.

use std::ffi::c_void;
use std::sync::Mutex;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows_core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, PCWSTR, PWSTR};

#[implement(IMFActivate)]
struct Activator {
    attrs: IMFAttributes,
    source: Mutex<Option<IMFMediaSource>>,
    _c: crate::Counted,
}

pub fn create() -> Result<IMFActivate> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, 4)? };
    let attrs = a.ok_or(windows::Win32::Foundation::E_OUTOFMEMORY)?;
    Ok(Activator { attrs, source: Mutex::new(None), _c: crate::Counted::new() }.into())
}

impl IMFActivate_Impl for Activator_Impl {
    fn ActivateObject(&self, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
        crate::trace::log("ActivateObject");
        let src = crate::source::create(&self.attrs)?;
        *self.source.lock().unwrap() = Some(src.clone());
        unsafe { src.query(riid, ppv).ok() }
    }

    fn ShutdownObject(&self) -> Result<()> {
        crate::trace::log("ShutdownObject");
        if let Some(s) = self.source.lock().unwrap().take() {
            let _ = unsafe { s.Shutdown() };
        }
        Ok(())
    }

    fn DetachObject(&self) -> Result<()> {
        self.source.lock().unwrap().take();
        Ok(())
    }
}

// IMFAttributes: plain delegation to the inner store.
impl IMFAttributes_Impl for Activator_Impl {
    fn GetItem(&self, k: *const GUID, v: *mut PROPVARIANT) -> Result<()> {
        unsafe { self.attrs.GetItem(k, if v.is_null() { None } else { Some(v) }) }
    }
    fn GetItemType(&self, k: *const GUID) -> Result<MF_ATTRIBUTE_TYPE> {
        unsafe { self.attrs.GetItemType(k) }
    }
    fn CompareItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<BOOL> {
        unsafe { self.attrs.CompareItem(k, v) }
    }
    fn Compare(&self, theirs: Ref<IMFAttributes>, t: MF_ATTRIBUTES_MATCH_TYPE) -> Result<BOOL> {
        unsafe { self.attrs.Compare(theirs.as_ref(), t) }
    }
    fn GetUINT32(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.attrs.GetUINT32(k) }
    }
    fn GetUINT64(&self, k: *const GUID) -> Result<u64> {
        unsafe { self.attrs.GetUINT64(k) }
    }
    fn GetDouble(&self, k: *const GUID) -> Result<f64> {
        unsafe { self.attrs.GetDouble(k) }
    }
    fn GetGUID(&self, k: *const GUID) -> Result<GUID> {
        unsafe { self.attrs.GetGUID(k) }
    }
    fn GetStringLength(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.attrs.GetStringLength(k) }
    }
    fn GetString(&self, k: *const GUID, buf: PWSTR, cch: u32, len: *mut u32) -> Result<()> {
        unsafe { (Interface::vtable(&self.attrs).GetString)(Interface::as_raw(&self.attrs), k, buf, cch, len).ok() }
    }
    fn GetAllocatedString(&self, k: *const GUID, v: *mut PWSTR, len: *mut u32) -> Result<()> {
        unsafe { self.attrs.GetAllocatedString(k, v, len) }
    }
    fn GetBlobSize(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.attrs.GetBlobSize(k) }
    }
    fn GetBlob(&self, k: *const GUID, buf: *mut u8, cb: u32, len: *mut u32) -> Result<()> {
        unsafe { (Interface::vtable(&self.attrs).GetBlob)(Interface::as_raw(&self.attrs), k, buf, cb, len).ok() }
    }
    fn GetAllocatedBlob(&self, k: *const GUID, buf: *mut *mut u8, len: *mut u32) -> Result<()> {
        unsafe { self.attrs.GetAllocatedBlob(k, buf, len) }
    }
    fn GetUnknown(&self, k: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
        unsafe { (Interface::vtable(&self.attrs).GetUnknown)(Interface::as_raw(&self.attrs), k, riid, ppv).ok() }
    }
    fn SetItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<()> {
        unsafe { self.attrs.SetItem(k, v) }
    }
    fn DeleteItem(&self, k: *const GUID) -> Result<()> {
        unsafe { self.attrs.DeleteItem(k) }
    }
    fn DeleteAllItems(&self) -> Result<()> {
        unsafe { self.attrs.DeleteAllItems() }
    }
    fn SetUINT32(&self, k: *const GUID, v: u32) -> Result<()> {
        unsafe { self.attrs.SetUINT32(k, v) }
    }
    fn SetUINT64(&self, k: *const GUID, v: u64) -> Result<()> {
        unsafe { self.attrs.SetUINT64(k, v) }
    }
    fn SetDouble(&self, k: *const GUID, v: f64) -> Result<()> {
        unsafe { self.attrs.SetDouble(k, v) }
    }
    fn SetGUID(&self, k: *const GUID, v: *const GUID) -> Result<()> {
        unsafe { self.attrs.SetGUID(k, v) }
    }
    fn SetString(&self, k: *const GUID, v: &PCWSTR) -> Result<()> {
        unsafe { self.attrs.SetString(k, *v) }
    }
    fn SetBlob(&self, k: *const GUID, buf: *const u8, cb: u32) -> Result<()> {
        unsafe { (Interface::vtable(&self.attrs).SetBlob)(Interface::as_raw(&self.attrs), k, buf, cb).ok() }
    }
    fn SetUnknown(&self, k: *const GUID, v: Ref<IUnknown>) -> Result<()> {
        unsafe { self.attrs.SetUnknown(k, v.as_ref()) }
    }
    fn LockStore(&self) -> Result<()> {
        unsafe { self.attrs.LockStore() }
    }
    fn UnlockStore(&self) -> Result<()> {
        unsafe { self.attrs.UnlockStore() }
    }
    fn GetCount(&self) -> Result<u32> {
        unsafe { self.attrs.GetCount() }
    }
    fn GetItemByIndex(&self, i: u32, k: *mut GUID, v: *mut PROPVARIANT) -> Result<()> {
        unsafe { self.attrs.GetItemByIndex(i, k, if v.is_null() { None } else { Some(v) }) }
    }
    fn CopyAllItems(&self, dest: Ref<IMFAttributes>) -> Result<()> {
        unsafe { self.attrs.CopyAllItems(dest.as_ref()) }
    }
}
