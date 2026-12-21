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

#[cfg(target_os = "macos")]
fn ram_gb() -> f64 {
    sysctl_u64("hw.memsize").map(|b| b as f64 / GB).unwrap_or(0.0)
}

/// A number from macOS's sysctl, e.g. `hw.memsize`.
#[cfg(target_os = "macos")]
fn sysctl_u64(name: &str) -> Option<u64> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut value: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: `value` and `len` describe a writable u64, the size sysctl is told.
    let ok = unsafe { sysctlbyname(name.as_ptr(), (&mut value as *mut u64).cast(), &mut len, std::ptr::null_mut(), 0) };
    (ok == 0).then_some(value)
}

/// A text from macOS's sysctl, e.g. `machdep.cpu.brand_string`.
#[cfg(target_os = "macos")]
fn sysctl_text(name: &str) -> Option<String> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut buf = vec![0u8; 256];
    let mut len = buf.len();
    // SAFETY: `buf` is writable for `len` bytes, the size sysctl is told.
    let ok = unsafe { sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
    if ok != 0 {
        return None;
    }
    buf.truncate(len);
    let text = String::from_utf8_lossy(&buf).trim_matches(char::from(0)).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn sysctlbyname(
        name: *const std::ffi::c_char,
        oldp: *mut std::ffi::c_void,
        oldlenp: *mut usize,
        newp: *mut std::ffi::c_void,
        newlen: usize,
    ) -> std::ffi::c_int;
}

#[cfg(all(unix, not(target_os = "macos")))]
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
    #[cfg(target_os = "macos")]
    if let Some(name) = sysctl_text("machdep.cpu.brand_string") {
        return name;
    }
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        #[cfg(target_arch = "x86")]
        use std::arch::x86::__cpuid;
        #[cfg(target_arch = "x86_64")]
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
    // Linux on ARM: the processor's name, when the system gives one.
    #[cfg(all(target_os = "linux", not(any(target_arch = "x86_64", target_arch = "x86"))))]
    if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
        let named = |key: &str| {
            info.lines()
                .find(|l| l.split(':').next().is_some_and(|k| k.trim() == key))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        if let Some(name) = named("model name").or_else(|| named("Hardware")) {
            return name;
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
