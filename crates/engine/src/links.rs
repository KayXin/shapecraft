//! Where a point drawn on a sketch links to the edges of the bodies around it: an end drawn on an edge slides along it,
//! on its middle stays there, on a corner is held there. A replay draws the curve again from what was recorded about its
//! links, at the edges as they are then.

use std::collections::BTreeSet;

use glam::{DVec2, DVec3};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use shapecraft_doc::constraints::{error, holds_at, placed, points, residuals, solve, with_point};
use shapecraft_doc::sketch_ops::lies_on;
use shapecraft_doc::{Body, Constraint, Document, EdgeShape, Element, ItemId, Sketch, SketchEntity, SketchPlane, circle_through};
use shapecraft_kernel::EdgeCurve;

use crate::cmd::{body_edge_entities, edge_entity, keep_sizes};
use crate::keep::follow;
use crate::{EngineError, Params, Result, Session, refs};

/// A body's edge that lies on a sketch's plane, as a curve of the sketch.
pub struct BodyEdgeOn {
    pub body: ItemId,
    pub edge: u32,
    pub curve: SketchEntity,
}

/// The edges of the shown `bodies` that lie on `plane`, as curves in its coordinates.
pub fn body_edges_on(s: &Session, bodies: &[Body], plane: &SketchPlane) -> Vec<BodyEdgeOn> {
    bodies.iter().flat_map(|b| edges_of(s, b, plane, None, false)).collect()
}

/// Edge `edge` of `body` as an element of a sketch on `plane`: where it lies on it, or where it is straight onto it.
/// `None` for an edge that isn't a line, circle or arc there (one square to the plane is only a point).
pub fn edge_onto(s: &Session, body: &Body, edge: u32, plane: &SketchPlane) -> Option<Element> {
    let k = body.mesh.edge_ids.iter().position(|e| *e == edge)?;
    let far = !plane.contains_mesh_edge(body.mesh.edges.get(k)?);
    let curve = edge_entity(plane, s.kernel.edge_curve(&body.shape, edge).ok()?).filter(sound)?;
    Some(Element::BodyEdge { body: body.id, edge, shape: EdgeShape::of(&curve)?, far })
}

/// The edges of one body on the plane; with `near` (a world point and a reach), only those whose polyline's box, grown
/// by its own diagonal and the reach, holds the point, so the kernel isn't asked for the others' curves. With `far`, the
/// edges off the plane instead, straight onto it.
fn edges_of(s: &Session, b: &Body, plane: &SketchPlane, near: Option<(DVec3, f64)>, far: bool) -> Vec<BodyEdgeOn> {
    if b.is_mesh() || !s.doc.item_shown(b.id) {
        return Vec::new();
    }
    let close = |line: &[[f32; 3]], (p, reach): (DVec3, f64)| {
        let v = |q: &[f32; 3]| {
            let q = DVec3::new(q[0].into(), q[1].into(), q[2].into());
            if far { plane.to_world(plane.to_local(q)) } else { q }
        };
        let lo = line.iter().map(v).fold(DVec3::INFINITY, DVec3::min);
        let hi = line.iter().map(v).fold(DVec3::NEG_INFINITY, DVec3::max);
        let grow = (hi - lo).length() + reach;
        p.cmpge(lo - grow).all() && p.cmple(hi + grow).all()
    };
    let edges: Vec<u32> = b
        .mesh
        .edges
        .iter()
        .zip(&b.mesh.edge_ids)
        .filter(|(line, _)| !line.is_empty() && plane.contains_mesh_edge(line) != far && near.is_none_or(|n| close(line, n)))
        .map(|(_, e)| *e)
        .collect();
    edges
        .iter()
        .zip(s.kernel.edge_curves(&b.shape, &edges, None))
        .filter_map(|(&edge, curve)| {
            let curve = edge_entity(plane, curve.ok()?).filter(|e| !far || sound(e))?;
            Some(BodyEdgeOn { body: b.id, edge, curve })
        })
        .collect()
}

/// A point where a sketch's plane cuts through a body's edge, in the plane's coordinates.
pub struct CrossingOn {
    pub body: ItemId,
    pub edge: u32,
    pub at: DVec2,
}

/// Where `plane` cuts through the edges of the shown `bodies`. A body or an edge whose mesh points all lie on one side
/// of the plane (or on it) is passed over before the kernel is asked for its curve.
pub fn crossings_on(s: &Session, bodies: &[Body], plane: &SketchPlane) -> Vec<CrossingOn> {
    let n = plane.normal();
    // -1, 0 or 1: below the plane, on it within what single-precision mesh points carry, or above it.
    let side = |p: &[f32; 3]| {
        let q = DVec3::from(p.map(f64::from));
        let d = (q - plane.origin).dot(n);
        if d.abs() < 1e-3 + 1e-6 * q.length() { 0 } else { d.signum() as i32 }
    };
    let cut = |points: &[[f32; 3]]| points.iter().any(|p| side(p) < 0) && points.iter().any(|p| side(p) > 0);
    let mut out = Vec::new();
    for b in bodies.iter().filter(|b| !b.is_mesh() && s.doc.item_shown(b.id)) {
        if !cut(&b.mesh.positions) {
            continue;
        }
        let edges: Vec<u32> = b.mesh.edges.iter().zip(&b.mesh.edge_ids).filter(|(line, _)| cut(line)).map(|(_, e)| *e).collect();
        for (&edge, curve) in edges.iter().zip(s.kernel.edge_curves(&b.shape, &edges, Some((plane.origin, n)))) {
            let Ok(curve) = curve else { continue };
            out.extend(crossings_of(&curve, plane).into_iter().map(|at| CrossingOn { body: b.id, edge, at }));
        }
    }
    out
}

