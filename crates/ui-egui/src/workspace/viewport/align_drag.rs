//! Align by dragging: the snap points of a face or a straight edge, where a dragged one would land, and the drop.

#![cfg_attr(not(test), expect(dead_code, reason = "the viewport draws and hit-tests the dots once the drag is in"))]

use std::sync::Arc;

use egui::Pos2;
use glam::DVec3;
use serde_json::json;
use shapecraft_doc::{ItemId, Pick};
use shapecraft_kernel::{EdgeCurve, Kernel, KernelError, Shape};

use super::snap::SNAP_PX;
use crate::workspace::Workspace;
use crate::workspace::tools::{AlignDrag, AlignDrop, AlignLive, Tool, align_from};

/// Points closer than this are one dot.
const SAME_POINT: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DotKind {
    Corner,
    Mid,
    Center,
}

/// A point of a face or edge that a drag can start from or land on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AlignDot {
    pub at: DVec3,
    pub kind: DotKind,
}

/// The snap points of a flat face, with the face's center and outward normal.
pub(crate) struct FaceDots {
    pub dots: Vec<AlignDot>,
    /// The whole boundary is one circle: the only dot is its center, and drops snap there.
    pub round: bool,
    pub origin: DVec3,
    pub normal: DVec3,
}

/// Adds a dot unless one is already there: the first dot at a point keeps its kind.
fn push(dots: &mut Vec<AlignDot>, at: DVec3, kind: DotKind) {
    if !dots.iter().any(|d| d.at.distance(at) < SAME_POINT) {
        dots.push(AlignDot { at, kind });
    }
}

/// The center of the circle through three points, if they aren't in a line.
fn circle_center(a: DVec3, b: DVec3, c: DVec3) -> Option<DVec3> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let d = 2.0 * n.length_squared();
    (d > 1e-18).then(|| a + (ac.length_squared() * n.cross(ab) + ab.length_squared() * ac.cross(n)) / d)
}

/// The snap points of a flat face: the ends and middles of its straight edges, the centers of its round ones
/// and its own center. `None` when the face isn't flat.
pub(crate) fn face_dots(k: &dyn Kernel, shape: &Shape, face: u32) -> Result<Option<FaceDots>, KernelError> {
    let Some(plane) = k.face_plane(shape, face)? else { return Ok(None) };
    let mut curves = Vec::new();
    for edge in k.face_edges(shape, face)? {
        curves.push(k.edge_curve(shape, edge)?.recognized());
    }
    let (origin, normal) = (plane.origin, plane.normal);
    if let [EdgeCurve::Circle { center, .. }] = curves[..] {
        let dots = vec![AlignDot { at: center, kind: DotKind::Center }];
        return Ok(Some(FaceDots { dots, round: true, origin, normal }));
    }
    let mut dots = Vec::new();
    for curve in &curves {
        match curve {
            EdgeCurve::Line { a, b } => {
                push(&mut dots, *a, DotKind::Corner);
                push(&mut dots, (*a + *b) / 2.0, DotKind::Mid);
                push(&mut dots, *b, DotKind::Corner);
            }
            EdgeCurve::Circle { center, .. } => push(&mut dots, *center, DotKind::Center),
            EdgeCurve::Arc { a, mid, b } => {
                if let Some(center) = circle_center(*a, *mid, *b) {
                    push(&mut dots, center, DotKind::Center);
                }
            }
            EdgeCurve::Other { points } => {
                for end in points.first().into_iter().chain(points.last()) {
                    push(&mut dots, *end, DotKind::Corner);
                }
            }
        }
    }
    push(&mut dots, origin, DotKind::Center);
    Ok(Some(FaceDots { dots, round: false, origin, normal }))
}

/// The snap points of a straight edge: an end, the middle, the other end. `None` when the edge isn't straight.
pub(crate) fn edge_dots(k: &dyn Kernel, shape: &Shape, edge: u32) -> Result<Option<[AlignDot; 3]>, KernelError> {
    let EdgeCurve::Line { a, b } = k.edge_curve(shape, edge)?.recognized() else { return Ok(None) };
    Ok(Some([
        AlignDot { at: a, kind: DotKind::Corner },
        AlignDot { at: (a + b) / 2.0, kind: DotKind::Mid },
        AlignDot { at: b, kind: DotKind::Corner },
    ]))
}

