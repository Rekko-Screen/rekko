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
    /// The download for this system or, without one, the release page.
    pub url: String,
    /// What an installed copy updates with: the Windows installer (`..._Setup.exe`, or the
    /// `.msi` for a copy the MSI put there), the Linux `.AppImage`, `.deb` or `.rpm`, or the
    /// macOS app (`.app.tar.gz`).
    pub setup: Option<String>,
    /// The portable archive (`_portable.zip` on Windows, `_portable.tar.gz` on Linux).
    pub portable: Option<String>,
    /// This copy of Rekko was put there by an installer or a package, so an update runs the
    /// new one; otherwise the program is swapped for the one in the portable archive.
    pub installed: bool,
    /// When it was published (like "2026-12-21T10:12:00Z").
    #[serde(default)]
    pub date: Option<String>,
}

/// How this copy of Rekko got on the computer, which says what an update downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Windows, from `_Setup.exe` (an `uninstall.exe` is next to it).
    Nsis,
    /// Windows, from the `.msi` (in Program Files, with no `uninstall.exe`).
    Msi,
    /// Windows, unzipped from `_portable.zip`.
    WinPortable,
    /// Linux, the `.AppImage` file itself.
    AppImage,
    /// Linux, from the `.deb` package.
    Deb,
    /// Linux, from the `.rpm` package.
    Rpm,
    /// Linux, unpacked from `_portable.tar.gz`.
    LinuxPortable,
    /// macOS, the `Rekko.app` bundle (from the `.dmg` or `.app.tar.gz`).
    MacApp,
}

/// The processor of this build, as the release files name it.
pub const ARCH: &str = if cfg!(target_arch = "x86_64") {
    "x64"
} else if cfg!(target_arch = "aarch64") {
    "arm64"
} else if cfg!(target_arch = "x86") {
    "x86"
} else {
    "other"
};

impl Kind {
    /// The release file an installed copy of this kind updates with, by its end.
    fn setup_suffix(self, arch: &str) -> Option<String> {
        Some(match self {
            Kind::Nsis => format!("_{arch}_Setup.exe"),
            Kind::Msi => format!("_{arch}.msi"),
            Kind::AppImage => format!("_linux_{arch}.AppImage"),
            Kind::Deb => format!("_linux_{arch}.deb"),
            Kind::Rpm => format!("_linux_{arch}.rpm"),
            Kind::MacApp => "_macos_universal.app.tar.gz".to_string(),
            Kind::WinPortable | Kind::LinuxPortable => return None,
        })
    }

    /// The portable archive of this system, by its end.
    fn portable_suffix(self, arch: &str) -> Option<String> {
        match self {
            Kind::Nsis | Kind::Msi | Kind::WinPortable => Some(format!("_{arch}_portable.zip")),
            Kind::AppImage | Kind::Deb | Kind::Rpm | Kind::LinuxPortable => {
                Some(format!("_linux_{arch}_portable.tar.gz"))
            }
            Kind::MacApp => None,
        }
    }

    fn installed(self) -> bool {
        !matches!(self, Kind::WinPortable | Kind::LinuxPortable)
    }
}

/// Picks the release's downloads for this copy of Rekko from GitHub's answer.
pub fn parse(body: &str) -> Result<Latest, String> {
    parse_for(body, kind(), ARCH)
}

/// Picks the downloads for a copy of `kind` built for `arch`.
pub fn parse_for(body: &str, kind: Kind, arch: &str) -> Result<Latest, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default().to_string();
    let assets: Vec<&str> = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["browser_download_url"].as_str())
        .filter(|u| u.starts_with(DOWNLOADS))
        .collect();
    let ends = |suffix: &Option<String>| {
        suffix
            .as_deref()
            .and_then(|s| assets.iter().find(|u| u.ends_with(s)).copied())
    };
    let windows = matches!(kind, Kind::Nsis | Kind::Msi | Kind::WinPortable);
    let mut setup = ends(&kind.setup_suffix(arch));
    let mut zip = ends(&kind.portable_suffix(arch));
    // Releases before 0.29 had only the 64-bit Windows files, the oldest without `_Setup`.
    if windows && arch == "x64" {
        if setup.is_none() && kind == Kind::Nsis {
            setup = assets
                .iter()
                .find(|u| u.ends_with(".exe") && !u.contains("portable"))
                .copied();
        }
        if zip.is_none() {
            zip = assets.iter().find(|u| u.ends_with("_portable.zip")).copied();
        }
    }
    let page = v["html_url"].as_str();
    let download = if kind.installed() { setup.or(zip) } else { zip.or(setup) };
    let url = [download, page]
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
        setup: setup.map(str::to_string),
        portable: zip.map(str::to_string),
        installed: kind.installed(),
        date: v["published_at"].as_str().map(str::to_string),
    })
}

