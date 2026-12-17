//! Driving a workspace in tests the way a person does: frames with real pointer events.

use std::sync::Arc;

use egui::{Event, Pos2, Rect, pos2, vec2};
use glam::DVec2;
use serde_json::json;

use crate::workspace::Workspace;

/// Runs one frame with these events.
pub(super) fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>) {
    frame_after(ctx, ws, events, 0.0);
}

/// Runs one frame with these events, `wait` seconds after the last one (or a 60th, for none).
pub(super) fn frame_after(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>, wait: f64) {
    let time = (wait > 0.0).then(|| ctx.input(|i| i.time) + wait);
    let screen_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0)));
    let input = egui::RawInput { screen_rect, time, events, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
    out.textures_delta.clear();
}

/// One frame after `seconds`, with the pointer where it was.
pub(super) fn pass(ctx: &egui::Context, ws: &mut Workspace, seconds: f64) {
    frame_after(ctx, ws, Vec::new(), seconds);
}

/// The texts one frame paints: each with its middle and half its size, unturned.
pub(super) fn painted(ctx: &egui::Context, ws: &mut Workspace) -> Vec<(String, Pos2, egui::Vec2)> {
    fn texts(shape: &egui::Shape, out: &mut Vec<(String, Pos2, egui::Vec2)>) {
        match shape {
            egui::Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) => {
                let half = t.galley.size() / 2.0;
                let middle = t.pos + egui::emath::Rot2::from_angle(t.angle) * half;
                out.push((t.galley.text().replace(' ', ""), middle, half));
            }
            _ => {}
        }
    }
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), ..Default::default() };
    let mut shown = ctx.run_ui(input, |ui| ws.ui(ui, None));
    shown.textures_delta.clear();
    let mut out = Vec::new();
    shown.shapes.iter().for_each(|s| texts(&s.shape, &mut out));
    out
}

/// The dimension values one frame draws in their sketch's plane: each one's glyph corners on screen.
pub(super) fn painted_values(ctx: &egui::Context, ws: &mut Workspace) -> Vec<Vec<Pos2>> {
    fn meshes(shape: &egui::Shape, out: &mut Vec<Vec<Pos2>>) {
        match shape {
            egui::Shape::Vec(all) => all.iter().for_each(|s| meshes(s, out)),
            egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::default() && !m.vertices.is_empty() => {
                out.push(m.vertices.iter().map(|v| v.pos).collect());
            }
            _ => {}
        }
    }
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), ..Default::default() };
    let mut shown = ctx.run_ui(input, |ui| ws.ui(ui, None));
    shown.textures_delta.clear();
    let mut out = Vec::new();
    shown.shapes.iter().for_each(|s| meshes(&s.shape, &mut out));
    out
}

/// The middle of glyph corners on screen.
pub(super) fn middle(glyphs: &[Pos2]) -> Pos2 {
    Rect::from_points(glyphs).center()
}

/// Puts the open sketch on a plane turned away from every axis, seen at a slant around `middle` (in the sketch).
pub(super) fn tilt(ctx: &egui::Context, ws: &mut Workspace, middle: DVec2) {
    let Some(plane) = shapecraft_doc::SketchPlane::from_normal(glam::DVec3::ZERO, glam::DVec3::new(1.0, -2.0, 3.0)) else { return };
    let Some(sketch) = ws.session.active_sketch else { return };
    if let Some(sk) = ws.session.doc.sketch_mut(sketch) {
        sk.plane = plane;
    }
    ws.camera.target = plane.to_world(middle);
    (ws.camera.pitch, ws.camera.yaw, ws.camera.distance, ws.camera.ortho) = (0.45, 0.8, 140.0, 0.0);
    frame(ctx, ws, Vec::new());
}

/// The primary button going down or up.
pub(super) fn button(at: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
}

/// A press at `from`, dragged to `to` in eight moves and let go.
pub(super) fn drag(ctx: &egui::Context, ws: &mut Workspace, from: Pos2, to: Pos2) {
    frame(ctx, ws, vec![Event::PointerMoved(from)]);
    frame(ctx, ws, vec![button(from, true)]);
    for k in 1..=8 {
        frame(ctx, ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
    }
    frame(ctx, ws, vec![button(to, false)]);
    frame(ctx, ws, Vec::new());
}

/// A click.
pub(super) fn tap(ctx: &egui::Context, ws: &mut Workspace, at: Pos2) {
    frame(ctx, ws, vec![Event::PointerMoved(at)]);
    frame(ctx, ws, vec![button(at, true)]);
    frame(ctx, ws, vec![button(at, false)]);
    frame(ctx, ws, Vec::new());
}

/// Press at `from` and drag to `to` in eight moves; `see` looks at every frame from the first move to the release.
pub(super) fn watch(ctx: &egui::Context, ws: &mut Workspace, from: Pos2, to: Pos2, mut see: impl FnMut(&Workspace, &str)) {
    frame(ctx, ws, vec![Event::PointerMoved(from)]);
    frame(ctx, ws, vec![button(from, true)]);
    for k in 1..=8 {
        frame(ctx, ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
        see(ws, &format!("move {k}"));
    }
    frame(ctx, ws, vec![button(to, false)]);
    see(ws, "release");
}

/// An open sketch on the XY plane with these shapes ([command, parameters]), nothing picked.
pub(super) fn sketch_with(shapes: &[serde_json::Value]) -> (Workspace, egui::Context) {
    let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Drag");
    let mut ws = Workspace::new(session, crate::settings::Settings::default());
    ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
    for s in shapes {
        let (id, p) = (s[0].as_str().unwrap(), &s[1]);
        ws.session.execute(id, p).unwrap();
    }
    ws.session.selection.clear();
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut ws, Vec::new());
    }
    (ws, ctx)
}

/// Where a point of the open sketch is on screen.
pub(super) fn screen(ws: &Workspace, p: DVec2) -> Pos2 {
    let plane = ws.sketch_plane().unwrap();
    ws.to_screen(plane.to_world(p)).unwrap()
}

/// Turns the view straight onto `view`.
pub(super) fn look_from(ctx: &egui::Context, ws: &mut Workspace, view: shapecraft_render::StandardView) {
    ws.settings.animate_camera = false;
    ws.standard_view(view);
    frame(ctx, ws, Vec::new());
}
