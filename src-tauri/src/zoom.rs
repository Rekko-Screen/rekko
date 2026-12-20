//! Automatic zoom and the camera path of the vertical (Shorts) copy.
//!
//! Zoom: clicks and typing less than 3.5 s apart share one zoom, so the view
//! never goes out and back in between them. Each zoom:
//! - is as strong as the actions allow: up to the chosen level for typing in
//!   one field, less when the actions are spread out, so they stay in view;
//! - stays still when all its actions fit in view, otherwise pans to them;
//! - keeps the moving mouse in view (it never leaves the picture);
//! - steps back a little while it travels far, instead of a fast slide;
//! - ends as soon as the mouse goes far away after the last action, and at
//!   most 1.5 s after it.
//!
//! Only work worth seeing up close gets a zoom: typing for a while, several
//! clicks in one small area, and (with the screen watched, see
//! `screen_watch`) a block of output after a command or the mouse resting
//! on something while you speak. Typing is placed on the line that changes
//! on the screen, so it is found in editors that draw their own text
//! cursor. A scroll or a new window or page ends a zoom, and none starts
//! while the picture is still moving. Lone clicks, double clicks and clicks
//! spread over the screen are navigation and stay unzoomed. Zooms keep a
//! pause between them and there are at most four a minute, so the view
//! doesn't keep going in and out.
//!
//! Shorts: a 9:16 window that follows the mouse across the screen, slowly
//! and only once the mouse leaves its middle.
//!
//! Both are computed once for the whole video (every 10 ms) and read back
//! with `at`. Platform independent.

use crate::screen_watch::{Change, Kind};

/// Something that happened at a place in the video: `t` in ms, `x`, `y` as
/// shares (0 to 1) of the video's width and height.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Focus {
    pub t: u64,
    pub x: f32,
    pub y: f32,
}

/// What is shown at one moment: `scale` 1 is the whole frame, 2 shows half
/// its width centred on `cx, cy` (shares of the frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f32,
    pub cx: f32,
    pub cy: f32,
}

impl View {
    pub const FULL: View = View { scale: 1.0, cx: 0.5, cy: 0.5 };

    /// The part of a `w × h` frame to show: x, y, width, height in pixels.
    pub fn crop(&self, w: usize, h: usize) -> (f32, f32, f32, f32) {
        let s = self.scale.max(1.0);
        let (w, h) = (w as f32, h as f32);
        let (cw, ch) = (w / s, h / s);
        let x = (self.cx * w - cw / 2.0).clamp(0.0, w - cw);
        let y = (self.cy * h - ch / 2.0).clamp(0.0, h - ch);
        (x, y, cw, ch)
    }
}

/// What the zoom is made from, all in ms on the video's timeline.
#[derive(Default, Clone, Copy)]
pub struct Actions<'a> {
    pub clicks: &'a [Focus],
    pub typing: &'a [Focus],
    /// Mouse positions, about ten a second while it moves.
    pub moves: &'a [Focus],
    /// What changed on the screen (empty when it wasn't watched).
    pub screen: &'a [Change],
    /// Mouse wheel turns.
    pub wheel: &'a [u64],
    /// Enter presses (a command run, a line ended).
    pub enters: &'a [u64],
    /// When the voice is heard: (from, to). Empty when there is no voice track.
    pub voice: &'a [(u64, u64)],
}

/// What the smart zoom follows, and how close it may go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomOptions {
    /// Strongest zoom (1.25 to 3).
    pub level: f32,
    /// Typing for a while.
    pub typing: bool,
    /// Several clicks in one place.
    pub clicks: bool,
    /// Where typing lands is read from the screen (the line that changes),
    /// not only from the text cursor or the mouse.
    pub screen: bool,
    /// A block of new output after a command (a terminal, a console, a result).
    pub output: bool,
    /// The mouse resting on something while you speak about it.
    pub hover: bool,
}

impl ZoomOptions {
    /// What the zoom did before it could read the screen: typing and clicks.
    pub fn basic(level: f32) -> Self {
        ZoomOptions { level, typing: true, clicks: true, screen: false, output: false, hover: false }
    }
}

const STEP_MS: u64 = 10;
/// Time to zoom in or out.
const RAMP_MS: u64 = 600;
/// How long the zoom stays after the last action of a group.
const HOLD_MS: u64 = 1500;
/// Shortest stay after the last action when the mouse goes away.
const MIN_HOLD_MS: u64 = 500;
/// The view starts moving to an action this much before it happens.
const LEAD_MS: u64 = 400;
/// Actions closer than this share one zoom.
const MERGE_MS: u64 = 3500;
/// Room kept around a zoom's actions, as a share of the frame.
const MARGIN: f32 = 0.2;
/// Zoom for actions spread too wide to fit (if the chosen level is higher).
const WIDE_LEVEL: f32 = 1.5;
/// Typing this long (first to last key) is worth a zoom.
const TYPING_MS: u64 = 1500;
/// Clicks worth a zoom: at least this many...
const CLICKS: usize = 3;
/// ...close enough together to be seen at this zoom.
const COMPACT_LEVEL: f32 = 2.0;
/// Least time between the end of a zoom and the start of the next.
const GAP_MS: u64 = 4000;
/// Most zooms in any minute.
const PER_MINUTE: usize = 4;
/// The mouse counts as in use this long after it last moved.
const MOUSE_FRESH_MS: u64 = 600;
/// How much a zoom steps back while it travels far (share of the zoom).
const DIP: f32 = 0.45;
/// A change on the screen counts for a key press this long around it.
const TYPED_BEFORE_MS: u64 = 150;
const TYPED_AFTER_MS: u64 = 600;
/// New output counts this long after Enter (or the last key).
const OUTPUT_AFTER_MS: u64 = 3000;
/// Output right after a click is a page or a panel opening: navigation.
const CLICK_QUIET_MS: u64 = 800;
/// Output smaller than this (share of the cells) is a line, not a block.
const OUTPUT_MIN_AREA: f32 = 0.006;
/// Output bigger than this is the whole view changing.
const OUTPUT_MAX_AREA: f32 = 0.45;
/// Output changes this close together are one block.
const OUTPUT_JOIN_MS: u64 = 1200;
/// The mouse resting this long is pointing at something.
const DWELL_MS: u64 = 1000;
/// It came from at least this far (share of the frame) in the last 1.5 s.
const DWELL_TRAVEL: f32 = 0.04;
/// Room shown around the resting mouse (share of the frame, each side).
const HOVER_ROOM: f32 = 0.07;
/// A resting mouse only gets a gentle zoom.
const HOVER_LEVEL: f32 = 1.5;
/// Output only zooms if it can be shown at least this much bigger.
const OUTPUT_MIN_FIT: f32 = 1.2;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    // Smootherstep: no sudden start or stop.
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A critically damped spring: follows a target without overshooting.
struct Spring {
    x: f32,
    v: f32,
    omega: f32,
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32) {
        let a = self.omega * self.omega * (target - self.x) - 2.0 * self.omega * self.v;
        self.v += a * dt;
        self.x += self.v * dt;
    }

    fn set(&mut self, x: f32) {
        self.x = x;
        self.v = 0.0;
    }
}

