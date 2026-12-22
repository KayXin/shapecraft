//! The Shapr3D round trip: importing a `.shapr` project (its extrudes and finishes redone as our steps) and
//! exporting back into its history or as a fresh project.

use serde_json::{Value, json};
use shapecraft_doc::{Pick, Sketch, SketchEntity, SketchPlane};

use super::export::write_file;
use super::import::{MAX_SHAPR_BYTES, add_bodies, add_meshed_body, read_up_to};
use super::path_param;
use crate::{EngineError, Params, Result, Session};

/// A Shapr3D project's current solids as bodies, named and foldered like its Items list.
pub(super) fn import_shapr(s: &mut Session, path: &std::path::Path) -> Result<Value> {
    let bad = |e: String| EngineError::BadParams(e);
    s.stage("Reading the project file…", 0);
    if std::fs::metadata(path).map_err(|e| bad(format!("{}: {e}", path.display())))?.len() > MAX_SHAPR_BYTES {
        return Err(bad("the file is too large to import".into()));
    }
    let project = shapecraft_shapr::Project::open(path).map_err(|e| bad(e.to_string()))?;
    if project.bodies.len() > 10_000 {
        return Err(bad("that project has too many bodies to import".into()));
    }
    let mut ids = Vec::new();
    // Bodies whose geometry the kernel couldn't rebuild: named in the result (the app says how many) rather than
    // losing the whole project to one of them.
    let mut failed: Vec<String> = project.unreadable.clone();
    // Imported bodies by the `HistoryNames` id of their Items-list name, for the folder tree to place them.
    let mut by_name = std::collections::HashMap::<i64, shapecraft_doc::ItemId>::new();
    let mut links = Vec::new();
    // A body Shapr3D extruded from one of its sketches can come back as an Extrude step of ours (after this
    // import), so its distance and draft stay editable and go back into Shapr3D's step. Only for the project the
    // exports go back into, and only bodies outside folders (for now).
    // A project saved in an older .shapr layout has nothing to take edits back into: it comes in as it
    // is, and saving it as .shapr writes a new project.
    let linking = s.doc.shapr.is_none() && project.patchable;
    let made_by = |node: i64| project.bodies.iter().filter(|b| b.step == Some(node)).count();
    let mut deferred = Vec::new();
    // The kernel's work on each body (rebuilding, triangulating, measuring) is most of an import's time and each
    // body's is its own: done ahead, on several cores.
    s.stage("Rebuilding the bodies…", project.bodies.len() as u64);
    let mut ready = prepare(s, &project.bodies, linking);
    let mut prints = std::collections::HashMap::new();
    let mut sketch_ids = Vec::new();
    let mut sketch_links = Vec::new();
    let mut construction_ids = Vec::new();
    // Shapr3D curve id → (our sketch, entity index), to find an extrude's profile among our regions.
    let mut curve_entity: std::collections::HashMap<i64, (shapecraft_doc::ItemId, u32)> = std::collections::HashMap::new();
    // Items come in the order their steps made them, so the Items list (newest first) reads as Shapr3D's does.
    let at = |node: Option<i64>| node.and_then(|n| project.steps.iter().position(|st| st.node == n)).unwrap_or(usize::MAX);
    type Item<'a> = std::result::Result<(usize, &'a shapecraft_shapr::Body), &'a shapecraft_shapr::Sketch>;
    let mut order: Vec<(usize, Item)> = project.bodies.iter().enumerate().map(|(i, b)| (at(b.step), Ok((i, b)))).collect();
    order.extend(project.sketches.iter().take(10_000).map(|k| (at(project.sketch_step(k.id)), Err(k))));
    order.sort_by_key(|(i, _)| *i);
    s.stage("Adding bodies and sketches…", order.len() as u64);
    for (_, item) in order {
        s.progress_step();
        match item {
            Ok((index, body)) => {
                let op = body.step.and_then(|n| project.steps.iter().find(|st| st.node == n)).map(|st| st.op.as_str());
                if let Some(id) = import_construction(s, body, op) {
                    construction_ids.push(id.0);
                    if let Some(name_id) = body.item_name_id {
                        by_name.insert(name_id, id);
                    }
                    continue;
                }
                // Our own copy of a body (stashed when we wrote the file) is exact: one whose extrude a later step
                // changes is taken as it is rather than redone (redoing that later step may not take here).
                let stashed = body.partition.is_none() && body.import.is_none();
                let extrude = body
                    .step
                    .filter(|_| linking && body.folder.is_empty())
                    .and_then(|n| project.extrudes.iter().find(|e| e.node == n && made_by(n) == 1))
                    .filter(|e| !(stashed && e.used_later));
                match extrude {
                    Some(e) => deferred.push((index, body, e)),
                    None => match add_shapr_body(s, body, ready.get_mut(index).and_then(Option::take), &mut links, &mut prints) {
                        Ok(made) => {
                            // An older project's folders list its solids directly (they have no steps to link).
                            if let (true, Some(name_id), Some(&id)) = (project.legacy, body.item_name_id, made.first()) {
                                by_name.entry(name_id).or_insert(id);
                            }
                            ids.extend(made)
                        }
                        Err(e) => failed.push(format!("{}: {e}", body.name.as_deref().unwrap_or("a body"))),
                    },
                }
            }
            Err(sk) => {
                let v = |a: [f64; 3]| glam::DVec3::from_array(a);
                let (Some(n), Some(x)) = (v(sk.normal).try_normalize(), v(sk.u).try_normalize()) else { continue };
                let plane = SketchPlane { origin: v(sk.origin), x, y: n.cross(x) };
                let id = s.doc.alloc_id();
                let mut sketch = Sketch::new(id, sk.name.chars().take(200).collect(), plane, None);
                sketch.visible = !sk.hidden;
                // .shapr files keep an ellipse as two control-point halves: those pairs come in as one ellipse.
                let ellipses = ellipse_pairs(&sk.curves);
                // Curve index → our entity, for curves that come in as exactly one line, arc or circle.
                let mut one_to_one: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
                for (k, curve) in sk.curves.iter().enumerate() {
                    if let Some(&first) = ellipses.get(&k)
                        && first != k
                    {
                        if let Some(&at) = curve_entity.get(&curve_id(&sk.curves[first])) {
                            curve_entity.insert(curve_id(curve), at);
                        }
                        continue;
                    }
                    let made = match ellipses.get(&k).and_then(|_| ellipses_of(&sk.curves, k, &ellipses)) {
                        Some(e) => vec![(e, curve_construction(curve))],
                        None => sketch_entities(curve),
                    };
                    if let [(SketchEntity::Line { .. } | SketchEntity::Arc { .. } | SketchEntity::Circle { .. }, _)] = made.as_slice() {
                        one_to_one.insert(k, sketch.entities.len() as u32);
                    }
                    for (n, (entity, construction)) in made.into_iter().enumerate() {
                        if construction {
                            sketch.construction.insert(sketch.entities.len() as u32);
                        }
                        if n == 0 {
                            curve_entity.insert(curve_id(curve), (id, sketch.entities.len() as u32));
                        }
                        sketch.entities.push(entity);
                    }
                }
                sketch.constraints = imported_constraints(&sketch.entities, &sk.constraints, &one_to_one);
                if let Some(&name_id) = project.sketch_items.get(&sk.id) {
                    by_name.insert(name_id, id);
                }
                sketch_links.push(shapecraft_doc::ShaprSketch { sketch: id, id: sk.id, circles: circles_of(&sketch) });
                s.doc.sketches.push(sketch);
                sketch_ids.push(id.0);
            }
        }
    }
    let mut pictures = std::collections::HashMap::new();
    for pic in project.pictures.iter().take(1000) {
        if let Some(id) = import_picture(s, pic) {
            construction_ids.push(id.0);
            pictures.insert(pic.key.as_str(), id);
        }
    }
    for c in project.construction.iter().take(10_000) {
        if let Some((id, name_id)) = legacy_construction(s, c) {
            construction_ids.push(id.0);
            by_name.insert(name_id, id);
        }
    }
    s.stage("Finding sketch regions…", 0);
    s.refresh_regions();
    s.stage("Redoing extrudes…", 0);
    let mut redone = 0;
    for (index, body, e) in deferred {
        let sketch = sketch_links.iter().find(|l| l.id == e.sketch).map(|l| l.sketch);
        match sketch.and_then(|k| matching_region(s, k, body, e).map(|r| (k, r))) {
            Some((sketch, (region, subs, size))) => {
                redone += 1;
                if !s.replaying {
                    s.followups.push(Followup {
                        sketch,
                        region,
                        distance: e.distance,
                        draft: e.draft,
                        symmetric: e.symmetric,
                        name: body.name.clone(),
                        color: body.color,
                        hidden: body.hidden,
                        node: e.node,
                        fillet: e.fillet.as_ref().map(|f| Round {
                            node: f.node,
                            size,
                            kind: f.kind,
                            subs,
                            total: (f.kind == shapecraft_shapr::Finish::OffsetTotal).then_some(f.radius - size),
                        }),
                    });
                }
            }
            None => match add_shapr_body(s, body, ready.get_mut(index).and_then(Option::take), &mut links, &mut prints) {
                Ok(made) => ids.extend(made),
                Err(e) => failed.push(format!("{}: {e}", body.name.as_deref().unwrap_or("a body"))),
            },
        }
    }
    let mut filed = Vec::new();
    for (name_id, id) in links.iter().filter_map(|(id, _, name_id)| name_id.map(|n| (n, *id))) {
        by_name.insert(name_id, id);
        let body = project.bodies.iter().find(|b| b.item_name_id == Some(name_id));
        if let Some(filed_as) = body.and_then(|b| b.filed_as) {
            filed.push((filed_as, id));
        }
    }
    for (name_id, id) in filed {
        by_name.entry(name_id).or_insert(id);
    }
    // The file's own folder tree, in the order the file lists it — not the paths each body carries, which only know
    // where it sits, and came out in step order. After the deferred bodies, so those that came in as they are find
    // their folders too.
    s.stage("Building the folder tree…", 0);
    let sketches = sketch_links.iter().map(|l| (l.id, l.sketch)).collect();
    let made_folders = import_named_folders(s, &project, &Listed { by_name, sketches, pictures });
    // A file Shapr3D hasn't opened since we wrote it keeps no solids for its own steps (Shapr3D rebuilds them): its
    // simple extrudes are redone from their profiles instead, or those bodies would be missing.
    if linking && !project.bodies.iter().any(|b| b.partition.is_some()) {
        for e in project.extrudes.iter().filter(|e| !e.used_later && !project.bodies.iter().any(|b| b.step == Some(e.node))) {
            let Some((sketch, region)) = profile_region(s, e, &curve_entity) else { continue };
            redone += 1;
            if !s.replaying {
                let item = e.item.as_ref();
                s.followups.push(Followup {
                    sketch,
                    region,
                    distance: e.distance,
                    draft: e.draft,
                    symmetric: e.symmetric,
                    name: item.map(|i| i.name.clone()),
                    color: item.and_then(|i| i.color),
                    hidden: item.is_some_and(|i| i.hidden),
                    node: e.node,
                    fillet: None,
                });
            }
        }
    }
    // The first Shapr3D project brought into this one is remembered, so exports go back into its history.
    let linked = linking;
    s.stage("Linking back to the file…", 0);
    if linked {
        let mut refs = Vec::new();
        for (id, step, item_name_id) in links {
            let Some(b) = s.doc.body(id) else { continue };
            let (color, hidden) = (b.appearance.as_ref().map(|a| a.color), !b.visible);
            let print = match (prints.remove(&id), &b.facets) {
                (Some(print), _) => print,
                (None, Some(f)) => (facets_print(f), true),
                (None, None) => fingerprint_within(s, &b.shape.clone())?,
            };
            refs.push(shapecraft_doc::ShaprBody {
                body: id,
                step,
                item_name_id,
                name: b.name.clone(),
                fingerprint: print.0,
                mesh_fingerprint: print.1,
                color,
                hidden,
                extrude: None,
            });
        }
        s.doc.shapr = Some(shapecraft_doc::ShaprLink {
            file: std::sync::Arc::new(read_up_to(path, MAX_SHAPR_BYTES)?),
            bodies: refs,
            sketches: sketch_links,
            construction: construction_ids.iter().map(|&i| shapecraft_doc::ItemId(i)).collect(),
        });
    }
    s.selection = ids.iter().map(|&body| Pick::Body { body }).collect();
    // A file we wrote brings its own steps back, when it opens into an empty project (as Shapr3D's "New Project").
    let empty = s.doc.history.is_empty() && s.doc.sketches.len() == sketch_ids.len() && s.doc.planes.is_empty() && s.doc.axes.is_empty();
    let adopting = !s.replaying && empty && failed.is_empty();
    if adopting && let Some(h) = project.own_history.as_deref().and_then(|j| serde_json::from_str::<OwnHistory>(j).ok()) {
        s.adopt = Some(h);
    }
    // Shapr3D's steps go under the Import step (bookkeeping steps without a name are left out, as Shapr3D lists them).
    s.stages_done();
    s.shapr_steps =
        project.steps.iter().filter(|st| !st.name.is_empty()).take(100_000).map(|st| [st.name.clone(), st.op.clone()]).collect();
    Ok(
        json!({ "bodies": ids.iter().map(|i| i.0).collect::<Vec<_>>(), "folders": made_folders, "sketches": sketch_ids, "construction": construction_ids, "steps": project.steps.len(), "linked": linked, "extrudes": redone, "unreadable": failed }),
    )
}

