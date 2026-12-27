//! What a History step was made from, picked again from its card: each row's Edit... rolls the model back to just
//! before the step with its picks lit, clicks in the view add or let go, and Done rebuilds the step with them.

use glam::DVec3;
use serde_json::{Map, Value, json};
use shapecraft_doc::{HistoryStep, ItemId, Pick};
use shapecraft_engine::history::BREAKPOINT;

use super::Workspace;
use super::tools::{AXES, Tool, sketch_line};

/// How a step keeps a setting's picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Held {
    /// `"body"` and `"faces"` of one body.
    Faces,
    /// One face of one body: `"body"` and `"face"`.
    Face,
    /// One edge of one body: `"body"` and `"edge"`.
    Edge,
    /// A list of regions and flat faces.
    Profiles,
    /// One region or flat face, under the key.
    Profile,
    /// A list of sketch curves and edges.
    Path,
    /// A face, plane or (with `bodies`) whole body, under the key.
    Target { bodies: bool },
    /// A straight or round thing to turn about: an edge, a face or an axis.
    Axis,
    /// A list of body ids.
    Bodies,
    /// One body id.
    Body,
    /// What Rotate Around Axis turns or Mirror mirrors: whole bodies (`"items"`), faces by body (`"faces"`) and edges (`"edges"`).
    Turned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Slot {
    pub label: &'static str,
    /// What one of them is called ("1 face").
    pub noun: &'static str,
    pub key: &'static str,
    pub held: Held,
    /// Nothing picked is fine (guides).
    pub optional: bool,
}

const fn slot(label: &'static str, noun: &'static str, key: &'static str, held: Held) -> Slot {
    Slot { label, noun, key, held, optional: false }
}

const TO: Slot = slot("To Object", "item", "to", Held::Target { bodies: true });
const START: Slot = slot("Start Plane", "item", "start_plane", Held::Target { bodies: false });
const ITEMS: Slot = slot("Items", "body", "items", Held::Bodies);
const AXIS: Slot = slot("Axis", "axis", "about", Held::Axis);
const MIRROR_PLANE: Slot = slot("Mirror Plane", "item", "plane", Held::Target { bodies: false });

/// The settings a step's card can pick again, in order.
pub(super) fn slots(kind: &str) -> &'static [Slot] {
    const EXTRUDE: &[Slot] = &[TO, START];
    const LOFT: &[Slot] = &[
        slot("Profiles", "profile", "profiles", Held::Profiles),
        Slot { label: "Guides", noun: "curve", key: "guides", held: Held::Path, optional: true },
    ];
    const SWEEP: &[Slot] = &[slot("Profile", "face", "profile", Held::Profile), slot("Path", "curve", "path", Held::Path)];
    const REVOLVE: &[Slot] = &[slot("Axis", "axis", "axis", Held::Axis)];
    const SHELL: &[Slot] = &[Slot { label: "Open Faces", noun: "face", key: "faces", held: Held::Faces, optional: true }];
    const OFFSET: &[Slot] = &[slot("Faces", "face", "faces", Held::Faces)];
    const REPLACE: &[Slot] =
        &[slot("Faces to Replace", "face", "faces", Held::Faces), slot("Replacing Face", "face", "to", Held::Target { bodies: false })];
    const THREAD: &[Slot] = &[slot("Faces to Thread", "face", "faces", Held::Faces)];
    const BOOLEAN: &[Slot] = &[slot("Target", "body", "target", Held::Body), slot("Tools", "body", "tools", Held::Bodies)];
    const MIRROR: &[Slot] = &[ITEMS, MIRROR_PLANE];
    const ABOUT: &[Slot] = &[ITEMS, AXIS];
    // Bodies or faces of one body (a circular or linear pattern): a step has one or the other, so either may be empty.
    const PATTERN: &[Slot] = &[
        Slot { label: "Bodies", noun: "body", key: "items", held: Held::Bodies, optional: true },
        Slot { label: "Faces", noun: "face", key: "faces", held: Held::Faces, optional: true },
    ];
    const MOVED: &[Slot] = &[ITEMS];
    const ALIGN: &[Slot] = &[
        slot("Face to Align", "item", "from", Held::Target { bodies: false }),
        slot("Align To", "item", "to", Held::Target { bodies: false }),
    ];
    const PROJECT: &[Slot] = &[slot("Project Onto", "face", "to", Held::Target { bodies: false })];
    const WRAP: &[Slot] = &[slot("Face", "face", "face", Held::Face)];
    const FILL: &[Slot] = &[
        Slot { label: "Boundary Profiles", noun: "profile", key: "profiles", held: Held::Profiles, optional: true },
        Slot { label: "Guide Curves", noun: "curve", key: "guides", held: Held::Path, optional: true },
    ];
    const FROM: &[Slot] = &[slot("Reference", "item", "from", Held::Target { bodies: false })];
    const TWO: &[Slot] =
        &[slot("Plane #1", "item", "a", Held::Target { bodies: false }), slot("Plane #2", "item", "b", Held::Target { bodies: false })];
    const EDGE: &[Slot] = &[slot("Edge", "edge", "edge", Held::Edge)];
    const FACE: &[Slot] = &[slot("Face", "face", "face", Held::Face)];
    match kind {
        "extrude" => EXTRUDE,
        "loft" => LOFT,
        "sweep" => SWEEP,
        "fill" => FILL,
        "revolve" => REVOLVE,
        "shell" => SHELL,
        "offset_face" | "move_faces" => OFFSET,
        "replace_face" => REPLACE,
        "thread" => THREAD,
        "union" | "subtract" | "intersect" => BOOLEAN,
        "mirror" => MIRROR,
        "rotate" => ABOUT,
        "pattern_circular" | "pattern" => PATTERN,
        "translate" | "scale" | "split_body" => MOVED,
        "align" => ALIGN,
        "project_edge" => PROJECT,
        "wrap_emboss" => WRAP,
        "offset_plane" | "plane_parallel_face" => FROM,
        "midplane" | "axis_2planes" => TWO,
        "plane_through_edge" | "plane_on_curve" | "plane_perp_edge" | "axis_along_edge" => EDGE,
        "axis_perp_face" | "axis_cylinder" => FACE,
        _ => &[],
    }
}