fn clean(points: &[Focus], duration_ms: u64) -> Vec<Focus> {
    let mut v: Vec<Focus> = points
        .iter()
        .filter(|e| e.x.is_finite() && e.y.is_finite() && e.t <= duration_ms)
        .map(|e| Focus { t: e.t, x: e.x.clamp(0.0, 1.0), y: e.y.clamp(0.0, 1.0) })
        .collect();
    v.sort_by_key(|e| e.t);
    v
}

/// What an action is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActKind {
    Click,
    Typing,
    Output,
    Hover,
}

/// Something worth seeing at `t`, in a box (shares of the frame).
#[derive(Clone, Copy, Debug)]
struct Act {
    t: u64,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    kind: ActKind,
}

impl Act {
    fn point(t: u64, x: f32, y: f32, kind: ActKind) -> Act {
        Act { t, x0: x, y0: y, x1: x, y1: y, kind }
    }
    fn center(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }
}

/// One zoom: its actions, when it is fully in and out, and how strong.
struct Group {
    first: u64,
    end: u64,
    level: f32,
    /// Where the view goes, from when: (time, x, y).
    anchors: Vec<(u64, f32, f32)>,
}

impl Group {
    /// 0 (not zoomed) to 1 (fully zoomed) at `t`.
    fn amount(&self, t: u64) -> f32 {
        let start = self.first.saturating_sub(RAMP_MS);
        if t < start || t > self.end + RAMP_MS {
            0.0
        } else if t < self.first {
            ease((t - start) as f32 / (self.first - start).max(1) as f32)
        } else if t <= self.end {
            1.0
        } else {
            1.0 - ease((t - self.end) as f32 / RAMP_MS as f32)
        }
    }
}

/// True when a group of actions is work worth a zoom: typing for a while,
/// several clicks that fit in a close view, a block of output, or the mouse
/// resting on something.
fn worth_a_zoom(acts: &[Act], fit: f32, level: f32) -> bool {
    let mut keys = acts.iter().filter(|e| e.kind == ActKind::Typing).map(|e| e.t);
    let typed = keys.next().zip(keys.next_back()).is_some_and(|(a, b)| b >= a + TYPING_MS);
    let clicks = acts.iter().filter(|e| e.kind == ActKind::Click).count();
    let output = acts.iter().any(|e| e.kind == ActKind::Output) && fit >= OUTPUT_MIN_FIT;
    let hover = acts.iter().any(|e| e.kind == ActKind::Hover);
    typed || (clicks >= CLICKS && fit >= COMPACT_LEVEL.min(level)) || output || hover
}

/// Where each key press shows on the screen: the change next to it (the
/// letters appearing), else where the text cursor or the mouse was.
fn typing_acts(typing: &[Focus], screen: &[Change], read_screen: bool) -> Vec<Act> {
    let mut lo = 0;
    typing
        .iter()
        .map(|f| {
            if read_screen {
                while lo < screen.len() && screen[lo].t + TYPED_BEFORE_MS < f.t {
                    lo += 1;
                }
                let near = screen[lo..]
                    .iter()
                    .take_while(|c| c.t <= f.t + TYPED_AFTER_MS)
                    .filter(|c| c.kind == Kind::Change && c.height() <= 0.2 && c.width() <= 0.6 && c.area < 0.05)
                    .min_by(|a, b| a.distance(f.x, f.y).total_cmp(&b.distance(f.x, f.y)));
                if let Some(c) = near {
                    return Act { t: f.t, x0: c.x0, y0: c.y0, x1: c.x1, y1: c.y1, kind: ActKind::Typing };
                }
            }
            Act::point(f.t, f.x, f.y, ActKind::Typing)
        })
        .collect()
}