/// Where `plane` cuts through an edge, in its coordinates. A line or a circle exactly; an arc where its circle does, on
/// the arc; any other curve between neighboring samples on either side, so exactly where a sample lies on the plane
/// ([`crossings_on`] asks the kernel for those). An end within [`reach`] of the plane is a corner, not a crossing.
pub(crate) fn crossings_of(curve: &EdgeCurve, plane: &SketchPlane) -> Vec<DVec2> {
    let n = plane.normal();
    let off = |p: DVec3| (p - plane.origin).dot(n);
    let on = |p: DVec3| off(p).abs() < reach(p);
    let between = |a: DVec3, b: DVec3| {
        let (da, db) = (off(a), off(b));
        // (A point on the plane counts as above it, so a sample right on it starts one crossing, not none.)
        ((da < 0.0) != (db < 0.0)).then(|| a.lerp(b, da / (da - db)))
    };
    let (found, ends): (Vec<DVec3>, Vec<DVec3>) = match curve {
        EdgeCurve::Line { a, b } => (between(*a, *b).into_iter().collect(), vec![*a, *b]),
        EdgeCurve::Other { points } => {
            let (first, last) = (points.first().copied(), points.last().copied());
            // A closed curve has no ends, as a circle: its seam can be a crossing, also between its last sample and
            // its first when they lie a hair apart on either side.
            let closed = first.zip(last).filter(|(a, b)| a.distance(*b) < 1e-6);
            let mut found: Vec<DVec3> =
                points.windows(2).filter_map(|w| between(w[0], w[1])).chain(closed.and_then(|(a, b)| between(b, a))).collect();
            // A sample on the plane between two on one side is found from both windows: once.
            found.dedup_by(|p, q| p.distance(*q) < 1e-9);
            if found.len() > 1 && found.first().zip(found.last()).is_some_and(|(p, q)| p.distance(*q) < 1e-9) {
                found.pop();
            }
            let ends = if closed.is_some() { Vec::new() } else { first.into_iter().chain(last).collect() };
            (found, ends)
        }
        EdgeCurve::Circle { .. } | EdgeCurve::Arc { .. } => {
            let Some((center, normal, radius)) = round(curve) else { return Vec::new() };
            // The line where the circle's plane meets this one: `toward` runs square to it in the circle's plane.
            let toward = n - normal * n.dot(normal);
            let (Some(along), Some(unit)) = (normal.cross(n).try_normalize(), toward.try_normalize()) else { return Vec::new() };
            let foot = center - unit * (off(center) / toward.length());
            let half = radius * radius - foot.distance_squared(center);
            if half.is_nan() || half <= 0.0 {
                return Vec::new();
            }
            let both = [foot - along * half.sqrt(), foot + along * half.sqrt()];
            match *curve {
                // On the arc when on the side of the chord that the arc is on.
                EdgeCurve::Arc { a, mid, b } => {
                    let chord = |q: DVec3| (b - a).cross(q - a).dot(normal);
                    (both.into_iter().filter(|q| chord(*q) * chord(mid) >= 0.0).collect(), vec![a, b])
                }
                _ => (both.to_vec(), Vec::new()),
            }
        }
    };
    let corners: Vec<DVec3> = ends.into_iter().filter(|e| on(*e)).collect();
    found.into_iter().filter(|p| corners.iter().all(|c| c.distance(*p) >= reach(*c))).map(|p| plane.to_local(p)).collect()
}

/// A circle's or an arc's center, unit normal and radius.
fn round(curve: &EdgeCurve) -> Option<(DVec3, DVec3, f64)> {
    match *curve {
        EdgeCurve::Circle { center, normal, radius } => Some((center, normal.try_normalize()?, radius)),
        EdgeCurve::Arc { a, mid, b } => {
            let on = SketchPlane::from_normal(a, (mid - a).cross(b - a))?;
            let (center, radius) = circle_through(on.to_local(a), on.to_local(mid), on.to_local(b))?;
            Some((on.to_world(center), on.normal(), radius))
        }
        EdgeCurve::Line { .. } | EdgeCurve::Other { .. } => None,
    }
}

/// How far from a body's edge a point of the sketch still counts as on it: snapped points come from single-precision
/// meshes, so they are a little off the exact edge.
fn reach(world: DVec3) -> f64 {
    1e-3 + 1e-6 * world.length()
}

/// The point that an [`Element::Origin`] or [`Element::BodyCorner`] keeps in nanometres.
fn spot(u: i64, v: i64) -> DVec2 {
    DVec2::new(u as f64 * 1e-6, v as f64 * 1e-6)
}

/// The two ends of a line or an arc; a circle has none.
fn ends(shape: &EdgeShape) -> Vec<DVec2> {
    match shape.entity() {
        SketchEntity::Line { a, b } | SketchEntity::Arc { a, b, .. } => vec![a, b],
        _ => Vec::new(),
    }
}

/// Whether two edges are in the same place, either way round.
fn same_place(a: &EdgeShape, b: &EdgeShape) -> bool {
    let near = |p: DVec2, q: DVec2| p.distance(q) < 1e-5;
    match (a.entity(), b.entity()) {
        (SketchEntity::Circle { center: p, radius: r }, SketchEntity::Circle { center: q, radius: o }) => {
            near(p, q) && (r - o).abs() < 1e-5
        }
        (SketchEntity::Line { a, b }, SketchEntity::Line { a: p, b: q }) => (near(a, p) && near(b, q)) || (near(a, q) && near(b, p)),
        (SketchEntity::Arc { a, mid, b }, SketchEntity::Arc { a: p, mid: m, b: q }) => {
            near(mid, m) && ((near(a, p) && near(b, q)) || (near(a, q) && near(b, p)))
        }
        _ => false,
    }
}

/// What the end `a`, at `at`, links to, and exactly where that puts it. While the sketch is edited in the past, that's an
/// edge which the body has at the sketch's own step and still has in the same place after every step. With `far`, an
/// edge off the plane does too when there's none on it.
pub(crate) fn link_at(s: &Session, sketch: ItemId, a: Element, at: DVec2, far: bool) -> Option<(Constraint, DVec2)> {
    touched_at(s, sketch, a, at, false).or_else(|| touched_at(s, sketch, a, at, true).filter(|_| far))
}

