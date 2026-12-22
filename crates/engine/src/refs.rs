//! Faces and edges that history steps point at. The kernel numbers a body's faces and edges afresh after every
//! change, so a step that says "edge 11" can find a different edge once an earlier step is edited, deleted or
//! suppressed. Each step therefore also keeps what its faces and edges looked like when it ran (kind, direction,
//! where they sit in the body's bounding box, size), and a replay points it at the ones that look most alike.
//!
//! The edges a sketch's links hold ends on are matched more strictly, by the faces beside them: a link that can't be
//! sure of its edge lets go rather than move to another one.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use glam::DVec3;
use serde_json::Value;
use shapecraft_doc::{Body, EdgeSides, ItemId, LogEntry, Pick, TopoRef};
use shapecraft_kernel::{EdgeCurve, SubShape};

use crate::Session;

/// Calls `f` with every face or edge number in `v`: `"face"`, `"faces"`, `"edge"` or `"edges"` next to a `"body"`.
fn walk(v: &mut Value, f: &mut impl FnMut(ItemId, bool, &mut Value)) {
    match v {
        Value::Object(m) => {
            if let Some(body) = m.get("body").and_then(Value::as_u64).map(ItemId) {
                for (key, edge) in [("face", false), ("faces", false), ("edge", true), ("edges", true)] {
                    match m.get_mut(key) {
                        Some(Value::Array(list)) => list.iter_mut().filter(|n| n.is_u64()).for_each(|n| f(body, edge, n)),
                        Some(n) if n.is_u64() => f(body, edge, n),
                        _ => {}
                    }
                }
            }
            for (_, child) in m.iter_mut() {
                walk(child, f);
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|c| walk(c, f)),
        _ => {}
    }
}

/// The faces and edges a command names, in its parameters and the selection: body, whether it's an edge, and number.
/// None when there are too many to follow.
pub(crate) fn named(params: &Value, selection: &[Pick]) -> Vec<(ItemId, bool, u32)> {
    let mut picked: Vec<(ItemId, bool, u32)> = Vec::new();
    let mut add = |body: ItemId, edge: bool, n: u32| {
        if !picked.contains(&(body, edge, n)) {
            picked.push((body, edge, n));
        }
    };
    walk(&mut params.clone(), &mut |body, edge, n| {
        if let Some(n) = n.as_u64().and_then(|n| u32::try_from(n).ok()) {
            add(body, edge, n);
        }
    });
    for p in selection {
        match *p {
            Pick::Face { body, face } => add(body, false, face),
            Pick::Edge { body, edge } => add(body, true, edge),
            _ => {}
        }
    }
    // Hundreds of edges ("fillet every edge") would make each replay slow for little gain.
    if picked.len() > 64 { Vec::new() } else { picked }
}

impl Session {
    /// What a face looks like now, to find it with [`Session::face_now`] once the model has changed.
    pub fn face_look(&self, body: ItemId, face: u32) -> Option<TopoRef> {
        look(self, self.doc.body(body)?, false, face)
    }

    /// The number of the face that looks most like `was`, as a history step finds its faces again.
    pub fn face_now(&self, was: &TopoRef) -> Option<u32> {
        find(self, was).map(|r| r.index)
    }
}

/// The faces and edges a command is about to use (its parameters and the selection), as they look now.
pub(crate) fn collect(s: &Session, params: &Value, selection: &[Pick]) -> Vec<TopoRef> {
    named(params, selection).into_iter().filter_map(|(body, edge, n)| look(s, s.doc.body(body)?, edge, n)).collect()
}

/// After an edit changed what a logged command names: what it no longer names isn't followed any more, and what is new
/// is, as it looks in `s`, the model from before its step. One it named already stays what it was, even if it can't be
/// found now and another has its number. The edges of its sketch links stay as they are.
pub(crate) fn follow_edit(s: &Session, e: &mut LogEntry) {
    let holds = e.params.get_mut("holds").map(Value::take);
    let named = named(&e.params, &e.selection);
    e.refs.retain(|r| r.sides.is_some() || named.contains(&(r.body, r.edge, r.index)));
    for (body, edge, n) in named {
        let known = e.refs.iter().any(|r| r.sides.is_none() && (r.body, r.edge, r.index) == (body, edge, n));
        if !known && let Some(new) = s.doc.body(body).and_then(|b| look(s, b, edge, n)) {
            e.refs.push(new);
        }
    }
    if let (Some(holds), Some(slot)) = (holds, e.params.get_mut("holds")) {
        *slot = holds;
    }
}

/// The body edges that a command's recorded sketch constraints (`holds`) name, as they look in `bodies`, with the faces
/// beside them.
pub(crate) fn of_links(s: &Session, bodies: &[Body], holds: &Value) -> Vec<TopoRef> {
    let edge_ref = |(id, edge): (ItemId, u32)| {
        let b = bodies.iter().find(|b| b.id == id)?;
        let faces: Option<Vec<TopoRef>> = beside(b, edge)?.into_iter().filter(|f| *f != u32::MAX).map(|f| look(s, b, false, f)).collect();
        sided(b, look(s, b, true, edge)?, faces?)
    };
    edges_in(holds).into_iter().filter_map(edge_ref).collect()
}

/// Every body edge named in `holds`.
fn edges_in(holds: &Value) -> BTreeSet<(ItemId, u32)> {
    let mut out = BTreeSet::new();
    walk(&mut holds.clone(), &mut |body, edge, n| {
        if let Some(n) = n.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|_| edge) {
            out.insert((body, n));
        }
    });
    out
}

