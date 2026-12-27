//! The modeling workspace: title bar, Items and History sidebars, the viewport with its floating
//! toolbar and right-hand controls, and the interactive tools.
//!
//! This file holds the `Workspace` state, `new` and the per-frame `ui`. Its other methods are grouped by topic:
//! `actions` (toolbar and menu actions, Escape, Delete), `start_tool`, `sketch`, `camera`, `commands` (running
//! commands, live steps, the live preview) and `keys`; drawing lives in `panels` and `viewport`.

mod actions;
mod annotate;
mod area;
mod area_seen;
mod badges;
mod calibrate;
mod camera;
mod commands;
mod constraints;
mod decals;
pub(crate) mod drawings;
pub mod export;
mod history;
pub mod import_prefs;
pub mod import_project;
mod importing;
mod keys;
mod lights_ui;
mod measure;
mod numpad;
mod panels;
mod popover;
pub(crate) mod prefs;
pub(crate) mod print;
mod section;
mod sheet_views;
mod shortcuts;
mod shot_dialog;
mod sketch;
pub mod slicers;
mod start_tool;
pub(crate) mod step_card;
mod step_picks;
mod timeline;
pub mod toolbar;
mod tools;
mod tour;
pub mod tutorial;
pub(crate) mod video_dialog;
mod viewport;
mod visual;
mod walkthrough;
mod working;

use std::sync::Arc;

use egui::{Pos2, Rect, pos2, vec2};
use glam::{DVec2, DVec3};
use serde_json::{Value, json};
use shapecraft_doc::{ItemId, Pick};

/// Extrude's automatic Result for (revision, sketch, regions): the side of the plane its body is on.
pub(crate) type ExtrudeAuto = (u64, ItemId, Vec<u32>, Option<f64>);
use shapecraft_engine::Session;
use shapecraft_kernel::Kernel;
use shapecraft_render::{Camera, StandardView};

pub(crate) use panels::select_all;
use toolbar::{Action, Category, ToolKind};
pub use tools::Tool;
pub use tour::TourKind;
pub use viewport::ViewportGpu;
pub(crate) use viewport::unmix;

use crate::theme::Tokens;

/// A camera move in progress (view changes and sketch-plane focus animate).
#[derive(Clone, Copy)]
pub(crate) struct Anim {
    from: Camera,
    to: Camera,
    start: f64,
    duration: f64,
    /// Fancy animations: it eases on a spring that runs a hair past and settles (`crate::motion::settle`).
    settle: bool,
}

pub struct Toast {
    pub text: String,
    pub until: f64,
    /// When it went up (with the text, it names the toast while it's shown).
    pub since: f64,
    /// A failed step's message carries what failed, and a Report… button.
    pub failure: Option<shapecraft_report::draft::Failure>,
}

/// The small prompt that makes a variable the value box used before it existed: its name, the value typed for
/// it, its type, where it opens, and why the value didn't work.
#[derive(Clone, Debug)]
pub struct VarCreate {
    pub name: String,
    pub value: String,
    pub kind: shapecraft_doc::VarKind,
    pub at: Pos2,
    pub error: Option<String>,
    /// The value field has had the keyboard handed to it once.
    pub focused: bool,
}

pub struct Search {
    pub query: String,
    pub at: Pos2,
    pub selected: usize,
    pub opened_frame: bool,
    /// Opened by Return with nothing to finish: it sits at the pointer (`at`), not centred (26.202, s36).
    pub at_pointer: bool,
}

/// Which right-column popover is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightPop {
    Display,
    Snap,
    Units,
    View,
}

/// The Snap popover's switches (all on by default, as observed).
#[derive(Clone, Copy, Debug)]
pub struct SnapOptions {
    pub grid: bool,
    pub guide_lines: bool,
    pub guide_points: bool,
    pub points_3d: bool,
    pub distant_edges: bool,
    pub show_guide_points: bool,
    pub hints: bool,
}

impl Default for SnapOptions {
    fn default() -> Self {
        Self {
            grid: true,
            guide_lines: true,
            guide_points: true,
            points_3d: true,
            distant_edges: true,
            show_guide_points: true,
            hints: true,
        }
    }
}

/// How long a picked Grid Position shows the grid and the axes when they're off (measured: 0.45 s, no fade).
const GRID_FLASH_S: f64 = 0.45;

/// Viewport display options that start over with each project (edges on by default). The grid, the
/// axes and the pinned measurements are in [`crate::settings::Settings`], kept for every project.
#[derive(Clone, Copy, Debug)]
pub struct ViewOptions {
    pub edges: bool,
    pub hidden_edges: bool,
    /// Pictures placed in the scene (the Display Modes popover's Show Decals).
    pub decals: bool,
    /// View ▸ Show Sketches: off (the default) hides sketches in the Visualized look only; while
    /// modeling a sketch shows by its own eye either way.
    pub sketches: bool,
    /// Display Modes ▸ Curve Analysis ▸ Show Curvature Combs: a comb on every curved sketch curve shown.
    pub combs: bool,
    /// The combs' Scale (how long the teeth are) and Density (how close together), 0.1–3×.
    pub comb_scale: f64,
    pub comb_density: f64,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self { edges: true, hidden_edges: false, decals: true, sketches: false, combs: false, comb_scale: 1.0, comb_density: 1.0 }
    }
}

/// The Items sidebar's width limits (measured, L07).
const ITEMS_MIN_W: f32 = 200.0;
/// The Items column on a touch screen, 276 pt wide.
const ITEMS_TOUCH_W: f32 = 276.0;
/// The phone's corner title (home and the name), from the top of the screen to where the left column starts.
pub(crate) const COMPACT_TITLE_H: f32 = 70.0;
const ITEMS_MAX_W: f32 = 500.0;

/// Keyboard Shortcuts being customised: the keys changed so far (label, keys) and the row taking a key.
pub type KeyEdits = (Vec<(String, String)>, Option<String>);

/// A Variables dialog row: name, value, the name before editing, and the kind.
pub(crate) type VariableRow = (String, String, Option<String>, shapecraft_doc::VarKind);

/// The `variants` key of Move/Rotate's Auto-orientation (1 = off).
pub(crate) const AUTO_ORIENT: &str = "Move Auto-orientation";

