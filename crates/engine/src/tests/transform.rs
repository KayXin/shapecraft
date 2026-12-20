//! Booleans, split body, and moving, rotating, scaling, aligning and patterning bodies.

use serde_json::json;
use shapecraft_doc::Pick;

use super::{holed_block, session, volume};
use crate::Session;

#[test]
fn booleans_and_fillet() {
    let mut s = session();
    for x in [0.0, 5.0] {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10.0, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    }
    let (a, b) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
    s.execute("union", &json!({"target": a.0, "tools": [b.0]})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!((volume(&mut s) - 1500.0).abs() < 1e-6);
    s.execute("fillet", &json!({"body": a.0, "radius": 1})).unwrap();
    assert!(volume(&mut s) < 1500.0);
}

/// #92: a Union of bodies that don't meet is a step that joins nothing. Each stays itself, and it says so.
#[test]
fn union_leaves_bodies_that_dont_touch_as_they_are() {
    let mut s = session();
    let mut block = |x: f64| {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10.0, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
        s.doc.bodies.last().unwrap().id.0
    };
    let (a, b, touching, apart) = (block(0.0), block(30.0), block(10.0), block(60.0));
    let names = |s: &Session| {
        let mut n: Vec<String> = s.doc.bodies.iter().map(|b| b.name.clone()).collect();
        n.sort();
        n
    };
    let before = names(&s);
    let steps = s.doc.history.len();
    let out = s.execute("union", &json!({"target": a, "tools": [b]})).unwrap().value;
    assert!(out["note"].as_str().unwrap().contains("nothing was joined"), "{out}");
    assert_eq!(names(&s), before, "every body keeps its own name");
    assert_eq!(s.doc.history.len(), steps + 1, "the step counts");
    assert!((volume(&mut s) - 4000.0).abs() < 1e-6);
    s.execute("undo", &json!({})).unwrap();
    // One that joins and one that doesn't.
    let alone = s.doc.body(shapecraft_doc::ItemId(apart)).unwrap().name.clone();
    // In a folder, the one that met nothing stays in it (it came out at the top of Items, jgjd691995's video).
    s.execute("new_folder", &json!({"items": [a, touching, apart]})).unwrap();
    let out = s.execute("union", &json!({"target": a, "tools": [touching, apart]})).unwrap().value;
    assert!(out["note"].as_str().unwrap().starts_with(&alone), "{out}");
    assert_eq!(s.doc.bodies.len(), 3);
    assert!(names(&s).contains(&alone));
    let folder = s.doc.folders.last().unwrap();
    assert_eq!(folder.items.len(), 2, "{:?}", folder.items);
    let kept = s.doc.bodies.iter().find(|b| b.name == alone).unwrap().id;
    assert!(folder.items.contains(&kept) && folder.items.contains(&shapecraft_doc::ItemId(a)), "{:?}", folder.items);
    s.execute("undo", &json!({})).unwrap();
    s.execute("undo", &json!({})).unwrap();
    // The target apart from two that join: they take a name of their own, not the target's.
    let out = s.execute("union", &json!({"target": apart, "tools": [a, touching]})).unwrap().value;
    assert!(out["note"].as_str().unwrap().starts_with(&alone), "{out}");
    assert_eq!(names(&s).iter().filter(|n| **n == alone).count(), 1);
    assert_eq!(s.doc.bodies.len(), 3);
    s.execute("undo", &json!({})).unwrap();
    // Sharing a face is enough, and then there's nothing to say.
    let out = s.execute("union", &json!({"target": a, "tools": [touching]})).unwrap().value;
    assert!(out["note"].is_null());
    assert_eq!(s.doc.bodies.len(), 3);
    assert!((volume(&mut s) - 4000.0).abs() < 1e-6);
}

#[test]
fn linear_pattern_copies_and_merges() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [2, 2]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 2})).unwrap();
    s.execute("pattern", &json!({"items": [2], "direction": [1, 0, 0], "spacing": 5, "count": 4})).unwrap();
    assert_eq!(s.doc.bodies.len(), 4);
    s.execute("undo", &json!({})).unwrap();
    s.execute("pattern", &json!({"items": [2], "direction": [1, 0, 0], "spacing": 1, "count": 3, "merge": true})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!((volume(&mut s) - 4.0 * 2.0 * 2.0).abs() < 1e-6, "three overlapping cubes make a 4×2×2 bar");
}

#[test]
fn a_patterns_result_badge_subtracts_or_intersects_the_copies() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [2, 2]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 2})).unwrap();
    let pattern = |result: &str| json!({"items": [2], "direction": [1, 0, 0], "spacing": 1, "count": 2, "result": result});
    s.execute("pattern", &pattern("subtract")).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!((volume(&mut s) - 4.0).abs() < 1e-6, "the shifted copy takes half the cube");
    s.execute("undo", &json!({})).unwrap();
    s.execute("pattern", &pattern("intersect")).unwrap();
    assert!((volume(&mut s) - 4.0).abs() < 1e-6, "what the cube and its copy share");
    s.execute("undo", &json!({})).unwrap();
    s.execute("pattern", &pattern("new")).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert!(s.execute("pattern", &pattern("sideways")).is_err());
}

