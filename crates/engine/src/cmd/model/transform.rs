//! Moving and copying: move, rotate, scale, align, mirror and patterns, for bodies, construction planes and sketch
//! curves.

use std::collections::{HashMap, HashSet};

use glam::{DAffine2, DVec2, DVec3};
use serde_json::{Value, json};
use shapecraft_doc::{Constraint, ItemId, Pick, SketchEntity, SketchPlane};
use shapecraft_kernel::{Axis, BoolOp, Shape, SubShape};

use super::add_body;
use super::extrude::{boolean_targets, explicit_targets};
use super::faces::{FaceFeature, face_feature, face_target, shift_faces, turn_edge};
use super::sweep::topo_axis;
use super::{
    Moved, add_moved, add_moved_copy, body_bounds, body_box, face_frame, no_meshes, put_moved, reflection, rotation, scaling,
    selected_bodies, set_body_shape, target_bodies, translation,
};
use crate::{EngineError, Params, Result, Session};

/// Selected bodies, construction planes and pictures: what Move/Rotate moves.
fn selected_movables(s: &Session) -> Vec<ItemId> {
    let mut out = selected_bodies(s);
    for p in &s.selection {
        if let Pick::Plane { plane: id } | Pick::Image { image: id } = *p
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    out
}

/// Moves a construction plane or a picture by `f`, or adds a moved copy (returned).
fn xform_plane(s: &mut Session, id: ItemId, copy: bool, mut f: impl FnMut(SketchPlane) -> SketchPlane) -> Result<Option<ItemId>> {
    if let Some(im) = s.doc.image(id) {
        let moved = f(im.plane);
        if !(moved.origin.is_finite() && moved.x.is_finite() && moved.y.is_finite()) {
            return Err(EngineError::BadParams("that move isn't finite".into()));
        }
        if copy {
            let mut c = im.clone();
            c.id = s.doc.alloc_id();
            c.plane = moved;
            let new = c.id;
            s.doc.images.push(c);
            return Ok(Some(new));
        }
        if let Some(im) = s.doc.images.iter_mut().find(|i| i.id == id) {
            im.plane = moved;
        }
        return Ok(None);
    }
    let (plane, size) =
        s.doc.plane(id).map(|p| (p.plane, p.size)).ok_or_else(|| EngineError::BadParams(format!("no body or plane {}", id.0)))?;
    let moved = f(plane);
    if !(moved.origin.is_finite() && moved.x.is_finite() && moved.y.is_finite()) {
        return Err(EngineError::BadParams("that move isn't finite".into()));
    }
    if copy {
        return crate::cmd::construct::add_plane(s, moved, size).map(Some);
    }
    if let Some(p) = s.doc.plane_mut(id) {
        p.plane = moved;
    }
    Ok(None)
}

/// How an item is selected as a whole.
fn item_pick(s: &Session, id: ItemId) -> Pick {
    if s.doc.plane(id).is_some() {
        Pick::Plane { plane: id }
    } else if s.doc.image(id).is_some() {
        Pick::Image { image: id }
    } else if s.doc.sketch(id).is_some() {
        Pick::Sketch { sketch: id }
    } else {
        Pick::Body { body: id }
    }
}

/// The selected curves of one sketch, when no bodies, faces or edges are given or selected (sketch-mode Move, Mirror,
/// Pattern).
fn selected_entities(s: &Session, p: &Params) -> Option<(ItemId, Vec<u32>)> {
    if p.has("items") || p.has("faces") || p.has("edges") || s.selection.iter().any(|pk| pk.body().is_some()) {
        return None;
    }
    let mut sketch = None;
    let mut ents = Vec::new();
    for pk in &s.selection {
        match *pk {
            Pick::SketchEntity { sketch: sk, entity } if sketch.is_none_or(|x| x == sk) => {
                sketch = Some(sk);
                ents.push(entity);
            }
            // A whole sketch (picked in Items) stands for all its curves.
            Pick::Sketch { sketch: sk } if sketch.is_none_or(|x| x == sk) => {
                sketch = Some(sk);
                for e in 0..s.doc.sketch(sk).map_or(0, |k| k.entities.len() as u32) {
                    if !ents.contains(&e) {
                        ents.push(e);
                    }
                }
            }
            // A selected region stands for the curves around it.
            Pick::Region { sketch: sk, region } if sketch.is_none_or(|x| x == sk) => {
                sketch = Some(sk);
                for e in s.doc.sketch(sk).map(|k| k.region_entities(region)).unwrap_or_default() {
                    if !ents.contains(&e) {
                        ents.push(e);
                    }
                }
            }
            _ => {}
        }
    }
    Some((sketch?, ents)).filter(|(_, e)| !e.is_empty())
}

/// A turn about a world axis, as a map in the sketch's coordinates (the axis must be along its normal).
fn sketch_rotation(plane: &SketchPlane, axis: Axis, degrees: f64) -> Result<DAffine2> {
    let n = plane.normal();
    let dir = axis.dir.try_normalize().ok_or_else(|| EngineError::BadParams("axis must not be zero".into()))?;
    if dir.cross(n).length() > 1e-6 {
        return Err(EngineError::NotAvailable("sketch curves turn only around the sketch's normal".into()));
    }
    let a = degrees.to_radians() * dir.dot(n).signum();
    let c = plane.to_local(axis.origin);
    Ok(DAffine2::from_translation(c) * DAffine2::from_angle(a) * DAffine2::from_translation(-c))
}

/// Moves the curves (`maps` has one entry, `copy` false) or adds a moved copy per map.
/// `linked` (patterns): the copies stay tied to the source curves and follow their changes.
fn sketch_xform(s: &mut Session, (sketch, ents): (ItemId, Vec<u32>), maps: &[DAffine2], copy: bool, linked: bool) -> Result<Value> {
    let sk = s.doc.sketch_mut(sketch).ok_or_else(|| EngineError::BadParams(format!("no sketch {}", sketch.0)))?;
    if ents.iter().any(|i| *i as usize >= sk.entities.len()) {
        return Err(EngineError::BadParams("no such sketch curve".into()));
    }
    if sk.entities.len() + ents.len() * maps.len() * 4 > 100_000 {
        return Err(EngineError::BadParams("sketch is full".into()));
    }
    let mut picked = Vec::new();
    if copy {
        let mut copies = Vec::new();
        for m in maps {
            for &i in &ents {
                let made = shapecraft_doc::sketch_ops::transform(&sk.entities[i as usize], *m);
                copies.push((sk.entities.len() as u32..(sk.entities.len() + made.len()) as u32).collect());
                sk.entities.extend(made);
            }
        }
        if linked {
            sk.patterns.push(shapecraft_doc::SketchPattern {
                source: ents.clone(),
                maps: maps.iter().map(|m| m.to_cols_array()).collect(),
                copies,
            });
        }
        picked.extend(ents.iter().copied());
    } else {
        if shapecraft_doc::constraints::point_locked_curves(&sk.constraints).iter().any(|e| ents.contains(e)) {
            return Err(EngineError::NotAvailable("Locked point can't be moved.".into()));
        }
        sk.constraints.retain(|c| {
            let moved = |e| ents.contains(e);
            match c {
                Constraint::Coincident { a, b: shapecraft_doc::Element::Origin { .. } } => !a.curves().iter().any(moved),
                _ => !c.on_body() || !c.entities().iter().any(moved),
            }
        });
        let m = maps.first().copied().unwrap_or(DAffine2::IDENTITY);
        let mut list = Vec::with_capacity(sk.entities.len());
        for (i, e) in sk.entities.iter().enumerate() {
            if ents.contains(&(i as u32)) {
                for piece in shapecraft_doc::sketch_ops::transform(e, m) {
                    picked.push(list.len() as u32);
                    list.push(piece);
                }
            } else {
                list.push(e.clone());
            }
        }
        sk.entities = list;
    }
    s.selection = picked.iter().map(|&entity| Pick::SketchEntity { sketch, entity }).collect();
    Ok(json!({ "sketch": sketch.0, "entities": picked }))
}

/// Curves carried off their sketch's plane (the gizmo's normal arrow, or a turn about an axis across the sketch).
/// With every curve picked the sketch's plane goes with them; otherwise they move into a new sketch on the moved
/// plane, which opens in place of the old one when that was open.
fn lift_curves(s: &mut Session, (sketch, ents): (ItemId, Vec<u32>), copy: bool, f: impl Fn(SketchPlane) -> SketchPlane) -> Result<Value> {
    let old = s.doc.sketch(sketch).cloned().ok_or_else(|| EngineError::BadParams(format!("no sketch {}", sketch.0)))?;
    let moved = f(old.plane);
    if !(moved.origin.is_finite() && moved.x.is_finite() && moved.y.is_finite()) {
        return Err(EngineError::BadParams("that move isn't finite".into()));
    }
    let n = old.entities.len();
    if ents.iter().any(|i| *i as usize >= n) {
        return Err(EngineError::BadParams("no such sketch curve".into()));
    }
    if !copy && (0..n as u32).all(|i| ents.contains(&i)) {
        if let Some(sk) = s.doc.sketch_mut(sketch) {
            sk.plane = moved;
            sk.on_body = None;
            sk.constraints.retain(|c| !c.on_body());
        }
        s.selection = ents.iter().map(|&entity| Pick::SketchEntity { sketch, entity }).collect();
        return Ok(json!({ "sketch": sketch.0, "entities": ents }));
    }
    // New numbers on each side of the split.
    let (mut lifted, mut kept) = (vec![None; n], vec![None; n]);
    let (mut a, mut b) = (0u32, 0u32);
    for i in 0..n {
        if ents.contains(&(i as u32)) {
            lifted[i] = Some(a);
            a += 1;
        } else {
            kept[i] = Some(b);
            b += 1;
        }
    }
    let side = |map: &[Option<u32>]| {
        let entities: Vec<SketchEntity> = (0..n).filter(|&i| map[i].is_some()).map(|i| old.entities[i].clone()).collect();
        let at = |e: u32| map.get(e as usize).copied().flatten();
        let constraints: Vec<Constraint> = old.constraints.iter().filter_map(|c| c.remapped(&at)).collect();
        let construction = old.construction.iter().filter_map(|&e| at(e)).collect();
        let starts: Vec<shapecraft_doc::Element> = old.starts.iter().filter_map(|e| e.remapped(&at)).collect();
        (entities, constraints, construction, starts)
    };
    let id = s.doc.alloc_id();
    let name = s.doc.next_sketch_name();
    let mut new = shapecraft_doc::Sketch::new(id, name.clone(), moved, None);
    let (entities, constraints, construction, starts) = side(&lifted);
    new.entities = entities;
    new.starts = starts;
    // The origin stays behind on the old plane.
    new.constraints = constraints
        .into_iter()
        .filter(|c| !c.on_body() && !c.elements().iter().any(|e| matches!(e, shapecraft_doc::Element::Origin { .. })))
        .collect();
    new.construction = construction;
    new.drop_broken();
    // Copy: the curves stay where they were too; only the new sketch is added.
    if copy {
        s.doc.sketches.push(new);
        if s.active_sketch == Some(sketch) {
            s.active_sketch = Some(id);
        }
        s.selection = (0..a).map(|entity| Pick::SketchEntity { sketch: id, entity }).collect();
        return Ok(json!({ "sketch": id.0, "name": name, "entities": (0..a).collect::<Vec<_>>() }));
    }
    let (entities, constraints, construction, starts) = side(&kept);
    let at = |e: &u32| kept.get(*e as usize).copied().flatten();
    let patterns: Vec<shapecraft_doc::SketchPattern> = old
        .patterns
        .iter()
        .filter_map(|pt| {
            Some(shapecraft_doc::SketchPattern {
                source: pt.source.iter().map(at).collect::<Option<_>>()?,
                maps: pt.maps.clone(),
                copies: pt.copies.iter().map(|c| c.iter().map(at).collect::<Option<_>>()).collect::<Option<_>>()?,
            })
        })
        .collect();
    if let Some(sk) = s.doc.sketch_mut(sketch) {
        sk.entities = entities;
        sk.constraints = constraints;
        sk.construction = construction;
        sk.patterns = patterns;
        sk.starts = starts;
        sk.drop_broken();
    }
    s.doc.sketches.push(new);
    if s.active_sketch == Some(sketch) {
        s.active_sketch = Some(id);
    }
    s.selection = (0..a).map(|entity| Pick::SketchEntity { sketch: id, entity }).collect();
    Ok(json!({ "sketch": id.0, "name": name, "entities": (0..a).collect::<Vec<_>>() }))
}

fn sketch_plane_of(s: &Session, sketch: ItemId) -> Result<SketchPlane> {
    Ok(s.doc.sketch(sketch).ok_or_else(|| EngineError::BadParams(format!("no sketch {}", sketch.0)))?.plane)
}

/// An Unlinked Copy replayed: the copies as they were made, whatever the bodies they came from look like now.
fn thaw_copies(s: &mut Session, p: &Params) -> Result<Option<Value>> {
    if !p.has("frozen") {
        return Ok(None);
    }
    let frozen: Vec<(u64, String)> = p.parse("frozen")?;
    // How they were made no longer matters.
    for k in p.unread() {
        p.raw(&k);
    }
    let mut made = Vec::new();
    for (of, text) in frozen {
        let moved = if shapecraft_doc::Facets::is_text(&text) {
            Moved::Mesh(shapecraft_doc::Facets::from_text(&text).ok_or_else(|| EngineError::BadParams("a broken mesh copy".into()))?)
        } else {
            Moved::Exact(s.kernel.shape_from_text(&text)?)
        };
        made.push(add_moved_copy(s, ItemId(of), moved)?);
    }
    s.selection = made.iter().map(|&id| item_pick(s, id)).collect();
    Ok(Some(json!({ "copies": made.iter().map(|b| b.0).collect::<Vec<_>>() })))
}

/// Edit ▸ Paste after a Cut: the cut bodies come back from their frozen geometry (an Unlinked Copy step).
pub(super) fn paste_bodies(s: &mut Session, p: &Params) -> Result<Value> {
    thaw_copies(s, p)?.ok_or_else(|| EngineError::BadParams("'frozen' is required".into()))
}

/// Copies made with "linked": false: the History keeps their geometry instead of how they were made.
fn freeze_copies(s: &mut Session, p: &Params, made: &[(ItemId, ItemId)]) -> Result<()> {
    if !made.is_empty() && !p.bool_or("linked", true) {
        let mut frozen = Vec::new();
        for (of, id) in made {
            let b = s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
            // A mesh body's copy keeps its triangles as text (the History grows by the mesh's size).
            let text = match &b.facets {
                Some(f) => f.to_text(),
                None => s.kernel.shape_to_text(&b.shape)?,
            };
            frozen.push(json!([of.0, text]));
        }
        let mut logged = p.all().clone();
        if let Some(o) = logged.as_object_mut() {
            o.insert("frozen".into(), Value::Array(frozen));
        }
        s.log_params = Some(logged);
    }
    Ok(())
}

pub(super) fn translate(s: &mut Session, p: &Params) -> Result<Value> {
    if let Some(v) = thaw_copies(s, p)? {
        return Ok(v);
    }
    let by = p.vec3("by")?;
    if let Some(sel) = selected_entities(s, p) {
        let pl = sketch_plane_of(s, sel.0)?;
        // Off the sketch's plane: the curves take a plane of their own along with them.
        let copy = p.bool_or("copy", false);
        if by.dot(pl.normal()).abs() > 1e-9 {
            return lift_curves(s, sel, copy, |pl| SketchPlane { origin: pl.origin + by, ..pl });
        }
        let d = DVec2::new(by.dot(pl.x), by.dot(pl.y));
        return sketch_xform(s, sel, &[DAffine2::from_translation(d)], copy, false);
    }
    let ids = if p.has("items") { p.ids("items")? } else { selected_movables(s) };
    if ids.is_empty() {
        return Err(EngineError::NotAvailable("select bodies to move".into()));
    }
    let copy = p.bool_or("copy", false);
    // Several copies, each one step further along (Move with Copy and a count).
    let copies = if copy { count_param(s, p, "copies", 1.0)?.clamp(1.0, 500.0) as usize } else { 1 };
    let mut made = Vec::new();
    let mut bodies = Vec::new();
    // Each round of copies, (original, copy), for the folders copied whole.
    let mut rounds: Vec<Vec<(ItemId, ItemId)>> = vec![Vec::new(); copies];
    for id in &ids {
        // A whole sketch goes along with its plane.
        if let Some(n) = s.doc.sketch(*id).map(|sk| sk.entities.len() as u32) {
            let picked = s.selection.clone();
            for k in 1..=copies {
                let step = by * k as f64;
                let v = lift_curves(s, (*id, (0..n).collect()), copy, |pl| SketchPlane { origin: pl.origin + step, ..pl })?;
                if copy && let Some(c) = v["sketch"].as_u64().map(ItemId) {
                    made.push(c);
                }
            }
            s.selection = picked;
            continue;
        }
        if s.doc.body(*id).is_none() {
            for k in 1..=copies {
                let step = by * k as f64;
                let c = xform_plane(s, *id, copy, |pl| SketchPlane { origin: pl.origin + step, ..pl })?;
                if let (Some(c), Some(r)) = (c, rounds.get_mut(k - 1)) {
                    r.push((*id, c));
                }
                made.extend(c);
            }
            continue;
        }
        if copy {
            for k in 1..=copies {
                let step = by * k as f64;
                let moved = Moved::of(s, *id, &translation(step), |sh| Ok(s.kernel.translate(sh, step)?))?;
                let c = add_moved_copy(s, *id, moved)?;
                made.push(c);
                bodies.push((*id, c));
                if let Some(r) = rounds.get_mut(k - 1) {
                    r.push((*id, c));
                }
            }
        } else {
            let moved = Moved::of(s, *id, &translation(by), |sh| Ok(s.kernel.translate(sh, by)?))?;
            put_moved(s, *id, moved)?;
        }
    }
    if copy {
        for r in &rounds {
            super::copy_folders(s, r);
        }
        s.selection = made.iter().map(|&id| item_pick(s, id)).collect();
    }
    freeze_copies(s, p, &bodies)?;
    Ok(json!({ "moved": ids.len(), "copies": made.iter().map(|b| b.0).collect::<Vec<_>>() }))
}

/// A count that may be typed as an expression of variables ("n_holes", "2 * rows").
fn count_param(s: &Session, p: &Params, key: &str, default: f64) -> Result<f64> {
    let v = match p.opt_str(key) {
        Some(text) => shapecraft_doc::expr::eval(text, &s.doc.variables).map_err(EngineError::BadParams)?,
        None => p.f64_or(key, default)?,
    };
    if !v.is_finite() {
        return Err(EngineError::BadParams(format!("{key} must be a number")));
    }
    Ok(v.round())
}

/// The middle of the bodies' combined bounding box.
pub fn bodies_center(s: &Session, ids: &[ItemId]) -> Result<DVec3> {
    let (mut min, mut max) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for id in ids {
        let b = s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
        let bb = crate::cmd::model::body_box(s, b)?;
        min = min.min(bb.min);
        max = max.max(bb.max);
    }
    Ok((min + max) / 2.0)
}

pub(super) fn scale(s: &mut Session, p: &Params) -> Result<Value> {
    let factors = if p.has("factors") { p.vec3("factors")? } else { DVec3::splat(p.f64("factor")?) };
    if factors.min_element() <= 0.0 || factors.max_element() > 1e4 || factors.min_element() < 1e-4 {
        return Err(EngineError::BadParams("scale factors must be between 0.0001 and 10000".into()));
    }
    if let Some(sel) = selected_entities(s, p) {
        // Sketch curves scale in their own plane, about the center (default: the middle of the curves).
        let pl = sketch_plane_of(s, sel.0)?;
        let along = |axis: DVec3| {
            let w = axis.abs();
            (factors.x * w.x + factors.y * w.y + factors.z * w.z) / (w.x + w.y + w.z).max(1e-12)
        };
        let center = if p.has("center") {
            pl.to_local(p.vec3("center")?)
        } else {
            let sk = s.doc.sketch(sel.0).ok_or_else(|| EngineError::BadParams(format!("no sketch {}", sel.0.0)))?;
            let pts: Vec<DVec2> = sel.1.iter().filter_map(|i| sk.entities.get(*i as usize)).flat_map(|e| e.outline()).collect();
            let min = pts.iter().fold(DVec2::splat(f64::INFINITY), |m, q| m.min(*q));
            let max = pts.iter().fold(DVec2::splat(f64::NEG_INFINITY), |m, q| m.max(*q));
            if !min.is_finite() || !max.is_finite() {
                return Err(EngineError::BadParams("nothing to scale".into()));
            }
            (min + max) / 2.0
        };
        let m = DAffine2::from_translation(center)
            * DAffine2::from_scale(DVec2::new(along(pl.x), along(pl.y)))
            * DAffine2::from_translation(-center);
        return sketch_xform(s, sel, &[m], p.bool_or("copy", false), false);
    }
    // One flat face: it scales in place about its own middle and the faces beside it follow, so a cylinder's top
    // grown makes a funnel and a box's top shrunk makes a frustum. Picked, or named with "body" + "face".
    let face = if p.has("face") {
        Some((p.id("body")?, p.f64("face")?.clamp(0.0, u32::MAX as f64) as u32))
    } else if p.has("items") || p.has("edge") {
        None
    } else {
        match s.selection.as_slice() {
            [Pick::Face { body, face }] if !s.doc.body(*body).is_some_and(|b| b.is_mesh()) => Some((*body, *face)),
            _ => None,
        }
    };
    if let Some((body, face)) = face {
        let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
        let shape = b.shape.clone();
        if s.kernel.face_plane(&shape, face)?.is_none() {
            let center = if p.has("center") { Some(p.vec3("center")?) } else { None };
            return scale_round_face(s, body, face, factors, center);
        }
        let center = if p.has("center") { p.vec3("center")? } else { s.kernel.measure(&shape, SubShape::Face(face))?.1 };
        let edges = s.kernel.face_edges(&shape, face)?;
        let marks = scaled_marks(b, face, center, factors);
        // A ring (all its edges circles, as a tube's top): the outer rim scales, the holes in it with it, and the
        // walls beside both follow (as observed).
        let circles: Vec<(u32, f64)> = edges
            .iter()
            .filter_map(|e| match s.kernel.edge_curve(&shape, *e).ok()? {
                shapecraft_kernel::EdgeCurve::Circle { radius, .. } => Some((*e, radius)),
                _ => None,
            })
            .collect();
        let ring = edges.len() > 1 && circles.len() == edges.len();
        let scaled = match edges.as_slice() {
            // A round face: its rim scales and the cap goes with it.
            [rim] => s.kernel.scale_edge(&shape, *rim, center, factors)?,
            _ if ring => {
                let outer = circles.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(edges[0], |c| c.0);
                s.kernel.scale_edge(&shape, outer, center, factors)?
            }
            _ => s.kernel.map_face(&shape, face, glam::DMat3::from_diagonal(factors), center - center * factors)?,
        };
        set_body_shape(s, body, scaled)?;
        // The face stays picked while the step is live, as observed.
        super::faces::repick_faces(s, body, &marks);
        return Ok(json!({ "scaled": 1, "body": body.0, "copies": [] }));
    }
    // One closed edge (a rim): it scales on its own; its flat face goes with it and the face beside it follows
    // Picked, or named with "body" + "edge".
    let edge = if p.has("edge") {
        Some((p.id("body")?, p.f64("edge")?.clamp(0.0, u32::MAX as f64) as u32))
    } else if p.has("items") {
        None
    } else {
        match s.selection.as_slice() {
            [Pick::Edge { body, edge }] => Some((*body, *edge)),
            _ => None,
        }
    };
    if let Some((body, edge)) = edge {
        let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
        let center = if p.has("center") { p.vec3("center")? } else { s.kernel.measure(&b.shape, SubShape::Edge(edge))?.1 };
        let scaled = s.kernel.scale_edge(&b.shape, edge, center, factors)?;
        set_body_shape(s, body, scaled)?;
        s.selection.clear();
        return Ok(json!({ "scaled": 1, "body": body.0, "copies": [] }));
    }
    let ids = if p.has("items") { p.ids("items")? } else { selected_movables(s) };
    if ids.is_empty() {
        return Err(EngineError::NotAvailable("select bodies to scale".into()));
    }
    let (planes, bodies): (Vec<ItemId>, Vec<ItemId>) = ids.iter().partition(|id| s.doc.plane(**id).is_some());
    let center = if p.has("center") {
        p.vec3("center")?
    } else if bodies.is_empty() {
        planes.iter().filter_map(|id| s.doc.plane(*id)).map(|pl| pl.plane.origin).sum::<DVec3>() / planes.len().max(1) as f64
    } else {
        bodies_center(s, &bodies)?
    };
    let copy = p.bool_or("copy", false);
    let mut made = Vec::new();
    // A construction plane's shown size grows by how much its own directions do; it moves with everything else.
    for id in &planes {
        let mut grow = 1.0;
        let copied = xform_plane(s, *id, copy, |pl| {
            let along = |axis: DVec3| (axis * factors).length();
            grow = (along(pl.x) + along(pl.y)) / 2.0;
            SketchPlane { origin: center + (pl.origin - center) * factors, ..pl }
        })?;
        if let Some(pl) = s.doc.plane_mut(copied.unwrap_or(*id)) {
            pl.size = (pl.size * grow).clamp(0.1, 1e6);
        }
        made.extend(copied);
    }
    for id in &bodies {
        let scaled = Moved::of(s, *id, &scaling(center, factors), |sh| Ok(s.kernel.scale(sh, center, factors)?))?;
        if copy {
            made.push(add_moved_copy(s, *id, scaled)?);
        } else {
            put_moved(s, *id, scaled)?;
        }
    }
    Ok(json!({ "scaled": ids.len(), "copies": made.iter().map(|b| b.0).collect::<Vec<_>>() }))
}

/// One round face (a cylinder's or a cone's wall) scaled on its own, about a point on its axis (default: the middle
/// of the face, brought onto the axis), as the reference does (#205): its surface grows or shrinks and the faces
/// beside it stay where they are, so a cylinder's wall scaled 1.2 is 1.2 times as wide at the same height. That's
/// the wall offset by how far it moves: (factor - 1) times its distance from the center.
fn scale_round_face(s: &mut Session, body: ItemId, face: u32, factors: DVec3, center: Option<DVec3>) -> Result<Value> {
    const ROUND: &str = "only flat faces and round walls (cylinders, cones) scale on their own";
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    let axis = s.kernel.axis_of(&b.shape, SubShape::Face(face))?.ok_or_else(|| EngineError::NotAvailable(ROUND.into()))?;
    let dir = axis.dir.normalize_or_zero();
    let (_, outside) = super::faces::round_face(s, b, face).ok_or_else(|| EngineError::NotAvailable(ROUND.into()))?;
    // The face's points as (along the axis, from the axis), from its drawn triangles.
    let m = &b.mesh;
    let pts: Vec<DVec3> = m
        .triangle_faces
        .iter()
        .enumerate()
        .filter(|(_, f)| **f == face)
        .flat_map(|(t, _)| m.indices.get(t * 3..t * 3 + 3).unwrap_or(&[]).iter())
        .filter_map(|i| m.positions.get(*i as usize))
        .map(|q| DVec3::new(f64::from(q[0]), f64::from(q[1]), f64::from(q[2])))
        .collect();
    if pts.is_empty() || dir == DVec3::ZERO {
        return Err(EngineError::NotAvailable(ROUND.into()));
    }
    let on_axis = |q: DVec3| axis.origin + dir * (q - axis.origin).dot(dir);
    let middle = s.kernel.measure(&b.shape, SubShape::Face(face))?.1;
    let pivot = on_axis(center.unwrap_or(middle));
    let tr: Vec<(f64, f64)> = pts
        .iter()
        .map(|q| {
            let o = *q - pivot;
            let along = o.dot(dir);
            (along, (o - dir * along).length())
        })
        .collect();
    let size = tr.iter().fold(0.0f64, |a, (t, r)| a.max(t.abs()).max(*r)).max(1e-9);
    if let Some(c) = center
        && c.distance(pivot) > 1e-6 * size
    {
        return Err(EngineError::NotAvailable("a round face scales about a point on its axis".into()));
    }
    // Non-uniform with a factor along the axis (as observed: the Z handle on a standing tube's wall makes the tube
    // taller about the wall's middle): the faces at the wall's two ends move out along the axis, the wall and what
    // runs beside it stretching to follow. Uniform (every factor the same) leaves the height alone, as observed.
    let fa = (factors * dir).length();
    let same = (factors.x - factors.y).abs() < 1e-12 && (factors.y - factors.z).abs() < 1e-12;
    if !same && (fa - 1.0).abs() > 1e-9 {
        let (t0, t1) = tr.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), (t, _)| (a.min(*t), z.max(*t)));
        let marks: Vec<super::faces::Mark> =
            super::faces::face_marks(b, &[face]).into_iter().map(|(p, n)| (p + dir * ((p - pivot).dot(dir) * (fa - 1.0)), n)).collect();
        stretch_wall(s, body, face, dir, (t0 * (fa - 1.0), t1 * (fa - 1.0)), pivot)?;
        super::faces::repick_faces(s, body, &marks);
        let rest = factors * (DVec3::ONE - dir.abs()) + dir.abs();
        let [Pick::Face { face: wall, .. }] = s.selection.as_slice() else {
            return Ok(json!({ "scaled": 1, "body": body.0, "copies": [] }));
        };
        let wall = *wall;
        if (rest - DVec3::ONE).abs().max_element() < 1e-12 {
            return Ok(json!({ "scaled": 1, "body": body.0, "copies": [] }));
        }
        return scale_round_face(s, body, wall, rest, Some(pivot));
    }
    // The factor across the axis: the same every way across, or the wall would turn oval.
    let across = if dir.cross(DVec3::X).length() > 0.5 { dir.cross(DVec3::X) } else { dir.cross(DVec3::Y) }.normalize();
    let (u, v) = (across, dir.cross(across));
    let (fu, fv) = (u * factors, v * factors);
    let k = fu.length();
    let tol = 1e-9 * factors.max_element();
    // How far the wall is from the pivot: a cylinder's radius, or a cone's distance from its line.
    let (lo, hi) = tr.iter().fold(((f64::INFINITY, 0.0), (f64::NEG_INFINITY, 0.0)), |(lo, hi), &(t, r)| {
        (if t < lo.0 { (t, r) } else { lo }, if t > hi.0 { (t, r) } else { hi })
    });
    let cylinder = tr.iter().all(|(_, r)| (r - tr[0].1).abs() < 1e-4 * size);
    if (fv.length() - k).abs() > tol || fu.dot(fv).abs() > tol || fu.dot(dir).abs() > tol || fv.dot(dir).abs() > tol {
        // Different factors across the axis: a cylinder's wall turns oval (as Non-uniform Scale was observed to do),
        // what's inside it and the faces at its ends staying as they were.
        if !cylinder {
            return Err(EngineError::NotAvailable("a cone's wall scales the same way all round (one factor across its axis)".into()));
        }
        let r = super::faces::round_face(s, b, face).map_or(tr[0].1, |(r, _)| r);
        return oval_wall(s, (body, face), (pivot, dir), (lo.0, hi.0), r, outside, factors);
    }
    let distance = if cylinder {
        super::faces::round_face(s, b, face).map_or(tr[0].1, |(r, _)| r)
    } else {
        // A cone keeps its shape only when it scales the same along its axis too.
        if ((factors * dir).length() - k).abs() > tol {
            return Err(EngineError::NotAvailable("a cone's wall scales the same way in every direction".into()));
        }
        let (dt, dr) = (hi.0 - lo.0, hi.1 - lo.1);
        let len = (dt * dt + dr * dr).sqrt();
        if len < 1e-9 {
            return Err(EngineError::NotAvailable(ROUND.into()));
        }
        (lo.0 * hi.1 - hi.0 * lo.1).abs() / len
    };
    let by = (k - 1.0) * distance * if outside { 1.0 } else { -1.0 };
    if by.abs() < 1e-12 {
        return Ok(json!({ "scaled": 1, "body": body.0, "copies": [] }));
    }
    let marks: Vec<super::faces::Mark> = super::faces::face_marks(b, &[face]).into_iter().map(|(p, n)| (p + n * by, n)).collect();
    let shape = s.kernel.offset_faces(&b.shape, &[face], by)?;
    set_body_shape(s, body, shape)?;
    super::faces::repick_faces(s, body, &marks);
    Ok(json!({ "scaled": 1, "body": body.0, "copies": [] }))
}

