//! The Shapr3D round trip: bodies, sketches, folders and looks out and back, and Shapr3D steps coming back as
//! ours.

use serde_json::json;

use super::{session, volume};

#[test]
fn imported_nested_folders_remain_a_tree_when_exported_again() {
    let dir = std::env::temp_dir().join(format!("shapecraft-nested-shapr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("nested.shapr");
    let mut s = session();
    let shape = s.kernel.make_box(glam::DVec3::ZERO, glam::DVec3::ONE).unwrap();
    let brep = s.kernel.to_brep(&shape).unwrap().remove(0);
    let xt = shapecraft_xt::write_body(&brep, shapecraft_xt::Format::Binary).unwrap();
    let mut w = shapecraft_shapr::Writer::fresh().unwrap();
    for name in ["Left", "Right"] {
        w.import_body(name, &xt, &["Assembly".into(), name.into()], Default::default()).unwrap();
    }
    std::fs::write(&path, w.finish().unwrap()).unwrap();
    s.execute("import_file", &json!({"path":path})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert_eq!(s.doc.folders.len(), 3);
    let root = s.doc.folders.iter().find(|f| f.name == "Assembly").unwrap();
    assert_eq!(root.items.len(), 2);
    for child in ["Left", "Right"] {
        let folder = s.doc.folders.iter().find(|f| f.name == child).unwrap();
        assert!(root.items.contains(&folder.id));
        assert_eq!(folder.items.len(), 1);
        assert_eq!(s.doc.body(folder.items[0]).unwrap().name, child);
    }
    // Force a fresh export: passing the original workspace through would hide a broken folder traversal.
    s.doc.shapr = None;
    let out = dir.join("out.shapr");
    s.execute("export_shapr", &json!({"path":out})).unwrap();
    let back = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&out).unwrap()).unwrap();
    for b in back.bodies {
        assert_eq!(b.folder, vec!["Assembly".to_string(), b.name.unwrap()]);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A project written as a Shapr3D file reads back with the same solids and remembers the file; exporting the
/// linked project again keeps unchanged bodies, and a changed body becomes a Delete step plus a new Import.
#[test]
fn shapr_export_import_and_linked_round_trip() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let first = dir.join("a.shapr");
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("select", &json!({"picks": [{"kind": "region", "sketch": sk.0, "region": 0}]})).unwrap();
    s.execute("extrude", &json!({"distance": 5})).unwrap();
    let body = s.doc.bodies[0].id;
    s.execute("fillet", &json!({"body": body.0, "radius": 1})).unwrap();
    let v0 = volume(&mut s);
    let out = s.execute("export_shapr", &json!({"path": first})).unwrap().value;
    assert_eq!(out["imported"], 1);
    assert_eq!(out["linked"], false);

    // Without a cached partition the bodies come from the imported prototypes; nothing is linked to a step
    // until Shapr3D has replayed the file, so this checks geometry only.
    let mut t = session();
    let got = t.execute("import_file", &json!({"path": first})).unwrap().value;
    assert_eq!(got["bodies"].as_array().unwrap().len(), 1);
    assert!((volume(&mut t) - v0).abs() < 1e-3 * v0);
    assert!(t.doc.shapr.is_some());

    // Linked export: pretend the body came from that file's import step; untouched it is kept, changed it is replaced.
    let read = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&first).unwrap()).unwrap();
    let step = read.steps.iter().find(|s| s.op == "MaterializeImportedBodies").unwrap().node;
    let id = t.doc.bodies[0].id;
    let shape = t.doc.bodies[0].shape.clone();
    let m = t.kernel.mass_props(&shape).unwrap();
    let b = t.kernel.bounds(&shape).unwrap();
    let fp: Vec<f64> = [m.volume, m.area, t.kernel.face_count(&shape).unwrap() as f64]
        .into_iter()
        .chain(m.centroid.to_array())
        .chain(b.min.to_array())
        .chain(b.max.to_array())
        .collect();
    let name = t.doc.bodies[0].name.clone();
    t.doc.shapr.as_mut().unwrap().bodies = vec![shapecraft_doc::ShaprBody {
        body: id,
        step,
        item_name_id: None,
        name,
        fingerprint: fp,
        mesh_fingerprint: false,
        color: None,
        hidden: false,
        extrude: None,
    }];
    let kept = t.execute("export_shapr", &json!({"path": dir.join("b.shapr")})).unwrap().value;
    assert_eq!((kept["kept"].as_u64(), kept["imported"].as_u64(), kept["deleted"].as_u64()), (Some(1), Some(0), Some(0)));
    // Moved only: the import's placement moves it, nothing is replaced.
    t.execute("translate", &json!({"items": [id.0], "by": [5, 0, 0]})).unwrap();
    let moved = t.execute("export_shapr", &json!({"path": dir.join("m.shapr")})).unwrap().value;
    assert_eq!((moved["moved"].as_u64(), moved["deleted"].as_u64(), moved["imported"].as_u64()), (Some(1), Some(0), Some(0)));
    let file = shapecraft_shapr::ShaprFile::read(&dir.join("m.shapr")).unwrap();
    let db = file.db().unwrap();
    let tr: Vec<u8> = db.conn.query_row("SELECT Transform FROM HistoryImportedBodies", [], |r| r.get(0)).unwrap();
    let m: Vec<f64> = shapecraft_shapr::unpack(&tr).unwrap().as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!((m[12] - 0.005).abs() < 1e-12 && m[13] == 0.0 && m[0] == 1.0, "{m:?}");
    // Read back before Shapr3D replays it (no cached partitions), the body sits where the placement puts it.
    let mut u = session();
    u.execute("import_file", &json!({"path": dir.join("m.shapr")})).unwrap();
    let b = u.kernel.bounds(&u.doc.bodies[0].shape.clone()).unwrap();
    assert!((b.min.x - 5.0).abs() < 1e-6, "{b:?}");
    // Turned: replaced by a Delete and an Import.
    t.execute("rotate", &json!({"items": [id.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 30})).unwrap();
    let changed = t.execute("export_shapr", &json!({"path": dir.join("c.shapr")})).unwrap().value;
    assert_eq!((changed["deleted"].as_u64(), changed["imported"].as_u64()), (Some(1), Some(1)));
    let file = shapecraft_shapr::ShaprFile::read(&dir.join("c.shapr")).unwrap();
    let project = shapecraft_shapr::Project::read(&file).unwrap();
    let ops: Vec<&str> = project.steps.iter().map(|s| s.op.as_str()).filter(|op| *op != "MaterializeSketchPlane").collect();
    assert_eq!(ops, ["MaterializeImportedBodies", "Delete", "MaterializeImportedBodies"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shapr_sketches_go_out_and_come_back() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-sketch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [3, 4], "radius": 5})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let out = s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap().value;
    assert_eq!(out["sketches_added"], 1);

    let mut t = session();
    let got = t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap().value;
    assert_eq!(got["sketches"].as_array().unwrap().len(), 1);
    let sk = t.doc.sketches.last().unwrap().clone();
    assert_eq!(sk.name, "Sketch 01");
    match sk.entities.as_slice() {
        [shapecraft_doc::SketchEntity::Circle { center, radius }] => {
            assert!((center.x - 3.0).abs() < 1e-9 && (center.y - 4.0).abs() < 1e-9 && (radius - 5.0).abs() < 1e-9)
        }
        e => panic!("{e:?}"),
    }
    // Linked: resizing the circle here resizes it in the file.
    let i = t.doc.sketches.len() - 1;
    t.doc.sketches[i].entities[0] = shapecraft_doc::SketchEntity::Circle { center: glam::DVec2::new(3.0, 4.0), radius: 7.0 };
    let back = t.execute("export_shapr", &json!({"path": dir.join("b.shapr")})).unwrap().value;
    assert_eq!((back["sketches_updated"].as_u64(), back["sketches_added"].as_u64()), (Some(1), Some(0)));
    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&dir.join("b.shapr")).unwrap()).unwrap();
    assert!(matches!(p.sketches[0].curves[0], shapecraft_shapr::SketchCurve::Circle { radius, .. } if (radius - 7.0).abs() < 1e-9));
    assert_eq!(p.steps.iter().filter(|s| s.op == "MaterializeSketchPlane").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_sketch_from_a_file_goes_out_but_one_open_for_drawing_does_not() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-empty-sketch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A file with a named plane nobody drew on yet, and a sketch with a circle.
    let plane = |name: &str, curves| shapecraft_shapr::Sketch {
        id: 0,
        key: String::new(),
        name: name.into(),
        hidden: false,
        origin: [0.0; 3],
        normal: [0.0, -1.0, 0.0],
        u: [1.0, 0.0, 0.0],
        curves,
        constraints: Vec::new(),
    };
    let mut w = shapecraft_shapr::Writer::fresh().unwrap();
    w.add_sketch(&plane("Center Sketch plane", vec![])).unwrap();
    let circle = shapecraft_shapr::SketchCurve::Circle { id: 0, center: [1.0, 2.0], radius: 3.0, construction: false };
    w.add_sketch(&plane("Profile", vec![circle])).unwrap();
    std::fs::write(dir.join("in.shapr"), w.finish().unwrap()).unwrap();

    let mut s = session();
    s.execute("import_file", &json!({"path": dir.join("in.shapr")})).unwrap();
    assert!(s.doc.sketches.iter().any(|k| k.name == "Center Sketch plane" && k.entities.is_empty()));
    // A sketch open for drawing with nothing in it yet stays out (leaving it would remove it).
    s.execute("sketch", &json!({"plane": "yz"})).unwrap();
    // Force a fresh export: the linked file would keep its own sketches anyway.
    s.doc.shapr = None;
    let out = s.execute("export_shapr", &json!({"path": dir.join("out.shapr")})).unwrap().value;
    assert_eq!(out["sketches_added"], 2);
    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&dir.join("out.shapr")).unwrap()).unwrap();
    let names: Vec<(&str, usize)> = p.sketches.iter().map(|k| (k.name.as_str(), k.curves.len())).collect();
    assert_eq!(names, [("Center Sketch plane", 0), ("Profile", 1)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shapr_sketch_lines_and_arcs_go_out_and_come_back() {
    use shapecraft_doc::SketchEntity as E;
    let path = std::env::temp_dir().join(format!("shapecraft-shapr-lines-{}.shapr", std::process::id()));
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xz"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 5]})).unwrap();
    s.execute("line", &json!({"a": [20, 0], "b": [30, 0]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let i = s.doc.sketches.len() - 1;
    // Clockwise through the top: written counter-clockwise from the other end.
    let v = glam::DVec2::new;
    s.doc.sketches[i].entities.push(E::Arc { a: v(-5.0, 0.0), mid: v(0.0, 5.0), b: v(5.0, 0.0) });
    s.execute("export_shapr", &json!({"path": path})).unwrap();

    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&path).unwrap()).unwrap();
    let lines = p.sketches[0].curves.iter().filter(|c| matches!(c, shapecraft_shapr::SketchCurve::Line { .. })).count();
    assert!(lines >= 5, "{:?}", p.sketches[0].curves);
    match p.sketches[0].curves.last().unwrap() {
        shapecraft_shapr::SketchCurve::Arc { center, start, end, .. } => {
            assert!(center[0].abs() < 1e-9 && center[1].abs() < 1e-9);
            assert!((start[0] - 5.0).abs() < 1e-9 && (end[0] + 5.0).abs() < 1e-9, "{start:?} {end:?}");
        }
        c => panic!("{c:?}"),
    }
    let mut t = session();
    t.execute("import_file", &json!({"path": path})).unwrap();
    let sk = t.doc.sketches.last().unwrap();
    assert!((sk.plane.y - glam::DVec3::Z).length() < 1e-9, "XZ plane comes back as XZ: {:?}", sk.plane);
    match sk.entities.last().unwrap() {
        E::Arc { a, mid, b } => {
            assert!((a.x - 5.0).abs() < 1e-9 && (b.x + 5.0).abs() < 1e-9 && (mid.y - 5.0).abs() < 1e-9, "{a} {mid} {b}")
        }
        e => panic!("{e:?}"),
    }
    assert!(sk.entities.iter().filter(|e| matches!(e, E::Line { .. })).count() >= 5);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn shapr_hidden_folders_go_out() {
    let path = std::env::temp_dir().join(format!("shapecraft-shapr-hidden-{}.shapr", std::process::id()));
    let mut s = session();
    for x in [0, 30] {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10, 10]})).unwrap();
        let sk = s.active_sketch.unwrap();
        s.execute("select", &json!({"picks": [{"kind": "region", "sketch": sk.0, "region": 0}]})).unwrap();
        s.execute("extrude", &json!({"distance": 5})).unwrap();
    }
    let spare = s.doc.bodies[1].id;
    s.execute("new_folder", &json!({"name": "Spare", "items": [spare.0]})).unwrap();
    s.execute("show_hide", &json!({"items": [spare.0], "visible": false})).unwrap();
    s.execute("export_shapr", &json!({"path": path})).unwrap();
    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&path).unwrap()).unwrap();
    let hidden: Vec<(&str, bool)> = p.items.iter().map(|i| (i.folder.first().map_or("", String::as_str), i.hidden)).collect();
    assert!(hidden.contains(&("Spare", true)) && hidden.contains(&("", false)), "{hidden:?}");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn shapr_colours_and_hidden_bodies_go_out_and_come_back() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-look-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    for x in [0, 30] {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10, 10]})).unwrap();
        let sk = s.active_sketch.unwrap();
        s.execute("select", &json!({"picks": [{"kind": "region", "sketch": sk.0, "region": 0}]})).unwrap();
        s.execute("extrude", &json!({"distance": 5})).unwrap();
    }
    let (a, b) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
    s.execute(
        "set_appearance",
        &json!({"items": [a.0], "appearance": {"name": "Red", "color": [0.8706, 0.2157, 0.2157], "metal": 0, "gloss": 0.5}}),
    )
    .unwrap();
    s.execute("show_hide", &json!({"items": [b.0], "visible": false})).unwrap();
    s.execute("export_shapr", &json!({"path": dir.join("first.shapr")})).unwrap();
    let looks = |name: &str| -> Vec<(Option<u32>, bool)> {
        let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&dir.join(name)).unwrap()).unwrap();
        p.items.iter().map(|i| (i.color.map(shapecraft_shapr::write::rgba), i.hidden)).collect()
    };
    assert_eq!(looks("first.shapr"), vec![(Some(0xDE37_37FF), false), (None, true)]);
    // Back in: the colour and the hidden body come over; recolour one, show the other, and only the looks change.
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("first.shapr")})).unwrap();
    assert_eq!(
        t.doc.bodies.iter().map(|b| (b.appearance.as_ref().map(|a| shapecraft_shapr::write::rgba(a.color)), b.visible)).collect::<Vec<_>>(),
        vec![(Some(0xDE37_37FF), true), (None, false)]
    );
    let (a, b) = (t.doc.bodies[0].id, t.doc.bodies[1].id);
    t.execute(
        "set_appearance",
        &json!({"items": [a.0], "appearance": {"name": "Blue", "color": [0.0, 0.0, 1.0], "metal": 0, "gloss": 0.5}}),
    )
    .unwrap();
    t.execute("show_hide", &json!({"items": [b.0], "visible": true})).unwrap();
    let got = t.execute("export_shapr", &json!({"path": dir.join("second.shapr")})).unwrap().value;
    assert_eq!((got["imported"].as_u64(), got["deleted"].as_u64(), got["restyled"].as_u64()), (Some(0), Some(0), Some(2)), "{got}");
    assert_eq!(looks("second.shapr"), vec![(Some(0x0000_FFFF), false), (None, false)]);
    // Opened again and left alone, nothing is restyled.
    let mut u = session();
    u.execute("import_file", &json!({"path": dir.join("second.shapr")})).unwrap();
    let got = u.execute("export_shapr", &json!({"path": dir.join("third.shapr")})).unwrap().value;
    assert_eq!(got["restyled"].as_u64(), Some(0), "{got}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shapr3d_extrudes_come_back_as_our_steps_and_edits_go_back_into_them() {
    // A project saved by Shapr3D (kept out of the repository; the check passes quietly without it).
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plan/shapr-files/n4-extrudes");
    if !sample.is_file() {
        return;
    }
    let out = std::env::temp_dir().join(format!("shapecraft-shapr-extrudes-{}.shapr", std::process::id()));
    let mut s = session();
    let got = s.execute("import_file", &json!({"path": sample})).unwrap().value;
    assert_eq!(got["extrudes"].as_u64(), Some(2), "{got}");
    let labels: Vec<&str> = s.doc.history.iter().filter(|h| !h.quiet).map(|h| h.label.as_str()).collect();
    assert_eq!(labels[1..], ["Extrude 01", "Extrude 02"]);
    assert_eq!(s.doc.bodies.len(), 4);
    // Editing a step rebuilds everything: no body twice, and the links to Shapr3D's extrudes stay.
    let at = s.doc.history.iter().position(|h| h.label == "Extrude 01").unwrap();
    s.execute("edit_step", &json!({"step": at, "params": {"distance": 12}})).unwrap();
    assert_eq!(s.doc.bodies.len(), 4);
    assert_eq!(s.doc.shapr.as_ref().unwrap().bodies.iter().filter(|b| b.extrude.is_some()).count(), 2);
    let got = s.execute("export_shapr", &json!({"path": out})).unwrap().value;
    assert_eq!((got["deleted"].as_u64(), got["imported"].as_u64()), (Some(0), Some(0)), "{got}");
    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&out).unwrap()).unwrap();
    assert!((p.extrudes[0].distance - 12.0).abs() < 1e-9 && (p.extrudes[1].distance - 6.0).abs() < 1e-9);
    assert!(!p.steps.iter().any(|st| st.op == "Delete"));
    // Opened here again before Shapr3D has rebuilt it, the extrudes are redone from their profiles.
    let mut u = session();
    let got = u.execute("import_file", &json!({"path": out})).unwrap().value;
    assert_eq!(got["extrudes"].as_u64(), Some(2), "{got}");
    let body = u.doc.bodies.iter().find(|b| b.name == "Body 03").unwrap().shape.clone();
    assert!((u.kernel.mass_props(&body).unwrap().volume - 20.0 * 10.0 * 12.0).abs() < 1e-6);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn a_shapr3d_fillet_on_an_extrude_comes_back_as_our_fillet_step_and_its_radius_goes_back() {
    // A project saved by Shapr3D (kept out of the repository): the drafted half-disc rounded 1 mm on every edge.
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plan/shapr-files/n6-curved-fillet");
    if !sample.is_file() {
        return;
    }
    let out = std::env::temp_dir().join(format!("shapecraft-shapr-fillet-{}.shapr", std::process::id()));
    let mut s = session();
    let got = s.execute("import_file", &json!({"path": sample})).unwrap().value;
    assert_eq!(got["extrudes"].as_u64(), Some(2), "{got}");
    let labels: Vec<&str> = s.doc.history.iter().filter(|h| !h.quiet).map(|h| h.label.as_str()).collect();
    assert_eq!(labels[1..], ["Extrude 01", "Extrude 02", "Fillet 01"]);
    let body = s.doc.bodies.iter().find(|b| b.name == "Body 04").unwrap().shape.clone();
    assert!((s.kernel.mass_props(&body).unwrap().volume - 378.82).abs() < 0.01);
    let at = s.doc.history.iter().position(|h| h.label == "Fillet 01").unwrap();
    s.execute("edit_step", &json!({"step": at, "params": {"radius": 0.5}})).unwrap();
    let got = s.execute("export_shapr", &json!({"path": out})).unwrap().value;
    assert_eq!((got["deleted"].as_u64(), got["imported"].as_u64()), (Some(0), Some(0)), "{got}");
    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&out).unwrap()).unwrap();
    let e = p.extrudes.iter().find(|e| e.symmetric).unwrap();
    assert!((e.fillet.as_ref().unwrap().radius - 0.5).abs() < 1e-9);
    assert!(!p.steps.iter().any(|st| st.op == "Delete"));
    let _ = std::fs::remove_file(&out);
}

