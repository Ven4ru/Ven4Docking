//! H.264 → NV12 with the Media Foundation H.264 decoder MFT (low-latency mode). The caller has initialised COM
//! (MTA) and Media Foundation on this thread.
//!
//! The decoder works on the video card (DXVA through a D3D11 device) when the card can decode H.264 to NV12;
//! decoded pictures stay in video memory and are copied out through two staging textures, one frame behind: the copy
//! of a picture is read while the card copies the next one, so the CPU never waits for the card.
//! Without such a card (virtual machines, the basic display driver) or when the card fails mid-stream, the same
//! MFT decodes in software.

use windows::core::{Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// The video card side of a hardware decoder.
struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// the video card's name
    name: String,
    /// keeps the device alive for the MFT
    _manager: IMFDXGIDeviceManager,
    /// two staging textures of `dims`
    ring: Vec<ID3D11Texture2D>,
    dims: (u32, u32),
    next: usize,
    /// the ring slot copied last and its visible size
    copied: Option<(usize, usize, usize)>,
}

pub struct Decoder {
    mft: IMFTransform,
    gpu: Option<Gpu>,
    /// coded size (may be padded) and visible size
    coded: (usize, usize),
    visible: (usize, usize),
    out: Option<IMFSample>,
    out_size: u32,
    /// video card errors so far; after `GPU_TRIES` the decoder stays in software
    gpu_errors: u32,
}

const GPU_TRIES: u32 = 3;

fn set_nv12_output(mft: &IMFTransform) -> Result<((usize, usize), (usize, usize))> {
    let mut i = 0;
    loop {
        let t = unsafe { mft.GetOutputAvailableType(0, i)? };
        if unsafe { t.GetGUID(&MF_MT_SUBTYPE)? } == MFVideoFormat_NV12 {
            unsafe { mft.SetOutputType(0, &t, 0)? };
            let fs = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0) };
            let coded = ((fs >> 32) as usize, fs as u32 as usize);
            let mut visible = coded;
            let mut area = MFVideoArea::default();
            let mut got = 0u32;
            let blob = unsafe {
                t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, std::slice::from_raw_parts_mut(&mut area as *mut MFVideoArea as *mut u8, std::mem::size_of::<MFVideoArea>()), Some(&mut got))
            };
            if blob.is_ok() && area.Area.cx > 0 && area.Area.cy > 0 {
                visible = (area.Area.cx as usize, area.Area.cy as usize);
            }
            return Ok((coded, visible));
        }
        i += 1;
    }
}

/// Microsoft Basic Render Driver (software rasteriser): no video decoding.
const BASIC_RENDER: (u32, u32) = (0x1414, 0x8c);

/// A D3D11 device of the first real video card (in the system's order, the main one first) that decodes H.264 to
/// NV12, with the card's name.
fn gpu_device() -> Option<(ID3D11Device, ID3D11DeviceContext, String)> {
    let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.ok()?;
    let mut i = 0;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(i) } {
        i += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
        if (desc.VendorId, desc.DeviceId) == BASIC_RENDER || desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        if let Some((d, c)) = device_on(&adapter) {
            let n = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            return Some((d, c, String::from_utf16_lossy(&desc.Description[..n])));
        }
    }
    None
}

fn device_on(adapter: &IDXGIAdapter1) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let levels: [D3D_FEATURE_LEVEL; 4] = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mut device = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .ok()?;
    }
    let (device, context) = (device?, context?);
    let video = device.cast::<ID3D11VideoDevice>().ok()?;
    let nv12 = unsafe { video.CheckVideoDecoderFormat(&D3D11_DECODER_PROFILE_H264_VLD_NOFGT, DXGI_FORMAT_NV12).ok()? };
    if !nv12.as_bool() {
        return None;
    }
    // the MFT and this thread share the immediate context
    let _ = unsafe { device.cast::<ID3D11Multithread>().ok()?.SetMultithreadProtected(true) };
    Some((device, context))
}

