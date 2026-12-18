//! Dragging angles, radius leaders, offsets, ellipse radii and arc sweeps, with real presses and drags.

#![allow(clippy::unwrap_used, clippy::panic)]

use egui::{Context, Event, Pos2};
use glam::DVec2;
use serde_json::{Value, json};
use shapecraft_doc::{AngleSpot, Constraint, Pick};
use shapecraft_render::StandardView;

use super::dimension_plane::{PlaneProjection, SpanStyle};
use super::dimensions::DimLine;
use super::in_app::{drag, frame, look_from, middle, painted_values, pass, screen, sketch_with, tap};
use super::label_drag::MovableLabel;
use crate::workspace::Workspace;
use crate::workspace::tools::Tool;
use crate::workspace::viewport::dimensions::DimKind;

/// An open sketch made with these commands, seen straight from above.
fn sketch(steps: &[Value]) -> (Workspace, Context) {
    let (mut ws, ctx) = sketch_with(steps);
    look_from(&ctx, &mut ws, StandardView::Top);
    (ws, ctx)
}

fn curve(ws: &Workspace, entity: u32) -> Pick {
    Pick::SketchEntity { sketch: ws.session.active_sketch.unwrap(), entity }
}

fn entities(ws: &Workspace) -> Vec<shapecraft_doc::SketchEntity> {
    ws.session.active_sketch().unwrap().entities.clone()
}

/// The open sketch's constraints with every value in its automatic place.
fn values(ws: &Workspace) -> Vec<Constraint> {
    let mut all = ws.session.active_sketch().unwrap().constraints.clone();
    for c in &mut all {
        match c {
            Constraint::Distance { spot, .. } | Constraint::PointDistance { spot, .. } => *spot = None,
            Constraint::Radius { spot, .. } => *spot = None,
            Constraint::Angle { spot, .. } => *spot = None,
            Constraint::Offset { at, .. } => at.out = None,
            _ => {}
        }
    }
    all
}

/// The open sketch's movable value of this kind.
fn movable(ws: &Workspace, kind: DimKind) -> MovableLabel {
    ws.movable_labels().into_iter().find(|l| l.opens.kind == kind).unwrap_or_else(|| panic!("no {kind:?} value"))
}

#[track_caller]
fn near(got: Pos2, want: Pos2, what: &str) {
    assert!(got.distance(want) < 1.0, "{what}: {got:?} is not {want:?}");
}

/// Two lines from the origin 60° apart: along X (0) and up to the right (1).
fn corner() -> [Value; 2] {
    [json!(["line", {"a": [0, 0], "b": [20, 0]}]), json!(["line", {"a": [0, 0], "b": [10, 17.320508]}])]
}

fn kept_corner() -> (Workspace, Context) {
    let [a, b] = corner();
    sketch(&[a, b, json!(["constrain", {"kind": "angle", "entities": [0, 1], "value": 60}])])
}

fn kept_angle(ws: &Workspace) -> Option<AngleSpot> {
    ws.session.active_sketch().unwrap().constraints.iter().find_map(|c| match c {
        Constraint::Angle { spot, .. } => Some(*spot),
        _ => None,
    })?
}

/// Drags the angle's value to `to` (a point of the sketch).
fn drag_angle(ctx: &Context, ws: &mut Workspace, to: DVec2) {
    let from = movable(ws, DimKind::Angle).center;
    let to = screen(ws, to);
    drag(ctx, ws, from, to);
}

#[test]
fn an_unmoved_angle_sits_where_it_did() {
    let (ws, _ctx) = kept_corner();
    let a = &ws.angle_dims()[0];
    // Automatic place: on the line halfway between the sides.
    let at = ws.on_sketch(a.label).unwrap();
    assert!((at.to_angle().to_degrees() - 30.0).abs() < 0.5, "{at}");
    assert!(!a.opposite);
}

#[test]
fn a_kept_angle_moves_out_and_past_a_side() {
    let (mut ws, ctx) = kept_corner();
    let (was, sizes, depth) = (entities(&ws), values(&ws), ws.session.undo_depth());
    let out = DVec2::from_angle(30f64.to_radians()) * 30.0;
    drag_angle(&ctx, &mut ws, out);
    let spot = kept_angle(&ws).unwrap();
    assert!((spot.along - 0.5).abs() < 0.05 && spot.out > 20.0, "{spot:?}");
    near(ws.angle_dims()[0].label, screen(&ws, out), "the value is where it was let go");
    assert_eq!((entities(&ws), values(&ws), ws.session.undo_depth()), (was.clone(), sizes.clone(), depth + 1));
    drag_angle(&ctx, &mut ws, DVec2::from_angle(-20f64.to_radians()) * 25.0);
    let spot = kept_angle(&ws).unwrap();
    assert!(spot.along < 0.0 && spot.out > 0.0, "past the first side: {spot:?}");
    let a = &ws.angle_dims()[0];
    assert!(a.arc.sweep.abs() > (a.sides[1] - a.sides[0]).abs() + 1e-6, "the arc runs on past it");
    ws.run("undo", json!({})).unwrap();
    assert!((kept_angle(&ws).unwrap().along - 0.5).abs() < 0.05);
}

#[test]
fn an_angle_dragged_across_its_corner_goes_to_the_opposite_angle() {
    let (mut ws, ctx) = kept_corner();
    drag_angle(&ctx, &mut ws, DVec2::new(-10.0, -8.0));
    let spot = kept_angle(&ws).unwrap();
    assert!(spot.out < 0.0, "{spot:?}");
    assert!(ws.angle_dims()[0].opposite);
    near(ws.angle_dims()[0].label, screen(&ws, DVec2::new(-10.0, -8.0)), "where it was let go");
}

