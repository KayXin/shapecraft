//! Sketching: curves and the regions they make, sketch edits, offsets, mirrors and constraints.

use serde_json::json;
use shapecraft_doc::Pick;

use super::{session, volume};
use crate::Session;

#[test]
fn pentagon_extrudes_to_the_right_volume() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("polygon", &json!({"center": [0, 0], "radius": 10, "sides": 5})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 4})).unwrap();
    let area = 2.5 * 100.0 * 72f64.to_radians().sin();
    assert!((volume(&mut s) - area * 4.0).abs() < 1e-6);
}

#[test]
fn a_circle_inside_a_rectangle_gives_a_ring_and_a_disc() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    s.execute("circle", &json!({"center": [10, 5], "radius": 3})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(sk.regions().len(), 2);
    assert!(sk.regions()[0].area > sk.regions()[1].area, "the ring comes first");
    // Extruding the ring gives a plate with a hole; the disc separately gives a pin.
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 2})).unwrap();
    let disc = std::f64::consts::PI * 9.0;
    assert!((volume(&mut s) - (200.0 - disc) * 2.0).abs() < 1e-6);
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [30, 0], "b": [40, 0]})).unwrap();
    s.execute("arc", &json!({"a": [40, 0], "mid": [35, 5], "b": [30, 0]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().regions().len(), 1, "a line and an arc close a half disc");
}

#[test]
fn ellipse_extrudes_exactly() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("ellipse", &json!({"center": [0, 0], "rx": 6, "ry": 3, "angle": 30})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 2})).unwrap();
    assert!((volume(&mut s) - std::f64::consts::PI * 18.0 * 2.0).abs() < 1e-6);
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    assert!(s.execute("spline", &json!({"points": [[0, 0]]})).is_err());
    s.execute("spline", &json!({"points": [[10, 0], [12, 3], [15, 0]]})).unwrap();
}

#[test]
fn control_spline_closes_a_region() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    // Three poles make a parabola: the area under it is 2/3 of the control triangle's.
    s.execute("spline", &json!({"points": [[0, 0], [5, 8], [10, 0]], "control": true})).unwrap();
    s.execute("line", &json!({"a": [10, 0], "b": [0, 0]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 1})).unwrap();
    assert!((volume(&mut s) - 80.0 / 3.0).abs() < 1e-6);
    let pts = shapecraft_doc::bspline_points(&[glam::DVec2::ZERO, glam::DVec2::new(5.0, 8.0), glam::DVec2::new(10.0, 0.0)], 8);
    assert!(pts[0].distance(glam::DVec2::ZERO) < 1e-12 && pts[pts.len() - 1].distance(glam::DVec2::new(10.0, 0.0)) < 1e-12);
    assert!((pts[pts.len() / 2].y - 4.0).abs() < 1e-9, "the display curve matches the kernel's");
}

#[test]
fn trim_and_offset_sketch_curves() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("line", &json!({"a": [5, -2], "b": [5, 12]})).unwrap();
    // Two regions; trimming the line's ends leaves it splitting the square.
    assert_eq!(s.active_sketch().unwrap().regions().len(), 2);
    // The rectangle is four lines (0–3); the line is 4.
    s.execute("trim", &json!({"entity": 4, "at": [5, 11]})).unwrap();
    s.execute("trim", &json!({"entity": 4, "at": [5, -1]})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(sk.entities[4], shapecraft_doc::SketchEntity::Line { a: glam::DVec2::new(5.0, 0.0), b: glam::DVec2::new(5.0, 10.0) });
    assert_eq!(sk.regions().len(), 2);
    let sketch = sk.id;
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": sketch.0, "entity": 0}]})).unwrap();
    s.execute("offset_edge", &json!({"distance": 2})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(sk.entities.len(), 6);
    assert!(matches!(s.selection[..], [Pick::SketchEntity { entity: 5, .. }]));
    assert!(s.execute("offset_edge", &json!({"distance": 0})).is_err());
}

/// #90: half of a rectangle's side comes off and the rest of the rectangle stays where it is.
#[test]
fn trimming_half_a_side_leaves_the_neighbours_alone() {
    use glam::DVec2;
    use shapecraft_doc::{Constraint, SketchEntity as E};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 20]})).unwrap();
    s.execute("line", &json!({"a": [0, 10], "b": [40, 10]})).unwrap();
    s.execute("circle", &json!({"center": [0, 10], "radius": 10})).unwrap();
    let before = s.active_sketch().unwrap().entities.clone();
    s.execute("trim", &json!({"entity": 1, "at": [40, 15]})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(sk.entities[1], E::Line { a: DVec2::new(40.0, 0.0), b: DVec2::new(40.0, 10.0) });
    for i in [0, 2, 3, 4, 5] {
        assert_eq!(sk.entities[i], before[i], "curve {i} moved");
    }
    // The corner that is left still holds, and so do the right angles.
    let holds = |want: &Constraint| sk.constraints.contains(want);
    let point = |entity, index| shapecraft_doc::Element::Point { entity, index };
    let side = |entity| shapecraft_doc::Element::Segment { entity, index: 0 };
    assert!(holds(&Constraint::Coincident { a: point(0, 1), b: point(1, 0) }));
    assert!(!holds(&Constraint::Coincident { a: point(1, 1), b: point(2, 0) }));
    assert!(holds(&Constraint::Perpendicular { a: side(0), b: side(1) }) && holds(&Constraint::Perpendicular { a: side(1), b: side(2) }));
    // Undo brings the joined corner back.
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.active_sketch().unwrap().constraints.len(), 8 + 2);
}

/// A trim that splits or removes a curve keeps what still holds on the others and on what is left.
#[test]
fn trims_carry_constraints_and_construction_over() {
    use shapecraft_doc::{Constraint, Element};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [1, 1], "opposite": [41, 21]})).unwrap();
    s.execute("line", &json!({"a": [11, -5], "b": [11, 30]})).unwrap();
    s.execute("line", &json!({"a": [31, -5], "b": [31, 30], "construction": true})).unwrap();
    s.execute("circle", &json!({"center": [60, 10], "radius": 5})).unwrap();
    // The top side's middle goes: two pieces, both square to the sides, each still joined to its own corner.
    let before = s.active_sketch().unwrap().clone();
    s.execute("trim", &json!({"entity": 2, "at": [21, 21]})).unwrap();
    let sk = s.active_sketch().unwrap().clone();
    assert_eq!(sk.entities.len(), before.entities.len() + 1);
    assert_eq!(sk.entities[4..], before.entities[3..]);
    let side = |entity| Element::Segment { entity, index: 0 };
    let point = |entity, index| Element::Point { entity, index };
    for c in [
        Constraint::Perpendicular { a: side(1), b: side(2) },
        Constraint::Perpendicular { a: side(1), b: side(3) },
        Constraint::Perpendicular { a: side(2), b: side(4) },
        Constraint::Perpendicular { a: side(3), b: side(4) },
        Constraint::Coincident { a: point(1, 1), b: point(2, 0) },
        Constraint::Coincident { a: point(3, 1), b: point(4, 0) },
    ] {
        assert!(sk.constraints.contains(&c), "{c:?}");
    }
    assert_eq!(sk.construction.iter().copied().collect::<Vec<_>>(), vec![6], "the construction line kept its mark");
    // A construction line cut in two is two construction lines.
    s.execute("trim", &json!({"entity": 6, "at": [31, 10]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().construction.iter().copied().collect::<Vec<_>>(), vec![6, 7]);
    // A circle with nothing across it goes whole; nothing else moves.
    let before = s.active_sketch().unwrap().entities.clone();
    let last = before.len() - 1;
    s.execute("trim", &json!({"entity": last, "at": [65, 10]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[..], before[..last]);
}

/// A dimension on what was cut doesn't hold any more: it goes instead of pulling the line back out.
#[test]
fn trimming_a_dimensioned_line_drops_the_dimension() {
    use glam::DVec2;
    use shapecraft_doc::{Constraint, SketchEntity as E};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [3, 3], "b": [43, 3]})).unwrap();
    s.execute("line", &json!({"a": [23, -10], "b": [23, 10]})).unwrap();
    let id = s.active_sketch().unwrap().id.0;
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": id, "entity": 0}]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "value": 40})).unwrap();
    assert!(s.active_sketch().unwrap().constraints.iter().any(|c| matches!(c, Constraint::Distance { .. })));
    s.execute("trim", &json!({"entity": 0, "at": [33, 3]})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(sk.entities[0], E::Line { a: DVec2::new(3.0, 3.0), b: DVec2::new(23.0, 3.0) });
    assert_eq!(sk.entities[1], E::Line { a: DVec2::new(23.0, -10.0), b: DVec2::new(23.0, 10.0) });
    assert!(!sk.constraints.iter().any(|c| matches!(c, Constraint::Distance { .. })));
}

#[test]
fn a_slot_is_held_together() {
    use glam::DVec2;
    use shapecraft_doc::{Constraint, SketchEntity as E, constraints};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let v = s.execute("slot", &json!({"a": [3, 5], "b": [13, 5], "radius": 2})).unwrap().value;
    assert_eq!(v["entities"].as_array().unwrap().len(), 5);
    let sk = s.active_sketch().unwrap().clone();
    assert_eq!(sk.construction.iter().copied().collect::<Vec<_>>(), vec![4]);
    for c in &sk.constraints {
        assert!(constraints::residuals(&sk.entities, c).unwrap().iter().all(|r| r.abs() < 1e-9), "{c:?}");
    }
    let areas = |s: &Session| s.active_sketch().unwrap().regions().len();
    assert_eq!(areas(&s), 1, "the construction line doesn't split it");
    // The radius and the length are driven like any other size, and the slot follows.
    s.execute("constrain", &json!({"kind": "radius", "value": 3, "entities": [1]})).unwrap();
    assert!(s.execute("constrain", &json!({"kind": "radius", "value": 3, "entities": [4]})).is_err(), "a line has no radius");
    s.execute("constrain", &json!({"kind": "distance", "value": 20, "entities": [4]})).unwrap();
    let sk = s.active_sketch().unwrap().clone();
    let E::Line { a, b } = sk.entities[4] else { panic!() };
    assert!((a.distance(b) - 20.0).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5, "{a} {b}");
    for i in [1, 3] {
        assert!((constraints::curve(&sk.entities[i]).unwrap().1 - 3.0).abs() < 1e-5, "arc {i}");
    }
    let E::Line { a: t, .. } = sk.entities[0] else { panic!() };
    assert!((t.y - a.y - 3.0).abs() < 1e-5);
    assert!(sk.constraints.iter().any(|c| matches!(c, Constraint::Horizontal { .. })));
    // From its middle, turned; and the nonsense ones are refused.
    s.execute("slot", &json!({"middle": [50, 50], "b": [53, 54], "radius": 1})).unwrap();
    let E::Line { a, .. } = s.active_sketch().unwrap().entities[9] else { panic!() };
    assert!(a.distance(DVec2::new(47.0, 46.0)) < 1e-9, "{a}");
    assert!(s.execute("slot", &json!({"a": [0, 0], "b": [0, 0], "radius": 1})).is_err());
    assert!(s.execute("slot", &json!({"a": [0, 0], "b": [5, 0], "radius": 0})).is_err());
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 4})).unwrap();
}

#[test]
fn extend_holds_the_new_end_on_what_it_reached() {
    use glam::DVec2;
    use shapecraft_doc::{Constraint, Element, SketchEntity as E};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [1, 1], "b": [6, 1]})).unwrap();
    s.execute("line", &json!({"a": [10, -5], "b": [10, 5]})).unwrap();
    s.execute("circle", &json!({"center": [20, 1], "radius": 2})).unwrap();
    s.execute("constrain", &json!({"kind": "horizontal_vertical", "entities": [0]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "value": 5, "entities": [0]})).unwrap();
    s.execute("extend", &json!({"entity": 0, "at": [5, 1]})).unwrap();
    let end = Element::Point { entity: 0, index: 1 };
    let sk = s.active_sketch().unwrap().clone();
    assert_eq!(sk.entities[0], E::Line { a: DVec2::new(1.0, 1.0), b: DVec2::new(10.0, 1.0) });
    assert!(sk.constraints.contains(&Constraint::Coincident { a: end, b: Element::Segment { entity: 1, index: 0 } }));
    assert!(sk.constraints.iter().any(|c| matches!(c, Constraint::Horizontal { .. })), "it's still level");
    assert!(!sk.constraints.iter().any(|c| matches!(c, Constraint::Distance { .. })), "its length isn't 5 any more");
    // On to the circle: the old hold is let go.
    s.execute("extend", &json!({"entity": 0, "at": [9, 1]})).unwrap();
    let sk = s.active_sketch().unwrap().clone();
    assert!(sk.constraints.contains(&Constraint::Coincident { a: end, b: Element::Curve { entity: 2 } }));
    assert!(!sk.constraints.contains(&Constraint::Coincident { a: end, b: Element::Segment { entity: 1, index: 0 } }));
    let E::Line { b, .. } = sk.entities[0] else { panic!() };
    assert!(b.distance(DVec2::new(18.0, 1.0)) < 1e-6, "{b}");
    assert!(s.execute("extend", &json!({"entity": 2, "at": [22, 1]})).is_err());
}

#[test]
fn move_mirror_and_pattern_sketch_curves() {
    use glam::DVec2;
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xz"})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("circle", &json!({"center": [5, 0], "radius": 1})).unwrap();
    let sel =
        |s: &mut Session, e: u32| s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": sk.0, "entity": e}]})).unwrap();
    sel(&mut s, 0);
    // World x is the xz sketch's u axis; world z its v axis.
    s.execute("translate", &json!({"by": [1, 0, 2]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[0], SketchEntity::Circle { center: DVec2::new(6.0, 2.0), radius: 1.0 });
    s.execute("mirror", &json!({"origin": [0, 0, 0], "normal": [1, 0, 0]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[1], SketchEntity::Circle { center: DVec2::new(-6.0, 2.0), radius: 1.0 });
    sel(&mut s, 0);
    s.execute("pattern", &json!({"direction": [0, 0, 1], "spacing": 3, "count": 3})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities.len(), 4);
    sel(&mut s, 0);
    s.execute("pattern_circular", &json!({"origin": [0, 0, 0], "axis": [0, 1, 0], "count": 4})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities.len(), 7);
    // Turned about an axis across the sketch, the picked curve leaves for a sketch of its own on the turned plane.
    s.execute("rotate", &json!({"origin": [0, 0, 0], "axis": [1, 0, 0], "angle": 90})).unwrap();
    assert_eq!(s.doc.sketch(sk).unwrap().entities.len(), 6);
    let turned = s.active_sketch().unwrap();
    assert_ne!(turned.id, sk);
    assert_eq!(turned.entities.len(), 1);
    assert!(turned.plane.normal().cross(glam::DVec3::Z).length() < 1e-9, "the xz plane turned about x faces z");
}

#[test]
fn curves_moved_off_their_plane_take_a_plane_along() {
    use glam::DVec3;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("rectangle", &json!({"corner": [20, -10], "opposite": [40, 10]})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    let n = s.active_sketch().unwrap().entities.len() as u32;
    let circle = n - 1;
    let pick = |e: u32| json!({"kind": "sketch_entity", "sketch": sk.0, "entity": e});
    // In-plane moves of curves stay in the sketch's own step (no Movement step of their own).
    s.execute("select", &json!({"picks": [pick(circle)]})).unwrap();
    s.execute("translate", &json!({"by": [1, 0, 0]})).unwrap();
    assert_eq!(s.doc.history.len(), 1, "{:?}", s.doc.history.iter().map(|h| &h.label).collect::<Vec<_>>());
    // Only the circle lifted: it goes to a new sketch 8 mm up, which is now the open one; the rectangle stays.
    s.execute("select", &json!({"picks": [pick(circle)]})).unwrap();
    let out = s.execute("translate", &json!({"by": [0, 0, 8]})).unwrap();
    let new = s.active_sketch().unwrap();
    assert_ne!(new.id, sk);
    assert_eq!(out.value["name"], "Sketch 02");
    assert_eq!(new.entities.len(), 1);
    assert!((new.plane.origin - DVec3::new(0.0, 0.0, 8.0)).length() < 1e-9);
    assert_eq!(s.doc.sketch(sk).unwrap().entities.len(), n as usize - 1);
    assert!(s.selection.iter().all(|p| matches!(p, Pick::SketchEntity { sketch, .. } if *sketch == new.id)));
    let labels: Vec<String> = s.doc.history.iter().map(|h| h.label.clone()).collect();
    assert_eq!(labels, ["Sketch 01", "Sketch 02"]);
    // Undo puts the circle back; redo (a replay) makes the same new sketch again.
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.sketches.len(), 1);
    assert_eq!(s.doc.sketch(sk).unwrap().entities.len(), n as usize);
    s.execute("redo", &json!({})).unwrap();
    assert_eq!(s.doc.sketches.len(), 2);
    // A whole sketch picked (Items) lifts as one: its plane moves, no new sketch.
    let _ = s.execute("exit_sketching", &json!({}));
    s.execute("select", &json!({"picks": [{"kind": "sketch", "sketch": sk.0}]})).unwrap();
    s.execute("translate", &json!({"by": [0, 0, 3]})).unwrap();
    assert_eq!(s.doc.sketches.len(), 2);
    assert!((s.doc.sketch(sk).unwrap().plane.origin.z - 3.0).abs() < 1e-9);
    // And a region picked outside its sketch moves its curves in the plane.
    let before = s.doc.sketch(sk).unwrap().entities.clone();
    s.execute("select", &json!({"picks": [{"kind": "region", "sketch": sk.0, "region": 0}]})).unwrap();
    s.execute("translate", &json!({"by": [0, 5, 0]})).unwrap();
    assert_ne!(s.doc.sketch(sk).unwrap().entities, before);
    // Copy: lifted copies go to a new sketch and the originals stay; in the plane, the copies join the sketch.
    let count = s.doc.sketch(sk).unwrap().entities.len();
    s.execute("select", &json!({"picks": [{"kind": "sketch", "sketch": sk.0}]})).unwrap();
    s.execute("translate", &json!({"by": [0, 0, 6], "copy": true})).unwrap();
    assert_eq!(s.doc.sketches.len(), 3);
    assert_eq!(s.doc.sketch(sk).unwrap().entities.len(), count);
    assert!((s.doc.sketches[2].plane.origin.z - 9.0).abs() < 1e-9 && s.doc.sketches[2].entities.len() == count);
    s.execute("select", &json!({"picks": [{"kind": "sketch", "sketch": sk.0}]})).unwrap();
    s.execute("translate", &json!({"by": [50, 0, 0], "copy": true})).unwrap();
    assert_eq!(s.doc.sketch(sk).unwrap().entities.len(), count * 2);
}

#[test]
fn text_makes_regions() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    if !shapecraft_doc::text::available() {
        return;
    }
    s.execute("text", &json!({"at": [0, 0], "text": "Hi", "size": 20})).unwrap();
    // H is one region, i two (stem and dot).
    assert_eq!(s.active_sketch().unwrap().regions().len(), 3);
    assert!(s.execute("text", &json!({"at": [0, 0], "text": "   "})).is_err());
}

#[test]
fn offset_chain_keeps_picks_whose_place_matches_a_construction_curve() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-10, 0], "b": [-10, 1]})).unwrap();
    s.execute("make_construction", &json!({"entities": [0]})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
    s.execute("line", &json!({"a": [10, 0], "b": [10, 10]})).unwrap();
    s.execute("line", &json!({"a": [10, 10], "b": [0, 10]})).unwrap();
    s.execute("offset_edge", &json!({"entities": [1, 2, 3], "distance": 1})).unwrap();
    let entities = &s.active_sketch().unwrap().entities;
    assert_eq!(entities.len(), 7);
    assert!(entities[4..].iter().all(|e| matches!(e, SketchEntity::Line { .. })));
}

#[test]
fn chain_and_region_offsets() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 10], "b": [0, 0]})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
    let sk = s.active_sketch.unwrap().0;
    s.execute(
        "select",
        &json!({"picks": [{"kind": "sketch_entity", "sketch": sk, "entity": 0}, {"kind": "sketch_entity", "sketch": sk, "entity": 1}]}),
    )
    .unwrap();
    s.execute("offset_edge", &json!({"distance": 1})).unwrap();
    let ents = &s.active_sketch().unwrap().entities;
    assert_eq!(ents.len(), 4);
    // Joined at a sharp corner, not two separate parallels.
    let corner = glam::DVec2::new(1.0, 1.0);
    assert!(
        ents[2..].iter().all(|e| matches!(e, SketchEntity::Line { a, b } if a.distance(corner) < 1e-9 || b.distance(corner) < 1e-9)),
        "{ents:?}"
    );
    // A region's whole outline.
    s.execute("rectangle", &json!({"corner": [20, 0], "opposite": [30, 10]})).unwrap();
    let region = s.active_sketch().unwrap().regions()[0].index;
    s.execute("offset_edge", &json!({"region": region, "distance": 2})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities.len(), 12, "four new sides");
}

#[test]
fn moving_a_region_moves_its_curves() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("circle", &json!({"center": [30, 0], "radius": 2})).unwrap();
    let sk = s.active_sketch.unwrap().0;
    let sq = s.active_sketch().unwrap().regions().iter().max_by(|a, b| a.area.total_cmp(&b.area)).unwrap().index;
    assert_eq!(s.active_sketch().unwrap().region_entities(sq), vec![0, 1, 2, 3]);
    s.execute("select", &json!({"picks": [{"kind": "region", "sketch": sk, "region": sq}]})).unwrap();
    s.execute("translate", &json!({"by": [5, 0, 0]})).unwrap();
    let e = &s.active_sketch().unwrap().entities;
    assert_eq!(e[0], shapecraft_doc::SketchEntity::Line { a: glam::DVec2::new(5.0, 0.0), b: glam::DVec2::new(15.0, 0.0) });
    assert_eq!(e[4], shapecraft_doc::SketchEntity::Circle { center: glam::DVec2::new(30.0, 0.0), radius: 2.0 }, "the circle stays");
}

