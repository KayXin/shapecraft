//! The solid-modeling interface the rest of ShapeCraft talks to.
//!
//! No kernel types leak through here: a [`Shape`] is an immutable, cheaply cloned handle that only the kernel
//! that made it can look inside. That keeps undo cheap (snapshots share shapes) and keeps the kernel swappable.

#![forbid(unsafe_code)]

use std::any::Any;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

pub use glam::{DMat3, DQuat, DVec2, DVec3};

pub mod brep;
pub mod helix;
mod mesh;
pub mod nurbs;
pub mod patch;
pub mod skin;
pub mod spline;
pub use mesh::{Mesh, SMOOTH_COS};

#[derive(Debug, thiserror::Error)]
pub enum KernelError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("{}", operation_text(op, message))]
    Operation { op: &'static str, message: String },
    #[error("shape was made by a different kernel")]
    ForeignShape,
    #[error("i/o error: {0}")]
    Io(String),
}

pub type Result<T> = std::result::Result<T, KernelError>;

/// What a failure the kernels only name technically means for the part.
fn plain_text(op: &str, message: &str) -> Option<&'static str> {
    let m = message.to_ascii_lowercase();
    let vague = m.contains("failed") || m.contains("degenerate") || m.contains("invalid solid") || m.contains("(+");
    if !vague || m.contains("time limit") || m.contains("cancel") || m.contains("geometry kernel failed") {
        return None;
    }
    Some(match op {
        "shell" if m.contains("mixed edges") => "Shell can't follow this body's curved faces yet, at any thickness.",
        "shell" => "The walls don't fit at this thickness.",
        "fillet" | "variable fillet" => "This radius doesn't fit on those edges.",
        "chamfer" => "This distance doesn't fit on those edges.",
        "offset" => "The face can't move that far without breaking the body.",
        "boolean" => "These bodies couldn't be combined. Moving one by a hair often helps.",
        "sweep" => "The profile doesn't fit along this path. A gentler bend or a smaller profile may.",
        "loft" => "These profiles couldn't be joined. Check that they don't cross each other.",
        "revolve" => "This profile couldn't be turned into a body. Check that it doesn't cross the axis.",
        "extrude" => "This profile couldn't be pulled into a body.",
        "split" => "The body couldn't be split there.",
        _ => return None,
    })
}

/// "offset failed: …", unless the message already says what failed ("offset failed for this distance"), so a
/// toast never reads "offset failed: offset failed for this distance".
fn operation_text(op: &str, message: &str) -> String {
    if let Some(plain) = plain_text(op, message) {
        return plain.to_string();
    }
    if message.to_ascii_lowercase().contains("failed") { message.to_string() } else { format!("{op} failed: {message}") }
}

/// Kernel-private shape data. Implemented by each kernel crate.
pub trait ShapeData: Send + Sync + 'static {
    fn as_any(&self) -> &dyn Any;
}

/// An immutable B-rep shape. Cloning shares it.
#[derive(Clone)]
pub struct Shape(Arc<dyn ShapeData>);

impl Shape {
    pub fn new(data: impl ShapeData) -> Self {
        Self(Arc::new(data))
    }

    pub fn downcast<T: ShapeData>(&self) -> Result<&T> {
        self.0.as_any().downcast_ref::<T>().ok_or(KernelError::ForeignShape)
    }

    pub fn ptr_eq(&self, other: &Shape) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Tells whether a shape is still the same one without keeping it.
#[derive(Clone)]
pub struct ShapeMark(std::sync::Weak<dyn ShapeData>);

impl Shape {
    pub fn mark(&self) -> ShapeMark {
        ShapeMark(Arc::downgrade(&self.0))
    }
}

impl ShapeMark {
    /// Whether it is this very shape (one that went is none: its place in memory isn't given out again while marked).
    pub fn is(&self, shape: &Shape) -> bool {
        std::ptr::addr_eq(self.0.as_ptr(), Arc::as_ptr(&shape.0))
    }
}

/// Where a copy is: turned by `rot` (a rotation), then shifted (millimeters).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub rot: DMat3,
    pub shift: DVec3,
}

impl Place {
    /// The motion from this place to `to`.
    pub fn to(&self, to: &Place) -> Place {
        let rot = to.rot * self.rot.transpose();
        Place { rot, shift: to.shift - rot * self.shift }
    }

    /// Row by row, the shift last in each.
    pub fn rows(&self) -> [f64; 12] {
        let (r, s) = (self.rot.transpose().to_cols_array(), self.shift);
        [r[0], r[1], r[2], s.x, r[3], r[4], r[5], s.y, r[6], r[7], r[8], s.z]
    }

    /// From [`Place::rows`]; `None` when they aren't a rotation and a shift.
    pub fn from_rows(m: &[f64; 12]) -> Option<Place> {
        let rot = DMat3::from_cols_array(&[m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]]).transpose();
        let shift = DVec3::new(m[3], m[7], m[11]);
        let turn = m.iter().all(|v| v.is_finite())
            && (rot * rot.transpose()).abs_diff_eq(DMat3::IDENTITY, 1e-6)
            && rot.determinant() > 0.0
            && shift.abs().max_element() < 1e9;
        turn.then_some(Place { rot, shift })
    }
}

impl fmt::Debug for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Shape({:p})", Arc::as_ptr(&self.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Subtract,
    Intersect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MassProps {
    pub volume: f64,
    pub area: f64,
    pub centroid: DVec3,
}

/// A planar face: its centre and outward normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FacePlane {
    pub origin: DVec3,
    pub normal: DVec3,
}

/// A sketch plane for region finding: origin plus in-plane x and y axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneFrame {
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
}