#[test]
fn an_angle_never_goes_to_the_two_side_angles() {
    let (mut ws, ctx) = kept_corner();
    for (to, past_second) in [(DVec2::new(-12.0, 6.0), true), (DVec2::new(12.0, -14.0), false)] {
        drag_angle(&ctx, &mut ws, to);
        let spot = kept_angle(&ws).unwrap();
        assert!(spot.out > 0.0 && !ws.angle_dims()[0].opposite, "{to}: {spot:?}");
        assert_eq!(spot.along > 1.0, past_second, "{to}: {spot:?}");
        assert_eq!(spot.along < 0.0, !past_second, "{to}: {spot:?}");
    }
}

#[test]
fn a_picked_corners_angle_moves_and_is_forgotten_when_let_go() {
    let (mut ws, ctx) = sketch(&corner());
    ws.session.selection = vec![curve(&ws, 0), curve(&ws, 1)];
    frame(&ctx, &mut ws, Vec::new());
    let (was, depth) = (entities(&ws), ws.session.undo_depth());
    let to = DVec2::from_angle(30f64.to_radians()) * 30.0;
    drag_angle(&ctx, &mut ws, to);
    assert_eq!((entities(&ws), ws.session.undo_depth()), (was, depth), "nothing kept");
    assert!(matches!(ws.label_spots[..], [(_, Constraint::Angle { spot: Some(_), .. })]), "{:?}", ws.label_spots);
    near(ws.angle_dims()[0].label, screen(&ws, to), "moved");
    ws.session.selection.clear();
    frame(&ctx, &mut ws, Vec::new());
    assert!(ws.label_spots.is_empty());
}

#[test]
fn typing_a_moved_picked_angle_keeps_it_there() {
    let (mut ws, ctx) = sketch(&corner());
    ws.session.selection = vec![curve(&ws, 0), curve(&ws, 1)];
    frame(&ctx, &mut ws, Vec::new());
    // Near the corner: 14 mm out the value lies under the constraint column's chips, which take the click.
    let to = DVec2::from_angle(30f64.to_radians()) * 6.0;
    drag_angle(&ctx, &mut ws, to);
    let at = movable(&ws, DimKind::Angle).center;
    pass(&ctx, &mut ws, 1.0);
    tap(&ctx, &mut ws, at);
    assert!(ws.dim_edit.is_some(), "the value opens");
    frame(&ctx, &mut ws, vec![Event::Text("45".into())]);
    let away = screen(&ws, DVec2::new(-18.0, 14.0));
    pass(&ctx, &mut ws, 1.0);
    tap(&ctx, &mut ws, away);
    let spot = kept_angle(&ws).expect("kept with its place");
    assert!((spot.out - 6.0).abs() < 0.5, "{spot:?}");
}

#[test]
fn a_click_on_a_moved_angle_still_opens_it() {
    let (mut ws, ctx) = kept_corner();
    drag_angle(&ctx, &mut ws, DVec2::new(-10.0, -8.0));
    let l = movable(&ws, DimKind::Angle);
    pass(&ctx, &mut ws, 1.0);
    tap(&ctx, &mut ws, l.center);
    assert_eq!(ws.dim_edit, Some(l.opens));
}

#[test]
fn the_lock_follows_a_moved_angle() {
    let (mut ws, ctx) = kept_corner();
    drag_angle(&ctx, &mut ws, DVec2::new(-10.0, -8.0));
    let at = ws.angle_dims()[0].label;
    frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
    pass(&ctx, &mut ws, 0.25);
    let lock = ws.kept_labels(&ctx).into_iter().find_map(|l| matches!(l.dimension, Constraint::Angle { .. }).then_some(l.lock)).flatten();
    let lock = lock.expect("its lock shows");
    assert!(lock.distance(at) < 60.0, "beside the moved value: {lock:?} {at:?}");
}

#[test]
fn a_moved_angle_follows_the_pointer_from_behind_the_sketch() {
    let (mut ws, ctx) = kept_corner();
    look_from(&ctx, &mut ws, StandardView::Bottom);
    let to = DVec2::new(-10.0, -8.0);
    drag_angle(&ctx, &mut ws, to);
    assert!(kept_angle(&ws).unwrap().out < 0.0, "the opposite angle, seen mirrored");
    near(ws.angle_dims()[0].label, screen(&ws, to), "under the pointer");
}

/// The upper half of a circle of radius 10 round the origin, from (10, 0) over (0, 10) to (-10, 0).
fn upper_arc() -> Value {
    json!(["arc", {"a": [10, 0], "mid": [0, 10], "b": [-10, 0]}])
}

fn circle() -> Value {
    json!(["circle", {"center": [0, 0], "radius": 10}])
}

/// An open sketch holding `shape`, picked, with circles shown by their radius.
fn picked(shape: Value) -> (Workspace, Context) {
    let (mut ws, ctx) = sketch(&[shape]);
    ws.settings.circular_annotations = "Always Radius".into();
    ws.session.selection = vec![curve(&ws, 0)];
    frame(&ctx, &mut ws, Vec::new());
    (ws, ctx)
}

