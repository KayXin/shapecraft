//! The Print workspace's checks, fixes and exports.

use glam::DVec3;
use serde_json::json;
use std::sync::Arc;

use super::session;
use crate::Session;
use crate::print::analysis::{self, Limits, SpanKind};
use crate::print::mesh::PMesh;
use shapecraft_doc::{Body, ItemId};
use shapecraft_kernel::{BoolOp, Shape};

fn add(s: &mut Session, shape: Shape) -> ItemId {
    let mesh = Arc::new(s.kernel.tessellate(&shape, shapecraft_doc::project::deflection()).unwrap());
    let id = s.doc.alloc_id();
    let name = s.doc.next_body_name();
    s.doc.bodies.push(Body { id, name, shape, mesh, visible: true, appearance: None, face_colors: Vec::new(), facets: None });
    id
}

fn cube(s: &Session, lo: [f64; 3], size: [f64; 3]) -> Shape {
    s.kernel.make_box(DVec3::from_array(lo), DVec3::from_array(size)).unwrap()
}

fn union(s: &Session, parts: &[Shape]) -> Shape {
    let mut out = parts[0].clone();
    for p in &parts[1..] {
        out = s.kernel.boolean(BoolOp::Union, &out, p).unwrap();
    }
    out
}

fn findings(s: &Session, id: ItemId, lim: &Limits) -> analysis::Findings {
    let b = s.doc.body(id).unwrap();
    analysis::analyze(&PMesh::new(&b.mesh, s.doc.print.pose(id)), lim)
}