/// A curve lying in a [`PlaneFrame`], in world coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanarCurve {
    Line {
        a: DVec3,
        b: DVec3,
    },
    Circle {
        center: DVec3,
        radius: f64,
    },
    /// Through `a`, `mid` and `b`, in that order.
    Arc {
        a: DVec3,
        mid: DVec3,
        b: DVec3,
    },
    /// `major` is the unit direction of the long axis; `rx >= ry`.
    Ellipse {
        center: DVec3,
        major: DVec3,
        rx: f64,
        ry: f64,
    },
    /// A smooth curve through the points, in order.
    Spline {
        points: Vec<DVec3>,
    },
    /// A clamped B-spline (cubic, or lower with fewer poles) pulled toward its control points; it starts and
    /// ends on the first and last.
    BSpline {
        poles: Vec<DVec3>,
    },
}

/// What a STEP file says about one of its parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartInfo {
    pub name: Option<String>,
    /// sRGB 0..1.
    pub color: Option<[f32; 3]>,
    /// The assemblies it sits in, outermost first.
    pub path: Vec<String>,
    /// Faces with a colour of their own (face index as tessellation numbers them, sRGB 0..1).
    pub face_colors: Vec<(u32, [f32; 3])>,
}

/// The exact shape of an edge, in world space.
#[derive(Clone, Debug, PartialEq)]
pub enum EdgeCurve {
    Line {
        a: DVec3,
        b: DVec3,
    },
    Circle {
        center: DVec3,
        normal: DVec3,
        radius: f64,
    },
    /// From `a` through `mid` to `b`.
    Arc {
        a: DVec3,
        mid: DVec3,
        b: DVec3,
    },
    /// Any other curve, sampled from start to end.
    Other {
        points: Vec<DVec3>,
    },
}

impl EdgeCurve {
    /// A sampled curve that is really a line, a circle or an arc, said so. A circle turned into a spline (by a
    /// non-uniform scale, a STEP file's writer, a revolve) is still round for Align, Measure and snapping. Points
    /// may stray a thousandth of the curve's size, at least a micrometre. Anything else stays as it was.
    pub fn recognized(self) -> EdgeCurve {
        let EdgeCurve::Other { points } = &self else { return self };
        let n = points.len();
        let (Some(&first), Some(&last)) = (points.first(), points.last()) else { return self };
        if n < 3 || points.iter().any(|p| !p.is_finite()) {
            return self;
        }
        let (lo, hi) = points.iter().fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let size = (hi - lo).length();
        if size < 1e-9 {
            return self;
        }
        let tol = (size * 1e-3).max(1e-3);
        // Straight: every point near the chord.
        if let Some(dir) = (last - first).try_normalize() {
            let off = |p: &DVec3| (*p - first).reject_from_normalized(dir).length();
            if points.iter().all(|p| off(p) <= tol) {
                return EdgeCurve::Line { a: first, b: last };
            }
        }
        // Round: the circle through three spread points, every point on it and in its plane.
        let (a, b, c) = (first, points[n / 3], points[2 * n / 3]);
        let (ab, ac) = (b - a, c - a);
        let normal = ab.cross(ac);
        let d = 2.0 * normal.length_squared();
        if d <= 1e-18 {
            return self;
        }
        let center = a + (ac.length_squared() * normal.cross(ab) + ab.length_squared() * ac.cross(normal)) / d;
        let (radius, normal) = (center.distance(a), normal.normalize());
        let on = |p: &DVec3| (p.distance(center) - radius).abs() <= tol && (*p - center).dot(normal).abs() <= tol;
        if !radius.is_finite() || !points.iter().all(on) {
            return self;
        }
        if first.distance(last) <= tol {
            return EdgeCurve::Circle { center, normal, radius };
        }
        EdgeCurve::Arc { a: first, mid: points[n / 2], b: last }
    }
}

/// A drawing view: the view plane through `origin`, looked at from `toward` (pointing at the viewer), with
/// `x` to the right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFrame {
    pub origin: DVec3,
    pub toward: DVec3,
    pub x: DVec3,
}

/// A projected edge in a drawing view, in view-plane millimeters.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewLine {
    pub points: Vec<DVec2>,
    /// Behind something (drawn dashed).
    pub hidden: bool,
}

/// Which part of a shape a query is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubShape {
    Whole,
    Face(u32),
    Edge(u32),
}

/// The shortest gap between two shapes and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Distance {
    pub distance: f64,
    pub a: DVec3,
    pub b: DVec3,
}

/// A line in space: a point and a direction (not necessarily unit length).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub origin: DVec3,
    pub dir: DVec3,
}

impl Axis {
    pub fn new(origin: DVec3, dir: DVec3) -> Self {
        Self { origin, dir }
    }

    pub fn flat(&self) -> [f64; 6] {
        [self.origin.x, self.origin.y, self.origin.z, self.dir.x, self.dir.y, self.dir.z]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: DVec3,
    pub max: DVec3,
}

impl Aabb {
    /// Whether the two boxes share any space (touching counts).
    pub fn overlaps(&self, other: &Aabb) -> bool {
        self.min.cmple(other.max).all() && other.min.cmple(self.max).all()
    }
}

/// Sweep's settings, as the reference's Sweep card has them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepOptions {
    /// Turn of the profile from the start to the end of the path, degrees.
    pub twist: f64,
    /// The profile's size at the end of the path, as a factor of its size at the start.
    pub scale: f64,
    /// Parallel to Profile: the profile keeps its own orientation instead of turning to stay square to the path.
    pub parallel: bool,
    /// Round corners where the path turns sharply (else mitred).
    pub round: bool,
}

impl Default for SweepOptions {
    fn default() -> Self {
        Self { twist: 0.0, scale: 1.0, parallel: false, round: false }
    }
}

/// Something people can ask a kernel for that not every kernel does in full. Preferences ▸ Advanced lists them, and
/// the tools and options that need one the running kernel is missing are greyed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    SketchRegions,
    OffsetEdge,
    Extrude,
    DraftAngles,
    Revolve,
    Loft,
    Sweep,
    Booleans,
    PushPull,
    OffsetFaces,
    DeleteFaces,
    Fillet,
    ChordalFillet,
    VariableFillet,
    SetbackCorners,
    Chamfer,
    TwoDistanceChamfer,
    Shell,
    SplitBody,
    Scale,
    MoveEdge,
    Fill,
    WrapEmboss,
    ProjectAsEdge,
    Drawings,
    Measure,
    MeshBodies,
    StepFiles,
    ExactImports,
    Iges,
}

