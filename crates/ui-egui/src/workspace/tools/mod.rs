//! Interactive tools: what happens between choosing a tool and the command that commits it.
//!
//! This file holds the `Tool` enum, its hints, and each tool's state. `setup` builds a tool from the selection
//! and the command its value makes; `commit` applies a tool's result and adds the sketch entities the drawing
//! tools make.

use glam::{DVec2, DVec3};
use serde_json::json;
use shapecraft_doc::{ItemId, Pick, SketchPlane, VarKind};
use shapecraft_engine::Session;

use super::Workspace;
use super::toolbar::ToolKind;

mod body_mirror;
mod commit;
mod setup;

pub use body_mirror::{BodyMirrorTool, MirrorField, MirrorHit, MirrorPlane};
pub(crate) use setup::{first_scale_handle, on_curve, picked_faces};
use setup::{selected_items_bounds, v3, with_items};

/// What a [`Tool::ByPoints`] draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointShape {
    /// The two ends of a diameter.
    Circle2,
    /// Three points on the rim.
    Circle3,
    /// Two opposite corners of its box.
    EllipseBox,
}

impl PointShape {
    pub fn clicks(self) -> usize {
        if self == PointShape::Circle3 { 3 } else { 2 }
    }

    /// The shape through these points (the last may be the cursor): a circle's center and radius, or an
    /// ellipse's center and half-sizes. None while too few or they're in a line.
    pub fn solve(self, pts: &[DVec2]) -> Option<(DVec2, f64, f64)> {
        match (self, pts) {
            (PointShape::Circle2, [a, b, ..]) => {
                let r = a.distance(*b) / 2.0;
                (r > 1e-9).then(|| ((*a + *b) / 2.0, r, r))
            }
            (PointShape::Circle3, [a, b, c, ..]) => {
                let (ab, ac) = (*b - *a, *c - *a);
                let d = 2.0 * ab.perp_dot(ac);
                if d.abs() < 1e-9 * ab.length().max(ac.length()).powi(2).max(1e-12) {
                    return None;
                }
                let o = DVec2::new(
                    ac.y * ab.length_squared() - ab.y * ac.length_squared(),
                    ab.x * ac.length_squared() - ac.x * ab.length_squared(),
                ) / d;
                let r = o.length();
                Some((*a + o, r, r))
            }
            (PointShape::EllipseBox, [a, b, ..]) => {
                let h = (*b - *a).abs() / 2.0;
                (h.x > 1e-9 && h.y > 1e-9).then(|| ((*a + *b) / 2.0, h.x, h.y))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Tool {
    Idle,
    PickPlane {
        hovered: Option<usize>,
    },
    Line {
        first: Option<DVec2>,
        last: Option<DVec2>,
    },
    Rectangle {
        first: Option<DVec2>,
    },
    Circle {
        center: Option<DVec2>,
    },
    Polygon {
        center: Option<DVec2>,
    },
    /// Slot: the first end's center (or the middle), then the other end's center, then the cursor sets the radius.
    /// `length`, `radius`: as typed and fixed with Return (the pointer goes on aiming), kept as dimensions.
    Slot {
        middle: bool,
        a: Option<DVec2>,
        b: Option<DVec2>,
        length: Option<f64>,
        radius: Option<f64>,
    },
    /// Start, then end; the cursor bends it until the third click.
    Arc {
        a: Option<DVec2>,
        b: Option<DVec2>,
    },
    /// 3-Point Ellipse: center, the end of one axis, then the cursor sets the other axis.
    Ellipse {
        center: Option<DVec2>,
        major: Option<DVec2>,
    },
    /// A tool waiting for something to be selected before it can start.
    Await {
        kind: ToolKind,
        title: &'static str,
        hint: &'static str,
    },
    /// A shape drawn by clicking its points: a circle through two or three, an ellipse in a box (#128, #129).
    ByPoints {
        shape: PointShape,
        pts: Vec<DVec2>,
    },
    /// Rectangle, 3 Points: one side's two ends, then the cursor sets the width.
    Rect3 {
        a: Option<DVec2>,
        b: Option<DVec2>,
    },
    /// Fit (through the points) or Control (the points pull the curve).
    Spline {
        points: Vec<DVec2>,
        control: bool,
    },
    Extrude(ExtrudeTool),
    Fillet(FilletTool),
    Shell(ShellTool),
    Primitive(PrimitiveTool),
    Revolve(RevolveTool),
    Move(MoveTool),
    Mirror(MirrorTool),
    BodyMirror(BodyMirrorTool),
    Pattern(PatternTool),
    OffsetFace(OffsetFaceTool),
    /// Thread: live from the moment a cylindrical face is picked.
    Thread(ThreadTool),
    Scale(ScaleTool),
    Loft(LoftTool),
    Sweep(SweepTool),
    Fill(FillTool),
    /// The curve under the cursor (of any shown sketch, open or not: #176) and where on it (sketch coordinates).
    Trim {
        target: Option<(ItemId, u32, DVec2)>,
    },
    /// The line or arc under the cursor and where on it; `from`: how many undo steps there were when it started (Escape
    /// goes back there).
    Extend {
        target: Option<(ItemId, u32, DVec2)>,
        from: usize,
    },
    OffsetEdge(OffsetEdgeTool),
    RotateAxis(RotateAxisTool),
    OffsetPlane(OffsetPlaneTool),
    CircularPattern(CircularPatternTool),
    /// Project: click body edges, faces or another sketch's curves to copy them into the sketch.
    Project,
    /// Text: where it starts (after the first click) and what's typed so far.
    /// Text (26.200): `at` None while the Add Text dialog is up; then the block sits centered on `at`, turned by
    /// `angle` (radians), while it's moved and turned with its handles. `align`: 0 left, 1 center, 2 right.
    Text {
        at: Option<DVec2>,
        text: String,
        size: f64,
        align: u8,
        angle: f64,
    },
    /// Plane Through 3 Points: the points clicked so far.
    Plane3 {
        points: Vec<DVec3>,
    },
    /// Align: the bodies to move and the face of theirs that should meet the next face clicked.
    /// `edge`: `from` is a straight edge (it turns parallel to the target edge), not a face.
    /// `chosen`: the bodies are settled (false while they are still being picked, before Next).
    /// `from_at`: the point of `from` that meets the target, when it isn't its middle.
    /// `drag`: a snap point of `from` being dragged to its target.
    Align {
        items: Vec<ItemId>,
        from: Option<(ItemId, u32)>,
        to: Option<serde_json::Value>,
        flip: bool,
        edge: bool,
        chosen: bool,
        from_at: Option<DVec3>,
        drag: Option<AlignDrag>,
    },
    /// Axis Through 2 Points: the points clicked so far.
    Axis2 {
        points: Vec<DVec3>,
    },
    /// Plane Perpendicular to Edge at Point (`perp`) or Parallel to Face at Point: the edge, face or plane picked
    /// first; the next click places the plane through that point.
    PointPlane {
        perp: bool,
        base: Option<Pick>,
    },
    /// Translate (N), as observed (335–339, 26.230): the items' corners, edge middles and face centers show as
    /// snap dots; click a start point, then an end point (clicking again moves it). From the start the items follow
    /// the pointer (`aim`), the originals see-through; Done moves (or copies) the items by the difference.
    Translate {
        items: Vec<ItemId>,
        from: Option<DVec3>,
        to: Option<DVec3>,
        copy: bool,
        aim: Option<DVec3>,
        /// Snap points with the normals of the flat faces they lie on (shown only when one faces the viewer).
        dots: Vec<(DVec3, Vec<DVec3>)>,
    },
    /// Sketch Fillet (26.200, s11-095): the corners that can be rounded, those picked, and the radius.
    SketchFillet {
        all: Vec<DVec2>,
        corners: Vec<DVec2>,
        radius: f64,
        /// Chamfer (#127): the corners cut straight, `radius` being the distance back along each side.
        chamfer: bool,
    },
    /// Plane - Through Edge / On Curve at Point (345–346): the plane is made at once; a handle turns it about the
    /// edge or slides it along.
    EdgePlane(EdgePlaneTool),
    /// Plane - Midplane (between two flat faces or planes): made at once, held until Done; Cancel takes it back.
    Midplane,
    /// Plane - Midplane started with fewer than two faces picked: faces or planes are picked here, and the plane comes
    /// up once there are two.
    MidplanePick,
    /// Offset Edge on a body edge (347–350): an arrow into each flat face beside the edge; the copy goes into a
    /// new sketch on the face pulled into, on Done.
    BodyEdgeOffset(BodyEdgeOffsetTool),
    /// Union / Subtract / Intersect as observed (380–385): the selected bodies, then the bodies clicked; Done applies.
    Boolean(BooleanTool),
    Onto(OntoTool),
}

/// Tools that take items and then a face they go onto (26.200): Replace Face (s11-123..130; faces of one body onto a
/// face or plane, Flip Alignment) and Project as Edge (s11-134..138; regions, faces or edges imprinted on a face).
/// Applied live once both are picked; Done keeps it. `error` is the last refusal, shown in the tool's card.
#[derive(Clone, Debug, Default)]
pub struct OntoTool {
    pub project: bool,
    /// Project as Sketch from outside a sketch (with `project`): the items go into a new sketch on the target.
    pub sketch: bool,
    /// Each item and where its badge sits.
    pub items: Vec<(Pick, DVec3)>,
    /// The target ({"body", "face"} or {"plane"}) and where its badge sits.
    pub to: Option<(serde_json::Value, DVec3)>,
    pub flip: bool,
    pub error: Option<String>,
}

impl OntoTool {
    pub fn title(&self) -> &'static str {
        match (self.project, self.sketch) {
            (true, true) => "Project as Sketch",
            (true, false) => "Project as Edge",
            _ => "Replace Face",
        }
    }

    pub fn command(&self) -> &'static str {
        match (self.project, self.sketch) {
            (true, true) => "project_sketch",
            (true, false) => "project_edge",
            _ => "replace_face",
        }
    }

    /// Replace Face: the body whose faces move.
    pub fn body(&self) -> Option<ItemId> {
        self.items.iter().find_map(|(p, _)| match p {
            Pick::Face { body, .. } => Some(*body),
            _ => None,
        })
    }

    /// Whether a click on `p` adds (or takes back) an item rather than setting the target.
    pub fn takes_item(&self, p: &Pick) -> bool {
        match p {
            Pick::Face { .. } if self.project => self.items.is_empty() || self.to.is_some(),
            Pick::Face { body, .. } => self.items.is_empty() || self.body() == Some(*body) && self.items.iter().any(|(i, _)| i == p),
            Pick::Edge { .. } | Pick::Region { .. } => self.project,
            _ => false,
        }
    }

    /// The item's chip in the card ("1 body" for a body face in Project as Edge, as observed).
    pub fn chip(&self, p: &Pick) -> &'static str {
        match p {
            Pick::Edge { .. } => "1 edge",
            Pick::Face { .. } if self.project => "1 body",
            _ => "1 face",
        }
    }

    pub fn params(&self) -> Option<serde_json::Value> {
        let (to, _) = self.to.as_ref()?;
        if self.items.is_empty() {
            return None;
        }
        if self.project {
            let items: Vec<serde_json::Value> = self
                .items
                .iter()
                .filter_map(|(p, _)| match *p {
                    Pick::Face { body, face } => Some(json!({ "body": body.0, "face": face })),
                    Pick::Edge { body, edge } => Some(json!({ "body": body.0, "edge": edge })),
                    Pick::Region { sketch, region } => Some(json!({ "sketch": sketch.0, "region": region })),
                    _ => None,
                })
                .collect();
            return Some(json!({ "to": to, "items": items }));
        }
        let body = self.body()?;
        let faces: Vec<u32> = self
            .items
            .iter()
            .filter_map(|(p, _)| match *p {
                Pick::Face { body: b, face } if b == body => Some(face),
                _ => None,
            })
            .collect();
        Some(json!({ "body": body.0, "faces": faces, "to": to, "flip": self.flip }))
    }
}

#[derive(Clone, Debug)]
pub struct BooleanTool {
    /// "union", "subtract" or "intersect".
    pub op: &'static str,
    /// What's kept (Subtract: what's cut from).
    pub targets: Vec<ItemId>,
    /// Subtract: what's cut away.
    pub tools: Vec<ItemId>,
    /// Keep Originals: 0 none, 1 targets, 2 tools, 3 all (Union/Intersect: 0 or 3).
    pub keep: u8,
}

impl BooleanTool {
    pub fn title(&self) -> &'static str {
        match (self.op, cfg!(target_os = "macos")) {
            ("subtract", true) => "Subtract (⌘ B)",
            ("subtract", false) => "Subtract (Ctrl+B)",
            ("intersect", true) => "Intersect (⌘ I)",
            ("intersect", false) => "Intersect (Ctrl+I)",
            (_, true) => "Union (⌘ U)",
            (_, false) => "Union (Ctrl+U)",
        }
    }

    /// Enough bodies to apply.
    pub fn ready(&self) -> bool {
        if self.op == "subtract" { !self.targets.is_empty() && !self.tools.is_empty() } else { self.targets.len() >= 2 }
    }

    /// A clicked body joins (or leaves) the operation.
    pub fn toggle(&mut self, body: ItemId) {
        if self.op == "subtract" && self.targets.contains(&body) {
            return;
        }
        // The first body clicked is the one cut from.
        let list = if self.op == "subtract" && !self.targets.is_empty() { &mut self.tools } else { &mut self.targets };
        match list.iter().position(|b| *b == body) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(body),
        }
    }

    /// Subtract: a role badge clicked swaps that body between what's cut from (+) and what cuts (−), as the manual
    /// describes; the last body left on a side stays (nothing to swap with).
    pub fn swap_role(&mut self, body: ItemId) {
        if let Some(i) = self.targets.iter().position(|b| *b == body) {
            self.targets.remove(i);
            self.tools.push(body);
        } else if let Some(i) = self.tools.iter().position(|b| *b == body) {
            self.tools.remove(i);
            self.targets.push(body);
        }
    }

    pub fn keep_label(&self) -> &'static str {
        match self.keep {
            0 if self.op == "subtract" => "None",
            1 => "Targets",
            2 => "Tools",
            3 if self.op == "subtract" => "All",
            3 => "On",
            _ => "Off",
        }
    }

    /// Cycles Keep Originals: Off/On, or for Subtract None → Targets → Tools → All (only None was observed).
    pub fn next_keep(&mut self) {
        self.keep = if self.op == "subtract" {
            (self.keep + 1) % 4
        } else if self.keep == 0 {
            3
        } else {
            0
        };
    }

    /// The commands that apply it: one per Subtract target.
    pub fn requests(&self) -> Vec<(&'static str, serde_json::Value)> {
        let keep = match self.keep {
            1 => "target",
            2 => "tools",
            3 => "all",
            _ => "none",
        };
        let ids = |v: &[ItemId]| v.iter().map(|i| i.0).collect::<Vec<_>>();
        if self.op == "subtract" {
            self.targets.iter().map(|t| ("subtract", json!({ "target": t.0, "tools": ids(&self.tools), "keep": keep }))).collect()
        } else {
            match self.targets.split_first() {
                Some((t, rest)) => vec![(self.op, json!({ "target": t.0, "tools": ids(rest), "keep": keep }))],
                None => Vec::new(),
            }
        }
    }
}