/// A round wall stretched along its axis: the flat faces at its two ends (square to the axis, sharing an edge with
/// it) move by `(low, high)` along `dir`, the low end's and the high end's. Faces beside them follow.
fn stretch_wall(s: &mut Session, body: ItemId, wall: u32, dir: DVec3, (low, high): (f64, f64), pivot: DVec3) -> Result<()> {
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    let mut shape = b.shape.clone();
    let k = &s.kernel;
    let wall_edges = k.face_edges(&shape, wall)?;
    // Each end in turn (the face numbers change after each move, so the other end is found again).
    for (n, (want, by)) in [(-1.0, low), (1.0, high)].into_iter().enumerate() {
        if by.abs() < 1e-12 {
            continue;
        }
        let wall_edges_now = if n == 0 || low.abs() < 1e-12 { wall_edges.clone() } else { Vec::new() };
        let cap = (0..k.face_count(&shape)?).find(|f| {
            let Ok(Some(pl)) = k.face_plane(&shape, *f) else { return false };
            let along = pl.normal.normalize_or_zero().dot(dir);
            if (along - want).abs() > 1e-6 {
                return false;
            }
            // At this end of the wall: the far side from the pivot, and touching the wall.
            let at = (pl.origin - pivot).dot(dir);
            if at * want <= 0.0 {
                return false;
            }
            let edges = k.face_edges(&shape, *f).unwrap_or_default();
            if wall_edges_now.is_empty() {
                // After the first move: an end face whose edges include a circle round the axis.
                edges.iter().any(|e| {
                    matches!(k.edge_curve(&shape, *e), Ok(shapecraft_kernel::EdgeCurve::Circle { center, .. })
                        if (center - pivot).cross(dir).length() < 1e-6 * (1.0 + (center - pivot).length()))
                })
            } else {
                edges.iter().any(|e| wall_edges_now.contains(e))
            }
        });
        let Some(cap) = cap else {
            return Err(EngineError::NotAvailable("a round wall stretches along its axis only between flat ends".into()));
        };
        // Out along its own normal grows the wall, in shrinks it.
        shape = k.extrude_face(&shape, cap, by * want)?;
    }
    set_body_shape(s, body, shape)?;
    Ok(())
}