#[test]
fn a_shapr3d_fillet_on_chosen_edges_of_an_extrude_comes_back_on_the_same_edges() {
    // Saved by Shapr3D (kept out of the repository): n6's file through our export, then Fillet 02 = one top edge of
    // the 20×10×8 box, 2 mm.
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plan/shapr-files/n11-edge-fillet");
    if !sample.is_file() {
        return;
    }
    let file = shapecraft_shapr::ShaprFile::read(&sample).unwrap();
    let theirs = shapecraft_shapr::Project::read(&file).unwrap();
    let mut s = session();
    let got = s.execute("import_file", &json!({"path": sample})).unwrap().value;
    assert_eq!(got["extrudes"].as_u64(), Some(2), "{got}");
    let steps: Vec<&shapecraft_doc::HistoryStep> = s.doc.history.iter().filter(|h| h.kind == "fillet").collect();
    assert_eq!(steps.len(), 2);
    let want = theirs
        .bodies
        .iter()
        .find(|b| b.name.as_deref() == Some("Body 03"))
        .map(|b| s.kernel.mass_props(&s.kernel.from_brep(&b.brep).unwrap()).unwrap().volume)
        .unwrap();
    let body = s.doc.bodies.iter().find(|b| b.name == "Body 03").unwrap().shape.clone();
    assert!((s.kernel.mass_props(&body).unwrap().volume - want).abs() < 1e-3 * want);
    assert!(want < 1600.0 - 1.0, "one edge rounded: {want}");
}

