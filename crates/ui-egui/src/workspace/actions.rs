//! The toolbar and menu path for every action (`act`, `ui_action`), Escape, and Delete.

use egui::{Pos2, vec2};
use glam::DVec3;
use serde_json::json;
use shapecraft_doc::{ItemId, Pick};
use shapecraft_render::Camera;

use super::toolbar::{Action, UiAction};
use super::tools::{self, Tool};
use super::{RightPop, Search, Section, Workspace, annotate, drawings, sheet_views};

impl Workspace {
    /// The grid's spacing now: the locked one, else what the zoom gives.
    pub(crate) fn grid_size(&self) -> f64 {
        self.grid_locked
            .unwrap_or_else(|| shapecraft_render::grid_step_in(self.camera.world_per_pixel(self.size().y), self.session.doc.units.scale()))
    }

    /// The toolbar button / shortcut path for every action.
    pub fn act(&mut self, action: Action, label: &str) {
        self.flyout = None;
        self.flyout_sub = None;
        // Tools ▸ Primitives ▸ Box / Sphere / Cone / Cylinder: the shape picked is the one the tool makes.
        if action == Action::Tool(super::toolbar::ToolKind::Primitive)
            && let Some(i) = super::toolbar::variants("Primitives").0.iter().position(|n| *n == label)
        {
            self.variants.insert("Primitives".into(), i);
        }
        match action {
            Action::Soon => self.toast(format!("{label} is coming soon")),
            Action::Command(id) => {
                // A command from the column ends a tool the pick only predicted, and what it leaves picked (a new
                // plane, say) predicts afresh: the old face's Offset Face arrow mustn't stay up.
                let before = self.session.selection.clone();
                // The on-screen Undo / Redo (touch screens) end the running tool first, as ⌘Z does: a live
                // result mustn't stay drawn over the step taken back.
                // A drawing tool stays armed, and a half-drawn shape has nothing to take back yet.
                if matches!(id, "undo" | "redo") {
                    // A Mirror step's field being edited: what was picked for it is what goes.
                    if self.edits_mirror_step() {
                        super::step_card::mirror_edit_end(self, false);
                        return;
                    }
                    // Undo while placing a spline's points takes back the last one placed (Backspace finishes it).
                    if id == "undo"
                        && let Tool::Spline { points: pts, .. } | Tool::ByPoints { pts, .. } = &mut self.tool
                        && pts.pop().is_some()
                    {
                        return;
                    }
                    let drawing = self.tool.is_sketch_tool();
                    if drawing && !matches!(self.tool, Tool::Line { .. }) && self.tool.without_pending().is_some() {
                        return;
                    }
                    // A turn's step whose picks are being edited stays up and follows what is taken back.
                    let editing = self.edited_before().is_some();
                    if (!drawing && !editing) || self.tool.without_pending().is_some() {
                        self.tool = Tool::Idle;
                    }
                    self.numeric = None;
                }
                let _ = self.run(id, json!({}));
                // Unless the step itself went.
                if self.edited_before().is_some()
                    && let Some((i, _)) = self.tool.opened_step()
                    && self.session.all_steps().get(i).is_none_or(|h| h.kind != "rotate")
                {
                    self.tool = Tool::Idle;
                }
                if self.predicted && self.session.selection != before {
                    self.repredict();
                }
            }
            Action::Ui(u) => self.ui_action(u),
            Action::Flyout(cat) => {
                self.flyout = Some((cat, Pos2::ZERO));
                self.popup_opened_at = self.now;
            }
            // Curves still picked after their sketch was closed: Move/Rotate works on them
            // where they are; the column's other tools open their sketch first, the curves kept picked.
            Action::Tool(kind)
                if self.session.active_sketch.is_none()
                    && !matches!(
                        kind,
                        super::toolbar::ToolKind::Move
                            | super::toolbar::ToolKind::Sketch
                            | super::toolbar::ToolKind::PlaneCurve
                            | super::toolbar::ToolKind::PlaneEdge
                    )
                    && !self.session.selection.is_empty()
                    && self.session.selection.iter().all(|p| matches!(p, Pick::SketchEntity { .. })) =>
            {
                let picks = self.session.selection.clone();
                let Some(sketch) = picks.first().and_then(Pick::sketch) else { return };
                self.tool = Tool::Idle;
                self.predicted = false;
                // (A sketch with no step of its own, one a Move lifted curves into, can't open: the tool takes the
                // curves as they are.)
                self.open_sketch_in_place(sketch);
                self.session.selection = picks;
                self.start_tool(kind);
            }
            Action::Tool(kind) => self.start_tool(kind),
        }
    }

