//! 3D Mirror's state: the bodies and faces to mirror, the plane they are mirrored across, and the command they make.

use glam::DVec3;
use serde_json::{Map, Value, json};
use shapecraft_doc::{ItemId, Pick, SketchEntity, TopoRef};
use shapecraft_engine::Session;

use super::AXES;
use crate::workspace::step_picks;

/// The origin planes as the command names them, numbered as [`MirrorPlane::World`] is.
const WORLD: [&str; 3] = ["yz", "xz", "xy"];

/// What 3D Mirror mirrors across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MirrorPlane {
    /// An origin plane by the axis it is square to, as Mirror's squares are numbered: 0 YZ, 1 XZ, 2 XY.
    World(usize),
    Plane(ItemId),
    Face {
        body: ItemId,
        face: u32,
    },
    /// A straight sketch line: the plane through it square to its sketch, worked out when it is picked.
    Line {
        sketch: ItemId,
        entity: u32,
        origin: DVec3,
        normal: DVec3,
    },
    /// A saved step's plane that is no item: a point on it and its normal.
    Free {
        origin: DVec3,
        normal: DVec3,
    },
}

impl MirrorPlane {
    /// The plane a `mirror` with these parameters goes across. A point and a normal that are an origin plane's are that.
    pub fn of_params(params: &Value) -> Option<Self> {
        let Some(v) = params.get("plane").filter(|v| !v.is_null()) else {
            let vector = |k| {
                let v: [f64; 3] = serde_json::from_value(params.get(k)?.clone()).ok()?;
                Some(DVec3::from(v)).filter(|v| v.is_finite())
            };
            let (origin, normal) = (vector("origin")?, vector("normal")?);
            let axis = normal.try_normalize()?.abs();
            let world = AXES.iter().position(|a| *a == axis).filter(|_| origin == DVec3::ZERO);
            return Some(world.map_or(Self::Free { origin, normal }, Self::World));
        };
        let id = |k| v.get(k).and_then(Value::as_u64);
        if let Some(name) = v.get("world").and_then(Value::as_str) {
            return WORLD.iter().position(|w| *w == name).map(Self::World);
        }
        if let Some(plane) = id("plane") {
            return Some(Self::Plane(ItemId(plane)));
        }
        Some(Self::Face { body: ItemId(id("body")?), face: u32::try_from(id("face")?).ok()? })
    }

    /// What it is called on the card.
    pub fn noun(&self) -> &'static str {
        match self {
            Self::World(_) | Self::Plane(_) | Self::Free { .. } => "plane",
            Self::Face { .. } => "face",
            Self::Line { .. } => "line",
        }
    }

    /// Where its badge sits when it wasn't clicked.
    fn spot(&self, s: &Session) -> Option<DVec3> {
        match *self {
            Self::World(_) => Some(DVec3::ZERO),
            Self::Plane(plane) => s.doc.plane(plane).map(|p| p.plane.origin),
            Self::Face { body, face } => super::badge_spot(s, Pick::Face { body, face }),
            Self::Line { origin, .. } | Self::Free { origin, .. } => Some(origin),
        }
    }

    /// The plane `p` can be: a construction plane, a flat face or a straight sketch line.
    pub fn of(s: &Session, p: Pick) -> Option<Self> {
        match p {
            Pick::Plane { plane } => Some(Self::Plane(plane)),
            Pick::Face { body, face } => {
                let b = s.doc.body(body)?;
                s.kernel.face_plane(&b.shape, face).ok().flatten().map(|_| Self::Face { body, face })
            }
            Pick::SketchEntity { sketch, entity } => {
                let sk = s.doc.sketch(sketch)?;
                let SketchEntity::Line { a, b } = sk.entities.get(entity as usize)? else { return None };
                let (origin, end) = (sk.plane.to_world(*a), sk.plane.to_world(*b));
                let normal = sk.plane.normal().cross(end - origin).try_normalize()?;
                Some(Self::Line { sketch, entity, origin, normal })
            }
            _ => None,
        }
    }
}

/// A half of 3D Mirror that clicks can be kept to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorField {
    /// To Mirror: the bodies and faces.
    Items,
    Plane,
}

/// What a click found for 3D Mirror.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MirrorHit {
    /// An origin square, numbered as [`MirrorPlane::World`] is.
    World(usize),
    Pick(Pick),
}

/// 3D Mirror: the bodies and faces to mirror and the plane to mirror them across, either picked first. The copy is a
/// preview until Done.
#[derive(Clone, Debug)]
pub struct BodyMirrorTool {
    /// Bodies and faces to mirror, in the order picked, each with where its badge sits.
    pub picks: Vec<(Pick, DVec3)>,
    /// The plane, with where its badge sits.
    pub plane: Option<(MirrorPlane, DVec3)>,
    /// Keep Original.
    pub keep: bool,
    /// The origin square under the pointer.
    pub hovered: Option<usize>,
    /// The model's content revision the picks and the preview were last checked against.
    pub revision: u64,
    /// The half clicks pick for; None: either.
    pub field: Option<MirrorField>,
    /// The plane from before the last click, with where its badge sat.
    pub plane_before: Option<(MirrorPlane, DVec3)>,
    /// The last click let go through a badge: a double-click it starts does nothing more.
    pub from_badge: bool,
    /// The refusal last shown, until a half is let go or a preview works again.
    pub refused: Option<String>,
    /// What the faces picked look like, by which they are found again when the model changes and numbers them afresh.
    pub looks: Vec<TopoRef>,
    /// While a field of a saved step is edited ([`Self::field`] says which): the step as it is.
    pub edit: Option<Box<BodyMirrorTool>>,
}

