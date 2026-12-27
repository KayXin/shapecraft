//! The floating vertical toolbar with label chips, and the contextual tool sets.
//!
//! Sets and order are as observed (the middle group is contextual).

use crate::theme::menu_chip_scale;
use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use shapecraft_kernel::Feature;

use crate::icons::{self, Icon};
use crate::theme::{self, Tokens, radius};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Start an interactive tool.
    Tool(ToolKind),
    /// Run an engine command directly.
    Command(&'static str),
    Ui(UiAction),
    /// Opens a flyout listing more tools.
    Flyout(Category),
    /// Shown for parity, not built yet.
    Soon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Sketch,
    Line,
    Rectangle,
    Circle,
    Extrude,
    Fillet,
    Shell,
    Revolve,
    Polygon,
    /// Two round ends and two straight sides.
    Slot,
    Arc,
    Move,
    Mirror,
    Pattern,
    Ellipse,
    Spline,
    OffsetFace,
    Scale,
    SplitBody,
    Loft,
    Sweep,
    Trim,
    /// Lines and arcs grown to the next curve.
    Extend,
    OffsetEdge,
    RotateAxis,
    OffsetPlane,
    Plane3,
    CircularPattern,
    Project,
    Text,
    Axis2,
    /// Plane Perpendicular to Edge at Point / Plane Parallel to Face at Point: pick, then click a point.
    PlanePerpEdge,
    PlaneParFace,
    Align,
    ScaleNonUniform,
    /// Two-point move: click where from, then where to.
    Translate,
    PlaneEdge,
    PlaneCurve,
    Union,
    Subtract,
    Intersect,
    /// Rounds corners where sketch lines meet.
    SketchFillet,
    /// Cuts corners where sketch lines meet (#127).
    SketchChamfer,
    /// Chamfer/Fillet started as a bevel (26.200 has Fillet and Chamfer as separate buttons, s11-103).
    Chamfer,
    ReplaceFace,
    ProjectEdge,
    WrapEmboss,
    /// Thread: a screw thread on a cylindrical face.
    Thread,
    /// Tools ▸ Primitives: Box, Sphere, Cone or Cylinder at a clicked point.
    Primitive,
    Fill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    /// View menu entries (the reference's View menu, 04-menu-tree-workspace).
    NearestOrtho,
    /// View ▸ Actual Size: 1 mm of the model is 1 mm on the screen (ours, #62).
    ActualSize,
    /// View ▸ Calibrate Actual Size…: match a card on the screen to a real one.
    CalibrateActualSize,
    /// View ▸ Turntable and Play Saved Views (ours, #212).
    Tour(super::TourKind),
    /// View ▸ Walkthrough Mode (first-person WASD camera).
    Walkthrough,
    /// View ▸ Animation Timeline (collapsible bottom keyframe dock).
    Timeline,
    /// File / View ▸ Export Video / Frames…
    ExportVideo,
    /// Rotate View: 0–3 left/right/up/down by 15°, 4–7 the same by 45°.
    RotateView(u8),
    /// Grid Position: 0 XY, 1 YZ, 2 ZX.
    GridPosition(u8),
    ToggleGrid,
    ToggleAxes,
    ToggleEdges,
    ToggleHiddenEdges,
    ToggleDecals,
    ToggleSketches,
    /// Units: Millimeter, Centimeter, Meter, Inch, Foot.
    Units(u8),
    /// Foot & Inch Format ▸ Architectural (true) / Decimal.
    FeetArchitectural(bool),
    /// Degree Format ▸ Fractional (true) / Decimal.
    DegreesFractional(bool),
    LockGrid,
    CollapseAll,
    /// File ▸ Import Material… / Import Image as Decal…: a picture into the Visualization library.
    ImportMaterial,
    ImportDecal,
    /// Section View's edit column (s16-021).
    DeleteSection,
    Section2D,
    SectionOnly,
    /// View ▸ Show Pinned Measurements.
    TogglePinned,
    ToggleItems,
    ToggleHistory,
    Search,
    ExitSketching,
    /// Preferences ▸ Select button in the sketch column: puts the tool down and stays in the sketch.
    SelectTool,
    DeselectAll,
    /// Edit ▸ Copy / Paste (⌘C / ⌘V) of bodies and construction planes.
    Copy,
    Cut,
    Paste,
    Modeling,
    DisplayModes,
    Measure,
    SectionView,
    Isolate,
    Shortcuts,
    Variables,
    InsertImage,
    /// Insert ▸ File and Project: the file window, and the sheet of local projects.
    InsertFile,
    InsertProject,
    /// An annotation tool on a drawing sheet (see `annotate::DrawTool::from_index`).
    DrawTool(u8),
    /// A Views tool on a drawing sheet (see `sheet_views::ViewTool::from_index`), and its Done / Cancel.
    ViewTool(u8),
    ViewDone,
    ViewCancel,
    Screenshot,
    /// Visualization ▸ Generative Render: the plugin's sheet, or an offer to add the plugin.
    GenerativeRender,
    /// Plane - Midplane: made at once and held, Cancel / Done (as observed).
    Midplane,
    /// Screenshot mode's switches and Capture.
    ShotGrid,
    ShotTransparency,
    ShotEdges,
    ShotCapture,
    /// Shows something without doing anything when clicked (the sketch name row).
    Noop,
    ConstructionMode,
    Help,
    Preferences,
    NavPresets,
    Rename,
    Drawings,
    ExportDrawing,
    CreateDrawing,
    DrawingNext,
    DrawingCancel,
    DrawingProps,
    /// View ▸ Drawing Properties: the Drawings sheet's properties sidebar, shown.
    ShowDrawingProps,
    /// View ▸ Material / Environment / Camera Properties: that page of Visualization's sidebar.
    VisTab(u8),
    Visualization,
    /// The Print workspace (toggles).
    Print,
    /// The tool-mode buttons: confirm, abandon, and the tool's on/off option (Keep Originals, Copy).
    ToolDone,
    ToolCancel,
    ToolOption,
    // Menu-only commands (26.200 menu bar).
    SelectThrough,
    ShowHiddenBodies,
    InvertVisibility,
    /// Item ▸ Show Hidden Sketches / Invert Sketch Visibility: the sketch pair beside the body one.
    ShowHiddenSketches,
    InvertSketchVisibility,
    ZoomToSelection,
    /// The selection framed, else everything (a 3D mouse's left button).
    ZoomToFit,
    /// The View popover's standard views, opened or closed (its right button).
    ViewsMenu,
    RevealInItems,
    /// Item ▸ New Folder with Selection (⌘G): the picked items go into a new Items folder (#109).
    NewFolderWithSelection,
    RenameProject,
    Visualized,
    MeasureMode(u8),
    EditSection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Insert,
    Construct,
    /// Construct's cascades.
    Plane,
    Axis,
    /// The Drawings workspace's flyouts.
    Views,
    Dimensions,
    Geometries,
    Transform,
    Tools,
    /// Tools ▸ Primitives: Box, Sphere, Cone, Cylinder (a cascade of its own).
    Primitives,
    /// Transform ▸ Pattern: Pattern - Linear, Pattern - Circular (a cascade of its own, as observed).
    Pattern,
    /// The tools a short window cut from the contextual set (`Workspace::overflow`).
    Overflow,
}

