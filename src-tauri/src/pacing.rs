//! Timing of the video track.
//!
//! Captured frames keep their own capture time. The ticker fills real gaps
//! only (a still screen sends no frames), with repeats placed on the
//! captured frames' timeline, between them and never ahead of them.
//!
//! Before 0.5.2 a repeat was stamped with the wall clock as soon as one
//! frame interval had passed. With the camera bubble on, that fired between
//! almost every pair of captured frames, so the video got extra frames
//! stamped ahead of the next captured one, which then had to be squeezed in
//! right after it: the recording stuttered.

/// Times are in 100 ns units on the file's timeline.
const HNS_PER_SEC: i64 = 10_000_000;

#[derive(Debug, Clone)]
pub struct Pacer {
    interval: i64,
    /// Time of the last frame written to the file.
    last: Option<i64>,
}

impl Pacer {
    pub fn new(fps: u32) -> Self {
        Self { interval: HNS_PER_SEC / fps.max(1) as i64, last: None }
    }

    /// A new file starts its own timeline.
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// The time for a captured frame stamped `t`, and whether it had to be
    /// moved to stay after the previous frame (that should not happen; it is
    /// counted in the log).
    pub fn captured(&mut self, t: i64) -> (i64, bool) {
        let t = t.max(0);
        let time = match self.last {
            Some(last) if t <= last => last + (self.interval / 4).max(1),
            _ => t,
        };
        self.last = Some(time);
        (time, time != t)
    }

    /// When nothing was written for `since` (wall clock, 100 ns), the time
    /// for a repeated frame if one is due after a gap of `after`. It falls on
    /// whole frame intervals after the last frame and never past `since`, so
    /// a captured frame that arrives later is always after it.
    pub fn repeat_due(&self, since: i64, after: i64) -> Option<i64> {
        let last = self.last?;
        if since < after.max(self.interval) {
            return None;
        }
        Some(last + (since / self.interval).max(1) * self.interval)
    }

    /// Records a repeated frame written at `time` (from `repeat_due`).
    pub fn repeated(&mut self, time: i64) {
        self.last = Some(time);
    }

    /// The first frame of a new file is written at `time`.
    pub fn started_at(&mut self, time: i64) {
        self.last = Some(time);
    }

    /// The gap after which the ticker repeats a frame: one and a half frames
    /// with the camera on (so the bubble keeps moving on a still screen),
    /// otherwise `still` (the screen hasn't changed for a while).
    pub fn repeat_after(&self, camera: bool, still: i64) -> i64 {
        if camera {
            self.interval * 3 / 2
        } else {
            still
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 10_000;

    /// Runs a recording: captured frames at `frames` (wall time = capture
    /// time + `latency`), ticker checks every `tick`, until `end`. Returns
    /// the written times and how many were repeats or moved.
    fn run(fps: u32, camera: bool, frames: &[i64], latency: impl Fn(usize) -> i64, tick: i64, end: i64) -> (Vec<i64>, usize, usize) {
        let mut p = Pacer::new(fps);
        let after = p.repeat_after(camera, 500 * MS);
        let mut out = Vec::new();
        let (mut repeats, mut moved) = (0, 0);
        let mut last_write_wall: Option<i64> = None;
        let mut events: Vec<(i64, Option<usize>)> = frames.iter().enumerate().map(|(i, &t)| (t + latency(i), Some(i))).collect();
        let mut w = 0;
        while w <= end {
            events.push((w, None));
            w += tick;
        }
        events.sort_by_key(|e| (e.0, e.1.is_none()));
        for (wall, ev) in events {
            match ev {
                Some(i) => {
                    let (t, m) = p.captured(frames[i]);
                    moved += m as usize;
                    out.push(t);
                    last_write_wall = Some(wall);
                }
                None => {
                    let Some(lw) = last_write_wall else { continue };
                    if let Some(t) = p.repeat_due(wall - lw, after) {
                        p.repeated(t);
                        out.push(t);
                        repeats += 1;
                        last_write_wall = Some(wall);
                    }
                }
            }
        }
        (out, repeats, moved)
    }

    fn increasing(v: &[i64]) -> bool {
        v.windows(2).all(|w| w[1] > w[0])
    }

    #[test]
    fn moving_screen_with_camera_gets_no_extra_frames() {
        // 60 Hz screen paced to 30 fps: a frame every 33.3 ms, delivered with
        // a jittery 5–25 ms delay; the ticker checks every 16 ms.
        let frames: Vec<i64> = (0..300).map(|i| i * 333_333).collect();
        let (out, repeats, moved) = run(30, true, &frames, |i| (5 + (i as i64 * 7) % 20) * MS, 16 * MS, 10_000 * MS);
        assert_eq!(repeats, 0);
        assert_eq!(moved, 0);
        assert!(increasing(&out));
        assert_eq!(out.len(), 300);
    }

    #[test]
    fn slow_capture_with_camera_still_gets_no_extra_frames() {
        // The delay grows steadily to 60 ms: the wall clock drifts away from
        // the capture times, which must not trigger repeats.
        let frames: Vec<i64> = (0..300).map(|i| i * 333_333).collect();
        let (out, repeats, moved) = run(30, true, &frames, |i| (i as i64).min(60) * MS, 8 * MS, 10_000 * MS);
        assert_eq!(repeats, 0);
        assert_eq!(moved, 0);
        assert!(increasing(&out));
    }

    #[test]
    fn still_screen_with_camera_is_filled_at_the_frame_rate() {
        // One frame, then a still screen for 1 s: repeats keep the bubble moving.
        let (out, repeats, moved) = run(30, true, &[0], |_| 10 * MS, 5 * MS, 1000 * MS);
        assert!(increasing(&out));
        assert_eq!(moved, 0);
        assert!((18..=31).contains(&repeats), "repeats = {repeats}");
        for w in out.windows(2) {
            assert!(w[1] - w[0] >= 333_333 - 1, "gap {}", w[1] - w[0]);
        }
    }

    #[test]
    fn frame_after_a_pause_in_the_screen_stays_in_order() {
        // Frames stop for 200 ms, repeats fill in, then frames resume.
        let mut frames: Vec<i64> = (0..10).map(|i| i * 333_333).collect();
        frames.extend((16..30).map(|i| i * 333_333));
        let (out, repeats, moved) = run(30, true, &frames, |i| (10 + (i as i64 * 3) % 15) * MS, 7 * MS, 1200 * MS);
        assert!(repeats >= 3);
        assert_eq!(moved, 0);
        assert!(increasing(&out));
    }

    #[test]
    fn without_camera_only_a_long_still_screen_repeats() {
        let frames: Vec<i64> = (0..60).map(|i| i * 333_333).collect();
        let (_, repeats, _) = run(30, false, &frames, |_| 10 * MS, 100 * MS, 2000 * MS);
        assert_eq!(repeats, 0);
        let (out, repeats, _) = run(30, false, &[0], |_| 10 * MS, 100 * MS, 2000 * MS);
        assert!((3..=4).contains(&repeats), "repeats = {repeats}");
        assert!(increasing(&out));
    }

    #[test]
    fn a_frame_behind_the_last_one_is_moved_after_it() {
        let mut p = Pacer::new(30);
        assert_eq!(p.captured(1000), (1000, false));
        assert_eq!(p.captured(900), (1000 + 333_333 / 4, true));
        p.reset();
        assert_eq!(p.captured(-5), (0, false));
        assert_eq!(p.repeat_due(10 * 333_333, 0), Some(10 * 333_333));
    }
}
