use std::sync::Arc;

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
use shapecraft_kernel::{Mesh, PlanarCurve, PlaneFrame, Shape};

use crate::ItemId;
use crate::sketch_ops::JOIN_TOL;

/// A sketch plane: origin plus an orthonormal frame. Sketch coordinates are (u, v) along `x` and `y`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SketchPlane {
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
}

/// How sketches on flat faces are lined up (see [`SketchPlane::on_face`]). A project keeps the way it was made with, so
/// its History replays the curves where they were drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceAxes {
    /// Before file version 2: x along −Y on a top face.
    First,
    /// Up to 0.14.13: x along +X on faces facing down too.
    Right,
    /// Like the standard view that looks at the face.
    #[default]
    Views,
}

impl SketchPlane {
    pub const XY: SketchPlane = SketchPlane { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y };
    pub const XZ: SketchPlane = SketchPlane { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Z };
    pub const YZ: SketchPlane = SketchPlane { origin: DVec3::ZERO, x: DVec3::Y, y: DVec3::Z };

    /// A plane through `origin` with the given normal, with a stable in-plane x axis.
    pub fn from_normal(origin: DVec3, normal: DVec3) -> Option<Self> {
        let n = normal.try_normalize()?;
        let helper = if n.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
        let x = helper.cross(n).try_normalize()?;
        let y = n.cross(x);
        Some(Self { origin, x, y })
    }

    /// The plane of a sketch on a flat face, lined up with the standard view that looks at it: a face facing up or
    /// down reads like the Top or Bottom view, y along +Y; any other face stands upright, y as near +Z as it gets.
    pub fn on_face(origin: DVec3, normal: DVec3, axes: FaceAxes) -> Option<Self> {
        let n = normal.try_normalize()?;
        if axes == FaceAxes::First || n.z.abs() < 0.9 {
            return Self::from_normal(origin, n);
        }
        let right = if n.z < 0.0 && axes == FaceAxes::Views { -DVec3::X } else { DVec3::X };
        let x = (right - n * n.dot(right)).try_normalize()?;
        Some(Self { origin, x, y: n.cross(x) })
    }

    pub fn normal(&self) -> DVec3 {
        self.x.cross(self.y)
    }

    pub fn to_world(&self, p: DVec2) -> DVec3 {
        self.origin + self.x * p.x + self.y * p.y
    }

    pub fn to_local(&self, p: DVec3) -> DVec2 {
        let d = p - self.origin;
        DVec2::new(d.dot(self.x), d.dot(self.y))
    }

    /// Whether an edge's polyline lies on the plane, within the precision of its mesh coordinates.
    pub fn contains_mesh_edge(&self, line: &[[f32; 3]]) -> bool {
        let n = self.normal();
        line.iter().all(|p| {
            let q = DVec3::new(p[0].into(), p[1].into(), p[2].into());
            (q - self.origin).dot(n).abs() < 1e-3 + 1e-6 * q.length()
        })
    }