pub struct Workspace {
    pub session: Session,
    /// The Drawings workspace: the sheet (or why there isn't one) and the history length it was made for.
    pub drawings: Option<drawings::DrawingWs>,
    /// The workspace switcher (Modeling / Visualization / Drawings) sliding in from the left.
    pub switcher: bool,
    /// How far the switcher is in, 0–1 along its own time (it eases out of that: see [`Workspace::switcher_in`]).
    pub switcher_t: f32,
    /// How long the last frame's 3D view took (`ui.frames`).
    pub view_ms: f32,
    /// Create Drawing's first step: pick the bodies (banner + Next / Cancel).
    pub creating_drawing: bool,
    pub drawing_prefs: Option<drawings::Prefs>,
    pub export_choice: Option<drawings::ExportChoice>,
    /// Set when the workspace wants the app to open a save dialog for a drawing.
    pub wants_drawing_export: Option<Vec<&'static str>>,
    /// The Export dialog (⇧⌘E) while it is open.
    pub export: Option<export::ExportDialog>,
    /// Import Project's sheet, and a double-clicked card asking to import at once.
    pub import_sheet: Option<import_project::ImportSheet>,
    import_go: bool,
    /// Import Preferences, open over a file waiting to come in; then the file and its "heal" to import (app.rs).
    pub import_prefs: Option<import_prefs::ImportPrefs>,
    /// The Sync tab's Work Folder and backup folders being asked for while the window keeps answering.
    pub prefs_picks: prefs::SyncPicks,
    pub import_file_go: Option<(std::path::PathBuf, serde_json::Value)>,
    /// An import running on its own thread (#22).
    pub importing: Option<importing::Importing>,
    /// A heavy step finishing in the background (#59).
    pub working: Option<working::Working>,
    /// A heavy step's live preview being worked out in the background.
    /// How far the fillet or chamfer being pulled can go.
    pull_limit: PullLimit,
    pub(crate) preview_job: Option<working::PreviewJob>,
    /// A pulled History step's next rebuild waits for its gap: frames keep coming until it starts.
    pub(crate) step_preview_due: bool,
    /// How long a heavy step may hold the window before it goes on in the background (tests set it to zero).
    pub(crate) heavy_wait: std::time::Duration,
    /// Set when Export was pressed: the app asks where to save, then writes each format.
    pub wants_export: Option<export::ExportDialog>,
    /// The Visualization workspace: materials on, edges off.
    pub visualizing: bool,
    /// The Print workspace is open (the right-hand column shows its panel).
    pub printing: bool,
    pub print: print::PrintWs,
    /// Its sidebar (in the History slot), tab, material search, the "Change" mode while something is selected, a
    /// color being dragged in the picker. The environment and its settings live in the document (`visual`).
    pub vis_sidebar: bool,
    pub vis_tab: usize,
    pub vis_search: String,
    pub vis_changing: bool,
    /// Pick Face Color is waiting for its face.
    pub(crate) vis_eyedrop: bool,
    /// Used Materials' right-click menu: where, and which material.
    pub(crate) vis_used_menu: Option<(Pos2, Option<shapecraft_doc::Appearance>)>,
    pub vis_draft: Option<egui::Color32>,
    /// The opacity bar being dragged (Properties, Visualization): its value, so the whole drag is one step.
    pub vis_alpha_draft: Option<f32>,
    /// Which right-hand column is drawn this frame: History's ("side") or Visualization's ("side-vis").
    side_column: &'static str,
    /// Decals: thumbnails of the library's pictures, a picture being dragged onto a body, the decal picked on one,
    /// and whether its centre handle is being dragged.
    pub decal_thumbs: std::collections::HashMap<u64, (std::sync::Arc<shapecraft_doc::Pixels>, egui::TextureHandle)>,
    /// The Items rows' small pictures, by item.
    pub picture_icons: std::collections::HashMap<u64, (std::sync::Arc<shapecraft_doc::Pixels>, egui::TextureHandle)>,
    /// What a double-click picked as a whole chain of sketch curves: while that's the selection, its points show picked too.
    pub(crate) chain_picked: Option<Vec<Pick>>,
    pub decal_drag: Option<ItemId>,
    pub decal_sel: Option<ItemId>,
    pub decal_handle: bool,
    /// The picked decal's turn (1) or size (2) handle being dragged, with the value it had when the drag began.
    pub(crate) decal_grip: Option<(u8, f64)>,
    /// Decal ⊕ was pressed: the app asks for a picture.
    pub wants_decal: bool,
    /// Material ▸ Custom ⊕ was clicked (the app shows the file dialog).
    pub wants_material: bool,
    /// Environment ▸ Import… was clicked (the app asks for a panorama).
    pub wants_environment: bool,
    /// Thumbnails of the custom environments' panoramas.
    pub env_thumbs: std::collections::HashMap<u64, (std::sync::Arc<shapecraft_doc::HdrPixels>, egui::TextureHandle)>,
    /// Material categories folded shut in Visualization.
    pub vis_collapsed: std::collections::HashSet<String>,
    /// A library picture being renamed in its card (id, text).
    pub picture_rename: Option<(ItemId, String)>,
    /// The selected environment's settings (its card's gear) show in the sidebar.
    pub env_settings: bool,
    /// Direct manipulation drag on a selected scene light in the viewport.
    pub(crate) light_drag: Option<lights_ui::LightDrag>,
    /// First-person architectural Walkthrough Mode.
    pub(crate) walkthrough: walkthrough::Walkthrough,
    /// Collapsible Animation Timeline dock state.
    pub timeline_open: bool,
    pub anim_time: f64,
    pub anim_playing: bool,
    pub(crate) anim_last_tick: f64,
    pub anim_preview: bool,
    pub(crate) anim_sel_shot: Option<ItemId>,
    pub(crate) anim_key_editor: Option<ItemId>,
    /// Video & Frame Sequence Export dialog + active incremental render job.
    pub video_dialog: Option<video_dialog::VideoDialog>,
    pub wants_video_export: Option<video_dialog::VideoDialog>,
    pub(crate) video_job: Option<video_dialog::VideoRenderJob>,
    /// View options from the right-click menu (and Display Modes).
    pub view_opts: ViewOptions,
    pub snap_opts: SnapOptions,
    /// The open right-column popover and the top-left of its button.
    pub(crate) right_pop: Option<(RightPop, Pos2, f64)>,
    /// View ▸ Saved Views: a right-clicked slot's menu (Update / Rename / Delete), and a slot being renamed.
    pub(crate) view_menu: Option<(usize, Pos2, egui::Rect)>,
    /// Find Open Ends: the sketch, its loose ends (world), and the revision they were found at. They show
    /// as red dots until the sketch changes or is left.
    pub(crate) open_ends: Option<(ItemId, Vec<glam::DVec3>, u64)>,
    pub(crate) view_rename: Option<(usize, String, bool, egui::Rect)>,
    /// Units popover: a fixed grid size instead of one that follows the zoom; angles as degrees-minutes.
    pub grid_locked: Option<f64>,
    pub degrees_fractional: bool,
    /// View ▸ Foot & Inch Format ▸ Architectural.
    pub feet_architectural: bool,
    /// The plane the floor grid lies in (0 XY, 1 YZ, 2 ZX).
    pub grid_plane: usize,
    /// The View popover's tab: 0 Views, 1 Appearance.
    pub view_tab: usize,
    /// The viewport's right-click menu: where, and what was under the pointer.
    pub context_menu: Option<(Pos2, Option<Pick>, f64)>,
    /// The Items row under the pointer (its body lights up in the viewport, next frame).
    pub items_hover: Option<Pick>,
    /// Display Modes ▸ X-Ray ▸ Opacity.
    pub xray_opacity: f32,
    /// A step card's Profile ▸ Edit...: the step and its sketch (clicks toggle the regions the step has).
    pub profile_edit: Option<(usize, ItemId)>,
    /// A step's Subtract From, Union With or Intersect With ▸ Edit...: the step and the bodies picked so far (clicks
    /// toggle them).
    pub cut_edit: Option<(usize, Vec<ItemId>)>,
    /// A fillet's or chamfer's Edge ▸ Edit...: the edges being picked again with the model rolled back (#89).
    pub(crate) edge_edit: Option<step_card::EdgeEdit>,
    /// Any other step's picks being picked again from its card, with the model rolled back.
    pub(crate) pick_edit: Option<step_picks::PickEdit>,
    /// The bodies the open step's cut works on, found for a revision (the card asks every frame).
    pub(crate) cut_found: std::cell::RefCell<Option<(u64, usize, Vec<ItemId>)>>,
    /// "Select Through This Point…": where its list opened and what's under the point; the entry hovered.
    pub(crate) through: Option<(Pos2, Vec<Pick>)>,
    pub(crate) menu_hover: Option<Pick>,
    /// Fancy animations: the bodies Undo or Redo just changed, and when, so they flash and fade back.
    pub(crate) undo_flash: Option<(Vec<ItemId>, f64)>,
    /// A Grid Position was picked: until when the grid and the axes show whatever their switches say (infinite until
    /// the first frame that draws them, so time the app sat idle doesn't count).
    pub(crate) grid_flash: Option<f64>,
    pub camera: Camera,
    /// The selection's box as last worked out, with what it was worked out for ([`Workspace::selection_bounds`]).
    pub(crate) selection_box: std::cell::Cell<camera::KeptBox>,
    /// The key points of what lies on a sketch plane, with what they were found for ([`Workspace::body_points_on`]).
    pub(crate) plane_points: std::cell::RefCell<Option<(u64, std::sync::Arc<Vec<viewport::PlanePoint>>)>>,
    plane_edges: std::cell::RefCell<Option<(u64, std::sync::Arc<Vec<shapecraft_engine::links::BodyEdgeOn>>)>>,
    /// The other shown sketches' key points on it, likewise ([`Workspace::sketch_points_on`]).
    plane_sketch_points: std::cell::RefCell<Option<(u64, std::sync::Arc<Vec<viewport::PlanePoint>>)>>,
    /// Their curves on it, likewise ([`Workspace::sketch_curves_on`]).
    plane_sketch_curves: viewport::KeptCurves,
    /// The bodies' key points off it, likewise ([`Workspace::body_points_off`]).
    plane_far_points: viewport::KeptFarPoints,
    plane_far_edges: viewport::KeptFarEdges,
    far_point_here: viewport::FarHere<viewport::FarPoint>,
    far_edge_here: viewport::FarHere<viewport::FarEdge>,
    /// The snap points of the faces Align last asked about, with what they were found for
    /// ([`Workspace::align_face_dots`]).
    align_dots: std::cell::RefCell<viewport::align_drag::KeptDots>,
    /// The flat face of a body being aligned under the pointer: its points can be grabbed
    /// ([`Workspace::align_face_under`]).
    align_hover: Option<(ItemId, u32)>,
    /// What the piece on Align's gizmo lines up with while one of its handles is dragged.
    align_snaps: Option<viewport::align_snap::AlignSnaps>,
    /// Escape ended Align's drag of a point with the button still down: until it is let go, moving the pointer
    /// does nothing (it doesn't turn the view).
    align_let_go: bool,
    pub(crate) anim: Option<Anim>,
    /// The view goes round by itself, or through the saved views.
    tour: Option<tour::Tour>,
    pub tool: Tool,
    /// A sketch tool chosen before a plane was picked; started once there is one.
    pub(super) pending_tool: Option<ToolKind>,
    /// The Items list has focus (its last click picked a row): its selected rows are blue, else grey.
    pub(crate) items_focus: bool,
    /// An Area Selection box being dragged, and its filter (All Items, Bodies, Faces, Edges).
    pub(crate) area: Option<area::AreaSel>,
    pub(crate) area_filter: usize,
    /// The faces that show in the view, kept while a box is dragged over them.
    pub(crate) area_seen: std::cell::RefCell<Option<std::sync::Arc<area_seen::Seen>>>,
    /// Whether `area_filter` was chosen in a sketch (its row differs there).
    pub(crate) area_filter_in_sketch: bool,
    pub hover: Option<Pick>,
    /// The world axis under the pointer, while the tool would take it: 0 X, 1 Y, 2 Z.
    pub(crate) hover_axis: Option<usize>,
    /// The pointer over the viewport, if it is there.
    pub(crate) cursor: Option<Pos2>,
    pub show_items: bool,
    pub show_history: bool,
    /// A tutorial running here (its own toolbar, no sidebars; see `tutorial.rs`).
    pub tutorial: Option<Box<tutorial::TutorialRun>>,
    pub display: shapecraft_render::DisplayMode,
    /// The Measure panel is open (it follows the selection).
    pub measuring: bool,
    /// Screenshot mode (modeling): the column shows its switches and Capture.
    pub(crate) screenshotting: bool,
    /// The Screenshot dialog's picture, kept while its switches stay as they are.
    pub(crate) shot_preview: Option<shot_dialog::ShotPreview>,
    /// Screenshot mode's Resolution list, open beside its button.
    pub(crate) shot_res_menu: Option<Pos2>,
    /// Last Measure result, keyed by the selection and the model's history length.
    pub(crate) history: history::HistoryUi,
    /// The feature card (Extrude's settings, or a History step's).
    pub(crate) card: step_card::CardUi,
    card_popup_at: Pos2,
    section_caps: section::Caps,
    /// A constraint badge clicked in the active sketch (Delete removes it).
    pub(crate) selected_constraint: Option<(ItemId, usize)>,
    /// New sketch geometry is drawn as construction geometry.
    pub(crate) construction_mode: bool,
    /// Screenshot / Capture was asked for (the app shows the save dialog).
    pub wants_capture: bool,
    /// Insert ▸ Image was asked for (the app shows the open dialog).
    pub wants_image: bool,
    /// Offset Face shows the part's whole thickness ("Total", the reference's default) rather than the offset.
    pub(crate) offset_total: bool,
    /// A round face's Distance Type (Offset / Radius / Diameter); Diameter until another is picked.
    pub(crate) offset_round: tools::OffsetKind,
    /// Linear Pattern's Distance Type: Total (true) or Spacing; kept between uses.
    pub(crate) pattern_total: bool,
    /// Where the last click hit the model: tools started from it put their handle there.
    pub(crate) last_hit: Option<DVec3>,
    /// The Offset Face "Distance Type" menu, open at this point.
    pub(crate) distance_menu: Option<Pos2>,
    /// The value box's variable list (its insert-variable button), open at this point (#11).
    pub(crate) var_menu: Option<Pos2>,
    /// Creating a variable the value box named before it existed (#12).
    pub(crate) var_create: Option<VarCreate>,
    /// The running tool's badge whose menu is open, and where it points.
    pub(crate) badge_menu: Option<(badges::Badge, Pos2)>,
    /// A running tool's key pressed again cycled an option: which badge, and when (the bubble shows for a while).
    pub(crate) cycled: Option<(badges::Badge, f64)>,
    /// The picked variant of each tool that has them (by label; see `toolbar::variants`).
    pub(crate) variants: std::collections::HashMap<String, usize>,
    /// Revolve's automatic Result as the engine works it out, for (revision, params): the Result menu's row.
    pub(crate) revolve_auto: std::cell::RefCell<Option<(u64, String, usize)>>,
    /// Extrude's automatic Result body for (revision, sketch, regions): which side of the sketch plane it's on.
    pub(crate) extrude_auto: std::cell::RefCell<Option<ExtrudeAuto>>,
    /// A tool's variant cascade, open beside its button.
    pub(crate) variant_menu: Option<(&'static str, Pos2)>,
    /// Where a press-drag-release sketch stroke began (screen).
    pub(crate) sketch_drag: Option<Pos2>,
    /// The pencil's path during a drawing drag (touch): a round one turns Line into a circle.
    pub(crate) pen_stroke: viewport::PenStroke,
    /// A selected sketch line's ↕ being dragged: (sketch, line, the elements before, press point).
    /// What the last sketch tool drew (selected afterwards, shown blue rather than orange).
    pub(crate) just_drawn: Vec<Pick>,
    /// Where the values of dimensions that aren't kept were dragged, for as long as they show: each a dimension of the
    /// sketch holding its place (its own value is not used).
    pub(crate) label_spots: Vec<(ItemId, shapecraft_doc::Constraint)>,
    /// Where values with no dimension of their own (a circle's or polygon's radius) were dragged, the same way: sketch,
    /// element, which value, and its place.
    pub(crate) shape_spots: Vec<(ItemId, u32, viewport::DimKind, viewport::ShapeSpot)>,
    /// Which elements of the sketch being edited are fully defined, for the revision and sketch it was found for.
    defined: Option<(u64, ItemId, Vec<bool>)>,
    pub(crate) side_drag: Option<(ItemId, u32, Vec<shapecraft_doc::SketchEntity>, Pos2)>,
    /// A sketch curve being dragged straight in the view (a side, a rectangle's corner, a circle's rim…): #87.
    pub(crate) curve_drag: Option<viewport::CurveDrag>,
    /// A drag that began on a locked point: it moves nothing, and no box or orbit takes it over, until let go.
    pub(crate) refused_drag: bool,
    /// The last drag couldn't move what it held, because its dimensions or a lock keep it in place: the banner says so
    /// while the project stays at this revision.
    pub(crate) held_note: Option<u64>,
    /// A dimension's value being dragged out of the way.
    pub(crate) dim_lock: viewport::DimLock,
    pub(crate) label_drag: Option<viewport::LabelDrag>,
    /// Trim by dragging: where the pointer was last frame, and how many pieces this drag has cut.
    pub(crate) trim_drag: Option<(Pos2, usize)>,
    /// The revision a pulled tool's step left (Extrude, Offset Face, Shell, Chamfer/Fillet): pulling again amends
    /// that step, as the reference's live handles do, until another tool or selection takes over.
    pub(crate) live_step: Option<u64>,
    /// The document as it was when Extrude started: a cut shows the part whole with the red volume over it
    /// (26.202), not the hole the live step already made.
    pub(crate) cut_base: Option<shapecraft_doc::Document>,
    /// Done / Cancel this frame (Some(whether Done shows)), last frame's (what the toolbar's ✓ / ✕ cells show), and a
    /// cell's click waiting for the code that owns those buttons.
    /// The Text tool's font family (none = the plain sans-serif), kept for the next text; and its font list while
    /// open, with what's typed to narrow it.
    pub(crate) text_font: Option<String>,
    pub(crate) font_list: Option<String>,
    /// Where the Add Text card was dragged to (its top left).
    pub(crate) text_card: Option<Pos2>,
    /// What the last frame showed, for the control channel's ui.state (parity checks): the banner's text, the left
    /// column's labels top to bottom (with their sub-labels), and the bottom row's buttons.
    pub(crate) seen_banner: String,
    pub(crate) seen_column: Vec<String>,
    /// A left-column button to press on the next frame (control channel `ui.press`).
    pub(crate) press_label: Option<String>,
    pub(crate) seen_bottom: Vec<String>,
    /// Set when a tool starts: the pointer isn't aimed with until it moves or presses (#110: a pen lifted off a menu
    /// leaves its last position behind, and a snap point showed there). Holds where it was first seen.
    pub(crate) aim_hold: Option<Option<egui::Pos2>>,
    /// Where the pointer last went down in the view (egui forgets it on the frame it goes up).
    pub(crate) press_at: Option<egui::Pos2>,
    pub(crate) confirm: Option<bool>,
    pub(crate) confirm_seen: Option<bool>,
    pub(crate) confirm_click: Option<&'static str>,
    /// The selection and revision last frame: a selection change on its own becomes an undo step.
    sel_seen: (Vec<Pick>, Option<ItemId>, u64),
    pub(crate) measure_cache: Option<(Vec<Pick>, u64, Result<Value, String>)>,
    /// An item (or the project, with `None`) being renamed in place, and the text so far.
    pub renaming: Option<(Option<ItemId>, String, bool)>,
    /// A right-click menu on an Items row.
    pub(crate) item_menu: Option<(ItemId, Pos2)>,
    /// The picture whose opacity slider is open, the point it stands on, and the opacity before the drag in hand.
    pub(crate) image_opacity: Option<(ItemId, Pos2, Option<f32>)>,
    /// The Items sidebar's filter (index into its choices) and which of its menus is open.
    pub(crate) items_filter: usize,
    /// The Items sidebar's search text ("Search Items").
    pub(crate) items_search: String,
    /// The Items row the arrow keys are on (keyboard navigation).
    pub(crate) items_cursor: Option<ItemId>,
    pub(crate) items_menu: Option<&'static str>,
    /// How far the Items sidebar's list is scrolled down, in points.
    pub(crate) items_scroll: f32,
    pub section: Option<Section>,
    /// A sketch dimension being retyped (click its label).
    pub(crate) dim_edit: Option<viewport::DimEdit>,
    /// Isolate: only these bodies are shown (and pickable).
    pub isolated: Option<Vec<ItemId>>,
    /// The first id an item made since isolating can have: those show as well.
    pub(crate) isolated_before: u64,
    /// Show Menu Button Labels ▸ On Hover: whether the left and the right column were under the pointer last frame.
    pub(crate) labels_hover: [bool; 2],
    pub show_shortcuts: bool,
    /// View ▸ Calibrate Actual Size is open: the points per mm being tried, and whether Actual Size follows Done.
    pub calibrating: Option<(f64, bool)>,
    /// Keyboard Shortcuts being customised: the keys changed so far (label, keys) and the row taking a key.
    pub key_edits: Option<KeyEdits>,
    /// App preferences (copied back to the app, which saves them).
    pub settings: crate::settings::Settings,
    /// Where the in-window menus start (Linux, Windows): just after the project name in the title bar.
    pub menus_at: Pos2,
    /// A finger, not the pencil or a mouse, has the pointer (tablet): a drag on nothing in the view turns it even with
    /// a sketch tool on, and never draws a selection box.
    pub touch_drag: bool,
    /// Space is held under a preset whose hand pans with it (Figma): whether a drag has panned since.
    pub space_pan: Option<bool>,
    /// The pointer is a finger on a touch screen: in the view it only navigates (no picks, no handles).
    pub finger_nav: bool,
    /// The pencil drives the pointer (tablet): a drag on nothing turns the view unless the pencil was held first.
    pub pen_input: bool,
    /// The pencil was held still here: an Area Selection starts once it moves (iPad: long-press, then drag).
    pub pen_held: Option<egui::Pos2>,
    /// When the keyboard was last used, on a desktop with a pen or touch screen beside it.
    pub typed_at: Option<f64>,
    /// How much wider edges, curves and snaps reach than for a mouse: more for a pencil or a finger (tablet). Above
    /// 1, what is lit up also holds on until the pointer is well away, so a tap picks what the hover showed.
    pub pick_slop: f32,
    /// The Items column's width as dragged on a tablet (not saved: the computer keeps its own).
    items_w_here: Option<f32>,
    /// The pointer was over the 3D view itself last frame, with no panel or control on top.
    pub viewport_hot: bool,
    /// A press is on, and whether it began on something over the view (a button, a label, a card).
    press_covered: Option<bool>,
    /// The point on the sketch plane the pen aimed at last, for as long as fingers move the view.
    aim_on_plane: Option<glam::DVec3>,
    /// Help popover, Preferences window, and the Navigation Presets modal (with the preset being looked at).
    pub help_open: bool,
    pub prefs_open: bool,
    /// Preferences: General, ShapeCraft, Plugins or Sync (0..=3).
    pub prefs_tab: usize,
    pub nav_presets: Option<&'static str>,
    /// The Variables dialog's rows being edited: name, value, and the variable's name before editing.
    pub(crate) variables_dialog: Option<Vec<VariableRow>>,
    /// When the last popup (flyout, menu, window) opened, so the click that opened it doesn't close it.
    pub(crate) popup_opened_at: f64,
    pub(crate) display_menu_at: Pos2,
    /// Where the View button is, for its popover opened without it.
    pub(crate) view_menu_at: Pos2,
    /// The view's pixels per point, from the last frame (the Screenshot tool's Actual size).
    pub(crate) ppp: f32,
    /// Digits typed while a tool is running (a value box opens as soon as you type).
    pub numeric: Option<String>,
    /// `numeric` was filled from a clicked value pill and shows selected: the first key typed replaces it.
    pub numeric_fresh: bool,
    /// The caret in `numeric` once it has been moved (else it is after the text), and whether the field's text was
    /// pressed: a drag then selects.
    pub(crate) numeric_caret: Option<viewport::Caret>,
    pub(crate) field_press: bool,
    /// Why the typed value didn't work, shown under the value box after Return (it stays open to fix).
    pub numeric_error: Option<String>,
    /// Where the touch numpad opens: beside the value pill the pen tapped.
    pub numpad_at: Option<egui::Pos2>,
    /// A rectangle's width, typed and fixed with Tab as observed; the next typed value is its height.
    pub(crate) rect_width: Option<f64>,
    /// A line length typed and fixed with Tab: the pointer then only aims the segment (26.200, s11-035/036).
    pub(crate) line_len: Option<f64>,
    /// The text handle being dragged (1 up arrow, 2 right arrow, 3 square, 4 turn), with where the text was and
    /// its angle when the drag began.
    pub(crate) text_drag: Option<(usize, DVec2, f64)>,
    /// Sketch Fillet's radius handle is being dragged.
    pub(crate) fillet_drag: bool,
    /// The running tool was started by the selection (a region → Extrude, an edge → Fillet…), not picked: it
    /// shows the selection pill until it changes something; a picked tool shows Cancel at once (s11-099/111).
    pub(crate) predicted: bool,
    /// Selection filter: what a click can pick ("all", "bodies", "faces" or "edges").
    pub(crate) pick_filter: &'static str,
    /// The running tool's options menu, open at this point.
    pub(crate) options_menu: Option<Pos2>,
    /// Section View waiting for its reference: a plane tile or a flat face (26.200, s11-117), and the hovered tile.
    pub(crate) section_pick: Option<Option<usize>>,
    /// Set from `numeric` when the running tool takes an angle (Revolve).
    numeric_angle: Option<f64>,
    pub search: Option<Search>,
    flyout: Option<(Category, Pos2)>,
    /// A cascade opened from the flyout (Construct ▸ Plane / Axis).
    flyout_sub: Option<(Category, Pos2)>,
    pub toasts: Vec<Toast>,
    /// A failed step's Report… was pressed: the app opens the report sheet about it.
    pub report_request: Option<shapecraft_report::draft::Failure>,
    /// Preferences ▸ Advanced's Report a Problem…: the app opens a blank problem report.
    pub report_problem: bool,
    /// A tool's refusal shown in place of the hint banner for a while (Split Body, s12-004): text and until when.
    pub notice: Option<(String, f64)>,
    pub gpu: ViewportGpu,
    /// Whether the view is moving, and how coarse bodies may be drawn meanwhile.
    pub(crate) moving: viewport::detail::Moving,
    /// The free area between the sidebars: toolbars, banners and pills are laid out in it.
    pub viewport_rect: Rect,
    /// Where the 3D view is drawn: the whole window under the title bar, as observed (the sidebars float over
    /// it as frosted glass, and resizing the window keeps the view centered on the window).
    pub view_rect: Rect,
    /// Contextual tools the window was too short for; the More button opens them.
    pub overflow: Vec<toolbar::ToolDef>,
    /// The Items sidebar's width while its edge is dragged (saved to the settings on release).
    items_drag: Option<f32>,
    /// Constraint Settings' popover: the gear button's top-left corner and when it opened.
    pub(super) constraint_pop: Option<(Pos2, f64)>,
    /// ⇧⌘C was pressed: copy the view to the clipboard this frame.
    copy_shot: bool,
    /// Items folders shown open, and the item being dragged in the list.
    pub(super) items_expanded: std::collections::HashSet<shapecraft_doc::ItemId>,
    pub(super) items_dragging: Option<shapecraft_doc::ItemId>,
    /// Measure: points picked in the point modes, Include X, Y, Z Deltas, and the pinned measurements.
    pub(super) measure_points: Vec<DVec3>,
    /// The placed measure point being dragged to a new spot (#36).
    pub(super) measure_drag: Option<usize>,
    pub(super) measure_deltas: bool,
    pub(super) pinned: Vec<measure::Measured>,
    hint_collapsed: bool,
    /// Set when the user asked to go back to the projects screen.
    pub go_home: bool,
    /// The touch title's ⋯ menu is open.
    pub title_menu: bool,
    /// Where banners may start below the touch title pill (0: no pill, the view's top).
    pub pill_bottom: f32,
    /// A phone held sideways (the iPhone Duo): home and the name sit in the top-left corner instead of a pill, and
    /// the left column starts under them (set each frame).
    pub compact: bool,
    /// Where the left and right columns start (set each frame: under the corner title on a phone, under a reserved
    /// status corner on the right).
    pub left_top: f32,
    pub right_top: f32,
    /// Where the phone's corner title ends (set each frame).
    pub title_right: f32,
    /// When this project opened on a touch screen (the "pen may not be connected" bubble shows for a while).
    pub touch_opened: Option<f64>,
    /// When a finger last tapped the model with no pen seen yet: the bubble comes back for a while, since that's
    /// when "why doesn't tapping work?" is asked.
    pub pen_nudged: Option<f64>,
    /// The bubble was tapped: its card explains what a stylus needs and offers the mouse instead.
    pub pen_help: bool,
    /// Its card was answered (OK or Use a Mouse): finger taps no longer bring the bubble back in this project.
    pub pen_answered: bool,
    /// The touch ⋯ menu's open submenu (0 Import, 1 Export to).
    pub title_sub: Option<usize>,
    /// A file/app action asked for from inside the workspace (the touch screen's ⋯ menu); the app takes it.
    pub app_request: Option<crate::menubar::AppAction>,
    recent_commands: Vec<&'static str>,
    /// Edit ▸ Copy: the bodies and planes copied, and the tag put on the system clipboard with them.
    pub(super) clipboard: (Vec<ItemId>, String),
    /// What Edit ▸ Cut took away: each body's id and its geometry as kernel text, pasted back as an Unlinked Copy.
    pub(super) cut_bodies: Vec<(u64, String)>,
    /// Text waiting to go onto the system clipboard (an action without the egui context asked for it).
    pub(super) clip_out: Option<String>,
    /// A window of the app's own (the first-run questions) is over the workspace: keys aren't ours.
    pub keys_blocked: bool,
    /// A popup that takes the keyboard was open when this frame began (its closing key isn't ours too).
    popup_had_keys: bool,
    /// A text field had the keyboard when this frame began: its Return (or Escape) isn't ours too, even once it lets go.
    field_had_keys: bool,
    pub(crate) now: f64,
    /// What the running tool would produce, shown in place while you drag or type (live geometry).
    pub(crate) preview: Option<Preview>,
}

/// Section View: a cut through `center + normal * offset`, removing the side `normal` points to.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub center: DVec3,
    pub normal: DVec3,
    pub offset: f64,
    pub dragging: Option<(Pos2, f64)>,
    /// Just placed or reopened: arrows and the Delete Section / 2D Section View / Section Only column (s16-021).
    pub editing: bool,
    /// Section Only: just the cut faces (s16-023). 2D Section View: those, square on, in wireframe (s16-024).
    pub only: bool,
    pub flat: Option<shapecraft_render::DisplayMode>,
    /// A rotate handle being dragged: which (0, 1), where the drag began, the normal then.
    pub turning: Option<(usize, Pos2, DVec3)>,
}