/// The settings a step's card can pick again: a turn made with Rotate Around Axis has its To Rotate (bodies, faces and
/// edges) and Axis, a mirror of bodies and faces its To Mirror and Mirror Plane; any other step those of its kind
/// ([`slots`]).
pub(super) fn step_slots(h: &HistoryStep) -> &'static [Slot] {
    const TURNED: &[Slot] = &[Slot { label: "To Rotate", noun: "item", key: "items", held: Held::Turned, optional: false }, AXIS];
    const MIRRORED: &[Slot] = &[Slot { label: "To Mirror", noun: "item", key: "items", held: Held::Turned, optional: false }, MIRROR_PLANE];
    if h.kind == "rotate" && h.entries.first().is_some_and(|e| shapecraft_engine::history::by_axis_tool(&e.params)) {
        TURNED
    } else if mirrors_bodies(h) {
        MIRRORED
    } else {
        slots(&h.kind)
    }
}

/// Whether a step mirrors bodies and faces, not sketch curves.
pub(super) fn mirrors_bodies(h: &HistoryStep) -> bool {
    h.kind == "mirror" && h.entries.first().is_some_and(|e| names_picks(&e.params) || e.selection.iter().any(|p| p.body().is_some()))
}

/// What a To Rotate pick is: 0 a face, 1 an edge, 2 a body (or plane).
pub(super) fn turned_kind(p: &Pick) -> usize {
    match p {
        Pick::Face { .. } => 0,
        Pick::Edge { .. } => 1,
        _ => 2,
    }
}

/// To Rotate's picks in the order of its chips: faces, edges, then bodies.
pub(super) fn turned_order(mut picks: Vec<Pick>) -> Vec<Pick> {
    picks.sort_by_key(turned_kind);
    picks
}

fn ids(v: Option<&Value>) -> Vec<ItemId> {
    v.and_then(Value::as_array).map(|l| l.iter().filter_map(|n| n.as_u64().map(ItemId)).collect()).unwrap_or_default()
}

fn num(v: Option<&Value>) -> Option<u32> {
    v.and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
}

/// The picks one entry of a parameter stands for.
pub(super) fn entry(v: &Value) -> Vec<Pick> {
    let id = |k: &str| v.get(k).and_then(Value::as_u64).map(ItemId);
    let many = |one: &str, all: &str| -> Vec<u32> {
        match v.get(all).and_then(Value::as_array) {
            Some(l) => l.iter().filter_map(|n| num(Some(n))).collect(),
            None => num(v.get(one)).into_iter().collect(),
        }
    };
    if let Some(plane) = id("plane").or_else(|| id("construction")) {
        return vec![Pick::Plane { plane }];
    }
    if let Some(axis) = id("axis") {
        return vec![Pick::Axis { axis }];
    }
    if let Some(body) = id("body") {
        let (faces, edges) = (many("face", "faces"), many("edge", "edges"));
        return if faces.is_empty() && edges.is_empty() {
            vec![Pick::Body { body }]
        } else {
            faces.into_iter().map(|face| Pick::Face { body, face }).chain(edges.into_iter().map(|edge| Pick::Edge { body, edge })).collect()
        };
    }
    if let Some(sketch) = id("sketch") {
        let entities = many("entity", "entities");
        if !entities.is_empty() {
            return entities.into_iter().map(|entity| Pick::SketchEntity { sketch, entity }).collect();
        }
        if let Some(region) = num(v.get("region")) {
            return vec![Pick::Region { sketch, region }];
        }
        return vec![Pick::Sketch { sketch }];
    }
    Vec::new()
}