/// Drags the radius's value to `to` (a point of the sketch).
fn drag_radius(ctx: &Context, ws: &mut Workspace, to: DVec2) {
    let from = movable(ws, DimKind::Radius).center;
    let to = screen(ws, to);
    drag(ctx, ws, from, to);
}

/// A moved radius on screen: from the center or the value to the arrow on the rim, the thin arc carrying an arc's curve
/// on to the arrow, and its value.
struct Leader {
    line: [Pos2; 2],
    arc: Vec<Pos2>,
    label: Pos2,
}

/// The radius's leader as drawn, once its value was moved.
fn leader(ws: &Workspace) -> Leader {
    let moved = |d: super::dimensions::Dim| match d.line {
        DimLine::Span(s) if d.kind == DimKind::Radius && s.style == SpanStyle::Moved => Some(s),
        _ => None,
    };
    let span = ws.entity_dims().into_iter().find_map(moved).or_else(|| ws.driving_dims().0.into_iter().find_map(moved));
    on_screen(ws, span.expect("a moved radius"))
}

fn on_screen(ws: &Workspace, span: super::dimension_plane::PlaneSpan) -> Leader {
    let projection = PlaneProjection::new(ws, span.plane, span.text.anchor).unwrap();
    let arc = span.arc.map(|a| a.project(&projection, 24).unwrap()).unwrap_or_default();
    Leader { line: span.ends, arc, label: span.label }
}

/// Whether a value is painted where `at` is on screen.
fn painted_at(ctx: &Context, ws: &mut Workspace, at: Pos2) -> bool {
    painted_values(ctx, ws).iter().any(|glyphs| middle(glyphs).distance(at) < 3.0)
}

#[test]
fn a_radius_leader_turns_all_the_way_round() {
    for shape in [upper_arc(), circle()] {
        let (mut ws, ctx) = picked(shape.clone());
        let (was, depth) = (entities(&ws), ws.session.undo_depth());
        for to in [DVec2::new(15.0, 4.0), DVec2::new(-3.0, 14.0), DVec2::new(-14.0, -6.0), DVec2::new(2.0, -15.0)] {
            drag_radius(&ctx, &mut ws, to);
            near(movable(&ws, DimKind::Radius).at, screen(&ws, to), &format!("{shape} to {to}"));
            let l = leader(&ws);
            let u = (l.line[1] - l.line[0]).normalized();
            let toward = (screen(&ws, to) - screen(&ws, DVec2::ZERO)).normalized();
            assert!(u.dot(-toward) > 0.99, "{shape} to {to}: points in at the rim on the value's side");
        }
        assert_eq!((entities(&ws), ws.session.undo_depth()), (was, depth), "{shape}: nothing kept");
    }
}

#[test]
fn a_radius_dragged_past_the_rim_becomes_a_leader_from_outside() {
    let (mut ws, ctx) = picked(circle());
    drag_radius(&ctx, &mut ws, DVec2::new(0.0, 18.0));
    let l = leader(&ws);
    near(l.line[0], screen(&ws, DVec2::new(0.0, 18.0)), "from the value");
    near(l.line[1], screen(&ws, DVec2::new(0.0, 10.0)), "to the rim");
    drag_radius(&ctx, &mut ws, DVec2::new(0.0, -5.0));
    let l = leader(&ws);
    near(l.line[0], screen(&ws, DVec2::ZERO), "inside: from the center");
    near(l.line[1], screen(&ws, DVec2::new(0.0, -10.0)), "to the rim");
}

#[test]
fn an_arcs_radius_outside_its_sweep_draws_the_continuation() {
    let (mut ws, ctx) = picked(upper_arc());
    drag_radius(&ctx, &mut ws, DVec2::new(-12.0, -9.0));
    let l = leader(&ws);
    let rim = DVec2::new(-12.0, -9.0).normalize() * 10.0;
    near(l.line[1], screen(&ws, rim), "the arrow on the curve carried on");
    near(l.arc[0], screen(&ws, rim), "the continuation starts at the arrow");
    near(*l.arc.last().unwrap(), screen(&ws, DVec2::new(-10.0, 0.0)), "and reaches the nearer end");
    drag_radius(&ctx, &mut ws, DVec2::new(5.0, 14.0));
    assert!(leader(&ws).arc.is_empty(), "over the arc nothing carries on");
}

#[test]
fn an_arcs_radius_dragged_past_the_center_runs_through_it() {
    let (mut ws, ctx) = picked(upper_arc());
    drag_radius(&ctx, &mut ws, DVec2::new(0.0, -5.0));
    let l = leader(&ws);
    near(l.line[0], screen(&ws, DVec2::new(0.0, -5.0)), "from the value");
    near(l.line[1], screen(&ws, DVec2::new(0.0, 10.0)), "through the center to the rim");
    assert!(l.arc.is_empty());
}

#[test]
fn a_picked_arcs_radius_is_painted_where_it_takes_clicks() {
    // Picked, and just drawn (nothing picked); moved, and not. From the top round to the right: its value shows above,
    // clear of the chips on either side. Left of the middle: moved, its value would lie under History's label where the
    // shortcut reads Ctrl Alt P.
    let arc = json!(["arc", {"a": [-15, 10], "mid": [-7.928932, 7.071068], "b": [-5, 0]}]);
    for (just_drawn, moved) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut ws, ctx) = picked(arc.clone());
        if just_drawn {
            ws.just_drawn = std::mem::take(&mut ws.session.selection);
        }
        if moved {
            drag_radius(&ctx, &mut ws, DVec2::new(-1.0, 12.0));
        }
        let at = movable(&ws, DimKind::Radius).center;
        assert!(painted_at(&ctx, &mut ws, at), "{just_drawn} {moved}: not painted at {at:?}");
        // The columns slide in unless the system's Reduce Motion is on: let them settle, as they would before a click.
        pass(&ctx, &mut ws, 2.0);
        tap(&ctx, &mut ws, at);
        assert_eq!(ws.dim_edit.map(|e| e.kind), Some(DimKind::Radius), "{just_drawn} {moved}");
    }
}