#[derive(Clone, Copy, Debug)]
pub struct ToolDef {
    pub icon: Icon,
    pub label: &'static str,
    pub sub: Option<&'static str>,
    pub keys: &'static str,
    pub action: Action,
    pub flyout: bool,
}

/// The variants of a tool, picked from a cascade by clicking the tool again while it runs (as observed), and the
/// one used until another is picked.
pub fn variant_icon(label: &str, i: usize) -> Option<Icon> {
    let icons: &[Icon] = match label {
        "Rectangle" => &[Icon::RectCenter, Icon::Rectangle, Icon::Rect3],
        "Circle" => &[Icon::Circle, Icon::Circle2, Icon::Circle3],
        "Ellipse" => &[Icon::Ellipse, Icon::EllipseBox],
        "Polygon" => &[Icon::Triangle, Icon::Polygon, Icon::Hexagon, Icon::Octagon],
        "Slot" => &[Icon::Slot, Icon::SlotCenter],
        "Spline" => &[Icon::SplineControl, Icon::Spline],
        "Pattern" => &[Icon::Pattern, Icon::PatternCircular],
        "Offset Edge" => &[Icon::OffsetEdge, Icon::OffsetChain],
        "Scale" => &[Icon::Scale, Icon::Scale],
        "Measure mode" => &[Icon::Measure, Icon::MDistance, Icon::MAngle],
        "Primitives" => &[Icon::Body, Icon::PrimSphere, Icon::PrimCone, Icon::PrimCylinder],
        _ => &[],
    };
    icons.get(i).copied()
}

pub fn variants(label: &str) -> (&'static [&'static str], usize) {
    match label {
        "Rectangle" => (&["Center", "Diagonal", "3 Points"], 1),
        "Circle" => (&["Center", "2 Points", "3 Points"], 0),
        "Ellipse" => (&["3 Points", "Bounding Box"], 0),
        "Polygon" => (&["Triangle", "Pentagon", "Hexagon", "Octagon"], 1),
        "Slot" => (&["Center to Center", "Center Point"], 0),
        "Spline" => (&["Control", "Fit"], 1),
        "Pattern" => (&["Linear", "Circular"], 0),
        "Offset Edge" => (&["Single", "Chain"], 0),
        "Scale" => (&["Uniform", "Non-uniform"], 1),
        "Measure mode" => (&["Object Measurements", "Point-to-Point Distance", "3-Point Angle"], 0),
        "Resolution" => (&["Actual", "Double", "Full HD", "4K", "8K"], 0),
        "Primitives" => (&["Box", "Sphere", "Cone", "Cylinder"], 0),
        _ => (&[], 0),
    }
}

const fn t(icon: Icon, label: &'static str, keys: &'static str, action: Action) -> ToolDef {
    ToolDef { icon, label, sub: None, keys, action, flyout: false }
}

const fn tv(icon: Icon, label: &'static str, sub: &'static str, keys: &'static str, action: Action) -> ToolDef {
    ToolDef { icon, label, sub: Some(sub), keys, action, flyout: true }
}

use Action::{Command, Flyout, Soon, Tool, Ui as U};

/// 26.200: one "Project ⇧⌘\\" button (its sub-label the workspace you're in) opening the workspace drawer (s11-110).
/// A tool's button as the toolsets have it (the first set listing it).
pub fn def_for(kind: ToolKind) -> Option<ToolDef> {
    [FACE, BODY, EDGE, REGION, SKETCHING, FACES, CURVED_FACE, EDGES, MIXED, PLANE, SKETCH_TAIL, TOOLS, PRIMITIVES, PLANES, AXES_SET]
        .iter()
        .flat_map(|set| set.iter())
        .find(|d| d.action == Action::Tool(kind))
        .copied()
}

pub const TOP: &[ToolDef] = &[t(Icon::Modeling, "Project", "⇧⌘\\", U(UiAction::Drawings))];

pub const ITEMS: ToolDef = t(Icon::Items, "Items", "", U(UiAction::ToggleItems));
pub const SEARCH: ToolDef = t(Icon::Search, "Search", "⌘F", U(UiAction::Search));

pub const IDLE: &[ToolDef] = &[
    t(Icon::Sketch, "Sketch", "", Tool(ToolKind::Sketch)),
    ToolDef { flyout: true, ..t(Icon::Insert, "Insert", "", Flyout(Category::Insert)) },
    ToolDef { flyout: true, ..t(Icon::Construct, "Construct", "", Flyout(Category::Construct)) },
    ToolDef { flyout: true, ..t(Icon::Transform, "Transform", "", Flyout(Category::Transform)) },
    ToolDef { flyout: true, ..t(Icon::Tools, "Tools", "", Flyout(Category::Tools)) },
    // 26.200 ends the idle set with Visualize (the workspaces moved into the Project drawer, s11-002).
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    // ShapeCraft's own: the bodies on a printer's plate, checked for printing.
    t(Icon::Print, "Print", "", U(UiAction::Print)),
];

pub const SKETCHING: &[ToolDef] = &[
    t(Icon::Line, "Line", "L", Tool(ToolKind::Line)),
    t(Icon::Arc, "Arc", "A", Tool(ToolKind::Arc)),
    tv(Icon::Spline, "Spline", "Fit", "I", Tool(ToolKind::Spline)),
    tv(Icon::Rectangle, "Rectangle", "Diagonal", "R", Tool(ToolKind::Rectangle)),
    tv(Icon::Circle, "Circle", "Center", "C", Tool(ToolKind::Circle)),
    tv(Icon::Ellipse, "Ellipse", "3 Points", "", Tool(ToolKind::Ellipse)),
    tv(Icon::Polygon, "Polygon", "Pentagon", "G", Tool(ToolKind::Polygon)),
    tv(Icon::Slot, "Slot", "Center to Center", "", Tool(ToolKind::Slot)),
    t(Icon::SketchProject, "Project", "P", Tool(ToolKind::Project)),
    t(Icon::OffsetEdge, "Offset Edge", "O", Tool(ToolKind::OffsetEdge)),
    t(Icon::Extend, "Extend", "", Tool(ToolKind::Extend)),
    t(Icon::SketchFillet, "Fillet", "", Tool(ToolKind::SketchFillet)),
    t(Icon::SketchChamfer, "Chamfer", "", Tool(ToolKind::SketchChamfer)),
    t(Icon::Text, "Text", "", Tool(ToolKind::Text)),
    t(Icon::SketchMove, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::SketchScale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::SketchPattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::SketchPatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::SketchRotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::SketchMirror, "Mirror", "", Tool(ToolKind::Mirror)),
];

/// Trim and Delete close the sketch column, each in a group of its own (as observed, 26.200).
pub const SKETCH_TAIL: &[ToolDef] = &[t(Icon::Trim, "Trim", "T", Tool(ToolKind::Trim)), t(Icon::Delete, "Delete", "", Command("delete"))];

/// The second row of the head group while sketching: the active sketch's name, or "No active plane" (ghosted)
/// while waiting for one. It only shows which sketch is open. The empty label takes the run-time sub-label.
pub const SKETCH_ROW: ToolDef =
    ToolDef { icon: Icon::Sketch, label: "", sub: None, keys: "", action: Action::Ui(UiAction::Noop), flyout: false };

