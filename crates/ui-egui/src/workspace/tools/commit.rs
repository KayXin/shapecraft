//! Committing tools: applying a tool's result to the document, and adding the sketch entities the drawing tools
//! make.

use crate::workspace::tools::PointShape;
use glam::DVec2;
use serde_json::json;
use shapecraft_doc::{ItemId, Pick, SketchEntity};

use super::*;
use crate::workspace::Workspace;
use crate::workspace::viewport::snap::{slot_end, slot_radius};

impl Workspace {
    /// Replace Face / Project as Edge with new picks or options: tries it live (from the model as it was), keeping
    /// a refusal for the card.
    pub(in crate::workspace) fn apply_onto(&mut self, mut t: OntoTool) {
        if self.is_live() {
            self.session.drop_last_step();
            self.live_step = None;
        }
        if let Some(params) = t.params() {
            match self.session.execute(t.command(), &params) {
                Ok(_) => {
                    self.live_step = Some(self.session.revision);
                    self.session.selection.clear();
                }
                Err(e) => {
                    t.error = Some(match e {
                        shapecraft_engine::EngineError::NotAvailable(m) | shapecraft_engine::EngineError::BadParams(m) => m,
                        other => other.to_string(),
                    });
                    // Replace Face: a refused face of the same body joins the faces to replace (s11-126/127).
                    if !t.project
                        && let Some((to, at)) = t.to.take()
                        && let (Some(b), Some(f)) = (to["body"].as_u64(), to["face"].as_u64())
                        && t.body().is_some_and(|x| x.0 == b)
                    {
                        t.items.push((Pick::Face { body: ItemId(b), face: f as u32 }, at));
                    }
                }
            }
        }
        if !self.is_live() {
            self.session.selection = t.items.iter().map(|(p, _)| *p).collect();
        }
        self.tool = Tool::Onto(t);
    }

    /// Split Body with new splitting tools: tried live (on the model as it was); a refusal takes the banner's place
    /// and the tools stay picked.
    pub(in crate::workspace) fn apply_split(&mut self, mut t: MirrorTool) {
        if self.is_live() {
            self.session.drop_last_step();
            self.live_step = None;
        }
        t.pieces.clear();
        if t.items.is_empty() || t.with.is_empty() {
            self.session.selection = t.items.iter().map(|&body| Pick::Body { body }).collect();
        } else {
            let with: Vec<serde_json::Value> = t.with.iter().map(|(w, _)| w.clone()).collect();
            let params = json!({ "items": t.items.iter().map(|i| i.0).collect::<Vec<_>>(), "with": with, "keep": t.keep });
            match self.session.execute("split_body", &params) {
                Ok(r) => {
                    self.live_step = Some(self.session.revision);
                    t.pieces = r.value["bodies"].as_array().into_iter().flatten().filter_map(|v| v.as_u64()).map(ItemId).collect();
                }
                Err(e) => {
                    let text = match e {
                        shapecraft_engine::EngineError::NotAvailable(m) | shapecraft_engine::EngineError::BadParams(m) => m,
                        other => other.to_string(),
                    };
                    self.notice = Some((text, self.now + 3.0));
                }
            }
            // Once a splitting tool is in, the idle set shows with Split Body below it.
            self.session.selection.clear();
        }
        self.tool = Tool::Mirror(t);
    }

    /// Thread with new faces or settings: redone live from the model as it was (one step; it may finish in the
    /// background on a long thread).
    pub(in crate::workspace) fn apply_thread(&mut self, t: ThreadTool) {
        let params = t.params();
        self.preview = None;
        self.tool = Tool::Thread(t);
        self.run_live("thread", params, false);
    }

