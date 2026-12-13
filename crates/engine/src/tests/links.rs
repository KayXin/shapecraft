//! Ends drawn with "hold" on a body's edge link to it.

use glam::{DVec2, DVec3};
use serde_json::json;
use shapecraft_doc::constraints::{fully_defined, points};
use shapecraft_doc::{Constraint, EdgeShape, Element, ItemId};

use super::{edges_where, session, top_face};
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

/// No step of the History has an error.
fn no_errors(s: &Session) {
    for h in &s.doc.history {
        assert!(h.error.is_none(), "{}: {:?}", h.label, h.error);
    }
}

/// Opens the History's first sketch step again.
fn reopen(s: &mut Session) {
    let step = s.doc.history.iter().position(|h| h.kind == "sketch").unwrap();
    s.execute("edit_sketch_step", &json!({"step": step})).unwrap();
}

/// Leaves the sketch, changes the first step and opens the sketch again.
fn edit_first_step(s: &mut Session, params: serde_json::Value) {
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("edit_step", &json!({"step": 0, "params": params})).unwrap();
    no_errors(s);
    reopen(s);
}

/// The board 500 long instead of 400.
fn grow(s: &mut Session) {
    edit_first_step(s, json!({"length": 500}));
}

/// End `index` of line `k` is at world (x, y).
fn assert_end(s: &Session, k: usize, index: usize, x: f64, y: f64) {
    let e = end(s, k, index);
    assert!(e.distance(DVec2::new(x, y)) < 1e-4, "line {k}, end {index}: {e:?}, not ({x}, {y})");
}

/// End `index` of line `k`, in the sketch.
fn end_uv(s: &Session, k: usize, index: usize) -> DVec2 {
    points(&s.active_sketch().unwrap().entities[k])[index]
}

#[test]
fn linked_ends_follow_a_longer_board() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-200.0, -100.0]);
    draw(&mut s, [-200.0, 30.0], [0.0, 100.0]);
    grow(&mut s);
    assert_end(&s, 0, 0, -250.0, 0.0);
    assert_end(&s, 0, 1, -250.0, -100.0);
    assert_end(&s, 1, 0, -250.0, 30.0);
    assert_end(&s, 1, 1, 0.0, 100.0);
    assert_eq!(links(&s), 4);
}

#[test]
fn linked_ends_go_with_a_moved_body() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20})).unwrap();
    s.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1]})).unwrap();
    draw(&mut s, [-200.0, 0.0], [-200.0, -100.0]);
    draw(&mut s, [-200.0, 30.0], [0.0, 100.0]);
    assert_eq!(links(&s), 4);
    edit_first_step(&mut s, json!({"at": [30, 40, 0]}));
    assert_end(&s, 0, 0, -170.0, 40.0);
    assert_end(&s, 0, 1, -170.0, -60.0);
    assert_end(&s, 1, 0, -170.0, 70.0);
    assert_end(&s, 1, 1, 30.0, 140.0);
    assert_eq!(links(&s), 4);
}

#[test]
fn a_level_line_stays_level() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-50.0, 0.0]);
    grow(&mut s);
    let cs = &s.active_sketch().unwrap().constraints;
    assert!(cs.iter().any(|c| matches!(c, Constraint::Horizontal { .. })), "{cs:?}");
    assert_end(&s, 0, 0, -250.0, 0.0);
    let (a, b) = (end_uv(&s, 0, 0), end_uv(&s, 0, 1));
    assert!((a.y - b.y).abs() < 1e-6, "{a:?} {b:?}");
}

#[test]
fn a_chain_stays_closed() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-100.0, 0.0]);
    s.execute("constrain", &json!({"kind": "distance", "entities": [0], "value": 100})).unwrap();
    draw(&mut s, [-100.0, 0.0], [-100.0, 60.0]);
    grow(&mut s);
    assert_end(&s, 0, 0, -250.0, 0.0);
    assert!((end(&s, 0, 0).distance(end(&s, 0, 1)) - 100.0).abs() < 1e-4);
    assert!(end(&s, 0, 1).distance(end(&s, 1, 0)) < 1e-6, "{:?} {:?}", end(&s, 0, 1), end(&s, 1, 0));
}

/// A sketch open on top of the board, whose step 1, what `change` does to it, is suppressed.
fn suppressed(change: impl Fn(&mut Session, ItemId)) -> Session {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20})).unwrap();
    let body = s.doc.bodies[0].id;
    change(&mut s, body);
    assert_eq!((s.doc.history.len(), s.doc.bodies.len()), (2, 1));
    s.execute("suppress_step", &json!({"step": 1, "suppressed": true})).unwrap();
    sketch_on_top(&mut s);
    s
}