#[test]
fn the_lock_follows_a_moved_arc_radius() {
    let (mut ws, ctx) = sketch(&[upper_arc(), json!(["constrain", {"kind": "radius", "entities": [0], "value": 10}])]);
    let depth = ws.session.undo_depth();
    drag_radius(&ctx, &mut ws, DVec2::new(-12.0, -9.0));
    assert_eq!(ws.session.undo_depth(), depth + 1, "one undo step");
    let at = leader(&ws).label;
    frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
    pass(&ctx, &mut ws, 0.25);
    let lock = ws.kept_labels(&ctx).into_iter().find_map(|l| matches!(l.dimension, Constraint::Radius { .. }).then_some(l.lock)).flatten();
    let lock = lock.expect("its lock shows");
    assert!(lock.distance(at) < 60.0, "beside the moved value: {lock:?} {at:?}");
}

#[test]
fn a_radius_dropped_on_the_rim_is_still_painted_dragged_and_locked() {
    // A kept arc's radius.
    let (mut ws, ctx) = sketch(&[upper_arc(), json!(["constrain", {"kind": "radius", "entities": [0], "value": 10}])]);
    // Just outside the rim: a line from the value to the rim would be 2 px long.
    let rim = DVec2::new(0.0, 10.0 + 2.0 / f64::from(screen(&ws, DVec2::X).x - screen(&ws, DVec2::ZERO).x));
    drag_radius(&ctx, &mut ws, rim);
    near(movable(&ws, DimKind::Radius).at, screen(&ws, rim), "kept: still grabbable where it was let go");
    let at = movable(&ws, DimKind::Radius).center;
    assert!(painted_at(&ctx, &mut ws, at), "kept: its value is painted");
    let at = leader(&ws).label;
    frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
    pass(&ctx, &mut ws, 0.25);
    let lock = ws.kept_labels(&ctx).into_iter().find_map(|l| matches!(l.dimension, Constraint::Radius { .. }).then_some(l.lock)).flatten();
    assert!(lock.is_some(), "kept: its lock shows");
    drag_radius(&ctx, &mut ws, DVec2::new(-12.0, 9.0));
    near(movable(&ws, DimKind::Radius).at, screen(&ws, DVec2::new(-12.0, 9.0)), "kept: dragged again");
    // A picked circle's radius.
    let (mut ws, ctx) = picked(json!(["circle", {"center": [0, 0], "radius": 10}]));
    drag_radius(&ctx, &mut ws, rim);
    let at = movable(&ws, DimKind::Radius).center;
    assert!(painted_at(&ctx, &mut ws, at), "circle: its value is painted");
    drag_radius(&ctx, &mut ws, DVec2::new(-12.0, 9.0));
    near(movable(&ws, DimKind::Radius).at, screen(&ws, DVec2::new(-12.0, 9.0)), "circle: dragged again");
}

#[test]
fn an_unmoved_kept_arc_radius_takes_a_press_on_its_painted_text() {
    let (mut ws, ctx) = sketch(&[upper_arc(), json!(["constrain", {"kind": "radius", "entities": [0], "value": 10}])]);
    let l = movable(&ws, DimKind::Radius);
    let all = painted_values(&ctx, &mut ws);
    let nearest = all.iter().min_by(|a, b| middle(a).distance(l.center).total_cmp(&middle(b).distance(l.center))).unwrap();
    let text = egui::Rect::from_points(nearest);
    let (middle, half) = (text.center(), text.size() / 2.0);
    for end in [-1.0, 0.0, 1.0] {
        let at = middle + egui::vec2((half.x - 1.0) * end, 0.0);
        assert!(l.holds(at), "the painted text at {middle:?} (half {half:?}) is held at {at:?}, grabbed at {:?}", l.center);
    }
}

#[test]
fn a_circles_radius_spot_goes_once_it_is_kept_and_shows_a_diameter() {
    let (mut ws, ctx) = picked(json!(["circle", {"center": [0, 0], "radius": 10}]));
    drag_radius(&ctx, &mut ws, DVec2::new(-12.0, 9.0));
    assert_eq!(ws.shape_spots.len(), 1);
    let id = ws.session.active_sketch.unwrap();
    ws.settings.circular_annotations = "Always Diameter".into();
    ws.session.doc.sketch_mut(id).unwrap().constraints.push(Constraint::Radius {
        a: shapecraft_doc::Element::Curve { entity: 0 },
        value: 10.0,
        spot: None,
    });
    frame(&ctx, &mut ws, Vec::new());
    assert!(ws.shape_spots.is_empty(), "{:?}", ws.shape_spots);
}

