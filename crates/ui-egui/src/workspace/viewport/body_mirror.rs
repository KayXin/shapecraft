//! 3D Mirror on the canvas: what a click picks.

use egui::Pos2;
use glam::DVec3;
use shapecraft_doc::{Pick, SketchEntity};

use crate::workspace::Workspace;
use crate::workspace::tools::{MirrorPlane, Tool};

impl Workspace {
    /// A click while 3D Mirror runs: an origin square, a construction plane, a straight sketch line or a flat face is
    /// the plane, in place of any other; with nothing to mirror yet, a face picks its body.
    pub(super) fn click_mirror(&mut self, c: Pos2) {
        let Tool::BodyMirror(t) = &self.tool else { return };
        let before = t.request();
        let plane = if let Some(i) = self.mirror_tile_under(c) {
            let middle = self.plane_tiles().get(i).map(|(_, tile)| tile.corners.iter().sum::<DVec3>() / 4.0);
            Some((MirrorPlane::World(i), middle.unwrap_or(DVec3::ZERO)))
        } else {
            match self.pick_at(c) {
                Some((Pick::Face { body, .. }, at)) if t.picks.is_empty() => {
                    if let Tool::BodyMirror(t) = &mut self.tool {
                        t.picks.push((Pick::Body { body }, at));
                        self.session.selection = t.selection();
                    }
                    None
                }
                Some((Pick::Face { body, face }, at)) => self
                    .session
                    .doc
                    .body(body)
                    .and_then(|b| self.session.kernel.face_plane(&b.shape, face).ok().flatten())
                    .map(|_| (MirrorPlane::Face { body, face }, at)),
                Some((Pick::Plane { plane }, at)) => Some((MirrorPlane::Plane(plane), at)),
                Some((Pick::SketchEntity { sketch, entity }, at)) => {
                    self.session.doc.sketch(sketch).and_then(|sk| match sk.entities.get(entity as usize) {
                        Some(SketchEntity::Line { a, b }) => {
                            let (origin, end) = (sk.plane.to_world(*a), sk.plane.to_world(*b));
                            let normal = sk.plane.normal().cross(end - origin).try_normalize()?;
                            Some((MirrorPlane::Line { sketch, entity, origin, normal }, at))
                        }
                        _ => None,
                    })
                }
                _ => None,
            }
        };
        let Tool::BodyMirror(t) = &mut self.tool else { return };
        if plane.is_some() {
            t.plane = plane;
        }
        // A click that changes nothing keeps the preview, and a refusal already said.
        if t.request() != before {
            self.preview = None;
        }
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

    use crate::workspace::toolbar::UiAction;
    use crate::workspace::tools::{BodyMirrorTool, MirrorPlane, Tool};
    use crate::workspace::{ToolKind, Workspace};

    fn draw(ws: &mut Workspace) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))), ..Default::default() };
        let mut out = egui::Context::default().run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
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

    fn click_empty(ws: &mut Workspace) {
        let spots = (0..14).flat_map(|x| (0..9).map(move |y| pos2(x as f32 * 100.0 + 50.0, y as f32 * 100.0 + 50.0)));
        let c = spots.into_iter().find(|c| ws.empty_canvas_at(*c)).unwrap();
        ws.click_at(c, false);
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
        assert!(ws.preview_failed());
        draw(&mut ws);
        assert_eq!(ws.toasts.len(), 1, "said once");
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
        assert_eq!(ws.toasts.len(), 1);
        let edge = ws.to_screen(DVec3::new(15.0, 5.0, 5.0)).unwrap();
        assert!(matches!(ws.pick_at(edge), Some((Pick::Edge { .. }, _))));
        for c in [edge, ws.mirror_tile_spot(0).unwrap(), edge] {
            ws.click_at(c, false);
            draw(&mut ws);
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
        let mut ws = ready(&[("offset_plane", json!({ "plane": "yz", "distance": -30 }))]);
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

    /// The first face clicked picks its body; squares, flat faces, straight sketch lines and planes are the plane, and
    /// none of them makes the step.
    #[test]
    fn clicks_pick_a_body_then_the_plane() {
        let mut ws = ready(&[
            ("offset_plane", json!({ "plane": "yz", "distance": -30 })),
            ("sketch", json!({ "plane": "xy" })),
            ("line", json!({ "a": [30, 0], "b": [30, 20] })),
        ]);
        ws.start_tool(ToolKind::Mirror);
        let top = DVec3::new(10.0, 10.0, 10.0);
        click(&mut ws, top);
        let body = block(&ws);
        let t = mirror(&mut ws);
        assert_eq!((t.selection(), t.plane), (vec![body], None));
        assert_eq!(ws.session.selection, [body]);

        ws.click_at(ws.mirror_tile_spot(0).unwrap(), false);
        assert_eq!(mirror(&mut ws).plane.map(|p| p.0), Some(MirrorPlane::World(0)));
        click(&mut ws, top);
        assert!(matches!(mirror(&mut ws).plane, Some((MirrorPlane::Face { .. }, at)) if at.distance(top) < 0.1));
        click(&mut ws, DVec3::new(30.0, 10.0, 0.0));
        let line = mirror(&mut ws).plane.map(|p| p.0);
        assert!(
            matches!(line, Some(MirrorPlane::Line { origin, normal, .. }) if origin == DVec3::X * 30.0 && normal.x.abs() == 1.0),
            "{line:?}"
        );
        let plane = &ws.session.doc.planes[0];
        let (id, middle) = (plane.id, plane.plane.origin);
        click(&mut ws, middle);
        assert_eq!(mirror(&mut ws).plane.map(|p| p.0), Some(MirrorPlane::Plane(id)));
        assert_eq!(mirror(&mut ws).selection(), [body]);
        assert_eq!(ws.session.doc.bodies.len(), 1);
    }
}
