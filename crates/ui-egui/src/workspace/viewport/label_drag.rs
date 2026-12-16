//! Dragging a dimension's value to move it: its dimension line, extension lines and arrows follow, the sketch stays.
//!
//! While dragging, the place lives only here. On release a kept dimension takes it in one undo step; one that only shows
//! for what is picked remembers it in `Workspace::label_spots`.

use egui::{Pos2, Ui, Vec2, vec2};
use glam::DVec2;
use serde_json::json;
use shapecraft_doc::constraints::{PlacedArc, angle_arc, angle_spot, radius_leader};
use shapecraft_doc::sketch_ops::arc_frame;
use shapecraft_doc::{Along, AngleSpot, Constraint, Element, ItemId, Pick, RoundSpot, Sketch, SketchEntity, format_length};

use super::dimensions::{DimEdit, DimKind, DimLine, format_degrees};
use super::paint::{angle_quad, quad_box};
use crate::workspace::Workspace;
use crate::workspace::tools::Tool;

/// A value that can be dragged.
pub(super) struct MovableLabel {
    pub sketch: ItemId,
    /// What it measures (its value is not used).
    pub dimension: Constraint,
    /// A constraint of the sketch, rather than a measurement shown for what is picked.
    pub kept: bool,
    /// What a click on it edits.
    pub opens: DimEdit,
    /// Its place on the dimension line.
    pub at: Pos2,
    /// The dimension line it is drawn on; an angle's value sits on an arc instead.
    pub line: Option<DimLine>,
    /// The middle of its text.
    pub center: Pos2,
    /// Which way its text runs.
    pub along: Vec2,
    /// Half its text's size.
    pub half: Vec2,
    /// A value with no dimension of its own (`dimension` only names it): its element and which value it is.
    pub shape: Option<(u32, DimKind)>,
}

/// Where a value with no dimension of its own was moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ShapeSpot {
    /// A circle's radius, on a leader round its center.
    Round(RoundSpot),
    /// An ellipse's half-axis: its value's distance from the center over the half-axis, 1 at the rim, negative on the
    /// other half.
    Axis(f64),
    /// An arc's sweep, on a dimension arc round its center (never in the angle opposite).
    Angle(AngleSpot),
}

impl MovableLabel {
    /// Whether `p` is on the text, or a few points beside it.
    pub fn holds(&self, p: Pos2) -> bool {
        const MARGIN: f32 = 4.0;
        let d = p - self.center;
        d.dot(self.along).abs() <= self.half.x + MARGIN && d.dot(self.along.rot90()).abs() <= self.half.y + MARGIN
    }

    fn is(&self, drag: &LabelDrag) -> bool {
        self.kept == drag.kept && self.sketch == drag.sketch && self.shape == drag.shape && self.dimension.same_dimension(&drag.dimension)
    }
}

/// A value being dragged.
#[derive(Clone, Debug)]
pub(crate) struct LabelDrag {
    pub(super) sketch: ItemId,
    /// The dimension with its value where the drag has it.
    pub(super) dimension: Constraint,
    kept: bool,
    /// Where the press was.
    origin: Pos2,
    /// From the pointer to the value's place, so the value doesn't jump to the pointer.
    hold: Vec2,
    /// The pointer went farther than a click's does: a press that is only held long moves nothing.
    moved: bool,
    /// Moves nothing until it is let go: its value is being typed, or its dimension went away.
    pub(super) idle: bool,
    /// A value with no dimension of its own: its element and which value it is, and where the drag has it.
    shape: Option<(u32, DimKind)>,
    spot: Option<ShapeSpot>,
}

/// An ellipse's center, the direction of the half-axis `kind` names, and its length.
fn ellipse_axis(e: &SketchEntity, kind: DimKind) -> Option<(DVec2, DVec2, f64)> {
    let SketchEntity::Ellipse { center, rx, ry, angle } = *e else { return None };
    let u = DVec2::from_angle(angle);
    match kind {
        DimKind::EllipseX => Some((center, u, rx)),
        DimKind::EllipseY => Some((center, u.perp(), ry)),
        _ => None,
    }
}

/// The place that puts the value `kind` of `e` (a circle's radius, an ellipse's half-axis or an arc's sweep) at `p`.
fn shape_spot_at(e: &SketchEntity, kind: DimKind, p: DVec2) -> Option<ShapeSpot> {
    match (kind, e) {
        (DimKind::EllipseX | DimKind::EllipseY, _) => {
            let (center, dir, len) = ellipse_axis(e, kind)?;
            (len > 1e-9).then(|| ShapeSpot::Axis((p - center).dot(dir) / len))
        }
        (DimKind::Sweep, &SketchEntity::Arc { a, mid, b }) => {
            let (center, _, start, sweep) = arc_frame(a, mid, b)?;
            angle_spot(center, start, sweep, p, false).map(ShapeSpot::Angle)
        }
        (_, &SketchEntity::Circle { center, radius }) => {
            let d = p - center;
            (radius > 1e-9 && d.length() > 1e-12).then(|| ShapeSpot::Round(RoundSpot { angle: d.to_angle(), along: d.length() / radius }))
        }
        _ => None,
    }
}