/// Tools ▸ Primitives: the shape, where it goes once a point is clicked (point and up), its sizes (mm) and Result.
#[derive(Clone, Debug)]
pub struct PrimitiveTool {
    /// 0 Box, 1 Sphere, 2 Cone, 3 Cylinder.
    pub kind: usize,
    pub at: Option<(DVec3, DVec3)>,
    pub length: f64,
    pub width: f64,
    pub height: f64,
    pub diameter: f64,
    pub top: f64,
    /// "new", "union", "subtract" or "intersect" (new by default).
    pub result: &'static str,
    /// The arrow being pulled (its size, `active`): where the pull began and the value then.
    pub dragging: Option<(egui::Pos2, f64)>,
    /// The size typed numbers and the pulled arrow change ([`PrimitiveTool::HEIGHT`]…), its pill edged blue.
    pub active: usize,
    /// Which end of a two-ended size is held (+1 / -1 along its axis).
    pub end: f64,
    /// The parameters the live step was last made with.
    pub applied: Option<serde_json::Value>,
}

/// One of a placed primitive's arrows: the size it changes, which end, where its tip is and the way it points, and how
/// much the size grows per mm the tip moves (2 for a size centred on the base, which grows at both ends).
#[derive(Clone, Copy, Debug)]
pub struct PrimitiveHandle {
    pub size: usize,
    pub end: f64,
    pub tip: DVec3,
    pub dir: DVec3,
    pub per_mm: f64,
}

impl PrimitiveTool {
    pub const KINDS: [&'static str; 4] = ["box", "sphere", "cone", "cylinder"];
    pub const NAMES: [&'static str; 4] = ["Box", "Sphere", "Cone", "Cylinder"];

    pub fn new(kind: usize) -> Self {
        Self {
            kind: kind.min(3),
            at: None,
            length: 10.0,
            width: 10.0,
            height: 10.0,
            diameter: 10.0,
            top: 0.0,
            result: "new",
            dragging: None,
            // What typing changes before any arrow is touched: a box's length, else the diameter.
            active: if kind == 0 { Self::LENGTH } else { Self::DIAMETER },
            end: 1.0,
            applied: None,
        }
    }

    pub const HEIGHT: usize = 0;
    pub const LENGTH: usize = 1;
    pub const WIDTH: usize = 2;
    pub const DIAMETER: usize = 3;
    pub const TOP: usize = 4;

    pub fn name(&self) -> &'static str {
        Self::NAMES[self.kind.min(3)]
    }

    /// The size a handle changes, as it stands.
    pub fn size(&self, size: usize) -> f64 {
        match size {
            Self::LENGTH => self.length,
            Self::WIDTH => self.width,
            Self::DIAMETER => self.diameter,
            Self::TOP => self.top,
            _ => self.height,
        }
    }

    /// Sets a size, kept to what the shape allows: the height any way but zero, a cone's top down to a point, the rest
    /// above nothing.
    pub fn set_size(&mut self, size: usize, v: f64) {
        if !v.is_finite() {
            return;
        }
        match size {
            Self::LENGTH => self.length = v.abs().max(0.1),
            Self::WIDTH => self.width = v.abs().max(0.1),
            Self::DIAMETER => self.diameter = v.abs().max(0.1),
            Self::TOP => self.top = v.max(0.0),
            _ if v.abs() > 1e-6 => self.height = v,
            _ => {}
        }
    }

    /// The frame it's built in, as the engine builds it: the base point, up, the length way and the width way.
    pub fn frame(&self) -> Option<(DVec3, DVec3, DVec3, DVec3)> {
        let (at, n) = self.at?;
        let hint = if n.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
        let u = (hint - n * hint.dot(n)).normalize_or_zero();
        let u = if u == DVec3::ZERO { n.any_orthonormal_vector() } else { u };
        Some((at, n, u, n.cross(u)))
    }

    /// Its arrows once placed: the height up from the base; a box's length and width
    /// both ways from its middle; a cylinder's diameter both ways at half height; a cone's base diameter at the base and
    /// its top diameter at the top; a sphere's diameter through its centre.
    /// A round shape's diameter runs across the view (`side`, the screen's right in the world), on the base's plane.
    pub fn handles(&self, side: DVec3) -> Vec<PrimitiveHandle> {
        let Some((at, n, u, v)) = self.frame() else { return Vec::new() };
        let across = (side - n * side.dot(n)).try_normalize().unwrap_or(u);
        let up = |size, tip, dir| PrimitiveHandle { size, end: 1.0, tip, dir, per_mm: 1.0 };
        let both = |size, c: DVec3, dir: DVec3, half: f64| {
            [1.0, -1.0].map(|e| PrimitiveHandle { size, end: e, tip: c + dir * half * e, dir: dir * e, per_mm: 2.0 })
        };
        let height = up(Self::HEIGHT, at + n * self.height, n * self.height.signum());
        let mid = at + n * self.height / 2.0;
        let mut out = Vec::new();
        match self.kind {
            0 => {
                out.push(height);
                out.extend(both(Self::LENGTH, mid, u, self.length / 2.0));
                out.extend(both(Self::WIDTH, mid, v, self.width / 2.0));
            }
            1 => out.extend(both(Self::DIAMETER, at, across, self.diameter / 2.0)),
            2 => {
                out.push(height);
                out.extend(both(Self::DIAMETER, at, across, self.diameter / 2.0));
                // A pointed top has one ↔ at the point.
                let top = both(Self::TOP, at + n * self.height, across, self.top / 2.0);
                if self.top > 1e-9 { out.extend(top) } else { out.push(top[0]) }
            }
            _ => {
                out.push(height);
                out.extend(both(Self::DIAMETER, mid, across, self.diameter / 2.0));
            }
        }
        out
    }

    /// The command that makes it, once placed.
    pub fn request(&self) -> Option<(&'static str, serde_json::Value)> {
        let (at, n) = self.at?;
        let mut p = serde_json::json!({
            "kind": Self::KINDS[self.kind.min(3)],
            "at": [at.x, at.y, at.z],
            "normal": [n.x, n.y, n.z],
            "result": self.result,
        });
        let o = p.as_object_mut()?;
        let mut put = |k: &str, v: f64| {
            o.insert(k.into(), serde_json::json!(v));
        };
        match self.kind {
            0 => {
                put("length", self.length);
                put("width", self.width);
                put("height", self.height);
            }
            1 => put("diameter", self.diameter),
            2 => {
                put("base_diameter", self.diameter);
                put("top_diameter", self.top);
                put("height", self.height);
            }
            _ => {
                put("diameter", self.diameter);
                put("height", self.height);
            }
        }
        Some(("primitive", p))
    }
}

#[derive(Clone, Debug)]
pub struct BodyEdgeOffsetTool {
    pub body: ItemId,
    pub edge: u32,
    /// The flat faces beside the edge, each with the way into it from the edge (in its plane, square to the edge) and
    /// its outward normal.
    pub faces: Vec<(u32, DVec3, DVec3)>,
    pub active: usize,
    pub anchor: DVec3,
    pub distance: f64,
    pub dragging: Option<(egui::Pos2, f64)>,
    /// The edge's points, for drawing the copy.
    pub line: Vec<DVec3>,
}

impl BodyEdgeOffsetTool {
    pub fn from_selection(s: &Session, at: Option<DVec3>) -> Option<Self> {
        let [Pick::Edge { body, edge }] = s.selection.as_slice() else { return None };
        let b = s.doc.body(*body)?;
        let k = b.mesh.edge_ids.iter().position(|e| e == edge)?;
        let line: Vec<DVec3> = b.mesh.edges.get(k)?.iter().map(|p| v3(*p)).collect();
        let (first, last) = (*line.first()?, *line.last()?);
        // The click point when it's on the edge, else the edge's middle.
        let anchor = at
            .filter(|p| line.windows(2).any(|w| seg_point_dist(*p, w[0], w[1]) < 1e-3 * (1.0 + first.distance(last))))
            .or_else(|| polyline_middle(line.clone()))?;
        let tangent = line
            .windows(2)
            .min_by(|a, c| seg_point_dist(anchor, a[0], a[1]).total_cmp(&seg_point_dist(anchor, c[0], c[1])))
            .map(|w| w[1] - w[0])?;
        let mut faces = Vec::new();
        for f in b.mesh.edge_faces.get(k)?.iter().filter(|f| **f != u32::MAX) {
            let Some(fp) = s.kernel.face_plane(&b.shape, *f).ok().flatten() else { continue };
            let mut d = fp.normal.cross(tangent).normalize_or_zero();
            if d.dot(fp.origin - anchor) < 0.0 {
                d = -d;
            }
            if d.length() > 0.5 {
                faces.push((*f, d, fp.normal));
            }
        }
        (!faces.is_empty()).then_some(Self { body: *body, edge: *edge, faces, active: 0, anchor, distance: 0.0, dragging: None, line })
    }

    pub fn dir(&self) -> DVec3 {
        self.faces.get(self.active).map_or(DVec3::X, |f| f.1)
    }

    /// Starts on the face that faces the viewer most, as observed (347).
    pub fn face_viewer(&mut self, back: DVec3) {
        if let Some((i, _)) = self.faces.iter().enumerate().max_by(|a, b| a.1.2.dot(back).total_cmp(&b.1.2.dot(back))) {
            self.active = i;
        }
    }

    pub fn request(&self, d: f64) -> Option<(&'static str, serde_json::Value)> {
        let face = self.faces.get(self.active)?.0;
        (d.abs() > 1e-9).then(|| ("offset_body_edge", json!({ "body": self.body.0, "edge": self.edge, "face": face, "distance": d })))
    }
}

/// A curved face's outward normal where it was clicked (from the display mesh's nearest triangle on it), if the
/// point is on that face.
fn curved_normal_at(m: &shapecraft_kernel::Mesh, face: u32, p: DVec3) -> Option<DVec3> {
    let v = |i: u32| m.positions.get(i as usize).map(|q| v3(*q));
    let nrm = |i: u32| m.normals.get(i as usize).map(|q| v3(*q));
    let mut best: Option<(f64, DVec3)> = None;
    for (t, tri) in m.indices.as_chunks::<3>().0.iter().enumerate() {
        if m.triangle_faces.get(t) != Some(&face) {
            continue;
        }
        let (Some(a), Some(b), Some(c)) = (v(tri[0]), v(tri[1]), v(tri[2])) else { continue };
        let d = ((a + b + c) / 3.0).distance(p);
        if best.is_none_or(|(bd, _)| d < bd) {
            let n = nrm(tri[0]).unwrap_or_default() + nrm(tri[1]).unwrap_or_default() + nrm(tri[2]).unwrap_or_default();
            let size = a.distance(b).max(b.distance(c)).max(c.distance(a));
            if d < size * 2.0 + 1e-3 {
                best = Some((d, n));
            }
        }
    }
    best.and_then(|(_, n)| n.try_normalize())
}

fn seg_point_dist(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    (a + d * t).distance(p)
}

#[derive(Clone, Debug)]
pub struct EdgePlaneTool {
    pub body: ItemId,
    pub edge: u32,
    /// A sketch's curve (sketch, entity) instead of the body edge.
    pub curve: Option<(ItemId, u32)>,
    /// Through the edge (turned by `value` degrees), or square to it at `value` (0..1 along it).
    pub through: bool,
    pub value: f64,
    pub dragging: Option<(egui::Pos2, f64)>,
}

impl EdgePlaneTool {
    pub fn request(&self, v: f64) -> (&'static str, serde_json::Value) {
        if let Some((sketch, entity)) = self.curve {
            return if self.through {
                ("plane_through_edge", json!({ "sketch": sketch.0, "entity": entity, "angle": v }))
            } else {
                ("plane_on_curve", json!({ "sketch": sketch.0, "entity": entity, "at": v }))
            };
        }
        if self.through {
            ("plane_through_edge", json!({ "body": self.body.0, "edge": self.edge, "angle": v }))
        } else {
            ("plane_on_curve", json!({ "body": self.body.0, "edge": self.edge, "at": v }))
        }
    }

    /// The edge's points, start to end.
    pub fn line(&self, s: &Session) -> Vec<DVec3> {
        if let Some((sketch, entity)) = self.curve {
            let Some(sk) = s.doc.sketch(sketch) else { return Vec::new() };
            return sk
                .entities
                .get(entity as usize)
                .map(|e| e.outline().into_iter().map(|q| sk.plane.to_world(q)).collect())
                .unwrap_or_default();
        }
        let Some(b) = s.doc.body(self.body) else { return Vec::new() };
        b.mesh
            .edge_ids
            .iter()
            .position(|e| *e == self.edge)
            .and_then(|k| b.mesh.edges.get(k))
            .map(|l| l.iter().map(|p| v3(*p)).collect())
            .unwrap_or_default()
    }

    /// What it was made from, picked again once the plane is made.
    pub fn pick(&self) -> Pick {
        match self.curve {
            Some((sketch, entity)) => Pick::SketchEntity { sketch, entity },
            None => Pick::Edge { body: self.body, edge: self.edge },
        }
    }

    /// The point `at` (0..1) of the way along the edge.
    pub fn point_at(&self, s: &Session, at: f64) -> Option<DVec3> {
        let pts = self.line(s);
        let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
        let mut left = total * at.clamp(0.0, 1.0);
        for w in pts.windows(2) {
            let l = w[0].distance(w[1]);
            if l >= left && l > 0.0 {
                return Some(w[0].lerp(w[1], left / l));
            }
            left -= l;
        }
        pts.last().copied()
    }
}

#[derive(Clone, Debug)]
pub struct OffsetPlaneTool {
    /// What it's parallel to, as the command's "from" parameter.
    pub from: serde_json::Value,
    pub anchor: DVec3,
    pub dir: DVec3,
    pub distance: f64,
    /// How big the new plane is drawn, when started from an origin square; else the engine sizes it.
    pub size: Option<f64>,
    pub dragging: Option<(egui::Pos2, f64)>,
}

/// The origin planes' squares, as the commands name them.
const SQUARES: [(&str, SketchPlane); 3] = [("xy", SketchPlane::XY), ("xz", SketchPlane::XZ), ("yz", SketchPlane::YZ)];

impl OffsetPlaneTool {
    pub fn from_selection(s: &Session) -> Option<Self> {
        s.selection.iter().find_map(|p| {
            let (from, anchor, dir) = match *p {
                Pick::Face { body, face } => {
                    let fp = s.kernel.face_plane(&s.doc.body(body)?.shape, face).ok().flatten()?;
                    (json!({ "body": body.0, "face": face }), fp.origin, fp.normal)
                }
                Pick::Plane { plane } => {
                    let pl = s.doc.plane(plane)?;
                    (json!({ "plane": plane.0 }), pl.plane.origin, pl.plane.normal())
                }
                Pick::Region { sketch, region } => {
                    let sk = s.doc.sketch(sketch)?;
                    (json!({ "sketch": sketch.0 }), sk.plane.to_world(sk.region(region)?.centroid), sk.plane.normal())
                }
                _ => return None,
            };
            Some(Self { from, anchor, dir, distance: 0.0, size: None, dragging: None })
        })
    }

