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
    assert!(matches!(s.selection[..], [Pick::Body { .. }]));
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

/// The first body's faces: (index, centre when the face is planar).
fn face_centres(s: &mut Session) -> Vec<(u32, Option<glam::DVec3>)> {
    let v = s.execute("inspect", &json!({})).unwrap().value;
    v["bodies"][0]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let c =
                f["center"].as_array().map(|c| glam::DVec3::new(c[0].as_f64().unwrap(), c[1].as_f64().unwrap(), c[2].as_f64().unwrap()));
            (f["face"].as_u64().unwrap() as u32, c)
        })
        .collect()
}

fn face_total(s: &mut Session) -> usize {
    face_centres(s).len()
}

fn cylinder_40x30(s: &mut Session) -> f64 {
    s.execute("primitive", &json!({"kind": "cylinder", "diameter": 40, "height": 30})).unwrap();
    volume(s)
}

fn combine(s: &mut Session, result: &str) {
    let (a, b) = (s.doc.bodies[0].id.0, s.doc.bodies[1].id.0);
    s.execute(result, &json!({"target": a, "tools": [b]})).unwrap();
}

/// A Ø40 x 30 cylinder with a 3 x 2 x 20 rib unioned on its +X side (z 5..25); returns (body, rib faces, cylinder volume).
fn ribbed_cylinder(s: &mut Session) -> (shapecraft_doc::ItemId, Vec<u32>, f64) {
    let cyl = cylinder_40x30(s);
    s.execute("primitive", &json!({"kind": "box", "at": [20.5, 0, 5], "length": 3, "width": 2, "height": 20})).unwrap();
    combine(s, "union");
    let rib = face_centres(s).into_iter().filter(|(_, c)| c.is_some_and(|c| c.x > 19.0)).map(|f| f.0).collect();
    (s.doc.bodies[0].id, rib, cyl)
}

/// The same cylinder with a 4 x 2 x 30 groove cut into its +X side; returns (body, groove faces, cylinder volume).
fn grooved_cylinder(s: &mut Session) -> (shapecraft_doc::ItemId, Vec<u32>, f64) {
    let cyl = cylinder_40x30(s);
    s.execute("primitive", &json!({"kind": "box", "at": [20, 0, 0], "length": 4, "width": 2, "height": 30})).unwrap();
    combine(s, "subtract");
    let groove = face_centres(s).into_iter().filter(|(_, c)| c.is_some_and(|c| c.x > 17.5 && c.y.abs() < 1.5)).map(|f| f.0).collect();
    (s.doc.bodies[0].id, groove, cyl)
}

const REFUSED: &str = "these faces can't be patterned on their own; pick the whole feature";

fn close(a: f64, b: f64, cyl: f64) -> bool {
    (a - b).abs() < 1e-6 * cyl
}