#[test]
fn a_shapr3d_chamfer_on_an_extrude_comes_back_as_our_chamfer_and_its_distance_goes_back() {
    // Saved by Shapr3D (kept out of the repository): n11 with Fillet 02 replaced by a 2 mm Chamfer on the same edge.
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plan/shapr-files/n12-edge-chamfer");
    if !sample.is_file() {
        return;
    }
    let out = std::env::temp_dir().join(format!("shapecraft-shapr-chamfer-{}.shapr", std::process::id()));
    let theirs = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&sample).unwrap()).unwrap();
    let mut s = session();
    let got = s.execute("import_file", &json!({"path": sample})).unwrap().value;
    assert_eq!(got["extrudes"].as_u64(), Some(2), "{got}");
    let at = s.doc.history.iter().position(|h| h.kind == "chamfer").expect("our chamfer step");
    let want = theirs
        .bodies
        .iter()
        .find(|b| b.name.as_deref() == Some("Body 03"))
        .map(|b| s.kernel.mass_props(&s.kernel.from_brep(&b.brep).unwrap()).unwrap().volume)
        .unwrap();
    let body = s.doc.bodies.iter().find(|b| b.name == "Body 03").unwrap().shape.clone();
    assert!((s.kernel.mass_props(&body).unwrap().volume - want).abs() < 1e-3 * want, "{want}");
    s.execute("edit_step", &json!({"step": at, "params": {"distance": 1}})).unwrap();
    let got = s.execute("export_shapr", &json!({"path": out})).unwrap().value;
    assert_eq!((got["deleted"].as_u64(), got["imported"].as_u64()), (Some(0), Some(0)), "{got}");
    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&out).unwrap()).unwrap();
    let c = p.extrudes.iter().find_map(|e| e.fillet.clone().filter(|f| f.kind == shapecraft_shapr::Finish::Chamfer)).unwrap();
    assert!((c.radius - 1.0).abs() < 1e-9);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn shapr3d_offset_faces_on_extrudes_come_back_as_our_offsets_and_go_back() {
    // Saved by Shapr3D (kept out of the repository), from n9: Body 03's top offset by 2 mm (n15) or to a 3 mm total
    // (n13).
    use shapecraft_shapr::Finish;
    for (file, kind, size) in [("n15-offset-box", Finish::Offset, 3.0), ("n13-offset-total", Finish::OffsetTotal, 4.0)] {
        let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plan/shapr-files").join(file);
        if !sample.is_file() {
            return;
        }
        let out = std::env::temp_dir().join(format!("shapecraft-shapr-offset-{}-{file}.shapr", std::process::id()));
        let theirs = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&sample).unwrap()).unwrap();
        let mut s = session();
        let got = s.execute("import_file", &json!({"path": sample})).unwrap().value;
        assert_eq!(got["extrudes"].as_u64(), Some(2), "{file}: {got}");
        let at = s.doc.history.iter().position(|h| h.kind == "offset_face").expect("our offset step");
        let want = theirs
            .bodies
            .iter()
            .find(|b| b.name.as_deref() == Some("Body 03"))
            .map(|b| s.kernel.mass_props(&s.kernel.from_brep(&b.brep).unwrap()).unwrap().volume)
            .unwrap();
        let body = s.doc.bodies.iter().find(|b| b.name == "Body 03").unwrap().shape.clone();
        assert!((s.kernel.mass_props(&body).unwrap().volume - want).abs() < 1e-3 * want, "{file}: {want}");
        // One mm more: an offset of 3, or a total of 4.
        let d = s.doc.history[at].entries[0].params["distance"].as_f64().unwrap();
        s.execute("edit_step", &json!({"step": at, "params": {"distance": d + 1.0}})).unwrap();
        let got = s.execute("export_shapr", &json!({"path": out})).unwrap().value;
        assert_eq!((got["deleted"].as_u64(), got["imported"].as_u64()), (Some(0), Some(0)), "{file}: {got}");
        let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&out).unwrap()).unwrap();
        let f = p.extrudes.iter().find_map(|e| e.fillet.clone()).unwrap();
        assert_eq!((f.kind, (f.radius * 1e6).round() / 1e6), (kind, size), "{file}");
        let _ = std::fs::remove_file(&out);
    }
}

