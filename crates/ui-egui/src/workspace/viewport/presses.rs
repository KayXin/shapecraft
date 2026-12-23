//! Which presses are the view's own: one that lands on a button, a label or a panel over it never draws or picks.

use egui::{Rect, Sense, Ui};

use crate::workspace::{Tool, Workspace};

impl Workspace {
    /// The view's response, or one that does nothing while the pointer is another control's. egui hands a drag that
    /// starts on a button to what lies behind it, so a pen that slid a little on a button drew in the sketch. A mouse
    /// may still pull a handle that lies under a button, but draws nothing from there either.
    pub(super) fn own_presses(&mut self, ui: &Ui, view: &egui::Response) -> egui::Response {
        let over = ui.ctx().viewport(|v| v.hits.click.or(v.hits.drag).is_some_and(|w| w.id != view.id));
        let by_hand = self.pen_input || self.finger_nav || crate::tablet::touch_ui();
        let drawing = self.session.active_sketch.is_some() && !matches!(self.tool, Tool::Idle);
        let (pressed, primary, down) =
            ui.input(|i| (i.pointer.any_pressed(), i.pointer.primary_down() || i.pointer.primary_released(), i.pointer.any_down()));
        // Where the press began settles it until the button is up again. (The middle and right buttons turn the view from
        // over a control too.)
        if pressed {
            self.press_covered.get_or_insert(over && primary && (by_hand || drawing));
        }
        let covered = self.press_covered.unwrap_or(over && by_hand);
        if !down {
            self.press_covered = None;
        }
        if covered { ui.interact(Rect::NOTHING, ui.scope_id().with("viewport-covered"), Sense::hover()) } else { view.clone() }
    }

    /// Fingers are turning, panning or zooming the view: what is being drawn stays aimed at the spot on its plane where
    /// the pen left it, instead of following the glass.
    pub(super) fn hold_aim(&mut self, finger: bool) {
        if !finger {
            self.aim_on_plane = self.cursor.and_then(|c| self.sketch_cursor_raw(c));
        } else if let Some(p) = self.aim_on_plane {
            self.cursor = self.to_screen(p);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::super::in_app::{button, frame, sketch_with};
    use crate::workspace::{Tool, Workspace};
    use egui::{Event, Pos2, pos2, vec2};

    /// A spot on one of the sketch's tools in the left column (a control that takes clicks and no drags).
    fn on_a_tool(ctx: &egui::Context, ws: &mut Workspace) -> Pos2 {
        ws.tool = Tool::Line { first: None, last: None };
        // The panels beside the view settle first.
        for _ in 0..30 {
            super::super::in_app::pass(ctx, ws, 0.1);
        }
        for y in (80..800).step_by(4) {
            let at = pos2(ws.viewport_rect.left() + 34.0, y as f32);
            frame(ctx, ws, vec![Event::PointerMoved(at)]);
            frame(ctx, ws, Vec::new());
            if ctx.viewport(|v| v.hits.click.is_some_and(|w| w.sense.senses_click() && !w.sense.senses_drag())) {
                return at;
            }
        }
        panic!("no button down the left side");
    }

    fn elements(ws: &Workspace) -> usize {
        ws.session.active_sketch.and_then(|s| ws.session.doc.sketch(s)).map_or(0, |s| s.entities.len())
    }

    /// The pencil pressed on a button and slid off it: with the Line tool on, a line used to start behind the button.
    #[test]
    fn a_press_on_a_button_that_slides_off_draws_nothing() {
        let (mut ws, ctx) = sketch_with(&[]);
        ws.pen_input = true;
        let at = on_a_tool(&ctx, &mut ws);
        ws.tool = Tool::Line { first: None, last: None };
        frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
        frame(&ctx, &mut ws, vec![button(at, true)]);
        for k in 1..=12 {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(at + vec2(30.0 * k as f32, 6.0 * k as f32))]);
            assert!(ws.cursor.is_none(), "nothing is aimed at in the view while the button is held");
        }
        frame(&ctx, &mut ws, vec![button(at + vec2(360.0, 72.0), false)]);
        frame(&ctx, &mut ws, Vec::new());
        assert_eq!(elements(&ws), 0, "nothing was drawn");
        assert!(matches!(ws.tool, Tool::Line { last: None, .. }), "no line was started: {:?}", ws.tool);
        // The next stroke, on the sketch, draws as always.
        let (a, b) = (pos2(600.0, 300.0), pos2(820.0, 420.0));
        super::super::in_app::drag(&ctx, &mut ws, a, b);
        assert_eq!(elements(&ws), 1, "a stroke in the view draws");
    }

