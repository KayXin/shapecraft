//! 3D printing: checks on how a body will print (overhangs, bridges, islands, thin walls, gaps, clearances, the
//! plate), the best way to lay it down, fixes that save support (teardrop holes, a chamfered base), a fit-test
//! coupon, printers and real spool colours.

pub mod analysis;
pub mod bambu;
pub mod mesh;
pub mod objects;
pub mod orient;
pub mod plates;
pub mod printers;
pub mod spools;

use glam::{DQuat, DVec3};

use shapecraft_doc::ItemId;
use shapecraft_kernel::{Axis, BoolOp, Mesh, SubShape};

use crate::{EngineError, Result, Session};

/// The turn that lays `down` (a direction in the model) onto the plate.
pub fn pose_for(down: DVec3) -> DQuat {
    shapecraft_doc::print::pose_with_down(down)
}

/// A mesh turned by `q`, then moved so it sits on the plate (lowest point at z = 0) centred on `at` (x, y).
pub fn posed_mesh(mesh: &Mesh, q: DQuat, at: Option<(f64, f64)>) -> Mesh {
    let turn = |p: &[f32; 3]| q * DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    let turned: Vec<DVec3> = mesh.positions.iter().map(turn).collect();
    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for p in &turned {
        if p.is_finite() {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    let shift = if lo.is_finite() {
        match at {
            Some((x, y)) => DVec3::new(x - (lo.x + hi.x) * 0.5, y - (lo.y + hi.y) * 0.5, -lo.z),
            None => DVec3::new(0.0, 0.0, -lo.z),
        }
    } else {
        DVec3::ZERO
    };
    let f = |v: DVec3| [v.x as f32, v.y as f32, v.z as f32];
    Mesh {
        positions: turned.iter().map(|p| f(*p + shift)).collect(),
        normals: mesh.normals.iter().map(|n| f(q * DVec3::new(f64::from(n[0]), f64::from(n[1]), f64::from(n[2])))).collect(),
        indices: mesh.indices.clone(),
        triangle_faces: mesh.triangle_faces.clone(),
        edges: mesh.edges.iter().map(|l| l.iter().map(|p| f(turn(p) + shift)).collect()).collect(),
        edge_ids: mesh.edge_ids.clone(),
        edge_faces: mesh.edge_faces.clone(),
        bounds_cache: Default::default(),
        smooth_cache: Default::default(),
    }
}

/// A hole that would print better as a teardrop: a round hole lying on its side.
#[derive(Clone, Debug, serde::Serialize)]
pub struct SideHole {
    pub face: u32,
    pub radius: f64,
    pub center: DVec3,
    pub axis: DVec3,
}

/// The round holes of `body` that lie on their side in its print pose (radius at least `min_r`).
pub fn side_holes(s: &Session, body: ItemId, min_r: f64) -> Result<Vec<SideHole>> {
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    if b.is_mesh() {
        return Ok(Vec::new());
    }
    let up = s.doc.print.pose(body).inverse() * DVec3::Z;
    let mut by_face: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (t, f) in b.mesh.triangle_faces.iter().enumerate() {
        by_face.entry(*f).or_default().push(t);
    }
    let mut out = Vec::new();
    let mut faces: Vec<u32> = by_face.keys().copied().collect();
    faces.sort_unstable();
    for face in faces.into_iter().take(5000) {
        let Some(h) = hole_of(s, &b.shape, &b.mesh, face, &by_face[&face])? else { continue };
        if h.radius >= min_r && h.axis.dot(up).abs() < 0.3 {
            out.push(h);
        }
    }
    Ok(out)
}

/// A face that is a full round hole (the inside of a cylinder): its axis, radius and middle.
fn hole_of(s: &Session, shape: &shapecraft_kernel::Shape, mesh: &Mesh, face: u32, tris: &[usize]) -> Result<Option<SideHole>> {
    // Most faces are ruled out by their mesh alone, before asking the kernel (a second or more on a face-heavy part).
    if !could_be_round(mesh, tris) || s.kernel.face_plane(shape, face)?.is_some() {
        return Ok(None);
    }
    let Some(axis) = s.kernel.axis_of(shape, SubShape::Face(face))? else { return Ok(None) };
    let dir = axis.dir.normalize_or_zero();
    if dir == DVec3::ZERO {
        return Ok(None);
    }
    let (mut radii, mut inward, mut ts, mut angles) = (Vec::new(), 0usize, Vec::new(), Vec::new());
    let ref_x = dir.any_orthonormal_vector();
    let ref_y = dir.cross(ref_x);
    for &t in tris {
        for k in 0..3 {
            let Some(&i) = mesh.indices.get(t * 3 + k) else { continue };
            let (Some(p), Some(n)) = (mesh.positions.get(i as usize), mesh.normals.get(i as usize)) else { continue };
            let p = DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            let n = DVec3::new(f64::from(n[0]), f64::from(n[1]), f64::from(n[2]));
            let rel = p - axis.origin;
            let along = rel.dot(dir);
            let radial = rel - dir * along;
            radii.push(radial.length());
            ts.push(along);
            angles.push(radial.dot(ref_y).atan2(radial.dot(ref_x)));
            if n.dot(radial) < 0.0 {
                inward += 1;
            }
        }
    }
    if radii.is_empty() || inward * 2 < radii.len() {
        return Ok(None);
    }
    let r = radii.iter().sum::<f64>() / radii.len() as f64;
    // A cylinder, not a cone or a torus: every point at the same distance from the axis.
    if radii.iter().any(|v| (v - r).abs() > r * 0.02 + 0.01) {
        return Ok(None);
    }
    // All the way round (no gaps of more than 60° between points).
    angles.sort_by(f64::total_cmp);
    let full = angles.windows(2).all(|w| w[1] - w[0] < 1.05)
        && angles.first().zip(angles.last()).is_some_and(|(a, b)| a + std::f64::consts::TAU - b < 1.05);
    if !full {
        return Ok(None);
    }
    let (t0, t1) = ts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
    let center = axis.origin + dir * ((t0 + t1) * 0.5);
    Ok(Some(SideHole { face, radius: r, center, axis: dir * (t1 - t0) }))
}

/// Whether a face's mesh could be a round hole: its normals turn (it isn't flat), all square to one axis.
fn could_be_round(mesh: &Mesh, tris: &[usize]) -> bool {
    let normals: Vec<DVec3> = tris
        .iter()
        .flat_map(|t| (0..3).filter_map(move |k| mesh.indices.get(t * 3 + k)))
        .filter_map(|i| mesh.normals.get(*i as usize))
        .map(|n| DVec3::new(f64::from(n[0]), f64::from(n[1]), f64::from(n[2])).normalize_or_zero())
        .filter(|n| *n != DVec3::ZERO)
        .collect();
    let Some(&n0) = normals.first() else { return false };
    let Some(far) = normals.iter().copied().min_by(|a, b| a.dot(n0).total_cmp(&b.dot(n0))) else { return false };
    // A full hole turns its normals well past a right angle.
    if far.dot(n0) > 0.0 {
        return false;
    }
    let axis = n0.cross(far).normalize_or_zero();
    // Opposite normals (a hole's two sides) leave the axis to a third normal.
    let axis = if axis == DVec3::ZERO {
        normals
            .iter()
            .map(|n| n0.cross(*n))
            .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .unwrap_or(DVec3::ZERO)
            .normalize_or_zero()
    } else {
        axis
    };
    axis != DVec3::ZERO && normals.iter().all(|n| n.dot(axis).abs() < 0.1)
}

/// Cuts a teardrop (or flat) roof into a round hole on its side, so it prints without support.
pub fn teardrop(s: &Session, body: ItemId, face: u32, flat: bool) -> Result<shapecraft_kernel::Shape> {
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    if b.is_mesh() {
        return Err(EngineError::NotAvailable("a mesh body's holes can't be changed".into()));
    }
    let tris: Vec<usize> = b.mesh.triangle_faces.iter().enumerate().filter(|(_, f)| **f == face).map(|(t, _)| t).collect();
    let h = hole_of(s, &b.shape, &b.mesh, face, &tris)?
        .ok_or_else(|| EngineError::NotAvailable(format!("face {} of {} isn't a round hole", face + 1, b.name)))?;
    let len = h.axis.length();
    let dir = h.axis / len.max(1e-12);
    let up_world = s.doc.print.pose(body).inverse() * DVec3::Z;
    let u = (up_world - dir * up_world.dot(dir)).normalize_or_zero();
    if u == DVec3::ZERO || len <= 1e-6 {
        return Err(EngineError::NotAvailable("this hole stands upright: it prints without support".into()));
    }
    let side = dir.cross(u);
    let r = h.radius;
    let start = h.center - h.axis * 0.5;
    // The roof's sides meet the circle a little below where they'd touch it, so the cut crosses the hole's wall
    // cleanly; they lean 50° from level, which needs no support.
    let a = 40f64.to_radians();
    let t_plus = start + (u * a.cos() + side * a.sin()) * r;
    let t_minus = start + (u * a.cos() - side * a.sin()) * r;
    let apex = start + u * (r * a.cos() + r * a.sin() * 50f64.to_radians().tan());
    let pts = if flat {
        let top = start + u * (r * 1.04);
        let k = |t: DVec3| t + (apex - t) * (((top - t).dot(u)) / (apex - t).dot(u)).clamp(0.0, 1.0);
        vec![start, t_plus, k(t_plus), k(t_minus), t_minus]
    } else {
        vec![start, t_plus, apex, t_minus]
    };
    let roof = s.kernel.extrude_polygon(&pts, h.axis)?;
    Ok(s.kernel.boolean(BoolOp::Subtract, &b.shape, &roof)?)
}

/// The edges along the bottom of a body in its print pose (where the first layer is).
pub fn base_edges(s: &Session, body: ItemId) -> Result<Vec<u32>> {
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    let q = s.doc.print.pose(body);
    let z = |p: &[f32; 3]| (q * DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))).z;
    let low = b.mesh.positions.iter().map(z).fold(f64::INFINITY, f64::min);
    if !low.is_finite() {
        return Ok(Vec::new());
    }
    let mut out: Vec<u32> = b
        .mesh
        .edges
        .iter()
        .zip(&b.mesh.edge_ids)
        .filter(|(line, _)| !line.is_empty() && line.iter().all(|p| z(p) <= low + 0.01))
        .map(|(_, id)| *id)
        .collect();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The fit-test coupon: a bar with a hole for each clearance (smallest on the left, a notch per step beside each)
/// and a peg of `diameter` to try in them. Built beside the model, on the plate.
pub fn fit_test(s: &Session, diameter: f64, clearances: &[f64]) -> Result<(shapecraft_kernel::Shape, shapecraft_kernel::Shape)> {
    let k = &s.kernel;
    let n = clearances.len();
    let biggest = clearances.iter().fold(0.0f64, |a, b| a.max(*b));
    let pitch = diameter + biggest * 2.0 + 4.0;
    let (len, width, height) = (pitch * n as f64 + 2.0, diameter + 10.0, 5.0);
    // Beside whatever is there already.
    let x0 = s.doc.bodies.iter().filter_map(|b| b.mesh.bounds()).map(|(_, hi)| f64::from(hi[0])).fold(f64::NEG_INFINITY, f64::max);
    let x0 = if x0.is_finite() { x0 + 10.0 } else { 0.0 };
    let mut bar = k.make_box(DVec3::new(x0, 0.0, 0.0), DVec3::new(len, width, height))?;
    let mut tools = Vec::new();
    for (i, c) in clearances.iter().enumerate() {
        let cx = x0 + 1.0 + pitch * (i as f64 + 0.5);
        tools.push(k.extrude_circle(DVec3::new(cx, width * 0.5 + 1.0, -1.0), diameter * 0.5 + c, DVec3::Z * (height + 2.0))?);
        // Notches along the front edge count the steps: one for the tightest.
        for j in 0..=i.min(9) {
            let nx = cx - (i.min(9) as f64) * 0.75 + j as f64 * 1.5 - 0.3;
            tools.push(k.make_box(DVec3::new(nx, -0.5, height - 1.0), DVec3::new(0.6, 2.0, 2.0))?);
        }
    }
    for t in &tools {
        bar = k.boolean(BoolOp::Subtract, &bar, t)?;
    }
    let peg_at = DVec3::new(x0 + diameter * 0.5 + 1.0, width + 6.0 + diameter * 0.5, 0.0);
    let peg = k.extrude_circle(peg_at, diameter * 0.5, DVec3::Z * (height + 8.0))?;
    // A grip on the peg so it's easy to pull back out.
    let grip = k.make_box(peg_at + DVec3::new(-diameter * 0.5 - 2.0, -1.5, height + 5.0), DVec3::new(diameter + 4.0, 3.0, 3.0))?;
    let peg = k.boolean(BoolOp::Union, &peg, &grip)?;
    Ok((bar, peg))
}

/// The bodies `ids` gathered into print objects (inlays with the body they sit in, and as joined or parted by hand).
pub fn print_objects(s: &Session, ids: &[ItemId]) -> Vec<objects::ObjectSpec> {
    let found: Vec<ItemId> = ids.iter().copied().filter(|id| s.doc.body(*id).is_some()).collect();
    let meshes: Vec<mesh::PMesh> =
        found.iter().filter_map(|id| s.doc.body(*id)).map(|b| mesh::PMesh::new(&b.mesh, DQuat::IDENTITY)).collect();
    let list: Vec<(ItemId, ItemId, analysis::Clearance)> =
        analysis::clearances(&meshes, objects::TOUCH, 0.1).into_iter().map(|c| (found[c.a], found[c.b], c)).collect();
    objects::group(&s.doc, &found, &objects::touching(&list))
}

/// The bodies `ids` as print objects on the printer's plates, each in its print pose: as the Print workspace shows
/// them and as they go to the slicer.
pub fn print_layout(s: &Session, ids: &[ItemId], bed: [f64; 3], slots: usize) -> plates::Layout {
    let objs = print_objects(s, ids);
    plates::layout(&s.doc, &objs, &|id| s.doc.print.pose(id), bed, slots)
}

/// An axis through a hole, for callers that want one.
pub fn hole_axis(h: &SideHole) -> Axis {
    Axis::new(h.center - h.axis * 0.5, h.axis.normalize_or_zero())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_posed_mesh_sits_on_the_plate() {
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 5.0], [10.0, 0.0, 5.0], [0.0, 4.0, 9.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            triangle_faces: vec![0],
            ..Default::default()
        };
        let m = posed_mesh(&mesh, pose_for(DVec3::X), Some((100.0, 100.0)));
        let (lo, hi) = m.bounds().unwrap_or_default();
        assert!(lo[2].abs() < 1e-5, "{lo:?}");
        assert!(((lo[0] + hi[0]) * 0.5 - 100.0).abs() < 1e-4);
    }
}
