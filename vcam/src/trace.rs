//! Optional diagnostic log (cargo feature `trace`): `%TEMP%\v4d-vcam.log` of the hosting process.
//! Release packages are built without it.

#[cfg(feature = "trace")]
pub fn log(msg: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("v4d-vcam.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let t = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let _ = writeln!(f, "{t} [{}] {msg}", std::process::id());
    }
}

#[cfg(not(feature = "trace"))]
#[inline(always)]
pub fn log(_msg: &str) {}
