//! The single video stream: NV12 1280×720 / 640×480 at 30 fps, frames pulled from the shared memory.

use crate::frames::Producer;
use crate::source::{ks_none, pv_i8};
use std::sync::Mutex;
use windows::Win32::Foundation::{E_POINTER, S_OK};
use windows::Win32::Media::KernelStreaming::{IKsControl, IKsControl_Impl, KSIDENTIFIER, PINNAME_VIDEO_CAPTURE};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows_core::{implement, IUnknown, Interface, Ref, Result, GUID, HRESULT};

pub const FPS: u32 = 30;
pub const SIZES: [(u32, u32); 2] = [(1280, 720), (640, 480)];
const FRAME_100NS: i64 = 10_000_000 / FPS as i64;
const ALLOCATOR_SAMPLES: u32 = 10;

#[implement(IMFMediaStream2, IKsControl)]
pub struct Stream {
    queue: IMFMediaEventQueue,
    descriptor: IMFStreamDescriptor,
    attributes: IMFAttributes,
    st: Mutex<State>,
    _c: crate::Counted,
}

struct State {
    source: Option<IMFMediaSource>,
    allocator: Option<IMFVideoSampleAllocator>,
    state: MF_STREAM_STATE,
    selected: bool,
    producer: Producer,
    frame: Vec<u8>,
    shutdown: bool,
}

fn media_type(w: u32, h: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        t.SetUINT32(&MF_MT_FIXED_SIZE_SAMPLES, 1)?;
        t.SetUINT32(&MF_MT_DEFAULT_STRIDE, w)?;
        t.SetUINT32(&MF_MT_SAMPLE_SIZE, w * h * 3 / 2)?;
        t.SetUINT32(&MF_MT_AVG_BITRATE, w * h * 12 * FPS)?;
        Ok(t)
    }
}

fn set_device_stream_attrs(a: &IMFAttributes, index: u32) -> Result<()> {
    unsafe {
        a.SetGUID(&MF_DEVICESTREAM_STREAM_CATEGORY, &PINNAME_VIDEO_CAPTURE)?;
        a.SetUINT32(&MF_DEVICESTREAM_STREAM_ID, index)?;
        a.SetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED, 1)?;
        a.SetUINT32(&MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES, MFFrameSourceTypes_Color.0 as u32)?;
    }
    Ok(())
}

pub fn frame_size(t: &IMFMediaType) -> Result<(u32, u32)> {
    let v = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE)? };
    Ok(((v >> 32) as u32, v as u32))
}

impl Stream {
    pub fn new(index: u32, source: IMFMediaSource) -> Result<Self> {
        let types: Vec<Option<IMFMediaType>> = SIZES.iter().map(|&(w, h)| media_type(w, h).map(Some)).collect::<Result<_>>()?;
        let descriptor = unsafe { MFCreateStreamDescriptor(index, &types)? };
        unsafe { descriptor.GetMediaTypeHandler()?.SetCurrentMediaType(types[0].as_ref())? };
        set_device_stream_attrs(&descriptor, index)?;
        let mut a = None;
        unsafe { MFCreateAttributes(&mut a, 4)? };
        let attributes = a.ok_or(E_POINTER)?;
        set_device_stream_attrs(&attributes, index)?;
        Ok(Stream {
            queue: unsafe { MFCreateEventQueue()? },
            descriptor,
            attributes,
            st: Mutex::new(State {
                source: Some(source),
                allocator: None,
                state: MF_STREAM_STATE_STOPPED,
                selected: false,
                producer: Producer::new(),
                frame: Vec::new(),
                shutdown: false,
            }),
            _c: crate::Counted::new(),
        })
    }

    pub fn descriptor(&self) -> &IMFStreamDescriptor {
        &self.descriptor
    }

    pub fn attributes(&self) -> &IMFAttributes {
        &self.attributes
    }

    /// Marks the stream selected; returns whether it was selected before (MEUpdatedStream vs MENewStream).
    pub fn mark_selected(&self) -> bool {
        let mut st = self.st.lock().unwrap();
        std::mem::replace(&mut st.selected, true)
    }

    fn current_type(&self) -> Result<IMFMediaType> {
        unsafe { self.descriptor.GetMediaTypeHandler()?.GetCurrentMediaType() }
    }

    pub fn start(&self, now: i64) -> Result<()> {
        let mut st = self.st.lock().unwrap();
        if let Some(a) = &st.allocator {
            let t = self.current_type()?;
            unsafe { a.InitializeSampleAllocator(ALLOCATOR_SAMPLES, &t)? };
        }
        st.state = MF_STREAM_STATE_RUNNING;
        let pv = pv_i8(now);
        unsafe { self.queue.QueueEventParamVar(MEStreamStarted.0 as u32, &GUID::zeroed(), S_OK, &pv) }
    }

    pub fn stop(&self) -> Result<()> {
        let mut st = self.st.lock().unwrap();
        if st.state != MF_STREAM_STATE_RUNNING {
            return Ok(());
        }
        st.state = MF_STREAM_STATE_STOPPED;
        if let Some(a) = &st.allocator {
            let _ = unsafe { a.UninitializeSampleAllocator() };
        }
        st.producer.release();
        unsafe { self.queue.QueueEventParamVar(MEStreamStopped.0 as u32, &GUID::zeroed(), S_OK, std::ptr::null()) }
    }