/// How far from the plane the edge is where it passes nearest to `at`, seen square to the plane.
fn depth_at(b: &Body, edge: u32, plane: &SketchPlane, at: DVec2) -> Option<f64> {
    let k = b.mesh.edge_ids.iter().position(|e| *e == edge)?;
    let v = |q: &[f32; 3]| DVec3::new(q[0].into(), q[1].into(), q[2].into());
    let line = b.mesh.edges.get(k)?;
    let near = line.windows(2).map(|w| {
        let (p, q) = (v(&w[0]), v(&w[1]));
        let (a, d) = (plane.to_local(p), plane.to_local(q) - plane.to_local(p));
        let t = if d.length_squared() > 0.0 { ((at - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        ((a + d * t).distance(at), (p.lerp(q, t) - plane.origin).dot(plane.normal()))
    });
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, depth)| depth)
}

fn touched_at(s: &Session, sketch: ItemId, a: Element, at: DVec2, far: bool) -> Option<(Constraint, DVec2)> {
    let sk = s.doc.sketch(sketch)?;
    let world = sk.plane.to_world(at);
    let reach = reach(world);
    let bodies = s.bodies_at_sketch()?;
    let own = bodies.iter().find(|b| Some(b.id) == sk.on_body);
    let others = bodies.iter().filter(|b| Some(b.id) != sk.on_body);
    let near = |b: &Body| edges_of(s, b, &sk.plane, Some((world, reach)), far);
    own.into_iter().chain(others).find_map(|b| {
        let shown: Option<Vec<EdgeShape>> = s
            .editing_past()
            .then(|| s.doc.body(b.id).map(near).unwrap_or_default().iter().filter_map(|e| EdgeShape::of(&e.curve)).collect());
        let mut touching: Vec<_> = near(b)
            .into_iter()
            // (A replay finds an edge again by the faces beside it.)
            .filter(|e| refs::beside(b, e.edge).is_some())
            .filter_map(|e| {
                let shape = EdgeShape::of(&e.curve).filter(|e| shown.as_ref().is_none_or(|all| all.iter().any(|o| same_place(e, o))))?;
                let nearest = nearest_on(&shape.entity(), at)?;
                (nearest.distance(at) <= reach).then_some((e.edge, shape, nearest))
            })
            .collect();
        if far {
            // Edges at different heights meet only on paper: those nearest the plane are the ones meant.
            let depths: Vec<f64> = touching.iter().map(|t| depth_at(b, t.0, &sk.plane, at).unwrap_or(f64::INFINITY)).collect();
            let nearest = depths.iter().copied().min_by(|a, b| a.abs().total_cmp(&b.abs()))?;
            let mut depths = depths.into_iter();
            touching.retain(|_| depths.next().is_some_and(|d| (d - nearest).abs() <= reach));
        }
        link_on(b.id, &touching, a, at, reach, far)
    })
}

/// The straight edge a new dimension can use at this sketch's step.
pub(crate) fn dimension_edge(s: &Session, sketch: ItemId, body: ItemId, edge: u32) -> Option<Element> {
    picked_edge(s, sketch, body, edge).filter(|e| matches!(e, Element::BodyEdge { shape: EdgeShape::Line(_), .. }))
}

/// The edge a new constraint can use at this sketch's step, straight or round: one on its plane, or off it and taken
/// straight onto it.
pub(crate) fn picked_edge(s: &Session, sketch: ItemId, body: ItemId, edge: u32) -> Option<Element> {
    let plane = s.doc.sketch(sketch)?.plane;
    let Element::BodyEdge { shape, far, .. } = edge_onto(s, s.doc.body(body)?, edge, &plane)? else { return None };
    let bodies = s.bodies_at_sketch()?;
    let b = bodies.iter().find(|b| b.id == body)?;
    let (edge, shape) = if s.editing_past() {
        let mut same = edges_of(s, b, &plane, None, far).into_iter().filter_map(|e| {
            let past = EdgeShape::of(&e.curve)?;
            same_place(&past, &shape).then_some((e.edge, past))
        });
        let found = same.next()?;
        if same.next().is_some() {
            return None;
        }
        found
    } else {
        (edge, shape)
    };
    refs::beside(b, edge)?;
    Some(Element::BodyEdge { body, edge, shape, far })
}

/// Records which body edge a new dimension depends on.
pub(crate) fn record_dimension(s: &mut Session, p: &Params, a: Element, b: Element) {
    log(s, p, &CONSTRAINED, Map::from_iter([("holds".into(), json!([a, b]))]));
}

/// The link among the edges of body `body` that the point touches: a corner, else a middle, else anywhere along.
fn link_on(
    body: ItemId,
    touching: &[(u32, EdgeShape, DVec2)],
    a: Element,
    at: DVec2,
    reach: f64,
    far: bool,
) -> Option<(Constraint, DVec2)> {
    for (i, (first, shape, _)) in touching.iter().enumerate() {
        let Some(corner) = ends(shape).into_iter().find(|p| p.distance(at) <= reach) else { continue };
        let second = touching[i + 1..].iter().find(|(_, other, _)| ends(other).iter().any(|p| p.distance(corner) <= reach));
        let (Some((second, ..)), Some(Element::Origin { u, v })) = (second, Element::origin_at(corner)) else { continue };
        let edges = [*first.min(second), *first.max(second)];
        // `u` and `v` are the corner in nanometres, as `Element::BodyCorner` keeps it.
        return Some((Constraint::Coincident { a, b: Element::BodyCorner { body, edges, u, v, far } }, spot(u, v)));
    }
    if let Some((edge, shape, _)) = touching.iter().find(|(_, shape, _)| shape.middle().is_some_and(|m| m.distance(at) <= reach)) {
        return Some((Constraint::Midpoint { a, b: Element::BodyEdge { body, edge: *edge, shape: *shape, far } }, shape.middle()?));
    }
    let (edge, shape, nearest) = touching.first()?;
    Some((Constraint::Coincident { a, b: Element::BodyEdge { body, edge: *edge, shape: *shape, far } }, *nearest))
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

/// Whether a line or arc has a length, and an arc a circle.
pub(crate) fn sound(e: &SketchEntity) -> bool {
    match *e {
        SketchEntity::Line { a, b } => a.distance(b) >= 1e-9,
        SketchEntity::Arc { a, mid, b } => a.distance(b) >= 1e-9 && circle_through(a, mid, b).is_some(),
        _ => true,
    }
}

/// The parameters that only a replay uses (see [`record`]).
const KEYS: [&str; 3] = ["entity", "holds", "joins"];

/// Has the History keep what the line or arc just drawn is held on, in a sketch with links: its number, its constraints
/// (those from index `before` on) and the curves' points its ends were drawn onto.
pub(crate) fn record(s: &mut Session, p: &Value, sketch: ItemId, entity: u32, before: usize) {
    let Some(sk) = s.doc.sketch(sketch).filter(|_| !s.replaying) else { return };
    let (Some(drawn), Some(earlier)) = (sk.entities.get(entity as usize), sk.entities.get(..entity as usize)) else { return };
    if !has_links(s, sketch) {
        return;
    }
    let joins: Vec<[u32; 3]> = (0..2)
        .zip(points(drawn))
        .filter_map(|(end, at)| match lies_on(earlier, usize::MAX, at)? {
            Element::Point { entity, index } => Some([end, entity, index]),
            _ => None,
        })
        .collect();
    let holds = sk.constraints.get(before..).unwrap_or_default();
    let mut params = p.clone();
    let Some(params_map) = params.as_object_mut() else { return };
    params_map.insert("entity".into(), json!(entity));
    params_map.insert("holds".into(), json!(holds));
    params_map.insert("joins".into(), json!(joins));
    s.log_params = Some(params);
}

/// Has the History keep a live call's params without the `keys` that only a replay uses, and with the `new` ones.
fn log(s: &mut Session, p: &Params, keys: &[&str], new: Map<String, Value>) {
    let Some(given) = p.all().as_object() else { return };
    if new.is_empty() && !keys.iter().any(|k| given.contains_key(*k)) {
        return;
    }
    let mut params = given.clone();
    params.retain(|k, _| !keys.contains(&k.as_str()));
    params.extend(new);
    s.log_params = Some(Value::Object(params));
}

/// What [`record`] kept about the curve being drawn again, if it fits the sketch as it is now: the curve gets the same
/// number and its constraints point at curves that are there. A live call ignores the keys, and they aren't logged.
pub(crate) fn recorded(s: &mut Session, p: &Params, sketch: ItemId, drawn: &SketchEntity) -> Option<(Vec<Constraint>, Vec<[u32; 3]>)> {
    let [entity, holds, joins] = KEYS.map(|k| p.raw(k));
    if !s.replaying {
        log(s, p, &KEYS, Map::new());
        return None;
    }
    if s.links_off {
        return None;
    }
    let holds: Vec<Constraint> = serde_json::from_value(holds?.clone()).ok()?;
    let joins: Vec<[u32; 3]> = serde_json::from_value(joins?.clone()).ok()?;
    let mut entities = s.doc.sketch(sketch)?.entities.clone();
    let new = u32::try_from(entities.len()).ok().filter(|n| entity.and_then(Value::as_u64) == Some(u64::from(*n)))?;
    entities.push(drawn.clone());
    let fits = |c: &Constraint| {
        let on = c.entities();
        on.contains(&new) && on.iter().all(|e| *e <= new) && residuals(&entities, c).is_some()
    };
    let there =
        |[end, e, index]: &[u32; 3]| *end < 2 && *e < new && entities.get(*e as usize).is_some_and(|e| (*index as usize) < points(e).len());
    (holds.iter().all(fits) && joins.iter().all(there)).then_some((holds, joins))
}

/// What the recorded element `el` is now: a body's edge or corner, or the origin, where it lies in the sketch as the
/// model is at this point of the replay. `None` when the link has to let go.
pub(crate) fn now(s: &Session, sketch: ItemId, el: Element) -> Option<Element> {
    let plane = s.doc.sketch(sketch)?.plane;
    let shape = |body, edge, far: bool| {
        if s.lost_links.contains(&(body, edge)) {
            return None;
        }
        if far {
            let Element::BodyEdge { shape, .. } = edge_onto(s, s.doc.body(body)?, edge, &plane)? else { return None };
            return Some(shape);
        }
        EdgeShape::of(body_edge_entities(s, sketch, &[(body, edge)]).ok()?.first()?)
    };
    match el {
        Element::Origin { .. } => Element::origin_at(plane.to_local(DVec3::ZERO)),
        Element::BodyEdge { body, edge, far, .. } => Some(Element::BodyEdge { body, edge, shape: shape(body, edge, far)?, far }),
        Element::BodyCorner { body, edges, u, v, far } => {
            let (first, second) = (ends(&shape(body, edges[0], far)?), ends(&shape(body, edges[1], far)?));
            let shared = |p: &DVec2| second.iter().any(|q| q.distance(*p) <= reach(plane.to_world(*p)));
            let corners: Vec<DVec2> = first.into_iter().filter(shared).collect();
            let looped = edges.iter().all(|e| s.looped_links.contains(&(body, *e)));
            let corner = match corners[..] {
                [corner] if !looped => corner,
                // Edges that meet at both ends, or did (a half disc's): nothing tells which one it was, so only one still
                // in place will do.
                _ => corners.into_iter().find(|p| p.distance(spot(u, v)) < 1e-5)?,
            };
            let Some(Element::Origin { u, v }) = Element::origin_at(corner) else { return None };
            Some(Element::BodyCorner { body, edges, u, v, far })
        }
        Element::Point { .. } | Element::Segment { .. } | Element::Curve { .. } | Element::Center { .. } => Some(el),
    }
}

/// The line or arc with its ends at `a` and `b`; an arc's middle point turns, grows and moves with them.
fn with_ends(e: &SketchEntity, [p, q]: [DVec2; 2]) -> SketchEntity {
    match *e {
        SketchEntity::Arc { a, mid, b } => {
            // The turn and growth as one complex number, the new chord over the old one.
            let (old, new) = (b - a, q - p);
            // (One that was folded up tells no turn.)
            let turn = if old.length() > 1e-6 { DVec2::new(old.dot(new), old.perp_dot(new)) / old.length_squared() } else { DVec2::X };
            SketchEntity::Arc { a: p, mid: p + turn.rotate(mid - a), b: q }
        }
        _ => SketchEntity::Line { a: p, b: q },
    }
}

/// The end of curve `entity` that a constraint holds on the origin or a body, and which of the two.
fn held_end(c: &Constraint, entity: u32) -> Option<(usize, Element)> {
    match *c {
        Constraint::Coincident { a: Element::Point { entity: e, index }, b }
        | Constraint::Midpoint { a: Element::Point { entity: e, index }, b }
            if e == entity && index < 2 && b.is_fixed() =>
        {
            Some((index as usize, b))
        }
        _ => None,
    }
}

/// Where a recorded line or arc goes in a replay.
struct Placed {
    /// As it was drawn.
    was: SketchEntity,
    /// With its ends where the edges and points they were drawn onto are now.
    moved: SketchEntity,
    /// Its constraints as they are now, without the links that let go.
    holds: Vec<Constraint>,
}

/// Places the recorded curve `drawn`, which gets number `entity`.
fn place(s: &Session, sketch: ItemId, entity: u32, drawn: SketchEntity, holds: &[Constraint], joins: &[[u32; 3]]) -> Option<Placed> {
    // A linked end was put exactly where its link has it.
    let mut was = drawn;
    for c in holds {
        if let Some((end, b)) = held_end(c, entity)
            && let Some(to) = points(&was).get(end).and_then(|p| placed(c, *p, b))
        {
            was = with_point(&was, end, to).unwrap_or(was);
        }
    }
    let [a, b, ..] = points(&was)[..] else { return None };
    let (from, mut to) = ([a, b], [a, b]);
    let mut kept = Vec::new();
    for c in holds {
        let els: Option<Vec<Element>> = c.elements().into_iter().map(|el| now(s, sketch, el)).collect();
        let Some(c_now) = els.and_then(|els| c.with_elements(&els)) else { continue };
        if let Some((end, b)) = held_end(&c_now, entity) {
            let at = match b {
                Element::Origin { u, v } => Some(spot(u, v)),
                _ => placed(c, from[end], b),
            };
            let Some(at) = at else { continue };
            to[end] = at;
        }
        kept.push(c_now);
    }
    let entities = &s.doc.sketch(sketch)?.entities;
    for &[end, e, index] in joins {
        if let (Some(to), Some(e)) = (to.get_mut(end as usize), entities.get(e as usize)) {
            *to = points(e).get(index as usize).copied().unwrap_or(*to);
        }
    }
    let moved = with_ends(&was, to);
    Some(Placed { was, moved, holds: kept })
}

/// The sketch's curves with the placed one added and moved as little as its constraints need. `None` when they can't
/// all hold.
fn fitted(sk: &Sketch, entity: u32, at: &Placed) -> Option<Vec<SketchEntity>> {
    let entities: Vec<SketchEntity> = sk.entities.iter().chain([&at.moved]).cloned().collect();
    let size = entities.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length()));
    if !sound(&at.moved) {
        return None;
    }
    // Where it was drawn it only has to hold as well as it did then: nothing solves what's drawn.
    if error(&entities, &at.holds) <= size * if at.moved == at.was { 1e-7 } else { 1e-9 } {
        return Some(entities);
    }
    let all: Vec<Constraint> = sk.constraints.iter().chain(&at.holds).cloned().collect();
    let earlier: BTreeSet<u32> = (0..entity).collect();
    // A linked end may slide along its edge, but first it's held where it was placed and the rest of the curve follows.
    let with_ends_held = || {
        let mut held = all.clone();
        for (end, _) in at.holds.iter().filter_map(|c| held_end(c, entity)).filter(|(_, b)| b.on_body()) {
            let a = Element::Point { entity, index: end as u32 };
            held.push(Constraint::Coincident { a, b: Element::origin_at(*points(&at.moved).get(end)?)? });
        }
        solve(&entities, &held, &earlier)
    };
    with_ends_held()
        .or_else(|| solve(&entities, &all, &earlier))
        .or_else(|| solve(&entities, &all, &BTreeSet::new()))
        .filter(|es| es.last().is_some_and(sound))
}