/// Where a drag lands on a face or edge with these snap points: a round face's center wherever the cursor is on it,
/// else the nearest snap point within reach of the cursor on screen (`true`), else `hit` (`false`).
pub(crate) fn snap_drop(
    dots: &[AlignDot],
    round: bool,
    hit: DVec3,
    cursor: Pos2,
    to_screen: impl Fn(DVec3) -> Option<Pos2>,
) -> (DVec3, bool) {
    if round && let Some(center) = dots.first() {
        return (center.at, true);
    }
    let away = |dot: &AlignDot| to_screen(dot.at).map(|p| (p.distance(cursor), dot.at));
    let nearest = dots.iter().filter_map(away).filter(|(px, _)| f64::from(*px) <= SNAP_PX).min_by(|p, q| p.0.total_cmp(&q.0));
    nearest.map_or((hit, false), |(_, at)| (at, true))
}

/// The point of the segment from `a` to `b` nearest the ray from `o` along `d`.
fn nearest_on_segment(a: DVec3, b: DVec3, o: DVec3, d: DVec3) -> DVec3 {
    let (u, w) = (b - a, a - o);
    let (uu, ud, dd) = (u.length_squared(), u.dot(d), d.length_squared());
    let across = uu * dd - ud * ud;
    // Seen end on, every point of it is as near: its start.
    let t = if across > 1e-12 * uu * dd { (ud * d.dot(w) - dd * u.dot(w)) / across } else { 0.0 };
    a + u * t.clamp(0.0, 1.0)
}

/// What [`Workspace::align_face_dots`] keeps its answer for: the body, the face, and the body's mesh.
pub(in crate::workspace) type DotsKey = (ItemId, u32, usize);

impl Workspace {
    /// The snap points of a flat face of a body (`None` for any other face).
    ///
    /// Asked every frame while a point is dragged over the face, so the answer is kept while the face and the body's
    /// mesh stay the same.
    pub(in crate::workspace) fn align_face_dots(&self, body: ItemId, face: u32) -> Option<Arc<FaceDots>> {
        let b = self.session.doc.body(body)?;
        let key = (body, face, Arc::as_ptr(&b.mesh) as usize);
        if let Some((was, dots)) = self.align_dots.borrow().as_ref()
            && *was == key
        {
            return dots.clone();
        }
        // A face the kernel can't read is no target, like a curved one.
        let dots = face_dots(self.session.kernel.as_ref(), &b.shape, face).ok().flatten().map(Arc::new);
        *self.align_dots.borrow_mut() = Some((key, dots.clone()));
        dots
    }

    /// Where the dragged point would land with the cursor here. The bodies being aligned are looked through. A face's
    /// point lands on a flat face of another body, an edge's on a straight edge of one; anything else is no target.
    pub(in crate::workspace) fn align_drop_under(&self, drag: &AlignDrag, cursor: Pos2) -> Option<AlignDrop> {
        let Tool::Align { items, .. } = &self.tool else { return None };
        let (o, d) = self.camera.ray(self.local(cursor), self.size());
        let hits: Vec<(Pick, f64)> =
            self.hits_through(cursor).into_iter().filter(|(p, _)| p.body().is_none_or(|b| !items.contains(&b))).collect();
        let to_screen = |p| self.to_screen(p);
        if drag.edge {
            // Behind something else an edge isn't under the cursor. The faces it bounds are about as far away as it is.
            let slack = self.camera.world_per_pixel(self.size().y) * 12.0;
            let hidden = |depth: f64| hits.iter().any(|(p, at)| !matches!(p, Pick::Edge { .. }) && *at < depth - slack);
            // Of the straight edges in reach, the one that passes nearest the cursor on screen.
            let straight = hits.iter().filter_map(|&(p, depth)| {
                let Pick::Edge { body, edge } = p else { return None };
                if hidden(depth) {
                    return None;
                }
                let shape = &self.session.doc.body(body)?.shape;
                // An edge the kernel can't read is no target, like a curved one.
                let dots = edge_dots(self.session.kernel.as_ref(), shape, edge).ok().flatten()?;
                let hit = nearest_on_segment(dots[0].at, dots[2].at, o, d);
                Some((self.to_screen(hit)?.distance(cursor), body, edge, dots, hit))
            });
            let (_, body, index, dots, hit) = straight.min_by(|p, q| p.0.total_cmp(&q.0))?;
            let (at, snapped) = snap_drop(&dots, false, hit, cursor, to_screen);
            return Some(AlignDrop { body, index, at, snapped });
        }
        // The nearest face, through its own edges and what is drawn on it.
        let &(nearest, depth) = hits.iter().find(|(p, _)| !matches!(p, Pick::Edge { .. } | Pick::Region { .. }))?;
        let Pick::Face { body, face } = nearest else { return None };
        let dots = self.align_face_dots(body, face)?;
        // On the face itself rather than on its mesh.
        let facing = d.dot(dots.normal);
        let along = if facing.abs() > 1e-9 { (dots.origin - o).dot(dots.normal) / facing } else { depth };
        let (at, snapped) = snap_drop(&dots.dots, dots.round, o + d * along, cursor, to_screen);
        Some(AlignDrop { body, index: face, at, snapped })
    }

