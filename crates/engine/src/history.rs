//! The parametric history. Every command that changes the document is logged with its parameters and the
//! selection and active sketch it saw. Edits to one sketch group into a "Sketch 01" step, features get their own
//! numbered step ("Extrude 01", 26.200), and changing a step's parameters rebuilds the model by replaying every step
//! from an empty document.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

use serde_json::{Map, Value};
use shapecraft_doc::{Body, HistoryStep, ItemId, LogEntry, Pick};

use crate::{EngineError, Result, Session};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Length,
    Angle,
    Count,
    Factor,
}

/// An editable parameter of a feature.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    /// What the command uses when the parameter is left out.
    pub default: f64,
}

/// A command that makes a feature step, its step name and its editable parameters.
#[derive(Clone, Copy, Debug)]
pub struct Feature {
    pub command: &'static str,
    pub name: &'static str,
    pub fields: &'static [Field],
}

const fn f(key: &'static str, label: &'static str, kind: FieldKind, default: f64) -> Field {
    Field { key, label, kind, default }
}

use FieldKind::{Angle, Count, Factor, Length};

pub const FEATURES: &[Feature] = &[
    Feature {
        command: "extrude",
        name: "Extrude",
        fields: &[f("distance", "Distance", Length, 0.0), f("draft", "Draft Angle", Angle, 0.0)],
    },
    Feature { command: "revolve", name: "Revolve", fields: &[f("angle", "Angle", Angle, 360.0), f("height", "Height", Length, 0.0)] },
    Feature { command: "loft", name: "Loft", fields: &[] },
    Feature { command: "sweep", name: "Sweep", fields: &[f("scale", "Scale", Factor, 1.0), f("twist", "Twist", Angle, 0.0)] },
    Feature { command: "fill", name: "Fill (Beta)", fields: &[] },
    Feature { command: "fillet", name: "Fillet", fields: &[f("radius", "Radius", Length, 1.0)] },
    Feature { command: "chamfer", name: "Chamfer", fields: &[f("distance", "Distance", Length, 1.0)] },
    Feature { command: "shell", name: "Shell", fields: &[f("thickness", "Thickness", Length, 1.0)] },
    Feature { command: "union", name: "Union", fields: &[] },
    Feature { command: "subtract", name: "Subtract", fields: &[] },
    Feature { command: "intersect", name: "Intersect", fields: &[] },
    Feature { command: "offset_face", name: "Offset Face", fields: &[f("distance", "Distance", Length, 0.0)] },
    Feature { command: "replace_face", name: "Replace Face", fields: &[] },
    Feature { command: "project_edge", name: "Project as Edge", fields: &[] },
    Feature { command: "scale", name: "Scale", fields: &[f("factor", "Factor", Factor, 1.0)] },
    Feature { command: "translate", name: "Movement/Rotation", fields: &[] },
    Feature { command: "rotate", name: "Rotate", fields: &[f("angle", "Angle", Angle, 0.0)] },
    Feature { command: "move_faces", name: "Movement/Rotation", fields: &[] },
    Feature { command: "mirror", name: "Mirror", fields: &[] },
    Feature { command: "unlinked_copy", name: "Unlinked Copy", fields: &[] },
    Feature { command: "align", name: "Align", fields: &[] },
    Feature {
        command: "pattern",
        name: "Pattern - Linear",
        fields: &[f("count", "Count", Count, 2.0), f("spacing", "Spacing", Length, 10.0)],
    },
    Feature {
        command: "pattern_circular",
        name: "Pattern - Circular",
        fields: &[f("count", "Count", Count, 2.0), f("angle", "Angle", Angle, 360.0)],
    },
    Feature { command: "split_body", name: "Split Body", fields: &[] },
    Feature {
        command: "wrap_emboss",
        name: "Wrap & Emboss",
        fields: &[f("depth", "Emboss", Length, 1.0), f("rotation", "Rotation", Angle, 0.0)],
    },
    Feature {
        command: "thread",
        name: "Thread",
        fields: &[f("length", "Length", Length, 0.0), f("clearance", "Print Clearance", Length, 0.0)],
    },
    Feature { command: "offset_plane", name: "Plane - Offset", fields: &[f("distance", "Distance", Length, 0.0)] },
    Feature { command: "midplane", name: "Plane - Midplane", fields: &[] },
    Feature { command: "plane_3points", name: "Plane - 3 Points", fields: &[] },
    Feature { command: "plane_through_edge", name: "Plane - Through Edge", fields: &[f("angle", "Angle", Angle, 0.0)] },
    Feature { command: "plane_on_curve", name: "Plane - On Curve at Point", fields: &[] },
    Feature { command: "plane_perp_edge", name: "Plane - Perp. to Edge", fields: &[] },
    Feature { command: "plane_parallel_face", name: "Plane - Parallel to Face", fields: &[] },
    Feature { command: "axis_perp_face", name: "Axis - Perp. to Face", fields: &[] },
    Feature { command: "axis_along_edge", name: "Axis - Along Edge", fields: &[] },
    Feature { command: "axis_cylinder", name: "Axis - Cylinder/Cone", fields: &[] },
    Feature { command: "axis_2points", name: "Axis - 2 Points", fields: &[] },
    Feature { command: "axis_2planes", name: "Axis - 2 Planes", fields: &[] },
    Feature { command: "print_teardrop", name: "Teardrop Hole", fields: &[] },
    Feature { command: "print_base_chamfer", name: "Base Chamfer", fields: &[f("distance", "Distance", Length, 0.4)] },
    Feature { command: "print_fit_test", name: "Fit Test", fields: &[] },
    Feature { command: "import_file", name: "Import", fields: &[] },
    Feature { command: "import_project", name: "Import Project", fields: &[] },
];

/// Which steps that fail after a rebuild refuse it (nothing changes) instead of being marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Strict {
    No,
    All,
    /// Only the step at this index (the one being edited).
    Step(usize),
}

/// The kind of the marker step a breakpoint is while it holds back the steps after it.
pub const BREAKPOINT: &str = "breakpoint";

/// Commands that change the document but never go into the history: they edit the history itself, or change
/// Visualization (decals and the environment ride along when the history is rebuilt).
pub(crate) const UNLOGGED: &[&str] = &[
    "edit_step",
    "edit_sketch_step",
    "delete_step",
    "suppress_step",
    "rename_step",
    "group_steps",
    "ungroup_steps",
    "move_step",
    "rename_group",
    "delete_group",
    "set_breakpoint",
    "set_variable",
    "delete_variable",
    "merge_steps",
    "import_decal",
    "rename_decal_image",
    "delete_decal_image",
    "place_decal",
    "update_decal",
    "delete_decal",
    "visual_settings",
    "print_pose",
    "print_orient_all",
    "print_plate",
    "print_join",
    "import_environment",
    "rename_environment",
    "delete_environment",
];

/// Commands that change the document without being modeling steps.
const QUIET: &[&str] = &[
    "print_snap_colors",
    "rename",
    "rename_project",
    "show_hide",
    "show_all",
    "set_appearance",
    "set_face_color",
    "set_units",
    "save_view",
    "create_drawing",
    "update_drawing",
    "delete_drawing",
    "annotate",
    "delete_annotation",
    "update_annotation",
    "add_drawing_view",
    "update_drawing_view",
    "delete_drawing_view",
    "new_folder",
    "move_to_folder",
    "place_item",
];

pub fn feature(command: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|f| f.command == command)
}

/// The most mesh indices a body may have for what a step took from it to be worked out while History is hovered.
const MAX_SUBTRACTED: usize = 600_000;

/// What a Mirror step made, and what it moved, where that was before ([`Session::step_mirrored`]).
#[derive(Clone, Debug, Default)]
pub struct Mirrored {
    pub made: Vec<std::sync::Arc<shapecraft_kernel::Mesh>>,
    /// Empty when the step made a copy; leaves out mirrored faces that can be moved but not copied.
    pub was: Vec<std::sync::Arc<shapecraft_kernel::Mesh>>,
}

/// Whether a `rotate` call comes from the Rotate Around Axis tool (it sends `"tool": "axis"`; the command ignores it).
pub fn by_axis_tool(params: &Value) -> bool {
    params.get("tool").and_then(Value::as_str) == Some("axis")
}

/// A feature step's current value for a field.
pub fn value(step: &HistoryStep, field: &Field, vars: &[shapecraft_doc::Variable]) -> f64 {
    match step.entries.first().and_then(|e| e.params.get(field.key)) {
        Some(Value::String(expr)) => shapecraft_doc::expr::eval(expr, vars).unwrap_or(field.default),
        other => other.and_then(Value::as_f64).unwrap_or(field.default),
    }
}

/// The expression a field was given ("depth / 2"), if it wasn't a plain number.
pub fn expression<'a>(step: &'a HistoryStep, field: &Field) -> Option<&'a str> {
    step.entries.first().and_then(|e| e.params.get(field.key)).and_then(Value::as_str)
}

/// How many faces or regions a feature step's profile is ("1 face"), when it has one.
pub fn profile_count(step: &HistoryStep) -> Option<usize> {
    let e = step.entries.first()?;
    if !matches!(step.kind.as_str(), "extrude" | "revolve") {
        return None;
    }
    if let Some(list) = e.params.get("regions").and_then(Value::as_array) {
        return Some(list.len());
    }
    if e.params.get("region").is_some() || e.params.get("face").is_some() {
        return Some(1);
    }
    Some(e.selection.iter().filter(|p| matches!(p, Pick::Region { .. } | Pick::Face { .. })).count())
}