#[test]
fn scale_offset_split_and_circular_pattern() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 10})).unwrap();
    // The cap is selected after the extrude: offset it.
    s.execute("offset_face", &json!({"distance": 2})).unwrap();
    assert!((volume(&mut s) - 1200.0).abs() < 1e-3);
    s.execute("scale", &json!({"items": [2], "factor": 0.5})).unwrap();
    assert!((volume(&mut s) - 150.0).abs() < 1e-3);
    s.execute("undo", &json!({})).unwrap();
    s.execute("split_body", &json!({"items": [2], "origin": [5, 0, 0], "normal": [1, 0, 0]})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert!((volume(&mut s) - 1200.0).abs() < 1e-3);
    s.execute("undo", &json!({})).unwrap();
    // Keep Originals: the body stays whole and both pieces are added.
    s.execute("split_body", &json!({"items": [2], "origin": [5, 0, 0], "normal": [1, 0, 0], "keep": true})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    assert!((volume(&mut s) - 2400.0).abs() < 1e-3);
    s.execute("undo", &json!({})).unwrap();
    // A scaled copy leaves the original as it was; non-uniform scaling keeps flat faces flat.
    s.execute("scale", &json!({"items": [2], "factors": [1, 1, 2], "copy": true})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert!((volume(&mut s) - 3600.0).abs() < 1e-3);
    let copy = s.doc.bodies[1].shape.clone();
    assert!(s.kernel.face_plane(&copy, 0).unwrap().is_some());
    s.execute("undo", &json!({})).unwrap();
    s.execute("pattern_circular", &json!({"items": [2], "origin": [-20, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
    assert_eq!(s.doc.bodies.len(), 6);
    assert!(s.execute("pattern_circular", &json!({"items": [2], "origin": [0, 0, 0], "axis": [0, 0, 0], "count": 3})).is_err());
}

#[test]
fn revolve_a_face_around_an_edge_and_rotate_about_an_edge() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let body = &v["bodies"][0];
    let id = body["id"].as_u64().unwrap();
    // The face at x = 10, spun a quarter turn around a line parallel to y above it. Away from the body it only
    // touches it there, so it grows the body (the manual's automatic Union).
    let side = body["faces"].as_array().unwrap().iter().find(|f| f["normal"][0].as_f64() == Some(1.0)).unwrap()["face"].as_u64().unwrap();
    let away = json!({"body": id, "face": side, "axis": {"origin": [10, 0, 12], "dir": [0, 1, 0]}, "angle": -90});
    assert_eq!(crate::cmd::revolve_auto(&s, &away).unwrap(), "union");
    s.execute("revolve", &away).unwrap();
    assert_eq!(s.doc.bodies.len(), 1, "merged into its body");
    assert!(volume(&mut s) > 200.0);
    s.execute("undo", &json!({})).unwrap();
    // The other way it sweeps back through the body: a new body, as the reference did (s25 r2).
    let through = json!({"body": id, "face": side, "axis": {"origin": [10, 0, 12], "dir": [0, 1, 0]}, "angle": 90});
    assert_eq!(crate::cmd::revolve_auto(&s, &through).unwrap(), "new");
    s.execute("revolve", &through).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.execute("revolve", &json!({"body": id, "face": side})).is_err(), "a face needs an axis");
    s.execute("rotate", &json!({"items": [id], "about": {"body": id, "edge": 0}, "angle": 90})).unwrap();
}

#[test]
fn align_puts_one_face_on_another() {
    let mut s = session();
    let block = |s: &mut Session, origin: [f64; 3], normal: [f64; 3]| {
        s.execute("sketch", &json!({"origin": origin, "normal": normal})).unwrap();
        s.execute("rectangle", &json!({"center": [0, 0], "size": [10, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 4})).unwrap();
        s.doc.bodies.last().unwrap().id.0
    };
    let a = block(&mut s, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let b = block(&mut s, [50.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let face = |body: u64, n: [f64; 3]| {
        v["bodies"].as_array().unwrap().iter().find(|x| x["id"].as_u64() == Some(body)).unwrap()["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| (0..3).all(|i| (f["normal"][i].as_f64().unwrap_or(9.0) - n[i]).abs() < 1e-9))
            .unwrap()["face"]
            .as_u64()
            .unwrap()
    };
    // Put b's far end (normal +x) onto a's top (normal +z).
    s.execute(
        "align",
        &json!({"from": {"body": b, "face": face(b, [1.0, 0.0, 0.0])}, "to": {"body": a, "face": face(a, [0.0, 0.0, 1.0])}}),
    )
    .unwrap();
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let bb = &v["bodies"].as_array().unwrap().iter().find(|x| x["id"].as_u64() == Some(b)).unwrap()["bounds"];
    assert!((bb["min"][2].as_f64().unwrap() - 4.0).abs() < 1e-6, "{bb}");
    assert!((bb["max"][2].as_f64().unwrap() - 8.0).abs() < 1e-6, "{bb}");
}

/// The gizmo after Align slides and turns the piece in the same step: a turn goes about the target's normal through
/// its middle, then the slide.
#[test]
fn align_slides_and_turns_in_its_own_step() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 20, "width": 10, "height": 4})).unwrap();
    let a = s.doc.bodies.last().unwrap().id.0;
    s.execute("primitive", &json!({"kind": "box", "at": [100, 0, 0], "length": 40, "width": 40, "height": 10})).unwrap();
    let b = s.doc.bodies.last().unwrap().id.0;
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let face = |body: u64, n: [f64; 3]| {
        v["bodies"].as_array().unwrap().iter().find(|x| x["id"].as_u64() == Some(body)).unwrap()["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| (0..3).all(|i| (f["normal"][i].as_f64().unwrap_or(9.0) - n[i]).abs() < 1e-9))
            .unwrap()["face"]
            .as_u64()
            .unwrap()
    };
    let (from, to) = (json!({"body": a, "face": face(a, [0.0, 0.0, -1.0])}), json!({"body": b, "face": face(b, [0.0, 0.0, 1.0])}));
    let (at, axis) = crate::cmd::align_target(&s, &to).unwrap();
    assert!((at - glam::DVec3::new(100.0, 0.0, 10.0)).length() < 1e-6, "{at}");
    assert!((axis.unwrap() - glam::DVec3::Z).length() < 1e-9);
    let steps = s.doc.history.len();
    s.execute("align", &json!({"from": from, "to": to, "items": [a], "turn": 90, "slide": [5, 0, 0]})).unwrap();
    assert_eq!(s.doc.history.len(), steps + 1, "one step");
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let bb = &v["bodies"].as_array().unwrap().iter().find(|x| x["id"].as_u64() == Some(a)).unwrap()["bounds"];
    let g = |k: &str, i: usize| bb[k][i].as_f64().unwrap();
    // Turned a quarter: 10 along x, 20 along y, sitting on top, its middle 5 mm along x from the target's.
    assert!((g("max", 0) - g("min", 0) - 10.0).abs() < 1e-6 && (g("max", 1) - g("min", 1) - 20.0).abs() < 1e-6, "{bb}");
    assert!(((g("max", 0) + g("min", 0)) / 2.0 - 105.0).abs() < 1e-6, "{bb}");
    assert!((g("min", 2) - 10.0).abs() < 1e-6 && (g("max", 2) - 14.0).abs() < 1e-6, "{bb}");
}

/// Two boxes for the anchor tests: A is 20×10×4 on the origin (x −10..10, y −5..5, z 0..4), B is a 10 mm cube
/// with x 45..55. Returns their ids.
fn anchor_boxes(s: &mut Session) -> (u64, u64) {
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 20, "width": 10, "height": 4})).unwrap();
    let a = s.doc.bodies.last().unwrap().id.0;
    s.execute("primitive", &json!({"kind": "box", "at": [50, 0, 0], "length": 10, "width": 10, "height": 10})).unwrap();
    (a, s.doc.bodies.last().unwrap().id.0)
}

/// The index of a body's flat face with this normal.
fn face_facing(s: &mut Session, body: u64, n: [f64; 3]) -> u64 {
    let v = s.execute("inspect", &json!({})).unwrap().value;
    v["bodies"].as_array().unwrap().iter().find(|x| x["id"].as_u64() == Some(body)).unwrap()["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| (0..3).all(|i| (f["normal"][i].as_f64().unwrap_or(9.0) - n[i]).abs() < 1e-9))
        .unwrap()["face"]
        .as_u64()
        .unwrap()
}

/// A body's bounds as (min, max).
fn bounds_of(s: &Session, body: u64) -> (glam::DVec3, glam::DVec3) {
    let bb = s.kernel.bounds(&s.doc.body(shapecraft_doc::ItemId(body)).unwrap().shape).unwrap();
    (bb.min, bb.max)
}

/// With "at" on both faces, the two points meet: the turn goes about the picked point, not the face's middle.
#[test]
fn align_puts_a_picked_point_on_a_picked_point() {
    let mut s = session();
    let (a, b) = anchor_boxes(&mut s);
    let top = face_facing(&mut s, a, [0.0, 0.0, 1.0]);
    let from = json!({"body": a, "face": top, "at": [10, 5, 4]});
    let to = json!({"body": b, "face": face_facing(&mut s, b, [-1.0, 0.0, 0.0]), "at": [45, -2, 7]});
    let (at, axis) = crate::cmd::align_target(&s, &to).unwrap();
    assert!((at - glam::DVec3::new(45.0, -2.0, 7.0)).length() < 1e-9, "{at}");
    assert!((axis.unwrap() + glam::DVec3::X).length() < 1e-9);
    let depth = s.undo_depth();
    s.execute("align", &json!({"from": from, "to": to})).unwrap();
    assert_eq!(s.undo_depth(), depth + 1);
    // The top turned to face +x about the corner [10,5,4], and the corner went to [45,-2,7]: the box hangs from
    // it, 4 thick along x, 10 along -y, 20 along +z.
    let (min, max) = bounds_of(&s, a);
    assert!((min - glam::DVec3::new(41.0, -12.0, 7.0)).length() < 1e-6, "{min}");
    assert!((max - glam::DVec3::new(45.0, -2.0, 27.0)).length() < 1e-6, "{max}");
    let was_top = s.kernel.face_plane(&s.doc.body(shapecraft_doc::ItemId(a)).unwrap().shape, top as u32).unwrap().unwrap();
    assert!((was_top.normal.normalize() - glam::DVec3::X).length() < 1e-9, "{}", was_top.normal);
    // Nothing was cut or stretched: A is still 800 mm³ beside B's 1000.
    assert!((volume(&mut s) - 1800.0).abs() < 1e-6);
}

/// The anchor also lands when the faces start out facing the same way (a half turn) or already facing each other
/// (no turn).
#[test]
fn align_at_works_when_faces_already_face_each_other_or_away() {
    let mut s = session();
    let (a, b) = anchor_boxes(&mut s);
    let to = json!({"body": b, "face": face_facing(&mut s, b, [-1.0, 0.0, 0.0]), "at": [45, -2, 7]});
    // A's -x face onto B's -x face: a half turn about the vertical through [-10,5,4], which then sits on the target.
    let from = json!({"body": a, "face": face_facing(&mut s, a, [-1.0, 0.0, 0.0]), "at": [-10, 5, 4]});
    s.execute("align", &json!({"from": from, "to": to})).unwrap();
    let (min, max) = bounds_of(&s, a);
    assert!((min - glam::DVec3::new(25.0, -2.0, 3.0)).length() < 1e-6, "{min}");
    assert!((max - glam::DVec3::new(45.0, 8.0, 7.0)).length() < 1e-6, "{max}");
    s.execute("undo", &json!({})).unwrap();
    // A's +x face onto B's -x face: a plain slide by [35,-7,3].
    let from = json!({"body": a, "face": face_facing(&mut s, a, [1.0, 0.0, 0.0]), "at": [10, 5, 4]});
    s.execute("align", &json!({"from": from, "to": to})).unwrap();
    let (min, max) = bounds_of(&s, a);
    assert!((min - glam::DVec3::new(25.0, -12.0, 3.0)).length() < 1e-6, "{min}");
    assert!((max - glam::DVec3::new(45.0, -2.0, 7.0)).length() < 1e-6, "{max}");
}

/// A straight edge with "at" meets the other edge at that point instead of middle to middle.
#[test]
fn align_edge_at_puts_an_end_on_a_point_along_an_edge() {
    let mut s = session();
    let (a, b) = anchor_boxes(&mut s);
    // The straight edge of a body whose ends are these two points, either way round.
    let edge = |s: &Session, body: u64, p: [f64; 3], q: [f64; 3]| {
        let shape = &s.doc.body(shapecraft_doc::ItemId(body)).unwrap().shape;
        let (p, q) = (glam::DVec3::from(p), glam::DVec3::from(q));
        (0..s.kernel.edge_count(shape).unwrap()).find(|&e| {
            matches!(s.kernel.edge_curve(shape, e).unwrap(), shapecraft_kernel::EdgeCurve::Line { a, b }
                if (a - p).length() + (b - q).length() < 1e-6 || (a - q).length() + (b - p).length() < 1e-6)
        })
    };
    let from = edge(&s, a, [-10.0, -5.0, 4.0], [10.0, -5.0, 4.0]).unwrap();
    let to = edge(&s, b, [45.0, -5.0, 0.0], [45.0, -5.0, 10.0]).unwrap();
    s.execute("align", &json!({"from": {"body": a, "edge": from, "at": [-10, -5, 4]}, "to": {"body": b, "edge": to, "at": [45, -5, 3]}}))
        .unwrap();
    // The 20 mm edge now runs along z from [45,-5,3], up or down.
    assert!(
        edge(&s, a, [45.0, -5.0, 3.0], [45.0, -5.0, 23.0]).or(edge(&s, a, [45.0, -5.0, 3.0], [45.0, -5.0, -17.0])).is_some(),
        "{:?}",
        bounds_of(&s, a)
    );
}

#[test]
fn align_rejects_a_bad_at() {
    let mut s = session();
    let (a, b) = anchor_boxes(&mut s);
    let (top, side) = (face_facing(&mut s, a, [0.0, 0.0, 1.0]), face_facing(&mut s, b, [-1.0, 0.0, 0.0]));
    let depth = s.undo_depth();
    for at in [json!([f64::NAN, 0, 0]), json!([1e12, 0, 0])] {
        let (with, without) = (json!({"body": a, "face": top, "at": at}), json!({"body": b, "face": side}));
        assert!(s.execute("align", &json!({"from": with, "to": without})).is_err(), "from {at}");
        let (with, without) = (json!({"body": b, "face": side, "at": at}), json!({"body": a, "face": top}));
        assert!(s.execute("align", &json!({"from": without, "to": with})).is_err(), "to {at}");
        assert!(crate::cmd::align_target(&s, &with).is_err(), "target {at}");
    }
    assert_eq!(s.undo_depth(), depth);
}

/// Align reaches world planes and axes, and round edges line up by center and axis.
#[test]
fn align_to_world_planes_axes_and_round_edges() {
    let mut s = session();
    // A box floating off to the side, its bottom face facing -z.
    s.execute("sketch", &json!({"origin": [30, 20, 15], "normal": [0, 0, 1]})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 4})).unwrap();
    let id = s.doc.bodies[0].id.0;
    let bounds = |s: &mut Session| s.execute("inspect", &json!({})).unwrap().value["bodies"][0]["bounds"].clone();
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let bottom =
        v["bodies"][0]["faces"].as_array().unwrap().iter().find(|f| f["normal"][2].as_f64() == Some(-1.0)).unwrap()["face"].clone();
    // Bottom face onto the XY plane: the box sits on the floor, centered on the origin.
    s.execute("align", &json!({"from": {"body": id, "face": bottom}, "to": {"world": "xy"}})).unwrap();
    let bb = bounds(&mut s);
    assert!(bb["min"][2].as_f64().unwrap().abs() < 1e-6, "{bb}");
    assert!((bb["min"][0].as_f64().unwrap() + 5.0).abs() < 1e-6, "{bb}");
    // A cylinder: its top rim onto the X axis turns it to lie along X, its rim's center at the origin.
    s.execute("sketch", &json!({"origin": [0, 40, 0], "normal": [0, 0, 1]})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 3})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 12, "result": "new"})).unwrap();
    let cyl = s.doc.bodies.last().unwrap().id;
    let rim = (0..s.kernel.edge_count(&s.doc.body(cyl).unwrap().shape).unwrap())
        .find(|&e| {
            matches!(s.kernel.edge_curve(&s.doc.body(cyl).unwrap().shape, e).unwrap(),
                shapecraft_kernel::EdgeCurve::Circle { center, .. } if (center.z - 12.0).abs() < 1e-6)
        })
        .unwrap();
    s.execute("align", &json!({"from": {"body": cyl.0, "edge": rim}, "to": {"axis": "x"}})).unwrap();
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let bb = &v["bodies"].as_array().unwrap().iter().find(|b| b["id"].as_u64() == Some(cyl.0)).unwrap()["bounds"];
    let len = |i: usize| bb["max"][i].as_f64().unwrap() - bb["min"][i].as_f64().unwrap();
    assert!((len(0) - 12.0).abs() < 1e-6 && (len(1) - 6.0).abs() < 1e-6 && (len(2) - 6.0).abs() < 1e-6, "{bb}");
    assert!(bb["min"][1].as_f64().unwrap().abs() - 3.0 < 1e-6, "on the axis: {bb}");
}

