//! Camera tours (#212): the view goes round the model by itself, or glides through the project's saved views.
//! Any orbit, pan, zoom or other view takes over at once.

use glam::DVec3;
use shapecraft_render::Camera;

use super::{Anim, Workspace};

/// Once round the turntable.
const TURN_S: f64 = 14.0;
/// From one saved view to the next, and how long it rests at each.
const LEG_S: f64 = 2.4;
const REST_S: f64 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourKind {
    /// Round and round, until it's stopped.
    Turntable,
    /// From here through the saved views in order, ending at the last.
    SavedViews,
}

/// A tour under way. The view's own animation (`Workspace::anim`) stands in for it, so everything that stops one or
/// waits for one to finish does the same with a tour.
pub(crate) struct Tour {
    pub(crate) kind: TourKind,
    start: f64,
    /// Where it began, then the saved views.
    stops: Vec<Camera>,
}

impl Tour {
    /// The camera `t` seconds in, and whether that's the end.
    fn at(&self, t: f64) -> Option<(Camera, bool)> {
        let first = *self.stops.first()?;
        match self.kind {
            TourKind::Turntable => {
                let turned = (t / TURN_S).fract() * std::f64::consts::TAU;
                Some((Camera { yaw: first.yaw + turned, ..first }, false))
            }
            TourKind::SavedViews => {
                let legs = self.stops.len().saturating_sub(1);
                let leg = (t / (LEG_S + REST_S)).max(0.0) as usize;
                if leg >= legs {
                    return Some((*self.stops.last()?, true));
                }
                let along = (t - leg as f64 * (LEG_S + REST_S)) / LEG_S;
                Some((Camera::lerp(&self.stops[leg], &self.stops[leg + 1], along), leg + 1 == legs && along >= 1.0))
            }
        }
    }
}

impl Workspace {
    /// The tour the view is on, if any.
    pub fn touring(&self) -> Option<TourKind> {
        let tour = self.tour.as_ref()?;
        self.anim.is_some_and(|a| a.start == tour.start && a.duration.is_infinite()).then_some(tour.kind)
    }

    /// There's something to play: two saved views or more.
    pub fn can_tour_views(&self) -> bool {
        self.session.doc.saved_views.iter().flatten().count() > 1
    }

    /// Starts a tour, or stops the one that's running when it's asked for again.
    pub fn toggle_tour(&mut self, kind: TourKind) {
        let running = self.touring();
        self.stop_tour();
        if running == Some(kind) {
            return;
        }
        let mut from = self.camera;
        let mut stops = Vec::new();
        match kind {
            TourKind::Turntable => {
                // As an orbit does, it leaves a flat view.
                from.ortho = 0.0;
                stops.push(from);
            }
            TourKind::SavedViews if !self.can_tour_views() => {
                self.toast("Save at least two views first");
                return;
            }
            TourKind::SavedViews => {
                stops.push(from);
                for v in self.session.doc.saved_views.iter().flatten() {
                    let mut c = from;
                    c.target = DVec3::from_array(v.target);
                    (c.yaw, c.pitch, c.distance, c.ortho, c.roll) = (v.yaw, v.pitch, v.distance, v.ortho, v.roll);
                    c.fov_y = self.settings.lens().unwrap_or(c.fov_y);
                    self.settings.apply_view(&mut c);
                    stops.push(c);
                }
            }
        }
        self.anim = Some(Anim { from, to: from, start: self.now, duration: f64::INFINITY, settle: false });
        self.tour = Some(Tour { kind, start: self.now, stops });
    }

    /// Stops where it is.
    pub fn stop_tour(&mut self) {
        if self.touring().is_some() {
            self.anim = None;
        }
        self.tour = None;
    }

