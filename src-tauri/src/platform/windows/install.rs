//! How this copy of Rekko was installed on Windows, for updates: the MSI
//! leaves no uninstaller next to the program (the NSIS installer does), so
//! Windows Installer's own record of Rekko says where the MSI put it.

use std::path::Path;

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_SAM_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

/// True when Windows Installer lists Rekko as installed in `dir` by an MSI.
pub fn msi_installed_in(dir: &Path) -> bool {
    let want = normalise(&dir.to_string_lossy());
    let places = [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, REG_SAM_FLAGS(0)),
    ];
    places.into_iter().any(|(root, view)| entries(root, view).iter().any(|e| {
        e.windows_installer && e.name.starts_with("Rekko") && normalise(&e.location) == want
    }))
}

struct Entry {
    name: String,
    location: String,
    windows_installer: bool,
}

/// Every program listed under one Uninstall key.
fn entries(root: HKEY, view: REG_SAM_FLAGS) -> Vec<Entry> {
    let mut key = HKEY::default();
    // SAFETY: plain registry reads; the key is closed below.
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(UNINSTALL), None, KEY_READ | view, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: `name` holds `len` characters.
        let r = unsafe { RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) };
        if r != ERROR_SUCCESS {
            break;
        }
        let sub = HSTRING::from_wide(&name[..len as usize]);
        out.push(Entry {
            name: text(key, &sub, "DisplayName").unwrap_or_default(),
            location: text(key, &sub, "InstallLocation").unwrap_or_default(),
            windows_installer: number(key, &sub, "WindowsInstaller") == Some(1),
        });
    }
    // SAFETY: opened above.
    unsafe {
        let _ = RegCloseKey(key);
    }
    out
}

fn text(key: HKEY, sub: &HSTRING, value: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` holds `bytes` bytes.
    let r = unsafe {
        RegGetValueW(key, PCWSTR(sub.as_ptr()), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut bytes))
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let chars = (bytes as usize / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..chars]).trim_end_matches('\0').to_string())
}

fn number(key: HKEY, sub: &HSTRING, value: &str) -> Option<u32> {
    let mut n = 0u32;
    let mut bytes = 4u32;
    // SAFETY: `n` holds `bytes` bytes.
    let r = unsafe {
        RegGetValueW(key, PCWSTR(sub.as_ptr()), &HSTRING::from(value), RRF_RT_REG_DWORD, None, Some((&mut n as *mut u32).cast()), Some(&mut bytes))
    };
    (r == ERROR_SUCCESS).then_some(n)
}

/// A folder as Windows compares them: no trailing backslash, any case.
fn normalise(dir: &str) -> String {
    dir.trim().trim_end_matches(['\\', '/']).to_lowercase()
}

#[cfg(test)]
mod tests {
    #[test]
    fn folders_compare_like_windows() {
        assert_eq!(super::normalise(r"C:\Program Files\Rekko\"), super::normalise(r"c:\program files\REKKO"));
    }

    #[test]
    fn reads_the_list_without_failing() {
        let _ = super::msi_installed_in(std::path::Path::new(r"C:\Nowhere"));
    }
}