    /// The gap between two groups of the column isn't the view's either.
    #[test]
    fn a_press_between_two_tool_groups_draws_nothing() {
        let (mut ws, ctx) = sketch_with(&[]);
        crate::tablet::mark_pen_seen();
        ws.pen_input = true;
        let first = on_a_tool(&ctx, &mut ws);
        let control = |ws: &mut Workspace, at: Pos2| {
            frame(&ctx, ws, vec![Event::PointerMoved(at)]);
            frame(&ctx, ws, Vec::new());
            ctx.viewport(|v| v.hits.click.is_some_and(|w| !w.sense.senses_drag() && w.interact_rect.contains(at)))
        };
        let mut gaps = 0;
        for dy in 0..200 {
            let at = first + vec2(0.0, dy as f32 * 3.0);
            ws.tool = Tool::Line { first: None, last: None };
            if control(&mut ws, at) || !control(&mut ws, at - vec2(0.0, 14.0)) || !control(&mut ws, at + vec2(0.0, 14.0)) {
                continue;
            }
            gaps += 1;
            super::super::in_app::tap(&ctx, &mut ws, at);
            assert!(!matches!(ws.tool, Tool::Line { last: Some(_), .. }), "a line began in the gap at {at:?}");
        }
        assert!(gaps > 0, "the column has gaps");
        assert_eq!(elements(&ws), 0);
    }

