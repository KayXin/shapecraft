//! Circular Pattern in the view: the turning arrows around a dot, pulling one, and the pills beside it (#96).

use egui::{Color32, Pos2, Stroke, Ui, vec2};
use glam::DVec3;
use shapecraft_doc::{ItemId, Pick};

use super::paint::{axis_pill_ex, keep_row_in, pill_half};
use super::snap::{SNAP_PX, seg_dist, to_d};
use crate::theme;
use crate::workspace::Workspace;
use crate::workspace::badges::Badge;
use crate::workspace::tools::{CircularPatternTool, Handle, PatternTool, Tool};

/// A pull goes in steps of this many degrees (any angle can be typed).
pub(super) const STEP: f64 = 5.0;
/// How far from the dot the handle stands, in pixels: where the Move gizmo's turning arrows are.
const RADIUS: f64 = 58.0;

impl Workspace {
    pub(super) fn near_dot(&self, pivot: DVec3, c: Pos2) -> bool {
        self.to_screen(pivot).is_some_and(|s| (s - c).length() < 9.0)
    }

    /// The turning arrows on screen: all three before the pull (around the sketch's normal only, for curves), then
    /// the pulled one where it got to.
    pub(super) fn circular_shapes(&self, t: &CircularPatternTool) -> Vec<(usize, Vec<Pos2>)> {
        let Some((d, _)) = t.turn else {
            let sketch = t.on_curves();
            let rings = self.gizmo_shapes(t.pivot, t.frame).into_iter();
            return rings
                .filter_map(|(h, pts)| match h {
                    Handle::Ring(a) if !sketch || a == 2 => Some((a, pts)),
                    _ => None,
                })
                .collect();
        };
        let r = self.camera.world_per_pixel(self.size().y) * RADIUS;
        let Some(arm) = t.arm_at(t.angle) else { return Vec::new() };
        // About 30 px from end to end, seen square on.
        let pts = (-3..=3).filter_map(|i| {
            let q = glam::DQuat::from_axis_angle(d, f64::from(i) * 0.085);
            self.to_screen(t.pivot + q * arm * r)
        });
        vec![(0, pts.collect())]
    }