impl BodyMirrorTool {
    /// The bodies and faces selected are what is mirrored, a construction plane on its own is the plane. Never fails:
    /// with nothing usable selected, both halves are empty. Edges and curves are left out.
    pub fn from_selection(s: &Session) -> Self {
        let mut picks = super::selected_picks(s);
        let whole: Vec<ItemId> = picks.iter().filter_map(|(p, _)| if let Pick::Body { body } = *p { Some(body) } else { None }).collect();
        picks.retain(|(p, _)| match p {
            Pick::Body { .. } => true,
            Pick::Face { body, .. } => !whole.contains(body),
            _ => false,
        });
        let plane = match s.selection[..] {
            [Pick::Plane { plane }] => s.doc.plane(plane).map(|p| (MirrorPlane::Plane(plane), p.plane.origin)),
            _ => None,
        };
        let mut t = Self {
            picks,
            plane,
            keep: true,
            hovered: None,
            revision: s.content_revision,
            field: None,
            plane_before: None,
            from_badge: false,
            refused: None,
            looks: Vec::new(),
            edit: None,
        };
        t.note_faces(s);
        t
    }

    /// A saved step's bodies and faces, plane and Keep Original, as far as the model has them, to edit it. `s`: the model
    /// from before the step; `selection`: what was selected when it ran.
    pub fn from_step(s: &Session, params: &Value, selection: &[Pick]) -> Self {
        let picks = step_picks::turned(params, selection);
        let named: Vec<Pick> = picks.into_iter().filter(|p| !matches!(p, Pick::Edge { .. })).collect();
        let t = Self {
            picks: named.iter().filter_map(|p| Some((*p, super::badge_spot(s, *p)?))).collect(),
            plane: MirrorPlane::of_params(params).and_then(|p| Some((p, p.spot(s)?))),
            keep: params.get("copy").and_then(Value::as_bool).unwrap_or(true),
            hovered: None,
            revision: s.content_revision,
            field: None,
            plane_before: None,
            from_badge: false,
            refused: None,
            looks: Vec::new(),
            edit: None,
        };
        // The step as it is names those the model has lost too: a Done takes them out.
        let was = Self { picks: named.into_iter().map(|p| (p, DVec3::ZERO)).collect(), ..t.clone() };
        let mut t = Self { edit: Some(Box::new(was)), ..t };
        t.note_faces(s);
        t
    }

    /// The parameters that make a step that is `was` what this is. Only what differs is in them, so anything else in the
    /// step stays as it was given.
    pub fn changes(&self, was: &Self) -> Map<String, Value> {
        let mut m = Map::new();
        if self.picks.len() != was.picks.len() || !self.picks.iter().all(|(p, _)| was.has(*p)) {
            m.extend(Self::pick_params(&self.selection()));
        }
        if let Some((plane, _)) = self.plane.filter(|(p, _)| was.plane.is_none_or(|(q, _)| q != *p)) {
            let mut given = Self::plane_params(&plane);
            // The other way to give a plane goes.
            m.extend(["plane", "origin", "normal"].map(|k| (k.to_string(), given.remove(k).unwrap_or(Value::Null))));
        }
        if self.keep != was.keep {
            m.insert("copy".into(), json!(self.keep));
        }
        m
    }

    /// The command that mirrors, once both halves are picked.
    pub fn request(&self) -> Option<(&'static str, Value)> {
        let (plane, _) = self.plane.as_ref().filter(|_| !self.picks.is_empty())?;
        let mut params = Self::plane_params(plane);
        params.extend(Self::pick_params(&self.selection()));
        params.insert("copy".into(), json!(self.keep));
        Some(("mirror", Value::Object(params)))
    }

    /// The plane as the command takes it: a sketch line or a free plane as a point and a normal, anything else by name.
    pub fn plane_params(p: &MirrorPlane) -> Map<String, Value> {
        let plane = match *p {
            MirrorPlane::World(i) => {
                let name = WORLD[i.min(2)];
                json!({ "world": name })
            }
            MirrorPlane::Plane(plane) => json!({ "plane": plane.0 }),
            MirrorPlane::Face { body, face } => json!({ "body": body.0, "face": face }),
            MirrorPlane::Line { origin, normal, .. } | MirrorPlane::Free { origin, normal } => {
                return Map::from_iter([("origin".into(), json!(origin.to_array())), ("normal".into(), json!(normal.to_array()))]);
            }
        };
        Map::from_iter([("plane".into(), plane)])
    }