fn create(hardware: bool) -> Result<Decoder> {
    let mft: IMFTransform = unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)? };
    let attrs = unsafe { mft.GetAttributes().ok() };
    if let Some(a) = &attrs {
        // without it the decoder holds about 20 pictures (0.7 s) for a slightly lower CPU share
        let _ = unsafe { a.SetUINT32(&CODECAPI_AVLowLatencyMode, 1) };
    }
    let mut gpu = None;
    if hardware && attrs.as_ref().is_some_and(|a| unsafe { a.GetUINT32(&MF_SA_D3D11_AWARE) }.unwrap_or(0) != 0) {
        if let Some((device, context, name)) = gpu_device() {
            let (manager, token) = super::mf::create_dxgi_device_manager()?;
            unsafe {
                manager.ResetDevice(&device, token)?;
                mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            }
            gpu = Some(Gpu { device, context, name, _manager: manager, ring: Vec::new(), dims: (0, 0), next: 0, copied: None });
        }
    }
    if hardware && gpu.is_none() {
        return Err(E_FAIL.into());
    }
    let t = super::mf::create_media_type()?;
    unsafe {
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        mft.SetInputType(0, &t, 0)?;
    }
    let (coded, visible) = set_nv12_output(&mft)?;
    unsafe {
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
    }
    Ok(Decoder { mft, gpu, coded, visible, out: None, out_size: 0, gpu_errors: 0 })
}

impl Decoder {
    /// On the video card when it can, otherwise in software.
    pub fn new() -> Result<Decoder> {
        create(true).or_else(|_| create(false))
    }

    /// `hardware`: only on the video card (an error without one) or only in software.
    pub fn with(hardware: bool) -> Result<Decoder> {
        create(hardware)
    }

    /// Decodes on the video card.
    pub fn hardware(&self) -> bool {
        self.gpu.is_some()
    }

    /// Name of the video card that decodes.
    pub fn adapter(&self) -> Option<&str> {
        self.gpu.as_ref().map(|g| g.name.as_str())
    }

    /// Visible picture size of the last decoded frame.
    pub fn size(&self) -> (usize, usize) {
        self.visible
    }