/// Leaves the sketch, brings step 1 back (`on`) or suppresses it, and opens the sketch again.
fn turn_step_1(s: &mut Session, on: bool) {
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("suppress_step", &json!({"step": 1, "suppressed": !on})).unwrap();
    no_errors(s);
    reopen(s);
}

/// The board's top right edge.
fn right_edge(s: &Session) -> Vec<u32> {
    let edge = edges_where(s, 0, |p| (p[0] - 200.0).abs() < 1e-3 && (p[2] - 20.0).abs() < 1e-3);
    assert_eq!(edge.len(), 1);
    edge
}

fn round_right_edge(s: &mut Session, body: ItemId) {
    let edge = right_edge(s);
    s.execute("fillet", &json!({"body": body.0, "edges": edge, "radius": 5})).unwrap();
}

/// A line from a place on the board that the suppressed step 1 changes: bringing the step back lets the link go and
/// leaves the end at its place in the sketch, and suppressing it again brings the link back.
fn lets_go(change: impl Fn(&mut Session, ItemId), from: [f64; 2]) {
    let mut s = suppressed(change);
    draw(&mut s, from, [0.0, 20.0]);
    assert_eq!(links(&s), 1);
    let drawn = (end_uv(&s, 0, 0), end_uv(&s, 0, 1));
    let constraints = s.active_sketch().unwrap().constraints.clone();

    turn_step_1(&mut s, true);
    assert_eq!(links(&s), 0, "{:?}", s.active_sketch().unwrap().constraints);
    assert!(end_uv(&s, 0, 0).distance(drawn.0) < 1e-4, "{:?} {drawn:?}", end_uv(&s, 0, 0));
    assert!(end_uv(&s, 0, 1).distance(drawn.1) < 1e-4, "{:?} {drawn:?}", end_uv(&s, 0, 1));

    turn_step_1(&mut s, false);
    assert_eq!(s.active_sketch().unwrap().constraints, constraints);
    assert!(end_uv(&s, 0, 0).distance(drawn.0) < 1e-4, "{:?} {drawn:?}", end_uv(&s, 0, 0));
}

#[test]
fn a_filleted_edge_lets_go() {
    lets_go(round_right_edge, [200.0, 0.0]);
}

#[test]
fn a_rounded_corner_lets_go() {
    lets_go(
        |s, body| {
            let edge = edges_where(s, 0, |p| (p[0] - 200.0).abs() < 1e-3 && (p[1] - 100.0).abs() < 1e-3);
            assert_eq!(edge.len(), 1);
            s.execute("fillet", &json!({"body": body.0, "edges": edge, "radius": 5})).unwrap();
        },
        [200.0, 100.0],
    );
}

/// Cuts a 20 x 20 notch, from `z` up past the top, out of the middle of the board's right edge.
fn notch(s: &mut Session, z: f64) {
    let cut = json!({"kind": "box", "at": [200, 0, z], "length": 20, "width": 20, "height": 40, "result": "subtract"});
    s.execute("primitive", &cut).unwrap();
}

#[test]
fn an_edge_cut_in_two_lets_go() {
    lets_go(|s, _| notch(s, 10.0), [200.0, 0.0]);
}

/// Cut all the way through, the side is in two as well, and each half of the edge has a side of its own.
#[test]
fn an_edge_cut_in_two_with_its_side_lets_go() {
    lets_go(|s, _| notch(s, -10.0), [200.0, 0.0]);
}

#[test]
fn an_undone_and_redone_line_keeps_its_links() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-200.0, -100.0]);
    let was = s.active_sketch().unwrap().clone();
    assert_eq!(links(&s), 2);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.active_sketch().unwrap().entities.is_empty());
    s.execute("redo", &json!({})).unwrap();
    let now = s.active_sketch().unwrap();
    assert_eq!((&now.entities, &now.constraints), (&was.entities, &was.constraints));
}

/// The project saved and opened again in a new session.
fn saved_and_loaded(s: &mut Session, name: &str) -> Session {
    let dir = std::env::temp_dir().join(format!("shapecraft-links-{name}-{}", std::process::id()));
    s.execute("save", &json!({"path": dir.to_string_lossy()})).unwrap();
    let doc = shapecraft_doc::project::load(&*super::kernel(), &dir).unwrap();
    let _ = std::fs::remove_dir_all(dir);
    Session::with_document(super::kernel(), doc, None)
}

