//! Editing a recording after it stops: cuts (silences, "redo last
//! sentence"), automatic zoom, shortcuts, subtitles, intro and outro, the
//! vertical Short, the chapter list and the subtitle file.
//!
//! The recording is decoded frame by frame and encoded again at a constant
//! frame rate. The edited video replaces the original only once it is
//! complete; if anything fails, the original stays as it was.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::cards::{self, Look};
use crate::compose::{self, Layout, Rgba};
use crate::edit_audio::{AudioCursor, AudioOut, Music, Pieces, PER_MS};
use crate::edit_plan::{self, At, Cue, Envelope, Timeline};
use crate::effects::Effects;
use crate::events::{BubbleAt, EventLog};
use crate::formats::VideoFormat;
use crate::keys;
use crate::mf_reader::{self, AudioIn, VideoIn};
use crate::mf_writer::{self, Mp4Writer, VideoFrame, WriterConfig, AUDIO_RATE, HNS_PER_SEC};
use crate::nv12::Matrix;
use crate::overlay;
use crate::paint::{self, Canvas, Yuv};
use crate::speech;
use crate::text::Fonts;
use crate::screen_watch::Change;
use crate::zoom::{Actions, Focus, FollowTrack, View, ZoomTrack};

/// Set to stop the editing in progress (the original is kept).
pub static CANCEL: AtomicBool = AtomicBool::new(false);
/// Stops the editing that runs now (only the queue resets it, before each
/// job, so a stop asked for just as a job starts is never lost).
pub static STOP_JOB: AtomicBool = AtomicBool::new(false);
/// True while a recording is being edited.
pub static BUSY: AtomicBool = AtomicBool::new(false);

/// A finished recording to edit.
pub struct Job {
    pub path: PathBuf,
    /// How the recording was encoded (size, frame rate, codecs).
    pub config: WriterConfig,
    pub duration_ms: u64,
    pub log: EventLog,
    pub effects: Effects,
    /// Where the speech model lives.
    pub data_dir: PathBuf,
    /// This program (it runs speech recognition in a copy of itself).
    pub exe: PathBuf,
    /// Made in Studio: a new file, the recording left as it is.
    pub studio: Option<StudioJob>,
}

/// What Studio adds to an editing.
pub struct StudioJob {
    /// The video to make (replaced if it is there).
    pub target: PathBuf,
    pub out: crate::studio::OutSize,
    /// The trim and the struck words, in recording time.
    pub cuts: Vec<(u64, u64)>,
    /// The part kept by the trim handles.
    pub trim: (u64, u64),
    /// Music under the whole video, and its level (0 to 1).
    pub bed: Option<(PathBuf, f32)>,
    /// The words already heard (recording time), if they match the language.
    pub words: Option<Vec<Vec<edit_plan::Timed>>>,
    /// The layout from each time on (recording time); empty keeps the
    /// recording's own.
    pub layouts: Vec<(u64, Layout)>,
    /// Pictures and videos shown over the recording.
    pub inserts: Vec<crate::studio::Insert>,
    /// Volume, parts made louder or silent, one side, voice clean-up.
    pub sound: crate::edit_audio::Sound,
}

/// What the editing made.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Edited {
    pub path: String,
    /// The video itself was edited (not only a chapter list written).
    pub edited: bool,
    pub size_bytes: u64,
    pub duration_ms: u64,
    pub short_path: Option<String>,
    pub chapters: Option<String>,
    pub chapters_path: Option<String>,
    pub subtitles_path: Option<String>,
    /// Subtitle files saved next to the video (Wizard), one per language.
    pub subtitle_files: Vec<String>,
    /// The best moments as Shorts (Wizard), in time order.
    pub short_paths: Vec<String>,
    /// Title, description and tags for YouTube (Wizard).
    pub youtube: Option<YouTube>,
    pub youtube_path: Option<String>,
    /// Things that didn't work while the rest did.
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YouTube {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
}

pub const CANCELLED: &str = "Editing was stopped. The recording was kept as it was.";

fn cancelled() -> Result<(), String> {
    if CANCEL.load(Ordering::Relaxed) || STOP_JOB.load(Ordering::Relaxed) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Recording".into())
}

fn sibling(path: &Path, name: String) -> PathBuf {
    path.with_file_name(name)
}

fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// Where an editing stands.
#[derive(Clone, Copy, Debug)]
pub struct Progress<'a> {
    /// The step being done, like "Writing subtitles".
    pub label: &'a str,
    /// What part of the step, like "Intro" (may be empty).
    pub detail: &'a str,
    /// The steps planned for this video, in order.
    pub steps: &'a [String],
    /// Index of `label` in `steps`.
    pub step: usize,
    /// 0 to 100 within the step.
    pub step_percent: u32,
    /// 0 to 100 for the whole editing.
    pub percent: u32,
}

/// The steps of an editing and the part of the whole (percent from, to)
/// each one takes.
#[derive(Default)]
struct Plan(Vec<(String, u32, u32)>);

impl Plan {
    fn names(&self) -> Vec<String> {
        self.0.iter().map(|s| s.0.clone()).collect()
    }

    /// The step called `label` and how far into it `percent` (of the whole) is.
    fn place(&self, label: &str, percent: u32) -> (usize, u32) {
        match self.0.iter().position(|s| s.0 == label) {
            Some(i) => {
                let (_, from, to) = self.0[i];
                let within = if to > from { (percent.clamp(from, to) - from) * 100 / (to - from) } else { 100 };
                (i, within)
            }
            None => (0, percent),
        }
    }
}

/// Runs the editing. `progress` hears each step, how far it is and how far
/// the whole editing is.
pub fn run(job: Job, mut progress: impl FnMut(&Progress)) -> Result<Edited, String> {
    crate::recorder::ensure_com();
    mf_writer::mf_startup()?;
    below_normal_priority();
    CANCEL.store(false, Ordering::Relaxed);
    BUSY.store(true, Ordering::Relaxed);
    let plan = std::cell::RefCell::new(Plan::default());
    let mut names: Vec<String> = Vec::new();
    let r = run_inner(&job, &plan, &mut |label, detail, percent| {
        let plan = plan.borrow();
        if names.len() != plan.0.len() {
            names = plan.names();
        }
        let (step, step_percent) = plan.place(label, percent);
        progress(&Progress { label, detail, steps: &names, step, step_percent, percent: percent.min(100) });
    });
    BUSY.store(false, Ordering::Relaxed);
    if let Err(e) = &r {
        log::warn!("editing {} failed: {e}", job.path.display());
    }
    r
}

/// Hears the whole recording (Studio's transcript): the words by sentence,
/// in recording time, "um"s included so they can be struck.
pub fn hear(job: &Job, progress: &mut dyn FnMut(u32, &str)) -> Result<Vec<Vec<edit_plan::Timed>>, String> {
    crate::recorder::ensure_com();
    mf_writer::mf_startup()?;
    let timeline = Timeline::new(job.duration_ms.max(1), &[], 0, 0);
    let vocab = crate::vocab::Vocab::parse(&job.effects.subtitle_words);
    listen(job, &timeline, &vocab, false, true, progress)
}

fn below_normal_priority() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // Editing runs in the background: a new recording comes first.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

type Report<'a> = dyn FnMut(&str, &str, u32) + 'a;