/// A sketch region picked.
pub const REGION: &[ToolDef] = &[
    t(Icon::Sketch, "Sketch", "", Tool(ToolKind::Sketch)),
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::SketchScale, "Scale Sketch", "", Tool(ToolKind::Scale)),
    t(Icon::SketchPattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::SketchPatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Extrude, "Extrude", "E", Tool(ToolKind::Extrude)),
    t(Icon::Axis, "Axis - Perp. to Face", "", Command("axis_perp_face")),
    t(Icon::Plane, "Plane - Offset", "", Tool(ToolKind::OffsetPlane)),
    t(Icon::Text, "Text", "", Tool(ToolKind::Text)),
    t(Icon::SketchRotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::Loft, "Loft", "", Tool(ToolKind::Loft)),
    t(Icon::SplitBody, "Split Body", "", Soon),
    t(Icon::Revolve, "Revolve", "V", Tool(ToolKind::Revolve)),
    t(Icon::Sweep, "Sweep", "W", Tool(ToolKind::Sweep)),
    t(Icon::Fill, "Fill (Beta)", "", Tool(ToolKind::Fill)),
    t(Icon::OffsetEdge, "Offset Edge", "O", Tool(ToolKind::OffsetEdge)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
    t(Icon::WrapEmboss, "Wrap & Emboss", "", Tool(ToolKind::WrapEmboss)),
];

/// Sketch curves still picked once their sketch is closed (a circle, say); Move/Rotate comes up
/// predicted with its gizmo.
pub const CURVES_OUT: &[ToolDef] = &[
    t(Icon::Sketch, "Sketch", "", Tool(ToolKind::Sketch)),
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::SketchScale, "Scale Sketch", "", Tool(ToolKind::Scale)),
    t(Icon::SketchPattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::SketchPatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::OffsetEdge, "Offset Edge", "O", Tool(ToolKind::OffsetEdge)),
    t(Icon::SketchFillet, "Fillet", "", Tool(ToolKind::SketchFillet)),
    t(Icon::SketchChamfer, "Chamfer", "", Tool(ToolKind::SketchChamfer)),
    t(Icon::PlaneCurve, "Plane - On Curve at Point", "", Tool(ToolKind::PlaneCurve)),
    t(Icon::SketchRotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
];

/// One straight sketch line picked outside its sketch: the curves' set with an axis along it and a plane through it,
/// placed as for a body's edge.
pub const CURVE_LINE_OUT: &[ToolDef] = &[
    t(Icon::Sketch, "Sketch", "", Tool(ToolKind::Sketch)),
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::SketchScale, "Scale Sketch", "", Tool(ToolKind::Scale)),
    t(Icon::SketchPattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::SketchPatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::OffsetEdge, "Offset Edge", "O", Tool(ToolKind::OffsetEdge)),
    t(Icon::SketchFillet, "Fillet", "", Tool(ToolKind::SketchFillet)),
    t(Icon::SketchChamfer, "Chamfer", "", Tool(ToolKind::SketchChamfer)),
    t(Icon::AxisEdge, "Axis - Along Edge", "", Command("axis_along_edge")),
    t(Icon::PlaneCurve, "Plane - On Curve at Point", "", Tool(ToolKind::PlaneCurve)),
    t(Icon::PlaneEdge, "Plane - Through Edge", "", Tool(ToolKind::PlaneEdge)),
    t(Icon::SketchRotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
];

// Face, edge and body sets as observed (screens 60, 61, 64).
/// A flat face picked.
pub const FACE: &[ToolDef] = &[
    t(Icon::Sketch, "Sketch", "", Tool(ToolKind::Sketch)),
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Align, "Align", "", Tool(ToolKind::Align)),
    t(Icon::OffsetFace, "Offset Face", "", Tool(ToolKind::OffsetFace)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::Extrude, "Extrude", "E", Tool(ToolKind::Extrude)),
    t(Icon::Shell, "Shell", "H", Tool(ToolKind::Shell)),
    t(Icon::Axis, "Axis - Perp. to Face", "", Command("axis_perp_face")),
    t(Icon::Plane, "Plane - Offset", "", Tool(ToolKind::OffsetPlane)),
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::Loft, "Loft", "", Tool(ToolKind::Loft)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::Revolve, "Revolve", "V", Tool(ToolKind::Revolve)),
    // The rest goes behind More when the window is too short, which it usually is (s11-122); with only Isolate
    // below (a tool running) Sweep and Replace Face fit (s11-123).
    t(Icon::Sweep, "Sweep", "W", Tool(ToolKind::Sweep)),
    t(Icon::Fill, "Fill (Beta)", "", Tool(ToolKind::Fill)),
    t(Icon::ReplaceFace, "Replace Face", "", Tool(ToolKind::ReplaceFace)),
    t(Icon::OffsetEdge, "Offset Edge", "O", Tool(ToolKind::OffsetEdge)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
    t(Icon::Text, "Text", "", Tool(ToolKind::Text)),
];

/// Ends a contextual set that doesn't fit the window's height and opens the rest (as observed, L05).
pub const MORE_OVERFLOW: ToolDef = ToolDef { flyout: true, ..t(Icon::More, "More", "", Flyout(Category::Overflow)) };

/// One edge picked (no Split Body).
pub const EDGE: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Align, "Align", "", Tool(ToolKind::Align)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::OffsetEdge, "Offset Edge", "O", Tool(ToolKind::OffsetEdge)),
    t(Icon::AxisEdge, "Axis - Along Edge", "", Command("axis_along_edge")),
    t(Icon::PlaneCurve, "Plane - On Curve at Point", "", Tool(ToolKind::PlaneCurve)),
    t(Icon::PlaneEdge, "Plane - Through Edge", "", Tool(ToolKind::PlaneEdge)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
];

/// A whole body picked.
pub const BODY: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Align, "Align", "", Tool(ToolKind::Align)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::Shell, "Shell", "H", Tool(ToolKind::Shell)),
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    t(Icon::CreateDrawing, "Create Drawing", "", U(UiAction::CreateDrawing)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::Union, "Union", "⌘U", Tool(ToolKind::Union)),
    t(Icon::Subtract, "Subtract", "⌘B", Tool(ToolKind::Subtract)),
    t(Icon::Intersect, "Intersect", "⌘I", Tool(ToolKind::Intersect)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
];

/// Two or more bodies picked: the booleans come up under Chamfer and Shell moves down after Mirror,
/// so a short window keeps them in the column instead of behind More (#75).
pub const BODIES: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Align, "Align", "", Tool(ToolKind::Align)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::Union, "Union", "⌘U", Tool(ToolKind::Union)),
    t(Icon::Subtract, "Subtract", "⌘B", Tool(ToolKind::Subtract)),
    t(Icon::Intersect, "Intersect", "⌘I", Tool(ToolKind::Intersect)),
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    t(Icon::CreateDrawing, "Create Drawing", "", U(UiAction::CreateDrawing)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::Shell, "Shell", "H", Tool(ToolKind::Shell)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
];

/// A mesh body picked: no tools that need exact faces; booleans only for a closed mesh
/// (`left_toolbar` drops them for an open one).
pub const MESH: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::Union, "Union", "⌘U", Tool(ToolKind::Union)),
    t(Icon::Subtract, "Subtract", "⌘B", Tool(ToolKind::Subtract)),
    t(Icon::Intersect, "Intersect", "⌘I", Tool(ToolKind::Intersect)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
];

