//! What must survive Rekko closing or crashing: recordings being written and
//! editings not finished yet. Kept in `unfinished.json` in Rekko's own folder,
//! next to the log (see `logger::log_dir`), written in full each time, through
//! a temporary file.
//!
//! * A recording is listed while it is written and taken off once it is
//!   saved. One still listed at the next start was cut short: Rekko saves
//!   what was recorded (see `lib::recover_recordings`).
//! * An editing is listed from the moment it is asked for until its video
//!   is made or the person stops it. One that failed stays, so it can be
//!   tried again; one that was waiting or running when Rekko closed is
//!   "interrupted" at the next start.

use std::path::PathBuf;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// An editing to do: everything needed to start it again, even after a
/// restart (the recording's own details are kept next to it).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EditRequest {
    /// The recording.
    pub path: String,
    /// The settings of the editing, as the UI sent them.
    pub effects: serde_json::Value,
    pub plan: serde_json::Value,
    /// False: the processor encodes, even if the recording used the
    /// graphics card (a second try).
    pub hardware: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EditState {
    #[default]
    Waiting,
    Running,
    /// It stopped with an error.
    Failed,
    /// Rekko closed (or crashed) before it was done.
    Interrupted,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Edit {
    /// The video it makes (unique: a new request for it replaces this one).
    pub target: String,
    pub request: EditRequest,
    pub state: EditState,
    /// Times it started.
    pub attempts: u32,
    pub error: Option<String>,
    /// When it was asked for (seconds since 1970).
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Rec {
    /// The first file of the recording.
    pub path: String,
    /// Every file, the first one included (more when the encoder changed).
    pub parts: Vec<String>,
    pub video: bool,
    /// The run of Rekko that writes it (see `session`).
    pub session: u64,
    /// Saved when Rekko closed during the recording: the file is whole.
    pub saved: bool,
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Journal {
    pub recordings: Vec<Rec>,
    pub edits: Vec<Edit>,
}

static LOCK: Mutex<()> = Mutex::new(());
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn file() -> PathBuf {
    DIR.lock().clone().unwrap_or_else(crate::logger::log_dir).join("unfinished.json")
}

/// This run of Rekko (the process id and the time it started: ids come
/// back after a restart).
fn session() -> u64 {
    static ID: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *ID.get_or_init(|| {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
        (t << 20) ^ std::process::id() as u64 | 2
    })
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn read() -> Journal {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write(j: &Journal) {
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    let ok = serde_json::to_string_pretty(j)
        .map_err(|e| e.to_string())
        .and_then(|t| std::fs::write(&tmp, t).map_err(|e| e.to_string()))
        .and_then(|()| std::fs::rename(&tmp, &path).map_err(|e| e.to_string()));
    if let Err(e) = ok {
        log::warn!("couldn't keep the list of unfinished work: {e}");
    }
}

/// Changes the journal (read, change, write back).
fn change<R>(f: impl FnOnce(&mut Journal) -> R) -> R {
    let _one = LOCK.lock();
    let mut j = read();
    let before = j.clone();
    let r = f(&mut j);
    if j != before {
        write(&j);
    }
    r
}

/// The whole journal as it is now.
pub fn load() -> Journal {
    let _one = LOCK.lock();
    read()
}

/// At start: editings left waiting or running belong to a Rekko that
/// closed, so they were interrupted.
pub fn startup() {
    change(|j| {
        for e in &mut j.edits {
            if matches!(e.state, EditState::Waiting | EditState::Running) {
                e.state = EditState::Interrupted;
            }
        }
    });
}

// --- recordings ---------------------------------------------------------

pub fn recording_started(path: &str, video: bool) {
    let rec = Rec { path: path.to_string(), parts: vec![path.to_string()], video, session: session(), saved: false, at: now() };
    change(|j| {
        j.recordings.retain(|r| r.path != path);
        j.recordings.push(rec);
    });
}

/// The recording goes on in a new file (the encoder was replaced).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn recording_part(path: &str, part: &str) {
    change(|j| {
        if let Some(r) = j.recordings.iter_mut().find(|r| r.path == path) {
            if !r.parts.iter().any(|p| p == part) {
                r.parts.push(part.to_string());
            }
        }
    });
}

/// The recording is saved (or thrown away on purpose).
pub fn recording_ended(path: &str) {
    change(|j| j.recordings.retain(|r| r.path != path));
}

/// Rekko closed during the recording and saved it on the way out: shown
/// at the next start, and edited then.
pub fn recording_saved_on_exit(path: &str, parts: Vec<String>, video: bool) {
    let rec = Rec { path: path.to_string(), parts, video, session: session(), saved: true, at: now() };
    change(|j| {
        j.recordings.retain(|r| r.path != path);
        j.recordings.push(rec);
    });
}

/// Recordings left by a Rekko that is no longer running, taken off the
/// list. `keep` is called first, while they are still listed, so a crash
/// while saving them leaves them for the next start.
pub fn take_left_over(keep: impl FnOnce(&[Rec])) -> Vec<Rec> {
    let mine = session();
    let left: Vec<Rec> = load().recordings.into_iter().filter(|r| r.session != mine || r.saved).collect();
    if left.is_empty() {
        return left;
    }
    keep(&left);
    change(|j| j.recordings.retain(|r| !left.iter().any(|l| l.path == r.path)));
    left
}

// --- editings -----------------------------------------------------------

pub fn edit_asked(target: &str, request: EditRequest) {
    let e = Edit { target: target.to_string(), request, state: EditState::Waiting, attempts: 0, error: None, at: now() };
    change(|j| {
        j.edits.retain(|x| x.target != target);
        j.edits.push(e);
    });
}

/// It starts (again), possibly with other settings (the processor only).
pub fn edit_started(target: &str, request: &EditRequest) {
    change(|j| {
        if let Some(e) = j.edits.iter_mut().find(|e| e.target == target) {
            e.state = EditState::Running;
            e.attempts += 1;
            e.request = request.clone();
            e.error = None;
        }
    });
}

/// Asked for again (Try again, or after a restart): waiting, the earlier
/// tries still counted.
pub fn edit_again(target: &str, request: EditRequest) {
    change(|j| match j.edits.iter_mut().find(|e| e.target == target) {
        Some(e) => {
            e.state = EditState::Waiting;
            e.request = request;
            e.error = None;
        }
        None => j.edits.push(Edit { target: target.to_string(), request, state: EditState::Waiting, attempts: 0, error: None, at: now() }),
    });
}

/// Done, or stopped by the person: nothing left to do.
pub fn edit_over(target: &str) {
    change(|j| j.edits.retain(|e| e.target != target));
}

pub fn edit_failed(target: &str, error: &str) {
    change(|j| {
        if let Some(e) = j.edits.iter_mut().find(|e| e.target == target) {
            e.state = EditState::Failed;
            e.error = Some(error.to_string());
        }
    });
}

/// Editings that failed or were interrupted (not those waiting or running
/// now).
pub fn unfinished_edits() -> Vec<Edit> {
    load().edits.into_iter().filter(|e| matches!(e.state, EditState::Failed | EditState::Interrupted)).collect()
}

pub fn edit(target: &str) -> Option<Edit> {
    load().edits.into_iter().find(|e| e.target == target)
}

#[cfg(test)]
pub(crate) fn use_dir(dir: PathBuf) {
    *DIR.lock() = Some(dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_and_editings_are_kept_until_done() {
        let dir = std::env::temp_dir().join(format!("rekko-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        use_dir(dir.clone());

        // A recording of this Rekko is not left over; one of another is.
        recording_started("C:\\V\\a.mp4", true);
        recording_part("C:\\V\\a.mp4", "C:\\V\\a (part 2).mp4");
        assert!(take_left_over(|_| ()).is_empty());
        assert_eq!(load().recordings[0].parts.len(), 2);
        change(|j| j.recordings[0].session = 1);
        let seen: Vec<String> = take_left_over(|_| ()).into_iter().map(|r| r.path).collect();
        assert_eq!(seen, vec!["C:\\V\\a.mp4".to_string()]);
        assert!(load().recordings.is_empty());
        recording_started("C:\\V\\b.mp4", true);
        recording_ended("C:\\V\\b.mp4");
        assert!(load().recordings.is_empty());
        recording_saved_on_exit("C:\\V\\c.mp4", vec!["C:\\V\\c.mp4".into()], true);
        assert_eq!(take_left_over(|_| ()).len(), 1);

        // An editing: asked, started, failed, tried again on the processor, done.
        let req = EditRequest { path: "C:\\V\\a.mp4".into(), hardware: true, ..Default::default() };
        edit_asked("C:\\V\\a - Edited.mp4", req.clone());
        assert!(unfinished_edits().is_empty());
        edit_started("C:\\V\\a - Edited.mp4", &req);
        edit_failed("C:\\V\\a - Edited.mp4", "no encoder");
        let u = unfinished_edits();
        assert_eq!((u.len(), u[0].attempts, u[0].error.as_deref()), (1, 1, Some("no encoder")));
        edit_started("C:\\V\\a - Edited.mp4", &EditRequest { hardware: false, ..req.clone() });
        assert!(unfinished_edits().is_empty());
        assert!(!edit("C:\\V\\a - Edited.mp4").unwrap().request.hardware);
        // Rekko closes while it runs: interrupted at the next start.
        startup();
        let u = unfinished_edits();
        assert_eq!((u[0].state, u[0].attempts), (EditState::Interrupted, 2));
        edit_over("C:\\V\\a - Edited.mp4");
        assert!(load().edits.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
