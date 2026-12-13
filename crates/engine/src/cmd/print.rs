//! The Print workspace's commands: check print objects for printing, find the best way down, set an object's print
//! pose (or every object's at once), lay objects out on plates, join bodies into one object or part them, cut
//! teardrop holes, chamfer the base, make a fit-test coupon, snap colours to real spools, list printers and spools.

use glam::{DQuat, DVec3};
use serde_json::{Value, json};

use super::{CommandSpec, model};
use crate::print::{self, analysis, mesh::PMesh, objects, orient, printers, spools};
use crate::{EngineError, Params, Result, Session};
use shapecraft_doc::{ItemId, Pick};

fn has_bodies(s: &Session) -> bool {
    !s.doc.bodies.is_empty()
}

fn has_exact_bodies(s: &Session) -> bool {
    s.doc.bodies.iter().any(|b| !b.is_mesh())
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "print_check",
            label: "Check for Printing",
            menu: "Print/Check for Printing",
            shortcut: None,
            help: "How bodies will print in their print pose: overhangs, bridges, islands, thin walls, narrow gaps, clearances between parts, the plate, filament",
            params: r#"{"items": [ids]? (default: the selected bodies, else every visible one), "printer": id? (print_printers; default bambu-h2s), "size": [x, y, z]? (a custom printer), "slots": 4 (filament slots per plate, 0 any), "overhang": 45 (degrees from vertical), "bridge": 15 (mm), "wall": 0.8, "gap": 0.2, "layer": 0.2, "density": 1.24 (g/cm³), "price": 20 (per kg), "infill": 0.15, "walls": 2}"#,
            modifies: false,
            enabled: has_bodies,
            run: check,
        },
        CommandSpec {
            id: "print_orient",
            label: "Find Print Orientation",
            menu: "Print/Find Print Orientation",
            shortcut: None,
            help: "The best ways to lay a body on the plate (least support, low, steady), best first",
            params: r#"{"body": id (default: the selected body), "keep": 5, "overhang": 45, "printer": id?}"#,
            modifies: false,
            enabled: has_bodies,
            run: orient_cmd,
        },
        CommandSpec {
            id: "print_pose",
            label: "Print Orientation",
            menu: "Print/Print Orientation",
            shortcut: None,
            help: "Lay a body on the plate another way for printing (the model itself doesn't turn)",
            params: r#"{"items": [ids]? (default: the selected bodies), "down": [x, y, z] (the model direction that faces the plate) | "quat": [x, y, z, w] | "reset": true}"#,
            modifies: true,
            enabled: has_bodies,
            run: pose_cmd,
        },
        CommandSpec {
            id: "print_orient_all",
            label: "Best Orientation for Everything",
            menu: "Print/Best Orientation for Everything",
            shortcut: None,
            help: "Lay every print object down its best way (least support, low, steady); the model itself doesn't turn",
            params: r#"{"items": [ids]? (default: every shown body), "overhang": 45, "printer": id?}"#,
            modifies: true,
            enabled: has_bodies,
            run: orient_all,
        },
        CommandSpec {
            id: "print_plates",
            label: "Plates",
            menu: "",
            shortcut: None,
            help: "The print objects laid out on the printer's plates: each plate's name, objects and colours",
            params: r#"{"items": [ids]? (default: every shown body), "printer": id?, "size": [x, y, z]?, "slots": 4 (filament slots per plate, 0 any)}"#,
            modifies: false,
            enabled: |_| true,
            run: plates_cmd,
        },
        CommandSpec {
            id: "print_plate",
            label: "Arrange All Plates Again",
            menu: "",
            shortcut: None,
            help: "Add, rename or remove a plate, move objects onto one, or let them go wherever they fit",
            params: r#"{"action": "add" | "rename" | "remove" | "move" | "auto" (default: move with a plate, else auto), "plate": n (from 0), "name": text (rename), "items": [ids] (move, auto; a part moves its whole object; auto without items: every object), "layout": [[main body ids] per plate]? (move: keep these where they are), "count": n? (add: the plates there are now)}"#,
            modifies: true,
            enabled: |_| true,
            run: plate_cmd,
        },
        CommandSpec {
            id: "print_place",
            label: "Place on Plate",
            menu: "",
            shortcut: None,
            help: "Put an object down by hand on a plate: it stays there (kept inside the plate's edge) and the rest are packed round it",
            params: r#"{"items": [id] (a part places its whole object), "plate": n (from 0), "at": [x, y] (mm: the middle of its footprint, from the plate's front left corner), "turned": false (a quarter turn on the plate), "keep": [{"item": id, "plate": n, "at": [x, y], "turned": false}]? (others to keep where they are, as one step)}"#,
            modifies: true,
            enabled: has_bodies,
            run: place_cmd,
        },
        CommandSpec {
            id: "print_fit_meant",
            label: "Fit Meant",
            menu: "",
            shortcut: None,
            help: "Mark the snug fit (or overlap) between two bodies as meant, so the Print checks stop warning about it; \"meant\": false warns again",
            params: r#"{"items": [id, id], "meant": true}"#,
            modifies: true,
            enabled: has_bodies,
            run: fit_meant_cmd,
        },
        CommandSpec {
            id: "print_material",
            label: "Print Material",
            menu: "",
            shortcut: None,
            help: "Set the material bodies print in (PLA, PETG, ABS, ASA, TPU, PA, PC, PLA-CF…); a Bambu Studio project gets that printer's filament preset for it, and bodies of one material and colour share a filament. No material: the default one",
            params: r#"{"items": [ids]? (default: the selected bodies), "material": "PETG" | null}"#,
            modifies: true,
            enabled: has_bodies,
            run: material_cmd,
        },
        CommandSpec {
            id: "print_join",
            label: "Print Together",
            menu: "",
            shortcut: None,
            help: "Print bodies as one object (the first one's, or \"with\"'s), or each on its own (\"apart\")",
            params: r#"{"items": [ids]? (default: the selected bodies), "with": id?, "apart": false}"#,
            modifies: true,
            enabled: has_bodies,
            run: join_cmd,
        },
        CommandSpec {
            id: "print_teardrop",
            label: "Teardrop Hole",
            menu: "Print/Teardrop Hole",
            shortcut: None,
            help: "Give a round hole on its side a pointed (or flat) roof so it prints without support",
            params: r#"{"body": id, "face": n (the hole's wall; default: the selected face), "flat": false, "all": false (every side hole of the body at least "min_radius" mm, default 1.5)}"#,
            modifies: true,
            enabled: has_exact_bodies,
            run: teardrop_cmd,
        },
        CommandSpec {
            id: "print_base_chamfer",
            label: "Base Chamfer",
            menu: "Print/Base Chamfer",
            shortcut: None,
            help: "Bevel the edges on the plate so the squashed first layer doesn't bulge out (elephant's foot)",
            params: r#"{"body": id (default: the selected body), "distance": 0.4}"#,
            modifies: true,
            enabled: has_exact_bodies,
            run: base_chamfer,
        },
        CommandSpec {
            id: "print_fit_test",
            label: "Fit Test",
            menu: "Print/Fit Test",
            shortcut: None,
            help: "A test bar with a hole per clearance and a peg, to find which clearance your printer needs",
            params: r#"{"diameter": 8, "clearances": [0.1, 0.15, 0.2, 0.25, 0.3, 0.4]}"#,
            modifies: true,
            enabled: |_| true,
            run: fit_test,
        },
        CommandSpec {
            id: "print_snap_colors",
            label: "Snap Colors to Spools",
            menu: "Print/Snap Colors to Spools",
            shortcut: None,
            help: "Change body and face colours that are slightly off a real filament to that filament's colour",
            params: r#"{"items": [ids]? (default: the selected bodies, else every body), "within": 12 (ΔE: colours further off stay), "colors": [[r,g,b], …]? (only these colours)}"#,
            modifies: true,
            enabled: has_bodies,
            run: snap_colors,
        },
        CommandSpec {
            id: "print_printers",
            label: "Printers",
            menu: "",
            shortcut: None,
            help: "The printers the Print workspace knows, with their build volumes",
            params: "{}",
            modifies: false,
            enabled: |_| true,
            run: |_, _| Ok(json!(printers::PRINTERS)),
        },
        CommandSpec {
            id: "print_spools",
            label: "Spool Colors",
            menu: "",
            shortcut: None,
            help: "Real filament colours, or the nearest one to a colour",
            params: r#"{"color": [r,g,b]? (0–1: the nearest spool and how far off it is)}"#,
            modifies: false,
            enabled: |_| true,
            run: |_, p| {
                if p.has("color") {
                    let c = color_param(p, "color")?;
                    let (sp, d) = spools::nearest(c);
                    return Ok(json!({ "spool": sp, "label": sp.label(), "hex": sp.hex(), "delta_e": d }));
                }
                Ok(json!(spools::SPOOLS))
            },
        },
    ]
}

