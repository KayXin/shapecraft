//! Materials set on single faces of bodies made in the project (an import's faces go by their ids, [`crate::FacePaint`]).
//! The file sets one on a name: that of the face a step made, of the faces it was joined from, or of all the faces of a
//! kind a step made. Which face that is now, the steps' records say: each lists the faces of a partition by their ids,
//! with the name of every new one and the ones it came from.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rmpv::Value;
use serde_json::Value as Json;

use crate::{Error, Step, text};

/// A colour set on faces, newest last.
struct Setting {
    /// Newer ones have a higher id.
    id: i64,
    colour: Option<[f32; 3]>,
    on: On,
}

enum On {
    /// The face made of exactly these, and where its middle was (m), for telling the pieces of one apart.
    Made(BTreeSet<i64>, Option<glam::DVec3>),
    /// The faces (of one kind) a step made by itself: step, kind.
    By(i64, i64),
}

/// The qualifier of a body's own name; its faces have others.
const BODY: i64 = 4;

#[derive(Default)]
pub(crate) struct Painted {
    set: Vec<Setting>,
    /// Partition → face id → what the face is made of.
    faces: HashMap<i64, HashMap<i64, BTreeSet<i64>>>,
    /// A step's name for one face → (the step, the kind).
    made: HashMap<i64, (i64, i64)>,
}

