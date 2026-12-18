//! Sketching: entering and editing sketches, the sketch tools as their picked variants draw, and the geometry
//! helpers they share.

use crate::workspace::tools::PointShape;
use glam::DVec2;
use serde_json::{Value, json};
use shapecraft_doc::{ItemId, Pick};

use super::Workspace;
use super::toolbar::ToolKind;
use super::tools::Tool;

impl Workspace {
    /// Offset Edge, Chain: grows the picked sketch curves to every curve joined to them end to end.
    /// Offset Edge's Chain, as observed: one picked curve takes the outline of the region it borders where it was
    /// picked (`at`), the dividers along that region included, and only that region's part of a curve that goes on
    /// past it. A curve between two regions there (a divider), or beside none, takes in every curve connected to it,
    /// dividers and the outline they rest on too. Several picks take in the curves joined to them end to end. (An
    /// outline with nothing inside it is the same either way: its curves stay picked.)
    pub(super) fn select_offset_chain(&mut self, at: Option<glam::DVec3>) {
        let one = match self.session.selection.as_slice() {
            &[Pick::SketchEntity { sketch, entity }] => Some((sketch, entity)),
            _ => None,
        };
        let Some((sketch, entity)) = one else { return self.select_chains() };
        let Some(sk) = self.session.doc.sketch(sketch) else { return };
        let beside = at.and_then(|at| sk.region_beside(entity, sk.plane.to_local(at))).map(|r| (r, sk.region_entities(r)));
        let connected = sk.connected_curves(entity);
        // A construction curve: the curves joined to it end to end, as before.
        if connected.is_empty() {
            return self.select_chains();
        }
        self.session.selection = connected.iter().map(|&entity| Pick::SketchEntity { sketch, entity }).collect();
        self.chain_picked = Some(self.session.selection.clone());
        if let Some((region, mut outline)) = beside {
            let mut chain = connected;
            chain.sort_unstable();
            outline.sort_unstable();
            if chain != outline {
                self.session.selection = vec![Pick::Region { sketch, region }];
                self.chain_picked = Some(self.session.selection.clone());
            }
        }
    }

    pub(super) fn select_chains(&mut self) {
        // In a sketch, picked edges of bodies on its plane grow to the outlines they're part of.
        let edges: Vec<(ItemId, u32)> = self
            .session
            .selection
            .iter()
            .filter_map(|p| match *p {
                Pick::Edge { body, edge } => Some((body, edge)),
                _ => None,
            })
            .collect();
        if self.session.active_sketch.is_some() && !edges.is_empty() {
            let mut all: Vec<Pick> = Vec::new();
            for (body, edge) in edges {
                for p in self.edge_chain(body, edge) {
                    if !all.contains(&p) {
                        all.push(p);
                    }
                }
            }
            self.session.selection.retain(|p| !matches!(p, Pick::Edge { .. }));
            self.session.selection.extend(all);
            return;
        }
        let mut picked: Vec<(ItemId, u32)> = self
            .session
            .selection
            .iter()
            .filter_map(|p| match *p {
                Pick::SketchEntity { sketch, entity } => Some((sketch, entity)),
                _ => None,
            })
            .collect();
        let Some(&(sketch, _)) = picked.first() else { return };
        let Some(sk) = self.session.doc.sketch(sketch) else { return };
        let ends: Vec<Option<(DVec2, DVec2)>> = sk
            .entities
            .iter()
            .map(|e| {
                let o = e.outline();
                match (o.first(), o.last()) {
                    (Some(a), Some(b)) if a.distance(*b) > 1e-9 => Some((*a, *b)),
                    _ => None,
                }
            })
            .collect();
        let touches = |i: usize, j: usize| match (ends.get(i).copied().flatten(), ends.get(j).copied().flatten()) {
            (Some((a, b)), Some((c, d))) => [a, b].iter().any(|p| p.distance(c) < 1e-6 || p.distance(d) < 1e-6),
            _ => false,
        };
        let mut k = 0;
        while k < picked.len() {
            let i = picked[k].1 as usize;
            for j in 0..ends.len() {
                if picked.iter().all(|p| p.1 as usize != j) && touches(i, j) {
                    picked.push((sketch, j as u32));
                }
            }
            k += 1;
        }
        self.session.selection = picked.into_iter().map(|(sketch, entity)| Pick::SketchEntity { sketch, entity }).collect();
        self.chain_picked = Some(self.session.selection.clone());
    }

