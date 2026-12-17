//! Bodies out of a parsed transmit file, as kernel-neutral B-reps in millimeters.

use std::collections::HashMap;

use shapecraft_kernel::brep::{BodyKind, Brep, Curve, Edge, Face, Fin, Nurbs, NurbsSurface, Surface};
use shapecraft_kernel::{DMat3, DVec2, DVec3, nurbs};

use crate::blend::{self, Support};
use crate::read::{Node, Val, XtFile};
use crate::{Error, Result};

/// Parasolid lengths are meters.
pub const MM: f64 = 1000.0;

/// One body of the file with what the file says about it.
#[derive(Clone, Debug)]
pub struct Body {
    /// Index of the BODY node.
    pub node: u32,
    pub brep: Brep,
    pub name: Option<String>,
    pub color: Option<[f32; 3]>,
    /// Every attribute on the body: definition name → values (strings, numbers).
    pub attributes: Vec<Attribute>,
    /// Each face's node id, in the order of `brep.faces`: what the file's own records call the face by.
    pub face_ids: Vec<i64>,
    /// The triangles of faces that lie on a MESH surface (a facet body: an imported STL Shapr3D kept as a mesh).
    pub mesh: Option<Mesh>,
    /// Face node id → the material instance set on it (`SHAPR/MATERIAL_INSTANCE_ID`), where one is.
    pub face_materials: std::collections::BTreeMap<i64, i64>,
    /// The see-through amount on each face (`SDL/TYSA_TRANSLUCENCY`, 0 opaque … 1 invisible), in `brep.faces` order.
    pub face_translucency: Vec<Option<f64>>,
}

/// Triangles in millimeters; corners index `points`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub points: Vec<DVec3>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub definition: String,
    pub values: Vec<AttrValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttrValue {
    Ints(Vec<i64>),
    Reals(Vec<f64>),
    Text(String),
    Vectors(Vec<[f64; 3]>),
    Other,
}

const BODY: u16 = 12;

/// Every BODY node in the file, in file order.
pub fn bodies(f: &XtFile) -> Result<Vec<Body>> {
    f.nodes.iter().filter(|n| n.ty == BODY).map(|n| body(f, n, false)).collect()
}

/// The corners of the file's first body (mm), without building its surfaces and curves: what sizing it takes, in a
/// small part of the time.
pub fn first_corners(f: &XtFile) -> Result<Vec<DVec3>> {
    let n = f.nodes.iter().find(|n| n.ty == BODY).ok_or_else(|| bad("no body"))?;
    Ok(body(f, n, true)?.brep.vertices)
}

struct Cx<'a> {
    f: &'a XtFile,
    b: Brep,
    surfaces: HashMap<u32, (usize, bool)>,
    /// The rolling-ball blends among the built surfaces.
    balls: blend::Balls,
    curves: HashMap<u32, (usize, bool)>,
    vertices: HashMap<u32, usize>,
    edges: HashMap<u32, usize>,
    /// Surface node → the corner points (mm) of the faces lying on it, worked out when a blend first asks.
    corners: Option<HashMap<u32, Vec<DVec3>>>,
    /// Corners only: surfaces and curves are left out (every one stands for the first).
    bare: bool,
}

fn bad(msg: impl Into<String>) -> Error {
    Error::Bad(msg.into())
}

/// Which way the file's cone v runs against the side of the cone we build (see `uv_map`). Not yet confirmed on
/// data: the reference's formula and what we measured of cone axes disagree.
const CONE_V_SIGN: f64 = 1.0;

/// (u, v) in a file's surface parametrization → (u, v) in ours: optionally swapped, then scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
struct UvMap {
    swap: bool,
    scale: DVec2,
}

impl UvMap {
    const IDENTITY: UvMap = UvMap { swap: false, scale: DVec2::ONE };
    fn apply(&self, p: DVec2) -> DVec2 {
        let p = if self.swap { DVec2::new(p.y, p.x) } else { p };
        p * self.scale
    }
}

