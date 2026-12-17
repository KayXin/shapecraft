//! A kernel-neutral boundary representation: exact surfaces and curves plus faces, loops, edges and vertices.
//! File formats that carry exact B-reps (Parasolid XT) convert to and from this; a kernel builds its own
//! shapes from it (`Kernel::from_brep`) and describes its shapes with it (`Kernel::to_brep`).
//!
//! Lengths are millimeters. Senses follow the usual conventions: a face's normal is its surface's natural
//! normal unless `flip`; a loop runs with the face on its left seen from the face's normal side; an edge runs
//! along its curve's natural direction unless `reversed`; a fin runs along its edge unless `!forward`.

use glam::{DVec2, DVec3};

#[derive(Clone, Debug, PartialEq)]
pub struct Nurbs<P> {
    pub degree: u32,
    pub poles: Vec<P>,
    /// One weight per pole when rational.
    pub weights: Option<Vec<f64>>,
    /// Distinct knots and their multiplicities.
    pub knots: Vec<f64>,
    pub mults: Vec<u32>,
    pub periodic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NurbsSurface {
    pub u_degree: u32,
    pub v_degree: u32,
    pub nu: usize,
    pub nv: usize,
    /// `nu * nv` poles, u major: pole (i, j) is at `i * nv + j`.
    pub poles: Vec<DVec3>,
    pub weights: Option<Vec<f64>>,
    pub u_knots: Vec<f64>,
    pub u_mults: Vec<u32>,
    pub v_knots: Vec<f64>,
    pub v_mults: Vec<u32>,
    pub u_periodic: bool,
    pub v_periodic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    Plane {
        origin: DVec3,
        normal: DVec3,
        x: DVec3,
    },
    Cylinder {
        origin: DVec3,
        axis: DVec3,
        x: DVec3,
        radius: f64,
    },
    /// `radius` at `origin`; the radius grows along `axis` by `tan(half_angle)` (negative shrinks).
    Cone {
        origin: DVec3,
        axis: DVec3,
        x: DVec3,
        radius: f64,
        half_angle: f64,
    },
    Sphere {
        center: DVec3,
        axis: DVec3,
        x: DVec3,
        radius: f64,
    },
    /// `(major + minor*cos(v)) * (x*cos(u) + y*sin(u)) + minor*axis*sin(v)` about `center`.
    /// A negative major radius describes the inner (lemon) part of a spindle torus; `abs(major) < minor`.
    Torus {
        center: DVec3,
        axis: DVec3,
        x: DVec3,
        major: f64,
        minor: f64,
    },
    BSpline(NurbsSurface),
    /// Offset along the basis surface's natural normal.
    Offset {
        basis: usize,
        distance: f64,
    },
    /// A curve spun about an axis.
    Revolution {
        curve: usize,
        origin: DVec3,
        axis: DVec3,
    },
    /// A curve swept along a direction (the vector's length is irrelevant).
    Extrusion {
        curve: usize,
        dir: DVec3,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    Line {
        origin: DVec3,
        dir: DVec3,
    },
    Circle {
        center: DVec3,
        normal: DVec3,
        x: DVec3,
        radius: f64,
    },
    Ellipse {
        center: DVec3,
        normal: DVec3,
        x: DVec3,
        major: f64,
        minor: f64,
    },
    BSpline(Nurbs<DVec3>),
    /// A smooth curve through these points (approximated intersection curves).
    Through(Vec<DVec3>),
    /// A 2D B-spline in the parameter space of a surface.
    OnSurface {
        surface: usize,
        uv: Nurbs<DVec2>,
    },
}

/// How near a chain of points comes to `to`.
fn clearance(line: &[DVec3], to: DVec3) -> f64 {
    let near = |a: DVec3, b: DVec3| {
        let d = b - a;
        let k = if d == DVec3::ZERO { 0.0 } else { ((to - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) };
        (a + k * d).distance(to)
    };
    line.windows(2).map(|w| near(w[0], w[1])).fold(f64::MAX, f64::min)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub curve: Option<usize>,
    pub reversed: bool,
    /// Both `None` for a closed edge with no vertex (a full circle).
    pub start: Option<usize>,
    pub end: Option<usize>,
    /// Set for tolerant edges.
    pub tolerance: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fin {
    pub edge: usize,
    pub forward: bool,
    /// The fin's own curve in its face's (u, v) (a `Curve::OnSurface` on the face's surface), when the source gives
    /// one; it runs along the edge's direction. A kernel uses it instead of projecting the edge onto the face.
    pub pcurve: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub surface: usize,
    pub flip: bool,
    pub loops: Vec<Vec<Fin>>,
    /// sRGB 0..1, when the face has its own colour.
    pub color: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BodyKind {
    #[default]
    Solid,
    Sheet,
    Wire,
}

/// One body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brep {
    pub kind: BodyKind,
    pub surfaces: Vec<Surface>,
    pub curves: Vec<Curve>,
    pub vertices: Vec<DVec3>,
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
    /// Faces grouped by shell (a solid with a void has two).
    pub shells: Vec<Vec<usize>>,
}

impl Brep {
    /// A number two bodies share when they are built up the same way (the same faces, edges and curves, whatever their
    /// place and size): only those can be [`Brep::motion_to`] each other.
    pub fn plan(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.surfaces.len().hash(&mut h);
        for s in &self.surfaces {
            std::mem::discriminant(s).hash(&mut h);
        }
        for c in &self.curves {
            std::mem::discriminant(c).hash(&mut h);
        }
        self.vertices.len().hash(&mut h);
        for e in &self.edges {
            (e.curve, e.reversed, e.start, e.end).hash(&mut h);
        }
        for f in &self.faces {
            (f.surface, f.flip, f.loops.len()).hash(&mut h);
            f.loops.iter().flatten().for_each(|x| (x.edge, x.forward).hash(&mut h));
        }
        h.finish()
    }

    /// The rigid motion (a turn, then a shift) that takes this body to `other`, when `other` is this very body somewhere
    /// else: every point, direction and size agrees to a hundred-thousandth of a millimeter. A mirrored copy isn't one.
    pub fn motion_to(&self, other: &Brep) -> Option<crate::Place> {
        if self.plan() != other.plan() {
            return None;
        }
        // The same three points of each, as far apart as they come, say where it went.
        let (a, b) = (self.marks(), other.marks());
        let first = *a.first()?;
        let far = |f: &dyn Fn(DVec3) -> f64| {
            let (i, d) = a.iter().map(|p| f(*p)).enumerate().max_by(|x, y| x.1.total_cmp(&y.1))?;
            (d.is_finite() && d > 1e-6).then_some(i)
        };
        let i = far(&|p| p.distance_squared(first))?;
        let along = (*a.get(i)? - first).normalize();
        let j = far(&|p| (p - first).reject_from_normalized(along).length_squared())?;
        let frame = |m: &[DVec3]| {
            let o = *m.first()?;
            let x = (*m.get(i)? - o).try_normalize()?;
            let z = x.cross(*m.get(j)? - o).try_normalize()?;
            Some(glam::DMat3::from_cols(x, z.cross(x), z))
        };
        let rot = frame(&b)? * frame(&a)?.transpose();
        // Only moved: no turn at all, rather than one in the last digits.
        let rot = if rot.abs_diff_eq(glam::DMat3::IDENTITY, 1e-9) { glam::DMat3::IDENTITY } else { rot };
        let shift = *b.first()? - rot * first;
        let mut here = self.clone();
        here.transform_rigid(rot, shift);
        let (x, y) = (flat::encode(&here), flat::encode(other));
        (x.len() == y.len() && x.iter().zip(&y).all(|(x, y)| (x - y).abs() <= 1e-5)).then_some(crate::Place { rot, shift })
    }

    /// Points that move with the body: its corners, and for each round thing (which may have none) its middle and points
    /// along its axis and across it, and the poles of free-form ones.
    fn marks(&self) -> Vec<DVec3> {
        let mut out = self.vertices.clone();
        for s in &self.surfaces {
            if let Surface::BSpline(n) = s {
                out.extend(&n.poles);
            }
        }
        for c in &self.curves {
            match c {
                Curve::BSpline(n) => out.extend(&n.poles),
                Curve::Through(points) => out.extend(points),
                _ => {}
            }
        }
        let mut frame = |o: DVec3, z: DVec3, x: DVec3| out.extend([o, o + z, o + x]);
        for s in &self.surfaces {
            match s {
                Surface::Plane { origin: o, normal: z, x }
                | Surface::Cylinder { origin: o, axis: z, x, .. }
                | Surface::Cone { origin: o, axis: z, x, .. }
                | Surface::Sphere { center: o, axis: z, x, .. }
                | Surface::Torus { center: o, axis: z, x, .. } => frame(*o, *z, *x),
                _ => {}
            }
        }
        for c in &self.curves {
            if let Curve::Circle { center, normal, x, .. } | Curve::Ellipse { center, normal, x, .. } = c {
                frame(*center, *normal, *x);
            }
        }
        out
    }

    /// Moves the body rigidly: `rot` (a rotation, no scale or mirror) then `shift` (millimeters).
    pub fn transform_rigid(&mut self, rot: glam::DMat3, shift: DVec3) {
        let p = |v: &mut DVec3| *v = rot * *v + shift;
        let d = |v: &mut DVec3| *v = rot * *v;
        for s in &mut self.surfaces {
            match s {
                Surface::Plane { origin, normal, x } => {
                    p(origin);
                    d(normal);
                    d(x);
                }
                Surface::Cylinder { origin, axis, x, .. } | Surface::Cone { origin, axis, x, .. } => {
                    p(origin);
                    d(axis);
                    d(x);
                }
                Surface::Sphere { center, axis, x, .. } | Surface::Torus { center, axis, x, .. } => {
                    p(center);
                    d(axis);
                    d(x);
                }
                Surface::BSpline(n) => {
                    n.poles.iter_mut().for_each(p);
                }
                Surface::Revolution { origin, axis, .. } => {
                    p(origin);
                    d(axis);
                }
                Surface::Extrusion { dir, .. } => {
                    d(dir);
                }
                Surface::Offset { .. } => {}
            }
        }
        for c in &mut self.curves {
            match c {
                Curve::Line { origin, dir } => {
                    p(origin);
                    d(dir);
                }
                Curve::Circle { center, normal, x, .. } | Curve::Ellipse { center, normal, x, .. } => {
                    p(center);
                    d(normal);
                    d(x);
                }
                Curve::BSpline(n) => {
                    n.poles.iter_mut().for_each(p);
                }
                Curve::Through(pts) => {
                    pts.iter_mut().for_each(p);
                }
                Curve::OnSurface { .. } => {}
            }
        }
        self.vertices.iter_mut().for_each(p);
    }

    /// Turns the round surfaces and whole circles about one axis to start at the same angle.
    ///
    /// A face that goes all the way round (a band between two rims) needs a seam where its surface starts. Files don't
    /// say where, so each band and each rim comes with a start of its own, and a kernel that cuts every band at its own
    /// seam cuts the rims they share again and again (and can lose a thin band that way). Turning a surface or a circle
    /// about its own axis changes nothing about its shape. Where one can't turn (a face that isn't a plain band lies on
    /// it, a rim has a vertex, a curve is stored in its (u, v)), the others line up with it.
    pub fn align_seams(&mut self) {
        let closed = |e: &Edge| e.start == e.end;
        let mut fixed = vec![false; self.surfaces.len()];
        let mut fixed_curve = vec![false; self.curves.len()];
        for c in &self.curves {
            if let Curve::OnSurface { surface, .. } = c
                && let Some(f) = fixed.get_mut(*surface)
            {
                *f = true;
            }
        }
        for s in &self.surfaces {
            match s {
                Surface::Extrusion { curve, .. } | Surface::Revolution { curve, .. } => {
                    if let Some(f) = fixed_curve.get_mut(*curve) {
                        *f = true;
                    }
                }
                Surface::Offset { basis, .. } => {
                    if let Some(f) = fixed.get_mut(*basis) {
                        *f = true;
                    }
                }
                _ => {}
            }
        }
        let mut used = vec![false; self.surfaces.len()];
        for f in &self.faces {
            let Some(u) = used.get_mut(f.surface) else { return };
            *u = true;
            let band = f.loops.iter().all(|l| l.len() == 1 && self.edges.get(l[0].edge).is_some_and(closed));
            fixed[f.surface] |= !band;
        }
        let unit = |v: DVec3| v.normalize_or_zero();
        // Each axis (a point on it and its direction) and the direction everything round it starts at. The first to
        // speak for an axis decides: first what can't turn, then rims with a vertex, then whatever comes first.
        let mut axes: Vec<(DVec3, DVec3, DVec3)> = Vec::new();
        let find = |axes: &[(DVec3, DVec3, DVec3)], o: DVec3, a: DVec3| {
            let near = |(p, d, _): &(DVec3, DVec3, DVec3)| d.cross(a).length() < 1e-9 && (o - *p).cross(*d).length() < 1e-6;
            axes.iter().find(|t| near(t)).map(|t| t.2)
        };
        let round = |s: &Surface| match s {
            Surface::Cylinder { origin, axis, x, .. } | Surface::Cone { origin, axis, x, .. } => Some((*origin, *axis, *x)),
            Surface::Torus { center, axis, x, .. } => Some((*center, *axis, *x)),
            _ => None,
        };
        let mut say = |o: DVec3, a: DVec3, x: DVec3| {
            let a = unit(a);
            let x = unit(x - x.dot(a) * a);
            if a != DVec3::ZERO && x != DVec3::ZERO && find(&axes, o, a).is_none() {
                axes.push((o, a, x));
            }
        };
        let rim = |e: &Edge| match e.curve.filter(|&c| closed(e) && !fixed_curve[c]).map(|c| &self.curves[c]) {
            Some(Curve::Circle { center, normal, x, .. }) => Some((*center, *normal, *x)),
            _ => None,
        };
        for (_, s) in self.surfaces.iter().enumerate().filter(|&(i, _)| used[i] && fixed[i]) {
            if let Some((o, a, x)) = round(s) {
                say(o, a, x);
            }
        }
        for e in &self.edges {
            if let (Some((o, a, _)), Some(&v)) = (rim(e), e.start.and_then(|v| self.vertices.get(v))) {
                say(o, a, v - o);
            }
        }
        for s in &self.surfaces {
            if let Some((o, a, x)) = round(s) {
                say(o, a, x);
            }
        }
        for e in &self.edges {
            if let Some((o, a, x)) = rim(e) {
                say(o, a, x);
            }
        }
        // Square to the thing's own axis, which may differ from the group's in its last digits.
        let turned = |o: DVec3, a: DVec3| {
            let a = unit(a);
            find(&axes, o, a).map(|x| unit(x - x.dot(a) * a)).filter(|x| *x != DVec3::ZERO)
        };
        let rims: Vec<(usize, DVec3)> = self
            .edges
            .iter()
            .filter(|e| e.start.is_none())
            .filter_map(|e| rim(e).and_then(|(o, a, _)| Some((e.curve?, turned(o, a)?))))
            .collect();
        for (i, s) in self.surfaces.iter_mut().enumerate() {
            if fixed[i] || !used[i] {
                continue;
            }
            let Some(to) = round(s).and_then(|(o, a, _)| turned(o, a)) else { continue };
            if let Surface::Cylinder { x, .. } | Surface::Cone { x, .. } | Surface::Torus { x, .. } = s {
                *x = to;
            }
        }
        for (c, to) in rims {
            if let Curve::Circle { x, .. } = &mut self.curves[c] {
                *x = to;
            }
        }
    }

    /// Turns spheres whose poles lie under an edge, so that no edge runs over a pole.
    ///
    /// At a pole every longitude is the same point: an edge over it jumps half way round in (u, v), and a kernel may then
    /// trim the face to the wrong side. Any axis makes the same sphere, so one clear of all its edges is taken. An edge
    /// that ends at a pole (the corner of a rounded box) is fine as it is, and so is a sphere with curves in its (u, v).
    pub fn clear_poles(&mut self) {
        const OVER: f64 = 1e-3;
        let mut fixed = vec![false; self.surfaces.len()];
        let on = self.curves.iter().filter_map(|c| if let Curve::OnSurface { surface, .. } = c { Some(*surface) } else { None });
        let under = self.surfaces.iter().filter_map(|s| if let Surface::Offset { basis, .. } = s { Some(*basis) } else { None });
        for i in on.chain(under) {
            if let Some(f) = fixed.get_mut(i) {
                *f = true;
            }
        }
        for (i, fixed) in fixed.into_iter().enumerate() {
            let Some(&Surface::Sphere { center, axis, radius, .. }) = self.surfaces.get(i) else { continue };
            if fixed || radius <= 0.0 {
                continue;
            }
            // Every edge on it, as points on the unit sphere.
            let fins = self.faces.iter().filter(|f| f.surface == i).flat_map(|f| f.loops.iter().flatten());
            let edges: Vec<Vec<DVec3>> = fins
                .filter_map(|f| self.edges.get(f.edge))
                .map(|e| self.along(e).into_iter().map(|p| (p - center) / radius).collect())
                .collect();
            let passes = |line: &Vec<DVec3>, pole: DVec3| {
                let ends = [line.first(), line.last()].into_iter().flatten().any(|p| p.distance(pole) < 2.0 * OVER);
                !ends && clearance(line, pole) < OVER
            };
            let axis = axis.normalize_or_zero();
            if axis == DVec3::ZERO || !edges.iter().any(|l| passes(l, axis) || passes(l, -axis)) {
                continue;
            }
            let room = |d: DVec3| edges.iter().map(|l| clearance(l, d).min(clearance(l, -d))).fold(f64::MAX, f64::min);
            let around = (0..6).flat_map(|a| (1..6).map(move |b| (f64::from(a) * 30f64.to_radians(), f64::from(b) * 15f64.to_radians())));
            let best = around
                .map(|(lon, lat)| DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()))
                .map(|d| (room(d), d))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, to)) = best.filter(|b| b.0 > OVER)
                && let Some(Surface::Sphere { axis, x, .. }) = self.surfaces.get_mut(i)
            {
                (*axis, *x) = (to, to.any_orthonormal_vector());
            }
        }
    }

    /// Points along an edge, close enough together to tell what it runs over.
    fn along(&self, e: &Edge) -> Vec<DVec3> {
        let end = |v: Option<usize>| v.and_then(|v| self.vertices.get(v)).copied();
        let (start, end) = (end(e.start), end(e.end));
        let turn = |center: DVec3, normal: DVec3, x: DVec3, major: f64, minor: f64| {
            use std::f64::consts::TAU;
            let y = normal.cross(x);
            let angle = |p: DVec3| ((p - center).dot(y) / minor).atan2((p - center).dot(x) / major);
            let (from, mut to) = match (start, end) {
                (Some(a), Some(b)) if e.start != e.end => (angle(a), angle(b)),
                (a, _) => (a.map_or(0.0, angle), a.map_or(0.0, angle) + TAU),
            };
            if e.reversed {
                to = from - (from - to).rem_euclid(TAU);
            } else {
                to = from + (to - from).rem_euclid(TAU);
            }
            if from == to {
                to = from + TAU;
            }
            let at = |k: u32| from + (to - from) * f64::from(k) / 256.0;
            (0..=256).map(|k| center + major * at(k).cos() * x + minor * at(k).sin() * y).collect()
        };
        match e.curve.and_then(|c| self.curves.get(c)) {
            Some(Curve::Circle { center, normal, x, radius }) => turn(*center, *normal, *x, *radius, *radius),
            Some(Curve::Ellipse { center, normal, x, major, minor }) => turn(*center, *normal, *x, *major, *minor),
            Some(Curve::Through(points)) => points.clone(),
            Some(Curve::BSpline(n)) => n.poles.clone(),
            _ => start.into_iter().chain(end).collect(),
        }
    }

    /// Scales the body about `center` by a positive factor per world axis. A uniform scale is exact for every
    /// surface; an uneven one keeps planes, lines and splines exact, turns circles into ellipses and cylinders into
    /// elliptic extrusions, and refuses cones, spheres, tori and surfaces built on others (no exact form for those).
    pub fn scale(&mut self, center: DVec3, factors: DVec3) -> Result<(), &'static str> {
        if !(factors.is_finite() && center.is_finite()) || factors.min_element() <= 0.0 {
            return Err("scale factors must be positive");
        }
        let s = factors.x;
        let uniform = (factors - DVec3::splat(s)).abs().max_element() <= 1e-12 * s;
        let p = |v: DVec3| center + (v - center) * factors;
        let d = |v: DVec3| v * factors;
        // A plane's normal maps by the inverse transpose.
        let n = |v: DVec3| (v / factors).normalize_or_zero();
        // The image of the circle or ellipse with semi-axes `a` along `x` and `b` along `normal × x`: an ellipse
        // whose conjugate semi-diameters are the images of those two, turned to its principal axes (Rytz), the same
        // way round.
        let conic = |normal: DVec3, x: DVec3, a: f64, b: f64| -> (DVec3, DVec3, f64, f64) {
            let (x, y) = (x.normalize_or_zero(), normal.normalize_or_zero().cross(x.normalize_or_zero()));
            let (u, v) = (d(x) * a, d(y) * b);
            let t = 0.5 * (2.0 * u.dot(v)).atan2(u.dot(u) - v.dot(v));
            let (major, minor) = (u * t.cos() + v * t.sin(), v * t.cos() - u * t.sin());
            (u.cross(v).normalize_or_zero(), major.normalize_or_zero(), major.length(), minor.length())
        };
        let mut extra: Vec<Curve> = Vec::new();
        let curves = self.curves.len();
        for surface in &mut self.surfaces {
            *surface = match surface.clone() {
                Surface::Plane { origin, normal, x } => Surface::Plane { origin: p(origin), normal: n(normal), x: d(x) },
                Surface::BSpline(mut b) => {
                    b.poles.iter_mut().for_each(|q| *q = p(*q));
                    Surface::BSpline(b)
                }
                Surface::Extrusion { curve, dir } => Surface::Extrusion { curve, dir: d(dir) },
                Surface::Cylinder { origin, axis, x, radius } if uniform => {
                    Surface::Cylinder { origin: p(origin), axis, x, radius: radius * s }
                }
                Surface::Cylinder { origin, axis, x, radius } => {
                    // The circle through the origin swept along the axis, mapped: an ellipse swept along the image.
                    let (normal, x, major, minor) = conic(axis, x, radius, radius);
                    extra.push(Curve::Ellipse { center: p(origin), normal, x, major, minor });
                    Surface::Extrusion { curve: curves + extra.len() - 1, dir: d(axis) }
                }
                Surface::Cone { origin, axis, x, radius, half_angle } if uniform => {
                    Surface::Cone { origin: p(origin), axis, x, radius: radius * s, half_angle }
                }
                Surface::Sphere { center: c, axis, x, radius } if uniform => Surface::Sphere { center: p(c), axis, x, radius: radius * s },
                Surface::Torus { center: c, axis, x, major, minor } if uniform => {
                    Surface::Torus { center: p(c), axis, x, major: major * s, minor: minor * s }
                }
                Surface::Offset { basis, distance } if uniform => Surface::Offset { basis, distance: distance * s },
                Surface::Revolution { curve, origin, axis } if uniform => Surface::Revolution { curve, origin: p(origin), axis },
                _ => return Err("scaling unevenly needs flat, cylindrical or spline faces here"),
            };
        }
        for c in &mut self.curves {
            *c = match c.clone() {
                Curve::Line { origin, dir } => Curve::Line { origin: p(origin), dir: d(dir) },
                Curve::Circle { center: c, normal, x, radius } if uniform => Curve::Circle { center: p(c), normal, x, radius: radius * s },
                Curve::Circle { center: c, normal, x, radius } => {
                    let (normal, x, major, minor) = conic(normal, x, radius, radius);
                    Curve::Ellipse { center: p(c), normal, x, major, minor }
                }
                Curve::Ellipse { center: c, normal, x, major, minor } => {
                    let (normal, x, major, minor) = conic(normal, x, major, minor);
                    Curve::Ellipse { center: p(c), normal, x, major, minor }
                }
                Curve::BSpline(mut b) => {
                    b.poles.iter_mut().for_each(|q| *q = p(*q));
                    Curve::BSpline(b)
                }
                Curve::Through(pts) => Curve::Through(pts.into_iter().map(p).collect()),
                // A curve in a surface's (u, v) means something else once the surface is scaled: fins drop theirs.
                c @ Curve::OnSurface { .. } => c,
            };
        }
        self.curves.extend(extra);
        for f in &mut self.faces {
            f.loops.iter_mut().flatten().for_each(|fin| fin.pcurve = None);
        }
        self.vertices.iter_mut().for_each(|v| *v = p(*v));
        Ok(())
    }
}