fn color_param(p: &Params, key: &str) -> Result<[f32; 3]> {
    let c: [f32; 3] = p.parse(key)?;
    if !c.iter().all(|v| v.is_finite()) {
        return Err(EngineError::BadParams(format!("{key} must be finite")));
    }
    Ok(c.map(|v| v.clamp(0.0, 1.0)))
}

/// The limits from params (printer, sizes) over the defaults.
pub fn limits(p: &Params) -> Result<analysis::Limits> {
    // "size" is a custom printer's bed; a known printer keeps its own (the UI sends its custom size along always).
    let custom = if p.has("size") { p.vec3("size")?.to_array() } else { [0.0; 3] };
    let printer = printers::resolve(p.opt_str("printer").unwrap_or(printers::DEFAULT), custom);
    let mut lim = analysis::Limits { bed: printer.size, nozzle: printer.nozzle, ..Default::default() };
    lim.overhang = p.f64_or("overhang", lim.overhang)?;
    lim.bridge = p.f64_or("bridge", lim.bridge)?;
    lim.wall = p.f64_or("wall", lim.wall)?;
    lim.gap = p.f64_or("gap", lim.gap)?;
    lim.layer = p.f64_or("layer", lim.layer)?;
    Ok(lim.sanitized())
}

fn chosen(s: &Session, p: &Params) -> Result<Vec<ItemId>> {
    let ids = if p.has("items") {
        p.ids("items")?
    } else {
        let mut v: Vec<ItemId> = Vec::new();
        for b in s.selection.iter().filter_map(Pick::body) {
            if !v.contains(&b) {
                v.push(b);
            }
        }
        if v.is_empty() {
            v = s.doc.bodies.iter().filter(|b| s.doc.item_shown(b.id)).map(|b| b.id).collect();
        }
        v
    };
    for id in &ids {
        s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    }
    if ids.is_empty() {
        return Err(EngineError::NotAvailable("there are no bodies to check".into()));
    }
    Ok(ids)
}

