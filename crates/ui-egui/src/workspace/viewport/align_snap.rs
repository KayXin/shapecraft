//! Sliding an aligned piece by its handles: its face's sides snap onto the target's sides and its center onto the
//! target's center, with a purple line where they meet.

use egui::{Color32, Stroke};
use glam::DVec3;
use shapecraft_doc::{Document, ItemId};
use shapecraft_kernel::{EdgeCurve, Kernel, KernelError};

use super::align_drag::align_to;
use super::snap::SNAP_PX;
use crate::theme;
use crate::workspace::Workspace;
use crate::workspace::tools::{AlignLive, Handle, Tool};

/// Sides and centers taken from one face at most, so a face with thousands of edges stays quick.
const MOST: usize = 64;
/// A side snaps along a direction only when it lies well across it (|cos|).
const ACROSS: f64 = 0.3;
const SAME: f64 = 1e-6;

/// What of a face or edge lines up: its straight sides, its center and the centers of its round edges, and for a
/// straight edge its two ends.
#[derive(Default)]
struct Marks {
    sides: Vec<[DVec3; 2]>,
    centers: Vec<DVec3>,
    ends: Vec<DVec3>,
}

/// A slide `d` lines something up when `n · d = c`: `moved` (a side, or a point twice) then meets `target`.
struct Rule {
    n: DVec3,
    c: f64,
    center: bool,
    moved: [DVec3; 2],
    target: [DVec3; 2],
}

/// What can line up while a handle of Align's gizmo is dragged, and what does now (world lines; a point is a line
/// with equal ends).
pub(in crate::workspace) struct AlignSnaps {
    rules: Vec<Rule>,
    met: Vec<[DVec3; 2]>,
}

fn face_marks(k: &dyn Kernel, doc: &Document, (body, face): (ItemId, u32)) -> Result<Marks, KernelError> {
    let mut m = Marks::default();
    let Some(b) = doc.body(body) else { return Ok(m) };
    m.centers.extend(k.face_plane(&b.shape, face)?.map(|p| p.origin));
    for edge in k.face_edges(&b.shape, face)? {
        match k.edge_curve(&b.shape, edge)?.recognized() {
            EdgeCurve::Line { a, b } if m.sides.len() < MOST => m.sides.push([a, b]),
            EdgeCurve::Circle { center, .. } if m.centers.len() < MOST && m.centers.iter().all(|c| c.distance(center) > SAME) => {
                m.centers.push(center);
            }
            _ => {}
        }
    }
    Ok(m)
}

fn edge_marks(k: &dyn Kernel, doc: &Document, (body, edge): (ItemId, u32)) -> Result<Marks, KernelError> {
    let mut m = Marks::default();
    let Some(b) = doc.body(body) else { return Ok(m) };
    match k.edge_curve(&b.shape, edge)?.recognized() {
        EdgeCurve::Line { a, b } => {
            m.ends.extend([a, b]);
            m.centers.push((a + b) / 2.0);
        }
        EdgeCurve::Circle { center, .. } => m.centers.push(center),
        _ => {}
    }
    Ok(m)
}

/// The rules for a slide within the target (`axes`: the gizmo's arrows on a face, the edge's direction on an edge).
fn rules(moved: &Marks, target: &Marks, axes: &[DVec3]) -> Vec<Rule> {
    let mut out = Vec::new();
    for t in &target.sides {
        let Some(along) = (t[1] - t[0]).try_normalize() else { continue };
        for m in &moved.sides {
            let Some(dir) = (m[1] - m[0]).try_normalize().filter(|d| d.cross(along).length() < 1e-5) else { continue };
            // Across both, in the plane they lie in.
            let plane = axes.iter().copied().reduce(|a, b| a.cross(b)).unwrap_or(DVec3::ZERO);
            let Some(n) = plane.cross(dir).try_normalize() else { continue };
            out.push(Rule { n, c: (t[0] - m[0]).dot(n), center: false, moved: *m, target: *t });
        }
    }
    let points = |ms: &[DVec3], ts: &[DVec3], center: bool, out: &mut Vec<Rule>| {
        for (m, t) in ms.iter().flat_map(|m| ts.iter().map(move |t| (*m, *t))) {
            out.extend(axes.iter().map(|&n| Rule { n, c: (t - m).dot(n), center, moved: [m, m], target: [t, t] }));
        }
    };
    points(&moved.centers, &target.centers, true, &mut out);
    points(&moved.ends, &target.ends, false, &mut out);
    out.retain(|r| r.c.is_finite() && r.n.is_finite());
    out
}