#[test]
fn scale_works_on_picked_sketch_curves() {
    use glam::DVec2;
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [10, 0], "radius": 2})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [4, 0]})).unwrap();
    let sk = s.active_sketch.unwrap().0;
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": sk, "entity": 0}]})).unwrap();
    // About its own middle by default: the circle stays put and grows.
    s.execute("scale", &json!({"factor": 2})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[0], SketchEntity::Circle { center: DVec2::new(10.0, 0.0), radius: 4.0 });
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": sk, "entity": 1}]})).unwrap();
    s.execute("scale", &json!({"factor": 0.5, "center": [0, 0, 0]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[1], SketchEntity::Line { a: DVec2::ZERO, b: DVec2::new(2.0, 0.0) });
}

#[test]
#[allow(clippy::panic)]
fn sketch_constraints_hold_through_edits() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [20, 0]})).unwrap();
    s.execute("line", &json!({"a": [0, 10], "b": [20, 13]})).unwrap();
    s.execute("circle", &json!({"center": [40, 40], "radius": 3})).unwrap();
    let id = s.active_sketch.unwrap();
    let sk = |s: &Session| s.doc.sketch(id).unwrap().clone();
    s.execute("constrain", &json!({"kind": "parallel", "entities": [0, 1]})).unwrap();
    let e = sk(&s).entities;
    assert_eq!(e[0], SketchEntity::Line { a: glam::DVec2::ZERO, b: glam::DVec2::new(20.0, 0.0) }, "the first pick holds still");
    assert!(shapecraft_doc::constraints::error(&e, &sk(&s).constraints) < 1e-6);
    assert!(s.execute("constrain", &json!({"kind": "parallel", "entities": [0, 1]})).is_err(), "no duplicates");

    // Tilting the first line drags the second along.
    s.execute("set_entity", &json!({"sketch": id.0, "entity": 0, "value": {"type": "line", "a": [0, 0], "b": [20, 5]}})).unwrap();
    let e = sk(&s).entities;
    assert!(shapecraft_doc::constraints::error(&e, &sk(&s).constraints) < 1e-6);
    let SketchEntity::Line { a, b } = e[1] else { panic!("still a line") };
    assert!(((b - a).normalize().y - glam::DVec2::new(20.0, 5.0).normalize().y).abs() < 1e-6);

    // Locked and perpendicular to a locked parallel line can't both hold.
    s.execute("constrain", &json!({"kind": "lock", "entities": [0]})).unwrap();
    s.execute("constrain", &json!({"kind": "lock", "entities": [1]})).unwrap();
    assert!(s.execute("constrain", &json!({"kind": "perpendicular", "entities": [0, 1]})).is_err());

    // Deleting the circle renumbers nothing the constraints use; deleting a line drops its constraints.
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": id.0, "entity": 2}]})).unwrap();
    s.execute("delete", &json!({})).unwrap();
    // (The first line, drawn from the origin, is held there too.)
    assert_eq!(sk(&s).constraints.len(), 4);
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": id.0, "entity": 0}]})).unwrap();
    s.execute("delete", &json!({})).unwrap();
    assert_eq!(sk(&s).constraints.len(), 1, "only the second line's lock is left");
    assert_eq!(sk(&s).constraints[0], shapecraft_doc::Constraint::Lock { entity: 0 });

    // Construction geometry makes no regions.
    s.execute("rectangle", &json!({"corner": [50, 0], "opposite": [60, 10]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().regions().len(), 1);
    s.execute("make_construction", &json!({"entities": [1]})).unwrap();
    assert!(s.active_sketch().unwrap().regions().is_empty());
    // Drawn in construction mode.
    s.execute("circle", &json!({"center": [80, 0], "radius": 2, "construction": true})).unwrap();
    assert!(s.active_sketch().unwrap().construction.contains(&5));
    assert!(s.active_sketch().unwrap().regions().is_empty());
}

#[test]
fn three_point_rectangles_turned_or_straight() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    // Turned: four lines in one step, closing a region of side × width.
    s.execute("rectangle", &json!({"points": [[0, 0], [10, 5], [8, 12]]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities.len(), 4);
    s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 2})).unwrap();
    assert!((volume(&mut s) - 160.0).abs() < 1e-6);
    s.execute("undo", &json!({})).unwrap();
    s.execute("undo", &json!({})).unwrap();
    assert!(s.active_sketch().unwrap().entities.is_empty());
    // Straight: four lines as well; a zero width is refused.
    s.execute("rectangle", &json!({"points": [[0, 0], [10, 0], [3, -4]]})).unwrap();
    let e = &s.active_sketch().unwrap().entities;
    assert!(e.len() == 4 && e.iter().all(|e| matches!(e, shapecraft_doc::SketchEntity::Line { .. })));
    assert!(shapecraft_doc::rectangle_loop(e, 0).is_some());
    assert!(s.execute("rectangle", &json!({"points": [[0, 0], [10, 0], [3, 0]]})).is_err());
    assert!(s.execute("rectangle", &json!({"points": [[0, 0], [0, 0], [3, 1]]})).is_err());
}

#[test]
fn rectangles_are_four_lines_resized_together() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let v = s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 4]})).unwrap().value;
    assert_eq!(v["entities"], json!([0, 1, 2, 3]));
    let id = s.active_sketch.unwrap();
    s.selection = (0..4).map(|entity| Pick::SketchEntity { sketch: id, entity }).collect();
    assert!((s.selection_length().unwrap() - 28.0).abs() < 1e-12);
    assert_eq!(s.selection_summary().as_deref(), Some("4 edges"));
    s.execute("arc", &json!({"a": [0, 10], "mid": [5, 15], "b": [10, 10]})).unwrap();
    s.selection = vec![Pick::SketchEntity { sketch: id, entity: 4 }];
    assert!((s.selection_length().unwrap() - std::f64::consts::PI * 5.0).abs() < 1e-9, "a half circle");
    s.execute("undo", &json!({})).unwrap();
    // One undo step resizes all four sides.
    let lines: Vec<serde_json::Value> = shapecraft_doc::SketchEntity::rectangle_lines(glam::DVec2::ZERO, glam::DVec2::new(12.0, 4.0))
        .iter()
        .enumerate()
        .map(|(i, e)| json!([i, e]))
        .collect();
    s.execute("set_entity", &json!({"sketch": id.0, "entities": lines})).unwrap();
    let e = &s.active_sketch().unwrap().entities;
    let f = shapecraft_doc::rectangle_frame(e, shapecraft_doc::rectangle_loop(e, 0).unwrap()).unwrap();
    assert!((f.width - 12.0).abs() < 1e-12);
    s.execute("undo", &json!({})).unwrap();
    let e = &s.active_sketch().unwrap().entities;
    let f = shapecraft_doc::rectangle_frame(e, shapecraft_doc::rectangle_loop(e, 2).unwrap()).unwrap();
    assert!((f.width - 10.0).abs() < 1e-12);
    assert_eq!(s.active_sketch().unwrap().regions().len(), 1);
}

#[test]
fn regions_split_by_a_line_extrude_as_one_solid() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-12, 3], "b": [12, 3]})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    let sk = s.active_sketch.unwrap();
    let picks: Vec<_> = (0..2).map(|r| json!({"kind": "region", "sketch": sk.0, "region": r})).collect();
    s.execute("select", &json!({"picks": picks})).unwrap();
    s.execute("extrude", &json!({"distance": 5})).unwrap();
    assert_eq!(s.doc.bodies.len(), 1);
    let b = &s.doc.bodies[0];
    // A plain cylinder: top, bottom and the round wall, with no wall or seam where the line was.
    assert_eq!(s.kernel.face_count(&b.shape).unwrap(), 3);
}

/// Two lines that don't touch: the angle is the one where they would meet, and the second line turns about its own
/// middle, its length kept (#171).
#[test]
#[allow(clippy::panic)]
fn an_angle_between_lines_apart_turns_the_second_about_its_middle() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [10, 0], "b": [40, 0]})).unwrap();
    s.execute("line", &json!({"a": [30, 5], "b": [60, 10]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.execute("constrain", &json!({"kind": "angle", "value": 50, "entities": [0, 1]})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    assert_eq!(sk.entities[0], SketchEntity::Line { a: glam::DVec2::new(10.0, 0.0), b: glam::DVec2::new(40.0, 0.0) });
    let SketchEntity::Line { a, b } = sk.entities[1] else { panic!("still a line") };
    assert!(a.midpoint(b).distance(glam::DVec2::new(45.0, 7.5)) < 1e-6, "about its middle: {a} {b}");
    assert!((a.distance(b) - 925f64.sqrt()).abs() < 1e-6, "its length kept: {a} {b}");
    assert!(((b - a).to_angle().to_degrees() - 50.0).abs() < 1e-6, "{a} {b}");
    assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-6);
    s.execute("constrain", &json!({"kind": "angle", "value": 70, "entities": [0, 1]})).unwrap();
    assert_eq!(s.doc.sketch(id).unwrap().constraints.len(), 1, "typed again, it's the same dimension");
}

#[test]
#[allow(clippy::panic)]
fn an_angle_dimension_turns_the_second_line_about_the_corner() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    // The corner observed in s15-006: 120.96° between a line to the left and one up to the right.
    s.execute("line", &json!({"a": [-30, 0], "b": [0, 0]})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [15, 25]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.execute("constrain", &json!({"kind": "angle", "value": 90, "entities": [0, 1]})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    assert_eq!(sk.entities[0], SketchEntity::Line { a: glam::DVec2::new(-30.0, 0.0), b: glam::DVec2::ZERO }, "the first pick holds still");
    let SketchEntity::Line { a, b } = sk.entities[1] else { panic!("still a line") };
    assert!(a.length() < 1e-9, "it turns about the shared corner");
    assert!((b.length() - 850f64.sqrt()).abs() < 1e-6, "keeps its length: {b}");
    assert!(b.x.abs() < 1e-6 && b.y > 0.0, "upright, on the side it was: {b}");
    assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-6);
    // The angle holds when the first line is tilted.
    s.execute("set_entity", &json!({"sketch": id.0, "entity": 0, "value": {"type": "line", "a": [-30, -10], "b": [0, 0]}})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-6);
    // A new value replaces it; nonsense is refused.
    s.execute("constrain", &json!({"kind": "angle", "value": 45, "entities": [0, 1]})).unwrap();
    assert_eq!(s.doc.sketch(id).unwrap().constraints.iter().filter(|c| matches!(c, shapecraft_doc::Constraint::Angle { .. })).count(), 1);
    for bad in [0.0, 180.0, -5.0, f64::NAN] {
        assert!(s.execute("constrain", &json!({"kind": "angle", "value": bad, "entities": [0, 1]})).is_err());
    }
}

#[allow(clippy::panic)]
fn ends_of(e: &shapecraft_doc::SketchEntity) -> (glam::DVec2, glam::DVec2) {
    let shapecraft_doc::SketchEntity::Line { a, b } = *e else { panic!("still a line") };
    (a, b)
}

fn sketch_error(s: &Session) -> f64 {
    let sk = s.doc.sketch(s.active_sketch.unwrap()).unwrap();
    shapecraft_doc::constraints::error(&sk.entities, &sk.constraints)
}

fn angle_between(first: &shapecraft_doc::SketchEntity, second: &shapecraft_doc::SketchEntity, value: f64) -> f64 {
    let (_, d1, d2) = shapecraft_doc::constraints::angle_rays(ends_of(first), ends_of(second), Some(value));
    shapecraft_doc::constraints::ray_angle(d1, d2).to_degrees()
}

#[test]
fn a_wide_angle_between_lines_apart_holds_and_survives_an_edit() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-20, 5], "b": [-5, 0]})).unwrap();
    s.execute("line", &json!({"a": [-2, 5], "b": [2, -15]})).unwrap();
    s.execute("constrain", &json!({"kind": "angle", "value": 150, "entities": [0, 1]})).unwrap();
    let sk = s.doc.sketch(s.active_sketch.unwrap()).unwrap();
    assert!((angle_between(&sk.entities[0], &sk.entities[1], 150.0) - 150.0).abs() < 1e-6);
    assert!(sketch_error(&s) < 1e-6);
    let id = s.active_sketch.unwrap();
    s.execute("set_entity", &json!({"sketch": id.0, "entity": 0, "value": {"type": "line", "a": [-20, 8], "b": [-5, 0]}})).unwrap();
    // Editing a line re-measures a kept angle; the sketch stays solved.
    assert!(sketch_error(&s) < 1e-6);
}

#[test]
fn a_wide_angle_between_lines_apart_is_kept_or_refused_never_shrinks_them() {
    for v in [170.0, 175.0, 179.0] {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
        s.execute("line", &json!({"a": [20, 5], "b": [20, -5]})).unwrap();
        if s.execute("constrain", &json!({"kind": "angle", "value": v, "entities": [0, 1]})).is_err() {
            continue;
        }
        let sk = s.doc.sketch(s.active_sketch.unwrap()).unwrap();
        let ((p0, p1), (q0, q1)) = (ends_of(&sk.entities[0]), ends_of(&sk.entities[1]));
        assert!((p0.distance(p1) - 10.0).abs() < 1e-6 && (q0.distance(q1) - 10.0).abs() < 1e-6, "{v}: lengths kept");
        assert!((angle_between(&sk.entities[0], &sk.entities[1], v) - v).abs() < 1e-6, "{v}: reads the value");
    }
}

#[test]
fn a_kept_angle_between_lines_apart_holds_when_the_first_line_is_resized() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-10, 0], "b": [0, 0]})).unwrap();
    s.execute("line", &json!({"a": [-10, 7], "b": [3, 2]})).unwrap();
    s.execute("constrain", &json!({"kind": "angle", "value": 30, "entities": [0, 1]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "value": 14, "entities": [0]})).unwrap();
    let sk = s.doc.sketch(s.active_sketch.unwrap()).unwrap();
    let (p0, p1) = ends_of(&sk.entities[0]);
    assert!((p0.distance(p1) - 14.0).abs() < 1e-6);
    assert!((angle_between(&sk.entities[0], &sk.entities[1], 30.0) - 30.0).abs() < 1e-6);
    assert!(sketch_error(&s) < 1e-6);
}

#[test]
fn point_distances_between_points_and_to_a_line() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
    s.execute("line", &json!({"a": [3, 8], "b": [12, 14]})).unwrap();
    let id = s.active_sketch.unwrap();
    // Two picked points (one end of each line): the second line moves to meet the distance.
    s.execute("select", &json!({"picks": [{"kind": "sketch_point", "sketch": id.0, "entity": 0, "index": 0}, {"kind": "sketch_point", "sketch": id.0, "entity": 1, "index": 0}]})).unwrap();
    s.execute("constrain", &json!({"kind": "point_distance", "value": 5})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    assert_eq!(sk.entities[0], SketchEntity::Line { a: glam::DVec2::ZERO, b: glam::DVec2::new(10.0, 0.0) }, "the first holds still");
    let SketchEntity::Line { a, .. } = sk.entities[1] else { panic!("still a line") };
    assert!((a.length() - 5.0).abs() < 1e-6, "{a}");
    // A point and a line: square to the line.
    s.execute("select", &json!({"picks": [{"kind": "sketch_point", "sketch": id.0, "entity": 1, "index": 1}, {"kind": "sketch_entity", "sketch": id.0, "entity": 0}]})).unwrap();
    s.execute("constrain", &json!({"kind": "point_distance", "value": 20})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-6);
    let (SketchEntity::Line { a: p0, b: p1 }, SketchEntity::Line { a: q0, b: q1 }) = (&sk.entities[0], &sk.entities[1]) else { panic!() };
    let d = (*q1 - *p0).perp_dot((*p1 - *p0).normalize()).abs();
    assert!((d - 20.0).abs() < 1e-6 && (q0.distance(*p0) - 5.0).abs() < 1e-6, "both kept: {d}");
    assert_eq!(sk.constraints.len(), 3, "the two distances and the first line's origin");
    // A new value replaces the old one; nonsense is refused.
    s.execute("constrain", &json!({"kind": "point_distance", "value": 15, "elements": [{"kind": "point", "entity": 1, "index": 1}, {"kind": "segment", "entity": 0, "index": 0}]})).unwrap();
    assert_eq!(s.doc.sketch(id).unwrap().constraints.len(), 3);
    for bad in [
        json!({"kind": "point_distance", "value": -1, "elements": [{"kind": "point", "entity": 0, "index": 0}, {"kind": "point", "entity": 1, "index": 0}]}),
        json!({"kind": "point_distance", "value": 3, "elements": [{"kind": "point", "entity": 0, "index": 9}, {"kind": "point", "entity": 1, "index": 0}]}),
        json!({"kind": "point_distance", "value": 3, "elements": [{"kind": "segment", "entity": 0, "index": 0}, {"kind": "point", "entity": 1, "index": 0}]}),
    ] {
        assert!(s.execute("constrain", &bad).is_err());
    }
}

/// A 200 × 100 rectangle (entities 0 bottom, 1 right, 2 top, 3 left) and an upright line 90 to its left (entity 4).
fn rectangle_and_line() -> (Session, shapecraft_doc::ItemId) {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [-40, 50], "opposite": [160, -50]})).unwrap();
    s.execute("line", &json!({"a": [-130, 50], "b": [-130, -50], "hold": true})).unwrap();
    let id = s.active_sketch.unwrap();
    (s, id)
}

/// Types a distance between lines `a` and `b`.
fn gap(s: &mut Session, a: u32, b: u32, value: f64) -> crate::Result<serde_json::Value> {
    let side = |entity| json!({"kind": "segment", "entity": entity, "index": 0});
    s.execute("constrain", &json!({"kind": "point_distance", "value": value, "elements": [side(a), side(b)]})).map(|o| o.value)
}

/// The x of line `k`, which is upright.
fn upright(s: &Session, k: usize) -> f64 {
    let shapecraft_doc::SketchEntity::Line { a, b } = s.active_sketch().unwrap().entities[k] else { panic!("{k} is no line") };
    assert!((a.x - b.x).abs() < 1e-5, "line {k} isn't upright: {a} {b}");
    a.x
}

/// The sketch's distances from points or lines, and how many Parallel constraints tie lines 3 and 4.
fn distances_and_parallels(s: &Session) -> (Vec<shapecraft_doc::Constraint>, usize) {
    use shapecraft_doc::Constraint as C;
    let cs = &s.active_sketch().unwrap().constraints;
    let ties = |c: &&C| matches!(c, C::Parallel { .. }) && c.entities() == [3, 4].into();
    (cs.iter().filter(|c| matches!(c, C::PointDistance { .. })).cloned().collect(), cs.iter().filter(ties).count())
}

#[test]
fn a_distance_between_two_edges_moves_the_second() {
    use shapecraft_doc::{Constraint as C, Element as E};
    let (mut s, id) = rectangle_and_line();
    let before = s.active_sketch().unwrap().clone();
    s.selection = [4, 3].map(|entity| Pick::SketchEntity { sketch: id, entity }).to_vec();
    s.execute("constrain", &json!({"kind": "point_distance", "value": 100})).unwrap();
    for (k, x) in [(4, -130.0), (3, -30.0), (1, 160.0)] {
        assert!((upright(&s, k) - x).abs() < 1e-5, "line {k} at {}", upright(&s, k));
    }
    let side = |entity| E::Segment { entity, index: 0 };
    assert_eq!(distances_and_parallels(&s), (vec![C::PointDistance { a: side(4), b: side(3), value: 100.0, spot: None }], 1));
    s.execute("undo", &json!({})).unwrap();
    let after = s.active_sketch().unwrap();
    assert_eq!((&after.entities, &after.constraints), (&before.entities, &before.constraints), "one undo takes it all back");
}

#[test]
fn retyping_an_edge_distance_replaces_it() {
    let (mut s, _) = rectangle_and_line();
    gap(&mut s, 4, 3, 100.0).unwrap();
    gap(&mut s, 3, 4, 60.0).unwrap();
    assert!((upright(&s, 3) + 30.0).abs() < 1e-5 && (upright(&s, 4) + 90.0).abs() < 1e-5, "{} {}", upright(&s, 3), upright(&s, 4));
    let (distances, parallels) = distances_and_parallels(&s);
    assert_eq!((distances.len(), parallels), (1, 1), "{distances:?}");
}

#[test]
fn an_edge_distance_replaces_one_from_an_end() {
    use shapecraft_doc::{Constraint as C, Element as E};
    let (mut s, _) = rectangle_and_line();
    s.execute("constrain", &json!({"kind": "parallel", "entities": [4, 3]})).unwrap();
    let from_end = json!([{"kind": "point", "entity": 4, "index": 0}, {"kind": "segment", "entity": 3, "index": 0}]);
    s.execute("constrain", &json!({"kind": "point_distance", "value": 100, "elements": from_end})).unwrap();
    gap(&mut s, 4, 3, 70.0).unwrap();
    assert!((upright(&s, 3) + 60.0).abs() < 1e-5, "{}", upright(&s, 3));
    let side = |entity| E::Segment { entity, index: 0 };
    assert_eq!(distances_and_parallels(&s), (vec![C::PointDistance { a: side(4), b: side(3), value: 70.0, spot: None }], 1));
}

/// The corner may be the end of the side that meets the edge there.
#[test]
fn an_edge_distance_replaces_one_from_a_shared_corner() {
    use shapecraft_doc::{Constraint as C, Element as E};
    let (mut s, _) = rectangle_and_line();
    s.execute("constrain", &json!({"kind": "parallel", "entities": [4, 3]})).unwrap();
    // The top's end is the near side's upper corner.
    let from_corner = json!([{"kind": "point", "entity": 2, "index": 1}, {"kind": "segment", "entity": 4, "index": 0}]);
    s.execute("constrain", &json!({"kind": "point_distance", "value": 90, "elements": from_corner})).unwrap();
    gap(&mut s, 4, 3, 70.0).unwrap();
    assert!((upright(&s, 4) + 130.0).abs() < 1e-5 && (upright(&s, 3) + 60.0).abs() < 1e-5, "{} {}", upright(&s, 4), upright(&s, 3));
    let side = |entity| E::Segment { entity, index: 0 };
    assert_eq!(distances_and_parallels(&s), (vec![C::PointDistance { a: side(4), b: side(3), value: 70.0, spot: None }], 1));
}

/// Without its Parallel constraint a kept distance lets the lines turn; typing it again straightens them.
#[test]
fn a_kept_edge_distance_is_retyped_after_its_lines_turn() {
    use shapecraft_doc::{Constraint as C, Element as E, constraints::line_gap};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [0, 20]})).unwrap();
    s.execute("line", &json!({"a": [15, 0], "b": [15, 30]})).unwrap();
    let id = s.active_sketch.unwrap();
    gap(&mut s, 0, 1, 15.0).unwrap();
    let parallel = s.active_sketch().unwrap().constraints.iter().position(|c| matches!(c, C::Parallel { .. })).unwrap();
    s.execute("delete_constraint", &json!({"index": parallel})).unwrap();
    s.execute("set_entity", &json!({"sketch": id.0, "entity": 1, "value": {"type": "line", "a": [12, 0], "b": [22, 30]}})).unwrap();
    let between = |s: &Session| {
        let side = |entity| E::Segment { entity, index: 0 };
        line_gap(&s.active_sketch().unwrap().entities, side(0), side(1))
    };
    assert_eq!(between(&s), None, "turned");
    gap(&mut s, 0, 1, 12.0).unwrap();
    assert!(between(&s).is_some_and(|d| (d - 12.0).abs() < 1e-5), "{:?}", between(&s));
}

#[test]
fn opposite_sides_of_a_rectangle_take_a_distance() {
    let (mut s, _) = rectangle_and_line();
    gap(&mut s, 3, 1, 150.0).unwrap();
    assert!((upright(&s, 3) + 40.0).abs() < 1e-5 && (upright(&s, 1) - 110.0).abs() < 1e-5, "{} {}", upright(&s, 3), upright(&s, 1));
    // Its width is a dimension already: another value is refused.
    let (mut s, _) = rectangle_and_line();
    s.execute("constrain", &json!({"kind": "distance", "value": 200, "entities": [0]})).unwrap();
    let before = s.active_sketch().unwrap().clone();
    let refused = gap(&mut s, 3, 1, 150.0).unwrap_err().to_string();
    assert!(refused.contains("conflicts"), "{refused}");
    let after = s.active_sketch().unwrap();
    assert_eq!((&after.entities, &after.constraints), (&before.entities, &before.constraints));
}

#[test]
fn a_locked_second_edge_stays() {
    let (mut s, _) = rectangle_and_line();
    s.execute("constrain", &json!({"kind": "lock", "entities": [4]})).unwrap();
    gap(&mut s, 3, 4, 100.0).unwrap();
    assert!((upright(&s, 4) + 130.0).abs() < 1e-5 && (upright(&s, 3) + 30.0).abs() < 1e-5, "{} {}", upright(&s, 4), upright(&s, 3));
}