/// Whether a Move, Rotate, Scale, Mirror or Pattern call can work on picked sketch curves: it names no bodies, faces or
/// edges itself.
fn takes_picked_curves(params: &Value) -> bool {
    let p = crate::Params::new(params);
    !["items", "faces", "edges"].iter().any(|key| p.has(key))
}

impl Session {
    /// Logs a command that changed the document, as its own step or as part of the sketch step it edits.
    pub(crate) fn record(
        &mut self,
        id: &str,
        label: &str,
        params: &Value,
        selection: Vec<Pick>,
        active_sketch: Option<ItemId>,
        refs: Vec<shapecraft_doc::TopoRef>,
    ) {
        let mut logged = params.clone();
        // A sketch on a face keeps the plane it got (#112): if an edit upstream takes the face away, the sketch stays
        // where it was instead of failing (and then refusing to open), as observed.
        if id == "sketch"
            && params.get("body").is_some()
            && params.get("at").is_none()
            && let Some(sk) = self.active_sketch.and_then(|k| self.doc.sketch(k))
            && let Some(obj) = logged.as_object_mut()
        {
            let v = |d: glam::DVec3| [d.x, d.y, d.z];
            obj.insert("at".into(), serde_json::json!({"origin": v(sk.plane.origin), "x": v(sk.plane.x), "y": v(sk.plane.y)}));
        }
        // How see-through a picture is isn't a step; its size is.
        let only_opacity = id == "image_settings" && params.get("width").is_none();
        let entry = LogEntry { command: id.to_string(), params: logged, selection, active_sketch, refs };
        let quiet = QUIET.contains(&id) || only_opacity;
        let feat = feature(id);
        let open = self.active_sketch.or(active_sketch);
        // Move, Rotate, Scale, Mirror and the Patterns on curves inside a sketch are edits of that sketch: no step of
        // their own.
        let sketch_edit = matches!(id, "translate" | "rotate" | "scale" | "mirror" | "pattern" | "pattern_circular")
            && open.is_some()
            && takes_picked_curves(params)
            && !entry.selection.is_empty()
            && entry.selection.iter().all(in_a_sketch);
        let sketch = if (feat.is_none() || sketch_edit) && !quiet { open } else { None };
        if let Some(sk) = sketch {
            // Only the latest step grows: replaying in a different order could hand out different ids.
            let next = self.doc.next_id();
            let names = self.doc.name_counters();
            if let Some(last) = self.doc.history.last_mut()
                && last.sketch == Some(sk)
            {
                last.entries.push(entry);
                last.ids = next;
                last.counters = Some(names);
                return;
            }
            let name = self.doc.sketch(sk).map_or_else(|| label.to_string(), |s| s.name.clone());
            let ids = self.doc.next_id();
            self.doc.history.push(HistoryStep {
                label: name,
                kind: "sketch".into(),
                sketch: Some(sk),
                entries: vec![entry],
                ids,
                counters: Some(self.doc.name_counters()),
                ..Default::default()
            });
            return;
        }
        // A copy that isn't linked keeps its own geometry: its own kind of step (26.200's "Unlinked Copy").
        let (id, feat) = if params.get("frozen").is_some() { ("unlinked_copy", feature("unlinked_copy")) } else { (id, feat) };
        // Primitives are named for their shape ("Box 01", "Sphere 01").
        let shape_name = (id == "primitive").then(|| match params.get("kind").and_then(Value::as_str) {
            Some("sphere") => "Sphere",
            Some("cone") => "Cone",
            Some("cylinder") => "Cylinder",
            _ => "Box",
        });
        // A turn made with the Rotate Around Axis tool is named and counted apart from other turns.
        let axis_turn = id == "rotate" && by_axis_tool(params);
        let base = shape_name.unwrap_or_else(|| feat.map_or(label, |f| f.name));
        let name = if axis_turn { "Rotate Around Axis" } else { base };
        let n = self
            .doc
            .history
            .iter()
            .filter(|h| {
                !h.quiet
                    && (id != "rotate" || h.kind != "rotate" || h.entries.first().is_some_and(|e| by_axis_tool(&e.params)) == axis_turn)
                    && match shape_name {
                        Some(sn) => h.kind == id && h.label.starts_with(sn),
                        None => feature(&h.kind).map_or(h.kind == id, |f| f.name == base),
                    }
            })
            .count()
            + 1;
        // Imports are named after the file, as Shapr3D names them (Import "box.step").
        let file = (id == "import_file")
            .then(|| params.get("path").and_then(Value::as_str))
            .flatten()
            .and_then(|p| std::path::Path::new(p).file_name())
            .map(|f| f.to_string_lossy().into_owned());
        let label = match file {
            Some(f) => format!("Import \"{f}\""),
            None if quiet => label.to_string(),
            None => format!("{name} {n:02}"),
        };
        let ids = self.doc.next_id();
        let shapr_steps = if id == "import_file" { std::mem::take(&mut self.shapr_steps) } else { Vec::new() };
        self.doc.history.push(HistoryStep {
            label,
            kind: id.to_string(),
            quiet,
            entries: vec![entry],
            ids,
            shapr_steps,
            counters: Some(self.doc.name_counters()),
            ..Default::default()
        });
    }

    /// Every step: the ones that ran, then the ones held back (by a breakpoint, or while a sketch is edited in the
    /// past). Step indices of the history commands count in this list.
    pub fn all_steps(&self) -> Vec<HistoryStep> {
        self.doc.history.iter().chain(&self.doc.future).cloned().collect()
    }

    /// A breakpoint holds back the steps after it (it's then the first of `future`).
    pub fn at_breakpoint(&self) -> bool {
        self.doc.future.first().is_some_and(|h| h.kind == BREAKPOINT)
    }

    /// A sketch is being edited in the past: the steps after it wait until it's left.
    pub fn editing_past(&self) -> bool {
        !self.doc.future.is_empty() && !self.at_breakpoint()
    }

    fn check_not_editing_past(&self) -> Result<()> {
        if self.editing_past() {
            return Err(EngineError::NotAvailable("finish editing the sketch first".into()));
        }
        Ok(())
    }

    /// Rebuilds the model from all the steps; a breakpoint among them holds back the ones after it. Steps that fail
    /// are skipped and marked. `strict` says which newly failing steps refuse the result instead.
    pub(crate) fn rebuild(&mut self, mut all: Vec<HistoryStep>, strict: Strict) -> Result<()> {
        let old = self.all_steps();
        let held = match all.iter().position(|h| h.kind == BREAKPOINT) {
            Some(i) => all.split_off(i),
            None => Vec::new(),
        };
        self.replay(all)?;
        self.doc.future = held;
        let newly_broken =
            |h: &&HistoryStep| h.error.is_some() && old.iter().find(|o| o.label == h.label).is_none_or(|o| o.error.is_none());
        let broken = match strict {
            Strict::No => None,
            Strict::All => self.doc.history.iter().find(newly_broken),
            Strict::Step(i) => self.doc.history.get(i).filter(newly_broken),
        };
        if let Some(broken) = broken {
            return Err(EngineError::BadParams(format!("{} fails: {}", broken.label, broken.error.clone().unwrap_or_default())));
        }
        Ok(())
    }

    fn step_at(&self, index: usize) -> Result<HistoryStep> {
        self.all_steps().get(index).cloned().ok_or_else(|| EngineError::BadParams(format!("no step {index}")))
    }

    /// Suppresses a step (or brings it back): the model is rebuilt without it, and steps that needed it fail.
    pub(crate) fn suppress_step(&mut self, index: usize, on: Option<bool>) -> Result<bool> {
        self.check_not_editing_past()?;
        let mut all = self.all_steps();
        let step = all.get_mut(index).ok_or_else(|| EngineError::BadParams(format!("no step {index}")))?;
        if step.kind == BREAKPOINT || step.entries.is_empty() {
            return Err(EngineError::NotAvailable(format!("{} can't be suppressed", step.label)));
        }
        step.suppressed = on.unwrap_or(!step.suppressed);
        let now = step.suppressed;
        self.rebuild(all, Strict::No)?;
        Ok(now)
    }

    pub(crate) fn rename_step(&mut self, index: usize, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 200 {
            return Err(EngineError::BadParams("a step's name needs 1 to 200 characters".into()));
        }
        let step = self.step_at(index)?;
        if step.kind == BREAKPOINT {
            return Err(EngineError::NotAvailable("the breakpoint has no name".into()));
        }
        let past = self.doc.history.len();
        let target = if index < past { &mut self.doc.history[index] } else { &mut self.doc.future[index - past] };
        target.label = name.to_string();
        Ok(())
    }

    /// Groups steps (History ▸ New Group with Selection): they're listed under a new group named "Group NN". A step
    /// already in a group moves to the new one. Returns the group's id.
    pub(crate) fn group_steps(&mut self, indices: &[usize]) -> Result<u32> {
        let all = self.all_steps();
        let picked: Vec<usize> = indices.iter().copied().filter(|i| all.get(*i).is_some_and(|h| h.kind != BREAKPOINT)).collect();
        if picked.is_empty() {
            return Err(EngineError::NotAvailable("pick History steps to group".into()));
        }
        let id = all.iter().filter_map(|h| h.group.as_ref().map(|g| g.id)).max().unwrap_or(0) + 1;
        let group = shapecraft_doc::StepGroup { id, name: format!("Group {id:02}") };
        self.each_step(|i, h| {
            if picked.contains(&i) {
                h.group = Some(group.clone());
            }
        });
        Ok(id)
    }

