//! Starting a tool: what each tool needs selected, waiting for it, and the tool a fresh selection predicts.

use glam::DVec3;
use serde_json::json;
use shapecraft_doc::{ItemId, Pick, SketchEntity};

use super::Workspace;
use super::toolbar::ToolKind;
use super::tools::{self, Tool};

impl Workspace {
    pub(in crate::workspace) fn split_cutter(&self, pick: Pick) -> Option<(serde_json::Value, DVec3)> {
        match pick {
            Pick::Face { body, face } => {
                let body_data = self.session.doc.body(body)?;
                let plane = self.session.kernel.face_plane(&body_data.shape, face).ok().flatten()?;
                Some((json!({ "body": body.0, "face": face }), plane.origin))
            }
            Pick::Plane { plane } => Some((json!({ "plane": plane.0 }), self.session.doc.plane(plane)?.plane.origin)),
            Pick::SketchEntity { sketch, entity } => {
                let sk = self.session.doc.sketch(sketch)?;
                let SketchEntity::Line { a, b } = sk.entities.get(entity as usize)? else { return None };
                (a.distance(*b) > 1e-9).then(|| (json!({ "sketch": sketch.0, "entity": entity }), sk.plane.to_world((*a + *b) * 0.5)))
            }
            _ => None,
        }
    }

    pub(in crate::workspace) fn toggle_split_cutter(t: &mut tools::MirrorTool, key: serde_json::Value, at: DVec3) {
        if t.items.iter().any(|body| key["body"].as_u64() == Some(body.0)) {
            return;
        }
        if let Some(i) = t.with.iter().position(|(old, _)| old == &key) {
            t.with.remove(i);
        } else {
            t.with.push((key, at));
        }
    }

    pub(in crate::workspace) fn split_pick(&mut self, mut t: tools::MirrorTool, pick: Pick, at: Option<DVec3>) {
        let cutter = self.split_cutter(pick);
        let target = match pick {
            Pick::Body { body } => Some(body),
            Pick::Edge { body, .. } if t.items.is_empty() => Some(body),
            Pick::Face { body, .. } if t.items.is_empty()
                && (cutter.is_none() || (!t.with.is_empty() && !t.with.iter().any(|(key, _)| key["body"].as_u64() == Some(body.0)))) => Some(body),
            _ => None,
        };
        if let Some(body) = target {
            if let Some(i) = t.items.iter().position(|id| *id == body) {
                t.items.remove(i);
            } else if self.session.doc.body(body).is_some() && !t.pieces.contains(&body) {
                t.with.retain(|(key, _)| key["body"].as_u64() != Some(body.0));
                t.items.push(body);
            }
        } else if let Some((key, origin)) = cutter {
            Self::toggle_split_cutter(&mut t, key, at.unwrap_or(origin));
        }
        self.apply_split(t);
    }

    /// A tool started with nothing (or the wrong thing) selected waits for a selection, as observed (its banner
    /// says what to pick); it starts as soon as what's picked fits.
    pub(in crate::workspace) fn await_selection(&mut self, kind: ToolKind, hint: &'static str) {
        // What's picked that the tool can't take lets go (an edge for Extrude, a region for Fillet: s24 matrix); Sweep
        // keeps picked curves or edges for its path.
        let bodies = self.session.selection_kind() == shapecraft_engine::SelectionKind::Bodies;
        // Move keeps them (Isolate still offered) and waits with the idle column.
        if kind != ToolKind::Move && (kind != ToolKind::Sweep || bodies) {
            self.session.selection.clear();
        }
        let title = match kind {
            ToolKind::Move => "Move/Rotate (M)",
            ToolKind::Mirror => "Mirror",
            ToolKind::Pattern => "Linear Pattern",
            ToolKind::CircularPattern => "Circular Pattern",
            ToolKind::Extrude => "Extrude - One-Sided (E)",
            ToolKind::Fillet => "Chamfer/Fillet (F)",
            ToolKind::Shell => "Shell (H)",
            ToolKind::OffsetFace => "Offset Face",
            ToolKind::OffsetEdge => "Offset Edge (O)",
            ToolKind::Trim => "Trim (T)",
            ToolKind::Project => "Project as Sketch (P)",
            ToolKind::Scale | ToolKind::ScaleNonUniform => "Scale (S)",
            ToolKind::SplitBody => "Split Body",
            ToolKind::RotateAxis => "Rotate Around Axis",
            ToolKind::OffsetPlane => "Plane - Offset",
            ToolKind::Sweep => "Sweep (W)",
            ToolKind::Revolve => "Revolve (V)",
            ToolKind::WrapEmboss => "Wrap & Emboss",
            ToolKind::Thread => "Thread",
            _ => "Select",
        };
        self.tool = Tool::Await { kind, title, hint };
    }

    /// A tool type picked from the menu bar (Sketch ▸ Rectangle ▸ 3 Points): remembered as the toolbar's
    /// pick, then the tool starts that way. A running Offset Edge switches its Type in place.
    pub fn start_variant(&mut self, kind: ToolKind, key: &str, i: usize) {
        if kind == ToolKind::OffsetEdge && matches!(self.tool, Tool::OffsetEdge(_)) {
            self.badge_pick(super::badges::Badge::OffsetType, i);
            return;
        }
        self.variants.insert(key.to_string(), i);
        // An armed drawing tool of the same kind restarts as the new type (its key would cycle it instead).
        if matches!(
            self.tool,
            Tool::Rectangle { .. }
                | Tool::Rect3 { .. }
                | Tool::Circle { .. }
                | Tool::Ellipse { .. }
                | Tool::ByPoints { .. }
                | Tool::Polygon { .. }
                | Tool::Slot { .. }
                | Tool::Spline { .. }
        ) {
            self.tool = Tool::Idle;
        }
        self.start_tool(kind);
    }