    /// Return: commits whatever the tool has.
    pub(in crate::workspace) fn commit_tool(&mut self) {
        // Return and Done alike: a pattern takes the value being typed (#96), a turning tool the typed angle.
        self.take_pattern_value();
        let turns = matches!(self.tool, Tool::Revolve(_) | Tool::RotateAxis(_) | Tool::CircularPattern(_))
            || matches!(&self.tool, Tool::EdgePlane(t) if t.through)
            || matches!(&self.tool, Tool::Move(t) if matches!(t.handle, Handle::Ring(_)));
        self.numeric_angle = self.numeric.as_deref().filter(|_| turns).and_then(|n| self.eval_angle(n));
        let kind = self.typed_kind();
        let typed = self.numeric.take().and_then(|t| self.eval_field(&t, kind).ok());
        match self.tool.clone() {
            Tool::Extrude(mut t) => {
                match typed {
                    Some(v) if kind == VarKind::Angle => t.draft = v.clamp(-DRAFT_MAX, DRAFT_MAX) + 0.0,
                    Some(v) => (t.distance, t.draft_active) = (v, false),
                    None => {}
                }
                self.apply_extrude(&t);
            }
            Tool::Fillet(mut t) => {
                if let Some(v) = typed {
                    t.radius = v;
                }
                self.apply_fillet(&t);
            }
            Tool::Thread(mut t) => {
                // A typed value: the length once its ↕ was clicked, else the diameter (snapped to a size).
                if let Some(v) = typed.filter(|v| *v > 0.0) {
                    if t.typing_length {
                        t.custom = true;
                        t.length = v.min(t.face.hi - t.face.lo);
                    } else {
                        t.set_diameter(v);
                    }
                    t.typing_length = false;
                    self.apply_thread(t);
                }
            }
            Tool::Primitive(mut t) => {
                // A typed value goes to the size whose arrow was last pulled or clicked (at first a box's length, the
                // others' diameter); Return with nothing new finishes it.
                if let Some(v) = typed {
                    let size = t.active;
                    t.set_size(size, v);
                }
                t.dragging = None;
                let Some((id, params)) = t.request() else { return };
                if typed.is_none() && self.is_live() && t.applied.as_ref() == Some(&params) {
                    self.finish_live();
                    return;
                }
                if self.run_live(id, params.clone(), false) {
                    t.applied = Some(params);
                    self.tool = Tool::Primitive(t);
                }
            }
            Tool::Shell(mut t) => {
                if let Some(v) = typed {
                    t.thickness = v;
                }
                let (id, params) = t.request(t.thickness);
                if let Some((i, _)) = t.step {
                    // A History step opened on the canvas: the step changes.
                    if t.thickness > 1e-9 {
                        let _ = self.run("edit_step", json!({ "step": i, "params": params }));
                    }
                    self.tool = Tool::Shell(ShellTool { dragging: None, ..t });
                } else if t.thickness > 1e-9 && self.run_live(id, params, false) {
                    self.tool = Tool::Shell(ShellTool { dragging: None, ..t });
                }
            }
            Tool::OffsetFace(mut t) if t.fillet.is_some() => {
                // A fillet's face edits the fillet's own step (history replays); the tool stays on the new radius.
                if let Some(v) = typed {
                    t.set_shown(self.offset_kind(&t), v);
                }
                if t.distance.abs() > 1e-9 {
                    let (id, params) = t.request(t.distance);
                    let r = t.shown(self.offset_kind(&t));
                    if self.run(id, params).is_some() {
                        self.live_step = None;
                        if let (Some(f), true) = (t.fillet.as_mut(), r > 1e-6) {
                            f.radius = r;
                            t.distance = 0.0;
                            t.dragging = None;
                            self.session.selection = t.faces.iter().map(|&face| Pick::Face { body: t.body, face }).collect();
                            self.tool = Tool::OffsetFace(t);
                        } else {
                            self.tool = Tool::OffsetFace(OffsetFaceTool { fillet: None, dragging: None, distance: 0.0, ..t });
                            self.session.selection.clear();
                        }
                    }
                }
            }
            Tool::OffsetFace(mut t) => {
                if let Some(v) = typed {
                    t.set_shown(self.offset_kind(&t), v);
                }
                if t.distance.abs() > 1e-9 || self.is_live() {
                    let (id, params) = t.request(t.distance);
                    if self.run_live(id, params, t.distance.abs() < 1e-9) {
                        self.tool = Tool::OffsetFace(OffsetFaceTool { dragging: None, ..t });
                    }
                }
            }
            Tool::Scale(mut t) => {
                // A plain number is a factor here, not a length. Like Move, the step stays live (as observed): the
                // handle and its value stay, and pulling it again changes the same step.
                let f = typed.unwrap_or(t.factor);
                let (id, params) = t.request(f);
                if self.run_live(id, params, !t.changed(f)) {
                    t.factor = f;
                    self.tool = Tool::Scale(t);
                }
            }
            Tool::Move(mut t) => {
                let v = match t.handle {
                    // A typed distance goes along the arrow as drawn.
                    Handle::Arrow(a) => typed.map(|v| v * self.arrow_sign(&t.frame, a)).unwrap_or(t.value),
                    Handle::Plane(_) => typed.unwrap_or(t.value),
                    Handle::Ring(_) => self.numeric_angle.take().unwrap_or(t.value),
                };
                // As observed, the move stays live: the gizmo and its value stay where the drag left them, and
                // another drag of the same handle (or a typed value) changes the same step.
                let (id, params) = t.request(v);
                // Align's gizmo re-runs the Align step: back at nothing added, the alignment itself stays.
                if self.run_live(id, params, t.align.is_none() && !t.moves(v)) {
                    t.value = v;
                    self.tool = Tool::Move(t);
                }
            }
            Tool::Pattern(mut t) => {
                let k = t.active.min(2);
                if let Some(v) = typed {
                    t.dirs[k].distance = t.typed_along(v);
                }
                if t.step.is_some() {
                    // A History step opened on the canvas: what changed goes into the step, and its tool stays.
                    t.dragging = None;
                    self.tool = Tool::Pattern(t);
                    crate::workspace::step_card::sync_linear_step(self);
                } else if t.pulled() {
                    let (id, params) = t.request(t.dirs[k].distance);
                    if self.run(id, params).is_some() {
                        self.tool = Tool::Idle;
                        self.session.selection.clear();
                    }
                }
            }
            Tool::OffsetPlane(t) => {
                let (id, params) = t.request(typed.unwrap_or(t.distance));
                if self.run(id, params).is_some() {
                    self.tool = Tool::Idle;
                    // The new plane isn't left picked (as observed).
                    self.session.selection.clear();
                }
            }
            Tool::OffsetEdge(t) => {
                let d = typed.unwrap_or(t.distance);
                if d.abs() > 1e-9 {
                    let (id, params) = t.request(&self.session, d);
                    if self.run(id, params).is_some() {
                        self.tool = Tool::Idle;
                        self.session.selection.clear();
                    }
                }
            }
            Tool::BodyMirror(t) if t.edit.is_some() => crate::workspace::step_card::mirror_edit_end(self, true),
            Tool::BodyMirror(t) => {
                if let Some((id, params)) = t.request()
                    && self.run(id, params).is_some()
                {
                    self.tool = Tool::Idle;
                    self.session.selection.clear();
                }
            }
            // Done leaves nothing picked.
            Tool::Loft(t) => {
                if let Some((id, params)) = t.request()
                    && (self.run_off_thread(id, params).is_some() || self.working.is_some())
                {
                    self.tool = Tool::Idle;
                    self.session.selection.clear();
                }
            }
            Tool::Fill(t) => {
                if let Some((id, params)) = t.request()
                    && (self.run_off_thread(id, params).is_some() || self.working.is_some())
                {
                    self.tool = Tool::Idle;
                    self.session.selection.clear();
                }
            }
            Tool::Boolean(t) => {
                if t.ready() {
                    let requests = t.requests();
                    // One command (Union, Intersect, a Subtract from one body) works off the window's thread when it
                    // takes a while (#59); a Subtract from several bodies runs its commands one after another.
                    let ok = match requests.as_slice() {
                        [(id, params)] => self.run_off_thread(id, params.clone()).is_some() || self.working.is_some(),
                        _ => requests.into_iter().fold(true, |ok, (id, params)| self.run(id, params).is_some() && ok),
                    };
                    if ok {
                        self.tool = Tool::Idle;
                        self.session.selection.clear();
                    }
                } else if t.op == "union" && !t.targets.is_empty() {
                    // One body has nothing to join with: Done just ends it.
                    self.tool = Tool::Idle;
                    self.session.selection.clear();
                }
            }
            Tool::BodyEdgeOffset(t) => {
                let d = typed.unwrap_or(t.distance);
                if let Some((id, params)) = t.request(d)
                    && self.run(id, params).is_some()
                {
                    self.tool = Tool::Idle;
                }
            }
            Tool::EdgePlane(mut t) => {
                let v = if t.through { self.numeric_angle.take().unwrap_or(t.value) } else { t.value };
                let (id, params) = t.request(v);
                if self.run_live(id, params, false) {
                    t.value = v;
                    t.dragging = None;
                    // The edge stays selected, as observed (345), not the plane.
                    self.session.selection = vec![t.pick()];
                    self.tool = Tool::EdgePlane(t);
                }
            }
            Tool::Translate { items, from: Some(f), to: Some(t), copy, .. } => {
                let by = t - f;
                let ids: Vec<u64> = items.iter().map(|i| i.0).collect();
                if self.run("translate", json!({ "by": [by.x, by.y, by.z], "items": ids, "copy": copy })).is_some() {
                    // As observed, the moved items stay selected and Move/Rotate takes over.
                    self.tool = Tool::Idle;
                    self.predict_tool();
                }
            }
            Tool::Sweep(t) => {
                if let Some((id, params)) = t.request()
                    && self.run(id, params).is_some()
                {
                    self.tool = Tool::Idle;
                    self.session.selection.clear();
                }
            }
            Tool::Revolve(mut t) => {
                // Typed values are angles here, not lengths, unless Tab moved on to the height.
                let typed_angle = self.numeric_angle.take();
                let angle = if t.height_typed {
                    if let Some(h) = typed {
                        t.height = h;
                    }
                    t.angle.clamp(-t.max_angle(), t.max_angle())
                } else {
                    typed_angle.unwrap_or(t.angle)
                };
                if let Some(params) = t.params(angle)
                    && self.run("revolve", params).is_some()
                {
                    self.tool = Tool::Idle;
                } else {
                    // Refused (turns that overlap, say): the tool stays with what was typed, to change it.
                    t.angle = angle;
                    self.numeric = None;
                    self.tool = Tool::Revolve(t);
                }
            }
            Tool::CircularPattern(mut t) => {
                let angle = self.numeric_angle.take().unwrap_or(t.angle);
                if t.step.is_some() {
                    // A History step opened on the canvas: what changed goes into the step, and its tool stays.
                    t.angle = angle;
                    t.dragging = None;
                    self.tool = Tool::CircularPattern(t);
                    crate::workspace::step_card::sync_circular_step(self);
                } else if let Some((id, params)) = t.request(angle)
                    && self.run(id, params).is_some()
                {
                    self.tool = Tool::Idle;
                    self.session.selection.clear();
                }
            }
            Tool::RotateAxis(mut t) => {
                // Live like Move: the turn applies at once and the handle stays to turn it further; Done ends it.
                let angle = self.numeric_angle.take().unwrap_or(t.angle);
                if t.step.is_some() {
                    // A History step opened on the canvas: what changed goes into the step, and its tool stays.
                    t.angle = angle;
                    t.dragging = None;
                    self.tool = Tool::RotateAxis(t);
                    crate::workspace::step_card::sync_rotate_step(self);
                } else if let Some((id, params)) = t.request(angle)
                    && self.run_live(id, params, angle.abs() < 1e-9)
                {
                    // No turn left: the picks are of the model as it is again, not as the turn renumbered it.
                    if !self.is_live() {
                        self.session.selection = t.selection();
                    }
                    t.angle = angle;
                    t.dragging = None;
                    self.tool = Tool::RotateAxis(t);
                }
            }
            // Return: a typed (or Tab-fixed) length places the segment toward the pointer, then the chain ends
            // (s11-037); without one it just ends.
            Tool::Line { last, .. } => {
                if let (Some(l), Some(cursor)) = (last, self.sketch_cursor())
                    && let Some(len) = typed.map(f64::abs).or(self.line_len)
                    && len > 1e-9
                    && self.add_line(l, l + (cursor - l).normalize_or(DVec2::X) * len)
                {
                    self.drive("distance", len, |_| 0.0);
                }
                self.line_len = None;
                self.tool = Tool::Line { first: None, last: None };
            }
            Tool::Text { at: Some(at), text, size, align, angle } => self.place_text(at, &text, size, align, angle),
            Tool::SketchFillet { corners, radius, chamfer, .. } => {
                let r = typed.map(f64::abs).unwrap_or(radius);
                let pts: Vec<[f64; 2]> = corners.iter().map(|c| [c.x, c.y]).collect();
                let done = if chamfer {
                    self.run("sketch_chamfer", json!({ "corners": pts, "distance": r }))
                } else {
                    self.run("sketch_fillet", json!({ "corners": pts, "radius": r }))
                };
                if !pts.is_empty() && done.is_some() {
                    self.tool = Tool::Idle;
                }
            }
            // Return takes the point under the pointer as the last one (s11-069).
            Tool::Spline { mut points, control } => {
                if let Some(c) = self.sketch_cursor()
                    && points.last().is_some_and(|l| l.distance(c) > 1e-6)
                {
                    points.push(c);
                }
                self.finish_spline(points, control)
            }
            // Return with a typed sweep makes the arc as previewed (to the pointer, or between the placed ends).
            Tool::Arc { a: Some(a), b } => {
                if typed.is_some()
                    && let Some(cursor) = self.sketch_cursor()
                {
                    // The preview reads the typed text, so put it back for the call.
                    self.numeric = typed.map(|v| v.to_string());
                    let arc = self.arc_preview(a, b, cursor);
                    self.numeric = None;
                    if let Some((p, mid, q)) = arc {
                        self.add_arc(p, mid, q);
                    }
                }
            }
            // Slot: Return on a typed value fixes it, and the pointer goes on aiming; Return with nothing
            // typed goes on (the length to the radius, the radius to the finished slot). With the radius fixed, the
            // length is the live value again.
            Tool::Slot { middle, a: Some(a), b, length, radius } => {
                let v = typed.map(f64::abs).filter(|v| *v > 1e-6);
                match (b, v) {
                    (None, Some(v)) => self.tool = Tool::Slot { middle, a: Some(a), b, length: Some(v), radius },
                    (None, None) => {
                        if let (Some(_), Some(cursor)) = (length, self.sketch_cursor()) {
                            let b = Some(slot_end(middle, a, cursor, length));
                            self.tool = Tool::Slot { middle, a: Some(a), b, length, radius };
                        }
                    }
                    (Some(_), Some(v)) if radius.is_none() => {
                        self.tool = Tool::Slot { middle, a: Some(a), b, length, radius: Some(v) };
                    }
                    (Some(b), Some(v)) => {
                        let b = Some(slot_end(middle, a, b, Some(v)));
                        self.tool = Tool::Slot { middle, a: Some(a), b, length: Some(v), radius };
                    }
                    (Some(b), None) => {
                        if let Some(r) = radius.or_else(|| self.sketch_cursor().map(|c| slot_radius(a, b, c))) {
                            self.add_slot(middle, a, b, r, length, radius.is_some());
                        }
                    }
                }
            }
            // Return keeps what Extend grew.
            Tool::Extend { .. } => self.tool = Tool::Idle,
            Tool::Rect3 { a: Some(a), b: Some(b) } => {
                if let (Some(v), Some(cursor)) = (typed, self.sketch_cursor()) {
                    let n = (b - a).perp().normalize_or_zero();
                    let w = if (cursor - b).dot(n) < 0.0 { -v } else { v };
                    self.add_rect3(a, b, b + n * w);
                }
            }
            // Return on a typed width fixes it, like Tab, and the height is live.
            Tool::Rectangle { first: Some(_) } if self.rect_width.is_none() && typed.is_some_and(|v| v.abs() > 1e-9) => {
                self.rect_width = typed.map(f64::abs);
            }
            // Width fixed: the typed value (or the cursor) gives the height, on the cursor's side.
            Tool::Rectangle { first: Some(a) } if self.rect_width.is_some() => {
                let fixed_w = self.rect_width;
                if let Some(cursor) = self.sketch_cursor() {
                    let c = self.rect_cursor(a, cursor);
                    let c = match typed {
                        Some(h) => {
                            let sy = if cursor.y < a.y { -1.0 } else { 1.0 };
                            let half = if self.variant("Rectangle") == 0 { 0.5 } else { 1.0 };
                            DVec2::new(c.x, a.y + sy * h.abs().max(1e-6) * half)
                        }
                        None => c,
                    };
                    self.add_rectangle(a, c);
                    self.drive_rect(fixed_w, typed);
                }
            }
            Tool::Circle { center: Some(c) } => {
                // The typed value is the diameter, as observed ("Ø 20 mm"), unless Preferences ask for radius.
                if let Some(v) = typed {
                    let r = if self.settings.circular_annotations == "Always Radius" { v } else { v / 2.0 };
                    self.add_circle(c, r.abs());
                    self.drive("radius", r.abs(), |_| 0.0);
                }
            }
            Tool::Ellipse { center: Some(c), major } => {
                if let (Some(v), Some(cursor)) = (typed, self.sketch_cursor()) {
                    match major {
                        // The first typed value is the half-axis toward the cursor.
                        None => {
                            let m = c + (cursor - c).normalize_or(DVec2::X) * v.abs();
                            self.tool = Tool::Ellipse { center: Some(c), major: Some(m) };
                        }
                        Some(m) => self.add_ellipse(c, m, v.abs()),
                    }
                }
            }
            Tool::Polygon { center: Some(c) } => {
                if let Some(r) = typed {
                    let angle = self.sketch_cursor().map(|p| (p - c).to_angle()).unwrap_or(std::f64::consts::FRAC_PI_2);
                    self.add_polygon(c, r, angle);
                    self.drive("radius", r.abs(), |_| 0.0);
                }
            }
            // Applied live already: Return is Done (Replace Face, Project as Edge, Split Body).
            Tool::Onto(_) | Tool::Mirror(MirrorTool { split: true, .. }) if self.is_live() => {
                self.live_step = None;
                self.tool = Tool::Idle;
            }
            _ => {}
        }
    }