impl Painted {
    /// `colour`: the colour of a material set on something, `None` when it isn't known at all.
    pub(crate) fn read(
        c: &rusqlite::Connection,
        steps: &[Step],
        same: &crate::same_names::SameNames,
        colour: impl Fn(&str) -> Option<Option<[f32; 3]>>,
    ) -> Result<Self, Error> {
        let mut it = Self::default();
        let mut name = c.prepare("SELECT Type, Data FROM HistoryNames WHERE NameID = ?1")?;
        let mut json = |id: i64| -> Option<(i64, Json)> {
            let (ty, data) = name.query_row([id], |r| Ok((r.get::<_, i64>(0)?, text(r.get(1)?)))).ok()?;
            Some((ty, serde_json::from_str(&data).ok()?))
        };
        let ids = |v: &Json| -> BTreeSet<i64> { v.as_array().into_iter().flatten().filter_map(Json::as_i64).take(10_000).collect() };
        let mut q = c.prepare(
            "SELECT a.NameID, m.MetadataID, m.Data FROM MetadataAssignments a JOIN Metadata m ON m.MetadataID = a.MetadataID \
             WHERE m.MetadataTypeID = 2 ORDER BY m.MetadataID",
        )?;
        let rows = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, text(r.get(2)?))))?;
        for (on, id, material) in rows.flatten().take(1_000_000) {
            let Some(colour) = colour(material.trim()) else { continue };
            let Some((18, anchor)) = json(on) else { continue };
            let Some(target) = anchor["nameToAnchor"].as_i64() else { continue };
            let Some((ty, face)) = json(target) else { continue };
            let on = match ty {
                // An import's own face has a source: that's the import's to paint.
                0 if face["qualifier"].as_i64() != Some(BODY) && ids(&face["sourceTopologyNames"]).is_empty() => {
                    On::Made([target].into(), None)
                }
                1 => match (face["callKeyPrefix"]["nodeID"].as_i64(), face["qualifier"].as_i64()) {
                    (Some(step), Some(kind)) if kind != BODY => On::By(step, kind),
                    _ => continue,
                },
                6 => On::Made(ids(&face["originals"]), None),
                9 => {
                    let Some((6, of)) = face["weakName"].as_i64().and_then(&mut json) else { continue };
                    let at = &face["originalCenterOfGravity"];
                    let at = at["x"].as_f64().zip(at["y"].as_f64()).zip(at["z"].as_f64());
                    On::Made(ids(&of["originals"]), at.map(|((x, y), z)| glam::DVec3::new(x, y, z)))
                }
                _ => continue,
            };
            it.set.push(Setting { id, colour, on });
        }
        if it.set.is_empty() {
            return Ok(it);
        }
        it.follow(c, steps, same)?;
        if it.set.iter().any(|s| matches!(s.on, On::By(..))) {
            let used: BTreeSet<i64> = it.faces.values().flat_map(|f| f.values()).flatten().copied().collect();
            for n in used {
                if let Some((0, face)) = json(n)
                    && let (Some(step), Some(kind)) = (face["callKey"]["nodeID"].as_i64(), face["qualifier"].as_i64())
                {
                    it.made.insert(n, (step, kind));
                }
            }
        }
        Ok(it)
    }

    /// What each face is made of, through the steps' records: `[partition, [true, [before, after, ids, names, _, _,
    /// lineage]]]`, `names` those of the new `ids`, and `lineage` a list of `[id, [ids it was here], [[index of another
    /// partition in this record, [ids there]], …]]`.
    fn follow(&mut self, c: &rusqlite::Connection, steps: &[Step], same: &crate::same_names::SameNames) -> Result<(), Error> {
        let array = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
        let numbers = |v: Option<&Value>| -> Vec<i64> { array(v).iter().filter_map(Value::as_i64).collect() };
        for (_, call) in crate::ordered_calls(c, steps)? {
            // A copy about to change gets a partition of its own: `[body, old partition, new partition, …]`.
            for fork in array(call.as_array().and_then(|a| a.get(4)?.as_array()?.get(1))).iter().flat_map(|g| array(Some(g))) {
                let fork: Vec<i64> = array(Some(&fork)).iter().take(3).filter_map(Value::as_i64).collect();
                if let [_, from, to] = fork.as_slice()
                    && from != to
                    && let Some(faces) = self.faces.get(from).cloned()
                {
                    self.faces.insert(*to, faces);
                }
            }
            let changed = call.as_array().and_then(|a| a.get(2)?.as_array()?.get(1)?.as_array()?.get(1)).map(|v| array(Some(v)));
            let changed = changed.unwrap_or_default();
            let entries: Vec<Option<(i64, &Vec<Value>)>> = changed
                .iter()
                .map(|e| {
                    let e = e.as_array()?;
                    Some((e.first()?.as_i64()?, e.get(1)?.as_array()?.get(1)?.as_array()?))
                })
                .collect();
            let partition = |i: i64| usize::try_from(i).ok().and_then(|i| changed.get(i)?.as_array()?.first()?.as_i64());
            let mut now: Vec<(i64, i64, BTreeSet<i64>)> = Vec::new();
            for (pid, detail) in entries.into_iter().flatten() {
                let mut named = BTreeSet::new();
                for (id, name) in numbers(detail.get(2)).into_iter().zip(numbers(detail.get(3))) {
                    named.insert(id);
                    now.push((pid, id, [same.of(name)].into()));
                }
                for l in array(detail.get(6)) {
                    let Some(l) = l.as_array() else { continue };
                    let Some(id) = l.first().and_then(Value::as_i64).filter(|id| *id != 0 && !named.contains(id)) else { continue };
                    let mut of = BTreeSet::new();
                    let mut take = |pid: i64, ids: Vec<i64>| {
                        let here = self.faces.get(&pid);
                        of.extend(ids.iter().filter_map(|i| here?.get(i)).flatten().copied());
                    };
                    take(pid, numbers(l.get(1)));
                    for from in array(l.get(2)) {
                        let from = from.as_array().cloned().unwrap_or_default();
                        if let Some(pid) = from.first().and_then(Value::as_i64).and_then(partition) {
                            take(pid, numbers(from.get(1)));
                        }
                    }
                    now.push((pid, id, of));
                }
            }
            for (pid, id, of) in now {
                if !of.is_empty() {
                    self.faces.entry(pid).or_default().insert(id, of);
                }
            }
        }
        Ok(())
    }

    /// Paints the faces of a body in what was set on them since its own material was (`since`, 0 for none).
    pub(crate) fn apply(&self, body: &mut crate::Body, since: i64) {
        let Some(faces) = body.partition.and_then(|p| self.faces.get(&p)) else { return };
        let mut by: BTreeMap<&BTreeSet<i64>, Vec<usize>> = BTreeMap::new();
        for (i, id) in body.face_ids.iter().enumerate() {
            if let Some(of) = faces.get(id) {
                by.entry(of).or_default().push(i);
            }
        }
        let mut painted = vec![false; body.brep.faces.len()];
        for s in self.set.iter().filter(|s| s.id > since) {
            let on: Vec<usize> = match &s.on {
                On::Made(of, None) => by.get(of).cloned().unwrap_or_default(),
                On::Made(of, Some(at)) => {
                    let far = |i: &usize| middle(&body.brep, *i).distance_squared(*at * crate::MM);
                    let pieces = by.get(of).map(Vec::as_slice).unwrap_or_default();
                    pieces.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b))).into_iter().collect()
                }
                On::By(step, kind) => {
                    let mine = |of: &&BTreeSet<i64>| of.len() == 1 && of.iter().all(|n| self.made.get(n) == Some(&(*step, *kind)));
                    by.iter().filter(|(of, _)| mine(of)).flat_map(|(_, i)| i.clone()).collect()
                }
            };
            for i in on {
                if let (Some(face), Some(p)) = (body.brep.faces.get_mut(i), painted.get_mut(i)) {
                    (face.color, *p) = (s.colour, true);
                }
            }
        }
        // All in one colour: that's the body's.
        let first = body.brep.faces.first().and_then(|f| f.color);
        if first.is_some() && painted.iter().all(|p| *p) && body.brep.faces.iter().all(|f| f.color == first) {
            body.color = first;
            body.brep.faces.iter_mut().for_each(|f| f.color = None);
        }
    }
}

