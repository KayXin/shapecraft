//! 3D Mirror on the canvas: what a click picks.

use egui::Pos2;
use glam::DVec3;
use shapecraft_doc::Pick;

use crate::workspace::Workspace;
use crate::workspace::tools::{BodyMirrorTool, MirrorField, MirrorHit, MirrorPlane, Tool, badge_spot};

impl Workspace {
    /// 3D Mirror's badges on screen, one per pick and then the plane's (None), each where its pick was clicked. While a
    /// field of a saved step is edited, only that one's.
    pub(in crate::workspace) fn mirror_badges(&self) -> Vec<(Option<Pick>, Pos2)> {
        let Tool::BodyMirror(t) = &self.tool else { return Vec::new() };
        let picks = t.picks.iter().filter(|_| !t.edits(MirrorField::Plane)).map(|(p, at)| (Some(*p), *at));
        let plane = t.plane.filter(|_| !t.edits(MirrorField::Items)).map(|(_, at)| (None, at));
        picks.chain(plane).filter_map(|(p, at)| Some((p, self.to_screen(at)?))).collect()
    }

    /// What shows picked while 3D Mirror is up. Once its result shows, only the bodies that stay: the faces have other
    /// numbers there (the overlays draw them), and without Keep Original the colour is on the ghosts.
    pub(crate) fn mirror_shows_picked(&self) -> Option<Vec<Pick>> {
        let Tool::BodyMirror(t) = &self.tool else { return None };
        let mut picked = t.selected();
        if self.has_live_preview() {
            picked.retain(|p| t.keep && matches!(p, Pick::Body { .. }));
        }
        Some(picked)
    }