    /// Opens a pattern's Quantity field with its count, selected (the next key replaces it). A spacing or angle
    /// typed so far goes in first, as Tab fixes a rectangle's width.
    pub(in crate::workspace) fn open_pattern_count(&mut self) {
        if self.pattern_count_field() {
            return;
        }
        let typed = self.numeric.take().filter(|t| !t.trim().is_empty());
        let length = typed.as_deref().and_then(|t| self.eval_typed(t));
        let angle = typed.as_deref().and_then(|t| self.eval_angle(t));
        let count = match &mut self.tool {
            Tool::Pattern(t) => {
                let k = t.active.min(2);
                if let Some(v) = length {
                    t.dirs[k].distance = t.typed_along(v);
                }
                t.count_field = true;
                t.dirs[k].count
            }
            Tool::CircularPattern(t) => {
                if let Some(a) = angle {
                    t.angle = a;
                }
                t.count_field = true;
                t.count
            }
            _ => return,
        };
        self.numeric = Some(count.to_string());
        self.numeric_fresh = true;
        self.numeric_error = None;
        self.preview = None;
    }

    /// Closes a pattern's Quantity field, taking the typed count. False when it wasn't open.
    pub(in crate::workspace) fn take_pattern_count(&mut self) -> bool {
        if !self.pattern_count_field() {
            return false;
        }
        let typed = self.numeric.take().and_then(|t| self.eval_field(&t, VarKind::Number).ok());
        let count = typed.and_then(|v| pattern_count(v).ok());
        let mut refused = None;
        match &mut self.tool {
            Tool::Pattern(t) => {
                t.count_field = false;
                // One direction takes 1 too; the grid's cap says no with its reason.
                if let Some(n) = typed.and_then(|v| pattern_dir_count(v).ok()) {
                    refused = t.set_count(t.active, n).err();
                }
            }
            Tool::CircularPattern(t) => {
                t.count_field = false;
                t.count = count.unwrap_or(t.count);
            }
            _ => {}
        }
        if let Some(why) = refused {
            self.toast(why);
        }
        self.numeric_fresh = false;
        self.preview = None;
        true
    }