fn one_body(s: &Session, p: &Params) -> Result<ItemId> {
    if p.has("body") {
        let id = p.id("body")?;
        s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
        return Ok(id);
    }
    s.selection.iter().find_map(Pick::body).ok_or_else(|| EngineError::NotAvailable("select a body".into()))
}

fn v3(v: DVec3) -> [f64; 3] {
    let r = |x: f64| (x * 1000.0).round() / 1000.0;
    [r(v.x), r(v.y), r(v.z)]
}

/// Every shown body (or "items"), for the commands that work on the whole job.
fn all_or_items(s: &Session, p: &Params) -> Result<Vec<ItemId>> {
    let ids = if p.has("items") { p.ids("items")? } else { s.doc.bodies.iter().filter(|b| s.doc.item_shown(b.id)).map(|b| b.id).collect() };
    for id in &ids {
        s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    }
    Ok(ids)
}

/// The object a body prints in (worked out among the bodies near it).
fn object_of(s: &Session, body: ItemId) -> objects::ObjectSpec {
    let near: Vec<ItemId> = match s.doc.body(body).and_then(|b| b.mesh.bounds()) {
        Some((lo, hi)) => {
            let grow = |v: [f32; 3], d: f32| v.map(|x| x + d);
            let (lo, hi) = (grow(lo, -1.0), grow(hi, 1.0));
            s.doc
                .bodies
                .iter()
                .filter(|o| o.mesh.bounds().is_some_and(|(a, b)| (0..3).all(|k| a[k] <= hi[k] && b[k] >= lo[k])))
                .map(|o| o.id)
                .collect()
        }
        None => vec![body],
    };
    print::print_objects(s, &near)
        .into_iter()
        .find(|o| o.parts.contains(&body))
        .unwrap_or(objects::ObjectSpec { root: body, parts: vec![body] })
}

fn part_meshes<'a>(s: &'a Session, o: &objects::ObjectSpec) -> Vec<&'a shapecraft_kernel::Mesh> {
    o.parts.iter().filter_map(|id| s.doc.body(*id)).map(|b| b.mesh.as_ref()).collect()
}