/// Two or more bodies with a mesh among them: the booleans come up below the patterns.
pub const MESHES: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Union, "Union", "⌘U", Tool(ToolKind::Union)),
    t(Icon::Subtract, "Subtract", "⌘B", Tool(ToolKind::Subtract)),
    t(Icon::Intersect, "Intersect", "⌘I", Tool(ToolKind::Intersect)),
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
];

// A curved face, e.g. a fillet's (362).
pub const CURVED_FACE: &[ToolDef] = &[
    // As 26.200 lists it (s24 matrix).
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Align, "Align", "", Tool(ToolKind::Align)),
    t(Icon::OffsetFace, "Offset Face", "", Tool(ToolKind::OffsetFace)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::AxisCyl, "Axis - Cylinder/Cone", "", Command("axis_cylinder")),
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    // Only for a cylinder's wall or a hole; the column leaves it out for other curved faces.
    t(Icon::Thread, "Thread", "", Tool(ToolKind::Thread)),
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::Fill, "Fill (Beta)", "", Tool(ToolKind::Fill)),
    t(Icon::ReplaceFace, "Replace Face", "", Tool(ToolKind::ReplaceFace)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
    t(Icon::WrapEmboss, "Wrap & Emboss", "", Tool(ToolKind::WrapEmboss)),
];

// More than one edge (311): only what works on several edges at once, no Delete.
pub const EDGES: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    tv(Icon::Scale, "Scale", "Non-uniform", "S", Tool(ToolKind::ScaleNonUniform)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
];

// More than one face (329).
/// Several faces picked.
pub const FACES: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::OffsetFace, "Offset Face", "", Tool(ToolKind::OffsetFace)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::Extrude, "Extrude", "E", Tool(ToolKind::Extrude)),
    t(Icon::Shell, "Shell", "H", Tool(ToolKind::Shell)),
    t(Icon::Loft, "Loft", "", Tool(ToolKind::Loft)),
    t(Icon::Fill, "Fill (Beta)", "", Tool(ToolKind::Fill)),
    t(Icon::ReplaceFace, "Replace Face", "", Tool(ToolKind::ReplaceFace)),
    // Two flat faces only; left_toolbar.rs drops them otherwise.
    t(Icon::AxisPlanes, "Axis - 2 Planes", "", Command("axis_2planes")),
    t(Icon::PlaneMid, "Plane - Midplane", "", U(UiAction::Midplane)),
    t(Icon::Visualize, "Visualize", "", U(UiAction::Visualization)),
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::Revolve, "Revolve", "V", Tool(ToolKind::Revolve)),
    t(Icon::Sweep, "Sweep", "W", Tool(ToolKind::Sweep)),
    t(Icon::ProjectSketch, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
];

// Bodies, faces and edges together (310).
pub const MIXED: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    tv(Icon::Scale, "Scale", "Non-uniform", "S", Tool(ToolKind::ScaleNonUniform)),
    tv(Icon::Pattern, "Pattern", "Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::Align, "Align", "", Tool(ToolKind::Align)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::Project, "Project", "P", Tool(ToolKind::Project)),
    t(Icon::CreateDrawing, "Create Drawing", "", U(UiAction::CreateDrawing)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
];

// While a tool waits for more picks the middle of the toolbar is just its option(s) and Cancel, then Done once
// there is something to apply (324–334).
pub const TOOL_DONE: ToolDef = t(Icon::Check, "Done", "", U(UiAction::ToolDone));
pub const TOOL_CANCEL: ToolDef = t(Icon::Close, "Cancel", "", U(UiAction::ToolCancel));
pub const KEEP_ORIGINALS: ToolDef = t(Icon::Gear, "Keep Originals", "", U(UiAction::ToolOption));
pub const KEEP_ORIGINAL: ToolDef = t(Icon::Gear, "Keep Original", "", U(UiAction::ToolOption));
pub const KEEP_ORIGINALS_OF: ToolDef = t(Icon::Gear, "Keep Originals of", "", U(UiAction::ToolOption));
/// Stands for Project as Edge's card (it has no switches; the card shows its picks).
pub const ITEMS_TO_PROJECT: ToolDef = t(Icon::Gear, "Items to Project", "", U(UiAction::ToolOption));
pub const FLIP_ALIGNMENT: ToolDef = t(Icon::Gear, "Flip Alignment", "", U(UiAction::ToolOption));
pub const COPY_OPTION: ToolDef = t(Icon::Gear, "Copy", "", U(UiAction::ToolOption));
/// Move/Rotate's Auto-orientation: the gizmo turns to the face its center is dragged onto.
pub const AUTO_ORIENT_OPTION: ToolDef = t(Icon::Gear, "Auto-orientation", "", U(UiAction::ToolOption));
pub const UNIFORM_OPTION: ToolDef = t(Icon::Gear, "Uniform Orientation", "", U(UiAction::ToolOption));
pub const RULED_OPTION: ToolDef = t(Icon::Gear, "Ruled", "", U(UiAction::ToolOption));
pub const OFFSET_EDGE_TYPE: ToolDef = tv(Icon::OffsetEdge, "Offset Edge Type", "Single", "", Soon);
pub const PATTERN_TYPE: ToolDef = tv(Icon::Pattern, "Pattern Type", "Linear", "", Tool(ToolKind::Pattern));
/// Measure mode's column, as observed (L24): Exit Measure, and the mode with its cascade.
/// Screenshot mode's column, as observed: Exit Screenshot, the grid, background and edge switches, the size, Capture.
pub const EXIT_SCREENSHOT: ToolDef = t(Icon::Close, "Exit Screenshot", "", U(UiAction::Screenshot));
pub const SHOT_GRID: ToolDef = t(Icon::ShotGrid, "Grid", "", U(UiAction::ShotGrid));
pub const SHOT_TRANSPARENCY: ToolDef = t(Icon::ShotChecker, "Transparency", "", U(UiAction::ShotTransparency));
pub const SHOT_EDGES: ToolDef = t(Icon::Body, "Body Edges", "", U(UiAction::ShotEdges));
pub const SHOT_RESOLUTION: ToolDef = ToolDef { flyout: true, ..tv(Icon::ShotResolution, "Resolution", "Actual", "", Soon) };
pub const SHOT_CAPTURE: ToolDef = t(Icon::Screenshot, "Capture", "", U(UiAction::ShotCapture));
/// The Generative Render plugin, from the screenshot.
pub const SHOT_GENERATE: ToolDef = t(Icon::CameraSparkle, "Generative Render", "", U(UiAction::GenerativeRender));
/// Touch screens' on-screen Undo / Redo at the bottom of the left column.
pub const UNDO: ToolDef = t(Icon::Undo, "Undo", "", Action::Command("undo"));
pub const REDO: ToolDef = t(Icon::Redo, "Redo", "", Action::Command("redo"));
pub const EXIT_MEASURE: ToolDef = t(Icon::Close, "Exit Measure", "", U(UiAction::Measure));
pub const MEASURE_MODE: ToolDef = ToolDef { flyout: true, ..tv(Icon::Measure, "Measure mode", "Object Measurements", "", Soon) };

// A construction plane, as observed (291).
pub const PLANE: &[ToolDef] = &[
    t(Icon::Sketch, "Sketch", "", Tool(ToolKind::Sketch)),
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Project, "Project as Sketch", "P", Tool(ToolKind::Project)),
    t(Icon::Axis, "Axis - Perp. to Face", "", Command("axis_perp_face")),
    t(Icon::Plane, "Plane - Offset", "", Tool(ToolKind::OffsetPlane)),
    t(Icon::Text, "Text", "", Tool(ToolKind::Text)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::ReplaceFace, "Replace Face", "", Tool(ToolKind::ReplaceFace)),
];

