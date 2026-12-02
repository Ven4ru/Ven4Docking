//! Measuring tool: decodes a recorded H.264 Annex-B file like the virtual camera does — in real time, looped.
//!   decode_bench <file.h264> [seconds] [auto|hw|sw] [fps]
//! Prints the decoder used, decoded frames and the process CPU time as a share of one core.

#[cfg(windows)]
fn main() {
    use std::time::{Duration, Instant};
    use ven4docking_agent::camera::{decode::Decoder, mf, proto::split_access_units};
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    fn cpu_100ns() -> u64 {
        let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u).unwrap() };
        let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        f(k) + f(u)
    }
    /// peak working set and private memory, MB
    fn memory_mb() -> (f64, f64) {
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32).unwrap() };
        (c.PeakWorkingSetSize as f64 / 1048576.0, c.PagefileUsage as f64 / 1048576.0)
    }

    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        eprintln!("usage: decode_bench <file.h264> [seconds] [auto|hw|sw] [fps]");
        std::process::exit(2);
    }
    let aus = split_access_units(&std::fs::read(&a[1]).expect("h264 file"));
    let secs: u64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    let mode = a.get(3).map(String::as_str).unwrap_or("auto");
    let fps: u64 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(30);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        mf::startup().expect("Media Foundation");
    }
    let mut dec = match mode {
        "hw" => Decoder::with(true),
        "sw" => Decoder::with(false),
        _ => Decoder::new(),
    }
    .expect("decoder");
    let hw = dec.hardware();
    let created = memory_mb().1;
    let (mut decoded, mut size, mut errors, mut luma) = (0u64, (0, 0), 0u32, 0u64);
    let period = Duration::from_micros(1_000_000 / fps);
    let start = Instant::now();
    let cpu0 = cpu_100ns();
    let mut n = 0u64;
    // pictures still inside the decoder after a push (the most seen once it has started)
    let mut lag = 0u64;
    while start.elapsed() < Duration::from_secs(secs) {
        let au = &aus[(n as usize) % aus.len()].1;
        if dec
            .push(au, (n * 10_000_000 / fps) as i64, &mut |p: &[u8], w, h| {
                if decoded == 0 {
                    luma = p[..w * h].iter().map(|&y| y as u64).sum::<u64>() / (w * h) as u64;
                }
                decoded += 1;
                size = (w, h);
            })
            .is_err()
        {
            errors += 1;
        }
        n += 1;
        if decoded > 0 {
            lag = lag.max(n - decoded);
        }
        if let Some(wait) = (period * n as u32).checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    let wall = start.elapsed().as_secs_f64();
    let cpu = (cpu_100ns() - cpu0) as f64 / 1e7;
    println!(
        "{{\"decoder\":\"{}\",\"adapter\":\"{}\",\"hwAfter\":{},\"size\":\"{}x{}\",\"meanLuma\":{luma},\"sent\":{n},\"decoded\":{decoded},\"errors\":{errors},\"lagFrames\":{lag},\"seconds\":{wall:.1},\"cpuCorePercent\":{:.2},\"peakMB\":{:.1},\"privateMB\":{:.1},\"privateAfterCreateMB\":{created:.1}}}",
        if hw { "hardware" } else { "software" },
        dec.adapter().unwrap_or(""),
        dec.hardware(),
        size.0,
        size.1,
        cpu / wall * 100.0,
        memory_mb().0,
        memory_mb().1
    );
    mf::shutdown();
}

#[cfg(not(windows))]
fn main() {}