/// One of a Shapr3D project's bodies as it is, named, coloured, shown or hidden, and noted for its folder and link.
fn add_shapr_body(
    s: &mut Session,
    body: &shapecraft_shapr::Body,
    ready: Option<shapecraft_kernel::Result<Ready>>,
    links: &mut Vec<(shapecraft_doc::ItemId, i64, Option<i64>)>,
    prints: &mut std::collections::HashMap<shapecraft_doc::ItemId, (Vec<f64>, bool)>,
) -> Result<Vec<shapecraft_doc::ItemId>> {
    let made = match &body.mesh {
        // A facet body (an imported STL kept as a mesh in the file): it stays a mesh body here too.
        Some(m) if body.brep.faces.is_empty() => {
            let (pts, idx) = crate::formats::weld(&m.points, &m.triangles);
            match shapecraft_doc::Facets::new(pts, &idx) {
                Some(f) => {
                    let name = body.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Mesh body 01".into());
                    vec![crate::cmd::model::add_mesh_body(s, f, name)?]
                }
                None => Vec::new(),
            }
        }
        _ => {
            let (made, faces) = match ready {
                Some(ready) => {
                    let ready = ready?;
                    let id = add_meshed_body(s, ready.shape, ready.mesh, body.name.as_deref());
                    if let Some(print) = ready.print {
                        prints.insert(id, print);
                    }
                    (vec![id], ready.faces)
                }
                None => {
                    let (shape, faces) = build_shape(s.kernel.as_ref(), &body.brep)?;
                    (add_bodies(s, vec![shape], body.name.as_deref())?, faces)
                }
            };
            // Faces painted their own colour in the file keep it, on the faces the kernel made of them.
            let painted: Vec<(u32, [f32; 3])> =
                body.brep.faces.iter().zip(&faces).filter_map(|(f, at)| Some(((*at)?, f.color?))).take(10_000).collect();
            if let ([id], false) = (made.as_slice(), painted.is_empty())
                && let Some(b) = s.doc.body_mut(*id)
            {
                b.face_colors = painted;
            }
            made
        }
    };
    if let (Some(step), [id]) = (body.step, made.as_slice()) {
        links.push((*id, step, body.item_name_id));
    }
    for &id in &made {
        if let (Some(c), Some(b)) = (body.color, s.doc.body_mut(id)) {
            b.appearance = Some(imported_colour(c));
        }
        if let (true, Some(b)) = (body.hidden, s.doc.body_mut(id)) {
            b.visible = false;
        }
    }
    Ok(made)
}

/// What came in, by what a folder's children call it.
#[derive(Default)]
struct Listed<'a> {
    /// Bodies, planes and axes (and an older project's sketches) by the `HistoryNames` id of their Items-list name.
    by_name: std::collections::HashMap<i64, shapecraft_doc::ItemId>,
    /// Sketches by their id in the file.
    sketches: std::collections::HashMap<i64, shapecraft_doc::ItemId>,
    /// Pictures by their key.
    pictures: std::collections::HashMap<&'a str, shapecraft_doc::ItemId>,
}

/// The file's own folder tree, read straight from the root's `NamedChildren`: a folder's children are its
/// subfolders and its items, in the order the file lists them, and that order is kept. A child names a sketch by its
/// id, a picture by its key and anything else by one of its metadata rows. Items no folder child names stay loose at
/// the top, and an item two folders both list sits in the first that does.
fn import_named_folders(s: &mut Session, project: &shapecraft_shapr::Project, listed: &Listed) -> Vec<u64> {
    let Some(root) = project.folders.iter().find(|f| f.name == "root") else {
        // No tree to read (an older or trimmed file): each body's own folder path, as before.
        let paths = project
            .bodies
            .iter()
            .filter(|b| !b.folder.is_empty())
            .filter_map(|b| b.item_name_id.and_then(|n| listed.by_name.get(&n)).map(|id| (b.folder.clone(), vec![*id])))
            .collect();
        return import_folder_tree(s, paths);
    };
    let mut walk =
        TreeWalk { project, listed, placed: Default::default(), opened: Default::default(), made: Vec::new(), listed_in_order: Vec::new() };
    for (id, ty) in &root.children {
        walk.child(s, id, *ty, None, 0);
    }
    // The file lists them oldest first, the Items list newest first.
    walk.listed_in_order.reverse();
    s.doc.order_items(&walk.listed_in_order);
    walk.made
}

/// Where the walk of a file's folder tree has got to: bodies already placed, folders already made (a file that
/// lists a folder twice, or inside itself, makes it once), and the folders made, in order.
struct TreeWalk<'a> {
    project: &'a shapecraft_shapr::Project,
    listed: &'a Listed<'a>,
    placed: std::collections::HashSet<shapecraft_doc::ItemId>,
    opened: std::collections::HashSet<&'a str>,
    made: Vec<u64>,
    /// Everything found, folders too, as the file lists it.
    listed_in_order: Vec<shapecraft_doc::ItemId>,
}

impl<'a> TreeWalk<'a> {
    fn child(&mut self, s: &mut Session, id: &'a str, ty: i64, parent: Option<shapecraft_doc::ItemId>, depth: usize) {
        if depth > 100 {
            return;
        }
        let project = self.project;
        match ty {
            // A subfolder: made, hung under its parent, and its children walked.
            0 => {
                let Some(f) = project.folders.iter().find(|f| f.id == id) else { return };
                if !self.opened.insert(f.id.as_str()) {
                    return;
                }
                let fid = s.doc.alloc_id();
                s.doc.folders.push(shapecraft_doc::Folder {
                    id: fid,
                    name: f.name.chars().take(200).collect(),
                    items: Vec::new(),
                    visible: !f.hidden,
                });
                self.made.push(fid.0);
                self.listed_in_order.push(fid);
                if let Some(parent) = parent
                    && let Some(pf) = s.doc.folders.iter_mut().find(|f| f.id == parent)
                {
                    pf.items.push(fid);
                }
                for (child, child_ty) in &f.children {
                    self.child(s, child, *child_ty, Some(fid), depth + 1);
                }
            }
            2 => {
                let sketch = id.parse().ok().and_then(|n: i64| self.listed.sketches.get(&n));
                self.place(s, sketch.copied(), parent);
            }
            5 => self.place(s, self.listed.pictures.get(id).copied(), parent),
            // Anything else: the imported item whose Items-list name the child points at.
            6 => {
                for name in project.item_by_meta.get(id).into_iter().flatten() {
                    self.place(s, self.listed.by_name.get(name).copied(), parent);
                }
            }
            _ => {}
        }
    }

    /// Files an item under a folder, the first time it's listed.
    fn place(&mut self, s: &mut Session, item: Option<shapecraft_doc::ItemId>, parent: Option<shapecraft_doc::ItemId>) {
        let Some(item) = item.filter(|&i| self.placed.insert(i)) else { return };
        self.listed_in_order.push(item);
        if let Some(parent) = parent
            && let Some(folder) = s.doc.folders.iter_mut().find(|f| f.id == parent)
        {
            folder.items.push(item);
        }
    }
}

/// A body the kernel has rebuilt and triangulated, with its fingerprint when it was asked for and could be had.
struct Ready {
    shape: shapecraft_kernel::Shape,
    mesh: shapecraft_kernel::Mesh,
    print: Option<(Vec<f64>, bool)>,
    /// Which of the shape's faces each of the body's faces became (only worked out for a body with painted faces).
    faces: Vec<Option<u32>>,
}

/// A body's shape, and (when some of its faces have their own colour) which of the shape's faces each became.
fn build_shape(
    kernel: &dyn shapecraft_kernel::Kernel,
    brep: &shapecraft_kernel::brep::Brep,
) -> shapecraft_kernel::Result<(shapecraft_kernel::Shape, Vec<Option<u32>>)> {
    if brep.faces.iter().any(|f| f.color.is_some()) { kernel.from_brep_faces(brep) } else { Ok((kernel.from_brep(brep)?, Vec::new())) }
}

/// Each exact body rebuilt, triangulated and (with `prints`, those a step made) measured, on up to eight cores: one
/// slot per body, empty for a mesh body. A body that is an earlier one in a different place is that one's shape placed:
/// large projects are mostly copies (1661 of one's 3017 bodies, with seven tenths of its faces).
fn prepare(s: &Session, bodies: &[shapecraft_shapr::Body], prints: bool) -> Vec<Option<shapecraft_kernel::Result<Ready>>> {
    use shapecraft_doc::project::in_parallel;
    let kernel: &dyn shapecraft_kernel::Kernel = s.kernel.as_ref();
    let deflection = shapecraft_doc::project::deflection();
    let progress = s.progress.clone();
    if bodies.len() < 2 || std::thread::available_parallelism().map_or(1, std::num::NonZero::get) < 2 {
        return bodies.iter().map(|_| None).collect();
    }
    let build_body = |body: &shapecraft_shapr::Body| -> shapecraft_kernel::Result<Ready> {
        let (shape, faces) = build_shape(kernel, &body.brep)?;
        let mesh = kernel.tessellate(&shape, deflection)?;
        let print = (prints && body.step.is_some()).then(|| print_within(kernel, &shape).ok()).flatten();
        Ok(Ready { shape, mesh, print, faces })
    };
    let step = || {
        if let Some(p) = &progress {
            p.step();
        }
    };
    let wanted = |body: &shapecraft_shapr::Body| !(body.mesh.is_some() && body.brep.faces.is_empty());
    let painted = |body: &shapecraft_shapr::Body| body.brep.faces.iter().any(|f| f.color.is_some());
    let mut by_plan: std::collections::HashMap<_, Vec<usize>> = std::collections::HashMap::new();
    let copy_of: Vec<Option<(usize, shapecraft_kernel::Place)>> = bodies
        .iter()
        .enumerate()
        .map(|(i, body)| {
            if !wanted(body) {
                return None;
            }
            let alike = by_plan.entry((body.brep.plan(), painted(body), body.step.is_some())).or_default();
            let found = alike.iter().find_map(|&of| Some((of, bodies.get(of)?.brep.motion_to(&body.brep)?)));
            // (Many of one plan that are all different, like a font's letters, would have each compared with every other.)
            if found.is_none() && alike.len() < 200 {
                alike.push(i);
            }
            found
        })
        .collect();
    let mut out = in_parallel(bodies.len(), |i| {
        let body = bodies.get(i).filter(|b| wanted(b) && copy_of.get(i).is_some_and(Option::is_none))?;
        let built = build_body(body);
        step();
        Some(built)
    });
    let place = |of: &Ready, at: &shapecraft_kernel::Place| -> Option<Ready> {
        let shape = kernel.placed(&of.shape, at).ok()??;
        let print = match &of.print {
            Some(print) => Some(moved_print(kernel, &shape, print, at)?),
            None => None,
        };
        Some(Ready { shape, mesh: of.mesh.placed(at), print, faces: of.faces.clone() })
    };
    let copies = in_parallel(bodies.len(), |i| {
        let (of, at) = copy_of.get(i)?.as_ref()?;
        let built = match out.get(*of) {
            Some(Some(Ok(of))) => place(of, at).map(Ok),
            _ => None,
        };
        let built = built.or_else(|| bodies.get(i).map(build_body));
        step();
        built
    });
    for (slot, copy) in out.iter_mut().zip(copies) {
        if copy.is_some() {
            *slot = copy;
        }
    }
    out
}

/// The fingerprint ([`print_within`]) of a copy, from the one it's a copy of; only its bounds are measured, when it's
/// turned.
fn moved_print(
    kernel: &dyn shapecraft_kernel::Kernel,
    shape: &shapecraft_kernel::Shape,
    (of, rough): &(Vec<f64>, bool),
    at: &shapecraft_kernel::Place,
) -> Option<(Vec<f64>, bool)> {
    let [volume, area, faces, cx, cy, cz, x0, y0, z0, x1, y1, z1] = <[f64; 12]>::try_from(of.as_slice()).ok()?;
    let v = glam::DVec3::new;
    let (min, max) = if at.rot == glam::DMat3::IDENTITY {
        (v(x0, y0, z0) + at.shift, v(x1, y1, z1) + at.shift)
    } else if *rough {
        let b = kernel.bounds_mesh(shape).ok()?;
        (b.min, b.max)
    } else {
        match kernel.bounds_within(shape, EXACT_SECONDS).ok()? {
            (b, false) => (b.min, b.max),
            (_, true) => return print_within(kernel, shape).ok(),
        }
    };
    let c = at.rot * v(cx, cy, cz) + at.shift;
    let print = [volume, area, faces].into_iter().chain(c.to_array()).chain(min.to_array()).chain(max.to_array()).collect();
    Some((print, *rough))
}

/// Construction partitions share the file's B-rep storage, but are planes/axes in Items, never solid bodies.
fn import_construction(s: &mut Session, body: &shapecraft_shapr::Body, op: Option<&str>) -> Option<shapecraft_doc::ItemId> {
    use shapecraft_kernel::brep::Surface;
    let name = body.name.as_deref().unwrap_or("Construction").chars().take(200).collect();
    match op? {
        op if op.starts_with("CreateCGPlane") => {
            let Surface::Plane { origin, normal, x } = body.brep.surfaces.first()? else { return None };
            let n = normal.try_normalize()?;
            let x = (*x - n * x.dot(n)).try_normalize()?;
            let origin = if body.brep.vertices.is_empty() {
                *origin
            } else {
                body.brep.vertices.iter().sum::<glam::DVec3>() / body.brep.vertices.len() as f64
            };
            let size = body.brep.vertices.iter().map(|p| (*p - origin).length() * 2.0).fold(1.0, f64::max) / 2.0_f64.sqrt();
            let id = s.doc.alloc_id();
            s.doc.planes.push(shapecraft_doc::ConstructionPlane {
                id,
                name,
                plane: SketchPlane { origin, x, y: n.cross(x) },
                size: size.clamp(1.0, 1e6),
                visible: !body.hidden,
            });
            Some(id)
        }
        op if op.starts_with("CreateCGAxis") => {
            let a = *body.brep.vertices.first()?;
            let b = *body.brep.vertices.get(1)?;
            let dir = (b - a).try_normalize()?;
            let id = s.doc.alloc_id();
            s.doc.axes.push(shapecraft_doc::ConstructionAxis {
                id,
                name,
                origin: (a + b) / 2.0,
                dir,
                length: a.distance(b).clamp(1.0, 1e6),
                visible: !body.hidden,
            });
            Some(id)
        }
        _ => None,
    }
}