impl Section {
    pub fn new(center: DVec3, normal: DVec3) -> Self {
        Self { center, normal, offset: 0.0, dragging: None, editing: true, only: false, flat: None, turning: None }
    }

    /// The two in-plane directions the rotate handles sit along (each turns the cut about the other).
    pub fn axes(&self) -> (DVec3, DVec3) {
        let n = self.normal.normalize_or(DVec3::Z);
        let u = if n.z.abs() < 0.9 { DVec3::Z.cross(n).normalize() } else { DVec3::X.cross(n).normalize() };
        (u, n.cross(u))
    }

    /// Only the cut faces show (Section Only, or 2D Section View).
    pub fn caps_only(&self) -> bool {
        self.only || self.flat.is_some()
    }

    /// Where the cut is: a hair past the offset toward what's cut away, so a face the plane sits on (the face just
    /// picked, at 0 mm) stays a face instead of being half cut.
    pub fn origin(&self) -> DVec3 {
        self.center + self.normal * (self.offset + 1e-3)
    }
}

/// How far a pulled fillet or chamfer goes: the biggest size that worked, the smallest that didn't, and the shape at
/// the biggest. A pull past the limit stays at it instead of the edge going sharp again.
#[derive(Default)]
pub(crate) struct PullLimit {
    pub chamfer: bool,
    pub good: f64,
    pub bad: Option<f64>,
    doc: Option<shapecraft_doc::Document>,
    /// A History step's look at the biggest size that worked.
    look: Option<(usize, history::StepLook)>,
    key: String,
}

