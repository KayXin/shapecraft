//! The Print workspace: the bodies gathered into print objects (an inlay prints with the body it sits in), each
//! laid down in its print pose on as many of the printer's plates as they need, painted where they'll need support,
//! bridge too far, start in mid-air, have walls too thin or gaps too narrow, or sit too close to each other; a panel
//! to pick the printer, sort objects onto plates, find the best way down, fix holes and the base, match colours to
//! real spools, estimate filament and send it all to the slicer. The model itself never moves.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{DQuat, DVec2, DVec3};
use serde_json::json;
use shapecraft_doc::{Appearance, Body, Decal, DecalImage, Document, ItemId, Pick};
use shapecraft_engine::print::analysis::{self, Clearance, Findings, Limits, SpanKind};
use shapecraft_engine::print::mesh::PMesh;
use shapecraft_engine::print::objects;
use shapecraft_engine::print::orient::{self, Pose};
use shapecraft_engine::print::plates::{self as layout_mod, Layout, Placed};
use shapecraft_engine::print::printers::{self, Plate, Printer};
use shapecraft_engine::print::spools;
use shapecraft_kernel::Mesh;
use shapecraft_render::{Overlay, Rgba};

use super::Workspace;
use crate::settings::PrintPrefs;
use crate::theme::{self, Tokens, radius};

/// Ids the plates use in the Print workspace's own scene (far from any real item, under bit 48: the renderer keys
/// bodies by id × 4): plate `i` is PLATE_BODY + 3i, its picture and decal the two after.
pub const PLATE_BODY: ItemId = ItemId((1 << 46) + 101);
const PLATE_IDS: u64 = 3 * shapecraft_doc::print::MAX_PLATES as u64;

/// Whether an id in the Print scene is a plate's.
pub fn is_plate(id: ItemId) -> bool {
    (PLATE_BODY.0..PLATE_BODY.0 + PLATE_IDS).contains(&id.0)
}

fn plate_ids(i: usize) -> (ItemId, ItemId, ItemId) {
    let b = PLATE_BODY.0 + 3 * i as u64;
    (ItemId(b), ItemId(b + 1), ItemId(b + 2))
}
/// Pixels per millimetre of the plate's picture.
const PLATE_PX: f64 = 3.0;

/// Filaments for the estimate: name, density (g/cm³).
pub const MATERIALS: &[(&str, f64)] =
    &[("PLA", 1.24), ("PETG", 1.27), ("ABS", 1.04), ("ASA", 1.07), ("TPU", 1.21), ("PA (Nylon)", 1.14), ("PC", 1.20), ("PLA-CF", 1.29)];

/// Gaps found between bodies: the pair and what was measured.
type Gaps = Arc<Vec<(ItemId, ItemId, Clearance)>>;
/// A picture: width, height, RGBA.
type Picture = Arc<(u32, u32, Vec<u8>)>;

/// The Print panel's pop-down lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrintMenu {
    Printer,
    Slicer,
    Material,
    /// The material the selected objects print in.
    BodyMaterial,
    /// Which plate the selected object goes on.
    MoveTo,
    /// A plate's own menu (rename, take away, let its objects go anywhere).
    Plate(usize),
}

/// An object's checks, worked out in its print pose (turned, not yet moved onto its plate): the parts as one mesh,
/// and what was found on it.
type ObjectFindings = Arc<(PMesh, Findings)>;

#[derive(Default)]
pub struct PrintWs {
    /// Picking a face to lay the selected object on.
    pub lay_on_face: bool,
    /// The best poses found for an object (its main body and parts' meshes), best first.
    pub poses: Option<(ItemId, u64, Vec<Pose>)>,
    /// A pose under the pointer in the list: shown on the plate until the pointer leaves.
    pub hover_pose: Option<(ItemId, DQuat)>,
    /// An object being dragged across the plates by hand.
    pub drag: Option<PlaceDrag>,
    /// The pop-down open in the panel and the row it hangs from.
    pub menu: Option<(PrintMenu, Rect)>,
    pub limits_open: bool,
    /// Sections folded shut (by their title).
    pub closed: Vec<&'static str>,
    /// The camera was fitted to the plates since the workspace opened.
    pub framed: bool,
    /// The plate looked at (framed from the list, or clicked).
    pub plate: usize,
    /// A plate's name being typed.
    pub renaming: Option<(usize, String)>,
    pub(super) scene: Option<(u64, Arc<Document>)>,
    layout: Option<(u64, Arc<Layout>)>,
    findings: HashMap<u64, ObjectFindings>,
    clearances: Option<(u64, Gaps)>,
    holes: HashMap<(ItemId, u64), usize>,
    pictures: HashMap<u64, Picture>,
    /// Where each body sits in the scene (its turn, then the shift onto the plate).
    placed: HashMap<ItemId, (DQuat, DVec3)>,
}

/// An object picked up in the view and slid along the plates.
#[derive(Clone, Copy, Debug)]
pub struct PlaceDrag {
    /// The object's main body.
    pub root: ItemId,
    /// Where it was grabbed, and the height of the level it slides on.
    from: DVec2,
    z: f64,
    /// How far it has moved.
    pub offset: DVec2,
}

impl PrintWs {
    /// Drops everything worked out (the workspace was left).
    pub fn reset(&mut self) {
        let pictures = std::mem::take(&mut self.pictures);
        *self = PrintWs { pictures, ..Default::default() };
    }
}

/// The printer the settings name.
pub fn printer(p: &PrintPrefs) -> Printer {
    printers::resolve(&p.printer, p.custom_size)
}

/// The limits the checks use.
pub fn limits(p: &PrintPrefs) -> Limits {
    let pr = printer(p);
    Limits { overhang: p.overhang, bridge: p.bridge, wall: p.wall, gap: p.gap, layer: p.layer, nozzle: pr.nozzle, bed: pr.size }.sanitized()
}

/// The filament slots a plate may use (0: any number).
pub fn slots(p: &PrintPrefs) -> usize {
    p.slots.min(64)
}

fn quat_key(q: DQuat) -> [u64; 4] {
    [q.x.to_bits(), q.y.to_bits(), q.z.to_bits(), q.w.to_bits()]
}