/// What a setting is made of, from the step's parameters, else from what was selected when it ran.
pub(super) fn picks(step: &HistoryStep, slot: &Slot) -> Vec<Pick> {
    let Some(e) = step.entries.first() else { return Vec::new() };
    let p = &e.params;
    let chosen = |f: &dyn Fn(&Pick) -> bool| e.selection.iter().copied().filter(|x| f(x)).collect::<Vec<_>>();
    let v = p.get(slot.key).filter(|v| !v.is_null());
    match slot.held {
        Held::Faces if p.get("body").is_some() => {
            let Some(body) = p.get("body").and_then(Value::as_u64).map(ItemId) else { return Vec::new() };
            let faces = p.get("faces").and_then(Value::as_array);
            faces.map(|l| l.iter().filter_map(|n| num(Some(n))).map(|face| Pick::Face { body, face }).collect()).unwrap_or_default()
        }
        Held::Faces => chosen(&|x| matches!(x, Pick::Face { .. })),
        Held::Face | Held::Edge => {
            let Some(body) = p.get("body").and_then(Value::as_u64).map(ItemId) else {
                return chosen(&|x| if slot.held == Held::Face { matches!(x, Pick::Face { .. }) } else { matches!(x, Pick::Edge { .. }) });
            };
            let n = num(v);
            match (slot.held, n) {
                (Held::Face, Some(face)) => vec![Pick::Face { body, face }],
                (_, Some(edge)) => vec![Pick::Edge { body, edge }],
                _ => Vec::new(),
            }
        }
        Held::Profiles | Held::Path | Held::Profile => {
            let given: Vec<Pick> = match v {
                Some(Value::Array(l)) => l.iter().flat_map(entry).collect(),
                Some(one) => entry(one),
                None => Vec::new(),
            };
            if v.is_some() || slot.optional {
                return given;
            }
            let found = if slot.held == Held::Path {
                chosen(&|x| matches!(x, Pick::SketchEntity { .. } | Pick::Edge { .. }))
            } else {
                chosen(&|x| matches!(x, Pick::Region { .. } | Pick::Face { .. }))
            };
            if slot.held == Held::Profile { found.into_iter().take(1).collect() } else { found }
        }
        Held::Target { .. } | Held::Axis => v.map(entry).unwrap_or_default(),
        Held::Bodies => match v {
            Some(v) => ids(Some(v)).into_iter().map(|body| Pick::Body { body }).collect(),
            // An optional slot (a circular pattern's Bodies) is empty when the step repeated faces instead: given
            // as `body`/`faces`, or faces selected when it ran.
            None if slot.optional
                && (["body", "faces"].iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null()))
                    || e.selection.iter().any(|x| matches!(x, Pick::Face { .. }))) =>
            {
                Vec::new()
            }
            None => {
                // Union's tools are what's left after its target.
                let skip = usize::from(slot.key == "tools" && p.get("target").is_none());
                selected_bodies(&e.selection).into_iter().skip(skip).collect()
            }
        },
        Held::Body => match v.and_then(Value::as_u64) {
            Some(id) => vec![Pick::Body { body: ItemId(id) }],
            None => e.selection.iter().filter_map(Pick::body).take(1).map(|body| Pick::Body { body }).collect(),
        },
        Held::Turned => turned(p, &e.selection),
    }
}

/// The bodies these picks are of, each once.
fn selected_bodies(selection: &[Pick]) -> Vec<Pick> {
    let mut seen: Vec<Pick> = Vec::new();
    for body in selection.iter().filter_map(Pick::body).map(|body| Pick::Body { body }) {
        if !seen.contains(&body) {
            seen.push(body);
        }
    }
    seen
}

/// Whether a turn's or a mirror's parameters say what it works on, not the selection it was made with.
fn names_picks(p: &Value) -> bool {
    ["items", "faces", "edges"].iter().any(|k| p.get(k).is_some_and(|v| !v.is_null()))
}

/// What a turn or a mirror with these parameters works on: the bodies, faces and edges they name, else the bodies
/// selected when it ran.
pub(super) fn turned(p: &Value, selection: &[Pick]) -> Vec<Pick> {
    if !names_picks(p) {
        return selected_bodies(selection);
    }
    let bodies = ids(p.get("items")).into_iter().map(|body| Pick::Body { body });
    let parts = ["faces", "edges"].into_iter().flat_map(|k| p.get(k).and_then(Value::as_array).into_iter().flatten().flat_map(entry));
    bodies.chain(parts).collect()
}

/// The free line a turn goes about (an origin axis, or a sketch line as it lay) when nothing picked is its axis: a
/// point on it and its direction, as the step has them.
pub(super) fn free_line(step: &HistoryStep, slot: &Slot) -> Option<(DVec3, DVec3)> {
    let p = &step.entries.first()?.params;
    if slot.key != AXIS.key || p.get(AXIS.key).is_some_and(|v| !v.is_null()) {
        return None;
    }
    let point = |k: &str| -> Option<DVec3> {
        let l: Vec<f64> = p.get(k)?.as_array()?.iter().map(Value::as_f64).collect::<Option<_>>()?;
        let [x, y, z] = l.as_slice() else { return None };
        Some(DVec3::new(*x, *y, *z)).filter(|v| v.is_finite())
    };
    Some((point("origin")?, point("axis")?))
}

/// Whether a click on `p` belongs in the setting, as the pick it stands for.
fn takes(held: Held, p: Pick) -> Option<Pick> {
    match (held, p) {
        (Held::Faces | Held::Face, Pick::Face { .. })
        | (Held::Edge, Pick::Edge { .. })
        | (Held::Profiles | Held::Profile, Pick::Region { .. } | Pick::Face { .. })
        | (Held::Path, Pick::SketchEntity { .. } | Pick::Edge { .. })
        | (Held::Target { .. }, Pick::Face { .. } | Pick::Plane { .. })
        | (Held::Target { bodies: true }, Pick::Body { .. })
        | (Held::Axis, Pick::Edge { .. } | Pick::Face { .. } | Pick::Axis { .. })
        | (Held::Bodies | Held::Body, Pick::Body { .. })
        | (Held::Turned, Pick::Body { .. } | Pick::Face { .. } | Pick::Edge { .. }) => Some(p),
        (Held::Bodies | Held::Body, _) => p.body().map(|body| Pick::Body { body }),
        _ => None,
    }
}