/// Blocks of new output shortly after Enter (or typing), not after a click.
fn output_acts(screen: &[Change], enters: &[u64], typing: &[Focus], clicks: &[Focus]) -> Vec<Act> {
    let triggers: Vec<u64> = if enters.is_empty() { typing.iter().map(|f| f.t).collect() } else { enters.to_vec() };
    let after_trigger = |t: u64| {
        let i = triggers.partition_point(|&k| k <= t);
        i > 0 && t <= triggers[i - 1] + OUTPUT_AFTER_MS
    };
    let after_click = |t: u64| clicks.iter().any(|c| c.t <= t && t <= c.t + CLICK_QUIET_MS);
    let mut out: Vec<Act> = Vec::new();
    for c in screen {
        if c.kind != Kind::Change || c.area < OUTPUT_MIN_AREA || c.area > OUTPUT_MAX_AREA || c.height() < 0.05 {
            continue;
        }
        if !after_trigger(c.t) || after_click(c.t) {
            continue;
        }
        match out.last_mut() {
            Some(a) if c.t <= a.t + OUTPUT_JOIN_MS => {
                a.x0 = a.x0.min(c.x0);
                a.y0 = a.y0.min(c.y0);
                a.x1 = a.x1.max(c.x1);
                a.y1 = a.y1.max(c.y1);
            }
            _ => out.push(Act { t: c.t, x0: c.x0, y0: c.y0, x1: c.x1, y1: c.y1, kind: ActKind::Output }),
        }
    }
    out
}

/// The mouse brought somewhere and resting there while you speak (or
/// while something reacts under it).
fn hover_acts(moves: &[Focus], clicks: &[Focus], typing: &[Focus], screen: &[Change], voice: &[(u64, u64)], duration_ms: u64) -> Vec<Act> {
    if voice.is_empty() && screen.is_empty() {
        return Vec::new(); // nothing to tell pointing from resting
    }
    let mut out = Vec::new();
    for (i, m) in moves.iter().enumerate() {
        let until = moves.get(i + 1).map_or(duration_ms, |n| n.t);
        if until < m.t + DWELL_MS {
            continue;
        }
        // It came from somewhere: not a mouse left lying.
        let travelled = moves[..i]
            .iter()
            .rev()
            .take_while(|p| p.t + 1500 >= m.t)
            .map(|p| (p.x - m.x).abs().max((p.y - m.y).abs()))
            .fold(0.0f32, f32::max);
        if travelled < DWELL_TRAVEL {
            continue;
        }
        let busy = |list: &[Focus], before: u64, after: u64| list.iter().any(|c| c.t + before >= m.t && c.t <= m.t + after);
        if busy(clicks, 1500, DWELL_MS) || busy(typing, 1500, DWELL_MS) {
            continue;
        }
        let (a, b) = (m.t, m.t + DWELL_MS);
        let speaking = voice.iter().any(|&(v0, v1)| v0 < b && v1 > a);
        let reacts = screen.iter().any(|c| c.kind == Kind::Change && c.t + 300 >= a && c.t <= b + 500 && c.distance(m.x, m.y) < 0.08 && !c.is_tiny());
        if !(speaking || reacts) {
            continue;
        }
        let t = m.t + 700;
        out.push(Act {
            t,
            x0: (m.x - HOVER_ROOM).max(0.0),
            y0: (m.y - HOVER_ROOM).max(0.0),
            x1: (m.x + HOVER_ROOM).min(1.0),
            y1: (m.y + HOVER_ROOM).min(1.0),
            kind: ActKind::Hover,
        });
    }
    out
}

/// The automatic zoom of a whole video.
pub struct ZoomTrack {
    views: Vec<View>,
}

impl ZoomTrack {
    /// No zoom at all.
    pub fn none() -> Self {
        ZoomTrack { views: Vec::new() }
    }

