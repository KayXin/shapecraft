//! Ends drawn with "hold" on a body's edge link to it.

use glam::{DVec2, DVec3};
use serde_json::json;
use shapecraft_doc::constraints::{fully_defined, points};
use shapecraft_doc::{Constraint, EdgeShape, Element, ItemId};

use super::{session, top_face};
use crate::Session;

/// A 400 x 200 x 20 board around the world's middle (step 0), and a sketch open on its top.
fn board(s: &mut Session) -> ItemId {
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20})).unwrap();
    sketch_on_top(s)
}

fn sketch_on_top(s: &mut Session) -> ItemId {
    let (body, top) = (s.doc.bodies[0].id, top_face(s));
    s.execute("sketch", &json!({"body": body.0, "face": top})).unwrap();
    s.active_sketch.unwrap()
}

/// World (x, y) on the sketch's plane, in the sketch.
fn uv(s: &Session, x: f64, y: f64) -> DVec2 {
    let pl = s.active_sketch().unwrap().plane;
    pl.to_local(DVec3::new(x, y, pl.origin.z))
}

fn draw(s: &mut Session, a: [f64; 2], b: [f64; 2]) {
    let (a, b) = (uv(s, a[0], a[1]), uv(s, b[0], b[1]));
    s.execute("line", &json!({"a": [a.x, a.y], "b": [b.x, b.y], "hold": true})).unwrap();
}

/// End `index` of line `k`, in the world.
fn end(s: &Session, k: usize, index: usize) -> DVec2 {
    let sk = s.active_sketch().unwrap();
    let w = sk.plane.to_world(points(&sk.entities[k])[index]);
    DVec2::new(w.x, w.y)
}

fn links(s: &Session) -> usize {
    s.active_sketch().unwrap().constraints.iter().filter(|c| c.on_body()).count()
}

/// The face of body `k` that looks up.
fn top_of(s: &mut Session, k: usize) -> u64 {
    let v = s.execute("inspect", &json!({})).unwrap().value;
    v["bodies"][k]["faces"].as_array().unwrap().iter().find(|f| f["normal"][2].as_f64().is_some_and(|z| z > 0.999)).unwrap()["face"]
        .as_u64()
        .unwrap()
}

#[test]
fn a_line_from_middle_to_corner_is_defined() {
    let mut s = session();
    let id = board(&mut s);
    draw(&mut s, [0.0, 100.0], [-200.0, -100.0]);
    let sk = s.doc.sketch(id).unwrap();
    assert_eq!(sk.constraints.len(), 2, "{:?}", sk.constraints);
    assert!(
        matches!(sk.constraints[0], Constraint::Midpoint { a: Element::Point { entity: 0, index: 0 }, b: Element::BodyEdge { .. } }),
        "{:?}",
        sk.constraints
    );
    assert!(
        matches!(sk.constraints[1], Constraint::Coincident { a: Element::Point { entity: 0, index: 1 }, b: Element::BodyCorner { .. } }),
        "{:?}",
        sk.constraints
    );
    assert_eq!(fully_defined(&sk.entities, &sk.constraints), [true]);
    s.execute("undo", &json!({})).unwrap();
    let sk = s.doc.sketch(id).unwrap();
    assert!(sk.entities.is_empty() && sk.constraints.is_empty(), "{:?} {:?}", sk.entities, sk.constraints);
}

#[test]
fn an_end_on_an_edge_slides_and_cannot_leave() {
    let mut s = session();
    let id = board(&mut s);
    draw(&mut s, [-200.0, 30.0], [-50.0, 10.0]);
    let sk = s.doc.sketch(id).unwrap();
    assert!(sk.constraints.iter().any(|c| matches!(c, Constraint::Coincident { b: Element::BodyEdge { .. }, .. })), "{:?}", sk.constraints);
    let (a, b) = (uv(&s, -185.0, 50.0), uv(&s, -35.0, 30.0));
    s.execute("set_entity", &json!({"sketch": id.0, "entity": 0, "value": {"type": "line", "a": [a.x, a.y], "b": [b.x, b.y]}})).unwrap();
    let e = end(&s, 0, 0);
    assert!((e.x + 200.0).abs() < 1e-5 && (e.y - 50.0).abs() < 1e-5, "{e:?}");
}