fn hash_of(v: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

fn limits_key(l: &Limits) -> u64 {
    hash_of([l.overhang, l.bridge, l.wall, l.gap, l.layer, l.nozzle, l.bed[0], l.bed[1], l.bed[2]].map(f64::to_bits))
}

/// A mesh moved by `d`.
fn shifted(m: &Mesh, d: DVec3) -> Mesh {
    let f = |p: &[f32; 3]| [p[0] + d.x as f32, p[1] + d.y as f32, p[2] + d.z as f32];
    Mesh {
        positions: m.positions.iter().map(f).collect(),
        normals: m.normals.clone(),
        indices: m.indices.clone(),
        triangle_faces: m.triangle_faces.clone(),
        edges: m.edges.iter().map(|l| l.iter().map(f).collect()).collect(),
        edge_ids: m.edge_ids.clone(),
        edge_faces: m.edge_faces.clone(),
        bounds_cache: Default::default(),
        smooth_cache: Default::default(),
    }
}

/// The plate: a slab the size of the build area, 2 mm thick, its top at z = 0 (face 0 on top, 1 the rest).
fn plate_mesh(w: f64, d: f64) -> Mesh {
    let (w, d, t) = (w as f32, d as f32, 2.0f32);
    let mut m = Mesh::default();
    let mut quad = |pts: [[f32; 3]; 4], n: [f32; 3], face: u32| {
        let base = m.positions.len() as u32;
        m.positions.extend(pts);
        m.normals.extend([n; 4]);
        m.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        m.triangle_faces.extend([face, face]);
    };
    quad([[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, d, 0.0], [0.0, d, 0.0]], [0.0, 0.0, 1.0], 0);
    quad([[0.0, 0.0, -t], [0.0, d, -t], [w, d, -t], [w, 0.0, -t]], [0.0, 0.0, -1.0], 1);
    quad([[0.0, 0.0, -t], [w, 0.0, -t], [w, 0.0, 0.0], [0.0, 0.0, 0.0]], [0.0, -1.0, 0.0], 1);
    quad([[w, d, -t], [0.0, d, -t], [0.0, d, 0.0], [w, d, 0.0]], [0.0, 1.0, 0.0], 1);
    quad([[0.0, d, -t], [0.0, 0.0, -t], [0.0, 0.0, 0.0], [0.0, d, 0.0]], [-1.0, 0.0, 0.0], 1);
    quad([[w, 0.0, -t], [w, d, -t], [w, d, 0.0], [w, 0.0, 0.0]], [1.0, 0.0, 0.0], 1);
    m.edges = vec![vec![[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, d, 0.0], [0.0, d, 0.0], [0.0, 0.0, 0.0]]];
    m.edge_ids = vec![0];
    m.edge_faces = vec![[0, 1]];
    m
}

/// The plate's picture: the sheet's texture, a 10 mm grid (50 mm bolder), the printer's name at the front and, when
/// there's more than one plate, its number at the front left.
fn plate_picture(pr: &Printer, brand: bool, number: Option<usize>) -> (u32, u32, Vec<u8>) {
    let (w, h) = ((pr.size[0] * PLATE_PX).round().clamp(16.0, 2400.0) as u32, (pr.size[1] * PLATE_PX).round().clamp(16.0, 2400.0) as u32);
    let px_mm = w as f64 / pr.size[0];
    let (base, speck, line, ink): ([f32; 3], [f32; 3], [f32; 3], [f32; 3]) = match pr.plate {
        Plate::TexturedDark => ([31.0, 31.0, 33.0], [84.0, 74.0, 54.0], [56.0, 56.0, 60.0], [128.0, 128.0, 136.0]),
        Plate::TexturedGold => ([120.0, 92.0, 48.0], [160.0, 128.0, 72.0], [140.0, 108.0, 60.0], [40.0, 28.0, 14.0]),
        Plate::SmoothBlack => ([24.0, 24.0, 26.0], [34.0, 34.0, 36.0], [52.0, 52.0, 56.0], [140.0, 140.0, 146.0]),
        Plate::Plain => ([58.0, 58.0, 60.0], [64.0, 64.0, 66.0], [78.0, 78.0, 82.0], [150.0, 150.0, 156.0]),
    };
    let textured = matches!(pr.plate, Plate::TexturedDark | Plate::TexturedGold);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut seed: u32 = 0x9e37_79b9;
    for y in 0..h {
        for x in 0..w {
            // A cheap hash for the powder-coat speckle.
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let r = (seed & 0xffff) as f32 / 65535.0;
            // A fine even grain, with the odd brighter fleck of the powder coat.
            let t = if textured { (r - 0.5) * 0.18 + if r > 0.992 { 0.55 } else { 0.0 } } else { (r - 0.5) * 0.05 };
            let mut c = [0.0f32; 3];
            for k in 0..3 {
                c[k] = base[k] + (speck[k] - base[k]) * t.clamp(-0.3, 1.0);
            }
            // The grid, from the plate's front left corner.
            let (mx, my) = (x as f64 / px_mm, (h - 1 - y) as f64 / px_mm);
            let near = |v: f64, step: f64| {
                let f = v.rem_euclid(step);
                f.min(step - f) * px_mm
            };
            let major = near(mx, 50.0).min(near(my, 50.0)) < 0.9;
            let minor = near(mx, 10.0).min(near(my, 10.0)) < 0.5;
            // The printable area's rim, 3 mm in from the edge, like the line printed on real sheets.
            let (ex, ey) = (pr.size[0] - mx, pr.size[1] - my);
            let edge = [mx, my, ex, ey].into_iter().fold(f64::INFINITY, f64::min);
            let rim = ((edge - 3.0).abs() * px_mm) < 0.7;
            let a = if rim {
                0.75
            } else if major {
                0.42
            } else if minor {
                0.18
            } else {
                0.0
            };
            for k in 0..3 {
                c[k] += (line[k] - c[k]) * a;
            }
            let i = ((y * w + x) * 4) as usize;
            px[i] = c[0].clamp(0.0, 255.0) as u8;
            px[i + 1] = c[1].clamp(0.0, 255.0) as u8;
            px[i + 2] = c[2].clamp(0.0, 255.0) as u8;
            px[i + 3] = 255;
        }
    }
    if brand {
        // The printer's name in the app's own lettering, front and centre (where plates carry theirs).
        let name = if pr.brand.is_empty() {
            format!("{} × {} × {}", pr.size[0], pr.size[1], pr.size[2])
        } else {
            format!("{}  {}", pr.brand, pr.model)
        };
        let size_mm = (pr.size[0] / 20.0).clamp(6.0, 16.0);
        let outlines = shapecraft_doc::text::outlines(&name, glam::DVec2::ZERO, size_mm, 0.0);
        let (mut lo, mut hi) = (glam::DVec2::splat(f64::INFINITY), glam::DVec2::splat(f64::NEG_INFINITY));
        for p in outlines.iter().flatten() {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        if lo.is_finite() {
            let at = glam::DVec2::new(pr.size[0] * 0.5 - (lo.x + hi.x) * 0.5, size_mm * 1.1 - lo.y);
            let to_px = |p: glam::DVec2| ((p.x + at.x) * px_mm, (h as f64) - (p.y + at.y) * px_mm);
            let polys: Vec<Vec<(f64, f64)>> = outlines.iter().map(|o| o.iter().map(|p| to_px(*p)).collect()).collect();
            fill_even_odd(&mut px, w, h, &polys, ink, 0.85);
        }
    }
    if let Some(n) = number {
        let size_mm = (pr.size[0] / 11.0).clamp(10.0, 30.0);
        let outlines = shapecraft_doc::text::outlines(&format!("{}", n + 1), glam::DVec2::ZERO, size_mm, 0.0);
        let (mut lo, mut hi) = (glam::DVec2::splat(f64::INFINITY), glam::DVec2::splat(f64::NEG_INFINITY));
        for p in outlines.iter().flatten() {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        if lo.is_finite() {
            let at = glam::DVec2::new(10.0 - lo.x, 9.0 - lo.y);
            let to_px = |p: glam::DVec2| ((p.x + at.x) * px_mm, (h as f64) - (p.y + at.y) * px_mm);
            let polys: Vec<Vec<(f64, f64)>> = outlines.iter().map(|o| o.iter().map(|p| to_px(*p)).collect()).collect();
            let ink = match pr.plate {
                Plate::TexturedGold => [40.0, 28.0, 14.0],
                _ => [170.0, 170.0, 178.0],
            };
            fill_even_odd(&mut px, w, h, &polys, ink, 0.9);
        }
    }
    (w, h, px)
}

/// Fills polygons (even-odd, so letters keep their holes) into an RGBA picture, 4× sampled down each pixel row.
fn fill_even_odd(px: &mut [u8], w: u32, h: u32, polys: &[Vec<(f64, f64)>], ink: [f32; 3], alpha: f32) {
    let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in polys.iter().flatten() {
        y0 = y0.min(p.1);
        y1 = y1.max(p.1);
    }
    if !y0.is_finite() {
        return;
    }
    let (ya, yb) = ((y0.floor().max(0.0)) as u32, (y1.ceil().min(h as f64 - 1.0)) as u32);
    let mut cover = vec![0f32; w as usize];
    for y in ya..=yb {
        cover.iter_mut().for_each(|c| *c = 0.0);
        for sub in 0..4 {
            let sy = y as f64 + (sub as f64 + 0.5) / 4.0;
            let mut xs: Vec<f64> = Vec::new();
            for poly in polys {
                for i in 0..poly.len() {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                        xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks(2) {
                let [a, b] = [pair[0], *pair.get(1).unwrap_or(&pair[0])];
                let (xa, xb) = (a.max(0.0), b.min(w as f64));
                let mut x = xa.floor() as i64;
                while (x as f64) < xb && x < w as i64 {
                    if x >= 0 {
                        let l = (x as f64).max(xa);
                        let r = ((x + 1) as f64).min(xb);
                        cover[x as usize] += ((r - l).max(0.0) / 4.0) as f32;
                    }
                    x += 1;
                }
            }
        }
        for (x, c) in cover.iter().enumerate() {
            if *c > 0.0 {
                let a = (c.min(1.0) * alpha).clamp(0.0, 1.0);
                let i = ((y * w + x as u32) * 4) as usize;
                for k in 0..3 {
                    px[i + k] = (f32::from(px[i + k]) * (1.0 - a) + ink[k] * a).round() as u8;
                }
            }
        }
    }
}

impl Workspace {
    /// Enters or leaves the Print workspace.
    pub(crate) fn toggle_print(&mut self) {
        self.printing = !self.printing;
        self.visualizing = false;
        self.drawings = None;
        self.tool = super::tools::Tool::Idle;
        self.print.reset();
        if self.printing {
            self.session.selection.retain(|p| matches!(p, Pick::Body { .. }));
        }
    }

    /// The plates are drawn: asked for, and the view looks down on them (from below they'd hide the undersides,
    /// where the support goes).
    fn plate_shown(&self) -> bool {
        self.settings.print.plate && self.camera.eye().z >= 0.0
    }

    /// The bodies shown, as print objects on the plates (worked out again when the model, a pose, a plate or the
    /// printer changes).
    pub(crate) fn print_layout(&mut self) -> Arc<Layout> {
        let prefs = self.settings.print.clone();
        let pr = printer(&prefs);
        let clear = self.print_clearances();
        let doc = &self.session.doc;
        let key = hash_of((
            self.session.content_revision,
            doc.bodies.iter().filter(|b| doc.item_shown(b.id)).map(|b| (b.id.0, Arc::as_ptr(&b.mesh) as usize)).collect::<Vec<_>>(),
            pr.size.map(f64::to_bits),
            slots(&prefs),
            Arc::as_ptr(&clear) as usize,
        ));
        if let Some((k, l)) = &self.print.layout
            && *k == key
        {
            return l.clone();
        }
        let ids: Vec<ItemId> = doc.bodies.iter().filter(|b| doc.item_shown(b.id)).map(|b| b.id).collect();
        let touch: Vec<(ItemId, ItemId)> = objects::touching(&clear);
        let objs = objects::group(doc, &ids, &touch);
        let l = Arc::new(layout_mod::layout(doc, &objs, &|id| doc.print.pose(id), pr.size, slots(&prefs)));
        if self.print.plate >= l.plates.len() {
            self.print.plate = 0;
        }
        self.print.layout = Some((key, l.clone()));
        l
    }

    /// An object's turn and shift as shown: its own, or a previewed pose kept on the same spot of its plate.
    fn shown_place(&self, o: &Placed) -> (DQuat, DVec3) {
        let moved = self.print.drag.filter(|d| d.root == o.object.root).map_or(DVec3::ZERO, |d| d.offset.extend(0.0));
        let Some((_, q)) = self.print.hover_pose.filter(|(r, _)| *r == o.object.root) else { return (o.turn, o.shift + moved) };
        let doc = &self.session.doc;
        let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        let (mut lo0, mut hi0) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        for m in o.object.parts.iter().filter_map(|id| doc.body(*id)).map(|b| b.mesh.as_ref()) {
            for p in &m.positions {
                let v = DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
                let (a, b) = (q * v, o.place(v));
                lo = lo.min(a);
                hi = hi.max(a);
                lo0 = lo0.min(b);
                hi0 = hi0.max(b);
            }
        }
        if !lo.is_finite() {
            return (o.turn, o.shift);
        }
        // Its footprint's middle stays where it is.
        let (target, mid) = ((lo0 + hi0) * 0.5, (lo + hi) * 0.5);
        (q, DVec3::new(target.x - mid.x, target.y - mid.y, -lo.z))
    }

    /// What the Print workspace shows: each print object turned to its pose and laid on its plate, and the plates.
    pub(crate) fn print_scene(&mut self) -> Arc<Document> {
        let prefs = self.settings.print.clone();
        let pr = printer(&prefs);
        let layout = self.print_layout();
        let key = hash_of((
            Arc::as_ptr(&layout) as usize,
            self.print.hover_pose.map(|(b, q)| (b.0, quat_key(q))),
            self.print.drag.map(|d| (d.root.0, d.offset.x.to_bits(), d.offset.y.to_bits())),
            self.plate_shown(),
            prefs.brand,
        ));
        if let Some((k, d)) = &self.print.scene
            && *k == key
        {
            return d.clone();
        }
        let doc = &self.session.doc;
        let mut out = Document::new(doc.name.clone());
        out.visual = doc.visual.clone();
        let mut placed = HashMap::new();
        for o in &layout.objects {
            let (turn, shift) = self.shown_place(o);
            for id in &o.object.parts {
                let Some(b) = doc.body(*id) else { continue };
                placed.insert(*id, (turn, shift));
                let mut body = b.clone();
                body.mesh = Arc::new(layout_mod::place_mesh(&b.mesh, turn, shift));
                out.bodies.push(body);
            }
        }
        if self.plate_shown() {
            let many = layout.plates.len() > 1;
            for (i, pl) in layout.plates.iter().enumerate() {
                let img_key = hash_of((&prefs.printer, prefs.custom_size.map(f64::to_bits), prefs.brand, many.then_some(i)));
                let pixels = match self.print.pictures.get(&img_key) {
                    Some(p) => p.clone(),
                    None => {
                        let p = Arc::new(plate_picture(&pr, prefs.brand, many.then_some(i)));
                        if self.print.pictures.len() > 40 {
                            self.print.pictures.clear();
                        }
                        self.print.pictures.insert(img_key, p.clone());
                        p
                    }
                };
                let Ok(shape) = self.session.kernel.empty() else { continue };
                let (body_id, image_id, decal_id) = plate_ids(i);
                let at = DVec3::new(pl.origin.x, pl.origin.y, 0.0);
                let mesh = shifted(&plate_mesh(pr.size[0], pr.size[1]), at);
                let points: Vec<DVec3> =
                    mesh.positions.iter().map(|p| DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))).collect();
                let facets = shapecraft_doc::Facets::new(points, &mesh.indices).map(Arc::new);
                out.bodies.push(Body {
                    id: body_id,
                    name: pl.name.clone(),
                    shape,
                    mesh: Arc::new(mesh),
                    visible: true,
                    appearance: Some(Appearance {
                        name: "Plate".into(),
                        color: [0.18, 0.18, 0.19],
                        metal: 0.0,
                        gloss: 0.2,
                        ..Default::default()
                    }),
                    face_colors: Vec::new(),
                    facets,
                });
                out.decal_images.push(DecalImage {
                    id: image_id,
                    name: "Plate".into(),
                    ext: "png".into(),
                    material: false,
                    sheet: false,
                    look: None,
                    file: Arc::new(Vec::new()),
                    pixels,
                });
                out.decals.push(Decal {
                    id: decal_id,
                    image: image_id,
                    body: body_id,
                    face: 0,
                    center: at + DVec3::new(pr.size[0] * 0.5, pr.size[1] * 0.5, 0.0),
                    normal: DVec3::Z,
                    up: DVec3::Y,
                    size: pr.size[0],
                    scale: 1.0,
                    rotate: 0.0,
                    opacity: 1.0,
                    projection: Default::default(),
                    axis: None,
                    extend: false,
                });
            }
        }
        self.print.placed = placed;
        let d = Arc::new(out);
        self.print.scene = Some((key, d.clone()));
        d
    }

    /// The checks for every object (worked out once per object, pose and limits), with each object's shift onto its
    /// plate.
    fn print_findings(&mut self) -> Vec<(Placed, DVec3, ObjectFindings)> {
        let layout = self.print_layout();
        let lim = limits(&self.settings.print);
        let lk = limits_key(&lim);
        let mut out = Vec::new();
        let mut keep = std::collections::HashSet::new();
        for o in &layout.objects {
            let (turn, shift) = self.shown_place(o);
            let doc = &self.session.doc;
            let meshes: Vec<&Mesh> = o.object.parts.iter().filter_map(|id| doc.body(*id)).map(|b| b.mesh.as_ref()).collect();
            let key = hash_of((meshes.iter().map(|m| std::ptr::from_ref::<Mesh>(m) as usize).collect::<Vec<_>>(), quat_key(turn), lk));
            keep.insert(key);
            let f = match self.print.findings.get(&key) {
                Some(f) => f.clone(),
                None => {
                    let (merged, volume) = objects::merged(&meshes);
                    let pm = PMesh::new(&merged, turn);
                    let mut f = analysis::analyze(&pm, &lim);
                    f.volume = volume;
                    // The checks' own frame drops the object onto z = 0 the same way the plate does.
                    let f = Arc::new((pm, f));
                    self.print.findings.insert(key, f.clone());
                    f
                }
            };
            out.push((o.clone(), shift, f));
        }
        self.print.findings.retain(|k, _| keep.contains(k));
        out
    }

    /// Gaps between bodies, in the model as designed (touching pairs included: they tell which bodies print as one).
    fn print_clearances(&mut self) -> Gaps {
        let gap = limits(&self.settings.print).gap.max(objects::TOUCH * 2.0);
        let key = hash_of((self.session.content_revision, gap.to_bits()));
        if let Some((k, c)) = &self.print.clearances
            && *k == key
        {
            return c.clone();
        }
        let doc = &self.session.doc;
        let shown: Vec<&Body> = doc.bodies.iter().filter(|b| doc.item_shown(b.id)).take(200).collect();
        let meshes: Vec<PMesh> = shown.iter().map(|b| PMesh::new(&b.mesh, DQuat::IDENTITY)).collect();
        let list: Vec<(ItemId, ItemId, Clearance)> =
            analysis::clearances(&meshes, gap, 1.0).into_iter().map(|c| (shown[c.a].id, shown[c.b].id, c)).collect();
        let c = Arc::new(list);
        self.print.clearances = Some((key, c.clone()));
        c
    }

    /// Snug fits between parts printed apart: different objects closer than the limit, or running into each other
    /// (a part sits against its own object on purpose). Fits marked as meant included.
    fn snug_fits(&mut self) -> Vec<(ItemId, ItemId, Clearance)> {
        let gap = limits(&self.settings.print).gap;
        let clear = self.print_clearances();
        let layout = self.print_layout();
        clear
            .iter()
            .filter(|(a, b, c)| (c.overlap || c.min < gap) && !layout.placed(*a).is_some_and(|o| o.object.parts.contains(b)))
            .cloned()
            .collect()
    }

    /// The snug fits worth a warning: those not marked as meant.
    fn tight_fits(&mut self) -> Vec<(ItemId, ItemId, Clearance)> {
        let mut list = self.snug_fits();
        list.retain(|(a, b, _)| !self.session.doc.print.fit_meant(*a, *b));
        list
    }

    fn side_hole_count(&mut self, id: ItemId) -> usize {
        let key = (id, hash_of((self.session.content_revision, quat_key(self.session.doc.print.pose(id)))));
        if let Some(n) = self.print.holes.get(&key) {
            return *n;
        }
        let n = shapecraft_engine::print::side_holes(&self.session, id, 1.5).map_or(0, |h| h.len());
        self.print.holes.retain(|(b, _), _| *b != id);
        self.print.holes.insert(key, n);
        n
    }

    /// The checks painted on the objects, the islands as dots, the prime towers' corners, the build volume as lines.
    pub(crate) fn print_overlays(&mut self) -> Vec<Overlay> {
        let _ = self.print_scene();
        let prefs = self.settings.print.clone();
        let lim = limits(&prefs);
        let mut out = Vec::new();
        let found = self.print_findings();
        for (_, shift, pf) in &found {
            let (pm, f) = (&pf.0, &pf.1);
            // The checks ran on the object turned but not dropped: drop it the same way, then onto its plate.
            let d = *shift;
            let tris =
                |list: &mut dyn Iterator<Item = u32>| -> Vec<[DVec3; 3]> { list.map(|t| pm.corners(t as usize).map(|p| p + d)).collect() };
            let mut paint = |tris: Vec<[DVec3; 3]>, c: Rgba| {
                if !tris.is_empty() {
                    out.push(Overlay::Paint { tris, color: c });
                }
            };
            if prefs.overhangs {
                paint(tris(&mut f.steep.iter().copied()), Rgba(240, 170, 40, 120));
                let in_long: std::collections::HashSet<u32> = f
                    .spans
                    .iter()
                    .filter(|s| s.kind == SpanKind::Bridge && s.length > lim.bridge)
                    .flat_map(|s| s.tris.iter().copied())
                    .collect();
                paint(tris(&mut f.support.iter().copied().filter(|t| !in_long.contains(t))), Rgba(226, 58, 48, 165));
            }
            if prefs.bridges {
                for s in f.spans.iter().filter(|s| s.kind == SpanKind::Bridge) {
                    let c = if s.length > lim.bridge { Rgba(220, 60, 210, 170) } else { Rgba(70, 150, 255, 95) };
                    paint(tris(&mut s.tris.iter().copied()), c);
                }
            }
            if prefs.thin {
                paint(tris(&mut f.thin.iter().map(|x| x.0)), Rgba(150, 90, 255, 175));
            }
            if prefs.gaps {
                paint(tris(&mut f.narrow.iter().map(|x| x.0)), Rgba(40, 210, 230, 165));
            }
            if prefs.islands {
                for p in &f.islands {
                    out.push(Overlay::Dot { p: *p + d, color: Rgba(255, 70, 60, 255), size: 9.0 });
                }
            }
        }
        if prefs.clearances {
            for (a, b, c) in self.tight_fits() {
                for (id, list) in [(a, &c.tris_a), (b, &c.tris_b)] {
                    let (Some(src), Some((q, shift))) = (self.session.doc.body(id), self.print.placed.get(&id).copied()) else { continue };
                    let pm = PMesh::new(&src.mesh, DQuat::IDENTITY);
                    let tris: Vec<[DVec3; 3]> = list.iter().map(|(t, _)| pm.corners(*t as usize).map(|p| q * p + shift)).collect();
                    if !tris.is_empty() {
                        let col = if c.overlap { Rgba(255, 40, 40, 190) } else { Rgba(255, 128, 0, 180) };
                        out.push(Overlay::Paint { tris, color: col });
                    }
                }
            }
        }
        let layout = self.print_layout();
        // The object being dragged: its outline on the plate, red where it would land on another object.
        if let Some(d) = self.print.drag
            && let Some(o) = layout.placed(d.root)
            && o.hull.len() >= 3
        {
            let moved: Vec<DVec2> = o.hull.iter().map(|p| *p + d.offset).collect();
            // Over another object it's drawn on that one's top, where it can be seen.
            let top = layout
                .objects
                .iter()
                .filter(|x| x.object.root != d.root && x.on_plate && layout_mod::outlines_overlap(&moved, &x.hull))
                .map(|x| x.size.z)
                .reduce(f64::max);
            let col = if top.is_some() { Rgba(255, 70, 60, 230) } else { Rgba(80, 150, 255, 220) };
            let z = top.map_or(0.06, |t| t + 0.1);
            for k in 0..moved.len() {
                let (a, b) = (moved[k], moved[(k + 1) % moved.len()]);
                out.push(Overlay::Edge { a: a.extend(z), b: b.extend(z), color: col, width: 2.0 });
            }
        }
        let [x, y, z] = layout.bed;
        for (i, pl) in layout.plates.iter().enumerate() {
            let o = DVec3::new(pl.origin.x, pl.origin.y, 0.0);
            // The prime tower's corner, kept free on a plate of several colours.
            if let Some([tx, ty, tw, td]) = pl.tower {
                let q = [
                    DVec3::new(tx, ty, 0.05),
                    DVec3::new(tx + tw, ty, 0.05),
                    DVec3::new(tx + tw, ty + td, 0.05),
                    DVec3::new(tx, ty + td, 0.05),
                ];
                out.push(Overlay::Paint { tris: vec![[q[0], q[1], q[2]], [q[0], q[2], q[3]]], color: Rgba(150, 160, 180, 46) });
                for k in 0..4 {
                    out.push(Overlay::Edge { a: q[k], b: q[(k + 1) % 4], color: Rgba(170, 180, 200, 120), width: 1.0 });
                }
            }
            // The build volume; the plate looked at a little brighter when there are several.
            let c = if layout.plates.len() > 1 && i == self.print.plate { Rgba(140, 160, 200, 120) } else { Rgba(120, 132, 156, 70) };
            let corners = [o, o + DVec3::new(x, 0.0, 0.0), o + DVec3::new(x, y, 0.0), o + DVec3::new(0.0, y, 0.0)];
            for k in 0..4 {
                let (a, b) = (corners[k], corners[(k + 1) % 4]);
                out.push(Overlay::Edge { a: a + DVec3::Z * z, b: b + DVec3::Z * z, color: c, width: 1.0 });
                out.push(Overlay::Edge { a, b: a + DVec3::Z * z, color: c, width: 1.0 });
                if !self.plate_shown() {
                    out.push(Overlay::Edge { a, b, color: c, width: 1.2 });
                }
            }
        }
        out
    }

    /// Fits the view to the plates, the first frame in the workspace.
    pub(crate) fn print_frame(&mut self) {
        if self.print.framed {
            return;
        }
        self.print.framed = true;
        let layout = self.print_layout();
        let [x, y, z] = layout.bed;
        let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        for pl in &layout.plates {
            lo = lo.min(DVec3::new(pl.origin.x, pl.origin.y, 0.0));
            hi = hi.max(DVec3::new(pl.origin.x + x, pl.origin.y + y, z * 0.35));
        }
        if !lo.is_finite() {
            (lo, hi) = (DVec3::ZERO, DVec3::new(x, y, z * 0.35));
        }
        let mut c = self.camera;
        c.fit(lo, hi);
        self.animate_to(c);
    }

    /// Turns the view to one plate.
    pub(crate) fn print_frame_plate(&mut self, i: usize) {
        let layout = self.print_layout();
        let Some(pl) = layout.plates.get(i) else { return };
        self.print.plate = i;
        self.print.framed = true;
        let [x, y, z] = layout.bed;
        let mut c = self.camera;
        c.fit(DVec3::new(pl.origin.x, pl.origin.y, 0.0), DVec3::new(pl.origin.x + x, pl.origin.y + y, z * 0.35));
        self.animate_to(c);
    }

    /// Selects a whole print object (every part of it).
    fn select_object(&mut self, body: ItemId, add: bool) {
        let layout = self.print_layout();
        let parts: Vec<ItemId> = layout.placed(body).map_or(vec![body], |o| o.object.parts.clone());
        if let Some(o) = layout.placed(body) {
            self.print.plate = o.plate;
        }
        let picks: Vec<Pick> = parts.iter().map(|b| Pick::Body { body: *b }).collect();
        if add {
            if picks.iter().all(|p| self.session.selection.contains(p)) {
                self.session.selection.retain(|p| !picks.contains(p));
            } else {
                for p in picks {
                    if !self.session.selection.contains(&p) {
                        self.session.selection.push(p);
                    }
                }
            }
        } else {
            self.session.selection = picks;
        }
    }

    /// A press on an object and a drag slides it along the plates (onto another one, too); let go and it stays put
    /// there. True while the drag is this one's.
    pub(crate) fn print_drags(&mut self, ui: &Ui, resp: &egui::Response) -> bool {
        let floor = |ws: &Self, at: egui::Pos2, z: f64| -> Option<DVec2> {
            let (o, d) = ws.camera.ray(ws.local(at), ws.size());
            (d.z.abs() > 1e-9)
                .then(|| {
                    let t = (z - o.z) / d.z;
                    let p = o + d * t;
                    DVec2::new(p.x, p.y)
                })
                .filter(|p| p.is_finite())
        };
        if self.print.drag.is_none()
            && !self.print.lay_on_face
            && resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
            && let Some((pick, hit)) = self.pick_at(at)
            && let Some(body) = pick.body().filter(|b| !is_plate(*b))
            && let Some(o) = self.print_layout().placed(body).cloned()
            && let Some(from) = floor(self, at, hit.z)
        {
            self.select_object(o.object.root, false);
            self.print.drag = Some(PlaceDrag { root: o.object.root, from, z: hit.z, offset: DVec2::ZERO });
        }
        let Some(mut d) = self.print.drag else { return false };
        if let Some(at) = ui.input(|i| i.pointer.interact_pos())
            && let Some(p) = floor(self, at, d.z)
        {
            d.offset = p - d.from;
            self.print.drag = Some(d);
        }
        if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
            self.print.drag = None;
            self.print.scene = None;
            let layout = self.print_layout();
            let Some(o) = layout.placed(d.root) else { return true };
            if d.offset.length() < 0.5 {
                return true;
            }
            let Some(here) = layout.plates.get(o.plate) else { return true };
            let world = here.origin + o.center + d.offset;
            // Let go beside the plates: the nearest one takes it (kept inside its edge).
            let [bw, bd, _] = layout.bed;
            let off = |pl: &layout_mod::PlateOut| {
                let q = world - pl.origin;
                DVec2::new((-q.x).max(q.x - bw).max(0.0), (-q.y).max(q.y - bd).max(0.0)).length()
            };
            let Some(k) = layout
                .plate_at(world)
                .or_else(|| (0..layout.plates.len()).min_by(|a, b| off(&layout.plates[*a]).total_cmp(&off(&layout.plates[*b]))))
            else {
                return true;
            };
            let at = world - layout.plates[k].origin;
            let at = [(at.x * 10.0).round() / 10.0, (at.y * 10.0).round() / 10.0];
            // Everything else on the plates it leaves and joins stays where it is now (as in a slicer).
            let keep: Vec<serde_json::Value> = layout
                .objects
                .iter()
                .filter(|x| x.object.root != d.root && x.on_plate && (x.plate == o.plate || x.plate == k))
                .map(|x| json!({ "item": x.object.root.0, "plate": x.plate, "at": [x.center.x, x.center.y], "turned": x.turned }))
                .collect();
            let _ = self.run("print_place", json!({ "items": [d.root.0], "plate": k, "at": at, "turned": o.turned, "keep": keep }));
            self.print.plate = k;
        }
        true
    }

    /// A click in the Print workspace: lays the object on the face when asked, else picks the whole object (or the
    /// plate, to look at it).
    pub(crate) fn print_click(&mut self, at: egui::Pos2, shift: bool) {
        let hit = self.pick_at(at).map(|(p, _)| p);
        if let Some(b) = hit.and_then(|p| p.body()).filter(|b| is_plate(*b)) {
            let i = ((b.0 - PLATE_BODY.0) / 3) as usize;
            if !self.print.lay_on_face {
                self.print.plate = i;
                if !shift {
                    self.session.selection.clear();
                }
                return;
            }
        }
        let pick = hit.filter(|p| !p.body().is_some_and(is_plate));
        if self.print.lay_on_face {
            self.print.lay_on_face = false;
            if let Some(Pick::Face { body, face }) = pick
                && let Some(b) = self.session.doc.body(body)
            {
                // The face's outward normal in the model (area-weighted over its triangles) goes down.
                let pm = PMesh::new(&b.mesh, DQuat::IDENTITY);
                let n: DVec3 = (0..pm.tris.len()).filter(|t| pm.faces[*t] == face).map(|t| pm.n[t] * pm.area[t]).sum();
                if n.length() > 1e-12 {
                    let d = n.normalize();
                    let root = self.print_layout().placed(body).map_or(body, |o| o.object.root);
                    let _ = self.run("print_pose", json!({ "items": [root.0], "down": [d.x, d.y, d.z], "as_object": false }));
                    self.select_object(root, false);
                    return;
                }
            }
            self.toast("Click a flat face to lay the object on");
            return;
        }
        match pick.and_then(|p| p.body()) {
            Some(body) => self.select_object(body, shift),
            None if !shift => self.session.selection.clear(),
            None => {}
        }
    }

    /// The object selected (its main body), if any.
    fn print_selected(&mut self) -> Option<ItemId> {
        let first = self.session.selection.iter().find_map(Pick::body).filter(|b| !is_plate(*b))?;
        Some(self.print_layout().placed(first).map_or(first, |o| o.object.root))
    }

    /// The objects selected (their main bodies), in order.
    fn print_selected_all(&mut self) -> Vec<ItemId> {
        let layout = self.print_layout();
        let mut out: Vec<ItemId> = Vec::new();
        for b in self.session.selection.iter().filter_map(Pick::body).filter(|b| !is_plate(*b)) {
            let r = layout.placed(b).map_or(b, |o| o.object.root);
            if !out.contains(&r) {
                out.push(r);
            }
        }
        out
    }
}

// ---- the panel ----

/// A section's title as Visualization draws them: a hairline above, bold white, a chevron that folds it. Returns
/// whether it's open.
fn section(ws: &mut Workspace, ui: &mut Ui, title: &'static str) -> bool {
    let w = ui.available_width();
    ui.add_space(8.0);
    let (line, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
    ui.painter()
        .line_segment([pos2(line.left(), line.top() + 0.5), pos2(line.right(), line.top() + 0.5)], Stroke::new(1.0, theme::c(0x3e3d3e)));
    heading_row(ws, ui, title)
}

/// The first section's title (no line above it).
fn heading_row(ws: &mut Workspace, ui: &mut Ui, title: &'static str) -> bool {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let open = !ws.print.closed.contains(&title);
    let p = ui.painter();
    p.text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, crate::i18n::tr_s(title), theme::strong(13.5), Tokens::text_strong());
    let chev = Rect::from_center_size(pos2(r.right() - 8.0, r.center().y), vec2(9.0, 9.0));
    let icon = if open { crate::icons::Icon::ChevronDown } else { crate::icons::Icon::ChevronRight };
    crate::icons::paint(p, chev, icon, if resp.hovered() { Tokens::text() } else { Tokens::text_dim() });
    if resp.clicked() {
        if open {
            ws.print.closed.push(title);
        } else {
            ws.print.closed.retain(|t| *t != title);
        }
    }
    ui.add_space(4.0);
    !ws.print.closed.contains(&title)
}

/// Rows grouped on a rounded card, as Visualization's lists sit.
fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(theme::c(0x2e2e30))
        .stroke(Stroke::new(1.0, theme::c(0x39393b)))
        .corner_radius(radius(8))
        .inner_margin(egui::Margin::symmetric(4, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner
}

/// A quiet line in a card where there's nothing to show yet.
fn hint(ui: &mut Ui, text: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    ui.painter().text(r.center(), Align2::CENTER_CENTER, crate::i18n::tr_s(text), theme::body(12.0), Tokens::text_faint());
}

/// A figure on its own small card: a dim label over a big value.
fn stat(ui: &mut Ui, r: Rect, label: &str, value: &str, sub: &str) {
    let p = ui.painter();
    p.rect_filled(r, radius(8), theme::c(0x2e2e30));
    p.rect_stroke(r, radius(8), Stroke::new(1.0, theme::c(0x39393b)), StrokeKind::Inside);
    p.text(pos2(r.left() + 10.0, r.top() + 13.0), Align2::LEFT_CENTER, crate::i18n::tr_s(label), theme::body(10.5), Tokens::text_dim());
    p.text(pos2(r.left() + 10.0, r.top() + 33.0), Align2::LEFT_CENTER, value, theme::strong(16.0), Tokens::text_strong());
    if !sub.is_empty() {
        p.text(pos2(r.left() + 10.0, r.bottom() - 11.0), Align2::LEFT_CENTER, sub, theme::body(10.5), Tokens::text_faint());
    }
}

/// A row: a swatch, a label, a value at the right and a switch when `on` is given. Returns whether the switch was
/// clicked.
fn check_row(ui: &mut Ui, swatch: Option<Color32>, label: &str, value: &str, warn: bool, on: Option<bool>) -> bool {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() && on.is_some() {
        p.rect_filled(r, radius(5), Tokens::row_hover());
    }
    let mut x = r.left() + 6.0;
    if let Some(c) = swatch {
        let faded = on == Some(false);
        p.circle_filled(pos2(x + 6.0, r.center().y), 5.0, if faded { c.gamma_multiply(0.3) } else { c });
        x += 18.0;
    }
    p.text(pos2(x, r.center().y), Align2::LEFT_CENTER, crate::i18n::tr_s(label), theme::body(12.5), Tokens::text());
    let vx = if on.is_some() { r.right() - 40.0 } else { r.right() - 6.0 };
    let col = if warn { theme::c(0xff8a65) } else { Tokens::text_dim() };
    p.text(pos2(vx, r.center().y), Align2::RIGHT_CENTER, crate::i18n::tr_s(value), theme::body(12.0), col);
    if let Some(on) = on {
        let t = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(26.0, 15.0));
        p.rect_filled(t, radius(8), if on { Tokens::accent() } else { theme::c(0x4a4a4c) });
        let knob = if on { t.right() - 7.5 } else { t.left() + 7.5 };
        p.circle_filled(pos2(knob, t.center().y), 5.8, Color32::WHITE);
    }
    on.is_some() && resp.clicked()
}

fn button(ui: &mut Ui, label: &str, primary: bool, enabled: bool) -> bool {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fill = match (primary, enabled, resp.hovered()) {
        (_, false, _) => theme::c(0x333234),
        (true, _, true) => theme::c(0x3a62e8),
        (true, _, false) => theme::c(0x2f55d4),
        (false, _, true) => Tokens::button_hover(),
        (false, _, false) => theme::c(0x3a393b),
    };
    p.rect_filled(r, radius(6), fill);
    let ink = if enabled { Color32::WHITE } else { Tokens::text_faint() };
    p.text(r.center(), Align2::CENTER_CENTER, crate::i18n::tr_s(label), theme::body(12.5), ink);
    ui.add_space(4.0);
    enabled && resp.clicked()
}

fn number(ui: &mut Ui, label: &str, unit: &str, v: &mut f64, lo: f64, hi: f64, id: &str) -> bool {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, crate::i18n::tr_s(label), theme::body(12.5), Tokens::text());
    let field = Rect::from_min_max(pos2(r.right() - 92.0, r.top() + 2.0), pos2(r.right() - 30.0, r.bottom() - 2.0));
    ui.painter().rect_filled(field, radius(4), theme::c(0x2a2a2c));
    ui.painter().rect_stroke(field, radius(4), Stroke::new(1.0, theme::c(0x3a3a3c)), StrokeKind::Inside);
    ui.painter().text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, unit, theme::body(11.5), Tokens::text_dim());
    let key = ui.scope_id().with(("print-num", id));
    let mut text: String = ui.ctx().data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| trim(*v));
    let resp = ui.put(
        field.shrink2(vec2(5.0, 1.0)),
        egui::TextEdit::singleline(&mut text).frame(egui::Frame::NONE).font(theme::body(12.0)).align(egui::Align2::RIGHT_CENTER),
    );
    let mut changed = false;
    if resp.has_focus() {
        ui.ctx().data_mut(|d| d.insert_temp(key, text.clone()));
    } else {
        ui.ctx().data_mut(|d| d.remove::<String>(key));
    }
    if resp.changed()
        && let Ok(n) = text.trim().replace(',', ".").parse::<f64>()
        && n.is_finite()
    {
        let n = n.clamp(lo, hi);
        if (n - *v).abs() > 1e-12 {
            *v = n;
            changed = true;
        }
    }
    changed
}