/// A construction plane or axis an older project keeps as its own row.
fn legacy_construction(s: &mut Session, c: &shapecraft_shapr::Construction) -> Option<(shapecraft_doc::ItemId, i64)> {
    use shapecraft_shapr::Construction;
    let v = |a: [f64; 3]| Some(glam::DVec3::from_array(a)).filter(|v| v.is_finite() && v.length() < 1e9);
    match c {
        Construction::Plane { name, hidden, origin, normal, x, size, item_name_id } => {
            let n = v(*normal)?.try_normalize()?;
            let x = v(*x).and_then(|x| (x - n * x.dot(n)).try_normalize()).unwrap_or_else(|| n.any_orthonormal_vector());
            let id = s.doc.alloc_id();
            s.doc.planes.push(shapecraft_doc::ConstructionPlane {
                id,
                name: name.chars().take(200).collect(),
                plane: SketchPlane { origin: v(*origin)?, x, y: n.cross(x) },
                size: size.clamp(1.0, 1e6),
                visible: !hidden,
            });
            Some((id, *item_name_id))
        }
        Construction::Axis { name, hidden, start, vector, item_name_id } => {
            let (a, d) = (v(*start)?, v(*vector)?);
            let dir = d.try_normalize()?;
            let id = s.doc.alloc_id();
            s.doc.axes.push(shapecraft_doc::ConstructionAxis {
                id,
                name: name.chars().take(200).collect(),
                origin: a + d / 2.0,
                dir,
                length: d.length().clamp(1.0, 1e6),
                visible: !hidden,
            });
            Some((id, *item_name_id))
        }
    }
}

pub(super) fn import_folder_tree(s: &mut Session, folders: Vec<(Vec<String>, Vec<shapecraft_doc::ItemId>)>) -> Vec<u64> {
    let mut paths = std::collections::BTreeMap::<Vec<String>, shapecraft_doc::ItemId>::new();
    let mut made = Vec::new();
    for (path, items) in folders {
        let mut parent = None;
        for depth in 1..=path.len() {
            let key = path[..depth].to_vec();
            let id = match paths.get(&key) {
                Some(id) => *id,
                None => {
                    let id = s.doc.alloc_id();
                    s.doc.folders.push(shapecraft_doc::Folder {
                        id,
                        name: path[depth - 1].chars().take(200).collect(),
                        items: Vec::new(),
                        visible: true,
                    });
                    paths.insert(key, id);
                    made.push(id.0);
                    if let Some(parent) = parent
                        && let Some(f) = s.doc.folders.iter_mut().find(|f| f.id == parent)
                    {
                        f.items.push(id);
                    }
                    id
                }
            };
            parent = Some(id);
        }
        if let Some(parent) = parent
            && let Some(f) = s.doc.folders.iter_mut().find(|f| f.id == parent)
        {
            f.items.extend(items);
        }
    }
    made
}

fn imported_colour(c: [f32; 3]) -> shapecraft_doc::Appearance {
    shapecraft_doc::Appearance { name: "Imported Color".into(), color: c, ..Default::default() }
}

/// The region of our sketch whose extrude, as Shapr3D's step says, makes exactly the body Shapr3D made; for a
/// rounded extrude the edges our fillet rounds (empty: all of them) and its size, for an offset one the face pushed
/// and by how much.
fn matching_region(
    s: &Session,
    sketch: shapecraft_doc::ItemId,
    body: &shapecraft_shapr::Body,
    e: &shapecraft_shapr::ExtrudeStep,
) -> Option<(u32, Vec<u32>, f64)> {
    use shapecraft_shapr::Finish;
    let sk = s.doc.sketch(sketch)?;
    let target = s.kernel.from_brep(&body.brep).ok()?;
    // A body too slow to measure exactly can't be matched within 0.1%: it comes in as it is.
    let (want, mesh) = fingerprint_within(s, &target).ok()?;
    if mesh {
        return None;
    }
    let dir = sk.plane.normal() * e.distance;
    // Shapr3D's drafted curved walls come out a little leaner than an exact taper (n4: 394.212 mm³ against
    // 394.237), so close within 0.1% counts.
    // A rounded extrude is compared without its face count: corners where three fillets meet may be patched
    // with other faces than Shapr3D's.
    let skip = if e.fillet.as_ref().is_some_and(|f| matches!(f.kind, Finish::Fillet | Finish::Chamfer)) { Some(2) } else { None };
    let same = |a: &[f64], b: &[f64]| {
        a.len() == b.len()
            && a.iter().zip(b).enumerate().all(|(i, (x, y))| Some(i) == skip || (x - y).abs() <= 1e-3 * x.abs().max(y.abs()).max(1.0))
    };
    sk.regions().iter().take(64).find_map(|r| {
        let block = crate::cmd::model::extrude_block(s, std::slice::from_ref(&r.face), dir, e.draft.to_radians(), e.symmetric).ok()?;
        let Some(f) = &e.fillet else {
            return fingerprint(s, &block).is_ok_and(|got| same(&got, &want)).then_some((r.index, Vec::new(), 0.0));
        };
        let matches = |shape: shapecraft_kernel::Result<shapecraft_kernel::Shape>| {
            shape.ok().and_then(|x| fingerprint(s, &x).ok()).is_some_and(|got| same(&got, &want))
        };
        if matches!(f.kind, Finish::Offset | Finish::OffsetTotal) {
            // One flat face pushed: by the step's distance, or (a total thickness) by what the volume gained over
            // the face's area says.
            let grown = want.first()? - s.kernel.mass_props(&block).ok()?.volume;
            return (0..s.kernel.face_count(&block).ok()?.min(256)).find_map(|i| {
                s.kernel.face_plane(&block, i).ok()??;
                let d = match f.kind {
                    Finish::Offset => f.radius,
                    _ => grown / s.kernel.measure(&block, shapecraft_kernel::SubShape::Face(i)).ok()?.0,
                };
                (d.is_finite() && d != 0.0 && matches(s.kernel.offset_faces(&block, &[i], d))).then_some((r.index, vec![i], d))
            });
        }
        let count = s.kernel.edge_count(&block).ok()?.min(4096);
        let chamfer = f.kind == Finish::Chamfer;
        let round = |edges: &[u32]| match (chamfer, edges.is_empty()) {
            (true, true) => s.kernel.chamfer_edges(&block, &(0..count).collect::<Vec<_>>(), f.radius),
            (true, false) => s.kernel.chamfer_edges(&block, edges, f.radius),
            (false, true) => s.kernel.fillet_all_edges(&block, f.radius),
            (false, false) => s.kernel.fillet_edges(&block, edges, f.radius),
        };
        if matches(round(&[])) {
            return Some((r.index, Vec::new(), f.radius));
        }
        // Chosen edges: a rounded or bevelled edge of ours lies off Shapr3D's body (by about 0.4 r, or 0.7 of a
        // chamfer's distance, on a square corner).
        let edges: Vec<u32> = (0..count)
            .filter(|&i| {
                s.kernel
                    .distance(&block, shapecraft_kernel::SubShape::Edge(i), &target, shapecraft_kernel::SubShape::Whole)
                    .is_ok_and(|d| d.distance > 0.1 * f.radius)
            })
            .collect();
        (!edges.is_empty() && matches(round(&edges))).then_some((r.index, edges, f.radius))
    })
}

/// The region of our sketch that is an extrude's profile: the one cell its outline's curves alone enclose, found
/// among the sketch's regions by area and centre.
fn profile_region(
    s: &Session,
    e: &shapecraft_shapr::ExtrudeStep,
    curve_entity: &std::collections::HashMap<i64, (shapecraft_doc::ItemId, u32)>,
) -> Option<(shapecraft_doc::ItemId, u32)> {
    let picked: Vec<(shapecraft_doc::ItemId, u32)> =
        e.outline.iter().chain(&e.hole_curves).map(|c| curve_entity.get(c).copied()).collect::<Option<_>>()?;
    let sketch = picked.first()?.0;
    let sk = s.doc.sketch(sketch)?;
    let mut alone = Sketch::new(sk.id, String::new(), sk.plane, None);
    alone.entities = picked.iter().filter_map(|(_, i)| sk.entities.get(*i as usize).cloned()).collect();
    let cells = crate::compute_regions(s.kernel.as_ref(), &alone);
    // With holes, the profile is the cell that has them all (the holes themselves are cells too).
    let cell = if e.holes {
        cells.iter().max_by_key(|c| c.loops().len())?
    } else {
        let [cell] = cells.as_slice() else { return None };
        cell
    };
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0);
    let region = sk
        .regions()
        .iter()
        .find(|r| close(r.area, cell.area) && close(r.centroid.x, cell.centroid.x) && close(r.centroid.y, cell.centroid.y))?;
    Some((sketch, region.index))
}

/// A Shapr3D sketch curve's id.
fn curve_id(c: &shapecraft_shapr::SketchCurve) -> i64 {
    use shapecraft_shapr::SketchCurve as C;
    match c {
        C::Circle { id, .. }
        | C::Line { id, .. }
        | C::Arc { id, .. }
        | C::Spline { id, .. }
        | C::Nurbs { id, .. }
        | C::Other { id, .. } => *id,
    }
}

fn curve_construction(c: &shapecraft_shapr::SketchCurve) -> bool {
    use shapecraft_shapr::SketchCurve as C;
    match c {
        C::Circle { construction, .. }
        | C::Line { construction, .. }
        | C::Arc { construction, .. }
        | C::Spline { construction, .. }
        | C::Nurbs { construction, .. } => *construction,
        C::Other { .. } => false,
    }
}

/// A one-span control-point curve that is half an ellipse, as .shapr files hold them: its centre, the half axis from
/// the start to the end (`u`, the start is centre − u) and the other half axis (`v`, the curve bulges that way).
fn half_ellipse(c: &shapecraft_shapr::SketchCurve) -> Option<(glam::DVec2, glam::DVec2, glam::DVec2)> {
    let shapecraft_shapr::SketchCurve::Nurbs { degree, poles, weights, knots, .. } = c else { return None };
    let [p0, p1, p2, p3] = poles.as_slice() else { return None };
    let v2 = glam::DVec2::from_array;
    let (p0, p1, p2, p3) = (v2(*p0), v2(*p1), v2(*p2), v2(*p3));
    let (c, u, v) = ((p0 + p3) / 2.0, (p3 - p0) / 2.0, (p1 - p0) / 2.0);
    let size = u.length().max(v.length());
    if size < 1e-9
        || u.length() < 1e-9
        || v.length() < 1e-9
        || u.dot(v).abs() > 1e-6 * size * size
        || (p2 - p3).distance(p1 - p0) > 1e-6 * size
    {
        return None;
    }
    // Every point of it on the ellipse with those axes.
    let (t0, t1) = (*knots.get(*degree)?, *knots.get(poles.len())?);
    let on = (0..=8).all(|i| {
        shapecraft_shapr::nurbs_at(*degree, poles, weights, knots, t0 + (t1 - t0) * i as f64 / 8.0).is_some_and(|p| {
            let d = v2(p) - c;
            let (a, b) = (d.dot(u) / u.length_squared(), d.dot(v) / v.length_squared());
            (a * a + b * b - 1.0).abs() < 1e-6
        })
    });
    on.then_some((c, u, v))
}

/// Curves (by index) that pair up into whole ellipses: each maps to the first of its pair.
fn ellipse_pairs(curves: &[shapecraft_shapr::SketchCurve]) -> std::collections::HashMap<usize, usize> {
    let halves: Vec<(usize, (glam::DVec2, glam::DVec2, glam::DVec2))> =
        curves.iter().enumerate().take(20_000).filter_map(|(k, c)| half_ellipse(c).map(|h| (k, h))).collect();
    let mut out = std::collections::HashMap::new();
    for (i, &(a, (ca, ua, va))) in halves.iter().enumerate() {
        if out.contains_key(&a) {
            continue;
        }
        let size = ua.length().max(va.length());
        let same = |p: glam::DVec2, q: glam::DVec2| p.distance(q) <= 1e-6 * size;
        let twin = halves[i + 1..].iter().find(|&&(b, (cb, ub, vb))| {
            !out.contains_key(&b)
                && curve_construction(&curves[a]) == curve_construction(&curves[b])
                && same(ca, cb)
                && same(ua, -ub)
                && same(va, -vb)
        });
        if let Some(&(b, _)) = twin {
            out.insert(a, a);
            out.insert(b, a);
        }
    }
    out
}

/// The ellipse made by the pair starting at curve `k`.
fn ellipses_of(
    curves: &[shapecraft_shapr::SketchCurve],
    k: usize,
    pairs: &std::collections::HashMap<usize, usize>,
) -> Option<SketchEntity> {
    (pairs.get(&k) == Some(&k)).then_some(())?;
    let (c, u, v) = half_ellipse(&curves[k])?;
    Some(SketchEntity::Ellipse { center: c, rx: u.length(), ry: v.length(), angle: u.y.atan2(u.x) })
}

/// One of a .shapr sketch's curves as our entities (a control-point curve may become several pieces).
fn sketch_entities(curve: &shapecraft_shapr::SketchCurve) -> Vec<(SketchEntity, bool)> {
    match curve {
        shapecraft_shapr::SketchCurve::Nurbs { degree, poles, weights, knots, construction, .. } => {
            nurbs_entities(*degree, poles, weights, knots).into_iter().map(|e| (e, *construction)).collect()
        }
        _ => sketch_entity(curve).into_iter().collect(),
    }
}

/// A control-point curve as our entities: split at its corners (knots repeated `degree` times or more), each piece a
/// line when it is straight, else a control-point spline that follows it within a hundred-thousandth of its size.
fn nurbs_entities(degree: usize, poles: &[[f64; 2]], weights: &[f64], knots: &[f64]) -> Vec<SketchEntity> {
    let n = poles.len();
    let (Some(&t0), Some(&t1)) = (knots.get(degree), knots.get(n)) else { return Vec::new() };
    if t1 <= t0 {
        return Vec::new();
    }
    let at = |t: f64| shapecraft_shapr::nurbs_at(degree, poles, weights, knots, t).map(glam::DVec2::from_array);
    // Corners: inner knot values repeated `degree` times or more.
    let mut cuts = vec![t0];
    let mut i = degree + 1;
    while i < n {
        let k = knots[i];
        let run = knots[i..n].iter().take_while(|&&x| x == k).count();
        if run >= degree && k > t0 && k < t1 {
            cuts.push(k);
        }
        i += run.max(1);
    }
    cuts.push(t1);
    let mut out = Vec::new();
    for w in cuts.windows(2).take(5_000) {
        let (a, b) = (w[0], w[1]);
        let (Some(pa), Some(pb)) = (at(a), at(b)) else { continue };
        let samples: Vec<glam::DVec2> = (0..=16).filter_map(|i| at(a + (b - a) * i as f64 / 16.0)).collect();
        let chord = pb - pa;
        let len = chord.length();
        let straight = len > 1e-9 && samples.iter().all(|p| (*p - pa).perp_dot(chord).abs() / len <= 1e-7 * len.max(1.0));
        if straight {
            out.push(SketchEntity::Line { a: pa, b: pb });
        } else if samples.iter().any(|p| p.distance(pa) > 1e-9) {
            let fit = shapecraft_doc::sketch_curve::control_poles(|u| at(a + (b - a) * u).unwrap_or(pa), pa, pb);
            out.push(SketchEntity::ControlSpline { poles: fit });
        }
    }
    out
}

