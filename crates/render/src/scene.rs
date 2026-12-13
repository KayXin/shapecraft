use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use glam::{DVec2, DVec3};
use shapecraft_doc::{Document, ItemId, Pick, Sketch, SketchPlane};
use shapecraft_kernel::Mesh;

use crate::{Camera, Rgba, SceneColors};

/// A screen-space-width line segment.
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
    /// Drawn dashed: the pattern, and how many pixels of the curve come before `a`.
    pub dash: Option<(Dash, f32)>,
}

/// A dashed line's pattern. It's measured in pixels, so it reads the same at any zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dash {
    /// A 14 px dash, a gap, a 2 px dot, a gap: construction curves.
    DashDot,
    /// 8 px dashes, 6 px apart: a control spline's polygon.
    Dashes,
}

impl Dash {
    /// How many pixels the pattern takes to repeat, before the line scale (the line shader has the same numbers).
    pub(crate) fn period(self) -> f32 {
        match self {
            Dash::DashDot => 25.0,
            Dash::Dashes => 14.0,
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
    Dot {
        p: DVec3,
        color: Rgba,
        size: f32,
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
    pub dots: Vec<(DVec3, Rgba, f32)>,
    /// (triangles, color, overlay)
    pub fills: Vec<([DVec3; 3], Rgba, bool)>,
    /// Drawn before the lines, hiding what's behind.
    pub caps: Vec<([DVec3; 3], Rgba)>,
}

/// What the bodies' edges depend on. They don't depend on the camera, and a big model has far more of them than
/// everything else in the view put together, so they're only rebuilt when this changes.
/// How much thicker lines and points are drawn than usual (Preferences ▸ General ▸ Lines and Points, #107): 1 by
/// default.
static LINE_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub fn set_line_scale(scale: f32) {
    let s = if scale.is_finite() { scale.clamp(0.5, 4.0) } else { 1.0 };
    LINE_SCALE.store(s.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn line_scale() -> f32 {
    f32::from_bits(LINE_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn edges_key(scene: &SceneInput) -> u64 {
    let mut h = DefaultHasher::new();
    line_scale().to_bits().hash(&mut h);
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
    line_scale().to_bits().hash(&mut h);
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
                    out.push(Segment { a, b, color: c.selected, width: 2.4, overlay: false, clip: true, dash: None });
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
    for (i, (line, &edge)) in mesh.edges.iter().zip(&mesh.edge_ids).enumerate() {
        let pick = Pick::Edge { body: body.id, edge };
        let around_hovered_face = hovered_face.is_some_and(|f| mesh.edge_faces.get(i).is_some_and(|ab| ab.contains(&f)));
        // Picked edges, the outline of picked faces and of a body hovered in the Items list also show faintly
        // where faces hide them (a pocket's floor, a body inside another), as the faces do in the renderer.
        let around_picked_face = mesh.edge_faces.get(i).is_some_and(|ab| ab.iter().any(|f| *f != u32::MAX && chosen.face(body.id, *f)));
        let through = if chosen.edge(body.id, edge) {
            Some((c.selected.with_alpha(150), 2.0))
        } else if around_picked_face {
            Some((c.selected.with_alpha(130), 1.4))
        } else if hovered_body {
            Some((c.hover.with_alpha(110), 1.2))
        } else {
            None
        };
        if let Some((color, width)) = through.filter(|_| solid_view) {
            for w in line.windows(2) {
                let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
                let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
                out.push(Segment { a, b, color, width, overlay: true, clip: true, dash: None });
            }
        }
        let (color, width) = if chosen.edge(body.id, edge) {
            (c.selected, 3.0)
        } else if scene.hover == Some(pick) {
            (c.hover, 3.0)
        } else if around_hovered_face || hovered_body {
            // The reference outlines what's under the pointer in cyan.
            (c.hover, 2.4)
        } else if let Some((_, g)) = scene.ghosts.iter().find(|(id, _)| *id == body.id) {
            // Its edges show through it (and through what's in front).
            for w in line.windows(2) {
                let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
                let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
                out.push(Segment { a, b, color: g.with_alpha(200), width: 1.4, overlay: true, clip: true, dash: None });
            }
            continue;
        } else if selected_body {
            // A selected body's own hidden edges stay hidden: it reads as one solid tinted body.
            (c.selected, 1.4)
        } else if scene.display.solid() {
            (c.edge, 1.5)
        } else {
            (Rgba::hex(0xbdbdc0), 1.2)
        };
        let highlighted = color != c.edge || !scene.display.solid();
        if !scene.show_edges && !highlighted {
            continue;
        }
        // Without opaque faces every edge shows, so they go on top.
        let overlay = !scene.display.solid();
        if scene.show_hidden_edges && !overlay {
            // A faint copy on top shows the edges behind faces.
            for w in line.windows(2) {
                let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
                let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
                out.push(Segment { a, b, color: color.with_alpha(70), width: 1.0, overlay: true, clip: true, dash: None });
            }
        }
        for w in line.windows(2) {
            let a = DVec3::new(w[0][0] as f64, w[0][1] as f64, w[0][2] as f64);
            let b = DVec3::new(w[1][0] as f64, w[1][1] as f64, w[1][2] as f64);
            out.push(Segment { a, b, color, width, overlay, clip: true, dash: None });
        }
    }
}

pub(crate) fn build(scene: &SceneInput, camera: &Camera, size: DVec2) -> Built {
    let c = &scene.colors;
    let mut out = Built::default();
    let wpp = camera.world_per_pixel(size.y);

    if let Some(plane) = scene.grid.filter(|_| !scene.presentation) {
        let first = out.segments.len();
        let on_face = scene.active_sketch.and_then(|id| scene.doc.sketch(id)).is_some_and(|s| s.on_body.is_some());
        if on_face {
            // Sketching on a face, the bodies stay solid and all but hide the grid, as observed: it goes behind the face by
            // more than lines are drawn towards the eye (0.2% of the way), so the face wins where they meet.
            let back = plane.normal() * (camera.eye() - plane.origin).length() * 0.004;
            let back = if (camera.eye() - plane.origin).dot(plane.normal()) > 0.0 { -back } else { back };
            grid(&mut out, SketchPlane { origin: plane.origin + back, ..plane }, camera, wpp, c, scene.doc.units.scale());
            // The face still lets the grid through, very faintly (a line darkens a light grey face by about 8 of 255,
            // measured): a see-through copy drawn over everything.
            let behind = out.segments.len();
            grid(&mut out, plane, camera, wpp, c, scene.doc.units.scale());
            for s in &mut out.segments[behind..] {
                s.overlay = true;
                s.color.3 = (u16::from(s.color.3) * 14 / 255) as u8;
            }
        } else {
            grid(&mut out, plane, camera, wpp, c, scene.doc.units.scale());
            // While sketching, the plane's grid shows through the faded bodies, as observed.
            if scene.active_sketch.is_some() {
                for s in &mut out.segments[first..] {
                    s.overlay = true;
                }
            }
        }
    }
    // Wireframe shows a mesh body by its outline: the edges between a triangle facing the camera and one
    // facing away, plus an open mesh's rim. A mesh body has no edges of its own.
    if scene.display == DisplayMode::Wireframe {
        let chosen = Chosen::of(scene.selection);
        for body in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
            let Some(f) = &body.facets else { continue };
            let color = if chosen.whole(body) { c.selected } else { Rgba::hex(0xbdbdc0) };
            mesh_outline(&mut out, f, camera, color);
        }
        // An exact body's round faces show their outlines: they can't be picked.
        for body in scene.doc.bodies.iter().filter(|b| b.facets.is_none() && scene.doc.item_shown(b.id)) {
            let color = if chosen.whole(body) { c.selected } else { Rgba::hex(0xbdbdc0) };
            silhouettes(&mut out, &body.mesh, camera, color);
        }
    }
    if scene.show_axes && !scene.presentation {
        let len = camera.distance * 50.0;
        // Bodies hide the axes (s22-002: no trace of the Y axis across two boxes it runs under); they only show
        // through a selected body, which turns see-through.
        for (dir, col) in [(DVec3::X, c.axis_x), (DVec3::Y, c.axis_y), (DVec3::Z, c.axis_z)] {
            out.segments.push(Segment { a: DVec3::ZERO, b: dir * len, color: col, width: 1.0, overlay: false, clip: false, dash: None });
        }
    }
    out.under_edges = out.segments.len();

    for sketch in &scene.doc.sketches {
        let active = scene.active_sketch == Some(sketch.id);
        if !sketch.visible && !active {
            continue;
        }
        sketch_geometry(&mut out, scene, sketch, active, c, &View { camera, size });
    }

    for pl in scene.doc.planes.iter().filter(|p| p.visible) {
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
            out.segments.push(Segment { a: p, b: q, color: edge, width: 1.2, overlay: through, clip: false, dash: None });
        }
    }

    // Reference pictures are drawn by the renderer; selected or hovered ones get an outline.
    for im in scene.doc.images.iter().filter(|i| i.visible) {
        let pick = Pick::Image { image: im.id };
        let edge = if scene.selection.contains(&pick) {
            Some(c.selected)
        } else if scene.hover == Some(pick) {
            Some(c.hover)
        } else {
            None
        };
        if let Some(edge) = edge {
            let [a, b, cc, d] = im.corners();
            for (p, q) in [(a, b), (b, cc), (cc, d), (d, a)] {
                out.segments.push(Segment { a: p, b: q, color: edge, width: 2.0, overlay: false, clip: false, dash: None });
            }
        }
    }

    for ax in scene.doc.axes.iter().filter(|a| a.visible) {
        let pick = Pick::Axis { axis: ax.id };
        let (color, width) = if scene.selection.contains(&pick) {
            (c.selected, 3.0)
        } else if scene.hover == Some(pick) {
            (c.hover, 3.0)
        } else {
            (c.plane_tile.with_alpha(230), 1.6)
        };
        let (a, b) = ax.ends();
        out.segments.push(Segment { a, b, color, width, overlay: false, clip: false, dash: None });
        out.dots.push((ax.origin, color, 6.0));
    }

    let v = &scene.doc.visual;
    if scene.presentation && scene.shadow > 0.0 && v.ground != shapecraft_doc::Ground::Off && v.object_shadow {
        cast_shadow(&mut out, scene);
        contact_shadow(&mut out, scene);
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
                out.segments.push(Segment { a: p, b: q, color, width: 1.0, overlay: true, clip: false, dash: None });
            }
        }
    }

    for o in scene.overlays {
        match o {
            Overlay::Line { a, b, color, width } => {
                out.segments.push(Segment { a: *a, b: *b, color: *color, width: *width, overlay: true, clip: false, dash: None })
            }
            Overlay::Cap { tris, color } => out.caps.extend(tris.iter().map(|t| (*t, *color))),
            Overlay::Edge { a, b, color, width } => {
                out.segments.push(Segment { a: *a, b: *b, color: *color, width: *width, overlay: false, clip: false, dash: None })
            }
            Overlay::Dot { p, color, size } => out.dots.push((*p, *color, *size)),
            Overlay::Fill { tris, color } => out.fills.extend(tris.iter().map(|t| (*t, *color, true))),
            Overlay::Paint { tris, color } => out.fills.extend(tris.iter().map(|t| (*t, *color, false))),
        }
    }
    out
}

/// Where things are seen from, to measure them on screen.
struct View<'a> {
    camera: &'a Camera,
    size: DVec2,
}

/// A curve through the points as dashed lines over everything, its pattern starting at the first point and running on
/// from piece to piece.
fn dashed(out: &mut Vec<Segment>, view: &View, points: &[DVec3], dash: Dash, color: Rgba, width: f32) {
    let period = f64::from(dash.period() * line_scale());
    let at = |p: DVec3| view.camera.project(p, view.size).map(|(px, _)| px);
    let mut run = 0.0;
    for w in points.windows(2) {
        let from = (run % period) as f32;
        out.push(Segment { a: w[0], b: w[1], color, width, overlay: true, clip: false, dash: Some((dash, from)) });
        // A piece reaching behind the eye has no length on screen to count.
        if let (Some(a), Some(b)) = (at(w[0]), at(w[1])) {
            run += a.distance(b);
        }
    }
}

fn sketch_geometry(out: &mut Built, scene: &SceneInput, sketch: &Sketch, active: bool, c: &SceneColors, view: &View) {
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
        let width = if active { 1.7 } else { 1.5 };
        // Construction geometry is drawn dash and dot.
        let construction = sketch.construction.contains(&(i as u32));
        let dash = sketch.entities.iter().flat_map(|e| e.outline()).fold(0.0f64, |m, p| m.max(p.length())).max(1.0) * 0.015;
        for outline in e.outlines() {
            let points: Vec<DVec3> = outline.iter().map(|p| plane.to_world(*p)).collect();
            // Sketch curves show through bodies (a sketch under a box shows through its sides).
            if construction {
                dashed(&mut out.segments, view, &points, Dash::DashDot, color, width);
                continue;
            }
            for w in points.windows(2) {
                out.segments.push(Segment { a: w[0], b: w[1], color, width, overlay: true, clip: false, dash: None });
            }
        }
        if active && !bare {
            // As observed: a control spline keeps its control polygon up, dashed purple, with a dot on every pole (not
            // while Trim or Extend runs: there only the curves show, as observed).
            if let shapecraft_doc::SketchEntity::ControlSpline { poles } = e {
                for w in poles.windows(2) {
                    for (a, b) in dashes(w[0], w[1], dash * 2.5) {
                        out.segments.push(Segment {
                            a: plane.to_world(a),
                            b: plane.to_world(b),
                            color: Rgba::hex(0x8b5cf6),
                            width: 1.0,
                            overlay: true,
                            clip: false,
                            dash: None,
                        });
                    }
                }
                for p in poles.iter().skip(1).take(poles.len().saturating_sub(2)) {
                    out.dots.push((plane.to_world(*p), c.sketch_point, 5.0));
                }
            }
            // 26.200 (s11-030/031): a line's free end is a dot, an end joined to another curve a hollow ring, and
            // its midpoint a small purple dot.
            if let shapecraft_doc::SketchEntity::Line { a, b } = *e {
                for p in [a, b] {
                    let joined = sketch.entities.iter().enumerate().any(|(j, o)| j != i && ends_of(o).iter().any(|q| q.distance(p) < 1e-7));
                    out.dots.push((plane.to_world(p), point_color, if joined { -9.5 } else { 5.0 }));
                }
                out.dots.push((plane.to_world((a + b) / 2.0), Rgba::hex(0xb266ff), 4.0));
            } else if let shapecraft_doc::SketchEntity::Polygon { center, radius, sides, angle } = *e {
                // Corners join two sides: rings, like joined line ends; the middle a dot.
                for p in shapecraft_doc::SketchEntity::polygon_points(center, radius, sides, angle).into_iter().take(sides as usize) {
                    out.dots.push((plane.to_world(p), point_color, -9.5));
                }
                out.dots.push((plane.to_world(center), point_color, 5.0));
            } else {
                for p in key_points(e) {
                    out.dots.push((plane.to_world(p), point_color, 5.0));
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
                        out.dots.push((m, c.selected_pre.with_alpha(110), 16.0));
                        out.dots.push((m, c.selected_pre, 8.0));
                    } else {
                        out.dots.push((m, point_color, 5.0));
                    }
                }
            } else if selected && let Some(center) = center_point(e) {
                out.dots.push((plane.to_world(center), c.selected_pre, 9.0));
            }
        }
    }
    if bare {
        out.dots.truncate(dots);
    }
}