fn trim(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn swatch_of(rgb: [f32; 3]) -> Color32 {
    Color32::from_rgb((rgb[0] * 255.0).round() as u8, (rgb[1] * 255.0).round() as u8, (rgb[2] * 255.0).round() as u8)
}

/// Height of the panel's foot: Printer and Slicer rows, Send, Exit.
const FOOT_H: f32 = 136.0;

/// The Print panel (in the right-hand column): the checks and tools scroll; the printer, the slicer and Send stay at
/// the foot.
pub(super) fn sidebar(ws: &mut Workspace, ui: &mut Ui, r: Rect) {
    let _ = super::panels::panel(ui, r, ws.glass());
    let title = Rect::from_min_size(r.min + vec2(14.0, 10.0), vec2(r.width() - 28.0, 22.0));
    ui.painter().text(title.left_center(), Align2::LEFT_CENTER, crate::i18n::tr_s("Print"), theme::strong(15.0), Tokens::text_strong());
    let foot = Rect::from_min_max(pos2(r.left() + 12.0, r.bottom() - 8.0 - FOOT_H), pos2(r.right() - 14.0, r.bottom() - 8.0));
    let body = Rect::from_min_max(pos2(r.left() + 12.0, title.bottom() + 6.0), pos2(r.right() - 6.0, foot.top() - 6.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    let scrolled = egui::ScrollArea::vertical().id_salt("print-scroll").show(&mut child, |ui| {
        ui.set_width(body.width() - 8.0);
        if printer_card(ws, ui) {
            printer_section(ws, ui);
        }
        let sum = summary(ws);
        if sum.objects > 0 {
            ui.add_space(8.0);
            status_banner(ui, sum.issues());
        }
        plates_section(ws, ui, &sum);
        checks_section(ws, ui, &sum);
        orient_section(ws, ui);
        fixes_section(ws, ui);
        colours_section(ws, ui);
        estimate_section(ws, ui);
        ui.add_space(10.0);
    });
    // A list hanging from a row that scrolled away closes.
    if let Some((_, at)) = ws.print.menu
        && body.contains(at.center())
        && !scrolled.inner_rect.intersects(at)
    {
        ws.print.menu = None;
    }
    ui.painter()
        .line_segment([pos2(foot.left(), foot.top() - 3.0), pos2(foot.right(), foot.top() - 3.0)], Stroke::new(1.0, Tokens::divider()));
    let mut f = ui.new_child(egui::UiBuilder::new().max_rect(foot.shrink2(vec2(0.0, 4.0))));
    foot_rows(ws, &mut f);
    menus(ws, ui, r);
}

/// The foot: where it prints, which slicer opens it, and Send.
fn foot_rows(ws: &mut Workspace, ui: &mut Ui) {
    let pr = printer(&ws.settings.print);
    let slicer = super::slicers::pick(&ws.settings.slicer);
    if let Some(at) = picker_row(ui, "Printer", &pr.name(), "", ws.print.menu.is_some_and(|m| m.0 == PrintMenu::Printer)) {
        toggle_menu(ws, PrintMenu::Printer, at);
    }
    if let Some(at) = picker_row(ui, "Slicer", &crate::i18n::tr_s(&slicer), "", ws.print.menu.is_some_and(|m| m.0 == PrintMenu::Slicer)) {
        toggle_menu(ws, PrintMenu::Slicer, at);
    }
    ui.add_space(4.0);
    let label = crate::i18n::tr_s(format!("Send to {}", crate::i18n::tr_s(&slicer)));
    if button(ui, &label, true, !ws.session.doc.bodies.is_empty()) {
        ws.settings.slicer = slicer;
        ws.app_request = Some(crate::menubar::AppAction::SendToSlicer);
    }
    if button(ui, "Exit Print", false, true) {
        ws.toggle_print();
    }
}

fn toggle_menu(ws: &mut Workspace, which: PrintMenu, at: Rect) {
    ws.print.menu = if ws.print.menu.is_some_and(|m| m.0 == which && m.1 == at) { None } else { Some((which, at)) };
}

/// A row with a label at the left and a pop-down button holding the choice (and a quieter detail). Returns the
/// button's rect when it was clicked.
fn picker_row(ui: &mut Ui, label: &str, choice: &str, detail: &str, open: bool) -> Option<Rect> {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 2.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tr_s(label),
        theme::body(12.5),
        Tokens::text_dim(),
    );
    let field = Rect::from_min_max(pos2(r.left() + 62.0, r.top() + 2.0), pos2(r.right(), r.bottom() - 2.0));
    let resp = ui.interact(field, ui.scope_id().with(("print-pick", label)), Sense::click());
    let fill = if open {
        theme::c(0x2f55d4)
    } else if resp.hovered() {
        Tokens::button_hover()
    } else {
        theme::c(0x343335)
    };
    let p = ui.painter();
    p.rect_filled(field, radius(6), fill);
    p.text(pos2(field.right() - 10.0, field.center().y), Align2::RIGHT_CENTER, "▾", theme::body(11.0), Tokens::text());
    let mut right = field.right() - 24.0;
    if !detail.is_empty() {
        let g = p.layout_no_wrap(detail.to_string(), theme::body(11.0), if open { Tokens::text() } else { Tokens::text_dim() });
        right -= g.size().x;
        p.galley(pos2(right, field.center().y - g.size().y / 2.0), g, Tokens::text_dim());
        right -= 8.0;
    }
    let room = (right - field.left() - 10.0).max(20.0);
    let g = p.layout(choice.to_string(), theme::strong(12.5), Tokens::text_strong(), f32::INFINITY);
    let g =
        if g.size().x > room { p.layout(elide(choice, room, ui), theme::strong(12.5), Tokens::text_strong(), f32::INFINITY) } else { g };
    p.galley(pos2(field.left() + 10.0, field.center().y - g.size().y / 2.0), g, Tokens::text_strong());
    resp.clicked().then_some(field)
}

/// `text` cut to fit `room` points, ending in "…".
fn elide(text: &str, room: f32, ui: &Ui) -> String {
    let fits = |t: &str| ui.painter().layout_no_wrap(t.to_string(), theme::strong(12.5), Color32::WHITE).size().x <= room;
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len()).rev().map(|n| format!("{}…", chars[..n].iter().collect::<String>())).find(|t| fits(t)).unwrap_or_else(|| "…".into())
}

/// One line of a pop-down: a group heading, or a choice with a quieter detail at the right.
enum Entry {
    Head(String),
    Item { label: String, detail: String, current: bool },
}

/// The open pop-down, floating over the panel (nothing under it moves): below its row when it fits, else above,
/// else on the roomier side with a scroll; always inside the window.
fn menus(ws: &mut Workspace, ui: &mut Ui, panel: Rect) {
    let Some((which, at)) = ws.print.menu else { return };
    let (entries, ids): (Vec<Entry>, Vec<String>) = match which {
        PrintMenu::Printer => {
            let mut e = Vec::new();
            let mut ids = Vec::new();
            let mut brand = "";
            for p in printers::PRINTERS.iter().map(Some).chain([None]) {
                let (b, label, id, detail) = match p {
                    Some(p) => (p.brand, p.model.to_string(), p.id, format!("{}×{}×{}", p.size[0], p.size[1], p.size[2])),
                    None => ("Other", crate::i18n::tr_s("Custom size"), "custom", String::new()),
                };
                if b != brand {
                    brand = b;
                    e.push(Entry::Head(crate::i18n::tr_s(b)));
                    ids.push(String::new());
                }
                let current = ws.settings.print.printer == id || (id == "custom" && printers::find(&ws.settings.print.printer).is_none());
                e.push(Entry::Item { label, detail, current });
                ids.push(id.to_string());
            }
            (e, ids)
        }
        PrintMenu::Slicer => {
            let now = super::slicers::pick(&ws.settings.slicer);
            let names = super::slicers::choices();
            let e = names.iter().map(|n| Entry::Item { label: crate::i18n::tr_s(n), detail: String::new(), current: *n == now }).collect();
            (e, names.iter().map(|n| (*n).to_string()).collect())
        }
        PrintMenu::Material => {
            let now = &ws.settings.print.material;
            let e = MATERIALS
                .iter()
                .map(|(n, d)| Entry::Item { label: (*n).to_string(), detail: format!("{d:.2} g/cm³"), current: n == now })
                .collect();
            (e, MATERIALS.iter().map(|(n, _)| (*n).to_string()).collect())
        }
        PrintMenu::BodyMaterial => {
            let now = ws.print_selected().and_then(|r| ws.session.doc.print.material(r).map(str::to_string));
            let default = ws.settings.print.material.clone();
            let mut e = vec![Entry::Item {
                label: crate::i18n::tr_s(format!("Default ({default})")),
                detail: String::new(),
                current: now.is_none(),
            }];
            let mut ids = vec![String::new()];
            for (n, _) in MATERIALS {
                e.push(Entry::Item { label: (*n).to_string(), detail: String::new(), current: now.as_deref() == Some(*n) });
                ids.push((*n).to_string());
            }
            (e, ids)
        }
        PrintMenu::MoveTo => {
            let layout = ws.print_layout();
            let sel = ws.print_selected();
            let at = sel.and_then(|r| layout.placed(r)).map(|o| o.plate);
            let kept = sel.is_some_and(|r| ws.session.doc.print.pin(r).is_some());
            let mut e = Vec::new();
            let mut ids = Vec::new();
            for (i, pl) in layout.plates.iter().enumerate() {
                e.push(Entry::Item {
                    label: format!("{}  {}", i + 1, plate_title(i, &pl.name)),
                    detail: String::new(),
                    current: kept && at == Some(i),
                });
                ids.push(format!("plate:{i}"));
            }
            e.push(Entry::Item { label: crate::i18n::tr_s("New Plate"), detail: String::new(), current: false });
            ids.push("new".into());
            e.push(Entry::Item { label: crate::i18n::tr_s("Wherever It Fits"), detail: String::new(), current: !kept });
            ids.push("auto".into());
            (e, ids)
        }
        PrintMenu::Plate(i) => {
            let e = vec![
                Entry::Item { label: crate::i18n::tr_s("Rename"), detail: String::new(), current: false },
                Entry::Item { label: crate::i18n::tr_s("Let Its Objects Go Anywhere"), detail: String::new(), current: false },
                Entry::Item { label: crate::i18n::tr_s("Remove Plate"), detail: String::new(), current: false },
            ];
            let _ = i;
            (e, vec!["rename".into(), "free".into(), "remove".into()])
        }
    };
    let width = at.width().max(panel.width() - 24.0).max(220.0);
    let bounds = ui.ctx().content_rect().shrink(8.0);
    let (picked, close) = dropdown(ui, which, at, width, bounds, &entries);
    if let Some(i) = picked
        && let Some(id) = ids.get(i).cloned()
    {
        ws.print.menu = None;
        match which {
            PrintMenu::Printer => {
                ws.settings.print.printer = id;
                ws.print.framed = false;
                ws.print_frame();
            }
            PrintMenu::Slicer => ws.settings.slicer = id,
            PrintMenu::Material => {
                if let Some((n, d)) = MATERIALS.iter().find(|(n, _)| *n == id) {
                    ws.settings.print.material = (*n).to_string();
                    ws.settings.print.density = *d;
                }
            }
            PrintMenu::BodyMaterial => {
                // Every body of the picked objects (an object's parts print in its material).
                let layout = ws.print_layout();
                let mut items: Vec<u64> = Vec::new();
                for r in ws.print_selected_all() {
                    let parts = layout.placed(r).map_or(vec![r], |o| o.object.parts.clone());
                    items.extend(parts.iter().map(|p| p.0));
                }
                let material = if id.is_empty() { serde_json::Value::Null } else { json!(id) };
                let _ = ws.run("print_material", json!({ "items": items, "material": material }));
            }
            PrintMenu::MoveTo => {
                let roots: Vec<u64> = ws.print_selected_all().iter().map(|r| r.0).collect();
                let layout = ws.print_layout();
                let count = layout.plates.len();
                // The rest stays where it is now.
                let now: Vec<Vec<u64>> = (0..count)
                    .map(|i| layout.objects.iter().filter(|o| o.plate == i && o.on_plate).map(|o| o.object.root.0).collect())
                    .collect();
                if let Some(n) = id.strip_prefix("plate:").and_then(|n| n.parse::<usize>().ok()) {
                    let _ = ws.run("print_plate", json!({ "action": "move", "plate": n, "items": roots, "layout": now }));
                } else if id == "new" {
                    let _ = ws.run("print_plate", json!({ "action": "move", "plate": count, "items": roots, "layout": now }));
                } else {
                    let _ = ws.run("print_plate", json!({ "action": "auto", "items": roots }));
                }
            }
            PrintMenu::Plate(i) => match id.as_str() {
                "rename" => {
                    let name = ws.print_layout().plates.get(i).map(|p| p.name.clone()).unwrap_or_default();
                    ws.print.renaming = Some((i, name));
                }
                "free" => {
                    let layout = ws.print_layout();
                    let roots: Vec<u64> = layout.objects.iter().filter(|o| o.plate == i).map(|o| o.object.root.0).collect();
                    if !roots.is_empty() {
                        let _ = ws.run("print_plate", json!({ "action": "auto", "items": roots }));
                    }
                }
                _ => {
                    let _ = ws.run("print_plate", json!({ "action": "remove", "plate": i }));
                }
            },
        }
    } else if close {
        ws.print.menu = None;
    }
}

/// Where a pop-down of `height` goes for a row at `at`: its rect, inside `bounds`.
fn drop_rect(at: Rect, width: f32, height: f32, bounds: Rect) -> Rect {
    let below = bounds.bottom() - at.bottom() - 4.0;
    let above = at.top() - bounds.top() - 4.0;
    let (top, h) = if height <= below {
        (at.bottom() + 4.0, height)
    } else if height <= above {
        (at.top() - 4.0 - height, height)
    } else if below >= above {
        (at.bottom() + 4.0, below)
    } else {
        (bounds.top(), above)
    };
    let left = at.left().min(bounds.right() - width).max(bounds.left());
    Rect::from_min_size(pos2(left, top), vec2(width.min(bounds.width()), h.max(40.0)))
}

/// Draws the pop-down; returns the clicked entry and whether it should close (a click outside, Escape).
fn dropdown(ui: &mut Ui, which: PrintMenu, at: Rect, width: f32, bounds: Rect, entries: &[Entry]) -> (Option<usize>, bool) {
    const ROW: f32 = 24.0;
    const HEAD: f32 = 22.0;
    let height: f32 = entries.iter().map(|e| if matches!(e, Entry::Head(_)) { HEAD } else { ROW }).sum::<f32>() + 10.0;
    let rect = drop_rect(at, width, height, bounds);
    let id = ui.scope_id().with(("print-menu", format!("{which:?}")));
    let first = ui.ctx().data_mut(|d| {
        let seen = d.get_temp::<Rect>(id) == Some(at);
        d.insert_temp(id, at);
        !seen
    });
    let mut picked = None;
    let shown = egui::Area::new(id).fixed_pos(rect.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        let (frame, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        ui.painter().rect_filled(frame, radius(8), Tokens::banner());
        ui.painter().rect_stroke(frame, radius(8), Stroke::new(1.0, Tokens::chip_border()), StrokeKind::Inside);
        let inner = frame.shrink(5.0);
        let mut list = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        egui::ScrollArea::vertical().id_salt(("print-menu-scroll", format!("{which:?}"))).max_height(inner.height()).show(
            &mut list,
            |ui| {
                ui.set_width(inner.width());
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, e) in entries.iter().enumerate() {
                    match e {
                        Entry::Head(t) => {
                            let (r, _) = ui.allocate_exact_size(vec2(inner.width(), HEAD), Sense::hover());
                            ui.painter().text(
                                pos2(r.left() + 8.0, r.bottom() - 6.0),
                                Align2::LEFT_BOTTOM,
                                t,
                                theme::strong(11.0),
                                Tokens::text_faint(),
                            );
                        }
                        Entry::Item { label, detail, current } => {
                            let (r, resp) = ui.allocate_exact_size(vec2(inner.width(), ROW), Sense::click());
                            let p = ui.painter();
                            if resp.hovered() {
                                p.rect_filled(r, radius(5), theme::c(0x2453c9));
                            }
                            if *current {
                                p.text(
                                    pos2(r.left() + 8.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    "✓",
                                    theme::body(12.5),
                                    Tokens::text_strong(),
                                );
                                if first {
                                    resp.scroll_to_me(Some(egui::Align::Center));
                                }
                            }
                            p.text(
                                pos2(r.left() + 26.0, r.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                theme::body(12.5),
                                Tokens::text_strong(),
                            );
                            if !detail.is_empty() {
                                let ink = if resp.hovered() { Tokens::text() } else { Tokens::text_faint() };
                                p.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, detail, theme::body(11.0), ink);
                            }
                            if resp.clicked() {
                                picked = Some(i);
                            }
                        }
                    }
                }
            },
        );
    });
    crate::motion::include(ui.ctx(), shown.response.layer_id);
    let menu = shown.response.rect;
    let outside =
        !first && ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|q| !menu.contains(q) && !at.contains(q)));
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if picked.is_some() || outside || escape {
        ui.ctx().data_mut(|d| d.remove::<Rect>(id));
    }
    (picked, outside || escape)
}