    /// The edges of `body` lying on the open sketch's plane that join `edge` end to end: the outline it's part of
    /// (a board's whole outline from one of its sides). Just `edge` when it isn't on the plane.
    pub(super) fn edge_chain(&self, body: ItemId, edge: u32) -> Vec<Pick> {
        let one = vec![Pick::Edge { body, edge }];
        let (Some(sk), Some(b)) = (self.session.active_sketch(), self.session.doc.body(body)) else { return one };
        let (n, o) = (sk.plane.normal(), sk.plane.origin);
        let v = |p: &[f32; 3]| glam::DVec3::new(p[0].into(), p[1].into(), p[2].into());
        let on = |q: glam::DVec3| (q - o).dot(n).abs() < 5e-4 + 1e-6 * q.length();
        // Each edge on the plane with its two ends.
        let ends: Vec<(u32, glam::DVec3, glam::DVec3)> = b
            .mesh
            .edges
            .iter()
            .zip(&b.mesh.edge_ids)
            .filter_map(|(line, &id)| {
                let (first, last) = (v(line.first()?), v(line.last()?));
                line.iter().all(|p| on(v(p))).then_some((id, first, last))
            })
            .collect();
        if !ends.iter().any(|e| e.0 == edge) {
            return one;
        }
        let near = |a: glam::DVec3, c: glam::DVec3| a.distance(c) < 1e-4 * (1.0 + a.length());
        let mut chain = vec![edge];
        let mut k = 0;
        while k < chain.len() && chain.len() < 100_000 {
            let Some(&(_, a, z)) = ends.iter().find(|e| e.0 == chain[k]) else { break };
            for &(id, c, d) in &ends {
                if !chain.contains(&id) && [a, z].iter().any(|p| near(*p, c) || near(*p, d)) {
                    chain.push(id);
                }
            }
            k += 1;
        }
        chain.into_iter().map(|edge| Pick::Edge { body, edge }).collect()
    }

    pub(crate) fn polygon_sides(&self) -> u32 {
        [3, 5, 6, 8][self.variant("Polygon").min(3)]
    }

    /// A sketch tool as its picked variant draws it.
    pub(crate) fn sketch_tool(&self, kind: ToolKind) -> Tool {
        match kind {
            ToolKind::Rectangle if self.variant("Rectangle") == 2 => Tool::Rect3 { a: None, b: None },
            ToolKind::Circle if self.variant("Circle") == 1 => Tool::ByPoints { shape: PointShape::Circle2, pts: Vec::new() },
            ToolKind::Circle if self.variant("Circle") == 2 => Tool::ByPoints { shape: PointShape::Circle3, pts: Vec::new() },
            ToolKind::Ellipse if self.variant("Ellipse") == 1 => Tool::ByPoints { shape: PointShape::EllipseBox, pts: Vec::new() },
            ToolKind::Slot => Tool::Slot { middle: self.variant("Slot") == 1, a: None, b: None, length: None, radius: None },
            ToolKind::Spline => Tool::Spline { points: Vec::new(), control: self.variant("Spline") == 0 },
            _ => Tool::for_sketch_kind(kind),
        }
    }

    /// The rectangle's first corner: where the first click was, or with Center its mirror through it.
    /// A transform running on picked sketch curves (Move/Rotate, Mirror, Scale, the Patterns, Rotate Around Axis):
    /// 26.200 keeps the sketch column, hides the picked curves' dimensions and the selection pill, and puts Cancel
    /// (and Done once something changed) at the bottom (s11-088..093).
    pub(super) fn sketch_transform(&self) -> Option<bool> {
        self.session.active_sketch.as_ref()?;
        match &self.tool {
            Tool::Move(t) if t.items.is_empty() => Some(t.value.abs() > 1e-9 || t.planar.length() > 1e-9),
            Tool::Mirror(_) => Some(false),
            Tool::Pattern(t) => Some(t.spacing.abs() > 1e-9),
            Tool::CircularPattern(t) => Some(t.ready()),
            Tool::RotateAxis(t) => Some(t.angle.abs() > 1e-9),
            Tool::Scale(_) => Some(false),
            _ => None,
        }
    }

    /// Offset Edge running on a sketch region or a body face from outside a sketch.
    pub(super) fn offsetting_region(&self) -> bool {
        self.session.active_sketch.is_none() && matches!(&self.tool, Tool::OffsetEdge(t) if t.region.is_some() || t.face.is_some())
    }

