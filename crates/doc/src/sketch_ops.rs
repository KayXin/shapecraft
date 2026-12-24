//! Trim and Offset Edge: editing sketch curves in sketch coordinates.

use std::f64::consts::{PI, TAU};

use std::collections::BTreeSet;

use glam::{DAffine2, DVec2};

use crate::constraints::{self, Constraint, Element, OffsetPair, OffsetSpot};
use crate::sketch::{SketchEntity, arc_points, bspline_points, circle_through, spline_points};
use crate::sketch_curve::Curve;

const EPS: f64 = 1e-9;

/// A piece of a curve, for intersection tests.
#[derive(Clone, Copy, Debug)]
enum Prim {
    Seg(DVec2, DVec2),
    /// Center, radius, start angle, signed sweep (±TAU for a full circle).
    Arc(DVec2, f64, f64, f64),
}

/// Center, radius, start angle and signed sweep of the arc a → mid → b.
pub fn arc_frame(a: DVec2, mid: DVec2, b: DVec2) -> Option<(DVec2, f64, f64, f64)> {
    let (c, r) = circle_through(a, mid, b)?;
    let ang = |p: DVec2| (p - c).to_angle();
    let (t0, tm, t1) = (ang(a), ang(mid), ang(b));
    let ccw_span = (t1 - t0).rem_euclid(TAU);
    let ccw = (tm - t0).rem_euclid(TAU) < ccw_span;
    let sweep = if ccw { ccw_span } else { -(TAU - ccw_span) };
    Some((c, r, t0, sweep))
}

fn segs(points: &[DVec2]) -> Vec<Prim> {
    points.windows(2).map(|w| Prim::Seg(w[0], w[1])).collect()
}

fn prims(e: &SketchEntity) -> Vec<Prim> {
    match *e {
        SketchEntity::Line { a, b } => vec![Prim::Seg(a, b)],
        SketchEntity::Circle { center, radius } => vec![Prim::Arc(center, radius, 0.0, TAU)],
        SketchEntity::Arc { a, mid, b } => match arc_frame(a, mid, b) {
            Some((c, r, t0, sw)) => vec![Prim::Arc(c, r, t0, sw)],
            None => vec![Prim::Seg(a, b)],
        },
        // Exact for the straight ones; a fine polyline for ellipses, splines and letters.
        _ => e.outlines().iter().flat_map(|o| segs(o)).collect(),
    }
}

/// Where along the arc `p` (on its circle) lies, from 0 at the start to 1 at the end; `None` if off the arc.
pub(crate) fn arc_param(c: DVec2, start: f64, sweep: f64, p: DVec2) -> Option<f64> {
    let a = (p - c).to_angle();
    let mut d = if sweep >= 0.0 { (a - start).rem_euclid(TAU) } else { (start - a).rem_euclid(TAU) };
    if d > TAU - 1e-9 {
        d = 0.0;
    }
    (d <= sweep.abs() + 1e-9).then(|| (d / sweep.abs()).min(1.0))
}

fn seg_param(a: DVec2, b: DVec2, p: DVec2) -> f64 {
    let d = b - a;
    let l2 = d.length_squared();
    if l2 < EPS * EPS { 0.0 } else { (p - a).dot(d) / l2 }
}

/// Sketch points closer than this (mm) are one point: a cut where a line only grazes a circle, ends that meet.
pub const JOIN_TOL: f64 = 1e-4;

fn line_circle(a: DVec2, b: DVec2, c: DVec2, r: f64) -> Vec<DVec2> {
    let d = b - a;
    let f = a - c;
    let (qa, qb, qc) = (d.dot(d), 2.0 * f.dot(d), f.dot(f) - r * r);
    if qa < EPS * EPS {
        return Vec::new();
    }
    let disc = qb * qb - 4.0 * qa * qc;
    if disc < -1e-9 * qa.max(1.0) {
        return Vec::new();
    }
    // A line that only grazes the circle (half-chord under JOIN_TOL) touches it once, at the foot of the
    // perpendicular: the two roots there are noise, and a cut at either misses the touch point.
    let foot = a + d * (-qb / (2.0 * qa));
    if (r * r - foot.distance_squared(c)).max(0.0).sqrt() < JOIN_TOL {
        return vec![foot];
    }
    let s = disc.max(0.0).sqrt();
    let mut out = vec![a + d * ((-qb - s) / (2.0 * qa))];
    if s > 1e-12 {
        out.push(a + d * ((-qb + s) / (2.0 * qa)));
    }
    out
}

fn circle_circle(c0: DVec2, r0: f64, c1: DVec2, r1: f64) -> Vec<DVec2> {
    let d = c0.distance(c1);
    if d < EPS || d > r0 + r1 + 1e-9 || d < (r0 - r1).abs() - 1e-9 {
        return Vec::new();
    }
    let a = (r0 * r0 - r1 * r1 + d * d) / (2.0 * d);
    let h = (r0 * r0 - a * a).max(0.0).sqrt();
    let dir = (c1 - c0) / d;
    let m = c0 + dir * a;
    let perp = dir.perp() * h;
    if h < 1e-12 { vec![m] } else { vec![m + perp, m - perp] }
}

fn intersections(p: Prim, q: Prim) -> Vec<DVec2> {
    let on = |pr: Prim, x: DVec2| match pr {
        Prim::Seg(a, b) => (-1e-9..=1.0 + 1e-9).contains(&seg_param(a, b, x)),
        Prim::Arc(c, _, s, sw) => arc_param(c, s, sw, x).is_some(),
    };
    let raw = match (p, q) {
        (Prim::Seg(a, b), Prim::Seg(c, d)) => {
            let (r, s) = (b - a, d - c);
            let den = r.perp_dot(s);
            if den.abs() < EPS * r.length().max(1.0) * s.length().max(1.0) {
                // Parallel: overlapping ends still count as meeting points.
                [c, d].into_iter().filter(|x| (x - a).perp_dot(r).abs() < 1e-9 * r.length().max(1.0)).chain([a, b]).collect()
            } else {
                vec![a + r * ((c - a).perp_dot(s) / den)]
            }
        }
        (Prim::Seg(a, b), Prim::Arc(c, r, ..)) | (Prim::Arc(c, r, ..), Prim::Seg(a, b)) => line_circle(a, b, c, r),
        (Prim::Arc(c0, r0, ..), Prim::Arc(c1, r1, ..)) => circle_circle(c0, r0, c1, r1),
    };
    raw.into_iter().filter(|x| on(p, *x) && on(q, *x)).collect()
}

/// Crossings with a coplanar reference edge. Never intersect reference edges with each other.
pub fn edge_crossings(entities: &[SketchEntity], edge: &SketchEntity) -> Vec<DVec2> {
    let boundary = prims(edge);
    let mut hits = Vec::new();
    for p in entities.iter().flat_map(prims) {
        for &q in &boundary {
            // Parallel segments have no isolated crossing. Their endpoints are already snap targets.
            if let (Prim::Seg(a, b), Prim::Seg(c, d)) = (p, q)
                && (b - a).perp_dot(d - c).abs() < EPS * (b - a).length().max(1.0) * (d - c).length().max(1.0)
            {
                continue;
            }
            hits.extend(intersections(p, q));
        }
    }
    hits
}