    /// Zoom for typing and clicks in a video of `duration_ms`, at most
    /// `level` (1.25 to 3).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn build(actions: Actions, duration_ms: u64, level: f32) -> Self {
        Self::build_with(actions, duration_ms, ZoomOptions::basic(level))
    }

    /// Zoom for `actions` in a video of `duration_ms`, following what `opts` turns on.
    pub fn build_with(actions: Actions, duration_ms: u64, opts: ZoomOptions) -> Self {
        let level = if opts.level.is_finite() { opts.level.clamp(1.0, 4.0) } else { 1.0 };
        let clicks = clean(actions.clicks, duration_ms);
        let typing = clean(actions.typing, duration_ms);
        let moves = clean(actions.moves, duration_ms);
        let mut screen: Vec<Change> = actions.screen.iter().filter(|c| c.t <= duration_ms && c.x0.is_finite() && c.y0.is_finite()).copied().collect();
        screen.sort_by_key(|c| c.t);
        if level <= 1.0 || duration_ms == 0 {
            return Self::none();
        }
        let mut ev: Vec<Act> = Vec::new();
        if opts.clicks {
            ev.extend(clicks.iter().map(|f| Act::point(f.t, f.x, f.y, ActKind::Click)));
        }
        if opts.typing {
            ev.extend(typing_acts(&typing, &screen, opts.screen));
        }
        if opts.output && !screen.is_empty() {
            let mut enters: Vec<u64> = actions.enters.to_vec();
            enters.sort_unstable();
            ev.extend(output_acts(&screen, &enters, &typing, &clicks));
        }
        if opts.hover {
            ev.extend(hover_acts(&moves, &clicks, &typing, &screen, actions.voice, duration_ms));
        }
        ev.sort_by_key(|e| e.t);
        if ev.is_empty() {
            return Self::none();
        }
        // Scrolling, a new window or page: the view goes back out and a
        // zoom never spans one.
        let mut breaks: Vec<u64> = actions.wheel.iter().copied().filter(|&t| t <= duration_ms).collect();
        breaks.extend(screen.iter().filter(|c| matches!(c.kind, Kind::Scroll | Kind::Scene)).map(|c| c.t));
        breaks.sort_unstable();
        breaks.dedup();
        let break_between = |a: u64, b: u64| {
            let i = breaks.partition_point(|&t| t <= a);
            breaks.get(i).is_some_and(|&t| t <= b)
        };
        let next_break = |t: u64| breaks.get(breaks.partition_point(|&b| b <= t)).copied();

        // Actions close in time: (first index, last index).
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for (i, e) in ev.iter().enumerate() {
            match spans.last_mut() {
                Some(g) if e.t <= ev[g.1].t + MERGE_MS && !break_between(ev[g.1].t, e.t) => g.1 = i,
                _ => spans.push((i, i)),
            }
        }

        let mut groups: Vec<Group> = Vec::new();
        for &(a, b) in &spans {
            let acts = &ev[a..=b];
            let (mut x0, mut x1, mut y0, mut y1) = (1.0f32, 0.0f32, 1.0f32, 0.0f32);
            for e in acts {
                x0 = x0.min(e.x0);
                x1 = x1.max(e.x1);
                y0 = y0.min(e.y0);
                y1 = y1.max(e.y1);
            }
            // As strong as lets every action be seen, but not weaker than a
            // gentle zoom (it pans then).
            let fit = 1.0 / ((x1 - x0).max(y1 - y0) + MARGIN);
            let mut cap = level;
            if acts.iter().all(|e| e.kind == ActKind::Hover) {
                cap = cap.min(HOVER_LEVEL);
            }
            let only_output = acts.iter().all(|e| e.kind == ActKind::Output);
            // Output is shown whole: no panning over it.
            let lvl = if only_output { cap.min(fit) } else { cap.min(fit.max(WIDE_LEVEL.min(cap))) };
            if lvl <= 1.01 {
                continue;
            }
            let half = 0.5 / lvl;

            // The mouse going far from the last action ends the zoom early.
            let last = acts[acts.len() - 1];
            let (lx, ly) = last.center();
            let leave = moves
                .iter()
                .skip_while(|m| m.t <= last.t)
                .take_while(|m| m.t <= last.t + HOLD_MS)
                .find(|m| (m.x - lx).abs() > half * 1.5 || (m.y - ly).abs() > half * 1.5)
                .map(|m| m.t);
            let first = acts[0];
            if !worth_a_zoom(acts, fit, level) {
                continue;
            }
            // Just after a scroll or a new page: let it settle first.
            if breaks.iter().any(|&t| t <= first.t && t + RAMP_MS > first.t) {
                continue;
            }
            // Not right after another zoom, and not too many.
            if groups.last().is_some_and(|g| first.t < g.end + GAP_MS)
                || groups.iter().filter(|g| g.first + 60_000 > first.t).count() >= PER_MINUTE
            {
                continue;
            }
            let hold = if only_output { HOLD_MS * 2 } else { HOLD_MS };
            let mut end = leave.map_or(last.t + hold, |t| t.max(last.t + MIN_HOLD_MS));
            if let Some(t) = next_break(last.t) {
                end = end.min(t.max(last.t));
            }

            let mut anchors = Vec::new();
            let (fx, fy) = first.center();
            if fit >= lvl - 1e-4 {
                // Everything fits: one still view on the middle of it all.
                anchors.push((first.t.saturating_sub(RAMP_MS + LEAD_MS), (x0 + x1) / 2.0, (y0 + y1) / 2.0));
            } else {
                let mut cur = (fx, fy);
                anchors.push((first.t.saturating_sub(RAMP_MS + LEAD_MS), cur.0, cur.1));
                for e in &acts[1..] {
                    let (ex, ey) = e.center();
                    if (ex - cur.0).abs() > half * 0.6 || (ey - cur.1).abs() > half * 0.6 {
                        cur = (ex, ey);
                        anchors.push((e.t.saturating_sub(LEAD_MS), cur.0, cur.1));
                    }
                }
            }
            groups.push(Group { first: first.t, end, level: lvl, anchors });
        }
        if groups.is_empty() {
            return Self::none();
        }
        let anchors: Vec<(u64, f32, f32)> = groups.iter().flat_map(|g| g.anchors.iter().copied()).collect();

        let n = (duration_ms / STEP_MS + 1) as usize;
        let mut views = Vec::with_capacity(n);
        let dt = STEP_MS as f32 / 1000.0;
        let mut target = (anchors[0].1, anchors[0].2);
        let mut sx = Spring { x: target.0, v: 0.0, omega: 5.5 };
        let mut sy = Spring { x: target.1, v: 0.0, omega: 5.5 };
        let mut dip = Spring { x: 0.0, v: 0.0, omega: 9.0 };
        let (mut next, mut lo, mut mi) = (0, 0, 0);
        let mut mouse: Option<Focus> = None;
        for i in 0..n {
            let t = i as u64 * STEP_MS;
            while next < anchors.len() && anchors[next].0 <= t {
                target = (anchors[next].1, anchors[next].2);
                next += 1;
            }
            while mi < moves.len() && moves[mi].t <= t {
                mouse = Some(moves[mi]);
                mi += 1;
            }
            // How zoomed the groups around `t` want to be.
            while lo < groups.len() && groups[lo].end + RAMP_MS < t {
                lo += 1;
            }
            let mut want = 1.0f32;
            let mut k = 0.0f32;
            for g in groups[lo..].iter().take_while(|g| g.first.saturating_sub(RAMP_MS) <= t) {
                let a = g.amount(t);
                k = k.max(a);
                want = want.max(1.0 + (g.level - 1.0) * a);
            }

            if k < 0.001 {
                // Not zoomed: be where the next zoom starts.
                sx.set(target.0);
                sy.set(target.1);
                dip.set(0.0);
                views.push(View::FULL);
                continue;
            }
            let half = 0.5 / want;
            // Keep a moving mouse inside the middle of the view, following
            // it more briskly than a jump to the next action.
            let mut follow = false;
            if let Some(m) = mouse.filter(|m| t <= m.t + MOUSE_FRESH_MS) {
                let inner = half * 0.5;
                let kept = (target.0.clamp(m.x - inner, m.x + inner), target.1.clamp(m.y - inner, m.y + inner));
                follow = kept != target;
                target = kept;
            }
            let omega = if follow { 9.0 } else { 5.5 };
            sx.omega = omega;
            sy.omega = omega;
            sx.step(target.0, dt);
            sy.step(target.1, dt);
            // Far to go: step back a little while travelling.
            let far = (target.0 - sx.x).abs().max((target.1 - sy.x).abs()) / half;
            dip.step(((far - 0.7) / 1.5).clamp(0.0, 1.0), dt);
            let scale = 1.0 + (want - 1.0) * (1.0 - DIP * dip.x.clamp(0.0, 1.0));
            let half = 0.5 / scale;
            views.push(View { scale, cx: sx.x.clamp(half, 1.0 - half), cy: sy.x.clamp(half, 1.0 - half) });
        }
        ZoomTrack { views }
    }

    /// The view at `t_ms` (the whole frame outside the zoomed parts).
    pub fn at(&self, t_ms: f64) -> View {
        if self.views.is_empty() || !t_ms.is_finite() {
            return View::FULL;
        }
        let pos = (t_ms.max(0.0) / STEP_MS as f64).min((self.views.len() - 1) as f64);
        let i = pos.floor() as usize;
        let f = (pos - i as f64) as f32;
        let a = self.views[i];
        let b = self.views[(i + 1).min(self.views.len() - 1)];
        View { scale: a.scale + (b.scale - a.scale) * f, cx: a.cx + (b.cx - a.cx) * f, cy: a.cy + (b.cy - a.cy) * f }
    }

    /// True if the video is zoomed at some point.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_active(&self) -> bool {
        self.views.iter().any(|v| v.scale > 1.001)
    }
}