/// The printer, up top where the panel starts: big enough to see what the checks are measured against, and a
/// click away from changing it.
fn printer_card(ws: &mut Workspace, ui: &mut Ui) -> bool {
    let pr = printer(&ws.settings.print);
    let shown = heading_row(ws, ui, "Printer");
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
    let open = ws.print.menu.is_some_and(|m| m.0 == PrintMenu::Printer && m.1 == r);
    let p = ui.painter();
    p.rect_filled(r, radius(8), if resp.hovered() || open { Tokens::button_hover() } else { theme::c(0x343335) });
    p.rect_stroke(r, radius(8), Stroke::new(1.0, if open { Tokens::accent() } else { theme::c(0x4a4a4c) }), StrokeKind::Inside);
    p.text(pos2(r.left() + 12.0, r.top() + 15.0), Align2::LEFT_CENTER, pr.name(), theme::strong(14.0), Tokens::text_strong());
    p.text(
        pos2(r.left() + 12.0, r.bottom() - 12.0),
        Align2::LEFT_CENTER,
        format!("{} × {} × {} mm", pr.size[0], pr.size[1], pr.size[2]),
        theme::body(11.5),
        Tokens::text_dim(),
    );
    p.text(
        pos2(r.right() - 12.0, r.center().y),
        Align2::RIGHT_CENTER,
        format!("{} ▾", crate::i18n::tr_s("Change")),
        theme::body(12.0),
        Tokens::accent(),
    );
    if resp.clicked() {
        toggle_menu(ws, PrintMenu::Printer, r);
    }
    ui.add_space(6.0);
    shown
}