    /// The sketch column with no plane yet: Offset Edge outside a sketch, or a sketch tool (Offset Edge, Trim, Project)
    /// waiting for its pick from outside one (s24 matrix).
    /// The column is the idle set with the running tool joining it: Move waiting for items, a card tool with its card
    /// open (s24 matrix), or Extrude picked by its key or once pulled (s24-007; side by side 2026-11-02).
    pub(super) fn idle_column(&self) -> bool {
        matches!(self.tool, Tool::Await { kind: super::toolbar::ToolKind::Move, .. })
            // (A tool the pick predicted keeps the selection's set with its card open, the tool lit: as for
            // Extrude; a body picked in Items keeps the body set with Move/Rotate lit.)
            || self.card_tool() && self.options_menu.is_some() && !self.predicted
            || self.tool_from_nothing && matches!(self.tool, Tool::Loft(_) | Tool::Sweep(_) | Tool::Fill(_))
            // Sweep with its path picked waits under the idle set.
            || matches!(&self.tool, Tool::Sweep(t) if !t.path.is_empty())
            // A body face started with E keeps the face set, Extrude lit, until it's pulled.
            || matches!(&self.tool, Tool::Extrude(t) if !matches!(t.target, super::tools::Target::Face { .. }))
                && (!self.predicted || self.is_live())
            || matches!(self.tool, Tool::Extrude(_)) && self.is_live()
            // A pulled fillet waits for Done under the idle set (26.202, s40-010, s40-012).
            || matches!(&self.tool, Tool::Fillet(t) if !t.chamfer) && self.is_live()
            // A History step opened on the canvas: the same, its tool lit (as observed).
            || self.tool.opened_step().is_some()
            // So does a pulled Offset Face or a live Move, of faces or bodies.
            || matches!(self.tool, Tool::OffsetFace(_) | Tool::Move(_)) && self.is_live()
            // Move/Rotate started with M on something it doesn't come up for by itself (a sketch region): the idle
            // set with Move/Rotate lit, Cancel at the bottom.
            || matches!(self.tool, Tool::Move(_)) && !self.predicted && self.session.active_sketch.is_none()
    }

    /// A running tool whose ≡ opens a Parameter Card (step_card.rs) rather than an options menu.
    pub(super) fn card_tool(&self) -> bool {
        matches!(&self.tool, Tool::Extrude(_))
            || matches!(&self.tool, Tool::Fillet(_))
            || matches!(&self.tool, Tool::Mirror(t) if t.split)
            || matches!(&self.tool, Tool::Thread(_) | Tool::Loft(_) | Tool::Sweep(_) | Tool::Fill(_) | Tool::Shell(_))
            || super::step_card::has_options_card(self)
            || matches!(&self.tool, Tool::Primitive(t) if t.at.is_some())
    }

    pub(super) fn sketch_column_no_plane(&self) -> bool {
        self.offsetting_region()
            // Scale on a region outside its sketch, waiting and once pulled.
            || self.session.active_sketch.is_none()
                && matches!(&self.tool, Tool::Scale(t) if t.items.is_empty() && t.edge.is_none() && t.face.is_none())
                && self.session.selection.iter().any(|p| matches!(p, Pick::Region { .. } | Pick::SketchEntity { .. }))
            || self.session.active_sketch.is_none()
                && (matches!(self.tool, Tool::Await { kind: ToolKind::OffsetEdge, .. } | Tool::BodyEdgeOffset(_) | Tool::Trim { .. } | Tool::Extend { .. })
                    || matches!(&self.tool, Tool::Onto(t) if t.sketch))
    }

    /// Where the segment being drawn from `last` ends: the cursor, or at the length fixed with Tab toward it.
    pub(crate) fn line_end(&self, last: DVec2, cursor: DVec2) -> DVec2 {
        match self.line_len {
            Some(len) => last + (cursor - last).normalize_or(DVec2::X) * len,
            None => cursor,
        }
    }

    pub(crate) fn rect_corner(&self, first: DVec2, cursor: DVec2) -> DVec2 {
        if self.variant("Rectangle") == 0 { first * 2.0 - cursor } else { first }
    }

    /// Where the rectangle's moving corner is: the cursor, or with a width typed (and Tab), the cursor's height at
    /// that width on the cursor's side.
    pub(crate) fn rect_cursor(&self, first: DVec2, cursor: DVec2) -> DVec2 {
        let Some(w) = self.rect_width else { return cursor };
        let sx = if cursor.x < first.x { -1.0 } else { 1.0 };
        let half = if self.variant("Rectangle") == 0 { 0.5 } else { 1.0 };
        DVec2::new(first.x + sx * w * half, cursor.y)
    }