/// Draws a recorded line or arc again: its ends go where the edges and points they were drawn onto are now. A link that
/// can't be sure of its edge lets go of its end, and all of them do when they can't hold together with the rest: an end
/// let go stays at its place in the sketch.
pub(crate) fn redraw(s: &mut Session, sketch: ItemId, drawn: SketchEntity, holds: &[Constraint], joins: &[[u32; 3]]) -> Result<Value> {
    let no_sketch = || EngineError::BadParams(format!("no sketch {}", sketch.0));
    let sk = s.doc.sketch(sketch).ok_or_else(no_sketch)?;
    let entity = u32::try_from(sk.entities.len()).ok().filter(|n| *n < 100_000);
    let entity = entity.ok_or_else(|| EngineError::BadParams("sketch is full".into()))?;
    let at =
        place(s, sketch, entity, drawn, holds, joins).ok_or_else(|| EngineError::BadParams("only lines and arcs have two ends".into()))?;
    let fitted = fitted(sk, entity, &at);
    let sk = s.doc.sketch_mut(sketch).ok_or_else(no_sketch)?;
    match fitted {
        Some(entities) => {
            sk.entities = entities;
            sk.constraints.extend(at.holds);
        }
        None => {
            sk.entities.push(at.was);
            // Of its other constraints, those that hold where it was drawn stay.
            let size = sk.entities.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length()));
            let holds = |c: &Constraint| !c.on_body() && error(&sk.entities, std::slice::from_ref(c)) <= size * 1e-7;
            sk.constraints.extend(at.holds.into_iter().filter(holds));
        }
    }
    sk.visible = true;
    Ok(json!({ "sketch": sketch.0, "entity": entity }))
}