fn printer_section(ws: &mut Workspace, ui: &mut Ui) {
    if printers::find(&ws.settings.print.printer).is_none() {
        let mut s = ws.settings.print.custom_size;
        let mut changed = false;
        for (k, label) in ["Width", "Depth", "Height"].iter().enumerate() {
            changed |= number(ui, label, "mm", &mut s[k], 10.0, 2000.0, &format!("size{k}"));
        }
        if changed {
            ws.settings.print.custom_size = s;
        }
    }
    let p = &mut ws.settings.print;
    card(ui, |ui| {
        if check_row(ui, None, "Show Plate", "", false, Some(p.plate)) {
            p.plate = !p.plate;
        }
        if p.plate && check_row(ui, None, "Printer Name on Plate", "", false, Some(p.brand)) {
            p.brand = !p.brand;
        }
        if check_row(ui, None, "Layer Lines", &format!("{} mm", trim(p.layer)), false, Some(p.layers)) {
            p.layers = !p.layers;
        }
    });
}

/// A plate's name as shown: "Plate 2" in the person's language unless they named it.
fn plate_title(i: usize, name: &str) -> String {
    if name == format!("Plate {}", i + 1) { crate::i18n::tr_s(name) } else { name.to_owned() }
}

/// Less support than this (mm²) isn't worth a warning: a few stray triangles of a curve.
const SOME_SUPPORT: f64 = 25.0;

