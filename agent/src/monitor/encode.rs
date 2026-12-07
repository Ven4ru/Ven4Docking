//! H.264 of the monitor picture with the encoders of Windows (Media Foundation), spec 1.4 §5.
//!
//! Hardware: the first transform of `MFTEnumEx(HARDWARE | SORTANDFILTER)` (QuickSync, NVENC, AMF) — asynchronous,
//! fed with NV12 textures of the video card through `IMFDXGIDeviceManager`; BGRA → NV12 also on the card
//! (`ID3D11VideoProcessor`). Low-latency mode, no B-frames, a key frame every 2 s and on request, CBR 6 Mbit/s.
//! No hardware encoder, or it failed three times: the software «Microsoft H264 Encoder» (synchronous, NV12 in memory),
//! 30 frames a second. SPS/PPS go before every key frame (the phone may make its decoder anew at any key frame).

/// Bit rate of the stream.
pub const BITRATE: u32 = 6_000_000;
/// Frame rate given to the encoders (frames come only on change, so this is a ceiling).
pub const FPS_HW: u32 = 60;
pub const FPS_SW: u32 = 30;
/// Hardware failures before switching to software.
pub const HW_TRIES: u32 = 3;

/// NAL unit types of an Annex-B access unit, in order.
pub fn nal_types(au: &[u8]) -> Vec<u8> {
    nal_ranges(au).into_iter().map(|(s, _)| au[s] & 0x1f).collect()
}

/// Ranges (start of the NAL header, end) of the NAL units of an Annex-B buffer.
pub fn nal_ranges(b: &[u8]) -> Vec<(usize, usize)> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(starts.len());
    for (k, &s) in starts.iter().enumerate() {
        if s >= b.len() {
            continue;
        }
        let mut e = if k + 1 < starts.len() { starts[k + 1] - 3 } else { b.len() };
        // a 4-byte start code of the next unit: its leading zero is not ours
        while e > s && k + 1 < starts.len() && b[e - 1] == 0 {
            e -= 1;
        }
        out.push((s, e));
    }
    out
}

pub fn is_key(au: &[u8]) -> bool {
    nal_types(au).contains(&5)
}

/// Remembered SPS/PPS of the stream.
#[derive(Default, Clone)]
pub struct Params {
    pub sps: Option<Vec<u8>>,
    pub pps: Option<Vec<u8>>,
}