    pub fn shutdown(&self) {
        let mut st = self.st.lock().unwrap();
        st.shutdown = true;
        st.source = None;
        if let Some(a) = st.allocator.take() {
            let _ = unsafe { a.UninitializeSampleAllocator() };
        }
        st.producer.release();
        let _ = unsafe { self.queue.Shutdown() };
    }

    pub fn set_allocator(&self, a: IMFVideoSampleAllocator) {
        self.st.lock().unwrap().allocator = Some(a);
    }

    pub fn set_media_type(&self, t: &IMFMediaType) -> Result<()> {
        let h = unsafe { self.descriptor.GetMediaTypeHandler()? };
        unsafe { h.IsMediaTypeSupported(t, None)? };
        unsafe { h.SetCurrentMediaType(t) }
    }
}

/// Copies a packed NV12 frame (`w`×`h`) into a media buffer, honouring the pitch of 2D buffers.
fn copy_into(buffer: &IMFMediaBuffer, src: &[u8], w: usize, h: usize) -> Result<()> {
    let need = w * h * 3 / 2;
    if let Ok(b2) = buffer.cast::<IMF2DBuffer2>() {
        let (mut scan0, mut pitch, mut start, mut len) = (std::ptr::null_mut(), 0i32, std::ptr::null_mut(), 0u32);
        unsafe { b2.Lock2DSize(MF2DBuffer_LockFlags_Write, &mut scan0, &mut pitch, &mut start, &mut len)? };
        let p = pitch as isize;
        if p >= w as isize && (len as usize) >= p as usize * h * 3 / 2 {
            unsafe {
                for y in 0..h * 3 / 2 {
                    std::ptr::copy_nonoverlapping(src.as_ptr().add(y * w), scan0.offset(p * y as isize), w);
                }
            }
        }
        unsafe { b2.Unlock2D()? };
        return Ok(());
    }
    let mut data = std::ptr::null_mut();
    let mut max = 0u32;
    unsafe { buffer.Lock(&mut data, Some(&mut max), None)? };
    if max as usize >= need {
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), data, need) };
    }
    unsafe {
        buffer.Unlock()?;
        buffer.SetCurrentLength(need as u32)?;
    }
    Ok(())
}

impl IMFMediaEventGenerator_Impl for Stream_Impl {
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

impl IMFMediaStream_Impl for Stream_Impl {
    fn GetMediaSource(&self) -> Result<IMFMediaSource> {
        self.st.lock().unwrap().source.clone().ok_or_else(|| MF_E_SHUTDOWN.into())
    }

    fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
        Ok(self.descriptor.clone())
    }

    fn RequestSample(&self, token: Ref<IUnknown>) -> Result<()> {
        let mut guard = self.st.lock().unwrap();
        let st = &mut *guard;
        if st.shutdown {
            return Err(MF_E_SHUTDOWN.into());
        }
        if st.state != MF_STREAM_STATE_RUNNING {
            return Err(MF_E_MEDIA_SOURCE_WRONGSTATE.into());
        }
        let (w, h) = frame_size(&self.current_type()?)?;
        st.producer.pace(FRAME_100NS);
        st.producer.fill(&mut st.frame, w, h);
        let sample = match &st.allocator {
            Some(a) => unsafe { a.AllocateSample()? },
            None => unsafe {
                let s = MFCreateSample()?;
                s.AddBuffer(&MFCreateMemoryBuffer(w * h * 3 / 2)?)?;
                s
            },
        };
        let buffer = unsafe { sample.GetBufferByIndex(0)? };
        copy_into(&buffer, &st.frame, w as usize, h as usize)?;
        unsafe {
            sample.SetSampleTime(MFGetSystemTime())?;
            sample.SetSampleDuration(FRAME_100NS)?;
            if let Some(t) = token.as_ref() {
                sample.SetUnknown(&MFSampleExtension_Token, t)?;
            }
            self.queue.QueueEventParamUnk(MEMediaSample.0 as u32, &GUID::zeroed(), S_OK, &sample)?;
        }
        st.producer.notify_pull();
        Ok(())
    }
}

impl IMFMediaStream2_Impl for Stream_Impl {
    fn SetStreamState(&self, value: MF_STREAM_STATE) -> Result<()> {
        let now = unsafe { MFGetSystemTime() };
        let cur = self.st.lock().unwrap().state;
        if cur == value {
            return Ok(());
        }
        if value == MF_STREAM_STATE_RUNNING {
            self.start(now)
        } else if value == MF_STREAM_STATE_STOPPED {
            self.stop()
        } else {
            Err(MF_E_INVALID_STATE_TRANSITION.into())
        }
    }

    fn GetStreamState(&self) -> Result<MF_STREAM_STATE> {
        Ok(self.st.lock().unwrap().state)
    }
}

impl IKsControl_Impl for Stream_Impl {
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