impl Held {
    /// One pick takes the place of the last.
    fn single(self) -> bool {
        matches!(self, Held::Face | Held::Edge | Held::Profile | Held::Target { .. } | Held::Axis | Held::Body)
    }
}

pub(super) fn pick_json(p: &Pick) -> Value {
    match *p {
        Pick::Body { body } => json!({ "body": body.0 }),
        Pick::Face { body, face } => json!({ "body": body.0, "face": face }),
        Pick::Edge { body, edge } => json!({ "body": body.0, "edge": edge }),
        Pick::Region { sketch, region } => json!({ "sketch": sketch.0, "region": region }),
        Pick::SketchEntity { sketch, entity } => json!({ "sketch": sketch.0, "entities": [entity] }),
        Pick::Plane { plane } => json!({ "plane": plane.0 }),
        Pick::Axis { axis } => json!({ "axis": axis.0 }),
        Pick::Sketch { sketch } | Pick::SketchPoint { sketch, .. } | Pick::SketchOrigin { sketch } | Pick::SketchCenter { sketch, .. } => {
            json!({ "sketch": sketch.0 })
        }
        Pick::Image { .. } | Pick::Light { .. } => Value::Null,
    }
}

/// The parameters that make the setting these picks.
fn params(slot: &Slot, picks: &[Pick]) -> Map<String, Value> {
    let mut m = Map::new();
    let list = || Value::Array(picks.iter().map(pick_json).collect());
    match slot.held {
        Held::Faces => {
            if let Some(body) = picks.iter().find_map(Pick::body) {
                m.insert("body".into(), json!(body.0));
            }
            let faces: Vec<u32> = picks.iter().filter_map(|p| if let Pick::Face { face, .. } = p { Some(*face) } else { None }).collect();
            m.insert("faces".into(), json!(faces));
        }
        Held::Face | Held::Edge => match picks.first() {
            Some(Pick::Face { body, face }) => {
                m.insert("body".into(), json!(body.0));
                m.insert("face".into(), json!(face));
            }
            Some(Pick::Edge { body, edge }) => {
                m.insert("body".into(), json!(body.0));
                m.insert("edge".into(), json!(edge));
            }
            _ => {}
        },
        Held::Profiles | Held::Path => {
            m.insert(slot.key.into(), if picks.is_empty() { Value::Null } else { list() });
        }
        Held::Profile | Held::Target { .. } | Held::Axis => {
            m.insert(slot.key.into(), picks.first().map(pick_json).unwrap_or(Value::Null));
        }
        Held::Bodies => {
            let ids: Vec<u64> = picks.iter().filter_map(Pick::body).map(|b| b.0).collect();
            m.insert(slot.key.into(), json!(ids));
        }
        Held::Body => {
            if let Some(b) = picks.iter().find_map(Pick::body) {
                m.insert(slot.key.into(), json!(b.0));
            }
        }
        Held::Turned => {
            let items: Vec<u64> = picks.iter().filter_map(|p| if let Pick::Body { body } = p { Some(body.0) } else { None }).collect();
            // Faces grouped by body, the bodies in the order first picked.
            let mut faces: Vec<(ItemId, Vec<u32>)> = Vec::new();
            for p in picks {
                if let Pick::Face { body, face } = *p {
                    match faces.iter_mut().find(|(b, _)| *b == body) {
                        Some((_, l)) => l.push(face),
                        None => faces.push((body, vec![face])),
                    }
                }
            }
            let faces: Vec<Value> = faces.iter().map(|(b, f)| json!({ "body": b.0, "faces": f })).collect();
            let edges: Vec<Value> = picks.iter().filter(|p| matches!(p, Pick::Edge { .. })).map(pick_json).collect();
            m.insert("items".into(), json!(items));
            m.insert("faces".into(), json!(faces));
            m.insert("edges".into(), json!(edges));
        }
    }
    m
}

/// The model rolled back to just before a step, and how it was before that.
#[derive(Clone, Debug)]
pub(crate) struct RolledBack {
    /// The step's place in the list while rolled back, right after the breakpoint.
    pub(crate) step: usize,
    /// Its place before and after.
    pub(super) orig: usize,
    /// The session's revision then: still the same, nothing was done since.
    revision: u64,
    /// The breakpoint there was already.
    held: Option<usize>,
    /// The rollback's own breakpoint.
    at: usize,
    /// The names and kinds of the steps without the breakpoint: what tells the steps changing from the breakpoint moving.
    steps: Vec<(String, String)>,
    /// The step is deleted, or no longer right after the breakpoint.
    gone: bool,
}

/// What became of a rollback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Followed {
    /// The model is still the one from before the step.
    Holds,
    /// The step is gone from there; the rollback is still to be taken back.
    StepGone,
    /// The user moved the breakpoint or took it away: it is theirs now.
    Released,
}