impl PullLimit {
    /// The size to try for a pull to `want`: past what failed, halfway to it until that's close enough to the limit.
    pub fn reach(&self, want: f64) -> f64 {
        match self.bad {
            Some(bad) if want >= bad && bad - self.good > 0.06 => ((self.good + bad) * 50.0).round() / 100.0,
            Some(bad) if want >= bad => self.good,
            _ => want,
        }
    }

    /// What previewing `size` gave; a failed one shows the biggest that worked.
    fn learn(&mut self, size: f64, preview: &mut Preview) {
        if self.key == preview.key {
            return;
        }
        self.key = preview.key.clone();
        match &preview.doc {
            Some(doc) if size >= self.good => {
                self.good = size;
                self.doc = Some(doc.clone());
                self.look.clone_from(&preview.look);
            }
            Some(_) => {}
            None => {
                self.bad = Some(self.bad.map_or(size, |b| b.min(size)));
                preview.doc = self.doc.clone();
                preview.look = self.look.clone();
            }
        }
    }
}

pub(crate) struct Preview {
    key: String,
    computed_at: f64,
    pub doc: Option<shapecraft_doc::Document>,
    /// Why there's nothing to show.
    pub error: Option<String>,
    /// A pulled History step and its look, worked out from this preview's rebuild.
    pub look: Option<(usize, history::StepLook)>,
}

impl Workspace {
    /// The running tool's preview came back with an error: its picks make nothing.
    pub(crate) fn preview_failed(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| p.error.is_some())
    }
}

impl Preview {
    fn new(key: String, now: f64, made: std::result::Result<shapecraft_doc::Document, shapecraft_engine::EngineError>) -> Self {
        let error = made.as_ref().err().map(ToString::to_string);
        Preview { key, computed_at: now, doc: made.ok(), error, look: None }
    }
}

/// How long the "pen may not be connected" bubble stays.
pub(crate) const PEN_BUBBLE_SECS: f64 = 6.0;