fn version_of(tag: &str) -> Option<(u32, u32, u32)> {
    let mut n = tag.strip_prefix('v')?.split(['.', '-']).map(|p| p.parse::<u32>().ok());
    Some((n.next()??, n.next()??, n.next()??))
}

/// Every published version Rekko can go back to, newest first: real
/// releases (no drafts or previews) with the file this copy updates with.
pub fn parse_list(body: &str) -> Result<Vec<Latest>, String> {
    parse_list_for(body, kind(), ARCH)
}

pub fn parse_list_for(body: &str, kind: Kind, arch: &str) -> Result<Vec<Latest>, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let all = v.as_array().ok_or("GitHub gave no list of versions.")?;
    let windows = matches!(kind, Kind::Nsis | Kind::Msi | Kind::WinPortable);
    let mut out: Vec<Latest> = all
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false) && !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| parse_for(&r.to_string(), kind, arch).ok())
        .filter(|l| version_of(&l.tag).is_some_and(|v| v >= OLDEST_OFFERED))
        .filter(|l| {
            if windows {
                // Going back swaps either way, so both files must be there.
                l.setup.as_deref().is_some_and(|s| s.ends_with("_Setup.exe") || s.ends_with(".msi"))
                    && l.portable.is_some()
            } else if kind.installed() {
                l.setup.is_some()
            } else {
                l.portable.is_some()
            }
        })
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

/// How this copy of Rekko was put on the computer.
pub fn kind() -> Kind {
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    if cfg!(windows) {
        if dir.join("uninstall.exe").is_file() {
            return Kind::Nsis;
        }
        // The MSI installs for everyone, in Program Files, unless an earlier
        // Rekko installer's folder was still noted (it then reuses it):
        // Windows Installer's own list says which.
        let in_program_files = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .iter()
            .filter_map(|v| std::env::var_os(v))
            .any(|p| !p.is_empty() && dir.starts_with(PathBuf::from(p)));
        #[cfg(windows)]
        let by_msi = in_program_files || crate::platform::windows::install::msi_installed_in(&dir);
        #[cfg(not(windows))]
        let by_msi = in_program_files;
        return if by_msi { Kind::Msi } else { Kind::WinPortable };
    }
    if cfg!(target_os = "macos") {
        return Kind::MacApp;
    }
    if std::env::var_os("APPIMAGE").is_some() {
        return Kind::AppImage;
    }
    if dir.starts_with("/usr") {
        // The packager marks the program inside each package with its type.
        match tauri::utils::platform::bundle_type() {
            Some(tauri::utils::config::BundleType::Deb) => return Kind::Deb,
            Some(tauri::utils::config::BundleType::Rpm) => return Kind::Rpm,
            _ => {}
        }
        // Otherwise, which package manager put it there.
        let owned_by = |tool: &str, arg: &str| {
            std::process::Command::new(tool)
                .arg(arg)
                .arg(&exe)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        if owned_by("dpkg", "-S") {
            return Kind::Deb;
        }
        if owned_by("rpm", "-qf") {
            return Kind::Rpm;
        }
        return if std::path::Path::new("/usr/bin/dpkg").exists() { Kind::Deb } else { Kind::Rpm };
    }
    Kind::LinuxPortable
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
    kind: Kind,
}

static READY: parking_lot::Mutex<Option<Ready>> = parking_lot::Mutex::new(None);
/// Set once an update starts installing: no new recording from then on.
pub static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The file name an update is saved under, by its kind.
fn download_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Nsis => "Rekko_Setup.exe",
        Kind::Msi => "Rekko.msi",
        Kind::WinPortable => "Rekko_portable.zip",
        Kind::AppImage => "Rekko.AppImage",
        Kind::Deb => "Rekko.deb",
        Kind::Rpm => "Rekko.rpm",
        Kind::LinuxPortable => "Rekko_portable.tar.gz",
        Kind::MacApp => "Rekko.app.tar.gz",
    }
}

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
        let kind = kind();
        let url = if kind.installed() {
            latest.setup.ok_or("This release has no installer for this system.")?
        } else {
            latest.portable.ok_or("This release has no portable file for this system.")?
        };
        let file = download(&url, download_name(kind), on_progress)?;
        Ok::<_, String>(Ready { tag: latest.tag, file, kind })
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
#[tauri::command]
pub async fn apply_update(app: AppHandle) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if let Some(what) = crate::busy_with(&app) {
        return Err(format!("Rekko will update once {what} is over."));
    }
    let ready = READY.lock().take().ok_or("No update is downloaded.")?;
    INSTALLING.store(true, Ordering::SeqCst);
    // A recording that started in the meantime wins.
    if let Some(what) = crate::busy_with(&app) {
        INSTALLING.store(false, Ordering::SeqCst);
        *READY.lock() = Some(ready);
        return Err(format!("Rekko will update once {what} is over."));
    }
    let result = tauri::async_runtime::spawn_blocking(move || install(&ready))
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

