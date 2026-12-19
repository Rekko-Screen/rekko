//! What this PC has: memory, video memory and processor, so the app can say
//! when the camera may not run smoothly.

use serde::Serialize;

#[derive(Serialize, Default, Clone, Debug)]
pub struct PcSpecs {
    /// Installed memory, in GB (0 when unknown).
    pub ram_gb: f64,
    /// The largest dedicated video memory of the graphics cards, in GB (0 when unknown).
    pub vram_gb: f64,
    /// The processor's name, e.g. "AMD Athlon Silver 3050U with Radeon Graphics".
    pub cpu: String,
    /// Logical processors.
    pub threads: usize,
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

pub fn specs() -> PcSpecs {
    PcSpecs { ram_gb: ram_gb(), vram_gb: vram_gb(), cpu: cpu_name(), threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0) }
}

#[cfg(windows)]
fn ram_gb() -> f64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    match unsafe { GlobalMemoryStatusEx(&mut m) } {
        Ok(()) => m.ullTotalPhys as f64 / GB,
        Err(_) => 0.0,
    }
}

#[cfg(not(windows))]
fn ram_gb() -> f64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| t.lines().find(|l| l.starts_with("MemTotal:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|k| k.parse::<f64>().ok()))
        .map(|kb| kb * 1024.0 / GB)
        .unwrap_or(0.0)
}

#[cfg(windows)]
fn vram_gb() -> f64 {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return 0.0;
    };
    let mut best = 0usize;
    for i in 0.. {
        let Ok(a) = (unsafe { factory.EnumAdapters1(i) }) else { break };
        if let Ok(d) = unsafe { a.GetDesc1() } {
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                best = best.max(d.DedicatedVideoMemory);
            }
        }
    }
    best as f64 / GB
}

#[cfg(not(windows))]
fn vram_gb() -> f64 {
    0.0
}

#[allow(unused_unsafe)]
fn cpu_name() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        // cpuid is always there on x86_64 (safe to call in newer Rust).
        let max = unsafe { __cpuid(0x8000_0000) }.eax;
        if max >= 0x8000_0004 {
            let mut b = Vec::with_capacity(48);
            for leaf in 0x8000_0002u32..=0x8000_0004 {
                let r = unsafe { __cpuid(leaf) };
                for v in [r.eax, r.ebx, r.ecx, r.edx] {
                    b.extend_from_slice(&v.to_le_bytes());
                }
            }
            return String::from_utf8_lossy(&b).trim_matches(char::from(0)).split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_something() {
        let s = super::specs();
        assert!(s.ram_gb > 0.0);
        assert!(s.threads > 0);
    }
}