    pub fn ui_action(&mut self, u: UiAction) {
        match u {
            UiAction::NearestOrtho => self.nearest_ortho_view(),
            UiAction::ActualSize => self.actual_size(),
            UiAction::CalibrateActualSize => self.calibrate_actual_size(false),
            UiAction::Tour(kind) => self.toggle_tour(kind),
            UiAction::Walkthrough => self.toggle_walkthrough(),
            UiAction::Timeline => self.toggle_timeline(),
            UiAction::ExportVideo => self.open_video_dialog(),
            UiAction::RotateView(i) => self.rotate_view(i % 4, i >= 4),
            UiAction::GridPosition(i) => {
                self.grid_plane = (i as usize).min(2);
                self.grid_flash = Some(f64::INFINITY);
            }
            UiAction::ToggleGrid => self.settings.show_grid = !self.settings.show_grid,
            UiAction::ToggleAxes => self.settings.show_axes = !self.settings.show_axes,
            UiAction::ToggleEdges => self.view_opts.edges = !self.view_opts.edges,
            UiAction::ToggleHiddenEdges => self.view_opts.hidden_edges = !self.view_opts.hidden_edges,
            UiAction::ToggleDecals => self.view_opts.decals = !self.view_opts.decals,
            UiAction::ToggleSketches => self.view_opts.sketches = !self.view_opts.sketches,
            UiAction::Units(i) => {
                if let Some(name) = ["Millimeter", "Centimeter", "Meter", "Inch", "Foot"].get(i as usize) {
                    let _ = self.run("set_units", json!({ "units": name }));
                }
            }
            UiAction::FeetArchitectural(on) => self.feet_architectural = on,
            UiAction::DegreesFractional(on) => self.degrees_fractional = on,
            UiAction::LockGrid => {
                let step = self.grid_size();
                self.grid_locked = if self.grid_locked.is_some() { None } else { Some(step) };
            }
            UiAction::CollapseAll => self.items_expanded.clear(),
            UiAction::ToggleItems => self.show_items = !self.show_items,
            UiAction::ToggleHistory => self.show_history = !self.show_history,
            UiAction::Search => {
                let at = self.viewport_rect.center() - vec2(125.0, 60.0);
                self.search = Some(Search { query: String::new(), at, selected: 0, opened_frame: true, at_pointer: false });
            }
            UiAction::ToolDone => {
                // A live step is already applied: Done just ends the tool.
                if self.is_live() && self.numeric.is_none() {
                    self.finish_live();
                } else {
                    self.commit_tool();
                    if self.is_live() {
                        self.finish_live();
                    }
                }
            }
            // A History step open, with its tool on the canvas or only its card: Cancel takes back what was changed since
            // it opened.
            UiAction::ToolCancel if self.tool.opened_step().is_some() || matches!(self.tool, Tool::Idle) && self.open_step_alone() => {
                if let Some((_, depth)) = self.tool.opened_step() {
                    while self.session.undo_depth() > depth {
                        if self.run("undo", json!({})).is_none() {
                            break;
                        }
                    }
                }
                self.undo_open_step();
                self.numeric = None;
                self.tool = Tool::Idle;
                self.history.open = None;
                self.profile_edit = None;
            }
            // A Mirror step's field: the step stays as it was, its card open.
            UiAction::ToolCancel if self.edits_mirror_step() => super::step_card::mirror_edit_end(self, false),
            UiAction::ToolCancel => {
                // Abandons the tool, taking back a step it already made (Align, observed 389; a pulled Extrude
                // or Offset Face too: Cancel never keeps the result). With the picks from before the step; outside
                // sketches nothing stays picked after a live result is taken back.
                if self.is_live() && !matches!(self.tool, Tool::Idle) {
                    self.session.cancel_last_step();
                    if self.session.active_sketch.is_none() {
                        self.session.selection.clear();
                    }
                }
                self.numeric = None;
                self.preview = None;
                self.live_step = None;
                self.tool = Tool::Idle;
            }
            UiAction::ToolOption => match &mut self.tool {
                Tool::Mirror(t) if t.split && !t.with.is_empty() => {
                    let t = tools::MirrorTool { keep: !t.keep, ..t.clone() };
                    self.variants.insert("Split Keep".into(), usize::from(t.keep));
                    self.apply_split(t);
                }
                Tool::Mirror(t) => {
                    t.keep = !t.keep;
                    if t.split {
                        let keep = t.keep;
                        self.variants.insert("Split Keep".into(), usize::from(keep));
                    }
                }
                Tool::Translate { copy, .. } => *copy = !*copy,
                Tool::Move(_) => {
                    let off = self.auto_orient();
                    self.variants.insert(super::AUTO_ORIENT.into(), usize::from(off));
                }
                Tool::CircularPattern(t) => {
                    t.uniform = !t.uniform;
                    if self.is_live() {
                        self.commit_tool();
                    }
                }
                Tool::RotateAxis(t) => t.copy = !t.copy,
                Tool::BodyMirror(t) => {
                    let t = tools::BodyMirrorTool { keep: !t.keep, ..t.clone() };
                    self.set_mirror(t);
                }
                Tool::Boolean(t) => t.next_keep(),
                Tool::Onto(t) if !t.project => {
                    let t = tools::OntoTool { flip: !t.flip, ..t.clone() };
                    self.apply_onto(t);
                }
                _ => {}
            },
            UiAction::ExitSketching => {
                self.tool = Tool::Idle;
                let _ = self.run("exit_sketching", json!({}));
                // Curves still picked bring up Move/Rotate where they are.
                if self.session.selection_kind() == shapecraft_engine::SelectionKind::SketchEntities {
                    self.predict_tool();
                }
            }
            UiAction::SelectTool => self.put_tool_down(),
            UiAction::DeselectAll => {
                self.session.selection.clear();
                self.tool = Tool::Idle;
            }
            UiAction::Copy => self.copy_items(),
            UiAction::Cut => self.cut_items(),
            UiAction::Paste => self.paste_items(),
            UiAction::Modeling => {
                self.drawings = None;
                self.visualizing = false;
                if self.printing {
                    self.toggle_print();
                }
            }
            UiAction::Visualization => {
                self.drawings = None;
                if self.printing {
                    self.toggle_print();
                }
                self.visualizing = !self.visualizing;
                self.tool = Tool::Idle;
            }
            UiAction::Print => self.toggle_print(),
            UiAction::Drawings => {
                self.switcher = !self.switcher;
                self.popup_opened_at = self.now;
            }
            UiAction::CreateDrawing => self.begin_create_drawing(),
            UiAction::DrawingNext => {
                let bodies: Vec<ItemId> = self.session.selection.iter().filter_map(Pick::body).collect();
                if bodies.is_empty() {
                    self.toast("Select the bodies to include");
                } else {
                    self.creating_drawing = false;
                    self.begin_create_drawing();
                }
            }
            UiAction::DrawingCancel => self.creating_drawing = false,
            UiAction::DrawingProps => {
                if let Some(d) = &mut self.drawings {
                    d.props = !d.props;
                }
            }
            UiAction::ShowDrawingProps => {
                if let Some(d) = &mut self.drawings {
                    d.props = true;
                }
            }
            UiAction::VisTab(k) => {
                if self.visualizing {
                    self.vis_tab = usize::from(k.min(2));
                }
            }
            UiAction::ExportDrawing => self.export_choice = Some(drawings::ExportChoice { pdf: true, dxf: false, svg: false, dwg: false }),
            UiAction::DisplayModes => {
                self.right_pop = match self.right_pop {
                    Some((RightPop::Display, ..)) => None,
                    _ => Some((RightPop::Display, self.display_menu_at, self.now)),
                };
                self.popup_opened_at = self.now;
            }
            UiAction::Measure => {
                self.measuring = !self.measuring;
                self.measure_points.clear();
            }
            UiAction::TogglePinned => self.settings.show_pinned = !self.settings.show_pinned,
            UiAction::SelectThrough => {
                // From the menu: under the pointer, else the middle of the view.
                let at = self.cursor.unwrap_or_else(|| self.viewport_rect.center());
                let through = self.picks_through(at);
                if through.len() > 1 {
                    self.through = Some((at, through));
                    self.popup_opened_at = self.now;
                }
            }
            UiAction::ShowHiddenBodies => self.show_hidden_bodies(),
            UiAction::InvertVisibility => self.invert_body_visibility(),
            UiAction::ShowHiddenSketches => self.show_hidden_sketches(),
            UiAction::InvertSketchVisibility => self.invert_sketch_visibility(),
            UiAction::ZoomToSelection => self.zoom_to_selection(),
            UiAction::ZoomToFit => self.zoom_to_fit(),
            UiAction::ViewsMenu => {
                self.right_pop = match self.right_pop {
                    Some((RightPop::View, ..)) => None,
                    _ => Some((RightPop::View, self.view_menu_at, self.now)),
                };
                self.view_tab = 0;
                self.popup_opened_at = self.now;
            }
            UiAction::RevealInItems => match self.session.selection.iter().find_map(Pick::item) {
                Some(id) => self.reveal_item(id),
                None => self.show_items = true,
            },
            UiAction::NewFolderWithSelection => self.new_folder_with_selection(None),
            UiAction::RenameProject => self.renaming = Some((None, self.session.doc.name.clone(), true)),
            UiAction::Visualized => self.toggle_visualized(),
            UiAction::MeasureMode(i) => {
                self.variants.insert("Measure mode".into(), (i as usize).min(2));
                self.measuring = true;
                self.measure_points.clear();
            }
            UiAction::EditSection => {
                if let Some(s) = self.section.as_mut() {
                    s.editing = true;
                } else {
                    self.ui_action(UiAction::SectionView);
                }
            }
            UiAction::Isolate => {
                if self.isolated.take().is_none() {
                    let ids: std::collections::BTreeSet<ItemId> = self.session.selection.iter().filter_map(Pick::item).collect();
                    let ids: Vec<ItemId> = ids.into_iter().collect();
                    if ids.is_empty() {
                        self.toast("Select items to isolate");
                    } else {
                        self.isolate(ids);
                    }
                }
            }
            UiAction::Rename => {
                // A folder's row picks everything in it: the folder is what's renamed then (one thing picked is itself).
                let several = self.session.selection.iter().filter_map(Pick::item).collect::<std::collections::BTreeSet<_>>().len() > 1;
                let folder = (self.items_focus && several).then(|| super::panels::picked_folder(self)).flatten();
                if let Some(id) = folder.or_else(|| self.session.selection.iter().find_map(Pick::item)) {
                    let name = self.session.doc.item_name(id).unwrap_or_default().to_string();
                    self.renaming = Some((Some(id), name, true));
                    self.reveal_item(id);
                }
            }
            UiAction::Shortcuts => {
                self.show_shortcuts = !self.show_shortcuts;
                self.help_open = false;
                self.popup_opened_at = self.now;
            }
            UiAction::ConstructionMode => self.construction_mode = !self.construction_mode,
            UiAction::ViewTool(i) => {
                if let Some(t) = sheet_views::ViewTool::from_index(i) {
                    self.start_view_tool(t);
                }
            }
            UiAction::ViewDone | UiAction::ViewCancel => self.end_view_tool(),
            UiAction::DrawTool(i) => {
                if let Some(t) = annotate::DrawTool::from_index(i) {
                    self.start_draw_tool(t);
                }
            }
            // Modeling: Screenshot mode takes the column (grid, background, edges, size, then Capture), as
            // observed. Visualization's Capture saves at once.
            UiAction::Screenshot if !self.visualizing => {
                self.screenshotting = !self.screenshotting;
                if self.screenshotting {
                    self.measuring = false;
                    self.tool = Tool::Idle;
                }
            }
            UiAction::Screenshot => self.wants_capture = true,
            UiAction::GenerativeRender => self.generative_render(),
            // A tool still live ends first, keeping what it made: Cancel takes back only the midplane.
            UiAction::Midplane if self.is_live() && !matches!(self.tool, Tool::Midplane) => {
                self.end_model_tool();
                self.ui_action(UiAction::Midplane);
            }
            // Tool first (fewer than two picked): it waits for the faces, so a face click doesn't start Extrude (#117).
            UiAction::Midplane if self.session.selection.len() < 2 => {
                self.session.selection.retain(|p| matches!(p, Pick::Face { .. } | Pick::Plane { .. }));
                self.predicted = false;
                self.numeric = None;
                self.preview = None;
                self.tool = Tool::MidplanePick;
            }
            UiAction::Midplane => {
                let picks = self.session.selection.clone();
                if self.run_live("midplane", json!({}), false) {
                    // The faces stay picked while the new plane waits for Done.
                    self.session.selection = picks;
                    self.predicted = false;
                    self.numeric = None;
                    self.preview = None;
                    self.tool = Tool::Midplane;
                } else if matches!(self.tool, Tool::MidplanePick) {
                    // Two that make no plane: the last one goes, the first stays picked.
                    self.session.selection.pop();
                }
            }
            UiAction::ShotGrid => self.settings.shot_grid = !self.settings.shot_grid,
            UiAction::ShotTransparency => self.settings.shot_transparent = !self.settings.shot_transparent,
            UiAction::ShotEdges => self.settings.shot_edges = !self.settings.shot_edges,
            UiAction::ShotCapture => self.wants_capture = true,
            UiAction::Noop => {}
            UiAction::InsertImage => self.wants_image = true,
            // Picking the file or project is the app's (as in the menus); it comes back through an import.
            UiAction::InsertFile | UiAction::InsertProject if crate::tablet::view_only() => {
                self.toast(crate::tablet::VIEW_ONLY_NOTE);
            }
            UiAction::InsertFile => self.app_request = Some(crate::menubar::AppAction::Import),
            UiAction::InsertProject => self.app_request = Some(crate::menubar::AppAction::ImportProject),
            UiAction::ImportMaterial => self.wants_material = true,
            UiAction::ImportDecal => self.wants_decal = true,
            UiAction::Variables => {
                let doc = &self.session.doc;
                let mut rows: Vec<(String, String, Option<String>, shapecraft_doc::VarKind)> = doc
                    .variables
                    .iter()
                    .map(|v| (v.name.clone(), super::prefs::shown_expr(doc, v), Some(v.name.clone()), v.kind))
                    .collect();
                if rows.is_empty() {
                    rows.push(("var1".into(), "10 mm".into(), None, shapecraft_doc::VarKind::Length));
                }
                self.variables_dialog = Some(rows);
            }
            UiAction::Help => {
                self.help_open = !self.help_open;
                self.popup_opened_at = self.now;
            }
            UiAction::Preferences => {
                self.prefs_open = true;
                self.help_open = false;
                self.popup_opened_at = self.now;
            }
            UiAction::DeleteSection => {
                if let Some(mode) = self.section.and_then(|s| s.flat) {
                    self.display = mode;
                }
                self.section = None;
            }
            UiAction::SectionOnly => {
                if let Some(s) = &mut self.section {
                    s.only = !s.only;
                }
            }
            // 2D Section View: square on to the cut, orthographic, wireframe, the cut faces only (s16-024).
            UiAction::Section2D => {
                if let Some(mut s) = self.section {
                    match s.flat.take() {
                        Some(mode) => self.display = mode,
                        None => {
                            s.flat = Some(self.display);
                            self.display = shapecraft_render::DisplayMode::Wireframe;
                            let up = if s.normal.z.abs() > 0.9 { DVec3::Y } else { DVec3::Z };
                            // From the side that is cut away, looking at what's kept.
                            self.animate_to(Camera::facing(s.normal, up, s.origin(), self.camera.distance));
                        }
                    }
                    self.section = Some(s);
                }
            }
            UiAction::NavPresets => {
                self.nav_presets = Some(self.settings.preset().name);
                self.help_open = false;
                self.popup_opened_at = self.now;
            }
            // 26.200: with no flat face picked, Section View first asks for its reference (s11-117).
            UiAction::SectionView
                if self.section.is_none()
                    && self.section_pick.is_none()
                    && !matches!(self.session.selection.as_slice(), [Pick::Face { .. }]) =>
            {
                self.section_pick = Some(None);
            }
            UiAction::SectionView if self.section_pick.is_some() => self.section_pick = None,
            UiAction::SectionView => {
                if let [Pick::Face { body, face }] = self.session.selection.as_slice()
                    && self.section.is_none()
                    && let Some(fp) =
                        self.session.doc.body(*body).and_then(|b| self.session.kernel.face_plane(&b.shape, *face).ok().flatten())
                {
                    // Cut on the face's plane, keeping what's behind it.
                    self.section = Some(Section::new(fp.origin, -fp.normal));
                    return;
                }
                self.section = match self.section {
                    // On: reopens it for editing; editing: done (Delete Section takes it away, s16-021).
                    Some(s) => Some(Section { editing: !s.editing, ..s }),
                    None => {
                        // Cut across the model, removing the half that faces the camera.
                        let center = self.session.doc.bounds().map(|(a, b)| (a + b) / 2.0).unwrap_or(self.camera.target);
                        let back = self.camera.back();
                        let normal = if back.x.abs() > back.y.abs() { DVec3::X * back.x.signum() } else { DVec3::Y * back.y.signum() };
                        Some(Section::new(center, normal))
                    }
                };
            }
        }
    }