    pub fn start_tool(&mut self, kind: ToolKind) {
        if crate::tablet::view_only() {
            self.toast(crate::tablet::VIEW_ONLY_NOTE);
            return;
        }
        // A Mirror step's field being edited ends first: the tool starts on the model with the step in it.
        if self.edits_mirror_step() {
            super::step_card::mirror_edit_end(self, false);
        }
        self.aim_hold = Some(None);
        // The key of the tool a pick already started leaves it as it is, now a picked tool.
        let same = match &self.tool {
            Tool::OffsetFace(_) => kind == ToolKind::OffsetFace,
            Tool::Extrude(_) => kind == ToolKind::Extrude,
            Tool::Fillet(t) => kind == if t.chamfer { ToolKind::Chamfer } else { ToolKind::Fillet },
            Tool::Move(_) => kind == ToolKind::Move,
            _ => false,
        };
        // 26.200: Extrude's key while it runs flips One-Sided / Symmetric, and a bubble says so (s25 e2).
        if !self.predicted
            && same
            && let Tool::Extrude(t) = &mut self.tool
        {
            t.symmetric = !t.symmetric;
            t.two = None;
            self.preview = None;
            self.cycled = Some((super::badges::Badge::Sides, self.now));
            return;
        }
        // O on a running Offset Edge flips its Type, Single / Chain (the same article: cycling works in Offset Edge).
        if !self.predicted && kind == ToolKind::OffsetEdge && matches!(&self.tool, Tool::OffsetEdge(t) if t.face.is_none()) {
            let next = 1 - self.variant("Offset Edge").min(1);
            self.badge_pick(super::badges::Badge::OffsetType, next);
            self.cycled = Some((super::badges::Badge::OffsetType, self.now));
            return;
        }
        // F on a running Fillet flips its Type, Radius / Chordal (26.200 article "Meet Parameter Cards").
        if !self.predicted
            && same
            && let Tool::Fillet(t) = &self.tool
            && !t.chamfer
        {
            let mut t = t.clone();
            t.chordal = !t.chordal;
            self.variants.insert("Fillet Size Type".into(), usize::from(t.chordal));
            self.preview = None;
            self.cycled = Some((super::badges::Badge::SizeType, self.now));
            self.tool = Tool::Fillet(t.clone());
            if t.radius > 1e-9 {
                self.apply_fillet(&t);
            }
            return;
        }
        if self.predicted && self.live_step.is_none() && same {
            self.predicted = false;
            // Extrude's key on the Extrude a region started opens its card too.
            if matches!(self.tool, Tool::Extrude(_)) {
                self.options_menu = Some(self.viewport_rect.left_top());
            }
            return;
        }
        // Another tool ends the open History step as Done does, so that step's Cancel can't take back the tool's work.
        // Picks of it being edited are let go of first, as Escape does.
        super::step_card::edge_end(self, false);
        super::step_picks::end(self, false);
        self.cut_edit = None;
        self.profile_edit = None;
        if self.open_step_alone() {
            self.accept_open_step();
        }
        let only_faces = !self.session.selection.is_empty() && self.session.selection.iter().all(|p| matches!(p, Pick::Face { .. }));
        match kind {
            // M over faces or edges waits for items to move, keeping the pick (s24 matrix). Faces of one body, or one
            // straight edge or rim, move on their own (the gizmo comes up at them); so do sketch regions.
            ToolKind::Move
                if self.session.active_sketch.is_none()
                    && tools::picked_faces(&self.session).is_none()
                    && tools::MoveTool::from_selection(&self.session).is_none_or(|t| t.edge.is_none())
                    && !self.session.selection.is_empty()
                    && self.session.selection.iter().all(|p| matches!(p, Pick::Face { .. } | Pick::Edge { .. })) =>
            {
                self.predicted = false;
                self.live_step = None;
                self.await_selection(ToolKind::Move, "Pick what to move or turn, then use the gizmo.");
                return;
            }
            // As observed (s24 matrix): Fillet on picked faces takes their edges; Move/Rotate drops picked faces and
            // waits for items; Trim does nothing over a pick that isn't sketch curves.
            ToolKind::Fillet | ToolKind::Chamfer if only_faces => {
                let mut edges = Vec::new();
                for p in &self.session.selection {
                    if let Pick::Face { body, face } = *p
                        && let Some(b) = self.session.doc.body(body)
                        && let Ok(list) = self.session.kernel.face_edges(&b.shape, face)
                    {
                        // Seams aren't drawn, so they aren't picked either.
                        edges.extend(list.into_iter().filter(|e| b.mesh.edge_ids.contains(e)).map(|edge| Pick::Edge { body, edge }));
                    }
                }
                self.session.selection = edges;
            }
            ToolKind::Trim
                if self.session.active_sketch.is_none()
                    && !self.session.selection.is_empty()
                    && !self.session.selection.iter().any(|p| matches!(p, Pick::SketchEntity { .. })) =>
            {
                return;
            }
            _ => {}
        }
        self.items_focus = false;
        self.predicted = false;
        self.numeric = None;
        self.line_len = None;
        self.live_step = None;
        match kind {
            ToolKind::Sketch
            | ToolKind::Line
            | ToolKind::Rectangle
            | ToolKind::Circle
            | ToolKind::Polygon
            | ToolKind::Slot
            | ToolKind::Arc
            | ToolKind::Ellipse
            | ToolKind::Spline => {
                let button = kind == ToolKind::Sketch;
                if self.session.active_sketch.is_some() {
                    if !button {
                        self.tool = self.sketch_tool(kind);
                    }
                    return;
                }
                self.pending_tool = (!button).then_some(kind);
                // Preserve the button's face priority for multiple picks.
                let picked = match self.session.selection.as_slice() {
                    [p] => Some(*p),
                    picks if button => picks
                        .iter()
                        .find(|p| matches!(p, Pick::Face { .. }))
                        .or_else(|| picks.iter().find(|p| matches!(p, Pick::Plane { .. })))
                        .copied(),
                    _ => None,
                };
                let started = match picked {
                    Some(Pick::Face { body, face }) if button || self.flat_face(body, face) => self.sketch_on_face(body, face),
                    Some(Pick::Plane { plane }) => self.start_sketch_on(json!({ "construction": plane.0 })),
                    Some(Pick::Region { sketch, .. }) => self.sketch_on_region(sketch),
                    _ => {
                        self.session.selection.clear();
                        if button && crate::tablet::touch_ui() {
                            self.pending_tool = Some(ToolKind::Line);
                        }
                        self.enter_plane_pick();
                        return;
                    }
                };
                if !started {
                    self.pending_tool = None;
                }
            }
            ToolKind::Extrude => match tools::ExtrudeTool::from_selection(&self.session, self.last_hit) {
                Some(t) => {
                    self.remember("extrude");
                    // 26.200 leaves the sketch as Extrude starts: no grid or constraints, the idle column plus
                    // Extrude, Cancel at the bottom (side by side, 2026-11-02). The picked regions stay picked.
                    if self.session.active_sketch.is_some() {
                        let _ = self.run("exit_sketching", json!({}));
                    }
                    self.tool = Tool::Extrude(t);
                }
                None => self.await_selection(ToolKind::Extrude, "Select a sketch region or a flat face to extrude"),
            },
            ToolKind::Chamfer => {
                // A Fillet already up would take this as its key pressed again and flip its size type.
                self.tool = Tool::Idle;
                self.start_tool(ToolKind::Fillet);
                match &mut self.tool {
                    Tool::Fillet(t) => t.chamfer = true,
                    Tool::Await { kind, .. } => *kind = ToolKind::Chamfer,
                    _ => {}
                }
            }
            ToolKind::Fillet => {
                let picked = {
                    // A body becomes all of its edges, as observed (311).
                    if let [Pick::Body { body }] = self.session.selection.as_slice()
                        && let Some(b) = self.session.doc.body(*body)
                    {
                        let body = *body;
                        let mut ids = b.mesh.edge_ids.clone();
                        ids.sort_unstable();
                        ids.dedup();
                        self.session.selection = ids.into_iter().map(|edge| Pick::Edge { body, edge }).collect();
                    }
                    tools::FilletTool::from_selection(&self.session, self.last_hit)
                };
                match picked {
                    Some(mut t) => {
                        self.remember("fillet");
                        // Tools remember their last choices (26.200's Parameter Cards).
                        t.g2 = self.variants.get("Fillet Continuity") == Some(&1);
                        t.chordal = self.variants.get("Fillet Size Type") == Some(&1);
                        t.setback = self.variants.get("Fillet Corner") == Some(&1);
                        self.tool = Tool::Fillet(t);
                    }
                    None => self.await_selection(ToolKind::Fillet, "Select edges or a body to round"),
                }
            }
            ToolKind::Primitive => {
                self.session.selection.clear();
                self.tool = Tool::Primitive(tools::PrimitiveTool::new(self.variant("Primitives")));
            }
            ToolKind::Shell => {
                let picked = {
                    // A body becomes all of its faces, as observed (329: "6 faces", the handle on one of them).
                    if let [Pick::Body { body }] = self.session.selection.as_slice()
                        && let Some(b) = self.session.doc.body(*body)
                    {
                        let body = *body;
                        let mut ids = b.mesh.triangle_faces.clone();
                        ids.sort_unstable();
                        ids.dedup();
                        self.session.selection = ids.into_iter().map(|face| Pick::Face { body, face }).collect();
                    }
                    tools::ShellTool::from_selection(&self.session)
                };
                match picked {
                    Some(mut t) => {
                        self.remember("shell");
                        // The Corner Type picked last time.
                        t.round = self.variants.get("Shell Corner Type") == Some(&1);
                        self.tool = Tool::Shell(t);
                    }
                    None => self.await_selection(ToolKind::Shell, "Select the faces to open, then Shell"),
                }
            }
            ToolKind::Move => match tools::MoveTool::from_selection(&self.session) {
                Some(t) => {
                    self.remember("translate");
                    self.tool = Tool::Move(t);
                }
                None => self.await_selection(ToolKind::Move, "Select bodies or sketch curves to move or rotate"),
            },
            ToolKind::PlaneEdge | ToolKind::PlaneCurve => {
                // A body edge, or a sketch's curve picked outside its sketch.
                let edge = self.session.selection.iter().find_map(|p| match *p {
                    Pick::Edge { body, edge } => Some((body, edge, None)),
                    Pick::SketchEntity { sketch, entity } => Some((ItemId(0), 0, Some((sketch, entity)))),
                    _ => None,
                });
                match edge {
                    Some((body, edge, curve)) => {
                        let through = kind == ToolKind::PlaneEdge;
                        let mut t = tools::EdgePlaneTool { body, edge, curve, through, value: 0.0, dragging: None };
                        // On a curve it starts at the end nearer where the edge was clicked (346).
                        if !through
                            && let (Some(hit), Some(a), Some(b)) =
                                (self.last_hit, t.point_at(&self.session, 0.0), t.point_at(&self.session, 1.0))
                            && hit.distance(b) < hit.distance(a)
                        {
                            t.value = 1.0;
                        }
                        self.remember(if through { "plane_through_edge" } else { "plane_on_curve" });
                        // Made at once, as observed; the handle then changes the same step.
                        let (id, params) = t.request(t.value);
                        if self.run_live(id, params, false) {
                            self.session.selection = vec![t.pick()];
                            self.tool = Tool::EdgePlane(t);
                        }
                    }
                    None => self.await_selection(kind, "Select an edge"),
                }
            }
            ToolKind::Union | ToolKind::Subtract | ToolKind::Intersect => {
                let op = match kind {
                    ToolKind::Subtract => "subtract",
                    ToolKind::Intersect => "intersect",
                    _ => "union",
                };
                let mut bodies: Vec<ItemId> = Vec::new();
                for b in self.session.selection.iter().filter_map(Pick::body) {
                    if !bodies.contains(&b) {
                        bodies.push(b);
                    }
                }
                // Subtract: the first selected body is cut from; any others selected with it are what's cut away.
                let (targets, tools) =
                    if op == "subtract" && bodies.len() > 1 { (bodies[..1].to_vec(), bodies[1..].to_vec()) } else { (bodies, Vec::new()) };
                // With nothing picked it waits for the bodies to be clicked.
                self.remember(op);
                self.session.selection = targets.iter().chain(&tools).map(|&body| Pick::Body { body }).collect();
                self.tool = Tool::Boolean(tools::BooleanTool { op, targets, tools, keep: 0 });
            }
            ToolKind::Translate => {
                let mut items: Vec<ItemId> = Vec::new();
                for p in &self.session.selection {
                    let id = match *p {
                        Pick::Plane { plane } => Some(plane),
                        Pick::Sketch { sketch } => Some(sketch),
                        _ => p.body(),
                    };
                    if let Some(id) = id
                        && !items.contains(&id)
                    {
                        items.push(id);
                    }
                }
                if items.is_empty() {
                    self.await_selection(ToolKind::Translate, "Select items to translate");
                } else {
                    self.remember("translate");
                    let dots = self.key_points_of(&items);
                    self.tool = Tool::Translate { items, from: None, to: None, copy: false, aim: None, dots };
                }
            }
            ToolKind::Mirror => {
                // Sketch curves, or anything while a sketch is open, are mirrored by a click on the plane or line.
                let sketching = self.session.active_sketch.is_some();
                let curves =
                    tools::MirrorTool::from_selection(&self.session).filter(|t| t.across.is_none() && (sketching || t.items.is_empty()));
                match curves {
                    Some(t) => self.tool = Tool::Mirror(t),
                    None if sketching => self.await_selection(ToolKind::Mirror, "Select bodies or sketch curves to mirror"),
                    // Bodies and faces: the tool runs at once, either half picked first.
                    None => {
                        self.remember("mirror");
                        let t = tools::BodyMirrorTool::from_selection(&self.session);
                        self.session.selection = t.selection();
                        self.tool = Tool::BodyMirror(t);
                    }
                }
            }
            ToolKind::SplitBody => {
                self.pending_tool = None;
                let mut tool = tools::MirrorTool {
                    items: Vec::new(), center: DVec3::ZERO, size: 10.0, hovered: None,
                    split: true, keep: self.variants.get("Split Keep") == Some(&1),
                    with: Vec::new(), pieces: Vec::new(), across: None,
                };
                for &pick in &self.session.selection {
                    if let Pick::Body { body } = pick && !tool.items.contains(&body) {
                        tool.items.push(body);
                    }
                }
                for &pick in &self.session.selection {
                    if let Some((cutter, at)) = self.split_cutter(pick) {
                        Self::toggle_split_cutter(&mut tool, cutter, at);
                    }
                }
                self.apply_split(tool);
            }
            ToolKind::OffsetFace => {
                // A whole body picked: Offset Face takes all its faces ("4 faces").
                let whole = if let [Pick::Body { body }] = self.session.selection[..]
                    && let Some(b) = self.session.doc.body(body)
                    && let Ok(n) = self.session.kernel.face_count(&b.shape)
                    && n > 0
                {
                    // The arrow goes on the flat face that faces the camera most (as observed), so it's in view.
                    let toward = self.camera.back();
                    let facing = (0..n)
                        .filter_map(|f| self.session.kernel.face_plane(&b.shape, f).ok().flatten().map(|p| (f, p.normal.dot(toward))))
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(f, _)| f);
                    let mut faces: Vec<u32> = (0..n).filter(|f| Some(*f) != facing).collect();
                    faces.extend(facing);
                    self.session.selection = faces.into_iter().map(|face| Pick::Face { body, face }).collect();
                    true
                } else {
                    false
                };
                match tools::OffsetFaceTool::from_selection(&self.session, self.last_hit.filter(|_| !whole)) {
                    Some(t) => {
                        self.remember("offset_face");
                        self.tool = Tool::OffsetFace(tools::OffsetFaceTool { whole, ..t });
                    }
                    None => self.await_selection(ToolKind::OffsetFace, "Select faces to offset"),
                }
            }
            // A sketch region picked outside its sketch scales right there, the region staying picked.
            ToolKind::ScaleNonUniform => match tools::ScaleTool::from_selection(&self.session, false) {
                Some(t) => {
                    self.remember("scale");
                    self.tool = Tool::Scale(t);
                }
                None => self.await_selection(ToolKind::ScaleNonUniform, self.scale_hint()),
            },
            ToolKind::Scale => match tools::ScaleTool::from_selection(&self.session, true) {
                Some(t) => {
                    self.remember("scale");
                    self.tool = Tool::Scale(t);
                }
                None => self.await_selection(ToolKind::Scale, self.scale_hint()),
            },
            ToolKind::Pattern => {
                let total = self.pattern_total;
                match tools::PatternTool::from_selection(&self.session)
                    .map(|t| tools::PatternTool { dirs: t.dirs.map(|d| tools::LinearDir { total, ..d }), ..t })
                {
                    Some(t) => {
                        self.remember("pattern");
                        self.tool = Tool::Pattern(t);
                    }
                    None => self.await_selection(ToolKind::Pattern, "Select bodies or sketch curves to pattern"),
                }
            }
            ToolKind::CircularPattern => match tools::CircularPatternTool::from_selection(&self.session) {
                Some(t) => {
                    self.remember("pattern_circular");
                    self.tool = Tool::CircularPattern(t);
                }
                None => self.await_selection(ToolKind::CircularPattern, "Select bodies or sketch curves to pattern"),
            },
            ToolKind::RotateAxis => match tools::RotateAxisTool::from_selection(&self.session) {
                Some(t) => {
                    self.remember("rotate");
                    // A picked face or edge turns as itself: what turns is what shows picked.
                    if t.has_picks() {
                        self.session.selection = t.selection();
                    }
                    self.tool = Tool::RotateAxis(t);
                }
                // Outside a sketch only bodies turn: the tool runs at once, the first click picks a body or the axis.
                None if self.session.active_sketch.is_none() => {
                    self.remember("rotate");
                    self.tool = Tool::RotateAxis(tools::RotateAxisTool::waiting());
                }
                None => self.await_selection(ToolKind::RotateAxis, "Select sketch curves to turn"),
            },
            ToolKind::OffsetPlane => match tools::OffsetPlaneTool::from_selection(&self.session) {
                Some(t) => {
                    self.remember("offset_plane");
                    self.tool = Tool::OffsetPlane(t);
                }
                None => self.await_selection(ToolKind::OffsetPlane, "Select a flat face, plane or sketch region to offset from"),
            },
            ToolKind::Align => {
                let mut items: Vec<ItemId> = Vec::new();
                for b in self.session.selection.iter().filter_map(Pick::body) {
                    if !items.contains(&b) {
                        items.push(b);
                    }
                }
                // A picked face or edge is the one to align (as observed for both, 26.230).
                let from = self.session.selection.iter().find_map(|p| match *p {
                    Pick::Face { body, face } => Some(((body, face), false)),
                    Pick::Edge { body, edge } => Some(((body, edge), true)),
                    _ => None,
                });
                // Nothing picked: the bodies are picked in the tool, then Next.
                self.remember("align");
                let edge = from.is_some_and(|f| f.1);
                let chosen = !items.is_empty();
                if !chosen {
                    // Only bodies are picked in that stage, so what else was picked lets go.
                    self.session.selection.clear();
                }
                self.tool = Tool::Align { items, from: from.map(|f| f.0), to: None, flip: false, edge, chosen, from_at: None, drag: None };
            }
            // Project from outside a sketch is Project as Sketch: items, then the face or plane to project onto (s24 matrix).
            ToolKind::Project if self.session.active_sketch.is_some() => {
                self.remember("project");
                let open = self.session.active_sketch;
                if self.session.selection.iter().any(|p| match p {
                    Pick::SketchEntity { sketch, .. } => Some(*sketch) != open,
                    p => matches!(p, Pick::Edge { .. } | Pick::Face { .. }),
                }) {
                    let _ = self.run("project", json!({}));
                }
                self.tool = Tool::Project;
            }
            ToolKind::ReplaceFace | ToolKind::ProjectEdge | ToolKind::Project => {
                // What's picked that the tool takes, badges at their middles (the last one where it was clicked);
                // or nothing yet, picked in the tool.
                let sketch = kind == ToolKind::Project;
                let mut t = tools::OntoTool { project: kind != ToolKind::ReplaceFace, sketch, ..Default::default() };
                let k = &self.session.kernel;
                let middle = |p: &Pick| -> Option<DVec3> {
                    match *p {
                        Pick::Face { body, face } => {
                            Some(k.measure(&self.session.doc.body(body)?.shape, shapecraft_kernel::SubShape::Face(face)).ok()?.1)
                        }
                        Pick::Edge { body, edge } => {
                            Some(k.measure(&self.session.doc.body(body)?.shape, shapecraft_kernel::SubShape::Edge(edge)).ok()?.1)
                        }
                        Pick::Region { sketch, region } => {
                            let bb = k.bounds(&self.session.doc.sketch(sketch)?.region(region)?.face).ok()?;
                            Some((bb.min + bb.max) / 2.0)
                        }
                        _ => None,
                    }
                };
                let picks: Vec<Pick> = self
                    .session
                    .selection
                    .iter()
                    .copied()
                    .filter(|p| t.takes_item(p) || t.project && matches!(p, Pick::Face { .. }))
                    .collect();
                for (i, p) in picks.iter().enumerate() {
                    if !t.project && t.body().is_some_and(|b| Some(b) != p.body()) {
                        continue;
                    }
                    let at = if i + 1 == picks.len() { self.last_hit.or_else(|| middle(p)) } else { middle(p) };
                    if let Some(at) = at {
                        t.items.push((*p, at));
                    }
                }
                // A picked plane is what Project as Sketch projects onto, as Replace Face's is what the faces meet.
                if let [Pick::Plane { plane }] = self.session.selection.as_slice()
                    && kind != ToolKind::ProjectEdge
                    && let Some(p) = self.session.doc.plane(*plane)
                {
                    t.to = Some((json!({ "plane": plane.0 }), p.plane.origin));
                }
                self.remember(t.command());
                self.tool = Tool::Onto(t);
            }
            ToolKind::PlanePerpEdge | ToolKind::PlaneParFace => {
                let perp = kind == ToolKind::PlanePerpEdge;
                // What's picked already serves as the edge or face.
                let base = self
                    .session
                    .selection
                    .iter()
                    .copied()
                    .find(|p| if perp { matches!(p, Pick::Edge { .. }) } else { matches!(p, Pick::Face { .. } | Pick::Plane { .. }) });
                self.tool = Tool::PointPlane { perp, base };
            }
            ToolKind::Axis2 => {
                self.remember("axis_2points");
                self.session.selection.clear();
                self.tool = Tool::Axis2 { points: Vec::new() };
            }
            ToolKind::SketchFillet | ToolKind::SketchChamfer => {
                let chamfer = kind == ToolKind::SketchChamfer;
                let Some(sk) = self.session.active_sketch() else {
                    self.toast(if chamfer {
                        "Chamfer cuts corners inside a sketch: start one first"
                    } else {
                        "Fillet rounds corners inside a sketch: start one first"
                    });
                    return;
                };
                let picked: Vec<usize> = self
                    .session
                    .selection
                    .iter()
                    .filter_map(|p| match *p {
                        Pick::SketchEntity { sketch, entity } if sketch == sk.id => Some(entity as usize),
                        _ => None,
                    })
                    .collect();
                let all = shapecraft_doc::sketch_ops::line_corners(&sk.entities, None);
                let corners =
                    if picked.is_empty() { Vec::new() } else { shapecraft_doc::sketch_ops::line_corners(&sk.entities, Some(&picked)) };
                // About a tenth of the shortest side meeting at a picked corner (0.7 mm on ~7 mm sides, s11-095).
                let shortest = sk
                    .entities
                    .iter()
                    .filter_map(|e| match *e {
                        SketchEntity::Line { a, b } if corners.iter().any(|c| c.distance(a) < 1e-7 || c.distance(b) < 1e-7) => {
                            Some(a.distance(b))
                        }
                        _ => None,
                    })
                    .fold(f64::INFINITY, f64::min);
                let radius = if shortest.is_finite() { (shortest * 0.1 * 10.0).round().max(1.0) / 10.0 } else { 1.0 };
                self.remember(if chamfer { "sketch_chamfer" } else { "sketch_fillet" });
                self.tool = Tool::SketchFillet { all, corners, radius, chamfer };
            }
            ToolKind::Thread => {
                // Live at once on the picked cylindrical faces (no extra click); the standard and the print
                // fit last used stay.
                let standard = shapecraft_engine::thread::Standard::ALL
                    .get(self.variants.get("Thread Standard").copied().unwrap_or(0))
                    .copied()
                    .unwrap_or(shapecraft_engine::thread::Standard::Iso);
                let clearance = self.variants.get("Thread Clearance").map_or(0.0, |&c| c as f64 / 1000.0);
                match tools::ThreadTool::from_selection(&self.session, standard, clearance) {
                    Some(t) => {
                        self.remember("thread");
                        self.apply_thread(t);
                    }
                    None => self.await_selection(ToolKind::Thread, "Pick a cylindrical face to add a thread to."),
                }
            }
            ToolKind::WrapEmboss => {
                // The manual's order: the sketch profiles, then one cylindrical or conical face; the step's card then
                // takes the Emboss depth (negative engraves) and the Rotation.
                let regions = self.session.selection.iter().any(|p| matches!(p, Pick::Region { .. }));
                let face = self.session.selection.iter().any(|p| match *p {
                    Pick::Face { body, face } => {
                        self.session.doc.body(body).is_some_and(|b| self.session.kernel.face_plane(&b.shape, face).ok().flatten().is_none())
                    }
                    _ => false,
                });
                if regions && face {
                    self.tool = Tool::Idle;
                    let before = self.session.undo_depth();
                    if self.run("wrap_emboss", json!({ "depth": 1.0 })).is_some() {
                        self.remember("wrap_emboss");
                        if let Some(step) = self.session.doc.history.len().checked_sub(1) {
                            self.open_history_step(step);
                            // Cancel takes the new step back too, not only what's changed in its card.
                            self.history.open_depth = Some((step, before));
                        }
                    }
                } else if !matches!(self.tool, Tool::Await { kind: ToolKind::WrapEmboss, .. }) {
                    let keep = self.session.selection.clone();
                    self.await_selection(ToolKind::WrapEmboss, "Select the sketch profiles to wrap, then a cylindrical or conical face");
                    self.session.selection = keep;
                }
            }
            ToolKind::Plane3 => {
                self.remember("plane_3points");
                self.session.selection.clear();
                self.tool = Tool::Plane3 { points: Vec::new() };
            }
            ToolKind::Text => {
                // A picked plane (or flat face) takes the text straight away: a sketch on it, the text's box open.
                let on = match self.session.selection.as_slice() {
                    [Pick::Plane { plane }] if self.session.active_sketch.is_none() => Some(json!({ "construction": plane.0 })),
                    [Pick::Face { body, face }] if self.session.active_sketch.is_none() && self.selected_face_is_flat() => {
                        Some(json!({ "body": body.0, "face": face }))
                    }
                    _ => None,
                };
                if on.is_some_and(|on| self.start_sketch_on(on)) {
                    self.remember("text");
                    self.tool = Tool::Text { at: None, text: String::new(), size: 10.0, align: 0, angle: 0.0 };
                    return;
                }
                if self.session.active_sketch.is_none() {
                    self.toast("Text goes into a sketch: start one first");
                } else {
                    self.remember("text");
                    self.tool = Tool::Text { at: None, text: String::new(), size: 10.0, align: 0, angle: 0.0 };
                }
            }
            // Both reach the curves of every shown sketch, with or without one open (#176).
            ToolKind::Trim => {
                self.remember("trim");
                self.session.selection.clear();
                self.tool = Tool::Trim { target: None };
            }
            ToolKind::Extend if self.session.doc.sketches.is_empty() => self.toast("Open a sketch to extend its lines and arcs"),
            ToolKind::Extend => {
                self.remember("extend");
                self.session.selection.clear();
                self.tool = Tool::Extend { target: None, from: self.session.undo_depth() };
            }
            ToolKind::OffsetEdge
                if self.session.active_sketch.is_none() && matches!(self.session.selection.as_slice(), [Pick::Edge { .. }]) =>
            {
                match tools::BodyEdgeOffsetTool::from_selection(&self.session, self.last_hit) {
                    Some(mut t) => {
                        t.face_viewer(self.camera.back());
                        self.tool = Tool::BodyEdgeOffset(t);
                    }
                    None => self.toast("Offset Edge needs a flat face next to the edge"),
                }
            }
            ToolKind::OffsetEdge => {
                let picked: Vec<u32> = self
                    .session
                    .selection
                    .iter()
                    .filter_map(|p| match *p {
                        Pick::SketchEntity { entity, .. } => Some(entity),
                        _ => None,
                    })
                    .collect();
                if self.variant("Offset Edge") == 1 {
                    self.select_offset_chain(self.last_hit);
                }
                match tools::OffsetEdgeTool::from_selection(&self.session, self.last_hit)
                    .or_else(|| tools::OffsetEdgeTool::from_face(&self.session))
                {
                    Some(mut t) => {
                        if !picked.is_empty() {
                            t.picked = picked;
                        }
                        // A region it offsets is outlined in orange by the tool, not picked: the sketch's column
                        // stays, as observed.
                        if t.region.is_some() {
                            self.session.selection.retain(|p| !matches!(p, Pick::Region { .. }));
                        }
                        self.remember("offset_edge");
                        self.tool = Tool::OffsetEdge(t);
                    }
                    None => self.await_selection(ToolKind::OffsetEdge, "Select edges or faces to create an offset sketch"),
                }
            }
            ToolKind::Loft => {
                self.remember("loft");
                let t = tools::LoftTool::from_selection(&self.session);
                self.session.selection = t.picks();
                self.tool = Tool::Loft(t);
            }
            // A loop of one body's edges is closed at once; anything else picks the network.
            ToolKind::Fill => {
                let edges = !self.session.selection.is_empty() && self.session.selection.iter().all(|p| matches!(p, Pick::Edge { .. }));
                if edges {
                    let _ = self.run("fill", json!({}));
                    return;
                }
                self.remember("fill");
                let t = tools::FillTool::from_selection(&self.session);
                self.session.selection = t.picks();
                self.tool = Tool::Fill(t);
            }
            ToolKind::Sweep => match tools::SweepTool::from_selection(&self.session) {
                Some(t) => {
                    self.remember("sweep");
                    self.session.selection = t.picks();
                    self.tool = Tool::Sweep(t);
                }
                None => self.await_selection(ToolKind::Sweep, "Select a region or flat face to sweep"),
            },
            ToolKind::Revolve => match tools::RevolveTool::from_selection(&self.session) {
                Some(t) => {
                    self.remember("revolve");
                    self.tool = Tool::Revolve(t);
                }
                None => self.await_selection(ToolKind::Revolve, "Select a sketch region or flat face to revolve"),
            },
        }
    }

    /// As in the reference, a fresh selection starts the tool it predicts: a face → Offset Face, an edge →
    /// Chamfer/Fillet, a whole body → Move/Rotate (handles show at once). Regions only get the hint.
    pub(super) fn predict_tool(&mut self) {
        // Measure is a mode of its own: picks only measure, the column stays Exit Measure / Measure mode (as observed).
        if !matches!(self.tool, Tool::Idle)
            || self.session.active_sketch.is_some()
            || self.visualizing
            || self.drawings.is_some()
            || self.measuring
        {
            return;
        }
        // Faces or bodies picked with one edge: their bodies turn whole around it (Rotate Around Axis, the edge as the
        // axis), and show picked whole. The edge stays picked: a selection without it would predict Move/Rotate.
        if let Some(t) = tools::RotateAxisTool::items_and_axis(&self.session) {
            let edges = self.session.selection.iter().filter(|p| matches!(p, Pick::Edge { .. })).copied();
            self.session.selection = t.selection().into_iter().chain(edges).collect::<Vec<_>>();
            self.tool = Tool::RotateAxis(t);
            self.predicted = true;
            return;
        }
        let kind = match self.session.selection_kind() {
            shapecraft_engine::SelectionKind::Faces if self.face_extrudes() => ToolKind::Extrude,
            shapecraft_engine::SelectionKind::Faces => ToolKind::OffsetFace,
            // A sketch region starts Extrude right away, arrow and all, as observed.
            shapecraft_engine::SelectionKind::Regions => ToolKind::Extrude,
            shapecraft_engine::SelectionKind::Edges => ToolKind::Fillet,
            // Bodies and construction planes bring up the Move/Rotate gizmo, as observed.
            // So do sketch curves still picked once their sketch was closed.
            shapecraft_engine::SelectionKind::Bodies
            | shapecraft_engine::SelectionKind::Planes
            | shapecraft_engine::SelectionKind::SketchEntities => ToolKind::Move,
            _ => return,
        };
        self.start_tool(kind);
        self.predicted = true;
    }

    /// Whether the picked face brings up Extrude: one flat face, with Preferences set so.
    fn face_extrudes(&self) -> bool {
        self.settings.face_starts == "Extrude"
            && matches!(self.session.selection.as_slice(), [Pick::Face { .. }])
            && tools::ExtrudeTool::from_selection(&self.session, self.last_hit).is_some()
    }

    pub(super) fn flat_face(&self, body: ItemId, face: u32) -> bool {
        self.session.doc.body(body).is_some_and(|b| matches!(self.session.kernel.face_plane(&b.shape, face), Ok(Some(_))))
    }

    /// What Scale waits for: bodies, or in a sketch its curves.
    fn scale_hint(&self) -> &'static str {
        if self.session.active_sketch.is_some() { "Select sketch curves to scale up or down" } else { "Select bodies to scale" }
    }

    /// The selection changed (the Items list, Select All, Select Through, a click): a tool it only predicted gives
    /// way to what the new selection predicts, so a body picked in Items brings up the Move gizmo instead of
    /// leaving the old face's Offset Face arrow up. A tool the user started keeps going.
    pub(crate) fn repredict(&mut self) {
        // Rotate Around Axis waiting for what turns takes the bodies picked (in Items, say).
        if let Tool::RotateAxis(t) = &mut self.tool
            && !t.curves
            && !t.has_picks()
        {
            t.take_selection(&self.session);
            return;
        }
        if matches!(self.tool, Tool::BodyMirror(_)) {
            self.mirror_selected_bodies();
            return;
        }
        if self.predicted {
            self.end_model_tool();
        }
        if matches!(self.tool, Tool::Idle) {
            self.predict_tool();
        }
    }

    /// The History sidebar stays open while sketching. Looking straight at an origin
    /// plane (Front, Left, Top… or any view square to one) skips the plane pick: Sketch or a sketch tool
    /// opens the sketch on that plane at once, the camera stays, the grid fills the view and the tool (Line after
    /// Sketch) is armed, so the next click on the empty background is the first point.
    fn enter_plane_pick(&mut self) {
        if let Some(plane) = self.square_origin_plane()
            && self.start_sketch_in_place(json!({ "plane": plane }))
        {
            return;
        }
        self.tool = Tool::PickPlane { hovered: None };
    }

    /// Preferences ▸ Picking a plane for a sketch tool turns the view to it: a side of the view cube clicked while a
    /// plane is asked for picks that plane.
    pub(super) fn sketch_on_turned_view(&mut self) {
        if self.settings.sketch_turns_view && matches!(self.tool, Tool::PickPlane { .. }) {
            self.enter_plane_pick();
        }
    }

    /// The origin plane the view (or the view it is turning to) looks straight at, if any.
    pub(super) fn square_origin_plane(&self) -> Option<&'static str> {
        let cam = self.anim.as_ref().map_or(self.camera, |a| a.to);
        let back = cam.back();
        [("xy", glam::DVec3::Z), ("xz", glam::DVec3::Y), ("yz", glam::DVec3::X)]
            .into_iter()
            .find(|(_, n)| back.dot(*n).abs() > 1.0 - 1e-6)
            .map(|(name, _)| name)
    }
}