/// A Shapr3D Extrude to redo as our own step once the import is logged.
pub(crate) struct Followup {
    sketch: shapecraft_doc::ItemId,
    region: u32,
    distance: f64,
    draft: f64,
    symmetric: bool,
    name: Option<String>,
    color: Option<[f32; 3]>,
    hidden: bool,
    node: i64,
    /// A Shapr3D Fillet, Chamfer or Offset Face on the extruded body.
    fillet: Option<Round>,
}

/// A Shapr3D Fillet (radius) or Chamfer (distance) on these edges of an extruded body (empty: every edge), or an
/// Offset Face (our distance) of these faces.
pub(crate) struct Round {
    node: i64,
    size: f64,
    kind: shapecraft_shapr::Finish,
    subs: Vec<u32>,
    /// A total-thickness offset: Shapr3D's total less our distance.
    total: Option<f64>,
}

/// Redoes a Shapr3D import's extrudes as steps of ours (each its own History step, named and coloured as in
/// Shapr3D) and links each body to the Extrude it stands for.
pub(crate) fn run_followups(s: &mut Session, todo: Vec<Followup>) {
    for f in todo {
        let sides = if f.symmetric { "symmetric" } else { "one" };
        let params =
            json!({ "sketch": f.sketch.0, "region": f.region, "distance": f.distance, "draft": f.draft, "sides": sides, "result": "new" });
        let Some(body) = s.execute("extrude", &params).ok().and_then(|o| o.value["body"].as_u64()).map(shapecraft_doc::ItemId) else {
            continue;
        };
        let step = s.doc.history.last().map(|h| h.label.clone()).unwrap_or_default();
        let fillet = match &f.fillet {
            Some(r) => match match r.kind {
                shapecraft_shapr::Finish::Chamfer => s.execute("chamfer", &json!({ "body": body.0, "distance": r.size, "edges": r.subs })),
                shapecraft_shapr::Finish::Fillet => s.execute("fillet", &json!({ "body": body.0, "radius": r.size, "edges": r.subs })),
                _ => s.execute("offset_face", &json!({ "body": body.0, "faces": r.subs, "distance": r.size })),
            } {
                Ok(_) => Some((r.node, s.doc.history.last().map(|h| h.label.clone()).unwrap_or_default())),
                // Not rounded here: the body can't stand for Shapr3D's, so it goes back as a plain one.
                Err(_) => None,
            },
            None => None,
        };
        if let Some(name) = &f.name {
            let _ = s.execute("rename", &json!({ "item": body.0, "name": name }));
        }
        if let Some(c) = f.color {
            let a = imported_colour(c);
            let _ = s.execute(
                "set_appearance",
                &json!({ "items": [body.0], "appearance": { "name": a.name, "color": a.color, "metal": a.metal, "gloss": a.gloss } }),
            );
        }
        if f.hidden {
            let _ = s.execute("show_hide", &json!({ "items": [body.0], "visible": false }));
        }
        let Some(b) = s.doc.body(body).map(|b| (b.name.clone(), b.appearance.as_ref().map(|a| a.color), !s.doc.item_shown(b.id))) else {
            continue;
        };
        let Ok(shape) = crate::cmd::model::working_shape(s, body, false) else { continue };
        let b = (b.0, shape, b.1, b.2);
        let Ok((fp, mesh_fingerprint)) = fingerprint_within(s, &b.1) else { continue };
        if let Some(link) = s.doc.shapr.as_mut() {
            let extrude = (f.fillet.is_none() || fillet.is_some()).then_some(shapecraft_doc::ShaprExtrude {
                node: f.node,
                step,
                fillet,
                total: f.fillet.as_ref().and_then(|r| r.total),
            });
            link.bodies.push(shapecraft_doc::ShaprBody {
                body,
                step: f.node,
                item_name_id: None,
                name: b.0,
                fingerprint: fp,
                mesh_fingerprint,
                color: b.2,
                hidden: b.3,
                extrude,
            });
        }
    }
}

/// The distance and draft of our step standing for a Shapr3D Extrude, and the size of our fillet, chamfer or face
/// offset standing for the Shapr3D step after it (as Shapr3D measures it), when those steps alone shape the body (so
/// the change can go into Shapr3D's steps).
fn extrude_edit(s: &Session, r: &shapecraft_doc::ShaprBody) -> Option<(f64, f64, Option<f64>)> {
    let x = r.extrude.as_ref()?;
    let live = |label: &str, kind: &str| {
        s.doc.history.iter().position(|h| h.label == label && h.kind == kind && !h.suppressed && h.error.is_none())
    };
    let at = live(&x.step, "extrude")?;
    let fillet_at = match &x.fillet {
        Some((_, label)) => Some(live(label, "fillet").or_else(|| live(label, "chamfer")).or_else(|| live(label, "offset_face"))?),
        None => None,
    };
    let related = s.related_steps(&[r.body], &[])?;
    if related.iter().enumerate().any(|(i, &on)| on && i != at && Some(i) != fillet_at && !s.doc.history[i].quiet) {
        return None;
    }
    let field = |at: usize, command: &str, key: &str| {
        let feature = crate::history::feature(command)?;
        feature.fields.iter().find(|f| f.key == key).map(|f| crate::history::value(&s.doc.history[at], f, &s.doc.variables))
    };
    let radius = match fillet_at {
        Some(i) if s.doc.history[i].kind == "chamfer" => Some(field(i, "chamfer", "distance")?),
        Some(i) if s.doc.history[i].kind == "offset_face" => Some(field(i, "offset_face", "distance")? + x.total.unwrap_or(0.0)),
        Some(i) => Some(field(i, "fillet", "radius")?),
        None => None,
    };
    Some((field(at, "extrude", "distance")?, field(at, "extrude", "draft")?, radius))
}

/// A sketch's circles as (center, radius), in entity order.
fn circles_of(sk: &Sketch) -> Vec<([f64; 2], f64)> {
    sk.entities
        .iter()
        .filter_map(|e| match e {
            SketchEntity::Circle { center, radius } => Some((center.to_array(), *radius)),
            _ => None,
        })
        .collect()
}

/// One of Shapr3D's sketch curves as our entity, with its construction flag.
fn sketch_entity(curve: &shapecraft_shapr::SketchCurve) -> Option<(SketchEntity, bool)> {
    use shapecraft_shapr::SketchCurve as C;
    let v = glam::DVec2::from_array;
    match curve {
        C::Circle { center, radius, construction, .. } => {
            Some((SketchEntity::Circle { center: v(*center), radius: *radius }, *construction))
        }
        C::Line { a, b, construction, .. } => Some((SketchEntity::Line { a: v(*a), b: v(*b) }, *construction)),
        C::Arc { center, start, end, construction, .. } => {
            let (c, s, e) = (v(*center), v(*start), v(*end));
            let r = (s - c).length();
            let a0 = (s - c).y.atan2((s - c).x);
            let mut a1 = (e - c).y.atan2((e - c).x);
            if a1 <= a0 + 1e-12 {
                a1 += std::f64::consts::TAU;
            }
            let m = (a0 + a1) / 2.0;
            (r > 1e-9).then(|| (SketchEntity::Arc { a: s, mid: c + glam::DVec2::new(m.cos(), m.sin()) * r, b: e }, *construction))
        }
        C::Spline { points, poles, construction, .. } => {
            let e = if points.len() >= 2 {
                SketchEntity::Spline { points: points.iter().map(|p| v(*p)).collect() }
            } else {
                SketchEntity::ControlSpline { poles: poles.iter().map(|p| v(*p)).collect() }
            };
            Some((e, *construction))
        }
        C::Nurbs { .. } | C::Other { .. } => None,
    }
}

/// A sketch as Shapr3D's sketch rows describe it: lines, arcs, circles and fit splines (rectangles and polygons as
/// their sides, letters as their outlines).
fn shapr_sketch(sk: &Sketch) -> shapecraft_shapr::Sketch {
    use shapecraft_shapr::SketchCurve as C;
    let normal = sk.plane.x.cross(sk.plane.y).normalize_or_zero();
    let mut curves = Vec::new();
    let mut written: Vec<Option<Written>> = Vec::new();
    for (i, e) in sk.entities.iter().enumerate() {
        let first = curves.len();
        let mut reversed = false;
        let construction = sk.construction.contains(&(i as u32));
        let mut sides = |corners: &[glam::DVec2]| {
            for k in 0..corners.len() {
                curves.push(C::Line { id: 0, a: corners[k].to_array(), b: corners[(k + 1) % corners.len()].to_array(), construction });
            }
        };
        'entity: {
            match e {
                SketchEntity::Circle { center, radius } => {
                    curves.push(C::Circle { id: 0, center: center.to_array(), radius: *radius, construction })
                }
                SketchEntity::Line { a, b } => curves.push(C::Line { id: 0, a: a.to_array(), b: b.to_array(), construction }),
                SketchEntity::Rectangle { min, max } => {
                    sides(&[*min, glam::DVec2::new(max.x, min.y), *max, glam::DVec2::new(min.x, max.y)]);
                }
                SketchEntity::Polygon { center, radius, sides: n, angle, .. } => {
                    let n = (*n).clamp(3, 1000);
                    let corners: Vec<glam::DVec2> = (0..n)
                        .map(|k| *center + glam::DVec2::from_angle(angle + std::f64::consts::TAU * k as f64 / n as f64) * *radius)
                        .collect();
                    sides(&corners);
                }
                SketchEntity::Arc { a, mid, b } => {
                    let Some((c, _)) = shapecraft_doc::circle_through(*a, *mid, *b) else { break 'entity };
                    // .shapr arcs run counter-clockwise from start to end.
                    let ccw = (*mid - *a).perp_dot(*b - *mid) > 0.0;
                    reversed = !ccw;
                    let (start, end) = if ccw { (a, b) } else { (b, a) };
                    curves.push(C::Arc { id: 0, center: c.to_array(), start: start.to_array(), end: end.to_array(), construction });
                }
                SketchEntity::Spline { points } => {
                    curves.push(C::Spline { id: 0, points: points.iter().map(|p| p.to_array()).collect(), poles: Vec::new(), construction })
                }
                // As .shapr files keep an ellipse: two rational halves, each a control-point curve over a box.
                SketchEntity::Ellipse { center, rx, ry, angle } => {
                    let u = glam::DVec2::from_angle(*angle) * *rx;
                    let v = glam::DVec2::from_angle(*angle).perp() * *ry;
                    for (a, b) in [(*center - u, *center + u), (*center + u, *center - u)] {
                        let up = if a.distance(*center - u) < 1e-12 { v } else { -v };
                        let poles = [a, a + up * 2.0, b + up * 2.0, b].map(|p| p.to_array()).to_vec();
                        let third = 1.0 / 3.0;
                        let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
                        curves.push(C::Nurbs { id: 0, degree: 3, poles, weights: vec![1.0, third, third, 1.0], knots, construction });
                    }
                }
                // Our control-point splines are clamped uniform B-splines (cubic, or lower with fewer points).
                SketchEntity::ControlSpline { poles } => {
                    let n = poles.len();
                    if n < 2 {
                        break 'entity;
                    }
                    let degree = (n - 1).min(3);
                    let spans = n - degree;
                    let knots: Vec<f64> = (0..n + degree + 1).map(|i| (i as f64 - degree as f64).clamp(0.0, spans as f64)).collect();
                    let poles = poles.iter().map(|p| p.to_array()).collect();
                    curves.push(C::Nurbs { id: 0, degree, poles, weights: vec![1.0; n], knots, construction });
                }
                // Letters as the font draws them: one control-point curve per contour (corners where its pieces meet).
                SketchEntity::Text { origin, text, size, angle, font } => {
                    for contour in shapecraft_doc::text::pieces_in(font.as_deref(), text, *origin, *size, *angle) {
                        if curves.len() >= 50_000 {
                            break;
                        }
                        if let Some(c) = contour_curve(&contour, construction) {
                            curves.push(c);
                        }
                    }
                }
            }
        }
        let count = curves.len() - first;
        written.push((count > 0).then_some(Written { first, count, reversed }));
    }
    let constraints = exported_constraints(sk, &written);
    shapecraft_shapr::Sketch {
        id: 0,
        key: String::new(),
        name: sk.name.clone(),
        hidden: !sk.visible,
        origin: sk.plane.origin.to_array(),
        normal: normal.to_array(),
        u: sk.plane.x.to_array(),
        curves,
        constraints,
    }
}