/// Where a face's mark goes when the face is scaled by `factors` about `center` (its normal bends the other way).
fn scaled_marks(b: &shapecraft_doc::Body, face: u32, center: DVec3, factors: DVec3) -> Vec<super::faces::Mark> {
    super::faces::face_marks(b, &[face])
        .into_iter()
        .map(|(p, n)| (center + (p - center) * factors, (n / factors).normalize_or_zero()))
        .collect()
}

/// A cylinder's wall stretched across its axis by `factors` (world X, Y and Z): the round region it bounds is swapped
/// for that region stretched, keeping what it held (a hole stays a hole, a wall's inside stays as it was). The axis
/// must run along X, Y or Z; the factor along it is left at 1, so the wall keeps its height.
fn oval_wall(
    s: &mut Session,
    (body, face): (ItemId, u32),
    (pivot, dir): (DVec3, DVec3),
    (t0, t1): (f64, f64),
    r: f64,
    outside: bool,
    factors: DVec3,
) -> Result<Value> {
    let along = [DVec3::X, DVec3::Y, DVec3::Z].into_iter().position(|a| a.dot(dir).abs() > 1.0 - 1e-9);
    let Some(along) = along else {
        return Err(EngineError::NotAvailable("a round wall turns oval only when its axis runs along X, Y or Z".into()));
    };
    if factors.min_element() <= 1e-9 || !factors.is_finite() {
        return Err(EngineError::BadParams("scale factors must be positive".into()));
    }
    let mut f = factors;
    f[along] = 1.0;
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    let marks = scaled_marks(b, face, pivot, f);
    let shape = b.shape.clone();
    let k = &s.kernel;
    let base = pivot + dir * t0;
    let round = k.extrude_circle(base, r, dir * (t1 - t0))?;
    let oval = k.scale(&round, pivot, f)?;
    let volume = |sh: &Shape| k.mass_props(sh).map(|m| m.volume.abs()).unwrap_or(0.0);
    let tiny = 1e-9 * volume(&shape).max(1.0);
    let some = |sh: Shape| (volume(&sh) > tiny).then_some(sh);
    let out = if outside {
        // The material's edge: (body outside the round) + (oval less what was empty inside the round).
        let empty = some(k.boolean(BoolOp::Subtract, &round, &shape)?);
        let oval = match &empty {
            Some(e) => k.boolean(BoolOp::Subtract, &oval, e)?,
            None => oval,
        };
        match some(k.boolean(BoolOp::Subtract, &shape, &round)?) {
            Some(rest) => k.boolean(BoolOp::Union, &rest, &oval)?,
            None => oval,
        }
    } else {
        // A hole's wall: (body with the hole filled, less the oval) + whatever stood inside the hole.
        let filled = k.boolean(BoolOp::Union, &shape, &round)?;
        let cut = k.boolean(BoolOp::Subtract, &filled, &oval)?;
        match some(k.boolean(BoolOp::Intersect, &shape, &round)?) {
            Some(inside) => k.boolean(BoolOp::Union, &cut, &inside)?,
            None => cut,
        }
    };
    if volume(&out) <= tiny {
        return Err(EngineError::NotAvailable("scaling this wall leaves nothing of the body".into()));
    }
    set_body_shape(s, body, out)?;
    super::faces::repick_faces(s, body, &marks);
    Ok(json!({ "scaled": 1, "body": body.0, "copies": [] }))
}

