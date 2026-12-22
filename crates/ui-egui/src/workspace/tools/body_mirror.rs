//! 3D Mirror's state: the bodies and faces to mirror, the plane they are mirrored across, and the command they make.

use glam::DVec3;
use serde_json::{Map, Value, json};
use shapecraft_doc::{ItemId, Pick};
use shapecraft_engine::Session;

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
        Self { picks, plane, keep: true, hovered: None }
    }

    /// The command that mirrors, once both halves are picked.
    pub fn request(&self) -> Option<(&'static str, Value)> {
        let (plane, _) = self.plane.as_ref().filter(|_| !self.picks.is_empty())?;
        let mut params = Self::plane_params(plane);
        params.extend(self.pick_params());
        params.insert("copy".into(), json!(self.keep));
        Some(("mirror", Value::Object(params)))
    }

    /// The plane as the command takes it: a sketch line as a point and a normal, anything else by name.
    pub fn plane_params(p: &MirrorPlane) -> Map<String, Value> {
        let plane = match *p {
            MirrorPlane::World(i) => {
                let name = ["yz", "xz", "xy"][i.min(2)];
                json!({ "world": name })
            }
            MirrorPlane::Plane(plane) => json!({ "plane": plane.0 }),
            MirrorPlane::Face { body, face } => json!({ "body": body.0, "face": face }),
            MirrorPlane::Line { origin, normal, .. } => {
                return Map::from_iter([("origin".into(), json!(origin.to_array())), ("normal".into(), json!(normal.to_array()))]);
            }
        };
        Map::from_iter([("plane".into(), plane)])
    }

    /// The bodies ("items") and the faces by body ("faces") to mirror, both always there.
    pub fn pick_params(&self) -> Map<String, Value> {
        let mut items: Vec<u64> = Vec::new();
        let mut faces: Vec<(ItemId, Vec<u32>)> = Vec::new();
        for (p, _) in &self.picks {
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

    /// What is mirrored, as picks for the selection.
    pub fn selection(&self) -> Vec<Pick> {
        self.picks.iter().map(|(p, _)| *p).collect()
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
        s.execute("offset_plane", &json!({ "plane": "yz", "distance": -5 })).unwrap();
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
}