fn check(s: &mut Session, p: &Params) -> Result<Value> {
    let ids = chosen(s, p)?;
    let lim = limits(p)?;
    let (density, price) = (p.f64_or("density", 1.24)?, p.f64_or("price", 20.0)?);
    let (infill, walls) = (p.f64_or("infill", 0.15)?, p.f64_or("walls", 2.0)?);
    if ![density, price, infill, walls].iter().all(|v| v.is_finite() && *v >= 0.0) {
        return Err(EngineError::BadParams("density, price, infill and walls must be zero or more".into()));
    }
    let slots = slots(p)?;
    let layout = print::print_layout(s, &ids, lim.bed, slots as usize);
    let mut objs = Vec::new();
    for o in &layout.objects {
        let root = o.object.root;
        let Some(b) = s.doc.body(root) else { continue };
        let f = objects::analyze(&part_meshes(s, &o.object), s.doc.print.pose(root), &lim);
        let e = analysis::estimate(&f, &lim, density, price, infill, walls);
        let holes: usize = o.object.parts.iter().map(|id| print::side_holes(s, *id, 1.5).map_or(0, |h| h.len())).sum();
        objs.push(json!({
            "body": root.0,
            "name": b.name,
            "parts": o.object.parts.iter().map(|id| id.0).collect::<Vec<_>>(),
            "plate": o.plate,
            "on_plate": o.on_plate,
            "posed": s.doc.print.has_pose(root),
            "size": v3(o.size),
            "fits": f.fits,
            "turn_to_fit": f.turn_to_fit,
            "support_area": f.support_area.round(),
            "support_volume": f.support_volume.round(),
            "steep_triangles": f.steep.len(),
            "contact_area": f.contact_area.round(),
            "small_footprint": analysis::small_footprint(&f),
            "bridges": f.spans.iter().filter(|x| x.kind == analysis::SpanKind::Bridge).map(|x| json!({"length": (x.length * 10.0).round() / 10.0, "at": v3(x.center), "too_long": x.length > lim.bridge})).collect::<Vec<_>>(),
            "ledges": f.spans.iter().filter(|x| x.kind == analysis::SpanKind::Ledge).map(|x| json!({"length": (x.length * 10.0).round() / 10.0, "at": v3(x.center)})).collect::<Vec<_>>(),
            "islands": f.islands.iter().map(|q| v3(*q)).collect::<Vec<_>>(),
            "thin_walls": f.thin.len(),
            "thinnest": f.thin.iter().map(|x| x.1).fold(f64::INFINITY, f64::min).min(1e9),
            "narrow_gaps": f.narrow.len(),
            "side_holes": holes,
            "volume": f.volume.round(),
            "grams": (e.grams * 10.0).round() / 10.0,
            "meters": (e.meters * 100.0).round() / 100.0,
            "cost": (e.cost * 100.0).round() / 100.0,
            "minutes": e.minutes.round(),
        }));
    }
    // Tight fits between different objects (a part sits against its own object on purpose).
    let models: Vec<PMesh> = ids.iter().filter_map(|id| s.doc.body(*id)).map(|b| PMesh::new(&b.mesh, DQuat::IDENTITY)).collect();
    let same = |a: ItemId, b: ItemId| layout.placed(a).is_some_and(|o| o.object.parts.contains(&b));
    let clear: Vec<Value> = analysis::clearances(&models, lim.gap.max(0.05), 1.0)
        .into_iter()
        .filter(|c| (c.overlap || c.min < lim.gap) && !same(ids[c.a], ids[c.b]) && !s.doc.print.fit_meant(ids[c.a], ids[c.b]))
        .map(|c| json!({ "a": ids[c.a].0, "b": ids[c.b].0, "min_gap": (c.min * 1000.0).round() / 1000.0, "overlap": c.overlap, "depth": (c.depth * 1000.0).round() / 1000.0 }))
        .collect();
    let plates: Vec<Value> = layout
        .plates
        .iter()
        .enumerate()
        .map(|(i, pl)| {
            json!({
                "name": pl.name,
                "objects": layout.objects.iter().filter(|o| o.plate == i).map(|o| o.object.root.0).collect::<Vec<_>>(),
                "colors": pl.colours.len(),
                "too_many_colors": slots > 0 && pl.colours.len() > slots,
                "prime_tower": pl.tower,
                "no_tower_room": pl.no_tower_room,
            })
        })
        .collect();
    Ok(json!({ "objects": objs, "bodies": objs, "plates": plates, "clearances": clear, "limits": lim }))
}