impl Workspace {
    /// The Distance Type Offset Face uses for this face: a round face's own, else Total or Offset.
    /// The menu bar's check marks (menubar::check_bit): sidebars, view options, display mode, units and formats.
    pub(crate) fn menu_checks(&self) -> u32 {
        use crate::menubar::{MenuAction as M, check_bit};
        use shapecraft_doc::Units;
        use toolbar::UiAction;
        let o = &self.view_opts;
        let units = match self.session.doc.units {
            Units::Millimeter => 0,
            Units::Centimeter => 1,
            Units::Meter => 2,
            Units::Inch => 3,
            Units::Foot => 4,
        };
        let on = [
            (M::Ui(UiAction::ToggleHistory), self.show_history),
            (M::Ui(UiAction::ToggleItems), self.show_items),
            (M::Ui(UiAction::ToggleGrid), self.settings.show_grid),
            (M::Ui(UiAction::ToggleAxes), self.settings.show_axes),
            (M::Ui(UiAction::ToggleEdges), o.edges),
            (M::Ui(UiAction::ToggleSketches), o.sketches),
            (M::Ui(UiAction::ToggleHiddenEdges), o.hidden_edges),
            (M::Ui(UiAction::ToggleDecals), o.decals),
            (M::Ui(UiAction::TogglePinned), self.settings.show_pinned),
            (M::Display(self.display), true),
            (M::Ui(UiAction::Units(units)), true),
            (M::Ui(UiAction::FeetArchitectural(self.feet_architectural)), true),
            (M::Ui(UiAction::DegreesFractional(self.degrees_fractional)), true),
        ];
        on.iter().filter(|(_, v)| *v).filter_map(|(a, _)| check_bit(a)).fold(0, |acc, b| acc | (1 << b))
    }

    /// Ends a running modeling tool, keeping a result it already applied (as Done does). Sketch tools and plane
    /// picking stay.
    pub(crate) fn end_model_tool(&mut self) {
        if matches!(self.tool, tools::Tool::Idle | tools::Tool::PickPlane { .. }) || self.tool.is_sketch_tool() {
            return;
        }
        // A Mirror step's field being edited: the model is again the one with the step in it.
        if self.edits_mirror_step() {
            step_card::mirror_edit_end(self, false);
        }
        self.live_step = None;
        self.numeric = None;
        self.preview = None;
        self.predicted = false;
        self.tool = tools::Tool::Idle;
    }

    /// A History step's card open: keeps its edits (a valid typed value too) and closes the card, as Done does.
    pub(crate) fn accept_open_step(&mut self) {
        if self.tool.opened_step().is_some() {
            if self.numeric.is_some() && self.typed_ok() {
                self.commit_tool();
            }
            self.finish_live();
        } else {
            step_card::settle_typed(self);
            self.history.open = None;
            self.history.editing = None;
        }
    }

    /// Done on a live result: the tool ends and, outside sketches, nothing stays picked (Offset Face, Fillet, Move on
    /// a face or a body, Extrude alike).
    pub(crate) fn finish_live(&mut self) {
        // A History step opened on the canvas: Done keeps its edits and closes it.
        if self.tool.opened_step().is_some() {
            step_card::settle_typed(self);
            self.numeric = None;
            self.card.rotate_wait = None;
            step_card::sync_circular_step(self);
            step_card::sync_linear_step(self);
            step_card::sync_rotate_step(self);
            self.tool = tools::Tool::Idle;
            self.history.open = None;
            return;
        }
        let live = self.is_live();
        // Sketch curves moved with the gizmo let go too.
        let sketch_move = matches!(&self.tool, tools::Tool::Move(t) if t.items.is_empty() && t.faces.is_none() && t.edge.is_none());
        self.live_step = None;
        self.numeric = None;
        self.preview = None;
        self.predicted = false;
        self.tool = tools::Tool::Idle;
        if live && (self.session.active_sketch.is_none() || sketch_move) {
            self.session.selection.clear();
        }
    }

    /// Next while Align is picking its bodies: the picked bodies are settled, and stay picked. Nothing without one.
    pub(crate) fn align_next(&mut self) {
        if !self.align_next_ready() {
            return;
        }
        self.session.selection.retain(|p| matches!(p, shapecraft_doc::Pick::Body { .. }));
        if let tools::Tool::Align { items, chosen, .. } = &mut self.tool {
            items.clear();
            for body in self.session.selection.iter().filter_map(shapecraft_doc::Pick::body) {
                if !items.contains(&body) {
                    items.push(body);
                }
            }
            *chosen = true;
        }
    }

    /// Whether Next shows: Align is picking its bodies and one is picked, in the view or in the Items list.
    pub(crate) fn align_next_ready(&self) -> bool {
        matches!(self.tool, tools::Tool::Align { chosen: false, .. })
            && self.session.selection.iter().any(|p| matches!(p, shapecraft_doc::Pick::Body { .. }))
    }

    /// Flip on Align's gizmo: the same step goes through to the other side, keeping the slide and turn.
    pub(crate) fn flip_align_gizmo(&mut self) {
        let tools::Tool::Move(t) = &self.tool else { return };
        let Some(al) = t.align.as_deref() else { return };
        let mut al = tools::AlignLive { flip: !al.flip, ..al.clone() };
        let (slide, turn) = t.align_extra();
        if self.run_live("align", al.request(slide, turn), false) {
            (al.slide, al.turn) = (al.slide + slide, al.turn + turn);
            self.align_gizmo(al);
        }
    }

    /// An applied Align shows the Move gizmo at once, as observed (26.230): on a face target two arrows, a tab and a
    /// turn in its plane; on an edge an arrow along it and a turn about it. Dragging them changes the Align step
    /// itself; Flip, Done and Cancel stay. A point target keeps the plain Align tool.
    pub(crate) fn align_gizmo(&mut self, al: tools::AlignLive) {
        use glam::DVec3;
        let target = shapecraft_engine::cmd::align_target(&self.session, &al.to).ok();
        let Some((at, axis)) = target.and_then(|(at, axis)| axis.filter(|a| a.length() > 0.5).map(|a| (at, a.normalize()))) else {
            self.tool = al.tool();
            return;
        };
        // The other two axes: the world axis least along `axis`, made square to it, turned as far as the piece is.
        let seed =
            [DVec3::X, DVec3::Y, DVec3::Z].into_iter().min_by(|p, q| p.dot(axis).abs().total_cmp(&q.dot(axis).abs())).unwrap_or(DVec3::X);
        let turn = glam::DQuat::from_axis_angle(axis, al.turn.to_radians());
        let u = turn * (seed - axis * seed.dot(axis)).normalize_or_zero();
        let v = axis.cross(u);
        self.session.selection = al.items.iter().map(|&body| shapecraft_doc::Pick::Body { body }).collect();
        let Some(mut t) = tools::MoveTool::from_selection(&self.session) else {
            self.tool = al.tool();
            return;
        };
        t.frame = if al.edge {
            tools::GizmoFrame { axes: [axis, u, v], planar: false, turns: true, flips: None, line: true }
        } else {
            tools::GizmoFrame { axes: [u, v, axis], planar: true, turns: true, flips: None, line: false }
        };
        t.pivot = at + al.slide;
        t.handle = tools::Handle::Arrow(0);
        t.align = Some(Box::new(al));
        self.tool = tools::Tool::Move(t);
    }

    /// A body made of a single face (a sphere, a closed free-form shape).
    pub(crate) fn one_face_body(&self, body: shapecraft_doc::ItemId) -> bool {
        self.session.doc.body(body).is_some_and(|b| self.session.kernel.face_count(&b.shape).is_ok_and(|n| n == 1))
    }

    pub(crate) fn offset_kind(&self, t: &tools::OffsetFaceTool) -> tools::OffsetKind {
        if !t.kinds {
            return tools::OffsetKind::Offset;
        }
        match (t.radius.is_some(), self.offset_total) {
            (true, _) => self.offset_round,
            (false, true) => tools::OffsetKind::Total,
            (false, false) => tools::OffsetKind::Offset,
        }
    }

