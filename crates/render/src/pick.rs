use glam::{DVec2, DVec3};
use shapecraft_doc::{Body, Document, ItemId, Pick, Sketch, SketchPlane};

use crate::Camera;

pub struct PickContext<'a> {
    pub doc: &'a Document,
    pub active_sketch: Option<ItemId>,
    pub camera: &'a Camera,
    pub size: DVec2,
    /// Section View plane (origin, normal toward the removed side): hits there don't count.
    pub section: Option<(DVec3, DVec3)>,
    /// How much wider than a mouse's the reach for edges and curves is: 1 for a mouse, more for a pencil or a finger.
    pub slop: f64,
    /// What is lit up now (the hover). With `slop` > 1 it holds on until the pointer is well away from it, so a
    /// pencil tap picks what it showed rather than its neighbour, as on a tablet app.
    pub prefer: Option<Pick>,
}

impl<'a> PickContext<'a> {
    pub fn new(doc: &'a Document, camera: &'a Camera, size: DVec2) -> Self {
        Self { doc, active_sketch: None, camera, size, section: None, slop: 1.0, prefer: None }
    }

    /// The reach for `pick` (base pixels): wider for the lit-up one, which also wins ties against what's a little nearer.
    fn reach(&self, base: f64, pick: Pick) -> (f64, f64) {
        if self.slop > 1.0 && self.prefer == Some(pick) { (base * self.slop * STICK, 0.45) } else { (base * self.slop, 1.0) }
    }
}

const EDGE_PX: f64 = 6.0;
const SKETCH_PX: f64 = 7.0;
/// How much farther than its reach the lit-up edge or curve holds on (pencil/finger only).
const STICK: f64 = 1.8;

fn v3(p: [f32; 3]) -> DVec3 {
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

/// Möller–Trumbore; returns the distance along the ray.
fn ray_triangle(o: DVec3, d: DVec3, a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some(t)
}

fn segment_distance(p: DVec2, a: DVec2, b: DVec2) -> (f64, f64) {
    let ab = b - a;
    let len2 = ab.length_squared();
    let t = if len2 > 0.0 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    ((a + ab * t).distance(p), t)
}

fn sketch_entity_under(ctx: &PickContext, sketch: &Sketch, cursor: DVec2) -> Option<u32> {
    nearest_entity(ctx, sketch, cursor).map(|(_, i)| i)
}

/// The sketch's curve under the cursor and how many pixels away it is.
fn nearest_entity(ctx: &PickContext, sketch: &Sketch, cursor: DVec2) -> Option<(f64, u32)> {
    let mut best: Option<(f64, u32)> = None;
    for (i, e) in sketch.entities.iter().enumerate() {
        let (reach, weight) = ctx.reach(SKETCH_PX, Pick::SketchEntity { sketch: sketch.id, entity: i as u32 });
        for outline in e.outlines() {
            let pts: Vec<DVec2> =
                outline.iter().filter_map(|p| ctx.camera.project(sketch.plane.to_world(*p), ctx.size).map(|(s, _)| s)).collect();
            for w in pts.windows(2) {
                let (d, _) = segment_distance(cursor, w[0], w[1]);
                if d < reach && best.is_none_or(|(bd, _)| d * weight < bd) {
                    best = Some((d * weight, i as u32));
                }
            }
        }
    }
    best
}

/// Whether a ray can reach a body at all: picking tests every triangle otherwise, and this runs each frame for what's under
/// the cursor, so a model of many bodies would spend its frame there.
fn ray_meets(bounds: Option<([f32; 3], [f32; 3])>, o: DVec3, d: DVec3) -> bool {
    let Some((lo, hi)) = bounds else { return false };
    let (mut near, mut far) = (f64::NEG_INFINITY, f64::INFINITY);
    for i in 0..3 {
        let (a, b) = (lo[i] as f64 - o[i], hi[i] as f64 - o[i]);
        if d[i] == 0.0 {
            if a > 0.0 || b < 0.0 {
                return false;
            }
        } else {
            let (t1, t2) = (a / d[i], b / d[i]);
            near = near.max(t1.min(t2));
            far = far.min(t1.max(t2));
        }
    }
    near <= far && far >= 0.0
}

/// Whether the cursor can be within `px` of a body's outline on screen. Unsure (part of it behind the viewer) counts as yes.
fn near_on_screen(ctx: &PickContext, body: &Body, cursor: DVec2, px: f64) -> bool {
    let Some((lo, hi)) = body.mesh.bounds() else { return false };
    let (mut min, mut max) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for corner in 0..8 {
        let pick = |i: usize| if corner >> i & 1 == 0 { lo[i] } else { hi[i] };
        let Some((p, _)) = ctx.camera.project(v3([pick(0), pick(1), pick(2)]), ctx.size) else { return true };
        min = min.min(p);
        max = max.max(p);
    }
    cursor.x >= min.x - px && cursor.x <= max.x + px && cursor.y >= min.y - px && cursor.y <= max.y + px
}

/// The nearest visible face along a ray: distance, body, face.
fn nearest_face(ctx: &PickContext, o: DVec3, d: DVec3) -> Option<(f64, ItemId, u32)> {
    let mut face_hit = None;
    for body in ctx.doc.bodies.iter().filter(|b| b.visible && ray_meets(b.mesh.bounds(), o, d)) {
        for (t, tri) in body.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            nearer_face(ctx, body, t, tri, (o, d), &mut face_hit);
        }
    }
    face_hit
}