    /// The dragged point is let go. Over a target the bodies are aligned, the grabbed point on the drop point, and the
    /// handles come up; over nothing the drag just ends. Returns whether it aligned.
    pub(in crate::workspace) fn release_align_drag(&mut self) -> bool {
        let Tool::Align { items, flip, drag, .. } = &mut self.tool else { return false };
        let Some(AlignDrag { from, edge, at, over: Some(over) }) = drag.take() else { return false };
        let (items, flip) = (items.clone(), *flip);
        let to = align_from((over.body, over.index), edge, Some(over.at));
        let ids: Vec<u64> = items.iter().map(|i| i.0).collect();
        let params = json!({ "from": align_from(from, edge, Some(at)), "to": to, "items": ids, "flip": flip });
        if !self.run_live("align", params, false) {
            return false;
        }
        self.align_gizmo(AlignLive { items, from, to, flip, edge, from_at: Some(at), slide: DVec3::ZERO, turn: 0.0 });
        true
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shapecraft_engine::Session;
    use shapecraft_kernel_occt::OcctKernel;

    use super::*;

    /// A session with one primitive, and that body's shape.
    fn primitive(params: serde_json::Value) -> (Session, Shape) {
        let mut s = Session::new(Arc::new(OcctKernel::new()), "Align");
        s.execute("primitive", &params).unwrap();
        let shape = s.doc.bodies.last().unwrap().shape.clone();
        (s, shape)
    }

    /// The flat face whose normal points up, and the first face that isn't flat (if any).
    fn top_and_curved(s: &Session, shape: &Shape) -> (u32, Option<u32>) {
        let n = s.kernel.face_count(shape).unwrap() as u32;
        let plane = |f| s.kernel.face_plane(shape, f).unwrap();
        let top = (0..n).find(|&f| plane(f).is_some_and(|p| p.normal.z > 0.99)).unwrap();
        (top, (0..n).find(|&f| plane(f).is_none()))
    }

    fn count(dots: &[AlignDot], kind: DotKind) -> usize {
        dots.iter().filter(|d| d.kind == kind).count()
    }

    #[test]
    fn the_first_dot_at_a_point_keeps_its_kind() {
        let mut dots = Vec::new();

        push(&mut dots, DVec3::new(1.0, 2.0, 3.0), DotKind::Corner);
        push(&mut dots, DVec3::new(1.0, 2.0, 3.0 + 1e-7), DotKind::Center);
        push(&mut dots, DVec3::new(1.0, 2.0, 3.1), DotKind::Mid);

        let kept = [
            AlignDot { at: DVec3::new(1.0, 2.0, 3.0), kind: DotKind::Corner },
            AlignDot { at: DVec3::new(1.0, 2.0, 3.1), kind: DotKind::Mid },
        ];
        assert_eq!(dots, kept);
    }

    #[test]
    fn a_box_face_has_corners_midpoints_and_a_center() {
        // Spans x 0..10, y 0..20, z 0..5.
        let (s, shape) = primitive(json!({"kind": "box", "at": [5, 10, 0], "length": 10, "width": 20, "height": 5}));
        let (top, _) = top_and_curved(&s, &shape);

        let face = face_dots(s.kernel.as_ref(), &shape, top).unwrap().unwrap();

        assert!(!face.round);
        assert_eq!(face.dots.len(), 9, "{:?}", face.dots);
        assert_eq!(count(&face.dots, DotKind::Corner), 4);
        assert_eq!(count(&face.dots, DotKind::Mid), 4);
        let centers: Vec<_> = face.dots.iter().filter(|d| d.kind == DotKind::Center).collect();
        assert_eq!(centers.len(), 1);
        assert!(centers[0].at.distance(DVec3::new(5.0, 10.0, 5.0)) < 1e-9, "{:?}", centers[0].at);
        assert!(face.origin.distance(DVec3::new(5.0, 10.0, 5.0)) < 1e-9 && face.normal.distance(DVec3::Z) < 1e-9);
        for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 20.0), (0.0, 20.0)] {
            let corner = AlignDot { at: DVec3::new(x, y, 5.0), kind: DotKind::Corner };
            assert!(face.dots.iter().any(|d| d.kind == corner.kind && d.at.distance(corner.at) < 1e-9), "no {corner:?}");
        }
        for (x, y) in [(5.0, 0.0), (10.0, 10.0), (5.0, 20.0), (0.0, 10.0)] {
            let mid = AlignDot { at: DVec3::new(x, y, 5.0), kind: DotKind::Mid };
            assert!(face.dots.iter().any(|d| d.kind == mid.kind && d.at.distance(mid.at) < 1e-9), "no {mid:?}");
        }
    }

    #[test]
    fn a_cylinder_end_has_only_its_center() {
        let (s, shape) = primitive(json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 10, "height": 10}));
        let (top, side) = top_and_curved(&s, &shape);

        let end = face_dots(s.kernel.as_ref(), &shape, top).unwrap().unwrap();

        assert!(end.round);
        assert_eq!(end.dots.len(), 1, "{:?}", end.dots);
        assert_eq!(end.dots[0].kind, DotKind::Center);
        assert!(end.dots[0].at.distance(DVec3::new(0.0, 0.0, 10.0)) < 1e-6, "{:?}", end.dots[0].at);
        assert!(face_dots(s.kernel.as_ref(), &shape, side.unwrap()).unwrap().is_none(), "the side isn't flat");
    }

    #[test]
    fn a_straight_edge_has_ends_and_a_middle() {
        let (s, shape) = primitive(json!({"kind": "box", "at": [5, 10, 0], "length": 10, "width": 20, "height": 5}));
        let (top, _) = top_and_curved(&s, &shape);
        let edge = s.kernel.face_edges(&shape, top).unwrap()[0];
        let EdgeCurve::Line { a, b } = s.kernel.edge_curve(&shape, edge).unwrap() else { panic!("a box edge is a line") };

        let [start, mid, end] = edge_dots(s.kernel.as_ref(), &shape, edge).unwrap().unwrap();

        assert_eq!([start.kind, mid.kind, end.kind], [DotKind::Corner, DotKind::Mid, DotKind::Corner]);
        assert!(start.at.distance(a) < 1e-9 && end.at.distance(b) < 1e-9);
        assert!(mid.at.distance((start.at + end.at) / 2.0) < 1e-9);
        assert!((start.at.distance(end.at) - 10.0).abs() < 1e-9 || (start.at.distance(end.at) - 20.0).abs() < 1e-9);

        let (s, shape) = primitive(json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 10, "height": 10}));
        let (top, _) = top_and_curved(&s, &shape);
        let rim = s.kernel.face_edges(&shape, top).unwrap()[0];
        assert!(edge_dots(s.kernel.as_ref(), &shape, rim).unwrap().is_none(), "a rim isn't straight");
    }

    #[test]
    fn snap_drop_prefers_a_nearby_dot_then_the_hit_and_a_round_face_its_center() {
        // One world unit is one pixel.
        let to_screen = |p: DVec3| Some(Pos2::new(p.x as f32, p.y as f32));
        let dot = |x: f64, kind| AlignDot { at: DVec3::new(x, 0.0, 0.0), kind };
        let dots = [dot(0.0, DotKind::Corner), dot(50.0, DotKind::Mid), dot(100.0, DotKind::Corner)];
        let cursor = |x: f32| Pos2::new(x, 0.0);

        let hit = DVec3::new(54.0, 0.0, 3.0);
        assert_eq!(snap_drop(&dots, false, hit, cursor(54.0), to_screen), (dots[1].at, true), "4 px from a dot");
        let hit = DVec3::new(65.0, 0.0, 3.0);
        assert_eq!(snap_drop(&dots, false, hit, cursor(65.0), to_screen), (hit, false), "15 px from the nearest");
        let hit = DVec3::new(94.0, 0.0, 0.0);
        assert_eq!(snap_drop(&dots, false, hit, cursor(94.0), to_screen), (dots[2].at, true), "the nearest one, not the first");
        assert_eq!(snap_drop(&dots, false, hit, cursor(94.0), |_| None), (hit, false), "dots off screen don't snap");

        let center = [dot(7.0, DotKind::Center)];
        let hit = DVec3::new(400.0, 0.0, 0.0);
        assert_eq!(snap_drop(&center, true, hit, cursor(400.0), to_screen), (center[0].at, true), "anywhere on a round face");
    }
}