    /// The bodies ("items") and the faces by body ("faces") to mirror, both always there.
    pub fn pick_params(picks: &[Pick]) -> Map<String, Value> {
        let mut items: Vec<u64> = Vec::new();
        let mut faces: Vec<(ItemId, Vec<u32>)> = Vec::new();
        for p in picks {
            match *p {
                Pick::Body { body } => items.push(body.0),
                Pick::Face { body, face } => match faces.iter_mut().find(|(b, _)| *b == body) {
                    Some((_, list)) => list.push(face),
                    None => faces.push((body, vec![face])),
                },
                _ => {}
            }
        }
        let faces: Vec<Value> = faces.into_iter().map(|(b, list)| json!({ "body": b.0, "faces": list })).collect();
        Map::from_iter([("items".into(), json!(items)), ("faces".into(), json!(faces))])
    }

    /// The bodies mirrored whole.
    pub fn bodies(&self) -> impl Iterator<Item = ItemId> {
        self.picks.iter().filter_map(|(p, _)| if let Pick::Body { body } = *p { Some(body) } else { None })
    }

    fn has(&self, p: Pick) -> bool {
        self.picks.iter().any(|(q, _)| *q == p)
    }

    /// Before anything a click does: a double-click it starts goes back to the plane there is now.
    pub fn start_click(&mut self) {
        self.plane_before = self.plane;
        self.from_badge = false;
    }

    /// A click on `hit` at `at`, where its badge then sits. A face joins what is mirrored, or leaves it; with something
    /// to mirror and no plane yet, a flat one is the plane. Edges and curves other than straight lines do nothing.
    pub fn click(&mut self, s: &Session, hit: MirrorHit, at: DVec3) {
        let plane = match hit {
            MirrorHit::World(i) => Some(MirrorPlane::World(i)),
            MirrorHit::Pick(p) => MirrorPlane::of(s, p),
        };
        match hit {
            MirrorHit::Pick(p @ (Pick::Body { body } | Pick::Face { body, .. })) if self.field != Some(MirrorField::Plane) => {
                let as_plane = plane.filter(|plane| {
                    self.field.is_none()
                        && !self.picks.is_empty()
                        && self.plane.map_or_else(|| !self.has(p), |(current, _)| current == *plane)
                });
                let whole = Pick::Body { body };
                if let Some(plane) = as_plane {
                    self.toggle_plane(plane, at);
                } else if self.has(whole) {
                    self.let_go(Some(whole));
                } else if p == whole {
                    self.take_body(body, at);
                } else if self.has(p) {
                    self.let_go(Some(p));
                } else {
                    self.picks.push((p, at));
                }
            }
            _ if self.field != Some(MirrorField::Items) => {
                if let Some(plane) = plane {
                    self.toggle_plane(plane, at);
                }
            }
            _ => {}
        }
    }

    /// `plane` takes the place of any other; the current one again lets go.
    fn toggle_plane(&mut self, plane: MirrorPlane, at: DVec3) {
        self.plane = if self.plane.is_some_and(|(p, _)| p == plane) { None } else { Some((plane, at)) };
    }

    /// The second click of a double-click on a body: it joins whole, and the plane is again the one from before the first
    /// click. While clicks pick the plane it does nothing.
    pub fn double_click(&mut self, body: ItemId, at: DVec3) {
        if self.field != Some(MirrorField::Plane) {
            self.plane = self.plane_before;
            self.take_body(body, at);
        }
    }

    /// The body joins whole, unless it is in already, and its single faces leave.
    pub fn take_body(&mut self, body: ItemId, at: DVec3) {
        let whole = Pick::Body { body };
        if !self.has(whole) {
            self.picks.retain(|(p, _)| p.body() != Some(body));
            self.picks.push((whole, at));
        }
    }

    /// Lets go of one pick; None: of the plane.
    pub fn let_go(&mut self, pick: Option<Pick>) {
        match pick {
            Some(pick) => self.picks.retain(|(p, _)| *p != pick),
            None => self.plane = None,
        }
    }

    /// The faces picked, and the plane's.
    fn faces(&self) -> impl Iterator<Item = (ItemId, u32)> {
        let picked = self.picks.iter().filter_map(|(p, _)| if let Pick::Face { body, face } = *p { Some((body, face)) } else { None });
        let planes = [self.plane, self.plane_before].into_iter().flatten();
        picked.chain(planes.filter_map(|(p, _)| if let MirrorPlane::Face { body, face } = p { Some((body, face)) } else { None }))
    }

    /// Takes note of what the faces picked look like in `s`, the model they were picked in.
    pub fn note_faces(&mut self, s: &Session) {
        let faces: Vec<_> = self.faces().chain(self.edit.iter().flat_map(|was| was.faces())).collect();
        for (body, face) in faces {
            if !self.looks.iter().any(|r| (r.body, r.index) == (body, face)) {
                self.looks.extend(s.face_look(body, face));
            }
        }
    }