/// A .shapr sketch's constraints as ours. Only constraints whose curves came in one for one are taken, and only
/// those that already hold on the curves as they came in: one meaning something slightly different here would
/// otherwise move the sketch the next time it is solved.
fn imported_constraints(
    es: &[SketchEntity],
    cs: &[shapecraft_shapr::SketchConstraint],
    entity: &std::collections::HashMap<usize, u32>,
) -> Vec<shapecraft_doc::Constraint> {
    use shapecraft_doc::{Along, Constraint as C, Element as E};
    use shapecraft_shapr::{PointRole as R, SketchConstraint as K, SketchPoint as P};
    let ent = |k: usize| entity.get(&k).copied();
    let part = |k: usize| -> Option<E> {
        let e = ent(k)?;
        match es.get(e as usize)? {
            SketchEntity::Line { .. } => Some(E::Segment { entity: e, index: 0 }),
            SketchEntity::Arc { .. } | SketchEntity::Circle { .. } => Some(E::Curve { entity: e }),
            _ => None,
        }
    };
    let seg = |k: usize| part(k).filter(|p| matches!(p, E::Segment { .. }));
    let pt = |p: P| -> Option<E> {
        match p {
            P::Origin => E::origin_at(glam::DVec2::ZERO),
            P::Of(k, role) => {
                let e = ent(k)?;
                let index = match (es.get(e as usize)?, role) {
                    (SketchEntity::Line { .. } | SketchEntity::Arc { .. }, R::Start) => 0,
                    (SketchEntity::Line { .. } | SketchEntity::Arc { .. }, R::End) => 1,
                    (SketchEntity::Arc { .. }, R::Center) | (SketchEntity::Circle { .. }, R::Center) => {
                        if matches!(es.get(e as usize)?, SketchEntity::Arc { .. }) { 2 } else { 0 }
                    }
                    _ => return None,
                };
                Some(E::Point { entity: e, index })
            }
        }
    };
    let size = es.iter().flat_map(|e| e.outline()).fold(1.0_f64, |m, p| m.max(p.abs().max_element()));
    let holds = |c: &C| shapecraft_doc::constraints::residuals(es, c).is_some_and(|r| r.iter().all(|x| x.abs() <= 1e-6 * size));
    let mut out: Vec<C> = Vec::new();
    for c in cs.iter().take(100_000) {
        let candidates: Vec<C> = (|| -> Option<Vec<C>> {
            Some(match *c {
                K::Coincident(a, b) => vec![C::Coincident { a: pt(a)?, b: pt(b)? }],
                K::Horizontal(l) => vec![C::Horizontal { a: seg(l)? }],
                K::Vertical(l) => vec![C::Vertical { a: seg(l)? }],
                K::Parallel(a, b) => vec![C::Parallel { a: seg(a)?, b: seg(b)? }],
                K::Perpendicular(a, b) => vec![C::Perpendicular { a: seg(a)?, b: seg(b)? }],
                K::Equal(a, b) => vec![C::Equal { a: part(a)?, b: part(b)? }],
                K::Tangent(a, b) => {
                    let (a, b) = (part(a)?, part(b)?);
                    let (a, b) = if matches!(b, E::Segment { .. }) { (b, a) } else { (a, b) };
                    vec![C::Tangent { a, b, inside: false }, C::Tangent { a, b, inside: true }]
                }
                K::OnCurve { curve, point } => vec![C::Coincident { a: pt(point)?, b: part(curve)? }],
                K::Midpoint { line, point } => vec![C::Midpoint { a: pt(point)?, b: seg(line)? }],
                K::Radius { curve, value } => {
                    vec![C::Radius { a: part(curve).filter(|p| matches!(p, E::Curve { .. }))?, value, spot: None }]
                }
                K::Distance { a, b, value, along } => {
                    let along = match along {
                        0 => Along::Horizontal,
                        1 => Along::Vertical,
                        _ => Along::Absolute,
                    };
                    match (a, b) {
                        (P::Of(k, R::Start), P::Of(j, R::End)) | (P::Of(k, R::End), P::Of(j, R::Start)) if k == j && seg(k).is_some() => {
                            vec![C::Distance { a: seg(k)?, value, along, spot: None }]
                        }
                        _ if along == Along::Absolute => vec![C::PointDistance { a: pt(a)?, b: pt(b)?, value, spot: None }],
                        _ => return None,
                    }
                }
                K::PointLine { point, line, value } => vec![C::PointDistance { a: pt(point)?, b: seg(line)?, value, spot: None }],
                K::LineLine { a, b, value } => vec![C::PointDistance { a: seg(a)?, b: seg(b)?, value, spot: None }],
                K::Angle { a, b, value, .. } => vec![C::Angle { a: seg(a)?, b: seg(b)?, value: value.to_degrees(), spot: None }],
                K::Symmetric { a, b, axis } => vec![C::Symmetric { a: pt(a)?, b: pt(b)?, axis: seg(axis)? }],
            })
        })()
        .unwrap_or_default();
        if let Some(c) = candidates.into_iter().find(|c| holds(c))
            && !out.contains(&c)
        {
            out.push(c);
        }
    }
    out
}

/// Where one of our sketch's parts went in the file: entity → (first curve index, how many, arc drawn reversed).
struct Written {
    first: usize,
    count: usize,
    reversed: bool,
}

/// Our constraints as .shapr constraint rows, for the curves `shapr_sketch` wrote (rectangles also get their sides' horizontal
/// and vertical constraints, as a rectangle there has). Ones with no counterpart there are left out.
fn exported_constraints(sk: &Sketch, written: &[Option<Written>]) -> Vec<shapecraft_shapr::SketchConstraint> {
    use shapecraft_doc::{Along, Constraint as C, Element as E};
    use shapecraft_shapr::{PointRole as R, SketchConstraint as K, SketchPoint as P};
    let at = |e: u32| written.get(e as usize).and_then(Option::as_ref).map(|w| (w, sk.entities.get(e as usize)));
    let curve = |el: E| -> Option<usize> {
        match el {
            E::Segment { entity, index } => {
                let (w, e) = at(entity)?;
                match e? {
                    SketchEntity::Line { .. } => Some(w.first),
                    SketchEntity::Rectangle { .. } | SketchEntity::Polygon { .. } => {
                        (index as usize).lt(&w.count).then_some(w.first + index as usize)
                    }
                    _ => None,
                }
            }
            E::Curve { entity } => {
                let (w, e) = at(entity)?;
                matches!(e?, SketchEntity::Arc { .. } | SketchEntity::Circle { .. }).then_some(w.first)
            }
            _ => None,
        }
    };
    let point = |el: E| -> Option<P> {
        match el {
            E::Origin { u: 0, v: 0 } => Some(P::Origin),
            E::Point { entity, index } => {
                let (w, e) = at(entity)?;
                let k = w.first;
                Some(match (e?, index) {
                    (SketchEntity::Line { .. }, 0) => P::Of(k, R::Start),
                    (SketchEntity::Line { .. }, 1) => P::Of(k, R::End),
                    (SketchEntity::Arc { .. }, 0) => P::Of(k, if w.reversed { R::End } else { R::Start }),
                    (SketchEntity::Arc { .. }, 1) => P::Of(k, if w.reversed { R::Start } else { R::End }),
                    (SketchEntity::Arc { .. }, 2) | (SketchEntity::Circle { .. }, 0) => P::Of(k, R::Center),
                    (SketchEntity::Rectangle { .. }, i @ 0..=3) => P::Of(k + i as usize, R::Start),
                    (SketchEntity::Polygon { .. }, i) if i >= 1 && (i as usize) <= w.count => P::Of(k + i as usize - 1, R::Start),
                    _ => return None,
                })
            }
            _ => None,
        }
    };
    let mut out = Vec::new();
    for (e, w) in written.iter().enumerate() {
        if let (Some(w), Some(SketchEntity::Rectangle { .. })) = (w, sk.entities.get(e)) {
            out.extend([K::Horizontal(w.first), K::Vertical(w.first + 1), K::Horizontal(w.first + 2), K::Vertical(w.first + 3)]);
        }
    }
    for c in sk.constraints.iter().flat_map(C::spelled_out) {
        let made = (|| -> Option<K> {
            Some(match c {
                C::Horizontal { a } => K::Horizontal(curve(a)?),
                C::Vertical { a } => K::Vertical(curve(a)?),
                C::Parallel { a, b } => K::Parallel(curve(a)?, curve(b)?),
                C::Perpendicular { a, b } => K::Perpendicular(curve(a)?, curve(b)?),
                C::Equal { a: a @ E::Segment { .. }, b: b @ E::Segment { .. } } => K::Equal(curve(a)?, curve(b)?),
                C::Coincident { a, b: b @ (E::Point { .. } | E::Origin { .. }) } => K::Coincident(point(a)?, point(b)?),
                C::Coincident { a, b } => K::OnCurve { curve: curve(b)?, point: point(a)? },
                C::Midpoint { a, b } => K::Midpoint { line: curve(b)?, point: point(a)? },
                C::Concentric { a, b } => {
                    let center = |el: E| match el {
                        E::Curve { entity } => point(E::Point {
                            entity,
                            index: if matches!(sk.entities.get(entity as usize), Some(SketchEntity::Arc { .. })) { 2 } else { 0 },
                        }),
                        _ => None,
                    };
                    K::Coincident(center(a)?, center(b)?)
                }
                C::Tangent { a, b, .. } => K::Tangent(curve(a)?, curve(b)?),
                C::Symmetric { a, b, axis } => K::Symmetric { a: point(a)?, b: point(b)?, axis: curve(axis)? },
                C::Distance { a: a @ E::Segment { .. }, value, along: Along::Absolute, .. } => {
                    let k = curve(a)?;
                    K::Distance { a: P::Of(k, R::Start), b: P::Of(k, R::End), value, along: 2 }
                }
                C::Radius { a, value, .. } => K::Radius { curve: curve(a)?, value },
                C::PointDistance { a, b: b @ (E::Point { .. } | E::Origin { .. }), value, .. } => {
                    K::Distance { a: point(a)?, b: point(b)?, value, along: 2 }
                }
                C::PointDistance { a: a @ E::Segment { .. }, b: b @ E::Segment { .. }, value, .. } => {
                    K::LineLine { a: curve(a)?, b: curve(b)?, value }
                }
                C::PointDistance { a, b, value, .. } => K::PointLine { point: point(a)?, line: curve(b)?, value },
                C::Angle { a, b, value, .. } => {
                    // The corner the two lines share, by their ends; if they share none, the angle is where they'd cross.
                    let ends = |el: E| {
                        shapecraft_doc::constraints::segments(sk.entities.get(el.entity() as usize)?)
                            .get(match el {
                                E::Segment { index, .. } => index as usize,
                                _ => 0,
                            })
                            .copied()
                    };
                    let (s, t) = (ends(a)?, ends(b)?);
                    let near = |p: glam::DVec2, q: glam::DVec2| p.distance(q) < 1e-6;
                    let corner = [(false, false), (false, true), (true, false), (true, true)]
                        .into_iter()
                        .find(|&(x, y)| near(if x { s.1 } else { s.0 }, if y { t.1 } else { t.0 }));
                    let (a_end, b_end) = corner.unwrap_or_default();
                    K::Angle { a: curve(a)?, b: curve(b)?, a_end, b_end, shared: corner.is_some(), value: value.to_radians() }
                }
                _ => return None,
            })
        })();
        out.extend(made);
    }
    out
}

/// The profile's outer loop and its holes (curve id, runs along the loop), the distance and whether it goes both ways.
type NativeExtrude = (Vec<(i64, bool)>, Vec<Vec<(i64, bool)>>, f64, bool, f64, Option<NativeFillet>);
/// The edges a fillet after the extrude rounds (by the faces each joins) and its radius.
type NativeFillet = (Vec<(shapecraft_shapr::write::ExtrudeFace, shapecraft_shapr::write::ExtrudeFace)>, f64);

/// A body this project made with one Extrude of one sketch profile and nothing since, as the format's own Extrude:
/// the profile's loops of whole curves (outer counter-clockwise, holes clockwise), the distance, whether it goes
/// both ways and the draft. `None` for anything else (several profiles, a body changed after, a profile not made of
/// whole curves), which goes as the body itself.
fn native_extrude(
    s: &Session,
    touches: Option<&[Vec<shapecraft_doc::ItemId>]>,
    body: shapecraft_doc::ItemId,
    written: &std::collections::HashMap<shapecraft_doc::ItemId, (shapecraft_shapr::Sketch, Vec<Option<i64>>)>,
) -> Option<NativeExtrude> {
    let touches = touches?;
    let steps: Vec<usize> =
        (0..s.doc.history.len()).filter(|&i| !s.doc.history[i].quiet && touches.get(i).is_some_and(|t| t.contains(&body))).collect();
    let (at, fillet_at) = match steps.as_slice() {
        [at] => (at, None),
        [at, f] if s.doc.history[*f].kind == "fillet" => (at, Some(*f)),
        _ => return None,
    };
    let step = &s.doc.history[*at];
    let [entry] = step.entries.as_slice() else { return None };
    if step.kind != "extrude" || entry.command != "extrude" || step.suppressed || step.error.is_some() {
        return None;
    }
    let p = &entry.params;
    if p.get("result").and_then(Value::as_str).is_some_and(|r| r != "new")
        || ["body", "face", "faces", "until", "to", "through_all", "start_offset", "object"]
            .iter()
            .any(|k| p.get(*k).is_some_and(|v| !v.is_null() && v != &json!(false) && v != &json!(0)))
    {
        return None;
    }
    // Several profiles made a body each: which one is this body's isn't told apart here.
    if p.get("regions").and_then(Value::as_array).is_some_and(|r| r.len() > 1) {
        return None;
    }
    let (sketch, region) = match (p.get("sketch").and_then(Value::as_u64), p.get("region").and_then(Value::as_u64), p.get("regions")) {
        (Some(k), Some(r), _) => (shapecraft_doc::ItemId(k), r as u32),
        (Some(k), None, Some(Value::Array(rs))) if rs.len() == 1 => (shapecraft_doc::ItemId(k), rs[0].as_u64()? as u32),
        _ => match entry.selection.as_slice() {
            [Pick::Region { sketch, region }] => (*sketch, *region),
            _ => return None,
        },
    };
    let field = |key: &str| {
        let feature = crate::history::feature("extrude")?;
        feature.fields.iter().find(|f| f.key == key).map(|f| crate::history::value(step, f, &s.doc.variables))
    };
    let distance = field("distance")?;
    let draft = field("draft").unwrap_or(0.0);
    if !distance.is_finite() || distance.abs() < 1e-9 || !draft.is_finite() || draft.abs() >= 89.0 {
        return None;
    }
    // A Two-Sided extrude (ShapeCraft Extras) has no .shapr form: its body goes out fixed.
    if p.get("sides").and_then(Value::as_str) == Some("two") {
        return None;
    }
    let symmetric = p.get("sides").and_then(Value::as_str) == Some("symmetric");
    let sk = s.doc.sketch(sketch)?;
    let reg = sk.regions().iter().find(|r| r.index == region)?;
    let loops = reg.loops();
    if loops.is_empty() || loops.len() > 200 {
        return None;
    }
    // The body is that profile pulled straight: its volume says so.
    // (With no draft: the area pulled straight; a drafted one is trusted to its own step.)
    if draft.abs() < 1e-12 && fillet_at.is_none() {
        let volume = s.kernel.mass_props(&s.doc.body(body)?.shape).ok()?.volume;
        let want = reg.area * distance.abs() * if symmetric { 2.0 } else { 1.0 };
        if (volume - want).abs() > 1e-6 * want.max(1.0) {
            return None;
        }
    }
    let (out, ids) = written.get(&sketch)?;
    let size = loops.iter().flatten().flat_map(|s| s.iter()).fold(1.0_f64, |m, p| m.max(p.abs().max_element()));
    let samples: Vec<Option<Vec<glam::DVec2>>> = out.curves.iter().map(curve_samples).collect();
    let mut used = std::collections::HashSet::new();
    let mut fins = Vec::new();
    for (k, lp) in loops.iter().enumerate() {
        // The outer loop runs counter-clockwise, holes clockwise.
        let fin = loop_fins(lp, &samples, ids, size, k == 0)?;
        if fin.iter().any(|f| !used.insert(f.0)) {
            return None;
        }
        fins.push(fin);
    }
    // A fillet after it: each rounded edge by the two faces it joined (one-sided extrudes, one radius).
    let fillet = match fillet_at {
        Some(f) => {
            let area = reg.area * distance.abs();
            Some(extrude_fillet(s, *at, f, body, sk, &fins, &samples, ids, distance, symmetric, (draft.abs() < 1e-12).then_some(area))?)
        }
        None => None,
    };
    let outer = fins.remove(0);
    // Same sign there (checked: a 5° draft makes the same volume on both sides).
    Some((outer, fins, distance, symmetric, draft.to_radians(), fillet))
}

