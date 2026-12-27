//! The floating left toolbar column: which tools show for the selection or running tool, which one is lit,
//! and drawing the column.

use egui::{Color32, Rect, Stroke, Ui, pos2, vec2};
use shapecraft_doc::{HistoryStep, Pick};
use shapecraft_engine::{SelectionKind, history};

use crate::icons::{self, Icon};
use crate::theme::{Tokens, radius};
use crate::workspace::Workspace;
use crate::workspace::step_card::{carded_step, settle_typed};
use crate::workspace::toolbar::{self, Action, ToolDef, ToolKind, UiAction};
use crate::workspace::tools::Tool;

const EXIT_SKETCHING: ToolDef =
    ToolDef { icon: Icon::Close, label: "Exit Sketching", sub: None, keys: "", action: Action::Ui(UiAction::ExitSketching), flyout: false };

/// Preferences ▸ Select button in the sketch column.
const SELECT: ToolDef =
    ToolDef { icon: Icon::Select, label: "Select", sub: None, keys: "", action: Action::Ui(UiAction::SelectTool), flyout: false };

/// Visualization's only tool under Search: back to modeling (as observed).
const EXIT_VISUALIZATION: ToolDef =
    ToolDef { icon: Icon::Close, label: "Exit Visualization", sub: None, keys: "", action: Action::Ui(UiAction::Modeling), flyout: false };

/// The Print workspace's way back.
const EXIT_PRINT: ToolDef =
    ToolDef { icon: Icon::Close, label: "Exit Print", sub: None, keys: "", action: Action::Ui(UiAction::Print), flyout: false };

/// Scale in 3D (the first one the lists have is a sketch's).
const SCALE: ToolDef =
    ToolDef { icon: Icon::Scale, label: "Scale", sub: None, keys: "S", action: Action::Tool(ToolKind::Scale), flyout: false };

/// The button of the tool that makes a step like this one. None for a step no tool makes (an import, a copy).
fn step_tool_def(h: &HistoryStep) -> Option<ToolDef> {
    let param = |key: &str| h.entries.first().and_then(|e| e.params.get(key));
    let by_axis_tool = || h.entries.first().is_some_and(|e| history::by_axis_tool(&e.params));
    let def = match h.kind.as_str() {
        // Named for its shape: "Box", "Cylinder"…
        "primitive" => toolbar::def_for_label(param("kind").and_then(|k| k.as_str()).unwrap_or("box")),
        "translate" | "move_faces" => toolbar::def_for(ToolKind::Move),
        "rotate" if !by_axis_tool() => toolbar::def_for(ToolKind::Move),
        "scale" => Some(SCALE),
        kind => {
            let name = history::feature(kind)?.name;
            match super::command_search::tool_for(kind) {
                Some(tool) => toolbar::def_for(tool),
                None if name.starts_with("Plane - ") || name.starts_with("Axis - ") => toolbar::def_for_label(name),
                None => None,
            }
        }
    };
    def.map(|d| ToolDef { sub: None, flyout: false, ..d })
}

/// The contextual middle group of the toolbar, and the run-time sub-label of its first button.
pub(in crate::workspace) fn context_tools(ws: &Workspace) -> (Vec<ToolDef>, Option<String>) {
    let mut v = Vec::new();
    if let Some(d) = &ws.drawings {
        return match &d.view_tool {
            Some(t) if t.has_done() => (toolbar::VIEW_DONE.to_vec(), None),
            Some(_) => (toolbar::VIEW_CANCEL.to_vec(), None),
            None => (toolbar::DRAWINGS.to_vec(), None),
        };
    }
    if ws.creating_drawing {
        return (toolbar::CREATE_DRAWING.to_vec(), None);
    }
    if ws.printing {
        if ws.session.selection.is_empty() {
            return (vec![EXIT_PRINT], None);
        }
        return (vec![toolbar::SELECTION_HEAD, EXIT_PRINT], None);
    }
    // Visualization: with something picked, Deselect All comes first and nothing else joins (no Delete).
    if ws.visualizing {
        if ws.session.selection.is_empty() {
            return (vec![EXIT_VISUALIZATION], None);
        }
        return (vec![toolbar::SELECTION_HEAD, EXIT_VISUALIZATION], None);
    }
    if ws.session.active_sketch.is_some() && !ws.session.selection.iter().any(|p| matches!(p, Pick::Region { .. })) {
        v.push(EXIT_SKETCHING);
        if ws.settings.sketch_select_button {
            v.push(SELECT);
        }
        v.extend_from_slice(toolbar::SKETCHING);
        return (v, ws.active_sketch_name());
    }
    // Offset Edge on a region outside a sketch makes a new sketch: the sketch column, no plane yet (s11-075).
    if matches!(ws.tool, Tool::PickPlane { .. }) || ws.sketch_column_no_plane() {
        v.push(EXIT_SKETCHING);
        v.extend_from_slice(toolbar::SKETCHING);
        return (v, Some("No active plane".into()));
    }
    if ws.running_tool().is_some() {
        return (toolbar::IDLE.to_vec(), None);
    }
    let many = ws.session.selection.len() > 1;
    let set: &[ToolDef] = match ws.session.selection_kind() {
        SelectionKind::Nothing => return (toolbar::IDLE.to_vec(), None),
        SelectionKind::Regions => toolbar::REGION,
        SelectionKind::Faces if many => toolbar::FACES,
        SelectionKind::Faces if !ws.selected_face_is_flat() => toolbar::CURVED_FACE,
        SelectionKind::Faces => toolbar::FACE,
        SelectionKind::Edges if many => toolbar::EDGES,
        SelectionKind::Edges => toolbar::EDGE,
        SelectionKind::Bodies if any_mesh_picked(ws) => {
            if many {
                toolbar::MESHES
            } else {
                toolbar::MESH
            }
        }
        SelectionKind::Bodies if many => toolbar::BODIES,
        SelectionKind::Bodies => toolbar::BODY,
        SelectionKind::Mixed => toolbar::MIXED,
        SelectionKind::SketchEntities if ws.session.active_sketch.is_none() => match ws.session.selection[..] {
            [Pick::SketchEntity { sketch, entity }]
                if matches!(
                    ws.session.doc.sketch(sketch).and_then(|k| k.entities.get(entity as usize)),
                    Some(shapecraft_doc::SketchEntity::Line { .. })
                ) =>
            {
                toolbar::CURVE_LINE_OUT
            }
            _ => toolbar::CURVES_OUT,
        },
        SelectionKind::SketchEntities => toolbar::SKETCHING,
        SelectionKind::Planes => toolbar::PLANE,
        SelectionKind::Axes | SelectionKind::Images | SelectionKind::Lights => &[],
    };
    v.push(toolbar::SELECTION_HEAD);
    // Thread is offered for a cylinder's wall or a hole only, not a cone, sphere or fillet.
    let threadable = || {
        ws.session.selection.iter().all(|p| match *p {
            shapecraft_doc::Pick::Face { body, face } => shapecraft_engine::cmd::thread_face(&ws.session, body, face).is_some(),
            _ => false,
        })
    };
    let cylinder = set.iter().any(|d| d.action == Action::Tool(ToolKind::Thread)) && threadable();
    v.extend(set.iter().filter(|d| d.action != Action::Tool(ToolKind::Thread) || cylinder).copied());
    // Booleans take only closed mesh bodies (an open mesh shows none).
    let open_mesh = ws
        .session
        .selection
        .iter()
        .any(|p| p.body().and_then(|b| ws.session.doc.body(b)).and_then(|b| b.facets.as_ref()).is_some_and(|f| !f.is_closed()));
    if open_mesh {
        v.retain(|d| !matches!(d.label, "Union" | "Subtract" | "Intersect"));
    }
    // Bodies that don't overlap at all: no booleans. Judged by their boxes,
    // so bodies that only might overlap keep them. Union from the menu still runs and joins nothing.
    if !open_mesh && !bodies_overlap(ws) {
        v.retain(|d| !matches!(d.label, "Union" | "Subtract" | "Intersect"));
    }
    // Faces that aren't all flat can't be extruded, lofted, revolved or swept (s24 matrix: Shell on a cylinder).
    if many && ws.session.selection_kind() == SelectionKind::Faces {
        let curved = ws.session.selection.iter().any(|p| match *p {
            Pick::Face { body, face } => {
                ws.session.doc.body(body).is_some_and(|b| ws.session.kernel.face_plane(&b.shape, face).ok().flatten().is_none())
            }
            _ => false,
        });
        if curved {
            // Nor shelled (a cylinder's faces together offer no Shell).
            v.retain(|d| !matches!(d.label, "Extrude" | "Loft" | "Revolve" | "Sweep" | "Shell"));
        }
        // Two flat faces: an axis where they meet (unless parallel) and a plane between them. Loft stays.
        let normals: Vec<_> = ws
            .session
            .selection
            .iter()
            .filter_map(|p| match *p {
                Pick::Face { body, face } => {
                    ws.session.doc.body(body).and_then(|b| ws.session.kernel.face_plane(&b.shape, face).ok().flatten())
                }
                _ => None,
            })
            .map(|p| p.normal.normalize_or_zero())
            .collect();
        let two_flat = ws.session.selection.len() == 2 && normals.len() == 2;
        let parallel = two_flat && normals[0].cross(normals[1]).length() < 1e-6;
        v.retain(|d| match d.label {
            "Plane - Midplane" => two_flat,
            "Axis - 2 Planes" => two_flat && !parallel,
            _ => true,
        });
    }
    // A round edge has no line to put an axis along or a plane through (s24 matrix); a straight one doesn't close
    // round anything to split by.
    if let [Pick::Edge { body, edge }] = ws.session.selection.as_slice()
        && let Some(b) = ws.session.doc.body(*body)
    {
        if matches!(ws.session.kernel.edge_curve(&b.shape, *edge), Ok(shapecraft_kernel::EdgeCurve::Line { .. })) {
            v.retain(|d| d.label != "Split Body");
        } else {
            v.retain(|d| !matches!(d.label, "Axis - Along Edge" | "Plane - Through Edge"));
        }
    }
    (v, ws.session.selection_summary())
}

/// Whether any two of the picked bodies' boxes overlap (true with fewer than two bodies picked).
fn bodies_overlap(ws: &Workspace) -> bool {
    let mut ids: Vec<_> = ws.session.selection.iter().filter_map(|p| p.body()).collect();
    ids.sort();
    ids.dedup();
    if ids.len() < 2 {
        return true;
    }
    let boxes: Vec<([f32; 3], [f32; 3])> = ids
        .iter()
        .filter_map(|id| ws.session.doc.body(*id))
        .filter_map(|b| {
            let mut it = b.mesh.positions.iter();
            let first = *it.next()?;
            Some(it.fold((first, first), |(lo, hi), q| {
                ([lo[0].min(q[0]), lo[1].min(q[1]), lo[2].min(q[2])], [hi[0].max(q[0]), hi[1].max(q[1]), hi[2].max(q[2])])
            }))
        })
        .collect();
    if boxes.len() < ids.len() {
        return true;
    }
    let eps = 1e-4f32;
    boxes.iter().enumerate().any(|(i, a)| boxes[i + 1..].iter().any(|b| (0..3).all(|k| a.0[k] < b.1[k] - eps && b.0[k] < a.1[k] - eps)))
}

/// The running tool's options, shown when its button is clicked again (behind its ≡ in 26.200): (option, on).
pub(super) fn tool_options(ws: &Workspace) -> Vec<(ToolDef, bool)> {
    match &ws.tool {
        Tool::Mirror(t) if ws.session.active_sketch.is_none() => vec![(toolbar::KEEP_ORIGINALS, t.keep)],
        Tool::BodyMirror(t) => vec![(toolbar::KEEP_ORIGINAL, t.keep)],
        Tool::Boolean(t) => {
            vec![(if t.op == "subtract" { toolbar::KEEP_ORIGINALS_OF } else { toolbar::KEEP_ORIGINALS }, t.keep_label() != "Off")]
        }
        Tool::Translate { copy, .. } => vec![(toolbar::COPY_OPTION, *copy)],
        // Bodies only: sketch curves keep their sketch's frame.
        Tool::Move(t) if !t.items.is_empty() && t.align.is_none() => vec![(toolbar::AUTO_ORIENT_OPTION, ws.auto_orient())],
        Tool::CircularPattern(t) if !t.items.is_empty() => vec![(toolbar::UNIFORM_OPTION, t.uniform)],
        Tool::Pattern(_) => vec![(toolbar::PATTERN_TYPE, false)],
        Tool::BodyEdgeOffset(_) => vec![(toolbar::OFFSET_EDGE_TYPE, false)],
        Tool::Onto(t) if !t.project => vec![(toolbar::FLIP_ALIGNMENT, t.flip)],
        // Project as Edge's card has only its two pick rows (s11-137).
        Tool::Onto(_) => vec![(toolbar::ITEMS_TO_PROJECT, false)],
        _ => Vec::new(),
    }
}

