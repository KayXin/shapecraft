use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use glam::{DVec2, DVec3};
use shapecraft_doc::{Document, ItemId, Pick, Sketch, SketchPlane};
use shapecraft_kernel::Mesh;

use crate::{Camera, Rgba, SceneColors};

/// A screen-space-width line segment. Widths are in points: see [`line_px`].
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub a: DVec3,
    pub b: DVec3,
    pub color: Rgba,
    pub width: f32,
    /// Drawn on top of everything (sketch lines, previews), else depth-tested.
    pub overlay: bool,
    /// Cut away by the section plane (body edges).
    pub clip: bool,
    /// Drawn dashed: the pattern, how far into it `a` is (0–1), and how much longer than usual it is (0.5–1.5).
    pub dash: Option<(Dash, f32, f32)>,
    /// A body's plain edge: how far it reaches, in millimetres, so it can be left out where that's tiny (0: always drawn).
    pub extent: f32,
}

/// A dashed line's pattern. It lies on the sketch's plane as long as its points would be there, square on, so it reads the
/// same at any zoom and shortens with the line at an angle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dash {
    /// An 11.8 pt dash, a gap, a 1.4 pt dot, a gap: construction curves.
    DashDot,
    /// 4 pt dashes, 3 pt apart: a control spline's polygon.
    Dashes,
}

impl Dash {
    /// How many points the pattern takes to repeat, before the line scale (the line shader has the same numbers).
    pub(crate) fn period(self) -> f32 {
        match self {
            Dash::DashDot => 19.1,
            Dash::Dashes => 7.0,
        }
    }
}

/// One of the translucent plane tiles shown when choosing a sketch plane.
#[derive(Clone, Copy, Debug)]
pub struct PlaneTile {
    pub corners: [DVec3; 4],
    pub hovered: bool,
    /// Picked by a tool: the fill it shows instead.
    pub picked: Option<Rgba>,
}

/// Sketch elements the constraints fully define (measured s14-145).
const DEFINED: Rgba = Rgba::hex(0x2ecd05);

/// Transient geometry drawn by an active tool (rubber bands, previews, handles).
#[derive(Clone, Debug)]
pub enum Overlay {
    Line {
        a: DVec3,
        b: DVec3,
        color: Rgba,
        width: f32,
    },
    /// Solid faces that hide what's behind them (a section's cut faces).
    Cap {
        tris: Vec<[DVec3; 3]>,
        color: Rgba,
    },
    /// A line what's in front hides.
    Edge {
        a: DVec3,
        b: DVec3,
        color: Rgba,
        width: f32,
    },
    /// `size` points across; a ring when it's negative.
    Dot {
        p: DVec3,
        color: Rgba,
        size: f32,
    },
    /// A dot with a rim of the background's colour, which keeps what's under it off it.
    Point {
        p: DVec3,
        color: Rgba,
        size: f32,
    },
    /// The same lying on the open sketch's plane.
    SketchPoint {
        p: DVec3,
        color: Rgba,
        size: f32,
    },
    /// A picked point of the open sketch, or one under the pointer: on a soft orange disc, a ring where curves join.
    PickedPoint {
        p: DVec3,
        color: Rgba,
        joined: bool,
        /// A locked point has no soft disc.
        locked: bool,
    },
    Fill {
        tris: Vec<[DVec3; 3]>,
        color: Rgba,
    },
    /// Colour laid on bodies' own surfaces: hidden where something is in front (the Print workspace's checks).
    Paint {
        tris: Vec<[DVec3; 3]>,
        color: Rgba,
    },
}

/// How bodies are drawn (View ▸ Wireframe / X-Ray / Shaded).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DisplayMode {
    #[default]
    Shaded,
    Wireframe,
    XRay,
    /// Surface Analysis ▸ Zebra: black and white reflection stripes, horizontal or vertical, `scale` in percent.
    Zebra {
        vertical: bool,
        scale: u16,
    },
    /// Surface Analysis ▸ Curvature Map: Gaussian curvature, blue (saddles) – green (flat, cylinders) – red (domes).
    Curvature {
        scale: u16,
    },
    /// The Print workspace: the bodies in their own colours with layer lines `layer` micrometres apart.
    Print {
        layer: u16,
    },
    /// Shaders ▸ Visualized (View ▸ Visualized ⌥V): the Visualize look (no edges, grid or axes, the backdrop
    /// and floor shadow) while modeling goes on as usual.
    Visualized,
}

impl DisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            DisplayMode::Shaded => "Shaded",
            DisplayMode::Wireframe => "Wireframe",
            DisplayMode::XRay => "X-Ray",
            DisplayMode::Zebra { .. } => "Zebra",
            DisplayMode::Curvature { .. } => "Curvature Map",
            DisplayMode::Visualized => "Visualized",
            DisplayMode::Print { .. } => "Print",
        }
    }

    /// Solid bodies, drawn like Shaded (the surface analyses only change the colour).
    pub fn solid(self) -> bool {
        matches!(
            self,
            DisplayMode::Shaded
                | DisplayMode::Zebra { .. }
                | DisplayMode::Curvature { .. }
                | DisplayMode::Visualized
                | DisplayMode::Print { .. }
        )
    }

    /// For the shader: mode (0 none, 1 zebra, 2 curvature, 3 layer lines), vertical, scale (layer height in mm).
    pub fn analysis(self) -> [f32; 4] {
        match self {
            DisplayMode::Zebra { vertical, scale } => [1.0, if vertical { 1.0 } else { 0.0 }, scale as f32 / 100.0, 0.0],
            DisplayMode::Curvature { scale } => [2.0, 0.0, scale as f32 / 100.0, 0.0],
            DisplayMode::Print { layer } => [3.0, 0.0, (layer.max(10) as f32) / 1000.0, 0.0],
            _ => [0.0; 4],
        }
    }
}

pub struct SceneInput<'a> {
    pub doc: &'a Document,
    pub selection: &'a [Pick],
    pub hover: Option<Pick>,
    pub active_sketch: Option<ItemId>,
    pub plane_tiles: &'a [PlaneTile],
    pub overlays: &'a [Overlay],
    pub colors: SceneColors,
    pub show_axes: bool,
    /// View options from the viewport's right-click menu.
    pub show_edges: bool,
    pub show_hidden_edges: bool,
    /// View ▸ Show Decals.
    pub show_decals: bool,
    /// Draw the grid on this plane (the active sketch's, or the floor while picking a plane).
    pub grid: Option<SketchPlane>,
    /// The grid's spacing in mm when it's locked (View ▸ Lock Grid Size); `None`: it follows the zoom.
    pub grid_step: Option<f64>,
    pub display: DisplayMode,
    /// Section View: keep what's behind the plane through `.0` with normal `.1` (the normal points at the
    /// part that is cut away).
    pub section: Option<(DVec3, DVec3)>,
    /// Visualization: no edges, grid or axes, and a studio backdrop.
    pub presentation: bool,
    /// Visualization's backdrop color and how dark the contact shadow under the bodies is.
    pub backdrop: Rgba,
    pub shadow: f32,
    /// Bodies drawn see-through in a color, their hidden edges showing (a boolean's target and tools, observed 383).
    pub ghosts: &'a [(ItemId, Rgba)],
    /// Bodies shaded in another color, solid, edges as usual (a split's pieces before Done, observed s12-018).
    pub tints: &'a [(ItemId, Rgba)],
    /// Selected sketch elements that were just drawn: they stay blue (picked ones turn orange), as observed.
    pub drawn: &'a [Pick],
    /// For the sketch being edited: which of its elements the constraints pin down (drawn green, s14-145).
    pub defined: &'a [bool],
    /// `selection` is what a box being dragged would take, not what's picked: regions show it fainter.
    pub boxing: bool,
    /// The sketch being edited shows its curves alone, no fills or points (Trim and Extend).
    pub bare: bool,
}

#[derive(Default)]
pub(crate) struct Built {
    pub segments: Vec<Segment>,
    /// How many of `segments` (the grid and the axes) go under the bodies' edges.
    pub under_edges: usize,
    pub dots: Vec<Dot>,
    /// (triangles, color, overlay)
    pub fills: Vec<([DVec3; 3], Rgba, bool)>,
    /// The bodies' shadows on Visualization's floor, before the fills, and how much light is left in them (linear). They may
    /// lie over one another.
    pub shadows: Vec<[DVec3; 3]>,
    pub shade: f32,
    /// Drawn before the lines, hiding what's behind.
    pub caps: Vec<([DVec3; 3], Rgba)>,
}

/// A point in the view, `size` points across.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dot {
    pub p: DVec3,
    pub color: Rgba,
    pub size: f32,
    /// A ring this thick instead of a disc; 0 for a disc.
    pub ring: f32,
    /// Lies on the open sketch's plane instead of facing the viewer.
    pub flat: bool,
}

impl Built {
    fn dot(&mut self, p: DVec3, color: Rgba, size: f32) {
        self.dots.push(Dot { p, color, size, ring: 0.0, flat: false });
    }

    /// A point of the open sketch: it lies on its plane, with a rim of the background's colour that keeps the lines and
    /// the grid off it. `ring` as in [`Dot`].
    fn sketch_dot(&mut self, p: DVec3, color: Rgba, size: f32, ring: f32, c: &SceneColors) {
        self.dots.push(Dot { p, color: c.background, size: size + 2.1, ring: 0.0, flat: true });
        self.dots.push(Dot { p, color, size, ring, flat: true });
    }
}