    /// This frame of the tour: whether there was one.
    pub(super) fn step_tour(&mut self) -> bool {
        if self.touring().is_none() {
            self.tour = None;
            return false;
        }
        let Some((camera, done)) = self.tour.as_ref().and_then(|t| t.at(self.now - t.start)) else { return false };
        self.camera = camera;
        if done {
            self.stop_tour();
        }
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn workspace() -> Workspace {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        Workspace::new(shapecraft_engine::Session::new(kernel, "Tour"), crate::settings::Settings::default())
    }

    fn at(ws: &mut Workspace, now: f64) -> bool {
        ws.now = now;
        ws.step_animation()
    }

    #[test]
    fn a_turntable_goes_round_until_something_takes_over() {
        let mut ws = workspace();
        ws.now = 100.0;
        let start = ws.camera;
        ws.toggle_tour(TourKind::Turntable);
        assert_eq!(ws.touring(), Some(TourKind::Turntable));
        assert!(at(&mut ws, 100.0 + TURN_S / 2.0));
        assert!((ws.camera.yaw - start.yaw - std::f64::consts::PI).abs() < 1e-9);
        assert_eq!((ws.camera.target, ws.camera.distance, ws.camera.pitch), (start.target, start.distance, start.pitch));
        assert!(at(&mut ws, 100.0 + TURN_S * 7.0) && ws.touring().is_some(), "it keeps going");
        // An orbit clears the animation, as every way of moving the view does.
        ws.anim = None;
        let held = ws.camera;
        assert!(!at(&mut ws, 100.0 + TURN_S * 7.5) && ws.touring().is_none() && ws.camera == held);
        // Another view chosen meanwhile wins, and the tour doesn't come back after it.
        ws.toggle_tour(TourKind::Turntable);
        ws.standard_view(shapecraft_render::StandardView::Top);
        assert_eq!(ws.touring(), None);
        at(&mut ws, 1e6);
        assert!(!at(&mut ws, 1e6 + 1.0) && ws.camera.is_ortho());
        // Asked for twice, it stops.
        ws.toggle_tour(TourKind::Turntable);
        ws.toggle_tour(TourKind::Turntable);
        assert_eq!(ws.touring(), None);
    }

    #[test]
    fn saved_views_play_in_order_and_end_at_the_last() {
        let mut ws = workspace();
        ws.toggle_tour(TourKind::SavedViews);
        assert_eq!(ws.touring(), None, "nothing saved yet");
        for (slot, yaw) in [(2, 0.5), (5, 1.5), (7, 2.5)] {
            let view = json!({ "target": [slot, 0, 0], "yaw": yaw, "pitch": 0.3, "distance": 100.0 + yaw, "ortho": 0, "roll": 0 });
            ws.run("save_view", json!({ "slot": slot, "view": view })).unwrap();
        }
        let steps = ws.session.doc.history.len();
        ws.now = 10.0;
        ws.toggle_tour(TourKind::SavedViews);
        for (leg, yaw) in [(1, 0.5), (2, 1.5)] {
            assert!(at(&mut ws, 10.0 + f64::from(leg) * (LEG_S + REST_S) - REST_S / 2.0));
            assert!((ws.camera.yaw - yaw).abs() < 1e-9, "{} rests at {yaw}", ws.camera.yaw);
        }
        // Smoothly: no jump from one frame to the next anywhere along the way.
        ws.stop_tour();
        ws.now = 20.0;
        ws.toggle_tour(TourKind::SavedViews);
        let mut last = ws.camera;
        for k in 1..=(60.0 * 3.0 * (LEG_S + REST_S)) as u32 {
            at(&mut ws, 20.0 + f64::from(k) / 60.0);
            assert!((ws.camera.yaw - last.yaw).abs() < 0.05 && (ws.camera.distance - last.distance).abs() < 5.0, "frame {k}");
            last = ws.camera;
        }
        assert_eq!(ws.touring(), None);
        assert!((ws.camera.yaw - 2.5).abs() < 1e-9 && ws.saved_view_here() == Some(7));
        assert_eq!(ws.session.doc.history.len(), steps, "a tour changes nothing in the project");
    }
}