    /// Where a ray meets the plane, if it isn't parallel to it.
    pub fn intersect_ray(&self, origin: DVec3, dir: DVec3) -> Option<DVec3> {
        let n = self.normal();
        let denom = dir.dot(n);
        if denom.abs() < 1e-12 {
            return None;
        }
        let t = (self.origin - origin).dot(n) / denom;
        (t > 0.0).then(|| origin + dir * t)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SketchEntity {
    Line {
        a: DVec2,
        b: DVec2,
    },
    Rectangle {
        min: DVec2,
        max: DVec2,
    },
    Circle {
        center: DVec2,
        radius: f64,
    },
    /// A regular polygon: `sides` corners on a circle of `radius`, the first at `angle` (radians). `inner`: it's measured
    /// to the middles of its sides ([`SketchEntity::polygon_measure`]), as the person chose.
    Polygon {
        center: DVec2,
        radius: f64,
        sides: u32,
        angle: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        inner: bool,
    },
    /// A circular arc from `a` through `mid` to `b`.
    Arc {
        a: DVec2,
        mid: DVec2,
        b: DVec2,
    },
    /// Radii along its own axes, turned by `angle` (radians).
    Ellipse {
        center: DVec2,
        rx: f64,
        ry: f64,
        angle: f64,
    },
    /// A smooth curve through the points.
    Spline {
        points: Vec<DVec2>,
    },
    /// A smooth curve pulled toward its control points (a clamped B-spline); it starts and ends on the first and last.
    ControlSpline {
        poles: Vec<DVec2>,
    },
    /// Letters starting at `origin` on the baseline, `size` mm per em, turned by `angle` (radians).
    Text {
        origin: DVec2,
        text: String,
        size: f64,
        angle: f64,
        /// The font family; none = the plain sans-serif.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font: Option<String>,
    },
}

/// Points along the smooth curve through the points (the kernel and Shapr3D make the same curve), `per_segment`
/// between each pair.
pub fn spline_points(pts: &[DVec2], per_segment: usize) -> Vec<DVec2> {
    let flat: Vec<DVec3> = pts.iter().map(|p| p.extend(0.0)).collect();
    match shapecraft_kernel::spline::fit(&flat) {
        Some(f) => f.sample(per_segment).into_iter().map(|p| p.truncate()).collect(),
        None => pts.to_vec(),
    }
}

/// Points along a clamped uniform B-spline of degree min(3, n-1) over the control points (the kernel builds
/// the same curve).
pub fn bspline_points(poles: &[DVec2], per_span: usize) -> Vec<DVec2> {
    let n = poles.len();
    if n < 3 {
        return poles.to_vec();
    }
    let steps = (n - (n - 1).min(3)) * per_span.max(1);
    (0..=steps).map(|k| bspline_at(poles, k as f64 / steps as f64)).collect()
}

/// The point at `u` (0 to 1) of the same curve.
pub fn bspline_at(poles: &[DVec2], u: f64) -> DVec2 {
    let n = poles.len();
    match poles {
        [] => return DVec2::ZERO,
        [p] => return *p,
        [a, b] => return a.lerp(*b, u),
        _ => {}
    }
    let deg = (n - 1).min(3);
    let spans = n - deg;
    let t = u.clamp(0.0, 1.0) * spans as f64;
    // Knots 0…spans with the ends repeated deg+1 times.
    let knot = |i: usize| (i as f64 - deg as f64).clamp(0.0, spans as f64);
    let s = (t.floor() as usize).min(spans - 1);
    // de Boor on the poles s..=s+deg.
    let mut d: Vec<DVec2> = (0..=deg).map(|j| poles[s + j]).collect();
    for r in 1..=deg {
        for j in (r..=deg).rev() {
            let i = s + j;
            let (k0, k1) = (knot(i), knot(i + deg + 1 - r));
            let a = if k1 - k0 > 1e-12 { (t - k0) / (k1 - k0) } else { 0.0 };
            d[j] = d[j - 1] * (1.0 - a) + d[j] * a;
        }
    }
    d[deg]
}

/// The circle through three points: center and radius, or `None` if they are (nearly) collinear.
pub fn circle_through(a: DVec2, b: DVec2, c: DVec2) -> Option<(DVec2, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let (a2, b2, c2) = (a.length_squared(), b.length_squared(), c.length_squared());
    let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
    let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
    let center = DVec2::new(ux, uy);
    Some((center, center.distance(a)))
}

/// Points along the arc a → mid → b.
pub fn arc_points(a: DVec2, mid: DVec2, b: DVec2, segments: usize) -> Vec<DVec2> {
    let Some((c, r)) = circle_through(a, mid, b) else { return vec![a, b] };
    let ang = |p: DVec2| (p - c).to_angle();
    let (t0, tm, t1) = (ang(a), ang(mid), ang(b));
    let tau = std::f64::consts::TAU;
    let norm = |t: f64| t.rem_euclid(tau);
    // Go counter-clockwise if mid lies on the CCW sweep from a to b, else clockwise.
    let ccw_span = norm(t1 - t0);
    let ccw = norm(tm - t0) < ccw_span;
    let span = if ccw { ccw_span } else { -(tau - ccw_span) };
    (0..=segments).map(|i| c + DVec2::from_angle(t0 + span * i as f64 / segments as f64) * r).collect()
}

/// A rectangle made of four lines: its corner with the lowest coordinates along `u` and `v`, the directions of its
/// sides (`u` the one nearest the sketch's x axis) and its size along them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectFrame {
    pub origin: DVec2,
    pub u: DVec2,
    pub v: DVec2,
    pub width: f64,
    pub height: f64,
}

impl RectFrame {
    /// Corners in order: origin, along u, opposite, along v.
    pub fn corners(&self) -> [DVec2; 4] {
        let (o, u, v) = (self.origin, self.u * self.width, self.v * self.height);
        [o, o + u, o + u + v, o + v]
    }
}

/// The four lines of the rectangle line `i` is a side of (as the reference draws rectangles: four lines meeting at
/// right angles), in order around it.
pub fn rectangle_loop(entities: &[SketchEntity], i: u32) -> Option<[u32; 4]> {
    const TOL: f64 = 1e-7;
    let line = |k: usize| match entities.get(k) {
        Some(SketchEntity::Line { a, b }) => Some((*a, *b)),
        _ => None,
    };
    let (a0, b0) = line(i as usize)?;
    let near = |p: DVec2, q: DVec2| p.distance(q) < TOL * (1.0 + q.length());
    // Depth first: a corner shared with another shape offers more than one way on.
    let mut stack = vec![([i, 0, 0, 0], 1, b0, b0 - a0)];
    while let Some((out, step, end, dir)) = stack.pop() {
        if step == 4 {
            if near(end, a0) {
                return Some(out);
            }
            continue;
        }
        // Lowest numbers tried first, as before.
        for k in (0..entities.len()).rev() {
            if out[..step].contains(&(k as u32)) {
                continue;
            }
            let Some((a, b)) = line(k) else { continue };
            let far = if near(a, end) {
                b
            } else if near(b, end) {
                a
            } else {
                continue;
            };
            let d = far - end;
            if d.length() > TOL && dir.normalize_or_zero().dot(d.normalize_or_zero()).abs() < 1e-6 {
                let mut o = out;
                o[step] = k as u32;
                stack.push((o, step + 1, far, d));
            }
        }
    }
    None
}

/// The middle of every rectangle made of four lines (see [`rectangle_loop`]), once each, for snapping and its dot.
/// Small sketches only: every line is tried against every other.
pub fn rectangle_centers(entities: &[SketchEntity]) -> Vec<DVec2> {
    if entities.len() > 400 {
        return Vec::new();
    }
    (0..entities.len() as u32)
        .filter_map(|i| {
            let lp = rectangle_loop(entities, i)?;
            // Each rectangle once: from its first line.
            (lp.iter().min() == Some(&i)).then_some(())?;
            let [p0, _, p2, _] = rectangle_frame(entities, lp)?.corners();
            Some((p0 + p2) / 2.0)
        })
        .collect()
}

/// The frame of the rectangle `lines` make (see [`rectangle_loop`]).
pub fn rectangle_frame(entities: &[SketchEntity], lines: [u32; 4]) -> Option<RectFrame> {
    let mut pts = Vec::with_capacity(8);
    for k in lines {
        match entities.get(k as usize) {
            Some(SketchEntity::Line { a, b }) => pts.extend([*a, *b]),
            _ => return None,
        }
    }
    let d = (pts[1] - pts[0]).normalize_or_zero();
    if d == DVec2::ZERO {
        return None;
    }
    // u: whichever side direction is closest to +x.
    let cands = [d, -d, d.perp(), -d.perp()];
    let u = cands.into_iter().max_by(|a, b| a.x.total_cmp(&b.x))?;
    let v = u.perp();
    let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    for p in &pts {
        let q = DVec2::new(p.dot(u), p.dot(v));
        lo = lo.min(q);
        hi = hi.max(q);
    }
    let size = hi - lo;
    Some(RectFrame { origin: u * lo.x + v * lo.y, u, v, width: size.x, height: size.y })
}

impl SketchEntity {
    /// Where it ends (none for closed ones).
    pub fn ends(&self) -> Vec<DVec2> {
        use SketchEntity::*;
        match self {
            Line { a, b } | Arc { a, b, .. } => vec![*a, *b],
            Spline { points } => points.first().into_iter().chain(points.last()).copied().collect(),
            ControlSpline { poles } => poles.first().into_iter().chain(poles.last()).copied().collect(),
            _ => Vec::new(),
        }
    }