    /// Drops queued data (after lost frames; the next key frame restarts decoding).
    pub fn flush(&mut self) {
        let _ = unsafe { self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
        if let Some(g) = self.gpu.as_mut() {
            g.copied = None;
        }
    }

    /// Decodes one access unit; `sink` gets every ready NV12 picture (packed, visible size). On an error of the
    /// video card the decoder is made anew (in software after `GPU_TRIES` errors) and the error is returned:
    /// decoding restarts from the next key frame.
    pub fn push(&mut self, annexb: &[u8], time_100ns: i64, sink: &mut dyn FnMut(&[u8], usize, usize)) -> Result<()> {
        let r = self.push_inner(annexb, time_100ns, sink);
        if r.is_err() && self.gpu.is_some() {
            let errors = self.gpu_errors + 1;
            *self = if errors < GPU_TRIES { Decoder::new()? } else { create(false)? };
            self.gpu_errors = errors;
        }
        r
    }

    fn push_inner(&mut self, annexb: &[u8], time_100ns: i64, sink: &mut dyn FnMut(&[u8], usize, usize)) -> Result<()> {
        let sample = super::mf::create_sample()?;
        let buf = super::mf::create_memory_buffer(annexb.len() as u32)?;
        unsafe {
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(annexb.as_ptr(), p, annexb.len());
            buf.Unlock()?;
            buf.SetCurrentLength(annexb.len() as u32)?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(time_100ns)?;
        }
        match unsafe { self.mft.ProcessInput(0, &sample, 0) } {
            Ok(()) => {}
            Err(e) if e.code() == MF_E_NOTACCEPTING => {
                self.drain(sink)?;
                unsafe { self.mft.ProcessInput(0, &sample, 0)? };
            }
            Err(e) => return Err(e),
        }
        self.drain(sink)
    }

    fn drain(&mut self, sink: &mut dyn FnMut(&[u8], usize, usize)) -> Result<()> {
        let mut pic: Vec<u8> = Vec::new();
        loop {
            let info = unsafe { self.mft.GetOutputStreamInfo(0)? };
            let provides = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
            if !provides && (self.out.is_none() || self.out_size < info.cbSize) {
                let s = super::mf::create_sample()?;
                unsafe { s.AddBuffer(&super::mf::create_memory_buffer(info.cbSize)?)? };
                self.out = Some(s);
                self.out_size = info.cbSize;
            }
            if let Some(s) = self.out.as_ref().filter(|_| !provides) {
                // a reused output sample must come back empty
                unsafe {
                    let _ = s.GetBufferByIndex(0).and_then(|b| b.SetCurrentLength(0));
                    let _ = s.DeleteAllItems();
                }
            }
            let mut db = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: std::mem::ManuallyDrop::new(if provides { None } else { self.out.clone() }),
                dwStatus: 0,
                pEvents: std::mem::ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            let r = unsafe { self.mft.ProcessOutput(0, &mut db, &mut status) };
            let sample = unsafe { std::mem::ManuallyDrop::take(&mut db[0].pSample) };
            drop(unsafe { std::mem::ManuallyDrop::take(&mut db[0].pEvents) });
            match r {
                Ok(()) => {
                    let s = sample.ok_or(windows::core::Error::from(E_FAIL))?;
                    if let Ok(Some((w, h))) = self.read(&s, &mut pic) {
                        sink(&pic, w, h);
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let (c, v) = set_nv12_output(&self.mft)?;
                    self.coded = c;
                    self.visible = v;
                    self.out = None;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Copies the visible NV12 picture out of a decoder sample; its size, or `None` while the video card has only
    /// started copying the first picture.
    fn read(&mut self, s: &IMFSample, pic: &mut Vec<u8>) -> Result<Option<(usize, usize)>> {
        let (vw, vh) = self.visible;
        let (_, ch) = self.coded;
        pic.resize(vw * vh * 3 / 2, 0);
        let buf = unsafe { s.GetBufferByIndex(0)? };
        if let (Some(gpu), Ok(d)) = (self.gpu.as_mut(), buf.cast::<IMFDXGIBuffer>()) {
            return gpu.read(&d, vw, vh, pic);
        }
        if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
            let mut p = std::ptr::null_mut();
            let mut pitch = 0i32;
            unsafe { b2.Lock2D(&mut p, &mut pitch)? };
            let r = copy_planes(p, pitch as usize, ch, vw, vh, pic);
            unsafe { b2.Unlock2D()? };
            return r.map(|_| Some((vw, vh)));
        }
        let mut p = std::ptr::null_mut();
        let mut len = 0u32;
        unsafe { buf.Lock(&mut p, None, Some(&mut len))? };
        let pitch = self.coded.0.max(vw);
        let r = if (len as usize) >= pitch * ch * 3 / 2 { copy_planes(p, pitch, ch, vw, vh, pic) } else { Err(E_FAIL.into()) };
        unsafe { buf.Unlock()? };
        r.map(|_| Some((vw, vh)))
    }
}

impl Gpu {
    /// Starts copying this picture to a staging texture and reads the one copied before it.
    fn read(&mut self, buf: &IMFDXGIBuffer, vw: usize, vh: usize, pic: &mut Vec<u8>) -> Result<Option<(usize, usize)>> {
        let tex: ID3D11Texture2D = unsafe {
            let mut p = std::ptr::null_mut();
            buf.GetResource(&ID3D11Texture2D::IID, &mut p)?;
            ID3D11Texture2D::from_raw(p)
        };
        let sub = unsafe { buf.GetSubresourceIndex()? };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut desc) };
        if desc.Format != DXGI_FORMAT_NV12 || (desc.Width as usize) < vw || (desc.Height as usize) < vh {
            return Err(E_FAIL.into());
        }
        if self.ring.is_empty() || self.dims != (desc.Width, desc.Height) {
            let sd = D3D11_TEXTURE2D_DESC {
                Width: desc.Width,
                Height: desc.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            self.ring.clear();
            for _ in 0..2 {
                let mut t = None;
                unsafe { self.device.CreateTexture2D(&sd, None, Some(&mut t))? };
                self.ring.push(t.ok_or(windows::core::Error::from(E_FAIL))?);
            }
            self.dims = (desc.Width, desc.Height);
            self.next = 0;
            self.copied = None;
        }
        let slot = self.next;
        self.next = (slot + 1) % self.ring.len();
        unsafe {
            self.context.CopySubresourceRegion(&self.ring[slot], 0, 0, 0, 0, &tex, sub, None);
            self.context.Flush();
        }
        let Some((prev, pw, ph)) = self.copied.replace((slot, vw, vh)) else {
            return Ok(None);
        };
        pic.resize(pw * ph * 3 / 2, 0);
        let staging = &self.ring[prev];
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let r = copy_planes(m.pData as *const u8, m.RowPitch as usize, self.dims.1 as usize, pw, ph, pic);
            self.context.Unmap(staging, 0);
            r.map(|_| Some((pw, ph)))
        }
    }
}

fn copy_planes(p: *const u8, pitch: usize, coded_h: usize, vw: usize, vh: usize, pic: &mut [u8]) -> Result<()> {
    if p.is_null() || pitch < vw {
        return Err(E_FAIL.into());
    }
    unsafe {
        for y in 0..vh {
            std::ptr::copy_nonoverlapping(p.add(y * pitch), pic.as_mut_ptr().add(y * vw), vw);
        }
        let uv = p.add(pitch * coded_h.max(vh));
        for y in 0..vh / 2 {
            std::ptr::copy_nonoverlapping(uv.add(y * pitch), pic.as_mut_ptr().add(vw * vh + y * vw), vw);
        }
    }
    Ok(())
}