#[test]
fn faces_pattern_round_a_cylinder_in_one_body() {
    let mut s = session();
    let (body, rib, cyl) = ribbed_cylinder(&mut s);
    let r = volume(&mut s) - cyl;
    let (faces, steps) = (face_total(&mut s), s.doc.history.len());
    s.execute("pattern_circular", &json!({"body": body.0, "faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(close(volume(&mut s), cyl + 6.0 * r, cyl), "{} vs {}", volume(&mut s), cyl + 6.0 * r);
    assert_eq!(face_total(&mut s), faces + 5 * rib.len());
    assert_eq!(s.doc.history.len(), steps + 1);
}

#[test]
fn a_groove_patterns_as_a_cut() {
    let mut s = session();
    let (body, groove, cyl) = grooved_cylinder(&mut s);
    let g = cyl - volume(&mut s);
    assert!(g > 1.0);
    s.execute("pattern_circular", &json!({"body": body.0, "faces": groove, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(close(volume(&mut s), cyl - 6.0 * g, cyl), "{} vs {}", volume(&mut s), cyl - 6.0 * g);
}

#[test]
fn a_partial_arc_of_faces_ends_on_the_last_copy() {
    let mut s = session();
    let (body, rib, cyl) = ribbed_cylinder(&mut s);
    let r = volume(&mut s) - cyl;
    s.execute(
        "pattern_circular",
        &json!({"body": body.0, "faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4, "angle": 90, "spacing": true}),
    )
    .unwrap();
    assert!(close(volume(&mut s), cyl + 4.0 * r, cyl));
    let turned = glam::DVec3::new(0.0, 22.0, 15.0);
    assert!(face_centres(&mut s).iter().any(|(_, c)| c.is_some_and(|c| c.distance(turned) < 1e-3)));
}

#[test]
fn faces_patterns_default_to_the_selected_faces() {
    let mut s = session();
    let (body, rib, cyl) = ribbed_cylinder(&mut s);
    let r = volume(&mut s) - cyl;
    s.selection = rib.iter().map(|&face| Pick::Face { body, face }).collect();
    s.execute("pattern_circular", &json!({"origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(close(volume(&mut s), cyl + 6.0 * r, cyl));
}

/// kryptoniite: one face of a rib or a groove (or some of them) patterns all of it, as picking each of its faces does.
#[test]
fn a_part_of_a_feature_patterns_the_whole_of_it() {
    let ring = |body: shapecraft_doc::ItemId, faces: &[u32]| json!({"body": body.0, "faces": faces, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6});
    for rib in [true, false] {
        let mut s = session();
        let (body, faces, cyl) = if rib { ribbed_cylinder(&mut s) } else { grooved_cylinder(&mut s) };
        let one = volume(&mut s) - cyl;
        let parts: Vec<Vec<u32>> = faces.iter().map(|f| vec![*f]).chain([faces[1..].to_vec()]).collect();
        for part in parts {
            s.execute("pattern_circular", &ring(body, &part)).unwrap_or_else(|e| panic!("rib {rib}, {part:?} of {faces:?}: {e}"));
            assert!(close(volume(&mut s), cyl + 6.0 * one, cyl), "rib {rib}, {part:?}: {} not {cyl} + 6 x {one}", volume(&mut s));
            // The same again from the History.
            let step = s.doc.history.len() - 1;
            s.execute("edit_step", &json!({"step": step, "params": {"count": 4}})).unwrap();
            assert!(close(volume(&mut s), cyl + 4.0 * one, cyl), "rib {rib}, {part:?}, 4: {}", volume(&mut s));
            s.execute("undo", &json!({})).unwrap();
            s.execute("undo", &json!({})).unwrap();
        }
    }
    // The wall it stands on is no feature.
    let mut s = session();
    let (body, rib, _) = ribbed_cylinder(&mut s);
    let (v, count) = (volume(&mut s), face_total(&mut s));
    for f in (0..count as u32).filter(|f| !rib.contains(f)) {
        let e = s.execute("pattern_circular", &ring(body, &[f]));
        assert_eq!(e.unwrap_err().to_string(), REFUSED, "face {f}");
    }
    assert!((volume(&mut s) - v).abs() < 1e-9);
    assert_eq!(face_total(&mut s), count);
}

#[test]
fn faces_pattern_refusals() {
    let mut s = session();
    let (body, rib, _) = ribbed_cylinder(&mut s);
    s.execute("primitive", &json!({"kind": "box", "at": [100, 0, 0], "length": 10, "width": 10, "height": 10})).unwrap();
    let other = s.doc.bodies[1].id;
    let ring = json!({"origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6});
    let with = |extra: serde_json::Value| {
        let mut v = ring.clone();
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    };
    s.selection = vec![Pick::Face { body, face: rib[0] }, Pick::Face { body: other, face: 0 }];
    let e = s.execute("pattern_circular", &ring).unwrap_err().to_string();
    assert!(e.contains("pick faces of one body"), "{e}");
    let e = s.execute("pattern_circular", &with(json!({"body": body.0, "faces": rib, "result": "union"}))).unwrap_err().to_string();
    assert!(e.contains("Result applies to bodies"), "{e}");
    let e = s.execute("pattern_circular", &with(json!({"items": [other.0], "body": body.0, "faces": rib}))).unwrap_err().to_string();
    assert!(e.contains("pattern bodies or faces, not both"), "{e}");
    assert!(s.execute("pattern_circular", &with(json!({"body": body.0, "faces": [999]}))).is_err());
}

#[test]
fn faces_without_a_body_are_refused_rather_than_taken_from_the_selection() {
    let mut s = session();
    let (body, rib, _) = ribbed_cylinder(&mut s);
    let (v, faces) = (volume(&mut s), face_total(&mut s));
    s.selection = rib.iter().map(|&face| Pick::Face { body, face }).collect();
    let e = s.execute("pattern_circular", &json!({"faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6}));
    assert_eq!(e.unwrap_err().to_string(), crate::EngineError::BadParams("faces needs body".into()).to_string());
    assert!((volume(&mut s) - v).abs() < 1e-9);
    assert_eq!(face_total(&mut s), faces);
}

#[test]
fn the_circular_pattern_command_describes_bodies_faces_and_spacing() {
    let spec = crate::cmd::find("pattern_circular").unwrap();
    assert!(spec.help.contains("bodies or faces"), "{}", spec.help);
    for key in ["\"body\"", "\"faces\"", "\"spacing\""] {
        assert!(spec.params.contains(key), "{key} in {}", spec.params);
    }
}

#[test]
fn overlapping_face_copies_stay_one_body_or_refuse() {
    let mut s = session();
    let (body, rib, _) = ribbed_cylinder(&mut s);
    let out = s.execute("pattern_circular", &json!({"body": body.0, "faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 200}));
    if out.is_ok() {
        assert_eq!(s.doc.bodies.len(), 1);
        assert!(volume(&mut s) > 0.0);
    }
}

#[test]
fn uniform_faces_off_the_wall_are_refused() {
    let mut s = session();
    let (body, rib, cyl) = ribbed_cylinder(&mut s);
    let r = volume(&mut s) - cyl;
    let before = volume(&mut s);
    let out = s.execute(
        "pattern_circular",
        &json!({"body": body.0, "faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6, "orientation": "uniform"}),
    );
    match out {
        Err(e) => {
            assert_eq!(e.to_string(), REFUSED);
            assert!((volume(&mut s) - before).abs() < 1e-9);
        }
        Ok(_) => {
            assert_eq!(s.doc.bodies.len(), 1);
            assert!(close(volume(&mut s), cyl + 6.0 * r, cyl));
        }
    }
}

/// A 60 x 20 x 10 slab (x -30..30) with a 2 x 10 x 3 rib on top at x -21..-19; returns (body, rib faces, slab volume).
fn ribbed_slab(s: &mut Session) -> (shapecraft_doc::ItemId, Vec<u32>, f64) {
    s.execute("primitive", &json!({"kind": "box", "length": 60, "width": 20, "height": 10})).unwrap();
    let slab = volume(s);
    s.execute("primitive", &json!({"kind": "box", "at": [-20, 0, 10], "length": 2, "width": 10, "height": 3})).unwrap();
    combine(s, "union");
    let rib: Vec<u32> = face_centres(s).into_iter().filter(|(_, c)| c.is_some_and(|c| c.z > 10.5)).map(|f| f.0).collect();
    assert_eq!(rib.len(), 5, "{:?}", face_centres(s));
    (s.doc.bodies[0].id, rib, slab)
}

fn row() -> serde_json::Value {
    json!({"direction": [1, 0, 0], "spacing": 10, "count": 4})
}

fn row_with(extra: serde_json::Value) -> serde_json::Value {
    let mut v = row();
    v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    v
}

#[test]
fn faces_pattern_along_a_line_in_one_body() {
    let mut s = session();
    let (body, rib, slab) = ribbed_slab(&mut s);
    let steps = s.doc.history.len();
    s.execute("pattern", &row_with(json!({"body": body.0, "faces": rib}))).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(close(volume(&mut s), slab + 4.0 * 60.0, slab), "{} vs {}", volume(&mut s), slab + 240.0);
    assert_eq!(s.doc.history.len(), steps + 1);
}

#[test]
fn linear_faces_default_to_the_selected_faces() {
    let mut s = session();
    let (body, rib, slab) = ribbed_slab(&mut s);
    s.selection = rib.iter().map(|&face| Pick::Face { body, face }).collect();
    s.execute("pattern", &row()).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(close(volume(&mut s), slab + 240.0, slab), "{}", volume(&mut s));
}

#[test]
fn overlapping_linear_face_copies_are_refused() {
    let mut s = session();
    let (body, rib, _) = ribbed_slab(&mut s);
    let before = volume(&mut s);
    let e = s.execute("pattern", &json!({"body": body.0, "faces": rib, "direction": [1, 0, 0], "spacing": 1, "count": 4}));
    assert_eq!(e.unwrap_err().to_string(), REFUSED);
    assert!((volume(&mut s) - before).abs() < 1e-9);
}

#[test]
fn linear_faces_pattern_refusals() {
    let mut s = session();
    let (body, rib, _) = ribbed_slab(&mut s);
    s.execute("primitive", &json!({"kind": "box", "at": [100, 0, 0], "length": 10, "width": 10, "height": 10})).unwrap();
    let other = s.doc.bodies[1].id;
    s.selection = vec![Pick::Face { body, face: rib[0] }, Pick::Face { body: other, face: 0 }];
    let e = s.execute("pattern", &row()).unwrap_err().to_string();
    assert!(e.contains("pick faces of one body"), "{e}");
    let e = s.execute("pattern", &row_with(json!({"body": body.0, "faces": rib, "result": "union"}))).unwrap_err().to_string();
    assert!(e.contains("Result applies to bodies"), "{e}");
    let e = s.execute("pattern", &row_with(json!({"items": [other.0], "body": body.0, "faces": rib}))).unwrap_err().to_string();
    assert!(e.contains("pattern bodies or faces, not both"), "{e}");
    assert!(s.execute("pattern", &row_with(json!({"body": body.0, "faces": [999]}))).is_err());
    let e = s.execute("pattern", &row_with(json!({"faces": rib}))).unwrap_err().to_string();
    assert!(e.contains("faces needs body"), "{e}");
}

#[test]
fn the_linear_pattern_command_describes_bodies_and_faces() {
    let spec = crate::cmd::find("pattern").unwrap();
    assert!(spec.help.contains("bodies or faces"), "{}", spec.help);
    for key in ["\"body\"", "\"faces\""] {
        assert!(spec.params.contains(key), "{key} in {}", spec.params);
    }
}

/// A 10 mm tall box on the ground between two corners; its body.
fn slab(s: &mut Session, lo: [f64; 2], hi: [f64; 2]) -> u64 {
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": lo, "opposite": hi})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
    s.doc.bodies.last().unwrap().id.0
}

fn vol(s: &Session, id: u64) -> f64 {
    s.kernel.mass_props(&s.doc.body(shapecraft_doc::ItemId(id)).unwrap().shape).unwrap().volume
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Three 20 × 20 posts at +X, +Y and −X and a 4 × 4 block standing 2 mm into the first: four copies about Z put
/// one into the second post, one into the third and one on nothing. (session, [a, b, c, block])
fn posts() -> (Session, [u64; 4]) {
    let mut s = session();
    let a = slab(&mut s, [10.0, -10.0], [30.0, 10.0]);
    let b = slab(&mut s, [-10.0, 10.0], [10.0, 30.0]);
    let c = slab(&mut s, [-30.0, -10.0], [-10.0, 10.0]);
    let block = slab(&mut s, [28.0, -2.0], [32.0, 2.0]);
    (s, [a, b, c, block])
}

fn ring_of(block: u64, result: &str) -> serde_json::Value {
    json!({"items": [block], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4, "result": result})
}

#[test]
fn a_combining_circular_pattern_works_on_the_bodies_its_copies_land_on() {
    let (mut s, [a, b, c, block]) = posts();
    let out = s.execute("pattern_circular", &ring_of(block, "subtract")).unwrap().value;
    assert!(near(vol(&s, b), 3920.0) && near(vol(&s, c), 3920.0), "{} {}", vol(&s, b), vol(&s, c));
    assert!(near(vol(&s, a), 4000.0) && near(vol(&s, block), 160.0));
    assert_eq!(s.doc.bodies.len(), 4);
    assert_eq!(out["targets"], json!([b, c]));
    assert_eq!(out["bodies"], json!([]));
    // Fewer copies: the bodies are found again.
    s.execute("edit_step", &json!({"step": s.doc.history.len() - 1, "params": {"count": 2}})).unwrap();
    assert!(near(vol(&s, b), 4000.0) && near(vol(&s, c), 3920.0), "{} {}", vol(&s, b), vol(&s, c));

    let (mut s, [a, b, c, block]) = posts();
    s.execute("pattern_circular", &ring_of(block, "union")).unwrap();
    assert!(near(vol(&s, b), 4080.0) && near(vol(&s, c), 4080.0), "{} {}", vol(&s, b), vol(&s, c));
    assert!(near(vol(&s, a), 4000.0) && near(vol(&s, block), 160.0));

    let (mut s, [a, b, c, block]) = posts();
    s.execute("pattern_circular", &ring_of(block, "intersect")).unwrap();
    assert!(near(vol(&s, b), 80.0) && near(vol(&s, c), 80.0), "{} {}", vol(&s, b), vol(&s, c));
    assert!(near(vol(&s, a), 4000.0));
}

#[test]
fn a_body_reached_by_several_copies_meets_them_all_at_once() {
    for (result, expected) in [("intersect", 240.0), ("union", 36240.0)] {
        let mut s = session();
        let plate = slab(&mut s, [-30.0, -30.0], [30.0, 30.0]);
        let block = slab(&mut s, [28.0, -2.0], [32.0, 2.0]);
        s.execute("pattern_circular", &ring_of(block, result)).unwrap();
        assert!(near(vol(&s, plate), expected), "{result}: {}", vol(&s, plate));
        assert!(near(vol(&s, block), 160.0));
    }
}

#[test]
fn a_circular_pattern_takes_the_bodies_named_in_from() {
    let with_from = |block: u64, from: serde_json::Value| {
        let mut v = ring_of(block, "subtract");
        v["from"] = from;
        v
    };
    let (mut s, [_, b, c, block]) = posts();
    let out = s.execute("pattern_circular", &with_from(block, json!([b]))).unwrap().value;
    assert!(near(vol(&s, b), 3920.0) && near(vol(&s, c), 4000.0), "{} {}", vol(&s, b), vol(&s, c));
    assert_eq!(out["targets"], json!([b]));

    // Naming only a body no copy reaches is refused: nothing would change.
    let (mut s, [a, b, c, block]) = posts();
    let e = s.execute("pattern_circular", &with_from(block, json!([a]))).unwrap_err().to_string();
    assert!(e.contains("don't touch"), "{e}");
    assert!(near(vol(&s, a), 4000.0) && near(vol(&s, b), 4000.0) && near(vol(&s, c), 4000.0));

    for bad in [json!([9999]), json!([]), json!("b")] {
        assert!(s.execute("pattern_circular", &with_from(block, bad.clone())).is_err(), "{bad}");
        assert!(near(vol(&s, a), 4000.0) && near(vol(&s, b), 4000.0) && near(vol(&s, c), 4000.0));
    }

    let mut s = session();
    let (body, rib, _) = ribbed_cylinder(&mut s);
    let faces = json!({"body": body.0, "faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6, "from": [body.0]});
    let e = s.execute("pattern_circular", &faces).unwrap_err().to_string();
    assert!(e.contains("Result applies to bodies"), "{e}");
}

#[test]
fn a_pattern_touching_nothing_combines_with_its_original() {
    let mut s = session();
    let block = slab(&mut s, [28.0, -2.0], [32.0, 2.0]);
    let out = s.execute("pattern_circular", &ring_of(block, "union")).unwrap().value;
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(near(vol(&s, block), 640.0), "{}", vol(&s, block));
    assert_eq!(out["targets"], json!([block]));
}

/// Naming the patterned body itself is the same as naming nothing when nothing else is touched: it takes its own
/// copies.
#[test]
fn a_patterned_body_named_in_from_takes_its_own_copies() {
    let mut s = session();
    let block = slab(&mut s, [28.0, -2.0], [32.0, 2.0]);
    let mut ring = ring_of(block, "union");
    ring["from"] = json!([block]);
    let out = s.execute("pattern_circular", &ring).unwrap().value;
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(near(vol(&s, block), 640.0), "{}", vol(&s, block));
    assert_eq!(out["targets"], json!([block]));
}

/// A 4 × 4 block at the origin and three slabs: copies 15 mm apart along X poke 2 mm into `b` (x 10..15) and `c`
/// (x 25..30); `a` stands off to +Y where no copy goes. (session, [a, b, c, block])
fn lane() -> (Session, [u64; 4]) {
    let mut s = session();
    let a = slab(&mut s, [-10.0, 20.0], [10.0, 40.0]);
    let b = slab(&mut s, [10.0, -10.0], [15.0, 10.0]);
    let c = slab(&mut s, [25.0, -10.0], [30.0, 10.0]);
    let block = slab(&mut s, [-2.0, -2.0], [2.0, 2.0]);
    (s, [a, b, c, block])
}

fn row_of(block: u64, result: &str) -> serde_json::Value {
    json!({"items": [block], "direction": [1, 0, 0], "spacing": 15, "count": 3, "result": result})
}

#[test]
fn a_combining_linear_pattern_works_on_the_bodies_its_copies_land_on() {
    let (mut s, [a, b, c, block]) = lane();
    let out = s.execute("pattern", &row_of(block, "subtract")).unwrap().value;
    assert!(near(vol(&s, b), 920.0) && near(vol(&s, c), 920.0), "{} {}", vol(&s, b), vol(&s, c));
    assert!(near(vol(&s, a), 4000.0) && near(vol(&s, block), 160.0));
    assert_eq!(s.doc.bodies.len(), 4);
    assert_eq!(out["targets"], json!([b, c]));
    assert_eq!(out["bodies"], json!([]));
    // Fewer copies: the bodies are found again.
    s.execute("edit_step", &json!({"step": s.doc.history.len() - 1, "params": {"count": 2}})).unwrap();
    assert!(near(vol(&s, b), 920.0) && near(vol(&s, c), 1000.0), "{} {}", vol(&s, b), vol(&s, c));

    let (mut s, [a, b, c, block]) = lane();
    s.execute("pattern", &row_of(block, "union")).unwrap();
    assert!(near(vol(&s, b), 1080.0) && near(vol(&s, c), 1080.0), "{} {}", vol(&s, b), vol(&s, c));
    assert!(near(vol(&s, a), 4000.0) && near(vol(&s, block), 160.0));

    let (mut s, [a, b, c, block]) = lane();
    s.execute("pattern", &row_of(block, "intersect")).unwrap();
    assert!(near(vol(&s, b), 80.0) && near(vol(&s, c), 80.0), "{} {}", vol(&s, b), vol(&s, c));
    assert!(near(vol(&s, a), 4000.0));
}

#[test]
fn a_linear_pattern_takes_the_bodies_named_in_from() {
    let with_from = |block: u64, from: serde_json::Value| {
        let mut v = row_of(block, "subtract");
        v["from"] = from;
        v
    };
    let (mut s, [_, b, c, block]) = lane();
    let out = s.execute("pattern", &with_from(block, json!([b]))).unwrap().value;
    assert!(near(vol(&s, b), 920.0) && near(vol(&s, c), 1000.0), "{} {}", vol(&s, b), vol(&s, c));
    assert_eq!(out["targets"], json!([b]));

    // Naming only a body no copy reaches is refused: nothing would change.
    let (mut s, [a, b, c, block]) = lane();
    let e = s.execute("pattern", &with_from(block, json!([a]))).unwrap_err().to_string();
    assert!(e.contains("don't touch"), "{e}");
    for bad in [json!([9999]), json!([]), json!("b")] {
        assert!(s.execute("pattern", &with_from(block, bad.clone())).is_err(), "{bad}");
    }
    assert!(near(vol(&s, a), 4000.0) && near(vol(&s, b), 1000.0) && near(vol(&s, c), 1000.0));
}

#[test]
fn a_linear_patterns_distance_type_is_checked() {
    for (kind, ok) in [("spacing", true), ("total", true), ("sideways", false)] {
        let (mut s, [.., block]) = lane();
        let mut p = row_of(block, "new");
        p["distance_type"] = json!(kind);
        assert_eq!(s.execute("pattern", &p).is_ok(), ok, "{kind}");
    }
}

/// A 2 × 2 × 2 cube with a corner on the origin, so its middle is (1, 1, 1); its body.
fn cube_2(s: &mut Session) -> u64 {
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [2, 2]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 2})).unwrap();
    s.doc.bodies[0].id.0
}

/// The middle of every body's bounds.
fn centres(s: &Session) -> Vec<glam::DVec3> {
    s.doc.bodies.iter().map(|b| bounds_of(s, b.id.0)).map(|(lo, hi)| (lo + hi) / 2.0).collect()
}

fn has_centre(s: &Session, at: [f64; 3]) -> bool {
    centres(s).iter().any(|c| c.distance(glam::DVec3::from_array(at)) < 1e-6)
}

/// Three directions for X, Y and Z, each as (distance, count).
fn grid(x: (f64, u32), y: (f64, u32), z: (f64, u32)) -> serde_json::Value {
    json!([{"distance": x.0, "count": x.1}, {"distance": y.0, "count": y.1}, {"distance": z.0, "count": z.1}])
}

#[test]
fn a_grid_pattern_places_every_cell() {
    let mut s = session();
    let cube = cube_2(&mut s);
    let dirs = grid((5.0, 3), (6.0, 2), (7.0, 2));
    s.execute("pattern", &json!({"items": [cube], "directions": dirs, "pivot": [1, 1, 1]})).unwrap();
    assert_eq!(s.doc.bodies.len(), 12);
    for (a, b, c) in [(0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 1, 0), (0, 0, 1), (2, 1, 0), (2, 1, 1)] {
        let at = [1.0 + 5.0 * f64::from(a), 1.0 + 6.0 * f64::from(b), 1.0 + 7.0 * f64::from(c)];
        assert!(has_centre(&s, at), "{at:?} in {:?}", centres(&s));
    }
}

#[test]
fn a_grid_direction_takes_expressions() {
    let mut s = session();
    let cube = cube_2(&mut s);
    let dirs = json!([{"distance": "2 + 3", "count": "1 + 2"}, {"distance": 0, "count": 1}, {"distance": 0, "count": 1}]);
    s.execute("pattern", &json!({"items": [cube], "directions": dirs})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    assert!(has_centre(&s, [11.0, 1.0, 1.0]), "{:?}", centres(&s));
}

#[test]
fn a_total_direction_spreads_its_span() {
    let mut s = session();
    let cube = cube_2(&mut s);
    let dirs = json!([{"distance": 10, "count": 3, "distance_type": "total"}, {"distance": 0, "count": 1}, {"distance": 0, "count": 1}]);
    s.execute("pattern", &json!({"items": [cube], "directions": dirs})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    assert!(has_centre(&s, [6.0, 1.0, 1.0]) && has_centre(&s, [11.0, 1.0, 1.0]), "{:?}", centres(&s));
}

#[test]
fn a_negative_distance_runs_the_other_way() {
    let mut s = session();
    let cube = cube_2(&mut s);
    s.execute("pattern", &json!({"items": [cube], "directions": grid((0.0, 1), (-6.0, 2), (0.0, 1))})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert!(has_centre(&s, [1.0, -5.0, 1.0]), "{:?}", centres(&s));
    s.execute("undo", &json!({})).unwrap();
    let dirs = json!([{"distance": -10, "count": 3, "distance_type": "total"}, {"distance": 0, "count": 1}, {"distance": 0, "count": 1}]);
    s.execute("pattern", &json!({"items": [cube], "directions": dirs})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    assert!(has_centre(&s, [-4.0, 1.0, 1.0]) && has_centre(&s, [-9.0, 1.0, 1.0]), "{:?}", centres(&s));
}

#[test]
fn a_grid_count_a_hair_off_a_whole_number_is_that_number() {
    let mut s = session();
    let cube = cube_2(&mut s);
    let one = json!({"distance": 0, "count": 1});
    let dirs = json!([{"distance": 5, "count": "(0.1 + 0.2) * 10"}, one, one]);
    s.execute("pattern", &json!({"items": [cube], "directions": dirs})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    assert!(has_centre(&s, [6.0, 1.0, 1.0]) && has_centre(&s, [11.0, 1.0, 1.0]), "{:?}", centres(&s));
}

#[test]
fn a_grid_direction_with_no_distance_adds_nothing() {
    let mut s = session();
    let cube = cube_2(&mut s);
    s.execute("pattern", &json!({"items": [cube], "directions": grid((5.0, 3), (0.0, 4), (0.0, 1))})).unwrap();
    assert_eq!(s.doc.bodies.len(), 3);
    assert!(has_centre(&s, [6.0, 1.0, 1.0]) && has_centre(&s, [11.0, 1.0, 1.0]), "{:?}", centres(&s));
    // Its quantity doesn't count toward the most a pattern makes.
    let mut s = session();
    let cube = cube_2(&mut s);
    s.execute("pattern", &json!({"items": [cube], "directions": grid((5.0, 5), (5.0, 100), (0.0, 500))})).unwrap();
    assert_eq!(s.doc.bodies.len(), 500);
}

#[test]
fn grid_counts_are_checked() {
    let one = json!({"distance": 0, "count": 1});
    let x = |entry: serde_json::Value| json!([entry, one, one]);
    let cases = [
        (grid((5.0, 1), (5.0, 1), (5.0, 1)), Some("more than one copy")),
        (grid((5.0, 3), (5.0, 167), (0.0, 1)), Some("the pattern makes 501 copies; at most 500")),
        (grid((5.0, 0), (5.0, 2), (0.0, 1)), Some("each direction's quantity must be 1 to 500")),
        (grid((5.0, 501), (0.0, 1), (0.0, 1)), Some("each direction's quantity must be 1 to 500")),
        (x(json!({"distance": 5, "count": 2.5})), Some("each direction's quantity must be 1 to 500")),
        (x(json!({"distance": 5, "count": -2})), Some("each direction's quantity must be 1 to 500")),
        (grid((0.0, 2), (0.0, 1), (0.0, 1)), Some("more than one copy")),
        (x(json!({"distance": f64::NAN, "count": 2})), Some("'distance'")),
        (x(json!({"distance": "1 / 0", "count": 2})), Some("'distance'")),
        (x(json!({"count": 2})), Some("'distance'")),
        (x(json!({"distance": 5, "count": 2, "distance_type": "sideways"})), Some("distance_type is spacing or total")),
        (
            json!([{"distance": 5, "count": 2}, one, {"distance": 0, "count": 1, "distance_type": "sideways"}]),
            Some("distance_type is spacing or total"),
        ),
        (json!([{"distance": 5, "count": 2}]), Some("directions")),
        (json!("x"), Some("directions")),
        (x(json!(7)), Some("'count'")),
        (grid((5.0, 5), (5.0, 10), (5.0, 10)), None),
    ];
    for (dirs, refusal) in cases {
        let mut s = session();
        let cube = cube_2(&mut s);
        let out = s.execute("pattern", &json!({"items": [cube], "directions": dirs}));
        match refusal {
            Some(text) => {
                let e = out.err().map(|e| e.to_string()).unwrap_or_default();
                assert!(e.contains(text), "{dirs}: {e:?} lacks {text:?}");
                assert_eq!(s.doc.bodies.len(), 1, "{dirs}");
            }
            None => {
                out.unwrap();
                assert_eq!(s.doc.bodies.len(), 500, "{dirs}");
            }
        }
    }
    let mut s = session();
    let cube = cube_2(&mut s);
    let dirs = grid((5.0, 2), (0.0, 1), (0.0, 1));
    for pivot in [json!([f64::NAN, 0, 0]), json!([1, 2]), json!("here")] {
        assert!(s.execute("pattern", &json!({"items": [cube], "directions": dirs, "pivot": pivot})).is_err(), "{pivot}");
    }
    assert_eq!(s.doc.bodies.len(), 1);
}

#[test]
fn the_old_single_direction_form_still_builds() {
    let mut s = session();
    let cube = cube_2(&mut s);
    s.execute("pattern", &json!({"items": [cube], "direction": [1, 0, 0], "spacing": 5, "count": 4, "pivot": [1, 1, 1]})).unwrap();
    assert_eq!(s.doc.bodies.len(), 4);
    assert!(has_centre(&s, [16.0, 1.0, 1.0]), "{:?}", centres(&s));
    s.execute("undo", &json!({})).unwrap();
    // Off the world axes: the gap runs along the direction, whatever its length.
    s.execute("pattern", &json!({"items": [cube], "direction": [3, 4, 0], "spacing": 5, "count": 2})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    assert!(has_centre(&s, [4.0, 5.0, 1.0]), "{:?}", centres(&s));
    for count in [1, 501] {
        assert!(s.execute("pattern", &json!({"items": [cube], "direction": [1, 0, 0], "spacing": 5, "count": count})).is_err());
    }
}

#[test]
fn faces_pattern_on_a_two_by_two_grid() {
    // A 60 × 60 × 10 slab with a 2 × 2 × 3 boss on top near one corner.
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "length": 60, "width": 60, "height": 10})).unwrap();
    let slab = volume(&mut s);
    s.execute("primitive", &json!({"kind": "box", "at": [-20, -20, 10], "length": 2, "width": 2, "height": 3})).unwrap();
    combine(&mut s, "union");
    let boss: Vec<u32> = face_centres(&mut s).into_iter().filter(|(_, c)| c.is_some_and(|c| c.z > 10.5)).map(|f| f.0).collect();
    assert_eq!(boss.len(), 5);
    let body = s.doc.bodies[0].id.0;
    let steps = s.doc.history.len();
    s.execute("pattern", &json!({"body": body, "faces": boss, "directions": grid((10.0, 2), (10.0, 2), (0.0, 1))})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!(close(volume(&mut s), slab + 4.0 * 12.0, slab), "{} vs {}", volume(&mut s), slab + 48.0);
    assert_eq!(s.doc.history.len(), steps + 1);
}

#[test]
fn a_union_grid_merges_every_cell() {
    let mut s = session();
    let cube = cube_2(&mut s);
    let dirs = grid((1.0, 3), (1.0, 3), (0.0, 1));
    s.execute("pattern", &json!({"items": [cube], "directions": dirs, "result": "union"})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    assert!((volume(&mut s) - 4.0 * 4.0 * 2.0).abs() < 1e-6, "{}", volume(&mut s));
}

#[test]
fn the_linear_pattern_command_describes_its_directions() {
    let spec = crate::cmd::find("pattern").unwrap();
    for key in ["\"directions\"", "\"pivot\"", "\"direction\"", "\"spacing\""] {
        assert!(spec.params.contains(key), "{key} in {}", spec.params);
    }
}

/// Non-uniform Scale on a tube's round wall, as observed: the outer wall stretched 1.5 along X turns
/// into an ellipse 60 × 40 while the hole stays round; the hole's wall stretched 1.2 along X turns oval while the
/// outside stays round. The height stays.
#[test]
fn non_uniform_scale_turns_a_round_wall_oval() {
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
    let wall = |s: &Session, r: f64| {
        let b = &s.doc.bodies[0];
        (0..s.kernel.face_count(&b.shape).unwrap())
            .find(|f| {
                s.kernel.face_plane(&b.shape, *f).unwrap().is_none() && s.face_radius(b.id, *f).is_some_and(|fr| (fr - r).abs() < 1e-6)
            })
            .unwrap()
    };
    let mut s = tube();
    let (b, outer) = (s.doc.bodies[0].id, wall(&s, 20.0));
    s.execute("scale", &json!({"body": b.0, "face": outer, "factors": [1.5, 1.0, 1.0], "center": [0, 0, 20]})).unwrap();
    let want = PI * 40.0 * (30.0 * 20.0 - 225.0);
    assert!((volume(&mut s) / want - 1.0).abs() < 1e-4, "{} vs {want}", volume(&mut s));
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.x - 30.0).abs() < 1e-3 && (bb.max.y - 20.0).abs() < 1e-3, "{bb:?}");
    assert!(bb.min.z.abs() < 1e-6 && (bb.max.z - 40.0).abs() < 1e-6, "the height stays: {bb:?}");
    // The stretched wall stays picked (as observed while the step is live).
    let [Pick::Face { body, face }] = s.selection.as_slice() else { panic!("the wall stays picked: {:?}", s.selection) };
    let m = &s.doc.body(*body).unwrap().mesh;
    let far = (m.indices.chunks(3).zip(&m.triangle_faces))
        .filter(|(_, f)| **f == *face)
        .flat_map(|(t, _)| t.iter().map(|i| f64::from(m.positions[*i as usize][0])))
        .fold(0.0f64, f64::max);
    assert!((far - 30.0).abs() < 1e-2, "the outer wall reaches x 30: {far}");

    let mut s = tube();
    let (b, inner) = (s.doc.bodies[0].id, wall(&s, 15.0));
    s.execute("scale", &json!({"body": b.0, "face": inner, "factors": [1.2, 1.0, 1.0], "center": [0, 0, 20]})).unwrap();
    let want = PI * 40.0 * (400.0 - 18.0 * 15.0);
    assert!((volume(&mut s) / want - 1.0).abs() < 1e-4, "{} vs {want}", volume(&mut s));
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.x - 20.0).abs() < 1e-3 && (bb.max.z - 40.0).abs() < 1e-6, "{bb:?}");
}

/// A tube's top ring scaled on its own (as observed): both rims grow about the ring's middle and both
/// walls slope to follow; along X only, the ring turns oval and the walls follow it. The ring stays picked.
#[test]
fn a_tubes_top_ring_scales() {
    use std::f64::consts::PI;
    for (f, want) in [
        ([1.2, 1.2, 1.2], PI * 40.0 / 3.0 * (400.0 + 480.0 + 576.0) - PI * 40.0 / 3.0 * (225.0 + 270.0 + 324.0)),
        ([1.0, 1.0, 1.0], PI * 40.0 * (400.0 - 225.0)),
    ] {
        let mut s = session();
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 40})).unwrap();
        s.execute(
            "primitive",
            &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 30, "height": 40, "result": "subtract", "from": [1]}),
        )
        .unwrap();
        let b = s.doc.bodies[0].id;
        let shape = s.doc.bodies[0].shape.clone();
        let top = (0..s.kernel.face_count(&shape).unwrap())
            .find(|f| s.kernel.face_plane(&shape, *f).unwrap().is_some_and(|pl| pl.origin.z > 39.0))
            .unwrap();
        s.execute("scale", &json!({"body": b.0, "face": top, "factors": f})).unwrap();
        assert!((volume(&mut s) / want - 1.0).abs() < 1e-4, "{f:?}: {} vs {want}", volume(&mut s));
        assert!(matches!(s.selection.as_slice(), [Pick::Face { .. }]), "the ring stays picked: {:?}", s.selection);
    }
    // Along X: the top turns oval (48 across X, 40 across Y), the bottom stays round.
    let mut s = session();
    s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 40})).unwrap();
    s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 30, "height": 40, "result": "subtract", "from": [1]}))
        .unwrap();
    let b = s.doc.bodies[0].id;
    let shape = s.doc.bodies[0].shape.clone();
    let top = (0..s.kernel.face_count(&shape).unwrap())
        .find(|f| s.kernel.face_plane(&shape, *f).unwrap().is_some_and(|pl| pl.origin.z > 39.0))
        .unwrap();
    s.execute("scale", &json!({"body": b.0, "face": top, "factors": [1.2, 1.0, 1.0]})).unwrap();
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.x - 24.0).abs() < 1e-2 && (bb.max.y - 20.0).abs() < 1e-2 && (bb.max.z - 40.0).abs() < 1e-6, "{bb:?}");
}

/// Non-uniform Scale along a tube wall's own axis (as observed: Z 1.5 on a standing tube's wall): the tube grows
/// 1.5 times as tall about the wall's middle, the hole with it; 0.5 makes it half as tall. As wide as before.
#[test]
fn a_round_wall_stretches_along_its_axis() {
    use std::f64::consts::PI;
    for (fz, lo, hi) in [(1.5, -10.0, 50.0), (0.5, 10.0, 30.0)] {
        let mut s = session();
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 40})).unwrap();
        s.execute(
            "primitive",
            &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 30, "height": 40, "result": "subtract", "from": [1]}),
        )
        .unwrap();
        let b = s.doc.bodies[0].id;
        let shape = s.doc.bodies[0].shape.clone();
        let wall = (0..s.kernel.face_count(&shape).unwrap())
            .find(|f| s.kernel.face_plane(&shape, *f).unwrap().is_none() && s.face_radius(b, *f).is_some_and(|r| (r - 20.0).abs() < 1e-6))
            .unwrap();
        s.execute("scale", &json!({"body": b.0, "face": wall, "factors": [1.0, 1.0, fz]})).unwrap();
        let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
        assert!((bb.min.z - lo).abs() < 1e-3 && (bb.max.z - hi).abs() < 1e-3 && (bb.max.x - 20.0).abs() < 1e-3, "{fz}: {bb:?}");
        let want = PI * (hi - lo) * (400.0 - 225.0);
        assert!((volume(&mut s) / want - 1.0).abs() < 1e-4, "{fz}: {} vs {want}", volume(&mut s));
        assert!(matches!(s.selection.as_slice(), [Pick::Face { .. }]), "the wall stays picked: {:?}", s.selection);
    }
}

/// Three 10 mm blocks at x = 0, 30, 60: their ids, the top face of the middle one and a vertical edge of the last.
fn three_blocks() -> (Session, [u64; 3], u32, u32) {
    let mut s = session();
    let mut ids = [0u64; 3];
    for (i, x) in [0.0, 30.0, 60.0].into_iter().enumerate() {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10.0, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
        ids[i] = s.doc.bodies.last().unwrap().id.0;
    }
    let top = {
        let b = s.doc.body(shapecraft_doc::ItemId(ids[1])).unwrap();
        let n = s.kernel.face_count(&b.shape).unwrap();
        (0..n).find(|&f| s.kernel.face_plane(&b.shape, f).unwrap().is_some_and(|p| p.normal.z > 0.99)).unwrap()
    };
    let edge = {
        let m = &s.doc.body(shapecraft_doc::ItemId(ids[2])).unwrap().mesh;
        m.edges
            .iter()
            .zip(&m.edge_ids)
            .find(|(l, _)| l.iter().all(|p| (p[0] - 60.0).abs() < 1e-6 && (p[1] - 10.0).abs() < 1e-6))
            .map(|(_, e)| *e)
            .unwrap()
    };
    (s, ids, top, edge)
}

fn box_and_volume(s: &mut Session, id: u64) -> (Vec<f64>, Vec<f64>, f64) {
    let v = s.execute("inspect", &json!({})).unwrap().value;
    let b = v["bodies"].as_array().unwrap().iter().find(|b| b["id"].as_u64() == Some(id)).unwrap().clone();
    let get = |k: &str| (0..3).map(|i| b["bounds"][k][i].as_f64().unwrap()).collect::<Vec<f64>>();
    (get("min"), get("max"), b["volume_mm3"].as_f64().unwrap())
}

fn assert_same_body(a: &mut Session, b: &mut Session, id: u64, tol: f64) {
    let (x, y) = (box_and_volume(a, id), box_and_volume(b, id));
    for i in 0..3 {
        assert!((x.0[i] - y.0[i]).abs() < tol && (x.1[i] - y.1[i]).abs() < tol, "{x:?} vs {y:?}");
    }
    assert!((x.2 - y.2).abs() < tol, "{x:?} vs {y:?}");
}

const Z_AXIS: [f64; 3] = [0.0, 0.0, 1.0];

#[test]
fn rotate_turns_faces_like_move_faces() {
    let (mut s, ids, top, _) = three_blocks();
    let (mut twin, ..) = three_blocks();
    s.execute("rotate", &json!({"faces": [{"body": ids[1], "faces": [top]}], "origin": [30, 0, 10], "axis": [0, 1, 0], "angle": -20}))
        .unwrap();
    twin.execute("move_faces", &json!({"body": ids[1], "faces": [top], "origin": [30, 0, 10], "axis": [0, 1, 0], "angle": -20})).unwrap();
    assert_same_body(&mut s, &mut twin, ids[1], 1e-6);
    assert!(box_and_volume(&mut s, ids[1]).1[2] > 10.0 + 1e-6, "the top tilted");
}

#[test]
fn rotate_copies_a_holes_wall_like_move_faces() {
    // A flat plate's faces can't be copied alone; a through hole's wall can: a second hole is cut.
    let make = || {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 40]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
        let body = s.doc.bodies[0].id;
        let top = (0..s.kernel.face_count(&s.doc.bodies[0].shape).unwrap())
            .find(|&f| s.kernel.face_plane(&s.doc.bodies[0].shape, f).unwrap().is_some_and(|p| p.normal.z > 0.99))
            .unwrap();
        s.execute("sketch", &json!({"body": body.0, "face": top})).unwrap();
        s.execute("circle", &json!({"center": [10, 0], "radius": 4})).unwrap();
        let sk = s.active_sketch.unwrap();
        let inner = s.doc.sketch(sk).unwrap().regions().iter().min_by(|a, b| a.area.total_cmp(&b.area)).map(|r| r.index).unwrap();
        s.execute("extrude", &json!({"sketch": sk.0, "region": inner, "distance": -10})).unwrap();
        let wall = (0..s.kernel.face_count(&s.doc.bodies[0].shape).unwrap())
            .find(|&f| s.kernel.face_plane(&s.doc.bodies[0].shape, f).unwrap().is_none())
            .unwrap();
        (s, body.0, wall)
    };
    let (mut s, body, wall) = make();
    let (mut twin, ..) = make();
    let before = box_and_volume(&mut s, body).2;
    s.execute(
        "rotate",
        &json!({"faces": [{"body": body, "faces": [wall]}], "origin": [20, 20, 0], "axis": Z_AXIS, "angle": 90, "copy": true}),
    )
    .unwrap();
    twin.execute("move_faces", &json!({"body": body, "faces": [wall], "origin": [20, 20, 0], "axis": Z_AXIS, "angle": 90, "copy": true}))
        .unwrap();
    assert_same_body(&mut s, &mut twin, body, 1e-6);
    assert!(box_and_volume(&mut s, body).2 < before - 1.0, "a second hole is cut");
}

#[test]
fn rotate_turns_an_edge_like_move_edge() {
    let (mut s, ids, _, e) = three_blocks();
    let (mut twin, ..) = three_blocks();
    s.execute("rotate", &json!({"edges": [{"body": ids[2], "edge": e}], "origin": [0, 0, 0], "axis": Z_AXIS, "angle": 10})).unwrap();
    twin.execute("move_edge", &json!({"body": ids[2], "edge": e, "origin": [0, 0, 0], "axis": Z_AXIS, "angle": 10})).unwrap();
    assert_same_body(&mut s, &mut twin, ids[2], 1e-6);
    assert!(box_and_volume(&mut s, ids[2]).0 != vec![60.0, 0.0, 0.0], "the body changed");
}

#[test]
fn a_body_a_face_and_an_edge_turn_as_one_step() {
    let (mut s, ids, top, e) = three_blocks();
    let before: Vec<_> = ids.iter().map(|&i| box_and_volume(&mut s, i)).collect();
    let steps = s.doc.history.len();
    s.execute(
        "rotate",
        &json!({"items": [ids[0]], "faces": [{"body": ids[1], "faces": [top]}], "edges": [{"body": ids[2], "edge": e}],
                "origin": [0, 0, 10], "axis": [0, 1, 0], "angle": 15, "tool": "rotate"}),
    )
    .unwrap();
    assert_eq!(s.doc.history.len(), steps + 1);
    for (i, &id) in ids.iter().enumerate() {
        assert!(box_and_volume(&mut s, id).1 != before[i].1, "body {i} changed");
    }
    // The whole body, then the re-picked faces.
    assert!(matches!(s.selection.first(), Some(Pick::Body { .. })) || s.selection.iter().any(|p| matches!(p, Pick::Face { .. })));
    s.execute("undo", &json!({})).unwrap();
    for (i, &id) in ids.iter().enumerate() {
        let after = box_and_volume(&mut s, id);
        for k in 0..3 {
            assert!((after.0[k] - before[i].0[k]).abs() < 1e-9 && (after.1[k] - before[i].1[k]).abs() < 1e-9);
        }
    }
}

#[test]
fn a_face_of_a_body_turned_whole_is_ignored() {
    let (mut s, ids, ..) = three_blocks();
    let (mut twin, ..) = three_blocks();
    s.execute(
        "rotate",
        &json!({"items": [ids[0]], "faces": [{"body": ids[0], "faces": [0]}], "origin": [0, 0, 0], "axis": Z_AXIS, "angle": 30}),
    )
    .unwrap();
    twin.execute("rotate", &json!({"items": [ids[0]], "origin": [0, 0, 0], "axis": Z_AXIS, "angle": 30})).unwrap();
    assert_same_body(&mut s, &mut twin, ids[0], 1e-9);
}

#[test]
fn a_mixed_turn_that_fails_changes_nothing() {
    let (mut s, ids, top, e) = three_blocks();
    let at = json!({"origin": [0, 0, 0], "axis": Z_AXIS, "angle": 30});
    let cases = [
        json!({"items": [ids[0]], "edges": [{"body": ids[2], "edge": e}], "copy": true}),
        json!({"items": [ids[0]], "faces": [{"body": ids[1], "faces": [999]}]}),
        json!({"items": [ids[0]], "edges": [{"body": ids[2], "edge": 999}]}),
        json!({"faces": [{"body": ids[1], "faces": [top]}], "edges": [{"body": ids[1], "edge": e}]}),
        json!({"items": [ids[0]], "faces": [{"body": 9999, "faces": [0]}]}),
        json!({"items": [ids[0]], "faces": [{"body": ids[1], "faces": [top]}], "origin": [0, 0, 0], "axis": [0, 0, 0], "angle": 30}),
        json!({"items": [ids[0]], "faces": [{"body": ids[1]}]}),
    ];
    let steps = s.doc.history.len();
    let a = box_and_volume(&mut s, ids[0]);
    for mut c in cases {
        for (k, v) in at.as_object().unwrap() {
            c.as_object_mut().unwrap().entry(k.clone()).or_insert(v.clone());
        }
        assert!(s.execute("rotate", &c).is_err(), "{c}");
        assert_eq!(s.doc.history.len(), steps, "{c}");
        assert_eq!(box_and_volume(&mut s, ids[0]).1, a.1, "{c}");
    }
}

#[test]
fn a_bodys_face_entries_turn_together_and_its_edges_one_at_a_time() {
    // Two entries for one body (naming the same face twice) turn as the one merged entry.
    let (mut s, ids, ..) = three_blocks();
    let n = s.kernel.face_count(&s.doc.body(shapecraft_doc::ItemId(ids[1])).unwrap().shape).unwrap();
    let (mut twin, ..) = three_blocks();
    let at = json!({"origin": [30, 0, 10], "axis": [0, 1, 0], "angle": -20});
    let top = {
        let b = s.doc.body(shapecraft_doc::ItemId(ids[1])).unwrap();
        (0..n).find(|&f| s.kernel.face_plane(&b.shape, f).unwrap().is_some_and(|p| p.normal.z > 0.99)).unwrap()
    };
    let mut split = at.clone();
    split["faces"] = json!([{"body": ids[1], "faces": [top]}, {"body": ids[1], "faces": [top]}]);
    let mut merged = at.clone();
    merged["faces"] = json!([{"body": ids[1], "faces": [top]}]);
    s.execute("rotate", &split).unwrap();
    twin.execute("rotate", &merged).unwrap();
    assert_same_body(&mut s, &mut twin, ids[1], 1e-9);
    // Two edges of one body: refused, nothing changes.
    let (mut s, ids, _, e) = three_blocks();
    let other = {
        let m = &s.doc.body(shapecraft_doc::ItemId(ids[2])).unwrap().mesh;
        m.edge_ids.iter().copied().find(|x| *x != e).unwrap()
    };
    let (steps, before) = (s.doc.history.len(), box_and_volume(&mut s, ids[2]));
    for second in [other, e] {
        let r = s.execute(
            "rotate",
            &json!({"edges": [{"body": ids[2], "edge": e}, {"body": ids[2], "edge": second}], "origin": [0, 0, 0], "axis": Z_AXIS, "angle": 10}),
        );
        assert!(r.is_err());
        assert_eq!(s.doc.history.len(), steps);
        assert_eq!(box_and_volume(&mut s, ids[2]), before);
    }
}

#[test]
fn rotate_with_faces_turns_the_faces_while_sketch_curves_are_selected() {
    let (mut s, ids, top, _) = three_blocks();
    let (mut twin, ..) = three_blocks();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [100, 0], "b": [100, 20]})).unwrap();
    let sk = s.active_sketch.unwrap();
    let line = s.doc.sketch(sk).unwrap().entities[0].outline();
    s.selection = vec![Pick::SketchEntity { sketch: sk, entity: 0 }];
    let at = json!({"faces": [{"body": ids[1], "faces": [top]}], "origin": [30, 0, 10], "axis": [0, 1, 0], "angle": -20});
    s.execute("rotate", &at).unwrap();
    twin.execute("rotate", &at).unwrap();
    assert_same_body(&mut s, &mut twin, ids[1], 1e-6);
    assert_eq!(s.doc.sketch(sk).unwrap().entities[0].outline(), line, "the sketch line stays put");
}

