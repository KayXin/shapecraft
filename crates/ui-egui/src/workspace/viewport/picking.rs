//! What is under the pointer: the open sketch's points and picked lines, the origin plane tiles, and model picks.

use egui::Pos2;
use glam::{DVec2, DVec3};
use serde_json::json;
use shapecraft_doc::constraints::{self, Element};
use shapecraft_doc::{ItemId, Pick, SketchEntity, SketchPlane};
use shapecraft_render::{PickContext, PlaneTile, Rgba, pick};

use crate::workspace::ToolKind;
use crate::workspace::Workspace;
use crate::workspace::tools::{AXES, AxisPick, MirrorField, MirrorPlane, Tool, TurnField, sketch_line};

/// A square picked as a splitting tool or as the mirror.
pub(super) const SPLIT_PICKED: Rgba = Rgba::hex(0x8a7cf0).with_alpha(200);
/// The square Offset Plane starts from, and the same under the pointer.
const OFFSET_PICKED: Rgba = Rgba::hex(0x0b7794).with_alpha(200);
const OFFSET_PICKED_HOVER: Rgba = Rgba::hex(0x439ab1).with_alpha(200);

impl Workspace {
    /// Two picked lines of the open sketch that aren't parallel, in the order picked: their angle shows, at their
    /// corner or where they would meet (s15-006, #171).
    pub(in crate::workspace) fn picked_corner(&self) -> Option<(ItemId, u32, u32)> {
        let sk = self.session.active_sketch()?;
        let [Pick::SketchEntity { sketch: s1, entity: e1 }, Pick::SketchEntity { sketch: s2, entity: e2 }] = self.session.selection[..]
        else {
            return None;
        };
        if s1 != sk.id || s2 != sk.id || e1 == e2 {
            return None;
        }
        let (Some(SketchEntity::Line { a: p, b: q }), Some(SketchEntity::Line { a: r, b: t })) =
            (sk.entities.get(e1 as usize), sk.entities.get(e2 as usize))
        else {
            return None;
        };
        let (u, v) = ((*q - *p).try_normalize()?, (*t - *r).try_normalize()?);
        let parallel = u.perp_dot(v).abs() < 1e-6 && !shapecraft_doc::constraints::share_corner((*p, *q), (*r, *t));
        (!parallel).then_some((sk.id, e1, e2))
    }

    /// Edge `edge` of `body` as an element of the open sketch, when it lies on the sketch's plane.
    fn body_edge_on_sketch(&self, body: ItemId, edge: u32) -> Option<Element> {
        let sk = self.session.active_sketch()?;
        let edges = self.body_edges_on(&sk.plane);
        let picked = edges.iter().find(|e| e.body == body && e.edge == edge)?;
        let shape = shapecraft_doc::EdgeShape::of(&picked.curve)?;
        Some(Element::BodyEdge { body, edge, shape })
    }

    /// The one picked body edge, when it lies on the open sketch's plane.
    pub(in crate::workspace) fn picked_body_edge(&self) -> Option<Element> {
        let mut edges = self.session.selection.iter().filter_map(|p| match *p {
            Pick::Edge { body, edge } => Some((body, edge)),
            _ => None,
        });
        let (body, edge) = edges.next()?;
        if edges.next().is_some() {
            return None;
        }
        self.body_edge_on_sketch(body, edge)
    }

    /// The picked parallel lines with a gap between them. A body edge is the fixed side of the gap.
    pub(in crate::workspace) fn picked_gap(&self) -> Option<(ItemId, Element, Element)> {
        let sk = self.session.active_sketch()?;
        let [first, second] = self.session.selection[..] else { return None };
        let line = |pick| match pick {
            Pick::SketchEntity { sketch, entity }
                if sketch == sk.id && matches!(sk.entities.get(entity as usize), Some(SketchEntity::Line { .. })) =>
            {
                Some(Element::Segment { entity, index: 0 })
            }
            Pick::Edge { body, edge } => self.body_edge_on_sketch(body, edge),
            _ => None,
        };
        let (mut a, mut b) = (line(first)?, line(second)?);
        if a.on_body() {
            std::mem::swap(&mut a, &mut b);
        }
        (matches!(a, Element::Segment { .. }) && constraints::line_gap(&sk.entities, a, b)? > 1e-6).then_some((sk.id, a, b))
    }

