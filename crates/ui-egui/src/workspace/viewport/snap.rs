//! Where the pointer lands: on the active sketch plane (snapped to key points, lined up with them, or to the
//! grid) or on the model, plus the arc preview and the small geometry helpers snapping needs.

use std::sync::Arc;

use egui::{Color32, Pos2, Rect, Stroke, vec2};
use glam::{DVec2, DVec3};
use shapecraft_doc::{Pick, SketchEntity, SketchPlane};

use crate::theme;
use crate::workspace::Workspace;
use crate::workspace::tools::Tool;
use crate::workspace::viewport::PlanePoint;

pub(super) const SNAP_PX: f64 = 10.0;
const ALIGN_PX: f64 = 7.0;

pub(super) struct Snap {
    pub(super) p: DVec2,
    /// Snapped onto a point (not just lined up with one).
    pub(super) point: bool,
    /// Inference lines: from the point we line up with, to the cursor.
    pub(super) guides: Vec<(DVec2, DVec2)>,
    /// What the point is ("Endpoint", "Midpoint", "Center"…), shown in a label while hovering it.
    pub(super) name: Option<&'static str>,
    /// Snapped onto this curve of the sketch somewhere along it (not at one of its key points): it shows orange (#102).
    pub(super) curve: Option<u32>,
    pub(super) body_edge: Option<SketchEntity>,
    /// The point of the model it was taken from, when that is off the plane.
    pub(super) from: Option<DVec3>,
}

/// A point of a body off a sketch's plane: where it is straight onto the plane, where it is, and what.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FarPoint {
    pub(crate) p: DVec2,
    pub(crate) at: DVec3,
    pub(crate) name: &'static str,
    /// A body's middle: nothing of it shows, and it still counts.
    pub(crate) inside: bool,
}

/// A body's edge straight onto a sketch's plane, the point on it there, and where that is on the body.
pub(crate) type FarEdge = (SketchEntity, DVec2, DVec3);

/// What a point or an edge off the plane was looked for with.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct FarView {
    cursor: Pos2,
    camera: shapecraft_render::Camera,
    size: DVec2,
    section: Option<(DVec3, DVec3)>,
    slop: f64,
    prefer: Option<Pick>,
    model: (u64, u64),
}

/// Sorts by the distance on screen, and what is within half a pixel of the first one there by `depth`.
fn by_spot<T>(found: &mut [(f64, T)], depth: impl Fn(&T) -> f64) {
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rest = found;
    while let Some(first) = rest.first().map(|f| f.0) {
        let (spot, more) = rest.split_at_mut(rest.partition_point(|f| f.0 <= first + 0.5).max(1));
        spot.sort_by(|a, b| depth(&a.1).total_cmp(&depth(&b.1)));
        rest = more;
    }
}

impl Workspace {
    pub(super) fn sketch_plane(&self) -> Option<SketchPlane> {
        self.session.active_sketch().map(|s| s.plane)
    }

    /// The cursor on the active sketch plane, snapped to nearby sketch points and the origin.
    pub(in crate::workspace) fn sketch_cursor(&self) -> Option<DVec2> {
        self.sketch_snap().map(|s| s.p)
    }

    /// Corners, edge middles, hole and arc centers and face centers of the bodies that lie on a sketch plane, and the
    /// points where the plane cuts through their edges (they snap and show purple while sketching), in the plane's
    /// coordinates; `true` marks corners.
    ///
    /// Asked every frame while sketching, so the answer is kept for as long as the plane and the visible bodies'
    /// meshes stay the same: on a board with hundreds of parts sitting on it, working it out takes far longer than a
    /// frame.
    pub(in crate::workspace) fn body_points_on(&self, plane: &SketchPlane) -> Arc<Vec<PlanePoint>> {
        let key = self.plane_snap_key(plane);
        if let Some((was, points)) = self.plane_points.borrow().as_ref()
            && *was == key
        {
            return points.clone();
        }
        let points = Arc::new(self.find_body_points_on(plane));
        *self.plane_points.borrow_mut() = Some((key, points.clone()));
        points
    }