#[test]
fn move_and_rotate_copies() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    let id = s.doc.bodies[0].id.0;
    s.execute("translate", &json!({"items": [id], "by": [20, 0, 0], "copy": true})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert!(matches!(s.selection[..], [Pick::Body { .. }]));
    s.execute("rotate", &json!({"items": [id], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 45, "copy": true})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
}

#[test]
fn copies_and_booleans_with_two_bodies() {
    let mut s = session();
    let body = holed_block(&mut s);
    // A copy 5.8 mm along Y (observed 379): "Body 01 (1)".
    let v = s.execute("translate", &json!({"items": [body.0], "by": [0, 5.8, 0], "copy": true})).unwrap().value;
    let copy = v["copies"][0].as_u64().unwrap();
    assert_eq!(s.doc.bodies[1].name, "Body 01 (1)");
    let one = volume(&mut s) / 2.0;
    // Union: one body; Keep Originals keeps both and adds the union.
    s.execute("union", &json!({"target": copy, "tools": [body.0]})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(s.selection.is_empty());
    s.execute("undo", &json!({})).unwrap();
    s.execute("union", &json!({"target": copy, "tools": [body.0], "keep": "all"})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    s.execute("undo", &json!({})).unwrap();
    // Subtract the original from the copy: what's left keeps the copy's name, and comes apart into pieces.
    s.execute("subtract", &json!({"target": copy, "tools": [body.0]})).unwrap();
    assert!(s.doc.bodies.len() >= 2, "{}", s.doc.bodies.len());
    assert!(s.doc.bodies.iter().all(|b| b.name == "Body 01 (1)"));
    assert!(volume(&mut s) < one);
}

#[test]
fn split_body_with_sketch_lines_planes_and_misses() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 10})).unwrap();
    let body = s.doc.bodies[0].id;
    // A short line on the top runs on past its ends: a diagonal cut across the whole body.
    s.execute("sketch", &json!({"origin": [0, 0, 10], "normal": [0, 0, 1]})).unwrap();
    let plane = s.doc.sketches.last().unwrap().plane;
    let (a, b) = (plane.to_local(glam::DVec3::new(4.0, 4.0, 10.0)), plane.to_local(glam::DVec3::new(6.0, 6.0, 10.0)));
    s.execute("line", &json!({"a": [a.x, a.y], "b": [b.x, b.y]})).unwrap();
    let sk = s.doc.sketches.last().unwrap().id;
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("split_body", &json!({"items": [body.0], "with": [{"sketch": sk.0, "entity": 0}]})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert!(s.doc.bodies.iter().all(|b| b.name == s.doc.bodies[0].name), "the pieces keep the body's name");
    assert!((volume(&mut s) - 1000.0).abs() < 1e-3);
    s.execute("undo", &json!({})).unwrap();
    // Two tools at once: four pieces.
    s.execute(
        "split_body",
        &json!({"items": [body.0], "with": [{"origin": [5, 0, 0], "normal": [1, 0, 0]}, {"origin": [0, 5, 0], "normal": [0, 1, 0]}]}),
    )
    .unwrap();
    assert_eq!(s.doc.bodies.len(), 4);
    s.execute("undo", &json!({})).unwrap();
    // A plane that misses the body fails the split.
    let e = s.execute("split_body", &json!({"items": [body.0], "with": [{"origin": [0, 0, 20], "normal": [0, 0, 1]}]})).unwrap_err();
    assert!(e.to_string().contains("should intersect"));
    assert_eq!(s.doc.bodies.len(), 1);
}