    /// Show Hidden Bodies: every hidden body shows again.
    pub(super) fn show_hidden_bodies(&mut self) {
        let hidden: Vec<u64> = self.session.doc.bodies.iter().filter(|b| !b.visible).map(|b| b.id.0).collect();
        if !hidden.is_empty() {
            let _ = self.run("show_hide", json!({ "items": hidden, "visible": true }));
        }
    }

    /// Invert Body Visibility: what's shown hides and what's hidden shows.
    pub(super) fn invert_body_visibility(&mut self) {
        let all: Vec<u64> = self.session.doc.bodies.iter().map(|b| b.id.0).collect();
        if !all.is_empty() {
            let _ = self.run("show_hide", json!({ "items": all }));
        }
    }

    /// Item ▸ Show Hidden Sketches: every hidden sketch shows again.
    pub(super) fn show_hidden_sketches(&mut self) {
        let hidden: Vec<u64> = self.session.doc.sketches.iter().filter(|s| !s.visible).map(|s| s.id.0).collect();
        if !hidden.is_empty() {
            let _ = self.run("show_hide", json!({ "items": hidden, "visible": true }));
        }
    }

    /// Item ▸ Invert Sketch Visibility: shown sketches hide and hidden ones show.
    pub(super) fn invert_sketch_visibility(&mut self) {
        let all: Vec<u64> = self.session.doc.sketches.iter().map(|s| s.id.0).collect();
        if !all.is_empty() {
            let _ = self.run("show_hide", json!({ "items": all }));
        }
    }

    /// Escape: leaves the running tool, then clears the selection.
    /// Takes the open History step back to how it was when its card opened: card edits and pulls alike.
    fn undo_open_step(&mut self) {
        let Some((step, depth)) = self.history.open_depth.take() else { return };
        if self.history.open != Some(step) {
            return;
        }
        while self.session.undo_depth() > depth {
            if self.run("undo", json!({})).is_none() {
                break;
            }
        }
    }

    /// Escape until no tool runs, without leaving the sketch or letting go of the selection.
    pub(super) fn put_tool_down(&mut self) {
        self.dim_edit = None;
        self.numeric = None;
        self.line_len = None;
        let empty = self.session.active_sketch().is_some_and(|sk| sk.entities.is_empty());
        for _ in 0..4 {
            if matches!(self.tool, Tool::Idle) {
                return;
            }
            // Escape would leave a sketch with nothing drawn yet.
            if empty && self.tool.is_sketch_tool() && !matches!(&self.tool, Tool::Spline { points, .. } if !points.is_empty()) {
                break;
            }
            self.escape();
        }
        self.tool = Tool::Idle;
    }

