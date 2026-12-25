//! Lightweight CPU / memory sample for the footer.

use parking_lot::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Default)]
pub struct SysSample {
    pub cpu_percent: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
}

struct Cache {
    at: Instant,
    sample: SysSample,
    sys: sysinfo::System,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
const TTL: Duration = Duration::from_millis(1200);

pub fn sample_sys() -> SysSample {
    let mut g = CACHE.lock();
    if let Some(cache) = g.as_mut()
        && cache.at.elapsed() < TTL
    {
        return cache.sample;
    }
    let sys = match g.as_mut() {
        Some(cache) => &mut cache.sys,
        None => {
            *g = Some(Cache {
                at: Instant::now(),
                sample: SysSample::default(),
                sys: sysinfo::System::new(),
            });
            &mut g.as_mut().unwrap().sys
        }
    };
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    let cpu = sys.global_cpu_usage();
    let total = sys.total_memory() as f32 / 1_073_741_824.0;
    let used = sys.used_memory() as f32 / 1_073_741_824.0;
    let sample = SysSample {
        cpu_percent: cpu,
        mem_used_gb: used,
        mem_total_gb: total,
    };
    if let Some(cache) = g.as_mut() {
        cache.at = Instant::now();
        cache.sample = sample;
    }
    sample
}