/// The two faces beside an edge, lower number first (`u32::MAX` for the one a sheet's border lacks). `None` when it has
/// no face, or the same one on both sides.
pub(crate) fn beside(b: &Body, edge: u32) -> Option<[u32; 2]> {
    let k = b.mesh.edge_ids.iter().position(|e| *e == edge)?;
    b.mesh.edge_faces.get(k).copied().and_then(face_pair)
}

fn face_pair([f, g]: [u32; 2]) -> Option<[u32; 2]> {
    (f != g).then_some([f.min(g), f.max(g)])
}

/// The edges between these faces, or bordering the only one.
fn shared_by(b: &Body, faces: &[TopoRef]) -> Option<Vec<u32>> {
    let pair = match faces {
        [f] => face_pair([f.index, u32::MAX])?,
        [f, g] => face_pair([f.index, g.index])?,
        _ => return None,
    };
    Some(b.mesh.edge_faces.iter().zip(&b.mesh.edge_ids).filter(|(f, _)| face_pair(**f) == Some(pair)).map(|(_, e)| *e).collect())
}

/// `edge` with the `faces` beside it and how many edges could be taken for it.
fn sided(b: &Body, edge: TopoRef, faces: Vec<TopoRef>) -> Option<TopoRef> {
    let shared = u32::try_from(shared_by(b, &faces)?.len()).ok()?;
    let at = b.mesh.edge_ids.iter().position(|e| *e == edge.index)?;
    let line = b.mesh.edges.get(at)?;
    let own = direction(line);
    let alike = |line: &&Vec<[f32; 3]>| match (own, direction(line)) {
        (Some(d), Some(e)) => d.cross(e).length() < 1e-3,
        (None, None) => true,
        _ => false,
    };
    let alike = u32::try_from(b.mesh.edges.iter().filter(alike).count()).ok()?;
    let looped = b.mesh.edges.iter().enumerate().any(|(k, other)| k != at && same_ends(line, other));
    Some(TopoRef { sides: Some(Box::new(EdgeSides { faces, shared, alike, looped })), ..edge })
}

fn mesh_point(p: &[f32; 3]) -> DVec3 {
    DVec3::from(p.map(f64::from))
}

/// Whether two edges' polylines meet at both ends, which are apart.
fn same_ends(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
    let ends = |l: &[[f32; 3]]| Some((mesh_point(l.first()?), mesh_point(l.last()?)));
    let near = |p: DVec3, q: DVec3| p.distance(q) < 1e-3 + 1e-6 * p.length();
    match (ends(a), ends(b)) {
        (Some((a, b)), Some((p, q))) => !near(a, b) && ((near(a, p) && near(b, q)) || (near(a, q) && near(b, p))),
        _ => false,
    }
}