    /// A pattern's open value field (Quantity, or the spacing or angle) closes, taking what was typed when it works.
    /// False when the tool isn't a pattern or nothing was open.
    pub(in crate::workspace) fn take_pattern_value(&mut self) -> bool {
        if self.take_pattern_count() {
            return true;
        }
        if !matches!(self.tool, Tool::Pattern(_) | Tool::CircularPattern(_)) {
            return false;
        }
        let Some(text) = self.numeric.take() else { return false };
        let (length, angle) = (self.eval_typed(&text), self.eval_angle(&text));
        match &mut self.tool {
            // A distance typed before any pull or quantity has nothing to space out: the arrow stays at rest.
            Tool::Pattern(t) if !t.takes_distance() => {}
            Tool::Pattern(t) => {
                let d = length.map_or(t.active_dir().distance, |v| t.typed_along(v));
                t.active_dir_mut().distance = d;
            }
            Tool::CircularPattern(t) => t.angle = angle.unwrap_or(t.angle).clamp(-360.0, 360.0),
            _ => {}
        }
        self.numeric_fresh = false;
        self.preview = None;
        true
    }

    pub(in crate::workspace) fn next_numeric_field(&mut self) {
        // A pattern has two fields, the spacing (or angle) and Quantity: Tab goes from one to the other.
        if matches!(self.tool, Tool::Pattern(_) | Tool::CircularPattern(_)) {
            if self.take_pattern_count() {
                self.numeric = Some(String::new());
            } else {
                self.open_pattern_count();
            }
            return;
        }
        // A rectangle has two fields, as observed: Tab fixes the typed width and opens the height.
        if matches!(self.tool, Tool::Rectangle { first: Some(_) })
            && self.rect_width.is_none()
            && let Some(w) = self.numeric.as_deref().and_then(|t| self.eval_typed(t))
            && w.abs() > 1e-9
        {
            self.rect_width = Some(w.abs());
            self.numeric = Some(String::new());
            return;
        }
        // A line: Tab fixes the typed length and the pointer only aims it (s11-035).
        if matches!(self.tool, Tool::Line { last: Some(_), .. })
            && let Some(v) = self.numeric.as_deref().and_then(|t| self.eval_typed(t))
            && v.abs() > 1e-9
        {
            self.line_len = Some(v.abs());
            self.numeric = None;
            return;
        }
        // Revolve: Tab fixes the typed angle and opens the height (a helix rises as it turns).
        let typed_angle = self.numeric.as_deref().and_then(|n| self.eval_angle(n)).filter(|a| a.abs() > 1e-9);
        if let Tool::Revolve(t) = &mut self.tool
            && !t.height_typed
        {
            if let Some(a) = typed_angle {
                t.angle = a.clamp(-360.0 * 200.0, 360.0 * 200.0);
            }
            t.height_typed = true;
            self.numeric = Some(String::new());
            return;
        }
        // Other tools have one field: Tab commits it like Return would.
        self.commit_tool();
    }