/// Where the elements' curves cross each other (not where an element meets itself, and not shared ends: those are
/// key points already), for snapping while drawing. At most `cap` points.
pub fn crossings(entities: &[SketchEntity], cap: usize) -> Vec<DVec2> {
    let all: Vec<(usize, Prim)> = entities.iter().enumerate().flat_map(|(i, e)| prims(e).into_iter().map(move |p| (i, p))).collect();
    let ends: Vec<DVec2> = entities.iter().flat_map(crate::constraints::points).collect();
    let mut out: Vec<DVec2> = Vec::new();
    for (k, &(i, p)) in all.iter().enumerate() {
        for &(j, q) in &all[k + 1..] {
            if i == j {
                continue;
            }
            for x in intersections(p, q) {
                let size = x.length().max(1.0) * 1e-7;
                if !ends.iter().any(|e| e.distance(x) < size) && !out.iter().any(|o| o.distance(x) < size) {
                    out.push(x);
                    if out.len() >= cap {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// What can cut a curve: the straight and round ones, and the ellipses and splines as they are.
enum Cutter {
    Prim(Prim),
    Curve(Curve),
}

fn cutters(e: &SketchEntity) -> Vec<Cutter> {
    match Curve::of(e) {
        Some(c) => vec![Cutter::Curve(c)],
        None => prims(e).into_iter().map(Cutter::Prim).collect(),
    }
}

/// Where the curve crosses a straight or round one: parameter along the curve and the point.
fn curve_prim(c: &Curve, q: Prim) -> Vec<(f64, DVec2)> {
    let roots = match q {
        Prim::Seg(a, b) => {
            let n = (b - a).normalize_or_zero().perp();
            c.roots(|p| (p - a).dot(n))
        }
        Prim::Arc(m, r, ..) => c.roots(|p| p.distance(m) - r),
    };
    let on = |x: DVec2| match q {
        Prim::Seg(a, b) => (-1e-9..=1.0 + 1e-9).contains(&seg_param(a, b, x)),
        Prim::Arc(m, _, s, sw) => arc_param(m, s, sw, x).is_some(),
    };
    roots.into_iter().map(|t| (t, c.at(t))).filter(|(_, x)| on(*x)).collect()
}

/// Where other curves cross an ellipse or spline: parameter along it (0..1, rising) and the point.
fn curve_cuts(c: &Curve, cutters: &[Cutter]) -> Vec<(f64, DVec2)> {
    let mut ts: Vec<(f64, DVec2)> = cutters
        .iter()
        .flat_map(|q| match q {
            Cutter::Prim(q) => curve_prim(c, *q),
            Cutter::Curve(d) => c.meets(d).into_iter().map(|(t, _)| (t, c.at(t))).collect(),
        })
        .map(|(t, x)| (if c.closed() { t.rem_euclid(1.0) } else { t }, x))
        .filter(|(t, _)| c.closed() || (-1e-9..=1.0 + 1e-9).contains(t))
        .collect();
    ts.sort_by(|a, b| a.0.total_cmp(&b.0));
    ts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-7);
    ts
}

/// Where other curves cross the target: parameter along it (0..1) and the exact point.
fn cuts(target: Prim, cutters: &[Cutter]) -> Vec<(f64, DVec2)> {
    let mut ts: Vec<(f64, DVec2)> = cutters
        .iter()
        .flat_map(|q| match q {
            Cutter::Prim(q) => intersections(target, *q),
            Cutter::Curve(c) => curve_prim(c, target).into_iter().map(|(_, x)| x).collect(),
        })
        .filter_map(|x| match target {
            Prim::Seg(a, b) => Some((seg_param(a, b, x).clamp(0.0, 1.0), x)),
            Prim::Arc(c, _, s, sw) => arc_param(c, s, sw, x).map(|t| (t, x)),
        })
        .collect();
    ts.sort_by(|a, b| a.0.total_cmp(&b.0));
    ts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-7);
    ts
}

fn cut_params(target: Prim, cutters: &[Cutter]) -> Vec<f64> {
    cuts(target, cutters).into_iter().map(|c| c.0).collect()
}

fn arc_point(c: DVec2, r: f64, start: f64, sweep: f64, t: f64) -> DVec2 {
    c + DVec2::from_angle(start + sweep * t) * r
}

fn sub_arc(c: DVec2, r: f64, start: f64, sweep: f64, t0: f64, t1: f64) -> SketchEntity {
    let p = |t| arc_point(c, r, start, sweep, t);
    SketchEntity::Arc { a: p(t0), mid: p((t0 + t1) / 2.0), b: p(t1) }
}

/// Rectangles and polygons become their sides, so one side can be trimmed.
fn explode(e: &SketchEntity) -> Option<Vec<SketchEntity>> {
    match e {
        SketchEntity::Rectangle { .. } | SketchEntity::Polygon { .. } => {
            Some(e.outline().windows(2).map(|w| SketchEntity::Line { a: w[0], b: w[1] }).collect())
        }
        _ => None,
    }
}

fn distance_to(e: &SketchEntity, p: DVec2) -> f64 {
    e.outline()
        .windows(2)
        .map(|w| {
            let t = seg_param(w[0], w[1], p).clamp(0.0, 1.0);
            p.distance(w[0].lerp(w[1], t))
        })
        .fold(f64::INFINITY, f64::min)
}

/// What [`trim`] did to a sketch's curves.
#[derive(Clone, Debug)]
pub struct Trimmed {
    /// The sketch's new curves.
    pub entities: Vec<SketchEntity>,
    /// The piece that goes.
    pub removed: SketchEntity,
    /// The curves before the cut, with a rectangle or polygon already taken apart into its sides.
    whole: Vec<SketchEntity>,
    /// The curve that was asked for, and how many sides it was taken apart into (1 when it wasn't).
    asked: usize,
    sides: usize,
    /// The curve (in `whole`) that was cut, and how many pieces of it are left, side by side from that place on.
    cut: usize,
    pieces: usize,
}

impl Trimmed {
    /// Where what is left of the cut curve sits in `entities`.
    pub fn kept(&self) -> std::ops::Range<usize> {
        self.cut..self.cut + self.pieces
    }

    /// Where a curve that wasn't cut is now.
    fn moved(&self, whole: usize) -> usize {
        if whole > self.cut { whole + self.pieces - 1 } else { whole }
    }

    /// The construction curves among the old ones, under their new numbers (what's left of one stays one).
    pub fn construction(&self, old: &BTreeSet<u32>) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        for &e in old {
            let e = e as usize;
            let whole = if e == self.asked { e..e + self.sides } else { self.to_whole(e)..self.to_whole(e) + 1 };
            for w in whole {
                let now = if w == self.cut { w..w + self.pieces } else { self.moved(w)..self.moved(w) + 1 };
                out.extend(now.map(|i| i as u32));
            }
        }
        out
    }

    fn to_whole(&self, old: usize) -> usize {
        if old > self.asked { old + self.sides - 1 } else { old }
    }

    /// An element of the old curves as one of `whole`; `None` for what a taken-apart shape no longer has (its center).
    fn element_in_whole(&self, el: Element, old: &[SketchEntity]) -> Option<Element> {
        if el.is_fixed() {
            return Some(el);
        }
        // A rectangle's middle keeps its lines unless one of them is taken apart.
        if let Element::Center { lines } = el {
            let mut l = lines;
            for k in &mut l {
                if *k as usize == self.asked && self.sides != 1 {
                    return None;
                }
                *k = self.to_whole(*k as usize) as u32;
            }
            return Some(Element::Center { lines: l });
        }
        let entity = el.entity() as usize;
        if entity != self.asked || self.sides == 1 {
            let e = self.to_whole(entity) as u32;
            return Some(match el {
                Element::Point { index, .. } => Element::Point { entity: e, index },
                Element::Segment { index, .. } => Element::Segment { entity: e, index },
                _ => Element::Curve { entity: e },
            });
        }
        let side = |k: u32| ((k as usize) < self.sides).then_some(self.asked as u32 + k);
        match (el, old.get(entity)?) {
            (Element::Segment { index, .. }, _) => side(index).map(|entity| Element::Segment { entity, index: 0 }),
            // A rectangle's corners come first; a polygon's follow its center.
            (Element::Point { index, .. }, SketchEntity::Rectangle { .. }) => side(index).map(|entity| Element::Point { entity, index: 0 }),
            (Element::Point { index, .. }, SketchEntity::Polygon { .. }) => {
                side(index.checked_sub(1)?).map(|entity| Element::Point { entity, index: 0 })
            }
            _ => None,
        }
    }

    /// What an element of `whole` can be on the new curves: itself under its new number, or any piece that still has it.
    /// The end that was cut away is nothing any more.
    fn elements_now(&self, el: Element) -> Vec<Element> {
        if el.is_fixed() {
            return vec![el];
        }
        // A rectangle's middle is nothing once one of its lines is cut.
        if let Element::Center { lines } = el {
            if lines.iter().any(|&k| k as usize == self.cut) {
                return Vec::new();
            }
            let mut l = lines.map(|k| self.moved(k as usize) as u32);
            l.sort_unstable();
            return vec![Element::Center { lines: l }];
        }
        let entity = el.entity() as usize;
        let at = |entity: usize| match el {
            Element::Point { index, .. } => Element::Point { entity: entity as u32, index },
            Element::Segment { index, .. } => Element::Segment { entity: entity as u32, index },
            _ => Element::Curve { entity: entity as u32 },
        };
        if entity != self.cut {
            return vec![at(self.moved(entity))];
        }
        let pieces = entity..entity + self.pieces;
        let Element::Point { index, .. } = el else { return pieces.map(at).collect() };
        // The point must still be where it was: an end that is left, a center.
        let Some(was) = self.whole.get(entity).and_then(|e| constraints::points(e).get(index as usize).copied()) else { return Vec::new() };
        let same = was.length().max(1.0) * 1e-7;
        // A center only stands in for a center, an end for an end.
        let was_center = self.whole.get(entity).is_some_and(|e| is_center(e, index as usize));
        pieces
            .flat_map(|j| {
                let e = self.entities.get(j);
                let points = e.map(constraints::points).unwrap_or_default();
                points
                    .into_iter()
                    .enumerate()
                    .filter(move |(k, p)| e.is_some_and(|e| is_center(e, *k)) == was_center && p.distance(was) < same)
                    .map(move |(k, _)| Element::Point { entity: j as u32, index: k as u32 })
            })
            .collect()
    }

    /// An offset on the new curves: every piece of a copy that is left stays with its source, or with a piece of it. The
    /// dimension stays where it was while its pair is there.
    fn offset(&self, old: &[SketchEntity], c: &Constraint) -> Option<Constraint> {
        let Constraint::Offset { pairs, value, at } = c else { return None };
        let now = |el: Element| self.element_in_whole(el, old).map(|el| self.elements_now(el)).unwrap_or_default();
        let holds = |p: &OffsetPair| {
            let one = Constraint::Offset { pairs: vec![*p], value: *value, at: OffsetSpot::default() };
            constraints::residuals(&self.entities, &one).is_some_and(|r| r.iter().all(|v| v.abs() < 1e-5))
        };
        let (mut left, mut spot) = (Vec::new(), None);
        for (i, p) in (0..).zip(pairs) {
            let sources = now(p.source);
            for copy in now(p.copy) {
                let Some(pair) = sources.iter().map(|&source| OffsetPair { source, copy, side: p.side }).find(&holds) else { continue };
                if i == at.pair && spot.is_none() {
                    let was = at.t.and_then(|_| constraints::offset_ends(old, c));
                    let t = was.and_then(|(p, _)| constraints::offset_spot(&self.entities, pair.source, p));
                    spot = Some(OffsetSpot { pair: left.len() as u32, t, out: at.out });
                }
                left.push(pair);
            }
        }
        (!left.is_empty()).then(|| Constraint::Offset { pairs: left, value: *value, at: spot.unwrap_or_default() })
    }

    /// The constraints on the old curves, carried over to the new ones: every one that still holds on what is left.
    /// The ends that were cut away and the sizes the cut changed go; without this the solver would pull the
    /// neighbours after a cut end (#90).
    pub fn constraints(&self, old: &[SketchEntity], list: &[Constraint]) -> Vec<Constraint> {
        let mut out: Vec<Constraint> = Vec::new();
        for c in list {
            if matches!(c, Constraint::Offset { .. }) {
                out.extend(self.offset(old, c));
                continue;
            }
            let options: Option<Vec<Vec<Element>>> =
                c.elements().into_iter().map(|el| Some(self.elements_now(self.element_in_whole(el, old)?))).collect();
            let Some(options) = options else { continue };
            let touched = c.entities().iter().any(|e| *e as usize == self.asked);
            // Directions hold on every piece; the rest stays on one.
            let every = matches!(
                c,
                Constraint::Horizontal { .. }
                    | Constraint::Vertical { .. }
                    | Constraint::Parallel { .. }
                    | Constraint::Perpendicular { .. }
                    | Constraint::Concentric { .. }
                    | Constraint::Radius { .. }
                    | Constraint::Lock { .. }
                    | Constraint::LockPoint { .. }
            );
            for combo in combinations(&options) {
                let Some(mut now) = c.with_elements(&combo) else { continue };
                // A circle's diameter placed by hand has no place on the arcs it was cut into.
                if let (true, Constraint::Radius { spot, .. }) = (touched, &mut now) {
                    *spot = None;
                }
                let holds = !touched
                    || constraints::residuals(&self.entities, &now).is_some_and(|r| r.iter().all(|v| v.abs() < 1e-5))
                        && constraints::residuals(old, c).is_some_and(|r| r.iter().all(|v| v.abs() < 1e-4));
                if holds {
                    out.push(now);
                    if !every {
                        break;
                    }
                }
            }
        }
        out
    }
}

/// Whether a curve's point `k` (as in `constraints::points`) is its center.
fn is_center(e: &SketchEntity, k: usize) -> bool {
    match e {
        SketchEntity::Circle { .. } | SketchEntity::Ellipse { .. } | SketchEntity::Polygon { .. } => k == 0,
        SketchEntity::Arc { .. } => k == 2,
        SketchEntity::Rectangle { .. } => k == 4,
        _ => false,
    }
}

/// Every way to take one of each.
fn combinations(options: &[Vec<Element>]) -> Vec<Vec<Element>> {
    options.iter().fold(vec![Vec::new()], |acc, opts| {
        acc.iter()
            .flat_map(|head| {
                opts.iter().map(move |o| {
                    let mut v = head.clone();
                    v.push(*o);
                    v
                })
            })
            .collect()
    })
}

/// Removes the piece of curve `index` around `at`, between the nearest crossings with the other curves
/// (the whole curve if nothing crosses it).
pub fn trim(entities: &[SketchEntity], index: usize, at: DVec2) -> Result<Trimmed, &'static str> {
    let target = entities.get(index).ok_or("no such sketch curve")?;
    if let Some(sides) = explode(target) {
        let pick = sides.iter().enumerate().min_by(|a, b| distance_to(a.1, at).total_cmp(&distance_to(b.1, at))).map_or(0, |(i, _)| i);
        let mut list: Vec<SketchEntity> = entities[..index].to_vec();
        list.extend(sides.iter().cloned());
        list.extend(entities[index + 1..].iter().cloned());
        return Ok(Trimmed { asked: index, sides: sides.len(), ..trim(&list, index + pick, at)? });
    }
    let cutters: Vec<Cutter> = entities.iter().enumerate().filter(|(j, _)| *j != index).flat_map(|(_, e)| cutters(e)).collect();
    let (pieces, removed): (Vec<SketchEntity>, SketchEntity) = match *target {
        SketchEntity::Line { a, b } => {
            let mut ts = cuts(Prim::Seg(a, b), &cutters);
            ts.extend([(0.0, a), (1.0, b)]);
            let tc = seg_param(a, b, at).clamp(0.0, 1.0);
            // Exact crossing points, so the pieces still close regions.
            let lo = ts.iter().copied().filter(|t| t.0 <= tc).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((0.0, a));
            let hi = ts.iter().copied().filter(|t| t.0 >= tc).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((1.0, b));
            let mut out = Vec::new();
            if lo.0 > 1e-7 {
                out.push(SketchEntity::Line { a, b: lo.1 });
            }
            if hi.0 < 1.0 - 1e-7 {
                out.push(SketchEntity::Line { a: hi.1, b });
            }
            (out, SketchEntity::Line { a: lo.1, b: hi.1 })
        }
        SketchEntity::Arc { a, mid, b } => {
            let Some((c, r, s, sw)) = arc_frame(a, mid, b) else { return Err("this arc is degenerate") };
            let ts = cut_params(Prim::Arc(c, r, s, sw), &cutters);
            let tc = arc_param(c, s, sw, at).unwrap_or_else(|| if at.distance(a) < at.distance(b) { 0.0 } else { 1.0 });
            let lo = ts.iter().copied().filter(|t| *t <= tc).fold(0.0, f64::max);
            let hi = ts.iter().copied().filter(|t| *t >= tc).fold(1.0, f64::min);
            let mut out = Vec::new();
            if lo > 1e-7 {
                out.push(sub_arc(c, r, s, sw, 0.0, lo));
            }
            if hi < 1.0 - 1e-7 {
                out.push(sub_arc(c, r, s, sw, hi, 1.0));
            }
            (out, sub_arc(c, r, s, sw, lo, hi))
        }
        SketchEntity::Circle { center, radius } => {
            let ts = cut_params(Prim::Arc(center, radius, 0.0, TAU), &cutters);
            let mut ts: Vec<f64> = ts.into_iter().map(|t| t.rem_euclid(1.0)).collect();
            ts.sort_by(f64::total_cmp);
            ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
            if ts.len() < 2 {
                (Vec::new(), target.clone())
            } else {
                let tc = ((at - center).to_angle() / TAU).rem_euclid(1.0);
                // The crossing just before the click and the one just after (wrapping around).
                let before = ts.iter().rev().copied().find(|t| *t <= tc).unwrap_or(ts[ts.len() - 1]);
                let after = ts.iter().copied().find(|t| *t > tc).unwrap_or(ts[0]);
                let keep = (before - after).rem_euclid(1.0);
                let gone = (after - before).rem_euclid(1.0);
                (
                    vec![sub_arc(center, radius, after * TAU, keep * TAU, 0.0, 1.0)],
                    sub_arc(center, radius, before * TAU, gone * TAU, 0.0, 1.0),
                )
            }
        }
        SketchEntity::Ellipse { .. } | SketchEntity::Spline { .. } | SketchEntity::ControlSpline { .. } => {
            let Some(c) = Curve::of(target) else { return Err("this curve is degenerate") };
            let ts = curve_cuts(&c, &cutters);
            let tc = c.nearest(at);
            if c.closed() {
                // Round the loop: the crossing just before the click and the one just after.
                match (ts.first(), ts.last()) {
                    (Some(first), Some(last)) if ts.len() >= 2 => {
                        let before = ts.iter().rev().find(|t| t.0 <= tc).copied().unwrap_or((last.0 - 1.0, last.1));
                        let after = ts.iter().find(|t| t.0 > tc).copied().unwrap_or((first.0 + 1.0, first.1));
                        let stays = c.piece(after.0, before.0 + 1.0, after.1, before.1);
                        (vec![stays], c.piece(before.0, after.0, before.1, after.1))
                    }
                    _ => (Vec::new(), target.clone()),
                }
            } else {
                let (start, end) = ((0.0, c.at(0.0)), (1.0, c.at(1.0)));
                let inner = || ts.iter().copied().filter(|t| t.0 > 1e-6 && t.0 < 1.0 - 1e-6);
                let lo = inner().filter(|t| t.0 <= tc).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or(start);
                let hi = inner().filter(|t| t.0 > tc).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or(end);
                let mut out = Vec::new();
                if lo.0 > 0.0 {
                    out.push(c.piece(0.0, lo.0, start.1, lo.1));
                }
                if hi.0 < 1.0 {
                    out.push(c.piece(hi.0, 1.0, hi.1, end.1));
                }
                let gone = if out.is_empty() { target.clone() } else { c.piece(lo.0, hi.0, lo.1, hi.1) };
                (out, gone)
            }
        }
        SketchEntity::Text { .. } => {
            let crossed = prims(target).iter().any(|p| !cut_params(*p, &cutters).is_empty());
            if crossed {
                return Err("Trim can't cut letters");
            }
            (Vec::new(), target.clone())
        }
        SketchEntity::Rectangle { .. } | SketchEntity::Polygon { .. } => return Err("could not split the shape"),
    };
    let mut list: Vec<SketchEntity> = entities[..index].to_vec();
    let count = pieces.len();
    list.extend(pieces);
    list.extend(entities[index + 1..].iter().cloned());
    Ok(Trimmed { entities: list, removed, whole: entities.to_vec(), asked: index, sides: 1, cut: index, pieces: count })
}

/// What [`extend`] makes of a curve.
#[derive(Clone, Debug)]
pub struct Extended {
    pub curve: SketchEntity,
    /// Which end moved (a point of the curve, as in `constraints::points`) and where to.
    pub end: u32,
    pub to: DVec2,
}

/// Line or arc `index` lengthened at the end nearer to `at`, as far as the next curve in its way; at the other end when
/// nothing lies beyond that one.
pub fn extend(entities: &[SketchEntity], index: usize, at: DVec2) -> Result<Extended, &'static str> {
    let target = entities.get(index).ok_or("no such sketch curve")?;
    let cutters: Vec<Cutter> = entities.iter().enumerate().filter(|(j, _)| *j != index).flat_map(|(_, e)| cutters(e)).collect();
    let mut beyond: Vec<Cutter> = Vec::new();
    // Where the other curves would go on count too, and so do the sketch's axes: a line runs on both ways, an arc
    // round its whole circle. Not a line lying along the one being extended: its
    // ends would count as crossings (a line ahead on the same line is dealt with below).
    let along = |a: DVec2, b: DVec2| match *target {
        SketchEntity::Line { a: p, b: q } => (q - p).try_normalize().is_some_and(|d| {
            let tol = 1e-7 * (1.0 + p.length());
            d.perp_dot(a - p).abs() < tol && d.perp_dot(b - p).abs() < tol
        }),
        _ => false,
    };
    let mut lines = vec![(DVec2::new(-REACH, 0.0), DVec2::new(REACH, 0.0)), (DVec2::new(0.0, -REACH), DVec2::new(0.0, REACH))];
    for (_, e) in entities.iter().enumerate().filter(|(j, _)| *j != index) {
        match *e {
            SketchEntity::Line { a, b } => {
                if let Some(d) = (b - a).try_normalize() {
                    lines.push((a - d * REACH, b + d * REACH));
                }
            }
            SketchEntity::Arc { a, mid, b } => {
                if let Some((c, r)) = circle_through(a, mid, b) {
                    beyond.push(Cutter::Prim(Prim::Arc(c, r, 0.0, TAU)));
                }
            }
            _ => {}
        }
    }
    beyond.extend(lines.into_iter().filter(|(a, b)| !along(*a, *b)).map(|(a, b)| Cutter::Prim(Prim::Seg(a, b))));
    // The first crossing past the start of `way`, at least a hair away. A real curve's crossing wins over a
    // continuation's at the same place (the continuations are long, so their crossings are a little less exact).
    let first = |way: Prim, length: f64| {
        let least = 1e-6 / length.max(1e-9);
        let pick = |list: &[Cutter]| cuts(way, list).into_iter().filter(|(t, _)| *t > least).min_by(|x, y| x.0.total_cmp(&y.0));
        match (pick(&cutters), pick(&beyond)) {
            (Some(real), Some(far)) => Some(if far.0 < real.0 - 1e-6 / length.max(1e-9) { far } else { real }),
            (real, far) => real.or(far),
        }
    };
    let found = match *target {
        SketchEntity::Line { a, b } => {
            let dir = (b - a).try_normalize().ok_or("this line has no length")?;
            // A line lying on the same line further on: this one stops at its near end (the two stay apart).
            let in_line = |from: DVec2, dir: DVec2| {
                let tol = 1e-7 * (1.0 + from.length());
                entities
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != index)
                    .filter_map(|(_, e)| match *e {
                        SketchEntity::Line { a: p, b: q } => Some((p, q)),
                        _ => None,
                    })
                    .filter(|(p, q)| dir.perp_dot(*p - from).abs() < tol && dir.perp_dot(*q - from).abs() < tol)
                    .flat_map(|(p, q)| [(p - from).dot(dir), (q - from).dot(dir)])
                    .filter(|t| *t > 1e-6)
                    .min_by(|x, y| x.total_cmp(y))
            };
            let out = |end: u32| {
                let (from, dir) = if end == 0 { (a, -dir) } else { (b, dir) };
                let crossing = first(Prim::Seg(from, from + dir * REACH), REACH).map(|(t, x)| (t * REACH, x));
                let along = in_line(from, dir).map(|t| (t, from + dir * t));
                let (_, to) = match (crossing, along) {
                    (Some(c), Some(l)) => {
                        if l.0 < c.0 {
                            l
                        } else {
                            c
                        }
                    }
                    (c, l) => c.or(l)?,
                };
                let curve = if end == 0 { SketchEntity::Line { a: to, b } } else { SketchEntity::Line { a, b: to } };
                Some(Extended { curve, end, to })
            };
            let near = if seg_param(a, b, at) < 0.5 { 0 } else { 1 };
            out(near).or_else(|| out(1 - near))
        }
        SketchEntity::Arc { a, mid, b } => {
            let (c, r, s, sw) = arc_frame(a, mid, b).ok_or("this arc is degenerate")?;
            // Round the rest of its circle.
            let rest = (TAU - sw.abs()) * sw.signum();
            let out = |end: u32| {
                let way = if end == 0 { Prim::Arc(c, r, s, -rest) } else { Prim::Arc(c, r, s + sw, rest) };
                let (t, to) = first(way, rest.abs() * r).filter(|(t, _)| *t < 1.0 - 1e-9)?;
                let more = sw + rest * t;
                let m = |from: f64| arc_point(c, r, from, more, 0.5);
                let curve =
                    if end == 0 { SketchEntity::Arc { a: to, mid: m(s - rest * t), b } } else { SketchEntity::Arc { a, mid: m(s), b: to } };
                Some(Extended { curve, end, to })
            };
            let near = if arc_param(c, s, sw, at).map_or(a.distance(at) < b.distance(at), |t| t < 0.5) { 0 } else { 1 };
            out(near).or_else(|| out(1 - near))
        }
        _ => return Err("Extend works on lines and arcs"),
    };
    found.ok_or("There's nothing in that direction to extend to")
}