/// The edges that met another one at both ends when their links were made (see [`EdgeSides::looped`]).
pub(crate) fn looped(refs: &[TopoRef]) -> BTreeSet<(ItemId, u32)> {
    refs.iter().filter(|r| r.sides.as_ref().is_some_and(|s| s.looped)).map(|r| (r.body, r.index)).collect()
}

/// The direction of an edge's polyline, `None` when it's curved.
fn direction(line: &[[f32; 3]]) -> Option<DVec3> {
    let start = mesh_point(line.first()?);
    let dir = (mesh_point(line.last()?) - start).try_normalize()?;
    let on = |p: DVec3| (p - start).reject_from_normalized(dir).length() < 1e-3 + 1e-6 * p.length();
    line.iter().map(mesh_point).all(on).then_some(dir)
}

/// What face or edge `index` of `body` looks like.
fn look(s: &Session, body: &Body, edge: bool, index: u32) -> Option<TopoRef> {
    let shape = &body.shape;
    let bb = s.kernel.bounds(shape).ok()?;
    let sub = if edge { SubShape::Edge(index) } else { SubShape::Face(index) };
    let (size, center) = s.kernel.measure(shape, sub).ok()?;
    let ext = (bb.max - bb.min).max(DVec3::splat(1e-9));
    let rel = (center - bb.min) / ext;
    let (kind, dir) = if edge {
        match s.kernel.edge_curve(shape, index).ok()? {
            EdgeCurve::Line { a, b } => ("line", Some((b - a).normalize_or_zero())),
            EdgeCurve::Circle { normal, .. } => ("circle", Some(normal.normalize_or_zero())),
            EdgeCurve::Arc { a, mid, b } => ("arc", Some((mid - a).cross(b - a).normalize_or_zero())),
            EdgeCurve::Other { .. } => ("curve", None),
        }
    } else {
        match s.kernel.face_plane(shape, index).ok().flatten() {
            Some(fp) => ("plane", Some(fp.normal.normalize_or_zero())),
            None => match s.kernel.axis_of(shape, SubShape::Face(index)).ok().flatten() {
                Some(ax) => ("round", Some(ax.dir.normalize_or_zero())),
                None => ("curved", None),
            },
        }
    };
    Some(TopoRef {
        body: body.id,
        edge,
        index,
        kind: kind.into(),
        center: center.to_array(),
        rel: rel.to_array(),
        dir: dir.map(|d| d.to_array()),
        size,
        sides: None,
    })
}

/// How unlike two faces or edges are: 0 for the same, about 1 for "the same kind and direction, but elsewhere",
/// 10 or more for a different kind or direction.
fn unlike(a: &TopoRef, b: &TopoRef) -> f64 {
    let mut d = 0.0;
    if a.kind != b.kind {
        d += 10.0;
    }
    match (a.dir, b.dir) {
        (Some(x), Some(y)) => {
            let dot = DVec3::from(x).dot(DVec3::from(y));
            // A flat face's normal says which side it faces; lines and axes run either way.
            let dot = if a.kind == "plane" { dot } else { dot.abs() };
            d += (1.0 - dot) * 20.0;
        }
        (None, None) => {}
        _ => d += 5.0,
    }
    d += DVec3::from(a.rel).distance(DVec3::from(b.rel));
    d += DVec3::from(a.center).distance(DVec3::from(b.center)) * 0.01;
    if a.size > 0.0 && b.size > 0.0 {
        d += (a.size / b.size).ln().abs() * 0.1;
    }
    d
}