    /// The angle between the two picked lines (degrees), for the pill's chip.
    pub(in crate::workspace) fn picked_angle(&self) -> Option<f64> {
        // Two flat faces: the angle between them ("2 faces | ∠ 90°").
        if let [Pick::Face { body: b1, face: f1 }, Pick::Face { body: b2, face: f2 }] = self.session.selection[..] {
            let normal = |body, face| {
                let b = self.session.doc.body(body)?;
                self.session.kernel.face_plane(&b.shape, face).ok().flatten().map(|p| p.normal.normalize_or_zero())
            };
            let (n1, n2) = (normal(b1, f1)?, normal(b2, f2)?);
            return Some(n1.dot(n2).abs().clamp(0.0, 1.0).acos().to_degrees());
        }
        let (sketch, a, b) = self.picked_corner()?;
        let sk = self.session.doc.sketch(sketch)?;
        let (Some(SketchEntity::Line { a: p, b: q }), Some(SketchEntity::Line { a: r, b: t })) =
            (sk.entities.get(a as usize), sk.entities.get(b as usize))
        else {
            return None;
        };
        let (_, d1, d2) = shapecraft_doc::constraints::angle_rays((*p, *q), (*r, *t), None);
        Some(shapecraft_doc::constraints::ray_angle(d1, d2).to_degrees())
    }

    /// The open sketch's key point under the cursor (within 8 px), as a pick; else a rectangle's middle, else the
    /// origin. A point lying on either wins, so a shape drawn from the origin stays grabbable there.
    pub(in crate::workspace) fn sketch_point_at(&self, c: Pos2) -> Option<Pick> {
        let sk = self.session.active_sketch()?;
        if let Some(p) = self.point_in_sketch(sk, c) {
            return Some(p);
        }
        let near = |q: DVec2| self.to_screen(sk.plane.to_world(q)).is_some_and(|sp| sp.distance(c) < 8.0);
        // Every line against every line, so big sketches skip it, as `rectangle_centers` does (400).
        let few = sk.entities.len() <= 400;
        let centers = (0..sk.entities.len() as u32).filter(|_| few).filter_map(|i| {
            let lp = shapecraft_doc::rectangle_loop(&sk.entities, i)?;
            (lp.iter().min() == Some(&i)).then_some(Pick::SketchCenter { sketch: sk.id, entity: i })
        });
        let mut found = centers.filter(|p| p.point_element(sk).and_then(|el| constraints::point_of(&sk.entities, el)).is_some_and(near));
        if let Some(p) = found.next() {
            return Some(p);
        }
        near(sk.plane.to_local(DVec3::ZERO)).then_some(Pick::SketchOrigin { sketch: sk.id })
    }

    /// Outside a sketch: a key point (a circle's centre, a line's end) of a shown sketch under the pointer; clicking it
    /// opens that sketch with the point picked (s24-uw-region).
    pub(in crate::workspace) fn shown_sketch_point_at(&self, c: Pos2) -> Option<Pick> {
        if self.session.active_sketch.is_some() {
            return None;
        }
        self.session
            .doc
            .sketches
            .iter()
            .filter(|s| s.visible && !s.entities.is_empty() && self.session.doc.item_shown(s.id))
            .find_map(|sk| self.point_in_sketch(sk, c))
    }