#[test]
fn move_copies_uniform_patterns_and_point_edge_align() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [10, 0], "opposite": [14, 2]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    let a = s.doc.bodies[0].id.0;
    // Three copies, 10 mm apart.
    let out = s.execute("translate", &json!({"items": [a], "by": [0, 10, 0], "copy": true, "copies": 3})).unwrap().value;
    assert_eq!(out["copies"].as_array().unwrap().len(), 3);
    let far = s.doc.bodies.last().unwrap();
    assert!((s.kernel.bounds(&far.shape).unwrap().min.y - 30.0).abs() < 1e-6);
    for id in out["copies"].as_array().unwrap() {
        s.execute("delete", &json!({"items": [id]})).unwrap();
    }
    // A uniform circular pattern keeps each copy square to the axes; the count can be a variable.
    s.execute("set_variable", &json!({"name": "n", "value": "4", "kind": "number"})).unwrap();
    s.execute("pattern_circular", &json!({"items": [a], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": "n", "orientation": "uniform"}))
        .unwrap();
    assert_eq!(s.doc.bodies.len(), 4);
    let quarter = s.kernel.bounds(&s.doc.bodies[1].shape).unwrap();
    let size = quarter.max - quarter.min;
    assert!((size.x - 4.0).abs() < 1e-6 && (size.y - 2.0).abs() < 1e-6, "not turned: {size}");
    // Align: a point onto a point, and an edge parallel to an edge.
    let b = s.doc.bodies[1].id.0;
    s.execute("align", &json!({"from": {"point": [0, 0, 0]}, "to": {"point": [0, 0, 50]}, "items": [b]})).unwrap();
    assert!((s.kernel.bounds(&s.doc.body(shapecraft_doc::ItemId(b)).unwrap().shape).unwrap().min.z - 50.0).abs() < 1e-6);
    let edge_along = |s: &crate::Session, body: u64, dir: glam::DVec3| {
        let bd = s.doc.body(shapecraft_doc::ItemId(body)).unwrap();
        let k = bd
            .mesh
            .edges
            .iter()
            .position(|l| {
                let (p, q) = (l[0], l[l.len() - 1]);
                let d = glam::DVec3::new((q[0] - p[0]) as f64, (q[1] - p[1]) as f64, (q[2] - p[2]) as f64);
                d.length() > 1.0 && d.normalize().cross(dir).length() < 1e-6
            })
            .unwrap();
        bd.mesh.edge_ids[k]
    };
    let (ea, eb) = (edge_along(&s, a, glam::DVec3::Z), edge_along(&s, b, glam::DVec3::X));
    s.execute("align", &json!({"from": {"body": a, "edge": ea}, "to": {"body": b, "edge": eb}})).unwrap();
    let bb = s.kernel.bounds(&s.doc.body(shapecraft_doc::ItemId(a)).unwrap().shape).unwrap();
    assert!((bb.max.z - bb.min.z - 2.0).abs() > 0.5, "the upright edge now lies along X: {bb:?}");
    assert!(
        s.execute(
            "pattern_circular",
            &json!({"items": [a], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 3, "orientation": "sideways"})
        )
        .is_err()
    );
}

/// Move with Copy and the Link badge off (26.200): History gets an "Unlinked Copy 01" step that keeps the copy's
/// geometry, so changing the extrude it was copied from later leaves the copy as it was; a linked copy follows.
#[test]
fn an_unlinked_copy_keeps_its_geometry_when_earlier_steps_change() {
    let run = |linked: bool| {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 10})).unwrap();
        let body = s.doc.bodies[0].id.0;
        s.execute("translate", &json!({"items": [body], "by": [20, 0, 0], "copy": true, "linked": linked})).unwrap();
        let last = s.doc.history.last().unwrap();
        assert_eq!(last.label, if linked { "Movement/Rotation 01" } else { "Unlinked Copy 01" });
        assert_eq!(s.doc.bodies.len(), 2);
        let ex = s.doc.history.iter().position(|h| h.kind == "extrude").unwrap();
        s.execute("edit_step", &json!({"step": ex, "params": {"distance": 4}})).unwrap();
        assert_eq!(s.doc.bodies.len(), 2);
        let tops: Vec<f64> = s.doc.bodies.iter().map(|b| s.kernel.bounds(&b.shape).unwrap().max.z).collect();
        tops
    };
    let unlinked = run(false);
    assert!((unlinked[0] - 4.0).abs() < 1e-6 && (unlinked[1] - 10.0).abs() < 1e-6, "{unlinked:?}");
    let linked = run(true);
    assert!((linked[0] - 4.0).abs() < 1e-6 && (linked[1] - 4.0).abs() < 1e-6, "{linked:?}");
    // Rotated copies freeze the same way; bad frozen text is refused, not a crash.
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 10})).unwrap();
    let body = s.doc.bodies[0].id.0;
    s.execute("rotate", &json!({"items": [body], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 90, "copy": true, "linked": false}))
        .unwrap();
    assert_eq!(s.doc.history.last().unwrap().label, "Unlinked Copy 01");
    assert!(s.execute("translate", &json!({"by": [0, 0, 0], "frozen": [[body, "garbage"]]})).is_err());
}

