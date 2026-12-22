//! Sketch dimensions: the driving ones, angles, point distances and the selected elements' labels, where each
//! sits on screen, and applying a typed value.

use egui::{Color32, Pos2, Stroke};
use glam::DVec2;
use serde_json::json;
use shapecraft_doc::constraints::{Element, PlacedArc, keeps_gap, residuals, segment_of};
use shapecraft_doc::{Along, Constraint, ItemId, Pick, PlacedDimension, Sketch, SketchEntity, SketchPlane, format_length};

use super::dimension_plane::{LinearDim, PlaneArc, PlaneLabel, PlaneProjection, PlaneSpan, SpanStyle};
use super::paint::{
    angle_dim, clear_of_rim, hit_linear, hit_span, hit_type, paint_offset_leads, paint_plane_arc, paint_plane_arrow, paint_span,
    plain_dimension_galley, plane_label, sized_dimension_galley, sketch_dimension, value_field,
};
use crate::workspace::Workspace;
use crate::workspace::tools::Tool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DimKind {
    Width,
    Height,
    Length,
    Radius,
    Diameter,
    EllipseX,
    EllipseY,
    /// How many sides a polygon has.
    Sides,
    /// Between two lines meeting at a corner (`DimEdit::other` is the second line).
    Angle,
    /// From a point to another point or to a line, or between two parallel lines (`DimEdit::pair`).
    PointDistance,
    /// A whole offset, from a curve to its copy (`DimEdit::pair`).
    Offset,
    /// A picked arc's sweep. It only names the value, to move it: a click opens nothing.
    Sweep,
}