fn run_inner(job: &Job, plan: &std::cell::RefCell<Plan>, progress: &mut Report) -> Result<Edited, String> {
    let fx = &job.effects;
    let mut out = Edited { path: job.path.to_string_lossy().into_owned(), ..Default::default() };
    let dur = job.duration_ms.max(1);
    let wants_cuts = fx.remove_silences || fx.dead_time.is_on() || (fx.redo && !job.log.redos.is_empty());
    let studio = job.studio.as_ref();
    let edits = (fx.needs_edit(&job.log) || studio.is_some()) && job.config.video;
    // English is heard again (translated) for the subtitles written into the
    // video or for an English file.
    let burns_english = edits && fx.subtitles && fx.translates();
    let needs_english = burns_english || (fx.file_english() && !fx.speaks_english());
    let original = fx.auto_chapters
        || fx.youtube_text
        || (edits && (fx.cut_fillers || fx.cut_retakes || fx.auto_shorts || (fx.subtitles && !fx.translates())))
        || fx.file_spoken()
        || (fx.file_english() && fx.speaks_english());
    let listen_task = if fx.listens_first() { "Listening" } else { "Writing subtitles" };
    let listen_span = if needs_english { 20 } else { 30 };

    // The steps, so the person sees what comes and how far each one is.
    {
        let mut steps = Vec::new();
        if (wants_cuts || fx.has_outro() || fx.zoom_hears()) && job.config.audio {
            steps.push(("Finding silences".to_string(), 0, 10));
        }
        let mut at = 10;
        if original {
            steps.push((listen_task.to_string(), at, at + listen_span));
            at += listen_span;
        }
        if needs_english {
            steps.push(("Translating subtitles".to_string(), at, at + 25));
            at += 25;
        }
        if edits {
            steps.push(("Editing the video".to_string(), at, 100));
        }
        *plan.borrow_mut() = Plan(steps);
    }

    // 1. What to keep.
    let mut env = Vec::new();
    let mut has_audio = job.config.audio;
    // The outro waits for the last word, so the sound is read for it too.
    if (wants_cuts || fx.has_outro() || fx.zoom_hears()) && has_audio {
        progress("Finding silences", "", 0);
        let mut e = Envelope::new();
        let mut last = 0;
        has_audio = mf_reader::for_each_audio(&job.path, |pos, pcm| {
            cancelled()?;
            e.push(pcm);
            let pct = (pos * 1000 / AUDIO_RATE as u64 * 100 / dur).min(100) as u32;
            if pct != last {
                last = pct;
                progress("Finding silences", "", pct / 10);
            }
            Ok(())
        })?;
        env = e.finish();
    }
    let mut cuts = studio.map(|s| s.cuts.clone()).unwrap_or_default();
    if fx.redo {
        cuts.extend(edit_plan::redo_cuts(&env, &job.log.redos, dur));
    }
    if fx.remove_silences {
        if !has_audio || env.is_empty() {
            out.warnings.push("Silences weren't removed: the recording has no sound.".into());
        } else {
            let silences = edit_plan::silence_cuts(&env, &job.log.activity(), dur);
            let kept = Timeline::new(dur, &[cuts.as_slice(), silences.as_slice()].concat(), 0, 0).kept_ms();
            if kept < 1000.min(dur) {
                out.warnings.push("Silences weren't removed: almost nothing would be left.".into());
            } else {
                cuts.extend(silences);
            }
        }
    }
    // Dead time: still pauses cut, waits sped up (from the sound and what
    // changed on the screen).
    let mut speeds: Vec<(u64, u64, u32)> = Vec::new();
    if fx.dead_time.is_on() {
        let screen = job.log.watched_screen();
        let voice: &[f32] = if has_audio { &env } else { &[] };
        if voice.is_empty() && screen.is_none() {
            out.warnings.push("Dead time wasn't cut: the recording has no sound and its screen wasn't watched.".into());
        } else {
            let (dead, waits) = edit_plan::dead_time(voice, &job.log.activity(), screen, dur, fx.dead_time);
            let fast: Vec<(u64, u64, u32)> = waits.iter().map(|&(a, b)| (a, b, fx.dead_time.factor())).collect();
            let all: Vec<(u64, u64)> = [cuts.as_slice(), dead.as_slice()].concat();
            if Timeline::with_speeds(dur, &all, &fast, 0, 0).kept_ms() < 1000.min(dur) {
                out.warnings.push("Dead time wasn't cut: almost nothing would be left.".into());
            } else {
                cuts.extend(dead);
                speeds = fast;
            }
        }
    }
    let voice_spans = if fx.zoom_hears() && has_audio { edit_plan::voice_spans(&env) } else { Vec::new() };
    // With the outro, the picture dims slowly for 5 s after the last word;
    // what was recorded after that is left out.
    let last_voice = if fx.has_outro() && has_audio {
        // In Studio, the last word before the end of the trim.
        let upto = studio.map_or(env.len(), |s| ((s.trim.1 / edit_plan::STEP_MS) as usize).min(env.len()));
        edit_plan::last_voice_ms(&env[..upto])
    } else {
        None
    };
    if let Some(v) = last_voice {
        if v + edit_plan::END_FADE_MS < dur {
            cuts.push((v + edit_plan::END_FADE_MS, dur));
        }
    }
    let (card_ms, outro_ms) = (fx.intro_len_ms(), fx.outro_len_ms());
    let build = |cuts: &[(u64, u64)], warnings: &mut Vec<String>| {
        let mut timeline = Timeline::with_speeds(dur, cuts, &speeds, card_ms, outro_ms);
        if timeline.kept_ms() == 0 {
            warnings.push("Nothing was cut: the cuts would have removed everything.".into());
            timeline = Timeline::new(dur, &[], card_ms, outro_ms);
        }
        if fx.has_outro() {
            timeline = timeline.with_end_fade(last_voice);
        }
        timeline
    };
    let mut timeline = build(&cuts, &mut out.warnings);
    cancelled()?;

    // 2. What was said, in recording time. The "um"s and the chapters need
    // it before the cuts are final; translated subtitles listen again later.
    let vocab = crate::vocab::Vocab::parse(&fx.subtitle_words);
    let mut at = 10;
    let mut said: Option<Vec<Vec<edit_plan::Timed>>> = None;
    if let (true, Some(words)) = (original, studio.and_then(|s| s.words.clone())) {
        // Heard already in Studio: no need to listen again.
        said = Some(words);
        progress(listen_task, "", at + listen_span);
        at += listen_span;
    } else if original {
        let (task, span) = (listen_task, listen_span);
        match listen(job, &timeline, &vocab, false, fx.cut_fillers, &mut |p, d| progress(task, d, at + p * span / 100)) {
            Ok(w) => said = Some(w),
            Err(e) if e == CANCELLED => return Err(e),
            Err(e) => out.warnings.push(e),
        }
        at += span;
    }
    if edits && fx.cut_retakes {
        if let Some(w) = &said {
            let extra = crate::smart_edit::retake_cuts(w);
            if !extra.is_empty() {
                cuts.extend(extra);
                let mut ignore = Vec::new();
                let shorter = build(&cuts, &mut ignore);
                if ignore.is_empty() {
                    timeline = shorter;
                }
            }
        }
    }
    if edits && fx.cut_fillers {
        if let Some(w) = &said {
            let extra = crate::smart_edit::filler_cuts(&w.concat());
            if !extra.is_empty() {
                cuts.extend(extra);
                let mut ignore = Vec::new();
                let shorter = build(&cuts, &mut ignore);
                if ignore.is_empty() {
                    timeline = shorter;
                }
            }
        }
    }
    // Studio heard the "um"s too (to show them): they never go in the
    // subtitles.
    if studio.is_some_and(|s| s.words.is_some()) {
        if let Some(w) = said.take() {
            let kept: Vec<Vec<edit_plan::Timed>> = w
                .into_iter()
                .map(|seg| seg.into_iter().filter(|(_, _, t)| !crate::smart_edit::is_filler(t)).collect::<Vec<_>>())
                .filter(|seg| !seg.is_empty())
                .collect();
            said = Some(kept);
        }
    }

    // 3. Chapters (a text file; no editing needed for these alone).
    let marks: &[u64] = if fx.chapters { &job.log.chapters } else { &[] };
    let chapters = match &said {
        Some(w) if fx.auto_chapters => {
            let found = crate::smart_edit::chapters(&w.concat(), marks, &timeline, &vocab.terms);
            if found.is_none() && marks.is_empty() {
                out.warnings.push("No chapters: the video is short or keeps to one subject.".into());
            }
            found.or_else(|| (!marks.is_empty()).then(|| edit_plan::chapters_text(marks, &timeline)))
        }
        _ => (!marks.is_empty()).then(|| edit_plan::chapters_text(marks, &timeline)),
    };
    if let Some(text) = chapters {
        let p = sibling(&job.path, format!("{} chapters.txt", stem(&job.path)));
        match std::fs::write(&p, &text) {
            Ok(()) => out.chapters_path = Some(p.to_string_lossy().into_owned()),
            Err(e) => out.warnings.push(format!("Couldn't save the chapter list: {e}")),
        }
        out.chapters = Some(text);
    }

    // What was said, by sentence, on the final cut: for the best moments
    // and the YouTube copy.
    let spoken: Vec<crate::topics::Sentence> = match &said {
        Some(w) if (edits && fx.auto_shorts) || fx.youtube_text => {
            let placed: Vec<edit_plan::Timed> = w.iter().flat_map(|seg| timeline.words_to_output(seg)).collect();
            crate::topics::sentences(&placed)
        }
        _ => Vec::new(),
    };
    let mut moments = Vec::new();
    if edits && fx.auto_shorts && said.is_some() {
        let mut done: Vec<u64> = job.log.clicks.iter().map(|c| c.t).chain(job.log.typing.iter().map(|f| f.t)).filter_map(|t| timeline.to_output(t)).collect();
        done.sort_unstable();
        let content = (timeline.intro_ms, timeline.output_ms().saturating_sub(timeline.outro_ms));
        moments = crate::moments::pick(&spoken, &done, content.0, content.1, &vocab.terms);
        if moments.is_empty() {
            out.warnings.push("No Shorts were made: nothing was said in the video.".into());
        }
    }
    if fx.youtube_text {
        let parts: Vec<Vec<crate::topics::Sentence>> =
            moments.iter().map(|m| spoken.iter().filter(|s| s.start >= m.start && s.end <= m.end).cloned().collect()).collect();
        match crate::youtube::write(&spoken, out.chapters.as_deref(), &parts, &vocab.terms) {
            Some(copy) => {
                let p = sibling(&job.path, format!("{} YouTube.txt", stem(&job.path)));
                match std::fs::write(&p, copy.text()) {
                    Ok(()) => out.youtube_path = Some(p.to_string_lossy().into_owned()),
                    Err(e) => out.warnings.push(format!("Couldn't save the YouTube text: {e}")),
                }
                out.youtube = Some(YouTube { title: copy.title, description: copy.description, tags: copy.tags });
            }
            None if said.is_some() => out.warnings.push("No YouTube title: too little was said.".into()),
            None => {}
        }
    }

    // 4. English, when the subtitles or a file are in English.
    let mut english = None;
    if needs_english {
        cancelled()?;
        let r = listen(job, &timeline, &vocab, true, false, &mut |p, d| progress("Translating subtitles", d, at + p * 25 / 100));
        at += 25;
        match r {
            Ok(w) => english = Some(w),
            Err(e) if e == CANCELLED => return Err(e),
            Err(e) => out.warnings.push(e),
        }
    }
    let place = |w: &[Vec<edit_plan::Timed>]| -> Vec<Cue> {
        let placed: Vec<Vec<edit_plan::Timed>> = w.iter().map(|seg| timeline.words_to_output(seg)).collect();
        edit_plan::cues_from_words(&placed)
    };

    // 5. Subtitle files (Wizard), on the final cut, whether or not the
    // subtitles are written into the video.
    if fx.writes_subtitle_files() {
        let mut files: Vec<(String, Option<&Vec<Vec<edit_plan::Timed>>>)> = Vec::new();
        if fx.file_spoken() {
            files.push((subtitle_file_name(&stem(&job.path), fx.language()), said.as_ref()));
        }
        if fx.file_english() && !(fx.file_spoken() && fx.speaks_english()) {
            let words = if fx.speaks_english() { said.as_ref() } else { english.as_ref() };
            files.push((subtitle_file_name(&stem(&job.path), "en"), words));
        }
        for (name, words) in files {
            // A failed listen already left a warning.
            let Some(words) = words else { continue };
            let cues = place(words);
            if cues.is_empty() {
                out.warnings.push(format!("{name} wasn't saved: no words were heard."));
                continue;
            }
            let p = sibling(&job.path, name);
            match std::fs::write(&p, edit_plan::srt(&cues)) {
                Ok(()) => out.subtitle_files.push(p.to_string_lossy().into_owned()),
                Err(e) => out.warnings.push(format!("Couldn't save the subtitle file: {e}")),
            }
        }
    }

    if !edits {
        out.size_bytes = file_size(&job.path);
        out.duration_ms = dur;
        return Ok(out);
    }
    cancelled()?;

    // 6. Subtitles written into the video, on the final cut.
    let mut cues = Vec::new();
    if fx.subtitles {
        let words = if fx.translates() { english.take() } else { said.clone() };
        if let Some(w) = words {
            cues = place(&w);
        }
        // With subtitle files on, those are the files saved.
        if !cues.is_empty() && !fx.writes_subtitle_files() {
            let p = sibling(&job.path, format!("{}.srt", stem(&job.path)));
            match std::fs::write(&p, edit_plan::srt(&cues)) {
                Ok(()) => out.subtitles_path = Some(p.to_string_lossy().into_owned()),
                Err(e) => out.warnings.push(format!("Couldn't save the subtitle file: {e}")),
            }
        }
    }
    // The Shorts always have subtitles: the ones written into the video, or
    // else the words as said.
    let spoken_cues = if cues.is_empty() && !moments.is_empty() { said.as_deref().map(&place).unwrap_or_default() } else { Vec::new() };
    let short_cues = if cues.is_empty() { &spoken_cues } else { &cues };
    cancelled()?;

    // 7. The video (and the Shorts).
    let rendered = render(job, &timeline, &cues, &moments, short_cues, &voice_spans, &mut out.warnings, &mut |p, d| {
        progress("Editing the video", d, at + p * (100 - at) / 100)
    })?;
    out.edited = true;
    out.path = rendered.path.to_string_lossy().into_owned();
    out.size_bytes = file_size(&rendered.path);
    out.duration_ms = mf_writer::duration_ms(&rendered.path).unwrap_or(timeline.output_ms());
    out.short_path = rendered.short.map(|p| p.to_string_lossy().into_owned());
    out.short_paths = rendered.moments.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    Ok(out)
}

// ---------------------------------------------------------------------------
// Sound
// ---------------------------------------------------------------------------

impl Pieces for AudioIn {
    fn next_piece(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
        self.next()
    }
}

fn audio_cursor(path: &Path) -> Result<AudioCursor<AudioIn>, String> {
    Ok(AudioCursor::new(AudioIn::open(path)?))
}

/// The name of a subtitle file: "Video.fr.srt" (players and YouTube read the
/// language from it), or "Video.srt" when the language was found by itself.
fn subtitle_file_name(stem: &str, language: &str) -> String {
    if language == "auto" || language.is_empty() {
        format!("{stem}.srt")
    } else {
        format!("{stem}.{language}.srt")
    }
}