impl Feature {
    /// Every feature, in the order Preferences ▸ Advanced lists them.
    pub const ALL: [Feature; 30] = [
        Feature::SketchRegions,
        Feature::OffsetEdge,
        Feature::Extrude,
        Feature::DraftAngles,
        Feature::Revolve,
        Feature::Loft,
        Feature::Sweep,
        Feature::Booleans,
        Feature::PushPull,
        Feature::OffsetFaces,
        Feature::DeleteFaces,
        Feature::Fillet,
        Feature::ChordalFillet,
        Feature::VariableFillet,
        Feature::SetbackCorners,
        Feature::Chamfer,
        Feature::TwoDistanceChamfer,
        Feature::Shell,
        Feature::SplitBody,
        Feature::Scale,
        Feature::MoveEdge,
        Feature::Fill,
        Feature::WrapEmboss,
        Feature::ProjectAsEdge,
        Feature::Drawings,
        Feature::Measure,
        Feature::MeshBodies,
        Feature::StepFiles,
        Feature::ExactImports,
        Feature::Iges,
    ];

    /// Its bit in a set of features held as one number (its place in [`Feature::ALL`]).
    pub fn bit(self) -> u64 {
        Feature::ALL.iter().position(|f| *f == self).map_or(0, |i| 1 << i)
    }

    /// What it's called in the app.
    pub fn label(self) -> &'static str {
        match self {
            Feature::SketchRegions => "Sketch regions",
            Feature::OffsetEdge => "Offset Edge",
            Feature::Extrude => "Extrude, push and pull",
            Feature::DraftAngles => "Draft angles",
            Feature::Revolve => "Revolve and threads",
            Feature::Loft => "Loft",
            Feature::Sweep => "Sweep",
            Feature::Booleans => "Union, subtract, intersect",
            Feature::PushPull => "Move faces",
            Feature::OffsetFaces => "Offset Face",
            Feature::DeleteFaces => "Delete faces",
            Feature::Fillet => "Fillet",
            Feature::ChordalFillet => "Fillet by chord width",
            Feature::VariableFillet => "Variable-radius fillets",
            Feature::SetbackCorners => "Setback corners",
            Feature::Chamfer => "Chamfer",
            Feature::TwoDistanceChamfer => "Two-distance chamfers",
            Feature::Shell => "Shell",
            Feature::SplitBody => "Split Body",
            Feature::Scale => "Scale",
            Feature::MoveEdge => "Moving or scaling one edge",
            Feature::Fill => "Fill",
            Feature::WrapEmboss => "Wrap & Emboss",
            Feature::ProjectAsEdge => "Project as Edge",
            Feature::Drawings => "Drawings",
            Feature::Measure => "Measure",
            Feature::MeshBodies => "Mesh bodies (STL, OBJ, 3MF)",
            Feature::StepFiles => "STEP files",
            Feature::ExactImports => "Parasolid, .shapr, SolidWorks, NX, Solid Edge, JT",
            Feature::Iges => "IGES files",
        }
    }
}

/// How fully a kernel does a [`Feature`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Full,
    /// Works, with this limit (said in a few words).
    Limited(&'static str),
    Missing,
}

pub trait Kernel: Send + Sync {
    fn name(&self) -> &'static str;

    /// How fully this kernel does `feature`: the full kernel does everything.
    fn support(&self, feature: Feature) -> Support {
        let _ = feature;
        Support::Full
    }

    /// Whether this kernel can do `feature` at all (fully or with limits).
    fn can(&self, feature: Feature) -> bool {
        self.support(feature) != Support::Missing
    }

    /// The features this kernel can't do at all.
    fn missing(&self) -> Vec<Feature> {
        Feature::ALL.into_iter().filter(|f| !self.can(*f)).collect()
    }

    fn make_box(&self, min: DVec3, size: DVec3) -> Result<Shape>;

    /// Extrudes a closed planar polygon (points in order, not repeated) along `dir`.
    fn extrude_polygon(&self, points: &[DVec3], dir: DVec3) -> Result<Shape>;

    /// Extrudes a circle in the plane through `center` with normal `dir`, by `dir`'s length.
    fn extrude_circle(&self, center: DVec3, radius: f64, dir: DVec3) -> Result<Shape>;

    fn boolean(&self, op: BoolOp, a: &Shape, b: &Shape) -> Result<Shape>;

    /// `target` combined with each of `tools` in turn. A kernel that cuts or joins with all the tools at once (the
    /// same shape, much quicker for many tools) does that instead.
    fn boolean_many(&self, op: BoolOp, target: &Shape, tools: &[Shape]) -> Result<Shape> {
        tools.iter().try_fold(target.clone(), |acc, t| self.boolean(op, &acc, t))
    }

    /// Whether `b` has exactly the faces `a` has (the very same ones, as a body that came through a boolean untouched
    /// does): quick where measuring both isn't. A kernel that can't tell says no.
    fn same_faces(&self, _a: &Shape, _b: &Shape) -> Result<bool> {
        Ok(false)
    }

    /// Rounds every edge of the shape. Per-edge selection comes with topology naming.
    fn fillet_all_edges(&self, shape: &Shape, radius: f64) -> Result<Shape>;

    fn mass_props(&self, shape: &Shape) -> Result<MassProps>;

    /// Whether the shape's faces, edges and corners fit together as the kernel wants them.
    fn is_valid(&self, shape: &Shape) -> Result<bool> {
        let _ = shape;
        Ok(true)
    }

    fn bounds(&self, shape: &Shape) -> Result<Aabb>;

    /// Triangulates for display. `deflection` is the maximum chord error in model units.
    fn tessellate(&self, shape: &Shape, deflection: f64) -> Result<Mesh>;

