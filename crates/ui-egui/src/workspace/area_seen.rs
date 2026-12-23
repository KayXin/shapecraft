//! Which faces show in the view, for an Area Selection of what can be seen: every shown body drawn into a small grid of
//! face numbers, nearest first.

use std::collections::HashMap;
use std::sync::Arc;

use glam::{DVec2, DVec3};
use shapecraft_doc::ItemId;
use shapecraft_render::{Camera, DisplayMode};

use super::Workspace;

/// Screen points between two samples.
const STEP: f64 = 2.0;
/// Faces no larger than this on screen (square points) can fall between the samples: they're looked up one by one.
const SMALL: f64 = 64.0;
const NOTHING: u32 = u32::MAX;

/// What a [`Seen`] was made from: it lasts while the view and the model stay the same.
#[derive(Clone, PartialEq, Debug)]
struct Key {
    eye: [DVec3; 3],
    ortho: f64,
    wide: f64,
    size: DVec2,
    revision: u64,
    section: Option<(DVec3, DVec3)>,
}

#[derive(Debug)]
pub struct Seen {
    key: Key,
    cols: usize,
    rows: usize,
    /// The face nearest the viewer at each sample.
    ids: Vec<u32>,
    faces: HashMap<(ItemId, u32), u32>,
    /// Small faces that show although no sample met them, by number: the middle of the part that does.
    small: HashMap<u32, DVec2>,
}

impl Seen {
    /// Whether some of `face` shows between the corners `min` and `max` (points in the view).
    pub fn shows(&self, body: ItemId, face: u32, min: DVec2, max: DVec2) -> bool {
        let Some(&id) = self.faces.get(&(body, face)) else { return false };
        if self.small.get(&id).is_some_and(|p| p.cmpge(min).all() && p.cmple(max).all()) {
            return true;
        }
        let cell = |v: f64, n: usize| ((v / STEP).max(0.0) as usize).min(n);
        let (x0, x1) = (cell(min.x, self.cols), cell(max.x + STEP, self.cols));
        let (y0, y1) = (cell(min.y, self.rows), cell(max.y + STEP, self.rows));
        (y0..y1).any(|y| self.ids[y * self.cols + x0..y * self.cols + x1.max(x0)].contains(&id))
    }
}

struct Tri {
    id: u32,
    p: [DVec2; 3],
    /// Grows towards the viewer, evenly over the screen.
    near: [f64; 3],
    world: [DVec3; 3],
}

/// Twice the signed area of a triangle.
fn twice(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b - a).perp_dot(c - a)
}

