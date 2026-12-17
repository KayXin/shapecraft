//! Which material a body shows. A material is set on the body as it was at some step, and steps after that give the body
//! new names: a Union lists what went into it, a Mirror starts a name of its own. So a body's material is the newest one
//! set on it or on anything it came from, and a copy has what its source had when it was made.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use crate::{Step, text};

/// `HistoryNames` types: a body a step made, one by its step alone, and one put together from others.
const MADE: i64 = 0;
const MADE_BY: i64 = 1;
const JOINED: i64 = 5;
/// How far back a copy of a copy is followed.
const DEEPEST: usize = 64;

/// What a body's name says it's made of.
struct Made {
    /// The body it goes on from: the step that made it, where the name says.
    step: Option<i64>,
    /// Which of that step's bodies, when it's named by the step alone (one it made by itself has no more than that).
    which: Option<Vec<i64>>,
    /// Which of them, as the name of one made from others has it.
    entropy: Vec<i64>,
    /// The names that went into it, the first one's first.
    of: Vec<i64>,
}

struct Set {
    body: i64,
    /// The place in History of the step it was set at.
    at: usize,
    /// Newer ones have a higher id.
    id: i64,
    material: i64,
}

pub(crate) struct Lineage<'a> {
    c: &'a rusqlite::Connection,
    /// Step → its place in History.
    order: HashMap<i64, usize>,
    /// Step that makes a copy → the body it copies.
    copied: HashMap<i64, i64>,
    /// The materials set, by the step that made the body's first form.
    sets: BTreeMap<Option<i64>, Vec<Set>>,
    made: RefCell<HashMap<i64, Rc<Made>>>,
}

impl<'a> Lineage<'a> {
    /// `set`: each material set on a body, as (the body's name, the step, the setting's id, the material).
    pub(crate) fn new(c: &'a rusqlite::Connection, steps: &[Step], set: impl IntoIterator<Item = (i64, i64, i64, i64)>) -> Self {
        let mut it = Self {
            c,
            order: steps.iter().enumerate().map(|(i, s)| (s.node, i)).collect(),
            copied: steps
                .iter()
                .filter(|s| s.op == "Mirror" || crate::moves_a_copy(s))
                .filter_map(|s| Some((s.node, source(s)?)))
                .collect(),
            sets: BTreeMap::new(),
            made: RefCell::default(),
        };
        for (body, step, id, material) in set {
            let (from, at) = (it.made(body).step, it.order.get(&step).copied().unwrap_or(0));
            it.sets.entry(from).or_default().push(Set { body, at, id, material });
        }
        it
    }

    /// The material the body of this name shows, after the id of the setting that says so.
    pub(crate) fn material(&self, body: i64) -> Option<(i64, i64)> {
        let (mut body, mut until) = (body, usize::MAX);
        let mut newest: Option<(i64, i64)> = None;
        for _ in 0..DEEPEST {
            let made = self.made(body);
            let own = self
                .sets
                .get(&made.step)
                .into_iter()
                .flatten()
                .filter(|s| s.at <= until && (s.body == body || self.earlier(s.body, &made)));
            newest = newest.max(own.map(|s| (s.id, s.material)).max());
            let Some(node) = made.step else { break };
            // A copy: what its source had by then counts too.
            let (Some(&from), Some(&at)) = (self.copied.get(&node), self.order.get(&node)) else { break };
            (body, until) = (from, until.min(at));
        }
        newest
    }

    /// Whether `body` is an earlier form of the one made of `made`.
    fn earlier(&self, body: i64, made: &Made) -> bool {
        let was = self.made(body);
        let same_first = was.step.is_some()
            && was.step == made.step
            && match (&was.which, &made.which) {
                (Some(a), Some(b)) => a == b,
                (Some(a), None) => made.entropy.starts_with(a),
                (None, Some(b)) => was.entropy.starts_with(b),
                (None, None) => was.of.first() == made.of.first(),
            };
        same_first && was.of.iter().skip(1).all(|n| made.of.contains(n))
    }

    fn made(&self, name: i64) -> Rc<Made> {
        if let Some(m) = self.made.borrow().get(&name) {
            return m.clone();
        }
        let m = Rc::new(self.read(name).unwrap_or_else(|| Made { step: None, which: None, entropy: Vec::new(), of: vec![name] }));
        self.made.borrow_mut().insert(name, m.clone());
        m
    }

