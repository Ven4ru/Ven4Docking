//! Test tool for the virtual camera (not shipped).
//!   vcam_probe grab <out-prefix> [pattern]   — create the camera itself, grab the «off» picture (and bars)
//!   vcam_probe grabonly <out-prefix>        — only grab from an existing «Ven4Docking» (made by the agent)
//!   vcam_probe list                         — list video capture devices
//! Creates the «Ven4Docking» virtual camera (session lifetime), lists video capture devices, grabs a frame of the
//! grey «off» picture, then (with `pattern`) writes colour bars into the shared memory like the agent does and grabs
//! again. Frames are saved as <out-prefix>-off.bmp / <out-prefix>-on.bmp. Log goes to stdout.

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prefix = args.get(2).cloned().unwrap_or_else(|| "frame".into());
    let pattern = args.iter().any(|a| a == "pattern");
    let mode = args.get(1).cloned().unwrap_or_default();
    if let Err(e) = imp::run(&mode, &prefix, pattern) {
        println!("ERROR {e:?}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod imp {
    use std::time::{Duration, Instant};
    use ven4docking_vcam::frames::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::Security::Authorization::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::System::Threading::*;
    use windows_core::{Result, HSTRING, PWSTR};

    fn user_sid() -> Result<String> {
        unsafe {
            let mut tok = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok)?;
            let mut len = 0u32;
            let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut len);
            let mut buf = vec![0u8; len as usize];
            GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), len, &mut len)?;
            let _ = CloseHandle(tok);
            let tu = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut s = PWSTR::null();
            ConvertSidToStringSidW(tu.User.Sid, &mut s)?;
            let r = s.to_string().unwrap_or_default();
            let _ = LocalFree(Some(HLOCAL(s.0 as _)));
            Ok(r)
        }
    }

    fn sa(sddl: &str) -> Result<(SECURITY_ATTRIBUTES, PSECURITY_DESCRIPTOR)> {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(sddl), SDDL_REVISION_1, &mut sd, None)? };
        Ok((SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() }, sd))
    }

    struct Writer {
        view: *mut u8,
        frame_ev: HANDLE,
        n: u64,
    }

    impl Writer {
        fn new() -> Result<Self> {
            let sid = user_sid()?;
            let (sa_map, _) = sa(&format!("D:P(A;;GA;;;{sid})(A;;GR;;;LS)"))?;
            let (sa_fe, _) = sa(&format!("D:P(A;;GA;;;{sid})(A;;0x100000;;;LS)"))?;
            let (sa_pe, _) = sa(&format!("D:P(A;;GA;;;{sid})(A;;0x100002;;;LS)"))?;
            unsafe {
                let map = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&sa_map), PAGE_READWRITE, 0, MAP_SIZE as u32, &HSTRING::from(format!("Local\\{MAP_NAME}")))?;
                let view = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, MAP_SIZE).Value as *mut u8;
                let frame_ev = CreateEventW(Some(&sa_fe), false, false, &HSTRING::from(format!("Local\\{FRAME_EVENT}")))?;
                let _pull = CreateEventW(Some(&sa_pe), false, false, &HSTRING::from(format!("Local\\{PULL_EVENT}")))?;
                *(view as *mut u32) = MAGIC;
                *(view.add(4) as *mut u32) = VERSION;
                *(view.add(8) as *mut u32) = u32::MAX;
                *(view.add(12) as *mut u32) = 1;
                Ok(Writer { view, frame_ev, n: 0 })
            }
        }

        fn write_bars(&mut self, w: usize, h: usize) {
            let slot = (self.n % SLOTS as u64) as usize;
            unsafe {
                let base = self.view.add(HEADER + slot * (SLOT_HEADER + SLOT_DATA));
                let seq = base as *mut u64;
                *seq += 1;
                *(base.add(8) as *mut u32) = w as u32;
                *(base.add(12) as *mut u32) = h as u32;
                let d = std::slice::from_raw_parts_mut(base.add(SLOT_HEADER), w * h * 3 / 2);
                // 8 vertical bars (Y, U, V), a moving white square
                let bars: [(u8, u8, u8); 8] = [(235, 128, 128), (210, 16, 146), (170, 166, 16), (145, 54, 34), (106, 202, 222), (81, 90, 240), (41, 240, 110), (16, 128, 128)];
                let sq = (self.n as usize * 8) % (w - 100);
                for y in 0..h {
                    for x in 0..w {
                        let b = bars[x * 8 / w];
                        d[y * w + x] = if x >= sq && x < sq + 100 && y >= 300 && y < 400 { 235 } else { b.0 };
                    }
                }
                for y in 0..h / 2 {
                    for x in 0..w / 2 {
                        let b = bars[2 * x * 8 / w];
                        d[w * h + y * w + 2 * x] = b.1;
                        d[w * h + y * w + 2 * x + 1] = b.2;
                    }
                }
                *seq += 1;
                *(self.view.add(8) as *mut u32) = slot as u32;
                self.n += 1;
                *(self.view.add(16) as *mut u64) = self.n;
                *(self.view.add(24) as *mut u64) = GetTickCount64();
                let _ = SetEvent(self.frame_ev);
            }
        }
    }

    fn save_bmp(path: &str, nv12: &[u8], w: usize, h: usize, pitch: usize) {
        let row = (w * 3 + 3) & !3;
        let mut f = Vec::with_capacity(54 + row * h);
        let size = (54 + row * h) as u32;
        f.extend_from_slice(b"BM");
        f.extend_from_slice(&size.to_le_bytes());
        f.extend_from_slice(&[0, 0, 0, 0]);
        f.extend_from_slice(&54u32.to_le_bytes());
        f.extend_from_slice(&40u32.to_le_bytes());
        f.extend_from_slice(&(w as i32).to_le_bytes());
        f.extend_from_slice(&(h as i32).to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&24u16.to_le_bytes());
        f.extend_from_slice(&[0u8; 24]);
        let uv0 = pitch * h;
        for y in (0..h).rev() {
            let mut r = Vec::with_capacity(row);
            for x in 0..w {
                let yy = nv12[y * pitch + x] as f32 - 16.0;
                let u = nv12[uv0 + (y / 2) * pitch + (x & !1)] as f32 - 128.0;
                let v = nv12[uv0 + (y / 2) * pitch + (x & !1) + 1] as f32 - 128.0;
                let c = |f: f32| f.clamp(0.0, 255.0) as u8;
                r.push(c(1.164 * yy + 2.018 * u));
                r.push(c(1.164 * yy - 0.391 * u - 0.813 * v));
                r.push(c(1.164 * yy + 1.596 * v));
            }
            r.resize(row, 0);
            f.extend_from_slice(&r);
        }
        let _ = std::fs::write(path, f);
    }

    fn grab(reader: &IMFSourceReader, path: &str, frames: usize) -> Result<()> {
        let t0 = Instant::now();
        let mut got = 0;
        let mut last = None;
        while got < frames && t0.elapsed() < Duration::from_secs(20) {
            let mut flags = 0u32;
            let mut sample = None;
            unsafe { reader.ReadSample(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0, None, Some(&mut flags), None, Some(&mut sample))? };
            if let Some(s) = sample {
                got += 1;
                last = Some(s);
            }
        }
        let el = t0.elapsed().as_secs_f32();
        println!("samples {got} in {el:.1}s ({:.1} fps)", got as f32 / el);
        let s = last.ok_or(E_FAIL)?;
        let t = unsafe { reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)? };
        let fs = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE)? };
        let (w, h) = ((fs >> 32) as usize, fs as u32 as usize);
        let b = unsafe { s.ConvertToContiguousBuffer()? };
        let mut p = std::ptr::null_mut();
        let mut len = 0u32;
        unsafe { b.Lock(&mut p, None, Some(&mut len))? };
        let data = unsafe { std::slice::from_raw_parts(p, len as usize) }.to_vec();
        unsafe { b.Unlock()? };
        let pitch = if len as usize >= w * h * 3 / 2 { len as usize * 2 / 3 / h } else { w };
        println!("frame {w}x{h} len {len} pitch {pitch} -> {path}");
        save_bmp(path, &data, w, h, pitch.max(w));
        Ok(())
    }

    pub fn run(mode: &str, prefix: &str, pattern: bool) -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        }
        let clsid = format!("{{{:?}}}", ven4docking_vcam::CLSID_VCAM);
        println!("clsid {clsid}");
        let create = mode == "grab";
        let cam = if !create { None } else { Some(unsafe {
            MFCreateVirtualCamera(MFVirtualCameraType_SoftwareCameraSource, MFVirtualCameraLifetime_Session, MFVirtualCameraAccess_CurrentUser, &HSTRING::from("Ven4Docking"), &HSTRING::from(clsid.as_str()), None)?
        }) };
        if let Some(cam) = &cam {
            println!("virtual camera created");
            unsafe { cam.Start(None)? };
            println!("virtual camera started");
            std::thread::sleep(Duration::from_secs(2));
        }

        let mut attrs = None;
        unsafe { MFCreateAttributes(&mut attrs, 1)? };
        let attrs = attrs.ok_or(E_FAIL)?;
        unsafe { attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)? };
        let mut pp: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut n = 0u32;
        unsafe { MFEnumDeviceSources(&attrs, &mut pp, &mut n)? };
        let mut ours = None;
        for i in 0..n as usize {
            if let Some(a) = unsafe { (*pp.add(i)).take() } {
                let mut s = PWSTR::null();
                let mut l = 0u32;
                let name = unsafe { a.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut s, &mut l) }.map(|_| unsafe { s.to_string().unwrap_or_default() }).unwrap_or_default();
                println!("device {i}: {name}");
                if name.starts_with("Ven4Docking") {
                    ours = Some(a);
                }
            }
        }
        unsafe { CoTaskMemFree(Some(pp as _)) };
        if mode == "list" {
            println!("ours: {}", ours.is_some());
            return Ok(());
        }
        let act = ours.ok_or(E_FAIL)?;
        let src: IMFMediaSource = unsafe { act.ActivateObject()? };
        let reader = unsafe { MFCreateSourceReaderFromMediaSource(&src, None)? };
        for i in 0..4 {
            match unsafe { reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, i) } {
                Ok(t) => {
                    let fs = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0) };
                    let sub = unsafe { t.GetGUID(&MF_MT_SUBTYPE).unwrap_or_default() };
                    println!("native type {i}: {}x{} {sub:?}", fs >> 32, fs as u32);
                }
                Err(_) => break,
            }
        }
        let name = if create { "off" } else { "agent" };
        grab(&reader, &format!("{prefix}-{name}.bmp"), if create { 30 } else { 90 })?;
        if pattern {
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let s2 = stop.clone();
            let th = std::thread::spawn(move || {
                let mut w = match Writer::new() {
                    Ok(w) => w,
                    Err(e) => {
                        println!("writer: {e:?}");
                        return;
                    }
                };
                while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                    w.write_bars(1280, 720);
                    std::thread::sleep(Duration::from_millis(33));
                }
            });
            std::thread::sleep(Duration::from_millis(2500));
            grab(&reader, &format!("{prefix}-on.bmp"), 60)?;
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = th.join();
        }
        drop(reader);
        unsafe {
            let _ = src.Shutdown();
            if let Some(cam) = &cam {
                let _ = cam.Remove();
                let _ = cam.Shutdown();
            }
        }
        println!("done");
        Ok(())
    }
}

#[cfg(not(windows))]
fn main() {}
