//! Where a point drawn on a sketch links to the edges of the bodies around it: an end drawn on an edge slides along it,
//! on its middle stays there, on a corner is held there.

use glam::{DVec2, DVec3};
use shapecraft_doc::{Body, Constraint, EdgeShape, Element, ItemId, SketchEntity, SketchPlane};

use crate::Session;
use crate::cmd::{edge_entity, edge_on_plane};

/// A body's edge that lies on a sketch's plane, as a curve of the sketch.
pub struct BodyEdgeOn {
    pub body: ItemId,
    pub edge: u32,
    pub curve: SketchEntity,
}

/// The edges of the shown `bodies` that lie on `plane`, as curves in its coordinates.
pub fn body_edges_on(s: &Session, bodies: &[Body], plane: &SketchPlane) -> Vec<BodyEdgeOn> {
    bodies.iter().flat_map(|b| edges_of(s, b, plane, None)).collect()
}

/// The edges of one body on the plane; with `near` (a world point and a reach), only those whose polyline's box, grown
/// by its own diagonal and the reach, holds the point, so the kernel isn't asked for the others' curves.
fn edges_of(s: &Session, b: &Body, plane: &SketchPlane, near: Option<(DVec3, f64)>) -> Vec<BodyEdgeOn> {
    if b.is_mesh() || !s.doc.item_shown(b.id) {
        return Vec::new();
    }
    let close = |line: &[[f32; 3]], (p, reach): (DVec3, f64)| {
        let v = |q: &[f32; 3]| DVec3::new(q[0].into(), q[1].into(), q[2].into());
        let lo = line.iter().map(v).fold(DVec3::INFINITY, DVec3::min);
        let hi = line.iter().map(v).fold(DVec3::NEG_INFINITY, DVec3::max);
        let grow = (hi - lo).length() + reach;
        p.cmpge(lo - grow).all() && p.cmple(hi + grow).all()
    };
    b.mesh
        .edges
        .iter()
        .zip(&b.mesh.edge_ids)
        .filter(|(line, _)| !line.is_empty() && edge_on_plane(plane, line) && near.is_none_or(|n| close(line, n)))
        .filter_map(|(_, &edge)| {
            let curve = edge_entity(plane, s.kernel.edge_curve(&b.shape, edge).ok()?)?;
            Some(BodyEdgeOn { body: b.id, edge, curve })
        })
        .collect()
}

/// What the end `a`, at `at`, links to, and exactly where that puts it.
pub(crate) fn link_at(s: &Session, sketch: ItemId, a: Element, at: DVec2) -> Option<(Constraint, DVec2)> {
    let sk = s.doc.sketch(sketch)?;
    let world = sk.plane.to_world(at);
    // Snapped points come from single-precision meshes, so they are a little off the exact edge.
    let reach = 1e-3 + 1e-6 * world.length();
    let own = sk.on_body.and_then(|id| s.doc.body(id));
    let others = s.doc.bodies.iter().filter(|b| Some(b.id) != sk.on_body);
    own.into_iter().chain(others).find_map(|b| {
        let touching: Vec<_> = edges_of(s, b, &sk.plane, Some((world, reach)))
            .into_iter()
            .filter_map(|e| {
                let shape = EdgeShape::of(&e.curve)?;
                let nearest = nearest_on(&shape.entity(), at)?;
                (nearest.distance(at) <= reach).then_some((e.edge, shape, nearest))
            })
            .collect();
        link_on(b.id, &touching, a, at, reach)
    })
}

/// The link among the edges of body `body` that the point touches: a corner, else a middle, else anywhere along.
fn link_on(body: ItemId, touching: &[(u32, EdgeShape, DVec2)], a: Element, at: DVec2, reach: f64) -> Option<(Constraint, DVec2)> {
    let ends = |shape: &EdgeShape| match shape.entity() {
        SketchEntity::Line { a, b } | SketchEntity::Arc { a, b, .. } => vec![a, b],
        _ => Vec::new(),
    };
    for (i, (first, shape, _)) in touching.iter().enumerate() {
        let Some(corner) = ends(shape).into_iter().find(|p| p.distance(at) <= reach) else { continue };
        let second = touching[i + 1..].iter().find(|(_, other, _)| ends(other).iter().any(|p| p.distance(corner) <= reach));
        let (Some((second, ..)), Some(Element::Origin { u, v })) = (second, Element::origin_at(corner)) else { continue };
        let edges = [*first.min(second), *first.max(second)];
        // `u` and `v` are the corner in nanometres, as `Element::BodyCorner` keeps it.
        return Some((
            Constraint::Coincident { a, b: Element::BodyCorner { body, edges, u, v } },
            DVec2::new(u as f64 * 1e-6, v as f64 * 1e-6),
        ));
    }
    if let Some((edge, shape, _)) = touching.iter().find(|(_, shape, _)| shape.middle().is_some_and(|m| m.distance(at) <= reach)) {
        return Some((Constraint::Midpoint { a, b: Element::BodyEdge { body, edge: *edge, shape: *shape } }, shape.middle()?));
    }
    let (edge, shape, nearest) = touching.first()?;
    Some((Constraint::Coincident { a, b: Element::BodyEdge { body, edge: *edge, shape: *shape } }, *nearest))
}

/// The point of a line, circle or arc nearest to `p`.
fn nearest_on(e: &SketchEntity, p: DVec2) -> Option<DVec2> {
    match *e {
        SketchEntity::Line { a, b } => {
            let d = b - a;
            Some(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0))
        }
        SketchEntity::Circle { center, radius } => Some(center + (p - center).try_normalize()? * radius),
        SketchEntity::Arc { a, mid, b } => {
            let (center, radius) = shapecraft_doc::circle_through(a, mid, b)?;
            let q = center + (p - center).try_normalize()? * radius;
            // On the arc when on the side of the chord that the arc is on.
            let side = |x: DVec2| (b - a).perp_dot(x - a);
            if side(q) * side(mid) >= 0.0 {
                Some(q)
            } else if p.distance(a) < p.distance(b) {
                Some(a)
            } else {
                Some(b)
            }
        }
        _ => None,
    }
}