#[test]
fn an_end_on_a_rim_links_to_the_circle() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 10})).unwrap();
    let id = sketch_on_top(&mut s);
    draw(&mut s, [20.0, 0.0], [60.0, 0.0]);
    let sk = s.doc.sketch(id).unwrap();
    let Some(Constraint::Coincident { b: Element::BodyEdge { shape, .. }, .. }) = sk.constraints.iter().find(|c| c.on_body()) else {
        panic!("{:?}", sk.constraints);
    };
    assert!(matches!(shape, EdgeShape::Circle(_)), "{shape:?}");
    assert_eq!(fully_defined(&sk.entities, &sk.constraints), [false]);
}

#[test]
fn an_arcs_ends_link_too() {
    let mut s = session();
    board(&mut s);
    let (a, m, b) = (uv(&s, 0.0, 100.0), uv(&s, 60.0, 20.0), uv(&s, 200.0, 0.0));
    s.execute("arc", &json!({"a": [a.x, a.y], "mid": [m.x, m.y], "b": [b.x, b.y], "hold": true})).unwrap();
    let sk = s.active_sketch().unwrap();
    let mids = sk.constraints.iter().filter(|c| matches!(c, Constraint::Midpoint { b: Element::BodyEdge { .. }, .. })).count();
    assert_eq!(mids, 2, "{:?}", sk.constraints);
}

#[test]
fn nothing_links_without_hold_or_at_the_center() {
    let mut s = session();
    board(&mut s);
    let (a, b) = (uv(&s, -200.0, 30.0), uv(&s, -50.0, 10.0));
    s.execute("line", &json!({"a": [a.x, a.y], "b": [b.x, b.y]})).unwrap();
    assert_eq!(links(&s), 0);
    draw(&mut s, [0.0, 0.0], [50.0, 30.0]);
    assert_eq!(links(&s), 0);
}

#[test]
fn the_sketchs_own_curves_win() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 30.0], [-50.0, 10.0]);
    draw(&mut s, [-200.0, 30.0], [-50.0, 60.0]);
    assert_eq!(links(&s), 1);
    let sk = s.active_sketch().unwrap();
    assert!(!sk.constraints.iter().any(|c| c.on_body() && c.entities().contains(&1)), "{:?}", sk.constraints);
}

#[test]
fn a_corner_on_the_origin_links_to_the_body() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [200, 100, 0], "length": 400, "width": 200, "height": 20})).unwrap();
    let (body, face) = (s.doc.bodies[0].id, super::face_facing(&s, DVec3::NEG_Z));
    s.execute("sketch", &json!({"body": body.0, "face": face})).unwrap();
    draw(&mut s, [0.0, 0.0], [50.0, 30.0]);
    let sk = s.active_sketch().unwrap();
    assert_eq!(links(&s), 1, "{:?}", sk.constraints);
    assert!(sk.constraints.iter().any(|c| matches!(c, Constraint::Coincident { b: Element::BodyCorner { .. }, .. })));
    assert!(!sk.constraints.iter().any(|c| matches!(c, Constraint::Coincident { b: Element::Origin { .. }, .. })), "{:?}", sk.constraints);
}