/// Flat `f64` stream used to hand a [`Brep`] across a C ABI. Integers are stored exactly as doubles.
pub mod flat {
    use super::*;

    struct W(Vec<f64>);
    impl W {
        fn n(&mut self, v: usize) {
            self.0.push(v as f64);
        }
        fn f(&mut self, v: f64) {
            self.0.push(v);
        }
        fn b(&mut self, v: bool) {
            self.0.push(if v { 1.0 } else { 0.0 });
        }
        fn v(&mut self, v: DVec3) {
            self.0.extend_from_slice(&[v.x, v.y, v.z]);
        }
        fn opt(&mut self, v: Option<usize>) {
            self.0.push(v.map(|i| i as f64).unwrap_or(-1.0));
        }
        fn knots(&mut self, knots: &[f64], mults: &[u32]) {
            self.n(knots.len());
            knots.iter().for_each(|&k| self.f(k));
            mults.iter().for_each(|&m| self.n(m as usize));
        }
    }

    /// `[kind, n_surfaces, surfaces…, n_curves, curves…, n_vertices, xyz…, n_edges, edges…, n_faces, faces…,
    /// n_shells, shells…]`; see `cpp/shim.cpp` `sk_from_brep` for the reader.
    pub fn encode(b: &Brep) -> Vec<f64> {
        let mut w = W(Vec::new());
        w.n(match b.kind {
            BodyKind::Solid => 0,
            BodyKind::Sheet => 1,
            BodyKind::Wire => 2,
        });
        w.n(b.surfaces.len());
        for s in &b.surfaces {
            match s {
                Surface::Plane { origin, normal, x } => {
                    w.n(0);
                    w.v(*origin);
                    w.v(*normal);
                    w.v(*x);
                }
                Surface::Cylinder { origin, axis, x, radius } => {
                    w.n(1);
                    w.v(*origin);
                    w.v(*axis);
                    w.v(*x);
                    w.f(*radius);
                }
                Surface::Cone { origin, axis, x, radius, half_angle } => {
                    w.n(2);
                    w.v(*origin);
                    w.v(*axis);
                    w.v(*x);
                    w.f(*radius);
                    w.f(*half_angle);
                }
                Surface::Sphere { center, axis, x, radius } => {
                    w.n(3);
                    w.v(*center);
                    w.v(*axis);
                    w.v(*x);
                    w.f(*radius);
                }
                Surface::Torus { center, axis, x, major, minor } => {
                    w.n(4);
                    w.v(*center);
                    w.v(*axis);
                    w.v(*x);
                    w.f(*major);
                    w.f(*minor);
                }
                Surface::BSpline(s) => {
                    w.n(5);
                    w.n(s.u_degree as usize);
                    w.n(s.v_degree as usize);
                    w.n(s.nu);
                    w.n(s.nv);
                    w.b(s.u_periodic);
                    w.b(s.v_periodic);
                    w.b(s.weights.is_some());
                    s.poles.iter().for_each(|p| w.v(*p));
                    if let Some(ws) = &s.weights {
                        ws.iter().for_each(|&x| w.f(x));
                    }
                    w.knots(&s.u_knots, &s.u_mults);
                    w.knots(&s.v_knots, &s.v_mults);
                }
                Surface::Offset { basis, distance } => {
                    w.n(6);
                    w.n(*basis);
                    w.f(*distance);
                }
                Surface::Revolution { curve, origin, axis } => {
                    w.n(7);
                    w.n(*curve);
                    w.v(*origin);
                    w.v(*axis);
                }
                Surface::Extrusion { curve, dir } => {
                    w.n(8);
                    w.n(*curve);
                    w.v(*dir);
                }
            }
        }
        w.n(b.curves.len());
        for c in &b.curves {
            match c {
                Curve::Line { origin, dir } => {
                    w.n(0);
                    w.v(*origin);
                    w.v(*dir);
                }
                Curve::Circle { center, normal, x, radius } => {
                    w.n(1);
                    w.v(*center);
                    w.v(*normal);
                    w.v(*x);
                    w.f(*radius);
                }
                Curve::Ellipse { center, normal, x, major, minor } => {
                    w.n(2);
                    w.v(*center);
                    w.v(*normal);
                    w.v(*x);
                    w.f(*major);
                    w.f(*minor);
                }
                Curve::BSpline(n) => {
                    w.n(3);
                    w.n(n.degree as usize);
                    w.n(n.poles.len());
                    w.b(n.periodic);
                    w.b(n.weights.is_some());
                    n.poles.iter().for_each(|p| w.v(*p));
                    if let Some(ws) = &n.weights {
                        ws.iter().for_each(|&x| w.f(x));
                    }
                    w.knots(&n.knots, &n.mults);
                }
                Curve::Through(points) => {
                    w.n(4);
                    w.n(points.len());
                    points.iter().for_each(|p| w.v(*p));
                }
                Curve::OnSurface { surface, uv } => {
                    w.n(5);
                    w.n(*surface);
                    w.n(uv.degree as usize);
                    w.n(uv.poles.len());
                    w.b(uv.periodic);
                    w.b(uv.weights.is_some());
                    uv.poles.iter().for_each(|p| {
                        w.f(p.x);
                        w.f(p.y);
                    });
                    if let Some(ws) = &uv.weights {
                        ws.iter().for_each(|&x| w.f(x));
                    }
                    w.knots(&uv.knots, &uv.mults);
                }
            }
        }
        w.n(b.vertices.len());
        b.vertices.iter().for_each(|p| w.v(*p));
        w.n(b.edges.len());
        for e in &b.edges {
            w.opt(e.curve);
            w.b(e.reversed);
            w.opt(e.start);
            w.opt(e.end);
            w.f(e.tolerance.unwrap_or(-1.0));
        }
        w.n(b.faces.len());
        for f in &b.faces {
            w.n(f.surface);
            w.b(f.flip);
            w.n(f.loops.len());
            for l in &f.loops {
                w.n(l.len());
                for fin in l {
                    w.n(fin.edge);
                    w.b(fin.forward);
                    w.opt(fin.pcurve);
                }
            }
        }
        w.n(b.shells.len());
        for s in &b.shells {
            w.n(s.len());
            s.iter().for_each(|&f| w.n(f));
        }
        w.0
    }