pub(super) fn pattern_circular(s: &mut Session, p: &Params) -> Result<Value> {
    let axis = if p.has("about") {
        let a: Value = p.parse("about")?;
        topo_axis(s, &Params::new(&a))?
    } else {
        Axis::new(p.vec3("origin")?, p.vec3("axis")?)
    };
    if axis.dir.length_squared() == 0.0 {
        return Err(EngineError::BadParams("axis must not be zero".into()));
    }
    let count = count_param(s, p, "count", 0.0)?;
    if !(2.0..=500.0).contains(&count) {
        return Err(EngineError::BadParams("count must be 2–500".into()));
    }
    // Rotated (the default) turns each copy with the circle; Uniform keeps them facing the same way.
    let uniform = match p.opt_str("orientation").unwrap_or("rotated") {
        "rotated" => false,
        "uniform" => true,
        other => return Err(EngineError::BadParams(format!("orientation is rotated or uniform, not {other:?}"))),
    };
    let angle = p.f64_or("angle", 360.0)?;
    if angle.abs() < 1e-6 || angle.abs() > 360.0 {
        return Err(EngineError::BadParams("angle must be between 0 and 360 degrees".into()));
    }
    let n = count as usize;
    // A full circle spreads the copies evenly without doubling up the first; a partial arc ends on the last copy.
    let step = if (angle.abs() - 360.0).abs() < 1e-9 { angle / n as f64 } else { angle / (n - 1) as f64 };
    if let Some(sel) = selected_entities(s, p) {
        let pl = sketch_plane_of(s, sel.0)?;
        let maps = (1..n).map(|i| sketch_rotation(&pl, axis, step * i as f64)).collect::<Result<Vec<_>>>()?;
        return sketch_xform(s, sel, &maps, true, true);
    }
    // Where a piece goes for copy `i`: turned with the circle, or (Uniform) only its centre's path around the axis.
    let place = |s: &Session, piece: &Shape, center: DVec3, i: usize| -> Result<Shape> {
        let turn = (step * i as f64).to_radians();
        Ok(if uniform {
            let q = glam::DQuat::from_axis_angle(axis.dir.normalize(), turn);
            s.kernel.translate(piece, axis.origin + q * (center - axis.origin) - center)?
        } else {
            s.kernel.rotate(piece, axis, turn)?
        })
    };
    if p.has("faces") || (!p.has("items") && s.selection.iter().any(|pk| matches!(pk, Pick::Face { .. }))) {
        return pattern_faces(s, p, n, uniform, &place);
    }
    let ids = target_bodies(s, p, "select bodies to pattern")?;
    let op = pattern_op(p)?;
    if op.is_some() {
        no_meshes(s, &ids, "A combined pattern")?;
    }
    if let Some(op) = op {
        return pattern_combine(s, p, op, &ids, n, &place);
    }
    let mut made = Vec::new();
    for id in &ids {
        if s.doc.body(*id).is_some_and(|b| b.is_mesh()) {
            let (lo, hi) = body_bounds(s, *id)?;
            let center = (lo + hi) / 2.0;
            for i in 1..n {
                let turn = (step * i as f64).to_radians();
                let m = if uniform {
                    let q = glam::DQuat::from_axis_angle(axis.dir.normalize(), turn);
                    translation(axis.origin + q * (center - axis.origin) - center)
                } else {
                    rotation(axis, turn)
                };
                let moved = Moved::of(s, *id, &m, |sh| Ok(sh.clone()))?;
                made.push(add_moved(s, moved)?.0);
            }
            continue;
        }
        let b = s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
        let original = b.shape.clone();
        let bb = s.kernel.bounds(&original)?;
        let center = (bb.min + bb.max) / 2.0;
        for i in 1..n {
            let copy = place(s, &original, center, i)?;
            made.push(add_body(s, copy)?.0);
        }
    }
    Ok(json!({ "bodies": made }))
}