    /// Moves a step (dragged in History): it goes in before the step now at `before` (past the last one: to the end),
    /// in `group` or out of any. Every step keeps the item ids it had, so the steps after it still find what they
    /// use; a step that now runs before what it needs fails and is marked, as any failing step is. Returns the
    /// step's new index.
    pub(crate) fn move_step(&mut self, from: usize, before: usize, group: Option<u32>) -> Result<usize> {
        self.check_not_editing_past()?;
        let mut all = self.all_steps();
        let step = all.get(from).ok_or_else(|| EngineError::BadParams(format!("no step {from}")))?;
        if step.kind == BREAKPOINT {
            return Err(EngineError::NotAvailable("drag the breakpoint by its bar".into()));
        }
        let group = match group {
            Some(id) => Some(
                all.iter()
                    .find_map(|h| h.group.clone().filter(|g| g.id == id))
                    .ok_or_else(|| EngineError::BadParams(format!("no group {id}")))?,
            ),
            None => None,
        };
        // Pin every step to the ids it had in the order they ran.
        let start = Session::new(self.kernel.clone(), "").doc;
        let (mut next, mut names) = (start.next_id(), Some(start.name_counters()));
        for h in &mut all {
            if h.first_id == 0 {
                h.first_id = next;
            }
            if h.first_counters.is_none() {
                h.first_counters = names;
            }
            next = next.max(h.ids).max(h.first_id);
            names = h.counters.or(names);
        }
        let mut step = all.remove(from);
        step.group = group;
        let at = if before > from { before - 1 } else { before }.min(all.len());
        all.insert(at, step);
        self.rebuild(all, Strict::No)?;
        Ok(at)
    }

    /// Takes the group away; its steps stay where they are.
    pub(crate) fn ungroup_steps(&mut self, id: u32) -> Result<()> {
        self.group_members(id)?;
        self.each_step(|_, h| {
            if h.group.as_ref().is_some_and(|g| g.id == id) {
                h.group = None;
            }
        });
        Ok(())
    }

    pub(crate) fn rename_group(&mut self, id: u32, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 200 {
            return Err(EngineError::BadParams("a group's name needs 1 to 200 characters".into()));
        }
        self.group_members(id)?;
        self.each_step(|_, h| {
            if let Some(g) = h.group.as_mut().filter(|g| g.id == id) {
                g.name = name.to_string();
            }
        });
        Ok(())
    }

    /// Deletes a group with its steps and rebuilds the model without them.
    pub(crate) fn delete_group(&mut self, id: u32) -> Result<()> {
        self.check_not_editing_past()?;
        self.group_members(id)?;
        let steps: Vec<HistoryStep> = self.all_steps().into_iter().filter(|h| !h.group.as_ref().is_some_and(|g| g.id == id)).collect();
        self.rebuild(steps, Strict::No)?;
        self.selection.clear();
        Ok(())
    }

    /// The indices of a group's steps (an error if it has none).
    fn group_members(&self, id: u32) -> Result<Vec<usize>> {
        let members: Vec<usize> =
            self.all_steps().iter().enumerate().filter(|(_, h)| h.group.as_ref().is_some_and(|g| g.id == id)).map(|(i, _)| i).collect();
        if members.is_empty() {
            return Err(EngineError::BadParams(format!("no group {id}")));
        }
        Ok(members)
    }

    /// Runs `f` on every step, past and held (numbered as in [`Session::all_steps`]).
    fn each_step(&mut self, mut f: impl FnMut(usize, &mut HistoryStep)) {
        let past = self.doc.history.len();
        for (i, h) in self.doc.history.iter_mut().enumerate() {
            f(i, h);
        }
        for (i, h) in self.doc.future.iter_mut().enumerate() {
            f(past + i, h);
        }
    }

    /// Puts the breakpoint before the step at `before` (counting steps without the breakpoint): the model rolls
    /// back to it and new steps go in there. `None`, or a place past the last step, removes it.
    pub(crate) fn set_breakpoint(&mut self, before: Option<usize>) -> Result<()> {
        self.check_not_editing_past()?;
        let mut all: Vec<HistoryStep> = self.all_steps().into_iter().filter(|h| h.kind != BREAKPOINT).collect();
        if let Some(n) = before.filter(|n| *n < all.len()) {
            all.insert(n, HistoryStep { label: "Breakpoint".into(), kind: BREAKPOINT.into(), ..Default::default() });
        }
        self.rebuild(all, Strict::No)
    }

    /// Changes a step's parameters and rebuilds the model from its history. Nothing changes when the step itself
    /// fails; steps after it that no longer work are marked, as the reference marks them, and can be fixed or undone.
    pub(crate) fn edit_step(&mut self, index: usize, changes: &Map<String, Value>) -> Result<()> {
        self.check_not_editing_past()?;
        let mut steps = self.all_steps();
        let step = steps.get_mut(index).ok_or_else(|| EngineError::BadParams(format!("no step {index}")))?;
        // An Extrude left without a profile stays, marked as failing, until one is picked again.
        let emptied = step.kind == "extrude" && changes.get("regions").and_then(Value::as_array).is_some_and(Vec::is_empty);
        let entry = step
            .entries
            .first_mut()
            .ok_or_else(|| EngineError::NotAvailable(format!("{} can't be edited (it was made by an older version)", step.label)))?;
        let Value::Object(params) = &mut entry.params else {
            return Err(EngineError::BadParams(format!("{} has no parameters", step.label)));
        };
        let was = Value::Object(params.clone());
        // An extrude given its first further profile makes a body of each, as a new one does.
        let several = |p: &Map<String, Value>| p.get("regions").and_then(Value::as_array).is_some_and(|r| r.len() > 1);
        if entry.command == "extrude" && several(changes) && !several(params) {
            params.insert("separate".into(), Value::Bool(true));
        }
        // A null takes the parameter out (back to the command's default).
        for (k, v) in changes {
            if v.is_null() {
                params.remove(k);
            } else {
                params.insert(k.clone(), v.clone());
            }
        }
        if crate::refs::named(&was, &entry.selection) != crate::refs::named(&entry.params, &entry.selection) {
            // The new numbers are those of the model just before the step, wherever a breakpoint stands.
            let mut before = self.fork_empty();
            before.replay(steps[..index].iter().filter(|h| h.kind != BREAKPOINT).cloned().collect())?;
            if let Some(entry) = steps[index].entries.first_mut() {
                crate::refs::follow_edit(&before, entry);
            }
            // (Kept, so the rebuild doesn't make them again.)
            self.replayed = before.replayed;
        }
        self.rebuild(steps, if emptied { Strict::No } else { Strict::Step(index) })
    }

    /// Sets a variable (adding it if new, renaming it when `rename` is given) and rebuilds the model, since steps
    /// may use it. Nothing changes when the value can't be worked out or a step can't be rebuilt with it.
    pub(crate) fn set_variable(&mut self, name: &str, expr: &str, rename: Option<&str>) -> Result<()> {
        let new_name = rename.unwrap_or(name);
        if !shapecraft_doc::expr::valid_name(new_name) {
            return Err(EngineError::BadParams(format!("'{new_name}' can't be a variable name: use letters, digits and _")));
        }
        let mut vars = self.doc.variables.clone();
        if new_name != name && vars.iter().any(|v| v.name == new_name) {
            return Err(EngineError::BadParams(format!("there's already a variable '{new_name}'")));
        }
        match vars.iter_mut().find(|v| v.name == name) {
            Some(v) => {
                v.name = new_name.to_string();
                v.expr = expr.to_string();
            }
            None => vars.push(shapecraft_doc::Variable { name: new_name.to_string(), expr: expr.to_string(), kind: Default::default() }),
        }
        for v in &vars {
            shapecraft_doc::expr::eval(&v.expr, &vars).map_err(|e| EngineError::BadParams(format!("{}: {e}", v.name)))?;
        }
        self.apply_variables(vars)
    }

    pub(crate) fn delete_variable(&mut self, name: &str) -> Result<()> {
        let mut vars = self.doc.variables.clone();
        let before = vars.len();
        vars.retain(|v| v.name != name);
        if vars.len() == before {
            return Err(EngineError::BadParams(format!("there's no variable '{name}'")));
        }
        for v in &vars {
            shapecraft_doc::expr::eval(&v.expr, &vars).map_err(|e| EngineError::BadParams(format!("{} uses it: {e}", v.name)))?;
        }
        self.apply_variables(vars)
    }

    /// Takes new variables, rebuilding the model when any step used an expression.
    fn apply_variables(&mut self, vars: Vec<shapecraft_doc::Variable>) -> Result<()> {
        let old = std::mem::replace(&mut self.doc.variables, vars);
        let uses = self.doc.history.iter().flat_map(|h| &h.entries).any(|e| has_text(&e.params));
        if uses
            && !self.editing_past()
            && self.doc.history.iter().all(|h| !h.entries.is_empty())
            && let Err(e) = self.rebuild(self.all_steps(), Strict::All)
        {
            self.doc.variables = old;
            return Err(e);
        }
        Ok(())
    }