    fn read(&self, name: i64) -> Option<Made> {
        let row = |id: i64| -> Option<(i64, serde_json::Value)> {
            let mut q = self.c.prepare_cached("SELECT Type, Data FROM HistoryNames WHERE NameID = ?1").ok()?;
            let (ty, data) = q.query_row([id], |r| Ok((r.get::<_, i64>(0)?, text(r.get(1)?)))).ok()?;
            Some((ty, serde_json::from_str(&data).ok()?))
        };
        let (ty, data) = row(name)?;
        let of: Vec<i64> = match ty {
            JOINED => data["originals"].as_array()?.iter().filter_map(serde_json::Value::as_i64).take(100_000).collect(),
            _ => vec![name],
        };
        let (ty, data) = if ty == JOINED { row(*of.first()?)? } else { (ty, data) };
        let list = |v: &serde_json::Value| -> Vec<i64> {
            v.as_array().map(|a| a.iter().filter_map(serde_json::Value::as_i64).collect()).unwrap_or_default()
        };
        match ty {
            MADE => {
                let key = &data["callKey"];
                Some(Made { step: key["nodeID"].as_i64(), which: None, entropy: list(&key["entropy"]), of })
            }
            MADE_BY => {
                let key = &data["callKeyPrefix"];
                Some(Made { step: key["nodeID"].as_i64(), which: Some(list(&key["entropyPrefix"])), entropy: Vec::new(), of })
            }
            _ => None,
        }
    }
}

/// The one body a Mirror or a copying move copies, when it's one.
fn source(step: &Step) -> Option<i64> {
    let mut bodies = Vec::new();
    crate::selectors(&step.params.first()?.1, &mut bodies, 0);
    let [body] = bodies[..] else { return None };
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmpv::Value;

    #[test]
    fn the_newest_material_along_a_bodys_past_shows() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            r#"CREATE TABLE HistoryNames (NameID INTEGER, Type INTEGER, Data BLOB);
            INSERT INTO HistoryNames VALUES (10, 0, '{"callKey":{"nodeID":1,"entropy":[0]},"qualifier":4}');
            INSERT INTO HistoryNames VALUES (11, 1, '{"callKeyPrefix":{"nodeID":1,"entropyPrefix":[]},"qualifier":4}');
            INSERT INTO HistoryNames VALUES (12, 0, '{"callKey":{"nodeID":2,"entropy":[0]},"qualifier":4}');
            INSERT INTO HistoryNames VALUES (20, 5, '{"originals":[10,12]}');
            INSERT INTO HistoryNames VALUES (21, 5, '{"originals":[10,12,13]}');
            INSERT INTO HistoryNames VALUES (22, 5, '{"originals":[10,14]}');
            INSERT INTO HistoryNames VALUES (40, 0, '{"callKey":{"nodeID":6,"entropy":[0]},"qualifier":4,"sourceTopologyNames":[1]}');
            INSERT INTO HistoryNames VALUES (41, 0, '{"callKey":{"nodeID":6,"entropy":[0]},"qualifier":4,"sourceTopologyNames":[2]}');
            INSERT INTO HistoryNames VALUES (50, 8, '{"weakName":1}');
            INSERT INTO HistoryNames VALUES (51, 8, '{"weakName":2}');
            INSERT INTO HistoryNames VALUES (30, 1, '{"callKeyPrefix":{"nodeID":4,"entropyPrefix":[]},"qualifier":4}');"#,
        )
        .unwrap();
        let step = |node, op: &str, params| Step { node, name: String::new(), op: op.into(), params };
        let picks = |id: i64| Value::Array(vec![Value::Array(vec![Value::from(7), Value::from(id)])]);
        let steps = [
            step(1, "Extrude", vec![]),
            step(2, "Union", vec![]),
            step(3, "Union", vec![]),
            step(4, "Mirror", vec![(90, picks(21))]),
            step(5, "Union", vec![]),
        ];
        let shown = |set: &[(i64, i64, i64, i64)], body| Lineage::new(&c, &steps, set.iter().copied()).material(body).map(|m| m.1);
        // Set on the first form last: it wins over an older one on the body as it is now.
        assert_eq!(shown(&[(21, 3, 100, 7), (20, 2, 200, 8)], 21), Some(8));
        assert_eq!(shown(&[(21, 3, 300, 7), (20, 2, 200, 8)], 21), Some(7));
        assert_eq!(shown(&[(11, 1, 100, 9)], 21), Some(9));
        // A body that went another way has nothing to do with it.
        assert_eq!(shown(&[(22, 3, 400, 5)], 21), None);
        // The copy has its source's, unless it has a newer one, or the source's came after it.
        assert_eq!(shown(&[(20, 2, 200, 8)], 30), Some(8));
        assert_eq!(shown(&[(20, 2, 200, 8), (30, 5, 250, 6)], 30), Some(6));
        assert_eq!(shown(&[(21, 5, 200, 8)], 30), None);
        assert_eq!(shown(&[(30, 5, 250, 6)], 21), None);
        // Bodies one step made (an import) each have their own, and so do those whose names say nothing of a step.
        assert_eq!(shown(&[(40, 1, 100, 1), (41, 1, 101, 2)], 40), Some(1));
        assert_eq!(shown(&[(50, 1, 100, 1), (51, 1, 101, 2)], 50), Some(1));
    }
}