/// About the middle of a face: that of its corners.
fn middle(brep: &shapecraft_kernel::brep::Brep, face: usize) -> glam::DVec3 {
    let fins = brep.faces.get(face).into_iter().flat_map(|f| f.loops.iter().flatten());
    let corners: Vec<glam::DVec3> = fins
        .filter_map(|f| brep.edges.get(f.edge))
        .flat_map(|e| [e.start, e.end])
        .flatten()
        .filter_map(|v| brep.vertices.get(v))
        .copied()
        .collect();
    corners.iter().sum::<glam::DVec3>() / corners.len().max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapecraft_kernel::brep::{Brep, Edge, Face, Fin};

    /// Three faces, the last two pieces of one; each with a corner of its own.
    fn body() -> crate::Body {
        let edge = |v| Edge { curve: None, reversed: false, start: Some(v), end: Some(v), tolerance: None };
        let face = |edge| Face { surface: 0, flip: false, loops: vec![vec![Fin { edge, forward: true, pcurve: None }]], color: None };
        let corners = [0.0, 10.0, 20.0].map(|x| glam::DVec3::X * x);
        let brep =
            Brep { vertices: corners.to_vec(), edges: (0..3).map(edge).collect(), faces: (0..3).map(face).collect(), ..Brep::default() };
        crate::Body {
            partition: Some(1),
            import: None,
            folder: vec![],
            step: None,
            name: None,
            item_name_id: None,
            brep,
            color: None,
            hidden: false,
            mesh: None,
            face_ids: vec![11, 12, 13],
            painted_as: None,
            filed_as: None,
        }
    }

    #[test]
    fn a_colour_finds_its_face() {
        let (red, blue) = (Some([1.0, 0.0, 0.0]), Some([0.0, 0.0, 1.0]));
        let of = |n: i64| BTreeSet::from([n]);
        let painted = |set: Vec<Setting>| Painted {
            set,
            faces: [(1, [(11, of(50)), (12, of(60)), (13, of(60))].into())].into(),
            made: [(50, (7, 2)), (60, (8, 3))].into(),
        };
        let colours = |p: &Painted, since: i64| {
            let mut b = body();
            p.apply(&mut b, since);
            (b.color, b.brep.faces.iter().map(|f| f.color).collect::<Vec<_>>())
        };
        let one = painted(vec![
            Setting { id: 1, colour: red, on: On::Made(of(50), None) },
            // Nearest the middle of the second piece (in metres).
            Setting { id: 2, colour: blue, on: On::Made(of(60), Some(glam::DVec3::X * 0.019)) },
        ]);
        assert_eq!(colours(&one, 0), (None, vec![red, None, blue]));
        assert_eq!(colours(&one, 1), (None, vec![None, None, blue]), "the body's own material came after the first");
        let kind = painted(vec![Setting { id: 1, colour: blue, on: On::By(8, 3) }]);
        assert_eq!(colours(&kind, 0), (None, vec![None, blue, blue]), "all a step made of a kind");
        let all =
            painted(vec![Setting { id: 1, colour: red, on: On::By(8, 3) }, Setting { id: 2, colour: red, on: On::Made(of(50), None) }]);
        assert_eq!(colours(&all, 0), (red, vec![None; 3]), "every face the same is the body's colour");
    }
}
