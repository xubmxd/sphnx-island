//! Motion primitives.
//!
//! These mirror the island's QML reference: the outline (width/height/radius)
//! and content opacity/scale are 400 ms `Easing.OutQuint` property animations.
//! OutQuint moves most of the distance early and then settles slowly, which is
//! what gives the transition its long, soft tail instead of a short snap.


/// Shared motion duration tokens.
pub const FAST: f32 = 0.15;
pub const BASE: f32 = 0.24;
pub const SLOW: f32 = 0.4;

/// A property animation: from -> to over `dur` seconds with `ease`.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    pub from: f32,
    pub to: f32,
    /// Elapsed seconds.
    pub t: f32,
    pub dur: f32,
    pub ease: Ease,
}

pub type Ease = fn(f32) -> f32;

pub fn out_quad(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u
}

pub fn out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub fn out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u * u
}

/// QML default easing (`Easing.Linear`).
pub fn linear(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

pub fn in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

/// Qt `Easing.OutBack` with `overshoot: 0.45` (calendar note card reveal).
pub fn out_back_045(t: f32) -> f32 {
    let s = 0.45;
    let t = t.clamp(0.0, 1.0) - 1.0;
    t * t * ((s + 1.0) * t + s) + 1.0
}

/// Critically damped spring. Exact solution, stable for any dt.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub to: f32,
    /// Stiffness in rad/s. 16.0 settles in about 0.4 s.
    pub w: f32,
}

impl Spring {
    /// Starts settled at `v`.
    pub fn new(v: f32) -> Self {
        Spring {
            x: v,
            v: 0.0,
            to: v,
            w: 16.0,
        }
    }

    pub fn value(&self) -> f32 {
        self.x
    }

    /// Retarget without resetting velocity: an interrupted animation keeps its momentum.
    pub fn set(&mut self, to: f32) {
        self.to = to;
    }

    /// Jump to `v` with no animation.
    pub fn jump(&mut self, v: f32) {
        self.x = v;
        self.to = v;
        self.v = 0.0;
    }

    pub fn step(&mut self, dt: f32) {
        let d = self.x - self.to;
        let k = (self.v + self.w * d) * dt;
        let e = (-self.w * dt).exp();
        self.x = self.to + (d + k) * e;
        self.v = (self.v - self.w * k) * e;
        if self.done() {
            self.x = self.to;
            self.v = 0.0;
        }
    }

    pub fn done(&self) -> bool {
        (self.x - self.to).abs() < 0.1 && self.v.abs() < 2.0
    }
}

impl Tween {
    /// Starts settled at `v`.
    pub fn new(v: f32, dur: f32, ease: Ease) -> Self {
        Tween {
            from: v,
            to: v,
            t: dur,
            dur,
            ease,
        }
    }

    pub fn value(&self) -> f32 {
        if self.t >= self.dur {
            self.to
        } else {
            self.from + (self.to - self.from) * (self.ease)(self.t / self.dur)
        }
    }

    /// Retarget like QML's `Behavior`: a new animation starts from the current
    /// value and runs the full duration again. No-op while the target is unchanged.
    pub fn set(&mut self, to: f32) {
        if (to - self.to).abs() > 1e-4 {
            self.from = self.value();
            self.to = to;
            self.t = 0.0;
        }
    }

    /// Jump to `v` with no animation.
    pub fn jump(&mut self, v: f32) {
        self.from = v;
        self.to = v;
        self.t = self.dur;
    }

    /// Start a fresh animation, even if the target is unchanged.
    pub fn restart(&mut self, from: f32, to: f32) {
        self.from = from;
        self.to = to;
        self.t = 0.0;
    }

    pub fn step(&mut self, dt: f32) {
        if self.t < self.dur {
            self.t = (self.t + dt).min(self.dur);
        }
    }

    pub fn done(&self) -> bool {
        self.t >= self.dur
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_back_overshoots_then_settles() {
        assert!(out_back_045(0.0).abs() < 1e-6);
        assert!((out_back_045(1.0) - 1.0).abs() < 1e-6);
        let peak = (0..=100)
            .map(|i| out_back_045(i as f32 / 100.0))
            .fold(0.0f32, f32::max);
        assert!(peak > 1.0 && peak < 1.2);
        assert!((in_cubic(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn endpoints() {
        let mut t = Tween::new(0.0, 0.4, out_quint);
        assert_eq!(t.value(), 0.0);
        assert!(t.done());
        t.set(1.0);
        assert_eq!(t.value(), 0.0);
        assert!(!t.done());
        for _ in 0..24 {
            t.step(1.0 / 60.0);
        }
        assert!((t.value() - 1.0).abs() < 1e-6);
        assert!(t.done());
    }

    #[test]
    fn out_quint_is_mostly_done_early() {
        // The long tail is the point: 97% of the way at half the duration.
        assert!(out_quint(0.5) > 0.96);
        assert!(out_quint(0.25) > 0.75);
        assert!(out_quint(0.0) == 0.0);
        assert!(out_quint(1.0) == 1.0);
    }

    #[test]
    fn retarget_restarts_from_current_value() {
        let mut t = Tween::new(0.0, 0.4, out_quint);
        t.set(100.0);
        t.step(0.2);
        let mid = t.value();
        assert!(mid > 0.0 && mid < 100.0);
        t.set(0.0);
        // No pop: the new animation starts exactly where the old one was.
        assert!((t.value() - mid).abs() < 1e-4);
        assert!(!t.done());
    }

    #[test]
    fn spring_reaches_target() {
        let mut s = Spring::new(0.0);
        s.set(100.0);
        for _ in 0..120 {
            s.step(1.0 / 60.0);
        }
        assert!((s.value() - 100.0).abs() < 1e-3);
        assert!(s.done());
        assert_eq!(s.x, 100.0);
        assert_eq!(s.v, 0.0);
    }

    #[test]
    fn spring_retarget_keeps_velocity() {
        let mut s = Spring::new(0.0);
        s.set(100.0);
        for _ in 0..10 {
            s.step(1.0 / 60.0);
        }
        let v = s.v;
        assert!(v > 0.0);
        s.set(50.0);
        assert_eq!(s.v, v, "retargeting must not reset velocity");
        let x = s.x;
        s.step(1.0 / 60.0);
        assert!(s.x > x, "momentum carries past the retarget");
    }

    #[test]
    fn spring_large_dt_stays_finite() {
        let mut s = Spring::new(0.0);
        s.set(100.0);
        s.step(1000.0);
        assert!(s.x.is_finite() && s.v.is_finite());
        assert!(s.done());
        assert_eq!(s.x, 100.0);
    }

    #[test]
    fn jump_is_instant() {
        let mut t = Tween::new(0.0, 0.4, out_quint);
        t.set(1.0);
        t.step(0.1);
        t.jump(0.7);
        assert_eq!(t.value(), 0.7);
        assert!(t.done());
    }
    #[test]
    fn out_quad_moves_on_the_first_frame_and_lands_softly() {
        // Top Bar collapse curve: ~16% of the way after one 60 Hz frame (a dead start reads as
        // lag) while the last 25% of the duration only covers ~6% of the distance (no whip).
        assert!(out_quad(0.0) == 0.0 && out_quad(1.0) == 1.0);
        assert!(out_quad(1.0 / 12.0) > 0.1 && out_quad(1.0 / 12.0) < 0.3);
        assert!(1.0 - out_quad(0.75) < 0.1);
        assert!(out_quad(0.5) < 0.8);
    }

}