/// A pattern's copies joined to, cut from or intersected with bodies: the ones "from" names (each takes the copies
/// that reach it, and its own when it is being patterned), else the body each copy lands on, never one being patterned. A body takes all its copies in one
/// pass. With no body reached, each patterned body takes its own copies.
fn pattern_combine(
    s: &mut Session,
    p: &Params,
    op: BoolOp,
    ids: &[ItemId],
    n: usize,
    place: &dyn Fn(&Session, &Shape, DVec3, usize) -> Result<Shape>,
) -> Result<Value> {
    let mut copies: Vec<(ItemId, Shape)> = Vec::with_capacity(ids.len() * (n - 1));
    for id in ids {
        let original = s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?.shape.clone();
        let bb = s.kernel.bounds(&original)?;
        let center = (bb.min + bb.max) / 2.0;
        for i in 1..n {
            copies.push((*id, place(s, &original, center, i)?));
        }
    }
    let named = if p.has("from") { Some(explicit_targets(s, p)?) } else { None };
    // In the order they are first reached, so the same pattern always gives the same model.
    let mut groups: Vec<(ItemId, Vec<Shape>)> = Vec::new();
    for (owner, copy) in &copies {
        let reached = match &named {
            Some(list) => {
                let bb = s.kernel.bounds(copy)?;
                let mut hit = Vec::new();
                for id in list {
                    // A patterned body that is named takes its own copies, wherever they land.
                    if id == owner {
                        hit.push(*id);
                        continue;
                    }
                    // An empty body has no box: it is reached by nothing.
                    let Some(Ok(o)) = s.doc.body(*id).map(|b| body_box(s, b)) else { continue };
                    if o.min.cmple(bb.max).all() && bb.min.cmple(o.max).all() {
                        hit.push(*id);
                    }
                }
                hit
            }
            None => boolean_targets(s, copy, op, ids)?,
        };
        for target in reached {
            match groups.iter_mut().find(|g| g.0 == target) {
                Some(g) => g.1.push(copy.clone()),
                None => groups.push((target, vec![copy.clone()])),
            }
        }
    }
    if named.is_some() && groups.is_empty() {
        return Err(EngineError::NotAvailable("the copies don't touch the bodies picked".into()));
    }
    let own = named.is_none() && groups.is_empty();
    if own {
        for id in ids {
            groups.push((*id, copies.iter().filter(|c| c.0 == *id).map(|c| c.1.clone()).collect()));
        }
    }
    for (target, tools) in &groups {
        let shape = s.doc.body(*target).ok_or_else(|| EngineError::BadParams(format!("no body {}", target.0)))?.shape.clone();
        let out = match (op, tools.split_first()) {
            // What the body shares with its copies taken together, not with each in turn.
            (BoolOp::Intersect, Some((first, rest))) if !own => {
                let all = if rest.is_empty() { first.clone() } else { s.kernel.boolean_many(BoolOp::Union, first, rest)? };
                s.kernel.boolean(BoolOp::Intersect, &shape, &all)?
            }
            _ => s.kernel.boolean_many(op, &shape, tools)?,
        };
        set_body_shape(s, *target, out)?;
    }
    let targets: Vec<u64> = groups.iter().map(|g| g.0.0).collect();
    Ok(json!({ "bodies": [], "targets": targets }))
}

/// Pattern of picked faces: the faces are cut out of their body once as a feature, each copy of what they
/// add or cut is placed by `place` (copy number `i`, 1..n), and all of it goes back into the same body in one step.
fn pattern_faces(
    s: &mut Session,
    p: &Params,
    n: usize,
    uniform: bool,
    place: &dyn Fn(&Session, &Shape, DVec3, usize) -> Result<Shape>,
) -> Result<Value> {
    if p.has("items") {
        return Err(EngineError::BadParams("pattern bodies or faces, not both".into()));
    }
    if p.has("faces") && !p.has("body") {
        return Err(EngineError::BadParams("faces needs body".into()));
    }
    if pattern_op(p)?.is_some() || p.has("from") {
        return Err(EngineError::BadParams("Result applies to bodies".into()));
    }
    if !p.has("body") {
        let mut owners = s.selection.iter().filter_map(|pk| if let Pick::Face { body, .. } = pk { Some(*body) } else { None });
        if let Some(first) = owners.next()
            && owners.any(|b| b != first)
        {
            return Err(EngineError::NotAvailable("pick faces of one body".into()));
        }
    }
    let (body, faces) = face_target(s, p, "select the faces to pattern")?;
    if faces.is_empty() {
        return Err(EngineError::NotAvailable("select the faces to pattern".into()));
    }
    no_meshes(s, &[body], "Patterning faces")?;
    let shape = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?.shape.clone();
    let count = s.kernel.face_count(&shape)?;
    if let Some(f) = faces.iter().find(|f| **f >= count) {
        return Err(EngineError::BadParams(format!("body {} has no face {f}", body.0)));
    }
    let refused = || EngineError::NotAvailable("these faces can't be patterned on their own; pick the whole feature".into());
    let s_ref: &Session = s;
    let combine = |faces: &[u32]| -> Result<Shape> {
        let feature = face_feature(s_ref, &shape, faces, true)?;
        let copies = |piece: &Option<Shape>| -> Result<Vec<Shape>> {
            let Some(piece) = piece else { return Ok(Vec::new()) };
            let bb = s_ref.kernel.bounds(piece)?;
            let center = (bb.min + bb.max) / 2.0;
            (1..n).map(|i| place(s_ref, piece, center, i)).collect()
        };
        let (added, cut) = (copies(&feature.added)?, copies(&feature.cut)?);
        let mut out = shape.clone();
        if !added.is_empty() {
            out = s_ref.kernel.boolean_many(BoolOp::Union, &out, &added)?;
        }
        if !cut.is_empty() {
            out = s_ref.kernel.boolean_many(BoolOp::Subtract, &out, &cut)?;
        }
        let volume = |sh: &Shape| s_ref.kernel.mass_props(sh).map(|m| m.volume);
        let original = volume(&shape)?;
        let made = volume(&out)?;
        if made <= 1e-9 * original.abs().max(1.0) || s_ref.kernel.solids(&out)?.len() != 1 {
            return Err(refused());
        }
        // Copies that all land where the body already is (or isn't) change nothing.
        if !s_ref.replaying && n > 1 && (made - original).abs() <= 1e-9 * original.abs() {
            return Err(refused());
        }
        // Copies that keep facing one way don't follow the wall: unless each lands clear of the others and of the
        // body, what they make isn't the feature repeated.
        if uniform {
            let size = |piece: &Option<Shape>| piece.as_ref().map_or(Ok(0.0), volume);
            let expected = original + (n - 1) as f64 * (size(&feature.added)? - size(&feature.cut)?);
            if (made - expected).abs() > 1e-6 * expected.abs().max(1.0) {
                return Err(refused());
            }
        }
        Ok(out)
    };
    // A part of a boss or a pocket brings the rest of it along (kryptoniite); the step keeps that it did, so older ones
    // stay as they were.
    let whole = || {
        let mesh = &s_ref.doc.body(body)?.mesh;
        whole_features(mesh, &faces).iter().find_map(|more| combine(more).ok()).or_else(|| combine(&faces).ok())
    };
    let direct = if p.bool_or("whole", false) { None } else { combine(&faces).ok() };
    let grown = direct.is_none() && (!s.replaying || p.bool_or("whole", false));
    let out = if grown { whole() } else { direct }.ok_or_else(refused)?;
    if grown && !s.replaying {
        let mut logged = s.log_params.take().unwrap_or_else(|| p.all().clone());
        logged["whole"] = json!(true);
        s.log_params = Some(logged);
    }
    set_body_shape(s, body, out)?;
    s.selection.clear();
    Ok(json!({ "body": body.0 }))
}

/// The features `faces` may be parts of, smaller first: the faces reached from them without crossing an inner corner
/// (a boss stands on its body in one) or an outer one (a hole or a pocket opens in one). Never the whole body.
fn whole_features(mesh: &shapecraft_kernel::Mesh, faces: &[u32]) -> Vec<Vec<u32>> {
    let v = |list: &[[f32; 3]], i: u32| list.get(i as usize).map(|p| DVec3::from_array(p.map(f64::from)));
    let mut tris: HashMap<u32, Vec<[u32; 3]>> = HashMap::new();
    for tri in mesh.indices.as_chunks::<3>().0 {
        for i in tri {
            tris.entry(*i).or_default().push(*tri);
        }
    }
    // Which way each corner between two faces goes: out of the body (true), into it, or neither where they run on smoothly.
    let mut corner: HashMap<[u32; 2], Option<bool>> = HashMap::new();
    for (pair, points) in mesh.seams() {
        let on: HashSet<u32> = points.iter().map(|p| p[1]).collect();
        let (mut out, mut into, mut sharp) = (0, 0, false);
        for [i, j] in &points {
            let (Some(p), Some(up), Some(other)) = (v(&mesh.positions, *i), v(&mesh.normals, *i), v(&mesh.normals, *j)) else { continue };
            sharp |= up.dot(other) <= f64::from(shapecraft_kernel::SMOOTH_COS);
            // The second face's triangles along the line: which side of the first face they lie on.
            for tri in tris.get(j).into_iter().flatten().filter(|t| t.iter().filter(|k| on.contains(k)).count() == 2) {
                let Some(off) = tri.iter().find(|k| !on.contains(k)).and_then(|k| v(&mesh.positions, *k)) else { continue };
                if (off - p).dot(up) < 0.0 { out += 1 } else { into += 1 }
            }
        }
        if out + into > 0 {
            corner.insert(pair, sharp.then_some(out > into));
        }
    }
    let count = mesh.triangle_faces.iter().max().map_or(0, |f| *f as usize + 1);
    let mut found: Vec<Vec<u32>> = [true, false]
        .into_iter()
        .map(|way| {
            let mut all = faces.to_vec();
            let mut next = 0;
            while let Some(&f) = all.get(next) {
                next += 1;
                for ([a, b], out) in &corner {
                    let other = if *a == f { *b } else { *a };
                    if (*a == f || *b == f) && out.is_none_or(|out| out == way) && !all.contains(&other) {
                        all.push(other);
                    }
                }
            }
            all.sort_unstable();
            all
        })
        .filter(|all| all.len() > faces.len() && all.len() < count)
        .collect();
    found.sort_by_key(Vec::len);
    found
}

