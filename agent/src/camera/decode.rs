//! H.264 → NV12 with the Media Foundation H.264 decoder MFT (low-latency mode). The caller has initialised COM
//! (MTA) and Media Foundation on this thread.

use windows::core::{Interface, Result};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub struct Decoder {
    mft: IMFTransform,
    /// coded size (may be padded) and visible size
    coded: (usize, usize),
    visible: (usize, usize),
    out: Option<IMFSample>,
    out_size: u32,
}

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

impl Decoder {
    pub fn new() -> Result<Decoder> {
        let mft: IMFTransform = unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)? };
        if let Ok(a) = unsafe { mft.GetAttributes() } {
            let _ = unsafe { a.SetUINT32(&CODECAPI_AVLowLatencyMode, 1) };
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
        Ok(Decoder { mft, coded, visible, out: None, out_size: 0 })
    }

    /// Visible picture size of the last decoded frame.
    pub fn size(&self) -> (usize, usize) {
        self.visible
    }

    /// Drops queued data (after lost frames; the next key frame restarts decoding).
    pub fn flush(&mut self) {
        let _ = unsafe { self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
    }

    /// Decodes one access unit; `sink` gets every ready NV12 picture (packed, visible size).
    pub fn push(&mut self, annexb: &[u8], time_100ns: i64, sink: &mut dyn FnMut(&[u8], usize, usize)) -> Result<()> {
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
            let provides = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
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
                    if self.read(&s, &mut pic).is_ok() {
                        sink(&pic, self.visible.0, self.visible.1);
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

    /// Copies the visible NV12 picture out of a decoder sample.
    fn read(&self, s: &IMFSample, pic: &mut Vec<u8>) -> Result<()> {
        let (vw, vh) = self.visible;
        let (_, ch) = self.coded;
        pic.resize(vw * vh * 3 / 2, 0);
        let buf = unsafe { s.GetBufferByIndex(0)? };
        if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
            let mut p = std::ptr::null_mut();
            let mut pitch = 0i32;
            unsafe { b2.Lock2D(&mut p, &mut pitch)? };
            let r = copy_planes(p, pitch as usize, ch, vw, vh, pic);
            unsafe { b2.Unlock2D()? };
            return r;
        }
        let mut p = std::ptr::null_mut();
        let mut len = 0u32;
        unsafe { buf.Lock(&mut p, None, Some(&mut len))? };
        let pitch = self.coded.0.max(vw);
        let r = if (len as usize) >= pitch * ch * 3 / 2 { copy_planes(p, pitch, ch, vw, vh, pic) } else { Err(E_FAIL.into()) };
        unsafe { buf.Unlock()? };
        r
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