#[test]
fn edge_distances_need_two_parallel_lines() {
    let (mut s, _) = rectangle_and_line();
    let before = s.active_sketch().unwrap().constraints.clone();
    for (a, b, value) in [(4, 0, 10.0), (4, 4, 10.0), (4, 3, 0.0), (4, 3, -5.0), (4, 3, f64::NAN)] {
        assert!(gap(&mut s, a, b, value).is_err(), "{a} to {b}: {value}");
    }
    assert_eq!(s.active_sketch().unwrap().constraints, before);
}

#[test]
fn a_sketch_mirror_stays_linked_to_its_axis() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, -10], "b": [0, 10]})).unwrap();
    s.execute("line", &json!({"a": [2, 0], "b": [6, 4]})).unwrap();
    s.execute("circle", &json!({"center": [5, -5], "radius": 1})).unwrap();
    let id = s.active_sketch.unwrap();
    s.execute(
        "select",
        &json!({"picks": [{"kind": "sketch_entity", "sketch": id.0, "entity": 1}, {"kind": "sketch_entity", "sketch": id.0, "entity": 2}]}),
    )
    .unwrap();
    s.execute("mirror", &json!({"origin": [0, 0, 0], "normal": [1, 0, 0]})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    assert_eq!(sk.entities.len(), 5);
    let sym = sk.constraints.iter().filter(|c| matches!(c, shapecraft_doc::Constraint::Symmetric { .. })).count();
    assert_eq!(sym, 3, "two line ends and the circle's center");
    assert!(sk.constraints.iter().any(|c| matches!(c, shapecraft_doc::Constraint::Equal { .. })));
    // Moving the original drags its mirror image along.
    s.execute("set_entity", &json!({"sketch": id.0, "entity": 1, "value": {"type": "line", "a": [3, 0], "b": [6, 4]}})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    let SketchEntity::Line { a, .. } = sk.entities[3] else { panic!("the mirrored line") };
    assert!(a.x < -2.5, "followed: {a}");
    assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-6);
}

#[test]
fn an_offset_stays_parallel_or_concentric() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
    s.execute("circle", &json!({"center": [20, 0], "radius": 3})).unwrap();
    let id = s.active_sketch.unwrap();
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": id.0, "entity": 0}]})).unwrap();
    s.execute("offset_edge", &json!({"distance": 2})).unwrap();
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": id.0, "entity": 1}]})).unwrap();
    s.execute("offset_edge", &json!({"distance": 1})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    let kinds: Vec<&str> = sk.constraints.iter().map(|c| c.label()).collect();
    // The line drawn from the origin stays on it.
    assert_eq!(kinds, vec!["Coincident", "Parallel", "Distance", "Concentric"]);
    // Turning the line turns its offset too.
    s.execute("set_entity", &json!({"sketch": id.0, "entity": 0, "value": {"type": "line", "a": [0, 0], "b": [10, 5]}})).unwrap();
    let sk = s.doc.sketch(id).unwrap().clone();
    assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-6);
}

#[test]
fn a_vertical_distance_type_sets_only_the_lines_height() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [30, 20]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "value": 8, "along": "vertical", "entities": [0]})).unwrap();
    let Some(shapecraft_doc::SketchEntity::Line { a, b }) = s.doc.sketches[0].entities.first().cloned() else { panic!("no line") };
    assert!(((b.y - a.y).abs() - 8.0).abs() < 1e-6, "{a} {b}");
    assert!(s.execute("constrain", &json!({"kind": "distance", "value": 8, "along": "sideways", "entities": [0]})).is_err());
}

/// A sketch says where its axes point, and `x_dir` turns them.
#[test]
fn sketch_returns_its_frame_and_takes_x_dir() {
    let mut s = super::session();
    let out = s.execute("sketch", &serde_json::json!({"origin": [0, 0, 5], "normal": [0, 0, 1]})).unwrap();
    assert_eq!(out.value["normal"], serde_json::json!([0.0, 0.0, 1.0]));
    let out = s.execute("sketch", &serde_json::json!({"origin": [0, 0, 5], "normal": [0, 0, 1], "x_dir": [1, 0, 0.3]})).unwrap();
    assert_eq!(out.value["x"], serde_json::json!([1.0, 0.0, 0.0]));
    assert_eq!(out.value["y"], serde_json::json!([0.0, 1.0, 0.0]));
    assert!(s.execute("sketch", &serde_json::json!({"origin": [0, 0, 0], "normal": [0, 0, 1], "x_dir": [0, 0, 2]})).is_err());
}

/// inspect says how regions nest: the ring between two rectangles has a hole, the middle sits inside it.
#[test]
fn inspect_reports_region_nesting() {
    let mut s = super::session();
    s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
    s.execute("rectangle", &serde_json::json!({"corner": [5, 5], "opposite": [15, 15]})).unwrap();
    s.execute("rectangle", &serde_json::json!({"corner": [40, 0], "opposite": [50, 10]})).unwrap();
    let v = s.execute("inspect", &serde_json::json!({})).unwrap().value;
    let regions = v["sketches"][0]["regions"].as_array().unwrap().clone();
    assert_eq!(regions.len(), 3);
    let ring = regions.iter().find(|r| (r["area_mm2"].as_f64().unwrap() - 300.0).abs() < 1e-6).unwrap();
    let middle =
        regions.iter().find(|r| (r["area_mm2"].as_f64().unwrap() - 100.0).abs() < 1e-6 && r["center"][0].as_f64().unwrap() < 30.0).unwrap();
    let lone = regions.iter().find(|r| r["center"][0].as_f64().unwrap() > 30.0).unwrap();
    assert_eq!(ring["holes"], 1);
    assert!(ring["inside"].is_null());
    assert_eq!(middle["holes"], 0);
    assert_eq!(middle["inside"], ring["region"]);
    assert_eq!(lone["holes"], 0);
    assert!(lone["inside"].is_null());
}

/// The counters of "o" and "d" are regions inside their letters; the letters themselves sit inside nothing.
#[test]
fn text_counters_sit_inside_their_letters() {
    let mut s = super::session();
    s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
    s.execute("text", &serde_json::json!({"at": [0, 0], "text": "Nod", "size": 20})).unwrap();
    let v = s.execute("inspect", &serde_json::json!({})).unwrap().value;
    let regions = v["sketches"][0]["regions"].as_array().unwrap().clone();
    let solid: Vec<_> = regions.iter().filter(|r| r["inside"].is_null()).collect();
    let counters: Vec<_> = regions.iter().filter(|r| !r["inside"].is_null()).collect();
    assert_eq!(solid.len(), 3, "{regions:?}");
    assert_eq!(counters.len(), 2, "{regions:?}");
    assert_eq!(solid.iter().filter(|r| r["holes"] == 1).count(), 2);
}

/// inspect narrows to one sketch or body, and can leave the face lists out.
#[test]
fn inspect_filters() {
    let mut s = super::session();
    s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &serde_json::json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
    let sk = s.active_sketch.unwrap().0;
    let body = s.execute("extrude", &serde_json::json!({"sketch": sk, "region": 0, "distance": 5})).unwrap().value["body"].clone();
    let v = s.execute("inspect", &serde_json::json!({"sketch": sk})).unwrap().value;
    assert_eq!(v["sketches"].as_array().map(Vec::len), Some(1));
    assert_eq!(v["bodies"].as_array().map(Vec::len), Some(0));
    let v = s.execute("inspect", &serde_json::json!({"body": body, "faces": false})).unwrap().value;
    assert_eq!(v["bodies"].as_array().map(Vec::len), Some(1));
    assert_eq!(v["bodies"][0]["faces"].as_array().map(Vec::len), Some(0));
    assert_eq!(v["bodies"][0]["face_count"], 6);
    assert!(s.execute("inspect", &serde_json::json!({"body": 999})).is_err());
}

/// A copied sketch comes back whole, in place, named like a copied body, and a second copy gets the next number (#37).
#[test]
fn duplicate_sketch_copies_a_whole_sketch() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 3})).unwrap();
    s.execute("line", &json!({"a": [5, 0], "b": [9, 0]})).unwrap();
    let k = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let out = s.execute("duplicate_sketch", &json!({"sketch": k.0})).unwrap().value;
    let copy = shapecraft_doc::ItemId(out["sketch"].as_u64().unwrap());
    assert_eq!(out["name"], "Sketch 01 (1)");
    let (a, b) = (s.doc.sketch(k).unwrap(), s.doc.sketch(copy).unwrap());
    assert_eq!(a.entities, b.entities);
    assert_eq!(a.plane, b.plane);
    assert_eq!(s.selection, vec![shapecraft_doc::Pick::Sketch { sketch: copy }]);
    let again = s.execute("duplicate_sketch", &json!({"sketch": k.0})).unwrap().value;
    assert_eq!(again["name"], "Sketch 01 (2)");
    // One undo takes the last copy back.
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc.sketches.len(), 2);
}

/// #49: one letter of a text picks the whole text, every letter and none of the counters, beside a rectangle that
/// isn't part of it; extruding that pick gives one body per letter with the holes kept.
#[test]
fn select_text_takes_every_letter_but_no_counters() {
    let mut s = super::session();
    if !shapecraft_doc::text::available() {
        return;
    }
    s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &serde_json::json!({"center": [30, -40], "size": [40, 10]})).unwrap();
    s.execute("text", &serde_json::json!({"at": [0, 0], "text": "OBA", "size": 20})).unwrap();
    let sk = s.active_sketch.unwrap();
    s.execute("exit_sketching", &serde_json::json!({})).unwrap();
    let all = s.doc.sketch(sk).unwrap().regions().len();
    assert_eq!(all, 1 + 3 + 4, "rectangle, three letters, four counters");
    // Any letter: the O's region is the one with the most area left of x = 15.
    let o = s
        .doc
        .sketch(sk)
        .unwrap()
        .regions()
        .iter()
        .filter(|r| r.centroid.x < 15.0 && r.centroid.y > -20.0)
        .max_by(|a, b| a.area.total_cmp(&b.area))
        .unwrap()
        .index;
    let v = s.execute("select_text", &serde_json::json!({"sketch": sk.0, "region": o})).unwrap().value;
    assert_eq!(v["regions"].as_array().unwrap().len(), 3, "{v}");
    assert_eq!(s.selection.len(), 3);
    // From a pick too.
    s.selection = vec![shapecraft_doc::Pick::Region { sketch: sk, region: o }];
    s.execute("select_text", &serde_json::json!({})).unwrap();
    assert_eq!(s.selection.len(), 3);
    // The rectangle is no text.
    let rect = s.doc.sketch(sk).unwrap().regions().iter().find(|r| r.centroid.y < -30.0).unwrap().index;
    assert!(s.execute("select_text", &serde_json::json!({"sketch": sk.0, "region": rect})).is_err());
}

/// Offset Edge on the edges of a body lying on the open sketch's plane (a board's outline): only their offset goes
/// into the sketch, the four sides joined as one rectangle 1 mm in.
#[test]
fn offset_edge_takes_body_edges_on_the_sketch_plane() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 20]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 5})).unwrap();
    let body = s.doc.bodies[0].id;
    let top = (0..6).find(|&f| s.kernel.face_plane(&s.doc.bodies[0].shape, f).unwrap().is_some_and(|p| p.origin.z > 4.9)).unwrap();
    s.execute("sketch", &json!({"body": body.0, "face": top})).unwrap();
    let sketch = s.active_sketch.unwrap();
    let m = s.doc.bodies[0].mesh.clone();
    let edges: Vec<serde_json::Value> = (0..m.edges.len())
        .filter(|&k| m.edges[k].iter().all(|p| (p[2] - 5.0).abs() < 1e-4))
        .map(|k| json!({"body": body.0, "edge": m.edge_ids[k]}))
        .collect();
    assert_eq!(edges.len(), 4);
    s.execute("offset_edge", &json!({"edges": edges, "distance": -1})).unwrap();
    let sk = s.doc.sketch(sketch).unwrap();
    assert_eq!(sk.entities.len(), 4, "only the offset, not the edges themselves");
    let mut lens: Vec<f64> = sk.entities.iter().map(|e| e.outline()[0].distance(*e.outline().last().unwrap())).collect();
    lens.sort_by(f64::total_cmp);
    assert!((lens[0] - 8.0).abs() < 1e-6 && (lens[3] - 18.0).abs() < 1e-6, "{lens:?}");
    // An edge off the plane is refused.
    let side = (0..m.edges.len()).find(|&k| m.edges[k].iter().any(|p| p[2] < 1.0)).unwrap();
    let off = json!([{"body": body.0, "edge": s.doc.bodies[0].mesh.edge_ids[side]}]);
    assert!(s.execute("offset_edge", &json!({"edges": off, "distance": 1})).is_err());
}

/// #112: a sketch on a face whose face goes away upstream (the profile under it deleted in the past) stays where it
/// was, as observed, instead of failing and refusing to open again.
#[test]
fn a_sketch_whose_face_went_away_stays_and_opens() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 30]})).unwrap();
    let sk1 = s.active_sketch.unwrap();
    let out = s.execute("extrude", &json!({"sketch": sk1.0, "region": 0, "distance": 10})).unwrap();
    let (body, top) = (out.value["body"].as_u64().unwrap(), out.value["face"].as_u64().unwrap());
    s.execute("sketch", &json!({"body": body, "face": top})).unwrap();
    let sk2 = s.active_sketch.unwrap();
    let plane = s.doc.sketch(sk2).unwrap().plane;
    s.execute("circle", &json!({"center": [3, 2], "radius": 4})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let sketch_step = |s: &Session| s.doc.history.iter().position(|h| h.sketch == Some(sk2)).unwrap();
    // The first sketch's rectangle goes: no body, no face for the second sketch.
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    s.execute(
        "select",
        &json!({"picks": (0..4).map(|e| json!({"kind": "sketch_entity", "sketch": sk1.0, "entity": e})).collect::<Vec<_>>()}),
    )
    .unwrap();
    s.execute("delete", &json!({})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let k = sketch_step(&s);
    assert!(s.doc.history[k].error.is_none(), "{:?}", s.doc.history[k].error);
    let sk = s.doc.sketch(sk2).expect("still in the model");
    assert!(sk.plane.origin.distance(plane.origin) < 1e-9 && sk.entities.len() == 1, "where it was, with its circle");
    s.execute("edit_sketch_step", &json!({"step": k})).unwrap();
    assert_eq!(s.active_sketch, Some(sk2));
}

#[test]
fn a_sketch_edited_in_the_past_again_and_again_stays_editable() {
    // #112: edit an earlier sketch, delete curves, leave; again with a new line; the third time the sketch step
    // came back as failed ("isn't in the model") and couldn't be opened again.
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [40, 30]})).unwrap();
    let sk1 = s.active_sketch.unwrap();
    s.execute("extrude", &json!({"sketch": sk1.0, "region": 0, "distance": 10})).unwrap();
    let faces = s.execute("inspect", &json!({"faces": true})).unwrap().value["bodies"][0]["faces"].clone();
    let face = faces
        .as_array()
        .unwrap()
        .iter()
        .position(|f| f.to_string().contains("\"z\"") || f["normal"][2].as_f64().is_some_and(|z| z > 0.99))
        .unwrap_or(1);
    s.execute("sketch", &json!({"body": s.doc.bodies[0].id.0, "face": face})).unwrap();
    let sk2 = s.active_sketch.unwrap();
    s.execute("rectangle", &json!({"corner": [5, 5], "opposite": [15, 15]})).unwrap();
    s.execute("circle", &json!({"center": [25, 20], "radius": 4})).unwrap();
    s.execute("line", &json!({"a": [2, 25], "b": [12, 28]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": sk2.0, "region": 0, "distance": 5})).unwrap();
    let step = || 2;
    let ok = |s: &Session| s.doc.history.iter().all(|h| h.error.is_none());
    for round in 0..4 {
        s.execute("edit_sketch_step", &json!({"step": step()})).unwrap_or_else(|e| panic!("round {round}: {e}"));
        let n = s.doc.sketch(sk2).unwrap().entities.len();
        if round == 1 {
            s.execute("line", &json!({"a": [30, 2], "b": [38, 8]})).unwrap();
        }
        s.execute(
            "select",
            &json!({"picks": [{"kind": "sketch_entity", "sketch": sk2.0, "entity": n.min(s.doc.sketch(sk2).unwrap().entities.len()) - 1}]}),
        )
        .unwrap();
        s.execute("delete", &json!({})).unwrap();
        s.execute("exit_sketching", &json!({})).unwrap();
        assert!(
            s.doc.history[step()].error.is_none(),
            "round {round}: {:?}",
            s.doc.history.iter().map(|h| (&h.label, &h.error)).collect::<Vec<_>>()
        );
        let _ = ok(&s);
    }
}

/// Horizontal/Vertical on two picked points lines them up across the sketch; the first stays put.
#[test]
fn horizontal_vertical_lines_up_two_points() {
    use shapecraft_doc::{Constraint, Element};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 1]})).unwrap();
    s.execute("line", &json!({"a": [12, 3], "b": [14, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    // The first line's far end, then the second line's start: more side by side than stacked → level.
    s.selection = vec![Pick::SketchPoint { sketch: id, entity: 0, index: 1 }, Pick::SketchPoint { sketch: id, entity: 1, index: 0 }];
    s.execute("constrain", &json!({"kind": "horizontal_vertical"})).unwrap();
    let sk = s.active_sketch().unwrap().clone();
    let pt = |e: u32, i: u32| shapecraft_doc::constraints::points(&sk.entities[e as usize])[i as usize];
    assert!((pt(0, 1).y - pt(1, 0).y).abs() < 1e-6, "level: {:?}", sk.entities);
    assert!((pt(0, 1) - glam::DVec2::new(5.0, 1.0)).length() < 1e-6, "the first stays");
    assert!(sk.constraints.iter().any(|c| matches!(c, Constraint::HorizontalPoints { a: Element::Point { entity: 0, .. }, .. })));
    // Stacked points go vertical.
    s.execute("line", &json!({"a": [30, 0], "b": [31, 20]})).unwrap();
    s.execute("line", &json!({"a": [40, 0], "b": [33, 40]})).unwrap();
    s.selection = vec![Pick::SketchPoint { sketch: id, entity: 2, index: 1 }, Pick::SketchPoint { sketch: id, entity: 3, index: 1 }];
    s.execute("constrain", &json!({"kind": "horizontal_vertical"})).unwrap();
    let sk = s.active_sketch().unwrap().clone();
    let pt = |e: u32, i: u32| shapecraft_doc::constraints::points(&sk.entities[e as usize])[i as usize];
    assert!((pt(2, 1).x - pt(3, 1).x).abs() < 1e-6, "one above the other: {:?}", sk.entities);
}

/// Coincident with picked points (#114): two points meet; a point and a line put the point on the line; a point and a
/// circle put it on the circle. Midpoint takes a point and a line.
#[test]
fn coincident_and_midpoint_take_picked_points() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 1]})).unwrap();
    s.execute("line", &json!({"a": [12, 3], "b": [14, 9]})).unwrap();
    s.execute("line", &json!({"a": [0, 20], "b": [20, 20]})).unwrap();
    s.execute("circle", &json!({"center": [40, 0], "radius": 5})).unwrap();
    s.execute("line", &json!({"a": [50, 3], "b": [60, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    let pt =
        |s: &Session, e: u32, i: u32| shapecraft_doc::constraints::points(&s.active_sketch().unwrap().entities[e as usize])[i as usize];
    // Two points.
    s.selection = vec![Pick::SketchPoint { sketch: id, entity: 0, index: 1 }, Pick::SketchPoint { sketch: id, entity: 1, index: 0 }];
    s.execute("constrain", &json!({"kind": "coincident"})).unwrap();
    assert!((pt(&s, 0, 1) - pt(&s, 1, 0)).length() < 1e-6);
    // A point onto a line: it lands at y = 20.
    s.selection = vec![Pick::SketchPoint { sketch: id, entity: 1, index: 1 }, Pick::SketchEntity { sketch: id, entity: 2 }];
    s.execute("constrain", &json!({"kind": "coincident"})).unwrap();
    assert!((pt(&s, 1, 1).y - 20.0).abs() < 1e-6, "{:?}", pt(&s, 1, 1));
    // A point onto a circle (picked line first, point second works too).
    s.selection = vec![Pick::SketchEntity { sketch: id, entity: 3 }, Pick::SketchPoint { sketch: id, entity: 4, index: 0 }];
    s.execute("constrain", &json!({"kind": "coincident"})).unwrap();
    assert!((pt(&s, 4, 0).distance(glam::DVec2::new(40.0, 0.0)) - 5.0).abs() < 1e-6, "{:?}", pt(&s, 4, 0));
    // Midpoint: the far end of the last line goes to the middle of the long line.
    s.selection = vec![Pick::SketchPoint { sketch: id, entity: 4, index: 1 }, Pick::SketchEntity { sketch: id, entity: 2 }];
    s.execute("constrain", &json!({"kind": "midpoint"})).unwrap();
    let mid = (pt(&s, 2, 0) + pt(&s, 2, 1)) / 2.0;
    assert!((pt(&s, 4, 1) - mid).length() < 1e-6, "{:?} vs {mid:?}", pt(&s, 4, 1));
}

/// The rectangle line 0 belongs to: its width, height and middle.
fn rect_of(s: &Session) -> (f64, f64, glam::DVec2) {
    let es = &s.active_sketch().unwrap().entities;
    let f = shapecraft_doc::rectangle_frame(es, shapecraft_doc::rectangle_loop(es, 0).unwrap()).unwrap();
    let [p0, _, p2, _] = f.corners();
    (f.width, f.height, (p0 + p2) / 2.0)
}

/// The origin picked with a rectangle's middle, in either order: Coincident brings the rectangle onto the origin,
/// whole, and keeps the origin as the side that holds.
#[test]
fn coincident_with_the_picked_origin_and_a_center() {
    use shapecraft_doc::{Constraint, Element};
    for origin_first in [true, false] {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [30, 20], "size": [40, 30]})).unwrap();
        let id = s.active_sketch.unwrap();
        let (o, c) = (Pick::SketchOrigin { sketch: id }, Pick::SketchCenter { sketch: id, entity: 0 });
        s.selection = if origin_first { vec![o, c] } else { vec![c, o] };
        s.execute("constrain", &json!({"kind": "coincident"})).unwrap();
        let (w, h, m) = rect_of(&s);
        assert!((w - 40.0).abs() < 1e-6 && (h - 30.0).abs() < 1e-6 && m.length() < 1e-6, "{w} × {h} at {m}");
        assert!(
            matches!(
                s.active_sketch().unwrap().constraints.last(),
                Some(Constraint::Coincident { a: Element::Center { .. }, b: Element::Origin { .. } })
            ),
            "{:?}",
            s.active_sketch().unwrap().constraints.last()
        );
    }
}

/// Four lines drawn one by one make a rectangle too; its middle moved onto the origin, it stays one.
#[test]
fn four_loose_lines_stay_a_rectangle_when_their_center_moves() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    for (a, b) in [([10, 5], [30, 5]), ([30, 5], [30, 15]), ([30, 15], [10, 15]), ([10, 15], [10, 5])] {
        s.execute("line", &json!({"a": a, "b": b})).unwrap();
    }
    let id = s.active_sketch.unwrap();
    s.selection = vec![Pick::SketchCenter { sketch: id, entity: 0 }, Pick::SketchOrigin { sketch: id }];
    s.execute("constrain", &json!({"kind": "coincident"})).unwrap();
    let (w, h, m) = rect_of(&s);
    assert!((w - 20.0).abs() < 1e-6 && (h - 10.0).abs() < 1e-6 && m.length() < 1e-6, "{w} × {h} at {m}");
}

