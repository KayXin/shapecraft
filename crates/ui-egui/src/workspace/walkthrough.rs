//! First-person architectural Walkthrough Mode: WASD / Arrows to walk, Q/E up/down, Shift sprint,
//! mouse/touch drag to look around, optional wall/floor collision, and instant one-click release.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::DVec3;
use shapecraft_render::Camera;

use super::Workspace;
use crate::theme::{self, Tokens, radius};

/// Active Walkthrough state on `Workspace`.
#[derive(Clone, Debug)]
pub(crate) struct Walkthrough {
    pub active: bool,
    /// Walking speed in mm/s (auto-scaled to model size when entering).
    pub speed: f64,
    /// Prevent walking through visible solid bodies / below the floor.
    pub collide: bool,
    /// Camera before entering Walkthrough, restored by "Reset View".
    pub saved_camera: Option<Camera>,
}

impl Default for Walkthrough {
    fn default() -> Self {
        Self { active: false, speed: 120.0, collide: true, saved_camera: None }
    }
}

impl Workspace {
    /// Toggles first-person Walkthrough Mode on or off.
    pub fn toggle_walkthrough(&mut self) {
        if self.walkthrough.active {
            self.exit_walkthrough(false);
            return;
        }
        self.stop_tour();
        self.anim = None;
        self.anim_playing = false;
        self.walkthrough.saved_camera = Some(self.camera);
        // Scale walking speed naturally to the project's size (e.g. ~0.35× bounding diagonal per second).
        let extent = self.session.doc.bounds().map_or(100.0, |(lo, hi)| (hi - lo).length().max(20.0));
        self.walkthrough.speed = (extent * 0.35).clamp(20.0, 5000.0);
        // Switch smoothly to perspective first-person framing from current eye.
        self.camera.ortho = 0.0;
        self.camera.roll = 0.0;
        self.walkthrough.active = true;
    }

    /// Leaves Walkthrough Mode; if `restore` is true, snaps back to the pre-walkthrough CAD view.
    pub fn exit_walkthrough(&mut self, restore: bool) {
        self.walkthrough.active = false;
        if restore && let Some(cam) = self.walkthrough.saved_camera.take() {
            self.animate_to(cam);
        }
    }