/// How far Extend looks for something to end at, in millimeters.
const REACH: f64 = 1e5;

/// What point `p` lies on among the curves (not `index` itself): one of their points, a straight side, a circle or arc.
pub fn lies_on(entities: &[SketchEntity], index: usize, p: DVec2) -> Option<Element> {
    let near = p.length().max(1.0) * 1e-7;
    let others = || entities.iter().enumerate().filter(|(j, _)| *j != index);
    let point = others().find_map(|(j, e)| {
        let k = constraints::points(e).iter().position(|q| q.distance(p) < near)?;
        (!is_center(e, k)).then_some(Element::Point { entity: j as u32, index: k as u32 })
    });
    point.or_else(|| {
        others().find_map(|(j, e)| {
            let entity = j as u32;
            let side =
                constraints::segments(e).iter().position(|(a, b)| p.distance(a.lerp(*b, seg_param(*a, *b, p).clamp(0.0, 1.0))) < near);
            match (side, e) {
                (Some(k), _) => Some(Element::Segment { entity, index: k as u32 }),
                (None, SketchEntity::Circle { center, radius }) => {
                    ((p.distance(*center) - radius).abs() < near).then_some(Element::Curve { entity })
                }
                (None, SketchEntity::Arc { a, mid, b }) => {
                    let (c, r, s, sw) = arc_frame(*a, *mid, *b)?;
                    ((p.distance(c) - r).abs() < near && arc_param(c, s, sw, p).is_some()).then_some(Element::Curve { entity })
                }
                _ => None,
            }
        })
    })
}