    struct R<'a> {
        d: &'a [f64],
        at: usize,
    }
    impl R<'_> {
        fn f(&mut self) -> Option<f64> {
            let v = *self.d.get(self.at)?;
            self.at += 1;
            Some(v)
        }
        /// A count or index: finite, non-negative and below `cap`.
        fn n(&mut self, cap: usize) -> Option<usize> {
            let v = self.f()?;
            (v.is_finite() && v >= 0.0 && v < cap as f64).then_some(v as usize)
        }
        fn b(&mut self) -> Option<bool> {
            Some(self.f()? != 0.0)
        }
        fn v(&mut self) -> Option<DVec3> {
            Some(DVec3::new(self.f()?, self.f()?, self.f()?))
        }
        fn opt(&mut self) -> Option<Option<usize>> {
            let v = self.f()?;
            Some((v >= 0.0 && v.is_finite()).then_some(v as usize))
        }
        fn knots(&mut self) -> Option<(Vec<f64>, Vec<u32>)> {
            let n = self.n(CAP)?;
            let k = (0..n).map(|_| self.f()).collect::<Option<Vec<_>>>()?;
            let m = (0..n).map(|_| self.n(1 << 16).map(|m| m as u32)).collect::<Option<Vec<_>>>()?;
            Some((k, m))
        }
        fn many<T>(&mut self, n: usize, mut f: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
            (0..n).map(|_| f(self)).collect()
        }
    }
    const CAP: usize = 1 << 24;

    /// The inverse of [`encode`] (the same layout comes back from `sk_to_brep`). `None` on malformed data.
    pub fn decode(d: &[f64]) -> Option<Brep> {
        let mut r = R { d, at: 0 };
        let kind = match r.n(3)? {
            0 => BodyKind::Solid,
            1 => BodyKind::Sheet,
            _ => BodyKind::Wire,
        };
        let ns = r.n(CAP)?;
        let surfaces = r.many(ns, |r| {
            Some(match r.n(9)? {
                0 => Surface::Plane { origin: r.v()?, normal: r.v()?, x: r.v()? },
                1 => Surface::Cylinder { origin: r.v()?, axis: r.v()?, x: r.v()?, radius: r.f()? },
                2 => Surface::Cone { origin: r.v()?, axis: r.v()?, x: r.v()?, radius: r.f()?, half_angle: r.f()? },
                3 => Surface::Sphere { center: r.v()?, axis: r.v()?, x: r.v()?, radius: r.f()? },
                4 => Surface::Torus { center: r.v()?, axis: r.v()?, x: r.v()?, major: r.f()?, minor: r.f()? },
                5 => {
                    let (u_degree, v_degree) = (r.n(64)? as u32, r.n(64)? as u32);
                    let (nu, nv) = (r.n(CAP)?, r.n(CAP)?);
                    let (u_periodic, v_periodic, rational) = (r.b()?, r.b()?, r.b()?);
                    let count = nu.checked_mul(nv).filter(|&c| c < CAP)?;
                    let poles = r.many(count, |r| r.v())?;
                    let weights = if rational { Some(r.many(count, |r| r.f())?) } else { None };
                    let (u_knots, u_mults) = r.knots()?;
                    let (v_knots, v_mults) = r.knots()?;
                    Surface::BSpline(NurbsSurface {
                        u_degree,
                        v_degree,
                        nu,
                        nv,
                        poles,
                        weights,
                        u_knots,
                        u_mults,
                        v_knots,
                        v_mults,
                        u_periodic,
                        v_periodic,
                    })
                }
                6 => Surface::Offset { basis: r.n(CAP)?, distance: r.f()? },
                7 => Surface::Revolution { curve: r.n(CAP)?, origin: r.v()?, axis: r.v()? },
                _ => Surface::Extrusion { curve: r.n(CAP)?, dir: r.v()? },
            })
        })?;
        let nc = r.n(CAP)?;
        let curves = r.many(nc, |r| {
            Some(match r.n(6)? {
                0 => Curve::Line { origin: r.v()?, dir: r.v()? },
                1 => Curve::Circle { center: r.v()?, normal: r.v()?, x: r.v()?, radius: r.f()? },
                2 => Curve::Ellipse { center: r.v()?, normal: r.v()?, x: r.v()?, major: r.f()?, minor: r.f()? },
                3 => {
                    let degree = r.n(64)? as u32;
                    let n = r.n(CAP)?;
                    let (periodic, rational) = (r.b()?, r.b()?);
                    let poles = r.many(n, |r| r.v())?;
                    let weights = if rational { Some(r.many(n, |r| r.f())?) } else { None };
                    let (knots, mults) = r.knots()?;
                    Curve::BSpline(Nurbs { degree, poles, weights, knots, mults, periodic })
                }
                4 => {
                    let n = r.n(CAP)?;
                    Curve::Through(r.many(n, |r| r.v())?)
                }
                _ => {
                    let surface = r.n(CAP)?;
                    let degree = r.n(64)? as u32;
                    let n = r.n(CAP)?;
                    let (periodic, rational) = (r.b()?, r.b()?);
                    let poles = r.many(n, |r| Some(DVec2::new(r.f()?, r.f()?)))?;
                    let weights = if rational { Some(r.many(n, |r| r.f())?) } else { None };
                    let (knots, mults) = r.knots()?;
                    Curve::OnSurface { surface, uv: Nurbs { degree, poles, weights, knots, mults, periodic } }
                }
            })
        })?;
        let nv = r.n(CAP)?;
        let vertices = r.many(nv, |r| r.v())?;
        let ne = r.n(CAP)?;
        let edges = r.many(ne, |r| {
            let (curve, reversed, start, end) = (r.opt()?, r.b()?, r.opt()?, r.opt()?);
            let tol = r.f()?;
            Some(Edge { curve, reversed, start, end, tolerance: (tol >= 0.0).then_some(tol) })
        })?;
        let nf = r.n(CAP)?;
        let faces = r.many(nf, |r| {
            let (surface, flip) = (r.n(CAP)?, r.b()?);
            let nl = r.n(CAP)?;
            let loops = r.many(nl, |r| {
                let n = r.n(CAP)?;
                r.many(n, |r| Some(Fin { edge: r.n(CAP)?, forward: r.b()?, pcurve: r.opt()? }))
            })?;
            Some(Face { surface, flip, loops, color: None })
        })?;
        let nsh = r.n(CAP)?;
        let shells = r.many(nsh, |r| {
            let n = r.n(CAP)?;
            r.many(n, |r| r.n(CAP))
        })?;
        Some(Brep { kind, surfaces, curves, vertices, edges, faces, shells })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_about_one_axis_start_at_the_same_angle() {
        let tube = |start: DVec3, radius: f64| Surface::Cylinder { origin: DVec3::ZERO, axis: DVec3::Z, x: start, radius };
        let ring = |start: DVec3, z: f64| Curve::Circle { center: DVec3::Z * z, normal: DVec3::Z, x: start, radius: 1.0 };
        let whole = |c: usize| Edge { curve: Some(c), reversed: false, start: None, end: None, tolerance: None };
        let band = |surface: usize, a: usize, b: usize| Face {
            surface,
            flip: false,
            loops: [a, b].map(|edge| vec![Fin { edge, forward: edge == a, pcurve: None }]).to_vec(),
            color: None,
        };
        let diagonal = DVec3::new(0.6, 0.8, 0.0);
        let mut b = Brep {
            kind: BodyKind::Sheet,
            surfaces: vec![tube(DVec3::X, 1.0), tube(diagonal, 1.0), tube(-DVec3::Y, 2.0)],
            curves: vec![ring(DVec3::Y, 0.0), ring(-DVec3::X, 1.0), ring(diagonal, 2.0)],
            edges: (0..3).map(whole).collect(),
            faces: vec![band(0, 0, 1), band(1, 1, 2)],
            shells: vec![vec![0, 1]],
            ..Brep::default()
        };
        let x = |b: &Brep, i: usize| match b.surfaces[i] {
            Surface::Cylinder { x, .. } => x,
            _ => unreachable!(),
        };
        let rim = |b: &Brep, i: usize| match b.curves[i] {
            Curve::Circle { x, .. } => x,
            _ => unreachable!(),
        };
        let given = b.clone();
        b.align_seams();
        for i in 0..2 {
            assert!(x(&b, i).distance(DVec3::X) < 1e-12);
        }
        for i in 0..3 {
            assert!(rim(&b, i).distance(DVec3::X) < 1e-12);
        }
        // A surface no face is on stays as it was.
        assert_eq!(x(&b, 2), -DVec3::Y);
        // With a corner on a rim, everything lines up with the corner, and that rim keeps its curve.
        let mut b = given;
        b.vertices.push(DVec3::new(0.0, -1.0, 1.0));
        (b.edges[1].start, b.edges[1].end) = (Some(0), Some(0));
        b.align_seams();
        assert!(x(&b, 0).distance(-DVec3::Y) < 1e-12 && x(&b, 1).distance(-DVec3::Y) < 1e-12);
        assert_eq!(rim(&b, 1), -DVec3::X);
    }

    #[test]
    fn flat_round_trip() {
        let b = Brep {
            kind: BodyKind::Solid,
            surfaces: vec![Surface::Plane { origin: DVec3::ZERO, normal: DVec3::Z, x: DVec3::X }],
            curves: vec![
                Curve::Line { origin: DVec3::ZERO, dir: DVec3::X },
                Curve::BSpline(Nurbs {
                    degree: 2,
                    poles: vec![DVec3::ZERO, DVec3::X, DVec3::Y],
                    weights: Some(vec![1.0, 0.5, 1.0]),
                    knots: vec![0.0, 1.0],
                    mults: vec![3, 3],
                    periodic: false,
                }),
            ],
            vertices: vec![DVec3::ZERO, DVec3::X],
            edges: vec![Edge { curve: Some(0), reversed: false, start: Some(0), end: Some(1), tolerance: None }],
            faces: vec![Face { surface: 0, flip: true, loops: vec![vec![Fin { edge: 0, forward: true, pcurve: None }]], color: None }],
            shells: vec![vec![0]],
        };
        assert_eq!(flat::decode(&flat::encode(&b)), Some(b));
        assert_eq!(flat::decode(&[0.0, 5.0]), None);
    }

    #[test]
    fn a_sphere_turns_away_from_an_edge_over_its_pole() {
        // A cap of a sphere whose rim runs over the pole, and half of it, from pole to pole.
        let cap = |corners: &[DVec3]| Brep {
            surfaces: vec![Surface::Sphere { center: DVec3::ZERO, axis: DVec3::Z, x: DVec3::X, radius: 5.0 }],
            curves: vec![Curve::Circle { center: DVec3::ZERO, normal: DVec3::Y, x: DVec3::X, radius: 5.0 }],
            vertices: corners.to_vec(),
            edges: vec![Edge {
                curve: Some(0),
                reversed: false,
                start: corners.first().map(|_| 0),
                end: corners.get(1).map(|_| 1),
                tolerance: None,
            }],
            faces: vec![Face { surface: 0, flip: false, loops: vec![vec![Fin { edge: 0, forward: true, pcurve: None }]], color: None }],
            shells: vec![vec![0]],
            ..Default::default()
        };
        let axis = |b: &Brep| match b.surfaces[0] {
            Surface::Sphere { axis, x, .. } => {
                assert!(axis.is_normalized() && x.dot(axis).abs() < 1e-12);
                axis
            }
            _ => panic!(),
        };
        let mut over = cap(&[]);
        over.clear_poles();
        assert!(axis(&over).y.abs() > 0.5, "well off the rim's plane: {:?}", axis(&over));
        let mut corner = cap(&[DVec3::Z * 5.0, DVec3::Z * -5.0]);
        corner.clear_poles();
        assert_eq!(axis(&corner), DVec3::Z, "an edge that ends at the pole is fine");
        // With a curve in its (u, v), the sphere stays.
        let mut held = cap(&[]);
        let uv = Nurbs {
            degree: 1,
            poles: vec![DVec2::ZERO, DVec2::X],
            weights: None,
            knots: vec![0.0, 1.0],
            mults: vec![2, 2],
            periodic: false,
        };
        held.curves.push(Curve::OnSurface { surface: 0, uv });
        held.clear_poles();
        assert_eq!(axis(&held), DVec3::Z);
    }
}
