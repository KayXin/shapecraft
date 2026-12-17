//! One name under several ids. Older projects store the same name again and again (same type, same data, another id), and
//! what hangs off it is spread over them: the step points at one, the colour at another, the folder at a third. What a
//! name is, is its data, so all of them become the lowest id before anything is read.

use std::collections::HashMap;

use rmpv::Value;

use crate::{Error, has_table, text};

/// Fields of a name that hold other names' ids.
const REFERS: &[&str] = &[
    "sourceTopologyNames",
    "originalEdgeOrCurve",
    "filling",
    "originals",
    "neighborFaceOriginals0",
    "neighborFaceOriginals1",
    "weakName",
    "edgeNames",
    "faceNames",
    "corners",
    "unsortedEdges",
    "parentBodyName",
    "originalFace",
    "nextFinEdge",
    "prevFinEdge",
    "nameToAnchor",
    "wrappedName",
];
/// Files with more names than this come from releases that keep each name once; looking would only take time and memory.
const MOST: i64 = 1_000_000;
/// Names build on names: merging some makes others the same. This many levels are followed.
const DEEPEST: usize = 64;

/// Id → the id that stands for it, for the ids that aren't the lowest with their data.
#[derive(Default)]
pub(crate) struct SameNames(HashMap<i64, i64>);

impl SameNames {
    /// Finds them and makes the database (our own temporary copy) use one id for each.
    pub(crate) fn merge(c: &rusqlite::Connection) -> Result<Self, Error> {
        if !has_table(c, "HistoryNames") || !has_table(c, "MetadataAssignments") {
            return Ok(Self::default());
        }
        let last: Option<i64> = c.query_row("SELECT MAX(NameID) FROM HistoryNames", [], |r| r.get(0))?;
        if last.is_none_or(|n| n > MOST) {
            return Ok(Self::default());
        }
        let mut rows: Vec<(i64, i64, String)> = {
            let mut q = c.prepare("SELECT NameID, Type, Data FROM HistoryNames ORDER BY NameID")?;
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, text(r.get(2)?))))?.collect::<Result<_, _>>()?
        };
        let mut same: HashMap<i64, i64> = HashMap::new();
        let mut rewritten: HashMap<i64, String> = HashMap::new();
        for _ in 0..DEEPEST {
            let mut first: HashMap<(i64, &str), i64> = HashMap::with_capacity(rows.len());
            let found: HashMap<i64, i64> = rows
                .iter()
                .filter_map(|(id, ty, data)| {
                    let lowest = *first.entry((*ty, data.as_str())).or_insert(*id);
                    (lowest != *id).then_some((*id, lowest))
                })
                .collect();
            if found.is_empty() {
                break;
            }
            rows.retain(|(id, ..)| !found.contains_key(id));
            for (id, _, data) in &mut rows {
                let Ok(mut v) = serde_json::from_str::<serde_json::Value>(data) else { continue };
                if refer(&mut v, &found, false) {
                    *data = v.to_string();
                    rewritten.insert(*id, data.clone());
                }
            }
            same.values_mut().for_each(|to| *to = found.get(to).copied().unwrap_or(*to));
            same.extend(found);
        }
        if same.is_empty() {
            return Ok(Self::default());
        }
        c.execute_batch("BEGIN")?;
        let done = write(c, &same, &rewritten);
        c.execute_batch(if done.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        done?;
        Ok(Self(same))
    }

    pub(crate) fn of(&self, id: i64) -> i64 {
        self.0.get(&id).copied().unwrap_or(id)
    }

    /// The names a step's parameter uses ([7, name] anywhere in it), each by its one id.
    pub(crate) fn in_param(&self, v: &mut Value) {
        if self.0.is_empty() {
            return;
        }
        if let Value::Array(a) = v {
            if let [Value::Integer(k), Value::Integer(n)] = a.as_mut_slice()
                && k.as_i64() == Some(7)
                && let Some(to) = n.as_i64().and_then(|n| self.0.get(&n))
            {
                *n = (*to).into();
            }
            a.iter_mut().for_each(|x| self.in_param(x));
        }
    }
}