    /// Removes a step and rebuilds the model without it; later steps that needed it are marked as failing.
    pub(crate) fn delete_step(&mut self, index: usize) -> Result<()> {
        self.check_not_editing_past()?;
        let mut steps = self.all_steps();
        if index >= steps.len() {
            return Err(EngineError::BadParams(format!("no step {index}")));
        }
        steps.remove(index);
        self.rebuild(steps, Strict::No)?;
        self.selection.clear();
        Ok(())
    }

    /// Edits a sketch step in the past: the model goes back to just after that step and the sketch opens; the
    /// steps after it come back when the sketch is left. Refused, with nothing changed, when that step or one before it
    /// no longer works.
    pub(crate) fn edit_sketch_step(&mut self, index: usize) -> Result<ItemId> {
        if self.editing_past() {
            return Err(EngineError::NotAvailable("finish editing the other sketch first".into()));
        }
        let steps = self.doc.history.clone();
        let step = steps.get(index).ok_or_else(|| {
            if index < self.all_steps().len() {
                EngineError::NotAvailable("that step is after the breakpoint".into())
            } else {
                EngineError::BadParams(format!("no step {index}"))
            }
        })?;
        let sketch = step
            .sketch
            .filter(|_| step.kind == "sketch")
            .ok_or_else(|| EngineError::BadParams(format!("{} isn't a sketch", step.label)))?;
        if step.suppressed || step.error.is_some() {
            return Err(EngineError::NotAvailable(format!("{} isn't in the model (it's suppressed or failed)", step.label)));
        }
        if index + 1 < steps.len() {
            let mut held = steps[index + 1..].to_vec();
            held.append(&mut self.doc.future);
            // The models kept after the later steps stay kept: leaving the sketch unchanged finds them again.
            let kept = std::sync::Arc::clone(&self.replayed);
            // Names aren't modeling steps: a rename made after the sketch still holds while it's open (#110).
            let names = self.doc.item_names();
            self.replay(steps[..=index].to_vec())?;
            let broken = steps
                .iter()
                .zip(&self.doc.history)
                .find_map(|(was, now)| now.error.as_ref().filter(|_| was.error.is_none()).map(|why| (&now.label, why)));
            if let Some((label, why)) = broken {
                let refused = EngineError::NotAvailable(format!("{label} can't be rebuilt: {why}"));
                self.replayed = kept;
                return Err(refused);
            }
            // (A project just opened has none: then the ones just made stay.)
            if self.replayed.len() <= kept.len() {
                self.replayed = kept;
            }
            self.doc.future = held;
            for (id, name) in names {
                self.doc.set_item_name(id, &name);
            }
        }
        if let Some(sk) = self.doc.sketch_mut(sketch) {
            sk.visible = true;
        }
        self.active_sketch = Some(sketch);
        self.selection.clear();
        self.present_slow = false;
        self.show_present();
        Ok(sketch)
    }

    /// While a sketch is edited in the past, the bodies shown (and picked, and snapped to) are the model as it
    /// stands with every step, not as it was at the sketch (#108: a mesh moved after the sketch jumped back while the
    /// sketch was open). The History still ends at the sketch, so the edits go into its step; the bodies follow each
    /// change, as observed (later moves stay applied while an older sketch is open). A project
    /// whose later steps take long to replay keeps the last bodies shown until the sketch is left.
    pub(crate) fn show_present(&mut self) {
        if !self.editing_past() || self.replaying || self.present_slow {
            return;
        }
        let started = std::time::Instant::now();
        // The replay's cache isn't kept: some steps read the document as it stands (a sketch on a face takes its
        // plane from its sketch, #112), which here is the model at the sketch, so what they made can differ from a
        // real rebuild's.
        let kept = (self.doc.clone(), self.active_sketch, self.selection.clone(), std::sync::Arc::clone(&self.replayed));
        // The open sketch's step isn't run again: the document holds what it made, so only the later steps run.
        if let Some(with_sketch) = self.kept_with_open_sketch() {
            self.replayed = std::sync::Arc::new(with_sketch);
        }
        let made = self.rebuild(self.all_steps(), Strict::No);
        let present = std::mem::take(&mut self.doc.bodies);
        (self.doc, self.active_sketch, self.selection, self.replayed) = kept;
        // (The id counter stays the sketch's: the later steps hand out their own ids again when they're replayed.)
        if made.is_ok() {
            self.doc.bodies = present;
        }
        self.present_slow = started.elapsed() > std::time::Duration::from_millis(1500);
    }

    /// The models kept after the steps before the open sketch's, and one more for its own step: the document as it
    /// stands, with the bodies as they are at the sketch. `None` when the models before it aren't kept, or
    /// when the step did more than change its sketch.
    fn kept_with_open_sketch(&self) -> Option<Vec<Replayed>> {
        let n = self.doc.history.len();
        // (A body hidden or moved with the sketch open is a step of its own after the sketch's.)
        let step = self.doc.history.last().filter(|h| h.kind == "sketch" && h.sketch == self.active_sketch)?;
        // `doc.bodies` are the ones after every step. While the step only changed its sketch, the bodies at it are
        // the ones before it; a body deleted or a primitive added with the sketch open is in its step too.
        if !step.entries.iter().all(only_sketches) {
            return None;
        }
        let bodies = if n == 1 { Vec::new() } else { self.model_before(n - 1)?.bodies };
        let mut kept: Vec<Replayed> = self.replayed.iter().take(n - 1).cloned().collect();
        let key = step_key(kept.last().map_or_else(|| replay_root(&self.doc), |r| r.key), step);
        let mut doc = self.doc.clone();
        doc.bodies = bodies;
        doc.future.clear();
        kept.push(Replayed { key, doc, active_sketch: self.active_sketch, error: None, ids: step.ids });
        Some(kept)
    }

    /// Merge Modeling Steps, as observed (L17): the history becomes one "Merged Steps" step holding the model as it
    /// is; the sketches go unless kept (they no longer drive anything), and so do the variables unless kept.
    pub(crate) fn merge_steps(&mut self, keep_sketches: bool, keep_variables: bool) -> Result<()> {
        if !keep_sketches {
            self.doc.sketches.clear();
            self.active_sketch = None;
        }
        if !keep_variables {
            self.doc.variables.clear();
        }
        let snapshot = shapecraft_doc::project::snapshot(&self.doc, self.kernel.as_ref())
            .map_err(|e| EngineError::NotAvailable(format!("the model can't be merged: {e}")))?;
        let entry = LogEntry {
            command: "restore_merged".into(),
            params: serde_json::json!({ "snapshot": snapshot }),
            selection: Vec::new(),
            active_sketch: None,
            refs: Vec::new(),
        };
        self.doc.history =
            vec![HistoryStep { label: "Merged Steps".into(), kind: "merged".into(), entries: vec![entry], ..Default::default() }];
        self.doc.future.clear();
        Ok(())
    }

    /// Puts back the model a merged step holds, keeping the document's name and history.
    pub(crate) fn restore_merged(&mut self, snapshot: &Value) -> Result<()> {
        let mut doc = shapecraft_doc::project::from_snapshot(snapshot, self.kernel.as_ref())
            .map_err(|e| EngineError::BadParams(format!("the merged model can't be read: {e}")))?;
        doc.name = std::mem::take(&mut self.doc.name);
        doc.history = std::mem::take(&mut self.doc.history);
        doc.future = std::mem::take(&mut self.doc.future);
        doc.images = std::mem::take(&mut self.doc.images);
        carry_visual(&mut doc, &mut self.doc);
        self.doc = doc;
        Ok(())
    }

    /// Replays the steps that were set aside while a sketch was edited in the past.
    /// Makes the bodies again from the History, for a project whose bodies file couldn't be read (opened with
    /// `project::load_without_bodies`). Returns how many steps failed (they're marked, as on any rebuild).
    pub fn rebuild_bodies(&mut self) -> Result<usize> {
        if self.doc.history.is_empty() {
            return Err(EngineError::NotAvailable("there's no History to rebuild the bodies from".into()));
        }
        self.rebuild(self.all_steps(), Strict::No)?;
        self.refresh_regions();
        self.revision += 1;
        self.content_revision += 1;
        Ok(self.doc.history.iter().filter(|h| h.error.is_some()).count())
    }

    /// The sketch (and its step) whose curves a command changes while it isn't the open one: Trim and Extend on another
    /// sketch's curve, Move, Scale, Mirror and the Patterns on curves picked with the sketch closed.
    pub(crate) fn other_sketch(&self, id: &str, params: &Value) -> Option<(ItemId, usize)> {
        if self.replaying {
            return None;
        }
        let sketch = match id {
            "trim" | "extend" => params.get("sketch").and_then(Value::as_u64).map(ItemId)?,
            "translate" | "rotate" | "scale" | "mirror" | "pattern" | "pattern_circular" if takes_picked_curves(params) => {
                let mut of = self.selection.iter().map(|p| match *p {
                    Pick::SketchEntity { sketch, .. } | Pick::Region { sketch, .. } | Pick::Sketch { sketch } => Some(sketch),
                    _ => None,
                });
                let first = of.next()??;
                of.all(|s| s == Some(first)).then_some(first)?
            }
            _ => return None,
        };
        let open = |h: &HistoryStep| h.kind == "sketch" && h.sketch == Some(sketch) && !h.suppressed && h.error.is_none();
        let step = self.all_steps().iter().position(open)?;
        (self.active_sketch != Some(sketch)).then_some((sketch, step))
    }