/// Keeps triangle `t` of a body in `hit` when the ray meets it before what's there.
fn nearer_face(ctx: &PickContext, body: &Body, t: usize, tri: &[u32; 3], (o, d): (DVec3, DVec3), hit: &mut Option<(f64, ItemId, u32)>) {
    let m = &body.mesh;
    let (Some(a), Some(b), Some(c)) =
        (m.positions.get(tri[0] as usize), m.positions.get(tri[1] as usize), m.positions.get(tri[2] as usize))
    else {
        return;
    };
    if let Some(dist) = ray_triangle(o, d, v3(*a), v3(*b), v3(*c))
        && hit.is_none_or(|(bd, _, _)| dist < bd)
        && !cut(ctx, o + d * dist)
    {
        *hit = Some((dist, body.id, m.triangle_faces.get(t).copied().unwrap_or(0)));
    }
}

/// The triangles that a ray through a spot within `reach` pixels of the cursor could meet. Whether an edge or a point shows
/// is asked for many of them at once, and going through all of a detailed model each time takes too long.
struct NearFaces<'a>(Vec<(&'a Body, usize, &'a [u32; 3])>);

/// Finds the nearest face for spots within `reach` of the cursor, one after the other: from all faces at first, and from
/// [`NearFaces`] once it's asked for enough of them to be worth it.
struct FacesHere<'a> {
    cursor: DVec2,
    reach: f64,
    asked: usize,
    near: Option<NearFaces<'a>>,
}

impl<'a> FacesHere<'a> {
    fn new(cursor: DVec2, reach: f64) -> Self {
        Self { cursor, reach, asked: 0, near: None }
    }

    fn nearest(&mut self, ctx: &PickContext<'a>, o: DVec3, d: DVec3) -> Option<(f64, ItemId, u32)> {
        self.asked += 1;
        if self.asked <= 6 {
            return nearest_face(ctx, o, d);
        }
        self.near.get_or_insert_with(|| NearFaces::new(ctx, self.cursor, self.reach)).nearest(ctx, o, d)
    }
}

impl<'a> NearFaces<'a> {
    fn new(ctx: &PickContext<'a>, cursor: DVec2, reach: f64) -> Self {
        let (lo, hi) = (cursor - (reach + 1.0), cursor + (reach + 1.0));
        let mut near = Vec::new();
        for body in ctx.doc.bodies.iter().filter(|b| b.visible && near_on_screen(ctx, b, cursor, reach + 1.0)) {
            let at: Vec<Option<DVec2>> = body.mesh.positions.iter().map(|p| ctx.camera.project(v3(*p), ctx.size).map(|(s, _)| s)).collect();
            for (t, tri) in body.mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                let corner = |i: usize| at.get(tri[i] as usize).copied().flatten();
                let apart = match (corner(0), corner(1), corner(2)) {
                    (Some(a), Some(b), Some(c)) => a.max(b).max(c).cmplt(lo).any() || a.min(b).min(c).cmpgt(hi).any(),
                    // One corner is behind the viewer.
                    _ => false,
                };
                if !apart {
                    near.push((body, t, tri));
                }
            }
        }
        Self(near)
    }

    /// The same as [`nearest_face`], for a ray through a spot that near the cursor.
    fn nearest(&self, ctx: &PickContext, o: DVec3, d: DVec3) -> Option<(f64, ItemId, u32)> {
        let mut hit = None;
        for (body, t, tri) in &self.0 {
            nearer_face(ctx, body, *t, tri, (o, d), &mut hit);
        }
        hit
    }
}