#[test]
fn saving_keeps_the_links() {
    let mut s = session();
    let id = board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-200.0, -100.0]);
    s.execute("exit_sketching", &json!({})).unwrap();
    let mut loaded = saved_and_loaded(&mut s, "save");
    assert_eq!(loaded.doc.sketch(id).unwrap().constraints, s.doc.sketch(id).unwrap().constraints);
    reopen(&mut loaded);
    grow(&mut loaded);
    assert_end(&loaded, 0, 0, -250.0, 0.0);
    assert_end(&loaded, 0, 1, -250.0, -100.0);
    assert_eq!(links(&loaded), 2);
}

#[test]
fn a_reopened_project_still_links() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-200.0, -100.0]);
    s.execute("exit_sketching", &json!({})).unwrap();
    let mut s = saved_and_loaded(&mut s, "reopen");
    s.execute("primitive", &json!({"kind": "box", "at": [0, 400, 0], "length": 50, "width": 50, "height": 20})).unwrap();
    let second = s.doc.bodies[1].id;
    s.execute("translate", &json!({"items": [second.0], "by": [10, 0, 0]})).unwrap();
    reopen(&mut s);
    let before = links(&s);
    draw(&mut s, [200.0, 30.0], [0.0, 20.0]);
    assert_eq!(links(&s), before + 1, "{:?}", s.active_sketch().unwrap().constraints);
}

#[test]
fn a_reopened_sketch_links_only_to_unchanged_edges() {
    let mut s = session();
    let id = board(&mut s);
    draw(&mut s, [10.0, 10.0], [50.0, 30.0]);
    s.execute("exit_sketching", &json!({})).unwrap();
    let (body, right) = (s.doc.bodies[0].id, super::face_facing(&s, DVec3::X));
    s.execute("offset_face", &json!({"body": body.0, "faces": [right], "distance": 30})).unwrap();
    reopen(&mut s);
    assert!(s.editing_past());
    draw(&mut s, [230.0, 0.0], [0.0, 20.0]);
    assert_eq!(links(&s), 0, "{:?}", s.active_sketch().unwrap().constraints);
    draw(&mut s, [-200.0, 30.0], [0.0, 60.0]);
    assert_eq!(links(&s), 1, "{:?}", s.active_sketch().unwrap().constraints);
    s.execute("exit_sketching", &json!({})).unwrap();
    no_errors(&s);
    let sk = s.doc.sketch(id).unwrap();
    let at = |k: usize| sk.plane.to_world(points(&sk.entities[k])[0]);
    assert!((at(1).x - 230.0).abs() < 1e-4, "{:?}", at(1));
    assert!((at(2).x + 200.0).abs() < 1e-4, "{:?}", at(2));
    let linked: Vec<_> = sk.constraints.iter().filter(|c| c.on_body()).flat_map(|c| c.entities()).collect();
    assert_eq!(linked, [2], "{:?}", sk.constraints);
}

#[test]
fn a_pockets_own_rim_does_not_link() {
    let mut s = session();
    let id = board(&mut s);
    s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 40]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": id.0, "region": 0, "distance": -5})).unwrap();
    let body = s.doc.bodies[0].id;
    let rim = |s: &Session, r: f32| {
        edges_where(s, 0, |p| {
            (p[2] - 20.0).abs() < 1e-3 && p[0].abs() < r + 1e-3 && p[1].abs() < r + 1e-3 && p[0].abs().max(p[1].abs()) > r - 1e-3
        })
    };
    let drawn = rim(&s, 20.0);
    assert_eq!(drawn.len(), 4);
    s.execute("chamfer", &json!({"body": body.0, "edges": drawn, "distance": 1})).unwrap();
    assert_eq!(rim(&s, 21.0).len(), 4);
    reopen(&mut s);
    draw(&mut s, [21.0, 0.0], [60.0, 30.0]);
    assert_eq!(links(&s), 0, "{:?}", s.active_sketch().unwrap().constraints);
}

#[test]
fn no_links_no_new_keys() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let given = [json!({"a": [0, 0], "b": [10, 0], "hold": true}), json!({"a": [10, 0], "b": [10, 5], "hold": true})];
    for p in &given {
        s.execute("line", p).unwrap();
    }
    let entries = &s.doc.history.last().unwrap().entries;
    assert_eq!(entries.iter().filter(|e| e.command == "line").map(|e| &e.params).collect::<Vec<_>>(), given.iter().collect::<Vec<_>>());
    let json = serde_json::to_string(&s.doc.history).unwrap();
    assert!(!json.contains("sides") && !json.contains("refs"), "{json}");
}