/// A recorded parameter, unless it isn't what it should be.
fn parsed<T: DeserializeOwned>(v: Option<&Value>) -> Option<T> {
    serde_json::from_value(v?.clone()).ok()
}

/// Whether the sketch has links to bodies, or had some that let go and may come back when an earlier step changes.
fn has_links(s: &Session, sketch: ItemId) -> bool {
    let recorded = || s.doc.history.iter().filter(|h| h.sketch == Some(sketch)).flat_map(|h| &h.entries);
    s.doc.sketch(sketch).is_some_and(|k| k.constraints.iter().any(Constraint::on_body))
        || recorded().any(|e| e.params.get("holds").is_some())
}

/// The point that a constraint holds on a body, and what on.
fn body_link(c: &Constraint) -> Option<([u32; 2], Element)> {
    match *c {
        Constraint::Coincident { a: Element::Point { entity, index }, b }
        | Constraint::Midpoint { a: Element::Point { entity, index }, b }
            if b.on_body() =>
        {
            Some(([entity, index], b))
        }
        _ => None,
    }
}

/// The curve with its point `index` at `to`; an arc's middle point follows its ends.
fn with_end(e: &SketchEntity, index: u32, to: DVec2) -> SketchEntity {
    match (e, index) {
        (SketchEntity::Arc { b, .. }, 0) => with_ends(e, [to, *b]),
        (SketchEntity::Arc { a, .. }, 1) => with_ends(e, [*a, to]),
        _ => with_point(e, index as usize, to).unwrap_or_else(|| e.clone()),
    }
}

/// The curve a recorded edit (`was` → `to`) makes of `now`: ends the edit left alone stay where they are now.
pub(crate) fn carried(was: &SketchEntity, to: &SketchEntity, now: &SketchEntity) -> SketchEntity {
    use SketchEntity::{Arc, Line};
    if !matches!((was, to, now), (Line { .. }, Line { .. }, Line { .. }) | (Arc { .. }, Arc { .. }, Arc { .. })) {
        return to.clone();
    }
    let (was, given, now) = (points(was), points(to), points(now));
    let mut ends = [given[0], given[1]];
    for (k, end) in ends.iter_mut().enumerate() {
        if was[k].distance(*end) < 1e-6 {
            *end = now[k];
        }
    }
    with_ends(to, ends)
}

/// How close two points of these curves are to be at one spot, as for the solver.
fn near(entities: &[SketchEntity]) -> f64 {
    // (Without the centers: a nearly straight arc's is far away.)
    entities.iter().flat_map(|e| points(e).into_iter().take(2)).fold(1.0f64, |m, p| m.max(p.length())) * 1e-7
}

/// The points at the spot of the end `hold`, itself among them. None when it isn't the end of a line or arc.
fn joint(entities: &[SketchEntity], [entity, index]: [u32; 2]) -> Vec<[u32; 2]> {
    let is_end = |e: &&SketchEntity| matches!(e, SketchEntity::Line { .. } | SketchEntity::Arc { .. }) && index < 2;
    let Some(spot) = entities.get(entity as usize).filter(is_end).and_then(|e| points(e).get(index as usize).copied()) else {
        return Vec::new();
    };
    let near = near(entities);
    let there = |(k, e): (u32, &SketchEntity)| {
        (0..).zip(points(e)).filter(|(_, p)| p.distance(spot) <= near).map(|(i, _)| [k, i]).collect::<Vec<_>>()
    };
    (0..).zip(entities).filter(|(_, e)| !matches!(e, SketchEntity::Text { .. })).flat_map(there).collect()
}

/// What the end `hold` links to where it was dropped with the rest of its `joint`, and exactly where that is. Nothing
/// when something holds it already, or when another curve is there.
fn dropped(
    s: &Session,
    sketch: ItemId,
    entities: &[SketchEntity],
    joint: &[[u32; 2]],
    hold: [u32; 2],
    far: bool,
) -> Option<(Constraint, DVec2)> {
    let sk = s.doc.sketch(sketch)?;
    let [entity, index] = hold;
    let at = points(entities.get(entity as usize)?).get(index as usize).copied()?;
    if !holds_at(entities, &sk.constraints, entity, index).is_empty() {
        return None;
    }
    let others = (0..).zip(entities).filter(|(k, _)| !joint.iter().any(|[e, _]| e == k));
    if others.into_iter().any(|(_, e)| lies_on(std::slice::from_ref(e), usize::MAX, at).is_some()) {
        return None;
    }
    let (link, to) = link_at(s, sketch, Element::Point { entity, index }, at, far)?;
    let origin = sk.plane.to_local(DVec3::ZERO);
    let held = sk.constraints.iter().any(|c| on_origin(c, joint));
    // The origin is a key point: along an edge the end stays on it. Held on it, the end can't go anywhere else.
    let along = matches!(link, Constraint::Coincident { b: Element::BodyEdge { .. }, .. });
    let stays = if along { held || at.distance(origin) < 1e-9 } else { held && origin.distance(to) > reach(sk.plane.to_world(to)) };
    (!stays).then_some((link, to))
}

