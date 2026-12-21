//! Update check: asks GitHub for Rekko's newest release, so the app can offer
//! to download it. Only Rekko's own release pages are ever handed back.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

const LATEST: &str = "https://api.github.com/repos/toscani-tenekeu/rekko/releases/latest";
/// Every release (Settings → Updates → Other versions).
const ALL: &str = "https://api.github.com/repos/toscani-tenekeu/rekko/releases?per_page=100";
/// The first version with a real installer and updates inside Rekko: an
/// older one couldn't bring the person back to the newest.
const OLDEST_OFFERED: (u32, u32, u32) = (0, 10, 0);
const RELEASES: &str = "https://github.com/toscani-tenekeu/rekko/releases/";
/// Downloads are only ever taken from Rekko's own release files.
const DOWNLOADS: &str = "https://github.com/toscani-tenekeu/rekko/releases/download/";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Latest {
    /// The release tag, like "v0.7.0".
    pub tag: String,
    /// The download (the .exe) or, without one, the release page.
    pub url: String,
    /// The installer (`..._Setup.exe`, or the plain .exe of older releases).
    pub setup: Option<String>,
    /// The portable zip.
    pub portable: Option<String>,
    /// This copy of Rekko was put there by the installer (it has an uninstaller
    /// next to it), so an update runs the new installer; otherwise the exe is
    /// swapped for the one in the portable zip.
    pub installed: bool,
    /// When it was published (like "2026-12-21T10:12:00Z").
    #[serde(default)]
    pub date: Option<String>,
}

/// Picks the release's downloads from GitHub's answer.
pub fn parse(body: &str) -> Result<Latest, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default().to_string();
    let assets: Vec<&str> = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["browser_download_url"].as_str())
        .filter(|u| u.starts_with(DOWNLOADS))
        .collect();
    let exe = assets.iter().find(|u| u.ends_with(".exe") && !u.contains("portable")).copied();
    let zip = assets.iter().find(|u| u.ends_with("_portable.zip")).copied();
    let page = v["html_url"].as_str();
    let url = [exe, page]
        .into_iter()
        .flatten()
        .find(|u| u.starts_with(RELEASES))
        .ok_or("GitHub gave no download for the newest release.")?
        .to_string();
    if tag.is_empty() {
        return Err("GitHub gave no version for the newest release.".into());
    }
    Ok(Latest {
        tag,
        url,
        setup: exe.map(str::to_string),
        portable: zip.map(str::to_string),
        installed: installed(),
        date: v["published_at"].as_str().map(str::to_string),
    })
}

fn version_of(tag: &str) -> Option<(u32, u32, u32)> {
    let mut n = tag.strip_prefix('v')?.split(['.', '-']).map(|p| p.parse::<u32>().ok());
    Some((n.next()??, n.next()??, n.next()??))
}

/// Every published version Rekko can go back to, newest first: real
/// releases (no drafts or previews) with an installer and a portable zip.
pub fn parse_list(body: &str) -> Result<Vec<Latest>, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let all = v.as_array().ok_or("GitHub gave no list of versions.")?;
    let mut out: Vec<Latest> = all
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false) && !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| parse(&r.to_string()).ok())
        .filter(|l| version_of(&l.tag).is_some_and(|v| v >= OLDEST_OFFERED))
        .filter(|l| l.setup.as_deref().is_some_and(|s| s.ends_with("_Setup.exe")) && l.portable.is_some())
        .collect();
    out.sort_by(|a, b| version_of(&b.tag).cmp(&version_of(&a.tag)));
    Ok(out)
}

/// The versions Rekko can be changed to (Settings → Updates).
#[tauri::command]
pub async fn list_releases() -> Result<Vec<Latest>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let body = ureq::get(ALL)
            .set("Accept", "application/vnd.github+json")
            .set("User-Agent", "Rekko")
            .timeout(std::time::Duration::from_secs(15))
            .call()
            .map_err(|e| format!("Couldn't reach GitHub: {e}"))?
            .into_string()
            .map_err(|e| e.to_string())?;
        parse_list(&body)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// True when this copy of Rekko came from the installer.
fn installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("uninstall.exe").is_file()))
        .unwrap_or(false)
}