/// Takes SPS/PPS from `au` (remembers them) and puts them in front of a key frame that has none.
pub fn ensure_params(au: Vec<u8>, p: &mut Params) -> Vec<u8> {
    let ranges = nal_ranges(&au);
    let mut has_sps = false;
    let mut has_pps = false;
    let mut key = false;
    for &(s, e) in &ranges {
        match au[s] & 0x1f {
            7 => {
                has_sps = true;
                p.sps = Some(au[s..e].to_vec());
            }
            8 => {
                has_pps = true;
                p.pps = Some(au[s..e].to_vec());
            }
            5 => key = true,
            _ => {}
        }
    }
    if !key || (has_sps && has_pps) {
        return au;
    }
    let (Some(sps), Some(pps)) = (&p.sps, &p.pps) else { return au };
    let mut out = Vec::with_capacity(au.len() + sps.len() + pps.len() + 8);
    for n in [sps, pps] {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(n);
    }
    out.extend_from_slice(&au);
    out
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use super::*;
    use crate::camera::mf;
    use windows::core::{Interface, Result};
    use windows::Win32::Foundation::{E_FAIL, HMODULE};
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_UI4};

    /// The video card: one device for capture, conversion and the hardware encoder.
    pub struct Gpu {
        pub device: ID3D11Device,
        pub context: ID3D11DeviceContext,
    }

    impl Gpu {
        pub fn new() -> Result<Gpu> {
            let levels: [D3D_FEATURE_LEVEL; 4] = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
            let mut device = None;
            let mut context = None;
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )?;
            }
            let (device, context) = (device.ok_or(windows::core::Error::from(E_FAIL))?, context.ok_or(windows::core::Error::from(E_FAIL))?);
            // the encoder works with the same immediate context from its own threads
            let _ = unsafe { device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
            Ok(Gpu { device, context })
        }
    }

    fn texture(dev: &ID3D11Device, w: u32, h: u32, format: DXGI_FORMAT, bind: u32, usage: D3D11_USAGE, cpu: u32) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage,
            BindFlags: bind,
            CPUAccessFlags: cpu,
            MiscFlags: 0,
        };
        let mut t = None;
        unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t))? };
        t.ok_or(E_FAIL.into())
    }

    /// BGRA → NV12 on the video card, into a small ring of NV12 textures (the asynchronous encoder may still hold
    /// the previous ones).
    pub struct Converter {
        vctx: ID3D11VideoContext,
        vp: ID3D11VideoProcessor,
        src: ID3D11Texture2D,
        src_view: ID3D11VideoProcessorInputView,
        outs: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
        next: usize,
        pub size: (u32, u32),
        /// the last converted picture (for a key frame on request when the screen is still)
        pub last: Option<ID3D11Texture2D>,
    }

    const RING: usize = 4;

    impl Converter {
        pub fn new(gpu: &Gpu, w: u32, h: u32) -> Result<Converter> {
            let vdev: ID3D11VideoDevice = gpu.device.cast()?;
            let vctx: ID3D11VideoContext = gpu.context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
            let cd = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: w,
                InputHeight: h,
                OutputFrameRate: rate,
                OutputWidth: w,
                OutputHeight: h,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            };
            let en = unsafe { vdev.CreateVideoProcessorEnumerator(&cd)? };
            let vp = unsafe { vdev.CreateVideoProcessor(&en, 0)? };
            let src = texture(&gpu.device, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, D3D11_USAGE_DEFAULT, 0)?;
            let ivd = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
            };
            let mut src_view = None;
            unsafe { vdev.CreateVideoProcessorInputView(&src, &en, &ivd, Some(&mut src_view))? };
            let ovd = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
            };
            let mut outs = Vec::with_capacity(RING);
            for _ in 0..RING {
                let t = texture(&gpu.device, w, h, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET.0 as u32, D3D11_USAGE_DEFAULT, 0)?;
                let mut v = None;
                unsafe { vdev.CreateVideoProcessorOutputView(&t, &en, &ovd, Some(&mut v))? };
                outs.push((t, v.ok_or(windows::core::Error::from(E_FAIL))?));
            }
            // the whole picture, no scaling: the monitor has the size of the stream
            unsafe {
                let r = windows::Win32::Foundation::RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
                vctx.VideoProcessorSetStreamSourceRect(&vp, 0, true, Some(&r));
                vctx.VideoProcessorSetStreamDestRect(&vp, 0, true, Some(&r));
                vctx.VideoProcessorSetOutputTargetRect(&vp, true, Some(&r));
                vctx.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);
            }
            Ok(Converter { vctx, vp, src, src_view: src_view.ok_or(windows::core::Error::from(E_FAIL))?, outs, next: 0, size: (w, h), last: None })
        }

        /// Converts a captured BGRA texture (at least `size`), returns the NV12 texture.
        pub fn convert(&mut self, gpu: &Gpu, frame: &ID3D11Texture2D) -> Result<ID3D11Texture2D> {
            let (w, h) = self.size;
            let b = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
            unsafe { gpu.context.CopySubresourceRegion(&self.src, 0, 0, 0, 0, frame, 0, Some(&b)) };
            let (out, view) = self.outs[self.next].clone();
            self.next = (self.next + 1) % self.outs.len();
            let stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(Some(self.src_view.clone())), ..Default::default() };
            let streams = [stream];
            let r = unsafe { self.vctx.VideoProcessorBlt(&self.vp, &view, 0, &streams) };
            let [mut s] = streams;
            unsafe { std::mem::ManuallyDrop::drop(&mut s.pInputSurface) };
            r?;
            self.last = Some(out.clone());
            Ok(out)
        }
    }

    pub struct Encoded {
        pub data: Vec<u8>,
        pub key: bool,
        pub time_100ns: i64,
    }

    fn var_u4(v: u32) -> VARIANT {
        VARIANT { Anonymous: VARIANT_0 { Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 { vt: VT_UI4, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: VARIANT_0_0_0 { ulVal: v } }) } }
    }

    fn var_bool(v: bool) -> VARIANT {
        VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_BOOL,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 { boolVal: windows::Win32::Foundation::VARIANT_BOOL(if v { -1 } else { 0 }) },
                }),
            },
        }
    }

    fn codec_settings(mft: &IMFTransform, fps: u32) {
        let Ok(api) = mft.cast::<ICodecAPI>() else { return };
        unsafe {
            let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &var_bool(true));
            let _ = api.SetValue(&CODECAPI_AVEncCommonRateControlMode, &var_u4(eAVEncCommonRateControlMode_CBR.0 as u32));
            let _ = api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &var_u4(BITRATE));
            let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &var_u4(fps * 2));
            let _ = api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &var_u4(0));
        }
    }

    fn force_key(mft: &IMFTransform) {
        if let Ok(api) = mft.cast::<ICodecAPI>() {
            let _ = unsafe { api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &var_u4(1)) };
        }
    }

    fn set_types(mft: &IMFTransform, w: u32, h: u32, fps: u32) -> Result<()> {
        let size = ((w as u64) << 32) | h as u64;
        let rate = ((fps as u64) << 32) | 1;
        let out = mf::create_media_type()?;
        unsafe {
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, BITRATE)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            out.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
            mft.SetOutputType(0, &out, 0)?;
        }
        // input: the encoder's own NV12 type with our size
        let mut i = 0;
        loop {
            let t = unsafe { mft.GetInputAvailableType(0, i) };
            let t = match t {
                Ok(t) => t,
                Err(_) => {
                    let t = mf::create_media_type()?;
                    unsafe {
                        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                    }
                    t
                }
            };
            if unsafe { t.GetGUID(&MF_MT_SUBTYPE)? } == MFVideoFormat_NV12 {
                unsafe {
                    t.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
                    t.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
                    t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
                    t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                    mft.SetInputType(0, &t, 0)?;
                }
                return Ok(());
            }
            i += 1;
            if i > 64 {
                return Err(E_FAIL.into());
            }
        }
    }

    fn sample_bytes(s: &IMFSample) -> Result<Vec<u8>> {
        let b = unsafe { s.ConvertToContiguousBuffer()? };
        let mut p = std::ptr::null_mut();
        let mut len = 0u32;
        unsafe { b.Lock(&mut p, None, Some(&mut len))? };
        let v = unsafe { std::slice::from_raw_parts(p, len as usize).to_vec() };
        unsafe { b.Unlock()? };
        Ok(v)
    }

    /// One `ProcessOutput`; `Ok(None)` — nothing ready (`NEED_MORE_INPUT`).
    fn take_output(mft: &IMFTransform, own_sample: Option<u32>) -> Result<Option<Encoded>> {
        let sample = match own_sample {
            Some(cb) => {
                let s = mf::create_sample()?;
                let b = mf::create_memory_buffer(cb.max(1 << 20))?;
                unsafe { s.AddBuffer(&b)? };
                Some(s)
            }
            None => None,
        };
        let mut db = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: std::mem::ManuallyDrop::new(sample), dwStatus: 0, pEvents: std::mem::ManuallyDrop::new(None) }];
        let mut status = 0u32;
        let r = unsafe { mft.ProcessOutput(0, &mut db, &mut status) };
        let [mut d] = db;
        let sample = unsafe { std::mem::ManuallyDrop::take(&mut d.pSample) };
        unsafe { std::mem::ManuallyDrop::drop(&mut d.pEvents) };
        match r {
            Ok(()) => {}
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                // the encoder changed its output type: take the one it offers
                let t = unsafe { mft.GetOutputAvailableType(0, 0)? };
                unsafe { mft.SetOutputType(0, &t, 0)? };
                return Ok(None);
            }
            Err(e) => return Err(e),
        }
        let Some(s) = sample else { return Ok(None) };
        let data = sample_bytes(&s)?;
        let time_100ns = unsafe { s.GetSampleTime() }.unwrap_or(0);
        let key = unsafe { s.GetUINT32(&MFSampleExtension_CleanPoint) }.unwrap_or(0) != 0 || is_key(&data);
        Ok(Some(Encoded { data, key, time_100ns }))
    }

    fn input_sample(buf: &IMFMediaBuffer, time_100ns: i64, fps: u32) -> Result<IMFSample> {
        let s = mf::create_sample()?;
        unsafe {
            s.AddBuffer(buf)?;
            s.SetSampleTime(time_100ns)?;
            s.SetSampleDuration(10_000_000 / fps as i64)?;
        }
        Ok(s)
    }

    fn friendly_name(a: &IMFActivate) -> String {
        let mut p = windows::core::PWSTR::null();
        let mut n = 0u32;
        if unsafe { a.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut p, &mut n) }.is_err() || p.is_null() {
            return String::new();
        }
        let s = unsafe { p.to_string() }.unwrap_or_default();
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _)) };
        s
    }

    /// The hardware encoder (asynchronous MFT).
    pub struct Hw {
        mft: IMFTransform,
        events: IMFMediaEventGenerator,
        _manager: IMFDXGIDeviceManager,
        need: u32,
        in_flight: u32,
        provides: bool,
        pub name: String,
    }

    impl Hw {
        pub fn new(gpu: &Gpu, w: u32, h: u32) -> Result<Hw> {
            let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
            let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
            let list = mf::mft_enum_ex(MFT_CATEGORY_VIDEO_ENCODER, (MFT_ENUM_FLAG_HARDWARE.0 | MFT_ENUM_FLAG_SORTANDFILTER.0) as u32, Some(&input), Some(&output))?;
            let mut last = windows::core::Error::from(E_FAIL);
            for a in list {
                let name = friendly_name(&a);
                match Self::open(gpu, &a, w, h, name.clone()) {
                    Ok(e) => return Ok(e),
                    Err(e) => {
                        tracing::info!("monitor: hardware encoder «{name}»: {e}");
                        let _ = unsafe { a.ShutdownObject() };
                        last = e;
                    }
                }
            }
            Err(last)
        }

        fn open(gpu: &Gpu, a: &IMFActivate, w: u32, h: u32, name: String) -> Result<Hw> {
            let mft: IMFTransform = unsafe { a.ActivateObject()? };
            let attrs = unsafe { mft.GetAttributes()? };
            if unsafe { attrs.GetUINT32(&MF_TRANSFORM_ASYNC) }.unwrap_or(0) != 0 {
                unsafe { attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)? };
            }
            let _ = unsafe { attrs.SetUINT32(&MF_LOW_LATENCY, 1) };
            let (manager, token) = mf::create_dxgi_device_manager()?;
            unsafe {
                manager.ResetDevice(&gpu.device, token)?;
                mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            }
            codec_settings(&mft, FPS_HW);
            set_types(&mft, w, h, FPS_HW)?;
            let info = unsafe { mft.GetOutputStreamInfo(0)? };
            let provides = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
            unsafe {
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            }
            let events: IMFMediaEventGenerator = mft.cast()?;
            Ok(Hw { mft, events, _manager: manager, need: 0, in_flight: 0, provides, name })
        }

        /// Handles the encoder's events without waiting; ready frames go to `out`.
        pub fn poll(&mut self, out: &mut Vec<Encoded>) -> Result<()> {
            loop {
                let ev = match unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                    Ok(e) => e,
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                    Err(e) => return Err(e),
                };
                let t = unsafe { ev.GetType()? };
                if t == METransformNeedInput.0 as u32 {
                    self.need += 1;
                } else if t == METransformHaveOutput.0 as u32 {
                    if let Some(e) = take_output(&self.mft, (!self.provides).then_some(0))? {
                        self.in_flight = self.in_flight.saturating_sub(1);
                        out.push(e);
                    }
                } else if t == MEError.0 as u32 {
                    return Err(unsafe { ev.GetStatus()? }.into());
                }
            }
        }

        pub fn ready(&self) -> bool {
            self.need > 0
        }

        /// Frames given but not come out yet.
        pub fn pending(&self) -> bool {
            self.in_flight > 0
        }

        pub fn push(&mut self, nv12: &ID3D11Texture2D, time_100ns: i64, key: bool) -> Result<()> {
            if key {
                force_key(&self.mft);
            }
            let buf = mf::create_dxgi_surface_buffer(nv12)?;
            let s = input_sample(&buf, time_100ns, FPS_HW)?;
            unsafe { self.mft.ProcessInput(0, &s, 0)? };
            self.need -= 1;
            self.in_flight += 1;
            Ok(())
        }
    }

    impl Drop for Hw {
        fn drop(&mut self) {
            unsafe {
                let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
                let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
                if let Ok(s) = self.mft.cast::<IMFShutdown>() {
                    let _ = s.Shutdown();
                }
            }
        }
    }

    /// The software encoder (synchronous; NV12 read back from the video card).
    pub struct Sw {
        mft: IMFTransform,
        staging: ID3D11Texture2D,
        size: (u32, u32),
        out_size: u32,
    }

    impl Sw {
        pub fn new(gpu: &Gpu, w: u32, h: u32) -> Result<Sw> {
            let mft: IMFTransform = unsafe { CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)? };
            codec_settings(&mft, FPS_SW);
            set_types(&mft, w, h, FPS_SW)?;
            let info = unsafe { mft.GetOutputStreamInfo(0)? };
            unsafe {
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            }
            let staging = texture(&gpu.device, w, h, DXGI_FORMAT_NV12, 0, D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32)?;
            Ok(Sw { mft, staging, size: (w, h), out_size: info.cbSize })
        }

        pub fn push(&mut self, gpu: &Gpu, nv12: &ID3D11Texture2D, time_100ns: i64, key: bool, out: &mut Vec<Encoded>) -> Result<()> {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            unsafe { gpu.context.CopyResource(&self.staging, nv12) };
            let len = w * h * 3 / 2;
            let buf = mf::create_memory_buffer(len as u32)?;
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe { gpu.context.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut m))? };
            let r = (|| -> Result<()> {
                let mut dst = std::ptr::null_mut();
                unsafe { buf.Lock(&mut dst, None, None)? };
                let pitch = m.RowPitch as usize;
                let src = m.pData as *const u8;
                unsafe {
                    for y in 0..h {
                        std::ptr::copy_nonoverlapping(src.add(y * pitch), dst.add(y * w), w);
                    }
                    let uv = src.add(pitch * h);
                    for y in 0..h / 2 {
                        std::ptr::copy_nonoverlapping(uv.add(y * pitch), dst.add(w * h + y * w), w);
                    }
                    buf.Unlock()?;
                    buf.SetCurrentLength(len as u32)?;
                }
                Ok(())
            })();
            unsafe { gpu.context.Unmap(&self.staging, 0) };
            r?;
            if key {
                force_key(&self.mft);
            }
            let s = input_sample(&buf, time_100ns, FPS_SW)?;
            unsafe { self.mft.ProcessInput(0, &s, 0)? };
            while let Some(e) = take_output(&self.mft, Some(self.out_size))? {
                out.push(e);
            }
            Ok(())
        }
    }

    /// Hardware when possible, software after `HW_TRIES` failures or without a hardware encoder.
    pub enum Encoder {
        Hw(Hw),
        Sw(Sw),
    }

    impl Encoder {
        pub fn new(gpu: &Gpu, w: u32, h: u32, hw_failures: u32) -> Result<Encoder> {
            if hw_failures < HW_TRIES && std::env::var_os("VEN4DOCKING_MONITOR_SOFTWARE").is_none() {
                match Hw::new(gpu, w, h) {
                    Ok(e) => return Ok(Encoder::Hw(e)),
                    Err(e) => tracing::info!("monitor: no hardware H.264 encoder ({e}), software"),
                }
            }
            Ok(Encoder::Sw(Sw::new(gpu, w, h)?))
        }

        pub fn hardware(&self) -> bool {
            matches!(self, Encoder::Hw(_))
        }

        pub fn fps(&self) -> u32 {
            if self.hardware() {
                FPS_HW
            } else {
                FPS_SW
            }
        }

        pub fn name(&self) -> &str {
            match self {
                Encoder::Hw(h) => &h.name,
                Encoder::Sw(_) => "Microsoft H264 Encoder",
            }
        }

        /// Takes a frame now?
        pub fn ready(&self) -> bool {
            match self {
                Encoder::Hw(h) => h.ready(),
                Encoder::Sw(_) => true,
            }
        }

        pub fn pending(&self) -> bool {
            match self {
                Encoder::Hw(h) => h.pending(),
                Encoder::Sw(_) => false,
            }
        }

        pub fn poll(&mut self, out: &mut Vec<Encoded>) -> Result<()> {
            match self {
                Encoder::Hw(h) => h.poll(out),
                Encoder::Sw(_) => Ok(()),
            }
        }

        pub fn push(&mut self, gpu: &Gpu, nv12: &ID3D11Texture2D, time_100ns: i64, key: bool, out: &mut Vec<Encoded>) -> Result<()> {
            match self {
                Encoder::Hw(h) => h.push(nv12, time_100ns, key),
                Encoder::Sw(s) => s.push(gpu, nv12, time_100ns, key, out),
            }
        }
    }
}