/// Whether the constraint holds one of these points on the origin.
fn on_origin(c: &Constraint, joint: &[[u32; 2]]) -> bool {
    matches!(*c, Constraint::Coincident { a: Element::Point { entity, index }, b: Element::Origin { .. } } if joint.contains(&[entity, index]))
}

/// The links that were recorded for an end left at `spot` and those it meets, as they are now, and where they take it.
/// `None` when all of them let go, or there were none.
fn placed_again(s: &Session, sketch: ItemId, recorded: &[Constraint], joint: &[[u32; 2]], spot: DVec2) -> Option<(DVec2, Vec<Constraint>)> {
    let (mut at, mut links) = (None, Vec::new());
    let ours = recorded.iter().filter_map(|c| Some((c, body_link(c)?))).filter(|(_, (a, _))| joint.contains(a));
    // (A point has one link at most.)
    for (c, ([entity, index], was)) in ours.take(joint.len()) {
        // As far as the edge went there: an end can have slid past the end of its edge.
        if let Some(b) = now(s, sketch, was)
            && let (Some(from), Some(to)) = (placed(c, spot, was), placed(c, spot, b))
            && let Some(link) = c.with_elements(&[Element::Point { entity, index }, b])
        {
            at = at.or(Some(spot + (to - from)));
            links.push(link);
        }
    }
    Some((at?, links))
}

/// The curves with the points of `joint` at `to`.
fn with_joint(entities: &[SketchEntity], joint: &[[u32; 2]], to: DVec2) -> Vec<SketchEntity> {
    let mut entities = entities.to_vec();
    for &[k, index] in joint {
        if let Some(e) = entities.get_mut(k as usize) {
            *e = with_end(e, index, to);
        }
    }
    entities
}

/// The curves with these in place of the ones that have their numbers.
fn with_curves(entities: &[SketchEntity], values: &[(u32, SketchEntity)]) -> Vec<SketchEntity> {
    let mut entities = entities.to_vec();
    for (k, e) in values {
        if let Some(slot) = entities.get_mut(*k as usize) {
            *slot = e.clone();
        }
    }
    entities
}

/// Whether the curves edited all have a length.
fn whole(entities: &[SketchEntity], edits: &[(u32, SketchEntity)]) -> bool {
    edits.iter().all(|(k, _)| entities.get(*k as usize).is_some_and(sound))
}

/// Whether all constraints can hold after an edit of the sketch, with the curves edited keeping a length.
fn can_hold(sk: &Sketch, entities: &[SketchEntity], constraints: &[Constraint], edits: &[(u32, SketchEntity)]) -> bool {
    whole(entities, edits) && follow(&sk.entities, entities, constraints).is_some_and(|es| whole(&es, edits))
}

/// The parameters of an edit that only a replay uses: the curves as they were before it, the links that the dropped end
/// and those it meets had after it, the sizes it changed, and the ends it put on points that stayed where they were.
const EDITED: [&str; 4] = ["was", "holds", "sizes", "joins"];

/// The parameters of a constraint that only a replay uses: the curves it moved as they were before and after it.
const CONSTRAINED: [&str; 3] = ["was", "to", "holds"];

/// The sketch's curves and constraints after a command, not solved yet.
type Edited = (Vec<SketchEntity>, Vec<Constraint>);

/// Puts the curves `edits` (by number, all there) in the sketch; with "hold", the end dropped links to the body's edge
/// it's on, and with "keep_sizes" (as drags send it) their dimensions keep their values. A replay moves only what the
/// edit moved, by what [`record_solved`] kept.
pub(crate) fn edit(s: &mut Session, p: &Params, sketch: ItemId, edits: &[(u32, SketchEntity)]) -> Result<()> {
    let no_sketch = || EngineError::BadParams(format!("no sketch {}", sketch.0));
    let ([was, holds, sizes, joins], hold) = (EDITED.map(|k| p.raw(k)), p.raw("hold").filter(|v| !v.is_null()));
    let end: Option<[u32; 2]> = parsed(hold);
    let keep = p.bool_or("keep_sizes", false);
    let sk = s.doc.sketch(sketch).ok_or_else(no_sketch)?;
    let given = with_curves(&sk.entities, edits);
    let edited = if s.links_off {
        None
    } else if s.replaying {
        let joins = parsed(joins).unwrap_or_default();
        carried_on(&sk.entities, was, edits)
            .map(|carried| edited_again(s, sk, edits, carried, joins, parsed(sizes), end.zip(parsed(holds)), keep))
    } else if hold.is_some() {
        let joint = end.map(|end| joint(&given, end)).unwrap_or_default();
        let Some(end) = end.filter(|_| !joint.is_empty()) else {
            return Err(EngineError::BadParams("'hold' must be an end of a line or arc: [element, 0 or 1]".into()));
        };
        dropped_on(s, sk, edits, &given, &joint, end, [keep, p.bool_or("far", false)])
    } else {
        None
    };
    let (entities, constraints) = edited.unwrap_or_else(|| {
        let mut constraints = sk.constraints.clone();
        if !keep {
            keep_sizes(&mut constraints, &given, edits);
        }
        (given, constraints)
    });
    let sk = s.doc.sketch_mut(sketch).ok_or_else(no_sketch)?;
    (sk.entities, sk.constraints) = (entities, constraints);
    if !s.replaying {
        log(s, p, &EDITED, Map::new());
    }
    Ok(())
}

/// The sketch with the end `hold`, dropped with the rest of its joint, linked to what's there, if everything can hold
/// with that. `at_spot` are the points where it was dropped; `keep` leaves the dimensions' values as they are and `far`
/// lets it link to edges off the plane.
fn dropped_on(
    s: &Session,
    sk: &Sketch,
    edits: &[(u32, SketchEntity)],
    given: &[SketchEntity],
    at_spot: &[[u32; 2]],
    hold: [u32; 2],
    [keep, far]: [bool; 2],
) -> Option<Edited> {
    let before = joint(&sk.entities, hold);
    let joint: Vec<[u32; 2]> = at_spot.iter().copied().filter(|a| before.contains(a)).collect();
    let (link, to) = dropped(s, sk.id, given, &joint, hold, far)?;
    let (entities, mut constraints) = (with_joint(given, &joint, to), sk.constraints.clone());
    constraints.retain(|c| !on_origin(c, &joint));
    if !keep {
        keep_sizes(&mut constraints, &entities, edits);
    }
    constraints.push(link);
    can_hold(sk, &entities, &constraints, edits).then_some((entities, constraints))
}

