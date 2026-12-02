//! Media source: one live video stream, events through an MF event queue.

use crate::stream::Stream;
use std::sync::Mutex;
use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER, S_OK};
use windows::Win32::Media::KernelStreaming::{IKsControl, IKsControl_Impl, KSIDENTIFIER};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows_core::{implement, ComObject, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT};

/// HRESULT_FROM_WIN32(ERROR_SET_NOT_FOUND): «no such property set» — what the Frame Server expects
/// from a source without camera controls.
pub const E_SET_NOT_FOUND: HRESULT = HRESULT(0x8007_0492_u32 as i32);

#[implement(IMFMediaSource2, IMFGetService, IKsControl, IMFSampleAllocatorControl)]
pub struct Source {
    queue: IMFMediaEventQueue,
    attributes: IMFAttributes,
    st: Mutex<State>,
    _c: crate::Counted,
}

struct State {
    descriptor: Option<IMFPresentationDescriptor>,
    streams: Vec<ComObject<Stream>>,
    shutdown: bool,
}

/// PROPVARIANT VT_I8 (presentation time) without pulling in the variant helpers.
pub fn pv_i8(v: i64) -> PROPVARIANT {
    let mut pv: PROPVARIANT = unsafe { std::mem::zeroed() };
    let p = &mut pv as *mut PROPVARIANT as *mut u8;
    unsafe {
        *(p as *mut u16) = 20; // VT_I8
        *(p.add(8) as *mut i64) = v;
    }
    pv
}

pub fn create(activate_attrs: &IMFAttributes) -> Result<IMFMediaSource> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, 4)? };
    let attributes = a.ok_or(E_POINTER)?;
    unsafe { activate_attrs.CopyAllItems(&attributes)? };
    let src = ComObject::new(Source {
        queue: unsafe { MFCreateEventQueue()? },
        attributes,
        st: Mutex::new(State { descriptor: None, streams: Vec::new(), shutdown: false }),
        _c: crate::Counted::new(),
    });
    let src_if: IMFMediaSource = src.to_interface::<IMFMediaSource2>().into();
    let stream = ComObject::new(Stream::new(0, src_if.clone())?);
    let pd = unsafe { MFCreatePresentationDescriptor(Some(&[Some(stream.descriptor().clone())]))? };
    unsafe { pd.SelectStream(0)? };
    {
        let mut st = src.st.lock().unwrap();
        st.descriptor = Some(pd);
        st.streams.push(stream);
    }
    crate::trace::log("source created");
    Ok(src_if)
}

impl Source_Impl {
    fn stream(&self, id: u32) -> Result<ComObject<Stream>> {
        let st = self.st.lock().unwrap();
        if st.shutdown {
            return Err(MF_E_SHUTDOWN.into());
        }
        st.streams.get(id as usize).cloned().ok_or_else(|| MF_E_INVALIDSTREAMNUMBER.into())
    }
}

impl IMFMediaEventGenerator_Impl for Source_Impl {
    fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
        unsafe { self.queue.GetEvent(flags.0) }
    }
    fn BeginGetEvent(&self, cb: Ref<IMFAsyncCallback>, state: Ref<IUnknown>) -> Result<()> {
        unsafe { self.queue.BeginGetEvent(cb.as_ref(), state.as_ref()) }
    }
    fn EndGetEvent(&self, result: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
        unsafe { self.queue.EndGetEvent(result.as_ref()) }
    }
    fn QueueEvent(&self, met: u32, ext: *const GUID, hr: HRESULT, v: *const PROPVARIANT) -> Result<()> {
        unsafe { self.queue.QueueEventParamVar(met, ext, hr, v) }
    }
}

impl IMFMediaSource_Impl for Source_Impl {
    fn GetCharacteristics(&self) -> Result<u32> {
        Ok(MFMEDIASOURCE_IS_LIVE.0 as u32)
    }

    fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
        let st = self.st.lock().unwrap();
        if st.shutdown {
            return Err(MF_E_SHUTDOWN.into());
        }
        let pd = st.descriptor.as_ref().ok_or(MF_E_NOT_INITIALIZED)?;
        unsafe { pd.Clone() }
    }

    fn Start(&self, pd: Ref<IMFPresentationDescriptor>, fmt: *const GUID, _pos: *const PROPVARIANT) -> Result<()> {
        crate::trace::log("Start");
        let pd = pd.ok()?;
        if !fmt.is_null() && unsafe { *fmt } != GUID::zeroed() {
            return Err(MF_E_UNSUPPORTED_TIME_FORMAT.into());
        }
        let now = unsafe { MFGetSystemTime() };
        let st = self.st.lock().unwrap();
        if st.shutdown {
            return Err(MF_E_SHUTDOWN.into());
        }
        let own = st.descriptor.as_ref().ok_or(MF_E_NOT_INITIALIZED)?;
        let count = unsafe { pd.GetStreamDescriptorCount()? };
        for i in 0..count {
            let mut selected = BOOL(0);
            let mut sd = None;
            unsafe { pd.GetStreamDescriptorByIndex(i, &mut selected, &mut sd)? };
            let sd = sd.ok_or(E_INVALIDARG)?;
            let id = unsafe { sd.GetStreamIdentifier()? };
            let stream = st.streams.get(id as usize).ok_or(MF_E_INVALIDSTREAMNUMBER)?;
            if selected.as_bool() {
                unsafe { own.SelectStream(i)? };
                let was = stream.mark_selected();
                let unk: IUnknown = stream.to_interface();
                let met = if was { MEUpdatedStream } else { MENewStream };
                unsafe { self.queue.QueueEventParamUnk(met.0 as u32, &GUID::zeroed(), S_OK, &unk)? };
                stream.start(now)?;
            } else {
                unsafe { own.DeselectStream(i)? };
                stream.stop()?;
            }
        }
        let pv = pv_i8(now);
        unsafe { self.queue.QueueEventParamVar(MESourceStarted.0 as u32, &GUID::zeroed(), S_OK, &pv) }
    }

    fn Stop(&self) -> Result<()> {
        crate::trace::log("Stop");
        let st = self.st.lock().unwrap();
        if st.shutdown {
            return Err(MF_E_SHUTDOWN.into());
        }
        for s in &st.streams {
            s.stop()?;
        }
        unsafe { self.queue.QueueEventParamVar(MESourceStopped.0 as u32, &GUID::zeroed(), S_OK, std::ptr::null()) }
    }

    fn Pause(&self) -> Result<()> {
        Err(MF_E_INVALID_STATE_TRANSITION.into())
    }

    fn Shutdown(&self) -> Result<()> {
        crate::trace::log("Shutdown");
        let mut st = self.st.lock().unwrap();
        if st.shutdown {
            return Ok(());
        }
        st.shutdown = true;
        for s in st.streams.drain(..) {
            s.shutdown();
        }
        st.descriptor = None;
        unsafe { self.queue.Shutdown() }
    }
}

impl IMFMediaSourceEx_Impl for Source_Impl {
    fn GetSourceAttributes(&self) -> Result<IMFAttributes> {
        Ok(self.attributes.clone())
    }
    fn GetStreamAttributes(&self, id: u32) -> Result<IMFAttributes> {
        Ok(self.stream(id)?.attributes().clone())
    }
    fn SetD3DManager(&self, _manager: Ref<IUnknown>) -> Result<()> {
        // Samples are system memory NV12; the Frame Server copies them as needed.
        Ok(())
    }
}

impl IMFMediaSource2_Impl for Source_Impl {
    fn SetMediaType(&self, id: u32, mt: Ref<IMFMediaType>) -> Result<()> {
        self.stream(id)?.set_media_type(mt.ok()?)
    }
}

impl IMFGetService_Impl for Source_Impl {
    fn GetService(&self, _service: *const GUID, _riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        if !ppv.is_null() {
            unsafe { *ppv = std::ptr::null_mut() };
        }
        Err(MF_E_UNSUPPORTED_SERVICE.into())
    }
}

impl IKsControl_Impl for Source_Impl {
    fn KsProperty(&self, _p: *const KSIDENTIFIER, _pl: u32, _d: *mut core::ffi::c_void, _dl: u32, ret: *mut u32) -> Result<()> {
        ks_none(ret)
    }
    fn KsMethod(&self, _p: *const KSIDENTIFIER, _pl: u32, _d: *mut core::ffi::c_void, _dl: u32, ret: *mut u32) -> Result<()> {
        ks_none(ret)
    }
    fn KsEvent(&self, _p: *const KSIDENTIFIER, _pl: u32, _d: *mut core::ffi::c_void, _dl: u32, ret: *mut u32) -> Result<()> {
        ks_none(ret)
    }
}

pub fn ks_none(ret: *mut u32) -> Result<()> {
    if !ret.is_null() {
        unsafe { *ret = 0 };
    }
    Err(E_SET_NOT_FOUND.into())
}

impl IMFSampleAllocatorControl_Impl for Source_Impl {
    fn SetDefaultAllocator(&self, id: u32, allocator: Ref<IUnknown>) -> Result<()> {
        crate::trace::log("SetDefaultAllocator");
        let a = allocator.ok()?.cast::<IMFVideoSampleAllocator>()?;
        self.stream(id)?.set_allocator(a);
        Ok(())
    }
    fn GetAllocatorUsage(&self, id: u32, input: *mut u32, usage: *mut MFSampleAllocatorUsage) -> Result<()> {
        if input.is_null() || usage.is_null() {
            return Err(E_POINTER.into());
        }
        self.stream(id)?;
        unsafe {
            *input = id;
            *usage = MFSampleAllocatorUsage_UsesProvidedAllocator;
        }
        Ok(())
    }
}