    pub fn escape(&mut self) {
        if self.section_pick.take().is_some() {
            return;
        }
        // A circular pattern's Center being picked: Escape ends the picking, the center stays.
        if let Tool::CircularPattern(t) = &mut self.tool
            && t.picking_center
        {
            t.picking_center = false;
            return;
        }
        // The same for the field of an opened Rotate Around Axis step being edited: the step stays open.
        if self.numeric.is_none() && matches!(&self.tool, Tool::RotateAxis(t) if t.editing.is_some()) {
            super::step_card::rotate_edit_end(self);
            return;
        }
        // A History step opened on the canvas: Escape is its Cancel (the button says so).
        if self.numeric.is_none() && self.tool.opened_step().is_some() {
            self.ui_action(UiAction::ToolCancel);
            return;
        }
        if std::mem::take(&mut self.screenshotting) {
            return;
        }
        if self.creating_drawing {
            self.creating_drawing = false;
            return;
        }
        // A typed value (or a length fixed with Tab) goes first, keeping the segment (s11-015) or the running tool
        // (26.202, s39-of-esc1: Offset Face's field closes, the tool stays).
        if self.line_len.take().is_some() | self.numeric.take().is_some() {
            // A pattern's Quantity field closes with it: the next digits go to the spacing again.
            match &mut self.tool {
                Tool::Pattern(t) => t.count_field = false,
                Tool::CircularPattern(t) => t.count_field = false,
                _ => {}
            }
            return;
        }
        // An open context menu closes first (as observed).
        if self.context_menu.take().is_some() {
            return;
        }
        if self.search.take().is_some()
            || self.flyout_sub.take().is_some()
            || self.flyout.take().is_some()
            || self.right_pop.take().is_some()
            || self.constraint_pop.take().is_some()
        {
            return;
        }
        // Picking the bodies a step cuts ends first, then the open step's card. Its profiles are the step's own
        // changes: they go with it.
        if self.cut_edit.take().is_some() {
            self.session.selection.clear();
            return;
        }
        if self.edge_edit.is_some() {
            super::step_card::edge_end(self, false);
            return;
        }
        if self.pick_edit.is_some() {
            super::step_picks::end(self, false);
            return;
        }
        if self.edits_mirror_step() {
            super::step_card::mirror_edit_end(self, false);
            return;
        }
        self.profile_edit = None;
        if self.history.open.is_some() && matches!(self.tool, Tool::Idle) && self.session.active_sketch.is_none() {
            self.undo_open_step();
            self.history.open = None;
            self.history.editing = None;
            return;
        }
        // A point Align is dragging is let go of first; the tool stays.
        if self.cancel_align_drag() {
            return;
        }
        // In a sketch, Escape peels one layer at a time (reference 26.202, s36): an armed tool, then the
        // selection, then the sketch itself. A tool armed in a sketch with nothing drawn yet leaves it at once.
        let sketch_empty = self.session.active_sketch.and_then(|id| self.session.doc.sketch(id)).map(|sk| sk.entities.is_empty());
        match self.tool {
            Tool::Idle if sketch_empty.is_some() && self.session.selection.is_empty() => {
                self.ui_action(UiAction::ExitSketching);
            }
            Tool::Idle => {
                self.session.selection.clear();
            }
            // As observed: Escape finishes the spline being drawn and keeps the tool; the next one leaves it.
            Tool::Spline { ref points, control } if !points.is_empty() => {
                let points = points.clone();
                self.finish_spline(points, control);
            }
            Tool::Line { .. }
            | Tool::Rectangle { .. }
            | Tool::Circle { .. }
            | Tool::Arc { .. }
            | Tool::Polygon { .. }
            | Tool::Slot { .. }
            | Tool::Ellipse { .. }
            | Tool::ByPoints { .. }
            | Tool::Spline { .. }
                if sketch_empty == Some(true) =>
            {
                self.ui_action(UiAction::ExitSketching);
            }
            // Escape takes back everything this Extend grew.
            Tool::Extend { from, .. } => {
                while self.session.undo_depth() > from && self.run("undo", json!({})).is_some() {}
                self.tool = Tool::Idle;
            }
            Tool::PickPlane { .. } => {
                self.pending_tool = None;
                self.tool = Tool::Idle;
            }
            // A tool holding a live result (Cancel / Done showing): Escape is Cancel, taking its step back.
            _ if self.is_live() => self.ui_action(UiAction::ToolCancel),
            _ => {
                self.tool = Tool::Idle;
            }
        }
    }

    pub fn delete_selection(&mut self) {
        // The picks of a saved Mirror step are lit on the model from before it: nothing there to delete.
        if self.edits_mirror_step() {
            return;
        }
        if let Some((sketch, index)) = self.selected_constraint.take() {
            let _ = self.run("delete_constraint", json!({ "sketch": sketch.0, "index": index }));
            return;
        }
        if !self.session.selection.is_empty() {
            // A face that can't be taken out says so in the banner's place, as the reference does (s24 matrix).
            if self.session.selection.iter().any(|p| matches!(p, Pick::Face { .. })) {
                if let Err(e) = self.session.execute("delete", &json!({})) {
                    let text = match e {
                        shapecraft_engine::EngineError::NotAvailable(m) | shapecraft_engine::EngineError::BadParams(m) => m,
                        other => other.to_string(),
                    };
                    self.notice = Some((text, self.now + 3.0));
                    return;
                }
            } else {
                let _ = self.run("delete", json!({}));
            }
            self.tool = Tool::Idle;
        }
    }
}

impl Workspace {
    /// Edit ▸ Copy (⌘C): remembers the selected bodies, construction planes and whole sketches (#37). The system
    /// clipboard gets a tag,
    /// so ⌘V pastes them only while nothing else has been copied since.
    pub(super) fn copy_items(&mut self) {
        let mut ids = Vec::new();
        for p in &self.session.selection {
            let id = match *p {
                Pick::Body { body } | Pick::Face { body, .. } | Pick::Edge { body, .. } => body,
                Pick::Plane { plane } => plane,
                Pick::Sketch { sketch } => sketch,
                _ => continue,
            };
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            self.toast("Select bodies or sketches to copy");
            return;
        }
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let tag = format!("ShapeCraft copy {nanos:x}: {}", ids.iter().map(|i| i.0.to_string()).collect::<Vec<_>>().join(","));
        self.clip_out = Some(tag.clone());
        let n = ids.len();
        self.clipboard = (ids, tag);
        self.cut_bodies.clear();
        self.toast(if n == 1 { "Copied 1 item".to_string() } else { format!("Copied {n} items") });
    }

    /// Edit ▸ Cut (⌘X): the picked bodies are copied as they are and deleted; Paste brings them back where they were,
    /// as new bodies (an Unlinked Copy step, so the History replays them without the originals).
    pub(super) fn cut_items(&mut self) {
        let mut ids: Vec<ItemId> = self.session.selection.iter().filter_map(Pick::body).collect();
        ids.dedup();
        if ids.is_empty() {
            self.toast("Select bodies to cut");
            return;
        }
        let mut kept = Vec::new();
        for id in &ids {
            let Some(b) = self.session.doc.body(*id) else { continue };
            let text = match &b.facets {
                Some(f) => Ok(f.to_text()),
                None => self.session.kernel.shape_to_text(&b.shape),
            };
            match text {
                Ok(t) => kept.push((id.0, t)),
                Err(_) => {
                    self.toast("These bodies can't be cut here; copy them instead");
                    return;
                }
            }
        }
        if self.run("delete", json!({ "items": ids.iter().map(|i| i.0).collect::<Vec<_>>() })).is_none() {
            return;
        }
        let n = kept.len();
        self.cut_bodies = kept;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let tag = format!("ShapeCraft cut {nanos:x}");
        self.clip_out = Some(tag.clone());
        self.clipboard = (Vec::new(), tag);
        self.toast(if n == 1 { "Cut 1 item".to_string() } else { format!("Cut {n} items") });
    }

    /// ⌘V with this text on the system clipboard: pastes when it is the tag of our last copy.
    pub(super) fn paste_text(&mut self, text: &str) -> bool {
        if !self.cut_bodies.is_empty() && text == self.clipboard.1 {
            self.paste_items();
            return true;
        }
        if self.clipboard.0.is_empty() || text != self.clipboard.1 {
            return false;
        }
        self.paste_items();
        true
    }