fn orient_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let id = one_body(s, p)?;
    let lim = limits(p)?;
    let keep = p.f64_or("keep", 5.0)?.clamp(1.0, 20.0) as usize;
    let o = object_of(s, id);
    let meshes = part_meshes(s, &o);
    let poses = objects::best_poses(&meshes, &lim, keep);
    let (merged, _) = objects::merged(&meshes);
    let pm = PMesh::new(&merged, DQuat::IDENTITY);
    let as_modelled = orient::score(
        &pm,
        DVec3::NEG_Z,
        lim.overhang.to_radians().sin(),
        &lim,
        pm.surface().max(1e-9),
        (pm.hi - pm.lo).length().max(1e-9),
        1,
    );
    Ok(json!({ "body": o.root.0, "parts": o.parts.iter().map(|i| i.0).collect::<Vec<_>>(), "poses": poses, "as_modelled": as_modelled }))
}

fn orient_all(s: &mut Session, p: &Params) -> Result<Value> {
    let ids = all_or_items(s, p)?;
    let lim = limits(p)?;
    let objs = print::print_objects(s, &ids);
    let mut turned = Vec::new();
    for o in &objs {
        let best = objects::best_poses(&part_meshes(s, o), &lim, 1);
        if let Some(b) = best.first() {
            let q = orient::quat(b);
            if q.angle_between(s.doc.print.pose(o.root)) > 1e-6 {
                turned.push(o.root.0);
            }
            s.doc.print.set_pose(o.root, q);
        }
    }
    Ok(json!({ "objects": objs.len(), "turned": turned }))
}

/// The filament slots a plate may use ("slots", default 4: one AMS; 0 for any number).
pub fn slots(p: &Params) -> Result<usize> {
    let n = p.f64_or("slots", 4.0)?;
    if !(n.is_finite() && (0.0..=64.0).contains(&n)) {
        return Err(EngineError::BadParams("slots must be 0 to 64".into()));
    }
    Ok(n as usize)
}

fn plates_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let ids = all_or_items(s, p)?;
    let lim = limits(p)?;
    let layout = print::print_layout(s, &ids, lim.bed, slots(p)?);
    let plates: Vec<Value> = layout
        .plates
        .iter()
        .enumerate()
        .map(|(i, pl)| {
            let objs: Vec<Value> = layout
                .objects
                .iter()
                .filter(|o| o.plate == i)
                .map(|o| {
                    json!({
                        "body": o.object.root.0,
                        "name": s.doc.body(o.object.root).map(|b| b.name.clone()),
                        "parts": o.object.parts.iter().map(|x| x.0).collect::<Vec<_>>(),
                        "on_plate": o.on_plate,
                        "kept": s.doc.print.pin(o.object.root).is_some(),
                        "at": [(o.center.x * 100.0).round() / 100.0, (o.center.y * 100.0).round() / 100.0],
                        "placed_by_hand": s.doc.print.spot(o.object.root).is_some(),
                        "size": v3(o.size),
                    })
                })
                .collect();
            json!({ "name": pl.name, "origin": [pl.origin.x, pl.origin.y], "objects": objs, "colors": pl.colours.len(), "prime_tower": pl.tower, "no_tower_room": pl.no_tower_room })
        })
        .collect();
    let overlaps: Vec<[u64; 2]> = layout.overlaps.iter().map(|(a, b)| [a.0, b.0]).collect();
    Ok(json!({ "plates": plates, "bed": lim.bed, "overlapping": overlaps }))
}

fn place_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let ids = p.ids("items")?;
    let [id] = ids.as_slice() else { return Err(EngineError::BadParams("give one object in items".into())) };
    s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    let root = object_of(s, *id).root;
    let plate = plate_index(p)?;
    let at: [f64; 2] = p.parse("at")?;
    if !at.iter().all(|v| v.is_finite() && v.abs() < 1e6) {
        return Err(EngineError::BadParams("at must be two numbers in mm".into()));
    }
    let turned = p.bool_or("turned", false);
    #[derive(serde::Deserialize)]
    struct Keep {
        item: u64,
        plate: usize,
        at: [f64; 2],
        #[serde(default)]
        turned: bool,
    }
    let keep: Vec<Keep> = if p.has("keep") { p.parse("keep")? } else { Vec::new() };
    for k in keep.iter().take(shapecraft_doc::print::MAX_POSES) {
        let id = ItemId(k.item);
        if s.doc.body(id).is_none() || k.plate >= shapecraft_doc::print::MAX_PLATES {
            continue;
        }
        let r = object_of(s, id).root;
        if r != root && s.doc.print.spot(r).is_none() {
            s.doc.print.set_spot(r, k.plate, k.at, k.turned);
        }
    }
    s.doc.print.set_spot(root, plate, at, turned);
    Ok(json!({ "object": root.0, "plate": plate, "at": at, "turned": turned }))
}

