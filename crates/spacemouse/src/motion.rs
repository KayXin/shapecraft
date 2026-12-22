//! From how far the puck is pushed to how far things move.

use crate::{Axes, Input};

/// A hand resting on the puck, or one that doesn't come back quite to its middle.
const DEAD: f64 = 0.05;
/// Above 1 a light touch moves finely and a hard push still goes fast.
const CURVE: f64 = 1.6;
/// The longest step: a frame that took longer than this mustn't throw the view across the room.
const MAX_DT: f64 = 0.1;
/// The first frame of a movement doesn't know how long the puck has been off its rest.
const FIRST_DT: f64 = 1.0 / 60.0;

/// The speed one axis asks for, −1..1: nothing in the dead zone, then rising from zero.
pub fn shape(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let past = ((v.abs().min(1.0) - DEAD) / (1.0 - DEAD)).max(0.0);
    past.powf(CURVE).copysign(v)
}

/// What to move by this frame: for each axis of [`Axes`], seconds at full speed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    pub slide: [f64; 3],
    pub turn: [f64; 3],
    /// How hard it's being turned right now, 0–1.
    pub turning: f64,
}

/// A movement under way.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    seq: u64,
    /// When the last report came.
    seen: f64,
    /// The last frame that moved.
    last: Option<f64>,
}

impl Motion {
    /// The movement since the last frame, `now` in seconds; `None` once the puck is let go or falls silent. Asked again
    /// every frame while it answers, it covers the same way at any frame rate.
    pub fn step(&mut self, input: &Input, now: f64) -> Option<Step> {
        if input.seq != self.seq {
            self.seq = input.seq;
            self.seen = now;
        }
        let silent = now - self.seen > input.hold;
        if !now.is_finite() || silent || !input.axes.moved() {
            self.last = None;
            return None;
        }
        let dt = self.last.map_or(FIRST_DT, |l| now - l).clamp(0.0, MAX_DT);
        self.last = Some(now);
        let Axes { slide, turn } = input.axes;
        Some(Step {
            slide: slide.map(|v| shape(v) * dt),
            turn: turn.map(|v| shape(v) * dt),
            turning: turn.iter().map(|v| shape(*v).abs()).fold(0.0, f64::max),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(axes: Axes, seq: u64) -> Input {
        Input { axes, seq, hold: 0.25, pressed: vec![] }
    }

    const PUSH: Axes = Axes { slide: [0.6, 0.0, -0.4], turn: [0.0, 1.0, 0.0] };

    #[test]
    fn the_curve() {
        assert_eq!(shape(0.0), 0.0);
        assert_eq!(shape(DEAD), 0.0);
        assert_eq!(shape(-DEAD), 0.0);
        assert!(shape(DEAD + 0.001) < 0.001, "no jump at the edge of the dead zone");
        assert_eq!((shape(1.0), shape(-1.0), shape(7.0)), (1.0, -1.0, 1.0));
        assert!(shape(0.5) < 0.5 && shape(0.5) > 0.2);
        assert!((0..100).all(|i| shape(f64::from(i) / 100.0) <= shape(f64::from(i + 1) / 100.0)));
        assert!([f64::NAN, f64::INFINITY, f64::NEG_INFINITY].iter().all(|v| shape(*v) == 0.0));
    }

    /// A second of holding the puck goes equally far at 24, 60 and 240 frames a second.
    #[test]
    fn the_frame_rate_doesnt_matter() {
        let far = |fps: u32| {
            let mut m = Motion::default();
            let mut sum = [0.0; 2];
            for k in 0..=fps {
                let s = m.step(&held(PUSH, u64::from(k) + 1), f64::from(k) / f64::from(fps)).unwrap_or_default();
                if k > 0 {
                    sum[0] += s.slide[0];
                    sum[1] += s.turn[1];
                }
            }
            sum
        };
        for fps in [24, 60, 240] {
            let [slide, turn] = far(fps);
            assert!((slide - shape(0.6)).abs() < 1e-9 && (turn - 1.0).abs() < 1e-9, "{fps}: {slide} {turn}");
        }
    }

    #[test]
    fn letting_go_stops_at_once() {
        let mut m = Motion::default();
        assert!(m.step(&held(PUSH, 1), 1.0).is_some());
        assert_eq!(m.step(&held(Axes::default(), 2), 1.01), None);
    }

    #[test]
    fn silence_stops_it() {
        let mut m = Motion::default();
        assert!(m.step(&held(PUSH, 1), 1.0).is_some());
        assert!(m.step(&held(PUSH, 1), 1.2).is_some());
        assert_eq!(m.step(&held(PUSH, 1), 1.3), None);
        assert_eq!(m.step(&held(PUSH, 1), 9.0), None);
        // It's back: from a standstill, not from where it left off.
        let s = m.step(&held(PUSH, 2), 9.5).unwrap_or_default();
        assert!((s.turn[1] - FIRST_DT).abs() < 1e-12);
    }

    #[test]
    fn a_long_frame_or_a_wild_clock_moves_little() {
        let mut m = Motion::default();
        let mut i = held(PUSH, 1);
        i.hold = 100.0;
        assert!(m.step(&i, 1.0).is_some());
        assert_eq!(m.step(&i, 6.0).map(|s| s.turn[1]), Some(MAX_DT));
        assert_eq!(m.step(&i, 5.0).map(|s| s.turn[1]), Some(0.0), "never backwards");
        assert_eq!(m.step(&i, f64::NAN), None);
        i.axes.slide[0] = f64::NAN;
        assert!(m.step(&i, 5.1).is_some_and(|s| s.slide[0] == 0.0));
    }
}
