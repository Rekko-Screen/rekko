//! The FFmpeg that encodes and reads recordings on Linux and macOS (Windows
//! uses Media Foundation). Rekko ships its own, `rekko-ffmpeg`, next to the
//! program; `REKKO_FFMPEG` points to another one, and an `ffmpeg` on the PATH
//! is the last resort (when Rekko runs from a build folder).

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Where FFmpeg is, found once.
pub fn path() -> Result<PathBuf, String> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut tries: Vec<PathBuf> = Vec::new();
            if let Some(p) = std::env::var_os("REKKO_FFMPEG") {
                tries.push(PathBuf::from(p));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    tries.push(dir.join("rekko-ffmpeg"));
                    // macOS: Rekko.app/Contents/MacOS, with Resources beside it.
                    tries.push(dir.join("../Resources/rekko-ffmpeg"));
                }
            }
            for dir in ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"] {
                tries.push(PathBuf::from(dir).join("rekko-ffmpeg"));
            }
            if let Some(found) = tries.into_iter().find(|p| p.is_file()) {
                log::info!("FFmpeg: {}", found.display());
                return Some(found);
            }
            // The PATH (a build folder, or a package without its own copy).
            let on_path = std::env::var_os("PATH").and_then(|paths| {
                std::env::split_paths(&paths).map(|d| d.join("ffmpeg")).find(|p| p.is_file())
            });
            match &on_path {
                Some(p) => log::info!("FFmpeg from the PATH: {}", p.display()),
                None => log::warn!("no FFmpeg found: recording can't work"),
            }
            on_path
        })
        .clone()
        .ok_or_else(|| "Rekko's encoder (rekko-ffmpeg) is missing. Install Rekko again.".to_string())
}

/// An FFmpeg command that only reports errors.
pub fn command() -> Result<Command, String> {
    let mut c = Command::new(path()?);
    c.args(["-hide_banner", "-nostats", "-loglevel", "error", "-y"]);
    Ok(c)
}

/// The end of what a program wrote to its error output (the useful part).
pub fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(3);
    lines[start..].join(" / ")
}

/// Runs FFmpeg with `args` to the end.
pub fn run(args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let out = command()?
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Couldn't start the encoder: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("the encoder failed: {}", tail(&String::from_utf8_lossy(&out.stderr))))
    }
}

/// What `ffmpeg -i file` says about a file (it fails for want of an output,
/// but prints the streams first).
pub fn describe(file: &std::path::Path) -> Result<String, String> {
    let mut child = Command::new(path()?)
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't start the encoder: {e}"))?;
    let mut text = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut text);
    }
    let _ = child.wait();
    Ok(text)
}

/// The encoders this FFmpeg has (like "libx264", "h264_videotoolbox", "aac").
pub fn has_encoder(name: &str) -> bool {
    static LIST: OnceLock<String> = OnceLock::new();
    let list = LIST.get_or_init(|| {
        let Ok(p) = path() else { return String::new() };
        Command::new(p)
            .args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    });
    list.lines().any(|l| l.split_whitespace().nth(1) == Some(name))
}