/// A copy of the curve moved sideways by `d`: outwards for closed shapes and arcs (away from the center),
/// to the left of a → b for lines. `None` when it would collapse.
pub fn offset(e: &SketchEntity, d: f64) -> Option<SketchEntity> {
    if !d.is_finite() {
        return None;
    }
    Some(match *e {
        SketchEntity::Line { a, b } => {
            let n = (b - a).try_normalize()?.perp() * d;
            SketchEntity::Line { a: a + n, b: b + n }
        }
        SketchEntity::Rectangle { min, max } => {
            let (min, max) = (min - DVec2::splat(d), max + DVec2::splat(d));
            if max.x - min.x < EPS || max.y - min.y < EPS {
                return None;
            }
            SketchEntity::Rectangle { min, max }
        }
        SketchEntity::Circle { center, radius } => {
            let r = radius + d;
            (r > EPS).then_some(SketchEntity::Circle { center, radius: r })?
        }
        SketchEntity::Polygon { center, radius, sides, angle, inner } => {
            // Sides move by d, so corners move by d / cos(half the corner angle at the center).
            let r = radius + d / (PI / sides.clamp(3, SketchEntity::MAX_SIDES) as f64).cos();
            (r > EPS).then_some(SketchEntity::Polygon { center, radius: r, sides, angle, inner })?
        }
        SketchEntity::Arc { a, mid, b } => {
            let (c, r) = circle_through(a, mid, b)?;
            let k = (r + d) / r;
            if r + d <= EPS {
                return None;
            }
            let s = |p: DVec2| c + (p - c) * k;
            SketchEntity::Arc { a: s(a), mid: s(mid), b: s(b) }
        }
        SketchEntity::Spline { ref points } => {
            let n = points.len();
            if n < 2 {
                return None;
            }
            let moved = (0..n)
                .map(|i| {
                    let t = points[(i + 1).min(n - 1)] - points[i.saturating_sub(1)];
                    t.try_normalize().map(|t| points[i] + t.perp() * d)
                })
                .collect::<Option<Vec<_>>>()?;
            SketchEntity::Spline { points: moved }
        }
        // Poles moved along the control polygon's normals: close to an offset for gentle curves.
        SketchEntity::ControlSpline { ref poles } => match offset(&SketchEntity::Spline { points: poles.clone() }, d)? {
            SketchEntity::Spline { points } => SketchEntity::ControlSpline { poles: points },
            _ => return None,
        },
        // The offset of an ellipse isn't an ellipse; not drawn yet. Text doesn't offset.
        SketchEntity::Ellipse { .. } | SketchEntity::Text { .. } => return None,
    })
}

/// A projected curve as a sketch element: a line when the points lie on one (an edge seen side-on), else a
/// spline through them. `None` if it collapses to a point.
pub fn fit_polyline(points: &[DVec2]) -> Option<SketchEntity> {
    let mut pts: Vec<DVec2> = Vec::with_capacity(points.len());
    for p in points {
        if pts.last().is_none_or(|q| q.distance(*p) > 1e-9) {
            pts.push(*p);
        }
    }
    let first = *pts.first()?;
    let far = pts.iter().copied().max_by(|a, b| a.distance(first).total_cmp(&b.distance(first)))?;
    let size = first.distance(far);
    if size < 1e-9 {
        return None;
    }
    let dir = (far - first) / size;
    if pts.iter().all(|p| (*p - first).perp_dot(dir).abs() < 1e-6 * size.max(1.0)) {
        // Straight: span the extremes along the line.
        let (lo, hi) = pts.iter().fold((0.0f64, 0.0f64), |(lo, hi), p| {
            let t = (*p - first).dot(dir);
            (lo.min(t), hi.max(t))
        });
        return Some(SketchEntity::Line { a: first + dir * lo, b: first + dir * hi });
    }
    if pts.len() > 1000 {
        return None;
    }
    Some(SketchEntity::Spline { points: pts })
}