/// The same edge picked when the line was drawn is matched loosely, to the one the fillet leaves; the link isn't.
#[test]
fn a_picked_edge_does_not_move_the_link() {
    let mut s = suppressed(round_right_edge);
    let (body, edge) = (s.doc.bodies[0].id, right_edge(&s)[0]);
    s.execute("select", &json!({"picks": [{"kind": "edge", "body": body.0, "edge": edge}]})).unwrap();
    draw(&mut s, [200.0, 0.0], [0.0, 20.0]);
    assert_eq!(links(&s), 1);
    assert_eq!(s.doc.history.last().unwrap().entries.last().unwrap().refs.len(), 2);
    turn_step_1(&mut s, true);
    assert_eq!(links(&s), 0, "{:?}", s.active_sketch().unwrap().constraints);
}

#[test]
fn one_end_lets_go_and_the_other_follows() {
    let mut s = suppressed(round_right_edge);
    draw(&mut s, [200.0, 0.0], [-200.0, 30.0]);
    assert_eq!(links(&s), 2);
    let was = end_uv(&s, 0, 0);
    turn_step_1(&mut s, true);
    grow(&mut s);
    assert_eq!(links(&s), 1, "{:?}", s.active_sketch().unwrap().constraints);
    assert!(end_uv(&s, 0, 0).distance(was) < 1e-4, "{:?} {was:?}", end_uv(&s, 0, 0));
    assert_end(&s, 0, 1, -250.0, 30.0);
    turn_step_1(&mut s, false);
    assert_eq!(links(&s), 2, "{:?}", s.active_sketch().unwrap().constraints);
    assert_end(&s, 0, 0, 250.0, 0.0);
    assert_end(&s, 0, 1, -250.0, 30.0);
}

/// An edge that can't be found keeps a number of its own when another link's edge now has the one it had.
#[test]
fn a_lost_edge_and_a_found_one_never_share_a_number() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 30.0], [0.0, 100.0]);
    let mut entry = s.doc.history.last().unwrap().entries.last().unwrap().clone();
    let (left, back) = (entry.refs[0].index, entry.refs[1].index);
    // As if the first edge had been number 77, and the second one, which isn't there any more, had the first's.
    entry.refs[0].index = 77;
    entry.refs[1].index = left;
    entry.refs[1].sides.as_mut().unwrap().shared = 5;
    let holds = entry.params["holds"].to_string();
    let (from, to) = (format!("\"edge\":{left},"), format!("\"edge\":{back},"));
    assert!(holds.contains(&from) && holds.contains(&to), "{holds}");
    let holds = holds.replace(&from, "\"edge\":77,").replace(&to, &from);
    entry.params["holds"] = serde_json::from_str(&holds).unwrap();
    let lost = crate::refs::remap(&s, &mut entry);
    let [(_, free)] = lost.iter().copied().collect::<Vec<_>>()[..] else { panic!("{lost:?}") };
    assert!(free != left && free > 1000, "{free}");
    assert_eq!((entry.refs[0].index, entry.refs[1].index), (left, free));
    let holds = entry.params["holds"].to_string();
    assert!(holds.contains(&from) && holds.contains(&format!("\"edge\":{free},")), "{holds}");
}

#[test]
fn an_edge_off_the_plane_lets_go() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20})).unwrap();
    s.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1]})).unwrap();
    draw(&mut s, [-200.0, 30.0], [0.0, 60.0]);
    assert_eq!(links(&s), 1);
    edit_first_step(&mut s, json!({"height": 30, "length": 500}));
    assert_eq!(links(&s), 0);
    assert_end(&s, 0, 0, -200.0, 30.0);
    assert_end(&s, 0, 1, 0.0, 60.0);
}

#[test]
fn an_arc_keeps_its_bend() {
    let mut s = session();
    board(&mut s);
    let (a, m, b) = (uv(&s, 0.0, 100.0), uv(&s, 60.0, 20.0), uv(&s, 200.0, 0.0));
    s.execute("arc", &json!({"a": [a.x, a.y], "mid": [m.x, m.y], "b": [b.x, b.y], "hold": true})).unwrap();
    // How far the arc's middle point is along its chord and off it, as parts of the chord.
    let bend = |s: &Session| {
        let shapecraft_doc::SketchEntity::Arc { a, mid, b } = s.active_sketch().unwrap().entities[0] else { panic!() };
        DVec2::new((b - a).dot(mid - a), (b - a).perp_dot(mid - a)) / (b - a).length_squared()
    };
    let was = bend(&s);
    grow(&mut s);
    assert_end(&s, 0, 0, 0.0, 100.0);
    assert_end(&s, 0, 1, 250.0, 0.0);
    assert!(bend(&s).distance(was) < 1e-6, "{:?} {was:?}", bend(&s));
    assert_eq!(links(&s), 2);
}

