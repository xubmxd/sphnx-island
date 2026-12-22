//! Motion primitives.
//!
//! These mirror the island's QML reference: the outline (width/height/radius)
//! and content opacity/scale are 400 ms `Easing.OutQuint` property animations.
//! OutQuint moves most of the distance early and then settles slowly, which is
//! what gives the transition its long, soft tail instead of a short snap.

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

/// Symmetric ease in/out (slow start, fast middle, soft finish) used for Top Bar popup
/// collapse so it does not lose most of its height in the first frame.
pub fn in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - u * u * u / 2.0
    }
}

/// Qt `Easing.OutBack` with `overshoot: 0.45` (calendar note card reveal).
pub fn out_back_045(t: f32) -> f32 {
    let s = 0.45;
    let t = t.clamp(0.0, 1.0) - 1.0;
    t * t * ((s + 1.0) * t + s) + 1.0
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
    fn jump_is_instant() {
        let mut t = Tween::new(0.0, 0.4, out_quint);
        t.set(1.0);
        t.step(0.1);
        t.jump(0.7);
        assert_eq!(t.value(), 0.7);
        assert!(t.done());
    }
    #[test]
    fn in_out_cubic_eases_both_ends() {
        assert!((in_out_cubic(0.0) - 0.0).abs() < 1e-6);
        assert!((in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        assert!((in_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!(in_out_cubic(0.1) < 0.01 && in_out_cubic(0.9) > 0.99);
    }

}