fn fit_meant_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let ids = p.ids("items")?;
    let [a, b] = ids.as_slice() else { return Err(EngineError::BadParams("give the two bodies in items".into())) };
    for id in [a, b] {
        s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    }
    let meant = p.bool_or("meant", true);
    s.doc.print.set_fit_meant(*a, *b, meant);
    Ok(json!({ "items": [a.0, b.0], "meant": meant }))
}

fn material_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let ids = if p.has("items") {
        p.ids("items")?
    } else {
        let mut v: Vec<ItemId> = Vec::new();
        for b in s.selection.iter().filter_map(Pick::body) {
            if !v.contains(&b) {
                v.push(b);
            }
        }
        v
    };
    if ids.is_empty() {
        return Err(EngineError::BadParams("pick the bodies (items) to set the material of".into()));
    }
    for id in &ids {
        s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    }
    let material = p.opt_str("material").map(str::trim).filter(|m| !m.is_empty());
    if let Some(m) = material
        && (m.chars().count() > 24 || !m.chars().all(|c| c.is_alphanumeric() || " -+()".contains(c)))
    {
        return Err(EngineError::BadParams(format!("\"{m}\" isn't a material name (letters, digits, - + ( ), at most 24)")));
    }
    for id in &ids {
        s.doc.print.set_material(*id, material);
    }
    Ok(json!({ "items": ids.iter().map(|i| i.0).collect::<Vec<_>>(), "material": material }))
}

fn plate_index(p: &Params) -> Result<usize> {
    let n = p.f64("plate")?;
    if !(n.is_finite() && n >= 0.0 && (n as usize) < shapecraft_doc::print::MAX_PLATES) {
        return Err(EngineError::BadParams(format!("plate must be 0 to {}", shapecraft_doc::print::MAX_PLATES - 1)));
    }
    Ok(n as usize)
}

fn plate_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let action = p.opt_str("action").unwrap_or(if p.has("plate") { "move" } else { "auto" }).to_string();
    let roots = |s: &Session, p: &Params| -> Result<Vec<ItemId>> {
        let mut out: Vec<ItemId> = Vec::new();
        for id in p.ids("items")? {
            s.doc.body(id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
            let r = object_of(s, id).root;
            if !out.contains(&r) {
                out.push(r);
            }
        }
        Ok(out)
    };
    match action.as_str() {
        "add" => {
            let count = if p.has("count") { p.f64("count")?.clamp(0.0, 1000.0) as usize } else { s.doc.print.plates.len() };
            let at = count.max(s.doc.print.plates.len());
            if at >= shapecraft_doc::print::MAX_PLATES {
                return Err(EngineError::NotAvailable(format!("a project holds at most {} plates", shapecraft_doc::print::MAX_PLATES)));
            }
            while s.doc.print.plates.len() <= at {
                s.doc.print.plates.push(Default::default());
            }
            Ok(json!({ "plate": at }))
        }
        "rename" => {
            let i = plate_index(p)?;
            let name = p.opt_str("name").unwrap_or("").to_string();
            s.doc.print.rename_plate(i, &name);
            Ok(json!({ "plate": i, "name": s.doc.print.plate_name(i) }))
        }
        "remove" => {
            let i = plate_index(p)?;
            s.doc.print.remove_plate(i);
            Ok(json!({ "removed": i }))
        }
        "move" => {
            let i = plate_index(p)?;
            let list = roots(s, p)?;
            // Everything else stays on the plate it's on now (as laid out before this move), so moving one object
            // doesn't send the rest elsewhere.
            if p.has("layout") {
                let plates: Vec<Vec<u64>> = p.parse("layout")?;
                for (k, ids) in plates.iter().enumerate().take(shapecraft_doc::print::MAX_PLATES) {
                    for id in ids {
                        let id = ItemId(*id);
                        if s.doc.body(id).is_some() && s.doc.print.pin(id).is_none() && !list.contains(&id) {
                            s.doc.print.set_pin(id, Some(k));
                        }
                    }
                }
            }
            for r in &list {
                s.doc.print.set_pin(*r, Some(i));
            }
            Ok(json!({ "plate": i, "objects": list.iter().map(|r| r.0).collect::<Vec<_>>() }))
        }
        "auto" => {
            if p.has("items") {
                for r in roots(s, p)? {
                    s.doc.print.set_pin(r, None);
                }
            } else {
                s.doc.print.pins.clear();
                s.doc.print.spots.clear();
            }
            Ok(json!({ "pins": s.doc.print.pins.len() }))
        }
        other => Err(EngineError::BadParams(format!("unknown action '{other}' (add, rename, remove, move, auto)"))),
    }
}