    /// The origin square it started from (0 XY, 1 XZ, 2 YZ).
    pub fn square(&self) -> Option<usize> {
        SQUARES.iter().position(|(name, _)| self.from == *name)
    }

    /// Started from an origin square (0 XY, 1 XZ, 2 YZ), its new plane drawn `size` mm big.
    pub fn from_square(square: usize, size: f64) -> Option<Self> {
        let (name, plane) = SQUARES.get(square)?;
        Some(Self { from: json!(name), anchor: plane.origin, dir: plane.normal(), distance: 0.0, size: Some(size), dragging: None })
    }

    pub fn request(&self, distance: f64) -> (&'static str, serde_json::Value) {
        let mut params = json!({ "from": self.from, "distance": distance });
        if let Some(size) = self.size {
            params["size"] = json!(size);
        }
        ("offset_plane", params)
    }
}

#[derive(Clone, Debug)]
pub struct OffsetEdgeTool {
    pub sketch: ItemId,
    pub entities: Vec<u32>,
    /// A region whose whole outline is offset, instead of picked curves.
    pub region: Option<u32>,
    /// A flat body face whose outline is offset into a new sketch on it (no sketch yet).
    pub face: Option<(ItemId, u32)>,
    /// Edges of bodies lying on the open sketch's plane (a board's outline): only their offset is added.
    pub edges: Vec<(ItemId, u32)>,
    pub distance: f64,
    /// A point on the first curve and the way a positive offset moves it, in world space.
    pub anchor: DVec3,
    pub dir: DVec3,
    pub dragging: Option<(egui::Pos2, f64)>,
    /// The curves picked before Chain grew them, for going back to Single.
    pub picked: Vec<u32>,
}

/// Loft: regions and flat faces, in the order they were picked.
#[derive(Clone, Debug, Default)]
pub struct LoftTool {
    pub profiles: Vec<Pick>,
    /// Sketch curves and edges the walls follow.
    pub guides: Vec<Pick>,
    /// The card's settings, as the command takes them (ruled, periodic, continuities and magnitudes).
    pub set: serde_json::Map<String, serde_json::Value>,
    /// The Result badge's choice; empty or "new" makes a new body.
    pub result: &'static str,
}

/// Fill: boundary profiles and guide curves around what to fill, and how the faces meet what's beside each edge.
#[derive(Clone, Debug, Default)]
pub struct FillTool {
    pub profiles: Vec<Pick>,
    pub guides: Vec<Pick>,
    /// How the faces meet what's beside every edge ("g0", "g1" or "g2"), and the edges set on their own (where).
    pub continuity: &'static str,
    pub sides: Vec<(DVec3, &'static str)>,
    /// Where the badges go, once the picks make a closed network: each edge's middle and its choice.
    pub marks: Vec<(DVec3, &'static str)>,
    /// The Result badge's choice; empty or "new" makes a new body.
    pub result: &'static str,
}

/// Sweep: one region or flat face, then the sketch curves and edges it follows.
#[derive(Clone, Debug)]
pub struct SweepTool {
    pub profile: Pick,
    pub path: Vec<Pick>,
    /// The Result badge's choice: "new", "union", "subtract" or "intersect".
    pub result: &'static str,
    /// The card's other settings, as the command takes them (position, orientation, corners, twist, scale).
    pub set: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug)]
pub struct MirrorTool {
    pub items: Vec<ItemId>,
    pub center: DVec3,
    /// Size of the selection (bounding-box diagonal), so the planes cover it.
    pub size: f64,
    /// Hovered plane tile: 0 = YZ (mirror in X), 1 = XZ (in Y), 2 = XY (in Z).
    pub hovered: Option<usize>,
    /// Split Body picks its cutting plane the same way: cut instead of mirroring.
    pub split: bool,
    /// Keep Originals: Mirror makes a mirrored copy (on by default), Split Body leaves the body whole and adds the
    /// pieces (off by default), as observed.
    pub keep: bool,
    /// Split Body (26.200, s12-002..020): the splitting tools clicked (split_body's "with" entries) and where their
    /// badges sit. Applied live as they're picked; Done keeps it.
    pub with: Vec<(serde_json::Value, DVec3)>,
    /// The construction plane picked before the tool, with no items yet.
    pub across: Option<ItemId>,
    /// The pieces the live split added (tinted with the bodies split until Done).
    pub pieces: Vec<ItemId>,
}

/// Offset Face's Distance Type: a flat face offers Offset / Total, a round one Offset / Radius /
/// Diameter (Diameter first picked).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffsetKind {
    Offset,
    Total,
    Radius,
    Diameter,
}

impl OffsetKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Offset => "Offset",
            Self::Total => "Total",
            Self::Radius => "Radius",
            Self::Diameter => "Diameter",
        }
    }
}

#[derive(Clone, Debug)]
pub struct OffsetFaceTool {
    pub body: ItemId,
    pub faces: Vec<u32>,
    /// Picked faces of other bodies, offset with them in the same step (#202).
    pub more: Vec<(ItemId, Vec<u32>)>,
    pub distance: f64,
    pub anchor: DVec3,
    /// Out of the part, along the first face's normal.
    pub dir: DVec3,
    pub dragging: Option<(egui::Pos2, f64)>,
    /// How far the part reaches behind the face to an opposite parallel face (the "Total" distance type).
    pub thickness: Option<f64>,
    /// A face turned about an axis (cylinder, cone): the radius at the anchor and the axis point level with it.
    /// Its distance type is Radius (dashed line to the axis) or Diameter (dashed line across to the far wall).
    pub radius: Option<(f64, DVec3)>,
    /// A fillet's face (observed 362–364): pulling it changes that fillet's radius ("R0.9 mm", "Edit Fillet 01");
    /// down to nothing removes the fillet.
    pub fillet: Option<FilletFace>,
    /// Whether the face offers distance types: a flat face (Offset / Total) or a cylinder's wall (Offset / Radius /
    /// Diameter). Cones, spheres and free-form faces only offset, with the value always on show (26.202, s40-023/024).
    pub kinds: bool,
    /// Started on a whole body (its faces all picked): Done shows from the start.
    pub whole: bool,
}

#[derive(Clone, Debug)]
pub struct FilletFace {
    /// The fillet's history step and its name there.
    pub step: usize,
    pub label: String,
    pub radius: f64,
    pub convex: bool,
}

impl FilletFace {
    /// The radius after pulling the face `d` along its outward normal.
    pub fn radius_after(&self, d: f64) -> f64 {
        (if self.convex { self.radius - d } else { self.radius + d }).max(0.0)
    }
}

/// Scale, as observed (313–323): a gizmo at the selection's center. Non-uniform has a "hammer" per axis
/// (stretches along it) and a tab per plane (stretches the two axes in it); Uniform has one hammer pointing up.
/// The center can be dragged elsewhere: that's the point it scales from.
#[derive(Clone, Debug)]
pub struct ScaleTool {
    pub items: Vec<ItemId>,
    /// One picked rim (closed edge) scaled on its own, about its center.
    pub edge: Option<(ItemId, u32)>,
    /// One picked flat face scaled in place (#121): the faces beside it follow (a funnel from a cylinder's top).
    pub face: Option<(ItemId, u32)>,
    pub pivot: DVec3,
    /// The selection's half size per axis: pulling a hammer this far (in mm) doubles that axis.
    pub half: [f64; 3],
    pub uniform: bool,
    /// The handle being (or last) dragged: Arrow(axis) or Plane(normal axis). Uniform uses Arrow(2).
    pub handle: Handle,
    pub factor: f64,
    pub dragging: Option<(egui::Pos2, f64)>,
    pub relocating: bool,
    /// The center sits on a face center it snapped to (drawn purple).
    pub snapped: bool,
    pub copy: bool,
}

#[derive(Clone, Debug)]
pub struct PatternTool {
    pub items: Vec<ItemId>,
    /// Picked faces of one body repeated on their own (then `items` is empty).
    pub faces: Option<(ItemId, Vec<u32>)>,
    /// The bodies a click just let go of to take a face in their place: a double-click reads them.
    pub let_go: Vec<ItemId>,
    pub frame: GizmoFrame,
    pub pivot: DVec3,
    /// The directions along the frame's axes: X, Y and Z for bodies and faces.
    pub dirs: [LinearDir; 3],
    /// The direction that takes typing, Tab and the pull: the last one pulled or clicked.
    pub active: usize,
    pub dragging: Option<(egui::Pos2, f64)>,
    /// The Result badge's choice for bodies: "new", "union", "subtract" or "intersect".
    pub result: &'static str,
    /// The value box is on the active direction's Quantity (Tab or a click on its pill), not on its distance.
    pub count_field: bool,
    /// The dot is being dragged to another spot.
    pub relocating: bool,
    /// The dot was dragged: picks no longer centre it.
    pub relocated: bool,
    /// A History step opened on the canvas (see ExtrudeTool::step).
    pub step: Option<(usize, usize)>,
}

/// One direction of a linear pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearDir {
    /// The distance as shown: between neighbours (Spacing) or first to last (Total). Its sign is the side.
    pub distance: f64,
    /// How many along this direction, the original included.
    pub count: u32,
    /// Distance Type "Total" (357): the distance spans all the copies.
    pub total: bool,
}

impl LinearDir {
    /// A direction that repeats nothing: `0 mm`, `1`, Spacing.
    pub const OFF: Self = Self { distance: 0.0, count: 1, total: false };

    /// The distance between neighbours.
    pub fn gap(&self) -> f64 {
        if self.total { self.distance / f64::from(self.count.max(2) - 1) } else { self.distance }
    }

    /// Copies are made along this direction.
    pub fn makes_copies(&self) -> bool {
        self.count > 1 && self.distance.abs() > 1e-9
    }
}

/// The most copies a pattern takes (the original counts), as the pattern commands allow.
pub const PATTERN_MAX_COUNT: u32 = 500;

/// A typed quantity: a whole number of 2 to [`PATTERN_MAX_COUNT`], the original included.
pub fn pattern_count(v: f64) -> Result<u32, String> {
    if !v.is_finite() || (v - v.round()).abs() > 1e-9 {
        return Err("the quantity must be a whole number".into());
    }
    if v < 2.0 || v > f64::from(PATTERN_MAX_COUNT) {
        return Err(format!("the quantity must be 2 to {PATTERN_MAX_COUNT}"));
    }
    Ok(v as u32)
}

/// A typed quantity for one direction of a linear pattern: a whole number of 1 to [`PATTERN_MAX_COUNT`].
pub fn pattern_dir_count(v: f64) -> Result<u32, String> {
    if !v.is_finite() || (v - v.round()).abs() > 1e-9 {
        return Err("the quantity must be a whole number".into());
    }
    if v < 1.0 || v > f64::from(PATTERN_MAX_COUNT) {
        return Err(format!("the quantity must be 1 to {PATTERN_MAX_COUNT}"));
    }
    Ok(v as u32)
}

/// A gizmo handle: an axis arrow (move) or a quarter ring (rotate), for axis 0 = X, 1 = Y, 2 = Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Arrow(usize),
    Ring(usize),
    /// Moves within the plane normal to this axis (the reference's small square tabs).
    Plane(usize),
}

#[derive(Clone, Debug)]
pub struct MoveTool {
    /// The live offset while dragging a plane tab (world space).
    pub planar: DVec3,
    /// `planar` when the current drag started (a new drag on the same tab carries on from it).
    pub planar_start: DVec3,
    /// The center is being dragged over the model to put the gizmo somewhere else (no step), as observed.
    pub relocating: bool,
    /// The center sits on a snap point (a face's center): drawn purple.
    pub snapped: bool,
    /// The "Copy" pill: apply to copies, keep the originals.
    pub copy: bool,
    /// The Link badge turned off: copies keep their own geometry (an "Unlinked Copy" step).
    pub unlinked: bool,
    /// Copy was pressed after a drag (which stays): the pills stay along the handle, at 0.
    pub kept: bool,
    /// Bodies; empty when moving the selected sketch curves or faces.
    pub items: Vec<ItemId>,
    /// Picked faces of one body, moved on their own (the rest of the body follows); empty otherwise.
    pub faces: Option<(ItemId, Vec<u32>)>,
    /// Picked faces of other bodies, moved with them in the same step (#202).
    pub more: Vec<(ItemId, Vec<u32>)>,
    /// One picked straight edge, moved on its own (the faces beside it tilt).
    pub edge: Option<(ItemId, u32)>,
    /// One picked sketch point: it moves in its sketch's plane and the elements that meet there follow.
    pub point: Option<Box<PointMove>>,
    pub frame: GizmoFrame,
    pub pivot: DVec3,
    /// The handle being dragged: where the drag started and the value then.
    pub dragging: Option<(Handle, egui::Pos2, f64)>,
    /// The live amount on the active handle (mm or degrees).
    pub value: f64,
    pub handle: Handle,
    /// Align's gizmo: once a target is picked, the aligned piece slides and turns on it in the Align step itself
    /// (its arrows re-run that step), as observed; the column, Flip badge and Done/Cancel stay Align's.
    pub align: Option<Box<AlignLive>>,
}

/// An applied Align being adjusted with the gizmo: what it lines up and what the earlier drags added.
#[derive(Clone, Debug)]
pub struct AlignLive {
    pub items: Vec<ItemId>,
    pub from: (ItemId, u32),
    pub to: serde_json::Value,
    pub flip: bool,
    pub edge: bool,
    /// The point of `from` that meets the target, when it isn't its middle.
    pub from_at: Option<DVec3>,
    /// World mm and degrees (about the target's normal or edge) from the drags before the current one.
    pub slide: DVec3,
    pub turn: f64,
}

impl AlignLive {
    /// The `align` request with `slide`/`turn` on top of what's kept.
    pub fn request(&self, slide: DVec3, turn: f64) -> serde_json::Value {
        let from = align_from(self.from, self.edge, self.from_at);
        let ids: Vec<u64> = self.items.iter().map(|i| i.0).collect();
        let s = self.slide + slide;
        json!({ "from": from, "to": self.to, "items": ids, "flip": self.flip,
                "slide": [s.x, s.y, s.z], "turn": self.turn + turn })
    }

    /// Back to the Align tool with its target picked (another target click, or the Flip badge, starts from there).
    pub fn tool(&self) -> Tool {
        Tool::Align {
            items: self.items.clone(),
            from: Some(self.from),
            to: Some(self.to.clone()),
            flip: self.flip,
            edge: self.edge,
            chosen: true,
            from_at: self.from_at,
            drag: None,
        }
    }
}

/// The `from` of an `align` request: a face or a straight edge of a body, with the point of it that meets the target
/// when that isn't its middle.
pub(crate) fn align_from((body, index): (ItemId, u32), edge: bool, at: Option<DVec3>) -> serde_json::Value {
    let mut from = if edge { json!({ "body": body.0, "edge": index }) } else { json!({ "body": body.0, "face": index }) };
    if let Some(at) = at {
        from["at"] = json!([at.x, at.y, at.z]);
    }
    from
}