/// While a tool waits for more picks, the toolbar's middle is only its option(s), then Done once there's something
/// to apply, then Cancel (as observed, 324–334). `None` for tools that keep the full set.
pub(super) fn tool_mode(ws: &Workspace) -> Option<Vec<ToolDef>> {
    let on_off = |def: ToolDef, on: bool| ToolDef { sub: Some(if on { "On" } else { "Off" }), ..def };
    // Measure takes the column: Exit Measure and the mode (as observed, L24).
    if ws.measuring && matches!(ws.tool, Tool::Idle) && ws.drawings.is_none() && !ws.visualizing {
        let names = toolbar::variants("Measure mode").0;
        let i = ws.variant("Measure mode");
        let mode = ToolDef {
            sub: names.get(i).copied(),
            icon: toolbar::variant_icon("Measure mode", i).unwrap_or(Icon::Measure),
            ..toolbar::MEASURE_MODE
        };
        return Some(vec![toolbar::EXIT_MEASURE, mode]);
    }
    if ws.sketch_transform().is_some() {
        return None;
    }
    // Section View picking its reference: nothing in the middle (s11-117).
    if ws.section_pick.is_some() {
        return Some(Vec::new());
    }
    if let Some(s) = ws.section.filter(|s| s.editing && matches!(ws.tool, Tool::Idle)) {
        return Some(vec![toolbar::DELETE_SECTION, on_off(toolbar::SECTION_2D, s.flat.is_some()), on_off(toolbar::SECTION_ONLY, s.only)]);
    }
    // 26.200 keeps the toolset for these too: options behind the running tool's ≡, Cancel / Done at the bottom.
    if matches!(
        ws.tool,
        Tool::Pattern(_)
            | Tool::Mirror(_)
            | Tool::BodyMirror(_)
            | Tool::BodyEdgeOffset(_)
            | Tool::Translate { .. }
            | Tool::RotateAxis(_)
            | Tool::Align { .. }
            | Tool::CircularPattern(_)
            | Tool::Onto(_)
    ) {
        return None;
    }
    let mut v = match &ws.tool {
        // Text hides the column (its Cancel / Done sit at the bottom of the view, s11-072/074).
        Tool::Text { .. } => return Some(Vec::new()),
        Tool::Pattern(t) if t.pulled() => vec![toolbar::TOOL_DONE],
        Tool::Pattern(_) => vec![toolbar::PATTERN_TYPE],
        // Sketch Mirror keeps the sketch column (Cancel sits at the bottom, s11-091).
        Tool::Mirror(_) if ws.session.active_sketch.is_some() => return None,
        Tool::Mirror(t) => vec![on_off(toolbar::KEEP_ORIGINALS, t.keep)],
        // As observed (348): once pulled, Done takes Cancel's place.
        Tool::BodyEdgeOffset(t) if t.distance.abs() > 1e-9 => return Some(vec![toolbar::TOOL_DONE, toolbar::OFFSET_EDGE_TYPE]),
        Tool::BodyEdgeOffset(_) => vec![toolbar::OFFSET_EDGE_TYPE],
        // 26.200 keeps the body column for Union/Subtract/Intersect; Cancel and Done sit at the bottom (s11-112).
        Tool::Boolean(_) => return None,
        #[allow(unreachable_patterns)]
        Tool::Boolean(t) => {
            let keep = if t.op == "subtract" { toolbar::KEEP_ORIGINALS_OF } else { toolbar::KEEP_ORIGINALS };
            let keep = ToolDef { sub: Some(t.keep_label()), ..keep };
            if t.ready() { vec![toolbar::TOOL_DONE, keep] } else { vec![keep] }
        }
        Tool::Translate { copy, to: Some(_), .. } => vec![toolbar::TOOL_DONE, on_off(toolbar::COPY_OPTION, *copy)],
        Tool::Translate { copy, .. } => vec![on_off(toolbar::COPY_OPTION, *copy)],
        Tool::RotateAxis(t) if t.angle.abs() > 1e-9 || ws.is_live() => vec![toolbar::TOOL_DONE],
        Tool::Align { to: Some(_), .. } => vec![toolbar::TOOL_DONE],
        Tool::Align { .. } | Tool::RotateAxis(_) => Vec::new(),
        Tool::CircularPattern(t) if t.about.is_some() => vec![toolbar::TOOL_DONE],
        Tool::CircularPattern(_) => Vec::new(),
        _ => return None,
    };
    v.push(toolbar::TOOL_CANCEL);
    Some(v)
}

pub(in crate::workspace) fn is_active(ws: &Workspace, def: &ToolDef) -> bool {
    use crate::workspace::toolbar::ToolKind as K;
    if let (Action::Tool(k), Tool::Await { kind, .. }) = (def.action, &ws.tool)
        && k == *kind
    {
        return true;
    }
    match (def.action, &ws.tool) {
        (Action::Ui(UiAction::SelectTool), Tool::Idle) => true,
        (Action::Tool(K::Line), Tool::Line { .. })
        | (Action::Tool(K::Rectangle), Tool::Rectangle { .. } | Tool::Rect3 { .. })
        | (Action::Tool(K::Polygon), Tool::Polygon { .. })
        | (Action::Tool(K::Slot), Tool::Slot { .. })
        | (Action::Tool(K::Extend), Tool::Extend { .. })
        | (Action::Tool(K::Spline), Tool::Spline { .. })
        | (Action::Tool(K::Arc), Tool::Arc { .. })
        | (
            Action::Tool(K::Ellipse),
            Tool::Ellipse { .. } | Tool::ByPoints { shape: crate::workspace::tools::PointShape::EllipseBox, .. },
        )
        | (
            Action::Tool(K::Circle),
            Tool::Circle { .. }
            | Tool::ByPoints { shape: crate::workspace::tools::PointShape::Circle2 | crate::workspace::tools::PointShape::Circle3, .. },
        )
        | (Action::Tool(K::Extrude), Tool::Extrude(_))
        | (Action::Tool(K::Shell), Tool::Shell(_))
        | (Action::Tool(K::Fillet), Tool::Fillet(crate::workspace::tools::FilletTool { chamfer: false, .. }))
        | (Action::Tool(K::Chamfer), Tool::Fillet(crate::workspace::tools::FilletTool { chamfer: true, .. }))
        | (Action::Tool(K::Move), Tool::Move(crate::workspace::tools::MoveTool { align: None, .. }))
        | (Action::Tool(K::Pattern), Tool::Pattern(_))
        | (Action::Tool(K::OffsetFace), Tool::OffsetFace(_))
        | (Action::Tool(K::Thread), Tool::Thread(_))
        | (Action::Tool(K::Scale), Tool::Scale(_))
        | (Action::Tool(K::ScaleNonUniform), Tool::Scale(_))
        | (Action::Tool(K::Loft), Tool::Loft(_))
        | (Action::Tool(K::Sweep), Tool::Sweep(_))
        | (Action::Tool(K::Fill), Tool::Fill(_))
        | (Action::Tool(K::Trim), Tool::Trim { .. })
        | (Action::Tool(K::OffsetEdge), Tool::OffsetEdge(_))
        | (Action::Tool(K::RotateAxis), Tool::RotateAxis(_))
        | (Action::Tool(K::Mirror), Tool::BodyMirror(_))
        | (Action::Tool(K::OffsetPlane), Tool::OffsetPlane(_))
        | (Action::Tool(K::CircularPattern), Tool::CircularPattern(_))
        | (Action::Tool(K::Project), Tool::Project)
        | (Action::Tool(K::Text), Tool::Text { .. })
        | (Action::Tool(K::SketchFillet), Tool::SketchFillet { chamfer: false, .. })
        | (Action::Tool(K::SketchChamfer), Tool::SketchFillet { chamfer: true, .. })
        | (Action::Tool(K::Axis2), Tool::Axis2 { .. })
        | (Action::Tool(K::PlanePerpEdge), Tool::PointPlane { perp: true, .. })
        | (Action::Tool(K::PlaneParFace), Tool::PointPlane { perp: false, .. })
        | (Action::Tool(K::Align), Tool::Align { .. })
        | (Action::Tool(K::Align), Tool::Move(crate::workspace::tools::MoveTool { align: Some(_), .. }))
        | (Action::Tool(K::ReplaceFace), Tool::Onto(crate::workspace::tools::OntoTool { project: false, .. }))
        | (Action::Tool(K::ProjectEdge), Tool::Onto(crate::workspace::tools::OntoTool { project: true, sketch: false, .. }))
        | (Action::Tool(K::Project), Tool::Onto(crate::workspace::tools::OntoTool { sketch: true, .. }))
        | (Action::Tool(K::Translate), Tool::Translate { .. })
        | (Action::Tool(K::Union), Tool::Boolean(crate::workspace::tools::BooleanTool { op: "union", .. }))
        | (Action::Tool(K::Subtract), Tool::Boolean(crate::workspace::tools::BooleanTool { op: "subtract", .. }))
        | (Action::Tool(K::Intersect), Tool::Boolean(crate::workspace::tools::BooleanTool { op: "intersect", .. }))
        | (Action::Tool(K::PlaneEdge), Tool::EdgePlane(crate::workspace::tools::EdgePlaneTool { through: true, .. }))
        | (Action::Tool(K::PlaneCurve), Tool::EdgePlane(crate::workspace::tools::EdgePlaneTool { through: false, .. }))
        | (Action::Tool(K::Plane3), Tool::Plane3 { .. })
        | (Action::Ui(crate::workspace::toolbar::UiAction::Midplane), Tool::Midplane | Tool::MidplanePick)
        | (Action::Tool(K::Revolve), Tool::Revolve(_)) => true,
        // Waiting for a plane, the tool that will start on it is shown on (Line unless another was picked).
        (Action::Tool(kind), Tool::PickPlane { .. }) => ws.pending_tool == Some(kind),
        (Action::Tool(K::Mirror), Tool::Mirror(t)) => !t.split,
        (Action::Tool(K::SplitBody), Tool::Mirror(t)) => t.split,
        (Action::Flyout(cat), _) => ws.flyout.is_some_and(|(c, _)| c == cat) || ws.flyout_sub.is_some_and(|(c, _)| c == cat),
        (Action::Ui(UiAction::Modeling), _) => ws.drawings.is_none() && !ws.visualizing && !ws.printing,
        (Action::Ui(UiAction::Visualization), _) => ws.visualizing,
        (Action::Ui(UiAction::Print), _) => ws.printing,
        (Action::Ui(UiAction::Drawings), _) => ws.drawings.is_some() || ws.switcher,
        (Action::Ui(UiAction::ToggleItems), _) => ws.show_items,
        _ => false,
    }
}

