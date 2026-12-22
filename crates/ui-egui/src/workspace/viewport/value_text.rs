//! The open value field's text: the caret and selection in it, the keys that edit it, and the pointer over it.

use egui::{Key, Modifiers, Pos2, Sense, Ui};

use super::paint;
use crate::workspace::{VarCreate, Workspace};

/// Longest text a value field takes.
const MAX_LEN: usize = 256;

/// The caret and the other end of the selection, counted in characters. `text` is what they were placed in: a value
/// put in the field some other way starts with the caret after it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Caret {
    text: String,
    anchor: usize,
    head: usize,
}

/// Where character `i` of `text` starts, in bytes.
fn byte(text: &str, i: usize) -> usize {
    text.char_indices().nth(i).map_or(text.len(), |(b, _)| b)
}

/// What a double-click at `i` selects: the whole of a plain number, else the number or name there.
fn word_at(text: &str, i: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    if text.trim().parse::<f64>().is_ok() {
        return (0, chars.len());
    }
    let word = |c: &char| c.is_alphanumeric() || matches!(c, '.' | ',' | '_');
    let i = i.min(chars.len());
    let lo = i - chars[..i].iter().rev().take_while(|c| word(c)).count();
    let hi = i + chars[i..].iter().take_while(|c| word(c)).count();
    if lo == hi { (i, (i + 1).min(chars.len())) } else { (lo, hi) }
}

impl Workspace {
    /// The open field's selection as (anchor, caret), in characters.
    pub(in crate::workspace) fn field_caret(&self) -> (usize, usize) {
        let text = self.numeric.as_deref().unwrap_or("");
        let end = text.chars().count();
        match &self.numeric_caret {
            _ if self.numeric_fresh => (0, end),
            Some(c) if c.text == text => (c.anchor.min(end), c.head.min(end)),
            _ => (end, end),
        }
    }

    fn set_field_caret(&mut self, anchor: usize, head: usize) {
        self.numeric_fresh = false;
        self.numeric_caret = self.numeric.clone().map(|text| Caret { text, anchor, head });
    }

    /// Puts `with` in at the caret, in place of what is selected. Text too long for the field is left out.
    pub(in crate::workspace) fn type_at_caret(&mut self, with: &str) {
        let (a, b) = self.field_caret();
        let (lo, hi) = (a.min(b), a.max(b));
        let mut text = self.numeric.take().unwrap_or_default();
        let range = byte(&text, lo)..byte(&text, hi);
        let mut at = lo;
        if text.len() - range.len() + with.len() <= MAX_LEN {
            text.replace_range(range, with);
            at += with.chars().count();
        } else {
            at = hi;
        }
        self.numeric = Some(text);
        self.set_field_caret(at, at);
        self.numeric_error = None;
    }

    /// The selected part of the open field's text.
    pub(in crate::workspace) fn field_selected(&self) -> String {
        let (a, b) = self.field_caret();
        self.numeric.as_deref().unwrap_or("").chars().skip(a.min(b)).take(a.abs_diff(b)).collect()
    }

    /// The keys that edit the open value field. Whether `key` was one.
    pub(in crate::workspace) fn field_key(&mut self, key: Key, m: Modifiers) -> bool {
        let Some(text) = self.numeric.clone() else { return false };
        let (anchor, head) = self.field_caret();
        let (lo, hi, end) = (anchor.min(head), anchor.max(head), text.chars().count());
        let by_word = m.alt || m.ctrl && !m.mac_cmd;
        let left = if by_word { word_at(&text, head.saturating_sub(1)).0.min(head.saturating_sub(1)) } else { head.saturating_sub(1) };
        let right = if by_word { word_at(&text, head).1.max(head + 1).min(end) } else { (head + 1).min(end) };
        let to = match key {
            Key::A if m.command && !m.shift && !m.alt => {
                self.set_field_caret(0, end);
                return true;
            }
            // A field emptied with something selected stays open; one emptied key by key closes, except a dimension's.
            Key::Backspace | Key::Delete if lo != hi => {
                self.type_at_caret("");
                return true;
            }
            Key::Backspace if text.is_empty() => {
                if self.dim_edit.is_none() {
                    self.numeric = None;
                }
                return true;
            }
            Key::Backspace | Key::Delete => {
                let (from, to) = if key == Key::Backspace { (head.saturating_sub(1), head) } else { (head, (head + 1).min(end)) };
                self.set_field_caret(from, to);
                self.type_at_caret("");
                if self.numeric.as_deref() == Some("") {
                    self.numeric = None;
                }
                return true;
            }
            Key::Home | Key::ArrowUp => 0,
            Key::End | Key::ArrowDown => end,
            Key::ArrowLeft if m.mac_cmd => 0,
            Key::ArrowRight if m.mac_cmd => end,
            Key::ArrowLeft if !m.shift && lo != hi => lo,
            Key::ArrowRight if !m.shift && lo != hi => hi,
            Key::ArrowLeft => left,
            Key::ArrowRight => right,
            _ => return false,
        };
        self.set_field_caret(if m.shift { anchor } else { to }, to);
        true
    }