/// A curve flattened onto another sketch's plane, where `m` takes one plane's coordinates to the other's. Parallel planes
/// keep the kind of curve. On tilted ones a circle becomes an ellipse and an arc a smooth curve; a plane square to the
/// other sees every curve as a straight line. Empty when it would collapse to a point, and for letters seen tilted or
/// from behind.
pub fn flatten(e: &SketchEntity, m: DAffine2) -> Vec<SketchEntity> {
    let det = m.matrix2.determinant();
    if !m.is_finite() {
        return Vec::new();
    }
    let parallel = det.abs() > 1.0 - 1e-12;
    let straight = |a: DVec2, b: DVec2| fit_polyline(&[a, b]);
    if let SketchEntity::Text { .. } = e {
        return if parallel && det > 0.0 { transform(e, m) } else { Vec::new() };
    }
    if parallel {
        let pts = e.outline();
        let sound = pts.iter().any(|p| p.distance(pts[0]) > EPS);
        return if sound { transform(e, m) } else { Vec::new() };
    }
    let mapped = |pts: Vec<DVec2>| pts.into_iter().map(|p| m.transform_point2(p)).collect::<Vec<_>>();
    // Half-axes of the ellipse a circle or an ellipse becomes, the longer one with its direction.
    let ellipse = |center: DVec2, rx: f64, ry: f64, angle: f64| {
        let u = m.transform_vector2(DVec2::from_angle(angle) * rx);
        let v = m.transform_vector2(DVec2::from_angle(angle).perp() * ry);
        let (p, q, r) = (u.x * u.x + v.x * v.x, u.x * u.y + v.x * v.y, u.y * u.y + v.y * v.y);
        let long = ((p + r) / 2.0 + ((p - r) / 2.0).hypot(q)).sqrt();
        let short = if long > 0.0 { u.perp_dot(v).abs() / long } else { 0.0 };
        (m.transform_point2(center), long, short, 0.5 * (2.0 * q).atan2(p - r))
    };
    let round = match *e {
        SketchEntity::Circle { center, radius } => Some(ellipse(center, radius, radius, 0.0)),
        SketchEntity::Ellipse { center, rx, ry, angle } => Some(ellipse(center, rx, ry, angle)),
        _ => None,
    };
    if let Some((center, rx, ry, angle)) = round {
        if ry > 1e-6 {
            return vec![SketchEntity::Ellipse { center, rx, ry, angle }];
        }
        let d = DVec2::from_angle(angle) * rx;
        return straight(center - d, center + d).into_iter().collect();
    }
    if det.abs() < 1e-7 {
        let pts = match *e {
            SketchEntity::Arc { a, mid, b } => arc_points(a, mid, b, 2000),
            SketchEntity::ControlSpline { ref poles } => bspline_points(poles, 64),
            _ => e.outline(),
        };
        return fit_polyline(&mapped(pts)).into_iter().collect();
    }
    match *e {
        SketchEntity::Arc { a, mid, b } => fit_polyline(&mapped(arc_points(a, mid, b, 32))).into_iter().collect(),
        // Through more points than it was drawn with: the curve through the flattened ones alone would bulge otherwise.
        SketchEntity::Spline { ref points } => {
            let per = (900 / points.len().max(1)).clamp(1, 16);
            vec![SketchEntity::Spline { points: mapped(spline_points(points, per)) }]
        }
        SketchEntity::ControlSpline { ref poles } => vec![SketchEntity::ControlSpline { poles: mapped(poles.clone()) }],
        _ => mapped(e.outline()).windows(2).filter_map(|w| straight(w[0], w[1])).collect(),
    }
}