impl Workspace {
    /// Preferences ▸ Show Menu Button Labels for one column (0 left, 1 right): Always and Never as they say; "On Hover,
    /// On All Buttons" shows all of the column's labels while the pointer is over its buttons, and keeps them while it
    /// goes on over the labels.
    pub(in crate::workspace) fn column_labels(&mut self, ui: &Ui, side: usize, buttons: Rect) -> bool {
        if self.settings.menu_labels != "On Hover, On All Buttons" || crate::tablet::touch_ui() {
            return true;
        }
        let reach = if self.labels_hover[side] { 240.0 } else { 0.0 };
        let area = if side == 0 { buttons.with_max_x(buttons.max.x + reach) } else { buttons.with_min_x(buttons.min.x - reach) };
        let over = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| area.contains(p));
        if over != self.labels_hover[side] {
            ui.ctx().request_repaint();
        }
        self.labels_hover[side] = over;
        over
    }

    pub(in crate::workspace) fn floating_controls(&mut self, ui: &mut Ui) {
        toolbar::CORE_MISSING.with(|m| *m.borrow_mut() = self.session.kernel.missing());
        let vp = self.viewport_rect;
        // 8 px from the Items sidebar (measured, L02).
        let x = vp.left() + 5.0;
        let hover_labels =
            self.column_labels(ui, 0, Rect::from_min_max(pos2(x - 5.0, vp.top()), pos2(x + Tokens::tool_button() + 5.0, vp.bottom())));
        let mut clicked: Option<ToolDef> = None;
        let gap = toolbar::GROUP_GAP;

        // Top: workspaces and the Items toggle.
        // In a drawing, the Drawings chip names the open drawing instead of showing its shortcut, and Items goes away.
        let open_drawing =
            self.drawings.as_ref().and_then(|d| self.session.doc.drawings.iter().find(|s| s.id == d.id)).map(|s| s.name.clone());
        let top: Vec<ToolDef> = toolbar::TOP.to_vec();
        // The sub-label names the workspace: Modeling, Visualization, or the open drawing (s11-110).
        let workspace = open_drawing.clone().unwrap_or_else(|| {
            if self.visualizing {
                "Visualization".into()
            } else if self.printing {
                "Print".into()
            } else {
                "Modeling".into()
            }
        });
        let subs: Vec<Option<String>> = vec![Some(workspace)];
        let top_active: Vec<bool> = vec![self.switcher];
        // With Menu Labels off a phone shows these two as icons too.
        // An open flyout hides the column's labels, these too: on a short screen it reaches up over them.
        let top_chips = self.flyout.is_none() && !(crate::tablet::small_screen() && self.settings.menu_labels == "Never") && hover_labels;
        // A view-only phone has no workspaces or Items to switch to: its left side is the view's.
        let viewer = crate::tablet::view_only();
        if viewer {
        } else if let Some(i) = toolbar::group_with(ui, pos2(x, self.left_top), &top, &subs, &top_active, top_chips, "top") {
            clicked = toolbar::TOP.get(i).copied();
        }
        // Measured (L05): groups 9 px under the title bar, 6 px apart; a 2 px line 9 px under Items, Search 9 px
        // under that.
        let items_y = self.left_top + toolbar::group_height(toolbar::TOP.len()) + gap;
        let sep_y = items_y + toolbar::group_height(1) + 10.0;
        if open_drawing.is_none() && !viewer {
            if toolbar::group(ui, pos2(x, items_y), &[toolbar::ITEMS], &[self.show_items], top_chips, "items").is_some() {
                clicked = Some(toolbar::ITEMS);
            }
            ui.painter().line_segment(
                [pos2(x + 11.0, sep_y), pos2(x + Tokens::tool_button() - 11.0, sep_y)],
                Stroke::new(2.0, Tokens::tool_separator()),
            );
        }

        // A tool waiting for picks: its option(s), Done, Cancel, each in its own container, centered.
        let mode = tool_mode(self);
        if let Some(defs) = &mode {
            let labels = self.variant_menu.is_none() && self.settings.menu_labels != "Never" && hover_labels;
            let height = defs.len() as f32 * (toolbar::group_height(1) + gap) - gap;
            let mut y = (vp.center().y - height / 2.0).max(sep_y + 10.0);
            for (i, d) in defs.iter().enumerate() {
                if toolbar::group(ui, pos2(x, y), &[*d], &[false], labels, &format!("mode{i}")).is_some() {
                    clicked = Some(*d);
                    // Pattern Type opens the Linear / Circular cascade, as the Pattern button does.
                    // Screenshot's Resolution: a list of sizes with a check mark (as observed).
                    if d.label == "Resolution" {
                        self.shot_res_menu = if self.shot_res_menu.is_some() {
                            None
                        } else {
                            Some(pos2(x + Tokens::tool_button() + 2.0, y + toolbar::group_height(1) / 2.0))
                        };
                        self.popup_opened_at = self.now;
                        clicked = None;
                    } else if d.label == "Pattern Type" || d.label == "Measure mode" {
                        let at = pos2(x + Tokens::tool_button() + 5.0, y);
                        let label = if d.label == "Pattern Type" { "Pattern" } else { "Measure mode" };
                        self.variant_menu = if self.variant_menu.is_some() { None } else { Some((label, at)) };
                        self.popup_opened_at = self.now;
                        clicked = None;
                    }
                }
                y += toolbar::group_height(1) + gap;
            }
        }
        if !self.screenshotting {
            self.shot_res_menu = None;
        }
        if let Some(at) = self.shot_res_menu {
            use crate::workspace::popover::{Place, Row};
            let names = toolbar::variants("Resolution").0;
            let cur = self.variant("Resolution");
            let mut rows = vec![Row::Header("Resolution")];
            rows.extend(names.iter().enumerate().map(|(i, n)| Row::Choice { label: n, checked: i == cur, enabled: true }));
            let bounds = ui.ctx().content_rect();
            let (c, r) = crate::workspace::popover::show_at(ui, "shot-res", Place::Right(at), bounds, &rows);
            if let Some((i @ 1.., _)) = c {
                self.variants.insert("Resolution".into(), i - 1);
                self.shot_res_menu = None;
            } else if self.now - self.popup_opened_at > 0.15
                && ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|q| !r.contains(q)))
            {
                self.shot_res_menu = None;
            }
        }
        // A view-only phone: only a mode's own buttons (Screenshot's) on the left, and the viewer's right column.
        if viewer {
            self.right_column(ui);
            if let Some(def) = clicked {
                self.act(def.action, def.label);
            }
            return;
        }
        // Bottom group (3D only).
        let mut bottom: Vec<ToolDef> = Vec::new();
        let drawing = self.drawings.is_some();
        if drawing {
            // The Drawings workspace has none.
        } else if self.session.active_sketch.is_some() || matches!(self.tool, Tool::PickPlane { .. }) || self.sketch_column_no_plane() {
            bottom.push(ToolDef {
                icon: Icon::Construction,
                label: "Construction",
                sub: Some(if self.construction_mode { "On" } else { "Off" }),
                keys: "",
                action: Action::Ui(UiAction::ConstructionMode),
                flyout: false,
            });
            // With something picked in the sketch, Isolate joins in (s11-088); not before there's a plane (s24 matrix).
            let onto = matches!(&self.tool, Tool::Onto(t) if t.sketch);
            if (!self.session.selection.is_empty() || self.isolated.is_some()) && (!self.sketch_column_no_plane() || onto) {
                bottom.push(ToolDef {
                    icon: Icon::Isolate,
                    label: "Isolate",
                    sub: Some(if self.isolated.is_some() { "On" } else { "Off" }),
                    keys: "",
                    action: Action::Ui(UiAction::Isolate),
                    flyout: false,
                });
            }
        } else if !self.session.selection.is_empty()
            || self.isolated.is_some()
            || matches!(self.tool, Tool::Onto(_) | Tool::Mirror(_) | Tool::BodyMirror(_))
            || self.is_live() && !matches!(self.tool, Tool::Idle)
        {
            // A result waiting for Done keeps Isolate too (26.202: Extrude, Fillet, Offset Face; s40-010, s40-014).
            bottom.push(ToolDef {
                icon: Icon::Isolate,
                label: "Isolate",
                sub: Some(if self.isolated.is_some() { "On" } else { "Off" }),
                keys: "",
                action: Action::Ui(UiAction::Isolate),
                flyout: false,
            });
        }
        // Visualization and a tool waiting for picks keep only Isolate down here; Measure keeps itself (as observed).
        if !drawing && !self.visualizing && !self.printing && self.measuring {
            bottom.push(ToolDef {
                icon: Icon::Measure,
                label: "Measure",
                sub: None,
                keys: "",
                action: Action::Ui(UiAction::Measure),
                flyout: false,
            });
        } else if !drawing
            && !self.visualizing
            && !self.printing
            && mode.is_none()
            && !matches!(self.tool, Tool::Project)
            && (carded_step(self).is_some()
                || !(self.running_tool().is_some()
                    || self.picked_modify_tool()
                    || self.is_live() && !matches!(self.tool, Tool::Idle)
                    || matches!(self.tool, Tool::Await { .. }))
                || self.sketch_column_no_plane() && !matches!(&self.tool, Tool::Onto(t) if t.sketch)
                || self.session.active_sketch.is_some() && matches!(self.tool, Tool::Await { .. }))
        {
            bottom.push(ToolDef {
                icon: Icon::SectionView,
                label: "Section View",
                sub: Some(if self.section_pick.is_some() {
                    "Select plane..."
                } else if self.section.is_some_and(|s| s.editing) {
                    "Edit"
                } else if self.section.is_some() {
                    "On"
                } else {
                    "Off"
                }),
                keys: "",
                action: Action::Ui(UiAction::SectionView),
                flyout: false,
            });
            // Sketching keeps only Construction and Section View down here.
            if !(self.session.active_sketch.is_some() || matches!(self.tool, Tool::PickPlane { .. }) || self.sketch_column_no_plane()) {
                bottom.push(ToolDef {
                    icon: Icon::Measure,
                    label: "Measure",
                    sub: None,
                    keys: "",
                    action: Action::Ui(UiAction::Measure),
                    flyout: false,
                });
            }
        }
        // Picking Section View's reference, or editing the cut, leaves only Section View down here (s11-117, s16-021).
        let section_edit = self.section.is_some_and(|s| s.editing) && matches!(self.tool, Tool::Idle);
        if self.section_pick.is_some() || section_edit {
            bottom.clear();
            let sub = if section_edit { "Edit" } else { "Select plane..." };
            bottom.push(ToolDef {
                icon: Icon::SectionView,
                label: "Section View",
                sub: Some(sub),
                keys: "",
                action: Action::Ui(UiAction::SectionView),
                flyout: false,
            });
        }
        // Touch screens: Undo and Redo get their own cells at the very bottom, under a line
        // (two 44 × 40 cells side by side, 10 pt from the bottom).
        // (Above a reserved corner down there: a phone held the other way up.)
        // Above the home indicator's strip too, so a swipe up to go home never lands on Undo.
        let floor = crate::tablet::above_home_strip(ui.ctx(), crate::tablet::left_bottom(vp.bottom(), ui.ctx().content_rect().left()));
        let undo_row = crate::tablet::touch_ui().then(|| floor - 10.0 - toolbar::group_height(1));
        let by = undo_row.map_or(vp.bottom() - 9.0, |u| u - 20.0) - toolbar::group_height(bottom.len());
        // Preferences ▸ Done / Cancel Buttons ▸ Toolbar or Both: the classic ✓ / ✕ cells (each its own container, as
        // 26.142 had them) above the bottom group, standing in for the bottom row's buttons.
        let confirm: Vec<ToolDef> = match self.confirm_seen {
            Some(done) if self.settings.confirm_buttons != "Bottom of View" && !drawing && mode.is_none() => {
                if done {
                    vec![toolbar::TOOL_DONE, toolbar::TOOL_CANCEL]
                } else {
                    vec![toolbar::TOOL_CANCEL]
                }
            }
            _ => Vec::new(),
        };
        let confirm_y = by - 20.0 - confirm.len() as f32 * (toolbar::group_height(1) + gap);
        let by_middle = if confirm.is_empty() { by } else { confirm_y };
        // Middle: Search, then the contextual set, centered vertically in the viewport.
        let (tools, head_sub) = if mode.is_some() { (Vec::new(), None) } else { context_tools(self) };
        let running = self.running_tool();
        // Edges have no Delete.
        let delete_tail = running.is_none()
            && !self.visualizing
            && !self.printing
            && (!matches!(self.session.selection_kind(), SelectionKind::Nothing | SelectionKind::Edges)
                || self.session.active_sketch.is_some());
        let sketching =
            self.session.active_sketch.is_some() || matches!(self.tool, Tool::PickPlane { .. }) || self.sketch_column_no_plane();
        let region_selected = self.session.selection_kind() == SelectionKind::Regions && !self.sketch_column_no_plane();
        // While sketching the tail is always Trim + Delete, so the toolbar doesn't jump when you select.
        let tail: Vec<ToolDef> = if drawing {
            Vec::new()
        } else if sketching && (!region_selected || self.tool.is_sketch_tool()) {
            toolbar::SKETCH_TAIL.to_vec()
        } else if delete_tail {
            vec![toolbar::DELETE]
        } else {
            Vec::new()
        };
        let mut tools: Vec<ToolDef> = tools.into_iter().map(|d| self.with_variant(d)).collect();
        let head = tools.first().copied();
        let has_head = head.is_some_and(|h| matches!(h.action, Action::Ui(UiAction::DeselectAll | UiAction::ExitSketching)));
        if has_head {
            tools.remove(0);
        }
        let tail = if mode.is_some() { Vec::new() } else { tail };
        // While sketching the head group also shows the open sketch's name under Exit Sketching.
        let head_rows = if head.is_some_and(|h| h.action == Action::Ui(UiAction::ExitSketching)) { 2 } else { 1 };
        // The sketch tail is Trim and Delete as two groups; any other tail is one group.
        let mut tail_groups: Vec<Vec<ToolDef>> = if tail.len() == 2 && tail[0].label == "Trim" {
            tail.iter().map(|d| vec![*d]).collect()
        } else if tail.is_empty() {
            Vec::new()
        } else {
            vec![tail.clone()]
        };
        // The running tool stands last, in a group of its own.
        if mode.is_none() {
            tail_groups.extend(running.map(|d| vec![d]));
        }
        let fixed = toolbar::group_height(1)
            + gap
            + if has_head { toolbar::group_height(head_rows) + gap } else { 0.0 }
            + tail_groups.iter().map(|g| toolbar::group_height(g.len()) + gap).sum::<f32>();
        let height = fixed + toolbar::group_height(tools.len());
        // A packed column starts 18 under the line, not 9.
        let top_min = sep_y + 19.0;
        // Measured (L05 at 680 and 900 px): the middle stops 10–27 px above the bottom group.
        let limit = if drawing { vp.bottom() - 9.0 } else { by_middle - 16.0 };
        let mut y = (vp.center().y - height / 2.0).max(top_min);
        // Too tall for the window: packed under the top group, cut to what fits, the rest behind More (L05).
        let mut split = None;
        self.overflow.clear();
        if y + height > limit && tools.len() > 1 {
            y = top_min;
            let room = limit - y - fixed - 1.0 - toolbar::SPLIT_GAP;
            let k = ((room / Tokens::tool_pitch()).floor() as usize).saturating_sub(1).min(tools.len() - 1);
            self.overflow = tools.split_off(k);
            // A running tool cut off takes the last place shown; what it displaces leads the rest (s11-123).
            if k > 0
                && let Some(i) = self.overflow.iter().position(|d| is_active(self, d))
            {
                let running = self.overflow.remove(i);
                if let Some(last) = tools.pop() {
                    self.overflow.insert(0, last);
                }
                tools.push(running);
            }
            tools.push(toolbar::MORE_OVERFLOW);
            split = Some(k);
        }
        let overflow_new = self.overflow.iter().any(toolbar::is_new);
        toolbar::OVERFLOW_NEW.with(|c| c.set(overflow_new));
        if self.overflow.is_empty() && self.flyout.is_some_and(|(c, _)| c == toolbar::Category::Overflow) {
            self.flyout = None;
        }
        // What the column shows, top to bottom, for ui.state (bottom group and ✓ / ✕ cells added below).
        let def_label = |d: &ToolDef, sub: Option<&str>| match sub.or(d.sub) {
            Some(s) if !s.is_empty() => format!("{} ({s})", d.label),
            _ => d.label.to_string(),
        };
        let mut seen: Vec<String> = mode.iter().flatten().map(|d| def_label(d, None)).collect();
        if mode.is_none() {
            seen.push("Search".into());
        }
        if let (true, Some(h)) = (has_head, head) {
            seen.push(def_label(&h, head_sub.as_deref()));
        }
        seen.extend(tools.iter().map(|d| def_label(d, None)));
        seen.extend(tail_groups.iter().flatten().map(|d| def_label(d, None)));
        seen.extend(confirm.iter().chain(&bottom).map(|d| def_label(d, None)));
        self.seen_column = seen;
        // With a flyout open the reference drops the labels of the main column.
        let labels = self.flyout.is_none() && self.variant_menu.is_none() && self.settings.menu_labels != "Never" && hover_labels;
        if mode.is_none() && toolbar::group(ui, pos2(x, y), &[toolbar::SEARCH], &[self.search.is_some()], labels, "search").is_some() {
            clicked = Some(toolbar::SEARCH);
        }
        y += toolbar::group_height(1) + gap;
        if let (true, Some(h)) = (has_head, head) {
            if head_rows == 2 {
                let no_plane = self.session.active_sketch.is_none();
                let defs = [h, toolbar::SKETCH_ROW];
                if let Some(i) = toolbar::group_full(
                    ui,
                    pos2(x, y),
                    &defs,
                    &[None, head_sub],
                    &[false, false],
                    &[false, no_plane],
                    labels,
                    "head",
                    None,
                    false,
                ) {
                    clicked = defs.get(i).copied();
                }
            } else if toolbar::group_with(ui, pos2(x, y), &[h], &[head_sub], &[false], labels, "head").is_some() {
                clicked = Some(h);
            }
            y += toolbar::group_height(head_rows) + gap;
        }
        let active: Vec<bool> = tools.iter().map(|d| is_active(self, d)).collect();
        // ≡ on the active button: a sketch's list marks its tools with settings, any other what a click opens.
        let sketch_list = self.session.active_sketch.is_some() || self.sketch_column_no_plane();
        let options = self.has_options();
        let gear = |defs: &[ToolDef], on: &[bool]| {
            if sketch_list { defs.iter().zip(on).any(|(d, on)| *on && toolbar::has_settings_glyph(d)) } else { options }
        };
        let marked = gear(&tools, &active);
        if let Some(i) = toolbar::group_full(ui, pos2(x, y), &tools, &[], &active, &[], labels, "context", split, marked) {
            clicked = tools.get(i).copied();
            // Clicking a running tool that has variants opens its cascade, as observed.
            if let Some(d) = clicked
                && !toolbar::variants(d.label).0.is_empty()
                && d.sub != Some("Chain")
                && active.get(i).copied().unwrap_or(false)
            {
                let at = pos2(x + Tokens::tool_button() + 5.0, y + i as f32 * Tokens::tool_pitch());
                self.variant_menu = if self.variant_menu.is_some_and(|(l, _)| l == d.label) { None } else { Some((d.label, at)) };
                self.popup_opened_at = self.now;
                clicked = None;
            }
            // The running tool clicked again: its options (26.200's ≡).
            if let Some(d) = clicked
                && active.get(i).copied().unwrap_or(false)
                && toolbar::variants(d.label).0.is_empty()
                && options
            {
                self.toggle_options(pos2(x + Tokens::tool_button() + 5.0, y + i as f32 * Tokens::tool_pitch()));
                clicked = None;
            }
            if let Some(d) = clicked
                && let Action::Flyout(cat) = d.action
            {
                // Docked right next to the toolbar column, level with the button.
                let below = if split.is_some_and(|k| i >= k) { toolbar::SPLIT_GAP } else { 0.0 };
                let at = pos2(x + Tokens::tool_button() + 5.0, y + i as f32 * Tokens::tool_pitch() + below);
                self.flyout = if self.flyout.is_some_and(|(c, _)| c == cat) { None } else { Some((cat, at)) };
                self.flyout_sub = None;
                self.popup_opened_at = self.now;
                clicked = None;
            }
        }
        y += toolbar::group_height(tools.len()) + if split.is_some() { toolbar::SPLIT_GAP } else { 0.0 } + gap;
        let nothing_selected = self.session.selection.is_empty();
        let mut running_pressed = None;
        for (k, group) in tail_groups.iter().enumerate() {
            let tail_disabled: Vec<bool> = group.iter().map(|d| d.label == "Delete" && nothing_selected).collect();
            let is_running = running.is_some() && k + 1 == tail_groups.len();
            let trim_on: Vec<bool> = group.iter().map(|d| is_running || is_active(self, d)).collect();
            let marked = gear(group, &trim_on);
            if is_running && self.press_label.as_deref() == group.first().map(|d| d.label) {
                self.press_label = None;
                running_pressed = Some(y);
            }
            if let Some(i) =
                toolbar::group_full(ui, pos2(x, y), group, &[], &trim_on, &tail_disabled, labels, &format!("tail{k}"), None, marked)
            {
                if is_running {
                    running_pressed = Some(y);
                } else {
                    clicked = group.get(i).copied();
                }
            }
            y += toolbar::group_height(group.len()) + gap;
        }

        // The running tool's button opens its options, or does nothing: it never starts the tool over.
        if let Some(y) = running_pressed
            && options
        {
            self.toggle_options(pos2(x + Tokens::tool_button() + 5.0, y));
        }

        // `ui.press` from the control channel: the column button with that label, as if clicked.
        if clicked.is_none()
            && let Some(label) = self.press_label.take()
        {
            clicked = head
                .into_iter()
                .chain(tools.iter().copied())
                .chain(tail_groups.iter().flatten().copied())
                .chain(bottom.iter().copied())
                .find(|d| d.label == label);
            // Pressed again while it runs, a tool a pick brought up opens its options, as a click does.
            if let Some(def) = clicked
                && matches!(def.action, Action::Tool(_))
                && is_active(self, &def)
                && options
                && self.session.active_sketch.is_none()
            {
                self.toggle_options(self.viewport_rect.left_top());
                clicked = None;
            }
        }
        // In a sketch, a running tool's lit button clicked again (one with no variants or options to show) puts the
        // tool down, back to picking: a sketch starts with Line armed, and this is the way to put it down.
        if let Some(def) = clicked
            && self.session.active_sketch.is_some()
            && matches!(def.action, Action::Tool(_))
            && is_active(self, &def)
            && toolbar::variants(def.label).0.is_empty()
            && tool_options(self).is_empty()
        {
            self.tool = Tool::Idle;
            clicked = None;
        }
        if drawing {
            self.right_column(ui);
            if let Some(def) = clicked {
                self.act(def.action, def.label);
            }
            return;
        }
        ui.painter().line_segment(
            [pos2(x + 11.0, by - 10.0), pos2(x + Tokens::tool_button() - 11.0, by - 10.0)],
            Stroke::new(2.0, Tokens::tool_separator()),
        );
        let bottom_active: Vec<bool> = bottom
            .iter()
            .map(|d| match d.label {
                "Measure" => self.measuring,
                "Section View" => self.section.is_some() || self.section_pick.is_some(),
                "Isolate" => self.isolated.is_some(),
                "Construction" => self.construction_mode,
                _ => false,
            })
            .collect();
        if let Some(i) = toolbar::group(ui, pos2(x, by), &bottom, &bottom_active, labels, "bottom") {
            clicked = bottom.get(i).copied();
        }
        if let Some(top) = undo_row {
            ui.painter().line_segment(
                [pos2(x + 11.0, top - 10.0), pos2(x + Tokens::tool_button() - 11.0, top - 10.0)],
                Stroke::new(2.0, Tokens::tool_separator()),
            );
            // Ghosted while there's nothing to take back or bring back.
            let (undo_off, redo_off) = self.undo_redo_off();
            let at = pos2(x, top);
            if toolbar::group_full(ui, at, &[toolbar::UNDO], &[], &[false], &[undo_off], false, "undo", None, false).is_some() && !undo_off
            {
                clicked = Some(toolbar::UNDO);
            }
            let at = pos2(x + Tokens::tool_button() + 4.0, top);
            if toolbar::group_full(ui, at, &[toolbar::REDO], &[], &[false], &[redo_off], false, "redo", None, false).is_some() && !redo_off
            {
                clicked = Some(toolbar::REDO);
            }
        }
        for (i, d) in confirm.iter().enumerate() {
            let at = pos2(x, confirm_y + i as f32 * (toolbar::group_height(1) + gap));
            if toolbar::group(ui, at, &[*d], &[false], labels, &format!("confirm{i}")).is_some() {
                self.confirm_click = Some(d.label);
            }
        }
        // White with a dark icon: Section View picking its reference or editing (s11-117, s16-021), Measure and Isolate
        // while they're on (as observed, L24).
        for (on, label, icon) in [
            (self.section_pick.is_some() || section_edit, "Section View", Icon::SectionView),
            (self.measuring, "Measure", Icon::Measure),
            (self.isolated.is_some(), "Isolate", Icon::ExitIsolation),
        ] {
            let Some(k) = bottom.iter().position(|d| d.label == label).filter(|_| on) else { continue };
            let cell =
                Rect::from_min_size(pos2(x, by + 1.0 + k as f32 * Tokens::tool_pitch()), vec2(Tokens::tool_button(), Tokens::tool_pitch()))
                    .shrink(3.0);
            ui.painter().rect_filled(cell, radius(7), Color32::WHITE);
            let at = Rect::from_center_size(cell.center(), vec2(Tokens::tool_icon(), Tokens::tool_icon()));
            icons::paint(ui.painter(), at, icon, crate::workspace::viewport::PILL_INK);
        }

        self.right_column(ui);

        if let Some(def) = clicked {
            self.act(def.action, def.label);
        }
    }
}

