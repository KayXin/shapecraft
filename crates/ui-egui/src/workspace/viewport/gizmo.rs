//! The transform gizmos: Move's arrows, arcs and plane tabs, Scale's hammers, and Rotate Around Axis, with
//! their hit testing and drags.

use egui::{Pos2, Ui};
use glam::DVec3;
use shapecraft_doc::Pick;

use super::snap::{seg_dist, to_d};
use crate::workspace::Workspace;
use crate::workspace::tools::{AXES, GizmoFrame, Handle, PatternTool, Tool};

/// Below this |cos| between a handle's axis and the view, its arc or tab is edge-on (about 80° and more).
pub(super) const EDGE_ON: f64 = 0.17;

impl Workspace {
    /// Screen polylines of the gizmo's handles, for drawing and hit testing. Proportions follow the
    /// reference: short arrows out from the middle, little rotation arcs between them, and a square tab per
    /// plane near the middle (a closed polyline).
    pub(in crate::workspace) fn gizmo_shapes(&self, pivot: DVec3, frame: GizmoFrame) -> Vec<(Handle, Vec<Pos2>)> {
        let wpp = self.world_per_pixel_at(pivot);
        let axes = match frame.flips {
            Some(s) => [0, 1, 2].map(|k| frame.axes[k] * s[k]),
            None => frame.axes.map(|ax| ax * self.toward_viewer(ax)),
        };
        // A turning arc or plane tab whose plane is seen edge-on (its axis lies across the view, as for X and Y
        // looking straight down from Top) folds onto the arrows, so it's left out (#51).
        let back = self.camera.back();
        let face_on = |a: usize| frame.axes[a].normalize_or_zero().dot(back).abs() > EDGE_ON;
        let mut out = Vec::new();
        for (a, ax) in axes.iter().enumerate().filter(|(a, _)| frame.has(Handle::Arrow(*a))) {
            if let (Some(p0), Some(p1)) = (self.to_screen(pivot + *ax * wpp * 28.0), self.to_screen(pivot + *ax * wpp * 50.0)) {
                out.push((Handle::Arrow(a), vec![p0, p1]));
            }
        }
        for a in (0..3).filter(|a| frame.has(Handle::Ring(*a)) && face_on(*a)) {
            let (u, v) = (axes[(a + 1) % 3], axes[(a + 2) % 3]);
            let r = wpp * 58.0;
            let pts: Vec<Pos2> = (0..=6)
                .filter_map(|i| {
                    let t = (0.40 + 0.20 * i as f64 / 6.0) * std::f64::consts::FRAC_PI_2;
                    self.to_screen(pivot + (u * t.cos() + v * t.sin()) * r)
                })
                .collect();
            out.push((Handle::Ring(a), pts));
        }
        for a in (0..3).filter(|a| frame.has(Handle::Plane(*a)) && face_on(*a)) {
            let (u, v) = (axes[(a + 1) % 3], axes[(a + 2) % 3]);
            let c = pivot + (u + v) * wpp * 20.0;
            let h = wpp * 8.5;
            let pts: Vec<Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)]
                .iter()
                .filter_map(|(x, y)| self.to_screen(c + u * h * x + v * h * y))
                .collect();
            if pts.len() == 5 {
                out.push((Handle::Plane(a), pts));
            }
        }
        out
    }

    /// The Move gizmo as drawn and picked: turning, its arrows go round with the items from the way they pointed
    /// before (facing the viewer again would flip them back, so a quarter turn looked like none).
    pub(in crate::workspace) fn move_frame(&self, t: &crate::workspace::tools::MoveTool) -> GizmoFrame {
        let mut f = t.shown_frame();
        if matches!(t.handle, Handle::Ring(_)) {
            f.flips = Some(t.frame.flips.unwrap_or_else(|| t.frame.axes.map(|ax| self.toward_viewer(ax))));
        }
        f
    }

    /// The Move gizmo as drawn now, to keep once its live step settles (the arrows stay as they are).
    fn drawn_move_frame(&self) -> Option<GizmoFrame> {
        match &self.tool {
            Tool::Move(t) => Some(self.move_frame(t)),
            _ => None,
        }
    }

    /// +1 or −1: which way along `ax` faces the camera (the reference's gizmo arrows always face you).
    /// Which way a Move arrow points along its frame axis as drawn (+1 or −1): values are read along the arrow.
    pub(in crate::workspace) fn arrow_sign(&self, frame: &super::super::tools::GizmoFrame, a: usize) -> f64 {
        frame.flips.map_or_else(|| self.toward_viewer(frame.axes[a.min(2)]), |s| s[a.min(2)])
    }

    pub(in crate::workspace) fn toward_viewer(&self, ax: DVec3) -> f64 {
        let d = ax.dot(self.camera.back());
        if d.abs() > 1e-3 {
            return d.signum();
        }
        // Lying in the screen (a face-on sketch): right or up, as the reference draws them (s11-088).
        let (right, up) = self.camera.basis();
        let (r, u) = (ax.dot(right), ax.dot(up));
        if if r.abs() >= u.abs() { r } else { u } >= 0.0 { 1.0 } else { -1.0 }
    }

    /// Where the pointer's ray meets the plane through `pivot` normal to `n`.
    pub(super) fn on_plane(&self, p: Pos2, pivot: DVec3, n: DVec3) -> Option<DVec3> {
        let (o, d) = self.camera.ray(self.local(p), self.size());
        let den = d.dot(n);
        (den.abs() > 1e-9).then(|| o + d * ((pivot - o).dot(n) / den))
    }

    pub(super) fn gizmo_hit(&self, pivot: DVec3, frame: GizmoFrame, p: Pos2) -> Option<Handle> {
        let mut best: Option<(f64, Handle)> = None;
        for (h, pts) in self.gizmo_shapes(pivot, frame) {
            for w in pts.windows(2) {
                let (d, _) = seg_dist(to_d(p), to_d(w[0]), to_d(w[1]));
                if d < 10.0 && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, h));
                }
            }
        }
        best.map(|(_, h)| h)
    }

    /// A linear pattern direction's distance as shown: what is being typed into the active one counts.
    pub(super) fn pattern_distance(&self, t: &PatternTool, k: usize) -> f64 {
        let typed = self.numeric.as_deref().filter(|_| !t.count_field && k == t.active.min(2));
        typed.and_then(|text| self.eval_typed(text)).map(|v| t.typed_along(v)).or(t.dirs.get(k).map(|d| d.distance)).unwrap_or(0.0)
    }

    /// A linear pattern's arrows as drawn, base then tip: a pulled one sits out at its distance, and pulled to the
    /// far side it points the way it went.
    pub(super) fn pattern_arrows(&self, t: &PatternTool) -> [Option<[Pos2; 2]>; 3] {
        let mut arrows = [None; 3];
        let Some(center) = self.to_screen(t.pivot) else { return arrows };
        for (h, pts) in self.gizmo_shapes(t.pivot, t.frame) {
            let (Handle::Arrow(a), [p0, p1]) = (h, pts.as_slice()) else { continue };
            let (Some(slot), Some(axis)) = (arrows.get_mut(a), t.frame.axes.get(a)) else { continue };
            let live = self.pattern_distance(t, a);
            let shift = match self.to_screen(t.pivot + *axis * live) {
                Some(end) if live.abs() > 1e-9 => end - center,
                _ => egui::Vec2::ZERO,
            };
            let (mut p0, mut p1) = (*p0, *p1);
            if !t.on_curves() && shift.dot(p1 - p0) < 0.0 {
                (p0, p1) = (center - (p0 - center), center - (p1 - center));
            }
            *slot = Some([p0 + shift, p1 + shift]);
        }
        arrows
    }

    /// The arrow of a linear pattern under `p`, where it is drawn.
    pub(super) fn pattern_hit(&self, t: &PatternTool, p: Pos2) -> Option<usize> {
        let near = |a: &[Pos2; 2]| Some(seg_dist(to_d(p), to_d(a[0]), to_d(a[1])).0).filter(|d| *d < 10.0);
        let hits = self.pattern_arrows(t).into_iter().enumerate().filter_map(|(k, a)| Some((near(a.as_ref()?)?, k)));
        hits.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k)| k)
    }

    /// The Move gizmo's hover preview, as observed: at rest, an arrow or turning arrow under the pointer shows its
    /// value and Copy out along it, and keeps them about a second after the pointer leaves (deep blue meanwhile; for
    /// as long as the pointer is on those pills), so Copy can be reached. A plane tab only lights up. Returns the
    /// handle and whether it's under the pointer.
    pub(super) fn move_hover_preview(&self, ui: &Ui, hover: Option<Handle>, active: bool) -> Option<(Handle, bool)> {
        const LINGER_S: f64 = 0.9;
        let key = ui.scope_id().with("move-hover-preview");
        let now = ui.input(|i| i.time);
        if active {
            ui.ctx().data_mut(|d| d.remove::<(Handle, f64)>(key));
            return None;
        }
        if let Some(h @ (Handle::Arrow(_) | Handle::Ring(_))) = hover {
            ui.ctx().data_mut(|d| d.insert_temp(key, (h, now)));
            return Some((h, true));
        }
        let (h, left) = ui.ctx().data(|d| d.get_temp::<(Handle, f64)>(key))?;
        let on_pills = self.cursor.is_some_and(|c| {
            ["move-copy-pill", "move-link-pill"]
                .iter()
                .any(|k| ui.ctx().data(|d| d.get_temp::<egui::Rect>(ui.scope_id().with(*k))).is_some_and(|r| r.expand(4.0).contains(c)))
        });
        if on_pills {
            ui.ctx().data_mut(|d| d.insert_temp(key, (h, now)));
        } else if now - left > LINGER_S {
            ui.ctx().data_mut(|d| d.remove::<(Handle, f64)>(key));
            return None;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((LINGER_S - (now - left)).max(0.02)));
        Some((h, false))
    }

    /// Makes `h` the Move gizmo's working handle. The same handle carries on with the live step (true); another
    /// one settles it and starts a new step from here.
    fn take_move_handle(&mut self, h: Handle) -> bool {
        let live = self.is_live();
        let mut settled = false;
        let mut carried = false;
        let drawn = self.drawn_move_frame();
        if let Tool::Move(t) = &mut self.tool {
            carried = t.handle == h && live;
            if !carried {
                if live {
                    t.settle();
                    t.frame = drawn.unwrap_or(t.frame);
                    settled = true;
                } else {
                    t.value = 0.0;
                    t.planar = DVec3::ZERO;
                }
            }
            t.handle = h;
            t.planar_start = t.planar;
        }
        // Align's gizmo keeps its one step: the handle's amount went into its slide or turn.
        if settled && !matches!(&self.tool, Tool::Move(t) if t.align.is_some()) {
            self.settle_move();
        }
        carried
    }

    #[cfg(test)]
    pub(in crate::workspace) fn take_move_handle_for_test(&mut self, h: Handle) -> bool {
        self.take_move_handle(h);
        self.is_live()
    }

    /// The live step is done: a copying move carries on with the copies, moved faces or a moved edge under the
    /// numbers they have now.
    fn settle_move(&mut self) {
        self.live_step = None;
        // Copies are selected after a copying move; the next step moves those.
        let copies: Vec<_> = self.session.selection.iter().filter_map(Pick::body).collect();
        if let Tool::Move(t) = &mut self.tool
            && t.copy
            && t.faces.is_none()
            && !copies.is_empty()
        {
            t.items = copies;
        }
        // Moved faces or a moved edge carry on under the numbers they have now (the step re-picked them).
        let sel = self.session.selection.clone();
        if let Tool::Move(t) = &mut self.tool {
            settle_picks(t, &sel);
        }
    }

    /// The Move gizmo's Copy pill switches copying for the next drag. What the last drag did stays: after a copy,
    /// the next drag moves (or copies) that copy.
    pub(super) fn press_move_copy(&mut self) {
        let live = self.is_live();
        let drawn = self.drawn_move_frame();
        let Tool::Move(t) = &mut self.tool else { return };
        if live {
            t.settle();
            t.frame = drawn.unwrap_or(t.frame);
            t.kept = true;
            self.settle_move();
        }
        if let Tool::Move(t) = &mut self.tool {
            t.copy = !t.copy;
            let on = t.copy;
            self.copy_note(on);
        }
    }

    /// The short note a tool's Copy pill leaves when it's pressed.
    pub(in crate::workspace) fn copy_note(&mut self, on: bool) {
        self.toast(if on { "Copy ON" } else { "Copy OFF" });
    }

    /// A plain click on a running tool's handle (a gizmo arrow, plane tab or rotation handle, or a tool's single
    /// arrow) makes that handle the one typed numbers go to and opens the value box (#18).
    /// It never reaches what lies behind the handle: the selection stays. Returns whether the click was taken.
    pub(super) fn handle_click(&mut self, ui: &Ui, c: Pos2) -> bool {
        // The value box starts from the handle's own pill when the live step carries on, else from nothing.
        let pill = |ui: &Ui| super::paint::value_pills(ui.ctx()).first().and_then(|(_, text)| super::paint::pill_number(text));
        let open = match &self.tool {
            Tool::Move(t) => {
                let shown = t.shown_pivot();
                let center = self.to_screen(shown).is_some_and(|s| (s - c).length() < 9.0);
                match self.gizmo_hit(shown, self.move_frame(t), c) {
                    Some(h) => {
                        let carried = self.take_move_handle(h);
                        Some(if carried { pill(ui) } else { None }.unwrap_or_else(|| "0".into()))
                    }
                    // The center dot only drags (it moves the gizmo); a click there does nothing.
                    None if center => return true,
                    None => return false,
                }
            }
            Tool::Scale(t) => {
                let Some(h) = self.scale_hit(t, c) else { return false };
                let live = self.is_live();
                if let Tool::Scale(t) = &mut self.tool
                    && (t.handle != h || !live)
                {
                    if live {
                        self.live_step = None;
                    }
                    t.factor = 1.0;
                    t.handle = h;
                    Some("1".into())
                } else {
                    Some(pill(ui).unwrap_or_else(|| "1".into()))
                }
            }
            Tool::Pattern(t) => {
                let Some(a) = self.pattern_hit(t, c) else { return false };
                if let Tool::Pattern(t) = &mut self.tool {
                    t.activate(a);
                }
                // Its Spacing and Quantity pills open their own fields (#6); the click only picks the direction.
                return true;
            }
            // The turning arrows and the dot only drag.
            Tool::CircularPattern(t) => return self.circular_hit(t, c).is_some() || t.turn.is_none() && self.near_dot(t.pivot, c),
            Tool::RotateAxis(t) => {
                let near =
                    t.axis.is_some() && t.handle_at(t.angle).and_then(|h| self.to_screen(h)).is_some_and(|h| (c - h).length() < 14.0);
                if !near {
                    return false;
                }
                None
            }
            // A primitive's arrow becomes the size typed numbers go to, its value in the box.
            Tool::Primitive(_) => {
                let Some(h) = self.primitive_hit(c) else { return false };
                let mut shown = None;
                if let Tool::Primitive(t) = &mut self.tool {
                    t.active = h.size;
                    t.end = h.end;
                    shown = Some(format!("{}", t.size(h.size)));
                }
                self.numeric = None;
                shown
            }
            // The draft handle's box opens with the angle, the arrow's with the distance.
            Tool::Extrude(_) => {
                let Some(shown) = self.take_extrude_handle(c) else { return false };
                self.numeric.is_none().then_some(shown)
            }
            _ => {
                if !self.single_arrow_hit(c) {
                    return false;
                }
                None
            }
        };
        // Another gizmo handle starts its box afresh; a tool's only arrow opens its pill as a pill click would.
        let text = match open {
            Some(n) => Some(n),
            None if self.numeric.is_none() => pill(ui),
            None => None,
        };
        if let Some(n) = text {
            self.numeric = Some(n);
            self.numeric_fresh = true;
        }
        self.numpad_at = Some(c);
        true
    }

    pub(super) fn move_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        let Tool::Move(t) = &self.tool else { return };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let (shown, frame) = (t.shown_pivot(), self.move_frame(t));
        let live = self.is_live();
        // Align's gizmo stays on the target's middle.
        if t.align.is_none() && self.relocate_gizmo(ui, resp, shown, live) {
            return;
        }
        if resp.drag_started_by(egui::PointerButton::Primary)
            // Where the button went down: the pointer has moved a little by the time a drag starts.
            && let Some(p) = ui.input(|i| i.pointer.press_origin()).or(pointer)
            && let Some(h) = self.gizmo_hit(shown, frame, p)
        {
            self.take_move_handle(h);
            self.align_snaps = self.align_snaps_now();
            if let Tool::Move(t) = &mut self.tool {
                t.dragging = Some((h, p, t.value));
            }
            self.numeric = None;
        }
        let Tool::Move(t) = &self.tool else { return };
        let (pivot, planar_start, aligned) = (t.pivot, t.planar_start, t.align.is_some());
        let (Some((h, p0, v0)), Some(p)) = (t.dragging, pointer) else { return };
        let value = match h {
            Handle::Arrow(a) => {
                let sign = self.toward_viewer(frame.axes[a]);
                let Some((_, sdir, px_per_mm)) = self.handle_frame(pivot, frame.axes[a] * sign) else { return };
                let along = (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9) * sign;
                self.align_snap_arrow(pivot, frame.axes[a], v0 + along).unwrap_or_else(|| ((v0 + along) * 10.0).round() / 10.0)
            }
            Handle::Plane(a) => {
                let n = frame.axes[a];
                let (Some(h0), Some(h1)) = (self.on_plane(p0, pivot, n), self.on_plane(p, pivot, n)) else { return };
                let d = if aligned {
                    self.align_snap_plane(pivot, [frame.axes[(a + 1) % 3], frame.axes[(a + 2) % 3]], planar_start + (h1 - h0))
                } else {
                    planar_start + ((h1 - h0) * 10.0).round() / 10.0
                };
                if let Tool::Move(t) = &mut self.tool {
                    t.planar = d;
                }
                d.length()
            }
            Handle::Ring(a) => {
                let Some(c) = self.to_screen(pivot) else { return };
                let ang = |q: Pos2| ((q.y - c.y) as f64).atan2((q.x - c.x) as f64);
                let mut d = ang(p) - ang(p0);
                if d > std::f64::consts::PI {
                    d -= std::f64::consts::TAU;
                } else if d < -std::f64::consts::PI {
                    d += std::f64::consts::TAU;
                }
                // Screen y points down, so a turn that looks counter-clockwise is negative here.
                let facing = if frame.axes[a].dot(self.camera.back()) >= 0.0 { -1.0 } else { 1.0 };
                (v0 + d.to_degrees() * facing).round()
            }
        };
        if let Tool::Move(t) = &mut self.tool {
            t.value = value;
        }
        if resp.drag_stopped() {
            if let Tool::Move(t) = &mut self.tool {
                t.dragging = None;
            }
            self.commit_tool();
        }
    }

    /// Preferences ▸ Arrow keys nudge (#51): an arrow key moves the Move items by `step` mm along the gizmo arrow that
    /// points most the key's way on screen, or turns them `step`° when a turning arc is the working handle.
    /// `screen` is the key's direction (x right, y down). False when there's nothing to nudge.
    pub(in crate::workspace) fn nudge_move(&mut self, screen: egui::Vec2, step: f64) -> bool {
        let Tool::Move(t) = &self.tool else { return false };
        let (pivot, frame, handle) = (t.pivot, t.frame, t.handle);
        let (h, delta) = if let Handle::Ring(_) = handle {
            (handle, step * if screen.x + -screen.y > 0.0 { 1.0 } else { -1.0 })
        } else {
            let best = (0..3)
                .filter(|a| frame.has(Handle::Arrow(*a)))
                .filter_map(|a| {
                    let sign = self.toward_viewer(frame.axes[a]);
                    let (_, sdir, _) = self.handle_frame(pivot, frame.axes[a] * sign)?;
                    let along = screen.dot(sdir.normalized());
                    Some((a, along, sign))
                })
                .max_by(|x, y| x.1.abs().total_cmp(&y.1.abs()));
            let Some((a, along, sign)) = best.filter(|b| b.1.abs() > 0.2) else { return false };
            (Handle::Arrow(a), step * along.signum() as f64 * sign)
        };
        self.take_move_handle(h);
        if let Tool::Move(t) = &mut self.tool {
            t.value = ((t.value + delta) * 1e6).round() / 1e6;
        }
        self.numeric = None;
        self.commit_tool();
        true
    }

    /// Dragging the gizmo's center slides it over the model (snapping to face centers); the items stay put.
    fn relocate_gizmo(&mut self, ui: &Ui, resp: &egui::Response, shown: DVec3, live: bool) -> bool {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let (Some(p), Some(c)) = (ui.input(|i| i.pointer.press_origin()), self.to_screen(shown))
            && (p - c).length() < 9.0
        {
            let sel = self.session.selection.clone();
            let drawn = self.drawn_move_frame();
            if let Tool::Move(t) = &mut self.tool {
                if live {
                    t.settle();
                    t.frame = drawn.unwrap_or(t.frame);
                    settle_picks(t, &sel);
                } else {
                    t.value = 0.0;
                    t.planar = DVec3::ZERO;
                }
                t.relocating = true;
            }
            self.live_step = None;
            self.numeric = None;
        }
        if !matches!(&self.tool, Tool::Move(t) if t.relocating) {
            return false;
        }
        // Auto-orientation: over a flat face the gizmo turns to it (its Z along the face's normal).
        let turned = pointer
            .filter(|_| self.auto_orient() && matches!(&self.tool, Tool::Move(t) if !t.items.is_empty() || t.faces.is_some()))
            .and_then(|p| self.face_frame_at(p));
        if let Some(p) = pointer
            && let Some((at, snapped)) = self.relocation_target(p)
            && let Tool::Move(t) = &mut self.tool
        {
            t.pivot = at;
            t.snapped = snapped;
            if let Some(f) = turned {
                t.frame = f;
            }
        }
        if resp.drag_stopped()
            && let Tool::Move(t) = &mut self.tool
        {
            t.relocating = false;
        }
        true
    }

    /// The Scale gizmo's handles: hammers where Move has arrows and the same plane tabs (Non-uniform), or one
    /// hammer pointing up (Uniform), as observed.
    pub(in crate::workspace) fn scale_shapes(&self, t: &crate::workspace::tools::ScaleTool) -> Vec<(Handle, Vec<Pos2>)> {
        let all = self.gizmo_shapes(t.pivot, GizmoFrame::WORLD);
        let c = self.to_screen(t.pivot);
        all.into_iter()
            .filter(|(h, _)| match h {
                Handle::Ring(_) => false,
                Handle::Arrow(a) => !t.uniform || *a == 2,
                Handle::Plane(_) => !t.uniform,
            })
            .map(|(h, pts)| match (h, c) {
                // The tabs sit a little further out than Move's (measured, 313).
                (Handle::Plane(_), Some(c)) => {
                    let mid = pts.iter().take(4).fold(egui::Vec2::ZERO, |acc, q| acc + q.to_vec2() / 4.0).to_pos2();
                    let push = (mid - c) * 0.35;
                    (h, pts.into_iter().map(|q| q + push).collect())
                }
                _ => (h, pts),
            })
            .collect()
    }

    pub(super) fn scale_hit(&self, t: &crate::workspace::tools::ScaleTool, p: Pos2) -> Option<Handle> {
        let mut best: Option<(f64, Handle)> = None;
        for (h, pts) in self.scale_shapes(t) {
            for w in pts.windows(2) {
                let (d, _) = seg_dist(to_d(p), to_d(w[0]), to_d(w[1]));
                if d < 10.0 && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, h));
                }
            }
        }
        best.map(|(_, h)| h)
    }

    pub(super) fn scale_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        let Tool::Scale(t) = &self.tool else { return };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let pivot = t.pivot;
        let live = self.is_live();
        let pressed = resp.drag_started_by(egui::PointerButton::Primary);
        let press = ui.input(|i| i.pointer.press_origin());
        // The center drags elsewhere: the point it scales from (no step of its own, as observed).
        if pressed
            && let (Some(p), Some(c)) = (press, self.to_screen(pivot))
            && (p - c).length() < 9.0
            && let Tool::Scale(t) = &mut self.tool
        {
            t.relocating = true;
            t.factor = 1.0;
            self.live_step = None;
            self.numeric = None;
        }
        if let Tool::Scale(t) = &self.tool
            && t.relocating
        {
            if let Some(p) = pointer
                && let Some((at, snapped)) = self.relocation_target(p)
                && let Tool::Scale(t) = &mut self.tool
            {
                t.pivot = at;
                t.snapped = snapped;
            }
            if resp.drag_stopped()
                && let Tool::Scale(t) = &mut self.tool
            {
                t.relocating = false;
            }
            return;
        }
        if pressed
            && let Some(p) = press
            && let Tool::Scale(t) = &self.tool
            && let Some(h) = self.scale_hit(t, p)
            && let Tool::Scale(t) = &mut self.tool
        {
            // The same handle carries on with the live step; another one starts a new step.
            if t.handle != h || !live {
                if live {
                    self.live_step = None;
                }
                t.factor = 1.0;
            }
            t.handle = h;
            t.dragging = Some((p, t.factor));
            self.numeric = None;
        }
        let Tool::Scale(t) = &self.tool else { return };
        let (Some((p0, f0)), Some(p)) = (t.dragging, pointer) else { return };
        let mm = match t.handle {
            Handle::Plane(a) => {
                let (u, v) = (AXES[(a + 1) % 3], AXES[(a + 2) % 3]);
                let out = (u * self.toward_viewer(u) + v * self.toward_viewer(v)).normalize_or_zero();
                let (Some(h0), Some(h1)) = (self.on_plane(p0, pivot, AXES[a]), self.on_plane(p, pivot, AXES[a])) else { return };
                (h1 - h0).dot(out)
            }
            Handle::Arrow(a) | Handle::Ring(a) => {
                let ax = AXES[a.min(2)] * self.toward_viewer(AXES[a.min(2)]);
                let Some((_, sdir, px_per_mm)) = self.handle_frame(pivot, ax) else { return };
                (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9)
            }
        };
        // Two decimals for a factor; never down to nothing.
        let f = ((f0 + mm / t.mm_per_unit()) * 100.0).round().max(1.0) / 100.0;
        if let Tool::Scale(t) = &mut self.tool {
            t.factor = f;
            if resp.drag_stopped() {
                t.dragging = None;
                self.commit_tool();
            }
        }
    }

    /// Rotate Around Axis: the handle at the items' middle swings around the axis; the angle is how far it went,
    /// in whole degrees, counting on past half a turn. A full turn is back at the start.
    pub(super) fn rotate_axis_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        let Tool::RotateAxis(t) = &self.tool else { return };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && let Some(h) = t.handle_at(t.angle).and_then(|h| self.to_screen(h))
            && (p - h).length() < 14.0
            && let (Some((_, dir)), Some(f)) = (t.axis, t.foot())
            && let Some(now) = self.angle_about(p, f, (dir, dir.any_orthonormal_vector()))
            && let Tool::RotateAxis(t) = &mut self.tool
        {
            t.dragging = Some((now, t.angle));
            self.numeric = None;
        }
        let Tool::RotateAxis(t) = &self.tool else { return };
        let (Some(held), Some(p), Some((_, dir)), Some(f)) = (t.dragging, pointer, t.axis, t.foot()) else { return };
        // Measured from any way across the axis: the handle may have no radius of its own.
        let (now, pulled) = self.turned_by(p, f, (dir, dir.any_orthonormal_vector()), held);
        if let Tool::RotateAxis(t) = &mut self.tool {
            t.dragging = Some((now, pulled));
            // (Adding 0 turns a -0 into 0.)
            t.angle = pulled.round() % 360.0 + 0.0;
        }
        if resp.drag_stopped() {
            self.commit_tool();
        }
    }
}