    /// The sketch being edited: which of its elements the constraints pin down (found once per change).
    pub(crate) fn defined_elements(&mut self) -> Vec<bool> {
        let Some(id) = self.session.active_sketch else { return Vec::new() };
        let rev = self.session.revision;
        if let Some((r, s, v)) = &self.defined
            && *r == rev
            && *s == id
        {
            return v.clone();
        }
        let v = self
            .session
            .doc
            .sketch(id)
            .map(|s| shapecraft_doc::constraints::fully_defined(&s.entities, &s.constraints))
            .unwrap_or_default();
        self.defined = Some((rev, id, v.clone()));
        v
    }

    /// Opens a sketch as it was at its history step (the steps after it wait until the sketch is left).
    pub(crate) fn edit_sketch_step(&mut self, step: usize) {
        if self.run("edit_sketch_step", json!({ "step": step })).is_none() {
            return;
        }
        self.history.open = None;
        self.history.editing = None;
        if let Some(plane) = self.session.active_sketch.and_then(|id| self.session.doc.sketch(id)).map(|s| s.plane) {
            self.focus_plane(plane);
        }
    }

    /// A shown sketch with curves lying on the plane through `origin` square to `normal`: starting a sketch there opens
    /// it instead of starting another (s24 matrix).
    pub(super) fn shown_sketch_on(&self, origin: glam::DVec3, normal: glam::DVec3) -> Option<ItemId> {
        let n = normal.try_normalize()?;
        self.session
            .doc
            .sketches
            .iter()
            .filter(|s| !s.entities.is_empty() && self.session.doc.item_shown(s.id))
            .find(|s| s.plane.normal().dot(n).abs() > 1.0 - 1e-9 && (s.plane.origin - origin).dot(n).abs() < 1e-6)
            .map(|s| s.id)
    }

    /// Opens a finished sketch for editing where it is in the history, without turning the camera (a double-click
    /// on its curves, as observed: the "Normal to Sketch" pill offers the turn).
    pub(crate) fn open_sketch_in_place(&mut self, sketch: ItemId) -> bool {
        let Some(step) = self.session.doc.history.iter().position(|h| h.kind == "sketch" && h.sketch == Some(sketch)) else { return false };
        if self.run("edit_sketch_step", json!({ "step": step })).is_none() {
            return false;
        }
        self.history.open = None;
        self.history.editing = None;
        true
    }

    /// Opens the shown sketch already on the plane a new one would be started on, so its curves can be worked on
    /// instead of lying under an empty sketch that takes no part in them (#176).
    fn continue_sketch_on(&mut self, params: &Value) -> bool {
        use glam::DVec3;
        let id = |key: &str| params.get(key).and_then(Value::as_u64);
        let vec = |key: &str| params.get(key).and_then(|v| serde_json::from_value::<[f64; 3]>(v.clone()).ok()).map(DVec3::from);
        let on = if let Some((body, face)) = id("body").zip(id("face")) {
            let shape = self.session.doc.body(ItemId(body)).map(|b| b.shape.clone());
            shape.and_then(|s| self.session.kernel.face_plane(&s, face as u32).ok().flatten()).map(|p| (p.origin, p.normal))
        } else if let Some(plane) = id("construction") {
            self.session.doc.plane(ItemId(plane)).map(|p| (p.plane.origin, p.plane.normal()))
        } else if let Some(name) = params.get("plane").and_then(Value::as_str) {
            let normal = match name {
                "xy" => DVec3::Z,
                "xz" => DVec3::Y,
                _ => DVec3::X,
            };
            Some((DVec3::ZERO, normal))
        } else {
            vec("origin").zip(vec("normal"))
        };
        on.and_then(|(origin, normal)| self.shown_sketch_on(origin, normal)).is_some_and(|sk| self.open_sketch_in_place(sk))
    }

    /// Starts a sketch where the user clicked, or goes on with the one there, without turning the camera or closing
    /// History. Only a new one arms Line when no tool was waiting.
    pub(super) fn start_sketch_in_place(&mut self, params: Value) -> bool {
        if self.continue_sketch_on(&params) {
            self.tool = self.pending_tool.take().map_or(Tool::Idle, |kind| self.sketch_tool(kind));
            return true;
        }
        if self.run("sketch", params).is_none() {
            return false;
        }
        let kind = self.pending_tool.take().unwrap_or(ToolKind::Line);
        self.tool = self.sketch_tool(kind);
        true
    }