#[test]
fn a_turn_refused_at_run_time_leaves_the_listed_bodies_alone() {
    // A flat top turned about the vertical axis can't be turned on its own.
    let (mut s, ids, top, _) = three_blocks();
    let steps = s.doc.history.len();
    let a = box_and_volume(&mut s, ids[0]);
    let r = s.execute(
        "rotate",
        &json!({"items": [ids[0]], "faces": [{"body": ids[1], "faces": [top]}], "origin": [0, 0, 0], "axis": Z_AXIS, "angle": 30}),
    );
    assert!(r.is_err());
    assert_eq!(s.doc.history.len(), steps);
    assert_eq!(box_and_volume(&mut s, ids[0]), a);
}

const HOLE: f64 = std::f64::consts::PI * 16.0 * 10.0;

/// Adds a 40×40×10 block with its corner at (x, y) and a radius 4 hole through it centered at (x + 10, y + 20), cut
/// 20 deep. Its id and the hole's wall.
pub(super) fn add_holed_plate(s: &mut Session, x: f64, y: f64) -> (u64, u32) {
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [x, y], "opposite": [x + 40.0, y + 40.0]})).unwrap();
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
    let body = s.doc.bodies.last().unwrap().id;
    let top = faces_where(s, body.0, |lo, _| lo.z > 9.9)[0];
    s.execute("sketch", &json!({"body": body.0, "face": top})).unwrap();
    s.execute("circle", &json!({"center": [-10, 0], "radius": 4})).unwrap();
    let sk = s.active_sketch.unwrap();
    let inner = s.doc.sketch(sk).unwrap().regions().iter().min_by(|a, b| a.area.total_cmp(&b.area)).map(|r| r.index).unwrap();
    s.execute("extrude", &json!({"sketch": sk.0, "region": inner, "distance": -20})).unwrap();
    let holes = holes_at(s, body.0);
    assert!(holes.len() == 1 && (holes[0] - (x + 10.0)).abs() < 1e-3, "{holes:?}");
    let shape = &s.doc.body(body).unwrap().shape;
    let wall = (0..s.kernel.face_count(shape).unwrap()).find(|&f| s.kernel.face_plane(shape, f).unwrap().is_none()).unwrap();
    (body.0, wall)
}