/// How a pattern's copies end up (the Result badge): new bodies (None), or combined with the original. "merge": true
/// is the older spelling of "union".
fn pattern_op(p: &Params) -> Result<Option<BoolOp>> {
    Ok(match p.opt_str("result") {
        None if p.bool_or("merge", false) => Some(BoolOp::Union),
        None | Some("new") => None,
        Some("union") => Some(BoolOp::Union),
        Some("subtract") => Some(BoolOp::Subtract),
        Some("intersect") => Some(BoolOp::Intersect),
        Some(other) => return Err(EngineError::BadParams(format!("result is new, union, subtract or intersect, not {other:?}"))),
    })
}

/// What Align matches: a point, a straight edge (its middle and direction) or a flat face / plane.
enum AlignRef {
    Point(DVec3),
    Edge(DVec3, DVec3),
    Face,
}

/// The center of the circle through three points, if they aren't in a line.
fn circle_center(a: DVec3, b: DVec3, c: DVec3) -> Option<DVec3> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let d = 2.0 * n.length_squared();
    (d > 1e-18).then(|| a + (ac.length_squared() * n.cross(ab) + ab.length_squared() * ac.cross(n)) / d)
}

/// The point of a face, plane or straight edge that meets the other side, when "at" names one.
fn ref_at(v: &Value) -> Result<Option<DVec3>> {
    let t = Params::new(v);
    if !t.has("at") {
        return Ok(None);
    }
    match t.vec3("at") {
        Ok(q) if q.length() <= 1e9 => Ok(Some(q)),
        _ => Err(EngineError::BadParams("at must be a finite point".into())),
    }
}

fn align_ref(s: &Session, v: &Value) -> Result<AlignRef> {
    let t = Params::new(v);
    if t.has("point") {
        let q = t.vec3("point")?;
        if !q.is_finite() {
            return Err(EngineError::BadParams("point must be finite".into()));
        }
        return Ok(AlignRef::Point(q));
    }
    // A world axis: the line through the origin along X, Y or Z.
    if let Some(a) = t.opt_str("axis") {
        let d = match a {
            "x" => DVec3::X,
            "y" => DVec3::Y,
            "z" => DVec3::Z,
            other => return Err(EngineError::BadParams(format!("axis is \"x\", \"y\" or \"z\", not {other:?}"))),
        };
        return Ok(AlignRef::Edge(DVec3::ZERO, d));
    }
    if t.has("edge") {
        let body = t.id("body")?;
        let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
        // A circle made a spline (a non-uniform scale, an imported file) is still round (#158).
        return match s.kernel.edge_curve(&b.shape, t.f64("edge")? as u32)?.recognized() {
            shapecraft_kernel::EdgeCurve::Line { a, b } => {
                Ok(AlignRef::Edge(ref_at(v)?.unwrap_or((a + b) / 2.0), (b - a).normalize_or_zero()))
            }
            // A round edge lines up by its center and its axis (a hole onto a peg).
            shapecraft_kernel::EdgeCurve::Circle { center, normal, .. } => Ok(AlignRef::Edge(center, normal.normalize_or_zero())),
            shapecraft_kernel::EdgeCurve::Arc { a, mid, b } => {
                let n = (mid - a).cross(b - mid).normalize_or_zero();
                let c = circle_center(a, mid, b).ok_or_else(|| EngineError::NotAvailable("pick a straight or round edge".into()))?;
                Ok(AlignRef::Edge(c, n))
            }
            _ => Err(EngineError::NotAvailable("pick a straight or round edge".into())),
        };
    }
    Ok(AlignRef::Face)
}

/// Where an Align target sits and what its turn goes about: a face's middle and normal, an edge's middle and
/// direction, a point (no axis). A face or straight edge with "at" sits at that point instead of its middle. The
/// gizmo after Align uses the same numbers as the step.
pub fn align_target(s: &Session, to: &Value) -> Result<(DVec3, Option<DVec3>)> {
    Ok(match align_ref(s, to)? {
        AlignRef::Point(q) => (q, None),
        AlignRef::Edge(o, d) => (o, Some(d)),
        AlignRef::Face => {
            let (o, n) = face_frame(s, to)?;
            (ref_at(to)?.unwrap_or(o), Some(n.normalize_or_zero()))
        }
    })
}

pub(super) fn align(s: &mut Session, p: &Params) -> Result<Value> {
    let from: Value = p.parse("from")?;
    let to: Value = p.parse("to")?;
    let ids = if p.has("items") { p.ids("items")? } else { vec![Params::new(&from).id("body")?] };
    // After lining up, the gizmo's slide (world mm) and turn (degrees about the aligned face's normal or edge,
    // through the target's anchor point: its middle unless "at" is given) ride along in the same step.
    let slide = if p.has("slide") { p.vec3("slide")? } else { DVec3::ZERO };
    let turn = p.f64_or("turn", 0.0)?;
    if !slide.is_finite() || !turn.is_finite() || slide.length() > 1e9 {
        return Err(EngineError::BadParams("slide and turn must be finite".into()));
    }
    // Points and edges: a point goes onto a point (or an edge's anchor point); an edge turns parallel to the other
    // and their anchor points meet. An anchor point is the middle unless "at" is given.
    let (fa, ta) = (align_ref(s, &from)?, align_ref(s, &to)?);
    let (o_s, o_t, rotation, about) = if !matches!((&fa, &ta), (AlignRef::Face, AlignRef::Face)) {
        let (o_s, o_t) = match (&fa, &ta) {
            (AlignRef::Point(a) | AlignRef::Edge(a, _), AlignRef::Point(b) | AlignRef::Edge(b, _)) => (*a, *b),
            _ => return Err(EngineError::NotAvailable("align a point or edge with a point or edge, or a face with a face".into())),
        };
        let (rotation, about) = match (&fa, &ta) {
            (AlignRef::Edge(_, d1), AlignRef::Edge(_, d2)) => {
                let want = if (d1.dot(*d2) < 0.0) != p.bool_or("flip", false) { -*d2 } else { *d2 };
                let cos = d1.dot(want).clamp(-1.0, 1.0);
                let cross = d1.cross(want);
                ((cross.length() > 1e-9).then(|| (Axis::new(o_s, cross), cos.acos())), Some(*d2))
            }
            _ => (None, None),
        };
        (o_s, o_t, rotation, about)
    } else {
        let (o_s, n_s) = face_frame(s, &from)?;
        let (o_t, n_t) = face_frame(s, &to)?;
        let (o_s, o_t) = (ref_at(&from)?.unwrap_or(o_s), ref_at(&to)?.unwrap_or(o_t));
        // Turn the source normal onto the reversed target normal (the faces end up touching), around the source
        // face's center or its "at" point, then slide that onto the target's. Flipped, it goes through to the
        // target's other side.
        let want = if p.bool_or("flip", false) { n_t.normalize() } else { -n_t.normalize() };
        let have = n_s.normalize();
        let cos = have.dot(want).clamp(-1.0, 1.0);
        let rotation = if cos > 1.0 - 1e-12 {
            None
        } else if cos < -1.0 + 1e-12 {
            let perp = if have.x.abs() < 0.9 { have.cross(DVec3::X) } else { have.cross(DVec3::Y) };
            Some((Axis::new(o_s, perp), std::f64::consts::PI))
        } else {
            Some((Axis::new(o_s, have.cross(want)), cos.acos()))
        };
        (o_s, o_t, rotation, Some(n_t))
    };
    let turned = about.filter(|d| d.length() > 1e-12 && turn.abs() > 1e-12).map(|d| (Axis::new(o_t, d), turn.to_radians()));
    for id in &ids {
        let m = translation(slide)
            * turned.map_or(glam::DMat4::IDENTITY, |(axis, angle)| super::rotation(axis, angle))
            * translation(o_t - o_s)
            * rotation.map_or(glam::DMat4::IDENTITY, |(axis, angle)| super::rotation(axis, angle));
        let moved = Moved::of(s, *id, &m, |sh| {
            let mut shape = sh.clone();
            if let Some((axis, angle)) = rotation {
                shape = s.kernel.rotate(&shape, axis, angle)?;
            }
            shape = s.kernel.translate(&shape, o_t - o_s)?;
            if let Some((axis, angle)) = turned {
                shape = s.kernel.rotate(&shape, axis, angle)?;
            }
            if slide.length() > 1e-12 {
                shape = s.kernel.translate(&shape, slide)?;
            }
            Ok(shape)
        })?;
        put_moved(s, *id, moved)?;
    }
    s.selection = ids.iter().map(|&body| Pick::Body { body }).collect();
    Ok(json!({ "aligned": ids.len() }))
}

