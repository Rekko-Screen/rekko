//! Minimal file logger: rekko.log (kept under ~2 MB) in Rekko's own folder,
//! which also holds what recovery and editing keep between runs:
//! Windows `%LOCALAPPDATA%\Rekko`, Linux `~/.local/share/Rekko`
//! (`$XDG_DATA_HOME`), macOS `~/Library/Application Support/Rekko`.
//! Lets users send a log when something goes wrong.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

struct FileLog(Mutex<File>);

static LOGGER: OnceLock<FileLog> = OnceLock::new();

pub fn log_dir() -> PathBuf {
    let home = || std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("Rekko")
}

pub fn init() {
    let dir = log_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("rekko.log");
    if std::fs::metadata(&path).map(|m| m.len() > 2 * 1024 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("rekko.old.log"));
    }
    let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) else { return };
    if LOGGER.set(FileLog(Mutex::new(file))).is_ok() {
        let _ = log::set_logger(LOGGER.get().expect("logger"));
        log::set_max_level(log::LevelFilter::Info);
        log::info!("Rekko {} started", env!("CARGO_PKG_VERSION"));
    }
}

impl log::Log for FileLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info && m.target().starts_with("rekko")
    }

    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        if let Ok(mut f) = self.0.lock() {
            let _ = writeln!(
                f,
                "{} {:5} {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
                r.level(),
                r.args()
            );
        }
    }

    fn flush(&self) {
        if let Ok(mut f) = self.0.lock() {
            let _ = f.flush();
        }
    }
}