/// The curves with what a recorded command made of some of them, which were as `was` has them before it. `None` when the
/// two don't go together.
fn carried_on(entities: &[SketchEntity], was: Option<&Value>, to: &[(u32, SketchEntity)]) -> Option<Vec<SketchEntity>> {
    let was = parsed(was).filter(|was: &Vec<(u32, SketchEntity)>| was.iter().map(|w| w.0).eq(to.iter().map(|e| e.0)))?;
    let mut entities = entities.to_vec();
    for ((k, was), (_, to)) in was.iter().zip(to) {
        let slot = entities.get_mut(*k as usize)?;
        *slot = Some(carried(was, to, slot)).filter(sound).unwrap_or_else(|| to.clone());
    }
    Some(entities)
}

/// Has a recorded constraint start from where it left the curves it moved (see [`record_solved`]): they stay there when
/// their links let go. Gives the curves as they were until then. A live call ignores the keys, and they aren't logged.
pub(crate) fn start_where_left(s: &mut Session, p: &Params, sketch: ItemId) -> Option<Vec<SketchEntity>> {
    let [was, to, _] = CONSTRAINED.map(|k| p.raw(k));
    if !s.replaying {
        log(s, p, &CONSTRAINED, Map::new());
        return None;
    }
    let to: Vec<(u32, SketchEntity)> = parsed(to)?;
    let links_off = s.links_off;
    let sk = s.doc.sketch_mut(sketch)?;
    // (Without any links the curves are where they were drawn, so these are too.)
    let carried = if links_off { Some(with_curves(&sk.entities, &to)) } else { carried_on(&sk.entities, was, &to) };
    let carried = carried.filter(|es| whole(es, &to))?;
    Some(std::mem::replace(&mut sk.entities, carried))
}

/// A recorded edit made again: `edits` are the curves as it left them and `entities` what they make of the sketch's
/// curves now. `joins` are the ends it put on other curves' points, and `held` the end that was dropped and the links it
/// had then. `keep` leaves the dimensions' values as they are, as the edit did.
#[allow(clippy::too_many_arguments)]
fn edited_again(
    s: &Session,
    sk: &Sketch,
    edits: &[(u32, SketchEntity)],
    mut entities: Vec<SketchEntity>,
    joins: Vec<[u32; 4]>,
    sizes: Option<Vec<Constraint>>,
    held: Option<([u32; 2], Vec<Constraint>)>,
    keep: bool,
) -> Edited {
    let given = with_curves(&sk.entities, edits);
    let at = |es: &[SketchEntity], k: u32, index: u32| es.get(k as usize).and_then(|e| points(e).get(index as usize).copied());
    for &[k, index, other, point] in joins.iter().filter(|j| j[1] < 2 && j[0] != j[2]) {
        if let (Some(e), Some(to)) = (entities.get(k as usize), at(&entities, other, point)) {
            let joined = with_end(e, index, to);
            if let Some(slot) = entities.get_mut(k as usize).filter(|_| sound(&joined)) {
                *slot = joined;
            }
        }
    }
    let mut constraints = sk.constraints.clone();
    match sizes {
        Some(sizes) => {
            for c in &mut constraints {
                if let Some(size) = sizes.iter().find(|z| alike(z, c)) {
                    c.clone_from(size);
                }
            }
        }
        None if !keep => keep_sizes(&mut constraints, &given, edits),
        None => {}
    }
    let Some((end, mut links)) = held else { return (entities, constraints) };
    let Some(spot) = at(&given, end[0], end[1]) else { return (entities, constraints) };
    // What the end was dropped on keeps its own links and place, and the end goes there.
    let mut joint = joint(&given, end);
    let met = joins.iter().find(|[k, index, ..]| joint.contains(&[*k, *index])).and_then(|j| at(&entities, j[2], j[3]));
    joint.retain(|a| !joins.iter().any(|[.., other, point]| a == &[*other, *point]));
    // (A curve that the edit left without a length has none to keep.)
    let near = near(&given);
    let has_length = |e: &SketchEntity| sound(e) && !matches!(points(e)[..], [a, b, ..] if a.distance(b) <= near);
    let edits: Vec<_> = edits.iter().filter(|(_, e)| has_length(e)).cloned().collect();
    let ours = |c: &Constraint| body_link(c).map(|(a, _)| a).filter(|a| joint.contains(a));
    links.retain(|c| ours(c).is_some());
    if !links.is_empty() {
        // A corner or middle took the place of the origin.
        constraints.retain(|c| !on_origin(c, &joint));
    }
    if let Some((to, links)) = placed_again(s, sk.id, &links, &joint, spot) {
        let (entities, mut constraints) = (with_joint(&entities, &joint, met.unwrap_or(to)), constraints.clone());
        let linked: Vec<[u32; 2]> = links.iter().filter_map(ours).collect();
        constraints.retain(|c| ours(c).is_none_or(|a| linked.contains(&a)));
        // (A link that was there already keeps its place in the list.)
        for (link, a) in links.into_iter().zip(linked) {
            match constraints.iter_mut().find(|c| ours(c) == Some(a)) {
                Some(slot) => *slot = link,
                None => constraints.push(link),
            }
        }
        if can_hold(sk, &entities, &constraints, &edits) {
            return (entities, constraints);
        }
    }
    constraints.retain(|c| ours(c).is_none());
    if !links.is_empty() {
        entities = with_joint(&entities, &joint, met.unwrap_or(spot));
    }
    (if whole(&entities, &edits) { entities } else { given }, constraints)
}