/// A snap point of Align's `from` being dragged: the face or edge it is on, where it was grabbed, and what is under it.
#[derive(Clone, Debug, PartialEq)]
pub struct AlignDrag {
    pub from: (ItemId, u32),
    pub edge: bool,
    pub at: DVec3,
    pub over: Option<AlignDrop>,
}

/// Where a dragged snap point would land: a face or an edge (as the drag's `edge` says) of another body, and the
/// point on it. `snapped`: that point is one of its snap points.
#[derive(Clone, Debug, PartialEq)]
pub struct AlignDrop {
    pub body: ItemId,
    pub index: u32,
    pub at: DVec3,
    pub snapped: bool,
}

pub const AXES: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];

/// A sketch point under Move/Rotate: where it was (in the sketch) and the sketch's elements as they were.
#[derive(Clone, Debug)]
pub struct PointMove {
    pub sketch: ItemId,
    pub at: DVec2,
    pub plane: shapecraft_doc::SketchPlane,
    pub base: Vec<shapecraft_doc::SketchEntity>,
    pub constraints: Vec<shapecraft_doc::Constraint>,
    /// The picked point (a key point, or a rectangle's middle), held where it's taken while the rest of the sketch
    /// follows.
    pub picked: shapecraft_doc::Element,
}

impl PointMove {
    /// The `set_entity` edits that put every element's point at `at` onto `at + by` (world offset, flattened onto the
    /// sketch).
    pub fn edits(&self, by: DVec3) -> Vec<serde_json::Value> {
        let local = DVec2::new(by.dot(self.plane.x), by.dot(self.plane.y));
        let to = self.at + local;
        let size = self.base.iter().flat_map(shapecraft_doc::constraints::points).fold(1.0f64, |m, q| m.max(q.length()));
        let mut moved = self.base.clone();
        if let shapecraft_doc::Element::Center { lines } = self.picked {
            // A rectangle's middle: its four lines go along.
            let by = to - self.at;
            for k in lines {
                if let Some(shapecraft_doc::SketchEntity::Line { a, b }) = moved.get_mut(k as usize) {
                    *a += by;
                    *b += by;
                }
            }
        } else {
            for e in &mut moved {
                let pts = shapecraft_doc::constraints::points(e);
                let Some(i) = pts.iter().position(|q| q.distance(self.at) < 1e-7 * size) else { continue };
                if let Some(m) = shapecraft_doc::constraints::with_point(e, i, to) {
                    *e = m;
                }
            }
        }
        // The point stays where it's put and the constraints bring the rest along (a rectangle's far corner follows
        // its side).
        if !self.constraints.is_empty() {
            use shapecraft_doc::constraints::{Constraint, Element, hosts, solve};
            let pin = Constraint::Coincident {
                a: self.picked,
                b: Element::Origin { u: (to.x * 1e6).round() as i64, v: (to.y * 1e6).round() as i64 },
            };
            // Circles that ends are held on stay as they are, one dragged by its center keeps its size, and a point
            // that can't reach the pointer goes as near as they let it.
            let mut hosts = hosts(&self.constraints);
            let mut around_hosts = || {
                if hosts.is_empty() {
                    return None;
                }
                let mut cs = self.constraints.clone();
                if let Element::Point { entity, .. } = self.picked
                    && hosts.remove(&entity)
                    && let Some(shapecraft_doc::SketchEntity::Circle { radius, .. }) = self.base.get(entity as usize)
                {
                    cs.push(Constraint::Radius { a: Element::Curve { entity }, value: *radius, spot: None });
                }
                cs.push(pin.clone());
                solve(&moved, &cs, &hosts).or_else(|| solve(&moved, &cs[..cs.len() - 1], &hosts))
            };
            let freely = || solve(&moved, &[&self.constraints[..], std::slice::from_ref(&pin)].concat(), &Default::default());
            if let Some(solved) = around_hosts().or_else(freely) {
                moved = solved;
            }
        }
        moved.iter().zip(&self.base).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (m, _))| serde_json::json!([k, m])).collect()
    }
}

/// The directions a gizmo's handles follow: the world axes, or a sketch's u, v and normal (then only the two
/// in-plane arrows and the ring around the normal show).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoFrame {
    pub axes: [DVec3; 3],
    pub planar: bool,
    /// Turning rings shown (not for an edge, which only moves).
    pub turns: bool,
    /// Which way each arrow points (+1 or −1), kept from before a live turn so the arrows go round with it; `None`:
    /// toward the viewer.
    pub flips: Option<[f64; 3]>,
    /// Along one line only (an Align on edges): the arrow along `axes[0]` and the turn about it.
    pub line: bool,
}

impl GizmoFrame {
    pub const WORLD: GizmoFrame = GizmoFrame { axes: AXES, planar: false, turns: true, flips: None, line: false };

    /// Sketch curves get the whole gizmo on the sketch's axes: the normal arrow and the turns about the in-plane axes
    /// carry them off the plane.
    pub fn sketch(plane: &shapecraft_doc::SketchPlane) -> Self {
        Self { axes: [plane.x, plane.y, plane.normal()], planar: false, turns: true, flips: None, line: false }
    }

    pub fn has(&self, h: Handle) -> bool {
        if self.line {
            return matches!(h, Handle::Arrow(0) | Handle::Ring(0));
        }
        match h {
            Handle::Arrow(a) => !self.planar || a < 2,
            Handle::Ring(a) => self.turns && (!self.planar || a == 2),
            Handle::Plane(a) => !self.planar || a == 2,
        }
    }
}

/// The selected curves of one sketch: the sketch's frame and their middle, in world space.
fn selected_curves_center(s: &Session) -> Option<(GizmoFrame, DVec3, f64)> {
    if s.selection.iter().any(|p| p.body().is_some()) {
        return None;
    }
    let mut sketch = None;
    let (mut min, mut max) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    for p in &s.selection {
        let (sk, ents) = match *p {
            Pick::SketchEntity { sketch: sk, entity } => (sk, vec![entity]),
            Pick::Region { sketch: sk, region } => (sk, s.doc.sketch(sk)?.region_entities(region)),
            _ => continue,
        };
        if sketch.is_some_and(|x| x != sk) {
            continue;
        }
        sketch = Some(sk);
        for entity in ents {
            for q in s.doc.sketch(sk)?.entities.get(entity as usize)?.outline() {
                min = min.min(q);
                max = max.max(q);
            }
        }
    }
    if !min.is_finite() {
        return None;
    }
    let sk = s.doc.sketch(sketch?)?;
    Some((GizmoFrame::sketch(&sk.plane), sk.plane.to_world((min + max) / 2.0), (max - min).length()))
}

#[derive(Clone, Debug)]
pub struct ShellTool {
    pub body: ItemId,
    pub faces: Vec<u32>,
    pub thickness: f64,
    pub anchor: DVec3,
    /// Into the part: the arrow points the way the wall grows.
    pub dir: DVec3,
    pub dragging: Option<(egui::Pos2, f64)>,
    /// Corner Type: Round (walls stay one thickness around inside corners) or Sharp (the default).
    pub round: bool,
    /// A History step opened on the canvas (see ExtrudeTool::step).
    pub step: Option<(usize, usize)>,
}

impl ShellTool {
    /// The command that makes it at `thickness`.
    pub fn request(&self, thickness: f64) -> (&'static str, serde_json::Value) {
        let corners = if self.round { "round" } else { "sharp" };
        ("shell", serde_json::json!({ "body": self.body.0, "faces": self.faces, "thickness": thickness, "corners": corners }))
    }
}

#[derive(Clone, Debug)]
pub struct RevolveTool {
    /// A sketch region or a flat face.
    pub profile: Pick,
    /// What it spins around; nothing until a line, edge, round face or axis is clicked.
    pub axis: Option<AxisPick>,
    pub angle: f64,
    /// The Result badge's choice: "auto", "new", "union", "subtract" or "intersect".
    pub result: &'static str,
    /// Dragging the handle around the axis: the pointer's angle and how far it has been pulled, in degrees.
    pub dragging: Option<(f64, f64)>,
    /// How far it rises along the axis while it turns (mm): non-zero makes a helix (coil, spring, thread).
    pub height: f64,
    /// Dragging the height arrow on the axis: where it started and the height then.
    pub lifting: Option<(egui::Pos2, f64)>,
    /// What typing sets: the height once Tab moved on to it or its arrow was pulled, else the angle.
    pub height_typed: bool,
}

/// An axis chosen by clicking: a line of the profile's sketch, a body's straight/round edge or round face, or a world axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisPick {
    Line(u32),
    Topo(Pick),
    /// A world axis, by its place in [`AXES`].
    World(usize),
}

impl AxisPick {
    /// What a click on `p` gives as an axis, if anything (sketch lines only from `sketch`).
    pub fn from_click(s: &Session, p: Pick, sketch: Option<ItemId>) -> Option<Self> {
        match p {
            Pick::SketchEntity { sketch: sk, entity }
                if Some(sk) == sketch
                    && matches!(s.doc.sketch(sk)?.entities.get(entity as usize), Some(shapecraft_doc::SketchEntity::Line { .. })) =>
            {
                Some(AxisPick::Line(entity))
            }
            Pick::Axis { axis } => s.doc.axis(axis).map(|_| AxisPick::Topo(p)),
            Pick::Edge { body, edge } => {
                let b = s.doc.body(body)?;
                s.kernel.axis_of(&b.shape, shapecraft_kernel::SubShape::Edge(edge)).ok().flatten().map(|_| AxisPick::Topo(p))
            }
            Pick::Face { body, face } => {
                let b = s.doc.body(body)?;
                // Round faces only: a flat face's normal is rarely what's meant.
                if s.kernel.face_plane(&b.shape, face).ok().flatten().is_some() {
                    return None;
                }
                s.kernel.axis_of(&b.shape, shapecraft_kernel::SubShape::Face(face)).ok().flatten().map(|_| AxisPick::Topo(p))
            }
            _ => None,
        }
    }

    fn json(&self) -> serde_json::Value {
        match *self {
            AxisPick::Line(l) => json!({ "line": l }),
            AxisPick::Topo(Pick::Edge { body, edge }) => json!({ "body": body.0, "edge": edge }),
            AxisPick::Topo(Pick::Face { body, face }) => json!({ "body": body.0, "face": face }),
            AxisPick::Topo(Pick::Axis { axis }) => json!({ "axis": axis.0 }),
            AxisPick::Topo(_) => serde_json::Value::Null,
            AxisPick::World(i) => json!({ "origin": [0, 0, 0], "dir": AXES[i].to_array() }),
        }
    }
}

/// A picked straight sketch line in world space: a point on it and the way it runs.
pub(crate) fn sketch_line(s: &Session, p: Pick) -> Option<(DVec3, DVec3)> {
    let Pick::SketchEntity { sketch, entity } = p else { return None };
    let sk = s.doc.sketch(sketch)?;
    let shapecraft_doc::SketchEntity::Line { a, b } = sk.entities.get(entity as usize)? else { return None };
    let (a, b) = (sk.plane.to_world(*a), sk.plane.to_world(*b));
    Some((a, (b - a).try_normalize()?))
}

/// Circular pattern: bodies (or the selected sketch curves), the axis, how many in all, over what angle.
#[derive(Clone, Debug)]
pub struct CircularPatternTool {
    pub items: Vec<ItemId>,
    /// Picked faces of one body repeated on their own (then `items` is empty).
    pub faces: Option<(ItemId, Vec<u32>)>,
    /// What it goes around: the line a turning arrow was pulled about, or a clicked edge, axis or sketch circle.
    pub about: Option<CircularAxis>,
    /// The turning arrows' directions, and the dot they stand around (dragged elsewhere before the pull).
    pub frame: GizmoFrame,
    pub pivot: DVec3,
    /// The middle of what is repeated.
    pub center: DVec3,
    /// Once there's an axis: its direction, and where the handle stands at 0° (a unit vector square to it).
    pub turn: Option<(DVec3, DVec3)>,
    /// The handle being pulled: the pointer's last angle around the axis (degrees), and the pull so far.
    pub dragging: Option<(f64, f64)>,
    /// The dot is being dragged; it sits on a snap point.
    pub relocating: bool,
    pub snapped: bool,
    /// The card's Center is being picked: a click on a face's snap point moves the dot.
    pub picking_center: bool,
    pub count: u32,
    pub angle: f64,
    /// Uniform: the copies keep facing the same way (the ≡ menu's Orientation), else they turn with the circle.
    pub uniform: bool,
    /// Definition "Spacing": the angle is between neighbours, not the whole spread (Total).
    pub spacing: bool,
    /// The Result badge's choice for bodies: "new", "union", "subtract" or "intersect".
    pub result: &'static str,
    /// The value box is on Quantity (Tab), not on the angle.
    pub count_field: bool,
    /// The bodies a click just let go of to take a face in their place: a double-click reads them.
    pub let_go: Vec<ItemId>,
    /// The History step it has open on the canvas, and the undo depth when it opened.
    pub step: Option<(usize, usize)>,
}