#[test]
fn midpoint_horizontal_and_distance_with_the_origin_and_a_center() {
    let pt = |s: &Session, e: usize, i: usize| shapecraft_doc::constraints::points(&s.active_sketch().unwrap().entities[e])[i];
    // A line's middle onto the origin.
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [10, 5], "b": [30, 5]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.selection = vec![Pick::SketchOrigin { sketch: id }, Pick::SketchEntity { sketch: id, entity: 0 }];
    s.execute("constrain", &json!({"kind": "midpoint"})).unwrap();
    assert!(((pt(&s, 0, 0) + pt(&s, 0, 1)) / 2.0).length() < 1e-6, "{:?}", s.active_sketch().unwrap().entities);
    // A point level with the origin, then 25 from it.
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [10, 1], "b": [20, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.selection = vec![Pick::SketchOrigin { sketch: id }, Pick::SketchPoint { sketch: id, entity: 0, index: 0 }];
    s.execute("constrain", &json!({"kind": "horizontal_vertical"})).unwrap();
    assert!(pt(&s, 0, 0).y.abs() < 1e-6, "{:?}", pt(&s, 0, 0));
    s.execute("constrain", &json!({"kind": "point_distance", "value": 25})).unwrap();
    assert!((pt(&s, 0, 0).length() - 25.0).abs() < 1e-6, "{:?}", pt(&s, 0, 0));
    // A rectangle's middle level with the origin.
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [10, 3], "opposite": [40, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.selection = vec![Pick::SketchOrigin { sketch: id }, Pick::SketchCenter { sketch: id, entity: 0 }];
    s.execute("constrain", &json!({"kind": "horizontal_vertical"})).unwrap();
    let (w, h, m) = rect_of(&s);
    assert!(m.y.abs() < 1e-6 && (w - 30.0).abs() < 1e-6 && (h - 6.0).abs() < 1e-6, "{w} × {h} at {m}");
}

#[test]
fn the_origin_alone_or_twice_is_refused() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [10, 1], "b": [20, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    let before = s.active_sketch().unwrap().constraints.clone();
    let o = Pick::SketchOrigin { sketch: id };
    s.selection = vec![o];
    assert!(s.execute("constrain", &json!({"kind": "coincident"})).is_err());
    s.selection = vec![o, o];
    for p in [json!({"kind": "coincident"}), json!({"kind": "horizontal_vertical"}), json!({"kind": "point_distance", "value": 5})] {
        assert!(s.execute("constrain", &p).is_err(), "{p}");
    }
    assert_eq!(s.active_sketch().unwrap().constraints, before);
}

/// Deleting a side of a rectangle whose middle is constrained or marked drops both.
#[test]
fn deleting_a_side_drops_its_center_constraint_and_start() {
    use shapecraft_doc::Element;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [30, 20], "size": [40, 30]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.selection = vec![Pick::SketchOrigin { sketch: id }, Pick::SketchCenter { sketch: id, entity: 0 }];
    s.execute("constrain", &json!({"kind": "coincident"})).unwrap();
    s.doc.sketch_mut(id).unwrap().starts = vec![Element::Center { lines: [0, 1, 2, 3] }];
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": id.0, "entity": 2}]})).unwrap();
    s.execute("delete", &json!({})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert!(!sk.constraints.iter().any(|c| c.elements().iter().any(|e| matches!(e, Element::Center { .. }))), "{:?}", sk.constraints);
    assert!(sk.starts.is_empty(), "{:?}", sk.starts);
}

#[test]
fn origin_and_center_picks_go_with_what_they_name() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [30, 20], "size": [40, 30]})).unwrap();
    let id = s.active_sketch.unwrap();
    // The rectangle taken back with the selection kept: its middle goes from the selection, the origin stays.
    s.selection = vec![Pick::SketchCenter { sketch: id, entity: 0 }, Pick::SketchOrigin { sketch: id }];
    assert!(s.drop_last_step());
    assert_eq!(s.selection, vec![Pick::SketchOrigin { sketch: id }]);
    // The sketch taken back: the origin goes too.
    assert!(s.drop_last_step());
    assert!(s.doc.sketch(id).is_none());
    assert!(s.selection.is_empty(), "{:?}", s.selection);
}

/// Each rectangle remembers the point it was started from: a center rectangle its middle, a corner rectangle its
/// first corner, a 3-point rectangle its first point.
#[test]
fn rectangles_record_where_they_were_started() {
    use shapecraft_doc::{Element, constraints::point_of};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [30, 20], "size": [40, 30]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().starts, vec![Element::Center { lines: [0, 1, 2, 3] }]);
    let last = |s: &Session| {
        let sk = s.active_sketch().unwrap();
        point_of(&sk.entities, *sk.starts.last().unwrap()).unwrap()
    };
    s.execute("rectangle", &json!({"corner": [20, 30], "opposite": [10, 10]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().starts.len(), 2);
    assert!(last(&s).distance(glam::DVec2::new(20.0, 30.0)) < 1e-9, "{:?}", last(&s));
    s.execute("rectangle", &json!({"points": [[50, 0], [60, 0], [60, 5]]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().starts.len(), 3);
    assert!(last(&s).distance(glam::DVec2::new(50.0, 0.0)) < 1e-9, "{:?}", last(&s));
}

/// A shape started on the origin is held there unless `anchor` is off: a center rectangle by its middle.
#[test]
fn drawing_from_the_origin_anchors_only_with_anchor_on() {
    use shapecraft_doc::{Constraint, Element};
    let on_origin = |s: &Session| {
        s.active_sketch()
            .unwrap()
            .constraints
            .iter()
            .filter(|c| matches!(c, Constraint::Coincident { b: Element::Origin { .. }, .. }))
            .count()
    };
    let fresh = || {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s
    };
    let mut s = fresh();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30]})).unwrap();
    assert!(
        s.active_sketch()
            .unwrap()
            .constraints
            .iter()
            .any(|c| matches!(c, Constraint::Coincident { a: Element::Center { .. }, b: Element::Origin { .. } })),
        "{:?}",
        s.active_sketch().unwrap().constraints
    );
    let mut s = fresh();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30], "anchor": false})).unwrap();
    assert_eq!(on_origin(&s), 0);
    let mut s = fresh();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10], "anchor": false})).unwrap();
    assert_eq!(on_origin(&s), 0);
    let mut s = fresh();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 5]})).unwrap();
    assert_eq!(on_origin(&s), 1, "as today");
}

/// Review: trimming a side away renumbers the later curves; a later rectangle's start mark follows them.
#[test]
fn trimming_keeps_later_start_marks_on_their_rectangles() {
    use shapecraft_doc::constraints::point_of;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    s.execute("rectangle", &json!({"corner": [30, 0], "opposite": [40, 10]})).unwrap();
    s.execute("trim", &json!({"entity": 0, "at": [5, 0]})).unwrap();
    let sk = s.active_sketch().unwrap();
    let last = sk.starts.last().copied().unwrap();
    assert_eq!(point_of(&sk.entities, last), Some(glam::DVec2::new(30.0, 0.0)), "{:?} {:?}", sk.starts, sk.entities);
}

/// Review: a corner rectangle that loses a side loses its start mark too (spec: a rectangle broken apart loses it).
#[test]
fn a_corner_rectangle_broken_apart_loses_its_mark() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
    let id = s.active_sketch.unwrap();
    // Line 2 runs from (10,10) to (0,10): it doesn't hold the start corner (0,0).
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": id.0, "entity": 2}]})).unwrap();
    s.execute("delete", &json!({})).unwrap();
    assert!(s.active_sketch().unwrap().starts.is_empty(), "{:?}", s.active_sketch().unwrap().starts);
}

/// Review: a rectangle's middle with its own corner or side would flatten it; refused.
#[test]
fn a_center_with_its_own_corner_or_side_is_refused() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [10, 3], "opposite": [40, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    let c = Pick::SketchCenter { sketch: id, entity: 0 };
    let before = s.active_sketch().unwrap().entities.clone();
    for (picks, kind) in [
        (vec![c, Pick::SketchPoint { sketch: id, entity: 2, index: 0 }], "horizontal_vertical"),
        (vec![c, Pick::SketchPoint { sketch: id, entity: 2, index: 0 }], "coincident"),
        (vec![c, Pick::SketchEntity { sketch: id, entity: 2 }], "midpoint"),
        (vec![c, Pick::SketchEntity { sketch: id, entity: 2 }], "coincident"),
    ] {
        s.selection = picks;
        assert!(s.execute("constrain", &json!({"kind": kind})).is_err(), "{kind}");
        assert_eq!(s.active_sketch().unwrap().entities, before, "{kind}");
    }
}

/// Review: moving any side of a rectangle held at the origin by its middle lets go of the origin, as moving the
/// side it was numbered by does.
#[test]
fn moving_any_side_lets_a_center_go_of_the_origin() {
    use shapecraft_doc::{Constraint, Element};
    for side in [0u32, 2] {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30]})).unwrap();
        let id = s.active_sketch.unwrap();
        s.selection = (0..4)
            .map(|entity| Pick::SketchEntity { sketch: id, entity })
            .filter(|p| matches!(p, Pick::SketchEntity { entity, .. } if *entity == side))
            .collect();
        s.execute("translate", &json!({"by": [5, 0, 0]})).unwrap();
        let held = s
            .active_sketch()
            .unwrap()
            .constraints
            .iter()
            .any(|c| matches!(c, Constraint::Coincident { a: Element::Center { .. }, b: Element::Origin { .. } }));
        assert!(!held, "side {side}: {:?}", s.active_sketch().unwrap().constraints);
    }
}

#[test]
fn horizontal_on_a_joined_line_keeps_its_corners() {
    // #114: a closed chain drawn by clicks (ends share spots, no constraints); levelling one side moves its
    // neighbours' ends with it.
    use shapecraft_doc::SketchEntity as E;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 1]})).unwrap();
    s.execute("line", &json!({"a": [10, 1], "b": [4, 8]})).unwrap();
    s.execute("line", &json!({"a": [4, 8], "b": [0, 0]})).unwrap();
    s.execute("constrain", &json!({"kind": "horizontal_vertical", "entities": [0]})).unwrap();
    let es = s.active_sketch().unwrap().entities.clone();
    let (E::Line { a: a0, b: b0 }, E::Line { a: a1, b: b1 }, E::Line { a: a2, b: b2 }) = (&es[0], &es[1], &es[2]) else { panic!() };
    assert!((a0.y - b0.y).abs() < 1e-6, "level: {a0} {b0}");
    assert!(b0.distance(*a1) < 1e-6 && b1.distance(*a2) < 1e-6 && b2.distance(*a0) < 1e-6, "corners stay joined: {es:?}");
    assert!(b1.distance(glam::DVec2::new(4.0, 8.0)) < 1e-6, "the far corner didn't need to move");
}

#[test]
fn a_tangent_line_ends_where_it_touches_the_circle() {
    // #120: the line's nearer end is the touching point, so its length follows the circle.
    use glam::DVec2;
    use shapecraft_doc::SketchEntity as E;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 5], "b": [10, 6]})).unwrap();
    s.execute("circle", &json!({"center": [12, 0], "radius": 2})).unwrap();
    s.execute("constrain", &json!({"kind": "tangent", "entities": [0, 1]})).unwrap();
    let es = s.active_sketch().unwrap().entities.clone();
    let (E::Line { a, b }, E::Circle { center, radius }) = (&es[0], &es[1]) else { panic!() };
    assert_eq!((*a, *b), (DVec2::new(0.0, 5.0), DVec2::new(10.0, 6.0)), "the line was picked first: it holds still");
    assert!((b.distance(*center) - radius).abs() < 1e-6, "the line ends on the circle: {b} {center} {radius}");
    let d = *b - *a;
    let foot = *a + d * (*center - *a).dot(d) / d.length_squared();
    assert!(foot.distance(*b) < 1e-5, "and touches it there: {foot} {b}");
}

#[test]
fn a_tangent_arc_ends_on_the_circles_it_touches() {
    // #124: an arc made tangent to two locked circles ends at the touching points, and keeps them through a new
    // radius.
    use shapecraft_doc::SketchEntity as E;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
    s.execute("circle", &json!({"center": [77, 0], "radius": 17.5})).unwrap();
    s.execute("constrain", &json!({"kind": "lock", "entities": [0]})).unwrap();
    s.execute("constrain", &json!({"kind": "lock", "entities": [1]})).unwrap();
    s.execute("arc", &json!({"a": [-3, 13], "mid": [40, 28], "b": [80, 20]})).unwrap();
    s.execute("constrain", &json!({"kind": "tangent", "entities": [2, 0]})).unwrap();
    s.execute("constrain", &json!({"kind": "tangent", "entities": [2, 1]})).unwrap();
    let check = |s: &Session, r: Option<f64>| {
        let es = &s.active_sketch().unwrap().entities;
        let E::Arc { a, b, .. } = es[2] else { panic!() };
        let (c, radius) = shapecraft_doc::constraints::curve(&es[2]).unwrap();
        assert!((a.length() - 10.0).abs() < 1e-5, "the start is on the small circle: {a}");
        assert!((b.distance(glam::DVec2::new(77.0, 0.0)) - 17.5).abs() < 1e-5, "the end is on the big one: {b}");
        assert!((c.distance(glam::DVec2::ZERO) - (radius - 10.0)).abs() < 1e-5, "and touches it: {c} {radius}");
        if let Some(r) = r {
            assert!((radius - r).abs() < 1e-5, "radius {radius}");
        }
    };
    check(&s, None);
    s.execute("constrain", &json!({"kind": "radius", "entities": [2], "value": 60})).unwrap();
    check(&s, Some(60.0));
}

/// #125: a closed chain's offset goes inwards for a negative distance, filleted or not, and outwards for a positive.
#[test]
fn a_closed_chain_offsets_inwards_when_negative() {
    use shapecraft_doc::SketchEntity;
    let bounds = |ents: &[SketchEntity]| {
        let pts: Vec<glam::DVec2> = ents.iter().flat_map(shapecraft_doc::constraints::points).collect();
        let max = pts.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p.x));
        let min = pts.iter().fold(f64::INFINITY, |m, p| m.min(p.x));
        (min, max)
    };
    for fillet in [false, true] {
        for d in [-2.0, 2.0] {
            let mut s = session();
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30]})).unwrap();
            if fillet {
                s.execute("sketch_fillet", &json!({"entities": [0, 1, 2, 3], "radius": 3})).unwrap();
            }
            let n = s.active_sketch().unwrap().entities.len();
            s.execute("offset_edge", &json!({"entities": (0..n).collect::<Vec<_>>(), "distance": d})).unwrap();
            let ents = &s.active_sketch().unwrap().entities;
            let (min, max) = bounds(&ents[n..]);
            assert!((max - (20.0 + d)).abs() < 1e-6 && (min + 20.0 + d).abs() < 1e-6, "fillet {fillet}, {d}: {min} {max}");
        }
    }
}

/// An open chain (a side, a round corner and the next side) offsets to its left for a positive distance and to its right
/// for a negative one, seen along its first curve, and its dimension holds on either side.
#[test]
fn an_open_chain_offsets_to_the_side_its_sign_says() {
    use shapecraft_doc::SketchEntity;
    use shapecraft_doc::constraints::Constraint;
    for first_turned in [false, true] {
        for d in [-1.6, 1.6] {
            let mut s = session();
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            let (a, b) = if first_turned { ([0.0, 6.3], [0.0, 17.9]) } else { ([0.0, 17.9], [0.0, 6.3]) };
            s.execute("line", &json!({"a": a, "b": b})).unwrap();
            let mid = 6.3 - 6.3 * std::f64::consts::FRAC_1_SQRT_2;
            s.execute("arc", &json!({"a": [0, 6.3], "mid": [mid, mid], "b": [6.3, 0]})).unwrap();
            s.execute("line", &json!({"a": [6.3, 0], "b": [17.9, 0]})).unwrap();
            s.execute("offset_edge", &json!({"entities": [0, 1, 2], "distance": d, "dimension": true})).unwrap();
            let sk = s.active_sketch().unwrap();
            // Towards the arc's center when positive, unless the first line runs the other way.
            let at = if first_turned { -d } else { d };
            let made = &sk.entities[3..];
            let what = format!("first turned {first_turned}, {d}: {made:?}");
            assert_eq!(made.len(), 3, "{what}");
            for e in made {
                match e {
                    SketchEntity::Line { a, b } => {
                        let on = |p: f64, q: f64| (p - at).abs() < 1e-6 && (q - at).abs() < 1e-6;
                        assert!(on(a.x, b.x) || on(a.y, b.y), "{what}");
                    }
                    SketchEntity::Arc { a, mid, b } => {
                        let (c, r) = shapecraft_doc::circle_through(*a, *mid, *b).unwrap();
                        assert!(c.distance(glam::DVec2::splat(6.3)) < 1e-6 && (r - (6.3 - at)).abs() < 1e-6, "{what}");
                    }
                    _ => panic!("{what}"),
                }
            }
            let held =
                |c: &Constraint| matches!(c, Constraint::Offset { pairs, value, .. } if pairs.len() == 3 && (value - 1.6).abs() < 1e-9);
            assert!(sk.constraints.iter().any(held), "{what}");
            assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-6, "{what}");
        }
    }
}

/// Turning a chain's first curve and the distance's sign together gives the same copy, also when the distance is more than
/// the arc's radius and its two sides meet in a corner.
#[test]
fn an_open_chain_turned_with_its_sign_offsets_the_same() {
    for d in [1.6, 7.0] {
        let copy = |turned: bool| {
            let mut s = session();
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            let (a, b) = if turned { ([0.0, 6.3], [0.0, 17.9]) } else { ([0.0, 17.9], [0.0, 6.3]) };
            s.execute("line", &json!({"a": a, "b": b})).unwrap();
            let mid = 6.3 - 6.3 * std::f64::consts::FRAC_1_SQRT_2;
            s.execute("arc", &json!({"a": [0, 6.3], "mid": [mid, mid], "b": [6.3, 0]})).unwrap();
            s.execute("line", &json!({"a": [6.3, 0], "b": [17.9, 0]})).unwrap();
            s.execute("offset_edge", &json!({"entities": [0, 1, 2], "distance": if turned { -d } else { d }})).unwrap();
            let mut ends: Vec<_> = s.active_sketch().unwrap().entities[3..]
                .iter()
                .map(|e| {
                    let o = e.outline();
                    let (p, q) = (o[0], o[o.len() - 1]);
                    if (p.x, p.y) < (q.x, q.y) { [p, q] } else { [q, p] }
                })
                .collect();
            ends.sort_by(|p, q| (p[0].x + p[1].x).total_cmp(&(q[0].x + q[1].x)));
            ends
        };
        let (one, other) = (copy(false), copy(true));
        assert_eq!(one.len(), if d > 6.3 { 2 } else { 3 }, "{d}: {one:?}");
        assert_eq!(one.len(), other.len(), "{d}: {one:?} {other:?}");
        assert!(one.iter().zip(&other).all(|(p, q)| p[0].distance(q[0]) < 1e-6 && p[1].distance(q[1]) < 1e-6), "{d}: {one:?} {other:?}");
    }
}

/// Two joined edges of a body on the sketch's plane offset to opposite sides for opposite distances.
#[test]
fn two_body_edges_offset_to_either_side() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 20]})).unwrap();
    s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 5})).unwrap();
    let body = s.doc.bodies[0].id;
    let m = s.doc.bodies[0].mesh.clone();
    let on = |axis: usize| (0..m.edges.len()).find(|&k| m.edges[k].iter().all(|p| p[2].abs() < 1e-4 && p[axis].abs() < 1e-4)).unwrap();
    let edges: Vec<_> = [on(0), on(1)].iter().map(|&k| json!({"body": body.0, "edge": m.edge_ids[k]})).collect();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("offset_edge", &json!({"edges": edges, "distance": 1})).unwrap();
    s.execute("offset_edge", &json!({"edges": edges, "distance": -1})).unwrap();
    let ents = &s.active_sketch().unwrap().entities;
    assert_eq!(ents.len(), 4, "{ents:?}");
    // The corner of each copy: the end its two lines share.
    let corner = |pair: &[shapecraft_doc::SketchEntity]| {
        let (p, q) = (pair[0].outline(), pair[1].outline());
        p.iter().copied().find(|a| q.iter().any(|b| a.distance(*b) < 1e-6)).unwrap()
    };
    let (one, other) = (corner(&ents[..2]), corner(&ents[2..]));
    assert!((one + other).length() < 1e-6 && (one.x.abs() - 1.0).abs() < 1e-6 && (one.y - one.x).abs() < 1e-6, "{one} {other}");
}

/// #125: the four fillets of a rectangle take a new radius together, as observed: the sides stay straight on their
/// lines and the outline keeps its size; the arcs stay tangent and equal.
#[test]
fn a_rectangles_fillets_take_a_new_radius_together() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30]})).unwrap();
    s.execute("sketch_fillet", &json!({"entities": [0, 1, 2, 3], "radius": 3})).unwrap();
    let held = s.active_sketch().unwrap().constraints.clone();
    let sk = s.active_sketch().unwrap();
    assert!(shapecraft_doc::constraints::error(&sk.entities, &held) < 1e-9, "every constraint holds after the fillet: {held:?}");
    assert_eq!(held.iter().filter(|c| matches!(c, shapecraft_doc::Constraint::Tangent { .. })).count(), 8, "{held:?}");
    assert_eq!(held.iter().filter(|c| matches!(c, shapecraft_doc::Constraint::Equal { .. })).count(), 3);
    s.execute("fillet_radius", &json!({"entity": 4, "radius": 6})).unwrap();
    let ents = s.active_sketch().unwrap().entities.clone();
    for e in &ents {
        match *e {
            SketchEntity::Line { a, b } => {
                assert!((a.x - b.x).abs() < 1e-9 || (a.y - b.y).abs() < 1e-9, "a side tilted: {e:?}");
                assert!(a.x.abs().max(a.y.abs()) > 13.9 && (a.x.abs() - 20.0).abs().min((a.y.abs() - 15.0).abs()) < 1e-9, "{e:?}");
            }
            SketchEntity::Arc { .. } => {
                let (_, r) = shapecraft_doc::constraints::curve(e).unwrap();
                assert!((r - 6.0).abs() < 1e-9, "every fillet follows: {e:?}");
            }
            _ => {}
        }
    }
    let pts: Vec<glam::DVec2> = ents.iter().flat_map(shapecraft_doc::constraints::points).collect();
    let max_x = pts.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p.x));
    assert!((max_x - 20.0).abs() < 1e-9, "the outline keeps its size: {max_x}");
    // Too big for the sides: refused, nothing changes.
    assert!(s.execute("fillet_radius", &json!({"entity": 4, "radius": 16})).is_err());
    assert!(s.execute("fillet_radius", &json!({"entity": 0, "radius": 1})).is_err(), "a line isn't a fillet");
}

/// #127: Chamfer cuts a rectangle's corners straight, the sides staying on their lines, and the region still closes.
#[test]
fn a_rectangles_corners_chamfer_straight() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30]})).unwrap();
    let out = s.execute("sketch_chamfer", &json!({"entities": [0, 1, 2, 3], "distance": 3, "distance2": 5})).unwrap();
    assert_eq!(out.value["cuts"], 4);
    let sk = s.active_sketch().unwrap();
    assert!(shapecraft_doc::constraints::error(&sk.entities, &sk.constraints) < 1e-9, "{:?}", sk.constraints);
    for e in &sk.entities[4..] {
        let SketchEntity::Line { a, b } = *e else { panic!("{e:?}") };
        let d = (b - a).abs();
        assert!(((d.x - 3.0).abs() < 1e-9 && (d.y - 5.0).abs() < 1e-9) || ((d.x - 5.0).abs() < 1e-9 && (d.y - 3.0).abs() < 1e-9), "{e:?}");
    }
    // The outline is still one closed region: 40×30 less four 3×5 corners.
    s.execute("sketch_finish", &json!({})).ok();
    let area: f64 = s.doc.sketches[0].regions().iter().map(|r| r.area).sum();
    assert!((area - (1200.0 - 4.0 * 7.5)).abs() < 1e-6, "{area}");
}