impl Workspace {
    /// The open sketch's drawn values that can be dragged, in the order a click tries them.
    pub(super) fn movable_labels(&self) -> Vec<MovableLabel> {
        let Some(sk) = self.session.active_sketch() else { return Vec::new() };
        let label = |dimension: Constraint, kept, opens: DimEdit, line: DimLine, value: f64, shape| {
            let round = matches!(dimension, Constraint::Radius { .. });
            let (dim, at) = match line {
                DimLine::Linear(l) => (l.dim, l.label),
                DimLine::Span(s) => (s.ends, s.label),
            };
            // Too short on screen to be drawn.
            if dim[0].distance(dim[1]) < if round { 4.0 } else { 2.0 } {
                return None;
            }
            // Mono 12 px: about 7.2 points a character, 16 high. A diameter's value sits in its line, the others above it,
            // turned and foreshortened with the sketch's plane.
            let chars = format_length(value, self.session.doc.units).chars().count() + if round { 2 } else { 0 };
            let (center, along, half) = quad_box(self.value_quad(&line, vec2(chars as f32 * 7.2, 16.0))?);
            Some(MovableLabel { sketch: sk.id, dimension, kept, opens, at, line: Some(line), center, along, half, shape })
        };
        let opens = |entity, kind, pair| DimEdit { sketch: sk.id, entity, kind, other: None, pair };
        let mut out = Vec::new();
        // Of kept radii only an arc's moves, round its leader.
        let arc = |entity| matches!(sk.entities.get(entity as usize), Some(SketchEntity::Arc { .. }));
        for d in self.driving_dims().0.into_iter().filter(|d| d.kind != DimKind::Radius || arc(d.entity)) {
            if let Some(dimension) = d.dimension {
                out.extend(label(dimension, true, opens(d.entity, d.kind, None), d.line, d.value, None));
            }
        }
        for d in self.offset_dims().into_iter().filter(|d| d.sketch == sk.id) {
            // Held by its place on the line, as a length's is.
            let [p, q] = d.span.model;
            let u = (q - p).normalize_or_zero();
            let on_line = p + u * (d.span.text.anchor - p).dot(u);
            let at = super::dimension_plane::PlaneProjection::new(self, sk.plane, on_line).and_then(|pr| pr.project(on_line));
            let opens = opens(u32::MAX, DimKind::Offset, Some(d.pair));
            let held = label(d.dimension, true, opens, DimLine::Span(d.span), d.value, None);
            out.extend(held.map(|l| MovableLabel { at: at.unwrap_or(l.at), ..l }));
        }
        for d in self.point_dims() {
            let dimension = Constraint::PointDistance { a: d.a, b: d.b, value: d.value, spot: None };
            let opens = opens(u32::MAX, DimKind::PointDistance, Some((d.a, d.b)));
            out.extend(label(dimension, !d.live, opens, DimLine::Linear(d.linear), d.value, None));
        }
        for d in self.shown_entity_dims() {
            let circle = matches!(sk.entities.get(d.entity as usize), Some(SketchEntity::Circle { .. }));
            if let Some(dimension) = d.dimension {
                out.extend(label(dimension, false, opens(d.entity, d.kind, None), d.line, d.value, None));
            } else if d.kind == DimKind::Radius && circle || matches!(d.kind, DimKind::EllipseX | DimKind::EllipseY) {
                let names = Constraint::Radius { a: Element::Curve { entity: d.entity }, value: 0.0, spot: None };
                // Unmoved it is drawn beside its line, moved in a gap in it: held by its middle, it doesn't jump.
                let shape = Some((d.entity, d.kind));
                out.extend(
                    label(names, false, opens(d.entity, d.kind, None), d.line, d.value, shape).map(|l| MovableLabel { at: l.center, ..l }),
                );
            }
        }
        // A picked arc's sweep: it only moves, a click opens nothing.
        for &pick in &self.session.selection {
            let Pick::SketchEntity { sketch, entity } = pick else { continue };
            let Some(&SketchEntity::Arc { a, mid, b }) = sk.entities.get(entity as usize).filter(|_| sketch == sk.id) else { continue };
            let moved = self.sweep_at(sk, entity);
            let (Some(label), Some((.., sweep))) = (self.sweep_label(&sk.plane, (a, mid, b), moved.as_ref()), arc_frame(a, mid, b)) else {
                continue;
            };
            let chars = super::dimensions::sweep_text(moved.map_or(sweep, |pa| pa.sides[1] - pa.sides[0])).chars().count();
            let Some(projection) = super::dimension_plane::PlaneProjection::new(self, sk.plane, label.anchor) else { continue };
            let Some(quad) = projection.label_quad(label, vec2(chars as f32 * 7.2, 16.0)) else { continue };
            let (center, along, half) = quad_box(quad);
            out.push(MovableLabel {
                sketch: sk.id,
                dimension: Constraint::Radius { a: Element::Curve { entity }, value: 0.0, spot: None },
                kept: false,
                opens: opens(entity, DimKind::Sweep, None),
                at: center,
                line: None,
                center,
                along,
                half,
                shape: Some((entity, DimKind::Sweep)),
            });
        }
        for a in self.angle_dims().into_iter().filter(|a| a.sketch == sk.id) {
            let side = |entity| shapecraft_doc::Element::Segment { entity, index: 0 };
            let bare = Constraint::Angle { a: side(a.first), b: side(a.second), value: a.degrees, spot: None };
            let kept = sk.constraints.iter().find(|c| c.same_dimension(&bare));
            let opens = DimEdit { sketch: sk.id, entity: a.first, kind: DimKind::Angle, other: Some(a.second), pair: None };
            let chars = format_degrees(a.degrees).chars().count();
            let Some(quad) = angle_quad(self, &a, vec2(chars as f32 * 7.2, 16.0)) else { continue };
            let (center, along, half) = quad_box(quad);
            let dimension = kept.cloned().unwrap_or(bare);
            out.push(MovableLabel {
                sketch: sk.id,
                dimension,
                kept: kept.is_some(),
                opens,
                at: a.label,
                line: None,
                center,
                along,
                half,
                shape: None,
            });
        }
        out
    }