/// Puts the downloaded version in place and starts it again (or the program that installs
/// it, which starts Rekko when it's done).
fn install(ready: &Ready) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    log::info!("update: installing {} ({:?})", ready.tag, ready.kind);
    match ready.kind {
        Kind::Nsis => {
            // /P: passive (progress only), /UPDATE: keep the user's shortcuts as
            // they are, /R: start Rekko again when done.
            std::process::Command::new(&ready.file)
                .args(["/P", "/UPDATE", "/R"])
                .spawn()
                .map_err(|e| format!("Couldn't start the installer: {e}"))?;
        }
        Kind::Msi => {
            // msiexec installs for everyone (Rekko already runs as administrator), then
            // Rekko starts again, the new one or, if the install failed, the old one.
            let script = format!(
                "/C msiexec /i \"{}\" /passive /norestart & start \"\" \"{}\"",
                ready.file.display(),
                exe.display()
            );
            let mut cmd = std::process::Command::new("cmd");
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // cmd reads its own quotes: the line goes as written.
                cmd.raw_arg(&script);
                cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            #[cfg(not(windows))]
            cmd.arg(&script);
            cmd.spawn().map_err(|e| format!("Couldn't start the installer: {e}"))?;
        }
        Kind::WinPortable => {
            swap_from_archive(&ready.file, &exe, "Rekko.exe")?;
            restart(&exe)?;
        }
        Kind::LinuxPortable => {
            swap_from_archive(&ready.file, &exe, "rekko")?;
            restart(&exe)?;
        }
        Kind::AppImage => {
            let image = PathBuf::from(std::env::var_os("APPIMAGE").ok_or("No AppImage path.")?);
            replace_file(&ready.file, &image)?;
            restart(&image)?;
        }
        Kind::Deb | Kind::Rpm => {
            // A package needs the administrator: pkexec asks for the password, then Rekko
            // starts again.
            let file = ready.file.display().to_string();
            let tool = if ready.kind == Kind::Deb {
                if Path::new("/usr/bin/apt-get").exists() {
                    format!("apt-get install -y --allow-downgrades '{file}'")
                } else {
                    format!("dpkg -i '{file}'")
                }
            } else if Path::new("/usr/bin/dnf").exists() {
                format!("dnf install -y '{file}'")
            } else if Path::new("/usr/bin/zypper").exists() {
                format!("zypper --non-interactive install --allow-unsigned-rpm '{file}'")
            } else {
                format!("rpm -U --oldpackage --replacepkgs '{file}'")
            };
            let script = format!("pkexec sh -c \"{tool}\" && exec '{}'", exe.display());
            std::process::Command::new("sh")
                .args(["-c", &script])
                .spawn()
                .map_err(|e| format!("Couldn't start the package installer: {e}"))?;
        }
        Kind::MacApp => {
            // exe is Rekko.app/Contents/MacOS/rekko.
            let app = exe
                .ancestors()
                .find(|p| p.extension().is_some_and(|e| e == "app"))
                .ok_or("Rekko isn't running from Rekko.app.")?
                .to_path_buf();
            let dir = ready.file.parent().ok_or("No temporary folder.")?.join("app");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let ok = std::process::Command::new("tar")
                .arg("-xzf")
                .arg(&ready.file)
                .arg("-C")
                .arg(&dir)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            let new = dir.join("Rekko.app");
            if !ok || !new.is_dir() {
                return Err("Couldn't unpack the update.".into());
            }
            let old = app.with_extension("app.old");
            let _ = std::fs::remove_dir_all(&old);
            std::fs::rename(&app, &old).map_err(|e| format!("Couldn't replace Rekko: {e}"))?;
            if let Err(e) = std::fs::rename(&new, &app) {
                let _ = std::fs::rename(&old, &app);
                return Err(format!("Couldn't replace Rekko: {e}"));
            }
            let _ = std::fs::remove_dir_all(&old);
            std::process::Command::new("open")
                .arg("-n")
                .arg(&app)
                .spawn()
                .map_err(|e| format!("Updated, but couldn't restart Rekko: {e}"))?;
        }
    }
    Ok(())
}