    /// Runs such a command in that sketch's own step, as if the sketch had been opened for it, and puts back what was
    /// open: one undo step, and no step of its own in History (#176). `None` when it can't be part of that step (a later
    /// step made the curve, or the curves leave the sketch's plane): then it runs where History stands.
    pub(crate) fn execute_in_sketch(&mut self, sketch: ItemId, step: usize, id: &str, params: &Value) -> Option<Result<crate::Outcome>> {
        let curves = |s: &Self| s.doc.sketch(sketch).map(|k| (k.entities.clone(), k.plane));
        let (shown, plane) = curves(self)?;
        let shown_before = self.doc.sketch(sketch).is_some_and(|k| k.visible);
        let before = crate::Snapshot {
            doc: Some(self.doc.clone()),
            replayed: Some(self.replayed.clone()),
            active_sketch: self.active_sketch,
            selection: self.selection.clone(),
            label: crate::cmd::find(id)?.label.into(),
        };
        let was_open = self.active_sketch.and_then(|k| self.all_steps().iter().position(|h| h.kind == "sketch" && h.sketch == Some(k)));
        let (undo, redo) = (std::mem::take(&mut self.undo), std::mem::take(&mut self.redo));
        let picked = self.selection.clone();
        let run = || -> Result<Option<crate::Outcome>> {
            if self.editing_past() {
                self.resume_history()?;
            }
            self.edit_sketch_step(step)?;
            if curves(self).is_none_or(|(e, _)| e != shown) {
                return Ok(None);
            }
            self.refresh_regions();
            self.selection = picked;
            let out = self.execute(id, params)?;
            if self.active_sketch != Some(sketch) || curves(self).is_none_or(|(_, p)| p != plane) {
                return Ok(None);
            }
            let now = std::mem::take(&mut self.selection);
            self.active_sketch = None;
            if self.editing_past() {
                self.resume_history()?;
            }
            if let Some(k) = self.doc.sketch_mut(sketch) {
                k.visible = shown_before;
            }
            if let Some(open) = was_open {
                self.edit_sketch_step(open)?;
            }
            self.selection = now;
            self.prune_selection();
            Ok(Some(out))
        };
        let done = run();
        (self.undo, self.redo) = (undo, redo);
        match done {
            Ok(Some(out)) => {
                if out.changed {
                    self.undo.push(before);
                    if self.undo.len() > crate::UNDO_LIMIT {
                        self.undo.remove(0);
                    }
                    self.redo.clear();
                    self.revision += 1;
                    self.content_revision += 1;
                }
                Some(Ok(out))
            }
            other => {
                if let Some(kept) = before.replayed.clone() {
                    self.replayed = kept;
                }
                let selection = before.selection.clone();
                self.restore(before, selection);
                other.err().map(Err)
            }
        }
    }

    pub(crate) fn resume_history(&mut self) -> Result<()> {
        self.rebuild(self.all_steps(), Strict::No)
    }

    /// After a command ran outside a rebuild: the model as it stands now is what a rebuild would make after the
    /// latest step, so it's kept as that step's when the earlier steps' are already kept (the first change to a
    /// step after an import then needn't read its file again).
    pub(crate) fn keep_replayed(&mut self) {
        let n = self.doc.history.len();
        let Some(step) = self.doc.history.last() else { return };
        if self.editing_past() || n > REPLAYS_KEPT || self.replayed.len() + 1 < n {
            return;
        }
        let root = replay_root(&self.doc);
        let mut kept: Vec<Replayed> = self.replayed.iter().take(n - 1).cloned().collect();
        let key = step_key(kept.last().map_or(root, |r| r.key), step);
        kept.push(Replayed { key, doc: self.doc.clone(), active_sketch: self.active_sketch, error: None, ids: step.ids });
        self.replayed = std::sync::Arc::new(kept);
    }