    fn plane_snap_key(&self, plane: &SketchPlane) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for v in [plane.origin, plane.x, plane.y] {
            v.to_array().map(f64::to_bits).hash(&mut h);
        }
        for body in self.session.doc.bodies.iter().filter(|b| self.session.doc.item_shown(b.id)) {
            (body.id, Arc::as_ptr(&body.mesh) as usize).hash(&mut h);
        }
        h.finish()
    }

    /// The visible bodies' edges on the sketch plane, kept while the geometry is unchanged.
    pub(super) fn body_edges_on(&self, plane: &SketchPlane) -> Arc<Vec<shapecraft_engine::links::BodyEdgeOn>> {
        let key = self.plane_snap_key(plane);
        if let Some((was, edges)) = self.plane_edges.borrow().as_ref()
            && *was == key
        {
            return edges.clone();
        }
        let edges = Arc::new(shapecraft_engine::links::body_edges_on(&self.session, &self.session.doc.bodies, plane));
        *self.plane_edges.borrow_mut() = Some((key, edges.clone()));
        edges
    }

    /// The other shown sketches' ends, middles and centers, straight onto a sketch plane (#201), kept while nothing
    /// changes. A drawing's worth of them is cut short.
    pub(super) fn sketch_points_on(&self, plane: &SketchPlane) -> Arc<Vec<PlanePoint>> {
        const MOST: usize = 5000;
        let key = self.other_sketches_key(plane);
        if let Some((was, points)) = self.plane_sketch_points.borrow().as_ref()
            && *was == key
        {
            return points.clone();
        }
        let points = self
            .other_sketches()
            .flat_map(|s| {
                let own = s.entities.iter().filter(|e| !matches!(e, SketchEntity::Text { .. })).flat_map(named_key_points);
                let middles = shapecraft_doc::rectangle_centers(&s.entities).into_iter().map(|p| (p, "Sketch Center"));
                own.chain(middles).map(|(p, name)| (plane.to_local(s.plane.to_world(p)), name, name == "Endpoint"))
            })
            .filter(|(p, ..)| p.is_finite())
            .take(MOST)
            .collect::<Vec<_>>();
        let points = Arc::new(points);
        *self.plane_sketch_points.borrow_mut() = Some((key, points.clone()));
        points
    }

    /// The other shown sketches' curves straight onto a sketch plane, each with whether it lies on it, kept while nothing
    /// changes and cut short like [`Self::sketch_points_on`].
    pub(super) fn sketch_curves_on(&self, plane: &SketchPlane) -> Arc<Vec<(SketchEntity, bool)>> {
        const MOST: usize = 2000;
        let key = self.other_sketches_key(plane);
        if let Some((was, curves)) = self.plane_sketch_curves.borrow().as_ref()
            && *was == key
        {
            return curves.clone();
        }
        let n = plane.normal();
        let curves: Vec<_> = self
            .other_sketches()
            .flat_map(|s| {
                let on = s.plane.normal().cross(n).length() < 1e-9 && (s.plane.origin - plane.origin).dot(n).abs() < 1e-6;
                let own = s.entities.iter().filter(|e| !matches!(e, SketchEntity::Text { .. }));
                own.flat_map(move |e| shapecraft_doc::sketch_ops::flatten(e, shapecraft_engine::formats::plane_to_plane(&s.plane, plane)))
                    .map(move |e| (e, on))
            })
            .take(MOST)
            .collect();
        let curves = Arc::new(curves);
        *self.plane_sketch_curves.borrow_mut() = Some((key, curves.clone()));
        curves
    }

    /// The bodies' corners, edge middles, round edges' centers, flat faces' middles and own middles off a sketch plane,
    /// kept like [`Self::body_points_on`] and cut short on a very big model.
    pub(super) fn body_points_off(&self, plane: &SketchPlane) -> Arc<Vec<FarPoint>> {
        let key = self.plane_snap_key(plane);
        if let Some((was, points)) = self.plane_far_points.borrow().as_ref()
            && *was == key
        {
            return points.clone();
        }
        let points = Arc::new(self.find_body_points_off(plane));
        *self.plane_far_points.borrow_mut() = Some((key, points.clone()));
        points
    }

    fn find_body_points_off(&self, plane: &SketchPlane) -> Vec<FarPoint> {
        const MOST: usize = 20_000;
        let n = plane.normal();
        let v = |p: &[f32; 3]| DVec3::new(exact(p[0]), exact(p[1]), exact(p[2]));
        let mut out: Vec<FarPoint> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for body in self.session.doc.bodies.iter().filter(|b| self.session.doc.item_shown(b.id)) {
            let m = &body.mesh;
            if out.len() >= MOST {
                break;
            }
            let mut push = |at: DVec3, name: &'static str, inside: bool| {
                let off = (at - plane.origin).dot(n).abs() >= 5e-4 + 1e-6 * at.length();
                if at.is_finite() && out.len() < MOST && (off || inside) && seen.insert((at * 1e5).round().as_i64vec3()) {
                    out.push(FarPoint { p: plane.to_local(at), at, name, inside });
                }
            };
            for line in &m.edges {
                let (Some(a), Some(b)) = (line.first().map(v), line.last().map(v)) else { continue };
                if a.distance(b) < 1e-6 {
                    if line.len() > 3 {
                        let ring = &line[..line.len() - 1];
                        push(ring.iter().map(v).sum::<DVec3>() / ring.len() as f64, "Center", false);
                    }
                    continue;
                }
                push(a, "Endpoint", false);
                push(b, "Endpoint", false);
                push(halfway(line), "Midpoint", false);
            }
            for c in flat_face_middles(m, n) {
                push(c, "Center", false);
            }
            if let Some((lo, hi)) = m.bounds() {
                push((v(&lo) + v(&hi)) / 2.0, "Center", true);
            }
        }
        out
    }

    /// Whether the view looks straight at the plane: then what's off it is seen where it is straight onto it.
    fn square_to(&self, plane: &SketchPlane) -> bool {
        self.camera.back().dot(plane.normal()).abs() > 0.9999
    }

    /// The point of a body off the plane that the pointer is on, there or straight onto the plane. Only what shows
    /// counts, and where many points are close together only one right under the pointer.
    fn find_far_point(&self, plane: &SketchPlane, cursor: Pos2, reach: f64) -> Option<FarPoint> {
        const CROWD: usize = 8;
        let square = self.square_to(plane);
        let near = |p: DVec3| self.to_screen(p).map_or(f64::INFINITY, |s| f64::from(s.distance(cursor)));
        let mut found: Vec<(f64, FarPoint)> = self
            .body_points_off(plane)
            .iter()
            .map(|f| {
                let there = if f.inside { f64::INFINITY } else { near(f.at) };
                (if square && !f.inside && self.camera.is_ortho() { there } else { there.min(near(plane.to_world(f.p))) }, *f)
            })
            .filter(|(d, _)| *d < reach)
            .collect();
        // The nearest one, of those at one spot the one nearest the plane.
        let depth = |f: &FarPoint| (f.at - plane.origin).dot(plane.normal()).abs();
        by_spot(&mut found, |f| depth(f));
        let mut spots: Vec<DVec2> = Vec::new();
        for (_, f) in &found {
            if !spots.iter().any(|q| q.distance(f.p) < 1e-6) {
                spots.push(f.p);
            }
            if spots.len() > CROWD {
                break;
            }
        }
        if spots.len() > CROWD {
            found.retain(|(d, _)| *d < 3.0);
        }
        let doc = self.pick_doc();
        let ctx = self.pick_context(&doc);
        // Up to a body's own middle, which counts though it's inside.
        let inside = found.iter().take(12).position(|(_, f)| f.inside);
        let ahead = found.iter().take(inside.unwrap_or(12)).map(|&(_, f)| (f.at, f));
        shapecraft_render::first_that_shows(&ctx, self.local(cursor), reach, ahead)
            .or_else(|| inside.and_then(|i| found.get(i)).map(|&(_, f)| f))
    }

    /// The body edge off the plane under the pointer, in a view straight at the plane: the edge there, and the point on it.
    fn find_far_edge(&self, plane: &SketchPlane, cursor: Pos2) -> Option<FarEdge> {
        if !self.square_to(plane) {
            return None;
        }
        let doc = self.pick_doc();
        let (pick, at) = shapecraft_render::pick_edge(&self.pick_context(&doc), self.local(cursor))?;
        let Pick::Edge { body, edge } = pick else { return None };
        let body = self.session.doc.body(body).filter(|b| !b.is_mesh())?;
        // Asking the kernel for an edge's curve can take a while, and the pointer stays on one for many frames.
        let key = self.plane_snap_key(plane);
        let mut kept = self.plane_far_edges.borrow_mut();
        if kept.0 != key {
            *kept = (key, Default::default());
        }
        let curve =
            kept.1.entry((body.id, edge)).or_insert_with(|| match shapecraft_engine::links::edge_onto(&self.session, body, edge, plane)? {
                shapecraft_doc::Element::BodyEdge { shape, .. } => Some(shape.entity()),
                _ => None,
            });
        let curve = curve.clone()?;
        let p = nearest_on(&curve, plane.to_local(at))?;
        Some((curve, p, at))
    }

    /// What was found off the plane for this pointer and view: a frame asks for it several times.
    fn far_here<T: Clone>(
        &self,
        plane: &SketchPlane,
        cursor: Pos2,
        kept: &std::cell::RefCell<Option<(FarView, Option<T>)>>,
        find: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        let doc = self.pick_doc();
        let ctx = self.pick_context(&doc);
        let view = FarView {
            cursor,
            camera: self.camera,
            size: ctx.size,
            section: ctx.section,
            slop: ctx.slop,
            prefer: ctx.prefer,
            model: (self.session.revision, self.plane_snap_key(plane)),
        };
        if let Some((was, found)) = kept.borrow().as_ref()
            && *was == view
        {
            return found.clone();
        }
        let found = find();
        *kept.borrow_mut() = Some((view, found.clone()));
        found
    }

    fn far_point_snap(&self, plane: &SketchPlane, cursor: Pos2, reach: f64) -> Option<FarPoint> {
        self.far_here(plane, cursor, &self.far_point_here, || self.find_far_point(plane, cursor, reach))
    }

    fn far_edge_snap(&self, plane: &SketchPlane, cursor: Pos2) -> Option<FarEdge> {
        self.far_here(plane, cursor, &self.far_edge_here, || self.find_far_edge(plane, cursor))
    }

    fn other_sketches(&self) -> impl Iterator<Item = &shapecraft_doc::Sketch> {
        let doc = &self.session.doc;
        doc.sketches.iter().filter(|s| Some(s.id) != self.session.active_sketch && doc.item_shown(s.id))
    }

    fn other_sketches_key(&self, plane: &SketchPlane) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.session.revision.hash(&mut h);
        for v in [plane.origin, plane.x, plane.y] {
            v.to_array().map(f64::to_bits).hash(&mut h);
        }
        for s in self.other_sketches() {
            (s.id, s.entities.as_ptr() as usize, s.entities.len()).hash(&mut h);
        }
        h.finish()
    }

    fn find_body_points_on(&self, plane: &SketchPlane) -> Vec<PlanePoint> {
        let n = plane.normal();
        // On the plane to within what single-precision mesh points carry. Not further: as observed, a board's
        // silkscreen and pads 0.002 mm above its face show no points while the parts standing on the face do.
        let on = |p: DVec3| (p - plane.origin).dot(n).abs() < 5e-4 + 1e-6 * p.length();
        let mut out: Vec<PlanePoint> = Vec::new();
        // Points closer than 1e-6 are one: found through a grid of that size (the cell and its neighbours).
        let mut seen: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        let mut push = |q: DVec2, name: &'static str, corner: bool| {
            let cell = ((q.x * 1e6).floor() as i64, (q.y * 1e6).floor() as i64);
            let near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cell.0 + dx, cell.1 + dy)));
            let taken = near.into_iter().any(|c| seen.get(&c).is_some_and(|ix| ix.iter().any(|&i| out[i].0.distance(q) < 1e-6)));
            if !taken {
                seen.entry(cell).or_default().push(out.len());
                out.push((q, name, corner));
            }
        };
        // Most bodies have nothing on the plane: a look at their vertices settles it before their edges and triangles
        // are walked. Where the plane cuts through their edges is found apart from that.
        let touching: Vec<&shapecraft_doc::Body> = self
            .session
            .doc
            .bodies
            .iter()
            .filter(|b| self.session.doc.item_shown(b.id))
            .filter(|b| b.mesh.positions.iter().any(|p| on(DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64))))
            .collect();
        // In passes over all the bodies, so that where two points meet the earlier pass wins: the edges' corners,
        // middles and rim centers (edge by edge), then arcs' centers, then crossings, then faces' centers.
        for line in touching.iter().flat_map(|b| &b.mesh.edges) {
            // Each coordinate as the decimal its single-precision value stands for (10.3, not 10.3000004): a profile
            // snapped to a body's edge then lies exactly on the body's face, so a Union leaves no seam.
            let pts: Vec<DVec3> = line.iter().map(|p| DVec3::new(exact(p[0]), exact(p[1]), exact(p[2]))).collect();
            let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else { continue };
            // A closed edge (a hole's or a disc's rim) is no corner: its center is the point to aim at (#157), or
            // where the plane cuts through it.
            let closed = a.distance(b) < 1e-6;
            if !pts.iter().all(|p| on(*p)) {
                // An edge that only touches the plane still has its end there.
                for p in [a, b] {
                    if on(p) && !closed {
                        push(plane.to_local(p), "Endpoint", true);
                    }
                }
                continue;
            }
            if closed {
                if pts.len() > 3 {
                    let ring = &pts[..pts.len() - 1];
                    push(plane.to_local(ring.iter().sum::<DVec3>() / ring.len() as f64), "Center", false);
                }
                continue;
            }
            push(plane.to_local(a), "Endpoint", true);
            push(plane.to_local(b), "Endpoint", true);
            let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
            let mut left = total / 2.0;
            for w in pts.windows(2) {
                let l = w[0].distance(w[1]);
                if l >= left && l > 0.0 {
                    push(plane.to_local(w[0].lerp(w[1], left / l)), "Midpoint", false);
                    break;
                }
                left -= l;
            }
        }
        // An arc on the plane (a slot's end): its center.
        for e in self.body_edges_on(plane).iter() {
            if let SketchEntity::Arc { a, mid, b } = e.curve
                && let Some((center, _)) = shapecraft_doc::circle_through(a, mid, b)
            {
                push(center, "Center", false);
            }
        }
        for c in shapecraft_engine::links::crossings_on(&self.session, &self.session.doc.bodies, plane) {
            push(c.at, "Plane Intersection", false);
        }
        for m in touching.iter().map(|b| &b.mesh) {
            // Faces flat on the plane: their area-weighted middle.
            let mut faces: std::collections::BTreeMap<u32, (f64, DVec3, bool)> = std::collections::BTreeMap::new();
            for (t, tri) in m.indices.as_chunks::<3>().0.iter().enumerate() {
                let v = |i: u32| m.positions.get(i as usize).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
                let (Some(a), Some(b), Some(c)) = (v(tri[0]), v(tri[1]), v(tri[2])) else { continue };
                let face = m.triangle_faces.get(t).copied().unwrap_or(u32::MAX);
                let area = (b - a).cross(c - a).length() / 2.0;
                let e = faces.entry(face).or_insert((0.0, DVec3::ZERO, true));
                e.0 += area;
                e.1 += (a + b + c) / 3.0 * area;
                e.2 &= on(a) && on(b) && on(c);
            }
            for (area, sum, flat) in faces.into_values() {
                if flat && area > 1e-12 {
                    push(plane.to_local(sum / area), "Center", false);
                }
            }
        }
        out
    }

    /// Snapping like the reference: onto key points, else into line with them horizontally or vertically
    /// (with a purple guide line back to the point it lines up with).
    /// Where the screen point `c` meets the sketch's plane, unsnapped.
    pub(super) fn sketch_cursor_raw(&self, c: Pos2) -> Option<DVec3> {
        let plane = self.sketch_plane()?;
        let (o, d) = self.camera.ray(self.local(c), self.size());
        plane.intersect_ray(o, d)
    }

    pub(super) fn sketch_snap(&self) -> Option<Snap> {
        let cursor = self.cursor?;
        let plane = self.sketch_plane()?;
        let (o, d) = self.camera.ray(self.local(cursor), self.size());
        let hit = plane.intersect_ray(o, d)?;
        let local = plane.to_local(hit);
        let mut keys = vec![plane.to_local(DVec3::ZERO)];
        let mut names = vec!["Origin"];
        // The sketch's curves to snap to. While a point is dragged: the sketch as it was when the drag began, less
        // the curves that move with the point (it would only catch itself).
        let dragged = self.curve_drag.as_ref().and_then(|d| d.point_snap_base());
        // `orig` maps them back to the sketch's own numbering.
        let (snap_curves, orig): (Option<std::borrow::Cow<[SketchEntity]>>, Vec<usize>) = match &dragged {
            Some((base, moving)) => {
                let orig: Vec<usize> = (0..base.len()).filter(|i| !moving.contains(i)).collect();
                (Some(orig.iter().filter_map(|&i| base.get(i).cloned()).collect::<Vec<_>>().into()), orig)
            }
            None => (self.session.active_sketch().map(|sk| sk.entities.as_slice().into()), Vec::new()),
        };
        if let Some(entities) = &snap_curves {
            for e in entities.iter() {
                for (p, n) in named_key_points(e) {
                    keys.push(p);
                    names.push(n);
                }
            }
            // A rectangle's middle (it is four lines, so no one curve has it): #86, as observed.
            for p in shapecraft_doc::rectangle_centers(entities) {
                keys.push(p);
                names.push("Sketch Center");
            }
            // Where curves cross (small sketches only: every pair is tried).
            if entities.len() <= 200 {
                for p in shapecraft_doc::sketch_ops::crossings(entities, 500) {
                    keys.push(p);
                    names.push("Intersection");
                }
            }
        }
        let on_model = if self.snap_opts.points_3d { self.body_points_on(&plane) } else { Default::default() };
        let first_3d = keys.len();
        for &(p, n, _) in on_model.iter() {
            keys.push(p);
            names.push(n);
        }
        let end_3d = keys.len();
        let drawing = self.tool.is_sketch_tool() || dragged.is_some();
        if drawing {
            for &(p, n, _) in self.sketch_points_on(&plane).iter() {
                keys.push(p);
                names.push(n);
            }
        }

        match self.tool {
            Tool::Line { first: Some(f), last } => {
                keys.push(f);
                keys.extend(last);
            }
            Tool::Rectangle { first: Some(a) }
            | Tool::Circle { center: Some(a) }
            | Tool::Polygon { center: Some(a) }
            | Tool::Rect3 { a: Some(a), .. } => keys.push(a),
            Tool::Slot { a, b, .. } => keys.extend(a.into_iter().chain(b)),
            Tool::Arc { a, b } => keys.extend(a.into_iter().chain(b)),
            Tool::Ellipse { center: Some(c), major } => keys.extend(std::iter::once(c).chain(major)),
            Tool::Spline { ref points, .. } | Tool::ByPoints { pts: ref points, .. } => keys.extend(points.iter().copied()),
            _ => {}
        }
        let screen_dist = |p: DVec2| self.to_screen(plane.to_world(p)).map(|s| to_d(s).distance(to_d(cursor)));
        // A pencil or a finger reaches a little farther for points and guide lines than a mouse.
        let slop = self.pick_slop.max(1.0) as f64 - 1.0;
        let (snap_px, align_px) = (SNAP_PX * (1.0 + slop * 0.6), ALIGN_PX * (1.0 + slop * 0.3));
        let mut best: Option<(f64, DVec2, &'static str)> = None;
        for (i, k) in keys.iter().enumerate() {
            // (Snap to 3D Guide Points has its own switch.)
            if !self.snap_opts.guide_points && !(first_3d..end_3d).contains(&i) {
                continue;
            }
            if let Some(dpx) = screen_dist(*k)
                && dpx < snap_px
                && best.is_none_or(|(b, ..)| dpx < b)
            {
                best = Some((dpx, *k, names.get(i).copied().unwrap_or("Point")));
            }
        }
        // Compete with key points before either curve can capture the pointer on its own.
        // Only test nearby model edges, using the same drag exclusions as sketch crossings.
        if drawing
            && self.snap_opts.points_3d
            && self.snap_opts.guide_points
            && (self.curve_drag.is_none() || dragged.is_some())
            && let Some(entities) = &snap_curves
            && !entities.is_empty()
            && entities.len() <= 200
        {
            for edge in self.body_edges_on(&plane).iter() {
                if nearest_on(&edge.curve, local).and_then(screen_dist).is_none_or(|d| d > snap_px * 2.0) {
                    continue;
                }
                for p in shapecraft_doc::sketch_ops::edge_crossings(entities, &edge.curve) {
                    if let Some(d) = screen_dist(p)
                        && d < snap_px
                        && best.is_none_or(|(b, ..)| d < b)
                    {
                        best = Some((d, p, "Intersection"));
                    }
                }
            }
        }
        if let Some((_, p, name)) = best {
            return Some(Snap { p, point: true, guides: Vec::new(), name: Some(name), curve: None, body_edge: None, from: None });
        }
        // A body's point off the plane, straight onto it.
        if drawing
            && self.snap_opts.points_3d
            && self.snap_opts.distant_edges
            && let Some(f) = self.far_point_snap(&plane, cursor, snap_px * 0.7)
        {
            return Some(Snap {
                p: f.p,
                point: true,
                guides: Vec::new(),
                name: Some(f.name),
                curve: None,
                body_edge: None,
                from: Some(f.at),
            });
        }
        // Anywhere along a curve of the sketch: the nearest point on it (#102). Key points above win; a curve being
        // dragged would only catch itself (a dragged point snaps to the curves that stay).
        if self.snap_opts.guide_points
            && (self.curve_drag.is_none() || dragged.is_some())
            && let Some(entities) = &snap_curves
            && entities.len() <= 5000
        {
            let mut on: Option<(f64, DVec2, u32)> = None;
            for (i, e) in entities.iter().enumerate() {
                if let Some(q) = nearest_on(e, local)
                    && let Some(dpx) = screen_dist(q)
                    && dpx < snap_px * 0.8
                    && on.is_none_or(|(b, ..)| dpx < b)
                {
                    on = Some((dpx, q, i as u32));
                }
            }
            if let Some((_, p, i)) = on {
                let (p, guides) = match entities.get(i as usize) {
                    Some(curve) => self.guide_on_curve(&plane, curve, local, p, &keys, &screen_dist, align_px),
                    None => (p, Vec::new()),
                };
                let i = orig.get(i as usize).map_or(i, |&k| k as u32);
                return Some(Snap { p, point: true, guides, name: Some("Edge"), curve: Some(i), body_edge: None, from: None });
            }
        }
        if self.snap_opts.points_3d && (self.curve_drag.is_none() || dragged.is_some()) {
            let edges = self.body_edges_on(&plane);
            let on = edges
                .iter()
                .filter_map(|edge| {
                    let p = nearest_on(&edge.curve, local)?;
                    let d = screen_dist(p)?;
                    (d < snap_px * 0.8).then_some((d, p, edge))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, p, edge)) = on {
                let (p, guides) = self.guide_on_curve(&plane, &edge.curve, local, p, &keys, &screen_dist, align_px);
                return Some(Snap { p, point: true, guides, name: None, curve: None, body_edge: Some(edge.curve.clone()), from: None });
            }
        }
        // Along another sketch's curve: one on this plane, or in a view straight at it one off it.
        if drawing && self.snap_opts.guide_points {
            let off = self.snap_opts.distant_edges && self.square_to(&plane);
            let curves = self.sketch_curves_on(&plane);
            let on = curves
                .iter()
                .filter(|(_, on)| *on || off)
                .filter_map(|(e, _)| {
                    let p = nearest_on(e, local)?;
                    let d = screen_dist(p)?;
                    (d < snap_px * 0.8).then_some((d, p, e))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, p, e)) = on {
                let (p, guides) = self.guide_on_curve(&plane, e, local, p, &keys, &screen_dist, align_px);
                return Some(Snap { p, point: true, guides, name: None, curve: None, body_edge: Some(e.clone()), from: None });
            }
        }
        if drawing
            && self.snap_opts.points_3d
            && self.snap_opts.distant_edges
            && let Some((edge, p, at)) = self.far_edge_snap(&plane, cursor)
        {
            let (p, guides) = self.guide_on_curve(&plane, &edge, local, p, &keys, &screen_dist, align_px);
            let at = if guides.is_empty() {
                at
            } else {
                let n = plane.normal();
                plane.to_world(p) + n * (at - plane.origin).dot(n)
            };
            return Some(Snap { p, point: true, guides, name: None, curve: None, body_edge: Some(edge), from: Some(at) });
        }
        if !self.snap_opts.guide_lines {
            return Some(Snap {
                p: self.grid_snapped(local),
                point: false,
                guides: Vec::new(),
                name: None,
                curve: None,
                body_edge: None,
                from: None,
            });
        }
        // Line up with a key point: same u (vertical guide) and/or same v (horizontal guide).
        let mut vertical: Option<(f64, DVec2)> = None;
        let mut horizontal: Option<(f64, DVec2)> = None;
        for k in &keys {
            if let Some(dpx) = screen_dist(DVec2::new(k.x, local.y))
                && dpx < align_px
                && vertical.is_none_or(|(b, _)| dpx < b)
            {
                vertical = Some((dpx, *k));
            }
            if let Some(dpx) = screen_dist(DVec2::new(local.x, k.y))
                && dpx < align_px
                && horizontal.is_none_or(|(b, _)| dpx < b)
            {
                horizontal = Some((dpx, *k));
            }
        }
        let mut p = self.grid_snapped(local);
        if let Some((_, k)) = vertical {
            p.x = k.x;
        }
        if let Some((_, k)) = horizontal {
            p.y = k.y;
        }
        let guides = vertical.into_iter().chain(horizontal).map(|(_, k)| (k, p)).collect();
        Some(Snap { p, point: false, guides, name: None, curve: None, body_edge: None, from: None })
    }

    /// Where a horizontal or vertical guide line from a key point crosses `curve` near the pointer: keeps the guide
    /// line visible when hovering onto a curve and snaps onto the crossing.
    #[allow(clippy::too_many_arguments)]
    fn guide_on_curve(
        &self,
        plane: &SketchPlane,
        curve: &SketchEntity,
        local: DVec2,
        fallback: DVec2,
        keys: &[DVec2],
        screen_dist: &impl Fn(DVec2) -> Option<f64>,
        align_px: f64,
    ) -> (DVec2, Vec<(DVec2, DVec2)>) {
        if !self.snap_opts.guide_lines {
            return (fallback, Vec::new());
        }
        let Some(fallback_screen) = self.to_screen(plane.to_world(fallback)) else {
            return (fallback, Vec::new());
        };
        let mut best: [Option<(f64, DVec2, DVec2)>; 2] = [None, None];
        let mut hits = Vec::new();
        for k in keys {
            for (axis, slot) in best.iter_mut().enumerate() {
                let mut proj = local;
                proj[axis] = k[axis];
                if !screen_dist(proj).is_some_and(|d| d < align_px) {
                    continue;
                }
                hits.clear();
                curve_axis_crossings(curve, axis, k[axis], &mut hits);
                for &q in &hits {
                    if q.distance(*k) < 1e-6 {
                        continue;
                    }
                    let Some(qs) = self.to_screen(plane.to_world(q)) else { continue };
                    if to_d(fallback_screen).distance(to_d(qs)) >= align_px {
                        continue;
                    }
                    if let Some(dpx) = screen_dist(q)
                        && slot.is_none_or(|(g, ..)| dpx < g)
                    {
                        *slot = Some((dpx, q, *k));
                    }
                }
            }
        }
        match best {
            [Some((dv, qv, kv)), Some((dh, qh, kh))] if qv.distance(qh) < 1e-4 => {
                let q = if dv <= dh { qv } else { qh };
                (q, vec![(kv, q), (kh, q)])
            }
            [Some((dv, qv, kv)), Some((dh, qh, kh))] => {
                if dv <= dh {
                    (qv, vec![(kv, qv)])
                } else {
                    (qh, vec![(kh, qh)])
                }
            }
            [Some((_, q, k)), None] | [None, Some((_, q, k))] => (q, vec![(k, q)]),
            [None, None] => (fallback, Vec::new()),
        }
    }

    /// The arc being drawn as (start, a point on it, end). With only the start placed, it runs to the pointer with
    /// the typed sweep (45° until one is typed), bulging so its center is on the left of start→pointer on screen;
    /// with both ends placed it passes through the pointer, or takes the typed sweep on the pointer's side.
    pub(in crate::workspace) fn arc_preview(&self, a: DVec2, b: Option<DVec2>, cursor: DVec2) -> Option<(DVec2, DVec2, DVec2)> {
        let typed = self.numeric.as_deref().and_then(|t| self.eval_angle(t)).filter(|v| v.abs() > 1e-6 && v.abs() < 360.0);
        if let (None, None, Some(dir)) = (b, typed, self.pen_stroke.arc) {
            return super::pen_arc::tangent_arc(a, dir, cursor);
        }
        let (end, bulge_sign) = match b {
            None => {
                let pl = self.sketch_plane()?;
                let n = (cursor - a).perp().normalize_or_zero();
                let m = (a + cursor) * 0.5;
                // Which in-plane normal points left of start→pointer on screen.
                let left = match (self.to_screen(pl.to_world(a)), self.to_screen(pl.to_world(cursor)), self.to_screen(pl.to_world(m + n))) {
                    (Some(sa), Some(sb), Some(sn)) => {
                        let d = sb - sa;
                        (sn - (sa + d * 0.5)).dot(vec2(d.y, -d.x)) >= 0.0
                    }
                    _ => true,
                };
                // The bulge is opposite the center.
                (cursor, if left { -1.0 } else { 1.0 })
            }
            Some(b) => {
                if typed.is_none() {
                    return shapecraft_doc::circle_through(a, cursor, b).map(|_| (a, cursor, b));
                }
                let n = (b - a).perp().normalize_or_zero();
                (b, if (cursor - a).dot(n) >= 0.0 { 1.0 } else { -1.0 })
            }
        };
        let sweep = typed.unwrap_or(if b.is_none() { 45.0 } else { 0.0 }).abs().to_radians();
        let chord = a.distance(end);
        if chord < 1e-9 || sweep < 1e-9 {
            return None;
        }
        let n = (end - a).perp().normalize_or_zero() * bulge_sign;
        let r = chord / (2.0 * (sweep / 2.0).sin());
        let d = r * (sweep / 2.0).cos();
        // Center on -n at distance d (behind the chord past 180°); the curve's middle on +n.
        let mid = (a + end) * 0.5 + n * (r - d);
        Some((a, mid, end))
    }

    /// The hovered key point's name in a small dark label just above it.
    pub(super) fn paint_point_label(&self, painter: &egui::Painter) {
        // Only without a tool running; a drawing tool shows its purple snap mark instead, and
        // names only the origin (as observed). Nor while a curve, a side or a point is dragged.
        if self.session.active_sketch.is_none()
            || self.sketch_drag.is_some()
            || self.curve_drag.is_some()
            || self.side_drag.is_some()
            || self.over_lock(painter.ctx())
        {
            return;
        }
        let Some(snap) = self.sketch_snap() else { return };
        let (Some(name), Some(pl)) = (snap.name, self.sketch_plane()) else { return };
        if !matches!(self.tool, Tool::Idle) && !(name == "Origin" && self.tool.is_sketch_tool()) {
            return;
        }
        let Some(at) = self.to_screen(pl.to_world(snap.p)) else { return };
        let g = painter.layout_no_wrap(name.to_string(), theme::strong(12.5), Color32::WHITE);
        let r = Rect::from_center_size(at - vec2(0.0, 31.0), g.size() + vec2(16.0, 11.0));
        painter.rect_filled(r, egui::CornerRadius::same(5), theme::c(0x2c2c2e));
        painter.rect_stroke(r, egui::CornerRadius::same(5), Stroke::new(1.0, theme::c(0x48484a)), egui::StrokeKind::Inside);
        painter.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    }

    /// With Snap ▸ Grid on, the point rounded to the grid (when it's within a few pixels of a grid line).
    pub(super) fn grid_snapped(&self, p: DVec2) -> DVec2 {
        if !self.snap_opts.grid {
            return p;
        }
        let wpp = self.camera.world_per_pixel(self.size().y);
        let step = self.grid_locked.unwrap_or_else(|| shapecraft_render::grid_step_in(wpp, self.session.doc.units.scale()));
        let near = |v: f64| {
            let r = (v / step).round() * step;
            if (r - v).abs() / wpp < 6.0 { r } else { v }
        };
        DVec2::new(near(p.x), near(p.y))
    }

    /// A point picked in 3D: a notable point near the pointer (a body corner, an edge's middle, a round edge's
    /// center), else where the pointer meets the model.
    pub(in crate::workspace) fn snap_point(&self, c: Pos2) -> Option<DVec3> {
        self.snap_key_point(c).or_else(|| self.pick_at(c).map(|(_, hit)| hit))
    }

    /// A round edge's center within 12 px of `c` and the flat face around that rim it lies on: where a sketch tool
    /// waiting for its plane starts when its first point is aimed at the middle of a hole or a disc (#157; inside a
    /// hole the pointer meets nothing of the face).
    pub(in crate::workspace) fn rim_center_face(&self, c: Pos2) -> Option<(shapecraft_doc::ItemId, u32, DVec3)> {
        let eye = self.camera.eye();
        let mut best: Option<(f32, f64, shapecraft_doc::ItemId, [u32; 2], DVec3)> = None;
        for body in self.session.doc.bodies.iter().filter(|b| self.session.doc.item_shown(b.id)) {
            let m = &body.mesh;
            for (k, line) in m.edges.iter().enumerate() {
                let (Some(a), Some(b)) = (line.first(), line.last()) else { continue };
                let (a, b) = (DVec3::from(a.map(f64::from)), DVec3::from(b.map(f64::from)));
                if line.len() <= 3 || a.distance(b) > 1e-6 {
                    continue;
                }
                let ring = &line[..line.len() - 1];
                let center = ring.iter().map(|p| DVec3::from(p.map(f64::from))).sum::<DVec3>() / ring.len() as f64;
                let Some(s) = self.to_screen(center) else { continue };
                let (d, depth) = ((s - c).length(), eye.distance(center));
                if d < 12.0 && best.is_none_or(|(bd, bz, ..)| d < bd - 0.5 || (d <= bd + 0.5 && depth < bz)) {
                    best = Some((d, depth, body.id, m.edge_faces.get(k).copied().unwrap_or([u32::MAX; 2]), center));
                }
            }
        }
        let (_, _, body, faces, center) = best?;
        let shape = &self.session.doc.body(body)?.shape;
        faces.into_iter().filter(|f| *f != u32::MAX).find_map(|f| {
            let fp = self.session.kernel.face_plane(shape, f).ok().flatten()?;
            let n = fp.normal.try_normalize()?;
            ((center - fp.origin).dot(n).abs() < 1e-3 * (1.0 + center.length() * 1e-3)).then_some((body, f, center))
        })
    }

    /// The real point near `c` (within 12 px): a body vertex, an edge's middle, a round edge's center, or a shown
    /// sketch's end, corner or center. `None` off them.
    pub(in crate::workspace) fn snap_key_point(&self, c: Pos2) -> Option<DVec3> {
        let mut best: Option<(f32, f64, DVec3)> = None;
        let eye = self.camera.eye();
        for body in self.session.doc.bodies.iter().filter(|b| self.session.doc.item_shown(b.id)) {
            for line in &body.mesh.edges {
                let (Some(a), Some(b)) = (line.first(), line.last()) else { continue };
                let (a, b) = (DVec3::from(a.map(f64::from)), DVec3::from(b.map(f64::from)));
                let mid = line.get(line.len() / 2).map(|m| DVec3::from(m.map(f64::from)));
                // A closed edge (a circle's rim) also offers its center (#33).
                let center = (line.len() > 3 && a.distance(b) < 1e-6).then(|| {
                    let pts = &line[..line.len() - 1];
                    pts.iter().map(|p| DVec3::from(p.map(f64::from))).sum::<DVec3>() / pts.len() as f64
                });
                for p in [Some(a), Some(b), mid.filter(|_| line.len() > 2).or(Some((a + b) / 2.0)), center].into_iter().flatten() {
                    if let Some(s) = self.to_screen(p) {
                        let d = (s - c).length();
                        // Points on the same spot on screen (a cylinder's two centers seen end on): the one facing
                        // the viewer.
                        let depth = eye.distance(p);
                        if d < 12.0 && best.is_none_or(|(bd, bz, _)| d < bd - 0.5 || (d <= bd + 0.5 && depth < bz)) {
                            best = Some((d, depth, p));
                        }
                    }
                }
            }
        }
        for sk in self.session.doc.sketches.iter().filter(|s| self.session.doc.item_shown(s.id)) {
            for e in &sk.entities {
                for q in shapecraft_doc::constraints::points(e) {
                    let p = sk.plane.to_world(q);
                    if let Some(s) = self.to_screen(p) {
                        let d = (s - c).length();
                        let depth = eye.distance(p);
                        if d < 12.0 && best.is_none_or(|(bd, bz, _)| d < bd - 0.5 || (d <= bd + 0.5 && depth < bz)) {
                            best = Some((d, depth, p));
                        }
                    }
                }
            }
        }
        best.map(|(_, _, p)| p)
    }

    /// The snap points Translate shows on the items it moves (as observed, 26.230): each body's corners, edge middles
    /// and flat faces' centers, and each sketch's curve points; each with the normals of the flat faces it lies on
    /// (none: always in view).
    pub(in crate::workspace) fn key_points_of(&self, items: &[shapecraft_doc::ItemId]) -> Vec<(DVec3, Vec<DVec3>)> {
        let mut out: Vec<(DVec3, Vec<DVec3>)> = Vec::new();
        let mut add = |p: DVec3, normals: &[Option<DVec3>]| {
            let i = match out.iter().position(|(q, _)| q.distance(p) < 1e-6) {
                Some(i) => i,
                None => {
                    out.push((p, Vec::new()));
                    out.len() - 1
                }
            };
            for n in normals.iter().flatten() {
                if !out[i].1.iter().any(|m| m.dot(*n) > 0.9999) {
                    out[i].1.push(*n);
                }
            }
        };
        for id in items {
            if let Some(body) = self.session.doc.body(*id) {
                let mut faces: Vec<u32> = body.mesh.triangle_faces.clone();
                faces.sort_unstable();
                faces.dedup();
                let many = faces.len() > 200;
                // Flat faces' outward normals (a part with very many faces: its points always show).
                let normal = |f: u32| -> Option<DVec3> {
                    if many || f == u32::MAX {
                        return None;
                    }
                    self.session.kernel.face_plane(&body.shape, f).ok().flatten().map(|fp| fp.normal)
                };
                for (k, line) in body.mesh.edges.iter().enumerate() {
                    let (Some(a), Some(b)) = (line.first(), line.last()) else { continue };
                    let (a, b) = (DVec3::from(a.map(f64::from)), DVec3::from(b.map(f64::from)));
                    let ns: Vec<Option<DVec3>> =
                        body.mesh.edge_faces.get(k).map_or(Vec::new(), |fs| fs.iter().map(|f| normal(*f)).collect());
                    if line.len() > 3 && a.distance(b) < 1e-6 {
                        // A closed edge (a circle's rim): its center.
                        let pts = &line[..line.len() - 1];
                        add(pts.iter().map(|p| DVec3::from(p.map(f64::from))).sum::<DVec3>() / pts.len() as f64, &ns);
                        continue;
                    }
                    add(a, &ns);
                    add(b, &ns);
                    add(line.get(line.len() / 2).filter(|_| line.len() > 2).map_or((a + b) / 2.0, |m| DVec3::from(m.map(f64::from))), &ns);
                }
                if !many {
                    for f in faces {
                        if let Some(n) = normal(f)
                            && let Ok((_, c)) = self.session.kernel.measure(&body.shape, shapecraft_kernel::SubShape::Face(f))
                        {
                            add(c, &[Some(n)]);
                        }
                    }
                }
            } else if let Some(sk) = self.session.doc.sketch(*id) {
                for e in &sk.entities {
                    for q in shapecraft_doc::constraints::points(e) {
                        add(sk.plane.to_world(q), &[]);
                    }
                }
            }
        }
        out
    }

    /// Translate's dots in view: those on a flat face turned towards the viewer (or on no flat face at all).
    pub(in crate::workspace) fn dots_in_view<'a>(&self, dots: &'a [(DVec3, Vec<DVec3>)]) -> impl Iterator<Item = DVec3> + 'a {
        let (eye, back, ortho) = (self.camera.eye(), self.camera.back(), self.camera.is_ortho());
        dots.iter()
            .filter(move |(p, ns)| ns.is_empty() || ns.iter().any(|n| n.dot(if ortho { back } else { eye - *p }) > 1e-9))
            .map(|(p, _)| *p)
    }

    /// The snap points of the flat face under the pointer, for Translate: its center too, and the centers of its round
    /// edges (DavidB63).
    pub(super) fn face_points_under(&self, c: Pos2) -> Vec<DVec3> {
        let Some((body, face)) = self.face_through_edges(c) else { return Vec::new() };
        self.align_face_dots(body, face).map_or(Vec::new(), |f| f.dots.iter().map(|d| d.at).collect())
    }

    /// The body face nearest the viewer under the pointer, its edges and what is sketched on it aside.
    fn face_through_edges(&self, c: Pos2) -> Option<(shapecraft_doc::ItemId, u32)> {
        self.hits_through(c).into_iter().find_map(|(p, _)| match p {
            Pick::Face { body, face } => Some((body, face)),
            _ => None,
        })
    }

    /// Whether the model is in front of `p`, seen at its place on screen `s`.
    fn covered(&self, p: DVec3, s: Pos2) -> bool {
        let (o, d) = self.camera.ray(self.local(s), self.size());
        let front = self.hits_through(s).into_iter().find(|(p, _)| matches!(p, Pick::Face { .. }));
        front.is_some_and(|(_, at)| at + self.camera.distance * 0.002 < (p - o).dot(d))
    }

    /// Where a Translate point lands: on the nearest snap point within 12 px (the items' own dots, any corner, edge
    /// middle or round edge's center, or the middle of the face under the pointer), else on the model under the
    /// pointer, else on the ground grid in front of the camera.
    pub(in crate::workspace) fn translate_snap(&self, c: Pos2, dots: &[(DVec3, Vec<DVec3>)]) -> Option<DVec3> {
        let own = self
            .dots_in_view(dots)
            .chain(self.face_points_under(c))
            .filter_map(|p| self.to_screen(p).map(|s| ((s - c).length(), p)))
            .filter(|(d, _)| *d < 12.0)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let key = self.snap_key_point(c).and_then(|p| self.to_screen(p).map(|s| ((s - c).length(), p)));
        match (own, key) {
            // One hidden behind the face doesn't take it from the face's own.
            (Some((d, p)), Some((k, q))) => {
                let nearer = k + 0.5 < d && !self.to_screen(q).is_some_and(|s| self.covered(q, s));
                return Some(if nearer { q } else { p });
            }
            (Some((_, p)), None) => return Some(p),
            (None, Some((_, q))) => return Some(q),
            (None, None) => {}
        }
        if let Some((_, hit)) = self.pick_at(c) {
            return Some(hit);
        }
        let (o, d) = self.camera.ray(self.local(c), self.size());
        let t = -o.z / d.z;
        (t.is_finite() && t > 0.0).then(|| o + d * t)
    }

    /// Where a dragged gizmo center lands: on the world origin when near it (`true`, to turn or copy around it), on
    /// a corner or an edge's middle near it (`true`, as observed), on the center of the round edge or curve under the
    /// pointer (`true`, #226), on the model there, snapping to a face's center when near it (`true`), else on the ground.
    pub(super) fn relocation_target(&self, p: Pos2) -> Option<(DVec3, bool)> {
        let picked = self.pick_at(p);
        // The origin, unless the model hides it there: then the face in front of it is meant.
        let eye = self.camera.eye();
        let hidden = picked.as_ref().is_some_and(|(_, hit)| hit.distance(eye) + 1e-6 < eye.length());
        if !hidden && self.to_screen(DVec3::ZERO).is_some_and(|s| (s - p).length() < 12.0) {
            return Some((DVec3::ZERO, true));
        }
        let round = picked.as_ref().and_then(|(pick, _)| self.round_center(pick));
        // A rim's seam and the point across from it are no places of their own.
        let seam = |k: DVec3| round.is_some_and(|(c, r)| r.is_some_and(|r| (k.distance(c) - r).abs() < 1e-3 * (1.0 + r)));
        if let Some(k) = self.snap_key_point(p).filter(|k| !seam(*k)) {
            return Some((k, true));
        }
        if let Some((c, _)) = round {
            return Some((c, true));
        }
        let Some((pick, hit)) = picked else {
            // Off the model: where the pointer's ray meets the ground, in front of the camera only.
            let (o, d) = self.camera.ray(self.local(p), self.size());
            let t = -o.z / d.z;
            return (t.is_finite() && t > 0.0).then(|| (o + d * t, false));
        };
        let center = match pick {
            Pick::Face { body, face } => self
                .session
                .doc
                .body(body)
                .and_then(|b| self.session.kernel.measure(&b.shape, shapecraft_kernel::SubShape::Face(face)).ok())
                .map(|(_, c)| c),
            _ => None,
        };
        let near = center.filter(|c| self.to_screen(*c).is_some_and(|s| (s - p).length() < 16.0));
        Some((near.unwrap_or(hit), near.is_some()))
    }

    /// The center of a picked round edge or sketch curve, with its radius when it goes all the way round.
    fn round_center(&self, pick: &Pick) -> Option<(DVec3, Option<f64>)> {
        use shapecraft_kernel::EdgeCurve;
        match *pick {
            Pick::Edge { body, edge } => {
                let shape = &self.session.doc.body(body)?.shape;
                match self.session.kernel.edge_curve(shape, edge).ok()?.recognized() {
                    EdgeCurve::Circle { center, radius, .. } => Some((center, Some(radius))),
                    EdgeCurve::Arc { a, mid, b } => super::align_drag::circle_center(a, mid, b).map(|c| (c, None)),
                    _ => None,
                }
            }
            Pick::SketchEntity { sketch, entity } => {
                let sk = self.session.doc.sketch(sketch)?;
                match *sk.entities.get(entity as usize)? {
                    SketchEntity::Circle { center, radius } => Some((sk.plane.to_world(center), Some(radius))),
                    SketchEntity::Arc { a, mid, b } => {
                        let [a, mid, b] = [a, mid, b].map(|q| sk.plane.to_world(q));
                        super::align_drag::circle_center(a, mid, b).map(|c| (c, None))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

impl Workspace {
    /// A gizmo frame lying on the flat face under `p`: Z out of the face, X the world axis that lies flattest in it.
    pub(super) fn face_frame_at(&self, p: Pos2) -> Option<crate::workspace::tools::GizmoFrame> {
        let (Pick::Face { body, face }, _) = self.pick_at(p)? else { return None };
        let b = self.session.doc.body(body)?;
        let n = self.session.kernel.face_plane(&b.shape, face).ok()??.normal.normalize_or_zero();
        let x = [DVec3::X, DVec3::Y, DVec3::Z]
            .into_iter()
            .map(|a| a - n * a.dot(n))
            .max_by(|a, b| a.length().total_cmp(&b.length()))?
            .normalize_or_zero();
        (n.length() > 0.5 && x.length() > 0.5).then(|| crate::workspace::tools::GizmoFrame {
            axes: [x, n.cross(x), n],
            planar: false,
            turns: true,
            flips: None,
            line: false,
        })
    }
}

/// The point halfway along an edge's polyline.
fn halfway(line: &[[f32; 3]]) -> DVec3 {
    let pts: Vec<DVec3> = line.iter().map(|p| DVec3::new(exact(p[0]), exact(p[1]), exact(p[2]))).collect();
    let mut left = pts.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() / 2.0;
    for w in pts.windows(2) {
        let l = w[0].distance(w[1]);
        if l >= left && l > 0.0 {
            return w[0].lerp(w[1], left / l);
        }
        left -= l;
    }
    pts.first().copied().unwrap_or(DVec3::NAN)
}

/// The middles of a mesh's flat faces that lie parallel to the plane with normal `n`.
fn flat_face_middles(m: &shapecraft_kernel::Mesh, n: DVec3) -> Vec<DVec3> {
    let mut faces: std::collections::BTreeMap<u32, (f64, DVec3, bool)> = std::collections::BTreeMap::new();
    for (t, tri) in m.indices.as_chunks::<3>().0.iter().enumerate() {
        let v = |i: u32| m.positions.get(i as usize).map(|p| DVec3::from(p.map(f64::from)));
        let (Some(a), Some(b), Some(c)) = (v(tri[0]), v(tri[1]), v(tri[2])) else { continue };
        let across = (b - a).cross(c - a);
        let area = across.length() / 2.0;
        let e = faces.entry(m.triangle_faces.get(t).copied().unwrap_or(u32::MAX)).or_insert((0.0, DVec3::ZERO, true));
        e.0 += area;
        e.1 += (a + b + c) / 3.0 * area;
        e.2 &= across.cross(n).length() <= 2e-3 * area;
    }
    faces.into_values().filter(|(area, _, flat)| *flat && *area > 1e-12).map(|(area, sum, _)| sum / area).collect()
}

pub(super) fn to_d(p: Pos2) -> DVec2 {
    DVec2::new(p.x as f64, p.y as f64)
}

/// A curve's key points with what each is called.
fn named_key_points(e: &SketchEntity) -> Vec<(DVec2, &'static str)> {
    let pts = key_points(e);
    let n = pts.len();
    pts.into_iter()
        .enumerate()
        .map(|(i, p)| {
            let name = match e {
                SketchEntity::Line { .. } => ["Endpoint", "Endpoint", "Midpoint"][i.min(2)],
                SketchEntity::Rectangle { .. } => {
                    ["Endpoint", "Endpoint", "Endpoint", "Endpoint", "Midpoint", "Midpoint", "Midpoint", "Midpoint", "Center"][i.min(8)]
                }
                SketchEntity::Polygon { .. } if i + 1 == n => "Center",
                SketchEntity::Polygon { .. } => "Endpoint",
                SketchEntity::Arc { .. } if i == 1 => "Midpoint",
                SketchEntity::Arc { .. } => "Endpoint",
                SketchEntity::Circle { .. } | SketchEntity::Ellipse { .. } => "Center",
                SketchEntity::Spline { .. } if i == 0 || i + 1 == n => "Endpoint",
                SketchEntity::ControlSpline { .. } => "Endpoint",
                _ => "Point",
            };
            (p, name)
        })
        .collect()
}

fn key_points(e: &SketchEntity) -> Vec<DVec2> {
    match *e {
        SketchEntity::Line { a, b } => vec![a, b, (a + b) / 2.0],
        SketchEntity::Rectangle { min, max } => {
            let c = (min + max) / 2.0;
            vec![
                min,
                max,
                DVec2::new(min.x, max.y),
                DVec2::new(max.x, min.y),
                DVec2::new(c.x, min.y),
                DVec2::new(c.x, max.y),
                DVec2::new(min.x, c.y),
                DVec2::new(max.x, c.y),
                c,
            ]
        }
        SketchEntity::Circle { center, .. } => vec![center],
        SketchEntity::Polygon { center, radius, sides, angle, .. } => {
            let mut v = SketchEntity::polygon_points(center, radius, sides, angle);
            v.push(center);
            v
        }
        SketchEntity::Arc { a, mid, b } => vec![a, mid, b],
        SketchEntity::Ellipse { center, .. } => vec![center],
        SketchEntity::Spline { ref points } => points.clone(),
        SketchEntity::ControlSpline { ref poles } => poles.first().into_iter().chain(poles.last()).copied().collect(),
        SketchEntity::Text { origin, .. } => vec![origin],
    }
}

/// Whether angle `ang` lies within the arc starting at `t0` with signed `sweep`.
fn angle_on_arc(t0: f64, sweep: f64, ang: f64) -> bool {
    let eps = 1e-6;
    let tau = std::f64::consts::TAU;
    let d = if sweep >= 0.0 { (ang - t0).rem_euclid(tau) } else { (t0 - ang).rem_euclid(tau) };
    d <= sweep.abs() + eps || tau - d <= eps
}

/// Exact points where the axis-aligned guide line (`p[axis] == v`) crosses `e`.
fn curve_axis_crossings(e: &SketchEntity, axis: usize, v: f64, out: &mut Vec<DVec2>) {
    let seg = |a: DVec2, b: DVec2, out: &mut Vec<DVec2>| {
        let (da, db) = (a[axis] - v, b[axis] - v);
        if da * db <= 0.0 && (da - db).abs() >= 1e-12 {
            out.push(a + (b - a) * (da / (da - db)));
        }
    };
    let circle = |center: DVec2, radius: f64, out: &mut Vec<DVec2>| {
        if radius <= 0.0 {
            return;
        }
        let d = v - center[axis];
        if d.abs() > radius + 1e-9 {
            return;
        }
        let clamped = d.clamp(-radius, radius);
        let rem = (radius * radius - clamped * clamped).max(0.0).sqrt();
        let make = |s: f64| {
            let mut q = center;
            q[axis] = center[axis] + clamped;
            q[1 - axis] = center[1 - axis] + s;
            q
        };
        if rem <= 1e-9 {
            out.push(make(0.0));
        } else {
            out.push(make(rem));
            out.push(make(-rem));
        }
    };
    match *e {
        SketchEntity::Line { a, b } => seg(a, b, out),
        SketchEntity::Circle { center, radius } => circle(center, radius, out),
        SketchEntity::Arc { a, mid, b } => match shapecraft_doc::sketch_ops::arc_frame(a, mid, b) {
            Some((center, radius, t0, sweep)) => {
                let start = out.len();
                circle(center, radius, out);
                let mut i = start;
                while i < out.len() {
                    if angle_on_arc(t0, sweep, (out[i] - center).to_angle()) {
                        i += 1;
                    } else {
                        out.swap_remove(i);
                    }
                }
            }
            None => seg(a, b, out),
        },
        SketchEntity::Ellipse { center, rx, ry, angle } => {
            let (sa, ca) = angle.sin_cos();
            let (u, w) = (DVec2::new(ca, sa), DVec2::new(-sa, ca));
            let (a, b, c) = (rx * u[axis], ry * w[axis], v - center[axis]);
            let r = a.hypot(b);
            if r > 1e-12 && c.abs() <= r + 1e-9 {
                let phi = b.atan2(a);
                let delta = (c / r).clamp(-1.0, 1.0).acos();
                let eval = |th: f64| {
                    let (st, ct) = th.sin_cos();
                    center + u * (rx * ct) + w * (ry * st)
                };
                if delta <= 1e-9 || (std::f64::consts::PI - delta).abs() <= 1e-9 {
                    out.push(eval(phi + delta));
                } else {
                    out.push(eval(phi + delta));
                    out.push(eval(phi - delta));
                }
            }
        }
        SketchEntity::Text { .. } => {}
        _ => {
            for o in e.outlines() {
                for w in o.windows(2) {
                    seg(w[0], w[1], out);
                }
            }
        }
    }
}

/// The point of a sketch curve nearest `p`: exact on lines, circles and arcs, along the drawn outline otherwise.
/// Text has none (its letters aren't curves to draw onto).
fn nearest_on(e: &SketchEntity, p: DVec2) -> Option<DVec2> {
    match *e {
        SketchEntity::Line { a, b } => {
            let (_, t) = seg_dist(p, a, b);
            Some(a + (b - a) * t)
        }
        SketchEntity::Circle { center, radius } => Some(center + (p - center).try_normalize()? * radius),
        SketchEntity::Text { .. } => None,
        _ => {
            let mut best: Option<(f64, DVec2)> = None;
            for o in e.outlines() {
                for w in o.windows(2) {
                    let (d, t) = seg_dist(p, w[0], w[1]);
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, w[0] + (w[1] - w[0]) * t));
                    }
                }
            }
            let q = best?.1;
            // An arc's outline is chords: put the point back on the arc itself.
            if let SketchEntity::Arc { a, mid, b } = *e
                && let Some((c, r)) = shapecraft_doc::circle_through(a, mid, b)
            {
                return Some(c + (q - c).try_normalize()? * r);
            }
            Some(q)
        }
    }
}

pub(super) fn seg_dist(p: DVec2, a: DVec2, b: DVec2) -> (f64, f64) {
    let ab = b - a;
    let l2 = ab.length_squared();
    let t = if l2 > 0.0 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((a + ab * t).distance(p), t)
}

/// A slot's two end centers: as clicked, or the second one and its mirror through the middle.
pub(super) fn slot_ends(middle: bool, a: DVec2, b: DVec2) -> (DVec2, DVec2) {
    if middle { (a * 2.0 - b, b) } else { (a, b) }
}

/// Where a slot's second click lands: at the cursor, or on a fixed length's end toward it.
pub(in crate::workspace) fn slot_end(middle: bool, a: DVec2, cursor: DVec2, length: Option<f64>) -> DVec2 {
    match length {
        Some(v) => a + (cursor - a).normalize_or(DVec2::X) * if middle { v / 2.0 } else { v },
        None => cursor,
    }
}

/// A slot's radius: the cursor's distance from the nearest arc center, which beside the slot is its
/// distance from the center line and past either end its distance from that end's center.
pub(in crate::workspace) fn slot_radius(a: DVec2, b: DVec2, cursor: DVec2) -> f64 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 { ((cursor - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    cursor.distance(a + d * t)
}

/// The other half-axis of an ellipse with center `c` and first axis end `m`: the cursor's distance from that axis.
pub(super) fn ellipse_minor(c: DVec2, m: DVec2, cursor: DVec2) -> f64 {
    (cursor - c).dot((m - c).normalize_or_zero().perp()).abs()
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    #[test]
    fn slot_radius_is_the_distance_to_the_nearest_arc_center() {
        let (a, b) = (DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0));
        assert!((slot_radius(a, b, DVec2::new(4.0, 3.0)) - 3.0).abs() < 1e-12, "beside it");
        assert!((slot_radius(a, b, DVec2::new(13.0, 4.0)) - 5.0).abs() < 1e-12, "past an end");
        assert!((slot_radius(a, b, DVec2::new(-3.0, 0.0)) - 3.0).abs() < 1e-12, "on the line, past the start");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod plane_point_tests {
    use super::*;
    use serde_json::json;
    use shapecraft_engine::Session;
    use std::sync::Arc;

    use super::super::in_app::{frame, screen};

    /// A block's top face lies on a sketch plane at its height: its four corners, four edge middles and middle are
    /// found once, kept while nothing changes, and found again when a body moves.
    #[test]
    fn points_on_a_plane_are_found_once_and_kept() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Plane points");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        let ws = Workspace::new(s, crate::settings::Settings::default());
        let top = SketchPlane { origin: DVec3::new(0.0, 0.0, 5.0), x: DVec3::X, y: DVec3::Y };
        let first = ws.body_points_on(&top);
        assert_eq!(first.iter().filter(|p| p.2).count(), 4, "{first:?}");
        assert_eq!(first.iter().filter(|p| p.1 == "Midpoint").count(), 4);
        assert_eq!(first.iter().filter(|p| p.1 == "Center").count(), 1);
        assert!(Arc::ptr_eq(&first, &ws.body_points_on(&top)), "kept while nothing changes");
        let other = SketchPlane { origin: DVec3::new(0.0, 0.0, 7.0), x: DVec3::X, y: DVec3::Y };
        assert!(ws.body_points_on(&other).is_empty(), "nothing lies on a plane above the block");
    }

    /// #157: a plate with a round hole, sketched on its top: the hole's rim offers its center (and no corner at the
    /// rim's seam), as the 3D picks do.
    #[test]
    fn a_round_rim_on_the_plane_offers_its_center() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Rim center");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 40]})).unwrap();
        s.execute("circle", &json!({"center": [25, 15], "radius": 6})).unwrap();
        let sketch = s.active_sketch.unwrap().0;
        let regions = s.execute("inspect", &json!({})).unwrap().value;
        let outer = regions["sketches"][0]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r["holes"].as_u64() == Some(1) || r["area"].as_f64().is_some_and(|a| a > 1500.0))
            .unwrap_or(0);
        s.execute("extrude", &json!({"sketch": sketch, "region": outer, "distance": 5})).unwrap();
        let ws = Workspace::new(s, crate::settings::Settings::default());
        let top = SketchPlane { origin: DVec3::new(0.0, 0.0, 5.0), x: DVec3::X, y: DVec3::Y };
        let points = ws.body_points_on(&top);
        assert!(points.iter().any(|p| p.1 == "Center" && p.0.distance(DVec2::new(25.0, 15.0)) < 1e-3), "the hole's center: {points:?}");
        assert_eq!(points.iter().filter(|p| p.2).count(), 4, "only the plate's corners: {points:?}");
    }

    /// A dragged gizmo center leaves the model: near the world origin it lands on it (to turn or copy around it),
    /// elsewhere off the model it slides on the ground.
    #[test]
    fn a_gizmo_center_reaches_the_origin_and_the_ground() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Relocate");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [20, 20], "opposite": [30, 30]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let frame = |ws: &mut Workspace| {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        frame(&mut ws);
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Top, DVec3::new(15.0, 15.0, 0.0), 120.0);
        frame(&mut ws);
        let near_origin = ws.to_screen(DVec3::ZERO).unwrap() + egui::vec2(4.0, 3.0);
        assert_eq!(ws.relocation_target(near_origin), Some((DVec3::ZERO, true)));
        let ground = DVec3::new(-10.0, 40.0, 0.0);
        let (at, snapped) = ws.relocation_target(ws.to_screen(ground).unwrap()).unwrap();
        assert!(at.distance(ground) < 0.1 && !snapped, "{at}");
    }

    /// #226: dragging Move's center dot over the rim of a donut puts it on the rim's center, all the way round (a rim's
    /// seam is no corner); over a rounded corner's edge, on that round's center.
    #[test]
    fn a_gizmo_center_over_a_round_edge_takes_its_center() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Donut");
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 5})).unwrap();
        let donut = s.doc.bodies[0].id;
        let hole = json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 16, "height": 5, "result": "subtract", "from": [donut.0]});
        s.execute("primitive", &hole).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        let frame = |ws: &mut Workspace, events: Vec<egui::Event>| {
            let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        frame(&mut ws, Vec::new());
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Default, DVec3::ZERO, 120.0);
        let top = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap().max.z;
        for (r, turn) in [(20.0, 0.0), (20.0, 1.0), (20.0, 2.5), (20.0, -0.8), (8.0, 0.3), (8.0, 3.0)] {
            ws.tool = Tool::Idle;
            ws.session.selection = vec![Pick::Body { body: donut }];
            ws.start_tool(crate::workspace::toolbar::ToolKind::Move);
            frame(&mut ws, Vec::new());
            let Tool::Move(t) = &ws.tool else { panic!("no Move") };
            let from = ws.to_screen(t.shown_pivot()).unwrap();
            let rim = DVec3::new(r * f64::cos(turn), r * f64::sin(turn), top);
            let to = ws.to_screen(rim).unwrap();
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&mut ws, vec![egui::Event::PointerMoved(from)]);
            frame(&mut ws, vec![button(from, true)]);
            for k in 1..=6 {
                frame(&mut ws, vec![egui::Event::PointerMoved(from + (to - from) * (k as f32 / 6.0))]);
            }
            frame(&mut ws, vec![button(to, false)]);
            let Tool::Move(t) = &ws.tool else { panic!("no Move") };
            assert!(t.pivot.distance(DVec3::new(0.0, 0.0, top)) < 1e-3 && t.snapped, "r {r}, {turn}: {} {}", t.pivot, t.snapped);
        }

        // A rounded corner: its edge gives the round's center, the corner beside it still itself.
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Slot");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("slot", &json!({"a": [-15, 0], "b": [15, 0], "radius": 10})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        s.active_sketch = None;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        frame(&mut ws, Vec::new());
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Top, DVec3::ZERO, 120.0);
        let (s1, c1) = 0.7_f64.sin_cos();
        let over = ws.to_screen(DVec3::new(15.0 + 10.0 * c1, 10.0 * s1, 5.0)).unwrap();
        let (at, snapped) = ws.relocation_target(over).unwrap();
        assert!(snapped && at.distance(DVec3::new(15.0, 0.0, 5.0)) < 1e-3, "{at}");
        let corner = DVec3::new(15.0, 10.0, 5.0);
        assert!(ws.relocation_target(ws.to_screen(corner).unwrap()).is_some_and(|(at, _)| at.distance(corner) < 1e-3));
    }

    /// A block 20.6 high: the corners of its side face are 20.6 exactly, not the 20.6000004 its display mesh
    /// carries, so a profile snapped to them sits flush with the top (a Union then leaves no seam there).
    #[test]
    fn points_on_a_face_are_the_exact_decimals() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Exact points");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20.6})).unwrap();
        let ws = Workspace::new(s, crate::settings::Settings::default());
        let side = SketchPlane { origin: DVec3::new(20.0, 0.0, 0.0), x: DVec3::Y, y: DVec3::Z };
        let tops: Vec<f64> = ws.body_points_on(&side).iter().filter(|p| p.2).map(|p| p.0.y).filter(|y| *y > 1.0).collect();
        assert_eq!(tops.len(), 2, "{tops:?}");
        assert!(tops.iter().all(|y| *y == 20.6), "{tops:?}");
    }

    /// A 400 x 200 x 20 board with an empty sketch across its middle (the plane y = 0), seen from the front.
    fn across_board() -> (Workspace, egui::Context) {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Crossings");
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20})).unwrap();
        s.execute("sketch", &json!({"origin": [0, 0, 0], "normal": [0, -1, 0]})).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Front, DVec3::new(0.0, 0.0, 10.0), 850.0);
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        (ws, ctx)
    }

    #[test]
    fn crossing_points_show_and_snap() {
        let (mut ws, ctx) = across_board();
        ws.session.execute("line", &json!({"a": [-100, 5], "b": [-50, 5]})).unwrap();
        let plane = ws.sketch_plane().unwrap();
        let points = ws.body_points_on(&plane);
        let crossings: Vec<DVec2> = points.iter().filter(|p| p.1 == "Plane Intersection").map(|p| p.0).collect();
        assert_eq!(crossings.len(), 4, "{points:?}");
        let corner = plane.to_local(DVec3::new(-200.0, 0.0, 20.0));
        let at = *crossings.iter().find(|p| p.distance(corner) < 1e-6).unwrap();
        let near = screen(&ws, at) + egui::vec2(3.0, 0.0);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(near)]);
        let snap = ws.sketch_snap().unwrap();
        assert_eq!((snap.p, snap.point, snap.name), (at, true, Some("Plane Intersection")));
    }

    #[test]
    fn an_empty_sketch_shows_and_snaps_to_crossings() {
        let (mut ws, ctx) = across_board();
        let shown: Vec<DVec3> = ws
            .overlays()
            .iter()
            .filter_map(|o| match *o {
                shapecraft_render::Overlay::Point { p, color, .. } if color == shapecraft_render::Rgba::hex(0xb266ff) => Some(p),
                _ => None,
            })
            .collect();
        for (x, z) in [(-200.0, 0.0), (200.0, 0.0), (-200.0, 20.0), (200.0, 20.0)] {
            assert!(shown.iter().any(|p| p.distance(DVec3::new(x, 0.0, z)) < 1e-6), "({x}, {z}) in {shown:?}");
        }
        let at = ws.sketch_plane().unwrap().to_local(DVec3::new(200.0, 0.0, 0.0));
        let near = screen(&ws, at) + egui::vec2(0.0, 3.0);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(near)]);
        let snap = ws.sketch_snap().unwrap();
        assert!(snap.point && snap.p.distance(at) < 1e-9 && snap.name == Some("Plane Intersection"), "{:?} {:?}", snap.p, snap.name);
    }

    /// The points, crossings among them, are worked out once: a second frame takes them as they were.
    #[test]
    fn crossings_are_kept_from_frame_to_frame() {
        let (mut ws, ctx) = across_board();
        let plane = ws.sketch_plane().unwrap();
        let first = ws.body_points_on(&plane);
        assert!(first.iter().any(|p| p.1 == "Plane Intersection"), "{first:?}");
        frame(&ctx, &mut ws, Vec::new());
        assert!(Arc::ptr_eq(&first, &ws.body_points_on(&plane)));
    }

    /// A post standing through a plate's corner: there the plate's corner wins over where the plane cuts the post's
    /// edge, whichever body comes first.
    #[test]
    fn a_corner_wins_over_a_crossing_of_another_body() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Corner and crossing");
        s.execute("primitive", &json!({"kind": "box", "at": [45, 45, -5], "length": 10, "width": 10, "height": 20})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [20, 20, 0], "length": 40, "width": 40, "height": 5})).unwrap();
        assert_eq!(s.doc.bodies.len(), 2);
        let ws = Workspace::new(s, crate::settings::Settings::default());
        let top = SketchPlane { origin: DVec3::new(0.0, 0.0, 5.0), x: DVec3::X, y: DVec3::Y };
        let points = ws.body_points_on(&top);
        let there: Vec<_> = points.iter().filter(|p| p.0.distance(DVec2::new(40.0, 40.0)) < 1e-3).collect();
        assert_eq!(there.len(), 1, "{points:?}");
        assert_eq!((there[0].1, there[0].2), ("Endpoint", true), "{points:?}");
    }

    /// A cylinder cut through its axis, where its rims' seam lies on the plane: one point there, not two a hair apart.
    #[test]
    fn a_rims_seam_on_the_plane_shows_one_point() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Seam");
        s.execute("primitive", &json!({"kind": "cylinder", "at": [33.3333333, 0, 0], "diameter": 20, "height": 20})).unwrap();
        let ws = Workspace::new(s, crate::settings::Settings::default());
        let across = SketchPlane { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Z };
        let points = ws.body_points_on(&across);
        for at in [DVec2::new(43.3333333, 0.0), DVec2::new(43.3333333, 20.0), DVec2::new(23.3333333, 0.0)] {
            assert_eq!(points.iter().filter(|p| p.0.distance(at) < 1e-3).count(), 1, "{at} in {points:?}");
        }
    }

    /// A slot-shaped plate with a round hole, sketched on its top: a center at each end of the slot and one at the hole.
    #[test]
    fn a_slots_end_centers_show() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Slot centers");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("slot", &json!({"a": [0, 0], "b": [30, 0], "radius": 10})).unwrap();
        s.execute("circle", &json!({"center": [8, 0], "radius": 4})).unwrap();
        let sketch = s.active_sketch.unwrap().0;
        let regions = s.execute("inspect", &json!({})).unwrap().value;
        let outer = regions["sketches"][0]["regions"].as_array().unwrap().iter().position(|r| r["holes"].as_u64() == Some(1)).unwrap();
        s.execute("extrude", &json!({"sketch": sketch, "region": outer, "distance": 5})).unwrap();
        let ws = Workspace::new(s, crate::settings::Settings::default());
        let top = SketchPlane { origin: DVec3::new(0.0, 0.0, 5.0), x: DVec3::X, y: DVec3::Y };
        let points = ws.body_points_on(&top);
        for at in [DVec2::new(0.0, 0.0), DVec2::new(30.0, 0.0), DVec2::new(8.0, 0.0)] {
            let centers = points.iter().filter(|p| p.1 == "Center" && p.0.distance(at) < 1e-3).count();
            assert_eq!(centers, 1, "{at} in {points:?}");
        }
    }

    #[test]
    fn crossings_do_not_snap_with_3d_points_off() {
        let (mut ws, ctx) = across_board();
        ws.snap_opts.points_3d = false;
        let at = ws.sketch_plane().unwrap().to_local(DVec3::new(200.0, 0.0, 20.0));
        let near = screen(&ws, at) + egui::vec2(3.0, 0.0);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(near)]);
        assert_ne!(ws.sketch_snap().unwrap().name, Some("Plane Intersection"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod other_sketch_tests {
    use super::super::in_app::{frame, tap};
    use super::*;
    use serde_json::json;
    use shapecraft_engine::Session;

    /// #201's drawing: a line and an arc on XY, a plane 20 above it and a sketch on that, seen at a slant.
    fn above_a_sketch() -> (Workspace, egui::Context, [shapecraft_doc::ItemId; 2]) {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Two sketches");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("line", &json!({"a": [-20, -8], "b": [20, -8]})).unwrap();
        s.execute("arc", &json!({"a": [20, 0], "mid": [0, 20], "b": [-20, 0]})).unwrap();
        let low = s.active_sketch.unwrap();
        s.execute("exit_sketching", &json!({})).unwrap();
        s.execute("offset_plane", &json!({"from": "xy", "distance": 20})).unwrap();
        s.execute("sketch", &json!({"construction": s.doc.planes[0].id.0})).unwrap();
        let high = s.active_sketch.unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.anim = None;
        ws.camera.target = DVec3::new(0.0, 0.0, 10.0);
        (ws.camera.pitch, ws.camera.yaw, ws.camera.distance, ws.camera.ortho) = (0.6, 0.7, 160.0, 0.0);
        frame(&ctx, &mut ws, Vec::new());
        (ws, ctx, [low, high])
    }

    fn press(ctx: &egui::Context, ws: &mut Workspace, key: egui::Key) {
        let event = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(ctx, ws, vec![event(true)]);
        frame(ctx, ws, vec![event(false)]);
        frame(ctx, ws, Vec::new());
    }

    /// The pointer comes to `to` (right after a tool starts, one that hasn't moved doesn't count).
    fn aim(ctx: &egui::Context, ws: &mut Workspace, to: Pos2) {
        for p in [to + vec2(30.0, 30.0), to] {
            frame(ctx, ws, vec![egui::Event::PointerMoved(p)]);
        }
    }

    fn at(ws: &Workspace, x: f64, y: f64, z: f64) -> Pos2 {
        ws.to_screen(DVec3::new(x, y, z)).unwrap()
    }

    #[test]
    fn project_takes_another_sketchs_curves_by_click() {
        let (mut ws, ctx, [low, high]) = above_a_sketch();
        press(&ctx, &mut ws, egui::Key::P);
        assert!(matches!(ws.tool, Tool::Project));
        assert!(ws.tool.hint().is_some_and(|(_, text)| text.contains("another sketch's curves")));
        for (n, spot) in [DVec3::new(5.0, -8.0, 0.0), DVec3::new(0.0, 20.0, 0.0)].into_iter().enumerate() {
            let spot = ws.to_screen(spot).unwrap();
            aim(&ctx, &mut ws, spot);
            assert_eq!(ws.hover, Some(Pick::SketchEntity { sketch: low, entity: n as u32 }), "it lights up");
            tap(&ctx, &mut ws, spot);
            assert_eq!(ws.session.active_sketch().unwrap().entities.len(), n + 1);
        }
        let made = &ws.session.doc.sketch(high).unwrap().entities;
        assert!(matches!(made[..], [SketchEntity::Line { .. }, SketchEntity::Arc { .. }]), "{made:?}");
        // Its own curve doesn't light up and a click on it does nothing.
        let own = at(&ws, 5.0, -8.0, 20.0);
        aim(&ctx, &mut ws, own);
        assert_eq!(ws.hover, None);
        tap(&ctx, &mut ws, own);
        assert!(ws.session.active_sketch().unwrap().entities.len() == 2 && matches!(ws.tool, Tool::Project));
        // Hidden, the other sketch gives nothing.
        ws.session.execute("undo", &json!({})).unwrap();
        ws.session.execute("show_hide", &json!({"items": [low.0]})).unwrap();
        let arc = at(&ws, 0.0, 20.0, 0.0);
        tap(&ctx, &mut ws, arc);
        assert_eq!(ws.session.active_sketch().unwrap().entities.len(), 1);
    }

    /// The Line tool lands on the other sketch's ends and middles, straight above them, with Snap ▸ Points on.
    #[test]
    fn lines_snap_to_another_sketchs_points() {
        let (mut ws, ctx, _) = above_a_sketch();
        let world = |ws: &Workspace, p: DVec2| ws.sketch_plane().unwrap().to_world(p);
        let near = at(&ws, 20.0, 0.0, 20.0) + vec2(4.0, 3.0);
        aim(&ctx, &mut ws, near);
        assert!(!ws.sketch_snap().unwrap().point, "with no tool there's nothing of this sketch there");
        press(&ctx, &mut ws, egui::Key::L);
        for (spot, name) in [((20.0, 0.0), "Endpoint"), ((0.0, 20.0), "Midpoint"), ((0.0, -8.0), "Midpoint")] {
            let near = at(&ws, spot.0, spot.1, 20.0) + vec2(4.0, 3.0);
            aim(&ctx, &mut ws, near);
            let snap = ws.sketch_snap().unwrap();
            assert!(snap.point && snap.name == Some(name), "{spot:?}: {:?}", snap.name);
            assert!(world(&ws, snap.p).distance(DVec3::new(spot.0, spot.1, 20.0)) < 1e-9);
        }
        ws.snap_opts.guide_points = false;
        assert!(!ws.sketch_snap().unwrap().point, "the switch turns it off");
        ws.snap_opts.guide_points = true;
        for (x, y) in [(20.0, 0.0), (0.0, -8.0)] {
            let near = at(&ws, x, y, 20.0) + vec2(3.0, 3.0);
            tap(&ctx, &mut ws, near);
        }
        let sk = ws.session.active_sketch().unwrap();
        let [SketchEntity::Line { a, b }] = sk.entities[..] else { unreachable!("{:?}", sk.entities) };
        assert!(sk.plane.to_world(a).distance(DVec3::new(20.0, 0.0, 20.0)) < 1e-9);
        assert!(sk.plane.to_world(b).distance(DVec3::new(0.0, -8.0, 20.0)) < 1e-9);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod off_plane_tests {
    use super::super::in_app::{frame, tap};
    use super::*;
    use serde_json::json;
    use shapecraft_doc::{Constraint, Element};
    use shapecraft_engine::Session;
    use shapecraft_render::{Camera, StandardView};

    /// A 40 × 40 × 10 block with a round hole on the ground, and an empty sketch 30 above the ground with Line running.
    fn above_a_block(slanted: bool) -> (Workspace, egui::Context) {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Off the plane");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 40]})).unwrap();
        s.execute("circle", &json!({"center": [27, 13], "radius": 5})).unwrap();
        let sk = s.active_sketch.unwrap();
        let outer = s.doc.sketch(sk).unwrap().regions().iter().position(|r| r.contains(DVec2::new(2.0, 2.0))).unwrap();
        s.execute("extrude", &json!({"sketch": sk.0, "region": outer, "distance": 10})).unwrap();
        s.execute("show_hide", &json!({"items": [sk.0], "visible": false})).unwrap();
        s.execute("sketch", &json!({"origin": [0, 0, 30], "normal": [0, 0, 1]})).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.anim = None;
        ws.snap_opts.grid = false;
        ws.camera = Camera::standard(StandardView::Top, DVec3::new(20.0, 20.0, 0.0), 170.0);
        if slanted {
            (ws.camera.pitch, ws.camera.yaw, ws.camera.ortho) = (0.6, 0.7, 0.0);
        }
        ws.start_tool(crate::workspace::ToolKind::Line);
        frame(&ctx, &mut ws, Vec::new());
        (ws, ctx)
    }

    fn aim(ctx: &egui::Context, ws: &mut Workspace, to: Pos2) -> Snap {
        for p in [to + vec2(30.0, 30.0), to] {
            frame(ctx, ws, vec![egui::Event::PointerMoved(p)]);
        }
        ws.sketch_snap().unwrap()
    }

    fn screen(ws: &Workspace, p: DVec3) -> Pos2 {
        ws.to_screen(p).unwrap()
    }

    /// Where the snap is, in the world's x and y.
    fn xy(ws: &Workspace, s: &Snap) -> DVec2 {
        ws.sketch_plane().unwrap().to_world(s.p).truncate()
    }

    /// Seen square, a body's corners, edge middles, hole centers and edges below the plane are snapped to and linked.
    #[test]
    fn a_line_joins_corners_of_a_body_off_the_plane() {
        let (mut ws, ctx) = above_a_block(false);
        for (at, name) in [
            (DVec3::new(40.0, 40.0, 10.0), "Endpoint"),
            (DVec3::new(40.0, 20.0, 10.0), "Midpoint"),
            (DVec3::new(27.0, 13.0, 10.0), "Center"),
        ] {
            let near = screen(&ws, at) + vec2(3.0, 2.0);
            let s = aim(&ctx, &mut ws, near);
            assert_eq!((s.point, s.name), (true, Some(name)), "{at}");
            assert!(xy(&ws, &s).distance(at.truncate()) < 1e-6 && s.from.is_some_and(|f| (f.z - 10.0).abs() < 1e-6), "{at}: {}", s.p);
        }
        let near = screen(&ws, DVec3::new(9.0, 40.0, 10.0)) + vec2(0.0, -4.0);
        let s = aim(&ctx, &mut ws, near);
        assert!(s.body_edge.is_some() && (xy(&ws, &s).y - 40.0).abs() < 1e-6, "along the edge: {}", s.p);
        ws.snap_opts.distant_edges = false;
        assert!(!ws.sketch_snap().unwrap().point, "Distant Edges off");
        ws.snap_opts.distant_edges = true;
        for at in [DVec3::new(0.0, 0.0, 10.0), DVec3::new(40.0, 40.0, 10.0)] {
            let near = screen(&ws, at) + vec2(2.0, -2.0);
            tap(&ctx, &mut ws, near);
        }
        let sk = ws.session.active_sketch().unwrap();
        let [SketchEntity::Line { a, b }] = sk.entities[..] else { unreachable!("{:?}", sk.entities) };
        assert!(sk.plane.to_world(a).distance(DVec3::new(0.0, 0.0, 30.0)) < 1e-6);
        assert!(sk.plane.to_world(b).distance(DVec3::new(40.0, 40.0, 30.0)) < 1e-6);
        let corners =
            sk.constraints.iter().filter(|c| matches!(c, Constraint::Coincident { b: Element::BodyCorner { far: true, .. }, .. }));
        assert_eq!(corners.count(), 2, "{:?}", sk.constraints);
    }

    /// At a slant, the corner under the pointer counts where it's seen and where it is straight onto the plane; one
    /// that the body hides doesn't.
    #[test]
    fn a_corner_seen_at_a_slant_snaps() {
        let (mut ws, ctx) = above_a_block(true);
        let eye = ws.camera.eye();
        let corners = [(0.0, 0.0), (40.0, 0.0), (0.0, 40.0), (40.0, 40.0)].map(|(x, y)| DVec3::new(x, y, 0.0));
        let nearest = corners.into_iter().min_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye))).unwrap() + DVec3::Z * 10.0;
        for spot in [nearest, nearest + DVec3::Z * 20.0] {
            let near = screen(&ws, spot) + vec2(3.0, 0.0);
            let s = aim(&ctx, &mut ws, near);
            assert!(s.point && xy(&ws, &s).distance(nearest.truncate()) < 1e-6, "{spot}: {:?} {}", s.name, s.p);
        }
        let hidden = corners.into_iter().max_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye))).unwrap();
        let near = screen(&ws, hidden);
        let s = aim(&ctx, &mut ws, near);
        assert!(!s.point, "{:?} {}", s.name, s.p);
    }

    /// Where a body has very many points close together, only one right under the pointer takes it.
    #[test]
    fn crowded_points_do_not_take_over() {
        let (mut ws, ctx) = above_a_block(false);
        let near = screen(&ws, DVec3::new(40.0, 40.0, 10.0)) + vec2(4.5, 0.0);
        assert!(aim(&ctx, &mut ws, near).from.is_some());
        ws.camera.distance *= 200.0;
        let near = screen(&ws, DVec3::new(40.0, 20.0, 10.0)) + vec2(4.5, 0.0);
        let s = aim(&ctx, &mut ws, near);
        assert!(s.name.is_none() || s.name == Some("Origin"), "{:?}", s.name);
    }

    /// Drawing tools snap along another sketch's curves too, straight onto the plane.
    #[test]
    fn another_sketchs_curve_is_snapped_along() {
        let (mut ws, ctx) = above_a_block(false);
        ws.session.execute("exit_sketching", &json!({})).unwrap();
        ws.session.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1]})).unwrap();
        ws.session.execute("circle", &json!({"center": [80, 20], "radius": 15})).unwrap();
        ws.session.execute("exit_sketching", &json!({})).unwrap();
        ws.session.execute("sketch", &json!({"origin": [0, 0, 30], "normal": [0, 0, 1]})).unwrap();
        ws.start_tool(crate::workspace::ToolKind::Line);
        let circle = ws.session.doc.sketches.iter().find(|s| matches!(s.entities[..], [SketchEntity::Circle { .. }])).unwrap();
        let SketchEntity::Circle { center, .. } = circle.entities[0] else { unreachable!() };
        let center = circle.plane.to_world(center);
        ws.camera.target = center;
        let near = screen(&ws, center + DVec3::new(13.0, 0.0, 0.0).normalize() * 15.0 + DVec3::Z * 10.0) + vec2(3.0, 30.0);
        let s = aim(&ctx, &mut ws, near);
        assert!(s.point && s.body_edge.is_some(), "{:?}", s.name);
        assert!((xy(&ws, &s).distance(center.truncate()) - 15.0).abs() < 1e-6);
    }

    /// A line of the sketch and an edge of a body off its plane: picked together, their distance takes a value.
    #[test]
    fn a_distance_to_a_body_edge_off_the_plane_can_be_typed() {
        let (mut ws, ctx) = above_a_block(false);
        ws.tool = Tool::Idle;
        ws.session.execute("line", &json!({"a": [-20, 5], "b": [-20, 35], "sketch": ws.session.active_sketch.unwrap().0})).unwrap();
        ws.session.selection.clear();
        let line = ws.session.active_sketch().unwrap();
        let SketchEntity::Line { a, b } = line.entities[0] else { unreachable!() };
        let (a, b) = (line.plane.to_world(a), line.plane.to_world(b));
        let on_line = screen(&ws, a.lerp(b, 0.3));
        // (Whichever way the sketch's axes run, the edge beside the line.)
        let edges = [DVec3::new(0.0, 11.0, 10.0), DVec3::new(11.0, 0.0, 10.0), DVec3::new(40.0, 11.0, 10.0), DVec3::new(11.0, 40.0, 10.0)];
        let upright = (b - a).x.abs() < 1e-6;
        let edge = edges[usize::from(!upright)];
        let on_edge = screen(&ws, edge);
        ws.session.selection = [on_line, on_edge].map(|p| ws.pick_at(p).unwrap().0).to_vec();
        frame(&ctx, &mut ws, Vec::new());
        let gap = ws.picked_gap().unwrap_or_else(|| unreachable!("{:?}", ws.session.selection));
        assert!(matches!(gap.2, Element::BodyEdge { far: true, .. }));
        ws.session.execute("constrain", &json!({"kind": "point_distance", "value": 7})).unwrap();
        let sk = ws.session.active_sketch().unwrap();
        let SketchEntity::Line { a, .. } = sk.entities[0] else { unreachable!() };
        let a = sk.plane.to_world(a);
        let off = if upright { (a.x - edge.x).abs() } else { (a.y - edge.y).abs() };
        assert!((off - 7.0).abs() < 1e-6, "{a}");
        assert!(matches!(sk.constraints[..], [.., Constraint::PointDistance { value: 7.0, .. }]), "{:?}", sk.constraints);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod picked_plane_tests {
    use super::super::in_app::{frame, tap};
    use super::*;
    use crate::workspace::ToolKind;
    use serde_json::json;
    use shapecraft_engine::Session;

    fn press(ctx: &egui::Context, ws: &mut Workspace, key: egui::Key) {
        let event = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(ctx, ws, vec![event(true)]);
        frame(ctx, ws, vec![event(false)]);
    }

    /// A round disc, and the pointer's click on it at `at`.
    fn clicked(at: glam::DVec3) -> (Workspace, egui::Context) {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Picked plane");
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 10})).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.anim = None;
        let at = ws.to_screen(at).unwrap();
        tap(&ctx, &mut ws, at);
        assert!(matches!(ws.session.selection[..], [Pick::Face { .. }]), "{:?}", ws.session.selection);
        (ws, ctx)
    }

    /// A drawing tool's key with a flat face picked: a sketch opens on that face, the view turns to it, the tool runs
    /// and the face's rim and points are there to snap to.
    #[test]
    fn a_drawing_tool_starts_on_the_picked_face() {
        let (mut ws, ctx) = clicked(glam::DVec3::new(3.0, -3.0, 10.0));
        press(&ctx, &mut ws, egui::Key::C);
        let plane = ws.session.active_sketch().unwrap().plane;
        assert!((plane.origin.z - 10.0).abs() < 1e-6 && plane.normal().z.abs() > 0.999, "{plane:?}");
        assert!(matches!(ws.tool, Tool::Circle { .. }) && ws.animating());
        assert!(ws.body_points_on(&plane).iter().any(|p| p.1 == "Center") && ws.session.selection.is_empty());
    }

    #[test]
    fn drawing_snaps_to_a_sketch_line_crossing_the_body_rim() {
        let (mut ws, ctx) = clicked(glam::DVec3::new(3.0, -3.0, 10.0));
        ws.settings.animate_camera = false;
        press(&ctx, &mut ws, egui::Key::L);
        ws.run("line", json!({"a": [-25, 12], "b": [25, 12]})).unwrap();
        let plane = ws.session.active_sketch().unwrap().plane;
        let hit = DVec2::new(16.0, 12.0);
        ws.cursor = Some(ws.to_screen(plane.to_world(hit)).unwrap() + egui::vec2(2.0, 1.0));
        let snap = ws.sketch_snap().unwrap();
        assert_eq!(snap.name, Some("Intersection"));
        assert!(snap.p.distance(hit) < 1e-8);
        ws.snap_opts.points_3d = false;
        assert_ne!(ws.sketch_snap().unwrap().name, Some("Intersection"));
    }

    /// With a curved face picked the tool waits for a plane, as with nothing picked.
    #[test]
    fn a_curved_face_leaves_the_plane_to_the_next_click() {
        let mut s = clicked(glam::DVec3::new(3.0, -3.0, 10.0));
        let (ws, ctx) = (&mut s.0, &s.1);
        let Pick::Face { body, face } = ws.session.selection[0] else { unreachable!() };
        let wall =
            (0..8).find(|f| *f != face && ws.session.doc.body(body).unwrap().mesh.triangle_faces.contains(f) && !ws.flat_face(body, *f));
        ws.session.selection = vec![Pick::Face { body, face: wall.unwrap() }];
        press(ctx, ws, egui::Key::R);
        assert!(ws.session.active_sketch.is_none() && matches!(ws.tool, Tool::PickPlane { .. }));
        assert_eq!(ws.pending_tool, Some(ToolKind::Rectangle));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod turn_to_plane_tests {
    use super::super::in_app::{frame, tap};
    use super::*;
    use crate::workspace::ToolKind;
    use shapecraft_engine::Session;
    use shapecraft_render::StandardView;

    fn waiting(turns: bool) -> (Workspace, egui::Context) {
        let s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Turn");
        let mut ws = Workspace::new(s, crate::settings::Settings { sketch_turns_view: turns, animate_camera: false, ..Default::default() });
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.standard_view(StandardView::Default);
        ws.start_tool(ToolKind::Circle);
        frame(&ctx, &mut ws, Vec::new());
        assert!(matches!(ws.tool, Tool::PickPlane { .. }));
        (ws, ctx)
    }

    /// The plane picked for a waiting tool: the view stays and the click is the first point; with the preference on it
    /// turns to the plane, and the click only picks it.
    #[test]
    fn picking_the_plane_turns_the_view_when_preferences_say_so() {
        for turns in [false, true] {
            let (mut ws, ctx) = waiting(turns);
            let was = ws.camera.back();
            let at = ws.view_rect.center() + vec2(-200.0, 180.0);
            tap(&ctx, &mut ws, at);
            let normal = ws.session.active_sketch().unwrap().plane.normal();
            let Tool::Circle { center, .. } = ws.tool else { panic!("{:?}", ws.tool) };
            assert_eq!(center.is_some(), !turns);
            assert_eq!(ws.camera.back().dot(normal).abs() > 0.999_999, turns);
            assert_eq!(ws.camera.back().distance(was) < 1e-9, !turns);
        }
    }

    /// The view cube's side clicked while the plane is asked for picks that plane, with the same preference.
    #[test]
    fn a_side_of_the_view_cube_picks_the_plane() {
        for turns in [false, true] {
            let (mut ws, _) = waiting(turns);
            ws.standard_view(StandardView::Front);
            ws.sketch_on_turned_view();
            let plane = ws.session.active_sketch().map(|s| s.plane.normal().y.abs() > 0.999);
            assert_eq!(plane, turns.then_some(true));
            assert_eq!(matches!(ws.tool, Tool::Circle { .. }), turns, "{:?}", ws.tool);
        }
    }
}

/// The shortest decimal that rounds to `v` in single precision, as a double: 10.3_f32 gives 10.3, not 10.3000004.
fn exact(v: f32) -> f64 {
    v.to_string().parse().unwrap_or(v as f64)
}

#[cfg(test)]
mod by_spot_tests {
    /// Many points a hair apart, as on a detailed model: no one order fits "within half a pixel" for all of them at once.
    #[test]
    fn a_crowd_of_near_points_can_be_ordered() {
        let mut found: Vec<(f64, u32)> = (0..500u32).map(|i| (f64::from(i * 7919 % 500) * 0.02, i * 31 % 97)).collect();
        super::by_spot(&mut found, |d| f64::from(*d));
        assert!(found.windows(2).all(|w| w[0].0 <= w[1].0 + 0.5));
        let first = found.iter().filter(|f| f.0 <= 0.5).count();
        assert!(found[..first].windows(2).all(|w| w[0].1 <= w[1].1));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod curve_guide_tests {
    use super::super::in_app::frame;
    use super::*;
    use serde_json::json;
    use shapecraft_engine::Session;
    use shapecraft_render::{Camera, StandardView};

    fn top_sketch(commands: &[(&str, serde_json::Value)]) -> (Workspace, egui::Context) {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Curve guides");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        for (cmd, params) in commands {
            s.execute(cmd, params).unwrap();
        }
        let mut ws = Workspace::new(s, crate::settings::Settings { animate_camera: false, ..Default::default() });
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.snap_opts.grid = false;
        ws.camera = Camera::standard(StandardView::Top, DVec3::ZERO, 120.0);
        ws.start_tool(crate::workspace::ToolKind::Line);
        frame(&ctx, &mut ws, Vec::new());
        (ws, ctx)
    }

    fn aim_xy(ctx: &egui::Context, ws: &mut Workspace, xy: DVec2) -> Snap {
        let pl = ws.sketch_plane().unwrap();
        let to = ws.to_screen(pl.to_world(xy)).unwrap();
        for p in [to + vec2(30.0, 30.0), to] {
            frame(ctx, ws, vec![egui::Event::PointerMoved(p)]);
        }
        ws.sketch_snap().unwrap()
    }

    /// #239: moving along a horizontal or vertical guide line onto a circle keeps the guide line and snaps to the
    /// exact crossing (both from the circle's own center and from another key point).
    #[test]
    fn guide_lines_stay_on_a_circle_rim() {
        let (mut ws, ctx) =
            top_sketch(&[("circle", json!({"center": [5, 3], "radius": 20})), ("line", json!({"a": [-30, 13], "b": [-30, -5]}))]);
        // Horizontal from the circle's own center onto the right rim (slightly off y).
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(25.0, 3.2));
        assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(25.0, 3.0)) < 1e-6, "right rim: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1, "horizontal guide from center stays visible");
        assert!(snap.guides[0].0.distance(DVec2::new(5.0, 3.0)) < 1e-6);

        // Just approaching the rim along the exact horizontal guide (within curve-snap reach, 7-8 px band).
        let wpp = ws.camera.world_per_pixel(ws.size().y);
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(25.0 - 7.4 * wpp, 3.0));
        assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(25.0, 3.0)) < 1e-6, "approach: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1, "no flicker approaching rim along guide");

        // Vertical from the circle's own center onto the top rim.
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(5.2, 23.0));
        assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(5.0, 23.0)) < 1e-6, "top rim: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1, "vertical guide from center stays visible");

        // Horizontal from an off-center line endpoint (-30, 13) crossing the circle at y = 13 (dy = 10, dx = sqrt(300)).
        let expected_x = 5.0 + (300.0_f64).sqrt();
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(expected_x, 13.2));
        assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(expected_x, 13.0)) < 1e-6, "off-center: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1, "off-center horizontal guide stays visible");
        assert!(snap.guides[0].0.distance(DVec2::new(-30.0, 13.0)) < 1e-6);

        // With Sketch Guide Lines off, the circle snaps to the nearest point without guides.
        ws.snap_opts.guide_lines = false;
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(25.0, 3.2));
        assert!(snap.curve.is_some() && snap.guides.is_empty());
        assert!((snap.p.y - 3.0).abs() > 0.05, "plain nearest point: {:?}", snap.p);
    }

    /// Guide lines snap to crossings on arcs (only on the arc span) and ellipses.
    #[test]
    fn guide_lines_stay_on_arcs_and_ellipses() {
        let (mut ws, ctx) = top_sketch(&[
            ("arc", json!({"a": [20, 0], "mid": [0, 20], "b": [-20, 0]})),
            ("line", json!({"a": [-30, 10], "b": [-30, -10]})),
        ]);
        let expected_x = (300.0_f64).sqrt();
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(expected_x, 10.2));
        assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(expected_x, 10.0)) < 1e-6, "arc: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1);

        let (mut ws, ctx) = top_sketch(&[
            ("ellipse", json!({"center": [0, 0], "rx": 24, "ry": 12, "angle": 0})),
            ("line", json!({"a": [-35, 6], "b": [-35, 0]})),
        ]);
        // Horizontal from center to major-axis tip (24, 0).
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(24.0, 0.2));
        assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(24.0, 0.0)) < 1e-6, "ellipse tip: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1);
        // Horizontal at y = 6: x = 24 * sqrt(1 - (6/12)^2) = 12 * sqrt(3).
        let ex = 12.0 * (3.0_f64).sqrt();
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(ex, 6.2));
        assert!(snap.curve.is_some() && snap.p.distance(DVec2::new(ex, 6.0)) < 1e-6, "ellipse y=6: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1);
    }

    /// Guide lines also stay visible on a body's round rim on the sketch plane and on another sketch's circle.
    #[test]
    fn guide_lines_stay_on_body_and_other_sketch_circles() {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Body rim guide");
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 10})).unwrap();
        s.execute("sketch", &json!({"origin": [0, 0, 10], "normal": [0, 0, 1]})).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings { animate_camera: false, ..Default::default() });
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.snap_opts.grid = false;
        ws.camera = Camera::standard(StandardView::Top, DVec3::new(0.0, 0.0, 10.0), 120.0);
        ws.start_tool(crate::workspace::ToolKind::Line);
        frame(&ctx, &mut ws, Vec::new());
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(20.0, 0.2));
        assert!(snap.body_edge.is_some() && snap.p.distance(DVec2::new(20.0, 0.0)) < 1e-4, "body rim: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1, "guide stays on cylinder rim");

        // Another sketch's circle on the same plane.
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Other sketch guide");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [0, 0], "radius": 20})).unwrap();
        s.execute("exit_sketching", &json!({})).unwrap();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings { animate_camera: false, ..Default::default() });
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.snap_opts.grid = false;
        ws.camera = Camera::standard(StandardView::Top, DVec3::ZERO, 120.0);
        ws.start_tool(crate::workspace::ToolKind::Line);
        frame(&ctx, &mut ws, Vec::new());
        let snap = aim_xy(&ctx, &mut ws, DVec2::new(20.0, 0.2));
        assert!(snap.body_edge.is_some() && snap.p.distance(DVec2::new(20.0, 0.0)) < 1e-6, "other sketch: {:?}", snap.p);
        assert_eq!(snap.guides.len(), 1, "guide stays on other sketch circle");
    }
}