/// In a sketch with links, what was drawn from the origin stays on it when the sketch's plane moves.
#[test]
fn an_end_on_the_origin_stays_there() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-200.0, -100.0]);
    draw(&mut s, [0.0, 0.0], [50.0, 30.0]);
    assert_eq!(origin_holds(&s), 1);
    edit_first_step(&mut s, json!({"at": [30, 40, 0]}));
    assert_end(&s, 1, 0, 0.0, 0.0);
    assert_end(&s, 1, 1, 80.0, 70.0);
    assert_eq!((origin_holds(&s), links(&s)), (1, 2));
}

#[test]
fn links_that_cannot_hold_together_let_go() {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [300, 0, 0], "length": 100, "width": 100, "height": 20})).unwrap();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 100, "width": 100, "height": 20})).unwrap();
    s.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1], "x_dir": [1, 0, 0]})).unwrap();
    draw(&mut s, [50.0, 0.0], [250.0, 0.0]);
    assert_eq!(links(&s), 2);
    edit_first_step(&mut s, json!({"at": [300, 10, 0]}));
    let cs = &s.active_sketch().unwrap().constraints;
    assert!(matches!(cs[..], [Constraint::Horizontal { .. }]), "{cs:?}");
    assert_end(&s, 0, 0, 50.0, 0.0);
    assert_end(&s, 0, 1, 250.0, 0.0);
}

/// What a replay uses is ignored in a live call, and isn't kept from one.
#[test]
fn a_live_line_ignores_what_a_replay_uses() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 30.0], [0.0, 60.0]);
    let recorded = s.doc.history.last().unwrap().entries.last().unwrap().params.clone();
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &recorded).unwrap();
    assert_eq!(links(&s), 0);
    let logged = &s.doc.history.last().unwrap().entries.last().unwrap().params;
    assert_eq!(logged, &json!({"a": recorded["a"], "b": recorded["b"], "hold": true}));
}

/// A curve that gets another number than it had can't use what was recorded: it's drawn where it was, without links.
#[test]
fn a_record_for_another_number_is_not_used() {
    let mut s = session();
    board(&mut s);
    draw(&mut s, [-200.0, 0.0], [-100.0, 0.0]);
    draw(&mut s, [-100.0, 0.0], [-100.0, 60.0]);
    s.execute("exit_sketching", &json!({})).unwrap();
    let mut extra = s.doc.history[1].entries[1].clone();
    (extra.params, extra.refs) = (json!({"a": [5, 5], "b": [9, 7]}), Vec::new());
    s.doc.history[1].entries.insert(1, extra);
    s.execute("edit_step", &json!({"step": 0, "params": {"length": 500}})).unwrap();
    no_errors(&s);
    reopen(&mut s);
    assert_eq!(links(&s), 0);
    assert_end(&s, 1, 0, -200.0, 0.0);
    assert_end(&s, 2, 0, -100.0, 0.0);
    assert_end(&s, 2, 1, -100.0, 60.0);
}

/// A box out of the way (step 0), a half disc 20 wide and 20 high (steps 1 and 2) whose move by 19 (step 3) is
/// suppressed, and a sketch at its top on a plane of its own with a line from the disc's corner at (10, 0).
fn from_half_disc() -> (Session, ItemId) {
    let mut s = session();
    s.execute("primitive", &json!({"kind": "box", "at": [0, 200, 0], "length": 50, "width": 50, "height": 5})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-10, 0], "b": [10, 0]})).unwrap();
    s.execute("arc", &json!({"a": [10, 0], "mid": [0, 10], "b": [-10, 0]})).unwrap();
    let profile = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": profile.0, "region": 0, "distance": 20})).unwrap();
    let disc = s.doc.bodies[1].id;
    s.execute("translate", &json!({"items": [disc.0], "by": [19, 0, 0]})).unwrap();
    s.execute("suppress_step", &json!({"step": 3, "suppressed": true})).unwrap();
    s.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1], "x_dir": [1, 0, 0]})).unwrap();
    let id = s.active_sketch.unwrap();
    draw(&mut s, [10.0, 0.0], [40.0, 30.0]);
    let cs = &s.doc.sketch(id).unwrap().constraints;
    assert!(matches!(cs[..], [Constraint::Coincident { b: Element::BodyCorner { .. }, .. }]), "{cs:?}");
    s.execute("exit_sketching", &json!({})).unwrap();
    (s, id)
}

/// The line and the arc meet at both corners, so nothing tells which one the end was on once the disc has moved: its
/// other corner, now at (9, 0), is the nearer one.
#[test]
fn a_corner_that_could_be_either_lets_go() {
    let (mut s, id) = from_half_disc();
    s.execute("suppress_step", &json!({"step": 3, "suppressed": false})).unwrap();
    no_errors(&s);
    let sk = s.doc.sketch(id).unwrap();
    assert!(sk.constraints.is_empty(), "{:?} {:?}", sk.constraints, sk.entities);
    let at = points(&sk.entities[0]);
    assert!(at[0].distance(DVec2::new(10.0, 0.0)) < 1e-4 && at[1].distance(DVec2::new(40.0, 30.0)) < 1e-4, "{at:?}");
}