    /// The four lines of a rectangle, in order around it, from any two opposite corners (as the reference draws it).
    pub fn rectangle_lines(a: DVec2, b: DVec2) -> [SketchEntity; 4] {
        let (lo, hi) = (a.min(b), a.max(b));
        let c = [lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)];
        [0, 1, 2, 3].map(|i| SketchEntity::Line { a: c[i], b: c[(i + 1) % 4] })
    }

    /// A polygon's radius to its corners times this is the one its dimension shows: that radius, or the one to the middles
    /// of its sides.
    pub fn polygon_measure(sides: u32, inner: bool) -> f64 {
        if inner { (std::f64::consts::PI / f64::from(sides.max(3))).cos() } else { 1.0 }
    }

    /// The most sides a polygon takes.
    pub const MAX_SIDES: u32 = 5000;

    /// Corners of a regular polygon, in order.
    pub fn polygon_points(center: DVec2, radius: f64, sides: u32, angle: f64) -> Vec<DVec2> {
        let n = sides.clamp(3, Self::MAX_SIDES);
        (0..n)
            .map(|i| {
                let a = angle + i as f64 / n as f64 * std::f64::consts::TAU;
                center + DVec2::new(a.cos(), a.sin()) * radius
            })
            .collect()
    }

    /// A rectangle from any two opposite corners.
    pub fn rectangle(a: DVec2, b: DVec2) -> Self {
        SketchEntity::Rectangle { min: a.min(b), max: a.max(b) }
    }

    pub fn is_closed(&self) -> bool {
        !matches!(self, SketchEntity::Line { .. })
    }

    /// Every closed or open polyline the element is drawn with (text has one per glyph contour).
    pub fn outlines(&self) -> Vec<Vec<DVec2>> {
        match self {
            SketchEntity::Text { origin, text, size, angle, font } => {
                crate::text::outlines_in(font.as_deref(), text, *origin, *size, *angle)
            }
            _ => vec![self.outline()],
        }
    }

    /// Outline as a polyline in sketch coordinates (closed shapes repeat the first point). Text gives its
    /// bounding box.
    pub fn outline(&self) -> Vec<DVec2> {
        match *self {
            SketchEntity::Text { .. } => {
                let pts: Vec<DVec2> = self.outlines().into_iter().flatten().collect();
                let (min, max) =
                    pts.iter().fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
                if pts.is_empty() {
                    return Vec::new();
                }
                vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y), min]
            }
            SketchEntity::Line { a, b } => vec![a, b],
            SketchEntity::Rectangle { min, max } => {
                vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y), min]
            }
            SketchEntity::Polygon { center, radius, sides, angle, .. } => {
                let mut p = Self::polygon_points(center, radius, sides, angle);
                if let Some(first) = p.first().copied() {
                    p.push(first);
                }
                p
            }
            SketchEntity::Arc { a, mid, b } => arc_points(a, mid, b, 48),
            SketchEntity::Ellipse { center, rx, ry, angle } => {
                let (c, sn) = (angle.cos(), angle.sin());
                (0..=96)
                    .map(|i| {
                        let t = i as f64 / 96.0 * std::f64::consts::TAU;
                        let (x, y) = (rx * t.cos(), ry * t.sin());
                        center + DVec2::new(x * c - y * sn, x * sn + y * c)
                    })
                    .collect()
            }
            SketchEntity::Spline { ref points } => spline_points(points, 16),
            SketchEntity::ControlSpline { ref poles } => bspline_points(poles, 16),
            SketchEntity::Circle { center, radius } => {
                let n = 96;
                (0..=n)
                    .map(|i| {
                        let t = i as f64 / n as f64 * std::f64::consts::TAU;
                        center + DVec2::new(t.cos(), t.sin()) * radius
                    })
                    .collect()
            }
        }
    }
}

/// A closed cell of a sketch (holes included), found by the kernel from all the sketch's curves, the way
/// overlapping shapes split into separate pickable areas.
#[derive(Clone, Debug)]
pub struct Region {
    pub index: u32,
    pub face: Shape,
    pub mesh: Arc<Mesh>,
    pub area: f64,
    /// Center of the region in sketch coordinates.
    pub centroid: DVec2,
    /// The region as triangles in sketch coordinates (for picking and fills).
    pub triangles: Vec<[DVec2; 3]>,
}

impl Region {
    pub fn contains(&self, p: DVec2) -> bool {
        self.triangles.iter().any(|t| {
            let d = |a: DVec2, b: DVec2| (b - a).perp_dot(p - a);
            let (d0, d1, d2) = (d(t[0], t[1]), d(t[1], t[2]), d(t[2], t[0]));
            let neg = d0 < -1e-12 || d1 < -1e-12 || d2 < -1e-12;
            let pos = d0 > 1e-12 || d1 > 1e-12 || d2 > 1e-12;
            !(neg && pos)
        })
    }