#[test]
fn scale_on_a_picked_rim_tapers_the_body() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 4})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 10})).unwrap();
    let b = s.doc.bodies[0].id;
    let shape = s.doc.bodies[0].shape.clone();
    let top = (0..s.kernel.edge_count(&shape).unwrap())
        .find(|e| s.kernel.measure(&shape, shapecraft_kernel::SubShape::Edge(*e)).unwrap().1.z > 9.0)
        .unwrap();
    s.execute("select", &json!({"picks": [{"kind": "edge", "body": b.0, "edge": top}]})).unwrap();
    // About the rim's own center by default; the bottom stays.
    s.execute("scale", &json!({"factor": 2})).unwrap();
    let frustum = std::f64::consts::PI * 10.0 / 3.0 * (16.0 + 32.0 + 64.0);
    assert!((volume(&mut s) / frustum - 1.0).abs() < 1e-3, "{}", volume(&mut s));
    assert!(s.selection.is_empty());
    // Undo, then the same edge named outright, one axis only.
    s.execute("undo", &json!({})).unwrap();
    s.execute("scale", &json!({"body": b.0, "edge": top, "factors": [1.5, 1, 1], "center": [0, 0, 10]})).unwrap();
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.x - 6.0).abs() < 1e-2 && (bb.max.y - 4.0).abs() < 1e-2, "{bb:?}");
}

