//! Editing in a process of its own: `Rekko.exe --edit <request.json>`.
//!
//! Making an edited copy works the graphics card's encoder and decoders
//! hard for a long time. When one of them crashes, it used to take Rekko
//! down with it, and the edited copy was never made. Now Rekko starts a
//! copy of itself for each editing: if that copy dies, Rekko stays open,
//! says so, and can try again on the processor.
//!
//! The copy writes one JSON line per event on its output: the progress,
//! then the result or the error. A copy that ends without either crashed.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::effects::Effects;
use crate::post::{self, Edited};
use crate::recovery::EditRequest;
use crate::studio::Plan;

/// Where an editing stands (an owned `post::Progress`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Step {
    pub label: String,
    pub detail: String,
    pub steps: Vec<String>,
    pub step: usize,
    pub step_percent: u32,
    pub percent: u32,
}

/// One line the editing process writes.
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum Line {
    Progress(Step),
    Done { result: Edited },
    Failed { error: String },
}

/// How an editing ended.
#[derive(Debug)]
pub enum Outcome {
    Done(Edited),
    /// The editing reported an error.
    Failed(String),
    /// The process ended without a word (it crashed).
    Crashed(String),
    /// Stopped by the person (or Rekko closing).
    Stopped,
    /// The process couldn't start: edit here instead.
    NotStarted(String),
}

/// The editing `req` asks for.
pub fn job_of(req: &EditRequest) -> Result<post::Job, String> {
    let effects: Effects = serde_json::from_value(req.effects.clone()).map_err(|e| format!("The editing settings can't be read ({e})."))?;
    let plan: Plan = serde_json::from_value(req.plan.clone()).map_err(|e| format!("The editing settings can't be read ({e})."))?;
    let mut job = crate::studio_run::make_job(Path::new(&req.path), effects, &plan, req.data_dir.clone())?;
    if !req.hardware {
        job.config.hardware = false;
    }
    Ok(job)
}

fn emit(out: &mut impl Write, line: &Line) {
    if let Ok(text) = serde_json::to_string(line) {
        let _ = writeln!(out, "{text}");
        let _ = out.flush();
    }
}

/// `rekko --edit <request.json>`: the editing process. Returns its exit code.
pub fn run_child(args: &[String]) -> i32 {
    crate::logger::init();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let req: EditRequest = match args.first().map(std::fs::read_to_string) {
        Some(Ok(text)) => match serde_json::from_str(&text) {
            Ok(r) => r,
            Err(e) => {
                emit(&mut out, &Line::Failed { error: format!("The editing settings can't be read ({e}).") });
                return 2;
            }
        },
        _ => {
            emit(&mut out, &Line::Failed { error: "The editing settings are missing.".into() });
            return 2;
        }
    };
    log::info!("editing process for {} (graphics card: {})", req.path, req.hardware);
    let job = match job_of(&req) {
        Ok(j) => j,
        Err(error) => {
            emit(&mut out, &Line::Failed { error });
            return 1;
        }
    };
    let mut last = Step::default();
    let r = post::run(job, |p| {
        let step = Step {
            label: p.label.to_string(),
            detail: p.detail.to_string(),
            steps: p.steps.to_vec(),
            step: p.step,
            step_percent: p.step_percent,
            percent: p.percent,
        };
        if step != last {
            emit(&mut out, &Line::Progress(step.clone()));
            last = step;
        }
    });
    match r {
        Ok(result) => {
            emit(&mut out, &Line::Done { result });
            0
        }
        Err(error) => {
            emit(&mut out, &Line::Failed { error });
            1
        }
    }
}

/// Files an editing of `recording` writes while it works
/// (`… .editing.mp4`, and their conversion), removed after a crash or a stop.
pub fn remove_leftovers(recording: &Path, target: Option<&Path>) {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut stems = vec![stem(recording)];
    if let Some(t) = target {
        stems.push(stem(t));
    }
    let Some(dir) = recording.parent() else { return };
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for entry in list.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains(".editing.") && stems.iter().any(|s| !s.is_empty() && name.starts_with(s.as_str())) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What an exit code means, for the message.
fn exit_text(code: Option<i32>) -> String {
    match code {
        Some(c) if c < 0 || c > 0xFFFF => format!("The editing closed unexpectedly (error 0x{:08X}).", c as u32),
        Some(c) => format!("The editing closed unexpectedly (code {c})."),
        None => "The editing closed unexpectedly.".into(),
    }
}

/// Runs the editing `req` in its own process, reporting each step.
/// `stop` is asked often; when it says yes the process is ended.
pub fn run(req: &EditRequest, target: Option<&Path>, stop: &dyn Fn() -> bool, mut progress: impl FnMut(&Step)) -> Outcome {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return Outcome::NotStarted(e.to_string()),
    };
    let dir = crate::logger::log_dir().join("edits");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join(format!("{}-{}.json", std::process::id(), unique()));
    let text = match serde_json::to_string(req) {
        Ok(t) => t,
        Err(e) => return Outcome::NotStarted(e.to_string()),
    };
    if let Err(e) = std::fs::write(&file, text) {
        return Outcome::NotStarted(e.to_string());
    }
    let outcome = run_process(&exe, &file, stop, &mut progress);
    let _ = std::fs::remove_file(&file);
    if matches!(outcome, Outcome::Crashed(_) | Outcome::Stopped) {
        remove_leftovers(Path::new(&req.path), target);
    }
    outcome
}