#[test]
fn a_stale_arc_radius_spot_from_a_trim_draws_sanely() {
    let view = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 900.0));
    for along in [-1.0, f64::NAN, 1e300] {
        let (mut ws, ctx) = sketch(&[upper_arc(), json!(["constrain", {"kind": "radius", "entities": [0], "value": 10}])]);
        let unmoved = movable(&ws, DimKind::Radius).at;
        let id = ws.session.active_sketch.unwrap();
        for c in &mut ws.session.doc.sketch_mut(id).unwrap().constraints {
            if let Constraint::Radius { spot, .. } = c {
                *spot = Some(shapecraft_doc::RoundSpot { angle: 0.3, along });
            }
        }
        frame(&ctx, &mut ws, Vec::new());
        let at = movable(&ws, DimKind::Radius).at;
        assert!(view.contains(at) || at.distance(unmoved) < 1.0, "{along}: {at:?}");
        assert_eq!(entities(&ws).len(), 1);
    }
}

#[test]
fn unmoved_radius_labels_look_as_before() {
    for shape in [circle(), upper_arc()] {
        let (ws, _ctx) = picked(shape.clone());
        let moved = |d: &super::dimensions::Dim| matches!(d.line, DimLine::Span(s) if s.style == SpanStyle::Moved);
        assert!(!ws.entity_dims().iter().any(moved), "{shape}");
    }
}

/// A 20 mm square and its copy 3 mm away, with the offset's dimension.
fn offset_square() -> (Workspace, Context) {
    sketch(&[
        json!(["rectangle", {"corner": [-10, -10], "opposite": [10, 10]}]),
        json!(["offset_edge", {"entities": [0, 1, 2, 3], "distance": 3, "dimension": true}]),
    ])
}

fn offset(ws: &Workspace) -> Option<(u32, shapecraft_doc::OffsetSpot, shapecraft_doc::Element)> {
    ws.session.active_sketch().unwrap().constraints.iter().find_map(|c| match c {
        Constraint::Offset { pairs, at, .. } => Some((at.pair, *at, pairs[at.pair as usize].source)),
        _ => None,
    })
}

/// Drags the offset's value so its place on the dimension line lands on `to` (a screen point).
fn drag_offset(ctx: &Context, ws: &mut Workspace, to: Pos2) {
    let l = movable(ws, DimKind::Offset);
    drag(ctx, ws, l.center, to + (l.center - l.at));
}

#[test]
fn an_offsets_value_slides_along_its_side_and_past_its_end() {
    let (mut ws, ctx) = offset_square();
    let (pair, _, source) = offset(&ws).unwrap();
    let (was, depth) = (entities(&ws), ws.session.undo_depth());
    let Some(shapecraft_doc::SketchEntity::Line { a, b }) = entities(&ws).get(source.entity() as usize).cloned() else { panic!() };
    let past = b + (b - a).normalize() * 6.0;
    let target = screen(&ws, past);
    drag_offset(&ctx, &mut ws, target);
    let (now, at, _) = offset(&ws).unwrap();
    assert_eq!(now, pair, "stays on its pair");
    assert!(at.t.unwrap() > 1.0 && at.out.unwrap().abs() < 0.2, "{at:?}");
    near(movable(&ws, DimKind::Offset).at, screen(&ws, past), "where it was let go");
    let leads = ws.offset_dims()[0].leads;
    let Some(super::dimensions::OffsetLead::Straight([from, _])) = leads[0] else { panic!("an extension line from the source's end") };
    assert!(matches!(leads[1], Some(super::dimensions::OffsetLead::Straight(_))), "and from the copy's");
    assert!(from.distance(b) < 1e-6, "from the source's end: {from}");
    assert_eq!((entities(&ws), ws.session.undo_depth()), (was, depth + 1));
}

#[test]
fn an_offsets_value_moves_between_past_the_copy_and_past_the_source() {
    let (mut ws, ctx) = offset_square();
    let [from, to] = ws.offset_dims()[0].span.ends;
    for (k, want) in [(2.0, 3.0..9.0), (-1.0, -9.0..0.0), (0.3, 0.0..3.0)] {
        let target = from + (to - from) * k;
        drag_offset(&ctx, &mut ws, target);
        let out = offset(&ws).unwrap().1.out.unwrap();
        assert!(want.contains(&out), "{k}: {out}");
        near(movable(&ws, DimKind::Offset).at, target, &format!("{k}"));
    }
}

#[test]
fn a_circles_offset_turns_with_the_pointer() {
    let (mut ws, ctx) = sketch(&[
        json!(["circle", {"center": [0, 0], "radius": 10}]),
        json!(["offset_edge", {"entities": [0], "distance": 3, "dimension": true}]),
    ]);
    let to = DVec2::from_angle(120f64.to_radians()) * 11.5;
    let target = screen(&ws, to);
    drag_offset(&ctx, &mut ws, target);
    let at = offset(&ws).unwrap().1;
    assert!((at.t.unwrap() - 120f64.to_radians()).rem_euclid(std::f64::consts::TAU) < 0.02, "{at:?}");
    near(movable(&ws, DimKind::Offset).at, screen(&ws, to), "under the pointer");
}

/// Shows the offset's lock and returns where it is.
fn offset_lock(ctx: &Context, ws: &mut Workspace) -> Pos2 {
    let at = movable(ws, DimKind::Offset).center;
    frame(ctx, ws, vec![Event::PointerMoved(at)]);
    pass(ctx, ws, 0.25);
    let lock = ws.kept_labels(ctx).into_iter().find_map(|l| matches!(l.dimension, Constraint::Offset { .. }).then_some(l.lock)).flatten();
    lock.expect("its lock shows")
}