pub(super) fn holed_plate() -> (Session, u64, u32) {
    let mut s = session();
    let (body, wall) = add_holed_plate(&mut s, 0.0, 0.0);
    (s, body, wall)
}

/// The same 40×40×10 block without the hole and with a 6×6×5 boss at x 7..13 on its top: its id and the boss's faces.
pub(super) fn bossed_plate() -> (Session, u64, Vec<u32>) {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [20, 20, 0], "length": 40, "width": 40, "height": 10})).unwrap();
    let body = s.doc.bodies[0].id.0;
    s.execute(
        "primitive",
        &json!({"kind": "box", "at": [10, 20, 10], "length": 6, "width": 6, "height": 5, "result": "union", "from": [body]}),
    )
    .unwrap();
    let boss = faces_where(&s, body, |lo, hi| lo.x > 6.9 && hi.x < 13.1 && lo.z > 9.9);
    assert_eq!((s.doc.bodies.len(), boss.len()), (1, 5));
    (s, body, boss)
}

/// The faces of a body whose bounding box satisfies `f` (lowest corner, highest corner).
pub(super) fn faces_where(s: &Session, body: u64, f: impl Fn(glam::DVec3, glam::DVec3) -> bool) -> Vec<u32> {
    let shape = &s.doc.body(shapecraft_doc::ItemId(body)).unwrap().shape;
    (0..s.kernel.face_count(shape).unwrap())
        .filter(|&n| {
            let b = s.kernel.bounds(&s.kernel.face(shape, n).unwrap()).unwrap();
            f(b.min, b.max)
        })
        .collect()
}

