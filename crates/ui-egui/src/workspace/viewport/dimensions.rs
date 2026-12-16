//! Sketch dimensions: the driving ones, angles, point distances and the selected elements' labels, where each
//! sits on screen, and applying a typed value.

use egui::{Color32, Pos2, Stroke, vec2};
use glam::DVec2;
use serde_json::json;
use shapecraft_doc::constraints::{Element, keeps_gap, residuals};
use shapecraft_doc::{Along, Constraint, ItemId, Pick, PlacedDimension, Sketch, SketchEntity, SketchPlane, format_length};

use super::paint::{
    ARC_LEADER, DASHED_RADIUS, DIAMETER, RADIAL, angle_dim, clear_of_rim, diameter_dim, dim_label_pos, leader_dim, offset_dimension,
    sketch_dimension, sketch_dimension_label, value_field,
};
use crate::theme;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DimKind {
    Width,
    Height,
    Length,
    Radius,
    Diameter,
    EllipseX,
    EllipseY,
    /// Between two lines meeting at a corner (`DimEdit::other` is the second line).
    Angle,
    /// From a point to another point or to a line, or between two parallel lines (`DimEdit::pair`).
    PointDistance,
    /// A whole offset, from a curve to its copy (`DimEdit::pair`).
    Offset,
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

pub struct Dim {
    pub sketch: shapecraft_doc::ItemId,
    pub entity: u32,
    pub kind: DimKind,
    pub value: f64,
    pub label: Pos2,
    /// Drawn as a dimension line between two screen points with an offset, else as a floating label.
    pub line: Option<(Pos2, Pos2, f32)>,
    pub prefix: &'static str,
    /// The dimension it would be if it were kept (its value not filled in), where its value can be moved.
    pub dimension: Option<Constraint>,
    /// Its dimension line where its value was moved; `line` then has where the extension lines start.
    pub moved: Option<[Pos2; 2]>,
}

/// A distance from a point, or between two parallel lines, on screen: its two ends, where the dimension line runs, and
/// its value's spot.
pub(in crate::workspace) struct PointDim {
    pub sketch: ItemId,
    pub a: Element,
    pub b: Element,
    pub value: f64,
    pub ends: [Pos2; 2],
    pub dim: [Pos2; 2],
    pub label: Pos2,
    /// Shown for the picked elements, not kept yet.
    pub live: bool,
}

/// An offset's one dimension on screen: the curve and the copy it runs between, its end on each, and its value's spot.
pub(in crate::workspace) struct OffsetDim {
    pub sketch: ItemId,
    pub pair: (Element, Element),
    pub value: f64,
    pub ends: [Pos2; 2],
    pub label: Pos2,
}

impl OffsetDim {
    /// Whether `p` is on the value. Closer than the other dimensions' reach: both curves run right beside it.
    pub(super) fn on_label(&self, p: Pos2) -> bool {
        let u = (self.ends[1] - self.ends[0]).normalized();
        let d = p - self.label;
        d.dot(u).abs() < 26.0 && d.dot(u.rot90()).abs() < 9.0
    }
}

/// A kept length, diameter or radius on screen.
pub(super) struct DrivingDim {
    pub sketch: ItemId,
    pub entity: u32,
    pub kind: DimKind,
    pub dimension: Constraint,
    pub value: f64,
    /// Where the extension lines start (a circle's rim points).
    pub ends: [Pos2; 2],
    /// The dimension line.
    pub dim: [Pos2; 2],
    /// Where its value sits (what a click on it edits).
    pub label: Pos2,
}

/// The dimension arc's radius around the corner: about 50 px.
pub(super) const ANGLE_RADIUS: f32 = 50.0;

/// An angle dimension between two lines on screen: the corner, the unit directions of the two lines from it, and
/// where its value sits.
pub(in crate::workspace) struct AngleDim {
    pub sketch: ItemId,
    pub first: u32,
    pub second: u32,
    pub degrees: f64,
    pub corner: Pos2,
    pub u1: egui::Vec2,
    pub u2: egui::Vec2,
    pub label: Pos2,
}

impl AngleDim {
    /// The reading direction of its value, tangent to the middle of the arc.
    pub(super) fn along(&self) -> egui::Vec2 {
        (self.at(ANGLE_RADIUS, 0.55) - self.at(ANGLE_RADIUS, 0.45)).normalized()
    }

    /// The point `r` px out from the corner, `t` of the way from the first line to the second.
    pub(super) fn at(&self, r: f32, t: f32) -> Pos2 {
        let a1 = self.u1.y.atan2(self.u1.x);
        let mut sweep = self.u2.y.atan2(self.u2.x) - a1;
        while sweep > std::f32::consts::PI {
            sweep -= std::f32::consts::TAU;
        }
        while sweep < -std::f32::consts::PI {
            sweep += std::f32::consts::TAU;
        }
        let a = a1 + sweep * t;
        self.corner + vec2(a.cos(), a.sin()) * r
    }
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
        let Some((c, r)) = shapecraft_doc::circle_through(a, mid, b) else { return };
        let units = self.session.doc.units;
        let pts = shapecraft_doc::arc_points(a, mid, b, 48);
        let t0 = (a - c).to_angle();
        let span = {
            let p1 = pts.get(1).copied().unwrap_or(b);
            let dir = ((p1 - c).to_angle() - t0).sin().signum();
            let tau = std::f64::consts::TAU;
            let ccw = ((b - c).to_angle() - t0).rem_euclid(tau);
            if dir >= 0.0 { ccw } else { -(tau - ccw) }
        };
        let off = self.camera.world_per_pixel(self.size().y) * 45.0;
        let s = |p: DVec2| self.to_screen(pl.to_world(p));
        let at = |t: f64, rr: f64| c + DVec2::from_angle(t) * rr;
        let white = Color32::WHITE;
        // Extension lines from the ends out past the dimension arc.
        for t in [t0, t0 + span] {
            if let (Some(p), Some(q)) = (s(at(t, r)), s(at(t, r + off * 1.12))) {
                painter.line_segment([p, q], Stroke::new(1.0, white));
            }
        }
        let arc: Vec<Pos2> = (0..=48).filter_map(|i| s(at(t0 + span * i as f64 / 48.0, r + off))).collect();
        if arc.len() > 2 {
            painter.add(egui::Shape::line(arc.clone(), Stroke::new(1.0, white)));
            for (tip, prev) in [(arc[0], arc[1]), (arc[arc.len() - 1], arc[arc.len() - 2])] {
                let u = (prev - tip).normalized();
                let pp = vec2(-u.y, u.x);
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, tip + u * 9.0 + pp * 3.5, tip + u * 9.0 - pp * 3.5],
                    white,
                    Stroke::NONE,
                ));
            }
            let k = arc.len() / 2;
            let mut text = format!("{:.4}", span.abs().to_degrees());
            while text.contains('.') && (text.ends_with('0') || text.ends_with('.')) {
                text.pop();
            }
            text.push('°');
            if let Some(t) = typed {
                value_field(painter, arc[k], t);
            } else {
                let u = (arc[(k + 1).min(arc.len() - 1)] - arc[k.saturating_sub(1)]).normalized();
                // A placed arc's angle sits just outside its dimension arc.
                let lift = if live { vec2(0.0, 0.0) } else { vec2(-u.y, u.x) * if vec2(-u.y, u.x).y > 0.0 { -9.0 } else { 9.0 } };
                sketch_dimension_label(painter, arc[k] + lift, u, &text, live);
            }
        }
        let rtext = format!("R {}", format_length(r, units));
        if spokes {
            for p in [a, b] {
                if let (Some(sc), Some(sp)) = (s(c), s(p)) {
                    painter.add(egui::Shape::dashed_line(&[sc, sp], Stroke::new(1.0, white.gamma_multiply(0.8)), 4.0, 3.0));
                }
            }
            if let (Some(sc), Some(sb)) = (s(c), s(b)) {
                let u = (sb - sc).normalized();
                let pp = vec2(-u.y, u.x);
                painter.add(egui::Shape::convex_polygon(vec![sb, sb - u * 9.0 + pp * 3.5, sb - u * 9.0 - pp * 3.5], white, Stroke::NONE));
                sketch_dimension_label(painter, sc + (sb - sc) * 0.5 - pp * 10.0, u, &rtext, false);
            }
        } else if let Some(field) = radius
            && let Some((tip, out, label)) = self.arc_leader(pl, a, mid, b, rtext.chars().count())
        {
            // A leader from outside the start of the curve, pointing in at it; its value is what a click edits (#124).
            let u = (tip - out).normalized();
            let pp = vec2(-u.y, u.x);
            painter.line_segment([out, tip], Stroke::new(1.0, white));
            painter.add(egui::Shape::convex_polygon(vec![tip, tip - u * 9.0 + pp * 3.5, tip - u * 9.0 - pp * 3.5], white, Stroke::NONE));
            if let Some(t) = field {
                value_field(painter, label, t);
            } else {
                let g = painter.layout_no_wrap(rtext, theme::mono(12.0), white);
                painter.galley(label - g.size() / 2.0, g, white);
            }
        }
    }

    /// A placed arc's radius leader: (its tip on the arc near the start, its outer end, the center of its "R …" text
    /// of `chars` characters).
    pub(super) fn arc_leader(&self, pl: &SketchPlane, a: DVec2, mid: DVec2, b: DVec2, chars: usize) -> Option<(Pos2, Pos2, Pos2)> {
        let (c, r) = shapecraft_doc::circle_through(a, mid, b)?;
        let pts = shapecraft_doc::arc_points(a, mid, b, 48);
        let t0 = (a - c).to_angle();
        let p1 = pts.get(1).copied().unwrap_or(b);
        let dir = ((p1 - c).to_angle() - t0).sin().signum();
        let tau = std::f64::consts::TAU;
        let ccw = ((b - c).to_angle() - t0).rem_euclid(tau);
        let span = if dir >= 0.0 { ccw } else { -(tau - ccw) };
        let off = self.camera.world_per_pixel(self.size().y) * 45.0;
        let t = t0 + span * 0.08;
        let s = |rr: f64| self.to_screen(pl.to_world(c + DVec2::from_angle(t) * rr));
        let (tip, out) = (s(r)?, s(r + off * 1.6)?);
        let u = (tip - out).normalized();
        // Mono 12 px: about 7.2 px a character.
        let half = chars as f32 * 3.6;
        let label = if u.x > 0.0 { out - vec2(half + 4.0, 0.0) } else { out + vec2(4.0 + half, 0.0) };
        Some((tip, out, label))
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

    /// A moved dimension on screen: where its extension lines start, its dimension line, and its value.
    pub(super) fn moved_on_screen(&self, sk: &Sketch, dimension: &Constraint) -> Option<([Pos2; 2], [Pos2; 2], Pos2)> {
        let at = self.moved(sk, dimension)?;
        let s = |p: DVec2| self.to_screen(sk.plane.to_world(p));
        let both = |[p, q]: [DVec2; 2]| Some([s(p)?, s(q)?]);
        let (ends, line, label) = (both(at.ends)?, both(at.line)?, s(at.label)?);
        // Mono 12 px: about 7.2 px a character. With a little room beside it.
        let half = |text: &str| text.chars().count() as f32 * 3.6 + 5.0;
        let Constraint::Radius { a, .. } = dimension else {
            // The text keeps off the extension lines: wholly past one, or between them (in the middle where it doesn't fit).
            let half = half(&format_length(at.line[0].distance(at.line[1]), self.session.doc.units));
            let (length, u) = (line[0].distance(line[1]), (line[1] - line[0]).normalized());
            let along = (label - line[0]).dot(u);
            let clear = if along < 0.0 {
                along.min(-half)
            } else if along > length {
                along.max(length + half)
            } else {
                let end = half.min(length / 2.0);
                along.max(end).min(length - end)
            };
            return Some((ends, line, line[0] + u * clear));
        };
        // A diameter's keeps off the arrowheads, however far the view is zoomed.
        let (_, radius) = shapecraft_doc::constraints::curve(sk.entities.get(a.entity() as usize)?)?;
        let center = line[0].lerp(line[1], 0.5);
        let (r, u) = (line[0].distance(line[1]) / 2.0, (line[1] - line[0]).normalized());
        Some((ends, line, center + u * clear_of_rim(r, (label - center).dot(u), half(&self.diameter_text(radius)))))
    }

    fn diameter_text(&self, radius: f64) -> String {
        format!("Ø {}", format_length(radius * 2.0, self.session.doc.units))
    }

    /// The sketches' driving dimensions as drawn, where they were moved or else in their automatic places: a
    /// line's on its left of start→end 45 px out, a rectangle side's 70 px outside it, a circle's as a diameter
    /// across. Also every element that has one (with a rectangle's side, the one across from it).
    pub(super) fn driving_dims(&self) -> (Vec<DrivingDim>, Vec<(ItemId, u32)>) {
        let (mut dims, mut has) = (Vec::new(), Vec::new());
        for sk in self.session.doc.sketches.iter().filter(|s| {
            s.visible
                && self.session.doc.item_shown(s.id)
                && (self.session.active_sketch.is_none() || self.session.active_sketch == Some(s.id))
        }) {
            let s = |p: DVec2| self.to_screen(sk.plane.to_world(p));
            for c in &sk.constraints {
                let mut put = |entity, kind, value, ends: [Pos2; 2], dim: [Pos2; 2], label: Pos2| {
                    let (ends, dim, label) = self.moved_on_screen(sk, c).unwrap_or((ends, dim, label));
                    dims.push(DrivingDim { sketch: sk.id, entity, kind, dimension: c.clone(), value, ends, dim, label });
                };
                match *c {
                    shapecraft_doc::Constraint::Distance { a, value, along, .. } => {
                        let entity = a.entity();
                        has.push((sk.id, entity));
                        let rect = shapecraft_doc::rectangle_loop(&sk.entities, entity).and_then(|lp| {
                            has.push((sk.id, lp[2]));
                            shapecraft_doc::rectangle_frame(&sk.entities, lp)
                        });
                        let Some(SketchEntity::Line { a: p, b: q }) = sk.entities.get(entity as usize) else { continue };
                        if let (Some(sa), Some(sb)) = (s(*p), s(*q))
                            && (sb - sa).length() > 2.0
                        {
                            let d = sb - sa;
                            let mut n = vec2(d.y, -d.x).normalized() * 45.0;
                            if let Some(f) = rect
                                && let Some(mid) = s(f.origin + (f.u * f.width + f.v * f.height) / 2.0)
                            {
                                n = n.normalized() * 70.0;
                                if (sa - mid).dot(n) < 0.0 {
                                    n = -n;
                                }
                            }
                            // Horizontal / Vertical: a level (upright) dimension line past the higher (righter) end,
                            // its extension lines square to it.
                            let px_mm = s(*p + DVec2::X).map_or(1.0, |x| (x - sa).length().max(1e-6)) as f64;
                            let off = 45.0 / px_mm;
                            let level = match along {
                                shapecraft_doc::Along::Absolute => None,
                                shapecraft_doc::Along::Horizontal => {
                                    let y = p.y.max(q.y) + off;
                                    Some((DVec2::new(p.x, y), DVec2::new(q.x, y)))
                                }
                                shapecraft_doc::Along::Vertical => {
                                    let x = p.x.max(q.x) + off;
                                    Some((DVec2::new(x, p.y), DVec2::new(x, q.y)))
                                }
                            };
                            if let Some((da, db)) = level
                                && let (Some(da), Some(db)) = (s(da), s(db))
                            {
                                put(entity, DimKind::Length, value, [sa, sb], [da, db], da.lerp(db, 0.5));
                                continue;
                            }
                            put(entity, DimKind::Length, value, [sa, sb], [sa + n, sb + n], sa.lerp(sb, 0.5) + n);
                        }
                    }
                    shapecraft_doc::Constraint::Radius { a, value, .. } => {
                        let entity = a.entity();
                        has.push((sk.id, entity));
                        let center = match sk.entities.get(entity as usize) {
                            Some(SketchEntity::Circle { center, .. }) => *center,
                            // An arc's radius points in at its start from outside: "R 2 mm".
                            Some(SketchEntity::Arc { a, mid, b }) => {
                                let c = shapecraft_doc::circle_through(*a, *mid, *b).map_or(*a, |(c, _)| c);
                                if let (Some(sc), Some(tip)) = (s(c), s(*a))
                                    && (tip - sc).length() > 2.0
                                {
                                    let u = (tip - sc).normalized();
                                    put(entity, DimKind::Radius, value, [sc, tip], [tip, tip + u * 140.0], tip + u * 70.0);
                                }
                                continue;
                            }
                            _ => continue,
                        };
                        if let (Some(sc), Some(rim)) = (s(center), s(center + DVec2::new(value, 0.0))) {
                            let r = (rim - sc).length();
                            let dir = vec2(0.82, 0.57);
                            let ends = [sc - dir * r, sc + dir * r];
                            put(entity, DimKind::Diameter, value * 2.0, ends, ends, ends[0].lerp(ends[1], 0.775));
                        }
                    }
                    _ => {}
                }
            }
        }
        (dims, has)
    }

    /// Paints the driving dimensions (unless `hidden`; the one being edited shows the value field) and returns the
    /// elements that have one.
    pub(super) fn paint_driving_dims(&self, painter: &egui::Painter, hidden: bool) -> Vec<(ItemId, u32)> {
        let (dims, has) = self.driving_dims();
        if hidden {
            return has;
        }
        let units = self.session.doc.units;
        let labels = self.kept_labels(painter.ctx());
        let shifted = |sketch, dimension: &Constraint, at| {
            labels.iter().find(|l| l.sketch == sketch && l.dimension.same_dimension(dimension)).filter(|l| l.lock.is_some()).map_or(
                at,
                |l| {
                    if matches!(dimension, Constraint::Distance { .. } | Constraint::PointDistance { .. }) {
                        at - l.along * 10.0
                    } else {
                        at
                    }
                },
            )
        };
        for DrivingDim { sketch, entity, kind, dimension, value, ends, dim, label, .. } in dims {
            let label = shifted(sketch, &dimension, label);
            let typed = self.dim_edit.filter(|e| e.sketch == sketch && e.entity == entity).map(|_| self.numeric.as_deref().unwrap_or(""));
            if kind == DimKind::Diameter {
                let room = if self.wears_lock(sketch, |c| c.same_dimension(&dimension)) { 20.0 } else { 0.0 };
                diameter_dim(painter, ends[0], ends[1], label, &self.diameter_text(value / 2.0), typed, false, room);
            } else if kind == DimKind::Radius {
                leader_dim(painter, ends[0], ends[1], &format!("R {}", format_length(value, units)), typed, false);
            } else {
                sketch_dimension(painter, ends, dim, label, &format_length(value, units), typed, false);
            }
        }
        for d in self.point_dims() {
            let typed = self
                .dim_edit
                .filter(|e| e.kind == DimKind::PointDistance && e.sketch == d.sketch && e.pair == Some((d.a, d.b)))
                .map(|_| self.numeric.as_deref().unwrap_or(""));
            if d.live && matches!(d.b, Element::Point { .. }) {
                // A faint purple line joins the two picked points.
                painter.line_segment([d.ends[0], d.ends[1]], Stroke::new(1.0, Color32::from_rgba_unmultiplied(161, 98, 248, 150)));
            }
            let dimension = Constraint::PointDistance { a: d.a, b: d.b, value: 0.0, spot: None };
            sketch_dimension(painter, d.ends, d.dim, shifted(d.sketch, &dimension, d.label), &format_length(d.value, units), typed, false);
        }
        for d in self.offset_dims() {
            let typed = self
                .dim_edit
                .filter(|e| e.kind == DimKind::Offset && e.sketch == d.sketch && e.pair == Some(d.pair))
                .map(|_| self.numeric.as_deref().unwrap_or(""));
            offset_dimension(painter, d.ends, d.label, &format_length(d.value, units), typed);
        }
        for a in self.angle_dims() {
            let typed = self
                .dim_edit
                .filter(|e| e.kind == DimKind::Angle && e.sketch == a.sketch && e.entity == a.first && e.other == Some(a.second))
                .map(|_| self.numeric.as_deref().unwrap_or(""));
            angle_dim(painter, &a, typed);
        }
        has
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
            let mut pairs: Vec<(u32, u32)> = sk
                .constraints
                .iter()
                .filter_map(|c| if let shapecraft_doc::Constraint::Angle { a, b, .. } = c { Some((a.entity(), b.entity())) } else { None })
                .collect();
            if let Some((s, a, b)) = picked
                && s == sk.id
                && !pairs.iter().any(|&(x, y)| (x, y) == (a, b) || (x, y) == (b, a))
            {
                pairs.push((a, b));
            }
            for (a, b) in pairs {
                let (Some(SketchEntity::Line { a: p, b: q }), Some(SketchEntity::Line { a: r, b: t })) =
                    (sk.entities.get(a as usize), sk.entities.get(b as usize))
                else {
                    continue;
                };
                let (c, d1, d2) = shapecraft_doc::constraints::corner_rays((*p, *q), (*r, *t));
                let s = |v: DVec2| self.to_screen(sk.plane.to_world(v));
                let (Some(sc), Some(s1), Some(s2)) = (s(c), s(c + d1), s(c + d2)) else { continue };
                if (s1 - sc).length() < 2.0 || (s2 - sc).length() < 2.0 {
                    continue;
                }
                let (u1, u2) = ((s1 - sc).normalized(), (s2 - sc).normalized());
                let degrees = shapecraft_doc::constraints::ray_angle(d1, d2).to_degrees();
                let mut dim = AngleDim { sketch: sk.id, first: a, second: b, degrees, corner: sc, u1, u2, label: sc };
                dim.label = dim.at(ANGLE_RADIUS + 14.0, 0.5);
                out.push(dim);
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
            let mut pairs: Vec<(Constraint, bool)> =
                sk.constraints.iter().filter(|c| matches!(c, Constraint::PointDistance { .. })).map(|c| (c.clone(), false)).collect();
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
                let put = |auto: PointDim| match self.moved_on_screen(sk, &c) {
                    Some((ends, dim, label)) => PointDim { ends, dim, label, ..auto },
                    None => auto,
                };
                if let (Element::Segment { .. }, Element::Segment { .. }) = (a, b) {
                    out.extend(self.gap_dim(sk, a, b, is_live).map(put));
                    continue;
                }
                let Some(p) = point(a) else { continue };
                // The far end: the other point, or the foot of the perpendicular on the line.
                let q = match b {
                    Element::Segment { entity, .. } => match sk.entities.get(entity as usize) {
                        Some(SketchEntity::Line { a: l0, b: l1 }) => {
                            let d = (*l1 - *l0).normalize_or_zero();
                            *l0 + d * (p - *l0).dot(d)
                        }
                        _ => continue,
                    },
                    _ => match point(b) {
                        Some(q) => q,
                        None => continue,
                    },
                };
                let s = |v: DVec2| self.to_screen(sk.plane.to_world(v));
                let (Some(sp), Some(sq)) = (s(p), s(q)) else { continue };
                if sp.distance(sq) < 2.0 {
                    continue;
                }
                let u = (sq - sp).normalized();
                let mut n = vec2(-u.y, u.x);
                // Offset to the side away from the screen's centre of the two, upwards when level.
                if n.y > 0.0 || (n.y == 0.0 && n.x < 0.0) {
                    n = -n;
                }
                let dim = [sp + n * 45.0, sq + n * 45.0];
                out.push(put(PointDim {
                    sketch: sk.id,
                    a,
                    b,
                    value: p.distance(q),
                    ends: [sp, sq],
                    dim,
                    label: dim[0] + (dim[1] - dim[0]) * 0.5,
                    live: is_live,
                }));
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
            let s = |p: DVec2| self.to_screen(sk.plane.to_world(p));
            for c in &sk.constraints {
                let shapecraft_doc::Constraint::Offset { pairs, value, at } = c else { continue };
                let (Some(pair), Some((from, to))) =
                    (pairs.get(at.pair as usize), shapecraft_doc::constraints::offset_ends(&sk.entities, c))
                else {
                    continue;
                };
                let (Some(from), Some(to)) = (s(from), s(to)) else { continue };
                if from.distance(to) < 2.0 {
                    continue;
                }
                // The value sits just above the line.
                let n = (to - from).normalized().rot90();
                let label = from + (to - from) * 0.5 + if n.y > 0.0 { -n } else { n } * 9.0;
                out.push(OffsetDim { sketch: sk.id, pair: (pair.source, pair.copy), value: *value, ends: [from, to], label });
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
        let line = |el: Element| match sk.entities.get(el.entity() as usize) {
            Some(SketchEntity::Line { a, b }) => Some([*a, *b]),
            _ => None,
        };
        let (la, lb) = (line(a)?, line(b)?);
        let screen = |v: DVec2| self.to_screen(sk.plane.to_world(v));
        let o = la[0];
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
        let far = la.into_iter().chain(lb).map(t).fold(f64::NEG_INFINITY, f64::max) + 45.0 / f64::from(px_per_mm);
        // Each line's end on that side, where its extension line starts, and the dimension line's end beyond it.
        let reach = |[p, q]: [DVec2; 2]| {
            let end = if t(p) > t(q) { p } else { q };
            Some((screen(end)?, screen(end + d * (far - t(end)))?))
        };
        let ((end_a, dim_a), (end_b, dim_b)) = (reach(la)?, reach(lb)?);
        (dim_a.distance(dim_b) >= 2.0).then(|| PointDim {
            sketch: sk.id,
            a,
            b,
            value,
            ends: [end_a, end_b],
            dim: [dim_a, dim_b],
            label: dim_a + (dim_b - dim_a) * 0.5,
            live,
        })
    }

    /// The [`Self::entity_dims`] that are drawn: an element with a kept dimension shows that one instead, and two lines
    /// picked at a corner only their angle.
    pub(in crate::workspace) fn shown_entity_dims(&self) -> Vec<Dim> {
        if self.picked_corner().is_some() {
            return Vec::new();
        }
        let kept = self.driving_dims().1;
        self.entity_dims().into_iter().filter(|d| !kept.contains(&(d.sketch, d.entity))).collect()
    }

    /// The dimension labels of the selected sketch elements, with where they sit on screen.
    pub(in crate::workspace) fn entity_dims(&self) -> Vec<Dim> {
        let mut out = Vec::new();
        let Some(sk) = self.session.active_sketch() else { return out };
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
                Pick::SketchPoint { sketch, entity, .. } if corner.is_some() => (sketch, entity),
                _ => continue,
            };
            if sketch != sk.id {
                continue;
            }
            let world = |p: DVec2| self.to_screen(sk.plane.to_world(p));
            if let Some(lp) = shapecraft_doc::rectangle_loop(&sk.entities, entity)
                && let Some(f) = shapecraft_doc::rectangle_frame(&sk.entities, lp)
            {
                let key = lp.iter().copied().min().unwrap_or(entity);
                if rects_done.contains(&key) {
                    continue;
                }
                rects_done.push(key);
                let corners = f.corners();
                let [bl, br, tr, tl] = [0, 1, 2, 3];
                // Whole: width over the top, height down the right. One side picked: its own dimension beside it,
                // the other on the far left or top, as observed (426).
                // (ends, offset): a positive offset puts it up or right on screen, a negative one down or left.
                // Measured: about 70 px off the sides (425, 426).
                const OFF: f32 = 70.0;
                let mut width = (tl, tr, OFF);
                let mut height = (tr, br, OFF);
                if let [_] = picks[..]
                    && let Some(SketchEntity::Line { a, b }) = sk.entities.get(entity as usize)
                {
                    let mid = (*a + *b) / 2.0 - f.origin;
                    let (along_u, along_v) = (mid.dot(f.u), mid.dot(f.v));
                    let horizontal = (*b - *a).dot(f.u).abs() > (*b - *a).dot(f.v).abs();
                    if horizontal {
                        width = if along_v < f.height / 2.0 { (bl, br, -OFF) } else { (tl, tr, OFF) };
                        height = (tl, bl, -OFF);
                    } else {
                        height = if along_u < f.width / 2.0 { (tl, bl, -OFF) } else { (tr, br, OFF) };
                        width = (tl, tr, OFF);
                    }
                }
                // A corner: along the two sides meeting there, off the rectangle whichever way the sketch is turned.
                if let Some(q) = corner {
                    let middle = world((f.corners()[0] + f.corners()[2]) / 2.0);
                    let side = |a: usize, b: usize| {
                        let out = world(corners[a]).zip(world(corners[b])).zip(middle).is_none_or(|((a, b), m)| {
                            let at = a + (b - a) * 0.5;
                            (dim_label_pos(a, b, 1.0) - at).dot(at - m) >= 0.0
                        });
                        (a, b, if out { OFF } else { -OFF })
                    };
                    let (along_u, along_v) = ((q - f.origin).dot(f.u), (q - f.origin).dot(f.v));
                    width = if along_v < f.height / 2.0 { side(bl, br) } else { side(tl, tr) };
                    height = if along_u < f.width / 2.0 { side(tl, bl) } else { side(tr, br) };
                }
                // The side a value is drawn along is the one it measures.
                let side_at = |p: DVec2, q: DVec2| {
                    let off = |k: u32| match sk.entities.get(k as usize) {
                        Some(SketchEntity::Line { a, b }) => (a.distance(p) + b.distance(q)).min(a.distance(q) + b.distance(p)),
                        _ => f64::INFINITY,
                    };
                    lp.into_iter().min_by(|j, k| off(*j).total_cmp(&off(*k))).map(length_of)
                };
                for (kind, value, (a, b, off)) in [(DimKind::Width, f.width, width), (DimKind::Height, f.height, height)] {
                    let (p, q) = (corners[a], corners[b]);
                    if let (Some(a), Some(b)) = (world(p), world(q)) {
                        // The side it's shown beside: the one whose ends' middle on screen is nearest.
                        let middle = a + (b - a) * 0.5;
                        let away = |k: &u32| match sk.entities.get(*k as usize) {
                            Some(SketchEntity::Line { a, b }) => {
                                world(*a).zip(world(*b)).map_or(f32::INFINITY, |(a, b)| (a + (b - a) * 0.5).distance(middle))
                            }
                            _ => f32::INFINITY,
                        };
                        out.push(Dim {
                            sketch,
                            entity: lp.into_iter().min_by(|x, y| away(x).total_cmp(&away(y))).unwrap_or(key),
                            kind,
                            value,
                            label: dim_label_pos(a, b, off),
                            line: Some((a, b, off)),
                            prefix: "",
                            dimension: side_at(p, q),
                            moved: None,
                        });
                    }
                }
                continue;
            }
            if corner.is_some() {
                continue;
            }
            let mut line_dim = |kind, value, a: Option<Pos2>, b: Option<Pos2>, off: f32| {
                if let (Some(a), Some(b)) = (a, b) {
                    let dimension = (kind == DimKind::Length).then(|| length_of(entity));
                    let label = dim_label_pos(a, b, off);
                    out.push(Dim { sketch, entity, kind, value, label, line: Some((a, b, off)), prefix: "", dimension, moved: None });
                }
            };
            match sk.entities.get(entity as usize) {
                Some(SketchEntity::Rectangle { min, max }) => {
                    let (tl, tr, br) = (world(DVec2::new(min.x, max.y)), world(*max), world(DVec2::new(max.x, min.y)));
                    line_dim(DimKind::Width, max.x - min.x, tl, tr, 26.0);
                    line_dim(DimKind::Height, max.y - min.y, tr, br, 26.0);
                }
                Some(SketchEntity::Line { a, b }) => {
                    // On the left of the line's start→end on screen, where it showed while being drawn (s11-031).
                    let (sa, sb) = (world(*a), world(*b));
                    let off = match (sa, sb) {
                        (Some(p), Some(q)) => {
                            let d = q - p;
                            let n = vec2(-d.y, d.x);
                            let out = if n.y > 0.0 || (n.y == 0.0 && n.x < 0.0) { -n } else { n };
                            if out.dot(vec2(d.y, -d.x)) >= 0.0 { 45.0 } else { -45.0 }
                        }
                        _ => 45.0,
                    };
                    line_dim(DimKind::Length, a.distance(*b), sa, sb, off)
                }
                Some(e @ (SketchEntity::Circle { center, radius } | SketchEntity::Polygon { center, radius, .. })) => {
                    // Circles are labelled by diameter unless Preferences ask for radius everywhere.
                    let diameter = matches!(e, SketchEntity::Circle { .. }) && self.settings.circular_annotations != "Always Radius";
                    let (kind, value, prefix) =
                        if diameter { (DimKind::Diameter, radius * 2.0, "Ø ") } else { (DimKind::Radius, *radius, "R ") };
                    if let (Some(c), Some(rim)) = (world(*center), world(*center + DVec2::new(*radius, 0.0))) {
                        // Across the circle, down to the right on screen (as it was drawn in s11-061).
                        let r = (rim - c).length();
                        let dir = vec2(0.82, 0.57);
                        let (a, b) = (c - dir * r, c + dir * r);
                        let line = match e {
                            _ if diameter => Some((a, b, DIAMETER)),
                            &SketchEntity::Polygon { center, radius, sides, angle } => {
                                // To a corner, the one the pointer placed (its first).
                                let corner = SketchEntity::polygon_points(center, radius, sides, angle).first().copied();
                                corner.and_then(world).map(|p| (c, p, DASHED_RADIUS))
                            }
                            _ => None,
                        };
                        let across = Constraint::Radius { a: Element::Curve { entity }, value: 0.0, spot: None };
                        let dimension = diameter.then_some(across);
                        out.push(Dim { sketch, entity, kind, value, label: c + (b - c) * 0.55, line, prefix, dimension, moved: None });
                    }
                }
                Some(SketchEntity::Ellipse { center, rx, ry, angle }) => {
                    let (u, v) = (DVec2::from_angle(*angle), DVec2::from_angle(*angle).perp());
                    // As observed: each half-axis is a radius drawn from the center to the rim.
                    for (kind, value, dir) in [(DimKind::EllipseX, *rx, u), (DimKind::EllipseY, *ry, v)] {
                        if let (Some(a), Some(b)) = (world(*center), world(*center + dir * value)) {
                            out.push(Dim {
                                sketch,
                                entity,
                                kind,
                                value,
                                label: a + (b - a) * 0.5,
                                line: Some((a, b, RADIAL)),
                                prefix: "R ",
                                dimension: None,
                                moved: None,
                            });
                        }
                    }
                }
                // An arc: its radius, on the leader a picked arc shows (drawn with its angle; a click types a new
                // one, #124).
                Some(SketchEntity::Arc { a, mid, b }) => {
                    if let Some((_, r)) = shapecraft_doc::circle_through(*a, *mid, *b) {
                        let chars = format!("R {}", format_length(r, self.session.doc.units)).chars().count();
                        if let Some((_, _, label)) = self.arc_leader(&sk.plane, *a, *mid, *b, chars) {
                            out.push(Dim {
                                sketch,
                                entity,
                                kind: DimKind::Radius,
                                value: r,
                                label,
                                line: Some((label, label, ARC_LEADER)),
                                prefix: "R ",
                                dimension: None,
                                moved: None,
                            });
                        }
                    }
                }
                Some(SketchEntity::Spline { .. } | SketchEntity::ControlSpline { .. } | SketchEntity::Text { .. }) | None => {}
            }
        }
        for d in &mut out {
            if let (Some((_, _, off)), Some(c)) = (d.line, &d.dimension)
                && let Some((ends, dim, label)) = self.moved_on_screen(sk, c)
            {
                (d.line, d.moved, d.label) = (Some((ends[0], ends[1], off)), Some(dim), label);
            }
        }
        out
    }

    /// Ends the dimension being typed into: a value that works is applied (Return, or a click anywhere else, as
    /// observed: #88), anything else just closes the box.
    pub(in crate::workspace) fn commit_dim_edit(&mut self) {
        let Some(edit) = self.dim_edit.take() else { return };
        let kind = if edit.kind == DimKind::Angle { shapecraft_doc::VarKind::Angle } else { shapecraft_doc::VarKind::Length };
        if let Some(v) = self.numeric.take().filter(|t| !t.trim().is_empty()).and_then(|t| self.eval_field(&t, kind).ok()) {
            self.apply_dim(edit, v);
        }
    }

    /// Applies a typed dimension to its sketch element. Kept from now on, it stays where its value was moved.
    pub(in crate::workspace) fn apply_dim(&mut self, edit: DimEdit, value: f64) {
        self.set_dim(edit, value);
        self.keep_moved(edit.sketch);
    }

    fn set_dim(&mut self, mut edit: DimEdit, value: f64) {
        // A point distance: the second element moves to meet it, and it's kept.
        if edit.kind == DimKind::PointDistance {
            if let Some((a, b)) = edit.pair
                && self
                    .run(
                        "constrain",
                        json!({ "kind": "point_distance", "value": value.abs(), "elements": [a, b], "sketch": edit.sketch.0 }),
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
        let v = value.abs();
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
            let (old, new) = (f.corners(), g.corners());
            let moved = |p: DVec2| old.iter().position(|c| c.distance(p) < 1e-6 * (1.0 + c.length())).map_or(p, |k| new[k]);
            let edits: Vec<serde_json::Value> = lp
                .iter()
                .filter_map(|&k| match sk.entities.get(k as usize) {
                    Some(SketchEntity::Line { a, b }) => Some(json!([k, SketchEntity::Line { a: moved(*a), b: moved(*b) }])),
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
                let _ = self.run("constrain", json!({ "kind": "point_distance", "value": v, "elements": [a, b], "sketch": edit.sketch.0 }));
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
            let dimension = json!({ "kind": "distance", "value": v, "entities": [edit.entity], "sketch": edit.sketch.0 });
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
            (SketchEntity::Polygon { center, sides, angle, .. }, DimKind::Radius) => {
                SketchEntity::Polygon { center, radius: v, sides, angle }
            }
            (SketchEntity::Ellipse { center, ry, angle, .. }, DimKind::EllipseX) => SketchEntity::Ellipse { center, rx: v, ry, angle },
            (SketchEntity::Ellipse { center, rx, angle, .. }, DimKind::EllipseY) => SketchEntity::Ellipse { center, rx, ry: v, angle },
            _ => return,
        };
        let value = serde_json::to_value(&new).unwrap_or_default();
        let set = json!({ "sketch": edit.sketch.0, "entity": edit.entity, "value": value });
        let SketchEntity::Circle { radius, .. } = new else {
            let _ = self.run("set_entity", set);
            return;
        };
        // A circle keeps its typed size as a dimension, in one step with the resize (kept already: the resize updates it).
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
        ws.view_rect = egui::Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 1 }];
        let badges = ws.constraint_badges();
        let (rect, ..) = badges.iter().find(|b| matches!(b.3, Constraint::Coincident { .. })).expect("a Coincident badge");
        let end = ws.to_screen(ws.session.active_sketch().unwrap().plane.to_world(DVec2::new(60.0, 20.0))).unwrap();
        assert!(rect.center().distance(end) < 25.0, "{rect:?} {end:?}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod moved_tests {
    use egui::Context;
    use serde_json::Value;
    use shapecraft_render::StandardView;

    use super::super::in_app::{look_from, screen, sketch_with, tap};
    use super::super::paint::{clear_of_rim, line_under};
    use super::*;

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
        (d.dim, d.label)
    }

    /// The one distance's dimension line and value.
    fn distance(ws: &Workspace) -> ([Pos2; 2], Pos2) {
        let dims = ws.point_dims();
        let [d] = &dims[..] else { panic!("{} dimensions", dims.len()) };
        (d.dim, d.label)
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
        near_both(ws.point_dims()[0].ends, [screen(&ws, DVec2::new(0.0, 20.0)), screen(&ws, DVec2::new(15.0, 30.0))]);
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
        let pos2 = egui::pos2;
        let dim = [pos2(100.0, 50.0), pos2(200.0, 50.0)];
        for (x, want) in [(150.0, [100.0, 200.0]), (180.0, [100.0, 200.0]), (260.0, [100.0, 280.0]), (40.0, [20.0, 200.0])] {
            assert_eq!(line_under(dim, pos2(x, 50.0), 20.0), want.map(|x| pos2(x, 50.0)), "{x}");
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
        let pair = Some((Element::Point { entity: 4, index: 1 }, Element::Point { entity: 3, index: 0 }));
        for (gap, left) in [(10.0, 5.0), (5.0, 0.0), (6.0, 1.0)] {
            ws.apply_dim(DimEdit { sketch: id, entity: u32::MAX, kind: DimKind::PointDistance, other: None, pair }, gap);
            assert_corners(&ws, [(left, 5.0), (left + 8.0, 5.0), (left + 8.0, 15.0), (left, 15.0)], &format!("{gap} away"));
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