#[test]
fn fit_splines_go_to_shapr3d_as_shapr3d_fits_them() {
    // Shapr3D's own spline through these six points (n10, meters): poles 1 and 4.
    let pts = [
        [2.5, 3.0],
        [4.8706503584980968, 6.6141304560005669],
        [7.345651276409626, 1.664130948483944],
        [9.820651262998581, 7.439130451530218],
        [12.295651249587536, 2.4891304783523084],
        [14.77065123617649, 6.201631389558315],
    ];
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("spline", &json!({"points": pts})).unwrap();
    let out = std::env::temp_dir().join(format!("shapecraft-spline-{}.shapr", std::process::id()));
    s.execute("export_shapr", &json!({"path": out})).unwrap();
    let p = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&out).unwrap()).unwrap();
    let _ = std::fs::remove_file(&out);
    let poles = p.sketches.iter().flat_map(|k| &k.curves).find_map(|c| match c {
        shapecraft_shapr::SketchCurve::Spline { poles, .. } => Some(poles.clone()),
        _ => None,
    });
    let poles = poles.expect("the spline went out");
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
    assert!(near(poles[1], [5.891249220690948, 11.952877437305934]), "{poles:?}");
    assert!(near(poles[4], [11.242576621613703, -2.929485200868861]), "{poles:?}");
}

#[test]
fn shapr3d_bodies_survive_our_export_until_shapr3d_rebuilds_them() {
    // A project saved by Shapr3D (kept out of the repository): Body 01 extruded, moved and filleted there.
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plan/shapr-files/n8-move-then-fillet");
    if !sample.is_file() {
        return;
    }
    let out = std::env::temp_dir().join(format!("shapecraft-shapr-stash-{}.shapr", std::process::id()));
    let mut s = session();
    s.execute("import_file", &json!({"path": sample})).unwrap();
    s.execute("export_shapr", &json!({"path": out})).unwrap();
    // Our file keeps no Shapr3D solids (so Shapr3D replays it); opened here, its bodies still come back.
    let mut t = session();
    t.execute("import_file", &json!({"path": out})).unwrap();
    let names: Vec<&str> = t.doc.bodies.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["Body 01", "Body 02"]);
    let filleted = t.kernel.mass_props(&t.doc.bodies[0].shape).unwrap().volume;
    assert!((filleted - 284.306).abs() < 0.01, "{filleted}");
    let _ = std::fs::remove_file(&out);
}