// The Drawings workspace's tools, as observed (dimensions and annotations are still to come).
pub const DRAWINGS: &[ToolDef] = &[
    ToolDef { flyout: true, ..t(Icon::DViews, "Views", "", Flyout(Category::Views)) },
    ToolDef { flyout: true, ..t(Icon::DDimensions, "Dimensions", "", Flyout(Category::Dimensions)) },
    ToolDef { flyout: true, ..t(Icon::DGeometries, "Geometries", "", Flyout(Category::Geometries)) },
    t(Icon::DNote, "Note", "", U(UiAction::DrawTool(6))),
    t(Icon::DImage, "Image", "", U(UiAction::InsertImage)),
];

pub const CREATE_DRAWING: &[ToolDef] =
    &[t(Icon::ChevronRight, "Next", "", U(UiAction::DrawingNext)), t(Icon::Close, "Cancel", "", U(UiAction::DrawingCancel))];

const VIEWS: &[ToolDef] = &[
    t(Icon::DViews, "Base View", "", U(UiAction::ViewTool(0))),
    t(Icon::Project, "Projection", "", U(UiAction::ViewTool(1))),
    t(Icon::SectionView, "Section View", "", U(UiAction::ViewTool(2))),
    t(Icon::Circle, "Detail View", "", U(UiAction::ViewTool(3))),
];

pub const VIEW_DONE: &[ToolDef] = &[t(Icon::Check, "Done", "", U(UiAction::ViewDone))];
pub const VIEW_CANCEL: &[ToolDef] = &[t(Icon::Close, "Cancel", "", U(UiAction::ViewCancel))];

const DIMENSIONS: &[ToolDef] = &[
    t(Icon::Measure, "Line Length", "", U(UiAction::DrawTool(0))),
    t(Icon::Measure, "Point-to-Point Distance", "", U(UiAction::DrawTool(1))),
    t(Icon::Measure, "Point-to-Line Distance", "", U(UiAction::DrawTool(7))),
    t(Icon::Measure, "Line-to-Line Distance", "", U(UiAction::DrawTool(8))),
    t(Icon::Arc, "Arc Angle", "", U(UiAction::DrawTool(11))),
    t(Icon::Arc, "3-Point Angle", "", U(UiAction::DrawTool(10))),
    t(Icon::Arc, "Line-to-Line Angle", "", U(UiAction::DrawTool(9))),
    t(Icon::Circle, "Radius", "", U(UiAction::DrawTool(2))),
    t(Icon::Circle, "Diameter", "", U(UiAction::DrawTool(3))),
    t(Icon::Measure, "Min-Max Distance", "", U(UiAction::DrawTool(16))),
];

const GEOMETRIES: &[ToolDef] = &[
    t(Icon::Axis, "2-Point Centerline", "", U(UiAction::DrawTool(4))),
    t(Icon::Axis, "2-Line Centerline", "", U(UiAction::DrawTool(12))),
    t(Icon::Circle, "2-Point Circular Centerline", "", U(UiAction::DrawTool(13))),
    t(Icon::Circle, "3-Point Circular Centerline", "", U(UiAction::DrawTool(14))),
    t(Icon::Plus, "Center Mark", "", U(UiAction::DrawTool(5))),
    t(Icon::Plus, "Intersection Mark", "", U(UiAction::DrawTool(15))),
];

pub const SELECTION_HEAD: ToolDef =
    ToolDef { icon: Icon::DeselectAll, label: "Deselect All", sub: None, keys: "⇧⌘A", action: U(UiAction::DeselectAll), flyout: false };

pub const DELETE_SECTION: ToolDef = t(Icon::Delete, "Delete Section", "", U(UiAction::DeleteSection));
pub const SECTION_2D: ToolDef = t(Icon::Section2D, "2D Section View", "", U(UiAction::Section2D));
pub const SECTION_ONLY: ToolDef = t(Icon::SectionOnly, "Section Only", "", U(UiAction::SectionOnly));
pub const DELETE: ToolDef = t(Icon::Delete, "Delete", "", Command("delete"));

// Flyout contents as observed (screens 50–56).
const INSERT: &[ToolDef] = &[
    t(Icon::Variable, "Create Variable", "⇧⌘V", U(UiAction::Variables)),
    t(Icon::DImage, "Image", "", U(UiAction::InsertImage)),
    t(Icon::FolderFilled, "File", "⇧⌘I", U(UiAction::InsertFile)),
    t(Icon::Merged, "Project", "⇧⌘P", U(UiAction::InsertProject)),
];

const CONSTRUCT: &[ToolDef] = &[
    ToolDef { flyout: true, ..t(Icon::PlaneFlat, "Plane", "", Flyout(Category::Plane)) },
    ToolDef { flyout: true, ..t(Icon::AxisDashed, "Axis", "", Flyout(Category::Axis)) },
];

const PLANES: &[ToolDef] = &[
    t(Icon::Plane, "Offset Plane", "", Tool(ToolKind::OffsetPlane)),
    t(Icon::PlaneMid, "Midplane", "", U(UiAction::Midplane)),
    t(Icon::Plane3, "Plane Through 3 Points", "", Tool(ToolKind::Plane3)),
    t(Icon::PlaneCurve, "Plane on Curve at Point", "", Tool(ToolKind::PlaneCurve)),
    t(Icon::PlanePerp, "Plane Perpendicular to Edge at Point", "", Tool(ToolKind::PlanePerpEdge)),
    t(Icon::PlaneEdge, "Plane Through Edge at Angle", "", Tool(ToolKind::PlaneEdge)),
    t(Icon::PlanePar, "Plane Parallel to Face at Point", "", Tool(ToolKind::PlaneParFace)),
];

const AXES_SET: &[ToolDef] = &[
    t(Icon::Axis2, "Axis Through 2 Points", "", Tool(ToolKind::Axis2)),
    t(Icon::AxisPlanes, "Axis Through 2 Planes", "", Command("axis_2planes")),
    t(Icon::AxisCyl, "Axis of Cylinder/Cone", "", Command("axis_cylinder")),
    t(Icon::AxisEdge, "Axis Along Edge", "", Command("axis_along_edge")),
    t(Icon::Axis, "Axis Perpendicular to Face at Point", "", Command("axis_perp_face")),
];

const TRANSFORM: &[ToolDef] = &[
    t(Icon::MoveRotate, "Move/Rotate", "M", Tool(ToolKind::Move)),
    t(Icon::Scale, "Scale", "S", Tool(ToolKind::Scale)),
    t(Icon::Translate, "Translate", "N", Tool(ToolKind::Translate)),
    ToolDef { flyout: true, ..t(Icon::Pattern, "Pattern", "", Flyout(Category::Pattern)) },
    t(Icon::RotateAxis, "Rotate Around Axis", "", Tool(ToolKind::RotateAxis)),
    t(Icon::Align, "Align", "", Tool(ToolKind::Align)),
    t(Icon::Mirror, "Mirror", "", Tool(ToolKind::Mirror)),
];

