use std::collections::HashMap;
use std::io::Write;

use crate::{KernelError, Result};

/// Display triangles plus feature edges, with the B-rep face each triangle came from.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// One entry per triangle: index of the source face in the shape's face order.
    pub triangle_faces: Vec<u32>,
    /// Polylines along the shape's edges, for drawing outlines.
    pub edges: Vec<Vec<[f32; 3]>>,
    /// The shape's edge index for each polyline in `edges`.
    pub edge_ids: Vec<u32>,
    /// The (up to two) faces each polyline in `edges` borders; `u32::MAX` where there is none.
    pub edge_faces: Vec<[u32; 2]>,
    /// What `bounds` found. A mesh doesn't change once it's made and shared, so it's worked out once.
    pub bounds_cache: std::sync::OnceLock<Option<([f32; 3], [f32; 3])>>,
    /// What `smooth_edges` found, worked out once as well.
    pub smooth_cache: std::sync::OnceLock<Vec<bool>>,
}

/// Faces that turn less than this across an edge run on smoothly there: a font's curves meet a few degrees off.
pub const SMOOTH_COS: f32 = 0.985; // 10°

impl Mesh {
    /// The same mesh somewhere else.
    pub fn placed(&self, at: &crate::Place) -> Mesh {
        let to = |p: &[f32; 3], shift: glam::DVec3| (at.rot * glam::DVec3::from_array(p.map(f64::from)) + shift).as_vec3().to_array();
        Mesh {
            positions: self.positions.iter().map(|p| to(p, at.shift)).collect(),
            normals: self.normals.iter().map(|n| to(n, glam::DVec3::ZERO)).collect(),
            edges: self.edges.iter().map(|line| line.iter().map(|p| to(p, at.shift)).collect()).collect(),
            bounds_cache: Default::default(),
            ..self.clone()
        }
    }