/// A `.shapr` file we wrote opens into an empty project with its own steps (editable), as Shapr3D shows a project's
/// whole history; into a project with something in it, or when the steps don't make the file's bodies, it is a
/// plain import.
#[test]
fn our_shapr_files_bring_their_history_back() {
    let dir = std::env::temp_dir().join(format!("shapecraft-own-history-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("b.shapr");
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 10})).unwrap();
    s.execute("set_variable", &json!({"name": "r", "value": "2"})).unwrap();
    s.execute("fillet", &json!({"body": 2, "edges": [11], "radius": "r"})).unwrap();
    s.execute("rename", &json!({"item": 2, "name": "Block"})).unwrap();
    let v0 = volume(&mut s);
    let labels: Vec<String> = s.doc.history.iter().filter(|h| !h.quiet).map(|h| h.label.clone()).collect();
    let out = s.execute("export_shapr", &json!({"path": file})).unwrap().value;
    assert_eq!(out["history"], true);

    let mut t = session();
    t.execute("import_file", &json!({"path": file})).unwrap();
    let got: Vec<String> = t.doc.history.iter().filter(|h| !h.quiet).map(|h| h.label.clone()).collect();
    assert_eq!(got, labels);
    assert!((volume(&mut t) - v0).abs() < 1e-6);
    assert_eq!(t.doc.bodies[0].name, "Block");
    // Editable: the variable and the fillet's step drive the model.
    t.execute("set_variable", &json!({"name": "r", "value": "3"})).unwrap();
    let fillet = t.doc.history.iter().position(|h| h.kind == "fillet").unwrap();
    t.execute("edit_step", &json!({"step": fillet, "params": {"radius": 1}})).unwrap();
    assert!(volume(&mut t) > v0, "a smaller round leaves more");
    // Undoing the two edits and then the import leaves the project empty again.
    t.execute("undo", &json!({})).unwrap();
    t.execute("undo", &json!({})).unwrap();
    t.execute("undo", &json!({})).unwrap();
    assert!(t.doc.bodies.is_empty() && t.doc.history.is_empty());

    // Into a project that has something: a plain import (one Import step).
    let mut u = session();
    u.execute("sketch", &json!({"plane": "xy"})).unwrap();
    u.execute("circle", &json!({"center": [50, 0], "radius": 2})).unwrap();
    u.execute("exit_sketching", &json!({})).unwrap();
    u.execute("import_file", &json!({"path": file})).unwrap();
    assert!(u.doc.history.iter().any(|h| h.kind == "import_file") && !u.doc.history.iter().any(|h| h.kind == "fillet"));
    assert_eq!(u.doc.bodies.len(), 1);
    // The file's own Shapr3D steps are listed under that Import step.
    let import = u.doc.history.iter().find(|h| h.kind == "import_file").unwrap();
    // (The block went as the format's own Extrude and Fillet.)
    let ops: Vec<&str> = import.shapr_steps.iter().map(|[_, op]| op.as_str()).collect();
    assert_eq!(ops, ["MaterializeSketchPlane", "Extrude", "Fillet"], "{:?}", import.shapr_steps);
    assert_eq!(u.doc.bodies[0].name, "Block");

    // Steps that don't make the file's bodies (tampered with) are left out.
    let bytes = std::fs::read(&file).unwrap();
    let shapr = shapecraft_shapr::ShaprFile::parse(&bytes).unwrap();
    let db = shapr.db().unwrap();
    let json: Vec<u8> = db.conn.query_row("SELECT Data FROM ShapeCraftHistory", [], |r| r.get(0)).unwrap();
    let tampered = String::from_utf8(json).unwrap().replace("\"distance\":10", "\"distance\":12");
    db.conn.execute("UPDATE ShapeCraftHistory SET Data = ?1", [tampered.as_bytes()]).unwrap();
    let bad = shapecraft_shapr::ShaprFile { metadata: shapr.metadata.clone(), workspace: db.bytes().unwrap() };
    let file2 = dir.join("c.shapr");
    std::fs::write(&file2, bad.to_bytes()).unwrap();
    let mut w = session();
    w.execute("import_file", &json!({"path": file2})).unwrap();
    assert!((volume(&mut w) - v0).abs() < 1e-6);
    assert!(!w.doc.history.iter().any(|h| h.kind == "fillet"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ellipses, control-point splines and letters go into a .shapr file too, as curves it has rows for.
#[test]
fn shapr_export_keeps_every_sketch_curve() {
    let mut s = super::session();
    s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
    s.execute("ellipse", &serde_json::json!({"center": [0, 0], "rx": 10, "ry": 4})).unwrap();
    s.execute("text", &serde_json::json!({"at": [30, 0], "text": "L", "size": 10})).unwrap();
    s.execute("exit_sketching", &serde_json::json!({})).unwrap();
    let dir = std::env::temp_dir().join(format!("sc-shapr-curves-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.shapr");
    s.execute("export_shapr", &serde_json::json!({"path": path})).unwrap();
    // What the file itself holds (opened here again, our own copy of the sketch comes back instead).
    let read = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&path).unwrap()).unwrap();
    use shapecraft_shapr::SketchCurve as C;
    let curves = &read.sketches[0].curves;
    // The ellipse as two rational halves end to end, the letter as one control-point curve per contour.
    let halves: Vec<&Vec<[f64; 2]>> = curves
        .iter()
        .filter_map(|c| if let C::Nurbs { poles, weights, .. } = c { weights.iter().any(|w| *w != 1.0).then_some(poles) } else { None })
        .collect();
    assert_eq!(halves.len(), 2, "the ellipse in two halves");
    let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    assert!(d(halves[0][3], halves[1][0]) < 1e-9 && d(halves[1][3], halves[0][0]) < 1e-9);
    assert!(
        curves.iter().filter(|c| matches!(c, C::Nurbs { weights, .. } if weights.iter().all(|w| *w == 1.0))).count() >= 1,
        "the letter's outline"
    );
    let mut t = super::session();
    t.execute("import_file", &serde_json::json!({"path": path})).unwrap();
    assert_eq!(t.doc.sketches[0].entities.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// .shapr files keep ellipses, letters and control-point splines as control-point (type 3) curves: an ellipse in two
/// rational halves comes in as one ellipse; a quadratic curve with a corner comes in as two pieces that follow it.
#[test]
fn shapr_control_point_curves_come_in() {
    use shapecraft_doc::SketchEntity as E;
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-nurbs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let third = 1.0 / 3.0;
    let half = |p: [[f64; 2]; 4]| shapecraft_shapr::SketchCurve::Nurbs {
        id: 0,
        degree: 3,
        poles: p.to_vec(),
        weights: vec![1.0, third, third, 1.0],
        knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        construction: false,
    };
    // Ellipse at (5, 2): half axes 4 along x and 3 along y.
    let top = half([[1.0, 2.0], [1.0, 8.0], [9.0, 8.0], [9.0, 2.0]]);
    let bottom = half([[9.0, 2.0], [9.0, -4.0], [1.0, -4.0], [1.0, 2.0]]);
    // A quadratic "V" bent at its middle knot (repeated twice), then rounded on the second leg.
    let vee = shapecraft_shapr::SketchCurve::Nurbs {
        id: 0,
        degree: 2,
        poles: vec![[20.0, 0.0], [22.0, 5.0], [24.0, 10.0], [27.0, 4.0], [30.0, 10.0]],
        weights: vec![1.0; 5],
        knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 2.0, 2.0],
        construction: true,
    };
    let sk = shapecraft_shapr::Sketch {
        id: 0,
        key: String::new(),
        name: "Curves".into(),
        hidden: false,
        origin: [0.0; 3],
        normal: [0.0, 0.0, 1.0],
        u: [1.0, 0.0, 0.0],
        curves: vec![top, vee, bottom],
        constraints: Vec::new(),
    };
    let mut w = shapecraft_shapr::Writer::fresh().unwrap();
    w.add_sketch(&sk).unwrap();
    std::fs::write(dir.join("in.shapr"), w.finish().unwrap()).unwrap();
    let mut s = session();
    s.execute("import_file", &json!({"path": dir.join("in.shapr")})).unwrap();
    let k = s.doc.sketches.iter().find(|k| k.name == "Curves").unwrap();
    let ellipses: Vec<&E> = k.entities.iter().filter(|e| matches!(e, E::Ellipse { .. })).collect();
    assert_eq!(ellipses.len(), 1, "{:?}", k.entities);
    let E::Ellipse { center, rx, ry, .. } = ellipses[0] else { unreachable!() };
    assert!(center.distance(glam::DVec2::new(5.0, 2.0)) < 1e-9 && (rx - 4.0).abs() < 1e-9 && (ry - 3.0).abs() < 1e-9);
    // The straight first leg is a line, the bent second leg a spline; both construction.
    let rest: Vec<(usize, &E)> = k.entities.iter().enumerate().filter(|(_, e)| !matches!(e, E::Ellipse { .. })).collect();
    assert_eq!(rest.len(), 2, "{:?}", k.entities);
    assert!(
        matches!(rest[0].1, E::Line { a, b } if a.distance(glam::DVec2::new(20.0, 0.0)) < 1e-9 && b.distance(glam::DVec2::new(24.0, 10.0)) < 1e-9)
    );
    assert!(matches!(rest[1].1, E::ControlSpline { .. }));
    assert!(rest.iter().all(|(i, _)| k.construction.contains(&(*i as u32))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Construction planes and axes go out as fixed plane and two-point axis steps and come back from them
/// (before another app has saved the file, which then has no solid for them).
#[test]
fn shapr_planes_and_axes_go_out_and_come_back() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-planes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 30]})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"distance": 10, "sketch": sk.0, "region": 0})).unwrap();
    s.execute("offset_plane", &json!({"from": "xy", "distance": 25})).unwrap();
    s.execute("axis_along_edge", &json!({"body": s.doc.bodies[0].id.0, "edge": 0})).unwrap();
    let (plane, axis) = (s.doc.planes[0].clone(), s.doc.axes[0].clone());
    let out = s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap().value;
    assert_eq!(out["construction"], 2);
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap();
    assert_eq!((t.doc.planes.len(), t.doc.axes.len()), (1, 1));
    let (p, a) = (&t.doc.planes[0], &t.doc.axes[0]);
    assert_eq!(p.name, plane.name);
    assert!(p.plane.origin.distance(plane.plane.origin) < 1e-9 && (p.size - plane.size).abs() < 1e-9);
    assert!(p.plane.x.cross(p.plane.y).distance(plane.plane.x.cross(plane.plane.y)) < 1e-9);
    assert!(a.origin.distance(axis.origin) < 1e-9 && a.dir.distance(axis.dir) < 1e-9 && (a.length - axis.length).abs() < 1e-9);
    // Linked now: exporting again keeps the file's own plane and axis instead of adding them twice.
    let again = t.execute("export_shapr", &json!({"path": dir.join("b.shapr")})).unwrap().value;
    assert_eq!(again["construction"], 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A picture goes out as .shapr files keep one (an image and its rectangle) and comes back the same size, in the same
/// place, as see-through and as hidden as it was.
#[test]
fn shapr_pictures_go_out_and_come_back() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let img = image::RgbaImage::from_fn(20, 10, |x, y| {
        if y < 2 {
            image::Rgba([0, 0, 255, 255])
        } else if x < 10 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([255; 4])
        }
    });
    img.save(dir.join("flag.png")).unwrap();
    let mut s = session();
    s.execute("insert_image", &json!({"path": dir.join("flag.png"), "plane": "xz", "width": 80})).unwrap();
    s.execute("insert_image", &json!({"path": dir.join("flag.png"), "plane": "yz", "width": 30})).unwrap();
    let second = s.doc.images[1].id;
    s.execute("image_settings", &json!({"image": s.doc.images[0].id.0, "opacity": 0.5})).unwrap();
    s.execute("show_hide", &json!({"items": [second.0], "visible": false})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let out = s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap().value;
    assert_eq!(out["pictures"], 2);
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap();
    assert_eq!(t.doc.images.len(), 2);
    for (a, b) in s.doc.images.iter().zip(&t.doc.images) {
        assert!(
            a.plane.origin.distance(b.plane.origin) < 1e-6 && a.plane.x.distance(b.plane.x) < 1e-9 && a.plane.y.distance(b.plane.y) < 1e-9
        );
        assert!((a.size - b.size).length() < 1e-6);
        assert_eq!(b.pixels.0, 20);
    }
    assert!((t.doc.images[0].opacity - 0.5).abs() < 1e-6 && t.doc.images[0].visible);
    assert!(!t.doc.images[1].visible);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder with nothing in it goes out and comes back (it was left out of the file).
#[test]
fn shapr_empty_folders_go_out_and_come_back() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-folders-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("new_folder", &json!({"name": "Later"})).unwrap();
    s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap();
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap();
    assert!(t.doc.folders.iter().any(|f| f.name == "Later" && f.items.is_empty()), "{:?}", t.doc.folders);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sketch constraints and dimensions go out as .shapr constraint rows and come back as ours; ones that don't hold
/// on the curves as they are, or name curves that came in as something else, are left out.
#[test]
fn shapr_sketch_constraints_go_out_and_come_back() {
    use shapecraft_doc::{Constraint as C, Element as E};
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-constraints-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [30, 0]})).unwrap();
    s.execute("line", &json!({"a": [30, 0], "b": [30, 20]})).unwrap();
    s.execute("circle", &json!({"center": [60, 10], "radius": 6})).unwrap();
    // Two lines that don't touch: 30° where they would cross, kept as the other angle they make there.
    s.execute("line", &json!({"a": [100, 0], "b": [120, 0]})).unwrap();
    let (sin, cos) = 30f64.to_radians().sin_cos();
    s.execute("line", &json!({"a": [130.0, 10.0 * sin / cos], "b": [130.0 + 20.0 * cos, 10.0 * sin / cos + 20.0 * sin]})).unwrap();
    let sk = s.active_sketch.unwrap();
    let k = s.doc.sketch(sk).unwrap();
    let want = vec![
        C::Horizontal { a: E::Segment { entity: 0, index: 0 } },
        C::Vertical { a: E::Segment { entity: 1, index: 0 } },
        C::Perpendicular { a: E::Segment { entity: 0, index: 0 }, b: E::Segment { entity: 1, index: 0 } },
        C::Coincident { a: E::Point { entity: 0, index: 1 }, b: E::Point { entity: 1, index: 0 } },
        C::Coincident { a: E::Point { entity: 0, index: 0 }, b: E::origin_at(glam::DVec2::ZERO).unwrap() },
        C::Distance { a: E::Segment { entity: 0, index: 0 }, value: 30.0, along: shapecraft_doc::Along::Absolute, spot: None },
        C::Radius { a: E::Curve { entity: 2 }, value: 6.0, spot: None },
        C::Angle { a: E::Segment { entity: 0, index: 0 }, b: E::Segment { entity: 1, index: 0 }, value: 90.0, spot: None },
        C::Angle { a: E::Segment { entity: 3, index: 0 }, b: E::Segment { entity: 4, index: 0 }, value: 150.0, spot: None },
    ];
    let mut k = k.clone();
    k.constraints = want.clone();
    *s.doc.sketch_mut(sk).unwrap() = k;
    s.execute("exit_sketching", &json!({})).unwrap();
    // A fresh file without our own history, so the constraint rows are what comes back.
    s.doc.history.clear();
    s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap();
    let read = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&dir.join("a.shapr")).unwrap()).unwrap();
    let kinds: Vec<String> =
        read.sketches[0].constraints.iter().map(|c| format!("{c:?}").split(['(', ' ']).next().unwrap().to_string()).collect();
    for kind in ["Horizontal", "Vertical", "Perpendicular", "Coincident", "Distance", "Radius", "Angle"] {
        assert!(kinds.iter().any(|k| k == kind), "{kind} missing from {kinds:?}");
    }
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap();
    let got = &t.doc.sketches[0].constraints;
    for c in &want {
        assert!(got.contains(c), "{c:?} missing from {got:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An offset's one dimension goes out as each side's own distance, and a circle's copy keeps its center.
#[test]
fn shapr_offset_dimensions_go_out_side_by_side() {
    use shapecraft_doc::{Constraint as C, Element as E};
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-offsets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    for (a, b) in [([0, 0], [40, 0]), ([40, 0], [40, 20]), ([40, 20], [0, 20]), ([0, 20], [0, 0])] {
        s.execute("line", &json!({"a": a, "b": b})).unwrap();
    }
    s.execute("offset_edge", &json!({"entities": [0, 1, 2, 3], "distance": 3.5, "dimension": true})).unwrap();
    s.execute("circle", &json!({"center": [100, 10], "radius": 15})).unwrap();
    s.execute("offset_edge", &json!({"entities": [8], "distance": 5, "dimension": true})).unwrap();
    let was = s.active_sketch().unwrap().entities.clone();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.doc.history.clear();
    s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap();
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap();
    let got = &t.doc.sketches[0];
    assert_eq!(got.entities.len(), was.len());
    for (a, b) in was.iter().zip(&got.entities) {
        let (a, b) = (a.outline(), b.outline());
        assert!(a.iter().zip(&b).all(|(p, q)| p.distance(*q) < 1e-6), "{a:?} {b:?}");
    }
    let distances = got.constraints.iter().filter(|c| matches!(c, C::PointDistance { value, .. } if (value - 3.5).abs() < 1e-9)).count();
    assert_eq!(distances, 4, "{:?}", got.constraints);
    let center = |entity| E::Point { entity, index: 0 };
    let shared = |c: &C| match *c {
        C::Concentric { a, b } => [a.entity(), b.entity()] == [8, 9],
        C::Coincident { a, b } => [a, b] == [center(8), center(9)],
        _ => false,
    };
    assert!(got.constraints.iter().any(shared), "{:?}", got.constraints);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A distance between two parallel edges goes out as one between the two edges, and comes back so.
#[test]
fn shapr_edge_distances_go_out_and_come_back() {
    use shapecraft_doc::{Constraint as C, Element as E};
    use shapecraft_shapr::SketchConstraint as K;
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-edge-distances-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [0, 20]})).unwrap();
    s.execute("line", &json!({"a": [15, 0], "b": [15, 30]})).unwrap();
    let want = vec![
        C::Parallel { a: E::Segment { entity: 0, index: 0 }, b: E::Segment { entity: 1, index: 0 } },
        C::PointDistance { a: E::Segment { entity: 0, index: 0 }, b: E::Segment { entity: 1, index: 0 }, value: 15.0, spot: None },
    ];
    let sk = s.active_sketch.unwrap();
    s.doc.sketch_mut(sk).unwrap().constraints = want.clone();
    s.execute("exit_sketching", &json!({})).unwrap();
    // A fresh file without our own history, so the constraint rows are what comes back.
    s.doc.history.clear();
    s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap();
    let read = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&dir.join("a.shapr")).unwrap()).unwrap();
    let rows = &read.sketches[0].constraints;
    assert!(rows.iter().any(|c| matches!(c, K::LineLine { .. })), "{rows:?}");
    assert!(!rows.iter().any(|c| matches!(c, K::PointLine { .. })), "{rows:?}");
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap();
    let got = &t.doc.sketches[0].constraints;
    for c in &want {
        assert!(got.contains(c), "{c:?} missing from {got:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A body made by one Extrude of a plain profile goes out as the format's own Extrude (its loop of whole curves,
/// counter-clockwise), so it stays editable there; the file alone (without our own history) rebuilds it here too.
/// A body changed after its extrude goes as the body itself.
#[test]
fn shapr_plain_extrudes_go_out_as_extrudes() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-extrudes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    let r = s.execute("sketch", &json!({"plane": "xy"})).unwrap().value;
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 25]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"distance": 10, "sketch": r["sketch"], "region": 0})).unwrap();
    let r = s.execute("sketch", &json!({"plane": "xy"})).unwrap().value;
    s.execute("slot", &json!({"a": [60, 10], "b": [90, 10], "radius": 6})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"distance": 5, "sketch": r["sketch"], "region": 0, "sides": "symmetric", "draft": 3})).unwrap();
    // A plate with two round holes.
    let r = s.execute("sketch", &json!({"plane": "xy"})).unwrap().value;
    s.execute("rectangle", &json!({"corner": [0, -60], "opposite": [60, -20]})).unwrap();
    s.execute("circle", &json!({"center": [12, -48], "radius": 4})).unwrap();
    s.execute("circle", &json!({"center": [48, -48], "radius": 4})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let plate = s.doc.sketch(shapecraft_doc::ItemId(r["sketch"].as_u64().unwrap())).unwrap();
    let ring = plate.regions().iter().max_by(|a, b| a.area.total_cmp(&b.area)).unwrap().index;
    s.execute("extrude", &json!({"distance": 8, "sketch": r["sketch"], "region": ring})).unwrap();
    let r = s.execute("sketch", &json!({"plane": "xy"})).unwrap().value;
    s.execute("rectangle", &json!({"corner": [0, 60], "opposite": [20, 80]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let block = s.execute("extrude", &json!({"distance": 12, "sketch": r["sketch"], "region": 0})).unwrap().value["body"].as_u64().unwrap();
    s.execute("fillet", &json!({"radius": 1, "body": block, "edges": [0]})).unwrap();
    let out = s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap().value;
    // The rounded block goes as its Extrude and a Fillet of that one edge.
    assert_eq!((out["extrudes"].as_u64(), out["fillets"].as_u64(), out["imported"].as_u64()), (Some(4), Some(1), Some(0)), "{out}");
    let read = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&dir.join("a.shapr")).unwrap()).unwrap();
    assert_eq!(read.steps.iter().filter(|st| st.op == "Extrude").count(), 4);
    assert_eq!(read.steps.iter().filter(|st| st.op == "Fillet").count(), 1);
    // The file alone, as another app would read it.
    let mut file = shapecraft_shapr::ShaprFile::read(&dir.join("a.shapr")).unwrap();
    let db = file.db().unwrap();
    db.conn.execute_batch("DELETE FROM ShapeCraftHistory;").unwrap();
    file.workspace = db.bytes().unwrap();
    std::fs::write(dir.join("b.shapr"), file.to_bytes()).unwrap();
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("b.shapr")})).unwrap();
    // (Its fillet isn't redone from the file alone: the plain extrudes are compared.)
    let mut volumes: Vec<f64> = t.doc.bodies.iter().map(|b| t.kernel.mass_props(&b.shape).unwrap().volume).collect();
    volumes.sort_by(f64::total_cmp);
    let rounded = shapecraft_doc::ItemId(block);
    let mut want: Vec<f64> =
        s.doc.bodies.iter().filter(|b| b.id != rounded).map(|b| s.kernel.mass_props(&b.shape).unwrap().volume).collect();
    want.sort_by(f64::total_cmp);
    volumes.retain(|v| want.iter().any(|w| (v - w).abs() < 1e-6 * w));
    assert_eq!(volumes.len(), 3, "{volumes:?} vs {want:?}");
    for (a, b) in volumes.iter().zip(&want) {
        assert!((a - b).abs() < 1e-6 * b, "{volumes:?} vs {want:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sketches and pictures come back inside the folders they were in, and a hidden folder comes back as one: its own eye
/// closed, what's in it keeping its own.
#[test]
fn shapr_folders_keep_their_sketches_pictures_and_eyes() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-folder-eyes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pic = dir.join("pic.png");
    std::fs::write(&pic, shapecraft_doc::RefImage::one_pixel([0.2, 0.4, 0.6]).unwrap()).unwrap();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let sketch = s.active_sketch.unwrap();
    s.execute("select", &json!({"picks": [{"kind": "region", "sketch": sketch.0, "region": 0}]})).unwrap();
    s.execute("extrude", &json!({"distance": 5})).unwrap();
    let body = s.doc.bodies[0].id;
    // Extrude put its sketch away.
    s.execute("show_hide", &json!({"items": [sketch.0], "visible": true})).unwrap();
    let image = s.execute("insert_image", &json!({"path": pic, "plane": "xy", "width": 40})).unwrap().value["image"].as_u64().unwrap();
    s.execute("new_folder", &json!({"name": "Papers", "items": [sketch.0, image, body.0]})).unwrap();
    let folder = s.doc.folders[0].id;
    s.execute("show_hide", &json!({"items": [folder.0], "visible": false})).unwrap();
    let inside = |s: &crate::Session| {
        let f = s.doc.folders.iter().find(|f| f.name == "Papers").unwrap();
        let mut kinds: Vec<&str> = (f.items.iter())
            .map(|&i| {
                assert!(!s.doc.item_shown(i), "nothing of a hidden folder shows");
                match (s.doc.body(i), s.doc.sketch(i), s.doc.image(i)) {
                    (Some(b), ..) if b.visible => "body",
                    (_, Some(k), _) if k.visible => "sketch",
                    (.., Some(p)) if p.visible => "picture",
                    _ => "an item with its own eye closed",
                }
            })
            .collect();
        kinds.sort_unstable();
        (f.visible, kinds)
    };
    assert_eq!(inside(&s), (false, vec!["body", "picture", "sketch"]));
    s.execute("place_item", &json!({"item": sketch.0, "folder": folder.0, "before": image})).unwrap();
    s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap();
    let mut t = session();
    t.execute("import_file", &json!({"path": dir.join("a.shapr")})).unwrap();
    assert_eq!(inside(&t), (false, vec!["body", "picture", "sketch"]));
    let order = |s: &crate::Session| {
        let key = s.doc.item_keys();
        let mut all: Vec<(f64, &str)> = (s.doc.bodies.iter().map(|b| (key(b.id), "body")))
            .chain(s.doc.sketches.iter().map(|k| (key(k.id), "sketch")))
            .chain(s.doc.images.iter().map(|i| (key(i.id), "picture")))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|a| a.1).collect::<Vec<_>>()
    };
    assert_eq!(order(&t), ["sketch", "picture", "body"], "as dragged into place before the export");
    // Shown here, it goes back into the same file shown.
    let folder = t.doc.folders[0].id;
    t.execute("show_hide", &json!({"items": [folder.0], "visible": true})).unwrap();
    t.execute("export_shapr", &json!({"path": dir.join("b.shapr")})).unwrap();
    let mut u = session();
    u.execute("import_file", &json!({"path": dir.join("b.shapr")})).unwrap();
    assert!(u.doc.folders[0].visible && u.doc.folders[0].items.iter().all(|&i| u.doc.item_shown(i)));
    let _ = std::fs::remove_dir_all(dir);
}

/// Two equal circles extruded at once are two bodies, and each comes back from a .shapr where it was.
#[test]
fn profiles_extruded_together_come_back_apart() {
    let dir = std::env::temp_dir().join(format!("shapecraft-shapr-apart-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.shapr");
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    s.execute("circle", &json!({"center": [30, 0], "radius": 5})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sk.0, "region": 0, "regions": [0, 1], "distance": 10})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    let out = s.execute("export_shapr", &json!({"path": path})).unwrap().value;
    // As they are: an Extrude step in the file would say both came from the first profile.
    assert_eq!((&out["extrudes"], &out["imported"]), (&json!(0), &json!(2)), "{out}");
    let mut t = session();
    t.execute("import_file", &json!({"path": path})).unwrap();
    let middle = |b| (crate::cmd::body_box(&t, b).unwrap().min.x + crate::cmd::body_box(&t, b).unwrap().max.x) / 2.0;
    let mut at: Vec<i64> = t.doc.bodies.iter().map(|b| middle(b).round() as i64).collect();
    at.sort_unstable();
    assert_eq!(at, [0, 30]);
    let _ = std::fs::remove_dir_all(dir);
}