impl<'a> Cx<'a> {
    fn node(&self, p: u32) -> Option<&'a Node> {
        if p == 0 { None } else { self.f.node(p) }
    }
    fn get(&self, n: &'a Node, field: &str) -> Option<&'a Val> {
        self.f.field(n, field)
    }
    fn ptr(&self, n: &Node, field: &str) -> u32 {
        self.f.field(n, field).map(Val::ptr).unwrap_or(0)
    }
    fn vec(&self, n: &Node, field: &str) -> Result<DVec3> {
        let v = self
            .f
            .field(n, field)
            .and_then(Val::vec3)
            .ok_or_else(|| bad(format!("{} #{} has no {field}", self.f.type_name(n.ty), n.index)))?;
        Ok(DVec3::from_array(v))
    }
    fn real(&self, n: &Node, field: &str) -> Result<f64> {
        self.f.field(n, field).and_then(Val::real).ok_or_else(|| bad(format!("{} #{} has no {field}", self.f.type_name(n.ty), n.index)))
    }
    fn minus(&self, n: &Node, field: &str) -> bool {
        self.f.field(n, field).and_then(Val::char) == Some(b'-')
    }

    /// The corner points of every face on surface `p` (each vertex its loops pass).
    fn face_corners(&mut self, p: u32) -> Vec<DVec3> {
        if self.corners.is_none() {
            let mut map: HashMap<u32, Vec<DVec3>> = HashMap::new();
            for face in self.f.nodes.iter().filter(|n| self.f.type_name(n.ty) == "FACE") {
                let sp = self.ptr(face, "surface");
                if sp == 0 {
                    continue;
                }
                let mut lp = self.ptr(face, "loop");
                let mut guard = 0usize;
                while let Some(l) = self.node(lp) {
                    let first = self.ptr(l, "fin");
                    let mut fp = first;
                    while let Some(fin) = self.node(fp) {
                        let point = self.node(self.ptr(fin, "vertex")).and_then(|v| self.node(self.ptr(v, "point")));
                        if let Some(at) = point.and_then(|pt| self.vec(pt, "pvec").ok()) {
                            map.entry(sp).or_default().push(at * MM);
                        }
                        fp = self.ptr(fin, "forward");
                        guard += 1;
                        if fp == first || guard > 1 << 22 {
                            break;
                        }
                    }
                    lp = self.ptr(l, "next");
                    guard += 1;
                    if guard > 1 << 22 {
                        break;
                    }
                }
            }
            self.corners = Some(map);
        }
        self.corners.as_ref().and_then(|m| m.get(&p)).cloned().unwrap_or_default()
    }

    /// The middles of the arcs that bound the faces on surface `p`. Two fillets that go halfway round the same pipe have
    /// the same corners; these tell which half each has.
    fn arc_middles(&mut self, p: u32) -> Vec<DVec3> {
        let mut edges: Vec<u32> = Vec::new();
        for face in self.f.nodes.iter().filter(|n| self.f.type_name(n.ty) == "FACE" && self.ptr(n, "surface") == p) {
            let mut lp = self.ptr(face, "loop");
            for _ in 0..1 << 16 {
                let Some(l) = self.node(lp) else { break };
                let first = self.ptr(l, "fin");
                let mut fp = first;
                for _ in 0..1 << 16 {
                    let Some(fin) = self.node(fp) else { break };
                    edges.push(self.ptr(fin, "edge"));
                    fp = self.ptr(fin, "forward");
                    if fp == first {
                        break;
                    }
                }
                lp = self.ptr(l, "next");
            }
        }
        edges.into_iter().filter_map(|e| self.arc_middle(e)).collect()
    }

    fn arc_middle(&mut self, edge: u32) -> Option<DVec3> {
        let n = self.node(edge)?;
        let cp = self.ptr(n, "curve");
        if !matches!(self.node(cp).map(|c| self.f.type_name(c.ty)), Some("CIRCLE" | "ELLIPSE")) {
            return None;
        }
        let fins = self.edge_fins(n);
        let at = |minus: bool| {
            let fin = fins.iter().find(|f| self.minus(f, "sense") == minus)?;
            let point = self.node(self.ptr(self.node(self.ptr(fin, "vertex"))?, "point"))?;
            self.vec(point, "pvec").ok().map(|p| p * MM)
        };
        let (start, end) = (at(true)?, at(false)?);
        let (curve, reversed) = self.curve(cp).ok()?;
        let (center, normal, x, major, minor) = match self.b.curves.get(curve)? {
            Curve::Circle { center, normal, x, radius } => (*center, *normal, *x, *radius, *radius),
            Curve::Ellipse { center, normal, x, major, minor } => (*center, *normal, *x, *major, *minor),
            _ => return None,
        };
        let y = normal.cross(x);
        let angle = |p: DVec3| ((p - center).dot(y) / minor).atan2((p - center).dot(x) / major);
        let (from, to) = if reversed { (angle(end), angle(start)) } else { (angle(start), angle(end)) };
        let (sin, cos) = (from + (to - from).rem_euclid(std::f64::consts::TAU) / 2.0).sin_cos();
        Some(center + major * cos * x + minor * sin * y)
    }

    /// Surface index in the B-rep and whether its natural normal points opposite the file's.
    fn surface(&mut self, p: u32) -> Result<(usize, bool)> {
        if self.bare {
            return Ok((0, false));
        }
        if let Some(&s) = self.surfaces.get(&p) {
            return Ok(s);
        }
        let n = self.node(p).ok_or_else(|| bad(format!("missing surface #{p}")))?;
        let name = self.f.type_name(n.ty).to_string();
        let (s, flip) = match name.as_str() {
            "PLANE" => {
                (Surface::Plane { origin: self.vec(n, "pvec")? * MM, normal: self.vec(n, "normal")?, x: self.vec(n, "x_axis")? }, false)
            }
            "CYLINDER" => (
                Surface::Cylinder {
                    origin: self.vec(n, "pvec")? * MM,
                    axis: self.vec(n, "axis")?,
                    x: self.vec(n, "x_axis")?,
                    radius: self.real(n, "radius")? * MM,
                },
                false,
            ),
            "CONE" => {
                // Measured on a Shapr3D chamfer (m1): the radius grows ALONG the axis and the natural normal points
                // out, like OCCT's cone. (The reference's formula reads "P - vA"; the data says otherwise.)
                let a = self.real(n, "sin_half_angle")?.atan2(self.real(n, "cos_half_angle")?);
                (
                    Surface::Cone {
                        origin: self.vec(n, "pvec")? * MM,
                        axis: self.vec(n, "axis")?,
                        x: self.vec(n, "x_axis")?,
                        radius: self.real(n, "radius")? * MM,
                        half_angle: a,
                    },
                    false,
                )
            }
            "SPHERE" => (
                Surface::Sphere {
                    center: self.vec(n, "centre")? * MM,
                    axis: self.vec(n, "axis")?,
                    x: self.vec(n, "x_axis")?,
                    radius: self.real(n, "radius")? * MM,
                },
                false,
            ),
            "TORUS" => (
                Surface::Torus {
                    center: self.vec(n, "centre")? * MM,
                    axis: self.vec(n, "axis")?,
                    x: self.vec(n, "x_axis")?,
                    major: self.real(n, "major_radius")? * MM,
                    minor: self.real(n, "minor_radius")? * MM,
                },
                false,
            ),
            "B_SURFACE" => (Surface::BSpline(self.nurbs_surface(self.ptr(n, "nurbs"))?), false),
            "OFFSET_SURF" => {
                let (basis, bflip) = self.surface(self.ptr(n, "surface"))?;
                let basis_node = self.node(self.ptr(n, "surface"));
                let sense = if basis_node.is_some_and(|b| self.minus(b, "sense")) { -1.0 } else { 1.0 };
                let along = if bflip { -1.0 } else { 1.0 };
                (Surface::Offset { basis, distance: self.real(n, "offset")? * MM * sense * along }, bflip)
            }
            "SWEPT_SURF" => {
                let (curve, _) = self.curve(self.ptr(n, "section"))?;
                (Surface::Extrusion { curve, dir: self.vec(n, "sweep")? }, false)
            }
            "SPUN_SURF" => {
                // u runs along the profile and v around the axis; OCCT swaps them, so the normal flips.
                let (curve, _) = self.curve(self.ptr(n, "profile"))?;
                (Surface::Revolution { curve, origin: self.vec(n, "base")? * MM, axis: self.vec(n, "axis")? }, true)
            }
            "BLENDED_EDGE" if matches!(self.get(n, "blend_type").and_then(Val::char), Some(b'R' | b'E')) => {
                // u follows the spine's own parameter and v runs from the first support to the second (the other
                // way when the spine's sense is negative), so the natural normal flips with the spine.
                let supports = self.blend_supports(n)?;
                let (spine, reversed) = self.curve(self.ptr(n, "spine"))?;
                let centers = match &self.b.curves[spine] {
                    Curve::Through(pts) => pts.clone(),
                    Curve::Circle { center, normal, x, radius } => {
                        let (x, y) = (x.normalize_or_zero(), normal.normalize_or_zero().cross(x.normalize_or_zero()));
                        (0..=48)
                            .map(|k| {
                                let (s, c) = (std::f64::consts::TAU * k as f64 / 48.0).sin_cos();
                                *center + *radius * (c * x + s * y)
                            })
                            .collect()
                    }
                    Curve::Ellipse { center, normal, x, major, minor } => {
                        let (x, y) = (x.normalize_or_zero(), normal.normalize_or_zero().cross(x.normalize_or_zero()));
                        (0..=64)
                            .map(|k| {
                                let (s, c) = (std::f64::consts::TAU * k as f64 / 64.0).sin_cos();
                                *center + *major * c * x + *minor * s * y
                            })
                            .collect()
                    }
                    _ => return Err(bad(format!("blend #{p} has a spine we can't follow yet"))),
                };
                let mut near = self.face_corners(p);
                near.extend(self.arc_middles(p));
                let surfaces = blend::Set { list: &self.b.surfaces, balls: &self.balls };
                let s = blend::rolling_ball(surfaces, supports, &centers, &near).map_err(|e| bad(format!("blend #{p}: {e}")))?;
                if let Some(side) = blend::ball_side(surfaces, supports, &s) {
                    self.balls.insert(self.b.surfaces.len(), (supports, side));
                }
                (Surface::BSpline(s), !reversed)
            }
            "BLENDED_EDGE" => {
                let t = self.get(n, "blend_type").and_then(Val::char).map(char::from).unwrap_or('?');
                return Err(bad(format!("blend type {t} (#{p}) is not supported yet")));
            }
            other => return Err(bad(format!("surface type {other} (#{p}) is not supported yet"))),
        };
        let i = self.b.surfaces.len();
        self.b.surfaces.push(s);
        self.surfaces.insert(p, (i, flip));
        Ok((i, flip))
    }

    /// Distinct knots and their multiplicities. `count` is the NURBS node's own count (`n_knots`): the arrays
    /// can be longer than that, padded with unset knots and zero multiplicities (seen in real Shapr3D files).
    fn knots(&self, mult: u32, knots: u32, count: Option<usize>) -> Result<(Vec<f64>, Vec<u32>)> {
        let mut ks = match self.node(knots).and_then(|n| n.fields.first()) {
            Some(Val::Arr(a)) => a.iter().map(Val::real).collect::<Vec<_>>(),
            _ => return Err(bad("b-spline without knots")),
        };
        let mut ms = match self.node(mult).and_then(|n| n.fields.first()) {
            Some(Val::Arr(a)) => a.iter().map(Val::int).collect::<Vec<_>>(),
            _ => return Err(bad("b-spline without multiplicities")),
        };
        // Without a usable count, the padding is the run of unset knots / zero multiplicities at the end.
        let n = count.filter(|&n| n > 0 && n <= ks.len() && n <= ms.len()).unwrap_or_else(|| {
            let real = ks.iter().take_while(|k| k.is_some()).count();
            let used = ms.iter().take_while(|m| m.is_some_and(|m| m > 0)).count();
            real.min(used)
        });
        ks.truncate(n);
        ms.truncate(n);
        let ks = ks.into_iter().map(|k| k.ok_or_else(|| bad("b-spline knot unset"))).collect::<Result<Vec<_>>>()?;
        let ms = ms
            .into_iter()
            .map(|m| m.filter(|m| (1..=64).contains(m)).map(|m| m as u32).ok_or_else(|| bad("b-spline knot multiplicity out of range")))
            .collect::<Result<Vec<_>>>()?;
        if ks.len() < 2 {
            return Err(bad("b-spline with fewer than two knots"));
        }
        if ks.windows(2).any(|w| w[1] < w[0]) {
            return Err(bad("b-spline knots out of order"));
        }
        Ok((ks, ms))
    }

    /// Control vertices as (cartesian point, weight) pairs; `dim` 3/4 in space, 2/3 in a surface's (u, v).
    fn vertices(&self, p: u32, dim: usize, rational: bool, count: usize) -> Result<Vec<(Vec<f64>, f64)>> {
        let mut raw = match self.node(p).and_then(|n| n.fields.first()) {
            Some(Val::Arr(a)) => a.iter().map(|v| v.real().unwrap_or(0.0)).collect::<Vec<_>>(),
            _ => return Err(bad("b-spline without vertices")),
        };
        // Like the knots, the array may run past the node's own count.
        if count > 0 && count.saturating_mul(dim) <= raw.len() {
            raw.truncate(count * dim);
        }
        if dim == 0 || !raw.len().is_multiple_of(dim) {
            return Err(bad("b-spline vertex count"));
        }
        Ok(raw
            .chunks(dim)
            .map(|c| {
                if rational {
                    let w = c[dim - 1];
                    let w = if w.abs() < 1e-300 { 1.0 } else { w };
                    (c[..dim - 1].iter().map(|x| x / w).collect(), w)
                } else {
                    (c.to_vec(), 1.0)
                }
            })
            .collect())
    }

    fn nurbs_surface(&self, p: u32) -> Result<NurbsSurface> {
        let clamped = |m: &[u32], degree: usize| m.first().zip(m.last()).is_some_and(|(a, b)| *a as usize > degree && *b as usize > degree);
        let n = self.node(p).ok_or_else(|| bad("b-surface without NURBS data"))?;
        let int = |f: &str| self.get(n, f).and_then(Val::int).unwrap_or(0).max(0) as usize;
        let flag = |f: &str| self.get(n, f).and_then(Val::bool).unwrap_or(false);
        let rational = flag("rational");
        let (nu, nv, dim) = (int("n_u_vertices"), int("n_v_vertices"), int("vertex_dim"));
        let verts = self.vertices(self.ptr(n, "bspline_vertices"), dim, rational, nu * nv)?;
        if verts.len() != nu * nv {
            return Err(bad(format!("b-surface has {} vertices, expected {nu}×{nv}", verts.len())));
        }
        let count = |f: &str| self.get(n, f).and_then(Val::int).and_then(|c| usize::try_from(c).ok());
        let (u_knots, u_mults) = self.knots(self.ptr(n, "u_knot_mult"), self.ptr(n, "u_knots"), count("n_u_knots"))?;
        let (v_knots, v_mults) = self.knots(self.ptr(n, "v_knot_mult"), self.ptr(n, "v_knots"), count("n_v_knots"))?;
        let poles = verts.iter().map(|(c, _)| DVec3::new(c[0], c[1], c.get(2).copied().unwrap_or(0.0)) * MM).collect();
        let weights = rational.then(|| verts.iter().map(|(_, w)| *w).collect());
        let u_periodic = flag("u_periodic") && clamped(&u_mults, int("u_degree"));
        let v_periodic = flag("v_periodic") && clamped(&v_mults, int("v_degree"));
        Ok(NurbsSurface {
            u_degree: int("u_degree") as u32,
            v_degree: int("v_degree") as u32,
            nu,
            nv,
            poles,
            weights,
            u_knots,
            u_mults,
            v_knots,
            v_mults,
            // The full knot vectors are stored, so the open form gives the same surface. Only a surface the file
            // calls periodic yet stores clamped keeps the flag: the kernel builds it from its clamped knots and closes
            // it, so a face from one rim to the surface's pole gets its seam (a revolved dome).
            u_periodic,
            v_periodic,
        })
    }

    fn nurbs_curve(&self, p: u32) -> Result<(Nurbs<Vec<f64>>, usize)> {
        let n = self.node(p).ok_or_else(|| bad("b-curve without NURBS data"))?;
        let int = |f: &str| self.get(n, f).and_then(Val::int).unwrap_or(0).max(0) as usize;
        let rational = self.get(n, "rational").and_then(Val::bool).unwrap_or(false);
        let dim = int("vertex_dim");
        let verts = self.vertices(self.ptr(n, "bspline_vertices"), dim, rational, int("n_vertices"))?;
        let count = self.get(n, "n_knots").and_then(Val::int).and_then(|c| usize::try_from(c).ok());
        let (knots, mults) = self.knots(self.ptr(n, "knot_mult"), self.ptr(n, "knots"), count)?;
        let weights = rational.then(|| verts.iter().map(|(_, w)| *w).collect());
        let poles = verts.into_iter().map(|(c, _)| c).collect();
        Ok((Nurbs { degree: int("degree") as u32, poles, weights, knots, mults, periodic: false }, if rational { dim - 1 } else { dim }))
    }

    /// Curve index and whether the file's curve runs against its natural direction.
    fn curve(&mut self, p: u32) -> Result<(usize, bool)> {
        if self.bare {
            return Ok((0, false));
        }
        if let Some(&c) = self.curves.get(&p) {
            return Ok(c);
        }
        let n = self.node(p).ok_or_else(|| bad(format!("missing curve #{p}")))?;
        let name = self.f.type_name(n.ty).to_string();
        let reversed = self.minus(n, "sense");
        let c = match name.as_str() {
            "LINE" => Curve::Line { origin: self.vec(n, "pvec")? * MM, dir: self.vec(n, "direction")? },
            "CIRCLE" => Curve::Circle {
                center: self.vec(n, "centre")? * MM,
                normal: self.vec(n, "normal")?,
                x: self.vec(n, "x_axis")?,
                radius: self.real(n, "radius")? * MM,
            },
            "ELLIPSE" => Curve::Ellipse {
                center: self.vec(n, "centre")? * MM,
                normal: self.vec(n, "normal")?,
                x: self.vec(n, "x_axis")?,
                major: self.real(n, "major_radius")? * MM,
                minor: self.real(n, "minor_radius")? * MM,
            },
            "B_CURVE" => {
                let (nb, dim) = self.nurbs_curve(self.ptr(n, "nurbs"))?;
                if dim != 3 {
                    return Err(bad("b-curve in space must be 3D"));
                }
                Curve::BSpline(Nurbs {
                    degree: nb.degree,
                    poles: nb.poles.iter().map(|c| DVec3::new(c[0], c[1], c[2]) * MM).collect(),
                    weights: nb.weights,
                    knots: nb.knots,
                    mults: nb.mults,
                    periodic: false,
                })
            }
            "TRIMMED_CURVE" => {
                // The edge's vertices trim it; keep the basis curve (with this curve's sense on top).
                let (c, r) = self.curve(self.ptr(n, "basis_curve"))?;
                let out = (c, r != reversed);
                self.curves.insert(p, out);
                return Ok(out);
            }
            "SP_CURVE" => {
                if self.on_blend(p) {
                    Curve::Through(self.curve_on_blend(n)?)
                } else {
                    let (surface, _) = self.surface(self.ptr(n, "surface"))?;
                    let map = self.uv_map(self.ptr(n, "surface")).ok_or_else(|| bad(format!("SP-curve #{p} on a surface we can't map")))?;
                    let (nb, dim) = self.nurbs_curve(self.node(self.ptr(n, "b_curve")).map(|b| self.ptr(b, "nurbs")).unwrap_or(0))?;
                    if dim != 2 {
                        return Err(bad("SP-curve must be 2D"));
                    }
                    Curve::OnSurface {
                        surface,
                        uv: Nurbs {
                            degree: nb.degree,
                            // An affine map of the poles is the same map of the curve.
                            poles: nb.poles.iter().map(|c| map.apply(DVec2::new(c[0], c[1]))).collect(),
                            weights: nb.weights,
                            knots: nb.knots,
                            mults: nb.mults,
                            periodic: false,
                        },
                    }
                }
            }
            "INTERSECTION" => {
                let chart = self.node(self.ptr(n, "chart")).ok_or_else(|| bad("intersection without a chart"))?;
                let pts = match self.get(chart, "hvec") {
                    Some(Val::Arr(a)) => a
                        .iter()
                        .filter_map(|h| match h {
                            Val::Reals(r) if r.len() >= 3 => Some(DVec3::new(r[0], r[1], r[2]) * MM),
                            _ => None,
                        })
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                if pts.len() < 2 {
                    return Err(bad("intersection curve with fewer than two points"));
                }
                // The chart is coarse; put dense points on the exact curve where both surfaces have a closed form.
                Curve::Through(self.exact_intersection(n, &pts)?.unwrap_or(pts))
            }
            other => return Err(bad(format!("curve type {other} (#{p}) is not supported yet"))),
        };
        let i = self.b.curves.len();
        self.b.curves.push(c);
        self.curves.insert(p, (i, reversed));
        Ok((i, reversed))
    }

    /// The surface an SP-curve lies on, through a trimmed curve.
    fn under(&self, c: u32) -> Option<&'a Node> {
        let mut n = self.node(c);
        for _ in 0..4 {
            match n {
                Some(x) if self.f.type_name(x.ty) == "TRIMMED_CURVE" => n = self.node(self.ptr(x, "basis_curve")),
                _ => break,
            }
        }
        n.filter(|x| self.f.type_name(x.ty) == "SP_CURVE").and_then(|x| self.node(self.ptr(x, "surface")))
    }

    fn on_blend(&self, c: u32) -> bool {
        self.under(c).is_some_and(|s| self.f.type_name(s.ty) == "BLENDED_EDGE")
    }

    /// Points along an SP-curve on a rolling-ball blend.
    fn curve_on_blend(&mut self, n: &Node) -> Result<Vec<DVec3>> {
        let blend = self.node(self.ptr(n, "surface")).ok_or_else(|| bad("SP-curve without a surface"))?;
        let spine = self.node(self.ptr(blend, "spine")).filter(|s| self.f.type_name(s.ty) == "INTERSECTION");
        let chart = spine.and_then(|s| self.node(self.ptr(s, "chart"))).ok_or_else(|| bad("curve on a blend whose spine has no chart"))?;
        let centers: Vec<DVec3> = match self.get(chart, "hvec") {
            Some(Val::Arr(a)) => a
                .iter()
                .filter_map(|h| match h {
                    Val::Reals(r) if r.len() >= 3 => Some(DVec3::new(r[0], r[1], r[2]) * MM),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let (base, scale) = (self.real(chart, "base_parameter")? * MM, self.real(chart, "base_scale")?);
        let supports = self.blend_supports(blend)?;
        let (uv, dim) = self.nurbs_curve(self.node(self.ptr(n, "b_curve")).map(|b| self.ptr(b, "nurbs")).unwrap_or(0))?;
        if dim != 2 {
            return Err(bad("SP-curve must be 2D"));
        }
        let surfaces = blend::Set { list: &self.b.surfaces, balls: &self.balls };
        let path = blend::Path::new(surfaces, supports, &centers, base, scale)
            .ok_or_else(|| bad("blend's spine has no parameter we can follow"))?;
        // v runs from the second support to the first, the other way where the spine is turned round (measured: the ends
        // then meet the edges' corners).
        let turned = spine.is_some_and(|s| self.minus(s, "sense"));
        let full = nurbs::expand(&uv.knots, &uv.mults);
        let (from, to) = (uv.knots.first().copied().unwrap_or(0.0), uv.knots.last().copied().unwrap_or(1.0));
        let pieces = 24.max(uv.poles.len() * 4).min(400);
        let points: Option<Vec<DVec3>> = (0..=pieces)
            .map(|k| {
                let basis = nurbs::basis_all(&full, uv.degree as usize, from + (to - from) * k as f64 / pieces as f64);
                let (mut at, mut w) = (DVec2::ZERO, 0.0);
                for (i, (b, pole)) in basis.iter().zip(&uv.poles).enumerate() {
                    let b = b * uv.weights.as_ref().map_or(1.0, |w| w.get(i).copied().unwrap_or(1.0));
                    at += b * DVec2::new(*pole.first()?, *pole.get(1)?);
                    w += b;
                }
                let at = at / w;
                path.point(at.x * MM, if turned { at.y } else { 1.0 - at.y })
            })
            .collect();
        points.ok_or_else(|| bad("curve on a blend leaves it"))
    }

    /// A fin's own SP-curve (a tolerant edge's fins carry one each) when it lies in the face's surface.
    fn fin_pcurve(&mut self, c: u32, surface: usize) -> Option<usize> {
        if c == 0 {
            return None;
        }
        let (i, _) = self.curve(c).ok()?;
        matches!(self.b.curves.get(i), Some(Curve::OnSurface { surface: s, .. }) if *s == surface).then_some(i)
    }

    /// How hard projecting onto the surface under an SP-curve (through a trimmed curve) is, lowest first sorted
    /// last: planes 0, other elementary surfaces 1, anything else 2 (returned negated for an ascending sort).
    fn projection_cost(&self, c: u32) -> i32 {
        -match self.under(c).map(|s| self.f.type_name(s.ty)) {
            Some("PLANE") => 0,
            Some("CYLINDER" | "CONE" | "SPHERE" | "TORUS") => 1,
            _ => 2,
        }
    }

    /// How a surface's (u, v) in the file maps onto the (u, v) of the surface we build from it; None where the
    /// two parametrizations aren't related simply (blends we approximate).
    fn uv_map(&self, p: u32) -> Option<UvMap> {
        let n = self.node(p)?;
        let curve_scale = |c: u32| -> Option<f64> {
            let c = self.node(c)?;
            match self.f.type_name(c.ty) {
                // A line's parameter is its length (meters here, millimeters there); the others are angles or
                // spline parameters, which don't change.
                "LINE" => Some(MM),
                "CIRCLE" | "B_CURVE" => Some(1.0),
                _ => None,
            }
        };
        Some(match self.f.type_name(n.ty) {
            "PLANE" => UvMap { swap: false, scale: DVec2::splat(MM) },
            "CYLINDER" => UvMap { swap: false, scale: DVec2::new(1.0, MM) },
            "SPHERE" | "TORUS" | "B_SURFACE" => UvMap::IDENTITY,
            "CONE" => {
                // The file's v runs along the axis; ours runs along the cone's side, from the same circle.
                let (s, c) = (self.real(n, "sin_half_angle").ok()?, self.real(n, "cos_half_angle").ok()?);
                if c.abs() < 1e-12 || !(s.is_finite() && c.is_finite()) {
                    return None;
                }
                UvMap { swap: false, scale: DVec2::new(1.0, CONE_V_SIGN * MM / c.abs()) }
            }
            "SWEPT_SURF" => UvMap { swap: false, scale: DVec2::new(curve_scale(self.ptr(n, "section"))?, MM) },
            // u along the profile, v around the axis; ours the other way round.
            "SPUN_SURF" => UvMap { swap: true, scale: DVec2::new(1.0, curve_scale(self.ptr(n, "profile"))?) },
            "OFFSET_SURF" => self.uv_map(self.ptr(n, "surface"))?,
            _ => return None,
        })
    }

    /// Whether points are put on this surface (or the one it's offset from) as the file has it, where that's a blend.
    fn exact(&self, mut s: usize) -> bool {
        for _ in 0..8 {
            match self.b.surfaces.get(s) {
                Some(Surface::Offset { basis, .. }) => s = *basis,
                _ => break,
            }
        }
        self.balls.contains_key(&s)
    }

    /// A blend's supports, each with the offset that carries it through the ball's center.
    fn blend_supports(&mut self, n: &Node) -> Result<[Support; 2]> {
        let ptrs = match self.get(n, "surface") {
            Some(Val::Arr(a)) if a.len() == 2 => [a[0].ptr(), a[1].ptr()],
            _ => return Err(bad("blend without two supports")),
        };
        let range = match self.get(n, "range") {
            Some(Val::Arr(a)) if a.len() == 2 => [a[0].real().unwrap_or(0.0), a[1].real().unwrap_or(0.0)],
            Some(Val::Reals(r)) if r.len() == 2 => [r[0], r[1]],
            _ => return Err(bad("blend without a range")),
        };
        let mut out = [Support::Surface(0, 0.0); 2];
        for k in 0..2 {
            // A rolling-ball blend of no radius stands for the edge between its own supports: the ball rolls on it.
            let edge = self.node(ptrs[k]).filter(|sn| {
                self.f.type_name(sn.ty) == "BLENDED_EDGE"
                    && matches!(self.get(sn, "range"), Some(Val::Arr(a)) if a.iter().all(|v| v.real().is_some_and(|r| r.abs() < 1e-12)))
            });
            if let Some(sub) = edge.cloned() {
                let [a, b] = match self.get(&sub, "surface") {
                    Some(Val::Arr(a)) if a.len() == 2 => [a[0].ptr(), a[1].ptr()],
                    _ => return Err(bad("edge blend without two supports")),
                };
                let (Ok((a, fa)), Ok((b, fb))) = (self.surface(a), self.surface(b)) else {
                    return Err(bad("blend on an edge between surfaces we can't build"));
                };
                // Nothing is offset along these, so the way they face doesn't matter; that they're exact does.
                if (fa && !self.exact(a)) || (fb && !self.exact(b)) {
                    return Err(bad("blend on an edge between surfaces whose normal we turn"));
                }
                out[k] = Support::Edge(a, b, range[k] * MM);
                continue;
            }
            let (s, flip) = self.surface(ptrs[k])?;
            // A blend rolled on our approximation of another lands up to a millimeter off: only on the pipe itself.
            if flip && !self.exact(s) {
                return Err(bad("blend on a surface whose normal we turn"));
            }
            let along = if flip { -1.0 } else { 1.0 };
            let sense = if self.node(ptrs[k]).is_some_and(|sn| self.minus(sn, "sense")) { -1.0 } else { 1.0 };
            out[k] = Support::Surface(s, range[k] * MM * sense * along);
        }
        Ok(out)
    }

    /// Dense points on an intersection curve, or None when one of its surfaces has no closed form here.
    fn exact_intersection(&mut self, n: &Node, chart: &[DVec3]) -> Result<Option<Vec<DVec3>>> {
        let ptrs = match self.get(n, "surface") {
            Some(Val::Arr(a)) if a.len() == 2 => [a[0].ptr(), a[1].ptr()],
            _ => return Ok(None),
        };
        let kind = |p: u32| self.node(p).map(|sn| self.f.type_name(sn.ty).to_string()).unwrap_or_default();
        let (ka, kb) = (kind(ptrs[0]), kind(ptrs[1]));
        // A blend's boundary: where the ball touches the support (the other surface is a construction surface).
        let bound = match (ka.as_str(), kb.as_str()) {
            ("BLEND_BOUND", "BLEND_BOUND") => return Ok(None),
            ("BLEND_BOUND", _) => Some((ptrs[0], ptrs[1])),
            (_, "BLEND_BOUND") => Some((ptrs[1], ptrs[0])),
            _ => None,
        };
        if let Some((bb, support)) = bound {
            let Some(blend) = self.node(bb).and_then(|b| self.node(self.ptr(b, "blend"))) else { return Ok(None) };
            if self.f.type_name(blend.ty) != "BLENDED_EDGE" || self.ptr(blend, "spine") == 0 {
                return Ok(None);
            }
            let Ok(s) = self.blend_supports(blend) else { return Ok(None) };
            let Ok((x, flip)) = self.surface(support) else { return Ok(None) };
            if flip && !self.exact(x) {
                return Ok(None);
            }
            let Some(off) = s.iter().find_map(|k| match *k {
                Support::Surface(k, off) if k == x => Some(off),
                _ => None,
            }) else {
                return Ok(None);
            };
            let surfaces = blend::Set { list: &self.b.surfaces, balls: &self.balls };
            // The ball touching the support at p has its center straight out from p.
            return Ok(blend::densify(chart, 32, |p| {
                let (f, n) = blend::project(surfaces, x, p)?;
                let c = blend::on_both(surfaces, s[0], s[1], f + off * n)?;
                Some(blend::project(surfaces, x, c)?.0)
            }));
        }
        // Where a rolling-ball blend meets another surface: the blend is the pipe the ball sweeps, not the spline made
        // for it. Charts of these can be a few points millimeters from the curve between them.
        let ball = match (ka.as_str(), kb.as_str()) {
            ("BLENDED_EDGE", "BLENDED_EDGE") => None,
            ("BLENDED_EDGE", _) => Some((ptrs[0], ptrs[1])),
            (_, "BLENDED_EDGE") => Some((ptrs[1], ptrs[0])),
            _ => None,
        };
        if let Some((blend, other)) = ball {
            let Some(blend) =
                self.node(blend).filter(|b| self.ptr(b, "spine") != 0 && self.get(b, "blend_type").and_then(Val::char) == Some(b'R'))
            else {
                return Ok(None);
            };
            let Ok(s) = self.blend_supports(blend) else { return Ok(None) };
            let Ok((other, _)) = self.surface(other) else { return Ok(None) };
            let surfaces = blend::Set { list: &self.b.surfaces, balls: &self.balls };
            if local_only(surfaces, other) {
                return Ok(None);
            }
            return Ok(blend::densify(chart, 48, |p| {
                blend::meet(|p| blend::project(surfaces, other, p), |p| blend::on_ball(surfaces, s, p), p)
            }));
        }
        let (Ok((a, fa)), Ok((b, fb))) = (self.surface(ptrs[0]), self.surface(ptrs[1])) else { return Ok(None) };
        if (fa && !self.exact(a)) || (fb && !self.exact(b)) {
            return Ok(None);
        }
        let surfaces = blend::Set { list: &self.b.surfaces, balls: &self.balls };
        let exact = |p: DVec3| blend::on_both(surfaces, Support::Surface(a, 0.0), Support::Surface(b, 0.0), p);
        if [a, b].into_iter().any(|k| local_only(surfaces, k)) {
            // A coarse chart (points 270 mm apart seen, the curve between them 1.6 mm off) is still worth refining
            // where every one of its own points is found again in its place.
            let sound = chart.len() <= 32 && chart.iter().all(|&p| exact(p).is_some_and(|q| q.distance(p) <= 1e-3));
            if !sound {
                return Ok(None);
            }
        }
        Ok(blend::densify(chart, 32, exact))
    }

    fn vertex(&mut self, p: u32) -> Result<Option<usize>> {
        if p == 0 {
            return Ok(None);
        }
        if let Some(&v) = self.vertices.get(&p) {
            return Ok(Some(v));
        }
        let n = self.node(p).ok_or_else(|| bad(format!("missing vertex #{p}")))?;
        let pt = self.node(self.ptr(n, "point")).ok_or_else(|| bad("vertex without a point"))?;
        let i = self.b.vertices.len();
        self.b.vertices.push(self.vec(pt, "pvec")? * MM);
        self.vertices.insert(p, i);
        Ok(Some(i))
    }

    /// The fins around an edge (ring through `other`).
    fn edge_fins(&self, e: &Node) -> Vec<&'a Node> {
        let mut out = Vec::new();
        let start = self.ptr(e, "fin");
        let mut p = start;
        while let Some(fin) = self.node(p) {
            out.push(fin);
            p = self.ptr(fin, "other");
            if p == start || out.len() > 64 {
                break;
            }
        }
        out
    }

    fn edge(&mut self, p: u32, fin_curve: u32) -> Result<usize> {
        if let Some(&e) = self.edges.get(&p) {
            return Ok(e);
        }
        let n = self.node(p).ok_or_else(|| bad(format!("missing edge #{p}")))?;
        let fins = self.edge_fins(n);
        // The positive fin's forward vertex ends the edge, the negative fin's starts it.
        let end = fins.iter().find(|f| !self.minus(f, "sense")).map(|f| self.ptr(f, "vertex")).unwrap_or(0);
        let start = fins.iter().find(|f| self.minus(f, "sense")).map(|f| self.ptr(f, "vertex")).unwrap_or(0);
        let cp = self.ptr(n, "curve");
        let tolerance = self.get(n, "tolerance").and_then(Val::real).map(|t| t * MM);
        let (curve, reversed) = if cp != 0 {
            self.curve(cp)?
        } else {
            // A tolerant edge: its fins carry SP-curves. Take the first one we can place on its surface.
            let mut cands: Vec<u32> = fins.iter().map(|f| self.ptr(f, "curve")).filter(|&c| c != 0).collect();
            if fin_curve != 0 && !cands.contains(&fin_curve) {
                cands.push(fin_curve);
            }
            // The kernel projects the edge onto its other faces itself: cheap onto a plane or a cylinder, slow onto
            // a spline surface. So place it on the costliest surface first.
            cands.sort_by_key(|&c| self.projection_cost(c));
            // Where the faces only meet roughly (a gap of millimeters is seen in stitched models), each has its own
            // curve, and the edge is drawn for both along one of them: the smaller face's. The other's gap doesn't show
            // on a large face, but it can be as wide as a narrow one.
            if tolerance.is_some_and(|t| t > 0.05) {
                let size = |c: u32| fins.iter().find(|f| self.ptr(f, "curve") == c).map_or(f64::MAX, |f| self.face_span(f));
                cands.sort_by(|&a, &b| size(a).total_cmp(&size(b)));
            }
            // One on a blend is followed point by point: only where there's no other.
            cands.sort_by_key(|&c| self.on_blend(c));
            let mut found = Err(bad(format!("edge #{p} has no curve")));
            for c in cands {
                found = self.curve(c);
                if found.is_ok() {
                    break;
                }
            }
            found?
        };
        let (start, end) = (self.vertex(start)?, self.vertex(end)?);
        // Points on an intersection end where the edge's vertices are, not a few microns off.
        if let (Some(Curve::Through(pts)), Some(s), Some(e)) = (self.b.curves.get_mut(curve), start, end) {
            let (s, e) = (self.b.vertices[s], self.b.vertices[e]);
            let (s, e) = if reversed { (e, s) } else { (s, e) };
            let n = pts.len();
            if n >= 2 && pts[0].distance(s) < 0.05 && pts[n - 1].distance(e) < 0.05 {
                pts[0] = s;
                pts[n - 1] = e;
            }
        }
        let i = self.b.edges.len();
        self.b.edges.push(Edge { curve: Some(curve), reversed, start, end, tolerance });
        self.edges.insert(p, i);
        Ok(i)
    }

    /// How far the corners of the loop a fin is in reach: the diagonal of the box around them.
    fn face_span(&self, fin: &Node) -> f64 {
        let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        let first = self.ptr(fin, "forward");
        let mut p = first;
        for _ in 0..1 << 16 {
            let Some(f) = self.node(p) else { break };
            let at = self.node(self.ptr(f, "vertex")).and_then(|v| self.node(self.ptr(v, "point"))).and_then(|v| self.vec(v, "pvec").ok());
            if let Some(q) = at {
                (lo, hi) = (lo.min(q), hi.max(q));
            }
            p = self.ptr(f, "forward");
            if p == first {
                break;
            }
        }
        if lo.x <= hi.x { lo.distance(hi) } else { f64::MAX }
    }

    fn face(&mut self, n: &'a Node) -> Result<Face> {
        let (surface, natural_flip) = self.surface(self.ptr(n, "surface"))?;
        let surf_minus = self.node(self.ptr(n, "surface")).is_some_and(|s| self.minus(s, "sense"));
        let flip = (self.minus(n, "sense") != surf_minus) != natural_flip;
        let mut loops = Vec::new();
        let mut lp = self.ptr(n, "loop");
        let mut guard = 0;
        while let Some(l) = self.node(lp) {
            let mut fins = Vec::new();
            let first = self.ptr(l, "fin");
            let mut fp = first;
            while let Some(fin) = self.node(fp) {
                let ep = self.ptr(fin, "edge");
                if ep != 0 {
                    let edge = self.edge(ep, self.ptr(fin, "curve"))?;
                    let pcurve = self.fin_pcurve(self.ptr(fin, "curve"), surface);
                    fins.push(Fin { edge, forward: !self.minus(fin, "sense"), pcurve });
                }
                fp = self.ptr(fin, "forward");
                if fp == first || fins.len() > 1 << 20 {
                    break;
                }
            }
            if !fins.is_empty() {
                loops.push(fins);
            }
            lp = self.ptr(l, "next");
            guard += 1;
            if guard > 1 << 20 {
                return Err(bad("loop chain runaway"));
            }
        }
        let color = self.attributes(n).into_iter().find(|a| a.definition == "SDL/TYSA_COLOUR").and_then(|a| match a.values.first() {
            Some(AttrValue::Reals(r)) if r.len() >= 3 => Some([r[0] as f32, r[1] as f32, r[2] as f32]),
            _ => None,
        });
        Ok(Face { surface, flip, loops, color })
    }

    /// The attributes chained off a node's `attributes_groups`.
    fn attributes(&self, n: &Node) -> Vec<Attribute> {
        let mut out = Vec::new();
        let mut p = self.ptr(n, "attributes_groups");
        let mut guard = 0;
        while let Some(a) = self.node(p) {
            if self.f.type_name(a.ty) == "ATTRIBUTE" {
                let def = self.node(self.ptr(a, "definition"));
                let definition = def
                    .and_then(|d| self.node(self.ptr(d, "identifier")))
                    .and_then(|id| match id.fields.first() {
                        Some(Val::Bytes(b)) => Some(String::from_utf8_lossy(b).into_owned()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let values = match self.get(a, "fields") {
                    Some(Val::Arr(ps)) => ps.iter().map(|v| self.values(v.ptr())).collect(),
                    _ => Vec::new(),
                };
                out.push(Attribute { definition, values });
            }
            p = self.ptr(a, "next");
            guard += 1;
            if guard > 4096 {
                break;
            }
        }
        out
    }

    fn values(&self, p: u32) -> AttrValue {
        let Some(n) = self.node(p) else { return AttrValue::Other };
        let first = n.fields.first();
        match (self.f.type_name(n.ty), first) {
            ("INT_VALUES", Some(Val::Arr(a))) => AttrValue::Ints(a.iter().filter_map(Val::int).collect()),
            ("REAL_VALUES", Some(Val::Arr(a))) => AttrValue::Reals(a.iter().filter_map(Val::real).collect()),
            ("CHAR_VALUES", Some(Val::Bytes(b))) => AttrValue::Text(String::from_utf8_lossy(b).into_owned()),
            ("UNICODE_VALUES", Some(Val::Arr(a))) => {
                let units: Vec<u16> = a.iter().filter_map(|v| v.int().map(|i| i as u16)).collect();
                AttrValue::Text(String::from_utf16_lossy(&units))
            }
            ("POINT_VALUES" | "VECTOR_VALUES" | "DIRECTION_VALUES" | "AXIS_VALUES", Some(Val::Arr(a))) => {
                AttrValue::Vectors(a.iter().filter_map(Val::vec3).collect())
            }
            _ => AttrValue::Other,
        }
    }
}

fn body(f: &XtFile, n: &Node, bare: bool) -> Result<Body> {
    let mut cx = Cx {
        f,
        b: Brep::default(),
        surfaces: HashMap::new(),
        balls: blend::Balls::new(),
        curves: HashMap::new(),
        vertices: HashMap::new(),
        edges: HashMap::new(),
        corners: None,
        bare,
    };
    cx.b.kind = match f.field(n, "body_type").and_then(Val::int) {
        Some(2) => BodyKind::Wire,
        Some(3) => BodyKind::Sheet,
        _ => BodyKind::Solid,
    };
    // Faces hang off the shells of the body's regions: back faces through `face`/`next`, front faces through
    // `front_face`/`next_front`. Group them by the shell they are a back face of.
    let mut shells: Vec<(u32, Vec<usize>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut rp = cx.ptr(n, "region");
    let mut guard = 0usize;
    let mut face_nodes = Vec::new();
    while let Some(region) = cx.node(rp) {
        let mut sp = cx.ptr(region, "shell");
        while let Some(shell) = cx.node(sp) {
            for (head, next) in [("face", "next"), ("front_face", "next_front")] {
                let mut fp = cx.ptr(shell, head);
                while let Some(face) = cx.node(fp) {
                    if seen.insert(fp) {
                        face_nodes.push(face);
                    }
                    fp = cx.ptr(face, next);
                    guard += 1;
                    if guard > 1 << 22 {
                        return Err(bad("face chain runaway"));
                    }
                }
            }
            // Wire bodies (including construction axes) carry their edges directly on the shell, with no faces.
            if cx.b.kind == BodyKind::Wire {
                let mut edge = cx.ptr(shell, "edge");
                let mut visited = std::collections::HashSet::new();
                while let Some(e) = cx.node(edge) {
                    if !visited.insert(edge) || visited.len() > 1 << 22 {
                        return Err(bad("wire edge chain runaway"));
                    }
                    cx.edge(edge, 0)?;
                    edge = cx.ptr(e, "next");
                }
            }
            sp = cx.ptr(shell, "next");
            guard += 1;
            if guard > 1 << 22 {
                return Err(bad("shell chain runaway"));
            }
        }
        rp = cx.ptr(region, "next");
        guard += 1;
        if guard > 1 << 22 {
            return Err(bad("region chain runaway"));
        }
    }
    let mut mesh: Option<Mesh> = None;
    let mut face_ids = Vec::new();
    let mut face_translucency = Vec::new();
    let mut face_materials = std::collections::BTreeMap::new();
    for face in face_nodes {
        if let Some(surf) = cx.node(cx.ptr(face, "surface"))
            && f.type_name(surf.ty) == "MESH"
        {
            facets(&cx, surf, mesh.get_or_insert_with(Mesh::default))?;
            continue;
        }
        let fi = cx.b.faces.len();
        let built = cx.face(face)?;
        cx.b.faces.push(built);
        let id = match f.field(face, "node_id") {
            Some(Val::Int(id)) => *id,
            _ => -1,
        };
        face_ids.push(id);
        face_translucency.push(cx.attributes(face).into_iter().find(|a| a.definition == "SDL/TYSA_TRANSLUCENCY").and_then(|a| {
            match a.values.first() {
                Some(AttrValue::Reals(v)) => v.first().copied().filter(|x| x.is_finite()),
                _ => None,
            }
        }));
        // Two integers, the id's high and low halves.
        if let Some(AttrValue::Ints(v)) =
            cx.attributes(face).into_iter().find(|a| a.definition == "SHAPR/MATERIAL_INSTANCE_ID").and_then(|a| a.values.into_iter().next())
            && let [hi, lo] = v[..]
        {
            face_materials.insert(id, (hi << 32) | (lo & 0xFFFF_FFFF));
        }
        let shell = cx.ptr(face, "shell");
        match shells.iter_mut().find(|(s, _)| *s == shell) {
            Some((_, v)) => v.push(fi),
            None => shells.push((shell, vec![fi])),
        }
    }
    cx.b.shells = shells.into_iter().map(|(_, v)| v).collect();
    let attributes = cx.attributes(n);
    let text = |def: &str| {
        attributes.iter().find(|a| a.definition == def).and_then(|a| match a.values.first() {
            Some(AttrValue::Text(t)) => Some(t.clone()),
            _ => None,
        })
    };
    let name = text("SDL/TYSA_UNAME").or_else(|| text("SDL/TYSA_NAME"));
    let color = attributes.iter().find(|a| a.definition == "SDL/TYSA_COLOUR").and_then(|a| match a.values.first() {
        Some(AttrValue::Reals(r)) if r.len() >= 3 => Some([r[0] as f32, r[1] as f32, r[2] as f32]),
        _ => None,
    });
    if !bare {
        join_split_walls(&mut cx.b, &mut face_ids);
        // Adds edges, never faces: `face_ids` stays parallel to the faces.
        split_wall_rings(&mut cx.b);
    }
    Ok(Body { node: n.index, brep: cx.b, name, color, attributes, face_ids, mesh, face_materials, face_translucency })
}

/// A clamped, well-formed B-spline curve's full knot vector, or `None` (counts that don't add up, a periodic curve,
/// weights that don't match): file data is checked before anything indexes by it.
fn checked_knots(n: &Nurbs<DVec3>) -> Option<Vec<f64>> {
    let p = n.degree as usize;
    if n.periodic || p == 0 || p > 25 || n.knots.len() != n.mults.len() || n.poles.len() <= p || n.poles.len() > 100_000 {
        return None;
    }
    if n.weights.as_ref().is_some_and(|w| w.len() != n.poles.len() || w.iter().any(|w| !(w.is_finite() && *w > 0.0))) {
        return None;
    }
    if n.mults.iter().any(|&m| m == 0 || m as usize > p + 1) || n.knots.iter().any(|k| !k.is_finite()) {
        return None;
    }
    let full = nurbs::expand(&n.knots, &n.mults);
    let clamped = n.mults.first() == Some(&(n.degree + 1)) && n.mults.last() == Some(&(n.degree + 1));
    let sorted = full.windows(2).all(|w| w[0] <= w[1]);
    (full.len() == n.poles.len() + p + 1 && clamped && sorted && full[full.len() - 1] > full[0]).then_some(full)
}

/// A clamped B-spline curve's value at the knot parameter `u`.
fn nurbs_point(n: &Nurbs<DVec3>, u: f64) -> Option<DVec3> {
    let full = checked_knots(n)?;
    let basis = nurbs::basis_all(&full, n.degree as usize, u);
    let weight = |i: usize| n.weights.as_ref().and_then(|w| w.get(i).copied()).unwrap_or(1.0);
    let (mut p, mut w) = (DVec3::ZERO, 0.0);
    for (i, b) in basis.iter().enumerate() {
        let k = b * weight(i);
        p += k * *n.poles.get(i)?;
        w += k;
    }
    (w != 0.0).then(|| p / w)
}

/// A B-spline's knot parameter at `t` (0..1 of its span).
fn nurbs_param(n: &Nurbs<DVec3>, t: f64) -> Option<f64> {
    let (a, b) = (*n.knots.first()?, *n.knots.last()?);
    Some(a + (b - a) * t)
}

/// A point along a curve at parameter `t` (0..1 of its natural span; a line's own parameter).
fn curve_point(c: &Curve, t: f64) -> Option<DVec3> {
    Some(match c {
        Curve::Line { origin, dir } => origin + *dir * t,
        Curve::BSpline(n) => nurbs_point(n, nurbs_param(n, t)?)?,
        Curve::Through(pts) => {
            let last = pts.len().checked_sub(1).filter(|&l| l >= 1)?;
            let x = t.clamp(0.0, 1.0) * last as f64;
            let i = (x.floor() as usize).min(last - 1);
            let f = x - i as f64;
            pts[i] * (1.0 - f) + pts[i + 1] * f
        }
        _ => return None,
    })
}

/// The curve's parameter and distance of the point on it nearest to `p`.
fn curve_nearest(c: &Curve, p: DVec3) -> Option<(f64, f64)> {
    // A line spans its whole infinite length; its parameter is the projection (the vertices trim it).
    if let Curve::Line { origin, dir } = c {
        let l2 = dir.length_squared();
        if l2.is_nan() || l2 <= 0.0 {
            return None;
        }
        let t = (p - *origin).dot(*dir) / l2;
        let d = (*origin + *dir * t).distance(p);
        return Some((t, d));
    }
    let steps = 64usize;
    let mut best = (0.0, f64::INFINITY);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let d = curve_point(c, t)?.distance(p);
        if d < best.1 {
            best = (t, d);
        }
    }
    // Local refinement around the best sample.
    let (mut lo, mut hi) = ((best.0 - 1.0 / steps as f64).max(0.0), (best.0 + 1.0 / steps as f64).min(1.0));
    for _ in 0..48 {
        let m1 = lo + (hi - lo) / 3.0;
        let m2 = hi - (hi - lo) / 3.0;
        if curve_point(c, m1)?.distance(p) < curve_point(c, m2)?.distance(p) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    let t = (lo + hi) / 2.0;
    Some((t, curve_point(c, t)?.distance(p)))
}

/// Splits a clamped B-spline at the knot parameter `u` (strictly inside it): the piece before and the piece after,
/// each clamped. Knot insertion up to the degree (NURBS book A5.1), on homogeneous poles for a rational curve.
fn nurbs_split(n: &Nurbs<DVec3>, u: f64) -> Option<(Nurbs<DVec3>, Nurbs<DVec3>)> {
    let p = n.degree as usize;
    let mut full = checked_knots(n)?;
    let eps = 1e-12 * (1.0 + full[full.len() - 1].abs().max(full[0].abs()));
    if !(u > full[0] + eps && u < full[full.len() - 1] - eps) {
        return None;
    }
    // Homogeneous poles: (w·P, w).
    let mut hp: Vec<(DVec3, f64)> = (0..n.poles.len())
        .map(|i| {
            let w = n.weights.as_ref().map_or(1.0, |w| w[i]);
            (n.poles[i] * w, w)
        })
        .collect();
    let have = full.iter().filter(|&&k| (k - u).abs() <= eps).count();
    if have > p {
        return None;
    }
    for _ in have..p {
        let k = nurbs::span(&full, p, u)?;
        let mut q = Vec::with_capacity(hp.len() + 1);
        for i in 0..=hp.len() {
            if i + p <= k {
                q.push(hp[i]);
            } else if i > k {
                q.push(hp[i - 1]);
            } else {
                let d = full[i + p] - full[i];
                let a = if d > 0.0 { (u - full[i]) / d } else { 0.0 };
                let (pa, pb) = (hp[i - 1], hp[i]);
                q.push((pa.0 * (1.0 - a) + pb.0 * a, pa.1 * (1.0 - a) + pb.1 * a));
            }
        }
        full.insert(k + 1, u);
        hp = q;
    }
    // `u` now sits p times from index `s`; the curve passes through homogeneous pole s - 1 there.
    let s = full.iter().position(|&k| k >= u - eps)?;
    if s < p + 1 || s + p > full.len() || s > hp.len() {
        return None;
    }
    let piece = |poles: &[(DVec3, f64)], knots: Vec<f64>| -> Option<Nurbs<DVec3>> {
        let mut kn: Vec<f64> = Vec::new();
        let mut mu: Vec<u32> = Vec::new();
        for k in knots {
            match kn.last() {
                Some(&last) if (last - k).abs() <= eps => *mu.last_mut()? += 1,
                _ => {
                    kn.push(k);
                    mu.push(1);
                }
            }
        }
        if poles.len() <= p || poles.iter().any(|(_, w)| *w <= 0.0) {
            return None;
        }
        let out = Nurbs {
            degree: n.degree,
            poles: poles.iter().map(|(q, w)| *q / *w).collect(),
            weights: n.weights.as_ref().map(|_| poles.iter().map(|(_, w)| *w).collect()),
            knots: kn,
            mults: mu,
            periodic: false,
        };
        checked_knots(&out).map(|_| out)
    };
    let mut left_knots = full[..s + p].to_vec();
    left_knots.push(u);
    let mut right_knots = vec![u];
    right_knots.extend_from_slice(&full[s..]);
    Some((piece(&hp[..s], left_knots)?, piece(&hp[s - 1..], right_knots)?))
}

/// Cuts a curve at parameter `t` (as [`curve_point`] takes it) into the piece before and after it. `pa` and `pb`
/// are the curve's own endpoints in curve order, so line pieces can be rebuilt exactly through them and the cut point.
fn curve_split(c: &Curve, t: f64, pa: DVec3, pb: DVec3) -> Option<(Curve, Curve)> {
    let corner = curve_point(c, t)?;
    Some(match c {
        Curve::Line { .. } => (Curve::Line { origin: pa, dir: corner - pa }, Curve::Line { origin: corner, dir: pb - corner }),
        Curve::BSpline(n) => {
            let (a, b) = nurbs_split(n, nurbs_param(n, t)?)?;
            (Curve::BSpline(a), Curve::BSpline(b))
        }
        Curve::Through(pts) => {
            let last = pts.len().checked_sub(1).filter(|&l| l >= 1)?;
            let x = t.clamp(0.0, 1.0) * last as f64;
            let i = (x.floor() as usize).min(last - 1);
            let f = x - i as f64;
            let mid = pts[i] * (1.0 - f) + pts[i + 1] * f;
            let mut a = pts[..=i].to_vec();
            a.push(mid);
            let mut b = vec![mid];
            b.extend_from_slice(&pts[i + 1..]);
            (Curve::Through(a), Curve::Through(b))
        }
        _ => return None,
    })
}

/// A wall stored with its rim rings and holes as closed loops of one face on a surface closed in u: Parasolid
/// needs no seam edges there, but a face on a non-periodic surface does. Cut the two rim rings at the surface's
/// seam and join the halves with two seam edges, so the outer boundary is one wire, as the STEP form of such a
/// body has it. Holes stay; the seams and rims are left without pcurves for the kernel to project.
fn split_wall_rings(b: &mut Brep) {
    for fi in 0..b.faces.len() {
        split_face_rings(b, fi);
    }
}

/// One face's plan: the seam's two corners, the rim ring each sits on, and the parameter of the cut there.
type RingPlan = ([DVec3; 2], [usize; 2], [f64; 2]);

/// The surface of a face, when it's a B-spline whose pole grid holds what its counts say.
fn grid_surface(b: &Brep, fi: usize) -> Option<&NurbsSurface> {
    let Surface::BSpline(s) = b.surfaces.get(b.faces.get(fi)?.surface)? else { return None };
    let weights_fit = s.weights.as_ref().is_none_or(|w| w.len() == s.poles.len());
    (s.nu >= 2 && s.nv >= 2 && s.nu.checked_mul(s.nv) == Some(s.poles.len()) && weights_fit).then_some(s)
}

/// The plan for one face: the ring to cut at each seam corner, and the parameter of the cut on the fin that
/// carries it. `None` when the face is not a closed-wall face or anything refuses.
fn ring_plan(b: &Brep, fi: usize) -> Option<RingPlan> {
    let face = b.faces.get(fi)?;
    // Two rims, and any number of cutouts.
    if face.loops.len() < 2 {
        return None;
    }
    let s = grid_surface(b, fi)?;
    // The surface must be exactly closed in u: its end pole columns coincide.
    let scale = s.poles.iter().fold(1.0f64, |m, p| m.max(p.x.abs()).max(p.y.abs()).max(p.z.abs()));
    let mut gap = 0.0f64;
    for j in 0..s.nv {
        gap = gap.max(s.poles[j].distance(s.poles[(s.nu - 1) * s.nv + j]));
    }
    if gap > 1e-6 * scale {
        return None;
    }
    // Each seam corner must sit on exactly one closed ring (the rims run along the surface's v ends).
    let corners = [s.poles[0], s.poles[s.nv - 1]];
    let mut rings = [None; 2];
    for (li, l) in face.loops.iter().enumerate() {
        if !loop_closes(b, l) {
            return None;
        }
        let mut which = None;
        let mut samplable = true;
        for (ci, &c) in corners.iter().enumerate() {
            let mut best = f64::INFINITY;
            for fin in l {
                let Some(curve_index) = b.edges[fin.edge].curve else {
                    samplable = false;
                    break;
                };
                let Some((_, d)) = b.curves.get(curve_index).and_then(|curve| curve_nearest(curve, c)) else {
                    samplable = false;
                    break;
                };
                best = best.min(d);
            }
            if !samplable {
                break;
            }
            if best < 1e-3 {
                if which.is_some() {
                    return None;
                }
                which = Some(ci);
            }
        }
        let which = if samplable { which } else { None };
        match which {
            Some(0) if rings[0].is_none() => rings[0] = Some(li),
            Some(1) if rings[1].is_none() => rings[1] = Some(li),
            Some(_) => return None,
            None => {}
        }
    }
    let (ra, rb) = (rings[0]?, rings[1]?);
    if ra == rb {
        return None;
    }
    // On each rim ring, the fin to cut and where.
    let mut cuts = [0.0; 2];
    for (ci, &ring) in [ra, rb].iter().enumerate() {
        let mut best = (f64::INFINITY, 0usize, 0.0);
        for (ki, fin) in face.loops[ring].iter().enumerate() {
            let e = &b.edges[fin.edge];
            let curve = b.curves.get(e.curve?)?;
            let (t, d) = curve_nearest(curve, corners[ci])?;
            if d < best.0 {
                best = (d, ki, t);
            }
        }
        if best.0 > 1e-3 {
            return None;
        }
        cuts[ci] = best.2;
    }
    Some((corners, [ra, rb], cuts))
}

/// Applies one face's ring plan: cuts its rim rings at the seam corners, adds the two seam edges, and rebuilds
/// the face's loops as one outer wire over both rims plus the kept holes.
fn split_face_rings(b: &mut Brep, fi: usize) -> Option<()> {
    let (corners, rings, cuts) = ring_plan(b, fi)?;
    let surface = grid_surface(b, fi)?.clone();
    // The seam's 3D curve is the surface's own u iso: its pole column.
    let iso = Nurbs {
        degree: surface.v_degree,
        poles: (0..surface.nv).map(|j| surface.poles[j]).collect(),
        weights: surface.weights.as_ref().map(|w| (0..surface.nv).map(|j| w[j]).collect()),
        knots: surface.v_knots.clone(),
        mults: surface.v_mults.clone(),
        periodic: false,
    };
    checked_knots(&iso)?;
    // Plan everything with the new vertices' and edges' future indices, so nothing mutates before the checks pass.
    let vi = [b.vertices.len(), b.vertices.len() + 1];
    let mut all_edges = b.edges.clone();
    let mut new_curves = Vec::new();
    let mut ring_fins = [b.faces[fi].loops[rings[0]].clone(), b.faces[fi].loops[rings[1]].clone()];
    for (ci, ring) in ring_fins.iter_mut().enumerate() {
        // The fin that carries the corner: its curve is cut at the corner into two edges.
        let k = (0..ring.len())
            .map(|ki| {
                let curve = b.curves.get(b.edges[ring[ki].edge].curve?)?;
                let (_, d) = curve_nearest(curve, corners[ci])?;
                Some((d, ki))
            })
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, ki)| ki)?;
        let fin = ring[k];
        let e = &b.edges[fin.edge];
        let curve = b.curves.get(e.curve?)?;
        let (sv, ev) = e.start.zip(e.end)?;
        let (ps, pe) = (*b.vertices.get(sv)?, *b.vertices.get(ev)?);
        // The curve's own start and end: an edge runs from its start vertex to its end, its curve reversed when
        // `reversed`, so a reversed edge's curve starts at the end vertex.
        let (pa, pb) = if e.reversed { (pe, ps) } else { (ps, pe) };
        let (before, after) = curve_split(curve, cuts[ci], pa, pb)?;
        // Both halves keep the edge's sense against their curve. The piece before the cut (in curve order) touches
        // the start vertex, or the end vertex when the edge is reversed.
        let e1 = all_edges.len();
        let e2 = all_edges.len() + 1;
        let c0i = b.curves.len() + new_curves.len();
        new_curves.push(before);
        new_curves.push(after);
        let (first, second) =
            if e.reversed { ((Some(vi[ci]), e.end), (e.start, Some(vi[ci]))) } else { ((e.start, Some(vi[ci])), (Some(vi[ci]), e.end)) };
        all_edges.push(Edge { curve: Some(c0i), reversed: e.reversed, start: first.0, end: first.1, tolerance: e.tolerance });
        all_edges.push(Edge { curve: Some(c0i + 1), reversed: e.reversed, start: second.0, end: second.1, tolerance: e.tolerance });
        let halves = if fin.forward { [e1, e2] } else { [e2, e1] };
        ring[k] = Fin { edge: halves[0], forward: fin.forward, pcurve: None };
        ring.insert(k + 1, Fin { edge: halves[1], forward: fin.forward, pcurve: None });
    }
    let chain_a = walk_chain(&all_edges, &ring_fins[0], vi[0])?;
    let chain_b = walk_chain(&all_edges, &ring_fins[1], vi[1])?;
    let seam = all_edges.len();
    let iso_curve = b.curves.len() + new_curves.len();
    all_edges.push(Edge { curve: Some(iso_curve), reversed: false, start: Some(vi[0]), end: Some(vi[1]), tolerance: None });
    all_edges.push(Edge { curve: Some(iso_curve), reversed: false, start: Some(vi[0]), end: Some(vi[1]), tolerance: None });
    let mut outer = vec![Fin { edge: seam, forward: true, pcurve: None }];
    outer.extend(chain_b);
    outer.push(Fin { edge: seam + 1, forward: false, pcurve: None });
    outer.extend(chain_a);
    if !loop_closes_on(&all_edges, &outer) {
        return None;
    }
    // All checks passed: commit.
    b.vertices.push(corners[0]);
    b.vertices.push(corners[1]);
    for curve in new_curves {
        b.curves.push(curve);
    }
    b.curves.push(Curve::BSpline(iso));
    b.edges.extend(all_edges[b.edges.len()..].to_vec());
    let mut loops = vec![outer];
    for (li, l) in b.faces[fi].loops.iter().enumerate() {
        if li != rings[0] && li != rings[1] {
            loops.push(l.clone());
        }
    }
    b.faces[fi].loops = loops;
    Some(())
}

/// Walks a closed ring of fins from `start` (a vertex the ring passes once), orienting each fin along the walk.
fn walk_chain(edges: &[Edge], fins: &[Fin], start: usize) -> Option<Vec<Fin>> {
    let ends = |f: &Fin| {
        let Some(e) = edges.get(f.edge) else { return (None, None) };
        let (s, t) = (e.start, e.end);
        if f.forward { (s, t) } else { (t, s) }
    };
    let mut cur = start;
    let mut used = vec![false; fins.len()];
    let mut out = Vec::new();
    for _ in 0..fins.len() {
        let mut pick = None;
        for (i, f) in fins.iter().enumerate() {
            if used[i] {
                continue;
            }
            let (s, t) = ends(f);
            if s == Some(cur) {
                pick = Some((i, *f));
                break;
            }
            if t == Some(cur) {
                pick = Some((i, Fin { edge: f.edge, forward: !f.forward, pcurve: f.pcurve }));
                break;
            }
        }
        let (i, f) = pick?;
        cur = ends(&f).1?;
        used[i] = true;
        out.push(f);
    }
    (cur == start).then_some(out)
}

/// [`loop_closes`] over an edge list that still contains planned (uncommitted) edges.
fn loop_closes_on(edges: &[Edge], fins: &[Fin]) -> bool {
    if fins.len() < 3 {
        return false;
    }
    let ends = |f: &Fin| {
        let Some(e) = edges.get(f.edge) else { return (None, None) };
        let (s, t) = (e.start, e.end);
        if f.forward { (s, t) } else { (t, s) }
    };
    (0..fins.len())
        .map(|i| {
            let f = &fins[i];
            let (s, t) = ends(f);
            let (gs, _) = ends(&fins[(i + 1) % fins.len()]);
            (s.is_some() && t.is_some(), t == gs)
        })
        .all(|(known, joins)| known && joins)
}

/// A clamped B-spline surface value at `(u, v)`, for comparing two surfaces' geometry.
fn bspline_at(s: &NurbsSurface, u: f64, v: f64) -> DVec3 {
    let knots = nurbs::expand(&s.u_knots, &s.u_mults);
    let vknots = nurbs::expand(&s.v_knots, &s.v_mults);
    let nu = nurbs::basis_all(&knots, s.u_degree as usize, u);
    let nv = nurbs::basis_all(&vknots, s.v_degree as usize, v);
    let weight = |i: usize, j: usize| s.weights.as_ref().map_or(1.0, |w| w[i * s.nv + j]);
    let (mut p, mut w) = (DVec3::ZERO, 0.0);
    for (i, bu) in nu.iter().enumerate() {
        for (j, bv) in nv.iter().enumerate() {
            let k = bu * bv * weight(i, j);
            p += k * s.poles[i * s.nv + j];
            w += k;
        }
    }
    if w != 0.0 { p / w } else { p }
}

/// Whether two B-spline surfaces describe the same geometry on their shared interior, and the second is closed
/// along u (its two u ends meet).
fn surfaces_coincide(a: &NurbsSurface, b: &NurbsSurface) -> bool {
    let (Some((au0, au1, v0, v1)), Some((bu0, bu1, _, _))) = (domain(a), domain(b)) else {
        return false;
    };
    if a.u_degree != b.u_degree || a.v_degree != b.v_degree || a.nv != b.nv {
        return false;
    }
    if a.v_knots != b.v_knots || a.v_mults != b.v_mults {
        return false;
    }
    // The u knot vectors differ only at the ends of a clamped closed surface; the interior is the same. Sample
    // inside both u domains and the shared v domain, never at fixed numbers that may lie outside them.
    let (u0, u1) = (au0.max(bu0), au1.min(bu1));
    if u1 <= u0 {
        return false;
    }
    let at = |lo: f64, hi: f64, f: f64| lo + (hi - lo) * f;
    for &fu in &[0.25, 0.5, 0.75] {
        for &fv in &[0.25, 0.5, 0.75] {
            let (u, v) = (at(u0, u1, fu), at(v0, v1, fv));
            if bspline_at(a, u, v).distance(bspline_at(b, u, v)) > 1e-6 {
                return false;
            }
        }
    }
    (0..=4).all(|i| {
        let v = at(v0, v1, 0.25 + 0.5 * i as f64 / 4.0);
        bspline_at(b, bu0, v).distance(bspline_at(b, bu1, v)) < 1e-2
    })
}

/// The `(u0, u1, v0, v1)` parameter domain of a well-formed clamped B-spline surface, or `None` when its counts
/// don't add up (pole grid, weights, knots per degree) or a number isn't finite: file data is hostile, and
/// `bspline_at` indexes by those counts.
fn domain(s: &NurbsSurface) -> Option<(f64, f64, f64, f64)> {
    let (pu, pv) = (s.u_degree as usize, s.v_degree as usize);
    let expand = |k: &[f64], m: &[u32]| -> Vec<f64> { k.iter().zip(m).flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize)).collect() };
    let (ku, kv) = (expand(&s.u_knots, &s.u_mults), expand(&s.v_knots, &s.v_mults));
    let ok = pu >= 1
        && pv >= 1
        && s.nu > pu
        && s.nv > pv
        && s.u_knots.len() == s.u_mults.len()
        && s.v_knots.len() == s.v_mults.len()
        && ku.len() == s.nu + pu + 1
        && kv.len() == s.nv + pv + 1
        && s.poles.len() == s.nu * s.nv
        && s.weights.as_ref().is_none_or(|w| w.len() == s.poles.len())
        && ku.iter().chain(&kv).all(|k| k.is_finite())
        && s.poles.iter().all(|p| p.is_finite());
    if !ok {
        return None;
    }
    let (u0, u1, v0, v1) = (ku[pu], ku[ku.len() - 1 - pu], kv[pv], kv[kv.len() - 1 - pv]);
    (u1 > u0 && v1 > v0).then_some((u0, u1, v0, v1))
}

/// Where a fin starts and ends (vertex indices), following the edge's and the fin's senses. The edge's
/// `reversed` flag is about its curve, not its topology, so the walk uses the vertices directly.
fn fin_ends(b: &Brep, f: &Fin) -> (Option<usize>, Option<usize>) {
    let e = &b.edges[f.edge];
    let (s, t) = (e.start, e.end);
    if f.forward { (s, t) } else { (t, s) }
}

/// Whether the fins form one closed ring: each fin ends where the next begins.
fn loop_closes(b: &Brep, fins: &[Fin]) -> bool {
    if fins.len() < 3 || fins.iter().any(|f| matches!(fin_ends(b, f), (None, _) | (_, None))) {
        return false;
    }
    (0..fins.len()).all(|i| fin_ends(b, &fins[i]).1 == fin_ends(b, &fins[(i + 1) % fins.len()]).0)
}

/// Some files store a closed wall as two faces that share both of the wall's seam edges: one carries the top
/// rim, the other the bottom rim and the holes. Neither closes on its own (the first has no far rim to bound it),
/// so the shell comes out invalid. Join each such pair into the one face the geometry describes, as the STEP form
/// of the same body has it: both seam edges stay, one on each side of the parameter rectangle. `face_ids` (one per
/// face) loses the joined-away face's entry with it.
fn join_split_walls(b: &mut Brep, face_ids: &mut Vec<i64>) {
    loop {
        let mut found = None;
        'shells: for shell in &b.shells {
            for (ia, &a) in shell.iter().enumerate() {
                if b.faces[a].loops.len() != 1 {
                    continue;
                }
                for &c in &shell[ia + 1..] {
                    if let Some(pair) = split_wall_pair(b, a, c) {
                        found = Some(pair);
                        break 'shells;
                    }
                }
            }
        }
        let Some((keep, drop, seams)) = found else { break };
        let moved = b.faces[keep].loops[0].len();
        let mut outer = std::mem::take(&mut b.faces[keep].loops[0]);
        outer.extend(b.faces[drop].loops[0].iter().copied().filter(|f| !seams.contains(&f.edge)));
        b.faces[drop].loops[0] = outer;
        // The moved fins carried curves in the other face's (u, v); let the kernel project them instead.
        for fin in &mut b.faces[drop].loops[0][moved..] {
            fin.pcurve = None;
        }
        b.faces.remove(keep);
        if keep < face_ids.len() {
            face_ids.remove(keep);
        }
        for shell in &mut b.shells {
            shell.retain(|&f| f != keep);
            for f in shell.iter_mut() {
                if *f > keep {
                    *f -= 1;
                }
            }
        }
    }
}

/// The fins of `face`'s outer loop besides the wall's two seam edges.
fn outer_chain(b: &Brep, face: usize, seams: &[usize; 2]) -> Vec<Fin> {
    b.faces[face].loops[0].iter().copied().filter(|f| !seams.contains(&f.edge)).collect()
}

/// If `a` (one loop) and `c` are the two halves of one closed wall, how to join them: the face whose outer loop
/// to keep, the one whose rim joins it, and the two seam edges between them. `None` if no order closes the ring.
fn split_wall_pair(b: &Brep, a: usize, c: usize) -> Option<(usize, usize, [usize; 2])> {
    let (fa, fc) = (&b.faces[a], &b.faces[c]);
    if fc.loops.is_empty() || fa.loops[0].len() < 4 || fc.loops[0].len() < 4 {
        return None;
    }
    let (Surface::BSpline(sa), Surface::BSpline(sc)) = (&b.surfaces[fa.surface], &b.surfaces[fc.surface]) else {
        return None;
    };
    if !surfaces_coincide(sa, sc) {
        return None;
    }
    // Both loops must share exactly two edges, once each: the wall's two seam edges.
    let a_edges: Vec<usize> = fa.loops[0].iter().map(|f| f.edge).collect();
    let seams: Vec<usize> = a_edges.iter().copied().filter(|e| fc.loops[0].iter().any(|f| f.edge == *e)).collect();
    if seams.len() != 2 || seams[0] == seams[1] {
        return None;
    }
    let seams = [seams[0], seams[1]];
    let ca = outer_chain(b, a, &seams);
    let cc = outer_chain(b, c, &seams);
    if ca.is_empty() || cc.is_empty() {
        return None;
    }
    // Keep the face whose loop plus the other's rim closes; the one-loop rim strip usually comes first.
    let try_order = |keep: usize, drop: usize, chain: &[Fin]| {
        let mut fins = b.faces[keep].loops[0].clone();
        fins.extend_from_slice(chain);
        loop_closes(b, &fins).then_some((keep, drop, seams))
    };
    try_order(a, c, &cc).or_else(|| try_order(c, a, &ca))
}

/// Every number a node's array field holds, in order.
fn numbers(v: Option<&Val>) -> Vec<f64> {
    match v {
        Some(Val::Reals(r)) => r.clone(),
        Some(Val::Arr(a)) => a.iter().filter_map(Val::real).collect(),
        Some(Val::Vec3(v)) => v.to_vec(),
        _ => Vec::new(),
    }
}

/// A comb's values: its teeth (chunks) one after another, cut to its count.
fn comb(cx: &Cx<'_>, comb: &Node, count_field: &str) -> Vec<f64> {
    let mut out = Vec::new();
    if let Some(Val::Arr(teeth)) = cx.get(comb, "teeth") {
        for t in teeth.iter().map(Val::ptr).filter(|p| *p != 0) {
            if let Some(tooth) = cx.node(t) {
                out.extend(numbers(cx.get(tooth, "values")));
            }
        }
    }
    let n = cx.get(comb, count_field).and_then(Val::int).unwrap_or(i64::MAX).max(0) as usize;
    out.truncate(if count_field == "n_vectors" { n.saturating_mul(3) } else { n });
    out
}

/// Closest points on a spline surface (or an offset of one) are only local: on a thread's flank they can jump a turn,
/// round a closed duct they land on the far side. An intersection keeps its chart there (blends still use them, near
/// their supports).
fn local_only(surfaces: blend::Set<'_>, mut k: usize) -> bool {
    // An offset is as local as the surface under it.
    for _ in 0..8 {
        match surfaces.list.get(k) {
            Some(Surface::Offset { basis, .. }) => k = *basis,
            other => return matches!(other, Some(Surface::BSpline(_))) && !surfaces.balls.contains_key(&k),
        }
    }
    true
}

/// A mesh position (meters) placed by its MESH's transform, in millimeters: rotated, shifted, then scaled.
fn mesh_point(c: [f64; 3], rot: DMat3, shift: DVec3, scale: f64) -> DVec3 {
    (rot * DVec3::from_array(c) + shift) * (scale * MM)
}

/// Adds a MESH surface's triangles to `mesh`: positions (meters) through the mesh's transform, 1-based corners.
/// The transform's scale applies to the rotated and shifted point: a mesh imported in other units keeps its numbers
/// and a scale (0.0116 seen), with the shift in the same units.
fn facets(cx: &Cx<'_>, surf: &Node, mesh: &mut Mesh) -> Result<()> {
    let psm = cx.node(cx.ptr(surf, "psm_imesh")).ok_or_else(|| bad(format!("mesh #{} has no facets", surf.index)))?;
    let pool = cx.node(cx.ptr(psm, "position_pool")).ok_or_else(|| bad("mesh without positions"))?;
    let idx = cx.node(cx.ptr(psm, "position_indices")).ok_or_else(|| bad("mesh without triangles"))?;
    let scale = cx
        .node(cx.ptr(surf, "transform"))
        .and_then(|t| cx.get(t, "scale").and_then(Val::real))
        .filter(|s| s.is_finite() && *s > 1e-9 && *s < 1e9)
        .unwrap_or(1.0);
    let (rot, shift) = match cx.node(cx.ptr(surf, "transform")) {
        Some(t) => {
            let m = numbers(cx.get(t, "rotation_matrix"));
            let v = cx.get(t, "translation_vector").and_then(Val::vec3).unwrap_or([0.0; 3]);
            let rot = if m.len() == 9 {
                DMat3::from_cols_array(&[m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]]).transpose()
            } else {
                DMat3::IDENTITY
            };
            (rot, DVec3::from_array(v))
        }
        None => (DMat3::IDENTITY, DVec3::ZERO),
    };
    let base = mesh.points.len() as u32;
    let xyz = comb(cx, pool, "n_vectors");
    if xyz.len() > 30_000_000 {
        return Err(bad("mesh too large"));
    }
    mesh.points.extend(xyz.as_chunks::<3>().0.iter().map(|c| mesh_point(*c, rot, shift, scale)));
    let count = (xyz.len() / 3) as u32;
    let corners = comb(cx, idx, "n_integers");
    for t in corners.as_chunks::<3>().0 {
        let k = [t[0], t[1], t[2]].map(|i| i as i64 - 1);
        if k.iter().all(|i| *i >= 0 && (*i as u32) < count) {
            mesh.triangles.push(k.map(|i| base + i as u32));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mesh imported in other units keeps its own numbers and a scale (0.0116 in a real file): the scale applies
    /// after the shift, which is in the same units. Without it such a mesh sat 86× too large, 1.5 km away.
    #[test]
    fn a_mesh_transform_scales_after_its_shift() {
        let rot = DMat3::from_cols_array(&[0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        let p = mesh_point([1.0, 0.0, 0.0], rot, DVec3::new(1470.7, 2357.7, 2.66), 0.0116);
        let want = (DVec3::new(0.0, -1.0, 0.0) + DVec3::new(1470.7, 2357.7, 2.66)) * 0.0116 * 1000.0;
        assert!((p - want).length() < 1e-9, "{p} {want}");
        assert!((p.x - 17060.12).abs() < 0.01 && (p.y - 27337.72).abs() < 0.01, "{p}");
        assert_eq!(mesh_point([1.0, 2.0, 3.0], DMat3::IDENTITY, DVec3::ZERO, 1.0), DVec3::new(1000.0, 2000.0, 3000.0));
    }

    /// A closed-in-`u` strip: `u = 0` and `u = 1` land on the same poles.
    fn wall_surface() -> NurbsSurface {
        let poles =
            [(0.0, 0.0), (1.0, 0.0), (0.0, 0.0)].into_iter().flat_map(|(x, y)| [DVec3::new(x, y, 0.0), DVec3::new(x, y, 1.0)]).collect();
        NurbsSurface {
            u_degree: 1,
            v_degree: 1,
            nu: 3,
            nv: 2,
            poles,
            weights: None,
            u_knots: vec![0.0, 0.5, 1.0],
            u_mults: vec![2, 1, 2],
            v_knots: vec![0.0, 1.0],
            v_mults: vec![2, 2],
            u_periodic: false,
            v_periodic: false,
        }
    }

    fn fin(edge: usize) -> Fin {
        Fin { edge, forward: true, pcurve: None }
    }

    /// A wall stored as two faces sharing both seam edges: one loop with the top rim, one with the bottom rim and
    /// a hole. Joining them must leave one face with both rims and keep the hole.
    #[test]
    fn two_faces_of_one_closed_wall_become_one() {
        let mut b = Brep {
            // b(0) and t(1) are the seam ends; m1(2) is on the top rim, m2(3) on the bottom.
            vertices: vec![DVec3::ZERO, DVec3::Z, DVec3::new(1.0, 0.0, 1.0), DVec3::new(1.0, 0.0, 0.0)],
            edges: vec![
                Edge { curve: None, reversed: false, start: Some(0), end: Some(1), tolerance: None }, // seam A
                Edge { curve: None, reversed: false, start: Some(1), end: Some(2), tolerance: None }, // top rim
                Edge { curve: None, reversed: false, start: Some(2), end: Some(1), tolerance: None },
                Edge { curve: None, reversed: false, start: Some(1), end: Some(0), tolerance: None }, // seam B
                Edge { curve: None, reversed: false, start: Some(0), end: Some(3), tolerance: None }, // bottom rim
                Edge { curve: None, reversed: false, start: Some(3), end: Some(0), tolerance: None },
            ],
            surfaces: vec![Surface::BSpline(wall_surface()), Surface::BSpline(wall_surface())],
            faces: vec![
                // Top rim strip: seam A, the top rim, seam B.
                Face { surface: 0, flip: false, loops: vec![vec![fin(0), fin(1), fin(2), fin(3)]], color: None },
                // The rest: both seams, the bottom rim, and a hole.
                Face { surface: 1, flip: false, loops: vec![vec![fin(3), fin(0), fin(4), fin(5)], vec![fin(1), fin(2)]], color: None },
            ],
            shells: vec![vec![0, 1]],
            ..Brep::default()
        };
        let mut ids = vec![10, 11];
        join_split_walls(&mut b, &mut ids);
        assert_eq!(b.faces.len(), 1, "the two halves join into one face");
        assert_eq!(ids, [11], "the joined face keeps the id of the face that holds the holes");
        assert_eq!(b.faces[0].loops.len(), 2, "the hole survives");
        let outer: Vec<usize> = b.faces[0].loops[0].iter().map(|f| f.edge).collect();
        assert_eq!(outer, [0, 1, 2, 3, 4, 5], "both rims and both seams, each seam once");
        assert_eq!(b.shells, vec![vec![0]]);
    }

    #[test]
    fn coincident_surfaces_are_recognised_and_shifted_ones_are_not() {
        let a = wall_surface();
        let mut c = wall_surface();
        assert!(surfaces_coincide(&a, &c));
        for pole in &mut c.poles {
            pole.x += 1.0;
        }
        assert!(!surfaces_coincide(&a, &c));
    }

    /// File data is hostile: counts that don't add up must be refused, not indexed.
    #[test]
    fn malformed_surfaces_are_refused_without_panicking() {
        let a = wall_surface();
        let mut short = wall_surface();
        short.u_degree = 9;
        assert!(!surfaces_coincide(&a, &short));
        let mut few_poles = wall_surface();
        few_poles.poles.truncate(2);
        assert!(!surfaces_coincide(&a, &few_poles));
        let mut nan = wall_surface();
        nan.u_knots[1] = f64::NAN;
        assert!(!surfaces_coincide(&nan, &a));
    }

    /// Domains outside [0, 1] are sampled inside themselves (fixed 0.25..0.75 samples would evaluate to nothing on
    /// both surfaces and look alike).
    #[test]
    fn far_apart_surfaces_on_a_shifted_domain_do_not_coincide() {
        let mut a = wall_surface();
        let mut c = wall_surface();
        for s in [&mut a, &mut c] {
            s.u_knots = vec![10.0, 10.5, 11.0];
            s.v_knots = vec![10.0, 11.0];
        }
        assert!(surfaces_coincide(&a, &c));
        for pole in &mut c.poles {
            pole.y += 5.0;
        }
        assert!(!surfaces_coincide(&a, &c));
    }

    /// A quad ring: four vertices, four line edges, four fins, returned with the first edge's index.
    fn ring(b: &mut Brep, corners: [(f64, f64, f64); 4]) -> (Vec<Fin>, usize) {
        let base_v = b.vertices.len();
        let base_e = b.edges.len();
        let mut fins = Vec::new();
        for k in 0..4 {
            let (x, y, z) = corners[k];
            let (x2, y2, z2) = corners[(k + 1) % 4];
            let start = DVec3::new(x, y, z);
            let end = DVec3::new(x2, y2, z2);
            b.vertices.push(start);
            b.curves.push(Curve::Line { origin: start, dir: end - start });
            b.edges.push(Edge {
                curve: Some(b.curves.len() - 1),
                reversed: false,
                start: Some(base_v + k),
                end: Some(base_v + (k + 1) % 4),
                tolerance: None,
            });
            fins.push(Fin { edge: base_e + k, forward: true, pcurve: None });
        }
        (fins, base_e)
    }

    #[test]
    fn rim_rings_of_a_closed_wall_get_seam_edges() {
        // The wall surface's pole columns 0 and 2 coincide, so it is closed in u. Its face holds the two rim
        // rings and a hole as closed loops; the seam corner passes through the middle of a line edge of each rim.
        let s = wall_surface();
        let corner = s.poles[0];
        let corner2 = s.poles[s.nv - 1];
        let mut b = Brep::default();
        let (bottom, bottom_base) = ring(&mut b, [(0.0, 1.0, 1.5), (1.0, 1.0, 1.5), (1.0, -1.0, 0.5), (0.0, -1.0, 0.5)]);
        let (top, _top_base) = ring(&mut b, [(0.0, 1.0, 0.5), (1.0, 1.0, 0.5), (1.0, -1.0, -0.5), (0.0, -1.0, -0.5)]);
        let (hole, _hole_base) = ring(&mut b, [(0.5, 0.1, 0.1), (0.7, 0.1, 0.1), (0.7, -0.1, 0.3), (0.5, -0.1, 0.3)]);
        b.surfaces = vec![Surface::BSpline(s)];
        b.faces = vec![Face { surface: 0, flip: false, loops: vec![bottom, top, hole], color: None }];
        b.shells = vec![vec![0]];
        // Sanity: each seam corner sits mid-edge on its rim (the fourth edge of each ring).
        let mid_bottom = b.curves[b.edges[bottom_base + 3].curve.unwrap()].clone();
        assert!(curve_nearest(&mid_bottom, corner2).unwrap().1 < 1e-9, "corner2 sits on the bottom ring's last edge");
        let curves_before = b.curves.len();
        split_wall_rings(&mut b);
        assert_eq!(b.faces[0].loops.len(), 2, "the outer wire joins the rims; the hole survives");
        assert!(loop_closes(&b, &b.faces[0].loops[0]), "the new outer wire closes");
        assert!(loop_closes(&b, &b.faces[0].loops[1]), "the hole stays closed");
        // Two distinct new seam edges over the surface's own u iso (the last new curve), from one corner to the other.
        let iso_curve = curves_before + 4;
        let seams: Vec<usize> = b.faces[0].loops[0].iter().map(|f| f.edge).filter(|e| b.edges[*e].curve == Some(iso_curve)).collect();
        assert_eq!(seams.len(), 2, "two seam fins in the outer wire");
        assert_eq!(b.edges[seams[0]].curve, b.edges[seams[1]].curve, "both seams on the surface's u iso");
        assert_eq!(b.vertices[b.edges[seams[0]].start.unwrap()], corner, "the seam starts at the corner");
        assert_eq!(b.vertices[b.edges[seams[0]].end.unwrap()], corner2, "and ends at the other corner");
    }

    /// Splitting a B-spline (plain and rational, a knot already inside or not) gives two clamped pieces that trace
    /// the curve: each piece's points are the curve's own on its side of the cut.
    #[test]
    fn a_bspline_splits_into_two_pieces_on_the_same_curve() {
        let poles = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 2.0, 0.0),
            DVec3::new(3.0, 2.5, 1.0),
            DVec3::new(4.0, -1.0, 0.5),
            DVec3::new(6.0, 0.0, 0.0),
        ];
        let curves = [
            Nurbs { degree: 3, poles: poles.clone(), weights: None, knots: vec![2.0, 3.0, 5.0], mults: vec![4, 1, 4], periodic: false },
            Nurbs {
                degree: 2,
                poles: poles.clone(),
                weights: Some(vec![1.0, 0.7, 1.3, 0.9, 1.0]),
                knots: vec![0.0, 0.4, 0.6, 1.0],
                mults: vec![3, 1, 1, 3],
                periodic: false,
            },
        ];
        for n in &curves {
            let (a, z) = (n.knots[0], n.knots[n.knots.len() - 1]);
            // A cut between knots, and one on an inner knot.
            for u in [a + (z - a) * 0.37, n.knots[1]] {
                let (left, right) = nurbs_split(n, u).unwrap();
                assert!(checked_knots(&left).is_some() && checked_knots(&right).is_some());
                assert!(nurbs_point(&left, u).unwrap().distance(nurbs_point(n, u).unwrap()) < 1e-9);
                for k in 0..=10 {
                    let f = k as f64 / 10.0;
                    let (ul, ur) = (a + (u - a) * f, u + (z - u) * f);
                    assert!(nurbs_point(&left, ul).unwrap().distance(nurbs_point(n, ul).unwrap()) < 1e-9, "left at {ul}");
                    assert!(nurbs_point(&right, ur).unwrap().distance(nurbs_point(n, ur).unwrap()) < 1e-9, "right at {ur}");
                }
            }
            assert!(nurbs_split(n, a).is_none() && nurbs_split(n, z + 1.0).is_none(), "cuts at or past an end are refused");
        }
    }

    /// Counts a file got wrong are refused, not indexed.
    #[test]
    fn malformed_curves_are_refused() {
        let bad =
            Nurbs { degree: 3, poles: vec![DVec3::ZERO; 3], weights: None, knots: vec![0.0, 1.0], mults: vec![4, 4], periodic: false };
        assert!(nurbs_point(&bad, 0.5).is_none());
        assert!(nurbs_split(&bad, 0.5).is_none());
        assert!(curve_point(&Curve::Through(vec![DVec3::ZERO]), 0.5).is_none());
        let mut b = Brep::default();
        let (bottom, _) = ring(&mut b, [(0.0, 1.0, 1.5), (1.0, 1.0, 1.5), (1.0, -1.0, 0.5), (0.0, -1.0, 0.5)]);
        let (top, _) = ring(&mut b, [(0.0, 1.0, 0.5), (1.0, 1.0, 0.5), (1.0, -1.0, -0.5), (0.0, -1.0, -0.5)]);
        let mut s = wall_surface();
        s.poles.pop();
        b.surfaces = vec![Surface::BSpline(s)];
        b.faces = vec![Face { surface: 0, flip: false, loops: vec![bottom, top], color: None }];
        let before = b.clone();
        split_wall_rings(&mut b);
        assert_eq!(b, before, "a pole grid short of its counts is left alone");
    }

    /// A rim edge whose curve runs against it (reversed) is cut too: each half still runs between the vertices its
    /// curve's ends sit on, so the new wire closes and every edge's ends lie on its curve.
    #[test]
    fn a_reversed_rim_edge_is_cut_between_the_right_vertices() {
        let s = wall_surface();
        let mut b = Brep::default();
        let (bottom, bottom_base) = ring(&mut b, [(0.0, 1.0, 1.5), (1.0, 1.0, 1.5), (1.0, -1.0, 0.5), (0.0, -1.0, 0.5)]);
        let (top, _) = ring(&mut b, [(0.0, 1.0, 0.5), (1.0, 1.0, 0.5), (1.0, -1.0, -0.5), (0.0, -1.0, -0.5)]);
        // The bottom ring's last edge (the one the seam crosses) keeps its vertices but its curve runs the other way.
        let cut = bottom_base + 3;
        let (s0, s1) = (b.vertices[b.edges[cut].start.unwrap()], b.vertices[b.edges[cut].end.unwrap()]);
        let c = b.edges[cut].curve.unwrap();
        b.curves[c] = Curve::Line { origin: s1, dir: s0 - s1 };
        b.edges[cut].reversed = true;
        b.surfaces = vec![Surface::BSpline(s)];
        b.faces = vec![Face { surface: 0, flip: false, loops: vec![bottom, top], color: None }];
        let edges_before = b.edges.len();
        split_wall_rings(&mut b);
        assert_eq!(b.faces[0].loops.len(), 1, "both rims and both seams make one wire");
        assert!(loop_closes(&b, &b.faces[0].loops[0]));
        for e in &b.edges[edges_before..] {
            let Some(Curve::Line { origin, dir }) = e.curve.map(|c| &b.curves[c]) else { continue };
            let (from, to) = (b.vertices[e.start.unwrap()], b.vertices[e.end.unwrap()]);
            let (cs, ce) = (*origin, *origin + *dir);
            let (cs, ce) = if e.reversed { (ce, cs) } else { (cs, ce) };
            assert!(from.distance(cs) < 1e-9 && to.distance(ce) < 1e-9, "edge {from}..{to} on curve {cs}..{ce}");
        }
    }

    #[test]
    fn rings_on_an_open_surface_stay_alone() {
        let mut s = wall_surface();
        // Break the closure: the last pole column moves away.
        for j in 0..s.nv {
            s.poles[(s.nu - 1) * s.nv + j] = DVec3::new(2.0, 0.0, 0.0);
        }
        let mut b = Brep::default();
        let (bottom, _base) = ring(&mut b, [(0.0, 1.0, 1.5), (1.0, 1.0, 1.5), (1.0, -1.0, 0.5), (0.0, -1.0, 0.5)]);
        let (top, _base) = ring(&mut b, [(0.0, 1.0, 0.5), (1.0, 1.0, 0.5), (1.0, -1.0, -0.5), (0.0, -1.0, -0.5)]);
        b.surfaces = vec![Surface::BSpline(s)];
        b.faces = vec![Face { surface: 0, flip: false, loops: vec![bottom, top], color: None }];
        b.shells = vec![vec![0]];
        let (edges, curves, loops) = (b.edges.len(), b.curves.len(), b.faces[0].loops.len());
        split_wall_rings(&mut b);
        assert_eq!(b.edges.len(), edges, "an open surface's rings are left alone");
        assert_eq!(b.curves.len(), curves);
        assert_eq!(b.faces[0].loops.len(), loops);
    }
}