/// The contributor's tab on a disc (2026-12-12): 0 the circle, 1 a locked center line, 2 the top line from the circle,
/// 3 the upright edge, 4 the bottom line back to the circle, symmetric to 2. Corners are only drawn together.
fn tab_on_a_disc(sized: bool) -> Session {
    let mut s = session();
    let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).map(|_| ()).unwrap();
    run("sketch", json!({"plane": "xy"}));
    run("circle", json!({"center": [0, 0], "radius": 61}));
    run("line", json!({"a": [0, 0], "b": [125, 0]}));
    run("line", json!({"a": [(61f64 * 61.0 - 225.0).sqrt(), 15], "b": [95, 15]}));
    run("line", json!({"a": [95, 15], "b": [95, -9]}));
    run("line", json!({"a": [95, -9], "b": [(61f64 * 61.0 - 81.0).sqrt(), -9]}));
    if sized {
        run("constrain", json!({"kind": "radius", "value": 61, "entities": [0]}));
    }
    for e in [1, 2, 4] {
        run("constrain", json!({"kind": "horizontal_vertical", "entities": [e]}));
    }
    run("constrain", json!({"kind": "lock", "entities": [1]}));
    for (entity, index) in [(2, 0), (4, 1)] {
        let end = json!({"kind": "point", "entity": entity, "index": index});
        run("constrain", json!({"kind": "coincident", "elements": [end, {"kind": "curve", "entity": 0}]}));
    }
    run("constrain", json!({"kind": "symmetry", "entities": [2, 4, 1]}));
    s
}

/// A line of the active sketch.
fn line_at(s: &Session, k: usize) -> (glam::DVec2, glam::DVec2) {
    let shapecraft_doc::SketchEntity::Line { a, b } = s.active_sketch().unwrap().entities[k] else { panic!("{k} isn't a line") };
    (a, b)
}

#[test]
fn a_typed_length_leaves_the_circle_and_its_neighbours_follow() {
    use glam::DVec2;
    for sized in [false, true] {
        let mut s = tab_on_a_disc(sized);
        let disc = s.active_sketch().unwrap().entities[0].clone();
        s.execute("constrain", &json!({"kind": "distance", "value": 32, "entities": [3]})).unwrap();
        assert_eq!(s.active_sketch().unwrap().entities[0], disc, "the circle doesn't move (sized: {sized})");
        let x = (61f64 * 61.0 - 256.0).sqrt();
        let near = |p: DVec2, q: DVec2| assert!(p.distance(q) < 1e-5, "{p} isn't {q} (sized: {sized})");
        let (top, edge, bottom) = (line_at(&s, 2), line_at(&s, 3), line_at(&s, 4));
        near(top.0, DVec2::new(x, 16.0));
        near(top.1, DVec2::new(95.0, 16.0));
        near(edge.0, top.1);
        near(edge.1, DVec2::new(95.0, -16.0));
        near(bottom.0, edge.1);
        near(bottom.1, DVec2::new(x, -16.0));
    }
}

#[test]
fn a_lines_start_stays_when_its_length_is_typed() {
    use glam::DVec2;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [10, 10], "b": [20, 10]})).unwrap();
    for value in [30.0, 12.0] {
        s.execute("constrain", &json!({"kind": "distance", "value": value, "entities": [0]})).unwrap();
        let (a, b) = line_at(&s, 0);
        assert!(a.distance(DVec2::new(10.0, 10.0)) < 1e-5 && b.distance(DVec2::new(10.0 + value, 10.0)) < 1e-5, "{a} {b}");
    }
}

/// A level line across a circle of radius 10, both ends held on it.
fn chord(sized: bool) -> Session {
    let mut s = session();
    let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).map(|_| ()).unwrap();
    run("sketch", json!({"plane": "xy"}));
    run("circle", json!({"center": [0, 0], "radius": 10}));
    run("line", json!({"a": [-6, 8], "b": [6, 8]}));
    run("constrain", json!({"kind": "horizontal_vertical", "entities": [1]}));
    for index in [0, 1] {
        let end = json!({"kind": "point", "entity": 1, "index": index});
        run("constrain", json!({"kind": "coincident", "elements": [end, {"kind": "curve", "entity": 0}]}));
    }
    if sized {
        run("constrain", json!({"kind": "radius", "value": 10, "entities": [0]}));
    }
    s
}

#[test]
fn a_circle_without_a_size_grows_only_when_nothing_else_fits() {
    let mut s = chord(false);
    let disc = s.active_sketch().unwrap().entities[0].clone();
    s.execute("constrain", &json!({"kind": "distance", "value": 16, "entities": [1]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[0], disc, "16 fits across it");
    // 30 is wider than the circle: only a bigger circle can take it.
    s.execute("constrain", &json!({"kind": "distance", "value": 30, "entities": [1]})).unwrap();
    let (a, b) = line_at(&s, 1);
    assert!((a.distance(b) - 30.0).abs() < 1e-5);
    assert!(shapecraft_doc::constraints::curve(&s.active_sketch().unwrap().entities[0]).unwrap().1 > 15.0 - 1e-5);
}

#[test]
fn a_length_that_cant_be_met_changes_nothing() {
    let mut s = chord(true);
    let before = s.active_sketch().unwrap().clone();
    let e = s.execute("constrain", &json!({"kind": "distance", "value": 30, "entities": [1]})).unwrap_err();
    assert!(e.to_string().contains("conflicts with the sketch's other constraints"), "{e}");
    let after = s.active_sketch().unwrap();
    assert_eq!(after.entities, before.entities);
    assert_eq!(after.constraints, before.constraints);
}

#[test]
fn levelling_a_held_line_leaves_the_circle() {
    let mut s = session();
    let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).map(|_| ()).unwrap();
    run("sketch", json!({"plane": "xy"}));
    run("circle", json!({"center": [0, 0], "radius": 61}));
    run("line", json!({"a": [95, -9], "b": [(61f64 * 61.0 - 9.4 * 9.4).sqrt(), -9.4]}));
    let end = json!({"kind": "point", "entity": 1, "index": 1});
    run("constrain", json!({"kind": "coincident", "elements": [end, {"kind": "curve", "entity": 0}]}));
    let disc = s.active_sketch().unwrap().entities[0].clone();
    s.execute("constrain", &json!({"kind": "horizontal_vertical", "entities": [1]})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[0], disc);
    let (a, b) = line_at(&s, 1);
    assert!((a.y - b.y).abs() < 1e-5 && (b.length() - 61.0).abs() < 1e-5, "{a} {b}");
}

#[test]
fn constraining_a_held_end_leaves_its_circle() {
    let end = |entity, index| json!({"kind": "point", "entity": entity, "index": index});
    let on_disc = (61f64 * 61.0 - 9.4 * 9.4).sqrt();
    for more in [json!({"kind": "horizontal_vertical"}), json!({"kind": "coincident"}), json!({"kind": "point_distance", "value": 62})] {
        let mut s = session();
        let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).map(|_| ()).unwrap();
        run("sketch", json!({"plane": "xy"}));
        run("circle", json!({"center": [0, 0], "radius": 61}));
        run("line", json!({"a": [95, -9], "b": [on_disc, -9.4]}));
        run("line", json!({"a": [120, 20], "b": [140, 30]}));
        run("constrain", json!({"kind": "coincident", "elements": [end(1, 1), {"kind": "curve", "entity": 0}]}));
        let disc = s.active_sketch().unwrap().entities[0].clone();
        let mut p = more.clone();
        p["elements"] = json!([end(2, 0), end(1, 1)]);
        s.execute("constrain", &p).unwrap();
        assert_eq!(s.active_sketch().unwrap().entities[0], disc, "{more}");
        assert!((line_at(&s, 1).1.length() - 61.0).abs() < 1e-5, "{more}");
    }
}

#[test]
fn a_picked_circle_still_moves_to_the_first_one() {
    let mut s = session();
    let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).map(|_| ()).unwrap();
    run("sketch", json!({"plane": "xy"}));
    run("circle", json!({"center": [50, 0], "radius": 10}));
    run("line", json!({"a": [60, 0], "b": [90, 5]}));
    run("circle", json!({"center": [40, 25], "radius": 3}));
    let end = json!({"kind": "point", "entity": 1, "index": 0});
    run("constrain", json!({"kind": "coincident", "elements": [end, {"kind": "curve", "entity": 0}]}));
    run("constrain", json!({"kind": "concentric", "entities": [2, 0]}));
    let center = |k: usize| shapecraft_doc::constraints::curve(&s.active_sketch().unwrap().entities[k]).unwrap().0;
    assert!(center(2).distance(glam::DVec2::new(40.0, 25.0)) < 1e-9, "the first one picked holds still");
    assert!(center(0).distance(center(2)) < 1e-5, "the held circle comes to it");
}

/// What the point `index` of `entity` is held on.
fn held_on(s: &Session, entity: u32, index: u32) -> Vec<shapecraft_doc::Element> {
    let end = shapecraft_doc::Element::Point { entity, index };
    let on = |c: &shapecraft_doc::Constraint| match *c {
        shapecraft_doc::Constraint::Coincident { a, b } if a == end => Some(b),
        _ => None,
    };
    s.active_sketch().unwrap().constraints.iter().filter_map(on).collect()
}

#[test]
fn drawn_ends_are_held_on_the_curve_they_touch() {
    use shapecraft_doc::Element as El;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [50, 0], "radius": 10})).unwrap();
    s.execute("line", &json!({"a": [60, 0], "b": [90, 5], "hold": true})).unwrap();
    assert_eq!(held_on(&s, 1, 0), vec![El::Curve { entity: 0 }]);
    assert_eq!(held_on(&s, 1, 1), vec![], "its other end touches nothing");
    // From that line's end (a join, not a hold) onto the circle.
    s.execute("arc", &json!({"a": [90, 5], "mid": [70, 25], "b": [50, 10], "hold": true})).unwrap();
    assert_eq!(held_on(&s, 2, 0), vec![]);
    assert_eq!(held_on(&s, 2, 1), vec![El::Curve { entity: 0 }]);
    // Onto the middle of a line.
    s.execute("line", &json!({"a": [75, 2.5], "b": [75, -20], "hold": true})).unwrap();
    assert_eq!(held_on(&s, 3, 0), vec![El::Segment { entity: 1, index: 0 }]);
    // Without "hold", as scripts draw it: nothing.
    s.execute("line", &json!({"a": [40, 0], "b": [20, 5]})).unwrap();
    assert_eq!(held_on(&s, 4, 0), vec![]);
}

#[test]
fn an_end_drawn_on_a_crossing_is_held_on_both_curves() {
    use shapecraft_doc::Element as El;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [50, 0], "radius": 10})).unwrap();
    s.execute("line", &json!({"a": [30, 0], "b": [90, 0]})).unwrap();
    s.execute("line", &json!({"a": [60, 0], "b": [70, 30], "hold": true})).unwrap();
    assert_eq!(held_on(&s, 2, 0), vec![El::Curve { entity: 0 }, El::Segment { entity: 1, index: 0 }]);
}

#[test]
fn an_end_held_on_the_origin_is_held_once() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-10, 0], "b": [10, 0]})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 20], "hold": true})).unwrap();
    let on = held_on(&s, 1, 0);
    assert!(matches!(on[..], [shapecraft_doc::Element::Origin { .. }]), "{on:?}");
}

#[test]
fn drawn_lines_keep_their_direction() {
    use shapecraft_doc::{Constraint as C, Element as El};
    let side = |entity| El::Segment { entity, index: 0 };
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let mut added = |a: [f64; 2], b: [f64; 2], hold: bool| {
        let before = s.active_sketch().unwrap().constraints.len();
        s.execute("line", &json!({"a": a, "b": b, "hold": hold})).unwrap();
        s.active_sketch().unwrap().constraints[before..].to_vec()
    };
    assert_eq!(added([10.0, 10.0], [50.0, 10.0], true), vec![C::Horizontal { a: side(0) }]);
    assert_eq!(added([50.0, 10.0], [50.0, 30.0], true), vec![C::Perpendicular { a: side(0), b: side(1) }]);
    assert_eq!(added([50.0, 30.0], [20.0, 30.01], true), vec![], "slightly off square and off level");
    assert_eq!(added([80.0, 10.0], [80.0, 30.0], true), vec![C::Vertical { a: side(3) }], "it continues no line");
    assert_eq!(added([80.0, 30.0], [80.0, 50.0], true), vec![C::Vertical { a: side(4) }], "straight on");
    assert_eq!(added([100.0, 10.0], [130.0, 40.0], true), vec![], "a slanted line alone");
    assert_eq!(added([130.0, 40.0], [120.0, 50.0], true), vec![C::Perpendicular { a: side(5), b: side(6) }], "square to it");
    assert_eq!(added([10.0, 90.0], [50.0, 90.0], false), vec![], "scripts draw as before");
}

#[test]
fn a_box_drawn_line_by_line_takes_its_sizes() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    for (a, b) in [([10, 10], [50, 10]), ([50, 10], [50, 30]), ([50, 30], [10, 30]), ([10, 30], [10, 10])] {
        s.execute("line", &json!({"a": a, "b": b, "hold": true})).unwrap();
    }
    for (entity, value) in [(0, 60), (1, 25)] {
        s.execute("constrain", &json!({"kind": "distance", "value": value, "entities": [entity]})).unwrap();
    }
    for (k, want) in [60.0, 25.0, 60.0, 25.0].into_iter().enumerate() {
        let (a, b) = line_at(&s, k);
        assert!((a.distance(b) - want).abs() < 1e-5, "side {k}: {a} {b}");
        assert!(b.distance(line_at(&s, (k + 1) % 4).0) < 1e-5, "corner {k} opened");
    }
}

#[test]
fn a_typed_angle_opens_a_drawn_square_corner() {
    use glam::DVec2;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [10, 10], "b": [50, 10], "hold": true})).unwrap();
    s.execute("line", &json!({"a": [50, 10], "b": [50, 40], "hold": true})).unwrap();
    s.execute("constrain", &json!({"kind": "angle", "value": 60, "entities": [0, 1]})).unwrap();
    let ((a, b), (c, d)) = (line_at(&s, 0), line_at(&s, 1));
    assert!(a.distance(DVec2::new(10.0, 10.0)) < 1e-5 && b.distance(DVec2::new(50.0, 10.0)) < 1e-5, "{a} {b}");
    let degrees = shapecraft_doc::constraints::ray_angle(a - b, d - c).to_degrees();
    assert!((degrees - 60.0).abs() < 1e-5 && (c.distance(d) - 30.0).abs() < 1e-5, "{degrees} {c} {d}");
}

/// An unsized circle at (50, 20) with a level line drawn from it to (90, 20).
fn disc_with_a_line() -> Session {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [50, 20], "radius": 10})).unwrap();
    s.execute("line", &json!({"a": [60, 20], "b": [90, 20], "hold": true})).unwrap();
    s
}

#[test]
fn a_typed_size_keeps_the_circles_center() {
    use glam::DVec2;
    let mut s = disc_with_a_line();
    s.execute("constrain", &json!({"kind": "radius", "value": 15, "entities": [0]})).unwrap();
    let (center, radius) = shapecraft_doc::constraints::curve(&s.active_sketch().unwrap().entities[0]).unwrap();
    assert!(center.distance(DVec2::new(50.0, 20.0)) < 1e-5 && (radius - 15.0).abs() < 1e-5, "{center} {radius}");
    let (a, b) = line_at(&s, 1);
    assert!(a.distance(DVec2::new(65.0, 20.0)) < 1e-4 && (b.y - 20.0).abs() < 1e-4, "{a} {b}");
}

#[test]
fn a_moved_line_slides_along_the_circle_it_ends_on() {
    use glam::DVec2;
    let mut s = disc_with_a_line();
    let disc = s.active_sketch().unwrap().entities[0].clone();
    s.execute("set_entity", &json!({"sketch": 1, "entity": 1, "value": {"type": "line", "a": [60, 24], "b": [90, 24]}})).unwrap();
    assert_eq!(s.active_sketch().unwrap().entities[0], disc);
    let (a, b) = line_at(&s, 1);
    assert!(a.distance(DVec2::new(50.0 + 84f64.sqrt(), 24.0)) < 1e-5 && b.distance(DVec2::new(90.0, 24.0)) < 1e-5, "{a} {b}");
}

mod offset_dimension {
    use super::*;
    use glam::DVec2;
    use shapecraft_doc::constraints::{curve, error, offset_ends, segments};
    use shapecraft_doc::{Constraint, SketchEntity};

    fn run(s: &mut Session, id: &str, params: serde_json::Value) {
        s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"));
    }

    fn sketching() -> Session {
        let mut s = session();
        run(&mut s, "sketch", json!({"plane": "xy"}));
        s
    }

    /// A circle of radius 15 around the origin, offset by `d` at (12, -9).
    fn ring(d: f64) -> Session {
        let mut s = sketching();
        run(&mut s, "circle", json!({"center": [0, 0], "radius": 15}));
        run(&mut s, "offset_edge", json!({"entities": [0], "distance": d, "dimension": true, "at": [12, -9]}));
        s
    }

    /// A 40 × 20 outline (curves 0..4) offset by `d` at (0, 8) (4..8).
    fn outline(d: f64) -> Session {
        let mut s = sketching();
        run(&mut s, "rectangle", json!({"corner": [0, 0], "opposite": [40, 20]}));
        run(&mut s, "offset_edge", json!({"entities": [0, 1, 2, 3], "distance": d, "dimension": true, "at": [0, 8]}));
        s
    }

    fn entities(s: &Session) -> Vec<SketchEntity> {
        s.active_sketch().unwrap().entities.clone()
    }

    /// The sketch's offsets: their pairs (source curve, copy curve), value and ends.
    type Held = (Vec<(u32, u32)>, f64, (DVec2, DVec2));
    fn offsets(s: &Session) -> Vec<Held> {
        let sk = s.active_sketch().unwrap();
        assert!(error(&sk.entities, &sk.constraints) < 1e-5, "everything holds: {:?}", sk.constraints);
        sk.constraints
            .iter()
            .filter_map(|c| match c {
                Constraint::Offset { pairs, value, .. } => Some((
                    pairs.iter().map(|p| (p.source.entity(), p.copy.entity())).collect(),
                    *value,
                    offset_ends(&sk.entities, c).unwrap(),
                )),
                _ => None,
            })
            .collect()
    }

    fn near(p: DVec2, x: f64, y: f64) -> bool {
        p.distance(DVec2::new(x, y)) < 1e-5
    }