/// A rollback asked for, which a long History makes in the background.
#[derive(Clone, Copy, Debug)]
pub(super) struct RollingBack {
    pub(super) orig: usize,
    held: Option<usize>,
    /// The step's place without a breakpoint.
    plain: usize,
}

/// Where the step at `i` is once the breakpoint at `from` is at `to` instead.
fn renumbered(i: usize, from: Option<usize>, to: Option<usize>) -> usize {
    let plain = i - usize::from(from.is_some_and(|b| b < i));
    plain + usize::from(to.is_some_and(|b| b <= plain))
}

/// The steps but for the breakpoint, by name and kind.
fn named(ws: &Workspace) -> Vec<(String, String)> {
    let doc = &ws.session.doc;
    doc.history.iter().chain(&doc.future).filter(|h| h.kind != BREAKPOINT).map(|h| (h.label.clone(), h.kind.clone())).collect()
}

/// Where each step of `old` is in `new` after one was renamed or moved, or some were deleted or added, and which was
/// moved. The breakpoint tells steps of one name apart: it was at `was` and is at `at`.
fn places(old: &[(String, String)], new: &[(String, String)], was: usize, at: usize) -> (Vec<Option<usize>>, Option<usize>) {
    if let Some(more) = new.len().checked_sub(old.len()).filter(|n| *n > 0) {
        // New steps go in right before the breakpoint.
        return ((0..old.len()).map(|i| Some(if i < was { i } else { i + more })).collect(), None);
    }
    let fewer = old.len() - new.len();
    if fewer > 0 {
        let before = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let after = old.iter().rev().zip(new[before..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (mut next, end) = (before, new.len() - after);
        let place = |i: usize| {
            if i < before {
                return Some(i);
            }
            if i >= old.len() - after {
                return Some(i - fewer);
            }
            let j = next + new[next..end].iter().position(|k| *k == old[i])?;
            next = j + 1;
            Some(j)
        };
        return ((0..old.len()).map(place).collect(), None);
    }
    let differs = |i: &usize| old[*i] != new[*i];
    let same = (0..old.len()).map(Some).collect();
    let (Some(p), Some(q)) = ((0..old.len()).find(differs), (0..old.len()).rfind(differs)) else { return (same, None) };
    if p == q {
        return (same, None);
    }
    let down = if at == was { old[p + 1..=q] == new[p..q] } else { at < was };
    let (from, to) = if down { (p, q) } else { (q, p) };
    let place = |i: usize| match i {
        i if i == from => to,
        i if !(p..=q).contains(&i) => i,
        i if down => i - 1,
        i => i + 1,
    };
    ((0..old.len()).map(|i| Some(place(i))).collect(), Some(from))
}

impl RollingBack {
    /// Asks for the model from before `step`. None: it can't be had.
    pub(super) fn start(ws: &mut Workspace, step: usize) -> Option<Self> {
        let all = ws.session.all_steps();
        all.get(step)?;
        let held = all.iter().position(|h| h.kind == BREAKPOINT);
        let plain = step - usize::from(held.is_some_and(|b| b < step));
        let asked = ws.run("set_breakpoint", json!({ "before": plain })).is_some() || ws.working.is_some();
        asked.then_some(Self { orig: step, held, plain })
    }

    /// The rollback once it is there, the open card following its step. None: it failed or was canceled.
    pub(super) fn landed(self, ws: &mut Workspace) -> Option<RolledBack> {
        let doc = &ws.session.doc;
        if !ws.session.at_breakpoint() || doc.history.len() != self.plain {
            return None;
        }
        ws.history.editing = None;
        ws.profile_edit = None;
        ws.cut_edit = None;
        let at = RolledBack {
            step: self.plain + 1,
            orig: self.orig,
            revision: ws.session.revision,
            held: self.held,
            at: self.plain,
            steps: named(ws),
            gone: false,
        };
        at.renumber_open(ws, at.held, Some(at.at));
        Some(at)
    }
}

/// Rolls the model back to just before `step`. None: it failed, or it goes on in the background.
pub(super) fn roll_back(ws: &mut Workspace, step: usize) -> Option<RolledBack> {
    RollingBack::start(ws, step)?.landed(ws)
}

impl RolledBack {
    /// Whether the breakpoint was right before the step already.
    fn was_there(&self) -> bool {
        self.held == Some(self.at)
    }

    /// Whether the model is still rolled back.
    pub(super) fn holds(&self, ws: &Workspace) -> bool {
        !self.was_there() && ws.session.at_breakpoint() && ws.session.doc.history.len() == self.at
    }

    /// Follows the steps made, deleted, moved or renamed meanwhile, with the open card. To be asked after each change.
    pub(super) fn follow(&mut self, ws: &mut Workspace) -> Followed {
        let (steps, at) = (named(ws), ws.session.doc.history.len());
        let same = steps == self.steps;
        if !ws.session.at_breakpoint() || same && at != self.at {
            return Followed::Released;
        }
        if !same {
            let (place, moved) = places(&self.steps, &steps, self.at, at);
            // The breakpoint there was stays before the first step it held back that is still there.
            let next = |b: usize| (b..place.len()).filter(|i| Some(*i) != moved).find_map(|i| place[i]).unwrap_or(steps.len());
            let held = if self.was_there() { Some(at) } else { self.held.map(next) };
            let was = self.at;
            let row = |i: usize| place.get(renumbered(i, Some(was), None)).copied().flatten().map(|j| renumbered(j, None, Some(at)));
            ws.history.open = ws.history.open.and_then(row);
            ws.history.open_depth = ws.history.open_depth.and_then(|(i, depth)| Some((row(i)?, depth)));
            match row(self.step) {
                Some(step) => self.step = step,
                None => self.gone = true,
            }
            self.orig = renumbered(self.step, Some(at), held);
            (self.held, self.at, self.steps) = (held, at, steps);
        }
        self.gone |= self.step != self.at + 1;
        if self.gone { Followed::StepGone } else { Followed::Holds }
    }

    /// Back to the model as it was: the rollback taken back exactly, or the breakpoint put back where it was. The open
    /// card follows its step.
    pub(super) fn restore(&self, ws: &mut Workspace) {
        ws.session.selection.clear();
        if !self.was_there() && !(ws.session.revision == self.revision && ws.session.take_back_last_step()) {
            let _ = ws.run("set_breakpoint", self.held.map_or(json!({}), |b| json!({ "before": b })));
        }
        self.renumber_open(ws, Some(self.at), self.held);
        // Another step's card was opened over the rollback.
        if let Some(d) = ws.history.open_depth.as_mut().filter(|d| d.0 != self.orig) {
            d.1 = ws.session.undo_depth();
        }
    }

    /// Taking the rollback back was canceled or failed: the open card is again where its step is.
    pub(super) fn not_restored(&self, ws: &mut Workspace) {
        self.renumber_open(ws, self.held, Some(self.at));
    }

    fn renumber_open(&self, ws: &mut Workspace, from: Option<usize>, to: Option<usize>) {
        ws.history.open = ws.history.open.map(|i| renumbered(i, from, to));
        if let Some(d) = ws.history.open_depth.as_mut() {
            d.0 = renumbered(d.0, from, to);
        }
    }
}

/// A setting being picked again.
#[derive(Clone, Debug)]
pub(crate) struct PickEdit {
    at: RolledBack,
    /// The step's place in the list while rolled back (the open card's), and before and after.
    pub(crate) step: usize,
    pub(super) orig: usize,
    pub(super) slot: Slot,
    pub(crate) picks: Vec<Pick>,
    /// A turn's axis as a free line, a point on it and its direction: an origin axis (then `picks` is empty) or the
    /// sketch line in `picks`.
    pub(crate) line: Option<(DVec3, DVec3)>,
    /// Set along with the picks (Extent becoming To Object).
    extra: Map<String, Value>,
}

impl PickEdit {
    /// How many are picked: a free line alone is one.
    pub(super) fn count(&self) -> usize {
        self.picks.len().max(usize::from(self.line.is_some()))
    }

    /// Whether what's picked is the axis a turn goes about.
    pub(super) fn turns_about(&self) -> bool {
        self.slot.key == AXIS.key
    }
}

/// Starts picking one of a step's settings: the model rolls back to just before the step, its picks lit.
pub(super) fn begin(ws: &mut Workspace, step: usize, slot: Slot, extra: Map<String, Value>) {
    let all = ws.session.all_steps();
    let Some(h) = all.get(step) else { return };
    let (picks, line) = (picks(h, &slot), free_line(h, &slot));
    let mut extra = extra;
    // A circular or linear pattern repeats bodies or faces, not both: picking one lets go of the other. Result is for
    // bodies only, so faces let go of it too.
    let other: &[&str] = match (h.kind.as_str(), slot.key) {
        ("pattern_circular" | "pattern", "faces") => &["items", "result", "merge", "from"],
        ("pattern_circular" | "pattern", "items") => &["body", "faces"],
        // A Rotate Around Axis turn's axis picked again takes the place of a free one.
        ("rotate", "about") if h.entries.first().is_some_and(|e| shapecraft_engine::history::by_axis_tool(&e.params)) => {
            &["origin", "axis"]
        }
        _ => &[],
    };
    for k in other {
        extra.insert((*k).into(), Value::Null);
    }
    let Some(at) = roll_back(ws, step) else { return };
    ws.history.open = Some(at.step);
    // Sketches a feature hid show again by themselves here: the rollback shows the model as the step found it.
    ws.session.selection = picks.clone();
    ws.pick_edit = Some(PickEdit { step: at.step, orig: at.orig, at, slot, picks, line, extra });
    ws.toast(if slot.held.single() { "Click what to use instead, then Done" } else { "Click to add or remove, then Done" });
}

/// A click while picking: adds, lets go, or (a single pick) takes its place.
pub(super) fn click(ws: &mut Workspace, hit: Option<Pick>) {
    let Some(ed) = ws.pick_edit.as_mut() else { return };
    // A turn goes about a sketch line too, kept as the line it is now.
    let line = hit.filter(|_| ed.turns_about()).and_then(|p| sketch_line(&ws.session, p));
    let Some(p) = hit.and_then(|p| if line.is_some() { Some(p) } else { takes(ed.slot.held, p) }) else { return };
    ed.line = line.filter(|_| !ed.picks.contains(&p));
    if let Some(i) = ed.picks.iter().position(|x| *x == p) {
        ed.picks.remove(i);
    } else if ed.slot.held.single() {
        ed.picks = vec![p];
    } else {
        // The faces are one body's: a face of another starts over there.
        if ed.slot.held == Held::Faces && ed.picks.first().and_then(Pick::body) != p.body() {
            ed.picks.clear();
        }
        ed.picks.push(p);
    }
    let picks = ed.picks.clone();
    ws.session.selection = picks;
}

/// A click on an origin axis (its place in [`AXES`]) while a turn's axis is picked: it takes the axis's place, or lets
/// go when it is the axis already.
pub(super) fn take_world_axis(ws: &mut Workspace, i: usize) {
    let Some(ed) = ws.pick_edit.as_mut().filter(|ed| ed.turns_about()) else { return };
    let Some(line) = AXES.get(i).map(|a| (DVec3::ZERO, *a)) else { return };
    let held = ed.picks.is_empty() && ed.line == Some(line);
    ed.line = (!held).then_some(line);
    ed.picks.clear();
    ws.session.selection.clear();
}

/// Ends the picking: with `apply`, the step is rebuilt with what's picked (nothing picked keeps picking).
pub(super) fn end(ws: &mut Workspace, apply: bool) {
    let Some(ed) = ws.pick_edit.take() else { return };
    if apply && ed.count() == 0 && !ed.slot.optional {
        ws.pick_edit = Some(ed);
        ws.toast("Pick at least one");
        return;
    }
    ed.at.restore(ws);
    ws.history.open = Some(ed.orig);
    if let Some(d) = ws.history.open_depth.as_mut() {
        d.0 = ed.orig;
    }
    if apply {
        // What was picked wins over what `begin` clears.
        let mut m = ed.extra;
        match ed.line {
            Some((o, d)) => {
                m.insert(ed.slot.key.into(), Value::Null);
                m.insert("origin".into(), json!(o.to_array()));
                m.insert("axis".into(), json!(d.to_array()));
            }
            None => m.extend(params(&ed.slot, &ed.picks)),
        }
        let _ = ws.run("edit_step", json!({ "step": ed.orig, "params": m }));
    }
}

/// A chip's ×: the step goes on without that pick (all of them when `k` is past the end).
pub(super) fn drop_one(ws: &mut Workspace, step: usize, slot: Slot, k: usize) {
    if let Some(ed) = ws.pick_edit.as_mut() {
        // Another setting is being picked again: its picks aren't this chip's.
        if ed.step != step || ed.slot != slot {
            return;
        }
        ed.line = None;
        if k < ed.picks.len() {
            ed.picks.remove(k);
        } else {
            ed.picks.clear();
        }
        let picks = ed.picks.clone();
        ws.session.selection = picks;
        return;
    }
    let all = ws.session.all_steps();
    let Some(h) = all.get(step) else { return };
    let mut list = picks(h, &slot);
    if k < list.len() {
        list.remove(k);
    } else {
        list.clear();
    }
    // Nothing left to work on: pick it again instead.
    if list.is_empty() && !slot.optional {
        begin(ws, step, slot, Map::new());
        if let Some(ed) = ws.pick_edit.as_mut() {
            ed.picks.clear();
            ed.line = None;
        }
        ws.session.selection.clear();
        return;
    }
    let m = params(&slot, &list);
    let _ = ws.run("edit_step", json!({ "step": step, "params": m }));
}

/// The card closed (or a tool started) while picking: put everything back.
pub(super) fn tend(ws: &mut Workspace) {
    if ws.pick_edit.as_ref().is_some_and(|e| Some(e.step) != ws.history.open || !matches!(ws.tool, Tool::Idle)) {
        end(ws, false);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A sweep's path and a shell's faces are picked again from their cards; Escape changes nothing.
    #[test]
    fn steps_take_new_picks_from_their_cards() {
        let mut s = shapecraft_engine::Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Picks");
        s.execute("sketch", &json!({"plane": "xy"})).unwrap();
        s.execute("rectangle", &json!({"corner": [0, 0], "opposite": [20, 20]})).unwrap();
        s.execute("extrude", &json!({"sketch": s.active_sketch.unwrap().0, "region": 0, "distance": 20, "result": "new"})).unwrap();
        let body = s.doc.bodies[0].id;
        s.execute("shell", &json!({"body": body.0, "faces": [0], "thickness": 1})).unwrap();
        let step = s.all_steps().len() - 1;
        let mut ws = Workspace::new(s, crate::settings::Settings::default());
        let volume = |ws: &Workspace| ws.session.kernel.mass_props(&ws.session.doc.bodies[0].shape).unwrap().volume;
        let before = volume(&ws);
        ws.open_history_step(step);
        let faces = slots("shell")[0];
        begin(&mut ws, step, faces, Map::new());
        assert_eq!(ws.session.selection, vec![Pick::Face { body, face: 0 }]);
        assert!((volume(&ws) - 8000.0).abs() < 1e-6, "rolled back");
        ws.escape();
        assert!(ws.pick_edit.is_none() && (volume(&ws) - before).abs() < 1e-9);
        begin(&mut ws, step, faces, Map::new());
        click(&mut ws, Some(Pick::Edge { body, edge: 1 }));
        assert_eq!(ws.pick_edit.as_ref().unwrap().picks.len(), 1, "an edge isn't a face");
        click(&mut ws, Some(Pick::Face { body, face: 1 }));
        end(&mut ws, true);
        assert_eq!(ws.session.all_steps()[step].entries[0].params["faces"], json!([0, 1]));
        assert!(volume(&ws) < before - 1.0, "one more side open");
        let _ = ws.run("undo", json!({}));
        assert!((volume(&ws) - before).abs() < 1e-9);
    }

    fn rotate_step(params: Value) -> HistoryStep {
        let entry =
            shapecraft_doc::LogEntry { command: "rotate".into(), params, selection: Vec::new(), active_sketch: None, refs: Vec::new() };
        HistoryStep { label: "Rotate 01".into(), kind: "rotate".into(), entries: vec![entry], ..Default::default() }
    }

    #[test]
    fn a_turned_slot_reads_and_writes_bodies_faces_and_edges() {
        let given = json!({"items": [3], "faces": [{"body": 5, "faces": [1, 2]}], "edges": [{"body": 7, "edge": 4}], "tool": "axis"});
        let h = rotate_step(given.clone());
        let slot = step_slots(&h)[0];
        let (b3, b5, b7) = (ItemId(3), ItemId(5), ItemId(7));
        let want =
            [Pick::Body { body: b3 }, Pick::Face { body: b5, face: 1 }, Pick::Face { body: b5, face: 2 }, Pick::Edge { body: b7, edge: 4 }];
        assert_eq!(picks(&h, &slot), want);
        let m = params(&slot, &want);
        assert_eq!(m.len(), 3, "{m:?}");
        for k in ["items", "faces", "edges"] {
            assert_eq!(m[k], given[k], "{k}");
        }
        let m = params(&slot, &[Pick::Body { body: b3 }]);
        assert_eq!((m["items"].clone(), m["faces"].clone(), m["edges"].clone()), (json!([3]), json!([]), json!([])));
        assert!(!Held::Turned.single());
    }

    #[test]
    fn steps_are_found_again_after_the_list_changes() {
        let list = |s: &str| s.chars().map(|c| (c.to_string(), String::new())).collect::<Vec<_>>();
        let at = |old, new, was, now| {
            let (places, moved) = places(&list(old), &list(new), was, now);
            let text = places.iter().map(|p| p.map_or("-".to_string(), |i| i.to_string())).collect::<String>();
            (text, moved)
        };
        let none = |s: &str| (s.to_string(), None);
        // One name twice is told apart by where it is.
        assert_eq!(at("abmc", "abmmc", 2, 3), none("0134"), "added before the breakpoint");
        assert_eq!(at("abcdb", "acdb", 2, 1), none("0-123"));
        assert_eq!(at("abcdb", "abcd", 2, 2), none("0123-"));
        assert_eq!(at("abcde", "ace", 2, 1), none("0-1-2"), "a group");
        assert_eq!(at("abc", "abx", 2, 2), none("012"), "renamed");
        assert_eq!(at("abcd", "adbc", 1, 2), ("0231".into(), Some(3)));
        assert_eq!(at("abcd", "bcad", 2, 1), ("2013".into(), Some(0)));
        // Two neighbors that changed places across the breakpoint.
        assert_eq!(at("ab", "ba", 1, 2), ("10".into(), Some(1)));
        assert_eq!(at("ab", "ba", 1, 0), ("10".into(), Some(0)));
    }

    #[test]
    fn only_a_mirror_of_bodies_and_faces_has_the_to_mirror_slot() {
        let step = |params: Value, selection: &[Pick]| {
            let mut h = rotate_step(params);
            h.kind = "mirror".into();
            h.entries[0].selection = selection.to_vec();
            h
        };
        let (body, plane) = (ItemId(3), json!({ "plane": { "world": "yz" } }));
        let label = |h: &HistoryStep| step_slots(h)[0].label;
        assert_eq!(label(&step(json!({ "items": [3], "origin": [0, 0, 0], "normal": [1, 0, 0] }), &[])), "To Mirror");
        let of_selection = step(plane.clone(), &[Pick::Face { body, face: 2 }, Pick::Body { body }]);
        assert_eq!(label(&of_selection), "To Mirror");
        assert_eq!(picks(&of_selection, &step_slots(&of_selection)[0]), [Pick::Body { body }]);
        assert_eq!(label(&step(plane, &[Pick::SketchEntity { sketch: ItemId(1), entity: 0 }])), "Items", "sketch curves");
    }

    #[test]
    fn chips_go_faces_edges_then_bodies() {
        let body = ItemId(1);
        let (f1, f2, e, b) =
            (Pick::Face { body, face: 1 }, Pick::Face { body, face: 2 }, Pick::Edge { body, edge: 4 }, Pick::Body { body });
        assert_eq!(turned_order(vec![b, e, f2, f1]), [f2, f1, e, b]);
    }

    #[test]
    fn only_a_turn_by_the_axis_tool_has_the_to_rotate_slot() {
        let marked = rotate_step(json!({"items": [3], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 10, "tool": "axis"}));
        let plain = rotate_step(json!({"items": [3], "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 10}));
        assert_eq!(step_slots(&marked)[0].label, "To Rotate");
        assert_eq!(step_slots(&plain)[0].label, "Items");
    }
}