impl DimKind {
    /// What its field takes.
    pub fn typed(self) -> shapecraft_doc::VarKind {
        match self {
            DimKind::Angle => shapecraft_doc::VarKind::Angle,
            DimKind::Sides => shapecraft_doc::VarKind::Number,
            _ => shapecraft_doc::VarKind::Length,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DimEdit {
    pub sketch: shapecraft_doc::ItemId,
    pub entity: u32,
    pub kind: DimKind,
    pub other: Option<u32>,
    /// A point distance's two elements (the one that stays first), or an offset's curve and copy.
    pub pair: Option<(Element, Element)>,
}

/// Whether the value being typed shows in `d`'s field. An angle's edit names its first line, and a polygon's sides
/// edit the polygon, but their fields are drawn on the angle and on the sides label.
fn takes_typed_value(edit: &DimEdit, d: &Dim) -> bool {
    !matches!(edit.kind, DimKind::Angle | DimKind::Sides) && edit.sketch == d.sketch && edit.entity == d.entity
}

pub struct Dim {
    pub sketch: shapecraft_doc::ItemId,
    pub entity: u32,
    pub kind: DimKind,
    pub value: f64,
    pub label: Pos2,
    pub(super) line: DimLine,
    pub prefix: &'static str,
    /// The dimension it is, or would be if it were kept (its value not filled in), where its value can be moved.
    pub dimension: Option<Constraint>,
}

#[derive(Clone, Copy)]
pub(super) enum DimLine {
    Linear(LinearDim),
    Span(PlaneSpan),
}

/// A distance from a point, or between two parallel lines, on screen: its two ends, where the dimension line runs, and
/// its value's spot.
pub(in crate::workspace) struct PointDim {
    pub sketch: ItemId,
    pub a: Element,
    pub b: Element,
    pub value: f64,
    pub(super) linear: LinearDim,
    /// Shown for the picked elements, not kept yet.
    pub live: bool,
}

/// An offset's one dimension on screen: the curve and the copy it runs between, its end on each, and its value's spot.
pub(in crate::workspace) struct OffsetDim {
    pub sketch: ItemId,
    /// The offset (its value is the one shown).
    pub dimension: Constraint,
    pub pair: (Element, Element),
    pub value: f64,
    pub(super) span: PlaneSpan,
    /// Once moved past a curve's end: from that end to the dimension line.
    pub(super) leads: [Option<OffsetLead>; 2],
}

/// How a moved offset's dimension line is reached from a curve's end: round an arc's curve carried on, or straight on
/// from a line's.
#[derive(Clone, Copy)]
pub(super) enum OffsetLead {
    Round(PlaneArc),
    Straight([DVec2; 2]),
}

/// A sweep's value: its degrees, without trailing zeros.
pub(super) fn sweep_text(sweep: f64) -> String {
    let mut text = format!("{:.4}", sweep.abs().to_degrees());
    while text.contains('.') && (text.ends_with('0') || text.ends_with('.')) {
        text.pop();
    }
    text.push('°');
    text
}

/// The short way round `center` from `from` to `to`, at `from`'s distance: never more than half a turn.
fn arc_between(center: DVec2, from: DVec2, to: DVec2) -> PlaneArc {
    use std::f64::consts::{PI, TAU};
    let start = (from - center).to_angle();
    let sweep = ((to - center).to_angle() - start + PI).rem_euclid(TAU) - PI;
    PlaneArc { center, start, sweep, radius: from.distance(center) }
}

pub(super) const ANGLE_RADIUS: f32 = 50.0;

/// An angle dimension between two lines on screen: the corner, the unit directions of the two lines from it, and
/// where its value sits.
pub(in crate::workspace) struct AngleDim {
    pub sketch: ItemId,
    pub first: u32,
    pub second: u32,
    pub degrees: f64,
    pub(super) plane: SketchPlane,
    pub(super) arc: PlaneArc,
    pub(super) path: Vec<Pos2>,
    pub(super) text: PlaneLabel,
    pub label: Pos2,
    /// From the end of each side that stops short of the corner, to the corner.
    pub(super) leads: [Option<[Pos2; 2]>; 2],
    /// Where the arrows sit: the directions of the two sides (carried on past the corner in the opposite angle).
    pub(super) sides: [f64; 2],
    /// In the angle opposite: between the sides' continuations past the corner.
    pub opposite: bool,
}

fn model_arc(a: DVec2, mid: DVec2, b: DVec2) -> Option<PlaneArc> {
    let (center, radius) = shapecraft_doc::circle_through(a, mid, b)?;
    let start = (a - center).to_angle();
    let ccw = |p: DVec2| ((p - center).to_angle() - start).rem_euclid(std::f64::consts::TAU);
    let sweep = ccw(b);
    let sweep = if ccw(mid) <= sweep { sweep } else { sweep - std::f64::consts::TAU };
    Some(PlaneArc { center, radius, start, sweep })
}

impl Workspace {
    /// The arc's sweep on a dimension arc ~45 px outside it (boxed while live, typing opens the field) and its
    /// radius: dashed spokes with "R …" while the end still moves, else an "R …" leader to the curve.
    pub(super) fn paint_arc_dims(
        &self,
        painter: &egui::Painter,
        pl: &SketchPlane,
        a: DVec2,
        mid: DVec2,
        b: DVec2,
        spokes: bool,
        typed: Option<&str>,
        live: bool,
        radius: Option<Option<&str>>,
    ) {
        let Some(geometry) = model_arc(a, mid, b) else { return };
        let Some(projection) = PlaneProjection::new(self, *pl, geometry.center) else { return };
        let off = projection.mm_per_point * 45.0;
        let arc = PlaneArc { radius: geometry.radius + off, ..geometry };
        let Some(path) = arc.project(&projection, 48) else { return };
        let white = Color32::WHITE;
        for t in [0.0, 1.0] {
            let extension = PlaneArc { radius: geometry.radius + off * 1.12, ..geometry };
            if let (Some(p), Some(q)) = (projection.project(geometry.at(t)), projection.project(extension.at(t))) {
                painter.line_segment([p, q], Stroke::new(1.0, white));
            }
        }
        paint_plane_arc(painter, &projection, arc, path);
        let label = arc.label(if live { 0.0 } else { projection.mm_per_point * 9.0 });
        if let Some(t) = typed {
            if let Some(at) = projection.project(label.anchor) {
                value_field(painter, at, t);
            }
        } else {
            plane_label(painter, &projection, label, plain_dimension_galley(painter, &sweep_text(geometry.sweep)), live, false);
        }

        let rtext = format!("R {}", format_length(geometry.radius, self.session.doc.units));
        if spokes {
            if let Some(sc) = projection.project(geometry.center) {
                for p in [a, b] {
                    if let Some(sp) = projection.project(p) {
                        painter.add(egui::Shape::dashed_line(&[sc, sp], Stroke::new(1.0, white.gamma_multiply(0.8)), 4.0, 3.0));
                    }
                }
                paint_plane_arrow(painter, &projection, b, geometry.center - b);
                let text = PlaneLabel { anchor: geometry.center.midpoint(b), along: (b - geometry.center).normalize_or_zero() };
                if let Some(text) = projection.lifted_label(text, 10.0) {
                    plane_label(painter, &projection, text, sized_dimension_galley(painter, &rtext), false, false);
                }
            }
        } else if let Some(field) = radius
            && let Some(span) = self.arc_leader(*pl, geometry, rtext.chars().count())
        {
            paint_span(self, painter, span, &rtext, field, false);
        }
    }

    /// A picked arc's sweep, where its value was moved or else where it shows unmoved.
    pub(super) fn paint_picked_sweep(
        &self,
        painter: &egui::Painter,
        pl: &SketchPlane,
        (a, mid, b): (DVec2, DVec2, DVec2),
        moved: Option<&PlacedArc>,
    ) {
        let Some(pa) = moved else {
            self.paint_arc_dims(painter, pl, a, mid, b, false, None, false, None);
            return;
        };
        let (Some(geometry), Some(projection)) = (model_arc(a, mid, b), PlaneProjection::new(self, *pl, pa.center)) else { return };
        // The dimension arc runs just inside the value, on past a side to it; extension lines lead out (or in) to it
        // from the arc's ends, and its arrows stay on them.
        let mm = projection.mm_per_point;
        let rr = (pa.radius - 9.0 * mm).max(6.0 * mm);
        let beyond = if rr >= geometry.radius { rr + 5.0 * mm } else { rr - 5.0 * mm };
        let white = Stroke::new(1.0, Color32::WHITE);
        let at = |t: f64, r: f64| pa.center + DVec2::from_angle(t) * r;
        for side in pa.sides {
            if let (Some(p), Some(q)) = (projection.project(at(side, geometry.radius)), projection.project(at(side, beyond))) {
                painter.line_segment([p, q], white);
            }
        }
        if let Some(path) = (PlaneArc { center: pa.center, start: pa.start, sweep: pa.sweep, radius: rr }).project(&projection, 48) {
            painter.add(egui::Shape::line(path, white));
        }
        let turn = (pa.sides[1] - pa.sides[0]).signum();
        for (side, sign) in [(pa.sides[0], 1.0), (pa.sides[1], -1.0)] {
            paint_plane_arrow(painter, &projection, at(side, rr), DVec2::from_angle(side).perp() * (turn * sign));
        }
        if let Some(label) = self.sweep_label(pl, (a, mid, b), Some(pa)) {
            plane_label(painter, &projection, label, plain_dimension_galley(painter, &sweep_text(pa.sides[1] - pa.sides[0])), false, false);
        }
    }

    /// A picked arc's sweep value as drawn: unmoved, just outside the middle of its dimension arc 45 points out; moved,
    /// where it was put.
    pub(super) fn sweep_label(
        &self,
        pl: &SketchPlane,
        (a, mid, b): (DVec2, DVec2, DVec2),
        moved: Option<&PlacedArc>,
    ) -> Option<PlaneLabel> {
        if let Some(pa) = moved {
            return Some(PlaneLabel { anchor: pa.label, along: (pa.label - pa.center).normalize_or_zero().perp() });
        }
        let geometry = model_arc(a, mid, b)?;
        let mm = PlaneProjection::new(self, *pl, geometry.center)?.mm_per_point;
        Some(PlaneArc { radius: geometry.radius + mm * 45.0, ..geometry }.label(mm * 9.0))
    }

    fn arc_leader(&self, plane: SketchPlane, geometry: PlaneArc, chars: usize) -> Option<PlaneSpan> {
        PlaneSpan::new(self, plane, [geometry.center, geometry.at(0.08)], SpanStyle::ArcLeader, chars)
    }

    fn circle_dim(&self, sketch: &Sketch, entity: u32, center: DVec2, radius: f64) -> Option<Dim> {
        let rim = DVec2::new(0.82, -0.57).normalize() * radius;
        let (kind, value, prefix, style, model) = if self.settings.circular_annotations == "Always Radius" {
            (DimKind::Radius, radius, "R ", SpanStyle::Radius, [center, center + rim])
        } else {
            (DimKind::Diameter, radius * 2.0, "Ø ", SpanStyle::Diameter, [center - rim, center + rim])
        };
        let span = PlaneSpan::new(self, sketch.plane, model, style, 0)?;
        let dimension = (kind == DimKind::Diameter).then_some(Constraint::Radius { a: Element::Curve { entity }, value: 0.0, spot: None });
        Some(Dim { sketch: sketch.id, entity, kind, value, label: span.label, line: DimLine::Span(span), prefix, dimension })
    }

    /// A polygon's radius, pointing in from outside at its first corner, or (its Radius Type "inner") at the middle of the
    /// side after it, with its "Type" between the arrow and the value (#169).
    fn polygon_dim(&self, sketch: &Sketch, entity: u32, kept: Option<&Constraint>) -> Option<Dim> {
        let SketchEntity::Polygon { center, radius, sides, angle, inner } = sketch.entities.get(entity as usize)? else { return None };
        let value = radius * SketchEntity::polygon_measure(*sides, *inner);
        let turn = if *inner { std::f64::consts::PI / f64::from((*sides).max(3)) } else { 0.0 };
        let prefix = if *inner { "r " } else { "R " };
        let chars = format!("{prefix}{}", format_length(value, self.session.doc.units)).chars().count();
        let ends = [*center, *center + DVec2::from_angle(*angle + turn) * value];
        let span = PlaneSpan::new(self, sketch.plane, ends, SpanStyle::Polygon, chars)?;
        Some(Dim {
            sketch: sketch.id,
            entity,
            kind: DimKind::Radius,
            value,
            label: span.label,
            line: DimLine::Span(span),
            prefix,
            dimension: kept.cloned(),
        })
    }

    /// The polygon whose "Type" is under the pointer.
    pub(super) fn polygon_type_at(&self, painter: &egui::Painter, cursor: Pos2) -> Option<(ItemId, u32)> {
        if self.dimensions_chaining() {
            return None;
        }
        let shown = self.driving_dims().0.into_iter().chain(self.shown_entity_dims());
        shown.into_iter().find_map(|d| match d.line {
            DimLine::Span(span) if hit_type(self, painter, span, cursor) => Some((d.sketch, d.entity)),
            _ => None,
        })
    }

    /// Where `dimension` is drawn if its value was moved: by the drag under way, kept with it, or only while it shows.
    pub(super) fn moved(&self, sk: &Sketch, dimension: &Constraint) -> Option<PlacedDimension> {
        if let Some(drag) = self.label_drag.as_ref().filter(|d| !d.idle && d.sketch == sk.id && d.dimension.same_dimension(dimension))
            && let Some(at) = drag.dimension.placed(&sk.entities)
        {
            return Some(at);
        }
        dimension.placed(&sk.entities).or_else(|| {
            let spot = self.label_spots.iter().find(|(id, c)| *id == sk.id && c.same_dimension(dimension))?;
            spot.1.placed(&sk.entities)
        })
    }

    /// Where a moved angle is drawn: while dragged, as it was moved, or as one shown for picked lines was left.
    pub(super) fn moved_arc(&self, sk: &Sketch, dimension: &Constraint) -> Option<shapecraft_doc::constraints::PlacedArc> {
        if let Some(drag) = self.label_drag.as_ref().filter(|d| !d.idle && d.sketch == sk.id && d.dimension.same_dimension(dimension))
            && let Some(at) = drag.dimension.placed_arc(&sk.entities)
        {
            return Some(at);
        }
        dimension.placed_arc(&sk.entities).or_else(|| {
            let spot = self.label_spots.iter().find(|(id, c)| *id == sk.id && c.same_dimension(dimension))?;
            spot.1.placed_arc(&sk.entities)
        })
    }

    /// A moved length or distance in its sketch's plane. The text keeps off the extension lines: wholly past one, or
    /// between them (in the middle where it doesn't fit).
    pub(super) fn moved_line(&self, sk: &Sketch, dimension: &Constraint) -> Option<LinearDim> {
        if matches!(dimension, Constraint::Radius { .. }) {
            return None;
        }
        let at = self.moved(sk, dimension)?;
        let [p, q] = at.line;
        let projection = PlaneProjection::new(self, sk.plane, at.label).or_else(|| PlaneProjection::new(self, sk.plane, p.midpoint(q)))?;
        // Mono 12 px: about 7.2 points a character. With a little room beside it.
        let half = (format_length(p.distance(q), self.session.doc.units).chars().count() as f64 * 3.6 + 5.0) * projection.mm_per_point;
        let (length, u) = (p.distance(q), (q - p).try_normalize()?);
        let along = (at.label - p).dot(u);
        let clear = if along < 0.0 {
            along.min(-half)
        } else if along > length {
            along.max(length + half)
        } else {
            let end = half.min(length / 2.0);
            along.max(end).min(length - end)
        };
        projection.linear_at(at.ends, at.line, p + u * clear)
    }

    /// A moved diameter in its sketch's plane, its value clear of the arrowheads however far the view is zoomed.
    pub(super) fn moved_span(&self, sk: &Sketch, dimension: &Constraint) -> Option<PlaneSpan> {
        let Constraint::Radius { a, .. } = dimension else { return None };
        let at = self.moved(sk, dimension)?;
        let (_, radius) = shapecraft_doc::constraints::curve(sk.entities.get(a.entity() as usize)?)?;
        let mut span = PlaneSpan::new(self, sk.plane, at.line, SpanStyle::Diameter, 0)?;
        let projection = PlaneProjection::new(self, sk.plane, span.text.anchor)?;
        let mm = projection.mm_per_point;
        let [p, q] = at.line;
        let (center, u) = (p.midpoint(q), (q - p).try_normalize()?);
        let half = self.diameter_text(radius).chars().count() as f32 * 3.6 + 5.0;
        let (r, wanted) = ((p.distance(q) / 2.0 / mm) as f32, ((at.label - center).dot(u) / mm) as f32);
        let anchor = center + u * f64::from(clear_of_rim(r, wanted, half)) * mm;
        (span.text.anchor, span.label) = (anchor, projection.project(anchor)?);
        Some(span)
    }

    /// `line` where `dimension` was moved, if it was.
    fn moved_to(&self, sk: &Sketch, dimension: &Constraint, line: &mut DimLine) {
        match line {
            DimLine::Linear(l) => *l = self.moved_line(sk, dimension).unwrap_or(*l),
            DimLine::Span(s) if s.style == SpanStyle::Diameter => *s = self.moved_span(sk, dimension).unwrap_or(*s),
            DimLine::Span(s) if s.style == SpanStyle::Leader || s.style == SpanStyle::ArcLeader => {
                *s = self.moved_leader(sk, dimension).unwrap_or(*s);
            }
            DimLine::Span(_) => {}
        }
    }

    /// An arc's radius where its value was moved (see [`Self::moved`]).
    pub(super) fn moved_leader(&self, sk: &Sketch, dimension: &Constraint) -> Option<PlaneSpan> {
        let Constraint::Radius { a, .. } = dimension else { return None };
        let Some(SketchEntity::Arc { a: p, mid, b }) = sk.entities.get(a.entity() as usize) else { return None };
        let (center, _) = shapecraft_doc::circle_through(*p, *mid, *b)?;
        self.leader_span(sk.plane, center, &self.moved(sk, dimension)?)
    }

    /// A radius on the leader `at` round `center`, with the thin arc from its rim point to the end of the curve.
    pub(super) fn leader_span(&self, plane: SketchPlane, center: DVec2, at: &PlacedDimension) -> Option<PlaneSpan> {
        let projection = PlaneProjection::new(self, plane, at.label)?;
        // A value dropped on or near the rim leaves no line to draw from it: the line then starts at the center.
        let mut line = at.line;
        if projection.project(line[0])?.distance(projection.project(line[1])?) < 12.0 {
            line[0] = center;
        }
        let mut span = PlaneSpan::new(self, plane, line, SpanStyle::Moved, 0)?;
        (span.text.anchor, span.label) = (at.label, projection.project(at.label)?);
        let [rim, end] = at.ends;
        if rim.distance(end) > 1e-9 {
            span.arc = Some(arc_between(center, rim, end));
        }
        Some(span)
    }

    /// Makes room for a kept dimension's lock while it shows: a length's value steps back along its line, a
    /// diameter's line stops short beyond its value.
    pub(super) fn room_for_lock(&self, line: &mut DimLine) {
        match line {
            DimLine::Linear(l) => {
                if let Some(projection) = PlaneProjection::new(self, l.plane, l.model_label)
                    && let Some(reading) = projection.reading(l.plane_label())
                {
                    let at = l.model_label - reading * (10.0 * projection.mm_per_point);
                    if let Some(on_screen) = projection.project(at) {
                        (l.model_label, l.label) = (at, on_screen);
                    }
                }
            }
            // An offset's value steps back along its line as a length's does.
            DimLine::Span(s) if s.style == SpanStyle::Offset => {
                if let Some(projection) = PlaneProjection::new(self, s.plane, s.text.anchor)
                    && let Some(reading) = projection.reading(s.text)
                {
                    let at = s.text.anchor - reading * (10.0 * projection.mm_per_point);
                    if let Some(on_screen) = projection.project(at) {
                        (s.text.anchor, s.label) = (at, on_screen);
                    }
                }
            }
            DimLine::Span(s) => s.room = 20.0,
        }
    }

    /// Where a value `size` points big is drawn on `line`, as its text's corners on screen.
    pub(super) fn value_quad(&self, line: &DimLine, size: egui::Vec2) -> Option<[Pos2; 4]> {
        match *line {
            DimLine::Linear(l) => super::paint::linear_quad(self, l, size),
            DimLine::Span(s) => super::paint::span_quad(self, s, size),
        }
    }

    fn diameter_text(&self, radius: f64) -> String {
        format!("Ø {}", format_length(radius * 2.0, self.session.doc.units))
    }

    /// A sketch's locked dimension is drawn: always with Always Show Dimensions on; otherwise only in the open sketch,
    /// when one of its elements is picked (for a rectangle, any of its sides or corners), it is the picked constraint,
    /// or its value is being typed or dragged.
    pub(super) fn shows_locked(&self, sketch: ItemId, dimension: &Constraint) -> bool {
        if self.settings.always_show_dimensions {
            return true;
        }
        let Some(sk) = self.session.active_sketch().filter(|sk| sk.id == sketch) else { return false };
        let elements = dimension.elements();
        let curves: Vec<u32> = self
            .session
            .selection
            .iter()
            .filter_map(|p| match *p {
                Pick::SketchEntity { sketch: s, entity } if s == sketch => Some(entity),
                _ => None,
            })
            .collect();
        let points: Vec<Element> = self.session.selection.iter().filter_map(|p| p.point_element(sk)).collect();
        let picked = |el: &Element| {
            points.contains(el)
                || curves.contains(&el.entity())
                || shapecraft_doc::rectangle_loop(&sk.entities, el.entity())
                    .is_some_and(|lp| curves.iter().copied().chain(points.iter().map(|p| p.entity())).any(|e| lp.contains(&e)))
        };
        elements.iter().any(picked)
            || self.selected_constraint.is_some_and(|(s, i)| s == sketch && sk.constraints.get(i) == Some(dimension))
            || self.dim_edit.is_some_and(|e| {
                e.sketch == sketch
                    && (elements.iter().any(|el| el.entity() == e.entity)
                        || e.pair.is_some_and(|(x, y)| elements.contains(&x) && elements.contains(&y)))
            })
            || self.label_drag.as_ref().is_some_and(|d| d.sketch == sketch && d.dimension.same_dimension(dimension))
    }

    /// The sketches' driving dimensions as drawn, where they were moved or else in their automatic places: a line's on
    /// its left of start→end 45 px out, a rectangle side's 70 px outside it, a circle's as a diameter across. Also
    /// every element that has one (with a rectangle's side, the one across from it).
    pub(super) fn driving_dims(&self) -> (Vec<Dim>, Vec<(ItemId, u32)>) {
        let (mut dims, mut has) = (Vec::new(), Vec::new());
        for sk in self.session.doc.sketches.iter().filter(|s| {
            s.visible
                && self.session.doc.item_shown(s.id)
                && (self.session.active_sketch.is_none() || self.session.active_sketch == Some(s.id))
        }) {
            for c in &sk.constraints {
                let before = dims.len();
                match *c {
                    shapecraft_doc::Constraint::Distance { a, value, along, .. } => {
                        let entity = a.entity();
                        has.push((sk.id, entity));
                        let rect = shapecraft_doc::rectangle_loop(&sk.entities, entity).and_then(|lp| {
                            has.push((sk.id, lp[2]));
                            shapecraft_doc::rectangle_frame(&sk.entities, lp)
                        });
                        let Some(SketchEntity::Line { a: p, b: q }) = sk.entities.get(entity as usize) else { continue };
                        let ends = [*p, *q];
                        let mid = p.midpoint(*q);
                        let Some(projection) = PlaneProjection::new(self, sk.plane, mid) else { continue };
                        let off = 45.0 * projection.mm_per_point;
                        let geometry = match along {
                            shapecraft_doc::Along::Absolute => {
                                let offset = if let Some(f) = rect {
                                    let center = f.origin + (f.u * f.width + f.v * f.height) / 2.0;
                                    (mid - center).try_normalize().map(|n| n * 70.0 * projection.mm_per_point)
                                } else {
                                    projection.side(ends, 45.0, false)
                                };
                                offset.and_then(|offset| projection.linear_ends(ends, offset))
                            }
                            shapecraft_doc::Along::Horizontal => {
                                let y = p.y.max(q.y) + off;
                                projection.linear(ends, [DVec2::new(p.x, y), DVec2::new(q.x, y)])
                            }
                            shapecraft_doc::Along::Vertical => {
                                let x = p.x.max(q.x) + off;
                                projection.linear(ends, [DVec2::new(x, p.y), DVec2::new(x, q.y)])
                            }
                        };
                        if let Some(line) = geometry
                            && line.ends[0].distance(line.ends[1]) > 2.0
                        {
                            let line = self.moved_line(sk, c).unwrap_or(line);
                            dims.push(Dim {
                                sketch: sk.id,
                                entity,
                                kind: DimKind::Length,
                                value,
                                label: line.label,
                                line: DimLine::Linear(line),
                                prefix: "",
                                dimension: Some(c.clone()),
                            });
                        }
                    }
                    shapecraft_doc::Constraint::Radius { a, value, .. } => {
                        let entity = a.entity();
                        has.push((sk.id, entity));
                        match sk.entities.get(entity as usize) {
                            Some(SketchEntity::Circle { center, radius }) => {
                                if let Some(mut d) = self.circle_dim(sk, entity, *center, *radius) {
                                    self.moved_to(sk, c, &mut d.line);
                                    if let DimLine::Span(span) = d.line {
                                        d.label = span.label;
                                    }
                                    d.dimension = Some(c.clone());
                                    dims.push(d);
                                }
                            }
                            Some(SketchEntity::Arc { a, mid, b }) => {
                                if let Some(geometry) = model_arc(*a, *mid, *b) {
                                    let chars = format!("R {}", format_length(value, self.session.doc.units)).chars().count();
                                    if let Some(span) = PlaneSpan::new(self, sk.plane, [geometry.center, *a], SpanStyle::Leader, chars) {
                                        let span = self.moved_leader(sk, c).unwrap_or(span);
                                        dims.push(Dim {
                                            sketch: sk.id,
                                            entity,
                                            kind: DimKind::Radius,
                                            value,
                                            label: span.label,
                                            line: DimLine::Span(span),
                                            prefix: "R ",
                                            dimension: Some(c.clone()),
                                        });
                                    }
                                }
                            }
                            Some(SketchEntity::Polygon { .. }) => dims.extend(self.polygon_dim(sk, entity, Some(c))),
                            _ => {}
                        }
                    }
                    _ => {}
                }
                // A hidden one still counts in `has`, so no live value stands in for it.
                if !self.shows_locked(sk.id, c) {
                    dims.truncate(before);
                }
            }
        }
        (dims, has)
    }

    pub(super) fn dimensions_chaining(&self) -> bool {
        match (&self.tool, self.sketch_cursor()) {
            (Tool::Line { last: Some(l), .. }, Some(c)) => l.distance(c) > 1e-9,
            _ => self.sketch_transform().is_some() || matches!(self.tool, Tool::SketchFillet { .. }),
        }
    }

    pub(super) fn hit_entity_dim(&self, painter: &egui::Painter, d: &Dim, cursor: Pos2) -> bool {
        let text = self.entity_dim_text(d);
        match d.line {
            DimLine::Linear(line) => hit_linear(self, painter, line, &text, cursor),
            DimLine::Span(span) => hit_span(self, painter, span, &text, cursor, false),
        }
    }

    fn entity_dim_text(&self, d: &Dim) -> String {
        if d.kind == DimKind::Sides {
            return crate::i18n::tr_s(format!("{} sides", d.value.round() as u32));
        }
        format!("{}{}", d.prefix, format_length(d.value, self.session.doc.units))
    }

    /// Paints the driving dimensions (unless `hidden`; the one being edited shows the value field) and returns the
    /// elements that have one.
    pub(super) fn paint_driving_dims(&self, painter: &egui::Painter, hidden: bool) -> Vec<(ItemId, u32)> {
        let (dims, has) = self.driving_dims();
        if hidden {
            return has;
        }
        let units = self.session.doc.units;
        let worn = |sketch, dimension: &Constraint| self.wears_lock(sketch, |c| c.same_dimension(dimension));
        for mut d in dims {
            let typed = self.dim_edit.filter(|e| takes_typed_value(e, &d)).map(|_| self.numeric.as_deref().unwrap_or(""));
            if d.dimension.as_ref().is_some_and(|c| worn(d.sketch, c)) {
                self.room_for_lock(&mut d.line);
            }
            self.paint_entity_dim(painter, d, typed);
        }
        for d in self.point_dims() {
            let typed = self
                .dim_edit
                .filter(|e| e.kind == DimKind::PointDistance && e.sketch == d.sketch && e.pair == Some((d.a, d.b)))
                .map(|_| self.numeric.as_deref().unwrap_or(""));
            if d.live && matches!(d.b, Element::Point { .. }) {
                // A faint purple line joins the two picked points.
                painter.line_segment(d.linear.ends, Stroke::new(1.0, Color32::from_rgba_unmultiplied(161, 98, 248, 150)));
            }
            let mut line = DimLine::Linear(d.linear);
            if worn(d.sketch, &Constraint::PointDistance { a: d.a, b: d.b, value: 0.0, spot: None }) {
                self.room_for_lock(&mut line);
            }
            if let DimLine::Linear(linear) = line {
                sketch_dimension(self, painter, linear, &format_length(d.value, units), typed, false);
            }
        }
        for d in self.offset_dims() {
            let typed = self
                .dim_edit
                .filter(|e| e.kind == DimKind::Offset && e.sketch == d.sketch && e.pair == Some(d.pair))
                .map(|_| self.numeric.as_deref().unwrap_or(""));
            let mut line = DimLine::Span(d.span);
            if worn(d.sketch, &d.dimension) {
                self.room_for_lock(&mut line);
            }
            if let DimLine::Span(span) = line {
                paint_offset_leads(self, painter, span.plane, d.leads);
                paint_span(self, painter, span, &format_length(d.value, units), typed, false);
            }
        }
        for a in self.angle_dims() {
            let typed = self
                .dim_edit
                .filter(|e| e.kind == DimKind::Angle && e.sketch == a.sketch && e.entity == a.first && e.other == Some(a.second))
                .map(|_| self.numeric.as_deref().unwrap_or(""));
            angle_dim(self, painter, a, typed);
        }
        has
    }

    pub(super) fn paint_entity_dim(&self, painter: &egui::Painter, d: Dim, typed: Option<&str>) {
        let text = self.entity_dim_text(&d);
        match d.line {
            DimLine::Linear(line) => sketch_dimension(self, painter, line, &text, typed, false),
            DimLine::Span(span) => paint_span(self, painter, span, &text, typed, false),
        }
    }

    /// Angle dimensions as drawn: the sketches' driving angles, and the live one between two picked lines.
    pub(super) fn angle_dims(&self) -> Vec<AngleDim> {
        let mut out = Vec::new();
        let picked = self.picked_corner();
        for sk in self.session.doc.sketches.iter().filter(|s| {
            s.visible
                && self.session.doc.item_shown(s.id)
                && (self.session.active_sketch.is_none() || self.session.active_sketch == Some(s.id))
        }) {
            let mut pairs: Vec<(u32, u32, Option<f64>)> = sk
                .constraints
                .iter()
                .filter_map(|c| {
                    if let shapecraft_doc::Constraint::Angle { a, b, value, .. } = c
                        && self.shows_locked(sk.id, c)
                    {
                        Some((a.entity(), b.entity(), Some(*value)))
                    } else {
                        None
                    }
                })
                .collect();
            if let Some((s, a, b)) = picked
                && s == sk.id
                && !pairs.iter().any(|&(x, y, _)| (x, y) == (a, b) || (x, y) == (b, a))
            {
                pairs.push((a, b, None));
            }
            for (a, b, kept) in pairs {
                let (Some(SketchEntity::Line { a: p, b: q }), Some(SketchEntity::Line { a: r, b: t })) =
                    (sk.entities.get(a as usize), sk.entities.get(b as usize))
                else {
                    continue;
                };
                let (c, d1, d2) = shapecraft_doc::constraints::angle_rays((*p, *q), (*r, *t), kept);
                let Some(projection) = PlaneProjection::new(self, sk.plane, c) else { continue };
                let (Some(u1), Some(u2)) = (d1.try_normalize(), d2.try_normalize()) else { continue };
                let sweep = u1.perp_dot(u2).atan2(u1.dot(u2));
                if sweep.abs() < 1e-9 {
                    continue;
                }
                let degrees = shapecraft_doc::constraints::ray_angle(d1, d2).to_degrees();
                let mut arc =
                    PlaneArc { center: c, start: u1.to_angle(), sweep, radius: f64::from(ANGLE_RADIUS) * projection.mm_per_point };
                let mut text = arc.label(14.0 * projection.mm_per_point);
                let (mut sides, mut opposite) = ([arc.start, arc.start + arc.sweep], false);
                let side = |entity| Element::Segment { entity, index: 0 };
                let bare = Constraint::Angle { a: side(a), b: side(b), value: degrees, spot: None };
                let kept_angle = sk.constraints.iter().find(|c| c.same_dimension(&bare)).unwrap_or(&bare);
                if let Some(at) = self.moved_arc(sk, kept_angle) {
                    // The value sits just outside its arc, as it does unmoved.
                    let radius = (at.radius - 14.0 * projection.mm_per_point).max(6.0 * projection.mm_per_point);
                    arc = PlaneArc { center: at.center, start: at.start, sweep: at.sweep, radius };
                    let ray = (at.label - at.center).normalize_or_zero();
                    text = PlaneLabel { anchor: at.label, along: ray.perp() };
                    (sides, opposite) = (at.sides, at.opposite);
                }
                if let (Some(label), Some(path)) = (projection.project(text.anchor), arc.project(&projection, 32)) {
                    // Thin lines from sides that stop short of the corner to it.
                    let lead = |p: DVec2, q: DVec2, d: DVec2| {
                        let near = if (q - p).dot(d) >= 0.0 { p } else { q };
                        let short = (near - c).dot(d) > 1e-6 * (1.0 + d.length_squared());
                        short.then(|| Some([projection.project(near)?, projection.project(c)?])).flatten()
                    };
                    let leads = [lead(*p, *q, d1), lead(*r, *t, d2)];
                    out.push(AngleDim {
                        sketch: sk.id,
                        first: a,
                        second: b,
                        degrees,
                        plane: sk.plane,
                        arc,
                        path,
                        text,
                        label,
                        leads,
                        sides,
                        opposite,
                    });
                }
            }
        }
        out
    }

    /// The distance shown for what is picked in the open sketch: two points, a point and a line, or two parallel lines, if
    /// it isn't kept already.
    pub(super) fn picked_distance(&self) -> Option<(ItemId, Element, Element)> {
        let sk = self.session.active_sketch()?;
        let pts: Vec<Element> = self.session.selection.iter().filter_map(|p| p.point_element(sk)).collect();
        let lines: Vec<Element> = self
            .session
            .selection
            .iter()
            .filter_map(|p| match *p {
                Pick::SketchEntity { sketch, entity }
                    if sketch == sk.id && matches!(sk.entities.get(entity as usize), Some(SketchEntity::Line { .. })) =>
                {
                    Some(Element::Segment { entity, index: 0 })
                }
                _ => None,
            })
            .collect();
        let (sketch, p, q) = match (&pts[..], &lines[..], self.session.selection.len()) {
            ([a, b], [], 2) => (sk.id, *a, *b),
            ([a], [b], 2) => (sk.id, *a, *b),
            ([a], [], 2) => (sk.id, *a, self.picked_body_edge().filter(|e| segment_of(&sk.entities, *e).is_some())?),
            _ => self.picked_gap()?,
        };
        let same = |c: &Constraint| matches!(*c, Constraint::PointDistance { a, b, .. } if (a, b) == (p, q) || (b, a) == (p, q));
        (!sk.constraints.iter().any(|c| same(c) || keeps_gap(&sk.entities, c, p, q))).then_some((sketch, p, q))
    }

    /// Distances from points as drawn: the sketches' driving ones, and the live one for two picked points or a picked
    /// point and line, or two picked parallel lines. Aligned between points, ~45 px to one side; square
    /// to a line, beside them; between lines, clear of both ([`Self::gap_dim`]).
    pub(super) fn point_dims(&self) -> Vec<PointDim> {
        let mut out = Vec::new();
        let live = self.picked_distance();
        for sk in self.session.doc.sketches.iter().filter(|s| {
            s.visible
                && self.session.doc.item_shown(s.id)
                && (self.session.active_sketch.is_none() || self.session.active_sketch == Some(s.id))
        }) {
            let mut pairs: Vec<(Constraint, bool)> = sk
                .constraints
                .iter()
                .filter(|c| matches!(c, Constraint::PointDistance { .. }) && self.shows_locked(sk.id, c))
                .map(|c| (c.clone(), false))
                .collect();
            if let Some((s, a, b)) = live
                && s == sk.id
            {
                pairs.push((Constraint::PointDistance { a, b, value: 0.0, spot: None }, true));
            }
            let point = |el: Element| match el {
                Element::Point { .. } | Element::Origin { .. } | Element::Center { .. } => {
                    shapecraft_doc::constraints::point_of(&sk.entities, el)
                }
                _ => None,
            };
            for (c, is_live) in pairs {
                let Constraint::PointDistance { a, b, .. } = c else { continue };
                // Where its value was moved, else as laid out here.
                let put = |auto: PointDim| PointDim { linear: self.moved_line(sk, &c).unwrap_or(auto.linear), ..auto };
                if let (Element::Segment { .. }, Element::Segment { .. } | Element::BodyEdge { .. }) = (a, b) {
                    out.extend(self.gap_dim(sk, a, b, is_live).map(put));
                    continue;
                }
                let Some(p) = point(a) else { continue };
                // The far end: the other point, or the foot of the perpendicular on the line.
                let q = match b {
                    Element::Segment { .. } | Element::BodyEdge { .. } => match segment_of(&sk.entities, b) {
                        Some((l0, l1)) => {
                            let d = (l1 - l0).normalize_or_zero();
                            l0 + d * (p - l0).dot(d)
                        }
                        None => continue,
                    },
                    _ => match point(b) {
                        Some(q) => q,
                        None => continue,
                    },
                };
                let Some(projection) = PlaneProjection::new(self, sk.plane, p.midpoint(q)) else { continue };
                let Some(line) = projection.side([p, q], 45.0, true).and_then(|offset| projection.linear_ends([p, q], offset)) else {
                    continue;
                };
                if line.ends[0].distance(line.ends[1]) < 2.0 {
                    continue;
                }
                out.push(put(PointDim { sketch: sk.id, a, b, value: p.distance(q), linear: line, live: is_live }));
            }
        }
        out
    }

    /// The shown sketches' offsets, each with its one dimension where it was made (none when too small to see).
    pub(super) fn offset_dims(&self) -> Vec<OffsetDim> {
        let mut out = Vec::new();
        for sk in self.session.doc.sketches.iter().filter(|s| {
            s.visible
                && self.session.doc.item_shown(s.id)
                && (self.session.active_sketch.is_none() || self.session.active_sketch == Some(s.id))
        }) {
            for c in &sk.constraints {
                let shapecraft_doc::Constraint::Offset { pairs, value, at } = c else { continue };
                if !self.shows_locked(sk.id, c) {
                    continue;
                }
                let (Some(pair), Some((from, to))) =
                    (pairs.get(at.pair as usize), shapecraft_doc::constraints::offset_ends(&sk.entities, c))
                else {
                    continue;
                };
                let Some(mut span) = PlaneSpan::new(self, sk.plane, [from, to], SpanStyle::Offset, 0) else { continue };
                let mut leads = [None, None];
                if let Some(placed) = self.moved(sk, c)
                    && let Some(moved) = PlaneSpan::new(self, sk.plane, placed.line, SpanStyle::Offset, 0)
                    && let Some(projection) = PlaneProjection::new(self, sk.plane, placed.label)
                    && let Some(text) = projection.lifted_label(PlaneLabel { anchor: placed.label, along: moved.text.along }, 9.0)
                    && let Some(label) = projection.project(text.anchor)
                {
                    span = PlaneSpan { text, label, ..moved };
                    // An arc's curves carry on round its center; a line's run straight on.
                    let center = match sk.entities.get(pair.source.entity() as usize) {
                        Some(SketchEntity::Arc { a, mid, b }) => shapecraft_doc::circle_through(*a, *mid, *b).map(|(c, _)| c),
                        _ => None,
                    };
                    for (k, lead) in leads.iter_mut().enumerate() {
                        let (start, end) = (placed.ends[k], placed.line[k]);
                        if start.distance(end) > 1e-9 {
                            *lead = Some(match center {
                                Some(c) => OffsetLead::Round(arc_between(c, start, end)),
                                None => OffsetLead::Straight([start, end]),
                            });
                        }
                    }
                }
                if span.ends[0].distance(span.ends[1]) >= 2.0 {
                    let pair = (pair.source, pair.copy);
                    out.push(OffsetDim { sketch: sk.id, dimension: c.clone(), pair, value: *value, span, leads });
                }
            }
        }
        out
    }

    /// The distance between two parallel lines as drawn: square to them, 45 px past the farthest end of either. Below
    /// them on screen while picked (`live`) and above once kept; for level lines, left and right. A kept one still shows,
    /// square to the first line, if they have turned.
    fn gap_dim(&self, sk: &Sketch, a: Element, b: Element, live: bool) -> Option<PointDim> {
        // How far the lines are from a distance of 0: what the solver measures.
        let value = residuals(&sk.entities, &Constraint::PointDistance { a, b, value: 0.0, spot: None })?.first().copied()?;
        let line = |el| shapecraft_doc::constraints::segment_of(&sk.entities, el).map(|(start, end)| [start, end]);
        let (la, lb) = (line(a)?, line(b)?);
        let o = la[0];
        let projection = PlaneProjection::new(self, sk.plane, la[0].midpoint(lb[0]))?;
        let screen = |v| projection.project(v);
        let mut d = (la[1] - o).try_normalize()?;
        let along = screen(o + d)? - screen(o)?;
        let px_per_mm = along.length();
        if px_per_mm < 1e-6 {
            return None;
        }
        // Right counts as up for lines level on screen.
        let up = if along.y.abs() > 1e-3 * px_per_mm { along.y < 0.0 } else { along.x > 0.0 };
        if up == live {
            d = -d;
        }
        let t = |p: DVec2| (p - o).dot(d);
        let far = la.into_iter().chain(lb).map(t).fold(f64::NEG_INFINITY, f64::max) + 45.0 * projection.mm_per_point;
        // Each line's end on that side, where its extension line starts, and the dimension line's end beyond it.
        let reach = |[p, q]: [DVec2; 2]| {
            let end = if t(p) > t(q) { p } else { q };
            (end, end + d * (far - t(end)))
        };
        let ((end_a, dim_a), (end_b, dim_b)) = (reach(la), reach(lb));
        let linear = projection.linear([end_a, end_b], [dim_a, dim_b])?;
        (linear.dim[0].distance(linear.dim[1]) >= 2.0).then_some(PointDim { sketch: sk.id, a, b, value, linear, live })
    }

    /// The [`Self::entity_dims`] that are drawn: an element with a kept dimension shows that one instead, and two lines
    /// picked at a corner only their angle.
    pub(in crate::workspace) fn shown_entity_dims(&self) -> Vec<Dim> {
        if self.picked_corner().is_some() {
            return Vec::new();
        }
        let kept = self.driving_dims().1;
        self.entity_dims().into_iter().filter(|d| d.kind == DimKind::Sides || !kept.contains(&(d.sketch, d.entity))).collect()
    }

    /// The dimension labels of the selected sketch elements, with where they sit on screen.
    pub(in crate::workspace) fn entity_dims(&self) -> Vec<Dim> {
        let mut out = Vec::new();
        let Some(sk) = self.session.active_sketch().filter(|s| s.visible && self.session.doc.item_shown(s.id)) else { return out };
        // Two parallel lines show only their gap.
        if self.picked_gap().is_some() {
            return out;
        }
        let length_of =
            |entity| Constraint::Distance { a: Element::Segment { entity, index: 0 }, value: 0.0, along: Along::Absolute, spot: None };
        // A side of a rectangle shows the rectangle's width and height (once per rectangle), as observed (426).
        let mut rects_done: Vec<u32> = Vec::new();
        // Nothing picked: what was just drawn shows its sizes.
        let picks = if self.session.selection.is_empty() { &self.just_drawn } else { &self.session.selection };
        for pick in picks {
            // A rectangle's corner picked alone shows its sizes too (as observed).
            let corner = self.line_end_of(*pick).filter(|_| picks.len() == 1);
            let (sketch, entity) = match *pick {
                Pick::SketchEntity { sketch, entity } => (sketch, entity),
                // A polygon's corner picked alone shows its radius (as observed).
                Pick::SketchPoint { sketch, entity, index: 1.. }
                    if picks.len() == 1 && matches!(sk.entities.get(entity as usize), Some(SketchEntity::Polygon { .. })) =>
                {
                    (sketch, entity)
                }
                Pick::SketchPoint { sketch, entity, .. } if corner.is_some() => (sketch, entity),
                _ => continue,
            };
            if sketch != sk.id {
                continue;
            }
            if let Some(lp) = shapecraft_doc::rectangle_loop(&sk.entities, entity)
                && let Some(f) = shapecraft_doc::rectangle_frame(&sk.entities, lp)
            {
                let key = lp.iter().copied().min().unwrap_or(entity);
                if rects_done.contains(&key) {
                    continue;
                }
                rects_done.push(key);
                let [bl, br, tr, tl] = f.corners();
                let center = bl.midpoint(tr);
                let mut width = [tl, tr];
                let mut height = [tr, br];
                if let [_] = picks[..]
                    && let Some(SketchEntity::Line { a, b }) = sk.entities.get(entity as usize)
                {
                    let mid = a.midpoint(*b) - f.origin;
                    let (along_u, along_v) = (mid.dot(f.u), mid.dot(f.v));
                    let horizontal = (*b - *a).dot(f.u).abs() > (*b - *a).dot(f.v).abs();
                    if horizontal {
                        width = if along_v < f.height / 2.0 { [bl, br] } else { [tl, tr] };
                        height = [tl, bl];
                    } else {
                        height = if along_u < f.width / 2.0 { [tl, bl] } else { [tr, br] };
                    }
                }
                if let Some(q) = corner {
                    let (along_u, along_v) = ((q - f.origin).dot(f.u), (q - f.origin).dot(f.v));
                    width = if along_v < f.height / 2.0 { [bl, br] } else { [tl, tr] };
                    height = if along_u < f.width / 2.0 { [tl, bl] } else { [tr, br] };
                }
                for (kind, value, ends) in [(DimKind::Width, f.width, width), (DimKind::Height, f.height, height)] {
                    let mid = ends[0].midpoint(ends[1]);
                    if let Some(projection) = PlaneProjection::new(self, sk.plane, mid)
                        && let Some(n) = (mid - center).try_normalize()
                        && let Some(line) = projection.linear_ends(ends, n * (70.0 * projection.mm_per_point))
                    {
                        // The side it's shown beside: the one whose middle in the sketch is nearest.
                        let away = |k: &u32| match sk.entities.get(*k as usize) {
                            Some(SketchEntity::Line { a, b }) => a.midpoint(*b).distance(mid),
                            _ => f64::INFINITY,
                        };
                        let entity = lp.into_iter().min_by(|x, y| away(x).total_cmp(&away(y))).unwrap_or(key);
                        let dimension = Some(length_of(entity));
                        out.push(Dim {
                            sketch,
                            entity,
                            kind,
                            value,
                            label: line.label,
                            line: DimLine::Linear(line),
                            prefix: "",
                            dimension,
                        });
                    }
                }
                continue;
            }
            if corner.is_some() {
                continue;
            }
            let mut line_dim = |kind, value, ends: [DVec2; 2], points, outward: Option<DVec2>| {
                let mid = ends[0].midpoint(ends[1]);
                if let Some(projection) = PlaneProjection::new(self, sk.plane, mid)
                    && let Some(off) =
                        outward.map_or_else(|| projection.side(ends, points, true), |n| Some(n * points * projection.mm_per_point))
                    && let Some(line) = projection.linear_ends(ends, off)
                {
                    let dimension = (kind == DimKind::Length).then(|| length_of(entity));
                    out.push(Dim { sketch, entity, kind, value, label: line.label, line: DimLine::Linear(line), prefix: "", dimension });
                }
            };
            match sk.entities.get(entity as usize) {
                Some(SketchEntity::Rectangle { min, max }) => {
                    line_dim(DimKind::Width, max.x - min.x, [DVec2::new(min.x, max.y), *max], 26.0, Some(DVec2::Y));
                    line_dim(DimKind::Height, max.y - min.y, [*max, DVec2::new(max.x, min.y)], 26.0, Some(DVec2::X));
                }
                Some(SketchEntity::Line { a, b }) => line_dim(DimKind::Length, a.distance(*b), [*a, *b], 45.0, None),
                Some(SketchEntity::Circle { center, radius }) => out.extend(self.circle_dim(sk, entity, *center, *radius)),
                Some(SketchEntity::Polygon { center, radius, sides, angle, .. }) => {
                    out.extend(self.polygon_dim(sk, entity, None));
                    // How many sides it has, beside the side across from the corner its radius runs to: only just after it's
                    // drawn, as observed (#169).
                    let at =
                        |k: u32| *center + DVec2::from_angle(*angle + std::f64::consts::TAU * f64::from(k) / f64::from(*sides)) * *radius;
                    let side = [at(sides / 2), at(sides / 2 + 1)];
                    let middle = side[0].midpoint(side[1]);
                    if self.session.selection.is_empty()
                        && let Some(away) = (middle - *center).try_normalize()
                        && let Some(projection) = PlaneProjection::new(self, sk.plane, middle)
                        && let off = away * 29.0 * projection.mm_per_point
                        && let Some(span) = PlaneSpan::new(self, sk.plane, side.map(|p| p + off), SpanStyle::Bare, 0)
                    {
                        out.push(Dim {
                            sketch,
                            entity,
                            kind: DimKind::Sides,
                            value: f64::from(*sides),
                            label: span.label,
                            line: DimLine::Span(span),
                            prefix: "",
                            dimension: None,
                        });
                    }
                }
                Some(SketchEntity::Ellipse { center, rx, ry, angle }) => {
                    let u = DVec2::from_angle(*angle);
                    for (kind, value, dir) in [(DimKind::EllipseX, *rx, u), (DimKind::EllipseY, *ry, u.perp())] {
                        if let Some(span) = PlaneSpan::new(self, sk.plane, [*center, *center + dir * value], SpanStyle::Radius, 0) {
                            out.push(Dim {
                                sketch,
                                entity,
                                kind,
                                value,
                                label: span.label,
                                line: DimLine::Span(span),
                                prefix: "R ",
                                dimension: None,
                            });
                        }
                    }
                }
                Some(SketchEntity::Arc { a, mid, b }) => {
                    if let Some(geometry) = model_arc(*a, *mid, *b) {
                        let value = geometry.radius;
                        let chars = format!("R {}", format_length(value, self.session.doc.units)).chars().count();
                        if let Some(span) = self.arc_leader(sk.plane, geometry, chars) {
                            out.push(Dim {
                                sketch,
                                entity,
                                kind: DimKind::Radius,
                                value,
                                label: span.label,
                                line: DimLine::Span(span),
                                prefix: "R ",
                                dimension: Some(Constraint::Radius { a: Element::Curve { entity }, value: 0.0, spot: None }),
                            });
                        }
                    }
                }
                Some(SketchEntity::Spline { .. } | SketchEntity::ControlSpline { .. } | SketchEntity::Text { .. }) | None => {}
            }
        }
        for d in &mut out {
            // A circle shown as R and an ellipse's half-axes have no dimension of their own to keep where their value went.
            if d.dimension.is_none()
                && matches!(d.kind, DimKind::Radius | DimKind::EllipseX | DimKind::EllipseY)
                && let Some(span) = self.shape_leader(sk, d.entity, d.kind)
            {
                (d.line, d.label) = (DimLine::Span(span), span.label);
            }
            if let Some(c) = d.dimension.clone() {
                self.moved_to(sk, &c, &mut d.line);
                d.label = match d.line {
                    DimLine::Linear(l) => l.label,
                    DimLine::Span(s) => s.label,
                };
            }
        }
        out
    }

    /// Ends the dimension being typed into: a value that works is applied (Return, or a click anywhere else, as
    /// observed: #88), anything else just closes the box.
    pub(in crate::workspace) fn commit_dim_edit(&mut self) {
        let Some(edit) = self.dim_edit.take() else { return };
        let kind = edit.kind.typed();
        if let Some(v) = self.numeric.take().filter(|t| !t.trim().is_empty()).and_then(|t| self.eval_field(&t, kind).ok()) {
            self.apply_dim(edit, v);
        }
    }

    /// Applies a typed dimension to its sketch element. Kept from now on, it stays where its value was moved.
    pub(in crate::workspace) fn apply_dim(&mut self, edit: DimEdit, value: f64) {
        self.set_dim(edit, value);
        self.keep_moved(edit.sketch);
    }

    /// Gives a polygon this many sides, its center, radius and first corner kept. The polygons offset from it (or it from)
    /// follow, or the offset couldn't hold.
    fn set_sides(&mut self, edit: DimEdit, value: f64) {
        let Some(sk) = self.session.doc.sketch(edit.sketch) else { return };
        let sides = value.round().clamp(3.0, f64::from(SketchEntity::MAX_SIDES)) as u32;
        let mut group = vec![edit.entity];
        let mut k = 0;
        while let Some(&of) = group.get(k) {
            for c in &sk.constraints {
                let Constraint::Offset { pairs, .. } = c else { continue };
                for (a, b) in pairs.iter().map(|p| (p.source.entity(), p.copy.entity())) {
                    let other = if a == of { b } else { a };
                    if [a, b].contains(&of) && !group.contains(&other) {
                        group.push(other);
                    }
                }
            }
            k += 1;
        }
        let edits: Vec<serde_json::Value> = group
            .into_iter()
            .filter_map(|k| match sk.entities.get(k as usize)? {
                SketchEntity::Polygon { center, radius, sides: was, angle, inner } => {
                    // The radius it's measured by stays.
                    let radius = radius * SketchEntity::polygon_measure(*was, *inner) / SketchEntity::polygon_measure(sides, *inner);
                    Some(json!([k, SketchEntity::Polygon { center: *center, radius, sides, angle: *angle, inner: *inner }]))
                }
                _ => None,
            })
            .collect();
        let _ = self.run("set_entity", json!({ "sketch": edit.sketch.0, "entities": edits }));
    }

    pub(super) fn set_dim(&mut self, mut edit: DimEdit, value: f64) {
        if edit.kind == DimKind::Sides {
            self.set_sides(edit, value);
            return;
        }
        // A point distance: the second element moves to meet it, and it's kept.
        if edit.kind == DimKind::PointDistance {
            if let Some((a, b)) = edit.pair
                && self
                    .run(
                        "constrain",
                        json!({ "kind": "point_distance", "value": value.abs(), "elements": [a, b], "sketch": edit.sketch.0, "from_center": true }),
                    )
                    .is_some()
            {
                self.session.selection.clear();
            }
            return;
        }
        // An offset: the whole copy moves to it, and its source stays.
        if edit.kind == DimKind::Offset {
            if let Some((_, copy)) = edit.pair
                && self
                    .run(
                        "constrain",
                        json!({ "kind": "offset", "value": value.abs(), "entities": [copy.entity()], "sketch": edit.sketch.0 }),
                    )
                    .is_some()
            {
                self.session.selection.clear();
            }
            return;
        }
        // An angle: the second line turns about the corner and the angle is kept (s15-009).
        if edit.kind == DimKind::Angle {
            if let Some(other) = edit.other {
                let _ = self.run(
                    "constrain",
                    json!({ "kind": "angle", "value": value.abs(), "entities": [edit.entity, other], "sketch": edit.sketch.0 }),
                );
            }
            return;
        }
        let Some(e) = self.session.doc.sketch(edit.sketch).and_then(|s| s.entities.get(edit.entity as usize)).cloned() else { return };
        // A rectangle side's driving dimension resizes the whole rectangle (its width or height).
        if edit.kind == DimKind::Length
            && let Some(sk) = self.session.doc.sketch(edit.sketch)
            && let Some(lp) = shapecraft_doc::rectangle_loop(&sk.entities, edit.entity)
            && let Some(f) = shapecraft_doc::rectangle_frame(&sk.entities, lp)
            && let SketchEntity::Line { a, b } = e
        {
            edit.kind = if (b - a).normalize_or_zero().dot(f.u).abs() > 0.5 { DimKind::Width } else { DimKind::Height };
        }
        // A polygon's inner radius sets the one to its corners, which is what it keeps.
        let v = value.abs()
            / match &e {
                SketchEntity::Polygon { sides, inner, .. } => SketchEntity::polygon_measure(*sides, *inner),
                _ => 1.0,
            };
        // A sketch fillet rounds the same corner with the new radius, and so do the fillets made with it: the sides
        // stay on their lines (#125, as observed).
        if matches!(e, SketchEntity::Arc { .. })
            && matches!(edit.kind, DimKind::Radius | DimKind::Diameter)
            && v > 1e-9
            && self
                .session
                .doc
                .sketch(edit.sketch)
                .is_some_and(|sk| shapecraft_doc::sketch_ops::fillet_lines(&sk.entities, edit.entity as usize).is_some())
        {
            let r = if edit.kind == DimKind::Diameter { v / 2.0 } else { v };
            let _ = self.run("fillet_radius", json!({ "sketch": edit.sketch.0, "entity": edit.entity, "radius": r }));
            return;
        }
        // A driving dimension takes the new value and the sketch is solved to it.
        let driven = self.session.doc.sketch(edit.sketch).is_some_and(|sk| {
            sk.constraints.iter().any(|c| matches!(c, shapecraft_doc::Constraint::Distance { a, .. } | shapecraft_doc::Constraint::Radius { a, .. } if a.entity() == edit.entity))
        });
        // A circle held by other constraints (a tangent, say), or an arc: the typed size becomes a dimension the
        // sketch is solved to, so the solve doesn't take it straight back (#124).
        let held = matches!(e, SketchEntity::Arc { .. })
            || (matches!(e, SketchEntity::Circle { .. })
                && self.session.doc.sketch(edit.sketch).is_some_and(|sk| {
                    sk.constraints
                        .iter()
                        .any(|c| !matches!(c, shapecraft_doc::Constraint::Lock { .. }) && c.entities().contains(&edit.entity))
                }));
        // So does a line's length: the lines joined to it follow, and the curves they end on stay.
        let length = matches!((&e, edit.kind), (SketchEntity::Line { .. }, DimKind::Length));
        let driven = driven || length || (held && matches!(edit.kind, DimKind::Radius | DimKind::Diameter));
        if driven && v > 1e-9 && !matches!(edit.kind, DimKind::Width | DimKind::Height) {
            let (kind, value) = if edit.kind == DimKind::Diameter {
                ("radius", v / 2.0)
            } else if matches!(e, SketchEntity::Line { .. }) {
                ("distance", v)
            } else {
                ("radius", v)
            };
            // A line's dimension keeps its Distance Type.
            let along = self.session.doc.sketch(edit.sketch).and_then(|sk| {
                sk.constraints.iter().find_map(|c| match c {
                    shapecraft_doc::Constraint::Distance { a, along, .. } if a.entity() == edit.entity => Some(*along),
                    _ => None,
                })
            });
            let _ = self.run(
                "constrain",
                json!({ "kind": kind, "value": value, "along": along.unwrap_or_default(), "entities": [edit.entity], "sketch": edit.sketch.0 }),
            );
            return;
        }
        // A rectangle of four lines: its far side moves, all four sides change in one step.
        if matches!(edit.kind, DimKind::Width | DimKind::Height)
            && let Some(sk) = self.session.doc.sketch(edit.sketch)
            && let Some(lp) = shapecraft_doc::rectangle_loop(&sk.entities, edit.entity)
            && let Some(f) = shapecraft_doc::rectangle_frame(&sk.entities, lp)
        {
            if v < 1e-9 {
                return;
            }
            let mut g = f;
            if edit.kind == DimKind::Width {
                g.width = v
            } else {
                g.height = v
            }
            // Drawn from its middle, it grows both ways.
            let shift = if sk.center_start(edit.entity).is_some() {
                (f.corners()[0] + f.corners()[2] - g.corners()[0] - g.corners()[2]) / 2.0
            } else {
                DVec2::ZERO
            };
            let (old, new) = (f.corners(), g.corners());
            let moved = |p: DVec2| old.iter().position(|c| c.distance(p) < 1e-6 * (1.0 + c.length())).map_or(p, |k| new[k]);
            let edits: Vec<serde_json::Value> = lp
                .iter()
                .filter_map(|&k| match sk.entities.get(k as usize) {
                    Some(SketchEntity::Line { a, b }) => {
                        Some(json!([k, SketchEntity::Line { a: moved(*a) + shift, b: moved(*b) + shift }]))
                    }
                    _ => None,
                })
                .collect();
            // Kept apart already by a distance between the side that stays and the one that moves: that takes the value.
            let stays = |p: &DVec2| moved(*p).distance(*p) < 1e-6 * (1.0 + p.length());
            let side = |still: bool| {
                let whole = |k: &&u32| matches!(sk.entities.get(**k as usize), Some(SketchEntity::Line { a, b }) if [a, b].iter().all(|p| stays(p) == still));
                lp.iter().find(whole).map(|&entity| Element::Segment { entity, index: 0 })
            };
            if let (Some(a), Some(b)) = (side(true), side(false))
                && sk.constraints.iter().any(|c| keeps_gap(&sk.entities, c, a, b))
            {
                let dimension =
                    json!({ "kind": "point_distance", "value": v, "elements": [a, b], "sketch": edit.sketch.0, "from_center": true });
                let _ = self.run("constrain", dimension);
                return;
            }
            // Kept on this side or the one across from it already: the resize updates it.
            let kept = sk
                .constraints
                .iter()
                .any(|c| matches!(c, shapecraft_doc::Constraint::Distance { a, .. } if [lp[0], lp[2]].contains(&a.entity())));
            let before = self.session.revision;
            if self.run("set_entity", json!({ "sketch": edit.sketch.0, "entities": edits })).is_none() || kept {
                return;
            }
            // The size stays as a dimension on the side typed on, in one step with the resize; refused, neither stays.
            let resized = self.session.revision != before;
            let dimension =
                json!({ "kind": "distance", "value": v, "entities": [edit.entity], "sketch": edit.sketch.0, "from_center": true });
            let kept_now = self.run("constrain", dimension).is_some();
            if resized && kept_now {
                self.session.join_last_step();
            } else if resized {
                self.session.drop_last_step();
            }
            return;
        }
        let new = match (e, edit.kind) {
            (SketchEntity::Rectangle { min, max }, DimKind::Width) => SketchEntity::Rectangle { min, max: DVec2::new(min.x + v, max.y) },
            (SketchEntity::Rectangle { min, max }, DimKind::Height) => SketchEntity::Rectangle { min, max: DVec2::new(max.x, min.y + v) },
            (SketchEntity::Line { a, b }, DimKind::Length) => SketchEntity::Line { a, b: a + (b - a).normalize_or(DVec2::X) * v },
            (SketchEntity::Circle { center, .. }, DimKind::Radius) => SketchEntity::Circle { center, radius: v },
            (SketchEntity::Circle { center, .. }, DimKind::Diameter) => SketchEntity::Circle { center, radius: v / 2.0 },
            (SketchEntity::Polygon { center, sides, angle, inner, .. }, DimKind::Radius) => {
                SketchEntity::Polygon { center, radius: v, sides, angle, inner }
            }
            (SketchEntity::Ellipse { center, ry, angle, .. }, DimKind::EllipseX) => SketchEntity::Ellipse { center, rx: v, ry, angle },
            (SketchEntity::Ellipse { center, rx, angle, .. }, DimKind::EllipseY) => SketchEntity::Ellipse { center, rx, ry: v, angle },
            _ => return,
        };
        let value = serde_json::to_value(&new).unwrap_or_default();
        let set = json!({ "sketch": edit.sketch.0, "entity": edit.entity, "value": value });
        let (SketchEntity::Circle { radius, .. } | SketchEntity::Polygon { radius, .. }) = new else {
            let _ = self.run("set_entity", set);
            return;
        };
        // A circle or polygon keeps its typed size as a dimension, in one step with the resize (kept already: the resize updates it).
        let kept = self.session.doc.sketch(edit.sketch).is_some_and(|sk| {
            sk.constraints.iter().any(|c| matches!(c, shapecraft_doc::Constraint::Radius { a, .. } if a.entity() == edit.entity))
        });
        let before = self.session.revision;
        if self.run("set_entity", set).is_none() || kept {
            return;
        }
        let resized = self.session.revision != before;
        let dimension = json!({ "kind": "radius", "value": radius, "entities": [edit.entity], "sketch": edit.sketch.0 });
        let kept_now = self.run("constrain", dimension).is_some();
        if resized && kept_now {
            self.session.join_last_step();
        } else if resized {
            self.session.drop_last_step();
        }
    }
}

/// Degrees with up to four decimals ("120.9638°", "90°").
pub(in crate::workspace) fn format_degrees(d: f64) -> String {
    shapecraft_doc::format_angle(d)
}

#[cfg(test)]
mod tangent_tests {
    use super::*;
    use std::sync::Arc;

    /// #124: a circle tangent to two locked circles takes a typed diameter and keeps it; an arc tangent to them
    /// shows its radius and takes a new one, its ends staying on the circles.
    #[test]
    fn tangent_curves_take_a_typed_size() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Tangents");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
        s.execute("circle", &json!({"center": [77, 0], "radius": 17.5})).unwrap();
        for e in [0, 1] {
            s.execute("constrain", &json!({"kind": "lock", "entities": [e]})).unwrap();
        }
        s.execute("circle", &json!({"center": [40, -30], "radius": 24})).unwrap();
        s.execute("arc", &json!({"a": [-3, 13], "mid": [40, 28], "b": [80, 20]})).unwrap();
        for (a, b) in [(2, 0), (2, 1), (3, 0), (3, 1)] {
            s.execute("constrain", &json!({"kind": "tangent", "entities": [a, b]})).unwrap();
        }
        let sketch = s.active_sketch.unwrap();
        let mut ws = crate::workspace::Workspace::new(s, crate::settings::Settings::default());
        let edit = |entity, kind| DimEdit { sketch, entity, kind, other: None, pair: None };
        let curve = |ws: &crate::workspace::Workspace, e: usize| {
            shapecraft_doc::constraints::curve(&ws.session.active_sketch().unwrap().entities[e]).unwrap()
        };
        ws.apply_dim(edit(2, DimKind::Diameter), 60.0);
        assert!((curve(&ws, 2).1 - 30.0).abs() < 1e-6, "the circle keeps the typed size: {:?}", curve(&ws, 2));
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 3 }];
        let dims = ws.entity_dims();
        assert!(dims.iter().any(|d| d.entity == 3 && d.kind == DimKind::Radius), "the arc shows its radius");
        ws.apply_dim(edit(3, DimKind::Radius), 70.0);
        assert!((curve(&ws, 3).1 - 70.0).abs() < 1e-6, "the arc takes it: {:?}", curve(&ws, 3));
        let SketchEntity::Arc { a, b, .. } = ws.session.active_sketch().unwrap().entities[3] else { panic!() };
        assert!((a.length() - 10.0).abs() < 1e-5 && (b.distance(DVec2::new(77.0, 0.0)) - 17.5).abs() < 1e-5, "{a} {b}");
    }
}