/// The horizontal path of a narrow window (`width` as a share of the frame)
/// that follows the mouse.
pub struct FollowTrack {
    xs: Vec<f32>,
    width: f32,
}

impl FollowTrack {
    /// `moves`: mouse positions over time (`t` in ms, `x` as a share).
    pub fn build(moves: &[Focus], duration_ms: u64, width: f32) -> Self {
        let width = width.clamp(0.01, 1.0);
        let half = width / 2.0;
        let mut mv: Vec<Focus> = moves.iter().filter(|m| m.x.is_finite()).copied().collect();
        mv.sort_by_key(|m| m.t);
        let n = (duration_ms / STEP_MS + 1) as usize;
        let start = mv.first().map_or(0.5, |m| m.x.clamp(0.0, 1.0));
        let mut anchor = start;
        let mut spring = Spring { x: start.clamp(half, 1.0 - half), v: 0.0, omega: 3.5 };
        let mut next = 0;
        let mut xs = Vec::with_capacity(n);
        let dt = STEP_MS as f32 / 1000.0;
        for i in 0..n {
            let t = i as u64 * STEP_MS;
            while next < mv.len() && mv[next].t <= t {
                let x = mv[next].x.clamp(0.0, 1.0);
                // Move only when the mouse leaves the middle of the window.
                if (x - anchor).abs() > width * 0.3 {
                    anchor = x;
                }
                next += 1;
            }
            spring.step(anchor.clamp(half, 1.0 - half), dt);
            xs.push(spring.x.clamp(half, 1.0 - half));
        }
        FollowTrack { xs, width }
    }

    /// Left edge and width of the window at `t_ms`, as shares of the frame.
    pub fn at(&self, t_ms: f64) -> (f32, f32) {
        if self.xs.is_empty() {
            return (0.5 - self.width / 2.0, self.width);
        }
        let pos = (t_ms.max(0.0) / STEP_MS as f64).min((self.xs.len() - 1) as f64);
        let i = pos.floor() as usize;
        let f = (pos - i as f64) as f32;
        let a = self.xs[i];
        let b = self.xs[(i + 1).min(self.xs.len() - 1)];
        (a + (b - a) * f - self.width / 2.0, self.width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(t: u64, x: f32, y: f32) -> Focus {
        Focus { t, x, y }
    }

    fn clicks(c: &[Focus]) -> Actions<'_> {
        Actions { clicks: c, ..Actions::default() }
    }

    fn typed(t: &[Focus]) -> Actions<'_> {
        Actions { typing: t, ..Actions::default() }
    }

    /// Typing every 250 ms for `n` beats from `t` at one place.
    fn keys(t: u64, n: u64, x: f32, y: f32) -> Vec<Focus> {
        (0..n).map(|i| click(t + i * 250, x, y)).collect()
    }

    /// No jumps between 10 ms samples.
    fn assert_smooth(z: &ZoomTrack, dur: u64) {
        let mut prev = z.at(0.0);
        for t in (0..dur).step_by(10) {
            let v = z.at(t as f64);
            assert!((v.scale - prev.scale).abs() < 0.05, "{t} {prev:?} {v:?}");
            assert!((v.cx - prev.cx).abs() < 0.02 && (v.cy - prev.cy).abs() < 0.02, "{t} {prev:?} {v:?}");
            prev = v;
        }
    }

    fn sees(v: View, x: f32, y: f32) -> bool {
        let (cx, cy, w, h) = v.crop(1000, 1000);
        let (px, py) = (x * 1000.0, y * 1000.0);
        px >= cx - 0.5 && px <= cx + w + 0.5 && py >= cy - 0.5 && py <= cy + h + 0.5
    }

    #[test]
    fn no_events_no_zoom() {
        let z = ZoomTrack::build(Actions::default(), 10_000, 2.0);
        assert_eq!(z.at(5000.0), View::FULL);
        assert!(!z.is_active());
        assert_eq!(ZoomTrack::build(clicks(&[click(1000, 0.5, 0.5)]), 10_000, 1.0).at(1000.0), View::FULL);
    }