fn cut(ctx: &PickContext, p: DVec3) -> bool {
    ctx.section.is_some_and(|(o, n)| (p - o).dot(n) > 0.0)
}

/// How far along a line (0–1) its point at `t` on screen is, its ends `za` and `zb` deep: in perspective the far half
/// looks shorter.
fn along(ctx: &PickContext, za: f64, zb: f64, t: f64) -> f64 {
    let w = zb + t * (za - zb);
    if ctx.camera.is_ortho() || za <= 0.0 || zb <= 0.0 || w <= 1e-9 { t } else { (t * za / w).clamp(0.0, 1.0) }
}

/// The nearest visible body edge within a few pixels, optionally restricted to a sketch plane.
fn nearest_edge(ctx: &PickContext, cursor: DVec2, plane: Option<&SketchPlane>) -> Option<(Pick, DVec3)> {
    edge_under(ctx, cursor, plane).map(|(_, pick, at)| (pick, at))
}

/// The same, with how many pixels away it is.
fn edge_under(ctx: &PickContext, cursor: DVec2, plane: Option<&SketchPlane>) -> Option<(f64, Pick, DVec3)> {
    let mut edge_hit: Option<(f64, ItemId, u32, DVec3)> = None;
    let widest = EDGE_PX * ctx.slop * if ctx.slop > 1.0 { STICK } else { 1.0 };
    let mut faces = FacesHere::new(cursor, widest);
    for body in ctx.doc.bodies.iter().filter(|b| b.visible && near_on_screen(ctx, b, cursor, widest)) {
        for (k, (line, &edge)) in body.mesh.edges.iter().zip(&body.mesh.edge_ids).enumerate() {
            if plane.is_some_and(|p| !p.contains_mesh_edge(line)) {
                continue;
            }
            let own = body.mesh.edge_faces.get(k).copied().unwrap_or([u32::MAX; 2]);
            let (reach, weight) = ctx.reach(EDGE_PX, Pick::Edge { body: body.id, edge });
            for w in line.windows(2) {
                let (a3, b3) = (v3(w[0]), v3(w[1]));
                let (Some((a, za)), Some((b, zb))) = (ctx.camera.project(a3, ctx.size), ctx.camera.project(b3, ctx.size)) else {
                    continue;
                };
                let (px, t) = segment_distance(cursor, a, b);
                if px >= reach || edge_hit.is_some_and(|(bp, ..)| px * weight >= bp) {
                    continue;
                }
                let world = a3.lerp(b3, along(ctx, za, zb, t));
                if cut(ctx, world) {
                    continue;
                }
                // Hidden or not is judged where the edge itself is on screen: next to a slanted face the cursor's
                // own face point can be well in front of the edge it bounds.
                let at = a + (b - a) * t;
                let (eo, ed) = ctx.camera.ray(at, ctx.size);
                let depth = (world - eo).dot(ed);
                // A face seen at a grazing angle can be hit a little in front of its own edge: the edge still shows
                // when what's in front is one of the two faces it bounds, close by. A round wall wraps around, so its
                // front half is "one of its faces" too for the far half of its rim: that stays hidden (s36).
                let near = ctx.camera.world_per_pixel(ctx.size.y) * 12.0;
                let visible = faces.nearest(ctx, eo, ed).is_none_or(|(fd, fb, ff)| {
                    depth <= fd + ctx.camera.distance * 0.002 || fb == body.id && own.contains(&ff) && depth - fd <= near
                });
                if visible {
                    edge_hit = Some((px * weight, body.id, edge, world));
                }
            }
        }
    }
    edge_hit.map(|(px, body, edge, point)| (px, Pick::Edge { body, edge }, point))
}

/// What's under the cursor, and the world point there.
pub fn pick(ctx: &PickContext, cursor: DVec2) -> Option<(Pick, DVec3)> {
    pick_impl(ctx, cursor, false)
}

/// Picks active sketch curves first, then visible body edges, those on that sketch's plane before others.
pub fn pick_with_sketch_edges(ctx: &PickContext, cursor: DVec2) -> Option<(Pick, DVec3)> {
    pick_impl(ctx, cursor, true)
}

/// The nearest body edge that shows within a few pixels of the cursor, on any plane.
pub fn pick_edge(ctx: &PickContext, cursor: DVec2) -> Option<(Pick, DVec3)> {
    nearest_edge(ctx, cursor, None)
}