/// The dashes of a dashed segment: `dash` long with gaps of 0.7 dash, the phase running from `a`.
fn dashes(a: DVec2, b: DVec2, dash: f64) -> Vec<(DVec2, DVec2)> {
    let len = a.distance(b);
    if len < 1e-12 || dash <= 0.0 {
        return Vec::new();
    }
    let dir = (b - a) / len;
    let mut out = Vec::new();
    let mut t = 0.0;
    while t < len {
        out.push((a + dir * t, a + dir * (t + dash).min(len)));
        t += dash * 1.7;
    }
    out
}

/// Corners, ends, centres and midpoints: the dots the reference app draws on sketch elements.
/// Where a curve ends (none for closed ones).
fn ends_of(e: &shapecraft_doc::SketchEntity) -> Vec<DVec2> {
    use shapecraft_doc::SketchEntity::*;
    match e {
        Line { a, b } | Arc { a, b, .. } => vec![*a, *b],
        Spline { points } => points.first().into_iter().chain(points.last()).copied().collect(),
        ControlSpline { poles } => poles.first().into_iter().chain(poles.last()).copied().collect(),
        _ => Vec::new(),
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
        Polygon { center, radius, sides, angle } => {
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

fn grid(out: &mut Built, plane: SketchPlane, camera: &Camera, wpp: f64, c: &SceneColors, per_unit: f64) {
    let step = grid_step_in(wpp, per_unit);
    let center = plane.to_local(camera.target);
    let half = (camera.distance * 1.5).max(step * 10.0);
    let n = ((half / step).ceil() as i64).min(400);
    let cx = (center.x / step).round() as i64;
    let cy = (center.y / step).round() as i64;
    for i in -n..=n {
        for (axis, k) in [(0, cx + i), (1, cy + i)] {
            let v = k as f64 * step;
            let major = k.rem_euclid(10) == 0;
            let (a, b) = if axis == 0 {
                (DVec2::new(v, (cy - n) as f64 * step), DVec2::new(v, (cy + n) as f64 * step))
            } else {
                (DVec2::new((cx - n) as f64 * step, v), DVec2::new((cx + n) as f64 * step, v))
            };
            out.segments.push(Segment {
                a: plane.to_world(a),
                b: plane.to_world(b),
                color: if major { c.grid_major } else { c.grid_minor },
                width: 1.0,
                overlay: false,
                clip: false,
                dash: None,
            });
        }
    }
}

/// The floor the shadow falls on: under the lowest body, or the XY plane.
fn floor(scene: &SceneInput) -> Option<f64> {
    let low = scene
        .doc
        .bodies
        .iter()
        .filter(|b| scene.doc.item_shown(b.id))
        .flat_map(|b| b.mesh.positions.iter())
        .map(|p| p[2] as f64)
        .fold(f64::INFINITY, f64::min);
    if !low.is_finite() {
        return None;
    }
    match scene.doc.visual.ground {
        shapecraft_doc::Ground::Xy => Some(0.0),
        _ => Some(low),
    }
}

/// The bodies' shadow cast by the environment's light onto the floor (as observed it turns with Light Rotation and
/// shortens as the sun climbs). Drawn in the backdrop's color darkened, opaque, so overlapping triangles don't add up.
fn cast_shadow(out: &mut Built, scene: &SceneInput) {
    let Some(z) = floor(scene) else { return };
    let l = scene.doc.visual.light_dir();
    if l.z < 1e-3 {
        return;
    }
    let z = z - 1e-4 * (1.0 + z.abs());
    let k = 1.0 - (scene.shadow * 0.9).clamp(0.0, 1.0);
    let Rgba(r, g, b, _) = scene.backdrop;
    let dark = |c: u8| (c as f32 * k) as u8;
    // Over a panorama there's no one floor color: the shadow darkens what's behind it instead.
    let color = if scene.doc.visual.panorama().is_some() {
        Rgba(0, 0, 0, ((1.0 - k) * 0.75 * 255.0) as u8)
    } else {
        Rgba(dark(r), dark(g), dark(b), 255)
    };
    let drop = |p: [f32; 3]| {
        let p = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
        p - l * ((p.z - z) / l.z)
    };
    for body in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
        let m = &body.mesh;
        for t in m.indices.as_chunks::<3>().0 {
            let (Some(a), Some(b), Some(c)) =
                (m.positions.get(t[0] as usize), m.positions.get(t[1] as usize), m.positions.get(t[2] as usize))
            else {
                continue;
            };
            // Only the triangles that face the light: together they cover the shadow.
            let (pa, pb, pc) = (DVec3::from(a.map(f64::from)), DVec3::from(b.map(f64::from)), DVec3::from(c.map(f64::from)));
            if (pb - pa).cross(pc - pa).dot(l) <= 0.0 {
                continue;
            }
            out.fills.push(([drop(*a), drop(*b), drop(*c)], color, false));
        }
    }
}

/// A soft shadow on the floor under the visible bodies, rings fading out from the middle (Visualization).
fn contact_shadow(out: &mut Built, scene: &SceneInput) {
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for b in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
        for p in &b.mesh.positions {
            let p = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
            min = min.min(p);
            max = max.max(p);
        }
    }
    if !min.is_finite() {
        return;
    }
    let z = floor(scene).unwrap_or(min.z);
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
            out.segments.push(Segment { a: ends[0], b: ends[1], color, width: 1.2, overlay: true, clip: true, dash: None });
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
        let dashed: Vec<(&Segment, f32)> = built
            .segments
            .iter()
            .map(|s| match s.dash {
                Some((Dash::DashDot, from)) => (s, from),
                other => panic!("drawn with {other:?}"),
            })
            .collect();
        assert!(dashed.len() >= 16);
        assert_eq!(dashed[0].1, 0.0);
        let at = |p: DVec3| camera.project(p, size).map(|(px, _)| px).unwrap_or(DVec2::NAN);
        for w in dashed.windows(2) {
            let ((piece, from), (_, next)) = (w[0], w[1]);
            let px = at(piece.a).distance(at(piece.b)) as f32;
            let off = (from + px - next).rem_euclid(25.0);
            assert!(off.min(25.0 - off) < 0.01, "{from} + {px} then {next}");
        }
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
            build(&scene, &camera, DVec2::new(800.0, 600.0)).dots.iter().filter(|d| d.0.distance(at) < 1e-9).map(|d| d.1).collect()
        };
        let sides: Vec<Pick> = (0..4).map(|entity| Pick::SketchEntity { sketch: id, entity }).collect();
        assert_eq!(middle(&[]), [colors.sketch_point], "nothing picked");
        for side in &sides {
            assert_eq!(middle(&[*side]), [colors.sketch_point], "{side:?}");
        }
        assert_eq!(middle(&sides), [colors.selected_pre.with_alpha(110), colors.selected_pre], "the whole rectangle");
    }
}