/// What the checks found over every object and plate.
#[derive(Default)]
struct Summary {
    objects: usize,
    support: f64,
    long: usize,
    longest: f64,
    islands: usize,
    thin: usize,
    thinnest: f64,
    narrow: usize,
    /// Objects too big for a plate, or for the plate they're kept on.
    misfits: usize,
    small_base: usize,
    tight: usize,
    /// Plates printing more colours than the filament slots, and plates with no room for a prime tower.
    over_slots: usize,
    no_tower: usize,
    /// Pairs of objects put down on top of each other.
    overlapping: usize,
    /// Per object (main body): something on it needs a look.
    flagged: Vec<ItemId>,
    /// Per object (main body): filament grams and minutes.
    est: HashMap<ItemId, analysis::Estimate>,
}

impl Summary {
    fn issues(&self) -> usize {
        [
            self.support >= SOME_SUPPORT,
            self.long > 0,
            self.islands > 0,
            self.thin > 0,
            self.narrow > 0,
            self.tight > 0,
            self.misfits > 0,
            self.small_base > 0,
            self.over_slots > 0,
            self.no_tower > 0,
            self.overlapping > 0,
        ]
        .iter()
        .filter(|b| **b)
        .count()
    }
}

fn summary(ws: &mut Workspace) -> Summary {
    let found = ws.print_findings();
    let lim = limits(&ws.settings.print);
    let pp = ws.settings.print.clone();
    let layout = ws.print_layout();
    let tight = ws.tight_fits();
    let mut s = Summary { objects: found.len(), thinnest: f64::INFINITY, ..Default::default() };
    for (o, _, pf) in &found {
        let f = &pf.1;
        s.support += f.support_area;
        s.long += f.long_bridges(&lim);
        s.longest = f.spans.iter().filter(|x| x.kind == SpanKind::Bridge).map(|x| x.length).fold(s.longest, f64::max);
        s.islands += f.islands.len();
        s.thin += usize::from(!f.thin.is_empty());
        s.thinnest = f.thin.iter().map(|x| x.1).fold(s.thinnest, f64::min);
        s.narrow += usize::from(!f.narrow.is_empty());
        let misfit = !f.fits || !o.on_plate;
        s.misfits += usize::from(misfit);
        let small = analysis::small_footprint(f);
        s.small_base += usize::from(small);
        if f.support_area >= SOME_SUPPORT || f.long_bridges(&lim) > 0 || !f.islands.is_empty() || misfit || small {
            s.flagged.push(o.object.root);
        }
        s.est.insert(o.object.root, analysis::estimate(f, &lim, pp.density, pp.price, pp.infill, 2.0));
    }
    s.tight = tight.len();
    let n = slots(&pp);
    s.over_slots = layout.plates.iter().filter(|p| n > 0 && p.colours.len() > n).count();
    s.no_tower = layout.plates.iter().filter(|p| p.no_tower_room).count();
    s.overlapping = layout.overlaps.len();
    s
}

fn duration(min: f64) -> String {
    if min >= 60.0 { format!("{}h {:02}m", (min / 60.0).floor(), (min % 60.0).round()) } else { format!("{:.0}m", min.max(1.0)) }
}

/// The plates, each on its own card: its number and name, its colours, the objects on it (click one to select it),
/// and what it takes; then the tools that lay everything out.
fn plates_section(ws: &mut Workspace, ui: &mut Ui, sum: &Summary) {
    if sum.objects == 0 || !section(ws, ui, "Plates") {
        return;
    }
    let layout = ws.print_layout();
    let n_slots = slots(&ws.settings.print);
    let selected: Vec<ItemId> = ws.print_selected_all();
    let mut frame_plate = None;
    let mut pick_object: Option<(ItemId, bool)> = None;
    let mut open_menu: Option<(usize, Rect)> = None;
    let mut rename_done: Option<(usize, String)> = None;
    for (i, pl) in layout.plates.iter().enumerate() {
        let on: Vec<&Placed> = layout.objects.iter().filter(|o| o.plate == i).collect();
        let current = i == ws.print.plate && layout.plates.len() > 1;
        egui::Frame::NONE
            .fill(theme::c(0x2e2e30))
            .stroke(Stroke::new(1.0, if current { theme::c(0x4b5d8a) } else { theme::c(0x39393b) }))
            .corner_radius(radius(8))
            .inner_margin(egui::Margin::symmetric(4, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                // The plate's own row.
                let w = ui.available_width();
                let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                let more = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(22.0, 22.0));
                let more_resp = ui.interact(more, ui.scope_id().with(("plate-more", i)), Sense::click());
                let p = ui.painter();
                if resp.hovered() && !more_resp.hovered() {
                    p.rect_filled(r, radius(5), Tokens::row_hover());
                }
                let badge = pos2(r.left() + 14.0, r.center().y);
                p.circle_filled(badge, 9.5, if current { Tokens::accent() } else { theme::c(0x4a4a4c) });
                p.text(badge, Align2::CENTER_CENTER, format!("{}", i + 1), theme::strong(11.5), Color32::WHITE);
                // Colours as dots (amber when there are more than the slots).
                let mut x = more.left() - 6.0;
                let over = n_slots > 0 && pl.colours.len() > n_slots;
                for c in pl.colours.iter().rev().take(8) {
                    p.circle_filled(pos2(x - 5.0, r.center().y), 5.0, swatch_of(*c));
                    p.circle_stroke(pos2(x - 5.0, r.center().y), 5.0, Stroke::new(1.0, theme::c(0x1e1e20)));
                    x -= 12.0;
                }
                if over {
                    p.text(pos2(x - 2.0, r.center().y), Align2::RIGHT_CENTER, "!", theme::strong(13.0), theme::c(0xffb340));
                    x -= 12.0;
                }
                crate::icons::paint(
                    p,
                    Rect::from_center_size(more.center(), vec2(12.0, 12.0)),
                    crate::icons::Icon::More,
                    if more_resp.hovered() { Tokens::text() } else { Tokens::text_dim() },
                );
                let name_rect = Rect::from_min_max(pos2(r.left() + 30.0, r.top() + 3.0), pos2(x - 6.0, r.bottom() - 3.0));
                let renaming = ws.print.renaming.as_ref().filter(|(k, _)| *k == i).map(|(_, t)| t.clone());
                if let Some(mut text) = renaming {
                    let edit = ui.put(
                        name_rect,
                        egui::TextEdit::singleline(&mut text).font(theme::strong(12.5)).frame(egui::Frame::NONE.fill(theme::c(0x2a2a2c))),
                    );
                    if !edit.has_focus() && !edit.lost_focus() {
                        edit.request_focus();
                    }
                    if edit.lost_focus() {
                        rename_done =
                            Some((i, if ui.input(|k| k.key_pressed(egui::Key::Escape)) { pl.name.clone() } else { text.clone() }));
                    } else if let Some(t) = ws.print.renaming.as_mut() {
                        t.1 = text;
                    }
                } else {
                    let p = ui.painter();
                    p.text(
                        name_rect.left_center(),
                        Align2::LEFT_CENTER,
                        theme::elide(p, &plate_title(i, &pl.name), theme::strong(12.5), name_rect.width()),
                        theme::strong(12.5),
                        Tokens::text_strong(),
                    );
                }
                if more_resp.clicked() {
                    open_menu = Some((i, more));
                } else if resp.double_clicked() && !more_resp.hovered() {
                    ws.print.renaming = Some((i, pl.name.clone()));
                } else if resp.clicked() && !more_resp.hovered() {
                    frame_plate = Some(i);
                }
                // Its objects.
                if on.is_empty() {
                    hint(ui, "Nothing on this plate yet");
                }
                for o in &on {
                    let root = o.object.root;
                    let Some(b) = ws.session.doc.body(root) else { continue };
                    let w = ui.available_width();
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                    let p = ui.painter();
                    let picked = selected.contains(&root);
                    if picked {
                        p.rect_filled(r, radius(5), theme::c(0x213cb0));
                    } else if resp.hovered() {
                        p.rect_filled(r, radius(5), Tokens::row_hover());
                    }
                    crate::icons::paint(
                        p,
                        Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), vec2(13.0, 13.0)),
                        crate::icons::Icon::Body,
                        Tokens::text_dim(),
                    );
                    let flagged = sum.flagged.contains(&root);
                    let right = if !o.on_plate {
                        crate::i18n::tr_s("doesn't fit")
                    } else if o.object.parts.len() > 1 {
                        crate::i18n::tr_s(format!("{} parts", o.object.parts.len()))
                    } else {
                        String::new()
                    };
                    let rx = r.right() - 8.0 - if flagged { 14.0 } else { 0.0 };
                    let g = p.layout_no_wrap(right.clone(), theme::body(11.0), Tokens::text_faint());
                    let room = (rx - g.size().x - 8.0) - (r.left() + 28.0);
                    p.text(
                        pos2(r.left() + 28.0, r.center().y),
                        Align2::LEFT_CENTER,
                        theme::elide(p, &b.name, theme::body(12.5), room.max(20.0)),
                        theme::body(12.5),
                        if picked { Color32::WHITE } else { Tokens::text() },
                    );
                    let ink = if !o.on_plate { theme::c(0xff8a65) } else { Tokens::text_faint() };
                    p.text(pos2(rx, r.center().y), Align2::RIGHT_CENTER, right, theme::body(11.0), ink);
                    if flagged {
                        p.circle_filled(pos2(r.right() - 12.0, r.center().y), 4.0, theme::c(0xffb340));
                    }
                    if resp.clicked() {
                        pick_object = Some((root, ui.input(|k| k.modifiers.shift || k.modifiers.command)));
                    }
                }
                // What it takes, and what to look out for.
                let (mut g, mut min) = (0.0, 0.0);
                for o in &on {
                    if let Some(e) = sum.est.get(&o.object.root) {
                        g += e.grams;
                        min += e.minutes;
                    }
                }
                let mut notes: Vec<(String, bool)> = Vec::new();
                if !on.is_empty() {
                    notes.push((format!("{g:.0} g · ≈ {}", duration(min)), false));
                }
                if over {
                    notes.push((crate::i18n::tr_s(format!("{} colors, {} slots", pl.colours.len(), n_slots)), true));
                }
                if pl.no_tower_room {
                    notes.push((crate::i18n::tr_s("No room left for the prime tower"), true));
                }
                for (t, warn) in notes {
                    let w = ui.available_width();
                    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
                    let col = if warn { theme::c(0xffb340) } else { Tokens::text_dim() };
                    ui.painter().text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, t, theme::body(11.0), col);
                }
            });
        ui.add_space(6.0);
    }
    if let Some((i, at)) = open_menu {
        toggle_menu(ws, PrintMenu::Plate(i), at);
    }
    if let Some((i, name)) = rename_done {
        ws.print.renaming = None;
        let _ = ws.run("print_plate", json!({ "action": "rename", "plate": i, "name": name }));
    }
    if let Some(i) = frame_plate {
        ws.print_frame_plate(i);
    }
    if let Some((root, add)) = pick_object {
        ws.select_object(root, add);
    }
    // The selected object: which plate it goes on, and whether its bodies print as one.
    let sel = ws.print_selected_all();
    if let Some(first) = sel.first().copied() {
        let layout = ws.print_layout();
        let at = layout.placed(first).map(|o| o.plate);
        let kept = ws.session.doc.print.pin(first).is_some();
        let choice = match at {
            Some(p) if kept => format!("{}  {}", p + 1, layout.plates.get(p).map_or(String::new(), |x| plate_title(p, &x.name))),
            _ => crate::i18n::tr_s("Wherever It Fits"),
        };
        let open = ws.print.menu.is_some_and(|m| m.0 == PrintMenu::MoveTo);
        if let Some(r) = picker_row(ui, "Plate", &choice, "", open) {
            toggle_menu(ws, PrintMenu::MoveTo, r);
        }
        ui.add_space(4.0);
        // What it prints in: its own material, else the Estimate's. A Bambu Studio project gets the printer's preset
        // for it, and each material its own filament.
        let own = ws.session.doc.print.material(first).map(str::to_string);
        let shown = own.unwrap_or_else(|| crate::i18n::tr_s(format!("Default ({})", ws.settings.print.material)));
        let open = ws.print.menu.is_some_and(|m| m.0 == PrintMenu::BodyMaterial);
        if let Some(r) = picker_row(ui, "Material", &shown, "", open) {
            toggle_menu(ws, PrintMenu::BodyMaterial, r);
        }
        ui.add_space(4.0);
        let parts = layout.placed(first).map_or(1, |o| o.object.parts.len());
        if sel.len() > 1 && button(ui, "Print as One Object", false, true) {
            let items: Vec<u64> = sel.iter().map(|r| r.0).collect();
            let _ = ws.run("print_join", json!({ "items": items }));
        } else if sel.len() == 1 && parts > 1 && button(ui, "Print Its Parts Separately", false, true) {
            let items: Vec<u64> = layout.placed(first).map_or(Vec::new(), |o| o.object.parts.iter().skip(1).map(|b| b.0).collect());
            let _ = ws.run("print_join", json!({ "items": items, "apart": true }));
        }
    }
    let as_modelled = layout_any_as_modelled(ws);
    if button(ui, "Best Orientation for Everything", as_modelled, true) {
        let _ = ws.run("print_orient_all", json!({ "printer": ws.settings.print.printer.clone(), "overhang": ws.settings.print.overhang }));
        ws.print.framed = false;
    }
    let pinned = !ws.session.doc.print.pins.is_empty();
    if pinned && button(ui, "Arrange All Plates Again", false, true) {
        let _ = ws.run("print_plate", json!({ "action": "auto" }));
    }
    if button(ui, "New Plate", false, true) {
        let count = ws.print_layout().plates.len();
        let _ = ws.run("print_plate", json!({ "action": "add", "count": count }));
    }
}