/// The middle of the bounding boxes of `faces` of `body`.
pub(super) fn faces_center(s: &Session, body: ItemId, faces: &[u32]) -> Option<DVec3> {
    let b = s.doc.body(body)?;
    let (mut min, mut max) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for f in faces {
        let bb = s.kernel.face(&b.shape, *f).and_then(|face| s.kernel.bounds(&face)).ok()?;
        min = min.min(bb.min);
        max = max.max(bb.max);
    }
    Some((min + max) / 2.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CircularAxis {
    Topo(Pick),
    /// A point and direction in world space.
    Free(DVec3, DVec3),
}

impl CircularPatternTool {
    /// Sketch curves are repeated: neither bodies nor faces are picked.
    pub fn on_curves(&self) -> bool {
        self.items.is_empty() && self.faces.is_none()
    }

    pub fn from_selection(s: &Session) -> Option<Self> {
        let faces = Self::picked_faces(s);
        let (items, frame, center) = if let Some((body, list)) = &faces {
            (Vec::new(), GizmoFrame::WORLD, faces_center(s, *body, list)?)
        } else {
            match selected_items_bounds(s) {
                Some((items, min, max)) => (items, GizmoFrame::WORLD, (min + max) / 2.0),
                None => {
                    let (frame, center, _) = selected_curves_center(s)?;
                    (Vec::new(), frame, center)
                }
            }
        };
        Some(Self {
            items,
            faces,
            about: None,
            frame,
            pivot: center,
            center,
            turn: None,
            dragging: None,
            relocating: false,
            snapped: false,
            picking_center: false,
            count: 3,
            angle: 0.0,
            uniform: false,
            spacing: false,
            result: "new",
            count_field: false,
            let_go: Vec::new(),
            step: None,
        })
    }

    /// The selection when it is only faces, all of one body.
    fn picked_faces(s: &Session) -> Option<(ItemId, Vec<u32>)> {
        let mut body = None;
        let mut faces = Vec::new();
        for p in &s.selection {
            let Pick::Face { body: b, face } = *p else { return None };
            if body.is_some_and(|x| x != b) {
                return None;
            }
            body = Some(b);
            if !faces.contains(&face) {
                faces.push(face);
            }
        }
        Some((body?, faces))
    }

    /// Goes around `axis` (through the dot); the handle stands along `arm` at 0°.
    pub fn set_axis(&mut self, axis: DVec3, arm: DVec3) {
        let d = axis.normalize_or(DVec3::Z);
        self.about = Some(CircularAxis::Free(self.pivot, d));
        self.turn = Some((d, (arm - d * arm.dot(d)).try_normalize().unwrap_or_else(|| d.any_orthonormal_vector())));
    }

    /// Moves the dot to `at` and goes on turning about the same direction. Nothing without an axis.
    pub fn set_center(&mut self, at: DVec3) -> bool {
        let Some((d, _)) = self.turn else { return false };
        self.pivot = at;
        self.snapped = false;
        self.set_axis(d, self.center - self.pivot);
        true
    }

    /// Goes around a clicked edge, axis or sketch circle: the dot moves onto it, and the copies fill the circle
    /// when nothing was pulled or typed yet.
    pub fn set_about(&mut self, s: &Session, about: CircularAxis) -> bool {
        let line = match about {
            CircularAxis::Free(o, d) => Some((o, d)),
            CircularAxis::Topo(Pick::Axis { axis }) => s.doc.axis(axis).map(|a| (a.origin, a.dir)),
            CircularAxis::Topo(p) => {
                let sub = match p {
                    Pick::Edge { edge, .. } => shapecraft_kernel::SubShape::Edge(edge),
                    Pick::Face { face, .. } => shapecraft_kernel::SubShape::Face(face),
                    _ => return false,
                };
                let b = p.body().and_then(|b| s.doc.body(b));
                b.and_then(|b| s.kernel.axis_of(&b.shape, sub).ok().flatten()).map(|a| (a.origin, a.dir))
            }
        };
        let Some((o, d)) = line else { return false };
        let d = d.normalize_or(DVec3::Z);
        // A circle's own center stays; along a straight edge or an axis the dot goes level with the items.
        self.pivot = if matches!(about, CircularAxis::Free(..)) { o } else { o + d * (self.center - o).dot(d) };
        self.set_axis(d, self.center - self.pivot);
        self.about = Some(about);
        if self.angle.abs() < 1e-9 {
            self.angle = if self.spacing { 60.0 } else { 360.0 };
            if self.count == 3 {
                self.count = 6;
            }
        }
        true
    }

    /// Where the handle points at `angle` degrees, from the dot.
    pub fn arm_at(&self, angle: f64) -> Option<DVec3> {
        let (d, arm) = self.turn?;
        Some(glam::DQuat::from_axis_angle(d, angle.to_radians()) * arm)
    }

    /// The items' middle seen along the axis, from the dot (nothing when it lies on the axis).
    pub fn reach(&self) -> Option<DVec3> {
        let (d, _) = self.turn?;
        let v = self.center - self.pivot;
        let v = v - d * v.dot(d);
        (v.length() > 1e-6).then_some(v)
    }

    /// Ready to make: it has an axis and an angle.
    pub fn ready(&self) -> bool {
        self.about.is_some() && self.total_angle(self.angle).abs() > 1e-6
    }

    /// What a click on `p` gives as the axis: a straight or round edge or a round face, or, for sketch curves,
    /// the center of a circle or arc (around the sketch's normal).
    pub fn axis_from_click(s: &Session, p: Pick) -> Option<CircularAxis> {
        if let Pick::SketchEntity { sketch, entity } = p {
            let sk = s.doc.sketch(sketch)?;
            let center = match *sk.entities.get(entity as usize)? {
                shapecraft_doc::SketchEntity::Circle { center, .. } | shapecraft_doc::SketchEntity::Polygon { center, .. } => center,
                shapecraft_doc::SketchEntity::Arc { a, mid, b } => shapecraft_doc::circle_through(a, mid, b)?.0,
                _ => return None,
            };
            return Some(CircularAxis::Free(sk.plane.to_world(center), sk.plane.normal()));
        }
        match AxisPick::from_click(s, p, None)? {
            AxisPick::Topo(p) => Some(CircularAxis::Topo(p)),
            AxisPick::Line(_) | AxisPick::World(_) => None,
        }
    }

    /// The whole spread for a typed angle: as is for Total; for Spacing, the step times the gaps (a step that goes
    /// exactly round the circle is a full circle, its copies spread evenly), at most a turn.
    pub fn total_angle(&self, angle: f64) -> f64 {
        if self.spacing { spacing_total(angle, self.count) } else { angle }
    }

    pub fn request(&self, angle: f64) -> Option<(&'static str, serde_json::Value)> {
        if self.total_angle(angle).abs() < 1e-6 {
            return None;
        }
        let mut v = match self.about? {
            CircularAxis::Topo(p) => json!({ "about": AxisPick::Topo(p).json() }),
            CircularAxis::Free(o, d) => json!({ "origin": [o.x, o.y, o.z], "axis": [d.x, d.y, d.z] }),
        };
        v["count"] = json!(self.count);
        v["angle"] = json!(self.total_angle(angle));
        if self.uniform && (!self.items.is_empty() || self.faces.is_some()) {
            v["orientation"] = json!("uniform");
        }
        if self.spacing {
            v["spacing"] = json!(true);
        }
        if let Some((body, faces)) = &self.faces {
            v["body"] = json!(body.0);
            v["faces"] = json!(faces);
        } else {
            if !self.items.is_empty() && self.result != "new" {
                v["result"] = json!(self.result);
            }
            with_items(&mut v, &self.items);
        }
        Some(("pattern_circular", v))
    }
}

/// A circular pattern's whole spread for a Spacing angle: the step times the gaps (a step that goes exactly round the
/// circle is a full circle, its copies spread evenly), at most a turn.
pub fn spacing_total(step: f64, count: u32) -> f64 {
    let n = f64::from(count.max(2));
    if ((step * n).abs() - 360.0).abs() < 1e-6 { 360f64.copysign(step) } else { (step * (n - 1.0)).clamp(-360.0, 360.0) }
}

/// The Spacing angle a whole spread makes: a full circle shared by all the copies, a part of one by the gaps.
pub fn spacing_step(total: f64, count: u32) -> f64 {
    let n = f64::from(count.max(2));
    if (total.abs() - 360.0).abs() < 1e-6 { total / n } else { total / (n - 1.0) }
}

/// Rotate Around Axis: the bodies, faces and edges that turn, the edge, round face or axis they turn around, and the
/// angle.
#[derive(Clone, Debug)]
pub struct RotateAxisTool {
    /// What turns, in the order picked: bodies, planes, faces and edges, each with where its cube badge sits.
    pub picks: Vec<(Pick, DVec3)>,
    pub about: Option<AxisPick>,
    pub angle: f64,
    /// The items' middle: the handle sits there, as observed (340).
    pub center: DVec3,
    /// The picked axis in world space (a point on it and its direction).
    pub axis: Option<(DVec3, DVec3)>,
    /// While pulling: the pointer's angle around the axis and how far it has been pulled, in degrees.
    pub dragging: Option<(f64, f64)>,
    pub copy: bool,
    /// The Link badge turned off: an Unlinked Copy step.
    pub unlinked: bool,
    /// Sketch curves turning in their plane around a sketch point (Rotate Sketch Around Axis), not bodies.
    pub curves: bool,
    /// Where the target badge on the axis sits: the click on it, or the origin for a world axis.
    pub axis_at: Option<DVec3>,
    /// The History step it has open and the undo depth then.
    pub step: Option<(usize, usize)>,
    /// Clicks go to To Rotate only (the card's To Rotate row is being picked).
    pub picking_turned: bool,
    /// The field of the opened step being edited: clicks pick for it, on the model from before the step.
    pub editing: Option<TurnField>,
}

/// A field of a Rotate Around Axis step that is picked on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnField {
    /// To Rotate: what turns.
    Turned,
    Axis,
}

/// The box a body, plane, face or edge takes up; None for anything else, or what can't be measured.
fn pick_bounds(s: &Session, p: Pick) -> Option<(DVec3, DVec3)> {
    let grow = |(min, max): (DVec3, DVec3), q: DVec3| (min.min(q), max.max(q));
    let empty = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    let bb = match p {
        Pick::Body { body } => {
            let bb = s.doc.body(body).and_then(|b| shapecraft_engine::cmd::body_box(s, b).ok())?;
            (bb.min, bb.max)
        }
        Pick::Plane { plane } => {
            let p = s.doc.plane(plane)?;
            [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
                .into_iter()
                .map(|(u, v)| p.plane.origin + p.plane.x * (u * p.size) + p.plane.y * (v * p.size))
                .fold(empty, grow)
        }
        Pick::Face { body, face } => {
            let b = s.doc.body(body)?;
            let bb = s.kernel.face(&b.shape, face).and_then(|f| s.kernel.bounds(&f)).ok()?;
            (bb.min, bb.max)
        }
        Pick::Edge { body, edge } => {
            let m = &s.doc.body(body)?.mesh;
            let k = m.edge_ids.iter().position(|e| *e == edge)?;
            m.edges.get(k)?.iter().map(|q| DVec3::from_array(q.map(f64::from))).fold(empty, grow)
        }
        _ => return None,
    };
    bb.0.is_finite().then_some(bb)
}

/// Where a pick's badge goes when it wasn't clicked: the middle of a body's top (clear of a handle at its middle), the
/// middle of anything else. Where a body or face has nothing there, the nearest point it does have, a body's on what
/// faces up.
pub(crate) fn badge_spot(s: &Session, p: Pick) -> Option<DVec3> {
    let (min, max) = pick_bounds(s, p)?;
    let middle = (min + max) / 2.0;
    let (body, face, aim) = match p {
        Pick::Body { body } => (body, None, middle.with_z(max.z)),
        Pick::Face { body, face } => (body, Some(face), middle),
        _ => return Some(middle),
    };
    let m = &s.doc.body(body)?.mesh;
    let corner = |i: u32| m.positions.get(i as usize).map(|q| DVec3::from_array(q.map(f64::from)));
    let mut nearest = (f64::INFINITY, aim);
    for (&[i, j, k], f) in m.indices.as_chunks::<3>().0.iter().zip(&m.triangle_faces) {
        if face.is_some_and(|face| face != *f) {
            continue;
        }
        let (Some(a), Some(b), Some(c)) = (corner(i), corner(j), corner(k)) else { continue };
        if face.is_none() && (b - a).cross(c - a).normalize_or_zero().z < 0.1 {
            continue;
        }
        let q = shapecraft_engine::cmd::closest_on_triangle(aim, a, b, c);
        let d = q.distance_squared(aim);
        if d < nearest.0 {
            nearest = (d, q);
        }
    }
    Some(nearest.1)
}

/// The bodies, planes, faces and edges picked, each with where its cube badge goes.
fn selected_picks(s: &Session) -> Vec<(Pick, DVec3)> {
    let mut picks: Vec<(Pick, DVec3)> = Vec::new();
    for &p in &s.selection {
        if picks.iter().any(|(q, _)| *q == p) {
            continue;
        }
        if let Some(at) = badge_spot(s, p) {
            picks.push((p, at));
        }
    }
    picks
}

/// What an axis is called on the Rotate Around Axis card: an edge, a round face, a sketch line, or a world or
/// construction axis.
pub fn axis_noun(about: &AxisPick) -> &'static str {
    match about {
        AxisPick::Topo(Pick::Edge { .. }) => "edge",
        AxisPick::Topo(Pick::Face { .. }) => "face",
        AxisPick::Line(_) | AxisPick::Topo(Pick::SketchEntity { .. }) => "line",
        AxisPick::Topo(_) | AxisPick::World(_) => "axis",
    }
}

impl RotateAxisTool {
    /// Bodies to turn, nothing picked yet: the first click picks a body or the axis, the next one the other.
    pub fn waiting() -> Self {
        Self {
            picks: Vec::new(),
            about: None,
            angle: 0.0,
            center: DVec3::ZERO,
            axis: None,
            dragging: None,
            copy: false,
            unlinked: false,
            curves: false,
            axis_at: None,
            step: None,
            picking_turned: false,
            editing: None,
        }
    }

    /// Whether `field`'s badges may show: always on the running tool, on an opened step only while it is edited.
    pub fn shows_badges(&self, field: TurnField) -> bool {
        self.step.is_none() || self.editing == Some(field)
    }

    /// The angle starts over, except on an opened step, which keeps its own.
    fn unturn(&mut self) {
        if self.step.is_none() {
            self.angle = 0.0;
        }
    }

    /// The whole bodies and planes that turn.
    pub fn items(&self) -> Vec<ItemId> {
        self.picks
            .iter()
            .filter_map(|(p, _)| match *p {
                Pick::Body { body } => Some(body),
                Pick::Plane { plane } => Some(plane),
                _ => None,
            })
            .collect()
    }

    /// The faces that turn, by body, the bodies in the order first picked.
    pub fn faces(&self) -> Vec<(ItemId, Vec<u32>)> {
        let mut out: Vec<(ItemId, Vec<u32>)> = Vec::new();
        for (p, _) in &self.picks {
            if let Pick::Face { body, face } = *p {
                match out.iter_mut().find(|(b, _)| *b == body) {
                    Some((_, faces)) => faces.push(face),
                    None => out.push((body, vec![face])),
                }
            }
        }
        out
    }

    /// The edges that turn.
    pub fn edges(&self) -> Vec<(ItemId, u32)> {
        self.picks.iter().filter_map(|(p, _)| if let Pick::Edge { body, edge } = *p { Some((body, edge)) } else { None }).collect()
    }

    pub fn has_picks(&self) -> bool {
        !self.picks.is_empty()
    }

    /// How many faces, edges and bodies (planes with them) turn.
    #[cfg(test)]
    pub fn counts(&self) -> [usize; 3] {
        let mut n = [0; 3];
        for (p, _) in &self.picks {
            match p {
                Pick::Face { .. } => n[0] += 1,
                Pick::Edge { .. } => n[1] += 1,
                _ => n[2] += 1,
            }
        }
        n
    }

    /// A pick leaves what turns if it was in, or joins it with its badge at `at`.
    pub fn toggle(&mut self, s: &Session, p: Pick, at: DVec3) {
        match self.picks.iter().position(|(q, _)| *q == p) {
            Some(k) => {
                self.picks.remove(k);
            }
            None => self.picks.push((p, at)),
        }
        self.measure(s);
    }

    /// A body joins whole (or leaves, if it was in whole), and every face and edge of it leaves.
    pub fn take_body(&mut self, s: &Session, body: ItemId, at: DVec3) {
        let whole = Pick::Body { body };
        let was_in = self.picks.iter().any(|(q, _)| *q == whole);
        self.picks.retain(|(q, _)| q.body() != Some(body));
        if !was_in {
            self.picks.push((whole, at));
        }
        self.measure(s);
    }

    /// The box everything that turns takes up.
    fn bounds(&self, s: &Session) -> Option<(DVec3, DVec3)> {
        self.picks.iter().filter_map(|(p, _)| pick_bounds(s, *p)).reduce(|(a0, a1), (b0, b1)| (a0.min(b0), a1.max(b1)))
    }

    /// The handle goes to the middle of what turns, unturned.
    pub fn measure(&mut self, s: &Session) {
        if let Some((min, max)) = self.bounds(s) {
            self.center = (min + max) / 2.0;
        }
        self.unturn();
        self.dragging = None;
        self.arm_off_axis(s);
    }

    /// What turns, as picks for the selection.
    pub fn selection(&self) -> Vec<Pick> {
        self.picks.iter().map(|(p, _)| *p).collect()
    }

    /// Takes the picked bodies, planes, faces and edges as what turns. False when none is picked.
    pub fn take_selection(&mut self, s: &Session) -> bool {
        let picks = selected_picks(s);
        if picks.is_empty() {
            return false;
        }
        self.picks = picks;
        self.measure(s);
        true
    }

    /// The cube badge clicked: what turns lets go, the axis stays.
    pub fn let_go_bodies(&mut self) {
        self.picks.clear();
        self.unturn();
        self.dragging = None;
    }

    /// The target badge clicked: the axis lets go, what turns stays.
    pub fn let_go_axis(&mut self) {
        self.about = None;
        self.axis = None;
        self.axis_at = None;
        self.unturn();
        self.dragging = None;
    }

    /// Bodies, or faces or edges of them, picked together with one straight or round edge: the bodies turn whole
    /// around that edge straight away (the pick brings Rotate Around Axis up, the edge drawn as the axis).
    pub fn items_and_axis(s: &Session) -> Option<Self> {
        let edges: Vec<Pick> = s.selection.iter().copied().filter(|p| matches!(p, Pick::Edge { .. })).collect();
        let [edge] = edges.as_slice() else { return None };
        let rest: Vec<Pick> = s.selection.iter().copied().filter(|p| !matches!(p, Pick::Edge { .. })).collect();
        if rest.is_empty() || !rest.iter().all(|p| matches!(p, Pick::Body { .. } | Pick::Face { .. })) {
            return None;
        }
        let mut picks: Vec<(Pick, DVec3)> = Vec::new();
        for body in rest.iter().filter_map(Pick::body) {
            let p = Pick::Body { body };
            if !picks.iter().any(|(q, _)| *q == p) {
                picks.push((p, badge_spot(s, p)?));
            }
        }
        let mut t = Self { picks, ..Self::waiting() };
        let (min, max) = t.bounds(s)?;
        t.center = (min + max) / 2.0;
        if !t.set_axis(s, *edge) {
            return None;
        }
        t.axis_at = t.foot();
        Some(t)
    }

    /// Picked bodies, planes, faces and edges, each turning as what it is, or (with none) picked sketch curves,
    /// which then turn in their sketch's plane.
    pub fn from_selection(s: &Session) -> Option<Self> {
        let picks = selected_picks(s);
        let mut t = Self { curves: picks.is_empty(), picks, ..Self::waiting() };
        t.center = match t.bounds(s) {
            Some((min, max)) => (min + max) / 2.0,
            None => selected_curves_center(s)?.1,
        };
        Some(t)
    }

    /// Takes a straight or round edge (or a round face) as the axis. Sketch curves turn in their plane, so for them
    /// the axis is square to the sketch, through a clicked sketch point (a clicked curve joins what turns instead).
    pub fn set_axis(&mut self, s: &Session, p: Pick) -> bool {
        if self.curves {
            let at = match p {
                Pick::SketchPoint { sketch, .. } | Pick::SketchOrigin { sketch } | Pick::SketchCenter { sketch, .. } => {
                    s.doc.sketch(sketch).and_then(|sk| {
                        let q = shapecraft_doc::constraints::point_of(&sk.entities, p.point_element(sk)?)?;
                        Some((sk.plane.to_world(q), sk.plane.normal()))
                    })
                }
                _ => None,
            };
            let Some((o, d)) = at else { return false };
            self.about = Some(AxisPick::Topo(p));
            self.axis = Some((o, d.normalize_or(DVec3::Z)));
            self.angle = 0.0;
            return true;
        }
        if let Pick::Axis { axis } = p {
            let Some(a) = s.doc.axis(axis) else { return false };
            self.take_axis(s, AxisPick::Topo(p), a.origin, a.dir);
            return true;
        }
        if let Some((o, d)) = sketch_line(s, p) {
            self.take_axis(s, AxisPick::Topo(p), o, d);
            return true;
        }
        let sub = match p {
            Pick::Edge { edge, .. } => shapecraft_kernel::SubShape::Edge(edge),
            Pick::Face { face, .. } => shapecraft_kernel::SubShape::Face(face),
            _ => return false,
        };
        let Some(b) = p.body().and_then(|b| s.doc.body(b)) else { return false };
        // A flat face has an axis (its normal) but isn't one to turn around.
        if let Pick::Face { face, .. } = p
            && s.kernel.face_plane(&b.shape, face).ok().flatten().is_some()
        {
            return false;
        }
        let Some(a) = s.kernel.axis_of(&b.shape, sub).ok().flatten() else { return false };
        self.take_axis(s, AxisPick::Topo(p), a.origin, a.dir);
        true
    }

    /// Takes a world axis, by its place in [`AXES`].
    pub fn set_world_axis(&mut self, s: &Session, i: usize) {
        self.take_axis(s, AxisPick::World(i), DVec3::ZERO, AXES[i]);
    }

    /// Takes the line through `origin` along `dir` as the axis, `about` being what it was picked as.
    pub(crate) fn take_axis(&mut self, s: &Session, about: AxisPick, origin: DVec3, dir: DVec3) {
        let d = dir.normalize_or(DVec3::Z);
        self.about = Some(about);
        self.axis = Some((origin, d));
        self.axis_at = Some(origin);
        self.unturn();
        if self.has_picks() {
            self.arm_off_axis(s);
        }
    }

    /// Items whose middle lies on the axis: the handle goes out beside them, or there'd be no arm to swing it on.
    fn arm_off_axis(&mut self, s: &Session) {
        let Some((_, d)) = self.axis else { return };
        if self.foot().is_some_and(|f| f.distance(self.center) < 1e-6) {
            let size = self.bounds(s).map_or(20.0, |(min, max)| min.distance(max));
            self.center += d.any_orthonormal_vector() * (size / 2.0);
        }
    }

    /// The point on the axis nearest the handle (where the dashed radius starts). None until something turns: the
    /// axis alone has no handle, radius or Copy.
    pub fn foot(&self) -> Option<DVec3> {
        if !self.curves && !self.has_picks() {
            return None;
        }
        let (o, d) = self.axis?;
        Some(o + d * (self.center - o).dot(d))
    }

    /// Where the handle is after turning by `angle` degrees.
    pub fn handle_at(&self, angle: f64) -> Option<DVec3> {
        let (_, d) = self.axis?;
        let f = self.foot()?;
        Some(f + glam::DQuat::from_axis_angle(d, angle.to_radians()) * (self.center - f))
    }

    pub fn request(&self, angle: f64) -> Option<(&'static str, serde_json::Value)> {
        if self.curves {
            // Sketch curves: about the axis square to their sketch.
            let (o, d) = self.axis?;
            return Some(("rotate", json!({ "origin": [o.x, o.y, o.z], "axis": [d.x, d.y, d.z], "angle": angle, "copy": self.copy })));
        }
        if !self.has_picks() {
            return None;
        }
        let items: Vec<u64> = self.items().iter().map(|i| i.0).collect();
        let mut v = json!({ "angle": angle, "copy": self.copy, "tool": "axis" });
        if !items.is_empty() {
            v["items"] = json!(items);
        }
        let faces = self.faces();
        if !faces.is_empty() {
            v["faces"] = faces.iter().map(|(b, f)| json!({ "body": b.0, "faces": f })).collect();
        }
        let edges = self.edges();
        if !edges.is_empty() {
            v["edges"] = edges.iter().map(|(b, e)| json!({ "body": b.0, "edge": e })).collect();
        }
        match self.about? {
            // A world axis, or a sketch line as it lies now.
            AxisPick::World(_) | AxisPick::Topo(Pick::SketchEntity { .. }) => {
                let (o, d) = self.axis?;
                v["origin"] = json!(o.to_array());
                v["axis"] = json!(d.to_array());
            }
            about => v["about"] = about.json(),
        }
        if self.copy && self.unlinked && !items.is_empty() {
            v["linked"] = json!(false);
        }
        Some(("rotate", v))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Region { sketch: ItemId, region: u32 },
    Face { body: ItemId, face: u32 },
}

/// How far Extrude's walls lean at most, either way, in degrees (the kernels stop at 85).
pub const DRAFT_MAX: f64 = 84.0;

#[derive(Clone, Debug)]
pub struct ExtrudeTool {
    /// Draft angle in degrees (the walls lean in when positive), set with the handle on the ring.
    pub draft: f64,
    pub drafting: Option<(egui::Pos2, f64)>,
    /// The draft handle was used last, not the arrow: the angle is the value being worked on.
    pub draft_active: bool,
    pub target: Target,
    /// Other selected regions of the target's sketch: they go up with it as one solid.
    pub more: Vec<u32>,
    pub origin: DVec3,
    pub normal: DVec3,
    pub distance: f64,
    pub dragging: Option<(egui::Pos2, f64)>,
    /// The face or region as triangles, and its outline, for the ghost preview.
    pub tris: Vec<[DVec3; 3]>,
    pub outline: Vec<(DVec3, DVec3)>,
    /// The Extrude card's settings (s16-005): Sides ▸ Symmetric, Extent ▸ Through All, Start ▸ Offset, Result.
    pub symmetric: bool,
    /// Sides ▸ Two-Sided (ShapeCraft Extras): how far the other side goes (the opposite way), and its arrow's drag.
    pub two: Option<f64>,
    pub two_dragging: Option<(egui::Pos2, f64)>,
    pub through_all: bool,
    /// How far Through All reaches (to the far side of everything shown), for drawing it; worked out when applied.
    pub through_len: Option<f64>,
    /// A History step opened on the canvas (as observed): its place in History and the undo depth when it opened, so
    /// a pull edits that step and Cancel takes the edits back.
    pub step: Option<(usize, usize)>,
    pub start_offset: Option<f64>,
    pub result: &'static str,
    /// Extent ▸ To Object: the flat face or plane it extrudes up to ({"body","face"} or {"plane"}).
    pub to: Option<serde_json::Value>,
    /// Start ▸ From Plane: the parallel face or plane the profile starts at.
    pub start_plane: Option<serde_json::Value>,
    /// The next click picks the To Object target ("to") or the From Plane one ("start").
    pub picking: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct FilletTool {
    pub body: ItemId,
    pub edges: Vec<u32>,
    pub radius: f64,
    pub anchor: DVec3,
    pub dir: DVec3,
    pub dragging: Option<(egui::Pos2, f64)>,
    /// Bevel instead of round (the tool's Fillet / Chamfer switch).
    pub chamfer: bool,
    /// The pull has chosen a direction, even if it is back at zero.
    pub pulled: bool,
    /// A Two-Distance chamfer (its Type badge): `radius` runs along the first face, this along the other.
    pub two: Option<TwoDistance>,
    /// The first edge's two faces and the way along each from the anchor, for Two-Distance.
    pub sides: Option<([u32; 2], [DVec3; 2])>,
    /// Continuity G2 (curvature-continuous) instead of G1 (tangent).
    pub g2: bool,
    /// Size Type Chord Width: the size is the round's chord, not its radius (the manual's Fillet card).
    pub chordal: bool,
    /// Setback corners instead of rolling-ball ones where three rounds meet.
    pub setback: bool,
    /// The card's Curvature (profile slider): -1 flat, 0 a true round, 1 sharp.
    pub curvature: f64,
    /// Include Tangent Edges: on (the default) the round runs on along edges joined smoothly to the picked ones.
    pub tangent: bool,
    /// The profile slider's knob being dragged: where the drag began and the curvature then.
    pub slider: Option<(egui::Pos2, f64)>,
    /// The picked edges where they were before the step, drawn picked while it's live (as observed).
    pub lines: Vec<Vec<DVec3>>,
    /// A History step opened on the canvas: its place and the undo depth when it opened (see ExtrudeTool::step).
    pub step: Option<(usize, usize)>,
    /// ShapeCraft Extras: a picked side edge of an existing round replaces that round (refused when off).
    pub replace_rounds: bool,
}

/// The second side of a Two-Distance chamfer: each distance has its own arrow lying on its face.
#[derive(Clone, Debug)]
pub struct TwoDistance {
    /// The face the first distance runs along, then the other (the first edge's two faces).
    pub faces: [u32; 2],
    /// Along each face, away from the edge, at the anchor.
    pub dirs: [DVec3; 2],
    pub d2: f64,
    pub dragging: Option<(egui::Pos2, f64)>,
}

impl Tool {
    /// An applied Align on its gizmo (the Move gizmo working the Align step).
    pub fn align_live(&self) -> Option<&AlignLive> {
        match self {
            Tool::Move(t) => t.align.as_deref(),
            _ => None,
        }
    }

    /// Tools that finish on a click on empty canvas themselves, or take empty space as a target (Translate's end
    /// point, Align's world planes): the shared empty-click Done leaves them alone.
    pub fn keeps_own_empty_click(&self) -> bool {
        match self {
            Tool::Mirror(t) => !t.split,
            _ => matches!(
                self,
                Tool::Translate { .. }
                    | Tool::Align { .. }
                    | Tool::Extrude(_)
                    | Tool::Fillet(_)
                    | Tool::Shell(_)
                    | Tool::Move(_)
                    | Tool::OffsetFace(_)
                    | Tool::Scale(_)
                    | Tool::Loft(_)
                    | Tool::Sweep(_)
                    | Tool::Fill(_)
                    | Tool::Primitive(_)
                    | Tool::Thread(_)
            ),
        }
    }

    /// Tools a click on empty canvas cancels while they have nothing to make yet.
    pub fn empty_click_cancels(&self) -> bool {
        match self {
            Tool::Mirror(t) => t.split,
            _ => matches!(
                self,
                Tool::Await { .. }
                    | Tool::Revolve(_)
                    | Tool::RotateAxis(_)
                    | Tool::Pattern(_)
                    | Tool::CircularPattern(_)
                    | Tool::Boolean(_)
                    | Tool::BodyMirror(_)
                    | Tool::Onto(_)
                    | Tool::OffsetPlane(_)
                    | Tool::OffsetEdge(_)
                    | Tool::BodyEdgeOffset(_)
            ),
        }
    }

    /// The History step this tool has open on the canvas, and the undo depth when it opened.
    pub fn opened_step(&self) -> Option<(usize, usize)> {
        match self {
            Tool::Extrude(t) => t.step,
            Tool::Fillet(t) => t.step,
            Tool::Shell(t) => t.step,
            Tool::CircularPattern(t) => t.step,
            Tool::Pattern(t) => t.step,
            Tool::RotateAxis(t) => t.step,
            _ => None,
        }
    }

    /// The History step this tool has open and the parameters a pull changes it with (its distance or draft, a
    /// fillet's size, a shell's thickness, a pattern's settings).
    pub fn step_edit(&self) -> Option<(usize, serde_json::Value)> {
        let (step, _) = self.opened_step()?;
        let params = match self {
            Tool::Extrude(t) => t.step_params(),
            Tool::Fillet(t) => fillet_request(t, t.radius).1,
            Tool::Shell(t) => t.request(t.thickness).1,
            Tool::CircularPattern(t) => t.request(t.angle)?.1,
            Tool::Pattern(t) => t.request(t.active_dir().distance).1,
            Tool::RotateAxis(t) => t.request(t.angle)?.1,
            _ => return None,
        };
        Some((step, params))
    }

    pub fn for_sketch_kind(kind: ToolKind) -> Tool {
        match kind {
            ToolKind::Line => Tool::Line { first: None, last: None },
            ToolKind::Rectangle => Tool::Rectangle { first: None },
            ToolKind::Circle => Tool::Circle { center: None },
            ToolKind::Polygon => Tool::Polygon { center: None },
            ToolKind::Slot => Tool::Slot { middle: false, a: None, b: None, length: None, radius: None },
            ToolKind::Arc => Tool::Arc { a: None, b: None },
            ToolKind::Ellipse => Tool::Ellipse { center: None, major: None },
            ToolKind::Spline => Tool::Spline { points: Vec::new(), control: false },
            _ => Tool::Idle,
        }
    }

    pub fn is_sketch_tool(&self) -> bool {
        matches!(
            self,
            Tool::Line { .. }
                | Tool::Rectangle { .. }
                | Tool::Rect3 { .. }
                | Tool::ByPoints { .. }
                | Tool::Circle { .. }
                | Tool::Polygon { .. }
                | Tool::Slot { .. }
                | Tool::Arc { .. }
                | Tool::Ellipse { .. }
                | Tool::Spline { .. }
        )
    }

    /// The same drawing tool with its unfinished shape dropped (a line's next segment, a rectangle's first
    /// corner, a spline's points…): what Cancel does on a touch screen, keeping the tool armed (#14). Segments a
    /// line chain already made stay. None when nothing is pending.
    pub fn without_pending(&self) -> Option<Tool> {
        Some(match self {
            Tool::Line { first, last } if first.is_some() || last.is_some() => Tool::Line { first: None, last: None },
            Tool::Rectangle { first: Some(_) } => Tool::Rectangle { first: None },
            Tool::Circle { center: Some(_) } => Tool::Circle { center: None },
            Tool::Polygon { center: Some(_) } => Tool::Polygon { center: None },
            Tool::Arc { a, b } if a.is_some() || b.is_some() => Tool::Arc { a: None, b: None },
            Tool::Ellipse { center, major } if center.is_some() || major.is_some() => Tool::Ellipse { center: None, major: None },
            Tool::Slot { middle, a, b, .. } if a.is_some() || b.is_some() => {
                Tool::Slot { middle: *middle, a: None, b: None, length: None, radius: None }
            }
            Tool::Rect3 { a, b } if a.is_some() || b.is_some() => Tool::Rect3 { a: None, b: None },
            Tool::ByPoints { shape, pts } if !pts.is_empty() => Tool::ByPoints { shape: *shape, pts: Vec::new() },
            Tool::Spline { points, control } if !points.is_empty() => Tool::Spline { points: Vec::new(), control: *control },
            _ => return None,
        })
    }

    pub fn takes_numbers(&self) -> bool {
        match self {
            Tool::Primitive(t) => t.at.is_some(),
            Tool::Line { last, .. } => last.is_some(),
            Tool::Rectangle { first } => first.is_some(),
            Tool::Rect3 { b, .. } => b.is_some(),
            Tool::Slot { a, .. } => a.is_some(),
            Tool::Circle { center } | Tool::Polygon { center } => center.is_some(),
            Tool::Ellipse { center, .. } => center.is_some(),
            // An arc's sweep, once its first end is down (#156).
            Tool::Arc { a, .. } => a.is_some(),
            Tool::Spline { .. } | Tool::ByPoints { .. } => false,
            Tool::Extrude(_) | Tool::Fillet(_) | Tool::Shell(_) | Tool::Revolve(_) | Tool::Move(_) | Tool::Pattern(_) => true,
            Tool::RotateAxis(_) | Tool::CircularPattern(_) => true,
            Tool::EdgePlane(t) => t.through,
            Tool::BodyEdgeOffset(_) => true,
            Tool::Midplane | Tool::MidplanePick => false,
            Tool::Boolean(_) => false,
            Tool::OffsetFace(_) | Tool::Scale(_) | Tool::OffsetEdge(_) | Tool::OffsetPlane(_) => true,
            Tool::Thread(_) => true,
            // A typed radius, once there's a corner to round (#125).
            Tool::SketchFillet { corners, .. } => !corners.is_empty(),
            Tool::Mirror(_)
            | Tool::BodyMirror(_)
            | Tool::Loft(_)
            | Tool::Sweep(_)
            | Tool::Fill(_)
            | Tool::Trim { .. }
            | Tool::Extend { .. }
            | Tool::Plane3 { .. }
            | Tool::Axis2 { .. }
            | Tool::PointPlane { .. }
            | Tool::Project
            | Tool::Text { .. }
            | Tool::Align { .. }
            | Tool::Translate { .. }
            | Tool::Onto(_) => false,
            Tool::Idle | Tool::PickPlane { .. } | Tool::Await { .. } => false,
        }
    }

    /// Title and one-line hint for the banner at the top of the viewport (our own words).
    pub fn hint(&self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Tool::Idle => return None,
            Tool::Midplane => ("Plane - Midplane", "The plane halfway between the two. Done keeps it; Cancel takes it back."),
            Tool::MidplanePick => ("Plane - Midplane", "Select two flat faces or planes"),
            // While choosing a plane the banner explains the tool waiting for it (the caller asks that tool).
            Tool::PickPlane { .. } => return None,
            Tool::Line { .. } => {
                ("Line (L)", "Click to place the ends of the line. Return finishes it; Escape takes back the last temporary segment.")
            }
            Tool::Rectangle { .. } => ("Rectangle (R)", "Click one corner, then the opposite one. Type to set the size"),
            Tool::Await { title, hint, .. } => (title, hint),
            Tool::Rect3 { .. } => ("Rectangle (R)", "Click both ends of one side, then pull out the width. Type to set it"),
            Tool::Circle { .. } => ("Circle (C)", "Click the center, then the rim. Type to set the radius"),
            Tool::ByPoints { shape: PointShape::Circle2, .. } => ("2-Point Circle (C)", "Click the two ends of a diameter"),
            Tool::ByPoints { shape: PointShape::Circle3, .. } => ("3-Point Circle (C)", "Click three points on the circle"),
            Tool::ByPoints { shape: PointShape::EllipseBox, .. } => ("Ellipse", "Click two opposite corners of the box it fits in"),
            Tool::Polygon { .. } => ("Polygon (G)", "Click the center, then a corner. Type to set the size"),
            Tool::Slot { middle: false, .. } => {
                ("Slot", "Click the two end centers, then pull out the radius. Type to set the length and the radius")
            }
            Tool::Slot { .. } => {
                ("Slot", "Click the middle, then one end's center, then pull out the radius. Type to set the length and the radius")
            }
            Tool::Extend { .. } => {
                ("Extend", "Click a line or an arc near an end to grow it to the next curve. Return keeps it; Escape takes it all back.")
            }
            Tool::Arc { .. } => {
                ("3-Point Arc (A)", "Click the two ends of the arc, then a third point to shape the curve. Return finishes it.")
            }
            Tool::Ellipse { .. } => {
                ("3-Point Ellipse", "Click the center, then the end of one axis, then pull out the other. Type to set it")
            }
            Tool::Spline { control: true, .. } => {
                ("Control Point Spline (I)", "Click the points of a guiding polyline. Escape or Return ends it")
            }
            Tool::Spline { .. } => (
                "Fit Point Spline (I)",
                "Click the points the curve goes through, adding as many segments as you like. Return finishes it.",
            ),
            Tool::Extrude(t) if t.picking == Some("to") => ("Extrude - To Object", "Select the face, plane or body to extrude to"),
            Tool::Extrude(t) if t.picking.is_some() => ("Extrude - From Plane", "Select the face or plane the extrusion starts from"),
            // These say what to pick at that moment, not how to drag.
            Tool::Extrude(_) => {
                ("Extrude - One-Sided (E)", "Pick a sketch profile or a flat face, then pull it out to the depth you want.")
            }
            // Chamfer picked from the column, else the Fillet an edge predicts.
            Tool::Fillet(t) if t.chamfer => ("Chamfer/Fillet (F)", "Pick edges or faces to cut them back at an angle."),
            Tool::Fillet(_) => ("Chamfer/Fillet (F)", "Pick edges or faces to round them off."),
            Tool::Shell(_) => {
                ("Shell (H)", "Pick the faces to take away and hollow the body out; pull the arrow or type the wall thickness.")
            }
            Tool::Revolve(t) if t.axis.is_none() => {
                ("Revolve (V)", "Pick a profile or a face, and an axis to spin it around into a solid.")
            }
            Tool::Revolve(_) => {
                ("Revolve (V)", "Type an angle (Tab, then a height for a helix), or click a line or edge to spin around it. Return applies")
            }
            Tool::RotateAxis(t) if t.curves && t.about.is_none() => {
                ("Rotate Around Axis", "Click more curves to turn, then a sketch point to turn them around")
            }
            Tool::RotateAxis(t) if !t.curves && !t.has_picks() && t.about.is_none() => {
                ("Rotate Around Axis", "Click bodies, faces or edges to turn, or the axis")
            }
            Tool::RotateAxis(t) if !t.curves && !t.has_picks() => {
                ("Rotate Around Axis", "Click bodies, faces or edges to turn around the axis")
            }
            Tool::RotateAxis(t) if t.about.is_none() => {
                ("Rotate Around Axis", "Click a straight or round edge, a round face or an axis to turn around")
            }
            Tool::RotateAxis(_) => ("Rotate Around Axis", "Drag the handle around the axis, or type an angle"),
            Tool::CircularPattern(t) if t.about.is_none() => (
                "Pattern - Circular",
                "Pull an arrow to repeat around the dot. Drag the dot, or click an edge, to go around something else",
            ),
            Tool::CircularPattern(_) => ("Pattern - Circular", "Type an angle, then Tab (or click Quantity) for how many. Done applies"),
            Tool::Move(t) if t.align.as_ref().is_some_and(|a| a.edge) => {
                ("Align", "Slide it along the edge or turn it with the arrows, or flip it with the badge, then Done")
            }
            Tool::Move(t) if t.align.is_some() => {
                ("Align", "Slide or turn it on the target with the arrows, or flip it with the badge, then Done")
            }
            Tool::Move(_) => ("Move/Rotate (M)", "Pick what to move or turn, then use the gizmo."),
            Tool::Mirror(t) if t.split => ("Split Body", "Select a body and a flat face, plane or sketch line in either order. Double-click to select a whole body."),
            Tool::Mirror(_) => ("Mirror", "Pick what to mirror, then a line, plane or flat face to mirror it across."),
            Tool::BodyMirror(_) => ("Mirror", "Select bodies or faces to mirror, then a plane or a flat face to mirror them across."),
            Tool::OffsetFace(_) => ("Offset Face", "Pick faces to push them in or pull them out."),
            Tool::Thread(_) => ("Thread", "Pick a cylindrical face to add a thread to."),
            Tool::Scale(_) => ("Scale (S)", "Pull a handle or type a factor. Drag the center to scale from somewhere else"),
            Tool::Pattern(t) if t.pulled() => {
                ("Linear Pattern", "Type the spacing, then Tab (or click Quantity) for how many. Done applies")
            }
            Tool::Pattern(_) => ("Linear Pattern", "Pull an arrow to repeat along it. Click Quantity for how many"),
            Tool::Loft(_) => ("Loft", "Pick two or more profiles or faces, in order, to blend a solid through them."),
            Tool::Fill(_) => {
                ("Fill (Beta)", "Pick the profiles and curves around what to fill, then choose how the faces meet at each edge.")
            }
            Tool::Sweep(_) => ("Sweep (W)", "Pick a profile, then the curves or edges to sweep it along."),
            Tool::SketchFillet { chamfer: true, .. } => {
                ("Chamfer", "Drag the arrow to set the distance; click corners to add or take them away.")
            }
            Tool::SketchFillet { .. } => ("Fillet", "Drag the arrow to set the radius; click corners to add or take them away."),
            Tool::Trim { .. } => ("Trim (T)", "Click any piece of a curve between crossings to cut it away."),
            Tool::Project => ("Project (P)", "Click body edges, faces or another sketch's curves to copy them into the sketch"),
            Tool::Text { at: None, .. } => return None,
            Tool::Text { .. } => ("Drag the handles to move or turn the text", ""),
            Tool::OffsetPlane(_) => ("Plane - Offset", "Pick a face or plane to start from, then set how far away."),
            Tool::Plane3 { .. } => ("Plane Through 3 Points", "Click three points on faces"),
            Tool::Axis2 { .. } => ("Axis Through 2 Points", "Click two points on faces or edges"),
            Tool::PointPlane { perp: true, base: None } => ("Plane Perpendicular to Edge", "Select an edge"),
            Tool::PointPlane { perp: true, base: Some(_) } => ("Plane Perpendicular to Edge", "Click the point the plane goes through"),
            Tool::PointPlane { perp: false, base: None } => ("Plane Parallel to Face", "Select a flat face or plane"),
            Tool::PointPlane { perp: false, base: Some(_) } => ("Plane Parallel to Face", "Click the point the plane goes through"),
            Tool::Align { chosen: false, .. } => ("Align", "Select the bodies to align, then press Next"),
            Tool::Align { from: None, .. } => ("Align", "Select a face or an edge to align, then its target"),
            Tool::Align { to: None, edge: true, .. } => ("Align", "Select the edge or world axis to align it with"),
            Tool::Align { to: None, .. } => ("Align", "Select a target face, plane or world plane to align to"),
            Tool::Align { .. } => ("Align", "Flip it with the badge, then Done to slide or turn it along what it's aligned to"),
            Tool::Onto(t) if t.sketch => {
                ("Project as Sketch", "Pick edges or faces to project, then the face or plane to project them onto.")
            }
            Tool::Onto(t) if t.project => ("Project as Edge", "Pick edges or sketches to project, then the face to project them onto."),
            Tool::Onto(_) => ("Replace Face", "Pick a face to change, then the face it should be replaced with."),
            // Outside a sketch the banner keeps asking for edges or faces, arrow and all (s24-008).
            Tool::OffsetEdge(t) if t.region.is_some() || t.face.is_some() => {
                ("Offset Edge (O)", "Select edges or faces to create an offset sketch")
            }
            Tool::OffsetEdge(_) => ("Offset Edge (O)", "Pull the arrow or type a distance. Return applies"),
            Tool::Boolean(t) if t.op == "subtract" => (t.title(), "Select bodies to remove from, then select bodies to subtract"),
            Tool::Boolean(t) if t.op == "intersect" => (t.title(), "Select intersecting bodies to keep what they share"),
            Tool::Boolean(t) => (t.title(), "Pick bodies that overlap to merge them into one."),
            // The same hint, placed or not.
            Tool::Primitive(t) => match t.kind {
                0 => ("Box", "Click a point on an item, or the origin, to put the box there."),
                1 => ("Sphere", "Click a point on an item, or the origin, to put the sphere there."),
                2 => ("Cone", "Click a point on an item, or the origin, to put the cone there."),
                _ => ("Cylinder", "Click a point on an item, or the origin, to put the cylinder there."),
            },
            // 26.200 keeps the pick hint while the arrows show (s24 matrix), as for a face.
            Tool::BodyEdgeOffset(_) => ("Offset Edge (O)", "Select edges or faces to create an offset sketch"),
            Tool::EdgePlane(t) if t.through => {
                ("Plane Through Edge at Angle", "Drag the handle to turn the plane about the edge, or type an angle")
            }
            Tool::EdgePlane(_) => ("Plane on Curve at Point", "Drag the point along the edge"),
            Tool::Translate { from: None, .. } => ("Translate (N)", "Click the point to move from"),
            Tool::Translate { to: None, .. } => ("Translate (N)", "Click the point to move it to"),
            Tool::Translate { .. } => ("Translate (N)", "Click elsewhere to change the end point. Done applies"),
        })
    }
}

impl Workspace {
    /// What the typed text means for a field that wants `want`: a number, an expression, units, the project's
    /// variables. A length without a unit is in the project's unit; lengths come back in mm, angles in degrees.
    pub fn eval_field(&self, text: &str, want: VarKind) -> Result<f64, String> {
        shapecraft_doc::expr::eval_as(text, &self.session.doc.variables, want, self.session.doc.units.scale())
    }

    /// A typed length ("12", "3 cm", "width / 2").
    pub fn eval_typed(&self, text: &str) -> Option<f64> {
        self.eval_field(text, VarKind::Length).ok()
    }

    /// A typed angle in degrees ("45", "90 / 4", "atan(3 / 4)").
    pub fn eval_angle(&self, text: &str) -> Option<f64> {
        self.eval_field(text, VarKind::Angle).ok()
    }

    /// What the open value box takes for the running tool: an angle for turns and arcs, a factor for Scale, else a
    /// length.
    pub fn typed_kind(&self) -> VarKind {
        if let Some(edit) = &self.dim_edit {
            return edit.kind.typed();
        }
        match &self.tool {
            Tool::Scale(_) => VarKind::Number,
            Tool::Pattern(PatternTool { count_field: true, .. }) | Tool::CircularPattern(CircularPatternTool { count_field: true, .. }) => {
                VarKind::Number
            }
            Tool::Arc { .. } | Tool::CircularPattern(_) | Tool::RotateAxis(_) => VarKind::Angle,
            Tool::Revolve(t) if !t.height_typed => VarKind::Angle,
            // (Out of sight, the draft handle takes no numbers.)
            Tool::Extrude(t) if t.draft_active && self.draft_ring().is_some() => VarKind::Angle,
            Tool::EdgePlane(t) if t.through => VarKind::Angle,
            Tool::Move(t) if matches!(t.handle, Handle::Ring(_)) => VarKind::Angle,
            _ => VarKind::Length,
        }
    }

    /// What the open value box's text comes to, or why it doesn't work (a pattern's Quantity must be a whole count).
    pub fn check_typed(&self, text: &str) -> Result<f64, String> {
        let v = self.eval_field(text, self.typed_kind())?;
        match &self.tool {
            _ if !self.pattern_count_field() => Ok(v),
            Tool::Pattern(t) if !t.on_curves() => pattern_dir_count(v).map(f64::from),
            _ => pattern_count(v).map(f64::from),
        }
    }

    /// The open value box is a pattern's Quantity.
    pub fn pattern_count_field(&self) -> bool {
        matches!(
            self.tool,
            Tool::Pattern(PatternTool { count_field: true, .. }) | Tool::CircularPattern(CircularPatternTool { count_field: true, .. })
        )
    }

    /// Return on the value box: false (and the box stays open with the reason) when the text doesn't work.
    pub fn typed_ok(&mut self) -> bool {
        let Some(t) = self.numeric.as_deref().filter(|t| !t.trim().is_empty()) else { return true };
        match self.check_typed(t) {
            Ok(_) => true,
            Err(e) => {
                self.numeric_fresh = false;
                self.numeric_error = Some(e);
                false
            }
        }
    }
}

/// The command a Chamfer/Fillet tool runs for a given size.
pub fn fillet_request(t: &FilletTool, size: f64) -> (&'static str, serde_json::Value) {
    let key = if t.chamfer { "distance" } else { "radius" };
    let mut p = serde_json::Map::new();
    p.insert("body".into(), json!(t.body.0));
    p.insert(key.into(), json!(size));
    if !t.edges.is_empty() {
        p.insert("edges".into(), json!(t.edges));
    }
    // Before the second arrow is pulled, both sides take the first distance.
    if let Some(two) = t.two.as_ref().filter(|_| t.chamfer) {
        p.insert("distance2".into(), json!(if two.d2 > 1e-9 { two.d2 } else { size }));
        p.insert("face".into(), json!(two.faces[0]));
    }
    if t.g2 && !t.chamfer {
        p.insert("continuity".into(), json!("g2"));
    }
    if t.chordal && !t.chamfer {
        p.insert("mode".into(), json!("chordal"));
    }
    if t.setback && !t.chamfer {
        p.insert("corner".into(), json!("setback"));
    }
    if t.curvature.abs() > 1e-9 && !t.chamfer {
        p.insert("curvature".into(), json!(t.curvature));
    }
    if !t.tangent {
        p.insert("tangent_edges".into(), json!(false));
    }
    if t.replace_rounds {
        p.insert("replace_rounds".into(), json!(true));
    }
    (if t.chamfer { "chamfer" } else { "fillet" }, serde_json::Value::Object(p))
}

/// Casts a ray from a point on `face` into the part (against `out`) and returns how far it is to the first face it
/// meets, if that face is parallel to the start (an opposite wall). Uses the display mesh.
fn opposite_face_distance(m: &shapecraft_kernel::Mesh, from: DVec3, out: DVec3, face: u32) -> Option<f64> {
    let d = -out;
    let mut best: Option<(f64, DVec3)> = None;
    for (t, f) in m.triangle_faces.iter().enumerate() {
        if *f == face {
            continue;
        }
        let v = |k: usize| m.indices.get(t * 3 + k).and_then(|i| m.positions.get(*i as usize)).map(|p| v3(*p));
        let (Some(a), Some(b), Some(c)) = (v(0), v(1), v(2)) else { continue };
        // Möller–Trumbore.
        let (e1, e2) = (b - a, c - a);
        let h = d.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-12 {
            continue;
        }
        let sv = from - a;
        let u = sv.dot(h) / det;
        let q = sv.cross(e1);
        let w = d.dot(q) / det;
        let dist = e2.dot(q) / det;
        if u < -1e-9 || w < -1e-9 || u + w > 1.0 + 1e-9 || dist <= 1e-6 {
            continue;
        }
        if best.is_none_or(|(bd, _)| dist < bd) {
            best = Some((dist, e1.cross(e2).normalize_or_zero()));
        }
    }
    let (dist, n) = best?;
    (n.dot(out).abs() > 0.999).then_some(dist)
}

/// The point halfway along a polyline (by length).
fn polyline_middle(pts: Vec<DVec3>) -> Option<DVec3> {
    let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total / 2.0;
    for w in pts.windows(2) {
        let l = w[0].distance(w[1]);
        if l >= left && l > 0.0 {
            return Some(w[0].lerp(w[1], left / l));
        }
        left -= l;
    }
    pts.first().copied()
}

/// Where each line of a text block starts so the whole block is centered on `anchor` and turned by `angle`; lines
/// are 1.4 heights apart and lined up left, centered or right (`align` 0, 1, 2) within the block.
pub(super) fn text_lines(text: &str, size: f64, align: u8, anchor: DVec2, angle: f64, font: Option<&str>) -> Vec<(DVec2, String)> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let bounds = |line: &str| {
        let pts: Vec<DVec2> = shapecraft_doc::text::outlines_in(font, line, DVec2::ZERO, size, 0.0).into_iter().flatten().collect();
        let min = pts.iter().fold(DVec2::splat(f64::INFINITY), |m, p| m.min(*p));
        let max = pts.iter().fold(DVec2::splat(f64::NEG_INFINITY), |m, p| m.max(*p));
        if min.is_finite() && max.is_finite() { (min, max) } else { (DVec2::ZERO, DVec2::new(size * 0.6 * line.len() as f64, size)) }
    };
    let boxes: Vec<(DVec2, DVec2)> = lines.iter().map(|l| bounds(l)).collect();
    let widest = boxes.iter().map(|(a, b)| b.x - a.x).fold(0.0f64, f64::max);
    let pitch = size * 1.4;
    // Unturned layout with the first line's baseline at y 0, then centered on the block's middle.
    let mut placed: Vec<(DVec2, DVec2, DVec2)> = Vec::new();
    for (i, (min, max)) in boxes.iter().enumerate() {
        let w = max.x - min.x;
        let x = match align {
            1 => (widest - w) / 2.0,
            2 => widest - w,
            _ => 0.0,
        } - min.x;
        let origin = DVec2::new(x, -(i as f64) * pitch);
        placed.push((origin, *min + origin, *max + origin));
    }
    let lo = placed.iter().fold(DVec2::splat(f64::INFINITY), |m, p| m.min(p.1));
    let hi = placed.iter().fold(DVec2::splat(f64::NEG_INFINITY), |m, p| m.max(p.2));
    let mid = if lo.is_finite() && hi.is_finite() { (lo + hi) / 2.0 } else { DVec2::ZERO };
    let rot = DVec2::from_angle(angle);
    lines.iter().zip(placed).map(|(l, (o, ..))| (anchor + rot.rotate(o - mid), l.to_string())).collect()
}

