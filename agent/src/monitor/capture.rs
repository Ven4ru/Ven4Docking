//! Windows.Graphics.Capture of the monitor screen (spec 1.4 §5). DXGI Desktop Duplication hangs on the test PC with
//! the virtual display, WGC works (probe of 08.12).
//!
//! Windows delivers a frame only when something on the screen changed (the cursor included), so a still screen costs
//! nothing. The frame pool is free-threaded: `FrameArrived` only wakes the session thread, which takes the newest
//! frame and drops older ones. COM (MTA) is initialised by the caller.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::core::{factory, Interface, Result, IInspectable};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

type Signal = Arc<(Mutex<bool>, Condvar)>;

pub struct Capture {
    _item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    token: i64,
    signal: Signal,
    pub size: (u32, u32),
}

/// A captured picture: the BGRA texture (valid until the next `latest`) and the capture time (QPC, 100 ns).
pub struct Shot {
    pub texture: ID3D11Texture2D,
    pub time_100ns: i64,
    pub size: (u32, u32),
    _frame: windows::Graphics::Capture::Direct3D11CaptureFrame,
}

impl Capture {
    pub fn new(device: &ID3D11Device, monitor: HMONITOR) -> Result<Capture> {
        let dxgi: IDXGIDevice = device.cast()?;
        let d3d: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor)? };
        let sz = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, sz)?;
        let signal: Signal = Arc::new((Mutex::new(false), Condvar::new()));
        let s2 = signal.clone();
        let token = pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
            let (m, c) = &*s2;
            *m.lock().unwrap() = true;
            c.notify_one();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(true);
        // no yellow frame around the phone's picture (Windows 11; older builds ignore it)
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Capture { _item: item, pool, session, token, signal, size: (sz.Width as u32, sz.Height as u32) })
    }

    /// Waits up to `t` for a new frame; `true` — one arrived.
    pub fn wait(&self, t: Duration) -> bool {
        let (m, c) = &*self.signal;
        let g = m.lock().unwrap();
        let (mut g, _) = c.wait_timeout_while(g, t, |ready| !*ready).unwrap();
        std::mem::replace(&mut *g, false)
    }

    /// The newest frame in the pool (older ones are dropped).
    pub fn latest(&self) -> Result<Option<Shot>> {
        let mut last = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            last = Some(f);
        }
        let Some(f) = last else { return Ok(None) };
        let access: IDirect3DDxgiInterfaceAccess = f.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let cs = f.ContentSize()?;
        let time_100ns = f.SystemRelativeTime()?.Duration;
        Ok(Some(Shot { texture, time_100ns, size: (cs.Width as u32, cs.Height as u32), _frame: f }))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Now on the clock of `SystemRelativeTime` (QPC, 100 ns).
pub fn now_100ns() -> i64 {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let mut c = 0i64;
    let mut f = 0i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    if f == 0 {
        return 0;
    }
    ((c as i128) * 10_000_000 / f as i128) as i64
}