/// The first of these points of the model that shows: no face in front of it and not cut away. All are within `reach` pixels
/// of the cursor.
pub fn first_that_shows<T>(ctx: &PickContext, cursor: DVec2, reach: f64, points: impl IntoIterator<Item = (DVec3, T)>) -> Option<T> {
    let mut faces = FacesHere::new(cursor, reach);
    points.into_iter().find_map(|(p, what)| {
        let (at, _) = ctx.camera.project(p, ctx.size)?;
        let (o, d) = ctx.camera.ray(at, ctx.size);
        let depth = (p - o).dot(d);
        let hit = if at.distance(cursor) <= reach { faces.nearest(ctx, o, d) } else { nearest_face(ctx, o, d) };
        (!cut(ctx, p) && hit.is_none_or(|(fd, ..)| depth <= fd + ctx.camera.distance * 0.002)).then_some(what)
    })
}

/// What Project can copy into the active sketch: another shown sketch's curve, a body's edge or face, whatever regions,
/// planes or pictures lie in front. Nothing on the active sketch's own curves, unless another one's is clearly nearer.
pub fn pick_to_project(ctx: &PickContext, cursor: DVec2) -> Option<(Pick, DVec3)> {
    let (o, d) = ctx.camera.ray(cursor, ctx.size);
    let own = ctx.active_sketch.and_then(|id| ctx.doc.sketch(id)).and_then(|sk| nearest_entity(ctx, sk, cursor));
    let others = ctx.doc.sketches.iter().filter(|s| Some(s.id) != ctx.active_sketch && ctx.doc.item_shown(s.id));
    let other = others.filter_map(|s| nearest_entity(ctx, s, cursor).map(|(px, i)| (px, i, s))).min_by(|a, b| a.0.total_cmp(&b.0));
    let edge = edge_under(ctx, cursor, None);
    if let Some((px, entity, sketch)) = other
        && own.is_none_or(|(near, _)| px + 1.0 < near)
        // A body made from the sketch: its edge along the curve is the one that shows.
        && edge.as_ref().is_none_or(|(near, ..)| px + 1.0 < *near)
    {
        return Some((Pick::SketchEntity { sketch: sketch.id, entity }, sketch.plane.intersect_ray(o, d).unwrap_or(o)));
    }
    if own.is_some() {
        return None;
    }
    edge.map(|(_, pick, at)| (pick, at)).or_else(|| {
        let (dist, body, face) = nearest_face(ctx, o, d)?;
        let mesh = ctx.doc.body(body).is_some_and(|b| b.is_mesh());
        (!mesh).then_some((Pick::Face { body, face }, o + d * dist))
    })
}