/// What the bodies' edges depend on. They don't depend on the camera, and a big model has far more of them than
/// everything else in the view put together, so they're only rebuilt when this changes.
/// How much thicker lines and points are drawn than usual (Preferences ▸ General ▸ Lines and Points, #107): 1 by
/// default.
static LINE_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// Edges where no face hides them (Wireframe).
const PLAIN_WIRE: Rgba = Rgba::hex(0xbdbdc0);

thread_local! {
    /// How much bigger points are drawn on this thread's view: more on a touch screen, under a finger or a pen (each
    /// tablet copy draws on a thread of its own, beside the desktop's).
    static DOT_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    /// How many pixels a point has on this thread's view.
    static PIXEL_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    /// Whether this thread's view leaves out smooth edges.
    static HIDE_SMOOTH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_pixel_scale(scale: f32) {
    PIXEL_SCALE.with(|d| d.set(if scale.is_finite() { scale.clamp(0.5, 8.0) } else { 1.0 }));
}

pub fn pixel_scale() -> f32 {
    PIXEL_SCALE.with(std::cell::Cell::get)
}

/// How many pixels wide a line of this many points is drawn. Where a point is one pixel, the thinnest are drawn a little
/// wider than they'd be, or they'd fade.
pub(crate) fn line_px(width: f32) -> f32 {
    (width * pixel_scale()).max((width * 2.0).min(1.5)) * line_scale()
}

/// What line widths depend on besides the scene.
fn hash_scales(h: &mut DefaultHasher) {
    line_scale().to_bits().hash(h);
    pixel_scale().to_bits().hash(h);
    HIDE_SMOOTH.with(std::cell::Cell::get).hash(h);
}

/// Leaves out the edges where a body's faces run on smoothly ([`Mesh::smooth_edges`]), unless they're lit.
pub fn set_hide_smooth_edges(on: bool) {
    HIDE_SMOOTH.with(|d| d.set(on));
}

pub fn set_dot_scale(scale: f32) {
    DOT_SCALE.with(|d| d.set(if scale.is_finite() { scale.clamp(0.5, 4.0) } else { 1.0 }));
}

pub fn dot_scale() -> f32 {
    DOT_SCALE.with(std::cell::Cell::get)
}

pub fn set_line_scale(scale: f32) {
    let s = if scale.is_finite() { scale.clamp(0.5, 4.0) } else { 1.0 };
    LINE_SCALE.store(s.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn line_scale() -> f32 {
    f32::from_bits(LINE_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn edges_key(scene: &SceneInput) -> u64 {
    let mut h = DefaultHasher::new();
    hash_scales(&mut h);
    // Every body, hidden ones included: a body's own flag is not what the view follows, so its folder's flag can
    // hide it without the body changing — effective visibility is part of the key, or the wires of a hidden
    // subtree would stay on screen until something else happened to change it.
    for body in &scene.doc.bodies {
        body.id.hash(&mut h);
        Arc::as_ptr(&body.mesh).hash(&mut h);
        scene.doc.item_shown(body.id).hash(&mut h);
    }
    scene.selection.hash(&mut h);
    scene.hover.hash(&mut h);
    scene.ghosts.hash(&mut h);
    (scene.active_sketch.is_some(), scene.presentation, scene.show_edges, scene.show_hidden_edges, scene.display).hash(&mut h);
    (scene.colors.edge, scene.colors.selected, scene.colors.hover).hash(&mut h);
    h.finish()
}

/// What one body's edges depend on ([`edges_of`]): its mesh, the picks and the pointer where they are on it, and how
/// the view draws edges. The renderer keeps each body's edges by this, so the pointer moving from one face to
/// another makes two bodies' edges again and not every body's.
pub(crate) fn edges_of_key(scene: &SceneInput, body: &shapecraft_doc::Body, mesh: &Arc<Mesh>, chosen: &Chosen) -> u64 {
    let mut h = DefaultHasher::new();
    hash_scales(&mut h);
    body.id.hash(&mut h);
    Arc::as_ptr(mesh).hash(&mut h);
    scene.doc.item_shown(body.id).hash(&mut h);
    chosen.on(body.id).hash(&mut h);
    scene.hover.filter(|p| p.body() == Some(body.id)).hash(&mut h);
    scene.ghosts.iter().find(|(id, _)| *id == body.id).hash(&mut h);
    (scene.active_sketch.is_some(), scene.presentation, scene.show_edges, scene.show_hidden_edges, scene.display).hash(&mut h);
    (scene.colors.edge, scene.colors.selected, scene.colors.hover).hash(&mut h);
    h.finish()
}

/// How far an edge reaches from where it starts, in millimetres: a line's length, a circle's diameter.
fn extent(line: &[[f32; 3]]) -> f32 {
    let Some(first) = line.first() else { return 0.0 };
    let far = line.iter().map(|p| (0..3).map(|i| (p[i] - first[i]).powi(2)).sum::<f32>()).fold(0.0, f32::max);
    far.sqrt()
}

/// One body's edges, onto `out`: those of `mesh`, its own or a coarser copy of it.
pub(crate) fn edges_of(scene: &SceneInput, body: &shapecraft_doc::Body, mesh: &Mesh, chosen: &Chosen, out: &mut Vec<Segment>) {
    let c = &scene.colors;
    // The Visualize look draws no edges, only the outline of what's picked (a picked face isn't filled there).
    if scene.presentation {
        for (i, (line, &edge)) in mesh.edges.iter().zip(&mesh.edge_ids).enumerate() {
            // A picked body is outlined the same way, in its own look, so its colour and opacity
            // show while they're changed.
            let picked = chosen.edge(body.id, edge)
                || chosen.whole(body)
                || mesh.edge_faces.get(i).is_some_and(|ab| ab.iter().any(|f| *f != u32::MAX && chosen.face(body.id, *f)));
            if picked {
                for w in line.windows(2) {
                    let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
                    let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
                    out.push(Segment { a, b, color: c.selected, width: 2.0, overlay: false, clip: true, dash: None, extent: 0.0 });
                }
            }
        }
        return;
    }
    let selected_body = chosen.whole(body);
    let hovered_body = scene.hover == Some(Pick::Body { body: body.id });
    let hovered_face = match scene.hover {
        Some(Pick::Face { body: b, face }) if b == body.id => Some(face),
        _ => None,
    };
    let solid_view = scene.display.solid() && scene.active_sketch.is_none();
    // A coarser copy has the same edges, but not every corner of them.
    let smooth = HIDE_SMOOTH.with(std::cell::Cell::get).then(|| body.mesh.smooth_edges());
    // Lit edges go over the plain ones they meet.
    let mut lit = Vec::new();
    for (i, (line, &edge)) in mesh.edges.iter().zip(&mesh.edge_ids).enumerate() {
        let pick = Pick::Edge { body: body.id, edge };
        let around_hovered_face = hovered_face.is_some_and(|f| mesh.edge_faces.get(i).is_some_and(|ab| ab.contains(&f)));
        // Picked edges, the outline of picked faces and of a body hovered in the Items list also show faintly
        // where faces hide them (a pocket's floor, a body inside another), as the faces do in the renderer.
        let around_picked_face = mesh.edge_faces.get(i).is_some_and(|ab| ab.iter().any(|f| *f != u32::MAX && chosen.face(body.id, *f)));
        let through = if chosen.edge(body.id, edge) {
            Some((c.selected.with_alpha(150), 2.0))
        } else if around_picked_face {
            Some((c.selected.with_alpha(130), 1.0))
        } else if hovered_body {
            Some((c.hover.with_alpha(110), 1.0))
        } else {
            None
        };
        if let Some((color, width)) = through.filter(|_| solid_view) {
            for w in line.windows(2) {
                let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
                let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
                out.push(Segment { a, b, color, width, overlay: true, clip: true, dash: None, extent: 0.0 });
            }
        }
        let (color, width) = if chosen.edge(body.id, edge) {
            (c.selected, 2.0)
        } else if scene.hover == Some(pick) {
            (c.hover, 3.0)
        } else if around_hovered_face || hovered_body {
            // What's under the pointer is outlined in cyan.
            (c.hover, 3.0)
        } else if let Some((_, g)) = scene.ghosts.iter().find(|(id, _)| *id == body.id) {
            // Its edges show through it (and through what's in front).
            for w in line.windows(2) {
                let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
                let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
                out.push(Segment { a, b, color: g.with_alpha(200), width: 1.0, overlay: true, clip: true, dash: None, extent: 0.0 });
            }
            continue;
        } else if selected_body {
            // A selected body's own hidden edges stay hidden: it reads as one solid tinted body.
            (c.selected, 2.0)
        } else if scene.display.solid() {
            (c.edge, 1.0)
        } else {
            (PLAIN_WIRE, 1.0)
        };
        let highlighted = color != c.edge || !scene.display.solid();
        if !scene.show_edges && !highlighted {
            continue;
        }
        if (color == c.edge || color == PLAIN_WIRE) && smooth.is_some_and(|s| s.get(i) == Some(&true)) {
            continue;
        }
        // Without opaque faces every edge shows, so they go on top.
        let overlay = !scene.display.solid();
        if scene.show_hidden_edges && !overlay {
            // A faint copy on top shows the edges behind faces.
            for w in line.windows(2) {
                let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
                let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
                out.push(Segment { a, b, color: color.with_alpha(70), width: 0.75, overlay: true, clip: true, dash: None, extent: 0.0 });
            }
        }
        // Plain edges leave the view once they're tiny in it; a mesh's are bits of its outline, not edges of their own.
        let extent = if highlighted || body.is_mesh() { 0.0 } else { extent(line) };
        for w in line.windows(2) {
            let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
            let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
            let part = Segment { a, b, color, width, overlay, clip: true, dash: None, extent };
            if highlighted { lit.push(part) } else { out.push(part) }
        }
    }
    out.append(&mut lit);
}

#[cfg(test)]
pub(crate) fn build(scene: &SceneInput, camera: &Camera, size: DVec2) -> Built {
    build_with(scene, camera, size, &[], false)
}

pub(crate) fn build_with(
    scene: &SceneInput,
    camera: &Camera,
    size: DVec2,
    poses: &[(ItemId, glam::Mat4, f32, bool)],
    show_lights: bool,
) -> Built {
    let c = &scene.colors;
    let mut out = Built::default();
    let wpp = camera.world_per_pixel(size.y);

    if let Some(plane) = scene.grid.filter(|_| !scene.presentation) {
        let first = out.segments.len();
        grid(&mut out, plane, camera, wpp, c, scene.doc.units.scale(), scene.grid_step);
        if let Some(through) = sketch_through(scene, camera) {
            let lines = out.segments.split_off(first);
            let lit = c.background.linear()[0] < 0.5;
            for s in lines {
                let (color, share) = over_anything(s.color, c.background);
                if lit {
                    // Each line keeps a faint dark rim, which is what shows on a white face.
                    see_through(&mut out, &Segment { width: s.width + 1.0, ..s }, Rgba::hex(0x000000), 0.07, through);
                }
                see_through(&mut out, &s, color, share, through);
            }
        }
    }
    // Wireframe shows a mesh body by its outline: the edges between a triangle facing the camera and one
    // facing away, plus an open mesh's rim. A mesh body has no edges of its own.
    if scene.display == DisplayMode::Wireframe {
        let chosen = Chosen::of(scene.selection);
        for body in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
            let Some(f) = &body.facets else { continue };
            let color = if chosen.whole(body) { c.selected } else { PLAIN_WIRE };
            mesh_outline(&mut out, f, camera, color);
        }
        // An exact body's round faces show their outlines: they can't be picked.
        for body in scene.doc.bodies.iter().filter(|b| b.facets.is_none() && scene.doc.item_shown(b.id)) {
            let color = if chosen.whole(body) { c.selected } else { PLAIN_WIRE };
            silhouettes(&mut out, &body.mesh, camera, color);
        }
    }
    if scene.show_axes && !scene.presentation {
        let len = camera.distance * 50.0;
        // Bodies hide the axes; they only show through a selected body, which turns see-through, and while sketching.
        for (dir, col) in [(DVec3::X, c.axis_x), (DVec3::Y, c.axis_y), (DVec3::Z, c.axis_z)] {
            let axis =
                Segment { a: DVec3::ZERO, b: dir * len, color: col, width: 1.0, overlay: false, clip: false, dash: None, extent: 0.0 };
            if let Some(through) = sketch_through(scene, camera) {
                // While sketching they show over the bodies too: half of twice as strong a colour, so what they come to
                // on the background stays.
                see_through(&mut out, &axis, twice_off(col, c.background), 0.5, through);
            } else {
                out.segments.push(axis);
            }
        }
    }
    out.under_edges = out.segments.len();

    for sketch in &scene.doc.sketches {
        let active = scene.active_sketch == Some(sketch.id);
        if !active && !scene.doc.item_shown(sketch.id) {
            continue;
        }
        sketch_geometry(&mut out, scene, sketch, active, c, wpp);
    }

    for pl in scene.doc.planes.iter().filter(|p| scene.doc.item_shown(p.id)) {
        let pick = Pick::Plane { plane: pl.id };
        let tint = scene.tints.iter().find(|(id, _)| *id == pl.id).map(|(_, t)| *t);
        let (fill, edge) = if scene.selection.contains(&pick) {
            (c.selected.with_alpha(60), c.selected)
        } else if let Some(t) = tint {
            // A tool's new plane before Done, in the tool's own colour.
            (t, t.with_alpha(200))
        } else if scene.hover == Some(pick) {
            (c.plane_tile_hover, c.hover)
        } else {
            (c.plane_tile.with_alpha(40), c.plane_tile.with_alpha(170))
        };
        let [a, b, cc, d] = pl.corners();
        // A tool's pending plane shows through the bodies, as the origin's tiles do.
        let through = tint.is_some();
        out.fills.push(([a, b, cc], fill, through));
        out.fills.push(([a, cc, d], fill, through));
        for (p, q) in [(a, b), (b, cc), (cc, d), (d, a)] {
            out.segments.push(Segment { a: p, b: q, color: edge, width: 1.0, overlay: through, clip: false, dash: None, extent: 0.0 });
        }
    }

    for ax in scene.doc.axes.iter().filter(|a| scene.doc.item_shown(a.id)) {
        let pick = Pick::Axis { axis: ax.id };
        let (color, width) = if scene.selection.contains(&pick) {
            (c.selected, 3.0)
        } else if scene.hover == Some(pick) {
            (c.hover, 3.0)
        } else {
            (c.plane_tile.with_alpha(230), 1.0)
        };
        let (a, b) = ax.ends();
        out.segments.push(Segment { a, b, color, width, overlay: false, clip: false, dash: None, extent: 0.0 });
        out.dot(ax.origin, color, 5.75);
    }

    if show_lights && !scene.doc.lights.is_empty() {
        light_gizmos(&mut out, scene, c);
    }

    let v = &scene.doc.visual;
    if scene.presentation && scene.shadow > 0.0 && v.ground != shapecraft_doc::Ground::Off && v.object_shadow {
        // From below there's no floor to see them on.
        if let Some(z) = floor(scene, poses).filter(|z| above(camera, *z)) {
            cast_shadow(&mut out, scene, z, poses);
            contact_shadow(&mut out, scene, z, poses);
        }
    }

    for tile in scene.plane_tiles {
        let [a, b, cc, d] = tile.corners;
        // A plain fill, no outline on the background (as observed).
        let col = tile.picked.unwrap_or(if tile.hovered { c.origin_square_hover } else { c.plane_tile });
        // Tiles are pick targets, so they stay visible even inside or behind bodies.
        out.fills.push(([a, b, cc], col, true));
        out.fills.push(([a, cc, d], col, true));
        if tile.picked.is_none() {
            let color = c.origin_square_edge[usize::from(tile.hovered)];
            for (p, q) in [(a, b), (b, cc), (cc, d), (d, a)] {
                out.segments.push(Segment { a: p, b: q, color, width: 1.0, overlay: true, clip: false, dash: None, extent: 0.0 });
            }
        }
    }

    for o in scene.overlays {
        match o {
            Overlay::Line { a, b, color, width } => out.segments.push(Segment {
                a: *a,
                b: *b,
                color: *color,
                width: *width,
                overlay: true,
                clip: false,
                dash: None,
                extent: 0.0,
            }),
            Overlay::Cap { tris, color } => out.caps.extend(tris.iter().map(|t| (*t, *color))),
            Overlay::Edge { a, b, color, width } => out.segments.push(Segment {
                a: *a,
                b: *b,
                color: *color,
                width: *width,
                overlay: false,
                clip: false,
                dash: None,
                extent: 0.0,
            }),
            Overlay::Dot { p, color, size } => {
                out.dots.push(Dot { p: *p, color: *color, size: size.abs(), ring: if *size < 0.0 { 1.6 } else { 0.0 }, flat: false });
            }
            Overlay::PickedPoint { p, color, joined, locked } => {
                if !locked {
                    out.dots.push(Dot { p: *p, color: c.sketch_selected.with_alpha(SOFT), size: 17.5, ring: 0.0, flat: true });
                }
                let (size, ring) = if *joined { JOINED } else { (POINT, 0.0) };
                out.sketch_dot(*p, *color, size, ring, c);
            }
            Overlay::SketchPoint { p, color, size } => out.sketch_dot(*p, *color, *size, 0.0, c),
            Overlay::Point { p, color, size } => {
                out.dot(*p, c.background, size + 2.1);
                out.dot(*p, *color, *size);
            }
            Overlay::Fill { tris, color } => out.fills.extend(tris.iter().map(|t| (*t, *color, true))),
            Overlay::Paint { tris, color } => out.fills.extend(tris.iter().map(|t| (*t, *color, false))),
        }
    }
    out
}

/// A curve through the points as dashed lines over everything: the pattern starts and ends in the middle of a dash, and
/// runs on from piece to piece.
fn dashed(out: &mut Vec<Segment>, wpp: f64, points: &[DVec3], dash: Dash, color: Rgba, width: f32) {
    let period = f64::from(dash.period() * dash_scale()) * wpp;
    let length: f64 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    if length.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || period <= 0.0 {
        return;
    }
    let times = (length / period).round().max(1.0);
    let stretch = (length / (times * period)).clamp(0.5, 1.5);
    let mut run = 0.0;
    for w in points.windows(2) {
        let from = (run / (period * stretch)).fract() as f32;
        out.push(Segment {
            a: w[0],
            b: w[1],
            color,
            width,
            overlay: true,
            clip: false,
            dash: Some((dash, from, stretch as f32)),
            extent: 0.0,
        });
        run += w[0].distance(w[1]);
    }
}

/// How many pixels a point of a dashed line's pattern is.
pub(crate) fn dash_scale() -> f32 {
    pixel_scale() * line_scale()
}

/// The open sketch's points, in points across: a free end or a centre, a line's middle, and an end joined to another
/// curve with how thick its ring is.
const POINT: f32 = 5.5;
const MIDDLE: f32 = 4.5;
const JOINED: (f32, f32) = (7.5, 2.3);
/// How strong the soft disc under a picked point is.
const SOFT: u8 = 46;

fn sketch_geometry(out: &mut Built, scene: &SceneInput, sketch: &Sketch, active: bool, c: &SceneColors, wpp: f64) {
    let plane = sketch.plane;
    let bare = scene.bare && active;
    let dots = out.dots.len();
    for region in sketch.regions() {
        let pick = Pick::Region { sketch: sketch.id, region: region.index };
        // Fills blend in linear light: a picked region is the orange at 22% over the navy tint (#64420e on screen),
        // 74% while the pointer is on it (#ab7529), 12% while a box only proposes it.
        let color = if scene.selection.contains(&pick) {
            Some(c.selected_pre.with_alpha(if scene.boxing {
                31
            } else if scene.hover == Some(pick) {
                189
            } else {
                57
            }))
        } else if scene.hover == Some(pick) {
            Some(c.region_hover)
        } else {
            None
        };
        // Every closed region is tinted faint blue, in the sketch being edited too: a finished rectangle or circle
        // reads as a profile at once.
        let color = color.or((active || sketch.visible).then_some(c.region_tint)).filter(|_| !bare);
        if let Some(color) = color {
            for t in &region.triangles {
                out.fills.push(([plane.to_world(t[0]), plane.to_world(t[1]), plane.to_world(t[2])], color, true));
            }
        }
    }
    for (i, e) in sketch.entities.iter().enumerate() {
        let pick = Pick::SketchEntity { sketch: sketch.id, entity: i as u32 };
        let selected = scene.selection.contains(&pick);
        // Picked sketch elements are orange; just drawn ones stay blue (with an orange center point), as observed.
        let color = if selected && !scene.drawn.contains(&pick) {
            c.sketch_selected
        } else if scene.hover == Some(pick) || scene.hover == Some(Pick::Sketch { sketch: sketch.id }) {
            c.sketch_hover
        } else if active && scene.defined.get(i).copied().unwrap_or(false) {
            DEFINED
        } else {
            c.sketch_line
        };
        let point_color = if active && scene.defined.get(i).copied().unwrap_or(false) { DEFINED } else { c.sketch_point };
        // A locked point keeps its shape and turns green.
        let locked_color = |index: usize, color: Rgba| {
            if shapecraft_doc::constraints::locked_at(
                &sketch.entities,
                &sketch.constraints,
                shapecraft_doc::Element::Point { entity: i as u32, index: index as u32 },
            )
            .is_some()
            {
                DEFINED
            } else {
                color
            }
        };
        let width = if color == c.sketch_selected || color == c.sketch_hover { 2.0 } else { 1.5 };
        // Construction geometry is drawn dash and dot.
        let construction = sketch.construction.contains(&(i as u32));
        for outline in e.outlines() {
            let points: Vec<DVec3> = outline.iter().map(|p| plane.to_world(*p)).collect();
            // Sketch curves show through bodies (a sketch under a box shows through its sides).
            if construction {
                dashed(&mut out.segments, wpp, &points, Dash::DashDot, color, width);
                continue;
            }
            for w in points.windows(2) {
                out.segments.push(Segment { a: w[0], b: w[1], color, width, overlay: true, clip: false, dash: None, extent: 0.0 });
            }
        }
        if active && !bare {
            // As observed: a control spline keeps its control polygon up, dashed purple, with a dot on every pole (not
            // while Trim or Extend runs: there only the curves show, as observed).
            if let shapecraft_doc::SketchEntity::ControlSpline { poles } = e {
                let points: Vec<DVec3> = poles.iter().map(|p| plane.to_world(*p)).collect();
                dashed(&mut out.segments, wpp, &points, Dash::Dashes, Rgba::hex(0x8b5cf6), 1.0);
                for p in poles.iter().skip(1).take(poles.len().saturating_sub(2)) {
                    out.sketch_dot(plane.to_world(*p), c.sketch_point, POINT, 0.0, c);
                }
            }
            // 26.200 (s11-030/031): a line's free end is a dot, an end joined to another curve a hollow ring, and
            // its midpoint a small purple dot.
            if let shapecraft_doc::SketchEntity::Line { a, b } = *e {
                for (index, p) in [a, b].into_iter().enumerate() {
                    let joined = sketch.entities.iter().enumerate().any(|(j, o)| j != i && o.ends().iter().any(|q| q.distance(p) < 1e-7));
                    let (size, ring) = if joined { JOINED } else { (POINT, 0.0) };
                    out.sketch_dot(plane.to_world(p), locked_color(index, point_color), size, ring, c);
                }
                out.sketch_dot(plane.to_world((a + b) / 2.0), Rgba::hex(0xb266ff), MIDDLE, 0.0, c);
            } else if let shapecraft_doc::SketchEntity::Polygon { center, radius, sides, angle, .. } = *e {
                // Corners join two sides: rings, like joined line ends; the middle a dot.
                let corners = shapecraft_doc::SketchEntity::polygon_points(center, radius, sides, angle);
                for (k, (p, q)) in corners.iter().zip(corners.iter().cycle().skip(1)).enumerate() {
                    out.sketch_dot(plane.to_world(*p), locked_color(k + 1, point_color), JOINED.0, JOINED.1, c);
                    out.sketch_dot(plane.to_world(p.midpoint(*q)), Rgba::hex(0xb266ff), MIDDLE, 0.0, c);
                }
                out.sketch_dot(plane.to_world(center), locked_color(0, point_color), POINT, 0.0, c);
            } else {
                let own = shapecraft_doc::constraints::points(e);
                for p in key_points(e) {
                    let color = own.iter().position(|q| q.distance(p) < 1e-9).map_or(point_color, |index| locked_color(index, point_color));
                    out.sketch_dot(plane.to_world(p), color, POINT, 0.0, c);
                }
            }
            // A rectangle picked whole shows one orange point at its middle, with a soft ring, else a plain
            // one, which snaps (#86, as observed); other picked curves their own center point.
            if let Some(lp) = shapecraft_doc::rectangle_loop(&sketch.entities, i as u32) {
                if lp.iter().min() == Some(&(i as u32))
                    && let Some(f) = shapecraft_doc::rectangle_frame(&sketch.entities, lp)
                {
                    let [p0, _, p2, _] = f.corners();
                    let m = plane.to_world((p0 + p2) / 2.0);
                    if lp.iter().all(|&entity| scene.selection.contains(&Pick::SketchEntity { sketch: sketch.id, entity })) {
                        out.dots.push(Dot { p: m, color: c.selected_pre.with_alpha(SOFT), size: 17.5, ring: 0.0, flat: true });
                        out.sketch_dot(m, c.selected_pre, POINT, 0.0, c);
                    } else {
                        let el = shapecraft_doc::Element::Center { lines: lp };
                        let locked = shapecraft_doc::constraints::locked_at(&sketch.entities, &sketch.constraints, el).is_some();
                        out.sketch_dot(m, if locked { DEFINED } else { point_color }, POINT, 0.0, c);
                    }
                }
            } else if selected
                && !matches!(e, shapecraft_doc::SketchEntity::Line { .. })
                && let Some(center) = center_point(e)
            {
                out.sketch_dot(plane.to_world(center), c.selected_pre, POINT, 0.0, c);
            }
        }
    }
    if bare {
        out.dots.truncate(dots);
    }
}

fn key_points(e: &shapecraft_doc::SketchEntity) -> Vec<DVec2> {
    use shapecraft_doc::SketchEntity::*;
    match *e {
        Line { a, b } => vec![a, b, (a + b) / 2.0],
        Rectangle { min, max } => {
            let c = (min + max) / 2.0;
            vec![
                min,
                max,
                DVec2::new(min.x, max.y),
                DVec2::new(max.x, min.y),
                DVec2::new(c.x, min.y),
                DVec2::new(c.x, max.y),
                DVec2::new(min.x, c.y),
                DVec2::new(max.x, c.y),
                c,
            ]
        }
        Circle { center, .. } => vec![center],
        Polygon { center, radius, sides, angle, .. } => {
            let mut v = shapecraft_doc::SketchEntity::polygon_points(center, radius, sides, angle);
            v.push(center);
            v
        }
        Arc { a, mid, b } => vec![a, mid, b],
        Ellipse { center, .. } => vec![center],
        Spline { ref points } => points.clone(),
        // The curve passes through its first and last control points only.
        ControlSpline { ref poles } => poles.first().into_iter().chain(poles.last()).copied().collect(),
        Text { origin, .. } => vec![origin],
    }
}

fn center_point(e: &shapecraft_doc::SketchEntity) -> Option<DVec2> {
    use shapecraft_doc::SketchEntity::*;
    match *e {
        Rectangle { min, max } => Some((min + max) / 2.0),
        Circle { center, .. } => Some(center),
        Line { a, b } => Some((a + b) / 2.0),
        Polygon { center, .. } => Some(center),
        Arc { a, mid, b } => shapecraft_doc::circle_through(a, mid, b).map(|(c, _)| c),
        Ellipse { center, .. } => Some(center),
        Spline { .. } | ControlSpline { .. } | Text { .. } => None,
    }
}

/// A grid on the plane: minor lines at a step that keeps ~12 px spacing, major every 10.
/// The sketch grid's spacing at this zoom (world units per pixel): 1, 2·5 or 5 steps of ten.
pub fn grid_step(wpp: f64) -> f64 {
    grid_step_in(wpp, 1.0)
}

/// The grid's step in mm, a round number (1 or 5 times a power of ten) in the unit `per_unit` mm long: an inch
/// grid steps 0.05 in where a millimetre one steps 1 mm, a foot grid 0.005 ft.
pub fn grid_step_in(wpp: f64, per_unit: f64) -> f64 {
    let raw = (wpp * 14.0 / per_unit).max(1e-9);
    let mut step = 10f64.powf(raw.log10().ceil());
    if step / 2.0 >= raw {
        step /= 2.0;
    }
    step * per_unit
}

fn grid(out: &mut Built, plane: SketchPlane, camera: &Camera, wpp: f64, c: &SceneColors, per_unit: f64, locked: Option<f64>) {
    let step = locked.filter(|s| s.is_finite() && *s > 1e-9).unwrap_or_else(|| grid_step_in(wpp, per_unit));
    // A locked grid zoomed far out: minor lines closer than 2 px go, then major ones too (they'd be a grey wash).
    let minor = step / wpp.max(1e-12) >= 2.0;
    if !minor && step * 10.0 / wpp.max(1e-12) < 2.0 {
        return;
    }
    let center = plane.to_local(camera.target);
    let half = (camera.distance * 1.5).max(step * 10.0);
    let n = ((half / step).ceil() as i64).min(if minor { 400 } else { 4000 });
    let cx = (center.x / step).round() as i64;
    let cy = (center.y / step).round() as i64;
    for i in -n..=n {
        for (axis, k) in [(0, cx + i), (1, cy + i)] {
            let v = k as f64 * step;
            let major = k.rem_euclid(10) == 0;
            if !major && !minor {
                continue;
            }
            let (a, b) = if axis == 0 {
                (DVec2::new(v, (cy - n) as f64 * step), DVec2::new(v, (cy + n) as f64 * step))
            } else {
                (DVec2::new((cx - n) as f64 * step, v), DVec2::new((cx + n) as f64 * step, v))
            };
            out.segments.push(Segment {
                a: plane.to_world(a),
                b: plane.to_world(b),
                color: if major { c.grid_major } else { c.grid_minor },
                width: if major { 0.75 } else { 0.5 },
                overlay: false,
                clip: false,
                dash: None,
                extent: 0.0,
            });
        }
    }
}

/// While sketching, the grid and the axes show over every body: in full on what lies on the sketch plane or behind it, and
/// this much of that on what's in front of it (all of it seen square on). `None` when not sketching.
fn sketch_through(scene: &SceneInput, camera: &Camera) -> Option<f32> {
    let active = scene.active_sketch.filter(|_| !scene.presentation && scene.display.solid())?;
    Some(if square_on(scene.doc.sketch(active)?.plane, camera) { 1.0 } else { 0.8 })
}

/// A line's colour as white (or black) and how much of it, so it comes to that colour on the background and shifts
/// whatever else it crosses the same way.
fn over_anything(line: Rgba, background: Rgba) -> (Rgba, f32) {
    let (l, b) = (line.linear()[0], background.linear()[0]);
    if l >= b { (Rgba::hex(0xffffff), (l - b) / (1.0 - b).max(1e-3)) } else { (Rgba::hex(0x000000), 1.0 - l / b.max(1e-3)) }
}

/// The colour that comes to `line` when half of it covers the background.
fn twice_off(line: Rgba, background: Rgba) -> Rgba {
    let (l, b) = (line.linear(), background.linear());
    let part = |i: usize| {
        let v = (2.0 * l[i] - b[i]).clamp(0.0, 1.0);
        let shown = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (shown * 255.0).round() as u8
    };
    Rgba(part(0), part(1), part(2), 255)
}

/// Adds a line that shows over everything: `share` of `color` where nothing in front hides it, `through` of that where
/// something does.
fn see_through(out: &mut Built, line: &Segment, color: Rgba, share: f32, through: f32) {
    let over = share * through;
    let alpha = |a: f32| color.with_alpha((a * 255.0).round() as u8);
    if through < 1.0 {
        out.segments.push(Segment { color: alpha((share - over) / (1.0 - over)), overlay: false, ..*line });
    }
    out.segments.push(Segment { color: alpha(over), overlay: true, ..*line });
}

/// Draws translucent/sketch-style 3D helper gizmos for placeable scene lights.
/// Shown in Modeling mode, or in Visualization only when selected or hovered.
fn light_gizmos(out: &mut Built, scene: &SceneInput, c: &SceneColors) {
    use shapecraft_doc::LightKind;
    for l in &scene.doc.lights {
        if !l.valid() {
            continue;
        }
        let pick = Pick::Light { light: l.id };
        let selected = scene.selection.contains(&pick);
        let hovered = scene.hover == Some(pick);
        if scene.presentation && !selected && !hovered {
            continue;
        }
        let active = scene.doc.item_shown(l.id);
        let rgb = l.color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        let tint = if !active {
            Rgba(128, 128, 134, 150)
        } else if selected {
            c.selected
        } else if hovered {
            c.hover
        } else {
            Rgba(rgb[0].max(110), rgb[1].max(110), rgb[2].max(110), 210)
        };
        let fill_col = if active { Rgba(rgb[0], rgb[1], rgb[2], if selected { 55 } else { 32 }) } else { Rgba(120, 120, 126, 20) };
        let width = if selected || hovered { 2.0 } else { 1.3 };
        let (right, up, fwd) = l.frame();
        let pos = l.position;
        let overlay = selected || hovered;

        let mut push_seg = |a: DVec3, b: DVec3, col: Rgba, w: f32, dash: Option<(Dash, f32, f32)>| {
            out.segments.push(Segment { a, b, color: col, width: w, overlay, clip: false, dash, extent: 0.0 });
        };

        let segs = 28usize;
        match l.kind {
            LightKind::Panel => {
                let (hw, hh) = (l.width * 0.5, l.height * 0.5);
                let p0 = pos - right * hw - up * hh;
                let p1 = pos + right * hw - up * hh;
                let p2 = pos + right * hw + up * hh;
                let p3 = pos - right * hw + up * hh;
                out.fills.push(([p0, p1, p2], fill_col, overlay));
                out.fills.push(([p0, p2, p3], fill_col, overlay));
                for (a, b) in [(p0, p1), (p1, p2), (p2, p3), (p3, p0)] {
                    push_seg(a, b, tint, width, None);
                }
                // Crosshair + short directional ticks on the glowing front side.
                let tick = fwd * (hw.min(hh) * 0.45).max(6.0);
                for corner in [p0, p1, p2, p3] {
                    push_seg(corner, corner + tick, tint.with_alpha(150), 1.0, None);
                }
            }
            LightKind::Spot => {
                let r = (l.width * 0.5).max(3.0);
                let ring = |center: DVec3, rad: f64, k: usize| {
                    let a = std::f64::consts::TAU * k as f64 / segs as f64;
                    center + (right * a.cos() + up * a.sin()) * rad
                };
                for k in 0..segs {
                    let (a, b) = (ring(pos, r, k), ring(pos, r, k + 1));
                    push_seg(a, b, tint, width, None);
                    out.fills.push(([pos, a, b], fill_col, overlay));
                }
                // Cone wireframe flaring out along the spread angle.
                let cone_len = (l.target_distance() * 0.45).clamp(15.0, l.target_distance());
                let half_ang = (l.spread * 0.5).clamp(2.0, 82.0).to_radians();
                let cone_r = r + cone_len * half_ang.tan();
                let cone_c = pos + fwd * cone_len;
                for k in 0..segs {
                    push_seg(ring(cone_c, cone_r, k), ring(cone_c, cone_r, k + 1), tint.with_alpha(130), 1.0, None);
                }
                for k in [0, segs / 4, segs / 2, (3 * segs) / 4] {
                    push_seg(ring(pos, r, k), ring(cone_c, cone_r, k), tint.with_alpha(150), 1.0, None);
                }
            }
            LightKind::Tube => {
                let (hl, r) = (l.width * 0.5, (l.height * 0.5).max(1.5));
                let c0 = pos - right * hl;
                let c1 = pos + right * hl;
                let cap = |c: DVec3, k: usize| {
                    let a = std::f64::consts::TAU * k as f64 / segs as f64;
                    c + (up * a.cos() + fwd * a.sin()) * r
                };
                for k in 0..segs {
                    push_seg(cap(c0, k), cap(c0, k + 1), tint, width, None);
                    push_seg(cap(c1, k), cap(c1, k + 1), tint, width, None);
                }
                for k in [0, segs / 4, segs / 2, (3 * segs) / 4] {
                    push_seg(cap(c0, k), cap(c1, k), tint, width, None);
                }
            }
            LightKind::Bulb => {
                let r = (l.width * 0.5).max(4.0);
                let axes = [(DVec3::X, DVec3::Y), (DVec3::X, DVec3::Z), (DVec3::Y, DVec3::Z)];
                for (u, v) in axes {
                    for k in 0..segs {
                        let a0 = std::f64::consts::TAU * k as f64 / segs as f64;
                        let a1 = std::f64::consts::TAU * (k + 1) as f64 / segs as f64;
                        push_seg(pos + (u * a0.cos() + v * a0.sin()) * r, pos + (u * a1.cos() + v * a1.sin()) * r, tint, width, None);
                    }
                }
            }
        }
        // Center dot + directional aim line to target dot (for Panel, Spot, Tube).
        if l.kind.directional() && (selected || hovered) {
            push_seg(pos, l.target, tint.with_alpha(180), 1.2, Some((Dash::Dashes, 0.0, 1.0)));
        }
        out.dot(pos, tint, if selected { 8.0 } else { 6.0 });
        if l.kind.directional() && (selected || hovered) {
            out.dot(l.target, Rgba(255, 210, 90, 240), 7.5);
        }
    }
}

fn body_model_d(poses: &[(ItemId, glam::Mat4, f32, bool)], id: ItemId) -> Option<(glam::DMat4, bool)> {
    poses.iter().find(|(b, ..)| *b == id).map(|(_, m, _, vis)| (m.as_dmat4(), *vis))
}

/// The floor the shadow falls on: under the lowest body, or the XY plane.
pub(crate) fn floor(scene: &SceneInput, poses: &[(ItemId, glam::Mat4, f32, bool)]) -> Option<f64> {
    let mut low = f64::INFINITY;
    for b in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
        let (mat, vis) = body_model_d(poses, b.id).unwrap_or((glam::DMat4::IDENTITY, true));
        if !vis {
            continue;
        }
        let identity = mat == glam::DMat4::IDENTITY;
        for p in &b.mesh.positions {
            let z = if identity { f64::from(p[2]) } else { mat.transform_point3(DVec3::from(p.map(f64::from))).z };
            low = low.min(z);
        }
    }
    if !low.is_finite() {
        return None;
    }
    match scene.doc.visual.ground {
        shapecraft_doc::Ground::Xy => Some(0.0),
        _ => Some(low),
    }
}

pub(crate) fn above(camera: &Camera, z: f64) -> bool {
    if camera.is_ortho() { camera.back().z > 0.0 } else { camera.eye().z > z }
}

/// Whether some of a body stands over the floor, and whether some of it lies under. With the XY plane as the floor, a
/// table below it casts no shadow and what goes through it casts that of the part above.
fn over_floor(mesh: &shapecraft_kernel::Mesh, z: f64) -> (bool, bool) {
    let slack = 1e-4 * (1.0 + z.abs());
    mesh.bounds().map_or((false, false), |(lo, hi)| (f64::from(hi[2]) > z + slack, f64::from(lo[2]) < z - slack))
}

/// How solid what's in front of the sketch plane is drawn when it's seen at an angle (measured: 80%, on screen values).
const SKETCH_VEIL: f32 = 0.8;

fn square_on(plane: SketchPlane, camera: &Camera) -> bool {
    camera.back().dot(plane.normal()).abs() > 0.99999
}

/// While sketching: the sketch plane (its normal on the viewer's side, and its offset), and how solid what's in front of
/// it is drawn (0 where nothing is dimmed) with the background that shows through. Otherwise only the background.
pub(crate) fn sketch_look(scene: &SceneInput, camera: &Camera) -> ([f32; 4], [f32; 4]) {
    let Rgba(r, g, b, _) = scene.colors.background;
    let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.0);
    let Some(plane) = scene.active_sketch.and_then(|id| scene.doc.sketch(id)).map(|s| s.plane) else {
        return ([0.0; 4], [0.0, r, g, b]);
    };
    let n = plane.normal();
    let n = if camera.back().dot(n) < 0.0 { -n } else { n };
    let dims = !scene.presentation && scene.display.solid();
    let veil = if !dims {
        0.0
    } else if square_on(plane, camera) {
        1.0
    } else {
        SKETCH_VEIL
    };
    ([n.x as f32, n.y as f32, n.z as f32, n.dot(plane.origin) as f32], [veil, r, g, b])
}

/// The bodies' shadow cast by the environment's light onto the floor (as observed it turns with Light Rotation and
/// shortens as the sun climbs).
fn cast_shadow(out: &mut Built, scene: &SceneInput, floor: f64, poses: &[(ItemId, glam::Mat4, f32, bool)]) {
    let l = scene.doc.visual.light_dir();
    if l.z < 1e-3 {
        return;
    }
    // A softer light leaves a lighter shadow.
    let soft = 1.0 - 0.65 * scene.doc.visual.light_softness as f32;
    let k = 1.0 - (scene.shadow * 0.9 * soft).clamp(0.0, 1.0);
    out.shade = if scene.doc.visual.panorama().is_some() {
        1.0 - (1.0 - k) * 0.75
    } else {
        // `k` of the floor's colour as it shows on screen.
        let Rgba(r, g, b, _) = scene.backdrop;
        let dark = |c: u8| (c as f32 * k) as u8;
        let sum = |c: Rgba| c.linear()[..3].iter().sum::<f32>();
        let lit = sum(scene.backdrop);
        if lit > 0.0 { sum(Rgba(dark(r), dark(g), dark(b), 255)) / lit } else { k }
    };
    let drop = |p: DVec3| p - l * ((p.z - floor) / l.z);
    for body in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
        let (mat, vis) = body_model_d(poses, body.id).unwrap_or((glam::DMat4::IDENTITY, true));
        if !vis {
            continue;
        }
        let identity = mat == glam::DMat4::IDENTITY;
        let m = &body.mesh;
        let (over, under) = if identity { over_floor(m, floor) } else { (true, true) };
        if !over {
            continue;
        }
        for t in m.indices.as_chunks::<3>().0 {
            let (Some(a), Some(b), Some(c)) =
                (m.positions.get(t[0] as usize), m.positions.get(t[1] as usize), m.positions.get(t[2] as usize))
            else {
                continue;
            };
            // Only the triangles that face the light: together they cover the shadow.
            let tri = [*a, *b, *c].map(|p| {
                let v = DVec3::from(p.map(f64::from));
                if identity { v } else { mat.transform_point3(v) }
            });
            if (tri[1] - tri[0]).cross(tri[2] - tri[0]).dot(l) <= 0.0 {
                continue;
            }
            if !under || tri.iter().all(|p| p.z >= floor) {
                out.shadows.push(tri.map(drop));
                continue;
            }
            // What's left of it above the floor: nothing, a triangle or a four-sided piece.
            let mut kept: Vec<DVec3> = Vec::with_capacity(4);
            for i in 0..3 {
                let (p, q) = (tri[i], tri[(i + 1) % 3]);
                if p.z >= floor {
                    kept.push(p);
                }
                if (p.z >= floor) != (q.z >= floor) {
                    kept.push(p.lerp(q, ((floor - p.z) / (q.z - p.z)).clamp(0.0, 1.0)));
                }
            }
            for i in 2..kept.len() {
                out.shadows.push([kept[0], kept[i - 1], kept[i]].map(drop));
            }
        }
    }
}

/// A soft shadow on the floor under the visible bodies, rings fading out from the middle (Visualization).
fn contact_shadow(out: &mut Built, scene: &SceneInput, z: f64, poses: &[(ItemId, glam::Mat4, f32, bool)]) {
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for b in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
        let (mat, vis) = body_model_d(poses, b.id).unwrap_or((glam::DMat4::IDENTITY, true));
        if !vis {
            continue;
        }
        let identity = mat == glam::DMat4::IDENTITY;
        let (over, under) = if identity { over_floor(&b.mesh, z) } else { (true, true) };
        if !over {
            continue;
        }
        for p in &b.mesh.positions {
            let p = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
            let p = if identity { p } else { mat.transform_point3(p) };
            if !under || p.z >= z {
                min = min.min(p);
                max = max.max(p);
            }
        }
    }
    if !min.is_finite() {
        return;
    }
    let c = DVec3::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0, z - (max - min).max_element() * 1e-3);
    let half = DVec2::new((max.x - min.x) / 2.0, (max.y - min.y) / 2.0);
    let spread = half.max_element() * 0.35 + 1e-6;
    let rings = 10;
    let segs = 48;
    let point = |k: f64, t: f64| c + DVec3::new((half.x + spread * k) * t.cos(), (half.y + spread * k) * t.sin(), 0.0);
    for ring in 0..rings {
        let (k0, k1) = (ring as f64 / rings as f64, (ring + 1) as f64 / rings as f64);
        // Alpha falls off towards the rim; each ring is its own band.
        let a = (scene.shadow * 0.5 * (1.0 - k1 as f32).powf(1.6) * 255.0).clamp(0.0, 255.0) as u8;
        let col = Rgba(0, 0, 0, a);
        for s in 0..segs {
            let (t0, t1) = (s as f64 / segs as f64 * std::f64::consts::TAU, (s + 1) as f64 / segs as f64 * std::f64::consts::TAU);
            if ring == 0 {
                let inner = Rgba(0, 0, 0, (scene.shadow * 0.5 * 255.0).clamp(0.0, 255.0) as u8);
                out.fills.push(([c, point(0.0, t0), point(0.0, t1)], inner, false));
            }
            out.fills.push(([point(k0, t0), point(k1, t0), point(k1, t1)], col, false));
            out.fills.push(([point(k0, t0), point(k1, t1), point(k0, t1)], col, false));
        }
    }
}