    #[test]
    fn typing_zooms_in_holds_and_out() {
        let k = keys(3000, 9, 0.3, 0.4);
        let z = ZoomTrack::build(typed(&k), 12_000, 2.0);
        assert_eq!(z.at(1000.0).scale, 1.0);
        let mid = z.at(2700.0).scale;
        assert!(mid > 1.0 && mid < 2.0, "{mid}");
        let at = z.at(3000.0);
        assert!((at.scale - 2.0).abs() < 1e-4);
        assert!((at.cx - 0.3).abs() < 0.01 && (at.cy - 0.4).abs() < 0.01, "{at:?}");
        // Last key at 5000, held 1.5 s, then out.
        assert!((z.at(6400.0).scale - 2.0).abs() < 1e-4);
        assert_eq!(z.at(7200.0).scale, 1.0);
        assert!(z.is_active());
        assert_smooth(&z, 12_000);
    }

    #[test]
    fn lone_and_double_clicks_and_short_typing_do_not_zoom() {
        let one = [click(3000, 0.3, 0.4)];
        assert!(!ZoomTrack::build(clicks(&one), 10_000, 2.0).is_active());
        let two = [click(3000, 0.3, 0.4), click(3200, 0.3, 0.4)];
        assert!(!ZoomTrack::build(clicks(&two), 10_000, 2.0).is_active());
        // A word typed in a second: not worth it.
        let k = keys(3000, 4, 0.3, 0.4);
        assert!(!ZoomTrack::build(typed(&k), 10_000, 2.0).is_active());
    }

    #[test]
    fn clicks_spread_over_the_screen_do_not_zoom() {
        let ev = [click(2000, 0.2, 0.2), click(3000, 0.8, 0.8), click(4000, 0.5, 0.2), click(5000, 0.8, 0.82)];
        assert!(!ZoomTrack::build(clicks(&ev), 12_000, 2.0).is_active());
    }

    #[test]
    fn zooms_keep_a_pause_and_stay_few() {
        // Two typing bursts 2 s apart after the first zoom ends: one zoom.
        let mut k = keys(1000, 8, 0.3, 0.3);
        k.extend(keys(8000, 8, 0.7, 0.7));
        let z = ZoomTrack::build(typed(&k), 15_000, 2.0);
        assert!((z.at(1500.0).scale - 2.0).abs() < 1e-4);
        assert_eq!(z.at(8500.0).scale, 1.0);
        // A burst every 10 s: four zooms, none more within that minute.
        let k: Vec<Focus> = (0..7).flat_map(|i| keys(1000 + i * 10_000, 8, 0.5, 0.5)).collect();
        let z = ZoomTrack::build(typed(&k), 75_000, 2.0);
        let zoomed: Vec<bool> = (0..7).map(|i| z.at((1500 + i * 10_000) as f64).scale > 1.5).collect();
        assert_eq!(zoomed, [true, true, true, true, false, false, true]);
    }

    #[test]
    fn typing_spread_wide_zooms_less_and_pans() {
        let mut ev = keys(2000, 6, 0.2, 0.2);
        ev.extend(keys(3500, 6, 0.8, 0.8));
        ev.extend(keys(5000, 2, 0.8, 0.82));
        let z = ZoomTrack::build(typed(&ev), 12_000, 2.0);
        // Too wide to fit: a gentle zoom that never goes out in between.
        for t in (2000..6500).step_by(50) {
            let s = z.at(t as f64).scale;
            assert!(s > 1.2 && s <= 1.5 + 1e-4, "{t} {s}");
        }
        let early = z.at(2000.0);
        let late = z.at(5000.0);
        assert!(early.cx < 0.4 && late.cx > 0.6, "{early:?} {late:?}");
        assert!(sees(early, 0.2, 0.2) && sees(late, 0.8, 0.82));
        assert_eq!(z.at(9000.0).scale, 1.0);
        assert_smooth(&z, 12_000);
    }

    #[test]
    fn actions_that_fit_get_one_still_view() {
        let ev = [click(2000, 0.4, 0.5), click(2500, 0.55, 0.52), click(3000, 0.45, 0.5)];
        let z = ZoomTrack::build(clicks(&ev), 8000, 3.0);
        let first = z.at(2000.0);
        // Strong, but every click stays in view.
        assert!(first.scale > 2.5, "{first:?}");
        for t in (2000..4000).step_by(50) {
            let v = z.at(t as f64);
            assert_eq!(v, first, "{t}");
        }
        for e in &ev {
            assert!(sees(first, e.x, e.y), "{e:?}");
        }
    }

    #[test]
    fn typing_in_one_place_zooms_fully() {
        let typing: Vec<Focus> = (0..20).map(|i| click(2000 + i * 250, 0.3, 0.6)).collect();
        let z = ZoomTrack::build(Actions { typing: &typing, ..Actions::default() }, 12_000, 2.5);
        for t in (2000..6700).step_by(100) {
            assert!((z.at(t as f64).scale - 2.5).abs() < 1e-3, "{t}");
        }
    }

    #[test]
    fn the_mouse_stays_in_view() {
        let ev = [click(2000, 0.5, 0.5), click(2200, 0.5, 0.5), click(5000, 0.5, 0.5)];
        let moves: Vec<Focus> = (0..10).map(|i| click(2500 + i * 100, 0.5 + 0.045 * i as f32, 0.5)).collect();
        let z = ZoomTrack::build(Actions { clicks: &ev, moves: &moves, ..Actions::default() }, 8000, 2.0);
        // The mouse went right to 0.905: the view followed it.
        for t in (3500..4000).step_by(50) {
            assert!(sees(z.at(t as f64), 0.905, 0.5), "{t} {:?}", z.at(t as f64));
        }
        assert_smooth(&z, 8000);
        // Without the mouse moving, the same clicks don't pan.
        let still = ZoomTrack::build(clicks(&ev), 8000, 2.0);
        assert!((still.at(3800.0).cx - 0.5).abs() < 1e-3);
    }