/// The x of the middle of each round face, lowest first.
fn holes_at(s: &Session, body: u64) -> Vec<f64> {
    let shape = &s.doc.body(shapecraft_doc::ItemId(body)).unwrap().shape;
    let mut out: Vec<f64> = (0..s.kernel.face_count(shape).unwrap())
        .filter(|&n| s.kernel.face_plane(shape, n).unwrap().is_none())
        .map(|n| {
            let b = s.kernel.bounds(&s.kernel.face(shape, n).unwrap()).unwrap();
            (b.min.x + b.max.x) / 2.0
        })
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// `mirror` params: the given ones across the plane x = `x`.
fn across_x(x: f64, mut params: serde_json::Value) -> serde_json::Value {
    params["origin"] = json!([x, 0, 0]);
    params["normal"] = json!([1, 0, 0]);
    params
}

fn assert_near(got: f64, want: f64) {
    assert!((got - want).abs() < 1e-3, "{got} vs {want}");
}

/// The call is refused and leaves the bodies and History as they were. The refusal's message.
fn assert_mirror_refused(s: &mut Session, params: &serde_json::Value) -> String {
    let (count, steps, before) = (s.doc.bodies.len(), s.doc.history.len(), volume(s));
    let result = s.execute("mirror", params);
    assert!(result.is_err(), "{params}");
    assert_eq!((s.doc.bodies.len(), s.doc.history.len()), (count, steps), "{params}");
    assert_near(volume(s), before);
    result.unwrap_err().to_string()
}

#[test]
fn mirror_copies_a_hole_within_its_body() {
    let (mut s, body, wall) = holed_plate();
    let steps = s.doc.history.len();
    // The picked body isn't mirrored whole: only the faces are named.
    s.selection = vec![Pick::Body { body: shapecraft_doc::ItemId(body) }, Pick::Face { body: shapecraft_doc::ItemId(body), face: wall }];
    let out = s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [wall]}]}))).unwrap().value;
    assert_eq!(out, json!({"bodies": []}));
    assert_eq!((s.doc.bodies.len(), s.doc.history.len()), (1, steps + 1));
    assert_near(volume(&mut s), 16000.0 - 2.0 * HOLE);
    assert!(!s.selection.iter().any(|p| matches!(p, Pick::Face { .. })), "{:?}", s.selection);
    s.execute("undo", &json!({})).unwrap();
    assert_near(volume(&mut s), 16000.0 - HOLE);
}