    pub fn new(session: Session, settings: crate::settings::Settings) -> Self {
        let mut camera = Camera::default();
        if let Some((min, max)) = session.doc.bounds() {
            camera.fit(min, max);
            camera = Camera::standard(StandardView::Default, camera.target, camera.distance);
        } else {
            // An empty project starts on a grid of one of its units (1 mm, 1 in, 1 ft), as observed.
            camera.distance *= session.doc.units.scale();
        }
        settings.apply_view(&mut camera);
        Self {
            flyout_sub: None,
            drawings: None,
            switcher: false,
            switcher_t: 0.0,
            view_ms: 0.0,
            creating_drawing: false,
            drawing_prefs: None,
            export_choice: None,
            wants_drawing_export: None,
            export: None,
            import_sheet: None,
            import_go: false,
            import_prefs: None,
            prefs_picks: Default::default(),
            import_file_go: None,
            importing: None,
            working: None,
            preview_job: None,
            step_preview_due: false,
            pull_limit: PullLimit::default(),
            // SHAPECRAFT_HEAVY_WAIT_MS: how long a heavy step holds the window first (0 shows the card at once).
            heavy_wait: std::env::var("SHAPECRAFT_HEAVY_WAIT_MS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .map_or(working::WAIT_INLINE, |ms| std::time::Duration::from_millis(ms.min(60_000))),
            wants_export: None,
            visualizing: false,
            printing: false,
            print: Default::default(),
            vis_sidebar: true,
            vis_tab: 0,
            vis_search: String::new(),
            vis_changing: false,
            vis_eyedrop: false,
            vis_used_menu: None,
            vis_draft: None,
            vis_alpha_draft: None,
            side_column: "side",
            decal_thumbs: std::collections::HashMap::new(),
            picture_icons: std::collections::HashMap::new(),
            chain_picked: None,
            decal_drag: None,
            decal_sel: None,
            decal_handle: false,
            decal_grip: None,
            wants_decal: false,
            wants_material: false,
            wants_environment: false,
            env_thumbs: std::collections::HashMap::new(),
            vis_collapsed: Default::default(),
            picture_rename: None,
            env_settings: false,
            light_drag: None,
            walkthrough: walkthrough::Walkthrough::default(),
            timeline_open: false,
            anim_time: 0.0,
            anim_playing: false,
            anim_last_tick: 0.0,
            anim_preview: false,
            anim_sel_shot: None,
            anim_key_editor: None,
            video_dialog: None,
            wants_video_export: None,
            video_job: None,
            items_hover: None,
            xray_opacity: 0.28,
            profile_edit: None,
            cut_edit: None,
            edge_edit: None,
            pick_edit: None,
            cut_found: Default::default(),
            through: None,
            menu_hover: None,
            undo_flash: None,
            grid_flash: None,
            view_opts: ViewOptions::default(),
            snap_opts: SnapOptions::default(),
            right_pop: None,
            view_menu: None,
            open_ends: None,
            view_rename: None,
            grid_locked: None,
            degrees_fractional: false,
            feet_architectural: false,
            grid_plane: 0,
            view_tab: 0,
            context_menu: None,
            session,
            camera,
            anim: None,
            tour: None,
            selection_box: Default::default(),
            plane_points: Default::default(),
            plane_edges: Default::default(),
            plane_sketch_points: Default::default(),
            plane_sketch_curves: Default::default(),
            plane_far_points: Default::default(),
            plane_far_edges: Default::default(),
            far_point_here: Default::default(),
            far_edge_here: Default::default(),
            align_dots: Default::default(),
            align_hover: None,
            align_snaps: None,
            align_let_go: false,
            tool: Tool::Idle,
            pending_tool: None,
            items_focus: false,
            area: None,
            area_filter: 0,
            area_seen: Default::default(),
            area_filter_in_sketch: false,
            hover: None,
            hover_axis: None,
            cursor: None,
            // A phone keeps its view clear: Items opens from its button (#9).
            show_items: !crate::tablet::small_screen(),
            // A tablet opens projects with History hidden, for room to model (the button brings it back).
            show_history: !crate::tablet::touch_ui(),
            tutorial: None,
            display: Default::default(),
            measuring: false,
            screenshotting: false,
            shot_preview: None,
            shot_res_menu: None,
            history: history::HistoryUi::default(),
            card: step_card::CardUi::default(),
            card_popup_at: Pos2::ZERO,
            section_caps: section::Caps::default(),
            selected_constraint: None,
            construction_mode: false,
            wants_capture: false,
            wants_image: false,
            offset_total: true,
            offset_round: tools::OffsetKind::Diameter,
            pattern_total: false,
            last_hit: None,
            distance_menu: None,
            var_menu: None,
            var_create: None,
            badge_menu: None,
            cycled: None,
            variants: settings.tool_variants.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            revolve_auto: Default::default(),
            extrude_auto: Default::default(),
            variant_menu: None,
            sketch_drag: None,
            pen_stroke: viewport::PenStroke::default(),
            side_drag: None,
            curve_drag: None,
            refused_drag: false,
            held_note: None,
            dim_lock: viewport::DimLock::default(),
            label_drag: None,
            trim_drag: None,
            just_drawn: Vec::new(),
            label_spots: Vec::new(),
            shape_spots: Vec::new(),
            defined: None,
            live_step: None,
            cut_base: None,
            text_font: None,
            font_list: None,
            text_card: None,
            seen_banner: String::new(),
            seen_column: Vec::new(),
            press_label: None,
            seen_bottom: Vec::new(),
            aim_hold: None,
            press_at: None,
            confirm: None,
            confirm_seen: None,
            confirm_click: None,
            sel_seen: (Vec::new(), None, 0),
            measure_cache: None,
            renaming: None,
            item_menu: None,
            image_opacity: None,
            items_filter: 0,
            items_search: String::new(),
            items_cursor: None,
            items_menu: None,
            items_scroll: 0.0,
            section: None,
            dim_edit: None,
            isolated: None,
            isolated_before: 0,
            labels_hover: [false; 2],
            show_shortcuts: false,
            calibrating: None,
            key_edits: None,
            settings,
            help_open: false,
            prefs_open: false,
            menus_at: Pos2::ZERO,
            touch_drag: false,
            space_pan: None,
            finger_nav: false,
            pen_input: false,
            pen_held: None,
            typed_at: None,
            pick_slop: 1.0,
            items_w_here: None,
            viewport_hot: false,
            press_covered: None,
            aim_on_plane: None,
            prefs_tab: 0,
            nav_presets: None,
            variables_dialog: None,
            popup_opened_at: -1.0,
            display_menu_at: Pos2::ZERO,
            view_menu_at: Pos2::ZERO,
            ppp: 0.0,
            numeric: None,
            numeric_fresh: false,
            numeric_caret: None,
            field_press: false,
            numeric_error: None,
            numpad_at: None,
            rect_width: None,
            line_len: None,
            text_drag: None,
            fillet_drag: false,
            predicted: false,
            pick_filter: "all",
            options_menu: None,
            section_pick: None,
            numeric_angle: None,
            search: None,
            flyout: None,
            toasts: Vec::new(),
            report_request: None,
            report_problem: false,
            notice: None,
            gpu: ViewportGpu::default(),
            moving: Default::default(),
            viewport_rect: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            view_rect: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            overflow: Vec::new(),
            items_drag: None,
            constraint_pop: None,
            copy_shot: false,
            items_expanded: std::collections::HashSet::new(),
            items_dragging: None,
            measure_points: Vec::new(),
            measure_drag: None,
            measure_deltas: false,
            pinned: Vec::new(),
            hint_collapsed: false,
            go_home: false,
            title_menu: false,
            pill_bottom: 0.0,
            compact: false,
            left_top: 0.0,
            right_top: 0.0,
            title_right: 0.0,
            touch_opened: None,
            pen_nudged: None,
            pen_help: false,
            pen_answered: false,
            title_sub: None,
            app_request: None,
            recent_commands: vec!["extrude", "rectangle"],
            clipboard: (Vec::new(), String::new()),
            cut_bodies: Vec::new(),
            clip_out: None,
            keys_blocked: false,
            popup_had_keys: false,
            field_had_keys: false,
            now: 0.0,
            preview: None,
        }
    }

    pub fn kernel(&self) -> Arc<dyn Kernel> {
        self.session.kernel.clone()
    }

    /// Drawn the Visualize way: in the Visualize workspace, or with the Visualized display mode while modeling.
    pub(crate) fn visualized_look(&self) -> bool {
        !self.printing && (self.visualizing || self.display == shapecraft_render::DisplayMode::Visualized)
    }

    /// View ▸ Visualized (⌥V): a display mode: the left column, History and every tool stay
    /// as they are, only the look changes (and "Visualized" shows briefly). Again goes back to Shaded.
    pub(crate) fn toggle_visualized(&mut self) {
        use shapecraft_render::DisplayMode as D;
        self.display = if self.display == D::Visualized { D::Shaded } else { D::Visualized };
        if self.display == D::Visualized {
            // Briefly in the hint banner's place, as a small pill.
            self.notice = Some(("Visualized".into(), self.now + 1.5));
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        let text = text.into();
        log::info!("shown: {text}");
        self.toasts.push(Toast { text, until: self.now + 3.0, since: self.now, failure: None });
    }

    /// A failed step's message: it stays a little longer and offers Report…, which opens a report about it.
    pub fn fail_toast(&mut self, command: &str, params: &Value, text: impl Into<String>) {
        let text = text.into();
        log::info!("shown: {text}");
        let failure = shapecraft_report::draft::Failure {
            command: command.to_string(),
            params: serde_json::to_string_pretty(params).unwrap_or_default().chars().take(4000).collect(),
            error: text.clone(),
        };
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast { text, until: self.now + 6.0, since: self.now, failure: Some(failure) });
    }

    /// Opens the Items list so that `id` has a row in it: every folder holding it opens, and a filter that leaves it
    /// out goes back to All Items.
    pub(crate) fn reveal_item(&mut self, id: ItemId) {
        self.show_items = true;
        let doc = &self.session.doc;
        let listed = match self.items_filter {
            1 => doc.body(id).is_some(),
            2 => doc.sketch(id).is_some(),
            3 => doc.plane(id).is_some() || doc.axes.iter().any(|a| a.id == id),
            4 => doc.images.iter().any(|i| i.id == id),
            _ => true,
        };
        if !listed {
            self.items_filter = 0;
        }
        let mut up = self.session.doc.folder_of(id);
        while let Some(f) = up {
            if !self.items_expanded.insert(f) {
                break;
            }
            up = self.session.doc.folder_of(f);
        }
    }

    /// Move/Rotate's Auto-orientation (on unless switched off; remembered like a variant).
    pub(crate) fn auto_orient(&self) -> bool {
        self.variants.get(AUTO_ORIENT) != Some(&1)
    }

    /// Copies the picked tool variants into the settings (saved with them), so they outlast the project and the run.
    pub fn keep_variants(&mut self) {
        let kept = &self.settings.tool_variants;
        if self.variants.len() != kept.len() || self.variants.iter().any(|(k, v)| kept.get(k) != Some(v)) {
            self.settings.tool_variants = self.variants.iter().map(|(k, v)| (k.clone(), *v)).collect();
        }
    }

    pub(crate) fn variant(&self, label: &str) -> usize {
        let (names, default) = toolbar::variants(label);
        self.variants.get(label).copied().filter(|i| *i < names.len()).unwrap_or(default)
    }

    /// A toolbar button as the picked variant shows it: its sub-label, and for Pattern the tool it starts.
    pub(crate) fn with_variant(&self, d: toolbar::ToolDef) -> toolbar::ToolDef {
        let (names, _) = toolbar::variants(d.label);
        // A region's Offset Edge is always a chain (its sub-label says so), as observed.
        // Buttons without a cascade corner (the 26.200 sketch column's Scale, Offset Edge, Patterns) show no variant.
        if names.is_empty() || d.sub == Some("Chain") || !d.flyout {
            return d;
        }
        let i = self.variant(d.label);
        // The sketch toolset's Pattern keeps its own 2D icon for the linear variant.
        let icon = if d.icon == crate::icons::Icon::SketchPattern && i == 0 {
            d.icon
        } else {
            toolbar::variant_icon(d.label, i).unwrap_or(d.icon)
        };
        let mut out = toolbar::ToolDef { sub: names.get(i).copied(), icon, ..d };
        if d.label == "Pattern" {
            out.action = Action::Tool(if i == 1 { ToolKind::CircularPattern } else { ToolKind::Pattern });
        }
        if d.label == "Scale" {
            out.action = Action::Tool(if i == 0 { ToolKind::Scale } else { ToolKind::ScaleNonUniform });
        }
        out
    }

    /// A modeling tool you picked yourself: Cancel shows at the bottom from the
    /// start (26.200, s11-111).
    pub(super) fn picked_modify_tool(&self) -> bool {
        !self.predicted
            && self.session.active_sketch.is_none()
            && matches!(
                self.tool,
                Tool::Extrude(_)
                    | Tool::Fillet(_)
                    | Tool::Shell(_)
                    | Tool::OffsetFace(_)
                    | Tool::Revolve(_)
                    | Tool::RotateAxis(_)
                    | Tool::Pattern(_)
                    | Tool::CircularPattern(_)
                    | Tool::Scale(_)
                    | Tool::Loft(_)
                    | Tool::Sweep(_)
                    | Tool::Fill(_)
                    | Tool::BodyEdgeOffset(_)
                    | Tool::OffsetPlane(_)
                    | Tool::Boolean(_)
                    | Tool::Mirror(_)
                    | Tool::BodyMirror(_)
                    | Tool::Translate { .. }
                    | Tool::Align { .. }
                    | Tool::Onto(_)
                    | Tool::Move(_)
                    | Tool::Thread(_)
                    | Tool::Primitive(_)
                    | Tool::EdgePlane(_)
                    | Tool::PointPlane { .. }
                    | Tool::Plane3 { .. }
                    | Tool::Axis2 { .. }
                    | Tool::Midplane
                    | Tool::MidplanePick
            )
    }

    /// Places a picture on the selected planar face or construction plane (the top plane otherwise), sized to
    /// about half the view.
    pub fn insert_image(&mut self, path: &std::path::Path) -> Option<Value> {
        let mut params = match self.session.selection.first() {
            Some(&Pick::Face { body, face }) => json!({ "body": body.0, "face": face }),
            Some(&Pick::Plane { plane }) => json!({ "construction": plane.0 }),
            _ => json!({ "plane": "xy" }),
        };
        params["path"] = json!(path);
        params["width"] = json!((self.camera.distance * 0.5).clamp(1.0, 1e5).round());
        let out = self.run("insert_image", params)?;
        self.show_items = true;
        Some(out)
    }

    /// Selections step back with ⌘Z in the reference: a change of selection made while no tool runs (and no
    /// command ran) is recorded as an undo step of its own. Changes a command makes are part of its step.
    fn note_selection(&mut self) {
        let (seen, sketch, rev) = std::mem::take(&mut self.sel_seen);
        let quiet = matches!(self.tool, Tool::Idle) && self.area.is_none();
        let changed = seen != self.session.selection || sketch != self.session.active_sketch;
        if rev == self.session.revision && changed && quiet {
            self.session.record_selection(seen, sketch);
        }
        self.sel_seen = (self.session.selection.clone(), self.session.active_sketch, self.session.revision);
    }

    /// Shows the History sidebar with a step's parameters open (control channel).
    /// Whether the (single) selected face is flat.
    pub(crate) fn selected_face_is_flat(&self) -> bool {
        match self.session.selection.as_slice() {
            [Pick::Face { body, face }] => {
                self.session.doc.body(*body).is_none_or(|b| self.session.kernel.face_plane(&b.shape, *face).ok().flatten().is_some())
            }
            _ => true,
        }
    }

    pub(crate) fn open_history_step(&mut self, step: usize) {
        // The step open until now keeps a number still being typed in its card.
        step_card::settle_typed(self);
        self.show_history = true;
        self.history.open = Some(step);
        self.history.open_depth = Some((step, self.session.undo_depth()));
        self.history.editing = None;
        self.card.hidden = !self.settings.card_on_history_edit;
    }

    pub fn active_sketch_name(&self) -> Option<String> {
        self.session.active_sketch().map(|s| s.name.clone())
    }

    /// The blurred view for the frosted sidebars and the rect it was rendered for.
    /// The top of the hint banner and its stand-ins: 8 pt into the view, or 10 pt under the touch title pill (iPad).
    pub(crate) fn banner_y(&self) -> f32 {
        let bubble = if self.pen_bubble() { 37.0 } else { 0.0 };
        if self.compact {
            // A phone's corner title leaves the top middle free, unless a sidebar pushes the view's middle (and so
            // the banner, up to ~520 pt wide) over to it; the pen bubble beside it doesn't.
            let clear = self.viewport_rect.center().x - 270.0 > self.title_right;
            // A sideways iPhone keeps its clock in the middle of the top row: the banner goes under it.
            let y = self.viewport_rect.top() + 8.0 + if bubble > 0.0 || !clear { 50.0 } else { 0.0 };
            return y.max(self.viewport_rect.top() + crate::tablet::status_row() + 4.0);
        }
        (self.viewport_rect.top() + 8.0).max(self.pill_bottom + 10.0 + bubble)
    }

    /// "Apple Pencil (or Stylus) may not be connected" under the title: for the first seconds of a project on a touch
    /// screen, again after a finger taps the model, and while its card is open; until a pen is used. Only when the
    /// first run's answer was the pen (an empty or pre-0.7.7 "touch" answer counts), never for a mouse or trackpad.
    pub(crate) fn pen_bubble(&self) -> bool {
        let recent = |t: Option<f64>| t.is_some_and(|t| self.now - t < PEN_BUBBLE_SECS);
        self.pill_bottom > 0.0
            && !crate::tablet::view_only()
            && !crate::tablet::pen_seen()
            && !matches!(self.settings.tablet_device.as_str(), "keyboard" | "mouse")
            && (recent(self.touch_opened) || recent(self.pen_nudged) || self.pen_help)
    }

    pub(super) fn glass(&self) -> Option<(egui::TextureId, Rect)> {
        self.gpu.glass.map(|t| (t, self.view_rect))
    }

    pub fn item_selected(&self, id: ItemId) -> bool {
        self.session.selection.iter().any(|p| p.item() == Some(id))
    }

    /// A Grid Position was just picked: the grid and the axes show even when switched off.
    pub(crate) fn grid_flashing(&self) -> bool {
        self.grid_flash.is_some()
    }

    /// One frame of the workspace.
    pub fn ui(&mut self, ui: &mut egui::Ui, render_state: Option<&egui_wgpu::RenderState>) {
        shapecraft_doc::set_display_formats(self.feet_architectural, self.degrees_fractional);
        self.now = ui.input(|i| i.time);
        // A button or row holding egui's keyboard focus (Tab, or an accessibility client on macOS) would take every
        // key from a running tool, and Return would click it: a focused Cancel cancelled the pull (#138). While a
        // tool runs only text fields keep the focus.
        if !matches!(self.tool, tools::Tool::Idle)
            && let Some(id) = ui.memory(|m| m.focused())
            && !ui.ctx().text_edit_focused()
        {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        self.popup_had_keys = self.popup_takes_keys();
        // (A running tool's card is the exception: its Return applies the value and finishes the tool.)
        let running = self.is_live() && self.tool.opened_step().is_none();
        self.field_had_keys = !running && ui.ctx().text_edit_focused();
        self.poll_import(ui.ctx());
        self.poll_working(ui.ctx());
        if self.preview_pending() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        self.note_selection();
        if self.step_animation() {
            ui.ctx().request_repaint();
        }
        self.step_timeline(ui.ctx());
        self.step_video_export(ui.ctx());
        self.toasts.retain(|t| t.until > self.now);
        if self.notice.as_ref().is_some_and(|(_, until)| *until <= self.now) {
            self.notice = None;
        }
        if !self.toasts.is_empty() || self.notice.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some((_, since)) = self.undo_flash {
            if self.now - since < viewport::UNDO_FLASH_S {
                ui.ctx().request_repaint();
            } else {
                self.undo_flash = None;
            }
        }
        if let Some(until) = self.grid_flash {
            let until = if until.is_finite() { until } else { self.now + GRID_FLASH_S };
            self.grid_flash = (until > self.now).then_some(until);
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((until - self.now).max(0.0)));
        }

        // Inside a tablet's or phone's safe area (the ui itself has the whole screen).
        let full = ui.ctx().content_rect();
        ui.painter().rect_filled(full, 0.0, Tokens::window());
        // A touch screen has no title bar: sideways the title floats over the view; upright a slim bar takes 44 pt.
        let touch = crate::tablet::touch_ui();
        let title_h = match (touch, full.height() > full.width()) {
            (false, _) => Tokens::TITLEBAR_H,
            (true, true) => 44.0,
            (true, false) => 0.0,
        };
        let title = Rect::from_min_size(full.min, vec2(full.width(), title_h));
        let body_top = title.bottom();
        // A phone sideways: home and the name in the top-left corner, the columns under it (iPhone Duo).
        self.compact = touch && crate::tablet::small_screen() && title_h == 0.0;
        self.left_top = if self.compact {
            crate::tablet::left_top(full.top() + COMPACT_TITLE_H, full.left())
        } else {
            crate::tablet::left_top(body_top + 9.0, full.left())
        };
        self.right_top = crate::tablet::right_top(body_top + 9.0, full.right());
        let gap = Tokens::GAP;
        // The Drawings workspace hides the Items sidebar (as observed).
        // A tablet keeps the Items column at its narrowest for room to model; a drag there stays on the tablet.
        // A touch screen starts the Items column 276 pt wide; a drag there stays here.
        let saved = if crate::tablet::touch_ui() { self.items_w_here.unwrap_or(ITEMS_TOUCH_W) } else { self.settings.items_width };
        let items_w = self.items_drag.unwrap_or(saved);
        let items_w = if items_w.is_finite() { items_w.clamp(ITEMS_MIN_W, ITEMS_MAX_W) } else { Tokens::SIDEBAR_W };
        let teaching = self.tutorial.is_some();
        if teaching {
            self.tutorial_tick();
        }
        // A view-only phone has neither sidebar: nothing in them is for looking.
        if crate::tablet::view_only() {
            self.show_items = false;
            self.show_history = false;
        }
        let items_rect = (self.show_items && self.drawings.is_none() && !teaching).then(|| {
            Rect::from_min_max(
                pos2(full.left() + gap, self.left_top - 1.0),
                // (Its footer buttons keep above the home indicator's strip.)
                pos2(
                    full.left() + gap + items_w,
                    crate::tablet::above_home_strip(ui.ctx(), crate::tablet::left_bottom(full.bottom(), full.left())) - 8.0,
                ),
            )
        });
        let side_open = match &self.drawings {
            Some(d) => d.props,
            None if self.visualizing => self.vis_sidebar,
            None if self.printing => !teaching,
            None => self.show_history && !teaching,
        };
        // On a phone the Visualize sheet takes two fifths of the width.
        let side_w = if self.compact && self.visualizing && self.drawings.is_none() {
            (full.width() * 0.4).max(Tokens::HISTORY_W)
        } else if self.visualizing && self.drawings.is_none() {
            // Visualization's column is a little wider than History (measured 286 vs 278 pt).
            Tokens::HISTORY_W + 8.0
        } else {
            Tokens::HISTORY_W
        };
        let history_rect = side_open.then(|| {
            Rect::from_min_max(
                pos2(full.right() - gap - side_w, self.right_top - 1.0),
                pos2(full.right() - gap, crate::tablet::right_bottom(full.bottom(), full.right()) - 8.0),
            )
        });
        // The columns slide in and out (crate::motion), and the view's edges ride with them: the tools docked beside
        // a column are carried along, overshoot and all.
        let items_edge = crate::motion::column(ui.ctx(), "items", items_rect, crate::motion::Edge::Left);
        // History and Visualization's panel are columns of their own: entering or leaving Visualization throws one
        // out to the right and slides the other in once it has made way (~0.15 s apart).
        let vis_side = self.visualizing && self.drawings.is_none();
        let (side_name, other) = if vis_side { ("side-vis", "side") } else { ("side", "side-vis") };
        let _ = crate::motion::column(ui.ctx(), other, None, crate::motion::Edge::Right);
        let delay = if crate::motion::column_leaving(ui.ctx(), other) { 0.15 } else { 0.0 };
        let side_edge = crate::motion::column_after(ui.ctx(), side_name, history_rect, crate::motion::Edge::Right, delay);
        self.side_column = side_name;
        let vp_left = items_edge.map_or(full.left(), |x| x.max(full.left() - 3.0) + 3.0);
        let vp_right = side_edge.map_or(full.right(), |x| x.min(full.right() + 3.0) - 3.0);
        self.viewport_rect = Rect::from_min_max(pos2(vp_left, body_top), pos2(vp_right, full.bottom()));
        // The 3D view runs under the status bar, home bar and rounded corners (the safe-area insets a phone or
        // tablet page reports) as on a tablet app; the controls above stay inside `full`. Same rect on a computer.
        let screen = ui.ctx().viewport_rect();
        let view_top = if title_h > 0.0 { body_top } else { screen.top() };
        self.view_rect = Rect::from_min_max(pos2(screen.left(), view_top), screen.max);
        ui.painter().with_clip_rect(screen).rect_filled(screen, 0.0, Tokens::window());

        crate::tablet::set_pen_hold_menu(self.settings.pen_hold_menu);
        // What was just drawn shows its sizes until something is picked or its sketch closes.
        if !self.just_drawn.is_empty()
            && (!self.session.selection.is_empty()
                || self.just_drawn.iter().any(|p| p.sketch().is_none() || p.sketch() != self.session.active_sketch))
        {
            self.just_drawn.clear();
        }
        self.forget_label_spots();
        self.update_preview();
        self.say_mirror_refusal(ui.ctx());
        if self.printing {
            let _ = self.print_scene();
            self.print_frame();
        }
        // Viewport first so the floating controls drawn after it win the hit test.
        let began = std::time::Instant::now();
        let clip = ui.clip_rect();
        ui.set_clip_rect(screen);
        self.viewport(ui, render_state);
        ui.set_clip_rect(clip);
        self.view_ms = began.elapsed().as_secs_f32() * 1000.0;
        if teaching {
            self.tutorial_controls(ui);
            self.tutorial_cube(ui);
        } else {
            self.floating_controls(ui);
        }
        self.walkthrough_banner(ui);
        self.timeline_dock(ui);
        self.step_switcher(ui.ctx());
        if touch {
            panels::touch_title(self, ui, title);
        } else {
            panels::titlebar(self, ui, title);
        }
        // What's drawn between begin and end is the column (it slides; crate::motion).
        let items_begin = crate::motion::column_begin(ui);
        if let Some(r) = items_rect {
            panels::items_sidebar(self, ui, r);
            // Its right edge resizes it.
            let edge = Rect::from_min_max(pos2(r.right() - 3.0, r.top()), pos2(r.right() + 4.0, r.bottom()));
            let resp = ui.interact(edge, ui.scope_id().with("items-edge"), egui::Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.dragged()
                && let Some(p) = resp.interact_pointer_pos()
            {
                self.items_drag = Some((p.x - r.left()).clamp(ITEMS_MIN_W, ITEMS_MAX_W));
            }
            if resp.drag_stopped()
                && let Some(w) = self.items_drag.take()
            {
                if crate::tablet::touch_ui() {
                    self.items_w_here = Some(w.round());
                } else {
                    self.settings.items_width = w.round();
                }
            }
        }
        // No list on screen (a drawing, the list hidden): a name being typed there ends, or it would go on holding
        // the keyboard with nothing to type into.
        if (!self.show_items || self.drawings.is_some() || teaching) && matches!(self.renaming, Some((Some(_), ..))) {
            self.renaming = None;
        }
        crate::motion::column_end(ui, "items", items_begin);
        let side_begin = crate::motion::column_begin(ui);
        if let Some(r) = history_rect {
            // History, Visualize and a drawing's properties take turns here: the new one fades in.
            let page = crate::motion::swap_begin(ui);
            let which = if self.drawings.is_some() {
                2
            } else if self.visualizing {
                1
            } else if self.printing {
                3
            } else {
                0
            };
            if self.drawings.is_some() {
                drawings::properties(self, ui, r);
            } else if self.printing {
                print::sidebar(self, ui, r);
            } else if self.visualizing {
                if self.session.selection.is_empty() {
                    self.vis_changing = false;
                    self.vis_eyedrop = false;
                }
                visual::sidebar(self, ui, r);
                visual::used_menu(self, ui);
            } else {
                history::sidebar(self, ui, r);
            }
            crate::motion::swap_end(ui, "side-page", page, which);
        }
        crate::motion::column_end(ui, self.side_column, side_begin);
        // The other right-hand column, on its way out: its last picture is thrown off to the right.
        let leaving = if self.side_column == "side" { "side-vis" } else { "side" };
        let none = crate::motion::column_begin(ui);
        crate::motion::column_end(ui, leaving, none);
        step_card::show(self, ui);
        panels::popups(self, ui);
        if self.switcher_in() > 0.0 {
            drawings::switcher(self, ui, full);
        }
        if self.drawing_prefs.is_some()
            || self.export_choice.is_some()
            || self.export.is_some()
            || self.import_sheet.is_some()
            || self.import_prefs.is_some()
            || self.importing.is_some()
            || self.working.is_some()
            || self.prefs_open
            || self.nav_presets.is_some()
            || self.variables_dialog.is_some()
            || self.video_dialog.is_some()
            || self.video_job.is_some()
            || self.screenshotting && !self.visualizing && self.drawings.is_none()
        {
            // Modals sit above everything, the 3D view included, and take every click.
            egui::Area::new(ui.scope_id().with("modal-layer")).order(egui::Order::Foreground).fixed_pos(full.min).show(ui.ctx(), |ui| {
                let _ = ui.allocate_rect(full, egui::Sense::click());
                // Each grows in and out on its own, so one opened over another (Navigation Presets over Preferences)
                // still moves (crate::motion::nested).
                use crate::motion::nested;
                nested(ui, "drawing-prefs", self.drawing_prefs.is_some(), |ui| drawings::prefs_dialog(self, ui, full));
                nested(ui, "drawing-export", self.export_choice.is_some(), |ui| drawings::export_dialog(self, ui, full));
                nested(ui, "export", self.export.is_some(), |ui| export::dialog(self, ui, full));
                nested(ui, "import-sheet", self.import_sheet.is_some(), |ui| import_project::dialog(self, ui, full));
                nested(ui, "import-prefs", self.import_prefs.is_some(), |ui| import_prefs::dialog(self, ui, full));
                nested(ui, "importing", self.importing.is_some(), |ui| importing::card(self, ui, full));
                nested(ui, "working", self.working.is_some(), |ui| working::card(self, ui, full));
                let shot = self.screenshotting && !self.visualizing && self.drawings.is_none();
                nested(ui, "screenshot", shot, |ui| shot_dialog::dialog(self, ui, full));
                let vid = self.video_dialog.is_some() || self.video_job.is_some();
                nested(ui, "video-export", vid, |ui| self.video_export_modal(ui, full));
                prefs::modals(self, ui, full);
            });
        }
        if self.help_open {
            prefs::help(self, ui, full);
        }
        if crate::tablet::view_only() && !self.settings.view_only_seen {
            panels::viewer_welcome(self, ui, full);
        }
        self.keyboard(ui);
        if std::mem::take(&mut self.copy_shot) {
            match self.copy_screenshot(ui.ctx()) {
                Ok(()) => self.toast("Screenshot copied"),
                Err(e) => self.toast(format!("Couldn't copy the view: {e}")),
            }
        }
    }

    /// A click outside a popup closes it, except the click that just opened it.
    pub(crate) fn just_opened(&self) -> bool {
        self.now - self.popup_opened_at < 1e-6
    }
}

#[cfg(test)]
mod pull_limit {
    use super::*;

    /// A History step pulled past the limit keeps the green of the biggest that worked, with its shape.
    #[test]
    fn a_pull_past_the_limit_keeps_its_green() {
        let mut l = PullLimit::default();
        let look = history::StepLook { made: vec![[glam::DVec3::splat(2.0); 3]], ..Default::default() };
        let mut good = Preview::new("2".into(), 0.0, Ok(shapecraft_doc::Document::default()));
        good.look = Some((3, look));
        l.learn(2.0, &mut good);
        let mut failed = Preview::new("3".into(), 0.0, Err(shapecraft_engine::EngineError::BadParams("no".into())));
        l.learn(3.0, &mut failed);
        assert!(failed.doc.is_some());
        let kept = failed.look.as_ref().map(|(s, l)| (*s, l.made.len()));
        assert_eq!(kept, Some((3, 1)), "the green at the limit stays with it");
    }

    /// A fillet pulled past what the part can take finds the limit and stays there, showing the biggest that worked.
    #[test]
    fn a_pull_past_the_limit_stays_at_it() {
        let mut l = PullLimit::default();
        let mut size = 0.0;
        for step in 0..40 {
            // Pulled to 10 at once; sizes up to 2.97 work.
            size = l.reach(if step == 0 { 1.0 } else { 10.0 });
            let doc = (size <= 2.97).then(shapecraft_doc::Document::default);
            let mut p = Preview { key: format!("{size}"), computed_at: 0.0, doc, error: None, look: None };
            l.learn(size, &mut p);
            assert!(p.doc.is_some(), "something rounded shows all the way ({size})");
        }
        assert!((2.88..=2.97).contains(&size), "{size}");
        assert_eq!(l.reach(2.0), 2.0, "back under the limit it follows the pointer");
    }
}

impl Workspace {
    /// Moves the switcher along: in over 0.5 s, out over 0.3 s (measured frame by frame).
    fn step_switcher(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
        let before = self.switcher_t;
        self.switcher_t = if self.switcher { (before + dt / 0.5).min(1.0) } else { (before - dt / 0.3).max(0.0) };
        if self.switcher_t != before || (self.switcher && self.switcher_t < 1.0) || (!self.switcher && self.switcher_t > 0.0) {
            ctx.request_repaint();
        }
    }

    /// How far in the switcher is shown, 0–1: it eases out on the way in (fast, then a long settle) and on the way
    /// out, as observed.
    pub(crate) fn switcher_in(&self) -> f32 {
        let t = self.switcher_t.clamp(0.0, 1.0);
        if self.switcher { 1.0 - (1.0 - t).powi(4) } else { t * t }
    }
}