/// The selection by body, made once a frame: asking each body in turn whether it is picked would otherwise go
/// through the whole selection every time (with a couple of thousand bodies picked, millions of looks a frame).
pub(crate) struct Chosen {
    bodies: std::collections::HashSet<ItemId>,
    faces: std::collections::HashMap<ItemId, std::collections::HashSet<u32>>,
    edges: std::collections::HashMap<ItemId, std::collections::HashSet<u32>>,
    /// The picks on each body, summed up (in any order) to one number.
    on: std::collections::HashMap<ItemId, u64>,
}

impl Chosen {
    pub(crate) fn of(selection: &[Pick]) -> Self {
        let mut chosen =
            Chosen { bodies: Default::default(), faces: Default::default(), edges: Default::default(), on: Default::default() };
        for pick in selection {
            match *pick {
                Pick::Body { body } => {
                    chosen.bodies.insert(body);
                }
                Pick::Face { body, face } => {
                    chosen.faces.entry(body).or_default().insert(face);
                }
                Pick::Edge { body, edge } => {
                    chosen.edges.entry(body).or_default().insert(edge);
                }
                _ => {}
            }
            if let Some(body) = pick.body() {
                let mut h = DefaultHasher::new();
                pick.hash(&mut h);
                let sum = chosen.on.entry(body).or_default();
                *sum = sum.wrapping_add(h.finish());
            }
        }
        chosen
    }