#[test]
fn mirror_without_a_copy_moves_the_hole() {
    let (mut s, body, wall) = holed_plate();
    s.execute("mirror", &across_x(20.0, json!({"items": [], "faces": [{"body": body, "faces": [wall]}], "copy": false}))).unwrap();
    assert_near(volume(&mut s), 16000.0 - HOLE);
    let holes = holes_at(&s, body);
    assert_eq!(holes.len(), 1, "{holes:?}");
    assert_near(holes[0], 30.0);
}

#[test]
fn mirror_copies_and_moves_a_boss() {
    for (copy, want) in [(true, 16360.0), (false, 16180.0)] {
        let (mut s, body, boss) = bossed_plate();
        s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": boss}], "copy": copy}))).unwrap();
        assert_eq!(s.doc.bodies.len(), 1);
        assert_near(volume(&mut s), want);
        // The bosses' own tops, 5 above the block.
        let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
        let old = faces_where(&s, body, |lo, hi| near(lo.z, 15.0) && near(lo.x, 7.0) && near(hi.x, 13.0));
        let new = faces_where(&s, body, |lo, hi| near(lo.z, 15.0) && near(lo.x, 27.0) && near(hi.x, 33.0));
        assert_eq!((old.len(), new.len()), (usize::from(copy), 1), "copy {copy}");
    }
}

#[test]
fn bodies_and_faces_mirror_as_one_step() {
    let (mut s, body, wall) = holed_plate();
    let (second, _) = add_holed_plate(&mut s, 60.0, 0.0);
    let steps = s.doc.history.len();
    let out = s.execute("mirror", &across_x(20.0, json!({"items": [second], "faces": [{"body": body, "faces": [wall]}]}))).unwrap().value;
    assert_eq!((s.doc.bodies.len(), s.doc.history.len()), (3, steps + 1));
    let copy = s.doc.bodies[2].id.0;
    assert_eq!(out, json!({"bodies": [copy]}));
    assert_near(box_and_volume(&mut s, copy).0[0], -60.0);
    assert_near(box_and_volume(&mut s, body).2, 16000.0 - 2.0 * HOLE);
    assert_near(box_and_volume(&mut s, second).2, 16000.0 - HOLE);
}

#[test]
fn faces_of_two_bodies_mirror_together() {
    let (mut s, a, wall_a) = holed_plate();
    let (b, wall_b) = add_holed_plate(&mut s, 0.0, 60.0);
    let steps = s.doc.history.len();
    s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": a, "faces": [wall_a]}, {"body": b, "faces": [wall_b]}]}))).unwrap();
    assert_eq!((s.doc.bodies.len(), s.doc.history.len()), (2, steps + 1));
    for body in [a, b] {
        assert_near(box_and_volume(&mut s, body).2, 16000.0 - 2.0 * HOLE);
        assert_eq!(holes_at(&s, body).len(), 2);
    }
}

#[test]
fn a_face_of_a_body_mirrored_whole_is_ignored() {
    let (mut s, body, wall) = holed_plate();
    let (mut twin, ..) = holed_plate();
    s.execute("mirror", &across_x(-10.0, json!({"items": [body], "faces": [{"body": body, "faces": [wall]}]}))).unwrap();
    twin.execute("mirror", &across_x(-10.0, json!({"items": [body]}))).unwrap();
    assert_eq!((s.doc.bodies.len(), twin.doc.bodies.len()), (2, 2));
    let copy = s.doc.bodies[1].id.0;
    assert_same_body(&mut s, &mut twin, body, 1e-9);
    assert_same_body(&mut s, &mut twin, copy, 1e-9);
}