/// The curve moved by a rigid map (move, turn or mirror) in sketch coordinates. A rectangle that no longer
/// lines up with the sketch axes comes back as its four sides.
pub fn transform(e: &SketchEntity, m: DAffine2) -> Vec<SketchEntity> {
    let p = |q: DVec2| m.transform_point2(q);
    let angle_of = |a: f64| m.transform_vector2(DVec2::from_angle(a)).to_angle();
    // How much a scale grows sizes (1 for moves, turns and mirrors): radii, text heights. A non-uniform scale
    // grows them by the average.
    let k = m.matrix2.determinant().abs().sqrt();
    match *e {
        SketchEntity::Line { a, b } => vec![SketchEntity::Line { a: p(a), b: p(b) }],
        SketchEntity::Circle { center, radius } => vec![SketchEntity::Circle { center: p(center), radius: radius * k }],
        SketchEntity::Arc { a, mid, b } => vec![SketchEntity::Arc { a: p(a), mid: p(mid), b: p(b) }],
        SketchEntity::Spline { ref points } => vec![SketchEntity::Spline { points: points.iter().map(|q| p(*q)).collect() }],
        SketchEntity::ControlSpline { ref poles } => vec![SketchEntity::ControlSpline { poles: poles.iter().map(|q| p(*q)).collect() }],
        SketchEntity::Polygon { center, radius, sides, angle, inner } => {
            vec![SketchEntity::Polygon { center: p(center), radius: radius * k, sides, angle: angle_of(angle), inner }]
        }
        SketchEntity::Ellipse { center, rx, ry, angle } => {
            vec![SketchEntity::Ellipse { center: p(center), rx: rx * k, ry: ry * k, angle: angle_of(angle) }]
        }
        // Letters move and turn but never read mirrored.
        SketchEntity::Text { origin, ref text, size, angle, ref font } => {
            vec![SketchEntity::Text { origin: p(origin), text: text.clone(), size: size * k, angle: angle_of(angle), font: font.clone() }]
        }
        SketchEntity::Rectangle { min, max } => {
            // Still square to the sketch's axes (moved, scaled, turned by a quarter): still a rectangle.
            let (x, y) = (m.transform_vector2(DVec2::X), m.transform_vector2(DVec2::Y));
            let tiny = |v: f64, of: DVec2| v.abs() <= 1e-9 * of.length().max(1e-300);
            if (tiny(x.y, x) && tiny(y.x, y)) || (tiny(x.x, x) && tiny(y.y, y)) {
                vec![SketchEntity::rectangle(p(min), p(max))]
            } else {
                e.outline().windows(2).map(|w| SketchEntity::Line { a: p(w[0]), b: p(w[1]) }).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;

    /// Seen from a plane turned by `degrees` around the u axis, 5 mm aside.
    fn tilt(degrees: f64) -> DAffine2 {
        DAffine2::from_cols(DVec2::X, DVec2::new(0.0, degrees.to_radians().cos()), DVec2::new(5.0, 0.0))
    }

    #[test]
    fn flattening_keeps_curves_on_parallel_planes() {
        let kinds = [
            SketchEntity::Line { a: v(1.0, 2.0), b: v(3.0, 4.0) },
            SketchEntity::Arc { a: v(1.0, 0.0), mid: v(0.0, 1.0), b: v(-1.0, 0.0) },
            SketchEntity::Circle { center: v(2.0, 2.0), radius: 3.0 },
            SketchEntity::Ellipse { center: v(0.0, 0.0), rx: 5.0, ry: 2.0, angle: 0.3 },
            SketchEntity::Spline { points: vec![v(0.0, 0.0), v(3.0, 2.0), v(5.0, 0.0)] },
            SketchEntity::ControlSpline { poles: vec![v(0.0, 0.0), v(3.0, 2.0), v(5.0, 0.0)] },
            SketchEntity::Rectangle { min: v(0.0, 0.0), max: v(4.0, 2.0) },
        ];
        for e in kinds {
            assert_eq!(flatten(&e, DAffine2::IDENTITY), [e]);
        }
        let mirrored = DAffine2::from_cols(-DVec2::X, DVec2::Y, DVec2::ZERO);
        let arc = SketchEntity::Arc { a: v(1.0, 0.0), mid: v(0.0, 1.0), b: v(0.0, -1.0) };
        assert_eq!(flatten(&arc, mirrored), [SketchEntity::Arc { a: v(-1.0, 0.0), mid: v(0.0, 1.0), b: v(0.0, -1.0) }]);
        let text = SketchEntity::Text { origin: v(0.0, 0.0), text: "A".into(), size: 5.0, angle: 0.0, font: None };
        assert_eq!(flatten(&text, DAffine2::IDENTITY).len(), 1);
        assert!(flatten(&text, mirrored).is_empty() && flatten(&text, tilt(30.0)).is_empty());
    }

    #[test]
    fn flattening_onto_a_tilted_plane() {
        let m = tilt(60.0);
        let circle = flatten(&SketchEntity::Circle { center: v(0.0, 4.0), radius: 10.0 }, m);
        let [SketchEntity::Ellipse { center, rx, ry, angle }] = circle[..] else { panic!("{circle:?}") };
        assert!(center.distance(v(5.0, 2.0)) < 1e-9 && (rx - 10.0).abs() < 1e-9 && (ry - 5.0).abs() < 1e-9 && angle.sin().abs() < 1e-9);
        // An ellipse's outline lands on the flattened ellipse.
        let e = SketchEntity::Ellipse { center: v(1.0, 2.0), rx: 6.0, ry: 2.0, angle: 0.7 };
        let flat = flatten(&e, m);
        let [SketchEntity::Ellipse { center, rx, ry, angle }] = flat[..] else { panic!("{flat:?}") };
        for p in e.outline() {
            let q = DVec2::from_angle(-angle).rotate(m.transform_point2(p) - center);
            assert!(((q.x / rx).powi(2) + (q.y / ry).powi(2) - 1.0).abs() < 1e-9);
        }
        // Arcs and curves through points: along the flattened original to a few thousandths.
        for e in [
            SketchEntity::Arc { a: v(10.0, 0.0), mid: v(0.0, 10.0), b: v(-10.0, 0.0) },
            SketchEntity::Spline { points: vec![v(0.0, 0.0), v(3.0, 9.0), v(12.0, -4.0), v(20.0, 0.0)] },
            SketchEntity::ControlSpline { poles: vec![v(0.0, 0.0), v(3.0, 9.0), v(12.0, -4.0), v(20.0, 0.0)] },
        ] {
            let made = flatten(&e, m);
            assert_eq!(made.len(), 1);
            let near = made[0].outline();
            for p in e.outline() {
                let p = m.transform_point2(p);
                let off = near
                    .windows(2)
                    .map(|w| {
                        let d = w[1] - w[0];
                        let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
                        p.distance(w[0] + d * t)
                    })
                    .fold(f64::INFINITY, f64::min);
                assert!(off < 0.01, "{e:?}: {off}");
            }
        }
        assert_eq!(flatten(&SketchEntity::Rectangle { min: v(0.0, 0.0), max: v(4.0, 2.0) }, m).len(), 4);
    }

    #[test]
    fn flattening_seen_end_on() {
        let m = tilt(90.0);
        assert!(flatten(&SketchEntity::Line { a: v(1.0, 0.0), b: v(1.0, 8.0) }, m).is_empty(), "a line end-on is no curve");
        for (e, a, b) in [
            (SketchEntity::Line { a: v(0.0, 0.0), b: v(3.0, 8.0) }, 5.0, 8.0),
            (SketchEntity::Circle { center: v(0.0, 4.0), radius: 10.0 }, -5.0, 15.0),
            (SketchEntity::Arc { a: v(0.0, 10.0), mid: v(10.0, 0.0), b: v(0.0, -10.0) }, 5.0, 15.0),
            (SketchEntity::Rectangle { min: v(0.0, 0.0), max: v(4.0, 2.0) }, 5.0, 9.0),
        ] {
            let made = flatten(&e, m);
            let [SketchEntity::Line { a: p, b: q }] = made[..] else { panic!("{made:?}") };
            assert!((p.x.min(q.x) - a).abs() < 1e-4 && (p.x.max(q.x) - b).abs() < 1e-4 && p.y.abs() < 1e-9 && q.y.abs() < 1e-9);
        }
        assert!(flatten(&SketchEntity::Line { a: v(0.0, 0.0), b: v(f64::NAN, 8.0) }, m).is_empty());
    }

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    #[test]
    fn scaling_grows_radii_and_keeps_rectangles() {
        let half = DAffine2::from_scale(v(0.5, 0.5));
        assert_eq!(
            transform(&SketchEntity::Circle { center: v(4.0, 0.0), radius: 2.0 }, half),
            vec![SketchEntity::Circle { center: v(2.0, 0.0), radius: 1.0 }]
        );
        let r = transform(&SketchEntity::rectangle(v(0.0, 0.0), v(4.0, 2.0)), half);
        assert_eq!(r, vec![SketchEntity::rectangle(v(0.0, 0.0), v(2.0, 1.0))], "a shrunk rectangle stays one rectangle");
        let turned = transform(&SketchEntity::Circle { center: v(0.0, 0.0), radius: 3.0 }, DAffine2::from_angle(1.0));
        assert!(matches!(turned[0], SketchEntity::Circle { radius, .. } if (radius - 3.0).abs() < 1e-12), "a turn keeps the radius");
    }

    #[test]
    fn trim_the_middle_of_a_crossed_line() {
        let es = vec![
            SketchEntity::Line { a: v(0.0, 0.0), b: v(10.0, 0.0) },
            SketchEntity::Line { a: v(3.0, -1.0), b: v(3.0, 1.0) },
            SketchEntity::Line { a: v(7.0, -1.0), b: v(7.0, 1.0) },
        ];
        let out = trim(&es, 0, v(5.0, 0.1)).unwrap().entities;
        assert_eq!(out.len(), 4);
        assert_eq!(out[0], SketchEntity::Line { a: v(0.0, 0.0), b: v(3.0, 0.0) });
        assert_eq!(out[1], SketchEntity::Line { a: v(7.0, 0.0), b: v(10.0, 0.0) });
        // An end piece goes, and an uncrossed line goes entirely.
        assert_eq!(trim(&es, 0, v(1.0, 0.0)).unwrap().entities[0], SketchEntity::Line { a: v(3.0, 0.0), b: v(10.0, 0.0) });
        assert_eq!(trim(&es[..1], 0, v(1.0, 0.0)).unwrap().entities.len(), 0);
    }

    #[test]
    fn trimming_a_side_keeps_the_others_offset() {
        use crate::constraints::{error, offset_tests::frame};
        let pairs = |cs: &[Constraint]| match cs {
            [Constraint::Offset { pairs, .. }] => pairs.iter().map(|p| (p.source.entity(), p.copy.entity())).collect::<Vec<_>>(),
            _ => panic!("{cs:?}"),
        };
        // One side of the copy goes whole.
        let (es, c) = frame(3.5, OffsetSpot::default());
        let out = trim(&es, 4, v(20.0, -3.5)).unwrap();
        let left = out.constraints(&es, std::slice::from_ref(&c));
        assert_eq!(pairs(&left), [(1, 4), (2, 5), (3, 6)]);
        assert!(error(&out.entities, &left) < 1e-9);
        // Its middle goes: both pieces left are still the same side's.
        let mut es = es;
        es.extend([10.0, 30.0].map(|x| SketchEntity::Line { a: v(x, -6.0), b: v(x, -2.0) }));
        let out = trim(&es, 4, v(20.0, -3.5)).unwrap();
        let left = out.constraints(&es, &[c]);
        assert_eq!(pairs(&left), [(0, 4), (0, 5), (1, 6), (2, 7), (3, 8)]);
        assert!(error(&out.entities, &left) < 1e-9);
    }

    #[test]
    fn trimming_a_circle_leaves_its_pieces_radius_in_its_own_place() {
        use crate::constraints::RoundSpot;
        let es = vec![SketchEntity::Circle { center: v(0.0, 0.0), radius: 5.0 }, SketchEntity::Line { a: v(-6.0, 0.0), b: v(6.0, 0.0) }];
        let moved = Constraint::Radius { a: Element::Curve { entity: 0 }, value: 5.0, spot: Some(RoundSpot { angle: 0.3, along: 0.5 }) };
        let cut = trim(&es, 0, v(0.0, 5.0)).unwrap();
        let carried = cut.constraints(&es, &[moved]);
        assert!(!carried.is_empty());
        for c in carried {
            assert!(matches!(c, Constraint::Radius { spot: None, .. }), "{c:?}");
        }
    }

    #[test]
    fn trim_a_circle_across_a_line_leaves_an_arc() {
        let es = vec![SketchEntity::Circle { center: v(0.0, 0.0), radius: 5.0 }, SketchEntity::Line { a: v(-6.0, 0.0), b: v(6.0, 0.0) }];
        let Trimmed { entities: out, removed: gone, .. } = trim(&es, 0, v(0.0, 5.0)).unwrap();
        let SketchEntity::Arc { mid: gm, .. } = gone else { panic!() };
        assert!(gm.distance(v(0.0, 5.0)) < 1e-9);
        let SketchEntity::Arc { a, mid, b } = out[0] else { panic!("{out:?}") };
        assert!(mid.distance(v(0.0, -5.0)) < 1e-9, "the lower half stays: {mid}");
        assert!((a.y.abs() + b.y.abs()) < 1e-9);
    }

    #[test]
    fn trim_a_circle_at_a_line_it_only_grazes_cuts_at_the_touch_point() {
        // The lines sit 1.5e-10 inside the circle, as solver noise leaves them.
        let es = vec![
            SketchEntity::Circle { center: v(0.0, 27.0), radius: 13.0 },
            SketchEntity::Line { a: v(13.0 - 1.5e-10, 4.0), b: v(13.0 - 1.5e-10, 27.0) },
            SketchEntity::Line { a: v(-13.0 + 1.5e-10, 4.0), b: v(-13.0 + 1.5e-10, 27.0) },
        ];
        let Trimmed { entities: out, .. } = trim(&es, 0, v(0.0, 14.0)).unwrap();
        let SketchEntity::Arc { a, b, .. } = out[0] else { panic!("{out:?}") };
        for end in [a, b] {
            assert!(end.distance(v(13.0, 27.0)).min(end.distance(v(-13.0, 27.0))) < 1e-8, "{end}");
        }
    }

    #[test]
    fn trim_a_circle_at_a_shallow_crossing_still_cuts_twice() {
        // Half-chord sqrt(2·13·1e-3) ≈ 0.16 mm: a real crossing.
        let es = vec![
            SketchEntity::Circle { center: v(0.0, 0.0), radius: 13.0 },
            SketchEntity::Line { a: v(13.0 - 1e-3, -5.0), b: v(13.0 - 1e-3, 5.0) },
        ];
        let Trimmed { removed, .. } = trim(&es, 0, v(13.0, 0.0)).unwrap();
        let SketchEntity::Arc { a, b, .. } = removed else { panic!("{removed:?}") };
        assert!((a.distance(b) - 2.0 * (2.0f64 * 13.0 * 1e-3 - 1e-6).sqrt()).abs() < 1e-6, "{a} {b}");
    }

    #[test]
    fn trim_an_ellipse_leaves_a_control_spline() {
        let es = vec![
            SketchEntity::Ellipse { center: v(0.0, -1.0), rx: 7.0, ry: 3.0, angle: 0.0 },
            SketchEntity::Line { a: v(-20.0, 0.0), b: v(20.0, 0.0) },
        ];
        let t = trim(&es, 0, v(0.0, -4.0)).unwrap();
        assert_eq!(t.entities.len(), 2);
        let SketchEntity::ControlSpline { poles } = &t.entities[0] else { panic!("{:?}", t.entities[0]) };
        let (a, b) = (poles[0], poles[poles.len() - 1]);
        assert!(a.y.abs() < 1e-9 && b.y.abs() < 1e-9 && (a.x.abs() - 7.0 * (8.0f64 / 9.0).sqrt()).abs() < 1e-9, "{a} {b}");
        // It follows the ellipse's top.
        for p in crate::sketch::bspline_points(poles, 12) {
            let off = (p.x / 7.0).powi(2) + ((p.y + 1.0) / 3.0).powi(2) - 1.0;
            assert!(off.abs() < 1e-4 && p.y > -1e-9, "{p} {off}");
        }
        // The line between the crossings, cut by the ellipse itself and not by a drawn-out polyline of it.
        let t = trim(&es, 1, v(0.0, 0.0)).unwrap();
        let SketchEntity::Line { b, .. } = t.entities[1] else { panic!() };
        assert!((b.x + 7.0 * (8.0f64 / 9.0).sqrt()).abs() < 1e-9, "{b}");
        // Crossed once or not at all it goes whole.
        assert_eq!(trim(&es[..1], 0, v(0.0, -4.0)).unwrap().entities.len(), 0);
    }

    #[test]
    fn trim_splines_between_crossings() {
        let points = vec![v(0.0, 0.0), v(10.0, 8.0), v(20.0, -8.0), v(30.0, 0.0)];
        for spline in [SketchEntity::Spline { points: points.clone() }, SketchEntity::ControlSpline { poles: points.clone() }] {
            let es = vec![
                spline,
                SketchEntity::Line { a: v(5.0, -20.0), b: v(5.0, 20.0) },
                SketchEntity::Circle { center: v(25.0, 0.0), radius: 4.0 },
            ];
            // The middle: two pieces are left, ending where the line and the circle cross it.
            let t = trim(&es, 0, v(15.0, 0.0)).unwrap();
            assert_eq!(t.entities.len(), 4);
            let ends = |e: &SketchEntity| {
                let SketchEntity::ControlSpline { poles } = e else { panic!("{e:?}") };
                (poles[0], poles[poles.len() - 1])
            };
            let (a, b) = ends(&t.entities[0]);
            assert!(a.distance(v(0.0, 0.0)) < 1e-9 && (b.x - 5.0).abs() < 1e-9, "{a} {b}");
            let (a, b) = ends(&t.entities[1]);
            assert!((a.distance(v(25.0, 0.0)) - 4.0).abs() < 1e-9 && b.distance(v(30.0, 0.0)) < 1e-9, "{a} {b}");
            // The first bit up to the line.
            assert_eq!(trim(&es, 0, v(1.0, 1.0)).unwrap().entities.len(), 3);
        }
    }

    #[test]
    fn extend_lines_and_arcs_to_the_next_curve() {
        let es = vec![
            SketchEntity::Line { a: v(0.0, 0.0), b: v(5.0, 0.0) },
            SketchEntity::Circle { center: v(12.0, 0.0), radius: 2.0 },
            SketchEntity::Line { a: v(20.0, -5.0), b: v(20.0, 5.0) },
            SketchEntity::Arc { a: v(0.0, 20.0), mid: v(10.0, 30.0), b: v(20.0, 20.0) },
            SketchEntity::Line { a: v(12.0, 10.0), b: v(22.0, 20.0) },
        ];
        // To the near side of the circle, then across it, then to the line.
        let mut list = es.clone();
        for (to, on) in [(10.0, 1), (14.0, 1), (20.0, 2)] {
            let e = extend(&list, 0, v(4.0, 0.0)).unwrap();
            assert!(e.end == 1 && e.to.distance(v(to, 0.0)) < 1e-9, "{e:?}");
            assert!(lies_on(&list, 0, e.to).is_some_and(|el| el.entity() == on));
            list[0] = e.curve;
        }
        assert!(extend(&list, 0, v(4.0, 0.0)).is_err(), "nothing further on either side");
        // Near the start, where nothing lies: the other end goes.
        assert_eq!(extend(&es, 0, v(0.5, 0.0)).unwrap().end, 1);
        // The arc goes round its own circle (center (10, 20), radius 10) to the slanted line.
        let e = extend(&es, 3, v(19.0, 24.0)).unwrap();
        assert!(e.end == 1 && (e.to.distance(v(10.0, 20.0)) - 10.0).abs() < 1e-9 && (e.to.y - e.to.x + 2.0).abs() < 1e-9, "{e:?}");
        let SketchEntity::Arc { a, mid, b } = e.curve else { panic!() };
        assert!(a == v(0.0, 20.0) && b == e.to && (mid.distance(v(10.0, 20.0)) - 10.0).abs() < 1e-9 && mid.y > 20.0);
        assert!(extend(&es, 1, v(14.0, 0.0)).is_err(), "a circle has no end");
    }

    #[test]
    fn extend_stops_at_continuations_axes_and_lines_ahead() {
        // A vertical line ahead but short of the path: its continuation stops the extension.
        let es = vec![SketchEntity::Line { a: v(1.0, 5.0), b: v(4.0, 5.0) }, SketchEntity::Line { a: v(9.0, -3.0), b: v(9.0, 1.0) }];
        let e = extend(&es, 0, v(3.5, 5.0)).unwrap();
        assert!(e.end == 1 && e.to.distance(v(9.0, 5.0)) < 1e-9, "{e:?}");
        // Back the other way it meets the sketch's Y axis first.
        let e = extend(&es, 0, v(1.5, 5.0)).unwrap();
        assert!(e.end == 0 && e.to.distance(v(0.0, 5.0)) < 1e-9, "{e:?}");
        // A line on the same line further on: stops at its near end, the two stay apart.
        let es = vec![SketchEntity::Line { a: v(1.0, 5.0), b: v(4.0, 5.0) }, SketchEntity::Line { a: v(7.0, 5.0), b: v(12.0, 5.0) }];
        let e = extend(&es, 0, v(3.5, 5.0)).unwrap();
        assert!(e.to.distance(v(7.0, 5.0)) < 1e-9, "{e:?}");
        // An arc's whole circle counts (center (20, 5), radius 3: its near side at x = 17).
        let es = vec![
            SketchEntity::Line { a: v(1.0, 5.0), b: v(4.0, 5.0) },
            SketchEntity::Arc { a: v(20.0, 8.0), mid: v(23.0, 5.0), b: v(20.0, 2.0) },
        ];
        let e = extend(&es, 0, v(3.5, 5.0)).unwrap();
        assert!(e.to.distance(v(17.0, 5.0)) < 1e-6, "{e:?}");
    }

    #[test]
    fn trim_one_side_of_a_rectangle() {
        let es =
            vec![SketchEntity::Rectangle { min: v(0.0, 0.0), max: v(10.0, 4.0) }, SketchEntity::Line { a: v(5.0, -1.0), b: v(5.0, 5.0) }];
        let out = trim(&es, 0, v(2.0, 0.0)).unwrap().entities;
        // Four sides, one of them shortened, plus the cutting line.
        assert_eq!(out.len(), 5);
        assert_eq!(out[0], SketchEntity::Line { a: v(5.0, 0.0), b: v(10.0, 0.0) });
    }

    #[test]
    fn trim_an_arc_between_crossings() {
        let es = vec![
            SketchEntity::Arc { a: v(5.0, 0.0), mid: v(0.0, 5.0), b: v(-5.0, 0.0) },
            SketchEntity::Line { a: v(0.0, 0.0), b: v(0.0, 10.0) },
        ];
        let out = trim(&es, 0, v(3.0, 4.0)).unwrap().entities;
        assert_eq!(out.len(), 2);
        let SketchEntity::Arc { a, b, .. } = out[0] else { panic!() };
        assert!(a.distance(v(0.0, 5.0)) < 1e-9 && b.distance(v(-5.0, 0.0)) < 1e-9, "{a} {b}");
    }

    #[test]
    fn transforms() {
        let quarter = DAffine2::from_angle(std::f64::consts::FRAC_PI_2);
        let r = transform(&SketchEntity::Rectangle { min: v(0.0, 0.0), max: v(2.0, 1.0) }, quarter);
        let SketchEntity::Rectangle { min, max } = r[0] else { panic!("{r:?}") };
        assert!(min.distance(v(-1.0, 0.0)) < 1e-9 && max.distance(v(0.0, 2.0)) < 1e-9);
        assert_eq!(transform(&SketchEntity::Rectangle { min: v(0.0, 0.0), max: v(2.0, 1.0) }, DAffine2::from_angle(0.3)).len(), 4);
        // Mirror in the y axis: a polygon's first corner flips with it.
        let flip = DAffine2::from_scale(v(-1.0, 1.0));
        let SketchEntity::Polygon { center, angle, .. } =
            transform(&SketchEntity::Polygon { center: v(3.0, 0.0), radius: 1.0, sides: 5, angle: 0.2, inner: false }, flip)[0]
        else {
            panic!()
        };
        assert!(center.distance(v(-3.0, 0.0)) < 1e-9 && (angle - (std::f64::consts::PI - 0.2)).abs() < 1e-9);
    }

    #[test]
    fn offsets() {
        let l = offset(&SketchEntity::Line { a: v(0.0, 0.0), b: v(10.0, 0.0) }, 2.0).unwrap();
        assert_eq!(l, SketchEntity::Line { a: v(0.0, 2.0), b: v(10.0, 2.0) });
        let r = offset(&SketchEntity::Rectangle { min: v(0.0, 0.0), max: v(4.0, 4.0) }, -1.0).unwrap();
        assert_eq!(r, SketchEntity::Rectangle { min: v(1.0, 1.0), max: v(3.0, 3.0) });
        assert!(offset(&SketchEntity::Circle { center: v(0.0, 0.0), radius: 1.0 }, -2.0).is_none());
        let SketchEntity::Polygon { radius, .. } =
            offset(&SketchEntity::Polygon { center: v(0.0, 0.0), radius: 2.0, sides: 4, angle: 0.0, inner: false }, 1.0).unwrap()
        else {
            panic!()
        };
        assert!((radius - (2.0 + std::f64::consts::SQRT_2)).abs() < 1e-9);
        let SketchEntity::Arc { mid, .. } = offset(&SketchEntity::Arc { a: v(5.0, 0.0), mid: v(0.0, 5.0), b: v(-5.0, 0.0) }, 1.0).unwrap()
        else {
            panic!()
        };
        assert!(mid.distance(v(0.0, 6.0)) < 1e-9);
    }
}

/// Corners where exactly two lines meet end to end (the points a sketch fillet can round), among `only` when
/// given (indices of the lines to consider).
pub fn line_corners(entities: &[SketchEntity], only: Option<&[usize]>) -> Vec<DVec2> {
    const TOL: f64 = 1e-7;
    let use_line = |i: usize| only.is_none_or(|o| o.contains(&i));
    let mut ends: Vec<DVec2> = Vec::new();
    for (i, e) in entities.iter().enumerate() {
        if let SketchEntity::Line { a, b } = e
            && use_line(i)
        {
            ends.push(*a);
            ends.push(*b);
        }
    }
    let mut out: Vec<DVec2> = Vec::new();
    for p in &ends {
        let n = ends.iter().filter(|q| q.distance(*p) < TOL).count();
        if n == 2 && !out.iter().any(|q| q.distance(*p) < TOL) {
            out.push(*p);
        }
    }
    out
}

/// Rounds each corner (where exactly two lines meet) with a tangent arc of radius `r`: both lines are cut back to
/// where the arc touches them and the arc is added. Corners too tight for `r`, or straight, are left alone.
pub fn fillet_corners(entities: &[SketchEntity], corners: &[DVec2], r: f64) -> Result<Vec<SketchEntity>, &'static str> {
    const TOL: f64 = 1e-7;
    if !(r.is_finite() && r > 1e-9) {
        return Err("the fillet radius must be positive");
    }
    let mut list = entities.to_vec();
    let mut done = 0;
    for &p in corners {
        // The two lines ending at the corner, and their far ends.
        let at: Vec<(usize, DVec2)> = list
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match *e {
                SketchEntity::Line { a, b } if a.distance(p) < TOL => Some((i, b)),
                SketchEntity::Line { a, b } if b.distance(p) < TOL => Some((i, a)),
                _ => None,
            })
            .collect();
        let [(i, fa), (j, fb)] = at[..] else { continue };
        let (Some(u), Some(v)) = ((fa - p).try_normalize(), (fb - p).try_normalize()) else { continue };
        let theta = u.dot(v).clamp(-1.0, 1.0).acos();
        if theta < 1e-3 || (std::f64::consts::PI - theta) < 1e-3 {
            continue;
        }
        let t = r / (theta / 2.0).tan();
        if t >= p.distance(fa) - TOL || t >= p.distance(fb) - TOL {
            continue;
        }
        let (pa, pb) = (p + u * t, p + v * t);
        let Some(bis) = (u + v).try_normalize() else { continue };
        let c = p + bis * (r / (theta / 2.0).sin());
        let mid = c - bis * r;
        // Each line keeps its direction (constraints on its first or second point stay on the same end).
        list[i] = moved_end(&list[i], p, pa);
        list[j] = moved_end(&list[j], p, pb);
        list.push(SketchEntity::Arc { a: pa, mid, b: pb });
        done += 1;
    }
    if done == 0 {
        return Err("no corner could be rounded with that radius");
    }
    Ok(list)
}

/// Each corner where two lines meet cut by a straight line `d1` back along one side and `d2` along the other
/// (#127). The lines keep their numbers; the cuts are added at the end, each running from its first line's new end
/// to its second's.
pub fn chamfer_corners(entities: &[SketchEntity], corners: &[DVec2], d1: f64, d2: f64) -> Result<Vec<SketchEntity>, &'static str> {
    const TOL: f64 = 1e-7;
    if !(d1.is_finite() && d1 > 1e-9 && d2.is_finite() && d2 > 1e-9) {
        return Err("the chamfer distance must be positive");
    }
    let mut list = entities.to_vec();
    let mut done = 0;
    for &p in corners {
        let at: Vec<(usize, DVec2)> = list
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match *e {
                SketchEntity::Line { a, b } if a.distance(p) < TOL => Some((i, b)),
                SketchEntity::Line { a, b } if b.distance(p) < TOL => Some((i, a)),
                _ => None,
            })
            .collect();
        let [(i, fa), (j, fb)] = at[..] else { continue };
        let (Some(u), Some(v)) = ((fa - p).try_normalize(), (fb - p).try_normalize()) else { continue };
        if u.perp_dot(v).abs() < 1e-6 {
            continue;
        }
        if d1 >= p.distance(fa) - TOL || d2 >= p.distance(fb) - TOL {
            continue;
        }
        let (pa, pb) = (p + u * d1, p + v * d2);
        list[i] = moved_end(&list[i], p, pa);
        list[j] = moved_end(&list[j], p, pb);
        list.push(SketchEntity::Line { a: pa, b: pb });
        done += 1;
    }
    if done == 0 {
        return Err("no corner could be cut with that distance");
    }
    Ok(list)
}

