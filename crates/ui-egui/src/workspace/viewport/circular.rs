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

/// The most triangles the see-through copies of a running pattern are drawn with; past it each copy is its box.
const COPY_TRIS: usize = 200_000;
/// A box's sides and edges by corner (bit 0: x, bit 1: y, bit 2: z; set = the high end).
const BOX_SIDES: [[usize; 4]; 6] = [[0, 2, 6, 4], [1, 3, 7, 5], [0, 1, 5, 4], [2, 3, 7, 6], [0, 1, 3, 2], [4, 5, 7, 6]];
const BOX_EDGES: [[usize; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];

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
            let onto = pointer.filter(|_| self.auto_orient()).and_then(|p| self.face_frame_at(p));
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
        let near = self.snap_point(p).filter(|q| on_model.is_none_or(|m| m.distance(*q) > 1e-9));
        match (near, on_model) {
            (Some(q), _) => Some((q, true)),
            (None, Some(m)) => Some((m, false)),
            (None, None) => None,
        }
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

    /// A click on a body before the pull takes it into the pattern, or out of it (the last one stays).
    pub(super) fn toggle_patterned(&mut self, body: ItemId) {
        let Tool::Pattern(t) = &mut self.tool else { return };
        let mut items = t.items.clone();
        match items.iter().position(|i| *i == body) {
            Some(_) if items.len() == 1 => return,
            Some(k) => {
                items.remove(k);
            }
            None => items.push(body),
        }
        self.session.selection = items.into_iter().map(|body| Pick::Body { body }).collect();
        if let Some(n) = PatternTool::from_selection(&self.session) {
            *t = PatternTool { count: t.count, total: t.total, result: t.result, ..n };
        }
        self.preview = None;
    }

    /// With faces picked, a click on another face of their body adds it and on a picked one takes it out (the last
    /// stays). Before an axis is picked the dot moves to the middle of the faces, as for bodies.
    pub(super) fn toggle_pattern_face(&mut self, face: u32) {
        let Tool::CircularPattern(t) = &mut self.tool else { return };
        let Some((body, faces)) = &mut t.faces else { return };
        match faces.iter().position(|f| *f == face) {
            Some(_) if faces.len() == 1 => return,
            Some(k) => {
                faces.remove(k);
            }
            None => faces.push(face),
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
    fn circular_turns(t: &CircularPatternTool) -> Vec<glam::DQuat> {
        let Some((axis, _)) = t.turn else { return Vec::new() };
        let total = t.total_angle(t.angle);
        let n = t.count.max(2);
        let step = if (total.abs() - 360.0).abs() < 1e-9 { total / f64::from(n) } else { total / f64::from(n - 1) };
        (1..n).map(|i| glam::DQuat::from_axis_angle(axis, (step * f64::from(i)).to_radians())).collect()
    }

    /// Where a copy turned by `q` has the point `p` of a body whose box is centred on `center`.
    fn circular_put(t: &CircularPatternTool, q: glam::DQuat, center: DVec3, p: DVec3) -> DVec3 {
        if t.uniform { p + t.pivot + q * (center - t.pivot) - center } else { t.pivot + q * (p - t.pivot) }
    }

    /// The other visible bodies a copy of the running circular pattern would reach, going by their boxes.
    pub(in crate::workspace) fn circular_reached(&self, t: &CircularPatternTool) -> Vec<ItemId> {
        let boxed =
            |b: &shapecraft_doc::Body| b.mesh.bounds().map(|(lo, hi)| (DVec3::from(lo.map(f64::from)), DVec3::from(hi.map(f64::from))));
        let bodies = &self.session.doc.bodies;
        let turns = Self::circular_turns(t);
        let mut copies = Vec::new();
        for (lo, hi) in bodies.iter().filter(|b| t.items.contains(&b.id)).filter_map(boxed) {
            let center = (lo + hi) / 2.0;
            for q in &turns {
                let corners = (0..8).map(|k| {
                    let pick = |bit: u32, l: f64, h: f64| if k >> bit & 1 == 0 { l } else { h };
                    Self::circular_put(t, *q, center, DVec3::new(pick(0, lo.x, hi.x), pick(1, lo.y, hi.y), pick(2, lo.z, hi.z)))
                });
                copies.push(corners.fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(a, b), c| (a.min(c), b.max(c))));
            }
        }
        bodies
            .iter()
            .filter(|b| b.visible && !t.items.contains(&b.id))
            .filter(|b| boxed(b).is_some_and(|(lo, hi)| copies.iter().any(|(a, b)| lo.cmple(*b).all() && a.cmple(hi).all())))
            .map(|b| b.id)
            .collect()
    }

    /// A running pattern of bodies, pulled, set to Subtract or Intersect: the copies are drawn see-through over
    /// the result in the colour given (red for what is taken away).
    pub(in crate::workspace) fn circular_tinted(&self) -> Option<(&CircularPatternTool, shapecraft_render::Rgba)> {
        let Tool::CircularPattern(t) = &self.tool else { return None };
        let color = match t.result {
            "subtract" => shapecraft_render::Rgba::hex(0xd92027),
            "intersect" => shapecraft_render::Rgba::hex(0xc9a989),
            _ => return None,
        };
        (t.step.is_none() && t.turn.is_some() && !t.items.is_empty() && t.total_angle(t.angle).abs() > 1e-6).then_some((t, color))
    }

    pub(super) fn circular_copy_overlays(&self, out: &mut Vec<shapecraft_render::Overlay>) {
        use shapecraft_render::Overlay;
        let Some((t, color)) = self.circular_tinted() else { return };
        let to = |p: &[f32; 3]| DVec3::from(p.map(f64::from));
        let turns = Self::circular_turns(t);
        let patterned = || self.session.doc.bodies.iter().filter(|b| t.items.contains(&b.id));
        // ponytail: past the budget every copy is drawn as its box, since the copies are built again each frame;
        // keep the built copies per tool state if heavy bodies need their real shape here.
        let boxes = patterned().map(|b| b.mesh.indices.len() / 3).sum::<usize>().saturating_mul(turns.len()) > COPY_TRIS;
        for b in patterned() {
            let Some((lo, hi)) = b.mesh.bounds() else { continue };
            let (lo, hi) = (to(&lo), to(&hi));
            let center = (lo + hi) / 2.0;
            let (tris, lines): (Vec<[DVec3; 3]>, Vec<[DVec3; 2]>) = if boxes {
                let c = |k: usize| DVec3::select(glam::BVec3::new(k & 1 != 0, k & 2 != 0, k & 4 != 0), hi, lo);
                (
                    BOX_SIDES.iter().flat_map(|[i, j, k, l]| [[c(*i), c(*j), c(*k)], [c(*i), c(*k), c(*l)]]).collect(),
                    BOX_EDGES.iter().map(|[i, j]| [c(*i), c(*j)]).collect(),
                )
            } else {
                let corner = |i: &u32| b.mesh.positions.get(*i as usize).map(to);
                (
                    b.mesh.indices.as_chunks::<3>().0.iter().filter_map(|[i, j, k]| Some([corner(i)?, corner(j)?, corner(k)?])).collect(),
                    b.mesh.edges.iter().flat_map(|line| line.windows(2).map(|w| [to(&w[0]), to(&w[1])])).collect(),
                )
            };
            for q in &turns {
                let put = |p: DVec3| Self::circular_put(t, *q, center, p);
                out.push(Overlay::Fill { tris: tris.iter().map(|tri| tri.map(put)).collect(), color: color.with_alpha(40) });
                out.extend(lines.iter().map(|[a, b]| Overlay::Line { a: put(*a), b: put(*b), color: color.with_alpha(150), width: 1.0 }));
            }
        }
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