    /// Rebuilds the document by running every step's commands from an empty document. A suppressed step is
    /// skipped; a step that fails is undone, marked with its error and skipped too.
    ///
    /// The steps at the start that are the same as last time, with the same settings before them, aren't run again:
    /// the model as it stood after them is taken from the last rebuild, so changing a late step doesn't read an
    /// imported file again.
    pub(crate) fn replay(&mut self, mut steps: Vec<HistoryStep>) -> Result<()> {
        if let Some(old) = steps.iter().find(|h| h.entries.is_empty()) {
            return Err(EngineError::NotAvailable(format!("the history can't be rebuilt: {} was made by an older version", old.label)));
        }
        let mut fresh = Session::new(self.kernel.clone(), &self.doc.name);
        fresh.replaying = true;
        fresh.doc.units = self.doc.units;
        fresh.doc.face_axes = self.doc.face_axes;
        fresh.doc.variables = self.doc.variables.clone();
        let root = replay_root(&fresh.doc);
        let before = std::sync::Arc::clone(&self.replayed);
        let mut kept: Vec<Replayed> = Vec::new();
        let mut key = root;
        for (step, was) in steps.iter_mut().zip(before.iter()) {
            let k = step_key(key, step);
            if k != was.key {
                break;
            }
            step.error = was.error.clone();
            step.ids = was.ids;
            key = k;
            kept.push(was.clone());
        }
        if let Some(last) = kept.last() {
            fresh.doc = last.doc.clone();
            fresh.active_sketch = last.active_sketch;
        }
        // The highest id handed out so far: a step with no id of its own starts there.
        let mut high = fresh.doc.next_id();
        let mut names = fresh.doc.name_counters();
        for step in &mut steps[kept.len()..] {
            step.error = None;
            // (Unless an item made upstream took them meanwhile: then from the next free id, as usual.)
            let own = step.first_id > 0 && fresh.doc.ids_free(step.first_id, step.ids.max(step.first_id + 1));
            fresh.doc.set_next_id(if own { step.first_id } else { high });
            fresh.doc.set_name_counters(step.first_counters.filter(|_| own).unwrap_or(names));
            if !step.suppressed {
                // A sketch step on a face saved before it kept its plane (#112): take it from the sketch as it stands.
                if let (Some(sk), Some(e)) = (step.sketch.and_then(|k| self.doc.sketch(k)), step.entries.first_mut())
                    && e.command == "sketch"
                    && e.params.get("body").is_some()
                    && e.params.get("at").is_none()
                    && let Some(obj) = e.params.as_object_mut()
                {
                    let v = |d: glam::DVec3| [d.x, d.y, d.z];
                    obj.insert("at".into(), serde_json::json!({"origin": v(sk.plane.origin), "x": v(sk.plane.x), "y": v(sk.plane.y)}));
                }
                #[cfg(test)]
                STEPS_RUN.with(|n| n.set(n.get() + 1));
                if let Err(err) = fresh.run_step(step) {
                    step.error = Some(err.to_string());
                }
            }
            if step.error.is_none() && !step.suppressed {
                step.ids = step.ids.max(fresh.doc.next_id());
            }
            fresh.doc.reserve_ids(step.ids);
            high = high.max(fresh.doc.next_id());
            let now = fresh.doc.name_counters();
            if step.error.is_none() && !step.suppressed {
                step.counters = Some(now);
            }
            names = std::array::from_fn(|k| names[k].max(now[k]));
            // Kept for the next rebuild, keyed on the step as it ran (its picks pointed at what they found).
            if kept.len() < REPLAYS_KEPT {
                key = step_key(key, step);
                kept.push(Replayed {
                    key,
                    doc: fresh.doc.clone(),
                    active_sketch: fresh.active_sketch,
                    error: step.error.clone(),
                    ids: step.ids,
                });
            }
        }
        self.replayed = std::sync::Arc::new(kept);
        fresh.doc.set_next_id(high.max(fresh.doc.next_id()));
        let now = fresh.doc.name_counters();
        fresh.doc.set_name_counters(std::array::from_fn(|k| names[k].max(now[k])));
        let mut doc = fresh.doc;
        doc.history = steps;
        doc.name = self.doc.name.clone();
        carry_visual(&mut doc, &mut self.doc);
        self.doc = doc;
        if self.active_sketch.is_some_and(|id| self.doc.sketch(id).is_none()) {
            self.active_sketch = None;
        }
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    static STEPS_RUN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many steps rebuilds ran (not taken from the kept models) on this thread since the last call.
#[cfg(test)]
pub(crate) fn steps_run() -> usize {
    STEPS_RUN.with(std::cell::Cell::take)
}

/// Steps a rebuild keeps the model after (from the first): a long history's later steps run again each time.
const REPLAYS_KEPT: usize = 256;

/// The circular pattern's command.
const CIRCULAR: &str = "pattern_circular";
/// The linear pattern's command.
const LINEAR: &str = "pattern";

/// The models after each step, made on another thread by [`Session::models_rebuilt`].
#[derive(Clone)]
pub struct KeptModels(pub(crate) std::sync::Arc<Vec<Replayed>>);

/// The model as it stood after one step of a rebuild, and what the step came out as.
#[derive(Clone)]
pub(crate) struct Replayed {
    /// The step and everything before it (and the settings the rebuild started from), hashed.
    key: u64,
    doc: shapecraft_doc::Document,
    active_sketch: Option<ItemId>,
    error: Option<String>,
    ids: u64,
}

/// Whether the pick is a sketch or part of one.
fn in_a_sketch(p: &Pick) -> bool {
    matches!(
        p,
        Pick::SketchEntity { .. }
            | Pick::Region { .. }
            | Pick::Sketch { .. }
            | Pick::SketchPoint { .. }
            | Pick::SketchOrigin { .. }
            | Pick::SketchCenter { .. }
    )
}

/// Whether a command logged in a sketch's step changed sketches only: a sketching command, or Delete, Move, Rotate,
/// Scale, Mirror or a Pattern run on picked curves.
fn only_sketches(e: &LogEntry) -> bool {
    crate::cmd::is_sketching(&e.command)
        || (matches!(e.command.as_str(), "delete" | "translate" | "rotate" | "scale" | "mirror" | "pattern" | "pattern_circular")
            && takes_picked_curves(&e.params)
            && !e.selection.is_empty()
            && e.selection.iter().all(in_a_sketch))
}

/// What a rebuild starts from, hashed: the settings every step sees.
fn replay_root(doc: &shapecraft_doc::Document) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&(doc.units, doc.face_axes, &doc.variables)).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// Whether a string sits anywhere in `v`: an expression can be a field of a nested entry.
fn has_text(v: &Value) -> bool {
    match v {
        Value::String(_) => true,
        Value::Array(a) => a.iter().any(has_text),
        Value::Object(m) => m.values().any(has_text),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Whether a step recorded sketch links to body edges, which a replay finds again and may let go.
fn has_links(step: &HistoryStep) -> bool {
    step.entries.iter().any(|e| e.params.get("holds").is_some())
}

/// `before` with one more step: its commands as they ran and whether it was suppressed.
fn step_key(before: u64, step: &HistoryStep) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    before.hash(&mut h);
    serde_json::to_string(&step.entries).unwrap_or_default().hash(&mut h);
    step.suppressed.hash(&mut h);
    (step.first_id, step.first_counters).hash(&mut h);
    h.finish()
}

/// Decals, the Visualization settings and print poses aren't history steps: they move to the rebuilt document, decals only while
/// their body is still there. So do the Shapr3D links of bodies our own steps remade from Shapr3D's extrudes (the
/// import leaves those to the steps after it; ids replay the same).
fn carry_visual(to: &mut shapecraft_doc::Document, from: &mut shapecraft_doc::Document) {
    if let (Some(new), Some(old)) = (to.shapr.as_mut(), from.shapr.as_ref()) {
        for r in old.bodies.iter().filter(|r| r.extrude.is_some()) {
            if !new.bodies.iter().any(|n| n.body == r.body) {
                new.bodies.push(r.clone());
            }
        }
    }
    to.decal_images = std::mem::take(&mut from.decal_images);
    to.visual = std::mem::take(&mut from.visual);
    let alive: std::collections::HashSet<_> = to.bodies.iter().map(|b| b.id).collect();
    to.print = std::mem::take(&mut from.print).sanitized(|id| alive.contains(&id));
    let bodies = &to.bodies;
    to.decals = std::mem::take(&mut from.decals).into_iter().filter(|d| bodies.iter().any(|b| b.id == d.body)).collect();
}

impl Session {
    /// Which history steps made the given bodies and sketches (History's "Related to Selection", as observed):
    /// a step is related when it creates or changes one of the bodies, or edits one of the sketches; a sketch step
    /// is related when a related step used its sketch. Found by replaying the history on the side; `None` when it
    /// can't be (old steps, or a sketch being edited in the past).
    pub fn related_steps(&self, bodies: &[ItemId], sketches: &[ItemId]) -> Option<Vec<bool>> {
        Some(self.related_among(&self.step_touches()?, bodies, sketches))
    }

    /// The bodies each history step makes or changes, found by replaying the history on the side: as slow as the
    /// steps were (an import reads its file again), so a caller that asks often keeps the answer for the revision
    /// and asks [`Session::related_among`]. `None` when the history can't be replayed.
    pub fn step_touches(&self) -> Option<Vec<Vec<ItemId>>> {
        let steps = &self.doc.history;
        if self.editing_past() || steps.iter().any(|h| h.entries.is_empty()) {
            return None;
        }
        if let Some(touches) = self.touches_kept() {
            return Some(touches);
        }
        let mut fresh = Session::new(self.kernel.clone(), &self.doc.name);
        fresh.replaying = true;
        fresh.doc.units = self.doc.units;
        fresh.doc.face_axes = self.doc.face_axes;
        fresh.doc.variables = self.doc.variables.clone();
        let mut touches = Vec::with_capacity(steps.len());
        let mut high = fresh.doc.next_id();
        for step in steps {
            // (Unless an item made upstream took them meanwhile: then from the next free id, as usual.)
            let own = step.first_id > 0 && fresh.doc.ids_free(step.first_id, step.ids.max(step.first_id + 1));
            fresh.doc.set_next_id(if own { step.first_id } else { high });
            // By the display mesh, which every change makes anew (a mesh body's shape is empty and never changes).
            let before: std::collections::HashMap<ItemId, std::sync::Arc<shapecraft_kernel::Mesh>> =
                fresh.doc.bodies.iter().map(|b| (b.id, b.mesh.clone())).collect();
            if !step.suppressed && step.error.is_none() {
                // The steps were remapped by the replay that recorded them: only sketch links need finding again.
                if has_links(step) {
                    fresh.run_step(&mut step.clone()).ok()?;
                } else {
                    for e in &step.entries {
                        fresh.selection = e.selection.clone();
                        fresh.active_sketch = e.active_sketch;
                        fresh.execute(&e.command, &e.params).ok()?;
                    }
                }
            }
            fresh.doc.reserve_ids(step.ids);
            high = high.max(fresh.doc.next_id());
            touches.push(
                fresh
                    .doc
                    .bodies
                    .iter()
                    .filter(|b| !before.get(&b.id).is_some_and(|m| std::sync::Arc::ptr_eq(m, &b.mesh)))
                    .map(|b| b.id)
                    .collect(),
            );
        }
        Some(touches)
    }

    /// [`Session::step_touches`] read off the models kept after each step, when they're kept for every step of this
    /// history as it is: each step touched the bodies whose display mesh it changed.
    pub fn touches_kept(&self) -> Option<Vec<Vec<ItemId>>> {
        let steps = &self.doc.history;
        if self.replayed.len() < steps.len() {
            return None;
        }
        let mut key = replay_root(&self.doc);
        let mut touches = Vec::with_capacity(steps.len());
        let mut before: std::collections::HashMap<ItemId, std::sync::Arc<shapecraft_kernel::Mesh>> = std::collections::HashMap::new();
        for (step, kept) in steps.iter().zip(self.replayed.iter()) {
            key = step_key(key, step);
            if key != kept.key {
                return None;
            }
            touches.push(
                kept.doc
                    .bodies
                    .iter()
                    .filter(|b| !before.get(&b.id).is_some_and(|m| std::sync::Arc::ptr_eq(m, &b.mesh)))
                    .map(|b| b.id)
                    .collect(),
            );
            before = kept.doc.bodies.iter().map(|b| (b.id, b.mesh.clone())).collect();
        }
        Some(touches)
    }

    /// The bodies the step at `index` made or changed, as they were right after it (read off the models kept after each
    /// step; `None` when those aren't kept for this history as it is). Hovering a History step shows them.
    pub fn step_result(&self, index: usize) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        let steps = &self.doc.history;
        if index >= steps.len() || self.replayed.len() <= index {
            return None;
        }
        let mut key = replay_root(&self.doc);
        for (step, kept) in steps.iter().zip(self.replayed.iter()).take(index + 1) {
            key = step_key(key, step);
            if key != kept.key {
                return None;
            }
        }
        let after = &self.replayed[index].doc;
        let before: Vec<&std::sync::Arc<shapecraft_kernel::Mesh>> =
            if index == 0 { Vec::new() } else { self.replayed[index - 1].doc.bodies.iter().map(|b| &b.mesh).collect() };
        Some(after.bodies.iter().filter(|b| !before.iter().any(|m| std::sync::Arc::ptr_eq(m, &b.mesh))).map(|b| b.mesh.clone()).collect())
    }

    /// The model as it was just before the step at `index` (read off the models kept after each step; `None` when
    /// those aren't kept for this history as it is). A step opened on the canvas works from it.
    pub fn model_before(&self, index: usize) -> Option<shapecraft_doc::Document> {
        let steps = &self.doc.history;
        if index == 0 || index >= steps.len() || self.replayed.len() < index {
            return None;
        }
        let mut key = replay_root(&self.doc);
        for (step, kept) in steps.iter().zip(self.replayed.iter()).take(index) {
            key = step_key(key, step);
            if key != kept.key {
                return None;
            }
        }
        Some(self.replayed[index - 1].doc.clone())
    }

    /// Runs a replayed step's commands; a step that fails leaves the model as it was. A step with sketch links runs once
    /// more without any before it counts as failed.
    fn run_step(&mut self, step: &mut HistoryStep) -> Result<()> {
        let saved = (self.doc.clone(), self.active_sketch);
        let Err(first) = self.run_entries(step) else { return Ok(()) };
        (self.doc, self.active_sketch) = saved.clone();
        if has_links(step) {
            self.links_off = true;
            let again = self.run_entries(step);
            self.links_off = false;
            if again.is_ok() {
                return Ok(());
            }
            (self.doc, self.active_sketch) = saved;
        }
        Err(first)
    }

    fn run_entries(&mut self, step: &mut HistoryStep) -> Result<()> {
        // (What a feature uses a sketch for doesn't depend on the sketch's links.)
        let in_sketch = step.sketch.is_some() || feature(&step.kind).is_none();
        for e in &mut step.entries {
            // Faces and edges are numbered afresh by every change upstream: point the step at the ones that
            // look like what it picked, and remember them as they are now.
            self.aim(e);
            self.selection = e.selection.clone();
            self.active_sketch = e.active_sketch;
            if in_sketch {
                self.run_letting_go(e)?;
            } else {
                self.execute(&e.command, &e.params)?;
            }
        }
        Ok(())
    }

    /// Runs a replayed command; if it fails, lets go of one curve's links at a time until it works.
    fn run_letting_go(&mut self, e: &LogEntry) -> Result<()> {
        let Err(first) = self.execute(&e.command, &e.params) else { return Ok(()) };
        // (A command that failed has left the document as it was.)
        let sketch = e.params.get("sketch").and_then(Value::as_u64).map(ItemId).or(e.active_sketch);
        let Some((id, held)) = sketch.and_then(|id| Some((id, self.doc.sketch(id)?.constraints.clone()))) else { return Err(first) };
        let linked: BTreeSet<u32> = held.iter().filter(|c| c.on_body()).flat_map(|c| c.entities()).collect();
        for curve in linked {
            let free = held.iter().filter(|c| !(c.on_body() && c.entities().contains(&curve))).cloned().collect();
            if let Some(sk) = self.doc.sketch_mut(id) {
                sk.constraints = free;
            }
            if self.execute(&e.command, &e.params).is_ok() {
                return Ok(());
            }
        }
        if let Some(sk) = self.doc.sketch_mut(id) {
            sk.constraints = held;
        }
        Err(first)
    }

    /// Points a command about to be replayed at its faces and edges as they are now, and takes note of its sketch links.
    fn aim(&mut self, e: &mut LogEntry) {
        self.lost_links = crate::refs::remap(self, e);
        self.looped_links = crate::refs::looped(&e.refs);
        if e.command == "project" {
            crate::cmd::follow_projected(self, e);
        }
    }

    /// The bodies as they are at the open sketch's own step: while it's edited in the past, `doc.bodies` are the ones
    /// after every step. `None` when those models aren't kept.
    pub(crate) fn bodies_at_sketch(&self) -> Option<Cow<'_, [Body]>> {
        if !self.editing_past() {
            return Some(Cow::Borrowed(&self.doc.bodies));
        }
        let sketch_step = self.doc.history.len().checked_sub(1)?;
        Some(Cow::Owned(self.model_before(sketch_step)?.bodies))
    }

