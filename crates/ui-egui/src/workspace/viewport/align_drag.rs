//! Align by dragging: the snap points of a face or a straight edge.

#![cfg_attr(not(test), expect(dead_code, reason = "the viewport draws and hit-tests the dots once the drag is in"))]

use glam::DVec3;
use shapecraft_kernel::{EdgeCurve, Kernel, KernelError, Shape};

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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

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
}