    fn bounds(s: &Session, curves: std::ops::Range<usize>) -> (DVec2, DVec2) {
        let points: Vec<DVec2> = entities(s)[curves].iter().flat_map(|e| e.outline()).collect();
        points.iter().fold((points[0], points[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
    }

    fn radius(s: &Session, k: usize) -> f64 {
        curve(&entities(s)[k]).unwrap().1
    }

    fn set(s: &mut Session, copy: u32, value: f64) -> crate::Result<crate::Outcome> {
        s.execute("constrain", &json!({"kind": "offset", "entities": [copy], "value": value}))
    }

    fn labels(s: &Session) -> Vec<&'static str> {
        s.active_sketch().unwrap().constraints.iter().map(|c| c.label()).collect()
    }

    #[test]
    fn offset_edge_leaves_one_dimension() {
        let s = ring(5.0);
        let [(pairs, value, (from, to))] = &offsets(&s)[..] else { panic!("{:?}", labels(&s)) };
        assert_eq!((pairs.as_slice(), *value), (&[(0, 1)][..], 5.0));
        assert!(near(*from, 12.0, -9.0) && near(*to, 16.0, -12.0), "{from} {to}");
        assert!(!labels(&s).contains(&"Concentric"));

        let s = outline(3.5);
        let [(pairs, value, (from, to))] = &offsets(&s)[..] else { panic!("{:?}", labels(&s)) };
        assert_eq!((pairs.len(), *value), (4, 3.5));
        assert!(near(*from, 0.0, 8.0) && near(*to, -3.5, 8.0), "{from} {to}");
        assert!(!labels(&s).contains(&"Distance"), "{:?}", labels(&s));

        // Lines and arcs in one outline.
        let mut s = sketching();
        run(&mut s, "line", json!({"a": [5, 5], "b": [25, 5]}));
        run(&mut s, "arc", json!({"a": [25, 5], "mid": [30, 10], "b": [25, 15]}));
        run(&mut s, "line", json!({"a": [25, 15], "b": [5, 15]}));
        run(&mut s, "arc", json!({"a": [5, 15], "mid": [0, 10], "b": [5, 5]}));
        run(&mut s, "offset_edge", json!({"entities": [0, 1, 2, 3], "distance": 2, "dimension": true}));
        assert_eq!(offsets(&s).iter().map(|o| o.0.len()).collect::<Vec<_>>(), [4]);
    }

    #[test]
    fn a_region_offset_leaves_one_too() {
        let mut s = sketching();
        run(&mut s, "rectangle", json!({"corner": [0, 0], "opposite": [40, 20]}));
        run(&mut s, "offset_edge", json!({"region": 0, "distance": 3, "dimension": true}));
        let [(pairs, _, (from, to))] = &offsets(&s)[..] else { panic!("{:?}", labels(&s)) };
        assert_eq!(pairs.len(), 4);
        assert!((from.distance(*to) - 3.0).abs() < 1e-6);
        let middles = [(20.0, 0.0), (40.0, 10.0), (20.0, 20.0), (0.0, 10.0)];
        assert!(middles.iter().any(|m| near(*from, m.0, m.1)), "a side's middle: {from}");
    }

    #[test]
    fn a_polygon_takes_it_both_ways() {
        for (what, pairs) in [(json!({"entities": [0]}), 1), (json!({"region": 0}), 6)] {
            let mut s = sketching();
            run(&mut s, "polygon", json!({"center": [0, 0], "radius": 10, "sides": 6}));
            let source = entities(&s)[0].clone();
            let mut params = what.clone();
            params["distance"] = json!(2);
            params["dimension"] = json!(true);
            run(&mut s, "offset_edge", params);
            assert_eq!(offsets(&s).iter().map(|o| o.0.len()).collect::<Vec<_>>(), [pairs], "{what}");
            set(&mut s, 1, 4.0).unwrap();
            let es = entities(&s);
            assert_eq!(es[0], source, "{what}");
            let apothem = 10.0 * (std::f64::consts::PI / 6.0).cos() + 4.0;
            let sides: Vec<_> = es[1..].iter().flat_map(segments).collect();
            assert_eq!(sides.len(), 6);
            for (a, b) in sides {
                assert!(((a + b).length() / 2.0 - apothem).abs() < 1e-5, "{what}: {a} {b}");
            }
        }
    }

    #[test]
    fn retyping_an_offset_moves_the_whole_copy() {
        let mut s = ring(5.0);
        set(&mut s, 1, 8.0).unwrap();
        assert!((radius(&s, 0) - 15.0).abs() < 1e-9 && (radius(&s, 1) - 23.0).abs() < 1e-6);
        assert_eq!(offsets(&s)[0].1, 8.0);
        for (d, low, high) in [(3.5, (-5.0, -5.0), (45.0, 25.0)), (-3.0, (5.0, 5.0), (35.0, 15.0))] {
            let mut s = outline(d);
            set(&mut s, 5, 5.0).unwrap();
            let (lo, hi) = bounds(&s, 4..8);
            assert!(near(lo, low.0, low.1) && near(hi, high.0, high.1), "{d}: {lo} {hi}");
            let (lo, hi) = bounds(&s, 0..4);
            assert!(near(lo, 0.0, 0.0) && near(hi, 40.0, 20.0), "the source stays: {lo} {hi}");
        }
    }

    #[test]
    fn an_offset_that_would_turn_inside_out_is_refused() {
        for (mut s, copy, value) in [(outline(-3.0), 4, 12.0), (ring(-5.0), 1, 16.0)] {
            let before = s.active_sketch().unwrap().clone();
            assert!(set(&mut s, copy, value).is_err());
            for bad in [0.0, -1.0, 1e12] {
                assert!(set(&mut s, copy, bad).is_err(), "{bad}");
            }
            assert!(set(&mut s, 0, 4.0).is_err(), "a source, not a copy");
            let after = s.active_sketch().unwrap();
            assert_eq!((&after.entities, &after.constraints), (&before.entities, &before.constraints));
        }
        let mut s = ring(5.0);
        assert!(s.execute("offset_edge", &json!({"entities": [0], "distance": 2, "dimension": true, "at": [null, 1]})).is_err());
    }

    #[test]
    fn sides_on_one_line_pair_with_their_own_copy() {
        let mut s = sketching();
        let corners = [(0, 0), (10, 0), (10, -5), (20, -5), (20, 0), (30, 0), (30, 20), (0, 20)];
        for i in 0..8 {
            let (a, b) = (corners[i], corners[(i + 1) % 8]);
            run(&mut s, "line", json!({"a": [a.0, a.1], "b": [b.0, b.1]}));
        }
        run(&mut s, "offset_edge", json!({"entities": [0, 1, 2, 3, 4, 5, 6, 7], "distance": 2, "dimension": true}));
        let es = entities(&s);
        let held = offsets(&s);
        let [(pairs, ..)] = &held[..] else { panic!("{:?}", labels(&s)) };
        let mut sources: Vec<u32> = pairs.iter().map(|p| p.0).collect();
        sources.sort_unstable();
        assert_eq!(sources, (0..8).collect::<Vec<_>>());
        let middle = |k: u32| segments(&es[k as usize]).first().map(|s| (s.0 + s.1) / 2.0).unwrap();
        for &(source, copy) in pairs {
            assert!(middle(source).distance(middle(copy)) < 4.0, "{source} {copy}");
        }
    }

    #[test]
    fn an_outline_with_a_spline_gets_no_offset_dimension() {
        let mut s = sketching();
        run(&mut s, "line", json!({"a": [0, 5], "b": [20, 5]}));
        run(&mut s, "spline", json!({"points": [[20, 5], [30, 10], [35, 25]]}));
        run(&mut s, "offset_edge", json!({"entities": [0, 1], "distance": 1, "dimension": true}));
        assert!(offsets(&s).is_empty(), "{:?}", labels(&s));
    }

    #[test]
    fn an_old_offset_step_replays_as_it_was() {
        for dimension in [false, true] {
            let mut s = sketching();
            run(&mut s, "circle", json!({"center": [0, 0], "radius": 15}));
            run(&mut s, "line", json!({"a": [40, 5], "b": [60, 5]}));
            for (k, d) in [(0, 5), (1, 2)] {
                let mut params = json!({"entities": [k], "distance": d});
                if dimension {
                    params["dimension"] = json!(true);
                }
                run(&mut s, "offset_edge", params);
            }
            if dimension {
                set(&mut s, 2, 7.0).unwrap();
            }
            let was = s.active_sketch().unwrap().clone();
            assert_eq!(labels(&s).contains(&"Offset"), dimension);
            assert_eq!(labels(&s).contains(&"Concentric"), !dimension);
            run(&mut s, "extrude", json!({"sketch": was.id.0, "region": 0, "distance": 5}));
            run(&mut s, "edit_sketch_step", json!({"step": 0}));
            run(&mut s, "circle", json!({"center": [0, 60], "radius": 2}));
            run(&mut s, "exit_sketching", json!({}));
            run(&mut s, "edit_step", json!({"step": 1, "params": {"distance": 8}}));
            let now = s.doc.sketch(was.id).unwrap();
            assert_eq!((&now.entities[..4], &now.constraints), (&was.entities[..], &was.constraints));
        }
    }

    #[test]
    fn an_offset_dimension_is_saved_with_its_spot() {
        let mut s = outline(3.5);
        let dir = std::env::temp_dir().join(format!("shapecraft-offset-{}", std::process::id()));
        run(&mut s, "save", json!({"path": dir.to_string_lossy()}));
        let doc = shapecraft_doc::project::load(s.kernel.as_ref(), &dir).unwrap();
        let was = s.active_sketch().unwrap();
        assert_eq!(doc.sketch(was.id).unwrap().constraints, was.constraints);
        assert!(labels(&s).contains(&"Offset"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_offset_of_an_offset_keeps_its_own_value() {
        let mut s = ring(5.0);
        run(&mut s, "offset_edge", json!({"entities": [1], "distance": 4, "dimension": true}));
        let radii = |s: &Session| [0, 1, 2].map(|k| (radius(s, k) * 1e6).round() / 1e6);
        assert_eq!(radii(&s), [15.0, 20.0, 24.0]);
        set(&mut s, 2, 6.0).unwrap();
        assert_eq!(radii(&s), [15.0, 20.0, 26.0]);
        set(&mut s, 1, 7.0).unwrap();
        assert_eq!(radii(&s), [15.0, 22.0, 28.0]);
    }

    #[test]
    fn deleting_an_offset_side_keeps_the_rest_linked() {
        let mut s = outline(3.5);
        let sketch = s.active_sketch.unwrap().0;
        run(&mut s, "select", json!({"picks": [{"kind": "sketch_entity", "sketch": sketch, "entity": 4}]}));
        run(&mut s, "delete", json!({}));
        assert_eq!(offsets(&s).iter().map(|o| o.0.len()).collect::<Vec<_>>(), [3]);
        set(&mut s, 4, 5.0).unwrap();
        let (lo, hi) = bounds(&s, 4..7);
        assert!((lo.x + 5.0).abs() < 1e-5 && (hi - DVec2::new(45.0, 25.0)).length() < 1e-5, "{lo} {hi}");
    }

    fn pick_curves(s: &mut Session, curves: std::ops::Range<u32>) {
        let sketch = s.active_sketch.unwrap();
        s.selection = curves.map(|entity| shapecraft_doc::Pick::SketchEntity { sketch, entity }).collect();
    }

    #[test]
    fn each_copy_belongs_to_the_curve_it_was_made_from() {
        for radii in [[28, 20], [20, 28]] {
            let mut s = sketching();
            for r in radii {
                run(&mut s, "circle", json!({"center": [0, 0], "radius": r}));
            }
            run(&mut s, "offset_edge", json!({"entities": [0, 1], "distance": 4, "dimension": true}));
            set(&mut s, 2, 6.0).unwrap();
            let mut made = [radius(&s, 2).round(), radius(&s, 3).round()];
            made.sort_by(f64::total_cmp);
            assert_eq!(made, [26.0, 34.0], "{radii:?}");
        }
        // Three level lines 8 apart, each with a copy 4 from it: halfway to the next one.
        for ys in [[0.0, 8.0, 16.0], [16.0, 8.0, 0.0], [8.0, 0.0, 16.0]] {
            let mut s = sketching();
            for y in ys {
                run(&mut s, "line", json!({"a": [0, y], "b": [30, y]}));
            }
            run(&mut s, "offset_edge", json!({"entities": [0, 1, 2], "distance": 4, "dimension": true}));
            let mut sources: Vec<u32> = offsets(&s)[0].0.iter().map(|p| p.0).collect();
            sources.sort_unstable();
            assert_eq!(sources, [0, 1, 2], "{ys:?}");
        }
        // An outline of two half circles, joined by steps as long as twice the offset.
        for (first, by_region) in [(0, false), (2, false), (0, true), (2, true)] {
            let mut s = sketching();
            let parts = [
                ("arc", json!({"a": [24, 0], "mid": [0, 24], "b": [-24, 0]})),
                ("line", json!({"a": [-24, 0], "b": [-20, 0]})),
                ("arc", json!({"a": [-20, 0], "mid": [0, -20], "b": [20, 0]})),
                ("line", json!({"a": [20, 0], "b": [24, 0]})),
            ];
            for k in 0..4 {
                let (id, params) = &parts[(k + first) % 4];
                run(&mut s, id, params.clone());
            }
            let mut params = if by_region { json!({"region": 0}) } else { json!({"entities": [0, 1, 2, 3]}) };
            params["distance"] = json!(2);
            params["dimension"] = json!(true);
            run(&mut s, "offset_edge", params);
            set(&mut s, 4, 3.0).unwrap();
            let mut radii: Vec<f64> = entities(&s)[4..].iter().filter_map(curve).map(|c| c.1.round()).collect();
            radii.sort_by(f64::total_cmp);
            assert_eq!(radii, [23.0, 27.0], "from {first}, region {by_region}");
        }
    }

    #[test]
    fn a_mirrored_offset_keeps_its_copy_on_the_same_side() {
        for d in [3.0, -3.0] {
            let mut s = outline(d);
            pick_curves(&mut s, 0..8);
            run(&mut s, "mirror", json!({"origin": [50, 0, 0], "normal": [1, 0, 0], "copy": false}));
            let (lo, hi) = bounds(&s, 0..4);
            assert!(near(lo, 60.0, 0.0) && near(hi, 100.0, 20.0), "{lo} {hi}");
            assert_eq!(offsets(&s)[0].1, 3.0);
            set(&mut s, 4, 4.0).unwrap();
            let (lo, hi) = bounds(&s, 4..8);
            let d = f64::signum(d) * 4.0;
            assert!(near(lo, 60.0 - d, -d) && near(hi, 100.0 + d, 20.0 + d), "{d}: {lo} {hi}");
        }
        // A polygon's sides, each copied as a line.
        let mut s = sketching();
        run(&mut s, "polygon", json!({"center": [0, 0], "radius": 10, "sides": 5}));
        run(&mut s, "offset_edge", json!({"region": 0, "distance": 2, "dimension": true}));
        pick_curves(&mut s, 0..6);
        run(&mut s, "mirror", json!({"origin": [30, 0, 0], "normal": [1, 0.3, 0], "copy": false}));
        let (center, r) = curve(&entities(&s)[0]).unwrap();
        assert!((r - 10.0).abs() < 1e-6 && offsets(&s).len() == 1);
        let apothem = 10.0 * (std::f64::consts::PI / 5.0).cos() + 2.0;
        for (a, b) in entities(&s)[1..].iter().flat_map(segments) {
            assert!((((a + b) / 2.0).distance(center) - apothem).abs() < 1e-5, "{a} {b}");
        }
    }

    #[test]
    fn an_outline_turned_past_its_own_side_keeps_its_offset() {
        for d in [3.0, -3.0] {
            // The corner opposite (10, 10) taken across one side, across the other, and across both.
            for (x, y) in [(-30.0f64, 30.0f64), (50.0, -10.0), (-30.0, -10.0)] {
                let mut s = sketching();
                run(&mut s, "rectangle", json!({"corner": [10, 10], "opposite": [50, 30]}));
                run(&mut s, "offset_edge", json!({"entities": [0, 1, 2, 3], "distance": d, "dimension": true}));
                let line = |a: (f64, f64), b: (f64, f64)| json!({"type": "line", "a": [a.0, a.1], "b": [b.0, b.1]});
                let c = [(10.0, 10.0), (x, 10.0), (x, y), (10.0, y)];
                let edits: Vec<_> = (0..4).map(|k| json!([k, line(c[k], c[(k + 1) % 4])])).collect();
                let sketch = s.active_sketch.unwrap().0;
                run(&mut s, "set_entity", json!({"sketch": sketch, "entities": edits}));
                for v in [3.0, 4.0] {
                    set(&mut s, 4, v).unwrap();
                    let (low, high) = (DVec2::new(x.min(10.0), y.min(10.0)), DVec2::new(x.max(10.0), y.max(10.0)));
                    let (lo, hi) = bounds(&s, 0..4);
                    assert!(lo.distance(low) < 1e-5 && hi.distance(high) < 1e-5, "the source stays: {lo} {hi}");
                    let by = DVec2::splat(f64::signum(d) * v);
                    let (lo, hi) = bounds(&s, 4..8);
                    assert!(lo.distance(low - by) < 1e-5 && hi.distance(high + by) < 1e-5, "{d} ({x}, {y}) {v}: {lo} {hi}");
                    offsets(&s);
                }
            }
        }
    }

    #[test]
    fn a_corner_cut_off_lets_go_of_the_origin() {
        for cut in ["sketch_fillet", "sketch_chamfer"] {
            let params = json!({"entities": [0, 1, 2, 3], "radius": 3, "distance": 3});
            let mut s = sketching();
            run(&mut s, "rectangle", json!({"corner": [0, 0], "opposite": [40, 20]}));
            run(&mut s, cut, params.clone());
            run(&mut s, "offset_edge", json!({"region": 0, "distance": 2, "dimension": true}));
            assert_eq!(offsets(&s).iter().map(|o| o.0.len()).collect::<Vec<_>>(), [8], "{cut} first");

            let mut s = outline(4.0);
            run(&mut s, cut, params);
            set(&mut s, 4, 6.0).unwrap();
            let (lo, hi) = bounds(&s, 4..8);
            assert!(near(lo, -6.0, -6.0) && near(hi, 46.0, 26.0), "{cut} after: {lo} {hi}");
        }
    }
}

fn side(entity: u32) -> serde_json::Value {
    json!({"kind": "segment", "entity": entity, "index": 0})
}

fn end(entity: u32, index: u32) -> serde_json::Value {
    json!({"kind": "point", "entity": entity, "index": index})
}

fn rim(entity: u32) -> serde_json::Value {
    json!({"kind": "curve", "entity": entity})
}

/// Four lines, a circle and an arc, with a kept length, diameter, radius, and a distance between two points, a point and a
/// line, and two lines. Also what `place_dimension` calls each one that moves.
fn dimensioned() -> (Session, Vec<serde_json::Value>) {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    for [x0, y0, x1, y1] in [[1, 1, 11, 1], [1, 20, 11, 22], [1, 40, 11, 40], [1, 50, 13, 50]] {
        s.execute("line", &json!({"a": [x0, y0], "b": [x1, y1]})).unwrap();
    }
    s.execute("circle", &json!({"center": [50, 1], "radius": 5})).unwrap();
    s.execute("arc", &json!({"a": [80, 0], "mid": [75, 5], "b": [70, 0]})).unwrap();
    for c in [
        json!({"kind": "distance", "entities": [0], "value": 10}),
        json!({"kind": "radius", "entities": [4], "value": 5}),
        json!({"kind": "point_distance", "elements": [end(0, 1), end(1, 1)], "value": 21}),
        json!({"kind": "point_distance", "elements": [end(1, 0), side(2)], "value": 20}),
        json!({"kind": "point_distance", "elements": [side(2), side(3)], "value": 10}),
        json!({"kind": "radius", "entities": [5], "value": 5}),
    ] {
        s.execute("constrain", &c).unwrap();
    }
    let places = vec![
        json!({"kind": "distance", "elements": [side(0)], "along": 0.25, "out": -6}),
        json!({"kind": "radius", "elements": [rim(4)], "along": 1.5, "angle": 90}),
        json!({"kind": "point_distance", "elements": [end(0, 1), end(1, 1)], "along": 0.25, "out": -6}),
        json!({"kind": "point_distance", "elements": [end(1, 0), side(2)], "along": 0.25, "out": -6}),
        json!({"kind": "point_distance", "elements": [side(2), side(3)], "along": 0.25, "out": -6}),
    ];
    (s, places)
}

/// Where the sketch's moved dimensions were put, by their place in its constraints.
fn spots(s: &Session) -> Vec<(usize, [f64; 2])> {
    use shapecraft_doc::Constraint as C;
    let cs = &s.active_sketch().unwrap().constraints;
    let spot = |c: &C| match *c {
        C::Distance { spot, .. } | C::PointDistance { spot, .. } => spot.map(|s| [s.along, s.out]),
        C::Radius { spot, .. } => spot.map(|s| [s.along, s.angle]),
        _ => None,
    };
    cs.iter().enumerate().filter_map(|(i, c)| Some((i, spot(c)?))).collect()
}

#[test]
fn moving_a_dimension_changes_nothing_else() {
    let (mut s, places) = dimensioned();
    for place in places {
        let before = s.active_sketch().unwrap().clone();
        let index = s.execute("place_dimension", &place).unwrap().value["constraint"].as_u64().unwrap() as usize;
        let second = if place["kind"] == "radius" { std::f64::consts::FRAC_PI_2 } else { -6.0 };
        assert_eq!(spots(&s), [(index, [place["along"].as_f64().unwrap(), second])], "{place}");
        let after = s.active_sketch().unwrap();
        assert_eq!(after.entities, before.entities);
        assert!(after.constraints[index].same_dimension(&before.constraints[index]));
        let others = |sk: &shapecraft_doc::Sketch| {
            let mut cs = sk.constraints.clone();
            cs.remove(index);
            cs
        };
        assert_eq!(others(after), others(&before), "{place}");
        let moved = spots(&s);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.active_sketch().unwrap().constraints, before.constraints);
        s.execute("redo", &json!({})).unwrap();
        assert_eq!(spots(&s), moved);
        s.execute("undo", &json!({})).unwrap();
    }
}

#[test]
fn moving_a_dimension_refuses_bad_input() {
    let (mut s, places) = dimensioned();
    let (length, round) = (&places[0], &places[1]);
    let with = |place: &serde_json::Value, key: &str, v: serde_json::Value| {
        let mut p = place.clone();
        p[key] = v;
        p
    };
    let mut bad = vec![
        with(round, "along", json!(-0.5)),
        with(length, "kind", json!("angle")),
        with(length, "kind", json!("parallel")),
        with(length, "elements", json!([side(1)])),
        with(length, "elements", json!([])),
        with(length, "elements", json!([rim(99)])),
        with(length, "type", json!("horizontal")),
        with(length, "type", json!("sideways")),
        with(&places[4], "elements", json!([side(3), side(2)])),
        with(round, "elements", json!([rim(1)])),
    ];
    for x in [json!(f64::NAN), json!(f64::INFINITY), json!("1/0"), json!(1e300), json!(null)] {
        bad.extend([
            with(length, "along", x.clone()),
            with(length, "out", x.clone()),
            with(round, "along", x.clone()),
            with(round, "angle", x),
        ]);
    }
    let before = s.active_sketch().unwrap().clone();
    for p in bad {
        let err = s.execute("place_dimension", &p).map(|o| o.value);
        assert!(matches!(err, Err(crate::EngineError::BadParams(_))), "{p}: {err:?}");
        assert_eq!(s.active_sketch().unwrap().constraints, before.constraints, "{p}");
    }
    s.execute("place_dimension", &with(length, "along", json!(1.7))).unwrap();
    assert_eq!(spots(&s)[0].1, [1.7, -6.0]);
}

#[test]
fn a_typed_value_keeps_the_dimensions_place() {
    let (mut s, places) = dimensioned();
    for (place, retyped) in [
        (&places[0], json!({"kind": "distance", "entities": [0], "value": 14})),
        (&places[1], json!({"kind": "radius", "entities": [4], "value": 9})),
        (&places[4], json!({"kind": "point_distance", "elements": [side(2), side(3)], "value": 17})),
    ] {
        s.execute("place_dimension", place).unwrap();
        let before: Vec<_> = spots(&s).into_iter().map(|p| p.1).collect();
        s.execute("constrain", &retyped).unwrap();
        assert_eq!(spots(&s).into_iter().map(|p| p.1).collect::<Vec<_>>(), before, "{retyped}");
        s.execute("undo", &json!({})).unwrap();
        s.execute("undo", &json!({})).unwrap();
    }
}

#[test]
fn a_distance_typed_the_other_way_round_stays_put() {
    let (mut s, _) = rectangle_and_line();
    gap(&mut s, 4, 3, 90.0).unwrap();
    s.execute("place_dimension", &json!({"kind": "point_distance", "elements": [side(4), side(3)], "along": 0.2, "out": 70})).unwrap();
    let label = |s: &Session| {
        let sk = s.active_sketch().unwrap();
        sk.constraints.iter().find_map(|c| c.placed(&sk.entities)).unwrap().label
    };
    let before = label(&s);
    gap(&mut s, 3, 4, 90.0).unwrap();
    assert!(label(&s).distance(before) < 1e-6, "{} {before}", label(&s));
    // Along 0.2 from the line at -130 toward the one at -40; out 70 down from the middle, the way line 4 runs.
    assert!(before.distance(glam::DVec2::new(-112.0, -70.0)) < 1e-6, "{before}");
}

#[test]
fn a_new_distance_type_puts_the_value_back() {
    let (mut s, places) = dimensioned();
    s.execute("place_dimension", &places[0]).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "entities": [0], "value": 10, "along": "horizontal"})).unwrap();
    assert_eq!(spots(&s), []);
    s.execute("place_dimension", &json!({"kind": "distance", "type": "horizontal", "elements": [side(0)], "along": 0.5, "out": 3}))
        .unwrap();
    assert_eq!(spots(&s).len(), 1);
}

#[test]
fn a_moved_dimension_goes_with_its_line() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let id = s.active_sketch.unwrap();
    for y in [3, 9] {
        s.execute("line", &json!({"a": [1, y], "b": [11, y]})).unwrap();
    }
    s.execute("constrain", &json!({"kind": "distance", "entities": [1], "value": 10})).unwrap();
    s.execute("place_dimension", &json!({"kind": "distance", "elements": [side(1)], "along": 0.25, "out": 4})).unwrap();
    for left in [1, 0] {
        s.selection = vec![Pick::SketchEntity { sketch: id, entity: 0 }];
        s.execute("delete", &json!({})).unwrap();
        let at: Vec<_> = spots(&s).into_iter().map(|p| p.1).collect();
        assert_eq!(at, vec![[0.25, 4.0]; left]);
        assert_eq!(s.active_sketch().unwrap().entities.len(), left);
    }
}

#[test]
fn a_dimension_is_deleted_by_what_it_measures() {
    let (mut s, mut names) = dimensioned();
    s.execute("constrain", &json!({"kind": "distance", "entities": [1], "along": "horizontal", "value": 10})).unwrap();
    s.execute("constrain", &json!({"kind": "angle", "entities": [0, 1], "value": 30})).unwrap();
    names.extend([
        json!({"kind": "distance", "elements": [side(1)], "type": "horizontal"}),
        json!({"kind": "angle", "elements": [side(0), side(1)]}),
        json!({"kind": "radius", "elements": [rim(5)]}),
    ]);
    for name in names {
        let before = s.active_sketch().unwrap().clone();
        s.execute("delete_constraint", &name).unwrap();
        let after = s.active_sketch().unwrap().clone();
        assert_eq!(after.entities, before.entities);
        assert_eq!(after.constraints.len() + 1, before.constraints.len());
        let removed: Vec<_> = before.constraints.iter().filter(|c| !after.constraints.contains(c)).collect();
        assert_eq!(removed.len(), 1);
        let c = removed[0];
        assert_eq!(serde_json::to_value(c).unwrap()["kind"], name["kind"]);
        assert_eq!(serde_json::to_value(c.elements()).unwrap(), name["elements"]);
        if let shapecraft_doc::Constraint::Distance { along, .. } = c {
            assert_eq!(serde_json::to_value(along).unwrap(), name.get("type").cloned().unwrap_or(json!("absolute")));
        }
        let mut wanted = before.constraints.clone();
        wanted.retain(|other| other != c);
        assert_eq!(after.constraints, wanted);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.active_sketch().unwrap().constraints, before.constraints);
        s.execute("redo", &json!({})).unwrap();
        assert_eq!(s.active_sketch().unwrap().constraints, after.constraints);
    }
}