    /// Applies the pull. False when there was nothing to apply, or it failed (the part stays as it was); true also
    /// while a long History goes on rebuilding in the background.
    pub(in crate::workspace) fn apply_extrude(&mut self, t: &ExtrudeTool) -> bool {
        // A History step opened on the canvas: the handle worked on changes that step's distance or its draft.
        if let Some((i, _)) = t.step {
            let params = t.step_params();
            let ok = t.distance.abs() > 1e-9 && self.run("edit_step", json!({ "step": i, "params": params })).is_some();
            self.tool = Tool::Extrude(ExtrudeTool { dragging: None, drafting: None, ..t.clone() });
            return ok || self.working.is_some();
        }
        if t.distance.abs() < 1e-9 && !self.is_live() {
            return false;
        }
        let (id, params) = t.request(t.distance);
        // The picked region (or face) stays picked while you keep pulling.
        let keep = self.session.selection.clone();
        let ok = self.run_live(id, params, t.distance.abs() < 1e-9);
        if ok {
            let shapes_left = keep.iter().all(|p| match *p {
                Pick::Region { sketch, region } => self.session.doc.sketch(sketch).is_some_and(|s| s.region(region).is_some()),
                Pick::Face { body, .. } => self.session.doc.body(body).is_some(),
                _ => true,
            });
            if shapes_left {
                self.session.selection = keep;
            }
            // Stay in the tool, still measured from where it started, like the reference: pulling again changes the
            // same extrusion.
            self.tool = Tool::Extrude(ExtrudeTool { dragging: None, drafting: None, ..t.clone() });
        }
        ok
    }