    /// Triangulates for a file: at most `tolerance` off the exact surface, neighbouring triangles at most about `angle`
    /// radians apart, whatever mesh the shape has for display.
    fn mesh_within(&self, shape: &Shape, tolerance: f64, angle: f64) -> Result<Mesh> {
        let _ = angle;
        self.tessellate(shape, tolerance)
    }

    fn face_count(&self, shape: &Shape) -> Result<u32>;

    /// The plane of a planar face, or `None` if the face is curved.
    fn face_plane(&self, shape: &Shape, face: u32) -> Result<Option<FacePlane>>;

    /// Push/pull: moves a planar face along its normal, adding material (positive) or removing it.
    fn extrude_face(&self, shape: &Shape, face: u32, distance: f64) -> Result<Shape>;

    /// Rounds the given edges (indices as in [`Mesh::edge_ids`]).
    fn fillet_edges(&self, shape: &Shape, edges: &[u32], radius: f64) -> Result<Shape>;

    /// Rounds the given edges with a radius running from `r1` at each edge's start to `r2` at its end.
    fn fillet_edges_variable(&self, shape: &Shape, edges: &[u32], r1: f64, r2: f64) -> Result<Shape>;

    fn translate(&self, shape: &Shape, by: DVec3) -> Result<Shape>;

    /// The shape turned and then shifted, sharing its geometry: however many copies there are, it's in memory once.
    /// `None` from a kernel that can't.
    fn placed(&self, _shape: &Shape, _at: &Place) -> Result<Option<Shape>> {
        Ok(None)
    }

    /// Which geometry the shape is and where: shapes with the same number are the same one in different places
    /// ([`Kernel::placed`]). Good while the shape is around. `None` from a kernel without such shapes.
    fn place_of(&self, _shape: &Shape) -> Option<(u64, Place)> {
        None
    }

    /// The closed cells a set of curves in one plane encloses, as faces (holes included).
    fn planar_regions(&self, frame: PlaneFrame, curves: &[PlanarCurve]) -> Result<Vec<Shape>>;

    /// Area of a face, length of an edge, or volume of the whole shape, with its center.
    fn measure(&self, shape: &Shape, sub: SubShape) -> Result<(f64, DVec3)>;

    fn distance(&self, a: &Shape, sa: SubShape, b: &Shape, sb: SubShape) -> Result<Distance>;

    /// Extrudes a planar face along `dir`.
    fn prism(&self, face: &Shape, dir: DVec3) -> Result<Shape>;

    /// Extrudes a planar face along `dir` (straight out of it, either side), the walls leaning in by `angle`
    /// radians (out when negative).
    fn prism_draft(&self, face: &Shape, dir: DVec3, angle: f64) -> Result<Shape>;

    /// Flat faces on one plane that touch, merged into as few as cover them, so extruding several at once makes one
    /// solid with no seams where they met. Kernels that join such seams after a union give them back as they are.
    fn merge_faces(&self, faces: &[Shape]) -> Result<Vec<Shape>> {
        Ok(faces.to_vec())
    }

    /// Spins a planar face around an axis (radians).
    fn revolve(&self, face: &Shape, axis: Axis, angle: f64) -> Result<Shape>;

    /// Spins a planar face around an axis (radians) while it rises `height` along it: a helical body (coil, spring,
    /// thread).
    fn revolve_helix(&self, face: &Shape, axis: Axis, angle: f64, height: f64) -> Result<Shape> {
        let _ = (face, axis, angle, height);
        Err(KernelError::InvalidInput("this kernel can't make helical revolves".into()))
    }

    /// [`Kernel::revolve_helix`] with `per_turn` path points a turn (a lighter surface for long coils).
    fn revolve_helix_with(&self, face: &Shape, axis: Axis, angle: f64, height: f64, per_turn: u32) -> Result<Shape> {
        let _ = per_turn;
        self.revolve_helix(face, axis, angle, height)
    }

    /// A flat polygon (`corners`, in a plane through `axis`) carried along a helix around it, with straight walls between
    /// the corners' helices: exact, and lighter for a kernel's booleans than a swept face. Each wall is
    /// cut once a turn.
    fn helix_coil(&self, corners: &[glam::DVec3], axis: Axis, angle: f64, height: f64, per_turn: u32) -> Result<Shape> {
        let _ = (corners, axis, angle, height, per_turn);
        Err(KernelError::InvalidInput("this kernel can't make helical coils".into()))
    }

    /// Hollows a solid to `thickness` (inwards), leaving `open_faces` open.
    fn shell(&self, shape: &Shape, open_faces: &[u32], thickness: f64) -> Result<Shape>;

    /// Shell with a Corner Type: `round` joins walls at inside corners with rounded walls, else they meet sharp. A
    /// kernel that has only one way keeps it.
    fn shell_corners(&self, shape: &Shape, open_faces: &[u32], thickness: f64, round: bool) -> Result<Shape> {
        let _ = round;
        self.shell(shape, open_faces, thickness)
    }

    /// Bevels the given edges by an equal distance.
    fn chamfer_edges(&self, shape: &Shape, edges: &[u32], distance: f64) -> Result<Shape>;

    /// The edges a fillet or chamfer on `edges` runs along: those and every edge joined to them smoothly (tangent),
    /// sorted. A kernel that doesn't follow tangent edges gives back `edges`.
    fn tangent_chain(&self, shape: &Shape, edges: &[u32]) -> Result<Vec<u32>> {
        let _ = shape;
        let mut v = edges.to_vec();
        v.sort_unstable();
        v.dedup();
        Ok(v)
    }

    /// A round solid tube of `radius` along one edge of `shape`, its ends square to the edge.
    fn edge_tube(&self, shape: &Shape, edge: u32, radius: f64) -> Result<Shape> {
        let _ = (shape, edge, radius);
        Err(KernelError::Operation { op: "tube", message: "not available in this kernel".into() })
    }

    /// Spins a closed planar polygon around an axis (radians).
    fn revolve_polygon(&self, points: &[DVec3], axis: Axis, angle: f64) -> Result<Shape>;