    /// Where a sketch "on" a face goes: on the face when it's flat. A curved face has no plane of its own, so the
    /// origin plane facing the view most (Space or Sketch on Face over a cylinder's wall: Front).
    /// Returns the sketch command's params and the plane's (origin, normal).
    pub(crate) fn sketch_on_face_params(&self, body: ItemId, face: u32) -> (Value, Option<(glam::DVec3, glam::DVec3)>) {
        let fp = self.session.doc.body(body).and_then(|b| self.session.kernel.face_plane(&b.shape, face).ok().flatten());
        if let Some(fp) = fp {
            return (json!({ "body": body.0, "face": face }), Some((fp.origin, fp.normal)));
        }
        let (name, normal) = self.facing_origin_plane();
        (json!({ "plane": name }), Some((glam::DVec3::ZERO, normal)))
    }

    /// The origin plane facing the view most: its name for the sketch command and its normal.
    pub(crate) fn facing_origin_plane(&self) -> (&'static str, glam::DVec3) {
        let back = self.camera.back();
        let (x, y, z) = (back.x.abs(), back.y.abs(), back.z.abs());
        if z >= x && z >= y {
            ("xy", glam::DVec3::Z)
        } else if y >= x {
            ("xz", glam::DVec3::Y)
        } else {
            ("yz", glam::DVec3::X)
        }
    }

    /// Sketch on Face (the right-click menu, or Sketch with a face picked): turns to the face and starts sketching on
    /// it, or for a curved face on the origin plane facing the view.
    pub(crate) fn sketch_on_face(&mut self, body: ItemId, face: u32) -> bool {
        let (params, _) = self.sketch_on_face_params(body, face);
        self.start_sketch_on(params)
    }

    /// Space, right-click ▸ Sketch on Face, the Sketch button with a face picked, or the Sketch button's plane-pick
    /// click: turns to the plane (a face is framed too) with Line armed, and nothing drawn yet.
    pub fn start_sketch_on(&mut self, params: Value) -> bool {
        let face = params.get("body").and_then(Value::as_u64).zip(params.get("face").and_then(Value::as_u64));
        let there = self.continue_sketch_on(&params);
        if !there && self.run("sketch", params).is_none() {
            return false;
        }
        if let Some(sk) = self.session.active_sketch() {
            let plane = sk.plane;
            self.focus_plane(plane);
            if let Some((body, face)) = face {
                self.frame_face(plane, ItemId(body), face as u32);
            }
        }
        // A new sketch starts with Line armed unless another sketch tool was waiting for the plane.
        let kind = self.pending_tool.take().or((!there).then_some(ToolKind::Line));
        self.tool = kind.map_or(Tool::Idle, |kind| self.sketch_tool(kind));
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod same_plane_tests {
    use super::*;
    use std::sync::Arc;

    /// #176: Sketch on a plane that has a shown sketch goes on with that one, so Trim reaches its curves. Another plane,
    /// or a hidden sketch, gives a new one.
    #[test]
    fn a_sketch_on_the_same_plane_goes_on_with_the_one_there() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Again");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("circle", &json!({"center": [0, 0], "radius": 10})).unwrap();
        s.execute("line", &json!({"a": [-20, 0], "b": [20, 0]})).unwrap();
        let first = s.active_sketch.unwrap();
        s.execute("exit_sketching", &json!({})).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        assert!(ws.start_sketch_on(json!({ "plane": "xy" })));
        assert_eq!(ws.session.active_sketch, Some(first));
        assert!(matches!(ws.tool, Tool::Idle), "no tool armed over what's there");
        ws.run("trim", json!({ "entity": 1, "at": [0, 0] })).unwrap();
        assert_eq!(ws.session.doc.sketches[0].entities.len(), 3, "the middle is cut out of the line");
        ws.run("exit_sketching", json!({}));
        // With a tool waiting, that tool draws in it.
        ws.pending_tool = Some(ToolKind::Circle);
        assert!(ws.start_sketch_in_place(json!({ "plane": "xy" })));
        assert_eq!(ws.session.active_sketch, Some(first));
        assert!(matches!(ws.tool, Tool::Circle { .. }));
        ws.run("exit_sketching", json!({}));
        assert!(ws.start_sketch_on(json!({ "plane": "xz" })));
        assert_ne!(ws.session.active_sketch, Some(first), "another plane");
        ws.run("exit_sketching", json!({}));
        ws.run("show_hide", json!({ "items": [first.0], "visible": false }));
        assert!(ws.start_sketch_on(json!({ "plane": "xy" })));
        assert_ne!(ws.session.active_sketch, Some(first), "a hidden sketch stays as it is");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod edge_chain_tests {
    use super::*;
    use std::sync::Arc;

    /// In a sketch on a block's top, one picked side of the top grows to the top's whole outline (and not to the
    /// block's other edges), and Offset Edge then starts from those edges.
    #[test]
    fn a_picked_edge_grows_to_its_outline_and_offset_edge_takes_it() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Chains");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [10, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": 1, "region": 0, "distance": 5})).unwrap();
        let body = s.doc.bodies[0].id;
        let top = (0..6).find(|&f| s.kernel.face_plane(&s.doc.bodies[0].shape, f).unwrap().is_some_and(|p| p.origin.z > 4.9)).unwrap();
        s.execute("sketch", &json!({"body": body.0, "face": top})).unwrap();
        let m = s.doc.bodies[0].mesh.clone();
        let k = (0..m.edges.len()).find(|&k| m.edges[k].iter().all(|p| (p[2] - 5.0).abs() < 1e-4)).unwrap();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.session.selection = vec![Pick::Edge { body, edge: m.edge_ids[k] }];
        ws.select_chains();
        assert_eq!(ws.session.selection.len(), 4, "{:?}", ws.session.selection);
        let t = crate::workspace::tools::OffsetEdgeTool::from_selection(&ws.session, None).unwrap();
        assert_eq!(t.edges.len(), 4);
        let (id, params) = t.request(&ws.session, -1.0);
        assert_eq!(id, "offset_edge");
        assert_eq!(params["edges"].as_array().unwrap().len(), 4);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod sketch_fillet_tests {
    use super::*;
    use std::sync::Arc;

    /// #127: Chamfer in a sketch cuts the picked corners at a typed distance.
    #[test]
    fn a_sketch_chamfer_cuts_corners_at_a_typed_distance() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Chamfer");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30]})).unwrap();
        let sketch = s.active_sketch.unwrap();
        s.selection = (0..4).map(|entity| Pick::SketchEntity { sketch, entity }).collect();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(ToolKind::SketchChamfer);
        assert!(matches!(ws.tool, Tool::SketchFillet { chamfer: true, ref corners, .. } if corners.len() == 4));
        ws.numeric = Some("4".into());
        ws.commit_tool();
        let ents = &ws.session.active_sketch().unwrap().entities;
        assert_eq!(ents.len(), 8);
        for e in &ents[4..] {
            let shapecraft_doc::SketchEntity::Line { a, b } = *e else { panic!("{e:?}") };
            assert!(((b - a).abs() - glam::DVec2::splat(4.0)).length() < 1e-9, "{e:?}");
        }
    }