/// After a live Move of faces or an edge settles, the tool takes the faces or edge the step left picked: the
/// kernel may have renumbered them.
fn settle_picks(t: &mut crate::workspace::tools::MoveTool, sel: &[Pick]) {
    for (body, faces) in t.faces.iter_mut().chain(t.more.iter_mut()) {
        let now: Vec<u32> = sel
            .iter()
            .filter_map(|p| match *p {
                Pick::Face { body: b, face } if b == *body => Some(face),
                _ => None,
            })
            .collect();
        if !now.is_empty() {
            *faces = now;
        }
    }
    if let Some((body, edge)) = &mut t.edge
        && let [Pick::Edge { body: b, edge: e }] = sel
        && b == body
    {
        *edge = *e;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod copy_tests {
    use super::*;
    use crate::workspace::tools::Handle;
    use serde_json::json;
    use std::sync::Arc;

    /// Copy is a switch, and pressing it keeps what the last drag did: off after a copy, the next drag moves that
    /// copy; on again, the next drag copies it (pressing it took the copy back: the move turned into a plain move).
    #[test]
    fn copy_switches_and_keeps_the_last_drag() {
        let s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Copy");
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        ws.session.execute("extrude", &json!({"sketch": ws.session.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        ws.session.active_sketch = None;
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        ws.start_tool(crate::workspace::toolbar::ToolKind::Move);
        let pull = |ws: &mut Workspace| {
            if let Tool::Move(t) = &mut ws.tool {
                (t.handle, t.value) = (Handle::Arrow(0), 20.0);
            }
            ws.commit_tool();
        };
        let min_xs = |ws: &Workspace| -> Vec<f64> {
            let mut xs: Vec<f64> =
                ws.session.doc.bodies.iter().map(|b| ws.session.kernel.bounds(&b.shape).unwrap().min.x.round()).collect();
            xs.sort_by(f64::total_cmp);
            xs
        };
        ws.press_move_copy();
        pull(&mut ws);
        assert_eq!(min_xs(&ws), [0.0, 20.0], "one copy, 20 along");
        ws.press_move_copy();
        assert_eq!(min_xs(&ws), [0.0, 20.0], "the copy stays");
        assert!(matches!(&ws.tool, Tool::Move(t) if !t.copy && t.kept), "Copy off, the pills on the handle");
        pull(&mut ws);
        assert_eq!(min_xs(&ws), [0.0, 40.0], "the copy moves on, no new one");
        ws.press_move_copy();
        assert_eq!(min_xs(&ws), [0.0, 40.0], "the move stays");
        assert!(matches!(&ws.tool, Tool::Move(t) if t.copy), "Copy on again");
        pull(&mut ws);
        assert_eq!(min_xs(&ws), [0.0, 40.0, 60.0], "a new copy from the moved copy");
    }
    /// The gizmo keeps one size on screen wherever its centre goes: near the eye or far behind the view's target,
    /// in perspective, its arrows come out as long (#202: it grew and shrank as its centre latched onto points).
    #[test]
    fn the_gizmo_keeps_its_size_at_any_depth() {
        let s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Gizmo");
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.viewport_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        assert!(!ws.camera.is_ortho(), "a perspective view");
        let toward = ws.camera.back() * ws.camera.distance;
        // The longest-looking arrow (one across the view, not end-on).
        let len = |ws: &Workspace, pivot: DVec3| {
            ws.gizmo_shapes(pivot, GizmoFrame::WORLD)
                .iter()
                .filter(|(h, _)| matches!(h, Handle::Arrow(_)))
                .map(|(_, pts)| (pts[1] - pts[0]).length())
                .fold(0.0, f32::max)
        };
        let at = len(&ws, ws.camera.target);
        assert!(at > 5.0, "{at}");
        for k in [-3.0, -0.5, 0.5] {
            let other = len(&ws, ws.camera.target + toward * k);
            assert!((other / at - 1.0).abs() < 0.02, "at depth {k}: {other} px vs {at} px");
        }
    }

    /// A hole's wall with Copy on makes a second hole in the same body; the copy stays picked, so the next pull
    /// makes a third from it (#161).
    #[test]
    fn copy_makes_another_hole_from_its_wall() {
        let s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Holes");
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [0, 0], "opposite": [60, 20]})).unwrap();
        ws.session.execute("circle", &json!({"center": [10, 10], "radius": 3})).unwrap();
        let sk = ws.session.active_sketch.unwrap();
        let plate = ws.session.doc.sketch(sk).unwrap().regions().iter().max_by(|a, b| a.area.total_cmp(&b.area)).unwrap().index;
        ws.session.execute("extrude", &json!({"sketch": sk.0, "region": plate, "distance": 5})).unwrap();
        ws.session.active_sketch = None;
        let body = ws.session.doc.bodies[0].id;
        let volume = |ws: &Workspace| ws.session.kernel.mass_props(&ws.session.doc.bodies[0].shape).unwrap().volume;
        let shape = ws.session.doc.bodies[0].shape.clone();
        let wall = (0..ws.session.kernel.face_count(&shape).unwrap())
            .find(|f| ws.session.kernel.face_plane(&shape, *f).unwrap().is_none())
            .unwrap();
        ws.session.selection = vec![Pick::Face { body, face: wall }];
        ws.start_tool(crate::workspace::toolbar::ToolKind::Move);
        assert!(matches!(&ws.tool, Tool::Move(t) if t.copies()), "faces offer Copy");
        ws.press_move_copy();
        assert!(ws.toasts.iter().any(|t| t.text == "Copy ON"));
        let hole = std::f64::consts::PI * 9.0 * 5.0;
        let one = volume(&ws);
        for n in 1..=2 {
            let along = ws.drawn_move_frame().unwrap().axes.iter().position(|a| a.x.abs() > 0.9).unwrap();
            let Tool::Move(t) = &mut ws.tool else { panic!() };
            let sign = t.frame.axes[along].x.signum();
            (t.handle, t.value) = (Handle::Arrow(along), 12.0 * sign);
            ws.commit_tool();
            assert!((volume(&ws) - (one - hole * n as f64)).abs() < 1.0, "{n}: {} of {one}", volume(&ws));
            // Another handle taken: this step is done.
            ws.take_move_handle(Handle::Ring(0));
        }
        assert_eq!(ws.session.doc.bodies.len(), 1);
    }
    /// The gizmo turns with the items, as observed: its axes go round by the live angle and stay turned once
    /// another handle is taken.
    #[test]
    fn the_gizmo_turns_with_the_items() {
        let s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Turn");
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [20, 0], "opposite": [30, 10]})).unwrap();
        ws.session.execute("extrude", &json!({"sketch": ws.session.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        ws.session.active_sketch = None;
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        ws.start_tool(crate::workspace::toolbar::ToolKind::Move);
        if let Tool::Move(t) = &mut ws.tool {
            (t.pivot, t.handle, t.value) = (DVec3::ZERO, Handle::Ring(2), 90.0);
        }
        ws.commit_tool();
        let b = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap();
        let center = (b.min + b.max) / 2.0;
        let Tool::Move(t) = &ws.tool else { return };
        let f = t.shown_frame();
        let carried = f.axes[0] * 25.0 + f.axes[1] * 5.0 + f.axes[2] * 2.5;
        assert!(carried.distance(center) < 1e-6, "the axes turn as the body did: {carried} vs {center}");
        ws.take_move_handle(Handle::Arrow(0));
        let Tool::Move(t) = &ws.tool else { return };
        assert!((0..3).all(|k| t.frame.axes[k].distance(f.axes[k]) < 1e-9), "settled turned: {:?}", t.frame);
    }
    /// Turned a quarter, the gizmo shows its arrows a quarter round, not flipped back to face right and up (which
    /// drew it as it started: the turn seemed to go back to 0), and keeps them so once Copy settles the turn.
    #[test]
    fn a_quarter_turn_draws_the_arrows_a_quarter_round() {
        let s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Quarter");
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        ws.session.execute("extrude", &json!({"sketch": ws.session.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        ws.session.active_sketch = None;
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let frame = |ws: &mut Workspace| {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        frame(&mut ws);
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Top, DVec3::new(5.0, 5.0, 0.0), 120.0);
        ws.start_tool(crate::workspace::toolbar::ToolKind::Move);
        frame(&mut ws);
        let arrows = |ws: &Workspace, turn: f64| -> Vec<egui::Vec2> {
            let Tool::Move(t) = &ws.tool else { return Vec::new() };
            let mut t = t.clone();
            (t.handle, t.value) = (Handle::Ring(2), turn);
            let shapes = ws.gizmo_shapes(t.shown_pivot(), ws.move_frame(&t));
            (0..2).filter_map(|a| shapes.iter().find(|(h, _)| *h == Handle::Arrow(a)).map(|(_, p)| (p[1] - p[0]).normalized())).collect()
        };
        let (start, quarter) = (arrows(&ws, 0.0), arrows(&ws, 90.0));
        assert_eq!((start.len(), quarter.len()), (2, 2));
        for a in 0..2 {
            let turned = egui::vec2(start[a].y, -start[a].x);
            assert!((quarter[a] - turned).length() < 1e-3, "arrow {a}: {:?} -> {:?}", start[a], quarter[a]);
        }
        // Copy pressed after the turn keeps the gizmo as it is (facing the viewer again flipped it back).
        if let Tool::Move(t) = &mut ws.tool {
            (t.handle, t.value) = (Handle::Ring(2), 90.0);
        }
        ws.commit_tool();
        ws.press_move_copy();
        let kept = arrows(&ws, 0.0);
        assert!((0..2).all(|a| (kept[a] - quarter[a]).length() < 1e-3), "{kept:?} vs {quarter:?}");
    }
}