fn pick_impl(ctx: &PickContext, cursor: DVec2, sketch_edges: bool) -> Option<(Pick, DVec3)> {
    let (o, d) = ctx.camera.ray(cursor, ctx.size);

    // The active sketch's curves win over every other pick.
    if let Some(sketch) = ctx.active_sketch.and_then(|id| ctx.doc.sketch(id)) {
        let hit = sketch.plane.intersect_ray(o, d);
        if let Some(i) = sketch_entity_under(ctx, sketch, cursor) {
            return Some((Pick::SketchEntity { sketch: sketch.id, entity: i }, hit.unwrap_or(o)));
        }
        // On its plane first, else any that shows: a dimension or a constraint takes it straight onto the plane.
        if sketch_edges && let Some(edge) = nearest_edge(ctx, cursor, Some(&sketch.plane)).or_else(|| nearest_edge(ctx, cursor, None)) {
            return Some(edge);
        }
        if let Some(hit) = hit {
            let local = sketch.plane.to_local(hit);
            // Regions don't overlap (the kernel splits them), so at most one contains the point.
            if let Some(r) = sketch.regions().iter().find(|r| r.contains(local)) {
                return Some((Pick::Region { sketch: sketch.id, region: r.index }, hit));
            }
        }
    }

    // Construction axes, by screen distance like edges.
    for ax in ctx.doc.axes.iter().filter(|a| ctx.doc.item_shown(a.id)) {
        let (a, b) = ax.ends();
        if let (Some((sa, _)), Some((sb, _))) = (ctx.camera.project(a, ctx.size), ctx.camera.project(b, ctx.size)) {
            let (d, t) = segment_distance(cursor, sa, sb);
            if d < ctx.reach(SKETCH_PX, Pick::Axis { axis: ax.id }).0 {
                return Some((Pick::Axis { axis: ax.id }, a.lerp(b, t.clamp(0.0, 1.0))));
            }
        }
    }

    // Curves of other visible sketches stay pickable (a sweep path, a revolve axis), like edges are.
    for sketch in ctx.doc.sketches.iter().filter(|s| Some(s.id) != ctx.active_sketch && ctx.doc.item_shown(s.id)) {
        if let Some(i) = sketch_entity_under(ctx, sketch, cursor) {
            let hit = sketch.plane.intersect_ray(o, d).unwrap_or(o);
            return Some((Pick::SketchEntity { sketch: sketch.id, entity: i }, hit));
        }
    }

    let face_hit = nearest_face(ctx, o, d);

    if let Some(hit) = nearest_edge(ctx, cursor, None) {
        return Some(hit);
    }

    // Regions of other visible sketches, if nearer than any face.
    let mut region_hit: Option<(f64, Pick, DVec3)> = None;
    for sketch in ctx.doc.sketches.iter().filter(|s| Some(s.id) != ctx.active_sketch && ctx.doc.item_shown(s.id)) {
        let Some(hit) = sketch.plane.intersect_ray(o, d) else { continue };
        let dist = (hit - o).length();
        let local = sketch.plane.to_local(hit);
        if let Some(r) = sketch.regions().iter().find(|r| r.contains(local))
            && region_hit.as_ref().is_none_or(|(bd, ..)| dist < *bd)
        {
            region_hit = Some((dist, Pick::Region { sketch: sketch.id, region: r.index }, hit));
        }
    }
    // Construction planes: their square, if nearer than any face or region.
    for pl in ctx.doc.planes.iter().filter(|p| ctx.doc.item_shown(p.id)) {
        let Some(hit) = pl.plane.intersect_ray(o, d) else { continue };
        let local = pl.plane.to_local(hit);
        let dist = (hit - o).length();
        if local.abs().max_element() <= pl.size / 2.0 && region_hit.as_ref().is_none_or(|(bd, ..)| dist < *bd) {
            region_hit = Some((dist, Pick::Plane { plane: pl.id }, hit));
        }
    }
    // Reference pictures, like planes: inside their rectangle, if nearer than any face or region.
    for im in ctx.doc.images.iter().filter(|i| ctx.doc.item_shown(i.id)) {
        let Some(hit) = im.plane.intersect_ray(o, d) else { continue };
        let local = im.plane.to_local(hit);
        let dist = (hit - o).length();
        if local.x.abs() <= im.size.x / 2.0 && local.y.abs() <= im.size.y / 2.0 && region_hit.as_ref().is_none_or(|(bd, ..)| dist < *bd) {
            region_hit = Some((dist, Pick::Image { image: im.id }, hit));
        }
    }
    // A mesh body has no faces to pick: a click on it picks the whole body.
    let face_pick = |body: ItemId, face: u32| {
        if ctx.doc.body(body).is_some_and(|b| b.is_mesh()) { Pick::Body { body } } else { Pick::Face { body, face } }
    };
    match (face_hit, region_hit) {
        (Some((fd, body, face)), Some((rd, pick, hit))) => {
            if rd <= fd + ctx.camera.distance * 0.001 {
                Some((pick, hit))
            } else {
                Some((face_pick(body, face), o + d * fd))
            }
        }
        (Some((fd, body, face)), None) => Some((face_pick(body, face), o + d * fd)),
        (None, Some((_, pick, hit))) => Some((pick, hit)),
        (None, None) => None,
    }
}