/// Has the History keep what the edit or constraint that just ran came to, in a sketch with links: every curve it
/// changed, solved, so that a replay starts from what was on screen, and what only a replay uses (see [`EDITED`] and
/// [`CONSTRAINED`]). `before` is the document until then.
pub(crate) fn record_solved(s: &mut Session, command: &str, p: &Value, before: &Document) {
    let edit = command == "set_entity";
    let id = p.get("sketch").and_then(Value::as_u64).map(ItemId).or(s.active_sketch);
    let Some(id) = id.filter(|id| !s.replaying && (edit || command == "constrain") && has_links(s, *id)) else { return };
    let (Some(old), Some(sk), Some(given)) = (before.sketch(id), s.doc.sketch(id), p.as_object()) else { return };
    let named = |k: u32| match given.get("entities").and_then(Value::as_array) {
        Some(list) => list.iter().any(|e| e.get(0).and_then(Value::as_f64).is_some_and(|n| n as u32 == k)),
        None => given.get("entity").and_then(Value::as_f64).is_some_and(|n| n as u32 == k),
    };
    let curves = || (0..).zip(old.entities.iter().zip(&sk.entities));
    let (was, now): (Vec<_>, Vec<_>) = curves().filter(|(k, (a, b))| a != b || named(*k)).map(|(k, (a, b))| ((k, a), (k, b))).unzip();
    // (What `set_entity` takes: not too many, and no line that the solver left without a length.)
    if now.is_empty() || now.len() > 10_000 || !now.iter().all(|(_, e)| sound(e)) {
        return;
    }
    let holds = s.log_params.as_ref().and_then(|p| p.get("holds")).filter(|_| !edit).cloned();
    let mut params = given.clone();
    params.retain(|k, _| !EDITED.contains(&k.as_str()) && !CONSTRAINED.contains(&k.as_str()));
    params.insert("was".into(), json!(was));
    if !edit {
        params.insert("to".into(), json!(now));
        if let Some(holds) = holds {
            params.insert("holds".into(), holds);
        }
        s.log_params = Some(Value::Object(params));
        return;
    }
    let near = near(&sk.entities);
    let mut joins: Vec<[u32; 4]> = Vec::new();
    for ((k, was), (_, now)) in was.iter().zip(&now).filter(|(_, (_, e))| matches!(e, SketchEntity::Line { .. } | SketchEntity::Arc { .. }))
    {
        for (index, (_, to)) in (0..2).zip(points(was).into_iter().zip(points(now))).filter(|(_, (a, b))| a.distance(*b) >= 1e-6) {
            let met =
                curves().filter(|(other, (_, e))| other != k && !matches!(e, SketchEntity::Text { .. })).find_map(|(other, (a, b))| {
                    let stayed = |(p, q): (DVec2, DVec2)| p.distance(q) < 1e-6 && q.distance(to) <= near;
                    Some([*k, index, other, points(a).into_iter().zip(points(b)).position(stayed)? as u32])
                });
            joins.extend(met);
        }
    }
    let sizes: Vec<&Constraint> = sk.constraints.iter().filter(|c| old.constraints.iter().any(|o| alike(o, c) && o != *c)).collect();
    params.retain(|k, _| !["entity", "value"].contains(&k.as_str()));
    params.insert("entities".into(), json!(now));
    params.insert("sizes".into(), json!(sizes));
    if !joins.is_empty() {
        params.insert("joins".into(), json!(joins));
    }
    if let Some(end) = parsed(given.get("hold")) {
        let joint = joint(&sk.entities, end);
        let ours = |c: &&Constraint| body_link(c).is_some_and(|(a, _)| joint.contains(&a));
        params.insert("holds".into(), json!(sk.constraints.iter().filter(ours).collect::<Vec<_>>()));
    }
    s.log_params = Some(Value::Object(params));
}

/// The parameters of a deletion that only a replay uses: the point whose link was deleted, or the place of the deleted
/// constraint among those that aren't links to a body, and that constraint.
const DELETED: [&str; 4] = ["link", "plain", "was", "holds"];

/// Whether two constraints are the same kind on the same elements, whatever their sizes and wherever the origin lies.
fn alike(a: &Constraint, b: &Constraint) -> bool {
    let same = |(a, b): (&Element, &Element)| a == b || matches!((a, b), (Element::Origin { .. }, Element::Origin { .. }));
    std::mem::discriminant(a) == std::mem::discriminant(b) && a.elements().iter().zip(&b.elements()).all(same)
}

/// The same constraint as `was` on the same body edges, whatever shape they have now.
fn same_link(c: &Constraint, was: &Constraint) -> bool {
    let same = |(x, y): (&Element, &Element)| match (x, y) {
        (Element::BodyEdge { body, edge, .. }, Element::BodyEdge { body: b, edge: e, .. }) => (body, edge) == (b, e),
        _ => x == y,
    };
    let (ours, theirs) = (c.elements(), was.elements());
    std::mem::discriminant(c) == std::mem::discriminant(was) && ours.len() == theirs.len() && ours.iter().zip(&theirs).all(same)
}

/// Which of the sketch's constraints to delete: the one at `index`, and in a replay the one that was there when the links
/// before it may have let go meanwhile (`None` when it's gone itself).
pub(crate) fn to_delete(s: &mut Session, p: &Params, sketch: ItemId, index: f64) -> Result<Option<usize>> {
    let [link, plain, was, holds] = DELETED.map(|k| p.raw(k));
    let no_sketch = || EngineError::BadParams(format!("no sketch {}", sketch.0));
    let constraints = &s.doc.sketch(sketch).ok_or_else(no_sketch)?.constraints;
    let mut plain_ones = constraints.iter().enumerate().filter(|(_, c)| !c.on_body());
    if s.replaying {
        if let Some([a, b]) = parsed::<[Element; 2]>(holds) {
            let Some(b) = now(s, sketch, b) else { return Ok(None) };
            return Ok(constraints.iter().position(|c| matches!(*c, Constraint::PointDistance { a: x, b: y, .. } if (x, y) == (a, b))));
        }
        if let Some(end) = parsed::<[u32; 2]>(link) {
            return Ok(constraints.iter().position(|c| body_link(c).is_some_and(|(a, _)| a == end)));
        }
        // A constraint to a body edge made with the chips: the same kind, between the same elements, wherever the edge is now.
        if plain.is_none()
            && let Some(was) = parsed::<Constraint>(was)
        {
            return Ok(constraints.iter().position(|c| same_link(c, &was)));
        }
        if let Some(place) = parsed::<usize>(plain) {
            let there = plain_ones.clone().nth(place);
            match parsed::<Constraint>(was) {
                // A curve whose links let go can have lost other constraints too.
                Some(was) => {
                    let found = there.filter(|(_, c)| alike(c, &was)).or_else(|| plain_ones.find(|(_, c)| alike(c, &was)));
                    return Ok(found.map(|(i, _)| i));
                }
                None if there.is_some() => return Ok(there.map(|(i, _)| i)),
                None => {}
            }
        }
    }
    let at = (index >= 0.0).then_some(index as usize);
    let Some((at, deleted)) = at.and_then(|at| Some((at, constraints.get(at)?))) else {
        return Err(EngineError::BadParams(format!("no constraint {index}")));
    };
    if !s.replaying {
        let mut new = Map::new();
        if has_links(s, sketch) {
            if let Some((end, _)) = body_link(deleted) {
                new.insert("link".into(), json!(end));
            } else if let Constraint::PointDistance { a, b: b @ Element::BodyEdge { .. }, .. } = *deleted {
                new.insert("holds".into(), json!([a, b]));
            } else if deleted.on_body() {
                new.insert("was".into(), json!(deleted));
            } else {
                new.insert("plain".into(), json!(plain_ones.filter(|(i, _)| *i < at).count()));
                new.insert("was".into(), json!(deleted));
            }
        }
        log(s, p, &DELETED, new);
    }
    Ok(Some(at))
}