    /// The model just before the step at `index`, as [`Session::model_before`], made again from the steps before it
    /// when it isn't kept (a project just opened keeps none, #115). The models made on the way are kept for next time.
    pub fn model_before_rebuilt(&mut self, index: usize) -> Option<shapecraft_doc::Document> {
        if let Some(doc) = self.model_before(index) {
            return Some(doc);
        }
        let steps = self.doc.history.clone();
        if index == 0 || index >= steps.len() || self.editing_past() {
            return None;
        }
        let mut fork = self.fork();
        fork.replay(steps[..index].to_vec()).ok()?;
        if fork.replayed.len() >= index {
            self.replayed = fork.replayed.clone();
        }
        Some(fork.doc)
    }

    /// The models kept after each step, made again in a fork: a project just opened keeps none. Slow on a long
    /// history, so it's meant for another thread; [`Session::keep_models`] takes the answer. `None` while a sketch
    /// is edited in the past or when the history can't be replayed.
    pub fn models_rebuilt(&self) -> Option<KeptModels> {
        if self.editing_past() || self.doc.history.is_empty() {
            return None;
        }
        let mut fork = self.fork();
        fork.replay(self.doc.history.clone()).ok()?;
        Some(KeptModels(fork.replayed))
    }

    /// Keeps models made by [`Session::models_rebuilt`] when more of them, from the first step on, fit the history
    /// as it is now than of the ones kept now (models made before a step was deleted fit only up to it). Returns
    /// whether they were kept.
    pub fn keep_models(&mut self, kept: KeptModels) -> bool {
        let take = self.models_fitting(&kept.0) > self.models_fitting(&self.replayed);
        if take {
            self.replayed = kept.0;
        }
        take
    }

    /// How many of `kept`, from the first, are the models after this history's steps (their keys match).
    fn models_fitting(&self, kept: &[Replayed]) -> usize {
        let mut key = replay_root(&self.doc);
        self.doc
            .history
            .iter()
            .zip(kept)
            .take_while(|(step, was)| {
                key = step_key(key, step);
                key == was.key
            })
            .count()
    }