    /// #125: Fillet in a sketch takes a typed radius once it has corners, and Return rounds them with it; a typed
    /// radius on one of the arcs afterwards changes them all, keeping the sides straight.
    #[test]
    fn a_sketch_fillet_takes_a_typed_radius_and_its_arcs_change_together() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Fillet");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"center": [0, 0], "size": [40, 30]})).unwrap();
        let sketch = s.active_sketch.unwrap();
        s.selection = (0..4).map(|entity| Pick::SketchEntity { sketch, entity }).collect();
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        ws.start_tool(ToolKind::SketchFillet);
        assert!(ws.tool.takes_numbers(), "a radius can be typed while Fillet runs");
        ws.numeric = Some("5".into());
        ws.commit_tool();
        let radius =
            |ws: &Workspace, k: usize| shapecraft_doc::constraints::curve(&ws.session.active_sketch().unwrap().entities[k]).unwrap().1;
        assert!((radius(&ws, 4) - 5.0).abs() < 1e-9, "the typed radius: {}", radius(&ws, 4));
        let edit = crate::workspace::viewport::DimEdit {
            sketch,
            entity: 5,
            kind: crate::workspace::viewport::DimKind::Radius,
            other: None,
            pair: None,
        };
        ws.apply_dim(edit, 2.0);
        let ents = ws.session.active_sketch().unwrap().entities.clone();
        for k in 4..8 {
            assert!((radius(&ws, k) - 2.0).abs() < 1e-9, "arc {k}: {}", radius(&ws, k));
        }
        for e in &ents[..4] {
            let shapecraft_doc::SketchEntity::Line { a, b } = *e else { panic!("{e:?}") };
            assert!((a.x - b.x).abs() < 1e-9 || (a.y - b.y).abs() < 1e-9, "a side tilted: {e:?}");
        }
    }
}