#[cfg(test)]
mod typed_length_tests {
    use super::*;
    use crate::workspace::Workspace;
    use shapecraft_doc::{Constraint, ItemId};
    use std::sync::Arc;

    /// Two lines drawn to one corner, (0, 10) → (20, 10) → (20, -10), the first one level.
    fn corner() -> (Workspace, ItemId) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Length");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("line", &json!({"a": [0, 10], "b": [20, 10]})).unwrap();
        s.execute("line", &json!({"a": [20, 10], "b": [20, -10]})).unwrap();
        s.execute("constrain", &json!({"kind": "horizontal_vertical", "entities": [0]})).unwrap();
        let sketch = s.active_sketch.unwrap();
        (Workspace::new(s, crate::settings::Settings::default()), sketch)
    }

    fn line(ws: &Workspace, k: usize) -> (DVec2, DVec2) {
        let SketchEntity::Line { a, b } = ws.session.active_sketch().unwrap().entities[k] else { panic!("{k}") };
        (a, b)
    }

    fn length(sketch: ItemId, entity: u32) -> DimEdit {
        DimEdit { sketch, entity, kind: DimKind::Length, other: None, pair: None }
    }

    #[test]
    fn a_typed_length_becomes_a_dimension_and_the_corner_stays_closed() {
        let (mut ws, sketch) = corner();
        ws.apply_dim(length(sketch, 0), 32.0);
        let ((a, b), (c, _)) = (line(&ws, 0), line(&ws, 1));
        assert!((a.distance(b) - 32.0).abs() < 1e-5, "{a} {b}");
        assert!(b.distance(c) < 1e-5, "the corner opened: {b} {c}");
        let kept = |c: &Constraint| matches!(c, Constraint::Distance { a, value, .. } if a.entity() == 0 && (value - 32.0).abs() < 1e-9);
        assert!(ws.session.active_sketch().unwrap().constraints.iter().any(kept), "32 is kept as a dimension");
    }

    #[test]
    fn a_locked_line_refuses_a_typed_length() {
        let (mut ws, sketch) = corner();
        ws.session.execute("constrain", &json!({"kind": "lock", "entities": [0]})).unwrap();
        let before = line(&ws, 0);
        ws.apply_dim(length(sketch, 0), 32.0);
        assert_eq!(line(&ws, 0), before);
        assert!(ws.toasts.iter().any(|t| t.failure.is_some()), "it says why");
    }

    #[test]
    fn auto_constraining_holds_a_drawn_end_and_one_undo_takes_both() {
        for on in [true, false] {
            let (mut ws, _) = corner();
            ws.settings.auto_constrain = on;
            ws.session.execute("circle", &json!({"center": [50, 0], "radius": 10})).unwrap();
            let before = ws.session.active_sketch().unwrap().clone();
            assert!(ws.add_line(DVec2::new(60.0, 0.0), DVec2::new(90.0, 5.0)));
            let added = ws.session.active_sketch().unwrap().constraints.len() - before.constraints.len();
            assert_eq!(added, usize::from(on), "Auto-constraining {on}");
            ws.session.execute("undo", &json!({})).unwrap();
            let after = ws.session.active_sketch().unwrap();
            assert_eq!((&after.entities, &after.constraints), (&before.entities, &before.constraints));
        }
    }

    /// The contributor's recording (2026-12-12), drawn with the tools and typed into.
    #[test]
    fn a_tab_drawn_on_a_disc_takes_its_width() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Tab");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [0, 0], "radius": 61})).unwrap();
        s.execute("line", &json!({"a": [0, 0], "b": [125, 0]})).unwrap();
        s.execute("constrain", &json!({"kind": "lock", "entities": [1]})).unwrap();
        let sketch = s.active_sketch.unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let on_disc = |y: f64| DVec2::new((61f64 * 61.0 - y * y).sqrt(), y);
        let (p, q) = (DVec2::new(95.0, 15.0), DVec2::new(95.0, -9.0));
        // The last line lands slightly off level, as a click on the circle does.
        assert!(ws.add_line(on_disc(15.0), p) && ws.add_line(p, q) && ws.add_line(q, on_disc(-9.4)));
        let side = |entity| Element::Segment { entity, index: 0 };
        let directions: Vec<Constraint> = ws
            .session
            .active_sketch()
            .unwrap()
            .constraints
            .iter()
            .filter(|c| c.entities().iter().any(|e| *e >= 2) && !matches!(c, Constraint::Coincident { .. }))
            .cloned()
            .collect();
        assert_eq!(directions, vec![Constraint::Horizontal { a: side(2) }, Constraint::Perpendicular { a: side(2), b: side(3) }]);
        ws.session.execute("constrain", &json!({"kind": "horizontal_vertical", "entities": [4]})).unwrap();
        ws.session.execute("constrain", &json!({"kind": "symmetry", "entities": [2, 4, 1]})).unwrap();
        ws.apply_dim(length(sketch, 3), 32.0);
        let (center, radius) = shapecraft_doc::constraints::curve(&ws.session.active_sketch().unwrap().entities[0]).unwrap();
        assert!(center.length() < 1e-6 && (radius - 61.0).abs() < 1e-6, "the circle moved: {center} {radius}");
        let (top, edge, bottom) = (line(&ws, 2), line(&ws, 3), line(&ws, 4));
        for (is, want) in [
            (top.0, on_disc(16.0)),
            (top.1, DVec2::new(95.0, 16.0)),
            (edge.0, DVec2::new(95.0, 16.0)),
            (edge.1, DVec2::new(95.0, -16.0)),
            (bottom.0, DVec2::new(95.0, -16.0)),
            (bottom.1, on_disc(-16.0)),
        ] {
            assert!(is.distance(want) < 1e-5, "{is} isn't {want}");
        }
    }

    /// What dragging a sketch's point by `by` leaves, as the pointer moves it.
    fn dragged(ws: &Workspace, sketch: ItemId, picked: (u32, u32), by: DVec2) -> Vec<SketchEntity> {
        let sk = ws.session.active_sketch().unwrap();
        let at = shapecraft_doc::constraints::points(&sk.entities[picked.0 as usize])[picked.1 as usize];
        let (base, constraints) = (sk.entities.clone(), sk.constraints.clone());
        let drag = crate::workspace::tools::PointMove {
            sketch,
            at,
            plane: sk.plane,
            base,
            constraints,
            picked: shapecraft_doc::Element::Point { entity: picked.0, index: picked.1 },
        };
        let mut out = sk.entities.clone();
        for edit in drag.edits(sk.plane.x * by.x + sk.plane.y * by.y) {
            out[edit[0].as_u64().unwrap() as usize] = serde_json::from_value(edit[1].clone()).unwrap();
        }
        out
    }

    /// An unsized circle at (50, 20) and a line drawn from it to `to`.
    fn disc_with_a_line(to: DVec2) -> (Workspace, ItemId) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Drag");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [50, 20], "radius": 10})).unwrap();
        let sketch = s.active_sketch.unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        assert!(ws.add_line(DVec2::new(60.0, 20.0), to));
        (ws, sketch)
    }

    #[test]
    fn dragging_a_line_leaves_the_circle_it_ends_on() {
        let disc = SketchEntity::Circle { center: DVec2::new(50.0, 20.0), radius: 10.0 };
        let on_disc = |p: DVec2| (p.distance(DVec2::new(50.0, 20.0)) - 10.0).abs() < 1e-5;
        // The free end of a level line, up 6 mm: the other end slides to the same height.
        let (ws, sketch) = disc_with_a_line(DVec2::new(90.0, 20.0));
        let out = dragged(&ws, sketch, (1, 1), DVec2::new(5.0, 6.0));
        let SketchEntity::Line { a, b } = out[1] else { panic!() };
        assert_eq!(out[0], disc);
        assert!(b.distance(DVec2::new(95.0, 26.0)) < 1e-5 && (a.y - 26.0).abs() < 1e-5 && on_disc(a), "{a} {b}");
        // The held end of a slanted line, pulled off the circle: it goes as near as the circle lets it.
        let (ws, sketch) = disc_with_a_line(DVec2::new(90.0, 30.0));
        let out = dragged(&ws, sketch, (1, 0), DVec2::new(0.0, 5.0));
        let SketchEntity::Line { a, b } = out[1] else { panic!() };
        assert_eq!(out[0], disc);
        assert!(on_disc(a) && a.distance(DVec2::new(58.94427, 24.47214)) < 0.1, "{a}");
        assert!(b.distance(DVec2::new(90.0, 30.0)) < 1e-5, "{b}");
    }

    #[test]
    fn dragging_a_circles_center_keeps_its_size() {
        let (ws, sketch) = disc_with_a_line(DVec2::new(90.0, 20.0));
        let out = dragged(&ws, sketch, (0, 0), DVec2::new(-10.0, 15.0));
        let (center, radius) = shapecraft_doc::constraints::curve(&out[0]).unwrap();
        assert!(center.distance(DVec2::new(40.0, 35.0)) < 1e-5 && (radius - 10.0).abs() < 1e-5, "{center} {radius}");
        let SketchEntity::Line { a, b } = out[1] else { panic!() };
        assert!((a.distance(center) - 10.0).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5, "{a} {b}");
    }

    /// The Coincident badge shows at the end that's held, not at the circle's top.
    #[test]
    fn a_held_ends_badge_sits_at_the_end() {
        let (mut ws, sketch) = disc_with_a_line(DVec2::new(90.0, 20.0));
        ws.view_rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 800.0));
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 1 }];
        let badges = ws.constraint_badges();
        let (rect, ..) = badges.iter().find(|b| matches!(b.3, Constraint::Coincident { .. })).expect("a Coincident badge");
        let end = ws.to_screen(ws.session.active_sketch().unwrap().plane.to_world(DVec2::new(60.0, 20.0))).unwrap();
        assert!(rect.center().distance(end) < 25.0, "{rect:?} {end:?}");
    }
}