#[test]
fn a_corner_that_could_be_either_stays_linked_where_it_is() {
    let (mut s, id) = from_half_disc();
    s.execute("edit_step", &json!({"step": 0, "params": {"length": 60}})).unwrap();
    no_errors(&s);
    let sk = s.doc.sketch(id).unwrap();
    assert!(matches!(sk.constraints[..], [Constraint::Coincident { b: Element::BodyCorner { .. }, .. }]), "{:?}", sk.constraints);
    let at = points(&sk.entities[0]);
    assert!(at[0].distance(DVec2::new(10.0, 0.0)) < 1e-4 && at[1].distance(DVec2::new(40.0, 30.0)) < 1e-4, "{at:?}");
}

fn solid(s: &mut Session, params: serde_json::Value) -> ItemId {
    s.execute("primitive", &params).unwrap();
    s.doc.bodies.last().unwrap().id
}

/// The board, and through it a hole 10 wide at each of these places along its middle (a step each, from step 1).
fn holed_board(s: &mut Session, holes: &[f64]) -> ItemId {
    let board = solid(s, json!({"kind": "box", "at": [0, 0, 0], "length": 400, "width": 200, "height": 20}));
    for x in holes {
        solid(s, json!({"kind": "cylinder", "at": [x, 0, -5], "diameter": 10, "height": 40, "result": "subtract"}));
    }
    assert_eq!(s.doc.bodies.len(), 1);
    board
}

/// A line with one link, from `from` to `to`, in a sketch of its own on a fixed plane at z = 20 where (u, v) is world
/// (x, y); the sketch is left again.
fn line_on_plane(s: &mut Session, from: [f64; 2], to: [f64; 2]) -> ItemId {
    s.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 0, 1], "x_dir": [1, 0, 0]})).unwrap();
    let id = s.active_sketch.unwrap();
    draw(s, from, to);
    assert_eq!(links(s), 1, "{:?}", s.active_sketch().unwrap().constraints);
    s.execute("exit_sketching", &json!({})).unwrap();
    id
}

/// No step fails, the line of `line_on_plane` has this many links and its ends are at `from` and `to`.
fn assert_line(s: &Session, id: ItemId, linked: usize, from: [f64; 2], to: [f64; 2]) {
    no_errors(s);
    let sk = s.doc.sketch(id).unwrap();
    let at = points(&sk.entities[0]);
    let near = |p: DVec2, q: [f64; 2]| p.distance(DVec2::from(q)) < 1e-4;
    assert!(near(at[0], from) && near(at[1], to), "{at:?}, not {from:?} {to:?}; {:?}", sk.constraints);
    assert_eq!(sk.constraints.iter().filter(|c| c.on_body()).count(), linked, "{:?}", sk.constraints);
}

/// With one corner of a half disc cut off, its two edges meet only at the other one.
#[test]
fn a_half_discs_cut_corner_lets_go() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-10, 0], "b": [10, 0]})).unwrap();
    s.execute("arc", &json!({"a": [10, 0], "mid": [0, 10], "b": [-10, 0]})).unwrap();
    let profile = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": profile.0, "region": 0, "distance": 20})).unwrap();
    let disc = s.doc.bodies[0].id;
    let upright = edges_where(&s, 0, |p| (p[0] - 10.0).abs() < 1e-3 && p[1].abs() < 1e-3);
    assert_eq!(upright.len(), 1);
    s.execute("chamfer", &json!({"body": disc.0, "edges": upright, "distance": 2})).unwrap();
    s.execute("suppress_step", &json!({"step": 2, "suppressed": true})).unwrap();
    let id = line_on_plane(&mut s, [10.0, 0.0], [40.0, 30.0]);
    s.execute("suppress_step", &json!({"step": 2, "suppressed": false})).unwrap();
    assert_line(&s, id, 0, [10.0, 0.0], [40.0, 30.0]);
    // Another rebuild with the corner still cut off, so the record isn't from before the cut any more.
    s.execute("edit_step", &json!({"step": 2, "params": {"distance": 3}})).unwrap();
    assert_line(&s, id, 0, [10.0, 0.0], [40.0, 30.0]);
    s.execute("suppress_step", &json!({"step": 2, "suppressed": true})).unwrap();
    assert_line(&s, id, 1, [10.0, 0.0], [40.0, 30.0]);
}