    /// Spins a circle (center, plane normal, radius) around an axis (radians).
    fn revolve_circle(&self, center: DVec3, normal: DVec3, radius: f64, axis: Axis, angle: f64) -> Result<Shape>;

    fn rotate(&self, shape: &Shape, axis: Axis, angle: f64) -> Result<Shape>;

    /// A mirrored copy across the plane through `origin` with `normal`.
    fn mirror(&self, shape: &Shape, origin: DVec3, normal: DVec3) -> Result<Shape>;

    /// Scales around `center` by a factor per world axis (all equal for a uniform scale).
    fn scale(&self, shape: &Shape, center: DVec3, factors: DVec3) -> Result<Shape>;

    /// Moves, turns or scales one closed edge (a rim round a flat face) by x' = linear·x + offset: the face it bounds
    /// goes with it and the face on its other side runs straight from its far edge to the new rim (a cylinder's rim
    /// scaled up makes a taper, moved up makes it taller).
    fn map_edge(&self, shape: &Shape, edge: u32, linear: glam::DMat3, offset: DVec3) -> Result<Shape> {
        let _ = (shape, edge, linear, offset);
        Err(KernelError::InvalidInput("this kernel can't move an edge on its own".into()))
    }

    /// `map_edge` as a scale about `center` by a factor per world axis.
    fn scale_edge(&self, shape: &Shape, edge: u32, center: DVec3, factors: DVec3) -> Result<Shape> {
        if !factors.is_finite() || factors.min_element() < 1e-6 || factors.max_element() > 1e6 || !center.is_finite() {
            return Err(KernelError::InvalidInput("scale factors must be positive".into()));
        }
        self.map_edge(shape, edge, glam::DMat3::from_diagonal(factors), center - center * factors)
    }

    /// Moves, turns or scales one flat face whose edges are all straight by x' = linear·x + offset; the faces beside it
    /// follow (a box's top scaled down makes a frustum). A round face goes through [`Kernel::map_edge`] on its rim.
    fn map_face(&self, shape: &Shape, face: u32, linear: glam::DMat3, offset: DVec3) -> Result<Shape> {
        let _ = (shape, face, linear, offset);
        Err(KernelError::InvalidInput("this kernel can't move a face on its own".into()))
    }

    /// Moves faces along their normals (planar or curved); neighbouring faces stretch to follow.
    fn offset_faces(&self, shape: &Shape, faces: &[u32], distance: f64) -> Result<Shape>;

    /// A fillet sized by `size` as the radius, or (`chordal`) as the chord width between where it meets the two faces;
    /// `setback` > 0 gives Setback corners (cut back that far from where three rounded edges meet and closed with
    /// one smooth patch) instead of rolling-ball ones.
    fn fillet_edges_ex(&self, shape: &Shape, edges: &[u32], size: f64, chordal: bool, setback: f64) -> Result<Shape> {
        let _ = (shape, edges, size, chordal, setback);
        Err(KernelError::InvalidInput("this kernel has only rolling-ball radius fillets".into()))
    }

    /// Wrap & Emboss: lays flat sketch regions (faces on `frame`'s plane) onto the body's cylindrical or conical face
    /// with their lengths kept, and raises them by `depth` (negative engraves). `face` `None` takes the round face
    /// nearest the regions; `rotation` (radians) turns them about their centre; `center` is the point on the face
    /// their centre goes to.
    fn wrap_emboss(
        &self,
        body: &Shape,
        face: Option<u32>,
        regions: &[Shape],
        frame: PlaneFrame,
        depth: f64,
        rotation: f64,
        center: Option<DVec3>,
    ) -> Result<Shape> {
        let _ = (body, face, regions, frame, depth, rotation, center);
        Err(KernelError::InvalidInput("this kernel can't wrap sketches onto faces".into()))
    }

    /// Takes faces out and closes the body over them (a hole's wall, a fillet, a boss's faces); an error when the
    /// neighbours can't be extended to close it.
    fn remove_faces(&self, shape: &Shape, faces: &[u32]) -> Result<Shape> {
        let _ = (shape, faces);
        Err(KernelError::InvalidInput("this kernel can't remove faces".into()))
    }

    /// Moves faces by `by` and reshapes the faces around them to meet them (tilting, or bending into a smooth patch
    /// when their new outline isn't flat); faces that don't touch them stay. An error when they can't meet.
    fn reshape_faces(&self, shape: &Shape, faces: &[u32], by: DVec3) -> Result<Shape> {
        let _ = (shape, faces, by);
        Err(KernelError::InvalidInput("this kernel can't move a face on its own".into()))
    }

    /// Cuts a solid in two (or more) with the plane through `origin` with `normal`.
    fn split_by_plane(&self, shape: &Shape, origin: DVec3, normal: DVec3) -> Result<Vec<Shape>>;

    /// The separate solids a shape is made of (one for an ordinary body).
    fn solids(&self, shape: &Shape) -> Result<Vec<Shape>>;

    /// The natural axis of an edge or face: a straight edge's line, a round edge's or cylinder's axis, a flat
    /// face's normal through its center. `None` if it has none.
    fn axis_of(&self, shape: &Shape, sub: SubShape) -> Result<Option<Axis>>;

    /// A round blend (a fillet): a cylinder or torus face that meets two neighbours smoothly. Its radius, and
    /// whether it's convex (a rounded edge) rather than concave (a filled corner). `None` for any other face.
    fn blend_of(&self, shape: &Shape, face: u32) -> Result<Option<(f64, bool)>>;

    fn edge_count(&self, shape: &Shape) -> Result<u32>;

    /// The visible and hidden edges of shapes seen in a drawing view (exact hidden-line removal).
    fn hidden_lines(&self, shapes: &[Shape], view: ViewFrame, deflection: f64) -> Result<Vec<ViewLine>>;