    #[test]
    fn an_idle_mouse_does_not_pull_the_view_from_typing() {
        let typing: Vec<Focus> = (0..12).map(|i| click(3000 + i * 250, 0.3, 0.3)).collect();
        let moves = [click(500, 0.9, 0.9)];
        let z = ZoomTrack::build(Actions { typing: &typing, moves: &moves, ..Actions::default() }, 10_000, 2.0);
        let v = z.at(4000.0);
        assert!((v.cx - 0.3).abs() < 1e-3 && (v.cy - 0.3).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn a_lone_click_never_zooms_even_when_the_mouse_stays() {
        let ev = [click(2000, 0.5, 0.5)];
        let near = [click(2300, 0.52, 0.5)];
        let z = ZoomTrack::build(Actions { clicks: &ev, moves: &near, ..Actions::default() }, 6000, 2.0);
        assert!(!z.is_active());
    }

    #[test]
    fn moving_on_ends_the_zoom_early() {
        let ev = [click(2000, 0.5, 0.5), click(2200, 0.5, 0.5), click(2500, 0.5, 0.5)];
        let moves = [click(3000, 0.95, 0.95)];
        let z = ZoomTrack::build(Actions { clicks: &ev, moves: &moves, ..Actions::default() }, 8000, 2.0);
        assert_eq!(z.at(3700.0).scale, 1.0);
        let held = ZoomTrack::build(clicks(&ev), 8000, 2.0);
        assert!((held.at(3700.0).scale - 2.0).abs() < 1e-4);
        assert_smooth(&z, 8000);
    }

    #[test]
    fn a_long_trip_steps_back_a_little() {
        let typing: Vec<Focus> =
            (0..8).map(|i| click(2000 + i * 300, 0.15, 0.15)).chain((0..8).map(|i| click(5000 + i * 300, 0.85, 0.85))).collect();
        let z = ZoomTrack::build(Actions { typing: &typing, ..Actions::default() }, 12_000, 1.5);
        let lowest = (4000..6000).step_by(10).map(|t| z.at(t as f64).scale).fold(f32::MAX, f32::min);
        assert!(lowest < 1.45 && lowest > 1.15, "{lowest}");
        assert!((z.at(7000.0).scale - 1.5).abs() < 0.01);
        assert_smooth(&z, 12_000);
    }

    #[test]
    fn far_groups_zoom_twice() {
        let mut k = keys(1000, 8, 0.5, 0.5);
        k.extend(keys(9000, 8, 0.5, 0.5));
        let z = ZoomTrack::build(typed(&k), 15_000, 2.5);
        assert!((z.at(1000.0).scale - 2.5).abs() < 1e-4);
        assert_eq!(z.at(5500.0).scale, 1.0);
        assert!((z.at(9000.0).scale - 2.5).abs() < 1e-4);
    }

    #[test]
    fn view_stays_inside_the_frame() {
        let mut ev = keys(500, 8, 0.0, 1.0);
        ev.extend(keys(4000, 8, 1.0, 0.0));
        let z = ZoomTrack::build(typed(&ev), 8000, 2.0);
        for t in (0..8000).step_by(10) {
            let v = z.at(t as f64);
            let (x, y, w, h) = v.crop(1920, 1080);
            assert!(x >= 0.0 && y >= 0.0 && x + w <= 1920.01 && y + h <= 1080.01, "{t} {v:?}");
        }
        let (x, y, _, h) = z.at(500.0).crop(1920, 1080);
        assert_eq!((x, y + h), (0.0, 1080.0));
    }

    #[test]
    fn events_at_the_start_and_bad_values_are_fine() {
        let mut ev = keys(0, 8, 0.5, 0.5);
        ev.extend([click(100, f32::NAN, 0.5), click(50_000, 0.5, 0.5)]);
        let z = ZoomTrack::build(typed(&ev), 3000, 2.0);
        assert!((z.at(0.0).scale - 2.0).abs() < 1e-4);
        assert_eq!(z.at(f64::NAN), View::FULL);
        assert_eq!(z.at(1e12), z.at(3000.0));
    }

    #[test]
    fn crop_of_full_view_is_the_frame() {
        assert_eq!(View::FULL.crop(1280, 720), (0.0, 0.0, 1280.0, 720.0));
    }

    #[test]
    fn follow_moves_only_when_the_mouse_leaves_the_middle() {
        let w = 0.3;
        let moves = [
            click(0, 0.5, 0.5),
            click(1000, 0.55, 0.5), // inside: stays
            click(3000, 0.95, 0.5), // out: follows to the right edge
        ];
        let f = FollowTrack::build(&moves, 10_000, w);
        let (x, width) = f.at(2000.0);
        assert!((x + width / 2.0 - 0.5).abs() < 1e-3);
        let (x, width) = f.at(9000.0);
        assert!((x + width - 1.0).abs() < 0.01, "{x}");
        for t in (0..10_000).step_by(10) {
            let (x, width) = f.at(t as f64);
            assert!(x >= -1e-4 && x + width <= 1.0 + 1e-4);
        }
        // Smooth.
        let mut prev = f.at(0.0).0;
        for t in (0..10_000).step_by(10) {
            let x = f.at(t as f64).0;
            assert!((x - prev).abs() < 0.01);
            prev = x;
        }
        // No mouse: centred.
        let f = FollowTrack::build(&[], 1000, w);
        assert!((f.at(500.0).0 - 0.35).abs() < 1e-4);
    }

    fn change(t: u64, x0: f32, y0: f32, x1: f32, y1: f32, kind: Kind) -> Change {
        Change { t, x0, y0, x1, y1, area: (x1 - x0) * (y1 - y0) * 0.9, kind }
    }

    fn smart(level: f32) -> ZoomOptions {
        ZoomOptions { level, typing: true, clicks: true, screen: true, output: true, hover: true }
    }

    #[test]
    fn typing_goes_where_the_letters_appear() {
        // The text cursor isn't known (the mouse rests far away, at the
        // left), but the screen shows a line growing at the right.
        let typing: Vec<Focus> = keys(1000, 12, 0.1, 0.9);
        let screen: Vec<Change> =
            (0..12).map(|i| change(1000 + i * 250 + 50, 0.7 + i as f32 * 0.005, 0.40, 0.71 + i as f32 * 0.005, 0.43, Kind::Change)).collect();
        let a = Actions { typing: &typing, screen: &screen, ..Actions::default() };
        let z = ZoomTrack::build_with(a, 10_000, smart(2.0));
        let v = z.at(3500.0);
        assert!(v.scale > 1.9, "{v:?}");
        assert!(sees(v, 0.72, 0.41), "{v:?}");
        assert!(!sees(v, 0.1, 0.9), "{v:?}");
        // Without reading the screen it goes to the mouse.
        let blind = ZoomTrack::build_with(a, 10_000, ZoomOptions { screen: false, ..smart(2.0) });
        assert!(sees(blind.at(3500.0), 0.1, 0.9));
        // And typing turned off doesn't zoom at all.
        assert!(!ZoomTrack::build_with(a, 10_000, ZoomOptions { typing: false, ..smart(2.0) }).is_active());
    }

    #[test]
    fn output_after_a_command_is_shown_whole() {
        let typing = keys(1000, 4, 0.3, 0.8);
        let enters = [2100u64];
        // Ten lines printed under the prompt.
        let screen = [change(2500, 0.05, 0.45, 0.65, 0.85, Kind::Change), change(3000, 0.05, 0.5, 0.6, 0.9, Kind::Change)];
        let a = Actions { typing: &typing, enters: &enters, screen: &screen, ..Actions::default() };
        let z = ZoomTrack::build_with(a, 12_000, smart(3.0));
        let v = z.at(3200.0);
        assert!(v.scale > 1.2 && v.scale < 2.0, "{v:?}");
        for (x, y) in [(0.06, 0.46), (0.64, 0.89)] {
            assert!(sees(v, x, y), "{v:?} {x} {y}");
        }
        assert!(!ZoomTrack::build_with(a, 12_000, ZoomOptions { output: false, typing: false, ..smart(3.0) }).is_active());
        // The same change right after a click is a page opening: no zoom.
        let click = [Focus { t: 2400, x: 0.5, y: 0.1 }];
        let nav = Actions { clicks: &click, enters: &enters, screen: &screen, ..Actions::default() };
        assert!(!ZoomTrack::build_with(nav, 12_000, ZoomOptions { typing: false, ..smart(3.0) }).is_active());
    }

    #[test]
    fn a_resting_mouse_zooms_gently_while_you_speak() {
        // The mouse travels to (0.7, 0.3) and rests there for 2 s.
        let moves: Vec<Focus> = (0..10).map(|i| Focus { t: 1000 + i * 100, x: 0.2 + i as f32 * 0.055, y: 0.3 }).collect();
        let rest = moves.last().unwrap().t;
        let after = [Focus { t: rest + 2500, x: 0.1, y: 0.9 }];
        let all: Vec<Focus> = moves.iter().chain(after.iter()).copied().collect();
        let voice = [(rest - 200, rest + 2000)];
        let a = Actions { moves: &all, voice: &voice, ..Actions::default() };
        let z = ZoomTrack::build_with(a, 10_000, smart(3.0));
        let v = z.at((rest + 1200) as f64);
        assert!(v.scale > 1.2 && v.scale <= HOVER_LEVEL + 1e-3, "{v:?}");
        assert!(sees(v, 0.695, 0.3), "{v:?}");
        // Silent and nothing reacting under it: the mouse is only resting.
        assert!(!ZoomTrack::build_with(Actions { moves: &all, ..Actions::default() }, 10_000, smart(3.0)).is_active());
        assert!(!ZoomTrack::build_with(a, 10_000, ZoomOptions { hover: false, ..smart(3.0) }).is_active());
    }

    #[test]
    fn a_scroll_ends_the_zoom_and_none_starts_during_it() {
        let typing = keys(1000, 16, 0.5, 0.5);
        let wheel = [3000u64];
        let a = Actions { typing: &typing, wheel: &wheel, ..Actions::default() };
        let z = ZoomTrack::build_with(a, 12_000, smart(2.0));
        assert!(z.at(2500.0).scale > 1.5);
        // Fully out soon after the wheel turns, though typing goes on.
        assert!(z.at(3000.0 + RAMP_MS as f64 + 20.0).scale < 1.01, "{:?}", z.at(3700.0));
        // A new page (Scene) does the same.
        let screen = [change(3000, 0.0, 0.0, 1.0, 1.0, Kind::Scene)];
        let b = Actions { typing: &typing, screen: &screen, ..Actions::default() };
        assert!(ZoomTrack::build_with(b, 12_000, smart(2.0)).at(3700.0).scale < 1.01);
    }

    #[test]
    fn clicks_can_be_left_out() {
        let ev = [click(1000, 0.3, 0.3), click(1500, 0.32, 0.31), click(2000, 0.31, 0.33)];
        assert!(ZoomTrack::build_with(clicks(&ev), 8000, smart(2.0)).is_active());
        assert!(!ZoomTrack::build_with(clicks(&ev), 8000, ZoomOptions { clicks: false, ..smart(2.0) }).is_active());
    }

}
