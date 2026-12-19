//! Rekko Editor, the editing add-on: finding it and opening a recording in it.
//!
//! Rekko Screen Recorder hands over the user's settings (in a file the editor
//! reads once and deletes) and the Studio projects kept in the app before the
//! editor existed, as `.rekko/<video>.project.json` files next to each
//! recording, which is where the editor keeps them.

use serde::Deserialize;
use std::path::{Path, PathBuf};


/// A Studio project kept in the app's storage, for the recording at `path`.
#[derive(Deserialize)]
pub struct Handed {
    pub path: String,
    pub project: serde_json::Value,
}

/// Where the editor's project for `video` is kept (as in Rekko Editor).
pub fn project_path(video: &Path) -> PathBuf {
    let name = video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    video.with_file_name(".rekko").join(format!("{name}.project.json"))
}

/// Writes each project next to its recording, unless the editor already has one
/// there (the editor's own is newer). Returns how many were written.
pub fn hand_projects(projects: &[Handed]) -> usize {
    let mut n = 0;
    for p in projects {
        // The app kept them under the lowercased path: find the file's real name.
        let Some(video) = real_path(Path::new(&p.path)) else { continue };
        if !p.project.is_object() {
            continue;
        }
        let file = project_path(&video);
        if file.exists() {
            continue;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(&p.project) {
            if std::fs::write(&file, text).is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// `path` with its file name as it is on disk (names compared without case).
fn real_path(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let want = path.file_name()?.to_string_lossy().to_lowercase();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == want && e.path().is_file())
        .map(|e| e.path())
}

/// The places Rekko Editor may be: the path the user picked, the installer's
/// folder, and a portable copy next to this app.
pub fn candidates(picked: Option<&str>, local_app_data: Option<&Path>, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = picked.map(str::trim).filter(|p| !p.is_empty()) {
        out.push(PathBuf::from(p));
    }
    if let Some(d) = local_app_data {
        out.push(d.join("Rekko Editor").join("rekko-editor.exe"));
        out.push(d.join("Programs").join("Rekko Editor").join("rekko-editor.exe"));
    }
    if let Some(d) = exe_dir {
        out.push(d.join("Rekko Editor.exe"));
        out.push(d.join("rekko-editor.exe"));
        if let Some(up) = d.parent() {
            out.push(up.join("Rekko Editor").join("Rekko Editor.exe"));
            out.push(up.join("Rekko Editor").join("rekko-editor.exe"));
        }
    }
    out
}

/// The editor on this PC, if it is anywhere it may be.
pub fn find(picked: Option<&str>) -> Option<PathBuf> {
    let lad = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    candidates(picked, lad.as_deref(), exe_dir.as_deref()).into_iter().find(|p| p.is_file())
}

/// Starts the editor on `video` (or on its own), handing over `settings`.
pub fn open(exe: &Path, video: Option<&str>, settings: &serde_json::Value) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    if let Some(v) = video.filter(|v| Path::new(v).is_file()) {
        cmd.arg("--open").arg(v);
    }
    let file = std::env::temp_dir().join(format!("rekko-settings-{}.json", std::process::id()));
    if settings.is_object() && std::fs::write(&file, settings.to_string()).is_ok() {
        cmd.arg("--settings").arg(&file);
    }
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("Rekko Editor didn't start: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_where_the_installer_and_portable_copies_go() {
        let c = candidates(Some(" "), Some(Path::new("/l")), Some(Path::new("/apps/Rekko")));
        assert_eq!(c[0], Path::new("/l/Rekko Editor/rekko-editor.exe"));
        assert!(c.contains(&PathBuf::from("/apps/Rekko Editor/Rekko Editor.exe")));
        let c = candidates(Some("/x/e.exe"), None, None);
        assert_eq!(c, vec![PathBuf::from("/x/e.exe")]);
    }

    #[test]
    fn hands_projects_without_replacing_the_editors_own() {
        let dir = std::env::temp_dir().join(format!("rekko-hand-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("A.mp4");
        let b = dir.join("b.mp4");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();
        std::fs::create_dir_all(dir.join(".rekko")).unwrap();
        std::fs::write(project_path(&b), "{\"mine\":1}").unwrap();
        let handed = vec![
            Handed { path: a.to_string_lossy().to_lowercase(), project: serde_json::json!({"trim":[0,1]}) },
            Handed { path: b.to_string_lossy().into(), project: serde_json::json!({"trim":[0,2]}) },
            Handed { path: dir.join("gone.mp4").to_string_lossy().into(), project: serde_json::json!({}) },
        ];
        assert_eq!(hand_projects(&handed), 1);
        assert_eq!(std::fs::read_to_string(project_path(&a)).unwrap(), "{\"trim\":[0,1]}");
        assert_eq!(std::fs::read_to_string(project_path(&b)).unwrap(), "{\"mine\":1}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