#[test]
fn the_sketchs_own_body_wins() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [250, 150, 0], "length": 100, "width": 100, "height": 20})).unwrap();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20})).unwrap();
    assert_eq!(s.doc.bodies.len(), 2);
    let board = s.doc.bodies[1].id;
    let top = top_of(&mut s, 1);
    s.execute("sketch", &json!({"body": board.0, "face": top})).unwrap();
    draw(&mut s, [200.0, 100.0], [0.0, 30.0]);
    let sk = s.active_sketch().unwrap();
    let corners: Vec<ItemId> = sk
        .constraints
        .iter()
        .filter_map(|c| match c {
            Constraint::Coincident { b: Element::BodyCorner { body, .. }, .. } => Some(*body),
            _ => None,
        })
        .collect();
    assert_eq!(corners, [board], "{:?}", sk.constraints);
}

#[test]
fn body_links_stay_out_of_shapr() {
    let dir = std::env::temp_dir().join(format!("shapecraft-links-shapr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    board(&mut s);
    draw(&mut s, [0.0, 100.0], [-200.0, -100.0]);
    assert_eq!(links(&s), 2);
    s.execute("exit_sketching", &json!({})).unwrap();
    s.doc.history.clear();
    s.execute("export_shapr", &json!({"path": dir.join("a.shapr")})).unwrap();
    let read = shapecraft_shapr::Project::read(&shapecraft_shapr::ShaprFile::read(&dir.join("a.shapr")).unwrap()).unwrap();
    assert!(read.sketches[0].constraints.is_empty(), "{:?}", read.sketches[0].constraints);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A line with "hold" from the world origin on the bottom face of a box at `at`.
fn from_origin_on_bottom(at: [f64; 3]) -> Session {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": at, "length": 400, "width": 200, "height": 20})).unwrap();
    let (body, face) = (s.doc.bodies[0].id, super::face_facing(&s, DVec3::NEG_Z));
    s.execute("sketch", &json!({"body": body.0, "face": face})).unwrap();
    draw(&mut s, [0.0, 0.0], [50.0, 30.0]);
    s
}

fn origin_holds(s: &Session) -> usize {
    let cs = &s.active_sketch().unwrap().constraints;
    cs.iter().filter(|c| matches!(c, Constraint::Coincident { b: Element::Origin { .. }, .. })).count()
}

#[test]
fn an_end_on_the_origin_along_an_edge_stays_on_the_origin() {
    let s = from_origin_on_bottom([50.0, 100.0, 0.0]);
    assert_eq!((origin_holds(&s), links(&s)), (1, 0), "{:?}", s.active_sketch().unwrap().constraints);
}

#[test]
fn an_end_on_the_origin_at_an_edges_middle_links_to_it() {
    let s = from_origin_on_bottom([0.0, 100.0, 0.0]);
    let cs = &s.active_sketch().unwrap().constraints;
    assert_eq!(origin_holds(&s), 0, "{cs:?}");
    assert!(matches!(cs[..], [Constraint::Midpoint { b: Element::BodyEdge { .. }, .. }]), "{cs:?}");
}

#[test]
fn ends_that_would_meet_at_a_corner_let_go() {
    let mut s = session();
    board(&mut s);
    let (a, b) = (uv(&s, -200.0, 100.0), uv(&s, -200.0005, 100.0004));
    s.execute("line", &json!({"a": [a.x, a.y], "b": [b.x, b.y], "hold": true})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(links(&s), 0, "{:?}", sk.constraints);
    assert_eq!(sk.entities[0], shapecraft_doc::SketchEntity::Line { a, b });
}

#[test]
fn an_arc_with_both_ends_at_a_corner_lets_go() {
    let mut s = session();
    board(&mut s);
    let (a, m, b) = (uv(&s, -200.0, 100.0), uv(&s, -150.0, 80.0), uv(&s, -200.0005, 100.0004));
    s.execute("arc", &json!({"a": [a.x, a.y], "mid": [m.x, m.y], "b": [b.x, b.y], "hold": true})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(links(&s), 0, "{:?}", sk.constraints);
    assert_eq!(sk.entities[0], shapecraft_doc::SketchEntity::Arc { a, mid: m, b });
}