    /// A press and drag on a dimension's value moves it (see the module notes). Returns whether the drag was this one's.
    pub(super) fn label_drags(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        if self.label_drag.is_none()
            && resp.drag_started_by(egui::PointerButton::Primary)
            && self.tool_waits()
            && !self.visualizing
            && self.drawings.is_none()
            && !self.touch_drag
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.label_drag = self.grab_label(ui.ctx(), origin);
        }
        let Some(mut drag) = self.label_drag.take() else { return false };
        drag.idle |= !self.movable_labels().iter().any(|l| l.is(&drag));
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let click = ui.ctx().options(|o| o.input_options.max_click_dist);
        drag.moved |= pointer.is_some_and(|p| p.distance(drag.origin) > click);
        if !drag.idle
            && drag.moved
            && let Some(to) = pointer.and_then(|p| self.on_sketch(p + drag.hold))
            && let Some(sk) = self.session.active_sketch()
        {
            if let Some((entity, kind)) = drag.shape {
                drag.spot = sk.entities.get(entity as usize).and_then(|e| shape_spot_at(e, kind, to)).or(drag.spot);
            } else if let Some(moved) = drag.dimension.placed_at(&sk.entities, to) {
                drag.dimension = moved;
            }
        }
        if !resp.drag_stopped() {
            self.label_drag = Some(drag);
        } else if !drag.idle && drag.moved {
            if let Some((entity, kind)) = drag.shape {
                if let Some(spot) = drag.spot {
                    self.shape_spots.retain(|(id, e, k, _)| (*id, *e, *k) != (drag.sketch, entity, kind));
                    self.shape_spots.push((drag.sketch, entity, kind, spot));
                }
            } else if drag.kept {
                self.place_kept(drag.sketch, &drag.dimension);
            } else {
                self.label_spots.retain(|(id, c)| *id != drag.sketch || !c.same_dimension(&drag.dimension));
                self.label_spots.push((drag.sketch, drag.dimension));
            }
        }
        true
    }

    /// No tool runs, or a drawing tool waits for its next shape's first point: a press on a value can move it.
    fn tool_waits(&self) -> bool {
        match &self.tool {
            Tool::Idle
            | Tool::Line { first: None, .. }
            | Tool::Rectangle { first: None }
            | Tool::Circle { center: None }
            | Tool::Polygon { center: None }
            | Tool::Slot { a: None, .. }
            | Tool::Arc { a: None, .. }
            | Tool::Ellipse { center: None, .. }
            | Tool::Rect3 { a: None, .. } => true,
            Tool::ByPoints { pts, .. } => pts.is_empty(),
            Tool::Spline { points, .. } => points.is_empty(),
            _ => false,
        }
    }

    /// What a press at `p` would drag: the value there, unless the ↕ arrow or a point lies over it.
    fn grab_label(&mut self, ctx: &egui::Context, p: Pos2) -> Option<LabelDrag> {
        let pressed = self.pressed_dimension();
        let was_pressed = |l: &MovableLabel| {
            l.kept && pressed.is_some_and(|(sketch, dimension)| l.sketch == sketch && l.dimension.same_dimension(dimension))
        };
        let mut held: Vec<_> = self.movable_labels().into_iter().filter(|l| l.holds(p) || was_pressed(l)).collect();
        // Of values drawn over each other, the one a click opens.
        let opens = self.value_at(ctx, p);
        let k = held.iter().position(was_pressed).or_else(|| held.iter().position(|l| Some(l.opens) == opens)).unwrap_or(0);
        let label = (k < held.len()).then(|| held.swap_remove(k))?;
        if self.side_handle().is_some_and(|h| p.distance(h.2) < 14.0) || self.grabs_point(p) {
            return None;
        }
        let mut drag = LabelDrag {
            sketch: label.sketch,
            dimension: label.dimension,
            kept: label.kept,
            origin: p,
            hold: label.at - p,
            moved: false,
            idle: false,
            shape: label.shape,
            spot: None,
        };
        if self.dim_edit == Some(label.opens) {
            drag.idle = true;
        } else if self.dim_edit.is_some() {
            // As a click elsewhere does. It can change what this value measures, and so where it is.
            self.commit_dim_edit();
            match self.movable_labels().into_iter().find(|l| l.is(&drag)) {
                Some(l) => drag.hold = l.at - p,
                None => drag.idle = true,
            }
        }
        Some(drag)
    }

    /// Forgets where values were moved once they don't show any more (or show along another side).
    pub(in crate::workspace) fn forget_label_spots(&mut self) {
        let picks = if self.session.selection.is_empty() { &self.just_drawn } else { &self.session.selection };
        let open = self.session.active_sketch;
        // A value is forgotten once its label isn't shown: its element no longer picked, or a circle's R once it is
        // kept, or shown as Ø. Seen end-on it is only too small to draw, and stays.
        let as_radius = self.settings.circular_annotations == "Always Radius";
        let kept: Vec<(ItemId, u32)> = (self.session.doc.sketches.iter())
            .flat_map(|sk| {
                sk.constraints.iter().filter_map(move |c| match c {
                    Constraint::Radius { a, .. } => Some((sk.id, a.entity())),
                    _ => None,
                })
            })
            .collect();
        self.shape_spots.retain(|&(sketch, entity, kind, _)| {
            open == Some(sketch)
                && picks.contains(&Pick::SketchEntity { sketch, entity })
                && (kind != DimKind::Radius || as_radius && !kept.contains(&(sketch, entity)))
        });
        if self.label_spots.is_empty() {
            return;
        }
        let mut spots = std::mem::take(&mut self.label_spots);
        if let Some(sk) = self.session.active_sketch() {
            // Not `movable_labels`: zoomed out or seen end-on, a value is too small to draw but still there.
            let mut shown: Vec<Constraint> = self.shown_entity_dims().into_iter().filter_map(|d| d.dimension).collect();
            shown.extend(self.picked_distance().map(|(_, a, b)| Constraint::PointDistance { a, b, value: 0.0, spot: None }));
            let side = |entity| shapecraft_doc::Element::Segment { entity, index: 0 };
            shown.extend(self.picked_corner().map(|(_, a, b)| Constraint::Angle { a: side(a), b: side(b), value: 0.0, spot: None }));
            // Behind the eye nothing can be told, so it waits.
            let unseen = |c: &Constraint| match c {
                Constraint::Angle { .. } => self.moved_arc(sk, c).and_then(|at| self.to_screen(sk.plane.to_world(at.label))).is_none(),
                _ => self.moved_line(sk, c).is_none() && self.moved_span(sk, c).is_none() && self.moved_leader(sk, c).is_none(),
            };
            spots.retain(|(id, c)| *id == sk.id && (shown.iter().any(|s| s.same_dimension(c)) || unseen(c)));
        } else {
            spots.clear();
        }
        self.label_spots = spots;
    }

    /// Where a circle's radius is drawn if its value was moved: by the drag under way, or as it was left.
    pub(super) fn shape_leader(&self, sk: &Sketch, entity: u32, kind: DimKind) -> Option<super::dimension_plane::PlaneSpan> {
        let e = sk.entities.get(entity as usize)?;
        match self.shape_spot(sk, entity, kind)? {
            ShapeSpot::Round(spot) => {
                let SketchEntity::Circle { center, radius } = *e else { return None };
                self.leader_span(sk.plane, center, &radius_leader(center, radius, None, spot)?)
            }
            // Along its own axis: from the center to the rim on the value's half, on to the value past it.
            ShapeSpot::Axis(t) if t.is_finite() && t.abs() <= 1e9 => {
                let (center, dir, len) = ellipse_axis(e, kind)?;
                let rim = center + dir * len * t.signum();
                let at = shapecraft_doc::PlacedDimension { label: center + dir * len * t, line: [center, rim], ends: [rim, rim] };
                self.leader_span(sk.plane, center, &at)
            }
            _ => None,
        }
    }

    /// Where the value `kind` of element `entity` was moved: by the drag under way, or as it was left.
    fn shape_spot(&self, sk: &Sketch, entity: u32, kind: DimKind) -> Option<ShapeSpot> {
        let dragged = self.label_drag.as_ref().filter(|d| !d.idle && d.sketch == sk.id && d.shape == Some((entity, kind)));
        let stored = || self.shape_spots.iter().find(|s| (s.0, s.1, s.2) == (sk.id, entity, kind)).map(|s| s.3);
        dragged.and_then(|d| d.spot).or_else(stored)
    }

    /// Where a picked arc's sweep is drawn once its value was moved.
    pub(super) fn sweep_at(&self, sk: &Sketch, entity: u32) -> Option<PlacedArc> {
        let ShapeSpot::Angle(spot) = self.shape_spot(sk, entity, DimKind::Sweep)? else { return None };
        let Some(&SketchEntity::Arc { a, mid, b }) = sk.entities.get(entity as usize) else { return None };
        let (center, _, start, sweep) = arc_frame(a, mid, b)?;
        angle_arc(center, start, sweep, spot)
    }

    /// A moved value whose dimension was just kept: its place is kept with it, in the same undo step.
    pub(super) fn keep_moved(&mut self, sketch: ItemId) {
        let Some(sk) = self.session.doc.sketch(sketch) else { return };
        let now_kept = |(id, spot): &&(ItemId, Constraint)| {
            *id == sketch
                && sk
                    .constraints
                    .iter()
                    .any(|c| c.same_dimension(spot) && c.placed(&sk.entities).is_none() && c.placed_arc(&sk.entities).is_none())
        };
        let Some((_, spot)) = self.label_spots.iter().find(now_kept).cloned() else { return };
        let depth = self.session.undo_depth();
        self.place_kept(sketch, &spot);
        if self.session.undo_depth() > depth {
            self.session.join_last_step();
        }
    }

    /// Puts a kept dimension's value where `dimension` has it.
    fn place_kept(&mut self, sketch: ItemId, dimension: &Constraint) {
        let params = match *dimension {
            Constraint::Distance { a, along, spot: Some(s), .. } => {
                let kind = match along {
                    Along::Absolute => "absolute",
                    Along::Horizontal => "horizontal",
                    Along::Vertical => "vertical",
                };
                json!({"kind": "distance", "sketch": sketch.0, "elements": [a], "type": kind, "along": s.along, "out": s.out})
            }
            Constraint::PointDistance { a, b, spot: Some(s), .. } => {
                json!({"kind": "point_distance", "sketch": sketch.0, "elements": [a, b], "along": s.along, "out": s.out})
            }
            Constraint::Radius { a, spot: Some(s), .. } => {
                json!({"kind": "radius", "sketch": sketch.0, "elements": [a], "along": s.along, "angle": s.angle.to_degrees()})
            }
            Constraint::Angle { a, b, spot: Some(s), .. } => {
                json!({"kind": "angle", "sketch": sketch.0, "elements": [a, b], "out": s.out, "along": s.along})
            }
            Constraint::Offset { ref pairs, at: shapecraft_doc::OffsetSpot { pair, t: Some(t), out: Some(out) }, .. } => {
                let Some(p) = pairs.get(pair as usize) else { return };
                json!({"kind": "offset", "sketch": sketch.0, "elements": [p.source, p.copy], "t": t, "out": out})
            }
            _ => return,
        };
        self.run("place_dimension", params);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use egui::{Context, Event};
    use glam::DVec2;
    use serde_json::Value;
    use shapecraft_doc::Pick;
    use shapecraft_render::StandardView;

    use super::super::in_app::{
        button, drag, frame, frame_after, look_from, middle, painted_values, screen, sketch_with, tap, tilt, watch,
    };
    use super::*;

    const PULL: Vec2 = vec2(12.0, -25.0);

    fn side(entity: u32) -> Value {
        json!({"kind": "segment", "entity": entity, "index": 0})
    }

    fn end(entity: u32, index: u32) -> Value {
        json!({"kind": "point", "entity": entity, "index": index})
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> Value {
        json!(["line", {"a": a, "b": b}])
    }

    fn keep_length(entity: u32, value: f64) -> Value {
        json!(["constrain", {"kind": "distance", "entities": [entity], "value": value}])
    }

    /// An open sketch made with these commands, seen straight from above.
    fn sketch(steps: &[Value]) -> (Workspace, Context) {
        let (mut ws, ctx) = sketch_with(steps);
        look_from(&ctx, &mut ws, StandardView::Top);
        (ws, ctx)
    }

    fn curve(ws: &Workspace, entity: u32) -> Pick {
        Pick::SketchEntity { sketch: ws.session.active_sketch.unwrap(), entity }
    }

    fn entities(ws: &Workspace) -> Vec<shapecraft_doc::SketchEntity> {
        ws.session.active_sketch().unwrap().entities.clone()
    }

    /// The open sketch's constraints with every value in its automatic place.
    fn unplaced(ws: &Workspace) -> Vec<Constraint> {
        let mut all = ws.session.active_sketch().unwrap().constraints.clone();
        for c in &mut all {
            match c {
                Constraint::Distance { spot, .. } | Constraint::PointDistance { spot, .. } => *spot = None,
                Constraint::Radius { spot, .. } => *spot = None,
                Constraint::Angle { spot, .. } => *spot = None,
                _ => {}
            }
        }
        all
    }

    fn label(ws: &Workspace, k: usize) -> MovableLabel {
        ws.movable_labels().swap_remove(k)
    }

    #[track_caller]
    fn near(got: Pos2, want: Pos2, what: &str) {
        assert!(got.distance(want) < 0.5, "{what}: {got:?} is not {want:?}");
    }

    #[test]
    fn dragging_a_value_moves_it_and_nothing_else() {
        let point = |ws: &Workspace, entity, index| Pick::SketchPoint { sketch: ws.session.active_sketch.unwrap(), entity, index };
        let rectangle = json!(["rectangle", {"corner": [-12, -8], "opposite": [12, 8]}]);
        let circle = json!(["circle", {"center": [0, 0], "radius": 14}]);
        let uprights = [line([-8.0, -6.0], [-8.0, 6.0]), line([8.0, -6.0], [8.0, 9.0])];
        let gap = |a: Value, b: Value, value: f64| json!(["constrain", {"kind": "point_distance", "value": value, "elements": [a, b]}]);
        type Picks = Box<dyn Fn(&Workspace) -> Vec<Pick>>;
        let none = || -> Picks { Box::new(|_| Vec::new()) };
        // What's drawn and kept, what's picked, and how many values show.
        let cases: Vec<(&str, Vec<Value>, Picks, usize)> = vec![
            ("kept length", vec![line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)], none(), 1),
            ("length", vec![line([-10.0, 0.0], [10.0, 0.0])], Box::new(|ws| vec![curve(ws, 0)]), 1),
            ("kept sides", vec![rectangle.clone(), keep_length(0, 24.0), keep_length(1, 16.0)], none(), 2),
            ("sides", vec![rectangle], Box::new(|ws| vec![curve(ws, 0)]), 2),
            ("kept diameter", vec![circle.clone(), json!(["constrain", {"kind": "radius", "entities": [0], "value": 14}])], none(), 1),
            ("diameter", vec![circle], Box::new(|ws| vec![curve(ws, 0)]), 1),
            ("kept points", vec![uprights[0].clone(), uprights[1].clone(), gap(end(0, 0), end(1, 0), 16.0)], none(), 1),
            ("points", uprights.to_vec(), Box::new(move |ws| vec![point(ws, 0, 0), point(ws, 1, 0)]), 1),
            ("kept point and line", vec![uprights[0].clone(), uprights[1].clone(), gap(end(0, 1), side(1), 16.0)], none(), 1),
            // (The picked line shows its own length too.)
            ("point and line", uprights.to_vec(), Box::new(move |ws| vec![point(ws, 0, 1), curve(ws, 1)]), 2),
            ("kept lines", vec![uprights[0].clone(), uprights[1].clone(), gap(side(0), side(1), 16.0)], none(), 1),
            ("lines", uprights.to_vec(), Box::new(|ws| vec![curve(ws, 0), curve(ws, 1)]), 1),
        ];
        for (name, steps, picks, count) in &cases {
            for view in ["top", "below", "turned"] {
                for k in 0..*count {
                    let what = format!("{name} {k}, {view}");
                    let (mut ws, ctx) = sketch(steps);
                    if view == "below" {
                        look_from(&ctx, &mut ws, StandardView::Bottom);
                    } else if view == "turned" {
                        ws.orbit_view(120.0, 80.0);
                    }
                    ws.session.selection = picks(&ws);
                    frame(&ctx, &mut ws, Vec::new());
                    assert_eq!(ws.movable_labels().len(), *count, "{what}");
                    let before = label(&ws, k);
                    assert_eq!(before.kept, name.starts_with("kept"), "{what}");
                    let want = {
                        let sk = ws.session.active_sketch().unwrap();
                        let to = ws.on_sketch(before.at + PULL).unwrap();
                        let placed = before.dimension.placed_at(&sk.entities, to).unwrap().placed(&sk.entities).unwrap();
                        screen(&ws, placed.label)
                    };
                    let was = (entities(&ws), unplaced(&ws), ws.session.selection.clone());
                    drag(&ctx, &mut ws, before.center, before.center + PULL);
                    assert_eq!((entities(&ws), unplaced(&ws), ws.session.selection.clone()), was, "{what}");
                    assert!(want.distance(before.at) > 5.0, "{what}");
                    near(label(&ws, k).at, want, &what);
                    assert_eq!(ws.label_spots.is_empty(), before.kept, "{what}");
                }
            }
        }
    }

    #[test]
    fn a_value_is_grabbed_where_it_is_painted() {
        let circle = json!(["circle", {"center": [0, 0], "radius": 14}]);
        let gap = json!(["constrain", {"kind": "point_distance", "value": 16, "elements": [side(0), side(1)]}]);
        let cases = [
            (vec![line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)], "20mm"),
            (vec![line([10.0, 0.0], [-10.0, 0.0]), keep_length(0, 20.0)], "20mm"),
            (vec![line([0.0, -10.0], [0.0, 10.0]), keep_length(0, 20.0)], "20mm"),
            (vec![line([0.0, 10.0], [0.0, -10.0]), keep_length(0, 20.0)], "20mm"),
            (vec![line([-8.0, -6.0], [8.0, 6.0]), keep_length(0, 20.0)], "20mm"),
            (vec![line([-8.0, 6.0], [8.0, -6.0]), keep_length(0, 20.0)], "20mm"),
            (vec![line([-8.0, -6.0], [-8.0, 6.0]), line([8.0, -6.0], [8.0, 9.0]), gap], "16mm"),
            (vec![circle, json!(["constrain", {"kind": "radius", "entities": [0], "value": 14}])], "Ø28mm"),
        ];
        for (k, (steps, text)) in cases.iter().enumerate() {
            for view in [StandardView::Top, StandardView::Bottom] {
                let (mut ws, ctx) = sketch(steps);
                look_from(&ctx, &mut ws, view);
                let label = label(&ws, 0);
                // The view cube's and the scale's texts are drawn the same way, away from the sketch.
                let shown = painted_values(&ctx, &mut ws);
                let nearest = shown.iter().min_by(|a, b| middle(a).distance(label.center).total_cmp(&middle(b).distance(label.center)));
                let Some(glyphs) = nearest else { panic!("{k} {view:?} {text}: nothing drawn") };
                let at = middle(glyphs);
                assert!(label.center.distance(at) < 3.0, "{k} {view:?}: {:?} is not {at:?}", label.center);
                assert!(glyphs.iter().all(|p| label.holds(*p)), "{k} {view:?}: its text reaches past where it is grabbed");
                // Its length as drawn, along the way it reads.
                let reach = glyphs.iter().map(|p| (*p - at).dot(label.along).abs()).fold(0.0_f32, f32::max);
                assert!((label.half.x - reach).abs() < 6.0, "{k}: {:?} {reach}", label.half);
            }
        }
    }

    /// A line kept 20 long with its value moved a quarter of the way along, 6 out, on a tilted plane seen at a slant.
    fn held_on_a_tilted_plane() -> (Workspace, Context) {
        let place = json!(["place_dimension", {"kind": "distance", "elements": [side(0)], "along": 0.25, "out": 6}]);
        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0), place]);
        tilt(&ctx, &mut ws, DVec2::ZERO);
        (ws, ctx)
    }

    /// The drawn value nearest `p`.
    fn drawn_near(ctx: &Context, ws: &mut Workspace, p: Pos2) -> Vec<Pos2> {
        let shown = painted_values(ctx, ws);
        shown.into_iter().min_by(|a, b| middle(a).distance(p).total_cmp(&middle(b).distance(p))).unwrap()
    }

    #[test]
    fn a_held_value_on_a_tilted_plane_is_drawn_in_the_plane() {
        let (mut ws, ctx) = held_on_a_tilted_plane();
        let l = label(&ws, 0);
        near(l.at, screen(&ws, DVec2::new(-5.0, 6.0)), "the value");
        let Some(DimLine::Linear(dim)) = l.line else { panic!("a length's line") };
        near(dim.dim[0], screen(&ws, DVec2::new(-10.0, 6.0)), "the line's start");
        near(dim.dim[1], screen(&ws, DVec2::new(10.0, 6.0)), "the line's end");
        // Its text is drawn there, turned and foreshortened with the plane, within where it is grabbed.
        let glyphs = drawn_near(&ctx, &mut ws, l.center);
        assert!(middle(&glyphs).distance(l.center) < 3.0, "{:?} {:?}", middle(&glyphs), l.center);
        assert!(glyphs.iter().all(|p| l.holds(*p)), "its text reaches past where it is grabbed");
        assert!(l.along.x.abs() < 0.999, "seen at a slant, the value runs aslant too: {:?}", l.along);
    }

    #[test]
    fn a_held_value_on_a_tilted_plane_opens_where_it_is_drawn() {
        let (mut ws, ctx) = held_on_a_tilted_plane();
        let place = screen(&ws, DVec2::new(-5.0, 6.0));
        let at = middle(&drawn_near(&ctx, &mut ws, place));
        assert!(at.distance(place) < 25.0, "drawn by where it was put: {at:?} {place:?}");
        tap(&ctx, &mut ws, at);
        assert!(matches!(ws.dim_edit, Some(DimEdit { entity: 0, kind: DimKind::Length, .. })), "{:?}", ws.dim_edit);
    }

    #[test]
    fn a_drag_is_one_undo() {
        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)]);
        let depth = ws.session.undo_depth();
        let mut seen = vec![label(&ws, 0).at];
        for k in 1..=2 {
            let from = label(&ws, 0).center;
            watch(&ctx, &mut ws, from, from + PULL, |ws, when| {
                if when != "release" {
                    // The first move is too short to be a drag.
                    assert_eq!(ws.label_drag.is_some(), when != "move 1", "{when}");
                    assert_eq!(ws.session.undo_depth(), depth + k - 1, "{when}");
                }
            });
            assert!(ws.label_drag.is_none());
            assert_eq!(ws.session.undo_depth(), depth + k);
            seen.push(label(&ws, 0).at);
        }
        assert!(seen[0].distance(seen[1]) > 5.0 && seen[1].distance(seen[2]) > 5.0, "{seen:?}");
        for (id, k) in [("undo", 1), ("undo", 0), ("redo", 1), ("redo", 2)] {
            ws.run(id, json!({})).unwrap();
            near(label(&ws, 0).at, seen[k], id);
        }

        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0])]);
        ws.session.selection = vec![curve(&ws, 0)];
        // Picking is a step of its own.
        frame(&ctx, &mut ws, Vec::new());
        let (depth, from) = (ws.session.undo_depth(), label(&ws, 0).center);
        drag(&ctx, &mut ws, from, from + PULL);
        assert_eq!((ws.session.undo_depth(), ws.label_spots.len()), (depth, 1));
    }

    #[test]
    fn a_press_without_a_drag_still_opens_the_value() {
        for kept in [true, false] {
            let steps = [line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)];
            let (mut ws, ctx) = sketch(if kept { &steps } else { &steps[..1] });
            if !kept {
                ws.session.selection = vec![curve(&ws, 0)];
            }
            let before = label(&ws, 0);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(before.center)]);
            frame(&ctx, &mut ws, vec![button(before.center, true)]);
            let slipped = before.center + vec2(2.0, 0.0);
            frame(&ctx, &mut ws, vec![Event::PointerMoved(slipped)]);
            frame(&ctx, &mut ws, vec![button(slipped, false)]);
            assert_eq!(ws.dim_edit, Some(before.opens), "kept {kept}");
            near(label(&ws, 0).at, before.at, "kept");
            assert!(ws.label_spots.is_empty());
        }
    }

    #[test]
    fn the_arrow_and_points_win_over_a_value() {
        // The value dragged onto the picked line's own arrow: the arrow still pushes the line.
        let (mut ws, ctx) = sketch(&[line([0.0, -10.0], [0.0, 10.0])]);
        ws.session.selection = vec![curve(&ws, 0)];
        let (arrow, out) = ws.side_handle().map(|h| (h.2, h.3)).unwrap();
        let from = label(&ws, 0).center;
        drag(&ctx, &mut ws, from, arrow);
        assert!(label(&ws, 0).holds(arrow), "the value lies on the arrow");
        let was = entities(&ws);
        drag(&ctx, &mut ws, arrow, arrow + out * 40.0);
        assert_ne!(entities(&ws), was, "the line moves");

        // A value lying on another line's end.
        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0), line([0.0, -6.0], [9.0, -12.0])]);
        let (from, point) = (label(&ws, 0).center, screen(&ws, DVec2::new(0.0, -6.0)));
        drag(&ctx, &mut ws, from, point);
        let (moved, was) = (label(&ws, 0), entities(&ws));
        assert!(moved.holds(point), "the value lies on the point");
        drag(&ctx, &mut ws, point, point + vec2(-30.0, 30.0));
        assert_ne!(entities(&ws)[1], was[1], "the point moves");
        near(label(&ws, 0).at, moved.at, "the value stays");
    }

    #[test]
    fn a_small_circle_is_still_grabbed_by_its_center_and_rim() {
        let small = || {
            let (mut ws, ctx) = sketch(&[]);
            let px = screen(&ws, DVec2::X).distance(screen(&ws, DVec2::ZERO)) as f64;
            ws.run("circle", json!({"center": [5, 3], "radius": 30.0 / px})).unwrap();
            ws.session.selection = vec![curve(&ws, 0)];
            frame(&ctx, &mut ws, Vec::new());
            (ws, ctx)
        };
        let round = |ws: &Workspace| match entities(ws)[0] {
            shapecraft_doc::SketchEntity::Circle { center, radius } => (center, radius),
            _ => panic!("no circle"),
        };
        let (mut ws, ctx) = small();
        let (center, radius) = round(&ws);
        let at = screen(&ws, center);
        drag(&ctx, &mut ws, at, at + vec2(60.0, 0.0));
        assert!(round(&ws).0.distance(center) > radius && (round(&ws).1 - radius).abs() < 1e-6, "{:?}", round(&ws));

        let (mut ws, ctx) = small();
        let rim = at - vec2(0.0, 30.0);
        drag(&ctx, &mut ws, rim, rim - vec2(0.0, 30.0));
        assert!(round(&ws).0.distance(center) < 1e-6 && round(&ws).1 > radius * 1.5, "{:?}", round(&ws));
    }

    #[test]
    fn a_value_wins_over_the_curve_under_it() {
        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0), line([-10.0, -9.0], [14.0, -9.0])]);
        let (from, on_line) = (label(&ws, 0).center, screen(&ws, DVec2::new(-3.0, -9.0)));
        drag(&ctx, &mut ws, from, on_line);
        let (moved, was) = (label(&ws, 0), entities(&ws));
        near(moved.center, on_line, "the value lies on the line");
        drag(&ctx, &mut ws, on_line, on_line + PULL);
        assert_eq!(entities(&ws), was);
        assert!(label(&ws, 0).at.distance(moved.at) > 5.0);
    }

    #[test]
    fn an_open_field_is_applied_before_another_value_moves() {
        let lines = [line([-10.0, 0.0], [10.0, 0.0]), line([-10.0, -12.0], [0.0, -12.0])];
        let (mut ws, ctx) = sketch(&[lines[0].clone(), lines[1].clone(), keep_length(0, 20.0), keep_length(1, 10.0)]);
        let first = label(&ws, 0).center;
        tap(&ctx, &mut ws, first);
        assert_eq!(ws.dim_edit, Some(label(&ws, 0).opens));
        frame(&ctx, &mut ws, vec![Event::Text("30".into())]);
        let other = label(&ws, 1);
        drag(&ctx, &mut ws, other.center, other.center + PULL);
        let shapecraft_doc::SketchEntity::Line { a, b } = entities(&ws)[0] else { panic!("no line") };
        assert!((a.distance(b) - 30.0).abs() < 1e-5, "{}", a.distance(b));
        assert_eq!(ws.dim_edit, None);
        assert!(label(&ws, 1).at.distance(other.at) > 5.0);

        // The value being typed stays, and so does its field.
        let typing = label(&ws, 1);
        tap(&ctx, &mut ws, typing.center);
        let (depth, was) = (ws.session.undo_depth(), entities(&ws));
        drag(&ctx, &mut ws, typing.center, typing.center + PULL);
        assert_eq!(ws.dim_edit, Some(typing.opens));
        near(label(&ws, 1).at, typing.at, "typing");
        assert_eq!((ws.session.undo_depth(), entities(&ws)), (depth, was));
    }

    #[test]
    fn a_drag_ends_quietly_when_its_dimension_goes() {
        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)]);
        let (from, depth, was) = (label(&ws, 0).center, ws.session.undo_depth(), entities(&ws));
        frame(&ctx, &mut ws, vec![Event::PointerMoved(from)]);
        frame(&ctx, &mut ws, vec![button(from, true)]);
        frame(&ctx, &mut ws, vec![Event::PointerMoved(from + PULL)]);
        assert!(ws.label_drag.is_some());
        ws.run("undo", json!({})).unwrap();
        for at in [from + PULL * 2.0, from + PULL * 3.0] {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
            assert!(ws.dragging_handle(), "the rest of the drag does nothing else");
        }
        frame(&ctx, &mut ws, vec![button(from + PULL * 3.0, false)]);
        assert!(ws.label_drag.is_none());
        assert!(ws.toasts.iter().all(|t| t.failure.is_none()));
        assert_eq!((ws.session.undo_depth(), entities(&ws)), (depth - 1, was));
        assert!(ws.session.selection.is_empty());
    }

    #[test]
    fn the_value_a_click_opens_is_the_one_that_moves() {
        let place =
            |entity: u32, out: f64| json!(["place_dimension", {"kind": "distance", "elements": [side(entity)], "along": 0.5, "out": out}]);
        let (mut ws, ctx) = sketch(&[
            line([-10.0, 0.0], [10.0, 0.0]),
            line([-10.0, 10.0], [10.0, 10.0]),
            keep_length(1, 20.0),
            keep_length(0, 20.0),
            place(0, 5.0),
            place(1, -5.0),
        ]);
        let was = ws.movable_labels();
        near(was[0].center, was[1].center, "both on one spot");
        tap(&ctx, &mut ws, was[0].center);
        let opened = ws.dim_edit.unwrap();
        (ws.dim_edit, ws.numeric) = (None, None);
        drag(&ctx, &mut ws, was[0].center, was[0].center + PULL);
        for (old, new) in was.iter().zip(ws.movable_labels()) {
            assert_eq!(new.at.distance(old.at) > 5.0, old.opens == opened, "{:?}", old.opens);
        }
    }

    #[test]
    fn nothing_is_hovered_while_a_value_is_dragged() {
        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)]);
        let from = label(&ws, 0).center;
        // Down across the line itself.
        watch(&ctx, &mut ws, from, from + vec2(0.0, 80.0), |ws, when| assert_eq!(ws.hover, None, "{when}"));
    }

    #[test]
    fn values_stay_put_outside_a_sketch_and_for_a_finger() {
        for finger in [false, true] {
            let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)]);
            let (from, was) = (label(&ws, 0).center, unplaced(&ws));
            ws.touch_drag = finger;
            if !finger {
                ws.run("exit_sketching", json!({})).unwrap();
            }
            watch(&ctx, &mut ws, from, from + PULL, |ws, when| assert!(ws.label_drag.is_none(), "{when}"));
            assert_eq!(ws.session.doc.sketches[0].constraints, was, "finger {finger}");
        }
    }

    /// Types `text` into the value shown at `k` and applies it with a click on nothing.
    fn type_value(ctx: &Context, ws: &mut Workspace, k: usize, text: &str) {
        let at = label(ws, k).center;
        tap(ctx, ws, at);
        assert!(ws.dim_edit.is_some(), "the value opens");
        frame(ctx, ws, vec![Event::Text(text.into())]);
        let away = screen(ws, DVec2::new(-18.0, 14.0));
        tap(ctx, ws, away);
        assert_eq!(ws.dim_edit, None);
    }

    #[test]
    fn a_picked_lines_value_goes_back_after_deselecting() {
        let (mut ws, ctx) = sketch(&[line([-10.0, 0.0], [10.0, 0.0])]);
        ws.session.selection = vec![curve(&ws, 0)];
        let auto = label(&ws, 0);
        drag(&ctx, &mut ws, auto.center, auto.center + PULL);
        assert!(label(&ws, 0).at.distance(auto.at) > 5.0);
        ws.session.selection.clear();
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.label_spots.is_empty());
        ws.session.selection = vec![curve(&ws, 0)];
        frame(&ctx, &mut ws, Vec::new());
        near(label(&ws, 0).at, auto.at, "automatic again");
    }

    #[test]
    fn a_moved_value_stays_while_its_shape_is_dragged() {
        let (mut ws, ctx) = sketch(&[json!(["circle", {"center": [0, 0], "radius": 10}])]);
        ws.just_drawn = vec![curve(&ws, 0)];
        frame(&ctx, &mut ws, Vec::new());
        let from = label(&ws, 0).center;
        drag(&ctx, &mut ws, from, from + PULL);
        let was = ws.label_spots.clone();
        assert_eq!(was.len(), 1);
        let rim = screen(&ws, DVec2::new(-10.0, 0.0));
        let out = screen(&ws, DVec2::new(-13.0, 0.0));
        drag(&ctx, &mut ws, rim, out);
        let shapecraft_doc::SketchEntity::Circle { radius, .. } = entities(&ws)[0] else { panic!("no circle") };
        assert!(radius > 11.0, "{radius}");
        assert_eq!(ws.label_spots, was);
    }

    #[test]
    fn a_rectangles_value_goes_back_when_drawn_along_another_side() {
        let (mut ws, ctx) = sketch(&[json!(["rectangle", {"corner": [-12, -8], "opposite": [12, 8]}])]);
        let width = |ws: &Workspace| ws.movable_labels().into_iter().find(|l| l.opens.kind == DimKind::Width).unwrap();
        let pick = |ws: &mut Workspace, y: f64| {
            let level = |e: &shapecraft_doc::SketchEntity| matches!(e, shapecraft_doc::SketchEntity::Line { a, b } if a.y == y && b.y == y);
            let k = entities(ws).iter().position(level).unwrap();
            ws.session.selection = vec![curve(ws, k as u32)];
            frame(&ctx, ws, Vec::new());
        };
        pick(&mut ws, 8.0);
        let auto = width(&ws).at;
        pick(&mut ws, -8.0);
        let from = width(&ws).center;
        drag(&ctx, &mut ws, from, from + PULL);
        assert_eq!(ws.label_spots.len(), 1);
        pick(&mut ws, 8.0);
        near(width(&ws).at, auto, "along the top");
        assert!(ws.label_spots.is_empty());
    }

    #[test]
    fn a_typed_value_stays_where_it_was_moved() {
        let uprights = [line([-8.0, -6.0], [-8.0, 6.0]), line([8.0, -6.0], [8.0, 9.0])];
        for (steps, picks, text) in [
            (vec![line([-10.0, 0.0], [10.0, 0.0])], vec![0], "24"),
            (uprights.to_vec(), vec![0, 1], "12"),
            (uprights.to_vec(), vec![1, 0], "12"),
        ] {
            let (mut ws, ctx) = sketch(&steps);
            ws.session.selection = picks.iter().map(|&e| curve(&ws, e)).collect();
            frame(&ctx, &mut ws, Vec::new());
            let (was, kept) = (entities(&ws), unplaced(&ws));
            let from = label(&ws, 0).center;
            drag(&ctx, &mut ws, from, from + PULL);
            let [(_, moved)] = &ws.label_spots[..] else { panic!("{:?}", ws.label_spots) };
            let moved = moved.placed(&was).unwrap();
            let depth = ws.session.undo_depth();
            type_value(&ctx, &mut ws, 0, text);
            assert_ne!(entities(&ws), was, "{picks:?}");
            let sk = ws.session.active_sketch().unwrap();
            let placed: Vec<_> = sk.constraints.iter().filter_map(|c| c.placed(&sk.entities)).collect();
            let [placed] = &placed[..] else { panic!("{picks:?}: {:?}", sk.constraints) };
            // As far from what it measures as before.
            assert!((placed.label.y - moved.label.y).abs() < 1e-6, "{picks:?}: {placed:?} {moved:?}");
            // The size and its place are one step; clearing the selection is the other.
            while ws.session.undo_depth() > depth {
                ws.run("undo", json!({})).unwrap();
                if unplaced(&ws) == kept {
                    break;
                }
                let sk = ws.session.active_sketch().unwrap();
                assert!(sk.constraints.iter().any(|c| c.placed(&sk.entities).is_some()), "{picks:?}: never kept without its place");
            }
            assert_eq!((entities(&ws), unplaced(&ws)), (was, kept), "{picks:?}");
        }
    }

    #[test]
    /// A free circle's value moved, then a size typed on it: the size is kept, with the value where it was moved.
    fn a_free_circles_typed_size_is_kept_where_its_value_was_moved() {
        let (mut ws, ctx) = sketch(&[json!(["circle", {"center": [3, 2], "radius": 10}])]);
        ws.session.selection = vec![curve(&ws, 0)];
        frame(&ctx, &mut ws, Vec::new());
        let from = label(&ws, 0).center;
        drag(&ctx, &mut ws, from, from + PULL);
        tap(&ctx, &mut ws, from + PULL);
        frame(&ctx, &mut ws, vec![Event::Text("24".into())]);
        ws.commit_dim_edit();
        frame(&ctx, &mut ws, Vec::new());
        assert!(matches!(entities(&ws)[0], shapecraft_doc::SketchEntity::Circle { radius, .. } if (radius - 12.0).abs() < 1e-9));
        let cs = &ws.session.active_sketch().unwrap().constraints;
        assert!(
            matches!(cs[..], [Constraint::Radius { value, spot: Some(_), .. }] if (value - 12.0).abs() < 1e-9),
            "kept, with its place: {cs:?}"
        );
        assert!(ws.label_spots.is_empty(), "the place went with the dimension");
        assert!(label(&ws, 0).at.distance(from) > 5.0);
    }

    #[test]
    fn of_two_half_covered_values_the_one_a_click_opens_moves() {
        let place = |entity: u32, along: f64, out: f64| json!(["place_dimension", {"kind": "distance", "elements": [side(entity)], "along": along, "out": out}]);
        for alongs in [[0.45, 0.5], [0.5, 0.45]] {
            let (mut ws, ctx) = sketch(&[
                line([-20.0, 0.0], [20.0, 0.0]),
                line([-20.0, 10.0], [20.0, 10.0]),
                keep_length(0, 40.0),
                keep_length(1, 40.0),
                place(0, alongs[0], 5.0),
                place(1, alongs[1], -5.0),
            ]);
            let was = ws.movable_labels();
            // On both texts, where a click opens one of them.
            let c = was[0].center;
            let on_both = (-400..=400).map(|k| c + vec2(k as f32 / 8.0, 0.0)).filter(|p| was.iter().all(|l| l.holds(*p)));
            let p = on_both.into_iter().find(|p| ws.value_at(&ctx, *p).is_some());
            let Some(p) = p else { panic!("{:?} {:?}", was[0].at, was[1].at) };
            tap(&ctx, &mut ws, p);
            let opened = ws.dim_edit.unwrap();
            (ws.dim_edit, ws.numeric) = (None, None);
            drag(&ctx, &mut ws, p, p + PULL);
            for (old, new) in was.iter().zip(ws.movable_labels()) {
                assert_eq!(new.at.distance(old.at) > 5.0, old.opens == opened, "{alongs:?} {:?}", old.opens);
            }
        }
    }

    /// Held long enough to count as a drag, a press that stays where it is moves nothing.
    #[test]
    fn a_value_held_still_is_not_moved() {
        for (kept, slip) in [(true, 0.0), (true, 3.0), (false, 0.0), (false, 3.0)] {
            let steps = [line([-10.0, 0.0], [10.0, 0.0]), keep_length(0, 20.0)];
            let (mut ws, ctx) = sketch(if kept { &steps } else { &steps[..1] });
            if !kept {
                ws.session.selection = vec![curve(&ws, 0)];
            }
            frame(&ctx, &mut ws, Vec::new());
            let (before, depth) = (label(&ws, 0), ws.session.undo_depth());
            let constraints = ws.session.active_sketch().unwrap().constraints.clone();
            frame(&ctx, &mut ws, vec![Event::PointerMoved(before.center)]);
            frame(&ctx, &mut ws, vec![button(before.center, true)]);
            let at = before.center + vec2(0.0, slip);
            frame_after(&ctx, &mut ws, vec![Event::PointerMoved(at)], 1.0);
            frame_after(&ctx, &mut ws, Vec::new(), 1.0);
            assert!(ws.label_drag.is_some(), "held long enough to be a drag");
            near(label(&ws, 0).at, before.at, "while held");
            frame(&ctx, &mut ws, vec![button(at, false)]);
            assert_eq!(ws.session.active_sketch().unwrap().constraints, constraints, "{kept} {slip}");
            assert_eq!((ws.session.undo_depth(), ws.label_spots.len()), (depth, 0), "{kept} {slip}");
        }
    }

    /// Too small to be drawn, or seen end-on, a value still shows for what is picked: its place waits.
    #[test]
    fn a_picked_shapes_value_keeps_its_place_however_the_view_turns() {
        let point = |ws: &Workspace, entity, index| Pick::SketchPoint { sketch: ws.session.active_sketch.unwrap(), entity, index };
        let uprights = [line([-8.0, -6.0], [-8.0, 6.0]), line([8.0, -6.0], [8.0, 9.0])];
        type Picks = Box<dyn Fn(&Workspace) -> Vec<Pick>>;
        let cases: Vec<(&str, Vec<Value>, Picks)> = vec![
            ("length", vec![line([-10.0, 0.0], [10.0, 0.0])], Box::new(|ws| vec![curve(ws, 0)])),
            ("diameter", vec![json!(["circle", {"center": [0, 0], "radius": 9}])], Box::new(|ws| vec![curve(ws, 0)])),
            ("sides", vec![json!(["rectangle", {"corner": [-12, -8], "opposite": [12, 8]}])], Box::new(|ws| vec![curve(ws, 0)])),
            ("points", uprights.to_vec(), Box::new(move |ws| vec![point(ws, 0, 0), point(ws, 1, 0)])),
            ("lines", uprights.to_vec(), Box::new(|ws| vec![curve(ws, 0), curve(ws, 1)])),
        ];
        for (name, steps, picks) in &cases {
            let (mut ws, ctx) = sketch(steps);
            ws.session.selection = picks(&ws);
            frame(&ctx, &mut ws, Vec::new());
            for k in 0..ws.movable_labels().len() {
                let from = label(&ws, k).center;
                drag(&ctx, &mut ws, from, from + PULL);
            }
            let (was, at, size) = (ws.label_spots.clone(), label(&ws, 0).at, ws.size());
            assert!(!was.is_empty(), "{name}");
            let near_by = ws.camera.clone();
            for _ in 0..6 {
                ws.camera.zoom_at(5.0, size / 2.0, size);
            }
            assert!(ws.movable_labels().is_empty(), "{name}: too small to draw");
            frame(&ctx, &mut ws, Vec::new());
            ws.camera = near_by;
            assert_eq!(ws.label_spots, was, "{name}: zoomed out");
            for view in [StandardView::Front, StandardView::Right] {
                look_from(&ctx, &mut ws, view);
                look_from(&ctx, &mut ws, StandardView::Top);
                assert_eq!(ws.label_spots, was, "{name}: {view:?}");
            }
            near(label(&ws, 0).at, at, name);
        }
    }
}