/// A line with its end at `from` moved to `to` (the other end and the order of the ends kept).
fn moved_end(line: &SketchEntity, from: DVec2, to: DVec2) -> SketchEntity {
    match *line {
        SketchEntity::Line { a, b } if a.distance(from) <= b.distance(from) => SketchEntity::Line { a: to, b },
        SketchEntity::Line { a, .. } => SketchEntity::Line { a, b: to },
        ref other => other.clone(),
    }
}

/// The lines a fillet arc rounds: for each of its ends, the line ending there that the arc is tangent to, with
/// that line's far end. `None` when the arc isn't such a fillet.
pub fn fillet_lines(entities: &[SketchEntity], arc: usize) -> Option<[(usize, DVec2); 2]> {
    let SketchEntity::Arc { a, b, .. } = *entities.get(arc)? else { return None };
    let (c, r) = crate::constraints::curve(&entities[arc])?;
    let tol = 1e-6 * (1.0 + r + c.length());
    let line_at = |p: DVec2| {
        let found: Vec<(usize, DVec2)> = entities
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match *e {
                SketchEntity::Line { a: la, b: lb } if la.distance(p) < tol => Some((i, lb)),
                SketchEntity::Line { a: la, b: lb } if lb.distance(p) < tol => Some((i, la)),
                _ => None,
            })
            // Tangent there: the radius to the end is square to the line.
            .filter(|&(_, far)| (far - p).try_normalize().is_some_and(|d| d.dot((p - c) / r).abs() < 1e-6))
            .collect();
        match found[..] {
            [one] => Some(one),
            _ => None,
        }
    };
    let (la, lb) = (line_at(a)?, line_at(b)?);
    (la.0 != lb.0).then_some([la, lb])
}