    fn face(&self, body: ItemId, face: u32) -> bool {
        self.faces.get(&body).is_some_and(|f| f.contains(&face))
    }

    fn edge(&self, body: ItemId, edge: u32) -> bool {
        self.edges.get(&body).is_some_and(|e| e.contains(&edge))
    }

    /// The picks on a body as one number (0 with none), for a key.
    fn on(&self, body: ItemId) -> u64 {
        self.on.get(&body).copied().unwrap_or(0)
    }

    /// The whole body is selected: the body itself, or every one of its faces (Shell and the like select them all).
    pub(crate) fn whole(&self, body: &shapecraft_doc::Body) -> bool {
        if self.bodies.contains(&body.id) {
            return true;
        }
        let Some(picked) = self.faces.get(&body.id) else { return false };
        let mut faces = body.mesh.triangle_faces.clone();
        faces.sort_unstable();
        faces.dedup();
        picked.len() >= faces.len() && faces.iter().all(|f| picked.contains(f))
    }
}

/// A mesh body's outline as seen by `camera`.
/// More triangles than this and a body goes without its outlines (they're found anew for every view).
const SILHOUETTE_TRIANGLES: usize = 600_000;

/// Where a body's round faces turn away from the viewer: across each triangle whose corners' normals disagree on it, the
/// line along which the normal is square to the view.
fn silhouettes(out: &mut Built, mesh: &Mesh, camera: &Camera, color: Rgba) {
    if mesh.indices.len() / 3 > SILHOUETTE_TRIANGLES {
        return;
    }
    let (eye, back) = (camera.eye(), camera.back());
    let ortho = camera.ortho_amount() > 0.5;
    let facing: Vec<f32> = mesh
        .positions
        .iter()
        .zip(&mesh.normals)
        .map(|(p, n)| {
            let toward = if ortho { back } else { eye - DVec3::from(p.map(f64::from)) };
            DVec3::from(n.map(f64::from)).dot(toward.normalize_or_zero()) as f32
        })
        .collect();
    for t in mesh.indices.as_chunks::<3>().0 {
        let Some(f) = t.iter().map(|i| facing.get(*i as usize).copied()).collect::<Option<Vec<f32>>>() else { continue };
        if f.iter().all(|x| *x >= 0.0) || f.iter().all(|x| *x <= 0.0) {
            continue;
        }
        let mut ends = [DVec3::ZERO; 2];
        let mut found = 0;
        for k in 0..3 {
            let (i, j) = (k, (k + 1) % 3);
            if f[i] * f[j] < 0.0 && found < 2 {
                let at = |m: usize| DVec3::from(mesh.positions[t[m] as usize].map(f64::from));
                ends[found] = at(i).lerp(at(j), f64::from(f[i] / (f[i] - f[j])));
                found += 1;
            }
        }
        // Through a corner exactly: from that corner to the crossing facing it.
        if found == 1
            && let Some(k) = (0..3).find(|k| f[*k] == 0.0)
        {
            ends[1] = DVec3::from(mesh.positions[t[k] as usize].map(f64::from));
            found = 2;
        }
        if found == 2 {
            out.segments.push(Segment { a: ends[0], b: ends[1], color, width: 1.2, overlay: true, clip: true, dash: None, extent: 0.0 });
        }
    }
}