#[test]
fn each_kind_of_plane_mirrors_faces() {
    // A world plane, on a block centered on it.
    let centered = || {
        let mut s = session();
        let (body, wall) = add_holed_plate(&mut s, -20.0, -20.0);
        (s, json!([{"body": body, "faces": [wall]}]), body)
    };
    let (mut s, faces, body) = centered();
    let (mut twin, ..) = centered();
    s.execute("mirror", &json!({"faces": faces, "plane": {"world": "yz"}})).unwrap();
    twin.execute("mirror", &across_x(0.0, json!({"faces": faces}))).unwrap();
    assert_same_body(&mut s, &mut twin, body, 1e-6);
    assert_eq!(holes_at(&s, body).len(), 2);
    // A construction plane.
    let (mut s, body, wall) = holed_plate();
    let (mut twin, ..) = holed_plate();
    let faces = json!([{"body": body, "faces": [wall]}]);
    s.execute("offset_plane", &json!({"from": "yz", "distance": 20})).unwrap();
    let plane = s.doc.planes[0].id.0;
    s.execute("mirror", &json!({"faces": faces, "plane": {"plane": plane}})).unwrap();
    twin.execute("mirror", &across_x(20.0, json!({"faces": faces}))).unwrap();
    assert_same_body(&mut s, &mut twin, body, 1e-6);
    assert_eq!(holes_at(&s, body).len(), 2);
    // The block's own side: the hole would land beside the block.
    let (mut s, ..) = holed_plate();
    let side = faces_where(&s, body, |lo, _| lo.x > 39.9)[0];
    let e = assert_mirror_refused(&mut s, &json!({"faces": faces, "plane": {"body": body, "face": side}}));
    assert!(e.contains("don't land on their body"), "{e}");
    // A round face isn't a plane.
    let e = assert_mirror_refused(&mut s, &json!({"faces": faces, "plane": {"body": body, "face": wall}}));
    assert!(e.contains("pick a flat face"), "{e}");
}

#[test]
fn a_feature_mirrored_off_its_body_is_refused() {
    let (mut s, body, wall) = holed_plate();
    let (mut b, boss_body, boss) = bossed_plate();
    for copy in [true, false] {
        for (s, body, faces) in [(&mut s, body, vec![wall]), (&mut b, boss_body, boss.clone())] {
            let e = assert_mirror_refused(s, &across_x(100.0, json!({"faces": [{"body": body, "faces": faces}], "copy": copy})));
            assert!(e.contains("don't land on their body"), "{e}");
        }
    }
}

#[test]
fn a_feature_mirrored_onto_itself_is_refused() {
    let (mut s, body, wall) = holed_plate();
    let (mut b, boss_body, boss) = bossed_plate();
    for copy in [true, false] {
        for (s, body, faces) in [(&mut s, body, vec![wall]), (&mut b, boss_body, boss.clone())] {
            let e = assert_mirror_refused(s, &across_x(10.0, json!({"faces": [{"body": body, "faces": faces}], "copy": copy})));
            assert!(e.contains("don't land on their body"), "{e}");
        }
    }
}

#[test]
fn a_wall_of_the_block_alone_is_refused() {
    let (mut s, body, _) = holed_plate();
    let side = faces_where(&s, body, |lo, _| lo.x > 39.9)[0];
    let e = assert_mirror_refused(&mut s, &across_x(20.0, json!({"faces": [{"body": body, "faces": [side]}]})));
    assert!(e.contains("pick the whole feature"), "{e}");
}

#[test]
fn a_mirror_that_fails_halfway_changes_nothing() {
    let (mut s, body, wall) = holed_plate();
    let (second, _) = add_holed_plate(&mut s, 60.0, 0.0);
    for faces in [
        json!([{"body": body, "faces": [9999]}]),
        json!([{"body": body, "faces": [wall]}, {"body": 9999, "faces": [0]}]),
        json!([{"body": body}]),
    ] {
        assert_mirror_refused(&mut s, &across_x(20.0, json!({"items": [second], "faces": faces})));
    }
}

#[test]
fn mirror_with_nothing_named_is_refused() {
    let (mut s, body, _) = holed_plate();
    s.selection = vec![Pick::Body { body: shapecraft_doc::ItemId(body) }];
    for faces in [json!([]), json!([{"body": body, "faces": []}])] {
        assert_mirror_refused(&mut s, &across_x(20.0, json!({"items": [], "faces": faces})));
    }
}

#[test]
fn mirror_refuses_a_zero_or_endless_normal() {
    let (mut s, body, wall) = holed_plate();
    for normal in [json!([0, 0, 0]), json!([1e200, 0, 0])] {
        let e = assert_mirror_refused(&mut s, &json!({"faces": [{"body": body, "faces": [wall]}], "origin": [20, 0, 0], "normal": normal}));
        assert!(e.contains("normal"), "{e}");
    }
}

/// A 40×40×10 block at the origin with a radius 2 hole through it at (8, y) for each y, one step per hole after the
/// block's: the first hole's step is 1. The block's id.
fn drilled_plate(ys: &[f64]) -> (Session, u64) {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [20, 20, 0], "length": 40, "width": 40, "height": 10})).unwrap();
    let body = s.doc.bodies[0].id.0;
    for y in ys {
        let hole = json!({"kind": "cylinder", "at": [8, y, 0], "diameter": 4, "height": 10, "result": "subtract", "from": [body]});
        s.execute("primitive", &hole).unwrap();
    }
    assert_eq!((s.doc.bodies.len(), s.doc.history.len()), (1, ys.len() + 1));
    (s, body)
}

const ROW: [f64; 4] = [5.0, 14.0, 24.0, 35.0];

/// The wall of the hole at (8, y).
fn wall_at(s: &Session, body: u64, y: f64) -> u32 {
    faces_where(s, body, |lo, hi| (lo.y - y + 2.0).abs() < 0.1 && (hi.y - y - 2.0).abs() < 0.1 && hi.x < 11.0)[0]
}

/// The y of each hole a mirror across x = 20 or a half turn made, lowest first.
fn copies(s: &Session, body: u64) -> Vec<f64> {
    let shape = &s.doc.body(shapecraft_doc::ItemId(body)).unwrap().shape;
    let walls = faces_where(s, body, |lo, hi| lo.x > 29.0 && hi.x < 35.0);
    let bounds = walls.into_iter().map(|n| s.kernel.bounds(&s.kernel.face(shape, n).unwrap()).unwrap());
    let mut out: Vec<f64> = bounds.map(|b| ((b.min.y + b.max.y) / 2.0).round()).collect();
    out.sort_by(f64::total_cmp);
    out
}

fn suppress(s: &mut Session, step: usize, on: bool) {
    s.execute("suppress_step", &json!({"step": step, "on": on})).unwrap();
    assert_eq!(s.all_steps()[step].suppressed, on);
}

fn assert_no_step_failed(s: &Session) {
    let failed: Vec<_> = s.doc.history.iter().filter_map(|h| h.error.as_ref().map(|e| (&h.label, e))).collect();
    assert!(failed.is_empty(), "{failed:?}");
}

/// The step's faces and edges that are followed: (is an edge, number), lowest first.
fn followed(s: &Session, step: usize) -> Vec<(bool, u32)> {
    let mut out: Vec<_> = s.all_steps()[step].entries[0].refs.iter().map(|r| (r.edge, r.index)).collect();
    out.sort_unstable();
    out
}

#[test]
fn a_mirrored_hole_follows_an_earlier_change() {
    let (mut s, body) = drilled_plate(&ROW);
    let wall = wall_at(&s, body, 24.0);
    s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [wall]}]}))).unwrap();
    assert_eq!(copies(&s, body), [24.0]);
    suppress(&mut s, 1, true);
    assert_no_step_failed(&s);
    assert_ne!(wall_at(&s, body, 24.0), wall, "the change numbers the faces afresh");
    assert_eq!(copies(&s, body), [24.0]);
}

/// The hole at y 14 mirrored, then the step's faces changed to the one at y 24: the plate, the step, and that wall.
fn mirror_edited_to_another_hole() -> (Session, u64, usize, u32) {
    let (mut s, body) = drilled_plate(&ROW);
    let (was, now) = (wall_at(&s, body, 14.0), wall_at(&s, body, 24.0));
    s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [was]}]}))).unwrap();
    let step = s.doc.history.len() - 1;
    s.execute("edit_step", &faces_edit(step, body, &[now])).unwrap();
    assert_eq!(copies(&s, body), [24.0]);
    (s, body, step, now)
}

fn faces_edit(step: usize, body: u64, faces: &[u32]) -> serde_json::Value {
    json!({"step": step, "params": {"faces": [{"body": body, "faces": faces}]}})
}

#[test]
fn a_hole_picked_by_an_edit_follows_an_earlier_change() {
    let (mut s, body, step, wall) = mirror_edited_to_another_hole();
    let after_the_edit = followed(&s, step);
    suppress(&mut s, 1, true);
    assert_no_step_failed(&s);
    assert_eq!(copies(&s, body), [24.0]);
    assert_eq!(after_the_edit, [(false, wall)], "the hole picked before isn't followed any more");
    suppress(&mut s, 1, false);
    assert_eq!(copies(&s, body), [24.0]);
}

#[test]
fn a_pick_removed_by_an_edit_is_not_followed() {
    let (mut s, body) = drilled_plate(&ROW);
    let walls = [14.0, 24.0, 35.0].map(|y| wall_at(&s, body, y));
    s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [walls[0], walls[1]]}]}))).unwrap();
    let step = s.doc.history.len() - 1;
    s.execute("edit_step", &faces_edit(step, body, &walls[1..])).unwrap();
    let mut want = [(false, walls[1]), (false, walls[2])];
    want.sort_unstable();
    assert_eq!(followed(&s, step), want);
    suppress(&mut s, 1, true);
    assert_no_step_failed(&s);
    assert_eq!(copies(&s, body), [24.0, 35.0]);
}