    /// The turning arrow under the pointer.
    pub(super) fn circular_hit(&self, t: &CircularPatternTool, p: Pos2) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for (a, pts) in self.circular_shapes(t) {
            for w in pts.windows(2) {
                let (d, _) = seg_dist(to_d(p), to_d(w[0]), to_d(w[1]));
                if d < 10.0 && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, a));
                }
            }
        }
        best.map(|(_, a)| a)
    }

    /// The pointer's angle around the axis in degrees; seen nearly edge-on, its angle on screen around the dot.
    pub(super) fn angle_about(&self, p: Pos2, pivot: DVec3, (d, arm): (DVec3, DVec3)) -> Option<f64> {
        let back = self.camera.back();
        if d.dot(back).abs() > 0.15
            && let Some(q) = self.on_plane(p, pivot, d)
            && (q - pivot).dot(back).is_finite()
        {
            let v = q - pivot;
            return Some(d.dot(arm.cross(v)).atan2(arm.dot(v)).to_degrees());
        }
        let c = self.to_screen(pivot)?;
        let facing = if d.dot(back) >= 0.0 { -1.0 } else { 1.0 };
        Some(f64::from((p.y - c.y).atan2(p.x - c.x)).to_degrees() * facing)
    }

    /// A turning pull carried on to `p`, counting past half a turn. `held` and the result: the pointer's angle and how
    /// far it has been pulled, in degrees.
    pub(super) fn turned_by(&self, p: Pos2, pivot: DVec3, turn: (DVec3, DVec3), (last, pulled): (f64, f64)) -> (f64, f64) {
        let now = self.angle_about(p, pivot, turn).unwrap_or(last);
        let mut step = now - last;
        if step > 180.0 {
            step -= 360.0;
        } else if step < -180.0 {
            step += 360.0;
        }
        (now, pulled + step)
    }

    pub(super) fn circular_drags(&mut self, ui: &Ui, resp: &egui::Response) {
        let Tool::CircularPattern(t) = &self.tool else { return };
        let (pivot, frame, turn) = (t.pivot, t.frame, t.turn);
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let hit = self.circular_hit(t, p);
            if turn.is_none() && self.near_dot(pivot, p) {
                self.take_pattern_value();
                if let Tool::CircularPattern(t) = &mut self.tool {
                    t.relocating = true;
                }
            } else if let Some(a) = hit {
                self.pull_turning_arrow(a, p);
            }
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if matches!(&self.tool, Tool::CircularPattern(t) if t.relocating) {
            // Over a flat face the arrows turn to it, as Move's do.
            // Over a round face or an edge they stand around its axis.
            let onto = pointer.filter(|_| self.auto_orient()).and_then(|p| self.face_frame_at(p).or_else(|| self.axis_frame_at(p)));
            let target = pointer.and_then(|p| self.center_target(p));
            if let Tool::CircularPattern(t) = &mut self.tool {
                if let Some((at, snapped)) = target {
                    (t.pivot, t.snapped) = (at, snapped);
                    t.frame = onto.filter(|_| !t.on_curves()).unwrap_or(frame);
                }
                if resp.drag_stopped() {
                    t.relocating = false;
                }
            }
            return;
        }
        let Tool::CircularPattern(t) = &self.tool else { return };
        let (Some(held), Some(turn), Some(p)) = (t.dragging, t.turn, pointer) else { return };
        let (now, pulled) = self.turned_by(p, pivot, turn, held);
        let pulled = pulled.clamp(-360.0, 360.0);
        if let Tool::CircularPattern(t) = &mut self.tool {
            t.dragging = Some((now, pulled));
            t.angle = (pulled / STEP).round() * STEP;
            if resp.drag_stopped() {
                t.dragging = None;
                // Let go where it started: nothing to repeat, all three arrows are back.
                if !t.ready() && matches!(t.about, Some(crate::workspace::tools::CircularAxis::Free(..))) {
                    t.about = None;
                    t.turn = None;
                }
            }
        }
    }

    /// Takes hold of a turning arrow: before the pull it picks the axis. A value being typed is kept.
    fn pull_turning_arrow(&mut self, a: usize, at: Pos2) {
        self.take_pattern_value();
        let Tool::CircularPattern(t) = &self.tool else { return };
        let mut t = t.clone();
        if t.turn.is_none() {
            let axes = t.frame.axes.map(|ax| ax * self.toward_viewer(ax));
            t.set_axis(t.frame.axes[a], axes[(a + 1) % 3] + axes[(a + 2) % 3]);
            t.angle = 0.0;
        }
        let Some(turn) = t.turn else { return };
        let Some(angle) = self.angle_about(at, t.pivot, turn) else { return };
        t.dragging = Some((angle, t.angle));
        self.tool = Tool::CircularPattern(t);
    }

    /// Where the dragged dot lands: a face's center or another notable point near the pointer (a hole's center, a
    /// corner, an edge's middle), else on the model.
    pub(super) fn center_target(&self, p: Pos2) -> Option<(DVec3, bool)> {
        // Curves: anywhere on their sketch, snapped as drawing is.
        if let Tool::CircularPattern(t) = &self.tool
            && t.on_curves()
        {
            return match (self.sketch_plane(), self.sketch_cursor()) {
                (Some(plane), Some(c)) => Some((plane.to_world(c), false)),
                _ => self.on_plane(p, t.pivot, t.frame.axes[2]).map(|at| (at, false)),
            };
        }
        let (on_model, snapped) = self.relocation_target(p).map_or((None, false), |(at, s)| (Some(at), s));
        if snapped {
            return on_model.map(|at| (at, true));
        }
        // A round face's or edge's own axis, level with the pointer; a straight edge itself (kryptoniite).
        if let Some((o, d, hit)) = self.axis_at(p) {
            return Some((o + d * (hit - o).dot(d), true));
        }
        let near = self.snap_point(p).filter(|q| on_model.is_none_or(|m| m.distance(*q) > 1e-9));
        match (near, on_model) {
            (Some(q), _) => Some((q, true)),
            (None, Some(m)) => Some((m, false)),
            (None, None) => None,
        }
    }

    /// The axis of the round face or the edge under the pointer (a point on it and its direction), and where the
    /// pointer meets it. Bodies and faces only: curves turn around their sketch's normal.
    fn axis_at(&self, p: Pos2) -> Option<(DVec3, DVec3, DVec3)> {
        use shapecraft_kernel::SubShape;
        if matches!(&self.tool, Tool::CircularPattern(t) if t.on_curves()) {
            return None;
        }
        let (pick, hit) = self.pick_at(p)?;
        let (body, sub) = match pick {
            Pick::Edge { body, edge } => (body, SubShape::Edge(edge)),
            Pick::Face { body, face } => (body, SubShape::Face(face)),
            _ => return None,
        };
        let b = self.session.doc.body(body)?;
        if let SubShape::Face(f) = sub
            && self.session.kernel.face_plane(&b.shape, f).ok()?.is_some()
        {
            return None;
        }
        let axis = self.session.kernel.axis_of(&b.shape, sub).ok()??;
        Some((axis.origin, axis.dir.try_normalize()?, hit))
    }

    /// Turning arrows standing around that axis: Z along it, X the world axis that lies flattest across it.
    fn axis_frame_at(&self, p: Pos2) -> Option<crate::workspace::tools::GizmoFrame> {
        let (_, d, _) = self.axis_at(p)?;
        let x = [DVec3::X, DVec3::Y, DVec3::Z]
            .into_iter()
            .map(|a| a - d * a.dot(d))
            .max_by(|a, b| a.length().total_cmp(&b.length()))?
            .try_normalize()?;
        Some(crate::workspace::tools::GizmoFrame { axes: [x, d.cross(x), d], ..crate::workspace::tools::GizmoFrame::WORLD })
    }

    /// While the card's Center is picked: the flat face under the pointer, whose snap points show.
    pub(super) fn center_face_under(&self, cursor: Pos2) -> Option<(ItemId, u32)> {
        if !matches!(&self.tool, Tool::CircularPattern(t) if t.picking_center) {
            return None;
        }
        let hits = self.hits_through(cursor);
        let (nearest, _) = hits.iter().find(|(p, _)| !matches!(p, Pick::Edge { .. } | Pick::Region { .. }))?;
        let &Pick::Face { body, face } = nearest else { return None };
        self.align_face_dots(body, face).map(|_| (body, face))
    }

    /// The snap point of that face a click here takes as the center: the nearest within reach on screen.
    pub(in crate::workspace) fn center_dot_under(&self, cursor: Pos2) -> Option<DVec3> {
        let (body, face) = self.center_face_under(cursor)?;
        let dots = self.align_face_dots(body, face)?;
        let away = |at: DVec3| self.to_screen(at).map(|p| (f64::from(p.distance(cursor)), at));
        let near = dots.dots.iter().filter_map(|d| away(d.at)).filter(|(px, _)| *px <= SNAP_PX);
        near.min_by(|p, q| p.0.total_cmp(&q.0)).map(|(_, at)| at)
    }

    /// A click while the Center is picked: the point under it becomes the center, the direction stays.
    pub(in crate::workspace) fn pick_center_at(&mut self, cursor: Pos2) -> bool {
        let Some(at) = self.center_dot_under(cursor) else { return false };
        let Tool::CircularPattern(t) = &mut self.tool else { return false };
        let moved = t.set_center(at);
        self.preview = None;
        moved
    }

    /// The snap points of the face under the pointer while the Center is picked, the one a click would take bigger.
    pub(super) fn paint_center_dots(&self, painter: &egui::Painter) {
        if !matches!(&self.tool, Tool::CircularPattern(t) if t.picking_center) {
            return;
        }
        let Some(dots) = self.align_hover.and_then(|(body, face)| self.align_face_dots(body, face)) else { return };
        let hot = self.cursor.and_then(|c| self.center_dot_under(c));
        for dot in &dots.dots {
            if let Some(at) = self.to_screen(dot.at) {
                super::align_drag::paint_dot(painter, at, dot.kind, hot.is_some_and(|h| h.distance_squared(dot.at) < 1e-12));
            }
        }
    }

    /// With faces picked, a click on another face of their body adds it and on a picked one takes it out (the last
    /// stays). Before an axis is picked (a linear pattern: before the pull) the dot or arrow moves to the middle of
    /// the faces, as for bodies.
    pub(super) fn toggle_pattern_face(&mut self, face: u32) {
        if let Tool::Pattern(t) = &mut self.tool {
            let Some((body, faces)) = &mut t.faces else { return };
            if !toggle_face(faces, face) {
                return;
            }
            let body = *body;
            self.session.selection = faces.iter().map(|&face| Pick::Face { body, face }).collect();
            if !t.pulled()
                && !t.relocated
                && let Some(n) = PatternTool::from_selection(&self.session)
            {
                t.pivot = n.pivot;
            }
            self.preview = None;
            return;
        }
        let Tool::CircularPattern(t) = &mut self.tool else { return };
        let Some((body, faces)) = &mut t.faces else { return };
        if !toggle_face(faces, face) {
            return;
        }
        let body = *body;
        self.session.selection = faces.iter().map(|&face| Pick::Face { body, face }).collect();
        if t.about.is_none()
            && let Some(n) = CircularPatternTool::from_selection(&self.session)
        {
            (t.pivot, t.frame) = (n.pivot, n.frame);
        }
        self.preview = None;
    }

    /// The turn of each copy of a pulled pattern, as the command spreads them: a full circle shared by all, a part
    /// of one ending on the last copy.
    pub(super) fn circular_turns(t: &CircularPatternTool) -> Vec<glam::DQuat> {
        let Some((axis, _)) = t.turn else { return Vec::new() };
        let total = t.total_angle(t.angle);
        let n = t.count.max(2);
        let step = if (total.abs() - 360.0).abs() < 1e-9 { total / f64::from(n) } else { total / f64::from(n - 1) };
        (1..n).map(|i| glam::DQuat::from_axis_angle(axis, (step * f64::from(i)).to_radians())).collect()
    }

    pub(super) fn draw_circular(&self, ui: &Ui, painter: &egui::Painter, t: &CircularPatternTool, typed: Option<&str>) {
        let Some(c) = self.to_screen(t.pivot) else { return };
        if let Some((d, arm)) = t.turn {
            // The circle the copies go round, with a dashed radius to where they start and where they end.
            let wpp = self.camera.world_per_pixel(self.size().y);
            let start = t.reach().filter(|v| v.length() > wpp * RADIUS * 0.5).unwrap_or(arm * wpp * RADIUS);
            let at = |deg: f64| self.to_screen(t.pivot + glam::DQuat::from_axis_angle(d, deg.to_radians()) * start);
            let ink = Color32::from_white_alpha(225);
            let dash = |pts: &[Pos2]| {
                painter.add(egui::Shape::dashed_line(pts, Stroke::new(1.3, ink), 5.0, 5.0));
            };
            let mut run: Vec<Pos2> = Vec::new();
            for i in 0..=120 {
                match at(f64::from(i) * 3.0) {
                    Some(q) => run.push(q),
                    None => {
                        dash(&run);
                        run.clear();
                    }
                }
            }
            dash(&run);
            let end = t.total_angle(t.angle);
            for deg in [0.0, end] {
                let (Some(q), Some(before)) = (at(deg), at(deg + if deg == 0.0 { 2.0 } else { -2.0 * end.signum() })) else { continue };
                dash(&[c, q]);
                let dir = (q - before).normalized();
                let perp = vec2(-dir.y, dir.x);
                let head = vec![q + dir * 4.0, q - dir * 6.0 + perp * 4.0, q - dir * 6.0 - perp * 4.0];
                painter.add(egui::Shape::convex_polygon(head, Color32::WHITE, Stroke::NONE));
            }
        }
        let hover = self.cursor.and_then(|p| self.circular_hit(t, p));
        let pulled = t.turn.is_some();
        for (a, pts) in self.circular_shapes(t) {
            if pts.len() < 2 {
                continue;
            }
            super::handle_look::turning_arrow(painter, &pts, super::handle_look::tone(hover == Some(a), pulled));
        }
        // The dot (purple on a snap point); it can be moved until an arrow is pulled.
        if !pulled {
            let ring = theme::c(0x8b5cf6);
            super::handle_look::center(painter, c, if t.snapped { ring } else { super::handle_look::dot() }, t.snapped.then_some(ring));
            return;
        }
        let Some(h) = self.circular_shapes(t).first().and_then(|(_, pts)| pts.get(pts.len() / 2).copied()) else { return };
        // The pills run on outward from the handle; nearly end-on they run to the right.
        let dir = if (h - c).length() > 12.0 { (h - c).normalized() } else { vec2(1.0, 0.0) };
        let kind = format!("{} ⌄", crate::i18n::tr(if t.spacing { "Spacing" } else { "Total" }));
        let value = format!("{}°", (t.angle * 1e6).round() / 1e6);
        let many = crate::i18n::tr("Quantity");
        let quantity = format!("{many}  {}×", t.count);
        let way = format!("{} ⌄", crate::i18n::tr(if t.uniform { "Uniform" } else { "Rotated" }));
        let badges = self.badges();
        let has = |b: Badge| badges.iter().any(|(x, _)| *x == b);
        let mut row = vec![(0, kind), (1, value), (2, quantity)];
        if has(Badge::Orientation) {
            row.push((3, way));
        }
        let length: f32 = row.iter().map(|(_, s)| pill_half(s) * 2.0 + 6.0).sum();
        let mut at = h + dir * 34.0;
        at += keep_row_in(self.reachable(), at, at + dir * length, h);
        let mut drawn = Vec::new();
        let mut field_at = None;
        for (i, text) in &row {
            let half = pill_half(text);
            at += dir * half;
            let blue = match i {
                1 => !t.count_field,
                2 => t.count_field,
                _ => false,
            };
            let r = axis_pill_ex(painter, at, dir, text, blue, *i == 1);
            if blue {
                field_at = Some(at);
            }
            match i {
                0 => drawn.push((Badge::Definition, r)),
                2 => {
                    ui.ctx().data_mut(|d| d.insert_temp(ui.scope_id().with("pattern-count-pill"), r));
                }
                3 => drawn.push((Badge::Orientation, r)),
                _ => {}
            }
            at += dir * (half + 6.0);
        }
        // The Result, when there is one to choose, sits on the dot.
        crate::workspace::badges::paint_row_after(self, ui, painter, c, dir, drawn);
        // A value being typed, the angle or the quantity, goes into the value field over its pill.
        if let (Some(typed), Some(at)) = (typed, field_at) {
            super::paint::value_field(painter, at - vec2(13.0, 0.0), typed);
        }
    }
}