/// Speech recognition on the kept sound: the words heard, by sentence, in
/// recording time. `translate` writes them in English; `fillers` asks the
/// model to write the "um"s down too.
fn listen(
    job: &Job,
    timeline: &Timeline,
    vocab: &crate::vocab::Vocab,
    translate: bool,
    fillers: bool,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<Vec<Vec<edit_plan::Timed>>, String> {
    let what = if job.effects.subtitles || job.effects.writes_subtitle_files() { "No subtitles" } else { "Nothing was heard" };
    let model = speech::model_path(&job.data_dir);
    if !speech::model_ready(&model) {
        return Err(format!("{what}: the speech model isn't downloaded yet (get it in Studio)."));
    }
    if !job.config.audio {
        return Err(format!("{what}: the recording has no sound."));
    }
    let mut cursor = audio_cursor(&job.path)?;
    if !cursor.has_input() {
        return Err(format!("{what}: the recording has no sound."));
    }
    let mut mono = speech::Downmix::default();
    let mut piece = Vec::new();
    let kept = timeline.kept_source_ms().max(1);
    let mut done = 0;
    for k in &timeline.keeps {
        let mut src = k.src_start * PER_MS;
        let end = k.src_end * PER_MS;
        while src < end {
            cancelled()?;
            let n = (end - src).min(PER_MS * 1000);
            cursor.take(src, n as usize, &mut piece)?;
            mono.push(&piece);
            src += n;
            done += n / PER_MS;
            progress((done * 10 / kept) as u32, "Reading the sound");
        }
    }
    let file = std::env::temp_dir().join(format!("rekko-speech-{}-{}.f32", std::process::id(), chrono::Utc::now().timestamp_millis()));
    speech::write_audio(&file, &mono.out).map_err(|e| format!("{what}: couldn't save the sound ({e})."))?;
    drop(mono);
    let language = job.effects.language();
    // The hint shows the model the "um"s are wanted; only in the language
    // spoken, or it would guess the language from the hint.
    let filler_hint = (fillers && language != "auto").then(|| crate::smart_edit::filler_hint(language));
    let hint = match (filler_hint, vocab.prompt()) {
        (Some(f), Some(v)) => Some(format!("{f} {v}")),
        (Some(f), None) => Some(f.to_string()),
        (None, v) => v,
    };
    let said = speech::transcribe(&job.exe, &file, &model, language, hint.as_deref(), translate, &|| cancelled().is_err(), |p| {
        progress(10 + p * 90 / 100, if p == 0 { "Loading the speech model" } else { "Hearing the words" })
    });
    let _ = std::fs::remove_file(&file);
    cancelled()?;
    let said = said.map_err(|e| format!("{what}: {e}"))?;
    let at = |t: u64| timeline.kept_to_source(t.min(kept));
    Ok(said
        .into_iter()
        .map(|s| {
            let words = if s.words.is_empty() {
                edit_plan::spread_words(s.start, s.end, &s.text)
            } else {
                s.words.into_iter().map(|w| (w.start, w.end, w.text)).collect()
            };
            let words = vocab.apply_timed(&words);
            words.into_iter().map(|(a, b, t)| (at(a), at(b), t)).collect()
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------

/// The recording's frames, held until the next one is due.
struct Frames {
    input: VideoIn,
    cur: Vec<u8>,
    next: Vec<u8>,
    next_ts: Option<i64>,
}

impl Frames {
    fn open(path: &Path, w: usize, h: usize) -> Result<Self, String> {
        let mut input = VideoIn::open(path, w, h)?;
        let mut cur = Vec::new();
        if input.next(&mut cur)?.is_none() {
            return Err("the recording has no pictures".into());
        }
        let mut next = Vec::new();
        let next_ts = input.next(&mut next)?;
        Ok(Frames { input, cur, next, next_ts })
    }

    /// Opened at `hns` (from the key frame before it).
    fn open_at(path: &Path, w: usize, h: usize, hns: i64) -> Result<Self, String> {
        let mut input = VideoIn::open(path, w, h)?;
        if hns > 0 {
            input.seek(hns)?;
        }
        let mut cur = Vec::new();
        if input.next(&mut cur)?.is_none() {
            return Err("the video has no pictures".into());
        }
        let mut next = Vec::new();
        let next_ts = input.next(&mut next)?;
        Ok(Frames { input, cur, next, next_ts })
    }

    /// The frame showing at `hns`.
    fn at(&mut self, hns: i64) -> Result<&[u8], String> {
        while let Some(t) = self.next_ts {
            if t > hns {
                break;
            }
            std::mem::swap(&mut self.cur, &mut self.next);
            self.next_ts = self.input.next(&mut self.next)?;
        }
        Ok(&self.cur)
    }
}

/// Copies the square `b` of an NV12 frame and makes a tile of side `d` from
/// it: round, or the portrait frame of a silhouette.
fn bubble_tile(src: &[u8], w: usize, h: usize, b: &BubbleAt, d: usize, silhouette: bool) -> Option<overlay::Tile> {
    let s = b.d;
    if s < 2 || s % 2 != 0 || b.x % 2 != 0 || b.y % 2 != 0 || b.x + s > w || b.y + s > h || src.len() < w * h * 3 / 2 {
        return None;
    }
    let mut sq = vec![0u8; s * s * 3 / 2];
    for r in 0..s {
        sq[r * s..][..s].copy_from_slice(&src[(b.y + r) * w + b.x..][..s]);
    }
    for r in 0..s / 2 {
        sq[s * s + r * s..][..s].copy_from_slice(&src[w * h + (b.y / 2 + r) * w + b.x..][..s]);
    }
    overlay::tile_from_nv12(&sq, s, s, d & !1, false).map(|t| if silhouette { t.portrait() } else { t })
}

/// Size of the vertical video for a `w × h` recording.
pub fn short_size(h: usize) -> (usize, usize) {
    crate::studio::short_size(h)
}

/// The part of the recording the Short shows at a moment: x, y, width,
/// height in pixels of the recording.
fn short_crop(w: usize, h: usize, layout: Layout, follow: &FollowTrack, t: f64) -> (f32, f32, f32, f32) {
    let want = h as f32 * 9.0 / 16.0;
    if layout == Layout::Screen && (w as f32) > want {
        let (left, width) = follow.at(t);
        (left * w as f32, 0.0, width * w as f32, h as f32)
    } else {
        let (sw, sh) = short_size(h);
        paint::cover_crop(w, h, sw, sh)
    }
}

/// Where the bubble goes in the Short so it is never cut: pushed sideways
/// into the part shown. None when it is already fully in view.
fn short_bubble(b: &BubbleAt, crop: (f32, f32, f32, f32), scale: f32) -> Option<(usize, usize, usize)> {
    let (x, d) = (b.x as f32, b.d as f32);
    if x >= crop.0 && x + d <= crop.0 + crop.2 {
        return None;
    }
    let bx = (x - crop.0).clamp(0.0, (crop.2 - d).max(0.0));
    let by = b.y as f32 - crop.1;
    let even = |v: f32| (v.max(0.0).round() as usize) & !1;
    Some((even(bx * scale), even(by * scale), even(d * scale).max(2)))
}

/// Things drawn over the picture: shortcuts and the subtitle.
struct Captions<'a> {
    fonts: Option<&'a Fonts>,
    keys: Option<&'a [(u64, String)]>,
    cues: &'a [Cue],
}

impl Captions<'_> {
    fn draw(&self, canvas: &mut Canvas, src_ms: Option<u64>, out_ms: u64, m: Matrix) {
        let Some(fonts) = self.fonts else { return };
        if let (Some(log), Some(t)) = (self.keys, src_ms) {
            if let Some((text, age)) = keys::feed_at(log, t, compose::KEY_SHOW_MS) {
                compose::draw_keys(canvas, fonts, &text, age, !self.cues.is_empty(), m);
            }
        }
        if let Some(cue) = edit_plan::cue_at(self.cues, out_ms) {
            compose::draw_subtitle(canvas, fonts, &cue.lines.join("\n"), edit_plan::word_at(cue, out_ms), m);
        }
    }
}

struct Rendered {
    path: PathBuf,
    short: Option<PathBuf>,
    moments: Vec<PathBuf>,
}

/// The bitrate of a video made again from a recording at `bitrate`: half
/// as much again, so the second compression keeps what the first kept.
pub(crate) fn reencode_bitrate(bitrate: u32) -> u32 {
    (bitrate as u64 * 3 / 2).min(80_000_000) as u32
}

/// The writer settings of a vertical video of `sw × sh` made from `cfg`:
/// always MP4, with a bitrate that keeps it sharp.
fn short_config(cfg: WriterConfig, sw: usize, sh: usize) -> WriterConfig {
    let mut sc = cfg;
    sc.width = sw as u32;
    sc.height = sh as u32;
    sc.encoding = VideoFormat::Mp4.encoding();
    let area = (sw * sh) as f64 / (cfg.width as f64 * cfg.height as f64).max(1.0);
    sc.bitrate = ((cfg.bitrate as f64 * area * 1.3) as u32).max(2_500_000);
    sc
}

/// A Short of one of the best moments, being written.
struct Clip {
    start: u64,
    end: u64,
    /// Its number, from 1.
    n: usize,
    still: bool,
    out: Option<Output>,
    /// The frame of the edited video it starts at, once started.
    first: Option<u64>,
    frames: u64,
    /// Sound frames written so far, and all it will have.
    sound: u64,
    sound_total: u64,
}

/// A soft, dark copy of the whole frame filling the Short, behind a screen
/// that doesn't fill it.
fn blurred_backdrop(buf: &mut [u8], (sw, sh): (usize, usize), cur: &[u8], (w, h): (usize, usize), m: Matrix) {
    let (tw, th) = (((sw / 12) & !1).max(2), ((sh / 12) & !1).max(2));
    let mut tiny = vec![0u8; tw * th * 3 / 2];
    if let Some(mut t) = Canvas::new(&mut tiny, tw, th) {
        t.draw_frame(cur, w, h, paint::cover_crop(w, h, sw, sh), 0, 0, tw, th, false);
    }
    if let Some(mut c) = Canvas::new(buf, sw, sh) {
        c.draw_frame(&tiny, tw, th, (0.0, 0.0, tw as f32, th as f32), 0, 0, sw, sh, false);
    }
    dim_to_backdrop(buf, sw, sh, 0.55, m, compose::BACKDROP);
}

/// One frame of a moment's Short: the camera on top, the screen below
/// following what happens (or all of it when still), or the camera alone
/// filling it when the recording shows only the camera.
#[allow(clippy::too_many_arguments)]
fn moment_frame(
    buf: &mut [u8],
    (sw, sh): (usize, usize),
    cur: &[u8],
    (w, h): (usize, usize),
    layout: Layout,
    st: &crate::moments::Stack,
    left_top: (f32, f32),
    bubble: Option<&BubbleAt>,
    silhouette: bool,
    m: Matrix,
) {
    if layout != Layout::Screen {
        if let Some(mut c) = Canvas::new(buf, sw, sh) {
            c.draw_frame(cur, w, h, paint::cover_crop(w, h, sw, sh), 0, 0, sw, sh, false);
        }
        return;
    }
    let (x, y, dw, dh) = st.screen;
    if st.still {
        blurred_backdrop(buf, (sw, sh), cur, (w, h), m);
        if let Some(mut c) = Canvas::new(buf, sw, sh) {
            c.draw_frame(cur, w, h, (0.0, 0.0, w as f32, h as f32), x, y, dw, dh, false);
        }
    } else if let Some(mut c) = Canvas::new(buf, sw, sh) {
        if st.band > 0 {
            c.fill_rect(0, 0, sw as i64, st.band as i64, paint::Yuv::rgb(m, compose::BACKDROP.0, compose::BACKDROP.1, compose::BACKDROP.2));
        }
        c.draw_frame(cur, w, h, (left_top.0, left_top.1, st.crop.0, st.crop.1), x, y, dw, dh, false);
    }
    if let (Some(b), Some((cx, cy, d))) = (bubble, st.camera) {
        if let Some(t) = bubble_tile(cur, w, h, b, d, silhouette) {
            overlay::composite(buf, sw, sh, &t, cx, cy);
        }
    }
}

/// A writer for an edited file, removed again if it isn't finished.
struct Output {
    writer: Option<Mp4Writer>,
    tmp: PathBuf,
}

impl Output {
    fn create(tmp: PathBuf, cfg: &WriterConfig) -> Result<Self, String> {
        let _ = std::fs::remove_file(&tmp);
        // Written in one go, so a regular file: nothing to convert at the end.
        Ok(Output { writer: Some(Mp4Writer::create_regular(&tmp, cfg)?), tmp })
    }

    fn writer(&mut self) -> &mut Mp4Writer {
        self.writer.as_mut().expect("writer open")
    }

    /// Finishes the file and makes it a regular MP4.
    fn finish(mut self, end: i64) -> Result<PathBuf, String> {
        let w = self.writer.take().expect("writer open");
        let fragmented = w.fragmented;
        w.finish(Some(end))?;
        if fragmented {
            crate::recorder::convert_to_regular(&self.tmp)?;
        }
        Ok(std::mem::take(&mut self.tmp))
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Some(w) = self.writer.take() {
            let _ = w.finish(None);
        }
        if !self.tmp.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// Blends the last picture before a cut into the pictures after it, over
/// `edit_plan::CROSSFADE_MS`, so a cut reads as a quick dissolve.
#[derive(Default)]
struct Fade {
    last: Vec<u8>,
    held: Vec<u8>,
    k: Option<f32>,
}

impl Fade {
    /// Before each frame of the recording: `since_cut` from the timeline.
    fn begin(&mut self, since_cut: Option<f64>, frame_ms: f64) {
        self.k = None;
        let Some(t) = since_cut else { return };
        if t < frame_ms && !self.last.is_empty() {
            std::mem::swap(&mut self.held, &mut self.last);
        }
        let len = edit_plan::CROSSFADE_MS as f64;
        if t < len && !self.held.is_empty() {
            self.k = Some(((t + frame_ms) / (len + frame_ms)) as f32);
        }
    }

    /// The finished frame: blended if a cut was just passed, then remembered.
    fn end(&mut self, buf: &mut [u8]) {
        if let Some(k) = self.k {
            if self.held.len() == buf.len() {
                blend(buf, &self.held, k);
            }
        }
        self.last.clear();
        self.last.extend_from_slice(buf);
    }
}

/// Moves an NV12 frame `dim` (0 to 1) of the way to the outro's colour, so
/// the end of the video goes dark slowly and meets the outro without a jump.
fn dim_to_backdrop(buf: &mut [u8], w: usize, h: usize, dim: f32, m: Matrix, (r, g, b): (u8, u8, u8)) {
    if dim <= 0.0 {
        return;
    }
    let [y, u, v] = crate::nv12::rgb_to_yuv(m, r, g, b);
    let k = (dim.clamp(0.0, 1.0) * 256.0) as u32;
    let (luma, chroma) = buf.split_at_mut((w * h).min(buf.len()));
    for p in luma {
        *p = ((*p as u32 * (256 - k) + y as u32 * k) >> 8) as u8;
    }
    for (i, p) in chroma.iter_mut().enumerate() {
        let to = if i % 2 == 0 { u } else { v };
        *p = ((*p as u32 * (256 - k) + to as u32 * k) >> 8) as u8;
    }
}

/// A frame of `out` size, painted by `paint` at the recording's size `src`
/// (in `scratch`, then scaled) when the two differ.
fn sized_frame(out: (usize, usize), src: (usize, usize), scratch: &mut [u8], paint: impl FnOnce(&mut [u8])) -> Result<VideoFrame, String> {
    if out == src {
        return VideoFrame::filled(out.0 as u32, out.1 as u32, paint);
    }
    paint(scratch);
    VideoFrame::filled(out.0 as u32, out.1 as u32, |buf| {
        if let Some(mut c) = Canvas::new(buf, out.0, out.1) {
            c.draw_frame(scratch, src.0, src.1, (0.0, 0.0, src.0 as f32, src.1 as f32), 0, 0, out.0, out.1, false);
        }
    })
}

/// `dst` becomes `from` × (1 − k) + `dst` × k, byte by byte (fine for NV12).
fn blend(dst: &mut [u8], from: &[u8], k: f32) {
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    for (d, f) in dst.iter_mut().zip(from) {
        *d = ((*f as u32 * (256 - k) + *d as u32 * k) >> 8) as u8;
    }
}

/// The cursor highlight drawn by Studio, from the mouse saved while
/// recording.
struct Pointer {
    color: (u8, u8, u8),
    circle: bool,
    ripples: bool,
}

impl Pointer {
    /// At `s` (recording time) into `canvas`, where the screen is at `rect`
    /// showing the part `crop` of the `(w, h)` recording.
    #[allow(clippy::too_many_arguments)]
    fn draw(&self, canvas: &mut Canvas, log: &EventLog, s: u64, rect: (usize, usize, usize, usize), crop: (f32, f32, f32, f32), (w, h): (usize, usize), m: Matrix) {
        // As big as it was on the screen, times the zoom.
        let unit = compose::unit(w, h);
        if self.ripples {
            for c in log.clicks_since(s.saturating_sub(compose::RIPPLE_MS), s) {
                if let Some((x, y, k)) = compose::map_point(rect, crop, c.x * w as f32, c.y * h as f32) {
                    let size = unit * k.clamp(0.3, 4.0);
                    compose::draw_ripple(canvas, x, y, s - c.t, size, c.right, self.color, m);
                }
            }
        }
        if self.circle {
            if let Some((x, y)) = log.mouse_at(s) {
                if let Some((fx, fy, k)) = compose::map_point(rect, crop, x * w as f32, y * h as f32) {
                    let size = unit * k.clamp(0.3, 4.0);
                    compose::draw_halo(canvas, fx, fy, size, self.color, m);
                }
            }
        }
    }
}

/// A picture or video put on the video track, ready to draw.
enum InsertArt {
    Image(std::rc::Rc<Picture>),
    Video { frames: Frames, w: usize, h: usize },
    /// It couldn't be opened (a warning says so).
    Missing,
}

/// What the video track shows over the recording at a moment.
enum Shown {
    Image(std::rc::Rc<Picture>),
    Frame { data: Vec<u8>, w: usize, h: usize },
}

impl Shown {
    /// Over the whole `bw × bh` frame: fitted in it on the backdrop.
    fn draw(&self, buf: &mut [u8], bw: usize, bh: usize, m: Matrix) {
        let Some(mut c) = Canvas::new(buf, bw, bh) else { return };
        c.clear(Yuv::rgb(m, compose::BACKDROP.0, compose::BACKDROP.1, compose::BACKDROP.2));
        match self {
            Shown::Image(pic) => {
                let (x, y, dw, dh) = paint::fit_box(pic.img.w, pic.img.h, 0, 0, bw, bh);
                if dw >= 2 && dh >= 2 {
                    let mut sized = pic.sized.borrow_mut();
                    if !sized.iter().any(|s| (s.w, s.h) == (dw, dh)) {
                        sized.push(compose::resize_rgba(&pic.img, dw, dh));
                    }
                    if let Some(f) = sized.iter().find(|s| (s.w, s.h) == (dw, dh)) {
                        c.rgba(x as i64, y as i64, &f.data, dw, dh, m, 1.0);
                    }
                }
            }
            Shown::Frame { data, w, h } => {
                let (x, y, dw, dh) = paint::fit_box(*w, *h, 0, 0, bw, bh);
                c.draw_frame(data, *w, *h, (0.0, 0.0, *w as f32, *h as f32), x, y, dw, dh, false);
            }
        }
    }
}

/// A picture on the video track, and its copies at the sizes drawn.
struct Picture {
    img: Rgba,
    sized: std::cell::RefCell<Vec<Rgba>>,
}

/// The inserts of a Studio video.
struct Inserts {
    list: Vec<crate::studio::Insert>,
    art: Vec<InsertArt>,
    now: Option<std::rc::Rc<Shown>>,
}

impl Inserts {
    fn load(list: &[crate::studio::Insert], warnings: &mut Vec<String>) -> Inserts {
        use crate::studio::InsertKind;
        let art = list
            .iter()
            .map(|i| {
                let path = Path::new(&i.path);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let r = match i.kind {
                    InsertKind::Image => {
                        load_picture(path).map(|img| InsertArt::Image(std::rc::Rc::new(Picture { img, sized: Default::default() })))
                    }
                    InsertKind::Video => mf_reader::probe(path).and_then(|p| {
                        let (w, h) = (p.width as usize & !1, p.height as usize & !1);
                        Frames::open_at(path, w, h, (i.from_ms * 10_000) as i64).map(|frames| InsertArt::Video { frames, w, h })
                    }),
                };
                r.unwrap_or_else(|e| {
                    warnings.push(format!("{name} was left out of the video: {e}"));
                    InsertArt::Missing
                })
            })
            .collect();
        Inserts { list: list.to_vec(), art, now: None }
    }

    /// What shows at `s` (recording time), read on.
    fn frame(&mut self, s: u64) -> Result<Option<std::rc::Rc<Shown>>, String> {
        self.now = match crate::studio::insert_at(&self.list, s) {
            None => None,
            Some((k, off)) => match &mut self.art[k] {
                InsertArt::Missing => None,
                InsertArt::Image(pic) => match &self.now {
                    Some(n) if matches!(n.as_ref(), Shown::Image(p) if std::rc::Rc::ptr_eq(p, pic)) => self.now.clone(),
                    _ => Some(std::rc::Rc::new(Shown::Image(pic.clone()))),
                },
                InsertArt::Video { frames, w, h } => {
                    let at = ((self.list[k].from_ms + off) * 10_000) as i64;
                    let f = frames.at(at)?;
                    Some(std::rc::Rc::new(Shown::Frame { data: f[..*w * *h * 3 / 2].to_vec(), w: *w, h: *h }))
                }
            },
        };
        Ok(self.now.clone())
    }

    /// What `frame` found last (for a second video made at the same time).
    fn current(&self) -> Option<std::rc::Rc<Shown>> {
        self.now.clone()
    }
}

/// A PNG or JPEG picture to show in the video (at most 4096 pixels a side).
fn load_picture(path: &Path) -> Result<Rgba, String> {
    if !path.is_file() {
        return Err("its file wasn't found".into());
    }
    let img = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|_| "it isn't a PNG or JPEG picture Rekko can read".to_string())?;
    let img = if img.width() > 4096 || img.height() > 4096 { img.resize(4096, 4096, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    Ok(Rgba { w: rgba.width() as usize, h: rgba.height() as usize, data: rgba.into_raw() })
}

/// One card's backdrop and logo at one size.
struct CardArt {
    backdrop: Vec<u8>,
    logo: Option<Rgba>,
}

/// The first picture of the edited video, for the Video look's intro.
fn first_picture(path: &Path, timeline: &Timeline, w: usize, h: usize) -> Option<Vec<u8>> {
    let start = timeline.keeps.first().map_or(0, |k| k.src_start);
    let mut frames = Frames::open(path, w, h).ok()?;
    frames.at((start * 10_000) as i64).ok().map(|f| f[..w * h * 3 / 2].to_vec())
}

/// The start of a music file (`max_ms` of it), as 48 kHz stereo.
fn load_music(path: &Path, max_ms: u64) -> Result<Vec<i16>, String> {
    if !path.is_file() {
        return Err("The music was left out: its file wasn't found.".into());
    }
    let want = (max_ms * AUDIO_RATE as u64 / 1000) as usize * 2;
    let mut pcm = Vec::with_capacity(want);
    const ENOUGH: &str = "enough music";
    let read = mf_reader::for_each_audio(path, |_, piece| {
        pcm.extend_from_slice(piece);
        if pcm.len() >= want {
            Err(ENOUGH.into())
        } else {
            Ok(())
        }
    });
    match read {
        Ok(true) => {}
        Err(e) if e == ENOUGH => {}
        Ok(false) => return Err("The music was left out: the file has no sound Rekko can read.".into()),
        Err(e) => return Err(format!("The music was left out: {e}")),
    }
    pcm.truncate(want);
    Ok(pcm)
}

#[allow(clippy::too_many_arguments)]
fn render(
    job: &Job,
    timeline: &Timeline,
    cues: &[Cue],
    moments: &[crate::moments::Moment],
    short_cues: &[Cue],
    voice: &[(u64, u64)],
    warnings: &mut Vec<String>,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<Rendered, String> {
    let fx = &job.effects;
    // The edited copy is made from the recording's pictures, already
    // compressed once: at the recording's own bitrate the second pass blurs
    // text and dulls colours, so it gets more.
    let cfg = WriterConfig { bitrate: reencode_bitrate(job.config.bitrate), ..job.config };
    let (w, h) = (cfg.width as usize, cfg.height as usize);
    if w < 2 || h < 2 || w % 2 != 0 || h % 2 != 0 {
        return Err(format!("unexpected video size {w}×{h}"));
    }
    let studio = job.studio.as_ref();
    let fps = studio.map_or(cfg.fps, |s| s.out.fps).clamp(1, 240) as u64;
    let vertical = studio.is_some_and(|s| s.out.vertical);
    // The wide video's size (Studio can make it smaller than the recording).
    let (ow, oh) = match studio {
        Some(s) if !vertical => (s.out.width as usize & !1, s.out.height as usize & !1),
        _ => (w, h),
    };
    if ow < 2 || oh < 2 {
        return Err(format!("unexpected export size {ow}×{oh}"));
    }
    let wants_short = fx.short_export || vertical;
    let m = Matrix::for_height(h as u32);
    let fonts = Fonts::system();
    // In Studio the shortcuts are always drawn by the editing (none were
    // drawn while recording).
    let keys_edit = fx.keys_in_edit() || (studio.is_some() && fx.keystrokes);
    if fonts.is_none() && (fx.subtitles || keys_edit || fx.has_cards()) {
        warnings.push("No font was found, so text was left out of the video.".into());
    }
    let fonts = fonts.as_deref();
    let log = &job.log;

    // Zoom and the Short's path follow the video as cut, so they glide across
    // a cut instead of jumping to where they were in the recording.
    let out_dur = timeline.output_ms();
    let to_out = |pts: &[Focus]| -> Vec<Focus> {
        pts.iter().filter_map(|f| timeline.to_output(f.t).map(|t| Focus { t, ..*f })).collect()
    };
    let moves = to_out(&log.moves);
    let zoom = if fx.auto_zoom {
        let (clicks, typing) = log.zoom_actions();
        let (clicks, typing) = (to_out(&clicks), to_out(&typing));
        let screen: Vec<Change> = log.screen_changes().into_iter().filter_map(|c| timeline.to_output(c.t).map(|t| Change { t, ..c })).collect();
        let times = |v: &[u64]| -> Vec<u64> { v.iter().filter_map(|&t| timeline.to_output(t)).collect() };
        let (wheel, enters) = (times(&log.wheel), times(&log.enters));
        let voice: Vec<(u64, u64)> = voice
            .iter()
            .map(|&(a, b)| (timeline.to_output_clamped(a), timeline.to_output_clamped(b)))
            .filter(|(a, b)| b > a)
            .collect();
        let actions = Actions { clicks: &clicks, typing: &typing, moves: &moves, screen: &screen, wheel: &wheel, enters: &enters, voice: &voice };
        ZoomTrack::build_with(actions, out_dur, fx.zoom_options())
    } else {
        ZoomTrack::none()
    };
    let (sw, sh) = short_size(h);
    let follow = FollowTrack::build(&moves, out_dur, (h as f32 * 9.0 / 16.0 / w as f32).min(1.0));

    // The best moments' Shorts: their layout with and without the camera,
    // and windows that follow the mouse across and down.
    let spx = compose::subtitle_px(sw, sh);
    let stacks = [false, true].map(|camera| crate::moments::stack(w, h, sw, sh, camera, false, spx));
    let still_stacks = [false, true].map(|camera| crate::moments::stack(w, h, sw, sh, camera, true, spx));
    let moves_y: Vec<Focus> = moves.iter().map(|f| Focus { x: f.y, ..*f }).collect();
    let tracks: Vec<(FollowTrack, FollowTrack)> = if moments.is_empty() {
        Vec::new()
    } else {
        stacks
            .iter()
            .map(|st| (FollowTrack::build(&moves, out_dur, st.crop.0 / w as f32), FollowTrack::build(&moves_y, out_dur, st.crop.1 / h as f32)))
            .collect()
    };
    let points: Vec<(u64, f32, f32)> = moves.iter().map(|f| (f.t, f.x, f.y)).collect();
    let mut done: Vec<u64> =
        log.clicks.iter().map(|c| c.t).chain(log.typing.iter().map(|f| f.t)).filter_map(|t| timeline.to_output(t)).collect();
    done.sort_unstable();
    let mut clips: Vec<Clip> = moments
        .iter()
        .enumerate()
        .map(|(i, mo)| {
            let frames = ((mo.end - mo.start) * fps).div_ceil(1000);
            Clip {
                start: mo.start,
                end: mo.end,
                n: i + 1,
                still: crate::moments::is_still(&points, &done, mo.start, mo.end),
                out: None,
                first: None,
                frames: 0,
                sound: 0,
                sound_total: frames * AUDIO_RATE as u64 / fps,
            }
        })
        .collect();
    let clip_cfg = short_config(cfg, sw, sh);
    let mut clip_paths: Vec<PathBuf> = Vec::new();

    let logo = if fx.has_cards() && !fx.intro_logo.trim().is_empty() {
        match compose::load_logo(Path::new(fx.intro_logo.trim())) {
            Ok(l) => Some(l),
            Err(e) => {
                warnings.push(e);
                None
            }
        }
    } else {
        None
    };
    // The cards: a backdrop and a fitted logo for each card and size, made
    // once. The Video look blurs the first picture behind the intro and the
    // last one behind the outro (that one is made when the outro starts).
    let style = cards::Style::from_effects(fx);
    let (intro_text, outro_text) = (cards::Text::intro(fx), cards::Text::outro(fx));
    let sm = Matrix::for_height(sh as u32);
    let dim_color = style.dim_color();
    let make_card = |text: &cards::Text, still: Option<(&[u8], usize, usize)>, cw: usize, ch: usize, cm: Matrix| -> CardArt {
        let (bw, bh) = cards::logo_box(cw, ch, &style, text.end_screen);
        CardArt { backdrop: cards::backdrop(&style, still, cw, ch, cm), logo: logo.as_ref().map(|l| l.fit(bw, bh)) }
    };
    let first = if style.look == Look::Video && timeline.intro_ms > 0 { first_picture(&job.path, timeline, w, h) } else { None };
    let still = first.as_deref().map(|f| (f, w, h));
    let intro_main = (timeline.intro_ms > 0).then(|| make_card(&intro_text, still, w, h, m));
    let intro_short = (timeline.intro_ms > 0 && wants_short).then(|| make_card(&intro_text, still, sw, sh, sm));
    let (mut outro_main, mut outro_short): (Option<CardArt>, Option<CardArt>) = (None, None);
    let keep_last = style.look == Look::Video && timeline.outro_ms > 0;
    let mut last_picture: Vec<u8> = Vec::new();

    let captions = Captions { fonts, keys: keys_edit.then_some(log.shortcuts.as_slice()), cues };

    // Studio: the layouts set on the timeline, the cursor highlight and
    // what was put on the video track.
    let studio_layouts: &[(u64, Layout)] = studio.map_or(&[], |s| s.layouts.as_slice());
    let layout_of = |s: u64| -> (Layout, bool) {
        let recorded = log.layout_at(s);
        if recorded != Layout::Screen || studio_layouts.is_empty() || log.bubble_at_time(s).is_none() {
            return (recorded, false);
        }
        let want = studio_layouts.iter().filter(|l| l.0 <= s).max_by_key(|l| l.0).map(|l| l.1).unwrap_or_default();
        (want, want != Layout::Screen)
    };
    let pointer = (studio.is_some() && fx.cursor_highlight && !log.moves.is_empty()).then(|| Pointer {
        color: fx.cursor_rgb(),
        circle: fx.cursor_circle(),
        ripples: fx.click_ripples(),
    });
    let smooth_cursor = fx.smooth_cursor && !log.pointer.is_empty() && !log.pointer_shapes.is_empty();
    let mut inserts = Inserts::load(studio.map_or(&[], |s| s.inserts.as_slice()), warnings);

    let base = stem(&job.path);
    let mut main_cfg = cfg;
    if let Some(st) = studio {
        main_cfg.width = ow as u32;
        main_cfg.height = oh as u32;
        main_cfg.fps = fps as u32;
        main_cfg.bitrate = st.out.bitrate;
        main_cfg.audio_kbps = st.out.audio_kbps;
        main_cfg.encoding = VideoFormat::Mp4.encoding();
    }
    main_cfg.tuned = fx.screen_tuned;
    let ext = main_cfg.encoding.ext;
    // Studio writes "<name>.editing.mp4" next to the video it makes.
    let studio_tmp = studio.map(|st| st.target.with_file_name(format!("{}.editing.mp4", stem(&st.target))));
    let mut main = match &studio_tmp {
        _ if vertical => None,
        Some(tmp) => Some(Output::create(tmp.clone(), &main_cfg)?),
        None => Some(Output::create(sibling(&job.path, format!("{base}.editing.{ext}")), &main_cfg)?),
    };
    // A smaller wide video (Studio) is drawn at the recording's size first,
    // then scaled.
    let mut scratch: Vec<u8> = if (ow, oh) != (w, h) { vec![0u8; w * h * 3 / 2] } else { Vec::new() };
    let mut short = if vertical {
        let mut sc = short_config(cfg, sw, sh);
        if let Some(st) = studio {
            sc.fps = fps as u32;
            sc.bitrate = st.out.bitrate;
            sc.audio_kbps = st.out.audio_kbps;
        }
        Some(Output::create(studio_tmp.clone().ok_or("no file to make")?, &sc)?)
    } else if fx.short_export {
        let sc = short_config(cfg, sw, sh);
        match Output::create(sibling(&job.path, format!("{base} (Short).editing.mp4")), &sc) {
            Ok(o) => Some(o),
            Err(e) => {
                warnings.push(format!("The vertical video couldn't be made: {e}"));
                None
            }
        }
    } else {
        None
    };

    let mut frames = Frames::open(&job.path, w, h)?;
    let has_audio = cfg.audio;
    let music = match fx.music() {
        Some(_) if timeline.intro_ms + timeline.outro_ms == 0 => None,
        Some(_) if !has_audio => {
            warnings.push("The music was left out: the video has no sound.".into());
            None
        }
        Some((p, gain)) => match load_music(Path::new(p), timeline.intro_ms.max(timeline.outro_ms) + 500) {
            Ok(pcm) => Some(Music { pcm, gain }),
            Err(e) => {
                warnings.push(e);
                None
            }
        },
        None => None,
    };
    let bed = match studio.and_then(|s| s.bed.as_ref()) {
        Some(_) if !has_audio => {
            warnings.push("The background music was left out: the video has no sound.".into());
            None
        }
        // About four minutes, played again for longer videos.
        Some((p, gain)) => match load_music(p, 240_000.min(timeline.output_ms() + 1000)) {
            Ok(pcm) => Some(crate::edit_audio::Bed { pcm, gain: *gain }),
            Err(e) => {
                warnings.push(e.replace("The music", "The background music"));
                None
            }
        },
        None => None,
    };
    let mut audio =
        AudioOut::new(timeline, audio_cursor(&job.path)?).with_music(music).with_bed(bed).with_sound(studio.map(|s| s.sound.clone()));
    let mut pcm = Vec::new();

    let total_ms = timeline.output_ms();
    let count = (total_ms * fps).div_ceil(1000).max(1);
    let frame_hns = |i: u64| (i as i128 * HNS_PER_SEC as i128 / fps as i128) as i64;
    let mut last_pct = u32::MAX;
    let mut last_part = "";

    let frame_ms = 1000.0 / fps as f64;
    let (mut fade_main, mut fade_short) = (Fade::default(), Fade::default());
    for i in 0..count {
        cancelled()?;
        let out_ms_f = i as f64 * 1000.0 / fps as f64;
        let out_ms = out_ms_f as u64;
        let at = timeline.at(out_ms_f);
        let since_cut = timeline.since_cut(out_ms_f);
        let dim = timeline.dim_at(out_ms_f);

        // The last picture, for the Video look's outro.
        if let At::Source(src) = at {
            if keep_last && matches!(timeline.at(out_ms_f + frame_ms), At::Outro(_)) {
                let cur = frames.at((src * 10_000.0) as i64)?;
                last_picture.clear();
                last_picture.extend_from_slice(&cur[..w * h * 3 / 2]);
            }
        }
        if matches!(at, At::Outro(_)) && outro_main.is_none() && outro_short.is_none() {
            let still = (!last_picture.is_empty()).then(|| (&last_picture[..], w, h));
            if main.is_some() {
                outro_main = Some(make_card(&outro_text, still, w, h, m));
            }
            if short.is_some() {
                outro_short = Some(make_card(&outro_text, still, sw, sh, sm));
            }
        }
        let time = frame_hns(i);

        // The main video.
        if let Some(mo) = main.as_mut() {
        let frame = match at {
            At::Source(src) => {
                let s = src as u64;
                let (layout, ours) = layout_of(s);
                let view = if layout == Layout::Screen || (ours && layout == Layout::SideBySide) { zoom.at(out_ms_f) } else { View::FULL };
                let cur = frames.at((src * 10_000.0) as i64)?;
                let bubble = log.bubble_at_time(s);
                let insert = inserts.frame(s)?;
                fade_main.begin(since_cut, frame_ms);
                let fade = &mut fade_main;
                sized_frame((ow, oh), (w, h), &mut scratch, |buf| {
                    let crop = view.crop(w, h);
                    if ours {
                        if let (Some(mut c), Some(b)) = (Canvas::new(buf, w, h), bubble.as_ref()) {
                            let cam = compose::bubble_picture(b.x, b.y, b.d, log.silhouette);
                            compose::draw_from_bubble(&mut c, layout, compose::Nv12 { data: cur, w, h }, crop, cam, m);
                        }
                    } else if view.scale > 1.001 {
                        if let Some(mut c) = Canvas::new(buf, w, h) {
                            if fx.sharp_zoom {
                                c.draw_frame_sharp(cur, w, h, view.crop(w, h), 0, 0, w, h, false);
                            } else {
                                c.draw_frame(cur, w, h, view.crop(w, h), 0, 0, w, h, false);
                            }
                        }
                        // The camera stays where and as big as it was.
                        if let Some(b) = bubble.as_ref().filter(|_| layout == Layout::Screen) {
                            if let Some(t) = bubble_tile(cur, w, h, b, b.d, log.silhouette) {
                                overlay::composite(buf, w, h, &t, b.x, b.y);
                            }
                        }
                    } else {
                        buf.copy_from_slice(&cur[..w * h * 3 / 2]);
                    }
                    if let (Some(pt), Some(mut c)) = (pointer.as_ref(), Canvas::new(buf, w, h)) {
                        // Where the screen is in the frame.
                        let rect = match layout {
                            Layout::Screen => Some((0, 0, w, h)),
                            Layout::SideBySide if ours => Some(paint::fit_box(crop.2.round() as usize, crop.3.round() as usize, 0, 0, w - compose::panel_width(w), h)),
                            _ => None,
                        };
                        if let Some(rect) = rect {
                            pt.draw(&mut c, log, s, rect, if view.scale > 1.001 || ours { crop } else { (0.0, 0.0, w as f32, h as f32) }, (w, h), m);
                        }
                    }
                    // The smooth cursor, on top, as it moved.
                    if smooth_cursor {
                        if let Some((x, y, shape)) = crate::pointer::smooth_at(log, src) {
                            let rect = match layout {
                                Layout::Screen => Some((0, 0, w, h)),
                                Layout::SideBySide if ours => Some(paint::fit_box(crop.2.round() as usize, crop.3.round() as usize, 0, 0, w - compose::panel_width(w), h)),
                                _ => None,
                            };
                            let shown = if view.scale > 1.001 || ours { crop } else { (0.0, 0.0, w as f32, h as f32) };
                            if let Some((fx, fy, k)) = rect.and_then(|r| compose::map_point(r, shown, x * w as f32, y * h as f32)) {
                                let size = if log.pointer_scale.is_finite() && log.pointer_scale > 0.0 { log.pointer_scale } else { 1.0 };
                                crate::pointer::draw(buf, w, h, shape, fx, fy, size * k, m);
                            }
                        }
                    }
                    if let Some(ins) = insert.as_ref() {
                        ins.draw(buf, w, h, m);
                    }
                    if let Some(mut c) = Canvas::new(buf, w, h) {
                        captions.draw(&mut c, Some(s), out_ms, m);
                    }
                    fade.end(buf);
                    dim_to_backdrop(buf, w, h, dim, m, dim_color);
                })?
            }
            At::Intro(t) | At::Outro(t) => {
                let outro = matches!(at, At::Outro(_));
                let (art, text, len) = if outro {
                    (outro_main.as_ref(), &outro_text, timeline.outro_ms)
                } else {
                    (intro_main.as_ref(), &intro_text, timeline.intro_ms)
                };
                sized_frame((ow, oh), (w, h), &mut scratch, |buf| {
                    if let (Some(mut c), Some(art)) = (Canvas::new(buf, w, h), art) {
                        let mo = cards::Moment::new(t as f32, len as f32, outro);
                        cards::draw(&mut c, &art.backdrop, fonts, &style, text, art.logo.as_ref(), mo, m);
                        captions.draw(&mut c, None, out_ms, m);
                    }
                })?
            }
        };
        mo.writer().write_video(&frame, time)?;
        }

        // The Short.
        if let Some(out) = short.as_mut() {
            let sframe = match at {
                At::Source(src) => {
                    let s = src as u64;
                    let layout = log.layout_at(s);
                    let cur = frames.at((src * 10_000.0) as i64)?;
                    let crop = short_crop(w, h, layout, &follow, out_ms_f);
                    let bubble = log.bubble_at_time(s).filter(|_| layout == Layout::Screen);
                    let insert = if main.is_none() { inserts.frame(s)? } else { inserts.current() };
                    fade_short.begin(since_cut, frame_ms);
                    let fade = &mut fade_short;
                    VideoFrame::filled(sw as u32, sh as u32, |buf| {
                        if let Some(mut c) = Canvas::new(buf, sw, sh) {
                            c.draw_frame(cur, w, h, crop, 0, 0, sw, sh, false);
                        }
                        if let Some(b) = bubble {
                            if let Some((x, y, d)) = short_bubble(&b, crop, sh as f32 / crop.3) {
                                if let Some(t) = bubble_tile(cur, w, h, &b, d, log.silhouette) {
                                    overlay::composite(buf, sw, sh, &t, x, y);
                                }
                            }
                        }
                        if let (Some(pt), Some(mut c), Layout::Screen) = (pointer.as_ref(), Canvas::new(buf, sw, sh), layout) {
                            pt.draw(&mut c, log, s, (0, 0, sw, sh), crop, (w, h), sm);
                        }
                        if let Some(ins) = insert.as_ref() {
                            ins.draw(buf, sw, sh, sm);
                        }
                        if let Some(mut c) = Canvas::new(buf, sw, sh) {
                            captions.draw(&mut c, Some(s), out_ms, sm);
                        }
                        fade.end(buf);
                        dim_to_backdrop(buf, sw, sh, dim, sm, dim_color);
                    })?
                }
                At::Intro(t) | At::Outro(t) => {
                    let outro = matches!(at, At::Outro(_));
                    let (art, text, len) = if outro {
                        (outro_short.as_ref(), &outro_text, timeline.outro_ms)
                    } else {
                        (intro_short.as_ref(), &intro_text, timeline.intro_ms)
                    };
                    VideoFrame::filled(sw as u32, sh as u32, |buf| {
                        if let (Some(mut c), Some(art)) = (Canvas::new(buf, sw, sh), art) {
                            let mo = cards::Moment::new(t as f32, len as f32, outro);
                            cards::draw(&mut c, &art.backdrop, fonts, &style, text, art.logo.as_ref(), mo, sm);
                            captions.draw(&mut c, None, out_ms, sm);
                        }
                    })?
                }
            };
            out.writer().write_video(&sframe, time)?;
        }

        // The best moments' Shorts: one is written while the video passes
        // through it, and finished as soon as it is over.
        let mut clip_on: Option<usize> = None;
        for (k, clip) in clips.iter_mut().enumerate() {
            let inside = out_ms_f >= clip.start as f64 && out_ms_f < clip.end as f64;
            if clip.first.is_some() && !inside && clip.out.is_some() {
                finish_clip(clip, &job.path, &base, fps, (sw, sh), &mut clip_paths, warnings);
            }
            let At::Source(src) = at else { continue };
            if !inside {
                continue;
            }
            if clip.first.is_none() {
                clip.first = Some(i);
                match Output::create(sibling(&job.path, format!("{base} (Short {}).editing.mp4", clip.n)), &clip_cfg) {
                    Ok(o) => clip.out = Some(o),
                    Err(e) => warnings.push(format!("Short {} couldn't be made: {e}", clip.n)),
                }
            }
            let Some(out) = clip.out.as_mut() else { continue };
            let s = src as u64;
            let layout = log.layout_at(s);
            let bubble = log.bubble_at_time(s).filter(|_| layout == Layout::Screen);
            let camera = bubble.is_some() as usize;
            let st = if clip.still { &still_stacks[camera] } else { &stacks[camera] };
            let left_top = tracks.get(camera).map_or((0.0, 0.0), |(x, y)| (x.at(out_ms_f).0 * w as f32, y.at(out_ms_f).0 * h as f32));
            let cur = frames.at((src * 10_000.0) as i64)?;
            let cframe = VideoFrame::filled(sw as u32, sh as u32, |buf| {
                moment_frame(buf, (sw, sh), cur, (w, h), layout, st, left_top, bubble.as_ref(), log.silhouette, sm);
                if let (Some(fonts), Some(mut c)) = (fonts, Canvas::new(buf, sw, sh)) {
                    if let Some(cue) = edit_plan::cue_at(short_cues, out_ms) {
                        let bottom = if layout == Layout::Screen { st.subtitle_bottom } else { sh as f32 * 0.8 };
                        compose::draw_subtitle_at(&mut c, fonts, &cue.lines.join(" "), edit_plan::word_at(cue, out_ms), st.subtitle_px, bottom, sm);
                    }
                }
                dim_to_backdrop(buf, sw, sh, dim, sm, dim_color);
            })?;
            out.writer().write_video(&cframe, frame_hns(i - clip.first.unwrap_or(i)))?;
            clip.frames += 1;
            clip_on = Some(k);
        }

        // Sound up to the end of this frame.
        if has_audio {
            let until = (i + 1) * AUDIO_RATE as u64 / fps;
            audio.until(until, &mut pcm)?;
            if !pcm.is_empty() {
                if let Some(mo) = main.as_mut() {
                    mo.writer().write_audio(&pcm)?;
                }
                if let Some(out) = short.as_mut() {
                    out.writer().write_audio(&pcm)?;
                }
                if let Some(clip) = clip_on.and_then(|k| clips.get_mut(k)) {
                    let faded = faded_sound(&pcm, clip.sound, clip.sound_total);
                    if let Some(out) = clip.out.as_mut() {
                        out.writer().write_audio(&faded)?;
                    }
                    clip.sound += (pcm.len() / 4) as u64;
                }
            }
        }

        let pct = (i * 100 / count) as u32;
        let part = match at {
            At::Intro(_) => "Intro",
            At::Outro(_) => "Outro",
            At::Source(_) if dim > 0.0 => "Ending",
            At::Source(_) if clip_on.is_some() => "Recording and the Shorts",
            At::Source(_) if short.is_some() => "Recording and the Short",
            At::Source(_) => "Recording",
        };
        if pct != last_pct || part != last_part {
            last_pct = pct;
            last_part = part;
            progress(pct, part);
        }
    }
    if has_audio {
        let total = audio.total();
        audio.until(total, &mut pcm)?;
        if !pcm.is_empty() {
            if let Some(mo) = main.as_mut() {
                mo.writer().write_audio(&pcm)?;
            }
            if let Some(out) = short.as_mut() {
                out.writer().write_audio(&pcm)?;
            }
        }
    }
    cancelled()?;
    for clip in clips.iter_mut().filter(|c| c.out.is_some()) {
        finish_clip(clip, &job.path, &base, fps, (sw, sh), &mut clip_paths, warnings);
    }

    let end = (total_ms as i128 * HNS_PER_SEC as i128 / 1000) as i64;
    if let Some(st) = studio {
        // Studio: a new file; the recording stays as it was.
        let (out, size) = match (main.take(), short.take()) {
            (Some(o), _) => (o, (ow, oh)),
            (None, Some(o)) => (o, (sw, sh)),
            (None, None) => return Err("nothing was made".into()),
        };
        let made = out.finish(end)?;
        check(&made, total_ms, size)?;
        let _ = std::fs::remove_file(&st.target);
        std::fs::rename(&made, &st.target).map_err(|e| {
            let _ = std::fs::remove_file(&made);
            format!("couldn't save {}: {e} (is it open in a player?)", st.target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        })?;
        return Ok(Rendered { path: st.target.clone(), short: None, moments: clip_paths });
    }
    let Some(main) = main.take() else { return Err("nothing was made".into()) };
    let edited = main.finish(end)?;
    check(&edited, total_ms, (w, h))?;
    let short_done = match short.take() {
        Some(o) => match o.finish(end).and_then(|p| check(&p, total_ms, (sw, sh)).map(|()| p)) {
            Ok(p) => {
                let dst = sibling(&job.path, format!("{base} (Short).mp4"));
                match std::fs::rename(&p, &dst) {
                    Ok(()) => Some(dst),
                    Err(e) => {
                        let _ = std::fs::remove_file(&p);
                        warnings.push(format!("The vertical video couldn't be saved: {e}"));
                        None
                    }
                }
            }
            Err(e) => {
                warnings.push(format!("The vertical video couldn't be made: {e}"));
                None
            }
        },
        None => None,
    };

    // Replace the original (Windows replaces the file in one step). If it
    // is open in a player, keep both.
    let path = match std::fs::rename(&edited, &job.path) {
        Ok(()) => job.path.clone(),
        Err(e) => {
            log::warn!("couldn't replace {}: {e}", job.path.display());
            let alt = sibling(&job.path, format!("{base} (edited).{ext}"));
            std::fs::rename(&edited, &alt).map_err(|e| {
                let _ = std::fs::remove_file(&edited);
                format!("couldn't save the edited video: {e}")
            })?;
            warnings.push("The original recording was open elsewhere, so the edited video was saved next to it.".into());
            alt
        }
    };
    Ok(Rendered { path, short: short_done, moments: clip_paths })
}

/// Ends a moment's Short and saves it as "Video (Short 2).mp4".
fn finish_clip(clip: &mut Clip, path: &Path, base: &str, fps: u64, size: (usize, usize), saved: &mut Vec<PathBuf>, warnings: &mut Vec<String>) {
    let Some(out) = clip.out.take() else { return };
    let end = (clip.frames as i128 * HNS_PER_SEC as i128 / fps as i128) as i64;
    let length = clip.frames * 1000 / fps;
    let made = out.finish(end).and_then(|p| check(&p, length, size).map(|()| p));
    match made {
        Ok(p) => {
            let dst = sibling(path, format!("{base} (Short {}).mp4", clip.n));
            let _ = std::fs::remove_file(&dst);
            match std::fs::rename(&p, &dst) {
                Ok(()) => saved.push(dst),
                Err(e) => {
                    let _ = std::fs::remove_file(&p);
                    warnings.push(format!("Short {} couldn't be saved: {e}", clip.n));
                }
            }
        }
        Err(e) => warnings.push(format!("Short {} couldn't be made: {e}", clip.n)),
    }
}

/// `pcm` (16-bit stereo bytes) with the Short's fade in and out applied,
/// `at` sound frames into a Short of `total`.
fn faded_sound(pcm: &[u8], at: u64, total: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(pcm.len());
    for (f, frame) in pcm.chunks_exact(4).enumerate() {
        let g = crate::moments::sound_gain(at + f as u64, total, AUDIO_RATE as u64);
        for c in frame.chunks_exact(2) {
            let v = i16::from_le_bytes([c[0], c[1]]) as f32 * g;
            out.extend_from_slice(&(v.round() as i16).to_le_bytes());
        }
    }
    out
}

/// What a file holds, for an error that says it is too short: its video
/// frames and their times, and how long its sound lasts.
fn streams(path: &Path, (w, h): (usize, usize)) -> String {
    let mut video = String::from("no video");
    if let Ok(mut v) = VideoIn::open(path, w, h) {
        let (mut n, mut first, mut last, mut buf) = (0u64, None, 0i64, Vec::new());
        while let Ok(Some(t)) = v.next(&mut buf) {
            n += 1;
            first.get_or_insert(t);
            last = t;
        }
        video = format!("{n} frames from {} to {} ms", first.unwrap_or(0) / 10_000, last / 10_000);
    }
    let mut frames = 0u64;
    let sound = match mf_reader::for_each_audio(path, |at, pcm| {
        frames = at + (pcm.len() / 2) as u64;
        Ok(())
    }) {
        Ok(true) => format!("{} ms of sound", frames * 1000 / AUDIO_RATE as u64),
        Ok(false) => "no sound".into(),
        Err(e) => format!("sound unreadable: {e}"),
    };
    format!("{video}, {sound}")
}

/// The edited file must play and be about as long as planned.
fn check(path: &Path, expected_ms: u64, size: (usize, usize)) -> Result<(), String> {
    match mf_writer::duration_ms(path) {
        Some(d) if d + 2_000 >= expected_ms => Ok(()),
        Some(d) => {
            let streams = streams(path, size);
            let _ = std::fs::remove_file(path);
            Err(format!("the edited video is too short ({d} of {expected_ms} ms; {streams})"))
        }
        None => {
            let _ = std::fs::remove_file(path);
            Err("the edited video can't be read".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_files_are_named_by_language() {
        assert_eq!(subtitle_file_name("Rekko 1", "fr"), "Rekko 1.fr.srt");
        assert_eq!(subtitle_file_name("Rekko 1", "en"), "Rekko 1.en.srt");
        assert_eq!(subtitle_file_name("Rekko 1", "auto"), "Rekko 1.srt");
    }

    #[test]
    fn short_is_vertical_and_even() {
        assert_eq!(short_size(1080), (606, 1080));
        assert_eq!(short_size(2160), (1080, 1920));
        let (w, h) = short_size(721);
        assert!(w % 2 == 0 && h % 2 == 0 && h == 720);
    }

    #[test]
    fn a_cut_dissolves_over_a_few_frames() {
        let frame = 1000.0 / 30.0;
        let mut f = Fade::default();
        // Before any cut: frames pass through untouched.
        f.begin(None, frame);
        let mut a = vec![200u8; 4];
        f.end(&mut a);
        assert_eq!(a, [200; 4]);
        // First frame after the cut: mostly the old picture.
        f.begin(Some(0.0), frame);
        let mut b = vec![0u8; 4];
        f.end(&mut b);
        assert!(b[0] > 150, "{b:?}");
        // Later frames lean more and more on the new picture.
        f.begin(Some(100.0), frame);
        let mut c = vec![0u8; 4];
        f.end(&mut c);
        assert!(c[0] < b[0] && c[0] > 0, "{c:?}");
        // Once the dissolve is over, the new picture alone.
        f.begin(Some(edit_plan::CROSSFADE_MS as f64), frame);
        let mut d = vec![0u8; 4];
        f.end(&mut d);
        assert_eq!(d, [0; 4]);
    }

    #[test]
    fn bubble_is_pushed_into_the_short() {
        let b = BubbleAt { t: 0, x: 1700, y: 800, d: 200 };
        // Fully in view: nothing to paste.
        assert_eq!(short_bubble(&b, (1300.0, 0.0, 608.0, 1080.0), 1.0), None);
        // To the right of the crop: pushed against its right edge.
        let (x, y, d) = short_bubble(&b, (200.0, 0.0, 608.0, 1080.0), 1.0).unwrap();
        assert_eq!((x, y, d), (408, 800, 200));
        // Half out on the left: pushed to the left edge, scaled.
        let (x, _, d) = short_bubble(&b, (1750.0, 0.0, 170.0, 1080.0), 0.5).unwrap();
        assert_eq!((x, d), (0, 100));
    }
}

/// The whole editing pass on a real file: written with Media Foundation,
/// edited, read back. Runs on Windows only (the CI builds there).
#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use crate::mf_writer::pattern_frame;

    /// `CANCEL` is shared: these tests take turns.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    const W: u32 = 640;
    const H: u32 = 360;
    const FPS: u32 = 30;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rekko-post-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Records `secs` seconds of a moving pattern, with a tone where `loud`.
    fn record(path: &Path, secs: u32, loud: impl Fn(f64) -> bool) -> WriterConfig {
        crate::recorder::ensure_com();
        mf_writer::mf_startup().unwrap();
        let cfg = WriterConfig {
            width: W,
            height: H,
            fps: FPS,
            bitrate: 2_000_000,
            audio_kbps: 0,
            audio: true,
            video: true,
            hardware: false,
            encoding: VideoFormat::Mp4.encoding(),
            tuned: false,
        };
        let mut w = Mp4Writer::create(path, &cfg).expect("Media Foundation can write an MP4");
        let per = (AUDIO_RATE / FPS) as usize;
        let mut n: u64 = 0;
        for i in 0..secs * FPS {
            w.write_video(&pattern_frame(W, H, i).unwrap(), i as i64 * HNS_PER_SEC / FPS as i64).unwrap();
            let on = loud(i as f64 / FPS as f64);
            let mut pcm = Vec::with_capacity(per * 4);
            for _ in 0..per {
                let s = if on { ((n as f64 * 440.0 * std::f64::consts::TAU / AUDIO_RATE as f64).sin() * 9000.0) as i16 } else { 0 };
                n += 1;
                pcm.extend_from_slice(&s.to_le_bytes());
                pcm.extend_from_slice(&s.to_le_bytes());
            }
            w.write_audio(&pcm).unwrap();
        }
        w.finish(None).unwrap();
        cfg
    }

    fn job(path: &Path, config: WriterConfig, log: EventLog, effects: Effects, dir: &Path) -> Job {
        Job {
            path: path.to_path_buf(),
            config,
            duration_ms: mf_writer::duration_ms(path).unwrap(),
            log,
            effects,
            data_dir: dir.to_path_buf(),
            exe: std::env::current_exe().unwrap(),
            studio: None,
        }
    }

    fn frames(path: &Path, w: usize, h: usize) -> usize {
        let mut v = VideoIn::open(path, w, h).unwrap();
        let mut buf = Vec::new();
        let mut n = 0;
        while v.next(&mut buf).unwrap().is_some() {
            assert_eq!(buf.len(), w * h * 3 / 2);
            n += 1;
        }
        n
    }

    #[test]
    fn edits_a_real_recording() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("full");
        let path = dir.join("Take.mp4");
        // Sound, 4 s of silence, sound.
        let config = record(&path, 8, |t| !(2.0..6.0).contains(&t));
        let before = mf_writer::duration_ms(&path).unwrap();
        assert!((7900..=8100).contains(&before), "recorded {before} ms");

        let mut log = EventLog::default();
        // Three clicks in one spot: worth a zoom.
        for t in [1000, 1200, 1500] {
            log.click(t, 0.3, 0.4, false);
        }
        log.typing(7000, 0.6, 0.5);
        log.shortcut(7200, "Ctrl+S".into());
        // The mouse moves while there is sound: moving it keeps a pause.
        for t in (0..8000).step_by(100).filter(|t| !(2000..6000).contains(t)) {
            log.mouse(t, 0.2 + t as f32 / 20000.0, 0.5);
        }
        log.chapters = vec![0, 6500];
        let effects = Effects {
            auto_zoom: true,
            zoom_level: 2.0,
            remove_silences: true,
            keystrokes: true,
            intro: true,
            intro_name: "Rekko test".into(),
            intro_title: "How to test".into(),
            outro: true,
            subscribe: true,
            card_look: "video".into(),
            card_motion: "type".into(),
            short_export: true,
            chapters: true,
            ..Effects::default()
        };
        let mut steps = Vec::new();
        let out = run(job(&path, config, log, effects, &dir), |p| {
            assert!(p.step < p.steps.len() && p.steps[p.step] == p.label && p.step_percent <= 100, "{p:?}");
            steps.push((p.label.to_string(), p.percent))
        })
        .unwrap();

        assert!(out.edited, "{out:?}");
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        assert!(!steps.is_empty() && steps.iter().all(|s| s.1 <= 100), "{steps:?}");
        // About 3.3 s of silence cut, 3 s of intro, 5 s of the last picture
        // dimming after the last word (the sound goes on to the end), 4 s of
        // outro.
        let after = mf_writer::duration_ms(&path).unwrap();
        assert!((15_000..=18_000).contains(&after), "edited video is {after} ms");
        assert!(after.abs_diff(out.duration_ms) < 200, "{after} vs {}", out.duration_ms);
        let n = frames(&path, W as usize, H as usize);
        assert!(n as u64 >= after * FPS as u64 / 1000 * 9 / 10, "{n} frames for {after} ms");
        assert!(mf_reader::for_each_audio(&path, |_, _| Ok(())).unwrap(), "the sound is kept");

        // The video is about 10 s long, so the mark at 6.5 s breaks YouTube's
        // 10 s rule and only the start is listed (edit_plan tests the rest).
        let chapters = out.chapters.as_deref().unwrap();
        assert_eq!(chapters, "0:00 Start\n");
        assert!(Path::new(out.chapters_path.as_deref().unwrap()).exists());

        let short = PathBuf::from(out.short_path.as_deref().unwrap());
        let (sw, sh) = short_size(H as usize);
        assert!(sh > sw);
        assert!(frames(&short, sw, sh) > 0);
        let short_ms = mf_writer::duration_ms(&short).unwrap();
        assert!(short_ms.abs_diff(after) < 300, "short {short_ms} ms, video {after} ms");

        // Nothing half-made is left behind.
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".editing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn best_moments_become_vertical_shorts() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("moments");
        let path = dir.join("Take.mp4");
        let config = record(&path, 50, |_| true);
        let dur = mf_writer::duration_ms(&path).unwrap();
        let mut log = EventLog::default();
        // Busy in the first moment, still in the second.
        for t in (2000..20_000).step_by(1500) {
            log.click(t, 0.2 + t as f32 / 40_000.0, 0.6, false);
        }
        for t in (0..20_000).step_by(100) {
            log.mouse(t, 0.2 + t as f32 / 40_000.0, 0.6);
        }
        let effects = Effects { auto_shorts: true, ..Effects::default() };
        let job = job(&path, config, log, effects, &dir);
        let timeline = Timeline::new(dur, &[], 0, 0);
        let moments = vec![
            crate::moments::Moment { start: 1000, end: 21_000, text: String::new() },
            crate::moments::Moment { start: 26_000, end: 47_000, text: String::new() },
        ];
        let said = vec![vec![(1200, 1600, "Attention".to_string()), (1700, 2100, "voici".to_string()), (2200, 2600, "l'astuce.".to_string())]];
        let cues = edit_plan::cues_from_words(&said);
        let mut warnings = Vec::new();
        let r = render(&job, &timeline, &[], &moments, &cues, &[], &mut warnings, &mut |_, _| {}).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(r.moments.len(), 2, "{:?}", r.moments);
        let (sw, sh) = short_size(H as usize);
        for (p, m) in r.moments.iter().zip(&moments) {
            assert!(p.file_name().unwrap().to_string_lossy().starts_with("Take (Short "), "{p:?}");
            let ms = mf_writer::duration_ms(p).unwrap();
            assert!(ms.abs_diff(m.end - m.start) < 400, "{p:?} is {ms} ms");
            assert!(frames(p, sw, sh) as u64 >= (m.end - m.start) * FPS as u64 / 1000 * 9 / 10);
            assert!(mf_reader::for_each_audio(p, |_, _| Ok(())).unwrap(), "{p:?} has sound");
        }
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".editing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn converting_a_recording_keeps_all_of_it() {
        // A recording is written as fragmented MP4 and made regular when it
        // stops: the copy must keep every second, sound and pictures.
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("convert");
        let path = dir.join("Take.mp4");
        let config = record(&path, 18, |t| !(3.0..12.0).contains(&t));
        let before = mf_writer::duration_ms(&path).unwrap();
        crate::recorder::convert_to_regular(&path).unwrap();
        let after = mf_writer::duration_ms(&path).unwrap();
        let what = streams(&path, (config.width as usize, config.height as usize));
        assert!(before.abs_diff(18_000) < 200 && after.abs_diff(before) < 200, "{before} ms, then {after} ms ({what})");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recording_cut_short_by_a_crash_is_saved() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("crash");
        let path = dir.join("Take.mp4");
        record(&path, 8, |_| true);
        // Rekko died while writing: the end of the file is missing.
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() * 6 / 10]).unwrap();
        crate::recorder::salvage(&path).unwrap();
        let kept = mf_writer::duration_ms(&path).unwrap();
        assert!(kept > 1000 && kept < 8200, "kept {kept} ms");
        let n = frames(&path, W as usize, H as usize);
        assert!(n > 30, "{n} frames");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dead_time_smart_zoom_and_the_smooth_cursor_after_recording() {
        use crate::screen_watch::{Change, Kind};
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("deadtime");
        let path = dir.join("Take.mp4");
        // Speech 0-2 s, nothing said 2-12 s, speech 12-14 s.
        let config = record(&path, 14, |t| !(2.0..12.0).contains(&t));

        let mut log = EventLog::default();
        log.screen_watched = true;
        // The screen still 2-5 s (cut), output printing 5-11 s (sped up).
        for t in (5000..11_000).step_by(200) {
            log.screen.push(Change { t, x0: 0.05, y0: 0.4, x1: 0.6, y1: 0.85, area: 0.08, kind: Kind::Change });
        }
        // Typing before, on a line the screen shows changing.
        for t in (600..2000).step_by(250) {
            log.typing(t, 0.1, 0.9);
            log.screen.push(Change { t: t + 50, x0: 0.6, y0: 0.3, x1: 0.62, y1: 0.33, area: 0.001, kind: Kind::Change });
        }
        log.enter(4900);
        // A pointer for the smooth cursor.
        log.pointer_shapes.push(crate::events::PointerShape { w: 2, h: 2, hot_x: 0, hot_y: 0, rgba: vec![255; 16] });
        log.pointer_scale = 1.0;
        for t in (0..14_000).step_by(16) {
            log.pointer(t, 0.5 + (t as f32 / 140_000.0), 0.5, 0);
        }
        let effects = Effects {
            auto_zoom: true,
            zoom_level: 2.0,
            smart_zoom: Some(crate::effects::SmartZoom { typing: true, clicks: true, screen: true, output: true, hover: true }),
            dead_time: edit_plan::DeadTime { pauses: true, waits: true, speed: 4 },
            sharp_zoom: true,
            smooth_cursor: true,
            screen_tuned: true,
            ..Effects::default()
        };
        let out = run(job(&path, config, log, effects, &dir), |_| {}).unwrap();
        assert!(out.edited, "{out:?}");
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        // About 2.5 s still cut and 6 s played in 1.5 s: well under 14 s.
        let after = mf_writer::duration_ms(&path).unwrap();
        assert!((5000..=10_500).contains(&after), "edited video is {after} ms");
        assert!(frames(&path, W as usize, H as usize) > 0);
        assert!(mf_reader::for_each_audio(&path, |_, _| Ok(())).unwrap(), "the sound is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn studio_makes_each_export_and_keeps_the_recording() {
        use crate::studio::{self, Export, Plan};
        use crate::studio_run;
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("studio");
        let path = dir.join("Take.mp4");
        record(&path, 8, |_| true);
        let size = std::fs::metadata(&path).unwrap().len();
        let music = dir.join("Music.mp4");
        record(&music, 3, |_| true);

        // No details were saved while recording here: they are read from the file.
        let info = studio_run::info(&path, "auto", "").unwrap();
        assert_eq!((info.width, info.height), (W, H));
        assert!((29..=30).contains(&info.fps), "{} fps", info.fps);
        assert!(info.duration_ms.abs_diff(8000) < 200, "{} ms", info.duration_ms);
        assert!(info.audio && !info.has_events && info.transcript.is_none());
        assert!(studio::load(&path).is_some(), "the details are kept for next time");

        // A picture from the middle, and a thumbnail.
        let url = studio_run::frame(&path, 4000, 320).unwrap();
        assert!(url.starts_with("data:image/jpeg;base64,") && url.len() > 1000);
        let t = studio_run::thumbnail(&path, 2000, "How to test Rekko", "#2f7bff", true).unwrap();
        assert!(t.preview.starts_with("data:image/jpeg;base64,"));
        assert_eq!(image::image_dimensions(&t.path).unwrap(), (studio::THUMB_W as u32, studio::THUMB_H as u32));

        for export in [Export::Youtube, Export::Light, Export::Vertical, Export::Original] {
            // Kept: 1 s to 7 s, without the struck words at 3 s to 4 s, with music under it.
            let plan = Plan {
                trim_start_ms: 1000,
                trim_end_ms: 7000,
                removed: vec![(3000, 4000)],
                export,
                music: music.to_string_lossy().into_owned(),
                music_volume: 30,
                ..Default::default()
            };
            let job = studio_run::make_job(&path, Effects::default(), &plan, dir.clone()).unwrap();
            let target = job.studio.as_ref().unwrap().target.clone();
            let want = studio::out_size(export, W, H, FPS, 0);
            let out = run(job, |_| {}).unwrap();
            assert!(out.edited, "{export:?}: {out:?}");
            assert!(out.warnings.is_empty(), "{export:?}: {:?}", out.warnings);
            assert_eq!(Path::new(&out.path), target.as_path(), "{export:?}");
            let p = mf_reader::probe(&target).unwrap();
            assert_eq!((p.width, p.height), (want.width, want.height), "{export:?}");
            assert_eq!(p.height > p.width, export == Export::Vertical, "{export:?}");
            assert!(p.audio, "{export:?} has sound");
            assert!((4500..=5400).contains(&p.duration_ms), "{export:?} is {} ms", p.duration_ms);
            assert!(frames(&target, want.width as usize, want.height as usize) as u64 >= p.duration_ms * want.fps as u64 / 1000 * 9 / 10, "{export:?}");
        }

        // The recording itself is as it was, and everything made is listed.
        assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
        let mut kinds: Vec<_> = studio_run::made_files(&path).into_iter().map(|m| m.kind).collect();
        kinds.sort_unstable();
        assert_eq!(kinds, ["edited", "light", "thumbnail", "vertical", "youtube"]);
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".editing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn studio_tracks_layouts_pictures_and_sound() {
        use crate::edit_audio::{Region, Sound, MUTE_DB};
        use crate::events::BubbleAt;
        use crate::studio::{self, Export, Insert, InsertKind, Plan};
        use crate::studio_run;
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("tracks");
        let path = dir.join("Take.mp4");
        record(&path, 8, |_| true);
        let clip = dir.join("Clip.mp4");
        record(&clip, 3, |_| true);
        // A white picture to put on the video track.
        let png = dir.join("White.png");
        image::RgbImage::from_pixel(64, 36, image::Rgb([255, 255, 255])).save(&png).unwrap();
        // What a recording with the camera saves: the bubble, the mouse, a click.
        let mut sc = studio_run::details(&path).unwrap();
        sc.log.bubble_at(0, Some(BubbleAt { t: 0, x: 480, y: 200, d: 120 }));
        for t in (0..8000).step_by(100) {
            sc.log.mouse(t, 0.2 + t as f32 / 20_000.0, 0.5);
        }
        sc.log.click(1500, 0.3, 0.5, false);
        sc.log.chapters = vec![0, 3000];
        studio::save(&path, &sc).unwrap();
        let info = studio_run::info(&path, "auto", "").unwrap();
        assert!(info.camera && info.has_mouse && info.chapters == vec![0, 3000]);

        // The sound drawn for the audio track.
        let wave = studio_run::wave(&path).unwrap();
        assert!(!wave.stereo, "the tone is the same on both sides");
        assert!(wave.left.iter().filter(|&&v| v > 30).count() > wave.left.len() / 2);
        assert!(studio::wave_path(&path).is_file(), "kept for next time");
        let m = studio_run::media(&png).unwrap();
        assert_eq!((m.kind, m.width), (InsertKind::Image, 64));
        let m = studio_run::media(&clip).unwrap();
        assert!(m.kind == InsertKind::Video && m.duration_ms.abs_diff(3000) < 200);

        let plan = Plan {
            export: Export::Original,
            layouts: vec![(0, Layout::Screen), (2000, Layout::Camera), (3000, Layout::SideBySide), (4000, Layout::Screen)],
            chapters: Some(vec![0, 2500]),
            inserts: vec![
                Insert { path: png.to_string_lossy().into_owned(), kind: InsertKind::Image, start_ms: 5000, len_ms: 1000, from_ms: 0 },
                Insert { path: clip.to_string_lossy().into_owned(), kind: InsertKind::Video, start_ms: 6200, len_ms: 1000, from_ms: 500 },
            ],
            sound: Sound { gain_db: -3.0, regions: vec![Region { start_ms: 1000, end_ms: 2000, gain_db: MUTE_DB }], ..Default::default() },
            ..Default::default()
        };
        let effects = Effects { cursor_highlight: true, keystrokes: true, ..Effects::default() };
        let job = studio_run::make_job(&path, effects, &plan, dir.clone()).unwrap();
        let target = job.studio.as_ref().unwrap().target.clone();
        let out = run(job, |_| {}).unwrap();
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        assert_eq!(out.chapters.as_deref(), Some("0:00 Start\n"), "the Studio marks: 2.5 s is too early for YouTube's 10 s rule");
        let p = mf_reader::probe(&target).unwrap();
        assert!(p.duration_ms.abs_diff(8000) < 250, "{} ms", p.duration_ms);

        // The muted part is silent, the rest plays at -3 dB.
        let mut level = [0f64; 9];
        let mut count = [0u64; 9];
        mf_reader::for_each_audio(&target, |at, pcm| {
            for (j, f) in pcm.chunks_exact(2).enumerate() {
                let sec = ((at + j as u64) / AUDIO_RATE as u64) as usize;
                if sec < 9 {
                    level[sec] += (f[0] as f64).abs();
                    count[sec] += 1;
                }
            }
            Ok(())
        })
        .unwrap();
        let avg = |s: usize| level[s] / count[s].max(1) as f64;
        assert!(avg(1) < 600.0, "muted: {}", avg(1));
        assert!(avg(3) > 3000.0 && avg(3) < 5500.0, "quieter: {}", avg(3));

        // The picture covers the frame while it shows; the layouts change it.
        let luma = |at: u64| {
            let f = studio_run::frame(&target, at, 320).unwrap();
            f.len()
        };
        let mut v = VideoIn::open(&target, W as usize, H as usize).unwrap();
        let mut buf = Vec::new();
        let mut bright = None;
        while let Some(t) = v.next(&mut buf).unwrap() {
            if (5_300..5_700).contains(&(t / 10_000)) {
                let y = &buf[..(W * H) as usize];
                bright = Some(y.iter().map(|&v| v as u64).sum::<u64>() / y.len() as u64);
                break;
            }
        }
        assert!(bright.unwrap() > 180, "the white picture fills the frame: {bright:?}");
        assert!(luma(2500) > 1000 && luma(3500) > 1000 && luma(6500) > 1000);
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".editing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_keeps_the_recording_as_it_was() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("cancel");
        let path = dir.join("Take.mp4");
        let config = record(&path, 3, |_| true);
        let size = std::fs::metadata(&path).unwrap().len();
        let effects = Effects { auto_zoom: true, short_export: true, ..Effects::default() };
        let mut log = EventLog::default();
        log.click(500, 0.5, 0.5, false);
        let r = run(job(&path, config, log, effects, &dir), |p| {
            if p.percent >= 20 {
                CANCEL.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(r.unwrap_err(), CANCELLED);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
        assert!(mf_writer::duration_ms(&path).is_some());
        let others: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        assert_eq!(others.len(), 1, "{others:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