impl crate::workspace::Workspace {
    /// The running modeling tool's button: it stands alone under the normal list from the tool's start to its end.
    /// A step open from History has the button of the tool that made it, also when it opens only its card.
    /// None for a tool a pick brought up by itself (until it changes the model), and for the sketch tools, which light
    /// up in their own list.
    pub(in crate::workspace) fn running_tool(&self) -> Option<ToolDef> {
        let elsewhere = self.drawings.is_some() || self.creating_drawing || self.visualizing || self.printing;
        let only_predicted = self.predicted && !self.is_live() && self.tool.opened_step().is_none();
        if elsewhere || only_predicted || self.session.active_sketch.is_some() || self.sketch_column_no_plane() {
            return None;
        }
        if matches!(self.tool, Tool::Idle) {
            let doc = &self.session.doc;
            return carded_step(self).and_then(|i| doc.history.iter().chain(&doc.future).nth(i)).and_then(step_tool_def);
        }
        let kind = match &self.tool {
            Tool::Await { kind, .. } => *kind,
            Tool::Extrude(_) => ToolKind::Extrude,
            Tool::Fillet(t) if t.chamfer => ToolKind::Chamfer,
            Tool::Fillet(_) => ToolKind::Fillet,
            Tool::Shell(_) => ToolKind::Shell,
            Tool::Primitive(_) => ToolKind::Primitive,
            Tool::Revolve(_) => ToolKind::Revolve,
            Tool::Move(t) if t.align.is_some() => ToolKind::Align,
            Tool::Move(_) => ToolKind::Move,
            Tool::Mirror(t) if t.split => ToolKind::SplitBody,
            Tool::Mirror(_) | Tool::BodyMirror(_) => ToolKind::Mirror,
            Tool::Pattern(_) => ToolKind::Pattern,
            Tool::CircularPattern(_) => ToolKind::CircularPattern,
            Tool::OffsetFace(_) => ToolKind::OffsetFace,
            Tool::Thread(_) => ToolKind::Thread,
            Tool::Scale(_) => ToolKind::Scale,
            Tool::Loft(_) => ToolKind::Loft,
            Tool::Sweep(_) => ToolKind::Sweep,
            Tool::Fill(_) => ToolKind::Fill,
            Tool::RotateAxis(_) => ToolKind::RotateAxis,
            Tool::OffsetPlane(_) => ToolKind::OffsetPlane,
            Tool::Plane3 { .. } => ToolKind::Plane3,
            Tool::Align { .. } => ToolKind::Align,
            Tool::Axis2 { .. } => ToolKind::Axis2,
            Tool::PointPlane { perp: true, .. } => ToolKind::PlanePerpEdge,
            Tool::PointPlane { perp: false, .. } => ToolKind::PlaneParFace,
            Tool::Translate { .. } => ToolKind::Translate,
            Tool::EdgePlane(t) if t.through => ToolKind::PlaneEdge,
            Tool::EdgePlane(_) => ToolKind::PlaneCurve,
            Tool::Boolean(t) => match t.op {
                "subtract" => ToolKind::Subtract,
                "intersect" => ToolKind::Intersect,
                _ => ToolKind::Union,
            },
            Tool::Onto(t) if t.project => ToolKind::ProjectEdge,
            Tool::Onto(_) => ToolKind::ReplaceFace,
            Tool::Midplane | Tool::MidplanePick => return toolbar::def_for_label("Plane - Midplane"),
            Tool::Idle
            | Tool::PickPlane { .. }
            | Tool::Line { .. }
            | Tool::Rectangle { .. }
            | Tool::Rect3 { .. }
            | Tool::Circle { .. }
            | Tool::ByPoints { .. }
            | Tool::Polygon { .. }
            | Tool::Slot { .. }
            | Tool::Arc { .. }
            | Tool::Ellipse { .. }
            | Tool::Spline { .. }
            | Tool::Trim { .. }
            | Tool::Extend { .. }
            | Tool::OffsetEdge(_)
            | Tool::BodyEdgeOffset(_)
            | Tool::Project
            | Tool::Text { .. }
            | Tool::SketchFillet { .. } => return None,
        };
        let mut def = ToolDef { sub: None, flyout: false, ..toolbar::def_for(kind)? };
        match (kind, &self.tool) {
            // A primitive's button is its shape, named and drawn ("Box", "Cylinder"…).
            (_, Tool::Primitive(t)) => {
                def.label = t.name();
                def.icon = toolbar::variant_icon("Primitives", t.kind).unwrap_or(def.icon);
            }
            // The first Scale listed is a sketch's.
            (ToolKind::Scale | ToolKind::ScaleNonUniform, _) => def = SCALE,
            _ => {}
        }
        Some(def)
    }

