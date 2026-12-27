//! The 3D viewport: our renderer's texture, navigation, picking, and what tools draw on top.
//!
//! `Workspace::viewport` here draws the view each frame and hands input to the submodules:
//! - `gpu`: the renderer and its textures, screenshots and captures.
//! - `scene`: what the renderer draws besides the model (overlays, tinted bodies).
//! - `navigate`: orbit, pan and zoom, and what the pointer hovers.
//! - `clicks`: clicks, double-clicks and sketch drawing drags.
//! - `body_mirror`: what a click picks for 3D Mirror.
//! - `circular`: Circular Pattern's turning arrows, dot and pills.
//! - `gizmo`: the Move, Scale and Rotate Around Axis gizmos.
//! - `handles`: the other tools' drag handles (arrows, draft, section, pattern, edge plane).
//! - `in_place`: Text and Sketch Fillet, which work in the view, and the bottom Cancel / Done buttons.
//! - `annotations`: labels, handles and value boxes drawn in screen space over the view.
//! - `dim_lock`: the hover lock that removes one kept dimension.
//! - `label_drag`: dragging a dimension's value out of the way.
//! - `dimensions`: sketch dimensions: which there are, where they sit, and applying typed ones.
//! - `paint`: small painter helpers (dimension lines, pills, value boxes, arrows).
//! - `snap`: where the pointer lands on a sketch plane or the model, with snapping.
//! - `picking`: what is under the pointer: sketch points, plane tiles, model picks.
//! - `value_text`: the open value field's caret, selection and clicks.
//! - `align_drag`: the snap points of a face or a straight edge, for Align by dragging.
//! - `align_snap`: sides and centers lining up while an aligned piece is slid by its handles.

pub(in crate::workspace) mod align_drag;
pub(in crate::workspace) mod align_snap;
mod annotations;
mod body_mirror;
mod circular;
mod clicks;
mod curve_drag;
pub(crate) mod detail;
mod dim_lock;
mod dimension_plane;
mod dimensions;
mod gizmo;
mod gpu;
mod handle_look;
mod handles;
#[cfg(test)]
mod in_app;
mod in_place;
mod label_drag;
#[cfg(test)]
mod moving_more_labels;
mod navigate;
pub(in crate::workspace) mod paint;
mod pattern_copies;
mod pen_arc;
mod picking;
mod presses;
mod scene;
pub(in crate::workspace) use scene::UNDO_FLASH_S;
pub(in crate::workspace) mod snap;
mod thread_overlay;
mod value_text;
pub(in crate::workspace) use value_text::Caret;

use egui::{Align2, Color32, Pos2, Rect, Sense, Ui, pos2, vec2};
use glam::{DVec2, DVec3};
use shapecraft_doc::{Pick, SketchPlane};
use shapecraft_render::{PlaneTile, Rgba, SceneColors, SceneInput};

use self::snap::to_d;
use super::Workspace;
use super::step_card::carded_step;
use super::tools::Tool;
use crate::theme::{self, Tokens, radius};

