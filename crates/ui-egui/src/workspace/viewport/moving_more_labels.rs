//! Dragging angles, radius leaders, offsets, ellipse radii and arc sweeps, with real presses and drags.

#![allow(clippy::unwrap_used, clippy::panic)]

use egui::{Context, Event, Pos2};
use glam::DVec2;
use serde_json::{Value, json};
use shapecraft_doc::{AngleSpot, Constraint, Pick};
use shapecraft_render::StandardView;

use super::in_app::{drag, frame, look_from, pass, screen, sketch_with, tap};
use super::label_drag::MovableLabel;
use crate::workspace::Workspace;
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
    // Near the corner: 14 mm out the value lies under controls drawn over the view, which take the click.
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