/// The nearest rule by `off` (mm it's away) within `reach`; of equals, a center.
fn nearest<'a>(rules: impl Iterator<Item = (f64, &'a Rule)>, reach: f64) -> Option<&'a Rule> {
    let near = rules.filter(|(off, _)| *off <= reach);
    near.min_by(|(a, r), (b, s)| if (a - b).abs() < SAME { s.center.cmp(&r.center) } else { a.total_cmp(b) }).map(|(_, r)| r)
}

/// How far along `dir` to slide from `raw`: onto the nearest rule within `reach` mm, if one is.
fn along(rules: &[Rule], dir: DVec3, raw: f64, reach: f64) -> Option<f64> {
    let across = rules.iter().filter(|r| r.n.dot(dir).abs() > ACROSS);
    let at = |r: &Rule| r.c / r.n.dot(dir);
    nearest(across.map(|r| ((at(r) - raw).abs(), r)), reach).map(at)
}

/// A slide in the target's plane: onto the nearest rule within `reach` mm, and onto one more across it.
fn in_plane(rules: &[Rule], raw: DVec3, reach: impl Fn(DVec3) -> f64) -> Option<DVec3> {
    let off = |r: &Rule| (r.c - r.n.dot(raw)).abs();
    let within = |r: &&Rule| off(r) <= reach(r.n);
    let first = nearest(rules.iter().filter(within).map(|r| (off(r), r)), f64::INFINITY)?;
    let one = raw + first.n * (first.c - first.n.dot(raw));
    let side = |r: &Rule| r.n - first.n * r.n.dot(first.n);
    let other = nearest(rules.iter().filter(within).filter(|r| side(r).length() > 0.7).map(|r| (off(r), r)), f64::INFINITY);
    Some(other.map_or(one, |r| {
        let s = side(r);
        one + s * ((r.c - r.n.dot(one)) / s.length_squared())
    }))
}

impl AlignSnaps {
    /// What lines up at the slide `by`, over the directions the drag can go.
    fn meet(&mut self, by: DVec3, dir: Option<DVec3>) {
        self.met.clear();
        for r in &self.rules {
            if (r.n.dot(by) - r.c).abs() > SAME * (1.0 + r.c.abs()) || dir.is_some_and(|d| r.n.dot(d).abs() <= ACROSS) {
                continue;
            }
            // From end to end of both.
            let points = [r.target[0], r.target[1], r.moved[0] + by, r.moved[1] + by];
            let far = |from: DVec3| points.into_iter().fold(from, |a, b| if from.distance(b) > from.distance(a) { b } else { a });
            let a = far(points[0]);
            let line = [a, far(a)];
            if !self.met.iter().any(|l| (0..2).all(|i| l[i].distance(line[i]) < SAME) || (0..2).all(|i| l[i].distance(line[1 - i]) < SAME))
            {
                self.met.push(line);
            }
        }
    }
}

impl Workspace {
    /// What the piece on Align's gizmo can line up with, as a handle is grabbed. The bodies stand where the live step
    /// left them, so what the handle already added is taken off.
    pub(super) fn align_snaps_now(&self) -> Option<AlignSnaps> {
        let Tool::Move(t) = &self.tool else { return None };
        let al = t.align.as_deref()?;
        if !self.snap_opts.points_3d || matches!(t.handle, Handle::Ring(_)) {
            return None;
        }
        let (added, _) = t.align_extra();
        let (mut moved, target) = self.align_marks(al)?;
        for p in moved.sides.iter_mut().flatten().chain(&mut moved.centers).chain(&mut moved.ends) {
            *p -= added;
        }
        let axes = if al.edge { &t.frame.axes[..1] } else { &t.frame.axes[..2] };
        Some(AlignSnaps { rules: rules(&moved, &target, axes), met: Vec::new() })
    }