#[tauri::command]
pub async fn check_update() -> Result<Latest, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let body = ureq::get(LATEST)
            .set("Accept", "application/vnd.github+json")
            .set("User-Agent", "Rekko")
            .timeout(std::time::Duration::from_secs(10))
            .call()
            .map_err(|e| format!("Couldn't reach GitHub: {e}"))?
            .into_string()
            .map_err(|e| e.to_string())?;
        parse(&body)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A downloaded update, waiting until nothing is in progress.
struct Ready {
    tag: String,
    file: PathBuf,
    installed: bool,
}

static READY: parking_lot::Mutex<Option<Ready>> = parking_lot::Mutex::new(None);
/// Set once an update starts installing: no new recording from then on.
pub static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Downloads the newest version without installing it, so it can be done
/// during a recording. Progress: the "update-progress" event (percent).
#[tauri::command]
pub async fn download_update(app: AppHandle, latest: Latest) -> Result<(), String> {
    if READY.lock().as_ref().is_some_and(|r| r.tag == latest.tag && r.file.is_file()) {
        return Ok(());
    }
    let progress = app.clone();
    let ready = tauri::async_runtime::spawn_blocking(move || {
        let on_progress = |pct: u32| {
            let _ = progress.emit("update-progress", pct);
        };
        let installed = installed();
        let file = if installed {
            let url = latest.setup.ok_or("This release has no installer.")?;
            download(&url, "Rekko_Setup.exe", on_progress)?
        } else {
            let url = latest.portable.ok_or("This release has no portable zip.")?;
            download(&url, "Rekko_portable.zip", on_progress)?
        };
        Ok::<_, String>(Ready { tag: latest.tag, file, installed })
    })
    .await
    .map_err(|e| e.to_string())??;
    log::info!("update: {} downloaded", ready.tag);
    *READY.lock() = Some(ready);
    Ok(())
}

/// Installs the downloaded update and closes Rekko, which starts again when
/// it's done. Refused while anything is in progress (a recording, its
/// countdown, an editing): the app asks again once all is over.
/// An installed copy runs the new installer quietly; a portable copy swaps
/// its own exe for the new one and restarts.
#[tauri::command]
pub async fn apply_update(app: AppHandle) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    #[cfg(windows)]
    if let Some(what) = crate::busy_with(&app) {
        return Err(format!("Rekko will update once {what} is over."));
    }
    let ready = READY.lock().take().ok_or("No update is downloaded.")?;
    INSTALLING.store(true, Ordering::SeqCst);
    // A recording that started in the meantime wins.
    #[cfg(windows)]
    if let Some(what) = crate::busy_with(&app) {
        INSTALLING.store(false, Ordering::SeqCst);
        *READY.lock() = Some(ready);
        return Err(format!("Rekko will update once {what} is over."));
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        if ready.installed {
            log::info!("update: running the installer for {}", ready.tag);
            // /P: passive (progress only), /UPDATE: keep the user's shortcuts as
            // they are, /R: start Rekko again when done.
            std::process::Command::new(&ready.file)
                .args(["/P", "/UPDATE", "/R"])
                .spawn()
                .map_err(|e| format!("Couldn't start the installer: {e}"))?;
        } else {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            swap_exe(&ready.file, &exe)?;
            log::info!("update: replaced {} with {}", exe.display(), ready.tag);
            std::process::Command::new(&exe)
                .spawn()
                .map_err(|e| format!("Updated, but couldn't restart Rekko: {e}"))?;
        }
        Ok::<_, String>(())
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    if let Err(e) = result {
        INSTALLING.store(false, Ordering::SeqCst);
        return Err(e);
    }
    app.exit(0);
    Ok(())
}