#[test]
fn deleting_a_dimension_that_is_not_there_changes_nothing() {
    let (mut s, _) = dimensioned();
    for name in [
        json!({"kind": "distance", "elements": [side(3)]}),
        json!({"kind": "distance", "elements": [side(0)], "type": "vertical"}),
        json!({"kind": "parallel", "elements": [side(0), side(1)]}),
        json!({"kind": "radius", "elements": [rim(4), rim(5)]}),
        json!({"kind": "radius", "elements": []}),
        json!({}),
    ] {
        let before = s.active_sketch().unwrap().clone();
        assert!(s.execute("delete_constraint", &name).is_err());
        assert_eq!(s.active_sketch().unwrap(), &before);
    }
}

#[test]
fn named_dimension_deletion_refuses_closed_sketches_and_invalid_selectors() {
    let (mut s, _) = dimensioned();
    let first = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [1,1], "b": [11,1]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "entities": [0], "value": 10})).unwrap();
    for p in [
        json!({"sketch": first.0, "kind": "distance", "elements": [side(0)]}),
        json!({"kind": "distance", "elements": [side(0)], "type": 7}),
        json!({"kind": "distance", "elements": [side(0)], "type": null}),
        json!({"kind": 7, "index": 0}),
        json!({"kind": null, "index": 0}),
    ] {
        let before = s.doc.sketches.clone();
        let history = s.doc.history.clone();
        assert!(s.execute("delete_constraint", &p).is_err(), "{p}");
        assert_eq!(s.doc.sketches, before);
        assert_eq!(s.doc.history, history);
    }
}

/// #176: curves of a sketch that isn't open are trimmed, mirrored and moved as part of that sketch: no step of their own,
/// what was open stays open, one undo takes it back, and the steps after the sketch follow.
#[test]
fn a_closed_sketchs_curves_change_in_its_own_step() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
    s.execute("line", &json!({"a": [-20, 0], "b": [20, 0]})).unwrap();
    let first = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("extrude", &json!({"sketch": first.0, "region": 0, "distance": 5})).unwrap();
    // An empty sketch open on the same plane, as in the report.
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let second = s.active_sketch.unwrap();
    let labels = |s: &crate::Session| s.all_steps().iter().map(|h| h.label.clone()).collect::<Vec<_>>();
    let (steps, depth) = (labels(&s), s.undo_depth());
    s.execute("trim", &json!({"sketch": first.0, "entity": 1, "at": [15, 0]})).unwrap();
    assert!(
        matches!(s.doc.sketch(first).unwrap().entities[1], SketchEntity::Line { b, .. } if (b.x - 10.0).abs() < 1e-9),
        "{:?}",
        s.doc.sketch(first).unwrap().entities
    );
    assert_eq!(s.active_sketch, Some(second), "the open sketch stays open");
    assert_eq!(labels(&s), steps);
    assert_eq!(s.undo_depth(), depth + 1);
    assert_eq!(s.doc.bodies.len(), 1);
    s.execute("undo", &json!({})).unwrap();
    assert!(matches!(s.doc.sketch(first).unwrap().entities[1], SketchEntity::Line { b, .. } if (b.x - 20.0).abs() < 1e-9));
    assert_eq!(s.active_sketch, Some(second));
    // With no sketch open: mirrored, then moved.
    s.execute("exit_sketching", &json!({})).unwrap();
    let steps = labels(&s);
    let pick = json!({"picks": [{"kind": "sketch_entity", "sketch": first.0, "entity": 0}]});
    s.execute("select", &pick).unwrap();
    s.execute("mirror", &json!({"origin": [30, 0, 0], "normal": [1, 0, 0]})).unwrap();
    assert_eq!(s.doc.sketch(first).unwrap().entities.len(), 3);
    assert_eq!((labels(&s), s.active_sketch), (steps.clone(), None));
    s.execute("select", &json!({"picks": [{"kind": "sketch_entity", "sketch": first.0, "entity": 2}]})).unwrap();
    s.execute("translate", &json!({"by": [0, 7, 0]})).unwrap();
    assert!(matches!(s.doc.sketch(first).unwrap().entities[2], SketchEntity::Circle { center, .. } if (center.y - 7.0).abs() < 1e-6));
    assert_eq!(labels(&s), steps);
    // A curve lifted off the plane can't stay in the sketch: that's a step.
    s.execute("translate", &json!({"by": [0, 0, 7]})).unwrap();
    assert_eq!(labels(&s).len(), steps.len() + 1);
    assert!(s.doc.history.iter().all(|h| h.error.is_none()));
}

/// A rectangle 20 × 10 at (10, 10) with its top (line 2) kept at 20, and its right side pulled out 5 by `extra`.
fn top_kept_and_right_pulled(extra: serde_json::Value) -> Session {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [10, 10], "opposite": [30, 20]})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "value": 20, "entities": [2]})).unwrap();
    let sketch = s.active_sketch.unwrap().0;
    let mut p = json!({"sketch": sketch, "entities": [
        [0, {"type": "line", "a": [10, 10], "b": [35, 10]}],
        [1, {"type": "line", "a": [35, 10], "b": [35, 20]}],
        [2, {"type": "line", "a": [35, 20], "b": [10, 20]}],
    ]});
    if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
        p.extend(extra.clone());
    }
    s.execute("set_entity", &p).unwrap();
    s
}

/// The value of the distance on `entity` in sketch `sketch`, and that line's length.
fn kept_length(s: &Session, sketch: crate::ItemId, entity: u32) -> (f64, f64) {
    use shapecraft_doc::{Constraint, SketchEntity};
    let sk = s.doc.sketch(sketch).unwrap();
    let value = sk.constraints.iter().find_map(|c| match c {
        Constraint::Distance { a, value, .. } if a.entity() == entity => Some(*value),
        _ => None,
    });
    let SketchEntity::Line { a, b } = sk.entities[entity as usize] else { panic!("{entity} is no line") };
    (value.unwrap(), a.distance(b))
}

#[test]
fn an_edit_that_keeps_sizes_leaves_a_kept_length_alone() {
    let s = top_kept_and_right_pulled(json!({"keep_sizes": true}));
    let (value, length) = kept_length(&s, s.active_sketch.unwrap(), 2);
    assert_eq!(value, 20.0);
    assert!((length - 20.0).abs() < 1e-6, "{length}");
}

#[test]
fn an_edit_without_keep_sizes_still_takes_the_new_length() {
    let s = top_kept_and_right_pulled(json!({}));
    let (value, length) = kept_length(&s, s.active_sketch.unwrap(), 2);
    assert!((value - 25.0).abs() < 1e-9 && (length - 25.0).abs() < 1e-6, "{value} {length}");
}

#[test]
fn a_saved_edit_that_kept_sizes_replays_the_same() {
    let mut s = top_kept_and_right_pulled(json!({"keep_sizes": true}));
    let sketch = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    assert!(serde_json::to_string(&s.doc.history).unwrap().contains("\"keep_sizes\":true"), "the step keeps the flag");
    s.replay(s.doc.history.clone()).unwrap();
    let (value, length) = kept_length(&s, sketch, 2);
    assert_eq!(value, 20.0);
    assert!((length - 20.0).abs() < 1e-6, "{length}");
}

#[test]
fn a_kept_radius_holds_when_the_circle_is_edited_with_keep_sizes() {
    use shapecraft_doc::{Constraint, SketchEntity};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [40, 40], "radius": 10})).unwrap();
    s.execute("constrain", &json!({"kind": "radius", "value": 10, "entities": [0]})).unwrap();
    let sketch = s.active_sketch.unwrap().0;
    let value = json!({"type": "circle", "center": [40, 40], "radius": 15});
    s.execute("set_entity", &json!({"sketch": sketch, "entity": 0, "value": value, "keep_sizes": true})).unwrap();
    let sk = s.active_sketch().unwrap();
    let SketchEntity::Circle { radius, .. } = sk.entities[0] else { panic!("no circle") };
    let kept = sk.constraints.iter().find_map(|c| match c {
        Constraint::Radius { value, .. } => Some(*value),
        _ => None,
    });
    assert_eq!(kept, Some(10.0));
    assert!((radius - 10.0).abs() < 1e-6, "{radius}");
}

/// Any number of sides, quickly; what was tied to a side a polygon no longer has lets go (#169).
#[test]
fn polygons_take_any_number_of_sides() {
    use shapecraft_doc::SketchEntity;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let id = s.active_sketch.unwrap();
    s.execute("polygon", &json!({"center": [3, 2], "radius": 20, "sides": 100})).unwrap();
    s.execute("line", &json!({"a": [30, 0], "b": [50, 10]})).unwrap();
    let tie = |index: u32| json!({"kind": "point_distance", "value": 25, "elements": [{"kind": "point", "entity": 1, "index": 0}, {"kind": "point", "entity": 0, "index": index}]});
    s.execute("constrain", &tie(90)).unwrap();
    s.execute("constrain", &tie(2)).unwrap();
    let sides = |s: &mut Session, sides: u32| {
        let Some(SketchEntity::Polygon { center, radius, angle, .. }) = s.doc.sketch(id).unwrap().entities.first().cloned() else {
            return false;
        };
        let value = SketchEntity::Polygon { center, radius, sides, angle, inner: false };
        s.execute("set_entity", &json!({"sketch": id.0, "entity": 0, "value": value})).is_ok()
    };
    assert!(sides(&mut s, 12));
    assert_eq!(s.doc.sketch(id).unwrap().constraints.len(), 1, "the one to corner 2 stays");
    assert!(!sides(&mut s, 2) && !sides(&mut s, SketchEntity::MAX_SIDES + 1));
    let t = std::time::Instant::now();
    assert!(sides(&mut s, SketchEntity::MAX_SIDES));
    let edited = t.elapsed();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.selection = vec![shapecraft_doc::Pick::Region { sketch: id, region: 0 }];
    s.execute("extrude", &json!({"distance": 5})).unwrap();
    println!("5000 sides: edit {edited:?}, extruded {:?}", t.elapsed());
    assert_eq!(s.doc.bodies.len(), 1);
}

#[test]
fn trim_at_tangent_lines_holds_the_arc_ends_to_the_lines() {
    use shapecraft_doc::constraints::{Constraint, Element, points};
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [13, 4], "b": [13, 27]})).unwrap();
    s.execute("line", &json!({"a": [-13, 27], "b": [-13, 4]})).unwrap();
    s.execute("circle", &json!({"center": [0, 27], "radius": 13})).unwrap();
    s.execute("trim", &json!({"entity": 2, "at": [0, 14]})).unwrap();
    let sk = &s.doc.sketches[0];
    let at = |e: Element| match e {
        Element::Point { entity, index } => points(&sk.entities[entity as usize]).get(index as usize).copied(),
        _ => None,
    };
    let held = |line: u32| {
        sk.constraints.iter().any(|c| match *c {
            Constraint::Coincident { a, b } => {
                let ents = [a, b].map(|e| if let Element::Point { entity, .. } = e { Some(entity) } else { None });
                let pair = ents == [Some(2), Some(line)] || ents == [Some(line), Some(2)];
                pair && matches!((at(a), at(b)), (Some(p), Some(q)) if p.distance(q) < 1e-9)
            }
            _ => false,
        })
    };
    assert!(held(0) && held(1), "{:?}", sk.constraints);
}

/// Two lines at a kept 60° corner (0, 1), an arc with a kept radius (2), and a 40 × 20 outline (3..7) offset by 3 (7..11);
/// and what `place_dimension` calls each of the three dimensions that moves.
fn angle_arc_and_offset() -> (Session, Vec<serde_json::Value>) {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 8]})).unwrap();
    s.execute("arc", &json!({"a": [80, 0], "mid": [75, 5], "b": [70, 0]})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 40], "opposite": [40, 60]})).unwrap();
    s.execute("constrain", &json!({"kind": "angle", "entities": [0, 1], "value": 60})).unwrap();
    s.execute("constrain", &json!({"kind": "radius", "entities": [2], "value": 5})).unwrap();
    s.execute("offset_edge", &json!({"entities": [3, 4, 5, 6], "distance": 3, "dimension": true, "at": [20, 38]})).unwrap();
    let pair = offset_pair(&s);
    let places = vec![
        json!({"kind": "angle", "elements": [side(0), side(1)], "out": 7, "along": 1.3}),
        json!({"kind": "radius", "elements": [rim(2)], "angle": -90, "along": 0.5}),
        json!({"kind": "offset", "elements": pair, "t": 1.2, "out": 1}),
    ];
    (s, places)
}

/// The pair of curves the open sketch's offset shows its value on.
fn offset_pair(s: &Session) -> serde_json::Value {
    let sk = s.active_sketch().unwrap();
    let Some(shapecraft_doc::Constraint::Offset { pairs, at, .. }) =
        sk.constraints.iter().find(|c| matches!(c, shapecraft_doc::Constraint::Offset { .. }))
    else {
        panic!("no offset")
    };
    let p = pairs[at.pair as usize];
    json!([p.source, p.copy])
}

/// Where each of the open sketch's angles, arc radii and offsets was moved to, by its place in the constraints.
fn moved_spots(s: &Session) -> Vec<(usize, serde_json::Value)> {
    use shapecraft_doc::Constraint as C;
    let sk = s.active_sketch().unwrap();
    let spot = |c: &C| match c {
        C::Angle { spot: Some(spot), .. } => Some(json!([spot.out, spot.along])),
        C::Radius { a, spot: Some(spot), .. }
            if matches!(sk.entities.get(a.entity() as usize), Some(shapecraft_doc::SketchEntity::Arc { .. })) =>
        {
            Some(json!([spot.angle, spot.along]))
        }
        C::Offset { at, .. } if at.out.is_some() => Some(json!([at.t, at.out])),
        _ => None,
    };
    sk.constraints.iter().enumerate().filter_map(|(i, c)| Some((i, spot(c)?))).collect()
}

#[test]
fn moving_an_angle_an_arc_radius_and_an_offset_changes_nothing_else() {
    let (mut s, places) = angle_arc_and_offset();
    for place in places {
        let before = s.active_sketch().unwrap().clone();
        let index = s.execute("place_dimension", &place).unwrap().value["constraint"].as_u64().unwrap() as usize;
        assert_eq!(moved_spots(&s).iter().map(|m| m.0).collect::<Vec<_>>(), [index], "{place}");
        let after = s.active_sketch().unwrap().clone();
        assert_eq!(after.entities, before.entities, "{place}");
        assert!(after.constraints[index].same_dimension(&before.constraints[index]));
        let mut others = after.constraints.clone();
        others.remove(index);
        let mut was = before.constraints.clone();
        was.remove(index);
        assert_eq!(others, was, "{place}");
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.active_sketch().unwrap().constraints, before.constraints);
        s.execute("redo", &json!({})).unwrap();
        assert_eq!(s.active_sketch().unwrap().constraints, after.constraints);
        s.execute("undo", &json!({})).unwrap();
    }
}

#[test]
fn moving_an_angle_an_arc_radius_or_an_offset_refuses_bad_input() {
    let (mut s, places) = angle_arc_and_offset();
    let with = |place: &serde_json::Value, key: &str, v: serde_json::Value| {
        let mut p = place.clone();
        p[key] = v;
        p
    };
    let (angle, arc, offset) = (&places[0], &places[1], &places[2]);
    let mut bad = vec![
        with(angle, "elements", json!([side(0)])),
        with(angle, "elements", json!([side(1), side(0)])),
        with(angle, "elements", json!([side(3), side(4)])),
        with(offset, "elements", json!([side(3)])),
        with(offset, "elements", json!([side(3), side(4)])),
        with(arc, "elements", json!([rim(3)])),
    ];
    for x in [json!(f64::NAN), json!("1/0"), json!(1e300), json!(null)] {
        bad.extend([
            with(angle, "out", x.clone()),
            with(angle, "along", x.clone()),
            with(arc, "along", x.clone()),
            with(arc, "angle", x.clone()),
            with(offset, "t", x.clone()),
            with(offset, "out", x),
        ]);
    }
    let before = s.active_sketch().unwrap().clone();
    for p in bad {
        let err = s.execute("place_dimension", &p).map(|o| o.value);
        assert!(matches!(err, Err(crate::EngineError::BadParams(_))), "{p}: {err:?}");
        assert_eq!(s.active_sketch().unwrap().constraints, before.constraints, "{p}");
    }
    // A rebuild that lost the dimension skips the step.
    s.replaying = true;
    assert!(s.execute("place_dimension", &with(angle, "elements", json!([side(3), side(4)]))).is_ok());
    s.replaying = false;
    assert_eq!(s.active_sketch().unwrap().constraints, before.constraints);
}

#[test]
fn a_typed_angle_arc_radius_or_offset_keeps_its_place() {
    let (mut s, places) = angle_arc_and_offset();
    let copy = offset_pair(&s)[1]["entity"].clone();
    for (place, retyped) in [
        (&places[0], json!({"kind": "angle", "entities": [0, 1], "value": 45})),
        (&places[1], json!({"kind": "radius", "entities": [2], "value": 7})),
        (&places[2], json!({"kind": "offset", "entities": [copy], "value": 4})),
    ] {
        s.execute("place_dimension", place).unwrap();
        let before: Vec<_> = moved_spots(&s).into_iter().map(|m| m.1).collect();
        s.execute("constrain", &retyped).unwrap();
        assert_eq!(moved_spots(&s).into_iter().map(|m| m.1).collect::<Vec<_>>(), before, "{retyped}");
        s.execute("undo", &json!({})).unwrap();
        s.execute("undo", &json!({})).unwrap();
    }
}

#[test]
fn an_angle_typed_with_its_lines_the_other_way_round_keeps_its_place_from_the_other_side() {
    let (mut s, places) = angle_arc_and_offset();
    s.execute("place_dimension", &places[0]).unwrap();
    s.execute("constrain", &json!({"kind": "angle", "entities": [1, 0], "value": 45})).unwrap();
    let spots = moved_spots(&s);
    assert_eq!(spots.len(), 1, "{spots:?}");
    let (out, along) = (spots[0].1[0].as_f64().unwrap(), spots[0].1[1].as_f64().unwrap());
    assert!((out - 7.0).abs() < 1e-9 && (along - (1.0 - 1.3)).abs() < 1e-9, "{spots:?}");
}

#[test]
fn moved_angles_arc_radii_and_offsets_follow_renumbering_and_rebuilds() {
    let (mut s, places) = angle_arc_and_offset();
    for place in &places {
        s.execute("place_dimension", place).unwrap();
    }
    let id = s.active_sketch.unwrap();
    let spots: Vec<_> = moved_spots(&s).into_iter().map(|m| m.1).collect();
    assert_eq!(spots.len(), 3);
    s.execute("exit_sketching", &json!({})).unwrap();
    s.rebuild(s.doc.history.clone(), crate::history::Strict::All).unwrap();
    s.active_sketch = Some(id);
    assert_eq!(moved_spots(&s).into_iter().map(|m| m.1).collect::<Vec<_>>(), spots, "after a rebuild");
    // The arc goes: the outline and its copy are numbered one lower, their offset's place goes with them.
    s.selection = vec![Pick::SketchEntity { sketch: id, entity: 2 }];
    s.execute("delete", &json!({})).unwrap();
    let left: Vec<_> = moved_spots(&s).into_iter().map(|m| m.1).collect();
    assert_eq!(left, [spots[0].clone(), spots[2].clone()]);
}

#[test]
fn an_offset_is_deleted_by_one_of_its_pairs() {
    let (mut s, _) = angle_arc_and_offset();
    let before = s.active_sketch().unwrap().clone();
    let pair = offset_pair(&s);
    s.execute("delete_constraint", &json!({"kind": "offset", "elements": pair})).unwrap();
    let after = s.active_sketch().unwrap().clone();
    assert_eq!(after.entities, before.entities, "the copy stays where it is");
    assert!(!after.constraints.iter().any(|c| matches!(c, shapecraft_doc::Constraint::Offset { .. })));
    let mut wanted = before.constraints.clone();
    wanted.retain(|c| !matches!(c, shapecraft_doc::Constraint::Offset { .. }));
    assert!(wanted.iter().all(|c| after.constraints.contains(c)), "nothing else goes");
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.active_sketch().unwrap().constraints, before.constraints);
    s.execute("redo", &json!({})).unwrap();
    assert_eq!(s.active_sketch().unwrap().constraints, after.constraints);
    // A rebuild that already lost it deletes nothing.
    s.replaying = true;
    assert!(s.execute("delete_constraint", &json!({"kind": "offset", "elements": pair})).is_ok());
    s.replaying = false;
    assert_eq!(s.active_sketch().unwrap().constraints, after.constraints);
    assert!(s.execute("delete_constraint", &json!({"kind": "offset", "elements": pair})).is_err());
}

#[test]
fn an_unlocked_offsets_copy_moves_on_its_own_with_its_corners_joined() {
    let (mut s, _) = angle_arc_and_offset();
    let pair = offset_pair(&s);
    s.execute("delete_constraint", &json!({"kind": "offset", "elements": pair})).unwrap();
    let id = s.active_sketch.unwrap();
    let source = s.active_sketch().unwrap().entities[3..7].to_vec();
    // Push one side of the copy 5 further out; the solver keeps its neighbours on its ends.
    let copy = pair[1]["entity"].as_u64().unwrap() as usize;
    let shapecraft_doc::SketchEntity::Line { a, b } = s.active_sketch().unwrap().entities[copy] else { panic!() };
    let n = (b - a).normalize().perp() * 5.0 * if (a + b).y / 2.0 < 50.0 { -1.0 } else { 1.0 };
    let moved = json!({"type": "line", "a": [a.x + n.x, a.y + n.y], "b": [b.x + n.x, b.y + n.y]});
    s.execute("set_entity", &json!({"sketch": id.0, "entities": [[copy, moved]]})).unwrap();
    let sk = s.active_sketch().unwrap();
    assert_eq!(sk.entities[3..7], source[..], "the source doesn't follow");
    let ends: Vec<glam::DVec2> = sk.entities[7..11].iter().flat_map(shapecraft_doc::constraints::points).collect();
    for p in &ends {
        assert!(ends.iter().filter(|q| q.distance(*p) < 1e-6).count() >= 2, "a corner came apart at {p}: {ends:?}");
    }
}

#[test]
fn deleting_an_offset_after_its_copy_was_moved_by_hand_removes_only_it() {
    let (mut s, places) = angle_arc_and_offset();
    s.execute("place_dimension", &places[2]).unwrap();
    let copy = offset_pair(&s)[1]["entity"].clone();
    s.execute("constrain", &json!({"kind": "offset", "entities": [copy], "value": 6})).unwrap();
    let before = s.active_sketch().unwrap().clone();
    s.execute("delete_constraint", &json!({"kind": "offset", "elements": offset_pair(&s)})).unwrap();
    let after = s.active_sketch().unwrap();
    assert_eq!(after.entities, before.entities);
    let offset = |c: &shapecraft_doc::Constraint| matches!(c, shapecraft_doc::Constraint::Offset { .. });
    assert!(before.constraints.iter().filter(|c| !offset(c)).all(|c| after.constraints.contains(c)));
    let added = after.constraints.iter().filter(|c| !before.constraints.contains(c));
    assert!(added.into_iter().all(|c| matches!(c, shapecraft_doc::Constraint::Coincident { .. })), "only its corners' joins");
    assert!(!after.constraints.iter().any(offset));
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(moved_spots(&s).len(), 1, "it comes back with its place");
}