    /// Whether a click on the running tool's button opens its options now, or hides or shows an open History step's
    /// card: its button shows ≡. Not while the step's picks are edited, as Done is in the card then.
    pub(in crate::workspace) fn has_options(&self) -> bool {
        let step_open = self.tool.opened_step().is_some() || self.edits_mirror_step();
        carded_step(self).is_some() && self.open_step_alone() || !step_open && (self.card_tool() || !tool_options(self).is_empty())
    }

    /// The running tool's options open at `at`, or close. An open History step's card hides or shows; the step stays open.
    fn toggle_options(&mut self, at: egui::Pos2) {
        if carded_step(self).is_some() {
            settle_typed(self);
            self.card.toggle_hidden();
            return;
        }
        self.options_menu = if self.options_menu.is_some() { None } else { Some(at) };
        self.popup_opened_at = self.now;
    }

    /// Whether the on-screen Undo and Redo have nothing to do: no step to take back or bring back, and (Undo) no
    /// placed spline point to take back. A half-drawn shape other than a line keeps Undo off until it's finished.
    pub(in crate::workspace) fn undo_redo_off(&self) -> (bool, bool) {
        let points = matches!(&self.tool, Tool::Spline { points, .. } | Tool::ByPoints { pts: points, .. } if !points.is_empty());
        let drawing = self.tool.is_sketch_tool() && !matches!(self.tool, Tool::Line { .. }) && self.tool.without_pending().is_some();
        (!points && (drawing || !self.session.can_undo()), !self.session.can_redo())
    }
}