fn restart(exe: &Path) -> Result<(), String> {
    std::process::Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Updated, but couldn't restart Rekko: {e}"))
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

/// Puts the archive's program (`name`) where `exe` is. A running program can't be
/// overwritten on Windows but can be renamed, so the old one moves aside to `.old` and
/// is deleted at the next start (see `clean_old`).
fn swap_from_archive(archive: &Path, exe: &Path, name: &str) -> Result<(), String> {
    let dir = archive.parent().ok_or("No temporary folder.")?.join("portable");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Windows 10 1803+ has tar.exe, which reads zip files.
    let mut tar = std::process::Command::new("tar");
    tar.arg("-xf").arg(archive).arg("-C").arg(&dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        tar.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let ok = tar.status().map(|s| s.success()).unwrap_or(false);
    // The program may sit in a folder of the archive (Linux: Rekko/rekko).
    let new = [dir.join(name), dir.join("Rekko").join(name)].into_iter().find(|p| p.is_file());
    let Some(new) = new.filter(|_| ok) else {
        return Err("Couldn't unpack the update.".into());
    };
    // Linux: the ffmpeg next to the program comes with it.
    if let (Some(from), Some(to)) = (new.parent(), exe.parent()) {
        for helper in ["rekko-ffmpeg"] {
            let src = from.join(helper);
            if src.is_file() && from != to {
                let _ = replace_file(&src, &to.join(helper));
            }
        }
    }
    replace_file(&new, exe)
}

/// Puts `new` where `target` is, keeping the old one as `.old` until the next start.
fn replace_file(new: &Path, target: &Path) -> Result<(), String> {
    let old = old_path(target);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(target, &old).map_err(|e| format!("Couldn't replace Rekko: {e}"))?;
    if let Err(e) = std::fs::copy(new, target) {
        let _ = std::fs::rename(&old, target);
        return Err(format!("Couldn't replace Rekko: {e}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o755));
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
        if let Some(dir) = exe.parent() {
            let _ = std::fs::remove_file(old_path(&dir.join("rekko-ffmpeg")));
        }
    }
    if let Some(image) = std::env::var_os("APPIMAGE") {
        let _ = std::fs::remove_file(old_path(Path::new(&image)));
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
        let l = parse_for(body, Kind::WinPortable, "x64").unwrap();
        assert_eq!(l.tag, "v0.7.0");
        assert!(l.url.ends_with("Rekko_0.7.0_x64_portable.zip"));
        let l = parse_for(body, Kind::Nsis, "x64").unwrap();
        assert!(l.url.ends_with("Rekko_0.7.0_x64.exe"));
    }

    #[test]
    fn picks_the_setup_exe_of_the_release() {
        let body = r#"{"tag_name":"v0.9.3","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/v0.9.3",
          "assets":[{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_Setup.exe"},
                    {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.9.3/Rekko_0.9.3_x64_portable.zip"}]}"#;
        let l = parse_for(body, Kind::Nsis, "x64").unwrap();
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
        let list = parse_list_for(&body, Kind::Nsis, "x64").unwrap();
        let tags: Vec<&str> = list.iter().map(|l| l.tag.as_str()).collect();
        assert_eq!(tags, ["v0.26.0", "v0.24.1", "v0.10.0"]);
        assert_eq!(list[0].date.as_deref(), Some("2026-12-20T10:00:00Z"));
    }

    const ALL_SYSTEMS: &str = r#"{"tag_name":"v0.30.0","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/v0.30.0",
      "assets":[
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_x64_Setup.exe"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_x64_portable.zip"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_x64.msi"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_x86_Setup.exe"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_x86_portable.zip"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_x86.msi"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_arm64_Setup.exe"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_arm64_portable.zip"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_arm64.msi"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_linux_x64.AppImage"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_linux_x64.deb"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_linux_x64.rpm"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_linux_x64_portable.tar.gz"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_linux_arm64.deb"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_macos_universal.dmg"},
        {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/Rekko_0.30.0_macos_universal.app.tar.gz"}
      ]}"#;

    #[test]
    fn picks_the_file_of_each_system_and_processor() {
        let base = "https://github.com/toscani-tenekeu/rekko/releases/download/v0.30.0/";
        let pick = |kind, arch| {
            let l = parse_for(ALL_SYSTEMS, kind, arch).unwrap();
            (
                l.setup.map(|s| s.trim_start_matches(base).to_string()),
                l.portable.map(|s| s.trim_start_matches(base).to_string()),
                l.url.trim_start_matches(base).to_string(),
            )
        };
        let some = |s: &str| Some(s.to_string());
        assert_eq!(pick(Kind::Nsis, "x64"), (some("Rekko_0.30.0_x64_Setup.exe"), some("Rekko_0.30.0_x64_portable.zip"), "Rekko_0.30.0_x64_Setup.exe".into()));
        assert_eq!(pick(Kind::Nsis, "x86").0, some("Rekko_0.30.0_x86_Setup.exe"));
        assert_eq!(pick(Kind::Msi, "arm64").0, some("Rekko_0.30.0_arm64.msi"));
        assert_eq!(pick(Kind::WinPortable, "x86").2, "Rekko_0.30.0_x86_portable.zip");
        assert_eq!(pick(Kind::AppImage, "x64").0, some("Rekko_0.30.0_linux_x64.AppImage"));
        assert_eq!(pick(Kind::Deb, "arm64").0, some("Rekko_0.30.0_linux_arm64.deb"));
        assert_eq!(pick(Kind::Rpm, "x64").0, some("Rekko_0.30.0_linux_x64.rpm"));
        assert_eq!(pick(Kind::LinuxPortable, "x64").2, "Rekko_0.30.0_linux_x64_portable.tar.gz");
        assert_eq!(pick(Kind::MacApp, "arm64").0, some("Rekko_0.30.0_macos_universal.app.tar.gz"));
        // No 32-bit Linux build: the release page instead.
        let l = parse_for(ALL_SYSTEMS, Kind::AppImage, "x86").unwrap();
        assert_eq!(l.setup, None);
        assert!(l.url.ends_with("/releases/tag/v0.30.0"));
    }

    #[test]
    fn an_older_release_offers_no_other_system_the_windows_file() {
        let body = r#"{"tag_name":"v0.28.0","html_url":"https://github.com/toscani-tenekeu/rekko/releases/tag/v0.28.0",
          "assets":[{"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.28.0/Rekko_0.28.0_x64_Setup.exe"},
                    {"browser_download_url":"https://github.com/toscani-tenekeu/rekko/releases/download/v0.28.0/Rekko_0.28.0_x64_portable.zip"}]}"#;
        for (kind, arch) in [(Kind::Nsis, "x86"), (Kind::Nsis, "arm64"), (Kind::AppImage, "x64"), (Kind::MacApp, "arm64")] {
            let l = parse_for(body, kind, arch).unwrap();
            assert_eq!((l.setup, l.portable), (None, None), "{kind:?} {arch}");
        }
    }
}
