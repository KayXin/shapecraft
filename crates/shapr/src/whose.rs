//! Which item a body is, by what the body is made of: the name it began with and those of the bodies joined to it.
//! Both sides are in the file. An item's rows (its name, whether it's hidden, its material) hang off a name that lists
//! those names, and the steps' records give each body its own; a copy's is the one its step made from the name of the
//! body it copied. A body put together from others goes by the newest name any of them had.

use crate::{Result, has_table, same_names::SameNames, text};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The names a body is made of.
pub(crate) type MadeOf = BTreeSet<i64>;

/// What the file says about a body.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Whose {
    /// The name its item hangs off.
    pub name_id: Option<i64>,
    pub hidden: Option<bool>,
    /// The row that set its material, and which one that is.
    pub material: Option<(i64, i64)>,
}

/// Newest rows, each as (its id, what it says).
#[derive(Default)]
struct Rows {
    name: Option<(i64, i64)>,
    hidden: Option<(i64, bool)>,
    material: Option<(i64, i64)>,
}

#[derive(Default)]
pub(crate) struct Names {
    /// (step, what the copied body was made of) → the copy's name.
    copies: HashMap<(i64, MadeOf), i64>,
    /// Imported body → its name.
    imports: HashMap<i64, i64>,
    /// What each item is made of → its rows.
    items: HashMap<MadeOf, Rows>,
}

/// The qualifier of a body's own name among those a step made.
const BODY: &str = "\"qualifier\":4";