    /// What the step at `index` took away (#118): each body it changed, as it was before minus as it is after (a
    /// chamfer's sliver, a cut's hole, what a circular pattern's copies cut). Moves and other copies take nothing
    /// away; `None` when the models after each step aren't kept for this history as it is, or a body is too big to
    /// work out quickly.
    pub fn step_removed(&self, index: usize) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        self.step_change(index, false)
    }

    /// What the step at `index` added to the bodies that were there before it (an extrude joined on: the new
    /// block), as after minus before; as [`Session::step_removed`] otherwise.
    pub fn step_added(&self, index: usize) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        self.step_change(index, true)
    }

    /// The solid the step at `index` made on its own, before it was joined to or cut from anything: an extrude
    /// that runs through a body, all of its length; a pattern's copies (none for a pattern of faces).
    /// `None` when the models kept don't fit the history, the step isn't one that makes a solid (extrude, revolve,
    /// loft, sweep, fill, pattern), or running it again fails.
    pub fn step_made(&self, index: usize) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        const MAKERS: &[&str] = &["extrude", "revolve", "loft", "sweep", "fill", CIRCULAR, LINEAR];
        if !self.kept_fit(index) {
            return None;
        }
        let mut step = self.doc.history[index].clone();
        if !step.entries.iter().any(|e| MAKERS.contains(&e.command.as_str())) {
            return None;
        }
        for e in &mut step.entries {
            if let (true, Some(params)) = (MAKERS.contains(&e.command.as_str()), e.params.as_object_mut()) {
                params.insert("result".into(), serde_json::json!("new"));
            }
        }
        let before = &self.replayed[index - 1].doc;
        let mut fork = self.fork();
        fork.doc = before.clone();
        fork.run_step(&mut step).ok()?;
        Some(fork.doc.bodies.iter().filter(|b| !before.bodies.iter().any(|o| o.id == b.id)).map(|b| b.mesh.clone()).collect())
    }

    /// The bodies the pattern at `index` repeated, as they were right after it: the ones its `items` name, else
    /// the bodies selected when it ran. None for a pattern of faces or curves. `None` when the models kept don't
    /// fit the history or the step isn't a pattern.
    pub fn step_sources(&self, index: usize) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        if !self.kept_fit(index) {
            return None;
        }
        let e = self.doc.history[index].entries.iter().find(|e| e.command == CIRCULAR || e.command == LINEAR)?;
        let ids: Vec<ItemId> = match e.params.get("items").and_then(Value::as_array) {
            Some(items) => items.iter().filter_map(Value::as_u64).map(ItemId).collect(),
            None if e.params.get("faces").is_some() => Vec::new(),
            None => e.selection.iter().filter_map(|p| if let Pick::Body { body } = p { Some(*body) } else { None }).collect(),
        };
        let after = &self.replayed[index].doc;
        Some(ids.iter().filter_map(|id| after.body(*id)).map(|b| b.mesh.clone()).collect())
    }

    /// The bodies the step at `index` changed or removed, as they were just before it. `None` when the models kept
    /// don't fit the history.
    pub fn step_changed_before(&self, index: usize) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        if !self.kept_fit(index) {
            return None;
        }
        let (before, after) = (&self.replayed[index - 1].doc, &self.replayed[index].doc);
        let same = |b: &&Body| after.body(b.id).is_some_and(|a| std::sync::Arc::ptr_eq(&a.mesh, &b.mesh));
        Some(before.bodies.iter().filter(|b| !same(b)).map(|b| b.mesh.clone()).collect())
    }

    /// What the Rotate Around Axis step at `index` turned, where it was before: a body turned whole as it stood, and of
    /// a body with turned faces or edges only what moved away. `None` for any other step, when the models kept don't
    /// fit the history, or when a body is too big to work out quickly.
    pub fn step_turned_from(&self, index: usize) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        if !self.kept_fit(index) {
            return None;
        }
        let e = self.doc.history[index].entries.iter().find(|e| e.command == "rotate" && by_axis_tool(&e.params))?;
        let given = |k: &str| e.params.get(k).filter(|v| !v.is_null());
        // (With nothing named, the selection turned.)
        let whole: Vec<ItemId> = match given("items").and_then(Value::as_array) {
            Some(items) => items.iter().filter_map(Value::as_u64).map(ItemId).collect(),
            None if given("faces").or(given("edges")).is_some() => Vec::new(),
            None => e.selection.iter().filter_map(|p| if let Pick::Body { body } = p { Some(*body) } else { None }).collect(),
        };
        let (before, after) = (&self.replayed[index - 1].doc, &self.replayed[index].doc);
        let mut out = Vec::new();
        for b in &before.bodies {
            let Some(a) = after.body(b.id).filter(|a| !std::sync::Arc::ptr_eq(&a.mesh, &b.mesh)) else { continue };
            if whole.contains(&b.id) {
                out.push(b.mesh.clone());
            } else if b.mesh.indices.len() > MAX_SUBTRACTED {
                return None;
            } else {
                out.extend(self.left_over(&b.shape, &a.shape));
            }
        }
        Some(out)
    }

    /// What the Mirror step at `index` made, and what left its place: of a body mirrored whole all of it, of a body with
    /// mirrored faces only the material added, cut or gone. `None` for any other step or a mirror of sketch curves, when
    /// the models kept don't fit the history, or when a body is too big to work out quickly.
    pub fn step_mirrored(&self, index: usize) -> Option<Mirrored> {
        if !self.kept_fit(index) {
            return None;
        }
        let step = &self.doc.history[index];
        let e = step.entries.iter().find(|e| e.command == "mirror")?;
        let p = crate::Params::new(&e.params);
        // (With nothing named, the selection was mirrored.)
        let whole: Vec<ItemId> = if p.has("items") {
            p.ids("items").ok()?
        } else if p.has("faces") {
            Vec::new()
        } else {
            e.selection.iter().filter_map(Pick::body).collect()
        };
        let faces = e.params.get("faces").and_then(Value::as_array).into_iter().flatten();
        let in_part: Vec<ItemId> = faces.filter_map(|f| f.get("body")?.as_u64()).map(ItemId).filter(|id| !whole.contains(id)).collect();
        if whole.is_empty() && in_part.is_empty() {
            return None;
        }
        let copy = p.bool_or("copy", true);
        let (before, after) = (&self.replayed[index - 1].doc, &self.replayed[index].doc);
        let mut out = Mirrored::default();
        if copy {
            out.made.extend(after.bodies.iter().filter(|b| before.body(b.id).is_none()).map(|b| b.mesh.clone()));
        } else {
            for b in before.bodies.iter().filter(|b| whole.contains(&b.id)) {
                out.was.push(b.mesh.clone());
                out.made.extend(after.body(b.id).map(|a| a.mesh.clone()));
            }
        }
        if in_part.is_empty() {
            return Some(out);
        }
        let changed: Vec<&Body> = before.bodies.iter().filter(|b| in_part.contains(&b.id)).collect();
        if changed.iter().any(|b| b.mesh.indices.len() > MAX_SUBTRACTED) {
            return None;
        }
        // The model with the mirrored features made and the old ones still there. (A feature that can be moved but not
        // copied: only what the step changed.)
        let copied = if copy { None } else { self.faces_mirrored_with_copy(step, before, &in_part) };
        let both = copied.as_ref().map_or(after, |s| &s.doc);
        for b in changed {
            let (with, a) = (both.body(b.id)?, after.body(b.id)?);
            // (A boss adds material, a hole cuts it.)
            out.made.extend(self.left_over(&b.shape, &with.shape));
            out.made.extend(self.left_over(&with.shape, &b.shape));
            if copied.is_some() {
                out.was.extend(self.left_over(&with.shape, &a.shape));
                out.was.extend(self.left_over(&a.shape, &with.shape));
            }
        }
        Some(out)
    }

    /// The Mirror `step` run again on the model `before` it, with a copy and only for the faces of `bodies`. `None` when
    /// that fails.
    fn faces_mirrored_with_copy(&self, step: &HistoryStep, before: &shapecraft_doc::Document, bodies: &[ItemId]) -> Option<Session> {
        let mut step = step.clone();
        for params in step.entries.iter_mut().filter(|e| e.command == "mirror").filter_map(|e| e.params.as_object_mut()) {
            params.insert("copy".into(), serde_json::json!(true));
            params.remove("items");
            if let Some(faces) = params.get_mut("faces").and_then(Value::as_array_mut) {
                faces.retain(|f| f.get("body").and_then(Value::as_u64).is_some_and(|id| bodies.contains(&ItemId(id))));
            }
        }
        let mut fork = self.fork();
        fork.doc = before.clone();
        fork.run_step(&mut step).ok()?;
        Some(fork)
    }

    /// The models kept for the steps up to `index` are those of the history as it is now.
    fn kept_fit(&self, index: usize) -> bool {
        let steps = &self.doc.history;
        if index == 0 || index >= steps.len() || self.replayed.len() <= index {
            return false;
        }
        let mut key = replay_root(&self.doc);
        steps.iter().zip(self.replayed.iter()).take(index + 1).all(|(step, kept)| {
            key = step_key(key, step);
            key == kept.key
        })
    }

    fn step_change(&self, index: usize, added: bool) -> Option<Vec<std::sync::Arc<shapecraft_kernel::Mesh>>> {
        const MOVES: &[&str] = &["move", "rotate", "translate", "scale", "align", "mirror", "pattern", "circular_pattern", "transform"];
        let steps = &self.doc.history;
        if index == 0 || index >= steps.len() || self.replayed.len() <= index {
            return None;
        }
        // (A pattern set to join, cut or intersect changes the bodies its copies reach.)
        let pattern = |c: &str| c == CIRCULAR || c == LINEAR;
        if steps[index].entries.iter().any(|e| !pattern(&e.command) && MOVES.iter().any(|m| e.command.starts_with(m))) {
            return Some(Vec::new());
        }
        if !self.kept_fit(index) {
            return None;
        }
        let (before, after) = (&self.replayed[index - 1].doc, &self.replayed[index].doc);
        let mut out = Vec::new();
        for b in &before.bodies {
            let Some(a) = after.bodies.iter().find(|a| a.id == b.id) else { continue };
            if std::sync::Arc::ptr_eq(&a.mesh, &b.mesh) {
                continue;
            }
            if b.mesh.indices.len() > MAX_SUBTRACTED {
                return None;
            }
            let (from, take) = if added { (&a.shape, &b.shape) } else { (&b.shape, &a.shape) };
            out.extend(self.left_over(from, take));
        }
        Some(out)
    }

    /// What is left of `from` once `take` is cut out of it, meshed; `None` when nothing is, or it can't be worked out.
    fn left_over(
        &self,
        from: &shapecraft_kernel::Shape,
        take: &shapecraft_kernel::Shape,
    ) -> Option<std::sync::Arc<shapecraft_kernel::Mesh>> {
        let left = self.kernel.boolean(shapecraft_kernel::BoolOp::Subtract, from, take).ok()?;
        let m = self.kernel.tessellate(&left, shapecraft_doc::project::deflection()).ok()?;
        (!m.indices.is_empty()).then(|| std::sync::Arc::new(m))
    }

    /// [`Session::related_steps`] from what [`Session::step_touches`] found for this history.
    pub fn related_among(&self, touches: &[Vec<ItemId>], bodies: &[ItemId], sketches: &[ItemId]) -> Vec<bool> {
        let steps = &self.doc.history;
        let mut related: Vec<bool> = steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                let touched = touches.get(i).is_some_and(|t| t.iter().any(|id| bodies.contains(id)));
                !step.quiet && (touched || step.sketch.is_some_and(|s| sketches.contains(&s)))
            })
            .collect();
        // The sketches the related steps were made from.
        for i in (0..steps.len()).rev() {
            if !related[i] || steps[i].sketch.is_some() {
                continue;
            }
            let used: Vec<ItemId> = steps[i]
                .entries
                .iter()
                .flat_map(|e| {
                    let param = e.params.get("sketch").and_then(Value::as_u64).map(ItemId);
                    let picked = e.selection.iter().filter_map(|p| match *p {
                        Pick::Sketch { sketch } | Pick::Region { sketch, .. } | Pick::SketchEntity { sketch, .. } => Some(sketch),
                        _ => None,
                    });
                    param.into_iter().chain(picked).collect::<Vec<_>>()
                })
                .collect();
            for j in 0..i {
                if steps[j].sketch.is_some_and(|s| used.contains(&s)) {
                    related[j] = true;
                }
            }
        }
        related
    }
}

/// A fillet face's own step, as the reference finds it (observed 362: "Edit Fillet 01"): the latest Fillet step on
/// the body with the face's radius. Returns the step's index, its radius and whether the face is convex.
pub fn fillet_step_for(s: &Session, body: ItemId, face: u32) -> Option<(usize, f64, bool)> {
    let b = s.doc.body(body)?;
    let (radius, convex) = s.kernel.blend_of(&b.shape, face).ok().flatten()?;
    s.doc.history.iter().enumerate().rev().find_map(|(i, step)| {
        let e = step.entries.last()?;
        if step.kind != "fillet" || e.command != "fillet" {
            return None;
        }
        let r = e
            .params
            .get("radius")
            .and_then(Value::as_f64)
            .or_else(|| e.params.get("radius").and_then(Value::as_str).and_then(|t| t.trim().parse().ok()))?;
        let on = e
            .params
            .get("body")
            .and_then(Value::as_u64)
            .map(|id| id == body.0)
            .unwrap_or_else(|| e.selection.iter().any(|p| p.body() == Some(body)));
        (on && (r - radius).abs() <= 1e-6 * (1.0 + radius)).then_some((i, radius, convex))
    })
}