#[test]
fn a_flat_face_picked_as_the_plane_by_an_edit_follows_an_earlier_change() {
    let (mut s, body) = drilled_plate(&[]);
    // Two square holes through the block; the plane is the second one's side at y 25.
    for y in [10, 30] {
        let hole = json!({"kind": "box", "at": [20, y, 0], "length": 10, "width": 10, "height": 10, "result": "subtract", "from": [body]});
        s.execute("primitive", &hole).unwrap();
    }
    let side = |s: &Session| faces_where(s, body, |lo, hi| lo.y > 24.9 && hi.y < 25.1)[0];
    s.execute("mirror", &across_x(60.0, json!({"items": [body]}))).unwrap();
    let step = s.doc.history.len() - 1;
    let plane = side(&s);
    let changes = json!({"plane": {"body": body, "face": plane}, "origin": null, "normal": null});
    s.execute("edit_step", &json!({"step": step, "params": changes})).unwrap();
    let copy = s.doc.bodies[1].id.0;
    let across = |s: &mut Session| box_and_volume(s, copy).0[1];
    assert_near(across(&mut s), 10.0);
    suppress(&mut s, 1, true);
    assert_no_step_failed(&s);
    assert_ne!(side(&s), plane, "the change numbers the faces afresh");
    assert_near(across(&mut s), 10.0);
}

#[test]
fn a_hole_picked_by_an_edit_of_a_turn_follows_an_earlier_change() {
    let (mut s, body) = drilled_plate(&ROW);
    let (was, now) = (wall_at(&s, body, 14.0), wall_at(&s, body, 24.0));
    let turn = json!({"faces": [{"body": body, "faces": [was]}], "origin": [20, 20, 0], "axis": Z_AXIS, "angle": 180, "copy": true, "tool": "axis"});
    s.execute("rotate", &turn).unwrap();
    let step = s.doc.history.len() - 1;
    s.execute("edit_step", &faces_edit(step, body, &[now])).unwrap();
    assert_eq!(copies(&s, body), [16.0]);
    suppress(&mut s, 1, true);
    assert_no_step_failed(&s);
    assert_eq!(copies(&s, body), [16.0]);
}

#[test]
fn a_hole_picked_for_a_suppressed_step_follows_an_earlier_change() {
    let (mut s, body) = drilled_plate(&ROW);
    let (was, now) = (wall_at(&s, body, 14.0), wall_at(&s, body, 24.0));
    s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [was]}]}))).unwrap();
    let step = s.doc.history.len() - 1;
    suppress(&mut s, step, true);
    s.execute("edit_step", &faces_edit(step, body, &[now])).unwrap();
    suppress(&mut s, 1, true);
    suppress(&mut s, step, false);
    assert_no_step_failed(&s);
    assert_eq!(copies(&s, body), [24.0]);
}

/// Behind a breakpoint, and with a hole's step held back with it: the step's faces are the ones after that hole.
#[test]
fn a_hole_picked_for_a_held_step_follows_an_earlier_change() {
    for before in [2, 5] {
        let (mut s, body) = drilled_plate(&ROW);
        let (was, now) = (wall_at(&s, body, 14.0), wall_at(&s, body, 24.0));
        s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [was]}]}))).unwrap();
        let step = s.doc.history.len() - 1;
        s.execute("set_breakpoint", &json!({"before": before})).unwrap();
        s.execute("edit_step", &faces_edit(step + 1, body, &[now])).unwrap();
        assert!(copies(&s, body).is_empty() && s.at_breakpoint());
        suppress(&mut s, 1, true);
        s.execute("set_breakpoint", &json!({})).unwrap();
        assert_no_step_failed(&s);
        assert_eq!(copies(&s, body), [24.0], "breakpoint before {before}");
    }
}

#[test]
fn undo_and_redo_of_an_edit_take_what_is_followed_along() {
    for (redo, want) in [(false, 14.0), (true, 24.0)] {
        let (mut s, body, _, _) = mirror_edited_to_another_hole();
        s.execute("undo", &json!({})).unwrap();
        if redo {
            s.execute("redo", &json!({})).unwrap();
        }
        assert_eq!(copies(&s, body), [want]);
        suppress(&mut s, 1, true);
        assert_no_step_failed(&s);
        assert_eq!(copies(&s, body), [want]);
    }
}

/// A project just opened keeps no models after its steps.
#[test]
fn an_edits_picks_are_followed_in_an_opened_project() {
    let reopen = |s: &Session| {
        let saved = shapecraft_doc::project::snapshot(&s.doc, s.kernel.as_ref()).unwrap();
        let mut doc = shapecraft_doc::project::from_snapshot(&saved, s.kernel.as_ref()).unwrap();
        doc.history = serde_json::from_str(&serde_json::to_string(&s.doc.history).unwrap()).unwrap();
        Session::with_document(s.kernel.clone(), doc, None)
    };
    let (mut s, body) = drilled_plate(&ROW);
    let (was, now) = (wall_at(&s, body, 14.0), wall_at(&s, body, 24.0));
    s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [was]}]}))).unwrap();
    let step = s.doc.history.len() - 1;
    let mut s = reopen(&s);
    s.execute("edit_step", &faces_edit(step, body, &[now])).unwrap();
    let mut s = reopen(&s);
    suppress(&mut s, 1, true);
    assert_no_step_failed(&s);
    assert_eq!(copies(&s, body), [24.0]);
}

#[test]
fn a_hole_that_is_gone_while_its_step_is_edited_is_found_when_it_is_back() {
    let (mut s, body) = drilled_plate(&[14.0]);
    let wall = wall_at(&s, body, 14.0);
    s.execute("mirror", &across_x(20.0, json!({"faces": [{"body": body, "faces": [wall]}]}))).unwrap();
    let step = s.doc.history.len() - 1;
    let hole = |s: &Session| s.all_steps()[step].entries[0].refs.iter().find(|r| r.kind == "round").cloned();
    let was = hole(&s);
    assert!(was.is_some());
    suppress(&mut s, 1, true);
    // A plane is picked while the hole's number is another face's or none's.
    let side = faces_where(&s, body, |lo, _| lo.x > 39.9)[0];
    let changes = json!({"plane": {"body": body, "face": side}, "origin": null, "normal": null});
    s.execute("edit_step", &json!({"step": step, "params": changes})).unwrap();
    assert_eq!(hole(&s), was);
    s.execute("edit_step", &json!({"step": step, "params": {"plane": null, "origin": [20, 0, 0], "normal": [1, 0, 0]}})).unwrap();
    suppress(&mut s, 1, false);
    assert_no_step_failed(&s);
    assert_eq!(copies(&s, body), [14.0]);
}

/// A holed plate and a sketch with one circle, which is picked: the plate's id, the hole's wall and the circle's sketch.
/// The sketch is open and drawn last, or closed and drawn before the plate.
fn holed_plate_and_a_picked_circle(open: bool) -> (Session, u64, u32, shapecraft_doc::ItemId) {
    let mut s = session();
    let circle = |s: &mut Session| {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [100, 0], "radius": 5})).unwrap();
        s.active_sketch.unwrap()
    };
    let (sketch, (body, wall)) = if open {
        let plate = add_holed_plate(&mut s, 0.0, 0.0);
        (circle(&mut s), plate)
    } else {
        let sketch = circle(&mut s);
        s.execute("exit_sketching", &json!({})).unwrap();
        (sketch, add_holed_plate(&mut s, 0.0, 0.0))
    };
    assert_eq!(s.active_sketch, open.then_some(sketch));
    s.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
    (s, body, wall, sketch)
}

/// Runs a call that names only faces while a sketch's circle is picked: it makes a second hole as a step of its own,
/// leaves the sketch and its step alone, and one undo takes it back.
fn assert_faces_make_their_own_step(open: bool, command: &str, params: impl Fn(u64, u32) -> serde_json::Value, label: &str) {
    let (mut s, body, wall, sketch) = holed_plate_and_a_picked_circle(open);
    let steps = s.doc.history.len();
    let entries = |s: &Session| s.doc.history.iter().find(|h| h.sketch == Some(sketch)).unwrap().entries.len();
    let (drawn, curves) = (entries(&s), s.doc.sketch(sketch).unwrap().entities.clone());
    s.execute(command, &params(body, wall)).unwrap();
    assert_near(volume(&mut s), 16000.0 - 2.0 * HOLE);
    assert_eq!(s.doc.history.len(), steps + 1);
    assert_eq!(s.doc.history.last().unwrap().label, label);
    assert_eq!(entries(&s), drawn, "the sketch's step has nothing added");
    assert_eq!(s.doc.sketch(sketch).unwrap().entities, curves);
    assert!(s.doc.history.iter().all(|h| h.error.is_none()));
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.history.len(), steps);
    assert_near(volume(&mut s), 16000.0 - HOLE);
}

fn second_hole(body: u64, wall: u32) -> serde_json::Value {
    across_x(20.0, json!({"faces": [{"body": body, "faces": [wall]}]}))
}

#[test]
fn mirrored_faces_are_their_own_step_while_an_open_sketchs_curve_is_picked() {
    assert_faces_make_their_own_step(true, "mirror", second_hole, "Mirror 01");
}

#[test]
fn mirrored_faces_are_their_own_step_while_a_closed_sketchs_curve_is_picked() {
    assert_faces_make_their_own_step(false, "mirror", second_hole, "Mirror 01");
}

#[test]
fn turned_faces_are_their_own_step_while_a_closed_sketchs_curve_is_picked() {
    let params =
        |body, wall| json!({"faces": [{"body": body, "faces": [wall]}], "origin": [20, 20, 0], "axis": Z_AXIS, "angle": 180, "copy": true});
    assert_faces_make_their_own_step(false, "rotate", params, "Rotate 01");
}

/// Turning about a mirrored body's flat face goes the same way as turning about that face's normal.
#[test]
fn rotate_about_a_mirrored_bodys_flat_face_follows_its_normal() {
    let mut s = session();
    let mut block = |x: f64, w: f64| {
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + w, 30]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20})).unwrap();
        s.doc.bodies.last().unwrap().id.0
    };
    let (mirrored, other) = (block(5.0, 40.0), block(60.0, 10.0));
    // Now x -45..-5, y 0..30: its top face's middle is (-25, 15, 20).
    s.execute("mirror", &across_x(0.0, json!({"items": [mirrored], "copy": false}))).unwrap();
    assert_eq!(s.doc.bodies[0].id.0, mirrored);
    let top = super::face_facing(&s, glam::DVec3::Z);
    let mut turned = |mut params: serde_json::Value| {
        params["items"] = json!([other]);
        params["angle"] = json!(30);
        s.execute("rotate", &params).unwrap();
        let shape = &s.doc.body(shapecraft_doc::ItemId(other)).unwrap().shape;
        let center = s.kernel.mass_props(shape).unwrap().centroid;
        s.execute("undo", &json!({})).unwrap();
        center
    };
    let by_face = turned(json!({"about": {"body": mirrored, "face": top}}));
    let by_normal = turned(json!({"origin": [-25, 15, 20], "axis": [0, 0, 1]}));
    assert!((by_face - by_normal).length() < 1e-6, "{by_face:?} vs {by_normal:?}");
}