/// A fillet step on an extruded body as the faces each of its edges joins, and its radius: the body is rebuilt as it
/// was after the extrude, and each edge found by a point on it (on a cap: at height 0 or the distance, over one
/// fin's curve; along a side: over the corner where two fins meet).
#[allow(clippy::too_many_arguments)]
fn extrude_fillet(
    s: &Session,
    extrude_at: usize,
    fillet_at: usize,
    body: shapecraft_doc::ItemId,
    sk: &Sketch,
    loops: &[Vec<(i64, bool)>],
    samples: &[Option<Vec<glam::DVec2>>],
    ids: &[Option<i64>],
    distance: f64,
    symmetric: bool,
    volume: Option<f64>,
) -> Option<(Vec<(shapecraft_shapr::write::ExtrudeFace, shapecraft_shapr::write::ExtrudeFace)>, f64)> {
    use shapecraft_shapr::write::ExtrudeFace as F;
    let step = &s.doc.history[fillet_at];
    let [entry] = step.entries.as_slice() else { return None };
    let p = &entry.params;
    if symmetric || entry.command != "fillet" || step.suppressed || step.error.is_some() || s.doc.history.len() > 300 {
        return None;
    }
    if p.get("radius2").is_some_and(|v| !v.is_null()) || p.get("continuity").and_then(Value::as_str).is_some_and(|c| c != "g1") {
        return None;
    }
    if p.get("body").and_then(Value::as_u64) != Some(body.0) {
        return None;
    }
    let radius = crate::history::feature("fillet")
        .and_then(|f| f.fields.iter().find(|x| x.key == "radius").map(|x| crate::history::value(step, x, &s.doc.variables)))?;
    let edges: Vec<u32> =
        p.get("edges")?.as_array()?.iter().map(|e| e.as_u64().and_then(|e| u32::try_from(e).ok())).collect::<Option<_>>()?;
    if edges.is_empty() || !(radius > 0.0 && radius.is_finite()) {
        return None;
    }
    // The body right after its extrude.
    let mut fresh = Session::new(s.kernel.clone(), &s.doc.name);
    fresh.doc.units = s.doc.units;
    fresh.doc.face_axes = s.doc.face_axes;
    fresh.doc.variables = s.doc.variables.clone();
    fresh.replay(s.doc.history[..=extrude_at].to_vec()).ok()?;
    let shape = fresh.doc.body(body)?.shape.clone();
    // That body is the profile pulled straight.
    if let Some(want) = volume {
        let got = s.kernel.mass_props(&shape).ok()?.volume;
        if (got - want).abs() > 1e-6 * want.max(1.0) {
            return None;
        }
    }
    // Fin k's curve, in loop order.
    let fin_curves: Vec<&Vec<glam::DVec2>> = loops
        .iter()
        .flatten()
        .map(|(id, _)| ids.iter().position(|x| *x == Some(*id)).and_then(|k| samples.get(k)?.as_ref()))
        .collect::<Option<_>>()?;
    let size = fin_curves.iter().flat_map(|c| c.iter()).fold(1.0_f64, |m, p| m.max(p.abs().max_element()));
    let tol = 1e-6 * size.max(distance.abs());
    let near_curve = |q: glam::DVec2, c: &[glam::DVec2]| {
        c.windows(2).any(|w| {
            let d = w[1] - w[0];
            let t = ((q - w[0]).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
            q.distance(w[0] + d * t) <= 2e-3 * size
        })
    };
    let ends = |c: &[glam::DVec2]| [c[0], c[c.len() - 1]];
    let n = sk.plane.normal();
    let mut out = Vec::new();
    for e in edges {
        let point = match s.kernel.edge_curve(&shape, e).ok()? {
            shapecraft_kernel::EdgeCurve::Line { a, b } => (a + b) / 2.0,
            shapecraft_kernel::EdgeCurve::Arc { mid, .. } => mid,
            shapecraft_kernel::EdgeCurve::Circle { center, normal, radius } => center + normal.any_orthonormal_vector() * radius,
            _ => return None,
        };
        let rel = point - sk.plane.origin;
        let h = rel.dot(n);
        let q = glam::DVec2::new(rel.dot(sk.plane.x), rel.dot(sk.plane.y));
        let on: Vec<usize> = (0..fin_curves.len()).filter(|&k| near_curve(q, fin_curves[k])).collect();
        let pair = if h.abs() <= tol {
            let [k] = on.as_slice() else { return None };
            (F::Side(*k), F::Start)
        } else if (h - distance).abs() <= tol {
            let [k] = on.as_slice() else { return None };
            (F::Side(*k), F::End)
        } else {
            // Along a side: the two fins whose curves end at this corner.
            let at: Vec<usize> =
                (0..fin_curves.len()).filter(|&k| ends(fin_curves[k]).iter().any(|c| c.distance(q) <= 2e-3 * size)).collect();
            match at.as_slice() {
                [a, b] => (F::Side(*a), F::Side(*b)),
                // The seam of a round side (a closed curve's own start and end): no edge there to round.
                [k] if {
                    let c = ends(fin_curves[*k]);
                    c[0].distance(c[1]) <= 1e-9 * size
                } =>
                {
                    continue;
                }
                _ => return None,
            }
        };
        out.push(pair);
    }
    Some((out, radius))
}

/// One boundary loop of a region as the written curves that lie on it, chained end to end and turned to run
/// counter-clockwise (`ccw`) or clockwise: (curve id, whether the curve runs along the loop). `None` when the loop
/// isn't made of whole curves.
fn loop_fins(
    lp: &[[glam::DVec2; 2]],
    samples: &[Option<Vec<glam::DVec2>>],
    ids: &[Option<i64>],
    size: f64,
    ccw: bool,
) -> Option<Vec<(i64, bool)>> {
    let on_loop = |p: glam::DVec2| {
        lp.iter().any(|[a, b]| {
            let d = *b - *a;
            let t = ((p - *a).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
            p.distance(*a + d * t) <= 2e-3 * size
        })
    };
    let mut pieces: Vec<(i64, Vec<glam::DVec2>)> = Vec::new();
    for (k, pts) in samples.iter().enumerate() {
        let Some(pts) = pts else { continue };
        if pts.iter().all(|&p| on_loop(p)) {
            pieces.push((ids.get(k).copied().flatten()?, pts.clone()));
        }
    }
    let first = pieces.first()?.clone();
    let mut chain = vec![(first.0, true, first.1)];
    let mut left: Vec<(i64, Vec<glam::DVec2>)> = pieces[1..].to_vec();
    let close = |a: glam::DVec2, b: glam::DVec2| a.distance(b) <= 1e-6 * size;
    while let Some(&end) = chain.last().and_then(|c| c.2.last()) {
        let Some(k) = left.iter().position(|(_, p)| close(p[0], end) || p.last().is_some_and(|q| close(*q, end))) else { break };
        let (id, pts) = left.remove(k);
        if close(pts[0], end) {
            chain.push((id, true, pts));
        } else {
            chain.push((id, false, pts.into_iter().rev().collect()));
        }
    }
    let start = chain.first()?.2[0];
    if !left.is_empty() || !close(*chain.last()?.2.last()?, start) {
        return None;
    }
    let ring: Vec<glam::DVec2> = chain.iter().flat_map(|c| c.2[..c.2.len() - 1].iter().copied()).collect();
    let area = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.perp_dot(*b)).sum::<f64>() / 2.0;
    let want = (lp.iter().map(|[a, b]| a.perp_dot(*b)).sum::<f64>() / 2.0).abs();
    if (area.abs() - want).abs() > 2e-3 * want.max(1e-9) {
        return None;
    }
    let mut fins: Vec<(i64, bool)> = chain.iter().map(|c| (c.0, c.1)).collect();
    if (area > 0.0) != ccw {
        fins.reverse();
        fins.iter_mut().for_each(|f| f.1 = !f.1);
    }
    Some(fins)
}

/// Points along a written curve from its start to its end (a circle all the way round, ending where it began).
fn curve_samples(c: &shapecraft_shapr::SketchCurve) -> Option<Vec<glam::DVec2>> {
    use shapecraft_shapr::SketchCurve as C;
    let v = glam::DVec2::from_array;
    let n = 48;
    Some(match c {
        C::Line { a, b, construction: false, .. } => (0..=n).map(|i| v(*a).lerp(v(*b), i as f64 / n as f64)).collect(),
        C::Arc { center, start, end, construction: false, .. } => {
            let (c, s, e) = (v(*center), v(*start), v(*end));
            let r = s.distance(c);
            let a0 = (s - c).y.atan2((s - c).x);
            let mut a1 = (e - c).y.atan2((e - c).x);
            if a1 <= a0 + 1e-12 {
                a1 += std::f64::consts::TAU;
            }
            (0..=n).map(|i| c + glam::DVec2::from_angle(a0 + (a1 - a0) * i as f64 / n as f64) * r).collect()
        }
        C::Circle { center, radius, construction: false, .. } => {
            (0..=n).map(|i| v(*center) + glam::DVec2::from_angle(std::f64::consts::TAU * i as f64 / n as f64) * *radius).collect()
        }
        C::Nurbs { degree, poles, weights, knots, construction: false, .. } => {
            let (t0, t1) = (*knots.get(*degree)?, *knots.get(poles.len())?);
            (0..=n)
                .map(|i| shapecraft_shapr::nurbs_at(*degree, poles, weights, knots, t0 + (t1 - t0) * i as f64 / n as f64).map(v))
                .collect::<Option<Vec<_>>>()?
        }
        _ => return None,
    })
}

/// One closed letter contour as a single control-point curve: degree 2 when the font uses lines and quadratic pieces,
/// degree 3 when it has cubic ones; each joint a knot repeated `degree` times (a corner).
fn contour_curve(contour: &[shapecraft_doc::text::TextSeg], construction: bool) -> Option<shapecraft_shapr::SketchCurve> {
    use shapecraft_doc::text::TextSeg as T;
    if contour.is_empty() {
        return None;
    }
    let degree = if contour.iter().any(|s| matches!(s, T::Cubic(..))) { 3 } else { 2 };
    let mut poles: Vec<glam::DVec2> = Vec::new();
    for seg in contour {
        let mut ps = match (*seg, degree) {
            (T::Line(a, b), 2) => vec![a, a.lerp(b, 0.5), b],
            (T::Line(a, b), _) => vec![a, a.lerp(b, 1.0 / 3.0), a.lerp(b, 2.0 / 3.0), b],
            (T::Quad(a, c, b), 2) => vec![a, c, b],
            (T::Quad(a, c, b), _) => vec![a, a + (c - a) * (2.0 / 3.0), b + (c - b) * (2.0 / 3.0), b],
            (T::Cubic(a, c0, c1, b), _) => vec![a, c0, c1, b],
        };
        if !poles.is_empty() {
            ps.remove(0);
        }
        poles.extend(ps);
    }
    let pieces = contour.len();
    let mut knots = vec![0.0; degree + 1];
    for k in 1..pieces {
        knots.extend(std::iter::repeat_n(k as f64, degree));
    }
    knots.extend(std::iter::repeat_n(pieces as f64, degree + 1));
    let n = poles.len();
    (knots.len() == n + degree + 1).then(|| shapecraft_shapr::SketchCurve::Nurbs {
        id: 0,
        degree,
        poles: poles.iter().map(|p| p.to_array()).collect(),
        weights: vec![1.0; n],
        knots,
        construction,
    })
}

/// A picture from the file as ours (one whose image doesn't decode is left out).
fn import_picture(s: &mut Session, pic: &shapecraft_shapr::Picture) -> Option<shapecraft_doc::ItemId> {
    let bytes = shapecraft_doc::RefImage::normalize(pic.data.clone()).ok()?;
    let (ext, pixels) = shapecraft_doc::RefImage::decode(&bytes).ok()?;
    let v = glam::DVec3::from_array;
    let n = v(pic.normal).try_normalize()?;
    let x = v(pic.x).try_normalize()?;
    let id = s.doc.alloc_id();
    s.doc.images.push(shapecraft_doc::RefImage {
        id,
        name: pic.name.chars().take(200).collect(),
        plane: SketchPlane { origin: v(pic.origin), x, y: n.cross(x) },
        size: glam::DVec2::new(pic.width, pic.height),
        opacity: pic.opacity as f32,
        visible: !pic.hidden,
        ext,
        file: std::sync::Arc::new(bytes),
        pixels: std::sync::Arc::new(pixels),
    });
    Some(id)
}

/// A body's colour and its own eye, as the file keeps them (the folders above it keep theirs).
fn look(b: &shapecraft_doc::Body) -> shapecraft_shapr::Look {
    shapecraft_shapr::Look { color: b.appearance.as_ref().map(|a| a.color), hidden: !b.visible }
}

/// A mesh body's fingerprint, laid out as [`fingerprint`]'s: it has no kernel shape to measure, so its triangles are.
fn facets_print(f: &shapecraft_doc::Facets) -> Vec<f64> {
    let (area, volume) = f.area_volume();
    let (lo, hi) = f.bounds().unwrap_or_default();
    let centre = f.points.iter().sum::<glam::DVec3>() / f.points.len().max(1) as f64;
    [volume.unwrap_or(0.0), area, f.triangles.len() as f64]
        .into_iter()
        .chain(centre.to_array())
        .chain(lo.to_array())
        .chain(hi.to_array())
        .collect()
}

/// Volume, area, face count, centroid and bounding box: enough to tell whether a body changed or moved.
fn fingerprint(s: &Session, shape: &shapecraft_kernel::Shape) -> Result<Vec<f64>> {
    print_of(s, shape, s.kernel.mass_props(shape)?)
}

/// Seconds a body may take to measure exactly for its fingerprint (the slowest of 2,082 bodies in large real
/// projects took 4 s); past that its triangles are measured instead (#26).
const EXACT_SECONDS: f64 = 8.0;

/// [`fingerprint`] within [`EXACT_SECONDS`], and whether it had to come from the triangles.
fn fingerprint_within(s: &Session, shape: &shapecraft_kernel::Shape) -> Result<(Vec<f64>, bool)> {
    Ok(print_within(s.kernel.as_ref(), shape)?)
}

/// A fingerprint measured the way an earlier one was (`mesh`: from the triangles), to compare with it; `None` when an
/// exact one can't be had in time any more.
fn fingerprint_like(s: &Session, shape: &shapecraft_kernel::Shape, mesh: bool) -> Result<Option<Vec<f64>>> {
    if mesh {
        let k = s.kernel.as_ref();
        return Ok(Some(print_from(k, shape, k.mass_props_mesh(shape)?, k.bounds_mesh(shape)?)?));
    }
    let (print, meshed) = fingerprint_within(s, shape)?;
    Ok((!meshed).then_some(print))
}

fn print_of(s: &Session, shape: &shapecraft_kernel::Shape, m: shapecraft_kernel::MassProps) -> Result<Vec<f64>> {
    Ok(print_from(s.kernel.as_ref(), shape, m, s.kernel.bounds(shape)?)?)
}

/// The fingerprint: exact where each part of it takes at most [`EXACT_SECONDS`] (volume, then the box), else all
/// of it from the triangles, and says which. Exact bounds of some free-form bodies take many minutes (one took over
/// ten), so they are timed like the volume.
fn print_within(kernel: &dyn shapecraft_kernel::Kernel, shape: &shapecraft_kernel::Shape) -> shapecraft_kernel::Result<(Vec<f64>, bool)> {
    let (mut m, mut mesh) = kernel.mass_props_within(shape, EXACT_SECONDS)?;
    let b = if mesh {
        kernel.bounds_mesh(shape)?
    } else {
        let (b, rough) = kernel.bounds_within(shape, EXACT_SECONDS)?;
        if rough {
            m = kernel.mass_props_mesh(shape)?;
            mesh = true;
        }
        b
    };
    Ok((print_from(kernel, shape, m, b)?, mesh))
}

fn print_from(
    kernel: &dyn shapecraft_kernel::Kernel,
    shape: &shapecraft_kernel::Shape,
    m: shapecraft_kernel::MassProps,
    b: shapecraft_kernel::Aabb,
) -> shapecraft_kernel::Result<Vec<f64>> {
    let faces = kernel.face_count(shape)? as f64;
    Ok([m.volume, m.area, faces].into_iter().chain(m.centroid.to_array()).chain(b.min.to_array()).chain(b.max.to_array()).collect())
}

/// The Items folder path a body sits in ("A / B" folders from imports become nested folders).
fn folder_path(s: &Session, body: shapecraft_doc::ItemId) -> Vec<String> {
    let mut path = Vec::new();
    let mut item = body;
    let mut seen = std::collections::HashSet::new();
    while let Some(f) = s.doc.folders.iter().find(|f| f.items.contains(&item)) {
        if !seen.insert(f.id) {
            break;
        }
        path.push(f.name.as_str());
        item = f.id;
    }
    // Older imports stored a joined path as one folder name; those projects keep their export behavior.
    path.into_iter().rev().flat_map(|name| name.split(" / ").map(str::to_string)).collect()
}

/// A body's solids as Parasolid parts (neutral binary).
pub(super) fn parasolid_parts(s: &Session, shape: &shapecraft_kernel::Shape) -> Result<Vec<Vec<u8>>> {
    let bad = |e: shapecraft_xt::Error| EngineError::BadParams(format!("can't write this body as Parasolid: {e}"));
    let parts = s.kernel.to_brep(shape)?;
    // A body of several separate solids stays one body (one part, a solid region per piece), as it came in.
    if parts.len() > 1 && parts.iter().all(|b| b.kind == shapecraft_kernel::brep::BodyKind::Solid) {
        return Ok(vec![shapecraft_xt::write_solids(&parts, shapecraft_xt::Format::Binary).map_err(bad)?]);
    }
    parts.iter().map(|b| shapecraft_xt::write_body(b, shapecraft_xt::Format::Binary).map_err(bad)).collect()
}

/// A Shapr3D project. A project that came from one goes back into that file's own history: bodies changed
/// here replace theirs (a Delete step, then an Import) unless they only moved (a Move/Rotate step, or the import
/// placed further), renamed ones are renamed, new ones are imported, and
/// everything Shapr3D made stays parametric. Other projects become a fresh Shapr3D project.
pub(super) fn export_shapr(s: &mut Session, p: &Params) -> Result<Value> {
    let path = path_param(p, "path")?;
    let bad = |e: shapecraft_shapr::Error| EngineError::BadParams(e.to_string());
    let link = s.doc.shapr.clone().filter(|l| !l.file.is_empty());
    let mut w = match &link {
        Some(l) => shapecraft_shapr::Writer::patch(&shapecraft_shapr::ShaprFile::parse(&l.file).map_err(bad)?).map_err(bad)?,
        None => shapecraft_shapr::Writer::fresh().map_err(bad)?,
    };
    // A body in a folder the file has hidden has its eye written even if it didn't change: projects brought in by
    // earlier versions gave each body its folder's eye, and left the folder open.
    let hidden_there = w.hidden_folders().map_err(bad)?;
    let mut kept = std::collections::HashSet::new();
    let (mut deleted, mut renamed, mut moved, mut restyled) = (0, 0, 0, 0);
    for r in link.iter().flat_map(|l| &l.bodies) {
        // Old saved links have no item identity. Only a unique creator is safe in that case.
        let unique = link.iter().flat_map(|l| &l.bodies).filter(|b| b.step == r.step).count() == 1;
        let delete = |w: &mut shapecraft_shapr::Writer| -> Result<()> {
            let done = match r.item_name_id {
                Some(item) => w.delete_body_item(r.step, item).map_err(bad)?,
                None if unique => {
                    w.delete_body(r.step).map_err(bad)?;
                    true
                }
                None => false,
            };
            if done { Ok(()) } else { Err(EngineError::BadParams("cannot safely identify the body to replace in this project".into())) }
        };
        match s.doc.body(r.body).map(|b| (b.name.clone(), b.shape.clone(), look(b), b.facets.clone())) {
            None => {
                delete(&mut w)?;
                deleted += 1;
            }
            Some((name, shape, now_look, facets)) => {
                // Measured as it was when it came over; one that now needs its triangles counts as changed.
                let now: Vec<f64> = match &facets {
                    Some(f) => facets_print(f),
                    None => fingerprint_like(s, &shape, r.mesh_fingerprint)?.unwrap_or_default(),
                };
                let moved_by = if r.unchanged(&now) { None } else { r.moved_by(&now) };
                let edited = |w: &mut shapecraft_shapr::Writer| {
                    extrude_edit(s, r).zip(r.extrude.as_ref()).is_some_and(|((d, draft, radius), x)| {
                        let rounded = match (radius, &x.fillet) {
                            (Some(radius), Some((node, _))) => w.set_fillet(*node, radius).unwrap_or(false),
                            _ => true,
                        };
                        rounded && w.set_extrude(x.node, d, draft).unwrap_or(false)
                    })
                };
                if r.unchanged(&now)
                    || moved_by.is_some_and(|t| match r.item_name_id {
                        Some(item) => w.move_body_item(r.step, item, t).unwrap_or(false),
                        None if unique => w.translate_import(r.step, t).unwrap_or(false) || w.move_body(r.step, t).unwrap_or(false),
                        None => false,
                    })
                    || edited(&mut w)
                {
                    kept.insert(r.body);
                    moved += usize::from(moved_by.is_some());
                    let did_rename = name != r.name
                        && match r.item_name_id {
                            Some(item) => w.rename_item_by_id(r.step, item, &name).map_err(bad)?,
                            None if unique => w.rename_item(r.step, &name).map_err(bad)?,
                            None => false,
                        };
                    renamed += usize::from(did_rename);
                    // Compared as Shapr3D stores colours (a byte a channel), so a colour read back counts as unchanged.
                    let byte = |c: Option<[f32; 3]>| c.map(shapecraft_shapr::write::rgba);
                    let recoloured = byte(now_look.color) != byte(r.color)
                        && match r.item_name_id {
                            Some(item) => w.set_color_item(r.step, item, now_look.color).map_err(bad)?,
                            None if unique => w.set_color(r.step, now_look.color).map_err(bad)?,
                            None => false,
                        };
                    let shown = (now_look.hidden != r.hidden || hidden_there.contains(&folder_path(s, r.body)))
                        && match r.item_name_id {
                            Some(item) => w.set_hidden_item(r.step, item, now_look.hidden).map_err(bad)?,
                            None if unique => w.set_hidden(r.step, now_look.hidden).map_err(bad)?,
                            None => false,
                        };
                    if (name != r.name && !did_rename)
                        || (byte(now_look.color) != byte(r.color) && !recoloured)
                        || (now_look.hidden != r.hidden && !shown)
                    {
                        return Err(EngineError::BadParams("cannot safely update this body's metadata in the linked project".into()));
                    }
                    restyled += usize::from(recoloured || (shown && now_look.hidden != r.hidden));
                } else {
                    delete(&mut w)?;
                    deleted += 1;
                }
            }
        }
    }
    // Copies of the Shapr3D-made bodies kept as they are, for reading the file here again before Shapr3D rebuilds it.
    for r in link.iter().flat_map(|l| &l.bodies).filter(|r| kept.contains(&r.body)) {
        let item = r.item_name_id.filter(|i| w.needs_item_copy(r.step, *i));
        if s.doc.body(r.body).is_none_or(|b| b.facets.is_some() && item.is_some()) || (item.is_none() && !w.needs_body_copy(r.step)) {
            continue;
        }
        let shape = crate::cmd::model::working_shape(s, r.body, false)?;
        if let [xt] = parasolid_parts(s, &shape)?.as_slice() {
            match item {
                Some(item) => w.stash_item(item, xt).map_err(bad)?,
                None => {
                    w.stash_body(r.step, xt).map_err(bad)?;
                }
            }
        }
    }
    // Sketches: Shapr3D's own get their circles moved or resized when they changed here; new ones are added (lines,
    // arcs, circles; splines and text not yet).
    let (mut sketches_added, mut sketches_updated) = (0, 0);
    // An empty sketch read from a file is kept (a named plane); only the one open for drawing with nothing in it yet
    // is left out, as leaving it would remove it.
    let open_empty = |k: &Sketch| k.entities.is_empty() && s.active_sketch == Some(k.id);
    let sketches: Vec<Sketch> = s.doc.sketches.iter().filter(|k| !open_empty(k)).cloned().collect();
    // Every folder of ours, empty ones too (items filed below fill them).
    for f in &s.doc.folders {
        let mut path = folder_path(s, f.id);
        path.extend(f.name.split(" / ").map(str::to_string));
        w.ensure_folder(&path).map_err(bad)?;
    }
    let from_file: std::collections::HashSet<shapecraft_doc::ItemId> = link.iter().flat_map(|l| l.construction.iter().copied()).collect();
    let bodies: Vec<_> = s
        .doc
        .bodies
        .iter()
        .filter(|b| !kept.contains(&b.id))
        .map(|b| Ok((b.id, b.name.clone(), crate::cmd::model::working_shape(s, b.id, false)?, look(b))))
        .collect::<Result<Vec<_>>>()?;
    // New steps go in the order the items were made here (ids grow as items are made), so History reads the same
    // way on both sides: sketches, planes, axes and bodies interleaved.
    enum Out {
        Sketch(usize),
        Plane(usize),
        Axis(usize),
        Body(usize),
    }
    let mut order: Vec<(u64, Out)> = Vec::new();
    order.extend(sketches.iter().enumerate().map(|(i, k)| (k.id.0, Out::Sketch(i))));
    order.extend(s.doc.planes.iter().enumerate().filter(|(_, p)| !from_file.contains(&p.id)).map(|(i, p)| (p.id.0, Out::Plane(i))));
    order.extend(s.doc.axes.iter().enumerate().filter(|(_, a)| !from_file.contains(&a.id)).map(|(i, a)| (a.id.0, Out::Axis(i))));
    order.extend(bodies.iter().enumerate().map(|(i, b)| (b.0.0, Out::Body(i))));
    order.sort_by_key(|(id, _)| *id);
    let (mut construction, mut imported, mut extrudes, mut fillets) = (0, 0, 0, 0);
    // Sketches written above: what went into the file and each curve's id, for bodies extruded from them.
    let mut written_sketches: std::collections::HashMap<shapecraft_doc::ItemId, (shapecraft_shapr::Sketch, Vec<Option<i64>>)> =
        std::collections::HashMap::new();
    // Which steps make or change which bodies (None when the history can't be replayed: every body goes as it is).
    let touches = if bodies.is_empty() { None } else { s.step_touches() };
    let key = s.doc.item_keys();
    let mut listed = std::collections::HashMap::new();
    for (id, item) in order {
        match item {
            Out::Sketch(i) => {
                let sk = &sketches[i];
                match link.iter().flat_map(|l| &l.sketches).find(|l| l.sketch == sk.id) {
                    Some(l) => {
                        w.set_sketch_hidden(l.id, !sk.visible).map_err(bad)?;
                        let now = circles_of(sk);
                        if now != l.circles && now.len() == l.circles.len() && w.update_circles(l.id, &now).map_err(bad)? {
                            sketches_updated += 1;
                        }
                    }
                    None => {
                        let out = shapr_sketch(sk);
                        // Nothing written when every curve is of a kind not learned yet (an empty sketch still is).
                        if !out.curves.is_empty() || sk.entities.is_empty() {
                            let (_, ids) = w.add_sketch_curves(&out, &folder_path(s, sk.id)).map_err(bad)?;
                            written_sketches.insert(sk.id, (out, ids));
                            sketches_added += 1;
                        }
                    }
                }
            }
            // Construction planes and axes made here, as the format's own fixed plane and two-point axis steps.
            Out::Plane(i) => {
                let p = &s.doc.planes[i];
                let n = p.plane.x.cross(p.plane.y).normalize_or_zero();
                if n == glam::DVec3::ZERO || !p.size.is_finite() {
                    continue;
                }
                let folder = folder_path(s, p.id);
                let hidden = !p.visible;
                w.add_plane(&p.name, p.plane.origin.to_array(), n.to_array(), p.plane.x.to_array(), p.size, hidden, &folder)
                    .map_err(bad)?;
                construction += 1;
            }
            Out::Axis(i) => {
                let a = &s.doc.axes[i];
                let half = a.dir.normalize_or_zero() * (a.length / 2.0);
                if half == glam::DVec3::ZERO || !half.is_finite() {
                    continue;
                }
                let folder = folder_path(s, a.id);
                let hidden = !a.visible;
                w.add_axis(&a.name, (a.origin - half).to_array(), (a.origin + half).to_array(), hidden, &folder).map_err(bad)?;
                construction += 1;
            }
            Out::Body(i) => {
                let (id, name, shape, look) = &bodies[i];
                let folder = folder_path(s, *id);
                if let Some((fins, holes, distance, symmetric, draft, fillet)) =
                    native_extrude(s, touches.as_deref(), *id, &written_sketches)
                {
                    let names = w.add_extrude(&fins, &holes, distance, symmetric, draft, name, &folder, *look).map_err(bad)?;
                    if let Some((edges, radius)) = fillet {
                        w.add_extrude_fillet(&names, &edges, radius).map_err(bad)?;
                        fillets += 1;
                    }
                    // A copy of the body as it is, for opening the file here before another app has rebuilt it.
                    if let [xt] = parasolid_parts(s, shape)?.as_slice() {
                        w.stash_body(names.step, xt).map_err(bad)?;
                    }
                    extrudes += 1;
                    listed.extend(w.take_filed().into_iter().map(|c| (c, key(*id))));
                    continue;
                }
                let parts = parasolid_parts(s, shape)?;
                let many = parts.len() > 1;
                for (k, xt) in parts.iter().enumerate() {
                    let label = if many { format!("{name} ({})", k + 1) } else { name.clone() };
                    w.import_body(&label, xt, &folder, *look).map_err(bad)?;
                    imported += 1;
                }
            }
        }
        listed.extend(w.take_filed().into_iter().map(|c| (c, key(shapecraft_doc::ItemId(id)))));
    }
    // Pictures, as PNG (.shapr files keep them so; they make no step).
    let mut pictures = 0;
    for img in s.doc.images.iter().filter(|i| !from_file.contains(&i.id)) {
        let Some(png) = img.png() else { continue };
        let n = img.plane.x.cross(img.plane.y).normalize_or_zero();
        let folder = folder_path(s, img.id);
        let frame = shapecraft_shapr::write::PictureFrame {
            origin: img.plane.origin.to_array(),
            normal: n.to_array(),
            x: img.plane.x.to_array(),
            width: img.size.x,
            height: img.size.y,
        };
        if w.add_picture(&img.name, &png, frame, f64::from(img.opacity), !img.visible, &folder).map_err(bad)? {
            pictures += 1;
            listed.extend(w.take_filed().into_iter().map(|c| (c, key(img.id))));
        }
    }
    for f in &s.doc.folders {
        let mut path = folder_path(s, f.id);
        path.extend(f.name.split(" / ").map(str::to_string));
        w.set_folder_hidden(&path, !f.visible).map_err(bad)?;
        listed.extend(w.folder_child(&path).map_err(bad)?.map(|c| (c, key(f.id))));
    }
    // A new project lists its items in our order; one that came from a file keeps that file's.
    if link.is_none() {
        w.order_children(&listed).map_err(bad)?;
    }
    // Our steps go along when they rebuild the model alone (a Shapr3D project brought in here has an Import step
    // first, so its file keeps only Shapr3D's history).
    let kept_history = match own_history(s)? {
        Some(h) => {
            w.set_own_history(&serde_json::to_string(&h).map_err(|e| EngineError::BadParams(e.to_string()))?).map_err(bad)?;
            true
        }
        _ => false,
    };
    let bytes = w.finish().map_err(bad)?;
    write_file(&path, &bytes)?;
    Ok(
        json!({ "path": path, "imported": imported, "deleted": deleted, "renamed": renamed, "kept": kept.len(), "moved": moved, "restyled": restyled, "sketches_added": sketches_added, "sketches_updated": sketches_updated, "construction": construction, "pictures": pictures, "extrudes": extrudes, "fillets": fillets, "linked": link.is_some(), "history": kept_history }),
    )
}

/// Our own parametric history, kept inside the `.shapr` files we write, so one opened here again comes back with its
/// steps (Shapr3D, opening such a file as a new project, likewise shows that project's whole history).
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct OwnHistory {
    units: shapecraft_doc::Units,
    #[serde(default)]
    face_axes: shapecraft_doc::FaceAxes,
    #[serde(default)]
    variables: Vec<shapecraft_doc::Variable>,
    steps: Vec<shapecraft_doc::HistoryStep>,
    /// The bodies' volumes, smallest first: the steps are only taken when they make the same bodies again.
    volumes: Vec<f64>,
}

/// The history to keep with an export, when it rebuilds the model on its own: none while a sketch is edited in the
/// past, from before the history was parametric, or with steps that read other files (they may not be there).
fn own_history(s: &Session) -> Result<Option<OwnHistory>> {
    let h = &s.doc.history;
    if h.is_empty()
        || s.editing_past()
        || h.iter().any(|st| st.entries.is_empty() || st.entries.iter().any(|e| e.command.starts_with("import_")))
    {
        return Ok(None);
    }
    // Only steps that make this very model again (a script may have changed it behind the history's back).
    let mut fresh = Session::new(s.kernel.clone(), &s.doc.name);
    fresh.doc.units = s.doc.units;
    fresh.doc.face_axes = s.doc.face_axes;
    fresh.doc.variables = s.doc.variables.clone();
    let curves = |d: &shapecraft_doc::Document| d.sketches.iter().map(|k| k.entities.clone()).collect::<Vec<_>>();
    if fresh.replay(h.clone()).is_err()
        || fresh.doc.history.iter().any(|st| st.error.is_some())
        || curves(&fresh.doc) != curves(&s.doc)
        || volumes(&fresh)? != volumes(s)?
    {
        return Ok(None);
    }
    Ok(Some(OwnHistory {
        units: s.doc.units,
        face_axes: s.doc.face_axes,
        variables: s.doc.variables.clone(),
        steps: h.clone(),
        volumes: volumes(s)?,
    }))
}

fn volumes(s: &Session) -> Result<Vec<f64>> {
    let mut v = s.doc.bodies.iter().map(|b| s.kernel.mass_props(&b.shape).map(|m| m.volume)).collect::<std::result::Result<Vec<_>, _>>()?;
    v.sort_by(f64::total_cmp);
    Ok(v)
}

impl Session {
    /// Takes a `.shapr` file's own history in place of the plain import that just ran: the document is rebuilt from
    /// its steps, and kept only when that makes the bodies the file holds (else the import stays as it was).
    pub(crate) fn adopt_history(&mut self, h: OwnHistory) {
        let saved = (self.doc.clone(), self.active_sketch, self.selection.clone());
        let want = match volumes(self) {
            Ok(v) => v,
            Err(_) => return,
        };
        self.doc.units = h.units;
        self.doc.face_axes = h.face_axes;
        self.doc.variables = h.variables;
        let same = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-6 * x.abs().max(1.0));
        let ok = self.replay(h.steps).is_ok()
            && self.doc.history.iter().all(|st| st.error.is_none())
            && same(&want, &h.volumes)
            && volumes(self).is_ok_and(|now| same(&now, &want));
        if ok {
            self.active_sketch = None;
            self.selection.clear();
            self.doc.shapr = relink(self, &saved.0);
        } else {
            (self.doc, self.active_sketch, self.selection) = saved;
        }
    }
}