    /// Gives the faces picked the numbers they have in the changed model `s`, and the step being edited those it will be
    /// rebuilt with. A pick that isn't found goes.
    fn follow_faces(&mut self, s: &Session) {
        let now: Vec<_> = std::mem::take(&mut self.looks).into_iter().map(|r| (r.body, r.index, s.face_now(&r))).collect();
        let find = |body: ItemId, face: u32| now.iter().find(|n| (n.0, n.1) == (body, face)).map_or(Some(face), |n| n.2);
        self.renumber(find);
        if let Some(was) = &mut self.edit {
            was.renumber(|body, face| find(body, face).or(Some(face)));
        }
        self.note_faces(s);
    }

    fn renumber(&mut self, find: impl Fn(ItemId, u32) -> Option<u32>) {
        let mut picks: Vec<(Pick, DVec3)> = Vec::with_capacity(self.picks.len());
        for (p, at) in self.picks.drain(..) {
            let p = match p {
                Pick::Face { body, face } => find(body, face).map(|face| Pick::Face { body, face }),
                p => Some(p),
            };
            // Two faces that are one now are picked once.
            picks.extend(p.filter(|p| !picks.iter().any(|(q, _)| q == p)).map(|p| (p, at)));
        }
        self.picks = picks;
        for plane in [&mut self.plane, &mut self.plane_before] {
            *plane = plane.and_then(|(p, at)| match p {
                MirrorPlane::Face { body, face } => find(body, face).map(|face| (MirrorPlane::Face { body, face }, at)),
                p => Some((p, at)),
            });
        }
    }

    /// After the model changed: the faces picked are the same ones, whatever their numbers are now, and what the model no
    /// longer has goes.
    pub fn keep_existing(&mut self, s: &Session) {
        self.follow_faces(s);
        let has_face = |body: ItemId, face: u32| s.doc.body(body).is_some_and(|b| s.kernel.face_count(&b.shape).is_ok_and(|n| face < n));
        self.picks.retain(|(p, _)| match *p {
            Pick::Face { body, face } => has_face(body, face),
            p => p.body().is_some_and(|body| s.doc.body(body).is_some()),
        });
        self.plane = self.plane.filter(|(p, _)| match *p {
            MirrorPlane::World(_) | MirrorPlane::Free { .. } => true,
            MirrorPlane::Plane(plane) => s.doc.plane(plane).is_some(),
            MirrorPlane::Face { body, face } => has_face(body, face),
            MirrorPlane::Line { sketch, entity, .. } => s.doc.sketch(sketch).is_some_and(|sk| sk.entities.get(entity as usize).is_some()),
        });
    }