/// Swaps ids for the ones that stand for them where `v` names other names. Returns whether there were any.
fn refer(v: &mut serde_json::Value, same: &HashMap<i64, i64>, names: bool) -> bool {
    match v {
        serde_json::Value::Object(o) => {
            o.iter_mut().fold(false, |any, (k, x)| refer(x, same, REFERS.contains(&k.as_str()) && !x.is_object()) || any)
        }
        // Every one, not up to the first that changes.
        serde_json::Value::Array(a) => a.iter_mut().filter_map(|x| refer(x, same, names).then_some(())).count() > 0,
        _ if names => match v.as_i64().and_then(|n| same.get(&n)) {
            Some(to) => {
                *v = (*to).into();
                true
            }
            None => false,
        },
        _ => false,
    }
}

fn write(c: &rusqlite::Connection, same: &HashMap<i64, i64>, rewritten: &HashMap<i64, String>) -> Result<(), Error> {
    let mut data = c.prepare("UPDATE HistoryNames SET Data = ?2 WHERE NameID = ?1")?;
    for (id, d) in rewritten {
        data.execute((id, d))?;
    }
    c.execute_batch("CREATE TEMP TABLE Same (NameID INTEGER PRIMARY KEY, Lowest INTEGER)")?;
    let mut add = c.prepare("INSERT INTO Same VALUES (?1, ?2)")?;
    for pair in same {
        add.execute(pair)?;
    }
    for (table, column) in [("MetadataAssignments", "NameID"), ("HistoryNameAnchoringPoints", "AnchoredNameID")] {
        if has_table(c, table) {
            // What the lowest one has already stays once.
            c.execute_batch(&format!(
                "UPDATE OR IGNORE {table} SET {column} = (SELECT Lowest FROM Same WHERE Same.NameID = {table}.{column})
                 WHERE {column} IN (SELECT NameID FROM Same);
                 DELETE FROM {table} WHERE {column} IN (SELECT NameID FROM Same);"
            ))?;
        }
    }
    c.execute_batch("DELETE FROM HistoryNames WHERE NameID IN (SELECT NameID FROM Same); DROP TABLE Same;")?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn names_with_the_same_data_become_one() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            r#"CREATE TABLE HistoryNames (NameID INTEGER PRIMARY KEY, Type INTEGER, Data BLOB);
            CREATE TABLE MetadataAssignments (NameID INTEGER, MetadataID INTEGER, UNIQUE (NameID, MetadataID));
            CREATE TABLE HistoryNameAnchoringPoints (AnchoredNameID INTEGER PRIMARY KEY, HistoryTreeNodeID INTEGER);
            INSERT INTO HistoryNames VALUES (1, 0, '{"callKey":{"nodeID":9,"entropy":[2]},"qualifier":4}'),
              (2, 0, '{"callKey":{"nodeID":9,"entropy":[2]},"qualifier":4}'), (3, 5, '{"originals":[1]}'), (4, 5, '{"originals":[2]}'),
              (5, 18, '{"callKey":{"nodeID":2},"nameToAnchor":3}'), (6, 18, '{"callKey":{"nodeID":2},"nameToAnchor":4}'),
              (7, 6, '{"originals":[2]}');
            INSERT INTO MetadataAssignments VALUES (5, 50), (6, 50), (6, 60);
            INSERT INTO HistoryNameAnchoringPoints VALUES (5, 2), (6, 2);"#,
        )
        .unwrap();
        let same = SameNames::merge(&c).unwrap();
        assert_eq!([1, 2, 3, 4, 5, 6, 7].map(|n| same.of(n)), [1, 1, 3, 3, 5, 5, 7], "through two levels; another type stays");
        let all = |sql: &str| -> Vec<(i64, i64)> {
            c.prepare(sql).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect()
        };
        assert_eq!(all("SELECT NameID, MetadataID FROM MetadataAssignments ORDER BY 2"), [(5, 50), (5, 60)]);
        assert_eq!(all("SELECT AnchoredNameID, HistoryTreeNodeID FROM HistoryNameAnchoringPoints"), [(5, 2)]);
        assert_eq!(all("SELECT NameID, Type FROM HistoryNames ORDER BY 1"), [(1, 0), (3, 5), (5, 18), (7, 6)]);
        let seven: String = c.query_row("SELECT Data FROM HistoryNames WHERE NameID = 7", [], |r| r.get(0)).unwrap();
        assert_eq!(seven, r#"{"originals":[1]}"#);
        let pick = |n: i64| Value::Array(vec![Value::Array(vec![Value::from(7), Value::from(n)]), Value::from(n)]);
        let mut param = pick(4);
        same.in_param(&mut param);
        assert_eq!(param, Value::Array(vec![Value::Array(vec![Value::from(7), Value::from(3)]), Value::from(4)]));
    }
}
