//! The other tools' drag handles: the running tool's arrow, Extrude's draft, Section View, patterns, Plane
//! Through Edge and Offset Edge on a body edge.

use egui::{Pos2, Ui, vec2};
use glam::DVec3;
use shapecraft_doc::format_length;

use super::circular::STEP;
use super::gizmo::EDGE_ON;
use super::paint::arrow_outline;
use super::paint::pill_number;
use super::snap::{seg_dist, to_d};
use crate::workspace::Workspace;
use crate::workspace::tools::{DRAFT_MAX, RevolveTool, Target, Tool};

/// How far along Section View's arrow its flip button sits, in points.
pub(super) const SECTION_FLIP: f32 = 92.0;
/// Where Section View's value pill sits along its arrow, and how far out in the plane its tilt handles are (px).
pub(super) const SECTION_PILL: f32 = 58.0;
pub(super) const SECTION_TURN: f64 = 48.0;
/// How big the ring is that Extrude's draft handle swings on, in points: the same at any zoom, as observed.
const DRAFT_RING: f64 = 170.0;
/// Half the length of a fillet or chamfer arrow, in points.
pub(super) const FILLET_ARROW_HALF: f32 = 16.0;
/// How far from a fillet or chamfer arrow a press still grabs it, in points.
const FILLET_ARROW_HIT_SLOP: f32 = 14.0;
/// How far from its center a fillet or chamfer arrow reaches, its grab area included, in points.
pub(super) const FILLET_ARROW_REACH: f32 = FILLET_ARROW_HALF + FILLET_ARROW_HIT_SLOP;
/// How far from the profile slider's knob a press still grabs it, in points.
const FILLET_SLIDER_HIT_RADIUS: f32 = 9.0;

/// Extrude's draft ring: the handle swings around the end of the extrude, in a plane facing the viewer.
#[derive(Clone, Copy, Debug)]
pub(in crate::workspace) struct DraftRing {
    pub center: DVec3,
    /// The way the extrude points: the handle's spot at 0°.
    pub axis: DVec3,
    /// Square to `axis` in the ring's plane: where the handle heads as the walls lean in.
    pub across: DVec3,
    pub radius: f64,
}

impl DraftRing {
    pub(super) fn at(&self, degrees: f64) -> DVec3 {
        let (s, c) = degrees.to_radians().sin_cos();
        self.center + (self.axis * c + self.across * s) * self.radius
    }
}

impl Workspace {
    /// Screen position and direction (unit, in points) of a tool's arrow handle, and points per mm.
    /// World length per screen pixel at `p` (at its own depth, unlike `camera.world_per_pixel`, which holds at the
    /// view's target): a gizmo sized with it keeps one size on screen wherever its centre goes (#202).
    pub(in crate::workspace) fn world_per_pixel_at(&self, p: DVec3) -> f64 {
        let wpp = self.camera.world_per_pixel(self.size().y);
        let k = wpp * 60.0;
        let (right, _) = self.camera.basis();
        match (self.to_screen(p), self.to_screen(p + right * k)) {
            (Some(a), Some(b)) if (b - a).length() > 1e-3 => k / (b - a).length() as f64,
            _ => wpp,
        }
    }

    pub(in crate::workspace) fn handle_frame(&self, base: DVec3, dir: DVec3) -> Option<(Pos2, egui::Vec2, f64)> {
        let s0 = self.to_screen(base)?;
        let k = self.camera.world_per_pixel(self.size().y) * 60.0;
        let s1 = self.to_screen(base + dir * k)?;
        let v = s1 - s0;
        let len = v.length();
        if len < 1e-3 {
            return None;
        }
        Some((s0, v / len, len as f64 / k))
    }

    /// Plane Through Edge: the handle's spot and the frame it turns in (edge middle, edge direction, the way the
    /// plane reaches out from the edge). Taken from the plane the live step made.
    pub(super) fn edge_plane_frame(&self, t: &crate::workspace::tools::EdgePlaneTool) -> Option<(DVec3, DVec3, DVec3)> {
        // The previewed plane while dragging, so the handle follows it.
        let doc = self.shown_doc();
        let pl = doc.planes.last()?;
        t.through.then_some((pl.plane.origin, pl.plane.x, pl.plane.y))
    }

    pub(super) fn edge_plane_handle(&self, t: &crate::workspace::tools::EdgePlaneTool) -> Option<Pos2> {
        if t.through {
            let (mid, _, out) = self.edge_plane_frame(t)?;
            self.to_screen(mid + out * self.camera.world_per_pixel(self.size().y) * 46.0)
        } else {
            self.to_screen(t.point_at(&self.session, t.value)?)
        }
    }