    /// Edit ▸ Paste: unlinked copies of what was copied, in place, selected (Move them from there).
    pub(super) fn paste_items(&mut self) {
        if !self.cut_bodies.is_empty() {
            if self.session.active_sketch.is_some() {
                self.ui_action(UiAction::ExitSketching);
            }
            self.tool = Tool::Idle;
            let frozen: Vec<serde_json::Value> = self.cut_bodies.iter().map(|(of, t)| json!([of, t])).collect();
            let n = frozen.len();
            if self.run("paste_bodies", json!({ "frozen": frozen })).is_some() {
                self.toast(if n == 1 { "Pasted in place: 1 item".to_string() } else { format!("Pasted in place: {n} items") });
            }
            return;
        }
        let doc = &self.session.doc;
        let ids: Vec<u64> =
            self.clipboard.0.iter().filter(|id| doc.body(**id).is_some() || doc.plane(**id).is_some()).map(|id| id.0).collect();
        let sketches: Vec<u64> = self.clipboard.0.iter().filter(|id| doc.sketch(**id).is_some()).map(|id| id.0).collect();
        if ids.is_empty() && sketches.is_empty() {
            self.toast(if self.clipboard.0.is_empty() { "Nothing copied yet" } else { "What was copied is gone" });
            return;
        }
        // Inside a sketch the copies would land in another one: leave it first, as the other modeling actions do.
        if self.session.active_sketch.is_some() && !sketches.is_empty() {
            self.ui_action(UiAction::ExitSketching);
        }
        self.tool = Tool::Idle;
        let mut n = 0;
        let mut picks = Vec::new();
        if !ids.is_empty() && self.run("translate", json!({ "items": ids, "by": [0, 0, 0], "copy": true, "linked": false })).is_some() {
            n += ids.len();
            picks.extend(self.session.selection.iter().copied());
        }
        for k in sketches {
            if self.run("duplicate_sketch", json!({ "sketch": k })).is_some() {
                n += 1;
                picks.extend(self.session.selection.iter().copied());
            }
        }
        // Everything pasted ends up picked, ready to Move.
        self.session.selection = picks;
        if n > 0 {
            self.toast(if n == 1 { "Pasted in place: 1 item".to_string() } else { format!("Pasted in place: {n} items") });
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod view_switches {
    use super::*;
    use crate::settings::Settings;

    fn workspace(settings: Settings) -> Workspace {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        Workspace::new(shapecraft_engine::Session::new(kernel, "View"), settings)
    }

    fn switches(s: &Settings) -> (bool, bool, bool) {
        (s.show_grid, s.show_axes, s.show_pinned)
    }

    /// Show Grid, World Axes and Pinned Measurements carry over to the next project and the next start.
    #[test]
    fn grid_axes_and_pinned_are_remembered() {
        let mut ws = workspace(Settings::default());
        assert_eq!(switches(&ws.settings), (false, true, true), "a first run");
        for a in [UiAction::ToggleGrid, UiAction::ToggleAxes, UiAction::TogglePinned] {
            ws.ui_action(a);
        }
        assert_eq!(switches(&ws.settings), (true, false, false));
        let dir = std::env::temp_dir().join(format!("shapecraft-view-switches-{}", std::process::id()));
        let path = dir.join("settings.json");
        ws.settings.save(&path).unwrap();
        let next = workspace(Settings::load(&path));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(switches(&next.settings), (true, false, false));
    }

    #[test]
    fn escape_before_the_second_rectangle_click_leaves_no_sketch_step() {
        let mut ws = workspace(Settings::default());
        let depth = ws.session.undo_depth();
        for _ in 0..2 {
            assert!(ws.start_sketch_on(serde_json::json!({"plane":"xy"})));
            ws.tool = Tool::Rectangle { first: Some(glam::DVec2::ZERO) };
            ws.escape();
            assert!(ws.session.active_sketch.is_none());
            assert!(ws.session.doc.sketches.is_empty());
            assert!(ws.session.doc.history.is_empty());
            assert_eq!(ws.session.undo_depth(), depth);
        }
        assert!(ws.start_sketch_on(serde_json::json!({"plane":"xy"})));
        assert!(ws.run("rectangle", serde_json::json!({"corner":[0,0],"opposite":[10,5]})).is_some());
        ws.tool = Tool::Rectangle { first: Some(glam::DVec2::ZERO) };
        ws.escape();
        assert_eq!(ws.session.doc.history.len(), 1);
        assert_eq!(ws.session.doc.sketches[0].name, "Sketch 01");
        assert_eq!(ws.session.doc.sketches[0].entities.len(), 4);
    }

    /// Show Hidden Edges starts off in every project.
    #[test]
    fn hidden_edges_are_not_remembered() {
        let mut ws = workspace(Settings::default());
        ws.ui_action(UiAction::ToggleHiddenEdges);
        assert!(ws.view_opts.hidden_edges);
        assert_eq!(ws.settings, Settings::default());
        assert!(!workspace(ws.settings.clone()).view_opts.hidden_edges);
    }

    fn frame(ctx: &egui::Context, ws: &mut Workspace, time: f64) -> egui::FullOutput {
        let screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1400.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, time: Some(time), ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        out
    }

    /// Picked after the app sat idle, the grid still shows for its full time, then goes with no switch touched.
    #[test]
    fn a_grid_position_shows_for_a_moment() {
        let off = Settings { show_grid: false, show_axes: false, ..Settings::default() };
        let mut ws = workspace(off.clone());
        let ctx = egui::Context::default();
        // Until it has settled: egui asks for its first frames again by itself.
        for k in 0..120 {
            frame(&ctx, &mut ws, f64::from(k) / 60.0);
        }
        ws.ui_action(UiAction::GridPosition(2));
        let out = frame(&ctx, &mut ws, 60.0);
        assert_eq!(ws.grid_plane, 2);
        assert!(ws.grid_flashing());
        let again = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(again <= std::time::Duration::from_secs_f64(0.45), "draws again by itself: {again:?}");
        frame(&ctx, &mut ws, 60.4);
        assert!(ws.grid_flashing());
        frame(&ctx, &mut ws, 60.46);
        assert!(!ws.grid_flashing());
        assert_eq!(ws.settings, off);
    }

    #[test]
    fn a_second_pick_starts_the_time_over() {
        let mut ws = workspace(Settings::default());
        let ctx = egui::Context::default();
        ws.ui_action(UiAction::GridPosition(1));
        frame(&ctx, &mut ws, 10.0);
        ws.ui_action(UiAction::GridPosition(2));
        frame(&ctx, &mut ws, 10.3);
        frame(&ctx, &mut ws, 10.7);
        assert!(ws.grid_flashing());
        frame(&ctx, &mut ws, 10.76);
        assert!(!ws.grid_flashing());
    }

    #[test]
    fn switches_that_are_on_stay_on() {
        let on = Settings { show_grid: true, show_axes: true, ..Settings::default() };
        let mut ws = workspace(on.clone());
        let ctx = egui::Context::default();
        ws.ui_action(UiAction::GridPosition(1));
        frame(&ctx, &mut ws, 10.0);
        frame(&ctx, &mut ws, 10.5);
        assert_eq!((ws.grid_plane, ws.grid_flashing()), (1, false));
        assert_eq!(ws.settings, on);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod align_then_slide {
    use super::*;
    use shapecraft_doc::Pick;

    /// K23 (as observed in 26.230): once the target is picked, Align shows the Move gizmo in the target's plane at
    /// once; its arrows and turn change the Align step itself, and Done ends with that one step and nothing picked.
    #[test]
    /// Translate (DavidB63, Discord): the part's corners, edge middles and the centers of its faces in view are its
    /// snap points; from the start point the part follows the aim (a preview, no step), see-through where it was;
    /// Done moves it in one step.
    fn translate_shows_its_snap_points_and_follows_the_aim() {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "Translate"), crate::settings::Settings::default());
        let s = &mut ws.session;
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        s.active_sketch = None;
        let body = s.doc.bodies.last().unwrap().id;
        let undo = s.undo_depth();
        s.selection = vec![Pick::Body { body }];
        ws.start_tool(crate::workspace::toolbar::ToolKind::Translate);
        let Tool::Translate { dots, .. } = &ws.tool else { panic!("Translate, not {:?}", ws.tool.hint()) };
        // 8 corners, 12 edge middles, 6 face centers.
        assert_eq!(dots.len(), 26, "{dots:?}");
        assert!(dots.iter().any(|(p, ns)| p.distance(glam::DVec3::new(5.0, 10.0, 5.0)) < 1e-6 && ns.len() == 1), "the top's center");
        let shown = ws.dots_in_view(dots).count();
        assert!(shown > 0 && shown < 26, "only the points on faces in view: {shown}");
        if let Tool::Translate { from, aim, .. } = &mut ws.tool {
            *from = Some(glam::DVec3::ZERO);
            *aim = Some(glam::DVec3::new(30.0, 0.0, 0.0));
        }
        ws.cursor = None;
        ws.update_preview();
        assert!(ws.has_live_preview(), "the part follows the aim");
        assert_eq!(ws.session.undo_depth(), undo, "a preview, not a step");
        let shown = ws.shown_doc();
        let ghost = shown.body(Workspace::before_id(body)).expect("the part where it was, see-through");
        assert!(ghost.mesh.positions.iter().all(|p| p[0] <= 10.0 + 1e-4), "the ghost stays put");
        let moved = shown.body(body).unwrap();
        assert!(moved.mesh.positions.iter().all(|p| p[0] >= 30.0 - 1e-4), "the part 30 mm along");
        drop(shown);
        assert!(ws.pick_doc().body(body).unwrap().mesh.positions.iter().all(|p| p[0] <= 10.0 + 1e-4), "picking sees the part where it is");
        if let Tool::Translate { to, .. } = &mut ws.tool {
            *to = Some(glam::DVec3::new(30.0, 0.0, 0.0));
        }
        assert!(ws.done_ready(), "Done shows once the end is in");
        ws.ui_action(UiAction::ToolDone);
        assert_eq!(ws.session.undo_depth(), undo + 1, "one step");
        let b = ws.session.doc.body(body).unwrap();
        let bb = shapecraft_engine::cmd::body_box(&ws.session, b).unwrap();
        assert!((bb.min.x - 30.0).abs() < 1e-6, "moved 30 mm: {}", bb.min.x);
    }

    /// Translate's end snaps to the middle of the face under the pointer, whichever body's, and to a hole's center on
    /// it (DavidB63): clicked a few pixels off, the item lands exactly there.
    #[test]
    fn translate_ends_on_the_middle_of_a_face() {
        use egui::{Event, Modifiers, PointerButton, pos2};
        use glam::DVec3;
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "Middle"), crate::settings::Settings::default());
        let s = &mut ws.session;
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 10, "width": 10, "height": 10})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [60, 0, 0], "length": 44, "width": 36, "height": 20})).unwrap();
        s.execute(
            "primitive",
            &json!({"kind": "cylinder", "at": [70, 7, 12], "diameter": 8, "height": 20, "result": "subtract", "from": [2]}),
        )
        .unwrap();
        let (small, big) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
        let ctx = egui::Context::default();
        let run_at = |ws: &mut Workspace, events: Vec<Event>, time: Option<f64>| {
            let screen_rect = Some(egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(1600.0, 900.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, time, ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        let run = |ws: &mut Workspace, events: Vec<Event>| run_at(ws, events, None);
        run(&mut ws, Vec::new());
        // The panels beside the view settle first, so that no button lies over the clicks.
        run_at(&mut ws, Vec::new(), Some(2.0));
        ws.camera.fit(DVec3::new(-10.0, -20.0, 0.0), DVec3::new(90.0, 20.0, 20.0));
        let bounds = |ws: &Workspace| shapecraft_engine::cmd::body_box(&ws.session, ws.session.doc.body(small).unwrap()).unwrap();
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        for end in [DVec3::new(60.0, 0.0, 20.0), DVec3::new(70.0, 7.0, 20.0)] {
            let start = bounds(&ws).min;
            ws.anim = None;
            ws.tool = Tool::Idle;
            ws.session.selection = vec![Pick::Body { body: small }];
            ws.start_tool(crate::workspace::toolbar::ToolKind::Translate);
            let from = ws.to_screen(DVec3::new(start.x, start.y, start.z + 10.0)).unwrap();
            // The face's middle is moved a little by the hole in it.
            let end = if end.x == 60.0 {
                let Some((Pick::Face { body, face }, _)) = ws.pick_at(ws.to_screen(end).unwrap()) else { panic!("no face") };
                assert_eq!(body, big);
                let shape = &ws.session.doc.body(big).unwrap().shape;
                ws.session.kernel.measure(shape, shapecraft_kernel::SubShape::Face(face)).unwrap().1
            } else {
                end
            };
            let to = ws.to_screen(end).unwrap() + egui::vec2(5.0, -4.0);
            for at in [from, to] {
                run(&mut ws, vec![Event::PointerMoved(at)]);
                run(&mut ws, vec![button(at, true)]);
                run(&mut ws, vec![button(at, false)]);
            }
            let Tool::Translate { to: Some(at), .. } = &ws.tool else { panic!("{:?}", ws.tool.hint()) };
            assert!(at.distance(end) < 1e-3, "{at} for {end}");
            ws.ui_action(UiAction::ToolDone);
            let now = bounds(&ws).min;
            let want = end - DVec3::new(0.0, 0.0, 10.0);
            assert!(now.distance(want) < 1e-3, "{now} for {want}");
            ws.session.execute("undo", &json!({})).unwrap();
        }
    }

    /// A whole sketch picked: Translate takes it by one of its points to a corner of a body, plane and all.
    #[test]
    fn translate_puts_a_sketch_on_a_bodys_corner() {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "Place"), crate::settings::Settings::default());
        let s = &mut ws.session;
        s.execute("primitive", &json!({"kind": "box", "at": [30, 0, 0], "length": 20, "width": 20, "height": 12})).unwrap();
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [-30, -30], "opposite": [-20, -22]})).unwrap();
        let sketch = s.active_sketch.unwrap();
        s.execute("exit_sketching", &json!({})).unwrap();
        s.selection = vec![Pick::Sketch { sketch }];
        ws.settings.animate_camera = false;
        let ctx = egui::Context::default();
        for view in [None, Some(shapecraft_render::StandardView::Default)] {
            if let Some(v) = view {
                ws.standard_view(v);
            }
            let screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        }
        ws.start_tool(crate::workspace::toolbar::ToolKind::Translate);
        let Tool::Translate { dots, .. } = &ws.tool else { panic!("Translate, not {:?}", ws.tool) };
        let from = glam::DVec3::new(-30.0, -30.0, 0.0);
        assert!(dots.iter().any(|(p, _)| p.distance(from) < 1e-6), "{dots:?}");
        let to = glam::DVec3::new(20.0, -10.0, 12.0);
        let near = |ws: &Workspace, p| ws.to_screen(p).unwrap() + egui::vec2(3.0, 2.0);
        let dots = dots.clone();
        let (f, t) = (ws.translate_snap(near(&ws, from), &dots).unwrap(), ws.translate_snap(near(&ws, to), &dots).unwrap());
        assert!(f.distance(from) < 1e-6 && t.distance(to) < 1e-6, "{f} to {t}");
        if let Tool::Translate { from, to, .. } = &mut ws.tool {
            (*from, *to) = (Some(f), Some(t));
        }
        let undo = ws.session.undo_depth();
        ws.ui_action(UiAction::ToolDone);
        assert_eq!(ws.session.undo_depth(), undo + 1, "one step");
        let sk = ws.session.doc.sketch(sketch).unwrap();
        assert!((sk.plane.origin - (to - from)).length() < 1e-6 && sk.entities.len() == 4, "{:?}", sk.plane);
        assert_eq!(ws.session.selection, [Pick::Sketch { sketch }]);
        // The step replays and a copy leaves the first where it is.
        ws.session.execute("translate", &json!({"items": [sketch.0], "by": [0, 0, 5], "copy": true})).unwrap();
        assert_eq!(ws.session.doc.sketches.len(), 2);
        assert!((ws.session.doc.sketches[1].plane.origin.z - 17.0).abs() < 1e-6);
    }

    /// #205: Scale on one round wall works on that wall (not the whole body), about its axis; on a tube's inner rim
    /// it widens the hole at the top.
    #[test]
    fn scale_takes_a_round_wall_and_a_hole_rim() {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "Tube"), crate::settings::Settings::default());
        let s = &mut ws.session;
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 40})).unwrap();
        s.execute(
            "primitive",
            &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 30, "height": 40, "result": "subtract", "from": [1]}),
        )
        .unwrap();
        let body = s.doc.bodies[0].id;
        let shape = s.doc.bodies[0].shape.clone();
        let wall = (0..s.kernel.face_count(&shape).unwrap())
            .find(|f| {
                s.kernel.face_plane(&shape, *f).unwrap().is_none()
                    && s.kernel.measure(&shape, shapecraft_kernel::SubShape::Face(*f)).unwrap().0 > 4000.0
            })
            .unwrap();
        s.execute("select", &json!({"picks": [{"kind": "face", "body": body.0, "face": wall}]})).unwrap();
        ws.start_tool(crate::workspace::toolbar::ToolKind::Scale);
        let Tool::Scale(t) = &mut ws.tool else { panic!("Scale, not {:?}", ws.tool.hint()) };
        assert_eq!(t.face, Some((body, wall)), "the wall itself");
        assert!(t.pivot.x.abs() < 1e-6 && t.pivot.y.abs() < 1e-6, "on the axis: {:?}", t.pivot);
        t.factor = 1.2;
        ws.commit_tool();
        let bb = shapecraft_engine::cmd::body_box(&ws.session, ws.session.doc.body(body).unwrap()).unwrap();
        assert!((bb.max.x - 24.0).abs() < 1e-3 && (bb.max.z - 40.0).abs() < 1e-6, "{bb:?}");

        // The inner top rim.
        ws.session.execute("undo", &json!({})).unwrap();
        let shape = ws.session.doc.bodies[0].shape.clone();
        let k = &ws.session.kernel;
        let rim = (0..k.edge_count(&shape).unwrap())
            .find(|e| {
                matches!(k.edge_curve(&shape, *e).unwrap(), shapecraft_kernel::EdgeCurve::Circle { center, radius, .. }
                    if center.z > 39.9 && (radius - 15.0).abs() < 1e-6)
            })
            .unwrap();
        ws.session.execute("select", &json!({"picks": [{"kind": "edge", "body": body.0, "edge": rim}]})).unwrap();
        ws.start_tool(crate::workspace::toolbar::ToolKind::Scale);
        let Tool::Scale(t) = &mut ws.tool else { panic!("Scale, not {:?}", ws.tool.hint()) };
        assert_eq!(t.edge, Some((body, rim)));
        t.factor = 1.2;
        ws.commit_tool();
        let v = ws.session.execute("inspect", &json!({})).unwrap().value["bodies"][0]["volume_mm3"].as_f64().unwrap();
        let pi = std::f64::consts::PI;
        let want = pi * 400.0 * 40.0 - pi * 40.0 / 3.0 * (225.0 + 270.0 + 324.0);
        assert!((v / want - 1.0).abs() < 1e-3, "{v} vs {want}");
    }

    /// Non-uniform Scale on a tube's outer wall (as observed): the X handle at 1.5 turns the wall into an ellipse
    /// 60 across X and 40 across Y, the hole and the height as they were; the Z handle (along the wall) at 1.5 makes
    /// the tube 1.5 times as tall about the wall's middle.
    #[test]
    fn non_uniform_scale_turns_a_round_wall_oval() {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "Tube"), crate::settings::Settings::default());
        let s = &mut ws.session;
        s.execute("primitive", &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 40, "height": 40})).unwrap();
        s.execute(
            "primitive",
            &json!({"kind": "cylinder", "at": [0, 0, 0], "diameter": 30, "height": 40, "result": "subtract", "from": [1]}),
        )
        .unwrap();
        let body = s.doc.bodies[0].id;
        let shape = s.doc.bodies[0].shape.clone();
        let wall = (0..s.kernel.face_count(&shape).unwrap())
            .find(|f| {
                s.kernel.face_plane(&shape, *f).unwrap().is_none() && s.face_radius(body, *f).is_some_and(|r| (r - 20.0).abs() < 1e-6)
            })
            .unwrap();
        let mut scale = |ws: &mut Workspace, axis: usize| {
            ws.session.execute("select", &json!({"picks": [{"kind": "face", "body": body.0, "face": wall}]})).unwrap();
            ws.start_tool(crate::workspace::toolbar::ToolKind::ScaleNonUniform);
            let Tool::Scale(t) = &mut ws.tool else { panic!("Scale, not {:?}", ws.tool.hint()) };
            assert!(!t.uniform);
            t.handle = crate::workspace::tools::Handle::Arrow(axis);
            ws.numeric = Some("1.5".into());
            ws.commit_tool();
            ws.tool = Tool::Idle;
            shapecraft_engine::cmd::body_box(&ws.session, ws.session.doc.body(body).unwrap()).unwrap()
        };
        let bb = scale(&mut ws, 0);
        assert!((bb.max.x - 30.0).abs() < 1e-3 && (bb.max.y - 20.0).abs() < 1e-3, "an ellipse 60 × 40: {bb:?}");
        assert!(bb.min.z.abs() < 1e-6 && (bb.max.z - 40.0).abs() < 1e-6, "the height stays: {bb:?}");
        let v = ws.session.execute("inspect", &json!({})).unwrap().value["bodies"][0]["volume_mm3"].as_f64().unwrap();
        let want = std::f64::consts::PI * 40.0 * (30.0 * 20.0 - 225.0);
        assert!((v / want - 1.0).abs() < 1e-3, "{v} vs {want}");
        ws.session.execute("undo", &json!({})).unwrap();
        let bb = scale(&mut ws, 2);
        assert!((bb.min.z + 10.0).abs() < 1e-3 && (bb.max.z - 50.0).abs() < 1e-3, "60 tall about the middle: {bb:?}");
        assert!((bb.max.x - 20.0).abs() < 1e-3, "as wide as it was: {bb:?}");
        let v = ws.session.execute("inspect", &json!({})).unwrap().value["bodies"][0]["volume_mm3"].as_f64().unwrap();
        let want = std::f64::consts::PI * 60.0 * (400.0 - 225.0);
        assert!((v / want - 1.0).abs() < 1e-3, "{v} vs {want}");
    }

    /// #202: walls of two tubes picked: Move/Rotate moves those faces on both bodies (the bodies stay), and Offset
    /// Face offsets both, each one step.
    #[test]
    fn faces_of_two_bodies_move_and_offset_together() {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "Tubes"), crate::settings::Settings::default());
        for x in [0, 60] {
            let s = &mut ws.session;
            s.execute("primitive", &json!({"kind": "cylinder", "at": [x, 0, 0], "diameter": 40, "height": 40})).unwrap();
            let id = s.doc.bodies.last().unwrap().id.0;
            s.execute(
                "primitive",
                &json!({"kind": "cylinder", "at": [x, 0, 0], "diameter": 30, "height": 40, "result": "subtract", "from": [id]}),
            )
            .unwrap();
        }
        let pick_walls = |ws: &mut Workspace| {
            let s = &mut ws.session;
            let picks: Vec<_> = (0..2)
                .map(|i| {
                    let shape = &s.doc.bodies[i].shape;
                    let f = (0..s.kernel.face_count(shape).unwrap())
                        .find(|f| {
                            s.kernel.face_plane(shape, *f).unwrap().is_none()
                                && s.kernel.measure(shape, shapecraft_kernel::SubShape::Face(*f)).unwrap().0 > 4000.0
                        })
                        .unwrap();
                    json!({"kind": "face", "body": s.doc.bodies[i].id.0, "face": f})
                })
                .collect();
            s.execute("select", &json!({"picks": picks})).unwrap();
        };
        let top = |ws: &Workspace, i: usize| ws.session.kernel.bounds(&ws.session.doc.bodies[i].shape).unwrap();
        pick_walls(&mut ws);
        ws.start_tool(crate::workspace::toolbar::ToolKind::Move);
        let Tool::Move(t) = &mut ws.tool else { panic!("the gizmo at once, not {:?}", ws.tool.hint()) };
        assert!(t.faces.is_some() && t.more.len() == 1 && t.items.is_empty(), "both bodies' faces, no whole bodies");
        t.handle = tools::Handle::Arrow(2);
        t.value = 10.0;
        let undo = ws.session.undo_depth();
        ws.commit_tool();
        for i in 0..2 {
            let bb = top(&ws, i);
            assert!((bb.max.z - 50.0).abs() < 1e-3 && bb.min.z.abs() < 1e-3, "body {i}'s wall slid up, the body stayed: {bb:?}");
        }
        assert_eq!(ws.session.undo_depth(), undo + 1, "one step");
        while ws.session.undo_depth() > undo {
            ws.session.execute("undo", &json!({})).unwrap();
        }
        ws.tool = Tool::Idle;

        pick_walls(&mut ws);
        ws.start_tool(crate::workspace::toolbar::ToolKind::OffsetFace);
        let Tool::OffsetFace(t) = &mut ws.tool else { panic!("Offset Face, not {:?}", ws.tool.hint()) };
        assert_eq!(t.more.len(), 1);
        t.distance = -2.0;
        ws.commit_tool();
        for i in 0..2 {
            let bb = top(&ws, i);
            assert!((bb.max.y - 18.0).abs() < 1e-3, "body {i} 36 across: {bb:?}");
        }
    }

    #[test]
    fn align_shows_its_gizmo_and_slides_in_one_step() {
        let kernel = std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut ws = Workspace::new(shapecraft_engine::Session::new(kernel, "Align"), crate::settings::Settings::default());
        let s = &mut ws.session;
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        s.active_sketch = None;
        let body = s.doc.bodies.last().unwrap().id;
        let shape = s.doc.body(body).unwrap().shape.clone();
        let n = s.kernel.face_count(&shape).unwrap() as u32;
        // A side face (its normal along X): aligned to the world XY plane it lies flat.
        let face = (0..n).find(|&f| s.kernel.face_plane(&shape, f).ok().flatten().is_some_and(|p| p.normal.x.abs() > 0.99)).unwrap();
        let undo = s.undo_depth();
        let to = json!({ "world": "xy" });
        let params = json!({ "from": { "body": body.0, "face": face }, "to": to, "items": [body.0], "flip": false });
        assert!(ws.run_live("align", params, false));
        let al = tools::AlignLive {
            items: vec![body],
            from: (body, face),
            from_at: None,
            to,
            flip: false,
            edge: false,
            slide: glam::DVec3::ZERO,
            turn: 0.0,
        };
        ws.align_gizmo(al);
        let Tool::Move(t) = &ws.tool else { panic!("the gizmo after the target, not {:?}", ws.tool.hint()) };
        assert!(t.align.is_some() && !t.copies(), "Align's gizmo, without Copy");
        assert!(t.frame.planar && t.frame.axes[2].z.abs() > 0.99, "arrows in the target's plane: {:?}", t.frame.axes);
        assert_eq!(ws.tool.hint().map(|h| h.0), Some("Align"));
        assert!(ws.done_ready(), "Done shows");
        let x = |ws: &Workspace| ws.session.doc.body(body).and_then(|b| shapecraft_engine::cmd::body_box(&ws.session, b).ok()).unwrap();
        let before = x(&ws);
        // Pull the first arrow 7 mm, then turn a quarter: both stay in the Align step.
        if let Tool::Move(t) = &mut ws.tool {
            t.handle = tools::Handle::Arrow(0);
            t.value = 7.0;
        }
        ws.commit_tool();
        let along = if let Tool::Move(t) = &ws.tool { t.frame.axes[0] } else { panic!() };
        let moved = x(&ws);
        assert!(((moved.min - before.min) - along * 7.0).length() < 1e-6, "slid 7 mm along the arrow");
        assert_eq!(ws.session.undo_depth(), undo + 1, "still the one step");
        // Another handle carries on in the same step.
        assert!(ws.take_move_handle_for_test(tools::Handle::Ring(2)));
        if let Tool::Move(t) = &mut ws.tool {
            t.value = 90.0;
        }
        ws.commit_tool();
        let turned = x(&ws);
        let (a, b) = (moved.max - moved.min, turned.max - turned.min);
        assert!((a.x - b.y).abs() < 1e-6 && (a.y - b.x).abs() < 1e-6, "turned a quarter: {a} → {b}");
        assert_eq!(ws.session.undo_depth(), undo + 1, "still the one step");
        ws.ui_action(UiAction::ToolDone);
        assert!(matches!(ws.tool, Tool::Idle), "Done ends it, not {:?}", ws.tool.hint());
        assert!(ws.session.selection.is_empty(), "nothing picked after Done");
        assert_eq!(ws.session.undo_depth(), undo + 1, "one Align step");
        assert!(!ws.session.selection.contains(&Pick::Body { body }));
    }
}