impl Names {
    pub fn read(c: &rusqlite::Connection, same: &SameNames) -> Result<Self> {
        let mut out = Self::default();
        if !["HistoryNames", "MetadataAssignments", "Metadata"].iter().all(|t| has_table(c, t)) {
            return Ok(out);
        }
        let mut row = c.prepare("SELECT Type, Data FROM HistoryNames WHERE NameID = ?1")?;
        let mut json = |id: i64| -> Option<(i64, serde_json::Value)> {
            let (ty, data) = row.query_row([id], |r| Ok((r.get::<_, i64>(0)?, text(r.get(1)?)))).ok()?;
            Some((ty, serde_json::from_str(&data).ok()?))
        };
        let ids = |v: &serde_json::Value| -> Vec<i64> {
            v.as_array().into_iter().flatten().filter_map(serde_json::Value::as_i64).take(100_000).collect()
        };
        // What a name of a body says it's made of; nothing for a name that isn't a body's.
        let mut made_of = |name: i64| -> Option<MadeOf> {
            let (mut ty, mut v) = json(name)?;
            if ty == 19 {
                (ty, v) = json(v["wrappedName"].as_i64()?)?;
            }
            if ty == 8 {
                (ty, v) = json(v["weakName"].as_i64()?)?;
            }
            match ty {
                5 => Some(ids(&v["originals"]).into_iter().map(|n| same.of(n)).collect()).filter(|of: &MadeOf| !of.is_empty()),
                0 | 11 => Some([same.of(name)].into()),
                _ => None,
            }
        };
        // The names steps gave bodies, by step: there's one for each, where faces have millions.
        let mut by_step: HashMap<i64, Vec<(Vec<i64>, i64)>> = HashMap::new();
        let mut q = c.prepare("SELECT NameID, Data FROM HistoryNames WHERE Type = 0 AND instr(CAST(Data AS TEXT), ?1) > 0")?;
        for (id, data) in q.query_map([BODY], |r| Ok((r.get::<_, i64>(0)?, text(r.get(1)?))))?.flatten().take(1_000_000) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&data) else { continue };
            let (Some(step), Some(4)) = (v["callKey"]["nodeID"].as_i64(), v["qualifier"].as_i64()) else { continue };
            let id = same.of(id);
            by_step.entry(step).or_default().push((ids(&v["callKey"]["entropy"]), id));
            if let [from] = ids(&v["sourceTopologyNames"]).as_slice()
                && let Some(of) = made_of(*from)
            {
                out.copies.insert((step, of), id);
            }
        }
        let mut q = c.prepare("SELECT NameID, Data FROM HistoryNames WHERE Type = 11")?;
        for (id, data) in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, text(r.get(1)?))))?.flatten().take(1_000_000) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&data) else { continue };
            if let (Some(body), true) = (v["bodyID"].as_i64(), v["identifier"].is_null()) {
                out.imports.insert(body, same.of(id));
            }
        }
        let mut q = c.prepare(
            "SELECT a.NameID, m.MetadataID, m.MetadataTypeID, m.Data FROM MetadataAssignments a JOIN Metadata m ON m.MetadataID = a.MetadataID \
             WHERE m.MetadataTypeID IN (0, 1, 2) ORDER BY m.MetadataID",
        )?;
        let rows = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, text(r.get(3)?))))?;
        let mut on: HashMap<i64, Vec<MadeOf>> = HashMap::new();
        for (name_id, id, ty, data) in rows.flatten().take(1_000_000) {
            let on = on.entry(name_id).or_insert_with(|| {
                let target = json(name_id).filter(|(ty, _)| *ty == 18).and_then(|(_, anchor)| anchor["nameToAnchor"].as_i64());
                let unwrapped = target.and_then(&mut json).and_then(|(ty, v)| if ty == 19 { v["wrappedName"].as_i64() } else { target });
                // By its step alone: every body that step made with such a name.
                if let Some((1, v)) = unwrapped.and_then(&mut json) {
                    let (Some(step), Some(4)) = (v["callKeyPrefix"]["nodeID"].as_i64(), v["qualifier"].as_i64()) else { return Vec::new() };
                    let prefix = ids(&v["callKeyPrefix"]["entropyPrefix"]);
                    let its = by_step.get(&step).into_iter().flatten().filter(|(entropy, _)| entropy.starts_with(&prefix));
                    return its.map(|(_, id)| [*id].into()).collect();
                }
                let (Some((ty, v)), Some(name)) = (unwrapped.and_then(&mut json), unwrapped) else { return Vec::new() };
                let name = if ty == 8 { v["weakName"].as_i64().unwrap_or(name) } else { name };
                match json(name) {
                    Some((5, v)) => vec![ids(&v["originals"]).into_iter().map(|n| same.of(n)).collect()],
                    Some((0 | 11, _)) => vec![[same.of(name)].into()],
                    _ => Vec::new(),
                }
            });
            for of in on.iter().filter(|of| !of.is_empty()) {
                let item = out.items.entry(of.clone()).or_default();
                match ty {
                    0 => item.name = Some((id, name_id)),
                    1 => item.hidden = Some((id, data.trim() == "1")),
                    _ => item.material = data.trim().parse().ok().map(|m| (id, m)).or(item.material),
                }
            }
        }
        Ok(out)
    }

    /// What a copy made by `step` is made of.
    pub fn copied(&self, step: i64, of: &MadeOf) -> MadeOf {
        self.copies.get(&(step, of.clone())).copied().into_iter().collect()
    }

    pub fn imported(&self, body: i64) -> MadeOf {
        self.imports.get(&body).copied().into_iter().collect()
    }

    /// What the file says about these bodies, by tag. Bodies made of the same (the pieces of a split one) aren't told
    /// apart here.
    pub fn whose<'a>(&self, bodies: impl Iterator<Item = (i64, &'a MadeOf)>) -> BTreeMap<i64, Whose> {
        let mut by: HashMap<&MadeOf, Vec<i64>> = HashMap::new();
        for (tag, of) in bodies.filter(|(_, of)| !of.is_empty()) {
            by.entry(of).or_default().push(tag);
        }
        let mut with: HashMap<i64, Vec<&MadeOf>> = HashMap::new();
        for of in self.items.keys() {
            of.iter().for_each(|n| with.entry(*n).or_default().push(of));
        }
        // By the name it goes by: (how many of the item's names the body has, the body), best first.
        let mut claims: HashMap<i64, Vec<(usize, i64)>> = HashMap::new();
        let mut out = BTreeMap::new();
        for (of, tags) in &by {
            let [tag] = tags.as_slice() else { continue };
            let exact = self.items.get(*of);
            let near: BTreeSet<&MadeOf> = of.iter().filter_map(|n| with.get(n)).flatten().copied().collect();
            // What another body is made of is that one's.
            let near = || near.iter().filter(|set| **set == *of || !by.contains_key(**set)).filter_map(|s| Some((*s, self.items.get(*s)?)));
            let named = match exact.filter(|e| e.name.is_some()) {
                Some(e) => Some((*of, e)),
                None => near().filter(|(_, rows)| rows.name.is_some()).max_by_key(|(_, rows)| rows.name),
            };
            let parts = near().filter(|(set, _)| set.is_subset(of));
            out.insert(
                *tag,
                Whose {
                    name_id: named.and_then(|(_, rows)| rows.name).map(|n| n.1),
                    hidden: exact.and_then(|e| e.hidden).or(named.and_then(|(_, rows)| rows.hidden)).map(|h| h.1),
                    material: exact.and_then(|e| e.material).or_else(|| parts.filter_map(|(_, rows)| rows.material).max()),
                },
            );
            if let Some((set, rows)) = named
                && let Some((_, name_id)) = rows.name
            {
                claims.entry(name_id).or_default().push((set.intersection(of).count(), *tag));
            }
        }
        // An item is one body.
        for claimed in claims.values_mut().filter(|c| c.len() > 1) {
            claimed.sort_unstable_by(|a, b| b.cmp(a));
            let clear = claimed.first().map(|c| c.0) != claimed.get(1).map(|c| c.0);
            for (_, tag) in claimed.iter().skip(usize::from(clear)) {
                if let Some(w) = out.get_mut(tag) {
                    (w.name_id, w.hidden) = (None, None);
                }
            }
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Two bodies joined, a copy of one, and an import, each found by what it's made of.
    #[test]
    fn a_body_goes_by_what_it_is_made_of() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            r#"CREATE TABLE HistoryNames (NameID INTEGER, Type INTEGER, Data TEXT);
            CREATE TABLE Metadata (MetadataID INTEGER, MetadataTypeID INTEGER, Data TEXT);
            CREATE TABLE MetadataAssignments (NameID INTEGER, MetadataID INTEGER);
            INSERT INTO HistoryNames VALUES (1, 0, '{"callKey":{"nodeID":9,"entropy":[]},"qualifier":4,"sourceTopologyNames":[]}'),
              (2, 0, '{"callKey":{"nodeID":10,"entropy":[]},"qualifier":4,"sourceTopologyNames":[]}'),
              (3, 0, '{"callKey":{"nodeID":11,"entropy":[0]},"qualifier":4,"sourceTopologyNames":[1]}'),
              (4, 11, '{"bodyID":77,"identifier":null}'), (5, 11, '{"bodyID":78,"identifier":6}'),
              (20, 18, '{"nameToAnchor":30}'), (30, 5, '{"originals":[1]}'), (21, 18, '{"nameToAnchor":31}'), (31, 5, '{"originals":[2]}'),
              (22, 18, '{"nameToAnchor":32}'), (32, 1, '{"callKeyPrefix":{"nodeID":11,"entropyPrefix":[]},"qualifier":4}'),
              (23, 18, '{"nameToAnchor":4}');
            INSERT INTO Metadata VALUES (1, 0, 'Blade'), (2, 0, 'Hub'), (3, 0, 'Blade (1)'), (4, 1, '1'), (5, 2, '70'), (6, 0, 'Screw');
            INSERT INTO MetadataAssignments VALUES (20, 1), (21, 2), (22, 3), (22, 4), (20, 5), (23, 6);"#,
        )
        .unwrap();
        let names = Names::read(&c, &SameNames::default()).unwrap();
        let set = |v: &[i64]| v.iter().copied().collect::<MadeOf>();
        assert_eq!((names.copied(11, &set(&[1])), names.copied(11, &set(&[2]))), (set(&[3]), set(&[])));
        assert_eq!((names.imported(77), names.imported(78)), (set(&[4]), set(&[])), "a face's name isn't its body's");
        let bodies = [(100, set(&[1, 2])), (101, set(&[3])), (102, set(&[4])), (103, set(&[]))];
        let whose = names.whose(bodies.iter().map(|(tag, of)| (*tag, of)));
        let is = |name_id, hidden, material| Some(Whose { name_id, hidden, material });
        assert_eq!(whose.get(&100).copied(), is(Some(21), None, Some((5, 70))), "joined: the newest name, and the material of a part");
        assert_eq!(whose.get(&101).copied(), is(Some(22), Some(true), None), "the copy, by its step");
        assert_eq!(whose.get(&102).copied(), is(Some(23), None, None));
        assert_eq!(whose.get(&103), None);
        // Split, both pieces are made of the same: not told apart here.
        let halves = [(100, set(&[1])), (101, set(&[1]))];
        assert!(names.whose(halves.iter().map(|(tag, of)| (*tag, of))).is_empty());
    }
}