    /// Handles first-person WASD/Arrow movement and mouse-look while Walkthrough is active.
    /// Returns true if mouse drag was consumed by first-person look.
    pub(crate) fn step_walkthrough(&mut self, ui: &Ui, vp_resp: &egui::Response) -> bool {
        if !self.walkthrough.active {
            return false;
        }
        // Escape exits cleanly.
        if !self.field_had_keys && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.exit_walkthrough(false);
            return true;
        }
        let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1) as f64;
        let mut consumed_drag = false;

        // First-person look-around: rotates camera around the EYE (keeps eye fixed!).
        let delta = vp_resp.drag_delta();
        if delta != egui::Vec2::ZERO
            && (vp_resp.dragged_by(egui::PointerButton::Primary) || vp_resp.dragged_by(egui::PointerButton::Secondary))
        {
            let eye = self.camera.eye();
            let dist = self.camera.distance.max(1.0);
            self.camera.ortho = 0.0;
            self.camera.roll = 0.0;
            self.camera.yaw += delta.x as f64 * 0.0055;
            self.camera.pitch = (self.camera.pitch + delta.y as f64 * 0.0055).clamp(-1.48, 1.48);
            self.camera.target = eye - self.camera.back() * dist;
            consumed_drag = true;
        }

        // Keyboard locomotion (only when no text box has focus).
        if !self.field_had_keys && !self.popup_had_keys {
            let (fwd, back, left, right, up, down, sprint) = ui.input(|i| {
                (
                    i.key_down(egui::Key::W) || i.key_down(egui::Key::ArrowUp),
                    i.key_down(egui::Key::S) || i.key_down(egui::Key::ArrowDown),
                    i.key_down(egui::Key::A) || i.key_down(egui::Key::ArrowLeft),
                    i.key_down(egui::Key::D) || i.key_down(egui::Key::ArrowRight),
                    i.key_down(egui::Key::E) || i.key_down(egui::Key::PageUp),
                    i.key_down(egui::Key::Q) || i.key_down(egui::Key::PageDown),
                    i.modifiers.shift,
                )
            });
            let (cam_r, _) = self.camera.basis();
            let cam_f = -self.camera.back();
            let flat_f = DVec3::new(cam_f.x, cam_f.y, 0.0).normalize_or(cam_f);
            let flat_r = DVec3::new(cam_r.x, cam_r.y, 0.0).normalize_or(cam_r);

            let mut dir = DVec3::ZERO;
            if fwd {
                dir += flat_f;
            }
            if back {
                dir -= flat_f;
            }
            if right {
                dir += flat_r;
            }
            if left {
                dir -= flat_r;
            }
            if up {
                dir += DVec3::Z;
            }
            if down {
                dir -= DVec3::Z;
            }
            if dir.length_squared() > 1e-6 {
                let speed = self.walkthrough.speed * if sprint { 2.5 } else { 1.0 };
                let step = dir.normalize() * speed * dt;
                let eye = self.camera.eye();
                let mut next_eye = eye + step;
                if self.walkthrough.collide {
                    next_eye = self.clamp_walk_collision(eye, next_eye);
                }
                let actual = next_eye - eye;
                self.camera.target += actual;
                ui.ctx().request_repaint();
            }
        }
        consumed_drag
    }

    /// Lightweight wall & floor collision so Walkthrough stops cleanly at solid walls/floors instead of clipping through.
    fn clamp_walk_collision(&self, from: DVec3, mut to: DVec3) -> DVec3 {
        let floor_z = self.session.doc.bounds().map_or(0.0, |(lo, _)| lo.z);
        let clearance = (self.walkthrough.speed * 0.05).clamp(2.0, 25.0);
        if to.z < floor_z + clearance {
            to.z = floor_z + clearance;
        }
        let step = to - from;
        let len = step.length();
        if len < 1e-6 {
            return to;
        }
        let dir = step / len;
        // Stop before penetrating any visible body's triangle along the motion ray.
        for b in self.session.doc.bodies.iter().filter(|b| self.session.doc.item_shown(b.id)) {
            if let Some((lo, hi)) = b.mesh.bounds() {
                let pad = clearance as f32;
                if (to.x as f32) < lo[0] - pad
                    || (to.x as f32) > hi[0] + pad
                    || (to.y as f32) < lo[1] - pad
                    || (to.y as f32) > hi[1] + pad
                    || (to.z as f32) < lo[2] - pad
                    || (to.z as f32) > hi[2] + pad
                {
                    continue;
                }
            }
            let m = &b.mesh;
            for tri in m.indices.as_chunks::<3>().0 {
                let (Some(a), Some(bb), Some(c)) =
                    (m.positions.get(tri[0] as usize), m.positions.get(tri[1] as usize), m.positions.get(tri[2] as usize))
                else {
                    continue;
                };
                if let Some(hit_d) =
                    ray_tri(from, dir, DVec3::from(a.map(f64::from)), DVec3::from(bb.map(f64::from)), DVec3::from(c.map(f64::from)))
                    && hit_d < len + clearance
                {
                    return from;
                }
            }
        }
        to
    }

    /// Sleek floating pill at the top center while Walkthrough Mode is active.
    pub(crate) fn walkthrough_banner(&mut self, ui: &mut Ui) {
        if !self.walkthrough.active {
            return;
        }
        let cx = self.viewport_rect.center().x;
        let top = self.banner_y();
        let pill = Rect::from_center_size(pos2(cx, top + 18.0), vec2(460.0, 34.0));
        let p = ui.painter().clone();
        p.rect_filled(pill, radius(17), Tokens::panel());
        p.rect_stroke(pill, radius(17), Stroke::new(1.0, Tokens::accent()), StrokeKind::Inside);
        p.text(
            pos2(pill.left() + 16.0, pill.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Walkthrough · WASD Move · Q/E Up/Down · Drag Look"),
            theme::body(11.5),
            Tokens::text_strong(),
        );
        let reset_r = Rect::from_center_size(pos2(pill.right() - 88.0, pill.center().y), vec2(52.0, 22.0));
        let reset_resp = ui.interact(reset_r, ui.scope_id().with("walk-reset"), Sense::click());
        p.rect_filled(reset_r, radius(11), if reset_resp.hovered() { Tokens::button_hover() } else { Tokens::button() });
        p.text(reset_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Reset"), theme::body(11.0), Tokens::text_strong());
        if reset_resp.clicked() {
            self.exit_walkthrough(true);
            return;
        }
        let exit_r = Rect::from_center_size(pos2(pill.right() - 32.0, pill.center().y), vec2(48.0, 22.0));
        let exit_resp = ui.interact(exit_r, ui.scope_id().with("walk-exit"), Sense::click());
        p.rect_filled(exit_r, radius(11), if exit_resp.hovered() { theme::c(0x3d68f2) } else { Tokens::accent() });
        p.text(exit_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Done"), theme::strong(11.0), Color32::WHITE);
        if exit_resp.clicked() {
            self.exit_walkthrough(false);
        }
    }
}

fn ray_tri(o: DVec3, d: DVec3, a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
    let e1 = b - a;
    let e2 = c - a;
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = inv * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = inv * d.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = inv * e2.dot(q);
    (t > 1e-4).then_some(t)
}