impl Workspace {
    /// Isolate these items (a folder stands for what's in it): everything else hides until Isolate is turned off, and
    /// what's made meanwhile shows too. A short "Isolation Mode ON" note says so.
    pub(crate) fn isolate(&mut self, ids: Vec<ItemId>) {
        let doc = &self.session.doc;
        let ids = ids.into_iter().flat_map(|i| if doc.folder(i).is_some() { doc.folder_items_deep(i) } else { vec![i] }).collect();
        self.isolated_before = doc.next_id();
        self.isolated = Some(ids);
        self.toast("Isolation Mode ON");
    }

    /// Whether isolating leaves the item on screen: always when not isolating; a folder, when anything in it stays.
    pub(crate) fn isolation_shows(&self, id: ItemId) -> bool {
        let Some(ids) = &self.isolated else { return true };
        let stays = |i: &ItemId| i.0 >= self.isolated_before || ids.contains(i);
        if self.session.doc.folder(id).is_some() { self.session.doc.folder_items_deep(id).iter().any(stays) } else { stays(&id) }
    }

    /// Show/Hide on items. While isolating, an item outside the isolation joins it instead, so it shows (as observed,
    /// #157: it used to end the isolation); the others show or hide as usual.
    pub(crate) fn show_hide_items(&mut self, items: Vec<ItemId>) {
        let joining: Vec<ItemId> = match &self.isolated {
            Some(_) => items.iter().copied().filter(|i| !self.isolation_shows(*i)).collect(),
            None => Vec::new(),
        };
        let rest: Vec<u64> = items.iter().filter(|i| !joining.contains(i)).map(|i| i.0).collect();
        if let Some(iso) = &mut self.isolated {
            let doc = &self.session.doc;
            iso.extend(joining.iter().flat_map(|i| if doc.folder(*i).is_some() { doc.folder_items_deep(*i) } else { vec![*i] }));
        }
        // A joining item that was hidden on its own shows too.
        let hidden: Vec<u64> = joining.iter().filter(|i| !self.session.doc.item_shown(**i)).map(|i| i.0).collect();
        if !hidden.is_empty() {
            let _ = self.run("show_hide", serde_json::json!({ "items": hidden }));
        }
        if !rest.is_empty() {
            let _ = self.run("show_hide", serde_json::json!({ "items": rest }));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod isolate_tests {
    use super::*;
    use std::sync::Arc;

    /// #157, as observed: while isolating, Show/Hide on a body outside the isolation adds it (it used to end the
    /// isolation), and Isolate turned off shows everything again.
    #[test]
    fn show_hide_adds_a_body_to_the_isolation() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Isolate");
        for x in [0, 40, 80] {
            s.execute("primitive", &serde_json::json!({"kind": "box", "at": [x, 0, 0], "length": 20, "width": 20, "height": 20})).unwrap();
        }
        let ids: Vec<ItemId> = s.doc.bodies.iter().map(|b| b.id).collect();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.session.selection = vec![Pick::Body { body: ids[0] }];
        ws.ui_action(UiAction::Isolate);
        assert_eq!(ws.isolated.as_deref(), Some(&ids[..1]));
        ws.show_hide_items(vec![ids[1]]);
        assert_eq!(ws.isolated.as_deref(), Some(&ids[..2]), "the second box joins");
        assert!(ws.session.doc.bodies.iter().all(|b| b.visible), "nothing was hidden on its own");
        ws.ui_action(UiAction::Isolate);
        assert!(ws.isolated.is_none(), "Isolate again ends it");
    }

    /// Any item can be isolated, not only a body: a sketch and a folder here. What's made meanwhile shows.
    #[test]
    fn sketches_and_folders_isolate_too() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Isolate");
        let cube = |s: &mut shapecraft_engine::Session, x: i32| {
            let at = serde_json::json!({"kind": "box", "at": [x, 0, 0], "length": 20, "width": 20, "height": 20});
            s.execute("primitive", &at).unwrap();
            s.doc.bodies.last().unwrap().id
        };
        let (a, b) = (cube(&mut s, 0), cube(&mut s, 40));
        s.execute("sketch", &serde_json::json!({"plane": "xy"})).unwrap();
        s.execute("circle", &serde_json::json!({"center": [0, 60], "radius": 4})).unwrap();
        s.execute("exit_sketching", &serde_json::json!({})).unwrap();
        let k = s.doc.sketches[0].id;
        s.execute("new_folder", &serde_json::json!({"items": [b.0]})).unwrap();
        let folder = s.doc.folders[0].id;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let shown = |ws: &Workspace| {
            let d = ws.shown_doc();
            [d.body(a).unwrap().visible, d.body(b).unwrap().visible, d.sketch(k).unwrap().visible]
        };
        ws.isolate(vec![k]);
        assert_eq!(shown(&ws), [false, false, true]);
        assert!(!ws.isolation_shows(folder));
        let c = cube(&mut ws.session, 80);
        assert!(ws.shown_doc().body(c).unwrap().visible, "made while isolating");
        ws.isolated = None;
        ws.isolate(vec![folder]);
        assert_eq!(shown(&ws), [false, true, false]);
        assert!(ws.isolation_shows(folder) && !ws.isolation_shows(c));
        // Zoom to frames any of them.
        let (lo, hi) = ws.session.doc.item_bounds(folder).unwrap();
        assert!((hi.x - lo.x - 20.0).abs() < 1e-3 && (lo.x - 30.0).abs() < 1e-3, "{lo} {hi}");
        let (lo, hi) = ws.session.doc.item_bounds(k).unwrap();
        assert!((hi.y - lo.y - 8.0).abs() < 0.1, "{lo} {hi}");
    }
}