/// A fillet arc made again with radius `r` in the same corner: the corner where its two lines would meet stays,
/// the lines get longer or shorter to the new touching points, and the arc stays tangent to both (#125, as
/// observed: the sides stay straight and the outline keeps its size). Returns the entities to replace, or `None`
/// when the arc isn't a fillet between two lines or `r` doesn't fit them.
pub fn refillet(entities: &[SketchEntity], arc: usize, r: f64) -> Option<Vec<(usize, SketchEntity)>> {
    if !(r.is_finite() && r > 1e-9) {
        return None;
    }
    let [(i, fa), (j, fb)] = fillet_lines(entities, arc)?;
    let SketchEntity::Arc { a: pa, b: pb, .. } = entities[arc] else { return None };
    // Where the two lines meet: fa + s (pa - fa) = fb + t (pb - fb).
    let (da, db) = (pa - fa, pb - fb);
    let den = da.perp_dot(db);
    if den.abs() < 1e-12 * da.length() * db.length() {
        return None;
    }
    let p = fa + da * ((fb - fa).perp_dot(db) / den);
    let (u, v) = ((fa - p).try_normalize()?, (fb - p).try_normalize()?);
    let theta = u.dot(v).clamp(-1.0, 1.0).acos();
    if theta < 1e-3 || (std::f64::consts::PI - theta) < 1e-3 {
        return None;
    }
    let t = r / (theta / 2.0).tan();
    if t >= p.distance(fa) - 1e-9 || t >= p.distance(fb) - 1e-9 {
        return None;
    }
    let (na, nb) = (p + u * t, p + v * t);
    let bis = (u + v).try_normalize()?;
    let mid = p + bis * (r / (theta / 2.0).sin()) - bis * r;
    Some(vec![(i, moved_end(&entities[i], pa, na)), (j, moved_end(&entities[j], pb, nb)), (arc, SketchEntity::Arc { a: na, mid, b: nb })])
}

#[cfg(test)]
mod fillet_tests {
    use super::*;

    #[test]
    fn a_square_corner_gets_a_tangent_arc() {
        let l = vec![
            SketchEntity::Line { a: DVec2::ZERO, b: DVec2::new(10.0, 0.0) },
            SketchEntity::Line { a: DVec2::ZERO, b: DVec2::new(0.0, 10.0) },
        ];
        assert_eq!(line_corners(&l, None), vec![DVec2::ZERO]);
        let out = fillet_corners(&l, &[DVec2::ZERO], 2.0).unwrap();
        assert_eq!(out.len(), 3);
        let SketchEntity::Arc { a, mid, b } = out[2] else { panic!("no arc") };
        assert!(a.distance(DVec2::new(2.0, 0.0)) < 1e-9 && b.distance(DVec2::new(0.0, 2.0)) < 1e-9);
        assert!(mid.distance(DVec2::splat(2.0) - DVec2::splat(2.0_f64.sqrt())) < 1e-9);
        assert!(fillet_corners(&l, &[DVec2::ZERO], 20.0).is_err());
    }

    /// #125: a fillet's radius changed later keeps the corner it rounds: the sides stay on their lines.
    #[test]
    fn a_fillet_takes_a_new_radius_in_the_same_corner() {
        let l = vec![
            SketchEntity::Line { a: DVec2::new(10.0, 0.0), b: DVec2::ZERO },
            SketchEntity::Line { a: DVec2::ZERO, b: DVec2::new(0.0, 10.0) },
        ];
        let out = fillet_corners(&l, &[DVec2::ZERO], 2.0).unwrap();
        let line = |e: &SketchEntity, a: (f64, f64), b: (f64, f64)| matches!(*e, SketchEntity::Line { a: p, b: q } if p.distance(DVec2::from(a)) < 1e-9 && q.distance(DVec2::from(b)) < 1e-9);
        assert!(line(&out[0], (10.0, 0.0), (2.0, 0.0)), "keeps its direction: {:?}", out[0]);
        let mut ents = out.clone();
        for (k, e) in refillet(&out, 2, 5.0).unwrap() {
            ents[k] = e;
        }
        assert!(line(&ents[0], (10.0, 0.0), (5.0, 0.0)), "{:?}", ents[0]);
        assert!(line(&ents[1], (0.0, 5.0), (0.0, 10.0)), "{:?}", ents[1]);
        let (c, r) = crate::constraints::curve(&ents[2]).unwrap();
        assert!(c.distance(DVec2::splat(5.0)) < 1e-9 && (r - 5.0).abs() < 1e-9, "{c} {r}");
        assert!(refillet(&out, 2, 20.0).is_none(), "too big for the sides");
        assert!(refillet(&out, 0, 1.0).is_none(), "not an arc");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod crossing_tests {
    use super::*;

    #[test]
    fn edge_crossings_clip_to_the_finite_edge() {
        let circle = SketchEntity::Circle { center: DVec2::ZERO, radius: 5.0 };
        let edge = |x| SketchEntity::Line { a: DVec2::new(x, 3.0), b: DVec2::new(8.0, 3.0) };
        let curves = &[circle];
        let hits = edge_crossings(curves, &edge(-8.0));
        assert_eq!(hits.len(), 2);
        for x in [-4.0, 4.0] {
            assert!(hits.iter().any(|p| p.distance(DVec2::new(x, 3.0)) < 1e-9));
        }
        assert_eq!(edge_crossings(curves, &edge(0.0)).len(), 1);
        assert!(edge_crossings(curves, &edge(5.0)).is_empty());
    }

    #[test]
    fn crossings_skip_shared_ends() {
        let l = |a: (f64, f64), b: (f64, f64)| SketchEntity::Line { a: DVec2::new(a.0, a.1), b: DVec2::new(b.0, b.1) };
        // An X and a line meeting the X's end: only the middle of the X counts.
        let es = vec![l((-1.0, -1.0), (1.0, 1.0)), l((-1.0, 1.0), (1.0, -1.0)), l((1.0, 1.0), (3.0, 1.0))];
        let x = crossings(&es, 10);
        assert_eq!(x.len(), 1);
        assert!(x[0].length() < 1e-9);
        // A circle through a line: two points.
        let es = vec![l((-5.0, 0.0), (5.0, 0.0)), SketchEntity::Circle { center: DVec2::ZERO, radius: 2.0 }];
        assert_eq!(crossings(&es, 10).len(), 2);
    }
}