fn join_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    // Without items: the selected bodies (never every body, which would weld the whole model into one object).
    let ids = if p.has("items") {
        p.ids("items")?
    } else {
        let mut v: Vec<ItemId> = Vec::new();
        for b in s.selection.iter().filter_map(Pick::body) {
            if !v.contains(&b) {
                v.push(b);
            }
        }
        v
    };
    for id in &ids {
        s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
    }
    let apart = p.bool_or("apart", false);
    if ids.is_empty() || !apart && ids.len() < 2 && !p.has("with") {
        return Err(EngineError::BadParams(
            if apart { "Select the bodies to print on their own" } else { "Select two or more bodies to print as one object" }.into(),
        ));
    }
    if apart {
        for id in &ids {
            s.doc.print.join(*id, None);
        }
        return Ok(json!({ "apart": ids.len() }));
    }
    let with =
        if p.has("with") { p.id("with")? } else { *ids.first().ok_or_else(|| EngineError::BadParams("give the bodies to join".into()))? };
    s.doc.body(with).ok_or_else(|| EngineError::BadParams(format!("no body {}", with.0)))?;
    let mut n = 0;
    for id in ids.iter().filter(|id| **id != with) {
        s.doc.print.join(*id, Some(with));
        n += 1;
    }
    // The one they join prints with them, whatever it was set to before.
    s.doc.print.apart.retain(|a| *a != with);
    Ok(json!({ "joined": n, "with": with.0 }))
}

fn pose_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let ids = if p.has("items") { p.ids("items")? } else { chosen(s, p)? };
    let q = if p.bool_or("reset", false) {
        DQuat::IDENTITY
    } else if p.has("quat") {
        let q: [f64; 4] = p.parse("quat")?;
        let q = DQuat::from_xyzw(q[0], q[1], q[2], q[3]);
        if !q.is_finite() || q.length_squared() < 1e-12 {
            return Err(EngineError::BadParams("quat must be a finite, non-zero rotation".into()));
        }
        q.normalize()
    } else {
        let d = p.vec3("down")?;
        if !d.is_finite() || d.length_squared() < 1e-18 {
            return Err(EngineError::BadParams("down must be a finite, non-zero direction".into()));
        }
        print::pose_for(d)
    };
    let mut roots: Vec<ItemId> = Vec::new();
    for id in &ids {
        s.doc.body(*id).ok_or_else(|| EngineError::BadParams(format!("no body {}", id.0)))?;
        // A part turns with its whole object: the pose is the object's.
        let r = if p.bool_or("as_object", true) { object_of(s, *id).root } else { *id };
        if !roots.contains(&r) {
            roots.push(r);
        }
    }
    for r in &roots {
        s.doc.print.set_pose(*r, q);
    }
    Ok(json!({ "posed": roots.len(), "objects": roots.iter().map(|r| r.0).collect::<Vec<_>>(), "quat": [q.x, q.y, q.z, q.w] }))
}

fn teardrop_cmd(s: &mut Session, p: &Params) -> Result<Value> {
    let flat = p.bool_or("flat", false);
    let (body, faces) = if p.bool_or("all", false) {
        let body = one_body(s, p)?;
        let min_r = p.f64_or("min_radius", 1.5)?;
        (body, print::side_holes(s, body, if min_r.is_finite() { min_r.max(0.0) } else { 1.5 })?.into_iter().map(|h| h.face).collect())
    } else if p.has("face") {
        (one_body(s, p)?, vec![p.parse::<u32>("face")?])
    } else {
        match s.selection.iter().find_map(|k| match k {
            Pick::Face { body, face } => Some((*body, *face)),
            _ => None,
        }) {
            Some((b, f)) => (b, vec![f]),
            None => return Err(EngineError::NotAvailable("select a round hole's wall".into())),
        }
    };
    if faces.is_empty() {
        return Err(EngineError::NotAvailable("no round holes lie on their side here".into()));
    }
    // Each cut changes the face numbers, so the holes are found again by where they are.
    let holes: Vec<print::SideHole> = print::side_holes(s, body, 0.0)?.into_iter().filter(|h| faces.contains(&h.face)).collect();
    if holes.is_empty() {
        let shape = print::teardrop(s, body, faces[0], flat)?;
        model::set_body_shape(s, body, shape)?;
        s.selection.clear();
        return Ok(json!({ "body": body.0, "holes": 1 }));
    }
    let mut done = 0;
    for h in &holes {
        let now = print::side_holes(s, body, 0.0)?;
        let Some(face) = now.iter().find(|x| (x.center - h.center).length() < 1e-3 && (x.radius - h.radius).abs() < 1e-3).map(|x| x.face)
        else {
            continue;
        };
        let shape = print::teardrop(s, body, face, flat)?;
        model::set_body_shape(s, body, shape)?;
        done += 1;
    }
    s.selection.clear();
    Ok(json!({ "body": body.0, "holes": done }))
}

