//! The Parameter Card of 26.200 (observed s16-005..011, s29-011..027): a frosted card over the foot of the Items
//! sidebar with the feature's settings. The running Extrude or Fillet opens it from its ≡; clicking a History step
//! opens the same card for that step ("Extrude 01"), and a change there rebuilds the model. Its ⋯ menu says when it
//! opens by itself (Show on Tool Start / Show on History Edit); dragging its title moves it, and the spot is kept.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Map, Value, json};
use shapecraft_doc::{Pick, format_length};
use shapecraft_engine::history::{self, BREAKPOINT, FieldKind};

use super::Workspace;
use super::step_picks::{self, Slot};
use super::tools::{
    BodyMirrorTool, DRAFT_MAX, ExtrudeTool, FilletTool, LinearDir, MirrorField, MirrorPlane, Target, ThreadTool, Tool, TurnField,
};
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens, radius};
use shapecraft_engine::thread::Standard;

/// Which pop-up is open and which number is being typed.
#[derive(Default)]
pub struct CardUi {
    popup: Option<&'static str>,
    pub(super) editing: Option<(&'static str, String, bool)>,
    /// A number being scrubbed: its key, the value when the drag began, and how far it has gone (points).
    scrub: Option<(&'static str, f64, f32)>,
    /// The ⋯ menu is open.
    more: bool,
    /// Where the menu of the ⋯ beside a profile row's Done is open.
    clear_at: Option<egui::Pos2>,
    /// How far a long pop-up list (a thread's sizes) is scrolled, in rows.
    list_scroll: f32,
    /// How far the settings of a card taller than the window are scrolled, in points.
    scroll: f32,
    /// The card's title is being dragged: where the card's corner was and how far the pointer has gone.
    drag: Option<(egui::Pos2, egui::Vec2)>,
    /// The tool the card last saw, so Show on Tool Start opens it once per tool.
    seen_tool: Option<&'static str>,
    /// The opened step (and model) the canvas tool was last set up for, so letting it go doesn't bring it back.
    step_tool_for: Option<(usize, u64)>,
    /// An opened circular pattern step: its parameters when its canvas tool was last built from them, and what the
    /// tool asked for then (only what the tool changes since goes into the step).
    circular_base: Option<(usize, Value, Value)>,
    /// The same for an opened linear pattern step.
    linear_base: Option<(usize, Value, Value)>,
    /// The same for an opened Rotate Around Axis step, with the model's revision then: what its picks belong to changes
    /// with the steps before it and with what is hidden.
    rotate_base: Option<(usize, u64, Value, Value)>,
    /// The model from before the opened Rotate Around Axis step, which its picks belong to.
    pub(super) rotate_before: Option<shapecraft_engine::Session>,
    /// What the opened tool last asked that step to change to. Asked for and still not so, the step can't be that.
    pub(super) rotate_asked: Option<Value>,
    /// A face or edge just clicked for that step goes into it at this time ([`super::Workspace::now`]), unless a second
    /// click takes the whole body first.
    pub(super) rotate_wait: Option<f64>,
    /// The open step's card is put away by its tool's button on the toolbar, or by Show on History Edit being off. Set
    /// anew for each step opened.
    pub(super) hidden: bool,
    /// The rollback made to edit a field of a Mirror step. Kept here, so it is taken back whatever becomes of the tool.
    mirror_at: Option<step_picks::RolledBack>,
    /// What a Mirror step's card goes on with once the History is rebuilt.
    mirror_next: Option<MirrorNext>,
}

/// A field of a Mirror step to edit.
#[derive(Clone)]
struct MirrorOpen {
    field: MirrorField,
    /// The picks to put back in it; None: the step's own.
    tool: Option<BodyMirrorTool>,
    /// What to let go of right away: a pick, or the plane (None).
    off: Option<Option<Pick>>,
}

/// What is left to do for a Mirror step once the History is rebuilt, which can go on in the background.
enum MirrorNext {
    /// Rolled back: the field opens.
    Open(step_picks::RollingBack, MirrorOpen),
    /// The rollback is being taken back, the field closed: canceled or failed, it opens again if its card is still open.
    Restore(step_picks::RolledBack, Option<MirrorOpen>),
    /// The rollback is taken back: these changes go into the step. Refused, `refused` opens; else `then` does.
    Write { at: step_picks::RolledBack, changes: Map<String, Value>, refused: MirrorOpen, then: Option<MirrorField> },
    /// The step was asked to change.
    Written(MirrorWritten),
}

/// A change asked of a Mirror step.
struct MirrorWritten {
    step: usize,
    changes: Map<String, Value>,
    /// The session's revision before.
    revision: u64,
    /// The steps that failed before.
    failing: Vec<bool>,
    /// What opens when it's refused.
    refused: Option<MirrorOpen>,
    /// The field that opens when it isn't.
    then: Option<MirrorField>,
}

impl CardUi {
    /// Puts the open step's card away, or brings it back, with none of its menus open.
    pub(in crate::workspace) fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        self.popup = None;
        self.more = false;
    }

    /// Opens a number of the card for typing, as a click on it does (the control channel's `ui.card_edit`); the
    /// field comes up focused and empty on the next frame. Only the card's own number keys are taken.
    pub(crate) fn edit(&mut self, key: &str) -> bool {
        const KEYS: &[&str] = &["distance", "radius", "angle", "thickness", "draft", "offset", "length", "count", "spacing"];
        let Some(k) = KEYS.iter().chain(DIR_KEYS.iter().flat_map(|d| &d[1..])).find(|k| **k == key) else { return false };
        self.editing = Some((k, String::new(), true));
        true
    }
}

/// Measured on s16-005 (full-size points).
const CARD_W: f32 = 320.0;
const ROW: f32 = 42.0;
/// How many chips of a [`Row::Chips`] sit side by side, and how far below one another their lines are.
const CHIPS_A_LINE: usize = 3;
const CHIP_LINE: f32 = 20.0;
/// A heading between two panels of settings.
const SECTION: f32 = 40.0;
// Frosted: the model shows through a little (s29-014).
fn card_bg() -> Color32 {
    theme::c(0x2a2727).gamma_multiply(0.94)
}
fn inner_bg() -> Color32 {
    theme::c(0x2d2a2a).gamma_multiply(0.94)
}
fn rule() -> Color32 {
    theme::c(0x413f3f)
}
fn pill_grey() -> Color32 {
    theme::c(0x555559)
}
fn seg_bg() -> Color32 {
    theme::c(0x3a3838)
}
fn seg_on() -> Color32 {
    theme::c(0x6a6868)
}
fn link_blue() -> Color32 {
    theme::c(0x5b7cf9)
}

/// What the card shows: the running tool's settings, or a History step's.
enum Source {
    Tool(Box<ExtrudeTool>),
    Fillet(Box<FilletTool>),
    /// Thread (Faces to Thread, Extent, Length, Flip Start Side, Standard, Size, Pitch, Direction; then
    /// ours: Print Fit and its Clearance).
    Thread(Box<ThreadTool>),
    /// Split Body (s29-027): what's split, what it's split with, Keep Originals.
    Split {
        items: usize,
        with: usize,
        keep: bool,
    },
    /// Loft, Sweep or Fill, running.
    Feature(&'static str),
    /// Shell, running: the faces to open, Thickness, Corner Type.
    Shell(Box<super::tools::ShellTool>),
    /// A running tool whose ≡ held a short options list before it became a card (Union, Subtract, Intersect,
    /// Move/Rotate, Mirror, Translate, Pattern - Circular): its picks and switches ([`options_card`]).
    Options,
    /// Tools ▸ Primitives, placed: its sizes and Result.
    Primitive(Box<super::tools::PrimitiveTool>),
    Step(usize),
}

const PRIMITIVE_RESULTS: &[(&str, &str, bool)] =
    &[("New Body", "new", true), ("Union", "union", true), ("Subtract", "subtract", true), ("Intersect", "intersect", true)];

/// The Primitives card (the article's parameter list; Base Center isn't picked again here).
fn primitive_rows(t: &super::tools::PrimitiveTool) -> Vec<Row> {
    let n = |label, key, v: f64| Row::Number(label, key, FieldKind::Length, v, None);
    let mut rows = match t.kind {
        0 => vec![n("Length", "length", t.length), n("Width", "width", t.width), n("Height", "height", t.height)],
        1 => vec![n("Diameter", "diameter", t.diameter)],
        2 => vec![n("Base Diameter", "diameter", t.diameter), n("Top Diameter", "top", t.top), n("Height", "height", t.height)],
        _ => vec![n("Diameter", "diameter", t.diameter), n("Height", "height", t.height)],
    };
    let shown = PRIMITIVE_RESULTS.iter().find(|r| r.1 == t.result).map_or("New Body", |r| r.0);
    rows.push(Row::Choice("Result", "result", shown, PRIMITIVE_RESULTS));
    rows
}

const LOFT_ENDS: &[(&str, &str, bool)] = &[("None", "none", true), ("G1", "g1", true), ("G2", "g2", true)];

/// The settings of Loft, Sweep and Fill, running or as a step: `counts` is how many of each pick, `get` a setting.
fn feature_rows(kind: &str, counts: &[usize], get: &dyn Fn(&str) -> Option<Value>) -> (Vec<Row>, String) {
    let text = |key: &str, choices: &'static [(&'static str, &'static str, bool)]| {
        let set = get(key).and_then(|v| v.as_str().map(str::to_string));
        choices.iter().find(|c| Some(c.1) == set.as_deref()).unwrap_or(&choices[0]).0
    };
    let number = |key: &str, default: f64| get(key).and_then(|v| v.as_f64()).unwrap_or(default);
    let on = |key: &str| get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    let expr = |key: &str| get(key).and_then(|v| v.as_str().map(str::to_string));
    let count = |i: usize| counts.get(i).copied().unwrap_or(0);
    let mut rows = match kind {
        "loft" => vec![
            Row::Picks("Profiles", "face", count(0)),
            Row::Switch("Periodic Loft", "periodic", on("periodic")),
            Row::Picks("Guides", "edge", count(1)),
            Row::Choice("Start Continuity", "start_continuity", text("start_continuity", LOFT_ENDS), LOFT_ENDS),
            Row::Number("Start Magnitude", "start_magnitude", FieldKind::Factor, number("start_magnitude", 1.0), expr("start_magnitude")),
            Row::Choice("End Continuity", "end_continuity", text("end_continuity", LOFT_ENDS), LOFT_ENDS),
            Row::Number("End Magnitude", "end_magnitude", FieldKind::Factor, number("end_magnitude", 1.0), expr("end_magnitude")),
            Row::Switch("Ruled", "ruled", on("ruled")),
        ],
        "sweep" => vec![
            Row::Picks("Profile", "face", count(0)),
            Row::Picks("Path", "edge", count(1)),
            Row::Choice("Profile Position", "position", text("position", POSITIONS), POSITIONS),
            Row::Choice("Orientation", "orientation", text("orientation", ORIENTATIONS), ORIENTATIONS),
            Row::Number("Twist", "twist", FieldKind::Angle, number("twist", 0.0), expr("twist")),
            Row::Number("Scale", "scale", FieldKind::Factor, number("scale", 1.0), expr("scale")),
            Row::Choice("Corner Type", "corners", text("corners", CORNERS), CORNERS),
        ],
        _ => vec![Row::Picks("Boundary Profiles", "face", count(0)), Row::Picks("Guide Curves", "edge", count(1))],
    };
    let result = get("result").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let lit = RESULTS.iter().position(|r| *r == result).unwrap_or(0);
    rows.push(Row::Segments("Result", "", &[Icon::Body, Icon::Union, Icon::Subtract, Icon::Intersect], lit, "result", RESULTS));
    (rows, ["New Body", "Union", "Subtract", "Intersect"][lit].to_string())
}

/// A pick row with nothing in it says what to pick.
/// The card of a running tool that shows a card instead of an options list (Union
/// "To Unite" + Keep Originals; Subtract "Subtract From", "To Subtract", Keep Modified Bodies, Keep Subtracted Bodies;
/// Intersect Body Set #1/#2 and Keep each; Move/Rotate Auto-Orientation). Mirroring curves and Translate carry the
/// switch their options list had; Pattern - Linear and Pattern - Circular list every setting ([`linear_rows`],
/// [`circular_rows`]), Rotate Around Axis and Mirror too ([`rotate_rows`], [`mirror_rows`]). `None` for other tools.
fn options_card(ws: &Workspace) -> Option<(&'static str, Vec<Row>)> {
    Some(match &ws.tool {
        Tool::Boolean(t) => match t.op {
            "subtract" => (
                "Subtract",
                vec![
                    Row::Picks("Subtract From", "body", t.targets.len()),
                    Row::Picks("To Subtract", "body", t.tools.len()),
                    Row::Switch("Keep Modified Bodies", "keep1", t.keep & 1 != 0),
                    Row::Switch("Keep Subtracted Bodies", "keep2", t.keep & 2 != 0),
                ],
            ),
            "intersect" => (
                "Intersect",
                vec![
                    Row::Picks("Body Set #1", "body", t.targets.len().min(1)),
                    Row::Picks("Body Set #2", "body", t.targets.len().saturating_sub(1)),
                    Row::Switch("Keep Body Set #1", "keep1", t.keep & 1 != 0),
                    Row::Switch("Keep Body Set #2", "keep2", t.keep & 2 != 0),
                ],
            ),
            _ => ("Union", vec![Row::Picks("To Unite", "body", t.targets.len()), Row::Switch("Keep Originals", "keep_all", t.keep == 3)]),
        },
        Tool::Move(t) if !t.items.is_empty() => ("Move/Rotate", vec![Row::Switch("Auto-Orientation", "option", ws.auto_orient())]),
        Tool::Mirror(t) if !t.split && ws.session.active_sketch.is_none() => {
            ("Mirror", vec![Row::Switch("Keep Originals", "option", t.keep)])
        }
        Tool::BodyMirror(t) => ("Mirror", mirror_rows(t.selection(), t.plane_noun(), t.keep, "option")),
        Tool::Translate { copy, .. } => ("Translate", vec![Row::Switch("Copy", "option", *copy)]),
        Tool::Pattern(t) if !t.on_curves() => (
            "Pattern - Linear",
            // Found when the pattern is made.
            linear_rows(t.items.len(), t.faces.as_ref().map_or(0, |f| f.1.len()), &t.dirs, t.result, 0),
        ),
        Tool::CircularPattern(t) if !t.items.is_empty() || t.faces.is_some() => (
            "Pattern - Circular",
            circular_rows(
                t.items.len(),
                t.faces.as_ref().map_or(0, |f| f.1.len()),
                t.about.is_some(),
                t.spacing,
                t.angle,
                t.uniform,
                i64::from(t.count),
                t.result,
                // Found when the pattern is made.
                0,
            ),
        ),
        Tool::RotateAxis(t) if !t.curves && t.step.is_none() => {
            ("Rotate Around Axis", rotate_rows(t.selection(), t.about.as_ref().map(super::tools::axis_noun), t.angle, None, t.copy))
        }
        _ => return None,
    })
}

/// The settings of Rotate Around Axis: what turns, what the axis is, the angle and Copy.
fn rotate_rows(picks: Vec<Pick>, axis: Option<&'static str>, angle: f64, expr: Option<String>, copy: bool) -> Vec<Row> {
    vec![
        Row::Chips("To Rotate", step_picks::turned_order(picks)),
        Row::Picks("Axis", axis.unwrap_or("axis"), usize::from(axis.is_some())),
        Row::Number("Angle", "angle", FieldKind::Angle, angle, expr),
        Row::Switch("Copy", "copy", copy),
    ]
}

/// The settings of Mirror: what is mirrored, what the plane is and Keep Original, whose switch has this key.
fn mirror_rows(picks: Vec<Pick>, plane: Option<&'static str>, keep: bool, key: &'static str) -> Vec<Row> {
    vec![
        Row::Chips("To Mirror", step_picks::turned_order(picks)),
        Row::Picks("Mirror Plane", plane.unwrap_or("plane"), usize::from(plane.is_some())),
        Row::Switch("Keep Original", key, keep),
    ]
}

const ANGLE_TYPES: &[(&str, &str, bool)] = &[("Total", "total", true), ("Spacing", "spacing", true)];
const ORIENTATION_KINDS: &[(&str, &str, bool)] = &[("Uniform", "uniform", true), ("Rotated", "rotated", true)];

const DISTANCE_TYPES: &[(&str, &str, bool)] = &[("Spacing", "spacing", true), ("Total", "total", true)];

/// The keys of a linear pattern's three directions on its card: Distance Type, Distance and Quantity of each.
const DIR_KEYS: [[&str; 3]; 3] = [
    ["distance_type.0", "distance.0", "count.0"],
    ["distance_type.1", "distance.1", "count.1"],
    ["distance_type.2", "distance.2", "count.2"],
];

/// The settings of a linear pattern of bodies or faces, as plain values (the running tool's card and a pattern step's
/// card both list them): what is patterned and its Result (bodies only) first, then the distance and how many of
/// each direction under its own heading.
fn linear_rows(bodies: usize, faces: usize, dirs: &[LinearDir; 3], result: &str, targets: usize) -> Vec<Row> {
    let mut rows = vec![Row::Picks("Bodies", "body", bodies), Row::Picks("Faces", "face", faces)];
    if faces == 0 {
        rows.extend(result_rows(result, targets));
    }
    for ((d, [kind, distance, count]), heading) in dirs.iter().zip(DIR_KEYS).zip(["Direction #1", "Direction #2", "Direction #3"]) {
        rows.extend([
            Row::Section(heading),
            Row::Choice("Distance Type", kind, DISTANCE_TYPES[usize::from(d.total)].0, DISTANCE_TYPES),
            Row::Number("Distance", distance, FieldKind::Length, d.distance, None),
            Row::Number("Quantity", count, FieldKind::Count, f64::from(d.count), None),
        ]);
    }
    rows
}

/// A card `full` points tall in a window with `room` for it: how tall it is drawn, and how far its settings scroll.
fn card_fit(full: f32, room: f32) -> (f32, f32) {
    let height = full.min(room);
    (height, full - height)
}

/// A direction's key on the card (`"distance.1"`) as its setting and which direction; any other key as it is.
fn dir_key(key: &str) -> (&str, Option<usize>) {
    match key.rsplit_once('.').and_then(|(field, k)| Some((field, k.parse().ok().filter(|k| *k < 3)?))) {
        Some((field, k)) => (field, Some(k)),
        None => (key, None),
    }
}

/// A pattern's Result row, in its own order, and the bodies it works on under it (none for New Body).
fn result_rows(result: &str, targets: usize) -> Vec<Row> {
    let lit = CIRCULAR_RESULTS.iter().position(|r| *r == result).unwrap_or(0);
    let name = ["New Body", "Union", "Intersect", "Subtract"][lit];
    let mut rows =
        vec![Row::Segments("Result", name, &[Icon::Body, Icon::Union, Icon::Intersect, Icon::Subtract], lit, "result", CIRCULAR_RESULTS)];
    if let Some(label) = target_label(result) {
        rows.push(Row::Picks(label, "body", targets));
    }
    rows
}

/// The settings of a circular pattern of bodies or faces, as plain values (the running tool's card and a
/// pattern step's card both list them). The Result row is for bodies only.
#[allow(clippy::too_many_arguments)]
fn circular_rows(
    bodies: usize,
    faces: usize,
    has_axis: bool,
    spacing: bool,
    angle: f64,
    uniform: bool,
    count: i64,
    result: &str,
    targets: usize,
) -> Vec<Row> {
    let mut rows = vec![
        Row::Picks("Bodies", "body", bodies),
        Row::Picks("Faces", "face", faces),
        Row::Picks("Center", "point", usize::from(has_axis)),
        Row::Choice("Angle Type", "spacing", ANGLE_TYPES[usize::from(spacing)].0, ANGLE_TYPES),
        Row::Number("Angle", "angle", FieldKind::Angle, angle, None),
        Row::Choice("Orientation", "orientation", ORIENTATION_KINDS[usize::from(!uniform)].0, ORIENTATION_KINDS),
        Row::Number("Quantity", "count", FieldKind::Count, count as f64, None),
    ];
    if faces == 0 {
        rows.extend(result_rows(result, targets));
    }
    rows
}

/// Whether the running tool's ≡ opens an options card ([`options_card`]).
pub(super) fn has_options_card(ws: &Workspace) -> bool {
    options_card(ws).is_some()
}

fn nothing_picked(label: &str) -> &'static str {
    match label {
        "Guides" => "Select edges or curves...",
        "Guide Curves" => "Select sketch edges...",
        "Path" => "Select edges or curves...",
        "To Object" | "Mirror Plane" => "Select a face or a plane...",
        "To Mirror" => "Select bodies or faces...",
        "Union With" | "Intersect With" | "Subtract From" => "Select bodies...",
        _ => "Select...",
    }
}

/// The running Loft, Sweep or Fill: its picks, row by row.
fn tool_picks(tool: &Tool) -> [Vec<shapecraft_doc::Pick>; 2] {
    match tool {
        Tool::Loft(t) => [t.profiles.clone(), t.guides.clone()],
        Tool::Sweep(t) => [vec![t.profile], t.path.clone()],
        Tool::Fill(t) => [t.profiles.clone(), t.guides.clone()],
        _ => [Vec::new(), Vec::new()],
    }
}

/// One setting of the card.
enum Row {
    /// What the feature was made from: label, what one of them is called, how many.
    Picks(&'static str, &'static str, usize),
    /// Picks of more than one kind under one label, a chip each, in order.
    Chips(&'static str, Vec<Pick>),
    /// Label, key, on.
    Switch(&'static str, &'static str, bool),
    /// Label, sub-label, icons, the lit one, the parameter values they stand for.
    Segments(&'static str, &'static str, &'static [Icon], usize, &'static str, &'static [&'static str]),
    /// Label, key, current value, (shown name, value, enabled).
    Choice(&'static str, &'static str, &'static str, &'static [(&'static str, &'static str, bool)]),
    Number(&'static str, &'static str, FieldKind, f64, Option<String>),
    /// A choice whose options are worked out (a thread standard's sizes): label, key, shown value, (shown, value).
    List(&'static str, &'static str, String, Vec<(String, String)>),
    /// A heading over the settings that follow it, which sit in a panel of their own.
    Section(&'static str),
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Picks(..) => 62.0,
            Row::Chips(_, picks) => 62.0 + CHIP_LINE * picks.len().div_ceil(CHIPS_A_LINE).saturating_sub(1) as f32,
            Row::Section(_) => SECTION,
            _ => ROW,
        }
    }
}

const HANDS: &[(&str, &str, bool)] = &[("Right Hand", "right", true), ("Left Hand", "left", true)];
const EXTENT_KINDS: &[&str] = &["full", "custom"];

/// A thread's settings, whichever way they're held.
struct Thread {
    faces: usize,
    custom: bool,
    length: f64,
    flip: bool,
    standard: Standard,
    size: String,
    pitch: f64,
    left: bool,
    clearance: f64,
    machining: bool,
    class: Option<String>,
    internal: bool,
}

const MANUFACTURING: &[(&str, &str, bool)] = &[("3D Printing", "printing", true), ("Machining", "machining", true)];

fn thread_rows(t: &Thread) -> Vec<Row> {
    let mut rows = vec![
        Row::Picks("Faces to Thread", "face", t.faces),
        Row::Segments(
            "Extent",
            if t.custom { "Custom Length" } else { "Full Length" },
            &[Icon::ThreadFull, Icon::ThreadCustom],
            usize::from(t.custom),
            "extent",
            EXTENT_KINDS,
        ),
    ];
    if t.custom {
        rows.push(Row::Number("Length", "length", FieldKind::Length, t.length, None));
        rows.push(Row::Switch("Flip Start Side", "flip", t.flip));
    }
    // Manufacturing decides the profiles on offer and the fit (Extra Clearance or a Class).
    rows.push(Row::Choice("Manufacturing", "manufacturing", if t.machining { "Machining" } else { "3D Printing" }, MANUFACTURING));
    let profiles: &[Standard] = if t.machining { &Standard::MACHINING } else { &Standard::ALL };
    rows.push(Row::List(
        "Profile",
        "standard",
        t.standard.label().to_string(),
        profiles.iter().map(|s| (s.label().to_string(), s.key().to_string())).collect(),
    ));
    let sizes = t.standard.sizes();
    let pitches = sizes.iter().find(|s| s.name == t.size).map(|s| s.pitches.clone()).unwrap_or_else(|| vec![t.pitch]);
    rows.push(Row::List("Size", "size", t.size.clone(), sizes.into_iter().map(|s| (s.name.clone(), s.name)).collect()));
    rows.push(Row::List(
        if t.standard.per_inch() { "Threads per Inch" } else { "Pitch" },
        "pitch",
        t.standard.pitch_label(t.pitch),
        pitches.iter().map(|&p| (t.standard.pitch_label(p), format!("{p}"))).collect(),
    ));
    rows.push(Row::Choice("Direction", "hand", if t.left { "Left Hand" } else { "Right Hand" }, HANDS));
    if t.machining {
        let classes = t.standard.classes(t.internal);
        let shown = t.class.clone().unwrap_or_else(|| classes[0].to_string());
        rows.push(Row::List("Class", "class", shown, classes.iter().map(|c| (c.to_string(), c.to_string())).collect()));
    } else {
        rows.push(Row::Number("Extra Clearance", "clearance", FieldKind::Length, t.clearance, None));
    }
    rows
}

fn tool_thread(t: &ThreadTool) -> Thread {
    Thread {
        faces: t.faces.len(),
        custom: t.custom,
        length: t.length,
        flip: t.flip,
        standard: t.standard,
        size: t.size.clone(),
        pitch: t.pitch,
        left: t.left,
        clearance: t.clearance,
        machining: t.machining,
        class: t.class.clone(),
        internal: t.face.internal,
    }
}

fn step_thread(ws: &Workspace, i: usize) -> Option<Thread> {
    let all = ws.session.all_steps();
    let e = all.get(i)?.entries.first()?;
    let p = &e.params;
    let standard = p.get("standard").and_then(Value::as_str).and_then(Standard::from_key).unwrap_or(Standard::Iso);
    let size = p.get("size").and_then(Value::as_str).map(str::to_string).unwrap_or_default();
    let pitch = p.get("pitch").and_then(Value::as_f64).or_else(|| standard.size(&size).map(|s| s.default_pitch())).unwrap_or(1.0);
    Some(Thread {
        faces: p.get("faces").and_then(Value::as_array).map_or(1, Vec::len),
        custom: p.get("extent").and_then(Value::as_str) == Some("custom"),
        length: p.get("length").and_then(Value::as_f64).unwrap_or(0.0),
        flip: p.get("flip").and_then(Value::as_bool).unwrap_or(false),
        standard,
        size,
        pitch,
        left: p.get("hand").and_then(Value::as_str) == Some("left"),
        clearance: p.get("clearance").and_then(Value::as_f64).unwrap_or(0.0),
        machining: p.get("manufacturing").and_then(Value::as_str) == Some("machining"),
        class: p.get("class").and_then(Value::as_str).map(str::to_string),
        // Not kept in the step: the step's classes are offered for a bolt unless a nut's class was picked.
        internal: p.get("class").and_then(Value::as_str).is_some_and(|c| c.ends_with(|ch: char| ch.is_ascii_uppercase())),
    })
}

const EXTENTS: &[(&str, &str, bool)] =
    &[("Distance", "distance", true), ("To Object", "to_object", true), ("Through All", "through_all", true)];
const STARTS: &[(&str, &str, bool)] = &[("From Profile", "profile", true), ("Offset", "offset", true), ("From Plane", "plane", true)];
const SIDES: &[&str] = &["one", "symmetric"];
/// With ShapeCraft Extras: Two-Sided too.
const SIDES3: &[&str] = &["one", "symmetric", "two"];
const RESULTS: &[&str] = &["new", "union", "subtract", "intersect"];
/// A pattern's Result row, in its own order.
const CIRCULAR_RESULTS: &[&str] = &["new", "union", "intersect", "subtract"];

/// The row under a pattern's Result that lists the bodies the copies go into (none for New Body).
fn target_label(result: &str) -> Option<&'static str> {
    match result {
        "union" => Some("Union With"),
        "intersect" => Some("Intersect With"),
        "subtract" => Some("Subtract From"),
        _ => None,
    }
}

/// A row of bodies a step works on, picked again with Edit... ([`cut_begin`]).
fn is_target_row(label: &str) -> bool {
    matches!(label, "Union With" | "Intersect With" | "Subtract From")
}
const POSITIONS: &[(&str, &str, bool)] = &[
    ("Auto", "auto", true),
    ("Path Intersection", "intersection", true),
    ("Closest Point", "point", true),
    ("Closest Endpoint", "endpoint", true),
];
const ORIENTATIONS: &[(&str, &str, bool)] = &[("Normal to Path", "normal", true), ("Parallel to Profile", "parallel", true)];
const CORNERS: &[(&str, &str, bool)] = &[("Mitre", "mitre", true), ("Round", "round", true)];
const SHELL_CORNERS: &[(&str, &str, bool)] = &[("Sharp", "sharp", true), ("Round", "round", true)];

/// Shell's card: the faces to open, Thickness, Corner Type.
fn shell_rows(faces: usize, thickness: f64, expr: Option<String>, round: bool) -> Vec<Row> {
    vec![
        Row::Picks("Open Faces", "face", faces),
        Row::Number("Thickness", "thickness", FieldKind::Length, thickness, expr),
        Row::Choice("Corner Type", "corners", if round { "Round" } else { "Sharp" }, SHELL_CORNERS),
    ]
}
const SIZE_TYPES: &[&str] = &["radius", "chordal"];
const CORNER_TYPES: &[&str] = &["rolling_ball", "setback"];
const CONTINUITIES: &[(&str, &str, bool)] = &[("G1 - Tangent", "g1", true), ("G2 - Curvature", "g2", true)];
// Only Auto is built; the others are listed as the reference lists them (s29-012).
const OVERFLOWS: &[(&str, &str, bool)] =
    &[("Auto", "auto", true), ("Cliff", "cliff", false), ("Smooth", "smooth", false), ("Notch", "notch", false)];

/// The fillet settings, whichever way they're held.
struct Fillet {
    edges: usize,
    chordal: bool,
    radius: f64,
    expr: Option<String>,
    g2: bool,
    setback: bool,
    curvature: f64,
    tangent: bool,
}

/// The Fillet card (s29-011): Edge, Type, Radius, Continuity, Corner, Overflow, Curvature, Include Tangent Edges,
/// Y-Shaped Blend.
fn fillet_rows(f: &Fillet) -> Vec<Row> {
    vec![
        Row::Picks("Edge", "edge", f.edges),
        Row::Segments(
            "Type",
            if f.chordal { "Chordal" } else { "Radius" },
            &[Icon::FilletRadius, Icon::FilletChord],
            usize::from(f.chordal),
            "mode",
            SIZE_TYPES,
        ),
        Row::Number("Radius", "radius", FieldKind::Length, f.radius, f.expr.clone()),
        Row::Choice("Continuity", "continuity", if f.g2 { "G2 - Curvature" } else { "G1 - Tangent" }, CONTINUITIES),
        Row::Segments(
            "Corner",
            if f.setback { "Setback" } else { "Rolling Ball" },
            &[Icon::CornerRolling, Icon::CornerSetback],
            usize::from(f.setback),
            "corner",
            CORNER_TYPES,
        ),
        Row::Choice("Overflow", "overflow", "Auto", OVERFLOWS),
        Row::Number("Curvature", "curvature", FieldKind::Factor, f.curvature, None),
        Row::Switch("Include Tangent Edges", "tangent_edges", f.tangent),
        // No Y-shaped blends.
        Row::Switch("Y-Shaped Blend", "y_blend", false),
    ]
}

const CHAMFER_TYPES: &[(&str, &str, bool)] = &[("Equal Distance", "equal", true), ("Two-Distance", "two", true)];

/// The Chamfer card (the manual's list): Edge, Type, Distance (or Distance #1 and #2), Include Tangent Edges.
/// `key`: the first distance's parameter (the running tool calls it "radius", a step "distance").
fn chamfer_rows(edges: usize, d1: f64, d2: Option<f64>, key: &'static str, tangent: bool) -> Vec<Row> {
    let mut rows = vec![
        Row::Picks("Edge", "edge", edges),
        Row::Choice("Type", "type", if d2.is_some() { "Two-Distance" } else { "Equal Distance" }, CHAMFER_TYPES),
    ];
    match d2 {
        Some(d2) => {
            rows.push(Row::Number("Distance #1", key, FieldKind::Length, d1, None));
            rows.push(Row::Number("Distance #2", "distance2", FieldKind::Length, d2, None));
        }
        None => rows.push(Row::Number("Distance", key, FieldKind::Length, d1, None)),
    }
    rows.push(Row::Switch("Include Tangent Edges", "tangent_edges", tangent));
    rows
}

fn tool_fillet(t: &FilletTool) -> Fillet {
    Fillet {
        edges: t.edges.len().max(1),
        chordal: t.chordal,
        radius: t.radius,
        expr: None,
        g2: t.g2,
        setback: t.setback,
        curvature: t.curvature,
        tangent: t.tangent,
    }
}

fn step_fillet(ws: &Workspace, i: usize) -> Option<Fillet> {
    let all = ws.session.all_steps();
    let step = all.get(i)?;
    let e = step.entries.first()?;
    let get = |k: &str| e.params.get(k).and_then(Value::as_str);
    let fields = history::feature("fillet")?.fields;
    Some(Fillet {
        edges: e.params.get("edges").and_then(Value::as_array).map_or(0, Vec::len),
        chordal: matches!(get("mode").or(get("size_type")), Some("chordal" | "chord_width")),
        radius: history::value(step, &fields[0], &ws.session.doc.variables),
        expr: history::expression(step, &fields[0]).map(str::to_string),
        g2: get("continuity") == Some("g2"),
        setback: get("corner") == Some("setback") || e.params.get("setback").and_then(Value::as_bool) == Some(true),
        curvature: e.params.get("curvature").and_then(Value::as_f64).unwrap_or(0.0),
        tangent: e.params.get("tangent_edges").and_then(Value::as_bool) != Some(false),
    })
}

/// A linear pattern step's settings, read from its three directions or from the older single direction.
struct LinearStep {
    dirs: [LinearDir; 3],
    /// Each direction's distance and quantity as typed, where the step keeps an expression.
    exprs: [[Option<String>; 2]; 3],
    result: &'static str,
    /// Where the step keeps the gizmo.
    pivot: Option<glam::DVec3>,
    /// The single direction of an older step that lies along no world axis; it is Direction #1.
    off_axis: Option<glam::DVec3>,
}

impl LinearStep {
    /// The three directions as the command takes them, an expression as it was typed.
    fn directions(&self) -> [Value; 3] {
        std::array::from_fn(|k| {
            let (d, [distance, count]) = (self.dirs[k], &self.exprs[k]);
            let mut e = json!({
                "distance": distance.as_ref().map_or(json!(d.distance), |x| json!(x)),
                "count": count.as_ref().map_or(json!(d.count), |x| json!(x)),
            });
            if d.total {
                e["distance_type"] = json!("total");
            }
            e
        })
    }

    /// The change that puts `directions` into the step, whose parameters are `stored`, and takes the older
    /// single-direction settings out, so the step holds one form.
    fn directions_edit(&self, stored: &Value, directions: [Value; 3]) -> serde_json::Map<String, Value> {
        let mut params = serde_json::Map::new();
        params.insert("directions".into(), Value::Array(directions.into()));
        for old in ["direction", "spacing", "count", "distance_type", "merge"] {
            params.insert(old.into(), Value::Null);
        }
        // `"merge": true` was Union: it is said outright now.
        if stored.get("merge").and_then(Value::as_bool) == Some(true) && stored.get("result").is_none_or(Value::is_null) {
            params.insert("result".into(), json!(self.result));
        }
        params
    }
}

/// A linear pattern step of bodies or faces; `None` for one of sketch curves.
fn step_linear(ws: &Workspace, i: usize) -> Option<LinearStep> {
    let all = ws.session.all_steps();
    let h = all.get(i).filter(|h| h.kind == "pattern")?;
    if step_picks::slots(&h.kind).iter().all(|s| step_picks::picks(h, s).is_empty()) {
        return None;
    }
    let p = &h.entries.first()?.params;
    let vars = &ws.session.doc.variables;
    // A typed expression counts as what it works out to.
    let num = |v: Option<&Value>| match v {
        Some(Value::String(x)) => shapecraft_doc::expr::eval(x, vars).ok(),
        v => v.and_then(Value::as_f64),
    };
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let point = |k: &str| -> Option<glam::DVec3> {
        let l: Vec<f64> = p.get(k)?.as_array()?.iter().filter_map(Value::as_f64).collect();
        let [x, y, z] = l.as_slice() else { return None };
        Some(glam::DVec3::new(*x, *y, *z)).filter(|v| v.is_finite())
    };
    // `"merge": true` is the older spelling of Union.
    let merge = p.get("merge").and_then(Value::as_bool) == Some(true);
    let result = p.get("result").and_then(Value::as_str).unwrap_or(if merge { "union" } else { "new" });
    let mut step = LinearStep {
        dirs: [LinearDir::OFF; 3],
        exprs: Default::default(),
        result: RESULTS.iter().find(|r| **r == result).copied().unwrap_or("new"),
        pivot: point("pivot"),
        off_axis: None,
    };
    if let Some(list) = p.get("directions").filter(|v| !v.is_null()) {
        for ((d, x), e) in step.dirs.iter_mut().zip(&mut step.exprs).zip(list.as_array()?) {
            *d = LinearDir {
                distance: num(e.get("distance")).filter(|v| v.is_finite()).unwrap_or(0.0),
                count: num(e.get("count")).and_then(|n| super::tools::pattern_dir_count(n.round()).ok()).unwrap_or(1),
                total: e.get("distance_type").and_then(Value::as_str) == Some("total"),
            };
            *x = [text(e.get("distance")), text(e.get("count"))];
        }
        return Some(step);
    }
    // The older form keeps the gap between neighbours along one direction; Total only changes how it shows.
    let direction = point("direction")?.try_normalize()?;
    let count = num(p.get("count")).and_then(|n| super::tools::pattern_count(n.round()).ok()).unwrap_or(2);
    let gap = num(p.get("spacing")).filter(|v| v.is_finite())?;
    let total = p.get("distance_type").and_then(Value::as_str) == Some("total");
    let world = super::tools::GizmoFrame::WORLD.axes;
    let (k, sign) = match world.iter().position(|a| a.cross(direction).length() < 1e-9) {
        Some(k) => (k, direction.dot(world[k]).signum()),
        None => {
            step.off_axis = Some(direction);
            (0, 1.0)
        }
    };
    let distance = sign * if total { gap * f64::from(count - 1) } else { gap };
    step.dirs[k] = LinearDir { distance, count, total };
    let quantity = text(p.get("count"));
    // A typed gap goes along as the distance it makes: times the gaps for Total, turned round for the far side.
    let typed = text(p.get("spacing")).map(|gap| match (sign < 0.0, total) {
        (false, false) => gap,
        (far, _) => {
            let gaps = match (&quantity, total) {
                (_, false) => String::new(),
                (Some(n), true) => format!(" * (({n}) - 1)"),
                (None, true) => format!(" * {}", count - 1),
            };
            format!("{}({gap}){gaps}", if far { "-" } else { "" })
        }
    });
    let same = |x: &String| shapecraft_doc::expr::eval(x, vars).is_ok_and(|v| (v - distance).abs() <= 1e-9 * distance.abs().max(1.0));
    step.exprs[k] = [typed.filter(same), quantity];
    Some(step)
}

/// A circular pattern step's settings: the angle as the whole spread, as the step keeps it.
struct CircularStep {
    count: u32,
    total: f64,
    spacing: bool,
    uniform: bool,
    result: &'static str,
    has_axis: bool,
}

fn step_circular(ws: &Workspace, i: usize) -> Option<CircularStep> {
    let all = ws.session.all_steps();
    let p = &all.get(i)?.entries.first()?.params;
    let vars = &ws.session.doc.variables;
    // A typed expression counts as what it works out to.
    let num = |k: &str| match p.get(k) {
        Some(Value::String(x)) => shapecraft_doc::expr::eval(x, vars).ok(),
        v => v.and_then(Value::as_f64),
    };
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    // `"merge": true` is the older spelling of Union.
    let merge = p.get("merge").and_then(Value::as_bool) == Some(true);
    let result = p.get("result").and_then(Value::as_str).unwrap_or(if merge { "union" } else { "new" });
    Some(CircularStep {
        count: num("count").and_then(|n| super::tools::pattern_count(n.round()).ok()).unwrap_or(2),
        total: num("angle").unwrap_or(360.0),
        spacing: p.get("spacing").and_then(Value::as_bool) == Some(true),
        uniform: p.get("orientation").and_then(Value::as_str) == Some("uniform"),
        result: RESULTS.iter().find(|r| **r == result).copied().unwrap_or("new"),
        has_axis: given("about") || given("axis"),
    })
}

/// The Result row lit, and whether that is auto's pick. `side`: which side of the profile's plane the body auto
/// works on is (-1 behind it), `None` when auto makes a new body.
fn result_index(result: &str, side: Option<f64>, distance: f64) -> (usize, bool) {
    match result {
        "new" => (0, false),
        "union" => (1, false),
        "subtract" => (2, false),
        "intersect" => (3, false),
        _ => match side {
            None => (0, true),
            // Not pulled yet: New Body (a circle on a face at 0 mm).
            Some(_) if distance.abs() < 1e-9 => (0, true),
            Some(side) => (if distance * side > 0.0 { 2 } else { 1 }, true),
        },
    }
}

/// The extrude settings, whichever way they're held.
struct Extrude {
    profile: usize,
    symmetric: bool,
    /// Two-Sided: the other side's length.
    two: Option<f64>,
    /// ShapeCraft Extras is on (Sides offers Two-Sided).
    extras: bool,
    through_all: bool,
    to_object: bool,
    from_plane: bool,
    offset: Option<f64>,
    distance: f64,
    draft: f64,
    result: String,
    /// Which side of the profile's plane auto's body is on, `None` for a new body (see [`result_index`]).
    side: Option<f64>,
    /// A depth being typed, which the Result row already counts (as the Result badge does).
    typed: Option<f64>,
    exprs: [Option<String>; 2],
    /// A step's To Object and Start Plane picks (how many), which its card can pick again.
    to_picks: Option<usize>,
    start_picks: Option<usize>,
    /// What one To Object / Start Plane pick is called on its chip ("1 face").
    to_noun: &'static str,
    start_noun: &'static str,
}

/// What a To Object or Start Plane target is called on its chip.
fn target_noun(v: Option<&Value>) -> &'static str {
    match v {
        Some(v) if v.get("plane").is_some() => "plane",
        Some(v) if v.get("face").is_some() => "face",
        Some(v) if v.get("body").is_some() => "body",
        _ => "item",
    }
}

fn extrude_rows(e: &Extrude) -> (Vec<Row>, String) {
    let (lit, auto) = result_index(&e.result, e.side, e.typed.unwrap_or(e.distance));
    let result_sub = format!("{}{}", ["New Body", "Union", "Subtract", "Intersect"][lit], if auto { " - Auto" } else { "" });
    let mut rows = vec![
        Row::Picks("Profile", "face", e.profile),
        if e.extras || e.two.is_some() {
            Row::Segments(
                "Sides",
                if e.two.is_some() {
                    "Two-Sided"
                } else if e.symmetric {
                    "Symmetric"
                } else {
                    "One-Sided"
                },
                &[Icon::Extrude, Icon::ExtrudeSymmetric, Icon::ExtrudeTwoSided],
                if e.two.is_some() { 2 } else { usize::from(e.symmetric) },
                "sides",
                SIDES3,
            )
        } else {
            Row::Segments(
                "Sides",
                if e.symmetric { "Symmetric" } else { "One-Sided" },
                &[Icon::Extrude, Icon::ExtrudeSymmetric],
                usize::from(e.symmetric),
                "sides",
                SIDES,
            )
        },
        Row::Choice(
            "Extent",
            "extent",
            if e.through_all {
                "Through All"
            } else if e.to_object {
                "To Object"
            } else {
                "Distance"
            },
            EXTENTS,
        ),
    ];
    if !e.through_all && !e.to_object {
        rows.push(Row::Number("Distance", "distance", FieldKind::Length, e.distance, e.exprs[0].clone()));
    }
    if let Some(d2) = e.two {
        rows.push(Row::Number("Distance 2", "distance2", FieldKind::Length, d2, None));
    }
    if e.to_object
        && let Some(n) = e.to_picks
    {
        rows.push(Row::Picks("To Object", e.to_noun, n));
    }
    rows.push(Row::Number("Draft Angle", "draft", FieldKind::Angle, e.draft, e.exprs[1].clone()));
    rows.push(Row::Choice(
        "Start",
        "start",
        if e.from_plane {
            "From Plane"
        } else if e.offset.is_some() {
            "Offset"
        } else {
            "From Profile"
        },
        STARTS,
    ));
    if e.from_plane
        && let Some(n) = e.start_picks
    {
        rows.push(Row::Picks("Start Plane", e.start_noun, n));
    }
    if let Some(o) = e.offset {
        rows.push(Row::Number("Start Offset", "start_offset", FieldKind::Length, o, None));
    }
    rows.push(Row::Segments("Result", "", &[Icon::Body, Icon::Union, Icon::Subtract, Icon::Intersect], lit, "result", RESULTS));
    // A cut names what it cuts (26.202, s39-cut-card: "Subtract From  1 body  Edit...").
    if lit == 2 {
        rows.push(Row::Picks("Subtract From", "body", 1));
    }
    (rows, result_sub)
}

fn tool_extrude(ws: &Workspace, t: &ExtrudeTool) -> Extrude {
    // Live, the cut is already in the part: read the side off the step, as the Result badge does.
    let side = ws.extrude_auto_side(t);
    Extrude {
        profile: 1 + t.more.len(),
        symmetric: t.symmetric,
        two: t.two,
        extras: ws.settings.extras,
        through_all: t.through_all,
        to_object: t.to.is_some() || t.picking == Some("to"),
        from_plane: t.start_plane.is_some() || t.picking == Some("start"),
        offset: t.start_offset,
        distance: t.distance,
        draft: t.draft,
        result: t.result.to_string(),
        side,
        typed: ws.numeric_len(),
        exprs: [None, None],
        // To Object names what it reaches, and Edit... picks another (#115).
        to_picks: (t.to.is_some() || t.picking == Some("to")).then_some(usize::from(t.to.is_some())),
        start_picks: None,
        to_noun: target_noun(t.to.as_ref()),
        start_noun: target_noun(t.start_plane.as_ref()),
    }
}

fn step_extrude(ws: &Workspace, i: usize) -> Option<Extrude> {
    let all = ws.session.all_steps();
    let step = all.get(i)?;
    let e = step.entries.first()?;
    let get = |k: &str| e.params.get(k);
    let fields = history::feature("extrude")?.fields;
    let vars = &ws.session.doc.variables;
    // A free-plane profile resting on a body: the side that body was on when the step ran.
    let on_body = e.params.get("face").is_some()
        || e.params
            .get("sketch")
            .and_then(Value::as_u64)
            .and_then(|id| ws.session.doc.sketch(shapecraft_doc::ItemId(id)))
            .is_some_and(|s| s.on_body.is_some());
    let side = if on_body { Some(-1.0) } else { e.params.get("auto_side").and_then(Value::as_f64) };
    Some(Extrude {
        profile: history::profile_count(step).unwrap_or(1),
        symmetric: get("sides").and_then(Value::as_str) == Some("symmetric"),
        two: (get("sides").and_then(Value::as_str) == Some("two")).then(|| get("distance2").and_then(Value::as_f64)).flatten(),
        extras: ws.settings.extras,
        through_all: get("extent").and_then(Value::as_str) == Some("through_all"),
        to_object: get("extent").and_then(Value::as_str) == Some("to_object"),
        from_plane: get("start_plane").is_some_and(|v| !v.is_null()),
        offset: get("start_offset").and_then(Value::as_f64),
        distance: history::value(step, &fields[0], vars),
        draft: history::value(step, &fields[1], vars),
        result: get("result").and_then(Value::as_str).unwrap_or("auto").to_string(),
        side,
        typed: None,
        exprs: [history::expression(step, &fields[0]).map(str::to_string), history::expression(step, &fields[1]).map(str::to_string)],
        to_picks: Some(usize::from(get("to").is_some_and(|v| !v.is_null()))),
        start_picks: Some(usize::from(get("start_plane").is_some_and(|v| !v.is_null()))),
        to_noun: target_noun(get("to")),
        start_noun: target_noun(get("start_plane")),
    })
    .map(|mut x| {
        // A To Object or Start Plane being picked shows on the card before Done puts it in the step.
        if let Some(ed) = ws.pick_edit.as_ref().filter(|ed| ed.step == i) {
            let noun = target_noun(ed.picks.first().map(step_picks::pick_json).as_ref());
            match ed.slot.key {
                "to" => {
                    (x.to_object, x.to_picks, x.to_noun) = (true, Some(ed.picks.len()), noun);
                    x.through_all = false;
                }
                "start_plane" => {
                    (x.from_plane, x.start_picks, x.start_noun) = (true, Some(ed.picks.len()), noun);
                    x.offset = None;
                }
                _ => {}
            }
        }
        x
    })
}

/// A turn made with Rotate Around Axis, as its card lists it: what turns and the axis as the step has them (or as they
/// are being picked again), the angle (the pull while its handle is held) and Copy.
fn step_rotate_rows(ws: &Workspace, i: usize, step: &shapecraft_doc::HistoryStep) -> Option<Vec<Row>> {
    let p = &step.entries.first()?.params;
    let slots = step_picks::step_slots(step);
    let picked = |slot: &Slot| match ws.pick_edit.as_ref().filter(|ed| ed.step == i && ed.slot == *slot) {
        Some(ed) => ed.picks.clone(),
        None => step_picks::picks(step, slot),
    };
    let open = if let Tool::RotateAxis(t) = &ws.tool { Some(t).filter(|t| t.step.is_some_and(|(s, _)| s == i)) } else { None };
    let turned = match open {
        Some(t) => t.selection(),
        None => slots.first().map(picked).unwrap_or_default(),
    };
    let given = |k: &str| p.get(k).filter(|v| !v.is_null());
    let edited = ws.pick_edit.as_ref().filter(|ed| ed.step == i && slots.get(1) == Some(&ed.slot));
    let axis = match (open, edited) {
        (Some(t), _) => t.about.as_ref().map(super::tools::axis_noun),
        (None, Some(ed)) => match ed.picks.first() {
            Some(a) => Some(axis_noun_of(Some(&step_picks::pick_json(a)))),
            None => ed.line.map(|_| "axis"),
        },
        _ if given("about").is_some() => Some(axis_noun_of(given("about"))),
        _ => (given("origin").is_some() && given("axis").is_some()).then_some("axis"),
    };
    let field = history::feature("rotate")?.fields.first()?;
    let (mut angle, mut expr) =
        (history::value(step, field, &ws.session.doc.variables), history::expression(step, field).map(str::to_string));
    // Its handle held on the canvas: the card shows the pull, as the handle's pill does.
    if let Some(t) = open.filter(|t| t.dragging.is_some()) {
        (angle, expr) = (t.angle, None);
    }
    let copy = p.get("copy").and_then(Value::as_bool).unwrap_or(false);
    Some(rotate_rows(turned, axis, angle, expr, copy))
}

/// What a turn's axis, as its step keeps it, is called on its chip.
fn axis_noun_of(about: Option<&Value>) -> &'static str {
    match about {
        Some(v) if v.get("edge").is_some() => "edge",
        Some(v) if v.get("face").is_some() => "face",
        _ => "axis",
    }
}

/// A plain feature step: its number fields.
fn step_rows(ws: &Workspace, i: usize) -> Option<(String, Vec<Row>, String)> {
    let doc = &ws.session.doc;
    let step = doc.history.iter().chain(&doc.future).nth(i)?;
    if step.kind == "extrude" {
        let mut e = step_extrude(ws, i)?;
        // Its distance or draft handle held on the canvas: the card shows the pull, as the handle's label does.
        if let Tool::Extrude(t) = &ws.tool
            && t.step.is_some_and(|(s, _)| s == i)
        {
            if t.dragging.is_some() {
                e.distance = t.distance;
                e.exprs[0] = None;
            }
            if t.drafting.is_some() {
                e.draft = t.draft;
                e.exprs[1] = None;
            }
            if t.two_dragging.is_some() {
                e.two = t.two;
            }
        }
        let (rows, sub) = extrude_rows(&e);
        return Some((step.label.clone(), rows, sub));
    }
    // Its arrow or profile slider held on the canvas: the card shows that value, as the handle's label does.
    let held = match &ws.tool {
        Tool::Fillet(t) if t.step.is_some_and(|(s, _)| s == i) => Some(t),
        _ => None,
    };
    if step.kind == "fillet" {
        let mut f = step_fillet(ws, i)?;
        if let Some(t) = held {
            if t.dragging.is_some() {
                f.radius = t.radius;
                f.expr = None;
            }
            if t.slider.is_some() {
                f.curvature = t.curvature;
            }
        }
        return Some((step.label.clone(), fillet_rows(&f), String::new()));
    }
    if step.kind == "chamfer" {
        let e = step.entries.first()?;
        let edges = e.params.get("edges").and_then(Value::as_array).map_or(1, Vec::len);
        let mut d1 = e.params.get("distance").and_then(Value::as_f64)?;
        if let Some(t) = held.filter(|t| t.dragging.is_some()) {
            d1 = t.radius;
        }
        let mut d2 = e.params.get("distance2").and_then(Value::as_f64);
        if let Some(two) = held.and_then(|t| t.two.as_ref()).filter(|w| w.dragging.is_some()) {
            d2 = Some(two.d2);
        }
        let tangent = e.params.get("tangent_edges").and_then(Value::as_bool) != Some(false);
        return Some((step.label.clone(), chamfer_rows(edges, d1, d2, "distance", tangent), String::new()));
    }
    if step.kind == "rotate" && step.entries.first().is_some_and(|e| history::by_axis_tool(&e.params)) {
        return Some((step.label.clone(), step_rotate_rows(ws, i, step)?, String::new()));
    }
    if step_picks::mirrors_bodies(step) {
        let rows = match &ws.tool {
            Tool::BodyMirror(t) if t.edit.is_some() => mirror_rows(t.selection(), t.plane_noun(), t.keep, "copy"),
            _ => {
                let e = step.entries.first()?;
                let plane = MirrorPlane::of_params(&e.params).map(|p| p.noun());
                let keep = e.params.get("copy").and_then(Value::as_bool).unwrap_or(true);
                mirror_rows(step_picks::turned(&e.params, &e.selection), plane, keep, "copy")
            }
        };
        return Some((step.label.clone(), rows, String::new()));
    }
    if matches!(step.kind.as_str(), "loft" | "sweep")
        || step.kind == "fill" && step.entries.first().is_some_and(|e| e.params.get("body").is_none())
    {
        let counts: Vec<usize> = step_picks::slots(&step.kind).iter().map(|s| step_picks::picks(step, s).len()).collect();
        let e = step.entries.first()?;
        let vars = &ws.session.doc.variables;
        let get = |key: &str| -> Option<Value> {
            let v = e.params.get(key)?.clone();
            // A typed expression shows as it was typed, and counts as what it works out to.
            match (&v, matches!(key, "twist" | "scale" | "start_magnitude" | "end_magnitude")) {
                (Value::String(x), true) => shapecraft_doc::expr::eval(x, vars).ok().map(|n| json!(n)),
                _ => Some(v),
            }
        };
        let (rows, sub) = feature_rows(&step.kind, &counts, &get);
        return Some((step.label.clone(), rows, sub));
    }
    if step.kind == "thread" {
        return Some((step.label.clone(), thread_rows(&step_thread(ws, i)?), String::new()));
    }
    if let Some(p) = step_linear(ws, i) {
        let picked =
            |label: &str| step_picks::slots(&step.kind).iter().find(|s| s.label == label).map_or(0, |s| step_picks::picks(step, s).len());
        let targets = cut_list(ws, i).map_or(0, |l| l.len());
        let rows = linear_rows(picked("Bodies"), picked("Faces"), &p.dirs, p.result, targets);
        return Some((step.label.clone(), rows, String::new()));
    }
    if step.kind == "pattern_circular" {
        let p = step_circular(ws, i)?;
        let picked =
            |label: &str| step_picks::slots(&step.kind).iter().find(|s| s.label == label).map_or(0, |s| step_picks::picks(step, s).len());
        let angle = if p.spacing { super::tools::spacing_step(p.total, p.count) } else { p.total };
        let targets = cut_list(ws, i).map_or(0, |l| l.len());
        let rows = circular_rows(
            picked("Bodies"),
            picked("Faces"),
            p.has_axis,
            p.spacing,
            angle,
            p.uniform,
            i64::from(p.count),
            p.result,
            targets,
        );
        return Some((step.label.clone(), rows, String::new()));
    }
    if step.kind == "shell" {
        let e = step.entries.first()?;
        let field = history::feature("shell")?.fields.first()?;
        let faces = e.params.get("faces").and_then(Value::as_array).map_or(0, Vec::len);
        let round = e.params.get("corners").and_then(Value::as_str) == Some("round");
        let (th, expr) = match &ws.tool {
            // Its arrow held on the canvas: the card shows the pull.
            Tool::Shell(t) if t.step.is_some_and(|(s, _)| s == i) && t.dragging.is_some() => (t.thickness, None),
            _ => (history::value(step, field, &ws.session.doc.variables), history::expression(step, field).map(str::to_string)),
        };
        return Some((step.label.clone(), shell_rows(faces, th, expr, round), String::new()));
    }
    // A primitive's card from History: its sizes and Result (the article: Base Center isn't changed here).
    if step.kind == "primitive" {
        let e = step.entries.first()?;
        let num = |k: &str, d: f64| e.params.get(k).and_then(Value::as_f64).unwrap_or(d);
        let n = |label, key: &'static str, d: f64| Row::Number(label, key, FieldKind::Length, num(key, d), None);
        let mut rows = match e.params.get("kind").and_then(Value::as_str) {
            Some("sphere") => vec![n("Diameter", "diameter", 10.0)],
            Some("cone") => {
                vec![n("Base Diameter", "base_diameter", 10.0), n("Top Diameter", "top_diameter", 0.0), n("Height", "height", 10.0)]
            }
            Some("cylinder") => vec![n("Diameter", "diameter", 10.0), n("Height", "height", 10.0)],
            _ => vec![n("Length", "length", 10.0), n("Width", "width", 10.0), n("Height", "height", 10.0)],
        };
        let result = e.params.get("result").and_then(Value::as_str).unwrap_or("new");
        let shown = PRIMITIVE_RESULTS.iter().find(|r| r.1 == result).map_or("New Body", |r| r.0);
        rows.push(Row::Choice("Result", "result", shown, PRIMITIVE_RESULTS));
        return Some((step.label.clone(), rows, String::new()));
    }
    // An Unlinked Copy has nothing to set (s29-024).
    if step.kind == "unlinked_copy" {
        return None;
    }
    let feature = history::feature(&step.kind)?;
    let vars = &ws.session.doc.variables;
    let mut rows = Vec::new();
    if let Some(n) = history::profile_count(step) {
        rows.push(Row::Picks("Profile", "face", n));
    }
    for slot in step_picks::step_slots(step) {
        let line = usize::from(step_picks::free_line(step, slot).is_some());
        rows.push(Row::Picks(slot.label, slot.noun, step_picks::picks(step, slot).len().max(line)));
    }
    for f in feature.fields {
        rows.push(Row::Number(f.label, f.key, f.kind, history::value(step, f, vars), history::expression(step, f).map(str::to_string)));
    }
    Some((step.label.clone(), rows, String::new()))
}

fn show_value(kind: FieldKind, v: f64, units: shapecraft_doc::Units) -> String {
    match kind {
        FieldKind::Length => format_length(v, units),
        FieldKind::Angle => format!("{}°", format_length(v, shapecraft_doc::Units::Millimeter).trim_end_matches(" mm")),
        FieldKind::Count => format!("{}", v.round() as i64),
        FieldKind::Factor => format_length(v, shapecraft_doc::Units::Millimeter).trim_end_matches(" mm").to_string(),
    }
}

/// The step open from History, with its tool on the canvas or only its card, when that card can show now.
pub(in crate::workspace) fn carded_step(ws: &Workspace) -> Option<usize> {
    let step = match ws.tool.opened_step() {
        Some((i, _)) => Some(i),
        None => ws.history.open.filter(|_| matches!(ws.tool, Tool::Idle) || ws.edits_mirror_step()),
    };
    step.filter(|&i| ws.show_history && ws.drawings.is_none() && !ws.visualizing && step_rows(ws, i).is_some())
}

/// Whether the open step's card is on screen.
pub(in crate::workspace) fn step_card_shown(ws: &Workspace) -> bool {
    !ws.card.hidden && carded_step(ws).is_some()
}

/// Applies the number still being typed in the open step's card, if it's a valid one. A click that closes the step or
/// hides its card is handled before the card is drawn, so the field wouldn't get to do it.
pub(in crate::workspace) fn settle_typed(ws: &mut Workspace) {
    let Some((key, text, _)) = ws.card.editing.take() else { return };
    let Some(step) = carded_step(ws) else { return };
    let kind = step_rows(ws, step).and_then(|(_, rows, _)| {
        rows.iter().find_map(|r| match r {
            Row::Number(_, k, kind, ..) if *k == key => Some(*kind),
            _ => None,
        })
    });
    let value = kind.and_then(|kind| super::history::parse_value(kind, &text, ws.session.doc.units, &ws.session.doc.variables));
    if let Some(value) = value {
        apply(ws, Source::Step(step), key, value);
    }
}

/// Draws the card when there's one to show, and applies what was changed.
pub(super) fn show(ws: &mut Workspace, ui: &mut Ui) {
    // Picking a step's edges, bodies or picks again from its card takes over from the step's canvas tool.
    if ws.tool.opened_step().is_some() && (ws.cut_edit.is_some() || ws.edge_edit.is_some() || ws.pick_edit.is_some()) {
        ws.tool = Tool::Idle;
    }
    // Picking a profile ends with its card, or when the step is gone (undone); the step's own handles stay up meanwhile.
    if ws.profile_edit.is_some_and(|(s, sketch)| {
        Some(s) != ws.history.open
            || step_profiles(ws, s).is_none_or(|(now, _)| now != sketch)
            || !(matches!(ws.tool, Tool::Idle) || ws.tool.opened_step().is_some_and(|(i, _)| i == s))
    }) {
        ws.profile_edit = None;
    }
    if ws.cut_edit.as_ref().is_some_and(|(s, _)| Some(*s) != ws.history.open || !matches!(ws.tool, Tool::Idle)) {
        ws.cut_edit = None;
    }
    if ws.edge_edit.as_ref().is_some_and(|e| Some(e.step) != ws.history.open || !matches!(ws.tool, Tool::Idle)) {
        edge_end(ws, false);
    }
    step_picks::tend(ws);
    mirror_tend(ws);
    step_tool(ws);
    sync_circular_step(ws);
    sync_linear_step(ws);
    sync_rotate_step(ws);
    if !matches!(&ws.tool, Tool::RotateAxis(t) if t.step.is_some()) {
        ws.card.rotate_wait = None;
    }
    if let Some(at) = ws.card.rotate_wait.filter(|at| *at > ws.now) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(at - ws.now));
    }
    // Show on Tool Start: a card tool that has just started opens its card once.
    // (A tool a pick started counts: the reference lights it as running, s29-010.)
    let tool_name = match &ws.tool {
        t if t.opened_step().is_some() || ws.edits_mirror_step() => None,
        Tool::Extrude(_) => Some("extrude"),
        Tool::Fillet(t) if !t.chamfer => Some("fillet"),
        Tool::Fillet(_) => Some("chamfer"),
        Tool::Thread(_) => Some("thread"),
        Tool::Loft(_) => Some("loft"),
        Tool::Sweep(_) => Some("sweep"),
        Tool::Fill(_) => Some("fill"),
        Tool::Shell(_) => Some("shell"),
        Tool::Mirror(t) if t.split => Some("split"),
        _ if options_card(ws).is_some() => Some("options"),
        Tool::Primitive(t) if t.at.is_some() => Some("primitive"),
        _ => None,
    };
    if tool_name != ws.card.seen_tool {
        ws.card.seen_tool = tool_name;
        if tool_name.is_some() && ws.settings.card_on_tool_start && ws.options_menu.is_none() {
            ws.options_menu = Some(ws.viewport_rect.left_top());
        }
    }
    let source = match &ws.tool {
        // (A field of a Mirror step edited: the card is still the step's.)
        t if t.opened_step().is_some() || matches!(t, Tool::Idle) || ws.edits_mirror_step() => {
            match carded_step(ws).filter(|_| step_card_shown(ws)) {
                Some(i) => Source::Step(i),
                None => return,
            }
        }
        Tool::Extrude(t) if ws.options_menu.is_some() => Source::Tool(Box::new(t.clone())),
        Tool::Fillet(t) if ws.options_menu.is_some() => Source::Fillet(Box::new(t.clone())),
        Tool::Thread(t) if ws.options_menu.is_some() => Source::Thread(Box::new(t.clone())),
        Tool::Loft(_) if ws.options_menu.is_some() => Source::Feature("loft"),
        Tool::Sweep(_) if ws.options_menu.is_some() => Source::Feature("sweep"),
        Tool::Fill(_) if ws.options_menu.is_some() => Source::Feature("fill"),
        Tool::Shell(t) if ws.options_menu.is_some() => Source::Shell(Box::new(t.clone())),
        Tool::Mirror(t) if ws.options_menu.is_some() && t.split => Source::Split { items: t.items.len(), with: t.with.len(), keep: t.keep },
        _ if ws.options_menu.is_some() && options_card(ws).is_some() => Source::Options,
        Tool::Primitive(t) if ws.options_menu.is_some() && t.at.is_some() => Source::Primitive(Box::new(t.clone())),
        _ => return,
    };
    let (title, rows, result_sub) = match &source {
        Source::Tool(t) => {
            let (rows, sub) = extrude_rows(&tool_extrude(ws, t));
            ("Extrude".to_string(), rows, sub)
        }
        Source::Fillet(t) if t.chamfer => (
            "Chamfer".to_string(),
            chamfer_rows(t.edges.len().max(1), t.radius, t.two.as_ref().map(|d| d.d2), "radius", t.tangent),
            String::new(),
        ),
        Source::Fillet(t) => ("Fillet".to_string(), fillet_rows(&tool_fillet(t)), String::new()),
        Source::Thread(t) => ("Thread".to_string(), thread_rows(&tool_thread(t)), String::new()),
        Source::Shell(t) => ("Shell".to_string(), shell_rows(t.faces.len(), t.thickness, None, t.round), String::new()),
        Source::Split { items, with, keep } => (
            "Split Body".to_string(),
            vec![
                Row::Picks("To Split", "body", *items),
                Row::Picks("Split With", "item", *with),
                Row::Switch("Keep Originals", "keep", *keep),
            ],
            String::new(),
        ),
        Source::Feature(kind) => {
            let counts = tool_picks(&ws.tool).map(|p| p.len());
            let (set, result) = match &ws.tool {
                Tool::Loft(t) => (t.set.clone(), t.result),
                Tool::Sweep(t) => (t.set.clone(), t.result),
                Tool::Fill(t) => (serde_json::Map::new(), t.result),
                _ => return,
            };
            let get = |key: &str| if key == "result" { Some(json!(result)) } else { set.get(key).cloned() };
            let (rows, sub) = feature_rows(kind, &counts, &get);
            (["Loft", "Sweep", "Fill (Beta)"][["loft", "sweep", "fill"].iter().position(|k| k == kind).unwrap_or(0)].to_string(), rows, sub)
        }
        Source::Step(i) => match step_rows(ws, *i) {
            Some(r) => r,
            None => return,
        },
        Source::Primitive(t) => (t.name().to_string(), primitive_rows(t), String::new()),
        Source::Options => match options_card(ws) {
            Some((title, rows)) => (title.to_string(), rows, String::new()),
            None => return,
        },
    };
    // Why nothing comes of the picks, in a red bar over the settings.
    let error: Option<String> = match &source {
        Source::Feature(_) => ws.preview.as_ref().and_then(|p| p.error.clone()),
        // Mirror's waits, as its message does, for a second click that may take the whole body.
        Source::Step(i) => step_error(ws, *i).or_else(|| ws.mirror_refusal().map(str::to_string)),
        Source::Options => ws.mirror_refusal().map(str::to_string),
        _ => None,
    };
    let bar = if error.is_some() { 44.0 } else { 0.0 };
    let units = ws.session.doc.units;
    let bounds = ui.ctx().content_rect();
    // A card taller than the window keeps its title and scrolls its settings.
    let (height, max_scroll) = card_fit(bar + 42.0 + 10.0 + rows.iter().map(Row::height).sum::<f32>(), bounds.height());
    // Where it was dragged last (kept on screen), else over the foot of the Items sidebar.
    let home = pos2(bounds.left() + 4.0, bounds.bottom() - 5.0 - height);
    let mut corner = ws.settings.card_at.map_or(home, |[x, y]| pos2(x, y));
    if let Some((from, moved)) = ws.card.drag {
        corner = from + moved;
    }
    let corner = pos2(
        corner.x.clamp(bounds.left(), (bounds.right() - CARD_W).max(bounds.left())),
        corner.y.clamp(bounds.top(), (bounds.bottom() - height).max(bounds.top())),
    );
    let card = Rect::from_min_size(corner, vec2(CARD_W, height));
    let mut change: Option<(&'static str, Value)> = None;
    let mut pick_hint: Option<&'static str> = None;
    let mut open_popup: Option<(&'static str, egui::Pos2)> = None;
    let mut profile_click: Option<usize> = None;
    let mut cut_click: Option<usize> = None;
    let mut edge_click: Option<usize> = None;
    let mut cut_clear: Option<usize> = None;
    let mut target_off: Option<(usize, usize)> = None;
    let mut slot_click: Option<(usize, Slot)> = None;
    let mut center_click = false;
    let mut slot_drop: Option<(usize, Slot, usize)> = None;
    // A pick let go of in the running tool's card: which row, which pick.
    let mut drop_pick: Option<(usize, usize)> = None;
    // The running Extrude's To Object: pick it again (true) or let it go (false).
    let mut tool_to: Option<bool> = None;
    // A fillet's edge or an extrude's profile let go of by its own ×: the row, which one.
    let mut own_drop: Option<(&'static str, usize)> = None;
    // The running Rotate Around Axis: a × on a To Rotate chip (its pick) or on the Axis chip (None).
    let mut rotate_off: Option<Option<Pick>> = None;
    // Its To Rotate row (true) or Axis row (false) clicked.
    let mut rotate_row: Option<bool> = None;
    // A × on a To Rotate chip of a Rotate Around Axis step's card: the step, its slot and which pick.
    let mut turned_drop: Option<(usize, Slot, Pick)> = None;
    // Whether its clicks pick what turns (the To Rotate row's dot beats) or the axis (the Axis row's does).
    let rotate_turned = match &ws.tool {
        Tool::RotateAxis(t) if matches!(source, Source::Options) => Some(t.picking_turned || t.about.is_some() || !t.has_picks()),
        _ => None,
    };
    // The running Mirror: a × on a To Mirror chip (its pick) or on the Mirror Plane chip (None).
    let mut mirror_off: Option<Option<Pick>> = None;
    // Its row clicked.
    let mut mirror_row: Option<MirrorField> = None;
    // The row its clicks pick for (None: either).
    let mirror_field = match &ws.tool {
        Tool::BodyMirror(t) if matches!(source, Source::Options) => Some(t.field),
        _ => None,
    };
    // The field of a Mirror step being edited.
    let mirror_edited = match &ws.tool {
        Tool::BodyMirror(t) if t.edit.is_some() => t.field,
        _ => None,
    };
    egui::Area::new(ui.scope_id().with("step-card")).fixed_pos(card.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        let (rect, _) = ui.allocate_exact_size(card.size(), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(rect, radius(10), card_bg());
        p.rect_stroke(rect, radius(10), Stroke::new(1.0, theme::c(0x6f6d6d)), StrokeKind::Inside);
        let head = pos2(rect.left() + 16.0, rect.top() + 19.0);
        p.text(head, Align2::LEFT_CENTER, tr(&title), theme::strong(13.0), Tokens::text_strong());
        let more = pos2(rect.right() - 22.0, head.y);
        // The title row drags the card; the ⋯ ring opens when it opens by itself.
        let title_bar = Rect::from_min_max(rect.min, pos2(more.x - 12.0, rect.top() + 37.0));
        let grip = ui.interact(title_bar, ui.scope_id().with("card-title"), Sense::drag());
        if grip.drag_started() {
            ws.card.drag = Some((corner, vec2(0.0, 0.0)));
        }
        if let Some((_, moved)) = &mut ws.card.drag {
            *moved += grip.drag_delta();
            if grip.drag_stopped() {
                ws.settings.card_at = Some([corner.x, corner.y]);
                ws.card.drag = None;
            }
        }
        if grip.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if ui.interact(Rect::from_center_size(more, vec2(20.0, 20.0)), ui.scope_id().with("card-more"), Sense::click()).clicked() {
            ws.card.more = !ws.card.more;
            ws.popup_opened_at = ws.now;
        }
        more_dots(&p, more);
        p.hline(rect.x_range(), rect.top() + 37.0, Stroke::new(1.0, theme::c(0x4d4a4a)));
        if let Some(why) = &error {
            let r = Rect::from_min_size(pos2(rect.left() + 5.0, rect.top() + 42.0), vec2(rect.width() - 10.0, 38.0));
            p.rect_filled(r, radius(6), theme::c(0x6b2c30));
            icons::paint(
                &p,
                Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(13.0, 13.0)),
                Icon::Warning,
                Tokens::danger(),
            );
            let text = p.layout(crate::i18n::tr_s(why.clone()), theme::body(11.5), Color32::WHITE, r.width() - 40.0);
            p.galley(pos2(r.left() + 30.0, r.center().y - text.size().y.min(36.0) / 2.0), text, Color32::WHITE);
        }
        let inner = Rect::from_min_max(pos2(rect.left() + 5.0, rect.top() + 42.0 + bar), pos2(rect.right() - 5.0, rect.bottom() - 5.0));
        if ui.rect_contains_pointer(rect) {
            ws.card.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        ws.card.scroll = ws.card.scroll.clamp(0.0, max_scroll);
        if max_scroll > 0.0 {
            // A thin bar down the right edge: where the settings in view are among all of them.
            let seen = inner.height() / (inner.height() + max_scroll);
            let thumb =
                Rect::from_min_size(pos2(rect.right() - 4.0, inner.top() + ws.card.scroll * seen), vec2(3.0, inner.height() * seen));
            p.rect_filled(thumb, radius(2), pill_grey());
        }
        // Settings scrolled out of the card are neither drawn nor clicked.
        ui.set_clip_rect(inner);
        let p = p.with_clip_rect(inner);
        // One panel under the settings, or one per run of them between headings.
        let mut top = inner.top() - ws.card.scroll;
        for run in rows.split(|r| matches!(r, Row::Section(_))) {
            let h: f32 = run.iter().map(Row::height).sum();
            if h > 0.0 {
                p.rect_filled(Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), h)), radius(7), inner_bg());
            }
            top += h + SECTION;
        }
        let lx = inner.left() + 11.0;
        let rx = inner.right() - 11.0;
        let mut y = inner.top() - ws.card.scroll;
        for (n, row) in rows.iter().enumerate() {
            let h = row.height();
            let cy = y + ROW / 2.0;
            // A rule between two settings of a panel.
            if n > 0 && !matches!(row, Row::Section(_)) && !matches!(rows[n - 1], Row::Section(_)) {
                p.hline(lx..=rx, y, Stroke::new(1.0, rule()));
            }
            match row {
                Row::Section(label) => {
                    p.text(pos2(lx, y + 27.0), Align2::LEFT_CENTER, tr(label), theme::body(11.0), Tokens::text_dim());
                }
                Row::Picks(label, noun, count) => {
                    p.text(pos2(lx, y + 18.0), Align2::LEFT_CENTER, tr(label), theme::body(13.0), Tokens::text());
                    // Edit... picks the step's regions again in the view; Done applies them.
                    let cut_step = match (&source, *label) {
                        (Source::Step(i), l) if is_target_row(l) => Some(*i),
                        _ => None,
                    };
                    // A setting with picks of its own (a path, a target, the bodies moved).
                    let slot = match &source {
                        Source::Step(i) => {
                            let all = ws.session.all_steps();
                            all.get(*i).and_then(|h| step_picks::step_slots(h).iter().find(|s| s.label == *label)).map(|s| (*i, *s))
                        }
                        _ => None,
                    };
                    let axis_editing = *label == "Axis" && matches!(&ws.tool, Tool::RotateAxis(t) if t.editing == Some(TurnField::Axis));
                    let plane_editing = *label == "Mirror Plane" && mirror_edited == Some(MirrorField::Plane);
                    if axis_editing || plane_editing {
                        beating_dot(ui, &p, pos2(rx - 6.0, y + 48.0));
                    }
                    let slot_editing = axis_editing
                        || plane_editing
                        || slot.is_some_and(|(i, s)| ws.pick_edit.as_ref().is_some_and(|e| e.step == i && e.slot == s));
                    // Extrude's To Object and Start Plane: a chip clicked picks again, and a dot beats while picking.
                    let extrude_row = matches!(*label, "To Object" | "Start Plane");
                    let extrude_picking = extrude_row
                        && match &source {
                            Source::Step(i) => slot_editing && ws.session.all_steps().get(*i).is_some_and(|h| h.kind == "extrude"),
                            Source::Tool(t) => *label == "To Object" && t.picking == Some("to"),
                            _ => false,
                        };
                    let edge_editing = slot.is_none()
                        && *label == "Edge"
                        && matches!((&source, ws.edge_edit.as_ref()), (Source::Step(i), Some(e)) if e.step == *i);
                    // An opened circular pattern's Center, picked on the canvas by its tool.
                    let center_picking = matches!((&source, *label), (Source::Step(_), "Center"))
                        && matches!(&ws.tool, Tool::CircularPattern(t) if t.picking_center);
                    let editing = slot_editing
                        || edge_editing
                        || center_picking
                        || match cut_step {
                            Some(i) => ws.cut_edit.as_ref().is_some_and(|(s, _)| *s == i),
                            None if slot.is_some() => false,
                            None => matches!((&source, ws.profile_edit.as_ref()), (Source::Step(i), Some((s, ..))) if s == i),
                        };
                    let link = Rect::from_min_max(pos2(rx - 50.0, y + 8.0), pos2(rx, y + 28.0));
                    // Split Body's rows are only their chips (s29-027); a running tool's are always being picked, as the dot
                    // at their right says.
                    let editable = !matches!(source, Source::Split { .. } | Source::Feature(_) | Source::Options | Source::Thread(_));
                    // Rotate Around Axis's Axis row: its dot beats while clicks pick the axis, and a click on the row
                    // has them do so.
                    let rotate_axis = rotate_turned.filter(|_| *label == "Axis");
                    if let Some(turned) = rotate_axis {
                        if turned {
                            steady_dot(&p, pos2(rx - 6.0, y + 48.0));
                        } else {
                            beating_dot(ui, &p, pos2(rx - 6.0, y + 48.0));
                        }
                        if row_clicked(ui, n, Rect::from_min_max(pos2(lx, y), pos2(rx, y + 30.0)), pos2(rx - 6.0, y + 48.0)) {
                            rotate_row = Some(false);
                        }
                    } else if let Some(field) = mirror_field {
                        let dot = pos2(rx - 6.0, y + 48.0);
                        if field == Some(MirrorField::Items) {
                            steady_dot(&p, dot);
                        } else {
                            beating_dot(ui, &p, dot);
                        }
                        if row_clicked(ui, n, Rect::from_min_max(pos2(lx, y), pos2(rx, y + 30.0)), dot) {
                            mirror_row = Some(MirrorField::Plane);
                        }
                    } else if matches!(source, Source::Feature(_) | Source::Options | Source::Thread(_)) {
                        p.circle_filled(pos2(rx - 6.0, y + 48.0), 6.5, Tokens::accent().gamma_multiply(0.3));
                        p.circle_filled(pos2(rx - 6.0, y + 48.0), 2.8, Tokens::accent());
                    }
                    if extrude_picking {
                        // A halo that swells and fades around a steady core, 0.4 s a beat.
                        let s = (0.5 - 0.5 * (std::f64::consts::TAU * ui.input(|i| i.time) / 0.4).cos()) as f32;
                        p.circle_filled(pos2(rx - 6.0, y + 48.0), 5.5 + 2.0 * s, Tokens::accent().gamma_multiply(0.15 + 0.3 * s));
                        p.circle_filled(pos2(rx - 6.0, y + 48.0), 2.8, Tokens::accent());
                        ui.ctx().request_repaint();
                    }
                    let mut done_left = rx;
                    if editable {
                        let text = p.text(
                            pos2(rx, y + 18.0),
                            Align2::RIGHT_CENTER,
                            tr(if editing {
                                "Done"
                            } else if (slot.is_some() || matches!(source, Source::Tool(_))) && *count == 0 {
                                "Select..."
                            } else {
                                "Edit..."
                            }),
                            theme::body(12.5),
                            link_blue(),
                        );
                        done_left = text.left();
                    }
                    if editable && ui.interact(link, ui.scope_id().with(("profile-edit", n)), Sense::click()).clicked() {
                        match (&source, *label) {
                            _ if slot.is_some() => slot_click = slot,
                            (Source::Tool(_), "To Object") => tool_to = Some(true),
                            (Source::Step(i), "Profile") => profile_click = Some(*i),
                            (Source::Step(i), l) if is_target_row(l) => cut_click = Some(*i),
                            (_, l) if is_target_row(l) && matches!(ws.tool, Tool::CircularPattern(_) | Tool::Pattern(_)) => {
                                pick_hint = Some("The bodies are found when the pattern is made: open its step to pick them")
                            }
                            (_, "Subtract From") => pick_hint = Some("The cut goes into the body the profile rests on"),
                            (Source::Thread(_), _) => pick_hint = Some("Click cylindrical faces in the view to add or remove them"),
                            (Source::Step(_), "Faces to Thread") => {
                                pick_hint = Some("Pick the faces again: undo the thread and thread them anew")
                            }
                            (Source::Step(i), "Edge") => edge_click = Some(*i),
                            (Source::Step(_), "Center") => center_click = true,
                            (Source::Step(_), _) => pick_hint = Some("Pick the edges again: open the step's body and fillet them anew"),
                            (Source::Split { .. }, _) => {
                                pick_hint = Some("Click bodies, faces, planes or sketches in the view to change them")
                            }
                            _ => pick_hint = Some("Click edges in the view to add or remove them"),
                        }
                    }
                    // An Extrude's or Revolve's profiles, picked in the view while its dot beats.
                    let profile_row = slot.is_none() && matches!((&source, *label), (Source::Step(_), "Profile"));
                    if profile_row && editing {
                        beating_dot(ui, &p, pos2(rx - 6.0, y + 48.0));
                        if let Source::Step(i) = &source
                            && !takes_one_profile(ws, *i)
                        {
                            let at = pos2(done_left - 12.0, y + 18.0);
                            more_dots(&p, at);
                            let hit = Rect::from_center_size(at, vec2(18.0, 20.0));
                            if ui.interact(hit, ui.scope_id().with("profile-more"), Sense::click()).clicked() {
                                ws.card.clear_at = if ws.card.clear_at.is_some() { None } else { Some(at + vec2(-8.0, 10.0)) };
                                ws.popup_opened_at = ws.now;
                            }
                        }
                    }
                    let count = match (cut_step, editing) {
                        _ if slot_editing => ws.pick_edit.as_ref().map_or(*count, |e| e.count()),
                        _ if slot.is_some() => *count,
                        _ if edge_editing => ws.edge_edit.as_ref().map_or(*count, |e| e.edges.len()),
                        (Some(_), true) => ws.cut_edit.as_ref().map_or(*count, |(_, l)| l.len()),
                        (Some(i), false) => cut_list(ws, i).map_or(*count, |l| l.len()),
                        (None, _) => *count,
                    };
                    if count == 0 && profile_row {
                        p.text(
                            pos2(lx, y + 48.0),
                            Align2::LEFT_CENTER,
                            tr("Select sketch profiles..."),
                            theme::body(11.5),
                            Tokens::text_dim(),
                        );
                        y += h;
                        continue;
                    }
                    if count == 0 && (slot.is_some() || matches!(source, Source::Feature(_) | Source::Tool(_) | Source::Options)) {
                        p.text(pos2(lx, y + 48.0), Align2::LEFT_CENTER, tr(nothing_picked(label)), theme::body(11.5), Tokens::text_dim());
                        y += h;
                        continue;
                    }
                    // One chip for each pick while a few fit, else one for all of them. A fillet's edges and an extrude's
                    // profiles too, each with its own × (as observed).
                    let own = profile_row
                        || !editing && matches!((&source, *label), (Source::Step(_), "Edge" | "Profile") | (Source::Fillet(_), "Edge"));
                    // A circular pattern's bodies to work on, one chip each.
                    let targets =
                        !editing && cut_step.is_some_and(|i| ws.session.all_steps().get(i).is_some_and(|h| h.kind == "pattern_circular"));
                    let each = (slot.is_some() || matches!(source, Source::Feature(_) | Source::Options) || own || targets) && count <= 4;
                    let picking = slot_editing
                        || extrude_picking
                        || center_picking
                        || profile_row && editing
                        || matches!(source, Source::Feature(_) | Source::Options | Source::Thread(_));
                    let row_of = rows.iter().take(n).filter(|r| matches!(r, Row::Picks(..))).count();
                    let mut cx = lx;
                    for k in 0..if each { count } else { 1 } {
                        let m = if each { 1 } else { count };
                        let g = p.layout_no_wrap(
                            crate::i18n::tr_s(format!("{m} {noun}{}", if m == 1 { "" } else { "s" })),
                            theme::strong(10.5),
                            Tokens::text_strong(),
                        );
                        let chip = Rect::from_min_size(pos2(cx, y + 39.0), vec2(g.size().x + 27.0, 18.0));
                        cx = chip.right() + 4.0;
                        p.rect_filled(chip, radius(9), if picking { Tokens::accent() } else { theme::c(0x4a4848) });
                        p.galley(pos2(chip.left() + 6.0, chip.center().y - g.size().y / 2.0), g, Tokens::text_strong());
                        let xc = pos2(chip.right() - 9.0, chip.center().y);
                        p.circle_filled(xc, 5.0, Color32::from_white_alpha(170));
                        p.text(xc, Align2::CENTER_CENTER, "×", theme::strong(8.0), theme::c(0x4a4848));
                        // The chip itself picks again, as Edit... does (the × over it keeps its own click).
                        if extrude_row
                            && !extrude_picking
                            && ui.interact(chip, ui.scope_id().with(("chip-pick", n, k)), Sense::click()).clicked()
                        {
                            match &source {
                                Source::Step(_) => slot_click = slot,
                                Source::Tool(_) => tool_to = Some(true),
                                _ => {}
                            }
                        }
                        // The × lets go of what the chip counts: for a cut, the bodies, picked again with Edit...
                        let off = ui.interact(
                            Rect::from_center_size(xc, vec2(16.0, 16.0)),
                            ui.scope_id().with(("chip-clear", n, k)),
                            Sense::click(),
                        );
                        if off.clicked() {
                            let which = if each { k } else { usize::MAX };
                            match (cut_step, slot) {
                                (Some(i), _) if targets && each => target_off = Some((i, k)),
                                (Some(i), _) => cut_clear = Some(i),
                                (None, Some((i, slot))) => slot_drop = Some((i, slot, which)),
                                _ if rotate_axis.is_some() => rotate_off = Some(None),
                                _ if mirror_field.is_some() => mirror_off = Some(None),
                                _ if matches!(source, Source::Feature(_) | Source::Options) => drop_pick = Some((row_of, which)),
                                _ if matches!(source, Source::Tool(_)) && *label == "To Object" => tool_to = Some(false),
                                _ if own && (which != usize::MAX || *label == "Profile") => own_drop = Some((*label, which)),
                                _ => {}
                            }
                        }
                    }
                }
                Row::Chips(label, chips) => {
                    p.text(pos2(lx, y + 18.0), Align2::LEFT_CENTER, tr(label), theme::body(13.0), Tokens::text());
                    // A step's row: Edit... picks it again in the view, Done applies that.
                    let slot = match &source {
                        Source::Step(i) => ws
                            .session
                            .all_steps()
                            .get(*i)
                            .and_then(|h| step_picks::step_slots(h).iter().find(|s| s.label == *label))
                            .map(|s| (*i, *s)),
                        _ => None,
                    };
                    let on_canvas = matches!(&ws.tool, Tool::RotateAxis(t) if t.editing == Some(TurnField::Turned))
                        || mirror_edited == Some(MirrorField::Items);
                    let editing = on_canvas || slot.is_some_and(|(i, s)| ws.pick_edit.as_ref().is_some_and(|e| e.step == i && e.slot == s));
                    if slot.is_some() {
                        if on_canvas {
                            beating_dot(ui, &p, pos2(rx - 6.0, y + 48.0));
                        }
                        p.text(
                            pos2(rx, y + 18.0),
                            Align2::RIGHT_CENTER,
                            tr(if editing { "Done" } else { "Edit..." }),
                            theme::body(12.5),
                            link_blue(),
                        );
                        let link = Rect::from_min_max(pos2(rx - 50.0, y + 8.0), pos2(rx, y + 28.0));
                        if ui.interact(link, ui.scope_id().with(("chips-edit", n)), Sense::click()).clicked() {
                            slot_click = slot;
                        }
                    } else {
                        let dot = pos2(rx - 6.0, y + 48.0);
                        match rotate_turned.or(mirror_field.map(|f| f != Some(MirrorField::Plane))) {
                            Some(true) => beating_dot(ui, &p, dot),
                            Some(false) => steady_dot(&p, dot),
                            None => {}
                        }
                        if row_clicked(ui, n, Rect::from_min_max(pos2(lx, y), pos2(rx, y + 30.0)), dot) {
                            if mirror_field.is_some() {
                                mirror_row = Some(MirrorField::Items);
                            } else {
                                rotate_row = Some(true);
                            }
                        }
                    }
                    if chips.is_empty() {
                        p.text(pos2(lx, y + 48.0), Align2::LEFT_CENTER, tr(nothing_picked(label)), theme::body(11.5), Tokens::text_dim());
                    }
                    // A chip for each pick; its × lets go of that one.
                    let mut cx = lx;
                    for (k, pick) in chips.iter().enumerate() {
                        let text = ["1 face", "1 edge", "1 body"][step_picks::turned_kind(pick)];
                        let g = p.layout_no_wrap(tr(text).into(), theme::strong(10.5), Tokens::text_strong());
                        if k % CHIPS_A_LINE == 0 {
                            cx = lx;
                        }
                        let top = y + 39.0 + CHIP_LINE * (k / CHIPS_A_LINE) as f32;
                        let chip = Rect::from_min_size(pos2(cx, top), vec2(g.size().x + 27.0, 18.0));
                        cx = chip.right() + 4.0;
                        p.rect_filled(chip, radius(9), if slot.is_none() || editing { Tokens::accent() } else { theme::c(0x4a4848) });
                        p.galley(pos2(chip.left() + 6.0, chip.center().y - g.size().y / 2.0), g, Tokens::text_strong());
                        let xc = pos2(chip.right() - 9.0, chip.center().y);
                        p.circle_filled(xc, 5.0, Color32::from_white_alpha(170));
                        p.text(xc, Align2::CENTER_CENTER, "×", theme::strong(8.0), theme::c(0x4a4848));
                        let off = Rect::from_center_size(xc, vec2(16.0, 16.0));
                        if ui.interact(off, ui.scope_id().with(("chips-clear", n, k)), Sense::click()).clicked() {
                            match slot {
                                Some((i, s)) => turned_drop = Some((i, s, *pick)),
                                None if mirror_field.is_some() => mirror_off = Some(Some(*pick)),
                                None => rotate_off = Some(Some(*pick)),
                            }
                        }
                    }
                }
                Row::Segments(label, sub, icons_, lit, key, values) => {
                    let label_sub = if *key == "result" && !result_sub.is_empty() { result_sub.as_str() } else { sub };
                    p.text(pos2(lx, cy - 6.0), Align2::LEFT_CENTER, tr(label), theme::body(13.0), Tokens::text());
                    p.text(pos2(lx, cy + 8.0), Align2::LEFT_CENTER, tr(label_sub), theme::body(10.0), Tokens::text_dim());
                    let cell = 34.0;
                    let seg = Rect::from_min_max(pos2(rx - cell * icons_.len() as f32, cy - 11.0), pos2(rx, cy + 11.0));
                    p.rect_filled(seg, radius(6), seg_bg());
                    for (k, icon) in icons_.iter().enumerate() {
                        let c = Rect::from_min_size(pos2(seg.left() + cell * k as f32, seg.top()), vec2(cell, seg.height()));
                        if k == *lit {
                            p.rect_filled(c.shrink(2.0), radius(5), seg_on());
                        }
                        // An option the kernel in use can't do is ghosted and says why.
                        let lacking = super::toolbar::option_feature(key, values[k]).is_some_and(super::toolbar::core_lacks);
                        let ink = if lacking { Tokens::text_ghost() } else { Tokens::text_strong() };
                        icons::paint(&p, Rect::from_center_size(c.center(), vec2(15.0, 15.0)), *icon, ink);
                        let resp = ui.interact(c, ui.scope_id().with(("card-seg", *key, k)), Sense::click());
                        let resp = if lacking { resp.on_hover_text(super::toolbar::NEEDS_OCCT) } else { resp };
                        if resp.clicked() && k != *lit && !lacking {
                            change = Some((key, json!(values[k])));
                        }
                    }
                }
                Row::Switch(label, key, on) => {
                    p.text(pos2(lx, cy), Align2::LEFT_CENTER, tr(label), theme::body(13.0), Tokens::text());
                    let track = Rect::from_min_max(pos2(rx - 34.0, cy - 10.0), pos2(rx, cy + 10.0));
                    p.rect_filled(track, radius(10), if *on { Tokens::accent() } else { seg_bg() });
                    let knob = if *on { track.right() - 10.0 } else { track.left() + 10.0 };
                    p.circle_filled(pos2(knob, cy), 8.0, Color32::WHITE);
                    if ui.interact(track, ui.scope_id().with(("card-switch", *key)), Sense::click()).clicked() {
                        if matches!(
                            *key,
                            "keep" | "flip" | "periodic" | "ruled" | "keep_all" | "keep1" | "keep2" | "option" | "tangent_edges" | "copy"
                        ) {
                            change = Some((key, json!(!*on)));
                        } else {
                            pick_hint = Some("Y-shaped blends aren't built yet");
                        }
                    }
                }
                Row::Choice(label, key, _, _) | Row::List(label, key, ..) => {
                    let value: &str = match row {
                        Row::Choice(_, _, v, _) => v,
                        Row::List(_, _, v, _) => v.as_str(),
                        _ => "",
                    };
                    p.text(pos2(lx, cy), Align2::LEFT_CENTER, tr(label), theme::body(13.0), Tokens::text());
                    // As wide as its text ("Auto" short, "G1 - Tangent" long), the text 8 in from the left.
                    let text_w = p.layout_no_wrap(tr(value).to_string(), theme::body(12.0), Tokens::text_strong()).size().x;
                    let w = (text_w + 54.0).clamp(60.0, 170.0);
                    let pill = Rect::from_min_max(pos2(rx - w, cy - 10.0), pos2(rx, cy + 10.0));
                    p.rect_filled(pill, radius(5), pill_grey());
                    p.text(pos2(pill.left() + 8.0, cy), Align2::LEFT_CENTER, tr(value), theme::body(12.0), Tokens::text_strong());
                    let knob = Rect::from_center_size(pos2(pill.right() - 9.5, cy), vec2(14.0, 15.0));
                    p.rect_filled(knob, radius(4), Tokens::accent());
                    icons::paint(
                        &p,
                        Rect::from_center_size(knob.center() - vec2(0.0, 2.5), vec2(7.0, 7.0)),
                        Icon::ChevronUp,
                        Color32::WHITE,
                    );
                    icons::paint(
                        &p,
                        Rect::from_center_size(knob.center() + vec2(0.0, 2.5), vec2(7.0, 7.0)),
                        Icon::ChevronDown,
                        Color32::WHITE,
                    );
                    if ui.interact(pill, ui.scope_id().with(("card-choice", *key)), Sense::click()).clicked() {
                        open_popup = Some((key, pos2(pill.left(), pill.top() - 2.0)));
                        ws.card.list_scroll = -1.0;
                    }
                }
                Row::Number(label, key, kind, value, expr) => {
                    p.text(pos2(lx, cy), Align2::LEFT_CENTER, tr(label), theme::body(13.0), Tokens::text());
                    let field = Rect::from_min_max(pos2(rx - 132.0, cy - 10.0), pos2(rx, cy + 10.0));
                    p.rect_stroke(field, radius(5), Stroke::new(1.0, theme::c(0x4d4a4a)), StrokeKind::Inside);
                    let minus = Rect::from_min_size(field.min, vec2(20.0, field.height()));
                    let plus = Rect::from_min_max(pos2(field.right() - 20.0, field.top()), field.max);
                    p.vline(minus.right(), field.y_range(), Stroke::new(1.0, theme::c(0x4d4a4a)));
                    p.vline(plus.left(), field.y_range(), Stroke::new(1.0, theme::c(0x4d4a4a)));
                    p.text(minus.center(), Align2::CENTER_CENTER, "−", theme::body(13.0), Tokens::text());
                    p.text(plus.center(), Align2::CENTER_CENTER, "+", theme::body(13.0), Tokens::text());
                    let mid = Rect::from_min_max(pos2(minus.right(), field.top()), pos2(plus.left(), field.bottom()));
                    let step = match kind {
                        FieldKind::Length => units.scale(),
                        _ if *key == "curvature" || key.ends_with("_magnitude") => 0.1,
                        _ => 1.0,
                    };
                    if ui.interact(minus, ui.scope_id().with(("card-minus", *key)), Sense::click()).clicked() {
                        change = Some((key, json!(value - step)));
                    }
                    if ui.interact(plus, ui.scope_id().with(("card-plus", *key)), Sense::click()).clicked() {
                        change = Some((key, json!(value + step)));
                    }
                    let typing = matches!(&ws.card.editing, Some((k, ..)) if k == key);
                    if typing {
                        if let Some((_, text, focus)) = &mut ws.card.editing {
                            let id = ui.scope_id().with(("card-edit", *key));
                            let resp = ui.put(mid, egui::TextEdit::singleline(text).id(id).font(theme::body(12.0)).margin(vec2(2.0, 2.0)));
                            if *focus {
                                resp.request_focus();
                                *focus = false;
                            }
                            let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                            if esc {
                                ws.card.editing = None;
                            } else if enter || resp.lost_focus() {
                                // A History step opened on the canvas: Return here finishes the field only, not the
                                // step's tool (it would put the tool's old value back). A running tool's card still
                                // applies and finishes with one Return.
                                if enter && ws.tool.opened_step().is_some() {
                                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                                }
                                if let Some(v) = super::history::parse_value(*kind, text, units, &ws.session.doc.variables) {
                                    change = Some((key, v));
                                }
                                ws.card.editing = None;
                            }
                        }
                    } else {
                        // Dragging across the value scrubs it a step per 6 points; let go to apply. A click types.
                        let resp = ui.interact(mid, ui.scope_id().with(("card-value", *key)), Sense::click_and_drag());
                        if resp.drag_started() {
                            ws.card.scrub = Some((key, *value, 0.0));
                        }
                        let mut scrubbed = None;
                        if let Some((k, base, dx)) = &mut ws.card.scrub
                            && k == key
                        {
                            *dx += resp.drag_delta().x;
                            let v = *base + (*dx / 6.0).round() as f64 * step;
                            let v = if matches!(kind, FieldKind::Count) { v.max(1.0) } else { v };
                            scrubbed = Some(v);
                            if resp.drag_stopped() {
                                if (v - *base).abs() > 1e-12 {
                                    change = Some((key, json!(v)));
                                }
                                ws.card.scrub = None;
                            }
                        }
                        if resp.hovered() || scrubbed.is_some() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                        let (shown, color) = match (scrubbed, expr) {
                            (Some(v), _) => (show_value(*kind, v, units), Tokens::accent()),
                            (None, Some(e)) => (e.clone(), Tokens::icon_blue()),
                            (None, None) => (show_value(*kind, *value, units), Tokens::text_strong()),
                        };
                        p.text(mid.center(), Align2::CENTER_CENTER, &shown, theme::body(12.0), color);
                        if resp.clicked() {
                            ws.card.editing = Some((key, show_value(*kind, *value, units).trim_end_matches(" mm").to_string(), true));
                        }
                    }
                }
            }
            y += h;
        }
    });
    if let Some(text) = pick_hint {
        ws.toast(text);
    }
    if ws.card.more {
        let rows = [
            ("Show on Tool Start", None, ws.settings.card_on_tool_start),
            ("Show on History Edit", None, ws.settings.card_on_history_edit),
        ];
        let at = pos2(card.right() - 150.0, card.top() + 30.0);
        let (hit, rect) = super::popover::pull_down(ui, "step-card-more", at, 170.0, &rows);
        match hit {
            Some(0) => ws.settings.card_on_tool_start = !ws.settings.card_on_tool_start,
            Some(_) => {
                ws.settings.card_on_history_edit = !ws.settings.card_on_history_edit;
                ws.card.hidden = !ws.settings.card_on_history_edit;
            }
            None => {}
        }
        if hit.is_some()
            || ws.now - ws.popup_opened_at > 0.15
                && ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)))
        {
            ws.card.more = false;
        }
    }
    // The ⋯ beside a profile row's Done, while the picking lasts.
    if let Some((step, _)) = ws.profile_edit
        && let Some(at) = ws.card.clear_at
    {
        let (hit, rect) = super::popover::pull_down(ui, "step-card-clear", at, 90.0, &[("Clear All", None, false)]);
        if hit.is_some() {
            drop_profile(ws, step, usize::MAX);
        }
        if hit.is_some()
            || ws.now - ws.popup_opened_at > 0.15
                && ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)))
        {
            ws.card.clear_at = None;
        }
    } else {
        ws.card.clear_at = None;
    }
    if let Some((key, at)) = open_popup {
        ws.card.popup = if ws.card.popup == Some(key) { None } else { Some(key) };
        ws.popup_opened_at = ws.now;
        ws.card_popup_at = at;
    }
    if let Some(key) = ws.card.popup {
        let (current, options): (String, Vec<(String, String, bool)>) = rows
            .iter()
            .find_map(|r| match r {
                Row::Choice(_, k, v, o) if *k == key => {
                    Some(((*v).to_string(), o.iter().map(|(n, v, on)| ((*n).to_string(), (*v).to_string(), *on)).collect()))
                }
                Row::List(_, k, v, o) if *k == key => Some((v.clone(), o.iter().map(|(n, v)| (n.clone(), v.clone(), true)).collect())),
                _ => None,
            })
            .unwrap_or_default();
        let rows: Vec<(&str, Option<Icon>, bool)> = options
            .iter()
            .map(|(name, _, _)| (name.as_str(), None, name == &current || name.split(" (").next() == Some(current.as_str())))
            .collect();
        // A long list (a standard's sizes) shows 14 rows around the current one and scrolls.
        const SHOWN: usize = 14;
        let (hit, rect) = if rows.len() > SHOWN {
            if ws.card.list_scroll < 0.0 {
                let at = rows.iter().position(|r| r.2).unwrap_or(0);
                ws.card.list_scroll = at.saturating_sub(SHOWN / 2).min(rows.len() - SHOWN) as f32;
            }
            let top = ws.card_popup_at - vec2(0.0, 24.0 * SHOWN as f32 / 2.0);
            super::popover::pull_down_scrolled(ui, "step-card-popup", top, 120.0, &rows, SHOWN, &mut ws.card.list_scroll)
        } else {
            let top = ws.card_popup_at - vec2(0.0, 24.0 * options.len() as f32 / 2.0);
            super::popover::pull_down(ui, "step-card-popup", top, 120.0, &rows)
        };
        if let Some(k) = hit {
            ws.card.popup = None;
            if let Some((_, value, true)) = options.get(k) {
                change = Some((key, json!(value)));
            }
        } else if ws.now - ws.popup_opened_at > 0.15
            && ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q)))
        {
            ws.card.popup = None;
        }
    }
    if let Some(i) = profile_click {
        profile_edit(ws, i);
    }
    if let Some(i) = cut_click {
        if ws.cut_edit.as_ref().is_some_and(|(s, _)| *s == i) {
            cut_done(ws, i);
        } else {
            cut_begin(ws, i, false);
        }
    }
    if let Some(i) = edge_click {
        if ws.edge_edit.as_ref().is_some_and(|e| e.step == i) {
            edge_end(ws, true);
        } else {
            edge_begin(ws, i);
        }
    }
    if let Some(i) = cut_clear {
        cut_begin(ws, i, true);
    }
    if let Some((i, k)) = target_off {
        target_drop(ws, i, k);
    }
    if let Some((i, slot, k)) = slot_drop {
        if slot.label == "Axis" && rotate_open(ws, i) {
            rotate_step_axis_off(ws);
        } else if mirror_step_at(ws, i) {
            mirror_step_drop(ws, i, None);
        } else {
            step_picks::drop_one(ws, i, slot, k);
        }
    }
    if let Some((i, slot, pick)) = turned_drop {
        if mirror_step_at(ws, i) {
            mirror_step_drop(ws, i, Some(pick));
        } else {
            rotate_step_drop(ws, i, slot, pick);
        }
    }
    if let Some((label, k)) = own_drop {
        drop_own(ws, &source, label, k);
    }
    if let (Some(again), Tool::Extrude(t)) = (tool_to, &mut ws.tool) {
        t.picking = Some("to");
        if !again {
            t.to = None;
        }
    }
    if let Some((row, k)) = drop_pick {
        let drop = |list: &mut Vec<shapecraft_doc::Pick>| {
            if k == usize::MAX {
                list.clear();
            } else if k < list.len() {
                list.remove(k);
            }
        };
        let mut tool = std::mem::replace(&mut ws.tool, Tool::Idle);
        let drop_id = |list: &mut Vec<shapecraft_doc::ItemId>, at: usize| {
            if k == usize::MAX {
                list.truncate(at);
            } else if at + k < list.len() {
                list.remove(at + k);
            }
        };
        if let Tool::Boolean(t) = &mut tool {
            match (t.op, row) {
                ("subtract", 0) => drop_id(&mut t.targets, 0),
                ("subtract", _) => drop_id(&mut t.tools, 0),
                ("intersect", 0) if !t.targets.is_empty() => {
                    t.targets.remove(0);
                }
                ("intersect", _) => drop_id(&mut t.targets, 1),
                _ => drop_id(&mut t.targets, 0),
            }
            ws.session.selection = t.targets.iter().chain(&t.tools).map(|b| shapecraft_doc::Pick::Body { body: *b }).collect();
            ws.tool = tool;
            ws.preview = None;
            return;
        }
        if matches!(tool, Tool::CircularPattern(_)) {
            ws.tool = tool;
            circular_drop(ws, row, k);
            return;
        }
        if matches!(tool, Tool::Pattern(_)) {
            ws.tool = tool;
            linear_drop(ws, row, k);
            return;
        }
        match (&mut tool, row) {
            (Tool::Loft(t), 0) => drop(&mut t.profiles),
            (Tool::Loft(t), _) => drop(&mut t.guides),
            (Tool::Sweep(t), 1) => drop(&mut t.path),
            (Tool::Fill(t), 0) => drop(&mut t.profiles),
            (Tool::Fill(t), _) => drop(&mut t.guides),
            _ => {}
        }
        if let Tool::Fill(t) = &mut tool {
            t.refresh(&ws.session);
        }
        ws.session.selection = match &tool {
            Tool::Loft(t) => t.picks(),
            Tool::Sweep(t) => t.picks(),
            Tool::Fill(t) => t.picks(),
            _ => Vec::new(),
        };
        ws.tool = tool;
        ws.preview = None;
    }
    if let Some(kind) = rotate_off {
        rotate_drop(ws, kind);
    }
    if let Some(turned) = rotate_row {
        rotate_row_click(ws, turned);
    }
    if let Some(pick) = mirror_off {
        mirror_drop(ws, pick);
    }
    if let Some(field) = mirror_row {
        mirror_row_click(ws, field);
    }
    if center_click {
        toggle_center_picking(ws);
    }
    if let Some((i, slot)) = slot_click {
        if rotate_open(ws, i) {
            rotate_edit(ws, if slot.label == "Axis" { TurnField::Axis } else { TurnField::Turned });
        } else if mirror_step_at(ws, i) {
            mirror_edit(ws, i, if slot.label == "Mirror Plane" { MirrorField::Plane } else { MirrorField::Items });
        } else if ws.pick_edit.as_ref().is_some_and(|e| e.step == i && e.slot == slot) {
            step_picks::end(ws, true);
        } else if ws.pick_edit.is_none() {
            step_picks::begin(ws, i, slot, serde_json::Map::new());
        }
    }
    if let Some((key, value)) = change {
        apply(ws, source, key, value);
    }
}

/// The × on a running Pattern - Linear card's Bodies (row 0) or Faces (1) chip: that body or face lets go and the
/// other settings stay. The last one stays, as a click on it on the canvas keeps it.
fn linear_drop(ws: &mut Workspace, row: usize, k: usize) {
    let Tool::Pattern(t) = &ws.tool else { return };
    let mut picks: Vec<shapecraft_doc::Pick> = match (&t.faces, row) {
        (Some((body, faces)), 1) => faces.iter().map(|&face| shapecraft_doc::Pick::Face { body: *body, face }).collect(),
        (None, 0) => t.items.iter().map(|&body| shapecraft_doc::Pick::Body { body }).collect(),
        _ => return,
    };
    if picks.len() < 2 || k >= picks.len() {
        return;
    }
    picks.remove(k);
    let mut base = ws.session.fork();
    base.selection = picks;
    let Some(n) = super::tools::PatternTool::from_selection(&base) else { return };
    let n = super::tools::PatternTool { frame: t.frame, dirs: t.dirs, active: t.active, result: t.result, count_field: t.count_field, ..n };
    ws.session.selection = base.selection;
    ws.tool = Tool::Pattern(n);
    ws.preview = None;
}

/// The × on a running Pattern - Circular card's Bodies (row 0), Faces (1) or Axis (2) chip: that body or face, or
/// the axis, lets go and the other settings stay. The last body or face stays, as a click on it on the canvas keeps it.
fn circular_drop(ws: &mut Workspace, row: usize, k: usize) {
    let Tool::CircularPattern(t) = &ws.tool else { return };
    let mut t = t.clone();
    if row >= 2 {
        (t.about, t.turn) = (None, None);
        ws.tool = Tool::CircularPattern(t);
        ws.preview = None;
        return;
    }
    let mut picks: Vec<shapecraft_doc::Pick> = match (&t.faces, row) {
        (Some((body, faces)), 1) => faces.iter().map(|&face| shapecraft_doc::Pick::Face { body: *body, face }).collect(),
        (None, 0) => t.items.iter().map(|&body| shapecraft_doc::Pick::Body { body }).collect(),
        _ => return,
    };
    if picks.len() < 2 || k >= picks.len() {
        return;
    }
    picks.remove(k);
    // An opened step's tool works on the model as it was before the step.
    let mut base = ws.session.fork();
    if let Some((i, _)) = t.step {
        let Some(doc) = ws.session.model_before_rebuilt(i) else { return };
        base.doc = doc;
    }
    base.selection = picks.clone();
    let Some(n) = super::tools::CircularPatternTool::from_selection(&base) else { return };
    let mut n = super::tools::CircularPatternTool {
        count: t.count,
        angle: t.angle,
        uniform: t.uniform,
        spacing: t.spacing,
        result: t.result,
        count_field: t.count_field,
        step: t.step,
        ..n
    };
    if let Some(a) = t.about {
        n.set_about(&base, a);
    }
    if t.step.is_none() {
        ws.session.selection = picks;
    }
    ws.tool = Tool::CircularPattern(n);
    ws.preview = None;
}

/// A halo that swells and fades around a steady core at `at`, 0.4 s a beat: the row being picked.
fn beating_dot(ui: &Ui, p: &egui::Painter, at: egui::Pos2) {
    let s = (0.5 - 0.5 * (std::f64::consts::TAU * ui.input(|i| i.time) / 0.4).cos()) as f32;
    p.circle_filled(at, 5.5 + 2.0 * s, Tokens::accent().gamma_multiply(0.15 + 0.3 * s));
    p.circle_filled(at, 2.8, Tokens::accent());
    ui.ctx().request_repaint();
}

/// A ⋯ in its circle: it opens a menu.
fn more_dots(p: &egui::Painter, at: egui::Pos2) {
    p.circle_stroke(at, 6.0, Stroke::new(1.2, link_blue()));
    for dx in [-2.6, 0.0, 2.6] {
        p.circle_filled(at + vec2(dx, 0.0), 0.9, link_blue());
    }
}

/// The dot of a pick row on a running card that clicks are not picking for.
fn steady_dot(p: &egui::Painter, at: egui::Pos2) {
    p.circle_filled(at, 6.5, Tokens::accent().gamma_multiply(0.3));
    p.circle_filled(at, 2.8, Tokens::accent());
}

/// Whether row `n`'s label strip or its dot at `dot` was clicked.
fn row_clicked(ui: &Ui, n: usize, strip: Rect, dot: egui::Pos2) -> bool {
    let label = ui.interact(strip, ui.scope_id().with(("row-pick", n)), Sense::click());
    let dot = ui.interact(Rect::from_center_size(dot, vec2(16.0, 16.0)), ui.scope_id().with(("row-dot", n)), Sense::click());
    label.clicked() || dot.clicked()
}

/// The × on a running Rotate Around Axis card's chips: a To Rotate chip (`Some`) lets go of its pick, the Axis chip
/// (`None`) of the axis. A turn already applied stays as its own step, and what turns is read again where it went.
fn rotate_drop(ws: &mut Workspace, pick: Option<Pick>) {
    if let Some(p) = pick {
        ws.let_go_turned(p);
        return;
    }
    let live = ws.is_live();
    let Tool::RotateAxis(t) = &mut ws.tool else { return };
    if live && !t.take_selection(&ws.session) {
        t.let_go_bodies();
    }
    t.let_go_axis();
    ws.session.selection = t.selection();
    ws.live_step = None;
    ws.predicted = false;
    ws.preview = None;
}

/// The × on a running Mirror card's chips lets go of that pick, or of the plane (`None`), as its badge does.
fn mirror_drop(ws: &mut Workspace, pick: Option<Pick>) {
    let Tool::BodyMirror(t) = &ws.tool else { return };
    let mut t = t.clone();
    t.let_go(pick);
    ws.set_mirror(t);
}

/// A click on a running Mirror card's row has canvas clicks pick for that one only, or for either again when they
/// already do.
fn mirror_row_click(ws: &mut Workspace, field: MirrorField) {
    if let Tool::BodyMirror(t) = &mut ws.tool {
        t.field = (t.field != Some(field)).then_some(field);
    }
}

/// Whether step `i` mirrors bodies and faces.
pub(super) fn mirror_step_at(ws: &Workspace, i: usize) -> bool {
    ws.session.all_steps().get(i).is_some_and(step_picks::mirrors_bodies)
}

/// Whether nothing may change the project now: the History is being rebuilt or a file imported.
fn is_busy(ws: &Workspace) -> bool {
    ws.working.is_some() || ws.importing.is_some()
}

/// Edit... on a field of an opened Mirror step: the model rolls back to before the step and clicks pick for that field.
/// The other field being edited ends as its Done does first; on the one being edited, that is all.
pub(super) fn mirror_edit(ws: &mut Workspace, step: usize, field: MirrorField) {
    if let Tool::BodyMirror(t) = &ws.tool
        && t.edit.is_some()
    {
        let then = (t.field != Some(field)).then_some(field);
        mirror_done(ws, then);
    } else {
        mirror_open(ws, step, MirrorOpen { field, tool: None, off: None });
    }
}

/// Ends the editing of a Mirror step's field, its card staying open: with `apply` the step takes what is picked (it goes
/// on when that can't be mirrored), else it stays as it was.
pub(super) fn mirror_edit_end(ws: &mut Workspace, apply: bool) {
    if apply {
        mirror_done(ws, None);
    } else if !is_busy(ws) {
        mirror_roll_forward(ws);
    }
}

/// Every frame: goes on with what waited for the History, and takes the rollback back once the card is closed, another
/// step's is opened or another tool is up.
fn mirror_tend(ws: &mut Workspace) {
    mirror_go_on(ws);
    if is_busy(ws) || ws.card.mirror_at.is_none() {
        return;
    }
    // An earlier sketch was opened: the rollback is taken back once it's left.
    if ws.session.active_sketch.is_some() {
        mirror_put_away(ws);
        return;
    }
    if !mirror_is_open(ws) {
        mirror_roll_forward(ws);
    }
}

/// Whether a field is being edited as it should: its tool up, its step's card open, the model the one from before the
/// step. Only then may a rollback stay.
fn mirror_is_open(ws: &mut Workspace) -> bool {
    mirror_follow(ws).is_some_and(|at| ws.history.open == Some(at.step)) && ws.edits_mirror_step()
}

/// The rollback for the field being edited, wherever its step is by now. None: the step is gone from there, or the
/// breakpoint was moved.
fn mirror_follow(ws: &mut Workspace) -> Option<step_picks::RolledBack> {
    let mut at = ws.card.mirror_at.take()?;
    let followed = at.follow(ws);
    if followed == step_picks::Followed::Released {
        // The breakpoint stays where it was put.
        ws.history.open = None;
        return None;
    }
    ws.card.mirror_at = Some(at.clone());
    (followed == step_picks::Followed::Holds).then_some(at)
}

/// The tool goes; what it takes to open the field again as it is.
fn mirror_put_away(ws: &mut Workspace) -> Option<MirrorOpen> {
    let Tool::BodyMirror(t) = &ws.tool else { return None };
    t.edit.as_ref()?;
    let open = t.field.map(|field| MirrorOpen { field, tool: Some(t.clone()), off: None });
    ws.tool = Tool::Idle;
    ws.preview = None;
    open
}

/// The model as it was before a field's editing. A breakpoint moved meanwhile stays where it was put.
fn mirror_roll_forward(ws: &mut Workspace) {
    let open = mirror_put_away(ws);
    mirror_follow(ws);
    let Some(at) = ws.card.mirror_at.take() else { return };
    at.restore(ws);
    // The picks going is no change of selection to undo.
    ws.sel_seen = (ws.session.selection.clone(), ws.session.active_sketch, ws.session.revision);
    if ws.working.is_some() || at.holds(ws) {
        ws.card.mirror_next = Some(MirrorNext::Restore(at, open));
    }
}

fn mirror_open(ws: &mut Workspace, step: usize, open: MirrorOpen) {
    // What a rollback not taken back still waits for goes first ([`mirror_go_on`]): the steps aren't where they were.
    if is_busy(ws) || ws.card.mirror_next.is_some() {
        return;
    }
    if let Some(rolling) = step_picks::RollingBack::start(ws, step) {
        ws.card.mirror_next = Some(MirrorNext::Open(rolling, open));
        mirror_go_on(ws);
    }
}

/// A field's Done, `then` editing the other one. What can't be mirrored stays in the field, and says why.
fn mirror_done(ws: &mut Workspace, then: Option<MirrorField>) {
    if is_busy(ws) {
        return;
    }
    let Tool::BodyMirror(t) = &ws.tool else { return };
    let (Some(was), Some(field)) = (&t.edit, t.field) else { return };
    let Some((id, params)) = t.request() else {
        say_once(ws, "Pick at least one".into());
        return;
    };
    let (changes, tool) = (t.changes(was), t.clone());
    if !changes.is_empty()
        && let Err(e) = ws.session.preview(id, &params)
    {
        let why = e.to_string();
        if let Tool::BodyMirror(t) = &mut ws.tool {
            t.refused = Some(why.clone());
        }
        say_once(ws, why);
        return;
    }
    let holds = mirror_follow(ws);
    mirror_roll_forward(ws);
    let Some(at) = holds else { return };
    if changes.is_empty() {
        if let Some(field) = then {
            mirror_open(ws, at.orig, MirrorOpen { field, tool: None, off: None });
        }
        return;
    }
    ws.card.mirror_next = Some(MirrorNext::Write { at, changes, refused: MirrorOpen { field, tool: Some(tool), off: None }, then });
    mirror_go_on(ws);
}

/// A message, in place of the same one still up.
fn say_once(ws: &mut Workspace, text: String) {
    ws.toasts.retain(|t| t.text != text);
    ws.toast(text);
}

/// Goes on with a Mirror step's editing as far as the History is rebuilt.
fn mirror_go_on(ws: &mut Workspace) {
    while !is_busy(ws)
        && let Some(next) = ws.card.mirror_next.take()
    {
        match next {
            MirrorNext::Open(rolling, open) => {
                if let Some(at) = rolling.landed(ws) {
                    mirror_put(ws, at, open);
                }
            }
            MirrorNext::Write { at, refused, .. } if at.holds(ws) => mirror_not_restored(ws, at, Some(refused)),
            MirrorNext::Restore(at, open) if at.holds(ws) => mirror_not_restored(ws, at, open),
            MirrorNext::Restore(..) => {}
            MirrorNext::Write { at, changes, refused, then } => mirror_write(ws, at.orig, changes, Some(refused), then),
            MirrorNext::Written(w) => mirror_written(ws, w),
        }
    }
}

/// Taking a rollback back was canceled or failed: the field opens again. Where it can't (its card closed, its step gone
/// from there, another tool up) the breakpoint stays instead, for the user to move. Either way [`mirror_tend`] finds
/// nothing to take back, so it isn't tried again by itself.
fn mirror_not_restored(ws: &mut Workspace, at: step_picks::RolledBack, open: Option<MirrorOpen>) {
    at.not_restored(ws);
    if let Some(open) = open {
        mirror_put(ws, at, open);
        if mirror_is_open(ws) {
            return;
        }
        if mirror_put_away(ws).is_some() {
            ws.session.selection.clear();
        }
        ws.card.mirror_at = None;
    }
    if let Some(h) = ws.session.doc.future.iter().skip(1).find(|h| !h.quiet) {
        let text = format!("The breakpoint was left before {}; drag it down to see the later steps", h.label);
        say_once(ws, text);
    }
}

/// Puts the tool up for a field of the step the model was rolled back for.
fn mirror_put(ws: &mut Workspace, at: step_picks::RolledBack, open: MirrorOpen) {
    let step = at.step;
    ws.card.mirror_at = Some(at);
    let all = ws.session.all_steps();
    // Something else began while it rolled back: the next frame takes it back.
    let Some(e) = all.get(step).and_then(|h| h.entries.first()).filter(|_| matches!(ws.tool, Tool::Idle)) else { return };
    let mut t = open.tool.unwrap_or_else(|| BodyMirrorTool::from_step(&ws.session, &e.params, &e.selection));
    if let Some(pick) = open.off {
        t.let_go(pick);
    }
    t.field = Some(open.field);
    t.revision = ws.session.content_revision;
    ws.session.selection = t.selected();
    ws.preview = None;
    ws.predicted = false;
    ws.options_menu = None;
    ws.tool = Tool::BodyMirror(t);
}

/// Changes a Mirror step. A change it can't take, or a later step can't do with, leaves everything as it was and opens
/// `refused`; else `then` opens.
fn mirror_write(ws: &mut Workspace, step: usize, changes: Map<String, Value>, refused: Option<MirrorOpen>, then: Option<MirrorField>) {
    if is_busy(ws) || ws.card.mirror_next.is_some() {
        return;
    }
    let failing = ws.session.all_steps().iter().map(|h| h.error.is_some()).collect();
    let revision = ws.session.revision;
    let _ = ws.run("edit_step", json!({ "step": step, "params": changes }));
    ws.card.mirror_next = Some(MirrorNext::Written(MirrorWritten { step, changes, revision, failing, refused, then }));
    mirror_go_on(ws);
}

fn mirror_written(ws: &mut Workspace, w: MirrorWritten) {
    let all = ws.session.all_steps();
    let params = all.get(w.step).and_then(|h| h.entries.first()).map(|e| &e.params);
    let is_in = |(k, v): (&String, &Value)| params.is_some_and(|p| p.get(k).unwrap_or(&Value::Null) == v);
    let mut taken = ws.session.revision != w.revision || w.changes.iter().all(is_in);
    // A later step that worked until now and doesn't with the change.
    let broken = all.iter().zip(&w.failing).skip(w.step + 1).find(|(h, failed)| h.error.is_some() && !**failed);
    if let Some((h, _)) = broken.filter(|_| taken) {
        ws.session.take_back_last_step();
        say_once(ws, format!("{} would fail: {}", h.label, h.error.as_deref().unwrap_or_default()));
        taken = false;
    }
    let next = if taken { w.then.map(|field| MirrorOpen { field, tool: None, off: None }) } else { w.refused };
    if let Some(open) = next {
        mirror_open(ws, w.step, open);
    }
}

/// The × on a chip of a Mirror step's card: the step goes on without that pick. The plane's (`None`), the last one's and
/// one the step can't do without open the field with it gone.
fn mirror_step_drop(ws: &mut Workspace, step: usize, pick: Option<Pick>) {
    if ws.edits_mirror_step() {
        mirror_drop(ws, pick);
        return;
    }
    let field = if pick.is_some() { MirrorField::Items } else { MirrorField::Plane };
    let open = MirrorOpen { field, tool: None, off: Some(pick) };
    let all = ws.session.all_steps();
    let Some(e) = all.get(step).and_then(|h| h.entries.first()) else { return };
    let mut left = step_picks::turned(&e.params, &e.selection);
    left.retain(|p| Some(*p) != pick);
    if pick.is_none() || left.is_empty() {
        mirror_open(ws, step, open);
    } else {
        mirror_write(ws, step, BodyMirrorTool::pick_params(&left), Some(open), None);
    }
}

/// Keep Original on a Mirror step's card: at once, or with its Done while a field is edited.
fn mirror_step_keep(ws: &mut Workspace, step: usize, keep: bool) {
    if let Tool::BodyMirror(t) = &ws.tool
        && t.edit.is_some()
    {
        let t = BodyMirrorTool { keep, ..t.clone() };
        ws.set_mirror(t);
    } else {
        mirror_write(ws, step, Map::from_iter([("copy".into(), json!(keep))]), None, None);
    }
}

/// Whether step `i` is a Rotate Around Axis one with its tool up on the canvas.
fn rotate_open(ws: &Workspace, i: usize) -> bool {
    matches!(&ws.tool, Tool::RotateAxis(t) if t.step.is_some_and(|(s, _)| s == i))
}

/// Edit... on a field of an opened Rotate Around Axis step: canvas clicks pick for it, the tool staying up; on the one
/// being edited (its Done), that ends.
pub(super) fn rotate_edit(ws: &mut Workspace, field: TurnField) {
    let Tool::RotateAxis(t) = &ws.tool else { return };
    if t.step.is_none() {
        return;
    }
    let was = t.editing;
    if was.is_some() {
        rotate_edit_end(ws);
    }
    if was != Some(field)
        && let Tool::RotateAxis(t) = &mut ws.tool
    {
        t.editing = Some(field);
        ws.session.selection.clear();
    }
}

/// The editing of an opened Rotate Around Axis step's field ends, the step staying open. With nothing picked for it, the
/// step's own picks come back; so they do when it can't turn those picked.
pub(super) fn rotate_edit_end(ws: &mut Workspace) {
    ws.card.rotate_wait = None;
    let Tool::RotateAxis(t) = &mut ws.tool else { return };
    t.editing = None;
    if (!t.has_picks() || t.axis.is_none() || ws.card.rotate_asked.is_some())
        && let Some((i, _)) = t.step
    {
        rotate_refresh(ws, i);
    }
}

/// The × on a To Rotate chip of a Rotate Around Axis step's card: the step goes on without that pick. The last one gone,
/// what turns is picked again.
pub(super) fn rotate_step_drop(ws: &mut Workspace, i: usize, slot: Slot, pick: Pick) {
    if rotate_open(ws, i) {
        let (Some(before), Tool::RotateAxis(t)) = (ws.card.rotate_before.as_ref(), &mut ws.tool) else { return };
        t.picks.retain(|(p, _)| *p != pick);
        t.measure(before);
        if !t.has_picks() {
            t.editing = Some(TurnField::Turned);
            ws.session.selection.clear();
        }
        ws.card.rotate_wait = None;
        ws.preview = None;
        return;
    }
    let list = match ws.pick_edit.as_ref().filter(|ed| ed.step == i && ed.slot == slot) {
        Some(ed) => ed.picks.clone(),
        None => ws.session.all_steps().get(i).map(|h| step_picks::picks(h, &slot)).unwrap_or_default(),
    };
    if let Some(k) = list.iter().position(|p| *p == pick) {
        step_picks::drop_one(ws, i, slot, k);
    }
}

/// The × on the Axis chip of an opened Rotate Around Axis step: its axis lets go and another is picked. The step stays as
/// it is until then.
fn rotate_step_axis_off(ws: &mut Workspace) {
    let Tool::RotateAxis(t) = &mut ws.tool else { return };
    t.let_go_axis();
    t.editing = Some(TurnField::Axis);
    ws.session.selection.clear();
    ws.card.rotate_wait = None;
    ws.preview = None;
}

/// A click on a running Rotate Around Axis card's To Rotate row (`turned`) has canvas clicks pick what turns only,
/// or stops that when they already do; one on its Axis row stops it.
fn rotate_row_click(ws: &mut Workspace, turned: bool) {
    if let Tool::RotateAxis(t) = &mut ws.tool {
        t.picking_turned = turned && !t.picking_turned;
    }
}

fn apply(ws: &mut Workspace, source: Source, key: &'static str, value: Value) {
    // An Extrude step's Extent or Start changed while its target is being picked: the pick ends unapplied, the
    // change goes on.
    if let Source::Step(i) = source
        && matches!(key, "extent" | "start")
        && ws.session.all_steps().get(i).is_some_and(|h| h.kind == "extrude")
        && let Some(orig) = ws.pick_edit.as_ref().filter(|ed| ed.step == i).map(|ed| ed.orig)
    {
        step_picks::end(ws, false);
        apply(ws, Source::Step(orig), key, value);
        return;
    }
    if let Source::Step(i) = source
        && key == "copy"
        && mirror_step_at(ws, i)
    {
        mirror_step_keep(ws, i, value.as_bool() == Some(true));
        return;
    }
    match source {
        Source::Primitive(t) => {
            let mut t = *t;
            let v = value.as_f64().filter(|v| v.is_finite());
            match (key, v) {
                ("length", Some(v)) => t.length = v.abs().max(0.01),
                ("width", Some(v)) => t.width = v.abs().max(0.01),
                ("height", Some(v)) if v.abs() > 1e-9 => t.height = v,
                ("diameter", Some(v)) => t.diameter = v.abs().max(0.01),
                ("top", Some(v)) => t.top = v.max(0.0),
                ("result", _) => {
                    t.result = PRIMITIVE_RESULTS.iter().find(|r| Some(r.1) == value.as_str()).map_or("new", |r| r.1);
                }
                _ => return,
            }
            ws.preview = None;
            if let Some((id, params)) = t.request()
                && ws.run_live(id, params.clone(), false)
            {
                t.applied = Some(params);
                ws.tool = Tool::Primitive(t);
            }
        }
        Source::Options => {
            let on = value.as_bool() == Some(true);
            if let Tool::Pattern(t) = &mut ws.tool {
                match (dir_key(key), value.as_str(), value.as_f64()) {
                    // As the Distance Type pill does: the distance shown stays, what it spans changes.
                    (("distance_type", Some(k)), Some(v), _) => {
                        t.dirs[k].total = v == "total";
                        ws.pattern_total = v == "total";
                    }
                    (("distance", Some(k)), _, Some(v)) if v.is_finite() => t.dirs[k].distance = v,
                    (("count", Some(k)), _, Some(v)) => {
                        if let Err(why) = super::tools::pattern_dir_count(v).and_then(|n| t.set_count(k, n)) {
                            ws.toast(why);
                        }
                    }
                    (("result", None), Some(v), _) => {
                        if let Some(r) = RESULTS.iter().find(|r| **r == v) {
                            t.result = r;
                        }
                    }
                    _ => {}
                }
                ws.preview = None;
            } else if matches!(ws.tool, Tool::CircularPattern(_)) {
                let pick = |ws: &mut Workspace, badge, i| ws.badge_pick(badge, i);
                match (key, value.as_str(), value.as_f64()) {
                    ("spacing", Some(v), _) => pick(ws, super::badges::Badge::Definition, usize::from(v == "spacing")),
                    ("orientation", Some(v), _) => pick(ws, super::badges::Badge::Orientation, usize::from(v == "rotated")),
                    ("result", Some(v), _) => {
                        if let (Some(r), Tool::CircularPattern(t)) = (RESULTS.iter().find(|r| **r == v), &mut ws.tool) {
                            t.result = r;
                        }
                    }
                    ("angle", _, Some(v)) if v.is_finite() => {
                        if let Tool::CircularPattern(t) = &mut ws.tool {
                            t.angle = v;
                        }
                    }
                    ("count", _, Some(v)) => {
                        if let (Ok(n), Tool::CircularPattern(t)) = (super::tools::pattern_count(v), &mut ws.tool) {
                            t.count = n;
                        }
                    }
                    _ => {}
                }
                ws.preview = None;
            } else if let Tool::Boolean(t) = &mut ws.tool {
                t.keep = match key {
                    "keep_all" if on => 3,
                    "keep_all" => 0,
                    "keep1" => (t.keep & !1) | u8::from(on),
                    "keep2" => (t.keep & !2) | if on { 2 } else { 0 },
                    _ => t.keep,
                };
                ws.preview = None;
            } else if let Tool::RotateAxis(t) = &mut ws.tool {
                match (key, value.as_f64()) {
                    // As an angle typed on the canvas: the turn applies at once, live, and stays up for more.
                    ("angle", Some(v)) if v.is_finite() => {
                        t.angle = v;
                        ws.numeric = None;
                        ws.commit_tool();
                    }
                    // As the Copy pill.
                    ("copy", _) => {
                        t.copy = on;
                        ws.copy_note(on);
                        if ws.is_live() {
                            ws.commit_tool();
                        }
                    }
                    _ => {}
                }
            } else if key == "option"
                && options_card(ws).is_some_and(|(_, rows)| rows.iter().any(|r| matches!(r, Row::Switch(_, "option", now) if *now != on)))
            {
                ws.ui_action(super::toolbar::UiAction::ToolOption);
            }
        }
        Source::Feature(_) => {
            let result = RESULTS.iter().find(|r| Some(**r) == value.as_str()).copied().unwrap_or("new");
            match &mut ws.tool {
                Tool::Loft(t) if key == "result" => t.result = result,
                Tool::Sweep(t) if key == "result" => t.result = result,
                Tool::Fill(t) if key == "result" => t.result = result,
                // Periodic and Ruled leave no room for each other, nor for tangents.
                Tool::Loft(t) => {
                    let on = value.as_bool() == Some(true);
                    if on && key == "ruled" {
                        t.set.clear();
                    } else if on && key == "periodic" {
                        t.set.retain(|k, _| !matches!(k.as_str(), "ruled" | "start_continuity" | "end_continuity"));
                    } else if key.ends_with("_continuity") && value.as_str() != Some("none") {
                        t.set.retain(|k, _| !matches!(k.as_str(), "ruled" | "periodic"));
                    }
                    t.set.insert(key.into(), value);
                }
                Tool::Sweep(t) => {
                    t.set.insert(key.into(), value);
                }
                _ => {}
            }
            ws.preview = None;
        }
        Source::Shell(t) => {
            let mut t = *t;
            match key {
                "corners" => {
                    t.round = value.as_str() == Some("round");
                    ws.variants.insert("Shell Corner Type".into(), usize::from(t.round));
                }
                "thickness" => t.thickness = value.as_f64().unwrap_or(t.thickness).max(0.0),
                _ => return,
            }
            ws.preview = None;
            let (id, params) = t.request(t.thickness);
            ws.tool = Tool::Shell(t.clone());
            if t.thickness > 1e-9 {
                let _ = ws.run_live(id, params, false);
            }
        }
        Source::Split { keep, .. } => {
            if key == "keep" && value.as_bool() != Some(keep) {
                ws.ui_action(super::toolbar::UiAction::ToolOption);
            }
        }
        Source::Fillet(t) => {
            let mut t = *t;
            match key {
                "mode" => {
                    t.chordal = value.as_str() == Some("chordal");
                    ws.variants.insert("Fillet Size Type".into(), usize::from(t.chordal));
                }
                "corner" => {
                    t.setback = value.as_str() == Some("setback");
                    ws.variants.insert("Fillet Corner".into(), usize::from(t.setback));
                }
                "continuity" => {
                    t.g2 = value.as_str() == Some("g2");
                    ws.variants.insert("Fillet Continuity".into(), usize::from(t.g2));
                }
                "radius" => t.radius = value.as_f64().unwrap_or(t.radius).max(0.0),
                "type" => {
                    let two = value.as_str() == Some("two");
                    t.two = if two { t.two.clone().or_else(|| t.two_distance(t.radius)) } else { None };
                }
                "distance2" => {
                    if let (Some(d), Some(v)) = (t.two.as_mut(), value.as_f64()) {
                        d.d2 = v.max(0.0);
                    }
                }
                "curvature" => t.curvature = value.as_f64().unwrap_or(t.curvature).clamp(-1.0, 1.0),
                "tangent_edges" => t.tangent = value.as_bool().unwrap_or(t.tangent),
                _ => return,
            }
            ws.preview = None;
            ws.tool = Tool::Fillet(t.clone());
            if t.radius > 1e-9 {
                ws.apply_fillet(&t);
            }
        }
        Source::Thread(t) => {
            let mut t = *t;
            match key {
                "extent" => t.custom = value.as_str() == Some("custom"),
                "length" => t.length = value.as_f64().unwrap_or(t.length).clamp(0.01, (t.face.hi - t.face.lo).max(0.01)),
                "flip" => t.flip = value.as_bool().unwrap_or(!t.flip),
                "standard" => {
                    if let Some(st) = value.as_str().and_then(Standard::from_key) {
                        t.set_standard(st);
                        ws.variants.insert("Thread Standard".into(), Standard::ALL.iter().position(|s| *s == st).unwrap_or(0));
                    }
                }
                "size" => t.set_size(value.as_str().unwrap_or_default()),
                "pitch" => t.pitch = value.as_str().and_then(|v| v.parse().ok()).unwrap_or(t.pitch),
                "hand" => t.left = value.as_str() == Some("left"),
                "manufacturing" => {
                    t.machining = value.as_str() == Some("machining");
                    t.class = None;
                    // The 90° profiles are for printing: machining starts on the standard they're sized like.
                    if t.machining && t.standard.custom() {
                        t.set_standard(if t.standard == Standard::Custom90In { Standard::Ansi } else { Standard::Iso });
                    }
                }
                "class" => t.class = value.as_str().map(str::to_string),
                "fit" | "clearance" => {
                    let c = value.as_f64().or_else(|| value.as_str().and_then(|v| v.parse().ok())).unwrap_or(t.clearance);
                    t.clearance = (c.max(0.0) * 1000.0).round() / 1000.0;
                    ws.variants.insert("Thread Clearance".into(), (t.clearance * 1000.0).round() as usize);
                }
                _ => return,
            }
            ws.apply_thread(t);
        }
        Source::Tool(t) => {
            let mut t = *t;
            let draft = t.draft;
            match key {
                "sides" => {
                    t.symmetric = value.as_str() == Some("symmetric");
                    t.two = (value.as_str() == Some("two")).then(|| t.two.unwrap_or_else(|| t.distance.abs().max(1.0)));
                }
                "distance2" => t.two = value.as_f64().map(|d| d.abs().clamp(0.01, 1e6)).or(t.two),
                "extent" => {
                    t.through_all = value.as_str() == Some("through_all");
                    // To Object waits for the face or plane to be clicked.
                    t.picking = (value.as_str() == Some("to_object")).then_some("to");
                    t.to = None;
                }
                "start" => {
                    t.start_offset = (value.as_str() == Some("offset")).then_some(t.start_offset.unwrap_or(0.0));
                    t.start_plane = None;
                    if value.as_str() == Some("plane") {
                        t.picking = Some("start");
                    }
                }
                "start_offset" => t.start_offset = value.as_f64(),
                "result" => t.result = RESULTS.iter().find(|r| Some(**r) == value.as_str()).copied().unwrap_or("auto"),
                "distance" => t.distance = value.as_f64().unwrap_or(t.distance),
                "draft" => t.draft = value.as_f64().unwrap_or(t.draft).clamp(-DRAFT_MAX, DRAFT_MAX),
                _ => {}
            }
            if t.through_all && t.distance.abs() < 1e-9 {
                t.distance = -1.0;
            }
            t.through_len = if t.through_all { t.reach_through(&ws.session) } else { None };
            ws.tool = Tool::Extrude(t.clone());
            if t.distance.abs() > 1e-9
                && t.picking.is_none()
                && !ws.apply_extrude(&t)
                && key == "draft"
                && let Tool::Extrude(t) = &mut ws.tool
            {
                // The part stayed at the last draft that worked, and so does the handle.
                t.draft = draft;
            }
        }
        // To Object and From Plane wait for what to be picked, then set both.
        Source::Step(i) if matches!(value.as_str(), Some("to_object" | "plane")) => {
            let want = if value.as_str() == Some("plane") { "start_plane" } else { "to" };
            let mut extra = serde_json::Map::new();
            if want == "to" {
                extra.insert("extent".into(), value);
            } else {
                // From Plane takes the place of an Offset start.
                extra.insert("start_offset".into(), Value::Null);
            }
            if let Some(slot) = step_picks::slots("extrude").iter().find(|s| s.key == want) {
                step_picks::begin(ws, i, *slot, extra);
            }
        }
        Source::Step(i) if ws.session.all_steps().get(i).is_some_and(|s| s.kind == "thread") => {
            let Some(t) = step_thread(ws, i) else { return };
            let mut params = serde_json::Map::new();
            match key {
                "standard" => {
                    if let Some(st) = value.as_str().and_then(Standard::from_key) {
                        let major = t.standard.size(&t.size).map_or(10.0, |s| s.major);
                        let size = st.nearest(major);
                        params.insert("standard".into(), json!(st.key()));
                        params.insert("pitch".into(), json!(size.default_pitch()));
                        params.insert("size".into(), json!(size.name));
                    }
                }
                "size" => {
                    if let Some(size) = value.as_str().and_then(|n| t.standard.size(n)) {
                        params.insert("pitch".into(), json!(size.default_pitch()));
                        params.insert("size".into(), json!(size.name));
                    }
                }
                "pitch" => {
                    params.insert("pitch".into(), json!(value.as_str().and_then(|v| v.parse::<f64>().ok()).unwrap_or(t.pitch)));
                }
                "fit" | "clearance" => {
                    let c = value.as_f64().or_else(|| value.as_str().and_then(|v| v.parse().ok())).unwrap_or(t.clearance);
                    params.insert("clearance".into(), json!((c.max(0.0) * 1000.0).round() / 1000.0));
                }
                "extent" if value.as_str() == Some("custom") && t.length <= 0.0 => {
                    params.insert("extent".into(), value);
                }
                _ => {
                    params.insert(key.into(), value);
                }
            }
            let _ = ws.run("edit_step", json!({ "step": i, "params": params }));
        }
        // A linear pattern step keeps each direction's distance as its card shows it: Distance Type changes what that
        // distance spans, and a new Quantity on Total sits in the same span.
        Source::Step(i) if let Some(p) = step_linear(ws, i) => {
            let Some(stored) = ws.session.all_steps().get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
            let params = match (dir_key(key), p.off_axis) {
                (("result", None), _) => match RESULTS.iter().find(|r| Some(**r) == value.as_str()) {
                    Some(r) => serde_json::Map::from_iter([(key.to_string(), json!(r))]),
                    None => return,
                },
                // A direction off the world axes stays the step's only one, kept as the gap between neighbours.
                ((field, Some(0)), Some(_)) => {
                    let d = p.dirs[0];
                    let mut params = serde_json::Map::new();
                    match field {
                        "distance_type" => {
                            let total = value.as_str() == Some("total");
                            params.insert("spacing".into(), json!(LinearDir { total, ..d }.gap()));
                            params.insert(field.into(), json!(if total { "total" } else { "spacing" }));
                        }
                        "distance" => match value.as_f64().filter(|v| v.is_finite() && v.abs() > 1e-9) {
                            Some(distance) => {
                                params.insert("spacing".into(), json!(LinearDir { distance, ..d }.gap()));
                            }
                            None => return,
                        },
                        "count" => match value.as_f64().map(super::tools::pattern_count) {
                            Some(Ok(count)) => {
                                // Total keeps its span, so the gap changes; a Spacing gap stays as the step has it.
                                if d.total {
                                    params.insert("spacing".into(), json!(LinearDir { count, ..d }.gap()));
                                }
                                params.insert(field.into(), json!(count));
                            }
                            Some(Err(why)) => {
                                ws.toast(why);
                                return;
                            }
                            None => return,
                        },
                        _ => return,
                    }
                    params
                }
                ((field, Some(k)), None) => {
                    let mut directions = p.directions();
                    let Some(Value::Object(e)) = directions.get_mut(k) else { return };
                    match field {
                        "distance_type" if value.as_str() == Some("total") => {
                            e.insert(field.into(), value);
                        }
                        "distance_type" => {
                            e.remove(field);
                        }
                        "distance" => match value.as_f64().filter(|v| v.is_finite()) {
                            Some(v) => {
                                e.insert(field.into(), json!(v));
                            }
                            None => return,
                        },
                        "count" => match value.as_f64().map(super::tools::pattern_dir_count) {
                            Some(Ok(c)) => {
                                e.insert(field.into(), json!(c));
                            }
                            Some(Err(why)) => {
                                ws.toast(why);
                                return;
                            }
                            None => return,
                        },
                        _ => return,
                    }
                    p.directions_edit(&stored, directions)
                }
                _ => return,
            };
            if ws.run("edit_step", json!({ "step": i, "params": params })).is_some() {
                // The step's tool on the canvas takes the new settings, so Return there keeps them.
                linear_refresh(ws, i);
            }
        }
        // A circular pattern step keeps the whole spread: Angle Type changes how it shows, and a Spacing angle is
        // stored as the spread it makes.
        Source::Step(i) if ws.session.all_steps().get(i).is_some_and(|s| s.kind == "pattern_circular") => {
            let Some(p) = step_circular(ws, i) else { return };
            let mut params = serde_json::Map::new();
            let value = match key {
                "spacing" => json!(value.as_str() == Some("spacing")),
                "angle" => match value.as_f64().filter(|v| v.is_finite()) {
                    Some(v) if p.spacing => json!(super::tools::spacing_total(v, p.count)),
                    Some(v) => json!(v.clamp(-360.0, 360.0)),
                    None => return,
                },
                // With Spacing on, the copies stay as far apart as they were, as on the canvas: the spread changes.
                "count" => match value.as_f64().map(super::tools::pattern_count) {
                    Some(Ok(n)) => {
                        if p.spacing {
                            let step = super::tools::spacing_step(p.total, p.count);
                            params.insert("angle".into(), json!(super::tools::spacing_total(step, n)));
                        }
                        json!(n)
                    }
                    Some(Err(why)) => {
                        ws.toast(why);
                        return;
                    }
                    None => return,
                },
                _ => value,
            };
            params.insert(key.into(), value);
            if ws.run("edit_step", json!({ "step": i, "params": params })).is_some() {
                // The step's tool on the canvas takes the new settings, so Return there keeps them.
                circular_refresh(ws, i);
            }
        }
        // A chamfer step's Type: Two-Distance starts its second distance at the first; Equal Distance drops it.
        Source::Step(i) if key == "type" => {
            let all = ws.session.all_steps();
            let Some(e) = all.get(i).and_then(|h| h.entries.first()) else { return };
            let d1 = e.params.get("distance").and_then(Value::as_f64).unwrap_or(1.0);
            let face = e.params.get("face").cloned();
            let mut params = serde_json::Map::new();
            if value.as_str() == Some("two") {
                params.insert("distance2".into(), json!(d1));
                // The face the first distance runs along: the edge's first face on the model before the step.
                if face.is_none()
                    && let (Some(body), Some(edge), Some(doc)) = (
                        e.params.get("body").and_then(Value::as_u64),
                        e.params.get("edges").and_then(Value::as_array).and_then(|l| l.first()).and_then(Value::as_u64),
                        ws.session.model_before_rebuilt(i),
                    )
                    && let Some(b) = doc.body(shapecraft_doc::ItemId(body))
                    && let Some(k) = b.mesh.edge_ids.iter().position(|x| *x as u64 == edge)
                    && let Some(f) = b.mesh.edge_faces.get(k).map(|f| f[0]).filter(|f| *f != u32::MAX)
                {
                    params.insert("face".into(), json!(f));
                }
            } else {
                params.insert("distance2".into(), Value::Null);
                params.insert("face".into(), Value::Null);
            }
            let _ = ws.run("edit_step", json!({ "step": i, "params": params }));
        }
        Source::Step(i) => {
            let mut params = serde_json::Map::new();
            // Start ▸ From Profile takes the offset out; Offset starts it at 0.
            let value = match key {
                "start" if value.as_str() == Some("offset") => json!(0.0),
                "start" => Value::Null,
                "curvature" => json!(value.as_f64().unwrap_or(0.0).clamp(-1.0, 1.0)),
                _ => value,
            };
            if key == "start" {
                params.insert("start_plane".into(), Value::Null);
            }
            // Two-Sided starts its other side as long as the first; the other Sides drop it.
            if key == "sides" {
                let all = ws.session.all_steps();
                let first = all.get(i).and_then(|h| h.entries.first()).and_then(|e| e.params.get("distance")).and_then(Value::as_f64);
                let d2 = (value.as_str() == Some("two")).then(|| json!(first.unwrap_or(1.0).abs().max(1.0)));
                params.insert("distance2".into(), d2.unwrap_or(Value::Null));
            }
            // Periodic and Ruled lofts have no tangent ends, nor each other.
            let not_with: &[&str] = match key {
                "ruled" if value.as_bool() == Some(true) => &["periodic", "start_continuity", "end_continuity", "guides"],
                "periodic" if value.as_bool() == Some(true) => &["ruled", "start_continuity", "end_continuity", "guides"],
                "start_continuity" | "end_continuity" if value.as_str() != Some("none") => &["ruled", "periodic"],
                _ => &[],
            };
            for k in not_with {
                params.insert((*k).into(), Value::Null);
            }
            params.insert(if key == "start" { "start_offset" } else { key }.into(), value);
            let _ = ws.run("edit_step", json!({ "step": i, "params": params }));
        }
    }
}

/// Profile ▸ Edit... on a step: start picking its sketch's regions (the ones it uses picked), or with Done, rebuild
/// the step from the regions picked.
/// A failing step's "Fix…": a step built from sketch regions picks them again in the view (the ones still there
/// stay picked; Done in its card applies), anything else says what to do.
pub(super) fn fix(ws: &mut Workspace, step: usize) {
    // Already open: Cancel still goes back to how it was when it opened.
    if ws.history.open != Some(step) || ws.history.open_depth.is_none_or(|(s, _)| s != step) {
        ws.history.open = Some(step);
        ws.history.open_depth = Some((step, ws.session.undo_depth()));
    }
    ws.card.hidden = false;
    ws.card.editing = None;
    ws.profile_edit = None;
    let all = ws.session.all_steps();
    let sketch = all.get(step).and_then(|h| h.entries.first()).and_then(|e| e.params.get("sketch")).and_then(Value::as_u64);
    match sketch.map(shapecraft_doc::ItemId) {
        Some(id) if ws.session.doc.sketch(id).is_some() => {
            profile_edit(ws, step);
            ws.toast("Pick the profile again, then Done");
        }
        Some(_) => ws.toast("The sketch this step was built on is gone: recreate it or edit the step"),
        None => ws.toast("Edit this step's settings, or recreate what it was built on"),
    }
}

/// The bodies a step's cut works on: the ones it names, else the ones the step changed (read off the models kept
/// after each step, so nothing is rebuilt to ask).
fn cut_list(ws: &Workspace, step: usize) -> Option<Vec<shapecraft_doc::ItemId>> {
    let named = ws.session.doc.history.get(step)?.entries.first()?.params.get("from").and_then(Value::as_array);
    if let Some(named) = named {
        return Some(named.iter().filter_map(|v| v.as_u64().map(shapecraft_doc::ItemId)).collect());
    }
    let revision = ws.session.revision;
    if let Some((r, s, list)) = ws.cut_found.borrow().as_ref()
        && *r == revision
        && *s == step
    {
        return Some(list.clone());
    }
    let list = ws.session.touches_kept()?.get(step)?.clone();
    *ws.cut_found.borrow_mut() = Some((revision, step, list.clone()));
    Some(list)
}

/// Subtract From ▸ Edit... (or its ×, which starts from nothing): the view picks the bodies, a click on one
/// toggles it, and Done applies them to the step.
fn cut_begin(ws: &mut Workspace, step: usize, empty: bool) {
    let list = if empty { Vec::new() } else { cut_list(ws, step).unwrap_or_default() };
    ws.session.selection = list.iter().map(|&body| shapecraft_doc::Pick::Body { body }).collect();
    ws.cut_edit = Some((step, list));
    ws.toast("Click the bodies in the view, then Done");
}

/// The × on one body's chip: the step goes on without that body. The last one can't go (a step needs one): the
/// picking starts over instead.
fn target_drop(ws: &mut Workspace, step: usize, k: usize) {
    let Some(mut list) = cut_list(ws, step).filter(|l| k < l.len()) else { return };
    list.remove(k);
    if list.is_empty() {
        cut_begin(ws, step, true);
        return;
    }
    let ids: Vec<u64> = list.iter().map(|b| b.0).collect();
    let _ = ws.run("edit_step", json!({ "step": step, "params": { "from": ids } }));
}

fn cut_done(ws: &mut Workspace, step: usize) {
    let Some((s, list)) = ws.cut_edit.take() else { return };
    if s != step {
        return;
    }
    if list.is_empty() {
        ws.cut_edit = Some((s, list));
        ws.toast("Pick at least one body");
        return;
    }
    ws.session.selection.clear();
    let ids: Vec<u64> = list.iter().map(|b| b.0).collect();
    let _ = ws.run("edit_step", json!({ "step": step, "params": { "from": ids } }));
}

/// A fillet's or chamfer's Edge ▸ Edit... (#89): the model rolls back to just before the step, showing the body as
/// the step found it, with the step's edges picked. A click on an edge of that body adds it or lets it go, and Done
/// rebuilds the step with them; Escape (or closing the card) puts everything back as it was.
#[derive(Clone, Debug)]
pub(crate) struct EdgeEdit {
    /// The step's place in the list while rolled back (the open card's).
    pub(crate) step: usize,
    /// Its place before, and the undo depth the rollback left (so it's taken back exactly).
    orig: usize,
    depth: usize,
    /// Where a breakpoint was before (counting steps without it), to put it back if the rollback can't be undone.
    held: Option<usize>,
    pub(crate) body: shapecraft_doc::ItemId,
    pub(crate) edges: Vec<u32>,
}

pub(super) fn edge_begin(ws: &mut Workspace, step: usize) {
    let all = ws.session.all_steps();
    let Some(e) = all.get(step).and_then(|h| h.entries.first()) else { return };
    let Some(body) = e.params.get("body").and_then(Value::as_u64).map(shapecraft_doc::ItemId) else {
        ws.toast("This step rounds a whole body: pick its edges again by filleting anew");
        return;
    };
    let edges: Vec<u32> = e
        .params
        .get("edges")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect())
        .unwrap_or_default();
    let held = all.iter().position(|h| h.kind == BREAKPOINT);
    let plain = step - usize::from(held.is_some_and(|b| b < step));
    if ws.run("set_breakpoint", json!({ "before": plain })).is_none() {
        return;
    }
    let rolled = plain + 1;
    ws.history.open = Some(rolled);
    if let Some(d) = ws.history.open_depth.as_mut() {
        d.0 = rolled;
    }
    ws.history.editing = None;
    ws.profile_edit = None;
    ws.cut_edit = None;
    ws.session.selection = edges.iter().map(|&edge| shapecraft_doc::Pick::Edge { body, edge }).collect();
    ws.edge_edit = Some(EdgeEdit { step: rolled, orig: step, depth: ws.session.undo_depth(), held, body, edges });
    ws.toast("Click edges to add or remove them, then Done");
}

/// Ends picking a step's edges: with `apply`, the step is rebuilt with the picked ones (none picked keeps picking).
pub(super) fn edge_end(ws: &mut Workspace, apply: bool) {
    let Some(ed) = ws.edge_edit.take() else { return };
    if apply && ed.edges.is_empty() {
        ws.edge_edit = Some(ed);
        ws.toast("Pick at least one edge");
        return;
    }
    // Back to the model as it was: the rollback taken back exactly, or the breakpoint put back where it was.
    if !(ws.session.undo_depth() == ed.depth && ws.session.drop_last_step()) {
        let _ = ws.run("set_breakpoint", ed.held.map_or(json!({}), |b| json!({ "before": b })));
    }
    ws.session.selection.clear();
    ws.history.open = Some(ed.orig);
    if let Some(d) = ws.history.open_depth.as_mut() {
        d.0 = ed.orig;
    }
    if apply {
        let _ = ws.run("edit_step", json!({ "step": ed.orig, "params": { "body": ed.body.0, "edges": ed.edges } }));
    }
}

/// An Extrude step opened from History comes up on the canvas as the tool, its arrow on the profile (as observed): a
/// pull or a typed value changes the step, Done keeps that, Cancel takes it back. Steps made from a face, or reaching
/// Through All or To an Object, keep to the card.
fn step_tool(ws: &mut Workspace) {
    if let Some((i, _)) = ws.tool.opened_step()
        && ws.history.open != Some(i)
    {
        ws.tool = Tool::Idle;
        return;
    }
    // An opened Extrude's handles stay where its step is: after the card's edit, one that landed late or didn't work,
    // or an undo. A handle being dragged keeps its own value until it's let go.
    if ws.working.is_none()
        && let Tool::Extrude(ExtrudeTool { step: Some((i, _)), .. }) = ws.tool
        && let Some(e) = step_extrude(ws, i)
        && let Tool::Extrude(t) = &mut ws.tool
    {
        if t.drafting.is_none() {
            t.draft = e.draft;
        }
        if t.dragging.is_none() {
            t.distance = e.distance;
        }
        // Two-Sided's second arrow comes and goes with the card's Sides.
        if t.two_dragging.is_none() {
            t.two = e.two;
        }
    }
    // The same for an opened Fillet's or Chamfer's arrow, a Fillet's profile slider and Two-Distance's second arrow
    // (which comes and goes with the card's Type).
    if ws.working.is_none()
        && let Tool::Fillet(FilletTool { step: Some((i, _)), .. }) = ws.tool
    {
        let f = step_fillet(ws, i);
        let all = ws.session.all_steps();
        // The step's kind, not the tool's flag: an arrow pulled out past the edge clears that flag.
        let chamfer = all.get(i).is_some_and(|h| h.kind == "chamfer");
        let chamfer_param = |k: &str| all.get(i).and_then(|h| h.entries.first()).and_then(|e| e.params.get(k)).and_then(Value::as_f64);
        let (size, d2) =
            if chamfer { (chamfer_param("distance"), chamfer_param("distance2")) } else { (f.as_ref().map(|f| f.radius), None) };
        if let Tool::Fillet(t) = &mut ws.tool {
            if t.dragging.is_none() {
                t.chamfer = chamfer;
            }
            if chamfer && !t.two.as_ref().is_some_and(|w| w.dragging.is_some()) {
                if let (Some(w), Some(d2)) = (t.two.as_mut(), d2) {
                    w.d2 = d2;
                } else {
                    t.two = d2.and_then(|d2| t.two_distance(d2));
                }
            }
            if t.dragging.is_none()
                && let Some(size) = size
            {
                t.radius = size;
            }
            if t.slider.is_none()
                && !chamfer
                && let Some(f) = f
            {
                t.curvature = f.curvature;
            }
        }
    }
    // And an opened Shell's thickness arrow.
    if ws.working.is_none()
        && let Tool::Shell(super::tools::ShellTool { step: Some((i, _)), dragging: None, .. }) = ws.tool
        && let Some(field) = history::feature("shell").and_then(|f| f.fields.first())
        && let Some(th) = ws.session.all_steps().get(i).map(|h| history::value(h, field, &ws.session.doc.variables))
        && let Tool::Shell(t) = &mut ws.tool
    {
        t.thickness = th;
    }
    // An opened Extrude whose first profile is another one now, or that has none, is put up again from the step.
    if ws.working.is_none()
        && let Tool::Extrude(ExtrudeTool { step: Some((i, _)), target: Target::Region { region, .. }, .. }) = ws.tool
        && (ws.session.all_steps().get(i).is_some_and(|h| h.error.is_some())
            || step_profiles(ws, i).is_some_and(|(_, regions)| regions.first() != Some(&region)))
    {
        ws.tool = Tool::Idle;
        ws.card.step_tool_for = None;
    }
    let Some(i) = ws.history.open else {
        ws.card.step_tool_for = None;
        return;
    };
    let busy = !matches!(ws.tool, Tool::Idle)
        || ws.edge_edit.is_some()
        || ws.cut_edit.is_some()
        || ws.pick_edit.is_some()
        || ws.drawings.is_some()
        || ws.visualizing
        || ws.session.active_sketch.is_some();
    if busy || ws.card.step_tool_for == Some((i, ws.session.revision)) {
        return;
    }
    ws.card.step_tool_for = Some((i, ws.session.revision));
    let all = ws.session.all_steps();
    let Some(h) = all.get(i) else { return };
    if h.suppressed || h.error.is_some() {
        return;
    }
    let Some(e) = h.entries.first() else { return };
    if matches!(h.kind.as_str(), "fillet" | "chamfer") {
        fillet_step_tool(ws, i, h.kind == "chamfer", &e.params);
        return;
    }
    if h.kind == "pattern_circular" {
        circular_step_tool(ws, i, &e.params);
        return;
    }
    if h.kind == "pattern" {
        linear_step_tool(ws, i);
        return;
    }
    if h.kind == "rotate" && history::by_axis_tool(&e.params) {
        rotate_step_tool(ws, i, &e.params);
        return;
    }
    if h.kind == "shell" {
        let params = e.params.clone();
        let (Some(body), Some(th), Some(doc)) = (
            params.get("body").and_then(Value::as_u64).map(shapecraft_doc::ItemId),
            params.get("thickness").and_then(Value::as_f64),
            ws.session.model_before_rebuilt(i),
        ) else {
            return;
        };
        let faces: Vec<u32> = params
            .get("faces")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect())
            .unwrap_or_default();
        let mut base = ws.session.fork();
        base.doc = doc;
        base.selection = faces.iter().map(|&face| shapecraft_doc::Pick::Face { body, face }).collect();
        if let Some(mut t) = super::tools::ShellTool::from_selection(&base) {
            t.thickness = th;
            t.round = params.get("corners").and_then(Value::as_str) == Some("round");
            t.step = Some((i, ws.session.undo_depth()));
            ws.predicted = false;
            ws.tool = Tool::Shell(t);
        }
        return;
    }
    if h.kind != "extrude" {
        return;
    }
    let get = |k: &str| e.params.get(k);
    if get("extent").and_then(Value::as_str).is_some_and(|x| x != "distance") || get("start_plane").is_some() {
        return;
    }
    let Some(sketch) = get("sketch").and_then(Value::as_u64).map(shapecraft_doc::ItemId) else { return };
    let region = match get("regions").and_then(Value::as_array) {
        Some(l) => l.first().and_then(Value::as_u64),
        None => get("region").and_then(Value::as_u64),
    };
    let (Some(region), Some(distance)) = (region, get("distance").and_then(Value::as_f64)) else { return };
    let picks = std::mem::replace(&mut ws.session.selection, vec![shapecraft_doc::Pick::Region { sketch, region: region as u32 }]);
    let made = super::tools::ExtrudeTool::from_selection(&ws.session, None);
    ws.session.selection = picks;
    let Some(mut t) = made else { return };
    t.distance = distance;
    t.draft = step_extrude(ws, i).map_or(0.0, |e| e.draft);
    t.symmetric = get("sides").and_then(Value::as_str) == Some("symmetric");
    t.two = (get("sides").and_then(Value::as_str) == Some("two")).then(|| get("distance2").and_then(Value::as_f64)).flatten();
    t.start_offset = get("start_offset").and_then(Value::as_f64);
    t.step = Some((i, ws.session.undo_depth()));
    ws.predicted = false;
    ws.tool = Tool::Extrude(t);
}

/// A Fillet or Chamfer step opened from History: its arrow on the edge as the model was before it (as observed), the
/// edges drawn picked.
fn fillet_step_tool(ws: &mut Workspace, i: usize, chamfer: bool, params: &Value) {
    let Some(body) = params.get("body").and_then(Value::as_u64).map(shapecraft_doc::ItemId) else { return };
    let edges: Vec<u32> = params
        .get("edges")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect())
        .unwrap_or_default();
    let size = params.get(if chamfer { "distance" } else { "radius" }).and_then(Value::as_f64);
    let (Some(size), Some(doc)) = (size, ws.session.model_before_rebuilt(i)) else { return };
    if edges.is_empty() {
        return;
    }
    let mut base = ws.session.fork();
    base.doc = doc;
    base.selection = edges.iter().map(|&edge| shapecraft_doc::Pick::Edge { body, edge }).collect();
    let Some(mut t) = super::tools::FilletTool::from_selection(&base, None) else { return };
    t.radius = size;
    t.chamfer = chamfer;
    t.two = params.get("distance2").and_then(Value::as_f64).filter(|_| chamfer).and_then(|d2| t.two_distance(d2));
    t.g2 = params.get("continuity").and_then(Value::as_str) == Some("g2");
    t.chordal = params.get("mode").and_then(Value::as_str) == Some("chordal");
    t.setback = params.get("corner").and_then(Value::as_str) == Some("setback");
    t.curvature = params.get("curvature").and_then(Value::as_f64).unwrap_or(0.0);
    t.tangent = params.get("tangent_edges").and_then(Value::as_bool) != Some(false);
    t.replace_rounds = params.get("replace_rounds").and_then(Value::as_bool) == Some(true);
    t.step = Some((i, ws.session.undo_depth()));
    ws.predicted = false;
    ws.tool = Tool::Fillet(t);
}

/// A Pattern - Circular step opened from History: its tool on the model as it was before the step, with the step's
/// bodies or faces, axis and settings.
fn circular_step_tool(ws: &mut Workspace, i: usize, params: &Value) {
    let (Some(p), Some(doc)) = (step_circular(ws, i), ws.session.model_before_rebuilt(i)) else { return };
    let all = ws.session.all_steps();
    let Some(h) = all.get(i) else { return };
    let mut base = ws.session.fork();
    base.doc = doc;
    // The step's bodies or faces, as its card counts them (from the selection it ran on when it names neither).
    base.selection = step_picks::slots(&h.kind)
        .iter()
        .filter(|s| matches!(s.held, step_picks::Held::Bodies | step_picks::Held::Faces))
        .flat_map(|s| step_picks::picks(h, s))
        .collect();
    let point = |k: &str| -> Option<glam::DVec3> {
        let l: Vec<f64> = params.get(k)?.as_array()?.iter().filter_map(Value::as_f64).collect();
        let [x, y, z] = l.as_slice() else { return None };
        Some(glam::DVec3::new(*x, *y, *z))
    };
    let about = match params.get("about").filter(|v| !v.is_null()) {
        Some(a) => step_picks::entry(a).first().copied().map(super::tools::CircularAxis::Topo),
        None => point("origin").zip(point("axis")).map(|(o, d)| super::tools::CircularAxis::Free(o, d)),
    };
    let Some(mut t) = super::tools::CircularPatternTool::from_selection(&base) else { return };
    if !about.is_some_and(|a| t.set_about(&base, a)) {
        return;
    }
    (t.count, t.spacing, t.uniform, t.result) = (p.count, p.spacing, p.uniform, p.result);
    t.angle = if p.spacing { super::tools::spacing_step(p.total, p.count) } else { p.total };
    t.step = Some((i, ws.session.undo_depth()));
    ws.predicted = false;
    ws.tool = Tool::CircularPattern(t);
    circular_base(ws, i);
}

/// The opened linear pattern step's tool: on the model before the step, its bodies or faces picked, its three
/// directions as the card shows them, the gizmo where the step keeps it. An older step along a direction off the
/// world axes has the gizmo turned to it, as Direction #1.
fn linear_step_tool(ws: &mut Workspace, i: usize) {
    let (Some(p), Some(doc)) = (step_linear(ws, i), ws.session.model_before_rebuilt(i)) else { return };
    let all = ws.session.all_steps();
    let Some(h) = all.get(i) else { return };
    let mut base = ws.session.fork();
    base.doc = doc;
    base.selection = step_picks::slots(&h.kind).iter().flat_map(|s| step_picks::picks(h, s)).collect();
    let Some(mut t) = super::tools::PatternTool::from_selection(&base).filter(|t| !t.on_curves()) else { return };
    if let Some(direction) = p.off_axis {
        let (a, b) = direction.any_orthonormal_pair();
        t.frame.axes = [direction, a, b];
    }
    (t.dirs, t.active, t.result) = (p.dirs, 0, p.result);
    t.pivot = p.pivot.unwrap_or(t.pivot);
    t.step = Some((i, ws.session.undo_depth()));
    ws.predicted = false;
    ws.tool = Tool::Pattern(t);
    linear_base(ws, i);
}

/// The parameters a linear pattern step is made of that its tool sets (a missing one is the command's default).
const LINEAR_KEYS: &[&str] = &["items", "directions", "pivot", "result"];
/// The same for a step that keeps the older single direction.
const SINGLE_KEYS: &[&str] = &["items", "direction", "spacing", "count", "result", "distance_type"];
/// What each of a step's `directions` holds.
const DIR_FIELDS: [&str; 3] = ["distance", "count", "distance_type"];

/// A field of direction `k` in a step's `directions`.
fn dir_field<'a>(directions: Option<&'a Value>, k: usize, field: &str) -> Option<&'a Value> {
    directions?.get(k)?.get(field)
}

/// Whether two linear pattern steps' `key` are the same: defaults count as left out, numbers as numbers, and
/// `directions` go entry by entry (one that repeats nothing is the same as none).
fn same_linear(key: &str, a: Option<&Value>, b: Option<&Value>) -> bool {
    if key == "directions" {
        return (0..3).all(|k| DIR_FIELDS.iter().all(|f| same_linear(f, dir_field(a, k, f), dir_field(b, k, f))));
    }
    let norm = |v: Option<&Value>| -> Option<Value> {
        let v = v.filter(|v| !v.is_null())?;
        let default = match key {
            "result" => json!("new"),
            "distance_type" => json!("spacing"),
            "distance" => json!(0),
            "count" => json!(1),
            _ => Value::Null,
        };
        (!same_value(v, &default)).then(|| v.clone())
    };
    match (norm(a), norm(b)) {
        (Some(a), Some(b)) => same_value(&a, &b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Notes the step's parameters and what the opened tool asks for now, as the point later changes are measured from.
fn linear_base(ws: &mut Workspace, i: usize) {
    let all = ws.session.all_steps();
    let Some(now) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let wanted = match &ws.tool {
        Tool::Pattern(t) => t.request(t.active_dir().distance).1,
        _ => Value::Null,
    };
    ws.card.linear_base = Some((i, now, wanted));
}

/// The opened linear pattern step's tool is built again from the step (after the card, an undo or a refusal changed
/// it); Cancel still goes back to where the step opened.
fn linear_refresh(ws: &mut Workspace, i: usize) {
    let Some((_, depth)) = ws.tool.opened_step().filter(|(s, _)| *s == i && matches!(ws.tool, Tool::Pattern(_))) else {
        return;
    };
    linear_step_tool(ws, i);
    if let Tool::Pattern(t) = &mut ws.tool {
        t.step = Some((i, depth));
    }
    // Built or not, this version of the step is the new starting point.
    linear_base(ws, i);
}

/// An opened linear pattern step changes as soon as its canvas tool does, as [`sync_circular_step`] does for a
/// circular one: only the settings the tool changed go into the step, then the tool is built again from it. The
/// step then holds its three directions; a setting the tool left alone keeps what the step had, an expression too.
pub(super) fn sync_linear_step(ws: &mut Workspace) {
    let Tool::Pattern(t) = &ws.tool else { return };
    let Some((i, _)) = t.step else { return };
    if ws.working.is_some() || t.dragging.is_some() || ws.numeric.is_some() {
        return;
    }
    let all = ws.session.all_steps();
    let Some(now) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let Some((_, _, base)) = ws.card.linear_base.clone().filter(|(s, seen, _)| *s == i && *seen == now) else {
        linear_refresh(ws, i);
        return;
    };
    let (_, wanted) = t.request(t.active_dir().distance);
    let grid = wanted.get("directions").is_some();
    let mut params = serde_json::Map::new();
    for k in if grid { LINEAR_KEYS } else { SINGLE_KEYS } {
        if !same_linear(k, wanted.get(*k), base.get(*k)) {
            params.insert((*k).into(), wanted.get(*k).cloned().unwrap_or(Value::Null));
        }
    }
    if params.is_empty() {
        return;
    }
    let result = params.contains_key("result");
    if grid {
        let Some(p) = step_linear(ws, i) else { return };
        let mut directions = p.directions();
        let (asked, was) = (wanted.get("directions"), base.get("directions"));
        for (k, e) in directions.iter_mut().enumerate() {
            let Value::Object(e) = e else { continue };
            for f in DIR_FIELDS {
                match dir_field(asked, k, f) {
                    v if same_linear(f, v, dir_field(was, k, f)) => {}
                    Some(v) => {
                        e.insert(f.into(), v.clone());
                    }
                    None => {
                        e.remove(f);
                    }
                }
            }
        }
        params.remove("directions");
        let mut edit = p.directions_edit(&now, directions);
        edit.extend(params);
        params = edit;
    } else if params.contains_key("spacing") {
        // The tool holds a step along a direction as its distance that way: a new distance goes with its direction.
        params.insert("direction".into(), wanted.get("direction").cloned().unwrap_or(Value::Null));
    }
    // New Body is said outright, or an older step's `"merge": true` would keep it Union.
    if result {
        params.insert("result".into(), wanted.get("result").cloned().unwrap_or(json!("new")));
        params.insert("merge".into(), Value::Null);
    }
    let _ = ws.run("edit_step", json!({ "step": i, "params": params }));
    linear_refresh(ws, i);
}

/// The parameters a circular pattern step is made of (a missing one is the command's default).
const CIRCULAR_KEYS: &[&str] = &["items", "body", "faces", "about", "origin", "axis", "count", "angle", "orientation", "spacing", "result"];

/// Whether two circular pattern steps' `key` are the same: defaults count as left out, numbers as numbers.
fn same_circular(key: &str, a: Option<&Value>, b: Option<&Value>) -> bool {
    let norm = |v: Option<&Value>| -> Option<Value> {
        let v = v.filter(|v| !v.is_null())?;
        let default = match key {
            "spacing" => json!(false),
            "orientation" => json!("rotated"),
            "result" => json!("new"),
            "angle" => json!(360.0),
            _ => Value::Null,
        };
        (!same_value(v, &default)).then(|| v.clone())
    };
    match (norm(a), norm(b)) {
        (Some(a), Some(b)) => same_value(&a, &b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => (x - y).abs() <= 1e-9 * x.abs().max(1.0),
            _ => false,
        },
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_value(a, b)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, a)| y.get(k).is_some_and(|b| same_value(a, b))),
        _ => a == b,
    }
}

/// Notes the step's parameters and what the opened tool asks for now, as the point later changes are measured from.
fn circular_base(ws: &mut Workspace, i: usize) {
    let all = ws.session.all_steps();
    let Some(now) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let wanted = match &ws.tool {
        Tool::CircularPattern(t) => t.request(t.angle).map_or(Value::Null, |r| r.1),
        _ => Value::Null,
    };
    ws.card.circular_base = Some((i, now, wanted));
}

/// An opened circular pattern step's Center row: Edit... starts picking a point for it on the canvas, Done ends that.
pub(super) fn toggle_center_picking(ws: &mut Workspace) {
    if let Tool::CircularPattern(t) = &mut ws.tool
        && t.step.is_some()
        && t.turn.is_some()
    {
        t.picking_center = !t.picking_center;
    }
}

/// The opened circular pattern step's tool is built again from the step (after the card, an undo or a refusal
/// changed it), bodies, faces and axis included; Cancel still goes back to where the step opened.
fn circular_refresh(ws: &mut Workspace, i: usize) {
    let Some((_, depth)) = ws.tool.opened_step().filter(|(s, _)| *s == i && matches!(ws.tool, Tool::CircularPattern(_))) else {
        return;
    };
    let all = ws.session.all_steps();
    let Some(params) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let picking = matches!(&ws.tool, Tool::CircularPattern(t) if t.picking_center);
    circular_step_tool(ws, i, &params);
    if let Tool::CircularPattern(t) = &mut ws.tool {
        t.step = Some((i, depth));
        t.picking_center = picking;
    }
    // Built or not, this version of the step is the new starting point.
    circular_base(ws, i);
}

/// An opened circular pattern step changes as soon as its canvas tool does (a handle let go, a badge, a pill, the
/// arrow keys, a typed value): only the settings the tool changed go into the step, and the rebuilt model is what
/// shows. Afterwards, or when the step can't take them, the tool is built again from the step. A change made
/// elsewhere (the card, an undo) goes the other way. Opening a step never changes it.
pub(super) fn sync_circular_step(ws: &mut Workspace) {
    let Tool::CircularPattern(t) = &ws.tool else { return };
    let Some((i, _)) = t.step else { return };
    if ws.working.is_some() || t.dragging.is_some() || t.relocating || ws.numeric.is_some() {
        return;
    }
    let all = ws.session.all_steps();
    let Some(now) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let Some((_, _, base)) = ws.card.circular_base.clone().filter(|(s, seen, _)| *s == i && *seen == now) else {
        circular_refresh(ws, i);
        return;
    };
    let Some((_, wanted)) = t.request(t.angle) else { return };
    let mut params = serde_json::Map::new();
    for k in CIRCULAR_KEYS {
        if !same_circular(k, wanted.get(*k), base.get(*k)) {
            params.insert((*k).into(), wanted.get(*k).cloned().unwrap_or(Value::Null));
        }
    }
    if params.is_empty() {
        return;
    }
    let _ = ws.run("edit_step", json!({ "step": i, "params": params }));
    circular_refresh(ws, i);
}

/// A turn made with Rotate Around Axis, opened from History: its tool on the model as it was before the step, with the
/// step's bodies, faces and edges (each with its cube badge), axis, angle and Copy.
fn rotate_step_tool(ws: &mut Workspace, i: usize, params: &Value) {
    let Some(doc) = ws.session.model_before_rebuilt(i) else { return };
    let all = ws.session.all_steps();
    let Some(h) = all.get(i) else { return };
    let Some(slot) = step_picks::step_slots(h).first() else { return };
    let mut base = ws.session.fork();
    base.doc = doc;
    shown_as_now(&mut base.doc, &ws.session.doc);
    base.selection = step_picks::picks(h, slot);
    let Some(mut t) = super::tools::RotateAxisTool::from_selection(&base).filter(|t| !t.curves) else { return };
    let point = |k: &str| -> Option<glam::DVec3> {
        let l: Vec<f64> = params.get(k)?.as_array()?.iter().filter_map(Value::as_f64).collect();
        let [x, y, z] = l.as_slice() else { return None };
        Some(glam::DVec3::new(*x, *y, *z)).filter(|v| v.is_finite())
    };
    let axis = match params.get("about").filter(|v| !v.is_null()) {
        Some(a) => step_picks::entry(a).first().is_some_and(|p| t.set_axis(&base, *p)),
        // A free line (a world axis, or a sketch line as it lay): kept as the line it is, along the world axis it
        // lies along if any.
        None => match (point("origin"), point("axis").and_then(glam::DVec3::try_normalize)) {
            (Some(o), Some(d)) => {
                let k = super::tools::AXES.iter().position(|a| a.cross(d).length() < 1e-9).unwrap_or(2);
                t.take_axis(&base, super::tools::AxisPick::World(k), o, d);
                true
            }
            _ => false,
        },
    };
    if !axis {
        return;
    }
    // The target badge where the dashed radius meets the axis.
    t.axis_at = t.foot().or(t.axis_at);
    // A typed expression opens at its value.
    t.angle = history::feature("rotate")
        .and_then(|f| f.fields.first())
        .map(|f| history::value(h, f, &ws.session.doc.variables))
        .filter(|a| a.is_finite())
        .unwrap_or(0.0);
    t.copy = params.get("copy").and_then(Value::as_bool) == Some(true);
    t.unlinked = params.get("linked").and_then(Value::as_bool) == Some(false);
    t.step = Some((i, ws.session.undo_depth()));
    ws.predicted = false;
    ws.tool = Tool::RotateAxis(t);
    ws.card.rotate_before = Some(base);
    rotate_base(ws, i);
}

/// Hides and shows what is in `before` as `now` does: only what is on screen can be picked. What `now` hasn't got stays
/// as it was.
fn shown_as_now(before: &mut shapecraft_doc::Document, now: &shapecraft_doc::Document) {
    before.folders.clone_from(&now.folders);
    for b in &mut before.bodies {
        b.visible = now.body(b.id).map_or(b.visible, |n| n.visible);
    }
    for s in &mut before.sketches {
        s.visible = now.sketch(s.id).map_or(s.visible, |n| n.visible);
    }
    for p in &mut before.planes {
        p.visible = now.plane(p.id).map_or(p.visible, |n| n.visible);
    }
    for a in &mut before.axes {
        a.visible = now.axis(a.id).map_or(a.visible, |n| n.visible);
    }
}

/// The parameters a Rotate Around Axis step is made of (a missing one is the command's default).
const ROTATE_KEYS: &[&str] = &["items", "faces", "edges", "about", "origin", "axis", "angle", "copy", "linked"];

/// Whether two Rotate Around Axis steps' `key` are the same: defaults and empty lists count as left out, numbers as
/// numbers.
fn same_rotate(key: &str, a: Option<&Value>, b: Option<&Value>) -> bool {
    let norm = |v: Option<&Value>| -> Option<Value> {
        let v = v.filter(|v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty))?;
        let default = match key {
            "copy" => json!(false),
            "linked" => json!(true),
            _ => Value::Null,
        };
        (!same_value(v, &default)).then(|| v.clone())
    };
    match (norm(a), norm(b)) {
        (Some(a), Some(b)) => same_value(&a, &b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Notes the step's parameters and what the opened tool asks for now, as the point later changes are measured from.
fn rotate_base(ws: &mut Workspace, i: usize) {
    let all = ws.session.all_steps();
    let Some(now) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let wanted = match &ws.tool {
        Tool::RotateAxis(t) => t.request(t.angle).map_or(Value::Null, |r| r.1),
        _ => Value::Null,
    };
    ws.card.rotate_asked = None;
    ws.card.rotate_base = Some((i, ws.session.content_revision, now, wanted));
}

/// The opened Rotate Around Axis step's tool is built again from the step (after the card, an undo or a refusal
/// changed it), the field being edited still edited; Cancel still goes back to where the step opened.
fn rotate_refresh(ws: &mut Workspace, i: usize) {
    let Some((_, depth)) = ws.tool.opened_step().filter(|(s, _)| *s == i && matches!(ws.tool, Tool::RotateAxis(_))) else {
        return;
    };
    let all = ws.session.all_steps();
    let Some(params) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let editing = if let Tool::RotateAxis(t) = &ws.tool { t.editing } else { None };
    rotate_step_tool(ws, i, &params);
    if let Tool::RotateAxis(t) = &mut ws.tool {
        t.step = Some((i, depth));
        t.editing = editing;
    }
    // Built or not, this version of the step is the new starting point.
    rotate_base(ws, i);
}

/// An opened Rotate Around Axis step changes as soon as its canvas tool does (the handle let go, the Copy or Link pill,
/// a pick, a typed angle once applied), as [`sync_circular_step`] does for a circular pattern: only the settings the tool
/// changed go into the step, then the tool is built again from it. Opening a step never changes it. A pick taken out
/// stays out though the step can't turn the rest: it stays as it was until the picks work.
pub(super) fn sync_rotate_step(ws: &mut Workspace) {
    let Tool::RotateAxis(t) = &ws.tool else { return };
    let Some((i, _)) = t.step else { return };
    if ws.working.is_some() || t.dragging.is_some() || ws.numeric.is_some() {
        return;
    }
    let all = ws.session.all_steps();
    let Some(now) = all.get(i).and_then(|h| h.entries.first()).map(|e| e.params.clone()) else { return };
    let rev = ws.session.content_revision;
    let Some((_, seen_rev, seen, base)) = ws.card.rotate_base.clone().filter(|(s, ..)| *s == i) else {
        rotate_refresh(ws, i);
        return;
    };
    if seen_rev != rev || seen != now {
        // Changed elsewhere (the angle on the card, say): picks the step doesn't have yet stay, unless its own changed.
        let waiting = t.editing == Some(TurnField::Turned) && (ws.card.rotate_asked.is_some() || !t.has_picks());
        let kept =
            (waiting && ["items", "faces", "edges"].iter().all(|k| same_rotate(k, seen.get(*k), now.get(*k)))).then(|| t.picks.clone());
        rotate_refresh(ws, i);
        if let (Some(picks), Tool::RotateAxis(t), Some(before)) = (kept, &mut ws.tool, ws.card.rotate_before.as_ref()) {
            t.picks = picks;
            t.measure(before);
        }
        return;
    }
    if ws.card.rotate_wait.is_some_and(|at| ws.now < at) {
        return;
    }
    ws.card.rotate_wait = None;
    let Some((_, wanted)) = t.request(t.angle) else { return };
    let mut params = serde_json::Map::new();
    for k in ROTATE_KEYS {
        if !same_rotate(k, wanted.get(*k), base.get(*k)) {
            params.insert((*k).into(), wanted.get(*k).cloned().unwrap_or(Value::Null));
        }
    }
    if params.is_empty() {
        ws.card.rotate_asked = None;
        return;
    }
    let params = Value::Object(params);
    if ws.card.rotate_asked.as_ref() == Some(&params) {
        // The step couldn't be that.
        let own = step_picks::step_slots(&all[i]).first().map(|slot| step_picks::picks(&all[i], slot)).unwrap_or_default();
        let left = t.selection();
        if own.iter().all(|p| left.contains(p)) {
            rotate_refresh(ws, i);
        } else if let Tool::RotateAxis(t) = &mut ws.tool {
            t.editing.get_or_insert(TurnField::Turned);
        }
        return;
    }
    ws.card.rotate_asked = Some(params.clone());
    let _ = ws.run("edit_step", json!({ "step": i, "params": params }));
    // (A slow one lands later.)
    if ws.working.is_none() {
        sync_rotate_step(ws);
    }
}

/// Lets go of one of a fillet's edges or an extrude's profiles (its chip's ×): the step is built again without it, or
/// the running fillet pulled again. The last one stays (a step needs one).
fn drop_own(ws: &mut Workspace, source: &Source, label: &str, k: usize) {
    match (source, label) {
        (Source::Fillet(_), _) => {
            let Tool::Fillet(t) = &ws.tool else { return };
            let mut t = t.clone();
            if t.edges.len() < 2 || k >= t.edges.len() {
                return;
            }
            if ws.is_live() {
                ws.session.drop_last_step();
                ws.live_step = None;
            }
            t.edges.remove(k);
            t.lines = t.edge_lines(&ws.session);
            ws.tool = Tool::Fillet(t.clone());
            ws.apply_fillet(&t);
        }
        (Source::Step(i), "Edge") => {
            let all = ws.session.all_steps();
            let Some(e) = all.get(*i).and_then(|h| h.entries.first()) else { return };
            let (Some(body), Some(list)) = (e.params.get("body").cloned(), e.params.get("edges").and_then(Value::as_array)) else { return };
            let mut edges = list.clone();
            if edges.len() < 2 || k >= edges.len() {
                return;
            }
            edges.remove(k);
            let _ = ws.run("edit_step", json!({ "step": i, "params": { "body": body, "edges": edges } }));
        }
        (Source::Step(i), "Profile") => drop_profile(ws, *i, k),
        _ => {}
    }
}

/// The sketch a step's profile is in and the regions picked from it. None when the profile is a face.
pub(super) fn step_profiles(ws: &Workspace, step: usize) -> Option<(shapecraft_doc::ItemId, Vec<u32>)> {
    let all = ws.session.all_steps();
    let params = &all.get(step)?.entries.first()?.params;
    let sketch = params.get("sketch").and_then(Value::as_u64).map(shapecraft_doc::ItemId)?;
    let region = |v: &Value| v.as_u64().and_then(|r| u32::try_from(r).ok());
    let regions = match params.get("regions").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(region).collect(),
        None => vec![params.get("region").and_then(region).unwrap_or(0)],
    };
    Some((sketch, regions))
}

/// Why a step left without a profile makes nothing, for the red bar on its card.
fn step_error(ws: &Workspace, step: usize) -> Option<String> {
    let all = ws.session.all_steps();
    let h = all.get(step)?;
    h.error.clone().filter(|_| history::profile_count(h) == Some(0))
}

/// A Revolve goes about its axis with one profile; an Extrude takes any number.
fn takes_one_profile(ws: &Workspace, step: usize) -> bool {
    ws.session.all_steps().get(step).is_some_and(|h| h.kind == "revolve")
}

/// Rebuilds the step on these regions of its sketch. An Extrude left with none stays, marked as failing.
pub(super) fn set_profiles(ws: &mut Workspace, step: usize, regions: &[u32]) {
    let params = if takes_one_profile(ws, step) {
        let Some(region) = regions.first() else { return };
        json!({ "region": region, "regions": null })
    } else {
        json!({ "region": regions.first(), "regions": regions })
    };
    let _ = ws.run("edit_step", json!({ "step": step, "params": params }));
    ws.preview = None;
}

/// A click on a region while a step's profiles are picked: it joins them or is let go of (a Revolve's takes the
/// place of the one it had).
pub(super) fn toggle_profile(ws: &mut Workspace, region: u32) {
    let Some((step, _)) = ws.profile_edit else { return };
    let Some((_, mut regions)) = step_profiles(ws, step) else { return };
    if takes_one_profile(ws, step) {
        regions = vec![region];
    } else if let Some(k) = regions.iter().position(|r| *r == region) {
        regions.remove(k);
    } else {
        regions.push(region);
    }
    set_profiles(ws, step, &regions);
}

/// The × on a profile's chip (`usize::MAX`: on the one chip for all of them). While they're picked it lets go of what
/// it counts. Otherwise one of several goes, and the × on all there is starts the picking.
fn drop_profile(ws: &mut Workspace, step: usize, which: usize) {
    let editing = ws.profile_edit.is_some_and(|(s, _)| s == step);
    let one = takes_one_profile(ws, step);
    match step_profiles(ws, step) {
        Some((_, mut regions)) if !one && (editing || (regions.len() > 1 && which != usize::MAX)) => {
            if which == usize::MAX {
                regions.clear();
            } else if which < regions.len() {
                regions.remove(which);
            }
            set_profiles(ws, step, &regions);
        }
        _ if !editing => profile_edit(ws, step),
        _ => {}
    }
}

/// Profile ▸ Edit... and its Done: clicks in the view pick the step's profiles, each applied at once.
fn profile_edit(ws: &mut Workspace, step: usize) {
    if ws.profile_edit.take().is_some() {
        return;
    }
    match step_profiles(ws, step) {
        Some((sketch, _)) => ws.profile_edit = Some((step, sketch)),
        None => ws.toast("This step's profile is a face: pick it again by extruding the face"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod cut_tests {
    use super::*;
    use shapecraft_doc::ItemId;
    use std::sync::Arc;

    /// A failed step's "Fix…" ends with Done in its card, so the card shows whatever Preferences say.
    #[test]
    fn fix_shows_the_card_whatever_preferences_say() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        ws.settings.card_on_history_edit = false;
        ws.open_history_step(step);
        assert!(!step_card_shown(&ws));
        fix(&mut ws, step);
        assert!(ws.profile_edit.is_some() && step_card_shown(&ws));
    }

    #[test]
    fn a_card_brought_back_has_no_menu_open() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        ws.open_history_step(step);
        (ws.card.more, ws.card.popup) = (true, Some("result"));
        ws.card.toggle_hidden();
        assert!(!step_card_shown(&ws));
        ws.card.toggle_hidden();
        assert!(step_card_shown(&ws) && !ws.card.more && ws.card.popup.is_none());
    }

    /// Two 10 mm squares side by side in one sketch.
    fn two_squares() -> (shapecraft_engine::Session, u64) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Profiles");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        s.execute("rectangle", &json!({"corner": [20, 0], "opposite": [30, 10]})).unwrap();
        let sketch = s.active_sketch.unwrap().0;
        (s, sketch)
    }

    /// The first of two squares pulled up, its Extrude step open from History with its handles up.
    fn two_profiles() -> (Workspace, usize) {
        let (mut s, sketch) = two_squares();
        s.execute("extrude", &json!({"sketch": sketch, "region": 0, "distance": 10, "result": "new"})).unwrap();
        s.active_sketch = None;
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert!(has_handles(&ws, step));
        (ws, step)
    }

    fn picked(ws: &Workspace, step: usize) -> Vec<u32> {
        step_profiles(ws, step).unwrap().1
    }

    fn failed(ws: &Workspace, step: usize) -> bool {
        ws.session.all_steps()[step].error.is_some()
    }

    fn has_handles(ws: &Workspace, step: usize) -> bool {
        ws.tool.opened_step().is_some_and(|(i, _)| i == step)
    }

    #[test]
    fn a_profiles_cross_while_editing_removes_it_at_once() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        toggle_profile(&mut ws, 1);
        assert_eq!(picked(&ws, step), [0, 1]);
        drop_profile(&mut ws, step, 0);
        assert_eq!(picked(&ws, step), [1]);
        drop_profile(&mut ws, step, 0);
        assert!(picked(&ws, step).is_empty() && failed(&ws, step) && ws.session.doc.bodies.is_empty());
        assert!(ws.profile_edit.is_some(), "still picking");
        step_tool(&mut ws);
        assert!(matches!(ws.tool, Tool::Idle), "no handles without a profile");
        toggle_profile(&mut ws, 1);
        step_tool(&mut ws);
        assert!(!failed(&ws, step) && has_handles(&ws, step));
    }

    #[test]
    fn an_emptied_extrudes_card_says_why() {
        let (mut ws, step) = two_profiles();
        assert_eq!(step_error(&ws, step), None);
        set_profiles(&mut ws, step, &[]);
        assert!(step_error(&ws, step).unwrap().contains("Pick at least one sketch profile"));
    }

    #[test]
    fn done_with_no_profile_keeps_the_step_empty() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        drop_profile(&mut ws, step, 0);
        profile_edit(&mut ws, step);
        assert!(ws.profile_edit.is_none());
        assert!(picked(&ws, step).is_empty() && failed(&ws, step));
    }

    #[test]
    fn the_only_profiles_cross_outside_edit_starts_editing() {
        let (mut ws, step) = two_profiles();
        drop_profile(&mut ws, step, 0);
        assert_eq!(picked(&ws, step), [0]);
        assert!(ws.profile_edit.is_some());
    }

    #[test]
    fn one_of_two_profiles_goes_by_its_cross_outside_edit() {
        let (mut ws, step) = two_profiles();
        set_profiles(&mut ws, step, &[0, 1]);
        drop_profile(&mut ws, step, 0);
        assert_eq!(picked(&ws, step), [1]);
        assert!(ws.profile_edit.is_none());
    }

    #[test]
    fn a_shared_pills_cross_clears_only_while_editing() {
        let (mut ws, step) = two_profiles();
        set_profiles(&mut ws, step, &[0, 1]);
        drop_profile(&mut ws, step, usize::MAX);
        assert_eq!(picked(&ws, step), [0, 1]);
        assert!(ws.profile_edit.is_some());
        drop_profile(&mut ws, step, usize::MAX);
        assert!(picked(&ws, step).is_empty());
    }

    #[test]
    fn escape_with_no_profile_puts_the_step_back() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        drop_profile(&mut ws, step, 0);
        step_tool(&mut ws);
        ws.escape();
        assert_eq!(picked(&ws, step), [0]);
        assert!(!failed(&ws, step) && ws.history.open.is_none() && ws.profile_edit.is_none());
    }

    #[test]
    fn escape_while_editing_cancels_the_step() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        toggle_profile(&mut ws, 1);
        step_tool(&mut ws);
        ws.escape();
        assert_eq!(picked(&ws, step), [0]);
        assert!(ws.history.open.is_none() && ws.profile_edit.is_none());
    }

    #[test]
    fn undo_while_editing_brings_back_profile_and_handles() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        toggle_profile(&mut ws, 1);
        drop_profile(&mut ws, step, 0);
        step_tool(&mut ws);
        assert!(matches!(&ws.tool, Tool::Extrude(t) if matches!(t.target, Target::Region { region: 1, .. })), "{:?}", ws.tool);
        ws.run("undo", json!({})).unwrap();
        step_tool(&mut ws);
        assert_eq!(picked(&ws, step), [0, 1]);
        assert!(matches!(&ws.tool, Tool::Extrude(t) if matches!(t.target, Target::Region { region: 0, .. })), "{:?}", ws.tool);
    }

    /// One frame of the whole window, so what ends with a card has ended.
    fn frame(ws: &mut Workspace) {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = egui::Context::default().run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
    }

    #[test]
    fn return_while_editing_ends_the_picking_and_changes_nothing() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        toggle_profile(&mut ws, 1);
        step_tool(&mut ws);
        let (depth, params) = (ws.session.undo_depth(), ws.session.all_steps()[step].entries[0].params.clone());
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(ws.session.undo_depth(), depth, "no edit of its own");
        assert_eq!(ws.session.all_steps()[step].entries[0].params, params);
        assert!(ws.profile_edit.is_none(), "picking is done");
        assert_eq!(ws.history.open, Some(step), "the card stays, as with the row's Done");
    }

    #[test]
    fn return_while_editing_keeps_a_variable_distance() {
        let (mut s, sketch) = two_squares();
        s.execute("set_variable", &json!({"name": "h", "value": 10})).unwrap();
        s.execute("extrude", &json!({"sketch": sketch, "region": 0, "distance": "h", "result": "new"})).unwrap();
        s.active_sketch = None;
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        profile_edit(&mut ws, step);
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(ws.session.all_steps()[step].entries[0].params["distance"], json!("h"));
        assert!(ws.profile_edit.is_none() && ws.search.is_none());
    }

    #[test]
    fn return_with_no_profile_left_ends_the_picking_without_search() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        drop_profile(&mut ws, step, 0);
        step_tool(&mut ws);
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(ws.profile_edit.is_none() && ws.search.is_none());
    }

    #[test]
    fn undoing_the_step_itself_ends_the_picking() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        frame(&mut ws);
        assert!(ws.profile_edit.is_some());
        ws.run("undo", json!({})).unwrap();
        assert!(ws.session.all_steps().get(step).is_none());
        frame(&mut ws);
        assert!(ws.profile_edit.is_none());
    }

    #[test]
    fn escape_after_fix_on_the_open_step_puts_it_back() {
        let (mut ws, step) = two_profiles();
        profile_edit(&mut ws, step);
        drop_profile(&mut ws, step, 0);
        step_tool(&mut ws);
        fix(&mut ws, step);
        ws.escape();
        assert_eq!(picked(&ws, step), [0]);
    }

    #[test]
    fn a_revolve_steps_profile_is_replaced_not_removed() {
        let (mut s, sketch) = two_squares();
        s.execute("revolve", &json!({"sketch": sketch, "region": 0, "axis": "v"})).unwrap();
        s.active_sketch = None;
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        profile_edit(&mut ws, step);
        toggle_profile(&mut ws, 1);
        drop_profile(&mut ws, step, 0);
        let p = ws.session.all_steps()[step].entries[0].params.clone();
        assert!(p["region"] == json!(1) && p.get("regions").is_none(), "{p}");
        assert!(!failed(&ws, step) && ws.profile_edit.is_some());
    }

    /// #89: a fillet's Edge ▸ Edit... rolls the model back to before the fillet with its edge picked; another edge
    /// added and Done rebuild the fillet on both, as one step that a single undo takes back. Escape changes nothing.
    #[test]
    fn a_fillets_edges_are_picked_again() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Fillet edges");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 2})).unwrap();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let faces = |ws: &Workspace| ws.session.doc.bodies[0].mesh.triangle_faces.iter().max().map_or(0, |m| m + 1);
        let filleted = faces(&ws);
        ws.open_history_step(step);
        let depth = ws.session.undo_depth();

        // Escape: nothing changes.
        edge_begin(&mut ws, step);
        assert!(ws.edge_edit.is_some());
        assert!(faces(&ws) < filleted, "rolled back to the plain box: {} faces", faces(&ws));
        assert_eq!(ws.session.selection, vec![shapecraft_doc::Pick::Edge { body, edge: 0 }]);
        ws.escape();
        assert!(ws.edge_edit.is_none() && faces(&ws) == filleted && ws.session.undo_depth() == depth);
        assert_eq!(ws.history.open, Some(step));

        // Another edge, then Done.
        edge_begin(&mut ws, step);
        ws.edge_edit.as_mut().unwrap().edges.push(5);
        edge_end(&mut ws, true);
        assert!(ws.edge_edit.is_none() && !ws.session.at_breakpoint());
        let edges = ws.session.all_steps()[step].entries[0].params["edges"].clone();
        assert_eq!(edges, json!([0, 5]));
        assert!(faces(&ws) > filleted, "two edges rounded: {} faces", faces(&ws));
        assert_eq!(ws.session.undo_depth(), depth + 1, "one step");
        let _ = ws.run("undo", json!({}));
        assert_eq!(faces(&ws), filleted);
    }

    /// #115: an Extrude step opened from History comes up as the tool on the canvas; a pull edits the step, Cancel
    /// takes the edit back, Done keeps it.
    #[test]
    fn an_opened_extrude_step_is_pulled_on_the_canvas() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Step on canvas");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let top = |ws: &Workspace| ws.session.doc.bodies[0].mesh.positions.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
        for keep in [false, true] {
            ws.open_history_step(step);
            step_tool(&mut ws);
            let Tool::Extrude(t) = &ws.tool else { panic!("no tool: {:?}", ws.tool) };
            assert_eq!(t.step.map(|s| s.0), Some(step));
            assert!((t.distance - 10.0).abs() < 1e-9);
            let t = ExtrudeTool { distance: 15.0, ..t.clone() };
            ws.apply_extrude(&t);
            assert!((top(&ws) - 15.0).abs() < 1e-4, "pulled to 15: {}", top(&ws));
            if keep {
                ws.finish_live();
                assert!((top(&ws) - 15.0).abs() < 1e-4);
            } else {
                ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
                assert!((top(&ws) - 10.0).abs() < 1e-4, "Cancel takes it back: {}", top(&ws));
            }
            assert!(matches!(ws.tool, Tool::Idle) && ws.history.open.is_none());
        }
    }

    /// A 20 × 20 profile pulled 10 with a draft of 5, its step opened on the canvas.
    fn opened_with_draft(kernel: Arc<dyn shapecraft_kernel::Kernel>) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(kernel, "Draft step");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "draft": 5, "result": "new"}))
            .unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        (ws, step)
    }

    fn extrude_tool(ws: &Workspace) -> ExtrudeTool {
        let Tool::Extrude(t) = &ws.tool else { panic!("no extrude tool: {:?}", ws.tool) };
        t.clone()
    }

    /// The step's distance and draft.
    fn pull_of(ws: &Workspace, step: usize) -> (f64, f64) {
        let p = &ws.session.all_steps()[step].entries[0].params;
        (p["distance"].as_f64().unwrap(), p["draft"].as_f64().unwrap())
    }

    #[test]
    fn an_opened_step_brings_its_draft() {
        let (ws, _) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        assert_eq!(extrude_tool(&ws).draft, 5.0);
    }

    #[test]
    fn return_keeps_a_pull_and_closes_the_card() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        let t = ExtrudeTool { distance: 15.0, draft_active: false, ..extrude_tool(&ws) };
        assert!(ws.apply_extrude(&t));
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(pull_of(&ws, step), (15.0, 5.0));
        assert!(matches!(ws.tool, Tool::Idle) && ws.history.open.is_none());
    }

    #[test]
    fn return_on_a_typed_value_applies_it_and_keeps_the_card() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        ws.numeric = Some("12".into());
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(pull_of(&ws, step).0, 12.0);
        assert_eq!(ws.history.open, Some(step), "the first Return only takes the value");
        ws.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(ws.history.open.is_none(), "the second closes the card");
    }

    /// Return typed into a card field saves the field; the same Return doesn't also close the card.
    #[test]
    fn return_in_a_card_field_saves_it_and_keeps_the_card() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        let ctx = egui::Context::default();
        let frame = |ws: &mut Workspace, events: Vec<egui::Event>| {
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        frame(&mut ws, Vec::new());
        assert!(ws.card.edit("distance"));
        frame(&mut ws, Vec::new());
        frame(&mut ws, vec![egui::Event::Text("12".into())]);
        let enter =
            egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut ws, vec![enter]);
        frame(&mut ws, Vec::new());
        assert_eq!(pull_of(&ws, step).0, 12.0);
        assert_eq!(ws.history.open, Some(step), "the card stays");
        assert!(ws.search.is_none());
    }

    /// A value typed in the card and saved with Return, then Escape: the step goes back to how it was opened.
    #[test]
    fn escape_after_return_in_a_card_field_takes_the_value_back() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        let ctx = egui::Context::default();
        let frame = |ws: &mut Workspace, events: Vec<egui::Event>| {
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| ws.ui(ui, None));
            out.textures_delta.clear();
        };
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut ws, Vec::new());
        assert!(ws.card.edit("distance"));
        frame(&mut ws, Vec::new());
        frame(&mut ws, vec![egui::Event::Text("12".into())]);
        frame(&mut ws, vec![key(egui::Key::Enter)]);
        frame(&mut ws, Vec::new());
        assert_eq!(pull_of(&ws, step).0, 12.0, "Return saved it");
        frame(&mut ws, vec![key(egui::Key::Escape)]);
        frame(&mut ws, Vec::new());
        assert_eq!(pull_of(&ws, step), (10.0, 5.0));
        assert_eq!(ws.history.open, None, "the card closes");
    }

    /// A step that opens as a card only (no tool on the canvas): Escape takes its card edits back too.
    #[test]
    fn escape_takes_back_a_card_only_steps_edits() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        ws.tool = Tool::Idle;
        ws.card.step_tool_for = Some((step, u64::MAX));
        apply(&mut ws, Source::Step(step), "distance", json!(12));
        apply(&mut ws, Source::Step(step), "draft", json!(2));
        assert_eq!(pull_of(&ws, step), (12.0, 2.0));
        ws.escape();
        assert_eq!(pull_of(&ws, step), (10.0, 5.0));
        assert_eq!(ws.history.open, None);
    }

    /// The canvas tool lets go and comes back while the card is open (picking the profile again takes over from it):
    /// Escape still goes back to how the step was opened.
    #[test]
    fn escape_takes_back_edits_from_before_the_tool_came_back() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        apply(&mut ws, Source::Step(step), "distance", json!(12));
        ws.tool = Tool::Idle;
        step_tool(&mut ws);
        assert!(ws.tool.opened_step().is_some(), "the tool is back");
        ws.escape();
        assert_eq!(pull_of(&ws, step), (10.0, 5.0));
        assert_eq!(ws.history.open, None);
    }

    #[test]
    fn a_draft_typed_as_an_expression_still_opens_the_step() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        apply(&mut ws, Source::Step(step), "draft", json!("4 + 3"));
        step_tool(&mut ws);
        assert_eq!(extrude_tool(&ws).draft, 7.0, "the handle follows");
        ws.finish_live();
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(extrude_tool(&ws).draft, 7.0);
        let t = ExtrudeTool { distance: 15.0, ..extrude_tool(&ws) };
        assert!(ws.apply_extrude(&t));
        assert_eq!(ws.session.all_steps()[step].entries[0].params["draft"], json!("4 + 3"), "a pull keeps the expression");
    }

    #[test]
    fn the_canvas_changes_only_the_value_it_worked_on() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        // (Each time the tool's other value is off, to show it isn't sent.)
        let t = ExtrudeTool { draft: -10.0, draft_active: true, distance: 11.0, ..extrude_tool(&ws) };
        assert!(ws.apply_extrude(&t));
        assert_eq!(pull_of(&ws, step), (10.0, -10.0));
        let t = ExtrudeTool { distance: 15.0, draft: 1.0, draft_active: false, ..extrude_tool(&ws) };
        assert!(ws.apply_extrude(&t));
        assert_eq!(pull_of(&ws, step), (15.0, -10.0));
        let t = ExtrudeTool { draft: 0.0, draft_active: true, ..extrude_tool(&ws) };
        assert!(ws.apply_extrude(&t));
        assert_eq!(pull_of(&ws, step), (15.0, 0.0), "back to straight walls");
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        assert_eq!(pull_of(&ws, step), (10.0, 5.0), "Cancel takes it all back");
    }

    #[test]
    fn a_typed_draft_the_step_cant_take_leaves_the_handle() {
        // (The Rust kernel refuses a draft that closes the profile.)
        let (mut ws, step) = opened_with_draft(shapecraft_kernels::make("rust").unwrap());
        ws.tool = Tool::Extrude(ExtrudeTool { draft_active: true, ..extrude_tool(&ws) });
        ws.numeric = Some("60".into());
        ws.commit_tool();
        step_tool(&mut ws);
        assert_eq!(extrude_tool(&ws).draft, 5.0);
        assert_eq!(pull_of(&ws, step), (10.0, 5.0));
    }

    /// A step that takes long to rebuild lands later: the handle shows the new angle meanwhile and after, so Return
    /// doesn't put the old one back.
    #[test]
    fn a_draft_that_lands_later_stays() {
        let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
        ws.heavy_wait = std::time::Duration::ZERO;
        let land = |ws: &mut Workspace| {
            assert!(ws.working.is_some(), "it goes on in the background");
            step_tool(ws);
            let meanwhile = extrude_tool(ws).draft;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while ws.poll_working(&egui::Context::default()) && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            step_tool(ws);
            meanwhile
        };
        ws.tool = Tool::Extrude(ExtrudeTool { draft_active: true, ..extrude_tool(&ws) });
        ws.numeric = Some("20".into());
        ws.commit_tool();
        assert_eq!(land(&mut ws), 20.0, "no jump back while it works");
        assert_eq!((extrude_tool(&ws).draft, pull_of(&ws, step).1), (20.0, 20.0));
        ws.commit_tool();
        land(&mut ws);
        assert_eq!(pull_of(&ws, step).1, 20.0, "Return keeps it");
        apply(&mut ws, Source::Step(step), "draft", json!(12));
        land(&mut ws);
        assert_eq!((extrude_tool(&ws).draft, pull_of(&ws, step).1), (12.0, 12.0), "the card's too");
        apply(&mut ws, Source::Step(step), "distance", json!(14));
        land(&mut ws);
        assert_eq!((extrude_tool(&ws).distance, pull_of(&ws, step).0), (14.0, 14.0), "and the card's distance");
        ws.commit_tool();
        land(&mut ws);
        assert_eq!(pull_of(&ws, step).0, 14.0, "Return keeps it");
    }

    /// The running tool's card: a draft that can't be built leaves the handle, so the next pull works.
    #[test]
    fn a_draft_the_card_is_refused_leaves_the_handle() {
        let mut s = shapecraft_engine::Session::new(shapecraft_kernels::make("rust").unwrap(), "Refused draft");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        let sketch = s.active_sketch.take().unwrap();
        s.selection = vec![shapecraft_doc::Pick::Region { sketch, region: 0 }];
        let t = ExtrudeTool { distance: 10.0, ..ExtrudeTool::from_selection(&s, None).unwrap() };
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        assert!(ws.apply_extrude(&t));
        for (asked, shown) in [(5, 5.0), (60, 5.0)] {
            let t = Box::new(extrude_tool(&ws));
            apply(&mut ws, Source::Tool(t), "draft", json!(asked));
            assert_eq!(extrude_tool(&ws).draft, shown, "asked for {asked}");
        }
        let t = ExtrudeTool { distance: 11.0, ..extrude_tool(&ws) };
        assert!(ws.apply_extrude(&t));
    }

    #[test]
    fn the_cards_draft_moves_the_handle() {
        let (mut ws, step) = opened_with_draft(shapecraft_kernels::make("rust").unwrap());
        apply(&mut ws, Source::Step(step), "draft", json!(8));
        step_tool(&mut ws);
        assert_eq!((extrude_tool(&ws).draft, pull_of(&ws, step).1), (8.0, 8.0));
        apply(&mut ws, Source::Step(step), "draft", json!(60));
        step_tool(&mut ws);
        assert_eq!((extrude_tool(&ws).draft, pull_of(&ws, step).1), (8.0, 8.0), "one that can't be built moves nothing");
    }

    /// The number the step's card shows for `key`.
    fn card_value(ws: &Workspace, step: usize, key: &str) -> Option<f64> {
        step_rows(ws, step)?.1.into_iter().find_map(|r| match r {
            Row::Number(_, k, _, v, _) if k == key => Some(v),
            _ => None,
        })
    }

    /// While an opened Extrude's distance handle is held, the card's Distance shows the pull.
    #[test]
    fn the_cards_distance_follows_a_held_handle() {
        let (mut ws, step) = opened_with_draft(shapecraft_kernels::make("rust").unwrap());
        step_tool(&mut ws);
        let start = extrude_tool(&ws).distance;
        ws.tool = Tool::Extrude(ExtrudeTool { distance: 23.0, dragging: Some((egui::pos2(0.0, 0.0), start)), ..extrude_tool(&ws) });
        assert_eq!(card_value(&ws, step, "distance"), Some(23.0), "the pull shows while held");
        assert_eq!(pull_of(&ws, step).0, start, "nothing committed while held");
    }

    /// While an opened Extrude's draft handle is held, the card's Draft Angle shows it.
    #[test]
    fn the_cards_draft_follows_a_held_handle() {
        let (mut ws, step) = opened_with_draft(shapecraft_kernels::make("rust").unwrap());
        step_tool(&mut ws);
        let start = extrude_tool(&ws).draft;
        ws.tool = Tool::Extrude(ExtrudeTool { draft: 12.0, drafting: Some((egui::pos2(0.0, 0.0), start)), ..extrude_tool(&ws) });
        assert_eq!(card_value(&ws, step, "draft"), Some(12.0), "the draft shows while held");
        assert_eq!(pull_of(&ws, step).1, start, "nothing committed while held");
    }

    #[test]
    fn the_cards_distance_moves_the_handle() {
        let (mut ws, step) = opened_with_draft(shapecraft_kernels::make("rust").unwrap());
        apply(&mut ws, Source::Step(step), "distance", json!(15));
        step_tool(&mut ws);
        assert_eq!((extrude_tool(&ws).distance, pull_of(&ws, step).0), (15.0, 15.0));
        apply(&mut ws, Source::Step(step), "distance", json!(0));
        step_tool(&mut ws);
        assert_eq!((extrude_tool(&ws).distance, pull_of(&ws, step).0), (15.0, 15.0), "one that can't be built moves nothing");
    }

    /// A distance typed into the card and finished with Return stays: Return doesn't also finish the canvas tool with
    /// the value it had.
    #[test]
    fn a_distance_typed_in_the_card_stays_after_return() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut ws, step) = opened_with_draft(Arc::new(shapecraft_kernel_occt::OcctKernel::new()));
            let ctx = egui::Context::default();
            let run = |ws: &mut Workspace, events: Vec<egui::Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
                out.textures_delta.clear();
            };
            run(&mut ws, Vec::new());
            ws.card.editing = Some(("distance", "15".into(), true));
            run(&mut ws, Vec::new());
            let enter = [true, false]
                .map(|pressed| egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .to_vec();
            run(&mut ws, enter);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while ws.poll_working(&ctx) && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            run(&mut ws, Vec::new());
            let _ = tx.send((pull_of(&ws, step).0, extrude_tool(&ws).distance));
        });
        let (pulled, handle) = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("frames kept running");
        assert_eq!(pulled, 15.0, "the step keeps the typed distance");
        assert_eq!(handle, 15.0, "and the handle shows it");
    }

    /// A running Extrude's card: a distance typed and finished with Return applies it and finishes the tool, as Done.
    #[test]
    fn return_in_a_running_tools_card_applies_and_finishes() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Running card");
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
            let sketch = s.active_sketch.take().unwrap();
            s.selection = vec![shapecraft_doc::Pick::Region { sketch, region: 0 }];
            let t = ExtrudeTool { distance: 10.0, ..ExtrudeTool::from_selection(&s, None).unwrap() };
            let mut ws = Workspace::new(s, crate::settings::Settings::default());
            ws.tool = Tool::Extrude(t.clone());
            assert!(ws.apply_extrude(&t));
            ws.options_menu = Some(egui::pos2(400.0, 300.0));
            let ctx = egui::Context::default();
            let run = |ws: &mut Workspace, events: Vec<egui::Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
                out.textures_delta.clear();
            };
            run(&mut ws, Vec::new());
            ws.card.editing = Some(("distance", "12".into(), true));
            run(&mut ws, Vec::new());
            let enter = [true, false]
                .map(|pressed| egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .to_vec();
            run(&mut ws, enter);
            run(&mut ws, Vec::new());
            let last = ws.session.all_steps().last().map(|h| h.entries[0].params["distance"].as_f64());
            let _ = tx.send((matches!(ws.tool, Tool::Idle), last));
        });
        let (idle, last) = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("the frame thread finished");
        assert_eq!(last, Some(Some(12.0)), "Return applied the typed distance");
        assert!(idle, "and finished the tool");
    }

    #[test]
    fn a_dragged_arrow_keeps_its_distance() {
        let (mut ws, step) = opened_with_draft(shapecraft_kernels::make("rust").unwrap());
        ws.tool = Tool::Extrude(ExtrudeTool { distance: 13.0, dragging: Some((egui::pos2(0.0, 0.0), 10.0)), ..extrude_tool(&ws) });
        step_tool(&mut ws);
        assert_eq!((extrude_tool(&ws).distance, pull_of(&ws, step).0), (13.0, 10.0), "the drag isn't pulled back");
    }

    /// #115 (follow-up): while an Extrude step is open, the view shows each pull as it lands, and after a Cancel the
    /// next step opened (a Fillet) comes up on the canvas too.
    #[test]
    fn a_pulled_step_shows_and_the_next_step_still_opens() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Steps in a row");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 2})).unwrap();
        s.selection.clear();
        let fillet = s.all_steps().len() - 1;
        let extrude = fillet - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let top = |d: &shapecraft_doc::Document| d.bodies[0].mesh.positions.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
        ws.open_history_step(extrude);
        step_tool(&mut ws);
        ws.update_preview();
        let Tool::Extrude(t) = &ws.tool else { panic!("no extrude tool: {:?}", ws.tool) };
        let t = ExtrudeTool { distance: 15.0, ..t.clone() };
        ws.apply_extrude(&t);
        ws.update_preview();
        assert!((top(&ws.shown_doc()) - 15.0).abs() < 1e-4, "the view shows the pull: {}", top(&ws.shown_doc()));
        ws.escape();
        assert!((top(&ws.session.doc) - 10.0).abs() < 1e-4, "Cancel takes it back");
        ws.open_history_step(fillet);
        step_tool(&mut ws);
        assert!(matches!(&ws.tool, Tool::Fillet(f) if f.step.map(|s| s.0) == Some(fillet)), "the fillet opens: {:?}", ws.tool);
    }

    /// A 20×20 box extruded 10 with a fillet after it; the Extrude opened from History. Returns its step.
    fn extrude_opened() -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Pull");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 2})).unwrap();
        s.selection.clear();
        let extrude = s.all_steps().len() - 2;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(extrude);
        step_tool(&mut ws);
        (ws, extrude)
    }

    fn top(d: &shapecraft_doc::Document) -> f32 {
        d.bodies[0].mesh.positions.iter().map(|p| p[2]).fold(f32::MIN, f32::max)
    }

    fn body_volume(ws: &Workspace, d: &shapecraft_doc::Document) -> f64 {
        ws.session.kernel.mass_props(&d.bodies[0].shape).unwrap().volume
    }

    /// Frames go by until no step preview is still being worked out.
    fn settle(ws: &mut Workspace) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            ws.now += 0.1;
            ws.update_preview();
            if !ws.preview_pending() || std::time::Instant::now() > until {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn finish_working(ws: &mut Workspace) {
        let ctx = egui::Context::default();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while ws.poll_working(&ctx) && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn hold(t: ExtrudeTool, distance: f64) -> Tool {
        Tool::Extrude(ExtrudeTool { distance, dragging: Some((pos2(0.0, 0.0), 10.0)), ..t })
    }

    #[test]
    fn step_edit_sends_what_release_sends() {
        let (mut ws, extrude) = extrude_opened();
        let t = ExtrudeTool { distance: 15.0, ..extrude_tool(&ws) };
        ws.tool = Tool::Extrude(t.clone());
        assert_eq!(ws.tool.step_edit(), Some((extrude, json!({"distance": 15.0}))));
        ws.tool = Tool::Extrude(ExtrudeTool { draft_active: true, draft: 5.0, ..t });
        assert_eq!(ws.tool.step_edit(), Some((extrude, json!({"draft": 5.0}))));
        ws.tool = Tool::Idle;
        assert_eq!(ws.tool.step_edit(), None);
    }

    /// Pulling an Extrude opened from History shows the pull before release; release is one undo step.
    #[test]
    fn a_held_history_extrude_shows_the_pull_before_release() {
        let (mut ws, _) = extrude_opened();
        let undo = ws.session.undo_depth();
        ws.tool = hold(extrude_tool(&ws), 15.0);
        settle(&mut ws);
        assert!((top(&ws.shown_doc()) - 15.0).abs() < 1e-4, "the pull shows: {}", top(&ws.shown_doc()));
        assert!((top(&ws.session.doc) - 10.0).abs() < 1e-4, "nothing committed while held");
        ws.tool = hold(extrude_tool(&ws), 16.0);
        settle(&mut ws);
        assert!((top(&ws.shown_doc()) - 16.0).abs() < 1e-4, "the next pull shows: {}", top(&ws.shown_doc()));
        assert_eq!(ws.session.undo_depth(), undo);
        let t = ExtrudeTool { dragging: None, ..extrude_tool(&ws) };
        ws.tool = Tool::Extrude(t.clone());
        assert!(ws.apply_extrude(&t));
        finish_working(&mut ws);
        assert_eq!(ws.session.undo_depth(), undo + 1, "the whole pull is one undo step");
        assert!((top(&ws.session.doc) - 16.0).abs() < 1e-4);
        ws.session.execute("undo", &json!({})).unwrap();
        assert!((top(&ws.session.doc) - 10.0).abs() < 1e-4);
    }

    /// The highest point of the green the view would draw.
    fn green_top(ws: &Workspace) -> Option<f64> {
        ws.shown_look().map(|(_, l)| l.made.iter().flatten().fold(f64::MIN, |h, p| h.max(p.z)))
    }

    /// The opened Extrude in History, its look worked out, held at 15.
    fn held_at_15() -> (Workspace, usize) {
        let (mut ws, extrude) = extrude_opened();
        ws.show_history = true;
        ws.refresh_step_look(&egui::Context::default());
        assert!((green_top(&ws).unwrap() - 10.0).abs() < 1e-3, "green before the pull: {:?}", green_top(&ws));
        ws.tool = hold(extrude_tool(&ws), 15.0);
        settle(&mut ws);
        (ws, extrude)
    }

    /// Pulling an Extrude opened from History: its green follows the pull before release.
    #[test]
    fn a_held_history_extrude_tints_the_pull_green() {
        let (ws, extrude) = held_at_15();
        assert_eq!(ws.shown_look().map(|(s, _)| s), Some(extrude));
        assert!((green_top(&ws).unwrap() - 15.0).abs() < 1e-3, "the green follows the pull: {:?}", green_top(&ws));
        assert!((top(&ws.session.doc) - 10.0).abs() < 1e-4, "nothing committed while held");
    }

    /// A pull whose rebuild fails keeps the green from before it.
    #[test]
    fn a_failed_pull_keeps_the_green_from_before() {
        let (mut ws, _) = held_at_15();
        let p = ws.preview.take().unwrap();
        ws.preview =
            Some(crate::workspace::Preview::new(p.key, p.computed_at, Err(shapecraft_engine::EngineError::BadParams("no".into()))));
        assert!((green_top(&ws).unwrap() - 10.0).abs() < 1e-3, "the green from before: {:?}", green_top(&ws));
    }

    /// Another History row hovered mid-pull shows that row, not the pulled step.
    #[test]
    fn hovering_another_step_mid_pull_shows_that_step() {
        let (mut ws, extrude) = held_at_15();
        ws.history.hovered = Some((extrude + 1, ws.now));
        ws.refresh_step_look(&egui::Context::default());
        assert_ne!(ws.shown_look().map(|(s, _)| s), Some(extrude));
    }

    /// A new step preview waits 80 ms after the last one landed.
    #[test]
    fn step_previews_wait_80_ms() {
        let (mut ws, _) = extrude_opened();
        ws.tool = hold(extrude_tool(&ws), 15.0);
        settle(&mut ws);
        let landed = ws.now;
        ws.tool = hold(extrude_tool(&ws), 16.0);
        ws.now = landed + 0.05;
        ws.update_preview();
        assert!((top(&ws.shown_doc()) - 15.0).abs() < 1e-4, "too soon: {}", top(&ws.shown_doc()));
        ws.now = landed + 0.09;
        ws.update_preview();
        while ws.preview_pending() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            ws.update_preview();
        }
        assert!((top(&ws.shown_doc()) - 16.0).abs() < 1e-4, "after 80 ms: {}", top(&ws.shown_doc()));
    }

    /// A pull held back by the 80 ms gap keeps frames coming, so the model catches up while the pointer rests.
    #[test]
    fn a_held_back_step_preview_keeps_frames_coming() {
        let (mut ws, _) = extrude_opened();
        ws.tool = hold(extrude_tool(&ws), 15.0);
        settle(&mut ws);
        let landed = ws.now;
        ws.tool = hold(extrude_tool(&ws), 16.0);
        ws.now = landed + 0.05;
        ws.update_preview();
        assert!(ws.preview_pending(), "a frame is asked for once the gap is over");
        let t = ExtrudeTool { dragging: None, ..extrude_tool(&ws) };
        ws.tool = Tool::Extrude(t);
        ws.update_preview();
        assert!(!ws.preview_pending(), "let go, nothing is due");
    }

    #[test]
    fn a_held_history_fillet_and_shell_show_the_pull() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Pull");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 2})).unwrap();
        let top_face = (0..s.kernel.face_count(&s.doc.bodies[0].shape).unwrap())
            .find(|&f| s.kernel.face_plane(&s.doc.bodies[0].shape, f).unwrap().is_some_and(|p| p.normal.z > 0.99))
            .unwrap();
        s.execute("shell", &json!({"body": body.0, "faces": [top_face], "thickness": 1})).unwrap();
        s.selection.clear();
        let steps = s.all_steps().len();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());

        ws.open_history_step(steps - 2);
        step_tool(&mut ws);
        let Tool::Fillet(f) = ws.tool.clone() else { panic!("no fillet tool: {:?}", ws.tool) };
        ws.tool = Tool::Fillet(FilletTool { radius: 3.0, dragging: Some((pos2(0.0, 0.0), 2.0)), ..f.clone() });
        settle(&mut ws);
        let (shown, now) = (body_volume(&ws, &ws.shown_doc()), body_volume(&ws, &ws.session.doc));
        assert!(shown < now - 1e-3, "a bigger fillet shows: {shown} vs {now}");
        ws.tool = Tool::Fillet(FilletTool { radius: 50.0, dragging: Some((pos2(0.0, 0.0), 2.0)), ..f });
        settle(&mut ws);
        assert!(ws.has_live_preview(), "past the limit, the biggest that worked shows");
        ws.escape();

        ws.open_history_step(steps - 1);
        step_tool(&mut ws);
        let Tool::Shell(sh) = ws.tool.clone() else { panic!("no shell tool: {:?}", ws.tool) };
        ws.tool = Tool::Shell(crate::workspace::tools::ShellTool { thickness: 2.0, dragging: Some((pos2(0.0, 0.0), 1.0)), ..sh });
        settle(&mut ws);
        let (shown, now) = (body_volume(&ws, &ws.shown_doc()), body_volume(&ws, &ws.session.doc));
        assert!(shown > now + 1e-3, "a thicker shell shows: {shown} vs {now}");
    }

    /// A release that rebuilds in the background keeps the pull on screen until it lands, and grabbing the handle
    /// meanwhile starts no other rebuild.
    #[test]
    fn a_release_rebuilding_keeps_the_pull_shown() {
        let (mut ws, _) = extrude_opened();
        ws.tool = hold(extrude_tool(&ws), 15.0);
        settle(&mut ws);
        ws.heavy_wait = std::time::Duration::ZERO;
        let t = ExtrudeTool { dragging: None, ..extrude_tool(&ws) };
        ws.tool = Tool::Extrude(t.clone());
        assert!(ws.apply_extrude(&t));
        assert!(ws.working.is_some(), "the release rebuilds in the background");
        ws.update_preview();
        assert!((top(&ws.shown_doc()) - 15.0).abs() < 1e-4, "the pull stays shown: {}", top(&ws.shown_doc()));
        ws.tool = hold(extrude_tool(&ws), 17.0);
        ws.now += 1.0;
        ws.update_preview();
        assert!(!ws.preview_pending(), "no rebuild starts meanwhile");
        assert!((top(&ws.shown_doc()) - 15.0).abs() < 1e-4, "{}", top(&ws.shown_doc()));
        finish_working(&mut ws);
        ws.tool = Tool::Extrude(ExtrudeTool { dragging: None, ..extrude_tool(&ws) });
        ws.update_preview();
        assert!(ws.preview.is_none());
        assert!((top(&ws.session.doc) - 15.0).abs() < 1e-4, "{}", top(&ws.session.doc));
    }

    #[test]
    fn cancel_mid_pull_shows_the_step_as_it_was() {
        let (mut ws, _) = extrude_opened();
        ws.tool = hold(extrude_tool(&ws), 15.0);
        ws.update_preview();
        ws.escape();
        settle(&mut ws);
        assert!(ws.preview.is_none() && ws.preview_job.is_none());
        assert!((top(&ws.shown_doc()) - 10.0).abs() < 1e-4, "{}", top(&ws.shown_doc()));
    }

    /// #115: in a project just opened (nothing rebuilt yet this session), Fillet and Shell steps still come up on
    /// the canvas with their arrows.
    #[test]
    fn steps_open_on_the_canvas_in_a_project_just_opened() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Opened");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 2})).unwrap();
        let top = (0..s.kernel.face_count(&s.doc.bodies[0].shape).unwrap())
            .find(|&f| s.kernel.face_plane(&s.doc.bodies[0].shape, f).unwrap().is_some_and(|p| p.normal.z > 0.99))
            .unwrap();
        s.execute("shell", &json!({"body": body.0, "faces": [top], "thickness": 1})).unwrap();
        let steps = s.all_steps().len();
        let opened = shapecraft_engine::Session::with_document(s.kernel.clone(), s.doc.clone(), None);
        let mut ws = Workspace::new(opened, crate::settings::Settings::default());
        ws.open_history_step(steps - 2);
        step_tool(&mut ws);
        assert!(matches!(&ws.tool, Tool::Fillet(_)), "the fillet opens: {:?}", ws.tool);
        ws.escape();
        ws.open_history_step(steps - 1);
        step_tool(&mut ws);
        assert!(matches!(&ws.tool, Tool::Shell(_)), "the shell opens: {:?}", ws.tool);
    }

    /// A Fillet step opened from History comes up on the canvas too: its edges from the model before it, its radius;
    /// a pull edits the step, Cancel takes it back.
    #[test]
    fn an_opened_fillet_step_is_pulled_on_the_canvas() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Fillet on canvas");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("fillet", &json!({"body": body.0, "edges": [0], "radius": 2})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let volume = |ws: &mut Workspace| {
            let v = ws.session.execute("inspect", &json!({})).unwrap().value;
            v["bodies"].as_array().unwrap().iter().map(|b| b["volume_mm3"].as_f64().unwrap()).sum::<f64>()
        };
        let v2 = volume(&mut ws);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let Tool::Fillet(t) = &ws.tool else { panic!("no tool: {:?}", ws.tool) };
        assert_eq!(t.step.map(|s| s.0), Some(step));
        assert_eq!(t.edges, vec![0]);
        assert!((t.radius - 2.0).abs() < 1e-9 && !t.chamfer);
        assert!(!t.lines.is_empty(), "the edge is drawn where it was");
        let t = FilletTool { radius: 4.0, ..t.clone() };
        ws.apply_fillet(&t);
        let v4 = volume(&mut ws);
        assert!(v4 < v2 - 1.0, "a bigger round takes more: {v2} → {v4}");
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        assert!((volume(&mut ws) - v2).abs() < 1e-6, "Cancel takes it back");
    }

    /// A Shell step opened from History: its thickness arrow on the canvas; a new thickness edits the step.
    #[test]
    fn an_opened_shell_step_is_pulled_on_the_canvas() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Shell on canvas");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        let top = s.execute("inspect", &json!({})).unwrap().value["bodies"][0]["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["normal"][2].as_f64() == Some(1.0))
            .unwrap()["face"]
            .clone();
        s.execute("shell", &json!({"body": body.0, "faces": [top], "thickness": 2})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let volume = |ws: &mut Workspace| {
            let v = ws.session.execute("inspect", &json!({})).unwrap().value;
            v["bodies"].as_array().unwrap().iter().map(|b| b["volume_mm3"].as_f64().unwrap()).sum::<f64>()
        };
        let v2 = volume(&mut ws);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let Tool::Shell(t) = &ws.tool else { panic!("no tool: {:?}", ws.tool) };
        assert!((t.thickness - 2.0).abs() < 1e-9 && t.step.is_some());
        ws.tool = Tool::Shell(super::super::tools::ShellTool { thickness: 3.0, ..t.clone() });
        ws.commit_tool();
        assert!(volume(&mut ws) > v2 + 1.0, "thicker walls");
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        assert!((volume(&mut ws) - v2).abs() < 1e-6, "Cancel takes it back");
    }

    /// A Chamfer step's card: Type switches it to Two-Distance (both sides start equal) and back.
    #[test]
    fn a_chamfer_steps_card_switches_its_type() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Chamfer card");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("chamfer", &json!({"body": body.0, "edges": [0], "distance": 2})).unwrap();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let (title, rows, _) = step_rows(&ws, step).unwrap();
        assert!(title.contains("Chamfer"), "{title}");
        assert!(rows.iter().any(|r| matches!(r, Row::Choice("Type", ..))));
        apply(&mut ws, Source::Step(step), "type", json!("two"));
        let p = ws.session.all_steps()[step].entries[0].params.clone();
        assert_eq!(p["distance2"], json!(2.0), "{p}");
        assert!(ws.session.all_steps()[step].error.is_none());
        apply(&mut ws, Source::Step(step), "distance2", json!(4.0));
        assert!(ws.session.all_steps()[step].error.is_none(), "{:?}", ws.session.all_steps()[step].error);
        apply(&mut ws, Source::Step(step), "type", json!("equal"));
        assert!(ws.session.all_steps()[step].entries[0].params.get("distance2").is_none_or(Value::is_null));
    }

    /// A cut step's Subtract From lists the bodies it cut; × starts over from none, Done refuses an empty list and
    /// otherwise names the picked bodies in the step; Escape ends the picking, then closes the card.
    #[test]
    fn subtract_from_picks_the_bodies_a_cut_works_on() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Cut");
        for (a, b) in [(0, 10), (20, 30)] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": [a, 0], "opposite": [b, 10]})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
        }
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [-5, -5], "opposite": [35, 15]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5, "result": "subtract"})).unwrap();
        let step = s.doc.history.len() - 1;
        let (first, second) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        // The cut found both bodies on its own.
        assert_eq!(cut_list(&ws, step).map(|l| l.len()), Some(2));
        // × starts from nothing: Done refuses until a body is picked.
        cut_begin(&mut ws, step, true);
        cut_done(&mut ws, step);
        assert!(ws.cut_edit.is_some(), "an empty list is refused");
        ws.cut_edit.as_mut().unwrap().1.push(second);
        cut_done(&mut ws, step);
        assert!(ws.cut_edit.is_none());
        assert_eq!(cut_list(&ws, step), Some(vec![second]));
        let volume = |ws: &Workspace, id: ItemId| ws.session.kernel.mass_props(&ws.session.doc.body(id).unwrap().shape).unwrap().volume;
        assert!((volume(&ws, first) - 1000.0).abs() < 1e-6, "the first body is no longer cut");
        assert!((volume(&ws, second) - 500.0).abs() < 1e-6);
        // Escape ends the picking, then closes the step's card.
        cut_begin(&mut ws, step, false);
        ws.escape();
        assert!(ws.cut_edit.is_none() && ws.history.open == Some(step));
        ws.escape();
        assert!(ws.history.open.is_none());
    }

    /// A box, and over it a circle extruded 5 mm as a new body; the circle's Extrude step is opened from History.
    /// Returns the workspace, that step, the box and the box's top face (z = 10).
    fn to_object_scene() -> (Workspace, usize, ItemId, u32) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "To Object");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
        let boxb = s.doc.bodies[0].id;
        s.execute("sketch", &json!({"origin": [0, 0, 30], "normal": [0, 0, 1], "x_dir": [1, 0, 0]})).unwrap();
        s.execute("circle", &json!({"center": [10, 5], "radius": 3})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5, "result": "new"})).unwrap();
        let step = s.all_steps().len() - 1;
        let shape = s.doc.body(boxb).unwrap().shape.clone();
        let top = (0..6u32)
            .find(|&f| {
                s.kernel
                    .face_plane(&shape, f)
                    .ok()
                    .flatten()
                    .is_some_and(|fp| (fp.origin.z - 10.0).abs() < 1e-6 && fp.normal.z.abs() > 0.99)
            })
            .unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        (ws, step, boxb, top)
    }

    /// An Extrude step's Extent ▸ To Object is picked from its card: the To Object row and its Done show while
    /// picking, the chip names the face, and Done rebuilds the step up to it as one undo step.
    #[test]
    fn an_extrude_steps_to_object_is_picked_from_its_card() {
        let (mut ws, step, boxb, top) = to_object_scene();
        let depth = ws.session.undo_depth();
        apply(&mut ws, Source::Step(step), "extent", json!("to_object"));
        let at = ws.pick_edit.as_ref().unwrap().step;
        let (_, rows, _) = step_rows(&ws, at).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Choice("Extent", _, "To Object", _))));
        assert!(rows.iter().any(|r| matches!(r, Row::Picks("To Object", _, 0))));
        assert!(!rows.iter().any(|r| matches!(r, Row::Number("Distance", ..))));
        step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body: boxb, face: top }));
        let (_, rows, _) = step_rows(&ws, at).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Picks("To Object", "face", 1))));
        step_picks::end(&mut ws, true);
        let p = ws.session.all_steps()[step].entries[0].params.clone();
        assert_eq!(p["extent"], json!("to_object"));
        assert_eq!(p["to"], json!({"body": boxb.0, "face": top}));
        // The cylinder now runs from the box's top (z = 10) up to its sketch (z = 30).
        let cyl = ws.session.doc.bodies.iter().find(|b| b.id != boxb).unwrap();
        let bb = ws.session.kernel.bounds(&cyl.shape).unwrap();
        assert!((bb.min.z - 10.0).abs() < 1e-6 && (bb.max.z - 30.0).abs() < 1e-6, "{bb:?}");
        assert_eq!(ws.session.undo_depth(), depth + 1);
        let _ = ws.run("undo", json!({}));
        assert!(ws.session.all_steps()[step].entries[0].params.get("extent").is_none_or(|v| v == "distance"));
    }

    /// A step's To Object pick left with Escape changes nothing; Done with nothing picked keeps picking; another
    /// Extent chosen meanwhile ends the pick and is what the step gets.
    #[test]
    fn a_steps_to_object_pick_can_be_left() {
        let (mut ws, step, boxb, top) = to_object_scene();
        let depth = ws.session.undo_depth();
        let no_target = |ws: &Workspace| ws.session.all_steps()[step].entries[0].params.get("to").is_none_or(Value::is_null);
        apply(&mut ws, Source::Step(step), "extent", json!("to_object"));
        ws.escape();
        assert!(ws.pick_edit.is_none() && no_target(&ws) && ws.session.undo_depth() == depth);
        assert_eq!(ws.session.doc.bodies.len(), 2, "the circle's body is back");

        apply(&mut ws, Source::Step(step), "extent", json!("to_object"));
        step_picks::end(&mut ws, true);
        let at = ws.pick_edit.as_ref().map(|e| e.step).unwrap();
        let (_, rows, _) = step_rows(&ws, at).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Picks("To Object", _, 0))));

        step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body: boxb, face: top }));
        apply(&mut ws, Source::Step(at), "extent", json!("through_all"));
        assert!(ws.pick_edit.is_none() && no_target(&ws));
        assert_eq!(ws.session.all_steps()[step].entries[0].params["extent"], json!("through_all"));
    }

    /// Start ▸ From Plane on an Extrude step is picked from its card the same way.
    #[test]
    fn a_steps_start_plane_is_picked_from_its_card() {
        let (mut ws, step, boxb, top) = to_object_scene();
        apply(&mut ws, Source::Step(step), "start", json!("plane"));
        let at = ws.pick_edit.as_ref().unwrap().step;
        let (_, rows, _) = step_rows(&ws, at).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Choice("Start", _, "From Plane", _))));
        assert!(rows.iter().any(|r| matches!(r, Row::Picks("Start Plane", _, 0))));
        step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body: boxb, face: top }));
        let (_, rows, _) = step_rows(&ws, at).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Picks("Start Plane", "face", 1))));
        step_picks::end(&mut ws, true);
        assert_eq!(ws.session.all_steps()[step].entries[0].params["start_plane"], json!({"body": boxb.0, "face": top}));
    }

    /// A Through All step switched to To Object reads To Object while its target is picked.
    #[test]
    fn a_through_all_step_reads_to_object_while_picking() {
        let (mut ws, step, _, _) = to_object_scene();
        apply(&mut ws, Source::Step(step), "extent", json!("through_all"));
        apply(&mut ws, Source::Step(step), "extent", json!("to_object"));
        let at = ws.pick_edit.as_ref().unwrap().step;
        let (_, rows, _) = step_rows(&ws, at).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Choice("Extent", _, "To Object", _))));
    }

    /// An Offset start switched to From Plane drops Start Offset, while picking and after Done.
    #[test]
    fn a_start_offset_goes_when_from_plane_is_picked() {
        let (mut ws, step, boxb, top) = to_object_scene();
        apply(&mut ws, Source::Step(step), "start", json!("offset"));
        apply(&mut ws, Source::Step(step), "start_offset", json!(2.0));
        let no_offset_row = |rows: &[Row]| !rows.iter().any(|r| matches!(r, Row::Number("Start Offset", ..)));
        apply(&mut ws, Source::Step(step), "start", json!("plane"));
        let at = ws.pick_edit.as_ref().unwrap().step;
        assert!(no_offset_row(&step_rows(&ws, at).unwrap().1));
        step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body: boxb, face: top }));
        step_picks::end(&mut ws, true);
        assert!(no_offset_row(&step_rows(&ws, step).unwrap().1));
        assert!(ws.session.all_steps()[step].entries[0].params.get("start_offset").is_none_or(Value::is_null));
    }

    /// A 20 mm box with a `kind` ("fillet" at radius 2 or "chamfer" at distance 2) on edge 0, its step opened.
    fn opened_edge_step(kind: &str) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Edge step");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        let size = if kind == "chamfer" { "distance" } else { "radius" };
        s.execute(kind, &json!({"body": body.0, "edges": [0], size: 2})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        (ws, step)
    }

    fn fillet_tool(ws: &Workspace) -> FilletTool {
        let Tool::Fillet(t) = &ws.tool else { panic!("no fillet tool: {:?}", ws.tool) };
        t.clone()
    }

    fn step_param(ws: &Workspace, step: usize, key: &str) -> Option<f64> {
        ws.session.all_steps()[step].entries[0].params.get(key).and_then(Value::as_f64)
    }

    #[test]
    fn the_cards_radius_moves_the_fillet_handle() {
        let (mut ws, step) = opened_edge_step("fillet");
        apply(&mut ws, Source::Step(step), "radius", json!(3));
        step_tool(&mut ws);
        assert_eq!((fillet_tool(&ws).radius, step_param(&ws, step, "radius")), (3.0, Some(3.0)));
        apply(&mut ws, Source::Step(step), "radius", json!(50));
        step_tool(&mut ws);
        assert_eq!(step_param(&ws, step, "radius"), Some(3.0), "the step can't take 50");
        assert_eq!(fillet_tool(&ws).radius, 3.0, "one the step can't take moves nothing");
        let _ = ws.run("undo", json!({}));
        step_tool(&mut ws);
        assert_eq!(fillet_tool(&ws).radius, 2.0, "undo takes the handle back");
    }

    #[test]
    fn the_cards_chamfer_distance_moves_the_handle() {
        let (mut ws, step) = opened_edge_step("chamfer");
        apply(&mut ws, Source::Step(step), "distance", json!(3));
        step_tool(&mut ws);
        assert_eq!((fillet_tool(&ws).radius, step_param(&ws, step, "distance")), (3.0, Some(3.0)));
        apply(&mut ws, Source::Step(step), "distance", json!(25));
        step_tool(&mut ws);
        assert_eq!(step_param(&ws, step, "distance"), Some(3.0), "the step can't take 25");
        assert_eq!(fillet_tool(&ws).radius, 3.0, "one the step can't take moves nothing");
    }

    #[test]
    fn return_on_the_canvas_keeps_the_cards_radius() {
        let (mut ws, step) = opened_edge_step("fillet");
        apply(&mut ws, Source::Step(step), "radius", json!(3));
        step_tool(&mut ws);
        ws.commit_tool();
        assert_eq!(step_param(&ws, step, "radius"), Some(3.0));
    }

    #[test]
    fn the_cards_curvature_moves_the_profile_slider() {
        let (mut ws, step) = opened_edge_step("fillet");
        apply(&mut ws, Source::Step(step), "curvature", json!(0.5));
        step_tool(&mut ws);
        assert_eq!(fillet_tool(&ws).curvature, 0.5);
    }

    #[test]
    fn a_held_fillet_handle_isnt_pulled_back_and_shows_in_the_card() {
        let (mut ws, step) = opened_edge_step("fillet");
        let held = egui::pos2(0.0, 0.0);
        ws.tool = Tool::Fillet(FilletTool {
            radius: 4.0,
            dragging: Some((held, 2.0)),
            curvature: 0.3,
            slider: Some((held, 0.0)),
            ..fillet_tool(&ws)
        });
        step_tool(&mut ws);
        assert_eq!((fillet_tool(&ws).radius, fillet_tool(&ws).curvature), (4.0, 0.3), "the drags aren't pulled back");
        assert_eq!((card_value(&ws, step, "radius"), card_value(&ws, step, "curvature")), (Some(4.0), Some(0.3)));
        assert_eq!(step_param(&ws, step, "radius"), Some(2.0), "nothing committed while held");
    }

    #[test]
    fn a_held_chamfer_handle_shows_in_the_card() {
        let (mut ws, step) = opened_edge_step("chamfer");
        ws.tool = Tool::Fillet(FilletTool { radius: 4.0, dragging: Some((egui::pos2(0.0, 0.0), 2.0)), ..fillet_tool(&ws) });
        step_tool(&mut ws);
        assert_eq!((fillet_tool(&ws).radius, card_value(&ws, step, "distance")), (4.0, Some(4.0)));
    }

    #[test]
    fn the_cards_second_distance_moves_the_second_arrow() {
        let (mut ws, step) = opened_edge_step("chamfer");
        apply(&mut ws, Source::Step(step), "type", json!("two"));
        step_tool(&mut ws);
        assert_eq!(fillet_tool(&ws).two.map(|w| w.d2), Some(2.0), "Two-Distance in the card brings the second arrow");
        apply(&mut ws, Source::Step(step), "distance2", json!(3));
        step_tool(&mut ws);
        assert_eq!(fillet_tool(&ws).two.map(|w| w.d2), Some(3.0));
        ws.commit_tool();
        assert_eq!(step_param(&ws, step, "distance2"), Some(3.0), "Return on the canvas keeps it");
        apply(&mut ws, Source::Step(step), "distance2", json!(25));
        step_tool(&mut ws);
        assert_eq!(step_param(&ws, step, "distance2"), Some(3.0), "the step can't take 25");
        assert_eq!(fillet_tool(&ws).two.map(|w| w.d2), Some(3.0), "one the step can't take moves nothing");
        apply(&mut ws, Source::Step(step), "type", json!("equal"));
        step_tool(&mut ws);
        assert!(fillet_tool(&ws).two.is_none(), "Equal Distance takes the second arrow away");
    }

    #[test]
    fn a_held_second_arrow_isnt_pulled_back_and_shows_in_the_card() {
        let (mut ws, step) = opened_edge_step("chamfer");
        apply(&mut ws, Source::Step(step), "type", json!("two"));
        step_tool(&mut ws);
        let mut t = fillet_tool(&ws);
        let two = t.two.as_mut().expect("Two-Distance's second arrow");
        two.d2 = 4.0;
        two.dragging = Some((egui::pos2(0.0, 0.0), 2.0));
        ws.tool = Tool::Fillet(t);
        step_tool(&mut ws);
        assert_eq!(fillet_tool(&ws).two.map(|w| w.d2), Some(4.0));
        assert_eq!(card_value(&ws, step, "distance2"), Some(4.0));
    }

    /// A 20 mm box shelled 2 thick with its top open, its step opened.
    fn opened_shell() -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Shell step");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        let top = s.execute("inspect", &json!({})).unwrap().value["bodies"][0]["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["normal"][2].as_f64() == Some(1.0))
            .unwrap()["face"]
            .clone();
        s.execute("shell", &json!({"body": body.0, "faces": [top], "thickness": 2})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        (ws, step)
    }

    fn shell_tool(ws: &Workspace) -> super::super::tools::ShellTool {
        let Tool::Shell(t) = &ws.tool else { panic!("no shell tool: {:?}", ws.tool) };
        t.clone()
    }

    #[test]
    fn the_cards_thickness_moves_the_shell_handle() {
        let (mut ws, step) = opened_shell();
        apply(&mut ws, Source::Step(step), "thickness", json!(3));
        step_tool(&mut ws);
        assert_eq!((shell_tool(&ws).thickness, step_param(&ws, step, "thickness")), (3.0, Some(3.0)));
        ws.commit_tool();
        assert_eq!(step_param(&ws, step, "thickness"), Some(3.0), "Return on the canvas keeps it");
        apply(&mut ws, Source::Step(step), "thickness", json!(12));
        step_tool(&mut ws);
        assert_eq!(step_param(&ws, step, "thickness"), Some(3.0), "the step can't take 12");
        assert_eq!(shell_tool(&ws).thickness, 3.0, "one the step can't take moves nothing");
    }

    #[test]
    fn a_held_shell_handle_isnt_pulled_back_and_shows_in_the_card() {
        let (mut ws, step) = opened_shell();
        ws.tool =
            Tool::Shell(super::super::tools::ShellTool { thickness: 4.0, dragging: Some((egui::pos2(0.0, 0.0), 2.0)), ..shell_tool(&ws) });
        step_tool(&mut ws);
        assert_eq!((shell_tool(&ws).thickness, card_value(&ws, step, "thickness")), (4.0, Some(4.0)));
    }

    /// A 20 × 20 profile pulled 10 one way and 4 the other (Two-Sided), its step opened.
    fn opened_two_sided() -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(shapecraft_kernels::make("rust").unwrap(), "Two-Sided step");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        let sketch = s.active_sketch.unwrap().0;
        s.execute("extrude", &json!({"sketch": sketch, "region": 0, "distance": 10, "sides": "two", "distance2": 4, "result": "new"}))
            .unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        (ws, step)
    }

    #[test]
    fn the_cards_distance_2_moves_the_second_arrow() {
        let (mut ws, step) = opened_two_sided();
        assert_eq!(extrude_tool(&ws).two, Some(4.0));
        apply(&mut ws, Source::Step(step), "distance2", json!(6));
        step_tool(&mut ws);
        assert_eq!((extrude_tool(&ws).two, step_param(&ws, step, "distance2")), (Some(6.0), Some(6.0)));
        ws.commit_tool();
        assert_eq!(step_param(&ws, step, "distance2"), Some(6.0), "Return on the canvas keeps it");
        apply(&mut ws, Source::Step(step), "sides", json!("one"));
        step_tool(&mut ws);
        assert_eq!(extrude_tool(&ws).two, None, "One Side takes the second arrow away");
        apply(&mut ws, Source::Step(step), "sides", json!("two"));
        step_tool(&mut ws);
        assert!(extrude_tool(&ws).two.is_some(), "Two-Sided brings it back");
    }

    #[test]
    fn a_held_second_extrude_arrow_shows_in_the_card() {
        let (mut ws, step) = opened_two_sided();
        ws.tool = Tool::Extrude(ExtrudeTool { two: Some(7.0), two_dragging: Some((egui::pos2(0.0, 0.0), 4.0)), ..extrude_tool(&ws) });
        step_tool(&mut ws);
        assert_eq!((extrude_tool(&ws).two, card_value(&ws, step, "distance2")), (Some(7.0), Some(7.0)));
    }

    /// Two-Sided's second arrow let go at 7 sets the step's Distance 2 to 7, and stays there.
    #[test]
    fn a_dragged_second_extrude_arrow_sets_distance_2() {
        let (mut ws, step) = opened_two_sided();
        let t = ExtrudeTool { two: Some(7.0), ..extrude_tool(&ws) };
        assert!(ws.apply_extrude(&t));
        step_tool(&mut ws);
        assert_eq!((step_param(&ws, step, "distance2"), extrude_tool(&ws).two), (Some(7.0), Some(7.0)));
    }

    /// A chamfer's arrow pulled out past its edge and let go stays a chamfer's: back on the step's distance, and
    /// Return writes no fillet radius into the step.
    #[test]
    fn a_chamfer_arrow_pulled_past_its_edge_stays_a_chamfer() {
        let (mut ws, step) = opened_edge_step("chamfer");
        ws.tool = Tool::Fillet(FilletTool { chamfer: false, radius: 0.0, ..fillet_tool(&ws) });
        step_tool(&mut ws);
        assert_eq!((fillet_tool(&ws).chamfer, fillet_tool(&ws).radius), (true, 2.0));
        ws.commit_tool();
        assert_eq!((step_param(&ws, step, "distance"), step_param(&ws, step, "radius")), (Some(2.0), None));
    }
    /// A box with the Pattern - Circular tool started on it: the body picked, or one of its faces.
    fn circular_scene(face: bool) -> Workspace {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Circular card");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        s.active_sketch = None;
        let body = s.doc.bodies[0].id;
        s.selection = vec![if face { shapecraft_doc::Pick::Face { body, face: 0 } } else { shapecraft_doc::Pick::Body { body } }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(crate::workspace::toolbar::ToolKind::CircularPattern);
        assert!(matches!(ws.tool, Tool::CircularPattern(_)), "{:?}", ws.tool);
        ws.options_menu = Some(egui::pos2(0.0, 0.0));
        ws
    }

    fn card_labels(ws: &Workspace) -> Vec<&'static str> {
        let (_, rows) = options_card(ws).expect("a card");
        rows.iter()
            .map(|r| match r {
                Row::Picks(l, ..)
                | Row::Chips(l, _)
                | Row::Switch(l, ..)
                | Row::Segments(l, ..)
                | Row::Choice(l, ..)
                | Row::Number(l, ..)
                | Row::List(l, ..)
                | Row::Section(l) => *l,
            })
            .collect()
    }

    #[test]
    fn the_circular_pattern_card_lists_every_setting() {
        let ws = circular_scene(false);
        assert_eq!(card_labels(&ws), ["Bodies", "Faces", "Center", "Angle Type", "Angle", "Orientation", "Quantity", "Result"]);
    }

    #[test]
    fn a_faces_pattern_card_has_no_result_row() {
        let ws = circular_scene(true);
        assert_eq!(card_labels(&ws), ["Bodies", "Faces", "Center", "Angle Type", "Angle", "Orientation", "Quantity"]);
    }

    /// Three blocks 10 high on XY, drawn once so model points have a place on screen, with Rotate Around Axis turning
    /// the first one's top face, the second one's upright front edge and the third block whole, around the first
    /// one's upright front edge; its card open.
    fn rotate_scene() -> Workspace {
        use glam::DVec3;
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Rotate card");
        for x in [10.0, 30.0, 50.0] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": [x, 0.0], "opposite": [x + 10.0, 10.0]})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
            s.active_sketch = None;
        }
        s.selection.clear();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = egui::Context::default().run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        let at = |ws: &Workspace, p: DVec3| ws.pick_at(ws.to_screen(p).unwrap()).unwrap().0;
        let face = at(&ws, DVec3::new(15.0, 5.0, 10.0));
        let edge = at(&ws, DVec3::new(40.0, 0.0, 5.0));
        let axis = at(&ws, DVec3::new(20.0, 0.0, 5.0));
        assert!(matches!(face, shapecraft_doc::Pick::Face { .. }) && matches!(edge, shapecraft_doc::Pick::Edge { .. }));
        let body = ws.session.doc.bodies[2].id;
        ws.session.selection = vec![face, edge, shapecraft_doc::Pick::Body { body }];
        ws.start_tool(crate::workspace::toolbar::ToolKind::RotateAxis);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.set_axis(&ws.session, axis), "{axis:?}");
        ws.options_menu = Some(egui::pos2(0.0, 0.0));
        ws
    }

    fn rotating(ws: &mut Workspace) -> &mut super::super::tools::RotateAxisTool {
        match &mut ws.tool {
            Tool::RotateAxis(t) => t,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_rotate_card_lists_what_turns_the_axis_the_angle_and_copy() {
        let mut ws = rotate_scene();
        rotating(&mut ws).angle = 20.0;
        let (title, rows) = options_card(&ws).expect("a card");
        assert_eq!(title, "Rotate Around Axis");
        assert_eq!(rows.len(), 4);
        assert_eq!(chip_kinds(&rows[0]), [0, 1, 2], "a face, an edge and a body");
        assert!(matches!(rows[1], Row::Picks("Axis", "edge", 1)));
        assert!(matches!(rows[2], Row::Number("Angle", "angle", FieldKind::Angle, v, None) if v == 20.0));
        assert!(matches!(rows[3], Row::Switch("Copy", "copy", false)));
    }

    /// Which kind of pick each To Rotate chip is for, in order (0 a face, 1 an edge, 2 a body).
    fn chip_kinds(row: &Row) -> Vec<usize> {
        let Row::Chips("To Rotate", picks) = row else { panic!("not To Rotate") };
        picks.iter().map(step_picks::turned_kind).collect()
    }

    #[test]
    fn to_rotate_grows_a_line_for_every_three_chips() {
        let body = ItemId(1);
        let row = |n: u32| Row::Chips("To Rotate", (0..n).map(|face| shapecraft_doc::Pick::Face { body, face }).collect());
        assert_eq!([0, 1, 3, 4, 7, 40].map(|n| row(n).height()), [62.0, 62.0, 62.0, 82.0, 102.0, 322.0]);
    }

    #[test]
    fn a_chip_closed_on_the_rotate_card_lets_go_of_that_pick_only() {
        use shapecraft_doc::Pick;
        let mut ws = rotate_scene();
        let picks = rotating(&mut ws).selection();
        let Pick::Face { body, face } = picks[0] else { panic!("{picks:?}") };
        let other = Pick::Face { body, face: if face == 0 { 1 } else { 0 } };
        let session = ws.session.fork();
        rotating(&mut ws).toggle(&session, other, glam::DVec3::new(15.0, 0.0, 5.0));
        rotate_drop(&mut ws, Some(picks[0]));
        assert_eq!(rotating(&mut ws).selection(), [picks[1], picks[2], other]);
        assert_eq!(ws.session.selection, [picks[1], picks[2], other]);
        assert_eq!(ws.rotate_badges_screen().len(), 3);
        // The Axis chip's × lets go of the axis; what turns stays.
        rotate_drop(&mut ws, None);
        let t = rotating(&mut ws);
        assert!(t.about.is_none() && t.counts() == [1, 1, 1], "{t:?}");
    }

    #[test]
    fn the_rotate_cards_angle_and_copy_are_the_tools() {
        let mut ws = rotate_scene();
        // The third block turns whole: the first one's top face can't turn on its own.
        let picks = rotating(&mut ws).selection();
        rotate_drop(&mut ws, Some(picks[0]));
        rotate_drop(&mut ws, Some(picks[1]));
        let steps = ws.session.all_steps().len();
        apply(&mut ws, Source::Options, "angle", json!(35.0));
        assert_eq!(rotating(&mut ws).angle, 35.0);
        let all = ws.session.all_steps();
        assert_eq!(all.len(), steps + 1);
        let last = &all[steps].entries[0];
        assert_eq!((last.command.as_str(), last.params["angle"].as_f64()), ("rotate", Some(35.0)));
        apply(&mut ws, Source::Options, "copy", json!(true));
        assert!(rotating(&mut ws).copy);
        assert!(ws.session.all_steps()[steps].entries[0].params["copy"].as_bool() == Some(true), "the live turn copies");
        for copy in [false, true] {
            rotating(&mut ws).copy = copy;
            let (_, rows) = options_card(&ws).unwrap();
            assert!(matches!(rows[3], Row::Switch("Copy", "copy", on) if on == copy));
        }
    }

    /// A click on the To Rotate row has canvas clicks pick what turns only, and another one ends that; a click on
    /// the Axis row ends it too.
    #[test]
    fn the_rotate_cards_rows_choose_what_clicks_pick() {
        let mut ws = rotate_scene();
        rotate_row_click(&mut ws, true);
        assert!(rotating(&mut ws).picking_turned);
        rotate_row_click(&mut ws, true);
        assert!(!rotating(&mut ws).picking_turned);
        rotate_row_click(&mut ws, true);
        rotate_row_click(&mut ws, false);
        assert!(!rotating(&mut ws).picking_turned);
    }

    /// Two blocks 10 high on XY with Mirror started on the first one whole and two faces of the second; its card open.
    fn mirror_scene() -> Workspace {
        use shapecraft_doc::Pick;
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror card");
        for x in [10.0, 30.0] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": [x, 0.0], "opposite": [x + 10.0, 10.0]})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
            s.active_sketch = None;
        }
        let (whole, body) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
        s.selection = vec![Pick::Body { body: whole }, Pick::Face { body, face: 0 }, Pick::Face { body, face: 1 }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(crate::workspace::toolbar::ToolKind::Mirror);
        ws.options_menu = Some(egui::pos2(0.0, 0.0));
        ws
    }

    fn mirroring(ws: &mut Workspace) -> &mut BodyMirrorTool {
        match &mut ws.tool {
            Tool::BodyMirror(t) => t,
            other => panic!("{other:?}"),
        }
    }

    fn across(plane: MirrorPlane) -> Option<(MirrorPlane, glam::DVec3)> {
        Some((plane, glam::DVec3::ZERO))
    }

    /// Mirror with only the first block picked, across YZ.
    fn block_mirrored() -> Workspace {
        let mut ws = mirror_scene();
        let t = mirroring(&mut ws);
        t.picks.truncate(1);
        t.plane = across(MirrorPlane::World(0));
        ws.session.selection.truncate(1);
        ws
    }

    /// One frame, `after` seconds after the last, with these events; what it drew.
    fn drawn(ctx: &egui::Context, ws: &mut Workspace, after: f64, events: Vec<egui::Event>) -> Vec<egui::Shape> {
        let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1400.0, 900.0)));
        let input = egui::RawInput { screen_rect, time: Some(ws.now + after), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| ws.ui(ui, None));
        out.textures_delta.clear();
        out.shapes.into_iter().map(|s| s.shape).collect()
    }

    /// The texts in these shapes, each with its middle.
    fn texts(shapes: &[egui::Shape]) -> Vec<(&str, egui::Pos2)> {
        shapes
            .iter()
            .filter_map(|s| if let egui::Shape::Text(t) = s { Some((t.galley.text(), t.visual_bounding_rect().center())) } else { None })
            .collect()
    }

    fn click_spot(ws: &mut Workspace, at: egui::Pos2) {
        let ctx = egui::Context::default();
        drawn(&ctx, ws, 0.0, vec![]);
        let button =
            |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
            drawn(&ctx, ws, 0.01, vec![event]);
        }
    }

    /// Clicks the `nth` of these texts on screen.
    fn click_text(ws: &mut Workspace, text: &str, nth: usize) {
        let ctx = egui::Context::default();
        drawn(&ctx, ws, 0.0, vec![]);
        let shapes = drawn(&ctx, ws, 0.0, vec![]);
        click_spot(ws, texts(&shapes).into_iter().filter(|(t, _)| *t == text).nth(nth).expect(text).1);
    }

    #[test]
    fn the_mirror_card_lists_each_pick_the_plane_and_keep_original() {
        let mut ws = mirror_scene();
        mirroring(&mut ws).plane = across(MirrorPlane::World(0));
        let (title, rows) = options_card(&ws).expect("a card");
        assert_eq!((title, rows.len()), ("Mirror", 3));
        let Row::Chips("To Mirror", picks) = &rows[0] else { panic!("not To Mirror") };
        assert_eq!(picks.iter().map(step_picks::turned_kind).collect::<Vec<_>>(), [0, 0, 2], "two faces and a body");
        assert!(matches!(rows[1], Row::Picks("Mirror Plane", "plane", 1)));
        assert!(matches!(rows[2], Row::Switch("Keep Original", "option", true)));
    }

    #[test]
    fn the_mirror_cards_plane_chip_says_what_was_picked() {
        let mut ws = mirror_scene();
        let id = ItemId(1);
        let line = MirrorPlane::Line { sketch: id, entity: 0, origin: glam::DVec3::ZERO, normal: glam::DVec3::X };
        let face = MirrorPlane::Face { body: id, face: 0 };
        for (plane, noun) in [(MirrorPlane::World(2), "plane"), (MirrorPlane::Plane(id), "plane"), (face, "face"), (line, "line")] {
            mirroring(&mut ws).plane = across(plane);
            let (_, rows) = options_card(&ws).unwrap();
            assert!(matches!(rows[1], Row::Picks("Mirror Plane", n, 1) if n == noun), "{plane:?}");
        }
    }

    #[test]
    fn the_mirror_card_opens_with_nothing_picked() {
        let mut ws = mirror_scene();
        ws.tool = Tool::Idle;
        ws.session.selection.clear();
        ws.start_tool(crate::workspace::toolbar::ToolKind::Mirror);
        assert!(has_options_card(&ws));
        let ctx = egui::Context::default();
        for card in [None, Some(egui::pos2(0.0, 0.0))] {
            ws.options_menu = card;
            drawn(&ctx, &mut ws, 0.0, vec![]);
            assert_eq!(ws.seen_column.iter().filter(|l| *l == "Mirror").count(), 1, "its button, with the options icon");
        }
        let shapes = drawn(&ctx, &mut ws, 0.0, vec![]);
        for hint in ["Select bodies or faces...", "Select a face or a plane..."] {
            assert!(texts(&shapes).iter().any(|(t, _)| *t == hint), "{hint}");
        }
        assert_eq!(nothing_picked("To Mirror"), "Select bodies or faces...");
        assert_eq!(nothing_picked("Mirror Plane"), "Select a face or a plane...");
    }

    #[test]
    fn a_chip_closed_on_the_mirror_card_lets_go_of_that_pick() {
        let mut ws = mirror_scene();
        mirroring(&mut ws).plane = across(MirrorPlane::World(0));
        let picks = mirroring(&mut ws).selection();
        // The chips' order: the two faces, the body, then the plane.
        click_text(&mut ws, "×", 1);
        assert_eq!(mirroring(&mut ws).selection(), [picks[0], picks[1]]);
        assert_eq!(ws.session.selection, [picks[0], picks[1]]);
        assert!(mirroring(&mut ws).plane.is_some());
        click_text(&mut ws, "×", 2);
        assert!(mirroring(&mut ws).plane.is_none());
        assert_eq!(mirroring(&mut ws).selection(), [picks[0], picks[1]]);
    }

    #[test]
    fn a_row_of_the_mirror_card_chooses_what_clicks_pick() {
        let mut ws = mirror_scene();
        for (row, want) in [
            ("To Mirror", Some(MirrorField::Items)),
            ("To Mirror", None),
            ("Mirror Plane", Some(MirrorField::Plane)),
            ("To Mirror", Some(MirrorField::Items)),
            ("Mirror Plane", Some(MirrorField::Plane)),
            ("Mirror Plane", None),
        ] {
            click_text(&mut ws, row, 0);
            assert_eq!(mirroring(&mut ws).field, want, "{row}");
        }
    }

    /// The dot of the row that isn't chosen is steady; any other beats.
    #[test]
    fn the_mirror_cards_dots_beat_for_what_clicks_pick() {
        let mut ws = mirror_scene();
        let ctx = egui::Context::default();
        drawn(&ctx, &mut ws, 1.0, vec![]);
        for (field, steady) in
            [(None, None), (Some(MirrorField::Items), Some("Mirror Plane")), (Some(MirrorField::Plane), Some("To Mirror"))]
        {
            mirroring(&mut ws).field = field;
            let shapes = drawn(&ctx, &mut ws, 0.07, vec![]);
            let still: Vec<f32> = shapes
                .iter()
                .filter_map(|s| if let egui::Shape::Circle(c) = s { Some(c) } else { None })
                .filter(|c| c.radius == 6.5)
                .map(|c| c.center.y)
                .collect();
            let rows: Vec<f32> = steady.iter().map(|row| texts(&shapes).iter().find(|(t, _)| t == row).unwrap().1.y + 30.0).collect();
            assert_eq!(still.len(), rows.len(), "{field:?}");
            assert!(still.iter().zip(&rows).all(|(a, b)| (a - b).abs() < 3.0), "{field:?}: {still:?}, not {rows:?}");
        }
    }

    #[test]
    fn a_chosen_row_of_the_mirror_card_lasts_until_the_tool_ends() {
        let mut ws = block_mirrored();
        // The squares clear of the toolbar.
        ws.camera.target = glam::DVec3::ZERO;
        click_text(&mut ws, "Mirror Plane", 0);
        for i in [1, 2] {
            let square = ws.mirror_tile_spot(i).unwrap();
            click_spot(&mut ws, square);
            let t = mirroring(&mut ws);
            assert_eq!((t.field, t.plane.map(|p| p.0)), (Some(MirrorField::Plane), Some(MirrorPlane::World(i))));
        }
        drawn(&egui::Context::default(), &mut ws, 0.1, vec![]);
        ws.press_done();
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        ws.start_tool(crate::workspace::toolbar::ToolKind::Mirror);
        assert_eq!(mirroring(&mut ws).field, None);
    }

    #[test]
    fn keep_original_changes_the_preview() {
        let mut ws = block_mirrored();
        drawn(&egui::Context::default(), &mut ws, 0.0, vec![]);
        let body = ws.session.doc.bodies[0].id;
        let left = |d: &shapecraft_doc::Document| d.body(body).unwrap().mesh.positions.iter().all(|p| p[0] < -9.9);
        assert_eq!(ws.shown_doc().bodies.len(), 3);
        apply(&mut ws, Source::Options, "option", json!(false));
        assert_eq!(mirroring(&mut ws).request().unwrap().1["copy"], json!(false));
        let (_, rows) = options_card(&ws).unwrap();
        assert!(matches!(rows[2], Row::Switch("Keep Original", "option", false)));
        drawn(&egui::Context::default(), &mut ws, 0.0, vec![]);
        assert!(left(&ws.shown_doc()), "it shows moved");
        assert!(!left(&ws.session.doc));
    }

    #[test]
    fn the_mirror_cards_red_bar_goes_with_the_refusal() {
        let mut ws = mirror_scene();
        mirroring(&mut ws).plane = across(MirrorPlane::World(0));
        let ctx = egui::Context::default();
        let bar = |ws: &mut Workspace| {
            for after in [0.0, 0.31] {
                drawn(&ctx, ws, after, vec![]);
            }
            let shapes = drawn(&ctx, ws, 0.0, vec![]);
            shapes.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == theme::c(0x6b2c30)))
        };
        assert!(bar(&mut ws), "two walls on their own");
        assert!(bar(&mut ws), "it stays");
        for face in mirroring(&mut ws).selection().split_off(1) {
            assert!(bar(&mut ws));
            mirror_drop(&mut ws, Some(face));
        }
        assert!(!bar(&mut ws), "the block can be mirrored");
        assert!(ws.has_live_preview());
    }

    /// The face of `body` that lies wholly between these x.
    fn face_between(s: &shapecraft_engine::Session, body: ItemId, lo: f64, hi: f64) -> Vec<u32> {
        let shape = &s.doc.body(body).unwrap().shape;
        let inside = |f: &u32| {
            let bb = s.kernel.bounds(&s.kernel.face(shape, *f).unwrap()).unwrap();
            bb.min.x > lo && bb.max.x < hi
        };
        (0..s.kernel.face_count(shape).unwrap()).filter(inside).collect()
    }

    /// A plate over x -20 to 20 with this cut into it or joined onto it at x 12, and a block over x 40 to 50.
    fn plate_and_block(feature: Value) -> (shapecraft_engine::Session, ItemId, ItemId, Vec<u32>) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror step");
        s.execute("primitive", &json!({"kind": "box", "at": [0, 10, 0], "length": 40, "width": 20, "height": 10})).unwrap();
        let plate = s.doc.bodies[0].id;
        let mut feature = feature;
        feature["from"] = json!([plate.0]);
        s.execute("primitive", &feature).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [45, 10, 0], "length": 10, "width": 10, "height": 10, "result": "new"}))
            .unwrap();
        assert_eq!(s.doc.bodies.len(), 2);
        let faces = face_between(&s, plate, 8.0, 16.0);
        let block = s.doc.bodies.iter().find(|b| b.id != plate).unwrap().id;
        s.selection.clear();
        (s, plate, block, faces)
    }

    /// What `mirror` was asked last, as a step with its card open.
    fn opened_mirror(mut s: shapecraft_engine::Session, params: Value) -> (Workspace, usize) {
        s.execute("mirror", &params).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.camera.target = glam::DVec3::ZERO;
        ws.open_history_step(step);
        frames(&mut ws);
        (ws, step)
    }

    fn hole() -> Value {
        json!({"kind": "cylinder", "at": [12, 10, 0], "diameter": 6, "height": 10, "result": "subtract"})
    }

    /// The block and the plate's hole mirrored across YZ, the step's card open.
    fn mirror_step(copy: bool) -> (Workspace, usize, Pick, Pick) {
        let (s, plate, block, wall) = plate_and_block(hole());
        assert_eq!(wall.len(), 1, "the hole's wall");
        let params = json!({"items": [block.0], "faces": [{"body": plate.0, "faces": wall}], "plane": {"world": "yz"}, "copy": copy});
        let (ws, step) = opened_mirror(s, params);
        (ws, step, Pick::Body { body: block }, Pick::Face { body: plate, face: wall[0] })
    }

    /// The block mirrored across a plane given as a point and a normal.
    fn old_mirror_step() -> (Workspace, usize) {
        let (s, _, block, _) = plate_and_block(hole());
        opened_mirror(s, json!({"items": [block.0], "origin": [5, 0, 0], "normal": [1, 0, 0]}))
    }

    fn frames(ws: &mut Workspace) {
        let ctx = egui::Context::default();
        for after in [0.0, 0.31, 0.0] {
            drawn(&ctx, ws, after, vec![]);
        }
    }

    /// Edit... or Done on To Mirror's row, or on Mirror Plane's.
    fn click_row_link(ws: &mut Workspace, field: MirrorField) {
        let ctx = egui::Context::default();
        drawn(&ctx, ws, 0.0, vec![]);
        let shapes = drawn(&ctx, ws, 0.0, vec![]);
        let label = if field == MirrorField::Items { "To Mirror" } else { "Mirror Plane" };
        let all = texts(&shapes);
        let row = all.iter().find(|(t, _)| *t == label).expect(label).1;
        let same_row = |at: &egui::Pos2| (at.y - row.y).abs() < 4.0 && at.x > row.x;
        let link = all.iter().find(|(t, at)| ["Edit...", "Select...", "Done"].contains(t) && same_row(at)).expect("its link").1;
        click_spot(ws, link);
    }

    /// Canvas with nothing on it in the scenes of [`plate_and_block`].
    const EMPTY: egui::Pos2 = pos2(560.0, 160.0);

    fn is_editing(ws: &Workspace) -> bool {
        matches!(ws.tool, Tool::BodyMirror(_))
    }

    /// Everything an edit that changes nothing leaves as it was: the steps, the bodies, what Undo can take back, the
    /// step whose card is open.
    fn as_it_is(ws: &Workspace) -> (String, Vec<ItemId>, usize, Option<usize>) {
        let steps: Vec<_> = ws.session.all_steps().into_iter().map(|h| (h.label, h.kind, h.error, h.entries)).collect();
        (format!("{steps:?}"), ws.session.doc.bodies.iter().map(|b| b.id).collect(), ws.session.undo_depth(), ws.history.open)
    }

    #[test]
    fn a_mirror_steps_card_has_the_running_cards_rows() {
        let (ws, step, block, wall) = mirror_step(true);
        let (title, rows, _) = step_rows(&ws, step).unwrap();
        assert_eq!((title.as_str(), rows.len()), ("Mirror 01", 3));
        assert!(matches!(&rows[0], Row::Chips("To Mirror", picks) if *picks == [wall, block]));
        assert!(matches!(rows[1], Row::Picks("Mirror Plane", "plane", 1)));
        assert!(matches!(rows[2], Row::Switch("Keep Original", "copy", true)));
        assert!(matches!(ws.tool, Tool::Idle));
    }

    #[test]
    fn an_opened_mirror_step_has_cancel_and_done() {
        let (mut ws, step, block, _) = mirror_step(true);
        assert_eq!(ws.seen_bottom, ["Cancel", "Done"]);
        mirror_step_drop(&mut ws, step, Some(block));
        click_text(&mut ws, "Done", 0);
        assert_eq!(ws.history.open, None);
        assert_eq!(step_params(&ws, step)["items"], json!([]), "Done keeps the changes");
    }

    #[test]
    fn an_old_mirror_step_opens_and_stays_as_it_is() {
        let (mut ws, step) = old_mirror_step();
        let (_, rows, _) = step_rows(&ws, step).unwrap();
        assert!(matches!(rows[1], Row::Picks("Mirror Plane", "plane", 1)));
        let before = as_it_is(&ws);
        for field in [MirrorField::Items, MirrorField::Plane] {
            click_row_link(&mut ws, field);
            assert!(is_editing(&ws), "{field:?}");
            click_row_link(&mut ws, field);
            assert!(matches!(ws.tool, Tool::Idle), "{field:?}");
            assert_eq!(as_it_is(&ws), before, "{field:?}");
        }
    }

    /// A step that mirrored what was selected, with nothing named in it.
    #[test]
    fn a_mirror_step_of_the_selection_opens_with_its_bodies() {
        let (mut s, _, block, _) = plate_and_block(hole());
        s.selection = vec![Pick::Body { body: block }];
        let (mut ws, step) = opened_mirror(s, json!({"origin": [0, 0, 0], "normal": [1, 0, 0]}));
        assert!(matches!(&step_rows(&ws, step).unwrap().1[0], Row::Chips("To Mirror", p) if *p == [Pick::Body { body: block }]));
        click_row_link(&mut ws, MirrorField::Items);
        assert_eq!(mirroring(&mut ws).selection(), [Pick::Body { body: block }]);
        let plate = ws.session.doc.bodies.iter().find(|b| b.id != block).unwrap().id;
        ws.session.selection = vec![Pick::Body { body: plate }];
        ws.mirror_selected_bodies();
        click_row_link(&mut ws, MirrorField::Items);
        let p = step_params(&ws, step);
        assert_eq!((&p["items"], &p["origin"]), (&json!([block.0, plate.0]), &json!([0, 0, 0])));
        assert_eq!(ws.session.doc.bodies.len(), 4);
    }

    #[test]
    fn editing_to_mirror_rolls_the_model_back() {
        let (mut ws, step, block, wall) = mirror_step(true);
        let hovered = |ws: &mut Workspace| {
            ws.history.hovered = ws.history.open.map(|i| (i, ws.now));
            ws.shown_step()
        };
        assert_eq!(hovered(&mut ws), Some(step), "its look shows");
        click_row_link(&mut ws, MirrorField::Items);
        frames(&mut ws);
        assert_eq!((ws.session.doc.bodies.len(), ws.shown_doc().bodies.len()), (2, 3));
        assert_eq!(mirroring(&mut ws).field, Some(MirrorField::Items));
        let badges: Vec<_> = ws.mirror_badges().into_iter().map(|b| b.0).collect();
        assert_eq!(badges, [Some(block), Some(wall)]);
        assert_eq!(hovered(&mut ws), None, "nor from its row under the pointer");
        assert!(ws.mirror_tile_spot(0).is_none(), "no squares");
        assert_eq!(mirroring(&mut ws).plane.map(|p| p.0), Some(MirrorPlane::World(0)));
    }

    #[test]
    fn editing_the_plane_shows_its_badge_and_the_squares() {
        for copy in [true, false] {
            let (mut ws, _, block, _) = mirror_step(copy);
            click_row_link(&mut ws, MirrorField::Plane);
            frames(&mut ws);
            assert!(ws.has_live_preview());
            assert_eq!(ws.mirror_badges().into_iter().map(|b| b.0).collect::<Vec<_>>(), [None]);
            assert_eq!(ws.mirror_shows_picked(), Some(vec![]));
            assert!(ws.session.selection.is_empty(), "nothing lit in Items");
            assert!(ws.mirror_tile_spot(2).is_some());
            let grey = shapecraft_render::SceneColors::default().body;
            let ghosts: Vec<_> = ws.boolean_ghosts().into_iter().map(|g| g.1).collect();
            assert_eq!(ghosts, if copy { vec![] } else { vec![grey] }, "what moves away is see-through grey");
            // A body clicked in Items is no plane.
            ws.session.selection = vec![block];
            ws.mirror_selected_bodies();
            assert!(ws.session.selection.is_empty());
        }
    }

    /// Takes the block out of the field being edited.
    fn without_the_block(ws: &mut Workspace, block: Pick) {
        mirror_drop(ws, Some(block));
        frames(ws);
        assert!(is_editing(ws));
    }

    #[test]
    fn the_fields_done_writes_the_step() {
        let ways: [(&str, fn(&mut Workspace)); 4] = [
            ("row", |ws| click_row_link(ws, MirrorField::Items)),
            ("bottom", |ws| ws.press_done()),
            ("Enter", |ws| ws.key(egui::Key::Enter, egui::Modifiers::NONE)),
            ("empty click", |ws| click_spot(ws, EMPTY)),
        ];
        for (way, done) in ways {
            let (mut ws, step, block, _) = mirror_step(true);
            let (depth, was) = (ws.session.undo_depth(), step_params(&ws, step));
            click_row_link(&mut ws, MirrorField::Items);
            without_the_block(&mut ws, block);
            done(&mut ws);
            let now = step_params(&ws, step);
            assert_eq!((&now["items"], &now["faces"]), (&json!([]), &was["faces"]), "{way}");
            assert_eq!(ws.session.doc.bodies.len(), 2, "{way}: no copy of the block");
            assert_eq!(ws.history.open, Some(step), "{way}");
            assert!(matches!(ws.tool, Tool::Idle) && !ws.session.at_breakpoint(), "{way}");
            assert_eq!(ws.session.undo_depth(), depth + 1, "{way}: one undo step");
            frames(&mut ws);
            assert_eq!((ws.history.open, ws.session.undo_depth()), (Some(step), depth + 1), "{way}");
            ws.run("undo", json!({})).unwrap();
            assert_eq!((step_params(&ws, step), ws.session.doc.bodies.len()), (was, 3), "{way}");
        }
    }

    #[test]
    fn a_project_saved_after_a_fields_done_reopens_the_same() {
        let (mut ws, step, block, _) = mirror_step(true);
        click_row_link(&mut ws, MirrorField::Items);
        without_the_block(&mut ws, block);
        click_row_link(&mut ws, MirrorField::Items);
        let path = std::env::temp_dir().join(format!("shapecraft-mirror-step-{}.shapecraft", std::process::id()));
        let kernel = Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        shapecraft_doc::project::save(&ws.session.doc, kernel.as_ref(), &path).unwrap();
        let doc = shapecraft_doc::project::load(kernel.as_ref(), &path);
        std::fs::remove_dir_all(&path).unwrap();
        let again = shapecraft_engine::Session::with_document(kernel, doc.unwrap(), None);
        assert_eq!(again.all_steps()[step].entries[0].params, step_params(&ws, step));
        assert_eq!((again.all_steps().len(), again.doc.bodies.len()), (ws.session.all_steps().len(), 2));
        assert!(!again.at_breakpoint());
    }

    #[test]
    fn escape_cancel_and_undo_end_the_field_and_keep_the_card() {
        use crate::workspace::toolbar::{Action, UiAction};
        let ways: [(&str, fn(&mut Workspace)); 4] = [
            ("Escape", |ws| ws.key(egui::Key::Escape, egui::Modifiers::NONE)),
            ("Cancel", |ws| ws.ui_action(UiAction::ToolCancel)),
            ("undo", |ws| ws.act(Action::Command("undo"), "Undo")),
            ("redo", |ws| ws.act(Action::Command("redo"), "Redo")),
        ];
        for (way, leave) in ways {
            let (mut ws, _, block, _) = mirror_step(true);
            let before = as_it_is(&ws);
            click_row_link(&mut ws, MirrorField::Items);
            without_the_block(&mut ws, block);
            leave(&mut ws);
            assert!(matches!(ws.tool, Tool::Idle), "{way}");
            assert_eq!(as_it_is(&ws), before, "{way}");
            frames(&mut ws);
            assert_eq!(as_it_is(&ws), before, "{way}");
        }
    }

    #[test]
    fn cancel_takes_back_every_edit() {
        let (mut ws, step, block, _) = mirror_step(true);
        let before = as_it_is(&ws);
        click_row_link(&mut ws, MirrorField::Items);
        without_the_block(&mut ws, block);
        click_row_link(&mut ws, MirrorField::Items);
        click_row_link(&mut ws, MirrorField::Items);
        ws.session.selection = vec![block];
        ws.mirror_selected_bodies();
        click_row_link(&mut ws, MirrorField::Items);
        assert_eq!(step_params(&ws, step)["items"].as_array().unwrap().len(), 1);
        apply(&mut ws, Source::Step(step), "copy", json!(false));
        assert_eq!(step_params(&ws, step)["copy"], json!(false));
        click_text(&mut ws, "Cancel", 0);
        assert_eq!(ws.history.open, None);
        ws.history.open = before.3;
        assert_eq!(as_it_is(&ws), before);
    }

    #[test]
    fn editing_one_field_ends_the_other_as_done() {
        let (mut ws, step, block, _) = mirror_step(true);
        click_row_link(&mut ws, MirrorField::Items);
        without_the_block(&mut ws, block);
        click_row_link(&mut ws, MirrorField::Plane);
        assert_eq!(mirroring(&mut ws).field, Some(MirrorField::Plane));
        assert_eq!(mirroring(&mut ws).picks.len(), 1);
        ws.escape();
        assert_eq!(step_params(&ws, step)["items"], json!([]));
        assert_eq!(ws.history.open, Some(step));
    }

    #[test]
    fn a_sketch_line_picked_for_a_step_is_kept_as_its_plane() {
        let (mut s, _, block, _) = plate_and_block(hole());
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("line", &json!({"a": [2, -30], "b": [2, 30]})).unwrap();
        let sketch = s.active_sketch.unwrap();
        s.execute("exit_sketching", &json!({})).unwrap();
        let (mut ws, step) = opened_mirror(s, json!({"items": [block.0], "plane": {"world": "yz"}}));
        click_row_link(&mut ws, MirrorField::Plane);
        let mut t = mirroring(&mut ws).clone();
        t.click(&ws.session, crate::workspace::tools::MirrorHit::Pick(Pick::SketchEntity { sketch, entity: 0 }), glam::DVec3::ZERO);
        assert_eq!(t.plane_noun(), Some("line"));
        ws.set_mirror(t);
        click_row_link(&mut ws, MirrorField::Plane);
        let p = step_params(&ws, step);
        assert!(p.get("plane").is_none(), "{p}");
        assert_eq!(p["origin"], json!([2.0, -30.0, 0.0]));
        assert_eq!(p["normal"].as_array().unwrap()[0].as_f64().map(f64::abs), Some(1.0));
        assert!(matches!(step_rows(&ws, step).unwrap().1[1], Row::Picks("Mirror Plane", "plane", 1)));
    }

    #[test]
    fn a_new_plane_takes_the_place_of_a_bare_one() {
        let (mut ws, step) = old_mirror_step();
        click_row_link(&mut ws, MirrorField::Plane);
        let square = ws.mirror_tile_spot(2).unwrap();
        click_spot(&mut ws, square);
        assert_eq!(mirroring(&mut ws).plane.map(|p| p.0), Some(MirrorPlane::World(2)));
        click_row_link(&mut ws, MirrorField::Plane);
        let p = step_params(&ws, step);
        assert_eq!(p["plane"], json!({"world": "xy"}));
        assert!(p.get("origin").is_none() && p.get("normal").is_none(), "{p}");
    }

    #[test]
    fn picks_that_cannot_be_mirrored_stay_in_the_field() {
        let ways: [fn(&mut Workspace); 3] =
            [|ws| click_row_link(ws, MirrorField::Items), |ws| click_row_link(ws, MirrorField::Plane), |ws| ws.press_done()];
        for done in ways {
            let (mut ws, step, _, wall) = mirror_step(true);
            let before = (step_params(&ws, step), ws.session.undo_depth());
            click_row_link(&mut ws, MirrorField::Items);
            let side =
                Pick::Face { body: wall.body().unwrap(), face: u32::from(wall == Pick::Face { body: wall.body().unwrap(), face: 0 }) };
            let mut t = mirroring(&mut ws).clone();
            t.picks.push((side, glam::DVec3::ZERO));
            let picks = t.selection();
            ws.set_mirror(t);
            frames(&mut ws);
            ws.toasts.clear();
            done(&mut ws);
            frames(&mut ws);
            assert_eq!(mirroring(&mut ws).selection(), picks);
            assert_eq!(mirroring(&mut ws).field, Some(MirrorField::Items));
            assert!(ws.toasts.iter().any(|t| t.text.contains("on their own")), "it says why");
            ws.escape();
            assert_eq!((step_params(&ws, step), ws.session.undo_depth()), before);
        }
    }

    #[test]
    fn a_field_with_a_half_missing_stays_open() {
        let ways: [fn(&mut Workspace); 3] =
            [|ws| click_row_link(ws, MirrorField::Plane), |ws| ws.key(egui::Key::Enter, egui::Modifiers::NONE), |ws| click_spot(ws, EMPTY)];
        for done in ways {
            let (mut ws, _, _, _) = mirror_step(true);
            let before = as_it_is(&ws);
            click_row_link(&mut ws, MirrorField::Plane);
            mirror_drop(&mut ws, None);
            frames(&mut ws);
            done(&mut ws);
            assert!(is_editing(&ws) && mirroring(&mut ws).picks.len() == 2);
            assert!(ws.toasts.iter().any(|t| t.text == "Pick at least one"));
            ws.escape();
            assert_eq!(as_it_is(&ws), before);
        }
    }

    /// The step's own copy of the block has a rounded edge.
    fn with_a_fillet_on_the_copy() -> (Workspace, usize, Pick) {
        let (mut ws, step, block, wall) = mirror_step(true);
        let known = [block.body(), wall.body()];
        let copy = ws.session.doc.bodies.iter().find(|b| !known.contains(&Some(b.id))).unwrap().id;
        ws.session.execute("fillet", &json!({"body": copy.0, "edges": [0], "radius": 1})).unwrap();
        ws.session.selection.clear();
        ws.open_history_step(step);
        frames(&mut ws);
        (ws, step, block)
    }

    #[test]
    fn picks_a_later_step_refuses_stay_in_the_field() {
        let (mut ws, step, block) = with_a_fillet_on_the_copy();
        let before = as_it_is(&ws);
        click_row_link(&mut ws, MirrorField::Items);
        without_the_block(&mut ws, block);
        click_row_link(&mut ws, MirrorField::Items);
        assert_eq!(mirroring(&mut ws).picks.len(), 1, "the picks stay");
        assert!(ws.session.at_breakpoint());
        assert!(ws.toasts.iter().any(|t| t.text.contains("Fillet 01")), "it names the step");
        ws.escape();
        assert_eq!(as_it_is(&ws), before);
        assert!(ws.session.all_steps()[step].error.is_none());
    }

    #[test]
    fn a_chip_closed_on_a_mirror_step_applies_at_once() {
        let (mut ws, step, _, wall) = mirror_step(true);
        let depth = ws.session.undo_depth();
        // The chips' order: the wall, then the block.
        click_text(&mut ws, "×", 1);
        assert!(!is_editing(&ws));
        assert_eq!(step_params(&ws, step)["items"], json!([]));
        assert!(matches!(&step_rows(&ws, step).unwrap().1[0], Row::Chips(_, p) if *p == [wall]));
        assert_eq!((ws.session.doc.bodies.len(), ws.session.undo_depth()), (2, depth + 1));
        assert_eq!(ws.history.open, Some(step));
    }

    #[test]
    fn a_chip_that_cannot_go_opens_the_field_without_it() {
        let boss = json!({"kind": "box", "at": [12, 10, 10], "length": 4, "width": 4, "height": 4, "result": "union"});
        let (s, plate, _, faces) = plate_and_block(boss);
        assert_eq!(faces.len(), 5, "four walls and the top");
        let (mut ws, step) = opened_mirror(s, json!({"faces": [{"body": plate.0, "faces": faces}], "plane": {"world": "yz"}}));
        let before = as_it_is(&ws);
        click_text(&mut ws, "×", 0);
        let out = Pick::Face { body: plate, face: faces[0] };
        let left = mirroring(&mut ws).selection();
        assert!(left.len() == 4 && !left.contains(&out), "{left:?}");
        assert_eq!(mirroring(&mut ws).field, Some(MirrorField::Items));
        ws.escape();
        assert_eq!(as_it_is(&ws), before);
        assert_eq!(ws.history.open, Some(step));
    }

    #[test]
    fn the_last_chip_or_the_planes_starts_picking() {
        let (mut ws, _) = old_mirror_step();
        let before = as_it_is(&ws);
        for (chip, field) in [(0, MirrorField::Items), (1, MirrorField::Plane)] {
            click_text(&mut ws, "×", chip);
            let t = mirroring(&mut ws);
            assert_eq!((t.field, t.picks.len(), t.plane.is_some()), (Some(field), chip, chip == 0));
            ws.escape();
            assert_eq!(as_it_is(&ws), before);
        }
    }

    #[test]
    fn keep_original_on_a_step_applies_at_once() {
        let (mut ws, step, _, _) = mirror_step(true);
        apply(&mut ws, Source::Step(step), "copy", json!(false));
        assert_eq!(step_params(&ws, step)["copy"], json!(false));
        assert_eq!(ws.session.doc.bodies.len(), 2);
        assert!(!is_editing(&ws));
    }

    /// While a field is edited, the switch and the other row's chips wait for its Done.
    #[test]
    fn the_whole_card_changes_what_is_edited() {
        let (mut ws, step, block, _) = mirror_step(true);
        let before = step_params(&ws, step);
        click_row_link(&mut ws, MirrorField::Plane);
        let open = ws.history.open.unwrap();
        apply(&mut ws, Source::Step(open), "copy", json!(false));
        click_text(&mut ws, "×", 1);
        assert_eq!(mirroring(&mut ws).field, Some(MirrorField::Plane));
        assert!(!mirroring(&mut ws).keep && !mirroring(&mut ws).selection().contains(&block));
        assert_eq!(step_params(&ws, open), before);
        let depth = ws.session.undo_depth();
        click_row_link(&mut ws, MirrorField::Plane);
        let p = step_params(&ws, step);
        assert_eq!((&p["copy"], &p["items"], &p["plane"]), (&json!(false), &json!([]), &before["plane"]));
        assert_eq!(ws.session.undo_depth(), depth, "the rollback's place in the undo history is the edit's");
    }

    #[test]
    fn closing_the_card_while_editing_restores_the_model() {
        for other in [None, Some(0), Some(4)] {
            let (mut ws, step, block) = with_a_fillet_on_the_copy();
            // Something after it too, held back by a breakpoint that was there before.
            ws.session.execute("primitive", &json!({"kind": "box", "at": [0, 60, 0], "length": 5, "width": 5, "height": 5})).unwrap();
            ws.session.execute("set_breakpoint", &json!({"before": step + 2})).unwrap();
            ws.open_history_step(step);
            let before = as_it_is(&ws);
            click_row_link(&mut ws, MirrorField::Items);
            without_the_block(&mut ws, block);
            // Rolled back, the breakpoint's row is before the step's.
            let row = other.map(|i: usize| i + usize::from(i >= step));
            match row {
                Some(row) => ws.open_history_step(row),
                None => ws.history.open = None,
            }
            frames(&mut ws);
            assert!(!is_editing(&ws), "{other:?}");
            let after = as_it_is(&ws);
            assert_eq!((&after.0, &after.1, after.2), (&before.0, &before.1, before.2), "{other:?}");
            assert_eq!(after.3, other);
        }
    }

    /// A breakpoint there was already, anywhere, is where it was after an edit or an Escape.
    #[test]
    fn a_breakpoint_stays_where_it_was_through_an_edit() {
        for before in 1..=4 {
            let (mut ws, step, block, _) = mirror_step(true);
            ws.session.execute("primitive", &json!({"kind": "box", "at": [0, 60, 0], "length": 5, "width": 5, "height": 5})).unwrap();
            ws.session.execute("set_breakpoint", &json!({"before": before})).unwrap();
            let row = step + usize::from(before <= step);
            ws.open_history_step(row);
            let was = as_it_is(&ws);
            click_row_link(&mut ws, MirrorField::Items);
            assert_eq!(ws.session.doc.bodies.len(), 2, "{before}: the model before the step");
            without_the_block(&mut ws, block);
            ws.escape();
            assert_eq!(as_it_is(&ws), was, "{before}");
            click_row_link(&mut ws, MirrorField::Items);
            without_the_block(&mut ws, block);
            click_row_link(&mut ws, MirrorField::Items);
            assert_eq!(step_params(&ws, row)["items"], json!([]), "{before}");
            assert_eq!((ws.session.undo_depth(), ws.history.open), (was.2 + 1, Some(row)), "{before}");
            assert_eq!(ws.session.all_steps()[before].kind, "breakpoint", "{before}");
        }
    }

    /// The mirror with a fillet on its copy and a box after it, To Mirror being edited, with the breakpoint the user had
    /// `held` steps after the mirror (None: there was none). Also the steps' names from before.
    fn edited_with_later_steps(held: Option<usize>) -> (Workspace, usize, Pick, Vec<String>) {
        let (mut ws, step, block) = with_a_fillet_on_the_copy();
        ws.session.execute("primitive", &json!({"kind": "box", "at": [0, 60, 0], "length": 5, "width": 5, "height": 5})).unwrap();
        if let Some(held) = held {
            ws.session.execute("set_breakpoint", &json!({"before": step + held})).unwrap();
        }
        ws.open_history_step(step + usize::from(held == Some(0)));
        frames(&mut ws);
        let before = names(&ws);
        click_row_link(&mut ws, MirrorField::Items);
        frames(&mut ws);
        assert!(is_editing(&ws));
        (ws, step, block, before)
    }

    fn names(ws: &Workspace) -> Vec<String> {
        ws.session.all_steps().into_iter().map(|h| h.label).collect()
    }

    fn place(ws: &Workspace, name: &str) -> usize {
        names(ws).iter().position(|n| n == name).unwrap()
    }

    #[test]
    fn deleting_the_step_whose_field_is_edited_leaves_no_breakpoint_of_its_own() {
        for held in [None, Some(0), Some(1), Some(2)] {
            let (mut ws, _, _, before) = edited_with_later_steps(held);
            let mirror = place(&ws, "Mirror 01");
            crate::workspace::history::delete_step(&mut ws, mirror);
            frames(&mut ws);
            let want: Vec<_> = before.into_iter().filter(|n| n != "Mirror 01").collect();
            assert_eq!(names(&ws), want, "{held:?}");
            assert!(matches!(ws.tool, Tool::Idle) && ws.history.open.is_none(), "{held:?}");
        }
    }

    #[test]
    fn a_later_step_deleted_keeps_the_field_open() {
        for held in [None, Some(0), Some(1), Some(2)] {
            for gone in ["Fillet 01", "Box 03"] {
                for apply in [false, true] {
                    let (mut ws, _, block, before) = edited_with_later_steps(held);
                    let was = step_params(&ws, place(&ws, "Mirror 01"));
                    let later = place(&ws, gone);
                    crate::workspace::history::delete_step(&mut ws, later);
                    frames(&mut ws);
                    assert!(is_editing(&ws), "{held:?} {gone}");
                    if gone == "Fillet 01" {
                        without_the_block(&mut ws, block);
                    }
                    mirror_edit_end(&mut ws, apply);
                    frames(&mut ws);
                    let mut want: Vec<_> = before.iter().filter(|n| *n != gone).cloned().collect();
                    // With nothing left after it a breakpoint holds nothing back.
                    if want.last().is_some_and(|n| n == "Breakpoint") {
                        want.pop();
                    }
                    assert_eq!(names(&ws), want, "{held:?} {gone}");
                    let step = place(&ws, "Mirror 01");
                    assert_eq!(ws.history.open, Some(step), "{held:?} {gone}");
                    let changed = apply && gone == "Fillet 01";
                    assert_eq!(step_params(&ws, step) != was, changed, "{held:?} {gone} {apply}");
                }
            }
        }
    }

    #[test]
    fn a_later_step_moved_above_the_edited_one_keeps_the_field_open() {
        for held in [None, Some(0), Some(1), Some(2)] {
            let (mut ws, _, _, before) = edited_with_later_steps(held);
            let (from, to) = (place(&ws, "Box 03"), place(&ws, "Breakpoint"));
            ws.run("move_step", json!({"step": from, "before": to})).unwrap();
            frames(&mut ws);
            assert!(is_editing(&ws), "{held:?}");
            ws.escape();
            frames(&mut ws);
            let mut want: Vec<_> = before.into_iter().filter(|n| n != "Box 03").collect();
            if want.last().is_some_and(|n| n == "Breakpoint") {
                want.pop();
            }
            // With the breakpoint right before the mirror it goes in before both.
            let at = want.iter().position(|n| *n == if held == Some(0) { "Breakpoint" } else { "Mirror 01" }).unwrap();
            want.insert(at, "Box 03".into());
            assert_eq!(names(&ws), want, "{held:?}");
            assert_eq!(ws.history.open, Some(place(&ws, "Mirror 01")), "{held:?}");
        }
    }

    #[test]
    fn a_step_renamed_while_editing_keeps_the_field_open() {
        for name in ["Mirror 01", "Fillet 01"] {
            let (mut ws, _, _, before) = edited_with_later_steps(Some(2));
            let at = place(&ws, name);
            ws.run("rename_step", json!({"step": at, "name": "Other"})).unwrap();
            frames(&mut ws);
            assert!(is_editing(&ws), "{name}");
            ws.escape();
            let want: Vec<_> = before.iter().map(|n| if n == name { "Other".to_string() } else { n.clone() }).collect();
            assert_eq!(names(&ws), want);
        }
    }

    #[test]
    fn a_breakpoint_the_user_moves_while_editing_stays_there() {
        for held in [None, Some(0), Some(2)] {
            let (mut ws, step, _, before) = edited_with_later_steps(held);
            ws.run("set_breakpoint", json!({"before": step + 1})).unwrap();
            frames(&mut ws);
            assert!(!is_editing(&ws), "{held:?}");
            let mut want: Vec<_> = before.iter().filter(|n| *n != "Breakpoint").cloned().collect();
            want.insert(step + 1, "Breakpoint".into());
            assert_eq!(names(&ws), want, "{held:?}");
            // Or takes away.
            let (mut ws, _, _, before) = edited_with_later_steps(held);
            let at = place(&ws, "Breakpoint");
            crate::workspace::history::delete_step(&mut ws, at);
            frames(&mut ws);
            assert!(!is_editing(&ws), "{held:?}");
            assert_eq!(names(&ws), before.into_iter().filter(|n| n != "Breakpoint").collect::<Vec<_>>(), "{held:?}");
        }
    }

    /// An earlier sketch opened from History while a field is edited: the model is whole again once the sketch is left.
    #[test]
    fn a_sketch_opened_while_editing_leaves_no_breakpoint() {
        for last in [true, false] {
            let (mut s, _, block, _) = plate_and_block(hole());
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("line", &json!({"a": [2, -30], "b": [2, 30]})).unwrap();
            s.execute("exit_sketching", &json!({})).unwrap();
            if !last {
                s.execute("primitive", &json!({"kind": "box", "at": [0, 60, 0], "length": 5, "width": 5, "height": 5})).unwrap();
            }
            let (mut ws, _) = opened_mirror(s, json!({"items": [block.0], "plane": {"world": "yz"}}));
            let before = names(&ws);
            click_row_link(&mut ws, MirrorField::Items);
            let sketch = place(&ws, "Sketch 01");
            ws.edit_sketch_step(sketch);
            frames(&mut ws);
            assert!(!is_editing(&ws) && ws.session.active_sketch.is_some(), "{last}");
            ws.run("exit_sketching", json!({})).unwrap();
            frames(&mut ws);
            assert_eq!(names(&ws), before, "{last}");
        }
    }

    /// A box made after everything and undone, so Redo brings it back; the step's card open.
    fn with_redo(ws: &mut Workspace, step: usize) {
        ws.session.execute("primitive", &json!({"kind": "box", "at": [0, 60, 0], "length": 5, "width": 5, "height": 5})).unwrap();
        ws.session.execute("undo", &json!({})).unwrap();
        ws.session.selection.clear();
        ws.open_history_step(step);
        frames(ws);
        assert!(ws.session.can_redo());
    }

    #[test]
    fn redo_is_still_there_after_an_edit_that_changes_nothing() {
        let escape: fn(&mut Workspace, Pick) = |ws, block| {
            click_row_link(ws, MirrorField::Items);
            without_the_block(ws, block);
            ws.escape();
        };
        let unchanged: fn(&mut Workspace, Pick) = |ws, _| {
            click_row_link(ws, MirrorField::Items);
            click_row_link(ws, MirrorField::Plane);
            click_row_link(ws, MirrorField::Plane);
        };
        // The fillet can't do without the copy.
        let refused: fn(&mut Workspace, Pick) = |ws, block| {
            click_row_link(ws, MirrorField::Items);
            without_the_block(ws, block);
            click_row_link(ws, MirrorField::Items);
            assert!(is_editing(ws));
            ws.escape();
        };
        let refused_chip: fn(&mut Workspace, Pick) = |ws, _| {
            click_text(ws, "×", 1);
            assert!(is_editing(ws));
            ws.escape();
        };
        for (way, leave) in [("Esc", escape), ("Done", unchanged), ("refused Done", refused), ("refused ×", refused_chip)] {
            let (mut ws, step, block) = with_a_fillet_on_the_copy();
            with_redo(&mut ws, step);
            let before = as_it_is(&ws);
            leave(&mut ws, block);
            frames(&mut ws);
            assert_eq!(as_it_is(&ws), before, "{way}");
            assert!(ws.session.can_redo(), "{way}");
            ws.run("redo", json!({})).unwrap();
            assert_eq!(ws.session.doc.bodies.len(), before.1.len() + 1, "{way}: the box again");
            assert!(!ws.session.can_redo(), "{way}");
        }
        // A change made ends it, as any does.
        let (mut ws, step, block, _) = mirror_step(true);
        with_redo(&mut ws, step);
        click_row_link(&mut ws, MirrorField::Items);
        without_the_block(&mut ws, block);
        click_row_link(&mut ws, MirrorField::Items);
        assert!(!ws.session.can_redo());
    }

    /// A step that names a body the model no longer has: Escape leaves it, a Done takes the body out of it.
    #[test]
    fn a_done_takes_lost_picks_out_of_the_step() {
        let (mut ws, step) = old_mirror_step();
        let block = step_params(&ws, step)["items"][0].clone();
        ws.session.doc.history[step].entries[0].params["items"] = json!([block, 999]);
        let before = as_it_is(&ws);
        click_row_link(&mut ws, MirrorField::Items);
        assert_eq!(mirroring(&mut ws).picks.len(), 1);
        ws.escape();
        assert_eq!(as_it_is(&ws), before);
        click_row_link(&mut ws, MirrorField::Items);
        click_row_link(&mut ws, MirrorField::Items);
        let p = step_params(&ws, step);
        assert_eq!((&p["items"], &p["origin"]), (&json!([block]), &json!([5, 0, 0])));
    }

    /// A plate with a tall post at one end: nothing of the body is at the middle of the top of its box.
    #[test]
    fn an_edited_steps_badges_are_on_the_body_and_the_wall() {
        // Where the badge of To Mirror sits, for a step with what `picked` names.
        let badge = |picked: fn(ItemId, Vec<u32>) -> Value| {
            let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror badge");
            s.execute("primitive", &json!({"kind": "box", "at": [30, 0, 0], "length": 60, "width": 20, "height": 5})).unwrap();
            let body = s.doc.bodies[0].id;
            for add in [
                json!({"kind": "box", "at": [5, 0, 5], "length": 10, "width": 10, "height": 40, "result": "union", "from": [body.0]}),
                json!({"kind": "cylinder", "at": [45, 0, 0], "diameter": 6, "height": 5, "result": "subtract", "from": [body.0]}),
            ] {
                s.execute("primitive", &add).unwrap();
            }
            let wall = face_between(&s, body, 41.0, 49.0);
            assert_eq!((s.doc.bodies.len(), wall.len()), (1, 1));
            let mut params = picked(body, wall);
            (params["origin"], params["normal"]) = (json!([30, 0, 0]), json!([1, 0, 0]));
            let (mut ws, _) = opened_mirror(s, params);
            click_row_link(&mut ws, MirrorField::Items);
            mirroring(&mut ws).picks[0].1
        };

        let at = badge(|body, _| json!({"items": [body.0]}));
        let on_plate = (at.z - 5.0).abs() < 1e-3 && (0.0..=60.0).contains(&at.x) && at.y.abs() <= 10.0;
        let on_post = (at.z - 45.0).abs() < 1e-3 && (0.0..=10.0).contains(&at.x) && at.y.abs() <= 5.0;
        assert!(on_plate || on_post, "on a top of the body: {at}");

        let at = badge(|body, wall| json!({"faces": [{"body": body.0, "faces": wall}]}));
        let from_axis = glam::dvec2(at.x - 45.0, at.y).length();
        assert!((from_axis - 3.0).abs() < 0.1 && (0.0..=5.0).contains(&at.z), "on the hole's wall: {at}");
    }

    /// A plate with holes A to D along y at x -30, each its own step after the plate's. C is the wide one.
    fn four_holes() -> (shapecraft_engine::Session, ItemId) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Four holes");
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 110, "width": 70, "height": 8})).unwrap();
        for (y, d) in [(-24, 6), (-9, 7), (8, 12), (25, 6)] {
            s.execute("primitive", &json!({"kind": "cylinder", "at": [-30, y, 0], "diameter": d, "height": 8, "result": "subtract"}))
                .unwrap();
        }
        let plate = s.doc.bodies[0].id;
        s.selection.clear();
        (s, plate)
    }

    /// The round walls on one side of the plate of [`four_holes`], by where along y they are: number and place.
    fn walls(s: &shapecraft_engine::Session, plate: ItemId, copies: bool) -> Vec<(u32, i64)> {
        let shape = &s.doc.body(plate).unwrap().shape;
        let (lo, hi) = if copies { (20.0, 40.0) } else { (-40.0, -20.0) };
        let middle = |f: u32| {
            let bb = s.kernel.bounds(&s.kernel.face(shape, f).unwrap()).unwrap();
            (f, ((bb.min.y + bb.max.y) / 2.0).round() as i64)
        };
        let mut found: Vec<_> = face_between(s, plate, lo, hi).into_iter().map(middle).collect();
        found.sort_by_key(|w| w.1);
        found
    }

    fn wall_at(s: &shapecraft_engine::Session, plate: ItemId, y: i64) -> Pick {
        Pick::Face { body: plate, face: walls(s, plate, false).iter().find(|w| w.1 == y).unwrap().0 }
    }

    fn click_wall(ws: &mut Workspace, pick: Pick) {
        let mut t = mirroring(ws).clone();
        t.click(&ws.session, crate::workspace::tools::MirrorHit::Pick(pick), glam::DVec3::ZERO);
        ws.set_mirror(t);
    }

    /// Hole B mirrored, its To Mirror edited, and hole A suppressed meanwhile: the walls have other numbers then.
    fn renumbered_while_edited() -> (Workspace, usize, ItemId) {
        let (s, plate) = four_holes();
        let Pick::Face { face, .. } = wall_at(&s, plate, -9) else { unreachable!() };
        let (mut ws, step) = opened_mirror(s, json!({"faces": [{"body": plate.0, "faces": [face]}], "plane": {"world": "yz"}}));
        click_row_link(&mut ws, MirrorField::Items);
        ws.run("suppress_step", json!({"step": 1})).unwrap();
        frames(&mut ws);
        assert_ne!(wall_at(&ws.session, plate, -9), Pick::Face { body: plate, face }, "it has another number now");
        (ws, step, plate)
    }

    #[test]
    fn a_picked_face_stays_picked_when_an_earlier_step_changes() {
        let (mut ws, step, plate) = renumbered_while_edited();
        let b = wall_at(&ws.session, plate, -9);
        assert_eq!((mirroring(&mut ws).selection(), &ws.session.selection), (vec![b], &vec![b]));
        click_row_link(&mut ws, MirrorField::Items);
        assert!(!is_editing(&ws));
        assert_eq!(walls(&ws.session, plate, true).iter().map(|w| w.1).collect::<Vec<_>>(), [-9]);
        assert_eq!(ws.session.all_steps()[step].error, None);
    }

    #[test]
    fn a_face_with_the_number_another_had_is_written() {
        let (mut ws, _, plate) = renumbered_while_edited();
        let (b, c) = (wall_at(&ws.session, plate, -9), wall_at(&ws.session, plate, 8));
        click_wall(&mut ws, b);
        click_wall(&mut ws, c);
        assert_eq!(mirroring(&mut ws).selection(), [c]);
        click_row_link(&mut ws, MirrorField::Items);
        assert_eq!(walls(&ws.session, plate, true).iter().map(|w| w.1).collect::<Vec<_>>(), [8]);
        // And it is that hole that is followed from then on.
        ws.run("suppress_step", json!({"step": 1, "suppressed": false})).unwrap();
        assert_eq!(walls(&ws.session, plate, true).iter().map(|w| w.1).collect::<Vec<_>>(), [8]);
    }

    #[test]
    fn the_running_tool_keeps_its_faces_when_an_earlier_step_changes() {
        let (mut s, plate) = four_holes();
        s.selection = vec![wall_at(&s, plate, -9)];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(crate::workspace::toolbar::ToolKind::Mirror);
        let c = wall_at(&ws.session, plate, 8);
        click_wall(&mut ws, c);
        // A flat face as the plane has a number to follow too.
        let side = |s: &shapecraft_engine::Session| {
            let shape = &s.doc.body(plate).unwrap().shape;
            let flat = |f: &u32| s.kernel.face_plane(shape, *f).ok().flatten().is_some_and(|p| p.normal.x > 0.9);
            MirrorPlane::Face { body: plate, face: (0..s.kernel.face_count(shape).unwrap()).find(flat).unwrap() }
        };
        let mut t = mirroring(&mut ws).clone();
        t.plane = Some((side(&ws.session), glam::DVec3::ZERO));
        ws.set_mirror(t);
        ws.session.execute("suppress_step", &json!({"step": 1})).unwrap();
        frames(&mut ws);
        let now = [wall_at(&ws.session, plate, -9), wall_at(&ws.session, plate, 8)];
        let plane = side(&ws.session);
        let t = mirroring(&mut ws);
        assert_eq!((t.selection(), t.plane.map(|p| p.0)), (now.to_vec(), Some(plane)));
    }

    /// The step's card is the History sidebar's: the tool's button doesn't offer options of its own.
    #[test]
    fn the_button_has_no_options_while_a_step_is_edited() {
        let (mut ws, _, _, _) = mirror_step(true);
        click_row_link(&mut ws, MirrorField::Items);
        assert_eq!((ws.running_tool().map(|d| d.label), ws.has_options()), (Some("Mirror"), false));
        ws.escape();
        ws.start_tool(crate::workspace::toolbar::ToolKind::Mirror);
        assert!(ws.has_options());
    }

    #[test]
    fn another_tool_started_while_editing_finds_the_model_restored() {
        let (mut ws, step, _, _) = mirror_step(true);
        let before = as_it_is(&ws);
        click_row_link(&mut ws, MirrorField::Items);
        ws.start_tool(crate::workspace::toolbar::ToolKind::Union);
        assert_eq!(ws.session.doc.bodies.len(), 3);
        frames(&mut ws);
        // (The step closes as with its Done.)
        let closed = (before.0.clone(), before.1.clone(), before.2, None);
        assert_eq!(as_it_is(&ws), closed);
        // A tool put up some other way too.
        ws.tool = Tool::Idle;
        ws.open_history_step(step);
        frames(&mut ws);
        click_row_link(&mut ws, MirrorField::Items);
        ws.tool = Tool::Project;
        frames(&mut ws);
        assert_eq!(as_it_is(&ws), before);
    }

    #[test]
    fn backspace_deletes_nothing_while_a_steps_field_is_edited() {
        let (mut ws, _, _, _) = mirror_step(true);
        click_row_link(&mut ws, MirrorField::Items);
        let before = as_it_is(&ws);
        ws.key(egui::Key::Backspace, egui::Modifiers::NONE);
        assert!(is_editing(&ws));
        assert_eq!(as_it_is(&ws), before);
    }

    /// A step made before the breakpoint meanwhile (an item deleted in Items) stays, and the edit still goes into its
    /// own step.
    #[test]
    fn a_step_made_while_editing_keeps_the_edit_on_its_step() {
        for apply in [true, false] {
            let (mut ws, step, block) = with_a_fillet_on_the_copy();
            let was = step_params(&ws, step);
            click_row_link(&mut ws, MirrorField::Items);
            ws.session
                .execute("primitive", &json!({"kind": "box", "at": [0, 60, 0], "length": 5, "width": 5, "height": 5, "result": "new"}))
                .unwrap();
            frames(&mut ws);
            assert!(is_editing(&ws));
            let new = ws.session.doc.bodies.last().unwrap().id;
            ws.session.selection = vec![Pick::Body { body: new }];
            ws.mirror_selected_bodies();
            mirror_edit_end(&mut ws, apply);
            assert!(!ws.session.at_breakpoint());
            assert_eq!(ws.history.open, Some(step + 1));
            assert_eq!(ws.session.all_steps()[step + 1].kind, "mirror");
            let now = step_params(&ws, step + 1);
            let Pick::Body { body } = block else { panic!() };
            let want = if apply { json!([body.0, new.0]) } else { was["items"].clone() };
            assert_eq!(now["items"], want, "{apply}");
        }
    }

    /// The History rebuilt in the background: the field opens, ends and comes back refused all the same.
    #[test]
    fn a_slow_history_loses_no_mirror_edit() {
        let settle = |ws: &mut Workspace| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                frames(ws);
                if ws.working.is_none() && !ws.preview_pending() || std::time::Instant::now() > until {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(ws.working.is_none());
        };
        let (mut ws, step, block) = with_a_fillet_on_the_copy();
        let before = as_it_is(&ws);
        ws.heavy_wait = std::time::Duration::ZERO;
        mirror_edit(&mut ws, step, MirrorField::Items);
        settle(&mut ws);
        assert_eq!(mirroring(&mut ws).picks.len(), 2);
        mirror_drop(&mut ws, Some(block));
        settle(&mut ws);
        mirror_edit_end(&mut ws, true);
        settle(&mut ws);
        assert_eq!(mirroring(&mut ws).picks.len(), 1, "the fillet can't do without the copy: back with the picks");
        mirror_edit_end(&mut ws, false);
        settle(&mut ws);
        assert_eq!(as_it_is(&ws), before);
        // The wall out instead works, and the other field opens after it.
        mirror_edit(&mut ws, step, MirrorField::Items);
        settle(&mut ws);
        let wall = mirroring(&mut ws).selection()[1];
        mirror_drop(&mut ws, Some(wall));
        let open = ws.history.open.unwrap();
        mirror_edit(&mut ws, open, MirrorField::Plane);
        settle(&mut ws);
        assert_eq!(mirroring(&mut ws).field, Some(MirrorField::Plane));
        mirror_edit_end(&mut ws, false);
        settle(&mut ws);
        assert_eq!(step_params(&ws, step)["faces"], json!([]));
        assert_eq!((ws.session.undo_depth(), ws.history.open), (before.2 + 1, Some(step)));
    }

    /// [`edited_with_later_steps`] with the block out of the field and a box made meanwhile, so that leaving the field
    /// rebuilds the History, which goes on in the background.
    fn slow_to_leave() -> (Workspace, Vec<String>) {
        let (mut ws, _, block, before) = edited_with_later_steps(None);
        without_the_block(&mut ws, block);
        ws.run("primitive", json!({"kind": "box", "at": [0, 90, 0], "length": 5, "width": 5, "height": 5, "result": "new"})).unwrap();
        frames(&mut ws);
        ws.toasts.clear();
        ws.heavy_wait = std::time::Duration::ZERO;
        (ws, before)
    }

    fn said(ws: &Workspace, part: &str) -> usize {
        ws.toasts.iter().filter(|t| t.text.contains(part)).count()
    }

    #[test]
    fn a_canceled_way_out_with_the_card_open_opens_the_field_again() {
        let (mut ws, _) = slow_to_leave();
        ws.escape();
        assert!(ws.working.is_some());
        ws.cancel_working();
        frames(&mut ws);
        assert_eq!(mirroring(&mut ws).picks.len(), 1, "the field again, as it was");
        assert_eq!(ws.history.open, Some(place(&ws, "Mirror 01")));
        assert_eq!(said(&ws, "was left before"), 0);
        ws.escape();
        finish_working(&mut ws);
        assert!(!is_editing(&ws) && !ws.session.at_breakpoint());
    }

    /// With nothing to open again, one Cancel is the end of it: the breakpoint stays, which is said, and moves as any.
    #[test]
    fn a_canceled_way_out_without_the_field_leaves_the_breakpoint_and_says_so() {
        let ways: [(&str, &str, fn(&mut Workspace)); 4] = [
            ("card closed", "Mirror 01", |ws| ws.history.open = None),
            ("step deleted", "Fillet 01", |ws| {
                // The deletion itself is done at once.
                ws.heavy_wait = crate::workspace::working::WAIT_INLINE;
                let step = place(ws, "Mirror 01");
                crate::workspace::history::delete_step(ws, step);
                ws.heavy_wait = std::time::Duration::ZERO;
            }),
            ("other step", "Mirror 01", |ws| ws.open_history_step(0)),
            ("other tool", "Mirror 01", |ws| ws.tool = Tool::Project),
        ];
        for (way, next, leave) in ways {
            let (mut ws, before) = slow_to_leave();
            let whole = if way == "step deleted" { before.len() } else { before.len() + 1 };
            leave(&mut ws);
            mirror_tend(&mut ws);
            assert!(ws.working.is_some(), "{way}");
            ws.cancel_working();
            for _ in 0..3 {
                frames(&mut ws);
                assert!(ws.working.is_none(), "{way}: not started again");
            }
            let left = format!("The breakpoint was left before {next}; drag it down to see the later steps");
            assert_eq!(
                ws.toasts.iter().filter(|t| t.text == left).count(),
                1,
                "{way}: {:?}",
                ws.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
            );
            let open = match way {
                "other step" => Some(0),
                "other tool" => Some(place(&ws, "Mirror 01")),
                _ => None,
            };
            assert_eq!(ws.history.open, open, "{way}");
            assert_eq!(matches!(ws.tool, Tool::Project), way == "other tool", "{way}");
            // Work goes on, and the breakpoint moved down gives everything.
            ws.toasts.clear();
            ws.run("set_breakpoint", json!({}));
            finish_working(&mut ws);
            assert!(!ws.session.at_breakpoint(), "{way}");
            assert_eq!(names(&ws).len(), whole, "{way}");
            assert_eq!(said(&ws, "was left before"), 0, "{way}");
        }
    }

    /// A rebuild that fails by itself: its reason once, the breakpoint left once, and no second try.
    #[test]
    fn a_failed_way_out_is_not_tried_again() {
        for wait in [std::time::Duration::ZERO, crate::workspace::working::WAIT_INLINE] {
            for closed in [true, false] {
                let (mut ws, _) = slow_to_leave();
                ws.heavy_wait = wait;
                // A step that can't be replayed.
                ws.session.doc.future.last_mut().unwrap().entries.clear();
                if closed {
                    ws.history.open = None;
                    mirror_tend(&mut ws);
                } else {
                    ws.escape();
                }
                finish_working(&mut ws);
                assert_eq!(said(&ws, "older version"), 1, "{wait:?} {closed}");
                ws.toasts.retain(|t| !t.text.contains("older version"));
                for _ in 0..3 {
                    frames(&mut ws);
                    assert!(ws.working.is_none());
                }
                assert_eq!(said(&ws, "older version"), 0, "{wait:?} {closed}: no second try");
                assert_eq!(said(&ws, "was left before Mirror 01"), usize::from(closed), "{wait:?} {closed}");
                assert_eq!(is_editing(&ws), !closed, "{wait:?} {closed}");
            }
        }
    }

    /// The edited step moved away from the breakpoint, its card still open: its field can't open there again, so one
    /// Cancel or failure ends it.
    #[test]
    fn a_way_out_for_a_step_moved_later_is_tried_once() {
        for fails in [false, true] {
            for wait in [std::time::Duration::ZERO, crate::workspace::working::WAIT_INLINE] {
                if !fails && !wait.is_zero() {
                    continue; // Nothing to cancel.
                }
                let (mut ws, _) = slow_to_leave();
                let (from, end) = (place(&ws, "Mirror 01"), names(&ws).len());
                ws.run("move_step", json!({"step": from, "before": end})).unwrap();
                if fails {
                    ws.session.doc.future.last_mut().unwrap().entries.clear();
                }
                ws.heavy_wait = wait;
                mirror_tend(&mut ws);
                if fails {
                    finish_working(&mut ws);
                    assert_eq!(said(&ws, "older version"), 1, "{wait:?}");
                    ws.toasts.clear();
                } else {
                    ws.cancel_working();
                }
                for _ in 0..3 {
                    frames(&mut ws);
                    assert!(ws.working.is_none() && !is_editing(&ws), "{fails} {wait:?}");
                }
                assert_eq!(said(&ws, "older version"), 0, "{wait:?}: no second try");
                assert_eq!(said(&ws, "was left before Fillet 01"), 1, "{fails} {wait:?}");
                assert_eq!(ws.history.open, Some(place(&ws, "Mirror 01")), "{fails} {wait:?}");
                assert!(ws.session.selection.is_empty(), "{fails} {wait:?}");
            }
        }
    }

    /// Edit... on the other field, nothing changed, when the History can't be rebuilt: the first field is open again, and
    /// what is done there goes into the mirror or nowhere.
    #[test]
    fn a_failed_switch_of_fields_stays_on_the_step() {
        let (mut ws, _, block, _) = edited_with_later_steps(None);
        ws.run("primitive", json!({"kind": "box", "at": [0, 90, 0], "length": 5, "width": 5, "height": 5, "result": "new"})).unwrap();
        ws.session.doc.future.last_mut().unwrap().entries.clear();
        frames(&mut ws);
        let entries = |ws: &Workspace| ws.session.all_steps().into_iter().map(|h| (h.label, h.entries)).collect::<Vec<_>>();
        let before = entries(&ws);
        for changed in [false, true] {
            if changed {
                without_the_block(&mut ws, block);
            }
            ws.toasts.clear();
            click_row_link(&mut ws, MirrorField::Plane);
            assert_eq!(said(&ws, "older version"), 1, "{changed}");
            for _ in 0..3 {
                frames(&mut ws);
            }
            assert_eq!(mirroring(&mut ws).field, Some(MirrorField::Items), "{changed}");
            assert_eq!(ws.history.open, Some(place(&ws, "Mirror 01")), "{changed}");
            assert_eq!(ws.card.mirror_at.as_ref().map(|at| at.step), Some(place(&ws, "Mirror 01")), "{changed}");
            mirror_edit_end(&mut ws, true);
            frames(&mut ws);
            assert_eq!(entries(&ws), before, "{changed}: no step was edited");
        }
        // The step that can't be replayed gone, the change goes into the mirror and nothing else.
        let last = names(&ws).len() - 1;
        crate::workspace::history::delete_step(&mut ws, last);
        frames(&mut ws);
        click_row_link(&mut ws, MirrorField::Items);
        let (now, mirror) = (entries(&ws), place(&ws, "Mirror 01"));
        assert_eq!(step_params(&ws, mirror)["items"], json!([]));
        // (The fillet's edges are found again on every rebuild, so their numbers may differ.)
        let others = |list: Vec<(String, Vec<shapecraft_doc::LogEntry>)>| -> Vec<_> {
            let list = list.into_iter().filter(|(n, _)| !["Mirror 01", "Breakpoint", "Fillet 01"].contains(&n.as_str()));
            list.map(|(n, e)| (n, e.into_iter().map(|e| e.params).collect::<Vec<_>>())).collect()
        };
        assert_eq!(others(now), others(before[..before.len() - 1].to_vec()));
    }

    /// Another refusal takes the place of the one in the red bar at once; only the passing message waits.
    #[test]
    fn the_red_bar_always_says_the_current_reason() {
        let mut ws = mirror_scene();
        mirroring(&mut ws).plane = across(MirrorPlane::World(0));
        frames(&mut ws);
        let first = ws.mirror_refusal().map(str::to_string);
        assert!(first.is_some());
        ws.toasts.clear();
        mirroring(&mut ws).keep = false;
        let ctx = egui::Context::default();
        drawn(&ctx, &mut ws, 0.0, vec![]);
        let now = ws.preview.as_ref().and_then(|p| p.error.clone());
        assert_ne!(now, first);
        assert_eq!(ws.mirror_refusal(), now.as_deref());
        assert!(ws.toasts.is_empty(), "not said yet");
        drawn(&ctx, &mut ws, 0.31, vec![]);
        assert_eq!(ws.toasts.iter().map(|t| Some(&t.text)).collect::<Vec<_>>(), [now.as_ref()]);
    }

    /// A box with the Pattern - Linear tool started on it, the body picked.
    fn linear_scene() -> Workspace {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Linear card");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 10]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 5})).unwrap();
        s.active_sketch = None;
        s.selection = vec![shapecraft_doc::Pick::Body { body: s.doc.bodies[0].id }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(crate::workspace::toolbar::ToolKind::Pattern);
        assert!(matches!(ws.tool, Tool::Pattern(_)), "{:?}", ws.tool);
        ws.options_menu = Some(egui::pos2(0.0, 0.0));
        ws
    }

    #[test]
    fn the_linear_pattern_card_lists_every_setting() {
        let mut ws = linear_scene();
        assert_eq!(options_card(&ws).map(|(title, _)| title), Some("Pattern - Linear"));
        assert_eq!(
            card_labels(&ws),
            [
                "Bodies",
                "Faces",
                "Result",
                "Direction #1",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #2",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #3",
                "Distance Type",
                "Distance",
                "Quantity"
            ]
        );
        // A fresh tool repeats nothing yet, in any direction.
        let (_, rows) = options_card(&ws).unwrap();
        let shown: Vec<(&str, String)> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Choice(_, k, v, _) => Some((*k, (*v).to_string())),
                Row::Number(_, k, _, v, _) => Some((*k, v.to_string())),
                _ => None,
            })
            .collect();
        let fresh = |k: usize| DIR_KEYS[k].into_iter().zip(["Spacing", "0", "1"].map(String::from));
        assert_eq!(shown, (0..3).flat_map(fresh).collect::<Vec<_>>());
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        t.result = "subtract";
        assert_eq!(
            card_labels(&ws),
            [
                "Bodies",
                "Faces",
                "Result",
                "Subtract From",
                "Direction #1",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #2",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #3",
                "Distance Type",
                "Distance",
                "Quantity"
            ]
        );
    }

    /// A box with the Pattern - Linear tool started on two of its faces.
    fn linear_faces_scene() -> Workspace {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Linear faces");
        s.execute("primitive", &json!({"kind": "box", "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        s.selection = vec![shapecraft_doc::Pick::Face { body, face: 0 }, shapecraft_doc::Pick::Face { body, face: 1 }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(crate::workspace::toolbar::ToolKind::Pattern);
        assert!(matches!(&ws.tool, Tool::Pattern(t) if t.faces.is_some()), "{:?}", ws.tool);
        ws.options_menu = Some(egui::pos2(0.0, 0.0));
        ws
    }

    #[test]
    fn a_linear_card_of_faces_has_no_result() {
        let mut ws = linear_faces_scene();
        assert_eq!(
            card_labels(&ws),
            [
                "Bodies",
                "Faces",
                "Direction #1",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #2",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #3",
                "Distance Type",
                "Distance",
                "Quantity"
            ]
        );
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        (t.dirs[0].distance, t.dirs[0].count) = (20.0, 3);
        assert!(!ws.badges().iter().any(|(b, _)| *b == super::super::badges::Badge::Result));
    }

    #[test]
    fn the_cross_on_a_linear_face_chip_drops_that_face() {
        let mut ws = linear_faces_scene();
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        (t.active, t.dirs[1].distance, t.dirs[1].count) = (1, 20.0, 4);
        linear_drop(&mut ws, 1, 0);
        let t = linear_tool(&ws);
        assert_eq!(t.faces.as_ref().map(|f| f.1.clone()), Some(vec![1]));
        assert_eq!((t.active, t.dirs[1].distance, t.dirs[1].count), (1, 20.0, 4));
        linear_drop(&mut ws, 1, 0);
        assert_eq!(linear_tool(&ws).faces.as_ref().map(|f| f.1.len()), Some(1));
    }

    #[test]
    fn card_choices_drive_the_running_linear_pattern() {
        let mut ws = linear_scene();
        use super::super::tools::LinearDir;
        apply(&mut ws, Source::Options, "distance_type.0", json!("total"));
        apply(&mut ws, Source::Options, "distance.0", json!(30.0));
        apply(&mut ws, Source::Options, "count.0", json!(4));
        apply(&mut ws, Source::Options, "distance.1", json!(30.0));
        apply(&mut ws, Source::Options, "count.1", json!(2));
        apply(&mut ws, Source::Options, "distance.2", json!(-8.0));
        let Tool::Pattern(t) = &ws.tool else { panic!() };
        assert_eq!(
            t.dirs,
            [
                LinearDir { distance: 30.0, count: 4, total: true },
                LinearDir { distance: 30.0, count: 2, total: false },
                LinearDir { distance: -8.0, count: 1, total: false }
            ]
        );
        assert_eq!(t.active, 0, "a card edit doesn't take hold of its direction");
        // A direction the card doesn't have changes nothing.
        apply(&mut ws, Source::Options, "count.3", json!(9));
        apply(&mut ws, Source::Options, "count", json!(9));
        assert_eq!(linear_tool(&ws).dirs.map(|d| d.count), [4, 2, 1]);
        for r in ["new", "union", "subtract", "intersect", "subtract"] {
            apply(&mut ws, Source::Options, "result", json!(r));
            let Tool::Pattern(t) = &ws.tool else { panic!() };
            assert_eq!(t.result, r);
        }
    }

    /// The linear card is taller than a small window: it stays inside it, and what is cut off can be scrolled to.
    #[test]
    fn a_linear_card_taller_than_the_window_scrolls() {
        let ws = linear_scene();
        let (_, rows) = options_card(&ws).unwrap();
        let full = 52.0 + rows.iter().map(Row::height).sum::<f32>();
        assert!(full > 700.0, "{full}");
        assert_eq!(card_fit(full, 700.0), (700.0, full - 700.0));
        assert_eq!(card_fit(full, 1200.0), (full, 0.0), "a card that fits doesn't scroll");
    }

    #[test]
    fn a_card_quantity_past_the_grid_cap_toasts() {
        let mut ws = linear_scene();
        apply(&mut ws, Source::Options, "count.0", json!(200));
        apply(&mut ws, Source::Options, "count.1", json!(3));
        assert!(ws.toasts.iter().any(|t| t.text.contains("at most 500")), "{:?}", ws.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
        assert_eq!(linear_tool(&ws).dirs.map(|d| d.count), [200, 1, 1]);
        ws.toasts.clear();
        apply(&mut ws, Source::Options, "count.1", json!(2.5));
        assert!(ws.toasts.iter().any(|t| t.text.contains("whole number")));
        assert_eq!(linear_tool(&ws).dirs.map(|d| d.count), [200, 1, 1]);
    }

    /// Distance Type on the running tool: the distance shown stays, the copies move closer under Total.
    #[test]
    fn the_running_linear_patterns_distance_type_keeps_the_distance_shown() {
        let mut ws = linear_scene();
        let Tool::Pattern(t) = &mut ws.tool else { panic!() };
        (t.dirs[0].distance, t.dirs[0].count) = (20.0, 3);
        apply(&mut ws, Source::Options, "distance_type.0", json!("total"));
        let d = linear_tool(&ws).dirs[0];
        assert_eq!((d.distance, d.count, d.total, d.gap()), (20.0, 3, true, 10.0));
        assert!(!linear_tool(&ws).dirs[1].total, "the other directions keep their type");
        apply(&mut ws, Source::Options, "distance_type.0", json!("spacing"));
        let d = linear_tool(&ws).dirs[0];
        assert_eq!((d.distance, d.total, d.gap()), (20.0, false, 20.0));
    }

    #[test]
    fn a_curve_linear_pattern_has_no_card() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Curve card");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [10, 10], "radius": 3})).unwrap();
        let sketch = s.doc.sketches[0].id;
        s.selection = vec![shapecraft_doc::Pick::SketchEntity { sketch, entity: 0 }];
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(crate::workspace::toolbar::ToolKind::Pattern);
        assert!(matches!(ws.tool, Tool::Pattern(_)), "{:?}", ws.tool);
        assert!(options_card(&ws).is_none());
    }

    #[test]
    fn card_choices_drive_the_running_pattern() {
        let mut ws = circular_scene(false);
        apply(&mut ws, Source::Options, "spacing", json!("spacing"));
        apply(&mut ws, Source::Options, "orientation", json!("uniform"));
        apply(&mut ws, Source::Options, "count", json!(8));
        apply(&mut ws, Source::Options, "angle", json!(45.0));
        let Tool::CircularPattern(t) = &ws.tool else { panic!() };
        assert!(t.spacing && t.uniform && t.count == 8 && t.angle == 45.0);
        for r in ["new", "union", "subtract", "intersect", "subtract"] {
            apply(&mut ws, Source::Options, "result", json!(r));
            let Tool::CircularPattern(t) = &ws.tool else { panic!() };
            assert_eq!(t.result, r);
        }
    }

    /// Pattern - Circular running on `picks`, round Z, 5 over 270°, Uniform.
    fn running_pattern(s: shapecraft_engine::Session, picks: Vec<shapecraft_doc::Pick>) -> Workspace {
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.session.selection = picks;
        ws.start_tool(crate::workspace::toolbar::ToolKind::CircularPattern);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        assert!(t.set_about(&ws.session, super::super::tools::CircularAxis::Free(glam::DVec3::ZERO, glam::DVec3::Z)));
        (t.count, t.angle, t.uniform) = (5, 270.0, true);
        ws
    }

    fn kept_settings(t: &super::super::tools::CircularPatternTool) {
        assert_eq!((t.count, t.angle, t.uniform), (5, 270.0, true));
    }

    #[test]
    fn a_bodies_chip_cross_lets_go_of_that_body() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Two boxes");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [45, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let (a, b) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
        let mut ws = running_pattern(s, vec![shapecraft_doc::Pick::Body { body: a }, shapecraft_doc::Pick::Body { body: b }]);
        circular_drop(&mut ws, 0, 1);
        let t = circular_tool(&ws);
        assert_eq!(t.items, vec![a]);
        assert!(t.about.is_some());
        kept_settings(&t);
        assert_eq!(ws.session.selection, vec![shapecraft_doc::Pick::Body { body: a }]);
        // The last body stays, as a click on it does.
        circular_drop(&mut ws, 0, 0);
        assert_eq!(circular_tool(&ws).items, vec![a]);
    }

    #[test]
    fn a_faces_chip_cross_lets_go_of_that_face() {
        let (s, body, rib, ..) = ribbed_cylinder();
        let picks = rib.iter().map(|&face| shapecraft_doc::Pick::Face { body, face }).collect();
        let mut ws = running_pattern(s, picks);
        circular_drop(&mut ws, 1, 0);
        let t = circular_tool(&ws);
        assert_eq!(t.faces, Some((body, rib[1..].to_vec())));
        assert!(t.items.is_empty() && t.about.is_some());
        kept_settings(&t);
    }

    #[test]
    fn the_axis_chip_cross_lets_go_of_the_axis() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Box");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let a = s.doc.bodies[0].id;
        let mut ws = running_pattern(s, vec![shapecraft_doc::Pick::Body { body: a }]);
        circular_drop(&mut ws, 2, 0);
        let t = circular_tool(&ws);
        assert!(t.about.is_none() && t.turn.is_none());
        assert_eq!(t.items, vec![a]);
        kept_settings(&t);
    }

    fn step_volume(ws: &Workspace) -> f64 {
        ws.session.doc.bodies.iter().map(|b| ws.session.kernel.mass_props(&b.shape).unwrap().volume).sum()
    }

    /// A 10 × 10 × 5 box at x 20..30, repeated round Z: `count` in all over `angle`. Returns the step.
    fn box_ring(count: u32, angle: f64) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Box ring");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        let ring = json!({"items": [body.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": count, "angle": angle});
        s.execute("pattern_circular", &ring).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        (Workspace::new(s, crate::settings::Settings::default()), step)
    }

    /// The opened `box_ring` step's tool.
    fn ring_tool(ws: &Workspace) -> super::super::tools::CircularPatternTool {
        let Tool::CircularPattern(t) = &ws.tool else { panic!("no pattern tool") };
        t.clone()
    }

    #[test]
    fn a_moved_center_keeps_the_direction() {
        let (mut ws, step) = box_ring(4, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let mut t = ring_tool(&ws);
        assert!(t.set_center(glam::DVec3::new(10.0, 0.0, 0.0)));
        assert_eq!(t.pivot, glam::DVec3::new(10.0, 0.0, 0.0));
        assert_eq!(t.turn.unwrap().0, glam::DVec3::Z);
        assert_eq!(t.about, Some(super::super::tools::CircularAxis::Free(glam::DVec3::new(10.0, 0.0, 0.0), glam::DVec3::Z)));
        assert_eq!((t.count, t.angle), (4, 360.0), "the settings stay");
        // Straight below the box's middle (25, 0, 2.5): the arm is still a unit vector square to Z.
        assert!(t.set_center(glam::DVec3::new(25.0, 0.0, 0.0)));
        let (d, arm) = t.turn.unwrap();
        assert!((arm.length() - 1.0).abs() < 1e-9 && arm.dot(d).abs() < 1e-9);
        assert!(t.request(t.angle).is_some());
    }

    #[test]
    fn a_tool_without_an_axis_has_no_center_to_move() {
        let (mut ws, _) = box_ring(4, 360.0);
        ws.session.selection = vec![shapecraft_doc::Pick::Body { body: ws.session.doc.bodies[0].id }];
        let mut t = super::super::tools::CircularPatternTool::from_selection(&ws.session).unwrap();
        let was = t.pivot;
        assert!(!t.set_center(glam::DVec3::ONE));
        assert_eq!(t.pivot, was);
    }

    /// `box_ring`, its step opened with its tool, picking the center.
    fn picking_ring() -> (Workspace, usize) {
        let (mut ws, step) = box_ring(4, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        sync_circular_step(&mut ws);
        toggle_center_picking(&mut ws);
        (ws, step)
    }

    fn synced(ws: &mut Workspace) {
        for _ in 0..3 {
            sync_circular_step(ws);
        }
    }

    #[test]
    fn a_picked_center_goes_into_the_step_and_picking_stays_on() {
        let (mut ws, step) = picking_ring();
        assert!(ring_tool(&ws).picking_center);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!() };
        assert!(t.set_center(glam::DVec3::new(10.0, 0.0, 0.0)));
        synced(&mut ws);
        let p = step_params(&ws, step);
        assert!(same_value(&p["origin"], &json!([10.0, 0.0, 0.0])) && same_value(&p["axis"], &json!([0.0, 0.0, 1.0])), "{p}");
        assert_eq!(p["count"], json!(4));
        let t = ring_tool(&ws);
        assert!(t.picking_center, "the rebuilt tool is still picking");
        assert_eq!(t.pivot, glam::DVec3::new(10.0, 0.0, 0.0));
        toggle_center_picking(&mut ws);
        assert!(!ring_tool(&ws).picking_center);
    }

    #[test]
    fn a_center_picked_on_a_pattern_about_an_edge_keeps_the_edges_direction() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "About an edge");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        let shape = s.doc.bodies[0].shape.clone();
        // An upright edge of the box.
        let edge = (0..s.kernel.edge_count(&shape).unwrap())
            .find(|e| s.kernel.axis_of(&shape, shapecraft_kernel::SubShape::Edge(*e)).ok().flatten().is_some_and(|a| a.dir.z.abs() > 0.99))
            .unwrap();
        s.execute("pattern_circular", &json!({"items": [body.0], "about": {"body": body.0, "edge": edge}, "count": 4})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        sync_circular_step(&mut ws);
        let dir = ring_tool(&ws).turn.unwrap().0;
        toggle_center_picking(&mut ws);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!() };
        assert!(t.set_center(glam::DVec3::ZERO));
        synced(&mut ws);
        let p = step_params(&ws, step);
        assert!(p.get("about").is_none_or(Value::is_null), "{p}");
        assert!(same_value(&p["origin"], &json!([0.0, 0.0, 0.0])) && same_value(&p["axis"], &json!(dir.to_array())), "{p}");
    }

    #[test]
    fn picking_a_center_without_a_click_leaves_the_step_alone() {
        let (mut ws, step) = box_ring(4, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        sync_circular_step(&mut ws);
        let (before, depth) = (step_params(&ws, step), ws.session.undo_depth());
        toggle_center_picking(&mut ws);
        synced(&mut ws);
        toggle_center_picking(&mut ws);
        synced(&mut ws);
        assert_eq!(step_params(&ws, step), before);
        assert_eq!(ws.session.undo_depth(), depth);
    }

    #[test]
    fn escape_while_picking_a_center_only_ends_the_picking() {
        let (mut ws, step) = picking_ring();
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!() };
        assert!(t.set_center(glam::DVec3::new(10.0, 0.0, 0.0)));
        synced(&mut ws);
        ws.escape();
        let t = ring_tool(&ws);
        assert!(!t.picking_center && t.step.is_some() && ws.history.open == Some(step));
        assert!(same_value(&step_params(&ws, step)["origin"], &json!([10.0, 0.0, 0.0])));
    }

    /// A Ø40 × 30 cylinder with a 3 × 2 × 20 rib on its +X side: (session, body, rib faces, cylinder volume, rib volume).
    fn ribbed_cylinder() -> (shapecraft_engine::Session, ItemId, Vec<u32>, f64, f64) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Ribbed");
        s.execute("primitive", &json!({"kind": "cylinder", "diameter": 40, "height": 30})).unwrap();
        let cyl = s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume;
        s.execute("primitive", &json!({"kind": "box", "at": [20.5, 0, 5], "length": 3, "width": 2, "height": 20})).unwrap();
        let (a, b) = (s.doc.bodies[0].id.0, s.doc.bodies[1].id.0);
        s.execute("union", &json!({"target": a, "tools": [b]})).unwrap();
        let v = s.execute("inspect", &json!({})).unwrap().value;
        let rib: Vec<u32> = v["bodies"][0]["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["center"][0].as_f64().is_some_and(|x| x > 19.0))
            .map(|f| f["face"].as_u64().unwrap() as u32)
            .collect();
        let r = s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume - cyl;
        let body = s.doc.bodies[0].id;
        (s, body, rib, cyl, r)
    }

    /// The rib repeated 6 times round the cylinder's axis, as one faces step: (workspace, step, body, rib faces,
    /// cylinder volume, rib volume).
    fn rib_ring() -> (Workspace, usize, ItemId, Vec<u32>, f64, f64) {
        let (mut s, body, rib, cyl, r) = ribbed_cylinder();
        s.execute("pattern_circular", &json!({"body": body.0, "faces": rib, "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        (Workspace::new(s, crate::settings::Settings::default()), step, body, rib, cyl, r)
    }

    fn step_params(ws: &Workspace, step: usize) -> Value {
        ws.session.all_steps()[step].entries[0].params.clone()
    }

    fn circular_tool(ws: &Workspace) -> super::super::tools::CircularPatternTool {
        if let Tool::CircularPattern(t) = &ws.tool { Some(t.clone()) } else { None }.unwrap()
    }

    fn circular_slot(label: &str) -> Slot {
        *step_picks::slots("pattern_circular").iter().find(|s| s.label == label).unwrap()
    }

    #[test]
    fn a_circular_pattern_step_reopens_its_tool() {
        let (mut ws, step) = box_ring(6, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = circular_tool(&ws);
        assert_eq!((t.count, t.items.len(), t.angle), (6, 1, 360.0));
        assert_eq!(t.step.map(|s| s.0), Some(step));
        assert!(t.about.is_some() && t.faces.is_none());

        let (mut ws, step, body, rib, ..) = rib_ring();
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = circular_tool(&ws);
        assert_eq!(t.faces, Some((body, rib)));
        assert!(t.items.is_empty() && t.about.is_some() && t.step.is_some());
    }

    #[test]
    fn the_history_card_edits_the_pattern_in_place() {
        let (mut ws, step) = box_ring(6, 360.0);
        ws.open_history_step(step);
        apply(&mut ws, Source::Step(step), "count", json!(12.0));
        assert_eq!(step_params(&ws, step)["count"], json!(12));
        assert_eq!(ws.session.all_steps().iter().filter(|h| h.kind == "pattern_circular").count(), 1);
        assert_eq!(ws.session.doc.bodies.len(), 12);

        let (mut ws, step, _, _, cyl, r) = rib_ring();
        ws.open_history_step(step);
        apply(&mut ws, Source::Step(step), "count", json!(12.0));
        assert_eq!(step_params(&ws, step)["count"], json!(12));
        assert_eq!(ws.session.doc.bodies.len(), 1);
        assert!((step_volume(&ws) - (cyl + 12.0 * r)).abs() < 1e-6 * cyl, "{} vs {}", step_volume(&ws), cyl + 12.0 * r);
    }

    #[test]
    fn spacing_round_trips_through_the_history_card() {
        let (mut ws, step) = box_ring(4, 360.0);
        ws.open_history_step(step);
        apply(&mut ws, Source::Step(step), "spacing", json!("spacing"));
        assert_eq!(step_params(&ws, step)["angle"], json!(360.0), "the total stays");
        assert_eq!(card_value(&ws, step, "angle"), Some(90.0));
        apply(&mut ws, Source::Step(step), "angle", json!(60.0));
        assert_eq!(step_params(&ws, step)["angle"], json!(180.0), "60 × 3");
        assert_eq!(card_value(&ws, step, "angle"), Some(60.0));
        apply(&mut ws, Source::Step(step), "spacing", json!("total"));
        assert_eq!(card_value(&ws, step, "angle"), Some(180.0));
    }

    #[test]
    fn repicking_faces_clears_bodies_on_the_step() {
        let (mut s, body, rib, cyl, r) = ribbed_cylinder();
        s.execute("primitive", &json!({"kind": "box", "at": [100, 0, 0], "length": 4, "width": 4, "height": 4})).unwrap();
        let other = s.doc.bodies[1].id;
        s.execute("pattern_circular", &json!({"items": [other.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_picks::begin(&mut ws, step, circular_slot("Faces"), serde_json::Map::new());
        for &face in &rib {
            step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body, face }));
        }
        step_picks::end(&mut ws, true);
        let p = step_params(&ws, step);
        assert!(ws.session.all_steps()[step].error.is_none(), "{:?}", ws.session.all_steps()[step].error);
        assert_eq!(p["faces"], json!(rib), "{p}");
        assert!(p.get("items").is_none(), "{p}");
        let ribbed = ws.session.kernel.mass_props(&ws.session.doc.body(body).unwrap().shape).unwrap().volume;
        assert!((ribbed - (cyl + 6.0 * r)).abs() < 1e-6 * cyl);
    }

    #[test]
    fn a_faces_step_card_has_no_result_row() {
        let (ws, step, _, rib, ..) = rib_ring();
        let (title, rows, _) = step_rows(&ws, step).unwrap();
        assert!(title.contains("Pattern - Circular"), "{title}");
        let labels: Vec<(&str, Option<usize>)> = rows
            .iter()
            .map(|r| match r {
                Row::Picks(l, _, n) => (*l, Some(*n)),
                Row::Chips(l, _)
                | Row::Switch(l, ..)
                | Row::Segments(l, ..)
                | Row::Choice(l, ..)
                | Row::Number(l, ..)
                | Row::List(l, ..)
                | Row::Section(l) => (*l, None),
            })
            .collect();
        assert_eq!(
            labels,
            [
                ("Bodies", Some(0)),
                ("Faces", Some(rib.len())),
                ("Center", Some(1)),
                ("Angle Type", None),
                ("Angle", None),
                ("Orientation", None),
                ("Quantity", None)
            ]
        );
        let (ws, step) = box_ring(6, 360.0);
        let (_, rows, _) = step_rows(&ws, step).unwrap();
        assert!(matches!(rows.first(), Some(Row::Picks("Bodies", _, 1))));
        assert!(matches!(rows.last(), Some(Row::Segments("Result", ..))));
    }

    /// Return on an opened step's tool changes that step; no second pattern is made.
    #[test]
    fn return_on_an_opened_pattern_edits_its_step() {
        let (mut ws, step) = box_ring(6, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        ws.tool = Tool::CircularPattern(super::super::tools::CircularPatternTool { count: 8, ..circular_tool(&ws) });
        ws.commit_tool();
        assert_eq!(step_params(&ws, step)["count"], json!(8));
        assert_eq!(ws.session.all_steps().iter().filter(|h| h.kind == "pattern_circular").count(), 1);
        assert_eq!(ws.session.doc.bodies.len(), 8);
        assert_eq!(ws.tool.opened_step().map(|s| s.0), Some(step), "its tool stays");
        apply(&mut ws, Source::Step(step), "count", json!(10.0));
        ws.commit_tool();
        assert_eq!(step_params(&ws, step)["count"], json!(10), "Return keeps the card's count");
    }

    /// Changes made on an opened step's canvas tool reach the step at once, with nothing typed; Done keeps them.
    #[test]
    fn canvas_changes_on_an_opened_pattern_reach_its_step() {
        let (mut ws, step) = box_ring(6, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let depth = ws.session.undo_depth();
        ws.badge_pick(super::super::badges::Badge::Orientation, 0);
        sync_circular_step(&mut ws);
        assert_eq!(step_params(&ws, step)["orientation"], json!("uniform"), "the badge reaches the step");
        ws.tool = Tool::CircularPattern(super::super::tools::CircularPatternTool { count: 8, ..circular_tool(&ws) });
        ws.press_done();
        assert_eq!(step_params(&ws, step)["count"], json!(8), "Done keeps the count");
        assert_eq!(step_params(&ws, step)["orientation"], json!("uniform"));
        assert!(matches!(ws.tool, Tool::Idle) && ws.history.open.is_none());
        assert_eq!(ws.session.doc.bodies.len(), 8);
        assert_eq!(ws.session.all_steps().iter().filter(|h| h.kind == "pattern_circular").count(), 1);

        // Cancel goes back to how the step was when it opened.
        ws.open_history_step(step);
        step_tool(&mut ws);
        ws.tool = Tool::CircularPattern(super::super::tools::CircularPatternTool { count: 4, ..circular_tool(&ws) });
        sync_circular_step(&mut ws);
        assert_eq!(ws.session.doc.bodies.len(), 4);
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        assert_eq!(step_params(&ws, step)["count"], json!(8));
        assert!(ws.session.undo_depth() >= depth);
    }

    /// Pulling an opened circular pattern step shows the rebuilt model before release; nothing is committed while held.
    #[test]
    fn a_held_circular_pattern_step_shows_the_pull_before_release() {
        let (mut ws, step) = box_ring(6, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let Tool::CircularPattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.count = 8;
        t.dragging = Some((0.0, 0.0));
        settle(&mut ws);
        assert_eq!(ws.shown_doc().bodies.len(), 8, "the pull shows");
        assert_eq!(ws.session.doc.bodies.len(), 6, "nothing committed while held");
    }

    /// An undo while the step is open moves its tool back rather than being written over.
    #[test]
    fn an_undo_on_an_opened_pattern_moves_its_tool() {
        let (mut ws, step) = box_ring(6, 360.0);
        ws.open_history_step(step);
        step_tool(&mut ws);
        ws.tool = Tool::CircularPattern(super::super::tools::CircularPatternTool { count: 8, ..circular_tool(&ws) });
        sync_circular_step(&mut ws);
        let _ = ws.run("undo", json!({}));
        sync_circular_step(&mut ws);
        assert_eq!((circular_tool(&ws).count, step_params(&ws, step)["count"].clone()), (6, json!(6)));
        sync_circular_step(&mut ws);
        assert_eq!(step_params(&ws, step)["count"], json!(6), "it stays undone");
    }

    /// Opening a step whose count is a variable changes nothing: no edit, no undo step, the expression kept.
    #[test]
    fn opening_a_pattern_with_an_expression_count_leaves_it_be() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Expression count");
        s.execute("set_variable", &json!({"name": "n", "value": "6"})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("pattern_circular", &json!({"items": [body.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": "n"})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let (before, depth) = (step_params(&ws, step), ws.session.undo_depth());
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(circular_tool(&ws).count, 6);
        for _ in 0..3 {
            sync_circular_step(&mut ws);
        }
        ws.press_done();
        assert_eq!(step_params(&ws, step), before);
        assert_eq!(ws.session.undo_depth(), depth);
    }

    /// A Spacing ring: 4 copies of a box round Z over `angle` (the whole spread), its step opened. Returns the step.
    fn spacing_ring(angle: f64) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Spacing count");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        let ring = json!({"items": [body.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4, "angle": angle, "spacing": true});
        s.execute("pattern_circular", &ring).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        sync_circular_step(&mut ws);
        (ws, step)
    }

    /// Spacing on, 4 over 240° (80° apart): Quantity 3 from the card keeps 80° apart, so the spread is 160°. A full
    /// circle of 4 (90° apart) made 3 keeps 90° too: 180°.
    #[test]
    fn a_card_quantity_on_a_spacing_pattern_keeps_the_spacing() {
        for (angle, total) in [(240.0, 160.0), (360.0, 180.0)] {
            let (mut ws, step) = spacing_ring(angle);
            let depth = ws.session.undo_depth();
            apply(&mut ws, Source::Step(step), "count", json!(3.0));
            for _ in 0..3 {
                sync_circular_step(&mut ws);
            }
            let p = step_params(&ws, step);
            assert_eq!((p["count"].clone(), p["angle"].as_f64()), (json!(3), Some(total)), "{p}");
            assert_eq!(ws.session.undo_depth(), depth + 1, "one edit");
        }
    }

    /// Quantity from the card and from the canvas tool make the same step.
    #[test]
    fn a_spacing_quantity_from_the_card_and_the_canvas_agree() {
        for angle in [240.0, 360.0] {
            let (mut card, step) = spacing_ring(angle);
            apply(&mut card, Source::Step(step), "count", json!(3.0));
            sync_circular_step(&mut card);
            let (mut canvas, _) = spacing_ring(angle);
            canvas.tool = Tool::CircularPattern(super::super::tools::CircularPatternTool { count: 3, ..circular_tool(&canvas) });
            sync_circular_step(&mut canvas);
            let (a, b) = (step_params(&card, step), step_params(&canvas, step));
            for key in CIRCULAR_KEYS {
                assert!(same_circular(key, a.get(*key), b.get(*key)), "{key}: card {a}, canvas {b}");
            }
        }
    }

    /// Three 20 × 20 × 10 posts at +X, +Y and −X and a block standing 2 mm into the first, patterned four times
    /// about Z with `result`: one copy lands in the second post, one in the third. (workspace, step, [a, b, c, block])
    fn posts(result: &str) -> (Workspace, usize, [ItemId; 4]) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Posts");
        let mut ids = Vec::new();
        for (lo, hi) in [([10, -10], [30, 10]), ([-10, 10], [10, 30]), ([-30, -10], [-10, 10]), ([28, -2], [32, 2])] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": lo, "opposite": hi})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
            ids.push(s.doc.bodies.last().unwrap().id);
        }
        // The last extrude left its cap picked; the pattern is of the block alone.
        s.selection.clear();
        let ring = json!({"items": [ids[3].0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4, "result": result});
        s.execute("pattern_circular", &ring).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        (ws, step, [ids[0], ids[1], ids[2], ids[3]])
    }

    /// With Union, Intersect or Subtract the card names the bodies the copies went into, under a Result row that
    /// says which it is.
    #[test]
    fn a_combining_circular_pattern_card_names_the_bodies_it_works_on() {
        for (result, label, name) in
            [("union", "Union With", "Union"), ("intersect", "Intersect With", "Intersect"), ("subtract", "Subtract From", "Subtract")]
        {
            let (ws, step, [_, b, c, _]) = posts(result);
            let (_, rows, _) = step_rows(&ws, step).unwrap();
            let Some(Row::Segments("Result", sub, icons_, lit, "result", values)) = rows.get(rows.len() - 2) else {
                panic!("{result}: no Result row before the last")
            };
            assert_eq!(*sub, name);
            assert_eq!(*values, ["new", "union", "intersect", "subtract"]);
            assert_eq!(*icons_, [Icon::Body, Icon::Union, Icon::Intersect, Icon::Subtract]);
            assert_eq!(values[*lit], result);
            assert!(matches!(rows.last(), Some(Row::Picks(l, "body", 2)) if *l == label), "{result}");
            assert_eq!(cut_list(&ws, step), Some(vec![b, c]));
        }
        let (ws, step) = box_ring(6, 360.0);
        let (_, rows, _) = step_rows(&ws, step).unwrap();
        assert!(matches!(rows.last(), Some(Row::Segments("Result", "New Body", ..))));
    }

    /// Edit... on the row picks the bodies again; they stay when the Result changes.
    #[test]
    fn a_circular_pattern_card_picks_its_target_bodies() {
        let (mut ws, step, [_, b, c, _]) = posts("subtract");
        cut_begin(&mut ws, step, true);
        cut_done(&mut ws, step);
        assert!(ws.cut_edit.is_some(), "an empty list is refused");
        ws.cut_edit.as_mut().unwrap().1.push(b);
        cut_done(&mut ws, step);
        assert!(ws.cut_edit.is_none());
        assert_eq!(cut_list(&ws, step), Some(vec![b]));
        let volume = |ws: &Workspace, id: ItemId| ws.session.kernel.mass_props(&ws.session.doc.body(id).unwrap().shape).unwrap().volume;
        assert!((volume(&ws, c) - 4000.0).abs() < 1e-6, "the third post is no longer cut");
        assert!((volume(&ws, b) - 3920.0).abs() < 1e-6);
        assert_eq!(ws.session.all_steps()[step].entries[0].params["from"], json!([b.0]));
        apply(&mut ws, Source::Step(step), "result", json!("union"));
        let (_, rows, _) = step_rows(&ws, step).unwrap();
        assert!(matches!(rows.last(), Some(Row::Picks("Union With", "body", 1))));
        assert_eq!(cut_list(&ws, step), Some(vec![b]));
    }

    /// A 10 × 10 × 5 box at x -5..5 patterned along X with `extra` over `{count 3, spacing 20}`; or, with `post`,
    /// a 4 × 4 block reaching halfway into a 20 × 20 post at x 10..30 with one copy 10 mm on.
    fn lane_row(post: bool, extra: Value) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Lane row");
        let mut p = if post {
            s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 4, "width": 4, "height": 10})).unwrap();
            s.execute("primitive", &json!({"kind": "box", "at": [20, 0, 0], "length": 20, "width": 20, "height": 10})).unwrap();
            json!({"items": [s.doc.bodies[0].id.0], "direction": [1, 0, 0], "spacing": 10, "count": 2})
        } else {
            s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
            json!({"items": [s.doc.bodies[0].id.0], "direction": [1, 0, 0], "spacing": 20, "count": 3})
        };
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        s.execute("pattern", &p).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        (Workspace::new(s, crate::settings::Settings::default()), step)
    }

    /// A 10 × 10 × 5 box at x -5..5 patterned with `directions` (X, Y, Z) and `extra`: the workspace and the step.
    fn grid_row(directions: Value, extra: Value) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Grid row");
        s.execute("set_variable", &json!({"name": "n", "value": "3"})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let mut p = json!({"items": [s.doc.bodies[0].id.0], "directions": directions});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        s.execute("pattern", &p).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        (Workspace::new(s, crate::settings::Settings::default()), step)
    }

    fn dir(distance: f64, count: u32, total: bool) -> LinearDir {
        LinearDir { distance, count, total }
    }

    #[test]
    fn a_grid_step_reopens_with_its_directions_and_pivot() {
        let dirs =
            json!([{"distance": 20, "count": 3}, {"distance": 30, "count": 2, "distance_type": "total"}, {"distance": 0, "count": 1}]);
        let (mut ws, step) = grid_row(dirs, json!({"pivot": [5, 5, 5]}));
        assert_eq!(ws.session.doc.bodies.len(), 6);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = linear_tool(&ws);
        assert_eq!(t.dirs, [dir(20.0, 3, false), dir(30.0, 2, true), LinearDir::OFF]);
        assert_eq!((t.active, t.pivot), (0, glam::DVec3::splat(5.0)));
        // What the opened tool asks for is the grid, where the gizmo stands included.
        let (_, v) = t.request(t.dirs[0].distance);
        assert_eq!(v["directions"].as_array().map(Vec::len), Some(3), "{v}");
        assert_eq!(v["pivot"], json!([5.0, 5.0, 5.0]));
        assert!(v.get("direction").is_none() && v.get("spacing").is_none(), "{v}");
    }

    #[test]
    fn an_old_step_opens_on_its_axis() {
        let (mut ws, step) = lane_row(false, json!({"direction": [0, -1, 0], "spacing": 4, "count": 3, "distance_type": "total"}));
        assert_eq!(card_value(&ws, step, "distance.1"), Some(-8.0));
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = linear_tool(&ws);
        assert_eq!(t.dirs, [LinearDir::OFF, dir(-8.0, 3, true), LinearDir::OFF]);
        assert_eq!(t.active, 0);
    }

    /// A box repeated along −Y in the single-direction form, its gap `n + 1` and quantity `n` typed, with n = 3, as
    /// Total (a span of 8): the workspace and the step.
    fn old_expression_row() -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Old expressions");
        s.execute("set_variable", &json!({"name": "n", "value": "3"})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let old =
            json!({"items": [s.doc.bodies[0].id.0], "direction": [0, -1, 0], "spacing": "n + 1", "count": "n", "distance_type": "total"});
        s.execute("pattern", &old).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        (Workspace::new(s, crate::settings::Settings::default()), step)
    }

    #[test]
    fn an_unchanged_opened_old_step_writes_nothing() {
        let (mut ws, step) = old_expression_row();
        let (before, depth) = (step_params(&ws, step), ws.session.undo_depth());
        ws.open_history_step(step);
        step_tool(&mut ws);
        for _ in 0..3 {
            sync_linear_step(&mut ws);
        }
        ws.press_done();
        assert_eq!(step_params(&ws, step), before);
        assert_eq!(ws.session.undo_depth(), depth);
    }

    /// An older step's typed quantity and distance go with it into its direction: the span for Total, its side kept.
    #[test]
    fn an_old_steps_expressions_go_into_its_direction() {
        let (mut ws, step) = old_expression_row();
        assert_eq!(card_value(&ws, step, "distance.1"), Some(-8.0));
        apply(&mut ws, Source::Step(step), "distance.0", json!(25.0));
        let p = step_params(&ws, step);
        assert_eq!(p["directions"][0], json!({"distance": 25.0, "count": 1}), "{p}");
        assert_eq!(p["directions"][1]["count"], json!("n"), "{p}");
        assert_eq!(p["directions"][1]["distance_type"], json!("total"), "{p}");
        for old in ["direction", "spacing", "count", "distance_type"] {
            assert!(p.get(old).is_none(), "{old} stays in {p}");
        }
        assert!(ws.session.all_steps()[step].error.is_none(), "{:?}", ws.session.all_steps()[step].error);
        assert_eq!(card_value(&ws, step, "distance.1"), Some(-8.0), "{p}");
        assert_eq!(ws.session.doc.bodies.len(), 3);
        // Both still follow the variable: 5 of them, 6 apart.
        ws.session.execute("set_variable", &json!({"name": "n", "value": "5"})).unwrap();
        assert_eq!(ws.session.doc.bodies.len(), 5);
        assert_eq!(card_value(&ws, step, "distance.1"), Some(-24.0));
    }

    #[test]
    fn an_expression_count_survives_an_edit_to_another_direction() {
        let dirs = json!([{"distance": 20, "count": "n"}, {"distance": 0, "count": 1}, {"distance": 0, "count": 1}]);
        let (mut ws, step) = grid_row(dirs, json!({}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(linear_tool(&ws).dirs[0].count, 3);
        apply(&mut ws, Source::Step(step), "distance.1", json!(15.0));
        apply(&mut ws, Source::Step(step), "count.1", json!(2.0));
        sync_linear_step(&mut ws);
        let p = step_params(&ws, step);
        assert_eq!(p["directions"][0]["count"], json!("n"), "{p}");
        assert_eq!(p["directions"][1], json!({"distance": 15.0, "count": 2}), "{p}");
        assert_eq!(ws.session.doc.bodies.len(), 6);
        assert_eq!(linear_tool(&ws).dirs[1], dir(15.0, 2, false), "the opened tool takes the card's edit");
    }

    #[test]
    fn an_opened_grid_keeps_a_negative_direction() {
        let dirs = json!([{"distance": 20, "count": 2}, {"distance": 0, "count": 1}, {"distance": -7, "count": 2}]);
        let (mut ws, step) = grid_row(dirs, json!({}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dirs[0].count = 3;
        sync_linear_step(&mut ws);
        let p = step_params(&ws, step);
        assert_eq!((p["directions"][0]["count"].clone(), p["directions"][2]["distance"].as_f64()), (json!(3), Some(-7.0)), "{p}");
        assert_eq!(linear_tool(&ws).dirs[2], dir(-7.0, 2, false));
    }

    #[test]
    fn editing_a_closed_grid_step_from_history_keeps_total_as_its_span() {
        let dirs =
            json!([{"distance": 30, "count": 4, "distance_type": "total"}, {"distance": 0, "count": 1}, {"distance": 0, "count": 1}]);
        let (mut ws, step) = grid_row(dirs, json!({}));
        apply(&mut ws, Source::Step(step), "distance.0", json!(12.0));
        let p = step_params(&ws, step);
        assert_eq!(p["directions"][0], json!({"distance": 12.0, "count": 4, "distance_type": "total"}), "{p}");
        // More of them sit closer together over the same span.
        apply(&mut ws, Source::Step(step), "count.0", json!(7.0));
        let p = step_params(&ws, step);
        assert_eq!(p["directions"][0], json!({"distance": 12.0, "count": 7, "distance_type": "total"}), "{p}");
        let max_x = ws.session.doc.bodies.iter().filter_map(|b| b.mesh.bounds()).map(|(_, hi)| hi[0]).fold(f32::MIN, f32::max);
        assert!((max_x - 17.0).abs() < 1e-3, "{max_x}");
        // Distance Type keeps the distance shown: as the gap, the row grows.
        apply(&mut ws, Source::Step(step), "distance_type.0", json!("spacing"));
        assert_eq!(step_params(&ws, step)["directions"][0], json!({"distance": 12.0, "count": 7}));
        // A quantity that is no whole number changes nothing.
        apply(&mut ws, Source::Step(step), "count.1", json!(2.5));
        assert_eq!(step_params(&ws, step)["directions"][1], json!({"distance": 0.0, "count": 1}));
    }

    /// A step along a direction off the world axes stays as it is: one direction, turned to it.
    #[test]
    fn an_off_axis_old_step_keeps_its_one_direction() {
        let (mut ws, step) = lane_row(false, json!({"direction": [1, 1, 0]}));
        assert_eq!(card_value(&ws, step, "distance.0"), Some(20.0));
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = linear_tool(&ws);
        assert_eq!((t.dirs[0], t.active), (dir(20.0, 3, false), 0));
        assert!(t.frame.axes[0].distance(glam::DVec3::new(1.0, 1.0, 0.0).normalize()) < 1e-9, "{:?}", t.frame.axes);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dirs[0].count = 4;
        sync_linear_step(&mut ws);
        apply(&mut ws, Source::Step(step), "distance.0", json!(25.0));
        // The other two have nowhere to go.
        apply(&mut ws, Source::Step(step), "distance.1", json!(9.0));
        let p = step_params(&ws, step);
        assert_eq!((p["count"].clone(), p["spacing"].clone(), p["direction"].clone()), (json!(4), json!(25.0), json!([1, 1, 0])), "{p}");
        assert!(p.get("directions").is_none(), "{p}");
    }

    /// A Quantity from the card leaves a typed gap of a step off the world axes as it was typed.
    #[test]
    fn a_quantity_edit_keeps_the_typed_spacing_of_an_off_axis_step() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Off axis");
        s.execute("set_variable", &json!({"name": "n", "value": "19"})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        s.execute("pattern", &json!({"items": [s.doc.bodies[0].id.0], "direction": [1, 1, 0], "spacing": "n + 1", "count": 3})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        apply(&mut ws, Source::Step(step), "count.0", json!(4.0));
        let p = step_params(&ws, step);
        assert_eq!((p["count"].clone(), p["spacing"].clone()), (json!(4), json!("n + 1")), "{p}");
        assert_eq!(ws.session.doc.bodies.len(), 4);
    }

    fn linear_tool(ws: &Workspace) -> super::super::tools::PatternTool {
        let Tool::Pattern(t) = &ws.tool else { panic!("no linear pattern tool: {:?}", ws.tool) };
        t.clone()
    }

    fn linear_slot(label: &str) -> Slot {
        *step_picks::slots("pattern").iter().find(|s| s.label == label).unwrap()
    }

    /// A 60 x 20 x 10 slab with a 2 x 10 x 3 rib on top at x -21..-19: the session, its body, the rib's faces and
    /// the slab's volume.
    fn ribbed_slab() -> (shapecraft_engine::Session, ItemId, Vec<u32>, f64) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Ribbed slab");
        s.execute("primitive", &json!({"kind": "box", "length": 60, "width": 20, "height": 10})).unwrap();
        let slab = s.kernel.mass_props(&s.doc.bodies[0].shape).unwrap().volume;
        s.execute("primitive", &json!({"kind": "box", "at": [-20, 0, 10], "length": 2, "width": 10, "height": 3})).unwrap();
        let (a, b) = (s.doc.bodies[0].id.0, s.doc.bodies[1].id.0);
        s.execute("union", &json!({"target": a, "tools": [b]})).unwrap();
        let v = s.execute("inspect", &json!({})).unwrap().value;
        let rib: Vec<u32> = v["bodies"][0]["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["center"][2].as_f64().is_some_and(|z| z > 10.5))
            .map(|f| f["face"].as_u64().unwrap() as u32)
            .collect();
        assert_eq!(rib.len(), 5);
        let body = s.doc.bodies[0].id;
        (s, body, rib, slab)
    }

    /// The rib repeated twice along X, 10 apart: the workspace and the step.
    fn rib_row() -> (Workspace, usize, ItemId, Vec<u32>) {
        let (mut s, body, rib, _) = ribbed_slab();
        s.execute("pattern", &json!({"body": body.0, "faces": rib, "direction": [1, 0, 0], "spacing": 10, "count": 2})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        (Workspace::new(s, crate::settings::Settings::default()), step, body, rib)
    }

    #[test]
    fn a_linear_step_of_faces_lists_its_faces() {
        let (ws, step, _, rib) = rib_row();
        assert_eq!(
            step_labels(&ws, step),
            [
                "Bodies",
                "Faces",
                "Direction #1",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #2",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #3",
                "Distance Type",
                "Distance",
                "Quantity"
            ]
        );
        let h = &ws.session.all_steps()[step];
        assert_eq!(step_picks::picks(h, &linear_slot("Faces")).len(), rib.len());
        assert!(step_picks::picks(h, &linear_slot("Bodies")).is_empty());
    }

    #[test]
    fn a_linear_step_of_faces_opens_with_its_faces() {
        let (mut ws, step, body, rib) = rib_row();
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = linear_tool(&ws);
        assert_eq!(t.faces, Some((body, rib)));
        assert!(t.items.is_empty());
        assert_eq!(t.step.map(|s| s.0), Some(step));
        assert_eq!(t.dirs[0].distance, 10.0);
    }

    #[test]
    fn repicking_faces_on_a_linear_step_clears_its_bodies() {
        let (mut s, body, rib, slab) = ribbed_slab();
        s.execute("primitive", &json!({"kind": "box", "at": [100, 0, 0], "length": 4, "width": 4, "height": 4})).unwrap();
        let other = s.doc.bodies[1].id;
        s.execute("pattern", &json!({"items": [other.0], "direction": [1, 0, 0], "spacing": 10, "count": 2, "result": "union"})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_picks::begin(&mut ws, step, linear_slot("Faces"), serde_json::Map::new());
        for &face in &rib {
            step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body, face }));
        }
        step_picks::end(&mut ws, true);
        let p = step_params(&ws, step);
        assert!(ws.session.all_steps()[step].error.is_none(), "{:?}", ws.session.all_steps()[step].error);
        assert_eq!(p["faces"], json!(rib), "{p}");
        assert!(p.get("items").is_none() && p.get("result").is_none(), "{p}");
        let made = ws.session.kernel.mass_props(&ws.session.doc.body(body).unwrap().shape).unwrap().volume;
        assert!((made - (slab + 2.0 * 60.0)).abs() < 1e-6 * slab, "{made}");
    }

    fn step_labels(ws: &Workspace, step: usize) -> Vec<&'static str> {
        step_rows(ws, step)
            .expect("a card")
            .1
            .iter()
            .map(|r| match r {
                Row::Picks(l, ..)
                | Row::Chips(l, _)
                | Row::Switch(l, ..)
                | Row::Segments(l, ..)
                | Row::Choice(l, ..)
                | Row::Number(l, ..)
                | Row::List(l, ..)
                | Row::Section(l) => *l,
            })
            .collect()
    }

    #[test]
    fn a_linear_pattern_step_reopens_its_tool() {
        let (mut ws, step) = lane_row(false, json!({}));
        assert!(ws.session.all_steps()[step].label.starts_with("Pattern - Linear"), "{}", ws.session.all_steps()[step].label);
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = linear_tool(&ws);
        assert_eq!((t.dirs[0].count, t.items.len(), t.dirs[0].distance), (3, 1, 20.0));
        assert_eq!(t.step.map(|s| s.0), Some(step));
        assert!(t.frame.axes[t.active].distance(glam::DVec3::X) < 1e-9, "{:?}", t.frame.axes[t.active]);
        assert_eq!(
            step_labels(&ws, step),
            [
                "Bodies",
                "Faces",
                "Result",
                "Direction #1",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #2",
                "Distance Type",
                "Distance",
                "Quantity",
                "Direction #3",
                "Distance Type",
                "Distance",
                "Quantity"
            ]
        );
    }

    #[test]
    fn the_history_card_edits_the_linear_pattern_in_place() {
        let (mut ws, step) = lane_row(false, json!({}));
        ws.open_history_step(step);
        apply(&mut ws, Source::Step(step), "count.0", json!(4.0));
        let p = step_params(&ws, step);
        assert_eq!(p["directions"][0], json!({"distance": 20.0, "count": 4}), "{p}");
        for old in ["direction", "spacing", "count", "distance_type"] {
            assert!(p.get(old).is_none(), "{old} stays in {p}");
        }
        assert_eq!(ws.session.doc.bodies.len(), 4);
        apply(&mut ws, Source::Step(step), "distance.0", json!(30.0));
        assert_eq!(step_params(&ws, step)["directions"][0]["distance"], json!(30.0));
        // The step ran along X; the other directions take their own rows.
        apply(&mut ws, Source::Step(step), "distance.2", json!(7.0));
        apply(&mut ws, Source::Step(step), "count.2", json!(2.0));
        let p = step_params(&ws, step);
        assert_eq!(p["directions"], json!([{"distance": 30.0, "count": 4}, {"distance": 0.0, "count": 1}, {"distance": 7.0, "count": 2}]));
        assert_eq!(ws.session.doc.bodies.len(), 8);
        assert_eq!(card_value(&ws, step, "count.1"), Some(1.0));
        apply(&mut ws, Source::Step(step), "result", json!("union"));
        assert_eq!(step_params(&ws, step)["result"], json!("union"));
        assert_eq!(ws.session.all_steps().iter().filter(|h| h.kind == "pattern").count(), 1);
    }

    #[test]
    fn the_history_card_takes_a_quantity_before_its_distance() {
        let (mut ws, step) = lane_row(false, json!({}));
        ws.open_history_step(step);
        apply(&mut ws, Source::Step(step), "count.1", json!(3.0));
        assert!(ws.toasts.is_empty(), "{:?}", ws.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>());
        assert_eq!(step_params(&ws, step)["directions"][1], json!({"distance": 0.0, "count": 3}));
        assert_eq!(card_value(&ws, step, "count.1"), Some(3.0));
        assert_eq!(ws.session.doc.bodies.len(), 3);
        apply(&mut ws, Source::Step(step), "distance.1", json!(9.0));
        assert_eq!(ws.session.doc.bodies.len(), 9);
        // Back at no distance it keeps its quantity and repeats nothing.
        apply(&mut ws, Source::Step(step), "distance.1", json!(0.0));
        assert!(ws.toasts.is_empty());
        assert_eq!(step_params(&ws, step)["directions"][1], json!({"distance": 0.0, "count": 3}));
        assert_eq!(ws.session.doc.bodies.len(), 3);
    }

    #[test]
    fn canvas_changes_on_an_opened_linear_pattern_reach_its_step() {
        let (mut ws, step) = lane_row(false, json!({}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dirs[0].count = 5;
        sync_linear_step(&mut ws);
        let p = step_params(&ws, step);
        assert_eq!(p["directions"][0], json!({"distance": 20.0, "count": 5}), "{p}");
        assert!(p.get("count").is_none() && p.get("spacing").is_none() && p.get("direction").is_none(), "{p}");
        assert!(p.get("pivot").is_none(), "the gizmo wasn't moved: {p}");
        assert_eq!(linear_tool(&ws).dirs[0].count, 5, "the tool is built again from the step");
    }

    /// Pulling an opened linear pattern step shows the rebuilt model before release; nothing is committed while held.
    #[test]
    fn a_held_linear_pattern_step_shows_the_pull_before_release() {
        let (mut ws, step) = lane_row(false, json!({}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dirs[0].count = 5;
        t.dragging = Some((pos2(0.0, 0.0), 20.0));
        settle(&mut ws);
        assert_eq!(ws.shown_doc().bodies.len(), 5, "the pull shows");
        assert_eq!(ws.session.doc.bodies.len(), 3, "nothing committed while held");
    }

    /// Total keeps the span from the first copy to the last: more copies sit closer together.
    #[test]
    fn a_card_quantity_on_a_total_direction_keeps_its_span() {
        let (mut ws, step) = lane_row(false, json!({"spacing": 10, "count": 4, "distance_type": "total"}));
        ws.open_history_step(step);
        assert_eq!(card_value(&ws, step, "distance.0"), Some(30.0));
        apply(&mut ws, Source::Step(step), "count.0", json!(7.0));
        assert_eq!(step_params(&ws, step)["directions"][0], json!({"distance": 30.0, "count": 7, "distance_type": "total"}));
        assert_eq!(card_value(&ws, step, "distance.0"), Some(30.0));
        apply(&mut ws, Source::Step(step), "distance_type.0", json!("spacing"));
        assert_eq!(card_value(&ws, step, "distance.0"), Some(30.0), "the distance shown stays, what it spans changes");
        // On the running tool, each direction by itself.
        let mut ws = linear_scene();
        for (key, v) in [("distance_type.1", json!("total")), ("distance.1", json!(30.0)), ("count.1", json!(4)), ("count.1", json!(7))] {
            apply(&mut ws, Source::Options, key, v);
        }
        let d = linear_tool(&ws).dirs;
        assert_eq!((d[1].distance, d[1].count, d[1].gap()), (30.0, 7, 5.0));
        assert_eq!((d[0], d[2]), (super::super::tools::LinearDir::OFF, super::super::tools::LinearDir::OFF));
    }

    #[test]
    fn a_combining_linear_pattern_card_picks_its_target_bodies() {
        let (mut ws, step) = lane_row(true, json!({"result": "subtract"}));
        let post = ws.session.doc.bodies[1].id;
        assert_eq!(cut_list(&ws, step), Some(vec![post]));
        cut_begin(&mut ws, step, true);
        ws.cut_edit.as_mut().unwrap().1.push(post);
        cut_done(&mut ws, step);
        assert_eq!(ws.session.all_steps()[step].entries[0].params["from"], json!([post.0]));
        apply(&mut ws, Source::Step(step), "result", json!("union"));
        let (_, rows, _) = step_rows(&ws, step).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Picks("Union With", "body", 1))));
    }

    /// The copies of an opened step are in the model already: none are drawn over it, and Result stays on show.
    #[test]
    fn an_opened_linear_pattern_draws_no_see_through_copies_and_shows_its_result() {
        let (mut ws, step) = lane_row(true, json!({"result": "subtract"}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert!(linear_tool(&ws).step.is_some());
        assert!(ws.pattern_tinted().is_none());
        let (mut ws, step) = lane_row(false, json!({}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert!(ws.badges().iter().any(|(b, _)| *b == super::super::badges::Badge::Result));
    }

    #[test]
    fn a_curve_linear_pattern_step_keeps_its_card() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Curves");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [10, 10], "radius": 3})).unwrap();
        let sketch = s.doc.sketches[0].id;
        s.selection = vec![shapecraft_doc::Pick::SketchEntity { sketch, entity: 0 }];
        s.execute("pattern", &json!({"direction": [1, 0, 0], "spacing": 10, "count": 3})).unwrap();
        s.active_sketch = None;
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert!(!matches!(ws.tool, Tool::Pattern(_)), "{:?}", ws.tool);
        assert!(step_rows(&ws, step).is_none_or(|(_, rows, _)| !rows.iter().any(|r| matches!(r, Row::Choice("Distance Type", ..)))));
    }

    /// A step along −X keeps its side when its distance changes on the canvas: the copies stay at negative x.
    #[test]
    fn an_opened_linear_pattern_along_minus_x_keeps_its_side() {
        let (mut ws, step) = lane_row(false, json!({"direction": [-1, 0, 0]}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        assert_eq!(t.dirs[0].distance, -20.0);
        t.dirs[0].distance *= 1.5;
        sync_linear_step(&mut ws);
        assert_eq!(step_params(&ws, step)["directions"][0]["distance"], json!(-30.0));
        let max_x = ws.session.doc.bodies.iter().filter_map(|b| b.mesh.bounds()).map(|(_, hi)| hi[0]).fold(f32::MIN, f32::max);
        assert_eq!(ws.session.doc.bodies.len(), 3);
        assert!(max_x <= 5.0 + 1e-3, "every copy on the −X side: {max_x}");
    }

    /// A step saved with `"merge": true` reads Union; New Body picked on the canvas makes it New Body.
    #[test]
    fn a_merged_linear_pattern_step_goes_to_new_body_from_the_canvas() {
        let (mut ws, step) = lane_row(false, json!({"spacing": 5, "merge": true}));
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(linear_tool(&ws).result, "union");
        ws.tool = Tool::Pattern(super::super::tools::PatternTool { result: "new", ..linear_tool(&ws) });
        sync_linear_step(&mut ws);
        assert_eq!(step_linear(&ws, step).map(|p| p.result), Some("new"));
        assert_eq!(linear_tool(&ws).result, "new");
        // A merged step whose distance changes stays Union.
        let (mut ws, step) = lane_row(false, json!({"spacing": 5, "merge": true}));
        apply(&mut ws, Source::Step(step), "distance.0", json!(6.0));
        let p = step_params(&ws, step);
        assert_eq!((p["result"].clone(), p.get("merge")), (json!("union"), None), "{p}");
    }

    /// The × on one of two bodies keeps the arrow the pattern was pulled along.
    #[test]
    fn dropping_a_body_from_the_linear_card_keeps_its_arrow() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Two");
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 4, "width": 4, "height": 4})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [10, 0, 0], "length": 4, "width": 4, "height": 4})).unwrap();
        s.selection = s.doc.bodies.iter().map(|b| shapecraft_doc::Pick::Body { body: b.id }).collect();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(crate::workspace::toolbar::ToolKind::Pattern);
        let Tool::Pattern(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        (t.active, t.dirs[2].distance, t.dirs[2].count) = (2, 20.0, 3);
        linear_drop(&mut ws, 0, 0);
        let t = linear_tool(&ws);
        assert_eq!((t.items.len(), t.active, t.dirs[2].distance), (1, 2, 20.0));
    }

    #[test]
    fn a_merged_linear_pattern_step_reads_union() {
        let (ws, step) = lane_row(false, json!({"spacing": 5, "merge": true}));
        let (_, rows, _) = step_rows(&ws, step).unwrap();
        assert!(rows.iter().any(|r| matches!(r, Row::Segments("Result", "Union", ..))));
    }

    /// A pattern that touched no other body lists its own body; Edit... then Done with nothing changed keeps it.
    #[test]
    fn confirming_a_lone_patterns_own_body_changes_nothing() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Lone");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [28, -2], "opposite": [32, 2]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10, "result": "new"})).unwrap();
        let block = s.doc.bodies[0].id;
        s.selection.clear();
        s.execute("pattern_circular", &json!({"items": [block.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4, "result": "union"}))
            .unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        assert_eq!(cut_list(&ws, step), Some(vec![block]));
        cut_begin(&mut ws, step, false);
        cut_done(&mut ws, step);
        let volume = ws.session.kernel.mass_props(&ws.session.doc.body(block).unwrap().shape).unwrap().volume;
        assert!((volume - 640.0).abs() < 1e-6, "{volume}");
    }

    /// The × on one body's chip lets go of that body; on the last one it starts the picking over.
    #[test]
    fn a_circular_pattern_card_lets_go_of_one_target_body() {
        let (mut ws, step, [_, b, c, _]) = posts("subtract");
        target_drop(&mut ws, step, 0);
        assert_eq!(cut_list(&ws, step), Some(vec![c]));
        let volume = |ws: &Workspace, id: ItemId| ws.session.kernel.mass_props(&ws.session.doc.body(id).unwrap().shape).unwrap().volume;
        assert!((volume(&ws, b) - 4000.0).abs() < 1e-6, "the second post is whole again");
        assert!((volume(&ws, c) - 3920.0).abs() < 1e-6);
        target_drop(&mut ws, step, 0);
        assert_eq!(ws.cut_edit, Some((step, Vec::new())));
        assert!((volume(&ws, c) - 3920.0).abs() < 1e-6, "nothing changes until Done");
    }

    /// A step written with the older `"merge": true` reads as Union.
    #[test]
    fn a_merge_step_reads_as_union() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Merge ring");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("pattern_circular", &json!({"items": [body.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4, "merge": true}))
            .unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        assert_eq!(step_circular(&ws, step).map(|p| p.result), Some("union"));
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(circular_tool(&ws).result, "union");
    }

    /// A step that ran on the selection (no `items`, no `body`/`faces`) reopens its tool and shows its body; a
    /// faces step logged the same way shows no bodies.
    #[test]
    fn a_step_made_from_the_selection_reopens_its_tool() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Selected ring");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        s.selection = vec![shapecraft_doc::Pick::Body { body }];
        s.execute("pattern_circular", &json!({"origin": [0, 0, 0], "axis": [0, 0, 1], "count": 4})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let h = ws.session.all_steps()[step].clone();
        assert_eq!(step_picks::picks(&h, &circular_slot("Bodies")).len(), 1);
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(circular_tool(&ws).items, vec![body]);

        let (mut s, body, rib, ..) = ribbed_cylinder();
        s.selection = rib.iter().map(|&face| shapecraft_doc::Pick::Face { body, face }).collect();
        s.execute("pattern_circular", &json!({"origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let h = ws.session.all_steps()[step].clone();
        assert_eq!(step_picks::picks(&h, &circular_slot("Bodies")).len(), 0);
        assert_eq!(step_picks::picks(&h, &circular_slot("Faces")).len(), rib.len());
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(circular_tool(&ws).faces, Some((body, rib)));
    }

    /// Faces picked again with the step open, then undone: it stays undone.
    #[test]
    fn undoing_a_faces_repick_with_the_step_open_stays_undone() {
        let (mut s, body, rib, ..) = ribbed_cylinder();
        s.execute("primitive", &json!({"kind": "box", "at": [100, 0, 0], "length": 4, "width": 4, "height": 4})).unwrap();
        let other = s.doc.bodies[1].id;
        s.execute("pattern_circular", &json!({"items": [other.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "count": 6})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        step_tool(&mut ws);
        sync_circular_step(&mut ws);
        // Picking from the card takes over from the canvas tool, as the card does.
        ws.tool = Tool::Idle;
        step_picks::begin(&mut ws, step, circular_slot("Faces"), serde_json::Map::new());
        for &face in &rib {
            step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body, face }));
        }
        step_picks::end(&mut ws, true);
        step_tool(&mut ws);
        sync_circular_step(&mut ws);
        assert!(circular_tool(&ws).faces.is_some());
        let _ = ws.run("undo", json!({}));
        for _ in 0..3 {
            sync_circular_step(&mut ws);
        }
        let p = step_params(&ws, step);
        assert_eq!(p["items"], json!([other.0]), "{p}");
        assert!(p.get("faces").is_none(), "{p}");
        assert_eq!(circular_tool(&ws).items, vec![other]);
    }

    /// An axis the step can't take is tried once; the tool goes back to the step's axis.
    #[test]
    fn a_refused_axis_on_the_opened_tool_is_tried_once() {
        let (mut ws, step, ..) = rib_ring();
        ws.open_history_step(step);
        step_tool(&mut ws);
        sync_circular_step(&mut ws);
        let (before, depth) = (step_params(&ws, step), ws.session.undo_depth());
        let mut t = circular_tool(&ws);
        assert!(t.set_about(&ws.session, super::super::tools::CircularAxis::Free(glam::DVec3::ZERO, glam::DVec3::X)));
        ws.tool = Tool::CircularPattern(t);
        sync_circular_step(&mut ws);
        assert!(ws.toasts.iter().any(|t| t.text.contains("pick the whole feature")));
        assert_eq!(step_params(&ws, step), before);
        assert_eq!(circular_tool(&ws).about, Some(super::super::tools::CircularAxis::Free(glam::DVec3::ZERO, glam::DVec3::Z)));
        ws.toasts.clear();
        for _ in 0..3 {
            sync_circular_step(&mut ws);
        }
        assert!(ws.toasts.is_empty(), "not tried again");
        assert_eq!((step_params(&ws, step), ws.session.undo_depth()), (before, depth));
    }

    /// Ruling: the faces picked again leave the rib short a side: the step can't take them and stays as it was.
    #[test]
    fn a_failing_card_edit_leaves_the_step_as_it_was() {
        let (mut ws, step, body, rib, ..) = rib_ring();
        ws.open_history_step(step);
        let before = step_params(&ws, step);
        let volume = step_volume(&ws);
        step_picks::begin(&mut ws, step, circular_slot("Faces"), serde_json::Map::new());
        step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Face { body, face: rib[0] }));
        step_picks::end(&mut ws, true);
        assert_eq!(step_params(&ws, step), before);
        assert!(ws.session.all_steps()[step].error.is_none());
        assert!((step_volume(&ws) - volume).abs() < 1e-9);
        assert!(
            ws.toasts.iter().any(|t| t.text.contains("pick the whole feature")),
            "{:?}",
            ws.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
        );
    }

    /// Two 10 mm blocks at x = 0 and 30 and one turn made with Rotate Around Axis, 20° about the line along Y through
    /// (0, 0, 10) (the first block's top left edge): the second block whole and, unless `body_only`, the first block's
    /// top, which tilts about that edge. Returns the workspace and the step.
    fn axis_turn(body_only: bool) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Axis turn");
        let mut ids = Vec::new();
        for x in [0.0, 30.0] {
            s.execute("sketch", &json!({"plane": "xy"})).unwrap();
            s.execute("rectangle", &json!({"corner": [x, 0], "opposite": [x + 10.0, 10]})).unwrap();
            s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 10})).unwrap();
            ids.push(s.doc.bodies.last().unwrap().id.0);
        }
        let b = s.doc.body(ItemId(ids[0])).unwrap();
        let top = (0..s.kernel.face_count(&b.shape).unwrap())
            .find(|&f| s.kernel.face_plane(&b.shape, f).unwrap().is_some_and(|p| p.normal.z > 0.99))
            .unwrap();
        let mut p = json!({"items": [ids[1]], "origin": [0, 0, 10], "axis": [0, 1, 0], "angle": 20, "copy": false, "tool": "axis"});
        if !body_only {
            p["faces"] = json!([{"body": ids[0], "faces": [top]}]);
        }
        s.execute("rotate", &p).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        assert!(s.all_steps()[step].error.is_none());
        (Workspace::new(s, crate::settings::Settings::default()), step)
    }

    fn rotate_tool(ws: &Workspace) -> super::super::tools::RotateAxisTool {
        if let Tool::RotateAxis(t) = &ws.tool { Some(t.clone()) } else { None }.unwrap()
    }

    fn opened_axis_turn(body_only: bool) -> (Workspace, usize) {
        let (mut ws, step) = axis_turn(body_only);
        ws.open_history_step(step);
        step_tool(&mut ws);
        (ws, step)
    }

    /// The look drawn for `step` while its card is open, or its row hovered.
    fn step_look_of(ws: &mut Workspace, step: usize, hovered: bool) -> crate::workspace::history::StepLook {
        ws.show_history = true;
        ws.history.open = (!hovered).then_some(step);
        ws.history.hovered = hovered.then_some((step, ws.now));
        ws.history.removed = None;
        ws.refresh_step_look(&egui::Context::default());
        ws.shown_look().filter(|(s, _)| *s == step).map(|(_, l)| l.clone()).unwrap()
    }

    /// The lowest and highest corner of the ghost points with x over 20 (the turned block), or under (the tilted top).
    fn ghost_span(look: &crate::workspace::history::StepLook, block: bool) -> (glam::DVec3, glam::DVec3) {
        let part = look.was.iter().flatten().filter(|p| (p.x > 20.0) == block);
        part.fold((glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN)), |(l, h), p| (l.min(*p), h.max(*p)))
    }

    fn assert_block_where_it_was(look: &crate::workspace::history::StepLook) {
        let (lo, hi) = ghost_span(look, true);
        let near = |a: glam::DVec3, b: [f64; 3]| a.distance(glam::DVec3::from(b)) < 1e-3;
        assert!(near(lo, [30.0, 0.0, 0.0]) && near(hi, [40.0, 10.0, 10.0]), "{lo}..{hi}");
    }

    #[test]
    fn a_rotate_step_shows_what_it_turned_where_it_was() {
        let (mut ws, step) = axis_turn(false);
        let l = step_look_of(&mut ws, step, false);
        assert_block_where_it_was(&l);
        // Of the block whose top tilted, only the wedge it lost (10 − 10·tan 20° at its thick end).
        let (lo, hi) = ghost_span(&l, false);
        assert!((lo.z - 6.3603).abs() < 1e-3 && (hi.z - 10.0).abs() < 1e-3 && (hi.x - 10.0).abs() < 1e-3, "{lo}..{hi}");
        assert!(!l.made.is_empty() && l.gone.is_empty() && l.faint.is_empty());
        let corner = glam::DVec3::new(40.0, 0.0, 10.0);
        assert!(l.outline.iter().flatten().any(|p| p.distance(corner) < 1e-3), "the ghost has its edges");
        // (The outline shows through everything, so on the turned bodies it would bring out their hidden edges.)
        let on_ghost = |p: &glam::DVec3| l.was.iter().flatten().any(|q| q.distance(*p) < 1e-3);
        assert!(l.outline.iter().flatten().all(on_ghost), "only the ghost is outlined");
    }

    #[test]
    fn a_hovered_rotate_step_shows_its_look_and_no_tool() {
        let (mut ws, step) = axis_turn(false);
        let sizes = |l: crate::workspace::history::StepLook| (l.was.len(), l.made.len(), l.outline.len());
        let open = sizes(step_look_of(&mut ws, step, false));
        assert!(open.0 > 0);
        assert_eq!(sizes(step_look_of(&mut ws, step, true)), open);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        assert!(ws.rotate_badges_screen().is_empty());
    }

    #[test]
    fn a_rotate_step_that_copies_has_no_ghost() {
        let (mut ws, step) = axis_turn(true);
        ws.session.execute("edit_step", &json!({"step": step, "params": {"copy": true}})).unwrap();
        let l = step_look_of(&mut ws, step, false);
        assert!(l.was.is_empty() && !l.made.is_empty(), "{} ghost, {} made", l.was.len(), l.made.len());
    }

    /// A pocket's faces copied a quarter turn round cut a second pocket: nothing left its place, so there's no ghost.
    #[test]
    fn a_rotate_step_that_copies_a_pocket_has_no_ghost() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Pocket");
        s.execute("primitive", &json!({"kind": "box", "at": [0, 0, 0], "length": 40, "width": 40, "height": 10})).unwrap();
        let body = s.doc.bodies[0].id;
        let pocket =
            json!({"kind": "box", "at": [12, 0, 6], "length": 6, "width": 6, "height": 10, "result": "subtract", "from": [body.0]});
        s.execute("primitive", &pocket).unwrap();
        let b = s.doc.body(body).unwrap();
        let faces: Vec<u32> = (0..s.kernel.face_count(&b.shape).unwrap())
            .filter(|&f| {
                let bb = s.kernel.bounds(&s.kernel.face(&b.shape, f).unwrap()).unwrap();
                bb.min.x > 8.0 && bb.max.x < 16.0 && bb.min.y > -4.0 && bb.max.y < 4.0
            })
            .collect();
        assert_eq!(faces.len(), 5, "four walls and the floor");
        let turn = json!({"faces": [{"body": body.0, "faces": faces}], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 90, "copy": true, "tool": "axis"});
        s.execute("rotate", &turn).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        assert!(!s.step_turned_from(step).unwrap().is_empty(), "the second pocket took material away");
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let l = step_look_of(&mut ws, step, false);
        assert!(l.was.is_empty() && !l.made.is_empty(), "{} ghost, {} made", l.was.len(), l.made.len());
    }

    /// A 10 mm box at x 30..40 mirrored across x = 20, to x 0..10. Returns the workspace and the step.
    fn mirrored_box(copy: bool) -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror");
        s.execute("primitive", &json!({"kind": "box", "at": [35, 5, 0], "length": 10, "width": 10, "height": 10})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("mirror", &json!({"items": [body.0], "origin": [20, 0, 0], "normal": [1, 0, 0], "copy": copy})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        (Workspace::new(s, crate::settings::Settings::default()), step)
    }

    #[test]
    fn a_mirror_step_shows_its_copy_hovered_or_open() {
        let (mut ws, step) = mirrored_box(true);
        let open = step_look_of(&mut ws, step, false);
        let hovered = step_look_of(&mut ws, step, true);
        assert_eq!(open.made, hovered.made);
        for l in [open, hovered] {
            let (lo, hi) = l.made.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.x), hi.max(p.x)));
            assert!(lo.abs() < 1e-3 && (hi - 10.0).abs() < 1e-3, "{lo}..{hi}");
            assert!(!l.outline.is_empty() && l.was.is_empty() && l.gone.is_empty());
        }
    }

    #[test]
    fn a_mirror_step_without_a_copy_shows_where_it_was() {
        let (mut ws, step) = mirrored_box(false);
        let l = step_look_of(&mut ws, step, false);
        assert_block_where_it_was(&l);
        assert!(!l.made.is_empty() && l.made.iter().flatten().all(|p| p.x < 10.001) && l.gone.is_empty());
        let outlined = |x: f64| l.outline.iter().flatten().any(|p| (p.x - x).abs() < 1e-3);
        assert!(outlined(0.0) && outlined(40.0), "both have their edges");
    }

    #[test]
    fn a_turn_made_another_way_keeps_the_plain_look() {
        let (mut ws, step) = plain_turn();
        let l = step_look_of(&mut ws, step, false);
        assert!(l.was.is_empty() && l.made.is_empty());
    }

    #[test]
    fn opening_a_rotate_around_axis_step_brings_its_tool_back() {
        let (mut ws, step) = axis_turn(false);
        let (before, depth) = (step_params(&ws, step), ws.session.undo_depth());
        ws.open_history_step(step);
        step_tool(&mut ws);
        let t = rotate_tool(&ws);
        assert_eq!(t.counts(), [1, 0, 1]);
        assert_eq!(t.angle, 20.0);
        assert!(!t.copy && t.axis.is_some());
        assert_eq!(ws.tool.opened_step().map(|s| s.0), Some(step));
        for _ in 0..3 {
            sync_rotate_step(&mut ws);
        }
        assert_eq!((step_params(&ws, step), ws.session.undo_depth()), (before, depth), "opening changes nothing");
        let label = ws.session.all_steps()[step].label.clone();
        assert!(label.starts_with("Rotate Around Axis"), "{label}");
        let (title, rows, _) = step_rows(&ws, step).unwrap();
        assert_eq!(title, label);
        assert_eq!(chip_kinds(&rows[0]), [0, 2], "a face and a body");
        assert!(matches!(&rows[1], Row::Picks("Axis", "axis", 1)), "Axis");
        assert!(matches!(&rows[2], Row::Number("Angle", "angle", _, a, _) if *a == 20.0), "Angle");
        assert!(matches!(&rows[3], Row::Switch("Copy", "copy", false)), "Copy");
    }

    /// A turn whose angle is an expression over a variable: the card and the handle show its value, the card its
    /// expression, and opening it changes nothing.
    #[test]
    fn a_rotate_around_axis_angle_typed_as_an_expression_opens_at_its_value() {
        let (mut ws, step) = axis_turn(true);
        ws.session.execute("set_variable", &json!({"name": "a", "value": "15"})).unwrap();
        ws.session.execute("edit_step", &json!({"step": step, "params": {"angle": "a * 2"}})).unwrap();
        let (before, depth) = (step_params(&ws, step), ws.session.undo_depth());
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert_eq!(rotate_tool(&ws).angle, 30.0, "the handle opens at the value");
        for _ in 0..3 {
            sync_rotate_step(&mut ws);
        }
        assert_eq!((step_params(&ws, step), ws.session.undo_depth()), (before, depth), "opening changes nothing");
        let (_, rows, _) = step_rows(&ws, step).unwrap();
        assert!(
            matches!(&rows[2], Row::Number("Angle", "angle", _, a, Some(e)) if *a == 30.0 && e == "a * 2"),
            "the card shows the value and the expression"
        );
        // Copy turned on leaves the angle's expression as it is.
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.copy = true;
        sync_rotate_step(&mut ws);
        assert_eq!(step_params(&ws, step)["copy"], json!(true));
        assert_eq!(step_params(&ws, step)["angle"], json!("a * 2"));
    }

    /// The target badge sits where the dashed radius meets the axis.
    #[test]
    fn an_opened_rotate_step_puts_its_target_badge_at_the_foot_of_the_radius() {
        let (ws, _) = opened_axis_turn(false);
        let t = rotate_tool(&ws);
        assert!(t.foot().is_some());
        assert_eq!(t.axis_at, t.foot());
    }

    /// A box turned without Rotate Around Axis, and the turn's step.
    fn plain_turn() -> (Workspace, usize) {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Plain turn");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("rotate", &json!({"items": [body.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 30})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let ws = Workspace::new(s, crate::settings::Settings::default());
        (ws, step)
    }

    #[test]
    fn a_turn_made_another_way_does_not_open_the_tool() {
        let (mut ws, step) = plain_turn();
        ws.open_history_step(step);
        step_tool(&mut ws);
        assert!(matches!(ws.tool, Tool::Idle), "{:?}", ws.tool);
        let label = &ws.session.all_steps()[step].label;
        assert!(label.starts_with("Rotate 0"), "{label}");
    }

    #[test]
    fn an_opened_rotate_step_shows_a_pull_live_and_changes_on_release() {
        let (mut ws, step) = opened_axis_turn(false);
        let steps = ws.session.all_steps().len();
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dragging = Some((0.0, 45.0));
        t.angle = 45.0;
        settle(&mut ws);
        assert!(ws.preview.as_ref().is_some_and(|p| p.key.starts_with("edit_step") && p.doc.is_some()), "the pull shows");
        sync_rotate_step(&mut ws);
        assert_eq!(step_params(&ws, step)["angle"], json!(20), "nothing changes while held");
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dragging = None;
        sync_rotate_step(&mut ws);
        assert_eq!(step_params(&ws, step)["angle"], json!(45.0));
        assert_eq!(ws.session.all_steps().len(), steps, "the step itself changes");
        assert_eq!(rotate_tool(&ws).angle, 45.0);
    }

    /// Pulling an opened turn: what turned shows once, where it stood before the step, not where the step had put it.
    #[test]
    fn a_held_rotate_step_keeps_one_ghost_at_the_start() {
        let (mut ws, step) = opened_axis_turn(false);
        ws.show_history = true;
        let turned = rotate_tool(&ws).items()[0];
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dragging = Some((0.0, 45.0));
        t.angle = 45.0;
        settle(&mut ws);
        let (of, look) = ws.preview.as_ref().and_then(|p| p.look.as_ref()).unwrap();
        assert_eq!(*of, step);
        assert_block_where_it_was(look);
        assert!(ws.shown_doc().body(Workspace::before_id(turned)).is_none(), "no second ghost");
        assert!(ws.boolean_ghosts().is_empty());
    }

    /// A body selected before its turn was opened doesn't light up as it follows the held handle.
    #[test]
    fn a_held_rotate_step_shows_nothing_picked() {
        let (mut ws, _) = opened_axis_turn(false);
        ws.session.selection = vec![shapecraft_doc::Pick::Body { body: rotate_tool(&ws).items()[0] }];
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.dragging = Some((0.0, 45.0));
        t.angle = 45.0;
        settle(&mut ws);
        assert!(ws.has_live_preview());
        assert!(ws.scene_selection().is_empty(), "{:?}", ws.scene_selection());
    }

    #[test]
    fn a_value_typed_on_an_opened_rotate_step_waits_for_enter() {
        let (mut ws, step) = opened_axis_turn(false);
        ws.numeric = Some("60".into());
        sync_rotate_step(&mut ws);
        assert_eq!(step_params(&ws, step)["angle"], json!(20));
        ws.commit_tool();
        assert_eq!(step_params(&ws, step)["angle"], json!(60.0));
        assert_eq!(ws.tool.opened_step().map(|s| s.0), Some(step), "its tool stays");
    }

    #[test]
    fn cancel_puts_an_opened_rotate_step_back() {
        let (mut ws, step) = opened_axis_turn(false);
        let Tool::RotateAxis(t) = &mut ws.tool else { panic!("{:?}", ws.tool) };
        t.angle = 45.0;
        sync_rotate_step(&mut ws);
        assert_eq!(step_params(&ws, step)["angle"], json!(45.0));
        ws.ui_action(crate::workspace::toolbar::UiAction::ToolCancel);
        assert_eq!(step_params(&ws, step)["angle"], json!(20));
        assert!(matches!(ws.tool, Tool::Idle));
    }

    #[test]
    fn a_chip_closed_on_a_rotate_step_takes_that_pick_out() {
        let (mut ws, step) = opened_axis_turn(false);
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[0];
        let k = step_picks::picks(&ws.session.all_steps()[step], &slot).iter().position(|p| step_picks::turned_kind(p) == 0).unwrap();
        step_picks::drop_one(&mut ws, step, slot, k);
        let p = step_params(&ws, step);
        assert_eq!((p["faces"].clone(), p["edges"].clone()), (json!([]), json!([])), "{p}");
        assert_eq!(p["items"].as_array().map(Vec::len), Some(1), "{p}");
        assert!(ws.pick_edit.is_none());
    }

    #[test]
    fn a_last_chip_closed_on_an_opened_rotate_step_starts_editing() {
        let (mut ws, step) = opened_axis_turn(true);
        let before = step_params(&ws, step);
        let pick = rotate_tool(&ws).selection()[0];
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[0];
        rotate_step_drop(&mut ws, step, slot, pick);
        sync_rotate_step(&mut ws);
        assert_eq!(rotate_tool(&ws).editing, Some(TurnField::Turned));
        assert!(ws.pick_edit.is_none() && !rotate_tool(&ws).has_picks());
        assert_eq!(step_params(&ws, step), before);
    }

    #[test]
    fn an_axis_chip_closed_on_an_opened_step_starts_editing_the_axis() {
        let (mut ws, step) = opened_axis_turn(false);
        let before = step_params(&ws, step);
        rotate_step_axis_off(&mut ws);
        sync_rotate_step(&mut ws);
        let t = rotate_tool(&ws);
        assert!(t.editing == Some(TurnField::Axis) && t.about.is_none() && ws.pick_edit.is_none(), "{t:?}");
        assert_eq!(step_params(&ws, step), before);
    }

    #[test]
    fn the_last_chip_dropped_starts_picking_again() {
        let (mut ws, step) = axis_turn(true);
        ws.open_history_step(step);
        let items = step_params(&ws, step)["items"].clone();
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[0];
        step_picks::drop_one(&mut ws, step, slot, 0);
        assert_eq!(step_params(&ws, ws.pick_edit.as_ref().map_or(step, |e| e.step))["items"], items);
        assert_eq!(ws.pick_edit.as_ref().map(|e| e.slot.label), Some("To Rotate"));
    }

    #[test]
    fn to_rotate_picked_again_applies_on_done() {
        let (mut ws, step) = opened_axis_turn(false);
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[0];
        step_picks::begin(&mut ws, step, slot, serde_json::Map::new());
        let face = ws.pick_edit.as_ref().and_then(|e| e.picks.iter().copied().find(|p| matches!(p, shapecraft_doc::Pick::Face { .. })));
        step_picks::click(&mut ws, face);
        let rolled = ws.pick_edit.as_ref().unwrap().step;
        assert_eq!(step_params(&ws, rolled)["faces"].as_array().map(Vec::len), Some(1), "nothing changes before Done");
        step_picks::end(&mut ws, true);
        let p = step_params(&ws, step);
        assert_eq!((p["faces"].clone(), p["items"].as_array().map(Vec::len)), (json!([]), Some(1)), "{p}");
        assert!(ws.session.all_steps()[step].error.is_none());
        sync_rotate_step(&mut ws);
        assert_eq!(rotate_tool(&ws).counts(), [0, 0, 1], "the tool is built again from the step");
    }

    /// The face-and-body turn of [`axis_turn`], made about the first block's top left edge itself (`"about"`).
    fn edge_axis_turn() -> (Workspace, usize) {
        let (ws, step) = axis_turn(false);
        let mut s = ws.session;
        let mut p = step_params_of(&s, step);
        let body = p["faces"][0]["body"].as_u64().unwrap();
        let m = &s.doc.body(ItemId(body)).unwrap().mesh;
        let edge = m
            .edges
            .iter()
            .zip(&m.edge_ids)
            .find(|(l, _)| l.iter().all(|q| q[0].abs() < 1e-6 && (q[2] - 10.0).abs() < 1e-6))
            .map(|(_, e)| *e)
            .unwrap();
        let _ = s.execute("undo", &json!({})).unwrap();
        for k in ["origin", "axis"] {
            p.as_object_mut().unwrap().remove(k);
        }
        p["about"] = json!({"body": body, "edge": edge});
        s.execute("rotate", &p).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        assert!(s.all_steps()[step].error.is_none());
        (Workspace::new(s, crate::settings::Settings::default()), step)
    }

    fn step_params_of(s: &shapecraft_engine::Session, step: usize) -> Value {
        s.all_steps()[step].entries[0].params.clone()
    }

    #[test]
    fn a_chip_closed_while_the_axis_is_picked_again_leaves_both_alone() {
        let (mut ws, step) = edge_axis_turn();
        ws.open_history_step(step);
        let slots = step_picks::step_slots(&ws.session.all_steps()[step]);
        step_picks::begin(&mut ws, step, slots[1], serde_json::Map::new());
        let (rolled, axis_picks) = ws.pick_edit.as_ref().map(|e| (e.step, e.picks.clone())).unwrap();
        assert_eq!(axis_picks.len(), 1);
        let faces = step_params(&ws, rolled)["faces"].clone();
        step_picks::drop_one(&mut ws, rolled, slots[0], 0);
        let ed = ws.pick_edit.as_ref().unwrap();
        assert_eq!((ed.slot, &ed.picks), (slots[1], &axis_picks), "the Axis edit is untouched");
        assert_eq!(step_params(&ws, rolled)["faces"], faces);
    }

    #[test]
    fn an_unmarked_turns_axis_picked_again_keeps_its_line() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Plain turn axis");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("rotate", &json!({"items": [body.0], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 30})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        let axis = step_picks::step_slots(&ws.session.all_steps()[step])[1];
        step_picks::begin(&mut ws, step, axis, serde_json::Map::new());
        let edge = ws.session.doc.body(body).unwrap().mesh.edge_ids[0];
        step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Edge { body, edge }));
        step_picks::end(&mut ws, true);
        let p = step_params(&ws, step);
        assert_eq!((p["origin"].clone(), p["axis"].clone()), (json!([0, 0, 0]), json!([0, 0, 1])), "{p}");
        assert_eq!(p["about"], json!({"body": body.0, "edge": edge}), "{p}");
    }

    /// A step's `origin` and `axis`, if it has both.
    fn line_of(p: &Value) -> Option<[[f64; 3]; 2]> {
        Some([serde_json::from_value(p.get("origin")?.clone()).ok()?, serde_json::from_value(p.get("axis")?.clone()).ok()?])
    }

    /// Starts Axis ▸ Edit... on the step.
    fn pick_axis_again(ws: &mut Workspace, step: usize) {
        ws.open_history_step(step);
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[1];
        step_picks::begin(ws, step, slot, serde_json::Map::new());
    }

    /// The Axis row's noun and count on the step's card.
    fn axis_row(ws: &Workspace, step: usize) -> Option<(&'static str, usize)> {
        let (_, rows, _) = step_rows(ws, step)?;
        rows.iter().find_map(|r| if let Row::Picks("Axis", noun, n) = r { Some((*noun, *n)) } else { None })
    }

    #[test]
    fn a_turn_about_an_edge_takes_an_origin_axis() {
        let (mut ws, step) = edge_axis_turn();
        // The whole block only: its other one's top can't turn about Z on its own.
        let _ = ws.run("edit_step", json!({"step": step, "params": {"faces": null}}));
        let before = step_params(&ws, step);
        pick_axis_again(&mut ws, step);
        step_picks::take_world_axis(&mut ws, 2);
        let rolled = ws.pick_edit.as_ref().unwrap().step;
        assert_eq!(axis_row(&ws, rolled), Some(("axis", 1)));
        step_picks::end(&mut ws, true);
        assert!(ws.pick_edit.is_none());
        let p = step_params(&ws, step);
        assert_eq!(p.get("about"), None, "{p}");
        assert_eq!(line_of(&p), Some([[0.0; 3], [0.0, 0.0, 1.0]]), "{p}");
        assert!(ws.session.all_steps()[step].error.is_none());
        let _ = ws.run("undo", json!({}));
        assert_eq!(step_params(&ws, step), before);
    }

    #[test]
    fn a_turn_about_a_line_takes_an_edge() {
        let (mut ws, step) = axis_turn(false);
        let body = step_params(&ws, step)["faces"][0]["body"].as_u64().unwrap();
        pick_axis_again(&mut ws, step);
        let m = &ws.session.doc.body(ItemId(body)).unwrap().mesh;
        let edge = m
            .edges
            .iter()
            .zip(&m.edge_ids)
            .find(|(l, _)| l.iter().all(|q| q[0].abs() < 1e-6 && (q[2] - 10.0).abs() < 1e-6))
            .map(|(_, e)| *e)
            .unwrap();
        step_picks::click(&mut ws, Some(shapecraft_doc::Pick::Edge { body: ItemId(body), edge }));
        step_picks::end(&mut ws, true);
        let p = step_params(&ws, step);
        assert_eq!(p["about"], json!({"body": body, "edge": edge}), "{p}");
        assert!(p.get("origin").is_none() && p.get("axis").is_none(), "{p}");
    }

    #[test]
    fn a_turn_about_a_line_opens_with_it_and_done_keeps_it() {
        let (mut ws, step) = axis_turn(false);
        pick_axis_again(&mut ws, step);
        let ed = ws.pick_edit.as_ref().unwrap();
        assert_eq!((ed.line, ed.count()), (Some((glam::DVec3::Z * 10.0, glam::DVec3::Y)), 1));
        assert_eq!(axis_row(&ws, ed.step), Some(("axis", 1)));
        step_picks::end(&mut ws, true);
        assert!(ws.pick_edit.is_none());
        let p = step_params(&ws, step);
        assert_eq!(line_of(&p), Some([[0.0, 0.0, 10.0], [0.0, 1.0, 0.0]]), "{p}");
        assert_eq!(p.get("about"), None, "{p}");
    }

    #[test]
    fn a_turn_takes_a_sketch_line_as_its_axis() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Turn about a line");
        s.execute("sketch", &json!({"plane": "xz"})).unwrap();
        s.execute("line", &json!({"a": [20, 0], "b": [20, 10]})).unwrap();
        let sketch = s.active_sketch.unwrap();
        s.active_sketch = None;
        s.execute("primitive", &json!({"kind": "box", "at": [40, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id.0;
        s.execute("rotate", &json!({"items": [body], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 30, "tool": "axis"})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        pick_axis_again(&mut ws, step);
        let line = shapecraft_doc::Pick::SketchEntity { sketch, entity: 0 };
        step_picks::click(&mut ws, Some(line));
        assert_eq!(ws.session.selection, [line]);
        assert_eq!(ws.pick_edit.as_ref().unwrap().count(), 1);
        step_picks::end(&mut ws, true);
        let p = step_params(&ws, step);
        let [o, d] = line_of(&p).unwrap();
        assert!((glam::DVec3::from(o) - glam::DVec3::X * 20.0).length() < 1e-9, "{p}");
        assert!((d[2].abs() - 1.0).abs() < 1e-9, "{p}");
        assert_eq!(p.get("about"), None, "{p}");
    }

    #[test]
    fn the_same_axis_clicked_again_lets_go() {
        let (mut ws, step) = edge_axis_turn();
        pick_axis_again(&mut ws, step);
        step_picks::take_world_axis(&mut ws, 0);
        assert!(ws.pick_edit.as_ref().unwrap().picks.is_empty() && ws.session.selection.is_empty());
        step_picks::take_world_axis(&mut ws, 0);
        assert_eq!(ws.pick_edit.as_ref().unwrap().count(), 0);
        step_picks::end(&mut ws, true);
        assert!(ws.pick_edit.is_some(), "nothing picked keeps picking");
    }

    #[test]
    fn an_origin_axis_dropped_from_its_chip_is_picked_again() {
        let (mut ws, step) = axis_turn(true);
        ws.open_history_step(step);
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[1];
        step_picks::drop_one(&mut ws, step, slot, 0);
        assert_eq!(ws.pick_edit.as_ref().unwrap().count(), 0);
        step_picks::take_world_axis(&mut ws, 0);
        let rolled = ws.pick_edit.as_ref().unwrap().step;
        step_picks::drop_one(&mut ws, rolled, slot, 0);
        assert_eq!(ws.pick_edit.as_ref().unwrap().count(), 0, "dropped while picking");
        step_picks::take_world_axis(&mut ws, 0);
        step_picks::end(&mut ws, true);
        assert_eq!(line_of(&step_params(&ws, step)), Some([[0.0; 3], [1.0, 0.0, 0.0]]));
    }

    /// Closing a chip of one row while another is picked again changes neither.
    #[test]
    fn a_chip_closed_on_another_row_leaves_the_pick_alone() {
        let (mut ws, step) = axis_turn(true);
        ws.open_history_step(step);
        let slots = step_picks::step_slots(&ws.session.all_steps()[step]);
        for (picking, closed) in [(slots[1], slots[0]), (slots[0], slots[1])] {
            step_picks::begin(&mut ws, step, picking, serde_json::Map::new());
            let ed = ws.pick_edit.clone().unwrap();
            step_picks::drop_one(&mut ws, ed.step, closed, 0);
            let now = ws.pick_edit.as_ref().unwrap();
            assert_eq!((&now.picks, now.line), (&ed.picks, ed.line), "{}", picking.label);
            ws.escape();
        }
    }

    #[test]
    fn escape_leaves_the_axis_as_it_was() {
        let (mut ws, step) = edge_axis_turn();
        let before = step_params(&ws, step);
        pick_axis_again(&mut ws, step);
        step_picks::take_world_axis(&mut ws, 2);
        ws.escape();
        assert!(ws.pick_edit.is_none());
        assert_eq!(step_params(&ws, step), before);
    }

    #[test]
    fn a_plain_turn_takes_an_origin_axis() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Plain turn");
        s.execute("primitive", &json!({"kind": "box", "at": [25, 0, 0], "length": 10, "width": 10, "height": 5})).unwrap();
        let body = s.doc.bodies[0].id.0;
        s.execute("rotate", &json!({"items": [body], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 30})).unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        assert_eq!(axis_row(&ws, step), Some(("axis", 1)));
        pick_axis_again(&mut ws, step);
        step_picks::take_world_axis(&mut ws, 0);
        step_picks::end(&mut ws, true);
        let p = step_params(&ws, step);
        assert_eq!(line_of(&p), Some([[0.0; 3], [1.0, 0.0, 0.0]]), "{p}");
        assert_eq!(p.get("about"), None, "{p}");
    }

    #[test]
    fn a_revolves_axis_edit_takes_no_free_line() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Revolve axis");
        s.execute("sketch", &json!({"plane": "xz"})).unwrap();
        s.execute("rectangle", &json!({"corner": [5, 0], "opposite": [10, 10]})).unwrap();
        let sketch = s.active_sketch.unwrap().0;
        s.execute("revolve", &json!({"sketch": sketch, "region": 0, "axis": {"origin": [0, 0, 0], "dir": [0, 0, 1]}, "angle": 360}))
            .unwrap();
        s.selection.clear();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.open_history_step(step);
        let slot = step_picks::step_slots(&ws.session.all_steps()[step])[0];
        assert_eq!(slot.label, "Axis");
        step_picks::begin(&mut ws, step, slot, serde_json::Map::new());
        step_picks::take_world_axis(&mut ws, 0);
        let ed = ws.pick_edit.as_ref().unwrap();
        assert_eq!((ed.line, ed.count()), (None, 0));
    }
}
