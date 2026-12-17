//! Automatic zoom and the camera path of the vertical (Shorts) copy.
//!
//! Zoom: clicks and typing are grouped (events less than ~2.7 s apart go
//! together). Each group zooms in smoothly so the zoom is complete at its
//! first event, follows the events while they last and zooms back out 1.5 s
//! after the last one. The view pans only when an event falls outside the
//! middle of what is shown, with a spring so it never jumps.
//!
//! Shorts: a 9:16 window that follows the mouse across the screen, slowly
//! and only once the mouse leaves its middle.
//!
//! Both are computed once for the whole video (every 10 ms) and read back
//! with `at`. Platform independent.

/// Something that happened at a place in the video: `t` in ms, `x`, `y` as
/// shares (0 to 1) of the video's width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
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

const STEP_MS: u64 = 10;
/// Time to zoom in or out.
const RAMP_MS: u64 = 600;
/// How long the zoom stays after the last event of a group.
const HOLD_MS: u64 = 1500;
/// The view starts moving to an event this much before it happens.
const LEAD_MS: u64 = 400;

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

    /// Zoom for `events` in a video of `duration_ms`, at most `level` (1.5,
    /// 2, 2.5…).
    pub fn build(events: &[Focus], duration_ms: u64, level: f32) -> Self {
        let level = if level.is_finite() { level.clamp(1.0, 4.0) } else { 1.0 };
        let mut ev: Vec<Focus> = events
            .iter()
            .filter(|e| e.x.is_finite() && e.y.is_finite() && e.t <= duration_ms)
            .map(|e| Focus { t: e.t, x: e.x.clamp(0.0, 1.0), y: e.y.clamp(0.0, 1.0) })
            .collect();
        ev.sort_by_key(|e| e.t);
        if ev.is_empty() || level <= 1.0 || duration_ms == 0 {
            return Self::none();
        }

        // Groups of events close in time: (first index, last index).
        let mut groups: Vec<(usize, usize)> = Vec::new();
        for (i, e) in ev.iter().enumerate() {
            match groups.last_mut() {
                Some(g) if e.t <= ev[g.1].t + HOLD_MS + 2 * RAMP_MS => g.1 = i,
                _ => groups.push((i, i)),
            }
        }

        // Where the view should go: a new anchor only when an event is out of
        // the middle of the zoomed view around the current one.
        let half_view = 0.5 / level;
        let mut anchors: Vec<(u64, f32, f32)> = Vec::new();
        for &(a, b) in &groups {
            let mut cur = (ev[a].x, ev[a].y);
            anchors.push((ev[a].t.saturating_sub(RAMP_MS + LEAD_MS), cur.0, cur.1));
            for e in &ev[a + 1..=b] {
                let out = (e.x - cur.0).abs() > half_view * 0.6 || (e.y - cur.1).abs() > half_view * 0.6;
                if out {
                    cur = (e.x, e.y);
                    anchors.push((e.t.saturating_sub(LEAD_MS), cur.0, cur.1));
                }
            }
        }

        let amount = |t: u64| -> f32 {
            let mut best = 0.0f32;
            for &(a, b) in &groups {
                let first = ev[a].t;
                let full_end = ev[b].t + HOLD_MS;
                let start = first.saturating_sub(RAMP_MS);
                let v = if t < start || t > full_end + RAMP_MS {
                    0.0
                } else if t < first {
                    ease((t - start) as f32 / (first - start).max(1) as f32)
                } else if t <= full_end {
                    1.0
                } else {
                    1.0 - ease((t - full_end) as f32 / RAMP_MS as f32)
                };
                best = best.max(v);
            }
            best
        };

        let n = (duration_ms / STEP_MS + 1) as usize;
        let mut views = Vec::with_capacity(n);
        let mut sx = Spring { x: anchors[0].1, v: 0.0, omega: 7.0 };
        let mut sy = Spring { x: anchors[0].2, v: 0.0, omega: 7.0 };
        let mut next = 0;
        let mut target = (anchors[0].1, anchors[0].2);
        let dt = STEP_MS as f32 / 1000.0;
        for i in 0..n {
            let t = i as u64 * STEP_MS;
            while next < anchors.len() && anchors[next].0 <= t {
                target = (anchors[next].1, anchors[next].2);
                next += 1;
            }
            let k = amount(t);
            if k < 0.001 {
                // Not zoomed: be where the next zoom starts.
                sx.x = target.0;
                sx.v = 0.0;
                sy.x = target.1;
                sy.v = 0.0;
            } else {
                sx.step(target.0, dt);
                sy.step(target.1, dt);
            }
            let scale = 1.0 + (level - 1.0) * k;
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

    #[test]
    fn no_events_no_zoom() {
        let z = ZoomTrack::build(&[], 10_000, 2.0);
        assert_eq!(z.at(5000.0), View::FULL);
        assert!(!z.is_active());
        assert_eq!(ZoomTrack::build(&[click(1000, 0.5, 0.5)], 10_000, 1.0).at(1000.0), View::FULL);
    }

    #[test]
    fn one_click_zooms_in_holds_and_out() {
        let z = ZoomTrack::build(&[click(3000, 0.3, 0.4)], 10_000, 2.0);
        assert_eq!(z.at(1000.0).scale, 1.0);
        let mid = z.at(2700.0).scale;
        assert!(mid > 1.0 && mid < 2.0, "{mid}");
        let at = z.at(3000.0);
        assert!((at.scale - 2.0).abs() < 1e-4);
        assert!((at.cx - 0.3).abs() < 0.01 && (at.cy - 0.4).abs() < 0.01, "{at:?}");
        assert!((z.at(4400.0).scale - 2.0).abs() < 1e-4);
        assert_eq!(z.at(5200.0).scale, 1.0);
        assert!(z.is_active());
        // Smooth: no big jump between 10 ms samples.
        let mut prev = z.at(0.0);
        for t in (0..10_000).step_by(10) {
            let v = z.at(t as f64);
            assert!((v.scale - prev.scale).abs() < 0.05);
            assert!((v.cx - prev.cx).abs() < 0.02 && (v.cy - prev.cy).abs() < 0.02);
            prev = v;
        }
    }

    #[test]
    fn close_events_stay_zoomed_and_pan() {
        let ev = [click(2000, 0.2, 0.2), click(3500, 0.8, 0.8), click(5000, 0.8, 0.82)];
        let z = ZoomTrack::build(&ev, 12_000, 2.0);
        for t in (2000..6500).step_by(50) {
            assert!((z.at(t as f64).scale - 2.0).abs() < 1e-3, "{t}");
        }
        let early = z.at(2000.0);
        let late = z.at(5000.0);
        assert!(early.cx < 0.35 && late.cx > 0.65, "{early:?} {late:?}");
        assert_eq!(z.at(9000.0).scale, 1.0);
    }

    #[test]
    fn small_moves_inside_the_view_do_not_pan() {
        let ev = [click(2000, 0.5, 0.5), click(2500, 0.55, 0.52), click(3000, 0.45, 0.5)];
        let z = ZoomTrack::build(&ev, 8000, 2.0);
        for t in (2000..4000).step_by(50) {
            let v = z.at(t as f64);
            assert!((v.cx - 0.5).abs() < 1e-3 && (v.cy - 0.5).abs() < 1e-3, "{t} {v:?}");
        }
    }

    #[test]
    fn far_groups_zoom_twice() {
        let z = ZoomTrack::build(&[click(1000, 0.5, 0.5), click(9000, 0.5, 0.5)], 15_000, 2.5);
        assert!((z.at(1000.0).scale - 2.5).abs() < 1e-4);
        assert_eq!(z.at(5500.0).scale, 1.0);
        assert!((z.at(9000.0).scale - 2.5).abs() < 1e-4);
    }

    #[test]
    fn view_stays_inside_the_frame() {
        let ev = [click(500, 0.0, 1.0), click(4000, 1.0, 0.0)];
        let z = ZoomTrack::build(&ev, 8000, 2.0);
        for t in (0..8000).step_by(10) {
            let v = z.at(t as f64);
            let (x, y, w, h) = v.crop(1920, 1080);
            assert!(x >= 0.0 && y >= 0.0 && x + w <= 1920.01 && y + h <= 1080.01, "{t} {v:?}");
        }
        let (x, y, w, h) = z.at(500.0).crop(1920, 1080);
        assert_eq!((x, y + h), (0.0, 1080.0));
        assert!((w - 960.0).abs() < 0.1);
    }

    #[test]
    fn events_at_the_start_and_bad_values_are_fine() {
        let ev = [click(0, 0.5, 0.5), click(100, f32::NAN, 0.5), click(50_000, 0.5, 0.5)];
        let z = ZoomTrack::build(&ev, 3000, 2.0);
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
