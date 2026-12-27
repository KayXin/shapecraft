//! What the renderer draws besides the model: tool and selection overlays, and the bodies a tool tints.

use crate::workspace::tools::PointShape;
use std::sync::Arc;

use crate::theme;
use glam::{DVec2, DVec3};
use shapecraft_doc::{Document, Pick, SketchEntity};
use shapecraft_render::{Overlay, Rgba, SceneColors};

use super::picking::SPLIT_PICKED;
use super::snap::{ellipse_minor, slot_end, slot_ends, slot_radius};
use crate::workspace::Workspace;
use crate::workspace::history::{all_edges, triangles};
use crate::workspace::tools::{MirrorField, MirrorPlane, Tool, TurnField};

/// Undo / Redo's flash: how long, how far toward its colour at the brightest, and the colour.
pub(in crate::workspace) const UNDO_FLASH_S: f64 = 0.7;
const UNDO_FLASH_PEAK: f32 = 0.55;
const UNDO_FLASH_COLOR: Rgba = Rgba(0x9c, 0xc4, 0xff, 255);
/// A hovered History step's faces: matched to the reference's look (faces × about 0.77 / 0.84 / 0.73).
const STEP_TINT: Rgba = Rgba(12, 60, 0, 70);
/// The copies a hovered circular pattern step joined onto other bodies.
const STEP_FAINT: Rgba = Rgba(12, 60, 0, 20);
/// How see-through the bodies a hovered Intersect pattern worked on show, as they were before it.
const STEP_WAS_ALPHA: u8 = 18;

/// Pieces being aligned: see-through teal (as observed).
pub(super) const ALIGN_TINT: Rgba = Rgba(84, 178, 214, 150);

/// How see-through what is under the pointer shows on the model from before an opened step.
const BEFORE_HOVER_ALPHA: u8 = 70;

/// How see-through a face Rotate Around Axis turns stays where it was: as the bodies it turns (their ghosts).
const TURNED_ALPHA: u8 = 77;

/// How see-through a face 3D Mirror mirrors shows on a body that keeps it.
const MIRRORED_ALPHA: u8 = 150;

/// How see-through 3D Mirror's construction plane shows: it is large, and what it mirrors may be behind it.
const MIRROR_PLANE_ALPHA: u8 = 80;

/// A face, edge or body of `doc` drawn over everything in `color`, a face or body with its edges. Nothing for any other pick.
fn pick_overlays(doc: &Document, p: Pick, color: Rgba) -> Vec<Overlay> {
    let Some(m) = p.body().and_then(|b| doc.body(b)).map(|b| &b.mesh) else { return Vec::new() };
    let line = |a, b, width| Overlay::Line { a, b, color: color.with_alpha(255), width };
    let at = |q: &[f32; 3]| DVec3::from_array(q.map(f64::from));
    match p {
        Pick::Body { .. } => {
            let tris = triangles(m).map(|(_, t)| t).collect();
            let edges = all_edges(std::slice::from_ref(m)).into_iter().map(|[a, b]| line(a, b, 1.0));
            std::iter::once(Overlay::Fill { tris, color }).chain(edges).collect()
        }
        Pick::Face { face, .. } => {
            // The face's own triangles are found first: most of a body's are other faces'.
            let own = m.triangle_faces.iter().zip(m.indices.as_chunks::<3>().0).filter(|(f, _)| **f == face);
            let v = |i: u32| m.positions.get(i as usize).map(at);
            let tris = own.filter_map(|(_, t)| Some([v(t[0])?, v(t[1])?, v(t[2])?])).collect();
            let border = m.edges.iter().zip(&m.edge_faces).filter(|(_, f)| f.contains(&face)).flat_map(|(l, _)| l.windows(2));
            std::iter::once(Overlay::Fill { tris, color }).chain(border.map(|w| line(at(&w[0]), at(&w[1]), 1.0))).collect()
        }
        Pick::Edge { edge, .. } => {
            let points = m.edge_ids.iter().position(|e| *e == edge).and_then(|k| m.edges.get(k));
            points.into_iter().flat_map(|l| l.windows(2)).map(|w| line(at(&w[0]), at(&w[1]), 3.0)).collect()
        }
        _ => Vec::new(),
    }
}

/// What Align picks lights up in this, and more faintly what a click would pick.
const ALIGN_LIT: Rgba = Rgba(0x8a, 0x7c, 0xf0, 235);
const ALIGN_HOVER_ALPHA: u8 = 150;
/// How wide an edge Align picked is drawn, in points.
const ALIGN_EDGE_WIDTH: f32 = 5.0;

/// What Rotate Around Axis turns shows where it was in: grey while the handle is held, teal once let go.
fn turned_tint(t: &crate::workspace::tools::RotateAxisTool) -> Rgba {
    let grey = if theme::is_light() { SceneColors::light() } else { SceneColors::default() }.body;
    if t.dragging.is_some() { grey } else { ALIGN_TINT.with_alpha(255) }
}

/// What 3D Mirror mirrors: the selection blue, grey while a saved step's plane is edited.
fn mirrored_tint(t: &crate::workspace::tools::BodyMirrorTool) -> Rgba {
    let colors = if theme::is_light() { SceneColors::light() } else { SceneColors::default() };
    if t.edits(MirrorField::Plane) { colors.body } else { colors.selected }
}