/// Thread: one body's cylindrical faces and the thread's settings. It applies live; the card and the size
/// pill change it, Done keeps it.
#[derive(Clone, Debug)]
pub struct ThreadTool {
    pub body: ItemId,
    /// The faces as numbered before the thread (the live step is always redone from there).
    pub faces: Vec<u32>,
    /// The first face as it was: where the size pill and the handles sit.
    pub face: shapecraft_engine::cmd::ThreadFace,
    pub standard: shapecraft_engine::thread::Standard,
    pub size: String,
    /// mm.
    pub pitch: f64,
    pub left: bool,
    /// Extent ▸ Custom Length (`length` from the start end), else the whole face.
    pub custom: bool,
    pub length: f64,
    pub flip: bool,
    /// Print clearance all round, mm (ours: FDM prints need room; 0 is the standard's own fit).
    pub clearance: f64,
    /// The size list under the size pill is open, and how far it's scrolled (rows; negative: not placed yet).
    pub size_menu: bool,
    pub size_scroll: f32,
    /// The typed value is the length (its ↕ was clicked), not the diameter.
    pub typing_length: bool,
    /// Manufacturing ▸ Machining (else 3D Printing): a tolerance class instead of Extra Clearance.
    pub machining: bool,
    /// The machining class picked (`None`: the profile's medium fit).
    pub class: Option<String>,
}

