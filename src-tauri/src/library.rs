//! The recordings list: finds videos in the save folder and moves deleted
//! ones to the Recycle Bin (so a mistake can be undone).

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::recorder::ensure_com;

/// How many recent videos the list shows.
const MAX_ITEMS: usize = 40;

#[derive(Serialize)]
pub struct Recording {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    /// Seconds since the Unix epoch.
    pub modified: u64,
    pub duration_ms: Option<u64>,
}

/// Videos in `dir`, newest first.
pub fn list(dir: &str) -> Vec<Recording> {
    ensure_com();
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut items: Vec<(PathBuf, std::fs::Metadata)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_string_lossy().to_lowercase();
            if !name.ends_with(".mp4") || name.ends_with(".converting.mp4") {
                return None;
            }
            let m = e.metadata().ok()?;
            m.is_file().then_some((p, m))
        })
        .collect();
    items.sort_by_key(|(_, m)| std::cmp::Reverse(m.modified().ok()));
    items.truncate(MAX_ITEMS);
    items
        .into_iter()
        .map(|(p, m)| Recording {
            name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            size_bytes: m.len(),
            modified: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
            duration_ms: crate::mf_writer::duration_ms(&p),
            path: p.to_string_lossy().into_owned(),
        })
        .collect()
}

/// Moves videos to the Recycle Bin. Only `.mp4` files are accepted.
pub fn delete(paths: &[String]) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    let mut from: Vec<u16> = Vec::new();
    for p in paths {
        let path = Path::new(p);
        let is_mp4 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
        if !is_mp4 || !path.is_absolute() {
            return Err(format!("Not a recording: {p}"));
        }
        if !path.exists() {
            continue; // already gone
        }
        from.extend(p.encode_utf16());
        from.push(0);
    }
    if from.is_empty() {
        return Ok(());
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
        // Fall back to a normal delete (e.g. a drive without a Recycle Bin).
        for p in paths {
            if Path::new(p).exists() {
                std::fs::remove_file(p).map_err(|e| format!("Couldn't delete {p}: {e}"))?;
            }
        }
    }
    log::info!("deleted {} file(s)", paths.len());
    Ok(())
}