    /// What the plane is called on the card.
    pub fn plane_noun(&self) -> Option<&'static str> {
        self.plane.map(|(p, _)| p.noun())
    }

    /// What is mirrored, as picks.
    pub fn selection(&self) -> Vec<Pick> {
        self.picks.iter().map(|(p, _)| *p).collect()
    }

    /// Whether this half of a saved step is the one being edited.
    pub fn edits(&self, field: MirrorField) -> bool {
        self.edit.is_some() && self.field == Some(field)
    }

    /// What is selected meanwhile: what is mirrored, but nothing while a step's plane is edited.
    pub fn selected(&self) -> Vec<Pick> {
        if self.edits(MirrorField::Plane) { Vec::new() } else { self.selection() }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn tool(picks: &[Pick], plane: Option<MirrorPlane>) -> BodyMirrorTool {
        BodyMirrorTool {
            picks: picks.iter().map(|p| (*p, DVec3::ZERO)).collect(),
            plane: plane.map(|p| (p, DVec3::ZERO)),
            keep: true,
            hovered: None,
            revision: 0,
            field: None,
            plane_before: None,
            from_badge: false,
            refused: None,
            looks: Vec::new(),
            edit: None,
        }
    }

    /// Two blocks and a construction plane.
    fn session() -> Session {
        let mut s = Session::new(Arc::new(shapecraft_kernel_occt::OcctKernel::new()), "Mirror");
        for x in [5.0, 25.0] {
            s.execute("sketch", &json!({ "plane": "xy" })).unwrap();
            s.execute("rectangle", &json!({ "corner": [x, 5.0], "opposite": [x + 10.0, 15.0] })).unwrap();
            let sketch = s.active_sketch.unwrap().0;
            s.execute("extrude", &json!({ "sketch": sketch, "region": 0, "distance": 10 })).unwrap();
        }
        s.execute("offset_plane", &json!({ "from": "yz", "distance": -5 })).unwrap();
        s.selection.clear();
        s
    }

    #[test]
    fn the_request_names_bodies_faces_and_the_plane() {
        let (a, b) = (ItemId(4), ItemId(7));
        let picks = [Pick::Body { body: a }, Pick::Face { body: b, face: 1 }, Pick::Face { body: b, face: 2 }];
        let ask = |plane| tool(&picks, Some(plane)).request().unwrap();
        assert_eq!(
            ask(MirrorPlane::World(2)),
            ("mirror", json!({ "plane": { "world": "xy" }, "items": [4], "faces": [{ "body": 7, "faces": [1, 2] }], "copy": true }))
        );
        assert_eq!(ask(MirrorPlane::World(0)).1["plane"], json!({ "world": "yz" }));
        assert_eq!(ask(MirrorPlane::World(1)).1["plane"], json!({ "world": "xz" }));
        assert_eq!(ask(MirrorPlane::Plane(ItemId(9))).1["plane"], json!({ "plane": 9 }));
        assert_eq!(ask(MirrorPlane::Face { body: a, face: 3 }).1["plane"], json!({ "body": 4, "face": 3 }));
        let line = MirrorPlane::Line { sketch: ItemId(1), entity: 0, origin: DVec3::new(1.0, 2.0, 3.0), normal: DVec3::X };
        let (_, v) = ask(line);
        assert_eq!((&v["origin"], &v["normal"]), (&json!([1.0, 2.0, 3.0]), &json!([1.0, 0.0, 0.0])));
        assert!(v.get("plane").is_none(), "{v}");
        let off = BodyMirrorTool { keep: false, ..tool(&picks, Some(MirrorPlane::World(0))) };
        assert_eq!(off.request().unwrap().1["copy"], json!(false));
        assert!(tool(&picks, None).request().is_none());
        assert!(tool(&[], Some(MirrorPlane::World(0))).request().is_none());
    }

    #[test]
    fn a_steps_plane_is_read_as_it_was_given() {
        let id = ItemId(4);
        for plane in [MirrorPlane::World(0), MirrorPlane::World(1), MirrorPlane::World(2), MirrorPlane::Plane(id)] {
            assert_eq!(MirrorPlane::of_params(&Value::Object(BodyMirrorTool::plane_params(&plane))), Some(plane));
        }
        let face = MirrorPlane::Face { body: id, face: 3 };
        assert_eq!(MirrorPlane::of_params(&json!({ "plane": { "body": 4, "face": 3 } })), Some(face));
        let free = |origin: [f64; 3], normal: [f64; 3]| MirrorPlane::of_params(&json!({ "origin": origin, "normal": normal }));
        assert_eq!(free([0.0; 3], [0.0, -2.0, 0.0]), Some(MirrorPlane::World(1)), "an origin plane, either way round");
        let bare = MirrorPlane::Free { origin: DVec3::X * 5.0, normal: DVec3::X };
        assert_eq!(free([5.0, 0.0, 0.0], [1.0, 0.0, 0.0]), Some(bare));
        assert_eq!(bare.noun(), "plane");
        assert_eq!(free([0.0; 3], [0.0; 3]), None);
        for bad in
            [json!({}), json!({ "origin": [0, 0], "normal": [1, 0, 0] }), json!({ "plane": 3 }), json!({ "plane": { "world": "up" } })]
        {
            assert_eq!(MirrorPlane::of_params(&bad), None, "{bad}");
        }
    }

    #[test]
    fn only_what_differs_changes_a_step() {
        let (a, b) = (Pick::Body { body: ItemId(4) }, Pick::Face { body: ItemId(7), face: 1 });
        let bare = MirrorPlane::Free { origin: DVec3::X, normal: DVec3::X };
        let was = tool(&[a, b], Some(bare));
        assert!(tool(&[b, a], Some(bare)).changes(&was).is_empty(), "the order says nothing");
        assert_eq!(Value::Object(tool(&[b], Some(bare)).changes(&was)), json!({ "items": [], "faces": [{ "body": 7, "faces": [1] }] }));
        let named = tool(&[a, b], Some(MirrorPlane::World(2)));
        assert_eq!(Value::Object(named.changes(&was)), json!({ "plane": { "world": "xy" }, "origin": null, "normal": null }));
        assert_eq!(Value::Object(was.changes(&named)), json!({ "plane": null, "origin": [1.0, 0.0, 0.0], "normal": [1.0, 0.0, 0.0] }));
        let off = BodyMirrorTool { keep: false, ..was.clone() };
        assert_eq!(Value::Object(off.changes(&was)), json!({ "copy": false }));
    }

    #[test]
    fn it_starts_with_the_bodies_and_faces_selected() {
        let mut s = session();
        let (a, b) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
        let (face, body) = (Pick::Face { body: a, face: 0 }, Pick::Body { body: b });
        s.selection = vec![face, Pick::Edge { body: a, edge: 0 }, body];
        let t = BodyMirrorTool::from_selection(&s);
        assert_eq!(t.selection(), [face, body]);
        assert!(t.plane.is_none() && t.keep, "{t:?}");

        let plane = s.doc.planes[0].id;
        s.selection = vec![Pick::Plane { plane }];
        let t = BodyMirrorTool::from_selection(&s);
        assert_eq!(t.plane, Some((MirrorPlane::Plane(plane), s.doc.planes[0].plane.origin)));
        assert!(t.picks.is_empty(), "{t:?}");

        s.selection.clear();
        let t = BodyMirrorTool::from_selection(&s);
        assert!(t.picks.is_empty() && t.plane.is_none(), "{t:?}");
    }

    #[test]
    fn a_face_of_a_body_selected_whole_is_left_out() {
        let mut s = session();
        let (a, b) = (s.doc.bodies[0].id, s.doc.bodies[1].id);
        let other = Pick::Face { body: b, face: 0 };
        s.selection = vec![Pick::Face { body: a, face: 0 }, Pick::Body { body: a }, other];
        assert_eq!(BodyMirrorTool::from_selection(&s).selection(), [Pick::Body { body: a }, other]);
    }

    #[test]
    fn picks_and_a_plane_that_are_gone_are_let_go() {
        let s = session();
        let (body, sketch, gone) = (s.doc.bodies[0].id, s.doc.sketches[0].id, ItemId(999));
        let kept = [Pick::Body { body }, Pick::Face { body, face: 5 }];
        let lost = [Pick::Body { body: gone }, Pick::Face { body, face: 6 }, Pick::Face { body: gone, face: 0 }];
        let line = |sketch, entity| MirrorPlane::Line { sketch, entity, origin: DVec3::ZERO, normal: DVec3::X };
        for (plane, stays) in [
            (MirrorPlane::World(0), true),
            (MirrorPlane::Plane(s.doc.planes[0].id), true),
            (MirrorPlane::Plane(gone), false),
            (MirrorPlane::Face { body, face: 5 }, true),
            (MirrorPlane::Face { body, face: 6 }, false),
            (line(sketch, 0), true),
            (line(sketch, 99), false),
            (line(gone, 0), false),
        ] {
            let mut t = tool(&[&kept[..], &lost[..]].concat(), Some(plane));
            t.keep_existing(&s);
            assert_eq!((t.selection(), t.plane.is_some()), (kept.to_vec(), stays), "{plane:?}");
        }
    }

    /// The two blocks, a cylinder, and a sketch with a line, a circle and an arc.
    fn with_cylinder() -> Session {
        let mut s = session();
        s.execute("sketch", &json!({ "plane": "xy" })).unwrap();
        s.execute("circle", &json!({ "center": [50, 10], "radius": 5 })).unwrap();
        let sketch = s.active_sketch.unwrap().0;
        s.execute("extrude", &json!({ "sketch": sketch, "region": 0, "distance": 10 })).unwrap();
        s.execute("sketch", &json!({ "plane": "xy" })).unwrap();
        s.execute("line", &json!({ "a": [70, 0], "b": [70, 20] })).unwrap();
        s.execute("circle", &json!({ "center": [90, 10], "radius": 5 })).unwrap();
        s.execute("arc", &json!({ "a": [100, 0], "mid": [105, 5], "b": [100, 10] })).unwrap();
        s.active_sketch = None;
        s.selection.clear();
        s
    }

    const AT: DVec3 = DVec3::new(1.0, 2.0, 3.0);

    fn body(s: &Session, k: usize) -> Pick {
        Pick::Body { body: s.doc.bodies[k].id }
    }

    /// A face of body `k`: its first flat one, or its first round one.
    fn face(s: &Session, k: usize, flat: bool) -> Pick {
        let b = &s.doc.bodies[k];
        let is = |f: &u32| s.kernel.face_plane(&b.shape, *f).unwrap().is_some() == flat;
        Pick::Face { body: b.id, face: (0..s.kernel.face_count(&b.shape).unwrap()).find(is).unwrap() }
    }

    fn across(p: Pick) -> MirrorPlane {
        let Pick::Face { body, face } = p else { panic!("{p:?}") };
        MirrorPlane::Face { body, face }
    }

    fn state(t: &BodyMirrorTool) -> (Vec<Pick>, Option<MirrorPlane>) {
        (t.selection(), t.plane.map(|p| p.0))
    }

    /// The tool as it stands after a click on this.
    fn clicked(t: &mut BodyMirrorTool, s: &Session, p: Pick) -> (Vec<Pick>, Option<MirrorPlane>) {
        t.start_click();
        t.click(s, MirrorHit::Pick(p), AT);
        state(t)
    }

    #[test]
    fn any_plane_takes_the_place_of_the_last() {
        let s = with_cylinder();
        let plane = s.doc.planes[0].id;
        let made = MirrorPlane::Plane(plane);
        for picks in [vec![], vec![body(&s, 0)]] {
            let mut t = tool(&picks, Some(MirrorPlane::World(0)));
            t.click(&s, MirrorHit::World(2), AT);
            assert_eq!((state(&t), t.plane.unwrap().1), ((picks.clone(), Some(MirrorPlane::World(2))), AT));
            t.click(&s, MirrorHit::World(2), AT);
            assert_eq!(state(&t), (picks.clone(), None));
            t.click(&s, MirrorHit::World(0), AT);
            assert_eq!(clicked(&mut t, &s, Pick::Plane { plane }), (picks.clone(), Some(made)));
            assert_eq!(clicked(&mut t, &s, Pick::Plane { plane }), (picks, None));
        }
    }

    #[test]
    fn a_sketch_line_is_the_plane() {
        let s = with_cylinder();
        let sketch = s.doc.sketches.last().unwrap().id;
        let picks = vec![body(&s, 0)];
        let mut t = tool(&picks, None);
        let (_, plane) = clicked(&mut t, &s, Pick::SketchEntity { sketch, entity: 0 });
        let Some(MirrorPlane::Line { origin, normal, .. }) = plane else { panic!("{plane:?}") };
        assert_eq!((origin.x, origin.z, normal.abs()), (70.0, 0.0, DVec3::X));
        for entity in [1, 2] {
            assert_eq!(clicked(&mut t, &s, Pick::SketchEntity { sketch, entity }), (picks.clone(), plane), "curve {entity}");
        }
        assert_eq!(clicked(&mut t, &s, Pick::SketchEntity { sketch, entity: 0 }), (picks, None));
    }

    #[test]
    fn the_first_face_is_what_is_mirrored() {
        let s = with_cylinder();
        let top = face(&s, 0, true);
        // Also when the plane came first, and is that very face.
        for plane in [None, Some(MirrorPlane::World(0)), Some(across(top))] {
            let mut t = tool(&[], plane);
            assert_eq!(clicked(&mut t, &s, top), (vec![top], plane));
            assert_eq!(t.picks[0].1, AT, "its badge is where it was clicked");
        }
    }

    #[test]
    fn the_next_flat_face_is_the_plane() {
        let s = with_cylinder();
        let picks = vec![body(&s, 0)];
        for flat in [face(&s, 0, true), face(&s, 1, true)] {
            let mut t = tool(&picks, None);
            assert_eq!(clicked(&mut t, &s, flat), (picks.clone(), Some(across(flat))));
            assert_eq!(t.plane.unwrap().1, AT);
        }
    }

    #[test]
    fn a_picked_flat_face_clicked_again_leaves() {
        let s = with_cylinder();
        let flat = face(&s, 0, true);
        assert_eq!(clicked(&mut tool(&[flat], None), &s, flat), (vec![], None));
    }

    #[test]
    fn a_round_face_never_is_the_plane() {
        let s = with_cylinder();
        let (block, side) = (body(&s, 0), face(&s, 2, false));
        let mut t = tool(&[block], None);
        assert_eq!(clicked(&mut t, &s, side), (vec![block, side], None));
        assert_eq!(clicked(&mut t, &s, side), (vec![block], None));
    }

    #[test]
    fn with_both_picked_faces_join_and_leave() {
        let s = with_cylinder();
        let (block, plane) = (body(&s, 0), Some(MirrorPlane::World(0)));
        for other in [face(&s, 1, true), face(&s, 2, false)] {
            let mut t = tool(&[block], plane);
            assert_eq!(clicked(&mut t, &s, other), (vec![block, other], plane));
            assert_eq!(clicked(&mut t, &s, other), (vec![block], plane));
        }
    }

    #[test]
    fn the_plane_face_clicked_again_lets_go() {
        let s = with_cylinder();
        let flat = face(&s, 0, true);
        // Its body picked whole stays too.
        for picked in [body(&s, 0), body(&s, 1), face(&s, 2, false)] {
            assert_eq!(clicked(&mut tool(&[picked], Some(across(flat))), &s, flat), (vec![picked], None));
        }
    }

    #[test]
    fn a_face_of_a_whole_body_takes_it_out() {
        let s = with_cylinder();
        let (block, cylinder) = (body(&s, 0), body(&s, 2));
        let both = [block, cylinder];
        let plane = Some(MirrorPlane::World(0));
        assert_eq!(clicked(&mut tool(&both, plane), &s, face(&s, 0, true)), (vec![cylinder], plane));
        assert_eq!(clicked(&mut tool(&both, plane), &s, face(&s, 2, false)), (vec![block], plane));
        assert_eq!(clicked(&mut tool(&both, None), &s, face(&s, 2, false)), (vec![block], None), "a round face, no plane yet");
    }

    #[test]
    fn edges_do_nothing() {
        let s = with_cylinder();
        let edge = Pick::Edge { body: s.doc.bodies[0].id, edge: 0 };
        for picks in [vec![], vec![body(&s, 0)], vec![face(&s, 0, true)]] {
            for plane in [None, Some(MirrorPlane::World(0)), Some(across(face(&s, 0, true)))] {
                for field in [None, Some(MirrorField::Items), Some(MirrorField::Plane)] {
                    let mut t = BodyMirrorTool { field, ..tool(&picks, plane) };
                    assert_eq!(clicked(&mut t, &s, edge), (picks.clone(), plane), "{field:?}");
                }
            }
        }
    }

    /// With picking kept to bodies, a click finds the body itself.
    #[test]
    fn a_body_clicked_whole_joins_and_leaves() {
        let s = with_cylinder();
        let (block, other) = (body(&s, 0), body(&s, 1));
        for plane in [None, Some(MirrorPlane::World(0))] {
            let mut t = tool(&[other, face(&s, 0, true)], plane);
            assert_eq!(clicked(&mut t, &s, block), (vec![other, block], plane), "its faces leave");
            assert_eq!(clicked(&mut t, &s, block), (vec![other], plane));
        }
        let mut t = BodyMirrorTool { field: Some(MirrorField::Plane), ..tool(&[other], None) };
        assert_eq!(clicked(&mut t, &s, block), (vec![other], None));
        assert_eq!(clicked(&mut t, &s, other), (vec![other], None));
    }

    #[test]
    fn the_chosen_field_takes_only_its_own() {
        let s = with_cylinder();
        let (block, flat, side) = (body(&s, 0), face(&s, 1, true), face(&s, 2, false));
        let line = Pick::SketchEntity { sketch: s.doc.sketches.last().unwrap().id, entity: 0 };
        let made = Pick::Plane { plane: s.doc.planes[0].id };

        let mut t = BodyMirrorTool { field: Some(MirrorField::Items), ..tool(&[block], None) };
        assert_eq!(clicked(&mut t, &s, flat), (vec![block, flat], None));
        t.click(&s, MirrorHit::World(0), AT);
        assert_eq!(clicked(&mut t, &s, line), (vec![block, flat], None));
        assert_eq!(clicked(&mut t, &s, made), (vec![block, flat], None));
        assert_eq!(clicked(&mut t, &s, face(&s, 0, true)), (vec![flat], None), "a face of the whole body takes it out");
        t.plane = Some((across(flat), AT));
        assert_eq!(clicked(&mut t, &s, flat), (vec![], Some(across(flat))), "the plane stays");

        let first = Some(MirrorPlane::World(0));
        let mut t = BodyMirrorTool { field: Some(MirrorField::Plane), ..tool(&[block, flat], first) };
        assert_eq!(clicked(&mut t, &s, side), (vec![block, flat], first));
        assert_eq!(clicked(&mut t, &s, flat), (vec![block, flat], Some(across(flat))), "a picked face too");
        assert_eq!(clicked(&mut t, &s, flat), (vec![block, flat], None));
        let mut t = BodyMirrorTool { field: Some(MirrorField::Plane), ..tool(&[], None) };
        assert_eq!(clicked(&mut t, &s, flat), (vec![], Some(across(flat))), "with nothing to mirror yet");
    }

    /// Each start, clicked and then double-clicked on a face: the whole body is in, its faces out, and the plane is
    /// the one from before, its badge where it was.
    #[test]
    fn a_double_click_takes_the_whole_body() {
        let s = with_cylinder();
        let (block, other, flat) = (body(&s, 0), body(&s, 1), face(&s, 0, true));
        let Pick::Face { body: id, .. } = flat else { panic!("{flat:?}") };
        let (world, own) = (Some(MirrorPlane::World(0)), Some(across(flat)));
        for (picks, plane, want) in [
            (vec![], None, (vec![block], None)),
            (vec![], world, (vec![block], world)),
            (vec![], own, (vec![block], own)),
            (vec![other], None, (vec![other, block], None)),
            (vec![other], world, (vec![other, block], world)),
            (vec![other], own, (vec![other, block], own)),
            (vec![block], own, (vec![block], own)),
            (vec![flat], None, (vec![block], None)),
            (vec![block], None, (vec![block], None)),
            (vec![block], world, (vec![block], world)),
        ] {
            let mut t = tool(&picks, plane);
            clicked(&mut t, &s, flat);
            t.double_click(id, AT);
            assert_eq!(state(&t), want, "from {picks:?} and {plane:?}");
            assert!(t.plane.is_none_or(|(_, at)| at == DVec3::ZERO), "from {picks:?} and {plane:?}");
        }
        // A round face.
        let (cylinder, side) = (body(&s, 2), face(&s, 2, false));
        let Pick::Face { body: round, .. } = side else { panic!("{side:?}") };
        for (picks, plane, want) in [
            (vec![], None, vec![cylinder]),
            (vec![other], None, vec![other, cylinder]),
            (vec![other, side], world, vec![other, cylinder]),
            (vec![cylinder], own, vec![cylinder]),
        ] {
            let mut t = tool(&picks, plane);
            clicked(&mut t, &s, side);
            t.double_click(round, AT);
            assert_eq!(state(&t), (want, plane), "from {picks:?} and {plane:?}");
        }
        // The plane there before stays while clicks pick what is mirrored.
        let mut t = BodyMirrorTool { field: Some(MirrorField::Items), ..tool(&[flat], own) };
        clicked(&mut t, &s, flat);
        t.double_click(id, AT);
        assert_eq!(state(&t), (vec![block], own));
        // Clicks picking the plane: the second one does nothing more.
        let mut t = BodyMirrorTool { field: Some(MirrorField::Plane), ..tool(&[other], None) };
        clicked(&mut t, &s, flat);
        t.double_click(id, AT);
        assert_eq!(state(&t), (vec![other], own));
    }
}