#[test]
fn the_offsets_lock_deletes_it_and_the_copy_stays() {
    let (mut ws, ctx) = offset_square();
    let (was, others) = (entities(&ws), values(&ws).into_iter().filter(|c| !matches!(c, Constraint::Offset { .. })).collect::<Vec<_>>());
    let lock = offset_lock(&ctx, &mut ws);
    tap(&ctx, &mut ws, lock);
    assert!(offset(&ws).is_none(), "the offset is gone");
    assert_eq!(entities(&ws), was, "the copy stays where it is");
    let now = values(&ws);
    assert!(others.iter().all(|c| now.contains(c)), "nothing else goes");
}

#[test]
fn one_undo_brings_an_unlocked_offset_back_with_its_place() {
    let (mut ws, ctx) = offset_square();
    let [from, to] = ws.offset_dims()[0].span.ends;
    drag_offset(&ctx, &mut ws, from + (to - from) * 2.0);
    let moved = offset(&ws).unwrap().1;
    pass(&ctx, &mut ws, 3.0);
    let lock = offset_lock(&ctx, &mut ws);
    tap(&ctx, &mut ws, lock);
    assert!(offset(&ws).is_none());
    ws.run("undo", json!({})).unwrap();
    assert_eq!(offset(&ws).map(|o| o.1), Some(moved));
}

#[test]
fn a_click_on_a_moved_offset_still_opens_it() {
    let (mut ws, ctx) = offset_square();
    let [from, to] = ws.offset_dims()[0].span.ends;
    drag_offset(&ctx, &mut ws, from + (to - from) * 2.0);
    let l = movable(&ws, DimKind::Offset);
    pass(&ctx, &mut ws, 1.0);
    tap(&ctx, &mut ws, l.center);
    assert_eq!(ws.dim_edit, Some(l.opens));
}

/// An ellipse round the origin, 12 mm along X and 6 mm along Y.
fn ellipse() -> Value {
    json!(["ellipse", {"center": [0, 0], "rx": 12, "ry": 6, "angle": 0}])
}

/// Drags the value `kind` so its place lands on `to` (a point of the sketch).
fn drag_to(ctx: &Context, ws: &mut Workspace, kind: DimKind, to: DVec2) {
    let l = movable(ws, kind);
    let target = screen(ws, to) + (l.center - l.at);
    drag(ctx, ws, l.center, target);
}

/// The leader the value `kind` is drawn on, once moved.
fn leader_of(ws: &Workspace, kind: DimKind) -> Leader {
    let span = ws.entity_dims().into_iter().find_map(|d| match d.line {
        DimLine::Span(s) if d.kind == kind && s.style == SpanStyle::Moved => Some(s),
        _ => None,
    });
    on_screen(ws, span.expect("moved"))
}

#[test]
fn an_ellipse_radius_slides_on_its_axis_and_past_the_rim() {
    let (mut ws, ctx) = picked(ellipse());
    let was = entities(&ws);
    drag_to(&ctx, &mut ws, DimKind::EllipseX, DVec2::new(4.0, 0.0));
    assert!(
        matches!(ws.shape_spots[..], [(_, 0, DimKind::EllipseX, super::label_drag::ShapeSpot::Axis(t))] if (t - 1.0 / 3.0).abs() < 0.02)
    );
    near(movable(&ws, DimKind::EllipseX).at, screen(&ws, DVec2::new(4.0, 0.0)), "between center and rim");
    drag_to(&ctx, &mut ws, DimKind::EllipseX, DVec2::new(18.0, 0.0));
    let l = leader_of(&ws, DimKind::EllipseX);
    near(l.label, screen(&ws, DVec2::new(18.0, 0.0)), "past the rim");
    near(l.line[0], screen(&ws, DVec2::ZERO), "from the center");
    near(l.line[1], screen(&ws, DVec2::new(12.0, 0.0)), "the arrow on the rim");
    assert_eq!(entities(&ws), was);
}

#[test]
fn an_ellipse_radius_dragged_across_the_center_flips_and_never_leaves_its_axis() {
    let (mut ws, ctx) = picked(ellipse());
    drag_to(&ctx, &mut ws, DimKind::EllipseX, DVec2::new(-8.0, 8.0));
    let l = leader_of(&ws, DimKind::EllipseX);
    near(l.label, screen(&ws, DVec2::new(-8.0, 0.0)), "on its axis, the other half");
    near(l.line[1], screen(&ws, DVec2::new(-12.0, 0.0)), "the arrow on that half's rim");
    drag_to(&ctx, &mut ws, DimKind::EllipseY, DVec2::new(5.0, -3.0));
    near(leader_of(&ws, DimKind::EllipseY).label, screen(&ws, DVec2::new(0.0, -3.0)), "the other axis keeps to its own");
}

fn sweep(ws: &Workspace) -> Option<AngleSpot> {
    ws.shape_spots.iter().find_map(|s| match s.3 {
        super::label_drag::ShapeSpot::Angle(a) if s.2 == DimKind::Sweep => Some(a),
        _ => None,
    })
}