/// #121: Scale on a picked flat face scales it in place and the walls follow: a cylinder's top grown makes a funnel,
/// a box's top shrunk makes a frustum. The body's other faces stay.
#[test]
fn scale_on_a_picked_face_tapers_the_body() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 4})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 10})).unwrap();
    let b = s.doc.bodies[0].id;
    let top = |s: &crate::Session| {
        let shape = s.doc.bodies[0].shape.clone();
        (0..s.kernel.face_count(&shape).unwrap())
            .find(|f| s.kernel.measure(&shape, shapecraft_kernel::SubShape::Face(*f)).unwrap().1.z > 9.9)
            .unwrap()
    };
    let f = top(&s);
    s.execute("select", &json!({"picks": [{"kind": "face", "body": b.0, "face": f}]})).unwrap();
    s.execute("scale", &json!({"factor": 2})).unwrap();
    let frustum = std::f64::consts::PI * 10.0 / 3.0 * (16.0 + 32.0 + 64.0);
    assert!((volume(&mut s) / frustum - 1.0).abs() < 1e-3, "{}", volume(&mut s));
    assert_eq!(s.doc.history.last().unwrap().label, "Scale 01");
    // Undone, the step's own words do it again (as History replays it).
    s.execute("undo", &json!({})).unwrap();
    s.execute("scale", &json!({"body": b.0, "face": f, "factor": 2})).unwrap();
    assert!((volume(&mut s) / frustum - 1.0).abs() < 1e-3);

    // A box 10 × 10 × 10: its top shrunk to half is a frustum of squares 10 and 5.
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [5, 5, 0], "length": 10, "width": 10, "height": 10})).unwrap();
    let b = s.doc.bodies[0].id;
    let f = top(&s);
    s.execute("select", &json!({"picks": [{"kind": "face", "body": b.0, "face": f}]})).unwrap();
    s.execute("scale", &json!({"factors": [0.5, 0.5, 1]})).unwrap();
    let want = 10.0 / 3.0 * (100.0 + 50.0 + 25.0);
    assert!((volume(&mut s) / want - 1.0).abs() < 1e-3, "{}", volume(&mut s));
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.z - 10.0).abs() < 1e-6 && (bb.max.x - 10.0).abs() < 1e-6, "{bb:?}");
}

