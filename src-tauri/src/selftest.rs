//! `rekko --record-selftest <folder> [seconds] [audio]`: a real recording of
//! the main screen through this system's recorder, for CI. It records a few
//! seconds (with the system sound when `audio` is given), stops, and checks
//! the file: its length, its size and that it holds video (and sound).
//! Returns the exit code.

use std::path::Path;
use std::time::Duration;

pub fn record(args: &[String]) -> i32 {
    let dir = Path::new(args.first().map(String::as_str).unwrap_or("."));
    let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(3);
    let audio = args.get(2).is_some_and(|a| a == "audio");
    match record_in(dir, secs, audio) {
        Ok(msg) => {
            println!("{msg}");
            0
        }
        Err(e) => {
            println!("record self-test failed: {e}");
            1
        }
    }
}

fn record_in(dir: &Path, secs: u64, audio: bool) -> Result<String, String> {
    crate::recorder::ensure_com();
    let sources = crate::recorder::list_sources()?;
    let screen = sources.monitors.iter().find(|m| m.primary).or(sources.monitors.first()).ok_or("no screen")?;
    println!("recording {} ({}x{}) for {secs} s, system sound {audio}", screen.name, screen.width, screen.height);
    let opts: crate::recorder::RecordOptions = serde_json::from_value(serde_json::json!({
        "mode": "screen",
        "source": { "kind": "monitor", "id": screen.id },
        "fps": 30,
        "resolution": "original",
        "audio": { "mic": false, "system": audio },
        "cursor": true,
        "output_dir": dir.to_string_lossy(),
        "encoder": "auto",
        "watch_screen": true,
    }))
    .map_err(|e| e.to_string())?;
    let (session, info) = crate::recorder::Session::start(opts, cfg!(target_os = "macos"), true)?;
    std::thread::sleep(Duration::from_secs(secs));
    let status = session.status();
    let finished = session.stop().map_err(|e| e.message)?;
    let path = Path::new(&finished.path);
    let probe = crate::mf_reader::probe(path)?;
    let min_ms = secs * 1000 * 6 / 10;
    if finished.duration_ms < min_ms || probe.duration_ms < min_ms {
        return Err(format!("too short: {} ms recorded, {} ms in the file", finished.duration_ms, probe.duration_ms));
    }
    if probe.width < 16 || probe.height < 16 {
        return Err(format!("no video in {}", path.display()));
    }
    if audio && !probe.audio {
        return Err("no sound in the file".into());
    }
    // Frames the encoder couldn't take in time are lost from the video.
    let total = status.frames + status.dropped;
    if status.dropped * 10 > total {
        return Err(format!("{} of {total} frames dropped (the encoder fell behind)", status.dropped));
    }
    Ok(format!(
        "recorded {} ({} ms, {}x{}, {} bytes, {} frames captured, {} dropped, encoder {}, sound {})",
        info.path, probe.duration_ms, probe.width, probe.height, finished.size_bytes, status.frames, status.dropped, finished.encoder, probe.audio
    ))
}