fn unique() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    t * 1000 + N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 1000
}

fn run_process(exe: &PathBuf, file: &Path, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(&Step)) -> Outcome {
    let mut cmd = Command::new(exe);
    cmd.arg("--edit").arg(file);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Outcome::NotStarted(e.to_string()),
    };
    tie_to_rekko(&child);
    // The lines come on their own thread, so a stop is seen at once.
    let (tx, rx) = std::sync::mpsc::channel::<Line>();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(l) = serde_json::from_str::<Line>(&line) {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
            }
        });
    } else {
        drop(tx);
    }
    let mut end: Option<Outcome> = None;
    loop {
        if stop() {
            let _ = child.kill();
            let _ = child.wait();
            return Outcome::Stopped;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(Line::Progress(p)) => progress(&p),
            Ok(Line::Done { result }) => end = Some(Outcome::Done(result)),
            Ok(Line::Failed { error }) => end = Some(Outcome::Failed(error)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                // The output closed: the process is ending.
                match child.try_wait() {
                    Ok(Some(status)) => {
                        return end.unwrap_or_else(|| {
                            let text = exit_text(status.code());
                            log::warn!("editing process ended without a result: {text}");
                            Outcome::Crashed(text)
                        });
                    }
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
                    Err(e) => return end.unwrap_or_else(|| Outcome::Crashed(format!("The editing closed unexpectedly ({e})."))),
                }
            }
        }
    }
}

/// Ends the editing process with Rekko: it runs in a job object that
/// Windows closes when Rekko exits or crashes, so no copy goes on writing
/// a video in the background.
#[cfg(windows)]
fn tie_to_rekko(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // The job's handle (kept open for Rekko's whole life).
    static JOB: std::sync::OnceLock<Option<isize>> = std::sync::OnceLock::new();
    let job = JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .ok()?;
        Some(job.0 as isize)
    });
    if let Some(j) = job {
        if let Err(e) = unsafe { AssignProcessToJobObject(HANDLE(*j as *mut std::ffi::c_void), HANDLE(child.as_raw_handle())) } {
            log::warn!("the editing process isn't tied to Rekko: {e}");
        }
    }
}

#[cfg(not(windows))]
fn tie_to_rekko(_child: &std::process::Child) {}

/// `rekko --edit-selftest <folder>`: records a short clip, keeps its
/// details as a recording does, and makes its edited copy through the
/// editing process. For CI. Returns the exit code.
pub fn self_test(args: &[String]) -> i32 {
    match self_test_in(Path::new(args.first().map(String::as_str).unwrap_or("."))) {
        Ok(msg) => {
            println!("{msg}");
            0
        }
        Err(e) => {
            println!("edit self-test failed: {e}");
            1
        }
    }
}

fn self_test_in(dir: &Path) -> Result<String, String> {
    use crate::mf_writer::{self, pattern_frame, Mp4Writer, WriterConfig, AUDIO_RATE, HNS_PER_SEC};
    crate::recorder::ensure_com();
    mf_writer::mf_startup()?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("Self test.mp4");
    let _ = std::fs::remove_file(&path);
    let (w, h, fps) = (640u32, 360u32, 30u32);
    let cfg = WriterConfig {
        width: w,
        height: h,
        fps,
        bitrate: 2_000_000,
        audio_kbps: 0,
        audio: true,
        video: true,
        hardware: false,
        encoding: crate::formats::VideoFormat::Mp4.encoding(),
        tuned: false,
    };
    let mut wr = Mp4Writer::create(&path, &cfg)?;
    let per = (AUDIO_RATE / fps) as usize;
    for i in 0..4 * fps {
        wr.write_video(&pattern_frame(w, h, i)?, i as i64 * HNS_PER_SEC / fps as i64)?;
        wr.write_audio(&vec![0u8; per * 4])?;
    }
    let fragmented = wr.fragmented;
    wr.finish(None)?;
    if fragmented {
        crate::recorder::convert_to_regular(&path)?;
    }
    let duration = mf_writer::duration_ms(&path).ok_or("the clip has no length")?;
    let mut log = crate::events::EventLog::default();
    for t in (0..duration).step_by(100) {
        log.pointer(t, 0.3 + t as f32 / 20_000.0, 0.5, 0);
    }
    log.click(1500, 0.4, 0.5, false);
    crate::studio::save(&path, &crate::studio::details_of(&cfg, duration, false, log))?;
    let req = EditRequest {
        path: path.to_string_lossy().into_owned(),
        effects: serde_json::json!({ "autoZoom": true, "zoomLevel": 1.5, "cursorHighlight": true, "cursorStyle": "clicks" }),
        plan: serde_json::json!({ "export": "original", "finish": { "height": 0, "fps": 0, "boost": false } }),
        data_dir: dir.to_path_buf(),
        hardware: false,
    };
    let target = dir.join("Self test - Edited.mp4");
    let _ = std::fs::remove_file(&target);
    let mut steps = 0;
    match run(&req, Some(target.as_path()), &|| false, |_| steps += 1) {
        Outcome::Done(r) => {
            let made = mf_writer::duration_ms(Path::new(&r.path)).unwrap_or(0);
            if !Path::new(&r.path).is_file() || made == 0 {
                return Err(format!("no edited video at {}", r.path));
            }
            Ok(format!("edited copy made by the editing process: {} ({made} ms, {steps} progress lines)", r.path))
        }
        other => Err(format!("{other:?}")),
    }
}