    /// The marks of what is aligned and of its target; a plane or an axis has only its middle.
    fn align_marks(&self, al: &AlignLive) -> Option<(Marks, Marks)> {
        let (k, doc) = (self.session.kernel.as_ref(), &self.session.doc);
        let marks = |on, edge: bool| if edge { edge_marks(k, doc, on) } else { face_marks(k, doc, on) };
        let target = match align_to(&al.to, if al.edge { "edge" } else { "face" }) {
            Some(on) => marks(on, al.edge).ok()?,
            None => Marks { centers: vec![shapecraft_engine::cmd::align_target(&self.session, &al.to).ok()?.0], ..Marks::default() },
        };
        Some((marks(al.from, al.edge).ok()?, target))
    }

    /// How many mm along `dir` at `at` a snap reaches.
    fn snap_reach(&self, at: DVec3, dir: DVec3) -> f64 {
        // Seen nearly end on, a direction has few pixels: no more than a few times the reach across the view.
        let flat = SNAP_PX * self.world_per_pixel_at(at);
        self.handle_frame(at, dir).map_or(flat, |(.., px)| (SNAP_PX / px.max(1e-9)).min(flat * 3.0))
    }

    /// Where an arrow of Align's gizmo pulled to `raw` mm snaps to.
    pub(super) fn align_snap_arrow(&mut self, pivot: DVec3, dir: DVec3, raw: f64) -> Option<f64> {
        let reach = self.snap_reach(pivot, dir);
        let snaps = self.align_snaps.as_mut()?;
        let at = along(&snaps.rules, dir, raw, reach);
        match at {
            Some(v) => snaps.meet(dir * v, Some(dir)),
            None => snaps.met.clear(),
        }
        // (Adding 0 turns a -0 into 0.)
        at.map(|v| v + 0.0)
    }

    /// Where the tab of Align's gizmo dragged by `raw` goes: in the target's plane, to a tenth, each direction
    /// snapped on its own.
    pub(super) fn align_snap_plane(&mut self, pivot: DVec3, axes: [DVec3; 2], raw: DVec3) -> DVec3 {
        let tenth = |v: f64| (v * 10.0).round() / 10.0;
        let free = |d: DVec3| axes.iter().map(|a| *a * tenth(d.dot(*a))).sum::<DVec3>();
        let raw = axes.iter().map(|a| *a * raw.dot(*a)).sum::<DVec3>();
        let Some(snaps) = &self.align_snaps else { return free(raw) };
        let Some(at) = in_plane(&snaps.rules, raw, |n| self.snap_reach(pivot, n)) else {
            if let Some(s) = &mut self.align_snaps {
                s.met.clear();
            }
            return free(raw);
        };
        if let Some(s) = &mut self.align_snaps {
            s.meet(at, None);
        }
        at
    }

