//! Where a point drawn on a sketch links to the edges of the bodies around it: an end drawn on an edge slides along it,
//! on its middle stays there, on a corner is held there. A replay draws the curve again from what was recorded about its
//! links, at the edges as they are then.

use std::collections::BTreeSet;

use glam::{DVec2, DVec3};
use serde_json::{Value, json};
use shapecraft_doc::constraints::{error, placed, points, residuals, solve, with_point};
use shapecraft_doc::sketch_ops::lies_on;
use shapecraft_doc::{Body, Constraint, EdgeShape, Element, ItemId, Sketch, SketchEntity, SketchPlane, circle_through};

use crate::cmd::{body_edge_entities, edge_entity, edge_on_plane};
use crate::{EngineError, Params, Result, Session, refs};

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
/// edge which the body has at the sketch's own step and still has in the same place after every step.
pub(crate) fn link_at(s: &Session, sketch: ItemId, a: Element, at: DVec2) -> Option<(Constraint, DVec2)> {
    let sk = s.doc.sketch(sketch)?;
    let world = sk.plane.to_world(at);
    let reach = reach(world);
    let bodies = s.bodies_at_sketch()?;
    let own = bodies.iter().find(|b| Some(b.id) == sk.on_body);
    let others = bodies.iter().filter(|b| Some(b.id) != sk.on_body);
    let near = |b: &Body| edges_of(s, b, &sk.plane, Some((world, reach)));
    own.into_iter().chain(others).find_map(|b| {
        let shown: Option<Vec<EdgeShape>> = s
            .editing_past()
            .then(|| s.doc.body(b.id).map(near).unwrap_or_default().iter().filter_map(|e| EdgeShape::of(&e.curve)).collect());
        let touching: Vec<_> = near(b)
            .into_iter()
            // (A replay finds an edge again by the faces beside it.)
            .filter(|e| refs::beside(b, e.edge).is_some())
            .filter_map(|e| {
                let shape = EdgeShape::of(&e.curve).filter(|e| shown.as_ref().is_none_or(|all| all.iter().any(|o| same_place(e, o))))?;
                let nearest = nearest_on(&shape.entity(), at)?;
                (nearest.distance(at) <= reach).then_some((e.edge, shape, nearest))
            })
            .collect();
        link_on(b.id, &touching, a, at, reach)
    })
}

/// The link among the edges of body `body` that the point touches: a corner, else a middle, else anywhere along.
fn link_on(body: ItemId, touching: &[(u32, EdgeShape, DVec2)], a: Element, at: DVec2, reach: f64) -> Option<(Constraint, DVec2)> {
    for (i, (first, shape, _)) in touching.iter().enumerate() {
        let Some(corner) = ends(shape).into_iter().find(|p| p.distance(at) <= reach) else { continue };
        let second = touching[i + 1..].iter().find(|(_, other, _)| ends(other).iter().any(|p| p.distance(corner) <= reach));
        let (Some((second, ..)), Some(Element::Origin { u, v })) = (second, Element::origin_at(corner)) else { continue };
        let edges = [*first.min(second), *first.max(second)];
        // `u` and `v` are the corner in nanometres, as `Element::BodyCorner` keeps it.
        return Some((Constraint::Coincident { a, b: Element::BodyCorner { body, edges, u, v } }, spot(u, v)));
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
    if !sk.constraints.iter().any(Constraint::on_body) {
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

/// What [`record`] kept about the curve being drawn again, if it fits the sketch as it is now: the curve gets the same
/// number and its constraints point at curves that are there. A live call ignores the keys, and they aren't logged.
pub(crate) fn recorded(s: &mut Session, p: &Params, sketch: ItemId, drawn: &SketchEntity) -> Option<(Vec<Constraint>, Vec<[u32; 3]>)> {
    let [entity, holds, joins] = KEYS.map(|k| p.raw(k));
    if !s.replaying {
        if [entity, holds, joins].iter().any(Option::is_some)
            && let Some(mut given) = p.all().as_object().cloned()
        {
            given.retain(|k, _| !KEYS.contains(&k.as_str()));
            s.log_params = Some(Value::Object(given));
        }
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
    let shape = |body, edge| {
        if s.links_off || s.lost_links.contains(&(body, edge)) {
            return None;
        }
        EdgeShape::of(body_edge_entities(s, sketch, &[(body, edge)]).ok()?.first()?)
    };
    match el {
        Element::Origin { .. } => Element::origin_at(plane.to_local(DVec3::ZERO)),
        Element::BodyEdge { body, edge, .. } => Some(Element::BodyEdge { body, edge, shape: shape(body, edge)? }),
        Element::BodyCorner { body, edges, u, v } => {
            let (first, second) = (ends(&shape(body, edges[0])?), ends(&shape(body, edges[1])?));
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
            Some(Element::BodyCorner { body, edges, u, v })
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
            let turn = DVec2::new(old.dot(new), old.perp_dot(new)) / old.length_squared();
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
    let moved = with_ends(&was, if s.links_off { from } else { to });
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
    if error(&entities, &at.holds) <= size * 1e-9 {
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