    /// A 2D offset of a connected chain of curves in `frame` (sharp corners); open chains stay open. The
    /// result's edges are read back with [`Kernel::edge_curve`].
    fn offset_curves(&self, frame: PlaneFrame, curves: &[PlanarCurve], distance: f64) -> Result<Shape>;

    /// A 2D offset of a planar face's boundaries, outwards when positive (sharp corners).
    fn offset_face_outline(&self, face: &Shape, distance: f64) -> Result<Shape>;

    /// An edge's exact curve (straight, round) or sample points along it.
    fn edge_curve(&self, shape: &Shape, edge: u32) -> Result<EdgeCurve>;

    /// [`Kernel::edge_curve`] of many edges of one shape, in the order given. With `plane` (a point and a normal), a
    /// kernel that can also puts the points where a sampled curve meets that plane among its samples.
    fn edge_curves(&self, shape: &Shape, edges: &[u32], _plane: Option<(DVec3, DVec3)>) -> Vec<Result<EdgeCurve>> {
        edges.iter().map(|e| self.edge_curve(shape, *e)).collect()
    }

    /// The edges around a face (indices as in [`Mesh::edge_ids`]).
    fn face_edges(&self, shape: &Shape, face: u32) -> Result<Vec<u32>>;

    /// One face of a shape as its own shape (a profile for loft or sweep).
    fn face(&self, shape: &Shape, face: u32) -> Result<Shape>;

    /// A solid through the outer boundaries of planar faces, in order.
    /// Projects the tools' edges (all of a tool's, or the one numbered) onto `face` along its normal and imprints
    /// them there: the face splits, the volume stays.
    fn imprint(&self, shape: &Shape, face: u32, tools: &[(Shape, Option<u32>)]) -> Result<Shape>;

    /// [`Self::imprint`] where `lines[i]` (either sign) is the line tool `i` is projected along onto a face that
    /// isn't flat, landing where that line first meets the face from the tool. A tool without a line, and every tool
    /// on a flat face, goes along the face's normal.
    fn imprint_along(&self, shape: &Shape, face: u32, tools: &[(Shape, Option<u32>)], lines: &[Option<DVec3>]) -> Result<Shape> {
        let _ = lines;
        self.imprint(shape, face, tools)
    }

    fn loft(&self, sections: &[Shape]) -> Result<Shape>;

    /// Fill: a smooth face through a closed loop of the shape's edges, sewn on (a solid when that closes it).
    fn fill(&self, shape: &Shape, edges: &[u32]) -> Result<Shape> {
        let _ = (shape, edges);
        Err(KernelError::InvalidInput("this kernel can't fill openings".into()))
    }

    /// Faces and loose curves cut where they meet, sharing the pieces (the faces first): the network Fill works on.
    fn network(&self, faces: &[Shape], curves: &[Shape]) -> Result<Shape> {
        let _ = (faces, curves);
        Err(KernelError::InvalidInput("this kernel can't fill between profiles".into()))
    }

    /// Faces sewn along edges up to `tolerance` apart into a solid.
    fn sew_solid(&self, faces: &[Shape], tolerance: f64) -> Result<Shape> {
        let _ = (faces, tolerance);
        Err(KernelError::InvalidInput("this kernel can't sew faces".into()))
    }

    /// A loft whose walls run straight from profile to profile (Ruled), or smooth.
    fn loft_ruled(&self, sections: &[Shape], ruled: bool) -> Result<Shape> {
        if ruled { Err(KernelError::InvalidInput("this kernel has no ruled lofts".into())) } else { self.loft(sections) }
    }

    /// A chamfer of two distances: `d1` along `on_face` for the edges that border it (else the edge's first face),
    /// `d2` along the other.
    fn chamfer_edges_two(&self, shape: &Shape, edges: &[u32], d1: f64, d2: f64, _on_face: Option<u32>) -> Result<Shape> {
        if (d1 - d2).abs() < 1e-12 {
            self.chamfer_edges(shape, edges, d1)
        } else {
            Err(KernelError::InvalidInput("this kernel has no two-distance chamfers".into()))
        }
    }

    /// Sweeps a planar face along a connected chain of curves lying in `frame`.
    fn sweep(&self, profile: &Shape, frame: PlaneFrame, path: &[PlanarCurve]) -> Result<Shape>;

    /// [`Kernel::sweep`] with Sweep's settings: twist, scale, orientation and corners.
    fn sweep_with(&self, profile: &Shape, frame: PlaneFrame, path: &[PlanarCurve], opts: &SweepOptions) -> Result<Shape> {
        if *opts == SweepOptions::default() {
            self.sweep(profile, frame, path)
        } else {
            Err(KernelError::InvalidInput("this kernel has no sweep settings".into()))
        }
    }

    /// Curves lying in `frame` as loose edges in one shape (a path for [`Kernel::sweep_path`]).
    fn curves_shape(&self, frame: PlaneFrame, curves: &[PlanarCurve]) -> Result<Shape> {
        let _ = (frame, curves);
        Err(KernelError::InvalidInput("this kernel has no loose curves".into()))
    }

    /// One edge of a shape as its own shape.
    fn edge(&self, shape: &Shape, edge: u32) -> Result<Shape> {
        let _ = (shape, edge);
        Err(KernelError::InvalidInput("this kernel has no loose edges".into()))
    }

    /// Sweeps a planar face along the edges of `path` joined into one chain (body edges, curves of several sketches).
    /// With `at`, the profile belongs at the path's point nearest it and the whole path is swept from there; without
    /// it, at the point of the path the profile is nearest to.
    fn sweep_path(&self, profile: &Shape, path: &[Shape], at: Option<DVec3>, opts: &SweepOptions) -> Result<Shape> {
        let _ = (profile, path, at, opts);
        Err(KernelError::InvalidInput("this kernel can't sweep along edges".into()))
    }