#[test]
fn angle_on_a_chained_profile_keeps_its_corners() {
    use shapecraft_doc::SketchEntity;
    for order in [[1u32, 2], [2, 1]] {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        let pts = [[0.0, 0.0], [-41.0, 0.0], [-41.0, 6.0], [-34.9, 20.0], [0.0, 20.0]];
        for i in 0..5 {
            s.execute("line", &json!({"a": pts[i], "b": pts[(i + 1) % 5], "hold": true})).unwrap();
        }
        let id = s.active_sketch.unwrap();
        s.execute("constrain", &json!({"kind": "distance", "value": 41, "entities": [0]})).unwrap();
        s.execute("constrain", &json!({"kind": "distance", "value": 6, "entities": [1]})).unwrap();
        for angle in [135.0, 120.0] {
            s.execute("constrain", &json!({"kind": "angle", "value": angle, "entities": order})).unwrap();
            let sk = s.doc.sketch(id).unwrap();
            let ends: Vec<_> = sk
                .entities
                .iter()
                .map(|e| match e {
                    SketchEntity::Line { a, b } => (*a, *b),
                    other => panic!("not a line: {other:?}"),
                })
                .collect();
            for i in 0..5 {
                let gap = ends[i].1.distance(ends[(i + 1) % 5].0);
                assert!(gap < 1e-6, "order {order:?}, {angle}°: corner {i} gap {gap}");
            }
            assert!((ends[0].0.distance(ends[0].1) - 41.0).abs() < 1e-6, "order {order:?}: bottom {:?}", ends[0]);
            assert!((ends[1].0.distance(ends[1].1) - 6.0).abs() < 1e-6, "order {order:?}: left {:?}", ends[1]);
            // The angle inside the profile at the corner the two lines share (edge 1's end = edge 2's start).
            let corner = ends[1].1;
            let got = (ends[1].0 - corner).angle_to(ends[2].1 - corner).abs().to_degrees();
            assert!((got - angle).abs() < 1e-6, "order {order:?}: angle {got}, wanted {angle}");
        }
    }
}

/// Three lines in a chain, the ones in `locked` held still.
fn chain_with_locks(locked: &[u32]) -> (Session, shapecraft_doc::ItemId) {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    let pts = [[0.0, 0.0], [10.0, 0.0], [13.0, 11.0], [30.0, 17.0]];
    for i in 0..3 {
        s.execute("line", &json!({"a": pts[i], "b": pts[i + 1], "hold": true})).unwrap();
    }
    for i in locked {
        s.execute("constrain", &json!({"kind": "lock", "entities": [i]})).unwrap();
    }
    let id = s.active_sketch.unwrap();
    (s, id)
}

#[test]
fn an_angle_leaves_a_locked_line_joined_at_the_turning_end_in_place() {
    let (mut s, id) = chain_with_locks(&[2]);
    let locked = s.doc.sketch(id).unwrap().entities[2].clone();
    s.execute("constrain", &json!({"kind": "angle", "value": 120, "entities": [0, 1]})).unwrap();
    let es = &s.doc.sketch(id).unwrap().entities;
    assert_eq!(es[2], locked);
    assert!((angle_between(&es[0], &es[1], 120.0) - 120.0).abs() < 1e-4);
    let (first, turned, held) = (ends_of(&es[0]), ends_of(&es[1]), ends_of(&es[2]));
    assert!(turned.1.distance(held.0) < 1e-5, "the join to the locked line opened: {turned:?} {held:?}");
    assert!(first.1.distance(turned.0) < 1e-5, "the corner opened: {first:?} {turned:?}");
}

#[test]
fn an_angle_on_a_line_locked_at_both_ends_is_refused() {
    let (mut s, id) = chain_with_locks(&[0, 2]);
    let before = s.doc.sketch(id).unwrap().clone();
    let r = s.execute("constrain", &json!({"kind": "angle", "value": 120, "entities": [0, 1]}));
    assert!(r.is_err(), "both ends are held, so nothing can turn: {r:?}");
    let after = s.doc.sketch(id).unwrap();
    assert_eq!(after.entities, before.entities);
    assert_eq!(after.constraints, before.constraints);
}

#[test]
fn an_angle_between_lines_ending_on_a_locked_line_moves_their_corner() {
    use glam::DVec2;
    let (left, right) = (DVec2::ZERO, DVec2::new(60.0, 0.0));
    // The left side keeps its 45°, so the other two corners are 103° and 32°.
    let corner = DVec2::from_angle(45f64.to_radians()) * 60.0 * 32f64.to_radians().sin() / 103f64.to_radians().sin();
    for picked in [[1, 2], [2, 1]] {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        for (a, b) in [([0, 0], [60, 0]), ([0, 0], [30, 30]), ([60, 0], [30, 30])] {
            s.execute("line", &json!({"a": a, "b": b, "hold": true})).unwrap();
        }
        s.execute("constrain", &json!({"kind": "lock", "entities": [0]})).unwrap();
        s.execute("constrain", &json!({"kind": "angle", "value": 45, "entities": [0, 1]})).unwrap();
        let id = s.active_sketch.unwrap();
        let base = s.doc.sketch(id).unwrap().entities[0].clone();
        s.execute("constrain", &json!({"kind": "angle", "value": 103, "entities": picked})).unwrap();
        let es = &s.doc.sketch(id).unwrap().entities;
        assert_eq!(es[0], base);
        for (side, foot) in [(&es[1], left), (&es[2], right)] {
            let (a, b) = ends_of(side);
            assert!(a.distance(foot) < 1e-4 && b.distance(corner) < 1e-4, "{picked:?}: {a} {b}, not {foot} {corner}");
        }
    }
}

fn lock_kinds(s: &Session) -> (usize, usize) {
    use shapecraft_doc::Constraint;
    let cs = &s.active_sketch().unwrap().constraints;
    (
        cs.iter().filter(|c| matches!(c, Constraint::Lock { .. })).count(),
        cs.iter().filter(|c| matches!(c, Constraint::LockPoint { .. })).count(),
    )
}

#[test]
fn locking_a_point_and_a_line_together_is_one_step() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 1]})).unwrap();
    s.execute("line", &json!({"a": [12, 3], "b": [14, 9]})).unwrap();
    s.execute("constrain", &json!({"kind": "lock", "entities": [1], "elements": [{"kind": "point", "entity": 0, "index": 0}]})).unwrap();
    assert_eq!(lock_kinds(&s), (1, 1));
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(lock_kinds(&s), (0, 0));
}

#[test]
fn locking_again_adds_only_what_was_free() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 1]})).unwrap();
    let a = json!({"kind": "point", "entity": 0, "index": 0});
    let b = json!({"kind": "point", "entity": 0, "index": 1});
    s.execute("constrain", &json!({"kind": "lock", "elements": [a]})).unwrap();
    s.execute("constrain", &json!({"kind": "lock", "elements": [a, b]})).unwrap();
    assert_eq!(lock_kinds(&s), (0, 2));
    let err = s.execute("constrain", &json!({"kind": "lock", "elements": [a, b]})).unwrap_err();
    assert!(err.to_string().contains("already locked"), "{err}");
}

#[test]
fn unlock_frees_points_and_curves_in_one_step() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 1]})).unwrap();
    s.execute("line", &json!({"a": [12, 3], "b": [14, 9]})).unwrap();
    let a = json!({"kind": "point", "entity": 0, "index": 0});
    s.execute("constrain", &json!({"kind": "lock", "entities": [1], "elements": [a]})).unwrap();
    s.execute("unlock", &json!({"entities": [1], "elements": [a]})).unwrap();
    assert_eq!(lock_kinds(&s), (0, 0));
    let err = s.execute("unlock", &json!({"entities": [1], "elements": [a]})).unwrap_err();
    assert!(err.to_string().contains("not locked"), "{err}");
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(lock_kinds(&s), (1, 1));
}

#[test]
fn a_length_that_would_move_a_locked_point_is_refused() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [10, 0]})).unwrap();
    let ends = [json!({"kind": "point", "entity": 0, "index": 0}), json!({"kind": "point", "entity": 0, "index": 1})];
    s.execute("constrain", &json!({"kind": "lock", "elements": ends})).unwrap();
    let before = s.active_sketch().unwrap().entities.clone();
    assert!(s.execute("constrain", &json!({"kind": "distance", "entities": [0], "value": 20})).is_err());
    assert_eq!(s.active_sketch().unwrap().entities, before);
}

#[test]
fn an_explicit_entities_lock_ignores_selected_points() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 1]})).unwrap();
    s.execute("line", &json!({"a": [12, 3], "b": [14, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.selection = vec![Pick::SketchPoint { sketch: id, entity: 0, index: 0 }, Pick::SketchEntity { sketch: id, entity: 1 }];
    s.execute("constrain", &json!({"kind": "lock", "entities": [1]})).unwrap();
    assert_eq!(lock_kinds(&s), (1, 0));
}

#[test]
fn a_lock_from_the_selection_takes_only_curves() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [0, 0], "b": [5, 1]})).unwrap();
    s.execute("line", &json!({"a": [12, 3], "b": [14, 9]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.selection = vec![Pick::SketchPoint { sketch: id, entity: 0, index: 0 }, Pick::SketchEntity { sketch: id, entity: 1 }];
    s.execute("constrain", &json!({"kind": "lock"})).unwrap();
    assert_eq!(lock_kinds(&s), (1, 0));
}

#[test]
fn moving_a_curve_with_a_locked_point_is_refused() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [2, 2], "b": [10, 3]})).unwrap();
    let id = s.active_sketch.unwrap();
    s.execute("constrain", &json!({"kind": "lock", "elements": [{"kind": "point", "entity": 0, "index": 1}]})).unwrap();
    let before = s.active_sketch().unwrap().entities.clone();
    s.selection = vec![shapecraft_doc::Pick::SketchEntity { sketch: id, entity: 0 }];
    let err = s.execute("translate", &json!({"by": [5, 0, 0]})).unwrap_err();
    assert!(err.to_string().contains("Locked point can't be moved."), "{err}");
    assert_eq!(s.active_sketch().unwrap().entities, before);
}

#[test]
fn a_fillet_or_chamfer_at_a_locked_corner_is_refused() {
    for (command, params) in [("sketch_fillet", json!({"radius": 2})), ("sketch_chamfer", json!({"distance": 2}))] {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [7, 5], "size": [10, 6]})).unwrap();
        let corner = shapecraft_doc::constraints::Element::Point { entity: 0, index: 1 };
        let at = shapecraft_doc::constraints::point_of(&s.active_sketch().unwrap().entities, corner).unwrap();
        s.execute("constrain", &json!({"kind": "lock", "elements": [{"kind": "point", "entity": 0, "index": 1}]})).unwrap();
        let before = s.active_sketch().unwrap().entities.clone();
        let mut params = params;
        params["corners"] = json!([[at.x, at.y]]);
        let err = s.execute(command, &params).unwrap_err();
        assert!(err.to_string().contains("Locked point can't be moved."), "{command}: {err}");
        assert_eq!(s.active_sketch().unwrap().entities, before, "{command}");
    }
}

#[test]
fn a_fillet_away_from_a_lock_left_within_solve_tolerance_goes_ahead() {
    use shapecraft_doc::constraints::Constraint;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [70, 50], "size": [100, 60]})).unwrap();
    s.execute("rectangle", &json!({"center": [-70, -50], "size": [40, 20]})).unwrap();
    s.execute("constrain", &json!({"kind": "lock", "elements": [{"kind": "point", "entity": 0, "index": 1}]})).unwrap();
    // A solve may leave a locked point a hair off its lock, well inside the solver's tolerance for a sketch this size.
    let id = s.active_sketch.unwrap();
    for c in &mut s.doc.sketch_mut(id).unwrap().constraints {
        if let Constraint::LockPoint { at, .. } = c {
            at.x += 1e-8;
        }
    }
    let far = shapecraft_doc::constraints::point_of(
        &s.active_sketch().unwrap().entities,
        shapecraft_doc::constraints::Element::Point { entity: 4, index: 1 },
    )
    .unwrap();
    s.execute("sketch_fillet", &json!({"radius": 2, "corners": [[far.x, far.y]]})).unwrap();
}

#[test]
fn a_sketch_with_a_locked_corner_both_sizes_and_its_angle_reads_defined() {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"center": [7, 5], "size": [10, 6]})).unwrap();
    let defined = |s: &mut Session| s.execute("inspect", &json!({})).unwrap().value["sketches"][0]["defined"].clone();
    s.execute("constrain", &json!({"kind": "lock", "elements": [{"kind": "point", "entity": 0, "index": 0}]})).unwrap();
    assert_eq!(defined(&mut s), json!(false));
    s.execute("constrain", &json!({"kind": "distance", "entities": [0], "value": 10})).unwrap();
    s.execute("constrain", &json!({"kind": "distance", "entities": [1], "value": 6})).unwrap();
    // A rectangle keeps its square corners but can still turn about the locked corner.
    assert_eq!(defined(&mut s), json!(false));
    s.execute("constrain", &json!({"kind": "horizontal_vertical", "entities": [0]})).unwrap();
    assert_eq!(defined(&mut s), json!(true));
}

/// Every rectangle holds square corners, not the sketch's axes: a corner pulled round turns it and it stays square.
#[test]
fn rectangles_hold_right_angles_and_can_turn() {
    use glam::DVec2;
    use shapecraft_doc::{Constraint as C, Element, SketchEntity as E, constraints};
    use std::collections::BTreeSet;
    let side = |entity| Element::Segment { entity, index: 0 };
    for params in [
        json!({"corner": [0, 0], "opposite": [20, 10]}),
        json!({"center": [50, 50], "size": [20, 10]}),
        json!({"points": [[100, 0], [120, 5], [118, 15]]}),
    ] {
        let mut s = session();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &params).unwrap();
        let sk = s.active_sketch().unwrap().clone();
        for (x, y) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
            assert!(sk.constraints.contains(&C::Perpendicular { a: side(x), b: side(y) }), "{params}: {x}-{y}");
        }
        assert!(
            !sk.constraints.iter().any(|c| matches!(c, C::Horizontal { .. } | C::Vertical { .. } | C::Parallel { .. })),
            "{params}: {:?}",
            sk.constraints
        );
    }
    // The corner rectangle's first corner is held on the origin; its next corner is pulled up and round.
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
    let sk = s.active_sketch().unwrap().clone();
    let mut cs = sk.constraints.clone();
    cs.push(C::Coincident { a: Element::Point { entity: 1, index: 0 }, b: Element::origin_at(DVec2::new(19.4, 4.8)).unwrap() });
    let out = constraints::solve(&sk.entities, &cs, &BTreeSet::new()).expect("the rectangle turns");
    for c in &cs {
        assert!(constraints::residuals(&out, c).unwrap().iter().all(|r| r.abs() < 1e-6), "{c:?}");
    }
    let (E::Line { a: a0, b: b0 }, E::Line { a: a1, b: b1 }) = (&out[0], &out[1]) else { panic!("not lines") };
    let (d0, d1) = (*b0 - *a0, *b1 - *a1);
    assert!(d0.y.abs() > 4.0, "it turned: {d0}");
    assert!(d0.normalize().dot(d1.normalize()).abs() < 1e-6, "still square: {d0} {d1}");
}

/// A line and an arc closing a half disc of radius 10 on XY (sketch 1), then an open sketch 20 above it on an offset
/// plane.
fn half_disc_and_a_sketch_above() -> (Session, shapecraft_doc::ItemId, shapecraft_doc::ItemId) {
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("line", &json!({"a": [-10, 0], "b": [10, 0]})).unwrap();
    s.execute("arc", &json!({"a": [10, 0], "mid": [0, 10], "b": [-10, 0]})).unwrap();
    let low = s.active_sketch.unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("offset_plane", &json!({"from": "xy", "distance": 20})).unwrap();
    let plane = s.doc.planes[0].id.0;
    s.execute("sketch", &json!({"construction": plane})).unwrap();
    let high = s.active_sketch.unwrap();
    (s, low, high)
}

/// #201: another sketch's curves are copied straight up onto the open sketch, as the curves they are; a wall lofted
/// between the two follows guides drawn from one to the other.
#[test]
fn project_copies_another_sketchs_curves() {
    use shapecraft_doc::{Pick, SketchEntity as E};
    let (mut s, low, high) = half_disc_and_a_sketch_above();
    s.execute("project", &json!({"curves": [{"sketch": low.0, "entity": 0}]})).unwrap();
    s.selection = vec![Pick::SketchEntity { sketch: low, entity: 1 }];
    s.execute("project", &json!({})).unwrap();
    assert_eq!(s.selection, [Pick::SketchEntity { sketch: high, entity: 1 }], "the copy is picked");
    let (a, b) = (s.doc.sketch(low).unwrap().clone(), s.doc.sketch(high).unwrap().clone());
    assert!(matches!(b.entities[..], [E::Line { .. }, E::Arc { .. }]), "{:?}", b.entities);
    for (e, f) in a.entities.iter().zip(&b.entities) {
        for (p, q) in e.outline().iter().zip(f.outline()) {
            assert!((a.plane.to_world(*p) + 20.0 * glam::DVec3::Z).distance(b.plane.to_world(q)) < 1e-9);
        }
    }
    assert_eq!(b.regions().len(), 1, "the copies close the same outline");
    // Again: they're there already, so they're only picked.
    let again = s.execute("project", &json!({"curves": [{"sketch": low.0}]})).unwrap();
    assert!(!again.changed && s.selection.len() == 2 && s.doc.sketch(high).unwrap().entities.len() == 2);
    // The sketch's own curves, one that isn't there and one of no sketch.
    for bad in [json!({"sketch": high.0, "entity": 0}), json!({"sketch": low.0, "entity": 9}), json!({"sketch": 999})] {
        assert!(s.execute("project", &json!({"curves": [bad]})).is_err());
    }
    s.selection = vec![Pick::SketchEntity { sketch: high, entity: 0 }];
    assert!(s.execute("project", &json!({})).is_err());
    assert_eq!(s.doc.sketch(high).unwrap().entities.len(), 2);
    s.execute("exit_sketching", &json!({})).unwrap();

    // Guides from corner to corner, bulging 4 mm.
    s.execute("sketch", &json!({"plane": "xz"})).unwrap();
    let side = s.active_sketch.unwrap();
    let pl = s.doc.sketch(side).unwrap().plane;
    let uv = |x: f64, z: f64| pl.to_local(glam::dvec3(x, 0.0, z)).to_array();
    for x in [1.0, -1.0] {
        s.execute("arc", &json!({"a": uv(10.0 * x, 0.0), "mid": uv(14.0 * x, 10.0), "b": uv(10.0 * x, 20.0)})).unwrap();
    }
    s.execute("exit_sketching", &json!({})).unwrap();
    let profiles = json!([{"sketch": low.0, "region": 0}, {"sketch": high.0, "region": 0}]);
    s.execute("loft", &json!({"profiles": profiles, "guides": [{"sketch": side.0, "entities": [0, 1]}]})).unwrap();
    let bb = s.kernel.bounds(&s.doc.bodies[0].shape).unwrap();
    assert!((bb.max.x - 14.0).abs() < 0.05 && (bb.min.x + 14.0).abs() < 0.05 && (bb.max.z - 20.0).abs() < 1e-3, "{bb:?}");
}

/// On a plane at a slant a circle is an ellipse; a line that runs straight at the sketch is refused, and leaves nothing.
#[test]
fn project_flattens_curves_onto_a_tilted_sketch() {
    use shapecraft_doc::SketchEntity as E;
    let mut s = session();
    s.execute("sketch", &json!({"plane": "xy"})).unwrap();
    s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
    s.execute("line", &json!({"a": [30, 0], "b": [30, 10]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    s.execute("sketch", &json!({"origin": [0, 0, 20], "normal": [0, 3f64.sqrt() / 2.0, 0.5], "x_dir": [1, 0, 0]})).unwrap();
    s.execute("project", &json!({"curves": [{"sketch": 1, "entity": 0}]})).unwrap();
    let made = &s.active_sketch().unwrap().entities;
    assert!(matches!(made[..], [E::Ellipse { rx, ry, .. }] if (rx - 10.0).abs() < 1e-9 && (ry - 5.0).abs() < 1e-9), "{made:?}");
    s.execute("exit_sketching", &json!({})).unwrap();

    s.execute("sketch", &json!({"origin": [0, 50, 0], "normal": [0, 1, 0]})).unwrap();
    let err = s.execute("project", &json!({"curves": [{"sketch": 1, "entity": 1}]})).unwrap_err().to_string();
    assert!(err.contains("runs straight at the sketch"), "{err}");
    assert!(s.active_sketch().unwrap().entities.is_empty());
    // With others along, only what has a shape there is copied.
    s.execute("project", &json!({"curves": [{"sketch": 1}]})).unwrap();
    let made = &s.active_sketch().unwrap().entities;
    assert!(matches!(made[..], [E::Line { a, b }] if (a.distance(b) - 20.0).abs() < 1e-9), "{made:?}");
}

/// A rebuild copies the curves as they are then: moved with their sketch, found again after one before them is
/// deleted, and left where they were once their sketch is gone.
#[test]
fn projected_curves_follow_their_sketch() {
    use shapecraft_doc::{Pick, SketchEntity as E};
    let (mut s, low, high) = half_disc_and_a_sketch_above();
    s.execute("project", &json!({"curves": [{"sketch": low.0, "entity": 1}]})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let top = |s: &Session| {
        let sk = s.doc.sketch(high).unwrap();
        let [E::Arc { mid, .. }] = sk.entities[..] else { panic!("{:?}", sk.entities) };
        sk.plane.to_world(mid)
    };
    assert!(top(&s).distance(glam::dvec3(0.0, 10.0, 20.0)) < 1e-9);
    // The line before it goes: the arc is curve 0 now.
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    s.selection = vec![Pick::SketchEntity { sketch: low, entity: 0 }];
    s.execute("delete", &json!({})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    assert!(top(&s).distance(glam::dvec3(0.0, 10.0, 20.0)) < 1e-9);
    // Then the arc is made taller.
    s.execute("edit_sketch_step", &json!({"step": 0})).unwrap();
    let taller = json!({"type": "arc", "a": [10, 0], "mid": [0, 13], "b": [-10, 0]});
    s.execute("set_entity", &json!({"sketch": low.0, "entity": 0, "value": taller})).unwrap();
    s.execute("exit_sketching", &json!({})).unwrap();
    let from = s.doc.sketch(low).unwrap();
    let [E::Arc { mid, .. }] = from.entities[..] else { panic!("{:?}", from.entities) };
    let above = from.plane.to_world(mid) + 20.0 * glam::DVec3::Z;
    assert!(above.y > 10.5 && top(&s).distance(above) < 1e-9, "{} {above}", top(&s));
    s.execute("suppress_step", &json!({"step": 0, "suppressed": true})).unwrap();
    assert!(s.doc.sketch(low).is_none());
    assert!(top(&s).distance(above) < 1e-9, "{}", top(&s));
    assert!(s.doc.history.iter().all(|h| h.error.is_none()));
}