    /// The region's boundary as segments (triangle edges no other triangle shares), grouped into loops; the loop
    /// enclosing the most area first (the outside), then the holes.
    pub fn loops(&self) -> Vec<Vec<[DVec2; 2]>> {
        use std::collections::HashMap;
        let key = |p: DVec2| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64);
        type Key = (i64, i64);
        let mut count: HashMap<(Key, Key), u32> = HashMap::new();
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (ka, kb) = (key(a), key(b));
                *count.entry(if ka < kb { (ka, kb) } else { (kb, ka) }).or_default() += 1;
            }
        }
        let mut segs = Vec::new();
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (ka, kb) = (key(a), key(b));
                if count.get(&if ka < kb { (ka, kb) } else { (kb, ka) }) == Some(&1) {
                    segs.push([a, b]);
                }
            }
        }
        // Loops are the connected groups of segments (union-find over their end points).
        let mut parent: HashMap<(i64, i64), (i64, i64)> = HashMap::new();
        fn find(parent: &mut HashMap<(i64, i64), (i64, i64)>, k: (i64, i64)) -> (i64, i64) {
            let mut r = k;
            while let Some(&p) = parent.get(&r) {
                if p == r {
                    break;
                }
                r = p;
            }
            parent.insert(k, r);
            r
        }
        for [a, b] in &segs {
            let (ra, rb) = (find(&mut parent, key(*a)), find(&mut parent, key(*b)));
            parent.insert(ra, rb);
            parent.entry(rb).or_insert(rb);
        }
        let mut groups: HashMap<(i64, i64), Vec<[DVec2; 2]>> = HashMap::new();
        for seg in segs {
            let r = find(&mut parent, key(seg[0]));
            groups.entry(r).or_default().push(seg);
        }
        let mut loops: Vec<Vec<[DVec2; 2]>> = groups.into_values().collect();
        let area = |l: &Vec<[DVec2; 2]>| l.iter().map(|[a, b]| a.perp_dot(*b)).sum::<f64>().abs() / 2.0;
        loops.sort_by(|a, b| area(b).total_cmp(&area(a)));
        loops
    }
}

/// Inside a closed outline given as segments (an even-odd ray test; the segments needn't be in order).
fn inside_outline(segs: &[[DVec2; 2]], p: DVec2) -> bool {
    let mut inside = false;
    for [a, b] in segs {
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// How a sketch's regions nest: for each region (in order), how many holes it has and the region it sits in a
/// hole of (the innermost), if any. The inside of an "o" is the region inside the letter; the ring between two
/// rectangles is the one with a hole.
pub fn region_nesting(regions: &[Region]) -> Vec<(usize, Option<u32>)> {
    let loops: Vec<Vec<Vec<[DVec2; 2]>>> = regions.iter().map(Region::loops).collect();
    let outer_area = |i: usize| loops[i].first().map_or(0.0, |l| l.iter().map(|[a, b]| a.perp_dot(*b)).sum::<f64>().abs() / 2.0);
    regions
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let holes = loops[i].len().saturating_sub(1);
            let probe = r.triangles.iter().max_by(|a, b| tri_area(a).total_cmp(&tri_area(b))).map(|t| (t[0] + t[1] + t[2]) / 3.0);
            let inside = probe.and_then(|p| {
                (0..regions.len())
                    .filter(|&j| j != i && !loops[j].is_empty() && inside_outline(&loops[j][0], p) && !regions[j].contains(p))
                    .min_by(|&a, &b| outer_area(a).total_cmp(&outer_area(b)))
                    .map(|j| regions[j].index)
            });
            (holes, inside)
        })
        .collect()
}

/// Points along an outline: the middles of its pieces, or of sixteenths of them where they are few (straight sides).
fn outline_samples(o: &[DVec2]) -> Vec<DVec2> {
    let parts = if o.len() <= 9 { 16 } else { 1 };
    o.windows(2).flat_map(|w| (0..parts).map(move |k| w[0].lerp(w[1], (f64::from(k) + 0.5) / f64::from(parts)))).collect()
}

/// Whether any of the points lies on the boundary polylines.
fn runs_along(points: &[DVec2], boundary: &[Vec<DVec2>], tol: f64) -> bool {
    points.iter().any(|q| {
        boundary.iter().any(|line| {
            line.windows(2).any(|w| {
                let d = w[1] - w[0];
                let t = if d.length_squared() > 0.0 { ((*q - w[0]).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                (w[0] + d * t).distance(*q) < tol
            })
        })
    })
}

fn tri_area(t: &[DVec2; 3]) -> f64 {
    (t[1] - t[0]).perp_dot(t[2] - t[0]).abs()
}

/// A sketch pattern that stays linked: its copies are remade from the source curves whenever those change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SketchPattern {
    /// The curves patterned.
    pub source: Vec<u32>,
    /// Each copy's placement, as a 2D affine map in sketch coordinates (column-major 2×3).
    pub maps: Vec<[f64; 6]>,
    /// The curves each (map, source curve) pair made, maps outermost.
    pub copies: Vec<Vec<u32>>,
}

#[derive(Clone, Debug)]
pub struct Sketch {
    pub id: ItemId,
    pub name: String,
    pub plane: SketchPlane,
    pub entities: Vec<SketchEntity>,
    pub visible: bool,
    /// The body whose face this sketch sits on, so extrusions merge with it.
    pub on_body: Option<ItemId>,
    /// Constraints between its elements, kept by the solver.
    pub constraints: Vec<crate::Constraint>,
    /// Where each rectangle was started (a corner's point or its middle): a purple X marks it while
    /// the rectangle is dragged by its middle, as observed.
    pub starts: Vec<crate::Element>,
    /// Elements drawn as construction geometry: dashed, and no part of regions or profiles.
    pub construction: std::collections::BTreeSet<u32>,
    /// Linked patterns of its curves.
    pub patterns: Vec<SketchPattern>,
    /// The outline of the body face it was started on, as it was then (#107): its curves close regions with the
    /// sketch's own, as observed, but aren't drawn or picked. Regions only these make (the face itself) aren't kept.
    pub bounds: Vec<SketchEntity>,
    /// Derived from the entities by the engine (see [`Sketch::regions_key`]); not saved.
    pub regions: Arc<Vec<Region>>,
    pub regions_for: u64,
    /// Centers (sketch coordinates) and areas of the regions a feature has used (a ring and the circle in it share
    /// their center); the sketch hides once none is left. Not saved: a reopened project starts counting again.
    pub used: Vec<(DVec2, f64)>,
}

impl PartialEq for Sketch {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
            && self.name == o.name
            && self.plane == o.plane
            && self.entities == o.entities
            && self.visible == o.visible
            && self.on_body == o.on_body
            && self.constraints == o.constraints
            && self.starts == o.starts
            && self.construction == o.construction
            && self.patterns == o.patterns
            && self.bounds == o.bounds
    }
}