#[test]
fn an_arcs_sweep_moves_out_and_past_an_end() {
    let (mut ws, ctx) = picked(upper_arc());
    let (was, depth) = (entities(&ws), ws.session.undo_depth());
    drag_to(&ctx, &mut ws, DimKind::Sweep, DVec2::new(0.0, 18.0));
    let spot = sweep(&ws).unwrap();
    assert!((spot.out - 18.0).abs() < 0.5 && (spot.along - 0.5).abs() < 0.02, "{spot:?}");
    near(movable(&ws, DimKind::Sweep).at, screen(&ws, DVec2::new(0.0, 18.0)), "out");
    drag_to(&ctx, &mut ws, DimKind::Sweep, DVec2::new(11.0, -4.0));
    let spot = sweep(&ws).unwrap();
    assert!(spot.along < 0.0 && spot.out > 0.0, "past the start: {spot:?}");
    near(movable(&ws, DimKind::Sweep).at, screen(&ws, DVec2::new(11.0, -4.0)), "past the start");
    assert_eq!((entities(&ws), ws.session.undo_depth()), (was, depth), "nothing kept");
}

#[test]
fn a_press_on_an_arcs_sweep_opens_nothing() {
    let (mut ws, ctx) = picked(upper_arc());
    let at = movable(&ws, DimKind::Sweep).center;
    pass(&ctx, &mut ws, 1.0);
    tap(&ctx, &mut ws, at);
    assert_eq!(ws.dim_edit, None);
}

#[test]
fn a_just_drawn_ellipses_moved_radius_stays_until_its_sizes_hide() {
    let (mut ws, ctx) = picked(ellipse());
    ws.just_drawn = std::mem::take(&mut ws.session.selection);
    frame(&ctx, &mut ws, Vec::new());
    drag_to(&ctx, &mut ws, DimKind::EllipseY, DVec2::new(0.0, 9.0));
    assert_eq!(ws.shape_spots.len(), 1);
    assert_eq!(ws.just_drawn.len(), 1, "moving it keeps its sizes up");
    pass(&ctx, &mut ws, 1.0);
    let away = screen(&ws, DVec2::new(-20.0, 15.0));
    tap(&ctx, &mut ws, away);
    assert!(ws.just_drawn.is_empty() && ws.shape_spots.is_empty(), "{:?}", ws.shape_spots);
}

#[test]
fn every_new_label_keeps_its_place_however_the_view_turns() {
    type Setup = fn() -> (Workspace, Context);
    let cases: [(&str, Setup, DimKind, DVec2); 5] = [
        ("angle", kept_corner, DimKind::Angle, DVec2::new(-10.0, -8.0)),
        ("arc radius", || picked(upper_arc()), DimKind::Radius, DVec2::new(-12.0, -9.0)),
        ("offset", offset_square, DimKind::Offset, DVec2::new(16.0, -11.5)),
        ("ellipse", || picked(ellipse()), DimKind::EllipseX, DVec2::new(-16.0, 0.0)),
        ("sweep", || picked(upper_arc()), DimKind::Sweep, DVec2::new(-3.0, 16.0)),
    ];
    for (name, setup, kind, to) in cases {
        let (mut ws, ctx) = setup();
        drag_to(&ctx, &mut ws, kind, to);
        let state =
            |ws: &Workspace| (ws.label_spots.clone(), ws.shape_spots.clone(), ws.session.active_sketch().unwrap().constraints.clone());
        let was = state(&ws);
        let at = movable(&ws, kind).at;
        for view in [StandardView::Front, StandardView::Right, StandardView::Bottom, StandardView::Top] {
            look_from(&ctx, &mut ws, view);
            if matches!(view, StandardView::Bottom | StandardView::Top) {
                near(movable(&ws, kind).at, screen(&ws, to), &format!("{name} {view:?}"));
            }
        }
        assert_eq!(state(&ws), was, "{name}");
        near(movable(&ws, kind).at, at, name);
    }
}

/// The drawing tools that wait for the next shape once one is placed, each with the clicks that place one. (A line
/// goes on from its end until Esc, which ends the tool.)
fn drawing_tools() -> Vec<(&'static str, Tool, Vec<Pos2>)> {
    let p = Pos2::new;
    vec![
        ("rectangle", Tool::Rectangle { first: None }, vec![p(600.0, 520.0), p(760.0, 400.0)]),
        ("circle", Tool::Circle { center: None }, vec![p(700.0, 476.0), p(780.0, 476.0)]),
        ("polygon", Tool::Polygon { center: None }, vec![p(700.0, 476.0), p(700.0, 396.0)]),
        ("arc", Tool::Arc { a: None, b: None }, vec![p(620.0, 500.0), p(780.0, 500.0), p(700.0, 420.0)]),
        ("ellipse", Tool::Ellipse { center: None, major: None }, vec![p(700.0, 476.0), p(800.0, 476.0), p(700.0, 430.0)]),
    ]
}

/// An open sketch with one shape just drawn with `tool`, which waits for the next.
fn just_drew(tool: &Tool, clicks: &[Pos2]) -> (Workspace, Context) {
    let (mut ws, ctx) = sketch(&[]);
    ws.tool = tool.clone();
    for &at in clicks {
        tap(&ctx, &mut ws, at);
        pass(&ctx, &mut ws, 1.0);
    }
    (ws, ctx)
}

/// Whether the tool is `tool`'s, waiting with no point down.
fn waits_as(ws: &Workspace, tool: &Tool) -> bool {
    std::mem::discriminant(&ws.tool) == std::mem::discriminant(tool) && format!("{:?}", ws.tool) == format!("{tool:?}")
}