/// Adds `face` to a pattern's faces, or takes it out unless it is the last; false when nothing changed.
fn toggle_face(faces: &mut Vec<u32>, face: u32) -> bool {
    match faces.iter().position(|f| *f == face) {
        Some(_) if faces.len() == 1 => false,
        Some(k) => {
            faces.remove(k);
            true
        }
        None => {
            faces.push(face);
            true
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::workspace::ToolKind;
    use egui::{Event, Modifiers, PointerButton, Vec2, pos2, vec2};
    use serde_json::{Value, json};
    use std::sync::Arc;

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>) {
        let screen_rect = Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn drag(ctx: &egui::Context, ws: &mut Workspace, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(ctx, ws, vec![Event::PointerMoved(from)]);
        frame(ctx, ws, vec![button(from, true)]);
        for k in 1..=8 {
            frame(ctx, ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
        }
        frame(ctx, ws, vec![button(to, false)]);
        frame(ctx, ws, Vec::new());
    }

    /// The first body made, a small block, picked and Pattern - Circular started on it, with the rest of `setup` around.
    fn patterning(setup: &[(&str, Value)]) -> (egui::Context, Workspace) {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Round");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for (id, params) in setup {
            ws.session.execute(id, params).unwrap();
        }
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        ws.anim = None;
        ws.camera.fit(DVec3::new(-20.0, -40.0, 0.0), DVec3::new(20.0, 20.0, 40.0));
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        ws.start_tool(ToolKind::CircularPattern);
        frame(&ctx, &mut ws, Vec::new());
        (ctx, ws)
    }

    fn tool(ws: &Workspace) -> &CircularPatternTool {
        let Tool::CircularPattern(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        t
    }

    /// Patterns the block around `axis` (one of the arrows' directions) with a real pull, and takes Done.
    fn around(ctx: &egui::Context, ws: &mut Workspace, axis: usize) {
        let t = tool(ws).clone();
        let (_, shape) = ws.circular_shapes(&t).into_iter().find(|(a, _)| *a == axis).unwrap();
        let at = shape.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / shape.len() as f32;
        drag(ctx, ws, at.to_pos2(), at.to_pos2() + vec2(30.0, 25.0));
        assert!(tool(ws).ready(), "pulled: {:?}", tool(ws));
        if let Tool::CircularPattern(t) = &mut ws.tool {
            (t.angle, t.count) = (360.0, 4);
        }
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolDone);
    }

    fn middles(ws: &Workspace) -> Vec<DVec3> {
        let bodies = ws.session.doc.bodies.iter();
        bodies.map(|b| shapecraft_engine::cmd::body_box(&ws.session, b).map(|b| (b.min + b.max) / 2.0).unwrap()).collect()
    }

    /// kryptoniite: the dot dropped on a cylinder's wall lands on its axis, with an arrow that turns around it, standing
    /// or lying; the copies go around the cylinder.
    #[test]
    fn the_dot_lands_on_a_cylinders_axis() {
        for (normal, spot, block) in
            [([0, 0, 1], DVec3::new(0.0, -10.0, 20.0), [0, -14, 5]), ([1, 0, 0], DVec3::new(20.0, 0.0, 10.0), [6, 0, 14])]
        {
            let (ctx, mut ws) = patterning(&[
                ("primitive", json!({"kind": "box", "at": block, "length": 4, "width": 4, "height": 4})),
                ("primitive", json!({"kind": "cylinder", "at": [0, 0, 0], "normal": normal, "diameter": 20, "height": 40})),
            ]);
            let axis = DVec3::from(normal.map(f64::from));
            // A bit off to the side, where no snap point is near.
            let to = ws.to_screen(spot + axis * 3.3).unwrap() + vec2(9.0, 0.0);
            let from = ws.to_screen(tool(&ws).pivot).unwrap();
            drag(&ctx, &mut ws, from, to);
            let t = tool(&ws);
            assert!(t.snapped && (t.pivot - axis * t.pivot.dot(axis)).length() < 1e-6, "on the axis: {}", t.pivot);
            let k = (0..3).find(|k| t.frame.axes[*k].dot(axis).abs() > 1.0 - 1e-9).expect("an arrow around it");
            around(&ctx, &mut ws, k);
            let made = middles(&ws);
            assert_eq!(made.len(), 5, "{made:?}");
            let away = |p: DVec3| (p - axis * p.dot(axis)).length();
            for p in made.iter().skip(2) {
                assert!((away(*p) - away(made[0])).abs() < 1e-6 && (p.dot(axis) - made[0].dot(axis)).abs() < 1e-6, "{p}");
            }
        }
    }

    /// On a straight edge of another body the dot lies on that edge, and the copies turn around it.
    #[test]
    fn the_dot_lands_on_an_edge() {
        let (ctx, mut ws) = patterning(&[
            ("primitive", json!({"kind": "box", "at": [0, -30, 0], "length": 4, "width": 4, "height": 4})),
            ("primitive", json!({"kind": "box", "at": [0, 0, 0], "length": 20, "width": 20, "height": 30})),
        ]);
        // The upright edge nearest the viewer, away from its middle and ends.
        let back = ws.camera.back();
        let corner = DVec3::new(10.0 * back.x.signum(), 10.0 * back.y.signum(), 0.0);
        let to = ws.to_screen(corner + DVec3::Z * 22.0).unwrap();
        let from = ws.to_screen(tool(&ws).pivot).unwrap();
        drag(&ctx, &mut ws, from, to);
        let t = tool(&ws);
        assert!(t.snapped && (t.pivot.truncate() - corner.truncate()).length() < 1e-6, "{}", t.pivot);
        assert!((t.pivot.z - 22.0).abs() < 0.5, "where it was dropped: {}", t.pivot);
        let k = (0..3).find(|k| t.frame.axes[*k].z.abs() > 1.0 - 1e-9).unwrap();
        around(&ctx, &mut ws, k);
        let made = middles(&ws);
        assert_eq!(made.len(), 5);
        let away = |p: DVec3| (p - corner).truncate().length();
        assert!(made.iter().skip(2).all(|p| (away(*p) - away(made[0])).abs() < 1e-6), "{made:?}");
    }

    /// kryptoniite: one face of a boss picked, the dot put on the round wall it stands on, and the boss goes around.
    #[test]
    fn a_picked_face_of_a_boss_goes_around() {
        let (ctx, mut ws) = patterning(&[
            ("primitive", json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 20, "height": 40})),
            ("primitive", json!({"kind": "box", "at": [0, -12, 10], "length": 4, "width": 8, "height": 4, "result": "union", "from": [1]})),
        ]);
        let volume = |ws: &Workspace| ws.session.kernel.mass_props(&ws.session.doc.bodies[0].shape).unwrap().volume;
        let cylinder = std::f64::consts::PI * 100.0 * 40.0;
        let one = volume(&ws) - cylinder;
        let front = ws.to_screen(DVec3::new(0.0, -16.0, 12.0)).unwrap();
        let Some((face @ Pick::Face { .. }, _)) = ws.pick_at(front) else { panic!("no face") };
        ws.tool = Tool::Idle;
        ws.session.selection = vec![face];
        ws.start_tool(ToolKind::CircularPattern);
        frame(&ctx, &mut ws, Vec::new());
        let (from, to) = (ws.to_screen(tool(&ws).pivot).unwrap(), ws.to_screen(DVec3::new(0.0, -10.0, 28.0)).unwrap());
        drag(&ctx, &mut ws, from, to);
        let t = tool(&ws);
        assert!(t.pivot.truncate().length() < 1e-6, "{}", t.pivot);
        let k = (0..3).find(|k| t.frame.axes[*k].z.abs() > 1.0 - 1e-9).unwrap();
        around(&ctx, &mut ws, k);
        assert_eq!(ws.session.doc.bodies.len(), 1);
        assert!((volume(&ws) - cylinder - 4.0 * one).abs() < 1e-3, "{} for {}", volume(&ws) - cylinder, 4.0 * one);
    }
}