impl Sketch {
    /// The middle of the rectangle that line `entity` is a side of, if it was drawn from there.
    pub fn center_start(&self, entity: u32) -> Option<crate::Element> {
        let ours = |e: &&crate::Element| matches!(e, crate::Element::Center { lines } if lines.contains(&entity));
        self.starts.iter().find(ours).copied().filter(|_| rectangle_loop(&self.entities, entity).is_some())
    }

    pub fn new(id: ItemId, name: String, plane: SketchPlane, on_body: Option<ItemId>) -> Self {
        Self {
            id,
            name,
            plane,
            entities: Vec::new(),
            visible: true,
            on_body,
            constraints: Vec::new(),
            starts: Vec::new(),
            construction: Default::default(),
            patterns: Vec::new(),
            bounds: Vec::new(),
            regions: Arc::default(),
            regions_for: 0,
            used: Vec::new(),
        }
    }

    /// Drops the constraints naming a rectangle's middle whose lines no longer make a rectangle, and the start marks
    /// of rectangles broken apart.
    pub fn drop_broken(&mut self) {
        let es = &self.entities;
        let ok = |el: &crate::Element| match *el {
            crate::Element::Center { lines } => crate::constraints::center_holds(es, lines),
            _ => true,
        };
        self.constraints.retain(|c| c.elements().iter().all(ok));
        self.starts
            .retain(|el| ok(el) && (matches!(el, crate::Element::Center { .. }) || crate::rectangle_loop(es, el.entity()).is_some()));
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// Face boundaries can subdivide a complete profile. Pick the smallest cell under the
    /// pointer without changing the region numbers stored in feature history.
    pub fn region_at(&self, local: DVec2) -> Option<&Region> {
        self.regions().iter().filter(|r| r.contains(local)).min_by(|a, b| a.area.total_cmp(&b.area))
    }

    /// Marks these regions used, and says whether the sketch is used up: every curve that bounds a region bounds a
    /// used one (a ring uses up the circle inside it, a letter its holes), or, with `every_region`,
    /// each single region has been used.
    pub fn use_regions(&mut self, regions: &[u32], every_region: bool) -> bool {
        let these: Vec<(DVec2, f64)> = regions.iter().filter_map(|i| self.region(*i)).map(|r| (r.centroid, r.area)).collect();
        self.used.extend(these);
        let same = |u: &(DVec2, f64), r: &Region| {
            u.0.distance(r.centroid) <= 1e-6 * (1.0 + u.0.length()) && (u.1 - r.area).abs() <= 1e-6 * (1.0 + u.1.abs())
        };
        let (used, unused): (Vec<&Region>, Vec<&Region>) = self.regions.iter().partition(|r| self.used.iter().any(|u| same(u, r)));
        if unused.is_empty() || every_region {
            return unused.is_empty();
        }
        let edges = |rs: &[&Region]| -> Vec<Vec<DVec2>> { rs.iter().flat_map(|r| self.region_boundary(r)).collect() };
        let (used, unused) = (edges(&used), edges(&unused));
        let tol = unused.iter().flatten().fold(1.0f64, |m, p| m.max(p.length())) * 1e-4;
        let mut curves = self
            .entities
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.construction.contains(&(*i as u32)))
            .flat_map(|(_, e)| e.outlines())
            .map(|o| outline_samples(&o));
        curves.all(|c| !runs_along(&c, &unused, tol) || runs_along(&c, &used, tol))
    }

    /// A region's boundary polylines, in sketch coordinates.
    fn region_boundary(&self, r: &Region) -> Vec<Vec<DVec2>> {
        let local = |p: &[f32; 3]| self.plane.to_local(DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
        r.mesh.edges.iter().map(|line| line.iter().map(local).collect()).collect()
    }

    pub fn region(&self, index: u32) -> Option<&Region> {
        self.regions.iter().find(|r| r.index == index)
    }

    /// Changes whenever the regions need recomputing.
    pub fn regions_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for v in [self.plane.origin, self.plane.x, self.plane.y] {
            v.to_array().map(f64::to_bits).hash(&mut h);
        }
        for e in &self.entities {
            serde_json::to_string(e).unwrap_or_default().hash(&mut h);
        }
        self.construction.hash(&mut h);
        for e in &self.bounds {
            serde_json::to_string(e).unwrap_or_default().hash(&mut h);
        }
        h.finish() | 1
    }

    pub fn frame(&self) -> PlaneFrame {
        PlaneFrame { origin: self.plane.origin, x: self.plane.x, y: self.plane.y }
    }

    /// The sketch's curves in world space, for the kernel.
    /// Line and arc ends closer than [`JOIN_TOL`] to an end of an earlier curve are moved onto it, so curves that
    /// meet make one corner and not a sliver between two near-misses. A curve's own two ends never join each other.
    pub fn curves(&self) -> Vec<PlanarCurve> {
        let mut out = Vec::new();
        let mut seen: Vec<DVec2> = Vec::new();
        for (i, e) in self.entities.iter().enumerate() {
            if self.construction.contains(&(i as u32)) {
                continue;
            }
            let join = |p: DVec2| seen.iter().copied().find(|q| q.distance(p) < JOIN_TOL).unwrap_or(p);
            let joined = match *e {
                SketchEntity::Line { a, b } => SketchEntity::Line { a: join(a), b: join(b) },
                SketchEntity::Arc { a, mid, b } => SketchEntity::Arc { a: join(a), mid, b: join(b) },
                _ => {
                    self.push_curves(e, &mut out);
                    continue;
                }
            };
            if let SketchEntity::Line { a, b } | SketchEntity::Arc { a, b, .. } = joined {
                seen.extend([a, b]);
            }
            self.push_curves(&joined, &mut out);
        }
        out
    }