    /// The badge under `c`, the nearest where they overlap.
    pub(super) fn mirror_badge_at(&self, c: Pos2) -> Option<Option<Pick>> {
        let near = self.mirror_badges().into_iter().map(|(p, at)| (p, at.distance(c))).filter(|(_, d)| *d <= 18.0);
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(p, _)| p)
    }

    /// What a click at `c` finds under the badges: an origin square, then the model from before the mirror.
    fn mirror_hit(&self, c: Pos2) -> Option<(MirrorHit, DVec3)> {
        if let Some(i) = self.mirror_tile_under(c) {
            let (o, d) = self.camera.ray(self.local(c), self.size());
            let at = self.plane_tiles().get(i)?.0.intersect_ray(o, d)?;
            return Some((MirrorHit::World(i), at));
        }
        self.mirror_pick_at(c).map(|(p, at)| (MirrorHit::Pick(p), at))
    }

    /// The pick under `c`. The face behind a sketch's region, or a curve or point of it that can't be the plane.
    pub(super) fn mirror_pick_at(&self, c: Pos2) -> Option<(Pick, DVec3)> {
        let hit = self.pick_at(c)?;
        if hit.0.sketch().is_none() || MirrorPlane::of(&self.session, hit.0).is_some() {
            return Some(hit);
        }
        let (body, face) = self.face_under(c)?;
        let face = Pick::Face { body, face };
        let (_, far) = self.hits_through(c).into_iter().find(|(p, _)| *p == face)?;
        let (o, d) = self.camera.ray(self.local(c), self.size());
        // A mesh has no faces to pick: it's picked whole, as where nothing is drawn on it.
        let mesh = self.session.doc.body(body).is_some_and(|b| b.is_mesh());
        Some((if mesh { Pick::Body { body } } else { face }, o + d * far))
    }

    /// A click while 3D Mirror runs: a badge lets go of its pick before anything under it is picked.
    pub(super) fn click_mirror(&mut self, c: Pos2) {
        let Tool::BodyMirror(t) = &self.tool else { return };
        let mut t = t.clone();
        let badge = self.mirror_badge_at(c);
        if let Some(pick) = badge {
            t.from_badge = true;
            t.let_go(pick);
        } else if let Some((hit, at)) = self.mirror_hit(c) {
            t.click(&self.session, hit, at);
        }
        self.set_mirror(t);
    }

    /// The second click of a double-click: the whole body under it joins. The badge its first click made is no bar.
    pub(super) fn double_click_mirror(&mut self, c: Pos2) {
        let Tool::BodyMirror(t) = &self.tool else { return };
        if t.from_badge {
            return;
        }
        let mut t = t.clone();
        match self.mirror_hit(c) {
            Some((MirrorHit::Pick(Pick::Body { body } | Pick::Face { body, .. } | Pick::Edge { body, .. }), at)) => {
                t.double_click(body, at)
            }
            _ => return,
        }
        self.set_mirror(t);
    }

    /// The bodies selected (in Items, say) join what is mirrored, unless a saved step's plane is edited; the selection is
    /// then all of it.
    pub(in crate::workspace) fn mirror_selected_bodies(&mut self) {
        let Tool::BodyMirror(t) = &self.tool else { return };
        let mut t = t.clone();
        let joins = !t.edits(MirrorField::Plane);
        for &p in self.session.selection.iter().filter(|_| joins) {
            if let Pick::Body { body } = p
                && let Some(at) = badge_spot(&self.session, p)
            {
                t.take_body(body, at);
            }
        }
        self.set_mirror(t);
    }

    /// Says why the picks can't be mirrored, once until a half is let go or a preview works again. It waits until a second
    /// click would no longer make a double-click: the first may pick what can't be mirrored without the rest of its body.
    pub(in crate::workspace) fn say_mirror_refusal(&mut self, ctx: &egui::Context) {
        let Tool::BodyMirror(t) = &mut self.tool else { return };
        let Some((p, error)) = self.preview.as_ref().and_then(|p| Some((p, p.error.as_ref()?))) else {
            t.refused = None;
            return;
        };
        if t.refused.as_ref() == Some(error) {
            return;
        }
        let left = p.computed_at + ctx.options(|o| o.input_options.max_double_click_delay) - self.now;
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            return;
        }
        let error = error.clone();
        t.refused = Some(error.clone());
        self.toast(error);
    }

    /// Puts the changed tool in place: what it mirrors is what is selected, and another mirror is previewed anew.
    pub(in crate::workspace) fn set_mirror(&mut self, mut t: BodyMirrorTool) {
        let Tool::BodyMirror(old) = &self.tool else { return };
        // (Numbers from before a change that isn't followed yet mean other faces in the model now.)
        if t.revision == self.session.content_revision {
            t.note_faces(&self.session);
        }
        // A change that asks for the same mirror keeps the preview.
        if t.request() != old.request() {
            self.preview = None;
        }
        self.session.selection = t.selected();
        self.tool = Tool::BodyMirror(t);
    }

    /// Whether 3D Mirror is up for a field of a saved step.
    pub(in crate::workspace) fn edits_mirror_step(&self) -> bool {
        matches!(&self.tool, Tool::BodyMirror(t) if t.edit.is_some())
    }

    /// Why 3D Mirror's picks can't be mirrored, for its card: from when that is said, then always the current reason.
    pub(in crate::workspace) fn mirror_refusal(&self) -> Option<&str> {
        let Tool::BodyMirror(t) = &self.tool else { return None };
        let said = t.refused.as_deref()?;
        Some(self.preview.as_ref().and_then(|p| p.error.as_deref()).unwrap_or(said))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use egui::{Key, Modifiers, Pos2, Rect, pos2, vec2};
    use glam::DVec3;
    use serde_json::{Value, json};
    use shapecraft_doc::Pick;
    use shapecraft_render::{Overlay, Rgba, SceneColors};

    use crate::workspace::toolbar::UiAction;
    use crate::workspace::tools::{BodyMirrorTool, MirrorField, MirrorHit, MirrorPlane, Tool};
    use crate::workspace::viewport::picking::SPLIT_PICKED;
    use crate::workspace::{ToolKind, Workspace};

    /// One frame, this many seconds after the last; returns how soon the next one is asked for.
    fn frame(ctx: &egui::Context, ws: &mut Workspace, after: f64) -> std::time::Duration {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0)));
        let input = egui::RawInput { screen_rect, time: Some(ws.now + after), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    fn draw(ws: &mut Workspace) {
        frame(&egui::Context::default(), ws, 0.0);
    }

    /// Draws again once a second click would no longer make a double-click.
    fn wait(ws: &mut Workspace) {
        frame(&egui::Context::default(), ws, 0.31);
    }

    /// A block over x 5 to 15, y 5 to 15, 10 high, then these commands run and the open sketch left; drawn once so
    /// model points have a place on screen.
    fn ready(more: &[(&str, Value)]) -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        let block = [
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, 5], "opposite": [15, 15] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
        ];
        for (id, params) in block.iter().chain(more) {
            ws.session.execute(id, params).unwrap();
        }
        ws.session.active_sketch = None;
        ws.session.selection.clear();
        draw(&mut ws);
        ws
    }

    /// Mirror started with this picked, and mirroring across YZ.
    fn mirroring(pick: impl Fn(&Workspace) -> Pick) -> Workspace {
        let mut ws = ready(&[]);
        ws.session.selection = vec![pick(&ws)];
        ws.start_tool(ToolKind::Mirror);
        mirror(&mut ws).plane = Some((MirrorPlane::World(0), DVec3::ZERO));
        draw(&mut ws);
        ws
    }

    fn block(ws: &Workspace) -> Pick {
        Pick::Body { body: ws.session.doc.bodies[0].id }
    }

    fn wall(ws: &Workspace) -> Pick {
        Pick::Face { body: ws.session.doc.bodies[0].id, face: 0 }
    }

    fn mirror(ws: &mut Workspace) -> &mut BodyMirrorTool {
        match &mut ws.tool {
            Tool::BodyMirror(t) => t,
            other => panic!("{other:?}"),
        }
    }

    fn click(ws: &mut Workspace, p: DVec3) {
        ws.click_at(ws.to_screen(p).unwrap(), false);
    }

    fn empty(ws: &Workspace) -> Pos2 {
        let mut spots = (0..14).flat_map(|x| (0..9).map(move |y| pos2(x as f32 * 100.0 + 50.0, y as f32 * 100.0 + 50.0)));
        spots.find(|c| ws.empty_canvas_at(*c)).unwrap()
    }

    fn click_empty(ws: &mut Workspace) {
        ws.click_at(empty(ws), false);
    }

    fn steps(ws: &Workspace) -> Vec<String> {
        ws.session.all_steps().into_iter().map(|h| h.label).collect()
    }

    #[test]
    fn mirror_shows_the_copy_without_making_it() {
        let ws = mirroring(block);
        assert!(ws.has_live_preview());
        assert_eq!(ws.shown_doc().bodies.len(), 2);
        assert_eq!(ws.pick_doc().bodies.len(), 1, "clicks and hover see the original");
        assert_eq!(ws.session.doc.bodies.len(), 1);
        assert_eq!(steps(&ws), ["Sketch 01", "Extrude 01"]);
    }

    #[test]
    fn done_enter_and_an_empty_click_make_one_step() {
        let ways: [(&str, fn(&mut Workspace)); 3] =
            [("Done", Workspace::press_done), ("Enter", |ws| ws.key(Key::Enter, Modifiers::NONE)), ("empty click", click_empty)];
        for (way, finish) in ways {
            let mut ws = mirroring(block);
            finish(&mut ws);
            assert_eq!(steps(&ws), ["Sketch 01", "Extrude 01", "Mirror 01"], "{way}");
            assert_eq!(ws.session.doc.bodies.len(), 2, "{way}");
            assert!(matches!(ws.tool, Tool::Idle) && ws.session.selection.is_empty(), "{way}: {:?}", ws.tool);
            ws.run("undo", json!({})).unwrap();
            assert_eq!((steps(&ws).len(), ws.session.doc.bodies.len()), (2, 1), "{way}");
        }
    }

    #[test]
    fn escape_and_cancel_leave_the_model_as_it_was() {
        let ways: [(&str, fn(&mut Workspace)); 2] =
            [("Escape", |ws| ws.key(Key::Escape, Modifiers::NONE)), ("Cancel", |ws| ws.ui_action(UiAction::ToolCancel))];
        for (way, leave) in ways {
            let mut ws = mirroring(block);
            let depth = ws.session.undo_depth();
            leave(&mut ws);
            draw(&mut ws);
            assert!(matches!(ws.tool, Tool::Idle), "{way}: {:?}", ws.tool);
            assert_eq!((ws.session.doc.bodies.len(), ws.shown_doc().bodies.len()), (1, 1), "{way}");
            assert_eq!((steps(&ws).len(), ws.session.undo_depth()), (2, depth), "{way}");
        }
    }

    #[test]
    fn done_waits_for_both_halves() {
        let mut ws = ready(&[]);
        ws.start_tool(ToolKind::Mirror);
        mirror(&mut ws).plane = Some((MirrorPlane::World(0), DVec3::ZERO));
        draw(&mut ws);
        assert!(!ws.done_ready(), "nothing to mirror");
        let mut ws = mirroring(block);
        assert!(ws.done_ready());
        mirror(&mut ws).plane = None;
        draw(&mut ws);
        assert!(!ws.done_ready(), "no plane");
        assert!(!mirroring(wall).done_ready(), "one wall can't be mirrored on its own");
    }

    #[test]
    fn a_refused_mirror_keeps_its_picks() {
        let mut ws = mirroring(wall);
        assert!(ws.preview_failed() && !ws.done_ready());
        assert!(ws.toasts.is_empty(), "it may be a double-click yet");
        for _ in 0..3 {
            wait(&mut ws);
            assert_eq!(ws.toasts.len(), 1, "said once");
        }
        let picked = wall(&ws);
        click_empty(&mut ws);
        assert_eq!(ws.toasts.len(), 1, "an empty click does nothing");
        ws.key(Key::Enter, Modifiers::NONE);
        let t = mirror(&mut ws);
        assert_eq!((t.selection(), t.plane.map(|p| p.0)), (vec![picked], Some(MirrorPlane::World(0))));
        assert_eq!(steps(&ws).len(), 2);
    }

    #[test]
    fn a_refused_mirror_says_so_once_over_clicks_that_change_nothing() {
        let mut ws = mirroring(wall);
        wait(&mut ws);
        assert_eq!(ws.toasts.len(), 1);
        let edge = ws.to_screen(DVec3::new(15.0, 5.0, 5.0)).unwrap();
        assert!(matches!(ws.pick_at(edge), Some((Pick::Edge { .. }, _))));
        for _ in 0..2 {
            ws.click_at(edge, false);
            wait(&mut ws);
            assert!(ws.preview_failed());
        }
        assert_eq!(ws.toasts.len(), 1);
    }

    /// The Items list's eye, on the body being mirrored: the preview is what Done then makes.
    #[test]
    fn hiding_the_picked_body_shows_in_the_preview() {
        let mut ws = mirroring(block);
        let body = ws.session.doc.bodies[0].id;
        ws.run("show_hide", json!({ "items": [body.0] })).unwrap();
        draw(&mut ws);
        assert!(!ws.shown_doc().body(body).unwrap().visible);
        let eyes = |d: &shapecraft_doc::Document| d.bodies.iter().map(|b| b.visible).collect::<Vec<_>>();
        let shown = eyes(&ws.shown_doc());
        ws.press_done();
        assert_eq!(shown, eyes(&ws.session.doc));
    }

    #[test]
    fn deleting_the_picked_body_lets_go_of_it() {
        let mut ws = mirroring(block);
        let body = ws.session.doc.bodies[0].id;
        ws.run("delete", json!({ "items": [body.0] })).unwrap();
        draw(&mut ws);
        assert!(ws.shown_doc().bodies.is_empty() && !ws.done_ready());
        let t = mirror(&mut ws);
        assert_eq!((t.selection(), t.plane.map(|p| p.0)), (vec![], Some(MirrorPlane::World(0))));
        assert_eq!(ws.session.selection, []);
    }

    #[test]
    fn deleting_the_plane_lets_go_of_it() {
        let mut ws = ready(&[("offset_plane", json!({ "from": "yz", "distance": -30 }))]);
        let (body, plane) = (block(&ws), ws.session.doc.planes[0].id);
        ws.session.selection = vec![body];
        ws.start_tool(ToolKind::Mirror);
        mirror(&mut ws).plane = Some((MirrorPlane::Plane(plane), DVec3::ZERO));
        draw(&mut ws);
        assert!(ws.done_ready() && ws.shown_doc().bodies.len() == 2);
        ws.run("delete", json!({ "items": [plane.0] })).unwrap();
        draw(&mut ws);
        assert!(!ws.done_ready() && ws.shown_doc().bodies.len() == 1);
        let t = mirror(&mut ws);
        assert_eq!((t.selection(), t.plane), (vec![body], None));
        assert_eq!(ws.session.selection, [body]);
    }

    #[test]
    fn an_empty_click_with_a_half_missing_cancels() {
        let mut ws = ready(&[]);
        ws.session.selection = vec![block(&ws)];
        ws.start_tool(ToolKind::Mirror);
        click_empty(&mut ws);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(steps(&ws).len(), 2);
    }

    #[test]
    fn mirror_starts_with_nothing_picked() {
        let mut ws = ready(&[]);
        ws.start_tool(ToolKind::Mirror);
        let t = mirror(&mut ws);
        assert!(t.picks.is_empty() && t.plane.is_none(), "{t:?}");
        assert!(ws.picked_modify_tool(), "Cancel shows from the start");
    }

    #[test]
    fn picked_curves_and_split_body_keep_their_tool() {
        let lines = [("sketch", json!({ "plane": "xy" })), ("line", json!({ "a": [20, 0], "b": [20, 10] }))];
        let mut ws = ready(&lines);
        let sketch = ws.session.doc.sketches[1].id;
        for open in [None, Some(sketch)] {
            ws.tool = Tool::Idle;
            ws.session.active_sketch = open;
            ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
            ws.start_tool(ToolKind::Mirror);
            assert!(matches!(&ws.tool, Tool::Mirror(t) if !t.split), "sketch open {open:?}: {:?}", ws.tool);
        }
        // Bodies picked together with curves are what is mirrored.
        ws.tool = Tool::Idle;
        ws.session.active_sketch = None;
        ws.session.selection = vec![block(&ws), Pick::SketchEntity { sketch, entity: 0 }];
        ws.start_tool(ToolKind::Mirror);
        let body = block(&ws);
        assert_eq!(mirror(&mut ws).selection(), [body]);
        ws.tool = Tool::Idle;
        ws.session.selection = vec![body];
        ws.start_tool(ToolKind::SplitBody);
        assert!(matches!(&ws.tool, Tool::Mirror(t) if t.split), "{:?}", ws.tool);
    }

    /// A face, then a square, a face, a sketch line and a construction plane, each the plane in turn; none of them makes
    /// the step.
    #[test]
    fn clicks_pick_a_face_then_the_plane() {
        let mut ws = ready(&[
            ("offset_plane", json!({ "from": "yz", "distance": -30 })),
            ("sketch", json!({ "plane": "xy" })),
            ("line", json!({ "a": [30, 0], "b": [30, 20] })),
        ]);
        ws.start_tool(ToolKind::Mirror);
        click(&mut ws, TOP);
        let top = face_at(&ws, TOP);
        let t = mirror(&mut ws);
        assert_eq!((t.selection(), t.plane), (vec![top], None));
        assert_eq!(ws.session.selection, [top]);

        let square = ws.mirror_tile_spot(0).unwrap();
        ws.click_at(square, false);
        assert_eq!(plane(&mut ws), Some(MirrorPlane::World(0)));
        assert!(ws.mirror_badges()[1].1.distance(square) < 0.1, "its badge is where it was clicked");
        let lit: Vec<bool> = ws.plane_tiles().iter().map(|(_, tile)| tile.picked.is_some()).collect();
        assert_eq!(lit, [true, false, false]);
        ws.click_at(square, false);
        let front = face_at(&ws, FRONT);
        click(&mut ws, FRONT);
        assert!(matches!((plane(&mut ws), front), (Some(MirrorPlane::Face { face, .. }), Pick::Face { face: f, .. }) if face == f));
        click(&mut ws, DVec3::new(30.0, 10.0, 0.0));
        let line = plane(&mut ws);
        assert!(
            matches!(line, Some(MirrorPlane::Line { origin, normal, .. }) if origin == DVec3::X * 30.0 && normal.x.abs() == 1.0),
            "{line:?}"
        );
        let made = &ws.session.doc.planes[0];
        let (id, middle) = (made.id, made.plane.origin);
        click(&mut ws, middle);
        assert_eq!(plane(&mut ws), Some(MirrorPlane::Plane(id)));
        assert_eq!(mirror(&mut ws).selection(), [top]);
        assert_eq!(ws.session.doc.bodies.len(), 1);
    }

    /// Points on the block's top and front faces.
    const TOP: DVec3 = DVec3::new(10.0, 10.0, 10.0);
    const FRONT: DVec3 = DVec3::new(10.0, 5.0, 5.0);

    fn face_at(ws: &Workspace, p: DVec3) -> Pick {
        let hit = ws.pick_at(ws.to_screen(p).unwrap()).unwrap().0;
        assert!(matches!(hit, Pick::Face { .. }), "{hit:?}");
        hit
    }

    fn plane(ws: &mut Workspace) -> Option<MirrorPlane> {
        mirror(ws).plane.map(|p| p.0)
    }

    fn double(ws: &mut Workspace, p: DVec3) {
        click(ws, p);
        draw(ws);
        assert!(ws.double_click(ws.to_screen(p).unwrap()), "the second click is taken");
    }

    /// A second block, over x 25 to 35.
    fn second() -> [(&'static str, Value); 3] {
        [
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [25, 5], "opposite": [35, 15] })),
            ("extrude", json!({ "sketch": 3, "region": 0, "distance": 10 })),
        ]
    }

    #[test]
    fn a_double_click_takes_the_body_and_not_the_plane() {
        let mut ws = ready(&second());
        let bodies: Vec<Pick> = ws.session.doc.bodies.iter().map(|b| Pick::Body { body: b.id }).collect();
        ws.start_tool(ToolKind::Mirror);
        double(&mut ws, TOP);
        assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), (vec![bodies[0]], None));
        double(&mut ws, TOP + DVec3::X * 20.0);
        assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), (bodies.clone(), None));
        assert_eq!(ws.session.selection, bodies);
        // Picking the plane, it counts as one click.
        mirror(&mut ws).field = Some(MirrorField::Plane);
        let front = face_at(&ws, FRONT);
        double(&mut ws, FRONT);
        assert!(matches!((plane(&mut ws), front), (Some(MirrorPlane::Face { face, .. }), Pick::Face { face: f, .. }) if face == f));
        assert_eq!(mirror(&mut ws).selection(), bodies);
    }

    #[test]
    fn a_double_click_on_a_square_is_one_click() {
        let mut ws = ready(&[]);
        ws.start_tool(ToolKind::Mirror);
        let square = ws.mirror_tile_spot(0).unwrap();
        ws.click_at(square, false);
        assert!(ws.double_click(square));
        let t = mirror(&mut ws);
        assert_eq!((t.selection(), t.plane.map(|p| p.0)), (vec![], Some(MirrorPlane::World(0))));
    }

    #[test]
    fn a_double_click_on_an_edge_takes_the_body() {
        let edge = DVec3::new(15.0, 5.0, 5.0);
        for field in [None, Some(MirrorField::Items), Some(MirrorField::Plane)] {
            let mut ws = ready(&[]);
            let body = block(&ws);
            ws.start_tool(ToolKind::Mirror);
            mirror(&mut ws).field = field;
            assert!(matches!(ws.pick_at(ws.to_screen(edge).unwrap()), Some((Pick::Edge { .. }, _))));
            click(&mut ws, edge);
            assert_eq!(mirror(&mut ws).selection(), [], "one click does nothing");
            double(&mut ws, edge);
            let want = if field == Some(MirrorField::Plane) { vec![] } else { vec![body] };
            assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), (want, None), "{field:?}");
        }
    }

    #[test]
    fn a_badge_lets_go_of_its_pick_only() {
        let mut ws = ready(&[]);
        let faces = [face_at(&ws, TOP), face_at(&ws, FRONT)];
        ws.session.selection = faces.to_vec();
        ws.start_tool(ToolKind::Mirror);
        ws.click_at(ws.mirror_tile_spot(0).unwrap(), false);
        let badges = ws.mirror_badges();
        assert_eq!(badges.iter().map(|b| b.0).collect::<Vec<_>>(), [Some(faces[0]), Some(faces[1]), None]);
        let left = [(vec![faces[1]], Some(MirrorPlane::World(0))), (vec![faces[0]], Some(MirrorPlane::World(0))), (faces.to_vec(), None)];
        for ((_, at), want) in badges.into_iter().zip(left) {
            let before = mirror(&mut ws).clone();
            // Within 18 px of its middle.
            ws.click_at(at + vec2(0.0, 17.0), false);
            assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), want);
            assert_eq!(ws.session.selection, want.0);
            *mirror(&mut ws) = before;
        }
    }

    /// The view turned so that a pick's badge is over nothing: a click on it isn't an empty click.
    #[test]
    fn a_badge_over_empty_canvas_still_lets_go() {
        let mut ws = mirroring(block);
        let c = empty(&ws);
        let (o, d) = ws.camera.ray(ws.local(c), ws.size());
        mirror(&mut ws).picks[0].1 = o + d * 50.0;
        ws.click_at(c, false);
        assert_eq!((mirror(&mut ws).selection(), steps(&ws).len()), (vec![], 2));
    }

    #[test]
    fn a_double_click_never_lets_go_through_a_badge() {
        let mut ws = ready(&[]);
        let body = block(&ws);
        ws.start_tool(ToolKind::Mirror);
        double(&mut ws, TOP);
        assert_eq!(mirror(&mut ws).selection(), [body], "through the badge its first click made");
        assert_eq!(ws.mirror_badges()[0].0, Some(body));
        // On a badge it is one click: that pick only, and nothing under it.
        double(&mut ws, TOP);
        assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), (vec![], None));
        double(&mut ws, TOP);
        assert_eq!(mirror(&mut ws).selection(), [body]);
    }

    #[test]
    fn a_body_picked_in_items_joins() {
        let mut ws = ready(&second());
        let (a, b) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        let top = face_at(&ws, TOP);
        ws.start_tool(ToolKind::Mirror);
        click(&mut ws, TOP);
        ws.session.selection = vec![Pick::Body { body: b }];
        ws.repredict();
        assert_eq!(mirror(&mut ws).selection(), [top, Pick::Body { body: b }]);
        assert_eq!(ws.session.selection, [top, Pick::Body { body: b }]);
        ws.run("select", json!({ "picks": [Pick::Body { body: a }] })).unwrap();
        assert_eq!(mirror(&mut ws).selection(), [Pick::Body { body: b }, Pick::Body { body: a }], "its face leaves");
        // Nothing picked there changes nothing.
        ws.run("select", json!({ "picks": [] })).unwrap();
        assert_eq!(ws.session.selection, [Pick::Body { body: b }, Pick::Body { body: a }]);
    }

    /// A block 60 by 20 with a hole at x 15, and a plane across x 30: the copy of the hole shows at x 45.
    fn plate() -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for (id, params) in [
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [0, 0], "opposite": [60, 20] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 5 })),
            ("sketch", json!({ "plane": "xy" })),
            ("circle", json!({ "center": [15, 10], "radius": 6 })),
            ("extrude", json!({ "sketch": 3, "region": 0, "distance": 5, "result": "subtract" })),
            ("offset_plane", json!({ "from": "yz", "distance": 30, "size": 10 })),
        ] {
            ws.session.execute(id, &params).unwrap();
        }
        ws.session.active_sketch = None;
        ws.session.selection.clear();
        for k in 0..ws.session.doc.sketches.len() {
            ws.session.doc.sketches[k].visible = false;
        }
        draw(&mut ws);
        ws
    }

    #[test]
    fn clicks_land_on_the_original_while_the_copy_shows() {
        let mut ws = plate();
        let made = ws.session.doc.planes[0].id;
        // The far side of each hole's wall, seen through its opening.
        let (_, d) = ws.camera.ray(ws.local(pos2(700.0, 450.0)), ws.size());
        let away = DVec3::new(d.x, d.y, 0.0).normalize() * 6.0;
        let wall_of = |x: f64| DVec3::new(x, 10.0, 4.0) + away;
        let wall = face_at(&ws, wall_of(15.0));
        ws.start_tool(ToolKind::Mirror);
        click(&mut ws, wall_of(15.0));
        mirror(&mut ws).plane = Some((MirrorPlane::Plane(made), DVec3::ZERO));
        draw(&mut ws);
        assert!(ws.has_live_preview() && ws.done_ready(), "{:?}", ws.preview.as_ref().map(|p| &p.error));
        // Clear of the wall's own badge.
        mirror(&mut ws).picks[0].1 = DVec3::Z * 500.0;
        assert_eq!(face_at(&ws, wall_of(15.0)), wall);
        click(&mut ws, wall_of(15.0));
        assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), (vec![], Some(MirrorPlane::Plane(made))));
    }

    #[test]
    fn a_click_on_the_copy_does_nothing() {
        let mut ws = mirroring(block);
        let picked = block(&ws);
        let copy = ws.to_screen(DVec3::new(-12.0, 5.0, 3.0)).unwrap();
        let shown = ws.preview.take();
        assert!(ws.empty_canvas_at(copy), "only the copy is there");
        ws.preview = shown;
        ws.click_at(copy, false);
        assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), (vec![picked], Some(MirrorPlane::World(0))));
        assert_eq!(steps(&ws).len(), 2);
        assert!(ws.has_live_preview());
    }

    #[test]
    fn with_picking_kept_to_bodies_a_click_takes_the_body() {
        let mut ws = ready(&[]);
        let body = block(&ws);
        ws.pick_filter = "bodies";
        ws.start_tool(ToolKind::Mirror);
        click(&mut ws, TOP);
        assert_eq!(mirror(&mut ws).selection(), [body]);
        click(&mut ws, FRONT);
        assert_eq!(mirror(&mut ws).selection(), []);
        for _ in 0..2 {
            double(&mut ws, FRONT);
            assert_eq!(mirror(&mut ws).selection(), [body]);
            mirror(&mut ws).picks[0].1 = DVec3::Z * 500.0;
        }
    }

    #[test]
    fn a_straight_sketch_line_lights_up_under_the_pointer() {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("line", json!({ "a": [30, 0], "b": [30, 20] })),
            ("arc", json!({ "a": [40, 0], "mid": [50, 10], "b": [40, 20] })),
        ]);
        let sketch = ws.session.doc.sketches[1].id;
        ws.start_tool(ToolKind::Mirror);
        for (p, want) in
            [(DVec3::new(30.0, 10.0, 0.0), Some(Pick::SketchEntity { sketch, entity: 0 })), (DVec3::new(50.0, 10.0, 0.0), None)]
        {
            ws.cursor = ws.to_screen(p);
            assert!(matches!(ws.pick_at(ws.cursor.unwrap()), Some((Pick::SketchEntity { .. }, _))));
            ws.update_hover();
            assert_eq!(ws.hover, want);
        }
    }

    /// A circle and a straight line drawn on the block's top: a point in the circle, on it, and on the line.
    fn drawn_on_top() -> (Workspace, [DVec3; 3]) {
        let mut ws = ready(&[
            ("sketch", json!({ "origin": [0, 0, 10], "normal": [0, 0, 1], "x_dir": [1, 0, 0] })),
            ("circle", json!({ "center": [10, 10], "radius": 3 })),
            ("line", json!({ "a": [6, 6], "b": [6, 14] })),
        ]);
        ws.start_tool(ToolKind::Mirror);
        let spots = [TOP, DVec3::new(13.0, 10.0, 10.0), DVec3::new(6.0, 10.0, 10.0)];
        let hits = spots.map(|p| ws.pick_at(ws.to_screen(p).unwrap()).unwrap().0);
        assert!(matches!(hits, [Pick::Region { .. }, Pick::SketchEntity { .. }, Pick::SketchEntity { .. }]), "{hits:?}");
        (ws, spots)
    }

    /// The block's top face, found where nothing is drawn on it.
    fn top(ws: &Workspace) -> Pick {
        face_at(ws, DVec3::new(14.0, 6.0, 10.0))
    }

    #[test]
    fn a_click_on_a_sketch_on_a_face_picks_the_face() {
        for k in [0, 1] {
            let (mut ws, spots) = drawn_on_top();
            let top = top(&ws);
            click(&mut ws, spots[k]);
            assert_eq!(mirror(&mut ws).selection(), [top], "spot {k}");
            let at = mirror(&mut ws).picks[0].1;
            assert!(at.distance(spots[k]) < 1e-3, "its badge is where it was clicked: {at}");
        }
    }

    #[test]
    fn a_face_seen_through_a_sketch_above_it_has_its_badge_on_it() {
        let mut ws = ready(&[
            ("sketch", json!({ "origin": [0, 0, 12], "normal": [0, 0, 1], "x_dir": [1, 0, 0] })),
            ("circle", json!({ "center": [10, 10], "radius": 3 })),
        ]);
        ws.start_tool(ToolKind::Mirror);
        let c = ws.to_screen(DVec3::new(10.0, 10.0, 12.0)).unwrap();
        let through = ws.pick_at(c).unwrap();
        assert!(matches!(through.0, Pick::Region { .. }) && through.1.z > 11.9, "{through:?}");
        ws.click_at(c, false);
        let (top, picks) = (top(&ws), mirror(&mut ws).picks.clone());
        assert!(matches!(picks[..], [(p, at)] if p == top && (at.z - 10.0).abs() < 1e-3), "{picks:?}");
    }

    #[test]
    fn a_click_on_a_sketch_on_a_mesh_picks_the_mesh() {
        let (mut ws, spots) = drawn_on_top();
        let facets = shapecraft_doc::Facets::new(vec![DVec3::ZERO, DVec3::X, DVec3::Y], &[0, 1, 2]);
        assert!(facets.is_some());
        ws.session.doc.bodies[0].facets = facets.map(Arc::new);
        let mesh = block(&ws);
        click(&mut ws, spots[0]);
        assert_eq!(mirror(&mut ws).selection(), [mesh]);
    }

    #[test]
    fn a_double_click_on_a_sketch_on_a_face_takes_the_body() {
        for k in [0, 1] {
            let (mut ws, spots) = drawn_on_top();
            double(&mut ws, spots[k]);
            let block = block(&ws);
            assert_eq!(mirror(&mut ws).selection(), [block], "spot {k}");
        }
    }

    #[test]
    fn a_face_lights_up_under_a_sketch_on_it() {
        let (mut ws, spots) = drawn_on_top();
        let (top, line) = (top(&ws), ws.pick_at(ws.to_screen(spots[2]).unwrap()).unwrap().0);
        for (p, want) in spots.into_iter().zip([top, top, line]) {
            ws.cursor = ws.to_screen(p);
            ws.update_hover();
            assert_eq!(ws.hover, Some(want));
        }
    }

    #[test]
    fn a_straight_line_on_a_face_is_the_plane() {
        let (mut ws, spots) = drawn_on_top();
        click(&mut ws, spots[2]);
        assert!(matches!(plane(&mut ws), Some(MirrorPlane::Line { .. })), "{:?}", ws.tool);
        assert!(mirror(&mut ws).picks.is_empty());
    }

    #[test]
    fn a_refusal_is_not_said_again_when_the_model_changes() {
        let mut ws = ready(&second());
        let (first, other) = (wall(&ws), ws.session.doc.bodies[1].id);
        ws.session.selection = vec![first];
        ws.start_tool(ToolKind::Mirror);
        mirror(&mut ws).plane = Some((MirrorPlane::World(0), DVec3::ZERO));
        draw(&mut ws);
        wait(&mut ws);
        assert_eq!(ws.toasts.len(), 1);
        ws.run("show_hide", json!({ "items": [other.0] })).unwrap();
        draw(&mut ws);
        wait(&mut ws);
        assert!(ws.preview_failed());
        assert_eq!(ws.toasts.len(), 1, "still the same refusal");
        // It worked in between: said again.
        mirror(&mut ws).picks[0].0 = block(&ws);
        ws.preview = None;
        draw(&mut ws);
        assert!(ws.has_live_preview());
        let said = ws.toasts.len();
        mirror(&mut ws).picks[0].0 = first;
        ws.preview = None;
        draw(&mut ws);
        wait(&mut ws);
        assert!(ws.preview_failed());
        assert_eq!(ws.toasts.len(), said + 1);
    }

    /// The plane let go and another picked says the same refusal again; one that directly takes its place doesn't.
    #[test]
    fn a_refusal_is_said_again_once_the_plane_was_let_go() {
        let mut ws = mirroring(wall);
        wait(&mut ws);
        for (n, squares) in [(2, &[0, 1][..]), (2, &[2])] {
            for i in squares {
                ws.click_at(ws.mirror_tile_spot(*i).unwrap(), false);
                draw(&mut ws);
            }
            assert!(ws.preview_failed());
            wait(&mut ws);
            let said: Vec<&str> = ws.toasts.iter().map(|t| t.text.as_str()).collect();
            assert_eq!(said, vec![said[0]; n]);
        }
    }

    /// A plate with a boss, its faces picked one after another: why they can't be mirrored is said once, until the last
    /// one makes the boss whole.
    #[test]
    fn a_boss_picked_face_by_face_says_its_refusal_once() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for (id, params) in [
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [-20, -10], "opposite": [20, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 5 })),
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, -3], "opposite": [11, 3] })),
            ("extrude", json!({ "sketch": 3, "region": 0, "distance": 10, "result": "union" })),
        ] {
            ws.session.execute(id, &params).unwrap();
        }
        ws.session.active_sketch = None;
        ws.session.selection.clear();
        assert_eq!(ws.session.doc.bodies.len(), 1);
        let (body, shape) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[0].shape.clone());
        let kernel = ws.session.kernel.clone();
        let top = |f: &u32| kernel.bounds(&kernel.face(&shape, *f).unwrap()).unwrap().max.z > 9.0;
        let boss: Vec<u32> = (0..kernel.face_count(&shape).unwrap()).filter(top).collect();
        assert_eq!(boss.len(), 5);
        ws.start_tool(ToolKind::Mirror);
        ws.click_at(ws.mirror_tile_spot(0).unwrap(), false);
        for (k, &face) in boss.iter().enumerate() {
            let mut t = mirror(&mut ws).clone();
            t.click(&ws.session, MirrorHit::Pick(Pick::Face { body, face }), DVec3::ZERO);
            ws.set_mirror(t);
            draw(&mut ws);
            wait(&mut ws);
            assert_eq!(mirror(&mut ws).picks.len(), k + 1);
            assert_eq!(ws.preview_failed(), k < 4, "{} faces", k + 1);
            assert_eq!(ws.toasts.len(), 1, "{} faces", k + 1);
        }
        assert!(ws.has_live_preview() && ws.done_ready());
    }

    #[test]
    fn a_double_click_with_the_plane_picked_shows_no_refusal() {
        let mut ws = ready(&[]);
        ws.start_tool(ToolKind::Mirror);
        ws.click_at(ws.mirror_tile_spot(0).unwrap(), false);
        click(&mut ws, TOP);
        draw(&mut ws);
        assert!(ws.preview_failed() && !ws.done_ready(), "the top on its own");
        frame(&egui::Context::default(), &mut ws, 0.25);
        assert!(ws.double_click(ws.to_screen(TOP).unwrap()));
        draw(&mut ws);
        wait(&mut ws);
        assert!(ws.has_live_preview() && ws.done_ready());
        assert!(ws.toasts.is_empty(), "{:?}", ws.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    }

    /// The pointer resting: the frame that says it comes by itself.
    #[test]
    fn a_waiting_refusal_asks_for_the_frame_that_says_it() {
        let mut ws = mirroring(block);
        let ctx = egui::Context::default();
        // Until the panels have slid in: they ask for frames of their own.
        let works = (0..120).map(|_| frame(&ctx, &mut ws, 1.0 / 60.0)).last().unwrap().as_secs_f64();
        mirror(&mut ws).picks[0].0 = wall(&ws);
        ws.preview = None;
        let refused = (0..4).map(|_| frame(&ctx, &mut ws, 0.0)).last().unwrap().as_secs_f64();
        assert!(ws.preview_failed() && ws.toasts.is_empty());
        assert!(refused > 0.0 && refused <= 0.3 && works > 0.3, "{refused} {works}");
    }

    #[test]
    fn started_with_a_plane_the_body_comes_next() {
        let mut ws = ready(&[("offset_plane", json!({ "from": "yz", "distance": -30 }))]);
        let made = ws.session.doc.planes[0].id;
        ws.session.selection = vec![Pick::Plane { plane: made }];
        ws.start_tool(ToolKind::Mirror);
        assert_eq!(plane(&mut ws), Some(MirrorPlane::Plane(made)));
        double(&mut ws, TOP);
        draw(&mut ws);
        assert_eq!(plane(&mut ws), Some(MirrorPlane::Plane(made)));
        assert_eq!((ws.shown_doc().bodies.len(), ws.session.doc.bodies.len()), (2, 1));
        assert!(ws.done_ready());
    }

    #[test]
    fn in_a_sketch_a_plane_alone_waits_for_a_pick() {
        let mut ws = ready(&[("offset_plane", json!({ "from": "yz", "distance": -30 }))]);
        ws.session.active_sketch = Some(ws.session.doc.sketches[0].id);
        ws.session.selection = vec![Pick::Plane { plane: ws.session.doc.planes[0].id }];
        ws.start_tool(ToolKind::Mirror);
        assert!(matches!(ws.tool, Tool::Await { kind: ToolKind::Mirror, .. }), "{:?}", ws.tool);
    }

    /// The triangles of the faces drawn over the model in this colour, whatever its alpha, each fill with its alpha.
    fn fills(ws: &Workspace, color: Rgba) -> Vec<(u8, Vec<[DVec3; 3]>)> {
        let fill = |o| match o {
            Overlay::Fill { tris, color: c } if c.with_alpha(0) == color.with_alpha(0) => Some((c.3, tris)),
            _ => None,
        };
        ws.overlays().into_iter().filter_map(fill).collect()
    }

    fn blue() -> Rgba {
        SceneColors::default().selected
    }

    #[test]
    fn a_picked_body_stays_picked_under_its_copy() {
        let mut ws = mirroring(block);
        let body = block(&ws);
        assert!(ws.has_live_preview());
        assert_eq!(ws.mirror_shows_picked(), Some(vec![body]));
        assert_eq!(ws.scene_selection(), [body]);
        assert!(ws.boolean_ghosts().is_empty() && ws.shown_doc().bodies.len() == 2, "no ghost over the body that stays");
        mirror(&mut ws).plane = None;
        draw(&mut ws);
        assert!(!ws.has_live_preview());
        assert_eq!(ws.scene_selection(), [body], "with a half missing too");
        ws.tool = Tool::Idle;
        assert_eq!(ws.mirror_shows_picked(), None);
    }

    #[test]
    fn mirrored_faces_light_up_where_they_are_on_the_original() {
        let mut ws = plate();
        let (body, made) = (ws.session.doc.bodies[0].id, ws.session.doc.planes[0].id);
        let kernel = ws.session.kernel.clone();
        let shape = ws.session.doc.bodies[0].shape.clone();
        let face = (0..kernel.face_count(&shape).unwrap()).find(|f| kernel.face_plane(&shape, *f).unwrap().is_none()).unwrap();
        let hole = Pick::Face { body, face };
        ws.session.selection = vec![hole];
        ws.start_tool(ToolKind::Mirror);
        draw(&mut ws);
        assert_eq!(ws.scene_selection(), [hole], "no plane yet");
        assert!(fills(&ws, blue()).is_empty(), "lit once");
        mirror(&mut ws).plane = Some((MirrorPlane::Plane(made), DVec3::ZERO));
        draw(&mut ws);
        assert!(ws.has_live_preview());
        let around =
            |tris: &[[DVec3; 3]]| tris.iter().flatten().all(|p| (p.truncate().distance(glam::DVec2::new(15.0, 10.0)) - 6.0).abs() < 1e-3);
        let mut alphas = Vec::new();
        for keep in [true, false] {
            mirror(&mut ws).keep = keep;
            ws.preview = None;
            draw(&mut ws);
            assert!(ws.has_live_preview());
            assert_eq!(ws.mirror_shows_picked(), Some(vec![]), "its number may be another face's on the preview");
            let lit = fills(&ws, blue());
            assert!(lit.len() == 1 && !lit[0].1.is_empty() && around(&lit[0].1), "Keep Original {keep}: {lit:?}");
            alphas.push(lit[0].0);
        }
        assert!(alphas[1] < alphas[0], "fainter where it leaves: {alphas:?}");
        // A saved step's fields: with its plane edited the faces are unlit, or grey where they leave, and with its picks
        // edited the plane is unlit.
        let was = Box::new(mirror(&mut ws).clone());
        for (keep, field) in [true, false].into_iter().flat_map(|k| [(k, MirrorField::Items), (k, MirrorField::Plane)]) {
            let t = mirror(&mut ws);
            (t.keep, t.field, t.edit) = (keep, Some(field), Some(was.clone()));
            ws.preview = None;
            draw(&mut ws);
            assert!(ws.has_live_preview());
            let plane = field == MirrorField::Plane;
            assert_eq!(fills(&ws, blue()).is_empty(), plane, "{keep} {field:?}");
            assert_eq!(fills(&ws, SceneColors::default().body).is_empty(), keep || !plane, "{keep} {field:?}");
            assert_eq!(fills(&ws, SPLIT_PICKED).is_empty(), !plane, "{keep} {field:?}: the plane");
        }
    }

    #[test]
    fn without_keep_original_the_body_stays_see_through() {
        let mut ws = mirroring(block);
        let body = ws.session.doc.bodies[0].id;
        mirror(&mut ws).keep = false;
        ws.preview = None;
        draw(&mut ws);
        let was = Workspace::before_id(body);
        let shown = ws.shown_doc();
        let xs = |id| shown.body(id).unwrap().mesh.positions.iter().map(|p| p[0]).collect::<Vec<_>>();
        assert!(xs(was).iter().all(|x| *x > 4.9), "where it was");
        assert!(xs(body).iter().all(|x| *x < -4.9), "mirrored");
        assert_eq!(ws.boolean_ghosts(), [(was, blue())]);
        assert_eq!(ws.mirror_shows_picked(), Some(vec![]));
        assert!(ws.pick_doc().body(was).is_none(), "clicks see the original itself");
        drop(shown);
        ws.preview = None;
        assert!(ws.shown_doc().body(was).is_none(), "nothing has moved yet");
        assert_eq!(ws.boolean_ghosts(), []);
        assert_eq!(ws.scene_selection(), [Pick::Body { body }]);
    }

    #[test]
    fn keep_original_turned_off_moves_the_body() {
        let mut ws = mirroring(block);
        assert_eq!(ws.shown_doc().bodies.len(), 2);
        let body = ws.session.doc.bodies[0].id;
        let moved = |d: &shapecraft_doc::Document| d.body(body).unwrap().mesh.positions.iter().all(|p| p[0] < -4.9);
        ws.ui_action(UiAction::ToolOption);
        draw(&mut ws);
        assert!(moved(&ws.shown_doc()) && !moved(&ws.session.doc), "only the preview");
        ws.press_done();
        assert_eq!((ws.session.doc.bodies.len(), steps(&ws)), (1, ["Sketch 01", "Extrude 01", "Mirror 01"].map(String::from).to_vec()));
        assert!(moved(&ws.session.doc));
    }

    #[test]
    fn the_result_is_drawn_grey() {
        for keep in [true, false] {
            let mut ws = mirroring(block);
            let body = ws.session.doc.bodies[0].id;
            mirror(&mut ws).keep = keep;
            ws.preview = None;
            draw(&mut ws);
            let made = if keep { ws.shown_doc().bodies.iter().map(|b| b.id).find(|b| *b != body).unwrap() } else { body };
            assert_eq!(ws.split_tints(), [(made, SceneColors::default().body)], "Keep Original {keep}");
        }
    }

    #[test]
    fn the_plane_is_purple() {
        let mut ws = ready(&[
            ("offset_plane", json!({ "from": "yz", "distance": -30 })),
            ("sketch", json!({ "plane": "xy" })),
            ("line", json!({ "a": [30, 0], "b": [30, 20] })),
        ]);
        let made = ws.session.doc.planes[0].id;
        let wall = wall(&ws);
        let Pick::Face { body, face } = wall else { panic!("{wall:?}") };
        let at = ws.session.kernel.face_plane(&ws.session.doc.bodies[0].shape, face).unwrap().unwrap();
        let line = Pick::SketchEntity { sketch: ws.session.doc.sketches[1].id, entity: 0 };
        let line = MirrorPlane::of(&ws.session, line).unwrap();
        // On its own, then with a body to mirror and the copy up.
        for picks in [vec![], vec![Pick::Body { body }]] {
            ws.tool = Tool::Idle;
            ws.session.selection = picks;
            ws.start_tool(ToolKind::Mirror);
            let mut lit = |plane| {
                mirror(&mut ws).plane = Some((plane, DVec3::ZERO));
                ws.preview = None;
                draw(&mut ws);
                assert_eq!(ws.has_live_preview(), !mirror(&mut ws).picks.is_empty());
                let lines = |o| match o {
                    Overlay::Line { a, b, color, .. } if color == SPLIT_PICKED => Some((a, b)),
                    _ => None,
                };
                let fills = fills(&ws, SPLIT_PICKED);
                // A construction plane is large: what is behind it stays easy to see.
                let through = matches!(plane, MirrorPlane::Plane(_));
                assert!(fills.iter().all(|f| if through { f.0 < 128 } else { f.0 == SPLIT_PICKED.3 }), "{fills:?}");
                (
                    fills.into_iter().flat_map(|f| f.1).flatten().collect::<Vec<_>>(),
                    ws.overlays().into_iter().filter_map(lines).collect::<Vec<_>>(),
                )
            };
            let (points, _) = lit(MirrorPlane::Face { body, face });
            assert!(!points.is_empty() && points.iter().all(|p| (*p - at.origin).dot(at.normal).abs() < 1e-3), "{points:?}");
            let (points, _) = lit(MirrorPlane::Plane(made));
            assert!(points.len() == 6 && points.iter().all(|p| (p.x + 30.0).abs() < 1e-9), "{points:?}");
            assert_eq!(lit(line), (vec![], vec![(DVec3::X * 30.0, DVec3::new(30.0, 20.0, 0.0))]));
            assert_eq!(lit(MirrorPlane::World(0)), (vec![], vec![]), "its square is");
        }
    }

    /// Selected before the tool, it isn't drawn in the picks' blue.
    #[test]
    fn a_plane_picked_first_is_purple_and_goes_when_hidden() {
        let mut ws = ready(&[("offset_plane", json!({ "from": "yz", "distance": -30 }))]);
        let plane = ws.session.doc.planes[0].id;
        ws.session.selection = vec![Pick::Plane { plane }];
        ws.start_tool(ToolKind::Mirror);
        draw(&mut ws);
        assert_eq!((ws.scene_selection(), fills(&ws, SPLIT_PICKED).len()), (vec![], 1));
        ws.run("show_hide", json!({ "items": [plane.0] })).unwrap();
        draw(&mut ws);
        assert!(fills(&ws, SPLIT_PICKED).is_empty());
    }

    /// First clicks that pick nothing: beside the model while the mirror is refused, and on the copy.
    #[test]
    fn a_double_click_goes_back_to_the_plane_its_first_click_found() {
        let copy = |ws: &mut Workspace| click(ws, DVec3::new(10.0, 5.0, -3.0));
        let firsts: [(fn(&Workspace) -> Pick, fn(&mut Workspace)); 2] = [(wall, click_empty), (block, copy)];
        for (pick, first) in firsts {
            let mut ws = mirroring(pick);
            ws.click_at(ws.mirror_tile_spot(2).unwrap(), false);
            draw(&mut ws);
            first(&mut ws);
            assert_eq!(plane(&mut ws), Some(MirrorPlane::World(2)));
            assert!(ws.double_click(ws.to_screen(TOP).unwrap()));
            assert_eq!((mirror(&mut ws).selection(), plane(&mut ws)), (vec![block(&ws)], Some(MirrorPlane::World(2))));
        }
    }

    #[test]
    fn a_badge_clicked_earlier_does_not_stop_a_double_click() {
        let mut ws = ready(&[]);
        ws.session.selection = vec![face_at(&ws, TOP), face_at(&ws, FRONT)];
        ws.start_tool(ToolKind::Mirror);
        ws.click_at(ws.mirror_tile_spot(0).unwrap(), false);
        ws.click_at(ws.mirror_badges()[0].1, false);
        draw(&mut ws);
        assert!(ws.preview_failed(), "the front alone");
        click_empty(&mut ws);
        assert!(ws.double_click(ws.to_screen(TOP).unwrap()));
        let body = block(&ws);
        assert_eq!(mirror(&mut ws).selection(), [body]);
    }

    /// With a half missing and with both, a white capsule on each thing to mirror, ringed blue, and on the plane, ringed purple.
    #[test]
    fn every_pick_shows_its_badge() {
        let mut ws = ready(&[]);
        ws.session.selection = vec![face_at(&ws, TOP), face_at(&ws, FRONT)];
        ws.start_tool(ToolKind::Mirror);
        for planes in [0, 1] {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0)));
            let input = egui::RawInput { screen_rect, time: Some(ws.now), ..Default::default() };
            let mut out = egui::Context::default().run_ui(input, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
            // Each capsule is followed by its ring.
            let drawn = out.shapes.windows(2).filter_map(|s| match (&s[0].shape, &s[1].shape) {
                (egui::Shape::Rect(r), egui::Shape::Rect(ring)) if r.fill == egui::Color32::WHITE && r.rect.size() == vec2(34.0, 24.0) => {
                    Some((ring.stroke.color, r.rect.center()))
                }
                _ => None,
            });
            let (drawn, badges) = (drawn.collect::<Vec<_>>(), ws.mirror_badges());
            assert_eq!((drawn.len(), badges.len()), (2 + planes, 2 + planes));
            for ((ring, at), (pick, want)) in drawn.into_iter().zip(badges) {
                let color = crate::theme::c(if pick.is_some() { 0x1f9bff } else { 0xa162f8 });
                assert!(ring == color && at.distance(want) < 0.1, "{pick:?}: {ring:?} at {at:?}, not {want:?}");
            }
            ws.click_at(ws.mirror_tile_spot(0).unwrap(), false);
        }
    }

    #[test]
    fn isolating_another_body_hides_the_ghost_too() {
        let mut ws = ready(&second());
        let (first, other) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        ws.session.selection = vec![block(&ws)];
        ws.start_tool(ToolKind::Mirror);
        mirror(&mut ws).plane = Some((MirrorPlane::World(0), DVec3::ZERO));
        mirror(&mut ws).keep = false;
        draw(&mut ws);
        let seen = |ws: &Workspace| {
            let shown = ws.shown_doc();
            shown.bodies.iter().filter(|b| shown.item_shown(b.id)).map(|b| b.id).collect::<Vec<_>>()
        };
        assert_eq!(seen(&ws), [first, other, Workspace::before_id(first)]);
        ws.isolate(vec![other]);
        assert_eq!(seen(&ws), [other]);
    }

    /// The model's own body keeps its painted faces while it stays; the result and the ghost show without paint.
    #[test]
    fn painted_faces_are_grey_in_the_result() {
        for keep in [true, false] {
            let mut ws = ready(&[]);
            let paint = vec![(0, [1.0, 0.0, 0.0])];
            ws.session.doc.bodies[0].face_colors = paint.clone();
            ws.session.selection = vec![block(&ws)];
            ws.start_tool(ToolKind::Mirror);
            mirror(&mut ws).plane = Some((MirrorPlane::World(0), DVec3::ZERO));
            mirror(&mut ws).keep = keep;
            draw(&mut ws);
            assert!(ws.has_live_preview());
            let shown: Vec<_> = ws.shown_doc().bodies.iter().map(|b| b.face_colors.clone()).collect();
            assert_eq!(shown, [if keep { paint.clone() } else { vec![] }, vec![]], "Keep Original {keep}");
            assert_eq!(ws.session.doc.bodies[0].face_colors, paint);
        }
    }

    #[test]
    fn a_refused_mirror_without_keep_original_shows_only_its_picks() {
        let mut ws = mirroring(wall);
        mirror(&mut ws).keep = false;
        ws.preview = None;
        draw(&mut ws);
        assert!(ws.preview_failed());
        assert_eq!(ws.shown_doc().bodies.len(), 1);
        assert_eq!((ws.boolean_ghosts(), ws.split_tints()), (vec![], vec![]));
        assert_eq!(ws.scene_selection(), [wall(&ws)]);
    }
}