/// #205: a tube (40 across, a 30 hole, 40 tall). Its inner top rim scaled 1.2 grows the hole at the top to 36 and the
/// inner wall runs straight down to the bottom rim, which stays 30 (as the reference does); its outer wall scaled 1.2
/// grows to 48 across at the same height, the top and bottom staying where they are.
#[test]
fn scale_on_a_hole_rim_and_a_round_wall() {
    use std::f64::consts::PI;
    let tube = || {
        let mut s = session();
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 40})).unwrap();
        s.execute(
            "primitive",
            &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 30, "height": 40, "result": "subtract", "from": [1]}),
        )
        .unwrap();
        s
    };
    // The inner top rim: the circle 15 across at the top.
    let mut s = tube();
    let b = s.doc.bodies[0].id;
    let shape = s.doc.bodies[0].shape.clone();
    let rim = (0..s.kernel.edge_count(&shape).unwrap())
        .find(|e| match s.kernel.edge_curve(&shape, *e).unwrap() {
            shapecraft_kernel::EdgeCurve::Circle { center, radius, .. } => center.z > 39.9 && (radius - 15.0).abs() < 1e-6,
            _ => false,
        })
        .unwrap();
    s.execute("select", &json!({"picks": [{"kind": "edge", "body": b.0, "edge": rim}]})).unwrap();
    s.execute("scale", &json!({"factor": 1.2})).unwrap();
    // Outer cylinder less a frustum from radius 15 at the bottom to 18 at the top.
    let want = PI * 400.0 * 40.0 - PI * 40.0 / 3.0 * (225.0 + 15.0 * 18.0 + 324.0);
    assert!((volume(&mut s) / want - 1.0).abs() < 1e-3, "{} vs {want}", volume(&mut s));
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.x - 20.0).abs() < 1e-3 && (bb.max.z - 40.0).abs() < 1e-6, "{bb:?}");

    // The outer wall, picked alone.
    let mut s = tube();
    let b = s.doc.bodies[0].id;
    let shape = s.doc.bodies[0].shape.clone();
    let wall = (0..s.kernel.face_count(&shape).unwrap())
        .find(|f| {
            s.kernel.face_plane(&shape, *f).unwrap().is_none()
                && s.kernel.measure(&shape, shapecraft_kernel::SubShape::Face(*f)).unwrap().0 > 2.0 * PI * 19.0 * 40.0
        })
        .unwrap();
    s.execute("select", &json!({"picks": [{"kind": "face", "body": b.0, "face": wall}]})).unwrap();
    s.execute("scale", &json!({"factor": 1.2})).unwrap();
    let want = PI * (576.0 - 225.0) * 40.0;
    assert!((volume(&mut s) / want - 1.0).abs() < 1e-3, "{} vs {want}", volume(&mut s));
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.x - 24.0).abs() < 1e-3 && (bb.max.z - 40.0).abs() < 1e-6 && bb.min.z.abs() < 1e-6, "{bb:?}");
    assert_eq!(s.doc.history.last().unwrap().label, "Scale 01");
    // The step's own words do it again (as History replays it).
    s.execute("undo", &json!({})).unwrap();
    s.execute("scale", &json!({"body": b.0, "face": wall, "factor": 0.9})).unwrap();
    let want = PI * (324.0 - 225.0) * 40.0;
    assert!((volume(&mut s) / want - 1.0).abs() < 1e-3, "{} vs {want}", volume(&mut s));
}

/// A picked construction plane scales (its shown size), turns about a construction axis, gives an axis through its middle
/// and is what bodies mirror across, following it when it moves.
#[test]
fn a_construction_plane_scales_turns_and_mirrors() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
    let body = s.doc.bodies[0].id;
    s.execute("offset_plane", &json!({"from": "yz", "distance": -20})).unwrap();
    let plane = s.doc.planes[0].id;
    let size = s.doc.planes[0].size;
    s.execute("scale", &json!({"items": [plane.0], "factor": 2})).unwrap();
    assert!((s.doc.plane(plane).unwrap().size - size * 2.0).abs() < 1e-9);
    s.execute("select", &json!({"picks": [{"kind": "plane", "plane": plane.0}]})).unwrap();
    s.execute("axis_perp_face", &json!({})).unwrap();
    assert!(s.doc.axes[0].dir.cross(glam::DVec3::X).length() < 1e-9);
    s.execute("mirror", &json!({"items": [body.0], "plane": {"plane": plane.0}})).unwrap();
    let far = |s: &crate::Session| s.kernel.bounds(&s.doc.bodies[1].shape).unwrap().min.x;
    assert!((far(&s) + 50.0).abs() < 1e-6, "{}", far(&s));
    // The plane's step edited: the mirrored copy follows.
    let step = s.all_steps().iter().position(|h| h.kind == "offset_plane").unwrap();
    s.execute("edit_step", &json!({"step": step, "params": {"distance": -30}})).unwrap();
    assert!((far(&s) + 70.0).abs() < 1e-6, "{}", far(&s));
    let axis = s.doc.axes[0].id;
    s.execute("rotate", &json!({"items": [plane.0], "about": {"axis": axis.0}, "angle": 90})).unwrap();
    let pl = s.doc.plane(plane).unwrap().plane;
    assert!(pl.normal().cross(glam::DVec3::X).length() < 1e-9 && pl.origin.distance(glam::dvec3(-30.0, pl.origin.y, pl.origin.z)) < 1e-9);
}

#[test]
fn frozen_copies_of_deleted_bodies_come_back() {
    let mut s = session();
    let id =
        s.execute("primitive", &json!({"kind": "box", "length": 20, "width": 10, "height": 5})).unwrap().value["body"].as_u64().unwrap();
    let text = s.kernel.shape_to_text(&s.doc.bodies[0].shape).unwrap();
    s.execute("delete", &json!({"items": [id]})).unwrap();
    s.execute("paste_bodies", &json!({"frozen": [[id, text]]})).unwrap();
    assert_eq!(s.doc.history.last().unwrap().kind, "unlinked_copy");
    // It replays: suppress the box step, the pasted body stays.
    s.execute("suppress_step", &json!({"step": 0})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!((s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume - 1000.0).abs() < 1e-6);
}

/// #158: a non-uniform Scale turns a cylinder's rims into splines; Align still takes a rim as round (its center
/// and axis), the way it did before the scale.
#[test]
fn align_takes_a_rim_made_a_spline_by_scaling() {
    let mut s = session();
    s.execute("sketch", &json!({"origin": [30, 0, 0], "normal": [0, 0, 1]})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5, "result": "new"})).unwrap();
    let cyl = s.doc.bodies.last().unwrap().id;
    s.execute("scale", &json!({"factors": [1.0, 1.0, 2.0], "items": [cyl.0], "center": [30, 0, 0]})).unwrap();
    let shape = s.doc.body(cyl).unwrap().shape.clone();
    let top = (0..s.kernel.edge_count(&shape).unwrap())
        .find(|&e| match s.kernel.edge_curve(&shape, e).unwrap() {
            shapecraft_kernel::EdgeCurve::Other { points } => points.iter().all(|p| (p.z - 10.0).abs() < 1e-6),
            shapecraft_kernel::EdgeCurve::Circle { center, .. } => (center.z - 10.0).abs() < 1e-6,
            _ => false,
        })
        .unwrap();
    s.execute("align", &json!({"from": {"body": cyl.0, "edge": top}, "to": {"axis": "z"}, "items": [cyl.0]})).unwrap();
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let bb = &v["bodies"].as_array().unwrap().iter().find(|b| b["id"].as_u64() == Some(cyl.0)).unwrap()["bounds"];
    let at = |k: &str, i: usize| bb[k][i].as_f64().unwrap();
    assert!((at("min", 0) + 10.0).abs() < 1e-3 && (at("max", 0) - 10.0).abs() < 1e-3, "centred on Z: {bb}");
    assert!((at("max", 2) - at("min", 2) - 10.0).abs() < 1e-3, "still upright: {bb}");
}