pub(super) fn rotate(s: &mut Session, p: &Params) -> Result<Value> {
    if let Some(v) = thaw_copies(s, p)? {
        return Ok(v);
    }
    let axis = if p.has("about") {
        let a: Value = p.parse("about")?;
        topo_axis(s, &Params::new(&a))?
    } else {
        Axis::new(p.vec3("origin")?, p.vec3("axis")?)
    };
    if let Some(sel) = selected_entities(s, p) {
        let pl = sketch_plane_of(s, sel.0)?;
        let angle = p.f64("angle")?;
        let dir = axis.dir.try_normalize().ok_or_else(|| EngineError::BadParams("axis must not be zero".into()))?;
        // Turned about an axis across the sketch, the curves leave its plane.
        let copy = p.bool_or("copy", false);
        if dir.cross(pl.normal()).length() > 1e-6 && angle.abs() > 1e-12 {
            let q = glam::DQuat::from_axis_angle(dir, angle.to_radians());
            return lift_curves(s, sel, copy, |pl| SketchPlane {
                origin: axis.origin + q * (pl.origin - axis.origin),
                x: q * pl.x,
                y: q * pl.y,
            });
        }
        let m = sketch_rotation(&pl, axis, angle)?;
        return sketch_xform(s, sel, &[m], copy, false);
    }
    let angle = p.f64("angle")?.to_radians();
    let picked = p.has("faces") || p.has("edges");
    let ids = if p.has("items") {
        p.ids("items")?
    } else if picked {
        Vec::new()
    } else {
        selected_movables(s)
    };
    let copy = p.bool_or("copy", false);
    let (face_turns, edge_turns) = if picked { picked_parts(s, p, &ids, &axis, angle, copy)? } else { (Vec::new(), Vec::new()) };
    if ids.is_empty() && face_turns.is_empty() && edge_turns.is_empty() {
        return Err(EngineError::NotAvailable("select bodies to rotate".into()));
    }
    let mut made = Vec::new();
    let mut bodies = Vec::new();
    let q = glam::DQuat::from_axis_angle(axis.dir.normalize_or(DVec3::Z), angle);
    let mut pairs = Vec::new();
    for id in &ids {
        if s.doc.body(*id).is_none() {
            let turn = |pl: SketchPlane| SketchPlane { origin: axis.origin + q * (pl.origin - axis.origin), x: q * pl.x, y: q * pl.y };
            let c = xform_plane(s, *id, copy, turn)?;
            pairs.extend(c.map(|c| (*id, c)));
            made.extend(c);
            continue;
        }
        let turned = Moved::of(s, *id, &rotation(axis, angle), |sh| Ok(s.kernel.rotate(sh, axis, angle)?))?;
        if copy {
            let c = add_moved_copy(s, *id, turned)?;
            made.push(c);
            bodies.push((*id, c));
            pairs.push((*id, c));
        } else {
            put_moved(s, *id, turned)?;
        }
    }
    if copy {
        super::copy_folders(s, &pairs);
    }
    // Faces, then edges, each turned about the same axis; the faces' own picks come after the whole bodies.
    let unit = Axis::new(axis.origin, axis.dir.normalize_or(DVec3::Z));
    let mut repicked = Vec::new();
    for (body, faces) in &face_turns {
        shift_faces(s, *body, faces, DVec3::ZERO, Some((unit, angle)), copy)?;
        repicked.append(&mut s.selection);
    }
    for (body, edge) in &edge_turns {
        turn_edge(s, *body, *edge, unit, angle.to_degrees())?;
    }
    if copy || picked {
        let whole = if copy { &made } else { &ids };
        s.selection = whole.iter().map(|&id| item_pick(s, id)).chain(repicked).collect();
    }
    freeze_copies(s, p, &bodies)?;
    let turned = ids.len() + face_turns.len() + edge_turns.len();
    Ok(json!({ "rotated": turned, "copies": made.iter().map(|b| b.0).collect::<Vec<_>>() }))
}

type PickedParts = (Vec<(ItemId, Vec<u32>)>, Vec<(ItemId, u32)>);

/// The faces and edges `rotate` was asked to turn, checked before anything changes: finite angle and axis, bodies
/// that exist, faces and edges that belong to them. Those of a body that is turned whole are dropped.
fn picked_parts(s: &Session, p: &Params, whole: &[ItemId], axis: &Axis, radians: f64, copy: bool) -> Result<PickedParts> {
    #[derive(serde::Deserialize)]
    struct Faces {
        body: ItemId,
        faces: Vec<u32>,
    }
    #[derive(serde::Deserialize)]
    struct EdgeOf {
        body: ItemId,
        edge: u32,
    }
    if !radians.is_finite() || !axis.origin.is_finite() || !axis.dir.is_finite() || axis.dir.length() < 1e-12 {
        return Err(EngineError::BadParams("a turn needs a finite origin, axis and angle".into()));
    }
    let faces: Vec<Faces> = if p.has("faces") { p.parse("faces")? } else { Vec::new() };
    let edges: Vec<EdgeOf> = if p.has("edges") { p.parse("edges")? } else { Vec::new() };
    // One entry per body, in the order the bodies first appear; its faces keep their order, without repeats.
    let mut merged: Vec<(ItemId, Vec<u32>)> = Vec::new();
    for f in faces.into_iter().filter(|f| !whole.contains(&f.body)) {
        if !merged.iter().any(|(b, _)| *b == f.body) {
            merged.push((f.body, Vec::new()));
        }
        if let Some((_, list)) = merged.iter_mut().find(|(b, _)| *b == f.body) {
            for n in f.faces {
                if !list.contains(&n) {
                    list.push(n);
                }
            }
        }
    }
    let faces = merged;
    let edges: Vec<(ItemId, u32)> = edges.into_iter().filter(|e| !whole.contains(&e.body)).map(|e| (e.body, e.edge)).collect();
    if copy && !edges.is_empty() {
        return Err(EngineError::NotAvailable("an edge can't be copied; turn Copy off or take the edge out".into()));
    }
    if edges.iter().enumerate().any(|(i, (b, _))| edges[..i].iter().any(|(o, _)| o == b)) {
        return Err(EngineError::NotAvailable("turn this body's edges one at a time".into()));
    }
    if faces.iter().any(|(fb, _)| edges.iter().any(|(eb, _)| eb == fb)) {
        return Err(EngineError::NotAvailable("turn this body's faces and edges in separate steps".into()));
    }
    let body_of = |id: ItemId| s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)));
    for (id, list) in &faces {
        let count = s.kernel.face_count(&body_of(*id)?.shape)?;
        if let Some(f) = list.iter().find(|f| **f >= count) {
            return Err(EngineError::BadParams(format!("body {} has no face {f}", id.0)));
        }
    }
    for (id, edge) in &edges {
        if !body_of(*id)?.mesh.edge_ids.contains(edge) {
            return Err(EngineError::BadParams(format!("body {} has no edge {edge}", id.0)));
        }
    }
    Ok((faces, edges))
}

/// A mirrored copy stays linked to what it mirrors (as the reference's mirror keeps its result): when a line of the
/// sketch lies on the mirror line, each mirrored point gets a Symmetric constraint about it, and circles and arcs an
/// Equal one. Copies of curves that came apart (a rectangle into sides) aren't linked.
fn link_mirror(s: &mut Session, sketch: ItemId, ents: &[u32], before: usize, o: DVec2, n: DVec2) {
    use shapecraft_doc::constraints::{Element, points};
    let Some(sk) = s.doc.sketch_mut(sketch) else { return };
    let size = sk.entities.iter().flat_map(points).fold(1.0f64, |m, p| m.max(p.length()));
    let tol = size * 1e-7;
    let on_axis = |p: DVec2| (p - o).dot(n).abs() < tol;
    let Some(axis) =
        sk.entities.iter().position(|e| matches!(e, SketchEntity::Line { a, b } if on_axis(*a) && on_axis(*b) && a.distance(*b) > tol))
    else {
        return;
    };
    if sk.entities.len() != before + ents.len() {
        return;
    }
    let mirror = |p: DVec2| p - n * (2.0 * (p - o).dot(n));
    let mut added = Vec::new();
    for (k, &i) in ents.iter().enumerate() {
        let j = before + k;
        if i as usize == axis {
            continue;
        }
        let (Some(src), Some(dst)) = (sk.entities.get(i as usize), sk.entities.get(j)) else { continue };
        let (ps, pd) = (points(src), points(dst));
        for (ki, p) in ps.iter().enumerate() {
            if on_axis(*p) {
                continue;
            }
            if let Some(kj) = pd.iter().position(|q| q.distance(mirror(*p)) < tol * 10.0) {
                added.push(Constraint::Symmetric {
                    a: Element::Point { entity: i, index: ki as u32 },
                    b: Element::Point { entity: j as u32, index: kj as u32 },
                    axis: Element::Segment { entity: axis as u32, index: 0 },
                });
            }
        }
        if matches!(src, SketchEntity::Circle { .. } | SketchEntity::Arc { .. }) {
            added.push(Constraint::Equal { a: Element::Curve { entity: i }, b: Element::Curve { entity: j as u32 } });
        }
    }
    let mut all = sk.constraints.clone();
    all.extend(added);
    // Only kept when the sketch still holds together with them.
    if shapecraft_doc::constraints::error(&sk.entities, &all) < tol.max(1e-9) * 100.0 {
        sk.constraints = all;
    }
}

pub(super) fn mirror(s: &mut Session, p: &Params) -> Result<Value> {
    let (origin, normal) =
        if p.has("plane") { face_frame(s, &p.parse::<Value>("plane")?)? } else { (p.vec3("origin")?, p.vec3("normal")?) };
    let copy = p.bool_or("copy", true);
    if let Some(sel) = selected_entities(s, p) {
        let pl = sketch_plane_of(s, sel.0)?;
        if normal.dot(pl.normal()).abs() > 1e-6 * normal.length().max(1e-12) {
            return Err(EngineError::NotAvailable("pick a mirror line or plane across the sketch".into()));
        }
        let n = DVec2::new(normal.dot(pl.x), normal.dot(pl.y))
            .try_normalize()
            .ok_or_else(|| EngineError::BadParams("normal must not be zero".into()))?;
        let o = pl.to_local(origin);
        // Reflection across the line through o perpendicular to n.
        let lin = glam::DMat2::from_cols(DVec2::X - n * (2.0 * n.x), DVec2::Y - n * (2.0 * n.y));
        let m = DAffine2::from_mat2_translation(lin, o - lin * o);
        let (sketch, ents) = (sel.0, sel.1.clone());
        let before = s.doc.sketch(sketch).map_or(0, |k| k.entities.len());
        let out = sketch_xform(s, sel, &[m], copy, false)?;
        if copy {
            link_mirror(s, sketch, &ents, before, o, n);
        }
        return Ok(out);
    }
    let ids = if p.has("items") {
        p.ids("items")?
    } else if p.has("faces") {
        Vec::new()
    } else {
        selected_bodies(s)
    };
    let features = if p.has("faces") { mirrored_faces(s, p, &ids, origin, normal)? } else { Vec::new() };
    if ids.is_empty() && features.is_empty() {
        return Err(EngineError::NotAvailable("select bodies or faces to mirror".into()));
    }
    let mut made = Vec::new();
    for id in &ids {
        let m = Moved::of(s, *id, &reflection(origin, normal), |sh| Ok(s.kernel.mirror(sh, origin, normal)?))?;
        if copy {
            made.push(add_moved(s, m)?.0);
        } else {
            put_moved(s, *id, m)?;
        }
    }
    for (body, faces) in &features {
        mirror_faces(s, *body, faces, origin, normal, copy)?;
    }
    if !features.is_empty() {
        // The changed bodies' faces are numbered anew.
        s.selection.retain(|pk| !matches!(pk, Pick::Face { .. }));
    }
    Ok(json!({ "bodies": made }))
}