    /// The outline of the face it was started on, in world space (see [`Sketch::bounds`]).
    pub fn bounds_curves(&self) -> Vec<PlanarCurve> {
        let mut out = Vec::new();
        for e in &self.bounds {
            self.push_curves(e, &mut out);
        }
        out
    }

    fn push_curves(&self, e: &SketchEntity, out: &mut Vec<PlanarCurve>) {
        let w = |p: DVec2| self.plane.to_world(p);
        match *e {
            SketchEntity::Line { a, b } => out.push(PlanarCurve::Line { a: w(a), b: w(b) }),
            SketchEntity::Circle { center, radius } => out.push(PlanarCurve::Circle { center: w(center), radius }),
            SketchEntity::Arc { a, mid, b } => out.push(PlanarCurve::Arc { a: w(a), mid: w(mid), b: w(b) }),
            SketchEntity::Ellipse { center, rx, ry, angle } => {
                let major = self.plane.x * angle.cos() + self.plane.y * angle.sin();
                out.push(PlanarCurve::Ellipse { center: w(center), major, rx, ry });
            }
            SketchEntity::Spline { ref points } => out.push(PlanarCurve::Spline { points: points.iter().map(|p| w(*p)).collect() }),
            SketchEntity::ControlSpline { ref poles } => out.push(PlanarCurve::BSpline { poles: poles.iter().map(|p| w(*p)).collect() }),
            SketchEntity::Rectangle { .. } | SketchEntity::Polygon { .. } | SketchEntity::Text { .. } => {
                for pts in e.outlines() {
                    for seg in pts.windows(2) {
                        out.push(PlanarCurve::Line { a: w(seg[0]), b: w(seg[1]) });
                    }
                }
            }
        }
    }

    /// The sketch elements that run along a region's boundary (the curves that make it).
    /// The whole text a region belongs to (#49): every letter's region of the text that bounds `region`, without
    /// the counters (the inside of an O or the holes of a B), which a region-by-region pick would fill. Letters are
    /// told from counters by nesting, even-odd: a region inside an even number of the text's other outlines is ink.
    /// None when no text bounds the region.
    pub fn text_regions(&self, region: u32) -> Option<Vec<u32>> {
        let text =
            self.region_entities(region).into_iter().find(|&e| matches!(self.entities.get(e as usize), Some(SketchEntity::Text { .. })))?;
        let mine: Vec<&Region> = self.regions().iter().filter(|r| self.region_entities(r.index).contains(&text)).collect();
        // Each region's outside, and a point well inside it (the middle of its biggest triangle).
        let outer: Vec<Vec<[DVec2; 2]>> = mine.iter().map(|r| r.loops().into_iter().next().unwrap_or_default()).collect();
        let inside = |r: &Region| r.triangles.iter().max_by(|a, b| tri_area(a).total_cmp(&tri_area(b))).map(|t| (t[0] + t[1] + t[2]) / 3.0);
        let within = |q: DVec2, poly: &[[DVec2; 2]]| {
            poly.iter().filter(|[a, b]| (a.y > q.y) != (b.y > q.y) && q.x < a.x + (q.y - a.y) / (b.y - a.y) * (b.x - a.x)).count() % 2 == 1
        };
        let ink = mine
            .iter()
            .enumerate()
            .filter(|(i, r)| {
                let Some(q) = inside(r) else { return false };
                let depth = outer.iter().enumerate().filter(|(j, poly)| j != i && within(q, poly)).count();
                depth % 2 == 0
            })
            .map(|(_, r)| r.index)
            .collect();
        Some(ink)
    }

    pub fn region_entities(&self, region: u32) -> Vec<u32> {
        let Some(r) = self.region(region) else { return Vec::new() };
        let boundary = self.region_boundary(r);
        let size = boundary.iter().flatten().fold(0.0f64, |m, p| m.max(p.length())).max(1.0);
        let tol = size * 1e-4;
        let mids = |o: &[DVec2]| -> Vec<DVec2> { o.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect() };
        (0..self.entities.len() as u32)
            .filter(|&i| self.entities[i as usize].outlines().iter().any(|o| runs_along(&mids(o), &boundary, tol)))
            .collect()
    }

    /// The region whose outline runs along curve `entity` at `p` (a point on it): what Offset Edge's Chain takes from
    /// that curve, as observed. None where two regions meet (a divider between them) or no region does.
    pub fn region_beside(&self, entity: u32, p: DVec2) -> Option<u32> {
        if self.construction.contains(&entity) || self.entities.get(entity as usize).is_none() {
            return None;
        }
        let size = self.entities.iter().flat_map(|e| e.outline()).fold(1.0_f64, |m, q| m.max(q.abs().max_element()));
        let tol = (size * 1e-4).max(crate::project::deflection() * 2.0);
        let gap = |a: DVec2, b: DVec2| {
            let d = b - a;
            let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            (a + d * t).distance(p)
        };
        let mut beside = self
            .regions
            .iter()
            .filter(|r| self.region_boundary(r).iter().any(|line| line.windows(2).any(|w| gap(w[0], w[1]) <= tol)))
            .map(|r| r.index);
        let first = beside.next()?;
        beside.next().is_none().then_some(first)
    }