    /// The lines where the dragged piece has snapped, and a dot where two points meet.
    pub(super) fn paint_align_snaps(&self, painter: &egui::Painter) {
        let Tool::Move(t) = &self.tool else { return };
        let Some(snaps) = self.align_snaps.as_ref().filter(|_| t.dragging.is_some()) else { return };
        let purple = theme::c(0x8b5cf6);
        for [a, b] in &snaps.met {
            let (Some(p), Some(q)) = (self.to_screen(*a), self.to_screen(*b)) else { continue };
            if p.distance(q) > 1.0 {
                let past = (q - p).normalized() * 24.0;
                painter.line_segment([p - past, q + past], Stroke::new(4.0, Color32::from_white_alpha(200)));
                painter.line_segment([p - past, q + past], Stroke::new(2.0, purple));
            } else {
                painter.circle_filled(p, 5.0, Color32::WHITE);
                painter.circle_filled(p, 3.5, purple);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn align_met(&self) -> usize {
        self.align_snaps.as_ref().map_or(0, |s| s.met.len())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use egui::{Event, Modifiers, PointerButton, Pos2, Vec2};
    use serde_json::{Value, json};
    use shapecraft_doc::Pick;
    use shapecraft_render::Overlay;

    use super::*;
    use crate::workspace::toolbar::ToolKind;

    /// Where the parts stand, clear of the world planes' squares; the points below are from here.
    const AT: DVec3 = DVec3::new(0.0, 60.0, 0.0);

    /// These primitives, the first one chosen in Align.
    fn aligning(parts: &[Value]) -> (egui::Context, Workspace, Vec<ItemId>) {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Align");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for p in parts {
            ws.session.execute("primitive", p).unwrap();
        }
        let ids: Vec<ItemId> = ws.session.doc.bodies.iter().map(|b| b.id).collect();
        ws.session.selection = vec![Pick::Body { body: ids[0] }];
        ws.start_tool(ToolKind::Align);
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        // Both parts between the side columns.
        ws.anim = None;
        (ws.camera.target, ws.camera.distance) = (AT + DVec3::new(25.0, 0.0, 5.0), 170.0);
        frame(&ctx, &mut ws, Vec::new());
        (ctx, ws, ids)
    }

    /// A 10 mm cube beside a 30 × 24 plate.
    fn cube_and_plate() -> (egui::Context, Workspace, Vec<ItemId>) {
        aligning(&[
            json!({"kind": "box", "at": [0, 60, 0], "length": 10, "width": 10, "height": 10}),
            json!({"kind": "box", "at": [40, 60, 0], "length": 30, "width": 24, "height": 10}),
        ])
    }

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>) {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn hover(ctx: &egui::Context, ws: &mut Workspace, p: DVec3) {
        let at = ws.to_screen(AT + p).unwrap();
        for off in [4.0f32, 0.0] {
            frame(ctx, ws, vec![Event::PointerMoved(at + egui::vec2(off, 0.0))]);
        }
    }

    fn click(ctx: &egui::Context, ws: &mut Workspace, p: DVec3) {
        let at = ws.to_screen(AT + p).unwrap();
        hover(ctx, ws, p);
        frame(ctx, ws, vec![button(at, true)]);
        frame(ctx, ws, vec![button(at, false)]);
        frame(ctx, ws, Vec::new());
    }

    /// The piece's box.
    fn bounds(ws: &Workspace, body: ItemId) -> shapecraft_kernel::Aabb {
        let b = shapecraft_engine::cmd::body_box(&ws.session, ws.session.doc.body(body).unwrap()).unwrap();
        shapecraft_kernel::Aabb { min: b.min - AT, max: b.max - AT }
    }

    /// The middle of a gizmo handle on screen.
    fn grip(ws: &Workspace, h: Handle) -> Pos2 {
        let Tool::Move(t) = &ws.tool else { panic!("the gizmo, not {:?}", ws.tool.hint()) };
        let pts = ws.gizmo_shapes(t.shown_pivot(), ws.move_frame(t)).into_iter().find(|(k, _)| *k == h).unwrap().1;
        // (A tab is picked by its outline.)
        pts[0] + (pts[1] - pts[0]) / 2.0
    }

    /// The way on screen of `mm` along the gizmo's axis `a`.
    fn pull(ws: &Workspace, a: usize, mm: f64) -> Vec2 {
        let Tool::Move(t) = &ws.tool else { panic!() };
        let (_, dir, px) = ws.handle_frame(t.pivot, t.frame.axes[a]).unwrap();
        dir * (mm * px) as f32
    }

    /// `px` pixels along the gizmo's axis `a`, in mm.
    fn mm(ws: &Workspace, a: usize, px: f64) -> f64 {
        let Tool::Move(t) = &ws.tool else { panic!() };
        px / ws.handle_frame(t.pivot, t.frame.axes[a]).unwrap().2
    }

    /// Drags a handle by this much on screen, still held.
    fn hold(ctx: &egui::Context, ws: &mut Workspace, h: Handle, by: Vec2) -> Pos2 {
        let from = grip(ws, h);
        frame(ctx, ws, vec![Event::PointerMoved(from)]);
        frame(ctx, ws, vec![button(from, true)]);
        for i in 1..=10 {
            frame(ctx, ws, vec![Event::PointerMoved(from + by * (i as f32 / 10.0))]);
        }
        from + by
    }

    fn value(ws: &Workspace) -> f64 {
        let Tool::Move(t) = &ws.tool else { panic!() };
        t.value
    }

    const PURPLE: (u8, u8, u8) = (0x8a, 0x7c, 0xf0);

    /// The widest purple line drawn, and the strongest purple fill's alpha.
    fn purple(ws: &Workspace) -> (f32, u8) {
        ws.overlays().iter().fold((0.0, 0), |(wide, strong), o| match o {
            Overlay::Line { color, width, .. } if (color.0, color.1, color.2) == PURPLE => (wide.max(*width), strong),
            Overlay::Fill { tris, color } if !tris.is_empty() && (color.0, color.1, color.2) == PURPLE => (wide, strong.max(color.3)),
            _ => (wide, strong),
        })
    }

    /// Off the model.
    const AWAY: DVec3 = DVec3::new(10.0, -30.0, 0.0);

    fn from_of(ws: &Workspace) -> Option<((ItemId, u32), bool)> {
        let Tool::Align { from, edge, .. } = &ws.tool else { panic!("Align, not {:?}", ws.tool.hint()) };
        from.map(|f| (f, *edge))
    }

    /// #207: a face or edge clicked again is let go, and picked once more it lights up again; another one takes over.
    #[test]
    fn a_pick_let_go_and_picked_again_lights_up_every_time() {
        let (ctx, mut ws, ids) = cube_and_plate();
        // The cube's top off its snap points, and the middle of one of its edges in view.
        let (top, side) = (DVec3::new(2.0, 2.5, 10.0), DVec3::new(-2.0, -5.0, 10.0));
        for _ in 0..3 {
            click(&ctx, &mut ws, top);
            assert!(matches!(from_of(&ws), Some(((b, _), false)) if b == ids[0]));
            hover(&ctx, &mut ws, AWAY);
            assert_eq!(purple(&ws), (0.0, 235), "the picked face, wherever the pointer is");
            click(&ctx, &mut ws, top);
            assert_eq!(from_of(&ws), None, "let go");
            assert_eq!(purple(&ws), (0.0, 150), "only under the pointer");
            hover(&ctx, &mut ws, AWAY);
            assert_eq!(purple(&ws), (0.0, 0));
        }
        for _ in 0..3 {
            hover(&ctx, &mut ws, side);
            assert_eq!(purple(&ws), (4.0, 0), "the edge a click would pick, not the face behind it");
            click(&ctx, &mut ws, side);
            assert!(matches!(from_of(&ws), Some((_, true))));
            hover(&ctx, &mut ws, AWAY);
            assert_eq!(purple(&ws), (5.0, 0), "the picked edge");
            click(&ctx, &mut ws, side);
            assert_eq!(from_of(&ws), None);
        }
        // An edge picked by mistake doesn't get in the way of a face.
        click(&ctx, &mut ws, side);
        click(&ctx, &mut ws, top);
        assert!(matches!(from_of(&ws), Some((_, false))));
        hover(&ctx, &mut ws, AWAY);
        assert_eq!(purple(&ws), (0.0, 235));
    }

    #[test]
    fn the_target_clicked_again_is_let_go_and_can_be_picked_again() {
        let (ctx, mut ws, ids) = cube_and_plate();
        let before = bounds(&ws, ids[0]);
        let undo = ws.session.undo_depth();
        let target = DVec3::new(52.0, 9.0, 10.0);
        click(&ctx, &mut ws, DVec3::new(2.0, 2.5, 10.0));
        for _ in 0..2 {
            hover(&ctx, &mut ws, target);
            assert_eq!(ws.align_lit_faces().len(), 2, "what aligns and the target under the pointer");
            click(&ctx, &mut ws, target);
            assert!(matches!(&ws.tool, Tool::Move(t) if t.align.is_some()), "{:?}", ws.tool.hint());
            assert!(bounds(&ws, ids[0]).min.distance(before.min) > 1.0);
            click(&ctx, &mut ws, target);
            assert!(from_of(&ws).is_some(), "still picked");
            assert!(bounds(&ws, ids[0]).min.distance(before.min) < 1e-9, "back where it was");
            assert_eq!(ws.session.undo_depth(), undo, "no step left");
        }
    }

    #[test]
    fn both_aligned_edges_stay_lit_with_the_handles_up() {
        let (ctx, mut ws, _) = cube_and_plate();
        click(&ctx, &mut ws, DVec3::new(-2.0, -5.0, 10.0));
        let target = DVec3::new(45.0, -12.0, 10.0);
        hover(&ctx, &mut ws, target);
        assert_eq!(ws.align_lit_edges().iter().map(|e| e.1).collect::<Vec<_>>(), [true, false]);
        click(&ctx, &mut ws, target);
        assert!(matches!(&ws.tool, Tool::Move(t) if t.align.is_some()), "{:?}", ws.tool.hint());
        assert_eq!(ws.align_lit_edges().iter().map(|e| e.1).collect::<Vec<_>>(), [true, true]);
        assert_eq!(purple(&ws).0, 5.0);
        // Slid along it, their ends meet: 10 mm on 30 mm.
        let raw = 10.0 - mm(&ws, 0, 5.0);
        let by = pull(&ws, 0, raw);
        let end = hold(&ctx, &mut ws, Handle::Arrow(0), by);
        assert!((value(&ws) - 10.0).abs() < 1e-9 && ws.align_met() == 1, "{}", value(&ws));
        frame(&ctx, &mut ws, vec![button(end, false)]);
        assert!((value(&ws) - 10.0).abs() < 1e-9);
    }

    /// The cube's top on the plate's top, middle on middle, the gizmo up.
    fn on_plate() -> (egui::Context, Workspace, ItemId) {
        let (ctx, mut ws, ids) = cube_and_plate();
        click(&ctx, &mut ws, DVec3::new(2.0, 2.5, 10.0));
        click(&ctx, &mut ws, DVec3::new(52.0, 9.0, 10.0));
        let b = bounds(&ws, ids[0]);
        assert!((b.min.x - 35.0).abs() < 1e-6 && (b.min.z - 10.0).abs() < 1e-6, "{b:?}");
        (ctx, ws, ids[0])
    }

    /// #207: an arrow of Align's gizmo snaps where the sides line up and where the middles do, and slides freely
    /// between.
    #[test]
    fn a_dragged_arrow_snaps_sides_to_sides_and_middle_to_middle() {
        let (ctx, mut ws, a) = on_plate();
        let reach = mm(&ws, 0, 1.0);
        assert!(reach * 24.0 < 9.0, "the snaps are well apart on screen: {reach} mm a pixel");
        for (off, snaps) in [(-6.0, true), (6.0, true), (-14.0, false), (14.0, false)] {
            let raw = 10.0 + off * reach;
            let by = pull(&ws, 0, raw);
            let end = hold(&ctx, &mut ws, Handle::Arrow(0), by);
            if snaps {
                assert!((value(&ws) - 10.0).abs() < 1e-9, "{off} px off: {}", value(&ws));
                assert_eq!(ws.align_met(), 1, "a line along the side");
            } else {
                assert!((value(&ws) - raw).abs() < 0.06, "{off} px off: {} for {raw}", value(&ws));
                assert_eq!(ws.align_met(), 0);
            }
            frame(&ctx, &mut ws, vec![button(end, false)]);
            let x = bounds(&ws, a).max.x;
            assert!(!snaps || (x - 55.0).abs() < 1e-6, "side on side: {x}");
            // Back near the middle: it snaps there, and shows there while held.
            let back = 5.0 * reach - value(&ws);
            let by = pull(&ws, 0, back);
            let end = hold(&ctx, &mut ws, Handle::Arrow(0), by);
            assert_eq!(value(&ws), 0.0);
            assert_eq!(ws.align_met(), 1, "the middles");
            // (The preview is worked out at most every 30 ms.)
            for _ in 0..3 {
                frame(&ctx, &mut ws, Vec::new());
            }
            let shown = ws.shown_doc().body(a).and_then(|b| shapecraft_engine::cmd::body_box(&ws.session, b).ok()).unwrap();
            assert!((shown.min.x - 35.0).abs() < 1e-6, "{shown:?}");
            frame(&ctx, &mut ws, vec![button(end, false)]);
            assert!((bounds(&ws, a).min.x - 35.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_dragged_tab_snaps_each_way_on_its_own() {
        let (ctx, mut ws, a) = on_plate();
        let (u, v) = (mm(&ws, 0, 1.0), mm(&ws, 1, 1.0));
        // Onto a corner: 10 along x, 7 along y.
        let by = pull(&ws, 0, 10.0 - 5.0 * u) + pull(&ws, 1, 7.0 + 5.0 * v);
        let end = hold(&ctx, &mut ws, Handle::Plane(2), by);
        assert_eq!(ws.align_met(), 2, "two sides");
        frame(&ctx, &mut ws, vec![button(end, false)]);
        let b = bounds(&ws, a);
        assert!((b.max.x - 55.0).abs() < 1e-6 && (b.max.y - 12.0).abs() < 1e-6, "on the corner: {b:?}");
        // Along one side only: x goes free.
        let by = pull(&ws, 0, -4.0) + pull(&ws, 1, 4.0 * v);
        let end = hold(&ctx, &mut ws, Handle::Plane(2), by);
        assert_eq!(ws.align_met(), 1);
        frame(&ctx, &mut ws, vec![button(end, false)]);
        let b = bounds(&ws, a);
        assert!((b.max.y - 12.0).abs() < 1e-6 && (b.max.x - 51.0).abs() < 0.3, "{b:?}");
        assert!((b.min.z - 10.0).abs() < 1e-9, "still on the plate");
    }

    #[test]
    fn nothing_snaps_with_3d_guide_points_off() {
        let (ctx, mut ws, _) = on_plate();
        ws.snap_opts.points_3d = false;
        let raw = 10.0 - mm(&ws, 0, 5.0);
        let by = pull(&ws, 0, raw);
        hold(&ctx, &mut ws, Handle::Arrow(0), by);
        assert!((value(&ws) - raw).abs() < 0.06 && value(&ws) != 10.0, "{}", value(&ws));
        assert_eq!(ws.align_met(), 0);
    }

    #[test]
    fn a_round_face_snaps_its_center_onto_a_round_one() {
        let (ctx, mut ws, ids) = aligning(&[
            json!({"kind": "cylinder", "at": [0, 60, 0], "diameter": 10, "height": 10}),
            json!({"kind": "cylinder", "at": [40, 60, 0], "diameter": 30, "height": 10}),
        ]);
        click(&ctx, &mut ws, DVec3::new(2.0, 2.5, 10.0));
        click(&ctx, &mut ws, DVec3::new(48.0, 8.0, 10.0));
        let by = pull(&ws, 0, 6.0) + pull(&ws, 1, 6.0);
        let end = hold(&ctx, &mut ws, Handle::Plane(2), by);
        assert_eq!(ws.align_met(), 0, "off the center");
        frame(&ctx, &mut ws, vec![button(end, false)]);
        let by = pull(&ws, 0, -6.0 + mm(&ws, 0, 5.0)) + pull(&ws, 1, -6.0 - mm(&ws, 1, 5.0));
        let end = hold(&ctx, &mut ws, Handle::Plane(2), by);
        frame(&ctx, &mut ws, vec![button(end, false)]);
        let b = bounds(&ws, ids[0]);
        assert!(((b.min + b.max) / 2.0).truncate().distance(glam::DVec2::new(40.0, 0.0)) < 1e-6, "{b:?}");
    }

    /// Sides that don't run along the arrows still line up: the slide goes as far along the arrow as it takes.
    #[test]
    fn slanted_sides_line_up_along_an_arrow() {
        let slant = DVec3::new(1.0, 1.0, 0.0).normalize();
        let side = |at: DVec3| Marks { sides: vec![[at, at + slant * 5.0]], ..Marks::default() };
        let rules = rules(&side(DVec3::ZERO), &side(DVec3::new(4.0, 1.0, 0.0)), &[DVec3::X, DVec3::Y]);
        assert_eq!(rules.len(), 1);
        assert!((along(&rules, DVec3::X, 2.8, 0.5).unwrap() - 3.0).abs() < 1e-9);
        assert_eq!(along(&rules, DVec3::X, 2.0, 0.5), None);
        assert_eq!(along(&rules, slant, 0.0, 100.0), None, "along itself it never does");
    }
}
