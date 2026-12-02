//! Windows 11 path: a worker thread that owns the H.264 decoder, the shared memory and the virtual camera
//! «Ven4Docking» (MFCreateVirtualCamera, session lifetime, current user). Everything lives only while the camera
//! is on: dropping `VcamSink` stops the thread, which removes the camera and frees the rest.

use super::{Ctl, Stats, VCAM_CLSID};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

pub struct Job {
    pub key: bool,
    pub time_us: u64,
    pub data: Vec<u8>,
}

pub struct VcamSink {
    tx: Option<SyncSender<Job>>,
    th: Option<std::thread::JoinHandle<()>>,
    stats: Arc<Stats>,
    ctl: UnboundedSender<Ctl>,
}

impl VcamSink {
    /// Starts the worker; returns when the virtual camera exists (or why it could not be made).
    pub fn start(stats: Arc<Stats>, rotation: i32, ctl: UnboundedSender<Ctl>) -> Result<VcamSink, String> {
        let (tx, rx) = sync_channel::<Job>(8);
        let (ready_tx, ready_rx) = sync_channel::<Result<(), String>>(1);
        let st2 = stats.clone();
        let ctl2 = ctl.clone();
        let th = std::thread::Builder::new()
            .name("camera".into())
            .spawn(move || worker(rx, ready_tx, st2, rotation, ctl2))
            .map_err(|e| e.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(())) => Ok(VcamSink { tx: Some(tx), th: Some(th), stats, ctl }),
            Ok(Err(e)) => {
                let _ = th.join();
                Err(e)
            }
            Err(_) => Err("virtual camera: no answer".into()),
        }
    }

    /// Queues a frame; on overflow drops it and asks the phone for a key frame.
    pub fn push(&self, job: Job) {
        let Some(tx) = &self.tx else { return };
        match tx.try_send(job) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.stats.dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if !self.stats.need_key.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    let _ = self.ctl.send(Ctl::Key);
                }
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }
}

impl Drop for VcamSink {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(t) = self.th.take() {
            let _ = t.join();
        }
    }
}

#[cfg(windows)]
fn create_camera() -> Result<windows::Win32::Media::MediaFoundation::IMFVirtualCamera, String> {
    let cam = super::mf::create_virtual_camera("Ven4Docking", &format!("{{{VCAM_CLSID}}}")).map_err(|e| format!("virtual camera: {e}"))?;
    unsafe {
        cam.Start(None).map_err(|e| format!("virtual camera start: {e}"))?;
        Ok(cam)
    }
}

#[cfg(windows)]
fn worker(rx: Receiver<Job>, ready: SyncSender<Result<(), String>>, stats: Arc<Stats>, rotation: i32, ctl: UnboundedSender<Ctl>) {
    use std::sync::atomic::Ordering;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if let Err(e) = super::mf::startup() {
        let _ = ready.send(Err(format!("Media Foundation: {e}")));
        unsafe { CoUninitialize() };
        return;
    }
    let run = || -> Result<(), String> {
        let mut shm = super::shm::Writer::new()?;
        let mut dec = super::decode::Decoder::new().map_err(|e| format!("H.264 decoder: {e}"))?;
        let cam = create_camera()?;
        let _ = ready.send(Ok(()));
        tracing::info!("camera: virtual camera on, decoder: {}", dec.adapter().unwrap_or("software"));
        stats.hw_decoder.store(dec.hardware(), Ordering::Relaxed);
        let mut rotated = Vec::new();
        let mut waiting_key = true;
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(job) => {
                    if stats.need_key.load(Ordering::Relaxed) || waiting_key {
                        if !job.key {
                            continue;
                        }
                        if !waiting_key {
                            dec.flush();
                        }
                        stats.need_key.store(false, Ordering::Relaxed);
                        waiting_key = false;
                    }
                    let mut sink = |pic: &[u8], w: usize, h: usize| {
                        if rotation == 0 {
                            shm.write(pic, w, h);
                        } else {
                            let (rw, rh) = super::shm::rotate_nv12(pic, w, h, rotation, &mut rotated);
                            shm.write(&rotated, rw, rh);
                        }
                        stats.decoded.fetch_add(1, Ordering::Relaxed);
                    };
                    if let Err(e) = dec.push(&job.data, (job.time_us * 10) as i64, &mut sink) {
                        tracing::warn!("camera: decode: {e}");
                        stats.hw_decoder.store(dec.hardware(), Ordering::Relaxed);
                        stats.need_key.store(true, Ordering::Relaxed);
                        let _ = ctl.send(Ctl::Key);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if shm.pulled() {
                stats.consumer_seen();
            }
        }
        unsafe {
            let _ = cam.Remove();
            let _ = cam.Shutdown();
        }
        tracing::info!("camera: virtual camera removed");
        Ok(())
    };
    if let Err(e) = run() {
        tracing::warn!("camera: {e}");
        let _ = ready.send(Err(e));
    }
    unsafe {
        super::mf::shutdown();
        CoUninitialize();
    }
}

#[cfg(not(windows))]
fn worker(_rx: Receiver<Job>, ready: SyncSender<Result<(), String>>, _stats: Arc<Stats>, _rotation: i32, _ctl: UnboundedSender<Ctl>) {
    let _ = ready.send(Err("Windows only".into()));
}