fn draw(key: Key, camera: &Camera, doc: &shapecraft_doc::Document) -> Seen {
    let size = key.size;
    let (cols, rows) = ((size.x / STEP).ceil().clamp(1.0, 8192.0) as usize, (size.y / STEP).ceil().clamp(1.0, 8192.0) as usize);
    let mut ids = vec![NOTHING; cols * rows];
    let mut depth = vec![f64::NEG_INFINITY; cols * rows];
    let mut faces: HashMap<(ItemId, u32), u32> = HashMap::new();
    let mut areas: Vec<f64> = Vec::new();
    let mut tris: Vec<Tri> = Vec::new();
    let ortho = camera.is_ortho();
    let nearness = |d: f64| if ortho { -d } else { 1.0 / d.max(1e-9) };
    let removed = |p: DVec3| key.section.is_some_and(|(o, n)| (p - o).dot(n) > 0.0);
    for body in doc.bodies.iter().filter(|b| b.visible) {
        let m = &body.mesh;
        let at: Vec<Option<(DVec2, f64)>> = m
            .positions
            .iter()
            .map(|p| camera.project(DVec3::from(p.map(f64::from)), size).filter(|(s, d)| s.is_finite() && d.is_finite()))
            .collect();
        for (t, tri) in m.indices.as_chunks::<3>().0.iter().enumerate() {
            let corner =
                |k: usize| Some((at.get(tri[k] as usize).copied().flatten()?, DVec3::from(m.positions[tri[k] as usize].map(f64::from))));
            let (Some((a, wa)), Some((b, wb)), Some((c, wc))) = (corner(0), corner(1), corner(2)) else { continue };
            let next = faces.len() as u32;
            let id = *faces.entry((body.id, m.triangle_faces.get(t).copied().unwrap_or(0))).or_insert(next);
            if id == next {
                areas.push(0.0);
            }
            let whole = twice(a.0, b.0, c.0);
            if whole.abs() < 1e-9 {
                continue;
            }
            areas[id as usize] += whole.abs() / 2.0;
            let tri = Tri { id, p: [a.0, b.0, c.0], near: [nearness(a.1), nearness(b.1), nearness(c.1)], world: [wa, wb, wc] };
            fill(&tri, whole, cols, rows, &mut ids, &mut depth, &removed);
            tris.push(tri);
        }
    }
    let mut met = vec![false; areas.len()];
    for id in ids.iter().filter(|i| **i != NOTHING) {
        met[*id as usize] = true;
    }
    // A small face no sample met shows when nothing is in front of the middle of one of its triangles.
    let mut small: HashMap<u32, DVec2> = HashMap::new();
    for t in tris.iter().filter(|t| !met[t.id as usize] && (0.5..SMALL).contains(&areas[t.id as usize])) {
        let mid = (t.p[0] + t.p[1] + t.p[2]) / 3.0;
        if small.contains_key(&t.id) || mid.x < 0.0 || mid.y < 0.0 || removed((t.world[0] + t.world[1] + t.world[2]) / 3.0) {
            continue;
        }
        let (x, y) = ((mid.x / STEP) as usize, (mid.y / STEP) as usize);
        if x >= cols || y >= rows {
            continue;
        }
        let near = (t.near[0] + t.near[1] + t.near[2]) / 3.0;
        // As close as the edges are judged: the surface around it isn't in front of it.
        let slack = if ortho { camera.distance * 0.002 } else { near * 0.002 };
        if near + slack >= depth[y * cols + x] {
            small.insert(t.id, mid);
        }
    }
    Seen { key, cols, rows, ids, faces, small }
}

/// Draws one triangle over what is farther away.
fn fill(t: &Tri, whole: f64, cols: usize, rows: usize, ids: &mut [u32], depth: &mut [f64], removed: &impl Fn(DVec3) -> bool) {
    let [a, b, c] = t.p;
    let lo = a.min(b).min(c);
    let hi = a.max(b).max(c);
    // Samples sit in the middle of their cells.
    let first = |v: f64| (v / STEP - 0.5).ceil().max(0.0) as usize;
    let end = |v: f64, n: usize| ((v / STEP - 0.5).floor() + 1.0).clamp(0.0, n as f64) as usize;
    for y in first(lo.y)..end(hi.y, rows) {
        for x in first(lo.x)..end(hi.x, cols) {
            let p = DVec2::new((x as f64 + 0.5) * STEP, (y as f64 + 0.5) * STEP);
            let (u, v) = (twice(p, b, c) / whole, twice(a, p, c) / whole);
            let w = 1.0 - u - v;
            if u < 0.0 || v < 0.0 || w < 0.0 {
                continue;
            }
            let near = u * t.near[0] + v * t.near[1] + w * t.near[2];
            let i = y * cols + x;
            if near > depth[i] && !removed(t.world[0] * u + t.world[1] * v + t.world[2] * w) {
                (ids[i], depth[i]) = (t.id, near);
            }
        }
    }
}

impl Workspace {
    /// The faces that show, when a box takes only those: solid shading hides what is behind. X-Ray, Wireframe and Show
    /// Hidden Edges show everything, so there a box takes everything (`None`).
    pub(super) fn faces_seen(&self) -> Option<Arc<Seen>> {
        if matches!(self.display, DisplayMode::XRay | DisplayMode::Wireframe) || self.view_opts.hidden_edges {
            return None;
        }
        let (right, up) = self.camera.basis();
        let key = Key {
            eye: [self.camera.eye(), right, up],
            ortho: self.camera.ortho_amount(),
            wide: self.camera.distance,
            size: self.size(),
            revision: self.session.revision,
            section: self.section.map(|s| (s.origin(), s.normal)),
        };
        let mut kept = self.area_seen.borrow_mut();
        if let Some(seen) = kept.as_ref().filter(|s| s.key == key) {
            return Some(seen.clone());
        }
        let seen = Arc::new(draw(key, &self.camera, &self.session.doc));
        *kept = Some(seen.clone());
        Some(seen)
    }
}