#[test]
fn a_waiting_tools_values_drag_without_drawing() {
    // A polygon's radius, drawn from outside with its "Type", doesn't move.
    for (name, tool, clicks) in drawing_tools().into_iter().filter(|t| t.0 != "polygon") {
        let (mut ws, ctx) = just_drew(&tool, &clicks);
        let (was, drawn, depth) = (entities(&ws), ws.just_drawn.clone(), ws.session.undo_depth());
        assert!(waits_as(&ws, &tool), "{name}: {:?}", ws.tool);
        let l = ws.movable_labels().swap_remove(0);
        drag(&ctx, &mut ws, l.center, l.center + egui::vec2(30.0, -25.0));
        assert_eq!(entities(&ws), was, "{name}: nothing drawn");
        assert!(waits_as(&ws, &tool), "{name}: {:?}", ws.tool);
        assert_eq!(ws.just_drawn, drawn, "{name}: its sizes still show");
        assert_eq!(ws.session.undo_depth(), depth, "{name}");
        let moved = ws.movable_labels().into_iter().find(|m| m.opens == l.opens).unwrap();
        // A diameter keeps off its arrowheads and an ellipse's half-axis to its axis; the others sit under the pointer.
        let off = moved.center.distance(l.center + egui::vec2(30.0, -25.0));
        let held = matches!(name, "circle" | "ellipse") && moved.center.distance(l.center) > 10.0;
        assert!(off < 1.0 || held, "{name}: {:?} from {:?}", moved.center, l.center);
    }
}

#[test]
fn a_drag_beside_the_value_still_draws_the_next_shape() {
    for (name, tool, clicks) in drawing_tools().into_iter().filter(|t| matches!(t.0, "rectangle" | "circle" | "polygon")) {
        let (mut ws, ctx) = just_drew(&tool, &clicks);
        let count = entities(&ws).len();
        drag(&ctx, &mut ws, Pos2::new(560.0, 680.0), Pos2::new(640.0, 760.0));
        assert!(entities(&ws).len() > count, "{name}: the next one is drawn");
        assert!(ws.label_spots.is_empty() && ws.shape_spots.is_empty(), "{name}");
    }
}

#[test]
fn a_click_on_a_waiting_tools_value_opens_it() {
    // A polygon's radius, drawn from outside with its "Type", doesn't move.
    for (name, tool, clicks) in drawing_tools().into_iter().filter(|t| t.0 != "polygon") {
        let (mut ws, ctx) = just_drew(&tool, &clicks);
        let l = ws.movable_labels().swap_remove(0);
        tap(&ctx, &mut ws, l.center);
        assert_eq!(ws.dim_edit, Some(l.opens), "{name}");
        assert_eq!(entities(&ws).len(), entities(&just_drew(&tool, &clicks).0).len(), "{name}: nothing started");
    }
}

#[test]
fn with_a_first_point_down_values_stay_put() {
    let (mut ws, ctx) = sketch(&[
        json!(["line", {"a": [-10, -12], "b": [10, -12]}]),
        json!(["constrain", {"kind": "distance", "entities": [0], "value": 20}]),
    ]);
    ws.tool = Tool::Rectangle { first: Some(DVec2::new(-15.0, 8.0)) };
    frame(&ctx, &mut ws, Vec::new());
    let l = ws.movable_labels().swap_remove(0);
    drag(&ctx, &mut ws, l.center, l.center + egui::vec2(30.0, -25.0));
    let spot = ws.session.active_sketch().unwrap().constraints.iter().find_map(|c| match c {
        Constraint::Distance { spot, .. } => Some(*spot),
        _ => None,
    });
    assert_eq!(spot, Some(None), "the kept length stays where it was");
}

#[test]
fn undo_after_dragging_a_waiting_tools_value_undoes_only_the_move() {
    let (_, tool, clicks) = &drawing_tools().into_iter().find(|t| t.0 == "rectangle").unwrap();
    // Unkept: the undo takes back the rectangle, and the tool still waits with no point down.
    let (mut ws, ctx) = just_drew(tool, clicks);
    let l = ws.movable_labels().swap_remove(0);
    drag(&ctx, &mut ws, l.center, l.center + egui::vec2(30.0, -25.0));
    ws.run("undo", json!({})).unwrap();
    frame(&ctx, &mut ws, Vec::new());
    assert!(entities(&ws).is_empty(), "the rectangle was the last step");
    assert!(waits_as(&ws, tool), "{:?}", ws.tool);
    // Kept: a typed width moved, then undone, goes back to its own place and the rectangle stays.
    let (mut ws, ctx) = just_drew(tool, clicks);
    let l = ws.movable_labels().into_iter().find(|l| l.opens.kind == DimKind::Width).unwrap();
    tap(&ctx, &mut ws, l.center);
    frame(&ctx, &mut ws, vec![Event::Text("20".into())]);
    frame(
        &ctx,
        &mut ws,
        vec![Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }],
    );
    pass(&ctx, &mut ws, 1.0);
    let kept = |ws: &Workspace| {
        ws.session.active_sketch().unwrap().constraints.iter().find_map(|c| match c {
            Constraint::Distance { spot, .. } => Some(*spot),
            _ => None,
        })
    };
    assert_eq!(kept(&ws), Some(None), "the width is kept: {:?}", ws.session.active_sketch().unwrap().constraints);
    let l = ws.movable_labels().into_iter().find(|l| l.kept).unwrap();
    drag(&ctx, &mut ws, l.center, l.center + egui::vec2(30.0, -25.0));
    assert!(matches!(kept(&ws), Some(Some(_))), "moved");
    ws.run("undo", json!({})).unwrap();
    assert_eq!(kept(&ws), Some(None), "back in its own place");
    assert_eq!(entities(&ws).len(), 4, "the rectangle stays");
}