/// The import's link to its file, moved onto the bodies and sketches the steps rebuilt (each body by its fingerprint,
/// each sketch by its name and curves), so exports still go back into that file. What finds no match is left out.
fn relink(s: &Session, imported: &shapecraft_doc::Document) -> Option<shapecraft_doc::ShaprLink> {
    let mut link = imported.shapr.clone()?;
    // Each body measured exactly when that's quick, else from its triangles; a link body measured the other way is
    // compared with a print made its way.
    let prints: Vec<(shapecraft_doc::ItemId, Vec<f64>, bool)> =
        s.doc.bodies.iter().filter_map(|b| fingerprint_within(s, &b.shape).ok().map(|(f, m)| (b.id, f, m))).collect();
    let mut taken = std::collections::HashSet::new();
    link.bodies.retain_mut(|r| {
        let same = |f: &[f64]| {
            f.len() == r.fingerprint.len() && f.iter().zip(&r.fingerprint).all(|(a, b)| (a - b).abs() <= 1e-6 * a.abs().max(1.0))
        };
        let matches = |(id, f, mesh): &(shapecraft_doc::ItemId, Vec<f64>, bool)| {
            if *mesh == r.mesh_fingerprint {
                return same(f);
            }
            let shape = s.doc.body(*id).map(|b| b.shape.clone());
            shape.and_then(|sh| fingerprint_like(s, &sh, r.mesh_fingerprint).ok().flatten()).is_some_and(|f| same(&f))
        };
        match prints.iter().find(|p| !taken.contains(&p.0) && matches(p)) {
            Some((id, _, _)) => {
                taken.insert(*id);
                r.body = *id;
                true
            }
            None => false,
        }
    });
    // Planes and axes the steps made again: matched by name and place.
    link.construction = link
        .construction
        .iter()
        .filter_map(|old| {
            if let Some(p) = imported.planes.iter().find(|p| p.id == *old) {
                let same = |q: &shapecraft_doc::ConstructionPlane| {
                    q.name == p.name && q.plane.origin.distance(p.plane.origin) < 1e-6 && q.plane.x.distance(p.plane.x) < 1e-9
                };
                return s.doc.planes.iter().find(|q| same(q)).map(|q| q.id);
            }
            let a = imported.axes.iter().find(|a| a.id == *old)?;
            s.doc.axes.iter().find(|q| q.name == a.name && q.origin.distance(a.origin) < 1e-6).map(|q| q.id)
        })
        .collect();
    link.sketches.retain_mut(|l| {
        let Some(old) = imported.sketch(l.sketch) else { return false };
        match s.doc.sketches.iter().find(|k| k.name == old.name && circles_of(k) == l.circles && k.entities.len() == old.entities.len()) {
            Some(k) => {
                l.sketch = k.id;
                true
            }
            None => false,
        }
    });
    Some(link)
}

