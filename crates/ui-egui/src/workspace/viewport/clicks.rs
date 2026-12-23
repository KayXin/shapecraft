//! Clicks in the view: the running tool takes them or they select; double-clicks; and the press-drag-release
//! drawing of sketch tools and the sketch line's sideways handle.

use egui::{Pos2, Rect, Ui, pos2};
use glam::{DVec2, DVec3};
use serde_json::json;
use shapecraft_doc::{Pick, SketchEntity, SketchPlane};
use shapecraft_engine::Session;

use super::align_drag::align_to;
use super::dimensions::{DimEdit, DimKind};
use super::handles::SECTION_FLIP;
use super::snap::{ellipse_minor, slot_end, slot_radius};
use crate::workspace::ToolKind;
use crate::workspace::Workspace;
use crate::workspace::tools::{AXES, AlignLive, AxisPick, OffsetPlaneTool, RotateAxisTool, Tool, TurnField, align_from, badge_spot};

/// How long after a click a second one may still make it a double-click, in seconds (egui waits 0.3).
const DOUBLE_CLICK: f64 = 0.35;

/// Whether two axes (a point and a unit direction each) lie on one line.
fn same_line(a: Option<(DVec3, DVec3)>, b: Option<(DVec3, DVec3)>) -> bool {
    let (Some((a, d)), Some((b, e))) = (a, b) else { return false };
    d.cross(e).length() < 1e-9 && (b - a).cross(d).length() < 1e-6
}

impl Workspace {
    pub(super) fn handle_clicks(&mut self, ui: &Ui, resp: &egui::Response) {
        // The Print workspace: clicks pick whole bodies (or the face to lay one on); nothing is edited here.
        if self.printing {
            if self.print_drags(ui, resp) {
                return;
            }
            let Some(c) = self.cursor else { return };
            if resp.secondary_clicked() {
                let under = self.pick_at(c).and_then(|(p, _)| p.body()).filter(|b| !crate::workspace::print::is_plate(*b));
                self.context_menu = Some((c, under.map(|body| Pick::Body { body }), self.now));
            } else if resp.clicked() {
                let shift = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                self.print_click(c, shift);
            }
            return;
        }
        if resp.secondary_clicked()
            && let Some(c) = self.cursor
        {
            // While an opened turn's picks are edited, clicks find the model from before the step; the menu's commands
            // work on the one there is now.
            let under = if self.edited_field().is_some() { None } else { self.pick_at(c).map(|(p, _)| p) };
            self.context_menu = Some((c, under, self.now));
            return;
        }
        // The pen let go after a hold: the menu comes next, and the click before it picks and draws nothing.
        if resp.clicked() && crate::tablet::menu_hold() {
            return;
        }
        if resp.clicked() && self.lock_click(ui.ctx()) {
            self.unlock_dimension();
            return;
        }
        if resp.double_clicked() && self.cursor.is_some_and(|p| self.unlocked_here(ui.ctx(), p)) {
            return;
        }
        // The rest of a double-click on a pill whose field opened clear of it.
        if (resp.double_clicked() || resp.triple_clicked())
            && self.numeric_fresh
            && self.numeric.is_some()
            && self.numpad_at.zip(self.cursor).is_some_and(|(p, c)| p.distance(c) < 6.0)
        {
            return;
        }
        if resp.double_clicked()
            && let Some(c) = self.cursor
            && self.double_click(c)
        {
            return;
        }
        if !resp.clicked() {
            return;
        }
        let Some(c) = self.cursor else { return };
        self.numeric_fresh = false;
        // Thread's size pill, ≡, ↔ and ↕.
        if self.thread_click(ui, c) {
            return;
        }
        // A running tool's badges open their menus.
        if self.badge_click(ui, c) {
            return;
        }
        // A pill of another direction of a linear pattern makes that direction the active one.
        if self.other_direction_pill_click(ui, c) {
            return;
        }
        // A pattern's Quantity pill opens its own field with the count, selected (#6).
        if let Some(qr) = self.pattern_pill(ui, 2)
            && qr.expand(3.0).contains(c)
        {
            self.open_pattern_count();
            self.numpad_at = Some(c);
            return;
        }
        // A tool's value pill ("19 mm", "R 2mm", "45°"): the value field opens with that value, selected, as if
        // it had been typed; the next key replaces it.
        if self.tool.takes_numbers()
            && let Some(text) = super::paint::value_pill_at(ui.ctx(), c)
            && self.take_pattern_count()
        {
            // Back from Quantity to the spacing: the count is kept, the spacing opens.
            if let Some(n) = super::paint::pill_number(&text) {
                self.numeric = Some(n);
                self.numeric_fresh = true;
            }
            self.numpad_at = Some(c);
            return;
        }
        if self.takes_values()
            && let Some(text) = super::paint::value_pill_at(ui.ctx(), c)
        {
            // Extrude has two: the distance and the draft angle.
            self.set_draft_active(text.ends_with('°'));
            if self.numeric.is_none()
                && let Some(n) = super::paint::pill_number(&text)
            {
                self.numeric = Some(n);
                self.numeric_fresh = true;
            }
            self.numpad_at = Some(c);
            return;
        }
        // A pattern's open field takes its value with a click anywhere else, and that's all the click does.
        let on_kind = self.pattern_pill(ui, 0).is_some_and(|r| r.expand(2.0).contains(c));
        if matches!(self.tool, Tool::Pattern(_) | Tool::CircularPattern(_)) && self.numeric.is_some() && !on_kind {
            if self.typed_ok() {
                self.take_pattern_value();
            }
            return;
        }
        // Visualization: a click on a decal picks it (not the body under it); anywhere else lets it go.
        if self.visualizing {
            self.env_settings = false;
            if let Some(d) = self.decal_at(c) {
                self.decal_sel = Some(d);
                self.session.selection.clear();
                return;
            }
            self.decal_sel = None;
        }
        let shift = ui.input(|i| i.modifiers.shift);
        // Section View's reference: an origin plane or a flat face (s11-117).
        if self.section_pick.is_some() {
            let (o, n) = if let Some(i) = self.tile_under(c) {
                (DVec3::ZERO, [DVec3::Z, DVec3::Y, DVec3::X].get(i).copied().unwrap_or(DVec3::Z))
            } else if let Some((body, face)) = self.face_under(c)
                && let Some(fp) = self.session.doc.body(body).and_then(|b| self.session.kernel.face_plane(&b.shape, face).ok().flatten())
            {
                (fp.origin, fp.normal)
            } else {
                return;
            };
            // Keep the half away from the camera: the normal points at the side cut away (s16-021: a top face
            // keeps the whole body, its arrow pointing up).
            let n = if n.dot(self.camera.back()) < 0.0 { -n } else { n };
            self.section_pick = None;
            self.section = Some(crate::workspace::Section::new(o, n));
            return;
        }
        // Editing a section: its flip handle turns it round; anywhere else ends the editing (s16-025).
        if let Some(s) = self.section.filter(|s| s.editing && matches!(self.tool, Tool::Idle)) {
            let flip = self.handle_frame(s.origin(), s.normal).map(|(s0, sdir, _)| s0 + sdir * SECTION_FLIP);
            if let Some(sec) = &mut self.section {
                if flip.is_some_and(|f| f.distance(c) < 11.0) {
                    let at = sec.origin();
                    sec.normal = -sec.normal;
                    sec.center = at;
                    sec.offset = 0.0;
                } else {
                    sec.editing = false;
                }
            }
            return;
        }
        // Measure's point modes pick points on the model (two for a distance, three for an angle), starting over after.
        if self.measuring && matches!(self.tool, Tool::Idle) && self.variant("Measure mode") > 0 {
            // Snapped to a notable point (corner, edge middle, circle center) near the pointer, so a distance is
            // exact (#33); elsewhere on the model as before.
            if let Some(at) = self.snap_point(c) {
                let need = if self.variant("Measure mode") == 1 { 2 } else { 3 };
                if self.measure_points.len() >= need {
                    self.measure_points.clear();
                }
                self.measure_points.push(at);
            }
            return;
        }
        // Offset Face's "Total ⌄" / "Offset ⌄" pill opens the Distance Type menu.
        // On a fillet's face the pill is "Edit Fillet NN": it opens that step in History.
        if let Tool::OffsetFace(t) = &self.tool
            && let Some(f) = &t.fillet
            && let Some(pr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("offset-kind-pill")))
            && pr.contains(c)
        {
            let step = f.step;
            self.open_history_step(step);
            return;
        }
        if matches!(self.tool, Tool::OffsetFace(_))
            && let Some(pr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("offset-kind-pill")))
            && pr.contains(c)
        {
            self.distance_menu = if self.distance_menu.is_some() { None } else { Some(pos2(pr.right() + 10.0, pr.center().y)) };
            self.popup_opened_at = self.now;
            return;
        }
        // Linear Pattern's "Spacing ⌄" / "Total ⌄" pill opens its Distance Type menu.
        if let Some(pr) = self.pattern_pill(ui, 0)
            && pr.expand(2.0).contains(c)
        {
            self.distance_menu = if self.distance_menu.is_some() { None } else { Some(pos2(pr.right() + 10.0, pr.center().y)) };
            self.popup_opened_at = self.now;
            return;
        }
        // The Link badge (Copy lit): unlinked copies keep their own geometry in the History.
        if let Tool::Move(t) = &self.tool
            && t.copy
            && t.faces.is_none()
            && let Some(lr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("move-link-pill")))
            && lr.expand(2.0).contains(c)
        {
            if let Tool::Move(t) = &mut self.tool {
                t.unlinked = !t.unlinked;
            }
            if self.is_live() {
                self.commit_tool();
            }
            return;
        }
        // The Move gizmo's Copy pill.
        if let Tool::Move(t) = &self.tool
            && t.copies()
            && let Some(pr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("move-copy-pill")))
            && pr.expand(3.0).contains(c)
        {
            self.press_move_copy();
            return;
        }
        // Flip on Align's gizmo.
        if let Tool::Move(t) = &self.tool
            && t.align.is_some()
            && let Some(pr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("align-flip")))
            && pr.expand(3.0).contains(c)
        {
            self.flip_align_gizmo();
            return;
        }
        if let Tool::Align { items, from: Some((fb, ff)), to: Some(to), flip, edge, from_at, .. } = &self.tool
            && let Some(pr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("align-flip")))
            && pr.expand(3.0).contains(c)
        {
            let flip = !*flip;
            let edge = *edge;
            let from_at = *from_at;
            let ids: Vec<u64> = items.iter().map(|i| i.0).collect();
            let params = json!({ "from": align_from((*fb, *ff), edge, from_at), "to": to, "items": ids, "flip": flip });
            let (items, from, to) = (items.clone(), Some((*fb, *ff)), Some(to.clone()));
            if self.run_live("align", params, false) {
                self.tool = Tool::Align { items, from, to, flip, edge, chosen: true, from_at, drag: None };
            }
            return;
        }
        // Only while the pills are drawn: their last rects linger once the handle is gone.
        if let Tool::RotateAxis(t) = &self.tool
            && t.foot().is_some()
            && t.copy
            && let Some(lr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("rotaxis-link-pill")))
            && lr.expand(2.0).contains(c)
        {
            if let Tool::RotateAxis(t) = &mut self.tool {
                t.unlinked = !t.unlinked;
            }
            if self.is_live() {
                self.commit_tool();
            }
            return;
        }
        if let Tool::RotateAxis(t) = &self.tool
            && t.foot().is_some()
            && let Some(pr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("rotaxis-copy-pill")))
            && pr.expand(3.0).contains(c)
        {
            if let Tool::RotateAxis(t) = &mut self.tool {
                t.copy = !t.copy;
                let on = t.copy;
                self.copy_note(on);
            }
            if self.is_live() {
                self.commit_tool();
            }
            return;
        }
        if let Tool::Scale(_) = &self.tool
            && let Some(pr) = ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("scale-copy-pill")))
            && pr.expand(3.0).contains(c)
        {
            if let Tool::Scale(t) = &mut self.tool {
                t.copy = !t.copy;
                let on = t.copy;
                self.copy_note(on);
            }
            if self.is_live() {
                self.commit_tool();
            }
            return;
        }
        // A running tool's handle takes a plain click itself: it picks that handle for typing (#18).
        if self.handle_click(ui, c) {
            return;
        }
        // Off Align's gizmo: another target replaces this one (in the same step); other clicks do nothing.
        if let Tool::Move(t) = &self.tool
            && let Some(al) = t.align.as_deref()
        {
            // A click on nothing finishes it, as Done does; a number being typed is only taken.
            if self.empty_canvas_at(c) {
                if !self.take_typed_value() {
                    self.ui_action(crate::workspace::toolbar::UiAction::ToolDone);
                }
                return;
            }
            let al = al.clone();
            let mine = |b: &shapecraft_doc::ItemId| al.items.contains(b);
            let hit = self.pick_at(c).map(|(p, _)| p);
            // The target itself again: it's let go, and another can be picked.
            let same = match hit {
                Some(Pick::Face { body, face }) => align_to(&al.to, "face") == Some((body, face)),
                Some(Pick::Edge { body, edge }) => align_to(&al.to, "edge") == Some((body, edge)),
                Some(Pick::Plane { plane }) => al.to["plane"].as_u64() == Some(plane.0),
                _ => false,
            };
            if same {
                self.drop_align_target(&al);
                return;
            }
            let (face_ok, edge_ok) = match hit {
                None => (self.tile_under(c).is_some(), self.world_axis_under(c).is_some()),
                Some(Pick::Face { body, .. }) if !mine(&body) => (true, false),
                Some(Pick::Plane { .. }) => (true, false),
                Some(Pick::Edge { body, .. }) if !mine(&body) => (false, true),
                _ => return,
            };
            match (al.edge, face_ok, edge_ok) {
                (true, true, _) => self.toast("Edges can only be aligned with other edges or axes."),
                (false, _, true) => self.toast("Faces can only be aligned with other faces or planes."),
                (true, _, true) | (false, true, _) => self.tool = al.tool(),
                _ => {}
            }
            if matches!(self.tool, Tool::Move(_)) {
                return;
            }
        }
        if let Some((r, sketch, entity, index)) = self.link_button()
            && r.contains(c)
        {
            let _ = self.run("disconnect", json!({ "sketch": sketch.0, "points": [[entity, index]] }));
            return;
        }
        if let Some((r, _, el, locked)) = self.lock_button()
            && r.contains(c)
        {
            if locked {
                let _ = self.run("unlock", json!({ "entities": [], "elements": [el] }));
            } else if self.run("constrain", json!({ "kind": "lock", "entities": [], "elements": [el] })).is_some() {
                self.session.selection.clear();
            }
            return;
        }
        // A constraint badge: select it (Delete removes it).
        if let Some((_, sketch, i, _)) = self.constraint_badges().into_iter().find(|b| b.0.contains(c)) {
            self.selected_constraint = Some((sketch, i));
            return;
        }
        self.selected_constraint = None;
        if self.keep_click(ui.ctx(), c) {
            return;
        }
        // A value typed into a dimension and not yet applied: a click anywhere else applies it first (#88).
        self.commit_dim_edit();
        // A polygon's "Type" beside its radius opens the Radius Type menu.
        let painter = egui::Painter::new(ui.ctx().clone(), egui::LayerId::background(), self.view_rect);
        if let Some((sketch, entity)) = self.polygon_type_at(&painter, c) {
            self.badge_menu = Some((crate::workspace::badges::Badge::RadiusType { sketch, entity }, c + egui::vec2(14.0, 0.0)));
            self.popup_opened_at = self.now;
            return;
        }
        // A dimension's value: type a new one. On a touch screen the numpad opens beside it, as a tool's value pill
        // does (#84).
        if let Some(edit) = self.kept_value_at(ui.ctx(), c).or_else(|| self.value_at(ui.ctx(), c)) {
            self.dim_edit = Some(edit);
            self.numeric = Some(String::new());
            self.numpad_at = Some(c);
            return;
        }
        // In a sketch a press holds what is lit (`track_hover`), so that is what the click picks, even if the pointer
        // slipped a little before the button went up.
        let held = self.press_at.filter(|_| self.session.active_sketch.is_some() && matches!(self.tool, Tool::Idle));
        self.click_at(held.unwrap_or(c), shift);
    }

    /// The dimension whose value a click at `cursor` opens. Selection order follows the displayed dimension groups,
    /// after handles and constraint badges.
    pub(super) fn value_at(&self, ctx: &egui::Context, cursor: Pos2) -> Option<DimEdit> {
        use super::paint::{hit_angle, hit_linear, hit_span};

        if self.dimensions_chaining() || !self.view_rect.contains(cursor) {
            return None;
        }
        let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), self.view_rect);
        let text = |value| shapecraft_doc::format_length(value, self.session.doc.units);
        let (driving, driven) = self.driving_dims();
        if !matches!(self.tool, Tool::Text { .. }) {
            if let Some(d) = driving.into_iter().find(|d| self.hit_entity_dim(&painter, d, cursor)) {
                return Some(DimEdit { sketch: d.sketch, entity: d.entity, kind: d.kind, other: None, pair: None });
            }
            if let Some(d) = self.point_dims().into_iter().find(|d| hit_linear(self, &painter, d.linear, &text(d.value), cursor)) {
                return Some(DimEdit {
                    sketch: d.sketch,
                    entity: u32::MAX,
                    kind: DimKind::PointDistance,
                    other: None,
                    pair: Some((d.a, d.b)),
                });
            }
            if let Some(d) = self.offset_dims().into_iter().find(|d| hit_span(self, &painter, d.span, &text(d.value), cursor, false)) {
                return Some(DimEdit { sketch: d.sketch, entity: u32::MAX, kind: DimKind::Offset, other: None, pair: Some(d.pair) });
            }
            if let Some(a) = self.angle_dims().into_iter().find(|a| hit_angle(self, &painter, a, cursor)) {
                return Some(DimEdit { sketch: a.sketch, entity: a.first, kind: DimKind::Angle, other: Some(a.second), pair: None });
            }
        }
        if self.picked_corner().is_some() {
            return None;
        }
        let d = self
            .entity_dims()
            .into_iter()
            .find(|d| (d.kind == DimKind::Sides || !driven.contains(&(d.sketch, d.entity))) && self.hit_entity_dim(&painter, d, cursor))?;
        Some(DimEdit { sketch: d.sketch, entity: d.entity, kind: d.kind, other: None, pair: None })
    }

    /// The ↕ on a selected sketch line, as observed (430–432): at the line's middle, pointing out of its rectangle.
    /// Returns (sketch, line, handle center, the screen direction it pushes, the sketch direction, px per unit).
    pub(in crate::workspace) fn side_handle(&self) -> Option<(shapecraft_doc::ItemId, u32, Pos2, egui::Vec2, DVec2, f64)> {
        if !matches!(self.tool, Tool::Idle) {
            return None;
        }
        let sk = self.session.active_sketch()?;
        let [Pick::SketchEntity { sketch, entity }] = self.session.selection[..] else { return None };
        if sketch != sk.id {
            return None;
        }
        let Some(&SketchEntity::Line { a, b }) = sk.entities.get(entity as usize) else { return None };
        let mid = (a + b) / 2.0;
        let mut n = (b - a).perp().try_normalize()?;
        let world = |p: DVec2| self.to_screen(sk.plane.to_world(p));
        let (m, e) = (world(mid)?, world(mid + n)?);
        let mut ns = e - m;
        let px = ns.length() as f64;
        if px < 1e-6 {
            return None;
        }
        ns /= px as f32;
        // Out of the rectangle; a loose line's arrow goes down the screen.
        let outward =
            match shapecraft_doc::rectangle_loop(&sk.entities, entity).and_then(|lp| shapecraft_doc::rectangle_frame(&sk.entities, lp)) {
                Some(f) => (mid - (f.origin + f.u * f.width / 2.0 + f.v * f.height / 2.0)).dot(n) >= 0.0,
                None => ns.y >= 0.0,
            };
        if !outward {
            n = -n;
            ns = -ns;
        }
        Some((sketch, entity, m + ns * 20.0, ns, n, px))
    }

    /// Dragging a selected line's ↕ moves it sideways; lines meeting its ends stretch with it (a rectangle stays a
    /// rectangle). One step, live while dragging.
    pub(super) fn side_drags(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some((sketch, entity, c, ..)) = self.side_handle()
            && origin.distance(c) < 14.0
            && let Some(sk) = self.session.doc.sketch(sketch)
        {
            self.live_step = None;
            self.held_note = None;
            self.side_drag = Some((sketch, entity, sk.entities.clone(), origin));
            return true;
        }
        let Some((sketch, entity, base, start)) = self.side_drag.clone() else { return false };
        if let (Some((.., ns, n, px)), Some(p)) = (self.side_handle(), ui.input(|i| i.pointer.interact_pos())) {
            let d = (p - start).dot(ns) as f64 / px;
            let constraints = self.session.doc.sketch(sketch).map(|sk| sk.constraints.clone()).unwrap_or_default();
            let edits = self.about_held_center(&base, entity, super::curve_drag::held_side(&base, &constraints, entity, n * d));
            let nothing = d.abs() < 1e-9 || edits.is_empty();
            self.run_live("set_entity", json!({ "sketch": sketch.0, "entities": edits, "keep_sizes": true }), nothing);
            let held = !nothing && self.session.doc.sketch(sketch).is_none_or(|sk| super::curve_drag::unmoved(&base, &sk.entities));
            self.held_note = held.then_some(self.session.revision);
            self.session.selection = vec![Pick::SketchEntity { sketch, entity }];
        }
        if resp.drag_stopped() {
            self.side_drag = None;
        }
        true
    }

    /// Press, drag, release draws with the two-point sketch tools, as observed: the press places the first point
    /// and the release the second (a short drag is just a click).
    pub(super) fn sketch_drags(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        let two_point = matches!(
            self.tool,
            Tool::Line { last: None, .. }
                | Tool::Rectangle { first: None }
                | Tool::Circle { center: None }
                | Tool::Polygon { center: None }
                | Tool::Ellipse { center: None, .. }
        ) || (matches!(self.tool, Tool::PickPlane { .. })
            && matches!(
                self.pending_tool,
                Some(ToolKind::Line | ToolKind::Rectangle | ToolKind::Circle | ToolKind::Polygon | ToolKind::Ellipse)
            ));
        // A drawing tool still waiting for its plane: the press picks the plane and the first point, as a click does.
        if resp.drag_started_by(egui::PointerButton::Primary)
            && two_point
            && !self.touch_drag
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let on_square = self.touch_square_under(origin);
            let now = self.cursor;
            self.cursor = Some(origin);
            self.click_at(origin, false);
            self.cursor = now;
            // A pen that wobbled on a plane square picked the plane; nothing is drawn from there.
            if on_square {
                return true;
            }
            self.sketch_drag = Some(origin);
            self.pen_stroke = PenStroke::start(origin, self.now);
            return true;
        }
        let Some(origin) = self.sketch_drag else { return false };
        // A quick back and forth of the pen switches between a line and an arc.
        if self.pen_input
            && self.settings.pen_arcs
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
            && self.pen_stroke.wiggled(at, self.now)
        {
            self.switch_line_and_arc(origin, at);
        }
        // The pencil's Line on a touch screen: a quick stroke that bends round becomes a circle about where it
        // started, growing with the pen. Preferences ▸ Tablet turns it off.
        if self.pen_input
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
            && self.pen_stroke.push(at, self.now)
            && self.settings.pen_circles
            && let Tool::Line { first: Some(center), last: Some(l) } = self.tool
            && center.distance(l) < 1e-9
        {
            self.tool = Tool::Circle { center: Some(center) };
        }
        if resp.drag_stopped() {
            if self.pen_stroke.arc.is_some() {
                let now = self.cursor;
                self.cursor = ui.input(|i| i.pointer.interact_pos());
                self.finish_pen_arc();
                self.cursor = now;
                self.pen_stroke.clear();
                self.sketch_drag = None;
                return true;
            }
            self.pen_stroke.clear();
            self.sketch_drag = None;
            if let Some(end) = ui.input(|i| i.pointer.interact_pos())
                && (end - origin).length() > 6.0
            {
                let now = self.cursor;
                self.cursor = Some(end);
                self.click_at(end, false);
                self.cursor = now;
                // A dragged line is one segment, not the start of a chain; after a pen circle Line is armed again.
                if let Tool::Line { .. } = self.tool {
                    self.tool = Tool::Line { first: None, last: None };
                } else if self.pen_input && matches!(self.tool, Tool::Circle { center: None }) {
                    self.tool = Tool::Line { first: None, last: None };
                }
            }
        }
        true
    }

    /// A click in the view at `c`: the running tool takes it, or it selects.
    /// Double-clicks, as observed (413–419): on a body's face or edge the whole body is selected (Move/Rotate comes
    /// up); on a finished sketch's curve or region that sketch opens for editing where it is in the history, the
    /// camera staying put, with the curve's chain or the region's outline selected. Elsewhere nothing happens.
    fn double_click(&mut self, c: Pos2) -> bool {
        // A step's picks being picked again: its first click was the pick.
        if self.pick_edit.is_some() {
            return true;
        }
        // An opened Rotate Around Axis step's To Rotate being edited: the second click takes the whole body.
        if let Some(field) = self.edited_field() {
            if field == TurnField::Turned
                && let Some((Pick::Face { body, .. } | Pick::Edge { body, .. }, at)) = self.pick_at(c)
                && let Some(before) = self.card.rotate_before.as_ref()
                && let Tool::RotateAxis(t) = &mut self.tool
            {
                t.take_body(before, body, badge_spot(before, Pick::Body { body }).unwrap_or(at));
                self.card.rotate_wait = None;
                self.preview = None;
            }
            return true;
        }
        // In a sketch, with no tool drawing: on one of its curves a double-click picks the chain it is part of; on a
        // body's face or edge it leaves the sketch (an empty one is dropped) and selects the whole body, as observed.
        if self.session.active_sketch.is_some() && matches!(self.tool, Tool::Idle) && !self.visualizing && self.drawings.is_none() {
            return match self.pick_at(c).map(|(p, _)| p) {
                Some(p @ Pick::SketchEntity { .. }) => {
                    self.session.selection = vec![p];
                    self.select_chains();
                    true
                }
                Some(Pick::Face { body, .. } | Pick::Edge { body, .. }) => {
                    let _ = self.run("exit_sketching", serde_json::json!({}));
                    if self.session.active_sketch.is_some() {
                        return false;
                    }
                    self.session.selection = vec![Pick::Body { body }];
                    self.predict_tool();
                    true
                }
                _ => false,
            };
        }
        // Visualization: a double-click on a face or edge selects its whole body, so a look or a colour (and its
        // opacity) goes onto the object rather than one face.
        if self.visualizing && self.session.active_sketch.is_none() && self.drawings.is_none() && matches!(self.tool, Tool::Idle) {
            return match self.pick_at(c).map(|(p, _)| p) {
                Some(Pick::Face { body, .. } | Pick::Edge { body, .. }) => {
                    self.session.selection = vec![Pick::Body { body }];
                    true
                }
                _ => false,
            };
        }
        if self.session.active_sketch.is_some() || self.visualizing || self.drawings.is_some() {
            return false;
        }
        // Turning bodies, a double-click on a face or edge takes its whole body in place of its faces and edges (or
        // lets go of a body taken whole). Its first click took the face or edge, or tried it as the axis: an axis
        // taken that way is let go again. Brought up by the pick itself, a double-click counts as one click.
        if let Tool::RotateAxis(t) = &self.tool
            && !t.curves
        {
            if self.predicted || t.step.is_some() {
                return true;
            }
            let mut t = t.clone();
            if let Some((p @ (Pick::Face { body, .. } | Pick::Edge { body, .. }), at)) = self.pick_at(c) {
                if t.about == Some(crate::workspace::tools::AxisPick::Topo(p)) && !t.picks.iter().any(|(q, _)| *q == p) {
                    t.let_go_axis();
                }
                t.take_body(&self.session, body, at);
                self.session.selection = t.selection();
                self.tool = Tool::RotateAxis(t);
                self.preview = None;
            }
            return true;
        }
        // A circular or linear pattern not pulled yet (or waiting again, the first click having taken out its last
        // face): the second click takes the whole body in place of the faces, or lets go of a body that was picked.
        let let_go = match &self.tool {
            Tool::CircularPattern(t) if t.turn.is_none() && t.step.is_none() => Some((ToolKind::CircularPattern, t.let_go.clone())),
            Tool::Pattern(t) if !t.pulled() && t.step.is_none() => Some((ToolKind::Pattern, t.let_go.clone())),
            Tool::Await { kind: kind @ (ToolKind::CircularPattern | ToolKind::Pattern), .. } => Some((*kind, Vec::new())),
            _ => None,
        };
        if let Some((kind, mut items)) = let_go
            && let Some((Pick::Face { body, .. } | Pick::Edge { body, .. }, _)) = self.pick_at(c)
        {
            match items.iter().position(|i| *i == body) {
                Some(k) => {
                    items.remove(k);
                }
                None => items.push(body),
            }
            self.session.selection = items.into_iter().map(|body| Pick::Body { body }).collect();
            self.tool = Tool::Idle;
            self.preview = None;
            self.start_tool(kind);
            return true;
        }
        // Only over what the first click started (a predicted tool waiting for a drag), never a tool in use.
        let fresh = matches!(self.tool, Tool::Idle | Tool::OffsetFace(_) | Tool::Fillet(_) | Tool::Move(_) | Tool::Extrude(_));
        if !fresh || self.live_step == Some(self.session.revision) {
            return false;
        }
        match self.pick_at(c).map(|(p, _)| p) {
            Some(Pick::Face { body, .. } | Pick::Edge { body, .. }) => {
                self.tool = Tool::Idle;
                self.session.selection = vec![Pick::Body { body }];
                self.predict_tool();
                true
            }
            Some(Pick::SketchEntity { sketch, entity }) => {
                self.tool = Tool::Idle;
                if !self.open_sketch_in_place(sketch) {
                    return false;
                }
                self.session.selection = vec![Pick::SketchEntity { sketch, entity }];
                self.select_chains();
                true
            }
            Some(Pick::Region { sketch, region }) => {
                self.tool = Tool::Idle;
                let entities = self.session.doc.sketch(sketch).map(|s| s.region_entities(region)).unwrap_or_default();
                if !self.open_sketch_in_place(sketch) {
                    return false;
                }
                self.session.selection = entities.into_iter().map(|entity| Pick::SketchEntity { sketch, entity }).collect();
                true
            }
            _ => false,
        }
    }

    /// Offset Plane from an origin square: at distance 0, the new plane a little bigger than the square. The one it
    /// already runs from stays as it is.
    fn start_offset_from_square(&mut self, square: usize) {
        if matches!(&self.tool, Tool::OffsetPlane(t) if t.square() == Some(square)) {
            return;
        }
        let size = (self.origin_tile_side() * 1.3).clamp(1.0, 1e6);
        if let Some(t) = OffsetPlaneTool::from_square(square, size) {
            self.session.selection.clear();
            self.numeric = None;
            self.remember("offset_plane");
            self.tool = Tool::OffsetPlane(t);
        }
    }

    /// Whether nothing is under `c`: no model, origin square, world axis, plane square or Subtract role badge.
    pub(super) fn empty_canvas_at(&self, c: Pos2) -> bool {
        self.pick_at(c).is_none()
            && self.tile_under(c).is_none()
            && self.world_axis_under(c).is_none()
            && self.mirror_tile_under(c).is_none()
            && self.subtract_badge_at(c).is_none()
    }

    /// The body whose Subtract role badge (at the middle of its box) is under `c`.
    fn subtract_badge_at(&self, c: Pos2) -> Option<shapecraft_doc::ItemId> {
        let Tool::Boolean(t) = &self.tool else { return None };
        if t.op != "subtract" {
            return None;
        }
        t.targets.iter().chain(&t.tools).copied().find(|id| {
            self.session
                .doc
                .body(*id)
                .and_then(|b| shapecraft_engine::cmd::body_box(&self.session, b).ok())
                .and_then(|bb| self.to_screen((bb.min + bb.max) / 2.0))
                .is_some_and(|m| (m.x - c.x).abs() < 16.0 && (m.y - c.y).abs() < 12.0)
        })
    }

    /// A click on empty canvas ends the running tool: as Done does when Done would make something, else as Cancel does.
    /// A number being typed is only taken; the next click ends the tool. Returns whether the click was used.
    fn accept_on_empty_click(&mut self, c: Pos2) -> bool {
        let sketching = self.session.active_sketch.is_some();
        if !sketching && self.tool.keeps_own_empty_click() || !self.empty_canvas_at(c) {
            return false;
        }
        if self.take_typed_value() {
            return true;
        }
        if sketching {
            if self.sketch_done_ready() {
                self.press_sketch_done();
                return true;
            }
            // Asked for in Preferences: with no tool on, the first click off everything lets go of what is picked and
            // the next leaves the sketch.
            if self.settings.sketch_tap_leaves && matches!(self.tool, Tool::Idle) && self.session.selection.is_empty() {
                self.ui_action(crate::workspace::toolbar::UiAction::ExitSketching);
                return true;
            }
        } else if let Tool::OffsetEdge(t) = &self.tool {
            // Offset Edge has its own Done, once pulled.
            if t.distance.abs() > 1e-9 {
                self.commit_tool();
                return true;
            }
        } else {
            let live = self.is_live() && !matches!(self.tool, Tool::Idle);
            if (live || self.picked_modify_tool()) && (live || self.done_ready()) {
                self.press_done();
                return true;
            }
        }
        if self.predicted || !self.tool.empty_click_cancels() {
            return false;
        }
        self.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        self.session.selection.clear();
        true
    }

    /// Puts the number being typed into the running tool, which stays open. Returns whether one was being typed (one
    /// that doesn't work keeps its box open with the reason).
    fn take_typed_value(&mut self) -> bool {
        let Some(text) = self.numeric.clone() else { return false };
        if !matches!(
            self.tool,
            Tool::OffsetPlane(_) | Tool::OffsetEdge(_) | Tool::BodyEdgeOffset(_) | Tool::RotateAxis(_) | Tool::Revolve(_)
        ) {
            return false;
        }
        if !self.typed_ok() {
            return true;
        }
        // A turn applies at once and stays up for more.
        if matches!(self.tool, Tool::RotateAxis(_)) {
            self.commit_tool();
            return true;
        }
        let (length, angle) = (self.eval_typed(&text), self.eval_angle(&text));
        match &mut self.tool {
            Tool::OffsetPlane(t) => t.distance = length.unwrap_or(t.distance),
            Tool::OffsetEdge(t) => t.distance = length.unwrap_or(t.distance),
            Tool::BodyEdgeOffset(t) => t.distance = length.unwrap_or(t.distance),
            Tool::Revolve(t) if t.height_typed => t.height = length.unwrap_or(t.height),
            Tool::Revolve(t) => t.angle = angle.unwrap_or(t.angle),
            _ => {}
        }
        self.numeric = None;
        self.numeric_fresh = false;
        self.preview = None;
        true
    }

    /// Where Rotate Around Axis's cube badges are drawn, one per body, face or edge that turns, in the order picked:
    /// where each was clicked (or the middle of a body's top), staying put while it turns. One over the handle's
    /// starting spot moves 48 px from it toward the axis, clear of the handle's arrows and of the angle and Copy pills
    /// on its far side. (On an opened step it is the handle where the step's angle has it that they keep clear of.)
    pub(in crate::workspace) fn rotate_badges_screen(&self) -> Vec<Pos2> {
        self.rotate_badge_spots().into_iter().flatten().collect()
    }

    /// Each pick's cube badge on screen, by its place in what turns; None for one off screen.
    fn rotate_badge_spots(&self) -> Vec<Option<Pos2>> {
        let Tool::RotateAxis(t) = &self.tool else { return Vec::new() };
        // Hidden while the handle is held, and on an opened step until its To Rotate is edited.
        if t.dragging.is_some() || !t.shows_badges(TurnField::Turned) {
            return Vec::new();
        }
        let turned = if t.step.is_some() { t.angle } else { 0.0 };
        let handle = t.handle_at(turned).and_then(|h| self.to_screen(h));
        let foot = t.foot().and_then(|f| self.to_screen(f));
        const CLEAR: f32 = 48.0;
        t.picks
            .iter()
            .map(|(_, p)| {
                let at = self.to_screen(*p)?;
                let (Some(handle), Some(foot)) = (handle, foot) else { return Some(at) };
                if at.distance(handle) >= CLEAR {
                    return Some(at);
                }
                let inward = (foot - handle).normalized();
                let inward = if inward.is_finite() { inward } else { egui::vec2(-1.0, 0.0) };
                Some(handle + inward * CLEAR)
            })
            .collect()
    }

    /// Rotate Around Axis's badge under `c`: `Some(Some(k))` on pick `k`'s cube
    /// badge, `Some(None)` on the target badge (the axis).
    pub(super) fn rotate_badge_at(&self, c: Pos2) -> Option<Option<usize>> {
        let Tool::RotateAxis(t) = &self.tool else { return None };
        if t.curves || t.dragging.is_some() {
            return None;
        }
        let near = |at: Option<DVec3>| at.and_then(|p| self.to_screen(p)).is_some_and(|b| b.distance(c) <= 18.0);
        if let Some(k) = self.rotate_badge_spots().iter().position(|b| b.is_some_and(|b| b.distance(c) <= 18.0)) {
            return Some(Some(k));
        }
        (t.axis.is_some() && t.shows_badges(TurnField::Axis) && near(t.axis_at)).then_some(None)
    }

    /// Rotate Around Axis takes what is at `c` as the axis: a world axis, or a line, edge, round face or construction
    /// axis, its target badge where it was clicked. False when nothing there can be one. `s` holds the model `hit` is on.
    fn rotate_take_axis(&self, s: &Session, t: &mut RotateAxisTool, c: Pos2, hit: Option<(Pick, DVec3)>) -> bool {
        if let Some(crate::workspace::tools::AxisPick::World(i)) = self.axis_under(c) {
            t.set_world_axis(s, i);
            return true;
        }
        let Some((p, at)) = hit else { return false };
        if !t.set_axis(s, p) {
            return false;
        }
        t.axis_at = Some(at);
        true
    }

    /// A running pattern's pill: its Distance Type (0, linear only) or its Quantity (2). A linear pattern's are the
    /// active direction's.
    fn pattern_pill(&self, ui: &Ui, i: usize) -> Option<Rect> {
        match &self.tool {
            Tool::Pattern(t) => super::paint::pattern_pills(ui.ctx())[t.active.min(2)].and_then(|r| r.get(i).copied()),
            Tool::CircularPattern(_) if i == 2 => ui.ctx().data(|d| d.get_temp::<Rect>(ui.scope_id().with("pattern-count-pill"))),
            _ => None,
        }
    }

    /// A click on a pill of a linear pattern's direction that isn't the active one: what was being typed goes to
    /// the direction it was for, the clicked one becomes active, and the pill does what the active one's does (its
    /// distance or quantity opens in the value field, selected; its Distance Type opens the list).
    fn other_direction_pill_click(&mut self, ui: &Ui, c: Pos2) -> bool {
        let Tool::Pattern(t) = &self.tool else { return false };
        let active = t.active.min(2);
        let pills = super::paint::pattern_pills(ui.ctx());
        let hit = pills.iter().enumerate().filter(|(k, _)| *k != active).find_map(|(k, rects)| {
            let rects = rects.as_ref()?;
            let i = rects.iter().position(|r| r.expand(3.0).contains(c))?;
            Some((k, i, rects[i]))
        });
        let Some((k, i, rect)) = hit else { return false };
        // A value that doesn't work keeps its field open, and the click does nothing else.
        if self.numeric.is_some() && !self.typed_ok() {
            return true;
        }
        self.take_pattern_value();
        let units = self.session.doc.units;
        let Tool::Pattern(t) = &mut self.tool else { return false };
        t.activate(k);
        let distance = t.dirs[k].distance;
        match i {
            0 => {
                self.distance_menu = Some(pos2(rect.right() + 10.0, rect.center().y));
                self.popup_opened_at = self.now;
            }
            1 => {
                self.numeric = super::paint::pill_number(&shapecraft_doc::format_length(distance.abs(), units));
                self.numeric_fresh = self.numeric.is_some();
                self.numpad_at = Some(c);
            }
            _ => {
                self.open_pattern_count();
                self.numpad_at = Some(c);
            }
        }
        self.preview = None;
        true
    }

    /// The running Rotate Around Axis lets go of one pick of what turns. A turn already applied stays as its own step.
    pub(in crate::workspace) fn let_go_turned(&mut self, gone: Pick) {
        let live = self.is_live();
        let Tool::RotateAxis(t) = &mut self.tool else { return };
        let Some(k) = t.picks.iter().position(|(p, _)| *p == gone) else { return };
        if live {
            // After a turn, what turns is read again where it went (faces can be numbered anew), and the pick lets go
            // there: a face by its place among its body's faces while their count is the same, else all that body's
            // faces. Edges aren't picked again after a turn.
            let faces_of = |picks: &[(Pick, DVec3)], b: shapecraft_doc::ItemId| -> Vec<usize> {
                picks.iter().enumerate().filter(|(_, (p, _))| matches!(p, Pick::Face { body, .. } if *body == b)).map(|(i, _)| i).collect()
            };
            let before = match gone {
                Pick::Face { body, .. } => faces_of(&t.picks, body),
                _ => Vec::new(),
            };
            let place = before.iter().position(|i| *i == k);
            if !t.take_selection(&self.session) {
                t.let_go_bodies();
            }
            match gone {
                Pick::Face { body, .. } => {
                    let now = faces_of(&t.picks, body);
                    match place.and_then(|s| now.get(s)) {
                        Some(&i) if now.len() == before.len() => {
                            t.picks.remove(i);
                        }
                        _ => t.picks.retain(|(p, _)| !matches!(p, Pick::Face { body: b, .. } if *b == body)),
                    }
                }
                Pick::Edge { .. } => {}
                p => t.picks.retain(|(q, _)| *q != p),
            }
        } else {
            t.picks.remove(k);
        }
        t.measure(&self.session);
        self.session.selection = t.selection();
        self.live_step = None;
        self.predicted = false;
        self.preview = None;
    }

    /// The field of an opened Rotate Around Axis step that clicks pick for.
    fn edited_field(&self) -> Option<TurnField> {
        if let Tool::RotateAxis(t) = &self.tool { t.editing } else { None }
    }

    /// A click while an opened Rotate Around Axis step's To Rotate is edited: a badge lets go of its pick, a face or
    /// edge as it was before the step joins what turns or leaves it. The step follows ([`step_card::sync_rotate_step`]).
    ///
    /// [`step_card::sync_rotate_step`]: crate::workspace::step_card::sync_rotate_step
    fn edit_turned_at(&mut self, c: Pos2) {
        let badge = self.rotate_badge_at(c).flatten();
        let hit = if badge.is_none() { self.pick_at(c) } else { None };
        let (Some(before), Tool::RotateAxis(t)) = (self.card.rotate_before.as_ref(), &mut self.tool) else { return };
        if let Some(k) = badge {
            t.picks.remove(k);
            t.measure(before);
            self.card.rotate_wait = None;
        } else if let Some((p @ (Pick::Face { .. } | Pick::Edge { .. }), at)) = hit {
            t.toggle(before, p, badge_spot(before, p).unwrap_or(at));
            // It may be the first of a double-click, which takes the whole body: the step waits for that.
            self.card.rotate_wait = Some(self.now + DOUBLE_CLICK);
            self.card.rotate_asked = None;
        }
        self.preview = None;
    }

    /// A click while an opened Rotate Around Axis step's Axis is edited: its badge, or the axis itself, lets it go; any
    /// other axis there takes its place.
    fn edit_axis_at(&mut self, c: Pos2) {
        let (Some(before), Tool::RotateAxis(t)) = (self.edited_before(), &self.tool) else { return };
        let mut new = t.clone();
        if self.rotate_badge_at(c).is_some() {
            new.let_go_axis();
        } else if self.rotate_take_axis(before, &mut new, c, self.pick_at(c)) {
            // A step keeps a sketch line only as the line it is.
            let sketched = matches!(new.about, Some(AxisPick::Topo(Pick::SketchEntity { .. })));
            if (new.about == t.about || sketched) && same_line(new.axis, t.axis) {
                new.let_go_axis();
            }
        } else {
            return;
        }
        self.tool = Tool::RotateAxis(new);
        self.preview = None;
    }

    /// The region of the sketch whose profiles are picked (Profile ▸ Edit...) under this point.
    pub(in crate::workspace) fn profile_region_at(&self, c: Pos2) -> Option<u32> {
        let (_, sketch) = self.profile_edit?;
        let (o, d) = self.camera.ray(self.local(c), self.size());
        let sk = self.session.doc.sketch(sketch)?;
        let local = sk.plane.to_local(sk.plane.intersect_ray(o, d)?);
        sk.regions().iter().find(|r| r.contains(local)).map(|r| r.index)
    }

    fn click_at(&mut self, c: Pos2, shift: bool) {
        match self.edited_field() {
            Some(TurnField::Turned) => return self.edit_turned_at(c),
            Some(TurnField::Axis) => return self.edit_axis_at(c),
            None => {}
        }
        // A Rotate Around Axis badge lets go of its half before anything under it is picked; a turn already applied
        // stays as its own step.
        if let Some(badge) = self.rotate_badge_at(c)
            && let Tool::RotateAxis(t) = &mut self.tool
        {
            let gone = badge.and_then(|k| t.picks.get(k)).map(|(p, _)| *p);
            if let Some(p) = gone {
                self.let_go_turned(p);
                return;
            }
            t.let_go_axis();
            // A turn already applied moved the bodies: measure them where they are now.
            t.take_selection(&self.session);
            self.live_step = None;
            self.predicted = false;
            self.preview = None;
            return;
        }
        self.items_focus = false;
        // A click that starts something new hides the last shape's sizes (one that finishes a shape shows its own).
        self.just_drawn.clear();
        // A fillet's Edge ▸ Edit...: a click on an edge of its body picks it or lets it go; nothing else is picked.
        if let Some(ed) = self.edge_edit.as_ref() {
            let body = ed.body;
            if let Some((Pick::Edge { body: b, edge }, _)) = self.pick_at(c)
                && b == body
                && let Some(ed) = self.edge_edit.as_mut()
            {
                if let Some(k) = ed.edges.iter().position(|e| *e == edge) {
                    ed.edges.remove(k);
                } else {
                    ed.edges.push(edge);
                }
                self.session.selection = ed.edges.iter().map(|&edge| Pick::Edge { body, edge }).collect();
            }
            return;
        }
        if self.vis_eyedrop {
            let hit = self.pick_at(c).map(|(p, _)| p);
            crate::workspace::visual::eyedrop(self, hit);
            return;
        }
        // A step's picks being picked again.
        if let Some(ed) = self.pick_edit.as_ref() {
            let hit = if ed.turns_about() {
                match self.axis_under(c) {
                    Some(crate::workspace::tools::AxisPick::World(i)) => {
                        crate::workspace::step_picks::take_world_axis(self, i);
                        return;
                    }
                    Some(crate::workspace::tools::AxisPick::Topo(p)) => Some(p),
                    _ => None,
                }
            } else {
                self.pick_at(c).map(|(p, _)| p)
            };
            crate::workspace::step_picks::click(self, hit);
            return;
        }
        // A cut step's Subtract From ▸ Edit...: a click on a body picks it or lets it go.
        if self.cut_edit.is_some() {
            let hit = self.pick_at(c).and_then(|(p, _)| p.body());
            if let (Some(body), Some((_, list))) = (hit, self.cut_edit.as_mut()) {
                if let Some(k) = list.iter().position(|b| *b == body) {
                    list.remove(k);
                } else {
                    list.push(body);
                }
                self.session.selection = list.iter().map(|&body| Pick::Body { body }).collect();
            }
            return;
        }
        // A step's Profile ▸ Edit...: a click on one of its sketch's regions picks it or lets it go.
        if self.profile_edit.is_some() {
            if let Some(region) = self.profile_region_at(c) {
                crate::workspace::step_card::toggle_profile(self, region);
            }
            return;
        }
        // A circular pattern's Center being picked: a click takes the point under it and does nothing else (the
        // step stays open).
        if matches!(&self.tool, Tool::CircularPattern(t) if t.picking_center) {
            self.pick_center_at(c);
            return;
        }
        // A History step's card open: a click on the step itself leaves it be; anywhere else keeps its edits and
        // closes the card, then picks as usual.
        if self.open_step_alone()
            && let Some(step) = self.history.open
        {
            if self.pick_at(c).is_some_and(|(_, at)| crate::workspace::history::on_step(self, step, at)) {
                return;
            }
            self.accept_open_step();
        }
        // A Fillet or Chamfer still being pulled: a click on another edge of its body adds it to this step, and on
        // one of its edges takes it out (#116). A plain click does so only on the body's edges and faces, so a click
        // anywhere else goes on as usual; ⇧ and a pen tap take any click. The edge is found on the model before
        // the step. A click on what the step made (its round or bevel) finds a different place there: it can take out
        // the edge it was made on, never add.
        let live_hit = if matches!(self.tool, Tool::Fillet(_)) && self.is_live() { self.pick_at(c) } else { None };
        if let Tool::Fillet(f) = &self.tool
            && self.is_live()
            && self.working.is_none()
            && (shift
                || self.pen_input
                || matches!(live_hit, Some((Pick::Edge { body, .. } | Pick::Face { body, .. }, _)) if body == f.body))
        {
            let mut f = f.clone();
            let old = f.clone();
            self.session.drop_last_step();
            self.live_step = None;
            let mut at = None;
            let same_place = |hit: DVec3| live_hit.is_none_or(|(_, l)| l.distance(hit) < 1e-3 * (1.0 + hit.length()));
            let pre = self
                .pick_at(c)
                .filter(|(p, hit)| same_place(*hit) || matches!(p, Pick::Edge { body, edge } if *body == f.body && f.edges.contains(edge)));
            match pre {
                Some((Pick::Edge { body, edge }, hit)) if body == f.body => match f.edges.iter().position(|e| *e == edge) {
                    Some(k) => {
                        f.edges.remove(k);
                    }
                    None => {
                        f.edges.push(edge);
                        at = Some(hit);
                    }
                },
                // A face brings all its edges; when they are all in already, it takes them out.
                Some((Pick::Face { body, face }, hit)) if body == f.body => {
                    // Only the drawn edges (no seams); an unreadable face changes nothing.
                    let edges = self
                        .session
                        .doc
                        .body(body)
                        .and_then(|b| {
                            let all = self.session.kernel.face_edges(&b.shape, face).ok()?;
                            Some(all.into_iter().filter(|e| b.mesh.edge_ids.contains(e)).collect::<Vec<_>>())
                        })
                        .unwrap_or_default();
                    if edges.iter().all(|e| f.edges.contains(e)) {
                        f.edges.retain(|e| !edges.contains(e));
                    } else {
                        f.edges.extend(edges.iter().filter(|e| !f.edges.contains(e)).collect::<Vec<_>>());
                        at = Some(hit);
                    }
                }
                _ => {}
            }
            if f.edges.is_empty() {
                self.tool = Tool::Idle;
                self.session.selection.clear();
                return;
            }
            self.session.selection = f.edges.iter().map(|&edge| Pick::Edge { body: f.body, edge }).collect();
            // The arrow moves to the edge just added (as observed); the values stay.
            if let Some(mut n) = crate::workspace::tools::FilletTool::from_selection(&self.session, at) {
                n.radius = f.radius;
                n.chamfer = f.chamfer;
                n.two = f.two.as_ref().and_then(|t| n.two_distance(t.d2));
                n.g2 = f.g2;
                n.chordal = f.chordal;
                n.setback = f.setback;
                n.curvature = f.curvature;
                f = n;
            }
            self.apply_fillet(&f);
            if !self.is_live() && self.working.is_none() {
                // It didn't build with the new edge: the fillet stays as it was.
                self.apply_fillet(&old);
            }
            return;
        }
        // Extrude's To Object / From Plane: the click picks that face or plane.
        if let Tool::Extrude(t) = &self.tool
            && let Some(which) = t.picking
        {
            // A sketch drawn on the face covers it with regions: look through them (and its curves and points) to
            // the face below (#115: a wall with a circle sketched on it couldn't be picked).
            let target = self.picks_through(c).into_iter().find_map(|p| match p {
                Pick::Face { body, face } => Some(json!({ "body": body.0, "face": face })),
                Pick::Plane { plane } => Some(json!({ "plane": plane.0 })),
                Pick::Body { body } if which == "to" => Some(json!({ "body": body.0 })),
                _ => None,
            });
            if let Some(target) = target {
                // The way it goes is the target's side of the profile, so Result's Auto shows what it'll do (#115).
                let level = match &self.tool {
                    Tool::Extrude(t) if which == "to" => {
                        let start = t.origin + t.normal * t.start_offset.unwrap_or(0.0);
                        shapecraft_engine::cmd::to_object_level(&self.session, &target, start, t.normal)
                    }
                    _ => None,
                };
                let Tool::Extrude(t) = &mut self.tool else { return };
                t.picking = None;
                if which == "to" {
                    t.to = Some(target);
                    if let Some(d) = level {
                        t.distance = d;
                    } else if t.distance.abs() < 1e-9 {
                        t.distance = 1.0;
                    }
                } else {
                    t.start_plane = Some(target);
                }
                let t = t.clone();
                if t.distance.abs() > 1e-9 {
                    self.apply_extrude(&t);
                }
            }
            return;
        }
        // Offset Plane's origin squares take the click before anything behind them.
        if self.offset_plane_squares().is_some()
            && let Some(square) = self.tile_under(c)
        {
            self.start_offset_from_square(square);
            return;
        }
        if self.accept_on_empty_click(c) {
            return;
        }
        match self.tool.clone() {
            // Primitives: the first click places it, on a face (its up the face's normal there), else on the
            // grid (world Z up, snapped to whole millimetres); a click on nothing once placed finishes it.
            Tool::Primitive(mut t) => {
                if t.at.is_some() {
                    if self.pick_at(c).is_none() && self.is_live() {
                        self.finish_live();
                    }
                    return;
                }
                // A snap point of the face under the pointer within reach takes the click exactly.
                let snapped = self
                    .primitive_snaps()
                    .into_iter()
                    .filter_map(|q| self.to_screen(q).map(|sp| (q, sp.distance(c))))
                    .filter(|(_, d)| *d < 10.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(q, _)| q);
                let placed = match self.pick_at(c) {
                    Some((Pick::Face { body, face }, hit)) => {
                        let hit = snapped.unwrap_or(hit);
                        let n = self
                            .session
                            .doc
                            .body(body)
                            .and_then(|b| self.session.kernel.face_plane(&b.shape, face).ok().flatten())
                            .map(|fp| fp.normal.normalize_or_zero())
                            .filter(|n| n.length() > 0.5)
                            .or_else(|| self.session.doc.body(body).and_then(|b| mesh_normal_near(&b.mesh, face, hit)))
                            .unwrap_or(glam::DVec3::Z);
                        Some((hit, n))
                    }
                    // Near the world origin it goes there exactly.
                    _ if self.to_screen(glam::DVec3::ZERO).is_some_and(|o| o.distance(c) < 12.0) => {
                        Some((glam::DVec3::ZERO, glam::DVec3::Z))
                    }
                    // It goes only on an item or the origin; a click on nothing ends the tool.
                    _ => {
                        self.tool = Tool::Idle;
                        return;
                    }
                };
                if let Some(at) = placed {
                    t.at = Some(at);
                    if let Some((id, params)) = t.request()
                        && self.run_live(id, params.clone(), false)
                    {
                        t.applied = Some(params);
                        self.tool = Tool::Primitive(t);
                    }
                }
            }
            Tool::Trim { target: Some((sketch, entity, at)) } => {
                let _ = self.run("trim", self.on_curve_params(sketch, entity, at));
                self.tool = Tool::Trim { target: None };
            }
            Tool::Extend { target: Some((sketch, entity, at)), from } => {
                let _ = self.run("extend", self.on_curve_params(sketch, entity, at));
                self.tool = Tool::Extend { target: None, from };
            }
            // A click on nothing ends it.
            Tool::Extend { target: None, .. } => self.tool = Tool::Idle,
            Tool::Trim { target: None } | Tool::OffsetEdge(_) | Tool::OffsetPlane(_) => {}
            Tool::Text { .. } => {}
            Tool::SketchFillet { .. } => {
                let near = match (&self.tool, self.sketch_plane()) {
                    (Tool::SketchFillet { all, .. }, Some(pl)) => {
                        all.iter().copied().find(|q| self.to_screen(pl.to_world(*q)).is_some_and(|sp| sp.distance(c) < 14.0))
                    }
                    _ => None,
                };
                if let (Some(q), Tool::SketchFillet { corners, .. }) = (near, &mut self.tool) {
                    if let Some(k) = corners.iter().position(|x| x.distance(q) < 1e-7) {
                        corners.remove(k);
                    } else {
                        corners.push(q);
                    }
                }
            }
            Tool::Project => match self.pick_to_project(c) {
                Some((Pick::Edge { body, edge }, _)) => {
                    let _ = self.run("project", json!({ "edges": [{ "body": body.0, "edge": edge }] }));
                }
                Some((Pick::Face { body, face }, _)) => {
                    let _ = self.run("project", json!({ "faces": [{ "body": body.0, "face": face }] }));
                }
                Some((Pick::SketchEntity { sketch, entity }, _)) => {
                    let _ = self.run("project", json!({ "curves": [{ "sketch": sketch.0, "entity": entity }] }));
                }
                _ => {}
            },
            // Still picking the bodies: a click on a body, or on a face or edge of it, takes it or lets it go.
            Tool::Align { chosen: false, .. } => {
                if let Some(body) = self.pick_at(c).and_then(|(p, _)| p.body()) {
                    let picks = &mut self.session.selection;
                    match picks.iter().position(|p| *p == Pick::Body { body }) {
                        Some(k) => {
                            picks.remove(k);
                        }
                        None => picks.push(Pick::Body { body }),
                    }
                }
            }
            Tool::Align { items, from, to, flip, edge, chosen, from_at, drag } => match (from, self.pick_at(c)) {
                (None, Some((Pick::Face { body, face }, _))) if items.contains(&body) => self.pick_align_from((body, face), false),
                // A straight edge of the items: it'll turn parallel to the edge picked next.
                (None, Some((Pick::Edge { body, edge: e }, _))) if items.contains(&body) => self.pick_align_from((body, e), true),
                (Some((fb, ff)), hit) if hit.is_none() || self.align_world_under(c) => {
                    // A world axis (for an edge) or a world plane (for a face), or nothing at all.
                    let world = match (edge, self.world_axis_under(c), self.tile_under(c)) {
                        (true, Some(a), _) => {
                            let name = ["x", "y", "z"].get(a).copied().unwrap_or("z");
                            Some(json!({ "axis": name }))
                        }
                        (false, _, Some(i)) => {
                            let name = ["xy", "xz", "yz"].get(i).copied().unwrap_or("xy");
                            Some(json!({ "world": name }))
                        }
                        _ => None,
                    };
                    match world {
                        Some(t) => {
                            let ids: Vec<u64> = items.iter().map(|i| i.0).collect();
                            let from_json = if edge { json!({ "body": fb.0, "edge": ff }) } else { json!({ "body": fb.0, "face": ff }) };
                            let params = json!({ "from": from_json, "to": t, "items": ids, "flip": flip });
                            if self.run_live("align", params, false) {
                                self.align_gizmo(AlignLive {
                                    items,
                                    from: (fb, ff),
                                    to: t,
                                    flip,
                                    edge,
                                    from_at: None,
                                    slide: DVec3::ZERO,
                                    turn: 0.0,
                                });
                            }
                        }
                        None => self.tool = Tool::Align { items, from: Some((fb, ff)), to, flip, edge, chosen, from_at, drag },
                    }
                }
                // Another face or edge of the items takes over; the same one is let go.
                (Some(_), Some((Pick::Face { body, face }, _))) if to.is_none() && items.contains(&body) => {
                    self.pick_align_from((body, face), false);
                }
                (Some(_), Some((Pick::Edge { body, edge: e }, _))) if to.is_none() && items.contains(&body) => {
                    self.pick_align_from((body, e), true);
                }
                (Some((fb, ff)), Some((target, _))) => {
                    let target = match target {
                        Pick::Face { body, face } if !items.contains(&body) && !edge => Some(json!({ "body": body.0, "face": face })),
                        Pick::Plane { plane } if !edge => Some(json!({ "plane": plane.0 })),
                        Pick::Edge { body, edge: e } if !items.contains(&body) && edge => Some(json!({ "body": body.0, "edge": e })),
                        // The wrong kind says so (as observed for an edge onto a face).
                        Pick::Face { body, .. } | Pick::Plane { plane: body } if edge && !items.contains(&body) => {
                            self.toast("Edges can only be aligned with other edges or axes.");
                            None
                        }
                        Pick::Edge { body, .. } if !edge && !items.contains(&body) => {
                            self.toast("Faces can only be aligned with other faces or planes.");
                            None
                        }
                        _ => None,
                    };
                    match target {
                        // Applied at once, as observed (387); another target replaces it.
                        Some(t) => {
                            let ids: Vec<u64> = items.iter().map(|i| i.0).collect();
                            let from_json = if edge { json!({ "body": fb.0, "edge": ff }) } else { json!({ "body": fb.0, "face": ff }) };
                            let params = json!({ "from": from_json, "to": t, "items": ids, "flip": flip });
                            if self.run_live("align", params, false) {
                                self.align_gizmo(AlignLive {
                                    items,
                                    from: (fb, ff),
                                    to: t,
                                    flip,
                                    edge,
                                    from_at: None,
                                    slide: DVec3::ZERO,
                                    turn: 0.0,
                                });
                            }
                        }
                        None => self.tool = Tool::Align { items, from: Some((fb, ff)), to, flip, edge, chosen, from_at, drag },
                    }
                }
                _ => {}
            },
            Tool::EdgePlane(_) | Tool::BodyEdgeOffset(_) | Tool::Midplane => {}
            Tool::MidplanePick => {
                let pick = match self.pick_at(c) {
                    Some((p @ (Pick::Face { .. } | Pick::Plane { .. }), _)) => p,
                    Some(_) => return,
                    None => return,
                };
                if let Some(k) = self.session.selection.iter().position(|p| *p == pick) {
                    self.session.selection.remove(k);
                } else {
                    self.session.selection.push(pick);
                }
                if self.session.selection.len() == 2 {
                    self.ui_action(crate::workspace::toolbar::UiAction::Midplane);
                }
            }
            Tool::Thread(mut t) => {
                // A cylindrical face of the same body joins (or, clicked again, leaves) the faces to thread, read
                // on the model as it was; a click on empty space finishes.
                if self.working.is_some() {
                    return;
                }
                let base = if self.is_live() {
                    let mut before = self.session.fork();
                    before.drop_last_step();
                    before
                } else {
                    self.session.fork()
                };
                let hit = self.pick_at(c);
                let Some((Pick::Face { body, .. }, at)) = hit else {
                    self.ui_action(crate::workspace::toolbar::UiAction::ToolDone);
                    return;
                };
                if body != t.body {
                    return;
                }
                // The face under the pointer on the model before the thread (the live one has other faces).
                let Some(face) = round_face_at(&base, body, at) else {
                    self.toast("Thread works on cylindrical faces");
                    return;
                };
                match t.faces.iter().position(|f| *f == face) {
                    Some(k) => {
                        t.faces.remove(k);
                    }
                    None => t.faces.push(face),
                }
                if t.faces.is_empty() {
                    if self.is_live() {
                        self.session.drop_last_step();
                    }
                    self.live_step = None;
                    self.preview = None;
                    self.await_selection(crate::workspace::toolbar::ToolKind::Thread, "Pick a cylindrical face to add a thread to.");
                    return;
                }
                self.apply_thread(t);
            }
            Tool::Onto(mut t) => {
                // Every pick works on the model as it was: the live step comes off first.
                if self.is_live() {
                    self.session.drop_last_step();
                    self.live_step = None;
                }
                t.error = None;
                match self.pick_at(c) {
                    // An item: clicked again it leaves.
                    Some((p, at)) if t.takes_item(&p) => match t.items.iter().position(|(i, _)| *i == p) {
                        Some(k) => {
                            t.items.remove(k);
                        }
                        None => t.items.push((p, at)),
                    },
                    Some((Pick::Face { body, face }, at)) => t.to = Some((json!({ "body": body.0, "face": face }), at)),
                    // Replace Face also takes a plane (Project as Edge needs a face to imprint).
                    Some((Pick::Plane { plane }, at)) if !t.project || t.sketch => t.to = Some((json!({ "plane": plane.0 }), at)),
                    _ => {}
                }
                self.apply_onto(t);
            }
            Tool::Boolean(mut t) => {
                // Subtract's role badges sit at each body's middle: a click swaps the role.
                if let Some(body) = self.subtract_badge_at(c) {
                    t.swap_role(body);
                    self.session.selection = t.targets.iter().chain(&t.tools).map(|&body| Pick::Body { body }).collect();
                } else if let Some(body) = self.pick_at(c).and_then(|(p, _)| p.body()) {
                    t.toggle(body);
                    self.session.selection = t.targets.iter().chain(&t.tools).map(|&body| Pick::Body { body }).collect();
                }
                self.tool = Tool::Boolean(t);
            }
            Tool::Translate { items, from, to, copy, dots, .. } => {
                // Off the model, the end point lands on the ground grid.
                let at = self.translate_snap(c, &dots);
                self.tool = match (at, from) {
                    (Some(at), None) => Tool::Translate { items, from: Some(at), to: None, copy, aim: Some(at), dots },
                    (Some(at), Some(f)) => Tool::Translate { items, from: Some(f), to: Some(at), copy, aim: Some(at), dots },
                    (None, from) => Tool::Translate { items, from, to, copy, aim: None, dots },
                };
            }
            Tool::PointPlane { perp, base } => {
                let hit = self.pick_at(c);
                match (base, hit) {
                    (None, Some((p @ Pick::Edge { .. }, _))) if perp => self.tool = Tool::PointPlane { perp, base: Some(p) },
                    (None, Some((p @ (Pick::Face { .. } | Pick::Plane { .. }), _))) if !perp => {
                        self.tool = Tool::PointPlane { perp, base: Some(p) }
                    }
                    (Some(b), Some((_, at))) => {
                        let at = self.snap_key_point(c).unwrap_or(at);
                        let point = [at.x, at.y, at.z];
                        let ok = match b {
                            Pick::Edge { body, edge } => {
                                self.run("plane_perp_edge", json!({ "body": body.0, "edge": edge, "point": point }))
                            }
                            Pick::Face { body, face } => {
                                self.run("plane_parallel_face", json!({ "from": { "body": body.0, "face": face }, "point": point }))
                            }
                            Pick::Plane { plane } => {
                                self.run("plane_parallel_face", json!({ "from": { "plane": plane.0 }, "point": point }))
                            }
                            _ => None,
                        };
                        if ok.is_some() {
                            self.tool = Tool::Idle;
                        }
                    }
                    _ => {}
                }
            }
            Tool::Axis2 { mut points } => {
                // A vertex, edge middle, round edge's center or sketch point near the pointer wins (#117).
                if let Some(hit) = self.snap_point(c) {
                    points.push(hit);
                }
                if points.len() == 2 {
                    let pts: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
                    let ok = self.run("axis_2points", json!({ "points": pts })).is_some();
                    self.tool = if ok { Tool::Idle } else { Tool::Axis2 { points: Vec::new() } };
                } else {
                    self.tool = Tool::Axis2 { points };
                }
            }
            Tool::Plane3 { mut points } => {
                // A vertex, edge middle, round edge's center or sketch point near the pointer wins (#117).
                if let Some(hit) = self.snap_point(c) {
                    points.push(hit);
                }
                if points.len() == 3 {
                    let pts: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
                    let ok = self.run("plane_3points", json!({ "points": pts })).is_some();
                    self.tool = if ok { Tool::Idle } else { Tool::Plane3 { points: Vec::new() } };
                } else {
                    self.tool = Tool::Plane3 { points };
                }
            }
            // With a tool waiting (L, R… before a plane), the click that picks the plane also places its first
            // point and the camera stays where it is ("Normal to Sketch" offers the turn). Empty floor counts as the XY
            // plane (s11-008..022).
            Tool::PickPlane { .. } => {
                let params = if let Some(i) = self.tile_under(c) {
                    let plane = ["xy", "xz", "yz"].get(i).copied().unwrap_or("xy");
                    Some(json!({ "plane": plane }))
                } else if let Some((body, face, _)) = self.rim_center_face(c).filter(|_| self.pending_tool.is_some()) {
                    // The first point aimed at a hole's or a disc's center: the flat face around that rim (#157).
                    Some(self.sketch_on_face_params(body, face).0).filter(|p| p.get("body").is_some())
                } else {
                    match self.pick_at(c) {
                        // A curved face is no plane: the click does nothing, and the tool keeps waiting.
                        Some((Pick::Face { body, face }, _)) => {
                            Some(self.sketch_on_face_params(body, face).0).filter(|p| p.get("body").is_some())
                        }
                        Some((Pick::Plane { plane }, _)) => Some(json!({ "construction": plane.0 })),
                        // Empty background: the floor where the click meets it, else (a side view looking along
                        // the floor) the origin plane facing the view, so the background is never dead.
                        _ => {
                            let (o, d) = self.camera.ray(self.local(c), self.size());
                            let plane = if SketchPlane::XY.intersect_ray(o, d).is_some() { "xy" } else { self.facing_origin_plane().0 };
                            Some(json!({ "plane": plane }))
                        }
                    }
                };
                // Picked after the Sketch button (no tool waiting): the sketch opens on that
                // plane, the camera turns to face it (a face is also framed) and Line is armed, but this click only
                // picks the plane: no line starts from it. So does a pen on a plane square (a touch screen's Sketch
                // button arms Line at once).
                if let Some(params) = params.clone()
                    && (self.pending_tool.is_none() || self.settings.sketch_turns_view || self.touch_square_under(c))
                {
                    self.start_sketch_on(params);
                } else if let Some(params) = params
                    && self.start_sketch_in_place(params)
                {
                    self.click_at(c, shift);
                    // A tutorial turns to the plane for the beginner (its scenes draw face-on, s30-036).
                    if self.tutorial.is_some()
                        && let Some(plane) = self.session.active_sketch().map(|s| s.plane)
                    {
                        self.focus_plane(plane);
                    }
                }
            }
            Tool::Rectangle { first } => {
                if let Some(p) = self.sketch_cursor() {
                    match first {
                        None => {
                            self.rect_width = None;
                            self.tool = Tool::Rectangle { first: Some(p) };
                        }
                        Some(a) => {
                            let p = self.rect_cursor(a, p);
                            let fixed = self.rect_width;
                            self.add_rectangle(a, p);
                            self.drive_rect(fixed, None);
                        }
                    }
                }
            }
            Tool::Slot { middle, a, b, length, radius } => {
                if let Some(p) = self.sketch_cursor() {
                    match (a, b) {
                        (None, _) => self.tool = Tool::Slot { middle, a: Some(p), b: None, length: None, radius: None },
                        (Some(a), None) if a.distance(p) > 1e-6 => {
                            let b = slot_end(middle, a, p, length);
                            self.tool = Tool::Slot { middle, a: Some(a), b: Some(b), length, radius };
                        }
                        (Some(a), Some(b)) => {
                            self.add_slot(middle, a, b, radius.unwrap_or_else(|| slot_radius(a, b, p)), length, radius.is_some());
                        }
                        _ => {}
                    }
                }
            }
            Tool::ByPoints { shape, mut pts } => {
                if let Some(p) = self.sketch_cursor()
                    && pts.iter().all(|q| q.distance(p) > 1e-6)
                {
                    pts.push(p);
                    if pts.len() >= shape.clicks() {
                        self.add_by_points(shape, &pts);
                    } else {
                        self.tool = Tool::ByPoints { shape, pts };
                    }
                }
            }
            Tool::Rect3 { a, b } => {
                if let Some(p) = self.sketch_cursor() {
                    match (a, b) {
                        (None, _) => self.tool = Tool::Rect3 { a: Some(p), b: None },
                        (Some(a), None) if a.distance(p) > 1e-6 => self.tool = Tool::Rect3 { a: Some(a), b: Some(p) },
                        (Some(a), Some(b)) => self.add_rect3(a, b, p),
                        _ => {}
                    }
                }
            }
            Tool::Circle { center } => {
                if let Some(p) = self.sketch_cursor() {
                    match center {
                        None => self.tool = Tool::Circle { center: Some(p) },
                        Some(ctr) => {
                            let r = ctr.distance(p);
                            if r > 1e-6 {
                                self.add_circle(ctr, r);
                            }
                        }
                    }
                }
            }
            Tool::Ellipse { center, major } => {
                if let Some(p) = self.sketch_cursor() {
                    match (center, major) {
                        (None, _) => self.tool = Tool::Ellipse { center: Some(p), major: None },
                        (Some(c), None) if c.distance(p) > 1e-6 => self.tool = Tool::Ellipse { center: Some(c), major: Some(p) },
                        (Some(c), Some(m)) => self.add_ellipse(c, m, ellipse_minor(c, m, p)),
                        _ => {}
                    }
                }
            }
            Tool::Spline { mut points, control } => {
                if let Some(p) = self.sketch_cursor() {
                    // Clicking the last point again ends the spline.
                    if points.last().is_some_and(|l| l.distance(p) < 1e-6) {
                        self.finish_spline(points, control);
                    } else {
                        points.push(p);
                        self.tool = Tool::Spline { points, control };
                    }
                }
            }
            Tool::Arc { a, b } => {
                if let Some(p) = self.sketch_cursor() {
                    match (a, b) {
                        (None, _) => self.tool = Tool::Arc { a: Some(p), b: None },
                        (Some(a), None) if a.distance(p) > 1e-6 => self.tool = Tool::Arc { a: Some(a), b: Some(p) },
                        (Some(a), Some(b)) => {
                            if let Some((a, mid, b)) = self.arc_preview(a, Some(b), p) {
                                self.add_arc(a, mid, b);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Tool::Polygon { center } => {
                if let Some(p) = self.sketch_cursor() {
                    match center {
                        None => self.tool = Tool::Polygon { center: Some(p) },
                        Some(ctr) if ctr.distance(p) > 1e-6 => self.add_polygon(ctr, ctr.distance(p), (p - ctr).to_angle()),
                        Some(_) => {}
                    }
                }
            }
            Tool::Line { first, last } => {
                if let Some(p) = self.sketch_cursor() {
                    let p = last.map_or(p, |l| self.line_end(l, p));
                    let fixed = self.line_len.take();
                    match last {
                        None => self.tool = Tool::Line { first: Some(p), last: Some(p) },
                        Some(l) if l.distance(p) > 1e-9 => {
                            if self.add_line(l, p) {
                                if let Some(len) = fixed {
                                    self.drive("distance", len, |_| 0.0);
                                }
                                let closed = first.is_some_and(|f| f.distance(p) < 1e-9);
                                self.tool =
                                    if closed { Tool::Line { first: None, last: None } } else { Tool::Line { first, last: Some(p) } };
                            }
                        }
                        Some(_) => {}
                    }
                }
            }
            Tool::Mirror(mut t) if t.split => {
                // Every pick works on the model as it was: the live split comes off first.
                if self.is_live() {
                    self.session.drop_last_step();
                    self.live_step = None;
                }
                let target = if let Some(i) = self.mirror_tile_under(c) {
                    let (o, d) = self.camera.ray(self.local(c), self.size());
                    let plane = [SketchPlane::YZ, SketchPlane::XZ, SketchPlane::XY][i.min(2)];
                    plane.intersect_ray(o, d).map(|at| (json!({ "origin": [0.0, 0.0, 0.0], "normal": AXES[i.min(2)].to_array() }), at))
                } else {
                    match self.pick_at(c) {
                        Some((Pick::Face { body, face }, at)) if !t.items.contains(&body) => {
                            Some((json!({ "body": body.0, "face": face }), at))
                        }
                        Some((Pick::Plane { plane }, at)) => Some((json!({ "plane": plane.0 }), at)),
                        Some((Pick::SketchEntity { sketch, entity }, at)) => Some((json!({ "sketch": sketch.0, "entity": entity }), at)),
                        _ => None,
                    }
                };
                // Each splitting tool clicked joins (s12-014); clicked again it leaves.
                if let Some((w, at)) = target {
                    match t.with.iter().position(|(x, _)| *x == w) {
                        Some(k) => {
                            t.with.remove(k);
                        }
                        None => t.with.push((w, at)),
                    }
                }
                self.apply_split(t);
            }
            // Mirroring across the plane picked first: clicks pick the bodies, Done makes it.
            Tool::Mirror(mut t) if t.across.is_some() => {
                let hit = self.pick_at(c).and_then(|(p, _)| p.body());
                if let Some(body) = hit {
                    match t.items.iter().position(|b| *b == body) {
                        Some(k) => {
                            t.items.remove(k);
                        }
                        None => t.items.push(body),
                    }
                    self.session.selection = t.items.iter().map(|&body| Pick::Body { body }).collect();
                    self.preview = None;
                }
                let ready = hit.is_none() && t.across_request().is_some();
                self.tool = Tool::Mirror(t);
                if ready {
                    self.commit_tool();
                }
            }
            Tool::Mirror(t) => {
                let normal_origin = if let Some(i) = self.mirror_tile_under(c) {
                    Some((AXES[i.min(2)], DVec3::ZERO))
                } else if let Some((_, n)) = self.mirror_axis_under(c) {
                    Some((n, DVec3::ZERO))
                } else {
                    match self.pick_at(c) {
                        Some((Pick::Face { body, face }, _)) => self
                            .session
                            .doc
                            .body(body)
                            .and_then(|b| self.session.kernel.face_plane(&b.shape, face).ok().flatten())
                            .map(|fp| (fp.normal, fp.origin)),
                        Some((Pick::Plane { plane }, _)) => self.session.doc.plane(plane).map(|p| (p.plane.normal(), p.plane.origin)),
                        // A sketch line mirrors across itself (in its sketch's plane).
                        Some((Pick::SketchEntity { sketch, entity }, _)) => {
                            self.session.doc.sketch(sketch).and_then(|sk| match sk.entities.get(entity as usize) {
                                Some(SketchEntity::Line { a, b }) => {
                                    let (wa, wb) = (sk.plane.to_world(*a), sk.plane.to_world(*b));
                                    sk.plane.normal().cross(wb - wa).try_normalize().map(|n| (n, wa))
                                }
                                _ => None,
                            })
                        }
                        _ => None,
                    }
                };
                if let Some((n, o)) = normal_origin {
                    let id = if t.split { "split_body" } else { "mirror" };
                    let mut params = json!({ "origin": [o.x, o.y, o.z], "normal": [n.x, n.y, n.z] });
                    // Bodies stay tied to the face or plane they were mirrored in.
                    if !t.split && !t.items.is_empty() && self.mirror_tile_under(c).is_none() {
                        match self.pick_at(c) {
                            Some((Pick::Face { body, face }, _)) => params["plane"] = json!({ "body": body.0, "face": face }),
                            Some((Pick::Plane { plane }, _)) => params["plane"] = json!({ "plane": plane.0 }),
                            _ => {}
                        }
                    }
                    params[if t.split { "keep" } else { "copy" }] = json!(t.keep);
                    if !t.items.is_empty() {
                        params["items"] = json!(t.items.iter().map(|i| i.0).collect::<Vec<_>>());
                    }
                    if self.run(id, params).is_some() {
                        self.tool = Tool::Idle;
                    }
                }
            }
            Tool::Revolve(mut t) => {
                // A line of the same sketch, a straight or round edge, or a world axis becomes the axis.
                if let Some(a) = self.axis_under(c) {
                    t.axis = Some(a);
                    self.tool = Tool::Revolve(t);
                    self.preview = None;
                }
            }
            Tool::CircularPattern(mut t) => {
                let Some((p, _)) = self.pick_at(c) else { return };
                // With faces picked, a face of their body joins them or leaves; before the pull the last one leaving
                // leaves nothing picked. With bodies picked, a face before the pull is taken in their place. An edge,
                // an axis, a sketch circle or (an axis already set) a round face is gone around.
                let fresh = t.turn.is_none() && t.step.is_none();
                // What an earlier click let go of is only for the double-click that follows it.
                if let Tool::CircularPattern(now) = &mut self.tool {
                    now.let_go.clear();
                }
                if let Pick::Face { body, face } = p
                    && let Some((b, faces)) = &t.faces
                    && *b == body
                {
                    if fresh && faces[..] == [face] {
                        self.session.selection.clear();
                        self.tool = Tool::Idle;
                        self.preview = None;
                        self.start_tool(ToolKind::CircularPattern);
                    } else {
                        self.toggle_pattern_face(face);
                    }
                } else if let Pick::Face { .. } = p
                    && fresh
                    && !t.items.is_empty()
                {
                    let held = std::mem::replace(&mut self.session.selection, vec![p]);
                    match crate::workspace::tools::CircularPatternTool::from_selection(&self.session) {
                        Some(n) => {
                            self.tool = Tool::CircularPattern(crate::workspace::tools::CircularPatternTool { let_go: t.items, ..n });
                            self.preview = None;
                        }
                        None => self.session.selection = held,
                    }
                } else if let Some(a) = crate::workspace::tools::CircularPatternTool::axis_from_click(&self.session, p)
                    && t.set_about(&self.session, a)
                {
                    self.tool = Tool::CircularPattern(t);
                    self.preview = None;
                }
            }
            // An opened step's faces change only through its card's Faces row: the canvas shows the model after it.
            Tool::Pattern(t) if !t.on_curves() && t.step.is_none() => {
                let Some((Pick::Face { body, face }, _)) = self.pick_at(c) else { return };
                // As for Pattern - Circular: with faces picked, a face of their body joins them or leaves; before the
                // pull the last one leaving leaves nothing picked. With bodies picked, a face before the pull is taken
                // in their place.
                let fresh = !t.pulled();
                // What an earlier click let go of is only for the double-click that follows it.
                if let Tool::Pattern(now) = &mut self.tool {
                    now.let_go.clear();
                }
                if let Some((b, faces)) = &t.faces
                    && *b == body
                {
                    if fresh && faces[..] == [face] {
                        self.session.selection.clear();
                        self.tool = Tool::Idle;
                        self.preview = None;
                        self.start_tool(ToolKind::Pattern);
                    } else {
                        self.toggle_pattern_face(face);
                    }
                } else if fresh && !t.items.is_empty() {
                    let held = std::mem::replace(&mut self.session.selection, vec![Pick::Face { body, face }]);
                    match crate::workspace::tools::PatternTool::from_selection(&self.session) {
                        Some(n) => {
                            self.tool = Tool::Pattern(crate::workspace::tools::PatternTool {
                                dirs: t.dirs,
                                active: t.active,
                                result: t.result,
                                let_go: t.items,
                                // A dot that was dragged stays where it was put.
                                pivot: if t.relocated { t.pivot } else { n.pivot },
                                relocated: t.relocated,
                                ..n
                            });
                            self.preview = None;
                        }
                        None => self.session.selection = held,
                    }
                }
            }
            // Brought up by the pick itself (faces or bodies plus an edge): a click picks again, as on a bare
            // selection, and what that predicts takes over.
            // An opened step's picks and axis change only while its card's Edit... has them edited.
            Tool::RotateAxis(t) if t.step.is_some() => {}
            Tool::RotateAxis(_) if self.predicted => {
                self.tool = Tool::Idle;
                self.click_at(c, shift);
            }
            Tool::RotateAxis(mut t) if !t.curves => {
                // A turn already applied stays as its own step; what turns is read again where it went.
                if self.is_live() {
                    self.live_step = None;
                    if !t.take_selection(&self.session) {
                        t.let_go_bodies();
                    }
                }
                let hit = self.pick_at(c);
                let part = hit.filter(|(p, _)| matches!(p, Pick::Face { .. } | Pick::Edge { .. }));
                if t.picking_turned || t.about.is_some() || !t.has_picks() {
                    // A face or edge joins what turns or leaves it; a world axis, sketch line or construction axis
                    // is the axis while there is none.
                    if let Some((p, at)) = part {
                        t.toggle(&self.session, p, at);
                    } else if t.about.is_none() && !t.picking_turned {
                        self.rotate_take_axis(&self.session, &mut t, c, hit);
                    }
                } else if !self.rotate_take_axis(&self.session, &mut t, c, hit)
                    && let Some((p, at)) = part
                {
                    // What turns picked and no axis yet: the axis is tried first; what can't be one (a flat face)
                    // turns.
                    t.toggle(&self.session, p, at);
                }
                self.session.selection = t.selection();
                self.tool = Tool::RotateAxis(t);
                self.preview = None;
            }
            Tool::RotateAxis(mut t) => {
                let hit = self.pick_at(c);
                // Turning sketch curves: a sketch point under the pointer is the axis, a curve joins (or leaves)
                // what turns.
                let point = if t.curves { self.sketch_point_at(c) } else { None };
                if t.curves
                    && t.about.is_none()
                    && point.is_none()
                    && let Some((p @ Pick::SketchEntity { .. }, _)) = self.pick_at(c)
                {
                    let _ = self.session.execute("select", &json!({ "picks": [p], "add": true, "toggle": true }));
                    if let Some(n) = crate::workspace::tools::RotateAxisTool::from_selection(&self.session) {
                        t.center = n.center;
                    }
                    self.tool = Tool::RotateAxis(t);
                    return;
                }
                if t.about.is_some() {
                    return;
                }
                if let Some(crate::workspace::tools::AxisPick::World(i)) = self.axis_under(c) {
                    t.set_world_axis(&self.session, i);
                    self.tool = Tool::RotateAxis(t);
                    self.preview = None;
                } else if let Some(p) = point.or_else(|| hit.map(|(p, _)| p))
                    && t.set_axis(&self.session, p)
                {
                    // The target badge goes where the line or edge was clicked.
                    if let Some((_, at)) = hit.filter(|_| point.is_none()) {
                        t.axis_at = Some(at);
                    }
                    self.tool = Tool::RotateAxis(t);
                    self.preview = None;
                }
            }
            Tool::Pattern(_) => {}
            Tool::Loft(mut t) => {
                let hit = self.pick_at(c).map(|(p, _)| p);
                if hit.is_some_and(|p| t.click(p)) {
                    self.session.selection = t.picks();
                    self.preview = None;
                }
                let ready = hit.is_none() && t.request().is_some();
                self.tool = Tool::Loft(t);
                // A click on nothing finishes it, as Done does.
                if ready {
                    self.commit_tool();
                }
            }
            Tool::Sweep(mut t) => {
                let hit = self.pick_at(c).map(|(p, _)| p);
                if hit.is_some_and(|p| t.click(p)) {
                    self.session.selection = t.picks();
                    self.preview = None;
                }
                let ready = hit.is_none() && t.request().is_some();
                self.tool = Tool::Sweep(t);
                if ready {
                    self.commit_tool();
                }
            }
            Tool::Fill(mut t) => {
                let hit = self.pick_at(c).map(|(p, _)| p);
                if hit.is_some_and(|p| t.click(&self.session, p)) {
                    self.session.selection = t.picks();
                    self.preview = None;
                }
                let ready = hit.is_none() && t.request().is_some();
                self.tool = Tool::Fill(t);
                if ready {
                    self.commit_tool();
                }
            }
            Tool::Idle
            | Tool::Await { .. }
            | Tool::Extrude(_)
            | Tool::Fillet(_)
            | Tool::Shell(_)
            | Tool::Move(_)
            | Tool::OffsetFace(_)
            | Tool::Scale(_) => {
                let awaiting = if let Tool::Await { kind, .. } = self.tool { Some(kind) } else { None };
                // In a sketch, a key point under the pointer is picked itself: a plain click replaces the selection,
                // ⇧ adds (s15-011).
                if matches!(self.tool, Tool::Idle)
                    && let Some(pt) = self.sketch_point_at(c)
                {
                    let _ = self.run("select", json!({ "picks": [pt], "add": shift }));
                    return;
                }
                // Outside a sketch, a shown sketch's key point opens that sketch with the point picked.
                if matches!(self.tool, Tool::Idle | Tool::Extrude(_) | Tool::OffsetFace(_) | Tool::Fillet(_) | Tool::Move(_))
                    && (matches!(self.tool, Tool::Idle) || self.predicted)
                    && !self.measuring
                    && self.tutorial.as_deref().is_none_or(|t| t.sketches())
                    && let Some(pt @ Pick::SketchPoint { sketch, .. }) = self.shown_sketch_point_at(c)
                {
                    self.tool = Tool::Idle;
                    self.predicted = false;
                    self.preview = None;
                    if self.open_sketch_in_place(sketch) {
                        let _ = self.run("select", json!({ "picks": [pt] }));
                    }
                    return;
                }
                let hit = self.pick_at(c);
                // A curve is picked from a few pixels away: the place on it is what was clicked.
                self.last_hit = hit.map(|(p, at)| crate::workspace::tools::on_curve(&self.session, p, at).unwrap_or(at));
                // Outside a sketch, a plain click on a shown sketch's curve opens that sketch with the curve picked, so
                // its tools (Move/Rotate and the rest) act on it. Measure only picks it (as observed).
                if let Some((p @ Pick::SketchEntity { sketch, .. }, _)) = hit
                    && !shift
                    && !self.measuring
                    && self.session.active_sketch.is_none()
                    && (matches!(self.tool, Tool::Idle) || self.predicted)
                    && self.tutorial.as_deref().is_none_or(|t| t.sketches())
                {
                    self.tool = Tool::Idle;
                    self.predicted = false;
                    self.preview = None;
                    if self.open_sketch_in_place(sketch) {
                        let _ = self.run("select", json!({ "picks": [p] }));
                        return;
                    }
                }
                // A body that is one face all round (a sphere) is picked whole by a plain click (26.202, s40-022).
                let whole = awaiting.is_none() && (matches!(self.tool, Tool::Idle) || self.predicted);
                let hit_pick = hit.map(|(p, _)| match p {
                    Pick::Face { body, .. } if whole && self.one_face_body(body) => Pick::Body { body },
                    p => p,
                });
                match hit_pick {
                    Some(p) => {
                        // With "Require holding shift" off in Preferences, every click adds to the selection; a waiting
                        // tool gathers what's clicked. A pen on a touch screen picks one by one (no Shift there), as
                        // observed: each tap adds, a tap on something picked takes it out, a tap on nothing clears.
                        let extend = shift || !self.settings.extend_needs_shift || self.pen_input;
                        let add = extend || awaiting.is_some();
                        // Extending onto something already picked takes it back out.
                        let _ = self.run("select", json!({ "picks": [p], "add": add, "toggle": extend }));
                    }
                    None => self.session.selection.clear(),
                }
                // Selecting something else while a tool runs moves the tool to it, if it applies (a new step).
                self.live_step = None;
                // A tool the selection only predicted is predicted again from the new selection, as a first click
                // would: a face and an edge together predict nothing, so no stale Offset Face arrow stays up.
                let repredict = self.predicted && awaiting.is_none();
                if repredict {
                    self.predicted = false;
                }
                self.tool = match &self.tool {
                    _ if repredict => Tool::Idle,
                    Tool::Extrude(_) => crate::workspace::tools::ExtrudeTool::from_selection(&self.session, self.last_hit)
                        .map(Tool::Extrude)
                        .unwrap_or(Tool::Idle),
                    Tool::Fillet(f) => {
                        let chamfer = f.chamfer;
                        let d2 = f.two.as_ref().map(|t| t.d2);
                        let g2 = f.g2;
                        crate::workspace::tools::FilletTool::from_selection(&self.session, self.last_hit)
                            .map(|mut n| {
                                n.chamfer = chamfer;
                                n.two = d2.and_then(|d2| n.two_distance(d2));
                                n.g2 = g2;
                                Tool::Fillet(n)
                            })
                            .unwrap_or(Tool::Idle)
                    }
                    Tool::Shell(_) => {
                        crate::workspace::tools::ShellTool::from_selection(&self.session).map(Tool::Shell).unwrap_or(Tool::Idle)
                    }
                    Tool::Move(_) => crate::workspace::tools::MoveTool::from_selection(&self.session).map(Tool::Move).unwrap_or(Tool::Idle),
                    Tool::OffsetFace(_) => crate::workspace::tools::OffsetFaceTool::from_selection(&self.session, self.last_hit)
                        .map(Tool::OffsetFace)
                        .unwrap_or(Tool::Idle),
                    Tool::Scale(t) => {
                        crate::workspace::tools::ScaleTool::from_selection(&self.session, t.uniform).map(Tool::Scale).unwrap_or(Tool::Idle)
                    }
                    _ => Tool::Idle,
                };
                if let Some(kind) = awaiting {
                    // Starts once the selection fits; otherwise it keeps waiting.
                    self.start_tool(kind);
                } else if matches!(self.tool, Tool::Idle) {
                    self.predict_tool();
                }
            }
        }
    }
}

/// The elements a line moved by `by` changes: the line, and the ends of other lines that met its ends.
pub(super) fn moved_side(base: &[SketchEntity], line: u32, by: DVec2) -> Vec<serde_json::Value> {
    let Some(SketchEntity::Line { a, b }) = base.get(line as usize) else { return Vec::new() };
    let (a, b) = (*a, *b);
    let near = |p: DVec2, q: DVec2| p.distance(q) < 1e-7 * (1.0 + q.length());
    let shift = |p: DVec2| if near(p, a) || near(p, b) { p + by } else { p };
    base.iter()
        .enumerate()
        .filter_map(|(k, e)| match e {
            SketchEntity::Line { a: p, b: q } if k as u32 == line || near(*p, a) || near(*p, b) || near(*q, a) || near(*q, b) => {
                Some(json!([k, SketchEntity::Line { a: shift(*p), b: shift(*q) }]))
            }
            _ => None,
        })
        .collect()
}

/// A pencil stroke being drawn with Line, watched for the round-stroke circle. Only a quick gesture counts: once
/// the pen rests or the stroke runs long it stays a line, so swinging a line round to fix its angle or pulling it
/// back to fix its length never turns it into a circle (#14).
#[derive(Clone, Debug, Default)]
pub(crate) struct PenStroke {
    pts: Vec<Pos2>,
    started: f64,
    moved: f64,
    line: bool,
    wiggle: super::pen_arc::Wiggle,
    /// The stroke is an arc now (the pen wiggled): the way it sets off, in the sketch.
    pub(super) arc: Option<DVec2>,
}

impl PenStroke {
    /// A round stroke has to be drawn within this long (seconds)…
    const QUICK: f64 = 1.2;
    /// …without resting this long on the way.
    const REST: f64 = 0.3;

    pub(crate) fn start(at: Pos2, now: f64) -> Self {
        Self { pts: vec![at], started: now, moved: now, ..Self::default() }
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Adds where the pen is now to the watch for a wiggle; true when it just made one.
    pub(super) fn wiggled(&mut self, at: Pos2, now: f64) -> bool {
        let done = self.wiggle.push(at, now);
        self.line |= self.wiggle.sharp;
        done
    }

    /// Adds where the pen is now; true while the stroke reads as a circle.
    pub(crate) fn push(&mut self, at: Pos2, now: f64) -> bool {
        let Some(last) = self.pts.last() else { return false };
        let moved = last.distance(at) >= 4.0;
        // A rest counts once the stroke is under way (the pen may sit still where it went down).
        let resting = !moved && self.pts.len() >= 3 && now - self.moved >= Self::REST;
        if resting || now - self.started > Self::QUICK {
            self.line = true;
        }
        if moved {
            self.pts.push(at);
            self.moved = now;
        }
        !self.line && stroke_is_round(&self.pts)
    }
}

/// Whether a pencil stroke (screen points, about 4 pt apart) bends round enough to be a circle, not a line: it turns
/// through at least 80° in all, and strays from its chord by more than a fifth of the chord's length.
pub(crate) fn stroke_is_round(pts: &[Pos2]) -> bool {
    if pts.len() < 4 {
        return false;
    }
    let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else { return false };
    let chord = b - a;
    let len = chord.length();
    let far = pts
        .iter()
        .map(|p| if len > 1e-3 { ((*p - a).x * chord.y - (*p - a).y * chord.x).abs() / len } else { (*p - a).length() })
        .fold(0.0, f32::max);
    if far < 12.0 || len > 1e-3 && far < 0.2 * len {
        return false;
    }
    let mut turned = 0.0;
    for w in pts.windows(3) {
        let (u, v) = (w[1] - w[0], w[2] - w[1]);
        if u.length() < 1e-3 || v.length() < 1e-3 {
            continue;
        }
        turned += (u.x * v.y - u.y * v.x).atan2(u.dot(v)).abs();
    }
    turned >= 80f32.to_radians()
}

#[cfg(test)]
mod stroke_tests {
    use super::{PenStroke, stroke_is_round};
    use egui::{Pos2, pos2};

    fn arc(deg: f32, r: f32) -> Vec<Pos2> {
        (0..=24).map(|k| (k as f32 / 24.0 * deg).to_radians()).map(|a| pos2(100.0 + r * a.cos(), 100.0 + r * a.sin())).collect()
    }

    #[test]
    fn straight_and_wobbly_strokes_stay_lines_and_round_ones_become_circles() {
        let straight: Vec<Pos2> = (0..20).map(|k| pos2(10.0 + 8.0 * k as f32, 50.0 + if k % 2 == 0 { 1.5 } else { -1.5 })).collect();
        assert!(!stroke_is_round(&straight));
        assert!(stroke_is_round(&arc(300.0, 60.0)), "most of a circle");
        assert!(stroke_is_round(&arc(120.0, 60.0)), "a third of one");
        assert!(!stroke_is_round(&arc(30.0, 60.0)), "a slight bow is still a line");
        let corner =
            [pos2(0.0, 0.0), pos2(20.0, 0.0), pos2(40.0, 0.0), pos2(60.0, 0.0), pos2(60.0, 20.0), pos2(60.0, 40.0), pos2(60.0, 60.0)];
        assert!(stroke_is_round(&corner), "a quick right-angle stroke, as the owner saw");
        assert!(!stroke_is_round(&[pos2(0.0, 0.0), pos2(5.0, 5.0)]));
    }

    /// Feeds a stroke at one point per `dt` seconds; whether it ever read as a circle.
    fn feed(pts: &[Pos2], dt: f64, rest_after: Option<(usize, f64)>) -> bool {
        let mut s = PenStroke::start(pts[0], 0.0);
        let mut t = 0.0;
        let mut round = false;
        for (k, p) in pts.iter().enumerate().skip(1) {
            t += dt;
            if let Some((at, len)) = rest_after
                && k == at
            {
                // The pen sits still a while: a few frames at the same spot.
                for _ in 0..10 {
                    t += len / 10.0;
                    round |= s.push(pts[k - 1], t);
                }
            }
            round |= s.push(*p, t);
        }
        round
    }

    #[test]
    fn only_a_quick_round_stroke_turns_into_a_circle() {
        // A quick round stroke (a fifth of a second for 300°) is a circle.
        assert!(feed(&arc(300.0, 60.0), 0.008, None));
        // Bending only after the stroke has run long is someone steering the line: it stays a line.
        let mut late: Vec<Pos2> = (0..=40).map(|k| pos2(100.0 + 4.0 * k as f32, 100.0)).collect();
        late.extend(arc(300.0, 60.0).into_iter().map(|p| p + egui::vec2(100.0, 0.0)));
        assert!(!feed(&late, 0.04, None));
        // A line drawn out, a pause, then swung round to fix its angle (#14): still a line.
        let mut steer: Vec<Pos2> = (0..=20).map(|k| pos2(100.0 + 8.0 * k as f32, 100.0)).collect();
        steer.extend((1..=12).map(|k| {
            let a = (k as f32 * 8.0).to_radians();
            pos2(100.0 + 160.0 * a.cos(), 100.0 + 160.0 * a.sin())
        }));
        assert!(!feed(&steer, 0.01, Some((21, 0.5))));
        // Pulled back to make it shorter, after a pause: still a line.
        let mut back: Vec<Pos2> = (0..=20).map(|k| pos2(100.0 + 8.0 * k as f32, 100.0)).collect();
        back.extend((1..=10).map(|k| pos2(260.0 - 8.0 * k as f32, 100.0 + 2.5 * k as f32)));
        assert!(!feed(&back, 0.01, Some((21, 0.4))));
        // Resting where the pen went down doesn't count against a circle drawn after.
        let mut s = PenStroke::start(pos2(160.0, 100.0), 0.0);
        assert!(!s.push(pos2(160.0, 100.0), 0.5));
        let mut round = false;
        for (k, p) in arc(300.0, 60.0).into_iter().enumerate() {
            round |= s.push(p, 0.5 + 0.008 * k as f64);
        }
        assert!(round);
    }
}

/// The cylindrical face of `body` (in `s`) a point lies on or near: within its run along the axis, the one whose
/// radius is nearest (a thread moves the surface in or out by up to its depth).
/// The render mesh's normal at the vertex of `face` nearest `at` (a curved face's outward direction there).
fn mesh_normal_near(m: &shapecraft_kernel::Mesh, face: u32, at: glam::DVec3) -> Option<glam::DVec3> {
    let mut best: Option<(f64, u32)> = None;
    for (t, f) in m.triangle_faces.iter().enumerate() {
        if *f != face {
            continue;
        }
        for k in 0..3 {
            let Some(&i) = m.indices.get(t * 3 + k) else { continue };
            let Some(p) = m.positions.get(i as usize) else { continue };
            let d = glam::DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])).distance(at);
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, i));
            }
        }
    }
    let n = m.normals.get(best?.1 as usize)?;
    Some(glam::DVec3::new(f64::from(n[0]), f64::from(n[1]), f64::from(n[2])).normalize_or_zero()).filter(|n| n.length() > 0.5)
}

fn round_face_at(s: &shapecraft_engine::Session, body: shapecraft_doc::ItemId, at: glam::DVec3) -> Option<u32> {
    let b = s.doc.body(body)?;
    let n = s.kernel.face_count(&b.shape).ok()?;
    let mut best: Option<(u32, f64)> = None;
    for f in 0..n {
        let Some(tf) = shapecraft_engine::cmd::thread_face(s, body, f) else { continue };
        let along = (at - tf.axis.origin).dot(tf.axis.dir);
        if along < tf.lo - 1e-3 || along > tf.hi + 1e-3 {
            continue;
        }
        let off = ((at - tf.axis.origin - tf.axis.dir * along).length() - tf.radius).abs();
        if off < (0.25 * tf.radius).max(1.0) && best.is_none_or(|(_, o)| off < o) {
            best = Some((f, off));
        }
    }
    best.map(|(f, _)| f)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod offset_plane_square_tests {
    use super::*;
    use std::sync::Arc;

    fn workspace() -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Squares");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws
    }

    /// The middle of a square on screen (0 XY, 1 XZ, 2 YZ).
    fn at(ws: &Workspace, i: usize) -> Pos2 {
        let m = ws.origin_tile_side();
        ws.to_screen([DVec3::new(m, -m, 0.0), DVec3::new(m, 0.0, m), DVec3::new(0.0, -m, m)][i]).unwrap()
    }

    /// Points inside a square, its middle and toward each corner.
    fn spots(ws: &Workspace, i: usize) -> Vec<Pos2> {
        let m = at(ws, i);
        let corners = ws.plane_tiles()[i].1.corners;
        corners.iter().map(|c| m + (ws.to_screen(*c).unwrap() - m) * 0.8).chain([m]).collect()
    }

    fn tool(ws: &mut Workspace) -> &mut OffsetPlaneTool {
        match &mut ws.tool {
            Tool::OffsetPlane(t) => t,
            t => panic!("not Offset Plane: {t:?}"),
        }
    }

    fn pick(ws: &mut Workspace, i: usize) {
        ws.start_tool(ToolKind::OffsetPlane);
        ws.click_at(at(ws, i), false);
    }

    fn picked(ws: &Workspace) -> Vec<bool> {
        ws.plane_tiles().iter().map(|(_, t)| t.picked.is_some()).collect()
    }

    #[test]
    fn offset_plane_starts_from_each_origin_square() {
        let mut ws = workspace();
        for (i, name, n) in [(0, "xy", DVec3::Z), (1, "xz", DVec3::NEG_Y), (2, "yz", DVec3::X)] {
            ws.start_tool(ToolKind::OffsetPlane);
            assert_eq!(picked(&ws), [false; 3], "three squares, none picked yet");
            ws.click_at(at(&ws, i), false);
            let side = ws.origin_tile_side();
            let t = tool(&mut ws);
            assert_eq!((t.from.clone(), t.anchor, t.dir, t.distance), (json!(name), DVec3::ZERO, n, 0.0));
            assert_eq!(t.square(), Some(i));
            assert!((t.size.unwrap() - side * 1.3).abs() < 1e-9);
            assert_eq!(picked(&ws), [i == 0, i == 1, i == 2]);
            ws.tool = Tool::Idle;
            assert!(ws.plane_tiles().is_empty());
        }
    }

    #[test]
    fn another_square_switches_the_offset_plane() {
        let mut ws = workspace();
        pick(&mut ws, 2);
        tool(&mut ws).distance = -6.0;
        ws.click_at(at(&ws, 2), false);
        assert_eq!((tool(&mut ws).square(), tool(&mut ws).distance), (Some(2), -6.0), "the picked one again changes nothing");
        ws.numeric = Some("4".into());
        ws.click_at(at(&ws, 0), false);
        assert_eq!((tool(&mut ws).square(), tool(&mut ws).distance), (Some(0), 0.0));
        assert!(ws.numeric.is_none());
    }

    #[test]
    fn offset_plane_from_a_square_is_made_and_the_squares_go() {
        let mut ws = workspace();
        pick(&mut ws, 2);
        tool(&mut ws).distance = -6.0;
        let size = tool(&mut ws).size.unwrap();
        ws.commit_tool();
        assert!(matches!(ws.tool, Tool::Idle) && ws.plane_tiles().is_empty());
        let plane = &ws.session.doc.planes[0];
        assert!((plane.plane.origin.x + 6.0).abs() < 1e-9 && (plane.size - size).abs() < 1e-9);
        ws.session.selection.clear();
        pick(&mut ws, 0);
        ws.escape();
        assert!(ws.plane_tiles().is_empty());
        assert_eq!(ws.session.doc.planes.len(), 1, "cancelled: nothing made");
    }

    /// Green until it's made, then a plain plane: nothing stays picked (as observed).
    #[test]
    fn the_offset_plane_is_green_until_made_and_not_left_selected() {
        let mut ws = workspace();
        pick(&mut ws, 2);
        tool(&mut ws).distance = -6.0;
        ws.update_preview();
        let pending = ws.shown_doc().planes.last().map(|p| p.id).unwrap();
        assert!(ws.split_tints().iter().any(|(id, c)| *id == pending && c.1 > c.0 && c.1 > c.2));
        ws.commit_tool();
        assert!(ws.session.selection.is_empty());
        assert!(ws.split_tints().iter().all(|(id, _)| *id != ws.session.doc.planes[0].id));
    }

    #[test]
    fn a_square_wins_over_a_face_behind_it() {
        let mut ws = workspace();
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.session.execute("rectangle", &json!({"center": [0, 0], "size": [400, 400]})).unwrap();
        let sketch = ws.session.active_sketch.unwrap().0;
        ws.session.execute("extrude", &json!({"sketch": sketch, "region": 0, "distance": -50})).unwrap();
        ws.session.active_sketch = None;
        ws.session.selection.clear();
        ws.start_tool(ToolKind::OffsetPlane);
        let c = at(&ws, 0);
        assert!(matches!(ws.pick_at(c), Some((Pick::Face { .. }, _))), "a face is behind the square");
        ws.cursor = Some(c);
        ws.update_hover();
        assert!(ws.hover.is_none() && ws.plane_tiles()[0].1.hovered);
        ws.click_at(c, false);
        assert_eq!(tool(&mut ws).square(), Some(0));
        // Off the squares the face still starts it, without squares.
        ws.tool = Tool::Idle;
        ws.start_tool(ToolKind::OffsetPlane);
        ws.click_at(ws.to_screen(DVec3::new(0.0, 0.0, 0.0)).unwrap(), false);
        assert!(tool(&mut ws).square().is_none() && tool(&mut ws).size.is_none());
        assert!(ws.plane_tiles().is_empty());
    }

    #[test]
    fn offset_plane_from_a_square_zoomed_far_in() {
        let mut ws = workspace();
        ws.camera.distance = 0.01;
        pick(&mut ws, 0);
        tool(&mut ws).distance = 1.0;
        ws.commit_tool();
        assert_eq!(ws.session.doc.planes[0].size, 1.0);
    }

    #[test]
    fn no_offset_plane_squares_in_an_open_sketch() {
        let mut ws = workspace();
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.start_tool(ToolKind::OffsetPlane);
        assert!(ws.plane_tiles().is_empty());
    }

    #[test]
    fn the_picked_square_is_gray_while_the_offset_plane_is_dragged() {
        let mut ws = workspace();
        pick(&mut ws, 2);
        tool(&mut ws).dragging = Some((Pos2::ZERO, 0.0));
        assert_eq!(picked(&ws), [false; 3]);
        tool(&mut ws).dragging = None;
        assert_eq!(picked(&ws), [false, false, true]);
    }

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<egui::Event>) {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    /// The app running Offset Plane from the YZ square, its plane `distance` mm out.
    fn running(distance: f64) -> (Workspace, egui::Context) {
        let (mut ws, ctx) = (workspace(), egui::Context::default());
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        pick(&mut ws, 2);
        tool(&mut ws).distance = distance;
        frame(&ctx, &mut ws, Vec::new());
        (ws, ctx)
    }

    /// A click in the open value field is the field's, also when the pointer came to it across another square.
    #[test]
    fn a_click_in_the_value_field_does_not_switch_the_offset_plane() {
        let (mut ws, ctx) = running(8.0);
        ws.numeric = Some("7".into());
        frame(&ctx, &mut ws, Vec::new());
        let field = crate::workspace::viewport::paint::field_rect(&ctx).unwrap();
        let square = spots(&ws, 0).into_iter().find(|p| !field.contains(*p)).unwrap();
        for p in [egui::pos2(900.0, 800.0), square, field.center()] {
            frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(p)]);
        }
        assert_eq!(ws.cursor.and_then(|c| ws.tile_under(c)), Some(0), "the aim is held on the other square");
        for pressed in [true, false] {
            let modifiers = egui::Modifiers::NONE;
            let button = egui::PointerButton::Primary;
            frame(&ctx, &mut ws, vec![egui::Event::PointerButton { pos: field.center(), button, pressed, modifiers }]);
        }
        assert_eq!((tool(&mut ws).square(), ws.numeric.as_deref()), (Some(2), Some("7")));
    }

    /// The value sits in the middle of the lead when there's room, else past the arrow: never over the arrow.
    #[test]
    fn the_offset_plane_value_leaves_its_arrow_free() {
        for (distance, middle) in [(1.0, false), (3.0, false), (40.0, true), (-40.0, true)] {
            let (ws, ctx) = running(distance);
            let (base, dir, ..) = ws.arrow_handle().unwrap();
            let (arrow, ..) = ws.handle_frame(base, dir).unwrap();
            let start = ws.to_screen(DVec3::ZERO).unwrap();
            let (pill, text) = crate::workspace::viewport::paint::value_pills(&ctx).into_iter().next().unwrap();
            let away = pill.center().distance(arrow);
            assert!(away > crate::workspace::viewport::paint::pill_half(&text) + 10.0, "{distance} mm: {away} px from the arrow");
            assert_eq!(pill.center().distance(start + (arrow - start) * 0.5) < 2.0, middle, "{distance} mm");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod world_axis_tests {
    use std::sync::Arc;

    use glam::DVec3;
    use serde_json::{Value, json};
    use shapecraft_doc::Pick;

    use crate::workspace::tools::{AXES, AxisPick, Tool};
    use crate::workspace::{ToolKind, Workspace, step_picks};

    /// A new workspace with these commands run, the open sketch left, drawn once so model points have a place on screen.
    fn ready(setup: &[(&str, Value)]) -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "World axes");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for (id, params) in setup {
            ws.session.execute(id, params).unwrap();
        }
        ws.session.active_sketch = None;
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = egui::Context::default().run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        ws
    }

    fn click(ws: &mut Workspace, p: DVec3) {
        ws.click_at(ws.to_screen(p).unwrap(), false);
    }

    fn hover(ws: &mut Workspace, p: DVec3) {
        ws.cursor = ws.to_screen(p);
        assert!(ws.cursor.is_some());
        ws.update_hover();
    }

    #[test]
    fn hovering_while_editing_profiles_lights_no_body() {
        let mut ws = ready(&[
            ("sketch", json!({"plane": "xy"})),
            ("rectangle", json!({"corner": [0, 0], "opposite": [10, 10]})),
            ("extrude", json!({"sketch": 1, "region": 0, "distance": 1, "result": "new"})),
        ]);
        let step = ws.session.all_steps().len() - 1;
        ws.open_history_step(step);
        hover(&mut ws, DVec3::new(5.0, 5.0, 0.0));
        assert!(ws.hover.is_some(), "the body, until its step's profiles are picked");
        ws.profile_edit = Some((step, ws.session.doc.sketches[0].id));
        hover(&mut ws, DVec3::new(5.0, 5.0, 0.0));
        assert_eq!(ws.hover, None);
        assert_eq!(ws.cursor.and_then(|c| ws.profile_region_at(c)), Some(0));
    }

    #[test]
    fn a_click_in_the_view_adds_and_removes_a_profile() {
        let mut ws = ready(&[
            ("sketch", json!({"plane": "xy"})),
            ("rectangle", json!({"corner": [0, 0], "opposite": [10, 10]})),
            ("rectangle", json!({"corner": [20, 0], "opposite": [30, 10]})),
            ("extrude", json!({"sketch": 1, "region": 0, "distance": 1, "result": "new"})),
        ]);
        let step = ws.session.all_steps().len() - 1;
        let picked = |ws: &Workspace| crate::workspace::step_card::step_profiles(ws, step).unwrap().1;
        ws.open_history_step(step);
        ws.profile_edit = Some((step, ws.session.doc.sketches[0].id));
        click(&mut ws, DVec3::new(25.0, 5.0, 0.0));
        assert_eq!(picked(&ws), [0, 1]);
        click(&mut ws, DVec3::new(25.0, 5.0, 0.0));
        assert_eq!(picked(&ws), [0]);
        click(&mut ws, DVec3::new(5.0, 5.0, 0.0));
        assert!(picked(&ws).is_empty() && ws.session.all_steps()[step].error.is_some());
    }

    /// Revolve started on a rectangle in this plane.
    fn revolving(plane: &str, corner: [f64; 2], opposite: [f64; 2]) -> Workspace {
        let mut ws = ready(&[("sketch", json!({ "plane": plane })), ("rectangle", json!({ "corner": corner, "opposite": opposite }))]);
        ws.session.selection = vec![Pick::Region { sketch: ws.session.doc.sketches[0].id, region: 0 }];
        ws.start_tool(ToolKind::Revolve);
        assert!(matches!(ws.tool, Tool::Revolve(_)), "{:?}", ws.tool);
        ws
    }

    fn axis(ws: &Workspace) -> Option<AxisPick> {
        let Tool::Revolve(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        t.axis
    }

    /// A block on XY, 10 high, picked, and this tool started.
    fn with_block(corner: [f64; 2], opposite: [f64; 2], tool: ToolKind) -> Workspace {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": corner, "opposite": opposite })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
        ]);
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        ws.start_tool(tool);
        ws
    }

    /// A click on a world axis spins the profile around it, on either side of the origin; another click swaps it.
    #[test]
    fn revolve_spins_around_a_clicked_world_axis() {
        for (plane, i) in [("xy", 0), ("xy", 1), ("xz", 2)] {
            let mut ws = revolving(plane, [5.0, 5.0], [15.0, 15.0]);
            click(&mut ws, AXES[i] * -20.0);
            assert_eq!(axis(&ws), Some(AxisPick::World(i)), "{plane}");
            ws.commit_tool();
            let v = ws.session.kernel.mass_props(&ws.session.doc.bodies[0].shape).unwrap().volume;
            assert!((v - std::f64::consts::PI * 2000.0).abs() < 1.0, "{plane} {i}: {v}");
        }
        let mut ws = revolving("xy", [5.0, 5.0], [15.0, 15.0]);
        click(&mut ws, DVec3::X * -20.0);
        click(&mut ws, DVec3::Y * -20.0);
        assert_eq!(axis(&ws), Some(AxisPick::World(1)));
    }

    /// A line of the profile's sketch lying on a world axis is the one picked.
    #[test]
    fn a_sketch_line_wins_over_the_world_axis_under_it() {
        let mut ws = revolving("xy", [0.0, 0.0], [10.0, 10.0]);
        click(&mut ws, DVec3::X * 5.0);
        assert!(matches!(axis(&ws), Some(AxisPick::Line(_))), "{:?}", axis(&ws));
    }

    /// Square to the profile there is no solid to make; switched off, there is no axis to click.
    #[test]
    fn revolve_leaves_axes_it_cannot_use() {
        let mut ws = revolving("xy", [5.0, 5.0], [15.0, 15.0]);
        click(&mut ws, DVec3::Z * -20.0);
        assert_eq!(axis(&ws), None, "Z is square to XY");
        ws.settings.show_axes = false;
        click(&mut ws, DVec3::X * -20.0);
        assert!(matches!(ws.tool, Tool::Idle), "the axes are switched off, that's empty canvas: {:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 0);
    }

    /// Looking straight over a sketch on XZ, Y runs along Z on screen: the one that can't be used doesn't hide the other.
    #[test]
    fn an_axis_revolve_cannot_use_does_not_hide_one_it_can() {
        let mut ws = revolving("xz", [5.0, 5.0], [15.0, 15.0]);
        (ws.camera.target, ws.camera.yaw, ws.camera.pitch) = (DVec3::ZERO, 0.0, 15f64.to_radians());
        let (z, y) = (ws.to_screen(DVec3::Z * -20.0).unwrap(), ws.to_screen(DVec3::Y * -20.0).unwrap());
        assert!((z.x - y.x).abs() < 0.1, "one line on screen: {z} {y}");
        hover(&mut ws, DVec3::Z * -20.0);
        assert_eq!(ws.hover_axis, Some(2));
        click(&mut ws, DVec3::Z * -20.0);
        assert_eq!(axis(&ws), Some(AxisPick::World(2)));
    }

    /// What lights up is what a click takes, and it goes out with the tool or the pointer.
    #[test]
    fn the_axis_under_the_pointer_lights_up() {
        let mut ws = revolving("xy", [5.0, 5.0], [15.0, 15.0]);
        hover(&mut ws, DVec3::X * -20.0);
        assert_eq!((ws.hover_axis, ws.hover), (Some(0), None));
        ws.cursor = None;
        ws.update_hover();
        assert_eq!(ws.hover_axis, None);
        hover(&mut ws, DVec3::X * -20.0);
        ws.tool = Tool::Idle;
        ws.update_hover();
        assert_eq!(ws.hover_axis, None);
    }

    /// The lit axis is drawn as two halves from the origin: as one line from far behind the model to behind the camera,
    /// Z didn't show at all.
    #[test]
    fn the_lit_axis_is_drawn_out_from_the_origin() {
        let mut ws = with_block([5.0, 5.0], [15.0, 15.0], ToolKind::RotateAxis);
        // Close up on a small part, the line still reaches one far from the origin.
        ws.camera.distance = 54.0;
        let before = ws.overlays().len();
        hover(&mut ws, DVec3::Z * -5.0);
        let lit: Vec<(DVec3, DVec3)> = ws.overlays()[before..]
            .iter()
            .filter_map(|o| if let shapecraft_render::Overlay::Line { a, b, .. } = o { Some((*a, *b)) } else { None })
            .collect();
        assert_eq!(lit.len(), 2, "{lit:?}");
        assert!(lit.iter().all(|(a, b)| *a == DVec3::ZERO && b.z.abs() > 1000.0), "{lit:?}");
        assert!(lit[0].1.z * lit[1].1.z < 0.0, "both ways: {lit:?}");
    }

    /// Circular Pattern doesn't take world axes.
    #[test]
    fn circular_pattern_still_ignores_world_axes() {
        let mut ws = with_block([5.0, 5.0], [15.0, 15.0], ToolKind::CircularPattern);
        click(&mut ws, DVec3::Z * -20.0);
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.about.is_none()), "{:?}", ws.tool);
    }

    /// A body turns around a clicked world axis, and the first axis stays.
    #[test]
    fn a_body_turns_around_a_clicked_world_axis() {
        for (i, want) in [(0, [10.0, -10.0, -5.0]), (1, [-10.0, 10.0, -5.0]), (2, [-10.0, -10.0, 5.0])] {
            let mut ws = with_block([5.0, 5.0], [15.0, 15.0], ToolKind::RotateAxis);
            hover(&mut ws, AXES[i] * -20.0);
            assert_eq!(ws.hover_axis, Some(i));
            click(&mut ws, AXES[i] * -20.0);
            click(&mut ws, AXES[(i + 1) % 3] * -20.0);
            let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
            assert_eq!(t.about, Some(AxisPick::World(i)));
            t.angle = 180.0;
            ws.commit_tool();
            let b = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap();
            assert!(((b.min + b.max) / 2.0 - DVec3::from(want)).length() < 1e-3, "axis {i}: {b:?}");
        }
    }

    /// A part centered on the axis still has a handle to drag, clear of the part; its flat top doesn't hide the axis.
    #[test]
    fn a_body_on_the_axis_has_a_handle_beside_it() {
        let mut ws = with_block([-5.0, -5.0], [5.0, 5.0], ToolKind::RotateAxis);
        // Over the top, up the axis from the block's own badge.
        let on_axis = DVec3::Z * 12.0;
        let c = ws.to_screen(on_axis).unwrap();
        assert!(ws.rotate_badge_at(c).is_none() && matches!(ws.pick_at(c), Some((Pick::Face { .. }, _))));
        click(&mut ws, on_axis);
        let Tool::RotateAxis(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert_eq!(t.about, Some(AxisPick::World(2)));
        assert!((t.center - t.foot().unwrap()).length() > 5.0, "{:?}", t.center);
    }

    /// An edge lying on a world axis is the one picked.
    #[test]
    fn an_edge_wins_over_the_world_axis_under_it() {
        let mut ws = with_block([0.0, 0.0], [10.0, 10.0], ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 5.0);
        let Tool::RotateAxis(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert!(matches!(t.about, Some(AxisPick::Topo(Pick::Edge { .. }))), "{:?}", t.about);
    }

    /// A block turned about an origin axis, and that step's Axis ▸ Edit... started.
    fn axis_edit(corner: [f64; 2], opposite: [f64; 2], from: usize) -> (Workspace, usize) {
        let mut ws = with_block(corner, opposite, ToolKind::RotateAxis);
        click(&mut ws, AXES[from] * -20.0);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        assert_eq!(t.about, Some(AxisPick::World(from)));
        t.angle = 90.0;
        ws.commit_tool();
        ws.tool = Tool::Idle;
        let step = ws.session.all_steps().len() - 1;
        ws.open_history_step(step);
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[1];
        step_picks::begin(&mut ws, step, slot, serde_json::Map::new());
        (ws, step)
    }

    fn picked(ws: &Workspace) -> (&[Pick], Option<(DVec3, DVec3)>) {
        let ed = ws.pick_edit.as_ref().unwrap();
        (&ed.picks, ed.line)
    }

    /// The light blue lines drawn over the model.
    fn lit(ws: &Workspace) -> Vec<(DVec3, DVec3)> {
        let blue = shapecraft_render::Rgba::hex(0x4fb3ff);
        let line = |o| match o {
            shapecraft_render::Overlay::Line { a, b, color, .. } if color == blue => Some((a, b)),
            _ => None,
        };
        ws.overlays().into_iter().filter_map(line).collect()
    }

    #[test]
    fn a_steps_axis_picked_again_takes_a_clicked_origin_axis() {
        let (mut ws, step) = axis_edit([5.0, 5.0], [15.0, 15.0], 2);
        hover(&mut ws, DVec3::X * -20.0);
        assert_eq!((ws.hover_axis, ws.hover), (Some(0), None));
        click(&mut ws, DVec3::X * -20.0);
        step_picks::end(&mut ws, true);
        let h = &ws.session.all_steps()[step];
        let p = &h.entries[0].params;
        assert!(h.error.is_none());
        assert_eq!((&p["origin"], &p["axis"]), (&json!([0.0, 0.0, 0.0]), &json!([1.0, 0.0, 0.0])), "{p}");
    }

    #[test]
    fn an_edge_over_an_origin_axis_wins_in_a_steps_axis_edit() {
        let (mut ws, _) = axis_edit([0.0, 0.0], [10.0, 10.0], 0);
        click(&mut ws, DVec3::Z * 5.0);
        assert!(matches!(picked(&ws), ([Pick::Edge { .. }], None)), "{:?}", picked(&ws));
    }

    #[test]
    fn a_flat_face_does_not_hide_the_axis_in_a_steps_axis_edit() {
        let (mut ws, _) = axis_edit([-5.0, -5.0], [5.0, 5.0], 0);
        click(&mut ws, DVec3::Z * 10.0);
        assert_eq!(picked(&ws), (&[][..], Some((DVec3::ZERO, DVec3::Z))));
    }

    /// A block turned about Z with a line of a shown sketch beside it, and that step's Axis ▸ Edit... started.
    fn axis_edit_by_a_line() -> (Workspace, usize, DVec3) {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, 5], "opposite": [15, 15] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("sketch", json!({ "plane": "xz" })),
            ("line", json!({ "a": [20, 0], "b": [20, 10] })),
        ]);
        let body = ws.session.doc.bodies[0].id.0;
        let turn = json!({ "items": [body], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 90, "tool": "axis" });
        ws.session.execute("rotate", &turn).unwrap();
        ws.session.selection.clear();
        let step = ws.session.all_steps().len() - 1;
        ws.open_history_step(step);
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[1];
        step_picks::begin(&mut ws, step, slot, serde_json::Map::new());
        (ws, step, DVec3::new(20.0, 0.0, 5.0))
    }

    #[test]
    fn a_steps_axis_picked_again_takes_a_clicked_sketch_line() {
        let (mut ws, _, on_line) = axis_edit_by_a_line();
        click(&mut ws, on_line);
        let (picks, line) = picked(&ws);
        assert!(matches!(picks, [Pick::SketchEntity { .. }]), "{picks:?}");
        assert!(line.is_some_and(|(o, d)| o.x == 20.0 && d.z.abs() == 1.0), "{line:?}");
    }

    /// A double-click picks as one click does: the sketch under it doesn't open and the step stays rolled back for it.
    #[test]
    fn a_double_click_on_a_sketch_line_picks_it_in_a_steps_axis_edit() {
        let (mut ws, step, on_line) = axis_edit_by_a_line();
        let at = ws.to_screen(on_line).unwrap();
        ws.click_at(at, false);
        ws.double_click(at);
        step_picks::tend(&mut ws);
        let steps: Vec<_> = ws.session.all_steps().iter().map(|h| h.kind.clone()).collect();
        assert!(ws.pick_edit.is_some(), "sketch open: {:?}, steps {steps:?}", ws.session.active_sketch);
        assert_eq!(picked(&ws).0.len(), 1);
        assert_eq!(ws.session.active_sketch, None);
        step_picks::end(&mut ws, true);
        assert_eq!(ws.session.all_steps()[step].entries[0].params["origin"][0], json!(20.0));
    }

    #[test]
    fn origin_axes_switched_off_are_not_picked_in_a_steps_axis_edit() {
        let (mut ws, _) = axis_edit([5.0, 5.0], [15.0, 15.0], 2);
        ws.settings.show_axes = false;
        click(&mut ws, DVec3::X * -20.0);
        assert_eq!(picked(&ws), (&[][..], Some((DVec3::ZERO, DVec3::Z))));
    }

    #[test]
    fn a_steps_axis_is_lit_while_picked_again() {
        let (mut ws, _) = axis_edit([5.0, 5.0], [15.0, 15.0], 2);
        let on = lit(&ws);
        assert_eq!(on.len(), 2, "{on:?}");
        assert!(on.iter().all(|(a, b)| *a == DVec3::ZERO && b.x == 0.0 && b.y == 0.0) && on[0].1.z * on[1].1.z < 0.0, "{on:?}");
        step_picks::take_world_axis(&mut ws, 2);
        assert_eq!(lit(&ws), []);
    }

    #[test]
    fn a_free_line_is_lit_where_it_lies() {
        let (mut ws, _) = axis_edit([5.0, 5.0], [15.0, 15.0], 2);
        let at = DVec3::Z * 10.0;
        ws.pick_edit.as_mut().unwrap().line = Some((at, DVec3::Y));
        let on = lit(&ws);
        assert_eq!(on.len(), 2, "{on:?}");
        assert!(on.iter().all(|(a, b)| *a == at && b.x == 0.0 && b.z == 10.0) && on[0].1.y * on[1].1.y < 0.0, "{on:?}");
    }

    /// Sketch curves turn around a sketch point only.
    #[test]
    fn sketch_curves_leave_the_world_axis() {
        let mut ws = ready(&[("sketch", json!({ "plane": "xy" })), ("circle", json!({ "center": [10, 10], "radius": 3 }))]);
        let sketch = ws.session.doc.sketches[0].id;
        ws.session.active_sketch = Some(sketch);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        ws.start_tool(ToolKind::RotateAxis);
        hover(&mut ws, DVec3::X * -20.0);
        assert_eq!(ws.hover_axis, None);
        click(&mut ws, DVec3::X * -20.0);
        assert!(matches!(&ws.tool, Tool::RotateAxis(t) if t.about.is_none()), "{:?}", ws.tool);
    }

    #[test]
    fn rotate_starts_with_the_face_edge_and_body_that_were_picked() {
        let mut ws = two_blocks(ToolKind::RotateAxis, 0);
        ws.tool = Tool::Idle;
        let (a, b) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        ws.session.selection = vec![Pick::Face { body: a, face: 0 }, Pick::Edge { body: a, edge: 0 }, Pick::Body { body: b }];
        ws.start_tool(ToolKind::RotateAxis);
        let Tool::RotateAxis(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert_eq!(t.counts(), [1, 1, 1], "{t:?}");
        assert!(t.about.is_none() && !t.curves, "{t:?}");
        assert_eq!(ws.session.selection, t.selection());
    }

    #[test]
    fn a_lone_picked_edge_is_what_turns_not_the_axis() {
        let mut ws = two_blocks(ToolKind::RotateAxis, 0);
        ws.tool = Tool::Idle;
        ws.session.selection = vec![Pick::Edge { body: ws.session.doc.bodies[0].id, edge: 0 }];
        ws.start_tool(ToolKind::RotateAxis);
        let Tool::RotateAxis(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert_eq!(t.counts(), [0, 1, 0], "{t:?}");
        assert!(t.about.is_none(), "{t:?}");
    }

    #[test]
    fn rotate_asks_for_faces_edges_and_bodies_under_their_own_names() {
        use shapecraft_doc::ItemId;
        let (b1, b2, b3) = (ItemId(1), ItemId(2), ItemId(3));
        let mut t = crate::workspace::tools::RotateAxisTool {
            picks: vec![
                (Pick::Face { body: b1, face: 4 }, DVec3::ZERO),
                (Pick::Edge { body: b2, edge: 7 }, DVec3::ZERO),
                (Pick::Body { body: b3 }, DVec3::ZERO),
            ],
            about: Some(AxisPick::World(2)),
            axis: Some((DVec3::ZERO, DVec3::Z)),
            ..crate::workspace::tools::RotateAxisTool::waiting()
        };
        let (id, v) = t.request(20.0).unwrap();
        assert_eq!(id, "rotate");
        assert_eq!(v["items"], json!([3]));
        assert_eq!(v["faces"], json!([{ "body": 1, "faces": [4] }]));
        assert_eq!(v["edges"], json!([{ "body": 2, "edge": 7 }]));
        assert_eq!(v["tool"], "axis");
        t.picks.truncate(1);
        let (_, v) = t.request(20.0).unwrap();
        assert!(v.get("items").is_none() && v.get("edges").is_none(), "{v}");
        assert_eq!(v["faces"], json!([{ "body": 1, "faces": [4] }]));
    }

    #[test]
    fn taking_a_body_lets_go_of_its_faces_and_edges() {
        let ws = two_blocks(ToolKind::RotateAxis, 0);
        let (a, b) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        let mut t = crate::workspace::tools::RotateAxisTool {
            picks: vec![
                (Pick::Face { body: a, face: 0 }, DVec3::ZERO),
                (Pick::Face { body: a, face: 1 }, DVec3::ZERO),
                (Pick::Edge { body: a, edge: 0 }, DVec3::ZERO),
                (Pick::Face { body: b, face: 2 }, DVec3::ZERO),
            ],
            ..crate::workspace::tools::RotateAxisTool::waiting()
        };
        t.take_body(&ws.session, a, DVec3::ONE);
        assert_eq!(t.items(), vec![a]);
        assert_eq!(t.faces(), vec![(b, vec![2])]);
        assert!(t.edges().is_empty());
    }

    /// Pattern - Circular started with nothing picked: a click takes the face under it, a double-click the whole
    /// body in its place. Once an arrow is pulled a double-click changes nothing.
    #[test]
    fn a_double_click_gives_a_waiting_circular_pattern_the_whole_body() {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, 5], "opposite": [15, 15] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("deselect_all", json!({})),
        ]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::CircularPattern);
        let at = DVec3::new(10.0, 5.0, 5.0);
        let c = ws.to_screen(at).unwrap();
        click(&mut ws, at);
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.faces.is_some() && t.items.is_empty()), "{:?}", ws.tool);
        assert!(ws.double_click(c), "the second click is taken");
        assert_eq!(ws.session.selection, vec![Pick::Body { body }]);
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.items == [body] && t.faces.is_none()), "{:?}", ws.tool);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.set_axis(DVec3::Z, DVec3::X);
        assert!(!ws.double_click(c), "pulled: not taken");
    }

    /// A 10 mm block and Pattern - Circular waiting for a pick; a point on its front face and one on its top.
    fn waiting_pattern() -> (Workspace, shapecraft_doc::ItemId, DVec3, DVec3) {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, 5], "opposite": [15, 15] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("deselect_all", json!({})),
        ]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::CircularPattern);
        (ws, body, DVec3::new(10.0, 5.0, 5.0), DVec3::new(10.0, 10.0, 10.0))
    }

    fn pattern_faces(ws: &Workspace) -> usize {
        match &ws.tool {
            Tool::CircularPattern(t) => t.faces.as_ref().map_or(0, |f| f.1.len()),
            Tool::Pattern(t) => t.faces.as_ref().map_or(0, |f| f.1.len()),
            _ => 0,
        }
    }

    fn double(ws: &mut Workspace, at: DVec3) -> bool {
        click(ws, at);
        let c = ws.to_screen(at).unwrap();
        ws.double_click(c)
    }

    fn waits(ws: &Workspace) -> bool {
        matches!(ws.tool, Tool::Await { kind: ToolKind::CircularPattern | ToolKind::Pattern, .. }) && ws.session.selection.is_empty()
    }

    /// Before the pull a click adds a face or takes it out; taking out the last one leaves nothing picked.
    #[test]
    fn clicks_add_and_remove_pattern_faces_down_to_none() {
        let (mut ws, _, front, top) = waiting_pattern();
        click(&mut ws, front);
        click(&mut ws, top);
        assert_eq!(pattern_faces(&ws), 2);
        click(&mut ws, front);
        assert_eq!(pattern_faces(&ws), 1);
        click(&mut ws, top);
        assert!(waits(&ws), "{:?}", ws.tool);
    }

    /// With faces picked, a double-click lets go of them and takes the whole body.
    #[test]
    fn a_double_click_swaps_picked_faces_for_the_body() {
        let (mut ws, body, front, top) = waiting_pattern();
        click(&mut ws, front);
        click(&mut ws, top);
        assert!(double(&mut ws, top));
        assert_eq!(ws.session.selection, vec![Pick::Body { body }]);
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.items == [body] && t.faces.is_none()), "{:?}", ws.tool);
    }

    /// With the body picked, a double-click on it lets go of it; a click on one of its faces takes that face in
    /// its place.
    #[test]
    fn a_picked_body_is_let_go_by_a_double_click_and_replaced_by_a_clicked_face() {
        let (mut ws, body, front, top) = waiting_pattern();
        assert!(double(&mut ws, front));
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.items == [body]), "{:?}", ws.tool);
        assert!(double(&mut ws, front));
        assert!(waits(&ws), "{:?}", ws.tool);
        // Picked again, then a single click.
        assert!(double(&mut ws, front));
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.items == [body]), "{:?}", ws.tool);
        click(&mut ws, front);
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.items.is_empty()), "{:?}", ws.tool);
        assert_eq!(pattern_faces(&ws), 1);
        assert!(matches!(ws.session.selection[..], [Pick::Face { .. }]));
        // A second face, then a double-click: the faces go and the body is back.
        click(&mut ws, top);
        assert!(double(&mut ws, top));
        assert_eq!(ws.session.selection, vec![Pick::Body { body }]);
    }

    /// The same block with Pattern - Linear waiting for a pick; a point on its front face and one on its top.
    fn waiting_linear_pattern() -> (Workspace, shapecraft_doc::ItemId, DVec3, DVec3) {
        let (mut ws, body, front, top) = waiting_pattern();
        ws.tool = Tool::Idle;
        ws.start_tool(ToolKind::Pattern);
        assert!(waits(&ws), "{:?}", ws.tool);
        (ws, body, front, top)
    }

    /// Pattern - Linear started with nothing picked: a click takes the face under it, a double-click the whole
    /// body in its place. Once the arrow is pulled a double-click changes nothing.
    #[test]
    fn a_double_click_gives_a_waiting_linear_pattern_the_whole_body() {
        let (mut ws, body, front, _) = waiting_linear_pattern();
        click(&mut ws, front);
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.faces.is_some() && t.items.is_empty()), "{:?}", ws.tool);
        let c = ws.to_screen(front).unwrap();
        assert!(ws.double_click(c), "the second click is taken");
        assert_eq!(ws.session.selection, vec![Pick::Body { body }]);
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.items == [body] && t.faces.is_none()), "{:?}", ws.tool);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.dirs[0].distance, t.dirs[0].count) = (5.0, 3);
        assert!(!ws.double_click(c), "pulled: not taken");
    }

    /// Before the pull a click adds a face or takes it out; taking out the last one leaves nothing picked.
    #[test]
    fn clicks_add_and_remove_linear_pattern_faces_down_to_none() {
        let (mut ws, _, front, top) = waiting_linear_pattern();
        click(&mut ws, front);
        click(&mut ws, top);
        assert_eq!(pattern_faces(&ws), 2);
        click(&mut ws, front);
        assert_eq!(pattern_faces(&ws), 1);
        click(&mut ws, top);
        assert!(waits(&ws), "{:?}", ws.tool);
    }

    /// With faces picked, a double-click lets go of them and takes the whole body.
    #[test]
    fn a_double_click_swaps_linear_pattern_faces_for_the_body() {
        let (mut ws, body, front, top) = waiting_linear_pattern();
        click(&mut ws, front);
        click(&mut ws, top);
        assert!(double(&mut ws, top));
        assert_eq!(ws.session.selection, vec![Pick::Body { body }]);
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.items == [body] && t.faces.is_none()), "{:?}", ws.tool);
    }

    /// With the body picked, a double-click on it lets go of it; a click on one of its faces takes that face in
    /// its place, keeping the quantity.
    #[test]
    fn a_linear_pattern_body_is_let_go_by_a_double_click_and_replaced_by_a_clicked_face() {
        let (mut ws, body, front, _) = waiting_linear_pattern();
        assert!(double(&mut ws, front));
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.items == [body]), "{:?}", ws.tool);
        assert!(double(&mut ws, front));
        assert!(waits(&ws), "{:?}", ws.tool);
        assert!(double(&mut ws, front));
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dirs[0].count = 5;
        click(&mut ws, front);
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.items.is_empty() && t.dirs[0].count == 5), "{:?}", ws.tool);
        assert_eq!(pattern_faces(&ws), 1);
        assert!(matches!(ws.session.selection[..], [Pick::Face { .. }]));
    }

    /// A 10 mm block (x, y 5..15) with nothing picked; its body and the index of its top face.
    fn block_and_top() -> (Workspace, shapecraft_doc::ItemId, u32) {
        let ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, 5], "opposite": [15, 15] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("deselect_all", json!({})),
        ]);
        let body = ws.session.doc.bodies[0].id;
        let c = ws.to_screen(DVec3::new(10.0, 10.0, 10.0)).unwrap();
        let Some((Pick::Face { face, .. }, _)) = ws.pick_at(c) else { panic!("no top face") };
        (ws, body, face)
    }

    #[test]
    fn a_linear_pattern_of_picked_faces_holds_the_faces() {
        let (mut ws, body, top) = block_and_top();
        ws.session.selection = vec![Pick::Face { body, face: top }];
        let t = crate::workspace::tools::PatternTool::from_selection(&ws.session).unwrap();
        assert_eq!(t.faces, Some((body, vec![top])));
        assert!(t.items.is_empty() && !t.on_curves());
        assert!((t.pivot.z - 10.0).abs() < 1e-6, "{:?}", t.pivot);
    }

    #[test]
    fn a_linear_pattern_of_faces_sends_body_and_faces_and_no_result() {
        let (mut ws, body, top) = block_and_top();
        ws.session.selection = vec![Pick::Face { body, face: top }];
        let mut t = crate::workspace::tools::PatternTool::from_selection(&ws.session).unwrap();
        t.result = "union";
        let (id, v) = t.request(5.0);
        assert_eq!(id, "pattern");
        assert_eq!(v["body"], json!(body.0));
        assert_eq!(v["faces"], json!([top]));
        assert!(v.get("result").is_none() && v.get("items").is_none(), "{v}");
    }

    /// With the tool waiting, a click on any face picks that face to turn; a double-click picks the whole body. Neither is
    /// taken as the axis, not even on a round side, which could be.
    #[test]
    fn a_click_picks_the_face_and_a_double_click_the_whole_body_to_turn() {
        for (shape, at) in [("rectangle", DVec3::new(10.0, 5.0, 5.0)), ("circle", DVec3::new(10.0, 5.0, 5.0))] {
            let params = match shape {
                "circle" => json!({ "center": [10, 10], "radius": 5 }),
                _ => json!({ "corner": [5, 5], "opposite": [15, 15] }),
            };
            let mut ws = ready(&[
                ("sketch", json!({ "plane": "xy" })),
                (shape, params),
                ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
                ("deselect_all", json!({})),
            ]);
            let body = ws.session.doc.bodies[0].id;
            ws.start_tool(ToolKind::RotateAxis);
            let c = ws.to_screen(at).unwrap();
            let Some((face @ Pick::Face { .. }, _)) = ws.pick_at(c) else { panic!("{shape}: {:?}", ws.pick_at(c)) };
            click(&mut ws, at);
            assert_eq!(ws.session.selection, vec![face], "{shape}");
            assert!(matches!(&ws.tool, Tool::RotateAxis(t) if t.about.is_none()), "{shape}: {:?}", ws.tool);
            assert!(ws.double_click(c), "{shape}: the second click is taken");
            assert_eq!(ws.session.selection, vec![Pick::Body { body }], "{shape}");
            assert!(matches!(&ws.tool, Tool::RotateAxis(t) if t.items() == [body] && t.about.is_none()), "{shape}: {:?}", ws.tool);
        }
    }

    /// A line of a shown sketch is an axis to turn around, and wins over the world axis it lies on.
    #[test]
    fn a_body_turns_around_a_clicked_sketch_line() {
        for (x, want) in [(0.0, [-10.0, -10.0, 5.0]), (20.0, [30.0, -10.0, 5.0])] {
            let mut ws = ready(&[
                ("sketch", json!({ "plane": "xy" })),
                ("rectangle", json!({ "corner": [5, 5], "opposite": [15, 15] })),
                ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
                ("sketch", json!({ "plane": "xz" })),
                ("line", json!({ "a": [x, 0], "b": [x, 10] })),
            ]);
            ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
            ws.start_tool(ToolKind::RotateAxis);
            let on_line = DVec3::new(x, 0.0, 5.0);
            hover(&mut ws, on_line);
            assert_eq!(ws.hover_axis, None);
            assert!(matches!(ws.hover, Some(Pick::SketchEntity { .. })), "{:?}", ws.hover);
            click(&mut ws, on_line);
            let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
            assert!(matches!(t.about, Some(AxisPick::Topo(Pick::SketchEntity { .. }))), "{:?}", t.about);
            t.angle = 180.0;
            ws.commit_tool();
            let b = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap();
            assert!(((b.min + b.max) / 2.0 - DVec3::from(want)).length() < 1e-3, "x {x}: {b:?}");
        }
    }

    /// A block from 0 to 10 on X and Y, 10 high, nothing picked.
    fn block() -> Workspace {
        ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [0, 0], "opposite": [10, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("deselect_all", json!({})),
        ])
    }

    /// A face and an edge picked bring the tool up: the face's whole body turns around the edge.
    #[test]
    fn a_face_and_an_edge_turn_the_whole_body() {
        let mut ws = block();
        let body = ws.session.doc.bodies[0].id;
        let top = ws.pick_at(ws.to_screen(DVec3::new(5.0, 5.0, 10.0)).unwrap()).unwrap().0;
        let edge = ws.pick_at(ws.to_screen(DVec3::new(10.0, 0.0, 5.0)).unwrap()).unwrap().0;
        assert!(matches!(top, Pick::Face { .. }) && matches!(edge, Pick::Edge { .. }), "{top:?} {edge:?}");
        ws.session.selection = vec![top, edge];
        ws.predict_tool();
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        assert_eq!(t.items(), vec![body]);
        assert!(t.axis.is_some());
        t.angle = 90.0;
        assert_eq!(ws.session.selection, vec![Pick::Body { body }, edge]);
        let before = volume(&ws);
        ws.commit_tool();
        assert!(ws.toasts.is_empty(), "no error: {}", ws.toasts.len());
        assert!((volume(&ws) - before).abs() < 1e-6);
        // The whole block went a quarter turn around the vertical edge at x 10, y 0, whichever way the edge runs.
        let b = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap();
        let mid = (b.min + b.max) / 2.0;
        let turned = [DVec3::new(5.0, -5.0, 5.0), DVec3::new(15.0, 5.0, 5.0)];
        assert!(turned.iter().any(|w| (mid - *w).length() < 1e-3), "{b:?}");
    }

    /// A face, or an edge, picked before the tool: it is what turns, not its whole body, and it stays picked.
    #[test]
    fn a_picked_face_or_edge_starts_the_tool_turning_just_it() {
        for at in [DVec3::new(5.0, 5.0, 10.0), DVec3::new(10.0, 0.0, 5.0)] {
            let mut ws = block();
            let pick = ws.pick_at(ws.to_screen(at).unwrap()).unwrap().0;
            ws.session.selection = vec![pick];
            ws.start_tool(ToolKind::RotateAxis);
            assert!(matches!(&ws.tool, Tool::RotateAxis(t) if t.selection() == [pick] && t.about.is_none()), "{:?}", ws.tool);
            assert_eq!(ws.session.selection, vec![pick]);
        }
    }

    /// Blocks 10 high on XY, one per rectangle, nothing picked.
    fn blocks(rects: &[([f64; 2], [f64; 2])]) -> Workspace {
        let mut setup = Vec::new();
        for (k, (corner, opposite)) in rects.iter().enumerate() {
            setup.push(("sketch", json!({ "plane": "xy" })));
            setup.push(("rectangle", json!({ "corner": corner, "opposite": opposite })));
            setup.push(("extrude", json!({ "sketch": 1 + 2 * k, "region": 0, "distance": 10, "result": "new" })));
        }
        setup.push(("deselect_all", json!({})));
        ready(&setup)
    }

    fn middle(ws: &Workspace, k: usize) -> DVec3 {
        let b = ws.session.kernel.bounds(&ws.session.doc.bodies[k].shape).unwrap();
        (b.min + b.max) / 2.0
    }

    fn turning(ws: &mut Workspace) -> &mut crate::workspace::tools::RotateAxisTool {
        match &mut ws.tool {
            Tool::RotateAxis(t) => t,
            other => panic!("{other:?}"),
        }
    }

    /// Nothing picked: a world axis clicked first is the axis; then a double-click on a face picks its whole body.
    #[test]
    fn the_axis_can_come_first() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let t = turning(&mut ws);
        assert!(t.items().is_empty() && t.about == Some(AxisPick::World(2)), "{t:?}");
        assert!(double(&mut ws, DVec3::new(15.0, 5.0, 10.0)), "the second click is taken");
        assert_eq!(ws.session.selection, vec![Pick::Body { body }]);
        let t = turning(&mut ws);
        assert_eq!(t.items(), vec![body]);
        t.angle = 180.0;
        ws.commit_tool();
        assert!((middle(&ws, 0) - DVec3::new(-15.0, -5.0, 5.0)).length() < 1e-3, "{}", middle(&ws, 0));
    }

    /// Nothing picked: a sketch line clicked first is the axis, then a face of the body is picked.
    #[test]
    fn a_sketch_line_can_be_the_first_click() {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [10, 0], "opposite": [20, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("sketch", json!({ "plane": "xz" })),
            ("line", json!({ "a": [0, 0], "b": [0, 10] })),
            ("deselect_all", json!({})),
        ]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::new(0.0, 0.0, 5.0));
        let t = turning(&mut ws);
        assert!(t.items().is_empty() && matches!(t.about, Some(AxisPick::Topo(Pick::SketchEntity { .. }))), "{t:?}");
        click(&mut ws, DVec3::new(15.0, 5.0, 10.0));
        let t = turning(&mut ws);
        assert!(t.counts() == [1, 0, 0] && t.faces()[0].0 == body, "{t:?}");
    }

    /// Nothing picked: a click on an edge picks that edge to turn, it doesn't become the axis.
    #[test]
    fn an_edge_clicked_first_is_what_turns() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let at = DVec3::new(20.0, 0.0, 5.0);
        let Some((edge @ Pick::Edge { .. }, _)) = ws.pick_at(ws.to_screen(at).unwrap()) else { panic!("no edge") };
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, at);
        let t = turning(&mut ws);
        assert!(t.selection() == [edge] && t.about.is_none(), "{t:?}");
        assert_eq!(ws.session.selection, vec![edge]);
    }

    /// The axis taken first: a click on the body's edge picks that edge to turn, the axis stays.
    #[test]
    fn with_the_axis_taken_an_edge_joins_what_turns() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        click(&mut ws, DVec3::new(20.0, 0.0, 5.0));
        let t = turning(&mut ws);
        assert!(t.counts() == [0, 1, 0] && t.about == Some(AxisPick::World(2)), "{t:?}");
    }

    /// A body turns around an edge of another body, which stays where it is.
    #[test]
    fn an_edge_of_another_body_is_the_axis() {
        let mut ws = blocks(&[([0.0, 0.0], [10.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let (a, b) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        let edge = DVec3::new(30.0, 0.0, 5.0);
        assert!(matches!(ws.pick_at(ws.to_screen(edge).unwrap()), Some((Pick::Edge { body, .. }, _)) if body == b));
        ws.session.selection = vec![Pick::Body { body: a }];
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, edge);
        let t = turning(&mut ws);
        assert!(matches!(t.about, Some(AxisPick::Topo(Pick::Edge { body, .. })) if body == b), "{t:?}");
        t.angle = 180.0;
        ws.commit_tool();
        assert!((middle(&ws, 0) - DVec3::new(55.0, -5.0, 5.0)).length() < 1e-3, "{}", middle(&ws, 0));
        assert!((middle(&ws, 1) - DVec3::new(35.0, 5.0, 5.0)).length() < 1e-3, "{}", middle(&ws, 1));
    }

    /// The axis first, through the body's middle: the handle still has an arm to swing on.
    #[test]
    fn a_body_on_the_axis_still_gets_an_arm() {
        let mut ws = blocks(&[([-5.0, -5.0], [5.0, 5.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        click(&mut ws, DVec3::new(2.0, 2.0, 10.0));
        let t = turning(&mut ws);
        assert!(t.has_picks(), "{t:?}");
        assert!((t.center - t.foot().unwrap()).length() > 1.0, "{t:?}");
    }

    /// An empty click with one half missing applies nothing and ends the tool.
    #[test]
    fn an_empty_click_with_a_half_missing_applies_nothing() {
        for axis_first in [false, true] {
            let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
            ws.start_tool(ToolKind::RotateAxis);
            if axis_first {
                click(&mut ws, DVec3::Z * 20.0);
            } else {
                click(&mut ws, DVec3::new(15.0, 5.0, 10.0));
            }
            assert!(matches!(ws.tool, Tool::RotateAxis(_)), "axis first {axis_first}: {:?}", ws.tool);
            let steps = ws.session.doc.history.len();
            let p = empty(&ws);
            ws.click_at(p, false);
            assert!(matches!(ws.tool, Tool::Idle), "axis first {axis_first}: {:?}", ws.tool);
            assert_eq!(ws.session.doc.history.len(), steps);
            assert!((middle(&ws, 0) - DVec3::new(15.0, 5.0, 5.0)).length() < 1e-6);
            assert!(ws.toasts.is_empty());
        }
    }

    /// While the tool waits for what turns, a body picked in Items is taken.
    #[test]
    fn a_body_picked_in_items_is_what_turns() {
        for axis_first in [false, true] {
            let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
            let body = ws.session.doc.bodies[0].id;
            ws.start_tool(ToolKind::RotateAxis);
            if axis_first {
                click(&mut ws, DVec3::Z * 20.0);
            }
            let _ = ws.run("select", json!({ "picks": [Pick::Body { body }] }));
            let t = turning(&mut ws);
            assert_eq!(t.items(), vec![body], "axis first {axis_first}");
            assert_eq!(t.about.is_some(), axis_first);
        }
    }

    /// A double-click on a body, the axis waiting or already taken, picks the whole body and keeps the axis.
    #[test]
    fn a_double_click_picks_the_body_and_nothing_else() {
        for axis_first in [false, true] {
            let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
            let body = ws.session.doc.bodies[0].id;
            ws.start_tool(ToolKind::RotateAxis);
            if axis_first {
                click(&mut ws, DVec3::Z * 20.0);
            }
            let at = DVec3::new(15.0, 5.0, 10.0);
            click(&mut ws, at);
            let about = turning(&mut ws).about;
            assert!(ws.double_click(ws.to_screen(at).unwrap()), "the second click is taken");
            let t = turning(&mut ws);
            assert_eq!(t.items(), vec![body], "axis first {axis_first}");
            assert_eq!(t.about, about, "axis first {axis_first}");
            assert_eq!(ws.session.selection, vec![Pick::Body { body }]);
        }
    }

    /// Waiting for the axis, a double-click on an edge takes its body to turn: the axis its first click took is let go.
    #[test]
    fn a_double_click_on_an_edge_takes_its_body_not_the_axis() {
        let mut ws = blocks(&[([0.0, 0.0], [10.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let (a, b) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        ws.session.selection = vec![Pick::Body { body: a }];
        ws.start_tool(ToolKind::RotateAxis);
        let edge = DVec3::new(30.0, 0.0, 5.0);
        click(&mut ws, edge);
        assert!(turning(&mut ws).about.is_some(), "the first click is the axis");
        assert!(ws.double_click(ws.to_screen(edge).unwrap()), "the second click is taken");
        let t = turning(&mut ws);
        assert_eq!(t.items(), vec![a, b]);
        assert!(t.about.is_none() && t.axis.is_none(), "{t:?}");
        assert_eq!(ws.session.selection, vec![Pick::Body { body: a }, Pick::Body { body: b }]);
    }

    fn on_screen(ws: &Workspace, p: DVec3) -> egui::Pos2 {
        ws.to_screen(p).unwrap()
    }

    /// The axis alone has no handle, radius or Copy to show: they come with the body.
    #[test]
    fn the_axis_alone_has_no_handle() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let t = turning(&mut ws);
        assert!(t.axis.is_some());
        assert_eq!(t.foot(), None);
        assert_eq!(t.handle_at(0.0), None);
        click(&mut ws, DVec3::new(15.0, 5.0, 10.0));
        assert!(turning(&mut ws).handle_at(0.0).is_some());
    }

    /// Each pick has its badge as soon as it is made, whichever comes first: a cube badge on the face, a target badge at
    /// the origin.
    #[test]
    fn a_badge_comes_with_the_first_pick() {
        let (axis, top) = (DVec3::Z * 20.0, DVec3::new(15.0, 5.0, 10.0));
        for face_first in [true, false] {
            let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
            let (face, origin) = (on_screen(&ws, top), on_screen(&ws, DVec3::ZERO));
            ws.start_tool(ToolKind::RotateAxis);
            assert_eq!((ws.rotate_badge_at(face), ws.rotate_badge_at(origin)), (None, None));
            click(&mut ws, if face_first { top } else { axis });
            let first = if face_first { (Some(Some(0)), None) } else { (None, Some(None)) };
            assert_eq!((ws.rotate_badge_at(face), ws.rotate_badge_at(origin)), first, "face first: {face_first}");
            click(&mut ws, if face_first { axis } else { top });
            let [cube] = ws.rotate_badges_screen()[..] else { panic!("one cube badge") };
            assert_eq!((ws.rotate_badge_at(cube), ws.rotate_badge_at(origin)), (Some(Some(0)), Some(None)));
        }
    }

    /// A face's badge comes up under the pointer: the second click of a double-click still takes the whole body.
    #[test]
    fn a_double_click_takes_the_body_though_the_faces_badge_is_there() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        let top = DVec3::new(15.0, 5.0, 10.0);
        assert!(double(&mut ws, top), "the second click is taken");
        assert_eq!(turning(&mut ws).items(), [body]);
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, top)), Some(Some(0)));
    }

    /// The cube badge lets go of the face and keeps the axis; the next face is taken.
    #[test]
    fn the_cube_badge_lets_go_of_what_turns() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let b = ws.session.doc.bodies[1].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let a_top = DVec3::new(15.0, 5.0, 10.0);
        click(&mut ws, a_top);
        let badge = ws.rotate_badges_screen()[0];
        ws.click_at(badge, false);
        let t = turning(&mut ws);
        assert!(!t.has_picks() && t.about == Some(AxisPick::World(2)), "{t:?}");
        assert!(ws.session.selection.is_empty());
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, a_top)), None);
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, DVec3::ZERO)), Some(None));
        click(&mut ws, DVec3::new(35.0, 5.0, 10.0));
        let t = turning(&mut ws);
        assert!(t.counts() == [1, 0, 0] && t.faces()[0].0 == b, "{t:?}");
    }

    /// The target badge lets go of the axis and keeps the body; an edge of another body becomes the new axis.
    #[test]
    fn the_target_badge_lets_go_of_the_axis() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let (a, b) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let b_top = DVec3::new(35.0, 5.0, 10.0);
        assert!(double(&mut ws, b_top), "the second click is taken");
        click(&mut ws, DVec3::ZERO);
        let t = turning(&mut ws);
        assert!(t.about.is_none() && t.axis.is_none() && t.items() == [b], "{t:?}");
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, b_top)), Some(Some(0)));
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, DVec3::ZERO)), None);
        let edge = DVec3::new(20.0, 0.0, 5.0);
        click(&mut ws, edge);
        let t = turning(&mut ws);
        assert!(matches!(t.about, Some(AxisPick::Topo(Pick::Edge { body, .. })) if body == a), "{t:?}");
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, edge)), Some(None));
    }

    /// A turn applied before a badge click stays as its own step.
    #[test]
    fn an_applied_turn_stays_when_a_badge_is_clicked() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let top = DVec3::new(15.0, 5.0, 10.0);
        assert!(double(&mut ws, top), "the second click is taken");
        turning(&mut ws).angle = 90.0;
        ws.commit_tool();
        let first = middle(&ws, 0);
        assert!((first - DVec3::new(15.0, 5.0, 5.0)).length() > 1.0, "turned: {first}");
        let steps = ws.session.doc.history.len();
        let badge = ws.rotate_badges_screen()[0];
        ws.click_at(badge, false);
        assert!(turning(&mut ws).items().is_empty());
        assert!((middle(&ws, 0) - first).length() < 1e-6, "still turned");
        assert!(double(&mut ws, first + DVec3::Z * 5.0), "the second click is taken");
        turning(&mut ws).angle = 90.0;
        ws.commit_tool();
        assert_eq!(ws.session.doc.history.len(), steps + 1, "a step of its own");
        let _ = ws.run("undo", json!({}));
        assert!((middle(&ws, 0) - first).length() < 1e-6, "undo takes back only the second turn: {}", middle(&ws, 0));
    }

    /// Two bodies picked before the tool: each one's cube badge sits on top of its middle; a click on one lets go of
    /// that body only.
    #[test]
    fn two_bodies_each_have_a_cube_badge_on_their_top() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let b = ws.session.doc.bodies[1].id;
        ws.session.selection = ws.session.doc.bodies.iter().map(|b| Pick::Body { body: b.id }).collect();
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let tops: Vec<DVec3> = turning(&mut ws).picks.iter().map(|p| p.1).collect();
        assert_eq!(tops, vec![DVec3::new(15.0, 5.0, 10.0), DVec3::new(35.0, 5.0, 10.0)], "on top of each");
        assert_eq!(ws.rotate_badges_screen().len(), 2);
        let at = on_screen(&ws, tops[0]);
        assert_eq!(ws.rotate_badge_at(at), Some(Some(0)));
        ws.click_at(at, false);
        assert_eq!(turning(&mut ws).items(), vec![b]);
        assert_eq!(ws.session.selection, vec![Pick::Body { body: b }]);
    }

    /// A body picked before the tool: its cube badge sits on top of it, clear of the handle at its middle.
    #[test]
    fn a_body_picked_first_has_its_badge_clear_of_the_handle() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Body { body }];
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let t = turning(&mut ws).clone();
        let (Some(badge), Some(handle)) = (t.picks.first().map(|p| p.1), t.handle_at(0.0)) else { panic!("{t:?}") };
        assert!((badge - DVec3::new(15.0, 5.0, 10.0)).length() < 1e-6, "{badge}");
        assert!(on_screen(&ws, badge).distance(on_screen(&ws, handle)) > 18.0 + 14.0);
    }

    /// A face clicked, then an edge of its body shift-clicked: the body turns around the edge, and both stay picked.
    #[test]
    fn a_face_then_an_edge_of_its_body_turn_it_around_the_edge() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.click_at(on_screen(&ws, DVec3::new(15.0, 5.0, 10.0)), false);
        ws.click_at(on_screen(&ws, DVec3::new(20.0, 0.0, 5.0)), true);
        assert!(matches!(ws.session.selection.as_slice(), [Pick::Body { .. }, Pick::Edge { .. }]), "{:?}", ws.session.selection);
        let t = turning(&mut ws);
        assert!(t.items() == [body] && t.axis.is_some(), "{t:?}");
    }

    /// While a body turns, a see-through copy of it stays where it was.
    #[test]
    fn a_turning_body_leaves_a_ghost_where_it_was() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        assert!(double(&mut ws, DVec3::new(15.0, 5.0, 10.0)), "the second click is taken");
        turning(&mut ws).angle = 90.0;
        ws.cursor = None;
        ws.update_preview();
        let shown = ws.shown_doc();
        let ghost = shown.body(Workspace::before_id(body)).expect("the body where it was");
        assert!(ghost.mesh.positions.iter().all(|p| p[0] >= 10.0 - 1e-4), "the ghost stays put");
        let turned = shown.body(body).expect("the body");
        assert!(turned.mesh.positions.iter().all(|p| p[0] <= 1e-4), "the body turned round Z");
        drop(shown);
        let ghosts = ws.boolean_ghosts();
        assert!(ghosts.iter().any(|(id, _)| *id == Workspace::before_id(body)), "drawn see-through, its edges showing: {ghosts:?}");
        assert!(ws.split_tints().iter().all(|(id, _)| *id != Workspace::before_id(body)));
    }

    /// Held by its handle, the ghost is see-through grey and the badges step aside; let go, it is see-through teal and
    /// they come back.
    #[test]
    fn the_ghost_is_grey_while_dragging_and_teal_at_rest() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        assert!(double(&mut ws, DVec3::new(15.0, 5.0, 10.0)), "the second click is taken");
        turning(&mut ws).angle = 90.0;
        ws.commit_tool();
        let ghost_tint = |ws: &Workspace| ws.boolean_ghosts().into_iter().find(|(id, _)| *id == Workspace::before_id(body)).map(|(_, c)| c);
        let rest = ghost_tint(&ws).expect("a ghost at rest");
        assert!(rest.2 > rest.0 + 60, "teal at rest: {rest:?}");
        assert!(ws.rotate_badges_screen().len() == 1);
        turning(&mut ws).dragging = Some((0.0, 90.0));
        let held = ghost_tint(&ws).expect("a ghost while dragging");
        assert!(held.2.abs_diff(held.0) < 16, "grey while dragging: {held:?}");
        assert!(ws.rotate_badges_screen().is_empty() && ws.rotate_badge_at(on_screen(&ws, DVec3::ZERO)).is_none());
    }

    /// Turned with Copy on: the body that stays where it was shows picked as usual (plain while the handle is held), its
    /// turned copy plain and unpicked, and no ghost. With Copy off the turned body shows unpicked too.
    #[test]
    fn a_turned_copy_is_plain_and_the_body_it_came_from_picked() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        assert!(double(&mut ws, DVec3::new(15.0, 5.0, 10.0)), "the second click is taken");
        turning(&mut ws).angle = 90.0;
        ws.commit_tool();
        assert_eq!(ws.turned_shows_picked(), Some(Vec::new()));
        turning(&mut ws).copy = true;
        ws.commit_tool();
        let copy = ws.session.doc.bodies.iter().map(|b| b.id).find(|id| *id != body).expect("a turned copy");
        assert_eq!(ws.turned_shows_picked(), Some(vec![Pick::Body { body }]));
        turning(&mut ws).dragging = Some((0.0, 90.0));
        assert_eq!(ws.turned_shows_picked(), Some(Vec::new()), "plain solid grey while the handle is held");
        turning(&mut ws).dragging = None;
        let tints = ws.split_tints();
        assert!(tints.iter().all(|(id, _)| *id != body), "the body where it was keeps its own look: {tints:?}");
        assert!(ws.shown_doc().body(Workspace::before_id(body)).is_none(), "no ghost over the body that stays");
        assert!(ws.shown_doc().body(copy).is_some());
    }

    /// Once the turn is applied (the tool still up), the ghost stays where the body was.
    #[test]
    fn an_applied_turn_keeps_the_ghost_while_the_tool_is_up() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        assert!(double(&mut ws, DVec3::new(15.0, 5.0, 10.0)), "the second click is taken");
        turning(&mut ws).angle = 90.0;
        ws.commit_tool();
        assert!(ws.is_live());
        let shown = ws.shown_doc();
        let ghost = shown.body(Workspace::before_id(body)).expect("the body where it was");
        assert!(ghost.mesh.positions.iter().all(|p| p[0] >= 10.0 - 1e-4), "the ghost stays put");
        drop(shown);
        assert!(ws.pick_doc().body(Workspace::before_id(body)).is_none(), "clicks go through the ghost");
    }

    /// Faces and edges that turn stay see-through where they were, as a body does: grey while the handle is held, teal
    /// once let go. A copy leaves them where they are, so there's nothing to show.
    #[test]
    fn turning_faces_and_edges_stay_see_through_where_they_were() {
        use shapecraft_render::Overlay;
        // A small block on a cylinder's side, and a box.
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Turn");
        for p in [
            json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 15}),
            json!({"kind": "box", "at": [20, 0, 9], "length": 6, "width": 5, "height": 6, "result": "union"}),
            json!({"kind": "box", "at": [45, 0, 0], "length": 18, "width": 18, "height": 15}),
        ] {
            s.execute("primitive", &p).unwrap();
        }
        let (part, block) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
        let mesh = s.doc.bodies[1].mesh.clone();
        let upright = |l: &[[f32; 3]]| l.iter().all(|p| p[0] > 53.9 && p[1] > 8.9);
        let edge = mesh.edge_ids[mesh.edges.iter().position(|l| upright(l)).unwrap()];
        let faces = [2, 3, 5, 6].map(|face| Pick::Face { body: part, face }).to_vec();
        // Each with where all of it was.
        for (picks, angle, lo, hi) in [
            (faces, 60.0, DVec3::new(19.0, -2.5, 9.0), DVec3::new(23.0, 2.5, 15.0)),
            (vec![Pick::Edge { body: block, edge }], 2.0, DVec3::new(54.0, 9.0, 0.0), DVec3::new(54.0, 9.0, 15.0)),
        ] {
            let session = s.fork();
            let mut ws = Workspace::new(session, crate::settings::Settings::default());
            ws.session.selection = picks.clone();
            ws.start_tool(ToolKind::RotateAxis);
            let t = turning(&mut ws);
            assert_eq!(t.selection(), picks);
            t.about = Some(crate::workspace::tools::AxisPick::World(2));
            t.axis = Some((DVec3::ZERO, DVec3::Z));
            // The colours of the faces and lines drawn all within where the picks were, and the box around them.
            let ghost = |ws: &Workspace| {
                let within = |p: &DVec3| p.cmpge(lo - 0.6).all() && p.cmple(hi + 0.6).all();
                let (mut colours, mut points) = (Vec::new(), Vec::new());
                for o in ws.overlays() {
                    let (color, p) = match o {
                        Overlay::Fill { tris, color } => (color, tris.into_flattened()),
                        Overlay::Line { a, b, color, .. } => (color, vec![a, b]),
                        _ => continue,
                    };
                    if !p.is_empty() && p.iter().all(within) {
                        colours.push(color);
                        points.extend(p);
                    }
                }
                let far = points.iter().copied().reduce(DVec3::max);
                (colours, far.is_some_and(|p| p.distance(hi) < 1e-3))
            };
            assert!(ghost(&ws).0.is_empty(), "nothing has turned yet");
            turning(&mut ws).angle = angle;
            turning(&mut ws).dragging = Some((0.0, angle));
            ws.cursor = None;
            ws.update_preview();
            assert!(ws.has_live_preview(), "{:?}", ws.preview.as_ref().and_then(|p| p.error.clone()));
            let (held, whole) = ghost(&ws);
            assert!(whole && held.iter().all(|c| c.2.abs_diff(c.0) < 16), "grey while dragging: {held:?}");
            turning(&mut ws).dragging = None;
            ws.commit_tool();
            assert!(ws.is_live());
            let (rest, whole) = ghost(&ws);
            assert!(whole && rest.iter().all(|c| c.2 > c.0 + 60), "teal at rest: {rest:?}");
            turning(&mut ws).copy = true;
            assert!(ghost(&ws).0.is_empty(), "a copy leaves them where they are");
        }
    }

    /// The cube badge stays where the body was while it turns, and is clicked where it is drawn.
    #[test]
    fn the_cube_badge_stays_where_the_body_was() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        assert!(double(&mut ws, DVec3::new(17.0, 7.0, 10.0)), "the second click is taken");
        let before = ws.rotate_badges_screen();
        turning(&mut ws).angle = 90.0;
        assert_eq!(ws.rotate_badges_screen(), before);
        let [at] = before[..] else { panic!("no badge") };
        assert_eq!(ws.rotate_badge_at(at), Some(Some(0)));
    }

    /// A body clicked right over its handle: the cube badge moves off the handle and its arrows, toward the axis.
    #[test]
    fn the_cube_badge_keeps_off_the_handle() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let middle = on_screen(&ws, DVec3::new(15.0, 5.0, 5.0));
        ws.click_at(middle, false);
        assert!(ws.double_click(middle), "the second click takes the body");
        let t = turning(&mut ws).clone();
        let (Some(handle), Some(foot)) = (t.handle_at(0.0), t.foot()) else { panic!("{t:?}") };
        let (handle, foot) = (on_screen(&ws, handle), on_screen(&ws, foot));
        let [badge] = ws.rotate_badges_screen()[..] else { panic!("no badge") };
        assert!(badge.distance(handle) >= 47.0, "{badge:?} vs {handle:?}");
        assert!(badge.distance(foot) < handle.distance(foot), "toward the axis");
    }

    /// The target badge clicked after a turn: what turns is measured where it went, not where it was.
    #[test]
    fn letting_go_of_the_axis_after_a_turn_measures_the_body_again() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        assert!(double(&mut ws, DVec3::new(15.0, 5.0, 10.0)), "the second click is taken");
        turning(&mut ws).angle = 90.0;
        ws.commit_tool();
        let moved = middle(&ws, 0);
        ws.click_at(on_screen(&ws, DVec3::ZERO), false);
        let t = turning(&mut ws);
        assert!(t.axis.is_none() && !t.items().is_empty());
        assert!((t.center - moved).length() < 1e-6, "{} vs {moved}", t.center);
        assert!(t.picks.first().is_some_and(|p| (p.1 - moved).truncate().length() < 1e-6), "{:?}", t.picks);
    }

    /// Rotate Sketch Around Axis with its sketch point picked still says to drag or type.
    #[test]
    fn turning_curves_around_a_point_asks_for_an_angle() {
        let t = crate::workspace::tools::RotateAxisTool {
            curves: true,
            about: Some(crate::workspace::tools::AxisPick::World(2)),
            ..crate::workspace::tools::RotateAxisTool::waiting()
        };
        assert_eq!(Tool::RotateAxis(t).hint().map(|h| h.1), Some("Drag the handle around the axis, or type an angle"));
    }

    /// A body and an edge picked bring the tool up with both badges; a badge click keeps the tool running.
    #[test]
    fn the_predicted_tool_shows_badges() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        let edge = ws.pick_at(on_screen(&ws, DVec3::new(20.0, 0.0, 5.0))).unwrap().0;
        assert!(matches!(edge, Pick::Edge { .. }), "{edge:?}");
        ws.session.selection = vec![Pick::Body { body }, edge];
        ws.predict_tool();
        assert!(ws.predicted);
        let foot = on_screen(&ws, DVec3::new(20.0, 0.0, 5.0));
        assert_eq!(ws.rotate_badge_at(foot), Some(None));
        ws.click_at(foot, false);
        assert!(!ws.predicted);
        let t = turning(&mut ws);
        assert!(t.about.is_none() && t.items() == [body], "{t:?}");
    }

    /// Preferences ▸ A picked flat face starts: Offset Face, or Extrude for one flat face.
    #[test]
    fn a_picked_face_starts_what_preferences_say() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let pull = |ws: &mut Workspace, at: DVec3, shift| {
            let p = on_screen(ws, at);
            ws.click_at(p, shift);
        };
        pull(&mut ws, DVec3::new(15.0, 5.0, 10.0), false);
        assert!(matches!(ws.tool, Tool::OffsetFace(_)) && ws.predicted, "as it was: {:?}", ws.tool);
        ws.settings.face_starts = "Extrude".into();
        pull(&mut ws, DVec3::new(35.0, 5.0, 10.0), false);
        assert!(matches!(ws.tool, Tool::Extrude(_)) && ws.predicted, "{:?}", ws.tool);
        // Another face picked with it: both offset; on its own again, it extrudes.
        pull(&mut ws, DVec3::new(15.0, 5.0, 10.0), true);
        assert_eq!(ws.session.selection.len(), 2);
        assert!(matches!(ws.tool, Tool::OffsetFace(_)), "{:?}", ws.tool);
        pull(&mut ws, DVec3::new(15.0, 5.0, 10.0), false);
        assert!(matches!(ws.tool, Tool::Extrude(_)), "{:?}", ws.tool);
        // A round face has no profile to extrude.
        ws.session.execute("primitive", &json!({"kind": "cylinder", "at": [25, 20, 0], "diameter": 4, "height": 10})).unwrap();
        let body = ws.session.doc.bodies[2].id;
        let round = |f: &u32| {
            matches!(ws.session.kernel.axis_of(&ws.session.doc.bodies[2].shape, shapecraft_kernel::SubShape::Face(*f)), Ok(Some(_)))
        };
        let face = (0..3)
            .find(|f| {
                round(f) && crate::workspace::tools::ExtrudeTool::profile_middle(&ws.session, Pick::Face { body, face: *f }).is_none()
            })
            .unwrap();
        ws.session.selection = vec![Pick::Face { body, face }];
        ws.repredict();
        assert!(matches!(ws.tool, Tool::OffsetFace(_)), "{:?}", ws.tool);
    }

    #[test]
    fn a_face_click_joins_what_turns_and_a_second_click_takes_it_out() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        click(&mut ws, DVec3::new(15.0, 5.0, 10.0));
        let t = turning(&mut ws);
        assert_eq!(t.counts(), [1, 0, 0], "{t:?}");
        let (_, v) = t.request(10.0).unwrap();
        assert!(v.get("items").is_none() && v["faces"][0]["body"] == json!(body.0), "{v}");
        // Elsewhere on the same face, clear of its badge.
        let again = DVec3::new(11.0, 1.0, 10.0);
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, again)), None);
        click(&mut ws, again);
        assert_eq!(turning(&mut ws).counts(), [0, 0, 0]);
        assert!(ws.session.selection.is_empty());
    }

    #[test]
    fn an_edge_click_is_the_axis_until_there_is_one_then_it_turns() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Body { body }];
        ws.start_tool(ToolKind::RotateAxis);
        let (upright, other) = (DVec3::new(20.0, 0.0, 5.0), DVec3::new(15.0, 0.0, 10.0));
        for at in [upright, other] {
            assert!(matches!(ws.pick_at(on_screen(&ws, at)), Some((Pick::Edge { .. }, _))), "{at}");
        }
        click(&mut ws, upright);
        let t = turning(&mut ws);
        assert!(t.about.is_some() && t.counts() == [0, 0, 1], "{t:?}");
        let axis = t.axis;
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, other)), None);
        click(&mut ws, other);
        let t = turning(&mut ws);
        assert_eq!(t.counts(), [0, 1, 1], "{t:?}");
        assert_eq!(t.axis, axis);
    }

    #[test]
    fn with_the_card_picking_what_turns_an_edge_click_never_becomes_the_axis() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0])]);
        let body = ws.session.doc.bodies[0].id;
        ws.session.selection = vec![Pick::Body { body }];
        ws.start_tool(ToolKind::RotateAxis);
        turning(&mut ws).picking_turned = true;
        click(&mut ws, DVec3::new(20.0, 0.0, 5.0));
        let t = turning(&mut ws);
        assert!(t.counts() == [0, 1, 1] && t.about.is_none(), "{t:?}");
    }

    #[test]
    fn a_double_click_takes_the_body_and_lets_go_of_its_faces() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let b1 = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let (top, front) = (DVec3::new(15.0, 5.0, 10.0), DVec3::new(15.0, 0.0, 5.0));
        assert!(matches!(ws.pick_at(on_screen(&ws, front)), Some((Pick::Face { .. }, _))));
        click(&mut ws, top);
        click(&mut ws, front);
        assert_eq!(turning(&mut ws).counts(), [2, 0, 0]);
        let spot = DVec3::new(12.0, 7.0, 10.0);
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, spot)), None);
        assert!(double(&mut ws, spot), "the second click is taken");
        let t = turning(&mut ws);
        assert_eq!(t.items(), vec![b1]);
        assert!(t.faces().is_empty(), "{t:?}");
        assert_eq!(t.about, Some(AxisPick::World(2)));
        let (_, v) = t.request(10.0).unwrap();
        assert_eq!(v["items"], json!([b1.0]));
        assert!(v.get("faces").is_none(), "{v}");
        assert_eq!(ws.session.selection, vec![Pick::Body { body: b1 }]);
    }

    #[test]
    fn each_pick_has_its_own_badge_and_a_click_on_one_lets_go_of_that_pick() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0]), ([50.0, 0.0], [60.0, 10.0])]);
        let b3 = ws.session.doc.bodies[2].id;
        let face = ws.pick_at(on_screen(&ws, DVec3::new(15.0, 5.0, 10.0))).unwrap().0;
        let edge = ws.pick_at(on_screen(&ws, DVec3::new(40.0, 0.0, 5.0))).unwrap().0;
        assert!(matches!(face, Pick::Face { .. }) && matches!(edge, Pick::Edge { .. }), "{face:?} {edge:?}");
        ws.session.selection = vec![face, edge, Pick::Body { body: b3 }];
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let badges = ws.rotate_badges_screen();
        assert_eq!(badges.len(), 3);
        assert_eq!(ws.rotate_badge_at(badges[1]), Some(Some(1)));
        ws.click_at(badges[1], false);
        let t = turning(&mut ws);
        assert_eq!(t.counts(), [1, 0, 1], "{t:?}");
        assert_eq!(t.about, Some(AxisPick::World(2)));
        assert_eq!(ws.session.selection, vec![face, Pick::Body { body: b3 }]);
    }

    #[test]
    fn a_pick_changed_after_a_turn_reads_the_faces_where_they_went() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let b1 = ws.session.doc.bodies[0].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let side = DVec3::new(15.0, 0.0, 5.0);
        assert!(matches!(ws.pick_at(on_screen(&ws, side)), Some((Pick::Face { .. }, _))));
        click(&mut ws, side);
        let steps = ws.session.doc.history.len();
        turning(&mut ws).angle = 10.0;
        ws.commit_tool();
        assert!(ws.toasts.is_empty(), "the turn applied");
        assert_eq!(ws.session.doc.history.len(), steps + 1);
        let turned = ws.session.selection.clone();
        let other = DVec3::new(35.0, 5.0, 10.0);
        assert_eq!(ws.rotate_badge_at(on_screen(&ws, other)), None);
        click(&mut ws, other);
        assert_eq!(ws.session.doc.history.len(), steps + 1, "the turn stays");
        let t = turning(&mut ws);
        let faces: Vec<Pick> = t.selection().into_iter().filter(|p| matches!(p, Pick::Face { body, .. } if *body == b1)).collect();
        assert!(!faces.is_empty() && faces.iter().all(|p| turned.contains(p)), "{faces:?} vs {turned:?}");
        assert_eq!(t.angle, 0.0);
    }

    /// Pulled back to 0°: the turn goes and the picks are the faces of the model as it is again.
    #[test]
    fn a_turn_pulled_back_to_nothing_picks_the_faces_as_they_were() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        click(&mut ws, DVec3::new(15.0, 0.0, 5.0));
        let picked = turning(&mut ws).selection();
        let steps = ws.session.doc.history.len();
        turning(&mut ws).angle = 10.0;
        ws.commit_tool();
        assert_eq!(ws.session.doc.history.len(), steps + 1, "the turn applied");
        assert_ne!(ws.session.selection, picked, "the face has another number after the turn");
        turning(&mut ws).angle = 0.0;
        ws.commit_tool();
        assert_eq!(ws.session.doc.history.len(), steps, "the turn is gone");
        assert_eq!(ws.session.selection, picked);
    }

    #[test]
    fn a_badge_clicked_after_a_turn_lets_go_of_that_pick_and_keeps_the_rest_where_they_went() {
        let mut ws = blocks(&[([10.0, 0.0], [20.0, 10.0]), ([30.0, 0.0], [40.0, 10.0])]);
        let b2 = ws.session.doc.bodies[1].id;
        ws.start_tool(ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * 20.0);
        let side = DVec3::new(15.0, 0.0, 5.0);
        assert!(matches!(ws.pick_at(on_screen(&ws, side)), Some((Pick::Face { .. }, _))));
        click(&mut ws, side);
        assert!(double(&mut ws, DVec3::new(35.0, 5.0, 10.0)), "the second click is taken");
        assert_eq!(turning(&mut ws).counts(), [1, 0, 1]);
        let steps = ws.session.doc.history.len();
        turning(&mut ws).angle = 10.0;
        ws.commit_tool();
        assert!(ws.toasts.is_empty() && ws.is_live(), "the turn applied");
        assert_eq!(ws.session.doc.history.len(), steps + 1);
        let turned = ws.session.selection.clone();
        let k = turning(&mut ws).picks.iter().position(|(p, _)| *p == Pick::Body { body: b2 }).unwrap();
        let badge = ws.rotate_badges_screen()[k];
        assert_eq!(ws.rotate_badge_at(badge), Some(Some(k)));
        ws.click_at(badge, false);
        assert_eq!(ws.session.doc.history.len(), steps + 1, "the turn stays");
        let t = turning(&mut ws);
        assert!(t.items().is_empty(), "{t:?}");
        let faces: Vec<Pick> = t.selection().into_iter().filter(|p| matches!(p, Pick::Face { .. })).collect();
        assert!(!faces.is_empty() && faces.iter().all(|p| turned.contains(p)), "{faces:?} vs {turned:?}");
        assert_eq!(t.angle, 0.0);
    }

    /// A spot near the window's corner where nothing is: no model, origin square, world axis or plane square.
    fn empty(ws: &Workspace) -> egui::Pos2 {
        let p = egui::pos2(60.0, 840.0);
        assert!(ws.empty_canvas_at(p), "something is under {p:?}");
        p
    }

    fn volume(ws: &Workspace) -> f64 {
        ws.session.doc.bodies.iter().map(|b| ws.session.kernel.mass_props(&b.shape).unwrap().volume).sum()
    }

    /// Rotate Around Axis started from the toolbar: an empty click turns the body and ends the tool.
    #[test]
    fn an_empty_click_turns_a_body_around_its_axis() {
        let mut ws = with_block([5.0, 5.0], [15.0, 15.0], ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * -20.0);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.angle = 180.0;
        // The turn applies live, as a pull of its handle does; the tool stays up.
        ws.commit_tool();
        assert!(ws.is_live() && matches!(ws.tool, Tool::RotateAxis(_)), "{:?}", ws.tool);
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        let b = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap();
        assert!(((b.min + b.max) / 2.0 - DVec3::new(-10.0, -10.0, 5.0)).length() < 1e-3, "{b:?}");
    }

    #[test]
    fn an_empty_click_makes_the_revolve() {
        let mut ws = revolving("xy", [5.0, 5.0], [15.0, 15.0]);
        click(&mut ws, DVec3::X * -20.0);
        let Tool::Revolve(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.angle = 360.0;
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 1);
        assert!((volume(&ws) - std::f64::consts::PI * 2000.0).abs() < 1.0, "{}", volume(&ws));
    }

    /// Two blocks overlapping by 5 along X, both picked, a tool started.
    fn two_blocks(tool: ToolKind, picked: usize) -> Workspace {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [0, 0], "opposite": [10, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [5, 0], "opposite": [15, 10] })),
            ("extrude", json!({ "sketch": 3, "region": 0, "distance": 10, "result": "new" })),
        ]);
        ws.session.active_sketch = None;
        ws.session.selection = ws.session.doc.bodies.iter().take(picked).map(|b| Pick::Body { body: b.id }).collect();
        ws.start_tool(tool);
        ws
    }

    #[test]
    fn an_empty_click_makes_the_union() {
        let mut ws = two_blocks(ToolKind::Union, 2);
        assert_eq!(ws.session.doc.bodies.len(), 2);
        assert!(matches!(ws.tool, Tool::Boolean(_)), "{:?}", ws.tool);
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 1);
    }

    /// Started with nothing picked, Subtract takes the first body clicked to cut from and the next to cut with.
    #[test]
    fn subtract_started_with_nothing_picked_takes_clicked_bodies() {
        let mut ws = two_blocks(ToolKind::Subtract, 0);
        let (a, b) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        click(&mut ws, DVec3::new(2.0, 0.0, 5.0));
        assert!(matches!(&ws.tool, Tool::Boolean(t) if t.targets == [a] && t.tools.is_empty()), "{:?}", ws.tool);
        click(&mut ws, DVec3::new(15.0, 5.0, 5.0));
        assert!(matches!(&ws.tool, Tool::Boolean(t) if t.targets == [a] && t.tools == [b]), "{:?}", ws.tool);
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 1);
    }

    #[test]
    fn an_empty_click_makes_the_linear_pattern() {
        let mut ws = with_block([5.0, 5.0], [15.0, 15.0], ToolKind::Pattern);
        let before = volume(&ws);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.dirs[0].distance, t.dirs[0].count) = (20.0, 2);
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!((volume(&ws) - 2.0 * before).abs() < 1.0, "{} vs {before}", volume(&ws));
    }

    #[test]
    fn an_empty_click_makes_the_circular_pattern() {
        let mut ws = with_block([0.0, 0.0], [10.0, 10.0], ToolKind::CircularPattern);
        let before = volume(&ws);
        click(&mut ws, DVec3::new(0.0, 0.0, 5.0));
        let Tool::CircularPattern(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.ready(), "{t:?}");
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!(volume(&ws) > before + 1.0, "{} vs {before}", volume(&ws));
    }

    #[test]
    fn an_empty_click_makes_the_offset_plane() {
        let mut ws = ready(&[]);
        ws.start_tool(ToolKind::OffsetPlane);
        let m = ws.origin_tile_side();
        click(&mut ws, DVec3::new(m, -m, 0.0));
        let Tool::OffsetPlane(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.distance = 10.0;
        let planes = ws.session.doc.planes.len();
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.planes.len(), planes + 1);
    }

    /// A 10 mm block on XY with its top front edge picked, as a click picks it.
    fn block_with_edge() -> Workspace {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [0, 0], "opposite": [10, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
        ]);
        let at = DVec3::new(5.0, 0.0, 10.0);
        let Some((p @ Pick::Edge { .. }, hit)) = ws.pick_at(ws.to_screen(at).unwrap()) else { panic!("no edge at {at}") };
        ws.session.selection = vec![p];
        ws.last_hit = Some(hit);
        ws
    }

    #[test]
    fn an_empty_click_keeps_the_replaced_face() {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [0, 0], "opposite": [10, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [20, 0], "opposite": [30, 10] })),
            ("extrude", json!({ "sketch": 3, "region": 0, "distance": 20, "result": "new" })),
        ]);
        let top = DVec3::new(5.0, 5.0, 10.0);
        let Some((p @ Pick::Face { .. }, hit)) = ws.pick_at(ws.to_screen(top).unwrap()) else { panic!("no face at {top}") };
        ws.session.selection = vec![p];
        ws.last_hit = Some(hit);
        ws.start_tool(ToolKind::ReplaceFace);
        click(&mut ws, DVec3::new(25.0, 5.0, 20.0));
        assert!(ws.is_live(), "{:?}", ws.tool);
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!(ws.live_step.is_none());
        let b = ws.session.kernel.bounds(&ws.session.doc.bodies[0].shape).unwrap();
        assert!((b.max.z - 20.0).abs() < 1e-6, "{b:?}");
    }

    #[test]
    fn an_empty_click_makes_the_offset_edge() {
        let mut ws = ready(&[
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [0, 0], "opposite": [10, 10] })),
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
        ]);
        let top = DVec3::new(5.0, 5.0, 10.0);
        let Some((p @ Pick::Face { .. }, _)) = ws.pick_at(ws.to_screen(top).unwrap()) else { panic!("no face at {top}") };
        ws.session.selection = vec![p];
        ws.start_tool(ToolKind::OffsetEdge);
        let Tool::OffsetEdge(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.distance = -2.0;
        let sketches = ws.session.doc.sketches.len();
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.sketches.len(), sketches + 1);
    }

    #[test]
    fn an_empty_click_makes_the_body_edge_offset() {
        let mut ws = block_with_edge();
        assert!(matches!(ws.session.selection.as_slice(), [Pick::Edge { .. }]), "{:?}", ws.session.selection);
        ws.start_tool(ToolKind::OffsetEdge);
        let Tool::BodyEdgeOffset(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.distance = 2.0;
        let steps = ws.session.undo_depth();
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!(ws.session.undo_depth() > steps);
    }

    #[test]
    fn an_empty_click_keeps_the_edge_plane() {
        let mut ws = block_with_edge();
        let planes = ws.session.doc.planes.len();
        ws.start_tool(ToolKind::PlaneEdge);
        assert!(matches!(ws.tool, Tool::EdgePlane(_)), "{:?}", ws.tool);
        assert!(ws.is_live());
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.planes.len(), planes + 1);
    }

    #[test]
    fn an_empty_click_keeps_the_split() {
        let mut ws = with_block([-5.0, -5.0], [5.0, 5.0], ToolKind::SplitBody);
        let m = ws.origin_tile_side();
        // The YZ plane square splits the block in two.
        let yz = ws.to_screen(DVec3::new(0.0, -m, m)).unwrap();
        ws.click_at(yz, false);
        assert!(ws.is_live(), "{:?}", ws.tool);
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!(ws.live_step.is_none());
        assert_eq!(ws.session.doc.bodies.len(), 2);
    }

    /// A sketch on XY with a circle at (10, 10), radius 3, and `more`, left open; the circle picked and `tool` started.
    fn sketching(more: &[(&str, Value)], tool: ToolKind) -> Workspace {
        let mut setup = vec![("sketch", json!({ "plane": "xy" })), ("circle", json!({ "center": [10, 10], "radius": 3 }))];
        setup.extend(more.iter().cloned());
        let mut ws = ready(&setup);
        let sketch = ws.session.doc.sketches[0].id;
        ws.session.active_sketch = Some(sketch);
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        ws.start_tool(tool);
        ws
    }

    fn curves(ws: &Workspace) -> usize {
        ws.session.doc.sketches[0].entities.len()
    }

    fn first_centre(ws: &Workspace) -> glam::DVec2 {
        match ws.session.doc.sketches[0].entities[0] {
            shapecraft_doc::SketchEntity::Circle { center, .. } => center,
            ref e => panic!("{e:?}"),
        }
    }

    #[test]
    fn an_empty_click_in_a_sketch_makes_the_offset() {
        let mut ws = sketching(&[], ToolKind::OffsetEdge);
        let Tool::OffsetEdge(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.distance = 2.0;
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(curves(&ws), 2);
        assert!(ws.session.active_sketch.is_some());
    }

    #[test]
    fn an_empty_click_in_a_sketch_makes_the_linear_pattern() {
        let mut ws = sketching(&[], ToolKind::Pattern);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dirs[0].distance = 20.0;
        t.dirs[0].count = 2;
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(curves(&ws), 2);
    }

    #[test]
    fn an_empty_click_in_a_sketch_makes_the_circular_pattern() {
        let mut ws = sketching(&[("circle", json!({ "center": [0, 0], "radius": 1 }))], ToolKind::CircularPattern);
        // The second circle is the centre it goes around.
        click(&mut ws, DVec3::new(1.0, 0.0, 0.0));
        let Tool::CircularPattern(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.ready(), "{t:?}");
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!(curves(&ws) > 2, "{}", curves(&ws));
    }

    #[test]
    fn an_empty_click_in_a_sketch_turns_the_curves() {
        let mut ws = sketching(&[("line", json!({ "a": [0, 0], "b": [0, 5] }))], ToolKind::RotateAxis);
        // The line's end at the origin is the point it turns around.
        click(&mut ws, DVec3::ZERO);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.about.is_some(), "{:?}", t.about);
        t.angle = 180.0;
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!((first_centre(&ws) - glam::DVec2::new(-10.0, -10.0)).length() < 1e-6, "{:?}", first_centre(&ws));
    }

    /// A turn already applied, then another angle typed: the empty click applies the typed one, the next one ends it.
    #[test]
    fn an_empty_click_in_a_sketch_takes_a_typed_angle() {
        let mut ws = sketching(&[("line", json!({ "a": [0, 0], "b": [0, 5] }))], ToolKind::RotateAxis);
        click(&mut ws, DVec3::ZERO);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.angle = 30.0;
        ws.commit_tool();
        assert!(ws.is_live(), "{:?}", ws.tool);
        ws.numeric = Some("90".into());
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::RotateAxis(_)) && ws.numeric.is_none(), "{:?}", ws.tool);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!((first_centre(&ws) - glam::DVec2::new(-10.0, 10.0)).length() < 1e-6, "{:?}", first_centre(&ws));
    }

    #[test]
    fn an_empty_click_in_a_sketch_ends_the_move() {
        let mut ws = sketching(&[], ToolKind::Move);
        let Tool::Move(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.items.is_empty());
        t.value = 5.0;
        // The move applies live, as a drag does; the tool stays up.
        ws.commit_tool();
        assert!(matches!(ws.tool, Tool::Move(_)), "{:?}", ws.tool);
        assert!((first_centre(&ws) - glam::DVec2::new(15.0, 10.0)).length() < 1e-6, "{:?}", first_centre(&ws));
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!((first_centre(&ws) - glam::DVec2::new(15.0, 10.0)).length() < 1e-6, "{:?}", first_centre(&ws));
    }

    #[test]
    fn an_empty_click_in_a_sketch_cancels_a_tool_that_is_not_ready() {
        for tool in [ToolKind::Pattern, ToolKind::CircularPattern, ToolKind::OffsetEdge, ToolKind::RotateAxis] {
            let mut ws = sketching(&[], tool);
            assert!(!matches!(ws.tool, Tool::Idle));
            let p = empty(&ws);
            ws.click_at(p, false);
            assert!(matches!(ws.tool, Tool::Idle), "{tool:?}: {:?}", ws.tool);
            assert!(ws.session.selection.is_empty(), "{tool:?}");
            assert!(ws.session.active_sketch.is_some(), "the sketch stays open");
            assert_eq!(curves(&ws), 1);
        }
    }

    /// The first click takes the number being typed, the next one makes it.
    #[test]
    fn an_empty_click_takes_the_number_being_typed_first() {
        let mut ws = sketching(&[], ToolKind::OffsetEdge);
        ws.numeric = Some("2".into());
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(&ws.tool, Tool::OffsetEdge(t) if t.distance == 2.0) && ws.numeric.is_none(), "{:?}", ws.tool);
        assert_eq!(curves(&ws), 1);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(curves(&ws), 2);

        let mut ws = revolving("xy", [5.0, 5.0], [15.0, 15.0]);
        click(&mut ws, DVec3::X * -20.0);
        ws.numeric = Some("90".into());
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(&ws.tool, Tool::Revolve(t) if t.angle == 90.0), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 0);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 1);
    }

    #[test]
    fn a_click_on_a_curve_in_a_sketch_does_not_apply_the_tool() {
        let mut ws = sketching(&[("circle", json!({ "center": [30, 10], "radius": 3 }))], ToolKind::Pattern);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.dirs[0].distance, t.dirs[0].count) = (20.0, 2);
        click(&mut ws, DVec3::new(30.0, 13.0, 0.0));
        assert!(matches!(ws.tool, Tool::Pattern(_)), "{:?}", ws.tool);
        assert_eq!(curves(&ws), 2);
    }

    #[test]
    fn a_sketch_point_is_not_empty_canvas() {
        // An arc's centre: on no curve and in no region.
        let ws = sketching(&[("arc", json!({ "a": [40, 0], "mid": [50, 10], "b": [60, 0] }))], ToolKind::Pattern);
        assert!(!ws.empty_canvas_at(ws.to_screen(DVec3::new(50.0, 0.0, 0.0)).unwrap()));
        // The sketch's origin.
        assert!(!ws.empty_canvas_at(ws.to_screen(DVec3::ZERO).unwrap()));
    }

    #[test]
    fn an_empty_click_cancels_a_tool_that_is_not_ready() {
        let mut ws = two_blocks(ToolKind::Subtract, 1);
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle) && ws.session.selection.is_empty(), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 2);

        // Waiting for a first pick.
        for tool in [ToolKind::RotateAxis, ToolKind::Union, ToolKind::Subtract] {
            let mut ws = two_blocks(tool, 0);
            assert!(!matches!(ws.tool, Tool::Idle), "{tool:?}");
            let p = empty(&ws);
            ws.click_at(p, false);
            assert!(matches!(ws.tool, Tool::Idle), "{tool:?}: {:?}", ws.tool);
        }

        let mut ws = with_block([5.0, 5.0], [15.0, 15.0], ToolKind::RotateAxis);
        click(&mut ws, DVec3::Z * -20.0);
        let steps = ws.session.undo_depth();
        let p = empty(&ws);
        ws.click_at(p, false);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!(ws.session.undo_depth(), steps);
    }

    /// Subtract's role badge sits at its body's middle, which for an L is empty canvas: a click there still swaps the
    /// role, it doesn't make the cut.
    #[test]
    fn a_subtract_badge_on_empty_canvas_still_swaps_the_role() {
        let l = [[0, 0], [20, 0], [20, 5], [5, 5], [5, 20], [0, 20]];
        let mut setup = vec![("sketch", json!({ "plane": "xy" }))];
        for k in 0..l.len() {
            setup.push(("line", json!({ "a": l[k], "b": l[(k + 1) % l.len()] })));
        }
        setup.extend([
            ("extrude", json!({ "sketch": 1, "region": 0, "distance": 10 })),
            ("sketch", json!({ "plane": "xy" })),
            ("rectangle", json!({ "corner": [30, 0], "opposite": [40, 10] })),
            ("extrude", json!({ "sketch": 3, "region": 0, "distance": 10, "result": "new" })),
        ]);
        let mut ws = ready(&setup);
        // Looking straight down, the L's inside corner is open.
        ws.camera.pitch = 1.55;
        let (bracket, block) = (ws.session.doc.bodies[0].id, ws.session.doc.bodies[1].id);
        ws.session.selection = vec![Pick::Body { body: bracket }, Pick::Body { body: block }];
        ws.start_tool(ToolKind::Subtract);
        assert!(matches!(&ws.tool, Tool::Boolean(t) if t.ready() && t.targets == [bracket]), "{:?}", ws.tool);
        let badge = ws.to_screen(DVec3::new(10.0, 10.0, 5.0)).unwrap();
        assert!(ws.pick_at(badge).is_none(), "no model under the L's middle: {:?}", ws.pick_at(badge));
        ws.click_at(badge, false);
        assert!(matches!(&ws.tool, Tool::Boolean(t) if t.tools.contains(&bracket)), "{:?}", ws.tool);
        assert_eq!(ws.session.doc.bodies.len(), 2);
    }

    #[test]
    fn an_empty_click_over_a_world_axis_still_picks_it() {
        let mut ws = revolving("xy", [5.0, 5.0], [15.0, 15.0]);
        click(&mut ws, DVec3::X * -20.0);
        assert!(matches!(ws.tool, Tool::Revolve(_)), "{:?}", ws.tool);
        assert_eq!(axis(&ws), Some(AxisPick::World(0)));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod offset_edge_tests {
    use std::sync::Arc;

    use glam::DVec3;
    use serde_json::{Value, json};
    use shapecraft_doc::{Constraint, constraints::offset_ends};

    use super::super::dimensions::DimKind;
    use crate::workspace::badges::Badge;
    use crate::workspace::tools::{OffsetEdgeTool, Tool};
    use crate::workspace::{ToolKind, Workspace};

    /// A workspace in an open sketch on XY with these commands run, drawn once so model points have a place on screen.
    fn sketching(setup: &[(&str, Value)]) -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Offsets");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        for (id, params) in setup {
            ws.session.execute(id, params).unwrap();
        }
        frame(&egui::Context::default(), &mut ws, Vec::new());
        ws.session.selection.clear();
        ws.tool = Tool::Idle;
        ws
    }

    /// Draws a frame with this input and returns the words in it.
    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<egui::Event>) -> Vec<String> {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        let words = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        };
        out.shapes.iter().filter_map(words).collect()
    }

    /// A click anywhere on the view, badges and dimensions included; the words on screen after it.
    fn tap(ws: &mut Workspace, at: egui::Pos2) -> Vec<String> {
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, ws, Vec::new());
        }
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, ws, vec![egui::Event::PointerMoved(at)]);
        frame(&ctx, ws, vec![button(true)]);
        frame(&ctx, ws, vec![button(false)]);
        frame(&ctx, ws, Vec::new())
    }

    /// A circle of radius 15 (curve 0) offset by `d` at (12, -9) (curve 1).
    fn with_ring(d: f64) -> Workspace {
        sketching(&[
            ("circle", json!({"center": [0, 0], "radius": 15})),
            ("offset_edge", json!({"entities": [0], "distance": d, "dimension": true, "at": [12, -9]})),
        ])
    }

    fn radius(ws: &Workspace, k: usize) -> f64 {
        shapecraft_doc::constraints::curve(&ws.session.active_sketch().unwrap().entities[k]).unwrap().1
    }

    fn offsets(ws: &Workspace) -> usize {
        ws.session.active_sketch().unwrap().constraints.iter().filter(|c| matches!(c, Constraint::Offset { .. })).count()
    }

    fn oblique_line_dimension() -> Workspace {
        let mut ws = sketching(&[
            ("line", json!({"a": [-15, 0], "b": [20, 0]})),
            ("constrain", json!({"entities": [0], "kind": "distance", "value": 35})),
        ]);
        ws.camera = shapecraft_render::Camera { distance: 140.0, ..Default::default() };
        ws.session.doc.sketches[0].plane =
            shapecraft_doc::SketchPlane::on_face(DVec3::new(5.0, -3.0, 10.0), DVec3::new(0.25, -0.1, 1.0), shapecraft_doc::FaceAxes::Views)
                .unwrap();
        frame(&egui::Context::default(), &mut ws, Vec::new());
        ws
    }

    #[test]
    #[allow(clippy::panic)]
    fn dimension_plane_click_opens_drawn_label() {
        use super::super::dimension_plane::PlaneProjection;
        use super::super::dimensions::DimLine;
        let mut ws = oblique_line_dimension();
        let dims = ws.driving_dims().0;
        let DimLine::Linear(line) = dims[0].line else { panic!("expected a length") };
        let text = line.plane_label();
        let projection = PlaneProjection::new(&ws, line.plane, text.anchor).unwrap();
        let printed = projection.project(projection.lifted_label(text, 9.0).unwrap().anchor).unwrap();
        tap(&mut ws, printed);
        assert!(ws.dim_edit.is_some_and(|edit| edit.entity == 0 && edit.kind == DimKind::Length));
        ws.commit_dim_edit();
        let stale = line.label + egui::vec2(0.0, 22.0);
        tap(&mut ws, stale);
        assert!(ws.dim_edit.is_none(), "a click outside the value still opened it");
        ws.session.doc.sketches[0].visible = false;
        tap(&mut ws, printed);
        assert!(ws.dim_edit.is_none(), "a hidden dimension was picked");
    }

    #[test]
    #[allow(clippy::panic)]
    fn dimension_plane_clicks_open_curved_and_angular_values() {
        use super::super::dimension_plane::PlaneProjection;
        use super::super::dimensions::DimLine;
        use shapecraft_doc::Pick;

        for (commands, kinds) in [
            (vec![("circle", json!({"center": [0, 0], "radius": 12}))], vec![DimKind::Diameter, DimKind::Radius]),
            (vec![("ellipse", json!({"center": [0, 0], "rx": 18, "ry": 12}))], vec![DimKind::EllipseX, DimKind::EllipseY]),
            (vec![("arc", json!({"a": [10, 0], "mid": [0, 10], "b": [-10, 0]}))], vec![DimKind::Radius]),
        ] {
            let mut ws = sketching(&commands);
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
            ws.camera = shapecraft_render::Camera { distance: 160.0, ..Default::default() };
            for kind in kinds {
                if commands[0].0 == "circle" && kind == DimKind::Radius {
                    ws.settings.circular_annotations = "Always Radius".into();
                }
                let d = ws.entity_dims().into_iter().find(|d| d.kind == kind).unwrap();
                let DimLine::Span(span) = d.line else { panic!("expected a curved dimension") };
                let p = PlaneProjection::new(&ws, span.plane, span.text.anchor).unwrap();
                let label = p.project(span.plain_label(&p, false).unwrap().anchor).unwrap();
                tap(&mut ws, label);
                assert!(ws.dim_edit.is_some_and(|e| e.entity == 0 && e.kind == kind), "{kind:?}: {:?}", ws.dim_edit);
                ws.commit_dim_edit();
            }
        }
        let mut ws = sketching(&[("line", json!({"a": [0, 0], "b": [14, 0]})), ("line", json!({"a": [0, 0], "b": [0, 14]}))]);
        let sketch = ws.session.active_sketch.unwrap();
        ws.session.selection = vec![Pick::SketchEntity { sketch, entity: 0 }, Pick::SketchEntity { sketch, entity: 1 }];
        let angle = ws.angle_dims()[0].label;
        tap(&mut ws, angle);
        assert!(ws.dim_edit.is_some_and(|e| e.kind == DimKind::Angle && e.entity == 0 && e.other == Some(1)));
    }

    #[test]
    fn dimension_plane_edit_keeps_anchor() {
        let mut ws = oblique_line_dimension();
        let before = ws.driving_dims().0[0].label;
        tap(&mut ws, before);
        assert!(ws.dim_edit.is_some_and(|edit| edit.entity == 0 && edit.kind == DimKind::Length));
        ws.camera.orbit(32.0, -25.0);
        ws.camera.distance *= 1.2;
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        let after = ws.driving_dims().0[0].label;
        assert!(before.distance(after) > 2.0);
        let field = super::super::paint::field_rect(&ctx).unwrap();
        assert_eq!(field.size(), egui::vec2(222.0, 42.0));
        assert!(field.center().distance(after + egui::vec2(13.0, 0.0)) < 0.01);
        frame(&ctx, &mut ws, vec![egui::Event::Text("43".into())]);
        ws.commit_dim_edit();
        assert!((ws.driving_dims().0[0].value - 43.0).abs() < 1e-6);
    }

    #[test]
    fn an_offset_shows_one_dimension_where_it_was_made() {
        let ws = sketching(&[
            ("rectangle", json!({"corner": [0, 0], "opposite": [40, 20]})),
            ("offset_edge", json!({"entities": [0, 1, 2, 3], "distance": 3.5, "dimension": true, "at": [0, 8]})),
        ]);
        let dims = ws.offset_dims();
        let [d] = &dims[..] else { panic!("{}", dims.len()) };
        assert_eq!(d.value, 3.5);
        for (end, x) in d.span.ends.iter().zip([0.0, -3.5]) {
            let want = ws.to_screen(DVec3::new(x, 8.0, 0.0)).unwrap();
            assert!(end.distance(want) < 0.5, "{end:?} {want:?}");
        }
        assert!(ws.point_dims().is_empty());
    }

    #[test]
    fn typing_into_an_offset_dimension_moves_the_copy() {
        let mut ws = with_ring(5.0);
        let label = ws.offset_dims()[0].span.label;
        tap(&mut ws, label);
        assert!(ws.dim_edit.is_some_and(|e| e.kind == DimKind::Offset), "{:?}", ws.dim_edit);
        ws.numeric = Some("8".into());
        ws.commit_dim_edit();
        assert!((radius(&ws, 0) - 15.0).abs() < 1e-9 && (radius(&ws, 1) - 23.0).abs() < 1e-6, "{}", radius(&ws, 1));
        // An inward copy has no room for 20: it stays, and a note says why.
        let mut ws = with_ring(-5.0);
        let label = ws.offset_dims()[0].span.label;
        tap(&mut ws, label);
        ws.numeric = Some("20".into());
        ws.commit_dim_edit();
        assert!((radius(&ws, 1) - 10.0).abs() < 1e-9);
        assert!(ws.toasts.iter().any(|t| t.failure.is_some()));
    }

    #[test]
    fn a_click_on_the_copy_by_its_dimension_picks_the_copy() {
        let mut ws = with_ring(5.0);
        let [from, to] = ws.offset_dims()[0].span.ends;
        // Just along the copy from the arrowhead, on the side away from the value.
        let side = (to - ws.offset_dims()[0].span.label).dot((to - from).rot90()).signum();
        tap(&mut ws, to + (to - from).rot90().normalized() * side * 12.0);
        assert!(ws.dim_edit.is_none(), "{:?}", ws.dim_edit);
        assert!(matches!(ws.session.selection[..], [shapecraft_doc::Pick::SketchEntity { entity: 1, .. }]), "{:?}", ws.session.selection);
    }

    #[test]
    fn an_offset_wears_a_badge_on_both_curves() {
        let mut ws = with_ring(5.0);
        assert!(ws.constraint_badges().is_empty(), "nothing picked");
        ws.settings.always_show_constraints = true;
        let badges: Vec<_> = ws.constraint_badges().into_iter().filter(|b| matches!(b.3, Constraint::Offset { .. })).collect();
        let [a, b] = &badges[..] else { panic!("{}", badges.len()) };
        assert_eq!(a.2, b.2);
        for y in [15.0, 20.0] {
            let top = ws.to_screen(DVec3::new(0.0, y, 0.0)).unwrap();
            assert!([a, b].iter().any(|badge| badge.0.center().distance(top) < 45.0), "{:?} {:?} {top:?}", a.0, b.0);
        }
        ws.selected_constraint = Some((a.1, a.2));
        ws.delete_selection();
        assert_eq!(offsets(&ws), 0);
        assert_eq!(ws.session.active_sketch().unwrap().entities.len(), 2);
    }

    #[test]
    fn a_clicked_offset_badge_lights_both() {
        let mut ws = with_ring(5.0);
        ws.settings.always_show_constraints = true;
        let named = |words: &[String]| words.iter().any(|w| w == "Offset constraint");
        let (at, sketch, index, _) = ws.constraint_badges().into_iter().find(|b| matches!(b.3, Constraint::Offset { .. })).unwrap();
        let words = tap(&mut ws, at.center());
        assert_eq!(ws.selected_constraint, Some((sketch, index)));
        assert!(named(&words), "{words:?}");
        let empty = ws.to_screen(DVec3::new(18.0, -18.0, 0.0)).unwrap();
        let words = tap(&mut ws, empty);
        assert_eq!(ws.selected_constraint, None);
        assert!(!named(&words));
    }

    fn with_circle() -> Workspace {
        sketching(&[("circle", json!({"center": [0, 0], "radius": 15}))])
    }

    fn with_outline() -> Workspace {
        sketching(&[("rectangle", json!({"corner": [0, 0], "opposite": [40, 20]}))])
    }

    fn click(ws: &mut Workspace, x: f64, y: f64) {
        ws.click_at(ws.to_screen(DVec3::new(x, y, 0.0)).unwrap(), false);
    }

    fn running(ws: &Workspace) -> &OffsetEdgeTool {
        let Tool::OffsetEdge(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        t
    }

    #[test]
    fn offset_edge_starts_where_the_curve_was_clicked() {
        let mut ws = with_circle();
        ws.start_tool(ToolKind::OffsetEdge);
        click(&mut ws, 12.0, -9.0);
        let t = running(&ws);
        assert!(t.anchor.distance(DVec3::new(12.0, -9.0, 0.0)) < 0.05, "{}", t.anchor);
        assert!(t.dir.distance(DVec3::new(0.8, -0.6, 0.0)) < 0.01, "{}", t.dir);
        // Beside a corner it still points straight out of the clicked side.
        for y in [4.0, 0.5] {
            let mut ws = with_outline();
            ws.variants.insert("Offset Edge".into(), 1);
            ws.start_tool(ToolKind::OffsetEdge);
            click(&mut ws, 0.0, y);
            let t = running(&ws);
            assert_eq!(t.entities.len(), 4);
            assert!(t.anchor.distance(DVec3::new(0.0, y, 0.0)) < 0.05, "{}", t.anchor);
            assert!(t.dir.distance(-DVec3::X) < 1e-9, "{}", t.dir);
        }
    }

    #[test]
    fn a_click_a_few_pixels_off_the_curve_starts_the_handle_beside_it() {
        let off = |ws: &Workspace, x, y, px| ws.to_screen(DVec3::new(x, y, 0.0)).unwrap() + px;
        for px in [egui::vec2(4.0, 0.0), egui::vec2(-4.0, 0.0)] {
            for tool_first in [true, false] {
                let mut ws = with_outline();
                let at = off(&ws, 40.0, 15.0, px);
                if tool_first {
                    ws.start_tool(ToolKind::OffsetEdge);
                }
                ws.click_at(at, false);
                if !tool_first {
                    ws.start_tool(ToolKind::OffsetEdge);
                }
                let t = running(&ws);
                assert_eq!(t.entities, [1]);
                let from = ws.to_screen(t.anchor).unwrap().distance(at);
                assert!(from < 4.5 && (t.anchor.x - 40.0).abs() < 1e-6, "{px:?} {tool_first}: {from} px from the pointer");
            }
            let mut ws = with_circle();
            let at = off(&ws, 12.0, -9.0, px);
            ws.start_tool(ToolKind::OffsetEdge);
            ws.click_at(at, false);
            let t = running(&ws);
            let from = ws.to_screen(t.anchor).unwrap().distance(at);
            assert!(from < 4.5 && (t.anchor.length() - 15.0).abs() < 1e-6, "{px:?}: {from} px from the pointer");
        }
    }

    #[test]
    fn a_click_inside_an_outline_starts_the_handle_on_its_nearest_side() {
        for (x, y, side) in [(33.0, 11.0, (40.0, 11.0)), (12.0, 16.0, (12.0, 20.0)), (3.0, 8.0, (0.0, 8.0))] {
            let mut ws = with_outline();
            ws.start_tool(ToolKind::OffsetEdge);
            click(&mut ws, x, y);
            let t = running(&ws);
            assert!(t.region.is_some());
            assert!(t.anchor.distance(DVec3::new(side.0, side.1, 0.0)) < 0.05, "({x}, {y}): {}", t.anchor);
        }
    }

    /// Chain from one curve of a split outline takes the outline of the region on the side clicked (the divider
    /// with it, only that region's part of a side running past it); from the divider, every connected curve. A
    /// construction line is left out either way.
    #[test]
    fn chain_takes_the_region_beside_the_clicked_part() {
        let split = || {
            sketching(&[
                ("rectangle", json!({"corner": [0, 0], "opposite": [40, 20]})),
                ("line", json!({"a": [20, 0], "b": [20, 20]})),
                ("line", json!({"a": [-5, 25], "b": [45, 25]})),
                ("make_construction", json!({"entities": [5]})),
            ])
        };
        for (x, y) in [(30.0, 0.0), (10.0, 0.0), (40.0, 10.0)] {
            for tool_first in [true, false] {
                let mut ws = split();
                ws.variants.insert("Offset Edge".into(), 1);
                if tool_first {
                    ws.start_tool(ToolKind::OffsetEdge);
                    click(&mut ws, x, y);
                } else {
                    click(&mut ws, x, y);
                    ws.start_tool(ToolKind::OffsetEdge);
                }
                let t = running(&ws);
                let sk = ws.session.active_sketch().unwrap();
                let region = t.region.unwrap_or_else(|| panic!("({x}, {y}) {tool_first}: a region, got {:?}", t.entities));
                // Outlined by the tool, not picked: the sketch's column stays.
                assert!(!ws.session.selection.iter().any(|p| matches!(p, shapecraft_doc::Pick::Region { .. })), "({x}, {y})");
                let mut curves = sk.region_entities(region);
                curves.sort_unstable();
                assert!(curves.contains(&4) && !curves.contains(&5), "({x}, {y}): {curves:?}");
                // Outwards by 2: a 24 × 24 square around that half.
                let (command, params) = t.request(&ws.session, 2.0);
                let lo = if x < 20.0 { -2.0 } else { 18.0 };
                let out = ws.session.preview(command, &params).unwrap();
                let ends: Vec<glam::DVec2> = out.sketches.iter().flat_map(|s| s.entities.iter().skip(6)).flat_map(|e| e.ends()).collect();
                assert!(!ends.is_empty(), "({x}, {y}): something offset");
                for p in &ends {
                    assert!((lo - 1e-6..=lo + 24.0 + 1e-6).contains(&p.x) && (-2.0 - 1e-6..=22.0 + 1e-6).contains(&p.y), "({x}, {y}): {p}");
                }
            }
        }
        // Switching from Single to Chain and back.
        let mut ws = split();
        ws.start_tool(ToolKind::OffsetEdge);
        click(&mut ws, 30.0, 0.0);
        assert_eq!((running(&ws).region, running(&ws).entities.clone()), (None, vec![0]));
        ws.badge_pick(Badge::OffsetType, 1);
        assert!(running(&ws).region.is_some(), "Chain: {:?}", running(&ws).entities);
        ws.badge_pick(Badge::OffsetType, 0);
        assert_eq!((running(&ws).region, running(&ws).entities.clone()), (None, vec![0]));
        let mut ws = split();
        ws.variants.insert("Offset Edge".into(), 1);
        ws.start_tool(ToolKind::OffsetEdge);
        click(&mut ws, 20.0, 10.0);
        let t = running(&ws);
        let mut curves = t.entities.clone();
        curves.sort_unstable();
        assert_eq!((t.region, curves), (None, vec![0, 1, 2, 3, 4]), "the divider takes everything connected");
    }

    #[test]
    fn changing_the_offset_type_keeps_the_handle() {
        let mut ws = with_outline();
        ws.variants.insert("Offset Edge".into(), 1);
        ws.start_tool(ToolKind::OffsetEdge);
        click(&mut ws, 0.0, 4.0);
        let was = running(&ws).anchor;
        assert!(was.distance(DVec3::new(0.0, 4.0, 0.0)) < 0.05, "{was}");
        for (kind, n) in [(0, 1), (1, 4)] {
            ws.badge_pick(Badge::OffsetType, kind);
            let t = running(&ws);
            assert_eq!(t.entities.len(), n);
            assert!(t.anchor.distance(was) < 1e-9, "{}", t.anchor);
        }
    }

    #[test]
    fn offset_edge_without_a_click_on_the_curve_starts_at_its_middle() {
        for hit in [None, Some(DVec3::new(100.0, 100.0, 0.0)), Some(DVec3::new(10.0, 0.0, 30.0))] {
            let mut ws = with_outline();
            let sketch = ws.session.active_sketch.unwrap();
            ws.session.selection = (0..4).map(|entity| shapecraft_doc::Pick::SketchEntity { sketch, entity }).collect();
            ws.last_hit = hit;
            ws.start_tool(ToolKind::OffsetEdge);
            assert!(running(&ws).anchor.distance(DVec3::new(20.0, 0.0, 0.0)) < 1e-9, "{hit:?}: {}", running(&ws).anchor);
        }
    }

    #[test]
    fn a_finished_offset_leaves_its_dimension_and_nothing_picked() {
        let mut ws = with_circle();
        ws.start_tool(ToolKind::OffsetEdge);
        click(&mut ws, 12.0, -9.0);
        ws.numeric = Some("5".into());
        ws.commit_tool();
        let sk = ws.session.active_sketch().unwrap();
        let offsets: Vec<&Constraint> =
            sk.constraints.iter().filter(|c| matches!(c, Constraint::Offset { value, .. } if *value == 5.0)).collect();
        let [offset] = offsets[..] else { panic!("{:?}", sk.constraints) };
        let (from, _) = offset_ends(&sk.entities, offset).unwrap();
        assert!(from.distance(glam::DVec2::new(12.0, -9.0)) < 0.05, "{from}");
        assert!(ws.session.selection.is_empty(), "{:?}", ws.session.selection);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod touch_pick_tests {
    use super::*;
    use crate::workspace::toolbar::Action;
    use std::sync::Arc;

    fn workspace() -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Touch");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws
    }

    /// Two boxes side by side; where each one's top is on screen.
    fn two_boxes(ws: &mut Workspace) -> [Pos2; 2] {
        for x in [-30.0, 30.0] {
            let box_at = json!({"kind": "box", "at": [x, 0, 0], "length": 20, "width": 20, "height": 10});
            ws.session.execute("primitive", &box_at).unwrap();
        }
        ws.session.selection.clear();
        [-30.0, 30.0].map(|x| ws.to_screen(DVec3::new(x, 0.0, 10.0)).unwrap())
    }

    /// With a pen on a touch screen each tap adds what it hits, a second tap takes it back out and a tap on nothing
    /// clears, as observed on the tablet (there's no Shift to hold there). A mouse still replaces the pick.
    #[test]
    fn pen_taps_pick_one_by_one() {
        let mut ws = workspace();
        let [a, b] = two_boxes(&mut ws);
        ws.pen_input = true;
        ws.click_at(a, false);
        ws.click_at(b, false);
        assert_eq!(ws.session.selection.len(), 2, "{:?}", ws.session.selection);
        ws.click_at(b, false);
        assert_eq!(ws.session.selection.len(), 1, "a picked face tapped again comes out");
        ws.click_at(ws.view_rect.left_top() + egui::vec2(5.0, 5.0), false);
        assert!(ws.session.selection.is_empty(), "a tap on nothing clears");
        ws.pen_input = false;
        ws.click_at(a, false);
        ws.click_at(b, false);
        assert_eq!(ws.session.selection.len(), 1, "a mouse click replaces the pick");
    }

    /// A pen tap on another edge while a fillet is being pulled adds it to the same fillet at the same radius, as ⇧
    /// does with a mouse (a tablet has no ⇧).
    #[test]
    fn a_pen_tap_adds_an_edge_to_a_running_fillet_at_its_radius() {
        let mut ws = workspace();
        let box_at = json!({"kind": "box", "at": [0, 0, 0], "length": 20, "width": 20, "height": 10});
        ws.session.execute("primitive", &box_at).unwrap();
        ws.session.selection.clear();
        // The top's front and right edges (the box sits on its base centre).
        let front = ws.to_screen(DVec3::new(0.0, -10.0, 10.0)).unwrap();
        let right = ws.to_screen(DVec3::new(10.0, 0.0, 10.0)).unwrap();
        ws.pen_input = true;
        ws.click_at(front, false);
        assert!(matches!(ws.session.selection.as_slice(), [Pick::Edge { .. }]), "{:?}", ws.session.selection);
        ws.start_tool(crate::workspace::toolbar::ToolKind::Fillet);
        let Tool::Fillet(f) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        f.radius = 2.0;
        let f = f.clone();
        ws.apply_fillet(&f);
        assert!(ws.is_live());
        ws.click_at(right, false);
        let Tool::Fillet(f) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert_eq!((f.edges.len(), f.radius), (2, 2.0), "the tapped edge joined at the same radius");
        assert!(ws.is_live());
    }

    /// A 20×20×10 box on its base centre, its top front edge clicked and pulled to `size` as a fillet or chamfer.
    /// Returns the workspace and the screen points of the top's front and right edges.
    fn pulled(chamfer: bool, size: f64) -> (Workspace, egui::Pos2, egui::Pos2) {
        pulled_with(chamfer, size, &[])
    }

    /// As `pulled`, with more boxes (their `at`) made before the pull.
    fn pulled_with(chamfer: bool, size: f64, more: &[[f64; 3]]) -> (Workspace, egui::Pos2, egui::Pos2) {
        let mut ws = workspace();
        for at in std::iter::once([0.0, 0.0, 0.0]).chain(more.iter().copied()) {
            let box_at = json!({"kind": "box", "at": at, "length": 20, "width": 20, "height": 10});
            ws.session.execute("primitive", &box_at).unwrap();
        }
        ws.session.selection.clear();
        let front = ws.to_screen(DVec3::new(0.0, -10.0, 10.0)).unwrap();
        let right = ws.to_screen(DVec3::new(10.0, 0.0, 10.0)).unwrap();
        ws.click_at(front, false);
        assert!(ws.predicted && matches!(ws.tool, Tool::Fillet(_)), "the edge predicts the tool: {:?}", ws.tool);
        let Tool::Fillet(f) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        f.radius = size;
        f.chamfer = chamfer;
        let f = f.clone();
        ws.apply_fillet(&f);
        assert!(ws.is_live(), "chamfer {chamfer}");
        (ws, front, right)
    }

    #[test]
    fn a_pulled_fillet_or_chamfer_counts_as_picked() {
        for chamfer in [false, true] {
            let (ws, _, _) = pulled(chamfer, 2.0);
            assert!(!ws.predicted && ws.picked_modify_tool(), "chamfer {chamfer}");
        }
    }

    #[test]
    fn a_plain_click_adds_an_edge_to_a_pulled_fillet_or_chamfer() {
        for chamfer in [false, true] {
            let (mut ws, _, right) = pulled(chamfer, 2.0);
            let depth = ws.session.undo_depth();
            ws.click_at(right, false);
            let Tool::Fillet(f) = &ws.tool else { panic!("chamfer {chamfer}: {:?}", ws.tool) };
            assert_eq!((f.edges.len(), f.radius, f.chamfer), (2, 2.0, chamfer), "chamfer {chamfer}");
            assert!(ws.is_live() && ws.session.undo_depth() == depth, "one step, chamfer {chamfer}");
        }
    }

    #[test]
    fn a_plain_click_on_a_fillets_or_chamfers_edge_takes_it_out() {
        for chamfer in [false, true] {
            let (mut ws, front, right) = pulled(chamfer, 2.0);
            let depth = ws.session.undo_depth();
            ws.click_at(right, false);
            ws.click_at(right, false);
            let Tool::Fillet(f) = &ws.tool else { panic!("chamfer {chamfer}: {:?}", ws.tool) };
            assert_eq!((f.edges.len(), f.chamfer), (1, chamfer), "chamfer {chamfer}");
            assert!(ws.is_live(), "chamfer {chamfer}");
            ws.click_at(front, false);
            assert!(matches!(ws.tool, Tool::Idle), "chamfer {chamfer}: {:?}", ws.tool);
            assert!(ws.session.selection.is_empty(), "chamfer {chamfer}");
            assert_eq!(ws.session.undo_depth(), depth - 1, "the step went, chamfer {chamfer}");
        }
    }

    #[test]
    fn a_face_click_adds_its_edges_to_a_pulled_fillet_or_chamfer() {
        for chamfer in [false, true] {
            let (mut ws, _, _) = pulled(chamfer, 1.0);
            let Tool::Fillet(f) = &ws.tool else { panic!("{:?}", ws.tool) };
            let first = f.edges[0];
            let depth = ws.session.undo_depth();
            let top = ws.to_screen(DVec3::new(0.0, 0.0, 10.0)).unwrap();
            ws.click_at(top, false);
            let Tool::Fillet(f) = &ws.tool else { panic!("chamfer {chamfer}: {:?}", ws.tool) };
            let mut edges = f.edges.clone();
            edges.sort_unstable();
            edges.dedup();
            assert_eq!((edges.len(), f.chamfer), (4, chamfer), "chamfer {chamfer}: {edges:?}");
            assert!(edges.contains(&first), "chamfer {chamfer}");
            assert!(ws.is_live() && ws.session.undo_depth() == depth, "one step, chamfer {chamfer}");
        }
    }

    #[test]
    fn a_click_on_the_round_or_bevel_away_from_its_edge_changes_nothing() {
        for chamfer in [false, true] {
            let (mut ws, _, _) = pulled(chamfer, 8.0);
            let depth = ws.session.undo_depth();
            // Near the top end of the round (centre (0,-2,2), radius 8, 75° up) or of the bevel's flat, well away
            // from the picked edge drawn where it was.
            let mid = if chamfer { DVec3::new(0.0, -3.0, 9.0) } else { DVec3::new(0.0, -4.0706, 9.7274) };
            let at = ws.to_screen(mid).unwrap();
            ws.click_at(at, false);
            let Tool::Fillet(f) = &ws.tool else { panic!("chamfer {chamfer}: {:?}", ws.tool) };
            assert_eq!((f.edges.len(), f.chamfer), (1, chamfer), "chamfer {chamfer}: {:?}", f.edges);
            assert!(ws.is_live() && ws.session.undo_depth() == depth, "chamfer {chamfer}");
        }
    }

    #[test]
    fn a_face_click_adds_only_drawn_edges() {
        for chamfer in [false, true] {
            let mut ws = workspace();
            let cyl = json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 20, "height": 10});
            ws.session.execute("primitive", &cyl).unwrap();
            ws.session.selection.clear();
            let rim = ws.to_screen(DVec3::new(0.0, -10.0, 10.0)).unwrap();
            ws.click_at(rim, false);
            let Tool::Fillet(f) = &mut ws.tool else { panic!("chamfer {chamfer}: {:?}", ws.tool) };
            f.radius = 1.0;
            f.chamfer = chamfer;
            let f = f.clone();
            ws.apply_fillet(&f);
            assert!(ws.is_live(), "chamfer {chamfer}");
            let side = ws.to_screen(DVec3::new(0.0, -10.0, 4.0)).unwrap();
            ws.click_at(side, false);
            let Tool::Fillet(f) = &ws.tool else { panic!("chamfer {chamfer}: {:?}", ws.tool) };
            assert_eq!(f.edges.len(), 2, "rims only, chamfer {chamfer}: {:?}", f.edges);
        }
    }

    #[test]
    fn a_face_click_with_all_its_edges_in_takes_them_out() {
        for chamfer in [false, true] {
            let (mut ws, _, _) = pulled(chamfer, 1.0);
            let depth = ws.session.undo_depth();
            let top = ws.to_screen(DVec3::new(0.0, 0.0, 10.0)).unwrap();
            ws.click_at(top, false);
            ws.click_at(top, false);
            assert!(matches!(ws.tool, Tool::Idle), "chamfer {chamfer}: {:?}", ws.tool);
            assert_eq!(ws.session.undo_depth(), depth - 1, "the step went, chamfer {chamfer}");
        }
    }

    #[test]
    fn clicks_off_the_body_leave_a_pulled_fillet_or_chamfer_as_it_is() {
        for chamfer in [false, true] {
            // Another body: its edge starts its own tool; the first body's step stays.
            let (mut ws, _, _) = pulled_with(chamfer, 2.0, &[[40.0, 0.0, 0.0]]);
            let a = ws.session.doc.bodies[0].id;
            let faces = |ws: &Workspace| ws.session.doc.body(a).map(|b| ws.session.kernel.face_count(&b.shape).unwrap());
            let before = faces(&ws);
            let b = ws.session.doc.bodies[1].id;
            let edge_b = ws.to_screen(DVec3::new(40.0, -10.0, 10.0)).unwrap();
            ws.click_at(edge_b, false);
            assert_eq!(faces(&ws), before, "chamfer {chamfer}");
            assert!(matches!(&ws.tool, Tool::Fillet(f) if f.body == b), "chamfer {chamfer}: {:?}", ws.tool);

            // Empty canvas: not taken as an edge pick.
            let (mut ws, _, _) = pulled(chamfer, 2.0);
            let depth = ws.session.undo_depth();
            let p = egui::pos2(5.0, 5.0);
            assert!(ws.pick_at(p).is_none());
            ws.click_at(p, false);
            assert!(matches!(ws.tool, Tool::Idle), "chamfer {chamfer}: {:?}", ws.tool);
            assert_eq!(ws.session.undo_depth(), depth, "the step stays, chamfer {chamfer}");
        }
    }

    /// The on-screen Undo takes back a spline's last placed point, one at a time, and is ghosted when there's
    /// nothing to undo; Redo is ghosted until something was undone.
    #[test]
    fn undo_takes_back_spline_points_and_greys_out_when_idle() {
        let mut ws = workspace();
        assert_eq!(ws.undo_redo_off(), (true, true), "a new project has nothing to undo or redo");
        ws.session.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 5, "width": 5, "height": 5})).unwrap();
        assert_eq!(ws.undo_redo_off(), (false, true));
        ws.act(Action::Command("undo"), "Undo");
        assert_eq!(ws.undo_redo_off(), (true, false), "undone: only Redo has work");
        ws.tool = Tool::Spline { points: vec![DVec2::ZERO, DVec2::X, DVec2::Y], control: false };
        assert!(!ws.undo_redo_off().0, "placed points can be taken back");
        ws.act(Action::Command("undo"), "Undo");
        ws.act(Action::Command("undo"), "Undo");
        assert!(matches!(&ws.tool, Tool::Spline { points, .. } if points.as_slice() == [DVec2::ZERO]), "{:?}", ws.tool);
        ws.act(Action::Command("undo"), "Undo");
        assert!(matches!(&ws.tool, Tool::Spline { points, .. } if points.is_empty()), "the tool stays armed");
        assert!(ws.undo_redo_off().0);
        assert_eq!(ws.session.doc.bodies.len(), 0, "the points went, not a step");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod arc_typing {
    use super::super::in_app::{frame, pass, screen, sketch_with, tap};
    use crate::workspace::ToolKind;
    use crate::workspace::Workspace;
    use serde_json::json;
    use shapecraft_doc::SketchEntity;

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
    }

    /// #156: while an Arc is drawn, typed digits open the value field (its sweep) and Return makes the arc with that
    /// sweep between the two placed ends.
    #[test]
    fn an_arcs_sweep_can_be_typed() {
        let (mut ws, ctx) = sketch_with(&[json!(["line", {"a": [-60, -60], "b": [-50, -60]}])]);
        ws.start_tool(ToolKind::Arc);
        let at = |ws: &Workspace, x: f64, y: f64| screen(ws, glam::DVec2::new(x, y));
        // Left of the middle: the constraint column slides in over the right side within a second.
        let (a, b, bulge) = (at(&ws, -25.0, 0.0), at(&ws, -5.0, 0.0), at(&ws, -15.0, 6.0));
        // Clicks a second apart, as a hand makes them (two within egui's double-click time are one double-click).
        tap(&ctx, &mut ws, a);
        pass(&ctx, &mut ws, 1.0);
        tap(&ctx, &mut ws, b);
        pass(&ctx, &mut ws, 1.0);
        assert!(matches!(ws.tool, crate::workspace::Tool::Arc { a: Some(_), b: Some(_) }), "both ends placed: {:?}", ws.tool);
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(bulge)]);
        frame(&ctx, &mut ws, vec![key(egui::Key::Num9), egui::Event::Text("9".into())]);
        frame(&ctx, &mut ws, vec![key(egui::Key::Num0), egui::Event::Text("0".into())]);
        assert_eq!(ws.numeric.as_deref(), Some("90"));
        frame(&ctx, &mut ws, vec![key(egui::Key::Enter)]);
        let sk = ws.session.active_sketch().unwrap();
        let Some(&SketchEntity::Arc { a, mid, b }) = sk.entities.last() else { panic!("{:?}", sk.entities) };
        let (center, r) = shapecraft_doc::circle_through(a, mid, b).unwrap();
        assert!((r - 10.0 * std::f64::consts::SQRT_2).abs() < 1e-3, "a quarter circle over a 20 chord: r {r}, center {center}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod project_pill_tests {
    use super::super::in_app::{painted, sketch_with};
    use crate::workspace::ToolKind;
    use serde_json::json;

    /// Project's Cancel has the bottom of the view to itself: the picked copy's "1 edge" shows once the tool ends.
    #[test]
    fn cancel_isnt_drawn_over_the_selection() {
        let (mut ws, ctx) = sketch_with(&[json!(["circle", {"center": [0, 0], "radius": 20}])]);
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.start_tool(ToolKind::Project);
        ws.session.execute("project", &json!({"curves": [{"sketch": 1, "entity": 0}]})).unwrap();
        let picked = ws.session.selection_summary().unwrap().replace(' ', "");
        let mut shows = |ws: &mut _| painted(&ctx, ws).iter().any(|(t, ..)| *t == picked);
        assert!(!shows(&mut ws));
        assert_eq!(ws.seen_bottom, ["Cancel"]);
        ws.tool = crate::workspace::Tool::Idle;
        assert!(shows(&mut ws), "{picked}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod open_step_click_tests {
    use std::sync::Arc;

    use glam::DVec3;
    use serde_json::json;
    use shapecraft_doc::Pick;

    use super::super::in_app::{frame, pass};
    use super::super::scene::ALIGN_TINT;
    use crate::workspace::Workspace;
    use crate::workspace::step_card::{rotate_edit, rotate_edit_end, rotate_step_drop};
    use crate::workspace::tools::{ExtrudeTool, Tool, TurnField};

    /// Box A (0..20 square, 10 high) and box B (40..60 square, 10 high), each its own body; A's Extrude step opened.
    fn opened() -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Open step clicks");
        for corner in [[0, 0], [40, 40]] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": corner, "opposite": [corner[0] + 20, corner[1] + 20]})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
            s.active_sketch = None;
        }
        s.selection.clear();
        let step = s.all_steps().iter().position(|h| h.kind == "extrude").unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.open_history_step(step);
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.tool.opened_step().is_some(), "{:?}", ws.tool);
        (ws, step)
    }

    fn click(ws: &mut Workspace, p: DVec3) {
        ws.click_at(ws.to_screen(p).unwrap(), false);
    }

    fn distance(ws: &Workspace, step: usize) -> f64 {
        ws.session.all_steps()[step].entries[0].params["distance"].as_f64().unwrap()
    }

    #[test]
    fn a_click_on_empty_space_closes_an_unchanged_step() {
        let (mut ws, step) = opened();
        click(&mut ws, DVec3::new(-30.0, -30.0, 0.0));
        assert!(ws.history.open.is_none() && matches!(ws.tool, Tool::Idle));
        assert_eq!(distance(&ws, step), 10.0);
        assert!(ws.session.selection.is_empty());
    }

    #[test]
    fn a_click_on_another_body_keeps_the_pull_closes_the_card_and_picks_it() {
        let (mut ws, step) = opened();
        let Tool::Extrude(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        let t = ExtrudeTool { distance: 15.0, draft_active: false, ..t.clone() };
        assert!(ws.apply_extrude(&t));
        click(&mut ws, DVec3::new(50.0, 50.0, 10.0));
        assert!(ws.history.open.is_none());
        assert_eq!(distance(&ws, step), 15.0);
        let b = ws.session.doc.bodies[1].id;
        assert!(matches!(ws.session.selection.as_slice(), [Pick::Face { body, .. }] if *body == b), "{:?}", ws.session.selection);
    }

    /// A 40 × 20 × 20 block with a 20 × 10 hole cut through it; the cut's step opened.
    fn cut_opened() -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Open cut clicks");
        for (corner, opposite, result) in [([0, 0], [40, 20], "new"), ([10, 5], [30, 15], "subtract")] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": corner, "opposite": opposite})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": result})).unwrap();
            s.active_sketch = None;
        }
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.open_history_step(step);
        frame(&ctx, &mut ws, Vec::new());
        assert!(ws.tool.opened_step().is_some(), "{:?}", ws.tool);
        (ws, step)
    }

    #[test]
    fn a_click_on_the_wall_a_cut_made_keeps_the_card() {
        let (mut ws, step) = cut_opened();
        click(&mut ws, DVec3::new(20.0, 15.0, 18.0));
        assert_eq!(ws.history.open, Some(step));
        assert_eq!(ws.tool.opened_step().map(|(i, _)| i), Some(step), "its tool stays: {:?}", ws.tool);
    }

    #[test]
    fn a_click_on_the_face_a_cut_went_through_closes_the_card() {
        let (mut ws, _) = cut_opened();
        click(&mut ws, DVec3::new(35.0, 10.0, 20.0));
        assert!(ws.history.open.is_none());
    }

    #[test]
    fn with_history_hidden_a_click_picks_as_usual() {
        let (mut ws, _) = opened();
        ws.show_history = false;
        click(&mut ws, DVec3::new(10.0, 10.0, 10.0));
        assert!(!ws.session.selection.is_empty(), "no card on screen: the click picks");
    }

    #[test]
    fn in_visualize_a_click_picks_as_usual() {
        let (mut ws, _) = opened();
        ws.visualizing = true;
        click(&mut ws, DVec3::new(10.0, 10.0, 10.0));
        assert!(!ws.session.selection.is_empty(), "no card on screen: the click picks");
    }

    /// What the step made is worked out once per step and model (History's own cache), not on every click.
    #[test]
    fn the_steps_look_is_worked_out_once_for_its_clicks() {
        let (mut ws, step) = opened();
        click(&mut ws, DVec3::new(10.0, 10.0, 10.0));
        let rev = ws.session.revision;
        assert!(ws.history.removed.as_ref().is_some_and(|(s, r, _)| *s == step && *r == rev));
    }

    #[test]
    fn a_click_on_the_steps_own_body_keeps_the_card() {
        let (mut ws, step) = opened();
        click(&mut ws, DVec3::new(10.0, 10.0, 10.0));
        assert_eq!(ws.history.open, Some(step));
        assert_eq!(ws.tool.opened_step().map(|(i, _)| i), Some(step), "its tool stays: {:?}", ws.tool);
    }

    /// Two 10 mm blocks at x = 0 and 30; the second turned whole and the first's top tilted, 20° about the line along
    /// Y through (0, 0, 10), with Rotate Around Axis (or only the second turned). Its step opened.
    fn opened_axis_turn(body_only: bool) -> (Workspace, usize, egui::Context) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Open turn clicks");
        let mut ids = Vec::new();
        for x in [0, 30] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10, 10]})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
            s.active_sketch = None;
            ids.push(s.doc.bodies.last().unwrap().id.0);
        }
        let b = s.doc.body(shapecraft_doc::ItemId(ids[0])).unwrap();
        let top = (0..s.kernel.face_count(&b.shape).unwrap())
            .find(|&f| s.kernel.face_plane(&b.shape, f).unwrap().is_some_and(|p| p.normal.z > 0.99))
            .unwrap();
        let mut turn = json!({"items": [ids[1]], "origin": [0, 0, 10], "axis": [0, 1, 0], "angle": 20, "tool": "axis"});
        if !body_only {
            turn["faces"] = json!([{"body": ids[0], "faces": [top]}]);
        }
        s.execute("rotate", &turn).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.open_history_step(step);
        frame(&ctx, &mut ws, Vec::new());
        assert!(matches!(&ws.tool, Tool::RotateAxis(t) if t.step.is_some()), "{:?}", ws.tool);
        (ws, step, ctx)
    }

    /// On an opened Rotate Around Axis step, a click on the model changes neither what turns nor the step.
    #[test]
    fn clicks_on_an_opened_rotate_step_leave_its_picks() {
        let (mut ws, step, _) = opened_axis_turn(false);
        let (before, held) = (turn_params(&ws, step), turn_tool(&ws).selection());
        assert_eq!(held.len(), 2);
        click(&mut ws, DVec3::new(5.0, 0.0, 3.0));
        assert_eq!(turn_tool(&ws).selection(), held, "{:?}", ws.tool);
        assert_eq!(turn_params(&ws, step), before);
        assert_eq!(ws.tool.opened_step().map(|(i, _)| i), Some(step));
    }

    fn turn_params(ws: &Workspace, step: usize) -> serde_json::Value {
        ws.session.all_steps()[step].entries[0].params.clone()
    }

    fn turn_tool(ws: &Workspace) -> &crate::workspace::tools::RotateAxisTool {
        let Tool::RotateAxis(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        t
    }

    /// The opened step's To Rotate being edited.
    fn editing_turned() -> (Workspace, usize, egui::Context) {
        let (mut ws, step, ctx) = opened_axis_turn(false);
        rotate_edit(&mut ws, TurnField::Turned);
        pass(&ctx, &mut ws, 1.0);
        assert_eq!(turn_tool(&ws).editing, Some(TurnField::Turned));
        (ws, step, ctx)
    }

    /// Clicks the badge of the first pick `which` takes.
    fn click_badge(ws: &mut Workspace, which: fn(&Pick) -> bool) {
        let k = turn_tool(ws).selection().iter().position(which).unwrap();
        let at = ws.rotate_badges_screen()[k];
        ws.click_at(at, false);
    }

    const FACE: fn(&Pick) -> bool = |p| matches!(p, Pick::Face { .. });
    const BODY: fn(&Pick) -> bool = |p| matches!(p, Pick::Body { .. });

    #[test]
    fn an_opened_rotate_step_shows_no_badges() {
        let (ws, ..) = opened_axis_turn(false);
        assert!(ws.rotate_badges_screen().is_empty());
        let axis = ws.to_screen(turn_tool(&ws).axis_at.unwrap()).unwrap();
        assert_eq!(ws.rotate_badge_at(axis), None);
    }

    #[test]
    fn editing_to_rotate_keeps_the_tool_and_result_up() {
        let (ws, step, _) = editing_turned();
        let t = turn_tool(&ws);
        assert!(t.step.is_some_and(|(i, _)| i == step) && t.angle == 20.0 && ws.pick_edit.is_none(), "{t:?}");
        let turned = ws.session.doc.bodies.last().unwrap();
        let bb = shapecraft_engine::cmd::body_box(&ws.session, turned).unwrap();
        assert!(bb.min.z < -1.0, "still turned: {bb:?}");
        assert_eq!(ws.rotate_badges_screen().len(), 2);
        assert_eq!(ws.rotate_badge_at(ws.to_screen(t.axis_at.unwrap()).unwrap()), None);
    }

    #[test]
    fn a_badge_and_a_click_change_a_rotate_steps_picks() {
        let (mut ws, step, ctx) = editing_turned();
        let (start, depth) = (turn_params(&ws, step), ws.session.undo_depth());
        click_badge(&mut ws, FACE);
        pass(&ctx, &mut ws, 0.0);
        let p = turn_params(&ws, step);
        assert!(p["faces"].as_array().is_none_or(Vec::is_empty) && p["angle"] == 20, "{p}");
        assert_eq!((turn_tool(&ws).editing, turn_tool(&ws).angle), (Some(TurnField::Turned), 20.0));
        click(&mut ws, DVec3::new(5.0, 5.0, 10.0));
        pass(&ctx, &mut ws, 1.0);
        let p = turn_params(&ws, step);
        assert_eq!((&p["faces"], &p["angle"]), (&start["faces"], &start["angle"]), "{p}");
        assert_eq!(ws.session.undo_depth(), depth + 2);
        assert!(ws.session.selection.is_empty());
    }

    #[test]
    fn a_click_on_only_the_turned_result_picks_nothing() {
        let (mut ws, step, ctx) = editing_turned();
        let (start, held) = (turn_params(&ws, step), turn_tool(&ws).selection());
        let at = DVec3::new(31.2, 0.0, -6.7);
        assert!(ws.pick_at(ws.to_screen(at).unwrap()).is_none(), "nothing was there before the turn");
        click(&mut ws, at);
        pass(&ctx, &mut ws, 1.0);
        assert_eq!((turn_params(&ws, step), turn_tool(&ws).selection()), (start, held));
    }

    #[test]
    fn a_refused_pick_leaves_the_rotate_step_as_it_was() {
        let (mut ws, step, ctx) = editing_turned();
        let (start, held) = (turn_params(&ws, step), turn_tool(&ws).selection());
        click(&mut ws, DVec3::new(10.0, 0.0, 5.0));
        assert_eq!(turn_tool(&ws).selection().len(), 3);
        pass(&ctx, &mut ws, 1.0);
        assert!(!ws.toasts.is_empty(), "it says why");
        assert_eq!((turn_params(&ws, step), turn_tool(&ws).selection()), (start, held));
        assert_eq!(turn_tool(&ws).editing, Some(TurnField::Turned));
    }

    #[test]
    fn a_double_click_while_editing_takes_the_whole_body() {
        let (mut ws, step, ctx) = editing_turned();
        let depth = ws.session.undo_depth();
        let front = DVec3::new(5.0, 0.0, 5.0);
        click(&mut ws, front);
        pass(&ctx, &mut ws, 0.1);
        assert!(ws.double_click(ws.to_screen(front).unwrap()));
        pass(&ctx, &mut ws, 1.0);
        let p = turn_params(&ws, step);
        assert_eq!(p["items"].as_array().map(Vec::len), Some(2), "{p}");
        assert!(p["faces"].as_array().is_none_or(Vec::is_empty), "{p}");
        assert!(ws.toasts.is_empty());
        assert_eq!(ws.session.undo_depth(), depth + 1);
    }

    #[test]
    fn done_and_escape_end_the_editing_and_keep_the_step_open() {
        for escape in [false, true] {
            let (mut ws, step, ctx) = editing_turned();
            let start = turn_params(&ws, step);
            if escape {
                ws.escape()
            } else {
                rotate_edit(&mut ws, TurnField::Turned)
            }
            pass(&ctx, &mut ws, 0.0);
            assert_eq!((turn_tool(&ws).editing, ws.history.open), (None, Some(step)));
            assert_eq!(turn_params(&ws, step), start);
        }
    }

    #[test]
    fn cancel_after_editing_restores_the_step() {
        let (mut ws, step, ctx) = editing_turned();
        let start = turn_params(&ws, step);
        click_badge(&mut ws, FACE);
        pass(&ctx, &mut ws, 0.0);
        assert_ne!(turn_params(&ws, step), start);
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        assert_eq!(turn_params(&ws, step), start);
    }

    /// A pick clicked just before the step's Done goes into it.
    #[test]
    fn done_right_after_a_click_keeps_the_pick() {
        let (mut ws, step, ctx) = editing_turned();
        let start = turn_params(&ws, step);
        click_badge(&mut ws, FACE);
        pass(&ctx, &mut ws, 0.0);
        click(&mut ws, DVec3::new(5.0, 5.0, 10.0));
        ws.finish_live();
        assert_eq!(turn_params(&ws, step)["faces"], start["faces"]);
    }

    #[test]
    fn the_last_pick_taken_out_leaves_the_step_until_another_is_picked() {
        let (mut ws, step, ctx) = editing_turned();
        click_badge(&mut ws, FACE);
        pass(&ctx, &mut ws, 0.0);
        let one = turn_params(&ws, step);
        click_badge(&mut ws, BODY);
        pass(&ctx, &mut ws, 0.0);
        assert!(!turn_tool(&ws).has_picks());
        assert_eq!(turn_params(&ws, step), one);
        rotate_edit_end(&mut ws);
        assert_eq!(turn_tool(&ws).selection().len(), 1);
    }

    #[test]
    fn undo_while_editing_brings_the_pick_back() {
        let (mut ws, _, ctx) = editing_turned();
        click_badge(&mut ws, FACE);
        pass(&ctx, &mut ws, 0.0);
        assert_eq!(ws.rotate_badges_screen().len(), 1);
        for (id, badges) in [("undo", 2), ("redo", 1)] {
            ws.act(crate::workspace::toolbar::Action::Command(id), id);
            pass(&ctx, &mut ws, 0.0);
            assert_eq!((ws.rotate_badges_screen().len(), turn_tool(&ws).editing), (badges, Some(TurnField::Turned)), "{id}");
        }
    }

    #[test]
    fn opening_another_step_ends_the_editing() {
        for other in [Some(0), None] {
            let (mut ws, step, ctx) = editing_turned();
            let start = turn_params(&ws, step);
            match other {
                Some(i) => ws.open_history_step(i),
                None => ws.history.open = None,
            }
            pass(&ctx, &mut ws, 0.0);
            assert!(!matches!(&ws.tool, Tool::RotateAxis(t) if t.editing.is_some()), "{:?}", ws.tool);
            assert_eq!(turn_params(&ws, step), start);
        }
    }

    /// The opened step's Axis being edited, with only the second block turned.
    fn editing_axis() -> (Workspace, usize, egui::Context) {
        let (mut ws, step, ctx) = opened_axis_turn(true);
        rotate_edit(&mut ws, TurnField::Axis);
        pass(&ctx, &mut ws, 1.0);
        assert_eq!(turn_tool(&ws).editing, Some(TurnField::Axis));
        (ws, step, ctx)
    }

    fn click_axis_badge(ws: &mut Workspace) {
        let at = ws.to_screen(turn_tool(ws).axis_at.unwrap()).unwrap();
        ws.click_at(at, false);
    }

    #[test]
    fn editing_the_axis_shows_only_its_badge() {
        let (ws, ..) = editing_axis();
        assert!(ws.rotate_badges_screen().is_empty());
        let at = ws.to_screen(turn_tool(&ws).axis_at.unwrap()).unwrap();
        assert_eq!(ws.rotate_badge_at(at), Some(None));
    }

    #[test]
    fn the_axis_badge_lets_the_axis_go_and_a_click_takes_another() {
        let (mut ws, step, ctx) = editing_axis();
        let start = turn_params(&ws, step);
        click_axis_badge(&mut ws);
        pass(&ctx, &mut ws, 0.0);
        assert!(turn_tool(&ws).about.is_none() && turn_tool(&ws).has_picks());
        assert_eq!(turn_params(&ws, step), start);
        click(&mut ws, DVec3::Z * -20.0);
        pass(&ctx, &mut ws, 0.0);
        let p = turn_params(&ws, step);
        assert_eq!((&p["origin"], &p["axis"], &p["angle"]), (&json!([0.0, 0.0, 0.0]), &json!([0.0, 0.0, 1.0]), &json!(20)), "{p}");
        assert_eq!(turn_tool(&ws).editing, Some(TurnField::Axis));
    }

    #[test]
    fn an_original_edge_taken_as_the_axis_goes_into_the_step() {
        let (mut ws, step, ctx) = editing_axis();
        let first = ws.session.doc.bodies[0].id.0;
        click(&mut ws, DVec3::new(10.0, 0.0, 5.0));
        pass(&ctx, &mut ws, 0.0);
        let p = turn_params(&ws, step);
        assert!(p["about"]["body"] == first && p["about"]["edge"].is_u64(), "{p}");
        assert!(p["origin"].is_null() && p["axis"].is_null() && p["angle"] == 20, "{p}");
        // The same edge again: let go, the step left alone.
        click(&mut ws, DVec3::new(10.0, 0.0, 3.0));
        pass(&ctx, &mut ws, 0.0);
        assert!(turn_tool(&ws).about.is_none(), "{:?}", ws.tool);
        assert_eq!(turn_params(&ws, step), p);
    }

    #[test]
    fn a_flat_face_is_no_axis_for_an_opened_step() {
        let (mut ws, step, ctx) = editing_axis();
        let (start, about) = (turn_params(&ws, step), turn_tool(&ws).about);
        click(&mut ws, DVec3::new(5.0, 0.0, 5.0));
        pass(&ctx, &mut ws, 0.0);
        assert_eq!((turn_params(&ws, step), turn_tool(&ws).about), (start, about));
    }

    #[test]
    fn editing_one_field_ends_the_other() {
        let (mut ws, ..) = editing_turned();
        rotate_edit(&mut ws, TurnField::Axis);
        assert_eq!(turn_tool(&ws).editing, Some(TurnField::Axis));
        assert!(ws.rotate_badges_screen().is_empty());
    }

    #[test]
    fn ending_with_no_axis_brings_the_old_one_back() {
        let (mut ws, _, ctx) = editing_axis();
        let axis = turn_tool(&ws).axis;
        click_axis_badge(&mut ws);
        pass(&ctx, &mut ws, 0.0);
        assert!(turn_tool(&ws).axis.is_none());
        ws.escape();
        assert_eq!((turn_tool(&ws).axis, turn_tool(&ws).editing), (axis, None));
    }

    /// Only the axis lights up under the pointer while Axis is edited, and never while it isn't.
    #[test]
    fn a_world_axis_lights_up_only_while_the_axis_is_edited() {
        for (field, lit) in [(TurnField::Axis, Some(2)), (TurnField::Turned, None)] {
            let (mut ws, ..) = opened_axis_turn(true);
            rotate_edit(&mut ws, field);
            ws.cursor = ws.to_screen(DVec3::Z * -20.0);
            ws.update_hover();
            assert_eq!(ws.hover_axis, lit, "{field:?}");
        }
    }

    /// The teal shapes drawn over the model: how see-through each is, and its lowest and highest corner.
    fn teal(ws: &Workspace) -> Vec<(u8, DVec3, DVec3)> {
        let shape = |o| match o {
            shapecraft_render::Overlay::Fill { tris, color } if color.with_alpha(0) == ALIGN_TINT.with_alpha(0) => {
                let (lo, hi) =
                    tris.iter().flatten().fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(l, h), p| (l.min(*p), h.max(*p)));
                Some((color.3, lo.round(), hi.round()))
            }
            _ => None,
        };
        ws.overlays().into_iter().filter_map(shape).collect()
    }

    /// The turned block and the tilted top, where they were.
    fn originals() -> Vec<(u8, DVec3, DVec3)> {
        let a = ALIGN_TINT.3;
        vec![(a, DVec3::new(30.0, 0.0, 0.0), DVec3::new(40.0, 10.0, 10.0)), (a, DVec3::new(0.0, 0.0, 10.0), DVec3::new(10.0, 10.0, 10.0))]
    }

    #[test]
    fn editing_to_rotate_lights_the_picks_where_they_were() {
        let (mut ws, step, ctx) = editing_turned();
        assert_eq!(ws.shown_look().map(|(s, _)| s), None);
        assert_eq!(teal(&ws), originals());
        rotate_edit_end(&mut ws);
        pass(&ctx, &mut ws, 0.0);
        assert_eq!(ws.shown_look().map(|(s, _)| s), Some(step));
        assert!(teal(&ws).is_empty());
    }

    #[test]
    fn a_held_handle_while_editing_shows_no_ghost() {
        let (mut ws, _, ctx) = editing_turned();
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.dragging, t.angle) = (Some((0.0, 45.0)), 45.0);
        for _ in 0..50 {
            pass(&ctx, &mut ws, 0.0);
            if ws.has_live_preview() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(ws.has_live_preview());
        assert!(ws.shown_look().is_none());
        assert_eq!(teal(&ws), originals());
    }

    #[test]
    fn hover_while_editing_lights_the_original() {
        let (mut ws, ..) = editing_turned();
        ws.cursor = ws.to_screen(DVec3::new(5.0, 5.0, 10.0));
        ws.update_hover();
        assert!(matches!(ws.hover, Some(Pick::Face { .. })), "{:?}", ws.hover);
        assert_eq!(ws.scene_hover(), None);
        let mut want = originals();
        want.push((70, DVec3::new(0.0, 0.0, 10.0), DVec3::new(10.0, 10.0, 10.0)));
        assert_eq!(teal(&ws), want);
    }

    /// The badge stays on its face where the handle started, the handle itself having gone on to the step's angle.
    #[test]
    fn an_opened_steps_badge_only_makes_way_for_the_handle_where_it_is() {
        let (mut ws, _, ctx) = editing_turned();
        click_badge(&mut ws, BODY);
        pass(&ctx, &mut ws, 0.0);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.angle = 90.0;
        assert_eq!(t.center.round(), DVec3::new(5.0, 5.0, 10.0), "the handle starts on the face's middle");
        let on_face = ws.to_screen(DVec3::new(5.0, 5.0, 10.0)).unwrap();
        assert!(ws.rotate_badges_screen()[0].distance(on_face) < 1.0);
    }

    #[test]
    fn undo_past_the_turn_puts_its_tool_away() {
        let (mut ws, step, ctx) = editing_turned();
        for _ in 0..3 {
            ws.act(crate::workspace::toolbar::Action::Command("undo"), "Undo");
            pass(&ctx, &mut ws, 0.0);
        }
        assert!(ws.session.all_steps().get(step).is_none());
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
    }

    /// What is hidden now isn't picked, though it showed before the step.
    #[test]
    fn a_body_hidden_since_the_turn_is_not_picked_while_editing() {
        let (mut ws, step, ctx) = editing_turned();
        let first = ws.session.doc.bodies[0].id;
        let front = DVec3::new(5.0, 0.0, 5.0);
        let under = |ws: &Workspace| ws.pick_at(ws.to_screen(front).unwrap()).and_then(|(p, _)| p.body());
        assert_eq!(under(&ws), Some(first));
        ws.run("show_hide", json!({"items": [first.0], "visible": false})).unwrap();
        pass(&ctx, &mut ws, 0.0);
        assert_eq!(turn_tool(&ws).editing, Some(TurnField::Turned));
        assert_eq!(under(&ws), None);
        ws.open_history_step(step);
        ws.run("show_hide", json!({"items": [first.0], "visible": true})).unwrap();
        pass(&ctx, &mut ws, 0.0);
        assert_eq!(under(&ws), Some(first));
    }

    #[test]
    fn a_change_to_an_earlier_step_shows_in_the_picks_being_edited() {
        let (mut ws, _, ctx) = editing_turned();
        let block = ws.session.all_steps().iter().rposition(|h| h.kind == "extrude").unwrap();
        ws.run("edit_step", json!({"step": block, "params": {"distance": 25}})).unwrap();
        pass(&ctx, &mut ws, 0.0);
        assert_eq!(teal(&ws)[0].2, DVec3::new(40.0, 10.0, 25.0));
        assert_eq!(turn_tool(&ws).editing, Some(TurnField::Turned));
    }

    #[test]
    fn a_click_waiting_when_the_card_closes_is_forgotten() {
        let (mut ws, _, ctx) = editing_turned();
        click(&mut ws, DVec3::new(5.0, 0.0, 5.0));
        assert!(ws.card.rotate_wait.is_some());
        ws.history.open = None;
        pass(&ctx, &mut ws, 0.0);
        assert_eq!(ws.card.rotate_wait, None);
    }

    /// The menu acts on the model as it is, not on a face of the one from before the step.
    #[test]
    fn a_right_click_while_editing_is_on_no_original_face() {
        let (mut ws, _, ctx) = editing_turned();
        let at = ws.to_screen(DVec3::new(5.0, 0.0, 5.0)).unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut ws, vec![egui::Event::PointerMoved(at)]);
        frame(&ctx, &mut ws, vec![button(true)]);
        frame(&ctx, &mut ws, vec![button(false)]);
        assert!(matches!(ws.context_menu, Some((_, None, _))), "{:?}", ws.context_menu);
    }

    /// A box and the four faces of a small block on a cylinder's side turned 60°, To Rotate being edited. The block turns
    /// only with all four.
    fn editing_a_block() -> (Workspace, usize, egui::Context) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Block turn");
        for p in [
            json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 15}),
            json!({"kind": "box", "at": [20, 0, 9], "length": 6, "width": 5, "height": 6, "result": "union"}),
            json!({"kind": "box", "at": [45, 0, 0], "length": 18, "width": 18, "height": 15}),
        ] {
            s.execute("primitive", &p).unwrap();
        }
        let turn = json!({"items": [2], "faces": [{"body": 1, "faces": [2, 3, 5, 6]}], "origin": [0, 0, 0], "axis": [0, 0, 1],
                          "angle": 60, "tool": "axis"});
        s.execute("rotate", &turn).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        frame(&ctx, &mut ws, Vec::new());
        ws.open_history_step(step);
        frame(&ctx, &mut ws, Vec::new());
        rotate_edit(&mut ws, TurnField::Turned);
        pass(&ctx, &mut ws, 1.0);
        assert_eq!(turn_tool(&ws).selection().len(), 5);
        (ws, step, ctx)
    }

    /// Takes the first face that turns out by its chip, and lets the step follow for a few frames.
    fn drop_face(ws: &mut Workspace, step: usize, ctx: &egui::Context) {
        let face = turn_tool(ws).selection().into_iter().find(FACE).unwrap();
        let slot = crate::workspace::step_picks::step_slots(&ws.session.all_steps()[step])[0];
        rotate_step_drop(ws, step, slot, face);
        for _ in 0..3 {
            pass(ctx, ws, 0.0);
        }
    }

    #[test]
    fn a_face_taken_out_stays_out_when_the_rest_cannot_turn() {
        let (mut ws, step, ctx) = editing_a_block();
        let start = turn_params(&ws, step);
        drop_face(&mut ws, step, &ctx);
        assert_eq!(ws.toasts.len(), 1, "it says why, once");
        assert_eq!((turn_tool(&ws).selection().len(), ws.rotate_badges_screen().len()), (4, 4));
        assert_eq!(turn_params(&ws, step), start, "the step waits for picks that work");
        for _ in 0..3 {
            drop_face(&mut ws, step, &ctx);
        }
        let p = turn_params(&ws, step);
        assert!(p["faces"].as_array().is_none_or(Vec::is_empty) && p["items"] == json!([2]) && p["angle"] == 60, "{p}");
        assert_eq!(turn_tool(&ws).selection().len(), 1);
    }

    #[test]
    fn a_face_taken_out_while_not_editing_starts_editing_when_the_rest_cannot_turn() {
        let (mut ws, step, ctx) = editing_a_block();
        rotate_edit_end(&mut ws);
        drop_face(&mut ws, step, &ctx);
        assert_eq!((turn_tool(&ws).selection().len(), turn_tool(&ws).editing), (4, Some(TurnField::Turned)));
    }

    #[test]
    fn done_on_picks_that_cannot_turn_brings_the_steps_own_back() {
        let (mut ws, step, ctx) = editing_a_block();
        let start = turn_params(&ws, step);
        drop_face(&mut ws, step, &ctx);
        rotate_edit_end(&mut ws);
        pass(&ctx, &mut ws, 0.0);
        assert_eq!((turn_tool(&ws).selection().len(), turn_tool(&ws).editing), (5, None));
        assert_eq!(turn_params(&ws, step), start);
    }

    /// The angle set on the card meanwhile goes into the step, and the picks stay as they were left.
    #[test]
    fn a_new_angle_keeps_what_was_taken_out() {
        let (mut ws, step, ctx) = editing_a_block();
        drop_face(&mut ws, step, &ctx);
        ws.run("edit_step", json!({"step": step, "params": {"angle": 50}})).unwrap();
        for _ in 0..3 {
            pass(&ctx, &mut ws, 0.0);
        }
        assert_eq!((turn_tool(&ws).selection().len(), turn_tool(&ws).angle), (4, 50.0));
        assert_eq!(turn_params(&ws, step)["angle"], 50);
    }

    #[test]
    fn editing_a_turn_keeps_the_steps_after_it() {
        let (mut ws, step, ctx) = opened_axis_turn(false);
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        ws.run("primitive", json!({"kind": "box", "at": [80, 0, 0], "length": 5, "width": 5, "height": 5})).unwrap();
        let (steps, bodies) = (ws.session.all_steps().len(), ws.session.doc.bodies.len());
        ws.open_history_step(step);
        pass(&ctx, &mut ws, 0.0);
        rotate_edit(&mut ws, TurnField::Turned);
        click_badge(&mut ws, FACE);
        pass(&ctx, &mut ws, 0.0);
        assert!(turn_params(&ws, step)["faces"].as_array().is_none_or(Vec::is_empty));
        assert_eq!((ws.session.all_steps().len(), ws.session.doc.bodies.len()), (steps, bodies));
        assert!(ws.session.all_steps().iter().all(|h| h.error.is_none()));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod hiding_sizes {
    use egui::pos2;

    use super::super::in_app::{pass, sketch_with, tap};
    use crate::workspace::Workspace;
    use crate::workspace::tools::Tool;

    /// An open sketch with a rectangle just drawn with the Rectangle tool, its sizes up and the tool still waiting. Clicks a
    /// second apart (two within egui's double-click time are one double-click), left of the constraint column.
    fn just_drew_a_rectangle() -> (Workspace, egui::Context) {
        let (mut ws, ctx) = sketch_with(&[]);
        ws.tool = Tool::Rectangle { first: None };
        tap(&ctx, &mut ws, pos2(520.0, 500.0));
        pass(&ctx, &mut ws, 1.0);
        tap(&ctx, &mut ws, pos2(660.0, 400.0));
        pass(&ctx, &mut ws, 1.0);
        assert_eq!(ws.session.active_sketch().unwrap().entities.len(), 4);
        assert!(!ws.just_drawn.is_empty() && !ws.entity_dims().is_empty(), "its sizes show");
        (ws, ctx)
    }

    #[test]
    fn the_next_shapes_first_click_hides_the_last_ones_sizes() {
        let (mut ws, ctx) = just_drew_a_rectangle();
        tap(&ctx, &mut ws, pos2(560.0, 650.0));
        assert!(matches!(ws.tool, Tool::Rectangle { first: Some(_) }), "the next one started");
        assert!(ws.just_drawn.is_empty() && ws.entity_dims().is_empty());
    }

    #[test]
    fn a_click_on_empty_canvas_hides_the_last_shapes_sizes() {
        let (mut ws, ctx) = just_drew_a_rectangle();
        ws.tool = Tool::Idle;
        tap(&ctx, &mut ws, pos2(560.0, 650.0));
        assert!(ws.just_drawn.is_empty() && ws.entity_dims().is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod align_stage_tests {
    use std::sync::Arc;

    use egui::{Event, Modifiers, PointerButton, Pos2};
    use glam::DVec3;
    use serde_json::{Value, json};
    use shapecraft_doc::{ItemId, Pick};

    use super::super::align_drag::{DotKind, face_dots};
    use super::super::scene::ALIGN_TINT;
    use crate::workspace::toolbar::UiAction;
    use crate::workspace::tools::{AlignDrag, AlignDrop, AlignLive, Tool};
    use crate::workspace::{ToolKind, Workspace};

    /// A workspace with 10 mm cubes standing on these points, drawn once so model points have a place on screen.
    fn cubes(at: &[[f64; 3]]) -> (Workspace, Vec<ItemId>) {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Align");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for at in at {
            ws.session.execute("primitive", &json!({"kind": "box", "at": at, "length": 10, "width": 10, "height": 10})).unwrap();
        }
        ws.session.selection.clear();
        draw(&mut ws);
        let ids = ws.session.doc.bodies.iter().map(|b| b.id).collect();
        (ws, ids)
    }

    fn draw(ws: &mut Workspace) {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = egui::Context::default().run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn click(ws: &mut Workspace, p: DVec3) {
        ws.click_at(ws.to_screen(p).unwrap(), false);
    }

    /// The flat face of this body whose outward normal is `n`.
    fn face(ws: &Workspace, body: ItemId, n: DVec3) -> u32 {
        let s = &ws.session;
        let shape = &s.doc.body(body).unwrap().shape;
        let count = s.kernel.face_count(shape).unwrap();
        (0..count).find(|&f| s.kernel.face_plane(shape, f).ok().flatten().is_some_and(|p| p.normal.dot(n) > 0.99)).unwrap()
    }

    #[test]
    fn align_with_nothing_selected_picks_bodies_then_next() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0]]);
        let body = ids[0];
        ws.start_tool(ToolKind::Align);
        let Tool::Align { items, chosen, from, .. } = &ws.tool else { panic!("Align opens, not {:?}", ws.tool.hint()) };
        assert!(items.is_empty() && !*chosen && from.is_none());
        assert_eq!(ws.tool.hint(), Some(("Align", "Select the bodies to align, then press Next")));
        draw(&mut ws);
        assert_eq!(ws.seen_bottom, ["Cancel"]);
        ws.align_next();
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, .. }), "Next waits for a body");
        // Empty space picks nothing.
        click(&mut ws, DVec3::new(40.0, 40.0, 0.0));
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, .. }) && ws.session.selection.is_empty());
        let top = DVec3::new(0.0, 0.0, 10.0);
        click(&mut ws, top);
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, from: None, .. }), "a click takes the body");
        assert_eq!(ws.session.selection, [Pick::Body { body }]);
        click(&mut ws, top);
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, .. }), "another click lets it go");
        assert!(ws.session.selection.is_empty());
        click(&mut ws, top);
        draw(&mut ws);
        assert_eq!(ws.seen_bottom, ["Cancel", "Next"]);
        ws.align_next();
        draw(&mut ws);
        assert_eq!(ws.seen_bottom, ["Cancel"]);
        assert!(matches!(&ws.tool, Tool::Align { items, chosen: true, from: None, to: None, .. } if *items == [body]));
        assert_eq!(ws.session.selection, [Pick::Body { body }]);
        assert_eq!(ws.tool.hint(), Some(("Align", "Select a face or an edge to align, then its target")));
    }

    #[test]
    fn a_body_picked_in_the_items_list_is_one_of_the_bodies_to_align() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        ws.start_tool(ToolKind::Align);
        // As a click on a row of the Items list does it.
        ws.run("select", json!({ "picks": [{ "kind": "body", "body": b.0 }] })).unwrap();
        ws.predict_tool();
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, .. }), "{:?}", ws.tool.hint());
        assert!(ws.align_next_ready());
        draw(&mut ws);
        assert_eq!(ws.seen_bottom, ["Cancel", "Next"]);
        // One more in the view: both are picked, and both are aligned.
        click(&mut ws, DVec3::new(0.0, 0.0, 10.0));
        assert_eq!(ws.session.selection, [Pick::Body { body: b }, Pick::Body { body: a }]);
        ws.align_next();
        assert!(matches!(&ws.tool, Tool::Align { items, chosen: true, .. } if *items == [b, a]), "{:?}", ws.tool.hint());
        assert_eq!(ws.session.selection, [Pick::Body { body: b }, Pick::Body { body: a }]);
    }

    #[test]
    fn opening_the_bodies_stage_lets_go_of_what_is_not_a_body() {
        let (mut ws, _) = cubes(&[[0.0, 0.0, 0.0]]);
        ws.session.selection = vec![Pick::Sketch { sketch: ItemId(999) }];
        ws.start_tool(ToolKind::Align);
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, .. }), "{:?}", ws.tool.hint());
        assert!(ws.session.selection.is_empty(), "{:?}", ws.session.selection);
        assert!(!ws.align_next_ready());
    }

    #[test]
    fn return_is_next_while_picking_bodies() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0]]);
        ws.start_tool(ToolKind::Align);
        click(&mut ws, DVec3::new(0.0, 0.0, 10.0));
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(matches!(&ws.tool, Tool::Align { items, chosen: true, .. } if *items == [ids[0]]), "{:?}", ws.tool.hint());
    }

    #[test]
    fn next_shows_at_the_bottom_with_the_confirm_buttons_in_the_toolbar() {
        let (mut ws, _) = cubes(&[[0.0, 0.0, 0.0]]);
        ws.settings.confirm_buttons = "Toolbar".into();
        ws.start_tool(ToolKind::Align);
        draw(&mut ws);
        assert!(ws.seen_bottom.is_empty(), "Cancel is in the toolbar: {:?}", ws.seen_bottom);
        click(&mut ws, DVec3::new(0.0, 0.0, 10.0));
        draw(&mut ws);
        assert_eq!(ws.seen_bottom, ["Cancel", "Next"]);
        ws.align_next();
        draw(&mut ws);
        assert!(ws.seen_bottom.is_empty(), "{:?}", ws.seen_bottom);
    }

    #[test]
    fn escape_while_picking_bodies_ends_align_without_a_step() {
        let (mut ws, _) = cubes(&[[0.0, 0.0, 0.0]]);
        ws.start_tool(ToolKind::Align);
        click(&mut ws, DVec3::new(0.0, 0.0, 10.0));
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, .. }) && ws.session.selection.len() == 1);
        let (steps, undo) = (ws.session.all_steps().len(), ws.session.undo_depth());
        ws.escape();
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool.hint());
        assert_eq!((ws.session.all_steps().len(), ws.session.undo_depth()), (steps, undo));
    }

    #[test]
    fn align_with_a_body_selected_skips_the_bodies_stage() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0]]);
        ws.session.selection = vec![Pick::Body { body: ids[0] }];
        ws.start_tool(ToolKind::Align);
        assert!(matches!(&ws.tool, Tool::Align { items, chosen: true, from: None, .. } if *items == [ids[0]]), "{:?}", ws.tool.hint());
    }

    #[test]
    fn flip_after_a_drag_keeps_both_points() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        // A corner of the first cube's +X face goes onto a point of the second one's top.
        let (p, q) = (DVec3::new(5.0, -5.0, 0.0), DVec3::new(27.0, 1.0, 10.0));
        let (fa, fb) = (face(&ws, a, DVec3::X), face(&ws, b, DVec3::Z));
        let to = json!({ "body": b.0, "face": fb, "at": [q.x, q.y, q.z] });
        let al = AlignLive { items: vec![a], from: (a, fa), from_at: Some(p), to, flip: false, edge: false, slide: DVec3::ZERO, turn: 0.0 };
        assert!(ws.run_live("align", al.request(DVec3::ZERO, 0.0), false));
        ws.align_gizmo(al);
        let bounds = |ws: &Workspace| shapecraft_engine::cmd::body_box(&ws.session, ws.session.doc.body(a).unwrap()).unwrap();
        // The grabbed corner is a corner of the cube's footprint on the target face.
        let on_q = |bb: &shapecraft_kernel::Aabb| {
            [bb.min.x, bb.max.x].iter().any(|x| (x - q.x).abs() < 1e-6) && [bb.min.y, bb.max.y].iter().any(|y| (y - q.y).abs() < 1e-6)
        };
        let before = bounds(&ws);
        assert!((before.min.z - 10.0).abs() < 1e-6 && on_q(&before), "on top, the corner on the point: {before:?}");
        let steps = ws.session.all_steps().len();
        ws.flip_align_gizmo();
        let all = ws.session.all_steps();
        assert_eq!(all.len(), steps, "the same step");
        let sent: &Value = &all[steps - 1].entries[0].params;
        assert_eq!(sent["flip"], json!(true));
        assert_eq!(sent["from"]["at"], json!([p.x, p.y, p.z]));
        assert_eq!(sent["to"]["at"], json!([q.x, q.y, q.z]));
        let after = bounds(&ws);
        assert!((after.max.z - 10.0).abs() < 1e-6 && on_q(&after), "through to the other side, still on the point: {after:?}");
        let Tool::Move(t) = &ws.tool else { panic!("the gizmo stays, not {:?}", ws.tool.hint()) };
        assert_eq!(t.align.as_ref().and_then(|al| al.from_at), Some(p));
    }

    #[test]
    fn align_draws_its_bodies_see_through_until_done() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let teal = (a, ALIGN_TINT.with_alpha(255));
        ws.start_tool(ToolKind::Align);
        click(&mut ws, DVec3::new(0.0, 0.0, 10.0));
        assert!(matches!(&ws.tool, Tool::Align { chosen: false, .. }) && ws.session.selection == [Pick::Body { body: a }]);
        assert!(ws.boolean_ghosts().is_empty(), "plain while the bodies are being picked");
        ws.align_next();
        assert_eq!(ws.boolean_ghosts(), [teal], "see-through once chosen, and nothing where it was");
        let (fa, fb) = (face(&ws, a, DVec3::X), face(&ws, b, DVec3::Z));
        let to = json!({ "body": b.0, "face": fb });
        let al = AlignLive { items: vec![a], from: (a, fa), from_at: None, to, flip: false, edge: false, slide: DVec3::ZERO, turn: 0.0 };
        assert!(ws.run_live("align", al.request(DVec3::ZERO, 0.0), false));
        ws.align_gizmo(al);
        assert!(matches!(&ws.tool, Tool::Move(t) if t.align.is_some()));
        assert_eq!(ws.boolean_ghosts(), [teal], "still see-through with the handles up");
        assert!(ws.split_tints().is_empty(), "drawn once, as the ghost");
        ws.ui_action(UiAction::ToolDone);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool.hint());
        assert!(ws.boolean_ghosts().is_empty(), "plain again after Done");
    }

    #[test]
    fn align_bodies_stay_picked_but_are_not_lit_as_picked() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let picked = Pick::Body { body: a };
        ws.start_tool(ToolKind::Align);
        click(&mut ws, DVec3::new(0.0, 0.0, 10.0));
        assert_eq!(ws.scene_selection(), [picked], "lit while the bodies are being picked");
        ws.align_next();
        assert!(ws.scene_selection().is_empty(), "the ghost's faces keep its colour: {:?}", ws.scene_selection());
        assert_eq!(ws.session.selection, [picked]);
        let (fa, fb) = (face(&ws, a, DVec3::X), face(&ws, b, DVec3::Z));
        let to = json!({ "body": b.0, "face": fb });
        let al = AlignLive { items: vec![a], from: (a, fa), from_at: None, to, flip: false, edge: false, slide: DVec3::ZERO, turn: 0.0 };
        assert!(ws.run_live("align", al.request(DVec3::ZERO, 0.0), false));
        ws.align_gizmo(al);
        assert!(matches!(&ws.tool, Tool::Move(t) if t.align.is_some() && t.dragging.is_none()));
        assert!(ws.scene_selection().is_empty(), "nor with the handles up: {:?}", ws.scene_selection());
        assert_eq!(ws.session.selection, [picked]);
    }

    /// Align with these bodies chosen and a point of theirs being dragged.
    fn dragging(ws: &mut Workspace, items: &[ItemId], drag: AlignDrag) {
        ws.tool = Tool::Align {
            items: items.to_vec(),
            from: None,
            to: None,
            flip: false,
            edge: false,
            chosen: true,
            from_at: None,
            drag: Some(drag),
        };
    }

    /// Where a drag of a point of `from` would land with the cursor over the model point `p`.
    fn drop_at(ws: &Workspace, from: (ItemId, u32), edge: bool, p: DVec3) -> Option<AlignDrop> {
        let drag = AlignDrag { from, edge, at: DVec3::ZERO, over: None };
        ws.align_drop_under(&drag, ws.to_screen(p).unwrap())
    }

    fn bounds(ws: &Workspace, body: ItemId) -> shapecraft_kernel::Aabb {
        shapecraft_engine::cmd::body_box(&ws.session, ws.session.doc.body(body).unwrap()).unwrap()
    }

    /// A straight edge of this body between these two points, with its ends as the kernel orders them.
    fn edge(ws: &Workspace, body: ItemId, p: DVec3, q: DVec3) -> (u32, DVec3, DVec3) {
        let s = &ws.session;
        let shape = &s.doc.body(body).unwrap().shape;
        let ends = |e| match s.kernel.edge_curve(shape, e).unwrap().recognized() {
            shapecraft_kernel::EdgeCurve::Line { a, b } => Some((a, b)),
            _ => None,
        };
        let same = |(a, b): (DVec3, DVec3)| a.distance(p) + b.distance(q) < 1e-6 || a.distance(q) + b.distance(p) < 1e-6;
        let count = s.kernel.edge_count(shape).unwrap();
        (0..count).find_map(|e| ends(e).filter(|&l| same(l)).map(|(a, b)| (e, a, b))).unwrap()
    }

    #[test]
    fn dragging_a_face_point_onto_another_body_aligns_point_to_point() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let (top, side) = (face(&ws, a, DVec3::Z), face(&ws, b, DVec3::X));
        let (corner, drop) = (DVec3::new(5.0, 5.0, 10.0), DVec3::new(45.0, -2.0, 7.0));
        let undo = ws.session.undo_depth();
        let over = Some(AlignDrop { body: b, index: side, at: drop, snapped: false });
        dragging(&mut ws, &[a], AlignDrag { from: (a, top), edge: false, at: corner, over });

        assert!(ws.release_align_drag());

        let shape = &ws.session.doc.body(a).unwrap().shape;
        let moved = face_dots(ws.session.kernel.as_ref(), shape, top).unwrap().unwrap();
        assert!(moved.dots.iter().any(|d| d.kind == DotKind::Corner && d.at.distance(drop) < 1e-6), "{:?}", moved.dots);
        assert!(moved.normal.distance(DVec3::NEG_X) < 1e-6, "face to face: {}", moved.normal);
        assert_eq!(ws.session.undo_depth(), undo + 1, "one step");
        let Tool::Move(t) = &ws.tool else { panic!("the handles after the drop, not {:?}", ws.tool.hint()) };
        let al = t.align.as_deref().unwrap();
        assert_eq!(al.from_at, Some(corner));
        assert_eq!((al.from, al.edge, &al.items[..]), ((a, top), false, &[a][..]));
        assert_eq!(al.to, json!({ "body": b.0, "face": side, "at": [45.0, -2.0, 7.0] }));
    }

    #[test]
    fn dropping_on_a_cylinder_end_lands_on_its_center() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0]]);
        ws.session.execute("primitive", &json!({"kind": "cylinder", "at": [40, 0, 0], "diameter": 10, "height": 10})).unwrap();
        draw(&mut ws);
        let (a, round) = (ids[0], ws.session.doc.bodies[1].id);
        let from = (a, face(&ws, a, DVec3::Z));
        dragging(&mut ws, &[a], AlignDrag { from, edge: false, at: DVec3::ZERO, over: None });

        let end = drop_at(&ws, from, false, DVec3::new(42.0, 1.0, 10.0)).unwrap();

        assert_eq!((end.body, end.index, end.snapped), (round, face(&ws, round, DVec3::Z), true));
        assert!(end.at.distance(DVec3::new(40.0, 0.0, 10.0)) < 1e-6, "{}", end.at);
        // The side, where it faces the viewer.
        let (_, d) = ws.camera.ray(ws.local(ws.to_screen(DVec3::new(40.0, 0.0, 5.0)).unwrap()), ws.size());
        let out = DVec3::new(-d.x, -d.y, 0.0).normalize();
        assert_eq!(drop_at(&ws, from, false, DVec3::new(40.0, 0.0, 5.0) + out * 5.0), None, "the side isn't flat");
    }

    #[test]
    fn an_edge_drag_lands_only_on_edges() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        // An upright edge of the first cube, and an edge of the second one's top, along x.
        let (ea, start, _) = edge(&ws, a, DVec3::new(5.0, 5.0, 0.0), DVec3::new(5.0, 5.0, 10.0));
        let (eb, ..) = edge(&ws, b, DVec3::new(35.0, -5.0, 10.0), DVec3::new(45.0, -5.0, 10.0));
        dragging(&mut ws, &[a], AlignDrag { from: (a, ea), edge: true, at: start, over: None });

        assert_eq!(drop_at(&ws, (a, ea), true, DVec3::new(40.0, 0.0, 10.0)), None, "a face takes no edge");
        let on = DVec3::new(43.0, -5.0, 10.0);
        let over = drop_at(&ws, (a, ea), true, on).unwrap();
        assert_eq!((over.body, over.index, over.snapped), (b, eb, false));
        assert!(over.at.distance(on) < 0.05, "on the edge under the cursor: {}", over.at);
        let mid = drop_at(&ws, (a, ea), true, DVec3::new(40.02, -5.0, 10.0)).unwrap();
        assert!(mid.snapped && mid.at.distance(DVec3::new(40.0, -5.0, 10.0)) < 1e-6, "its middle, from nearby: {mid:?}");
        let beside = drop_at(&ws, (a, face(&ws, a, DVec3::Z)), false, DVec3::new(43.0, -4.9, 10.0));
        assert_eq!(beside.map(|d| d.index), Some(face(&ws, b, DVec3::Z)), "a face drag takes the face, through its edge");

        let at = over.at;
        dragging(&mut ws, &[a], AlignDrag { from: (a, ea), edge: true, at: start, over: Some(over) });
        assert!(ws.release_align_drag());

        let shape = &ws.session.doc.body(a).unwrap().shape;
        let shapecraft_kernel::EdgeCurve::Line { a: p, b: q } = ws.session.kernel.edge_curve(shape, ea).unwrap().recognized() else {
            panic!("still a line")
        };
        assert!((q - p).normalize().cross(DVec3::X).length() < 1e-6, "parallel to the target: {p} → {q}");
        assert!(p.distance(at).min(q.distance(at)) < 1e-6, "its end on the drop point: {p} → {q}");
        assert!(matches!(&ws.tool, Tool::Move(t) if t.align.as_deref().is_some_and(|al| al.edge && al.from_at == Some(start))));
    }

    #[test]
    fn an_edge_drag_lands_on_the_edge_under_the_cursor_of_two_within_reach() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0]]);
        // A plate a few pixels thick: the top and bottom edges of its side toward the viewer are both in reach.
        let thick = ws.camera.world_per_pixel(ws.size().y) * 4.0;
        ws.session.execute("primitive", &json!({"kind": "box", "at": [40, 0, 0], "length": 10, "width": 10, "height": thick})).unwrap();
        draw(&mut ws);
        let (a, plate) = (ids[0], ws.session.doc.bodies[1].id);
        let (_, d) = ws.camera.ray(ws.local(ws.to_screen(DVec3::new(40.0, 0.0, 0.0)).unwrap()), ws.size());
        let y = if d.y > 0.0 { -5.0 } else { 5.0 };
        let (ea, start, _) = edge(&ws, a, DVec3::new(5.0, 5.0, 0.0), DVec3::new(5.0, 5.0, 10.0));
        dragging(&mut ws, &[a], AlignDrag { from: (a, ea), edge: true, at: start, over: None });
        let (top, bottom) = (DVec3::new(43.0, y, thick), DVec3::new(43.0, y, 0.0));
        let apart = ws.to_screen(top).unwrap().distance(ws.to_screen(bottom).unwrap());
        assert!((1.0..5.0).contains(&apart), "both in reach of a cursor on either: {apart} px");

        for (z, on) in [(thick, top), (0.0, bottom)] {
            let (e, ..) = edge(&ws, plate, DVec3::new(35.0, y, z), DVec3::new(45.0, y, z));
            let over = drop_at(&ws, (a, ea), true, on).unwrap();
            assert_eq!((over.body, over.index), (plate, e), "the edge at z = {z}");
            assert!(over.at.distance(on) < 0.05, "{}", over.at);
        }
    }

    #[test]
    fn an_edge_drag_lands_on_a_straight_edge_beside_a_nearer_round_one() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        // A cylinder beside the second cube, toward the viewer: its rim passes 0.1 mm from the cube's top edge.
        let (_, d) = ws.camera.ray(ws.local(ws.to_screen(DVec3::new(40.0, 0.0, 10.0)).unwrap()), ws.size());
        let side = if d.y > 0.0 { -1.0 } else { 1.0 };
        ws.session.execute("primitive", &json!({"kind": "cylinder", "at": [40, side * 10.1, 0], "diameter": 10, "height": 10})).unwrap();
        draw(&mut ws);
        let (ea, start, _) = edge(&ws, a, DVec3::new(5.0, 5.0, 0.0), DVec3::new(5.0, 5.0, 10.0));
        let (eb, ..) = edge(&ws, b, DVec3::new(35.0, side * 5.0, 10.0), DVec3::new(45.0, side * 5.0, 10.0));
        dragging(&mut ws, &[a], AlignDrag { from: (a, ea), edge: true, at: start, over: None });
        let on = DVec3::new(40.5, side * 5.0, 10.0);
        let through = ws.hits_through(ws.to_screen(on).unwrap());
        let rim = through.iter().position(|(p, _)| matches!(p, Pick::Edge { body, .. } if *body != b));
        let straight = through.iter().position(|(p, _)| *p == Pick::Edge { body: b, edge: eb });
        assert!(rim.is_some() && rim < straight, "the rim is in reach and nearer: {through:?}");

        let over = drop_at(&ws, (a, ea), true, on).unwrap();

        assert_eq!((over.body, over.index), (b, eb));
    }

    #[test]
    fn a_drop_on_nothing_or_on_an_item_changes_nothing() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [0.0, 40.0, 0.0]]);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        let from = (a, face(&ws, a, DVec3::Z));
        let undo = ws.session.undo_depth();
        dragging(&mut ws, &[a, c], AlignDrag { from, edge: false, at: DVec3::new(5.0, 5.0, 10.0), over: None });

        assert_eq!(drop_at(&ws, from, false, DVec3::new(1.0, 41.0, 10.0)), None, "the other body being aligned");
        assert_eq!(drop_at(&ws, from, false, DVec3::new(1.0, 1.0, 10.0)), None, "the dragged body itself");
        assert_eq!(drop_at(&ws, from, false, DVec3::new(20.0, 20.0, 0.0)), None, "nothing there");
        assert_eq!(drop_at(&ws, from, false, DVec3::new(41.0, 1.0, 10.0)).map(|d| d.body), Some(b));
        assert!(!ws.release_align_drag());

        assert_eq!(ws.session.undo_depth(), undo, "no step");
        assert!(
            matches!(&ws.tool, Tool::Align { items, chosen: true, to: None, drag: None, .. } if *items == [a, c]),
            "{:?}",
            ws.tool.hint()
        );
    }

    #[test]
    fn a_body_being_aligned_does_not_hide_the_target_behind_it() {
        // The second cube stands just above the first one's top, in front of it.
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [0.0, 0.0, 10.5]]);
        let (low, high) = (ids[0], ids[1]);
        let from = (high, face(&ws, high, DVec3::Z));
        let behind = DVec3::new(1.0, 1.0, 10.0);
        let hidden = ws.pick_at(ws.to_screen(behind).unwrap()).and_then(|(p, _)| p.body());
        assert_eq!(hidden, Some(high), "the upper cube is what shows there");
        dragging(&mut ws, &[high], AlignDrag { from, edge: false, at: DVec3::ZERO, over: None });

        let over = drop_at(&ws, from, false, behind).unwrap();

        assert_eq!((over.body, over.index, over.snapped), (low, face(&ws, low, DVec3::Z), false));
        assert!(over.at.distance(behind) < 0.05, "{}", over.at);
    }

    #[test]
    fn cancel_after_a_drop_puts_the_bodies_back() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let (top, side) = (face(&ws, a, DVec3::Z), face(&ws, b, DVec3::X));
        let drag = || {
            let over = Some(AlignDrop { body: b, index: side, at: DVec3::new(45.0, -2.0, 7.0), snapped: false });
            AlignDrag { from: (a, top), edge: false, at: DVec3::new(5.0, 5.0, 10.0), over }
        };
        let (undo, before) = (ws.session.undo_depth(), bounds(&ws, a));
        dragging(&mut ws, &[a], drag());
        assert!(ws.release_align_drag());
        assert!(bounds(&ws, a).min.distance(before.min) > 1.0, "moved by the drop");

        ws.ui_action(UiAction::ToolCancel);

        let back = bounds(&ws, a);
        assert!(back.min.distance(before.min) < 1e-9 && back.max.distance(before.max) < 1e-9, "back where it was: {back:?}");
        assert_eq!(ws.session.undo_depth(), undo, "no step left");
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool.hint());

        dragging(&mut ws, &[a], drag());
        assert!(ws.release_align_drag());
        ws.ui_action(UiAction::ToolDone);

        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool.hint());
        assert_eq!(ws.session.undo_depth(), undo + 1, "one step after Done");
    }

    /// One frame of the whole window with these pointer events.
    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>) {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    /// Cubes as [`cubes`], Align started with the first one chosen, and the window the pointer events go to.
    fn aligning(at: &[[f64; 3]]) -> (egui::Context, Workspace, Vec<ItemId>) {
        let (mut ws, ids) = cubes(at);
        ws.session.selection = vec![Pick::Body { body: ids[0] }];
        ws.start_tool(ToolKind::Align);
        let ctx = egui::Context::default();
        for _ in 0..2 {
            frame(&ctx, &mut ws, Vec::new());
        }
        (ctx, ws, ids)
    }

    /// Presses on the model point `p` and moves to `q` in steps, the button still down.
    fn hold(ctx: &egui::Context, ws: &mut Workspace, p: DVec3, q: DVec3) -> Pos2 {
        let (a, b) = (ws.to_screen(p).unwrap(), ws.to_screen(q).unwrap());
        frame(ctx, ws, vec![Event::PointerMoved(a)]);
        frame(ctx, ws, vec![button(a, true)]);
        for i in 1..=10 {
            frame(ctx, ws, vec![Event::PointerMoved(a + (b - a) * (i as f32 / 10.0))]);
        }
        b
    }

    /// The point a press on the model point `p` (or `off` pixels beside it) grabs, to a whole number of microns.
    fn grabs(ws: &Workspace, p: DVec3, off: f32) -> Option<(ItemId, u32, bool, [i64; 3])> {
        let dot = ws.align_dot_under(ws.to_screen(p).unwrap() + egui::vec2(off, 0.0))?;
        Some((dot.0, dot.1, dot.2, (dot.3 * 1e3).round().to_array().map(|v| v as i64)))
    }

    fn drag_of(ws: &Workspace) -> Option<&AlignDrag> {
        match &ws.tool {
            Tool::Align { drag, .. } => drag.as_ref(),
            _ => None,
        }
    }

    #[test]
    fn a_click_on_empty_space_with_the_handles_up_is_done() {
        let (ctx, mut ws, ids) = aligning(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let (fa, fb) = (face(&ws, a, DVec3::X), face(&ws, b, DVec3::Z));
        let to = json!({ "body": b.0, "face": fb });
        let al = AlignLive { items: vec![a], from: (a, fa), from_at: None, to, flip: false, edge: false, slide: DVec3::ZERO, turn: 0.0 };
        let before = ws.session.undo_depth();
        assert!(ws.run_live("align", al.request(DVec3::ZERO, 0.0), false));
        ws.align_gizmo(al);
        frame(&ctx, &mut ws, Vec::new());

        let empty = egui::pos2(520.0, 700.0);
        assert!(ws.empty_canvas_at(empty), "nothing is under the click");
        frame(&ctx, &mut ws, vec![Event::PointerMoved(empty)]);
        frame(&ctx, &mut ws, vec![button(empty, true)]);
        frame(&ctx, &mut ws, vec![button(empty, false)]);

        assert!(matches!(ws.tool, Tool::Idle), "the tool ended, not {:?}", ws.tool.hint());
        assert_eq!(ws.session.undo_depth(), before + 1, "the align stays, as one step");
        assert!(ws.boolean_ghosts().is_empty());
    }

    #[test]
    fn the_point_under_the_pointer_is_the_one_drawn_bigger() {
        let (_ctx, mut ws, _ids) = aligning(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let center = DVec3::new(0.0, 0.0, 10.0);
        ws.cursor = ws.to_screen(center);
        assert!(ws.align_hot_dot().is_some_and(|at| at.distance(center) < 1e-6), "{:?}", ws.align_hot_dot());
        ws.cursor = ws.to_screen(DVec3::new(2.5, 2.5, 10.0));
        assert_eq!(ws.align_hot_dot(), None, "between the points none is");
    }

    #[test]
    fn a_press_on_a_dot_that_does_not_move_is_a_click() {
        let (ctx, mut ws, ids) = aligning(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let a = ids[0];
        let top = face(&ws, a, DVec3::Z);
        let center = DVec3::new(0.0, 0.0, 10.0);
        let at = ws.to_screen(center).unwrap();
        assert_eq!(grabs(&ws, center, 0.0), Some((a, top, false, [0, 0, 10_000])), "the press is on the face's middle point");
        let undo = ws.session.undo_depth();

        frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
        frame(&ctx, &mut ws, vec![button(at, true)]);
        frame(&ctx, &mut ws, vec![button(at, false)]);

        assert_eq!(ws.session.undo_depth(), undo, "nothing was aligned");
        let Tool::Align { from, drag, to, .. } = &ws.tool else { panic!("still Align, not {:?}", ws.tool.hint()) };
        assert_eq!((*from, drag, to), (Some((a, top)), &None, &None), "the face is picked, as a click picks it");
    }

    #[test]
    fn only_the_points_of_a_chosen_body_can_be_grabbed() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let a = ids[0];
        let top = face(&ws, a, DVec3::Z);
        let (center, corner) = (DVec3::new(0.0, 0.0, 10.0), DVec3::new(5.0, -5.0, 10.0));
        let on = |ws: &Workspace, p: DVec3| grabs(ws, p, 0.0);
        ws.start_tool(ToolKind::Align);
        click(&mut ws, center);
        assert_eq!(on(&ws, center), None, "not while the bodies are being picked");
        ws.align_next();

        assert_eq!(on(&ws, center), Some((a, top, false, [0, 0, 10_000])));
        assert_eq!(grabs(&ws, center, -6.0), Some((a, top, false, [0, 0, 10_000])), "from 6 px away");
        assert_eq!(grabs(&ws, center, -14.0), None, "not from 14 px away");
        assert_eq!(on(&ws, DVec3::new(2.5, 2.5, 10.0)), None, "between its points");
        assert_eq!(on(&ws, DVec3::new(40.0, 0.0, 10.0)), None, "a body that isn't being aligned");
        let grabbed = on(&ws, corner).unwrap();
        assert_eq!((grabbed.0, grabbed.2, grabbed.3), (a, false, [5_000, -5_000, 10_000]), "a corner, from whichever face");

        // With an edge picked only its points are offered.
        let (e, start, end) = edge(&ws, a, DVec3::new(5.0, -5.0, 10.0), DVec3::new(5.0, 5.0, 10.0));
        let Tool::Align { from, edge: by_edge, .. } = &mut ws.tool else { panic!("Align") };
        (*from, *by_edge) = (Some((a, e)), true);
        assert_eq!(on(&ws, (start + end) / 2.0), Some((a, e, true, [5_000, 0, 10_000])));
        assert_eq!(on(&ws, start).map(|dot| (dot.1, dot.2)), Some((e, true)), "an end of it");
        assert_eq!(on(&ws, center), None, "no face points with an edge picked");
    }

    #[test]
    fn dragging_a_dot_onto_another_body_aligns_it_there() {
        let (ctx, mut ws, ids) = aligning(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let (top, target) = (face(&ws, a, DVec3::Z), face(&ws, b, DVec3::Z));
        let (center, drop) = (DVec3::new(0.0, 0.0, 10.0), DVec3::new(42.5, 2.5, 10.0));
        let undo = ws.session.undo_depth();

        let end = hold(&ctx, &mut ws, center, drop);

        let drag = drag_of(&ws).expect("a point is being dragged");
        assert!(drag.from == (a, top) && !drag.edge && drag.at.distance(center) < 1e-9, "{drag:?}");
        let over = drag.over.clone().expect("over the other cube's top");
        assert_eq!((over.body, over.index, over.snapped), (b, target, false));
        assert!(over.at.distance(drop) < 0.05, "{}", over.at);
        assert!(
            matches!(&ws.tool, Tool::Align { from: Some(f), edge: false, .. } if *f == (a, top)),
            "the grabbed face is the one to align"
        );
        assert_eq!(ws.session.undo_depth(), undo, "nothing moves before the release");

        frame(&ctx, &mut ws, vec![button(end, false)]);

        assert_eq!(ws.session.undo_depth(), undo + 1, "one step");
        let Tool::Move(t) = &ws.tool else { panic!("the handles after the drop, not {:?}", ws.tool.hint()) };
        assert!(t.align.as_deref().and_then(|al| al.from_at).is_some_and(|at| at.distance(center) < 1e-9));
        let shape = &ws.session.doc.body(a).unwrap().shape;
        let moved = face_dots(ws.session.kernel.as_ref(), shape, top).unwrap().unwrap();
        assert!(moved.origin.distance(over.at) < 1e-6, "the grabbed point on the drop point: {}", moved.origin);
        assert!(moved.normal.distance(DVec3::NEG_Z) < 1e-6, "face to face: {}", moved.normal);
    }

    #[test]
    fn a_drag_let_go_over_nothing_neither_aligns_nor_turns_the_view() {
        let (ctx, mut ws, ids) = aligning(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (corner, away) = (DVec3::new(-5.0, -5.0, 10.0), DVec3::new(20.0, -30.0, 0.0));
        let (undo, seen) = (ws.session.undo_depth(), ws.to_screen(away).unwrap());

        let end = hold(&ctx, &mut ws, corner, away);

        let drag = drag_of(&ws).expect("a point is being dragged");
        assert!(drag.at.distance(corner) < 1e-9 && drag.over.is_none(), "{drag:?}");
        assert!(ws.plane_tiles().is_empty(), "the world planes are no drop targets, so their squares stay away");
        assert!(ws.to_screen(away).unwrap().distance(seen) < 1e-3, "the view stays as it was");
        frame(&ctx, &mut ws, vec![button(end, false)]);
        assert_eq!(ws.session.undo_depth(), undo, "no step");
        assert!(
            matches!(&ws.tool, Tool::Align { items, chosen: true, to: None, drag: None, .. } if *items == [ids[0]]),
            "{:?}",
            ws.tool.hint()
        );
    }

    #[test]
    fn escape_during_a_drag_ends_the_drag_and_the_next_one_the_tool() {
        let (ctx, mut ws, ids) = aligning(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let undo = ws.session.undo_depth();
        let end = hold(&ctx, &mut ws, DVec3::new(0.0, 0.0, 10.0), DVec3::new(42.5, 2.5, 10.0));
        assert!(drag_of(&ws).is_some_and(|d| d.over.is_some()));
        let mark = DVec3::new(20.0, -30.0, 0.0);
        let seen = ws.to_screen(mark).unwrap();

        ws.escape();

        assert!(matches!(&ws.tool, Tool::Align { items, chosen: true, drag: None, .. } if *items == [ids[0]]), "{:?}", ws.tool.hint());
        // The button is still down: moving on doesn't turn the view, and letting go over the target does nothing.
        for i in 1..=8 {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(end + egui::vec2(-10.0 * i as f32, -5.0 * i as f32))]);
        }
        assert!(ws.to_screen(mark).unwrap().distance(seen) < 1e-3, "the view stays as it was");
        frame(&ctx, &mut ws, vec![Event::PointerMoved(end)]);
        frame(&ctx, &mut ws, vec![button(end, false)]);
        assert!(ws.to_screen(mark).unwrap().distance(seen) < 1e-3, "and on letting go");
        assert_eq!(ws.session.undo_depth(), undo, "no step");
        // The next drag on empty space is the view's again.
        let (from, to) = (egui::pos2(600.0, 700.0), egui::pos2(680.0, 660.0));
        frame(&ctx, &mut ws, vec![Event::PointerMoved(from)]);
        frame(&ctx, &mut ws, vec![button(from, true)]);
        frame(&ctx, &mut ws, vec![Event::PointerMoved(to)]);
        frame(&ctx, &mut ws, vec![button(to, false)]);
        assert!(ws.to_screen(mark).unwrap().distance(seen) > 5.0, "a new drag turns the view");
        assert!(matches!(&ws.tool, Tool::Align { drag: None, .. }), "{:?}", ws.tool.hint());
        ws.escape();
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool.hint());
    }

    #[test]
    fn a_second_escape_in_the_same_hold_leaves_the_view_alone_too() {
        let (ctx, mut ws, _) = aligning(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        // A finger: its drag on nothing turns the view with no tool running too.
        ws.touch_drag = true;
        let end = hold(&ctx, &mut ws, DVec3::new(0.0, 0.0, 10.0), DVec3::new(42.5, 2.5, 10.0));
        assert!(drag_of(&ws).is_some());
        let mark = DVec3::new(20.0, -30.0, 0.0);
        let seen = ws.to_screen(mark).unwrap();
        ws.escape();
        ws.escape();
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool.hint());
        for i in 1..=8 {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(end + egui::vec2(-10.0 * i as f32, -5.0 * i as f32))]);
        }
        assert!(ws.to_screen(mark).unwrap().distance(seen) < 1e-3, "the view stays as it was");
        // Lifted and put down again, the finger turns the view.
        frame(&ctx, &mut ws, vec![button(end, false)]);
        let (from, to) = (egui::pos2(600.0, 700.0), egui::pos2(680.0, 660.0));
        frame(&ctx, &mut ws, vec![Event::PointerMoved(from)]);
        frame(&ctx, &mut ws, vec![button(from, true)]);
        frame(&ctx, &mut ws, vec![Event::PointerMoved(to)]);
        frame(&ctx, &mut ws, vec![button(to, false)]);
        assert!(ws.to_screen(mark).unwrap().distance(seen) > 5.0, "a new drag turns the view");
    }

    #[test]
    fn the_face_under_the_pointer_and_the_drop_target_are_lit() {
        let (ctx, mut ws, ids) = aligning(&[[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let (top, target) = (face(&ws, a, DVec3::Z), face(&ws, b, DVec3::Z));
        let over = |ws: &Workspace, p: DVec3| vec![Event::PointerMoved(ws.to_screen(p).unwrap())];
        assert!(ws.align_lit_faces().is_empty());

        // (The first move after the tool starts only says where the pointer is.)
        for p in [DVec3::new(-2.5, -2.5, 10.0), DVec3::new(2.5, 2.5, 10.0)] {
            let events = over(&ws, p);
            frame(&ctx, &mut ws, events);
        }
        assert_eq!(ws.align_lit_faces(), [(a, top)], "a flat face of the chosen body, before it is picked");
        assert_eq!(ws.scene_hover(), None, "lit as Align's face, not as what a click would select");
        let events = over(&ws, DVec3::new(22.5, 2.5, 10.0));
        frame(&ctx, &mut ws, events);
        assert!(ws.align_lit_faces().is_empty(), "not a body that isn't being aligned");
        assert_eq!(ws.scene_hover(), Some(Pick::Face { body: b, face: target }));

        hold(&ctx, &mut ws, DVec3::new(0.0, 0.0, 10.0), DVec3::new(22.5, 2.5, 10.0));
        assert_eq!(ws.align_lit_faces(), [(a, top), (b, target)], "the grabbed face and the one the point would land on");
        assert_eq!(ws.scene_hover(), None, "nothing else lights up during the drag");
    }

    #[test]
    fn the_edge_a_dragged_edge_point_would_land_on_shows_picked() {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (a, b) = (ids[0], ids[1]);
        let (ea, start, _) = edge(&ws, a, DVec3::new(5.0, 5.0, 0.0), DVec3::new(5.0, 5.0, 10.0));
        let (eb, ..) = edge(&ws, b, DVec3::new(35.0, -5.0, 10.0), DVec3::new(45.0, -5.0, 10.0));
        let over = Some(AlignDrop { body: b, index: eb, at: DVec3::new(43.0, -5.0, 10.0), snapped: false });
        dragging(&mut ws, &[a], AlignDrag { from: (a, ea), edge: true, at: start, over });

        assert!(ws.scene_selection().contains(&Pick::Edge { body: b, edge: eb }), "{:?}", ws.scene_selection());
        assert!(ws.align_lit_faces().is_empty(), "an edge drag lights no face");
    }

    #[test]
    fn the_points_of_two_faces_are_kept_at_once() {
        let (ws, ids) = cubes(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]]);
        let (grabbed, target) = ((ids[0], face(&ws, ids[0], DVec3::Z)), (ids[1], face(&ws, ids[1], DVec3::Z)));
        let ask = |f: (ItemId, u32)| ws.align_face_dots(f.0, f.1).unwrap();
        let (first, second) = (ask(grabbed), ask(target));

        // As in every frame of a drag: the grabbed face, then the one under the cursor.
        for _ in 0..3 {
            assert!(Arc::ptr_eq(&ask(grabbed), &first) && Arc::ptr_eq(&ask(target), &second), "found again, not worked out again");
        }
    }

    /// A 10 × 10 × 10 box on the origin going round Z, its tool picking the center.
    fn picking_center() -> (egui::Context, Workspace) {
        let (mut ws, ids) = cubes(&[[0.0, 0.0, 0.0]]);
        ws.session.selection = vec![Pick::Body { body: ids[0] }];
        let mut t = crate::workspace::tools::CircularPatternTool::from_selection(&ws.session).unwrap();
        assert!(t.set_about(&ws.session, crate::workspace::tools::CircularAxis::Free(DVec3::new(30.0, 0.0, 0.0), DVec3::Z)));
        t.picking_center = true;
        ws.tool = Tool::CircularPattern(t);
        (egui::Context::default(), ws)
    }

    #[test]
    fn a_click_on_a_faces_point_moves_the_center_and_keeps_the_direction() {
        let (ctx, mut ws) = picking_center();
        let corner = DVec3::new(5.0, 5.0, 10.0);
        let at = ws.to_screen(corner).unwrap();
        // (The first move only says where the pointer is.)
        for _ in 0..2 {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
        }
        assert!(ws.center_dot_under(at).is_some_and(|p| p.distance(corner) < 1e-9), "the corner is the hot point");
        frame(&ctx, &mut ws, vec![button(at, true)]);
        frame(&ctx, &mut ws, vec![button(at, false)]);
        let Tool::CircularPattern(t) = &ws.tool else { panic!() };
        assert!(t.pivot.distance(corner) < 1e-9 && t.turn.unwrap().0 == DVec3::Z && t.picking_center, "{:?}", t.pivot);
        // Between the points: nothing to take.
        let off = ws.to_screen(DVec3::new(2.5, 1.0, 10.0)).unwrap();
        frame(&ctx, &mut ws, vec![Event::PointerMoved(off)]);
        assert!(!ws.pick_center_at(off));
        let Tool::CircularPattern(t) = &ws.tool else { panic!() };
        assert!(t.pivot.distance(corner) < 1e-9);
    }

    #[test]
    fn a_faces_points_show_only_while_the_center_is_picked() {
        let (ctx, mut ws) = picking_center();
        let at = ws.to_screen(DVec3::new(0.0, 0.0, 10.0)).unwrap();
        for _ in 0..2 {
            frame(&ctx, &mut ws, vec![Event::PointerMoved(at)]);
        }
        assert!(ws.center_face_under(at).is_some() && ws.center_dot_under(at).is_some(), "the face's own center");
        assert!(ws.align_hover.is_some(), "the face whose points are painted");
        if let Tool::CircularPattern(t) = &mut ws.tool {
            t.picking_center = false;
        }
        assert!(ws.center_face_under(at).is_none() && !ws.pick_center_at(at));
    }

    /// An opened step's Center being picked: a click off every point changes nothing and the step stays open, a
    /// click on a point of the patterned box moves the center there.
    #[test]
    fn clicks_while_an_opened_steps_center_is_picked_only_take_points() {
        let (mut ws, ids) = cubes(&[[25.0, 0.0, 0.0]]);
        let ring = json!({"items": [ids[0].0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4});
        ws.session.execute("pattern_circular", &ring).unwrap();
        ws.session.selection.clear();
        let step = ws.session.all_steps().len() - 1;
        ws.open_history_step(step);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        crate::workspace::step_card::toggle_center_picking(&mut ws);
        let click = |ws: &mut Workspace, p: DVec3| {
            let at = ws.to_screen(p).unwrap();
            for events in [vec![Event::PointerMoved(at)], vec![Event::PointerMoved(at)], vec![button(at, true)], vec![button(at, false)]] {
                frame(&ctx, ws, events);
            }
            frame(&ctx, ws, Vec::new());
        };
        let state = |ws: &Workspace| match &ws.tool {
            Tool::CircularPattern(t) => (ws.history.open, t.picking_center, (t.pivot * 1e6).round() / 1e6),
            other => panic!("the step's tool is gone: {:?}", other.hint()),
        };
        assert_eq!(state(&ws), (Some(step), true, DVec3::ZERO));
        // The ground beside the model, then the middle of a side of the box (no point there).
        for off in [DVec3::new(0.0, -40.0, 0.0), DVec3::new(25.0, -5.0, 3.0)] {
            click(&mut ws, off);
            assert_eq!(state(&ws), (Some(step), true, DVec3::ZERO), "{off}");
        }
        click(&mut ws, DVec3::new(25.0, 0.0, 10.0));
        assert_eq!(state(&ws), (Some(step), true, DVec3::new(25.0, 0.0, 10.0)), "the top face's center");
    }

    /// An opened Linear step of faces, History hidden: a click on another face of the body picks nothing in; its
    /// faces change only through the card's Faces row.
    #[test]
    fn a_click_on_an_opened_linear_faces_step_keeps_its_faces() {
        let (mut ws, _) = cubes(&[]);
        ws.session.execute("primitive", &json!({"kind": "box", "length": 60, "width": 20, "height": 10})).unwrap();
        ws.session.execute("primitive", &json!({"kind": "box", "at": [-20, 0, 10], "length": 2, "width": 10, "height": 3})).unwrap();
        let (a, b) = (ws.session.doc.bodies[0].id.0, ws.session.doc.bodies[1].id.0);
        ws.session.execute("union", &json!({"target": a, "tools": [b]})).unwrap();
        let body = ws.session.doc.bodies[0].id;
        let v = ws.session.execute("inspect", &json!({})).unwrap().value;
        let rib: Vec<u32> = v["bodies"][0]["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["center"][2].as_f64().is_some_and(|z| z > 10.5))
            .map(|f| f["face"].as_u64().unwrap() as u32)
            .collect();
        ws.session.execute("pattern", &json!({"body": body.0, "faces": rib, "direction": [1, 0, 0], "spacing": 10, "count": 2})).unwrap();
        ws.session.selection.clear();
        let step = ws.session.all_steps().len() - 1;
        ws.open_history_step(step);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.faces.as_ref().is_some_and(|f| f.1 == rib)), "{:?}", ws.tool.hint());
        // History hidden: the click reaches the step's tool instead of closing the step.
        ws.show_history = false;
        let at = ws.to_screen(DVec3::new(20.0, 0.0, 10.0)).unwrap();
        ws.click_at(at, false);
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.faces.as_ref().is_some_and(|f| f.1 == rib)), "{:?}", ws.tool.hint());
        let params = &ws.session.all_steps()[step].entries[0].params;
        assert_eq!(params["faces"], json!(rib), "{params}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod circular_axis_click_tests {
    use super::*;
    use std::sync::Arc;

    /// A Ø40 × 30 cylinder with a rib on its +X side, Pattern - Circular started on the rib's faces: (workspace,
    /// body, a point on the cylinder's round side facing the camera).
    fn faces_pattern() -> (Workspace, shapecraft_doc::ItemId, DVec3) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Rib");
        s.execute("primitive", &json!({"kind": "cylinder", "diameter": 40, "height": 30})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [20.5, 0, 5], "length": 3, "width": 2, "height": 20})).unwrap();
        let (a, b) = (s.doc.bodies[0].id.0, s.doc.bodies[1].id.0);
        s.execute("union", &json!({"target": a, "tools": [b]})).unwrap();
        let body = s.doc.bodies[0].id;
        let v = s.execute("inspect", &json!({})).unwrap().value;
        s.selection = v["bodies"][0]["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["center"][0].as_f64().is_some_and(|x| x > 19.0))
            .map(|f| Pick::Face { body, face: f["face"].as_u64().unwrap() as u32 })
            .collect();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws.start_tool(ToolKind::CircularPattern);
        // On the side toward the camera, turned away from the rib.
        let eye = ws.camera_eye();
        let toward = DVec3::new(eye.x, eye.y, 0.0).normalize();
        let side = glam::DQuat::from_rotation_z(-0.6) * toward * 20.0 + DVec3::new(0.0, 0.0, 15.0);
        (ws, body, side)
    }

    #[test]
    fn a_face_click_in_faces_mode_adds_or_removes_that_face() {
        let (mut ws, body, side) = faces_pattern();
        let c = ws.to_screen(side).unwrap();
        let Some((Pick::Face { body: b, face }, _)) = ws.pick_at(c) else { panic!("no face under the point") };
        assert_eq!(b, body);
        let faces = |ws: &Workspace| match &ws.tool {
            Tool::CircularPattern(t) => t.faces.clone().map(|(_, f)| f).unwrap_or_default(),
            other => panic!("{other:?}"),
        };
        let before = faces(&ws);
        ws.click_at(c, false);
        let after = faces(&ws);
        assert_eq!(after.len(), before.len() + 1);
        assert!(after.contains(&face));
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.about.is_none() && t.items.is_empty()));
        assert_eq!(ws.session.selection.len(), after.len());
        ws.click_at(c, false);
        assert_eq!(faces(&ws), before);
    }

    /// Once an arrow is pulled, a click on the only face picked leaves it.
    #[test]
    fn the_last_face_of_a_pulled_faces_pattern_stays() {
        let (mut ws, body, side) = faces_pattern();
        let c = ws.to_screen(side).unwrap();
        let Some((Pick::Face { face, .. }, _)) = ws.pick_at(c) else { panic!("no face under the point") };
        ws.session.selection = vec![Pick::Face { body, face }];
        ws.start_tool(ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.set_axis(DVec3::Z, DVec3::X);
        ws.click_at(c, false);
        assert!(matches!(&ws.tool, Tool::CircularPattern(t) if t.faces == Some((body, vec![face]))), "{:?}", ws.tool);
    }

    #[test]
    fn the_dot_of_a_faces_pattern_snaps_to_the_origin_and_a_face_center() {
        let (ws, _, _) = faces_pattern();
        let near_origin = ws.to_screen(DVec3::ZERO).unwrap() + egui::vec2(5.0, 3.0);
        // Behind the wall here: the bottom circle's center, which is the origin.
        let (at, snapped) = ws.center_target(near_origin).unwrap();
        assert!(snapped && at.length() < 1e-6, "{at:?} {snapped}");
        let top = DVec3::new(0.0, 0.0, 30.0);
        let (at, snapped) = ws.center_target(ws.to_screen(top).unwrap() + egui::vec2(6.0, 4.0)).unwrap();
        assert!(snapped && at.distance(top) < 1e-6, "{at:?} {snapped}");
    }

    #[test]
    fn from_above_the_dot_lands_on_the_top_face_center_not_the_origin_below_it() {
        let (mut ws, _, _) = faces_pattern();
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Top, DVec3::ZERO, 120.0);
        let top = DVec3::new(0.0, 0.0, 30.0);
        let (at, snapped) = ws.center_target(ws.to_screen(top).unwrap() + egui::vec2(4.0, 3.0)).unwrap();
        assert!(snapped && at.distance(top) < 1e-6, "{at:?} {snapped}");
    }

    /// A 4 × 4 block at +X with Pattern - Circular pulled about Z through the origin, four copies round the
    /// circle; `post` puts a 20 × 20 post at +Y, where the first copy lands.
    fn block_pattern(post: bool) -> Workspace {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Block");
        s.execute("primitive", &json!({"kind": "box", "at": [30, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
        let block = s.doc.bodies[0].id;
        if post {
            s.execute("primitive", &json!({"kind": "box", "at": [0, 20, 0], "length": 20, "width": 20, "height": 10})).unwrap();
        }
        s.selection = vec![Pick::Body { body: block }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws.start_tool(ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.pivot = DVec3::ZERO;
        t.set_axis(DVec3::Z, DVec3::X);
        (t.angle, t.count) = (360.0, 4);
        ws
    }

    /// While the tool runs, Subtract and Intersect show their result with the copies drawn over it see-through in
    /// one colour (red for what is taken away); Intersect also keeps the bodies it works on, whole and see-through,
    /// around the pieces left. New Body and Union show the result alone.
    #[test]
    fn a_running_subtract_or_intersect_pattern_shows_its_result_under_see_through_copies() {
        use shapecraft_render::Overlay;
        let fills = |ws: &Workspace| -> Vec<shapecraft_render::Rgba> {
            ws.overlays().iter().filter_map(|o| if let Overlay::Fill { color, .. } = o { Some(*color) } else { None }).collect()
        };
        let mut seen = Vec::new();
        for result in ["new", "union", "subtract", "intersect"] {
            let mut ws = block_pattern(true);
            let post = ws.session.doc.bodies[1].id;
            let whole = ws.session.doc.bodies[1].mesh.positions.len();
            let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
            t.result = result;
            ws.update_preview();
            assert!(ws.has_live_preview(), "{result}");
            let shown = ws.shown_doc().body(post).map(|b| b.mesh.positions.len());
            let piece = ws.shown_doc().body(post).and_then(|b| b.mesh.bounds()).map(|(lo, hi)| hi[0] - lo[0]);
            let tints = ws.split_tints();
            let tint = tints.iter().find(|(id, _)| *id == post).map(|(_, c)| c.3);
            let was = Workspace::before_id(post);
            let ghost = ws.shown_doc().body(was).map(|b| b.mesh.positions.len());
            let ghost_tint = tints.iter().find(|(id, _)| *id == was).map(|(_, c)| c.3);
            let fills = fills(&ws);
            match result {
                "new" => assert!(shown == Some(whole) && fills.is_empty() && tint.is_none(), "{result}"),
                "union" => assert!(shown != Some(whole) && fills.is_empty() && tint.is_none(), "{result}"),
                _ => {
                    assert_eq!(fills.len(), 3, "{result}: one per copy");
                    assert!(fills[0].3 <= 45, "{result}: see-through, {:?}", fills[0]);
                    if result == "intersect" {
                        assert_eq!(ghost, Some(whole), "the post whole around its piece");
                        assert!(piece.is_some_and(|w| w < 5.0), "the piece left is the block's width: {piece:?}");
                        assert!(ghost_tint.is_some_and(|a| a < 100) && tint.is_some(), "{ghost_tint:?} {tint:?}");
                    } else {
                        assert_ne!(shown, Some(whole), "the cut shows");
                        assert!(ghost.is_none() && tint.is_none(), "{ghost:?} {tint:?}");
                    }
                    seen.push(fills[0]);
                }
            }
        }
        assert!(seen[0].0 > 180 && seen[0].1 < 60 && seen[0].2 < 60, "subtract is red: {:?}", seen[0]);
        assert_ne!(seen[0], seen[1]);
    }

    /// A body too heavy to draw every copy of: each see-through copy is its box, 12 triangles.
    #[test]
    fn a_heavy_patterns_see_through_copies_are_boxes() {
        use shapecraft_render::Overlay;
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Heavy");
        s.execute("primitive", &json!({"kind": "sphere", "at": [30, 0, 0], "diameter": 4})).unwrap();
        let ball = s.doc.bodies[0].id;
        assert!(s.doc.bodies[0].mesh.indices.len() / 3 * 499 > 200_000, "{} triangles", s.doc.bodies[0].mesh.indices.len() / 3);
        s.selection = vec![Pick::Body { body: ball }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.pivot = DVec3::ZERO;
        t.set_axis(DVec3::Z, DVec3::X);
        (t.angle, t.count, t.result) = (360.0, 500, "subtract");
        let fills: Vec<usize> =
            ws.overlays().iter().filter_map(|o| if let Overlay::Fill { tris, .. } = o { Some(tris.len()) } else { None }).collect();
        assert_eq!(fills, vec![12; 499]);
    }

    /// A 4 × 4 block at the origin with Pattern - Linear pulled 10 mm along X, one copy (x 8..12); `post` puts a
    /// 20 × 20 post at x 10..30, which the copy reaches halfway.
    fn lane_pattern(post: bool) -> Workspace {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Lane");
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
        let block = s.doc.bodies[0].id;
        if post {
            s.execute("primitive", &json!({"kind": "box", "at": [20, 0, 0], "length": 20, "width": 20, "height": 10})).unwrap();
        }
        s.selection = vec![Pick::Body { body: block }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.view_rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws.start_tool(ToolKind::Pattern);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.dirs[0].distance, t.dirs[0].count) = (10.0, 2);
        ws
    }

    /// As for Pattern - Circular: Subtract and Intersect show their result under the copy drawn see-through, red for
    /// what is taken away; Intersect keeps the post whole and see-through around the piece left.
    #[test]
    fn a_running_linear_subtract_or_intersect_shows_its_result_under_see_through_copies() {
        use shapecraft_render::Overlay;
        let fills = |ws: &Workspace| -> Vec<shapecraft_render::Rgba> {
            ws.overlays().iter().filter_map(|o| if let Overlay::Fill { color, .. } = o { Some(*color) } else { None }).collect()
        };
        let mut seen = Vec::new();
        for result in ["new", "union", "subtract", "intersect"] {
            let mut ws = lane_pattern(true);
            let post = ws.session.doc.bodies[1].id;
            let whole = ws.session.doc.bodies[1].mesh.positions.len();
            let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
            t.result = result;
            ws.update_preview();
            assert!(ws.has_live_preview(), "{result}");
            let shown = ws.shown_doc().body(post).map(|b| b.mesh.positions.len());
            let piece = ws.shown_doc().body(post).and_then(|b| b.mesh.bounds()).map(|(lo, hi)| hi[0] - lo[0]);
            let tints = ws.split_tints();
            let tint = tints.iter().find(|(id, _)| *id == post).map(|(_, c)| c.3);
            let was = Workspace::before_id(post);
            let ghost = ws.shown_doc().body(was).map(|b| b.mesh.positions.len());
            let ghost_tint = tints.iter().find(|(id, _)| *id == was).map(|(_, c)| c.3);
            let fills = fills(&ws);
            match result {
                "new" => assert!(shown == Some(whole) && fills.is_empty() && tint.is_none(), "{result}"),
                "union" => assert!(shown != Some(whole) && fills.is_empty() && tint.is_none(), "{result}"),
                _ => {
                    assert_eq!(fills.len(), 1, "{result}: one per copy");
                    assert!(fills[0].3 <= 45, "{result}: see-through, {:?}", fills[0]);
                    if result == "intersect" {
                        assert_eq!(ghost, Some(whole), "the post whole around its piece");
                        assert!(piece.is_some_and(|w| w < 5.0), "the piece left is narrow: {piece:?}");
                        assert!(ghost_tint.is_some_and(|a| a < 100) && tint.is_some(), "{ghost_tint:?} {tint:?}");
                    } else {
                        assert_ne!(shown, Some(whole), "the cut shows");
                        assert!(ghost.is_none() && tint.is_none(), "{ghost:?} {tint:?}");
                    }
                    seen.push(fills[0]);
                }
            }
        }
        assert!(seen[0].0 > 180 && seen[0].1 < 60 && seen[0].2 < 60, "subtract is red: {:?}", seen[0]);
        assert_ne!(seen[0], seen[1]);
    }

    /// A body too heavy to draw every copy of: each see-through copy is its box, 12 triangles.
    #[test]
    fn a_heavy_linear_patterns_see_through_copies_are_boxes() {
        use shapecraft_render::Overlay;
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Heavy");
        s.execute("primitive", &json!({"kind": "sphere", "at": [0, 0, 0], "diameter": 4})).unwrap();
        let ball = s.doc.bodies[0].id;
        s.selection = vec![Pick::Body { body: ball }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(ToolKind::Pattern);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.dirs[0].distance, t.dirs[0].count, t.result) = (10.0, 500, "subtract");
        let fills: Vec<usize> =
            ws.overlays().iter().filter_map(|o| if let Overlay::Fill { tris, .. } = o { Some(tris.len()) } else { None }).collect();
        assert_eq!(fills, vec![12; 499]);
    }

    /// Result shows once a copy reaches another body, or once a Result other than New Body is chosen; never for curves.
    #[test]
    fn a_linear_patterns_result_badge_shows_once_a_copy_reaches_a_body() {
        let result = |ws: &Workspace| ws.badges().iter().any(|(b, _)| *b == crate::workspace::badges::Badge::Result);
        assert!(!result(&lane_pattern(false)), "nothing reached");
        assert!(result(&lane_pattern(true)), "the post is reached");
        let mut ws = lane_pattern(false);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.result = "union";
        assert!(result(&ws), "a Result chosen stays on show");
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Curve");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [10, 10], "radius": 3})).unwrap();
        let sketch = s.doc.sketches[0].id;
        s.selection = vec![Pick::SketchEntity { sketch, entity: 0 }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(ToolKind::Pattern);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dirs[0].distance = 20.0;
        assert!(!result(&ws), "curves have no Result");
    }

    /// A Union pattern's History step, open: the patterned block in the step's green, the copies much fainter.
    #[test]
    fn a_union_patterns_copies_are_drawn_faint() {
        use shapecraft_render::Overlay;
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Ring");
        s.execute("primitive", &json!({"kind": "box", "at": [30, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
        let block = s.doc.bodies[0].id;
        s.execute("primitive", &json!({"kind": "box", "at": [0, 20, 0], "length": 20, "width": 20, "height": 10})).unwrap();
        let p = json!({"items": [block.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4, "result": "union"});
        s.execute("pattern_circular", &p).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.show_history = true;
        ws.history.open = Some(step);
        ws.refresh_step_look(&egui::Context::default());
        let fills: Vec<(usize, u8)> = ws
            .overlays()
            .iter()
            .filter_map(|o| if let Overlay::Fill { tris, color } = o { Some((tris.len(), color.3)) } else { None })
            .filter(|(n, _)| *n > 0)
            .collect();
        // The block's 12 triangles in the step's green, the three copies' 36 fainter.
        let alpha = |n: usize| fills.iter().find(|(m, _)| *m == n).map(|(_, a)| *a);
        assert!(alpha(36).zip(alpha(12)).is_some_and(|(faint, green)| faint < green), "{fills:?}");
    }

    /// A value typed for the angle or the quantity goes into the value field, over the pills.
    #[test]
    fn a_value_typed_on_the_circular_guide_opens_the_value_field() {
        let frame = |ctx: &egui::Context, ws: &mut Workspace| {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 900.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        for count_field in [false, true] {
            let (mut ws, ctx) = (block_pattern(false), egui::Context::default());
            for _ in 0..3 {
                frame(&ctx, &mut ws);
            }
            assert!(crate::workspace::viewport::paint::field_rect(&ctx).is_none());
            let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
            t.count_field = count_field;
            ws.numeric = Some("7".into());
            frame(&ctx, &mut ws);
            assert!(crate::workspace::viewport::paint::field_rect(&ctx).is_some(), "count field: {count_field}");
        }
    }

    /// The copies are new bodies unless they reach another body: only then is there a Result to choose, and one
    /// chosen stays on show.
    #[test]
    fn the_result_badge_shows_when_a_copy_reaches_another_body() {
        use crate::workspace::badges::Badge;
        let has = |ws: &Workspace| ws.badges().iter().any(|(b, _)| *b == Badge::Result);
        assert!(has(&block_pattern(true)));
        let mut alone = block_pattern(false);
        assert!(!has(&alone));
        let Tool::CircularPattern(t) = &mut alone.tool else { panic!("{:?}", alone.tool) };
        t.result = "union";
        assert!(has(&alone));
        // A quarter turn the other way lands the one copy away from the post.
        let mut away = block_pattern(true);
        let Tool::CircularPattern(t) = &mut away.tool else { panic!("{:?}", away.tool) };
        (t.angle, t.count) = (-90.0, 2);
        assert!(!has(&away));
    }

    /// Once pulled, the one arrow left is about 30 px from end to end seen square on.
    #[test]
    fn the_pulled_turning_arrow_is_long_enough_to_see() {
        let (mut ws, _, _) = faces_pattern();
        ws.camera = shapecraft_render::Camera::standard(shapecraft_render::StandardView::Top, DVec3::ZERO, 120.0);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.set_axis(DVec3::Z, DVec3::X);
        let t = t.clone();
        let shapes = ws.circular_shapes(&t);
        let pts = &shapes[0].1;
        let length = (pts[pts.len() - 1] - pts[0]).length();
        assert!((27.0..=32.0).contains(&length), "{length}");
    }

    #[test]
    fn a_faces_pattern_offers_all_three_turning_arrows() {
        let (ws, _, _) = faces_pattern();
        let Tool::CircularPattern(t) = &ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.faces.is_some() && t.turn.is_none());
        assert_eq!(ws.circular_shapes(t).len(), 3);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod linear_pattern_canvas_tests {
    use std::sync::Arc;

    use egui::{Event, Pos2, Rect};
    use glam::DVec3;
    use serde_json::json;
    use shapecraft_doc::Pick;

    use crate::workspace::tools::{LinearDir, PatternTool, Tool};
    use crate::workspace::viewport::paint::pattern_pills;
    use crate::workspace::{ToolKind, Workspace};

    fn frame(ctx: &egui::Context, ws: &mut Workspace, events: Vec<Event>) {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    fn press(ctx: &egui::Context, ws: &mut Workspace, at: Pos2) {
        frame(ctx, ws, vec![Event::PointerMoved(at)]);
        frame(ctx, ws, vec![button(at, true)]);
        frame(ctx, ws, vec![button(at, false)]);
        frame(ctx, ws, Vec::new());
    }

    fn drag(ctx: &egui::Context, ws: &mut Workspace, from: Pos2, to: Pos2) {
        frame(ctx, ws, vec![Event::PointerMoved(from)]);
        frame(ctx, ws, vec![button(from, true)]);
        for k in 1..=8 {
            frame(ctx, ws, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
        }
        frame(ctx, ws, vec![button(to, false)]);
        frame(ctx, ws, Vec::new());
    }

    fn tool(ws: &mut Workspace) -> &mut PatternTool {
        match &mut ws.tool {
            Tool::Pattern(t) => t,
            other => panic!("{other:?}"),
        }
    }

    /// A 10 mm cube standing on the origin, picked and seen from above at an angle.
    fn cube() -> (Workspace, egui::Context) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Grid");
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 10, "width": 10, "height": 10})).unwrap();
        s.selection = vec![Pick::Body { body: s.doc.bodies[0].id }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        ws.anim = None;
        (ws.camera.target, ws.camera.distance) = (DVec3::new(0.0, 0.0, 5.0), 160.0);
        (ws.camera.yaw, ws.camera.pitch) = (30f64.to_radians(), 50f64.to_radians());
        (ws, ctx)
    }

    /// Pattern - Linear running on the cube.
    fn running() -> (Workspace, egui::Context) {
        let (mut ws, ctx) = cube();
        ws.start_tool(ToolKind::Pattern);
        frame(&ctx, &mut ws, Vec::new());
        (ws, ctx)
    }

    /// X pulled to 3 × 20 mm and Y to 2 × 30 mm, Y the active one; X's pills (kind, value, quantity).
    fn two_pulled() -> (Workspace, egui::Context, [Rect; 3]) {
        let (mut ws, ctx) = running();
        let t = tool(&mut ws);
        t.dirs[0] = LinearDir { distance: 20.0, count: 3, total: false };
        t.dirs[1] = LinearDir { distance: 30.0, count: 2, total: false };
        t.active = 1;
        frame(&ctx, &mut ws, Vec::new());
        let pills = pattern_pills(&ctx);
        assert!(pills[1].is_some() && pills[2].is_none(), "{pills:?}");
        (ws, ctx, pills[0].unwrap())
    }

    #[test]
    fn a_click_on_another_directions_value_pill_activates_it() {
        let (mut ws, ctx, x) = two_pulled();
        press(&ctx, &mut ws, x[1].center());
        assert_eq!((tool(&mut ws).active, tool(&mut ws).count_field), (0, false));
        assert_eq!(ws.numeric.as_deref(), Some("20"));
        assert!(ws.numeric_fresh);
    }

    #[test]
    fn a_click_on_another_directions_pill_takes_what_was_typed() {
        let (mut ws, ctx, x) = two_pulled();
        ws.numeric = Some("45".into());
        press(&ctx, &mut ws, x[1].center());
        assert_eq!((tool(&mut ws).dirs[1].distance, tool(&mut ws).active), (45.0, 0));
        assert_eq!(ws.numeric.as_deref(), Some("20"));
    }

    #[test]
    fn a_click_on_another_directions_pill_keeps_a_value_that_does_not_work() {
        let (mut ws, ctx, x) = two_pulled();
        ws.numeric = Some("4 +".into());
        press(&ctx, &mut ws, x[1].center());
        assert_eq!(ws.numeric.as_deref(), Some("4 +"));
        assert!(ws.numeric_error.is_some());
        assert_eq!((tool(&mut ws).dirs[1].distance, tool(&mut ws).active), (30.0, 1));
    }

    #[test]
    fn a_click_on_another_directions_quantity_pill_opens_its_count() {
        let (mut ws, ctx, x) = two_pulled();
        press(&ctx, &mut ws, x[2].center());
        assert_eq!((tool(&mut ws).active, tool(&mut ws).count_field), (0, true));
        assert_eq!(ws.numeric.as_deref(), Some("3"));
    }

    /// The active direction's own Distance and Quantity pills open the value field.
    #[test]
    fn a_click_on_the_active_directions_pills_opens_them() {
        let (mut ws, ctx, _) = two_pulled();
        let y = pattern_pills(&ctx)[1].unwrap();
        press(&ctx, &mut ws, y[1].center());
        assert_eq!(ws.numeric.as_deref(), Some("30"), "distance: {:?}", ws.tool.hint());
        assert_eq!((tool(&mut ws).active, tool(&mut ws).count_field), (1, false));
        ws.numeric = None;
        frame(&ctx, &mut ws, Vec::new());
        let y = pattern_pills(&ctx)[1].unwrap();
        press(&ctx, &mut ws, y[2].center());
        assert_eq!(ws.numeric.as_deref(), Some("2"), "quantity");
        assert_eq!((tool(&mut ws).active, tool(&mut ws).count_field), (1, true));
    }

    /// A direction pulled the negative way keeps its side when its value is opened and typed: the pills stay
    /// under the pointer.
    #[test]
    fn a_value_typed_for_a_negative_direction_keeps_its_side() {
        let (mut ws, ctx, _) = two_pulled();
        tool(&mut ws).dirs[1].distance = -30.0;
        frame(&ctx, &mut ws, Vec::new());
        let y = pattern_pills(&ctx)[1].unwrap();
        press(&ctx, &mut ws, y[1].center());
        assert_eq!(ws.numeric.as_deref(), Some("30"));
        let now = pattern_pills(&ctx)[1].unwrap();
        assert!(now[1].center().distance(y[1].center()) < 2.0, "the row jumped: {:?} → {:?}", y[1], now[1]);
        ws.numeric = Some("45".into());
        assert!(ws.take_pattern_value());
        assert_eq!(tool(&mut ws).dirs[1].distance, -45.0);
    }

    /// A click on the active direction's Distance or Quantity pill opens the value field over it, as Circular's do.
    #[test]
    fn a_click_on_a_pill_opens_the_value_field() {
        for i in [1, 2] {
            let (mut ws, ctx, _) = two_pulled();
            assert!(crate::workspace::viewport::paint::field_rect(&ctx).is_none());
            let y = pattern_pills(&ctx)[1].unwrap();
            press(&ctx, &mut ws, y[i].center());
            let field = crate::workspace::viewport::paint::field_rect(&ctx);
            assert!(field.is_some_and(|f| f.contains(y[i].center())), "pill {i}: {field:?} over {:?}", y[i]);
        }
    }

    #[test]
    fn a_click_on_another_directions_kind_pill_opens_its_menu() {
        let (mut ws, ctx, x) = two_pulled();
        press(&ctx, &mut ws, x[0].center());
        assert_eq!(tool(&mut ws).active, 0);
        assert!(ws.distance_menu.is_some());
    }

    /// Before any pull the active direction shows its pills, the others only their arrows.
    #[test]
    fn a_fresh_tool_shows_only_the_active_directions_pills() {
        let (_, ctx) = running();
        let pills = pattern_pills(&ctx);
        assert!(pills[0].is_some() && pills[1].is_none() && pills[2].is_none(), "{pills:?}");
    }

    /// A Subtract over two directions: a see-through copy for every cell of the grid but the original's.
    #[test]
    fn see_through_copies_fill_the_whole_grid() {
        use shapecraft_render::Overlay;
        let (mut ws, _) = running();
        let t = tool(&mut ws);
        t.dirs[0] = LinearDir { distance: 20.0, count: 2, total: false };
        t.dirs[1] = LinearDir { distance: 30.0, count: 3, total: false };
        t.result = "subtract";
        let fills = ws.overlays().iter().filter(|o| matches!(o, Overlay::Fill { .. })).count();
        assert_eq!(fills, 5);
    }

    #[test]
    fn the_dot_drags_the_gizmo_and_stays_put_after() {
        let (mut ws, ctx) = running();
        let top = DVec3::new(0.0, 0.0, 10.0);
        let pivot = tool(&mut ws).pivot;
        let (dot, to) = (ws.to_screen(pivot).unwrap(), ws.to_screen(top).unwrap());
        drag(&ctx, &mut ws, dot, to);
        let t = tool(&mut ws);
        assert!(t.pivot.distance(top) < 1e-6 && t.relocated && !t.relocating, "{t:?}");
        // A face in place of the body, then another beside it: the dot stays where it was put.
        for face in [DVec3::new(0.0, -5.0, 5.0), DVec3::new(5.0, 0.0, 5.0)] {
            let c = ws.to_screen(face).unwrap();
            ws.click_at(c, false);
            let t = tool(&mut ws);
            assert!(t.faces.is_some() && t.pivot.distance(top) < 1e-6 && t.relocated, "{t:?}");
        }
    }

    #[test]
    fn an_opened_steps_dot_does_not_drag() {
        let (mut ws, ctx) = cube();
        let body = ws.session.doc.bodies[0].id.0;
        ws.session.execute("pattern", &json!({"items": [body], "direction": [1, 0, 0], "spacing": 20, "count": 2})).unwrap();
        ws.session.selection.clear();
        ws.open_history_step(ws.session.all_steps().len() - 1);
        for _ in 0..3 {
            frame(&ctx, &mut ws, Vec::new());
        }
        ws.anim = None;
        let pivot = tool(&mut ws).pivot;
        assert!(tool(&mut ws).step.is_some());
        let (dot, to) = (ws.to_screen(pivot).unwrap(), ws.to_screen(DVec3::new(0.0, 0.0, 10.0)).unwrap());
        drag(&ctx, &mut ws, dot, to);
        let t = tool(&mut ws);
        assert!(t.pivot == pivot && !t.relocated && !t.relocating, "{t:?}");
    }

    /// X out at `distance` with Y the active one; the middle of X's arrow at rest and as drawn.
    fn x_out(distance: f64) -> (Workspace, egui::Context, Pos2, Pos2) {
        let (mut ws, ctx) = running();
        let t = tool(&mut ws);
        t.dirs[0] = LinearDir { distance, count: 3, total: false };
        t.active = 1;
        let (pivot, frame) = (t.pivot, t.frame);
        frame_(&ctx, &mut ws);
        let rest = (ws.gizmo_shapes(pivot, frame).into_iter())
            .find_map(|(h, pts)| (h == crate::workspace::tools::Handle::Arrow(0)).then(|| pts[0] + (pts[1] - pts[0]) / 2.0))
            .unwrap();
        let (dot, end) = (ws.to_screen(pivot).unwrap(), ws.to_screen(pivot + DVec3::X * distance).unwrap());
        // Pulled to the far side it points the other way from the dot.
        let toward = ws.toward_viewer(DVec3::X) * distance.signum();
        let drawn = if toward > 0.0 { rest } else { dot - (rest - dot) } + (end - dot);
        assert!(drawn.distance(rest) > 40.0, "{drawn:?} {rest:?}");
        (ws, ctx, rest, drawn)
    }

    fn frame_(ctx: &egui::Context, ws: &mut Workspace) {
        frame(ctx, ws, Vec::new());
    }

    #[test]
    fn a_pulled_arrow_is_taken_hold_of_where_it_is_drawn() {
        for distance in [20.0, -20.0] {
            let (mut ws, ctx, rest, drawn) = x_out(distance);
            let along = (drawn - rest).normalized() * 30.0;
            drag(&ctx, &mut ws, rest, rest + along);
            let t = tool(&mut ws);
            assert_eq!((t.active, t.dirs[0].distance), (1, distance), "its old spot by the dot takes no hold");
            let (mut ws, ctx, _, drawn) = x_out(distance);
            drag(&ctx, &mut ws, drawn, drawn + along);
            let t = tool(&mut ws);
            assert_eq!(t.active, 0);
            assert!(t.dirs[0].distance.abs() > distance.abs() + 1.0, "{:?}", t.dirs[0]);
            assert_eq!(t.dirs[0].distance.signum(), distance.signum());
            // A click there makes it the active one; a click on its old spot doesn't.
            let (mut ws, ctx, rest, drawn) = x_out(distance);
            press(&ctx, &mut ws, rest);
            assert_eq!(tool(&mut ws).active, 1);
            press(&ctx, &mut ws, drawn);
            assert_eq!(tool(&mut ws).active, 0);
        }
    }

    #[test]
    fn the_dot_still_drags_after_a_pull() {
        let (mut ws, ctx) = running();
        let t = tool(&mut ws);
        t.dirs[0] = LinearDir { distance: 20.0, count: 3, total: false };
        let dirs = t.dirs;
        let top = DVec3::new(0.0, 0.0, 10.0);
        let pivot = tool(&mut ws).pivot;
        let (dot, to) = (ws.to_screen(pivot).unwrap(), ws.to_screen(top).unwrap());
        drag(&ctx, &mut ws, dot, to);
        let t = tool(&mut ws);
        assert!(t.pivot.distance(top) < 1e-6 && t.relocated, "{t:?}");
        assert_eq!(t.dirs, dirs);
    }
}