    fn point_in_sketch(&self, sk: &shapecraft_doc::Sketch, c: Pos2) -> Option<Pick> {
        let mut best: Option<(f32, Pick)> = None;
        for (entity, e) in sk.entities.iter().enumerate() {
            if matches!(e, SketchEntity::Text { .. }) {
                continue;
            }
            for (index, q) in shapecraft_doc::constraints::points(e).into_iter().enumerate() {
                let Some(sp) = self.to_screen(sk.plane.to_world(q)) else { continue };
                let d = sp.distance(c);
                if d < 8.0 && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, Pick::SketchPoint { sketch: sk.id, entity: entity as u32, index: index as u32 }));
                }
            }
        }
        best.map(|(_, p)| p)
    }

    /// Where `pick` is, if it's an end of a line of the open sketch (a rectangle's corner is one).
    pub(super) fn line_end_of(&self, pick: Pick) -> Option<DVec2> {
        let sk = self.session.active_sketch()?;
        let Pick::SketchPoint { sketch, entity, index } = pick else { return None };
        let e = sk.entities.get(entity as usize).filter(|e| sketch == sk.id && matches!(e, SketchEntity::Line { .. }))?;
        shapecraft_doc::constraints::points(e).get(index as usize).copied()
    }

    /// The end of a line of the open sketch under the cursor, as a pick.
    pub(super) fn line_end_at(&self, c: Pos2) -> Option<Pick> {
        self.sketch_point_at(c).filter(|p| self.line_end_of(*p).is_some())
    }

    /// The picked points of the open sketch, in its coordinates.
    pub(super) fn picked_points(&self) -> Vec<(DVec2, Option<shapecraft_doc::Element>)> {
        let Some(sk) = self.session.active_sketch() else { return Vec::new() };
        self.session
            .selection
            .iter()
            .filter_map(|p| {
                let el = p.point_element(sk)?;
                Some((constraints::point_of(&sk.entities, el)?, Some(el)))
            })
            .collect()
    }

    /// Mirror's three planes through the selection's center (YZ, XZ, XY).
    /// Mirror and Split Body offer the origin planes, as observed (330, 332): the same small tiles as when
    /// picking a sketch plane, indexed by the axis they're normal to (0 = YZ, 1 = XZ, 2 = XY).
    fn mirror_tiles(&self) -> Vec<(SketchPlane, PlaneTile)> {
        let (hovered, with, across) = match &self.tool {
            Tool::Mirror(t) => (t.hovered, t.with.as_slice(), None),
            Tool::BodyMirror(t) if !t.edits(MirrorField::Items) => (t.hovered, &[][..], t.plane.map(|(p, _)| p)),
            _ => return Vec::new(),
        };
        // In a sketch the mirror is a line of it: no plane tiles (s11-092).
        if self.session.active_sketch.is_some() {
            return Vec::new();
        }
        let [xy, xz, yz] = self.origin_tiles();
        // A tile picked as the mirror, or as a splitting tool of Split Body, turns purple.
        let picked = |i: usize| {
            across == Some(MirrorPlane::World(i))
                || with.iter().any(|(w, _)| w["normal"] == json!(AXES[i].to_array()) && w.get("body").is_none())
        };
        [yz, xz, xy]
            .into_iter()
            .enumerate()
            .map(|(i, (plane, corners))| {
                (plane, PlaneTile { corners, hovered: hovered == Some(i), picked: picked(i).then_some(SPLIT_PICKED) })
            })
            .collect()
    }

    /// A square's side in mm: 74 px on screen at the origin.
    pub(super) fn origin_tile_side(&self) -> f64 {
        self.camera.world_per_pixel(self.size().y) * 74.0
    }

    /// The origin planes' tiles: XY floor in front, XZ to the right, YZ to the left,
    /// half a side away from the axes.
    fn origin_tiles(&self) -> [(SketchPlane, [DVec3; 4]); 3] {
        let s = self.origin_tile_side();
        let g = s * 0.5;
        let tile = |plane: SketchPlane, u0: f64, v0: f64| {
            let c = [
                plane.to_world(DVec2::new(u0, v0)),
                plane.to_world(DVec2::new(u0 + s, v0)),
                plane.to_world(DVec2::new(u0 + s, v0 + s)),
                plane.to_world(DVec2::new(u0, v0 + s)),
            ];
            (plane, c)
        };
        [tile(SketchPlane::XY, g, -g - s), tile(SketchPlane::XZ, g, g), tile(SketchPlane::YZ, -g - s, g)]
    }

    pub(super) fn mirror_tile_under(&self, cursor: Pos2) -> Option<usize> {
        let (o, d) = self.camera.ray(self.local(cursor), self.size());
        let mut best: Option<(f64, usize)> = None;
        for (i, (plane, tile)) in self.mirror_tiles().iter().enumerate() {
            let Some(hit) = plane.intersect_ray(o, d) else { continue };
            let a = plane.to_local(tile.corners[0]);
            let b = plane.to_local(tile.corners[2]);
            let l = plane.to_local(hit);
            let inside = l.x >= a.x.min(b.x) && l.x <= a.x.max(b.x) && l.y >= a.y.min(b.y) && l.y <= a.y.max(b.y);
            let dist = (hit - o).length();
            if inside && best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, i));
            }
        }
        best.map(|(_, i)| i)
    }

    /// The origin axis whose line runs within a few pixels of the cursor (0 X, 1 Y, 2 Z; either side of the origin).
    pub(in crate::workspace) fn world_axis_under(&self, cursor: Pos2) -> Option<usize> {
        self.world_axis_among(cursor, |_| true)
    }

    /// The same among the `usable` ones: an axis the tool can't take doesn't hide another along it on screen.
    fn world_axis_among(&self, cursor: Pos2, usable: impl Fn(usize) -> bool) -> Option<usize> {
        if !self.settings.show_axes {
            return None;
        }
        let (o, d) = self.camera.ray(self.local(cursor), self.size());
        let mut best: Option<(f32, usize)> = None;
        for (i, a) in AXES.iter().enumerate().filter(|(i, _)| usable(*i)) {
            // The axis point nearest the ray under the cursor.
            let b = a.dot(d);
            let den = 1.0 - b * b;
            if den < 1e-9 {
                continue;
            }
            let t = (a.dot(o) - b * d.dot(o)) / den;
            let Some(p) = self.to_screen(*a * t) else { continue };
            let px = p.distance(cursor);
            if px < 6.0 && best.is_none_or(|(bp, _)| px < bp) {
                best = Some((px, i));
            }
        }
        best.map(|(_, i)| i)
    }

    /// The axis a click at `cursor` gives the running tool, or a turn's step whose axis is edited, if it takes one:
    /// what it picks on the model or in its sketch, else the world axis there.
    pub(super) fn axis_under(&self, cursor: Pos2) -> Option<AxisPick> {
        let again = self.pick_edit.as_ref().is_some_and(|ed| ed.turns_about());
        let sketch = match &self.tool {
            _ if again => None,
            Tool::Revolve(t) => t.sketch(),
            // The first axis stays, and sketch curves only turn around a sketch point.
            Tool::RotateAxis(t) if t.step.is_some() && t.editing == Some(TurnField::Axis) => None,
            Tool::RotateAxis(t) if !t.curves && t.step.is_none() && t.about.is_none() => None,
            _ => return None,
        };
        let usable = |i| !matches!(&self.tool, Tool::Revolve(t) if !t.spins_around(&self.session, i));
        // Bodies turn around a line of any shown sketch.
        let turns = again || matches!(self.tool, Tool::RotateAxis(_));
        let s = self.edited_before().unwrap_or(&self.session);
        let line = |p| (turns && sketch_line(s, p).is_some()).then_some(AxisPick::Topo(p));
        self.pick_at(cursor)
            .and_then(|(p, _)| line(p).or_else(|| AxisPick::from_click(s, p, sketch)))
            .or_else(|| self.world_axis_among(cursor, usable).map(AxisPick::World))
    }

    /// Sketch Mirror across an origin axis under the cursor: the plane through it that stands square to the picked
    /// curves' sketch (#104). `(axis, plane normal)`.
    pub(in crate::workspace) fn mirror_axis_under(&self, cursor: Pos2) -> Option<(usize, DVec3)> {
        let Tool::Mirror(t) = &self.tool else { return None };
        if t.split || !t.items.is_empty() {
            return None;
        }
        let sketch = self.session.selection.iter().find_map(Pick::sketch).and_then(|id| self.session.doc.sketch(id))?;
        let i = self.world_axis_under(cursor)?;
        let n = sketch.plane.normal().cross(AXES[i]).try_normalize()?;
        Some((i, n))
    }

    /// A point of a mirror tile on screen (0 YZ, 1 XZ, 2 XY), off the middle where the three cross.
    pub(in crate::workspace) fn mirror_tile_spot(&self, i: usize) -> Option<Pos2> {
        let tiles = self.mirror_tiles();
        let (_, tile) = tiles.get(i)?;
        let c = tile.corners;
        // Its middle, or on the way to a corner where another one covers that.
        let mid = (c[0] + c[1] + c[2] + c[3]) / 4.0;
        [0.0, 0.35, 0.62]
            .iter()
            .flat_map(|f| c.iter().map(move |k| mid + (*k - mid) * *f))
            .filter_map(|q| self.to_screen(q))
            .find(|s| self.mirror_tile_under(*s) == Some(i))
    }

    pub(super) fn plane_tiles(&self) -> Vec<(SketchPlane, PlaneTile)> {
        if matches!(self.tool, Tool::Mirror(_) | Tool::BodyMirror(_)) {
            return self.mirror_tiles();
        }
        if let Some(chosen) = self.offset_plane_squares() {
            let dragging = matches!(&self.tool, Tool::OffsetPlane(t) if t.dragging.is_some());
            let under = self.cursor.filter(|_| !dragging && self.anim.is_none()).and_then(|c| self.origin_tile_under(c));
            let tile = |(i, (plane, corners))| {
                let hovered = under == Some(i);
                // Gray while the plane is pulled, its color back on release.
                let picked = (chosen == Some(i) && !dragging).then_some(if hovered { OFFSET_PICKED_HOVER } else { OFFSET_PICKED });
                (plane, PlaneTile { corners, hovered, picked })
            };
            return self.origin_tiles().into_iter().enumerate().map(tile).collect();
        }
        let hovered = match (self.tool.clone(), self.section_pick) {
            (_, Some(h)) => h,
            // On a touch screen the pencil draws straight onto the floor grid or a face (iPad): no tiles, unless
            // asked for (#95).
            (Tool::PickPlane { .. }, _) if crate::tablet::touch_ui() && !self.settings.touch_plane_squares => return Vec::new(),
            (Tool::PickPlane { hovered }, _) => hovered,
            // Align with a face picked to move: the world planes are targets too, for a click. A dragged point
            // doesn't land on them.
            (Tool::Align { from: Some(_), edge: false, drag: None, .. }, _) => None,
            _ => return Vec::new(),
        };
        self.origin_tiles()
            .into_iter()
            .enumerate()
            .map(|(i, (plane, corners))| (plane, PlaneTile { corners, hovered: hovered == Some(i), picked: None }))
            .collect()
    }

    /// Offset Plane shows the squares from its start until it ends, unless it runs from a face, a plane or a sketch
    /// region, or a sketch is open. `Some(the one picked)` while they show.
    pub(super) fn offset_plane_squares(&self) -> Option<Option<usize>> {
        if self.session.active_sketch.is_some() || self.section_pick.is_some() {
            return None;
        }
        match &self.tool {
            Tool::Await { kind: ToolKind::OffsetPlane, .. } => Some(None),
            Tool::OffsetPlane(t) => t.square().map(Some),
            _ => None,
        }
    }

    pub(super) fn tile_under(&self, cursor: Pos2) -> Option<usize> {
        if self.plane_tiles().is_empty() { None } else { self.origin_tile_under(cursor) }
    }

    /// The origin square under the pointer, whether or not they show.
    fn origin_tile_under(&self, cursor: Pos2) -> Option<usize> {
        let (o, d) = self.camera.ray(self.local(cursor), self.size());
        let mut best: Option<(f64, usize)> = None;
        for (i, (plane, corners)) in self.origin_tiles().iter().enumerate() {
            let Some(hit) = plane.intersect_ray(o, d) else { continue };
            let a = plane.to_local(corners[0]);
            let b = plane.to_local(corners[2]);
            let l = plane.to_local(hit);
            let inside = l.x >= a.x.min(b.x) && l.x <= a.x.max(b.x) && l.y >= a.y.min(b.y) && l.y <= a.y.max(b.y);
            let dist = (hit - o).length();
            if inside && best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, i));
            }
        }
        best.map(|(_, i)| i)
    }

    /// On a touch screen, whether a plane square is under the pen (Preferences ▸ Tablet shows them, #95).
    pub(super) fn touch_square_under(&self, cursor: Pos2) -> bool {
        crate::tablet::touch_ui() && matches!(self.tool, Tool::PickPlane { .. }) && self.tile_under(cursor).is_some()
    }

    /// A mesh body's triangle under the cursor: a point on it and its outward normal (Sketch on Face on a mesh).
    pub(in crate::workspace) fn mesh_triangle_at(&self, cursor: Pos2) -> Option<(DVec3, DVec3)> {
        let (Pick::Body { body }, _) = self.pick_at(cursor)? else { return None };
        let facets = self.session.doc.body(body)?.facets.clone()?;
        let (o, d) = self.camera.ray(self.local(cursor), self.size());
        let (_, at, normal) = facets.hit(o, d)?;
        (normal.length() > 0.5).then_some((at, normal))
    }

    fn pick_context<'a>(&'a self, doc: &'a shapecraft_doc::Document) -> PickContext<'a> {
        PickContext {
            doc,
            active_sketch: self.session.active_sketch,
            camera: &self.camera,
            size: self.size(),
            section: self.section.map(|s| (s.origin(), s.normal)),
            slop: self.pick_slop as f64,
            prefer: self.hover.filter(|_| self.pick_slop > 1.0),
        }
    }

    /// What Project would copy from under the cursor.
    pub(super) fn pick_to_project(&self, cursor: Pos2) -> Option<(Pick, DVec3)> {
        let doc = self.pick_doc();
        shapecraft_render::pick_to_project(&self.pick_context(&doc), self.local(cursor))
    }

    pub(in crate::workspace) fn pick_at(&self, cursor: Pos2) -> Option<(Pick, DVec3)> {
        let doc = self.pick_doc();
        let ctx = self.pick_context(&doc);
        let local = self.local(cursor);
        let hit = if matches!(self.tool, Tool::Idle) && matches!(self.pick_filter, "all" | "edges") {
            shapecraft_render::pick_with_sketch_edges(&ctx, local)
        } else {
            pick(&ctx, local)
        }?;
        // Selection filter: a body for anything on it, or the nearest face or edge under the point.
        let wanted = |p: &Pick| match self.pick_filter {
            "faces" => matches!(p, Pick::Face { .. }),
            "edges" => matches!(p, Pick::Edge { .. }),
            _ => true,
        };
        match (self.pick_filter, hit.0) {
            ("bodies", Pick::Face { body, .. } | Pick::Edge { body, .. }) => Some((Pick::Body { body }, hit.1)),
            (_, p) if wanted(&p) => Some(hit),
            (_, Pick::Face { .. } | Pick::Edge { .. }) => {
                shapecraft_render::pick_through(&ctx, self.local(cursor)).into_iter().map(|(p, _)| p).find(wanted).map(|p| (p, hit.1))
            }
            _ => Some(hit),
        }
    }

    /// Whether 3D Mirror's preview shows something under a screen point: clicks never pick it.
    pub(super) fn on_mirrored_copy(&self, cursor: Pos2) -> bool {
        if !matches!(self.tool, Tool::BodyMirror(_)) || !self.has_live_preview() {
            return false;
        }
        let ctx = PickContext {
            doc: &self.shown_doc(),
            active_sketch: None,
            camera: &self.camera,
            size: self.size(),
            section: self.section.map(|s| (s.origin(), s.normal)),
            slop: self.pick_slop as f64,
            prefer: None,
        };
        pick(&ctx, self.local(cursor)).is_some()
    }

    /// The body face under a screen point, looking through what's drawn on faces (a sketch's regions, curves and
    /// points): for tools that want a face, where a face with a sketch on it would otherwise give the sketch (#115).
    pub(in crate::workspace) fn face_under(&self, cursor: Pos2) -> Option<(shapecraft_doc::ItemId, u32)> {
        match self.pick_at(cursor)?.0 {
            Pick::Face { body, face } => Some((body, face)),
            Pick::Region { .. }
            | Pick::SketchEntity { .. }
            | Pick::SketchPoint { .. }
            | Pick::SketchOrigin { .. }
            | Pick::SketchCenter { .. } => self.picks_through(cursor).into_iter().find_map(|p| match p {
                Pick::Face { body, face } => Some((body, face)),
                _ => None,
            }),
            _ => None,
        }
    }

    /// Everything under a screen point, nearest first (for "Select Through This Point…").
    pub(in crate::workspace) fn picks_through(&self, cursor: Pos2) -> Vec<Pick> {
        self.hits_through(cursor).into_iter().map(|(p, _)| p).collect()
    }

    /// Everything along the ray under a screen point, nearest first, each with how far along the ray it is.
    pub(super) fn hits_through(&self, cursor: Pos2) -> Vec<(Pick, f64)> {
        let doc = self.pick_doc();
        shapecraft_render::pick_through(&self.pick_context(&doc), self.local(cursor))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// The squares' places: YZ left of the origin, XZ right, XY on the floor in front.
    #[test]
    fn origin_squares_sit_as_in_the_reference() {
        let session = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Squares");
        let mut ws = Workspace::new(session, crate::settings::Settings::default());
        ws.view_rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        ws.tool = Tool::PickPlane { hovered: None };
        let s = ws.origin_tile_side();
        assert!((s / ws.camera.world_per_pixel(600.0) - 74.0).abs() < 1e-9);
        let m = s * 0.5 + s / 2.0;
        let mid = |i: usize| ws.plane_tiles()[i].1.corners.iter().copied().sum::<DVec3>() / 4.0;
        for (i, want) in [DVec3::new(m, -m, 0.0), DVec3::new(m, 0.0, m), DVec3::new(0.0, -m, m)].into_iter().enumerate() {
            assert!(mid(i).distance(want) < 1e-9, "{i}: {:?}", mid(i));
            assert_eq!(ws.tile_under(ws.to_screen(want).unwrap()), Some(i));
        }
        let x = |i: usize| ws.to_screen(mid(i)).unwrap().x;
        assert!(x(2) < x(0) && x(0) < x(1), "YZ left, XY in the middle, XZ right");
    }
}