#[cfg(test)]
mod tree_tests {
    use super::*;

    fn folder(id: &str, name: &str, children: &[(&str, i64)]) -> shapecraft_shapr::Folder {
        shapecraft_shapr::Folder {
            id: id.into(),
            name: name.into(),
            hidden: false,
            children: children.iter().map(|(c, t)| (c.to_string(), *t)).collect(),
        }
    }

    /// A file whose folder lists itself and the same subfolder twice per level makes each folder once and stops,
    /// instead of nesting a hundred levels deep (or doubling at every level).
    #[test]
    fn a_folder_tree_with_cycles_makes_each_folder_once() {
        let mut s = Session::new(crate::tests::kernel(), "t");
        let mut project = shapecraft_shapr::Project::default();
        project.folders = vec![
            folder("r", "root", &[("a", 0), ("a", 0)]),
            folder("a", "A", &[("a", 0), ("b", 0), ("b", 0), ("m1", 6)]),
            folder("b", "B", &[("a", 0), ("b", 0), ("m1", 6)]),
        ];
        let body = s.doc.alloc_id();
        project.item_by_meta.insert("m1".into(), vec![77]);
        let listed = Listed { by_name: [(77, body)].into(), ..Default::default() };
        let made = import_named_folders(&mut s, &project, &listed);
        assert_eq!(made.len(), 2, "A and B, once each");
        let names: Vec<&str> = s.doc.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        // B sits inside A; the body in the first folder the walk reaches that lists it (B, which A lists first).
        assert_eq!(s.doc.folders[0].items, vec![s.doc.folders[1].id]);
        assert_eq!(s.doc.folders[1].items, vec![body]);
    }

    /// Without a root folder the bodies' own folder paths still make the tree.
    #[test]
    fn without_a_root_folder_bodies_keep_their_paths() {
        let mut s = Session::new(crate::tests::kernel(), "t");
        let mut project = shapecraft_shapr::Project::default();
        let body = s.doc.alloc_id();
        project.bodies.push(shapecraft_shapr::Body {
            partition: None,
            import: None,
            folder: vec!["Case".into(), "Lid".into()],
            step: None,
            name: Some("Lid".into()),
            item_name_id: Some(5),
            brep: Default::default(),
            color: None,
            hidden: false,
            mesh: None,
            face_ids: Vec::new(),
            painted_as: None,
            filed_as: None,
        });
        import_named_folders(&mut s, &project, &Listed { by_name: [(5, body)].into(), ..Default::default() });
        let names: Vec<&str> = s.doc.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Case", "Lid"]);
        assert_eq!(s.doc.folders[1].items, vec![body]);
    }
}