/// Some object still prints as modelled (never laid down another way).
fn layout_any_as_modelled(ws: &mut Workspace) -> bool {
    let layout = ws.print_layout();
    layout.objects.iter().any(|o| !ws.session.doc.print.has_pose(o.object.root))
}

fn checks_section(ws: &mut Workspace, ui: &mut Ui, sum: &Summary) {
    if !section(ws, ui, "Checks") {
        return;
    }
    let lim = limits(&ws.settings.print);
    let n_slots = slots(&ws.settings.print);
    let fits = ws.fit_rows();
    let mut fit_action: Option<(ItemId, ItemId, FitAction)> = None;
    let p = &mut ws.settings.print;
    let limits_open = ws.print.limits_open;
    let toggled = card(ui, |ui| {
        let support_text = if sum.support < 1.0 { crate::i18n::tr_s("None") } else { format!("{:.1} cm²", sum.support / 100.0) };
        if check_row(ui, Some(theme::c(0xe23a30)), "Needs Support", &support_text, sum.support >= SOME_SUPPORT, Some(p.overhangs)) {
            p.overhangs = !p.overhangs;
        }
        let bridge_text = match sum.long {
            0 if sum.longest > 0.0 => crate::i18n::tr_s(format!("up to {:.0} mm", sum.longest)),
            0 => crate::i18n::tr_s("None"),
            n => crate::i18n::tr_s(format!("{n} over {:.0} mm", lim.bridge)),
        };
        if check_row(ui, Some(theme::c(0xdc3cd2)), "Long Bridges", &bridge_text, sum.long > 0, Some(p.bridges)) {
            p.bridges = !p.bridges;
        }
        let islands_text = if sum.islands == 0 { crate::i18n::tr_s("None") } else { format!("{}", sum.islands) };
        if check_row(ui, Some(theme::c(0xff463c)), "Starts in Mid-Air", &islands_text, sum.islands > 0, Some(p.islands)) {
            p.islands = !p.islands;
        }
        let thin_text = if sum.thin == 0 { crate::i18n::tr_s("None") } else { format!("{:.2} mm", sum.thinnest) };
        if check_row(ui, Some(theme::c(0x965aff)), "Thin Walls", &thin_text, sum.thin > 0, Some(p.thin)) {
            p.thin = !p.thin;
        }
        let narrow_text = if sum.narrow == 0 { crate::i18n::tr_s("None") } else { format!("{}", sum.narrow) };
        if check_row(ui, Some(theme::c(0x28d2e6)), "Gaps That Close", &narrow_text, sum.narrow > 0, Some(p.gaps)) {
            p.gaps = !p.gaps;
        }
        let clear_text = match sum.tight {
            0 if !fits.is_empty() => crate::i18n::tr_s("As Meant"),
            0 => crate::i18n::tr_s("None"),
            n => crate::i18n::tr_s(format!("{n} too snug")),
        };
        if check_row(ui, Some(theme::c(0xff8000)), "Fits Between Parts", &clear_text, sum.tight > 0, Some(p.clearances)) {
            p.clearances = !p.clearances;
        }
        if p.clearances && !fits.is_empty() {
            for f in &fits {
                if let Some(a) = fit_row(ui, f) {
                    fit_action = Some((f.a, f.b, a));
                }
            }
            if sum.tight > 0 {
                note(
                    ui,
                    &crate::i18n::tr_s(format!(
                        "Parts printed apart come out a little bigger. Give parts that slide, turn or snap together about {} mm, or mark a fit you meant.",
                        trim(lim.gap.max(0.2))
                    )),
                );
            }
        }
        let fit_text = if sum.misfits == 0 { crate::i18n::tr_s("Fits") } else { crate::i18n::tr_s(format!("{} too big", sum.misfits)) };
        check_row(ui, None, "Plate", &fit_text, sum.misfits > 0, None);
        if sum.overlapping > 0 {
            check_row(ui, None, "Objects on Top of Each Other", &format!("{}", sum.overlapping), true, None);
        }
        if sum.small_base > 0 {
            check_row(ui, None, "Small Footprint (Add a Brim)", &format!("{}", sum.small_base), true, None);
        }
        if sum.over_slots > 0 {
            let t = crate::i18n::tr_s(format!("{} over {}", sum.over_slots, n_slots));
            check_row(ui, None, "Colors per Plate", &t, true, None);
        }
        if sum.no_tower > 0 {
            check_row(ui, None, "Prime Tower Room", &crate::i18n::tr_s(format!("{} plates full", sum.no_tower)), true, None);
        }
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, radius(5), Tokens::row_hover());
        }
        ui.painter().text(
            pos2(r.left() + 6.0, r.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tr_s("Limits"),
            theme::body(12.5),
            Tokens::text(),
        );
        let chev = Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(9.0, 9.0));
        let icon = if limits_open { crate::icons::Icon::ChevronDown } else { crate::icons::Icon::ChevronRight };
        crate::icons::paint(ui.painter(), chev, icon, Tokens::text_dim());
        if limits_open {
            number(ui, "Overhang", "°", &mut p.overhang, 0.0, 89.0, "overhang");
            number(ui, "Bridge", "mm", &mut p.bridge, 0.0, 500.0, "bridge");
            number(ui, "Thinnest Wall", "mm", &mut p.wall, 0.0, 20.0, "wall");
            number(ui, "Narrowest Gap", "mm", &mut p.gap, 0.0, 5.0, "gap");
            number(ui, "Layer Height", "mm", &mut p.layer, 0.04, 1.0, "layer");
            let mut sl = p.slots as f64;
            if number(ui, "Filament Slots", "", &mut sl, 0.0, 64.0, "slots") {
                p.slots = sl.round() as usize;
            }
            ui.add_space(3.0);
        }
        resp.clicked()
    });
    if toggled {
        ws.print.limits_open = !ws.print.limits_open;
    }
    match fit_action {
        Some((a, b, FitAction::Show)) => {
            ws.select_object(a, false);
            ws.select_object(b, true);
        }
        Some((a, b, FitAction::Meant(meant))) => {
            let _ = ws.run("print_fit_meant", json!({ "items": [a.0, b.0], "meant": meant }));
        }
        None => {}
    }
}

/// A snug fit as the Checks list shows it.
struct FitRow {
    a: ItemId,
    b: ItemId,
    names: String,
    what: String,
    meant: bool,
}

enum FitAction {
    /// Select the two objects.
    Show,
    /// Mark the fit as meant (or warn about it again).
    Meant(bool),
}

impl Workspace {
    /// The snug fits in words: the two objects' names and how snug, worst first.
    fn fit_rows(&mut self) -> Vec<FitRow> {
        let list = self.snug_fits();
        let layout = self.print_layout();
        let doc = &self.session.doc;
        let name = |id: ItemId| {
            let root = layout.placed(id).map_or(id, |o| o.object.root);
            doc.body(root).map(|b| b.name.clone()).unwrap_or_default()
        };
        let mut rows: Vec<(f64, FitRow)> = list
            .iter()
            .map(|(a, b, c)| {
                let what = if c.overlap && c.depth >= 0.06 {
                    crate::i18n::tr_s(format!("Overlap by {:.2} mm", c.depth))
                } else if c.overlap || c.min < 0.01 {
                    crate::i18n::tr_s("No gap at all")
                } else {
                    crate::i18n::tr_s(format!("Only {:.2} mm gap", c.min))
                };
                let worst = if c.overlap { -c.depth } else { c.min };
                (worst, FitRow { a: *a, b: *b, names: format!("{} · {}", name(*a), name(*b)), what, meant: doc.print.fit_meant(*a, *b) })
            })
            .collect();
        rows.sort_by(|x, y| x.1.meant.cmp(&y.1.meant).then(x.0.total_cmp(&y.0)));
        rows.into_iter().map(|(_, r)| r).collect()
    }
}

/// One snug fit: the two objects and how snug (click to select them), and a button to mark it as meant.
fn fit_row(ui: &mut Ui, f: &FitRow) -> Option<FitAction> {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let btn_label = crate::i18n::tr_s(if f.meant { "Warn" } else { "Meant" });
    let bw = 58.0;
    let btn = Rect::from_min_size(pos2(r.right() - bw - 4.0, r.center().y - 11.0), vec2(bw, 22.0));
    let over_btn = resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|q| btn.contains(q));
    let p = ui.painter();
    if resp.hovered() && !over_btn {
        p.rect_filled(r, radius(5), Tokens::row_hover());
    }
    let (ink, dim) = if f.meant { (Tokens::text_faint(), Tokens::text_faint()) } else { (Tokens::text(), theme::c(0xff8a65)) };
    let left = r.left() + 24.0;
    let max_w = (btn.left() - left - 6.0).max(20.0);
    let clip = Rect::from_min_max(pos2(left, r.top()), pos2(left + max_w, r.bottom()));
    let pc = p.with_clip_rect(clip);
    pc.text(pos2(left, r.top() + 11.0), Align2::LEFT_CENTER, &f.names, theme::body(12.0), ink);
    let what = if f.meant { crate::i18n::tr_s("Meant like this") } else { f.what.clone() };
    pc.text(pos2(left, r.top() + 26.0), Align2::LEFT_CENTER, what, theme::body(11.0), dim);
    p.rect_filled(btn, radius(6), if over_btn { Tokens::button_hover() } else { theme::c(0x3a393b) });
    p.text(btn.center(), Align2::CENTER_CENTER, btn_label, theme::body(11.5), Tokens::text());
    if resp.clicked() {
        return Some(if over_btn { FitAction::Meant(!f.meant) } else { FitAction::Show });
    }
    None
}

/// A few lines of dim help, wrapped to the panel.
fn note(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new(text).font(theme::body(11.0)).color(Tokens::text_dim())).wrap());
    });
    ui.add_space(4.0);
}