fn mesh_outline(out: &mut Built, f: &shapecraft_doc::Facets, camera: &Camera, color: Rgba) {
    let eye = camera.eye();
    let back = camera.back();
    let ortho = camera.ortho_amount() > 0.5;
    let facing: Vec<bool> = f
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| f.points[i as usize]);
            let n = (b - a).cross(c - a);
            let toward = if ortho { back } else { eye - a };
            n.dot(toward) > 0.0
        })
        .collect();
    let mut edges: std::collections::HashMap<(u32, u32), (u32, bool)> = std::collections::HashMap::with_capacity(f.triangles.len() * 2);
    for (t, tri) in f.triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            let e = edges.entry((a.min(b), a.max(b))).or_insert((0, facing[t]));
            e.0 += 1;
            if e.1 != facing[t] {
                e.1 = !e.1;
                e.0 += 100;
            }
        }
    }
    for (&(a, b), &(n, _)) in &edges {
        // Shared by one triangle (an open rim) or by a front and a back one (the silhouette).
        if n == 1 || n >= 100 {
            out.segments.push(Segment {
                a: f.points[a as usize],
                b: f.points[b as usize],
                color,
                width: 1.2,
                overlay: true,
                clip: true,
                dash: None,
                extent: 0.0,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapecraft_doc::SketchEntity;

    /// A scene with the sketch being edited and nothing else in view.
    fn scene_of<'a>(doc: &'a Document, sketch: ItemId, selection: &'a [Pick]) -> SceneInput<'a> {
        SceneInput {
            doc,
            selection,
            hover: None,
            active_sketch: Some(sketch),
            plane_tiles: &[],
            overlays: &[],
            colors: SceneColors::default(),
            show_axes: false,
            show_edges: true,
            show_hidden_edges: false,
            show_decals: false,
            grid: None,
            grid_step: None,
            display: Default::default(),
            section: None,
            presentation: false,
            backdrop: Rgba::hex(0x101010),
            shadow: 0.0,
            ghosts: &[],
            tints: &[],
            drawn: &[],
            defined: &[],
            boxing: false,
            bare: false,
        }
    }

    /// Lock Grid Size: the grid keeps the locked spacing whatever the zoom; zoomed so far out that its lines would
    /// be under 2 px apart, the minor ones go (Damonte, Discord).
    #[test]
    fn a_locked_grid_keeps_its_spacing() {
        let mut doc = shapecraft_doc::Document::new("t");
        let id = doc.alloc_id();
        doc.sketches.push(Sketch::new(id, "S".into(), SketchPlane::XY, None));
        let size = DVec2::new(800.0, 600.0);
        let spacing = |distance: f64, locked: Option<f64>| {
            let camera = Camera::standard(crate::StandardView::Top, DVec3::ZERO, distance);
            let scene = SceneInput { grid: Some(SketchPlane::XY), grid_step: locked, ..scene_of(&doc, id, &[]) };
            let mut xs: Vec<f64> =
                build(&scene, &camera, size).segments.iter().filter(|s| (s.a.x - s.b.x).abs() < 1e-9).map(|s| s.a.x).collect();
            xs.sort_by(f64::total_cmp);
            xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            xs.windows(2).map(|w| w[1] - w[0]).fold(f64::INFINITY, f64::min)
        };
        // The distance at which a pixel is `w` mm.
        let at = |w: f64| w / Camera::standard(crate::StandardView::Top, DVec3::ZERO, 1.0).world_per_pixel(size.y);
        assert!(spacing(at(1.0), None) > 5.0, "unlocked, zoomed out: a coarser grid");
        assert!((spacing(at(1.0), Some(5.0)) - 5.0).abs() < 1e-9, "locked at 5 mm: 5 mm apart");
        assert!((spacing(at(0.02), Some(5.0)) - 5.0).abs() < 1e-9, "zoomed in, still 5 mm");
        assert!((spacing(at(1.0), Some(1.0)) - 10.0).abs() < 1e-9, "1 mm under 2 px: only the major lines");
        assert!(spacing(at(10.0), Some(1.0)).is_infinite(), "even those under 2 px: no grid");
    }

    /// A sketch of the given lines, open for editing, with the points in `locks` locked.
    fn locked_doc(lines: &[(DVec2, DVec2)], locks: &[(u32, u32, DVec2)]) -> (Document, ItemId) {
        let mut doc = shapecraft_doc::Document::new("t");
        let id = doc.alloc_id();
        let mut sk = Sketch::new(id, "S".into(), SketchPlane::XY, None);
        sk.entities = lines.iter().map(|&(a, b)| SketchEntity::Line { a, b }).collect();
        sk.constraints = locks
            .iter()
            .map(|&(entity, index, at)| shapecraft_doc::Constraint::LockPoint { a: shapecraft_doc::Element::Point { entity, index }, at })
            .collect();
        doc.sketches.push(sk);
        (doc, id)
    }

    fn dots_at(built: &Built, at: DVec2) -> Vec<Dot> {
        built.dots.iter().filter(|d| d.p.distance(DVec3::new(at.x, at.y, 0.0)) < 1e-9).copied().collect()
    }

    fn built_of(scene: &SceneInput) -> Built {
        build(scene, &Camera::standard(crate::StandardView::Top, DVec3::ZERO, 50.0), DVec2::new(800.0, 600.0))
    }

    #[test]
    fn a_locked_free_end_is_a_green_dot() {
        let (a, b) = (DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0));
        let (doc, id) = locked_doc(&[(a, b)], &[(0, 0, a)]);
        let c = SceneColors::default();
        let built = built_of(&scene_of(&doc, id, &[]));
        let locked = dots_at(&built, a);
        assert!(locked.iter().any(|d| d.color == DEFINED && d.size == POINT && d.ring == 0.0), "{locked:?}");
        let free = dots_at(&built, b);
        assert!(free.iter().any(|d| d.color == c.sketch_point), "{free:?}");
    }

    #[test]
    fn a_locked_joined_corner_is_a_green_ring() {
        let (a, m, b) = (DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(10.0, 10.0));
        let (doc, id) = locked_doc(&[(a, m), (m, b)], &[(0, 1, m)]);
        let built = built_of(&scene_of(&doc, id, &[]));
        let at = dots_at(&built, m);
        assert!(at.iter().any(|d| d.color == DEFINED && d.size == JOINED.0 && d.ring == JOINED.1), "{at:?}");
    }

    #[test]
    fn a_selected_locked_point_has_no_halo() {
        let (a, b) = (DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0));
        let (doc, id) = locked_doc(&[(a, b)], &[(0, 0, a)]);
        let orange = Rgba::hex(0xfaa84b);
        let overlays =
            |p: DVec2, locked: bool| vec![Overlay::PickedPoint { p: DVec3::new(p.x, p.y, 0.0), color: orange, joined: false, locked }];
        let halo = |built: &Built, p: DVec2| dots_at(built, p).iter().any(|d| d.flat && d.color.3 == SOFT);
        let o = overlays(a, true);
        let built = built_of(&SceneInput { overlays: &o, ..scene_of(&doc, id, &[]) });
        assert!(dots_at(&built, a).iter().any(|d| d.color == orange), "orange dot");
        assert!(!halo(&built, a), "no halo on a locked point");
        let o = overlays(b, false);
        let built = built_of(&SceneInput { overlays: &o, ..scene_of(&doc, id, &[]) });
        assert!(halo(&built, b), "a free point keeps its halo");
    }

    /// A circle is many short pieces: each takes the pattern up where the one before it stopped.
    #[test]
    fn dashes_run_on_round_a_circle() {
        let mut doc = shapecraft_doc::Document::new("t");
        let id = doc.alloc_id();
        let mut sk = Sketch::new(id, "S".into(), SketchPlane::XY, None);
        sk.entities = vec![SketchEntity::Circle { center: DVec2::new(3.0, 2.0), radius: 10.0 }];
        sk.construction.insert(0);
        doc.sketches.push(sk);
        let camera = Camera::standard(crate::StandardView::Top, DVec3::ZERO, 50.0);
        let size = DVec2::new(800.0, 600.0);
        let built = build(&scene_of(&doc, id, &[]), &camera, size);
        let dashed: Vec<(&Segment, f32, f32)> = built
            .segments
            .iter()
            .map(|s| match s.dash {
                Some((Dash::DashDot, from, stretch)) => (s, from, stretch),
                other => panic!("drawn with {other:?}"),
            })
            .collect();
        assert!(dashed.len() >= 16);
        assert_eq!(dashed[0].1, 0.0);
        let wpp = camera.world_per_pixel(size.y);
        let part = |(s, from, stretch): (&Segment, f32, f32)| from + (s.a.distance(s.b) / wpp) as f32 / (Dash::DashDot.period() * stretch);
        for w in dashed.windows(2) {
            let off = (part(w[0]) - w[1].1).rem_euclid(1.0);
            assert!(off.min(1.0 - off) < 0.001, "{:?} then {}", w[0], w[1].1);
        }
        // Whole patterns all the way round: it ends where it starts.
        let off = part(dashed[dashed.len() - 1]).rem_euclid(1.0);
        assert!(off.min(1.0 - off) < 0.001, "{off}");
    }

    /// One side picked leaves a rectangle's middle a plain point; the whole rectangle picked turns it orange.
    #[test]
    fn the_middle_dot_is_orange_only_for_a_whole_rectangle() {
        let mut doc = shapecraft_doc::Document::new("t");
        let id = doc.alloc_id();
        let mut sk = Sketch::new(id, "S".into(), SketchPlane::XY, None);
        sk.entities = SketchEntity::rectangle_lines(DVec2::ZERO, DVec2::new(10.0, 6.0)).to_vec();
        doc.sketches.push(sk);
        let camera = Camera::standard(crate::StandardView::Top, DVec3::ZERO, 50.0);
        let colors = SceneColors::default();
        let middle = |selection: &[Pick]| -> Vec<Rgba> {
            let scene = scene_of(&doc, id, selection);
            let at = DVec3::new(5.0, 3.0, 0.0);
            build(&scene, &camera, DVec2::new(800.0, 600.0))
                .dots
                .iter()
                .filter(|d| d.p.distance(at) < 1e-9)
                .map(|d| d.color)
                .filter(|col| *col != colors.background)
                .collect()
        };
        let sides: Vec<Pick> = (0..4).map(|entity| Pick::SketchEntity { sketch: id, entity }).collect();
        assert_eq!(middle(&[]), [colors.sketch_point], "nothing picked");
        for side in &sides {
            assert_eq!(middle(&[*side]), [colors.sketch_point], "{side:?}");
        }
        assert_eq!(middle(&sides), [colors.selected_pre.with_alpha(SOFT), colors.selected_pre], "the whole rectangle");
    }

    /// A quarter round between two flats: the lines where they meet it are smooth, the flats' far ends aren't.
    #[test]
    fn smooth_edges_can_be_left_out() {
        let (z0, z1) = (0.0f32, 5.0f32);
        let mut m = Mesh::default();
        // Three walls seen from above, with the normals at their ends: a flat, a round and a flat turned 90°.
        for (face, (a, b, na, nb)) in [
            ([-5.0, 0.0], [0.0, 0.0], [0.0, -1.0], [0.0, -1.0]),
            ([0.0, 0.0], [2.0, 2.0], [0.02, -1.0], [1.0, 0.0]),
            ([2.0, 2.0], [2.0, 7.0], [1.0, 0.0], [1.0, 0.0]),
        ]
        .into_iter()
        .enumerate()
        {
            let first = m.positions.len() as u32;
            for (p, n, z) in [(a, na, z0), (b, nb, z0), (b, nb, z1), (a, na, z1)] {
                m.positions.push([p[0], p[1], z]);
                m.normals.push([n[0], n[1], 0.0]);
            }
            m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
            m.triangle_faces.extend([face as u32; 2]);
        }
        // A floor under them, square to all three.
        for (k, p) in [[-5.0, 0.0], [0.0, 0.0], [2.0, 2.0]].into_iter().enumerate() {
            m.positions.push([p[0], p[1], z0]);
            m.normals.push([0.0, 0.0, -1.0]);
            m.indices.push(12 + k as u32);
        }
        m.triangle_faces.push(3);
        let up = |x: f32, y: f32| vec![[x, y, z0], [x, y, z1]];
        m.edges = vec![up(0.0, 0.0), up(2.0, 2.0), up(2.0, 7.0), vec![[-5.0, 0.0, z0], [0.0, 0.0, z0]], up(0.0, 0.0)];
        m.edge_ids = vec![0, 1, 2, 3, 4];
        m.edge_faces = vec![[0, 1], [1, 2], [2, u32::MAX], [0, 3], [0, 2]];
        assert_eq!(m.smooth_edges(), [true, true, false, false, false]);

        let mut doc = Document::new("t");
        doc.bodies.push(shapecraft_doc::Body {
            id: ItemId(1),
            name: "Body 01".into(),
            shape: shapecraft_kernel::Shape::new(NoShape),
            mesh: Arc::new(m),
            visible: true,
            appearance: None,
            face_colors: Vec::new(),
            facets: None,
        });
        let drawn = |hide: bool, selection: &[Pick], display| {
            set_hide_smooth_edges(hide);
            let scene = SceneInput { display, ..scene_of(&doc, ItemId(9), selection) };
            let key = edges_key(&scene);
            let mut out = Vec::new();
            edges_of(&scene, &doc.bodies[0], &doc.bodies[0].mesh, &Chosen::of(selection), &mut out);
            set_hide_smooth_edges(false);
            (out.iter().filter(|s| !s.overlay || !display.solid()).count(), key)
        };
        let (all, few) = (drawn(false, &[], DisplayMode::Shaded), drawn(true, &[], DisplayMode::Shaded));
        assert_eq!((all.0, few.0), (5, 3));
        assert_ne!(all.1, few.1, "the switch redraws them");
        assert_eq!(drawn(true, &[], DisplayMode::Wireframe).0, 3);
        let picked = [Pick::Edge { body: ItemId(1), edge: 0 }];
        assert_eq!(drawn(true, &picked, DisplayMode::Shaded).0, 4, "a picked one still shows");
    }

    struct NoShape;
    impl shapecraft_kernel::ShapeData for NoShape {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }
}