    /// A face's outward normal at the points of its surface nearest `points`, and how it curves along `dirs` there
    /// (positive towards the normal). A kernel without it answers for flat faces only.
    fn face_at(&self, shape: &Shape, face: u32, points: &[DVec3], dirs: &[DVec3]) -> Result<Vec<(DVec3, f64)>> {
        let _ = dirs;
        let plane =
            self.face_plane(shape, face)?.ok_or_else(|| KernelError::InvalidInput("this kernel only knows flat faces here".into()))?;
        Ok(points.iter().map(|_| (plane.normal, 0.0)).collect())
    }

    /// The solids a shape falls into when cut by a face's surface carried on past its edges: one, whole, when the
    /// surface misses it.
    fn split_by_face(&self, shape: &Shape, tool: &Shape, face: u32) -> Result<Vec<Shape>> {
        let plane = self.face_plane(tool, face)?.ok_or_else(|| KernelError::InvalidInput("this kernel only cuts by flat faces".into()))?;
        Ok(self.split_by_plane(shape, plane.origin, plane.normal).unwrap_or_else(|_| vec![shape.clone()]))
    }

    fn write_step(&self, shapes: &[Shape], path: &Path) -> Result<()>;

    /// STEP in a given application protocol: 203, 214 or 242.
    fn write_step_ap(&self, shapes: &[Shape], path: &Path, protocol: u32) -> Result<()>;

    fn read_step(&self, path: &Path) -> Result<Vec<Shape>>;
    /// Reads back what [`Kernel::write_step`] wrote, one shape per shape written (a body of several solids, or a
    /// surface, stays one). Kernels without it read the file as an import does.
    fn read_step_roots(&self, path: &Path) -> Result<Vec<Shape>> {
        self.read_step(path)
    }

    /// Cleans up a shape read from a file, as the import options ask. Kernels without it leave it as it is.
    fn heal(&self, shape: &Shape, opts: HealOptions) -> Result<Shape> {
        let _ = opts;
        Ok(shape.clone())
    }

    /// Volume, area and centroid from the shape's display triangles (made if it has none): quick on any shape, and
    /// always the same for the same shape. Kernels without it measure exactly.
    fn mass_props_mesh(&self, shape: &Shape) -> Result<MassProps> {
        self.mass_props(shape)
    }

    /// [`Kernel::mass_props`] within `budget` seconds: past it (exact integration of some free-form bodies can take
    /// minutes, #26) the result comes from [`Kernel::mass_props_mesh`] instead. Also says whether it did that.
    fn mass_props_within(&self, shape: &Shape, budget: f64) -> Result<(MassProps, bool)> {
        let _ = budget;
        Ok((self.mass_props(shape)?, false))
    }

    /// [`Kernel::bounds`] within `budget` seconds: past it the box comes from [`Kernel::bounds_mesh`]. Also says
    /// whether it did that.
    fn bounds_within(&self, shape: &Shape, budget: f64) -> Result<(Aabb, bool)> {
        let _ = budget;
        Ok((self.bounds(shape)?, false))
    }

    /// A quick box from the shape's triangles (or the geometry's own box where it has none), always the same for the
    /// same shape.
    fn bounds_mesh(&self, shape: &Shape) -> Result<Aabb> {
        self.bounds(shape)
    }

    /// [`Kernel::heal`] with a time limit on the repair (seconds, 0 = none), so one bad shape can't hang an import
    /// (#21). Also says how the repair was cut short: 0 not, 1 its slowest part left out, 2 no repair at all.
    fn heal_within(&self, shape: &Shape, opts: HealOptions, budget: f64) -> Result<(Shape, u8)> {
        let _ = budget;
        Ok((self.heal(shape, opts)?, 0))
    }

    /// Marks the calling thread's long work (reading and repairing imports) as stoppable by [`Kernel::cancel`].
    fn cancellable(&self, on: bool) {
        let _ = on;
    }

    /// Asks stoppable work to stop at its next check (`true`), or clears that before the next import (`false`).
    fn cancel(&self, on: bool) {
        let _ = on;
    }

    /// Gives the calling thread's long work (offsets) a time limit from now, after which it stops with an error;
    /// `None` takes it away.
    fn time_limit(&self, seconds: Option<f64>) {
        let _ = seconds;
    }

    /// STEP with its product structure: each solid placed, with the name, color and assembly path it had in the
    /// file. Kernels without that fall back to the bare shapes.
    fn read_step_parts(&self, path: &Path) -> Result<Vec<(Shape, PartInfo)>> {
        Ok(self.read_step(path)?.into_iter().map(|s| (s, PartInfo::default())).collect())
    }

    /// STEP with each shape a named (and colored) part.
    fn write_step_parts(&self, parts: &[(Shape, PartInfo)], path: &Path, protocol: u32) -> Result<()> {
        let shapes: Vec<Shape> = parts.iter().map(|(s, _)| s.clone()).collect();
        self.write_step_ap(&shapes, path, protocol)
    }

    fn write_iges(&self, shapes: &[Shape], path: &Path) -> Result<()>;

    fn read_iges(&self, path: &Path) -> Result<Vec<Shape>>;

    /// An empty shape: what a mesh body (triangles, no exact faces) holds as its shape.
    fn empty(&self) -> Result<Shape>;

    /// A body from welded triangles (3 indices each): a solid when the mesh is closed, else an open shell.
    fn shape_from_mesh(&self, positions: &[DVec3], indices: &[u32]) -> Result<Shape>;

    /// Builds a shape from an exact boundary representation (Parasolid XT import).
    #[allow(clippy::wrong_self_convention)] // the kernel instance builds it
    fn from_brep(&self, _brep: &brep::Brep) -> Result<Shape> {
        Err(KernelError::Operation { op: "from_brep", message: "not supported by this kernel".into() })
    }

    /// [`Kernel::from_brep`], and which of the shape's faces (as tessellation numbers them) each of `brep.faces`
    /// became; `None` where that isn't known (the repair split, merged or dropped it, or the kernel can't tell).
    #[allow(clippy::wrong_self_convention)] // the kernel instance builds it
    fn from_brep_faces(&self, brep: &brep::Brep) -> Result<(Shape, Vec<Option<u32>>)> {
        Ok((self.from_brep(brep)?, vec![None; brep.faces.len()]))
    }