pub(in crate::workspace) use clicks::PenStroke;
pub(in crate::workspace) use curve_drag::CurveDrag;
pub(in crate::workspace) use dim_lock::DimLock;
pub(in crate::workspace) use dimensions::{DimEdit, DimKind, format_degrees};
pub use gpu::ViewportGpu;
pub(in crate::workspace) use label_drag::{LabelDrag, ShapeSpot};
/// A key point of what lies on a sketch plane: where (in the plane), its snap name, and whether it's a corner.
pub(crate) type PlanePoint = (glam::DVec2, &'static str, bool);
/// Curves of other sketches on a plane, and whether each lies on it, with what they were found for.
pub(crate) type KeptCurves = std::cell::RefCell<Option<(u64, std::sync::Arc<Vec<(shapecraft_doc::SketchEntity, bool)>>)>>;
/// Points of the bodies off a plane, with what they were found for.
pub(crate) type KeptFarPoints = std::cell::RefCell<Option<(u64, std::sync::Arc<Vec<snap::FarPoint>>)>>;
/// Edges of the bodies straight onto a plane (none for one that is no line, circle or arc there), with what they were found for.
pub(crate) type KeptFarEdges =
    std::cell::RefCell<(u64, std::collections::HashMap<(shapecraft_doc::ItemId, u32), Option<shapecraft_doc::SketchEntity>>)>;
/// What was found off the plane, and for which pointer and view.
pub(crate) type FarHere<T> = std::cell::RefCell<Option<(snap::FarView, Option<T>)>>;
pub(crate) use gpu::unmix;
pub(in crate::workspace) use paint::PILL_INK;
pub(crate) use snap::{FarEdge, FarPoint};

impl Workspace {
    pub(in crate::workspace) fn local(&self, p: Pos2) -> DVec2 {
        to_d(p) - to_d(self.view_rect.min)
    }

    /// A pen or a finger is what's being used: on a touch screen, or beside a desktop's mouse.
    pub(in crate::workspace) fn by_hand(&self) -> bool {
        crate::tablet::touch_ui() || self.pen_input || self.finger_nav
    }

    /// Fingers only move the view where the pen does the rest: on a tablet, and on a desktop with a pen. With no pen to
    /// do it, a finger's tap on a desktop's touch screen picks like a click.
    fn finger_moves_only(&self) -> bool {
        self.finger_nav && (crate::tablet::touch_ui() || crate::tablet::pen_seen())
    }

    pub(in crate::workspace) fn size(&self) -> DVec2 {
        DVec2::new(self.view_rect.width() as f64, self.view_rect.height() as f64)
    }

    /// World point → screen position (points).
    pub fn to_screen(&self, p: DVec3) -> Option<Pos2> {
        self.camera.project(p, self.size()).map(|(s, _)| self.view_rect.min + vec2(s.x as f32, s.y as f32))
    }

    /// Find Open Ends' marks: a red dot in a soft red halo on each loose end. They go once the
    /// sketch changes or isn't open any more.
    fn draw_open_ends(&mut self, ui: &mut Ui) {
        let Some((sketch, ends, rev)) = &self.open_ends else { return };
        if *rev != self.session.revision || self.session.active_sketch != Some(*sketch) {
            self.open_ends = None;
            return;
        }
        let p = ui.painter().with_clip_rect(self.view_rect);
        // A #FA6C7F dot of radius 3 in a thin dark ring, on a see-through disc of the same
        // pink out to radius 9.
        for q in ends.iter().filter_map(|w| self.to_screen(*w)) {
            p.circle_filled(q, 9.0, Color32::from_rgba_unmultiplied(0xfa, 0x6c, 0x7f, 115));
            p.circle_filled(q, 4.2, Color32::from_rgb(0x33, 0x25, 0x27));
            p.circle_filled(q, 3.2, Color32::from_rgb(0xfa, 0x6c, 0x7f));
        }
    }

    /// The picks the scene lights up. The bodies Align draws see-through are left out, so their faces keep the
    /// ghost's colour.
    pub(super) fn scene_selection(&self) -> Vec<Pick> {
        // Highlights refer to the real document's faces; drop them while showing a preview. Moving keeps whole
        // bodies (same ids), so they stay selected as they move.
        let mut picks = if let Some(a) = &self.area {
            // A box being dragged shows what it would take.
            self.area_picks(a)
        } else if matches!(self.tool, Tool::OffsetFace(_)) && self.growing_face().is_some() {
            Vec::new()
        } else if let Some((body, face)) = self.growing_face() {
            // The face it grew from stays picked on the part as it was; the new end face isn't.
            vec![Pick::Face { body: Self::before_id(body), face }]
        } else if matches!(&self.tool, Tool::Move(t) if t.dragging.is_some()) {
            // While a Move handle is held the bodies show plain, unpicked.
            Vec::new()
        } else if let Some(picked) = self.turned_shows_picked().or_else(|| self.mirror_shows_picked()) {
            picked
        } else if self.turned_from().is_some() && !self.has_live_preview() {
            Vec::new()
        } else if self.has_live_preview() {
            if matches!(self.tool, Tool::Move(_) | Tool::Scale(_) | Tool::Pattern(_) | Tool::RotateAxis(_))
                || matches!(&self.tool, Tool::CircularPattern(t) if t.dragging.is_none())
            {
                self.session.selection.iter().filter(|p| matches!(p, Pick::Body { .. } | Pick::Plane { .. })).copied().collect()
            } else if self.side_drag.is_some() || self.curve_drag.is_some() {
                // A side being pushed (or a curve dragged) keeps its place in the sketch, so it stays picked.
                self.session.selection.clone()
            } else {
                Vec::new()
            }
        } else if self.offsetting_region() || matches!(self.tool, Tool::SketchFillet { .. }) {
            Vec::new()
        } else {
            self.session.selection.clone()
        };
        if let Some(items) = self.align_bodies() {
            picks.retain(|p| !matches!(p, Pick::Body { body } if items.contains(body)));
        }
        // The edge a dragged edge point would land on shows picked, as the edge it comes from does.
        picks.extend(self.align_drop_edge());
        picks
    }

    /// What the scene lights up under the pointer.
    pub(super) fn scene_hover(&self) -> Option<Pick> {
        // (While a Section View is being placed the model under the pointer doesn't light up.)
        // Nor while a primitive is being placed: its face fills purple instead.
        if self.has_live_preview()
            || self.offsetting_region()
            || self.growing_face().is_some()
            || self.section.as_ref().is_some_and(|s| s.editing)
            || matches!(&self.tool, Tool::Primitive(t) if t.at.is_none())
        {
            None
        } else {
            // Nor what Align fills purple or is dragging a point over.
            // (While an opened turn's picks are edited, what is under the pointer is on the model from before the step:
            // the overlays light it.)
            let under = self.hover.filter(|p| p.body().is_none() || self.edited_before().is_none());
            let hover = self.menu_hover.or(under).or(self.items_hover);
            hover.filter(|p| !p.body().is_some_and(super::print::is_plate) && !self.align_shows(p))
        }
    }

    /// Draws the 3D view and handles input over it.
    pub(in crate::workspace) fn viewport(&mut self, ui: &mut Ui, render_state: Option<&egui_wgpu::RenderState>) {
        self.refresh_step_look(ui.ctx());
        self.session.keep_sketches = self.settings.keep_sketches;
        shapecraft_render::set_hide_smooth_edges(self.settings.hide_smooth_edges);
        self.confirm_seen = self.confirm.take();
        self.seen_bottom.clear();
        if let Some(t) = self.tutorial.as_deref_mut() {
            t.spots.remove("Done");
        }
        if self.confirm_seen.is_none() {
            self.confirm_click = None;
        }
        if self.drawings.is_some() {
            self.dim_lock = DimLock::default();
            super::drawings::sheet_view(self, ui);
            return;
        }
        let rect = self.view_rect;
        let resp = ui.interact(rect, ui.scope_id().with("viewport"), Sense::click_and_drag());
        // Fingers turn the view from anywhere; what picks and draws leaves a press on another control alone.
        let raw = resp;
        let resp = self.own_presses(ui, &raw);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let field = self.field_pointer(ui);
        let cursor = pointer.filter(|p| rect.contains(*p) && (resp.hovered() || field.is_some()) || resp.dragged());
        // Over the open value field the drawing stays where it was aimed, so the field it rides on doesn't slide away.
        let over_field = field.is_some() && self.cursor.is_some();
        // A finger on a touch screen only turns the view: the drawing stays aimed where the pen left it, so an
        // unfinished line or rectangle doesn't follow the finger (#14).
        let finger = self.finger_moves_only();
        // Right after a tool starts, a pointer that hasn't moved isn't aimed with (#110): a pen lifted off the menu
        // leaves its last spot behind. A move of a few points or a press ends the wait.
        let cursor = match (self.aim_hold, cursor) {
            _ if ui.input(|i| i.pointer.any_pressed() || i.pointer.any_down()) => {
                self.aim_hold = None;
                cursor
            }
            (Some(None), Some(p)) => {
                self.aim_hold = Some(Some(p));
                None
            }
            (Some(Some(was)), Some(p)) if p.distance(was) < 3.0 => None,
            (Some(_), Some(_)) => {
                self.aim_hold = None;
                cursor
            }
            (_, None) => cursor,
            (None, _) => cursor,
        };
        if !over_field && !finger {
            self.cursor = cursor;
        }
        self.viewport_hot = raw.hovered() || raw.dragged() || field.is_some();
        self.track_lock(ui, &resp);
        if self.finger_moves_only() {
            // A finger on a touch screen only moves the view, as on iPad: no picking, no hover, no
            // handles (the pen does those). A double tap zooms to the face under it.
            self.hover = None;
            self.hover_axis = None;
            self.align_hover = None;
            if raw.clicked() && !crate::tablet::pen_seen() && !self.pen_answered {
                self.pen_nudged = Some(self.now);
            }
            if raw.double_clicked()
                && let Some(c) = cursor
            {
                self.zoom_to_face(c);
            }
            self.navigate(ui, &raw);
            self.hold_aim(true);
        } else {
            self.track_hover(ui, &resp);
            self.align_hover = self.cursor.and_then(|c| self.align_face_under(c).or_else(|| self.center_face_under(c)));
            let walk_drag = self.step_walkthrough(ui, &resp);
            let clicked_light = if !walk_drag
                && resp.clicked()
                && self.light_drag.is_none()
                && matches!(self.tool, Tool::Idle)
                && self.session.active_sketch.is_none()
                && let Some(c) = resp.interact_pointer_pos()
                && let Some(lid) = super::lights_ui::hit_light_at(self, c)
            {
                let _ = self.run("select", serde_json::json!({ "picks": [Pick::Light { light: lid }] }));
                true
            } else {
                false
            };
            if !walk_drag && !clicked_light {
                self.handle_clicks(ui, &resp);
            }
            // A placed measure point picked up and moved takes the whole drag.
            if !walk_drag && !self.measure_point_drag(ui, &resp) {
                self.handle_drags(ui, &resp);
                self.area_drags(ui, &resp);
                // After the handles: a drag that just grabbed one mustn't also turn the view on its first frame.
                // (The wheel and the other buttons move the view from over the value field too.)
                let field = field.filter(|_| !ui.input(|i| i.pointer.primary_down()));
                self.navigate(ui, field.as_ref().unwrap_or(&resp));
            }
            self.hold_aim(false);
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.align_let_go = false;
        }

        let ppp = ui.ctx().pixels_per_point();
        self.ppp = ppp;
        let px = ((rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32);
        let tiles: Vec<PlaneTile> = self.plane_tiles().into_iter().map(|(_, t)| t).collect();
        self.refresh_section_caps();
        let overlays = if self.printing { self.print_overlays() } else { self.overlays() };
        let ground =
            [SketchPlane::XY, SketchPlane::YZ, SketchPlane { origin: DVec3::ZERO, x: DVec3::Z, y: DVec3::X }][self.grid_plane.min(2)];
        let ground_shows = !self.printing && !matches!(self.tool, Tool::PickPlane { .. });
        let grid = self
            .sketch_plane()
            // Choosing a plane: the hovered tile previews its grid. Otherwise an empty project shows none (s11-020),
            // while one that already has a sketch keeps the ground grid (s30-105).
            .or(match self.tool {
                Tool::PickPlane { hovered: Some(i) } => self.plane_tiles().get(i).map(|(p, _)| *p),
                Tool::PickPlane { hovered: None } if !self.session.doc.sketches.is_empty() || crate::tablet::touch_ui() => {
                    Some(SketchPlane::XY)
                }
                _ => None,
            })
            .or((self.settings.show_grid && ground_shows).then_some(ground));
        // Going into a sketch the grid fades up as the camera turns to it, and fades away leaving it.
        let (grid, grid_alpha) = match crate::motion::presence(ui.ctx(), "grid", grid, 0.3, 0.22) {
            Some((g, a)) => (Some(g), a),
            // A picked Grid Position shows at once and goes at once, as observed.
            None => ((self.grid_flashing() && ground_shows).then_some(ground), 1.0),
        };
        let shown = self.shown_doc().into_owned();
        let selection = self.scene_selection();
        let ghosts = self.boolean_ghosts();
        let defined = self.defined_elements();
        let tints = self.split_tints();
        let scene = SceneInput {
            doc: &shown,
            selection: &selection,
            hover: self.scene_hover(),
            active_sketch: self.session.active_sketch,
            plane_tiles: &tiles,
            overlays: &overlays,
            colors: {
                let mut c = SceneColors {
                    xray: self.xray_opacity,
                    ..if theme::is_light() { SceneColors::light() } else { SceneColors::default() }
                };
                for g in [&mut c.grid_minor, &mut c.grid_major] {
                    g.3 = (f32::from(g.3) * grid_alpha).round() as u8;
                }
                c
            },
            // On the printer's plate the build volume stands in for the axes.
            show_axes: (self.settings.show_axes || self.grid_flashing()) && !self.printing,
            show_edges: self.view_opts.edges,
            show_hidden_edges: self.view_opts.hidden_edges,
            show_decals: self.view_opts.decals || self.printing,
            grid,
            // Lock Grid Size: the grid keeps the locked spacing at any zoom (as observed).
            grid_step: self.grid_locked,
            display: if self.printing {
                if self.settings.print.layers {
                    shapecraft_render::DisplayMode::Print { layer: (self.settings.print.layer * 1000.0).round().clamp(10.0, 2000.0) as u16 }
                } else {
                    shapecraft_render::DisplayMode::Shaded
                }
            } else {
                self.display
            },
            section: self.section.map(|s| (s.origin(), s.normal)),
            presentation: self.visualized_look(),
            backdrop: Rgba::hex(super::visual::backdrop(&self.session.doc.visual)),
            shadow: super::visual::shadow(&self.session.doc.visual),
            ghosts: &ghosts,
            tints: &tints,
            drawn: if self.session.selection == self.just_drawn { &self.just_drawn } else { &[] },
            defined: &defined,
            boxing: self.area.is_some(),
            bare: matches!(self.tool, Tool::Trim { .. } | Tool::Extend { .. }),
        };
        // While the view moves, heavy bodies may show coarser (#25).
        let triangles = shown.bodies.iter().filter(|b| shown.item_shown(b.id)).map(|b| b.mesh.indices.len() / 3).sum();
        let (detail, again) =
            self.moving.frame(&self.settings.coarse_moving, &self.camera, triangles, self.now, ui.input(|i| i.unstable_dt));
        self.gpu.detail = detail;
        self.gpu.poses = self.current_anim_poses();
        self.gpu.show_lights = !self.printing && !self.anim_playing;
        if again {
            ui.ctx().request_repaint();
        }
        let texture = self.gpu.draw(ui.ctx(), render_state, &scene, &self.camera, px);
        match texture {
            Some(id) => {
                ui.painter().image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                ui.painter().rect_filled(rect, 0.0, Tokens::viewport());
                if let Some(e) = &self.gpu.error {
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, crate::i18n::tr_s(e), theme::body(13.0), Tokens::text_dim());
                }
            }
        }
        if !self.printing && !self.anim_playing {
            super::lights_ui::paint_and_drag_light_gizmo(self, ui);
            self.paint_camera_waypoints(ui);
        }
        self.draw_annotations(ui);
        self.draw_thread_overlay(ui);
        self.draw_open_ends(ui);
        self.paint_area(ui);
        self.text_field(ui);
        // Moving sketch curves: a "Copy" pill under the gizmo (bodies have theirs already), s11-088.
        if let Tool::Move(t) = &self.tool
            && t.items.is_empty()
            && t.faces.is_none()
            && t.edge.is_none()
            && t.dragging.is_none()
            && let Some(o) = self.to_screen(t.shown_pivot())
        {
            let copy = t.copy;
            let r = Rect::from_center_size(o + vec2(0.0, 44.0), vec2(36.0, 17.0));
            let p = ui.painter();
            p.rect_filled(r, radius(8), if copy { Tokens::accent() } else { Color32::WHITE });
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Copy"),
                theme::strong(10.0),
                if copy { Color32::WHITE } else { paint::PILL_INK },
            );
            if ui.interact(r, ui.scope_id().with("sketch-move-copy"), Sense::click()).clicked()
                && let Tool::Move(t) = &mut self.tool
            {
                t.copy = !t.copy;
                let on = t.copy;
                self.copy_note(on);
            }
        }
        // Translate: a "Copy" capsule halfway along the arrow from the start point (as observed, 26.230).
        if let Tool::Translate { from: Some(f), to, aim, copy, .. } = &self.tool
            && let Some(e) = to.or(*aim)
            && let (Some(a), Some(b)) = (self.to_screen(*f), self.to_screen(e))
            && (b - a).length() > 60.0
        {
            let copy = *copy;
            let r = Rect::from_center_size(a + (b - a) * 0.5, vec2(36.0, 17.0));
            let p = ui.painter();
            p.rect_filled(r, radius(8), if copy { Tokens::accent() } else { Color32::WHITE });
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Copy"),
                theme::strong(10.0),
                if copy { Color32::WHITE } else { paint::PILL_INK },
            );
            if ui.interact(r, ui.scope_id().with("translate-copy"), Sense::click()).clicked()
                && let Tool::Translate { copy, .. } = &mut self.tool
            {
                *copy = !*copy;
                let on = *copy;
                self.copy_note(on);
            }
        }
        self.sketch_fillet_handle(ui);
        // A tool whose pull applied live (Extrude, Chamfer/Fillet, Shell, Offset Face…): Cancel takes the step back,
        // Done keeps it.
        let live = self.is_live() && !matches!(self.tool, Tool::Idle);
        let boolean = self.done_ready();
        if (live || self.picked_modify_tool()) && self.sketch_transform().is_none() && !self.offsetting_region() {
            match self.bottom_actions(ui, live || boolean) {
                Some("Cancel") => self.ui_action(crate::workspace::toolbar::UiAction::ToolCancel),
                Some("Next") => self.align_next(),
                Some(_) => self.press_done(),
                None => {}
            }
        }
        // A History step that opens only its card: Cancel takes back what was changed in it, Done keeps it. Section View
        // and Measure have the clicks, and the bottom row, while they're used over it.
        if matches!(self.tool, Tool::Idle)
            && self.open_step_alone()
            && carded_step(self).is_some()
            && !self.printing
            && !self.creating_drawing
            && !self.measuring
            && self.section_pick.is_none()
            && !self.section.is_some_and(|s| s.editing)
        {
            match self.bottom_actions(ui, true) {
                Some("Cancel") => self.ui_action(crate::workspace::toolbar::UiAction::ToolCancel),
                Some(_) => self.accept_open_step(),
                None => {}
            }
        }
        // A touch screen has no Escape key: an unfinished line, rectangle or other shape gets Cancel at the bottom,
        // which drops just that shape and keeps the tool armed (#14).
        if self.by_hand()
            && let Some(fresh) = self.tool.without_pending()
            && self.bottom_actions(ui, false).is_some()
        {
            self.tool = fresh;
            self.numeric = None;
            self.line_len = None;
            self.sketch_drag = None;
            self.pen_stroke.clear();
        }
        // Project in a sketch: Cancel at the bottom (s24 matrix).
        if matches!(self.tool, Tool::Project) && self.bottom_actions(ui, false).is_some() {
            self.tool = Tool::Idle;
        }
        // A tool waiting for its first pick: Cancel at the bottom (s24 matrix).
        if matches!(self.tool, Tool::Await { .. }) && self.bottom_actions(ui, false).is_some() {
            self.tool = Tool::Idle;
        }
        // Done joins once it has changed something (s11-090).
        if let Some(changed) = self.sketch_transform() {
            match self.bottom_actions(ui, changed) {
                Some("Cancel") => self.escape(),
                Some(_) => self.press_sketch_done(),
                None => {}
            }
        }
        // Offset Edge: Cancel, and Done once pulled (s11-075/077; s24-009). In a sketch too, so a pen or a finger
        // can finish it without Return (#110).
        if matches!(self.tool, Tool::OffsetEdge(_)) {
            let pulled = matches!(&self.tool, Tool::OffsetEdge(t) if t.distance.abs() > 1e-9);
            match self.bottom_actions(ui, pulled) {
                Some("Cancel") => self.escape(),
                Some(_) => self.press_sketch_done(),
                None => {}
            }
        }
    }
    /// Whether a sketch tool's Done is up and would apply it: a sketch transform that changed something, or Offset
    /// Edge once pulled.
    pub(super) fn sketch_done_ready(&self) -> bool {
        self.session.active_sketch.is_some()
            && (self.sketch_transform() == Some(true) || matches!(&self.tool, Tool::OffsetEdge(t) if t.distance.abs() > 1e-9))
    }

    /// A sketch tool's Done (and Offset Edge's).
    pub(super) fn press_sketch_done(&mut self) {
        // A move or a turn applies live and stays up for more: Done applies it if it isn't yet (or a value typed
        // since), then ends it. A value that doesn't work keeps its box open with the reason, as Return does.
        if !self.is_live() || self.numeric.is_some() {
            if !self.typed_ok() {
                return;
            }
            self.commit_tool();
        }
        if self.is_live() {
            self.finish_live();
        }
    }

    /// Whether Done does something now (the tools that apply on Done, once they have what they need).
    pub(super) fn done_ready(&self) -> bool {
        // Booleans apply on Done (shown from the start, s11-112).
        // Union offers Done at once; Subtract and Intersect once they have what they need (s11-112/113); the
        // others once they'd change something.
        match &self.tool {
            Tool::Boolean(t) => t.op == "union" && !t.targets.is_empty() || t.ready(),
            Tool::Pattern(t) => t.pulled(),
            Tool::Translate { to, .. } => to.is_some(),
            Tool::Align { to, .. } => to.is_some(),
            Tool::Move(t) => t.align.is_some(),
            Tool::Onto(_) => self.is_live(),
            Tool::CircularPattern(t) => t.ready(),
            Tool::RotateAxis(t) => t.angle.abs() > 1e-9,
            Tool::BodyEdgeOffset(t) => t.distance.abs() > 1e-9,
            Tool::OffsetFace(t) => t.whole,
            // Ready to make: without Done only Return would (no way on for a mouse or a finger).
            // Pulled back to 0° there's nothing to make, unless an angle is being typed.
            Tool::Revolve(t) => t.params(t.angle).is_some() && (t.angle.abs() > 1e-9 || self.numeric.is_some()),
            // Not while the picks make nothing (only Cancel then, as observed).
            Tool::Loft(t) => t.request().is_some() && !self.preview_failed(),
            Tool::Sweep(t) => t.request().is_some() && !self.preview_failed(),
            Tool::Fill(t) => t.request().is_some() && !self.preview_failed(),
            Tool::BodyMirror(t) => t.request().is_some() && !self.preview_failed(),
            Tool::Shell(t) => t.thickness.abs() > 1e-9,
            Tool::OffsetPlane(t) => t.distance.abs() > 1e-9,
            // A History step opened on the canvas: Done from the start (as observed).
            Tool::Extrude(t) => t.step.is_some(),
            Tool::Fillet(t) => t.step.is_some(),
            _ => false,
        }
    }

    /// What Done at the bottom does.
    pub(super) fn press_done(&mut self) {
        // A Mirror step's field: Done takes what is picked, or says why it can't.
        if self.edits_mirror_step() {
            self.commit_tool();
            return;
        }
        let live = self.is_live() && !matches!(self.tool, Tool::Idle);
        let boolean = self.done_ready();
        // Nothing pulled yet: Done just ends it.
        if !live && matches!(self.tool, Tool::OffsetFace(_)) {
            self.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        } else if self.tool.opened_step().is_some() {
            if self.numeric.is_some() && self.typed_ok() {
                self.commit_tool();
            }
            self.finish_live();
        } else if boolean && !live {
            // A value that doesn't work keeps its box open with the reason, as Return does.
            if self.typed_ok() {
                self.commit_tool();
            }
        } else {
            self.finish_live();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod cull_tests {
    use glam::DVec3;
    use shapecraft_kernel::{BoolOp, Kernel};

    /// #24: solids as the kernel meshes them for display pass the closed-and-outwards check, so they skip their back
    /// faces (holes, fillets and mirrored copies included); a single face doesn't.
    #[test]
    fn display_meshes_of_solids_are_closed_and_outward() {
        let k = shapecraft_kernel_occt::OcctKernel::new();
        let d = shapecraft_doc::project::deflection();
        let cube = k.make_box(DVec3::ZERO, DVec3::splat(10.0)).unwrap();
        let rod = k.make_box(DVec3::new(3.0, 3.0, -1.0), DVec3::new(4.0, 4.0, 12.0)).unwrap();
        let holed = k.boolean(BoolOp::Subtract, &cube, &rod).unwrap();
        let rounded = k.fillet_all_edges(&holed, 1.0).unwrap();
        let mirrored = k.mirror(&rounded, DVec3::ZERO, DVec3::X).unwrap();
        for (name, s) in [("box", &cube), ("box with a hole", &holed), ("filleted", &rounded), ("mirrored", &mirrored)] {
            assert!(shapecraft_render::closed_outward(&k.tessellate(s, d).unwrap()), "{name}");
        }
        let square = [DVec3::ZERO, DVec3::X * 5.0, DVec3::new(5.0, 5.0, 0.0), DVec3::Y * 5.0];
        let face = k.extrude_polygon(&square, DVec3::ZERO).ok();
        if let Some(face) = face {
            assert!(!shapecraft_render::closed_outward(&k.tessellate(&face, d).unwrap()), "a face is open");
        }
    }
}