/// Tools as 26.202 lists it (s37-tools): Fillet and Chamfer apart, Fill (Beta) new.
const TOOLS: &[ToolDef] = &[
    t(Icon::OffsetFace, "Offset Face", "", Tool(ToolKind::OffsetFace)),
    t(Icon::Fillet, "Fillet", "F", Tool(ToolKind::Fillet)),
    t(Icon::Chamfer, "Chamfer", "", Tool(ToolKind::Chamfer)),
    t(Icon::Extrude, "Extrude", "E", Tool(ToolKind::Extrude)),
    t(Icon::Shell, "Shell", "H", Tool(ToolKind::Shell)),
    t(Icon::Loft, "Loft", "", Tool(ToolKind::Loft)),
    t(Icon::Union, "Union", "⌘U", Tool(ToolKind::Union)),
    t(Icon::Subtract, "Subtract", "⌘B", Tool(ToolKind::Subtract)),
    t(Icon::Intersect, "Intersect", "⌘I", Tool(ToolKind::Intersect)),
    t(Icon::SplitBody, "Split Body", "", Tool(ToolKind::SplitBody)),
    t(Icon::Revolve, "Revolve", "V", Tool(ToolKind::Revolve)),
    t(Icon::Sweep, "Sweep", "W", Tool(ToolKind::Sweep)),
    t(Icon::Fill, "Fill (Beta)", "", Tool(ToolKind::Fill)),
    t(Icon::ReplaceFace, "Replace Face", "", Tool(ToolKind::ReplaceFace)),
    t(Icon::ProjectEdge, "Project as Edge", "", Tool(ToolKind::ProjectEdge)),
    t(Icon::WrapEmboss, "Wrap & Emboss", "", Tool(ToolKind::WrapEmboss)),
    t(Icon::Thread, "Thread", "", Tool(ToolKind::Thread)),
    ToolDef { flyout: true, ..t(Icon::Primitives, "Primitives", "", Flyout(Category::Primitives)) },
];

/// Transform ▸ Pattern's cascade.
const PATTERNS: &[ToolDef] = &[
    t(Icon::Pattern, "Pattern - Linear", "", Tool(ToolKind::Pattern)),
    t(Icon::PatternCircular, "Pattern - Circular", "", Tool(ToolKind::CircularPattern)),
];

/// Tools ▸ Primitives' cascade.
const PRIMITIVES: &[ToolDef] = &[
    t(Icon::Body, "Box", "", Tool(ToolKind::Primitive)),
    t(Icon::PrimSphere, "Sphere", "", Tool(ToolKind::Primitive)),
    t(Icon::PrimCone, "Cone", "", Tool(ToolKind::Primitive)),
    t(Icon::PrimCylinder, "Cylinder", "", Tool(ToolKind::Primitive)),
];

pub fn flyout(cat: Category) -> &'static [ToolDef] {
    match cat {
        Category::Insert => INSERT,
        Category::Construct => CONSTRUCT,
        Category::Plane => PLANES,
        Category::Axis => AXES_SET,
        Category::Views => VIEWS,
        Category::Dimensions => DIMENSIONS,
        Category::Geometries => GEOMETRIES,
        Category::Transform => TRANSFORM,
        Category::Tools => TOOLS,
        Category::Primitives => PRIMITIVES,
        Category::Pattern => PATTERNS,
        Category::Overflow => &[],
    }
}

/// The toolbar entry with this label (tools, flyout items, the column's buttons), for custom keys of things that
/// aren't registry commands.
pub fn def_for_label(label: &str) -> Option<ToolDef> {
    let sets: [&[ToolDef]; 24] = [
        SKETCHING,
        SKETCH_TAIL,
        REGION,
        FACE,
        EDGE,
        BODY,
        CURVED_FACE,
        EDGES,
        FACES,
        MIXED,
        PLANE,
        INSERT,
        CONSTRUCT,
        PLANES,
        AXES_SET,
        TRANSFORM,
        TOOLS,
        PRIMITIVES,
        PATTERNS,
        IDLE,
        TOP,
        DRAWINGS,
        DIMENSIONS,
        GEOMETRIES,
    ];
    sets.iter()
        .flat_map(|s| s.iter())
        .find(|d| d.label.eq_ignore_ascii_case(label) && !matches!(d.action, Action::Soon | Action::Flyout(_)))
        .copied()
}

/// The toolbar icon of a command's label, for the command search's rows.
pub fn icon_for_label(label: &str) -> Option<Icon> {
    let sets: [&[ToolDef]; 14] =
        [SKETCHING, SKETCH_TAIL, REGION, FACE, EDGE, BODY, PLANE, INSERT, CONSTRUCT, TRANSFORM, TOOLS, PRIMITIVES, IDLE, TOP];
    let base = label.split(" - ").next().unwrap_or(label);
    sets.iter().flat_map(|s| s.iter()).find(|d| d.label == label || d.label == base).map(|d| d.icon)
}

/// One key cap per glyph ("⇧⌘A" → ⇧ ⌘ A). Returns the width used.
pub fn keycaps(ui: &Ui, left: Pos2, keys: &str, dim: bool) -> f32 {
    let mut x = left.x;
    let font = theme::body(9.5);
    for cap in theme::key_caps(keys) {
        let galley = ui.painter().layout_no_wrap(cap.clone(), font.clone(), Tokens::text_dim());
        let w = galley.size().x.max(7.0) + 7.0;
        let r = Rect::from_min_size(pos2(x, left.y - 8.0), vec2(w, 16.0));
        ui.painter().rect_filled(r, radius(4), if dim { Tokens::chip() } else { Tokens::keycap() });
        let color = if dim { Tokens::text_ghost() } else { Tokens::text_dim() };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, cap, font.clone(), color);
        x += w + 3.0;
    }
    x - left.x
}

/// The label chip beside a tool button. `left_side` puts it to the left of `anchor` (right-hand column).
pub fn chip(ui: &Ui, anchor: Pos2, def: &ToolDef, left_side: bool, dim: bool) -> Rect {
    chip_with(ui, anchor, def, def.sub, left_side, dim, false)
}

/// Whether a sketch list's running tool shows the ≡ settings glyph: the tools and Offset Edge, not the
/// drawing tools.
pub fn has_settings_glyph(def: &ToolDef) -> bool {
    use ToolKind as K;
    matches!(def.action, Tool(k) if !matches!(k, K::Line | K::Arc | K::Spline | K::Rectangle | K::Circle | K::Ellipse | K::Polygon | K::Slot | K::Trim | K::Extend | K::Text | K::Sketch))
}

/// Like [`chip`], with a sub-label decided at run time (sketch name, selection count).
pub fn chip_with(ui: &Ui, anchor: Pos2, def: &ToolDef, sub_text: Option<&str>, left_side: bool, dim: bool, hot: bool) -> Rect {
    chip_full(ui, anchor, def, sub_text, left_side, dim, hot, false)
}

