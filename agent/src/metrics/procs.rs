//! Busiest process (sysinfo), for the net block's `topProcess`, and the programs that hold the most memory (block `ram`).
//! Refreshed every 5 s, only while a panel is active.

use crate::util::round1;
use serde_json::{json, Value};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

pub struct Procs {
    sys: System,
    ncpu: f64,
    primed: bool,
}

impl Procs {
    pub fn new(ncpu: usize) -> Procs {
        Procs { sys: System::new().expect("sysinfo"), ncpu: ncpu.max(1) as f64, primed: false }
    }

    pub fn sample(&mut self) -> Option<Value> {
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu());
        if !self.primed {
            self.primed = true;
            return None; // cpu usage needs two samples
        }
        let me = std::process::id();
        self.sys
            .processes()
            .iter()
            .filter(|(pid, p)| pid.as_u32() != 0 && pid.as_u32() != me && !is_idle(&p.name().to_string_lossy()))
            .max_by(|a, b| a.1.cpu_usage().total_cmp(&b.1.cpu_usage()))
            .map(|(_, p)| {
                let name = p.name().to_string_lossy();
                let name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
                json!({"name": name, "cpu": round1(p.cpu_usage() as f64 / self.ncpu)})
            })
    }
}

/// Three programs with the most memory: processes of one exe are counted together.
pub fn top_memory(list: impl Iterator<Item = (String, u64)>) -> Value {
    let mut by_name: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    for (name, bytes) in list {
        let n = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(&name).to_string();
        *by_name.entry(n).or_default() += bytes;
    }
    let mut v: Vec<(String, u64)> = by_name.into_iter().filter(|(n, b)| *b > 0 && n != "Memory Compression").collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter().take(3).map(|(n, b)| json!({"name": crate::status_d::clean(&n, 40), "bytes": b})).collect()
}

/// `ramTop` in /api/v1/state.
#[derive(Default)]
pub struct MemTop {
    sys: Option<System>,
}

impl MemTop {
    pub fn sample(&mut self) -> Value {
        if self.sys.is_none() {
            self.sys = System::new().ok();
        }
        let Some(sys) = self.sys.as_mut() else { return Value::Array(Vec::new()) };
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_memory());
        top_memory(sys.processes().values().map(|p| (p.name().to_string_lossy().into_owned(), p.memory())))
    }
}

fn is_idle(n: &str) -> bool {
    n == "System Idle Process" || n == "Idle"
}
