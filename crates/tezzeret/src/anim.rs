//! Windows slide to where the layout puts them instead of jumping there. Only
//! what is drawn moves: the desk, and with it every test, sees the end at once.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use cosmic_tree::{Axis, Point, Rect};

use crate::desk::WindowId;

#[derive(Debug, Clone, Copy)]
struct Tween {
    from: Rect,
    to: Rect,
    start: Instant,
}

impl Tween {
    fn settled(at: Rect, now: Instant) -> Self {
        Self {
            from: at,
            to: at,
            start: now,
        }
    }

    fn progress(&self, now: Instant, length: Duration) -> f64 {
        if self.from == self.to || length.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.start).as_secs_f64() / length.as_secs_f64()).min(1.0)
    }

    fn at(&self, now: Instant, length: Duration) -> Rect {
        let t = ease_out(self.progress(now, length));
        let mix = |a: i32, b: i32| a + (f64::from(b - a) * t).round() as i32;
        Rect::new(
            mix(self.from.x, self.to.x),
            mix(self.from.y, self.to.y),
            mix(self.from.w, self.to.w),
            mix(self.from.h, self.to.h),
        )
    }
}

/// Fast at first, gentle at the end: things look like they arrive.
fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

#[derive(Debug, Default)]
pub struct Tweens {
    length: Duration,
    windows: HashMap<WindowId, Tween>,
}

/// Where the layout wants a window, and whether it may slide there.
pub struct Aim {
    pub id: WindowId,
    pub rect: Rect,
    /// Following the pointer, say, which mustn't lag behind it.
    pub jump: bool,
}

impl Tweens {
    pub fn new(length: Duration) -> Self {
        Self {
            length,
            windows: HashMap::new(),
        }
    }

    /// Everything on screen, once per layout. A window that wasn't on screen
    /// before appears where it belongs, rather than flying in from wherever
    /// it last was.
    pub fn aim(&mut self, aims: impl IntoIterator<Item = Aim>, now: Instant) {
        let mut windows = HashMap::new();
        for Aim { id, rect, jump } in aims {
            let tween = match self.windows.get(&id) {
                Some(t) if t.to == rect && !jump => *t,
                Some(t) if !jump => Tween {
                    from: t.at(now, self.length),
                    to: rect,
                    start: now,
                },
                _ => Tween::settled(rect, now),
            };
            windows.insert(id, tween);
        }
        self.windows = windows;
    }

    /// Where to draw it now.
    pub fn at(&self, id: WindowId, now: Instant) -> Option<Rect> {
        self.windows.get(&id).map(|t| t.at(now, self.length))
    }

    pub fn is_moving(&self, id: WindowId, now: Instant) -> bool {
        self.windows
            .get(&id)
            .is_some_and(|t| t.progress(now, self.length) < 1.0)
    }

    pub fn any_moving(&self, now: Instant) -> bool {
        self.windows
            .values()
            .any(|t| t.progress(now, self.length) < 1.0)
    }
}

/// A monitor going from one workspace to the next: the one it showed moves
/// out along the workspace axis, the new one comes in behind it.
#[derive(Debug, Clone)]
pub struct Slide {
    pub monitor: Rect,
    axis: Axis,
    /// The new workspace comes from further along the axis.
    forwards: bool,
    start: Instant,
    length: Duration,
    /// Still drawn while they go, where they were.
    pub leaving: Vec<(WindowId, Rect)>,
}

impl Slide {
    pub fn new(
        monitor: Rect,
        axis: Axis,
        forwards: bool,
        leaving: Vec<(WindowId, Rect)>,
        now: Instant,
        length: Duration,
    ) -> Self {
        Self {
            monitor,
            axis,
            forwards,
            start: now,
            length,
            leaving,
        }
    }

    fn progress(&self, now: Instant) -> f64 {
        if self.length.is_zero() {
            return 1.0;
        }
        let t = now.saturating_duration_since(self.start).as_secs_f64() / self.length.as_secs_f64();
        ease_out(t.min(1.0))
    }

    pub fn is_done(&self, now: Instant) -> bool {
        self.progress(now) >= 1.0
    }

    pub fn is_leaving(&self, w: WindowId) -> bool {
        self.leaving.iter().any(|(id, _)| *id == w)
    }

    pub fn holds(&self, r: Rect) -> bool {
        self.monitor.contains(Point {
            x: r.x + r.w / 2,
            y: r.y + r.h / 2,
        })
    }

    fn shift(&self, r: Rect, by: f64) -> Rect {
        let sign = if self.forwards { 1.0 } else { -1.0 };
        let d = (sign * by * f64::from(self.monitor.length(self.axis))).round() as i32;
        match self.axis {
            Axis::Column => Rect::new(r.x, r.y + d, r.w, r.h),
            Axis::Row => Rect::new(r.x + d, r.y, r.w, r.h),
        }
    }

    /// Where a window of the new workspace is drawn.
    pub fn coming(&self, r: Rect, now: Instant) -> Rect {
        self.shift(r, 1.0 - self.progress(now))
    }