impl Workspace {
    pub(super) fn overlays(&self) -> Vec<Overlay> {
        let mut out = Vec::new();
        self.camera_path_overlays(&mut out);
        if self.view_opts.combs {
            self.curvature_combs(&mut out);
        }
        // Scaling one face: the face as it was stays light blue under the scaled preview (as observed, #121).
        if let Tool::Scale(t) = &self.tool
            && let Some((body, face)) = t.face
            && self.preview.as_ref().is_some_and(|p| p.doc.is_some())
            && let Some(b) = self.session.doc.body(body)
        {
            let m = &b.mesh;
            let p = |i: &u32| m.positions.get(*i as usize).map(|q| DVec3::new(f64::from(q[0]), f64::from(q[1]), f64::from(q[2])));
            let tris: Vec<[DVec3; 3]> = m
                .triangle_faces
                .iter()
                .enumerate()
                .filter(|(_, f)| **f == face)
                .filter_map(|(k, _)| match m.indices.get(k * 3..k * 3 + 3)? {
                    [a, b, c] => Some([p(a)?, p(b)?, p(c)?]),
                    _ => None,
                })
                .collect();
            out.push(Overlay::Fill { tris, color: Rgba(120, 200, 240, 110) });
        }
        // A History step under the pointer or open: what it made, as it was then, tinted green over everything. A
        // step that took material away (a fillet, a cut): the faces it made green, what it took a dark see-through
        // ghost (#118). Its look is worked out before the view draws (refresh_step_look).
        let look = self.shown_look();
        if let Some((_, look)) = look
            && !(look.gone.is_empty() && look.made.is_empty())
        {
            out.push(Overlay::Fill { tris: look.gone.clone(), color: Rgba::hex(0x000000).with_alpha(45) });
            out.push(Overlay::Fill { tris: look.made.clone(), color: STEP_TINT });
            // A pattern: copies joined on only faintly green, the bodies an Intersect worked on as they
            // were, in their grey.
            out.push(Overlay::Fill { tris: look.faint.clone(), color: STEP_FAINT });
            let grey = if theme::is_light() { SceneColors::light() } else { SceneColors::default() }.body;
            out.push(Overlay::Fill { tris: look.was.clone(), color: grey.with_alpha(STEP_WAS_ALPHA) });
            out.extend(look.outline.iter().map(|[a, b]| Overlay::Line { a: *a, b: *b, color: Rgba::hex(0x000000), width: 1.0 }));
        } else if let Some((step, _)) = look
            && let Some(meshes) = self.session.step_result(step).or_else(|| self.history.touched_now(step, &self.session.doc))
        {
            const MAX_TRIANGLES: usize = 400_000;
            let mut tris = Vec::new();
            for m in &meshes {
                let at = |i: u32| m.positions.get(i as usize).map(|p| DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])));
                for t in m.indices.as_chunks::<3>().0.iter().take(MAX_TRIANGLES.saturating_sub(tris.len())) {
                    if let (Some(a), Some(b), Some(c)) = (at(t[0]), at(t[1]), at(t[2])) {
                        tris.push([a, b, c]);
                    }
                }
            }
            out.push(Overlay::Fill { tris, color: STEP_TINT });
        }
        // The faces and edges the running Rotate Around Axis turns stay see-through where they were, as its bodies do
        // (boolean_ghosts).
        if let Some(was) = self.turned_from()
            && let Tool::RotateAxis(t) = &self.tool
            && !t.copy
        {
            let parts = t.selection().into_iter().filter(|p| !matches!(p, Pick::Body { .. }));
            out.extend(parts.flat_map(|p| pick_overlays(was, p, turned_tint(t).with_alpha(TURNED_ALPHA))));
        }
        // An opened Rotate Around Axis step's picks being edited: what turns see-through teal where it was before the
        // step, and what is under the pointer there fainter.
        if let Some(before) = self.edited_before()
            && let Tool::RotateAxis(t) = &self.tool
        {
            if t.editing == Some(TurnField::Turned) {
                out.extend(t.selection().into_iter().flat_map(|p| pick_overlays(&before.doc, p, ALIGN_TINT)));
            }
            if let Some(p) = self.hover {
                out.extend(pick_overlays(&before.doc, p, ALIGN_TINT.with_alpha(BEFORE_HOVER_ALPHA)));
            }
        }
        // 3D Mirror's plane purple. Once its result shows, the picked faces blue on the model from before it, fainter
        // without Keep Original, as the bodies then are (boolean_ghosts). Its bodies are picked in the scene.
        if let Tool::BodyMirror(t) = &self.tool {
            let doc = &self.session.doc;
            let shown = |id| doc.item_shown(id) && self.isolation_shows(id);
            // While a step's plane is edited, what stays where it is isn't lit.
            if self.has_live_preview() && !(t.keep && t.edits(MirrorField::Plane)) {
                let tint = mirrored_tint(t).with_alpha(if t.keep { MIRRORED_ALPHA } else { TURNED_ALPHA });
                let faces = t.selection().into_iter().filter(|p| matches!(p, Pick::Face { body, .. } if shown(*body)));
                out.extend(faces.flat_map(|p| pick_overlays(doc, p, tint)));
            }
            match t.plane.filter(|_| !t.edits(MirrorField::Items)).map(|(p, _)| p) {
                Some(MirrorPlane::Face { body, face }) if shown(body) => {
                    out.extend(pick_overlays(doc, Pick::Face { body, face }, SPLIT_PICKED));
                }
                Some(MirrorPlane::Plane(id)) if shown(id) => {
                    if let Some([a, b, c, d]) = doc.plane(id).map(shapecraft_doc::ConstructionPlane::corners) {
                        out.push(Overlay::Fill { tris: vec![[a, b, c], [a, c, d]], color: SPLIT_PICKED.with_alpha(MIRROR_PLANE_ALPHA) });
                    }
                }
                Some(MirrorPlane::Line { sketch, entity, .. }) if shown(sketch) => {
                    if let Some(sk) = doc.sketch(sketch)
                        && let Some(SketchEntity::Line { a, b }) = sk.entities.get(entity as usize)
                    {
                        let (a, b) = (sk.plane.to_world(*a), sk.plane.to_world(*b));
                        out.push(Overlay::Line { a, b, color: SPLIT_PICKED, width: 3.0 });
                    }
                }
                _ => {}
            }
        }
        // Profile ▸ Edit...: the sketch's regions, the picked ones lit and the one under the pointer brighter.
        if let Some((step, sketch)) = self.profile_edit
            && let Some(sk) = self.session.doc.sketch(sketch)
            && let Some((_, regions)) = crate::workspace::step_card::step_profiles(self, step)
        {
            let under = self.cursor.and_then(|c| self.profile_region_at(c));
            for r in sk.regions() {
                let picked = regions.contains(&r.index);
                let hovered = under == Some(r.index);
                let tris =
                    r.triangles.iter().map(|t| [sk.plane.to_world(t[0]), sk.plane.to_world(t[1]), sk.plane.to_world(t[2])]).collect();
                out.push(Overlay::Fill {
                    tris,
                    color: if picked {
                        Rgba::hex(0xc37b14).with_alpha(if hovered { 200 } else { 150 })
                    } else {
                        Rgba::hex(0x0034ff).with_alpha(if hovered { 90 } else { 40 })
                    },
                });
            }
        }
        // A primitive about to be placed: the face under the pointer fills purple, as Align's does.
        if let (Tool::Primitive(t), Some(Pick::Face { body, face })) = (&self.tool, self.hover)
            && t.at.is_none()
            && let Some(b) = self.session.doc.body(body)
        {
            let m = &b.mesh;
            let v = |i: u32| m.positions.get(i as usize).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
            let tris: Vec<[DVec3; 3]> = m
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .enumerate()
                .filter(|(t, _)| m.triangle_faces.get(*t) == Some(&face))
                .filter_map(|(_, tri)| Some([v(tri[0])?, v(tri[1])?, v(tri[2])?]))
                .collect();
            out.push(Overlay::Fill { tris, color: Rgba::hex(0x8a7cf0).with_alpha(200) });
        }
        // Align: the face picked to align fills purple, and stays filled while it sits on the target. So do the
        // face under the pointer whose points can be grabbed, and the one a dragged point would land on. Edges too.
        let aligning = self.align_lit_faces();
        let edges = self.align_lit_edges();
        let shown = (!aligning.is_empty() || !edges.is_empty()).then(|| self.shown_doc());
        for (pick, picked) in edges {
            let (alpha, wide) = if picked { (255, ALIGN_EDGE_WIDTH) } else { (200, ALIGN_EDGE_WIDTH - 1.0) };
            let lines = shown.as_ref().map(|d| pick_overlays(d, pick, ALIGN_LIT)).unwrap_or_default();
            out.extend(lines.into_iter().map(|o| match o {
                Overlay::Line { a, b, color, .. } => Overlay::Line { a, b, color: color.with_alpha(alpha), width: wide },
                other => other,
            }));
        }
        for (body, face) in aligning {
            let Some(b) = shown.as_ref().and_then(|d| d.body(body)) else { continue };
            let m = &b.mesh;
            let v = |i: u32| m.positions.get(i as usize).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
            let tris: Vec<[DVec3; 3]> = m
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .enumerate()
                .filter(|(t, _)| m.triangle_faces.get(*t) == Some(&face))
                .filter_map(|(_, tri)| Some([v(tri[0])?, v(tri[1])?, v(tri[2])?]))
                .collect();
            let picked = self.align_picked_face((body, face));
            out.push(Overlay::Fill { tris, color: if picked { ALIGN_LIT } else { ALIGN_LIT.with_alpha(ALIGN_HOVER_ALPHA) } });
        }
        // Loft's, Sweep's and Fill's picks show through the solid they make: regions orange, faces blue.
        let (profiles, curves): (Vec<Pick>, Vec<Pick>) = match &self.tool {
            Tool::Loft(t) => (t.profiles.clone(), t.guides.clone()),
            Tool::Sweep(t) => (vec![t.profile], t.path.clone()),
            Tool::Fill(t) => (t.profiles.clone(), t.guides.clone()),
            _ => (Vec::new(), Vec::new()),
        };
        for p in &profiles {
            match *p {
                Pick::Region { sketch, region } => {
                    let Some(sk) = self.session.doc.sketch(sketch) else { continue };
                    let Some(r) = sk.regions().iter().find(|r| r.index == region) else { continue };
                    let tris =
                        r.triangles.iter().map(|t| [sk.plane.to_world(t[0]), sk.plane.to_world(t[1]), sk.plane.to_world(t[2])]).collect();
                    out.push(Overlay::Fill { tris, color: Rgba::hex(0xc98a2b).with_alpha(150) });
                }
                Pick::Face { body, face } => {
                    let Some(b) = self.session.doc.body(body) else { continue };
                    let m = &b.mesh;
                    let v = |i: u32| m.positions.get(i as usize).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
                    let tris = m
                        .indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .enumerate()
                        .filter(|(t, _)| m.triangle_faces.get(*t) == Some(&face))
                        .filter_map(|(_, tri)| Some([v(tri[0])?, v(tri[1])?, v(tri[2])?]))
                        .collect();
                    out.push(Overlay::Fill { tris, color: Rgba::hex(0x24a6cf).with_alpha(150) });
                }
                _ => {}
            }
        }
        // Loft's and Fill's curves are orange; a Sweep's path takes the selected-edge blue.
        let orange = if matches!(self.tool, Tool::Sweep(_)) { Rgba::hex(0x0dabd3) } else { Rgba::hex(0xf2a341) };
        for p in &curves {
            match *p {
                Pick::SketchEntity { sketch, entity } => {
                    let Some(sk) = self.session.doc.sketch(sketch) else { continue };
                    let Some(e) = sk.entities.get(entity as usize) else { continue };
                    for line in e.outlines() {
                        for w in line.windows(2) {
                            out.push(Overlay::Line { a: sk.plane.to_world(w[0]), b: sk.plane.to_world(w[1]), color: orange, width: 2.0 });
                        }
                    }
                }
                Pick::Edge { body, edge } => {
                    let Some(b) = self.session.doc.body(body) else { continue };
                    let Some(k) = b.mesh.edge_ids.iter().position(|e| *e == edge) else { continue };
                    for w in b.mesh.edges.get(k).map(Vec::as_slice).unwrap_or_default().windows(2) {
                        let at = |q: [f32; 3]| DVec3::from(q.map(f64::from));
                        out.push(Overlay::Line { a: at(w[0]), b: at(w[1]), color: orange, width: 2.0 });
                    }
                }
                _ => {}
            }
        }
        // Project as Edge's items are teal throughout (s11-134/135); regions are meshed here, they're small.
        if let Tool::Onto(t) = &self.tool
            && t.project
        {
            let teal = Rgba::hex(0x3ba3a6).with_alpha(240);
            let changed = t.to.as_ref().and_then(|(to, _)| to["body"].as_u64());
            for (p, _) in &t.items {
                let mesh = match *p {
                    Pick::Region { sketch, region } => self
                        .session
                        .doc
                        .sketch(sketch)
                        .and_then(|s| s.region(region))
                        .and_then(|r| self.session.kernel.tessellate(&r.face, 0.05).ok())
                        .map(|m| (Arc::new(m), None)),
                    // A face of the body being imprinted renumbers once applied.
                    Pick::Face { body, .. } if self.is_live() && changed == Some(body.0) => None,
                    Pick::Face { body, face } => self.session.doc.body(body).map(|b| (b.mesh.clone(), Some(face))),
                    _ => None,
                };
                let Some((m, only)) = mesh else { continue };
                let v = |i: u32| m.positions.get(i as usize).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
                let tris: Vec<[DVec3; 3]> = m
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(t, _)| only.is_none_or(|f| m.triangle_faces.get(*t) == Some(&f)))
                    .filter_map(|(_, tri)| Some([v(tri[0])?, v(tri[1])?, v(tri[2])?]))
                    .collect();
                out.push(Overlay::Fill { tris, color: teal });
            }
        }
        // Replace Face applied (s11-130): the replacing face lavender, the faces now on it pale teal. Project as Edge
        // (s11-135): the face projected onto purple, split pieces and all.
        if let Tool::Onto(t) = &self.tool
            && self.is_live()
            && let Some((to, _)) = &t.to
            && let Some(body) = if t.project { shapecraft_engine::Params::new(to).id("body").ok() } else { t.body() }
        {
            let face_tris = |b: &shapecraft_doc::Body, keep: &dyn Fn(u32) -> bool| -> Vec<[DVec3; 3]> {
                let m = &b.mesh;
                let v = |i: u32| m.positions.get(i as usize).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
                m.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(t, _)| m.triangle_faces.get(*t).is_some_and(|f| keep(*f)))
                    .filter_map(|(_, tri)| Some([v(tri[0])?, v(tri[1])?, v(tri[2])?]))
                    .collect()
            };
            let p = shapecraft_engine::Params::new(to);
            let target = if let Ok(pl) = p.id("plane") {
                self.session.doc.plane(pl).map(|pl| (pl.plane.origin, pl.plane.normal()))
            } else {
                p.id("body").ok().and_then(|tb| {
                    let b = self.session.doc.body(tb)?;
                    let f = p.f64("face").ok()? as u32;
                    let fp = self.session.kernel.face_plane(&b.shape, f).ok().flatten()?;
                    if tb != body && !t.project {
                        out.push(Overlay::Fill { tris: face_tris(b, &|x| x == f), color: Rgba::hex(0x89a4c1).with_alpha(235) });
                    }
                    Some((fp.origin, fp.normal))
                })
            };
            if let (Some((o, n)), Some(b)) = (target, self.session.doc.body(body)) {
                let k = &self.session.kernel;
                let on = |f: u32| {
                    k.face_plane(&b.shape, f)
                        .ok()
                        .flatten()
                        .is_some_and(|fp| fp.normal.dot(n).abs() > 1.0 - 1e-6 && (fp.origin - o).dot(n).abs() < 1e-6)
                };
                let faces: Vec<u32> = (0..k.face_count(&b.shape).unwrap_or(0)).filter(|f| on(*f)).collect();
                let color = if t.project { Rgba::hex(0x7b70dd) } else { Rgba::hex(0x6ca9bb) };
                out.push(Overlay::Fill { tris: face_tris(b, &|x| faces.contains(&x)), color: color.with_alpha(235) });
            }
        }
        let preview = Rgba::hex(0xe8a23a);
        let plane = self.sketch_plane();
        let snap = self.sketch_snap();
        let snapped = snap.as_ref().map(|s| (s.p, s.point));
        match (&self.tool, plane, snapped) {
            (Tool::Rectangle { first: Some(f) }, Some(pl), Some((c, _))) => {
                let c = self.rect_cursor(*f, c);
                let a = &self.rect_corner(*f, c);
                let e = SketchEntity::rectangle(*a, c);
                for w in e.outline().windows(2) {
                    out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                }
                let (min, max) = (a.min(c), a.max(c));
                let blue = Rgba::hex(0x2e68ff);
                for p in [min, max, DVec2::new(min.x, max.y), DVec2::new(max.x, min.y), (min + max) / 2.0] {
                    out.push(Overlay::Point { p: pl.to_world(p), color: blue, size: 5.5 });
                }
            }
            (Tool::Circle { center: Some(ctr) }, Some(pl), Some((c, _))) => {
                let r = ctr.distance(c);
                if r > 0.0 {
                    let e = SketchEntity::Circle { center: *ctr, radius: r };
                    for w in e.outline().windows(2) {
                        out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                    }
                    // 26.200: the center shows as a dot; the diameter is drawn with the dimension (s11-060).
                    out.push(Overlay::Point { p: pl.to_world(*ctr), color: Rgba::hex(0x2e68ff), size: 5.5 });
                }
            }
            (Tool::Line { last: Some(l), .. }, Some(pl), Some((c, _))) => {
                out.push(Overlay::Line { a: pl.to_world(*l), b: pl.to_world(self.line_end(*l, c)), color: preview, width: 1.5 });
            }
            (Tool::Arc { a: Some(a), b }, Some(pl), Some((c, _))) => {
                for p in std::iter::once(*a).chain(*b) {
                    out.push(Overlay::Point { p: pl.to_world(p), color: Rgba::hex(0x2e68ff), size: 5.5 });
                }
                let pts = match self.arc_preview(*a, *b, c) {
                    Some((p, q, r)) => shapecraft_doc::arc_points(p, q, r, 64),
                    None => vec![*a, c],
                };
                for w in pts.windows(2) {
                    out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                }
            }
            (Tool::Ellipse { center: Some(ctr), major }, Some(pl), Some((c, _))) => {
                // As observed: first just the axis line from the center to the cursor, then the whole ellipse
                // with the cursor setting the other axis.
                let (m, ry) = match major {
                    Some(m) => (*m, ellipse_minor(*ctr, *m, c)),
                    None => (c, 0.0),
                };
                let rx = ctr.distance(m);
                if major.is_none() {
                    out.push(Overlay::Line { a: pl.to_world(*ctr), b: pl.to_world(c), color: preview, width: 1.5 });
                    for p in [*ctr, c] {
                        out.push(Overlay::Point { p: pl.to_world(p), color: Rgba::hex(0x2e68ff), size: 5.5 });
                    }
                } else if rx > 1e-9 && ry > 1e-9 {
                    let angle = (m - *ctr).to_angle();
                    let e = SketchEntity::Ellipse { center: *ctr, rx, ry, angle };
                    for w in e.outline().windows(2) {
                        out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                    }
                    for p in [*ctr, m] {
                        out.push(Overlay::Point { p: pl.to_world(p), color: Rgba::hex(0x2e68ff), size: 5.5 });
                    }
                }
            }
            (Tool::Spline { points, control }, Some(pl), Some((c, _))) if !points.is_empty() => {
                let mut pts = points.clone();
                pts.push(c);
                let curve = if *control { shapecraft_doc::bspline_points(&pts, 16) } else { shapecraft_doc::spline_points(&pts, 16) };
                if *control {
                    // The control polygon, dashed purple, as observed.
                    let dash = self.camera.world_per_pixel(self.size().y) * 5.0;
                    for w in pts.windows(2) {
                        let (len, dir) = (w[0].distance(w[1]), (w[1] - w[0]).normalize_or_zero());
                        let mut t = 0.0;
                        while t < len {
                            let (a, b) = (w[0] + dir * t, w[0] + dir * (t + dash).min(len));
                            out.push(Overlay::Line { a: pl.to_world(a), b: pl.to_world(b), color: Rgba::hex(0x8b5cf6), width: 0.75 });
                            t += dash * 1.8;
                        }
                    }
                }
                for w in curve.windows(2) {
                    out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                }
                for p in points {
                    out.push(Overlay::Point { p: pl.to_world(*p), color: Rgba::hex(0x2e68ff), size: 5.5 });
                }
            }
            (Tool::ByPoints { shape, pts }, Some(pl), Some((c, _))) if !pts.is_empty() => {
                let mut all = pts.clone();
                all.push(c);
                let outline = match shape.solve(&all) {
                    Some((ctr, rx, ry)) => {
                        let e = if *shape == PointShape::EllipseBox {
                            SketchEntity::Ellipse { center: ctr, rx, ry, angle: 0.0 }
                        } else {
                            SketchEntity::Circle { center: ctr, radius: rx }
                        };
                        e.outline()
                    }
                    None => all.clone(),
                };
                for w in outline.windows(2) {
                    out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                }
                for p in &all {
                    out.push(Overlay::Point { p: pl.to_world(*p), color: Rgba::hex(0x2e68ff), size: 5.5 });
                }
            }
            (Tool::Rect3 { a: Some(a), b }, Some(pl), Some((c, _))) => {
                let pts: Vec<DVec2> = match b {
                    None => vec![*a, c],
                    Some(b) => {
                        let n = (*b - *a).perp().normalize_or_zero();
                        let w = (c - *b).dot(n);
                        vec![*a, *b, *b + n * w, *a + n * w, *a]
                    }
                };
                for w in pts.windows(2) {
                    out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                }
                for p in &pts {
                    out.push(Overlay::Point { p: pl.to_world(*p), color: Rgba::hex(0x2e68ff), size: 5.5 });
                }
            }
            (Tool::Slot { middle, a: Some(a), b, length, radius }, Some(pl), Some((c, _))) => {
                let blue = Rgba::hex(0x2e68ff);
                let mut line = |p: DVec2, q: DVec2| {
                    out.push(Overlay::Line { a: pl.to_world(p), b: pl.to_world(q), color: preview, width: 1.5 });
                };
                let (p, q) = slot_ends(*middle, *a, b.unwrap_or_else(|| slot_end(*middle, *a, c, *length)));
                let mut dots = vec![p, q];
                match b {
                    // First just the center line, solid; then the slot round it, the line dash-dotted.
                    None => line(p, q),
                    Some(b) => {
                        let (d, r) = ((q - p).normalize_or_zero(), radius.unwrap_or_else(|| slot_radius(*a, *b, c)));
                        let n = d.perp() * r;
                        for arc in [(q + n, q + d * r, q - n), (p - n, p - d * r, p + n)] {
                            for w in shapecraft_doc::arc_points(arc.0, arc.1, arc.2, 32).windows(2) {
                                line(w[0], w[1]);
                            }
                        }
                        line(p + n, q + n);
                        line(q - n, p - n);
                        dots.extend([p + n, q + n, q - n, p - n]);
                        let len = p.distance(q);
                        let dash = self.camera.world_per_pixel(self.size().y) * 14.0;
                        let (mut at, mut k) = (0.0, 0);
                        while at < len && k < 400 {
                            let step = if k % 2 == 0 { dash } else { dash * 0.15 };
                            line(p + d * at, p + d * (at + step).min(len));
                            at += step + dash * 0.45;
                            k += 1;
                        }
                    }
                }
                for p in dots {
                    out.push(Overlay::Point { p: pl.to_world(p), color: blue, size: 5.5 });
                }
            }
            (Tool::Polygon { center: Some(ctr) }, Some(pl), Some((c, _))) => {
                let r = ctr.distance(c);
                if r > 0.0 {
                    let e = SketchEntity::Polygon {
                        center: *ctr,
                        radius: r,
                        sides: self.polygon_sides(),
                        angle: (c - *ctr).to_angle(),
                        inner: false,
                    };
                    for w in e.outline().windows(2) {
                        out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                    }
                    // Corners and the middle show as dots while it's drawn (s11-065).
                    for p in SketchEntity::polygon_points(*ctr, r, self.polygon_sides(), (c - *ctr).to_angle()).into_iter().chain([*ctr]) {
                        out.push(Overlay::Point { p: pl.to_world(p), color: Rgba::hex(0x2e68ff), size: 5.5 });
                    }
                }
            }
            _ => {}
        }
        // Snapped onto a curve somewhere along it: the curve shows orange under the mark (#102).
        if let (Some(pl), Some(i), Some(sk), true) =
            (plane, snap.as_ref().and_then(|s| s.curve), self.session.active_sketch(), self.tool.is_sketch_tool())
            && let Some(e) = sk.entities.get(i as usize)
        {
            for o in e.outlines() {
                for w in o.windows(2) {
                    out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                }
            }
        }
        let body_edge = snap
            .as_ref()
            .and_then(|s| s.body_edge.as_ref())
            .filter(|_| self.tool.is_sketch_tool() || self.curve_drag.as_ref().is_some_and(|d| d.snaps_as_point()));
        if let (Some(pl), Some(edge)) = (plane, body_edge) {
            for outline in edge.outlines() {
                for w in outline.windows(2) {
                    out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: Rgba::hex(0x2e68ff), width: 2.0 });
                }
            }
        }
        if let (Some(pl), Some((c, on_point)), true) = (plane, snapped, self.tool.is_sketch_tool() || body_edge.is_some()) {
            if on_point {
                // A purple disc with a dark gap round a bright purple center (s11-030).
                out.push(Overlay::Dot { p: pl.to_world(c), color: Rgba::hex(0x7d4caf), size: 18.0 });
                out.push(Overlay::Dot { p: pl.to_world(c), color: Rgba::hex(0x1a1a1a), size: 9.0 });
                out.push(Overlay::Dot { p: pl.to_world(c), color: Rgba::hex(0xb266ff), size: 5.0 });
            } else {
                out.push(Overlay::Point { p: pl.to_world(c), color: Rgba::hex(0x2e68ff), size: 5.5 });
            }
            let purple = Rgba::hex(0x8b5cf6).with_alpha(210);
            // Taken from off the plane: a line up to the point it came from.
            if let Some(from) = snap.as_ref().and_then(|s| s.from) {
                out.push(Overlay::Line { a: from, b: pl.to_world(c), color: purple, width: 1.0 });
                out.push(Overlay::Point { p: from, color: Rgba::hex(0xb266ff), size: 6.0 });
            }
            for (from, to) in snap.as_ref().map(|s| s.guides.as_slice()).unwrap_or(&[]) {
                // Run the guide a little past both ends, like the reference's long inference lines.
                let d = (*to - *from).normalize_or_zero() * self.camera.world_per_pixel(self.size().y) * 60.0;
                out.push(Overlay::Line { a: pl.to_world(*from - d), b: pl.to_world(*to + d), color: purple, width: 0.75 });
            }
        }
        if let Some(pl) = plane {
            let on_model = if self.snap_opts.points_3d { self.body_points_on(&pl) } else { Default::default() };
            for &(p, ..) in on_model.iter() {
                out.push(Overlay::Point { p: pl.to_world(p), color: Rgba::hex(0xb266ff), size: 4.5 });
            }
            // Where a drawing tool finds the other sketches' points (too many would only hide the view).
            let others =
                if self.tool.is_sketch_tool() && self.snap_opts.guide_points { self.sketch_points_on(&pl) } else { Default::default() };
            for &(p, ..) in others.iter().take(200) {
                out.push(Overlay::Point { p: pl.to_world(p), color: Rgba::hex(0xb266ff), size: 4.5 });
            }
        }
        // The origin's green dot, bigger under the pointer.
        if let (Some(pl), Some(_)) = (self.sketch_plane(), self.session.active_sketch()) {
            let idle = matches!(self.tool, Tool::Idle);
            let over = idle && matches!(self.cursor.and_then(|c| self.sketch_point_at(c)), Some(Pick::SketchOrigin { .. }));
            out.push(Overlay::SketchPoint {
                p: pl.to_world(pl.to_local(DVec3::ZERO)),
                color: Rgba::hex(0x30cd02),
                size: if over { 9.5 } else { 7.5 },
            });
        }
        // Picked key points, and a line's end under the pointer.
        if let (Some(pl), Some(sk)) = (self.sketch_plane(), self.session.active_sketch()) {
            let mut picked = self.picked_points();
            if self.chain_picked.as_ref().is_some_and(|c| *c == self.session.selection) {
                for (entity, e) in self.session.selection.iter().filter_map(|p| match *p {
                    Pick::SketchEntity { sketch, entity } if sketch == sk.id => Some((entity, sk.entities.get(entity as usize)?)),
                    _ => None,
                }) {
                    for q in e.ends() {
                        if !picked.iter().any(|(p, _)| p.distance(q) < 1e-6) {
                            let index = shapecraft_doc::constraints::points(e).iter().position(|p| p.distance(q) < 1e-6);
                            picked.push((q, index.map(|i| shapecraft_doc::Element::Point { entity, index: i as u32 })));
                        }
                    }
                }
            }
            let joined = |q: DVec2| {
                let at = |e: &SketchEntity| e.ends().iter().any(|p| p.distance(q) < 1e-6);
                sk.entities.iter().filter(|e| at(e)).count() > 1
            };
            let locked = |el: Option<shapecraft_doc::Element>| {
                el.is_some_and(|el| shapecraft_doc::constraints::locked_at(&sk.entities, &sk.constraints, el).is_some())
            };
            if let Some(h) = self.hover
                && let Some(q) = self.line_end_of(h)
                && !picked.iter().any(|(p, _)| p.distance(q) < 1e-6)
            {
                // A locked point stays green under the pointer.
                let locked = locked(h.point_element(sk));
                let color = if locked { Rgba::hex(0x2ecd05) } else { Rgba::hex(0x2e68ff) };
                out.push(Overlay::PickedPoint { p: pl.to_world(q), color, joined: joined(q), locked });
            }
            for (q, el) in picked {
                out.push(Overlay::PickedPoint { p: pl.to_world(q), color: Rgba::hex(0xfaa84b), joined: joined(q), locked: locked(el) });
            }
        }
        // A live Fillet or Chamfer: its edges stay drawn picked where they were.
        if let Tool::Fillet(t) = &self.tool
            && (self.is_live() || t.step.is_some())
        {
            for line in &t.lines {
                for w in line.windows(2) {
                    out.push(Overlay::Line { a: w[0], b: w[1], color: Rgba::hex(0x1db3dc), width: 2.0 });
                }
            }
        }
        if let Tool::Plane3 { points } | Tool::Axis2 { points } = &self.tool {
            for p in points {
                out.push(Overlay::Dot { p: *p, color: Rgba::hex(0x2e68ff), size: 9.0 });
            }
        }
        // A sketch tool waiting for its plane: the click on a flat face also places the first point, so a corner,
        // edge middle or round edge's center of that face under the pointer shows as the sketch's snap dot (#157).
        if let (Tool::PickPlane { hovered: None }, Some(_), Some(Pick::Face { body, face })) = (&self.tool, self.pending_tool, self.hover)
            && let Some(at) = self.cursor.and_then(|c| self.snap_key_point(c))
            && let Some(fp) = self.session.doc.body(body).and_then(|b| self.session.kernel.face_plane(&b.shape, face).ok().flatten())
            && let Some(n) = fp.normal.try_normalize()
            && (at - fp.origin).dot(n).abs() < 1e-3 * (1.0 + at.length() * 1e-3)
        {
            out.push(Overlay::Dot { p: at, color: Rgba::hex(0x7d4caf), size: 18.0 });
            out.push(Overlay::Dot { p: at, color: Rgba::hex(0x1a1a1a), size: 9.0 });
            out.push(Overlay::Dot { p: at, color: Rgba::hex(0xb266ff), size: 5.0 });
        }
        // The real point a click would take (#117): a ringed dot, so an end point reads as one.
        if matches!(self.tool, Tool::Plane3 { .. } | Tool::Axis2 { .. } | Tool::PointPlane { base: Some(_), .. })
            && let Some(at) = self.cursor.and_then(|c| self.snap_key_point(c))
        {
            out.push(Overlay::Dot { p: at, color: Rgba::hex(0xffffff), size: 11.0 });
            out.push(Overlay::Dot { p: at, color: Rgba::hex(0x2e68ff), size: 7.0 });
        }
        // Text: the letters as they're typed.
        // Offset Edge on a region: the region outlined in orange instead of filled (s11-075).
        if let Tool::OffsetEdge(t) = &self.tool
            && let (Some(r), Some(sk)) = (t.region, self.session.doc.sketch(t.sketch))
            && let Some(region) = sk.regions().iter().find(|g| g.index == r)
        {
            let key = |p: DVec2| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64);
            // Each triangle side under its rounded end points; a side used once is on the outline.
            type Key = (i64, i64);
            let mut edges: std::collections::HashMap<(Key, Key), (DVec2, DVec2, u32)> = std::collections::HashMap::new();
            for t in &region.triangles {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let k = if key(a) < key(b) { (key(a), key(b)) } else { (key(b), key(a)) };
                    edges.entry(k).or_insert((a, b, 0)).2 += 1;
                }
            }
            for (a, b, n) in edges.into_values() {
                if n == 1 {
                    out.push(Overlay::Line { a: sk.plane.to_world(a), b: sk.plane.to_world(b), color: Rgba::hex(0xf5a540), width: 1.5 });
                }
            }
        }
        // Offset Edge on a body face: the face's edges in orange (s24-008).
        if let Tool::OffsetEdge(t) = &self.tool
            && let Some((body, face)) = t.face
            && let Some(b) = self.session.doc.body(body)
        {
            for (k, line) in b.mesh.edges.iter().enumerate() {
                if b.mesh.edge_faces.get(k).is_some_and(|f| f.contains(&face)) {
                    for w in line.windows(2) {
                        out.push(Overlay::Line {
                            a: DVec3::from(w[0].map(f64::from)),
                            b: DVec3::from(w[1].map(f64::from)),
                            color: Rgba::hex(0xf5a540),
                            width: 1.5,
                        });
                    }
                }
            }
        }
        // Text: the block in orange where it will go (behind the dialog at first, at the sketch's origin).
        if let (Tool::Text { at, text, size, align, angle }, Some(pl)) = (&self.tool, plane) {
            let font = self.text_font.as_deref();
            for (origin, line) in crate::workspace::tools::text_lines(text, *size, *align, at.unwrap_or(DVec2::ZERO), *angle, font) {
                for o in shapecraft_doc::text::outlines_in(font, &line, origin, *size, *angle) {
                    for w in o.windows(2) {
                        out.push(Overlay::Line { a: pl.to_world(w[0]), b: pl.to_world(w[1]), color: preview, width: 1.5 });
                    }
                }
            }
        }
        // Sketch Mirror: the hovered line light blue and the picked curves mirrored across it (s11-092).
        if let (Tool::Mirror(_), Some(Pick::SketchEntity { sketch, entity }), Some(sk)) =
            (&self.tool, self.hover, self.session.active_sketch())
            && sketch == sk.id
            && let Some(SketchEntity::Line { a, b }) = sk.entities.get(entity as usize)
            && let Some(u) = (*b - *a).try_normalize()
        {
            let flip = |p: DVec2| {
                let d = p - *a;
                *a + u * d.dot(u) * 2.0 - d
            };
            out.push(Overlay::Line { a: sk.plane.to_world(*a), b: sk.plane.to_world(*b), color: Rgba::hex(0x4fb3ff), width: 2.0 });
            for pick in &self.session.selection {
                if let Pick::SketchEntity { sketch: s2, entity: e2 } = *pick
                    && s2 == sk.id
                    && e2 != entity
                    && let Some(e) = sk.entities.get(e2 as usize)
                {
                    for o in e.outlines() {
                        for w in o.windows(2) {
                            out.push(Overlay::Line {
                                a: sk.plane.to_world(flip(w[0])),
                                b: sk.plane.to_world(flip(w[1])),
                                color: Rgba::hex(0x1d4eff),
                                width: 1.7,
                            });
                        }
                    }
                }
            }
        }
        // The world axis a click would spin or turn around: light blue, both ways from the origin (as two lines: one that
        // ran all the way to behind the camera didn't show), as far as the axes themselves are drawn.
        if let Some(i) = self.hover_axis {
            let axis = crate::workspace::tools::AXES[i] * self.camera.distance * 50.0;
            out.extend([-axis, axis].map(|b| Overlay::Line { a: DVec3::ZERO, b, color: Rgba::hex(0x4fb3ff), width: 2.0 }));
        }
        // The line a turn's step goes about, while its axis is picked again (a sketch line is lit as selected).
        if let Some(ed) = self.pick_edit.as_ref().filter(|ed| ed.picks.is_empty())
            && let Some((at, d)) = ed.line
            && let Some(d) = d.try_normalize()
        {
            let d = d * self.camera.distance * 50.0;
            out.extend([at - d, at + d].map(|b| Overlay::Line { a: at, b, color: Rgba::hex(0x4fb3ff), width: 2.0 }));
        }
        // Sketch Mirror over an origin axis (#104): the axis light blue and the picked curves mirrored across the plane
        // through it that stands square to their sketch.
        if let Tool::Mirror(t) = &self.tool
            && let Some(h) = t.hovered.filter(|h| (3..6).contains(h))
            && let Some(sk) = self.session.selection.iter().find_map(Pick::sketch).and_then(|id| self.session.doc.sketch(id))
            && let Some(n) = sk.plane.normal().cross(crate::workspace::tools::AXES[h - 3]).try_normalize()
        {
            let axis = crate::workspace::tools::AXES[h - 3] * self.camera.distance * 4.0;
            out.push(Overlay::Line { a: -axis, b: axis, color: Rgba::hex(0x4fb3ff), width: 2.0 });
            let flip = |p: DVec3| p - n * (2.0 * p.dot(n));
            for pick in &self.session.selection {
                let ents: Vec<u32> = match *pick {
                    Pick::SketchEntity { sketch, entity } if sketch == sk.id => vec![entity],
                    Pick::Sketch { sketch } if sketch == sk.id => (0..sk.entities.len() as u32).collect(),
                    _ => continue,
                };
                for e in ents.iter().filter_map(|e| sk.entities.get(*e as usize)) {
                    for o in e.outlines() {
                        for w in o.windows(2) {
                            out.push(Overlay::Line {
                                a: flip(sk.plane.to_world(w[0])),
                                b: flip(sk.plane.to_world(w[1])),
                                color: Rgba::hex(0x1d4eff),
                                width: 1.7,
                            });
                        }
                    }
                }
            }
        }
        // Sketch Fillet: the rounded result (changed lines green, new arcs blue) and the corners as rings, orange
        // when picked (s11-095).
        if let (Tool::SketchFillet { all, corners, radius, chamfer }, Some(sk)) = (&self.tool, self.session.active_sketch()) {
            let r = self.numeric.as_deref().and_then(|t| self.eval_typed(t)).map(f64::abs).unwrap_or(*radius);
            if let Ok(list) = crate::workspace::tools::corners_done(&sk.entities, corners, r, *chamfer) {
                for (i, e) in list.iter().enumerate() {
                    if sk.entities.get(i) == Some(e) {
                        continue;
                    }
                    let color = if i >= sk.entities.len() { Rgba::hex(0x2e68ff) } else { Rgba::hex(0x7ed957) };
                    for w in e.outline().windows(2) {
                        out.push(Overlay::Line { a: sk.plane.to_world(w[0]), b: sk.plane.to_world(w[1]), color, width: 2.0 });
                    }
                }
            }
            for c in all {
                let on = corners.iter().any(|q| q.distance(*c) < 1e-7);
                out.push(Overlay::Dot {
                    p: sk.plane.to_world(*c),
                    color: if on { Rgba::hex(0xf5a540) } else { Rgba::hex(0x8e8e93) },
                    size: -10.0,
                });
            }
        }
        // Trim: the piece that would go, in the orange of a hovered curve (26.200, s11-084).
        if let Tool::Trim { target: Some((sketch, i, at)) } = &self.tool
            && let Some(sk) = self.session.doc.sketch(*sketch)
            && let Ok(shapecraft_doc::sketch_ops::Trimmed { removed: gone, .. }) =
                shapecraft_doc::sketch_ops::trim(&sk.entities, *i as usize, *at)
        {
            for w in gone.outline().windows(2) {
                out.push(Overlay::Line { a: sk.plane.to_world(w[0]), b: sk.plane.to_world(w[1]), color: Rgba::hex(0xd0861a), width: 2.0 });
            }
        }
        // Extend: the curve it would grow, and a ring where it would end.
        if let Tool::Extend { target: Some((sketch, i, at)), .. } = &self.tool
            && let Some(sk) = self.session.doc.sketch(*sketch)
            && let Some(e) = sk.entities.get(*i as usize)
        {
            let orange = Rgba::hex(0xd0861a);
            for w in e.outline().windows(2) {
                out.push(Overlay::Line { a: sk.plane.to_world(w[0]), b: sk.plane.to_world(w[1]), color: orange, width: 2.0 });
            }
            if let Ok(x) = shapecraft_doc::sketch_ops::extend(&sk.entities, *i as usize, *at) {
                out.push(Overlay::Dot { p: sk.plane.to_world(x.to), color: orange.with_alpha(170), size: 18.0 });
                out.push(Overlay::Dot { p: sk.plane.to_world(x.to), color: Rgba::hex(0x2e2e33), size: 8.0 });
            }
        }
        // A live fillet or chamfer keeps its edges drawn picked where they were: they're gone
        // from the rounded body, which isn't picked as a whole.
        if let Tool::Fillet(t) = &self.tool
            && self.is_live()
            && let Some(b) = self.session.before_last_step().and_then(|d| d.body(t.body))
        {
            let c = if theme::is_light() { SceneColors::light() } else { SceneColors::default() }.selected;
            for (line, edge) in b.mesh.edges.iter().zip(&b.mesh.edge_ids) {
                if t.edges.contains(edge) {
                    for w in line.windows(2) {
                        out.push(Overlay::Line {
                            a: DVec3::from(w[0].map(f64::from)),
                            b: DVec3::from(w[1].map(f64::from)),
                            color: c,
                            width: 3.0,
                        });
                    }
                }
            }
        }
        // A cut (Subtract, picked or auto) shows the volume it takes away tinted red over the part, live or not
        // (26.202, s36-disc-pull). Otherwise the ghost only stands in until the live geometry is ready (or if the
        // kernel refuses).
        if let Tool::Extrude(t) = &self.tool {
            // A typed depth shows once Return applies it (26.202, s39-cut-typed: only the orange profile meanwhile).
            if self.badge_current(crate::workspace::badges::Badge::Result) == Some(3) {
                t.cut_overlays(&mut out);
            } else if !self.has_live_preview() && !self.is_live() && self.growing_face().is_none() {
                t.overlays(&mut out);
            }
        }
        self.pattern_copy_overlays(&mut out);
        self.section_cap_overlays(&mut out, self.camera.world_per_pixel(self.size().y));
        out
    }

    /// Bodies a boolean shows see-through (observed 383–384): Subtract's target blue, what it cuts away cyan; a
    /// Union's or Intersect's bodies cyan once there are two.
    /// Split Body applied, before Done: the pieces grey-teal, the cuts showing as edges (s12-018).
    /// A face growing out (Extrude): the grown body in its own grey, see-through.
    pub(super) fn split_tints(&self) -> Vec<(shapecraft_doc::ItemId, Rgba)> {
        let mut tints = self.split_tints_of_tool();
        // What Undo or Redo just changed lights up blue-white and fades back to its own colour.
        if let Some((ids, since)) = &self.undo_flash
            && tints.is_empty()
        {
            let grey = if theme::is_light() { SceneColors::light() } else { SceneColors::default() }.body;
            let u = ((self.now - since) / UNDO_FLASH_S).clamp(0.0, 1.0) as f32;
            // Up fast, then a long fade.
            let k = UNDO_FLASH_PEAK * if u < 0.15 { u / 0.15 } else { 1.0 - (u - 0.15) / 0.85 };
            let k = k.clamp(0.0, 1.0);
            for id in ids {
                let Some(b) = self.session.doc.body(*id) else { continue };
                let own = b
                    .appearance
                    .as_ref()
                    .map_or(grey, |a| Rgba((a.color[0] * 255.0) as u8, (a.color[1] * 255.0) as u8, (a.color[2] * 255.0) as u8, 255));
                let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * k).round() as u8;
                let hi = UNDO_FLASH_COLOR;
                tints.push((*id, Rgba(mix(own.0, hi.0), mix(own.1, hi.1), mix(own.2, hi.2), 255)));
            }
        }
        tints
    }

    fn split_tints_of_tool(&self) -> Vec<(shapecraft_doc::ItemId, Rgba)> {
        let grey = if theme::is_light() { SceneColors::light() } else { SceneColors::default() }.body;
        // Section View waiting for its plane, and Plane - Midplane: every body see-through, so the origin's planes
        // (and the new midplane, green until Done) show inside (as observed).
        if self.section_pick.is_some() || matches!(self.tool, Tool::Midplane | Tool::MidplanePick) {
            let own = |b: &shapecraft_doc::Body| {
                b.appearance
                    .as_ref()
                    .map_or(grey, |a| Rgba((a.color[0] * 255.0) as u8, (a.color[1] * 255.0) as u8, (a.color[2] * 255.0) as u8, 255))
            };
            let mut tints: Vec<_> = self.session.doc.bodies.iter().map(|b| (b.id, own(b).with_alpha(190))).collect();
            if matches!(self.tool, Tool::Midplane)
                && let Some(p) = self.session.doc.planes.last()
            {
                tints.push((p.id, Rgba(60, 200, 70, 66)));
            }
            return tints;
        }
        // Offset Plane's new plane is a dark green until it's made (as observed).
        if matches!(self.tool, Tool::OffsetPlane(_))
            && let Some(p) = self.preview.as_ref().and_then(|p| p.doc.as_ref()?.planes.last())
        {
            return vec![(p.id, Rgba(50, 80, 30, 66))];
        }
        if let Some((body, _)) = self.growing_face() {
            return vec![(body, Rgba(grey.0, grey.1, grey.2, 150))];
        }
        // A running pattern set to Intersect: the bodies it works on see-through, the pieces left of them in the
        // copies' colour.
        if let Some((_, color)) = self.pattern_tinted().filter(|(r, _)| *r == "intersect") {
            let shown = self.shown_doc();
            let worked = self.session.doc.bodies.iter().map(|b| b.id).filter(|b| shown.body(Self::before_id(*b)).is_some());
            return worked.flat_map(|b| [(Self::before_id(b), Rgba(grey.0, grey.1, grey.2, 45)), (b, color)]).collect();
        }
        // A profile pulled out into a new body: that body in plain grey, a little see-through, so its sketch shows
        // inside it.
        if let Tool::Extrude(t) = &self.tool
            && matches!(t.target, crate::workspace::tools::Target::Region { .. })
            && (self.is_live() || self.has_live_preview())
            && self.badge_current(crate::workspace::badges::Badge::Result) != Some(3)
            && let Some(base) = &self.cut_base
        {
            let shown = self.shown_doc();
            return shown.bodies.iter().filter(|b| base.body(b.id).is_none()).map(|b| (b.id, Rgba(grey.0, grey.1, grey.2, 205))).collect();
        }
        // Translate once its start is picked: the items where they were see-through teal, the ones following the
        // pointer (or the copies) plain (as observed, 26.230).
        if let Tool::Translate { items, from: Some(_), copy, .. } = &self.tool
            && self.has_live_preview()
        {
            let plain = Rgba(grey.0, grey.1, grey.2, 255);
            return if *copy {
                let shown = self.shown_doc();
                let copies = shown.bodies.iter().filter(|b| self.session.doc.body(b.id).is_none()).map(|b| (b.id, plain));
                items.iter().map(|b| (*b, ALIGN_TINT)).chain(copies).collect()
            } else {
                items.iter().flat_map(|b| [(Self::before_id(*b), ALIGN_TINT), (*b, plain)]).collect()
            };
        }
        // Rotate Around Axis turning bodies (not copies, which leave them picked where they are): where they're going
        // plain (the ghost where they were is drawn see-through, see boolean_ghosts).
        if let Tool::RotateAxis(t) = &self.tool
            && !t.copy
            && self.turned_from().is_some()
        {
            let plain = Rgba(grey.0, grey.1, grey.2, 255);
            return t.items().into_iter().map(|b| (b, plain)).collect();
        }
        // 3D Mirror's result is grey whatever the bodies' colours: the copies, new after the model's own bodies, or
        // the bodies themselves.
        if let Tool::BodyMirror(t) = &self.tool
            && let Some(made) = self.preview.as_ref().and_then(|p| p.doc.as_ref())
        {
            let copies = made.bodies.iter().skip(self.session.doc.bodies.len()).map(|b| b.id);
            return t.bodies().filter(|_| !t.keep).chain(copies).map(|b| (b, grey)).collect();
        }
        match &self.tool {
            Tool::Mirror(t) if t.split && self.is_live() => t.items.iter().chain(&t.pieces).map(|b| (*b, Rgba::hex(0x7da6b4))).collect(),
            _ => Vec::new(),
        }
    }

    /// The bodies Align is lining up, from the moment they are chosen to Done.
    pub(super) fn align_bodies(&self) -> Option<&[shapecraft_doc::ItemId]> {
        match &self.tool {
            Tool::Align { items, chosen: true, .. } => Some(items),
            Tool::Move(t) if t.align.is_some() => Some(&t.items),
            _ => None,
        }
    }

    /// Bodies drawn see-through, their edges showing: a boolean's bodies, the ones Align is lining up (from the
    /// moment they are chosen to Done), where Rotate Around Axis's bodies were (grey while the handle is held, teal
    /// once let go), and where 3D Mirror's were without Keep Original.
    pub(in crate::workspace) fn boolean_ghosts(&self) -> Vec<(shapecraft_doc::ItemId, Rgba)> {
        if let Tool::RotateAxis(t) = &self.tool
            && !t.copy
            && self.turned_from().is_some()
        {
            return t.items().into_iter().map(|b| (Self::before_id(b), turned_tint(t))).collect();
        }
        if let Tool::BodyMirror(t) = &self.tool
            && !t.keep
            && self.has_live_preview()
        {
            return t.bodies().map(|b| (Self::before_id(b), mirrored_tint(t))).collect();
        }
        if let Some(items) = self.align_bodies() {
            return items.iter().map(|b| (*b, ALIGN_TINT.with_alpha(255))).collect();
        }
        let Tool::Boolean(t) = &self.tool else { return Vec::new() };
        if t.op == "subtract" {
            t.targets.iter().map(|b| (*b, Rgba::hex(0x3d7bff))).chain(t.tools.iter().map(|b| (*b, Rgba::hex(0x1fb8e8)))).collect()
        } else if t.targets.len() >= 2 {
            t.targets.iter().map(|b| (*b, Rgba::hex(0x1fb8e8))).collect()
        } else {
            Vec::new()
        }
    }
}