impl ThreadTool {
    /// The picked cylindrical faces of one body; `None` unless every picked face is one.
    pub fn from_selection(s: &Session, standard: shapecraft_engine::thread::Standard, clearance: f64) -> Option<Self> {
        let body = s.selection.iter().find_map(|p| if let Pick::Face { body, .. } = *p { Some(body) } else { None })?;
        let mut faces = Vec::new();
        for p in &s.selection {
            match *p {
                Pick::Face { body: b, face } if b == body => faces.push(face),
                _ => return None,
            }
        }
        if s.doc.body(body)?.is_mesh() {
            return None;
        }
        let first = shapecraft_engine::cmd::thread_face(s, body, faces[0])?;
        if faces.iter().any(|&f| shapecraft_engine::cmd::thread_face(s, body, f).is_none()) {
            return None;
        }
        let size = standard.nearest(first.radius * 2.0);
        Some(ThreadTool {
            body,
            faces,
            face: first,
            standard,
            pitch: size.default_pitch(),
            size: size.name,
            left: false,
            custom: false,
            length: first.hi - first.lo,
            flip: false,
            clearance,
            size_menu: false,
            size_scroll: -1.0,
            typing_length: false,
            machining: false,
            class: None,
        })
    }

    pub fn params(&self) -> serde_json::Value {
        let mut p = json!({
            "body": self.body.0,
            "faces": self.faces,
            "standard": self.standard.key(),
            "size": self.size,
            "pitch": self.pitch,
            "hand": if self.left { "left" } else { "right" },
            "extent": if self.custom { "custom" } else { "full" },
            "clearance": if self.machining { 0.0 } else { self.clearance },
            "manufacturing": if self.machining { "machining" } else { "printing" },
        });
        if let Some(c) = self.class.as_ref().filter(|_| self.machining) {
            p["class"] = json!(c);
        }
        if self.custom {
            p["length"] = json!(self.length);
            p["flip"] = json!(self.flip);
        }
        p
    }