#[cfg(test)]
mod typed_circle_tests {
    use super::*;
    use crate::workspace::Workspace;
    use shapecraft_doc::Constraint;
    use std::sync::Arc;

    /// A circle of radius 4 at (10, 10) in an open sketch, nothing picked.
    fn circle() -> (Workspace, ItemId) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Circle");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [10, 10], "radius": 4})).unwrap();
        s.selection.clear();
        let sketch = s.active_sketch.unwrap();
        (Workspace::new(s, crate::settings::Settings::default()), sketch)
    }

    /// The circle's radius and the values of the radii it keeps.
    fn radius_and_kept(ws: &Workspace) -> (f64, Vec<f64>) {
        let sk = ws.session.active_sketch().unwrap();
        let SketchEntity::Circle { radius, .. } = sk.entities[0] else { panic!("no circle") };
        let kept =
            sk.constraints.iter().filter_map(|c| if let Constraint::Radius { value, .. } = c { Some(*value) } else { None }).collect();
        (radius, kept)
    }

    /// A diameter of 12 typed on a drawn circle: radius 6, kept as a dimension, and one undo takes both back.
    #[test]
    fn a_typed_diameter_stays_as_a_dimension() {
        let (mut ws, sketch) = circle();
        ws.apply_dim(DimEdit { sketch, entity: 0, kind: DimKind::Diameter, other: None, pair: None }, 12.0);
        assert_eq!(radius_and_kept(&ws), (6.0, vec![6.0]));
        ws.run("undo", json!({})).unwrap();
        assert_eq!(radius_and_kept(&ws), (4.0, vec![]));
    }

    /// Typed again, the circle keeps one dimension with the new value.
    #[test]
    fn typing_a_kept_diameter_again_changes_the_one_dimension() {
        let (mut ws, sketch) = circle();
        let edit = DimEdit { sketch, entity: 0, kind: DimKind::Diameter, other: None, pair: None };
        ws.apply_dim(edit, 12.0);
        ws.apply_dim(edit, 20.0);
        let (radius, kept) = radius_and_kept(&ws);
        // (The solve that keeps it lands within a hair of 10.)
        assert!((radius - 10.0).abs() < 1e-6 && kept == [10.0], "{radius} {kept:?}");
    }
}