    pub(in crate::workspace) fn apply_fillet(&mut self, t: &FilletTool) {
        if t.radius <= 1e-9 {
            if t.is_single_at_zero() && self.is_live() {
                self.session.drop_last_step();
                self.live_step = None;
                self.session.selection = t.edges.iter().map(|&edge| Pick::Edge { body: t.body, edge }).collect();
            }
            return;
        }
        // A History step opened on the canvas: the pull changes that step.
        if let Some((i, _)) = t.step {
            let (_, params) = fillet_request(t, t.radius);
            let _ = self.run("edit_step", json!({ "step": i, "params": params }));
            self.tool = Tool::Fillet(FilletTool { dragging: None, ..t.clone() });
            return;
        }
        let (id, params) = fillet_request(&FilletTool { replace_rounds: self.settings.extras, ..t.clone() }, t.radius);
        if self.run_live(id, params, false) {
            // Pulled, the tool is the one in use: Cancel and Done show, and clicks add edges to it.
            self.predicted = false;
            // The rounded body isn't shown selected afterwards, as observed (307).
            self.session.selection.clear();
            self.tool = Tool::Fillet(FilletTool { dragging: None, ..t.clone() });
        }
    }

    /// What you just drew keeps its dimensions up but isn't picked (Delete stays grey, and the
    /// second Escape leaves the sketch).
    fn select_new_entity(&mut self, v: &serde_json::Value) {
        let Some(sketch) = v["sketch"].as_u64() else { return };
        // A shape made of several elements (a rectangle's four sides) is selected whole.
        let entities: Vec<u64> = match v["entities"].as_array() {
            Some(list) => list.iter().filter_map(serde_json::Value::as_u64).collect(),
            None => v["entity"].as_u64().into_iter().collect(),
        };
        self.session.selection.clear();
        self.just_drawn = entities.into_iter().map(|entity| Pick::SketchEntity { sketch: ItemId(sketch), entity: entity as u32 }).collect();
    }