fn base_chamfer(s: &mut Session, p: &Params) -> Result<Value> {
    let body = one_body(s, p)?;
    let d = p.f64_or("distance", 0.4)?;
    if !(d.is_finite() && d > 0.0 && d < 100.0) {
        return Err(EngineError::BadParams("the distance must be more than 0 mm".into()));
    }
    let b = s.doc.body(body).ok_or_else(|| EngineError::BadParams(format!("no body {}", body.0)))?;
    if b.is_mesh() {
        return Err(EngineError::NotAvailable("a mesh body's edges can't be chamfered".into()));
    }
    let edges = print::base_edges(s, body)?;
    if edges.is_empty() {
        return Err(EngineError::NotAvailable(format!("{} has no edges on the plate", b.name)));
    }
    let shape = s.kernel.chamfer_edges(&b.shape, &edges, d)?;
    model::set_body_shape(s, body, shape)?;
    s.selection.clear();
    Ok(json!({ "body": body.0, "edges": edges.len() }))
}

fn fit_test(s: &mut Session, p: &Params) -> Result<Value> {
    let d = p.f64_or("diameter", 8.0)?;
    if !(d.is_finite() && (1.0..=100.0).contains(&d)) {
        return Err(EngineError::BadParams("the diameter must be 1 to 100 mm".into()));
    }
    let clear: Vec<f64> = if p.has("clearances") { p.parse("clearances")? } else { vec![0.1, 0.15, 0.2, 0.25, 0.3, 0.4] };
    if clear.is_empty() || clear.len() > 12 || !clear.iter().all(|c| c.is_finite() && (0.0..=5.0).contains(c)) {
        return Err(EngineError::BadParams("give 1 to 12 clearances of 0 to 5 mm".into()));
    }
    let mut clear = clear;
    clear.sort_by(f64::total_cmp);
    let (bar, peg) = print::fit_test(s, d, &clear)?;
    let a = model::add_result(s, bar, false)?;
    let b = model::add_result(s, peg, false)?;
    let names = (format!("Fit Test {}", clear.iter().map(|c| format!("{c}")).collect::<Vec<_>>().join("-")), format!("Fit Test Peg {d}"));
    if let Some(x) = s.doc.body_mut(a) {
        x.name = names.0;
    }
    if let Some(x) = s.doc.body_mut(b) {
        x.name = names.1;
    }
    Ok(json!({ "bodies": [a.0, b.0], "clearances": clear }))
}

fn snap_colors(s: &mut Session, p: &Params) -> Result<Value> {
    let within = p.f64_or("within", spools::SLIGHTLY_OFF)?;
    let only: Option<Vec<[f32; 3]>> = if p.has("colors") { Some(p.parse("colors")?) } else { None };
    let ids = if p.has("items") {
        p.ids("items")?
    } else {
        let sel: Vec<ItemId> = s.selection.iter().filter_map(Pick::body).collect();
        if sel.is_empty() { s.doc.bodies.iter().map(|b| b.id).collect() } else { sel }
    };
    let wanted = |c: [f32; 3]| only.as_ref().is_none_or(|l| l.iter().any(|o| spools::delta_e(*o, c) < 0.5));
    let snap = |c: [f32; 3]| {
        let (sp, d) = spools::nearest(c);
        (d > spools::EXACT && d <= within && wanted(c)).then(|| sp.color())
    };
    let mut changed = 0;
    for id in ids {
        let Some(b) = s.doc.body_mut(id) else { continue };
        if let Some(a) = b.appearance.as_mut()
            && let Some(c) = snap(a.color)
        {
            a.color = c;
            changed += 1;
        }
        for (_, c) in b.face_colors.iter_mut() {
            if let Some(n) = snap(*c) {
                *c = n;
                changed += 1;
            }
        }
    }
    Ok(json!({ "changed": changed }))
}