/// The verdict over the checks: green when nothing needs a look, amber with how many do.
fn status_banner(ui: &mut Ui, issues: usize) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
    let (fill, edge, ink, text) = if issues == 0 {
        (theme::c(0x1d3326), theme::c(0x2d5a3d), theme::c(0x4cd07d), crate::i18n::tr_s("Ready to print"))
    } else if issues == 1 {
        (theme::c(0x3a2e1a), theme::c(0x66502a), theme::c(0xffb340), crate::i18n::tr_s("1 thing to check"))
    } else {
        (theme::c(0x3a2e1a), theme::c(0x66502a), theme::c(0xffb340), crate::i18n::tr_s(format!("{issues} things to check")))
    };
    let p = ui.painter();
    p.rect_filled(r, radius(8), fill);
    p.rect_stroke(r, radius(8), Stroke::new(1.0, edge), StrokeKind::Inside);
    let c = pos2(r.left() + 20.0, r.center().y);
    p.circle_filled(c, 9.0, ink);
    if issues == 0 {
        let s = Stroke::new(2.0, fill);
        p.line_segment([c + vec2(-4.0, 0.2), c + vec2(-1.2, 3.0)], s);
        p.line_segment([c + vec2(-1.2, 3.0), c + vec2(4.2, -3.2)], s);
    } else {
        p.text(c, Align2::CENTER_CENTER, "!", theme::strong(13.0), fill);
    }
    p.text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, text, theme::strong(13.0), Tokens::text_strong());
}

fn orient_section(ws: &mut Workspace, ui: &mut Ui) {
    if !section(ws, ui, "Orientation") {
        return;
    }
    let Some(id) = ws.print_selected() else {
        card(ui, |ui| hint(ui, "Select an object to lay it down another way"));
        return;
    };
    let layout = ws.print_layout();
    let parts: Vec<ItemId> = layout.placed(id).map_or(vec![id], |o| o.object.parts.clone());
    let Some(b) = ws.session.doc.body(id) else { return };
    let meshes: Vec<Arc<Mesh>> = parts.iter().filter_map(|p| ws.session.doc.body(*p)).map(|b| b.mesh.clone()).collect();
    let mesh_key = hash_of(meshes.iter().map(|m| Arc::as_ptr(m) as usize).collect::<Vec<_>>());
    let posed = ws.session.doc.print.has_pose(id);
    let name = if parts.len() > 1 { crate::i18n::tr_s(format!("{} + {} parts", b.name, parts.len() - 1)) } else { b.name.clone() };
    card(ui, |ui| {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        let p = ui.painter();
        crate::icons::paint(
            p,
            Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), vec2(14.0, 14.0)),
            crate::icons::Icon::Body,
            Tokens::text_dim(),
        );
        p.text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, name, theme::strong(12.5), Tokens::text_strong());
        let state = if posed { crate::i18n::tr_s("Turned for printing") } else { crate::i18n::tr_s("As modelled") };
        p.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, state, theme::body(11.0), Tokens::text_faint());
    });
    ui.add_space(6.0);
    let have = matches!(&ws.print.poses, Some((p, k, _)) if *p == id && *k == mesh_key);
    if !have && button(ui, "Find Best Orientation", true, true) {
        let lim = limits(&ws.settings.print);
        // The parts as one (an inlay's floor resting in its pocket needs no support); mirror images dropped.
        let refs: Vec<&Mesh> = meshes.iter().map(|m| m.as_ref()).collect();
        let list = objects::best_poses(&refs, &lim, 5);
        ws.print.poses = Some((id, mesh_key, list));
    }
    let mut hovered = None;
    let mut apply = None;
    if let Some((p, k, list)) = &ws.print.poses
        && *p == id
        && *k == mesh_key
    {
        let current = ws.session.doc.print.pose(id);
        for (i, pose) in list.iter().enumerate() {
            let w = ui.available_width();
            let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
            let q = orient::quat(pose);
            let on = q.angle_between(current) < 1e-3;
            let pp = ui.painter();
            pp.rect_filled(
                r,
                radius(8),
                if on {
                    theme::c(0x213cb0)
                } else if resp.hovered() {
                    theme::c(0x3a3a3c)
                } else {
                    theme::c(0x2e2e30)
                },
            );
            if !on {
                pp.rect_stroke(r, radius(8), Stroke::new(1.0, theme::c(0x39393b)), StrokeKind::Inside);
            }
            let what = if pose.support_area < 1.0 {
                crate::i18n::tr_s("No support")
            } else {
                crate::i18n::tr_s(format!("{:.1} cm² support", pose.support_area / 100.0))
            };
            pp.text(
                pos2(r.left() + 12.0, r.top() + 13.0),
                Align2::LEFT_CENTER,
                format!("{}. {what}", i + 1),
                theme::body(12.5),
                Tokens::text_strong(),
            );
            let fits = if pose.fits { String::new() } else { format!(" · {}", crate::i18n::tr_s("too big")) };
            pp.text(
                pos2(r.left() + 12.0, r.top() + 28.0),
                Align2::LEFT_CENTER,
                format!("{}{fits}", crate::i18n::tr_s(format!("height {:.0} mm · on plate {:.1} cm²", pose.height, pose.contact / 100.0))),
                theme::body(11.0),
                Tokens::text_dim(),
            );
            ui.add_space(3.0);
            if resp.hovered() {
                hovered = Some((id, q));
            }
            if resp.clicked() {
                apply = Some(pose.down);
            }
        }
    }
    ws.print.hover_pose = hovered;
    if let Some(d) = apply {
        let _ = ws.run("print_pose", json!({ "items": [id.0], "down": [d.x, d.y, d.z], "as_object": false }));
    }
    if button(ui, if ws.print.lay_on_face { "Click a Face…" } else { "Lay on Face" }, false, true) {
        ws.print.lay_on_face = !ws.print.lay_on_face;
    }
    if posed && button(ui, "As Modelled", false, true) {
        let _ = ws.run("print_pose", json!({ "items": [id.0], "reset": true, "as_object": false }));
    }
}

fn fixes_section(ws: &mut Workspace, ui: &mut Ui) {
    if !section(ws, ui, "Fixes") {
        return;
    }
    let sel = ws.print_selected().filter(|id| ws.session.doc.body(*id).is_some_and(|b| !b.is_mesh()));
    match sel {
        Some(id) => {
            let holes = ws.side_hole_count(id);
            let label = match holes {
                0 => crate::i18n::tr_s("No Holes on Their Side"),
                1 => crate::i18n::tr_s("Teardrop 1 Hole"),
                n => crate::i18n::tr_s(format!("Teardrop {n} Holes")),
            };
            if button(ui, &label, false, holes > 0) {
                let _ = ws.run("print_teardrop", json!({ "body": id.0, "all": true }));
            }
            if button(ui, "Chamfer the Base (Elephant's Foot)", false, true) {
                let _ = ws.run("print_base_chamfer", json!({ "body": id.0, "distance": 0.4 }));
            }
        }
        None => {
            card(ui, |ui| hint(ui, "Select a body for its fixes"));
            ui.add_space(6.0);
        }
    }
    if button(ui, "Make a Fit Test", false, true) {
        let _ = ws.run("print_fit_test", json!({}));
    }
}

fn colours_section(ws: &mut Workspace, ui: &mut Ui) {
    let mut used: Vec<[f32; 3]> = Vec::new();
    for b in &ws.session.doc.bodies {
        let own = b.appearance.as_ref().map(|a| a.color);
        for c in own.into_iter().chain(b.face_colors.iter().map(|f| f.1)) {
            if !used.iter().any(|u| spools::delta_e(*u, c) < 0.3) {
                used.push(c);
            }
        }
    }
    if used.is_empty() {
        return;
    }
    if !section(ws, ui, "Colors") {
        return;
    }
    let mut off = 0;
    card(ui, |ui| {
        for c in used.iter().take(16) {
            let (sp, d) = spools::nearest(*c);
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
            let p = ui.painter();
            p.circle_filled(pos2(r.left() + 13.0, r.center().y), 7.0, swatch_of(*c));
            let exact = d <= spools::EXACT;
            let near = d <= spools::SLIGHTLY_OFF;
            if near && !exact {
                off += 1;
                p.text(pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, "→", theme::body(12.0), Tokens::text_dim());
                p.circle_filled(pos2(r.left() + 41.0, r.center().y), 7.0, swatch_of(sp.color()));
            }
            let label = if exact {
                sp.label()
            } else if near {
                format!("{} ({:.0} ΔE)", sp.label(), d)
            } else {
                crate::i18n::tr_s("Custom color")
            };
            p.text(
                pos2(r.left() + if near && !exact { 54.0 } else { 26.0 }, r.center().y),
                Align2::LEFT_CENTER,
                theme::elide(p, &label, theme::body(12.0), w - 60.0),
                theme::body(12.0),
                if exact { Tokens::text() } else { Tokens::text_dim() },
            );
        }
    });
    ui.add_space(6.0);
    if off > 0 && button(ui, "Snap to Spool Colors", false, true) {
        let items: Vec<u64> = ws.session.doc.bodies.iter().map(|b| b.id.0).collect();
        let _ = ws.run("print_snap_colors", json!({ "items": items }));
    }
}

fn estimate_section(ws: &mut Workspace, ui: &mut Ui) {
    let sum = summary(ws);
    if sum.objects == 0 {
        return;
    }
    if !section(ws, ui, "Estimate") {
        return;
    }
    let pp = &ws.settings.print;
    let (mut g, mut m, mut cost, mut min) = (0.0, 0.0, 0.0, 0.0);
    for e in sum.est.values() {
        g += e.grams;
        m += e.meters;
        cost += e.cost;
        min += e.minutes;
    }
    let time = duration(min);
    // Three figures side by side, then what they're worked out from.
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, 62.0), Sense::hover());
    let tile = (w - 12.0) / 3.0;
    let at = |k: f32| Rect::from_min_size(pos2(row.left() + k * (tile + 6.0), row.top()), vec2(tile, row.height()));
    stat(ui, at(0.0), "Filament", &format!("{g:.0} g"), &format!("{m:.1} m"));
    stat(ui, at(1.0), "Cost", &format!("{cost:.2}"), &pp.material);
    stat(ui, at(2.0), "Time (rough)", &format!("≈ {time}"), "");
    ui.add_space(6.0);
    let menu_open = ws.print.menu.is_some_and(|m| m.0 == PrintMenu::Material);
    let material = ws.settings.print.material.clone();
    let clicked = card(ui, |ui| {
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
        let p = ui.painter();
        if resp.hovered() || menu_open {
            p.rect_filled(r, radius(5), Tokens::row_hover());
        }
        p.text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, crate::i18n::tr_s("Material"), theme::body(12.5), Tokens::text());
        p.text(
            pos2(r.right() - 8.0, r.center().y),
            Align2::RIGHT_CENTER,
            format!("{material} ▾"),
            theme::strong(12.5),
            Tokens::text_strong(),
        );
        let pp = &mut ws.settings.print;
        number(ui, "Price", "/kg", &mut pp.price, 0.0, 10_000.0, "price");
        let mut infill = pp.infill * 100.0;
        if number(ui, "Infill", "%", &mut infill, 0.0, 100.0, "infill") {
            pp.infill = infill / 100.0;
        }
        resp.clicked().then_some(r)
    });
    if let Some(r) = clicked {
        toggle_menu(ws, PrintMenu::Material, r);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_plate_picture_has_its_grid_and_name() {
        let pr = *printers::find("bambu-a1-mini").unwrap();
        let (w, h, px) = plate_picture(&pr, true, Some(1));
        assert_eq!((w, h), (540, 540));
        assert_eq!(px.len(), (w * h * 4) as usize);
        // Lettering near the front, lighter than the sheet around it (when the font is there).
        if shapecraft_doc::text::available() {
            let row = h - (pr.size[0] / 20.0 * 1.5 * PLATE_PX) as u32;
            let bright = (0..w).map(|x| px[((row * w + x) * 4) as usize]).max().unwrap();
            assert!(bright > 100, "{bright}");
        }
    }

    /// Picking an object (an undo step of its own) mustn't throw away what the checks worked out: on a big project
    /// that was seconds per click on a plate's object list.
    #[test]
    fn picking_an_object_keeps_the_checks_worked_out() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Picks");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        for at in [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]] {
            ws.session.execute("primitive", &json!({"kind": "box", "at": at, "length": 20, "width": 10, "height": 5})).unwrap();
        }
        ws.toggle_print();
        let (clear, layout) = (ws.print_clearances(), ws.print_layout());
        let before = ws.session.selection.clone();
        let first = ws.session.doc.bodies[0].id;
        ws.select_object(first, false);
        ws.session.record_selection(before, None);
        assert!(Arc::ptr_eq(&clear, &ws.print_clearances()));
        assert!(Arc::ptr_eq(&layout, &ws.print_layout()));
    }

    #[test]
    fn even_odd_fill_keeps_holes() {
        let (w, h) = (20u32, 20u32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let outer = vec![(2.0, 2.0), (18.0, 2.0), (18.0, 18.0), (2.0, 18.0)];
        let inner = vec![(8.0, 8.0), (12.0, 8.0), (12.0, 12.0), (8.0, 12.0)];
        fill_even_odd(&mut px, w, h, &[outer, inner], [255.0, 255.0, 255.0], 1.0);
        let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize];
        assert_eq!(at(4, 4), 255);
        assert_eq!(at(10, 10), 0);
        assert_eq!(at(0, 0), 0);
    }
}