    /// The curves connected to `seed`, itself included: joined end to end, or with an end resting on another curve (a
    /// divider across an outline). Construction curves are left out. Offset Edge's Chain from a divider, as observed.
    pub fn connected_curves(&self, seed: u32) -> Vec<u32> {
        let size = self.entities.iter().flat_map(|e| e.outline()).fold(1.0_f64, |m, q| m.max(q.abs().max_element()));
        let tol = size * 1e-7;
        let live = |i: usize| !self.construction.contains(&(i as u32));
        let ends: Vec<Vec<DVec2>> = self.entities.iter().map(|e| e.ends()).collect();
        let meet = |i: usize, j: usize| {
            ends[i].iter().any(|p| touches(&self.entities[j], *p, tol)) || ends[j].iter().any(|p| touches(&self.entities[i], *p, tol))
        };
        if !live(seed as usize) || self.entities.get(seed as usize).is_none() {
            return Vec::new();
        }
        let mut found = vec![seed as usize];
        let mut k = 0;
        while k < found.len() {
            let i = found[k];
            for j in 0..self.entities.len() {
                if live(j) && !found.contains(&j) && meet(i, j) {
                    found.push(j);
                }
            }
            k += 1;
        }
        found.into_iter().map(|i| i as u32).collect()
    }

    pub fn outline_points(&self) -> impl Iterator<Item = DVec3> + '_ {
        self.entities.iter().flat_map(|e| e.outlines().into_iter().flatten().map(|p| self.plane.to_world(p)))
    }

    /// Find Open Ends: the ends of open curves (lines, arcs, splines) that touch nothing else — no other
    /// curve's end and no point along another curve (the face outline it was started on counts too). These are what
    /// keep a profile from closing. Construction curves neither have open ends nor join others. Sketch coordinates.
    pub fn open_ends(&self) -> Vec<DVec2> {
        let size = self.entities.iter().flat_map(|e| e.outline()).fold(0.0_f64, |m, p| m.max(p.abs().max_element()));
        let tol = (size * 1e-7).max(1e-6);
        let live: Vec<(usize, &SketchEntity)> =
            self.entities.iter().enumerate().filter(|(i, _)| !self.construction.contains(&(*i as u32))).collect();
        let mut out = Vec::new();
        for &(i, e) in &live {
            let ends = match e {
                SketchEntity::Line { a, b } | SketchEntity::Arc { a, b, .. } => [*a, *b],
                SketchEntity::Spline { points } => match (points.first(), points.last()) {
                    (Some(a), Some(b)) if points.len() > 1 => [*a, *b],
                    _ => continue,
                },
                SketchEntity::ControlSpline { poles } => match (poles.first(), poles.last()) {
                    (Some(a), Some(b)) if poles.len() > 1 => [*a, *b],
                    _ => continue,
                },
                _ => continue,
            };
            // A curve that comes back to its own start (a closed spline) has no open end.
            if ends[0].distance(ends[1]) <= tol {
                continue;
            }
            for end in ends {
                let joined = live.iter().filter(|(j, _)| *j != i).any(|(_, other)| touches(other, end, tol))
                    || self.bounds.iter().any(|b| touches(b, end, tol));
                if !joined && !out.iter().any(|q: &DVec2| q.distance(end) <= tol) {
                    out.push(end);
                }
            }
        }
        out
    }
}