    /// The smallest box around the triangles and edges (corners low, high); `None` when there's nothing or it isn't finite.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        *self.bounds_cache.get_or_init(|| {
            let mut points = self.positions.iter().chain(self.edges.iter().flatten());
            let first = *points.next()?;
            let (lo, hi) = points.fold((first, first), |(mut lo, mut hi), p| {
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
                (lo, hi)
            });
            lo.iter().chain(&hi).all(|v| v.is_finite()).then_some((lo, hi))
        })
    }

    /// Where two faces meet: for each pair (smaller first), the corners they share, as an index into `positions` in
    /// each. Neighbours are cut into triangles from the same points, which `edges` needn't go through.
    pub fn seams(&self) -> HashMap<[u32; 2], Vec<[u32; 2]>> {
        let bits = |p: &[f32; 3]| p.map(|v| (v + 0.0).to_bits());
        let mut at: HashMap<[u32; 3], Vec<(u32, u32)>> = HashMap::new();
        for (tri, &face) in self.indices.as_chunks::<3>().0.iter().zip(&self.triangle_faces) {
            for &i in tri {
                let Some(p) = self.positions.get(i as usize) else { continue };
                let here = at.entry(bits(p)).or_default();
                if !here.iter().any(|(f, _)| *f == face) {
                    here.push((face, i));
                }
            }
        }
        let mut out: HashMap<[u32; 2], Vec<[u32; 2]>> = HashMap::new();
        for here in at.values().filter(|h| h.len() > 1) {
            for (k, x) in here.iter().enumerate() {
                for y in &here[k + 1..] {
                    let (x, y) = if x.0 < y.0 { (x, y) } else { (y, x) };
                    out.entry([x.0, y.0]).or_default().push([x.1, y.1]);
                }
            }
        }
        out
    }

    /// For each polyline in `edges`, whether its two faces run on smoothly across it, all along: where a round meets the
    /// flat it came from, or two pieces of a curved wall. Read off the normals both faces have at their shared corners.
    pub fn smooth_edges(&self) -> &[bool] {
        self.smooth_cache.get_or_init(|| {
            let seams = self.seams();
            let v = |p: &[f32; 3]| glam::Vec3::from_array(*p);
            let off = |line: &[[f32; 3]], p: glam::Vec3| {
                let one = |w: &[[f32; 3]]| {
                    let (a, d) = (v(&w[0]), v(&w[1]) - v(&w[0]));
                    let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                    p.distance(a + d * t)
                };
                line.windows(2).map(one).fold(f32::INFINITY, f32::min)
            };
            let mut lines: HashMap<[u32; 2], Vec<usize>> = HashMap::new();
            for (k, &[a, b]) in self.edge_faces.iter().enumerate().take(self.edges.len()) {
                if a != b && a != u32::MAX && b != u32::MAX {
                    lines.entry([a.min(b), a.max(b)]).or_default().push(k);
                }
            }
            let mut met = vec![0usize; self.edges.len()];
            let mut sharp = vec![false; self.edges.len()];
            for (pair, ks) in &lines {
                for [i, j] in seams.get(pair).into_iter().flatten() {
                    let (Some(p), Some(n), Some(m)) =
                        (self.positions.get(*i as usize), self.normals.get(*i as usize), self.normals.get(*j as usize))
                    else {
                        continue;
                    };
                    let dot = v(n).dot(v(m));
                    // Faces that meet along several lines: a corner counts for the nearest, or both where they join.
                    let near = |k: usize| if ks.len() > 1 { off(&self.edges[k], v(p)) } else { 0.0 };
                    let least = ks.iter().map(|k| near(*k)).fold(f32::INFINITY, f32::min);
                    for &k in ks.iter().filter(|k| near(**k) <= least * 1.001) {
                        met[k] += 1;
                        sharp[k] |= dot.is_nan() || dot <= SMOOTH_COS;
                    }
                }
            }
            met.iter().zip(&sharp).map(|(n, sharp)| *n > 1 && !sharp).collect()
        })
    }

    /// Volume (closed triangles), area and centroid of the triangles, summed in f64: signed tetrahedra from the
    /// origin for the volume. The centroid is the volume's, or the surface's when nothing is enclosed.
    pub fn mass_props(&self) -> crate::MassProps {
        let p =
            |i: u32| self.positions.get(i as usize).map_or(glam::DVec3::ZERO, |v| glam::DVec3::new(v[0].into(), v[1].into(), v[2].into()));
        let (mut volume, mut area, mut moment, mut area_moment) = (0.0, 0.0, glam::DVec3::ZERO, glam::DVec3::ZERO);
        for tri in self.indices.as_chunks::<3>().0 {
            let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
            let v = a.dot(b.cross(c)) / 6.0;
            volume += v;
            moment += v * (a + b + c) / 4.0;
            let t = 0.5 * (b - a).cross(c - a).length();
            area += t;
            area_moment += t * (a + b + c) / 3.0;
        }
        let centroid = if volume.abs() > 1e-12 * area.max(1.0).powf(1.5) {
            moment / volume
        } else if area > 0.0 {
            area_moment / area
        } else {
            glam::DVec3::ZERO
        };
        crate::MassProps { volume, area, centroid }
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Writes binary STL.
    pub fn write_stl(&self, mut out: impl Write) -> Result<()> {
        let io = |e: std::io::Error| KernelError::Io(e.to_string());
        let count = u32::try_from(self.triangle_count()).map_err(|_| KernelError::InvalidInput("too many triangles for STL".into()))?;
        let mut header = [0u8; 80];
        let tag = b"ShapeCraft binary STL";
        header[..tag.len()].copy_from_slice(tag);
        out.write_all(&header).map_err(io)?;
        out.write_all(&count.to_le_bytes()).map_err(io)?;
        for tri in self.indices.as_chunks::<3>().0 {
            let p = |i: u32| self.positions.get(i as usize).copied().unwrap_or_default();
            let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
            let n = face_normal(a, b, c);
            for v in [n, a, b, c] {
                for f in v {
                    out.write_all(&f.to_le_bytes()).map_err(io)?;
                }
            }
            out.write_all(&[0, 0]).map_err(io)?;
        }
        Ok(())
    }
}

fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 0.0 && len.is_finite() { [n[0] / len, n[1] / len, n[2] / len] } else { [0.0; 3] }
}

#[cfg(test)]
mod bounds_tests {
    use super::*;

    #[test]
    fn bounds_cover_triangles_and_edges() {
        assert_eq!(Mesh::default().bounds(), None);
        let mesh = Mesh { positions: vec![[1.0, 2.0, 3.0], [0.0, 5.0, 1.0]], edges: vec![vec![[-1.0, 0.0, 9.0]]], ..Default::default() };
        assert_eq!(mesh.bounds(), Some(([-1.0, 0.0, 1.0], [1.0, 5.0, 9.0])));
        let broken = Mesh { positions: vec![[f32::NAN, 0.0, 0.0], [f32::INFINITY, 0.0, 0.0]], ..Default::default() };
        assert_eq!(broken.bounds(), None);
    }
}