#[test]
fn a_hole_in_a_row_that_spreads_lets_go() {
    let mut s = session();
    let board = holed_board(&mut s, &[]);
    let pin = solid(&mut s, json!({"kind": "cylinder", "at": [-100, 0, -5], "diameter": 10, "height": 40}));
    s.execute("pattern", &json!({"items": [pin.0], "direction": [1, 0, 0], "spacing": 40, "count": 3})).unwrap();
    let pins: Vec<u64> = s.doc.bodies.iter().map(|b| b.id.0).filter(|id| *id != board.0).collect();
    assert_eq!(pins.len(), 3);
    s.execute("subtract", &json!({"target": board.0, "tools": pins})).unwrap();
    let id = line_on_plane(&mut s, [-60.0, 5.0], [0.0, 60.0]);
    s.execute("edit_step", &json!({"step": 2, "params": {"spacing": 90}})).unwrap();
    assert_line(&s, id, 0, [-60.0, 5.0], [0.0, 60.0]);
}

#[test]
fn a_hole_moved_past_another_lets_go() {
    let mut s = session();
    holed_board(&mut s, &[-50.0, 50.0]);
    let id = line_on_plane(&mut s, [-50.0, 5.0], [0.0, 60.0]);
    s.execute("edit_step", &json!({"step": 1, "params": {"at": [100, 0, -5]}})).unwrap();
    assert_line(&s, id, 0, [-50.0, 5.0], [0.0, 60.0]);
}

#[test]
fn a_board_with_holes_takes_its_links_along() {
    let mut s = session();
    let board = holed_board(&mut s, &[-50.0, 50.0]);
    s.execute("translate", &json!({"items": [board.0], "by": [30, 40, 0]})).unwrap();
    s.execute("suppress_step", &json!({"step": 3, "suppressed": true})).unwrap();
    let id = line_on_plane(&mut s, [-50.0, 5.0], [0.0, 60.0]);
    s.execute("suppress_step", &json!({"step": 3, "suppressed": false})).unwrap();
    assert_line(&s, id, 1, [-20.0, 45.0], [0.0, 60.0]);
}

/// The groove's wall faces the way the linked side does and is about as big, but the side still ends the body.
#[test]
fn a_side_flush_with_the_bodys_box_keeps_its_link() {
    let mut s = session();
    holed_board(&mut s, &[]);
    solid(&mut s, json!({"kind": "box", "at": [100, 0, 2], "length": 10, "width": 300, "height": 40, "result": "subtract"}));
    let id = line_on_plane(&mut s, [-200.0, 30.0], [0.0, 60.0]);
    s.execute("edit_step", &json!({"step": 0, "params": {"length": 500}})).unwrap();
    assert_line(&s, id, 1, [-250.0, 30.0], [0.0, 60.0]);
}

/// The end could also slide along its edge, so the solver has more than one way to make the line upright again.
#[test]
fn an_upright_lines_linked_end_goes_all_the_way_with_the_body() {
    let mut s = session();
    holed_board(&mut s, &[]);
    let id = line_on_plane(&mut s, [50.0, 100.0], [50.0, 20.0]);
    assert!(s.doc.sketch(id).unwrap().constraints.iter().any(|c| matches!(c, Constraint::Vertical { .. })));
    s.execute("edit_step", &json!({"step": 0, "params": {"at": [30, 40, 0]}})).unwrap();
    assert_line(&s, id, 1, [80.0, 140.0], [80.0, 20.0]);
    let cs = &s.doc.sketch(id).unwrap().constraints;
    assert!(cs.len() == 2 && cs.iter().any(|c| matches!(c, Constraint::Vertical { .. })), "{cs:?}");
}

/// The middle and area of each face of the first body, by its number.
fn faces_by_number(s: &Session) -> Vec<(f64, DVec3)> {
    let shape = &s.doc.bodies[0].shape;
    let face = |f| s.kernel.measure(shape, shapecraft_kernel::SubShape::Face(f)).unwrap();
    (0..s.kernel.face_count(shape).unwrap()).map(face).collect()
}