    /// A new standard starts at its size nearest the face.
    pub fn set_standard(&mut self, standard: shapecraft_engine::thread::Standard) {
        self.standard = standard;
        let size = standard.nearest(self.face.radius * 2.0);
        self.pitch = size.default_pitch();
        self.size = size.name;
    }

    /// A new size starts at its coarsest pitch.
    pub fn set_size(&mut self, name: &str) {
        if let Some(size) = self.standard.size(name) {
            self.pitch = size.default_pitch();
            self.size = size.name;
        }
    }

    /// The size whose major diameter is nearest `diameter` (the ↔ handle's typed value).
    pub fn set_diameter(&mut self, diameter: f64) {
        let size = self.standard.nearest(diameter);
        self.set_size(&size.name);
    }

    /// Where the thread's start end is along the face's axis, and which way it runs from there.
    pub fn start(&self) -> (f64, f64) {
        if self.custom && self.flip { (self.face.hi, -1.0) } else { (self.face.lo, 1.0) }
    }
}

/// The sketch's curves with these corners rounded (or cut, for a chamfer) by `r`.
pub(crate) fn corners_done(
    entities: &[shapecraft_doc::SketchEntity],
    corners: &[DVec2],
    r: f64,
    chamfer: bool,
) -> Result<Vec<shapecraft_doc::SketchEntity>, &'static str> {
    if chamfer {
        shapecraft_doc::sketch_ops::chamfer_corners(entities, corners, r, r)
    } else {
        shapecraft_doc::sketch_ops::fillet_corners(entities, corners, r)
    }
}