/// Whether `p` lies on the element (within `tol`): its ends, or anywhere along it.
fn touches(e: &SketchEntity, p: DVec2, tol: f64) -> bool {
    let on_segment = |a: DVec2, b: DVec2| {
        let d = b - a;
        let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        (a + d * t).distance(p) <= tol
    };
    match *e {
        SketchEntity::Line { a, b } => on_segment(a, b),
        SketchEntity::Circle { center, radius } => (p.distance(center) - radius).abs() <= tol,
        SketchEntity::Arc { a, mid, b } => {
            if p.distance(a) <= tol || p.distance(b) <= tol {
                return true;
            }
            let Some((c, r)) = circle_through(a, mid, b) else { return on_segment(a, b) };
            if (p.distance(c) - r).abs() > tol {
                return false;
            }
            // On the circle: on the arc's side, if it's within the swept angle.
            let tau = std::f64::consts::TAU;
            let ang = |q: DVec2| (q - c).to_angle();
            let (t0, tm, t1, tp) = (ang(a), ang(mid), ang(b), ang(p));
            let n = |t: f64| (t - t0).rem_euclid(tau);
            if n(tm) < n(t1) { n(tp) <= n(t1) } else { n(tp) >= n(t1) }
        }
        _ => e
            .outlines()
            .iter()
            .any(|pts| pts.windows(2).any(|w| on_segment(w[0], w[1])) || pts.first().is_some_and(|q| q.distance(p) <= tol)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rectangle that shares a corner with another is still found: the walk tries each way on at that corner.
    #[test]
    fn a_rectangle_touching_another_at_a_corner_is_found() {
        let v = DVec2::new;
        let mut es = SketchEntity::rectangle_lines(v(10.0, 5.0), v(50.0, 35.0)).to_vec();
        es.extend(SketchEntity::rectangle_lines(v(50.0, 0.0), v(60.0, 5.0)));
        for i in 0..8u32 {
            let mut got = rectangle_loop(&es, i).unwrap_or_else(|| panic!("line {i}"));
            got.sort_unstable();
            assert_eq!(got, if i < 4 { [0, 1, 2, 3] } else { [4, 5, 6, 7] }, "line {i}");
        }
    }

    #[test]
    fn open_ends_are_the_loose_ones() {
        let mut k = Sketch::new(ItemId(1), "S".into(), SketchPlane::from_normal(DVec3::ZERO, DVec3::Z).unwrap(), None);
        let v = DVec2::new;
        k.entities = vec![
            // Two joined lines: the corner is closed, the two far ends are open.
            SketchEntity::Line { a: v(0.0, 0.0), b: v(10.0, 0.0) },
            SketchEntity::Line { a: v(10.0, 0.0), b: v(10.0, 10.0) },
            // A line ending on the middle of the first (a T) is joined there; its other end is open.
            SketchEntity::Line { a: v(5.0, 0.0), b: v(5.0, -4.0) },
            // A line ending on a circle is joined there.
            SketchEntity::Circle { center: v(30.0, 0.0), radius: 5.0 },
            SketchEntity::Line { a: v(25.0, 0.0), b: v(20.0, 0.0) },
            // An arc whose end meets nothing.
            SketchEntity::Arc { a: v(0.0, 20.0), mid: v(5.0, 25.0), b: v(10.0, 20.0) },
        ];
        let mut ends = k.open_ends();
        ends.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        assert_eq!(ends, vec![v(0.0, 0.0), v(0.0, 20.0), v(5.0, -4.0), v(10.0, 10.0), v(10.0, 20.0), v(20.0, 0.0)]);
        // Construction curves don't count either way.
        k.construction.insert(2);
        assert!(!k.open_ends().contains(&v(5.0, -4.0)));
        // A closed rectangle of four lines has none.
        k.entities = SketchEntity::rectangle_lines(v(0.0, 0.0), v(4.0, 3.0)).to_vec();
        k.construction.clear();
        assert!(k.open_ends().is_empty());
    }

    #[test]
    fn rectangles_of_four_lines_are_found() {
        let mut es: Vec<SketchEntity> = vec![SketchEntity::Line { a: DVec2::new(-5.0, 0.0), b: DVec2::new(-1.0, 3.0) }];
        es.extend(SketchEntity::rectangle_lines(DVec2::new(4.0, 1.0), DVec2::new(0.0, 3.0)));
        let lp = rectangle_loop(&es, 3).expect("a loop");
        assert_eq!(lp.iter().copied().collect::<std::collections::BTreeSet<_>>(), [1, 2, 3, 4].into());
        let f = rectangle_frame(&es, lp).unwrap();
        assert!((f.width - 4.0).abs() < 1e-12 && (f.height - 2.0).abs() < 1e-12 && f.origin.distance(DVec2::new(0.0, 1.0)) < 1e-12);
        assert!(rectangle_loop(&es, 0).is_none());
        // Its middle, once (#86); the loose line has none.
        assert_eq!(rectangle_centers(&es), vec![DVec2::new(2.0, 2.0)]);
        // A turned one too.
        let r = glam::DAffine2::from_angle(0.4);
        let turned: Vec<SketchEntity> = SketchEntity::rectangle_lines(DVec2::ZERO, DVec2::new(3.0, 1.0))
            .iter()
            .map(|e| match *e {
                SketchEntity::Line { a, b } => SketchEntity::Line { a: r.transform_point2(a), b: r.transform_point2(b) },
                _ => unreachable!(),
            })
            .collect();
        let f = rectangle_frame(&turned, rectangle_loop(&turned, 2).unwrap()).unwrap();
        assert!((f.width - 3.0).abs() < 1e-9 && (f.height - 1.0).abs() < 1e-9);
    }

    #[test]
    fn plane_frames_are_orthonormal() {
        let p = SketchPlane::from_normal(DVec3::ONE, DVec3::new(0.0, -1.0, 0.0)).unwrap_or(SketchPlane::XY);
        assert!((p.normal() - DVec3::new(0.0, -1.0, 0.0)).length() < 1e-9);
        let w = p.to_world(DVec2::new(2.0, 3.0));
        assert!((p.to_local(w) - DVec2::new(2.0, 3.0)).length() < 1e-9);
    }

    #[test]
    fn arcs_go_through_their_middle_point() {
        let pts = arc_points(DVec2::new(1.0, 0.0), DVec2::new(0.0, 1.0), DVec2::new(-1.0, 0.0), 32);
        assert!(pts.iter().all(|p| (p.length() - 1.0).abs() < 1e-9));
        assert!(pts.iter().all(|p| p.y >= -1e-9), "upper half only");
        let pts = arc_points(DVec2::new(1.0, 0.0), DVec2::new(0.0, -1.0), DVec2::new(-1.0, 0.0), 32);
        assert!(pts.iter().all(|p| p.y <= 1e-9), "lower half only");
    }

    fn arch(arc_start: DVec2) -> Sketch {
        let mut k = Sketch::new(ItemId(1), "S".into(), SketchPlane::from_normal(DVec3::ZERO, DVec3::Z).unwrap(), None);
        let v = DVec2::new;
        k.entities = vec![
            SketchEntity::Line { a: v(-13.0, 4.0), b: v(13.0, 4.0) },
            SketchEntity::Line { a: v(13.0, 4.0), b: v(13.0, 27.0) },
            SketchEntity::Arc { a: arc_start, mid: v(0.0, 40.0), b: v(-13.0, 27.0) },
            SketchEntity::Line { a: v(-13.0, 27.0), b: v(-13.0, 4.0) },
        ];
        k
    }

    #[test]
    fn curves_join_ends_a_hair_apart() {
        let c = arch(DVec2::new(13.0, 26.99993868)).curves();
        let (PlanarCurve::Line { b: line_end, .. }, PlanarCurve::Arc { a: arc_start, .. }) = (&c[1], &c[2]) else { panic!("{c:?}") };
        assert_eq!(arc_start, line_end);
    }

    #[test]
    fn curves_leave_ends_a_thousandth_of_a_millimetre_apart() {
        let k = arch(DVec2::new(13.0, 26.999));
        let c = k.curves();
        let PlanarCurve::Arc { a: arc_start, .. } = c[2] else { panic!("{c:?}") };
        assert_eq!(arc_start, k.plane.to_world(DVec2::new(13.0, 26.999)));
    }

    #[test]
    fn curves_keep_an_arc_whose_own_ends_are_a_hair_apart() {
        // An almost-full arc closed by a 6e-5 mm line: the arc's ends join the line, not each other.
        let mut k = Sketch::new(ItemId(1), "S".into(), SketchPlane::from_normal(DVec3::ZERO, DVec3::Z).unwrap(), None);
        let v = DVec2::new;
        k.entities = vec![
            SketchEntity::Arc { a: v(10.0, 3e-5), mid: v(-10.0, 0.0), b: v(10.0, -3e-5) },
            SketchEntity::Line { a: v(10.0, -3e-5), b: v(10.0, 3e-5) },
        ];
        let c = k.curves();
        let PlanarCurve::Arc { a, b, .. } = c[0] else { panic!("{c:?}") };
        assert!(a.distance(b) > 5e-5, "{a} {b}");
    }
}