/// What tells a turned body from one that was resized: the kernel keeps the numbers of its faces.
#[test]
fn a_turned_body_keeps_its_face_numbers() {
    for angle in [30.0f64, 90.0, 180.0] {
        let mut s = session();
        let board = holed_board(&mut s, &[-50.0, 70.0]);
        let was = faces_by_number(&s);
        s.execute("rotate", &json!({"items": [board.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": angle})).unwrap();
        let now = faces_by_number(&s);
        let turn = glam::DQuat::from_rotation_z(angle.to_radians());
        assert_eq!(was.len(), now.len());
        for (i, (was, now)) in was.iter().zip(&now).enumerate() {
            assert!((was.0 - now.0).abs() < 1e-6 && (turn * was.1).distance(now.1) < 1e-6, "{angle}, face {i}: {was:?} {now:?}");
        }
    }
}

/// A line from the board's left edge, at (-200, 30), and the board then turned about z through `origin`.
fn turned(angle: f64, origin: [f64; 3]) -> (Session, ItemId) {
    let mut s = session();
    let board = holed_board(&mut s, &[]);
    s.execute("rotate", &json!({"items": [board.0], "origin": origin, "axis": [0, 0, 1], "angle": angle})).unwrap();
    s.execute("suppress_step", &json!({"step": 1, "suppressed": true})).unwrap();
    let id = line_on_plane(&mut s, [-200.0, 30.0], [0.0, 60.0]);
    s.execute("suppress_step", &json!({"step": 1, "suppressed": false})).unwrap();
    (s, id)
}

#[test]
fn a_turned_body_lets_go() {
    for (angle, origin) in [(90.0, [0.0, 0.0, 0.0]), (-90.0, [0.0, 0.0, 0.0]), (90.0, [50.0, 0.0, 0.0]), (180.0, [50.0, 0.0, 0.0])] {
        let (s, id) = turned(angle, origin);
        assert_line(&s, id, 0, [-200.0, 30.0], [0.0, 60.0]);
    }
}

/// Turned half way about its middle, the board has an edge in the same place again: the end stays on it.
#[test]
fn a_body_turned_half_way_about_its_middle_moves_nothing() {
    let (s, id) = turned(180.0, [0.0, 0.0, 0.0]);
    assert_line(&s, id, 1, [-200.0, 30.0], [0.0, 60.0]);
}

#[test]
fn a_board_resized_to_lie_the_other_way_keeps_its_link() {
    let mut s = session();
    holed_board(&mut s, &[]);
    let id = line_on_plane(&mut s, [-200.0, 30.0], [0.0, 60.0]);
    s.execute("edit_step", &json!({"step": 0, "params": {"length": 200, "width": 400}})).unwrap();
    assert_line(&s, id, 1, [-100.0, 30.0], [0.0, 60.0]);
}

/// A plate with holes of one size, turned about z through `about` after a line was drawn from one hole's rim: another
/// hole is now where that one was in the plate's box.
fn a_turned_plates_hole_lets_go(size: [f64; 2], holes: &[[f64; 2]], (angle, about): (f64, [f64; 3]), from: [f64; 2]) {
    let mut s = session();
    let plate = solid(&mut s, json!({"kind": "box", "at": [0, 0, 0], "length": size[0], "width": size[1], "height": 20}));
    for [x, y] in holes {
        solid(&mut s, json!({"kind": "cylinder", "at": [x, y, -5], "diameter": 10, "height": 40, "result": "subtract"}));
    }
    s.execute("rotate", &json!({"items": [plate.0], "origin": about, "axis": [0, 0, 1], "angle": angle})).unwrap();
    let turn = holes.len() + 1;
    s.execute("suppress_step", &json!({"step": turn, "suppressed": true})).unwrap();
    let id = line_on_plane(&mut s, from, [0.0, 60.0]);
    let constraints = s.doc.sketch(id).unwrap().constraints.clone();
    s.execute("suppress_step", &json!({"step": turn, "suppressed": false})).unwrap();
    assert_line(&s, id, 0, from, [0.0, 60.0]);
    s.execute("suppress_step", &json!({"step": turn, "suppressed": true})).unwrap();
    assert_line(&s, id, 1, from, [0.0, 60.0]);
    assert_eq!(s.doc.sketch(id).unwrap().constraints, constraints);
}

#[test]
fn a_hole_of_a_board_turned_half_way_lets_go() {
    let holes = [[-50.0, 0.0], [50.0, 0.0]];
    a_turned_plates_hole_lets_go([400.0, 200.0], &holes, (180.0, [50.0, 0.0, 0.0]), [-50.0, 5.0]);
}

#[test]
fn a_hole_of_a_board_turned_about_a_point_beside_it_lets_go() {
    let holes = [[-50.0, 0.0], [50.0, 0.0]];
    a_turned_plates_hole_lets_go([400.0, 200.0], &holes, (180.0, [0.0, 150.0, 0.0]), [-50.0, 5.0]);
}

#[test]
fn a_hole_of_a_square_plate_turned_a_quarter_lets_go() {
    let holes = [[-50.0, -50.0], [50.0, -50.0], [50.0, 50.0], [-50.0, 50.0]];
    a_turned_plates_hole_lets_go([200.0, 200.0], &holes, (90.0, [100.0, 100.0, 0.0]), [-50.0, -45.0]);
}