/// The faces `mirror` was asked to mirror, checked before anything changes: a finite plane, bodies that exist, faces
/// that belong to them. One entry per body, in the order the bodies first appear; its faces keep their order, without
/// repeats. Those of a body that is mirrored whole are dropped.
fn mirrored_faces(s: &Session, p: &Params, whole: &[ItemId], origin: DVec3, normal: DVec3) -> Result<Vec<(ItemId, Vec<u32>)>> {
    #[derive(serde::Deserialize)]
    struct Faces {
        body: ItemId,
        faces: Vec<u32>,
    }
    let length = normal.length();
    if !origin.is_finite() || !length.is_finite() || length < 1e-12 {
        return Err(EngineError::BadParams("a mirror needs a finite origin and a finite normal that isn't zero".into()));
    }
    let mut merged: Vec<(ItemId, Vec<u32>)> = Vec::new();
    for f in p.parse::<Vec<Faces>>("faces")? {
        if whole.contains(&f.body) || f.faces.is_empty() {
            continue;
        }
        let at = merged.iter().position(|(b, _)| *b == f.body).unwrap_or_else(|| {
            merged.push((f.body, Vec::new()));
            merged.len() - 1
        });
        for n in f.faces {
            if !merged[at].1.contains(&n) {
                merged[at].1.push(n);
            }
        }
    }
    let body_of = |id: ItemId| s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)));
    for id in whole {
        body_of(*id)?;
    }
    for (id, list) in &merged {
        let b = body_of(*id)?;
        no_meshes(s, &[*id], "Mirroring faces")?;
        let count = s.kernel.face_count(&b.shape)?;
        if let Some(f) = list.iter().find(|f| **f >= count) {
            return Err(EngineError::BadParams(format!("body {} has no face {f}", id.0)));
        }
    }
    Ok(merged)
}

/// Mirrors `faces` of `body` across the plane as one feature, within the same body: with `copy` a second one is made,
/// without it the feature leaves its old place.
fn mirror_faces(s: &mut Session, body: ItemId, faces: &[u32], origin: DVec3, normal: DVec3, copy: bool) -> Result<()> {
    let shape = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?.shape.clone();
    let refused = || EngineError::NotAvailable("the mirrored faces don't land on their body".into());
    let volume = |sh: &Shape| s.kernel.mass_props(sh).map(|m| m.volume);
    let tiny = 1e-9 * volume(&shape)?.abs().max(1.0);
    let FaceFeature { without, added, cut } = face_feature(s, &shape, faces, copy)?;
    let mut out = if copy { shape.clone() } else { without };
    for (op, piece) in [(BoolOp::Subtract, cut), (BoolOp::Union, added)] {
        let Some(piece) = piece else { continue };
        let next = s.kernel.boolean(op, &out, &s.kernel.mirror(&piece, origin, normal)?)?;
        if (volume(&next)? - volume(&out)?).abs() <= tiny {
            return Err(refused());
        }
        out = next;
    }
    // Pieces that came apart, or a feature that landed on its own place.
    let differs = |a: &Shape, b: &Shape| s.kernel.boolean(BoolOp::Subtract, a, b).and_then(|d| volume(&d)).is_ok_and(|v| v > tiny);
    if s.kernel.solids(&out)?.len() != s.kernel.solids(&shape)?.len() || !(differs(&shape, &out) || differs(&out, &shape)) {
        return Err(refused());
    }
    set_body_shape(s, body, out)
}

/// Where each copy of a grid goes: every cell but the first, which is the original. The first direction runs
/// fastest. Each step is (the gap between neighbours, how many along it).
fn grid_offsets(steps: &[(DVec3, usize)]) -> Vec<DVec3> {
    let mut cells = vec![DVec3::ZERO];
    for &(gap, count) in steps {
        cells = (0..count).flat_map(|k| cells.iter().map(move |&c| c + gap * k as f64)).collect();
    }
    cells.into_iter().skip(1).collect()
}

/// The single-direction form: (unit direction, the gap between neighbours, how many with the original).
fn single_direction(s: &Session, p: &Params) -> Result<(DVec3, f64, usize)> {
    let dir = p.vec3("direction")?.try_normalize().ok_or_else(|| EngineError::BadParams("direction must not be zero".into()))?;
    let spacing = p.f64("spacing")?;
    let count = count_param(s, p, "count", 0.0)?;
    if !(2.0..=500.0).contains(&count) {
        return Err(EngineError::BadParams("count must be 2–500".into()));
    }
    Ok((dir, spacing, count as usize))
}

/// Whether a distance is the gap between neighbours (false) or the span from the first to the last (true).
fn is_total(p: &Params) -> Result<bool> {
    match p.opt_str("distance_type") {
        None | Some("spacing") => Ok(false),
        Some("total") => Ok(true),
        Some(other) => Err(EngineError::BadParams(format!("distance_type is spacing or total, not {other:?}"))),
    }
}

/// The most a linear pattern makes, the original included; also the most along one direction.
const PATTERN_MAX_COUNT: usize = 500;

/// A linear pattern's directions, each as (the gap between neighbours, how many along it with the original).
/// `directions` gives three, along X, Y and Z; without it the single `direction` gives one.
fn linear_steps(s: &Session, p: &Params) -> Result<Vec<(DVec3, usize)>> {
    if !p.has("directions") {
        let (dir, spacing, count) = single_direction(s, p)?;
        // Shown on the card only: `spacing` is always the gap between neighbours.
        is_total(p)?;
        return Ok(vec![(dir * spacing, count)]);
    }
    let entries = p
        .raw("directions")
        .and_then(Value::as_array)
        .filter(|a| a.len() == 3)
        .ok_or_else(|| EngineError::BadParams("directions must be three entries, for X, Y and Z".into()))?;
    let mut steps = Vec::with_capacity(3);
    let mut cells = 1;
    for (entry, axis) in entries.iter().zip(DVec3::AXES) {
        let e = Params::with_variables(entry, &s.doc.variables);
        // An expression may land a hair off a whole number.
        let typed = e.f64("count")?;
        let count = typed.round();
        if (typed - count).abs() > 1e-9 || !(1.0..=PATTERN_MAX_COUNT as f64).contains(&count) {
            return Err(EngineError::BadParams("each direction's quantity must be 1 to 500".into()));
        }
        let count = count as usize;
        let distance = e.f64("distance")?;
        let total = is_total(&e)?;
        let gap = if total && count > 1 { distance / (count - 1) as f64 } else { distance };
        // With no distance its copies would sit on the original: it adds nothing, whatever its quantity.
        let count = if gap.abs() < 1e-9 { 1 } else { count };
        steps.push((axis * gap, count));
        cells *= count;
    }
    if cells < 2 {
        return Err(EngineError::BadParams("give a direction a quantity above 1 to make more than one copy".into()));
    }
    if cells > PATTERN_MAX_COUNT {
        return Err(EngineError::BadParams(format!("the pattern makes {cells} copies; at most 500")));
    }
    Ok(steps)
}

pub(super) fn pattern(s: &mut Session, p: &Params) -> Result<Value> {
    // Sketch curves repeat along one direction.
    if let Some(sel) = selected_entities(s, p) {
        let (dir, spacing, count) = single_direction(s, p)?;
        let pl = sketch_plane_of(s, sel.0)?;
        let d = DVec2::new(dir.dot(pl.x), dir.dot(pl.y)) * spacing;
        let maps: Vec<DAffine2> = (1..count).map(|i| DAffine2::from_translation(d * i as f64)).collect();
        return sketch_xform(s, sel, &maps, true, true);
    }
    let steps = linear_steps(s, p)?;
    // Where the tool's arrows stand: kept with the step, the copies don't depend on it.
    if p.has("pivot") {
        p.vec3("pivot")?;
    }
    let offsets = grid_offsets(&steps);
    let count = offsets.len() + 1;
    let place = |s: &Session, piece: &Shape, _center: DVec3, i: usize| -> Result<Shape> {
        let by = i.checked_sub(1).and_then(|i| offsets.get(i)).ok_or_else(|| EngineError::BadParams(format!("no copy {i}")))?;
        Ok(s.kernel.translate(piece, *by)?)
    };
    // Moved copies keep facing one way, so they are checked as Uniform ones: each must land clear of the others.
    if p.has("faces") || (!p.has("items") && s.selection.iter().any(|pk| matches!(pk, Pick::Face { .. }))) {
        return pattern_faces(s, p, count, true, &place);
    }
    let ids = if p.has("items") { p.ids("items")? } else { selected_bodies(s) };
    if ids.is_empty() {
        return Err(EngineError::NotAvailable("select bodies to pattern".into()));
    }
    let op = pattern_op(p)?;
    if let Some(op) = op {
        no_meshes(s, &ids, "A combined pattern")?;
        return pattern_combine(s, p, op, &ids, count, &place);
    }
    let mut made = Vec::new();
    for id in &ids {
        if s.doc.body(*id).is_some_and(|b| b.is_mesh()) {
            for &by in &offsets {
                let moved = Moved::of(s, *id, &translation(by), |sh| Ok(s.kernel.translate(sh, by)?))?;
                made.push(add_moved(s, moved)?.0);
            }
            continue;
        }
        let b = s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
        let original = b.shape.clone();
        for &by in &offsets {
            let copy = s.kernel.translate(&original, by)?;
            made.push(add_body(s, copy)?.0);
        }
    }
    Ok(json!({ "bodies": made }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_offsets_run_the_first_direction_fastest() {
        let steps = [(DVec3::X, 2), (DVec3::Y, 2), (DVec3::Z, 1)];
        assert_eq!(grid_offsets(&steps), [DVec3::X, DVec3::Y, DVec3::X + DVec3::Y]);
        assert_eq!(grid_offsets(&[(DVec3::X * 2.0, 3)]), [DVec3::X * 2.0, DVec3::X * 4.0]);
        assert!(grid_offsets(&[(DVec3::X, 1), (DVec3::Y, 1)]).is_empty());
    }
}