    /// The pointer over the open value field, which lies on top of the model, the pills and the handles: a press puts
    /// the caret there, a drag selects, a double-click takes the word. Its buttons work here too. Returns the field's
    /// response while the pointer is its own.
    pub(super) fn field_pointer(&mut self, ui: &Ui) -> Option<egui::Response> {
        if self.numeric.is_none() {
            self.numeric_caret = None;
            return None;
        }
        let rect = paint::field_rect(ui.ctx())?.intersect(self.view_rect);
        let resp = ui.interact(rect, ui.scope_id().with("value-field"), Sense::click_and_drag());
        if !resp.hovered() && !resp.is_pointer_button_down_on() && !resp.clicked() {
            return None;
        }
        let Some(at) = ui.input(|i| i.pointer.interact_pos()) else { return Some(resp) };
        let (pressed, down, shift) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers.shift));
        let button = |r: Option<egui::Rect>| r.is_some_and(|r| r.contains(at));
        let on_button = button(paint::var_button_rect(ui.ctx())) || button(paint::var_create_rect(ui.ctx()));
        let text = paint::field_text_at(ui.ctx());
        let over_text = text.as_ref().is_some_and(|(area, ..)| area.contains(at)) && !on_button;
        if over_text {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        if let Some((_, from, galley)) = text {
            let i = galley.cursor_from_pos(at - from).index.0;
            if pressed && resp.is_pointer_button_down_on() {
                self.field_press = over_text;
                if over_text {
                    let anchor = if shift { self.field_caret().0 } else { i };
                    self.set_field_caret(anchor, i);
                }
            } else if self.field_press && down && resp.dragged_by(egui::PointerButton::Primary) {
                self.set_field_caret(self.field_caret().0, i);
            } else if self.field_press && (resp.double_clicked() || resp.triple_clicked()) {
                let shown = self.numeric.clone().unwrap_or_default();
                let (lo, hi) = if resp.triple_clicked() { (0, shown.chars().count()) } else { word_at(&shown, i) };
                self.set_field_caret(lo, hi);
            }
        }
        if resp.clicked() {
            self.field_click(ui, at);
        }
        Some(resp)
    }

    /// The insert-variable button lists the project's variables (#11); the callout's Create makes the one it didn't
    /// know (#12). By hand a tap also brings the numpad beside the field (#84).
    fn field_click(&mut self, ui: &Ui, at: Pos2) {
        if let Some(r) = paint::var_button_rect(ui.ctx()).filter(|r| r.contains(at)) {
            self.var_menu = if self.var_menu.is_some() { None } else { Some(r.right_center()) };
            self.popup_opened_at = self.now;
            return;
        }
        let doc = &self.session.doc;
        let kind = self.typed_kind();
        if let Some(r) = paint::var_create_rect(ui.ctx()).filter(|r| r.contains(at))
            && let Some(name) =
                self.numeric.as_deref().and_then(|t| shapecraft_doc::expr::missing_variable(t, &doc.variables, kind, doc.units.scale()))
        {
            self.var_create = Some(VarCreate { name, value: String::new(), kind, at: r.left_bottom(), error: None, focused: false });
            self.popup_opened_at = self.now;
            return;
        }
        if self.by_hand() {
            self.numpad_at = Some(at);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::sync::Arc;

    use egui::{Context, Event, Key, Modifiers, Pos2, Rect, pos2, vec2};
    use glam::DVec3;
    use serde_json::json;
    use shapecraft_doc::Pick;

    use super::word_at;
    use crate::workspace::tools::Tool;
    use crate::workspace::viewport::paint::{field_rect, field_text_at, value_pills};
    use crate::workspace::{Section, ToolKind, Workspace};

    fn frame(ctx: &Context, ws: &mut Workspace, events: Vec<Event>) {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0)));
        let time = Some(ctx.input(|i| i.time) + 0.02);
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, time, events, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    /// Long enough for the next click to start afresh instead of making a double-click.
    fn settle(ctx: &Context, ws: &mut Workspace) {
        for _ in 0..40 {
            frame(ctx, ws, Vec::new());
        }
        ws.anim = None;
    }

    fn press(ctx: &Context, ws: &mut Workspace, at: Pos2) {
        for pressed in [true, false] {
            let (button, modifiers) = (egui::PointerButton::Primary, Modifiers::NONE);
            frame(ctx, ws, vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button, pressed, modifiers }]);
        }
    }

    fn click(ctx: &Context, ws: &mut Workspace, at: Pos2) {
        settle(ctx, ws);
        frame(ctx, ws, vec![Event::PointerMoved(at)]);
        press(ctx, ws, at);
        frame(ctx, ws, Vec::new());
    }

    fn drag(ctx: &Context, ws: &mut Workspace, from: Pos2, to: Pos2) {
        settle(ctx, ws);
        let (button, modifiers) = (egui::PointerButton::Primary, Modifiers::NONE);
        frame(ctx, ws, vec![Event::PointerMoved(from)]);
        frame(ctx, ws, vec![Event::PointerButton { pos: from, button, pressed: true, modifiers }]);
        for k in 1..=6 {
            frame(ctx, ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 6.0))]);
        }
        frame(ctx, ws, vec![Event::PointerButton { pos: to, button, pressed: false, modifiers }]);
        frame(ctx, ws, Vec::new());
    }

    fn write(ctx: &Context, ws: &mut Workspace, text: &str) {
        frame(ctx, ws, vec![Event::Text(text.into())]);
    }

    fn key(ctx: &Context, ws: &mut Workspace, key: Key, modifiers: Modifiers) {
        frame(ctx, ws, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
    }

    /// A 20 mm block, seen at an angle.
    fn block() -> (Context, Workspace) {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Value field");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for (id, params) in [
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [-10, -10], "opposite": [10, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 20 })),
        ] {
            ws.session.execute(id, &params).unwrap();
        }
        ws.session.active_sketch = None;
        ws.session.selection.clear();
        let ctx = Context::default();
        settle(&ctx, &mut ws);
        (ws.camera.target, ws.camera.distance) = (DVec3::new(0.0, 0.0, 14.0), 80.0);
        (ws.camera.yaw, ws.camera.pitch) = (30f64.to_radians(), 30f64.to_radians());
        settle(&ctx, &mut ws);
        (ctx, ws)
    }

    /// The way out of the side that faces the viewer most.
    fn side(ws: &Workspace) -> DVec3 {
        let facing = |d: &DVec3| d.dot(ws.camera.back());
        [DVec3::X, DVec3::Y, -DVec3::X, -DVec3::Y].into_iter().max_by(|a, b| facing(a).total_cmp(&facing(b))).unwrap()
    }

    /// The block's top, or that side's edge of it.
    fn top(ws: &Workspace, edge: bool) -> Pick {
        let at = DVec3::Z * 20.0 + if edge { side(ws) * 10.0 } else { DVec3::ZERO };
        let pick = ws.pick_at(ws.to_screen(at).unwrap()).unwrap().0;
        assert_eq!(matches!(pick, Pick::Edge { .. }), edge, "{pick:?}");
        pick
    }

    /// Offset Face on that side, by a click there.
    fn offsetting() -> (Context, Workspace) {
        let (ctx, mut ws) = block();
        ws.start_tool(ToolKind::OffsetFace);
        settle(&ctx, &mut ws);
        let at = ws.to_screen(side(&ws) * 10.0 + DVec3::Z * 10.0).unwrap();
        click(&ctx, &mut ws, at);
        settle(&ctx, &mut ws);
        assert!(matches!(&ws.tool, Tool::OffsetFace(t) if t.thickness.is_some()), "{:?}", ws.tool);
        (ctx, ws)
    }

    fn pill(ctx: &Context) -> (Pos2, String) {
        let (r, text) = value_pills(ctx).into_iter().next().unwrap();
        (r.center(), text)
    }

    fn kind_pill(ctx: &Context, ws: &mut Workspace) -> Rect {
        let mut at = Rect::NOTHING;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| {
            ws.ui(ui, None);
            at = ui.ctx().data(|d| d.get_temp(ui.scope_id().with("offset-kind-pill"))).unwrap_or(at);
        });
        out.textures_delta.clear();
        at
    }

    /// Whether a label starting with `text` is on screen.
    fn drawn(ctx: &Context, ws: &mut Workspace, text: &str) -> bool {
        fn has(shape: &egui::Shape, text: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text().starts_with(text),
                egui::Shape::Vec(v) => v.iter().any(|s| has(s, text)),
                _ => false,
            }
        }
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        out.shapes.iter().any(|s| has(&s.shape, text))
    }

    /// The model's size along the face's axis is what Total shows.
    fn extent(ws: &Workspace) -> f64 {
        let (min, max) = ws.session.doc.bounds().unwrap();
        (max - min).max_element()
    }

    /// Where character `i` of the open field starts on screen.
    fn spot(ctx: &Context, i: usize) -> Pos2 {
        let (_, from, galley) = field_text_at(ctx).unwrap();
        from + galley.pos_from_cursor(egui::text::CCursor::new(i)).center().to_vec2()
    }

    /// #209: a click in the open field puts the caret there, and an expression goes on from the value.
    #[test]
    fn a_click_in_the_field_puts_the_caret_there() {
        for (at, typed, text, total) in [(2, "+5", "20+5", 25.0), (0, "10+", "10+20", 30.0), (2, "/2+15", "20/2+15", 25.0)] {
            let (ctx, mut ws) = offsetting();
            let (p, shown) = pill(&ctx);
            assert_eq!(shown, "20 mm");
            click(&ctx, &mut ws, p);
            assert_eq!((ws.numeric.as_deref(), ws.field_caret()), (Some("20"), (0, 2)), "the pill opens it, all selected");
            let to = spot(&ctx, at);
            click(&ctx, &mut ws, to);
            assert_eq!((ws.numeric.as_deref(), ws.field_caret()), (Some("20"), (at, at)));
            write(&ctx, &mut ws, typed);
            assert_eq!(ws.numeric.as_deref(), Some(text));
            key(&ctx, &mut ws, Key::Enter, Modifiers::NONE);
            assert!((extent(&ws) - total).abs() < 1e-6, "{text}: {}", extent(&ws));
        }
    }

    /// No click anywhere on the open field reaches the model, a pill or a handle, whichever tool it is for.
    #[test]
    fn every_click_on_the_open_field_is_its_own() {
        for tool in ["offset", "extrude", "fillet", "move", "section", "sketch"] {
            let (ctx, mut ws) = if tool == "offset" { offsetting() } else { block() };
            match tool {
                "extrude" | "move" => {
                    ws.session.selection = vec![top(&ws, false)];
                    ws.start_tool(if tool == "move" { ToolKind::Move } else { ToolKind::Extrude });
                }
                "fillet" => {
                    ws.session.selection = vec![top(&ws, true)];
                    ws.start_tool(ToolKind::Fillet);
                }
                "section" => ws.section = Some(Section::new(DVec3::Z * 10.0, DVec3::Z)),
                "sketch" => {
                    ws.session.execute("sketch", &json!({ "plane": "xy" })).unwrap();
                    ws.session.execute("circle", &json!({ "center": [0, 0], "radius": 8 })).unwrap();
                    let sketch = ws.session.active_sketch.unwrap();
                    ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
                }
                _ => {}
            }
            settle(&ctx, &mut ws);
            match tool {
                "move" => write(&ctx, &mut ws, "5"),
                "sketch" => {
                    let label = ws.entity_dims()[0].label;
                    click(&ctx, &mut ws, label);
                    write(&ctx, &mut ws, "16");
                }
                _ => {
                    let (p, _) = pill(&ctx);
                    click(&ctx, &mut ws, p);
                }
            }
            frame(&ctx, &mut ws, Vec::new());
            let text = ws.numeric.clone();
            assert!(text.is_some(), "{tool}: open");
            let state = |ws: &Workspace| (format!("{:?}", ws.session.selection), std::mem::discriminant(&ws.tool), ws.session.revision);
            let before = state(&ws);
            let field = field_rect(&ctx).unwrap();
            for (x, y) in [(0.03, 0.5), (0.2, 0.2), (0.4, 0.8), (0.5, 0.5), (0.6, 0.3), (0.75, 0.5), (0.97, 0.5)] {
                click(&ctx, &mut ws, field.lerp_inside(vec2(x, y)));
                assert_eq!((ws.numeric.clone(), state(&ws)), (text.clone(), before.clone()), "{tool} at {x}, {y}");
                assert!(ws.distance_menu.is_none() && ws.section.is_none_or(|s| s.editing), "{tool} at {x}, {y}");
            }
        }
    }

    #[test]
    fn a_drag_selects_and_a_double_click_takes_the_word() {
        let (ctx, mut ws) = offsetting();
        let view = (ws.camera.yaw, ws.camera.pitch);
        let (p, _) = pill(&ctx);
        click(&ctx, &mut ws, p);
        write(&ctx, &mut ws, "20+35");
        frame(&ctx, &mut ws, Vec::new());
        let (a, b) = (spot(&ctx, 5), spot(&ctx, 3));
        drag(&ctx, &mut ws, a, b);
        assert_eq!((ws.field_caret(), ws.field_selected().as_str()), ((5, 3), "35"));
        assert_eq!((ws.camera.yaw, ws.camera.pitch), view, "the view stays");
        write(&ctx, &mut ws, "4");
        assert_eq!(ws.numeric.as_deref(), Some("20+4"));
        frame(&ctx, &mut ws, Vec::new());
        let on = spot(&ctx, 1);
        click(&ctx, &mut ws, on);
        press(&ctx, &mut ws, on);
        assert_eq!(ws.field_selected(), "20");
        press(&ctx, &mut ws, on);
        assert_eq!(ws.field_selected(), "20+4", "a third click takes it all");
        assert_eq!(word_at("-5.5", 2), (0, 4));
        assert_eq!(word_at("a_b*2", 1), (0, 3));
        assert_eq!(word_at("", 0), (0, 0));
    }

    /// A quick double-click on a pill leaves the field open with the value selected.
    #[test]
    fn a_double_click_on_a_pill_opens_its_field() {
        for tool in [ToolKind::OffsetFace, ToolKind::Extrude, ToolKind::Fillet] {
            let (ctx, mut ws) = block();
            let pick = top(&ws, tool == ToolKind::Fillet);
            ws.session.selection = vec![pick];
            ws.start_tool(tool);
            settle(&ctx, &mut ws);
            let (p, _) = pill(&ctx);
            let (picked, running) = (ws.session.selection.clone(), std::mem::discriminant(&ws.tool));
            click(&ctx, &mut ws, p);
            press(&ctx, &mut ws, p);
            frame(&ctx, &mut ws, Vec::new());
            assert!(ws.numeric.is_some(), "{tool:?}");
            assert_eq!(Some(ws.field_selected()), ws.numeric, "{tool:?}");
            assert_eq!((ws.session.selection.clone(), std::mem::discriminant(&ws.tool)), (picked, running), "{tool:?}");
        }
    }

    /// #209: the type pill isn't under the open field, where it covered the text and took its clicks.
    #[test]
    fn the_type_pill_keeps_clear_of_the_open_field() {
        let (ctx, mut ws) = offsetting();
        assert!(kind_pill(&ctx, &mut ws).is_positive());
        let (p, _) = pill(&ctx);
        click(&ctx, &mut ws, p);
        let kind = kind_pill(&ctx, &mut ws);
        assert!(!kind.is_positive() || !kind.intersects(field_rect(&ctx).unwrap()), "{kind:?}");
        key(&ctx, &mut ws, Key::Escape, Modifiers::NONE);
        assert!(kind_pill(&ctx, &mut ws).is_positive());
    }

    /// #209: Distance Type ▸ Offset keeps both pills at 0 mm, so a value can be typed or Total picked again.
    #[test]
    fn offset_keeps_its_pills_before_a_pull() {
        let (ctx, mut ws) = offsetting();
        let choose = |ctx: &Context, ws: &mut Workspace, row: f32| {
            let kind = kind_pill(ctx, ws);
            click(ctx, ws, kind.center());
            let at = ws.distance_menu.expect("the type pill opens its menu");
            frame(ctx, ws, Vec::new());
            click(ctx, ws, pos2(at.x + 60.0, at.y + 24.0 * row));
            settle(ctx, ws);
            assert!(ws.distance_menu.is_none());
        };
        choose(&ctx, &mut ws, 0.0);
        assert!(!ws.offset_total);
        assert_eq!(pill(&ctx).1, "0 mm");
        assert!(drawn(&ctx, &mut ws, "Offset ⌄") && !drawn(&ctx, &mut ws, "Total ⌄"));
        choose(&ctx, &mut ws, 1.0);
        assert!(ws.offset_total);
        assert_eq!(pill(&ctx).1, "20 mm");
        choose(&ctx, &mut ws, 0.0);
        let (p, _) = pill(&ctx);
        click(&ctx, &mut ws, p);
        write(&ctx, &mut ws, "100/8");
        key(&ctx, &mut ws, Key::Enter, Modifiers::NONE);
        assert!((extent(&ws) - 32.5).abs() < 1e-6, "{}", extent(&ws));
    }

    /// A slanted pill's bounds reach over the pill beside it, whose clicks are still its own.
    #[test]
    fn slanted_pills_dont_take_each_others_clicks() {
        use super::super::paint::{axis_pill, axis_pill_half_width, clear_value_pills, value_pill_at};
        let ctx = Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            clear_value_pills(ui.ctx(), None);
            let dir = vec2(1.0, 0.8).normalized();
            let half = |text| axis_pill_half_width(ui.painter(), text);
            let value = pos2(200.0, 200.0);
            let kind = value + dir * (half("767.0914 mm") + 5.0 + half("Total ⌄"));
            let r = axis_pill(ui.painter(), value, dir, "767.0914 mm", true);
            axis_pill(ui.painter(), kind, dir, "Total ⌄", false);
            let near = kind - dir * (half("Total ⌄") - 3.0);
            assert!(r.expand(3.0).contains(near), "the bounds overlap: {r:?} {near:?}");
            assert_eq!(value_pill_at(ui.ctx(), near), None);
            for p in [value, value + dir * 34.0, value - dir * 34.0] {
                assert!(value_pill_at(ui.ctx(), p).is_some(), "{p:?}");
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn keys_edit_the_field_and_not_the_model() {
        let (ctx, mut ws) = offsetting();
        let bodies = ws.session.doc.bodies.len();
        let (p, _) = pill(&ctx);
        click(&ctx, &mut ws, p);
        write(&ctx, &mut ws, "123+4");
        key(&ctx, &mut ws, Key::Home, Modifiers::NONE);
        key(&ctx, &mut ws, Key::Delete, Modifiers::NONE);
        assert_eq!((ws.numeric.as_deref(), ws.field_caret()), (Some("23+4"), (0, 0)));
        key(&ctx, &mut ws, Key::ArrowRight, Modifiers::NONE);
        write(&ctx, &mut ws, "9");
        assert_eq!(ws.numeric.as_deref(), Some("293+4"));
        key(&ctx, &mut ws, Key::Backspace, Modifiers::NONE);
        key(&ctx, &mut ws, Key::End, Modifiers::SHIFT);
        assert_eq!(ws.field_selected(), "3+4");
        frame(&ctx, &mut ws, vec![Event::Cut]);
        assert_eq!(ws.numeric.as_deref(), Some("2"));
        frame(&ctx, &mut ws, vec![Event::Paste("0*3\n".into())]);
        assert_eq!(ws.numeric.as_deref(), Some("20*3"));
        key(&ctx, &mut ws, Key::A, Modifiers::COMMAND);
        assert_eq!(ws.field_selected(), "20*3");
        key(&ctx, &mut ws, Key::Delete, Modifiers::NONE);
        assert_eq!((ws.numeric.as_deref(), ws.session.doc.bodies.len()), (Some(""), bodies));
    }

    /// By hand a tap on the field brings the numpad, whose keys go in at the caret.
    #[test]
    fn a_tap_in_the_field_brings_the_numpad() {
        let (ctx, mut ws) = offsetting();
        ws.pen_input = true;
        let (p, _) = pill(&ctx);
        click(&ctx, &mut ws, p);
        ws.pen_input = true;
        ws.numpad_at = None;
        frame(&ctx, &mut ws, Vec::new());
        let to = spot(&ctx, 1);
        click(&ctx, &mut ws, to);
        assert!(ws.numpad_at.is_some() && ws.numpad_open());
        ws.type_numeric('5');
        assert_eq!(ws.numeric.as_deref(), Some("250"));
    }
}