    /// The rectangle from its first click to `cursor`: its middle and a corner with Center, else two corners (so
    /// the engine knows where it was started).
    pub(in crate::workspace) fn add_rectangle(&mut self, first: DVec2, cursor: DVec2) {
        self.rect_width = None;
        let params = if self.variant("Rectangle") == 0 {
            let size = (cursor - first).abs() * 2.0;
            json!({ "center": [first.x, first.y], "size": [size.x, size.y] })
        } else {
            json!({ "corner": [first.x, first.y], "opposite": [cursor.x, cursor.y] })
        };
        if let Some(v) = self.run("rectangle", params) {
            self.select_new_entity(&v);
            self.tool = Tool::Rectangle { first: None };
        }
    }

    /// A circle through two or three clicked points, or an ellipse in a clicked box (#128, #129). Points in a line
    /// make nothing and the tool waits for another.
    pub(in crate::workspace) fn add_by_points(&mut self, shape: PointShape, pts: &[DVec2]) {
        let Some((c, rx, ry)) = shape.solve(pts) else {
            self.tool = Tool::ByPoints { shape, pts: pts[..pts.len() - 1].to_vec() };
            return;
        };
        let v = if shape == PointShape::EllipseBox {
            self.run("ellipse", json!({ "center": [c.x, c.y], "rx": rx, "ry": ry, "angle": 0.0 }))
        } else {
            self.run("circle", json!({ "center": [c.x, c.y], "radius": rx }))
        };
        if let Some(v) = v {
            self.select_new_entity(&v);
        }
        self.tool = Tool::ByPoints { shape, pts: Vec::new() };
    }

    /// Rectangle, 3 Points: side a→b, width out to c.
    pub(in crate::workspace) fn add_rect3(&mut self, a: DVec2, b: DVec2, c: DVec2) {
        if let Some(v) = self.run("rectangle", json!({ "points": [[a.x, a.y], [b.x, b.y], [c.x, c.y]] })) {
            self.select_new_entity(&v);
            self.tool = Tool::Rect3 { a: None, b: None };
        }
    }

    /// A slot from its two centers (or its middle and one). Typed sizes stay as dimensions.
    pub(in crate::workspace) fn add_slot(&mut self, middle: bool, a: DVec2, b: DVec2, r: f64, length: Option<f64>, typed_radius: bool) {
        if r < 1e-6 {
            return;
        }
        let first = if middle { "middle" } else { "a" };
        if let Some(v) = self.run("slot", json!({ first: [a.x, a.y], "b": [b.x, b.y], "radius": r })) {
            self.select_new_entity(&v);
            self.tool = Tool::Slot { middle, a: None, b: None, length: None, radius: None };
            if let Some(len) = length {
                // The center line: the one whose middle is the slot's.
                let m = if middle { a } else { (a + b) / 2.0 };
                self.drive("distance", len, |e| match e {
                    SketchEntity::Line { a, b } => -((*a + *b) / 2.0).distance(m),
                    _ => f64::NEG_INFINITY,
                });
            }
            if typed_radius {
                self.drive("radius", r, |e| if matches!(e, SketchEntity::Arc { .. }) { 0.0 } else { f64::NEG_INFINITY });
            }
            // Nothing stays picked: five curves' sizes at once would hide the slot.
            self.session.selection.clear();
            self.just_drawn.clear();
        }
    }

    pub(in crate::workspace) fn add_circle(&mut self, c: DVec2, r: f64) {
        if let Some(v) = self.run("circle", json!({ "center": [c.x, c.y], "radius": r })) {
            self.select_new_entity(&v);
            self.tool = Tool::Circle { center: None };
        }
    }