/// Everything along the ray under the cursor, nearest first: each face it passes through, edges within a few
/// pixels, and sketch regions and construction planes it crosses ("Select Through This Point…").
pub fn pick_through(ctx: &PickContext, cursor: DVec2) -> Vec<(Pick, f64)> {
    let (o, d) = ctx.camera.ray(cursor, ctx.size);
    let mut hits: Vec<(Pick, f64)> = Vec::new();
    let add = |pick: Pick, dist: f64, hits: &mut Vec<(Pick, f64)>| match hits.iter_mut().find(|(p, _)| *p == pick) {
        Some(h) => h.1 = h.1.min(dist),
        None => hits.push((pick, dist)),
    };
    for body in ctx.doc.bodies.iter().filter(|b| b.visible) {
        let m = &body.mesh;
        for (t, tri) in m.indices.as_chunks::<3>().0.iter().enumerate() {
            let (Some(a), Some(b), Some(c)) =
                (m.positions.get(tri[0] as usize), m.positions.get(tri[1] as usize), m.positions.get(tri[2] as usize))
            else {
                continue;
            };
            if let Some(dist) = ray_triangle(o, d, v3(*a), v3(*b), v3(*c))
                && !cut(ctx, o + d * dist)
            {
                add(Pick::Face { body: body.id, face: m.triangle_faces.get(t).copied().unwrap_or(0) }, dist, &mut hits);
            }
        }
        for (line, &edge) in body.mesh.edges.iter().zip(&body.mesh.edge_ids) {
            for w in line.windows(2) {
                let (a3, b3) = (v3(w[0]), v3(w[1]));
                let (Some((a, za)), Some((b, zb))) = (ctx.camera.project(a3, ctx.size), ctx.camera.project(b3, ctx.size)) else { continue };
                let (px, t) = segment_distance(cursor, a, b);
                let world = a3.lerp(b3, along(ctx, za, zb, t));
                if px < EDGE_PX * ctx.slop && !cut(ctx, world) {
                    add(Pick::Edge { body: body.id, edge }, (world - o).dot(d), &mut hits);
                }
            }
        }
    }
    for sketch in ctx.doc.sketches.iter().filter(|s| Some(s.id) == ctx.active_sketch || ctx.doc.item_shown(s.id)) {
        let Some(hit) = sketch.plane.intersect_ray(o, d) else { continue };
        let local = sketch.plane.to_local(hit);
        if let Some(r) = sketch.regions().iter().find(|r| r.contains(local)) {
            add(Pick::Region { sketch: sketch.id, region: r.index }, (hit - o).length(), &mut hits);
        }
    }
    for pl in ctx.doc.planes.iter().filter(|p| ctx.doc.item_shown(p.id)) {
        let Some(hit) = pl.plane.intersect_ray(o, d) else { continue };
        if pl.plane.to_local(hit).abs().max_element() <= pl.size / 2.0 {
            add(Pick::Plane { plane: pl.id }, (hit - o).length(), &mut hits);
        }
    }
    for im in ctx.doc.images.iter().filter(|i| ctx.doc.item_shown(i.id)) {
        let Some(hit) = im.plane.intersect_ray(o, d) else { continue };
        let local = im.plane.to_local(hit);
        if local.x.abs() <= im.size.x / 2.0 && local.y.abs() <= im.size.y / 2.0 {
            add(Pick::Image { image: im.id }, (hit - o).length(), &mut hits);
        }
    }
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_meets_a_box_only_where_it_is() {
        let unit = Some(([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        let down = DVec3::NEG_Z;
        assert!(ray_meets(unit, DVec3::new(0.5, 0.5, 5.0), down), "straight through");
        assert!(ray_meets(unit, DVec3::new(0.5, 0.5, 0.5), down), "from inside");
        assert!(ray_meets(unit, DVec3::new(1.0, 1.0, 5.0), down), "along a corner");
        assert!(!ray_meets(unit, DVec3::new(1.5, 0.5, 5.0), down), "beside it");
        assert!(!ray_meets(unit, DVec3::new(0.5, 0.5, -5.0), down), "behind the ray");
        assert!(ray_meets(unit, DVec3::new(-3.0, -3.0, -3.0), DVec3::ONE.normalize()), "diagonally");
        assert!(ray_meets(Some(([0.0, 0.0, 0.0], [1.0, 1.0, 0.0])), DVec3::new(0.5, 0.5, 5.0), down), "flat, as a plate's face");
        assert!(!ray_meets(None, DVec3::ZERO, down), "an empty mesh");
    }

    /// A long bar's edge is picked wherever the pointer is on it, in a window of any size (the edge's point was
    /// taken evenly along the line on screen, deeper in than the faces it bounds once perspective comes in).
    #[test]
    fn a_long_edge_picks_all_along_in_a_window_of_any_size() {
        let (w, h, l) = (10.0f32, 20.0f32, 400.0f32);
        let mut m = shapecraft_kernel::Mesh::default();
        let mut quad = |q: [[f32; 3]; 4], face: u32| {
            for [a, b, c] in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                let i = m.positions.len() as u32;
                m.positions.extend([a, b, c]);
                m.normals.extend([[0.0, 0.0, 1.0]; 3]);
                m.indices.extend([i, i + 1, i + 2]);
                m.triangle_faces.push(face);
            }
        };
        quad([[0.0, 0.0, 0.0], [0.0, l, 0.0], [0.0, l, h], [0.0, 0.0, h]], 0);
        quad([[w, 0.0, 0.0], [w, l, 0.0], [w, l, h], [w, 0.0, h]], 1);
        quad([[0.0, 0.0, h], [w, 0.0, h], [w, l, h], [0.0, l, h]], 2);
        quad([[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, 0.0, h], [0.0, 0.0, h]], 3);
        m.edges = vec![vec![[w, 0.0, h], [w, l, h]]];
        m.edge_ids = vec![7];
        m.edge_faces = vec![[1, 2]];
        let mut doc = cylinder();
        doc.bodies[0].mesh = std::sync::Arc::new(m);
        let camera = Camera { yaw: 0.9, pitch: 0.5, distance: 420.0, target: DVec3::new(0.0, 60.0, 0.0), ..Camera::default() };
        for size in [DVec2::new(1280.0, 800.0), DVec2::new(2560.0, 1400.0), DVec2::new(5120.0, 2880.0)] {
            let ctx = PickContext::new(&doc, &camera, size);
            let mut seen = 0;
            for k in 1..20 {
                let p = DVec3::new(f64::from(w), f64::from(l) * f64::from(k) / 20.0, f64::from(h));
                let Some((px, _)) = camera.project(p, size).filter(|(q, _)| q.cmpgt(DVec2::ZERO).all() && q.cmplt(size).all()) else {
                    continue;
                };
                seen += 1;
                let got = pick(&ctx, px);
                assert!(matches!(got, Some((Pick::Edge { edge: 7, .. }, at)) if at.distance(p) < 0.1), "{size} {p}: {got:?}");
            }
            assert!(seen > 5, "the bar is in view");
        }
    }

    struct NoShape;
    impl shapecraft_kernel::ShapeData for NoShape {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    /// A closed cylinder (radius 5, height 10) as a mesh: face 0 the wall, 1 the bottom, 2 the top; edge 0 the
    /// bottom rim, edge 1 the top rim.
    fn cylinder() -> Document {
        let n = 48;
        let ring = |z: f32| -> Vec<[f32; 3]> {
            (0..=n)
                .map(|k| {
                    let a = k as f32 / n as f32 * std::f32::consts::TAU;
                    [5.0 * a.cos(), 5.0 * a.sin(), z]
                })
                .collect()
        };
        let (lo, hi) = (ring(0.0), ring(10.0));
        let mut m = shapecraft_kernel::Mesh::default();
        let tri = |m: &mut shapecraft_kernel::Mesh, a: [f32; 3], b: [f32; 3], c: [f32; 3], face: u32| {
            let i = m.positions.len() as u32;
            m.positions.extend([a, b, c]);
            m.normals.extend([[0.0, 0.0, 1.0]; 3]);
            m.indices.extend([i, i + 1, i + 2]);
            m.triangle_faces.push(face);
        };
        for k in 0..n {
            tri(&mut m, lo[k], lo[k + 1], hi[k + 1], 0);
            tri(&mut m, lo[k], hi[k + 1], hi[k], 0);
            tri(&mut m, [0.0, 0.0, 0.0], lo[k + 1], lo[k], 1);
            tri(&mut m, [0.0, 0.0, 10.0], hi[k], hi[k + 1], 2);
        }
        m.edges = vec![lo, hi];
        m.edge_ids = vec![0, 1];
        m.edge_faces = vec![[0, 1], [0, 2]];
        let mut doc = Document::default();
        doc.bodies.push(shapecraft_doc::Body {
            id: ItemId(1),
            name: "Body 01".into(),
            shape: shapecraft_kernel::Shape::new(NoShape),
            mesh: std::sync::Arc::new(m),
            visible: true,
            appearance: None,
            face_colors: Vec::new(),
            facets: None,
        });
        doc
    }

    /// What sits in a hidden folder is out of the view, whatever its own eye says.
    #[test]
    fn a_hidden_folders_plane_is_not_picked() {
        let mut doc = Document::default();
        let plane = shapecraft_doc::SketchPlane::from_normal(DVec3::ZERO, DVec3::Z).unwrap();
        doc.planes.push(shapecraft_doc::ConstructionPlane { id: ItemId(4), name: "Plane 01".into(), plane, size: 40.0, visible: true });
        doc.folders.push(shapecraft_doc::Folder { id: ItemId(5), name: "Planes".into(), items: vec![ItemId(4)], visible: true });
        let camera = crate::Camera::standard(crate::StandardView::Top, DVec3::ZERO, 60.0);
        let at = |doc: &Document| pick(&PickContext::new(doc, &camera, DVec2::new(800.0, 600.0)), DVec2::new(430.0, 270.0)).map(|(p, _)| p);
        assert_eq!(at(&doc), Some(Pick::Plane { plane: ItemId(4) }));
        doc.folders[0].visible = false;
        assert_eq!(at(&doc), None);
    }

    /// The far half of a cylinder's bottom rim is behind its own wall: a click there takes the wall (s36), while the
    /// near half of the rim still picks.
    /// Only the triangles near the cursor are looked at when asking what shows there: the answer is the same as from all.
    #[test]
    fn the_faces_near_the_cursor_are_all_a_ray_there_can_meet() {
        let doc = cylinder();
        let size = DVec2::new(800.0, 600.0);
        for (ortho, reach) in [(0.0, 6.0), (1.0, 14.0)] {
            let mut camera = crate::Camera::standard(crate::StandardView::Default, DVec3::new(0.0, 0.0, 5.0), 60.0);
            camera.ortho = ortho;
            let ctx = PickContext::new(&doc, &camera, size);
            let mut met = 0;
            for i in 0..40 {
                let cursor = DVec2::new(200.0 + f64::from(i) * 10.0, 150.0 + f64::from(i * 7 % 40) * 7.5);
                let near = NearFaces::new(&ctx, cursor, reach);
                for k in 0..8 {
                    let (o, d) = camera.ray(cursor + DVec2::from_angle(f64::from(k)) * reach, size);
                    let hit = nearest_face(&ctx, o, d);
                    assert_eq!(near.nearest(&ctx, o, d), hit);
                    met += usize::from(hit.is_some());
                }
            }
            assert!(met > 20, "{met}");
        }
    }

    #[test]
    fn a_rim_behind_its_own_round_wall_is_hidden() {
        let doc = cylinder();
        let camera = crate::Camera::standard(crate::StandardView::Default, DVec3::new(0.0, 0.0, 5.0), 60.0);
        let ctx = PickContext::new(&doc, &camera, DVec2::new(1200.0, 900.0));
        // Where the far side of the bottom rim (the point away from the camera) lands on screen.
        let back = camera.eye().with_z(0.0).normalize() * -5.0;
        let (far, _) = camera.project(back, ctx.size).unwrap();
        let hit = pick(&ctx, far).map(|(p, _)| p);
        assert_eq!(hit, Some(Pick::Face { body: ItemId(1), face: 0 }), "the wall, not the hidden rim");
        let front = camera.eye().with_z(0.0).normalize() * 5.0;
        let (near, _) = camera.project(front, ctx.size).unwrap();
        assert_eq!(pick(&ctx, near).map(|(p, _)| p), Some(Pick::Edge { body: ItemId(1), edge: 0 }), "the near rim still picks");
    }

    /// A pencil reaches an edge from twice a mouse's distance, and the lit-up edge holds on farther still, so a tap
    /// picks what the hover showed.
    #[test]
    fn a_pencil_reaches_farther_and_the_lit_edge_holds_on() {
        let doc = cylinder();
        let camera = crate::Camera::standard(crate::StandardView::Default, DVec3::new(0.0, 0.0, 5.0), 60.0);
        let mut ctx = PickContext::new(&doc, &camera, DVec2::new(1200.0, 900.0));
        let front = camera.eye().with_z(0.0).normalize() * 5.0;
        let (rim, _) = camera.project(front, ctx.size).unwrap();
        let edge = Some(Pick::Edge { body: ItemId(1), edge: 0 });
        // Straight up from the rim, onto the wall.
        let at = |ctx: &PickContext, px: f64| pick(ctx, rim - DVec2::new(0.0, px)).map(|(p, _)| p);
        assert_ne!(at(&ctx, 9.0), edge, "a mouse 9 px off is on the wall");
        ctx.slop = 2.0;
        assert_eq!(at(&ctx, 9.0), edge, "a pencil 9 px off still gets the rim");
        assert_ne!(at(&ctx, 16.0), edge, "16 px is past a pencil's reach");
        ctx.prefer = edge;
        assert_eq!(at(&ctx, 16.0), edge, "but the lit-up rim holds on that far");
        assert_ne!(at(&ctx, 30.0), edge, "and lets go farther out");
    }
}