/// The face or edge of the body as it is now that looks most like `r`.
fn find(s: &Session, r: &TopoRef) -> Option<TopoRef> {
    let body = s.doc.body(r.body)?;
    let shape = &body.shape;
    let count = if r.edge { s.kernel.edge_count(shape).ok()? } else { s.kernel.face_count(shape).ok()? };
    if r.index < count
        && let Some(same) = look(s, body, r.edge, r.index)
        && unlike(r, &same) < 1e-3
    {
        return Some(same);
    }
    (0..count.min(5000))
        .filter_map(|i| look(s, body, r.edge, i))
        .map(|c| (unlike(r, &c) + if c.index == r.index { 0.0 } else { 1e-6 }, c))
        .filter(|(d, _)| *d < 10.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c)
}

/// Whether two faces look the same way: the same kind with the same normal or axis.
fn same_way(a: &TopoRef, b: &TopoRef) -> bool {
    const SAME: f64 = 1.0 - 1e-6;
    a.kind == b.kind
        && match (a.dir, b.dir) {
            (Some(x), Some(y)) => {
                let dot = DVec3::from(x).dot(DVec3::from(y));
                if a.kind == "plane" { dot > SAME } else { dot.abs() > SAME }
            }
            (None, None) => true,
            _ => false,
        }
}

/// Whether `now` may not be the face `was` recorded after all, when the edge beside it has moved.
fn doubtful(s: &Session, b: &Body, was: &TopoRef, now: &TopoRef) -> bool {
    // The kernel keeps a body's numbers when it's turned: if the face with the old number still has its kind and size,
    // that may be the one, and `now` only took its place. Which way it looks doesn't tell: a hole turned about its own
    // direction still looks the same way.
    let turned = |old: TopoRef| old.kind == was.kind && (old.size - was.size).abs() <= 1e-6 * was.size;
    if now.index != was.index && look(s, b, false, was.index).is_some_and(turned) {
        return true;
    }
    // At the same place in the body's box it's the same face, whatever else looks like it.
    if DVec3::from(now.rel).distance(DVec3::from(was.rel)) < 1e-6 {
        return false;
    }
    let about = |size: f64, of: f64| (size - of).abs() <= 0.2 * of;
    let rival = |f: TopoRef| same_way(&f, now) && (about(f.size, was.size) || about(f.size, now.size));
    let count = s.kernel.face_count(&b.shape).unwrap_or(u32::MAX);
    // (`find` doesn't look further than that either.)
    count > 5000 || (0..count).filter(|i| *i != now.index).filter_map(|i| look(s, b, false, i)).any(rival)
}

/// The edge `r` was recorded for, in the body as it is now: between the same two faces, as many of them as there were.
/// Unless it's where it was, there are also as many edges that run its way, and no doubt about its faces. `None` when
/// it isn't certain.
fn find_linked(s: &Session, r: &TopoRef) -> Option<TopoRef> {
    let sides = r.sides.as_deref()?;
    let b = s.doc.body(r.body)?;
    let faces: Vec<TopoRef> = sides.faces.iter().map(|f| find(s, f)).collect::<Option<_>>()?;
    let edge = shared_by(b, &faces)?
        .into_iter()
        .filter_map(|e| look(s, b, true, e))
        .filter(|e| e.kind == r.kind)
        .map(|e| (unlike(r, &e), e))
        .filter(|(d, _)| *d < 10.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, e)| e)?;
    let mut found = sided(b, edge, faces)?;
    let now = found.sides.as_deref_mut()?;
    now.looped = sides.looped;
    // A cut can leave a face that passes for one of the two: a notch's back wall for the side it was cut into.
    let unmoved = DVec3::from(r.center).distance(DVec3::from(found.center)) < 1e-5 && (r.size - found.size).abs() < 1e-5;
    let certain = || now.alike == sides.alike && !sides.faces.iter().zip(&now.faces).any(|(was, now)| doubtful(s, b, was, now));
    (now.shared == sides.shared && (unmoved || certain())).then_some(found)
}