impl Workspace {
    /// Curvature combs (Display Modes ▸ Show Curvature Combs): on each curved sketch curve
    /// shown, thin light-blue teeth stand out from the curve's outer side, as long as it is curved, and a red line
    /// joins their tips. One scale per curve, so a circle's comb is an even band a little wider than the circle.
    fn curvature_combs(&self, out: &mut Vec<Overlay>) {
        use shapecraft_doc::SketchEntity as E;
        let tooth = Rgba::hex(0x7fc8f0).with_alpha(170);
        let tips = Rgba::hex(0xe0323c);
        for sk in &self.session.doc.sketches {
            if !(self.session.doc.item_shown(sk.id) || self.session.active_sketch == Some(sk.id)) {
                continue;
            }
            for e in &sk.entities {
                if !matches!(e, E::Circle { .. } | E::Arc { .. } | E::Ellipse { .. } | E::Spline { .. } | E::ControlSpline { .. }) {
                    continue;
                }
                let pts = e.outline();
                if pts.len() < 3 {
                    continue;
                }
                let closed = pts.first().zip(pts.last()).is_some_and(|(a, b)| a.distance(*b) < 1e-9);
                let n = pts.len() - usize::from(closed);
                // The signed curvature at each point from its neighbours (the circle through the three).
                let at = |i: usize| -> Option<(glam::DVec2, glam::DVec2, f64)> {
                    let (a, b, c) = if closed {
                        (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n])
                    } else if i == 0 || i + 1 >= pts.len() {
                        return None;
                    } else {
                        (pts[i - 1], pts[i], pts[i + 1])
                    };
                    let (u, v) = (b - a, c - b);
                    let chord = (c - a).length();
                    if chord < 1e-12 {
                        return None;
                    }
                    let k = 2.0 * u.perp_dot(v) / (u.length() * v.length() * chord).max(1e-18);
                    let tangent = (c - a) / chord;
                    // Teeth point away from the centre of curvature.
                    let out_dir = -tangent.perp() * k.signum();
                    Some((b, out_dir, k.abs()))
                };
                let found: Vec<_> = (0..n).filter_map(at).collect();
                // Density: teeth every 1/density of a sample, in between ones interpolated.
                let density = self.view_opts.comb_density.clamp(0.1, 3.0);
                let mut samples = Vec::new();
                let mut f = 0.0;
                while f <= (found.len().max(1) - 1) as f64 + 1e-9 && samples.len() < 4000 {
                    let (i, t) = (f.floor() as usize, f.fract());
                    match (found.get(i), found.get(i + 1)) {
                        (Some(a), Some(b)) if t > 1e-9 => {
                            samples.push((a.0.lerp(b.0, t), a.1.lerp(b.1, t).normalize_or_zero(), a.2 + (b.2 - a.2) * t))
                        }
                        (Some(a), _) => samples.push(*a),
                        _ => break,
                    }
                    f += 1.0 / density;
                }
                let (lo, hi) = pts.iter().fold((pts[0], pts[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
                let size = (hi - lo).length().max(1e-6);
                let kmax = samples.iter().map(|s| s.2).fold(0.0, f64::max);
                if kmax < 1e-9 {
                    continue;
                }
                // The longest tooth is 4% of the curve's size (a circle's band: 8% of its radius, as observed).
                let scale = 0.04 * size / kmax * self.view_opts.comb_scale.clamp(0.1, 3.0);
                let ends: Vec<glam::DVec2> = samples.iter().map(|(p, d, k)| *p + *d * (k * scale)).collect();
                for ((p, _, _), end) in samples.iter().zip(&ends) {
                    out.push(Overlay::Line { a: sk.plane.to_world(*p), b: sk.plane.to_world(*end), color: tooth, width: 1.0 });
                }
                for w in ends.windows(2) {
                    out.push(Overlay::Line { a: sk.plane.to_world(w[0]), b: sk.plane.to_world(w[1]), color: tips, width: 1.4 });
                }
                if closed && ends.len() > 2 {
                    out.push(Overlay::Line {
                        a: sk.plane.to_world(ends[ends.len() - 1]),
                        b: sk.plane.to_world(ends[0]),
                        color: tips,
                        width: 1.4,
                    });
                }
            }
        }
    }
}