    fn edge_plane_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        let Tool::EdgePlane(t) = &self.tool else { return };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && let Some(h) = self.edge_plane_handle(t)
            && (p - h).length() < 14.0
            && let Tool::EdgePlane(t) = &mut self.tool
        {
            t.dragging = Some((p, t.value));
            self.numeric = None;
        }
        let Tool::EdgePlane(t) = &self.tool else { return };
        let (Some((p0, v0)), Some(p)) = (t.dragging, pointer) else { return };
        let v = if t.through {
            let Some((mid, x, _)) = self.edge_plane_frame(t) else { return };
            let (Some(q0), Some(q1)) = (self.on_plane(p0, mid, x), self.on_plane(p, mid, x)) else { return };
            let (a, b) = (q0 - mid, q1 - mid);
            (v0 + x.dot(a.cross(b)).atan2(a.dot(b)).to_degrees()).round()
        } else {
            // Slide along the edge: the nearest point to the pointer on screen.
            let pts = t.line(&self.session);
            let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>().max(1e-9);
            let mut best: Option<(f64, f64)> = None;
            let mut run = 0.0;
            for w in pts.windows(2) {
                let l = w[0].distance(w[1]);
                if let (Some(a), Some(b)) = (self.to_screen(w[0]), self.to_screen(w[1])) {
                    let (d, u) = seg_dist(to_d(p), to_d(a), to_d(b));
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, (run + u * l) / total));
                    }
                }
                run += l;
            }
            let Some((_, at)) = best else { return };
            (at * 100.0).round() / 100.0
        };
        if let Tool::EdgePlane(t) = &mut self.tool {
            t.value = v;
        }
        if resp.drag_stopped() {
            self.commit_tool();
        }
    }

    /// Offset Edge on a body edge: where each face's arrow sits on screen (its middle and the way it points).
    pub(super) fn body_edge_arrows(&self, t: &crate::workspace::tools::BodyEdgeOffsetTool) -> Vec<(Pos2, egui::Vec2)> {
        let base = t.anchor + t.dir() * t.distance;
        t.faces
            .iter()
            .enumerate()
            .filter_map(|(i, (_, d, _))| {
                let from = if i == t.active { base } else { t.anchor };
                let (s0, sdir, _) = self.handle_frame(from, *d)?;
                Some((s0 + sdir * 18.0, sdir))
            })
            .collect()
    }

    fn body_edge_offset_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        let Tool::BodyEdgeOffset(t) = &self.tool else { return };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && let Some(i) = self.body_edge_arrows(t).iter().position(|(c, _)| (p - *c).length() < 14.0)
            && let Tool::BodyEdgeOffset(t) = &mut self.tool
        {
            if t.active != i {
                t.active = i;
                t.distance = 0.0;
            }
            t.dragging = Some((p, t.distance));
            self.numeric = None;
        }
        let Tool::BodyEdgeOffset(t) = &self.tool else { return };
        let (Some((p0, v0)), Some(p)) = (t.dragging, pointer) else { return };
        let Some((_, sdir, px_per_mm)) = self.handle_frame(t.anchor, t.dir()) else { return };
        let v = ((v0 + (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9)) * 10.0).round() / 10.0;
        if let Tool::BodyEdgeOffset(t) = &mut self.tool {
            t.distance = v;
            if resp.drag_stopped() {
                t.dragging = None;
            }
        }
    }

    /// Takes hold of a pattern's arrow: its direction becomes the active one and the others keep their values. A
    /// count typed into Quantity is kept (#96); a typed spacing makes way.
    pub(in crate::workspace) fn pull_pattern_arrow(&mut self, axis: usize, at: egui::Pos2) {
        self.take_pattern_count();
        self.numeric = None;
        if let Tool::Pattern(t) = &mut self.tool
            && axis < t.dirs.len()
        {
            t.pull(axis);
            t.dragging = Some((at, t.dirs[axis].distance));
        }
    }

    fn pattern_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        let Tool::Pattern(t) = &self.tool else { return };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let (pivot, frame) = (t.pivot, t.frame);
        // Where the button went down: a quick pull is well past the arrow by the time it counts as a drag (#96).
        // The dot moves the gizmo while the tool runs on bodies or faces; an opened step's stays where it is.
        let free = t.step.is_none() && !t.on_curves();
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            if free && self.near_dot(pivot, p) {
                self.take_pattern_value();
                if let Tool::Pattern(t) = &mut self.tool {
                    t.relocating = true;
                }
            } else if let Some(a) = self.pattern_hit(t, p) {
                self.pull_pattern_arrow(a, p);
            }
        }
        if matches!(&self.tool, Tool::Pattern(t) if t.relocating) {
            // The arrows keep to their axes wherever the dot lands.
            let target = pointer.and_then(|p| self.center_target(p));
            if let Tool::Pattern(t) = &mut self.tool {
                if let Some((at, _)) = target {
                    t.pivot = at;
                }
                if resp.drag_stopped() {
                    (t.relocating, t.relocated) = (false, true);
                }
            }
            return;
        }
        let Tool::Pattern(t) = &self.tool else { return };
        let (Some((p0, v0)), Some(p)) = (t.dragging, pointer) else { return };
        let axis = t.active.min(2);
        let sign = self.toward_viewer(frame.axes[axis]);
        let Some((_, sdir, px_per_mm)) = self.handle_frame(pivot, frame.axes[axis] * sign) else { return };
        let v = ((v0 + (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9) * sign) * 10.0).round() / 10.0;
        if let Tool::Pattern(t) = &mut self.tool {
            t.dirs[axis].distance = v;
            if resp.drag_stopped() {
                t.dragging = None;
            }
        }
    }

    /// Dragging the Section View arrow slides the cut.
    fn section_drags(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        let Some(sec) = self.section.filter(|s| s.editing) else { return false };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let Some((s0, sdir, px_per_mm)) = self.handle_frame(sec.origin(), sec.normal) else { return false };
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = pointer
            && seg_dist(to_d(p), to_d(s0), to_d(s0 + sdir * 46.0)).0 < 14.0
            && let Some(s) = &mut self.section
        {
            s.dragging = Some((p, s.offset));
        }
        // The tilt handles: out along the plane, each tilting the cut about the other's line.
        let reach = SECTION_TURN / px_per_mm.max(1e-9);
        let (u, v) = sec.axes();
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = pointer
            && let Some(k) = [u, v].iter().position(|a| self.to_screen(sec.origin() + *a * reach).is_some_and(|h| h.distance(p) < 13.0))
            && let Some(s) = &mut self.section
        {
            s.center = s.origin();
            s.offset = 0.0;
            s.turning = Some((k, p, s.normal));
        }
        if let Some((k, p0, n0)) = sec.turning
            && let Some(p) = pointer
        {
            let (along, about) = if k == 0 { (u, v) } else { (v, u) };
            let (Some(h), Some(hn)) =
                (self.to_screen(sec.origin() + along * reach), self.to_screen(sec.origin() + along * reach + n0 * reach))
            else {
                return true;
            };
            let dir = (hn - h).normalized();
            let angle = ((p - p0).dot(dir) as f64 / SECTION_TURN).atan();
            if let Some(s) = &mut self.section {
                s.normal = (glam::DQuat::from_axis_angle(about.normalize(), -angle * if k == 0 { 1.0 } else { -1.0 }) * n0).normalize();
                if resp.drag_stopped() {
                    s.turning = None;
                }
            }
            return true;
        }
        let Some(s) = &mut self.section else { return false };
        let (Some((p0, v0)), Some(p)) = (s.dragging, pointer) else { return false };
        // The arrow points at the side cut away (s16-021), and the cut follows the pointer along it.
        s.offset = v0 + (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9);
        if resp.drag_stopped() {
            s.dragging = None;
        }
        true
    }

    pub(super) fn handle_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        if self.visualizing && self.decal_drags(ui, resp) {
            return;
        }
        if matches!(self.tool, Tool::Idle) && self.section_drags(ui, resp) {
            return;
        }
        if self.label_drags(ui, resp) || self.side_drags(ui, resp) || self.curve_drags(ui, resp) || self.trim_drags(ui, resp) {
            return;
        }
        if self.sketch_drags(ui, resp) {
            return;
        }
        if matches!(self.tool, Tool::Move(_)) {
            self.move_drags(ui, resp);
            return;
        }
        if matches!(self.tool, Tool::Pattern(_)) {
            self.pattern_drags(ui, resp);
            return;
        }
        if matches!(self.tool, Tool::CircularPattern(_)) {
            self.circular_drags(ui, resp);
            return;
        }
        if matches!(self.tool, Tool::Scale(_)) {
            self.scale_drags(ui, resp);
            return;
        }
        if matches!(&self.tool, Tool::RotateAxis(t) if t.axis.is_some()) {
            self.rotate_axis_drags(ui, resp);
            return;
        }
        if matches!(self.tool, Tool::EdgePlane(_)) {
            self.edge_plane_drags(ui, resp);
            return;
        }
        if matches!(self.tool, Tool::BodyEdgeOffset(_)) {
            self.body_edge_offset_drags(ui, resp);
            return;
        }
        let pressed = resp.drag_started_by(egui::PointerButton::Primary);
        let released = resp.drag_stopped();
        // A grab is tested where the button went down (the pointer has moved a little by the time a drag starts).
        let pointer = ui.input(|i| if pressed { i.pointer.press_origin().or(i.pointer.interact_pos()) } else { i.pointer.interact_pos() });
        if self.align_drags(pressed, released, pointer)
            || self.draft_drags(pressed, released, pointer)
            || self.revolve_height_drags(pressed, released, pointer)
            || self.revolve_angle_drags(pressed, released, pointer)
            || self.chamfer2_drags(pressed, released, pointer)
            || self.two_side_drags(pressed, released, pointer)
            || self.fillet_slider_drags(pressed, released, pointer)
            || self.primitive_drags(pressed, released, pointer)
        {
            return;
        }
        let Some((base, dir, value, per_mm)) = self.arrow_handle() else { return };
        let Some((s0, sdir, px_per_mm)) = self.handle_frame(base, dir) else { return };
        if pressed
            && let Some(p) = pointer
            && self.single_arrow_hit(p)
        {
            self.numeric = None;
            match &mut self.tool {
                Tool::Extrude(t) => {
                    t.dragging = Some((p, value));
                    t.draft_active = false;
                }
                Tool::Fillet(t) => {
                    t.dragging = Some((p, value));
                    self.pull_limit = crate::workspace::PullLimit::default();
                }
                Tool::Shell(t) => t.dragging = Some((p, value)),
                Tool::OffsetFace(t) => t.dragging = Some((p, value)),
                Tool::OffsetEdge(t) => t.dragging = Some((p, value)),
                Tool::OffsetPlane(t) => t.dragging = Some((p, value)),
                _ => {}
            }
        }
        let start = match &self.tool {
            Tool::Extrude(t) => t.dragging,
            Tool::Fillet(t) => t.dragging,
            Tool::Shell(t) => t.dragging,
            Tool::OffsetFace(t) => t.dragging,
            Tool::OffsetEdge(t) => t.dragging,
            Tool::OffsetPlane(t) => t.dragging,
            _ => None,
        };
        if let (Some((p0, v0)), Some(p)) = (start, pointer) {
            // (A step opened from History is made already: it stays a fillet or a chamfer too.)
            let live = self.is_live() || self.tool.opened_step().is_some();
            let along = (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9) * per_mm;
            let onto = self.extrude_onto(p, s0, sdir);
            let onto_offset = match &self.tool {
                Tool::OffsetFace(t) if t.fillet.is_none() && t.faces.len() == 1 => {
                    self.onto_face(p, s0, sdir, t.anchor, t.dir, Some((t.body, t.faces[0]))).map(|(.., d)| d)
                }
                _ => None,
            };
            // Off the axis over nothing, letting go cancels the pull (back to where it began).
            let lost = Self::off_axis(p, s0, sdir) && onto.is_none() && onto_offset.is_none();
            let snap = |v: f64| {
                // Snap to 0.1 mm while dragging, which is what typed values usually are.
                (v * 10.0).round() / 10.0
            };
            match &mut self.tool {
                // 26.200: pulled off its axis onto a flat face, the arrow reaches to it (To Object); back on the axis,
                // the distance takes over again.
                Tool::Extrude(t) => match onto {
                    Some((target, d)) => {
                        t.to = Some(target);
                        t.distance = d;
                    }
                    // Off the axis over nothing it waits where it began (letting go there cancels).
                    None => {
                        t.to = None;
                        t.distance = if lost { v0 } else { snap(v0 + along) };
                    }
                },
                // One arrow for both, as observed: pulled away from the part it rounds, pushed into it it bevels. Once
                // made, the step stays a fillet or a chamfer (the manual: no switching within one operation).
                Tool::Fillet(t) if t.two.is_some() => t.radius = snap(v0 + along).max(0.0),
                Tool::Fillet(t) => {
                    let v = snap(v0 + along);
                    let v = match (live, t.chamfer) {
                        (true, true) => v.min(0.0),
                        (true, false) => v.max(0.0),
                        _ => v,
                    };
                    t.pulled |= v != 0.0 || v0 != 0.0;
                    if v != 0.0 {
                        t.chamfer = v < 0.0;
                    }
                    if self.pull_limit.chamfer != t.chamfer {
                        self.pull_limit = crate::workspace::PullLimit { chamfer: t.chamfer, ..Default::default() };
                    }
                    let limited = self.settings.fillet_limit;
                    t.radius = if limited { self.pull_limit.reach(v.abs()) } else { v.abs() };
                    if t.radius < v.abs() {
                        ui.ctx().request_repaint();
                    }
                    // Let go past the limit: the biggest that worked.
                    if limited && released && self.pull_limit.good > 0.0 && self.pull_limit.bad.is_some_and(|b| v.abs() >= b) {
                        t.radius = self.pull_limit.good;
                    }
                }
                Tool::Shell(t) => t.thickness = snap((v0 + along).max(0.0)),
                // Pulled off its axis onto a flat face, the face's offset reaches it; back on the axis, the drag rules.
                Tool::OffsetFace(t) => t.distance = onto_offset.unwrap_or_else(|| snap(v0 + along)),
                Tool::OffsetEdge(t) => t.distance = snap(v0 + along),
                Tool::OffsetPlane(t) => t.distance = snap(v0 + along),
                _ => {}
            }
            if released {
                match self.tool.clone() {
                    Tool::Extrude(mut t) => {
                        t.dragging = None;
                        if lost && matches!(self.tool, Tool::Extrude(_)) {
                            t.distance = v0;
                            t.to = None;
                            self.tool = Tool::Extrude(t);
                        } else {
                            self.tool = Tool::Extrude(t.clone());
                            self.apply_extrude(&t);
                        }
                    }
                    Tool::Fillet(mut t) => {
                        t.dragging = None;
                        self.tool = Tool::Fillet(t.clone());
                        self.apply_fillet(&t);
                    }
                    Tool::Shell(mut t) => {
                        t.dragging = None;
                        let step = t.step.is_some();
                        self.tool = Tool::Shell(t);
                        if step {
                            self.commit_tool();
                        }
                    }
                    // Applied on release, as observed (364, 368); the handle stays to pull the same step again.
                    Tool::OffsetFace(mut t) => {
                        t.dragging = None;
                        self.tool = Tool::OffsetFace(t);
                        self.commit_tool();
                    }
                    Tool::OffsetEdge(mut t) => {
                        t.dragging = None;
                        self.tool = Tool::OffsetEdge(t);
                    }
                    Tool::OffsetPlane(mut t) => {
                        t.dragging = None;
                        self.tool = Tool::OffsetPlane(t);
                    }
                    _ => {}
                }
            }
        }
    }

    /// The single fillet or chamfer arrow's screen center and pull axis.
    pub(in crate::workspace) fn fillet_handle_frame(&self) -> Option<(Pos2, egui::Vec2)> {
        let Tool::Fillet(t) = &self.tool else { return None };
        if t.two.is_some() {
            return None;
        }
        let (base, dir, ..) = self.arrow_handle()?;
        self.handle_frame(base, dir).map(|(center, axis, _)| (center, axis))
    }

    /// The profile knob runs from the edge (sharper) toward the arrow (flatter).
    pub(super) fn fillet_slider(&self) -> Option<(Pos2, Pos2, Pos2)> {
        let Tool::Fillet(t) = &self.tool else { return None };
        if t.chamfer || t.radius.abs() < 1e-9 || t.chordal || t.setback || t.dragging.is_some() {
            return None;
        }
        let (arrow, _) = self.fillet_handle_frame()?;
        let edge = self.to_screen(t.anchor)?;
        let lead = edge - arrow;
        let span = lead.length();
        if span <= FILLET_ARROW_REACH {
            return None;
        }
        let along = lead / span;
        let distance = span * (0.5 + 0.4 * t.curvature as f32);
        // Give each control its own grab area, even at the flatter end of the slider.
        let past_tip = (distance - FILLET_ARROW_HALF).max(0.0);
        let clearance = FILLET_ARROW_HIT_SLOP + FILLET_SLIDER_HIT_RADIUS + 1.0;
        let aside = (clearance * clearance - past_tip * past_tip).max(0.0).sqrt();
        let knob = arrow + along * distance + vec2(-along.y, along.x) * aside;
        Some((edge, arrow, knob))
    }

    /// Dragging the profile slider's knob sets the curvature; released, the fillet is applied with it.
    fn fillet_slider_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        let Some((e, s0, knob)) = self.fillet_slider() else { return false };
        if pressed
            && let Some(p) = pointer
            && p.distance(knob) < FILLET_SLIDER_HIT_RADIUS
            && let Tool::Fillet(t) = &mut self.tool
        {
            t.slider = Some((p, t.curvature));
            self.numeric = None;
        }
        let Tool::Fillet(t) = &mut self.tool else { return false };
        let Some((p0, c0)) = t.slider else { return false };
        if let Some(p) = pointer {
            let span = (s0 - e).length().max(1.0);
            let along = (p - p0).dot((s0 - e) / span) / span;
            t.curvature = ((c0 - along as f64 / 0.4) * 100.0).round().clamp(-100.0, 100.0) / 100.0;
        }
        if released {
            t.slider = None;
            let t = t.clone();
            self.preview = None;
            self.apply_fillet(&t);
        }
        true
    }

    /// Screen center of a Two-Distance handle, beyond the measured endpoint.
    pub(in crate::workspace) fn chamfer_side_handle_center(end: Pos2, axis: egui::Vec2) -> Pos2 {
        end + axis * (FILLET_ARROW_HALF + 6.0)
    }

    fn chamfer_side_handle_hit(p: Pos2, end: Pos2, axis: egui::Vec2) -> bool {
        let center = Self::chamfer_side_handle_center(end, axis);
        let half = axis * FILLET_ARROW_HALF;
        (p - end).dot(axis) > 0.0 && seg_dist(to_d(p), to_d(center - half), to_d(center + half)).0 < f64::from(FILLET_ARROW_HIT_SLOP)
    }

    /// Two-Distance chamfer's second endpoint, the direction it pulls along, and points per millimeter.
    pub(super) fn chamfer2_handle(&self) -> Option<(Pos2, egui::Vec2, f64)> {
        let Tool::Fillet(t) = &self.tool else { return None };
        let two = t.two.as_ref()?;
        self.handle_frame(t.anchor + two.dirs[1] * two.d2, two.dirs[1])
    }

    /// Pulling Two-Distance's second arrow sets the other face's distance; released, the chamfer is applied.
    fn chamfer2_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        let Some((s0, sdir, px_per_mm)) = self.chamfer2_handle() else { return false };
        if pressed
            && let Some(p) = pointer
            && Self::chamfer_side_handle_hit(p, s0, sdir)
            && (!self.single_arrow_hit(p)
                || self.arrow_handle().and_then(|(base, dir, ..)| self.handle_frame(base, dir)).is_none_or(|(end, axis, _)| {
                    p.distance(Self::chamfer_side_handle_center(s0, sdir)) < p.distance(Self::chamfer_side_handle_center(end, axis))
                }))
            && let Tool::Fillet(t) = &mut self.tool
            && let Some(two) = &mut t.two
        {
            two.dragging = Some((p, two.d2));
            self.numeric = None;
        }
        let Tool::Fillet(t) = &mut self.tool else { return false };
        let Some(two) = &mut t.two else { return false };
        let Some((p0, v0)) = two.dragging else { return false };
        if let Some(p) = pointer {
            two.d2 = (((v0 + (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9)) * 10.0).round() / 10.0).max(0.0);
        }
        if released {
            two.dragging = None;
            let t = t.clone();
            self.apply_fillet(&t);
        }
        true
    }

    /// The placed primitive's arrow under `p` (the arrow sits just past its tip, pointing out).
    pub(super) fn primitive_hit(&self, p: Pos2) -> Option<crate::workspace::tools::PrimitiveHandle> {
        let Tool::Primitive(t) = &self.tool else { return None };
        t.handles(self.camera.basis().0)
            .into_iter()
            .filter_map(|h| {
                let (s0, sdir, _) = self.handle_frame(h.tip, h.dir)?;
                let d = (p - (s0 + sdir * 10.0)).length();
                (d < 14.0).then_some((h, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(h, _)| h)
    }

    /// Pulling one of a primitive's arrows changes its size (tenths of a mm); let go, the live step is made again.
    fn primitive_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        if !matches!(&self.tool, Tool::Primitive(t) if t.at.is_some()) {
            return false;
        }
        if pressed
            && let Some(p) = pointer
            && let Some(h) = self.primitive_hit(p)
            && let Tool::Primitive(t) = &mut self.tool
        {
            t.active = h.size;
            t.end = h.end;
            t.dragging = Some((p, t.size(h.size)));
            self.numeric = None;
        }
        let Tool::Primitive(t) = &self.tool else { return false };
        let Some((p0, v0)) = t.dragging else { return false };
        let held = t.handles(self.camera.basis().0).into_iter().find(|h| h.size == t.active && h.end == t.end);
        if let (Some(p), Some(h)) = (pointer, held)
            && let Some((_, sdir, px_per_mm)) = self.handle_frame(h.tip, h.dir)
        {
            let along = (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9) * h.per_mm;
            // The height arrow points the way the height goes: pulled further out, it grows either way.
            let sign = if h.size == crate::workspace::tools::PrimitiveTool::HEIGHT { v0.signum() } else { 1.0 };
            let v = ((v0 + along * sign) * 10.0).round() / 10.0;
            if let Tool::Primitive(t) = &mut self.tool {
                let size = t.active;
                t.set_size(size, v);
            }
        }
        if released && let Tool::Primitive(mut t) = self.tool.clone() {
            t.dragging = None;
            if let Some((id, params)) = t.request()
                && self.run_live(id, params.clone(), false)
            {
                t.applied = Some(params);
            }
            self.tool = Tool::Primitive(t);
        }
        true
    }

    /// Two-Sided's second arrow: on the profile's other side, pointing away from it (screen spot, the screen way it
    /// points, pixels per mm).
    pub(super) fn two_side_handle(&self) -> Option<(Pos2, egui::Vec2, f64)> {
        let Tool::Extrude(t) = &self.tool else { return None };
        let d2 = t.two?;
        let way = -t.normal * if t.distance < 0.0 { -1.0 } else { 1.0 };
        let base = t.origin + t.normal * t.start_offset.unwrap_or(0.0);
        self.handle_frame(base + way * d2, way)
    }

    /// Dragging Two-Sided's second arrow sets how far the other side goes (tenths of a mm); let go, it's applied.
    fn two_side_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        let Some((s0, sdir, px_per_mm)) = self.two_side_handle() else { return false };
        if pressed
            && let Some(p) = pointer
            && (p - s0).length() < 16.0
            // Where they overlap (a short other side sits right under the main arrow) the nearer arrow takes it.
            && self
                .arrow_handle()
                .and_then(|(base, dir, ..)| self.handle_frame(base, dir))
                .is_none_or(|(main, ..)| (p - s0).length() < (p - main).length())
            && let Tool::Extrude(t) = &mut self.tool
            && let Some(d2) = t.two
        {
            t.two_dragging = Some((p, d2));
            t.draft_active = false;
            self.numeric = None;
        }
        let Tool::Extrude(t) = &mut self.tool else { return false };
        let Some((p0, v0)) = t.two_dragging else { return false };
        if let Some(p) = pointer {
            t.two = Some((((v0 + (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9)) * 10.0).round() / 10.0).max(0.1));
        }
        if released {
            t.two_dragging = None;
            let t = t.clone();
            if t.distance.abs() > 1e-9 {
                self.apply_extrude(&t);
            }
        }
        true
    }

    /// Where Extrude's draft handle swings, or None when there isn't one: on a profile from the first pull, on a body's
    /// face only with a draft from the card (both as observed). Never looking straight down the extrude, nor while a
    /// click picks To Object's or From Plane's face.
    pub(in crate::workspace) fn draft_ring(&self) -> Option<DraftRing> {
        let Tool::Extrude(t) = &self.tool else { return None };
        let has_draft = t.draft != 0.0 || t.draft_active;
        if t.picking.is_some() || t.distance.abs() < 1e-9 || !(has_draft || matches!(t.target, Target::Region { .. })) {
            return None;
        }
        let center = t.origin + t.normal * t.distance;
        let axis = t.normal * t.distance.signum();
        let back = self.camera.back();
        let across = axis.cross(back);
        // `world_per_pixel` is for the view's target: in perspective, what's nearer looks bigger.
        let nearness = if self.camera.is_ortho() {
            1.0
        } else {
            (self.camera.eye() - center).dot(back) / (self.camera.eye() - self.camera.target).dot(back)
        };
        (across.length() > 0.05 && nearness > 0.0).then(|| DraftRing {
            center,
            axis,
            across: across.normalize(),
            radius: self.camera.world_per_pixel(self.size().y) * nearness * DRAFT_RING,
        })
    }

    /// Where the draft handle sits on screen, and which way the ring runs there.
    pub(super) fn draft_handle(&self) -> Option<(Pos2, egui::Vec2)> {
        let Tool::Extrude(t) = &self.tool else { return None };
        let ring = self.draft_ring()?;
        let at = self.to_screen(ring.at(t.draft))?;
        let along = self.to_screen(ring.at(t.draft + 1.0))? - at;
        Some((at, along.normalized()))
    }

    /// Whether `p` is on the draft handle. Seen nearly along the extrude it lies over the arrow: the nearer one takes it.
    pub(super) fn draft_hit(&self, p: Pos2) -> bool {
        let (Some((at, _)), Some(ring)) = (self.draft_handle(), self.draft_ring()) else { return false };
        let d = (p - at).length();
        d < 16.0 && self.to_screen(ring.center).is_none_or(|arrow| d < (p - arrow).length())
    }

    /// Typed numbers go to Extrude's draft angle (or back to its distance). What was typed for the other one is dropped.
    pub(in crate::workspace) fn set_draft_active(&mut self, on: bool) {
        if let Tool::Extrude(t) = &mut self.tool
            && t.draft_active != on
        {
            t.draft_active = on;
            self.numeric = None;
        }
    }

    /// Makes Extrude's handle at `c` the one typed numbers go to, and returns the number its value box opens with. None
    /// when `c` is on neither the draft handle nor the arrow.
    pub(super) fn take_extrude_handle(&mut self, c: Pos2) -> Option<String> {
        let draft = self.draft_hit(c);
        if !draft && !self.single_arrow_hit(c) {
            return None;
        }
        self.set_draft_active(draft);
        let Tool::Extrude(t) = &self.tool else { return None };
        if draft { Some(t.draft.to_string()) } else { pill_number(&format_length(t.distance, self.session.doc.units)) }
    }

    /// Dragging the draft handle leans Extrude's walls by as much as it turns around the ring, in whole degrees; let
    /// go, the angle is applied.
    fn draft_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        if pressed
            && let Some(p) = pointer
            && self.draft_hit(p)
            && let Tool::Extrude(t) = &mut self.tool
        {
            t.drafting = Some((p, t.draft));
            t.draft_active = true;
            self.numeric = None;
        }
        let Tool::Extrude(t) = &self.tool else { return false };
        let Some((p0, a0)) = t.drafting else { return false };
        let turned = pointer.and_then(|p| {
            let ring = self.draft_ring()?;
            let angle = |p: Pos2| {
                let v = self.on_plane(p, ring.center, ring.axis.cross(ring.across))? - ring.center;
                Some(v.dot(ring.across).atan2(v.dot(ring.axis)).to_degrees())
            };
            // The short way round.
            Some((angle(p)? - angle(p0)? + 180.0).rem_euclid(360.0) - 180.0)
        });
        let Tool::Extrude(t) = &mut self.tool else { return false };
        if let Some(turned) = turned {
            // (Adding 0 turns -0 into 0, which the pill would show as "-0°".)
            t.draft = (a0 + turned).round().clamp(-DRAFT_MAX, DRAFT_MAX) + 0.0;
        }
        if released {
            t.drafting = None;
            let t = t.clone();
            // An angle that can't be built leaves the part, and the handle, at the last one that could.
            if !self.apply_extrude(&t)
                && let Tool::Extrude(t) = &mut self.tool
            {
                t.draft = a0;
            }
        }
        true
    }

    /// Whether `p` is on the running tool's single arrow (Extrude, Chamfer/Fillet, Shell, the offsets, Revolve).
    pub(super) fn single_arrow_hit(&self, p: Pos2) -> bool {
        if let Some((center, axis)) = self.fillet_handle_frame() {
            let half = axis * FILLET_ARROW_HALF;
            return seg_dist(to_d(p), to_d(center - half), to_d(center + half)).0 < f64::from(FILLET_ARROW_HIT_SLOP);
        }
        let Some((base, dir, ..)) = self.arrow_handle() else { return false };
        let Some((s0, sdir, _)) = self.handle_frame(base, dir) else {
            // Revolve's circle seen edge-on: the handle moves straight at the viewer, so it has no way along the screen.
            return matches!(self.tool, Tool::Revolve(_)) && self.to_screen(base).is_some_and(|s| s.distance(p) < 14.0);
        };
        let (from, tip) = match self.tool {
            Tool::Fillet(_) => return Self::chamfer_side_handle_hit(p, s0, sdir),
            // Revolve's ↔ is centred on its spot.
            Tool::Revolve(_) => (s0 - sdir * 16.0, s0 + sdir * 16.0),
            _ => (s0, s0 + sdir * 46.0),
        };
        seg_dist(to_d(p), to_d(from), to_d(tip)).0 < 14.0
    }

    /// The running tool's arrow: where it sits, which way it points, its value, and how much one mm of drag adds.
    pub(in crate::workspace) fn arrow_handle(&self) -> Option<(DVec3, DVec3, f64, f64)> {
        Some(match &self.tool {
            Tool::Extrude(t) => (t.origin + t.normal * t.distance, t.normal, t.distance, 1.0),
            // Two-Distance: the first arrow lies on its face.
            Tool::Fillet(t) if let Some(two) = &t.two => (t.anchor + two.dirs[0] * t.radius, two.dirs[0], t.radius, 1.0),
            Tool::Fillet(t) => {
                // A chamfer is the arrow pushed the other way: a negative value along it.
                let v = if t.chamfer { -t.radius } else { t.radius };
                (t.anchor + t.dir * v, t.dir, v, 1.0)
            }
            Tool::Shell(t) => (t.anchor + t.dir * t.thickness, t.dir, t.thickness, 1.0),
            Tool::OffsetFace(t) => (t.anchor + t.dir * t.distance, t.dir, t.distance, 1.0),
            Tool::OffsetEdge(t) => (t.anchor + t.dir * t.distance, t.dir, t.distance, 1.0),
            Tool::OffsetPlane(t) => (t.anchor + t.dir * t.distance, t.dir, t.distance, 1.0),
            // Around the circle it travels: degrees per mm of that circle.
            Tool::Revolve(t) => {
                let (at, along) = self.revolve_handle(t)?;
                let (c, foot, _) = self.revolve_frame(t)?;
                (at, along, t.angle, 180.0 / (std::f64::consts::PI * c.distance(foot)))
            }
            _ => return None,
        })
    }

    /// Extrude's arrow dragged well off its axis over a flat face (not its own, not side-on): that face as a To Object
    /// target, and how far along the profile's normal it is.
    fn extrude_onto(&self, p: Pos2, s0: Pos2, sdir: egui::Vec2) -> Option<(serde_json::Value, f64)> {
        let Tool::Extrude(t) = &self.tool else { return None };
        let own = match t.target {
            crate::workspace::tools::Target::Face { body, face } => Some((body, face)),
            _ => None,
        };
        if let Some((body, face, d)) = self.onto_face(p, s0, sdir, t.origin, t.normal, own) {
            return Some((serde_json::json!({ "body": body.0, "face": face }), d));
        }
        // A round or free-form face: as far as the point under the pointer, for the arrow.
        if t.symmetric || !Self::off_axis(p, s0, sdir) {
            return None;
        }
        let Some((shapecraft_doc::Pick::Face { body, face }, at)) = self.pick_at(p) else { return None };
        if self.session.kernel.face_plane(&self.session.doc.body(body)?.shape, face).ok()?.is_some() {
            return None;
        }
        let d = (at - t.origin).dot(t.normal);
        (d.abs() > 1e-6).then(|| (serde_json::json!({ "body": body.0, "face": face }), d))
    }

    /// A handle pulled well off its axis (40 points) over another flat face that isn't side-on to it: that face and
    /// how far it is from `origin` along `normal` (the To Object reach of Extrude and Offset Face).
    fn onto_face(
        &self,
        p: Pos2,
        s0: Pos2,
        sdir: egui::Vec2,
        origin: DVec3,
        normal: DVec3,
        own: Option<(shapecraft_doc::ItemId, u32)>,
    ) -> Option<(shapecraft_doc::ItemId, u32, f64)> {
        if !Self::off_axis(p, s0, sdir) {
            return None;
        }
        let (body, face) = self.face_under(p)?;
        if own == Some((body, face)) {
            return None;
        }
        let fp = self.session.kernel.face_plane(&self.session.doc.body(body)?.shape, face).ok()??;
        if fp.normal.dot(normal).abs() < 0.1 {
            return None;
        }
        let d = (fp.origin - origin).dot(normal);
        (d.abs() > 1e-6).then_some((body, face, d))
    }

    /// The pointer is well off the handle's axis on screen.
    fn off_axis(p: Pos2, s0: Pos2, sdir: egui::Vec2) -> bool {
        let off = p - s0;
        (off.x * sdir.y - off.y * sdir.x).abs() >= 40.0
    }

    /// Revolve's height arrow: on the axis level with the profile's middle, raised by the height, pointing along the
    /// axis. Its screen point, screen direction and pixels per mm.
    pub(super) fn revolve_height_handle(&self) -> Option<(Pos2, egui::Vec2, f64)> {
        let Tool::Revolve(t) = &self.tool else { return None };
        t.params(t.angle)?;
        let (_, foot, axis) = self.revolve_frame(t)?;
        self.handle_frame(foot + axis * t.height, axis)
    }

    /// Dragging the height arrow raises the helix along the axis (0.1 mm steps); typing then sets the height.
    fn revolve_height_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        let Some((at, sdir, px_per_mm)) = self.revolve_height_handle() else { return false };
        if pressed
            && let Some(p) = pointer
            && (p - at).length() < 14.0
            // Where they overlap (a quarter turn seen edge-on) the nearer handle takes it, the angle's on a tie.
            && self.arrow_handle().and_then(|(turned, ..)| self.to_screen(turned)).is_none_or(|main| p.distance(at) < p.distance(main) - 0.5)
            && let Tool::Revolve(t) = &mut self.tool
        {
            t.lifting = Some((p, t.height));
            t.height_typed = true;
            self.numeric = None;
        }
        let Tool::Revolve(t) = &mut self.tool else { return false };
        let Some((p0, h0)) = t.lifting else { return false };
        if let Some(p) = pointer {
            let along = (p - p0).dot(sdir) as f64 / px_per_mm.max(1e-9);
            t.height = ((h0 + along) * 10.0).round() / 10.0;
            // Back to a flat revolve, the angle goes back within one turn.
            t.angle = t.angle.clamp(-t.max_angle(), t.max_angle());
        }
        if released {
            t.lifting = None;
        }
        true
    }

    /// Dragging Revolve's handle turns the profile after the pointer, in steps; a full turn starts again from nothing.
    fn revolve_angle_drags(&mut self, pressed: bool, released: bool, pointer: Option<Pos2>) -> bool {
        let Tool::Revolve(t) = &self.tool else { return false };
        let Some((c, foot, axis)) = self.revolve_frame(t) else { return false };
        let turn = (axis, c - foot);
        if pressed
            && let Some(p) = pointer
            && self.single_arrow_hit(p)
            && let Some(now) = self.angle_about(p, foot, turn)
            && let Tool::Revolve(t) = &mut self.tool
        {
            let full = t.height.abs() <= 1e-9 && (t.angle.abs() - 360.0).abs() < 1e-9;
            t.dragging = Some((now, if full { 0.0 } else { t.angle }));
            t.height_typed = false;
            self.numeric = None;
        }
        let Tool::Revolve(t) = &self.tool else { return false };
        let Some(held) = t.dragging else { return false };
        let (now, mut pulled) = pointer.map_or(held, |p| self.turned_by(p, foot, turn, held));
        if let Tool::Revolve(t) = &mut self.tool {
            let rises = t.height.abs() > 1e-9;
            if rises {
                pulled = pulled.clamp(-t.max_angle(), t.max_angle());
            }
            let stepped = |pulled: f64| (pulled / STEP).round() * STEP;
            let a = stepped(pulled);
            // Held without reaching another step, the angle stays as it was (a full turn, or one typed between steps).
            if a != stepped(held.1) {
                // Pulled on past a full turn it starts over (360, then 5), and back again; one that rises winds on.
                let a = if rises || a.abs() <= 360.0 { a } else { a.signum() * ((a.abs() - STEP).rem_euclid(360.0) + STEP) };
                // (Adding 0 turns a -0 into 0.)
                t.angle = a + 0.0;
            }
            t.dragging = (!released).then_some((now, pulled));
        }
        true
    }

    /// Where Revolve's handle is, the profile's middle turned by the angle, and the way it goes round from there. None
    /// with the middle on the axis.
    pub(super) fn revolve_handle(&self, t: &RevolveTool) -> Option<(DVec3, DVec3)> {
        let (c, foot, axis) = self.revolve_frame(t)?;
        let arm = glam::DQuat::from_axis_angle(axis, t.angle.to_radians()) * (c - foot);
        (arm.length() > 1e-9).then(|| (foot + arm, axis.cross(arm).normalize()))
    }

    /// The arrow of a handle that goes round `axis` (unit) from `at`, the way `along`, as it lies on screen: flat in the
    /// plane it turns in, always the same size. Seen edge-on that would be a sliver, so there it faces the screen,
    /// upright where it goes straight at the viewer. None with `at` behind the camera.
    pub(super) fn turning_arrow(&self, at: DVec3, along: DVec3, axis: DVec3) -> Option<[Pos2; 10]> {
        let s0 = self.to_screen(at)?;
        let outline = arrow_outline(14.0);
        // A handle on the axis itself has no way round.
        let along = if along.length() > 1e-9 { along.normalize() } else { DVec3::ZERO };
        let flat = || {
            let out = axis.cross(along);
            let (_, sight) = self.camera.ray(self.local(s0), self.size());
            if along == DVec3::ZERO || axis.dot(sight).abs() <= EDGE_ON {
                return None;
            }
            // Measured across the view, so the size doesn't depend on which way the arrow points.
            let (_, _, px_per_mm) = self.handle_frame(at, self.camera.basis().0)?;
            let mut pts = [s0; 10];
            for (p, v) in pts.iter_mut().zip(outline) {
                *p = self.to_screen(at + (along * f64::from(v.x) + out * f64::from(v.y)) / px_per_mm)?;
            }
            Some(pts)
        };
        flat().or_else(|| {
            let dir = self.handle_frame(at, along).map_or(vec2(0.0, -1.0), |(_, d, _)| d);
            let perp = vec2(-dir.y, dir.x);
            Some(outline.map(|v| s0 + dir * v.x + perp * v.y))
        })
    }

    /// The profile's middle, the nearest point of the axis to it, and the axis direction.
    pub(super) fn revolve_frame(&self, t: &RevolveTool) -> Option<(DVec3, DVec3, DVec3)> {
        let c = crate::workspace::tools::ExtrudeTool::profile_middle(&self.session, t.profile)?;
        let (o, d) = t.axis_line(&self.session)?;
        Some((c, o + d * (c - o).dot(d), d))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod draft_tests {
    use super::*;
    use crate::workspace::tools::ExtrudeTool;
    use egui::{Rect, vec2};
    use serde_json::json;
    use shapecraft_doc::Pick;
    use shapecraft_kernel::Kernel;
    use std::f64::consts::FRAC_PI_2;
    use std::sync::Arc;

    fn occt() -> Arc<dyn Kernel> {
        Arc::new(shapecraft_kernel_occt::OcctKernel::new())
    }

    /// A 29 × 7 profile on the ground with Extrude running on it, not pulled yet, seen from above at a slant.
    fn profile(kernel: Arc<dyn Kernel>) -> Workspace {
        let session = shapecraft_engine::Session::new(kernel, "Draft handle");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"corner": [0, 0], "opposite": [29, 7]})).unwrap();
        let sketch = ws.session.active_sketch.take().unwrap();
        ws.session.selection = vec![Pick::Region { sketch, region: 0 }];
        ws.tool = Tool::Extrude(ExtrudeTool::from_selection(&ws.session, None).unwrap());
        ws.view_rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        ws.camera.fit(DVec3::new(0.0, 0.0, -32.0), DVec3::new(29.0, 7.0, 32.0));
        (ws.camera.yaw, ws.camera.pitch) = (0.6, 0.5);
        ws
    }

    fn tool(ws: &mut Workspace) -> &mut ExtrudeTool {
        let Tool::Extrude(t) = &mut ws.tool else { panic!("no extrude tool") };
        t
    }

    fn pull(ws: &mut Workspace, distance: f64) {
        tool(ws).distance = distance;
        let t = tool(ws).clone();
        assert!(ws.apply_extrude(&t), "pulled to {distance}");
    }

    fn pulled(kernel: Arc<dyn Kernel>, distance: f64) -> Workspace {
        let mut ws = profile(kernel);
        pull(&mut ws, distance);
        ws
    }

    /// A box with Extrude running on its top face, not pulled yet.
    fn on_a_face() -> Workspace {
        let mut ws = pulled(occt(), 10.0);
        ws.finish_live();
        let body = &ws.session.doc.bodies[0];
        let up = |f: &u32| ws.session.kernel.face_plane(&body.shape, *f).unwrap().is_some_and(|p| p.normal.z > 0.99);
        let face = (0..ws.session.kernel.face_count(&body.shape).unwrap()).find(up).unwrap();
        ws.session.selection = vec![Pick::Face { body: body.id, face }];
        ws.tool = Tool::Extrude(ExtrudeTool::from_selection(&ws.session, None).unwrap());
        ws
    }

    fn at(ws: &Workspace, degrees: f64) -> Pos2 {
        ws.to_screen(ws.draft_ring().unwrap().at(degrees)).unwrap()
    }

    fn swing(ws: &mut Workspace, from: f64, to: f64) {
        let (a, b) = (at(ws, from), at(ws, to));
        assert!(ws.draft_drags(true, false, Some(a)), "the handle is taken at {from}°");
        ws.draft_drags(false, false, Some(b));
        ws.draft_drags(false, true, Some(b));
    }

    fn volume(ws: &Workspace) -> f64 {
        ws.session.kernel.mass_props(&ws.session.doc.bodies[0].shape).unwrap().volume
    }

    fn size(ws: &Workspace) -> (DVec3, DVec3) {
        let b = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap();
        (b.min, b.max)
    }

    #[test]
    fn the_handle_shows_once_a_profile_is_pulled() {
        let mut ws = profile(occt());
        assert!(ws.draft_ring().is_none(), "not before the pull");
        for d in [12.0, -12.0] {
            tool(&mut ws).distance = d;
            let (origin, normal) = (tool(&mut ws).origin, tool(&mut ws).normal);
            let ring = ws.draft_ring().unwrap();
            assert!(ring.center.distance(origin + normal * d) < 1e-9);
            assert!((ring.at(0.0) - ring.center).dot(normal) * d > 0.0, "ahead of the arrow at {d} mm");
        }
        ws.camera.pitch = FRAC_PI_2;
        assert!(ws.draft_ring().is_none(), "looking straight down the extrude");

        let mut ws = on_a_face();
        tool(&mut ws).distance = 12.0;
        assert!(ws.draft_ring().is_none(), "none on a fresh pull of a body's face");
        tool(&mut ws).draft = 5.0;
        assert!(ws.draft_ring().is_some(), "but with a draft from the card");
    }

    #[test]
    fn a_swing_sets_whole_degrees_and_letting_go_applies_them() {
        let mut ws = profile(occt());
        let depth = ws.session.undo_depth();
        pull(&mut ws, 12.0);
        swing(&mut ws, 0.0, -23.0);
        let t = tool(&mut ws);
        assert_eq!((t.draft, t.draft_active, t.drafting), (-23.0, true, None));
        assert!(ws.is_live());
        let (min, max) = size(&ws);
        let wide = 29.0 + 2.0 * 12.0 * 23f64.to_radians().tan();
        assert!((max.x - min.x - wide).abs() < 1e-3, "{} wide, not {wide}", max.x - min.x);

        swing(&mut ws, -23.0, 7.0);
        assert_eq!(tool(&mut ws).draft, 7.0);
        assert!(volume(&ws) < 29.0 * 7.0 * 12.0 - 1.0, "leans in: {}", volume(&ws));
        assert_eq!(ws.session.undo_depth(), depth + 1, "still one step");
    }

    #[test]
    fn symmetric_leans_both_ends_from_one_handle() {
        let mut one = pulled(occt(), 8.0);
        swing(&mut one, 0.0, -15.0);
        for d in [8.0, -8.0] {
            let mut ws = profile(occt());
            tool(&mut ws).symmetric = true;
            pull(&mut ws, d);
            let (origin, normal) = (tool(&mut ws).origin, tool(&mut ws).normal);
            assert!(ws.draft_ring().unwrap().center.distance(origin + normal * d) < 1e-9, "at the pulled end");
            swing(&mut ws, 0.0, -15.0);
            let (min, max) = size(&ws);
            let wide = 29.0 + 2.0 * 8.0 * 15f64.to_radians().tan();
            assert!((min.z + 8.0).abs() < 1e-3 && (max.z - 8.0).abs() < 1e-3, "{min} {max}");
            assert!((max.x - min.x - wide).abs() < 1e-3, "{} wide, not {wide}", max.x - min.x);
            assert!((volume(&ws) - 2.0 * volume(&one)).abs() < 1e-3, "both ends alike: {} {}", volume(&ws), volume(&one));
        }
    }

    #[test]
    fn positive_is_clockwise_on_screen() {
        for d in [12.0, -12.0] {
            let ws = pulled(occt(), d);
            let c = ws.to_screen(ws.draft_ring().unwrap().center).unwrap();
            let (a, b) = (at(&ws, 0.0) - c, at(&ws, 20.0) - c);
            assert!(a.x * b.y - a.y * b.x > 0.0, "at {d} mm");
        }
    }

    #[test]
    fn an_angle_that_cant_be_built_goes_back() {
        // (The Rust kernel refuses a draft that closes the profile.)
        let mut ws = pulled(shapecraft_kernels::make("rust").unwrap(), 32.0);
        let before = volume(&ws);
        swing(&mut ws, 0.0, 12.0);
        assert_eq!((tool(&mut ws).draft, tool(&mut ws).drafting), (0.0, None));
        assert!((volume(&ws) - before).abs() < 1e-6);
    }

    #[test]
    fn the_nearer_handle_takes_the_press() {
        let mut ws = pulled(occt(), 12.0);
        (ws.camera.pitch, ws.camera.always_ortho) = (FRAC_PI_2 - 0.08, true);
        let ring = ws.draft_ring().unwrap();
        let arrow = ws.to_screen(ring.center).unwrap();
        assert!((at(&ws, 0.0) - arrow).length() < 16.0, "the two are on top of each other");
        assert!(!ws.draft_drags(true, false, Some(arrow)) && tool(&mut ws).drafting.is_none(), "the arrow keeps its press");
        assert!(ws.draft_drags(true, false, Some(at(&ws, 0.0))), "and the draft handle its own");
    }

    #[test]
    fn a_face_keeps_its_handle_through_zero() {
        let mut ws = on_a_face();
        tool(&mut ws).draft = 5.0;
        pull(&mut ws, 12.0);
        let (from, to) = (at(&ws, 5.0), at(&ws, 0.0));
        ws.draft_drags(true, false, Some(from));
        ws.draft_drags(false, false, Some(to));
        assert_eq!(tool(&mut ws).draft, 0.0);
        assert!(ws.draft_ring().is_some(), "still in hand at 0°");
        let a_hair_past = at(&ws, -0.3);
        ws.draft_drags(false, false, Some(a_hair_past));
        assert_eq!(tool(&mut ws).draft.to_string(), "0", "not -0°");
    }

    fn type_in(ws: &mut Workspace, text: &str) {
        ws.numeric = Some(text.into());
        ws.commit_tool();
    }

    #[test]
    fn a_typed_number_goes_to_the_working_handle() {
        let mut ws = pulled(occt(), 12.0);
        ws.session.doc.units = shapecraft_doc::Units::Inch;
        tool(&mut ws).draft_active = true;
        assert_eq!(ws.typed_kind(), shapecraft_doc::expr::VarKind::Angle);
        // (The last one closes the part to a ridge; degrees stay degrees in an inch project.)
        for (text, draft) in [("10", 10.0), ("-90", -DRAFT_MAX), ("0", 0.0), ("-0", 0.0), ("15", 15.0)] {
            type_in(&mut ws, text);
            let t = tool(&mut ws);
            assert_eq!((t.draft, t.distance, t.draft_active), (draft, 12.0, true), "typed {text}");
        }
        ws.session.doc.units = shapecraft_doc::Units::Millimeter;
        tool(&mut ws).draft_active = false;
        assert_eq!(ws.typed_kind(), shapecraft_doc::expr::VarKind::Length);
        type_in(&mut ws, "20");
        assert_eq!((tool(&mut ws).distance, tool(&mut ws).draft), (20.0, 15.0));
    }

    #[test]
    fn a_typed_angle_isnt_a_depth() {
        use crate::workspace::badges::Badge;
        let mut ws = on_a_face();
        tool(&mut ws).draft = 5.0;
        pull(&mut ws, 5.0);
        tool(&mut ws).draft_active = true;
        ws.numeric = Some("-5".into());
        assert_eq!(ws.badge_current(Badge::Result), Some(1), "still joins: -5 is the angle");
        assert_eq!(ws.numeric_len(), None);
        tool(&mut ws).draft_active = false;
        assert_eq!(ws.badge_current(Badge::Result), Some(3), "a typed depth of -5 cuts");
    }

    #[test]
    fn a_click_on_a_handle_makes_it_the_working_one() {
        let mut ws = pulled(occt(), 12.0);
        tool(&mut ws).draft = -8.0;
        let handle = at(&ws, -8.0);
        let arrow = ws.to_screen(ws.draft_ring().unwrap().center).unwrap();
        ws.numeric = Some("3".into());
        assert_eq!(ws.take_extrude_handle(handle).as_deref(), Some("-8"));
        assert!(tool(&mut ws).draft_active);
        assert_eq!(ws.numeric, None, "what was typed for the distance doesn't become the angle");
        assert_eq!(ws.take_extrude_handle(Pos2::new(2.0, 2.0)), None);
        assert!(tool(&mut ws).draft_active, "a click on neither changes nothing");
        assert_eq!(ws.take_extrude_handle(arrow).as_deref(), Some("12"));
        assert!(!tool(&mut ws).draft_active);
        ws.numeric = Some("3".into());
        ws.take_extrude_handle(arrow);
        assert_eq!(ws.numeric.as_deref(), Some("3"), "the same handle again keeps what's typed");
    }

    #[test]
    fn the_ring_keeps_its_size_at_any_zoom() {
        let mut ws = pulled(occt(), 32.0);
        for ortho in [false, true] {
            ws.camera.always_ortho = ortho;
            for distance in [80.0, 150.0, 400.0] {
                ws.camera.distance = distance;
                let ring = ws.draft_ring().unwrap();
                let out = at(&ws, 90.0) - ws.to_screen(ring.center).unwrap();
                assert!((f64::from(out.length()) - DRAFT_RING).abs() < 1.0, "{} points from {distance} mm away", out.length());
            }
        }
    }

    #[test]
    fn no_draft_handle_while_to_object_waits_for_its_face() {
        let mut ws = pulled(occt(), 12.0);
        let handle = at(&ws, 0.0);
        assert!(ws.draft_hit(handle));
        tool(&mut ws).picking = Some("to");
        assert!(!ws.draft_hit(handle), "the click is the pick's");
    }

    #[test]
    fn typed_numbers_are_the_distance_while_the_draft_handle_is_out_of_sight() {
        let mut ws = pulled(occt(), 12.0);
        swing(&mut ws, 0.0, -10.0);
        ws.camera.pitch = FRAC_PI_2;
        assert!(ws.draft_ring().is_none());
        type_in(&mut ws, "20");
        assert_eq!((tool(&mut ws).distance, tool(&mut ws).draft), (20.0, -10.0));
    }

    #[test]
    fn a_lessons_height_button_sets_the_height_after_a_swing() {
        let mut ws = pulled(occt(), 12.0);
        swing(&mut ws, 0.0, -10.0);
        ws.tutorial_value("30");
        assert_eq!((tool(&mut ws).distance, tool(&mut ws).draft), (30.0, -10.0));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod drag_tests {
    use std::sync::Arc;

    use egui::{Event, Pos2, pos2, vec2};
    use glam::DVec3;
    use serde_json::json;
    use shapecraft_doc::Pick;

    use super::{RevolveTool, SECTION_TURN};
    use crate::workspace::tools::{AxisPick, Tool};
    use crate::workspace::{Section, ToolKind, Workspace};

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>) {
        let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// Presses at the first point, goes through the others and lets go at the last. Whether a selection box was up
    /// before letting go.
    fn drag(ctx: &egui::Context, ws: &mut Workspace, path: &[Pos2]) -> bool {
        let (first, last) = (path[0], path[path.len() - 1]);
        frame(ctx, ws, vec![Event::PointerMoved(first)]);
        frame(ctx, ws, vec![button(first, true)]);
        for leg in path.windows(2) {
            for k in 1..=8 {
                frame(ctx, ws, vec![Event::PointerMoved(leg[0] + (leg[1] - leg[0]) * (k as f32 / 8.0))]);
            }
        }
        let boxed = ws.area.is_some();
        frame(ctx, ws, vec![button(last, false)]);
        frame(ctx, ws, Vec::new());
        boxed
    }

    /// Which way the camera looks, and at what.
    fn view(ws: &Workspace) -> (f64, f64, DVec3) {
        (ws.camera.yaw, ws.camera.pitch, ws.camera.target)
    }

    /// A workspace with these commands run and the open sketch left, seen from above at an angle.
    fn ready(setup: &[(&str, serde_json::Value)]) -> (Workspace, egui::Context) {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Handles");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for (id, params) in setup {
            ws.session.execute(id, params).unwrap();
        }
        ws.session.active_sketch = None;
        ws.session.selection.clear();
        let ctx = egui::Context::default();
        settle(&ctx, &mut ws);
        (ws.camera.target, ws.camera.distance) = (DVec3::new(0.0, 0.0, 5.0), 90.0);
        (ws.camera.yaw, ws.camera.pitch) = (30f64.to_radians(), 50f64.to_radians());
        (ws, ctx)
    }

    fn settle(ctx: &egui::Context, ws: &mut Workspace) {
        for _ in 0..3 {
            frame(ctx, ws, Vec::new());
        }
        ws.anim = None;
    }

    /// Revolve on a 20 x 10 rectangle standing on X, around Z.
    fn revolving() -> (Workspace, egui::Context) {
        let (mut ws, ctx) =
            ready(&[("sketch", json!({ "plane": "xz" })), ("rectangle", json!({ "corner": [0, 0], "opposite": [20, 10] }))]);
        ws.session.selection = vec![Pick::Region { sketch: ws.session.doc.sketches[0].id, region: 0 }];
        ws.start_tool(ToolKind::Revolve);
        let Tool::Revolve(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.axis = Some(AxisPick::World(2));
        settle(&ctx, &mut ws);
        (ws, ctx)
    }

    fn revolve(ws: &Workspace) -> &RevolveTool {
        let Tool::Revolve(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        t
    }

    /// A block 20 on a side.
    fn block() -> (Workspace, egui::Context) {
        ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [-10, -10], "opposite": [10, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 20 })),
        ])
    }

    #[test]
    fn pulling_revolves_height_leaves_the_camera() {
        let (mut ws, ctx) = revolving();
        let before = view(&ws);
        let (at, dir, _) = ws.revolve_height_handle().unwrap();
        drag(&ctx, &mut ws, &[at, at + dir * 60.0]);
        assert!(revolve(&ws).height > 0.0 && revolve(&ws).lifting.is_none(), "{:?}", revolve(&ws));
        assert_eq!(view(&ws), before);
    }

    #[test]
    fn fillet_value_stays_clear_of_its_handle() {
        let (mut ws, ctx) = block();
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Edge { body, edge: 0 }];
        ws.start_tool(ToolKind::Fillet);
        let (base, dir, ..) = ws.arrow_handle().unwrap();
        let (anchor, _, points_per_mm) = ws.handle_frame(base, dir).unwrap();
        for span in [0.0_f32, 40.0, 59.0, 61.0, 85.0] {
            let mut radius = f64::from(span) / points_per_mm;
            if span > 0.0 {
                for _ in 0..5 {
                    let projected = ws.to_screen(base + dir * radius).unwrap().distance(anchor);
                    radius *= f64::from(span / projected);
                }
            }
            let Tool::Fillet(t) = &mut ws.tool else { panic!("expected Fillet") };
            t.radius = radius;
            settle(&ctx, &mut ws);
            let (glyph, axis) = ws.fillet_handle_frame().unwrap();
            assert!((glyph.distance(anchor) - span).abs() < 0.5);
            let (pill, text) = super::super::paint::value_pills(&ctx).into_iter().next().unwrap();
            let painter = ctx.layer_painter(egui::LayerId::background());
            let half = super::super::paint::axis_pill_half_width(&painter, &text);
            let clearance = (pill.center() - glyph).dot(axis) - half;
            // The value's gap past the arrow's reach, plus the pill's outer margin.
            let expected = super::FILLET_ARROW_REACH + 4.0 + 1.8;
            assert!((clearance - expected).abs() < 0.5, "{text}: the value should clear the arrow at {span} points, got {clearance}");
            assert!(!ws.single_arrow_hit(pill.center()));
        }
    }

    #[test]
    fn chamfer_value_uses_the_face_measurement_and_leaves_the_handle_clear() {
        let (mut ws, ctx) = block();
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Edge { body, edge: 0 }];
        ws.start_tool(ToolKind::Chamfer);
        for (distance, inline) in [(0.5, false), (8.0, true)] {
            let Tool::Fillet(t) = &mut ws.tool else { panic!("expected Chamfer") };
            assert!(t.chamfer);
            t.radius = distance;
            settle(&ctx, &mut ws);
            let Tool::Fillet(t) = &ws.tool else { panic!("expected Chamfer") };
            let [edge, boundary] = ws.chamfer_dimension(t).unwrap();
            assert_eq!(Some(edge), ws.to_screen(t.anchor));
            let (_, sides) = t.sides.unwrap();
            assert!(sides.iter().any(|side| ws.to_screen(t.anchor + side * distance) == Some(boundary)));
            let (pill, text) = super::super::paint::value_pills(&ctx).into_iter().next().unwrap();
            let axis = (boundary - edge).normalized();
            let offset = pill.center() - edge;
            assert_eq!(offset.dot(axis.rot90()).abs() < 0.5, inline, "{text}: the label should follow the available span");
            if inline {
                assert!(offset.dot(axis) > 10.0 && (boundary - pill.center()).dot(axis) > 10.0);
            }
            assert!(!ws.single_arrow_hit(pill.center()));
        }
    }

    #[test]
    fn a_fillet_handle_can_be_grabbed_again() {
        let (mut ws, ctx) = block();
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Edge { body, edge: 0 }];
        ws.start_tool(ToolKind::Fillet);
        settle(&ctx, &mut ws);
        let before = view(&ws);
        let mut radius = 0.0;
        for pull in [45.0, 24.0] {
            let (glyph, axis) = ws.fillet_handle_frame().unwrap();
            assert!(!drag(&ctx, &mut ws, &[glyph, glyph + axis * pull]), "no selection box");
            let Tool::Fillet(t) = &ws.tool else { panic!("expected Fillet") };
            assert!(t.radius > radius && t.dragging.is_none());
            assert_eq!(t.curvature, 0.0);
            radius = t.radius;
        }
        assert_eq!(view(&ws), before);
    }

    #[test]
    fn returning_a_live_fillet_or_chamfer_to_zero_restores_the_edge() {
        for kind in [ToolKind::Fillet, ToolKind::Chamfer] {
            let (mut ws, ctx) = block();
            let body = ws.session.doc.bodies[0].id;
            let faces = ws.session.doc.bodies[0].mesh.triangle_faces.len();
            let chamfer = matches!(kind, ToolKind::Chamfer);
            let sign = if chamfer { -1.0 } else { 1.0 };
            ws.session.selection = vec![Pick::Edge { body, edge: 0 }];
            ws.start_tool(kind);
            settle(&ctx, &mut ws);
            let (glyph, axis) = ws.fillet_handle_frame().unwrap();
            drag(&ctx, &mut ws, &[glyph, glyph + axis * sign * 45.0]);
            assert!(ws.is_live());
            assert_ne!(ws.session.doc.body(body).unwrap().mesh.triangle_faces.len(), faces);

            let (glyph, axis) = ws.fillet_handle_frame().unwrap();
            let past_zero = glyph - axis * sign * 65.0;
            frame(&ctx, &mut ws, vec![Event::PointerMoved(glyph)]);
            frame(&ctx, &mut ws, vec![button(glyph, true)]);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(past_zero)]);
            frame(&ctx, &mut ws, Vec::new());
            assert!(matches!(&ws.tool, Tool::Fillet(t) if t.radius == 0.0 && t.chamfer == chamfer && t.dragging.is_some()));
            assert_eq!(ws.shown_doc().body(body).unwrap().mesh.triangle_faces.len(), faces);
            let (_, text) = super::super::paint::value_pills(&ctx).into_iter().next().unwrap();
            assert_eq!(text, "0 mm");

            frame(&ctx, &mut ws, vec![button(past_zero, false)]);
            settle(&ctx, &mut ws);
            assert!(matches!(&ws.tool, Tool::Fillet(t) if t.radius == 0.0 && t.chamfer == chamfer && t.dragging.is_none()));
            assert!(!ws.is_live());
            assert_eq!(ws.session.doc.body(body).unwrap().mesh.triangle_faces.len(), faces);
            assert_eq!(ws.session.selection, vec![Pick::Edge { body, edge: 0 }]);

            let (glyph, axis) = ws.fillet_handle_frame().unwrap();
            drag(&ctx, &mut ws, &[glyph, glyph + axis * sign * 36.0]);
            assert!(matches!(&ws.tool, Tool::Fillet(t) if t.radius > 0.0 && t.chamfer == chamfer));
        }
    }

    #[test]
    fn two_distance_chamfer_handles_drag_independently_beyond_their_measurements() {
        let (mut ws, ctx) = block();
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Edge { body, edge: 0 }];
        ws.start_tool(ToolKind::Chamfer);
        let Tool::Fillet(t) = &mut ws.tool else { panic!("expected Chamfer") };
        t.radius = 2.0;
        t.two = t.two_distance(3.0);
        settle(&ctx, &mut ws);

        let (base, dir, ..) = ws.arrow_handle().unwrap();
        let (end, axis, _) = ws.handle_frame(base, dir).unwrap();
        let first = Workspace::chamfer_side_handle_center(end, axis);
        assert!((first - end).dot(axis) > super::FILLET_ARROW_HALF);
        assert!(!ws.single_arrow_hit(end));
        assert!(!drag(&ctx, &mut ws, &[first, first + axis * 25.0]));
        let Tool::Fillet(t) = &ws.tool else { panic!("expected Chamfer") };
        assert!(t.radius > 2.0);
        assert_eq!(t.two.as_ref().unwrap().d2, 3.0);
        let first_distance = t.radius;

        let (end, axis, _) = ws.chamfer2_handle().unwrap();
        let second = Workspace::chamfer_side_handle_center(end, axis);
        assert!((second - end).dot(axis) > super::FILLET_ARROW_HALF);
        assert!(!drag(&ctx, &mut ws, &[second, second + axis * 25.0]));
        let Tool::Fillet(t) = &ws.tool else { panic!("expected Chamfer") };
        assert_eq!(t.radius, first_distance);
        assert!(t.two.as_ref().unwrap().d2 > 3.0);
    }

    #[test]
    fn dragging_the_fillet_slider_leaves_the_camera() {
        let (mut ws, ctx) = block();
        let body = ws.session.doc.bodies[0].id;
        // Any edge whose slider has room on screen.
        let (edge, arrow, knob) = (0..12)
            .find_map(|edge| {
                ws.tool = Tool::Idle;
                ws.session.selection = vec![Pick::Edge { body, edge }];
                ws.start_tool(ToolKind::Fillet);
                let Tool::Fillet(t) = &mut ws.tool else { return None };
                t.radius = 6.0;
                t.curvature = -0.9;
                ws.fillet_slider()
            })
            .unwrap();
        let before = view(&ws);
        assert!(!ws.single_arrow_hit(knob));
        assert!(!drag(&ctx, &mut ws, &[knob, knob + (edge - arrow).normalized() * 20.0]), "no selection box");
        let Tool::Fillet(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.curvature > -0.9, "the slider moved");
        assert_eq!(view(&ws), before);
    }

    #[test]
    fn tilting_a_section_leaves_the_camera() {
        let (mut ws, ctx) = block();
        let sec = Section::new(DVec3::ZERO, DVec3::X);
        ws.section = Some(sec);
        settle(&ctx, &mut ws);
        let (_, dir, px_per_mm) = ws.handle_frame(sec.origin(), sec.normal).unwrap();
        let at = ws.to_screen(sec.origin() + sec.axes().0 * SECTION_TURN / px_per_mm).unwrap();
        let before = view(&ws);
        assert!(!drag(&ctx, &mut ws, &[at, at + dir * 30.0]), "no selection box");
        assert!(ws.section.is_some_and(|s| s.normal != DVec3::X && s.turning.is_none()), "it tilted: {:?}", ws.section.map(|s| s.normal));
        assert_eq!(view(&ws), before);
    }

    #[test]
    fn a_drag_beside_revolves_handle_still_orbits() {
        let (mut ws, ctx) = revolving();
        let before = view(&ws);
        drag(&ctx, &mut ws, &[pos2(1000.0, 750.0), pos2(1080.0, 750.0)]);
        assert!(view(&ws).0 != before.0, "the view turned");
        assert_eq!(revolve(&ws).angle, 360.0);
    }

    /// Where the middle of `revolving`'s rectangle is on screen, turned this far around Z.
    fn at(ws: &Workspace, deg: f64) -> Pos2 {
        let a = deg.to_radians();
        ws.to_screen(DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 5.0)).unwrap()
    }

    /// Drags the handle around the circle, from one angle to another.
    fn turn(ctx: &egui::Context, ws: &mut Workspace, from: f64, to: f64) {
        let legs = ((to - from).abs() / 15.0).ceil();
        let path: Vec<Pos2> = (0..=legs as i32).map(|k| at(ws, from + (to - from) * f64::from(k) / legs)).collect();
        let before = view(ws);
        drag(ctx, ws, &path);
        assert_eq!(view(ws), before, "the camera stays");
        assert!(revolve(ws).dragging.is_none(), "let go");
    }

    fn set_angle(ws: &mut Workspace, angle: f64, height: f64) {
        let Tool::Revolve(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.angle, t.height) = (angle, height);
    }

    /// A full turn starts again from nothing, whichever way it's pulled.
    #[test]
    fn revolves_handle_follows_the_pointer() {
        for to in [40.0, -65.0] {
            let (mut ws, ctx) = revolving();
            turn(&ctx, &mut ws, 0.0, to);
            assert_eq!(revolve(&ws).angle, to);
        }
    }

    #[test]
    fn a_revolve_pull_counts_past_half_a_turn() {
        let (mut ws, ctx) = revolving();
        turn(&ctx, &mut ws, 0.0, -245.0);
        assert_eq!(revolve(&ws).angle, -245.0);
        turn(&ctx, &mut ws, -245.0, -200.0);
        assert_eq!(revolve(&ws).angle, -200.0, "the next pull goes on from there");
    }

    #[test]
    fn a_revolve_pull_steps_by_five_degrees() {
        let (mut ws, ctx) = revolving();
        turn(&ctx, &mut ws, 0.0, 42.0);
        assert_eq!(revolve(&ws).angle, 40.0);
    }

    /// Pulled on past a full turn it starts over, the same way round; one that rises winds on.
    #[test]
    fn a_revolve_pull_starts_over_after_a_full_turn_unless_it_rises() {
        for (to, angle) in [(355.0, 355.0), (360.0, 360.0), (365.0, 5.0), (400.0, 40.0), (-360.0, -360.0), (-400.0, -40.0), (760.0, 40.0)] {
            let (mut ws, ctx) = revolving();
            turn(&ctx, &mut ws, 0.0, to);
            assert_eq!(revolve(&ws).angle, angle, "pulled to {to}");
        }
        let (mut ws, ctx) = revolving();
        set_angle(&mut ws, 300.0, 30.0);
        turn(&ctx, &mut ws, 300.0, 400.0);
        assert_eq!(revolve(&ws).angle, 400.0);
    }

    #[test]
    fn revolves_old_handle_spot_is_free_once_it_moved() {
        let (mut ws, _) = revolving();
        set_angle(&mut ws, 90.0, 0.0);
        assert!(ws.single_arrow_hit(at(&ws, 90.0)));
        assert!(!ws.single_arrow_hit(at(&ws, 0.0)));
    }

    #[test]
    fn a_click_on_revolves_handle_keeps_the_angle() {
        let (mut ws, ctx) = revolving();
        let p = at(&ws, 0.0);
        for e in [Event::PointerMoved(p), button(p, true), button(p, false)] {
            frame(&ctx, &mut ws, vec![e]);
        }
        assert_eq!(revolve(&ws).angle, 360.0);
    }

    /// Pulled back to where it began there is no solid to show or to make.
    #[test]
    fn nothing_is_made_at_zero_degrees() {
        for out in [30.0, -30.0] {
            let (mut ws, ctx) = revolving();
            turn(&ctx, &mut ws, 0.0, out);
            assert!(ws.has_live_preview());
            assert_eq!(ws.seen_bottom, ["Cancel", "Done"]);
            turn(&ctx, &mut ws, out, 0.0);
            assert_eq!(revolve(&ws).angle.to_string(), "0", "not -0 in the pill");
            assert!(!ws.has_live_preview() && !ws.preview_failed());
            assert_eq!(ws.seen_bottom, ["Cancel"]);
            ws.numeric = Some("90".into());
            frame(&ctx, &mut ws, Vec::new());
            assert_eq!(ws.seen_bottom, ["Cancel", "Done"], "a typed angle can be finished");
            ws.numeric = None;
            ws.commit_tool();
            assert!(ws.session.doc.bodies.is_empty());
            assert_eq!(revolve(&ws).angle, 0.0, "still running");
        }
    }

    /// Square onto the sketch the circle is a line and the handle moves straight at the viewer.
    #[test]
    fn revolve_turns_when_its_circle_is_seen_edge_on() {
        let (mut ws, ctx) = revolving();
        (ws.camera.yaw, ws.camera.pitch, ws.camera.ortho) = (0.0, 0.0, 1.0);
        let p = at(&ws, 0.0);
        assert!(ws.single_arrow_hit(p));
        let before = view(&ws);
        drag(&ctx, &mut ws, &[p, p - vec2(0.0, 120.0)]);
        assert!(revolve(&ws).angle != 360.0, "it turned");
        assert_eq!(view(&ws), before);
    }

    /// What a pull shows is what Done makes: counter-clockwise around Z for a positive angle.
    #[test]
    fn a_pulled_revolve_makes_what_it_shows() {
        let (mut ws, ctx) = revolving();
        turn(&ctx, &mut ws, 0.0, 90.0);
        ws.commit_tool();
        let body = &ws.session.doc.bodies[0];
        let v = ws.session.kernel.mass_props(&body.shape).unwrap().volume;
        assert!((v - std::f64::consts::PI * 400.0 * 10.0 / 4.0).abs() < 1.0, "{v}");
        let b = shapecraft_engine::cmd::body_box(&ws.session, body).unwrap();
        assert!(b.max.y > 19.0 && b.min.y > -1.0, "{b:?}");
    }

    /// Everything a frame draws, groups taken apart.
    fn shapes(ctx: &egui::Context, ws: &mut Workspace) -> Vec<egui::Shape> {
        fn flat(s: egui::Shape, out: &mut Vec<egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => v.into_iter().for_each(|s| flat(s, out)),
                s => out.push(s),
            }
        }
        let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        let mut all = Vec::new();
        out.shapes.into_iter().for_each(|s| flat(s.shape, &mut all));
        all
    }

    /// Whether something filled with this colour is drawn right around a point.
    fn filled_at(shapes: &[egui::Shape], at: Pos2, fill: egui::Color32) -> bool {
        shapes.iter().any(|s| matches!(s, egui::Shape::Path(p) if p.fill == fill && p.visual_bounding_rect().expand(1.0).contains(at)))
    }

    /// The handle and the angle's pill go round with the profile; a white tip stays where it began.
    #[test]
    fn revolves_handle_is_drawn_where_it_was_pulled_to() {
        let (mut ws, ctx) = revolving();
        set_angle(&mut ws, -65.0, 0.0);
        let drawn = shapes(&ctx, &mut ws);
        let (handle, start) = (at(&ws, -65.0), at(&ws, 0.0));
        let blue = crate::theme::Tokens::sketch_blue();
        assert!(filled_at(&drawn, handle, blue), "the handle is at -65");
        assert!(!filled_at(&drawn, start, blue), "and no longer at the start");
        assert!(filled_at(&drawn, start, egui::Color32::WHITE), "a white tip marks the start");
        let pill = drawn
            .iter()
            .find_map(|s| match s {
                egui::Shape::Text(t) if t.galley.text() == "-65°" => Some(t.visual_bounding_rect().center()),
                _ => None,
            })
            .unwrap();
        assert!(pill.distance(handle) < 70.0, "the pill {pill} is by the handle {handle}");
    }

    #[test]
    fn revolves_handles_are_red_at_zero_degrees() {
        let (mut ws, ctx) = revolving();
        let red = crate::theme::Tokens::danger();
        let (angle, height) = (at(&ws, 0.0), ws.revolve_height_handle().unwrap().0);
        let drawn = shapes(&ctx, &mut ws);
        assert!(!filled_at(&drawn, angle, red) && !filled_at(&drawn, height, red));
        set_angle(&mut ws, 0.0, 0.0);
        let drawn = shapes(&ctx, &mut ws);
        assert!(filled_at(&drawn, angle, red) && filled_at(&drawn, height, red));
    }

    /// A press held long enough counts as a drag; until the pointer has moved a step the angle stays as it was.
    #[test]
    fn holding_revolves_handle_still_keeps_the_angle() {
        for angle in [360.0, -360.0, 47.0] {
            let (mut ws, ctx) = revolving();
            set_angle(&mut ws, angle, 0.0);
            let p = at(&ws, angle);
            let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0));
            for (time, events) in [
                (10.0, vec![Event::PointerMoved(p)]),
                (10.1, vec![button(p, true)]),
                (11.0, Vec::new()),
                (12.0, Vec::new()),
                (12.1, vec![button(p, false)]),
            ] {
                let input = egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
                out.textures_delta.clear();
            }
            assert_eq!(revolve(&ws).angle, angle);
        }
    }

    /// Overshooting a full turn and coming back gives the full turn again.
    #[test]
    fn a_revolve_pull_comes_back_over_a_full_turn() {
        for (out, back, angle) in [(365.0, 360.0, 360.0), (400.0, 300.0, 300.0), (-365.0, -355.0, -355.0), (725.0, 720.0, 360.0)] {
            let (mut ws, ctx) = revolving();
            let way = |from: f64, to: f64| {
                let legs = ((to - from).abs() / 15.0).ceil();
                (0..=legs as i32).map(move |k| from + (to - from) * f64::from(k) / legs)
            };
            let path: Vec<Pos2> = way(0.0, out).chain(way(out, back)).map(|a| at(&ws, a)).collect();
            drag(&ctx, &mut ws, &path);
            assert_eq!(revolve(&ws).angle, angle, "out to {out}, back to {back}");
        }
    }

    /// Edge-on a quarter turn puts the handle right on the height arrow: the handle is on top and is the one pulled.
    #[test]
    fn revolves_handle_is_taken_before_the_height_arrow_under_it() {
        let (mut ws, ctx) = revolving();
        set_angle(&mut ws, 90.0, 0.0);
        (ws.camera.yaw, ws.camera.pitch, ws.camera.ortho) = (0.0, 0.0, 1.0);
        let p = at(&ws, 90.0);
        assert!(ws.revolve_height_handle().unwrap().0.distance(p) < 1.0, "they meet");
        let drawn = shapes(&ctx, &mut ws);
        let last = |fill| (0..drawn.len()).rev().find(|i| filled_at(&drawn[*i..=*i], p, fill));
        assert!(last(crate::theme::Tokens::sketch_blue()) > last(egui::Color32::WHITE), "the angle's is on top");
        drag(&ctx, &mut ws, &[p, p + vec2(60.0, -60.0)]);
        assert_eq!(revolve(&ws).height, 0.0);
        assert!(revolve(&ws).angle != 90.0, "it turned");
    }

    /// Rotate Around Axis on a block whose middle goes round `at`'s circle, turned this far around Z.
    fn rotating(angle: f64) -> (Workspace, egui::Context) {
        let (mut ws, ctx) = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, -5], "opposite": [15, 5] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
        ]);
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        ws.start_tool(ToolKind::RotateAxis);
        let Tool::RotateAxis(mut t) = std::mem::replace(&mut ws.tool, Tool::Idle) else { panic!("not turning") };
        t.set_world_axis(&ws.session, 2);
        t.angle = angle;
        ws.tool = Tool::RotateAxis(t);
        settle(&ctx, &mut ws);
        (ws, ctx)
    }

    /// The path is shown all the way round however far it turned, and not before it turns.
    #[test]
    fn rotate_around_axis_shows_the_whole_circle() {
        for (angle, whole) in [(5.0, true), (-90.0, true), (180.0, true), (0.0, false)] {
            let (mut ws, ctx) = rotating(angle);
            let drawn = shapes(&ctx, &mut ws);
            // 0° is left out: the radius ends there.
            for deg in (1..24).map(|k| f64::from(k) * 15.0) {
                let (from, to) = (at(&ws, deg), at(&ws, deg + 1.25));
                let dash = drawn.iter().any(
                    |s| matches!(s, egui::Shape::LineSegment { points: [a, b], .. } if a.distance(from) < 0.1 && b.distance(to) < 0.1),
                );
                assert_eq!(dash, whole, "turned {angle}, at {deg}");
            }
        }
    }

    /// Lying in the plane of the turn, pointing along the path, whichever way it's looked at and whatever it turns around.
    #[test]
    fn the_turning_arrow_lies_flat_on_the_path() {
        let (mut ws, _) = rotating(0.0);
        for (pitch, ortho) in [(50.0f64, 0.0), (-40.0, 0.0), (50.0, 1.0)] {
            (ws.camera.pitch, ws.camera.ortho) = (pitch.to_radians(), ortho);
            for axis in [DVec3::Z, DVec3::new(0.3, -0.2, 1.0).normalize()] {
                for deg in [0.0f64, 70.0, -130.0] {
                    let arm = glam::DQuat::from_axis_angle(axis, deg.to_radians()) * axis.any_orthonormal_vector() * 10.0;
                    let (at, along) = (DVec3::Z * 5.0 + arm, axis.cross(arm).normalize());
                    let pts = ws.turning_arrow(at, along, axis).unwrap();
                    let flat = pts.map(|p| ws.on_plane(p, at, axis).unwrap() - at);
                    let (reach, out) = (flat[0].length(), axis.cross(along));
                    let near = |d: DVec3, x: f64, y: f64| (d - (along * x + out * y) * reach).length() < reach * 0.01;
                    let case = format!("pitch {pitch}, ortho {ortho}, axis {axis}, {deg}°");
                    assert!(near(flat[0], 1.0, 0.0) && near(flat[5], -1.0, 0.0), "tips on the path: {case}");
                    assert!(near(flat[1], 0.5, 0.5) && near(flat[9], 0.5, -0.5), "wings in the plane: {case}");
                }
            }
        }
    }

    /// Square from above it's as big as ever: 28 px, at any distance.
    #[test]
    fn the_turning_arrow_keeps_its_size() {
        let (mut ws, _) = rotating(0.0);
        ws.camera.pitch = 90f64.to_radians();
        for distance in [40.0, 400.0] {
            ws.camera.distance = distance;
            let pts = ws.turning_arrow(DVec3::new(10.0, 0.0, 5.0), DVec3::Y, DVec3::Z).unwrap();
            assert!((pts[0].distance(pts[5]) - 28.0).abs() < 0.5, "{distance}: {pts:?}");
        }
    }

    /// Edge-on it would be a sliver: it faces the screen instead, upright where the path comes straight at the viewer.
    /// With no radius there is no path either.
    #[test]
    fn the_turning_arrow_faces_the_screen_edge_on() {
        let (mut ws, _) = rotating(0.0);
        let up = |pts: [Pos2; 10]| (pts[0] - pts[5] - vec2(0.0, -28.0)).length() < 0.1;
        assert!(up(ws.turning_arrow(DVec3::Z * 5.0, DVec3::ZERO, DVec3::Z).unwrap()), "no radius");
        (ws.camera.yaw, ws.camera.pitch, ws.camera.ortho) = (0.0, 0.0, 1.0);
        assert!(up(ws.turning_arrow(DVec3::new(10.0, 0.0, 5.0), DVec3::Y, DVec3::Z).unwrap()), "at the viewer");
        let pts = ws.turning_arrow(DVec3::new(0.0, 10.0, 5.0), -DVec3::X, DVec3::Z).unwrap();
        assert!((pts[1].distance(pts[9]) - 14.0).abs() < 0.1 && (pts[0].y - pts[5].y).abs() < 0.1, "along the path: {pts:?}");
    }

    /// Both tools that turn things draw it, where they turned to.
    #[test]
    fn rotate_around_axis_and_revolve_draw_the_flat_arrow() {
        let (mut rot, rot_ctx) = rotating(-65.0);
        let (mut rev, rev_ctx) = revolving();
        set_angle(&mut rev, -65.0, 0.0);
        for (ws, ctx) in [(&mut rot, &rot_ctx), (&mut rev, &rev_ctx)] {
            let a = (-65f64).to_radians();
            let want = ws.turning_arrow(DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 5.0), DVec3::new(-a.sin(), a.cos(), 0.0), DVec3::Z);
            let want = want.unwrap();
            let drawn = shapes(ctx, ws).iter().any(|s| {
                matches!(s, egui::Shape::Path(p) if p.points.len() == 10 && p.points.iter().zip(want).all(|(a, b)| a.distance(b) < 0.1))
            });
            assert!(drawn, "{:?}", ws.tool);
        }
    }

    /// A turn counts on past half a turn, as observed (to -225°), and the next pull goes on from there; a full turn is
    /// back at the start.
    #[test]
    fn a_rotate_around_axis_pull_counts_past_half_a_turn() {
        for pulls in [&[(0.0, -225.0), (-225.0, -155.0)][..], &[(0.0, 200.0), (200.0, 340.0)], &[(0.0, 360.0)], &[(0.0, -400.0)]] {
            let (mut ws, ctx) = rotating(0.0);
            for &(from, to) in pulls {
                let legs = ((to - from) as f64 / 15.0).abs().ceil();
                let path: Vec<Pos2> = (0..=legs as i32).map(|k| at(&ws, from + (to - from) * f64::from(k) / legs)).collect();
                drag(&ctx, &mut ws, &path);
                let Tool::RotateAxis(t) = &ws.tool else { panic!("{:?}", ws.tool) };
                assert_eq!(t.angle, to % 360.0, "{from} to {to}");
                assert!(t.dragging.is_none(), "let go");
            }
        }
    }

    /// Sketch curves turned around a point at their own middle leave no radius, and still turn with the pointer.
    #[test]
    fn rotate_around_axis_turns_without_a_radius() {
        let (mut ws, ctx) = rotating(0.0);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.center = t.foot().unwrap();
        let c = ws.to_screen(DVec3::Z * 5.0).unwrap();
        drag(&ctx, &mut ws, &[c + vec2(8.0, 0.0), c + vec2(80.0, 0.0), c - vec2(0.0, 80.0)]);
        let Tool::RotateAxis(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.angle > 45.0 && t.angle < 135.0, "{}", t.angle);
    }

    /// Edge-on in perspective, far from the axis too, the drawn arrow follows the path all the way round.
    #[test]
    fn a_far_turning_arrow_follows_the_path_edge_on() {
        for angle in [-120.0, -60.0, 30.0, 150.0] {
            let (mut ws, ctx) = rotating(angle);
            let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
            t.center = DVec3::new(60.0, 0.0, 5.0);
            (ws.camera.yaw, ws.camera.pitch, ws.camera.distance) = (0.0, 0.0, 290.0);
            let arrows: Vec<egui::Vec2> = shapes(&ctx, &mut ws)
                .iter()
                .filter_map(|s| if let egui::Shape::Path(p) = s { (p.points.len() == 10).then(|| p.points[0] - p.points[5]) } else { None })
                .collect();
            assert!(arrows.iter().any(|a| (a.x.abs() - 28.0).abs() < 0.5 && a.y.abs() < 0.5), "turned {angle}: {arrows:?}");
        }
    }

    /// A radius that is only rounding noise is none: the arrow stands up, it doesn't point just anywhere.
    #[test]
    fn the_turning_arrow_ignores_a_radius_of_rounding_noise() {
        let (ws, _) = rotating(0.0);
        let pts = ws.turning_arrow(DVec3::Z * 5.0, DVec3::new(3e-17, 2e-17, 0.0), DVec3::Z).unwrap();
        assert!((pts[0] - pts[5] - vec2(0.0, -28.0)).length() < 0.1, "{pts:?}");
    }
}