/// [`remap`] for the edges that `holds` names. An edge that can't be found keeps its number, so its link comes back when
/// the edge does, unless that's now the number of another one here: then it gets one that no edge has.
fn remap_links(s: &Session, refs: &mut [TopoRef], holds: &mut Value) -> BTreeSet<(ItemId, u32)> {
    let mut found: BTreeMap<(ItemId, u32), (Option<usize>, Option<TopoRef>)> = BTreeMap::new();
    for key in edges_in(holds) {
        let at = refs.iter().position(|r| r.sides.is_some() && (r.body, r.index) == key);
        let now = at.and_then(|i| refs.get(i)).and_then(|r| find_linked(s, r));
        found.insert(key, (at, now));
    }
    // Two edges that now look like the same one: there's no telling which of them it is.
    let mut uses: BTreeMap<(ItemId, u32), u32> = BTreeMap::new();
    for (_, now) in found.values() {
        if let Some(now) = now {
            *uses.entry((now.body, now.index)).or_default() += 1;
        }
    }
    let mut taken: BTreeSet<(ItemId, u32)> = uses.keys().copied().collect();
    let (mut lost, mut moved) = (BTreeSet::new(), BTreeMap::new());
    for ((body, n), (at, now)) in found {
        let slot = at.and_then(|i| refs.get_mut(i));
        let to = match now.filter(|e| uses.get(&(body, e.index)) == Some(&1)) {
            Some(edge) => {
                let to = edge.index;
                if let Some(slot) = slot {
                    *slot = edge;
                }
                to
            }
            None => {
                let free = std::iter::once(n).chain((0..u32::MAX).rev()).find(|k| !taken.contains(&(body, *k))).unwrap_or(n);
                taken.insert((body, free));
                lost.insert((body, free));
                if let Some(slot) = slot {
                    slot.index = free;
                }
                free
            }
        };
        moved.insert((body, n), to);
    }
    walk(holds, &mut |body, edge, n| {
        if let Some(to) = n.as_u64().and_then(|i| u32::try_from(i).ok()).filter(|_| edge).and_then(|i| moved.get(&(body, i))) {
            *n = Value::from(*to);
        }
    });
    lost
}

/// Points a logged command at the faces and edges that look like the ones it used, in the model as it is now (a
/// replay, just before the command runs again), and remembers them as they look now. Returns the edges of its sketch
/// links that can't be found for certain.
pub(crate) fn remap(s: &Session, e: &mut LogEntry) -> BTreeSet<(ItemId, u32)> {
    let Some(mut holds) = e.params.get_mut("holds").map(Value::take) else {
        remap_picks(s, e);
        return BTreeSet::new();
    };
    // (With the links out of the way: what the command's other picks find is no match for them.)
    remap_picks(s, e);
    let lost = remap_links(s, &mut e.refs, &mut holds);
    if let Some(slot) = e.params.get_mut("holds") {
        *slot = holds;
    }
    lost
}

/// [`remap`] for everything but the sketch links.
fn remap_picks(s: &Session, e: &mut LogEntry) {
    if e.refs.iter().all(|r| r.sides.is_some()) {
        return;
    }
    let mut moved: HashMap<(ItemId, bool, u32), u32> = HashMap::new();
    let mut now = Vec::with_capacity(e.refs.len());
    for r in &e.refs {
        if r.sides.is_some() {
            now.push(r.clone());
            continue;
        }
        match find(s, r) {
            Some(found) => {
                if found.index != r.index {
                    moved.insert((r.body, r.edge, r.index), found.index);
                }
                now.push(found);
            }
            None => now.push(r.clone()),
        }
    }
    e.refs = now;
    if moved.is_empty() {
        return;
    }
    walk(&mut e.params, &mut |body, edge, n| {
        if let Some(to) = n.as_u64().and_then(|i| u32::try_from(i).ok()).and_then(|i| moved.get(&(body, edge, i))) {
            *n = Value::from(*to);
        }
    });
    for p in &mut e.selection {
        match p {
            Pick::Face { body, face } => *face = moved.get(&(*body, false, *face)).copied().unwrap_or(*face),
            Pick::Edge { body, edge } => *edge = moved.get(&(*body, true, *edge)).copied().unwrap_or(*edge),
            _ => {}
        }
    }
}
