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
//! Only work worth seeing up close gets a zoom: typing for a while, or
//! several clicks in one small area. Lone clicks, double clicks and clicks
//! spread over the screen are navigation and stay unzoomed. Zooms keep a
//! pause between them and there are at most four a minute, so the view
//! doesn't keep going in and out.
//!
//! Shorts: a 9:16 window that follows the mouse across the screen, slowly
//! and only once the mouse leaves its middle.
//!
//! Both are computed once for the whole video (every 10 ms) and read back
//! with `at`. Platform independent.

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

/// True when a group of actions (place, is a click) is work worth a zoom:
/// typing for a while, or several clicks that fit in a close view.
fn worth_a_zoom(acts: &[(Focus, bool)], fit: f32, level: f32) -> bool {
    let mut keys = acts.iter().filter(|e| !e.1).map(|e| e.0.t);
    let typed = keys.next().zip(keys.next_back()).is_some_and(|(a, b)| b >= a + TYPING_MS);
    let clicks = acts.iter().filter(|e| e.1).count();
    typed || (clicks >= CLICKS && fit >= COMPACT_LEVEL.min(level))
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

    /// Zoom for `actions` in a video of `duration_ms`, at most `level` (1.25
    /// to 3).
    pub fn build(actions: Actions, duration_ms: u64, level: f32) -> Self {
        let level = if level.is_finite() { level.clamp(1.0, 4.0) } else { 1.0 };
        let clicks = clean(actions.clicks, duration_ms);
        let typing = clean(actions.typing, duration_ms);
        let moves = clean(actions.moves, duration_ms);
        // (place, is a click)
        let mut ev: Vec<(Focus, bool)> =
            clicks.iter().map(|&f| (f, true)).chain(typing.iter().map(|&f| (f, false))).collect();
        ev.sort_by_key(|e| e.0.t);
        if ev.is_empty() || level <= 1.0 || duration_ms == 0 {
            return Self::none();
        }

        // Actions close in time: (first index, last index).
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for (i, e) in ev.iter().enumerate() {
            match spans.last_mut() {
                Some(g) if e.0.t <= ev[g.1].0.t + MERGE_MS => g.1 = i,
                _ => spans.push((i, i)),
            }
        }

        let mut groups: Vec<Group> = Vec::new();
        for &(a, b) in &spans {
            let acts = &ev[a..=b];
            let (mut x0, mut x1, mut y0, mut y1) = (1.0f32, 0.0f32, 1.0f32, 0.0f32);
            for (f, _) in acts {
                x0 = x0.min(f.x);
                x1 = x1.max(f.x);
                y0 = y0.min(f.y);
                y1 = y1.max(f.y);
            }
            // As strong as lets every action be seen, but not weaker than a
            // gentle zoom (it pans then).
            let fit = 1.0 / ((x1 - x0).max(y1 - y0) + MARGIN);
            let lvl = level.min(fit.max(WIDE_LEVEL.min(level)));
            let half = 0.5 / lvl;

            // The mouse going far from the last action ends the zoom early.
            let last = acts[acts.len() - 1].0;
            let leave = moves
                .iter()
                .skip_while(|m| m.t <= last.t)
                .take_while(|m| m.t <= last.t + HOLD_MS)
                .find(|m| (m.x - last.x).abs() > half * 1.5 || (m.y - last.y).abs() > half * 1.5)
                .map(|m| m.t);
            let first = acts[0].0;
            if !worth_a_zoom(acts, fit, level) {
                continue;
            }
            // Not right after another zoom, and not too many.
            if groups.last().is_some_and(|g| first.t < g.end + GAP_MS)
                || groups.iter().filter(|g| g.first + 60_000 > first.t).count() >= PER_MINUTE
            {
                continue;
            }
            let end = leave.map_or(last.t + HOLD_MS, |t| t.max(last.t + MIN_HOLD_MS));

            let mut anchors = Vec::new();
            if fit >= lvl - 1e-4 {
                // Everything fits: one still view on the middle of it all.
                anchors.push((first.t.saturating_sub(RAMP_MS + LEAD_MS), (x0 + x1) / 2.0, (y0 + y1) / 2.0));
            } else {
                let mut cur = (first.x, first.y);
                anchors.push((first.t.saturating_sub(RAMP_MS + LEAD_MS), cur.0, cur.1));
                for (e, _) in &acts[1..] {
                    if (e.x - cur.0).abs() > half * 0.6 || (e.y - cur.1).abs() > half * 0.6 {
                        cur = (e.x, e.y);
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
}