#[allow(clippy::too_many_arguments)]
/// Tools marked as new with a small blue dot after the label (now Primitives alone; Fill (Beta) and the
/// sketch's Fillet lost theirs), and the buttons that hold one (Tools; More when one went behind it).
pub fn is_new(def: &ToolDef) -> bool {
    match def.action {
        Action::Flyout(Category::Primitives) => true,
        Action::Flyout(Category::Overflow) => OVERFLOW_NEW.with(std::cell::Cell::get),
        Action::Flyout(cat) => flyout(cat).iter().any(|d| matches!(d.action, Action::Flyout(Category::Primitives))),
        _ => false,
    }
}

thread_local! {
    /// Set each frame by the left column: whether something marked new is behind More.
    pub static OVERFLOW_NEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set each frame by the left column: what the geometry kernel in use can't do. Tools needing it are greyed out.
    pub static CORE_MISSING: std::cell::RefCell<Vec<Feature>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What a greyed-out tool says when the pointer rests on it.
pub const NEEDS_OCCT: &str = "Needs the Open CASCADE kernel (Preferences ▸ Advanced)";

/// Whether the geometry kernel in use can't do `feature` at all.
pub fn core_lacks(feature: Feature) -> bool {
    CORE_MISSING.with(|m| m.borrow().contains(&feature))
}

/// The kernel feature a card option needs (its parameter and value), when it's one not every kernel has.
pub fn option_feature(key: &str, value: &str) -> Option<Feature> {
    match (key, value) {
        ("corner", "setback") => Some(Feature::SetbackCorners),
        _ => None,
    }
}

/// The kernel feature a tool needs, when it's one not every kernel has.
pub fn feature_of(def: &ToolDef) -> Option<Feature> {
    match def.action {
        Action::Tool(ToolKind::Fill) => Some(Feature::Fill),
        Action::Tool(ToolKind::WrapEmboss) => Some(Feature::WrapEmboss),
        Action::Tool(ToolKind::ProjectEdge) => Some(Feature::ProjectAsEdge),
        _ => None,
    }
}

pub fn chip_full(ui: &Ui, anchor: Pos2, def: &ToolDef, sub_text: Option<&str>, left_side: bool, dim: bool, hot: bool, gear: bool) -> Rect {
    let painter = ui.painter();
    // An empty label shows the run-time text as the label itself (the sketch name row).
    let (title, sub_text) = if def.label.is_empty() { (sub_text.unwrap_or(""), None) } else { (def.label, sub_text) };
    let tr = crate::i18n::tr;
    // Touch screens: labels about 1.15× bigger ("Sketch" 49.5 pt wide on iPad, 41 on a desktop).
    let (label_px, sub_px, half) = if crate::tablet::touch_ui() { (15.5, 11.0, 7.0) } else { (13.5, 9.5, 6.0) };
    // "Project" the thing (Project ▸ Modeling), which many languages don't spell like Project the tool.
    let title = match (title, def.icon) {
        ("Project", Icon::Modeling | Icon::Merged) => tr("Project…").trim_end_matches('…'),
        _ => tr(title),
    };
    let label = painter.layout_no_wrap(title.to_string(), theme::strong(label_px), Tokens::text_strong());
    let sub = sub_text.map(|s| painter.layout_no_wrap(tr(s).to_string(), theme::body(sub_px), Tokens::text_dim()));
    let caps_w: f32 = theme::key_caps(def.keys)
        .into_iter()
        .map(|c| painter.layout_no_wrap(c, theme::body(9.5), Tokens::text_dim()).size().x.max(7.0) + 10.0)
        .sum();
    let text_w = label.size().x.max(sub.as_ref().map_or(0.0, |s| s.size().x));
    let caps_gap = if caps_w == 0.0 { 0.0 } else { 6.0 };
    let gear_w = if gear { 20.0 } else { 0.0 };
    let new_dot = is_new(def);
    let dot_w = if new_dot { 13.0 } else { 0.0 };
    let w = 8.0 + text_w + caps_gap + caps_w + 7.0 + gear_w + dot_w;
    let h = Tokens::CHIP_H * menu_chip_scale();
    let min = if left_side { pos2(anchor.x - w, anchor.y - h / 2.0) } else { pos2(anchor.x, anchor.y - h / 2.0) };
    let rect = Rect::from_min_size(min, vec2(w, h));
    // Labels are bare text; only the hovered one gets a plate, #303032 with
    // no outline, as tall as its button.
    if hot {
        painter.rect_filled(rect, radius(Tokens::CHIP_RADIUS + 2), theme::c(0x303032));
    }
    let text_color = if dim { Tokens::text_ghost() } else { Tokens::text_strong() };
    let (label_y, sub_y) = if sub.is_some() { (rect.center().y - half, rect.center().y + half + 1.0) } else { (rect.center().y, 0.0) };
    // A chip left of its button (right column, constraints) mirrors: key caps first, text right-aligned (L05, 12).
    let (text_x, align) = if left_side { (rect.right() - 8.0, Align2::RIGHT_CENTER) } else { (rect.left() + 8.0, Align2::LEFT_CENTER) };
    painter.text(pos2(text_x, label_y), align, title, theme::strong(label_px), text_color);
    if let Some(s) = sub_text {
        painter.text(pos2(text_x, sub_y), align, tr(s), theme::body(sub_px), Tokens::text_dim());
    }
    if !def.keys.is_empty() {
        let x =
            if left_side { rect.right() - 8.0 - label.size().x - caps_gap - caps_w } else { rect.left() + 8.0 + label.size().x + caps_gap };
        keycaps(ui, pos2(x, label_y), def.keys, dim);
    }
    if new_dot {
        // As observed (s37-tools): a small blue dot after the label (and its key caps).
        let x = if left_side { rect.left() + 10.0 } else { rect.right() - 7.0 - gear_w - 5.0 };
        painter.circle_filled(pos2(x, label_y), 4.0, Tokens::accent());
    }
    if gear {
        // ≡ with a knob on each bar: the tool's settings (s11-099/108/111).
        let c = pos2(rect.right() - 15.0, rect.center().y);
        for (k, dx) in [(-1.0f32, 2.5f32), (0.0, -2.5), (1.0, 1.5)] {
            let y = c.y + k * 3.5;
            painter.line_segment([pos2(c.x - 6.0, y), pos2(c.x + 6.0, y)], Stroke::new(1.1, Tokens::text_dim()));
            painter.circle_filled(pos2(c.x + dx, y), 1.6, Tokens::text_dim());
        }
    }
    rect
}

/// A group of stacked buttons in one rounded container. Returns the clicked index.
pub fn group(ui: &mut Ui, top_left: Pos2, defs: &[ToolDef], active: &[bool], chips: bool, id: &str) -> Option<usize> {
    group_with(ui, top_left, defs, &[], active, chips, id)
}

/// [`group`] with run-time sub-labels (`subs[i]` overrides `defs[i].sub` when present).
pub fn group_with(
    ui: &mut Ui,
    top_left: Pos2,
    defs: &[ToolDef],
    subs: &[Option<String>],
    active: &[bool],
    chips: bool,
    id: &str,
) -> Option<usize> {
    group_full(ui, top_left, defs, subs, active, &[], chips, id, None, false)
}

/// [`group_with`] plus per-button disabled flags (drawn ghosted, like an idle Delete), and whether the active button
/// shows the ≡ settings glyph (`gear`).
#[allow(clippy::too_many_arguments)]
pub fn group_full(
    ui: &mut Ui,
    top_left: Pos2,
    defs: &[ToolDef],
    subs: &[Option<String>],
    active: &[bool],
    disabled: &[bool],
    chips: bool,
    id: &str,
    split: Option<usize>,
    gear: bool,
) -> Option<usize> {
    let disabled_at = |i: usize| disabled.get(i).copied().unwrap_or(false);
    if defs.is_empty() {
        return None;
    }
    let pitch = Tokens::tool_pitch();
    let w = Tokens::tool_button();
    let extra = if split.is_some() { SPLIT_GAP } else { 0.0 };
    let container = Rect::from_min_size(top_left, vec2(w, group_height(defs.len()) + extra));
    // A pen or finger just past a button (between two groups, or on the column's edge) does nothing: it isn't the view's.
    if crate::tablet::touch_ui() || crate::tablet::pen_seen() {
        ui.interact(container.expand2(vec2(4.0, GROUP_GAP)), ui.scope_id().with((id, "under")), Sense::click_and_drag());
    }
    ui.painter().rect_filled(container, radius(Tokens::TOOL_RADIUS), Tokens::button());
    ui.painter().rect_stroke(container, radius(Tokens::TOOL_RADIUS), Stroke::new(1.0, Tokens::tool_border()), StrokeKind::Inside);
    // A thin line in the gap before `split` (the More button of a cut-down set, as observed).
    if let Some(k) = split {
        let y = top_left.y + k as f32 * pitch + extra / 2.0 + 0.5;
        ui.painter().line_segment([pos2(top_left.x + 11.0, y), pos2(top_left.x + w - 11.0, y)], Stroke::new(2.0, Tokens::tool_separator()));
    }
    let mut clicked = None;
    for (i, def) in defs.iter().enumerate() {
        let below = if split.is_some_and(|k| i >= k) { extra } else { 0.0 };
        let r = Rect::from_min_size(pos2(top_left.x, top_left.y + 1.0 + i as f32 * pitch + below), vec2(w, pitch));
        let resp: Response = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        // A tool the kernel in use can't do is greyed out and says why.
        let lacking = feature_of(def).is_some_and(core_lacks);
        let resp = if lacking { resp.on_hover_text(NEEDS_OCCT) } else { resp };
        let disabled = disabled_at(i) || lacking;
        // The label chip is part of the button, as in the reference.
        // Hover is decided before painting so the chip can light up with the icon cell (it uses last frame's
        // chip rect, which is where the chip still is).
        let chip_key = ui.scope_id().with((id, i, "chip-rect"));
        let last_chip: Option<Rect> = ui.ctx().data(|d| d.get_temp(chip_key));
        let pointer = ui.input(|inp| inp.pointer.hover_pos());
        let over_chip = chips && pointer.is_some_and(|p| last_chip.is_some_and(|c| c.contains(p)));
        let hovered = resp.hovered() || over_chip;
        let gear = gear && active.get(i).copied().unwrap_or(false);
        // Only for Hovered Buttons: the one label under the pointer.
        let chips = chips && (!crate::theme::only_hovered_labels() || hovered);
        let chip_rect = chips.then(|| {
            let sub = subs.get(i).and_then(|s| s.as_deref()).or(def.sub);
            chip_full(ui, pos2(r.right() + 6.0, r.center().y), def, sub, false, disabled, hovered && !disabled, gear)
        });
        // The gap between the button and its label takes clicks too (as observed: a click there picks the entry).
        let chip_rect = chip_rect.map(|cr| cr.with_min_x(r.right()));
        if let Some(cr) = chip_rect {
            ui.ctx().data_mut(|d| d.insert_temp(chip_key, cr));
        }
        let chip_resp = chip_rect.map(|cr| ui.interact(cr, ui.scope_id().with((id, i, "chip")), Sense::click()));
        let is_active = active.get(i).copied().unwrap_or(false);
        let inner = r.shrink(3.0);
        let button_id = ui.scope_id().with((id, i));
        let lit = crate::motion::lit(ui.ctx(), button_id, hovered && !disabled);
        let held = !disabled && (resp.is_pointer_button_down_on() || chip_resp.as_ref().is_some_and(Response::is_pointer_button_down_on));
        let pressed_from = crate::motion::press_begin(ui);
        // A tool's Done and Cancel are tinted, with a blue ✓ and a red ✕ (measured, 326).
        let tint = match def.action {
            Action::Ui(UiAction::ToolDone | UiAction::ViewDone) => Some((theme::c(0x2e385b), Tokens::sketch_blue())),
            Action::Ui(UiAction::ToolCancel | UiAction::DrawingCancel | UiAction::ViewCancel) => {
                Some((theme::c(0x5b3536), theme::c(0xff4245)))
            }
            _ => None,
        };
        if let Some((fill, _)) = tint {
            ui.painter().rect_filled(inner, radius(7), if hovered { fill.gamma_multiply(1.25) } else { fill });
        } else if is_active && matches!(def.action, Action::Tool(_) | Action::Ui(UiAction::Midplane)) {
            // The running tool's button is white with a dark icon; toggles stay grey.
            ui.painter().rect_filled(inner, radius(7), Color32::WHITE);
        } else if is_active {
            ui.painter().rect_filled(inner, radius(7), Tokens::button_active());
        } else if lit > 0.0 {
            ui.painter().rect_filled(inner, radius(7), Tokens::button_hover().gamma_multiply(lit));
        }
        let color = if disabled {
            Tokens::text_ghost()
        } else if let Some((_, ink)) = tint {
            ink
        } else if is_active && matches!(def.action, Action::Tool(_) | Action::Ui(UiAction::Midplane)) {
            // Dark on the white cell in both themes (the Light theme's button colour is near white).
            if theme::is_light() { super::viewport::PILL_INK } else { Tokens::button() }
        } else if def.action == Action::Soon {
            hex_dim(Tokens::icon())
        } else {
            Tokens::icon()
        };
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(Tokens::tool_icon(), Tokens::tool_icon())), def.icon, color);
        if def.flyout {
            let c = r.right_bottom() + vec2(-6.0, -6.0);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![c, c + vec2(-4.0, 0.0), c + vec2(0.0, -4.0)],
                Tokens::text_dim(),
                Stroke::NONE,
            ));
        }
        crate::motion::press_end(ui, button_id, held, r.center(), pressed_from);
        let was_clicked = resp.clicked() || chip_resp.is_some_and(|c| c.clicked());
        if was_clicked && !disabled {
            clicked = Some(i);
        }
    }
    clicked
}

fn hex_dim(c: Color32) -> Color32 {
    c.gamma_multiply(0.92)
}

/// The extra room around the line before a split group's last part.
pub const SPLIT_GAP: f32 = 6.0;
/// Between a toolbar column's groups (measured, L05).
pub const GROUP_GAP: f32 = 6.0;

/// Total height of a group: a pitch (40, 36 on a phone) per button and the 1 px border top and bottom (measured, L05).
pub fn group_height(n: usize) -> f32 {
    Tokens::tool_pitch() * n as f32 + 2.0
}