/// Saves a release file in a temporary folder, reporting progress in percent.
fn download(url: &str, name: &str, mut on_progress: impl FnMut(u32)) -> Result<PathBuf, String> {
    if !url.starts_with(DOWNLOADS) {
        return Err("That download isn't one of Rekko's releases.".into());
    }
    let res = ureq::get(url)
        .set("User-Agent", "Rekko")
        .timeout(std::time::Duration::from_secs(600))
        .call()
        .map_err(|e| format!("Couldn't download the update: {e}"))?;
    let total: u64 = res.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let dir = std::env::temp_dir().join("rekko-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut reader = res.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let (mut got, mut last) = (0u64, u32::MAX);
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        got += n as u64;
        if let Some(pct) = (got * 100).checked_div(total) {
            let pct = pct.min(100) as u32;
            if pct != last {
                last = pct;
                on_progress(pct);
            }
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    if (total > 0 && got != total) || got < 1024 * 1024 {
        return Err("The download is incomplete. Try again.".into());
    }
    Ok(path)
}

/// Puts the zip's Rekko.exe where `exe` is. A running exe can't be
/// overwritten but can be renamed, so the old one moves aside to `.old` and
/// is deleted at the next start (see `clean_old`).
fn swap_exe(zip: &Path, exe: &Path) -> Result<(), String> {
    let dir = zip.parent().ok_or("No temporary folder.")?.join("portable");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Windows 10 1803+ has tar.exe, which reads zip files.
    let mut tar = std::process::Command::new("tar");
    tar.arg("-xf").arg(zip).arg("-C").arg(&dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        tar.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let ok = tar.status().map(|s| s.success()).unwrap_or(false);
    let new = dir.join("Rekko.exe");
    if !ok || !new.is_file() {
        return Err("Couldn't unpack the update.".into());
    }
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Couldn't replace Rekko: {e}"))?;
    if let Err(e) = std::fs::copy(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("Couldn't replace Rekko: {e}"));
    }
    Ok(())
}

fn old_path(exe: &Path) -> PathBuf {
    let mut p = exe.as_os_str().to_owned();
    p.push(".old");
    PathBuf::from(p)
}

/// Deletes what an update left behind: the previous exe and the downloads.
pub fn clean_old() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("rekko-update"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_exe_of_the_release() {
        let body = r#"{"tag_name":"v0.7.0","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/v0.7.0",
          "assets":[{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.7.0/Rekko_0.7.0_x64_portable.zip"},
                    {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.7.0/Rekko_0.7.0_x64.exe"}]}"#;
        let l = parse(body).unwrap();
        assert_eq!(l.tag, "v0.7.0");
        assert!(l.url.ends_with("Rekko_0.7.0_x64.exe"));
    }

    #[test]
    fn picks_the_setup_exe_of_the_release() {
        let body = r#"{"tag_name":"v0.9.3","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/v0.9.3",
          "assets":[{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_Setup.exe"},
                    {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_portable.zip"}]}"#;
        let l = parse(body).unwrap();
        assert!(l.url.ends_with("Rekko_0.9.3_x64_Setup.exe"));
        assert_eq!(l.setup.as_deref(), Some("https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_Setup.exe"));
        assert_eq!(l.portable.as_deref(), Some("https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_portable.zip"));
    }

    #[test]
    fn never_hands_back_another_site() {
        let body = r#"{"tag_name":"v9","html_url":"https://example.com/x","assets":[{"browser_download_url":"https://example.com/a.exe"}]}"#;
        assert!(parse(body).is_err());
    }

    #[test]
    fn lists_the_versions_to_go_back_to() {
        let rel = |tag: &str, setup: &str, extra: &str| {
            format!(
                r#"{{"tag_name":"{tag}","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/{tag}","published_at":"2026-12-20T10:00:00Z"{extra},
                "assets":[{{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/{tag}/{setup}"}},
                          {{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/{tag}/Rekko_x64_portable.zip"}}]}}"#
            )
        };
        let body = format!(
            "[{},{},{},{},{},{}]",
            rel("v0.9.3", "Rekko_0.9.3_x64_Setup.exe", ""),
            rel("v0.26.0", "Rekko_0.26.0_x64_Setup.exe", ""),
            rel("v0.10.0", "Rekko_0.10.0_x64_Setup.exe", ""),
            rel("v0.24.1", "Rekko_0.24.1_x64_Setup.exe", ""),
            rel("v0.25.0", "Rekko_0.25.0_x64_Setup.exe", r#","prerelease":true"#),
            rel("v0.11.0", "Rekko_0.11.0_x64.exe", ""),
        );
        let list = parse_list(&body).unwrap();
        let tags: Vec<&str> = list.iter().map(|l| l.tag.as_str()).collect();
        assert_eq!(tags, ["v0.26.0", "v0.24.1", "v0.10.0"]);
        assert_eq!(list[0].date.as_deref(), Some("2026-12-20T10:00:00Z"));
    }
}