    /// A line begun with the pencil, then the view moved by finger: the line stays aimed at its spot in the sketch.
    #[test]
    fn a_finger_moving_the_view_leaves_the_unfinished_line_where_it_was() {
        let (mut ws, ctx) = sketch_with(&[]);
        crate::tablet::mark_pen_seen();
        ws.settings.animate_camera = false;
        ws.pen_input = true;
        ws.tool = Tool::Line { first: None, last: None };
        super::super::in_app::tap(&ctx, &mut ws, pos2(600.0, 400.0));
        let pen = pos2(760.0, 470.0);
        frame(&ctx, &mut ws, vec![Event::PointerMoved(pen)]);
        frame(&ctx, &mut ws, Vec::new());
        let aim = ws.sketch_cursor_raw(pen).expect("on the plane");
        let started = format!("{:?}", ws.tool);
        ws.pen_input = false;
        ws.finger_nav = true;
        ws.touch_drag = true;
        let from = pos2(900.0, 600.0);
        frame(&ctx, &mut ws, vec![Event::PointerMoved(from), button(from, true)]);
        for k in 1..=10 {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(from - vec2(9.0 * k as f32, 5.0 * k as f32))]);
        }
        frame(&ctx, &mut ws, vec![button(from - vec2(90.0, 50.0), false)]);
        // Two fingers: a pan and a pinch.
        ws.touch_pan(vec2(60.0, -35.0));
        frame(&ctx, &mut ws, Vec::new());
        let now = ws.cursor.expect("still aimed");
        assert!(now.distance(pen) > 10.0, "the view moved under it ({now:?})");
        let there = ws.to_screen(aim).expect("in view");
        assert!(now.distance(there) < 1.0, "aimed at {now:?}, the spot is at {there:?}");
        assert_eq!(format!("{:?}", ws.tool), started, "no point was added");
        assert_eq!(elements(&ws), 0, "nothing was drawn");
    }

    /// Preferences: a click off everything with no tool on leaves the sketch, once nothing is picked. Off, it stays.
    #[test]
    fn a_click_on_nothing_leaves_the_sketch_only_when_asked_to() {
        for leaves in [false, true] {
            let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [0, 0], "b": [10, 0]}])]);
            ws.settings.sketch_tap_leaves = leaves;
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![crate::workspace::Pick::SketchEntity { sketch, entity: 0 }];
            let empty = [(620.0, 300.0), (560.0, 620.0), (820.0, 330.0), (760.0, 640.0)]
                .map(|(x, y)| pos2(x, y))
                .into_iter()
                .find(|p| ws.empty_canvas_at(*p))
                .unwrap();
            super::super::in_app::tap(&ctx, &mut ws, empty);
            assert!(ws.session.active_sketch.is_some() && ws.session.selection.is_empty(), "the first lets go of the line");
            super::super::in_app::pass(&ctx, &mut ws, 1.0);
            // A tool that is on takes the click itself.
            ws.tool = Tool::Line { first: None, last: None };
            super::super::in_app::tap(&ctx, &mut ws, empty);
            assert!(matches!(ws.tool, Tool::Line { last: Some(_), .. }) && ws.session.active_sketch.is_some(), "{:?}", ws.tool);
            ws.tool = Tool::Idle;
            super::super::in_app::pass(&ctx, &mut ws, 1.0);
            super::super::in_app::tap(&ctx, &mut ws, empty);
            assert_eq!(ws.session.active_sketch.is_none(), leaves);
        }
    }

    /// A pen without a button: held still and let go, it opens the right-click menu, and the point it would have placed
    /// with the Line tool isn't.
    #[test]
    fn a_pen_held_and_let_go_opens_the_menu_and_draws_nothing() {
        use crate::tablet::{NativeTouch, Pointer, PointerPhase, PointerTool};
        let _one = crate::tablet::PEN_HOLD_TEST.lock();
        let (mut ws, ctx) = sketch_with(&[]);
        ws.tool = Tool::Line { first: None, last: None };
        let mut touch = NativeTouch::default();
        let at = pos2(700.0, 400.0);
        let mut run = |ws: &mut Workspace, phase: Option<PointerPhase>| {
            let pen = phase.map(|phase| Pointer { tool: PointerTool::Pen, id: 1, phase, pos: at, button: 0 });
            let mut raw =
                egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))), ..Default::default() };
            touch.input(&mut raw, Some(pen.into_iter().collect()), Some(ws));
            let mut out = ctx.run_ui(raw, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
            touch.after_frame(&ctx, ws.viewport_hot);
        };
        run(&mut ws, Some(PointerPhase::Hover));
        run(&mut ws, Some(PointerPhase::Down));
        run(&mut ws, None);
        std::thread::sleep(std::time::Duration::from_millis(600));
        run(&mut ws, None);
        run(&mut ws, Some(PointerPhase::Up));
        for _ in 0..4 {
            run(&mut ws, None);
        }
        assert!(ws.context_menu.is_some(), "the menu is open");
        assert!(matches!(ws.tool, Tool::Line { last: None, .. }), "no line was started: {:?}", ws.tool);
        assert_eq!(elements(&ws), 0);
        // A quick tap still places the point.
        ws.context_menu = None;
        run(&mut ws, None);
        run(&mut ws, Some(PointerPhase::Down));
        run(&mut ws, Some(PointerPhase::Up));
        run(&mut ws, None);
        assert!(matches!(ws.tool, Tool::Line { last: Some(_), .. }) && ws.context_menu.is_none(), "{:?}", ws.tool);
    }

    /// An iPad's status bar and home bar: every control of a project keeps out of both.
    #[test]
    fn controls_keep_out_of_the_status_bar() {
        crate::tablet::set_on_tablet_for_test(true);
        for size in [vec2(1180.0, 820.0), vec2(820.0, 1180.0)] {
            let (mut ws, _) = sketch_with(&[]);
            let ctx = egui::Context::default();
            for _ in 0..40 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
                    safe_area_insets: Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
                        top: 32.0,
                        right: 0.0,
                        bottom: 20.0,
                        left: 0.0,
                    })),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
                out.textures_delta.clear();
            }
            let high: Vec<_> = ctx.viewport(|v| {
                let w = &v.prev_pass.widgets;
                w.layer_ids()
                    .flat_map(|l| w.get_layer(l).copied().collect::<Vec<_>>())
                    .filter(|w| w.sense.senses_click() && !w.sense.senses_drag() && w.rect.top() < 32.0)
                    .map(|w| (w.id, w.rect))
                    .collect()
            });
            assert!(high.is_empty(), "{size:?}: under the status bar: {high:?}");
        }
        crate::tablet::set_on_tablet_for_test(false);
    }
}