/// Whether a mesh body is among the picks. From the mesh bodies (few, usually none) rather than from each pick:
/// finding every pick's body in turn goes through all the bodies for each.
fn any_mesh_picked(ws: &crate::workspace::Workspace) -> bool {
    let meshes: Vec<_> = ws.session.doc.bodies.iter().filter(|b| b.is_mesh()).map(|b| b.id).collect();
    !meshes.is_empty() && ws.session.selection.iter().any(|p| p.body().is_some_and(|b| meshes.contains(&b)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::workspace::step_card::step_card_shown;
    use serde_json::json;
    use std::sync::Arc;

    /// Two bodies picked in a short window (a 1080p laptop): the booleans stay in the column, under Chamfer, as
    /// several bodies list them; one body keeps them lower, after Mirror (#75).
    #[test]
    fn booleans_stay_in_a_short_column_for_two_bodies() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "B");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        let mut bodies = Vec::new();
        for x in [0, 15] {
            ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
            ws.session.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 20, 20]})).unwrap();
            let k = ws.session.active_sketch.unwrap().0;
            bodies.push(ws.session.execute("extrude", &json!({"sketch": k, "region": 0, "distance": 10})).unwrap().value["body"].clone());
        }
        let pick = |b: &serde_json::Value| json!({"kind": "body", "body": b});
        ws.session.execute("select", &json!({"picks": [pick(&bodies[0]), pick(&bodies[1])]})).unwrap();
        let labels = |ws: &Workspace| context_tools(ws).0.iter().map(|d| d.label).collect::<Vec<_>>();
        let two = labels(&ws);
        let at = |l: &[&str], s: &str| l.iter().position(|x| *x == s).unwrap();
        assert_eq!(at(&two, "Union"), at(&two, "Chamfer") + 1, "{two:?}");
        let ctx = egui::Context::default();
        let frame = |ws: &mut Workspace| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1916.0, 960.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        for _ in 0..3 {
            frame(&mut ws);
        }
        let hidden: Vec<&str> = ws.overflow.iter().map(|d| d.label).collect();
        assert!(!hidden.is_empty(), "the window is short enough to cut the column");
        for b in ["Union", "Subtract", "Intersect"] {
            assert!(!hidden.contains(&b), "{b} behind More: {hidden:?}");
        }
        ws.session.execute("select", &json!({"picks": [pick(&bodies[0])]})).unwrap();
        let one = labels(&ws);
        assert_eq!(at(&one, "Union"), at(&one, "Mirror") + 1, "{one:?}");
    }

    const NORMAL: [&str; 8] = ["Search", "Sketch", "Insert", "Construct", "Transform", "Tools", "Visualize", "Print"];

    /// A tool, what to pick for it, and its button's label waiting for a pick and with one.
    struct Case {
        kind: ToolKind,
        picks: Vec<Pick>,
        waiting: &'static str,
        picked: &'static str,
    }

    /// Two boxes that overlap, a cylinder off to the side, and a sketch with one region.
    fn scene() -> Workspace {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Tools");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        let mut run = |id: &str, p: serde_json::Value| ws.session.execute(id, &p).unwrap().value;
        for (shape, params, distance) in [
            ("rectangle", json!({"corner": [0, 0], "opposite": [20, 10]}), 10),
            ("rectangle", json!({"corner": [15, 5], "opposite": [35, 20]}), 15),
            ("circle", json!({"center": [-20, 0], "radius": 6}), 15),
        ] {
            let sketch = run("sketch", json!({"plane": "xy"}))["sketch"].clone();
            run(shape, params);
            run("extrude", json!({"sketch": sketch, "region": 0, "distance": distance, "result": "new"}));
        }
        run("sketch", json!({"plane": "xy"}));
        run("rectangle", json!({"corner": [-40, -30], "opposite": [-30, -20]}));
        run("exit_sketching", json!({}));
        run("deselect_all", json!({}));
        assert_eq!(ws.session.doc.bodies.len(), 3);
        ws
    }

    fn frame_with(ctx: &egui::Context, ws: &mut Workspace, height: f32, events: Vec<egui::Event>) {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, height));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    fn frame(ctx: &egui::Context, ws: &mut Workspace, height: f32) {
        frame_with(ctx, ws, height, Vec::new());
    }

    /// The mouse goes to `at`, then clicks.
    fn click(ws: &mut Workspace, at: egui::Pos2) {
        let ctx = egui::Context::default();
        frame(&ctx, ws, 1000.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
            frame_with(&ctx, ws, 1000.0, vec![event]);
        }
        frame(&ctx, ws, 1000.0);
    }

    fn settle(ws: &mut Workspace) {
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, ws, 1000.0);
        }
    }

    /// The first body's flat face looking along `n`.
    fn flat_face(ws: &Workspace, n: glam::DVec3) -> Pick {
        let b = &ws.session.doc.bodies[0];
        let count = ws.session.kernel.face_count(&b.shape).unwrap();
        let looks = |f: &u32| ws.session.kernel.face_plane(&b.shape, *f).ok().flatten().is_some_and(|p| p.normal.dot(n) > 0.99);
        Pick::Face { body: b.id, face: (0..count).find(looks).unwrap() }
    }

    fn an_edge(ws: &Workspace) -> Pick {
        let b = &ws.session.doc.bodies[0];
        Pick::Edge { body: b.id, edge: b.mesh.edge_ids[0] }
    }

    fn cases(ws: &Workspace) -> Vec<Case> {
        use ToolKind as K;
        let bodies: Vec<Pick> = ws.session.doc.bodies.iter().map(|b| Pick::Body { body: b.id }).collect();
        let (b, bb) = (vec![bodies[0]], bodies[..2].to_vec());
        let f = vec![flat_face(ws, glam::DVec3::Z)];
        let e = vec![an_edge(ws)];
        let r = vec![Pick::Region { sketch: ws.session.doc.sketches.last().unwrap().id, region: 0 }];
        let tube = &ws.session.doc.bodies[2];
        let round = (0..ws.session.kernel.face_count(&tube.shape).unwrap())
            .find(|&f| ws.session.kernel.face_plane(&tube.shape, f).ok().flatten().is_none())
            .unwrap();
        let c = vec![Pick::Face { body: tube.id, face: round }];
        [
            (K::OffsetPlane, &f, "Plane - Offset"),
            (K::PlaneEdge, &e, "Plane - Through Edge"),
            (K::PlaneCurve, &e, "Plane - On Curve at Point"),
            (K::PlanePerpEdge, &e, "Plane Perpendicular to Edge at Point"),
            (K::PlaneParFace, &f, "Plane Parallel to Face at Point"),
            (K::Plane3, &f, "Plane Through 3 Points"),
            (K::Axis2, &f, "Axis Through 2 Points"),
            (K::Move, &b, "Move/Rotate"),
            (K::Scale, &b, "Scale"),
            (K::ScaleNonUniform, &b, "Scale"),
            (K::Translate, &b, "Translate"),
            (K::Pattern, &b, "Pattern - Linear"),
            (K::CircularPattern, &b, "Pattern - Circular"),
            (K::RotateAxis, &b, "Rotate Around Axis"),
            (K::Align, &b, "Align"),
            (K::Mirror, &b, "Mirror"),
            (K::SplitBody, &b, "Split Body"),
            (K::OffsetFace, &f, "Offset Face"),
            (K::Fillet, &e, "Fillet"),
            (K::Chamfer, &e, "Chamfer"),
            (K::Extrude, &r, "Extrude"),
            (K::Shell, &f, "Shell"),
            (K::Loft, &r, "Loft"),
            (K::Revolve, &r, "Revolve"),
            (K::Sweep, &r, "Sweep"),
            (K::Fill, &Vec::new(), "Fill (Beta)"),
            (K::Union, &bb, "Union"),
            (K::Subtract, &bb, "Subtract"),
            (K::Intersect, &bb, "Intersect"),
            (K::ReplaceFace, &f, "Replace Face"),
            (K::ProjectEdge, &f, "Project as Edge"),
            (K::WrapEmboss, &r, "Wrap & Emboss"),
            (K::Thread, &c, "Thread"),
            (K::Primitive, &Vec::new(), "Box"),
        ]
        .into_iter()
        .map(|(kind, picks, label)| Case { kind, picks: picks.clone(), waiting: label, picked: label })
        .collect()
    }

    /// Runs `check` for every tool, started with nothing picked and with a pick that fits it.
    fn for_every_tool(check: impl Fn(&mut Workspace, &Case, bool)) {
        for case in cases(&scene()) {
            for picked in [false, true] {
                let mut ws = scene();
                if picked {
                    ws.session.selection.clone_from(&case.picks);
                }
                ws.start_tool(case.kind);
                settle(&mut ws);
                check(&mut ws, &case, picked);
            }
        }
    }

    #[track_caller]
    fn shows_its_button(ws: &Workspace, label: &str) {
        assert_eq!(ws.running_tool().map(|d| d.label), Some(label), "{:?}", ws.tool);
        assert!(ws.seen_column.len() > 8, "{label}: {:?}", ws.seen_column);
        assert_eq!(ws.seen_column[..8], NORMAL, "{label}");
        assert_eq!(ws.seen_column[8], label);
        assert_eq!(ws.seen_column.iter().filter(|l| *l == label).count(), 1, "{:?}", ws.seen_column);
    }

    #[track_caller]
    fn shows_the_selections_list(ws: &Workspace) {
        assert!(ws.running_tool().is_none(), "{:?}", ws.tool);
        assert!(ws.seen_column.iter().any(|l| l.starts_with("Deselect All")), "{:?}", ws.seen_column);
    }

    #[test]
    fn every_modeling_tool_has_its_button_under_the_normal_list() {
        for_every_tool(|ws, case, picked| {
            shows_its_button(ws, if picked { case.picked } else { case.waiting });
            for left in ["Section View (Off)", "Measure", "Delete"] {
                assert!(!ws.seen_column.iter().any(|l| l == left), "{left} with {}", case.picked);
            }
        });
    }

    #[test]
    fn an_edge_shows_fillet_then_whichever_it_is_pulled_or_pushed_into() {
        for (chamfer, label) in [(false, "Fillet"), (true, "Chamfer")] {
            let mut ws = scene();
            ws.session.selection = vec![an_edge(&ws)];
            ws.predict_tool();
            settle(&mut ws);
            shows_the_selections_list(&ws);
            let fillet = toolbar::def_for(ToolKind::Fillet).unwrap();
            assert!(is_active(&ws, &fillet), "Fillet is lit in the edge's list");
            let fillet = if let Tool::Fillet(t) = &ws.tool { Some(t.clone()) } else { None };
            let mut t = fillet.unwrap();
            (t.radius, t.chamfer) = (2.0, chamfer);
            ws.tool = Tool::Fillet(t.clone());
            ws.apply_fillet(&t);
            assert!(ws.is_live());
            settle(&mut ws);
            shows_its_button(&ws, label);
        }
    }

    #[test]
    fn chamfer_started_first_waits_and_starts_as_a_chamfer() {
        let mut ws = scene();
        ws.start_tool(ToolKind::Chamfer);
        settle(&mut ws);
        shows_its_button(&ws, "Chamfer");
        // The middle of the first box's top left edge, away from the other box.
        let at = ws.to_screen(glam::DVec3::new(0.0, 5.0, 10.0)).unwrap();
        click(&mut ws, at);
        settle(&mut ws);
        assert!(matches!(&ws.tool, Tool::Fillet(t) if t.chamfer), "{:?}", ws.tool);
        shows_its_button(&ws, "Chamfer");
    }

    #[test]
    fn a_key_or_search_starts_a_tool_with_the_same_button() {
        use egui::{Key, Modifiers};
        for (key, mods, label) in [
            (Key::E, Modifiers::NONE, "Extrude"),
            (Key::F, Modifiers::NONE, "Fillet"),
            (Key::H, Modifiers::NONE, "Shell"),
            (Key::W, Modifiers::NONE, "Sweep"),
            (Key::V, Modifiers::NONE, "Revolve"),
            (Key::M, Modifiers::NONE, "Move/Rotate"),
            (Key::S, Modifiers::NONE, "Scale"),
            (Key::N, Modifiers::NONE, "Translate"),
            (Key::U, Modifiers::COMMAND, "Union"),
            (Key::B, Modifiers::COMMAND, "Subtract"),
            (Key::I, Modifiers::COMMAND, "Intersect"),
        ] {
            let mut ws = scene();
            settle(&mut ws);
            ws.key(key, mods);
            settle(&mut ws);
            shows_its_button(&ws, label);
        }
        let mut found = 0;
        for c in shapecraft_engine::registry() {
            let label = if c.id == "midplane" {
                "Plane - Midplane"
            } else {
                let kind = super::super::command_search::tool_for(c.id);
                let Some(case) = cases(&scene()).into_iter().find(|t| Some(t.kind) == kind) else { continue };
                case.waiting
            };
            let mut ws = scene();
            crate::workspace::panels::run_command_id(&mut ws, c.id);
            settle(&mut ws);
            shows_its_button(&ws, label);
            found += 1;
        }
        assert!(found > 30, "{found} tools in Search");
    }

    #[test]
    fn midplane_has_its_button_picked_first_or_not() {
        let mut ws = scene();
        ws.ui_action(UiAction::Midplane);
        settle(&mut ws);
        shows_its_button(&ws, "Plane - Midplane");
        // Picked first, the faces have already brought up a tool of their own.
        let mut ws = scene();
        ws.session.selection = vec![flat_face(&ws, glam::DVec3::X), flat_face(&ws, glam::DVec3::NEG_X)];
        ws.predict_tool();
        assert!(ws.predicted);
        ws.ui_action(UiAction::Midplane);
        assert!(matches!(ws.tool, Tool::Midplane), "{:?}", ws.tool);
        settle(&mut ws);
        shows_its_button(&ws, "Plane - Midplane");
    }

    #[test]
    fn a_step_opened_from_history_has_its_button() {
        let mut ws = scene();
        let step = ws.session.all_steps().iter().position(|h| h.kind == "extrude").unwrap();
        settle(&mut ws);
        ws.open_history_step(step);
        settle(&mut ws);
        assert!(ws.tool.opened_step().is_some(), "{:?}", ws.tool);
        shows_its_button(&ws, "Extrude");
        // A click on the button hides the step's card, the next one shows it again; the tool goes on.
        for shown in [false, true] {
            assert!(ws.has_options());
            press(&mut ws, "Extrude");
            assert_eq!(step_card_shown(&ws), shown);
            assert!(ws.options_menu.is_none());
            assert!(ws.tool.opened_step().is_some(), "{:?}", ws.tool);
        }
    }

    #[test]
    fn a_tool_a_pick_brings_up_keeps_the_selections_list() {
        let mut ws = scene();
        ws.session.selection = vec![flat_face(&ws, glam::DVec3::Z)];
        ws.predict_tool();
        settle(&mut ws);
        assert!(matches!(ws.tool, Tool::OffsetFace(_)), "{:?}", ws.tool);
        shows_the_selections_list(&ws);
        ws.start_tool(ToolKind::OffsetPlane);
        settle(&mut ws);
        shows_its_button(&ws, "Plane - Offset");
    }

    #[test]
    fn a_sketch_keeps_its_own_list() {
        let sketching = |ws: &mut Workspace| {
            settle(ws);
            assert!(ws.running_tool().is_none(), "{:?}", ws.tool);
            assert!(ws.seen_column.iter().any(|l| l.starts_with("Exit Sketching")), "{:?}", ws.seen_column);
        };
        let mut ws = scene();
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.start_tool(ToolKind::Circle);
        sketching(&mut ws);
        for kind in [ToolKind::Trim, ToolKind::OffsetEdge, ToolKind::Project] {
            let mut ws = scene();
            ws.start_tool(kind);
            sketching(&mut ws);
        }
    }

    /// Preferences ▸ Select button in the sketch column: off by default; pressed, it puts any tool down and the sketch
    /// stays open with what was drawn, even one with nothing in it.
    #[test]
    fn the_select_button_puts_the_tool_down() {
        let has = |ws: &Workspace| ws.seen_column.iter().any(|l| l == "Select");
        let mut ws = scene();
        ws.session.execute("sketch", &json!({"plane": "xy"})).unwrap();
        ws.start_tool(ToolKind::Circle);
        settle(&mut ws);
        assert!(!has(&ws), "off by default: {:?}", ws.seen_column);
        ws.settings.sketch_select_button = true;
        for drawn in [0, 1] {
            for kind in [ToolKind::Line, ToolKind::Circle, ToolKind::Spline, ToolKind::Trim] {
                ws.start_tool(kind);
                ws.numeric = Some("12".into());
                settle(&mut ws);
                assert!(has(&ws) && !is_active(&ws, &SELECT), "{:?}", ws.seen_column);
                press(&mut ws, "Select");
                assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
                assert!(is_active(&ws, &SELECT));
                assert_eq!(ws.session.active_sketch().map(|s| s.entities.len()), Some(drawn), "the sketch stays open");
            }
            press(&mut ws, "Select");
            assert!(ws.session.active_sketch.is_some(), "pressed with no tool running it does nothing");
            if drawn == 0 {
                ws.session.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
            }
        }
    }

    #[test]
    fn a_short_window_never_hides_the_running_tool() {
        let mut ws = scene();
        ws.start_tool(ToolKind::Shell);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut ws, 420.0);
        }
        assert!(!ws.overflow.is_empty(), "the window is short enough to cut the column");
        assert!(ws.seen_column.iter().any(|l| l == "Shell"), "{:?}", ws.seen_column);
        assert!(!ws.overflow.iter().any(|d| d.label == "Shell"));
    }

    #[test]
    fn cancel_brings_the_column_back() {
        let mut ws = scene();
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        ws.start_tool(ToolKind::Pattern);
        settle(&mut ws);
        shows_its_button(&ws, "Pattern - Linear");
        ws.ui_action(UiAction::ToolCancel);
        settle(&mut ws);
        assert!(ws.running_tool().is_none());
    }

    /// Cancel is offered once, and takes back the tool and all it made.
    #[track_caller]
    fn cancels(ws: &mut Workspace, label: &str, steps: usize) {
        assert_eq!(ws.seen_bottom.first().map(String::as_str), Some("Cancel"), "{label}: {:?}", ws.seen_bottom);
        assert_eq!(ws.seen_bottom.iter().filter(|l| *l == "Cancel").count(), 1, "{label}");
        ws.ui_action(UiAction::ToolCancel);
        assert!(matches!(ws.tool, Tool::Idle), "{label}: {:?}", ws.tool);
        assert_eq!(ws.session.all_steps().len(), steps, "{label}");
    }

    #[test]
    fn every_modeling_tool_offers_cancel() {
        let steps = scene().session.all_steps().len();
        for_every_tool(|ws, case, _| cancels(ws, case.picked, steps));
        for faces in [false, true] {
            let mut ws = scene();
            if faces {
                ws.session.selection = vec![flat_face(&ws, glam::DVec3::X), flat_face(&ws, glam::DVec3::NEG_X)];
            }
            ws.ui_action(UiAction::Midplane);
            settle(&mut ws);
            cancels(&mut ws, "Midplane", steps);
        }
    }

    #[test]
    fn cancel_goes_to_the_column_when_preferences_say_so() {
        let mut ws = scene();
        ws.settings.confirm_buttons = "Toolbar".into();
        ws.start_tool(ToolKind::Plane3);
        settle(&mut ws);
        assert!(ws.seen_bottom.is_empty(), "{:?}", ws.seen_bottom);
        shows_its_button(&ws, "Plane Through 3 Points");
        assert!(ws.seen_column.iter().any(|l| l == "Cancel"), "{:?}", ws.seen_column);
    }

    /// The running tool's button pressed, as a click does.
    fn press(ws: &mut Workspace, label: &'static str) {
        ws.press_label = Some(label.into());
        settle(ws);
    }

    #[test]
    fn a_click_on_the_button_opens_options_exactly_when_it_says_so() {
        for_every_tool(|ws, case, picked| {
            let label = if picked { case.picked } else { case.waiting };
            ws.options_menu = None;
            settle(ws);
            let (tool, says) = (std::mem::discriminant(&ws.tool), ws.has_options());
            let steps = ws.session.all_steps().len();
            press(ws, label);
            assert_eq!(ws.options_menu.is_some(), says, "{label}, picked: {picked}");
            shows_its_button(ws, label);
            press(ws, label);
            assert!(ws.options_menu.is_none(), "{label}: pressed again it closes");
            assert_eq!(std::mem::discriminant(&ws.tool), tool, "{label} goes on");
            assert_eq!(ws.session.all_steps().len(), steps, "{label}");
        });
    }

    #[test]
    fn which_tools_have_options() {
        use ToolKind as K;
        let without = [
            K::OffsetPlane,
            K::OffsetFace,
            K::Scale,
            K::ScaleNonUniform,
            K::Align,
            K::Revolve,
            K::WrapEmboss,
            K::Plane3,
            K::Axis2,
            K::PlaneEdge,
            K::PlaneCurve,
            K::PlanePerpEdge,
            K::PlaneParFace,
            // Only once it's placed.
            K::Primitive,
        ];
        for_every_tool(|ws, case, picked| {
            if picked {
                assert_eq!(ws.has_options(), !without.contains(&case.kind), "{} picked", case.picked);
            } else if matches!(ws.tool, Tool::Await { .. }) {
                assert!(!ws.has_options(), "{} waiting", case.waiting);
            }
        });
    }

    #[test]
    fn a_new_tool_leaves_no_card_behind() {
        let mut ws = scene();
        ws.session.selection = vec![Pick::Body { body: ws.session.doc.bodies[0].id }];
        ws.start_tool(ToolKind::Pattern);
        settle(&mut ws);
        press(&mut ws, "Pattern - Linear");
        assert!(ws.options_menu.is_some());
        ws.start_tool(ToolKind::Scale);
        settle(&mut ws);
        shows_its_button(&ws, "Scale");
        assert!(!ws.has_options() && ws.options_menu.is_none());
    }

    #[test]
    fn starting_the_tool_a_pick_brought_up_shows_its_button() {
        let ws = scene();
        let body = Pick::Body { body: ws.session.doc.bodies[0].id };
        let steps = ws.session.all_steps().len();
        for (pick, kind, label) in [
            (an_edge(&ws), ToolKind::Fillet, "Fillet"),
            (flat_face(&ws, glam::DVec3::Z), ToolKind::OffsetFace, "Offset Face"),
            (body, ToolKind::Move, "Move/Rotate"),
        ] {
            let mut ws = scene();
            ws.session.selection = vec![pick];
            ws.predict_tool();
            settle(&mut ws);
            assert!(ws.predicted && ws.running_tool().is_none(), "{label}: {:?}", ws.tool);
            ws.start_tool(kind);
            settle(&mut ws);
            shows_its_button(&ws, label);
            assert!(ws.options_menu.is_none(), "{label}");
            cancels(&mut ws, label, steps);
        }
    }

    #[test]
    fn chamfer_on_a_picked_edge_leaves_the_fillet_size_type_alone() {
        let mut ws = scene();
        ws.session.selection = vec![an_edge(&ws)];
        ws.predict_tool();
        ws.start_tool(ToolKind::Chamfer);
        settle(&mut ws);
        shows_its_button(&ws, "Chamfer");
        assert!(matches!(&ws.tool, Tool::Fillet(t) if t.chamfer && !t.chordal), "{:?}", ws.tool);
        assert_eq!(ws.variants.get("Fillet Size Type"), None);
    }

    #[test]
    fn midplane_keeps_what_the_tool_before_it_made() {
        for faces in [false, true] {
            let mut ws = scene();
            ws.session.selection = vec![flat_face(&ws, glam::DVec3::Z)];
            ws.predict_tool();
            let (body, face) = if let Tool::OffsetFace(t) = &ws.tool { Some((t.body.0, t.faces[0])) } else { None }.unwrap();
            assert!(ws.run_live("offset_face", json!({"body": body, "faces": [face], "distance": 2}), false));
            assert!(ws.is_live());
            let steps = ws.session.all_steps().len();
            if faces {
                ws.session.selection = vec![flat_face(&ws, glam::DVec3::X), flat_face(&ws, glam::DVec3::NEG_X)];
            }
            ws.ui_action(UiAction::Midplane);
            settle(&mut ws);
            shows_its_button(&ws, "Plane - Midplane");
            assert_eq!(ws.is_live(), faces);
            cancels(&mut ws, "Midplane", steps);
        }
    }

    /// The scene with this command run on it, and the step it made opened from History.
    fn step_opened(id: &str, params: serde_json::Value) -> (Workspace, usize) {
        let mut ws = scene();
        ws.session.execute(id, &params).unwrap();
        ws.session.selection.clear();
        let step = ws.session.all_steps().len() - 1;
        settle(&mut ws);
        ws.open_history_step(step);
        settle(&mut ws);
        (ws, step)
    }

    /// The first box's side looking along -X.
    fn left_side() -> (u64, u32) {
        let ws = scene();
        let side = flat_face(&ws, glam::DVec3::NEG_X);
        if let Pick::Face { body, face } = side { Some((body.0, face)) } else { None }.unwrap()
    }

    /// The first box's side pushed out 2 mm with Offset Face, and that step opened: only its card comes up.
    fn offset_face_opened() -> (Workspace, usize) {
        let (body, face) = left_side();
        step_opened("offset_face", json!({"body": body, "faces": [face], "distance": 2}))
    }

    fn step_distance(ws: &Workspace, step: usize) -> Option<f64> {
        ws.session.all_steps()[step].entries[0].params["distance"].as_f64()
    }

    fn scene_extrude_opened() -> (Workspace, usize) {
        let mut ws = scene();
        let step = ws.session.all_steps().iter().position(|h| h.kind == "extrude").unwrap();
        settle(&mut ws);
        ws.open_history_step(step);
        settle(&mut ws);
        assert!(ws.tool.opened_step().is_some(), "{:?}", ws.tool);
        (ws, step)
    }

    #[track_caller]
    fn keeps_section_view_and_measure(ws: &Workspace) {
        for stays in ["Section View (Off)", "Measure"] {
            assert!(ws.seen_column.iter().any(|l| l == stays), "{stays}: {:?}", ws.seen_column);
        }
    }

    #[test]
    fn each_kind_of_step_names_its_tool() {
        let label = |kind: &str, params: serde_json::Value| {
            let entry: shapecraft_doc::LogEntry = serde_json::from_value(json!({"command": kind, "params": params})).unwrap();
            step_tool_def(&HistoryStep { kind: kind.into(), entries: vec![entry], ..Default::default() }).map(|d| d.label)
        };
        for (kind, want) in [
            ("extrude", "Extrude"),
            ("revolve", "Revolve"),
            ("loft", "Loft"),
            ("sweep", "Sweep"),
            ("fill", "Fill (Beta)"),
            ("fillet", "Fillet"),
            ("chamfer", "Chamfer"),
            ("shell", "Shell"),
            ("union", "Union"),
            ("subtract", "Subtract"),
            ("intersect", "Intersect"),
            ("offset_face", "Offset Face"),
            ("replace_face", "Replace Face"),
            ("project_edge", "Project as Edge"),
            ("scale", "Scale"),
            ("translate", "Move/Rotate"),
            ("rotate", "Move/Rotate"),
            ("move_faces", "Move/Rotate"),
            ("mirror", "Mirror"),
            ("align", "Align"),
            ("pattern", "Pattern - Linear"),
            ("pattern_circular", "Pattern - Circular"),
            ("split_body", "Split Body"),
            ("wrap_emboss", "Wrap & Emboss"),
            ("thread", "Thread"),
            ("offset_plane", "Plane - Offset"),
            ("midplane", "Plane - Midplane"),
            ("plane_3points", "Plane Through 3 Points"),
            ("plane_through_edge", "Plane - Through Edge"),
            ("plane_on_curve", "Plane - On Curve at Point"),
            ("plane_perp_edge", "Plane Perpendicular to Edge at Point"),
            ("plane_parallel_face", "Plane Parallel to Face at Point"),
            ("axis_perp_face", "Axis - Perp. to Face"),
            ("axis_along_edge", "Axis - Along Edge"),
            ("axis_cylinder", "Axis - Cylinder/Cone"),
            ("axis_2points", "Axis Through 2 Points"),
            ("axis_2planes", "Axis - 2 Planes"),
        ] {
            assert_eq!(label(kind, json!({})), Some(want), "{kind}");
        }
        assert_eq!(label("rotate", json!({"tool": "axis"})), Some("Rotate Around Axis"));
        for (kind, want) in [("box", "Box"), ("sphere", "Sphere"), ("cone", "Cone"), ("cylinder", "Cylinder")] {
            assert_eq!(label("primitive", json!({"kind": kind})), Some(want));
        }
        for kind in ["import_file", "import_project", "unlinked_copy", "delete", "sketch", "merged", "print_fit_test"] {
            assert_eq!(label(kind, json!({})), None, "{kind}");
        }
    }

    #[test]
    fn a_card_only_step_has_its_tools_button() {
        let (body, face) = left_side();
        for (id, params, label) in [
            ("offset_face", json!({"body": body, "faces": [face], "distance": 2}), "Offset Face"),
            ("mirror", json!({"items": [body], "origin": [-50, 0, 0], "normal": [1, 0, 0], "copy": true}), "Mirror"),
        ] {
            let (mut ws, _) = step_opened(id, params);
            assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
            shows_its_button(&ws, label);
            keeps_section_view_and_measure(&ws);
            ws.show_history = false;
            settle(&mut ws);
            assert!(ws.running_tool().is_none(), "{label}: no card can show");
        }
    }

    #[test]
    fn an_opened_extrude_step_keeps_section_view_and_measure() {
        let (ws, _) = scene_extrude_opened();
        shows_its_button(&ws, "Extrude");
        keeps_section_view_and_measure(&ws);
    }

    #[test]
    fn the_button_stays_while_picks_are_edited() {
        use crate::workspace::step_picks;
        let (body, face) = left_side();
        let (mut ws, step) = step_opened("shell", json!({"body": body, "faces": [face], "thickness": 1}));
        step_picks::begin(&mut ws, step, step_picks::slots("shell")[0], serde_json::Map::new());
        settle(&mut ws);
        assert!(ws.pick_edit.is_some());
        shows_its_button(&ws, "Shell");
        ws.escape();
        settle(&mut ws);
        assert!(ws.pick_edit.is_none());
        shows_its_button(&ws, "Shell");
    }

    #[test]
    fn section_view_works_with_a_step_open() {
        let (mut ws, step) = scene_extrude_opened();
        ws.ui_action(UiAction::SectionView);
        settle(&mut ws);
        assert!(ws.section_pick.is_some());
        // The cylinder's top, clear of the sidebars.
        let at = ws.to_screen(glam::DVec3::new(-20.0, 0.0, 15.0)).unwrap();
        assert!(ws.viewport_rect.contains(at));
        click(&mut ws, at);
        assert!(ws.section.is_some());
        assert_eq!(ws.history.open, Some(step));
    }

    #[test]
    fn the_button_hides_the_card_and_the_step_stays_open() {
        let (mut ws, step) = offset_face_opened();
        for shown in [false, true] {
            assert!(ws.has_options());
            press(&mut ws, "Offset Face");
            assert_eq!((step_card_shown(&ws), ws.history.open), (shown, Some(step)));
            shows_its_button(&ws, "Offset Face");
        }
    }

    #[test]
    fn a_step_opened_after_a_hidden_card_shows_its_own() {
        let (mut ws, step) = offset_face_opened();
        press(&mut ws, "Offset Face");
        assert!(!step_card_shown(&ws));
        let extrude = ws.session.all_steps().iter().position(|h| h.kind == "extrude").unwrap();
        for next in [extrude, step] {
            ws.open_history_step(next);
            settle(&mut ws);
            assert!(step_card_shown(&ws), "step {next}");
        }
    }

    #[test]
    fn with_the_card_off_in_preferences_the_button_brings_it_up() {
        let (mut ws, step) = offset_face_opened();
        ws.settings.card_on_history_edit = false;
        ws.open_history_step(step);
        settle(&mut ws);
        assert!(!step_card_shown(&ws));
        shows_its_button(&ws, "Offset Face");
        press(&mut ws, "Offset Face");
        assert!(step_card_shown(&ws));
    }

    /// 5 typed in the open step's Distance, then a real click on the label `on`.
    fn type_five_then_click(ws: &mut Workspace, on: &str) {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 1000.0));
        let draw = |ws: &mut Workspace, events: Vec<egui::Event>| {
            // Frames far enough apart that the side columns have slid in before the label's place is read.
            let input = egui::RawInput { screen_rect: Some(screen), predicted_dt: 0.25, events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
            out.shapes
        };
        draw(ws, Vec::new());
        assert!(ws.card.edit("distance"));
        draw(ws, Vec::new());
        draw(ws, vec![egui::Event::Text("5".into())]);
        // The label beside the button is part of it.
        let shapes = draw(ws, Vec::new());
        let at = shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == on => Some(t.visual_bounding_rect().center()),
                _ => None,
            })
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
            draw(ws, vec![event]);
        }
        for _ in 0..3 {
            draw(ws, Vec::new());
        }
    }

    #[test]
    fn hiding_the_card_keeps_the_number_typed_in_it() {
        let (mut ws, step) = offset_face_opened();
        type_five_then_click(&mut ws, "Offset Face");
        assert_eq!(step_distance(&ws, step), Some(5.0));
        assert!(!step_card_shown(&ws));
        assert_eq!(ws.history.open, Some(step));
    }

    #[test]
    fn done_keeps_the_number_still_being_typed() {
        for (mut ws, step) in [offset_face_opened(), scene_extrude_opened()] {
            type_five_then_click(&mut ws, "Done");
            assert_eq!(step_distance(&ws, step), Some(5.0));
            assert_eq!(ws.history.open, None);
        }
    }

    #[test]
    fn after_cancel_mid_typing_the_button_still_hides_the_card() {
        let (mut ws, step) = offset_face_opened();
        type_five_then_click(&mut ws, "Cancel");
        assert_eq!((step_distance(&ws, step), ws.history.open), (Some(2.0), None));
        ws.open_history_step(step);
        settle(&mut ws);
        press(&mut ws, "Offset Face");
        assert!(!step_card_shown(&ws));
        assert_eq!(step_distance(&ws, step), Some(2.0));
    }

    #[test]
    fn cancel_takes_back_a_new_wrap_and_emboss() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Wrap");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for (id, params) in [
            ("sketch", json!({"plane": "xy"})),
            ("circle", json!({"center": [0, 0], "radius": 10})),
            ("extrude", json!({"sketch": 1, "region": 0, "distance": 20})),
            ("sketch", json!({"plane": "xz"})),
            ("rectangle", json!({"corner": [-2, 5], "opposite": [2, 15]})),
            ("exit_sketching", json!({})),
        ] {
            ws.session.execute(id, &params).unwrap();
        }
        let body = shapecraft_doc::ItemId(2);
        let round = {
            let b = ws.session.doc.body(body).unwrap();
            let mut faces = 0..ws.session.kernel.face_count(&b.shape).unwrap();
            faces.find(|&f| ws.session.kernel.face_plane(&b.shape, f).ok().flatten().is_none()).unwrap()
        };
        ws.session.selection = vec![Pick::Region { sketch: shapecraft_doc::ItemId(3), region: 0 }, Pick::Face { body, face: round }];
        let before = ws.session.all_steps().len();
        ws.start_tool(ToolKind::WrapEmboss);
        settle(&mut ws);
        assert_eq!(ws.session.all_steps().len(), before + 1);
        shows_its_button(&ws, "Wrap & Emboss");
        ws.confirm_click = Some("Cancel");
        settle(&mut ws);
        assert_eq!((ws.session.all_steps().len(), ws.history.open), (before, None));
    }

    #[test]
    fn another_tool_closes_the_open_step_and_keeps_its_edits() {
        for (mut ws, step) in [offset_face_opened(), scene_extrude_opened()] {
            ws.run("edit_step", json!({"step": step, "params": {"distance": 5}})).unwrap();
            ws.start_tool(ToolKind::Union);
            settle(&mut ws);
            assert_eq!((ws.history.open, step_distance(&ws, step)), (None, Some(5.0)));
            assert!(!matches!(ws.tool, Tool::Idle));
        }
    }

    #[test]
    fn create_drawing_has_the_only_cancel() {
        let (mut ws, _) = offset_face_opened();
        ws.creating_drawing = true;
        settle(&mut ws);
        assert!(ws.seen_bottom.is_empty(), "{:?}", ws.seen_bottom);
    }

    #[test]
    fn the_card_stays_while_its_picks_are_edited() {
        use crate::workspace::step_picks;
        let (mut ws, step) = offset_face_opened();
        step_picks::begin(&mut ws, step, step_picks::slots("offset_face")[0], serde_json::Map::new());
        settle(&mut ws);
        assert!(!ws.has_options());
        press(&mut ws, "Offset Face");
        assert!(step_card_shown(&ws) && ws.pick_edit.is_some());
    }

    #[test]
    fn a_step_with_its_card_hidden_is_finished_as_with_it_shown() {
        for in_preferences in [false, true] {
            for (how, kept) in [("return", true), ("empty click", true), ("escape", false)] {
                let (mut ws, step) = offset_face_opened();
                if in_preferences {
                    ws.settings.card_on_history_edit = false;
                    ws.open_history_step(step);
                } else {
                    press(&mut ws, "Offset Face");
                }
                settle(&mut ws);
                assert!(!step_card_shown(&ws));
                ws.run("edit_step", json!({"step": step, "params": {"distance": 5}})).unwrap();
                match how {
                    "return" => ws.key(egui::Key::Enter, egui::Modifiers::NONE),
                    "escape" => ws.escape(),
                    _ => {
                        let at = ws.to_screen(glam::DVec3::new(10.0, -20.0, 0.0)).unwrap();
                        assert!(ws.viewport_rect.contains(at));
                        click(&mut ws, at);
                    }
                }
                assert_eq!(ws.history.open, None, "{how}, off in preferences: {in_preferences}");
                assert_eq!(step_distance(&ws, step), Some(if kept { 5.0 } else { 2.0 }), "{how}");
            }
        }
    }

    #[test]
    fn a_card_only_step_offers_cancel_and_done() {
        for hidden in [false, true] {
            for (button, kept) in [("Cancel", 2.0), ("Done", 5.0)] {
                let (mut ws, step) = offset_face_opened();
                if hidden {
                    press(&mut ws, "Offset Face");
                }
                assert_eq!(ws.seen_bottom, ["Cancel", "Done"]);
                ws.run("edit_step", json!({"step": step, "params": {"distance": 5}})).unwrap();
                ws.confirm_click = Some(button);
                settle(&mut ws);
                assert_eq!(ws.history.open, None, "{button}");
                assert_eq!(step_distance(&ws, step), Some(kept), "{button}");
                assert!(ws.seen_bottom.is_empty(), "{:?}", ws.seen_bottom);
            }
        }
    }

    #[test]
    fn picking_again_leaves_done_to_the_cards_row() {
        use crate::workspace::step_picks;
        let (body, face) = left_side();
        let (mut ws, step) = step_opened("offset_face", json!({"body": body, "faces": [face], "distance": 2}));
        step_picks::begin(&mut ws, step, step_picks::slots("offset_face")[0], serde_json::Map::new());
        settle(&mut ws);
        assert!(ws.pick_edit.is_some());
        assert!(ws.seen_bottom.is_empty(), "{:?}", ws.seen_bottom);
    }

    #[test]
    fn an_open_steps_cancel_and_done_go_to_the_column_when_preferences_say_so() {
        let (mut ws, _) = offset_face_opened();
        ws.settings.confirm_buttons = "Toolbar".into();
        settle(&mut ws);
        assert!(ws.seen_bottom.is_empty(), "{:?}", ws.seen_bottom);
        for label in ["Done", "Cancel"] {
            assert!(ws.seen_column.iter().any(|l| l == label), "{:?}", ws.seen_column);
        }
    }

    #[test]
    fn section_view_and_measure_keep_the_bottom_row() {
        for action in [UiAction::SectionView, UiAction::Measure] {
            let (mut ws, step) = offset_face_opened();
            ws.ui_action(action);
            settle(&mut ws);
            assert!(ws.seen_bottom.is_empty(), "{action:?}: {:?}", ws.seen_bottom);
            assert_eq!(ws.history.open, Some(step));
            if action == UiAction::SectionView {
                let at = ws.to_screen(glam::DVec3::new(-20.0, 0.0, 15.0)).unwrap();
                click(&mut ws, at);
                assert!(ws.section.is_some_and(|s| s.editing));
                assert!(ws.seen_bottom.is_empty(), "the cut being edited: {:?}", ws.seen_bottom);
            }
        }
    }

    #[test]
    fn another_history_row_keeps_the_number_still_being_typed() {
        for row in ["Extrude 01", "Offset Face 01"] {
            let (mut ws, step) = offset_face_opened();
            type_five_then_click(&mut ws, row);
            assert_eq!(step_distance(&ws, step), Some(5.0), "{row}");
            assert_ne!(ws.history.open, Some(step), "{row}");
        }
    }

    #[test]
    fn another_tool_closes_a_step_whose_picks_are_edited() {
        use crate::workspace::step_picks;
        let (mut ws, step) = offset_face_opened();
        let steps = ws.session.all_steps().len();
        step_picks::begin(&mut ws, step, step_picks::slots("offset_face")[0], serde_json::Map::new());
        settle(&mut ws);
        ws.start_tool(ToolKind::Union);
        settle(&mut ws);
        assert!(ws.pick_edit.is_none() && !matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert_eq!((ws.history.open, ws.session.all_steps().len(), step_distance(&ws, step)), (None, steps, Some(2.0)));
    }
}