    pub(in crate::workspace) fn add_polygon(&mut self, c: DVec2, r: f64, angle: f64) {
        if let Some(v) =
            self.run("polygon", json!({ "center": [c.x, c.y], "radius": r, "sides": self.polygon_sides(), "angle": angle.to_degrees() }))
        {
            self.select_new_entity(&v);
            self.tool = Tool::Polygon { center: None };
        }
    }

    /// Writes the placed text into the sketch, one text element per line, and leaves the tool.
    pub(in crate::workspace) fn place_text(&mut self, at: DVec2, text: &str, size: f64, align: u8, angle: f64) {
        let font = self.text_font.clone();
        for (origin, line) in text_lines(text, size, align, at, angle, font.as_deref()) {
            let _ = self
                .run("text", json!({ "at": [origin.x, origin.y], "text": line, "size": size, "angle": angle.to_degrees(), "font": font }));
        }
        self.tool = Tool::Idle;
    }

    pub(in crate::workspace) fn add_arc(&mut self, a: DVec2, mid: DVec2, b: DVec2) {
        if let Some(v) =
            self.run("arc", json!({ "a": [a.x, a.y], "mid": [mid.x, mid.y], "b": [b.x, b.y], "hold": self.settings.auto_constrain, "far": self.snap_opts.distant_edges }))
        {
            self.select_new_entity(&v);
            self.tool = Tool::Arc { a: None, b: None };
        }
    }

    /// An ellipse from its center, the end of its first axis and the other half-axis.
    pub(in crate::workspace) fn add_ellipse(&mut self, c: DVec2, major: DVec2, ry: f64) {
        let rx = c.distance(major);
        if rx < 1e-6 || ry < 1e-6 {
            return;
        }
        let angle = (major - c).to_angle().to_degrees();
        if let Some(v) = self.run("ellipse", json!({ "center": [c.x, c.y], "rx": rx, "ry": ry, "angle": angle })) {
            self.select_new_entity(&v);
            self.tool = Tool::Ellipse { center: None, major: None };
        }
    }

    pub(in crate::workspace) fn finish_spline(&mut self, points: Vec<DVec2>, control: bool) {
        if points.len() >= 2 {
            let pts: Vec<[f64; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
            let params = if control { json!({ "points": pts, "control": true }) } else { json!({ "points": pts }) };
            if let Some(v) = self.run("spline", params) {
                self.select_new_entity(&v);
            }
        }
        self.tool = Tool::Spline { points: Vec::new(), control };
    }

    /// A typed value stays as a driving dimension on what was just drawn (26.200, s11-037/056): `kind` is
    /// "distance" (a line's length) or "radius"; `pick` chooses among the new elements.
    pub(in crate::workspace) fn drive(&mut self, kind: &str, value: f64, pick: impl Fn(&SketchEntity) -> f64) {
        let Some(sk) = self.session.active_sketch() else { return };
        // What was just drawn (nothing stays picked after drawing), else what's picked.
        let picks = if self.session.selection.is_empty() { &self.just_drawn } else { &self.session.selection };
        let best = picks
            .iter()
            .filter_map(|p| match *p {
                Pick::SketchEntity { sketch, entity } if sketch == sk.id => sk.entities.get(entity as usize).map(|e| (entity, pick(e))),
                _ => None,
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((entity, score)) = best
            && score > f64::NEG_INFINITY
        {
            let (keep, drawn) = (self.session.selection.clone(), self.just_drawn.clone());
            // One undo takes the shape and its typed sizes together.
            let depth = self.session.undo_depth();
            if self.run("constrain", json!({ "kind": kind, "value": value, "entities": [entity] })).is_some()
                && self.session.undo_depth() > depth
            {
                self.session.join_last_step();
            }
            self.session.selection = keep;
            self.just_drawn = drawn;
        }
    }

    /// Typed rectangle sizes stay as dimensions: the width on its most sideways side, the height on its most
    /// upright one.
    pub(in crate::workspace) fn drive_rect(&mut self, width: Option<f64>, height: Option<f64>) {
        let along = |e: &SketchEntity, x: bool| match *e {
            // Ties go to the top side for the width and the right side for the height, as shown.
            SketchEntity::Line { a, b } => {
                let d = (b - a).normalize_or_zero();
                let m = (a + b) / 2.0;
                if x { d.x.abs() + m.y * 1e-6 } else { d.y.abs() + m.x * 1e-6 }
            }
            _ => f64::NEG_INFINITY,
        };
        if let Some(w) = width.filter(|w| *w > 1e-9) {
            self.drive("distance", w, |e| along(e, true));
        }
        if let Some(h) = height.map(f64::abs).filter(|h| *h > 1e-9) {
            self.drive("distance", h, |e| along(e, false));
        }
    }

    pub(in crate::workspace) fn add_line(&mut self, a: DVec2, b: DVec2) -> bool {
        match self.run(
            "line",
            json!({ "a": [a.x, a.y], "b": [b.x, b.y], "hold": self.settings.auto_constrain, "far": self.snap_opts.distant_edges }),
        ) {
            Some(v) => {
                self.select_new_entity(&v);
                true
            }
            None => false,
        }
    }
}