    /// For each face of `after` (a repair of `before`), the face of `before` it came from: the same face, one on the
    /// same surface, or the one a point of it lies on. `None` where none is found (or the kernel can't tell).
    fn match_faces(&self, before: &Shape, after: &Shape) -> Result<Vec<Option<u32>>> {
        let _ = before;
        Ok(vec![None; self.face_count(after)? as usize])
    }

    /// The shape as text the same kernel reads back exactly ([`Kernel::shape_from_text`]): frozen geometry kept in
    /// the history (an Unlinked Copy).
    fn shape_to_text(&self, _shape: &Shape) -> Result<String> {
        Err(KernelError::Operation { op: "shape_to_text", message: "not supported by this kernel".into() })
    }

    /// Reads [`Kernel::shape_to_text`]'s text back (hostile input: errors, never panics).
    fn shape_from_text(&self, _text: &str) -> Result<Shape> {
        Err(KernelError::Operation { op: "shape_from_text", message: "not supported by this kernel".into() })
    }

    /// Shapes in the kernel's own binary form, for keeping on this computer: exact, and quick to read back on any thread
    /// ([`Kernel::unpack`]). `None` from a kernel without one.
    fn pack(&self, _shapes: &[Shape]) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }

    /// Reads [`Kernel::pack`]'s bytes back; an error for another kernel's or version's.
    fn unpack(&self, _bytes: &[u8]) -> Result<Vec<Shape>> {
        Err(KernelError::Operation { op: "unpack", message: "not supported by this kernel".into() })
    }

    /// Describes a shape's solids (or shells) as exact boundary representations (Parasolid XT export).
    fn to_brep(&self, _shape: &Shape) -> Result<Vec<brep::Brep>> {
        Err(KernelError::Operation { op: "to_brep", message: "not supported by this kernel".into() })
    }
}

/// What to clean up on a shape read from a file (Import Preferences ▸ Custom). All off = take it as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HealOptions {
    /// Fix gaps, small edges and wrongly oriented pieces.
    pub repair: bool,
    /// Rebuild edge curves from their faces and make tolerances agree.
    pub edges: bool,
    /// Join touching faces into shells, closed ones into solids.
    pub sew: bool,
    /// Merge faces and edges lying on one surface or curve (fewer, larger faces).
    pub simplify: bool,
}

impl HealOptions {
    /// Everything on: Import Preferences ▸ Quality.
    pub const ALL: Self = Self { repair: true, edges: true, sew: true, simplify: true };
}

#[cfg(test)]
mod feature_tests {
    use super::Feature;

    #[test]
    fn every_feature_is_listed_once_with_its_own_bit() {
        let bits: u64 = Feature::ALL.iter().map(|f| f.bit()).fold(0, |all, b| {
            assert_eq!(all & b, 0, "a bit used twice");
            all | b
        });
        assert_eq!(bits.count_ones() as usize, Feature::ALL.len());
        assert!(Feature::ALL.iter().all(|f| !f.label().is_empty()));
    }
}

#[cfg(test)]
mod error_text_tests {
    use super::KernelError;

    #[test]
    fn a_failure_says_what_failed_once() {
        let doubled = KernelError::Operation { op: "offset", message: "offset failed for this distance".into() };
        assert_eq!(doubled.to_string(), "The face can't move that far without breaking the body.");
        let odd = KernelError::Operation { op: "mirror", message: "mirror failed".into() };
        assert_eq!(odd.to_string(), "mirror failed");
        let stopped = KernelError::Operation { op: "offset", message: "stopped: it took longer than its time limit".into() };
        assert!(stopped.to_string().contains("time limit"), "what the callers look for stays");
        let plain = KernelError::Operation { op: "fillet", message: "radius too large".into() };
        assert_eq!(plain.to_string(), "fillet failed: radius too large");
    }
}

#[cfg(test)]
mod recognized_tests {
    use super::EdgeCurve;
    use glam::DVec3;

    fn ring(n: usize, sweep: f64, wobble: f64) -> Vec<DVec3> {
        (0..=n)
            .map(|k| {
                let t = sweep * k as f64 / n as f64;
                let r = 50.0 + wobble * (7.0 * t).sin();
                DVec3::new(10.0 + r * t.cos(), -4.0 + r * t.sin(), 3.0)
            })
            .collect()
    }

    #[test]
    fn a_sampled_circle_is_round() {
        let EdgeCurve::Circle { center, normal, radius } = (EdgeCurve::Other { points: ring(64, std::f64::consts::TAU, 0.0) }).recognized()
        else {
            panic!("not a circle")
        };
        assert!(center.distance(DVec3::new(10.0, -4.0, 3.0)) < 1e-9 && (radius - 50.0).abs() < 1e-9);
        assert!(normal.cross(DVec3::Z).length() < 1e-9);
    }

    #[test]
    fn a_sampled_arc_and_line_are_said_so() {
        let arc = (EdgeCurve::Other { points: ring(64, 1.0, 0.0) }).recognized();
        assert!(matches!(arc, EdgeCurve::Arc { .. }), "{arc:?}");
        let line = (EdgeCurve::Other { points: (0..10).map(|k| DVec3::new(k as f64, 2.0 * k as f64, 0.0)).collect() }).recognized();
        assert!(matches!(line, EdgeCurve::Line { b, .. } if b == DVec3::new(9.0, 18.0, 0.0)), "{line:?}");
    }

    #[test]
    fn a_wavy_curve_stays_a_curve() {
        let wavy = (EdgeCurve::Other { points: ring(64, std::f64::consts::TAU, 2.0) }).recognized();
        assert!(matches!(wavy, EdgeCurve::Other { .. }), "{wavy:?}");
        let few = (EdgeCurve::Other { points: vec![DVec3::ZERO, DVec3::X] }).recognized();
        assert!(matches!(few, EdgeCurve::Other { .. }));
    }
}