/// jgjd691995 (Discord video): a Union of a woofer's parts kept only the one that was a solid; the open parts
/// (surfaces) went missing. As observed (26.230), a boolean with a surface fails ("would be non-manifold") and
/// leaves every body as it was.
#[test]
fn union_with_a_surface_fails_and_loses_nothing() {
    use glam::DVec3;
    use std::sync::Arc;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    let solid = s.doc.bodies[0].id;
    // An open square standing through the box, and one off by itself.
    let mut sheet = |x: f64| {
        let pts = [DVec3::new(x, -5.0, -5.0), DVec3::new(x, 15.0, -5.0), DVec3::new(x, 15.0, 15.0), DVec3::new(x, -5.0, 15.0)];
        let shape = s.kernel.shape_from_mesh(&pts, &[0, 1, 2, 0, 2, 3]).unwrap();
        let mesh = Arc::new(s.kernel.tessellate(&shape, shapecraft_doc::project::deflection()).unwrap());
        let id = s.doc.alloc_id();
        let name = s.doc.next_body_name();
        s.doc.bodies.push(shapecraft_doc::Body {
            id,
            name,
            shape,
            mesh,
            visible: true,
            appearance: None,
            face_colors: Vec::new(),
            facets: None,
        });
        id
    };
    let (through, apart) = (sheet(5.0), sheet(40.0));
    let steps = s.doc.history.len();
    for tools in [vec![apart.0], vec![through.0], vec![through.0, apart.0]] {
        let e = s.execute("union", &json!({"target": solid.0, "tools": tools})).unwrap_err().to_string();
        assert!(e.contains("non-manifold"), "{tools:?}: {e}");
        assert_eq!(s.doc.bodies.len(), 3, "{tools:?}");
        assert_eq!(s.doc.history.len(), steps, "{tools:?}");
    }
    assert!((volume(&mut s) - 1000.0).abs() < 1e-6);
}

/// #202: a folder's bodies copied with Move (Copy on): the copies go into "Folder 01 (1)", in the same order, listed
/// above the original folder; nested folders come along. A body copied on its own from a folder stays out of it.
#[test]
fn copying_a_whole_folder_copies_the_folder() {
    let mut s = session();
    let mut ids = Vec::new();
    for x in [0, 30, 60] {
        ids.push(s.execute("primitive", &json!({"kind": "box", "at": [x, 0, 0], "length": 10, "width": 10, "height": 10})).unwrap().value["body"].as_u64().unwrap());
    }
    s.execute("new_folder", &json!({"name": "Inner", "items": [ids[2]]})).unwrap();
    let inner = s.doc.folders[0].id;
    s.execute("new_folder", &json!({"name": "Folder 01", "items": [ids[0], ids[1], inner.0]})).unwrap();
    let outer = s.doc.folders.iter().find(|f| f.name == "Folder 01").unwrap().id;
    s.execute("translate", &json!({"items": ids, "by": [0, 0, 20], "copy": true})).unwrap();
    assert_eq!(s.doc.bodies.len(), 6);
    let copy = s.doc.folders.iter().find(|f| f.name == "Folder 01 (1)").expect("a copy of the folder");
    assert_eq!(copy.items.len(), 3, "two bodies and the inner folder's copy: {:?}", copy.items);
    let inner_copy = copy.items.iter().find(|i| s.doc.folder(**i).is_some()).copied().unwrap();
    assert_eq!(s.doc.folder(inner_copy).unwrap().name, "Inner (1)");
    assert_eq!(s.doc.folder(inner_copy).unwrap().items.len(), 1);
    for c in s.doc.folder_items_deep(copy.id) {
        assert!(s.kernel.bounds(&s.doc.body(c).unwrap().shape).unwrap().min.z > 19.0, "the copies are the moved ones");
    }
    assert_eq!(s.doc.folder_items_deep(outer).len(), 3, "the original folder keeps its own bodies");
    assert!(s.doc.item_key(copy.id) < s.doc.item_key(outer), "listed above the original");
    // The order inside matches: the copy of the first body sorts where the first body does.
    let key = s.doc.item_keys();
    let order = |f: shapecraft_doc::ItemId| {
        let mut v: Vec<_> = s.doc.folder(f).unwrap().items.iter().filter(|i| s.doc.body(**i).is_some()).copied().collect();
        v.sort_by(|a, b| key(*a).total_cmp(&key(*b)));
        v.iter().map(|b| s.kernel.bounds(&s.doc.body(*b).unwrap().shape).unwrap().min.x.round() as i64).collect::<Vec<_>>()
    };
    let copy_id = copy.id;
    assert_eq!(order(outer), order(copy_id));

    // One body of a folder copied: no new folder.
    let n = s.doc.folders.len();
    s.execute("translate", &json!({"items": [ids[0]], "by": [0, 40, 0], "copy": true})).unwrap();
    assert_eq!(s.doc.folders.len(), n);
}