    /// Where a window of the old workspace is drawn.
    pub fn going(&self, r: Rect, now: Instant) -> Rect {
        self.shift(r, -self.progress(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspaces_slide_past_each_other() {
        let t0 = Instant::now();
        let monitor = Rect::new(0, 0, 1000, 500);
        let w = Rect::new(10, 10, 100, 100);
        let s = Slide::new(monitor, Axis::Column, true, vec![], t0, 100 * MS);
        // The new one starts a whole monitor further down, the old one where it was.
        assert_eq!(s.coming(w, t0), Rect::new(10, 510, 100, 100));
        assert_eq!(s.going(w, t0), w);
        assert_eq!(s.coming(w, t0 + 100 * MS), w);
        assert_eq!(s.going(w, t0 + 100 * MS), Rect::new(10, -490, 100, 100));
        assert!(s.is_done(t0 + 100 * MS));

        let back = Slide::new(monitor, Axis::Row, false, vec![], t0, 100 * MS);
        assert_eq!(back.coming(w, t0), Rect::new(-990, 10, 100, 100));
        assert!(back.holds(w) && !back.holds(Rect::new(1200, 0, 10, 10)));
    }

    #[test]
    fn a_slide_knows_the_windows_it_draws_leaving() {
        let monitor = Rect::new(0, 0, 1000, 500);
        let going = (WindowId(1), Rect::new(10, 10, 100, 100));
        let s = Slide::new(
            monitor,
            Axis::Row,
            true,
            vec![going],
            Instant::now(),
            100 * MS,
        );
        assert!(s.is_leaving(WindowId(1)));
        assert!(!s.is_leaving(WindowId(2)));
    }

    const MS: Duration = Duration::from_millis(1);

    fn aim(id: u32, rect: Rect) -> Aim {
        Aim {
            id: WindowId(id),
            rect,
            jump: false,
        }
    }

    #[test]
    fn slides_from_where_it_was() {
        let t0 = Instant::now();
        let mut t = Tweens::new(100 * MS);
        let a = Rect::new(0, 0, 100, 100);
        let b = Rect::new(200, 0, 100, 100);
        t.aim([aim(1, a)], t0);
        assert_eq!(t.at(WindowId(1), t0), Some(a));
        assert!(!t.any_moving(t0));

        t.aim([aim(1, b)], t0);
        assert_eq!(t.at(WindowId(1), t0), Some(a));
        let mid = t.at(WindowId(1), t0 + 50 * MS).unwrap();
        assert!(mid.x > 100 && mid.x < 200, "eased past halfway: {mid:?}");
        assert!(t.is_moving(WindowId(1), t0 + 50 * MS));
        assert_eq!(t.at(WindowId(1), t0 + 100 * MS), Some(b));
        assert!(!t.any_moving(t0 + 100 * MS));
    }

    #[test]
    fn the_same_aim_again_doesnt_restart_it() {
        let t0 = Instant::now();
        let mut t = Tweens::new(100 * MS);
        let b = Rect::new(200, 0, 100, 100);
        t.aim([aim(1, Rect::new(0, 0, 100, 100))], t0);
        t.aim([aim(1, b)], t0);
        t.aim([aim(1, b)], t0 + 90 * MS);
        assert_eq!(t.at(WindowId(1), t0 + 100 * MS), Some(b));
    }

    #[test]
    fn a_new_aim_midway_starts_from_where_it_is() {
        let t0 = Instant::now();
        let mut t = Tweens::new(100 * MS);
        t.aim([aim(1, Rect::new(0, 0, 100, 100))], t0);
        t.aim([aim(1, Rect::new(200, 0, 100, 100))], t0);
        let mid = t.at(WindowId(1), t0 + 50 * MS).unwrap();
        t.aim([aim(1, Rect::new(0, 0, 100, 100))], t0 + 50 * MS);
        assert_eq!(t.at(WindowId(1), t0 + 50 * MS), Some(mid));
    }

    #[test]
    fn jumps_and_newcomers_dont_slide() {
        let t0 = Instant::now();
        let mut t = Tweens::new(100 * MS);
        let b = Rect::new(200, 0, 100, 100);
        t.aim([aim(1, Rect::new(0, 0, 100, 100))], t0);
        t.aim(
            [
                Aim {
                    id: WindowId(1),
                    rect: b,
                    jump: true,
                },
                aim(2, b),
            ],
            t0,
        );
        assert_eq!(t.at(WindowId(1), t0), Some(b));
        assert_eq!(t.at(WindowId(2), t0), Some(b));
        assert!(!t.any_moving(t0));
    }

    #[test]
    fn off_screen_forgets_where_it_was() {
        let t0 = Instant::now();
        let mut t = Tweens::new(100 * MS);
        t.aim([aim(1, Rect::new(0, 0, 100, 100))], t0);
        t.aim([], t0);
        let b = Rect::new(200, 0, 100, 100);
        t.aim([aim(1, b)], t0);
        assert_eq!(t.at(WindowId(1), t0), Some(b));
    }

    #[test]
    fn zero_length_is_off() {
        let t0 = Instant::now();
        let mut t = Tweens::new(Duration::ZERO);
        let b = Rect::new(200, 0, 100, 100);
        t.aim([aim(1, Rect::new(0, 0, 100, 100))], t0);
        t.aim([aim(1, b)], t0);
        assert_eq!(t.at(WindowId(1), t0), Some(b));
        assert!(!t.any_moving(t0));
    }
}