#[test]
fn a_plain_block_needs_no_support_and_fits_the_plate() {
    let mut s = session();
    let shape = cube(&s, [0.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    let id = add(&mut s, shape);
    let f = findings(&s, id, &Limits::default());
    assert!(f.support.is_empty() && f.islands.is_empty() && f.spans.is_empty() && f.thin.is_empty(), "{f:?}");
    assert!((f.contact_area - 400.0).abs() < 1.0, "{}", f.contact_area);
    assert!((f.volume - 4000.0).abs() < 1.0, "{}", f.volume);
    assert!(f.fits && !f.turn_to_fit);
    // Too long for an A1 mini's plate, but it fits turned.
    let lim = Limits { bed: [15.0, 30.0, 30.0], ..Default::default() };
    let tall = cube(&s, [0.0, 0.0, 0.0], [25.0, 10.0, 10.0]);
    let tid = add(&mut s, tall);
    let f = findings(&s, tid, &lim);
    assert!(f.fits && f.turn_to_fit);
}

#[test]
fn an_arch_is_a_bridge_that_is_fine_until_it_is_too_long() {
    let mut s = session();
    let parts = [
        cube(&s, [0.0, 0.0, 0.0], [5.0, 10.0, 10.0]),
        cube(&s, [25.0, 0.0, 0.0], [5.0, 10.0, 10.0]),
        cube(&s, [0.0, 0.0, 10.0], [30.0, 10.0, 3.0]),
    ];
    let shape = union(&s, &parts);
    let id = add(&mut s, shape);
    let f = findings(&s, id, &Limits { bridge: 25.0, ..Default::default() });
    let bridge = f
        .spans
        .iter()
        .find(|x| x.kind == SpanKind::Bridge)
        .unwrap_or_else(|| panic!("a bridge: {:?}", f.spans.iter().map(|x| (x.kind, x.length, x.center)).collect::<Vec<_>>()));
    assert!((bridge.length - 20.0).abs() < 0.2, "{}", bridge.length);
    assert!(f.support.is_empty(), "a 20 mm bridge prints with a 25 mm limit");
    let f = findings(&s, id, &Limits { bridge: 15.0, ..Default::default() });
    assert_eq!(f.long_bridges(&Limits { bridge: 15.0, ..Default::default() }), 1);
    assert!((f.support_area - 200.0).abs() < 2.0, "{}", f.support_area);
    assert!((f.support_volume - 2000.0).abs() < 20.0, "{}", f.support_volume);
}

#[test]
fn a_t_has_ledges_and_the_best_pose_is_upside_down() {
    let mut s = session();
    let parts = [cube(&s, [10.0, 0.0, 0.0], [10.0, 10.0, 20.0]), cube(&s, [0.0, 0.0, 20.0], [30.0, 10.0, 3.0])];
    let shape = union(&s, &parts);
    let id = add(&mut s, shape);
    let f = findings(&s, id, &Limits::default());
    let ledges: Vec<_> = f.spans.iter().filter(|x| x.kind == SpanKind::Ledge).collect();
    assert_eq!(ledges.len(), 2, "{:?}", f.spans);
    assert!(ledges.iter().all(|l| (l.length - 10.0).abs() < 0.2));
    assert!(f.support_area > 150.0);
    let v = s.execute("print_orient", &json!({"body": id.0})).unwrap().value;
    let best = &v["poses"][0];
    assert!(best["support_area"].as_f64().unwrap() < 1.0, "{best}");
    // Upside down (cap on the plate) or on its side (the T's outline on the plate): both need nothing.
    let down: Vec<f64> = serde_json::from_value(best["down"].clone()).unwrap();
    assert!(down[2] > -0.5, "not as modelled: {down:?}");
    let as_modelled = v["as_modelled"]["support_area"].as_f64().unwrap();
    assert!(as_modelled > 150.0, "{as_modelled}");
    // Set it: the model stays, the checks see it upside down.
    s.execute("print_pose", &json!({"items": [id.0], "down": down})).unwrap();
    assert!(s.doc.print.has_pose(id));
    let f = findings(&s, id, &Limits::default());
    assert!(f.support.is_empty() && f.spans.is_empty(), "{f:?}");
    assert!(s.doc.history.is_empty(), "a pose is no History step");
    s.execute("undo", &json!({})).unwrap();
    assert!(!s.doc.print.has_pose(id));
}

#[test]
fn a_floating_lump_starts_in_mid_air_and_thin_walls_and_narrow_gaps_show() {
    let mut s = session();
    let parts = [cube(&s, [0.0, 0.0, 0.0], [5.0, 5.0, 10.0]), cube(&s, [20.0, 0.0, 5.0], [5.0, 5.0, 5.0])];
    let shape = union(&s, &parts);
    let id = add(&mut s, shape);
    let f = findings(&s, id, &Limits::default());
    assert!(f.spans.iter().any(|x| x.kind == SpanKind::Floating));
    assert!(f.islands.iter().any(|p| (p.z - 5.0).abs() < 1e-6 && p.x > 19.0), "{:?}", f.islands);

    let fin = cube(&s, [0.0, 50.0, 0.0], [20.0, 0.5, 10.0]);
    let fid = add(&mut s, fin);
    let f = findings(&s, fid, &Limits::default());
    assert!(!f.thin.is_empty() && f.thin.iter().all(|(_, t)| (t - 0.5).abs() < 1e-3), "{:?}", &f.thin[..f.thin.len().min(3)]);

    let pair = [cube(&s, [0.0, 80.0, 0.0], [10.0, 10.0, 10.0]), cube(&s, [10.1, 80.0, 0.0], [10.0, 10.0, 10.0])];
    let shape = union(&s, &pair);
    let gid = add(&mut s, shape);
    let f = findings(&s, gid, &Limits::default());
    assert!(!f.narrow.is_empty() && f.narrow.iter().all(|(_, g)| (g - 0.1).abs() < 1e-3));
}

#[test]
fn clearances_between_parts_find_tight_gaps_and_overlaps() {
    let mut s = session();
    let shapes = [
        cube(&s, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
        cube(&s, [10.15, 0.0, 0.0], [10.0, 10.0, 10.0]),
        cube(&s, [5.0, 20.0, 0.0], [10.0, 10.0, 10.0]),
        cube(&s, [12.0, 22.0, 2.0], [10.0, 5.0, 5.0]),
    ];
    let ids: Vec<ItemId> = shapes.into_iter().map(|x| add(&mut s, x)).collect();
    let v = s.execute("print_check", &json!({"items": ids.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap().value;
    let c = v["clearances"].as_array().unwrap();
    let tight = c.iter().find(|x| x["a"] == ids[0].0 && x["b"] == ids[1].0).expect("the 0.15 gap");
    assert!((tight["min_gap"].as_f64().unwrap() - 0.15).abs() < 1e-3 && tight["overlap"] == false, "{tight}");
    let hit = c.iter().find(|x| x["a"] == ids[2].0 && x["b"] == ids[3].0).expect("the overlap");
    assert_eq!(hit["overlap"], true);
    assert!((hit["depth"].as_f64().unwrap() - 3.0).abs() < 0.1, "how far they run into each other: {hit}");
    assert_eq!(c.len(), 2, "{c:?}");
    // A fit marked as meant isn't warned about any more (and undo brings the warning back).
    s.execute("print_fit_meant", &json!({"items": [ids[3].0, ids[2].0]})).unwrap();
    let v = s.execute("print_check", &json!({"items": ids.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap().value;
    assert_eq!(v["clearances"].as_array().unwrap().len(), 1, "{v}");
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc.print.fits_meant.is_empty());
}

#[test]
fn an_object_put_down_by_hand_stays_where_it_was_put() {
    let mut s = session();
    let a = cube(&s, [0.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    let b = cube(&s, [40.0, 0.0, 0.0], [30.0, 10.0, 10.0]);
    let (a, b) = (add(&mut s, a), add(&mut s, b));
    s.execute("print_place", &json!({"items": [a.0], "plate": 0, "at": [30.0, 200.0]})).unwrap();
    let v = s.execute("print_plates", &json!({"printer": "bambu-x1c"})).unwrap().value;
    let objs = v["plates"][0]["objects"].as_array().unwrap();
    let pa = objs.iter().find(|o| o["body"] == a.0).unwrap();
    assert_eq!(pa["at"], json!([30.0, 200.0]), "{v}");
    assert_eq!(pa["placed_by_hand"], true);
    assert!(objs.iter().any(|o| o["body"] == b.0 && o["on_plate"] == true), "{v}");
    // Dragged past the edge: it stays on the plate.
    s.execute("print_place", &json!({"items": [a.0], "plate": 0, "at": [-50.0, 200.0]})).unwrap();
    let v = s.execute("print_plates", &json!({"printer": "bambu-x1c"})).unwrap().value;
    let pa = v["plates"][0]["objects"].as_array().unwrap().iter().find(|o| o["body"] == a.0).unwrap().clone();
    assert_eq!(pa["at"], json!([14.0, 200.0]), "{v}");
    // Put down on top of the other one (kept where it is): flagged.
    let v = s.execute("print_plates", &json!({"printer": "bambu-x1c"})).unwrap().value;
    let pb = v["plates"][0]["objects"].as_array().unwrap().iter().find(|o| o["body"] == b.0).unwrap().clone();
    let keep = json!([{"item": b.0, "plate": 0, "at": pb["at"]}]);
    s.execute("print_place", &json!({"items": [a.0], "plate": 0, "at": pb["at"], "keep": keep})).unwrap();
    assert!(s.doc.print.spot(b).is_some(), "the other one stays where it was");
    let v = s.execute("print_plates", &json!({"printer": "bambu-x1c"})).unwrap().value;
    assert_eq!(v["overlapping"], json!([[a.0, b.0]]), "{v}");
    // Arranging again lets it go.
    s.execute("print_plate", &json!({"action": "auto"})).unwrap();
    assert!(s.doc.print.spots.is_empty() && s.doc.print.pins.is_empty());
}

#[test]
fn a_side_hole_becomes_a_teardrop_and_stops_needing_support() {
    let mut s = session();
    let block = cube(&s, [0.0, 0.0, 0.0], [20.0, 20.0, 20.0]);
    let hole = s.kernel.extrude_circle(DVec3::new(-1.0, 10.0, 10.0), 4.0, DVec3::X * 22.0).unwrap();
    let shape = s.kernel.boolean(BoolOp::Subtract, &block, &hole).unwrap();
    let id = add(&mut s, shape);
    let lim = Limits::default();
    let before = findings(&s, id, &lim).support_area;
    assert!(before > 10.0, "the hole's roof overhangs: {before}");
    let holes = crate::print::side_holes(&s, id, 1.5).unwrap();
    assert_eq!(holes.len(), 1);
    assert!((holes[0].radius - 4.0).abs() < 0.05);
    let v0 = super::volume(&mut s);
    s.execute("print_teardrop", &json!({"body": id.0, "all": true})).unwrap();
    let cut = v0 - super::volume(&mut s);
    assert!(cut > 1.0 && cut < 100.0, "roof volume {cut}");
    let after = findings(&s, id, &lim).support_area;
    assert!(after < before * 0.2, "{before} → {after}");
    assert!(crate::print::side_holes(&s, id, 1.5).unwrap().is_empty());
    assert_eq!(s.doc.history.last().unwrap().kind, "print_teardrop");
    // Stood on its end the hole is upright: nothing to fix.
    s.execute("undo", &json!({})).unwrap();
    s.execute("print_pose", &json!({"items": [id.0], "down": [-1, 0, 0]})).unwrap();
    assert!(crate::print::side_holes(&s, id, 1.5).unwrap().is_empty());
}

#[test]
fn the_base_chamfer_bevels_only_the_edges_on_the_plate() {
    let mut s = session();
    let shape = cube(&s, [0.0, 0.0, 0.0], [20.0, 10.0, 5.0]);
    let id = add(&mut s, shape);
    assert_eq!(crate::print::base_edges(&s, id).unwrap().len(), 4);
    let v0 = super::volume(&mut s);
    s.execute("print_base_chamfer", &json!({"body": id.0, "distance": 0.5})).unwrap();
    let cut = v0 - super::volume(&mut s);
    // A 0.5 × 0.5 / 2 prism along 60 mm of edge.
    assert!((cut - 7.5).abs() < 0.2, "{cut}");
}

#[test]
fn the_fit_test_makes_a_bar_and_a_peg() {
    let mut s = session();
    let v = s.execute("print_fit_test", &json!({"diameter": 6, "clearances": [0.3, 0.1, 0.2]})).unwrap().value;
    assert_eq!(v["bodies"].as_array().unwrap().len(), 2);
    assert_eq!(v["clearances"], json!([0.1, 0.2, 0.3]));
    assert!(s.doc.bodies[0].name.starts_with("Fit Test"));
    // Three holes through the bar: 3 × π r² × 5 out of the block.
    let bar = s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume;
    let pitch = 6.0 + 0.6 + 4.0;
    let block = (pitch * 3.0 + 2.0) * 16.0 * 5.0;
    let holes: f64 = [0.1, 0.2, 0.3].iter().map(|c| std::f64::consts::PI * (3.0 + c) * (3.0 + c) * 5.0).sum();
    assert!(block - holes - bar > 0.0 && block - holes - bar < 40.0, "notches only: {}", block - holes - bar);
    // Its notches' floors are low points, but they stand on the bar: nothing starts in mid-air.
    for id in [s.doc.bodies[0].id, s.doc.bodies[1].id] {
        let f = findings(&s, id, &Limits::default());
        assert!(f.islands.is_empty(), "{:?}", f.islands);
    }
}

#[test]
fn colours_slightly_off_a_spool_snap_to_it() {
    let mut s = session();
    let shape = cube(&s, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let id = add(&mut s, shape);
    // Bambu PLA Basic Red is #C12E1F; this is a touch off. Face 0 is a colour of its own (far from any spool).
    s.execute(
        "set_appearance",
        &json!({"items": [id.0], "appearance": {"name": "Red", "color": [0.77, 0.19, 0.13], "metal": 0, "gloss": 0.3}}),
    )
    .unwrap();
    s.execute("set_face_color", &json!({"body": id.0, "faces": [0], "color": [0.5, 0.95, 0.1]})).unwrap();
    let (sp, d) = crate::print::spools::nearest([0.77, 0.19, 0.13]);
    assert_eq!(sp.name, "Red");
    assert!(d > 0.6 && d < 3.0, "{d}");
    s.execute("print_snap_colors", &json!({})).unwrap();
    let b = s.doc.body(id).unwrap();
    let c = b.appearance.as_ref().unwrap().color;
    assert_eq!(c.map(|v| (v * 255.0).round() as u32), [0xC1, 0x2E, 0x1F]);
    let near = crate::print::spools::nearest([0.5, 0.95, 0.1]).1;
    if near > crate::print::spools::SLIGHTLY_OFF {
        assert_eq!(b.face_colors[0].1, [0.5, 0.95, 0.1], "a colour far from every spool stays");
    }
}

#[test]
fn a_3mf_carries_painted_faces_per_triangle_and_bodies_go_in_their_print_pose() {
    let mut s = session();
    let shape = cube(&s, [0.0, 0.0, 0.0], [10.0, 10.0, 50.0]);
    let id = add(&mut s, shape);
    s.execute("set_appearance", &json!({"items": [id.0], "appearance": {"name": "White", "color": [1, 1, 1], "metal": 0, "gloss": 0.3}}))
        .unwrap();
    s.execute("set_face_color", &json!({"body": id.0, "faces": [0], "color": [0, 0, 0]})).unwrap();
    let dir = std::env::temp_dir().join(format!("shapecraft-print-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.3mf");
    s.execute("export_3mf", &json!({"path": path})).unwrap();
    let parts = crate::formats::read_3mf(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(parts.len(), 1);
    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
    assert!(text.contains("#000000FF") && text.contains("#FFFFFFFF"));
    let painted = text.matches(" p1=\"1\"").count();
    assert!(painted >= 2, "the black face's triangles: {painted}");

    // Lying down for printing: 10 mm tall in the file, on the plate, the model untouched.
    s.execute("print_pose", &json!({"items": [id.0], "down": [1, 0, 0]})).unwrap();
    let stl = dir.join("p.stl");
    s.execute("export_stl", &json!({"path": stl, "print_pose": true, "printer": "bambu-a1-mini"})).unwrap();
    let (pts, _) = crate::formats::read_stl(&std::fs::read(&stl).unwrap()).unwrap();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    assert!((hi[2] - lo[2] - 10.0).abs() < 1e-3 && lo[2].abs() < 1e-3, "{lo:?} {hi:?}");
    assert!(lo[0] >= 0.0 && hi[0] <= 180.0 && lo[1] >= 0.0 && hi[1] <= 180.0, "on the A1 mini's plate: {lo:?} {hi:?}");
    let (_, model_hi) = s.doc.body(id).unwrap().mesh.bounds().unwrap();
    assert!((model_hi[2] - 50.0).abs() < 1e-3);
    let _ = std::fs::remove_dir_all(&dir);
}

fn colour(s: &mut Session, id: ItemId, c: [f32; 3]) {
    s.execute("set_appearance", &json!({"items": [id.0], "appearance": {"name": "C", "color": c, "metal": 0, "gloss": 0.3}})).unwrap();
}

#[test]
fn an_inlay_prints_as_a_part_of_the_body_it_sits_in() {
    let mut s = session();
    // A grey slab standing up (as designed) with a red tile sunk into its front, and a grey foot beside it.
    let slab = cube(&s, [0.0, 0.0, 0.0], [60.0, 4.0, 40.0]);
    let pocket = cube(&s, [20.0, -1.0, 10.0], [20.0, 2.0, 20.0]);
    let slab = s.kernel.boolean(BoolOp::Subtract, &slab, &pocket).unwrap();
    let tile = cube(&s, [20.0, 0.0, 10.0], [20.0, 1.0, 20.0]);
    let foot = cube(&s, [80.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    let (a, b, c) = (add(&mut s, slab), add(&mut s, tile), add(&mut s, foot));
    colour(&mut s, b, [0.8, 0.1, 0.1]);
    let v = s.execute("print_plates", &json!({})).unwrap().value;
    let objs = v["plates"][0]["objects"].as_array().unwrap();
    assert_eq!(objs.len(), 2, "{v}");
    let slab_obj = objs.iter().find(|o| o["body"] == a.0).unwrap();
    assert_eq!(slab_obj["parts"], json!([a.0, b.0]));
    // Laid on its back, the tile face down: one turn for both, nothing scattered, no support for the tile.
    s.execute("print_pose", &json!({"items": [b.0], "down": [0, -1, 0]})).unwrap();
    assert!(s.doc.print.has_pose(a) && !s.doc.print.has_pose(b));
    let v = s.execute("print_check", &json!({})).unwrap().value;
    let o = v["objects"].as_array().unwrap().iter().find(|o| o["body"] == a.0).unwrap().clone();
    assert!(o["support_area"].as_f64().unwrap() < 1.0, "{o}");
    assert!(o["islands"].as_array().unwrap().is_empty(), "{o}");
    assert!(v["clearances"].as_array().unwrap().is_empty(), "a part against its own object is no tight fit: {v}");
    // Two colours: the prime tower's corner is kept.
    assert!(v["plates"][0]["prime_tower"].is_array());
    // Printed apart by hand, it's its own object.
    s.execute("print_join", &json!({"items": [b.0], "apart": true})).unwrap();
    let v = s.execute("print_plates", &json!({})).unwrap().value;
    assert_eq!(v["plates"][0]["objects"].as_array().unwrap().len(), 3);
    s.execute("print_join", &json!({"items": [a.0, b.0, c.0]})).unwrap();
    let v = s.execute("print_plates", &json!({})).unwrap().value;
    assert_eq!(v["plates"][0]["objects"].as_array().unwrap().len(), 1, "{v}");
    // Every turn and join was print setting only: the model stands as designed.
    let (_, hi) = s.doc.body(a).unwrap().mesh.bounds().unwrap();
    assert!((hi[2] - 40.0).abs() < 1e-3);
}

#[test]
fn what_one_plate_cant_hold_goes_on_more_and_the_3mf_keeps_them() {
    let mut s = session();
    let mut ids = Vec::new();
    for k in 0..3 {
        let shape = cube(&s, [k as f64 * 300.0, 0.0, 0.0], [150.0, 150.0, 10.0]);
        ids.push(add(&mut s, shape));
    }
    // A red inlay on the first: a two-part object.
    let tile = cube(&s, [10.0, 10.0, 10.0], [30.0, 30.0, 1.0]);
    let t = add(&mut s, tile);
    colour(&mut s, t, [0.8, 0.1, 0.1]);
    let v = s.execute("print_plates", &json!({"printer": "bambu-a1-mini"})).unwrap().value;
    let plates = v["plates"].as_array().unwrap();
    assert_eq!(plates.len(), 3, "{v}");
    assert_eq!(plates[1]["origin"], json!([180.0 * 1.2, 0.0]));
    s.execute("print_plate", &json!({"action": "rename", "plate": 0, "name": "Base & tile"})).unwrap();
    s.execute("print_plate", &json!({"action": "move", "plate": 2, "items": [t.0]})).unwrap();
    let v = s.execute("print_plates", &json!({"printer": "bambu-a1-mini"})).unwrap().value;
    assert_eq!(v["plates"][2]["objects"].as_array().unwrap().iter().filter(|o| o["body"] == ids[0].0).count(), 1, "{v}");
    let dir = std::env::temp_dir().join(format!("shapecraft-plates-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.3mf");
    s.execute("export_3mf", &json!({"path": path, "print_pose": true, "printer": "bambu-a1-mini"})).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(text.contains("<components>") && text.matches("<component ").count() == 2, "the tile is a part of its slab");
    assert_eq!(text.matches("<plate>").count(), 3);
    assert!(text.contains("value=\"Base &amp; tile\""));
    // Each object on its plate's spot of the grid.
    let parts = crate::formats::read_3mf(&bytes).unwrap();
    let mut xs: Vec<f64> = Vec::new();
    for p in &parts {
        let lo = p.points.iter().map(|v| v.x).fold(f64::INFINITY, f64::min);
        xs.push(lo);
    }
    xs.sort_by(f64::total_cmp);
    assert!(xs[0] >= 0.0 && xs[0] < 180.0, "{xs:?}");
    assert!(xs.iter().any(|x| *x > 216.0 && *x < 396.0), "plate 2 is 216 mm along: {xs:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The project settings in a stored (uncompressed) 3MF's text.
fn project_settings(text: &str) -> serde_json::Value {
    let at = text.find("Metadata/project_settings.config").unwrap();
    let start = at + text[at..].find("{\n").unwrap();
    let end = start + text[start..].find("\n}").unwrap() + 2;
    serde_json::from_str(&text[start..end]).unwrap()
}

#[test]
fn for_bambu_studio_the_3mf_is_a_project_on_the_printers_own_presets() {
    let mut s = session();
    // A white block with one black face, a red tile sunk into it, and a second block.
    let block = cube(&s, [0.0, 0.0, 0.0], [40.0, 40.0, 10.0]);
    let pocket = cube(&s, [10.0, 10.0, 9.0], [20.0, 20.0, 2.0]);
    let block = s.kernel.boolean(BoolOp::Subtract, &block, &pocket).unwrap();
    let a = add(&mut s, block);
    let tile = cube(&s, [10.0, 10.0, 9.0], [20.0, 20.0, 1.0]);
    let t = add(&mut s, tile);
    let other = cube(&s, [100.0, 0.0, 0.0], [20.0, 20.0, 20.0]);
    let _ = add(&mut s, other);
    colour(&mut s, a, [1.0, 1.0, 1.0]);
    colour(&mut s, t, [0.8, 0.1, 0.1]);
    s.execute("set_face_color", &json!({"body": a.0, "faces": [0], "color": [0, 0, 0]})).unwrap();
    let dir = std::env::temp_dir().join(format!("shapecraft-bambu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.3mf");
    s.execute("export_3mf", &json!({"path": path, "print_pose": true, "printer": "bambu-x1c", "slicer": "Bambu Studio"})).unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
    assert!(text.contains("<metadata name=\"Application\">BambuStudio-02.00.00.00</metadata>"));
    assert!(text.contains("Metadata/project_settings.config"));
    let cfg = project_settings(&text);
    assert_eq!(cfg["printer_settings_id"], "Bambu Lab X1 Carbon 0.4 nozzle");
    assert_eq!(cfg["print_settings_id"], "0.20mm Standard @BBL X1C");
    // White, red, the grey block, then the painted black: four filaments, each Bambu PLA Basic.
    assert_eq!(cfg["filament_colour"], json!(["#FFFFFF", "#CC1A1A", "#B3B3B8", "#000000"]), "{cfg}");
    assert_eq!(cfg["filament_settings_id"].as_array().unwrap().len(), 4);
    // Process, four filaments, printer (with Bambu Studio installed here, no inherited group: every setting is in).
    if let Some(g) = cfg.get("inherits_group") {
        assert_eq!(g.as_array().unwrap().len(), 6);
    }
    assert_eq!(cfg["different_settings_to_system"].as_array().unwrap().len(), 6);
    assert!(cfg["printable_height"].as_str().is_some(), "Bambu Studio crashes reading a project without it (#145)");
    let variants = cfg["filament_extruder_variant"].as_array().unwrap().len();
    assert_eq!(variants, cfg["filament_self_index"].as_array().unwrap().len());
    assert_eq!(variants, 8, "two variants per filament on the X1C");
    assert_eq!(cfg["enable_prime_tower"], "1");
    assert_eq!(cfg["flush_volumes_matrix"].as_array().unwrap().len(), 16, "four filaments by four, one nozzle");
    assert_eq!(cfg["wipe_tower_x"].as_array().unwrap().len(), 1);
    // The black face in Bambu's own paint: filament 4.
    assert!(text.matches("paint_color=\"1C\"").count() >= 2, "the black face's triangles");
    assert!(!text.contains(" p1=\""), "no standard per-triangle colour for Bambu Studio");
    // Any other slicer gets the plain 3MF.
    s.execute("export_3mf", &json!({"path": path, "print_pose": true, "printer": "bambu-x1c", "slicer": "OrcaSlicer"})).unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
    assert!(text.contains("<metadata name=\"Application\">ShapeCraft</metadata>") && !text.contains("project_settings"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_part_that_only_just_fits_the_bed_gets_a_plate_of_its_own() {
    let mut s = session();
    // 176 mm wide on the A1 mini's 180 mm bed: inside the bed, not inside its clear edge.
    let long = cube(&s, [0.0, 0.0, 0.0], [176.0, 60.0, 5.0]);
    let a = add(&mut s, long);
    let wide = cube(&s, [0.0, 100.0, 0.0], [176.0, 60.0, 5.0]);
    let b = add(&mut s, wide);
    let small = cube(&s, [300.0, 0.0, 0.0], [20.0, 20.0, 5.0]);
    let c = add(&mut s, small);
    colour(&mut s, c, [0.8, 0.1, 0.1]);
    let v = s.execute("print_plates", &json!({"printer": "bambu-a1-mini"})).unwrap().value;
    let plates = v["plates"].as_array().unwrap();
    assert_eq!(plates.len(), 3, "{v}");
    for id in [a, b, c] {
        let p = plates.iter().find(|p| p["objects"].as_array().unwrap().iter().any(|o| o["body"] == id.0)).unwrap();
        let o = p["objects"].as_array().unwrap().iter().find(|o| o["body"] == id.0).unwrap();
        assert_eq!(o["on_plate"], true, "{v}");
    }
    assert!(plates.iter().all(|p| p["objects"].as_array().unwrap().len() == 1), "{v}");
}

/// Each object's footprint in a written 3MF: (name, x min, y min, x max, y max).
fn footprints(path: &std::path::Path) -> Vec<(String, f64, f64, f64, f64)> {
    let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
    let model = &text[text.find("<resources>").unwrap()..text.find("</resources>").unwrap()];
    let num = |s: &str, key: &str| -> f64 {
        let at = s.find(key).unwrap() + key.len();
        s[at..at + s[at..].find('"').unwrap()].parse().unwrap()
    };
    model
        .split("<object ")
        .skip(1)
        .filter(|o| o.contains("<vertex "))
        .map(|o| {
            let name = o[o.find("name=\"").unwrap() + 6..].split('"').next().unwrap().to_string();
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for v in o.split("<vertex ").skip(1) {
                let (x, y) = (num(v, "x=\""), num(v, "y=\""));
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
            (name, x0, y0, x1, y1)
        })
        .collect()
}

#[test]
fn the_slicer_gets_every_object_where_the_print_workspace_shows_it() {
    let mut s = session();
    let l1 = cube(&s, [0.0, 0.0, 0.0], [60.0, 15.0, 10.0]);
    let l2 = cube(&s, [0.0, 0.0, 0.0], [15.0, 40.0, 10.0]);
    let l = union(&s, &[l1, l2]);
    let a = add(&mut s, l);
    let c = cube(&s, [100.0, 0.0, 0.0], [20.0, 20.0, 20.0]);
    let b = add(&mut s, c);
    let p = cube(&s, [200.0, 0.0, 0.0], [10.0, 10.0, 40.0]);
    let c = add(&mut s, p);
    // The L in the front left corner, the cube at the back right, the post on plate 2.
    s.execute("print_place", &json!({"items": [a.0], "plate": 0, "at": [40.0, 40.0]})).unwrap();
    let keep = json!([{"item": a.0, "plate": 0, "at": [40.0, 40.0]}]);
    s.execute("print_place", &json!({"items": [b.0], "plate": 0, "at": [250.0, 200.0], "keep": keep})).unwrap();
    s.execute("print_plate", &json!({"action": "add"})).unwrap();
    s.execute("print_place", &json!({"items": [c.0], "plate": 1, "at": [100.0, 100.0]})).unwrap();
    let dir = std::env::temp_dir().join(format!("shapecraft-spots-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.3mf");
    // As the app sends it: the H2S, with the (unused) custom printer size along.
    let send = json!({"path": path, "print_pose": true, "printer": "bambu-h2s", "size": [256.0, 256.0, 256.0], "slots": 4, "slicer": "Bambu Studio"});
    s.execute("export_3mf", &send).unwrap();
    let f = footprints(&path);
    assert_eq!(f[0], ("Body 01".into(), 10.0, 20.0, 70.0, 60.0), "{f:?}");
    assert_eq!(f[1], ("Body 02".into(), 240.0, 190.0, 260.0, 210.0), "{f:?}");
    // Plate 2 starts 340 × 1.2 to the right, as in Bambu Studio's plate grid.
    assert_eq!(f[2], ("Body 03".into(), 503.0, 95.0, 513.0, 105.0), "{f:?}");
    // Only the cube (as Send does with a selection): still at the back right, not packed again on its own.
    let mut one = send.clone();
    one["items"] = json!([b.0]);
    s.execute("export_3mf", &one).unwrap();
    assert_eq!(footprints(&path), vec![("Body 02".into(), 240.0, 190.0, 260.0, 210.0)]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tiny Bambu Lab preset folder: a printer, its process and three filaments.
fn bambu_fixture(dir: &std::path::Path) {
    let put = |kind: &str, name: &str, v: serde_json::Value| {
        let d = dir.join(kind);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(format!("{name}.json")), v.to_string()).unwrap();
    };
    put(
        "machine",
        "Bambu Lab A1 mini 0.4 nozzle",
        json!({"name": "Bambu Lab A1 mini 0.4 nozzle", "instantiation": "true", "printable_height": "180",
               "printable_area": ["0x0", "180x0", "180x180", "0x180"], "machine_start_gcode": "{if x}G28{endif}"}),
    );
    put("process", "0.20mm Standard @BBL A1M", json!({"name": "0.20mm Standard @BBL A1M", "enable_prime_tower": "1", "wall_loops": "2"}));
    let fil = |name: &str, ty: &str, id: &str, temp: &str| {
        json!({"name": name, "instantiation": "true", "filament_id": id, "filament_type": [ty], "nozzle_temperature": [temp],
               "compatible_printers": ["Bambu Lab A1 mini 0.4 nozzle"]})
    };
    put("filament", "Bambu PLA Basic @BBL A1M", fil("Bambu PLA Basic @BBL A1M", "PLA", "GFA00", "220"));
    put("filament", "Generic PETG @BBL A1M", fil("Generic PETG @BBL A1M", "PETG", "GFG99", "255"));
    put("filament", "Generic TPU @BBL A1M", fil("Generic TPU @BBL A1M", "TPU", "GFU99", "230"));
}

#[test]
fn each_material_gets_its_own_filament_preset_in_a_bambu_project() {
    let mut s = session();
    let a = cube(&s, [0.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    let a = add(&mut s, a);
    let b = cube(&s, [40.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    let b = add(&mut s, b);
    let c = cube(&s, [80.0, 0.0, 0.0], [20.0, 20.0, 10.0]);
    let c = add(&mut s, c);
    let d = cube(&s, [120.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let d = add(&mut s, d);
    s.execute("print_material", &json!({"items": [b.0, c.0], "material": "PETG"})).unwrap();
    s.execute("print_material", &json!({"items": [d.0], "material": "TPU"})).unwrap();
    assert!(s.execute("print_material", &json!({"items": [d.0], "material": "<x>"})).is_err());
    let dir = std::env::temp_dir().join(format!("shapecraft-bambu-mat-{}", std::process::id()));
    let presets = dir.join("BBL");
    bambu_fixture(&presets);
    let path = dir.join("m.3mf");
    let export = |s: &mut crate::Session, presets: &str| {
        s.execute(
            "export_3mf",
            &json!({"path": path, "print_pose": true, "printer": "bambu-a1-mini", "slicer": "Bambu Studio", "bambu_presets": presets}),
        )
        .unwrap();
        project_settings(&String::from_utf8_lossy(&std::fs::read(&path).unwrap()))
    };
    let cfg = export(&mut s, presets.to_str().unwrap());
    // All four the same grey: PLA, PETG (two bodies, one slot), TPU.
    assert_eq!(cfg["filament_type"], json!(["PLA", "PETG", "TPU"]), "{cfg}");
    assert_eq!(cfg["filament_settings_id"], json!(["Bambu PLA Basic @BBL A1M", "Generic PETG @BBL A1M", "Generic TPU @BBL A1M"]));
    assert_eq!(cfg["filament_ids"], json!(["GFA00", "GFG99", "GFU99"]));
    assert_eq!(cfg["nozzle_temperature"], json!(["220", "255", "230"]), "each slot's own preset settings");
    assert_eq!(cfg["wall_loops"], "2", "the process preset's");
    assert_eq!(cfg["machine_start_gcode"], "{if x}G28{endif}", "the printer preset's");
    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
    assert_eq!(text.matches("key=\"extruder\" value=\"2\"").count(), 2, "both PETG bodies on slot 2");
    // No Bambu Studio: the preset names (Generic by Bambu's naming) and what its slicer needs.
    let cfg = export(&mut s, "none");
    assert_eq!(cfg["filament_settings_id"], json!(["Bambu PLA Basic @BBL A1M", "Generic PETG @BBL A1M", "Generic TPU @BBL A1M"]));
    assert_eq!(cfg["printable_height"], "180");
    assert!(cfg.get("wall_loops").is_none());
    // The material goes with the project and its undo.
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.print.material(d), None);
    assert_eq!(s.doc.print.material(b), Some("PETG"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = a;
}