#[cfg(test)]
mod typed_side_tests {
    use super::*;
    use crate::workspace::Workspace;
    use shapecraft_doc::{Constraint, Sketch};
    use std::sync::Arc;

    /// One rectangle in a sketch, nothing picked. Drawn from two corners, sides 0 to 3 are the bottom, the right, the top
    /// and the left.
    fn drawn(params: serde_json::Value) -> (Workspace, ItemId) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Side");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &params).unwrap();
        s.selection.clear();
        let sketch = s.active_sketch.unwrap();
        (Workspace::new(s, crate::settings::Settings::default()), sketch)
    }

    fn square() -> (Workspace, ItemId) {
        drawn(json!({"corner": [5, 5], "opposite": [15, 15]}))
    }

    fn size(sketch: ItemId, entity: u32, kind: DimKind) -> DimEdit {
        DimEdit { sketch, entity, kind, other: None, pair: None }
    }

    fn sketch(ws: &Workspace) -> &Sketch {
        ws.session.active_sketch().unwrap()
    }

    fn assert_corners(ws: &Workspace, want: [(f64, f64); 4], what: &str) {
        for (k, want) in want.into_iter().enumerate() {
            let SketchEntity::Line { a, .. } = sketch(ws).entities[k] else { panic!("{k}") };
            assert!(a.distance(DVec2::from(want)) < 1e-5, "{what}: corner {k} is at {a}, not {want:?}");
        }
    }

    /// The lengths kept as dimensions, each with its line.
    fn kept(ws: &Workspace) -> Vec<(u32, f64)> {
        let length = |c: &Constraint| if let Constraint::Distance { a, value, .. } = c { Some((a.entity(), *value)) } else { None };
        sketch(ws).constraints.iter().filter_map(length).collect()
    }

    /// Types a width of 40 that can't hold, on `side`: it's refused and leaves the sketch as it was.
    fn assert_refuses_40(ws: &mut Workspace, id: ItemId, side: u32) {
        let before = sketch(ws).clone();
        ws.toasts.clear();
        ws.apply_dim(size(id, side, DimKind::Width), 40.0);
        assert_eq!((&sketch(ws).entities, &sketch(ws).constraints), (&before.entities, &before.constraints), "side {side}");
        assert!(ws.toasts.iter().any(|t| t.failure.is_some()), "side {side}: it says why");
    }

    /// Holds the top corners 5 from (0, 15) and (20, 15): a width of 40 has no solution.
    fn hold_top_corners(ws: &mut Workspace) {
        for (x, corner) in [(0.0, 3), (20.0, 2)] {
            let spot = Element::origin_at(DVec2::new(x, 15.0)).unwrap();
            let elements = json!([spot, Element::Point { entity: corner, index: 0 }]);
            ws.session.execute("constrain", &json!({"kind": "point_distance", "value": 5, "elements": elements})).unwrap();
        }
    }

    #[test]
    fn a_rectangle_keeps_its_typed_width_when_its_distance_changes() {
        let (mut ws, id) = square();
        ws.apply_dim(size(id, 2, DimKind::Width), 8.0);
        ws.session.execute("line", &json!({"a": [-5, 5], "b": [-5, 15]})).unwrap();
        ws.session.execute("constrain", &json!({"kind": "lock", "entities": [4]})).unwrap();
        // Its left side held parallel to the locked line: a rectangle on its own turns to meet the distance.
        ws.session.execute("constrain", &json!({"kind": "parallel", "entities": [3, 4]})).unwrap();
        let pair = Some((Element::Point { entity: 4, index: 1 }, Element::Point { entity: 3, index: 0 }));
        for (gap, left) in [(10.0, 5.0), (5.0, 0.0), (6.0, 1.0)] {
            ws.apply_dim(DimEdit { sketch: id, entity: u32::MAX, kind: DimKind::PointDistance, other: None, pair }, gap);
            // ponytail: 1e-3, the solver leaves the free height a hair off with right angles in the sketch; back to
            // assert_corners once it lands on the nearest solution.
            let want = [(left, 5.0), (left + 8.0, 5.0), (left + 8.0, 15.0), (left, 15.0)];
            for (k, want) in want.into_iter().enumerate() {
                let SketchEntity::Line { a, .. } = sketch(&ws).entities[k] else { panic!("{k}") };
                assert!(a.distance(DVec2::from(want)) < 1e-3, "{gap} away: corner {k} is at {a}, not {want:?}");
            }
        }
    }

    #[test]
    fn a_typed_size_stays_on_its_side_and_one_undo_takes_it_back() {
        let wide = [(5.0, 5.0), (35.0, 5.0), (35.0, 15.0), (5.0, 15.0)];
        let high = [(5.0, 5.0), (15.0, 5.0), (15.0, 35.0), (5.0, 35.0)];
        for (side, kind, corners) in
            [(0, DimKind::Width, wide), (1, DimKind::Height, high), (2, DimKind::Width, wide), (3, DimKind::Height, high)]
        {
            let (mut ws, id) = square();
            let before = sketch(&ws).clone();
            ws.apply_dim(size(id, side, kind), 30.0);
            assert_corners(&ws, corners, &format!("side {side}"));
            assert_eq!(kept(&ws), vec![(side, 30.0)]);
            ws.session.execute("undo", &json!({})).unwrap();
            assert_eq!((&sketch(&ws).entities, &sketch(&ws).constraints), (&before.entities, &before.constraints), "side {side}");
        }
    }

    #[test]
    fn turned_and_centered_rectangles_keep_a_typed_width_where_they_are() {
        let turned = [(5.0, 5.0), (29.0, 23.0), (23.0, 31.0), (-1.0, 13.0)];
        let centered = [(-15.0, -5.0), (15.0, -5.0), (15.0, 5.0), (-15.0, 5.0)];
        for (params, corners) in
            [(json!({"points": [[5, 5], [21, 17], [15, 25]]}), turned), (json!({"center": [0, 0], "size": [20, 10]}), centered)]
        {
            let (mut ws, id) = drawn(params.clone());
            ws.apply_dim(size(id, 2, DimKind::Width), 30.0);
            assert_corners(&ws, corners, &params.to_string());
            assert_eq!(kept(&ws), vec![(2, 30.0)], "{params}");
        }
    }

    /// Typed on the side across from it, or on the kept value itself (a length).
    #[test]
    fn typing_a_kept_width_again_changes_the_one_dimension() {
        let (mut ws, id) = square();
        for (side, kind, value) in [(2, DimKind::Width, 30.0), (0, DimKind::Width, 25.0), (2, DimKind::Length, 12.0)] {
            ws.apply_dim(size(id, side, kind), value);
            let [(on, is)] = kept(&ws)[..] else { panic!("{value}: {:?}", kept(&ws)) };
            assert!(on == 2 && (is - value).abs() < 1e-9, "{value}: {is} on {on}");
        }
        ws.apply_dim(size(id, 1, DimKind::Height), 7.0);
        assert_corners(&ws, [(5.0, 5.0), (17.0, 5.0), (17.0, 12.0), (5.0, 12.0)], "12 by 7");
        assert_eq!(kept(&ws).len(), 2);
    }

    #[test]
    fn typing_the_size_a_side_already_has_keeps_it() {
        let (mut ws, id) = square();
        ws.apply_dim(size(id, 2, DimKind::Width), 10.0);
        assert_eq!(kept(&ws), vec![(2, 10.0)]);
        ws.session.execute("undo", &json!({})).unwrap();
        assert!(kept(&ws).is_empty());
        assert_eq!(sketch(&ws).entities.len(), 4, "undo leaves the rectangle");
    }

    #[test]
    fn a_width_that_cant_hold_is_refused() {
        let (mut ws, id) = square();
        hold_top_corners(&mut ws);
        let depth = ws.session.undo_depth();
        assert_refuses_40(&mut ws, id, 2);
        assert_eq!(ws.session.undo_depth(), depth, "no step is left to undo");
    }

    /// The same once the undo list is as long as it gets, when a new step no longer makes it longer. The next undo
    /// takes back the step before it.
    #[test]
    fn a_width_that_cant_hold_is_refused_after_many_steps() {
        let (mut ws, id) = square();
        hold_top_corners(&mut ws);
        ws.session.execute("circle", &json!({"center": [60, 60], "radius": 1})).unwrap();
        for k in 1..=250 {
            ws.apply_dim(size(id, 4, DimKind::Radius), 1.0 + f64::from(k));
        }
        assert!(ws.session.undo_depth() < 250, "the list is full");
        assert_refuses_40(&mut ws, id, 2);
        ws.session.execute("undo", &json!({})).unwrap();
        let SketchEntity::Circle { radius, .. } = sketch(&ws).entities[4] else { panic!() };
        assert!((radius - 250.0).abs() < 1e-9, "{radius}");
    }

    #[test]
    fn a_kept_width_refuses_a_value_that_cant_hold() {
        let (mut ws, id) = square();
        ws.apply_dim(size(id, 2, DimKind::Width), 10.0);
        hold_top_corners(&mut ws);
        let depth = ws.session.undo_depth();
        for side in [2, 0] {
            assert_refuses_40(&mut ws, id, side);
        }
        assert_eq!(ws.session.undo_depth(), depth, "no step is left to undo");
        assert_eq!(kept(&ws), vec![(2, 10.0)]);
    }

    #[test]
    fn a_square_held_equal_takes_a_typed_width_on_both_sides() {
        let (mut ws, id) = square();
        ws.session.execute("constrain", &json!({"kind": "equal", "entities": [0, 1]})).unwrap();
        ws.apply_dim(size(id, 2, DimKind::Width), 30.0);
        for e in &sketch(&ws).entities {
            let SketchEntity::Line { a, b } = e else { panic!("{e:?}") };
            assert!((a.distance(*b) - 30.0).abs() < 1e-5, "{e:?}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod dimension_plane_tests {
    use super::*;
    use egui::{Rect, pos2, vec2};
    use glam::DVec3;
    use std::sync::Arc;

    #[test]
    fn dimension_plane_keeps_rectangle_extensions_on_the_owning_plane() {
        let mut session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Rectangle");
        session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        session.execute("rectangle", &json!({"corner": [0, 0], "opposite": [35, 10]})).unwrap();
        for (entity, value) in [(0, 35), (1, 10)] {
            session.execute("constrain", &json!({"kind": "distance", "entities": [entity], "value": value})).unwrap();
        }
        let active = session.active_sketch;
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(pos2(37.0, 22.0), vec2(1000.0, 800.0));
        let planes = [
            SketchPlane::XY,
            SketchPlane::XZ,
            SketchPlane::YZ,
            SketchPlane::from_normal(DVec3::ZERO, DVec3::new(1.0, -2.0, 3.0)).unwrap(),
            SketchPlane::on_face(DVec3::new(3.0, 9.0, 17.0), DVec3::new(1.0, -2.0, 3.0), shapecraft_doc::FaceAxes::Views).unwrap(),
        ];
        for ortho in [1.0, 0.0] {
            ws.camera = shapecraft_render::Camera { ortho, ..Default::default() };
            let offset = 70.0 * ws.camera.world_per_pixel(ws.size().y);
            for (k, plane) in planes.into_iter().enumerate() {
                ws.session.doc.sketches[0].plane = plane;
                for active in [active, None] {
                    ws.session.active_sketch = active;
                    let (dims, _) = ws.driving_dims();
                    assert_eq!(dims.len(), 2);
                    for (d, direction) in dims.into_iter().zip([-DVec2::Y, DVec2::X]) {
                        let DimLine::Linear(LinearDim { ends, dim, .. }) = d.line else {
                            panic!("expected a rectangle side");
                        };
                        // Each extension runs along the neighbouring side in the plane, both the same length.
                        let ext = [0, 1].map(|i| on_plane(&ws, plane, dim[i]) - on_plane(&ws, plane, ends[i]));
                        for e in ext {
                            assert!(e.dot(direction) > 0.0, "{ortho} {plane:?} {direction}: {e} points inwards");
                            assert!(e.perp_dot(direction).abs() < 1e-4 * e.length(), "{ortho} {plane:?} {direction}: {e} leaves the side");
                        }
                        assert!((ext[0].length() - ext[1].length()).abs() < 1e-4 * ext[0].length(), "{ortho} {plane:?}: {ext:?}");
                        if ortho == 1.0 {
                            for (end, p) in ends.into_iter().zip(dim) {
                                let (eye, ray) = ws.camera.ray(ws.local(end), ws.size());
                                let base = plane.intersect_ray(eye, ray).unwrap();
                                let world = base + (plane.x * direction.x + plane.y * direction.y) * offset;
                                assert!((world - plane.origin).dot(plane.normal()).abs() < 1e-8);
                                assert!(p.distance(ws.to_screen(world).unwrap()) < 0.01, "{plane:?}, {direction}: {p:?}");
                            }
                        }
                        if k == 0 {
                            // Not square to the side on screen: the oblique view slants the neighbouring side.
                            let (side, out) = ((ends[1] - ends[0]).normalized(), (dim[0] - ends[0]).normalized());
                            assert!(side.dot(out).abs() > 0.2, "{ortho} {direction}: drawn square to the side on screen");
                        }
                    }
                }
            }
        }
    }

    /// Where a screen point lands on `plane`, in its coordinates.
    fn on_plane(ws: &Workspace, plane: SketchPlane, p: Pos2) -> DVec2 {
        let (eye, ray) = ws.camera.ray(ws.local(p), ws.size());
        plane.to_local(plane.intersect_ray(eye, ray).unwrap())
    }

    fn tilted() -> SketchPlane {
        SketchPlane::on_face(DVec3::new(3.0, 2.0, 11.0), DVec3::new(1.0, -2.0, 3.0), shapecraft_doc::FaceAxes::Views).unwrap()
    }

    /// A workspace with these lines in its sketch on [`tilted`], the sketch closed.
    fn closed_lines(lines: &[[DVec2; 2]]) -> Workspace {
        let mut ws = oblique_workspace(&[]);
        let sk = &mut ws.session.doc.sketches[0];
        sk.plane = tilted();
        sk.entities = lines.iter().map(|&[a, b]| SketchEntity::Line { a, b }).collect();
        ws.session.active_sketch = None;
        ws
    }

    #[test]
    fn dimension_plane_point_distances_and_gaps_extend_along_the_plane() {
        let (p, q) = (Element::Point { entity: 0, index: 0 }, Element::Point { entity: 1, index: 1 });
        let (first, second) = (Element::Segment { entity: 0, index: 0 }, Element::Segment { entity: 1, index: 0 });
        let foot = Element::Point { entity: 1, index: 0 };
        // (what is measured, its value, the model ends or None for the lines' far ends, the extension direction)
        let fixtures = [
            (p, q, 436f64.sqrt(), Some([DVec2::ZERO, DVec2::new(20.0, 6.0)]), DVec2::new(20.0, 6.0).perp()),
            (foot, first, 6.0, Some([DVec2::new(0.0, 6.0), DVec2::ZERO]), DVec2::X),
            (first, second, 6.0, None, DVec2::X),
        ];
        for ortho in [1.0, 0.0] {
            for &(a, b, value, model, direction) in &fixtures {
                let mut ws = closed_lines(&[[DVec2::ZERO, DVec2::new(20.0, 0.0)], [DVec2::new(0.0, 6.0), DVec2::new(20.0, 6.0)]]);
                ws.camera.ortho = ortho;
                ws.session.doc.sketches[0].constraints = vec![Constraint::PointDistance { a, b, value, spot: None }];
                let dims = ws.point_dims();
                let [d] = &dims[..] else { panic!("{ortho} {a:?} {b:?}: {} dimensions", dims.len()) };
                assert!((d.value - value).abs() < 1e-9, "{a:?} {b:?}: {}", d.value);
                let local = |s| on_plane(&ws, tilted(), s);
                let ends = d.linear.ends.map(local);
                match model {
                    Some(model) => {
                        for (end, want) in ends.into_iter().zip(model) {
                            assert!(end.distance(want) < 1e-4, "{ortho} {a:?} {b:?}: {end} not at {want}");
                        }
                    }
                    None => assert!((ends[0].y.abs() < 1e-4) && (ends[1].y - 6.0).abs() < 1e-4, "{ortho}: {ends:?} off the lines"),
                }
                for (end, tip) in ends.into_iter().zip(d.linear.dim.map(local)) {
                    let e = tip - end;
                    assert!(e.length() > 1e-3 && e.perp_dot(direction).abs() < 1e-4 * e.length(), "{ortho} {a:?} {b:?}: {e}");
                }
            }
        }
    }

    #[test]
    fn dimension_plane_offset_value_lifts_within_the_plane() {
        for ortho in [1.0, 0.0] {
            let mut ws = oblique_workspace(&[
                ("circle", json!({"center": [0, 0], "radius": 15})),
                ("offset_edge", json!({"entities": [0], "distance": 5.0, "dimension": true, "at": [12, -9]})),
            ]);
            ws.camera.ortho = ortho;
            ws.session.doc.sketches[0].plane = tilted();
            ws.session.active_sketch = None;
            let sk = &ws.session.doc.sketches[0];
            let c = sk.constraints.iter().find(|c| matches!(c, Constraint::Offset { .. })).unwrap();
            let (from, to) = shapecraft_doc::constraints::offset_ends(&sk.entities, c).unwrap();
            let dims = ws.offset_dims();
            let [d] = &dims[..] else { panic!("{} offsets", dims.len()) };
            assert!((d.value - 5.0).abs() < 1e-9);
            for (end, want) in d.span.ends.into_iter().zip([from, to]) {
                assert!(on_plane(&ws, tilted(), end).distance(want) < 1e-4, "{ortho}: {end:?} not at {want}");
            }
            // The value sits beside the dimension's middle, square to it in the plane.
            let lift = on_plane(&ws, tilted(), d.span.label) - from.midpoint(to);
            assert!(lift.length() > 1e-3 && lift.dot((to - from).normalize()).abs() < 1e-4 * lift.length(), "{ortho}: {lift}");
        }
    }

    /// Draws three frames with the pointer at the view's center from the second on; the last one's shapes.
    fn painted(ws: &mut Workspace) -> Vec<egui::epaint::ClippedShape> {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0));
        let mut shapes = Vec::new();
        for k in 0..3 {
            let events = if k == 0 { Vec::new() } else { vec![egui::Event::PointerMoved(ws.view_rect.center())] };
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        shapes
    }

    #[test]
    fn dimension_plane_slot_preview_measures_along_the_plane() {
        let (a, b) = (DVec2::new(-12.0, 3.0), DVec2::new(14.0, 3.0));
        let plane = SketchPlane::XZ;
        let mut ws = oblique_workspace(&[]);
        ws.session.doc.sketches[0].plane = plane;
        ws.tool = crate::workspace::tools::Tool::Slot { middle: false, a: Some(a), b: Some(b), length: None, radius: None };
        let segments: Vec<[Pos2; 2]> = painted(&mut ws)
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::LineSegment { points, .. } => Some(points),
                _ => None,
            })
            .collect();
        assert!(matches!(ws.tool, crate::workspace::tools::Tool::Slot { .. }), "{:?}", ws.tool);
        let screen = |p: DVec2| ws.to_screen(plane.to_world(p)).unwrap();
        let across = (b - a).perp();
        let along_plane = |[s, t]: [Pos2; 2]| {
            let e = on_plane(&ws, plane, t) - on_plane(&ws, plane, s);
            e.length() > 1e-3 && e.perp_dot(across).abs() < 1e-3 * e.length()
        };
        // The length's extension lines start 3 px out from each end and run across the slot in its plane.
        for end in [a, b] {
            let at = screen(end);
            let extension = segments.iter().find(|&&[s, _]| (s.distance(at) - 3.0).abs() < 0.5);
            let Some(&[s, t]) = extension else { panic!("no extension line at {end}: {segments:?}") };
            assert!(along_plane([s, t]), "{end}: extension {s:?}→{t:?} leaves the plane's cross direction");
            let axis = (screen(b) - screen(a)).normalized();
            assert!(axis.dot((t - s).normalized()).abs() > 0.1, "{end}: drawn square to the slot on screen");
        }
        // The radius leader starts on the rim straight across from the second end and runs on across the slot.
        let leader = segments.iter().find(|&&[s, _]| {
            let rim = on_plane(&ws, plane, s) - b;
            s.distance(screen(b)) > 5.0 && rim.perp_dot(across).abs() < 1e-3 * rim.length()
        });
        assert!(leader.is_some_and(|&l| along_plane(l)), "no radius leader across the slot at {b}: {segments:?}");
    }

    #[test]
    fn dimension_plane_tiny_geometry_draws_nothing_unbounded() {
        let tiny = 1e-7;
        let mut ws = closed_lines(&[[DVec2::ZERO, DVec2::new(tiny, 0.0)], [DVec2::new(0.0, tiny), DVec2::new(tiny, tiny)]]);
        let sk = &mut ws.session.doc.sketches[0];
        let sketch = sk.id;
        sk.entities.extend([
            SketchEntity::Circle { center: DVec2::ZERO, radius: tiny },
            SketchEntity::Polygon { center: DVec2::ZERO, radius: tiny, sides: 6, angle: 0.0, inner: false },
            SketchEntity::Ellipse { center: DVec2::ZERO, rx: tiny, ry: tiny / 2.0, angle: 0.0 },
            SketchEntity::Arc { a: DVec2::new(tiny, 0.0), mid: DVec2::new(0.0, tiny), b: DVec2::new(-tiny, 0.0) },
        ]);
        let (p, q) = (Element::Point { entity: 0, index: 0 }, Element::Point { entity: 0, index: 1 });
        let (first, second) = (Element::Segment { entity: 0, index: 0 }, Element::Segment { entity: 1, index: 0 });
        sk.constraints = vec![
            Constraint::PointDistance { a: p, b: q, value: tiny, spot: None },
            Constraint::PointDistance { a: Element::Point { entity: 1, index: 0 }, b: first, value: tiny, spot: None },
            Constraint::PointDistance { a: first, b: second, value: tiny, spot: None },
            Constraint::Distance { a: first, value: tiny, along: shapecraft_doc::Along::Absolute, spot: None },
            Constraint::Radius { a: Element::Curve { entity: 2 }, value: tiny, spot: None },
            Constraint::Radius { a: Element::Curve { entity: 5 }, value: tiny, spot: None },
        ];
        for ortho in [1.0, 0.0] {
            ws.camera.ortho = ortho;
            for active in [None, Some(sketch)] {
                ws.session.active_sketch = active;
                ws.session.selection = (0..6).map(|entity| Pick::SketchEntity { sketch, entity }).collect();
                assert!(ws.point_dims().is_empty(), "{ortho}: a sub-pixel distance was drawn");
                let mut points: Vec<Pos2> = ws.driving_dims().0.into_iter().chain(ws.entity_dims()).map(|d| d.label).collect();
                points.extend(ws.angle_dims().into_iter().flat_map(|a| a.path.into_iter().chain([a.label])));
                points.extend(ws.offset_dims().into_iter().flat_map(|o| o.span.ends.into_iter().chain([o.span.label])));
                let reach = ws.view_rect.expand(ws.view_rect.width() * 10.0);
                assert!(points.iter().all(|p| p.is_finite() && reach.contains(*p)), "{ortho} {active:?}: {points:?}");
                painted(&mut ws);
            }
        }
    }

    fn oblique_workspace(commands: &[(&str, serde_json::Value)]) -> Workspace {
        let mut session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Dimensions");
        session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        for (id, args) in commands {
            session.execute(id, args).unwrap();
        }
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(pos2(55.0, 29.0), vec2(1200.0, 900.0));
        ws.camera = shapecraft_render::Camera::default();
        ws
    }

    #[test]
    fn dimension_plane_circle_endpoints_touch_rim() {
        let center = DVec2::new(8.0, 4.0);
        for radius in [0.3, 6.0] {
            for saved in [false, true] {
                let mut ws = oblique_workspace(&[("circle", json!({"center": [8, 4], "radius": radius}))]);
                let sketch = ws.session.active_sketch.unwrap();
                ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
                if saved {
                    ws.session.execute("constrain", &json!({"kind": "radius", "entities": [0], "value": radius})).unwrap();
                    ws.session.active_sketch = None;
                }
                for always_radius in [false, true] {
                    ws.settings.circular_annotations = if always_radius { "Always Radius".into() } else { "Diameter".into() };
                    let dims = if saved { ws.driving_dims().0 } else { ws.entity_dims() };
                    let [d] = &dims[..] else { panic!("one circle dimension") };
                    let (a, b) = match d.line {
                        DimLine::Span(span) => {
                            assert!((span.model[1].distance(center) - radius).abs() < 1e-6);
                            let [a, b] = span.ends;
                            (a, b)
                        }
                        _ => panic!("expected a displayed circle measurement"),
                    };
                    let local = |p| {
                        let (o, ray) = ws.camera.ray(ws.local(p), ws.size());
                        SketchPlane::XY.to_local(SketchPlane::XY.intersect_ray(o, ray).unwrap())
                    };
                    let (a, b) = (local(a), local(b));
                    assert!((b.distance(center) - radius).abs() < 1e-5, "{b:?} misses the rim");
                    if always_radius {
                        assert!(a.distance(center) < 1e-5);
                        assert_eq!(d.kind, DimKind::Radius);
                        assert!((d.value - radius).abs() < 1e-9);
                    } else {
                        assert!((a.distance(center) - radius).abs() < 1e-5);
                        assert!(a.midpoint(b).distance(center) < 1e-5);
                        assert!((d.value - radius * 2.0).abs() < 1e-9);
                    }
                }
            }
        }
    }

    #[test]
    fn dimension_plane_angle_uses_model_rays() {
        let mut ws = oblique_workspace(&[("line", json!({"a": [0, 0], "b": [20, 0]})), ("line", json!({"a": [0, 0], "b": [0, 20]}))]);
        let sketch = ws.session.active_sketch.unwrap();
        ws.session.selection = [0, 1].map(|entity| Pick::SketchEntity { sketch, entity }).into();
        for saved in [false, true] {
            if saved {
                ws.session.execute("constrain", &json!({"kind": "angle", "entities": [0, 1], "value": 90})).unwrap();
                ws.session.active_sketch = None;
            }
            let angles = ws.angle_dims();
            let [angle] = &angles[..] else { panic!("one angle") };
            assert!((angle.degrees - 90.0).abs() < 1e-6);
            let r = ws.camera.world_per_pixel(ws.size().y) * f64::from(ANGLE_RADIUS);
            for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let p = DVec2::from_angle(std::f64::consts::FRAC_PI_2 * f64::from(t)) * r;
                assert!(angle.arc.at(f64::from(t)).distance(p) < 1e-6);
                let projection = PlaneProjection::new(&ws, angle.plane, angle.arc.center).unwrap();
                assert!(
                    projection.project(angle.arc.at(f64::from(t))).unwrap().distance(ws.to_screen(SketchPlane::XY.to_world(p)).unwrap())
                        < 0.01
                );
            }
        }
    }

    #[test]
    fn dimension_plane_suppresses_an_angle_when_its_arc_crosses_the_near_clip() {
        let pitch: f64 = 0.2;
        let behind = 100.0 - 1.028;
        let y = -behind * pitch.cos();
        let mut ws =
            oblique_workspace(&[("line", json!({"a": [0, y], "b": [0, y - 0.05]})), ("line", json!({"a": [0, y], "b": [0.05, y]}))]);
        let sketch = ws.session.active_sketch.unwrap();
        ws.session.selection = [0, 1].map(|entity| Pick::SketchEntity { sketch, entity }).into();
        ws.camera = shapecraft_render::Camera {
            target: DVec3::new(0.0, 0.0, -behind * pitch.sin()),
            yaw: 0.0,
            pitch,
            distance: 100.0,
            ..Default::default()
        };
        assert!(ws.angle_dims().is_empty(), "the angle label was kept after its arc crossed the near clip");
    }

    #[test]
    fn dimension_plane_selected_curves_keep_model_radii_and_units() {
        let mut ws = oblique_workspace(&[]);
        let sk = &mut ws.session.doc.sketches[0];
        let sketch = sk.id;
        let plane = SketchPlane::on_face(DVec3::new(3.0, 2.0, 11.0), DVec3::new(1.0, -2.0, 3.0), shapecraft_doc::FaceAxes::Views).unwrap();
        sk.plane = plane;
        let c = DVec2::new(4.0, 3.0);
        sk.entities = vec![
            SketchEntity::Ellipse { center: c, rx: 25.4, ry: 6.35, angle: std::f64::consts::FRAC_PI_2 },
            SketchEntity::Polygon { center: c, radius: 12.7, sides: 5, angle: 0.0, inner: false },
            SketchEntity::Arc { a: c + DVec2::X * 12.7, mid: c + DVec2::Y * 12.7, b: c - DVec2::X * 12.7 },
        ];
        for (entity, fields) in [
            (0, vec![(DimKind::EllipseX, 25.4, c + DVec2::Y * 25.4), (DimKind::EllipseY, 6.35, c - DVec2::X * 6.35)]),
            (1, vec![(DimKind::Radius, 12.7, c + DVec2::X * 12.7)]),
            (2, vec![(DimKind::Radius, 12.7, c + DVec2::from_angle(0.08 * std::f64::consts::PI) * 12.7)]),
        ] {
            ws.session.selection = vec![Pick::SketchEntity { sketch, entity }];
            for units in [shapecraft_doc::Units::Millimeter, shapecraft_doc::Units::Inch] {
                ws.session.doc.units = units;
                let dims = ws.entity_dims();
                assert_eq!(dims.len(), fields.len());
                for (kind, value, rim) in &fields {
                    let d = dims.iter().find(|d| d.kind == *kind).unwrap();
                    let DimLine::Span(span) = d.line else {
                        panic!("expected a radius");
                    };
                    assert!((d.value - value).abs() < 1e-8);
                    assert!(span.model[0].distance(c) < 1e-8 && span.model[1].distance(*rim) < 1e-8);
                    assert!(span.ends[1].distance(ws.to_screen(plane.to_world(*rim)).unwrap()) < 0.01);
                    assert!(span.label.distance(ws.to_screen(plane.to_world(span.text.anchor)).unwrap()) < 0.01);
                    assert_eq!(format_length(d.value, units), format_length(*value, units));
                }
            }
        }
        let a = c + DVec2::X * 12.7;
        let b = c - DVec2::X * 12.7;
        let arc = model_arc(a, c + DVec2::Y * 12.7, b).unwrap();
        assert!((arc.sweep - std::f64::consts::PI).abs() < 1e-8);
        assert!(arc.at(0.5).distance(c + DVec2::Y * 12.7) < 1e-8);
        assert!(model_arc(a, a, b).is_none());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod moved_tests {
    use egui::Context;
    use serde_json::Value;
    use shapecraft_render::StandardView;

    use super::super::in_app::{look_from, screen, sketch_with, tap};
    use super::super::paint::{clear_of_rim, line_under};
    use super::*;
    use egui::vec2;

    fn side(entity: u32) -> Value {
        json!({"kind": "segment", "entity": entity, "index": 0})
    }

    /// An open sketch made with these commands, seen straight from above.
    fn sketch(steps: &[Value]) -> (Workspace, Context) {
        let (mut ws, ctx) = sketch_with(steps);
        look_from(&ctx, &mut ws, StandardView::Top);
        (ws, ctx)
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> Value {
        json!(["line", {"a": a, "b": b}])
    }

    fn keep(p: Value) -> Value {
        json!(["constrain", p])
    }

    fn place(p: Value) -> Value {
        json!(["place_dimension", p])
    }

    #[track_caller]
    fn near(got: Pos2, want: Pos2) {
        assert!(got.distance(want) < 0.5, "{got:?} is not {want:?}");
    }

    #[track_caller]
    fn near_both(got: [Pos2; 2], want: [Pos2; 2]) {
        near(got[0], want[0]);
        near(got[1], want[1]);
    }

    /// The one kept length or diameter's dimension line and value.
    fn driving(ws: &Workspace) -> ([Pos2; 2], Pos2) {
        let dims = ws.driving_dims().0;
        let [d] = &dims[..] else { panic!("{} dimensions", dims.len()) };
        match d.line {
            DimLine::Linear(l) => (l.dim, d.label),
            DimLine::Span(s) => (s.ends, d.label),
        }
    }

    /// The one distance's dimension line and value.
    fn distance(ws: &Workspace) -> ([Pos2; 2], Pos2) {
        let dims = ws.point_dims();
        let [d] = &dims[..] else { panic!("{} dimensions", dims.len()) };
        (d.linear.dim, d.linear.label)
    }

    /// Two picked lines that don't touch show their angle where they'd meet, with a thin line from each to there; parallel
    /// ones show none (#171).
    /// "Type" beside a polygon's radius opens its Radius Type; the inner radius is shown, typed and kept, also when the
    /// number of sides changes (#169).
    #[test]
    fn a_polygon_takes_its_inner_radius() {
        use crate::workspace::badges::Badge;
        // Left of the middle: with History open its radius's "Type" would lie under the constraint column's labels.
        let (mut ws, ctx) = sketch(&[json!(["polygon", {"center": [-15, 0], "radius": 10, "sides": 4, "angle": 0}])]);
        // The columns slide in unless the system's Reduce Motion is on: let them settle, as they would before a click.
        super::super::in_app::pass(&ctx, &mut ws, 2.0);
        let sketch = ws.session.active_sketch.unwrap();
        let badge = Badge::RadiusType { sketch, entity: 0 };
        let radius = |ws: &Workspace| ws.shown_entity_dims().into_iter().chain(ws.driving_dims().0).find(|d| d.kind == DimKind::Radius);
        // A corner picked alone shows the radius.
        ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 2 }];
        let DimLine::Span(span) = radius(&ws).unwrap().line else { panic!() };
        let at = PlaneProjection::new(&ws, span.plane, DVec2::ZERO).unwrap().project(span.badge.unwrap().anchor).unwrap();
        tap(&ctx, &mut ws, at);
        assert_eq!(ws.badge_menu.map(|m| m.0), Some(badge), "Type at {at:?}");
        assert_eq!(ws.badge_current(badge), Some(0));
        ws.badge_menu = None;
        ws.badge_pick(badge, 1);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        let d = radius(&ws).unwrap();
        assert!((d.value - 10.0 / 2f64.sqrt()).abs() < 1e-9 && d.prefix == "r ", "{}", d.value);
        ws.apply_dim(DimEdit { sketch, entity: 0, kind: DimKind::Radius, other: None, pair: None }, 5.0);
        ws.session.selection.clear();
        for sides in [4, 8] {
            ws.apply_dim(DimEdit { sketch, entity: 0, kind: DimKind::Sides, other: None, pair: None }, f64::from(sides));
            let d = radius(&ws).unwrap();
            assert!((d.value - 5.0).abs() < 1e-9 && d.dimension.is_some(), "{sides}: {}", d.value);
        }
        ws.badge_pick(badge, 0);
        let outer = 5.0 / (std::f64::consts::PI / 8.0).cos();
        assert!((radius(&ws).unwrap().value - outer).abs() < 1e-9);
    }

    /// A polygon just drawn shows how many sides it has; a click on that opens it to type another number, in inches too.
    /// Picked later it shows only its radius (#169).
    #[test]
    fn a_polygons_sides_are_typed() {
        let (mut ws, ctx) = sketch(&[json!(["polygon", {"center": [0, 0], "radius": 10, "sides": 5, "angle": 0}])]);
        ws.session.doc.units = shapecraft_doc::Units::Inch;
        let sketch = ws.session.active_sketch.unwrap();
        let pick = vec![Pick::SketchEntity { sketch, entity: 0 }];
        let label = |ws: &Workspace| ws.shown_entity_dims().into_iter().find(|d| d.kind == DimKind::Sides).map(|d| (d.value, d.label));
        ws.session.selection = pick.clone();
        assert_eq!(label(&ws), None);
        ws.session.selection.clear();
        ws.just_drawn = pick;
        let (value, at) = label(&ws).unwrap();
        assert_eq!(value, 5.0);
        assert!(at.x < screen(&ws, DVec2::new(-9.0, 0.0)).x, "across from its first corner: {at:?}");
        tap(&ctx, &mut ws, at);
        assert!(matches!(ws.dim_edit, Some(DimEdit { entity: 0, kind: DimKind::Sides, .. })), "{:?}", ws.dim_edit);
        ws.numeric = Some("12".into());
        ws.commit_dim_edit();
        let polygon = |ws: &Workspace| ws.session.doc.sketch(sketch).unwrap().entities[0].clone();
        let want = |sides| SketchEntity::Polygon { center: DVec2::ZERO, radius: 10.0, sides, angle: 0.0, inner: false };
        assert_eq!(polygon(&ws), want(12));
        for (typed, sides) in [(2.0, 3), (7.4, 7), (1e9, SketchEntity::MAX_SIDES)] {
            ws.apply_dim(DimEdit { sketch, entity: 0, kind: DimKind::Sides, other: None, pair: None }, typed);
            assert_eq!(polygon(&ws), want(sides));
        }
        ws.run("undo", json!({})).unwrap();
        assert_eq!(polygon(&ws), want(7));
    }

    #[test]
    fn an_angle_being_typed_leaves_its_first_lines_length_without_a_field() {
        let (ws, _) = sketch(&[
            line([0.0, 0.0], [41.0, 0.0]),
            line([0.0, 0.0], [0.0, 6.0]),
            keep(json!({"kind": "distance", "entities": [0], "value": 41})),
        ]);
        let sketch = ws.session.active_sketch.unwrap();
        let (dims, _) = ws.driving_dims();
        let length = dims.iter().find(|d| d.entity == 0 && d.kind == DimKind::Length).expect("the kept length");
        let angle = DimEdit { sketch, entity: 0, kind: DimKind::Angle, other: Some(1), pair: None };
        let own = DimEdit { sketch, entity: 0, kind: DimKind::Length, other: None, pair: None };
        assert!(!takes_typed_value(&angle, length), "an angle edit opens no field on the length");
        assert!(takes_typed_value(&own, length), "a length edit still opens its own field");
    }

    #[test]
    fn a_polygons_sides_being_typed_leave_its_kept_radius_without_a_field() {
        let (ws, _) = sketch(&[
            json!(["polygon", {"center": [0, 0], "radius": 10, "sides": 5, "angle": 0}]),
            keep(json!({"kind": "radius", "entities": [0], "value": 10})),
        ]);
        let sketch = ws.session.active_sketch.unwrap();
        let (dims, _) = ws.driving_dims();
        let radius = dims.iter().find(|d| d.entity == 0).expect("the kept radius");
        let sides = DimEdit { sketch, entity: 0, kind: DimKind::Sides, other: None, pair: None };
        let own = DimEdit { sketch, entity: 0, kind: radius.kind, other: None, pair: None };
        assert!(!takes_typed_value(&sides, radius), "a sides edit opens no field on the radius");
        assert!(takes_typed_value(&own, radius), "a radius edit still opens its own field");
    }

    #[test]
    fn picked_lines_apart_show_their_angle() {
        let (mut ws, _) = sketch(&[line([10.0, 0.0], [30.0, 0.0]), line([8.0, 8.0], [20.0, 20.0]), line([0.0, -5.0], [9.0, -5.0])]);
        let sketch = ws.session.active_sketch.unwrap();
        let mut angles = |picked: [u32; 2]| {
            ws.session.selection = picked.map(|entity| Pick::SketchEntity { sketch, entity }).to_vec();
            (ws.angle_dims(), screen(&ws, DVec2::ZERO), screen(&ws, DVec2::new(10.0, 0.0)))
        };
        let (dims, corner, end) = angles([0, 1]);
        let [d] = &dims[..] else { panic!("{} angles", dims.len()) };
        assert!((d.degrees - 45.0).abs() < 1e-9 && d.arc.center.length() < 1e-9, "{} at {}", d.degrees, d.arc.center);
        near_both(d.leads[0].unwrap(), [end, corner]);
        assert!(d.leads[1].is_some());
        assert!(angles([0, 2]).0.is_empty());
    }

    #[test]
    fn a_moved_length_is_drawn_where_it_was_put() {
        let (mut ws, ctx) = sketch(&[
            line([0.0, 0.0], [20.0, 0.0]),
            keep(json!({"kind": "distance", "entities": [0], "value": 20})),
            place(json!({"kind": "distance", "elements": [side(0)], "along": 0.25, "out": 6})),
        ]);
        let check = |ws: &Workspace| {
            let (dim, label) = driving(ws);
            near_both(dim, [(0.0, 6.0), (20.0, 6.0)].map(|(x, y)| screen(ws, DVec2::new(x, y))));
            near(label, screen(ws, DVec2::new(5.0, 6.0)));
        };
        check(&ws);
        let (width, size) = (|ws: &Workspace| driving(ws).0[0].distance(driving(ws).0[1]), ws.size());
        let before = width(&ws);
        ws.camera.zoom_at(2.0, size / 2.0, size);
        assert!((width(&ws) / before - 0.5).abs() < 0.05, "zoomed out: {} {before}", width(&ws));
        check(&ws);
        look_from(&ctx, &mut ws, StandardView::Bottom);
        check(&ws);
    }

    #[test]
    fn a_moved_diameter_is_drawn_where_it_was_put() {
        let (ws, _) = sketch(&[
            json!(["circle", {"center": [0, 0], "radius": 10}]),
            keep(json!({"kind": "radius", "entities": [0], "value": 10})),
            place(json!({"kind": "radius", "elements": [{"kind": "curve", "entity": 0}], "along": 1.8, "angle": 90})),
        ]);
        let (dim, label) = driving(&ws);
        near_both(dim, [screen(&ws, DVec2::new(0.0, -10.0)), screen(&ws, DVec2::new(0.0, 10.0))]);
        near(label, screen(&ws, DVec2::new(0.0, 18.0)));
    }

    /// Too small on screen for its value: the value waits outside, where both arrowheads stay clear of it.
    #[test]
    fn a_small_circles_moved_value_waits_outside() {
        let (ws, _) = sketch(&[
            json!(["circle", {"center": [0, 0], "radius": 0.5}]),
            keep(json!({"kind": "radius", "entities": [0], "value": 0.5})),
            place(json!({"kind": "radius", "elements": [{"kind": "curve", "entity": 0}], "along": 0.4, "angle": 0})),
        ]);
        let (dim, label) = driving(&ws);
        let radius = dim[0].distance(dim[1]) / 2.0;
        assert!(radius < 30.0, "{radius}");
        // "Ø 1 mm" is about 43 px wide; 5 px beside it and 9 px of arrowhead.
        let want = dim[1] + vec2(9.0 + 5.0 + 21.6, 0.0);
        near(label, want);
    }

    #[test]
    fn a_moved_gap_is_drawn_where_it_was_put() {
        let (ws, _) = sketch(&[
            line([0.0, 0.0], [0.0, 20.0]),
            line([15.0, 0.0], [15.0, 30.0]),
            keep(json!({"kind": "point_distance", "value": 15, "elements": [side(0), side(1)]})),
            place(json!({"kind": "point_distance", "elements": [side(0), side(1)], "along": 0.5, "out": 30})),
        ]);
        let (dim, label) = distance(&ws);
        near_both(dim, [screen(&ws, DVec2::new(0.0, 40.0)), screen(&ws, DVec2::new(15.0, 40.0))]);
        near(label, screen(&ws, DVec2::new(7.5, 40.0)));
        near_both(ws.point_dims()[0].linear.ends, [screen(&ws, DVec2::new(0.0, 20.0)), screen(&ws, DVec2::new(15.0, 30.0))]);
    }

    /// A slid value never covers an extension line: it is wholly between them, or wholly past one.
    #[test]
    fn a_slid_value_stays_off_the_extension_lines() {
        // How far past the second extension line the value's middle is (negative: before it), in px.
        let slid = |length: f64, along: f64| {
            let (ws, _) = sketch(&[
                line([0.0, 0.0], [length, 0.0]),
                keep(json!({"kind": "distance", "entities": [0], "value": length})),
                place(json!({"kind": "distance", "elements": [side(0)], "along": along, "out": 6})),
            ]);
            let ([a, b], label) = driving(&ws);
            assert!((label.y - a.y).abs() < 0.5);
            (label.x - b.x, b.x - a.x)
        };
        // "20 mm" is about 36 px wide, "1 mm" 29.
        let clear = 18.0..24.0;
        assert!(clear.contains(&-slid(20.0, 1.0).0), "before the line");
        assert!(clear.contains(&slid(20.0, 1.001).0), "just past it");
        let (at, width) = slid(20.0, -0.001);
        assert!(clear.contains(&-(at + width)), "just past the first");
        let (at, width) = slid(20.0, 1.5);
        assert!((at - width / 2.0).abs() < 0.5, "farther out it is where it was put: {at} {width}");
        // Too short for its text: in the middle, or past an end.
        let (at, width) = slid(1.0, 1.0);
        assert!(width < 29.0 && (at + width / 2.0).abs() < 0.5, "{at} {width}");
        assert!((14.5..21.0).contains(&slid(1.0, 1.2).0));
    }

    /// The dimension line runs on under a value past its end, and only there.
    #[test]
    fn the_line_reaches_a_value_past_its_end() {
        let dim = [DVec2::new(100.0, 50.0), DVec2::new(200.0, 50.0)];
        for (x, want) in [(150.0, [100.0, 200.0]), (180.0, [100.0, 200.0]), (260.0, [100.0, 280.0]), (40.0, [20.0, 200.0])] {
            assert_eq!(line_under(dim, DVec2::new(x, 50.0), 20.0), want.map(|x| DVec2::new(x, 50.0)), "{x}");
        }
    }

    #[test]
    fn the_value_clears_the_arrowheads() {
        for (radius, at, want) in
            [(100.0, 50.0, 50.0), (100.0, 80.0, 61.0), (100.0, 115.0, 139.0), (100.0, 160.0, 160.0), (20.0, 5.0, 59.0)]
        {
            assert!((clear_of_rim(radius, at, 30.0) - want).abs() < 1e-3, "{radius} {at}: {}", clear_of_rim(radius, at, 30.0));
        }
    }

    #[test]
    fn unmoved_dimensions_stay_where_they_were() {
        let up = |p: Pos2| p + vec2(0.0, -45.0);
        let level = line([0.0, 0.0], [20.0, 0.0]);
        let (ws, _) = sketch(&[level.clone(), keep(json!({"kind": "distance", "entities": [0], "value": 20}))]);
        let at = |ws: &Workspace, x, y| screen(ws, DVec2::new(x, y));
        near_both(driving(&ws).0, [up(at(&ws, 0.0, 0.0)), up(at(&ws, 20.0, 0.0))]);
        near(driving(&ws).1, up(at(&ws, 10.0, 0.0)));

        // A rectangle's bottom side: 70 px below it.
        let rectangle = json!(["rectangle", {"corner": [4, 4], "opposite": [16, 12]}]);
        let (ws, _) = sketch(&[rectangle, keep(json!({"kind": "distance", "entities": [0], "value": 12}))]);
        near(driving(&ws).1, at(&ws, 10.0, 4.0) + vec2(0.0, 70.0));

        let slanted = line([0.0, 0.0], [10.0, 8.0]);
        let (ws, _) = sketch(&[slanted, keep(json!({"kind": "distance", "entities": [0], "value": 10, "along": "horizontal"}))]);
        near_both(driving(&ws).0, [up(at(&ws, 0.0, 8.0)), up(at(&ws, 10.0, 8.0))]);
        near(driving(&ws).1, up(at(&ws, 5.0, 8.0)));

        let circle = json!(["circle", {"center": [0, 0], "radius": 10}]);
        let (ws, _) = sketch(&[circle, keep(json!({"kind": "radius", "entities": [0], "value": 10}))]);
        let (c, r) = (at(&ws, 0.0, 0.0), at(&ws, 10.0, 0.0).x - at(&ws, 0.0, 0.0).x);
        near_both(driving(&ws).0, [c - vec2(0.82, 0.57) * r, c + vec2(0.82, 0.57) * r]);
        near(driving(&ws).1, c + vec2(0.82, 0.57) * r * 0.55);

        let ends = json!([{"kind": "point", "entity": 0, "index": 0}, {"kind": "point", "entity": 0, "index": 1}]);
        let (ws, _) = sketch(&[level, keep(json!({"kind": "point_distance", "value": 20, "elements": ends}))]);
        near_both(distance(&ws).0, [up(at(&ws, 0.0, 0.0)), up(at(&ws, 20.0, 0.0))]);
        near(distance(&ws).1, up(at(&ws, 10.0, 0.0)));

        let (ws, _) = sketch(&[
            line([0.0, 0.0], [0.0, 20.0]),
            line([15.0, 0.0], [15.0, 30.0]),
            keep(json!({"kind": "point_distance", "value": 15, "elements": [side(0), side(1)]})),
        ]);
        near_both(distance(&ws).0, [up(at(&ws, 0.0, 30.0)), up(at(&ws, 15.0, 30.0))]);
        near(distance(&ws).1, up(at(&ws, 7.5, 30.0)));
    }

    #[test]
    fn a_click_opens_a_moved_value_and_nothing_at_its_old_place() {
        let (mut ws, ctx) = sketch(&[line([0.0, 0.0], [20.0, 0.0]), keep(json!({"kind": "distance", "entities": [0], "value": 20}))]);
        let sketch = ws.session.active_sketch.unwrap();
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        let old = driving(&ws).1;
        ws.run("place_dimension", json!({"kind": "distance", "elements": [side(0)], "along": 0.5, "out": -15})).unwrap();
        let new = driving(&ws).1;
        assert!(new.distance(old) > 100.0, "{old:?} {new:?}");
        tap(&ctx, &mut ws, new);
        assert!(matches!(ws.dim_edit, Some(DimEdit { entity: 0, kind: DimKind::Length, .. })), "{:?}", ws.dim_edit);
        (ws.dim_edit, ws.numeric) = (None, None);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        tap(&ctx, &mut ws, old);
        assert_eq!(ws.dim_edit, None);
    }

    /// Its own value shows only for a picked line without a kept one.
    #[test]
    fn only_drawn_values_are_listed() {
        let (mut ws, _) = sketch(&[
            line([0.0, 0.0], [20.0, 0.0]),
            line([20.0, 0.0], [20.0, 9.0]),
            keep(json!({"kind": "distance", "entities": [0], "value": 20})),
        ]);
        let sketch = ws.session.active_sketch.unwrap();
        let mut shown = |picked: &[u32]| {
            ws.session.selection = picked.iter().map(|&entity| Pick::SketchEntity { sketch, entity }).collect();
            ws.shown_entity_dims().iter().map(|d| d.entity).collect::<Vec<_>>()
        };
        assert_eq!((shown(&[0]), shown(&[1])), (vec![], vec![1]));
        assert_eq!(shown(&[0, 1]), Vec::<u32>::new(), "a corner shows its angle alone");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod always_show_tests {
    use shapecraft_render::StandardView;

    use super::super::in_app::{look_from, sketch_with};
    use super::*;

    /// An open sketch, seen from above, with a 30 mm line whose length is kept, the switch set to `always`.
    fn kept_line(always: bool, more: &[serde_json::Value]) -> (Workspace, ItemId) {
        let mut steps =
            vec![json!(["line", {"a": [0, 0], "b": [30, 0]}]), json!(["constrain", {"kind": "distance", "entities": [0], "value": 30}])];
        steps.extend_from_slice(more);
        let (mut ws, ctx) = sketch_with(&steps);
        look_from(&ctx, &mut ws, StandardView::Top);
        ws.settings.always_show_dimensions = always;
        let sketch = ws.session.active_sketch.unwrap();
        (ws, sketch)
    }

    #[test]
    fn locked_length_hides_when_off_and_nothing_picked() {
        let (mut ws, _) = kept_line(false, &[]);
        assert_eq!(ws.driving_dims().0.len(), 0);
        ws.settings.always_show_dimensions = true;
        assert_eq!(ws.driving_dims().0.len(), 1);
    }

    #[test]
    fn picking_the_side_shows_its_locked_length() {
        let (mut ws, sketch) = kept_line(false, &[]);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        assert_eq!(ws.driving_dims().0.len(), 1);
    }

    #[test]
    fn hidden_length_still_counts_as_kept() {
        let (ws, sketch) = kept_line(false, &[]);
        assert!(ws.driving_dims().1.contains(&(sketch, 0)));
    }

    #[test]
    fn closed_sketch_hides_locked_dimensions_when_off() {
        let (mut ws, sketch) = kept_line(false, &[]);
        ws.session.execute("exit_sketching", &json!({})).unwrap();
        ws.session.selection = vec![Pick::Region { sketch, region: 0 }];
        assert_eq!(ws.driving_dims().0.len(), 0);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        assert_eq!(ws.driving_dims().0.len(), 0);
        ws.settings.always_show_dimensions = true;
        assert_eq!(ws.driving_dims().0.len(), 1);
    }

    #[test]
    fn edited_dimension_stays_with_the_switch_off() {
        let (mut ws, sketch) = kept_line(false, &[]);
        ws.dim_edit = Some(DimEdit { sketch, entity: 0, kind: DimKind::Length, other: None, pair: None });
        assert_eq!(ws.driving_dims().0.len(), 1);
    }

    #[test]
    fn locked_point_distance_shows_when_its_points_are_picked() {
        let (mut ws, sketch) = kept_line(
            false,
            &[
                json!(["line", {"a": [0, 10], "b": [30, 10]}]),
                json!(["constrain", {"kind": "point_distance", "elements": [Element::Point { entity: 0, index: 0 }, Element::Point { entity: 1, index: 0 }], "value": 10}]),
            ],
        );
        assert_eq!(ws.point_dims().len(), 0);
        ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 0, index: 0 }, Pick::SketchPoint { sketch, entity: 1, index: 0 }];
        assert_eq!(ws.point_dims().len(), 1);
    }

    /// A rectangle's sizes are locked on two of its sides; picking any side or corner shows both.
    #[test]
    fn rectangle_side_or_corner_shows_sizes_locked_on_other_sides() {
        let (mut ws, ctx) = sketch_with(&[
            json!(["rectangle", {"corner": [0, 0], "opposite": [30, 20]}]),
            json!(["constrain", {"kind": "distance", "entities": [0], "value": 30}]),
            json!(["constrain", {"kind": "distance", "entities": [1], "value": 20}]),
        ]);
        look_from(&ctx, &mut ws, StandardView::Top);
        ws.settings.always_show_dimensions = false;
        let sketch = ws.session.active_sketch.unwrap();
        assert_eq!(ws.driving_dims().0.len(), 0);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 2 }];
        assert_eq!(ws.driving_dims().0.len(), 2);
        ws.session.selection = vec![Pick::SketchPoint { sketch, entity: 2, index: 0 }];
        assert_eq!(ws.driving_dims().0.len(), 2);
    }

    #[test]
    fn live_angle_shows_with_the_switch_off() {
        let (mut ws, sketch) = kept_line(false, &[json!(["line", {"a": [30, 0], "b": [30, 20]}])]);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }, Pick::SketchEntity { sketch, entity: 1 }];
        assert_eq!(ws.angle_dims().len(), 1);
        ws.session.execute("constrain", &json!({"kind": "angle", "entities": [0, 1], "value": 90})).unwrap();
        ws.session.selection.clear();
        assert_eq!(ws.angle_dims().len(), 0);
    }
}
