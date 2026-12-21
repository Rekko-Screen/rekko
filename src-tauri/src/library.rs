//! The recordings list: finds videos, audio recordings and screenshots in
//! the save folders and moves deleted ones to the Recycle Bin (so a mistake
//! can be undone).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::recorder::ensure_com;

/// How many recent items the list shows.
const MAX_ITEMS: usize = 60;

#[derive(Serialize)]
pub struct Recording {
    pub path: String,
    pub name: String,
    /// "video", "audio" or "screenshot".
    pub kind: &'static str,
    pub size_bytes: u64,
    /// Seconds since the Unix epoch.
    pub modified: u64,
    pub duration_ms: Option<u64>,
    /// Made from another recording by Studio (a YouTube video, a Short…).
    pub made: bool,
}

/// "video", "audio" or "screenshot" for a file Rekko makes.
pub fn kind_of(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name.contains(".converting.") || name.contains(".editing.") {
        return None; // a recording that is still being saved or edited
    }
    crate::formats::kind_of_ext(&path.extension()?.to_string_lossy())
}

/// Recordings and screenshots in `dirs`, newest first.
pub fn list(dirs: &[String]) -> Vec<Recording> {
    ensure_com();
    let mut seen = HashSet::new();
    let mut items: Vec<(PathBuf, &'static str, std::fs::Metadata)> = Vec::new();
    for dir in dirs {
        let key = dir.trim_end_matches(['\\', '/']).to_lowercase();
        if key.is_empty() || !seen.insert(key) {
            continue; // the same folder for several kinds
        }
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        items.extend(entries.flatten().filter_map(|e| {
            let p = e.path();
            let kind = kind_of(&p)?;
            let m = e.metadata().ok()?;
            m.is_file().then_some((p, kind, m))
        }));
    }
    items.sort_by_key(|(_, _, m)| std::cmp::Reverse(m.modified().ok()));
    items.truncate(MAX_ITEMS);
    items
        .into_iter()
        .map(|(p, kind, m)| Recording {
            name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            kind,
            size_bytes: m.len(),
            modified: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
            duration_ms: if kind == "screenshot" { None } else { crate::mf_writer::duration_ms(&p) },
            made: p.file_name().is_some_and(|n| crate::studio::is_made_file(&n.to_string_lossy())),
            path: p.to_string_lossy().into_owned(),
        })
        .collect()
}

/// Moves recordings and screenshots to the Recycle Bin. Only files Rekko
/// makes (`.mp4`, `.m4a`, `.png`) are accepted.
pub fn delete(paths: &[String]) -> Result<(), String> {
    for p in paths {
        let path = Path::new(p);
        // Only file types Rekko makes may be deleted here.
        let ours = path.extension().is_some_and(|e| crate::formats::kind_of_ext(&e.to_string_lossy()).is_some());
        if !ours || !path.is_absolute() {
            return Err(format!("Not a recording: {p}"));
        }
    }
    let there: Vec<&String> = paths.iter().filter(|p| Path::new(p.as_str()).exists()).collect();
    if !there.is_empty() && to_bin(&there).is_err() {
        // Fall back to a normal delete (e.g. a drive without a trash).
        for p in &there {
            if Path::new(p.as_str()).exists() {
                std::fs::remove_file(p).map_err(|e| format!("Couldn't delete {p}: {e}"))?;
            }
        }
    }
    for p in paths {
        crate::studio::forget(Path::new(p));
    }
    log::info!("deleted {} file(s)", paths.len());
    Ok(())
}

/// Moves files to the trash (the Trash on macOS, the desktop's trash on Linux).
#[cfg(not(windows))]
fn to_bin(paths: &[&String]) -> Result<(), String> {
    trash::delete_all(paths.iter().map(|p| p.as_str())).map_err(|e| e.to_string())
}

/// Moves files to the Recycle Bin.
#[cfg(windows)]
fn to_bin(paths: &[&String]) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    let mut from: Vec<u16> = Vec::new();
    for p in paths {
        from.extend(p.encode_utf16());
        from.push(0);
    }
    from.push(0); // list ends with a double NUL
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(format!("the Recycle Bin refused ({rc})"));
    }
    Ok(())
}
